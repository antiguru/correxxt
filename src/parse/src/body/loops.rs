//! DO, LOOP and SELECT with their END, IF and WHEN with their THEN, and the keywords that
//! stand alone in a clause.

use correxxt_inventory::errors::{self, Msg};

use super::{BodyReader, id_of, report};
use crate::ast::{Controlled, Instruction, InstructionKind, Loop, LoopConditional, LoopKind};
use crate::error::ParseError;
use crate::exprs::ExprId;
use crate::keywords;
use crate::level::LanguageLevel;
use crate::operator::Operator;
use crate::scan::{After, after_token};
use crate::source::ProgramSource;
use crate::symbols::SymbolId;
use crate::token::{Token, TokenKind};

/// The keywords that end the last expression of a loop before its condition.
const CONDITION: &[SymbolId] = &[keywords::WHILE, keywords::UNTIL];

/// The keywords that end an expression in a loop with a control variable.
const PHRASES: &[SymbolId] = &[
    keywords::TO,
    keywords::BY,
    keywords::FOR,
    keywords::WHILE,
    keywords::UNTIL,
];

impl BodyReader<'_, '_, '_, '_> {
    // DO and LOOP.

    pub(super) fn do_(&mut self) -> Result<(), ParseError> {
        let header = self.header(LoopKind::Simple)?;
        let (is_loop, label) = (!matches!(header.kind, LoopKind::Simple), header.label);
        let instruction = self.whole(InstructionKind::Do(Box::new(header)));
        self.blocks.open_loop(instruction, is_loop, label)
    }

    pub(super) fn loop_(&mut self) -> Result<(), ParseError> {
        let header = self.header(LoopKind::Forever)?;
        let label = header.label;
        let instruction = self.whole(InstructionKind::Loop(Box::new(header)));
        self.blocks.open_loop(instruction, true, label)
    }

    /// Reads what follows DO or LOOP up to the end of the clause (instr.do.syntax). `bare`
    /// is what the keyword alone means, with a LABEL or without (instr.do.group,
    /// instr.loop.forever).
    fn header(&mut self, bare: LoopKind) -> Result<Loop, ParseError> {
        let mut label = None;
        let mut counter = None;
        // instr.do.label, instr.do.counter
        loop {
            if label.is_none() && self.is_option(keywords::LABEL) {
                self.reader.next_token();
                label = Some(id_of(self.symbol(errors::E20_918)?));
            } else if counter.is_none() && self.is_option(keywords::COUNTER) {
                self.reader.next_token();
                counter = Some(self.variable(errors::E20_934)?);
            } else {
                break;
            }
        }
        let kind = self.repetitor(bare)?;
        let conditional = self.conditional()?;
        let kind = match kind {
            // A condition makes a loop of it.
            LoopKind::Simple if conditional.is_some() => LoopKind::Forever,
            LoopKind::Simple if counter.is_some() => {
                return Err(self.error(errors::E27_905, []));
            }
            kind => kind,
        };
        let variable = match &kind {
            LoopKind::Controlled(controlled) => Some(controlled.control),
            LoopKind::Over { control, .. } => Some(*control),
            _ => None,
        };
        Ok(Loop {
            label: label.or(variable),
            counter,
            kind,
            conditional,
            end: None,
            handlers: None,
        })
    }

    /// Whether `keyword` comes next and is no variable: neither `=` nor `==` follows it.
    fn is_option(&self, keyword: SymbolId) -> bool {
        let is_equal = |next: &Token| {
            matches!(
                next.kind(),
                TokenKind::Operator(Operator::Equal | Operator::StrictEqual)
            )
        };
        self.next_is(keyword) && !self.reader.peek_nth(1).is_some_and(is_equal)
    }

    /// Reads what says how often the block runs, up to the WHILE or UNTIL or the end of the
    /// clause.
    fn repetitor(&mut self, bare: LoopKind) -> Result<LoopKind, ParseError> {
        let Some(first) = self.reader.peek() else {
            return Ok(bare);
        };
        let second = self.reader.peek_nth(1);
        if let (Some(id), Some(second)) = (first.symbol(), second) {
            if second.kind() == TokenKind::Operator(Operator::Equal) {
                self.parser.check_variable(self.reader, first)?;
                self.reader.next_token();
                self.reader.next_token();
                return self.controlled(id);
            }
            if second.kind() == TokenKind::Operator(Operator::StrictEqual) {
                self.reader.next_token();
                return Err(self.unexpected(errors::E35_1));
            }
            if second.is_symbol(keywords::OVER) {
                self.parser.check_variable(self.reader, first)?;
                self.reader.next_token();
                self.reader.next_token();
                let (target, for_count) = self.collection()?;
                return Ok(LoopKind::Over {
                    control: id,
                    target,
                    for_count,
                });
            }
            if first.is_symbol(keywords::WITH)
                && (second.is_symbol(keywords::INDEX) || second.is_symbol(keywords::ITEM))
            {
                self.reader.next_token();
                return self.with();
            }
        }
        if first.is_symbol(keywords::FOREVER) {
            self.reader.next_token();
            if !self.is_condition() {
                self.end_of_clause(errors::E27_901)?;
            }
            return Ok(LoopKind::Forever);
        }
        if self.is_condition() {
            return Ok(LoopKind::Forever);
        }
        let count = self.parser.expression(self.reader, CONDITION)?;
        Ok(LoopKind::Count(count))
    }

    /// Whether WHILE or UNTIL comes next.
    fn is_condition(&self) -> bool {
        self.next_is(keywords::WHILE) || self.next_is(keywords::UNTIL)
    }

    /// Reads the rest of a controlled loop after `control =` (instr.do.control).
    fn controlled(&mut self, control: SymbolId) -> Result<LoopKind, ParseError> {
        let initial = self.phrase(PHRASES, errors::E35_904)?;
        let mut controlled = Controlled {
            control,
            initial,
            to: None,
            by: None,
            for_count: None,
        };
        while let Some(keyword) = self.next_symbol() {
            let (phrase, missing) = match keyword {
                keywords::TO => (&mut controlled.to, errors::E35_906),
                keywords::BY => (&mut controlled.by, errors::E35_905),
                keywords::FOR => (&mut controlled.for_count, errors::E35_907),
                _ => break,
            };
            if phrase.is_some() {
                return Err(self.unexpected(errors::E27_902));
            }
            self.reader.next_token();
            *phrase = Some(self.phrase(PHRASES, missing)?);
        }
        Ok(LoopKind::Controlled(Box::new(controlled)))
    }

    /// Reads the expression after a keyword of a loop, up to one of `until`.
    fn phrase(&mut self, until: &[SymbolId], missing: Msg<0>) -> Result<ExprId, ParseError> {
        let expression = self.parser.expression(self.reader, until)?;
        expression.ok_or_else(|| self.error(missing, []))
    }

    /// Reads the collection after OVER and the FOR after it (instr.do.over,
    /// instr.do.over.error). TO and BY are keywords only after the FOR, where they are
    /// refused (instr.do.deviation.38).
    fn collection(&mut self) -> Result<(ExprId, Option<ExprId>), ParseError> {
        let until = &[keywords::FOR, keywords::WHILE, keywords::UNTIL];
        let target = self.phrase(until, errors::E35_911)?;
        if !self.pass(keywords::FOR) {
            return Ok((target, None));
        }
        let count = self.phrase(PHRASES, errors::E35_907)?;
        match self.next_symbol() {
            Some(keywords::FOR) => Err(self.unexpected(errors::E27_902)),
            Some(keywords::TO | keywords::BY) => {
                let found = self.parser.shown(self.reader, self.reader.peek());
                Err(self.error(errors::E25_927, [b"FOR".to_vec(), found]))
            }
            _ => Ok((target, Some(count))),
        }
    }

    /// Reads the rest of a loop after WITH (instr.do.with).
    fn with(&mut self) -> Result<LoopKind, ParseError> {
        let mut index = None;
        let mut item = None;
        while let Some(keyword) = self.next_symbol() {
            let (variable, word) = match keyword {
                keywords::INDEX => (&mut index, "INDEX"),
                keywords::ITEM => (&mut item, "ITEM"),
                _ => break,
            };
            if variable.is_some() {
                return Err(self.unexpected(errors::E27_902));
            }
            self.reader.next_token();
            let Some(token) = self.reader.peek().filter(|next| next.symbol().is_some()) else {
                return Err(self.error(errors::E20_929, [word.into()]));
            };
            self.parser.check_variable(self.reader, token)?;
            self.reader.next_token();
            *variable = Some(id_of(token));
        }
        if !self.pass(keywords::OVER) {
            return Err(self.error(errors::E27_904, []));
        }
        let (target, for_count) = self.collection()?;
        Ok(LoopKind::With {
            index,
            item,
            target,
            for_count,
        })
    }

    /// Reads the WHILE or UNTIL at the end of a loop, if there is one (instr.do.while,
    /// instr.do.until).
    fn conditional(&mut self) -> Result<Option<LoopConditional>, ParseError> {
        if !self.is_condition() {
            self.end_of_clause(errors::E35_1)?;
            return Ok(None);
        }
        let until = self.pass(keywords::UNTIL);
        if !until {
            self.reader.next_token();
        }
        let condition = self
            .parser
            .condition(self.reader, CONDITION, errors::E35_929, [])?;
        self.end_of_clause(errors::E27_1)?;
        Ok(Some(LoopConditional { until, condition }))
    }

    // SELECT and END.

    /// Reads SELECT (instr.select.case.syntax, instr.select.label).
    pub(super) fn select(&mut self) -> Result<(), ParseError> {
        let mut label = None;
        if self.pass(keywords::LABEL) {
            label = Some(id_of(self.symbol(errors::E20_918)?));
        }
        let mut case = None;
        if self.pass(keywords::CASE) {
            case = Some(self.required_expression(errors::E35_933)?);
        }
        self.end_of_clause(errors::E25_923)?;
        let instruction = self.whole(InstructionKind::Select {
            label,
            case,
            whens: Vec::new(),
            otherwise: None,
            end: None,
            handlers: None,
        });
        self.blocks.open_select(instruction, label)
    }

    /// Reads END (instr.do.end).
    pub(super) fn end(&mut self) -> Result<(), ParseError> {
        let name = self.block_name(errors::E20_909, errors::E21_909)?;
        let instruction = self.whole(InstructionKind::End { name, block: None });
        let tokens = self.reader.tokens();
        self.blocks
            .end(instruction, name, self.parser.symbols(), |error, at| {
                error.echoing(report::shown_alone(tokens, at))
            })
    }

    /// Reads OTHERWISE, which stands alone in its clause.
    pub(super) fn otherwise(&mut self) -> Result<(), ParseError> {
        let instruction = self.keyword_alone(InstructionKind::Otherwise);
        self.blocks.otherwise(instruction)
    }

    /// Reads FINALLY, which stands alone in its clause.
    pub(super) fn finally(&mut self) -> Result<(), ParseError> {
        let instruction = self.keyword_alone(InstructionKind::Finally { block: None });
        self.blocks.finally(instruction)?;
        self.needs(LanguageLevel::V6_07);
        Ok(())
    }

    // IF and WHEN.

    /// Reads IF with its condition, and the THEN in the same clause (instr.if.syntax).
    pub(super) fn if_(&mut self) -> Result<(), ParseError> {
        let condition = self.condition()?;
        let instruction = self.before_then(InstructionKind::If {
            condition,
            false_target: None,
        });
        self.blocks.open_if(instruction)?;
        self.then_in_clause()
    }

    /// Reads WHEN with its condition or its values, and the THEN in the same clause
    /// (instr.select.when, instr.select.case).
    pub(super) fn when(&mut self) -> Result<(), ParseError> {
        let Some(select) = self.blocks.select() else {
            return Err(self.error(errors::E9_1, []));
        };
        let kind = if self.blocks.has_case(select) {
            InstructionKind::WhenCase {
                values: self.parser.values(self.reader, &[keywords::THEN])?,
                false_target: None,
                exit: None,
            }
        } else {
            InstructionKind::When {
                condition: self.condition()?,
                false_target: None,
                exit: None,
            }
        };
        let instruction = self.before_then(kind);
        self.blocks.open_when(select, instruction);
        self.then_in_clause()
    }

    fn condition(&mut self) -> Result<ExprId, ParseError> {
        self.parser
            .condition(self.reader, &[keywords::THEN], errors::E35_929, [])
    }

    /// An IF or a WHEN of `kind`: the clause up to the THEN that comes next, or all of it
    /// without its semicolon (instr.trace.text).
    fn before_then(&self, kind: InstructionKind) -> Instruction {
        let mut clause_span = self.reader.clause().range();
        if let Some(then) = self.reader.peek() {
            clause_span.end = then.start();
        } else {
            let last = self.reader.clause().tokens().last();
            let last = last.expect("a clause has a token").end();
            clause_span.end =
                without_semicolon(self.reader.tokens().source(), last, clause_span.end);
        }
        Instruction { kind, clause_span }
    }

    /// Reads the THEN that ends the condition, when it stands in the same clause.
    fn then_in_clause(&mut self) -> Result<(), ParseError> {
        match self.reader.peek() {
            None => Ok(()),
            Some(_) => self.then(),
        }
    }

    /// Reads THEN, which stands alone in its clause.
    pub(super) fn then(&mut self) -> Result<(), ParseError> {
        let instruction = self.keyword_alone(InstructionKind::Then);
        self.blocks.then(instruction)
    }

    /// Reads ELSE, which stands alone in its clause.
    pub(super) fn else_(&mut self) -> Result<(), ParseError> {
        let instruction = self.keyword_alone(InstructionKind::Else { then_exit: None });
        self.blocks.else_(instruction)
    }
}

/// Where the text of a clause ends without its semicolon, for a clause that ends at `end`
/// and whose last token ends at `last`.
fn without_semicolon(source: &ProgramSource, last: usize, end: usize) -> usize {
    if source.span_bytes(end - 1..end) != Some(b";") {
        return end;
    }
    // A comment at the end of a line may end with a semicolon too.
    match after_token(source, last) {
        After::Semicolon(at) => at,
        _ => end,
    }
}

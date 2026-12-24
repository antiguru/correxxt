//! Labels, assignments, message instructions and commands, and the instructions that take
//! little more than an expression.

use correxxt_inventory::errors::{self, Msg};

use super::{BodyReader, id_of};
use crate::ast::{Guard, InstructionKind, NumericSetting, Trace, Use, UseTarget};
use crate::convert::{is_trace_setting, whole_number};
use crate::error::ParseError;
use crate::exprs::ExprId;
use crate::keywords;
use crate::operator::Operator;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, Token, TokenKind};

use super::report;

/// How many digits the number of a TRACE may have.
const TRACE_DIGITS: usize = 9;

impl<'t> BodyReader<'_, 't, '_, '_> {
    /// Reads a label, whose name is `name` (lex.clauses.label).
    pub(super) fn label(&mut self, name: &Token) -> Result<(), ParseError> {
        let name = self.name_of(name);
        if self.is_interpret {
            // instr.interpret.labels
            return Err(self.error(errors::E47_1, [name.into()]));
        }
        let instruction = self.whole(InstructionKind::Label { name: name.clone() });
        let (tokens, at) = (self.reader.tokens(), self.clause);
        let (parser, reader) = (&*self.parser, &*self.reader);
        let added = self.blocks.label(instruction, || {
            parser.shown(reader, report::first_in_stretch(tokens, at))
        });
        match added {
            Ok(index) => {
                self.labels.entry(name).or_insert(index);
                Ok(())
            }
            // The `::` of a clause that isn't one is met first.
            Err(_) if report::has_double_colon_after(tokens, at) => {
                Err(self.error(errors::E35_1, [b"::".to_vec()]))
            }
            Err(error) => Err(error),
        }
    }

    /// Reads an assignment to `name`, whose symbol is `id` (lex.clauses.assignment), also
    /// one with an operator before its `=` (lex.clauses.assignment.op).
    pub(super) fn assignment(
        &mut self,
        name: &Token,
        id: SymbolId,
        op: Option<Operator>,
    ) -> Result<(), ParseError> {
        debug_assert_eq!(name.symbol(), Some(id));
        self.parser.check_variable(self.reader, name)?;
        self.reader.next_token();
        self.reader.next_token();
        let target = self.parser.symbol(name);
        let read = op.map(|op| (op, self.parser.symbol(name)));
        let value = self.required_expression(errors::E35_918)?;
        let value = match read {
            Some((op, read)) => self.parser.binary(op, read, value),
            None => value,
        };
        self.add(InstructionKind::Assignment { target, value })
    }

    /// Reads a message instruction or a message assignment (instr.message.clause,
    /// instr.message.assign), and answers whether the clause is one. When it isn't, nothing
    /// has changed.
    pub(super) fn message(&mut self) -> Result<bool, ParseError> {
        let start = self.reader.position();
        let (exprs, level) = (self.parser.exprs().mark(), self.level());
        let Some(term) = self.parser.message(self.reader)? else {
            return Ok(false);
        };
        let value = match self.next_kind() {
            None => None,
            Some(TokenKind::Operator(Operator::Equal)) => Some(self.assigned(None)?),
            Some(TokenKind::Assignment(op)) => Some(self.assigned(Some((op, term)))?),
            Some(TokenKind::Operator(Operator::StrictEqual)) => {
                return Err(self.unexpected(errors::E35_1));
            }
            Some(_) => {
                self.parser.exprs_mut().rewind(exprs);
                if let (Some(required), Some(level)) = (self.parser.required_level(), level) {
                    *required = level;
                }
                self.reader.go_to(start);
                return Ok(false);
            }
        };
        self.add(InstructionKind::Message { term, value })?;
        Ok(true)
    }

    /// The level of the language that is needed so far, when it is collected.
    fn level(&mut self) -> Option<crate::RequiredLevel> {
        self.parser.required_level().copied()
    }

    /// Reads what a message assignment assigns, from its operator on. With `(op, term)` that
    /// is `term op value`, over a copy of the term (instr.message.assign.extended).
    fn assigned(&mut self, operation: Option<(Operator, ExprId)>) -> Result<ExprId, ParseError> {
        let operator = self.reader.position();
        self.reader.next_token();
        let read = operation.map(|(op, term)| (op, self.parser.exprs_mut().copy(term)));
        let Some(value) = self.expression()? else {
            // instr.message.error: the value is missed at the operator.
            self.reader.go_to(operator);
            return Err(self.unexpected(errors::E35_1));
        };
        Ok(match read {
            Some((op, read)) => self.parser.binary(op, read, value),
            None => value,
        })
    }

    /// Reads a command (lex.clauses.command).
    pub(super) fn command(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.add(InstructionKind::Command { expression })
    }

    // Expressions.

    /// Reads an expression up to the end of the clause, or `None` when it is missing.
    pub(super) fn expression(&mut self) -> Result<Option<ExprId>, ParseError> {
        self.parser.expression(self.reader, &[])
    }

    /// Reads an expression up to the end of the clause, or fails with `missing`.
    pub(super) fn required_expression(&mut self, missing: Msg<0>) -> Result<ExprId, ParseError> {
        let expression = self.expression()?;
        expression.ok_or_else(|| self.error(missing, []))
    }

    pub(super) fn say(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.add(InstructionKind::Say { expression })
    }

    pub(super) fn push(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.add(InstructionKind::Push { expression })
    }

    pub(super) fn queue(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.add(InstructionKind::Queue { expression })
    }

    /// Reads INTERPRET (instr.interpret.empty).
    pub(super) fn interpret(&mut self) -> Result<(), ParseError> {
        let expression = self.required_expression(errors::E35_912)?;
        self.add(InstructionKind::Interpret { expression })
    }

    /// Reads OPTIONS (instr.options.expression).
    pub(super) fn options(&mut self) -> Result<(), ParseError> {
        let expression = self.required_expression(errors::E35_913)?;
        self.add(InstructionKind::Options { expression })
    }

    /// Reads NOP (instr.nop.error).
    pub(super) fn nop(&mut self) -> Result<(), ParseError> {
        self.end_of_clause(errors::E21_901)?;
        self.add(InstructionKind::Nop)
    }

    // Instructions that leave something, which a FINALLY may not hold.

    /// Fails for an instruction with `keyword` that stands in a FINALLY and would leave it
    /// (instr.finally.static).
    pub(super) fn check_stays(&self, keyword: &str) -> Result<(), ParseError> {
        match self.blocks.leaves_finally(keyword, self.clause) {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub(super) fn exit(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.check_stays("EXIT")?;
        self.add(InstructionKind::Exit { expression })
    }

    pub(super) fn return_(&mut self) -> Result<(), ParseError> {
        let expression = self.expression()?;
        self.check_stays("RETURN")?;
        self.add(InstructionKind::Return { expression })
    }

    /// Reads REPLY, which no INTERPRET may hold (instr.interpret.loop).
    pub(super) fn reply(&mut self) -> Result<(), ParseError> {
        if self.is_interpret {
            return Err(self.error(errors::E99_924, []));
        }
        let expression = self.expression()?;
        self.check_stays("REPLY")?;
        self.add(InstructionKind::Reply { expression })
    }

    /// Reads LEAVE (instr.leave.name).
    pub(super) fn leave(&mut self) -> Result<(), ParseError> {
        let name = self.block_name(errors::E20_907, errors::E21_907)?;
        if self.blocks.selects_outside(name) {
            self.check_stays("LEAVE")?;
        }
        self.add(InstructionKind::Leave { name })
    }

    /// Reads ITERATE (instr.iterate.name).
    pub(super) fn iterate(&mut self) -> Result<(), ParseError> {
        let name = self.block_name(errors::E20_908, errors::E21_908)?;
        if self.blocks.selects_outside(name) {
            self.check_stays("ITERATE")?;
        }
        self.add(InstructionKind::Iterate { name })
    }

    /// Reads the name of a block up to the end of the clause, or `None` when there is none.
    /// `no_symbol` is the error for anything but a symbol in its place, and `more` that for
    /// a token after it.
    pub(super) fn block_name(
        &mut self,
        no_symbol: Msg<0>,
        more: Msg<1>,
    ) -> Result<Option<SymbolId>, ParseError> {
        if self.reader.peek().is_none() {
            return Ok(None);
        }
        let name = id_of(self.symbol(no_symbol)?);
        self.end_of_clause(more)?;
        Ok(Some(name))
    }

    // Settings.

    /// Reads NUMERIC (instr.numeric.syntax).
    pub(super) fn numeric(&mut self) -> Result<(), ParseError> {
        let Some(keyword) = self.next_symbol() else {
            return Err(self.unexpected(errors::E20_905));
        };
        let (setting, expression) = match keyword {
            keywords::DIGITS => {
                self.reader.next_token();
                (NumericSetting::Digits, self.expression()?)
            }
            keywords::FUZZ => {
                self.reader.next_token();
                (NumericSetting::Fuzz, self.expression()?)
            }
            keywords::FORM => {
                self.reader.next_token();
                self.numeric_form()?
            }
            _ => return Err(self.unexpected(errors::E25_15)),
        };
        self.add(InstructionKind::Numeric {
            setting,
            expression,
        })
    }

    /// Reads what follows NUMERIC FORM (instr.numeric.form).
    fn numeric_form(&mut self) -> Result<(NumericSetting, Option<ExprId>), ParseError> {
        let Some(token) = self.reader.peek() else {
            return Ok((NumericSetting::FormDefault, None));
        };
        let setting = match token.symbol() {
            None => return Ok((NumericSetting::FormValue, self.expression()?)),
            Some(keywords::VALUE) => {
                self.reader.next_token();
                let value = self.required_expression(errors::E35_917)?;
                return Ok((NumericSetting::FormValue, Some(value)));
            }
            Some(keywords::SCIENTIFIC) => NumericSetting::FormScientific,
            Some(keywords::ENGINEERING) => NumericSetting::FormEngineering,
            Some(_) => return Err(self.unexpected(errors::E25_11)),
        };
        self.reader.next_token();
        self.end_of_clause(errors::E21_911)?;
        Ok((setting, None))
    }

    /// Reads TRACE (instr.trace.syntax).
    pub(super) fn trace(&mut self) -> Result<(), ParseError> {
        let trace = match self.reader.peek() {
            None => Trace::Default,
            Some(token) if token.is_symbol(keywords::VALUE) => {
                self.reader.next_token();
                Trace::Value(self.required_expression(errors::E35_916)?)
            }
            Some(token) if token.is_name() => {
                let setting = self.trace_operand(token)?;
                match whole_number(&setting, TRACE_DIGITS) {
                    Some(count) => Trace::Skip(count),
                    None if is_trace_setting(&setting) => Trace::Setting(setting),
                    None => {
                        // Only the letter is wrong (bif.trace.letter).
                        let letter = setting.iter().copied().find(|&byte| byte != b'?');
                        return Err(self.error(errors::E24_1, [letter.into_iter().collect()]));
                    }
                }
            }
            Some(token) if matches!(token.kind(), TokenKind::Operator(op) if is_sign(op)) => {
                self.signed_trace()?
            }
            Some(_) => {
                let value = self.expression()?;
                Trace::Value(value.expect("an expression starts with this token"))
            }
        };
        self.add(InstructionKind::Trace(trace))
    }

    /// Reads the one symbol or string that TRACE takes, with nothing after it.
    fn trace_operand(&mut self, token: &Token) -> Result<Box<[u8]>, ParseError> {
        self.reader.next_token();
        self.end_of_clause(errors::E21_906)?;
        Ok(self.name_of(token))
    }

    /// Reads a number with its sign (instr.trace.number).
    fn signed_trace(&mut self) -> Result<Trace, ParseError> {
        let sign = self.next_kind();
        self.reader.next_token();
        let Some(token) = self.reader.peek().filter(|next| next.is_name()) else {
            return Err(self.unexpected(errors::E35_1));
        };
        let operand = self.trace_operand(token)?;
        let Some(count) = whole_number(&operand, TRACE_DIGITS) else {
            return Err(self.error(errors::E26_7, [operand.into()]));
        };
        Ok(Trace::Skip(
            if sign == Some(TokenKind::Operator(Operator::Subtract)) {
                -count
            } else {
                count
            },
        ))
    }

    /// Reads GUARD (instr.guard.syntax).
    pub(super) fn guard(&mut self) -> Result<(), ParseError> {
        if self.is_interpret {
            return Err(self.error(errors::E99_912, []));
        }
        let on = match self.next_symbol() {
            Some(keywords::ON) => true,
            Some(keywords::OFF) => false,
            _ => return Err(self.unexpected(errors::E25_913)),
        };
        self.reader.next_token();
        let mut guard = Guard {
            on,
            condition: None,
            watched: Vec::new(),
        };
        if self.pass(keywords::WHEN) {
            let condition = self
                .parser
                .condition(self.reader, &[], errors::E35_929, [])?;
            guard.condition = Some(condition);
            guard.watched = self.watched(condition);
            if guard.watched.is_empty() {
                return Err(self.error(errors::E99_913, []));
            }
        } else {
            self.end_of_clause(errors::E25_912)?;
        }
        self.add(InstructionKind::Guard(Box::new(guard)))
    }

    // USE.

    /// Reads USE ARG, USE STRICT ARG or USE LOCAL (instr.use.syntax).
    pub(super) fn use_(&mut self) -> Result<(), ParseError> {
        let strict = match self.next_symbol() {
            Some(keywords::ARG) => false,
            Some(keywords::STRICT) => true,
            Some(keywords::LOCAL) => {
                self.reader.next_token();
                return self.use_local();
            }
            _ => return Err(self.unexpected(errors::E25_905)),
        };
        self.reader.next_token();
        if strict && !self.pass(keywords::ARG) {
            return Err(self.unexpected(errors::E25_929));
        }
        let mut targets = Vec::new();
        let mut allow_optionals = false;
        while let Some(token) = self.reader.peek() {
            let target = match token.kind() {
                TokenKind::Comma => {
                    self.reader.next_token();
                    targets.push(None);
                    continue;
                }
                _ if self.is_ellipsis() => {
                    // instr.use.ellipsis
                    self.reader.next_token();
                    if self.reader.peek().is_some() {
                        return Err(self.error(errors::E99_930, []));
                    }
                    allow_optionals = true;
                    break;
                }
                TokenKind::Operator(Operator::GreaterThan | Operator::LessThan) => self.alias()?,
                _ => self.argument()?,
            };
            targets.push(Some(target));
            self.reader.next_token();
        }
        self.add(InstructionKind::Use(Box::new(Use::Arg {
            strict,
            allow_optionals,
            targets,
        })))
    }

    fn is_ellipsis(&self) -> bool {
        self.next_symbol()
            .is_some_and(|id| self.parser.symbols().name(id) == "...")
    }

    /// Reads a target that is an alias, from its `>` or `<` up to the comma or the end after
    /// it (instr.use.reference).
    fn alias(&mut self) -> Result<UseTarget, ParseError> {
        self.reader.next_token();
        let token = self.reader.peek().filter(|token| {
            matches!(
                token.kind(),
                TokenKind::Symbol(SymbolKind::Simple | SymbolKind::Stem)
            )
        });
        let Some(token) = token else {
            return Err(self.unexpected(errors::E20_931));
        };
        self.reader.next_token();
        let target = self.parser.symbol(token);
        match self.next_kind() {
            None | Some(TokenKind::Comma) => Ok(UseTarget {
                target,
                default: None,
                alias: true,
            }),
            Some(TokenKind::Operator(Operator::Equal)) => Err(self.error(errors::E99_950, [])),
            Some(_) => Err(self.unexpected(errors::E46_902)),
        }
    }

    /// Reads any other target with its default, up to the comma or the end after it
    /// (instr.use.default).
    fn argument(&mut self) -> Result<UseTarget, ParseError> {
        let Some(target) = self.parser.target(self.reader)? else {
            return Err(self.unexpected(errors::E89_1));
        };
        let mut default = None;
        if self.next_kind() == Some(TokenKind::Operator(Operator::Equal)) {
            self.reader.next_token();
            let value = self.parser.constant_expression(self.reader)?;
            default = Some(value.ok_or_else(|| self.error(errors::E35_930, []))?);
        }
        match self.next_kind() {
            None | Some(TokenKind::Comma) => Ok(UseTarget {
                target,
                default,
                alias: false,
            }),
            // The default is one term.
            Some(_) if default.is_some() => Err(self.error(errors::E35_930, [])),
            Some(_) => Err(self.unexpected(errors::E46_903)),
        }
    }
}

/// Whether `op` is a sign.
pub(super) fn is_sign(op: Operator) -> bool {
    matches!(op, Operator::Plus | Operator::Subtract)
}

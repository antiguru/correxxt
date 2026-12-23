//! PARSE, ARG and PULL with their templates.

use correxxt_inventory::errors;

use super::{BodyReader, id_of};
use crate::ast::{InstructionKind, Parse, ParseSource, ParseTrigger, TriggerPlace};
use crate::error::ParseError;
use crate::exprs::ExprId;
use crate::keywords;
use crate::operator::Operator;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, TokenKind};

impl BodyReader<'_, '_, '_, '_> {
    /// Reads PARSE: the case keywords, the source and the templates (instr.parse.form).
    pub(super) fn parse(&mut self) -> Result<(), ParseError> {
        let (mut upper, mut lower, mut caseless) = (false, false, false);
        // instr.parse.options
        let keyword = loop {
            let Some(keyword) = self.next_symbol() else {
                return Err(self.error(errors::E20_903, []));
            };
            match keyword {
                keywords::UPPER if !upper && !lower => upper = true,
                keywords::LOWER if !upper && !lower => lower = true,
                keywords::CASELESS if !caseless => caseless = true,
                _ => break keyword,
            }
            self.reader.next_token();
        };
        let source = match keyword {
            keywords::ARG => ParseSource::Arg,
            keywords::LINEIN => ParseSource::LineIn,
            keywords::PULL => ParseSource::Pull,
            keywords::SOURCE => ParseSource::Source,
            keywords::VERSION => ParseSource::Version,
            keywords::VAR => {
                self.reader.next_token();
                let id = self.variable_after_var()?;
                ParseSource::Var(id)
            }
            keywords::VALUE => {
                self.reader.next_token();
                let value = self.parser.expression(self.reader, &[keywords::WITH])?;
                if !self.next_is(keywords::WITH) {
                    return Err(self.error(errors::E38_3, []));
                }
                ParseSource::Value(value)
            }
            _ => return Err(self.unexpected(errors::E25_12)),
        };
        // The last token of the source.
        self.reader.next_token();
        let template = self.templates()?;
        self.add(InstructionKind::Parse(Box::new(Parse {
            source,
            upper,
            lower,
            caseless,
            template,
        })))
    }

    /// Checks the variable that comes after VAR, and leaves the reader before it.
    fn variable_after_var(&self) -> Result<SymbolId, ParseError> {
        let token = self.reader.peek().filter(|next| next.symbol().is_some());
        let token = token.ok_or_else(|| self.error(errors::E20_904, []))?;
        self.parser.check_variable(self.reader, token)?;
        Ok(id_of(token))
    }

    /// Reads ARG, a PARSE UPPER ARG (instr.arg.short).
    pub(super) fn arg(&mut self) -> Result<(), ParseError> {
        let parse = self.short_parse(ParseSource::Arg)?;
        self.add(InstructionKind::Arg(parse))
    }

    /// Reads PULL, a PARSE UPPER PULL.
    pub(super) fn pull(&mut self) -> Result<(), ParseError> {
        let parse = self.short_parse(ParseSource::Pull)?;
        self.add(InstructionKind::Pull(parse))
    }

    fn short_parse(&mut self, source: ParseSource) -> Result<Box<Parse>, ParseError> {
        Ok(Box::new(Parse {
            source,
            upper: true,
            lower: false,
            caseless: false,
            template: self.templates()?,
        }))
    }

    /// Reads templates up to the end of the clause (parse.index.elements): the parts of all
    /// of them, with `None` for a comma between two.
    fn templates(&mut self) -> Result<Vec<Option<ParseTrigger>>, ParseError> {
        let mut parts = Vec::new();
        let mut targets = Vec::new();
        while let Some(token) = self.reader.peek() {
            let place = match token.kind() {
                TokenKind::Comma => {
                    self.reader.next_token();
                    end_template(&mut parts, &mut targets);
                    parts.push(None);
                    continue;
                }
                _ if self.is_period() => {
                    // parse.templates.period
                    self.reader.next_token();
                    targets.push(None);
                    continue;
                }
                TokenKind::Symbol(SymbolKind::Constant) => {
                    self.reader.next_token();
                    TriggerPlace::At(self.parser.symbol(token))
                }
                TokenKind::Symbol(_) => {
                    let target = self.parser.target(self.reader)?;
                    targets.push(Some(target.expect("a symbol is a target or an error")));
                    continue;
                }
                TokenKind::String => {
                    let value = self.parser.constant_expression(self.reader)?;
                    TriggerPlace::Text(value.expect("a string is an expression"))
                }
                TokenKind::LeftParenthesis => TriggerPlace::Text(self.pattern()?),
                TokenKind::Operator(op) => {
                    let place = match op {
                        Operator::Equal => TriggerPlace::At,
                        Operator::Plus => TriggerPlace::Forward,
                        Operator::Subtract => TriggerPlace::Backward,
                        Operator::GreaterThan => TriggerPlace::LengthForward,
                        Operator::LessThan => TriggerPlace::LengthBackward,
                        _ => return Err(self.unexpected(errors::E38_1)),
                    };
                    self.reader.next_token();
                    place(self.position()?)
                }
                _ => return Err(self.unexpected(errors::E38_1)),
            };
            parts.push(Some(ParseTrigger {
                targets: std::mem::take(&mut targets),
                place,
            }));
        }
        end_template(&mut parts, &mut targets);
        Ok(parts)
    }

    /// Whether a period alone comes next.
    fn is_period(&self) -> bool {
        self.next_symbol()
            .is_some_and(|id| self.parser.symbols().name(id) == ".")
    }

    /// Reads the number or the expression in parentheses of a position, after its sign
    /// (parse.patterns.syntax).
    fn position(&mut self) -> Result<ExprId, ParseError> {
        match self.reader.peek() {
            None => Err(self.error(errors::E38_901, [])),
            Some(token) if token.kind() == TokenKind::LeftParenthesis => self.pattern(),
            Some(token)
                if matches!(
                    token.kind(),
                    TokenKind::Symbol(SymbolKind::Constant | SymbolKind::Environment)
                ) =>
            {
                self.reader.next_token();
                Ok(self.parser.symbol(token))
            }
            Some(_) => Err(self.unexpected(errors::E38_2)),
        }
    }

    /// Reads an expression in parentheses, which may not be missing.
    fn pattern(&mut self) -> Result<ExprId, ParseError> {
        let value = self.parser.parenthesized(self.reader)?;
        value.ok_or_else(|| self.error(errors::E35_931, []))
    }
}

/// Ends a template: the targets since its last trigger take the rest of the string.
fn end_template(parts: &mut Vec<Option<ParseTrigger>>, targets: &mut Vec<Option<ExprId>>) {
    if !targets.is_empty() {
        parts.push(Some(ParseTrigger {
            targets: std::mem::take(targets),
            place: TriggerPlace::Rest,
        }));
    }
}

//! The instructions that name conditions: CALL and SIGNAL with ON and OFF, RAISE, THROW and
//! CATCH.

use correxxt_inventory::errors::{self, Msg};

use super::instructions::is_sign;
use super::{BodyReader, id_of};
use crate::ast::{
    Call, Catch, CatchCode, CatchCondition, ConditionTrap, InstructionKind, Raise, RaiseResult,
    Signal,
};
use crate::convert::{is_catch_code, is_number};
use crate::error::ParseError;
use crate::exprs::{ExprId, NodeKind};
use crate::keywords;
use crate::level::LanguageLevel;
use crate::operator::Operator;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, TokenKind};

/// The conditions that CALL ON traps, besides USER ones (instr.call.on).
const OF_CALL: &[SymbolId] = &[
    keywords::ANY,
    keywords::ERROR,
    keywords::FAILURE,
    keywords::HALT,
    keywords::NOTREADY,
];

/// The conditions that SIGNAL ON traps and CATCH takes, besides USER ones (instr.signal.on,
/// instr.catch.conditions).
const OF_SIGNAL: &[SymbolId] = &[
    keywords::ANY,
    keywords::ERROR,
    keywords::FAILURE,
    keywords::HALT,
    keywords::LOSTDIGITS,
    keywords::NOMETHOD,
    keywords::NOSTRING,
    keywords::NOTREADY,
    keywords::NOVALUE,
    keywords::SYNTAX,
];

/// The words after RAISE and THROW, besides USER (instr.raise.form, instr.throw.form).
const RAISED: &[SymbolId] = &[
    keywords::ERROR,
    keywords::FAILURE,
    keywords::HALT,
    keywords::LOSTDIGITS,
    keywords::NOMETHOD,
    keywords::NOSTRING,
    keywords::NOTREADY,
    keywords::NOVALUE,
    keywords::PROPAGATE,
    keywords::SYNTAX,
];

/// The errors in which CALL ON and SIGNAL ON differ.
struct TrapErrors {
    /// A word that is no condition after ON.
    on: Msg<1>,
    /// One after OFF.
    off: Msg<1>,
    /// A word other than NAME after the condition.
    name: Msg<1>,
}

/// The errors in which RAISE and THROW differ (instr.raise.errors, instr.throw.errors).
struct RaiseErrors {
    no_symbol: Msg<0>,
    no_condition: Msg<1>,
    option: Msg<1>,
    description: Msg<0>,
    additional: Msg<0>,
}

impl BodyReader<'_, '_, '_, '_> {
    /// Reads the name of a condition: one of `conditions`, or USER with a name, which
    /// belongs to it (cond.index.names). `no_symbol` is the error for anything but a symbol,
    /// and `other` that for another one.
    fn condition_name(
        &mut self,
        conditions: &[SymbolId],
        no_symbol: Msg<0>,
        other: Msg<1>,
    ) -> Result<(SymbolId, Box<[u8]>), ParseError> {
        let Some(word) = self.next_symbol() else {
            return Err(self.error(no_symbol, []));
        };
        if word != keywords::USER && !conditions.contains(&word) {
            return Err(self.unexpected(other));
        }
        self.reader.next_token();
        let mut name = self.name(word);
        if word == keywords::USER {
            let user = id_of(self.symbol(errors::E20_915)?);
            name = [&*name, b" ", &*self.name(user)].concat().into();
        }
        Ok((word, name))
    }

    // CALL and SIGNAL.

    /// Reads CALL (instr.call.error).
    pub(super) fn call(&mut self) -> Result<(), ParseError> {
        let Some(token) = self.reader.peek() else {
            return Err(self.error(errors::E19_2, []));
        };
        let call = match token.kind() {
            TokenKind::Symbol(_)
                if self
                    .reader
                    .peek_nth(1)
                    .is_some_and(|next| next.kind() == TokenKind::Colon) =>
            {
                // instr.call.qualified
                self.reader.next_token();
                self.reader.next_token();
                let Some(name) = self.next_symbol() else {
                    return Err(self.unexpected(errors::E20_922));
                };
                self.reader.next_token();
                Call::Qualified {
                    namespace: id_of(token),
                    name,
                    args: self.parser.arguments(self.reader)?,
                }
            }
            TokenKind::Symbol(_) if token.is_symbol(keywords::ON) => self.call_trap(true)?,
            TokenKind::Symbol(_) if token.is_symbol(keywords::OFF) => self.call_trap(false)?,
            TokenKind::Symbol(_) | TokenKind::String => {
                self.reader.next_token();
                let name = self.name_of(token);
                let literal = token.kind() == TokenKind::String;
                let args = self.parser.arguments(self.reader)?;
                if let Some(required) = self.parser.required_level() {
                    if literal {
                        required.call_by_string(&name, args.len());
                    } else {
                        required.call_by_symbol(&name, args.len());
                    }
                }
                Call::Named {
                    name,
                    literal,
                    args,
                }
            }
            TokenKind::LeftParenthesis => {
                // instr.call.expr
                let target = self.parser.parenthesized(self.reader)?;
                Call::Dynamic {
                    target: target.ok_or_else(|| self.error(errors::E35_932, []))?,
                    args: self.parser.arguments(self.reader)?,
                }
            }
            _ => return Err(self.error(errors::E19_2, [])),
        };
        self.add(InstructionKind::Call(Box::new(call)))
    }

    /// Reads what follows CALL from ON or OFF on (instr.call.on.error).
    fn call_trap(&mut self, on: bool) -> Result<Call, ParseError> {
        let trap = self.trap(
            on,
            OF_CALL,
            &TrapErrors {
                on: errors::E25_1,
                off: errors::E25_2,
                name: errors::E25_914,
            },
        )?;
        if let (Some(label), Some(required)) = (&trap.label, self.parser.required_level()) {
            required.call_by_symbol(label, 0);
        }
        Ok(Call::Trap(trap))
    }

    /// Reads SIGNAL (instr.signal.syntax).
    pub(super) fn signal(&mut self) -> Result<(), ParseError> {
        let trap_errors = TrapErrors {
            on: errors::E25_3,
            off: errors::E25_4,
            name: errors::E25_915,
        };
        let signal = match self.reader.peek() {
            None => return Err(self.error(errors::E19_4, [])),
            Some(token) if token.is_symbol(keywords::ON) => {
                Signal::Trap(self.trap(true, OF_SIGNAL, &trap_errors)?)
            }
            Some(token) if token.is_symbol(keywords::OFF) => {
                Signal::Trap(self.trap(false, OF_SIGNAL, &trap_errors)?)
            }
            Some(token) if token.is_symbol(keywords::VALUE) => {
                // instr.signal.value
                self.reader.next_token();
                Signal::Value(self.required_expression(errors::E35_915)?)
            }
            Some(token) if token.is_name() => {
                self.reader.next_token();
                self.end_of_clause(errors::E21_905)?;
                Signal::Label(self.name_of(token))
            }
            Some(_) => {
                let value = self.expression()?;
                Signal::Value(value.expect("an expression starts with this token"))
            }
        };
        if !matches!(signal, Signal::Trap(_)) {
            self.check_stays("SIGNAL")?;
        }
        self.add(InstructionKind::Signal(Box::new(signal)))
    }

    /// Reads ON or OFF, which comes next, and the condition with the label after NAME
    /// (instr.signal.on.error).
    fn trap(
        &mut self,
        on: bool,
        conditions: &[SymbolId],
        errors: &TrapErrors,
    ) -> Result<ConditionTrap, ParseError> {
        self.reader.next_token();
        let (no_symbol, other) = if on {
            (errors::E20_911, errors.on)
        } else {
            (errors::E20_912, errors.off)
        };
        let (word, condition) = self.condition_name(conditions, no_symbol, other)?;
        if !on {
            self.end_of_clause(errors::E21_904)?;
            return Ok(ConditionTrap {
                on,
                condition,
                label: None,
            });
        }
        let label = if self.reader.peek().is_none() {
            // A USER condition goes to the label of its name alone.
            match word {
                keywords::USER => condition[b"USER ".len()..].into(),
                _ => condition.clone(),
            }
        } else if self.pass(keywords::NAME) {
            let name = self.reader.next_token().filter(|name| name.is_name());
            let name = name.ok_or_else(|| self.error(errors::E19_3, []))?;
            self.end_of_clause(errors::E21_903)?;
            self.name_of(name)
        } else {
            return Err(self.unexpected(errors.name));
        };
        Ok(ConditionTrap {
            on,
            condition,
            label: Some(label),
        })
    }

    // RAISE and THROW.

    /// Reads RAISE (instr.raise.form).
    pub(super) fn raise(&mut self) -> Result<(), ParseError> {
        let raise = self.raised(
            true,
            &RaiseErrors {
                no_symbol: errors::E20_914,
                no_condition: errors::E25_906,
                option: errors::E25_907,
                description: errors::E35_922,
                additional: errors::E35_923,
            },
        )?;
        self.add(InstructionKind::Raise(Box::new(raise)))
    }

    /// Reads THROW (instr.throw.form).
    pub(super) fn throw(&mut self) -> Result<(), ParseError> {
        let raise = self.raised(
            false,
            &RaiseErrors {
                no_symbol: errors::E20_937,
                no_condition: errors::E25_940,
                option: errors::E25_941,
                description: errors::E35_938,
                additional: errors::E35_939,
            },
        )?;
        self.needs(LanguageLevel::V6_07);
        self.add(InstructionKind::Throw(Box::new(raise)))
    }

    /// Reads the condition and the options of RAISE or THROW. `may_leave` tells whether
    /// RETURN and EXIT are options.
    fn raised(&mut self, may_leave: bool, errors: &RaiseErrors) -> Result<Raise, ParseError> {
        let (word, condition) =
            self.condition_name(RAISED, errors.no_symbol, errors.no_condition)?;
        let rc = match word {
            keywords::ERROR | keywords::FAILURE => Some(self.return_code()?),
            keywords::SYNTAX => Some(self.required_constant()?),
            _ => None,
        };
        let mut raise = Raise {
            condition,
            propagate: word == keywords::PROPAGATE,
            rc,
            description: None,
            additional: None,
            array: None,
            result: None,
        };
        while self.reader.peek().is_some() {
            match self.next_symbol() {
                Some(keywords::DESCRIPTION) => {
                    if raise.description.is_some() {
                        return Err(self.error(errors::E25_908, []));
                    }
                    self.reader.next_token();
                    raise.description = Some(self.constant(errors.description)?);
                }
                Some(option @ (keywords::ADDITIONAL | keywords::ARRAY)) => {
                    if raise.additional.is_some() || raise.array.is_some() {
                        return Err(self.error(errors::E25_909, []));
                    }
                    self.reader.next_token();
                    if option == keywords::ARRAY {
                        raise.array = Some(self.array()?);
                    } else {
                        raise.additional = Some(self.constant(errors.additional)?);
                    }
                }
                Some(option @ (keywords::RETURN | keywords::EXIT)) if may_leave => {
                    if raise.result.is_some() {
                        return Err(self.error(errors::E25_911, []));
                    }
                    self.check_stays("RAISE")?;
                    self.reader.next_token();
                    raise.result = Some(RaiseResult {
                        exit: option == keywords::EXIT,
                        value: self.parser.constant_expression(self.reader)?,
                    });
                }
                _ => return Err(self.unexpected(errors.option)),
            }
        }
        Ok(raise)
    }

    /// Reads a constant expression, or fails with `missing` when there is none.
    pub(super) fn constant(&mut self, missing: Msg<0>) -> Result<ExprId, ParseError> {
        let value = self.parser.constant_expression(self.reader)?;
        value.ok_or_else(|| self.error(missing, []))
    }

    /// Reads the constant expression after a condition, which may not be missing.
    fn required_constant(&mut self) -> Result<ExprId, ParseError> {
        let value = self.parser.constant_expression(self.reader)?;
        value.ok_or_else(|| self.unexpected(errors::E35_1))
    }

    /// Reads the code of ERROR or FAILURE: a constant expression, or a number with a sign
    /// (instr.raise.signed).
    fn return_code(&mut self) -> Result<ExprId, ParseError> {
        let Some(sign) = self.reader.peek() else {
            return Err(self.unexpected(errors::E35_1));
        };
        let TokenKind::Operator(op) = sign.kind() else {
            return self.required_constant();
        };
        if !is_sign(op) {
            return self.required_constant();
        }
        let (code, end) = self.signed_number()?;
        let exprs = self.parser.exprs_mut();
        let code = exprs.push_bytes(&code);
        Ok(exprs.push(NodeKind::Literal(code), sign.start()..end))
    }

    /// Reads a sign, which comes next, and the constant symbol after it that is a number.
    /// Answers the code that it stands for, and the end of the symbol
    /// (instr.catch.code, instr.raise.signed).
    fn signed_number(&mut self) -> Result<(Box<[u8]>, usize), ParseError> {
        let is_minus = self.next_kind() == Some(TokenKind::Operator(Operator::Subtract));
        self.reader.next_token();
        let number = self
            .reader
            .peek()
            .filter(|next| next.kind() == TokenKind::Symbol(SymbolKind::Constant))
            .map(|number| (self.name_of(number), number.end()))
            .filter(|(number, _)| is_number(number));
        let Some((number, end)) = number else {
            return Err(self.unexpected(errors::E35_1));
        };
        self.reader.next_token();
        let sign: &[u8] = if is_minus { b"-" } else { b"" };
        Ok(([sign, &*number].concat().into(), end))
    }

    /// Reads the list after ARRAY (instr.raise.errors, instr.forward.syntax).
    pub(super) fn array(&mut self) -> Result<Vec<Option<ExprId>>, ParseError> {
        if self.next_kind() != Some(TokenKind::LeftParenthesis) {
            return Err(self.error(errors::E35_924, []));
        }
        self.parser.parenthesized_arguments(self.reader)
    }

    // CATCH.

    /// Reads CATCH with its variable and its conditions (instr.catch.form,
    /// instr.catch.errors).
    pub(super) fn catch(&mut self) -> Result<(), ParseError> {
        let mut variable = None;
        let equal = self.reader.peek_nth(1);
        if let Some(token) = self.reader.peek().filter(|next| next.symbol().is_some())
            && equal.is_some_and(|next| next.kind() == TokenKind::Operator(Operator::Equal))
        {
            // instr.catch.variable
            self.parser.check_variable(self.reader, token)?;
            variable = Some(self.parser.symbol(token));
            self.reader.next_token();
            self.reader.next_token();
        }
        let mut conditions = Vec::new();
        loop {
            let (word, name) = self.condition_name(OF_SIGNAL, errors::E20_936, errors::E25_939)?;
            let code = match word {
                keywords::SYNTAX | keywords::ERROR | keywords::FAILURE => {
                    self.catch_code(word == keywords::SYNTAX)?
                }
                _ => None,
            };
            conditions.push(CatchCondition { name, code });
            match self.next_kind() {
                None => break,
                Some(TokenKind::Comma) => self.reader.next_token(),
                Some(_) => return Err(self.unexpected(errors::E21_904)),
            };
        }
        self.needs(LanguageLevel::V6_07);
        let instruction = self.whole(InstructionKind::Catch(Box::new(Catch {
            variable,
            conditions,
            block: None,
        })));
        self.blocks.catch(instruction)
    }

    /// Reads the code after SYNTAX, ERROR or FAILURE, if there is one (instr.catch.code).
    fn catch_code(&mut self, is_syntax: bool) -> Result<Option<CatchCode>, ParseError> {
        let Some(token) = self.reader.peek() else {
            return Ok(None);
        };
        let code = match token.kind() {
            TokenKind::Comma => return Ok(None),
            TokenKind::Symbol(SymbolKind::Simple) => {
                self.reader.next_token();
                return Ok(Some(CatchCode::Variable(id_of(token))));
            }
            TokenKind::String => {
                self.reader.next_token();
                self.name_of(token)
            }
            TokenKind::Symbol(_) if self.is_like_number(token) => {
                let code = self.name_of(token);
                // For SYNTAX the check below has an error of its own.
                if !is_syntax && !is_number(&code) {
                    return Err(self.unexpected(errors::E35_1));
                }
                self.reader.next_token();
                code
            }
            TokenKind::Operator(op) if is_sign(op) && !is_syntax => self.signed_number()?.0,
            _ => return Err(self.unexpected(errors::E35_1)),
        };
        if is_syntax && !is_catch_code(&code) {
            return Err(self.error(errors::E35_937, [code.into()]));
        }
        Ok(Some(CatchCode::Literal(code)))
    }
}

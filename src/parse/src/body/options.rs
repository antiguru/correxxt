//! ADDRESS and FORWARD, whose options come in any order.

use correxxt_inventory::errors;

use super::{BodyReader, id_of};
use crate::ast::{Address, AddressIo, Forward, InstructionKind, OutputOption, Redirection};
use crate::error::ParseError;
use crate::keywords;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, TokenKind};

/// The keyword that ends the expression of an ADDRESS.
const WITH: &[SymbolId] = &[keywords::WITH];

impl BodyReader<'_, '_, '_, '_> {
    // ADDRESS.

    /// Reads ADDRESS (instr.address.form.bare and the rules after it).
    pub(super) fn address(&mut self) -> Result<(), ParseError> {
        let mut address = Address::default();
        match self.reader.peek() {
            None => {}
            Some(token) if token.is_symbol(keywords::VALUE) => {
                self.reader.next_token();
                let value = self.parser.expression(self.reader, WITH)?;
                let value = value.ok_or_else(|| self.error(errors::E35_914, []))?;
                address.dynamic = Some(value);
            }
            Some(token) if token.is_name() => {
                self.reader.next_token();
                address.environment = Some(self.name_of(token));
                // instr.address.command
                address.command = self.parser.expression(self.reader, WITH)?;
            }
            Some(_) => address.dynamic = self.parser.expression(self.reader, WITH)?,
        }
        if self.pass(keywords::WITH) {
            address.io = Some(Box::new(self.redirections()?));
        }
        self.add(InstructionKind::Address(Box::new(address)))
    }

    /// Reads the redirections after WITH up to the end of the clause
    /// (instr.address.with.syntax, instr.address.with.error).
    fn redirections(&mut self) -> Result<AddressIo, ParseError> {
        let mut io = AddressIo::default();
        loop {
            let (stream, option, twice) = match self.next_symbol() {
                Some(keywords::INPUT) => (&mut io.input, None, errors::E25_930),
                Some(keywords::OUTPUT) => {
                    (&mut io.output, Some(&mut io.output_option), errors::E25_931)
                }
                Some(keywords::ERROR) => {
                    (&mut io.error, Some(&mut io.error_option), errors::E25_932)
                }
                Some(_) => return Err(self.unexpected(errors::E25_934)),
                None => return Err(self.error(errors::E20_933, [])),
            };
            if *stream != Redirection::Default {
                return Err(self.error(twice, []));
            }
            self.reader.next_token();
            let mut replaces_or_appends = false;
            if let Some(option) = option {
                *option = match self.next_symbol() {
                    Some(keywords::APPEND) => OutputOption::Append,
                    Some(keywords::REPLACE) => OutputOption::Replace,
                    _ => OutputOption::Default,
                };
                if *option != OutputOption::Default {
                    self.reader.next_token();
                    replaces_or_appends = true;
                }
            }
            *stream = self.redirection(!replaces_or_appends)?;
            if self.reader.peek().is_none() {
                return Ok(io);
            }
        }
    }

    /// Reads where one stream goes. `may_be_normal` tells whether NORMAL may come here.
    fn redirection(&mut self, may_be_normal: bool) -> Result<Redirection, ParseError> {
        let keyword = self.next_symbol();
        match keyword {
            Some(keywords::NORMAL) if may_be_normal => {
                self.reader.next_token();
                Ok(Redirection::Normal)
            }
            Some(keywords::STEM) => {
                self.reader.next_token();
                let stem = self.reader.next_token();
                let stem = stem.filter(|stem| stem.kind() == TokenKind::Symbol(SymbolKind::Stem));
                let stem = stem.ok_or_else(|| self.error(errors::E20_932, []))?;
                Ok(Redirection::Stem(id_of(stem)))
            }
            Some(keywords::STREAM | keywords::USING) => {
                self.reader.next_token();
                let is_stream = keyword == Some(keywords::STREAM);
                let word = if is_stream { "STREAM" } else { "USING" };
                let target = self.parser.constant_expression(self.reader)?;
                let target = target.ok_or_else(|| {
                    self.error(errors::E35_935, [word.into(), b"ADDRESS".to_vec()])
                })?;
                Ok(if is_stream {
                    Redirection::Stream(target)
                } else {
                    Redirection::Using(target)
                })
            }
            _ => Err(self.unexpected(errors::E25_933)),
        }
    }

    // FORWARD.

    /// Reads FORWARD (instr.forward.options, instr.forward.syntax).
    pub(super) fn forward(&mut self) -> Result<(), ParseError> {
        if self.is_interpret {
            return Err(self.error(errors::E99_923, []));
        }
        let mut forward = Forward::default();
        while self.reader.peek().is_some() {
            let (option, missing, twice) = match self.next_symbol() {
                Some(keywords::CONTINUE) => {
                    if forward.continue_ {
                        return Err(self.error(errors::E25_919, []));
                    }
                    self.reader.next_token();
                    forward.continue_ = true;
                    continue;
                }
                Some(keywords::ARRAY) => {
                    if forward.arguments.is_some() || forward.array.is_some() {
                        return Err(self.error(errors::E25_918, []));
                    }
                    self.reader.next_token();
                    forward.array = Some(self.array()?);
                    continue;
                }
                Some(keywords::ARGUMENTS) => {
                    if forward.array.is_some() {
                        return Err(self.error(errors::E25_918, []));
                    }
                    (&mut forward.arguments, errors::E35_926, errors::E25_918)
                }
                Some(keywords::TO) => (&mut forward.to, errors::E35_925, errors::E25_917),
                Some(keywords::MESSAGE) => (&mut forward.message, errors::E35_927, errors::E25_922),
                Some(keywords::CLASS) => (&mut forward.class, errors::E35_928, errors::E25_921),
                _ => return Err(self.unexpected(errors::E25_916)),
            };
            if option.is_some() {
                return Err(self.error(twice, []));
            }
            self.reader.next_token();
            *option = Some(self.constant(missing)?);
        }
        let continues = forward.continue_;
        if !continues {
            self.check_stays("FORWARD")?;
        }
        self.add(InstructionKind::Forward(Box::new(forward)))?;
        if !continues {
            self.blocks.note_forward();
        }
        Ok(())
    }
}

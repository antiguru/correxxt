//! Reads `::METHOD` and `::ATTRIBUTE`, and the string of EXTERNAL.

use correxxt_inventory::errors::{self, Msg};

use super::{Group, Member, Reading, access_of};
use crate::ast::{
    AttributeDirective, AttributeStyle, ExternalSpec, GuardOption, MethodDirective, Protection,
};
use crate::character::{is_blank, is_symbol_character};
use crate::error::ParseError;
use crate::keywords;
use crate::symbols::SymbolId;

/// The most characters that the name of a variable has (lex.symbols.length).
const LONGEST_NAME: usize = 250;

/// The options that `::METHOD` and `::ATTRIBUTE` share (dir.method.options).
#[derive(Default)]
struct Options<'t> {
    class: Group,
    access: Group,
    guard: Group,
    protection: Group,
    /// ABSTRACT, EXTERNAL or DELEGATE.
    kind: Group,
    code: Code<'t>,
}

/// Where the code of a method comes from.
#[derive(Copy, Clone, Default)]
enum Code<'t> {
    /// The clauses after the directive, or for an attribute the interpreter.
    #[default]
    Own,
    Abstract,
    /// The library that the string names.
    External(&'t [u8]),
    /// The object that the variable holds.
    Delegate(SymbolId),
}

impl<'t> Reading<'_, 't, '_> {
    /// dir.method.name, dir.method.options
    pub(super) fn method(&mut self) -> Result<MethodDirective, ParseError> {
        let name = self.required_name(errors::E19_902)?;
        let (mut options, mut attribute) = (Options::default(), Group::None);
        while let Some(token) = self.reader.next_token() {
            match token.symbol() {
                Some(word @ keywords::ATTRIBUTE) => self.choose(&mut attribute, word)?,
                Some(word) if self.member_option(&mut options, word)? => {}
                _ => return Err(self.unexpected(errors::E25_902, token)),
            }
        }
        let is_attribute = attribute.is_some();
        let is_class = self.is_class_method(&options)?;
        let member = match is_attribute {
            true => Member::Attribute,
            false => Member::Method,
        };
        if !self.earlier.names.add_method(&name, is_class, member) {
            return Err(self.error(errors::E99_902, []));
        }
        let (mut external, mut delegate, mut body) = (None, None, None);
        match options.code {
            // dir.method.delegate
            Code::Delegate(property) => {
                delegate = Some(self.property(property)?);
                self.refuse_code(errors::E99_946)?;
                if is_attribute {
                    self.add_setter(&name, is_class, errors::E99_902)?;
                }
            }
            // dir.method.attribute
            code if is_attribute => {
                self.add_setter(&name, is_class, errors::E99_902)?;
                self.refuse_code(errors::E99_934)?;
                match code {
                    Code::External(text) => external = Some(self.external(text)?),
                    Code::Own => self.check_variable(&name)?,
                    Code::Abstract | Code::Delegate(_) => {}
                }
            }
            // dir.method.abstract
            Code::Abstract => self.refuse_code(errors::E99_933)?,
            // dir.method.external
            Code::External(text) => {
                external = Some(self.external(text)?);
                self.refuse_code(errors::E99_936)?;
            }
            // dir.method.create
            Code::Own => body = Some(self.code()?),
        }
        Ok(MethodDirective {
            name,
            class_method: is_class,
            attribute: is_attribute,
            abstract_: matches!(options.code, Code::Abstract),
            access: access_of(options.access),
            protection: protection_of(options.protection),
            guard: guard_of(options.guard),
            external,
            delegate,
            body,
        })
    }

    /// dir.attribute.name, dir.attribute.options
    pub(super) fn attribute(&mut self) -> Result<AttributeDirective, ParseError> {
        let name = self.required_name(errors::E19_914)?;
        let (mut options, mut style) = (Options::default(), Group::None);
        while let Some(token) = self.reader.next_token() {
            match token.symbol() {
                Some(word @ (keywords::GET | keywords::SET)) => self.choose(&mut style, word)?,
                Some(word) if self.member_option(&mut options, word)? => {}
                _ => return Err(self.unexpected(errors::E25_925, token)),
            }
        }
        let style = match style {
            Some(keywords::GET) => AttributeStyle::Get,
            Some(_) => AttributeStyle::Set,
            None => AttributeStyle::Both,
        };
        self.check_variable(&name)?;
        let is_class = self.is_class_method(&options)?;
        // dir.attribute.duplicate
        if style != AttributeStyle::Set {
            let names = &mut self.earlier.names;
            if !names.add_method(&name, is_class, Member::Attribute) {
                return Err(self.error(errors::E99_931, []));
            }
        }
        if style != AttributeStyle::Get {
            self.add_setter(&name, is_class, errors::E99_931)?;
        }
        // dir.attribute.section
        let (mut external, mut delegate, mut body) = (None, None, None);
        if style == AttributeStyle::Both {
            self.refuse_code(errors::E99_937)?;
            match options.code {
                Code::Delegate(property) => delegate = Some(self.property(property)?),
                Code::External(text) => external = Some(self.external(text)?),
                Code::Own | Code::Abstract => {}
            }
        } else {
            match options.code {
                Code::External(text) => {
                    self.refuse_code(errors::E99_935)?;
                    external = Some(self.external(text)?);
                }
                Code::Abstract => self.refuse_code(errors::E99_940)?,
                Code::Delegate(property) => {
                    delegate = Some(self.property(property)?);
                    self.refuse_code(errors::E99_947)?;
                }
                // dir.attribute.getset
                Code::Own => {
                    let code = self.code()?;
                    body = (!code.instructions.is_empty()).then_some(code);
                }
            }
        }
        Ok(AttributeDirective {
            name,
            style,
            class_method: is_class,
            abstract_: matches!(options.code, Code::Abstract),
            access: access_of(options.access),
            protection: protection_of(options.protection),
            guard: guard_of(options.guard),
            external,
            delegate,
            body,
        })
    }

    /// Takes `word`, the keyword that was just passed, into `options`, with its operand.
    /// The answer is false when it is none of them.
    fn member_option(
        &mut self,
        options: &mut Options<'t>,
        word: SymbolId,
    ) -> Result<bool, ParseError> {
        let group = match word {
            keywords::CLASS => &mut options.class,
            keywords::PUBLIC | keywords::PRIVATE | keywords::PACKAGE => &mut options.access,
            keywords::GUARDED | keywords::UNGUARDED => &mut options.guard,
            keywords::PROTECTED | keywords::UNPROTECTED => &mut options.protection,
            keywords::ABSTRACT | keywords::EXTERNAL | keywords::DELEGATE => &mut options.kind,
            _ => return Ok(false),
        };
        self.choose(group, word)?;
        match word {
            keywords::ABSTRACT => options.code = Code::Abstract,
            keywords::EXTERNAL => options.code = Code::External(self.external_text()?),
            keywords::DELEGATE => {
                let Some(property) = self.symbol() else {
                    return Err(self.error(errors::E20_926, [self.found()]));
                };
                options.code = Code::Delegate(property);
            }
            _ => {}
        }
        Ok(true)
    }

    /// Whether CLASS is among `options`, which needs a `::CLASS` before the directive
    /// (dir.method.class).
    fn is_class_method(&self, options: &Options<'_>) -> Result<bool, ParseError> {
        let is_class = options.class.is_some();
        if is_class && !self.earlier.has_class {
            return Err(self.error(errors::E99_905, []));
        }
        Ok(is_class)
    }

    /// Adds the second method of the attribute `name`. `taken` is the error when there is
    /// one of that name.
    fn add_setter(&mut self, name: &[u8], is_class: bool, taken: Msg<0>) -> Result<(), ParseError> {
        match self.earlier.names.add_setter(name, is_class) {
            true => Ok(()),
            false => Err(self.error(taken, [])),
        }
    }

    /// Checks the operand of DELEGATE, which names a variable.
    fn property(&self, property: SymbolId) -> Result<SymbolId, ParseError> {
        self.check_variable(&self.spelling(property))?;
        Ok(property)
    }

    /// Checks that `name` can be the name of a variable (dir.attribute.name).
    fn check_variable(&self, name: &[u8]) -> Result<(), ParseError> {
        if is_variable(name) {
            Ok(())
        } else {
            Err(self.error(errors::E99_925, [name.into()]))
        }
    }

    /// Reads the operand of EXTERNAL (dir.method.external).
    pub(super) fn external_text(&mut self) -> Result<&'t [u8], ParseError> {
        let text = self.reader.peek().and_then(|next| self.reader.value(next));
        let Some(text) = text else {
            return Err(self.error(errors::E19_905, [self.found()]));
        };
        self.reader.next_token();
        Ok(text)
    }

    /// Takes the operand of EXTERNAL apart: LIBRARY, or for a `::ROUTINE` also REGISTERED,
    /// then the library and the entry, which may be missing (dir.method.external,
    /// dir.routine.external).
    pub(super) fn external(&self, text: &[u8]) -> Result<ExternalSpec, ParseError> {
        let mut words = text
            .split(|&byte| is_blank(byte))
            .filter(|word| !word.is_empty());
        let mut next = || words.next();
        let registered = match next() {
            Some(word) if word.eq_ignore_ascii_case(b"LIBRARY") => Some(false),
            Some(word) if word.eq_ignore_ascii_case(b"REGISTERED") => {
                (self.word == keywords::ROUTINE).then_some(true)
            }
            _ => None,
        };
        match (registered, next(), next(), next()) {
            (Some(registered), Some(library), entry, None) => Ok(ExternalSpec {
                registered,
                library: library.into(),
                entry: entry.map(Into::into),
            }),
            _ => Err(self.error(errors::E99_917, [text.into()])),
        }
    }
}

/// Whether `name` is made like a simple symbol, a stem or a compound symbol
/// (lex.symbols.variable).
fn is_variable(name: &[u8]) -> bool {
    name.len() <= LONGEST_NAME
        && name.iter().all(|&byte| is_symbol_character(byte))
        && name
            .first()
            .is_some_and(|first| !first.is_ascii_digit() && *first != b'.')
}

fn protection_of(protection: Group) -> Protection {
    match protection {
        Some(keywords::PROTECTED) => Protection::Protected,
        Some(_) => Protection::Unprotected,
        None => Protection::Default,
    }
}

fn guard_of(guard: Group) -> GuardOption {
    match guard {
        Some(keywords::GUARDED) => GuardOption::Guarded,
        Some(_) => GuardOption::Unguarded,
        None => GuardOption::Default,
    }
}

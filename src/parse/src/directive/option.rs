//! Reads `::OPTIONS`.

use correxxt_inventory::errors;
use correxxt_num::ARGUMENT_DIGITS;

use super::Reading;
use crate::ast::{ConditionOption, OptionsForm, PackageOption};
use crate::convert::{is_trace_setting, whole_number};
use crate::error::ParseError;
use crate::feature::{Feature, Features, NIGHTLY};
use crate::keywords;
use crate::level::LanguageLevel;
use crate::symbols::{SymbolId, SymbolTable};
use crate::token::{Token, TokenKind};
use crate::tokens::Tokens;

/// The settings of DIGITS and FUZZ that the options so far make (dir.options.fuzz).
pub(super) struct Digits {
    digits: u64,
    fuzz: u64,
}

impl Default for Digits {
    fn default() -> Self {
        Digits { digits: 9, fuzz: 0 }
    }
}

/// The condition that `word` names as an option (dir.options.condition,
/// dir.options.condition.all).
fn condition_option(word: SymbolId) -> Option<ConditionOption> {
    Some(match word {
        keywords::ALL => ConditionOption::All,
        keywords::ERROR => ConditionOption::Error,
        keywords::FAILURE => ConditionOption::Failure,
        keywords::LOSTDIGITS => ConditionOption::LostDigits,
        keywords::NOSTRING => ConditionOption::NoString,
        keywords::NOTREADY => ConditionOption::NotReady,
        keywords::NOVALUE => ConditionOption::NoValue,
        _ => return None,
    })
}

/// Whether `word` is an option with a value, EXPERIMENTAL left out.
fn takes_value(word: SymbolId) -> bool {
    let is_setting = matches!(
        word,
        keywords::DIGITS | keywords::FUZZ | keywords::FORM | keywords::TRACE | keywords::NUMERIC
    );
    is_setting || condition_option(word).is_some()
}

/// The features that the `::OPTIONS` directives in `tokens` enable, wherever they stand
/// (exp.index.scope). This looks for them before the program is read. Whatever is wrong in a
/// directive is passed over, because reading it raises the error.
pub(crate) fn experimental_features(tokens: &Tokens<'_>, symbols: &SymbolTable) -> Features {
    let mut features = Features::default();
    for clause in tokens.clauses() {
        let [colons, word, options @ ..] = clause.tokens() else {
            continue;
        };
        if colons.kind() != TokenKind::DoubleColon || !word.is_symbol(keywords::OPTIONS) {
            continue;
        }
        let mut options = options.iter();
        while let Some(option) = options.next() {
            match option.symbol() {
                Some(keywords::EXPERIMENTAL) => {
                    let name = options.next().and_then(Token::symbol);
                    if let Some(feature) = name.and_then(|name| feature(symbols, name)) {
                        features.insert(feature);
                    }
                }
                Some(word) if takes_value(word) => {
                    options.next();
                }
                _ => {}
            }
        }
    }
    features
}

/// The feature that `name` names (exp.index.option).
fn feature(symbols: &SymbolTable, name: SymbolId) -> Option<Feature> {
    Feature::from_name(symbols.name(name).as_bytes())
}

impl Reading<'_, '_, '_> {
    /// dir.options.syntax
    pub(super) fn options(&mut self) -> Result<Vec<PackageOption>, ParseError> {
        let mut options = Vec::new();
        while let Some(token) = self.reader.next_token() {
            options.push(match token.symbol() {
                Some(keywords::DIGITS) => PackageOption::Digits(self.digits()?),
                Some(keywords::FUZZ) => PackageOption::Fuzz(self.fuzz()?),
                Some(keywords::FORM) => PackageOption::Form(self.form()?),
                Some(keywords::TRACE) => PackageOption::Trace(self.trace()?),
                Some(keywords::NUMERIC) => PackageOption::NumericInherit(self.inherit()?),
                Some(keywords::PROLOG) => PackageOption::Prolog(true),
                Some(keywords::NOPROLOG) => PackageOption::Prolog(false),
                // exp.index.stable
                Some(keywords::EXPERIMENTAL) if NIGHTLY => {
                    self.experimental()?;
                    continue;
                }
                word => {
                    let condition = word.and_then(|word| Some((word, condition_option(word)?)));
                    let Some((word, which)) = condition else {
                        return Err(self.unexpected(errors::E25_924, token));
                    };
                    let syntax = self.is_syntax(word)?;
                    PackageOption::Condition { which, syntax }
                }
            });
        }
        Ok(options)
    }

    /// Reads the value of DIGITS (dir.options.numeric).
    fn digits(&mut self) -> Result<usize, ParseError> {
        let text = self.required_name(errors::E19_917)?;
        let Some(digits) = setting(&text).filter(|&digits| digits > 0) else {
            return Err(self.error(errors::E26_5, [text.into_vec()]));
        };
        self.earlier.digits.digits = digits;
        self.check_digits()?;
        Ok(saturated(digits))
    }

    /// Reads the value of FUZZ (dir.options.numeric).
    fn fuzz(&mut self) -> Result<usize, ParseError> {
        let text = self.required_name(errors::E19_918)?;
        let Some(fuzz) = setting(&text) else {
            return Err(self.error(errors::E26_6, [text.into_vec()]));
        };
        self.earlier.digits.fuzz = fuzz;
        self.check_digits()?;
        Ok(saturated(fuzz))
    }

    /// dir.options.fuzz
    fn check_digits(&self) -> Result<(), ParseError> {
        let Digits { digits, fuzz } = self.earlier.digits;
        if digits > fuzz {
            return Ok(());
        }
        let values = [digits, fuzz].map(|value| value.to_string().into_bytes());
        Err(self.error(errors::E33_1, values))
    }

    /// Reads the value of FORM (dir.options.numeric).
    fn form(&mut self) -> Result<OptionsForm, ParseError> {
        let form = match self.reader.peek().map(Token::symbol) {
            Some(Some(keywords::SCIENTIFIC)) => OptionsForm::Scientific,
            Some(Some(keywords::ENGINEERING)) => OptionsForm::Engineering,
            Some(Some(_)) => return Err(self.error(errors::E25_938, [self.found()])),
            _ => return Err(self.error(errors::E20_925, [self.found()])),
        };
        self.reader.next_token();
        Ok(form)
    }

    /// Reads the value of TRACE (dir.options.trace).
    fn trace(&mut self) -> Result<Box<[u8]>, ParseError> {
        let setting = self.required_name(errors::E19_919)?;
        if is_trace_setting(&setting) {
            return Ok(setting);
        }
        let letter = setting.iter().find(|&&byte| byte != b'?');
        Err(self.error(errors::E24_1, [letter.copied().into_iter().collect()]))
    }

    /// Reads the word after NUMERIC (dir.options.inherit).
    fn inherit(&mut self) -> Result<bool, ParseError> {
        let inherit = match self.reader.peek().map(Token::symbol) {
            Some(Some(keywords::INHERIT)) => true,
            Some(Some(keywords::NOINHERIT)) => false,
            Some(Some(_)) => return Err(self.error(errors::E25_935, [self.found()])),
            _ => return Err(self.error(errors::E20_935, [self.found()])),
        };
        self.reader.next_token();
        // env.invocation.rexxc.required-level
        if let Some(required) = self.parser.required_level() {
            required.raise(LanguageLevel::V6_06);
        }
        Ok(inherit)
    }

    /// Reads the value of `option`, which is a condition or ALL, and answers whether it is
    /// SYNTAX (dir.options.condition).
    fn is_syntax(&mut self, option: SymbolId) -> Result<bool, ParseError> {
        let shown = self.spelling(option).into_vec();
        let is_syntax = match self.reader.peek().map(Token::symbol) {
            Some(Some(keywords::SYNTAX)) => true,
            Some(Some(keywords::CONDITION)) => false,
            Some(Some(keywords::ERROR)) if option == keywords::NOVALUE => true,
            Some(Some(_)) => return Err(self.error(errors::E25_927, [shown, self.found()])),
            _ => return Err(self.error(errors::E20_929, [shown])),
        };
        self.reader.next_token();
        Ok(is_syntax)
    }

    /// Reads the name after EXPERIMENTAL, a feature that [`experimental_features`] found
    /// before (exp.index.fault).
    fn experimental(&mut self) -> Result<(), ParseError> {
        let Some(name) = self.symbol() else {
            let option = self.spelling(keywords::EXPERIMENTAL).into_vec();
            return Err(self.error(errors::E25_924, [option]));
        };
        match feature(self.parser.symbols(), name) {
            Some(_) => Ok(()),
            None => Err(self.error(errors::E25_924, [self.spelling(name).into_vec()])),
        }
    }
}

/// The value of `text` as a whole number that isn't negative (dir.options.numeric).
fn setting(text: &[u8]) -> Option<u64> {
    u64::try_from(whole_number(text, ARGUMENT_DIGITS)?).ok()
}

/// `value`, or the greatest `usize` where it doesn't fit.
fn saturated(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

//! The `NUMERIC` settings, and the errors that changing them can raise.

use crate::Number;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Form {
    Scientific,
    Engineering,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SettingsError {
    /// `DIGITS` was not a positive whole number that fits in the DIGITS in force.
    /// Error 26.5; `additional()` is `[found]`.
    DigitsNotWhole { found: String },
    /// `FUZZ` was negative, or not a whole number that fits in the DIGITS in
    /// force. Error 26.6; `additional()` is `[found]`.
    FuzzNotWhole { found: String },
    /// `FUZZ` would not be strictly less than `DIGITS`. Raised whichever of
    /// the two is the one being set. Error 33.001; `additional()` is
    /// `[digits, fuzz]` -- the pending pair the setting would end up with
    /// (the just-rejected candidate for whichever is being set, the
    /// unchanged stored value for the other), not necessarily either's
    /// current field on `self`.
    FuzzNotBelowDigits { digits: u64, fuzz: u64 },
    /// A `FORM` that is neither `SCIENTIFIC` nor `ENGINEERING`. Error 25.011;
    /// `additional()` is `[found]`.
    InvalidForm { found: String },
}

impl SettingsError {
    /// The major error number.
    pub fn code(&self) -> u16 {
        match self {
            SettingsError::InvalidForm { .. } => 25,
            SettingsError::DigitsNotWhole { .. } | SettingsError::FuzzNotWhole { .. } => 26,
            SettingsError::FuzzNotBelowDigits { .. } => 33,
        }
    }

    /// The `(major, sub)` pair of this failure.
    fn sub_code(&self) -> (u16, u16) {
        match self {
            SettingsError::InvalidForm { .. } => (25, 11),
            SettingsError::DigitsNotWhole { .. } => (26, 5),
            SettingsError::FuzzNotWhole { .. } => (26, 6),
            SettingsError::FuzzNotBelowDigits { .. } => (33, 1),
        }
    }

    /// The substitution values, as `condition('o')~additional` answers them.
    pub fn additional(&self) -> Vec<String> {
        match self {
            SettingsError::DigitsNotWhole { found }
            | SettingsError::FuzzNotWhole { found }
            | SettingsError::InvalidForm { found } => vec![found.clone()],
            SettingsError::FuzzNotBelowDigits { digits, fuzz } => {
                vec![digits.to_string(), fuzz.to_string()]
            }
        }
    }

    /// The message text, from the generated table.
    pub fn message(&self) -> String {
        let (major, sub) = self.sub_code();
        let subs = self.additional();
        let refs: Vec<&str> = subs.iter().map(String::as_str).collect();
        crate::error_text(major, sub, &refs)
    }
}

/// The largest whole number, and so the ceiling on `DIGITS`.
const MAX_WHOLENUMBER: u64 = 999_999_999_999_999_999;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    digits: u64,
    fuzz: u64,
    form: Form,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            digits: crate::DEFAULT_DIGITS,
            fuzz: 0,
            form: Form::Scientific,
        }
    }
}

/// The largest unsigned whole number expressible in `digits` significant
/// positions, capped at `MAX_WHOLENUMBER`'s eighteen.
fn max_value_for_digits(digits: u64) -> u64 {
    if digits >= 18 {
        MAX_WHOLENUMBER
    } else {
        10u64.pow(u32::try_from(digits).expect("below 18")) - 1
    }
}

/// The operand of `NUMERIC DIGITS` or `NUMERIC FUZZ` as a whole number under
/// `digits`, the setting in force, or `None` where the instruction refuses it:
/// num.settings.digits, num.settings.fuzz. A value of 0 is answered as 0.
fn unsigned_whole_number(text: &str, digits: u64) -> Option<u64> {
    let number = Number::parse(text)?;
    if number.signum() < 0 {
        return None;
    }
    // More digits than an index counts round nothing that memory holds.
    let precision = usize::try_from(digits).unwrap_or(usize::MAX);
    let value = number.whole_value(precision)?.unsigned_abs();
    (value <= max_value_for_digits(digits)).then_some(value)
}

impl Settings {
    /// The three settings as given, unchecked: the package digits and fuzz
    /// setters store without the check `NUMERIC` makes. The caller owns `digits
    /// >= 1`; `fuzz >= digits` is allowed through.
    pub fn from_parts(digits: u64, fuzz: u64, form: Form) -> Settings {
        Settings { digits, fuzz, form }
    }

    pub fn digits(&self) -> u64 {
        self.digits
    }

    pub fn fuzz(&self) -> u64 {
        self.fuzz
    }

    pub fn form(&self) -> Form {
        self.form
    }

    pub fn set_digits_str(&mut self, text: &str) -> Result<(), SettingsError> {
        let not_whole = || SettingsError::DigitsNotWhole {
            found: text.to_string(),
        };
        let value = unsigned_whole_number(text, self.digits).ok_or_else(not_whole)?;
        self.set_digits_checked(value, not_whole)
    }

    /// `::OPTIONS DIGITS n`, whose operand the directive parser has already
    /// converted with [`ARGUMENT_DIGITS`](crate::ARGUMENT_DIGITS) rather than
    /// with the setting in force.
    pub fn set_digits(&mut self, value: u64) -> Result<(), SettingsError> {
        self.set_digits_checked(value, || SettingsError::DigitsNotWhole {
            found: value.to_string(),
        })
    }

    /// `NUMERIC DIGITS` with no operand: the package default, and it makes
    /// the same FUZZ check the operand form makes.
    pub fn reset_digits(&mut self, default: u64) -> Result<(), SettingsError> {
        if default <= self.fuzz {
            return Err(SettingsError::FuzzNotBelowDigits {
                digits: default,
                fuzz: self.fuzz,
            });
        }
        self.digits = default;
        Ok(())
    }

    /// The half the two share. `not_whole` is a closure so that the text form
    /// reports the bytes the program wrote -- `numeric digits 0.0` names
    /// `"0.0"` and not the `0` it converted to.
    fn set_digits_checked(
        &mut self,
        value: u64,
        not_whole: impl Fn() -> SettingsError,
    ) -> Result<(), SettingsError> {
        if value < 1 {
            return Err(not_whole());
        }
        if value <= self.fuzz {
            return Err(SettingsError::FuzzNotBelowDigits {
                digits: value,
                fuzz: self.fuzz,
            });
        }
        self.digits = value;
        Ok(())
    }

    pub fn set_fuzz_str(&mut self, text: &str) -> Result<(), SettingsError> {
        let not_whole = || SettingsError::FuzzNotWhole {
            found: text.to_string(),
        };
        let value = unsigned_whole_number(text, self.digits).ok_or_else(not_whole)?;
        self.set_fuzz_checked(value)
    }

    /// `::OPTIONS FUZZ n`, the sibling of [`Settings::set_digits`] and
    /// converted the same way.
    pub fn set_fuzz(&mut self, value: u64) -> Result<(), SettingsError> {
        self.set_fuzz_checked(value)
    }

    /// `NUMERIC FUZZ` with no operand: the package default, checked against
    /// the DIGITS in force.
    pub fn reset_fuzz(&mut self, default: u64) -> Result<(), SettingsError> {
        if default >= self.digits {
            return Err(SettingsError::FuzzNotBelowDigits {
                digits: self.digits,
                fuzz: default,
            });
        }
        self.fuzz = default;
        Ok(())
    }

    /// The half the two share. No `not_whole` closure here: the check below
    /// reports numbers rather than the text it was given.
    fn set_fuzz_checked(&mut self, value: u64) -> Result<(), SettingsError> {
        if value >= self.digits {
            return Err(SettingsError::FuzzNotBelowDigits {
                digits: self.digits,
                fuzz: value,
            });
        }
        self.fuzz = value;
        Ok(())
    }

    pub fn set_form_str(&mut self, text: &str) -> Result<(), SettingsError> {
        self.form = match text {
            "SCIENTIFIC" => Form::Scientific,
            "ENGINEERING" => Form::Engineering,
            _ => {
                return Err(SettingsError::InvalidForm {
                    found: text.to_string(),
                });
            }
        };
        Ok(())
    }

    /// `::OPTIONS FORM ENGINEERING`/`SCIENTIFIC` and `NUMERIC FORM`'s reset
    /// to the package default, both of which name the setting rather than
    /// spell it.
    pub fn set_form(&mut self, form: Form) {
        self.form = form;
    }
}

#[cfg(test)]
mod tests {
    use super::{Form, Settings, SettingsError};

    /// The reset refuses exactly what the operand form refuses, and names the
    /// same two values -- the default it wanted to store and the FUZZ in force.
    #[test]
    fn the_digits_reset_refuses_what_the_operand_form_refuses() {
        let mut settings = Settings::default();
        settings
            .set_digits_str("30")
            .expect("30 is legal at DIGITS 9");
        settings.set_fuzz_str("20").expect("20 is below DIGITS 30");

        let mut spelled_out = settings.clone();
        assert_eq!(
            spelled_out.set_digits_str("9"),
            Err(SettingsError::FuzzNotBelowDigits {
                digits: 9,
                fuzz: 20
            }),
            "the operand form still refuses the value the reset stores"
        );
        assert_eq!(spelled_out.digits(), 30, "a refused set changes nothing");

        assert_eq!(
            settings.reset_digits(crate::DEFAULT_DIGITS),
            Err(SettingsError::FuzzNotBelowDigits {
                digits: 9,
                fuzz: 20
            }),
            "the reset makes the same check, naming the default it could not store"
        );
        assert_eq!(
            (settings.digits(), settings.fuzz()),
            (30, 20),
            "a refused reset changes nothing"
        );
    }

    /// Each no-operand form writes its own setting and leaves the other two.
    /// Measured across a sweep of starting DIGITS, FUZZ and FORM: `numeric
    /// digits` writes only DIGITS, `numeric fuzz` only FUZZ, and `numeric
    /// form` only FORM.
    #[test]
    fn each_reset_leaves_the_settings_it_does_not_own() {
        let start = || {
            let mut settings = Settings::default();
            settings
                .set_digits_str("30")
                .expect("30 is legal at DIGITS 9");
            settings.set_fuzz_str("20").expect("20 is below DIGITS 30");
            settings
                .set_form_str("ENGINEERING")
                .expect("a spelling the setter accepts");
            settings
        };

        let mut digits_reset = start();
        digits_reset
            .set_fuzz_str("5")
            .expect("5 is below DIGITS 30");
        digits_reset
            .reset_digits(crate::DEFAULT_DIGITS)
            .expect("9 exceeds a FUZZ of 5");
        assert_eq!(
            (
                digits_reset.digits(),
                digits_reset.fuzz(),
                digits_reset.form()
            ),
            (9, 5, Form::Engineering)
        );

        let mut fuzz_reset = start();
        fuzz_reset.reset_fuzz(0).expect("0 is below any DIGITS");
        assert_eq!(
            (fuzz_reset.digits(), fuzz_reset.fuzz(), fuzz_reset.form()),
            (30, 0, Form::Engineering)
        );

        let mut form_reset = start();
        form_reset
            .set_form_str("SCIENTIFIC")
            .expect("a spelling the setter accepts");
        assert_eq!(
            (form_reset.digits(), form_reset.fuzz(), form_reset.form()),
            (30, 20, Form::Scientific)
        );
    }
}

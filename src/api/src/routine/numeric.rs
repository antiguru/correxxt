//! Decimal arguments keep their full precision until arithmetic or return.
//! Machine integers follow r[native.calls.conversion] instead.

use correxxt_num::{ArithError, CompareOp, DIGITS64, Number, Settings, compare_numbers};

use super::{Answer, FromRexx, IntoRexx, RoutineError, Value};

/// A Rexx decimal together with the caller's NUMERIC settings. The left
/// operand supplies the settings for arithmetic and comparison.
#[derive(Debug, Clone)]
pub struct RexxNumber {
    value: Number,
    numeric: Settings,
}

impl RexxNumber {
    pub fn new(value: Number, numeric: Settings) -> Self {
        Self { value, numeric }
    }

    pub fn value(&self) -> &Number {
        &self.value
    }

    pub fn numeric(&self) -> &Settings {
        &self.numeric
    }

    /// Rexx binary `+`, including the guard digit.
    pub fn checked_add(&self, other: &Self) -> Result<Self, RoutineError> {
        let sum = self.value.add(&other.value, self.numeric.digits())?;
        Ok(Self::new(sum, self.numeric.clone()))
    }

    /// Rexx numeric `=`, including NUMERIC FUZZ.
    pub fn equal(&self, other: &Self) -> Result<bool, RoutineError> {
        Ok(compare_numbers(
            &self.value,
            &other.value,
            self.numeric.digits(),
            self.numeric.fuzz(),
            CompareOp::Equal,
        )?)
    }
}

impl From<ArithError> for RoutineError {
    fn from(error: ArithError) -> Self {
        Self::Arithmetic(Box::new(error))
    }
}

impl FromRexx for RexxNumber {
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        Self::from_rexx_with(value, position, &Settings::default())
    }

    fn from_rexx_with(
        value: Value,
        position: usize,
        numeric: &Settings,
    ) -> Result<Self, RoutineError> {
        let bytes = Vec::from_rexx(value, position)?;
        let number =
            Number::parse_bytes(&bytes).ok_or(RoutineError::ExpectedNumber(position, bytes))?;
        Ok(Self::new(number, numeric.clone()))
    }
}

impl IntoRexx for RexxNumber {
    fn into_rexx(self) -> Answer {
        let digits = self.numeric.digits();
        self.value
            .plus(digits)?
            .format_form(digits, self.numeric.form())
            .into_rexx()
    }
}

impl FromRexx for bool {
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        let bytes = Vec::from_rexx(value, position)?;
        match bytes.as_slice() {
            b"0" => Ok(false),
            b"1" => Ok(true),
            _ => Err(RoutineError::ExpectedLogical(bytes)),
        }
    }
}

impl IntoRexx for bool {
    fn into_rexx(self) -> Answer {
        vec![b'0' + u8::from(self)].into_rexx()
    }
}

macro_rules! integer {
    ($ty:ty, $convert:ident) => {
        impl FromRexx for $ty {
            fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
                let bytes = Vec::from_rexx(value, position)?;
                Number::parse_bytes(&bytes)
                    .and_then(|number| number.$convert(DIGITS64))
                    .and_then(|value| Self::try_from(value).ok())
                    .ok_or(RoutineError::OutsideRange {
                        position,
                        min: i128::from(Self::MIN),
                        max: i128::from(Self::MAX),
                        found: bytes,
                    })
            }
        }

        impl IntoRexx for $ty {
            fn into_rexx(self) -> Answer {
                self.to_string().into_rexx()
            }
        }
    };
}

integer!(i8, int64_value);
integer!(i16, int64_value);
integer!(i32, int64_value);
integer!(i64, int64_value);
integer!(u8, unsigned_int64_value);
integer!(u16, unsigned_int64_value);
integer!(u32, unsigned_int64_value);
integer!(u64, unsigned_int64_value);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routine::{Arguments, Form, Scalar};

    #[test]
    fn decimal_arguments_keep_all_digits_and_the_callers_settings() {
        let mut read = |_, _| Ok(Some(Scalar::Bytes(b" 12.3455E4 ".to_vec()).into()));
        let mut args = Arguments::new(1, &mut read).with_numeric(Settings::from_parts(
            4,
            1,
            Form::Engineering,
        ));
        let value = args.take::<Option<RexxNumber>>().unwrap().unwrap();
        assert_eq!(value.numeric(), args.numeric());
        assert_eq!(value.value().digit_count(), 6);
        assert_eq!(value.into_rexx(), b"123.5E+3".to_vec().into_rexx());
    }

    #[test]
    fn integer_parameters_use_the_native_precision_and_range() {
        let convert = |input: &[u8]| i32::from_rexx(Scalar::Bytes(input.to_vec()).into(), 2);
        assert_eq!(convert(b"-0.999999999999999999999"), Ok(-1));
        assert_eq!(convert(b" -214748364.8E1 "), Ok(i32::MIN));
        assert_eq!(
            convert(b"2147483648"),
            Err(RoutineError::OutsideRange {
                position: 2,
                min: i128::from(i32::MIN),
                max: i128::from(i32::MAX),
                found: b"2147483648".to_vec(),
            })
        );
        let bytes = u64::MAX.into_rexx().unwrap().unwrap();
        assert_eq!(u64::from_rexx(bytes, 1), Ok(u64::MAX));
        assert!(matches!(
            u64::from_rexx(Scalar::Bytes(b"-1".to_vec()).into(), 1),
            Err(RoutineError::OutsideRange { min: 0, .. })
        ));
    }

    #[test]
    fn logical_parameters_accept_only_the_two_logical_spellings() {
        assert_eq!(
            bool::from_rexx(Scalar::Bytes(vec![b'0']).into(), 1),
            Ok(false)
        );
        assert_eq!(
            bool::from_rexx(Scalar::Bytes(vec![b'1']).into(), 1),
            Ok(true)
        );
        assert_eq!(
            bool::from_rexx(Scalar::Bytes(b"1.0".to_vec()).into(), 1),
            Err(RoutineError::ExpectedLogical(b"1.0".to_vec()))
        );
    }
}

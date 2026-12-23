//! Addition and subtraction.

use correxxt_cast::CastFrom;

use crate::{ArithError, Number, signed_len};

impl Number {
    #[inline]
    pub fn add(&self, other: &Number, digits: u64) -> Result<Number, ArithError> {
        self.add_signed(other, false, digits)
    }

    /// Prefix `+`: `0 + self`. A value no longer than `digits` is its own
    /// answer, range check aside, and is handed back without being copied.
    #[inline]
    pub fn plus(self, digits: u64) -> Result<Number, ArithError> {
        if u64::cast_from(self.digits.len()) <= digits {
            self.check_range()?;
            return Ok(self);
        }
        Number::zero().add(&self, digits)
    }

    #[inline]
    pub fn sub(&self, other: &Number, digits: u64) -> Result<Number, ArithError> {
        self.add_signed(other, true, digits)
    }

    /// `self + other`, or `self - other` where `negate_other` is set, at `digits`:
    /// num.arithmetic.addsub, num.arithmetic.range, num.limits.zero.
    fn add_signed(
        &self,
        other: &Number,
        negate_other: bool,
        digits: u64,
    ) -> Result<Number, ArithError> {
        todo!()
    }
}

/// The exact sum, when both operands align into an `i64` mantissa and the
/// result needs no rounding at `digits`.
fn exact_small_sum(
    left: &Number,
    right: &Number,
    left_negative: bool,
    right_negative: bool,
    digits: u64,
) -> Option<Number> {
    let longest = signed_len(left.digits.len().max(right.digits.len()));
    if longest >= 18 || i64::try_from(digits).map_or(true, |digits| longest >= digits) {
        return None;
    }
    let min_exp = i64::from(left.exponent.min(right.exponent));
    let left_shift = i64::from(left.exponent) - min_exp;
    let right_shift = i64::from(right.exponent) - min_exp;
    let width = (signed_len(left.digits.len()) + left_shift)
        .max(signed_len(right.digits.len()) + right_shift)
        + 1;
    if width > 18 || i64::try_from(digits).map_or(true, |digits| width > digits) {
        return None;
    }
    let mantissa = |number: &Number, shift: i64, negative: bool| {
        let mut value = number
            .digits
            .iter()
            .fold(0i64, |acc, digit| acc * 10 + i64::from(*digit));
        for _ in 0..shift {
            value *= 10;
        }
        if negative { -value } else { value }
    };
    let sum =
        mantissa(left, left_shift, left_negative) + mantissa(right, right_shift, right_negative);
    if sum == 0 {
        return Some(Number::zero());
    }
    let mut result = Number::from_i64(sum);
    result.exponent = left.exponent.min(right.exponent);
    Some(result)
}

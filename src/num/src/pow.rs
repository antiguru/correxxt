//! The `**` operator.

use crate::digits::can_reserve;
use crate::muldiv::{WORD_DIGITS, Word, long_quotient, rounded_product, word_quotient};
use crate::{
    ArithError, Digits, MAX_EXPONENT, Number, clamped, range_error, signed_len, working_length,
};
use correxxt_cast::CastFrom;

impl Number {
    /// The value one.
    pub const fn one() -> Number {
        Number {
            negative: false,
            digits: Digits::single(1),
            exponent: 0,
        }
    }

    /// `self ** exponent` at `digits`: num.arithmetic.exponent,
    /// num.arithmetic.power, num.arithmetic.power.error, num.limits.power,
    /// num.limits.underflow.
    pub fn pow(&self, exponent: &Number, digits: u64) -> Result<Number, ArithError> {
        let precision = usize::try_from(digits.max(1)).unwrap_or(usize::MAX);
        let power = exponent
            .whole_value(precision)
            // A fraction that rounds to one has no sign there, and keeps it here:
            // num.arithmetic.deviation.265.
            .map(|value| {
                if exponent.negative {
                    -value.abs()
                } else {
                    value
                }
            })
            .ok_or_else(|| ArithError::PowerExponentNotWhole {
                exponent: exponent.clone(),
            })?;
        if self.is_zero() {
            return match power {
                0 => Ok(Number::one()),
                1.. => Ok(Number::zero()),
                _ => Err(ArithError::ZeroToNegativePower),
            };
        }
        let first = i64::from(self.adjusted_exponent());
        if (i128::from(first) * i128::from(power)).abs() > i128::from(MAX_EXPONENT) {
            return Err(ArithError::PowerOverflow {
                base: self.clone(),
                exponent: exponent.clone(),
            });
        }
        let times = power.unsigned_abs();
        if times == 0 {
            return Ok(Number::one());
        }
        // The reciprocal is a division, which needs storage as `/` does.
        if power < 0 && !can_reserve(precision) {
            return Err(ArithError::SystemResources);
        }

        // The zeros that end the base are left out of the products, where they
        // would change neither a digit nor a place, and end the result, from which
        // they are removed.
        let length = self.digits.len();
        let keep = length.min(working_length(digits));
        let mut base = Digits::from_slice(&self.digits[..keep]);
        let place = i64::from(self.exponent) + signed_len(length - keep + base.strip_zeros());
        let negative = self.negative && times % 2 == 1;

<<<<<<< HEAD
        // The products are rounded to DIGITS, the digits of the exponent and one, as
        // M. F. Cowlishaw's *The Rexx Language* describes for `**`.
=======
        // A power that is only divided into one may pass the top of the range: which
        // error that is depends on how long it is.
        let bounded = power > 0;
        // The place where the power ends if nothing is rounded, its zeros counted.
        let end = (i64::from(self.exponent) + signed_len(length - keep))
            .saturating_mul(i64::try_from(times).unwrap_or(i64::MAX));

        // The products are rounded to DIGITS, the digits of the exponent and one.
>>>>>>> a0f403b46 (Raise the range errors of small powers and wide integer quotients)
        let working = precision
            .saturating_add(usize::cast_from(times.ilog10()))
            .saturating_add(2);
        let (product, place) = if working <= WORD_DIGITS {
            let (product, place) =
                raise(times, (base.as_word(), place), bounded, |left, right| {
                    let (product, dropped) = left
                        .times(*right, working)
                        .expect("two factors of at most the precision drop at most it");
                    (product, product.length, dropped)
                })?;
            if power < 0 {
                check_divisor(product.length, place, end, working)?;
                if let Some(quotient) = word_quotient(Word::ONE, product, precision) {
                    return quotient.finish(negative, -place);
                }
            }
            (Digits::from_word(product.value, product.length), place)
        } else {
            raise(times, (base, place), bounded, |left, right| {
                let (mut product, dropped) = rounded_product(left, right, working);
                let ending = product.strip_zeros();
                let length = product.len();
                (product, length, dropped + ending)
            })?
        };
        if power < 0 {
            check_divisor(product.len(), place, end, working)?;
            return long_quotient(&[1], &product, precision).finish(negative, -place);
        }
        let mut result = product;
        let dropped = result.round_off(precision);
        let place = place + signed_len(dropped);
        if let Some(error) = range_error(result.len(), place) {
            return Err(error);
        }
        let ending = result.strip_zeros();
        Number::in_range_or_error(negative, result, place + signed_len(ending))
    }
}

/// The error of a negative power whose divisor, the power without the sign, is
/// above the range: an underflow where that power written out in full has at most
/// `working` digits, and an overflow where it has more.
///
/// The divisor has `length` digits, the last at `place`, after any rounding to
/// `working` digits; written out in full it would end at `end`.
fn check_divisor(length: usize, place: i64, end: i64, working: usize) -> Result<(), ArithError> {
    match range_error(length, place) {
        Some(error @ ArithError::Overflow { .. }) => {
            // A divisor that was rounded, at any step, still counts more than
            // `working` places from its first digit to `end`: rounding half up does
            // not take a product below the power of ten that it passed.
            let above = place + signed_len(length);
            if above - end > signed_len(working) {
                return Err(error);
            }
            Err(ArithError::Underflow {
                exponent: clamped(1 - above),
            })
        }
        _ => Ok(()),
    }
}

/// A positive magnitude and the place of its last digit.
type Placed<T> = (T, i64);

<<<<<<< HEAD
/// `base` to the power `times`, at least 1, by the left-to-right binary method that
/// Cowlishaw's *The Rexx Language* describes:
/// for every bit of `times` after its first, the product so far is squared, and is
/// multiplied by the base where the bit is set. `multiply` answers a rounded
/// product, how many digits it has and how many places it dropped. Only a product
/// above the range is an error here.
=======
/// `base` to the power `times`, at least 1, as exact as the products that `multiply`
/// answers: a rounded product, how many digits it has and how many places it
/// dropped. A power above the range is an error where it is `bounded`; one below it
/// never is.
>>>>>>> a0f403b46 (Raise the range errors of small powers and wide integer quotients)
fn raise<T: Clone>(
    times: u64,
    base: Placed<T>,
    bounded: bool,
    multiply: impl Fn(&T, &T) -> (T, usize, usize),
) -> Result<Placed<T>, ArithError> {
    let step = |left: &Placed<T>, right: &Placed<T>| {
        let (product, length, dropped) = multiply(&left.0, &right.0);
        let place = left.1 + right.1 + signed_len(dropped);
        match range_error(length, place) {
            Some(error @ ArithError::Overflow { .. }) if bounded => Err(error),
            _ => Ok((product, place)),
        }
    };
    // The left-to-right binary method: for every bit after the first, the product so
    // far is squared, and is multiplied by the base where the bit is set.
    let mut product = base.clone();
    for bit in (0..times.ilog2()).rev() {
        product = step(&product, &product)?;
        if times >> bit & 1 == 1 {
            product = step(&product, &base)?;
        }
    }
    Ok(product)
}

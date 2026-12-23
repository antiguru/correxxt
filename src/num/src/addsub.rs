//! Addition and subtraction.

use correxxt_cast::CastFrom;

use crate::packed::{self, PACKED_DIGITS};
use crate::{ArithError, Digits, Number, signed_len};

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
        let other_negative = other.negative != negate_other;
        let digits = digits.max(1);
        if self.is_zero() {
            return other.alone(other_negative, digits);
        }
        if other.is_zero() {
            return self.alone(self.negative, digits);
        }

        // Everything is counted in powers of ten: `first` is the place of the
        // higher first digit, and `last` the place where both operands end once
        // they are cut, which is one below what the rounding keeps at most.
        let precision = i64::try_from(digits)
            .unwrap_or(i64::MAX / 2)
            .min(i64::MAX / 2);
        let first = i64::from(self.adjusted_exponent().max(other.adjusted_exponent()));
        let cut = first - precision;
        let last = i64::from(self.exponent.min(other.exponent)).max(cut);
        let Some(left) = Aligned::new(self, last) else {
            return other.alone(other_negative, digits);
        };
        let Some(right) = Aligned::new(other, last) else {
            return self.alone(self.negative, digits);
        };

        let subtract = self.negative != other_negative;
        // At most two digits go: one that the cut kept beyond DIGITS, and one more
        // where the sum carried into a new first digit.
        let places_to_drop = |length: usize| {
            let beyond = i64::from(last == cut);
            usize::try_from(beyond.max(signed_len(length) - precision)).unwrap_or(0)
        };

        if usize::try_from(first - last).is_ok_and(|span| span + 1 < PACKED_DIGITS) {
            let (a, b) = (left.packed(), right.packed());
            let (magnitude, negative) = if !subtract {
                (packed::add(a, b), self.negative)
            } else if a >= b {
                (packed::sub(a, b), self.negative)
            } else {
                (packed::sub(b, a), other_negative)
            };
            let dropped = places_to_drop(packed::length(magnitude));
            let mut kept = magnitude;
            let mut exponent = last;
            if dropped > 0 {
                kept = packed::round_off(magnitude, dropped);
                exponent += signed_len(dropped);
            }
            if kept == 0 {
                return Ok(Number::zero());
            }
            let mut length = packed::length(kept);
            if signed_len(length) > precision {
                // The rounding carried into a new first digit.
                kept = packed::shift_down(kept, 1);
                length -= 1;
                exponent += 1;
            }
            return Number::in_range_or_error(
                negative,
                Digits::from_packed(kept, length),
                exponent,
            );
        }

        let width = usize::try_from(first - last + 1).map_err(|_| ArithError::SystemResources)?;
        let (greater, lesser, negative) = if subtract && left.is_below(&right) {
            (right, left, other_negative)
        } else {
            (left, right, self.negative)
        };
        let mut sum = Digits::try_zeros(width).ok_or(ArithError::SystemResources)?;
        sum[greater.region(width)].copy_from_slice(greater.digits);
        let end = lesser.region(width).end;
        if subtract {
            packed::sub_from(&mut sum[..end], lesser.digits);
            let lead = sum.iter().take_while(|digit| **digit == 0).count();
            sum.drop_front(lead);
        } else if packed::add_into(&mut sum[..end], lesser.digits) {
            sum.insert_front(1);
        }
        let length = sum.len();
        if length == 0 {
            return Ok(Number::zero());
        }
        let dropped = places_to_drop(length);
        if dropped >= length {
            // One digit, below what the rounding keeps: a five or more rounds up
            // into the place above.
            return if sum[0] >= 5 {
                Number::in_range_or_error(negative, Digits::single(1), last + 1)
            } else {
                Ok(Number::zero())
            };
        }
        let mut place = last;
        if dropped > 0 {
            let moved = sum.round_off(length - dropped);
            place += signed_len(moved);
            if moved > dropped && signed_len(length - dropped) < precision {
                // The rounding carried into a new first digit, and there is room
                // for it.
                sum.push(0);
                place -= 1;
            }
        }
        Number::in_range_or_error(negative, sum, place)
    }

    /// The sum of this number, its sign as `negative` says, and nothing.
    fn alone(&self, negative: bool, digits: u64) -> Result<Number, ArithError> {
        let mut sum = self.round_to(digits).into_owned();
        sum.negative = negative && !sum.is_zero();
        sum.check_range()?;
        Ok(sum)
    }
}

/// An operand of a sum, cut after the place where the sum ends.
struct Aligned<'a> {
    number: &'a Digits,
    /// The digits that the cut leaves.
    digits: &'a [u8],
    /// The places between the last of them and the end of the sum.
    zeros: usize,
}

impl<'a> Aligned<'a> {
    /// `None` where the first digit of `number` stands below `last`.
    #[inline(always)]
    fn new(number: &'a Number, last: i64) -> Option<Self> {
        let above = i64::from(number.exponent) - last;
        let below = usize::try_from(-above).unwrap_or(0);
        let keep = number
            .digits
            .len()
            .checked_sub(below)
            .filter(|keep| *keep > 0)?;
        Some(Aligned {
            number: &number.digits,
            digits: &number.digits[..keep],
            zeros: usize::try_from(above).unwrap_or(0),
        })
    }

    /// The operand as a packed word that ends where the sum does.
    #[inline(always)]
    fn packed(&self) -> u128 {
        packed::shift_up(self.number.packed_head(self.digits.len()), self.zeros)
    }

    /// Where the digits stand among the `width` digits of the sum.
    fn region(&self, width: usize) -> std::ops::Range<usize> {
        let end = width - self.zeros;
        end - self.digits.len()..end
    }

    /// Whether this operand is the lesser of the two in magnitude.
    fn is_below(&self, other: &Self) -> bool {
        let (length, others) = (
            self.digits.len() + self.zeros,
            other.digits.len() + other.zeros,
        );
        if length != others {
            return length < others;
        }
        // Both start at the same place, so the longer one ends in digits that
        // stand against zeros.
        let common = self.digits.len().min(other.digits.len());
        self.digits[..common]
            .cmp(&other.digits[..common])
            .then_with(|| {
                let any = |digits: &[u8]| digits[common..].iter().any(|digit| *digit != 0);
                any(self.digits).cmp(&any(other.digits))
            })
            .is_lt()
    }
}

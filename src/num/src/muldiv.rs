//! Multiplication and division.
//!
//! Both work on magnitudes: a digit string with a place for its last digit.
//! Operands of up to nineteen digits are machine words, and a product or a
//! scaled numerator is a double word. Longer ones are whole numbers in base
//! 10^9 ([`limbs`]).

use correxxt_cast::{CastFrom, CastTruncate};

use crate::digits::can_reserve;
use crate::{
    ArithError, Digits, MAX_EXPONENT, Number, limbs, packed, range_error, round_digits, signed_len,
    working_length,
};

/// The widest digit string a `u64` holds whatever its digits are.
pub(crate) const WORD_DIGITS: usize = 19;

/// The widest digit string a `u128` holds whatever its digits are.
const DOUBLE_DIGITS: usize = 38;

/// `10^n` for every `n` whose digit string a `u128` holds.
const POWERS: [u128; DOUBLE_DIGITS + 1] = {
    let mut powers = [1u128; DOUBLE_DIGITS + 1];
    let mut n = 1;
    while n < powers.len() {
        powers[n] = powers[n - 1] * 10;
        n += 1;
    }
    powers
};

/// `10^n` for every `n` whose digit string a `u64` holds.
const WORD_POWERS: [u64; WORD_DIGITS + 1] = {
    let mut powers = [1u64; WORD_DIGITS + 1];
    let mut n = 1;
    while n < powers.len() {
        powers[n] = powers[n - 1] * 10;
        n += 1;
    }
    powers
};

/// `value / 10^places` rounded half up, for `places` of 1 to 19 and a quotient
/// that a `u64` holds.
#[inline(always)]
fn shed(value: u128, places: usize) -> u64 {
    let unit = WORD_POWERS[places];
    let half = unit / 2;
    match u64::try_from(value) {
        Ok(value) if value <= u64::MAX - half => (value + half) / unit,
        _ => u64::cast_truncate((value + u128::from(half)) / u128::from(unit)),
    }
}

/// `value`, which has `length` digits, rounded half up to `keep` digits (at most
/// nineteen, and no more than nineteen dropped), with the length left and how
/// many places were dropped.
#[inline(always)]
fn round_double(value: u128, length: usize, keep: usize) -> (u64, usize, usize) {
    if length <= keep {
        return (u64::cast_truncate(value), length, 0);
    }
    let dropped = length - keep;
    let kept = shed(value, dropped);
    if kept == WORD_POWERS[keep] {
        // All nines: the carry added a digit in front, so the last one goes.
        (WORD_POWERS[keep - 1], keep, dropped + 1)
    } else {
        (kept, keep, dropped)
    }
}

/// A nonzero magnitude that a word holds, with its digit count.
#[derive(Clone, Copy)]
pub(crate) struct Word {
    pub(crate) value: u64,
    pub(crate) length: usize,
}

impl Word {
    pub(crate) const ONE: Word = Word {
        value: 1,
        length: 1,
    };

    /// `self * other` rounded half up to `keep` digits, 1 to 19 of them, and how
    /// many places were dropped; `None` where more than nineteen would be.
    #[inline(always)]
    pub(crate) fn times(self, other: Word, keep: usize) -> Option<(Word, usize)> {
        let product = u128::from(self.value) * u128::from(other.value);
        let longest = self.length + other.length;
        let length = longest - usize::from(product < POWERS[longest - 1]);
        if length > keep + WORD_DIGITS {
            return None;
        }
        let (value, length, dropped) = round_double(product, length, keep);
        Some((Word { value, length }, dropped))
    }
}

impl Digits {
    /// The digits as a [`Word`], where there are at most nineteen.
    #[inline(always)]
    fn head_word(&self, keep: usize) -> Word {
        let value = if keep <= packed::PACKED_DIGITS {
            packed::value(self.packed_head(keep))
        } else {
            packed::word(&self[..keep])
        };
        Word {
            value,
            length: keep,
        }
    }

    /// All the digits as a [`Word`]; there are at most nineteen.
    pub(crate) fn as_word(&self) -> Word {
        self.head_word(self.len())
    }
}

/// The digits of `value`, which is below `10^38` and not zero, for `read` to look at.
fn with_double<T>(value: u128, read: impl FnOnce(&[u8]) -> T) -> T {
    let mut digits = [0u8; DOUBLE_DIGITS];
    let (high, low) = digits.split_at_mut(WORD_DIGITS);
    let half = |value: u128| u64::try_from(value).expect("below 10^19");
    packed::write_word(half(value / POWERS[WORD_DIGITS]), high);
    packed::write_word(half(value % POWERS[WORD_DIGITS]), low);
    let lead = digits.iter().take_while(|digit| **digit == 0).count();
    read(&digits[lead..])
}

/// The product of two digit strings without leading zeros, rounded half up to
/// `keep` digits, and how many places were dropped.
pub(crate) fn rounded_product(a: &[u8], b: &[u8], keep: usize) -> (Digits, usize) {
    if a.len() <= WORD_DIGITS && b.len() <= WORD_DIGITS {
        let product = u128::from(packed::word(a)) * u128::from(packed::word(b));
        return with_double(product, |digits| limbs::round_to(digits, keep));
    }
    limbs::rounded_product(a, b, keep)
}

impl Number {
    /// `self * other` at `digits`: num.arithmetic.cut, num.arithmetic.digits,
    /// num.arithmetic.range, num.limits.zero.
    pub fn mul(&self, other: &Number, digits: u64) -> Result<Number, ArithError> {
        if self.is_zero() || other.is_zero() {
            return Ok(Number::zero());
        }
        let left = Magnitude::cut(self, digits);
        let right = Magnitude::cut(other, digits);
        let precision = usize::try_from(digits.max(1)).unwrap_or(usize::MAX);
        let negative = self.negative != other.negative;
        let exponent = left.exponent + right.exponent;
        if left.keep <= WORD_DIGITS && right.keep <= WORD_DIGITS {
            let keep = if precision > WORD_DIGITS && left.keep + right.keep <= WORD_DIGITS {
                WORD_DIGITS
            } else {
                precision
            };
            if keep <= WORD_DIGITS
                && let Some((product, dropped)) = left.word().times(right.word(), keep)
            {
                return Number::in_range_or_error(
                    negative,
                    Digits::from_word(product.value, product.length),
                    exponent + signed_len(dropped),
                );
            }
        }
        let (product, dropped) = rounded_product(left.digits(), right.digits(), precision);
        Number::in_range_or_error(negative, product, exponent + signed_len(dropped))
    }
}

/// An operand cut to its first DIGITS plus one digits: num.arithmetic.cut.
#[derive(Clone, Copy)]
struct Magnitude<'a> {
    source: &'a Digits,
    keep: usize,
    /// The place of the last digit kept.
    exponent: i64,
}

impl<'a> Magnitude<'a> {
    #[inline(always)]
    fn cut(number: &'a Number, digits: u64) -> Self {
        let length = number.digits.len();
        let keep = length.min(working_length(digits));
        Magnitude {
            source: &number.digits,
            keep,
            exponent: i64::from(number.exponent) + signed_len(length - keep),
        }
    }

    fn digits(&self) -> &'a [u8] {
        &self.source[..self.keep]
    }

    /// The magnitude as a word; it has at most nineteen digits.
    #[inline(always)]
    fn word(&self) -> Word {
        self.source.head_word(self.keep)
    }

    /// The place of the first digit.
    #[inline(always)]
    fn first(&self) -> i64 {
        self.exponent + signed_len(self.keep) - 1
    }
}

/// Which division the caller wants.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum DivOp {
    /// `/`
    Divide,
    /// `%` -- the integer part of the quotient.
    IntegerDivide,
    /// `//` -- what is left of the dividend after the integer division.
    Remainder,
}

impl Number {
    /// `self / other`, `self % other` or `self // other` at `digits`:
    /// num.arithmetic.cut, num.arithmetic.divide, num.arithmetic.zero,
    /// num.arithmetic.integer, num.arithmetic.range, num.formats.trailing.
    pub fn div(&self, other: &Number, digits: u64, op: DivOp) -> Result<Number, ArithError> {
        if other.is_zero() {
            return Err(ArithError::DivideByZero);
        }
        if self.is_zero() {
            return Ok(Number::zero());
        }
        let dividend = Magnitude::cut(self, digits);
        let divisor = Magnitude::cut(other, digits);
        let negative = self.negative != other.negative;
        // The place of the quotient's first digit, or the place above it.
        let lead = dividend.first() - divisor.first();
        let precision = || {
            usize::try_from(digits.max(1))
                .ok()
                .filter(|digits| can_reserve(*digits))
                .ok_or(ArithError::SystemResources)
        };
        match op {
            DivOp::Divide => {}
            DivOp::IntegerDivide if lead < 0 => return Ok(Number::zero()),
            // The whole dividend remains, rounded to DIGITS as every remainder
            // is: the cut may have left it a digit more.
            DivOp::Remainder if lead < 0 => {
                let (rest, exponent) = dividend.rounded(precision()?);
                return Number::in_range_or_error(self.negative, rest, exponent);
            }
            DivOp::IntegerDivide | DivOp::Remainder => {}
        }
        let precision = precision()?;
        match op {
            DivOp::Divide => {
                let quotient = if dividend.keep <= WORD_DIGITS && divisor.keep <= WORD_DIGITS {
                    word_quotient(dividend.word(), divisor.word(), precision)
                } else {
                    None
                };
                quotient
                    .unwrap_or_else(|| {
                        long_quotient(dividend.digits(), divisor.digits(), precision)
                    })
                    .finish(negative, dividend.exponent - divisor.exponent)
            }
            DivOp::IntegerDivide => {
                dividend
                    .integer_part(&divisor, lead, precision)
                    .map(|quotient| Number {
                        negative: negative && !quotient.is_zero(),
                        ..quotient
                    })
            }
            DivOp::Remainder => dividend
                .rest(&divisor, lead, precision)
                .ok_or(ArithError::RemainderNotWhole)?
                .map_or(Ok(Number::zero()), |(rest, exponent)| {
                    Number::in_range_or_error(self.negative, rest, exponent)
                }),
        }
    }
}

/// A quotient rounded to a precision, as the digits it has before the zeros that
/// end it are removed. Places are counted from the difference of the operands'
/// exponents.
pub(crate) struct Quotient {
    /// The digits without the zeros that end them.
    digits: Digits,
    /// The place of the last of `digits`.
    exponent: i64,
    /// How many zeros a quotient that had to be rounded has after `digits`: the
    /// range is checked where they end (num.limits.underflow).
    zeros: usize,
}

impl Quotient {
    /// The quotient as a number, `exponent` being the difference of the operands'
    /// exponents.
    pub(crate) fn finish(self, negative: bool, exponent: i64) -> Result<Number, ArithError> {
        let last = self.exponent + exponent;
        let written = range_error(
            self.digits.len() + self.zeros,
            last - signed_len(self.zeros),
        );
        if let Some(error) = written {
            return Err(error);
        }
        Number::in_range_or_error(negative, self.digits, last)
    }

    /// A quotient of `digits`, which end at `exponent` and are not rounded yet.
    /// `exact` says that nothing follows them.
    fn new(mut digits: Digits, exponent: i64, exact: bool, precision: usize) -> Self {
        if exact {
            // Nothing is written after the last digit that is not zero, so the range
            // is checked there: num.limits.underflow.
            let last = exponent + signed_len(digits.strip_zeros());
            if digits.len() <= precision {
                return Quotient {
                    digits,
                    exponent: last,
                    zeros: 0,
                };
            }
            return Quotient::new(digits, last, false, precision);
        }
        let dropped = digits.round_off(precision);
        let zeros = digits.strip_zeros();
        Quotient {
            digits,
            exponent: exponent + signed_len(dropped + zeros),
            zeros,
        }
    }
}

/// `n / d` rounded to `precision` digits, where words hold the operands and the
/// quotient; `None` where they don't.
#[inline]
pub(crate) fn word_quotient(n: Word, d: Word, precision: usize) -> Option<Quotient> {
    if precision >= WORD_DIGITS {
        return None;
    }
    // With this many zeros after the numerator the integer quotient has one or
    // two digits more than the precision.
    let mut zeros = (precision + 1 + d.length).checked_sub(n.length)?;
    let packs = precision + 2 <= packed::PACKED_DIGITS;
    if !packs {
        // A word has no room for the second one: it is there where the numerator's
        // digits are not the lesser string.
        let below = u128::from(n.value) * POWERS[d.length] < u128::from(d.value) * POWERS[n.length];
        zeros -= usize::from(!below);
    }
    if n.length + zeros > DOUBLE_DIGITS {
        return None;
    }
    let numerator = u128::from(n.value) * POWERS[zeros];
    let (quotient, exact) = match u64::try_from(numerator) {
        Ok(numerator) => (numerator / d.value, numerator.is_multiple_of(d.value)),
        Err(_) => {
            let quotient = numerator / u128::from(d.value);
            let word = u64::cast_truncate(quotient);
            (word, quotient * u128::from(d.value) == numerator)
        }
    };
    if !packs {
        return Some(Quotient::new(
            Digits::from_word(quotient, precision + 1),
            -signed_len(zeros),
            exact,
            precision,
        ));
    }
    let digits = packed::from_value(quotient);
    let length = packed::length(digits);
    let exponent = -signed_len(zeros);
    if exact {
        let ending = packed::trailing_zeros(digits);
        return Some(Quotient::new(
            Digits::from_packed(packed::shift_down(digits, ending), length - ending),
            exponent + signed_len(ending),
            true,
            precision,
        ));
    }
    let mut kept = packed::round_off(digits, length - precision);
    let mut last = exponent + signed_len(length - precision);
    let mut places = precision;
    if packed::length(kept) > precision {
        kept = packed::shift_down(kept, 1);
        last += 1;
    }
    let ending = packed::trailing_zeros(kept);
    if ending > 0 {
        kept = packed::shift_down(kept, ending);
        places -= ending;
        last += signed_len(ending);
    }
    Some(Quotient {
        digits: Digits::from_packed(kept, places),
        exponent: last,
        zeros: ending,
    })
}

/// `n / d` rounded to `precision` digits, for digit strings without leading zeros.
pub(crate) fn long_quotient(n: &[u8], d: &[u8], precision: usize) -> Quotient {
    // The rounding looks at one digit past the precision.
    let want = precision.saturating_add(1);
    limbs::quotient_digits(n, d, want, |digits, zeros, exact| {
        Quotient::new(
            Digits::from_slice(digits),
            -signed_len(zeros),
            exact,
            precision,
        )
    })
}

impl Magnitude<'_> {
    /// The digits kept as a number of the given sign.
    fn to_number(self, negative: bool) -> Number {
        Number {
            negative,
            digits: Digits::from_slice(self.digits()),
            exponent: i32::try_from(self.exponent).expect("within the operand"),
        }
    }

    /// Whether the integer part of `self / divisor` has at most `precision`
    /// digits, `lead` being the difference of the places of their first digits.
    fn is_whole_at(&self, divisor: &Magnitude, lead: i64, precision: usize) -> bool {
        let precision = signed_len(precision.min(usize::MAX / 2));
        // The quotient's first digit stands at `lead`, or one place lower where
        // the divisor's digits are the greater string.
        match lead.cmp(&precision) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => self.is_below_at_front(divisor),
        }
    }

    /// Whether the digits of `self` are the lesser string of the two where both are
    /// read from their first digit, zeros standing for those that one lacks.
    fn is_below_at_front(&self, divisor: &Magnitude) -> bool {
        let (n, d) = (self.digits(), divisor.digits());
        let common = n.len().min(d.len());
        match n[..common].cmp(&d[..common]) {
            std::cmp::Ordering::Equal => d[common..].iter().any(|digit| *digit != 0),
            order => order.is_lt(),
        }
    }

    /// The integer part of `self / divisor` without a sign. It is an error where it
    /// has more than `precision` digits, and an overflow where it is above the range.
    fn integer_part(
        &self,
        divisor: &Magnitude,
        lead: i64,
        precision: usize,
    ) -> Result<Number, ArithError> {
        if !self.is_whole_at(divisor, lead, precision) {
            return Err(ArithError::IntegerDivideNotWhole);
        }
        if lead > i64::from(MAX_EXPONENT) {
            // Known before the division, whose digits would fill the range.
            let first = lead - i64::from(self.is_below_at_front(divisor));
            if let Some(error) = range_error(1, first) {
                return Err(error);
            }
        }
        let whole = |digits: Digits, exponent: i64| Number {
            negative: false,
            digits,
            exponent: i32::try_from(exponent).expect("within the operands' difference"),
        };
        let shift = self.exponent - divisor.exponent;
        if let Some((n, d)) = self.aligned(divisor) {
            return Ok(match n / u128::from(d) {
                0 => Number::zero(),
                quotient => match u64::try_from(quotient) {
                    Ok(word) if word < WORD_POWERS[WORD_DIGITS] => Number::from_word(word),
                    _ => whole(with_double(quotient, Digits::from_slice), 0),
                },
            });
        }
        let (n_zeros, d_zeros) = zeros_for(shift);
        if n_zeros > 0 {
            // A quotient that is whole without the numerator's zeros keeps them as
            // its exponent, so that a long run of them is not written out.
            let (quotient, exact) =
                limbs::integer_quotient((self.digits(), 0), (divisor.digits(), 0));
            if exact {
                return Ok(whole(quotient, shift));
            }
        }
        let (quotient, _) =
            limbs::integer_quotient((self.digits(), n_zeros), (divisor.digits(), d_zeros));
        Ok(if quotient.is_empty() {
            Number::zero()
        } else {
            whole(quotient, 0)
        })
    }

    /// What `self` leaves after the integer division by `divisor`, rounded to
    /// `precision` digits, with the place of its last digit; `Some(None)` where
    /// nothing is left, and `None` where the integer part has more than
    /// `precision` digits.
    #[expect(
        clippy::option_option,
        reason = "a refusal and an empty rest are two answers"
    )]
    /// The digits rounded to `precision`, and the place of the last of them.
    fn rounded(&self, precision: usize) -> (Digits, i64) {
        let digits = self.digits();
        if digits.len() <= precision {
            (Digits::from_slice(digits), self.exponent)
        } else {
            let (kept, dropped) = round_digits(digits, precision);
            (kept, self.exponent + signed_len(dropped))
        }
    }

    fn rest(
        &self,
        divisor: &Magnitude,
        lead: i64,
        precision: usize,
    ) -> Option<Option<(Digits, i64)>> {
        if !self.is_whole_at(divisor, lead, precision) {
            return None;
        }
        if lead == 0 && self.is_below_at_front(divisor) {
            return Some(Some(self.rounded(precision)));
        }
        let last = self.exponent.min(divisor.exponent);
        let mut rest = if let Some((n, d)) = self.aligned(divisor) {
            match n % u128::from(d) {
                0 => return Some(None),
                rest => Number::from_word(u64::cast_truncate(rest)).digits,
            }
        } else {
            let (n_zeros, d_zeros) = zeros_for(self.exponent - divisor.exponent);
            let (rest, dropped) = limbs::rounded_rest(
                (self.digits(), n_zeros),
                (divisor.digits(), d_zeros),
                precision,
            );
            return Some((!rest.is_empty()).then(|| (rest, last + signed_len(dropped))));
        };
        let dropped = rest.round_off(precision);
        Some(Some((rest, last + signed_len(dropped))))
    }

    /// Both operands as whole numbers of the lower of their last places, where a
    /// double word and a word hold them.
    #[inline]
    fn aligned(&self, divisor: &Magnitude) -> Option<(u128, u64)> {
        if self.keep > WORD_DIGITS || divisor.keep > WORD_DIGITS {
            return None;
        }
        let (n_zeros, d_zeros) = zeros_for(self.exponent - divisor.exponent);
        if self.keep + n_zeros > DOUBLE_DIGITS || divisor.keep + d_zeros > WORD_DIGITS {
            return None;
        }
        Some((
            u128::from(self.word().value) * POWERS[n_zeros],
            divisor.word().value * WORD_POWERS[d_zeros],
        ))
    }
}

/// The zeros that bring a dividend and a divisor to one last place, `shift` being
/// the difference of their exponents.
#[inline(always)]
fn zeros_for(shift: i64) -> (usize, usize) {
    let distance = usize::try_from(shift.unsigned_abs()).unwrap_or(usize::MAX / 2);
    if shift >= 0 {
        (distance, 0)
    } else {
        (0, distance)
    }
}

impl Number {
    /// The whole number `value`, which is not zero and below `10^19`.
    fn from_word(value: u64) -> Self {
        let length = usize::cast_from(value.ilog10()) + 1;
        Number {
            negative: false,
            digits: Digits::from_word(value, length),
            exponent: 0,
        }
    }
}

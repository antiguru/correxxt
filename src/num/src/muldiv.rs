//! Multiplication and division.

use correxxt_cast::CastFrom;

use crate::{ArithError, Digits, Number, last_digit};

impl Number {
    /// `self * other` at `digits`: num.arithmetic.cut, num.arithmetic.digits,
    /// num.arithmetic.range, num.limits.zero.
    pub fn mul(&self, other: &Number, digits: u64) -> Result<Number, ArithError> {
        todo!()
    }
}

/// The exact product, when both operands are plain integers whose digits and
/// product an `i64` holds, and the product needs no rounding at `digits`.
fn exact_integer_product(left: &Number, right: &Number, digits: u64) -> Option<Number> {
    if left.exponent != 0 || right.exponent != 0 {
        return None;
    }
    let width = left.digits.len() + right.digits.len();
    if width > 18 || u64::cast_from(width) > digits {
        return None;
    }
    let fold = |number: &Number| {
        number
            .digits
            .iter()
            .fold(0i64, |acc, digit| acc * 10 + i64::from(*digit))
    };
    let mut product = Number::from_i64(fold(left) * fold(right));
    product.negative = left.negative != right.negative;
    Some(product)
}

/// The widest digit string a `u64` holds whatever its digits are.
const WORD_DIGITS: usize = 19;

/// The whole number a digit string of at most [`WORD_DIGITS`] spells.
fn fold_digits(digits: &[u8]) -> u64 {
    digits
        .iter()
        .fold(0u64, |acc, digit| acc * 10 + u64::from(*digit))
}

/// Exact product of two digit vectors, most significant first.
fn mul_magnitudes(a: &[u8], b: &[u8]) -> Digits {
    if a.len() <= WORD_DIGITS && b.len() <= WORD_DIGITS {
        return word_product(a, b);
    }
    let product = crate::limbs::mul(
        &crate::limbs::from_digits(a, 0),
        &crate::limbs::from_digits(b, 0),
    );
    Digits::from_vec(crate::limbs::to_digits(&product))
}

/// [`mul_magnitudes`] for operands a `u64` holds each, whose product a
/// `u128` holds.
fn word_product(a: &[u8], b: &[u8]) -> Digits {
    let product = u128::from(fold_digits(a)) * u128::from(fold_digits(b));
    let mut buf = [0u8; 2 * WORD_DIGITS];
    let (mut word, mut end) = match u64::try_from(product) {
        Ok(word) => (word, buf.len()),
        Err(_) => {
            const SPLIT: u128 = 10_000_000_000_000_000_000;
            let half = |value: u128| u64::try_from(value).expect("below 10^19");
            let mut low = half(product % SPLIT);
            for slot in buf[WORD_DIGITS..].iter_mut().rev() {
                *slot = last_digit(low);
                low /= 10;
            }
            (half(product / SPLIT), WORD_DIGITS)
        }
    };
    loop {
        end -= 1;
        buf[end] = last_digit(word);
        word /= 10;
        if word == 0 {
            break;
        }
    }
    Digits::from_slice(&buf[end..])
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
        todo!()
    }
}

/// The widest divisor [`short_divide`] can carry in a machine word.
const SHORT_DIVISOR_DIGITS: usize = 18;

/// Divides two digit strings, returning up to `want` significant quotient
/// digits and how many digits of the numerator (padded with zeros past its
/// end) were consumed to produce them. The division also stops once it has
/// consumed `max_consumed` digits, or as soon as it comes out even once the
/// numerator's own digits are used up.
fn long_divide(n: &[u8], d: &[u8], want: usize, max_consumed: usize) -> (Digits, usize) {
    let want = if max_consumed == usize::MAX {
        want
    } else {
        let first = first_quotient_digit(n, d);
        if max_consumed < first {
            return (Digits::new(), max_consumed);
        }
        want.min(max_consumed - first + 1)
    };
    if d.len() <= SHORT_DIVISOR_DIGITS {
        let divisor = fold_digits(d);
        if divisor != 0 {
            if want < LIMB_SHORT_QUOTIENT || !short_quotient_is_long(n, divisor, want) {
                return short_divide(n, divisor, d.len(), want);
            }
            return limb_divide(n, d, want);
        }
    }
    if want.saturating_mul(d.len()) >= LIMB_QUOTIENT && want <= LIMB_QUOTIENT_MAX {
        return limb_divide(n, d, want);
    }
    todo!("a divisor wider than a word, for a quotient that limb_divide does not take")
}

/// Whether a quotient by a divisor a word holds runs long enough that the
/// limb route pays: not when it comes out even a few digits past a numerator
/// a word holds, which is where the short division stops early and the limb
/// route would not.
#[inline(never)]
fn short_quotient_is_long(n: &[u8], divisor: u64, want: usize) -> bool {
    want <= LIMB_QUOTIENT_MAX
        && !(n.len() <= SHORT_DIVISOR_DIGITS
            && terminating_zeros(fold_digits(n) % divisor, divisor).is_some())
}

/// How many zeros after a numerator leaving `residue` modulo `divisor` it
/// takes for the division to come out even, if it ever does. It does within
/// as many zeros as the divisor has factors of 2 or 5, which is at most 59
/// for a divisor below 10^18; and below 10^18 the residue times ten still
/// fits a `u64`.
fn terminating_zeros(mut residue: u64, divisor: u64) -> Option<usize> {
    debug_assert!(divisor < 1_000_000_000_000_000_000, "a short divisor");
    for zeros in 0..64 {
        if residue == 0 {
            return Some(zeros);
        }
        residue = residue * 10 % divisor;
    }
    None
}

/// The numerator digit whose consumption produces the first significant
/// quotient digit: the divisor's length if the numerator's first that many
/// digits are at least the divisor, and one more otherwise.
fn first_quotient_digit(n: &[u8], d: &[u8]) -> usize {
    let head = n.iter().copied().chain(std::iter::repeat(0)).take(d.len());
    if head.cmp(d.iter().copied()).is_ge() {
        d.len()
    } else {
        d.len() + 1
    }
}

/// From this many quotient digits on, even a divisor [`short_divide`] takes
/// divides faster nine digits at a time.
const LIMB_SHORT_QUOTIENT: usize = 64;

/// Below this many quotient-digit-by-divisor-digit steps, converting to limbs
/// and back costs more than it saves.
const LIMB_QUOTIENT: usize = 100;

/// Above this many quotient digits [`limb_divide`] would build a numerator of
/// that length up front.
const LIMB_QUOTIENT_MAX: usize = 1 << 24;

/// [`long_divide`] as whole-number division over limbs. The digits the
/// digit-at-a-time division produces after consuming `i` numerator digits
/// are the quotient of those `i` digits (zero-padded past the numerator's
/// end) by the divisor, so its whole quotient is one division at the digit
/// where it would stop. That is the `want`th quotient digit, or the first
/// digit past the numerator's own where the division comes out even.
#[inline(never)]
fn limb_divide(n: &[u8], d: &[u8], want: usize) -> (Digits, usize) {
    use crate::limbs::{divide, from_digits, to_digits};
    debug_assert!(
        n.first().is_some_and(|lead| *lead != 0),
        "a canonical numerator"
    );
    debug_assert!(
        d.first().is_some_and(|lead| *lead != 0),
        "a canonical divisor"
    );
    if want == 0 {
        return (Digits::new(), 0);
    }
    let first = first_quotient_digit(n, d);
    let mut stop = first.saturating_add(want - 1);
    if stop > n.len() && d.len() <= SHORT_DIVISOR_DIGITS {
        let divisor = fold_digits(d);
        let residue = from_digits(n, 0).iter().rev().fold(0u64, |acc, limb| {
            u64::try_from(
                (u128::from(acc) * 1_000_000_000 + u128::from(*limb)) % u128::from(divisor),
            )
            .expect("below the divisor")
        });
        if let Some(zeros) = terminating_zeros(residue, divisor) {
            stop = stop.min(first.max(n.len() + zeros));
        }
    }
    let numerator = if stop <= n.len() {
        from_digits(&n[..stop], 0)
    } else {
        from_digits(n, stop - n.len())
    };
    let (quotient, rem) = divide(&numerator, &from_digits(d, 0));
    let mut q = to_digits(&quotient);
    debug_assert_eq!(q.len(), stop + 1 - first, "one digit per consumed digit");
    if rem.is_empty() && stop >= n.len() {
        let earliest = first.max(n.len());
        while stop > earliest && q.last() == Some(&0) {
            q.pop();
            stop -= 1;
        }
    }
    (Digits::from_vec(q), stop)
}

/// [`long_divide`] for a divisor a `u64` holds, which is the schoolbook short
/// division: one hardware divide per quotient digit, and no working storage
/// at all.
fn short_divide(n: &[u8], divisor: u64, divisor_len: usize, want: usize) -> (Digits, usize) {
    const STACK_QUOTIENT: usize = 64;
    if want <= STACK_QUOTIENT {
        let mut quotient = [0u8; STACK_QUOTIENT];
        let mut length = 0usize;
        let mut remainder = 0u64;
        let mut i = 0usize;
        let exhausted = n.len().saturating_add(want).saturating_add(divisor_len);
        while length < want {
            let next = if i < n.len() { n[i] } else { 0 };
            i += 1;
            remainder = remainder * 10 + u64::from(next);
            let digit = u8::try_from(remainder / divisor).expect("a remainder below 10 * divisor");
            remainder %= divisor;
            if length == 0 && digit == 0 {
                if i > exhausted {
                    break;
                }
                continue;
            }
            quotient[length] = digit;
            length += 1;
            if remainder == 0 && i >= n.len() {
                break;
            }
        }
        return (Digits::from_slice(&quotient[..length]), i);
    }
    let mut remainder = 0u64;
    let mut q = Digits::new();
    let mut i = 0usize;
    let exhausted = n.len().saturating_add(want).saturating_add(divisor_len);

    while q.len() < want {
        let next = if i < n.len() { n[i] } else { 0 };
        i += 1;
        remainder = remainder * 10 + u64::from(next);
        let digit = u8::try_from(remainder / divisor).expect("a remainder below 10 * divisor");
        remainder %= divisor;
        if q.is_empty() && digit == 0 {
            if i > exhausted {
                break;
            }
            continue;
        }
        q.push(digit);
        if remainder == 0 && i >= n.len() {
            break;
        }
    }
    (q, i)
}

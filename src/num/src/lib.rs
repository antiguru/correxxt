//! Rexx decimal arithmetic.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

use std::borrow::Cow;

use correxxt_cast::CastFrom;

mod addsub;
mod columns;
mod compare;
mod digits;
mod limbs;
mod muldiv;
mod packed;
mod pow;
mod rounding;
mod scaled;
pub use scaled::Scaled;

pub use compare::{
    CompareOp, compare, compare_bytes, compare_decoded, compare_numbers, compare_strings,
    compare_with_null,
};
pub(crate) use digits::Digits;
pub use muldiv::DivOp;
mod settings;
pub use settings::{Form, Settings, SettingsError};
mod format;
pub use format::FormatError;

/// Rexx's default `NUMERIC DIGITS`.
pub const DEFAULT_DIGITS: u64 = 9;

/// The largest adjusted exponent a Rexx number may have. Beyond this a
/// literal will not convert (error 41) and an arithmetic result overflows
/// (error 42).
pub const MAX_EXPONENT: i32 = 999_999_999;
pub const MIN_EXPONENT: i32 = -999_999_999;

/// The precision an argument is converted to a machine integer under, and the
/// width of that integer in decimal digits.
pub const ARGUMENT_DIGITS: usize = 18;

/// The precision a native argument converts to a 64-bit integer under.
pub const DIGITS64: usize = 20;

/// What arithmetic can fail with, carrying the interpreter's error numbers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ArithError {
    /// A result whose first digit stands above `MAX_EXPONENT`. Error 42.901;
    /// `additional()` is `[adjusted_exponent, "9"]`.
    Overflow { adjusted_exponent: i32 },
    /// A result whose last digit stands below `MIN_EXPONENT`. Error 42.902;
    /// `additional()` is `[exponent, "9"]`, the exponent of the last digit.
    Underflow { exponent: i32 },
    /// Zero raised to a negative power. Error 42.903, no substitution.
    ZeroToNegativePower,
    /// A power that the test before the computation refuses. Error 42.1;
    /// `additional()` is `[base, "**", exponent]`.
    PowerOverflow { base: Number, exponent: Number },
    /// A zero divisor, for `/`, `%`, or `//` alike. Error 42.003, no
    /// substitution.
    DivideByZero,
    /// An exponent computation left the `i32` range, which no operands in range
    /// can make it do. No substitution. Error 42.0.
    ExponentComputationOverflow,
    /// `%`'s integer part needs more digits than DIGITS allows. Error 26.11, no
    /// substitution.
    IntegerDivideNotWhole,
    /// `//`'s integer part needs more digits than DIGITS allows. Error 26.12, no
    /// substitution.
    RemainderNotWhole,
    /// `**`'s exponent, after rounding to DIGITS, is not a whole number.
    /// Error 26.8; `additional()` is `[exponent]`.
    PowerExponentNotWhole { exponent: Number },
    /// Storage for DIGITS digits could not be had. Error 5, no substitution.
    SystemResources,
}

impl ArithError {
    /// The major number a trapped Rexx program sees in `RC`.
    pub fn code(self) -> u16 {
        match self {
            ArithError::Overflow { .. }
            | ArithError::Underflow { .. }
            | ArithError::ZeroToNegativePower
            | ArithError::PowerOverflow { .. }
            | ArithError::DivideByZero
            | ArithError::ExponentComputationOverflow => 42,
            ArithError::IntegerDivideNotWhole
            | ArithError::RemainderNotWhole
            | ArithError::PowerExponentNotWhole { .. } => 26,
            ArithError::SystemResources => 5,
        }
    }

    /// The `(major, sub)` pair of this failure's message, `condition('o')~code`.
    pub fn sub_code(&self) -> (u16, u16) {
        match self {
            ArithError::Overflow { .. } => (42, 901),
            ArithError::Underflow { .. } => (42, 902),
            ArithError::ZeroToNegativePower => (42, 903),
            ArithError::PowerOverflow { .. } => (42, 1),
            ArithError::DivideByZero => (42, 3),
            ArithError::ExponentComputationOverflow => (42, 0),
            ArithError::IntegerDivideNotWhole => (26, 11),
            ArithError::RemainderNotWhole => (26, 12),
            ArithError::PowerExponentNotWhole { .. } => (26, 8),
            ArithError::SystemResources => (5, 0),
        }
    }

    /// The substitution values, as `condition('o')~additional` answers them: an empty
    /// array for a message with none.
    pub fn additional(&self) -> Vec<String> {
        match self {
            ArithError::Overflow { adjusted_exponent } => {
                vec![adjusted_exponent.to_string(), "9".to_string()]
            }
            ArithError::Underflow { exponent } => vec![exponent.to_string(), "9".to_string()],
            ArithError::PowerOverflow { base, exponent } => {
                vec![
                    full_precision(base),
                    "**".to_string(),
                    full_precision(exponent),
                ]
            }
            ArithError::PowerExponentNotWhole { exponent } => vec![full_precision(exponent)],
            ArithError::ZeroToNegativePower
            | ArithError::DivideByZero
            | ArithError::ExponentComputationOverflow
            | ArithError::IntegerDivideNotWhole
            | ArithError::RemainderNotWhole
            | ArithError::SystemResources => vec![],
        }
    }

    /// The message text for this failure, from the generated table.
    pub fn message(&self) -> String {
        let (major, sub) = self.sub_code();
        let subs = self.additional();
        let refs: Vec<&str> = subs.iter().map(String::as_str).collect();
        error_text(major, sub, &refs)
    }
}

/// Renders `n` using every digit it stores, for the substitutions that echo an
/// operand back.
fn full_precision(n: &Number) -> String {
    n.format(u64::cast_from(n.digits.len()))
}

/// `10^digits - 1`, capped at the platform's integer width.
fn max_value_for_digits(digits: usize) -> i64 {
    let capped = digits.min(ARGUMENT_DIGITS);
    let mut max: i64 = 0;
    for _ in 0..capped {
        max = max * 10 + 9;
    }
    max
}

/// [`Number::whole_value`] for a value a caller already holds as an `i64`,
/// where that answer needs no [`Number`] built to reach it.
pub fn whole_i64(value: i64, digits: usize) -> Option<i64> {
    (value.unsigned_abs() <= max_value_for_digits(digits).unsigned_abs()).then_some(value)
}

/// `digits + 1` as a length, saturated.
pub(crate) fn working_length(digits: u64) -> usize {
    usize::try_from(digits.saturating_add(1)).unwrap_or(usize::MAX)
}

/// A length as an `i64`, which holds every length: a slice is never longer
/// than `isize::MAX`.
#[inline(always)]
pub(crate) fn signed_len(len: usize) -> i64 {
    i64::try_from(len).expect("a length is at most isize::MAX")
}

/// A digit count as an `i32`, the exponent's type, saturated at `i32::MAX`.
/// A count that large puts the number's first digit past [`MAX_EXPONENT`]
/// whatever its exponent, so the saturated count still fails every range
/// check the true one would.
#[inline(always)]
pub(crate) fn signed_count(len: usize) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

/// A power of ten as an `i32`, held at the type's ends.
#[inline(always)]
fn clamped(exponent: i64) -> i32 {
    i32::try_from(exponent).unwrap_or(if exponent < 0 { i32::MIN } else { i32::MAX })
}

/// The range error of a nonzero number of `length` digits whose last digit
/// stands at `exponent`: num.limits.overflow, num.limits.underflow.
#[inline(always)]
pub(crate) fn range_error(length: usize, exponent: i64) -> Option<ArithError> {
    let adjusted = exponent + signed_len(length) - 1;
    if adjusted > i64::from(MAX_EXPONENT) {
        Some(ArithError::Overflow {
            adjusted_exponent: clamped(adjusted),
        })
    } else if exponent < i64::from(MIN_EXPONENT) {
        Some(ArithError::Underflow {
            exponent: clamped(exponent),
        })
    } else {
        None
    }
}

/// The last decimal digit of `value`.
#[inline(always)]
pub(crate) fn last_digit<T>(value: T) -> u8
where
    T: std::ops::Rem<Output = T> + From<u8>,
    u8: TryFrom<T>,
{
    match u8::try_from(value % T::from(10)) {
        Ok(digit) => digit,
        Err(_) => unreachable!("a remainder by ten is a digit"),
    }
}

/// The number that `digits`, at most thirty-eight of them, spells.
fn wide_word(digits: &[u8]) -> u128 {
    let (high, low) = digits.split_at(digits.len().saturating_sub(18));
    u128::from(packed::word(high)) * 1_000_000_000_000_000_000 + u128::from(packed::word(low))
}

/// The first `keep` digits of `digits` (at least one, and fewer than there are),
/// rounded half up on the first digit dropped, with how many places were
/// dropped: [`Digits::round_off`] of digits that stay as they are.
pub(crate) fn round_digits(digits: &[u8], keep: usize) -> (Digits, usize) {
    let mut kept = Digits::from_slice(&digits[..keep]);
    let dropped = digits.len() - keep;
    if digits[keep] >= 5 && packed::increment(&mut kept) {
        kept[0] = 1;
        return (kept, dropped + 1);
    }
    (kept, dropped)
}

/// Fills `&1`, `&2`, … placeholders in a message with `subs`.
pub(crate) fn substitute(text: &str, subs: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let digits_start = i + c.len_utf8();
        let mut digits_end = digits_start;
        while let Some(&(j, d)) = chars.peek() {
            if !d.is_ascii_digit() {
                break;
            }
            digits_end = j + d.len_utf8();
            chars.next();
        }
        match text[digits_start..digits_end].parse::<usize>() {
            Ok(n) if n >= 1 && n <= subs.len() => out.push_str(subs[n - 1]),
            _ => {
                out.push('&');
                out.push_str(&text[digits_start..digits_end]);
            }
        }
    }
    out
}

#[cfg(test)]
mod substitute_tests {
    use super::substitute;

    #[test]
    fn fills_placeholders_in_order() {
        assert_eq!(substitute("&1 and &2", &["a", "b"]), "a and b");
    }

    #[test]
    fn a_substitution_value_shaped_like_a_placeholder_does_not_get_rewritten_again() {
        assert_eq!(substitute("… &1 … &2", &["&2", "X"]), "… &2 … X");
    }

    #[test]
    fn an_unsupplied_or_malformed_placeholder_passes_through_unchanged() {
        assert_eq!(substitute("&1 &9 &", &["a"]), "a &9 &");
    }
}

/// Looks up `major.sub` in the generated message table and fills its
/// placeholders from `subs`.
pub(crate) fn error_text(major: u16, sub: u16, subs: &[&str]) -> String {
    let m = correxxt_inventory::errors::lookup(major, sub)
        .unwrap_or_else(|| panic!("no interpreter message for {major}.{sub:03}"));
    substitute(m.text, subs)
}

/// A decimal number: `digits * 10^exponent`, with a sign.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Number {
    pub(crate) negative: bool,
    /// Most significant first, each value 0..=9. Never empty. Has no leading
    /// zero unless the value is zero, in which case it is exactly `[0]`.
    pub(crate) digits: Digits,
    pub(crate) exponent: i32,
}

/// A `Number` at 40 bytes is what `correxxt-core`'s `Body::Num` absorbs without
/// `Body` growing, and `Body`'s width is every arena slot's width. Measured
/// either side of the inline digit buffer landing: `Number` 32 then 40, with
/// `Body` 80 and `Slot` 96 both times.
const _: () = assert!(size_of::<Number>() <= 40);

impl Number {
    /// The canonical zero. Every spelling of zero collapses to this: `0` is
    /// printed for `-0`, `0.0` and `00.00` alike.
    #[inline(always)]
    pub const fn zero() -> Self {
        Number {
            negative: false,
            digits: Digits::single(0),
            exponent: 0,
        }
    }

    #[inline(always)]
    /// How many digits this number stores, trailing zeros included.
    pub fn digit_count(&self) -> usize {
        self.digits.len()
    }

    /// The bytes this number holds outside its own value: none while its
    /// digits fit the inline buffer, else the capacity of the buffer that
    /// holds them.
    #[inline(always)]
    pub fn heap_bytes(&self) -> usize {
        self.digits.heap_bytes()
    }

    /// A length that no rendering of this number at any `NUMERIC DIGITS`
    /// and form exceeds: its digits, its exponent's magnitude in zeros, and
    /// room for a sign, a point, a leading `0.`, a carry and an exponent.
    #[inline(always)]
    pub fn rendering_bound(&self) -> usize {
        self.digits
            .len()
            .saturating_add(usize::cast_from(self.exponent.unsigned_abs()))
            .saturating_add(16)
    }

    #[inline(always)]
    pub fn is_zero(&self) -> bool {
        // Only zero starts with a zero.
        self.digits.first_digit() == 0
    }

    /// The number `value` denotes, built directly.
    pub fn from_i64(value: i64) -> Self {
        if value == 0 {
            return Number::zero();
        }
        let mut magnitude = value.unsigned_abs();
        let len = usize::cast_from(magnitude.ilog10()) + 1;
        let mut digits = Digits::zeros(len);
        let out = &mut digits[..];
        let mut cursor = len;
        while cursor > 0 {
            cursor -= 1;
            out[cursor] = last_digit(magnitude);
            magnitude /= 10;
        }
        Number {
            negative: value < 0,
            digits,
            exponent: 0,
        }
    }

    /// The integer this is already written as, at `digits` precision, or
    /// `None` when it is not written that way.
    pub fn plain_integer(&self, digits: u64) -> Option<i64> {
        let exponent = u64::try_from(self.exponent).ok()?;
        let width = u64::cast_from(self.digits.len()) + exponent;
        if width > digits || width > 19 {
            return None;
        }
        let mut value: i64 = 0;
        for digit in &self.digits {
            value = value.checked_mul(10)?.checked_add(i64::from(*digit))?;
        }
        for _ in 0..exponent {
            value = value.checked_mul(10)?;
        }
        Some(if self.negative { -value } else { value })
    }

    /// The integer this **renders** as at `digits` precision, or `None` when
    /// its rendering is not a plain run of decimal digits.
    pub fn rendered_integer(&self, digits: u64) -> Option<i64> {
        let keep = usize::try_from(digits).unwrap_or(usize::MAX);
        let rounds = keep != 0 && self.digits.len() > keep && !self.is_zero();

        let round_up = rounds && self.digits[keep] >= 5;
        let grew = round_up && self.digits[..keep].iter().all(|d| *d == 9);
        let (length, exponent) = if rounds {
            (
                keep,
                i64::from(self.exponent) + signed_len(self.digits.len() - keep) + i64::from(grew),
            )
        } else {
            (self.digits.len(), i64::from(self.exponent))
        };

        let adjusted = exponent + signed_len(length) - 1;
        let trigger = i64::try_from(digits).unwrap_or(i64::MAX);
        let plain = if adjusted >= trigger
            || (adjusted < 0 && exponent.abs() > trigger.saturating_mul(2))
        {
            length == 1 && adjusted == 0
        } else {
            exponent >= 0
        };
        if !plain {
            return None;
        }

        if signed_len(length) + exponent > 19 {
            return self.digits[..length].iter().all(|d| *d == 0).then_some(0);
        }
        let mut value: i128 = 0;
        for &digit in &self.digits[..length] {
            value = value * 10 + i128::from(digit);
        }
        if grew {
            value = 10i128.pow(u32::try_from(length).expect("at most 19 digits") - 1);
        } else if round_up {
            value += 1;
        }
        for _ in 0..exponent {
            value *= 10;
        }
        if self.negative {
            value = -value;
        }
        i64::try_from(value).ok()
    }

    /// The same magnitude with the sign cleared, which is what `ABS` needs
    /// and nothing here could otherwise express: `negative` is private to
    /// this crate.
    pub fn abs(&self) -> Self {
        Number {
            negative: false,
            digits: self.digits.clone(),
            exponent: self.exponent,
        }
    }

    /// `-1`, `0` or `1`, which is what `SIGN` answers.
    pub fn signum(&self) -> i8 {
        if self.is_zero() {
            0
        } else if self.negative {
            -1
        } else {
            1
        }
    }

    /// Parses a Rexx number, or `None` if the string is not one.
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_bytes(text.as_bytes())
    }

    /// [`parse`](Self::parse), over the bytes a Rexx string actually is.
    pub fn parse_bytes(bytes: &[u8]) -> Option<Self> {
        fn is_blank(byte: u8) -> bool {
            byte == b' ' || byte == b'\t'
        }
        let mut i = 0;
        while i < bytes.len() && is_blank(bytes[i]) {
            i += 1;
        }
        if i == bytes.len() {
            return None;
        }

        let signed = bytes[i] == b'+' || bytes[i] == b'-';
        let negative = bytes[i] == b'-';
        if signed {
            i += 1;
            while i < bytes.len() && is_blank(bytes[i]) {
                i += 1;
            }
        }

        let mut digits = Digits::new();
        let mut seen_digit = false;
        let mut decimals: i32 = 0;
        let mut seen_point = false;

        while i < bytes.len() {
            match bytes[i] {
                b'0'..=b'9' => {
                    seen_digit = true;
                    digits.push(bytes[i] - b'0');
                    if seen_point {
                        decimals += 1;
                    }
                    i += 1;
                }
                b'.' if !seen_point => {
                    seen_point = true;
                    i += 1;
                }
                _ => break,
            }
        }
        if !seen_digit {
            return None;
        }

        let mut exponent = -decimals;
        let mut written_exponent: Option<i64> = None;
        if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
            i += 1;
            let exp_negative = match bytes.get(i) {
                Some(b'+') => {
                    i += 1;
                    false
                }
                Some(b'-') => {
                    i += 1;
                    true
                }
                _ => false,
            };
            let start = i;
            let mut value: i64 = 0;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                value = value
                    .saturating_mul(10)
                    .saturating_add(i64::from(bytes[i] - b'0'));
                i += 1;
            }
            if i == start {
                return None;
            }
            let signed = if exp_negative { -value } else { value };
            written_exponent = Some(signed);
            exponent = exponent.saturating_add(
                i32::try_from(
                    signed.clamp(i64::from(MIN_EXPONENT) * 2, i64::from(MAX_EXPONENT) * 2),
                )
                .expect("twice the exponent range fits an i32"),
            );
        }

        while i < bytes.len() && is_blank(bytes[i]) {
            i += 1;
        }
        if i != bytes.len() {
            return None;
        }

        let assembled = Self::assemble(negative, digits, exponent);
        if !assembled.is_zero() {
            if let Some(written) = written_exponent
                && !(i64::from(MIN_EXPONENT)..=i64::from(MAX_EXPONENT)).contains(&written)
            {
                return None;
            }
            if !assembled.in_range() {
                return None;
            }
        }
        Some(assembled)
    }

    /// True when every digit of the number lies within 10^±`MAX_EXPONENT`.
    #[inline(always)]
    pub(crate) fn in_range(&self) -> bool {
        self.adjusted_exponent() <= MAX_EXPONENT && self.exponent >= MIN_EXPONENT
    }

    /// Fails with `Overflow`/`Underflow` when an arithmetic result is outside the
    /// representable range.
    #[inline(always)]
    pub(crate) fn check_range(&self) -> Result<(), ArithError> {
        if self.is_zero() || self.in_range() {
            return Ok(());
        }
        if self.adjusted_exponent() > MAX_EXPONENT {
            Err(ArithError::Overflow {
                adjusted_exponent: self.adjusted_exponent(),
            })
        } else {
            Err(ArithError::Underflow {
                exponent: self.exponent,
            })
        }
    }

    /// The nonzero result of an operation, whose first digit is not zero, or the
    /// range error of [`check_range`](Self::check_range). The exponent of a
    /// product or a quotient can stand outside an `i32`'s range.
    #[inline]
    pub(crate) fn in_range_or_error(
        negative: bool,
        digits: Digits,
        exponent: i64,
    ) -> Result<Self, ArithError> {
        range_error(digits.len(), exponent).map_or_else(
            || {
                Ok(Number {
                    negative,
                    digits,
                    exponent: clamped(exponent),
                })
            },
            Err,
        )
    }

    /// Strips leading zeros and collapses any zero to the canonical form.
    #[inline(always)]
    pub(crate) fn assemble(negative: bool, mut digits: Digits, exponent: i32) -> Self {
        let lead = digits.iter().take_while(|d| **d == 0).count();
        if lead == digits.len() {
            return Number::zero();
        }
        digits.drop_front(lead);
        Number {
            negative,
            digits,
            exponent,
        }
    }

    /// The power of ten of the most significant digit. This is what the
    /// display thresholds are expressed in terms of.
    #[inline(always)]
    fn adjusted_exponent(&self) -> i32 {
        self.exponent
            .saturating_add(signed_count(self.digits.len()) - 1)
    }

    /// The magnitude of the value rounded half up to `digits` significant digits,
    /// where that is whole and has at most [`DIGITS64`] digits before the point.
    fn whole_magnitude(&self, digits: usize) -> Option<u128> {
        let length = self.digits.len();
        let keep = if digits == 0 {
            length
        } else {
            length.min(digits)
        };
        let up = keep < length && self.digits[keep] >= 5;
        // The digits before the point, or how far below it the first one stands.
        let point = signed_len(length) + i64::from(self.exponent);
        let Ok(point) = usize::try_from(point) else {
            return self.is_zero().then_some(0);
        };
        if point > DIGITS64 {
            return None;
        }
        let kept = &self.digits[..keep];
        // Rounding up makes the fraction whole only where it is all nines, and
        // then raises the integer part by one.
        let (whole, fraction) = kept.split_at(point.min(keep));
        let filler = if up { 9 } else { 0 };
        if point > keep {
            // The dropped digits stand before the point: their places are zeros.
            let unit = 10u128.pow(u32::try_from(point - keep).expect("at most DIGITS64"));
            return Some((wide_word(whole) + u128::from(up)) * unit);
        }
        fraction
            .iter()
            .all(|digit| *digit == filler)
            .then(|| wide_word(whole) + u128::from(up))
    }

    /// The value as a whole number under `digits` precision, or `None` if it has
    /// none: conv.whole.digits, with `digits` in place of 18.
    pub fn whole_value(&self, digits: usize) -> Option<i64> {
        let magnitude = i64::try_from(self.whole_magnitude(digits)?).ok()?;
        if magnitude > max_value_for_digits(digits) {
            return None;
        }
        Some(if self.negative { -magnitude } else { magnitude })
    }

    /// [`whole_magnitude`](Self::whole_magnitude) as 64 bits hold it. A magnitude of
    /// `2^64` or more is taken modulo `2^64`, and is refused where that leaves less
    /// than a tenth of it.
    fn word_magnitude(&self, digits: usize) -> Option<u64> {
        use correxxt_cast::CastTruncate;
        let magnitude = self.whole_magnitude(digits)?;
        let word = u64::cast_truncate(magnitude);
        (u128::from(word) == magnitude
            || (magnitude < 10u128.pow(20) && u128::from(word) >= magnitude / 10))
            .then_some(word)
    }

    /// The value as an `i64` under `digits` precision, or `None` where it has
    /// none. The least `i64` converts only as written without a decimal part and
    /// with no more than `digits` digits. A fraction that rounds to one keeps its
    /// sign (`-0.999999999999999999999` is `-1`).
    pub fn int64_value(&self, digits: usize) -> Option<i64> {
        let magnitude = self.word_magnitude(digits)?;
        if !self.negative {
            return i64::try_from(magnitude).ok();
        }
        if magnitude == i64::MIN.unsigned_abs() {
            return (self.exponent >= 0 && self.digits.len() <= digits).then_some(i64::MIN);
        }
        i64::try_from(magnitude).ok().map(|value| -value)
    }

    /// The value as a `u64` under `digits` precision, or `None` where it has
    /// none, as every negative number has.
    pub fn unsigned_int64_value(&self, digits: usize) -> Option<u64> {
        if self.negative {
            return None;
        }
        self.word_magnitude(digits)
    }

    /// Rounds to at most `digits` significant digits, half-up.
    pub fn round_to(&self, digits: u64) -> Cow<'_, Self> {
        match self.round_change(digits) {
            None => Cow::Borrowed(self),
            Some(rounded) => Cow::Owned(rounded),
        }
    }

    /// [`into_round`](Self::into_round) that also refuses a result whose carry took its
    /// exponent past the limit, the way arithmetic does (`Overflow`, SYNTAX
    /// 42.901). The builtins that round their target use this.
    pub fn into_round_checked(self, digits: u64) -> Result<Self, ArithError> {
        let rounded = self.into_round(digits);
        rounded.check_range()?;
        Ok(rounded)
    }

    /// [`round_to`](Self::round_to) for a value the caller already owns, where "unchanged"
    /// can hand the value straight back instead of copying it.
    pub fn into_round(self, digits: u64) -> Self {
        self.round_change(digits).unwrap_or(self)
    }

    /// This value rounded half up to `digits` significant digits, or `None` where
    /// that is `self` unchanged: bif.index.num.round. A `digits` of 0 rounds nothing.
    fn round_change(&self, digits: u64) -> Option<Self> {
        let length = self.digits.len();
        let keep = usize::try_from(digits)
            .ok()
            .filter(|keep| (1..length).contains(keep))?;
        let (rounded, dropped) = round_digits(&self.digits, keep);
        Some(Number {
            negative: self.negative,
            digits: rounded,
            exponent: self.exponent.saturating_add(signed_count(dropped)),
        })
    }

    /// Renders the number at this `DIGITS` setting: num.formats.
    pub fn format(&self, digits: u64) -> String {
        let n = self.round_to(digits);
        if n.is_zero() {
            return "0".to_string();
        }
        let adjusted = n.adjusted_exponent();
        let sign = if n.negative { "-" } else { "" };
        let d: String = n.digits.iter().map(|x| char::from(b'0' + x)).collect();

        let digits = i64::try_from(digits).unwrap_or(i64::MAX);
        let low_threshold = digits.saturating_mul(2).saturating_add(1);
        if i64::from(adjusted) >= digits || i64::from(n.exponent) <= -low_threshold {
            let mantissa = if d.len() == 1 {
                d
            } else {
                format!("{}.{}", &d[..1], &d[1..])
            };
            let e_sign = if adjusted < 0 { '-' } else { '+' };
            return format!("{sign}{mantissa}E{e_sign}{}", adjusted.abs());
        }

        if n.exponent >= 0 {
            return format!(
                "{sign}{d}{}",
                "0".repeat(usize::cast_from(n.exponent.unsigned_abs()))
            );
        }
        let point = signed_count(n.digits.len()) + n.exponent;
        if point > 0 {
            let point = usize::cast_from(point.unsigned_abs());
            format!("{sign}{}.{}", &d[..point], &d[point..])
        } else {
            format!(
                "{sign}0.{}{d}",
                "0".repeat(usize::cast_from(point.unsigned_abs()))
            )
        }
    }
}

impl Number {
    /// Renders every stored digit, with `digits` and `form` deciding only
    /// whether and how the exponent shows: the string value of a number not yet
    /// rounded.
    pub fn render_unrounded(&self, digits: u64, form: Form) -> String {
        let digits = i64::try_from(digits).unwrap_or(i64::MAX);
        let adjusted = self.adjusted_exponent();
        let exponential = self.exponent != 0
            && (i64::from(adjusted) >= digits
                || i64::from(self.exponent).abs() > digits.saturating_mul(2));
        format::render_at(self, exponential.then(|| format::group(form, adjusted)))
    }
}

impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format(DEFAULT_DIGITS))
    }
}

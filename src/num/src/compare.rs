//! Rexx comparison operators.

use std::cmp::Ordering;

use crate::{ArithError, MAX_EXPONENT, Number, signed_len};

/// The twelve Rexx comparison operators. `\=`, `<>` and `><` all mean
/// `NotEqual`.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum CompareOp {
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    StrictEqual,
    StrictNotEqual,
    StrictGreater,
    StrictLess,
    StrictGreaterEqual,
    StrictLessEqual,
}

impl CompareOp {
    fn is_strict(self) -> bool {
        use CompareOp::*;
        matches!(
            self,
            StrictEqual
                | StrictNotEqual
                | StrictGreater
                | StrictLess
                | StrictGreaterEqual
                | StrictLessEqual
        )
    }

    /// Turns an already-computed `Ordering` into the boolean this operator
    /// asks for. Shared by both families: numeric and strict comparisons
    /// differ in how the `Ordering` is produced, not in how it is read.
    pub(crate) fn holds(self, ord: Ordering) -> bool {
        use CompareOp::*;
        match self {
            Equal | StrictEqual => ord.is_eq(),
            NotEqual | StrictNotEqual => ord.is_ne(),
            Greater | StrictGreater => ord.is_gt(),
            Less | StrictLess => ord.is_lt(),
            GreaterEqual | StrictGreaterEqual => ord.is_ge(),
            LessEqual | StrictLessEqual => ord.is_le(),
        }
    }
}

/// Evaluates a Rexx comparison between two operand strings.
pub fn compare(
    a: &str,
    b: &str,
    digits: u64,
    fuzz: u64,
    op: CompareOp,
) -> Result<bool, ArithError> {
    compare_decoded(a.as_bytes(), None, b.as_bytes(), None, digits, fuzz, op)
}

/// [`compare`], over the bytes a Rexx string actually is.
pub fn compare_bytes(
    a: &[u8],
    b: &[u8],
    digits: u64,
    fuzz: u64,
    op: CompareOp,
) -> Result<bool, ArithError> {
    compare_decoded(a, None, b, None, digits, fuzz, op)
}

/// [`compare_bytes`], for a caller that already holds one or both operands' parsed
/// `Number`. `None` means that the operand is parsed here where a numeric operator
/// needs its value.
pub fn compare_decoded(
    a: &[u8],
    a_number: Option<&Number>,
    b: &[u8],
    b_number: Option<&Number>,
    digits: u64,
    fuzz: u64,
    op: CompareOp,
) -> Result<bool, ArithError> {
    if op.is_strict() {
        return Ok(compare_strings(a, b, op));
    }

    let mut parsed_a = None;
    let mut parsed_b = None;
    let a_number = a_number.or_else(|| {
        parsed_a = parse_bytes(a);
        parsed_a.as_ref()
    });
    let b_number = b_number.or_else(|| {
        parsed_b = parse_bytes(b);
        parsed_b.as_ref()
    });

    match (a_number, b_number) {
        (Some(na), Some(nb)) => Ok(op.holds(numeric_order(na, nb, digits, fuzz)?)),
        _ => Ok(compare_strings(a, b, op)),
    }
}

/// The comparison as text: the strict family, and what a non-strict operator
/// answers when an operand is not a number.
pub fn compare_strings(a: &[u8], b: &[u8], op: CompareOp) -> bool {
    if op.is_strict() {
        op.holds(a.cmp(b))
    } else {
        op.holds(string_order(a, b))
    }
}

/// [`compare_strings`] against the null string, on either side, for the
/// operators that need no ordering: equal by the string rule is all blanks,
/// equal strictly is empty. `None` for an ordering operator, which
/// [`compare_strings`] answers.
pub fn compare_with_null(a: &[u8], op: CompareOp) -> Option<bool> {
    let blank = || a.iter().all(|byte| is_blank(*byte));
    match op {
        CompareOp::Equal => Some(blank()),
        CompareOp::NotEqual => Some(!blank()),
        CompareOp::StrictEqual => Some(a.is_empty()),
        CompareOp::StrictNotEqual => Some(!a.is_empty()),
        _ => None,
    }
}

/// The non-strict comparison of two numbers.
pub fn compare_numbers(
    a: &Number,
    b: &Number,
    digits: u64,
    fuzz: u64,
    op: CompareOp,
) -> Result<bool, ArithError> {
    debug_assert!(
        !op.is_strict(),
        "a strict comparison compares spellings and has no numeric arm"
    );
    Ok(op.holds(numeric_order(a, b, digits, fuzz)?))
}

/// `Number::parse_bytes`, named locally for the call sites above.
fn parse_bytes(bytes: &[u8]) -> Option<Number> {
    Number::parse_bytes(bytes)
}

/// The order of two numbers at `digits` and `fuzz`: num.comparison.numeric,
/// num.comparison.fuzz.
///
/// An overflow where [`check_top`] says so.
fn numeric_order(a: &Number, b: &Number, digits: u64, fuzz: u64) -> Result<Ordering, ArithError> {
    let sign = a.signum();
    if sign != b.signum() {
        return Ok(sign.cmp(&b.signum()));
    }
    if sign == 0 {
        return Ok(Ordering::Equal);
    }
    // The place above each first digit. Only a number with the highest exponent
    // there is can take the difference out of the range.
    let above = |n: &Number| i64::from(n.exponent) + signed_len(n.digits.len());
    let (a_above, b_above) = (above(a), above(b));
    if a_above.max(b_above) > i64::from(MAX_EXPONENT) {
        check_top(a, b, digits, digits.saturating_sub(fuzz))?;
    }
    let gap = a_above - b_above;
    let magnitude = match digits.checked_sub(fuzz) {
        Some(precision) if gap < 0 => magnitude_order(b, a, -gap, precision).reverse(),
        Some(precision) => magnitude_order(a, b, gap, precision),
        None => Ordering::Greater,
    };
    Ok(if sign < 0 {
        magnitude.reverse()
    } else {
        magnitude
    })
}

/// The overflow that a comparison of two nonzero numbers of one sign raises at the
/// upper end of the range, `precision` being DIGITS minus FUZZ:
/// num.comparison.range.
///
/// Where the smaller number is out of the difference's reach, the larger one
/// stands for it, rounded to DIGITS. Otherwise it is what `-` answers at
/// `precision`. The lower end of the range raises nothing.
#[cold]
#[inline(never)]
fn check_top(a: &Number, b: &Number, digits: u64, precision: u64) -> Result<(), ArithError> {
    let (a_first, b_first) = (a.adjusted_exponent(), b.adjusted_exponent());
    let larger = if a_first < b_first { b } else { a };
    let result = if u64::from(a_first.abs_diff(b_first)) > precision {
        larger.clone().into_round_checked(digits)
    } else {
        a.sub(b, precision)
    };
    match result {
        Err(error @ ArithError::Overflow { .. }) => Err(error),
        _ => Ok(()),
    }
}

/// The order of the magnitudes of two nonzero numbers by the sign of their
/// difference at `precision` digits, the first digit of `a` standing `gap` places
/// above that of `b`. A difference that rounds away makes them equal.
fn magnitude_order(a: &Number, b: &Number, gap: i64, precision: u64) -> Ordering {
    let (higher, lower) = (&a.digits[..], &b.digits[..]);
    if gap > 1 || (gap == 1 && precision == 0) {
        // Ten times the lower one at least, or a lower one with no digit in reach.
        return Ordering::Greater;
    }
    // Counting places down from the higher first digit, the operands are cut after
    // place `precision` (the first is place 0) and the difference is rounded at the
    // place before that. So it vanishes exactly where it is less than five units of
    // the last place looked at. The scan keeps the difference of the digits seen so
    // far: once that is two or more, the digits that follow, which can take back at
    // most a unit of it, no longer change the answer.
    let places = usize::try_from(precision.saturating_add(1)).unwrap_or(usize::MAX);
    let gap = usize::from(gap == 1);
    // Where both start together, what they share in front has no difference.
    let shared = if gap == 0 {
        higher
            .iter()
            .zip(lower)
            .take_while(|(high, low)| high == low)
            .count()
    } else {
        0
    };
    let end = higher.len().max(lower.len() + gap);
    let digit = |digits: &[u8], place: usize| digits.get(place).copied().unwrap_or(0).cast_signed();
    let mut difference = 0i8;
    for place in shared..end.min(places) {
        let low = place
            .checked_sub(gap)
            .map_or(0, |place| digit(lower, place));
        difference = difference * 10 + digit(higher, place) - low;
        if place + 1 == places {
            // Units of the last place: fewer than five round away.
            return if difference.abs() < 5 {
                Ordering::Equal
            } else {
                difference.cmp(&0)
            };
        }
        if difference.abs() > 1 {
            break;
        }
    }
    difference.cmp(&0)
}

/// The bytes the text rule of the non-strict operators takes as blank.
fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// The order of two byte strings by the text rule of the non-strict operators:
/// expr.comparison.blanks.
///
/// Blanks in front of either do not count. Where one string ends first and the
/// other agrees so far, the blanks that follow in the longer one are passed over,
/// and its next byte is compared with a blank.
fn string_order(a: &[u8], b: &[u8]) -> Ordering {
    let start = |text: &[u8]| text.iter().take_while(|byte| is_blank(**byte)).count();
    let (a, b) = (&a[start(a)..], &b[start(b)..]);
    let common = a.len().min(b.len());
    let rest = |text: &[u8]| {
        text[common..]
            .iter()
            .find(|byte| !is_blank(**byte))
            .map_or(Ordering::Equal, |byte| byte.cmp(&b' '))
    };
    a[..common]
        .cmp(&b[..common])
        .then_with(|| rest(a))
        .then_with(|| rest(b).reverse())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the null string, on either side, the shortcut answers what
    /// the string rule answers, and declines exactly the ordering operators.
    #[test]
    fn a_comparison_with_the_null_string_answers_what_the_string_rule_answers() {
        use CompareOp::*;
        let ops = [
            Equal,
            NotEqual,
            Greater,
            Less,
            GreaterEqual,
            LessEqual,
            StrictEqual,
            StrictNotEqual,
            StrictGreater,
            StrictLess,
            StrictGreaterEqual,
            StrictLessEqual,
        ];
        let texts: &[&[u8]] = &[
            b"", b" ", b"\t", b"  \t ", b"a", b" a", b"a ", b"\ta\t", b"\n", b"\r", b"\x0b",
            b"\x0c", b"\0", b" \n ", b"0", b"\xa0", b"\x1f",
        ];
        let mut answered = 0;
        for text in texts {
            for op in ops {
                if let Some(holds) = compare_with_null(text, op) {
                    answered += 1;
                    assert_eq!(holds, compare_strings(text, b"", op), "{text:?} {op:?} ''");
                    assert_eq!(holds, compare_strings(b"", text, op), "'' {op:?} {text:?}");
                } else {
                    assert!(!matches!(
                        op,
                        Equal | NotEqual | StrictEqual | StrictNotEqual
                    ));
                }
            }
        }
        assert_eq!(answered, texts.len() * 4);
    }
}

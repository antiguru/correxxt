//! What the text of a value stands for, where reading a program has to know it: a
//! number, a setting of TRACE or an error code.

use correxxt_num::Number;

/// Whether `text` is a number (num.index.form).
pub(crate) fn is_number(text: &[u8]) -> bool {
    Number::parse_bytes(text).is_some()
}

/// The value of `text` when it is a number that is whole at `digits` digits
/// (num.limits.whole), and `None` when it isn't one or doesn't fit an `i64`.
pub(crate) fn whole_number(text: &[u8], digits: usize) -> Option<i64> {
    Number::parse_bytes(text)?.whole_value(digits)
}

/// Whether `text` is a setting that TRACE and `::OPTIONS TRACE` take
/// (bif.trace.letter, bif.trace.prefix).
pub(crate) fn is_trace_setting(text: &[u8]) -> bool {
    let letter = text.iter().find(|&&byte| byte != b'?');
    // Question marks alone keep the letter that is set, and the null string is `N`.
    letter.is_none_or(|letter| b"ACEFILNOR".contains(&letter.to_ascii_uppercase()))
}

/// The error that the number of a SYNTAX condition names, as 1000 times its major
/// number plus its subcode, and `None` when `text` names none.
///
/// The parts before and after the first point are two whole numbers (instr.raise.number),
/// and each may be written in any form that a number has: `40.+1` and `40. 1` are 40.1,
/// and `40..0` and `40.-0` are 40.0.
pub fn syntax_code(text: &[u8]) -> Option<u64> {
    let part = |text| u64::try_from(whole_number(text, CODE_DIGITS)?).ok();
    let mut parts = text.splitn(2, |&byte| byte == b'.');
    let major = parts.next().and_then(part)?;
    let sub = parts.next().map_or(Some(0), part)?;
    ((1..=99).contains(&major) && sub <= 999).then_some(major * 1000 + sub)
}

/// The digits at which the parts of an error code have to be whole.
const CODE_DIGITS: usize = 9;

/// Whether `text` is a code that `CATCH SYNTAX` takes as a literal (instr.catch.code):
/// a major number from 1 to 99 in up to three digits, which may be followed by a point
/// and a subcode from 1 to 999 in up to four digits.
pub(crate) fn is_catch_code(text: &[u8]) -> bool {
    /// The value of 1 to `most` digits.
    fn digits(text: &[u8], most: usize) -> Option<u32> {
        if text.is_empty() || text.len() > most || !text.iter().all(u8::is_ascii_digit) {
            return None;
        }
        str::from_utf8(text).ok()?.parse().ok()
    }
    let mut parts = text.splitn(2, |&byte| byte == b'.');
    let major = parts.next().and_then(|major| digits(major, 3));
    let sub = parts.next().map(|sub| digits(sub, 4));
    major.is_some_and(|major| (1..=99).contains(&major))
        && sub.is_none_or(|sub| sub.is_some_and(|sub| (1..=999).contains(&sub)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_subcode_is_whole_however_it_is_written() {
        // instr.raise.number
        for (text, code) in [
            ("40", 40_000),
            ("40..0", 40_000),
            ("40..00", 40_000),
            ("1..0", 1_000),
            ("40.+0", 40_000),
            ("40.-0", 40_000),
            ("40.-00", 40_000),
            ("40.-0.0", 40_000),
            ("40.- 0", 40_000),
            ("40.+1", 40_001),
            ("40. 1", 40_001),
        ] {
            assert_eq!(syntax_code(text.as_bytes()), Some(code), "{text}");
        }
        for text in [
            "40..1", "40..5", "40.-1", "40.", "40. ", "40.1.2", "-40.0", "0.0", "40.1000", "100.1",
        ] {
            assert_eq!(syntax_code(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn a_catch_code_has_up_to_three_digits_and_four_after_the_point() {
        for text in ["099", "040", "40.0001"] {
            assert!(is_catch_code(text.as_bytes()), "{text}");
        }
        for text in ["0040", "1000", "0040.1", "40.00001", "99.9999"] {
            assert!(!is_catch_code(text.as_bytes()), "{text}");
        }
    }
}

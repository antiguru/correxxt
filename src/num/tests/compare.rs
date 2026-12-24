//! The comparison operators, over text and over numbers. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::{ArithError, CompareOp, Number, compare, compare_bytes, compare_decoded};

fn cmp(a: &str, b: &str, digits: u64, fuzz: u64, op: CompareOp) -> bool {
    compare(a, b, digits, fuzz, op).unwrap()
}

/// Default DIGITS (9), FUZZ 0 -- the common case most tests below use.
fn c(a: &str, b: &str, op: CompareOp) -> bool {
    cmp(a, b, 9, 0, op)
}

fn cb(a: &[u8], b: &[u8], digits: u64, fuzz: u64, op: CompareOp) -> bool {
    compare_bytes(a, b, digits, fuzz, op).unwrap()
}

#[test]
fn numeric_equal_ignores_form_but_strict_equal_does_not() {
    use CompareOp::*;
    assert!(c("1", "1.0", Equal));
    assert!(!c("1", "1.0", StrictEqual));
    assert!(c("1e2", "100", Equal));
    assert!(!c("1e2", "100", StrictEqual));
}

#[test]
fn strict_comparison_does_not_strip_blanks() {
    use CompareOp::*;
    assert!(!c(" 1", "1", StrictEqual));
    assert!(c(" 1", "1", Equal));
}

#[test]
fn zero_and_negative_zero_are_numerically_equal() {
    use CompareOp::*;
    for zero in ["-0", "0.0", "-0.0", "00", "-00", "0e9", "-0e9"] {
        assert!(c("0", zero, Equal), "0 = {zero}");
    }
}

#[test]
fn strict_ordering_is_plain_byte_ordering() {
    use CompareOp::*;
    assert!(c("a", "b", StrictLess));
    assert!(c("b", "a", StrictGreater));
    assert!(c("ab", "a", StrictGreater));
    assert!(!c("a", "a", StrictLess));
    assert!(c("a", "a", StrictGreaterEqual));
    assert!(c("a", "a", StrictLessEqual));
}

#[test]
fn not_equal_holds_whenever_equal_does_not() {
    use CompareOp::*;
    assert!(c("1", "2", NotEqual));
    assert!(!c("1", "1", NotEqual));
}

#[test]
fn non_numeric_operands_fall_back_to_string_comparison_instead_of_erroring() {
    use CompareOp::*;
    assert!(!c("abc", "abd", Equal));
    assert!(c("abc", "abd", Less));
    assert!(!c("1", "abc", Equal));
    assert_eq!(compare("1", "abc", 9, 0, Equal), Ok(false));
    assert!(c("abc", "abc  ", Equal));
    assert!(!c("abc", "abc  ", StrictEqual));
    assert!(c("  abc", "abc", Equal));
    assert!(c("", "", Equal));
    assert!(c("", "x", Less));
}

#[test]
fn opposite_signs_at_the_end_of_the_range_compare() {
    use CompareOp::*;
    let big = "9.999999999e999999999";
    let neg_big = "-9.999999999e999999999";
    assert_eq!(compare(big, neg_big, 9, 0, Greater), Ok(true));
    assert_eq!(compare(neg_big, big, 9, 0, Less), Ok(true));
    assert_eq!(compare(big, neg_big, 9, 0, Equal), Ok(false));
}

#[test]
fn operands_longer_than_digits_can_compare_equal() {
    use CompareOp::*;
    assert!(cmp("123456789", "123456780", 5, 0, Equal));
    assert!(!cmp("123456789", "123456780", 9, 0, Equal));
    assert!(cmp("123456789", "123456780", 9, 0, Greater));
}

/// Table reproduced from a direct run of `build/bin/rexx` against a small
/// probe script (`numeric digits dd; numeric fuzz ff; say a op b` for each
/// pair/operator/setting below; see the task report for the full script).
/// NUMERIC FUZZ has no column in the `digits|a|op|b` case format, so it
/// cannot go through the usual oracle harness; this pins what the probe
/// showed instead.
#[test]
fn numeric_fuzz_relaxes_the_numeric_operators_but_never_the_strict_ones() {
    use CompareOp::*;

    assert!(!cmp("123456789", "123456780", 9, 0, Equal));
    assert!(cmp("123456789", "123456780", 9, 0, Greater));
    assert!(cmp("123456789", "123456789", 9, 0, Equal));
    assert!(cmp("-123456789", "-123456780", 9, 0, Less));
    assert!(!cmp("1000000000", "1000000009", 9, 0, Equal));
    assert!(!cmp("100", "100.001", 9, 0, Equal));
    assert!(!cmp("123456789", "123456780", 9, 0, StrictLess));
    assert!(cmp("123456789", "123456780", 9, 0, StrictGreater));

    assert!(!cmp("123456789", "123456780", 9, 1, Equal));
    assert!(cmp("1000000000", "1000000009", 9, 1, Equal));
    assert!(!cmp("100", "100.001", 9, 1, Equal));

    for (a, b) in [
        ("123456789", "123456780"),
        ("-123456789", "-123456780"),
        ("1000000000", "1000000009"),
    ] {
        assert!(cmp(a, b, 9, 2, Equal), "{a} = {b} at fuzz 2");
    }
    assert!(!cmp("100", "100.001", 9, 2, Equal));

    assert!(cmp("100", "100.001", 9, 8, Equal));

    for (a, b) in [
        ("123456789", "123456780"),
        ("-123456789", "-123456780"),
        ("1000000000", "1000000009"),
        ("100", "100.001"),
    ] {
        assert!(cmp(a, b, 5, 0, Equal), "{a} = {b} at digits 5 fuzz 0");
        assert!(cmp(a, b, 5, 4, Equal), "{a} = {b} at digits 5 fuzz 4");
    }

    assert!(!cmp("123456789", "123456780", 9, 8, StrictEqual));
    assert!(!cmp("100", "100.001", 5, 4, StrictEqual));
}

#[test]
fn compare_never_errors_for_ordinary_operands() {
    let r: Result<bool, ArithError> = compare("1", "2", 9, 0, CompareOp::Less);
    assert_eq!(r, Ok(true));
}

#[test]
fn blanks_around_and_inside_the_text_of_a_comparison() {
    use CompareOp::*;
    let eq = |a: &[u8], b: &[u8]| cb(a, b, 9, 0, Equal);
    assert!(eq(b" a", b"a"), "leading blank stripped, not right-padded");
    assert!(eq(b"\ta", b"a"), "leading tab stripped the same way");
    assert!(eq(b"a", b"a\t"), "a lone trailing tab is blank padding");
    assert!(
        eq(b"a", b"a "),
        "a lone trailing space is blank padding too"
    );
    assert!(
        !eq(b"a b", b"a  b"),
        "interior blanks are content, never collapsed"
    );
    assert!(eq(b"", b" "), "empty against all-blank");
    assert!(
        eq(b"01", b"1"),
        "numeric: leading zero does not change the value"
    );
    assert!(eq(b" 1 ", b"1"), "numeric: surrounding blanks on a number");
    assert!(
        !eq(b"a", b"1"),
        "non-numeric left side falls back to string compare"
    );
}

#[test]
fn a_non_utf8_operand_compares_correctly_where_str_could_not_express_it() {
    use CompareOp::*;
    let c3 = [0xC3u8];
    let c4 = [0xC4u8];
    assert!(cb(&c3, &c3, 9, 0, Equal), "identical non-UTF-8 bytes");
    assert!(!cb(&c3, &c4, 9, 0, Equal), "different non-UTF-8 bytes");
    assert!(cb(&c3, &c3, 9, 0, StrictEqual));

    let blank_then_c3 = [b' ', 0xC3];
    assert!(cb(&blank_then_c3, &c3, 9, 0, Equal));
    assert!(!cb(&blank_then_c3, &c3, 9, 0, StrictEqual));

    assert_eq!(compare_bytes(&c3, b"1", 9, 0, Equal), Ok(false));
}

#[test]
fn compare_and_compare_bytes_and_compare_decoded_agree_on_every_case_above() {
    use CompareOp::*;
    let cases: &[(&str, &str, CompareOp)] = &[
        (" a", "a", Equal),
        ("a b", "a  b", Equal),
        ("01", "1", Equal),
        (" 1 ", "1", Equal),
        ("a", "1", Equal),
        ("123456789", "123456780", Greater),
        ("100", "100.001", StrictEqual),
    ];
    for &(a, b, op) in cases {
        let via_str = compare(a, b, 9, 0, op).unwrap();
        let via_bytes = compare_bytes(a.as_bytes(), b.as_bytes(), 9, 0, op).unwrap();
        let via_decoded =
            compare_decoded(a.as_bytes(), None, b.as_bytes(), None, 9, 0, op).unwrap();
        assert_eq!(
            via_str, via_bytes,
            "{a:?} {op:?} {b:?}: compare vs compare_bytes"
        );
        assert_eq!(
            via_str, via_decoded,
            "{a:?} {op:?} {b:?}: compare vs compare_decoded"
        );
    }
}

/// `compare_decoded` genuinely uses a caller-supplied `Number` rather than
/// silently re-deriving one from the bytes -- proven, not merely claimed, by
/// supplying a `Number` that disagrees with what parsing the bytes would
/// give and checking the *supplied* value is what decided the answer.
/// `b"999"` alone would compare unequal to `"1"`; passed in as a pre-parsed
/// `1`, it compares equal instead, which could only happen if the parameter
/// was actually consulted.
#[test]
fn compare_decoded_uses_the_supplied_number_not_a_fresh_parse_of_the_bytes() {
    use CompareOp::*;
    assert!(!cb(b"999", b"1", 9, 0, Equal));

    let one = Number::parse("1").expect("\"1\" parses");
    let overridden = compare_decoded(b"999", Some(&one), b"1", None, 9, 0, Equal).unwrap();
    assert!(
        overridden,
        "the supplied Number (1) must be used in place of parsing b\"999\" (which is 999)"
    );

    let five = Number::parse("5").expect("\"5\" parses");
    let overridden_right = compare_decoded(b"1", None, b"999", Some(&five), 9, 0, Less).unwrap();
    assert!(
        overridden_right,
        "1 < 5 (the supplied override), even though b\"999\" alone would make 1 < 999 true too \
         -- this only pins the override if the *value* 5 was used, which the next assertion checks"
    );
    let not_less_than_five = compare_decoded(b"6", None, b"999", Some(&five), 9, 0, Less).unwrap();
    assert!(
        !not_less_than_five,
        "6 is not less than the supplied override 5, even though 6 < 999 (the raw bytes) is true"
    );
}

/// Passing a pre-parsed `Number` must not change the *strict* family's
/// answer: the strict operators compare an operand's own text, never a
/// value derived from it, so a supplied `Number` (which the numeric family
/// alone consumes) must be ignored by the strict path -- `"007"` and `"7"`
/// parse to the same `Number` but must not strict-compare equal.
#[test]
fn a_supplied_number_does_not_affect_strict_comparison() {
    use CompareOp::*;
    let seven = Number::parse("007").expect("\"007\" parses");
    assert!(compare_decoded(b"007", Some(&seven), b"7", None, 9, 0, Equal).unwrap());
    assert!(!compare_decoded(b"007", Some(&seven), b"7", None, 9, 0, StrictEqual).unwrap());
    assert_eq!(
        compare_decoded(b"007", Some(&seven), b"7", None, 9, 0, StrictEqual),
        compare_bytes(b"007", b"7", 9, 0, StrictEqual),
        "the override must not change the strict answer from what the plain bytes give"
    );
}

/// NUMERIC DIGITS with no value can leave a FUZZ above DIGITS in force. Two
/// numbers of one sign then compare unequal, whatever their values: the first
/// is the greater when they are positive and the lesser when they are negative.
#[test]
fn a_fuzz_above_digits() {
    use CompareOp::*;
    for (a, b) in [("1", "1.0"), ("100000", "1E5"), ("1", "1.0000000001")] {
        assert!(cmp(a, b, 9, 20, Greater), "{a} > {b}");
        assert!(!cmp(a, b, 9, 20, Equal), "{a} = {b}");
        assert!(cmp(a, b, 9, 9, Equal), "{a} = {b} at fuzz 9");
    }
    assert!(cmp("-1", "-1.0", 9, 20, Less));
    for fuzz in [0u64, 9, 20] {
        assert!(cmp("0", "0.0", 9, fuzz, Equal));
        assert!(cmp("-1", "1", 9, fuzz, Less));
        assert!(cmp("1", "-1", 9, fuzz, Greater));
    }
}

/// Two numbers of one sign compare as the sign of their difference, for
/// spellings that differ in trailing zeros, exponents and lengths.
#[test]
fn a_comparison_answers_the_sign_of_the_difference() {
    use CompareOp::*;
    let spellings = [
        "1",
        "1.0",
        "1.00",
        "01",
        "1.5",
        "1.50",
        "1.500",
        "15",
        "150",
        "1.5e1",
        "0.15",
        "0.150",
        "2",
        "2.0",
        "9",
        "9.9",
        "10",
        "100",
        "1e2",
        "1.0e2",
        "99",
        "123456789",
        "1234567890",
        "999999999",
        "0.000015",
        "1.0000001",
        "1.0000002",
        "1e-9",
        "1e9",
    ];
    for digits in [1u64, 2, 3, 9, 20] {
        for fuzz in [0u64, 1, 2] {
            // A FUZZ of DIGITS or more is no setting that NUMERIC FUZZ makes.
            if fuzz >= digits {
                continue;
            }
            for a in spellings {
                for b in spellings {
                    for sign in ["", "-"] {
                        let (a, b) = (format!("{sign}{a}"), format!("{sign}{b}"));
                        let x = Number::parse(&a).expect("a spelling");
                        let y = Number::parse(&b).expect("a spelling");
                        let difference = x.sub(&y, digits - fuzz).expect("in range");
                        let op = match difference.signum() {
                            0 => Equal,
                            1 => Greater,
                            _ => Less,
                        };
                        assert!(cmp(&a, &b, digits, fuzz, op), "{a} {b} at {digits}, {fuzz}");
                    }
                }
            }
        }
    }
}

/// At the upper end of the range the larger number, rounded to DIGITS, or the
/// difference at DIGITS minus FUZZ can overflow, whichever side it stands on.
#[test]
fn a_comparison_overflows_only_at_the_upper_end_of_the_range() {
    use CompareOp::*;
    let overflows = |a: &str, b: &str, digits, fuzz| {
        let result = [Equal, Less, GreaterEqual].map(|op| compare(a, b, digits, fuzz, op));
        for one in &result {
            assert_eq!(one.is_err(), result[0].is_err(), "{a} and {b}");
        }
        match &result[0] {
            Ok(_) => false,
            Err(ArithError::Overflow { .. }) => true,
            Err(error) => panic!("{a} and {b}: {error:?}"),
        }
    };
    for (a, b, digits, fuzz, expected) in [
        ("9.9E999999999", "1", 1, 0, true),
        ("9.4E999999999", "1", 1, 0, false),
        ("9.9E999999999", "9.4E999999999", 1, 0, false),
        ("9.9E999999999", "9.9E999999999", 1, 0, false),
        ("9.99E999999999", "1", 2, 0, true),
        // Out of the difference's reach, FUZZ plays no part in the rounding.
        ("9.99E999999999", "1", 3, 1, false),
        ("9.999E999999999", "1", 3, 1, true),
        ("9.9E999999999", "1E999999998", 2, 1, true),
        ("9.9E999999999", "9E999999998", 2, 1, false),
        ("9.9E999999999", "1E999999997", 2, 1, false),
        // The other end of the range raises nothing.
        ("1E-999999999", "2E-999999999", 9, 0, false),
        ("1.5E-999999998", "1.4E-999999998", 9, 8, false),
    ] {
        let (minus_a, minus_b) = (format!("-{a}"), format!("-{b}"));
        assert_eq!(overflows(a, b, digits, fuzz), expected, "{a} and {b}");
        assert_eq!(overflows(b, a, digits, fuzz), expected, "{b} and {a}");
        assert_eq!(overflows(&minus_b, &minus_a, digits, fuzz), expected);
        assert!(!overflows(a, &minus_b, digits, fuzz));
        assert!(!overflows(a, "0", digits, fuzz));
        assert_eq!(compare(a, b, digits, fuzz, StrictEqual), Ok(a == b));
    }
}

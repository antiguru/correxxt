//! `Number::parse` and `Number::format`. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::Number;

const CANONICAL: &[(&str, &str)] = &[
    ("1", "1"),
    ("1.0", "1.0"),
    ("01", "1"),
    ("1.", "1"),
    (".5", "0.5"),
    ("+5", "5"),
    ("-0", "0"),
    ("0.0", "0"),
    ("0.00", "0"),
    ("1e5", "100000"),
    ("1E+5", "100000"),
    ("1e-5", "0.00001"),
    (" 7 ", "7"),
    ("1.50", "1.50"),
    ("000.500", "0.500"),
    ("1e0", "1"),
    ("-1.50", "-1.50"),
    ("00.00", "0"),
    ("+0.0", "0"),
    ("12.3400", "12.3400"),
];

#[test]
fn parsing_then_displaying_reproduces_the_oracles_canonical_form() {
    for (input, expected) in CANONICAL {
        let n = Number::parse(input).unwrap_or_else(|| panic!("{input:?} should parse"));
        assert_eq!(&n.format(9), expected, "input {input:?}");
    }
}

#[test]
fn trailing_zeros_after_a_decimal_point_are_significant() {
    assert_eq!(Number::parse("1.50").unwrap().format(9), "1.50");
    assert_eq!(Number::parse("1.5").unwrap().format(9), "1.5");
}

#[test]
fn every_spelling_of_zero_collapses_to_a_single_form() {
    for z in ["0", "-0", "+0", "0.0", "00.00", "0e10", "-0.000"] {
        assert_eq!(Number::parse(z).unwrap().format(9), "0", "input {z:?}");
    }
}

#[test]
fn exponential_form_is_used_past_the_measured_thresholds() {
    assert_eq!(Number::parse("1e8").unwrap().format(9), "100000000");
    assert_eq!(Number::parse("1e9").unwrap().format(9), "1E+9");
    assert_eq!(
        Number::parse("1e-18").unwrap().format(9),
        "0.000000000000000001"
    );
    assert_eq!(Number::parse("1e-19").unwrap().format(9), "1E-19");
    assert_eq!(Number::parse("1e2").unwrap().format(3), "100");
    assert_eq!(Number::parse("1e3").unwrap().format(3), "1E+3");
    assert_eq!(Number::parse("1e-6").unwrap().format(3), "0.000001");
    assert_eq!(Number::parse("1e-7").unwrap().format(3), "1E-7");
}

#[test]
fn a_multi_digit_mantissa_keeps_its_point_in_exponential_form() {
    assert_eq!(
        Number::parse("1234567890").unwrap().format(9),
        "1.23456789E+9"
    );
    assert_eq!(
        Number::parse("-1234567890").unwrap().format(9),
        "-1.23456789E+9"
    );
}

#[test]
fn things_that_are_not_numbers_are_rejected() {
    for bad in [
        "abc", "", "   ", "1e", "1.2.3", "--1", "1 2", "+", "-", "e5", "1e+", "0x1f",
    ] {
        assert!(Number::parse(bad).is_none(), "{bad:?} should not parse");
    }
}

#[test]
fn blanks_are_legal_between_a_sign_and_its_digits() {
    for (input, expected) in [
        ("+ 3", "3"),
        ("- 3", "-3"),
        ("  +   3  ", "3"),
        ("+ .5", "0.5"),
        ("- .5", "-0.5"),
        ("+ 3.", "3"),
        ("+\t3", "3"),
        ("\t+ 3\t", "3"),
    ] {
        let n = Number::parse(input).unwrap_or_else(|| panic!("{input:?} should parse"));
        assert_eq!(&n.format(9), expected, "input {input:?}");
    }
}

#[test]
fn blanks_anywhere_else_are_still_rejected() {
    for bad in [
        "+ 3 e2", "3 4", "3 e2", "3e 2", "3e+ 2", "+ - 3", "++ 3", "+ ", "- .",
    ] {
        assert!(Number::parse(bad).is_none(), "{bad:?} should not parse");
    }
}

#[test]
fn only_space_and_tab_are_blanks_not_unicode_whitespace() {
    for bad in ["\n3", "3\n", "\x0b3", "\x0c3", "\r3", "+\n3"] {
        assert!(Number::parse(bad).is_none(), "{bad:?} should not parse");
    }
    assert_eq!(Number::parse(" \t 3 \t ").unwrap().format(9), "3");
}

#[test]
fn format_does_not_overflow_at_extreme_digits() {
    assert_eq!(
        Number::parse("1e-30").unwrap().format(2147483647),
        "0.000000000000000000000000000001"
    );
    assert_eq!(
        Number::parse("1e-30").unwrap().format(u64::from(u32::MAX)),
        "0.000000000000000000000000000001"
    );
    assert_eq!(
        Number::parse("123456789")
            .unwrap()
            .format(u64::from(u32::MAX)),
        "123456789"
    );
    assert_eq!(
        Number::parse("1e-30").unwrap().format(u64::MAX),
        "0.000000000000000000000000000001"
    );
    assert_eq!(
        Number::parse("123456789").unwrap().format(u64::MAX),
        "123456789"
    );
}

#[test]
fn the_negative_threshold_is_on_the_raw_exponent_not_the_adjusted_one() {
    assert_eq!(
        Number::parse("1e-18").unwrap().format(9),
        "0.000000000000000001"
    );
    assert_eq!(Number::parse("10e-19").unwrap().format(9), "1.0E-18");
    assert_eq!(Number::parse("1.0e-18").unwrap().format(9), "1.0E-18");
    assert_eq!(Number::parse("123e-19").unwrap().format(9), "1.23E-17");
    assert_eq!(Number::parse("1000e-19").unwrap().format(9), "1.000E-16");
}

/// `from_i64` builds what parsing the same integer's decimal spelling
/// builds.
#[test]
fn from_i64_builds_what_parsing_the_same_spelling_builds() {
    let mut grid = vec![0i64, 1, -1, 9, 10, -10, 12345, -12345, i64::MAX, i64::MIN];
    let mut decade: i64 = 1;
    loop {
        grid.push(decade);
        grid.push(decade - 1);
        grid.push(-decade);
        if decade > i64::MAX / 10 {
            break;
        }
        decade *= 10;
    }
    for value in grid {
        assert_eq!(
            Number::from_i64(value),
            Number::parse(&value.to_string()).expect("an i64 spelling parses"),
            "{value}"
        );
    }
}

/// `parse_bytes` refuses a byte string that is not UTF-8, which is what lets
/// the `from_utf8` guard in front of it go.
#[test]
fn a_byte_string_that_is_not_utf8_is_not_a_number() {
    for (bytes, ascii) in [
        (b"\x801".as_slice(), "1"),
        (b"1\x80".as_slice(), "1"),
        (b"1\xff2".as_slice(), "12"),
        (b"\xc3".as_slice(), ""),
        (b"1.\xc3".as_slice(), "1."),
        (b"1e\x802".as_slice(), "1e2"),
        (b" \xff 3 ".as_slice(), "  3 "),
    ] {
        assert_eq!(
            Number::parse_bytes(bytes),
            None,
            "{bytes:?} is not UTF-8 and must not parse"
        );
        if !ascii.is_empty() {
            assert!(
                Number::parse_bytes(ascii.as_bytes()).is_some(),
                "{ascii:?} is the same bytes without the offending one and must parse"
            );
        }
    }
}

/// `parse_bytes` is what `parse` is, over the same input.
#[test]
fn the_byte_entry_point_agrees_with_the_str_one() {
    for (input, _) in CANONICAL {
        assert_eq!(
            Number::parse(input),
            Number::parse_bytes(input.as_bytes()),
            "{input}"
        );
    }
}

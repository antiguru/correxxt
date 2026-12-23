//! `Number::pow`. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::{ArithError, Number};

fn n(s: &str) -> Number {
    Number::parse(s).unwrap()
}
fn pow(a: &str, b: &str, d: u64) -> Result<String, u16> {
    n(a).pow(&n(b), d)
        .map(|r| r.format(d))
        .map_err(ArithError::code)
}

#[test]
fn ordinary_powers() {
    assert_eq!(pow("2", "10", 9).unwrap(), "1024");
    assert_eq!(pow("2", "0", 9).unwrap(), "1");
    assert_eq!(pow("2", "-3", 9).unwrap(), "0.125");
    assert_eq!(pow("-2", "3", 9).unwrap(), "-8");
    assert_eq!(pow("-2", "2", 9).unwrap(), "4");
    assert_eq!(pow("10", "20", 9).unwrap(), "1E+20");
}

#[test]
fn zero_to_a_power_has_its_own_rules() {
    assert_eq!(pow("0", "0", 9).unwrap(), "1");
    assert_eq!(pow("0", "5", 9).unwrap(), "0");
    assert_eq!(pow("0", "-1", 9), Err(42));
}

#[test]
fn the_exponent_is_rounded_to_digits_before_being_required_to_be_whole() {
    assert_eq!(pow("2", "2.5", 9), Err(26));
    assert_eq!(pow("2", "2.5", 1).unwrap(), "8");
    assert_eq!(pow("3", "2.5", 1).unwrap(), "3E+1");
}

#[test]
fn an_exponent_too_wide_for_digits_is_error_26_not_an_overflow() {
    assert_eq!(pow("2", "1e10", 9), Err(26));
    assert_eq!(pow("2", "1e10", 15), Err(42));
    assert_eq!(pow("2", "999999999", 9).unwrap(), "2.306488E+301029995");
    assert_eq!(pow("2", "1000000000", 9), Err(26));
}

#[test]
fn a_power_of_a_base_longer_than_digits() {
    assert_eq!(pow("123456789", "2", 1).unwrap(), "1E+16");
}

#[test]
fn a_negative_power_near_the_end_of_the_range() {
    assert_eq!(
        pow("730361.1e999999992", "-1", 2).unwrap(),
        "1.4E-999999998"
    );
}

#[test]
fn an_exponent_fits_within_digits_beyond_i32_max() {
    assert_eq!(pow("0", "5", 3_000_000_000).unwrap(), "0");
    assert_eq!(pow("0", "7", u64::from(u32::MAX)).unwrap(), "0");
    assert_eq!(pow("0", "7", u64::MAX).unwrap(), "0");
}

#[test]
fn a_negative_power_at_digits_7() {
    assert_eq!(pow("129720.468", "-23", 7).unwrap(), "2.516546E-118");
}

#[test]
fn a_negative_and_a_fractional_exponent() {
    assert_eq!(pow("2", "-1", 9).unwrap(), "0.5");
    let err = n("2").pow(&n("2.5"), 9).unwrap_err();
    assert_eq!(err.sub_code(), (26, 8));
}

#[test]
fn an_integral_exponent_ignores_trailing_fraction_zeros_before_conversion() {
    for (exponent, expected) in [
        ("1.00000000000000000000", "2"),
        ("-1.00000000000000000000", "0.5"),
        ("3.00000000000000000000", "8"),
    ] {
        assert_eq!(pow("2", exponent, 30).unwrap(), expected);
    }
    assert_eq!(pow("2", "1.00000000000000000001", 30), Err(26));
    assert_eq!(pow("2", "1.00000000000000000001", 9).unwrap(), "2");
}

#[test]
fn a_power_exponent_obeys_the_platform_whole_number_limit() {
    for exponent in ["999999999999999999", "-999999999999999999"] {
        assert_eq!(pow("1", exponent, 30).unwrap(), "1");
    }
    for exponent in ["1000000000000000000", "-1000000000000000000", "1e18"] {
        assert_eq!(pow("1", exponent, 30), Err(26));
    }
}

#[test]
fn a_scaled_integer_exponent_keeps_its_width_limit_and_sign() {
    for exponent in ["1e17", "99999999999999999e1"] {
        assert_eq!(pow("0", exponent, 30).unwrap(), "0");
    }
    for exponent in ["-1e17", "-99999999999999999e1"] {
        assert_eq!(pow("0", exponent, 30), Err(42));
    }
    for exponent in ["1e18", "-1e18", "9223372036854775807"] {
        assert_eq!(pow("0", exponent, 30), Err(26));
    }
    assert_eq!(pow("0", "999999999999999999", 17), Err(26));
}

#[test]
fn an_intermediate_product_below_the_exponent_range_does_not_fail_the_power() {
    assert_eq!(
        pow("1.1e-333333333", "-3", 9).unwrap(),
        "7.51314801E+999999998"
    );
    assert_eq!(
        pow("1.01e-333333333", "-3", 9).unwrap(),
        "9.70590148E+999999998"
    );
    assert_eq!(
        pow("1.1e-499999999", "-2", 9).unwrap(),
        "8.26446281E+999999997"
    );
}

#[test]
fn an_exponent_that_rounds_to_minus_one_keeps_its_sign() {
    assert_eq!(pow("2", "-0.9999999999", 9).unwrap(), "0.5");
    assert_eq!(pow("2", "0.9999999999", 9).unwrap(), "2");
}

/// A negative power is a reciprocal, and needs the storage that a division does.
#[test]
fn a_negative_power_at_a_digits_too_large_for_the_machine_is_error_5() {
    assert_eq!(pow("3", "-1", 999_999_999_999_999_999), Err(5));
    assert_eq!(pow("3", "2", 999_999_999_999_999_999).unwrap(), "9");
}

/// A negative power too small for the range is an underflow where the power without
/// the sign can be written out in DIGITS, the digits of the exponent and one more,
/// zeros counted, and an overflow where it is longer.
#[test]
fn a_negative_power_below_the_range_names_its_error_by_the_length_of_the_divisor() {
    for (base, exponent, digits, underflows) in [
        ("6E83333333", "-12", 9, true),
        ("7.41E333333333", "-3", 9, true),
        ("1.5E111111111", "-9", 18, true),
        ("4E333333333", "-3", 1, true),
        ("-9E333333333", "-3", 3, true),
        ("9E7874015", "-127", 9, false),
        ("11", "-999999999", 9, false),
        // 8 cubed is 512; each zero of the base adds three digits to it.
        ("8E333333333", "-3", 1, true),
        ("80E333333332", "-3", 3, false),
        ("80E333333332", "-3", 4, true),
        // The cube has thirty digits, and DIGITS 28 has room for just as many.
        ("9999999999E333333324", "-3", 28, true),
        ("9999999999E333333324", "-3", 27, false),
    ] {
        let result = Number::parse(base)
            .unwrap()
            .pow(&Number::parse(exponent).unwrap(), digits);
        match result {
            Err(ArithError::Underflow { .. }) => assert!(underflows, "{base} ** {exponent}"),
            Err(ArithError::Overflow { .. }) => assert!(!underflows, "{base} ** {exponent}"),
            other => panic!("{base} ** {exponent}: {other:?}"),
        }
    }
}

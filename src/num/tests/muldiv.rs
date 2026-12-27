//! `Number::mul` and `Number::div`. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::{ArithError, DivOp, Number};

fn n(s: &str) -> Number {
    Number::parse(s).unwrap()
}
fn mul(a: &str, b: &str, d: u64) -> String {
    n(a).mul(&n(b), d).unwrap().format(d)
}
fn div(a: &str, b: &str, d: u64, op: DivOp) -> Result<String, u16> {
    n(a).div(&n(b), d, op)
        .map(|r| r.format(d))
        .map_err(ArithError::code)
}

#[test]
fn a_product_of_an_operand_longer_than_digits() {
    assert_eq!(mul("2", "1.5", 1), "3");
    assert_eq!(mul("1", "1", 1), "1");
    assert_eq!(mul("7", "8", 9), "56");
    assert_eq!(mul("0.5", "0.5", 9), "0.25");
    assert_eq!(mul("-3", "4", 9), "-12");
    assert_eq!(mul("123456789", "0", 9), "0");
}

#[test]
fn division_stops_when_it_comes_out_even() {
    assert_eq!(div("1", "1", 9, DivOp::Divide).unwrap(), "1");
    assert_eq!(div("1", "2", 9, DivOp::Divide).unwrap(), "0.5");
    assert_eq!(div("1", "0.1", 9, DivOp::Divide).unwrap(), "10");
}

#[test]
fn division_strips_trailing_zeros_where_the_other_operators_keep_them() {
    assert_eq!(div("1", "7.7", 3, DivOp::Divide).unwrap(), "0.13");
    assert_eq!(div("1", "999999999", 3, DivOp::Divide).unwrap(), "1E-9");
    assert_eq!(
        div("100", "6.66666665", 3, DivOp::Remainder).unwrap(),
        "0.010"
    );
}

#[test]
fn recurring_quotients_fill_the_digits_setting() {
    assert_eq!(div("1", "3", 9, DivOp::Divide).unwrap(), "0.333333333");
    assert_eq!(div("2", "3", 9, DivOp::Divide).unwrap(), "0.666666667");
    assert_eq!(div("1", "3", 3, DivOp::Divide).unwrap(), "0.333");
}

#[test]
fn integer_divide_and_remainder_take_the_sign_of_the_dividend() {
    assert_eq!(div("7", "3", 9, DivOp::IntegerDivide).unwrap(), "2");
    assert_eq!(div("7", "3", 9, DivOp::Remainder).unwrap(), "1");
    assert_eq!(div("-7", "3", 9, DivOp::IntegerDivide).unwrap(), "-2");
    assert_eq!(div("-7", "3", 9, DivOp::Remainder).unwrap(), "-1");
    assert_eq!(div("7", "-3", 9, DivOp::Remainder).unwrap(), "1");
}

/// Where the divisor is larger than the dividend, the remainder is the whole
/// dividend rounded to `digits`, not the dividend as the cut left it, one digit
/// longer: a product of it shows the difference (num.arithmetic.integer.whole).
#[test]
fn a_remainder_that_is_the_whole_dividend_is_rounded() {
    let rem = |a: &str, b: &str| n(a).div(&n(b), 9, DivOp::Remainder).unwrap();
    let thrice = |r: Number| r.mul(&n("3"), 9).unwrap().format(9);
    assert_eq!(thrice(rem("1234567896", "99999999999")), "3.70370370E+9");
    assert_eq!(thrice(rem("0.1234567896", "1")), "0.370370370");
    assert_eq!(thrice(rem("-1234567896", "99999999999")), "-3.70370370E+9");
    assert_eq!(
        rem("9999999999", "99999999999")
            .mul(&n("1"), 9)
            .unwrap()
            .format(9),
        "1.00000000E+10"
    );
}

#[test]
fn dividing_by_zero_is_error_42_for_all_three_operators() {
    for op in [DivOp::Divide, DivOp::IntegerDivide, DivOp::Remainder] {
        assert_eq!(div("7", "0", 9, op), Err(42));
    }
}

#[test]
fn a_quotient_too_wide_to_be_whole_is_error_26() {
    assert_eq!(div("1", "1e-9", 9, DivOp::IntegerDivide), Err(26));
    assert_eq!(div("1", "1e-9", 9, DivOp::Remainder), Err(26));
    assert_eq!(div("1", "1e-9", 9, DivOp::Divide).unwrap(), "1E+9");
}

#[test]
fn a_division_at_a_digits_too_large_for_the_machine_is_error_5() {
    let max_legal = 999_999_999_999_999_999;
    assert_eq!(div("4.0", "2", max_legal, DivOp::Divide), Err(5));
    assert_eq!(div("1", "7", max_legal, DivOp::Divide), Err(5));
    assert_eq!(
        div("123456.0", "2", max_legal, DivOp::IntegerDivide),
        Err(5)
    );
    assert_eq!(div("123456", "2", u64::MAX, DivOp::IntegerDivide), Err(5));
    assert_eq!(
        div("0.001", "7", max_legal, DivOp::Remainder).unwrap(),
        "0.001"
    );
    assert_eq!(
        div("0.001", "7", max_legal, DivOp::IntegerDivide).unwrap(),
        "0"
    );
}

#[test]
fn a_division_at_digits_24() {
    assert_eq!(div("1", "8", 24, DivOp::Divide).unwrap(), "0.125");
    assert_eq!(
        div("1", "3", 24, DivOp::Divide).unwrap(),
        "0.333333333333333333333333"
    );
}

#[test]
fn a_result_outside_the_representable_range_is_error_42() {
    assert_eq!(
        n("1e999999999")
            .mul(&n("1e999999999"), 9)
            .map_err(ArithError::code),
        Err(42)
    );
    assert_eq!(
        n("9e999999999")
            .mul(&n("9e999999999"), 9)
            .map_err(ArithError::code),
        Err(42)
    );
}

#[test]
fn a_literal_outside_the_representable_range_is_not_a_number_at_all() {
    assert!(Number::parse("1e1000000000").is_none());
    assert!(Number::parse("1e-1000000000").is_none());
    assert!(Number::parse("123456789e999999999").is_none());
    assert!(Number::parse("123456789e999999991").is_some());
    assert!(Number::parse(".96329e-999999995").is_none());
    assert!(Number::parse("96329e-999999999").is_some());
    assert!(Number::parse(".235468758140e1000000000").is_none());
    assert_eq!(Number::parse("0e1000000996").unwrap().format(9), "0");
    assert_eq!(Number::parse("-0e-1000000246").unwrap().format(9), "0");
}

#[test]
fn a_product_of_a_thousand_nines() {
    let nines = |count: usize| "9".repeat(count);
    assert_eq!(
        mul(&nines(999), &nines(999), 1000),
        format!("9.{}80E+1997", "9".repeat(997))
    );
    assert_eq!(
        mul(&nines(1001), &nines(1001), 1000),
        format!("1.{}E+2002", "0".repeat(999))
    );
}

/// A division that comes out even only after hundreds of digits ends there, and one
/// that needs more digits than DIGITS has is rounded.
#[test]
fn a_long_division_that_comes_out_even() {
    let two = n("2");
    let mut power = n("1");
    for _ in 0..600 {
        power = power.mul(&two, 1000).unwrap();
    }
    let half = n("1").div(&power, 1000, DivOp::Divide).unwrap();
    assert_eq!(
        half.mul(&power, 1000)
            .unwrap()
            .format(1000)
            .trim_end_matches('0'),
        "1."
    );
    assert_eq!(half.digit_count(), 420);
    let rounded = n("1").div(&power, 400, DivOp::Divide).unwrap();
    assert_eq!(rounded, *half.round_to(400));
}

/// A quotient that comes out even is in the range where its last digit that is not
/// zero is, however many zeros end an operand.
#[test]
fn an_even_quotient_is_checked_at_its_last_digit_that_is_not_zero() {
    let quotient = |a, b, digits| div(a, b, digits, DivOp::Divide);
    assert_eq!(
        quotient("1000E-999999999", "1E3", 9),
        Ok("1E-999999999".into())
    );
    assert_eq!(
        quotient("300.00E-864391816", "-1E135608184", 3),
        Ok("-3E-999999998".into())
    );
    assert_eq!(quotient("20E-999999999", "40", 9), Err(42));
    assert_eq!(quotient("1E-999999991", "3", 9), Err(42));
}

/// DIGITS can admit an integer quotient that the exponent range does not. Only a 64-bit host can
/// give storage for three billion digits: on a 32-bit one the division is refused first, below.
#[cfg(target_pointer_width = "64")]
#[test]
fn an_integer_quotient_above_the_range_is_an_overflow() {
    // The quotient itself is not written out: it would have a billion digits.
    let quotient = |a, b| {
        n(a).div(&n(b), 3_000_000_000, DivOp::IntegerDivide)
            .map(|quotient| (quotient.signum(), quotient.digit_count()))
    };
    for (a, b) in [
        ("1E999999999", "0.1"),
        ("-1E999999999", "1E-999999999"),
        ("1E999999999", "0.03"),
        ("12345678901234567890123E999999977", "0.1"),
    ] {
        assert!(
            matches!(quotient(a, b), Err(ArithError::Overflow { .. })),
            "{a} % {b}"
        );
    }
    assert_eq!(quotient("-8E999999999", "2"), Ok((-1, 1)));
    assert_eq!(quotient("1E999999998", "0.1"), Ok((1, 1)));
}

/// A 32-bit host has no storage for a quotient of three billion digits, more than `isize::MAX`
/// bytes, so the same divisions are refused for the system's resources before their range is
/// checked.
#[cfg(target_pointer_width = "32")]
#[test]
fn three_billion_digits_are_more_than_a_32_bit_host_can_hold() {
    for (a, b) in [("1E999999999", "0.1"), ("-8E999999999", "2")] {
        assert_eq!(
            n(a).div(&n(b), 3_000_000_000, DivOp::IntegerDivide),
            Err(ArithError::SystemResources),
            "{a} % {b}"
        );
    }
}

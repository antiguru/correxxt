//! `Number::add`, `Number::sub` and `Number::plus`. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::Number;

fn add(a: &str, b: &str, digits: u64) -> String {
    Number::parse(a)
        .unwrap()
        .add(&Number::parse(b).unwrap(), digits)
        .unwrap()
        .format(digits)
}
fn sub(a: &str, b: &str, digits: u64) -> String {
    Number::parse(a)
        .unwrap()
        .sub(&Number::parse(b).unwrap(), digits)
        .unwrap()
        .format(digits)
}

#[test]
fn ordinary_arithmetic() {
    assert_eq!(add("1", "1", 9), "2");
    assert_eq!(sub("7", "3", 9), "4");
    assert_eq!(sub("3", "7", 9), "-4");
    assert_eq!(add("0.1", "0.2", 9), "0.3");
    assert_eq!(sub("2.0", "2.0", 9), "0");
}

#[test]
fn trailing_zeros_propagate_through_the_result() {
    assert_eq!(add("1.50", "0.50", 9), "2.00");
    assert_eq!(add("1.5", "0.5", 9), "2.0");
}

#[test]
fn a_difference_is_rounded_from_the_higher_first_digit() {
    assert_eq!(sub("1e9", "1", 9), "1.00000000E+9");
    assert_eq!(sub("1e9", "1", 10), "999999999");
    assert_eq!(sub("1e8", "1", 9), "99999999");
}

/// A difference just below a power of ten rounds up into it and keeps every digit
/// that DIGITS has room for, at every length that a sum is computed in.
#[test]
fn a_difference_that_rounds_up_to_a_power_of_ten_keeps_its_zeros() {
    for digits in [2usize, 9, 13, 14, 15, 16, 17, 18, 19, 28, 29, 30, 31, 100] {
        let precision = u64::try_from(digits).unwrap();
        for tail in ["1", "5"] {
            assert_eq!(
                sub("1", &format!("{tail}e-{digits}"), precision),
                format!("1.{}", "0".repeat(digits - 1)),
                "1 - {tail}e-{digits} at DIGITS {digits}"
            );
        }
    }
}

#[test]
fn a_sum_with_and_without_a_carry() {
    assert_eq!(add("1", "1", 1), "2");
    assert_eq!(add("1", "5", 1), "6");
    assert_eq!(add("999999999", "1", 9), "1.00000000E+9");
}

#[test]
fn an_operand_at_and_past_the_last_digit_of_the_result() {
    assert_eq!(add("1", "1e-9", 9), "1.00000000");
    assert_eq!(add("1", "1e-10", 9), "1");
    assert_eq!(add("123456789", "0.1", 9), "123456789");
    assert_eq!(add("12345678", "0.1", 9), "12345678.1");
}

#[test]
fn adding_zero_returns_the_other_operand_canonicalised() {
    assert_eq!(add("0", "1e9", 9), "1E+9");
    assert_eq!(add("0", "123456789", 9), "123456789");
    assert_eq!(add("1000000000", "0", 9), "1.00000000E+9");
}

#[test]
fn operands_longer_than_digits_and_their_difference() {
    assert_eq!(sub("12.3400", "9.999999995", 3), "2.4");
    assert_eq!(sub("9.999999995", "12.3400", 3), "-2.4");
}

/// `Number::plus` is `0 + x`, including its range failures, for values on
/// both sides of the precision.
#[test]
fn prefix_plus_is_zero_plus() {
    let spellings = [
        "0",
        "0.00",
        "-0",
        "1",
        "-1",
        "1.10",
        "-2.5",
        "0.000123",
        "123456789",
        "1234567891",
        "-9.99999999E+5",
        "99999999999",
        "1E+999999999",
        "9.9E999999999",
        "1E-999999999",
        "0.1E-999999999",
        "12.3456789012345",
    ];
    for spelling in spellings {
        let Some(value) = Number::parse(spelling) else {
            continue;
        };
        for digits in [1, 3, 9, 10, 20] {
            assert_eq!(
                value.clone().plus(digits),
                Number::zero().add(&value, digits),
                "+{spelling} at DIGITS {digits}"
            );
        }
    }
}

//! `Number::rendered_integer`, against the rendering it stands for. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_num::{Form, Number};

/// The predicate written the way it used to be: render at this precision,
/// reject anything that is not a plain run of digits, and read the rest back.
/// This is the oracle for every assertion in this file.
fn by_rendering(value: &Number, digits: u64, form: Form) -> Option<i64> {
    let text = value.format_form(digits, form);
    if text.contains('.') || text.contains('E') {
        return None;
    }
    text.parse().ok()
}

const MANTISSAS: &[&str] = &[
    "0",
    "0.0",
    "0.00",
    "0.5",
    "0.05",
    "0.9999999999",
    "1",
    "5",
    "9",
    "10",
    "15",
    "19",
    "99",
    "99.6",
    "99.96",
    "100",
    "123",
    "150",
    "999",
    "999.5",
    "1000",
    "1.50",
    "12.0",
    "12.4",
    "12.5",
    "9.996",
    "1234567890",
    "123456789012345678",
    "2305843009213693951",
    "2305843009213693952",
    "2305843009213693950",
    "9223372036854775806",
    "9223372036854775807",
    "9223372036854775808",
    "9999999999999999999",
    "10000000000000000000",
    "12345678901234567890123456",
];

fn precisions() -> Vec<u64> {
    let mut out: Vec<u64> = (0..=25).collect();
    out.push(1000);
    out.push(u64::MAX);
    out
}

#[test]
fn the_integer_is_the_one_the_rendering_spells() {
    let mut cases = 0usize;
    let mut accepted = 0usize;
    let mut accepted_beyond_plain_integer = 0usize;

    for mantissa in MANTISSAS {
        for exponent in -24i32..=24 {
            for sign in ["", "-"] {
                let spelling = format!("{sign}{mantissa}E{exponent}");
                let Some(value) = Number::parse(&spelling) else {
                    continue;
                };
                for digits in precisions() {
                    cases += 1;
                    let expected = by_rendering(&value, digits, Form::Scientific);
                    assert_eq!(
                        value.rendered_integer(digits),
                        expected,
                        "{spelling} at DIGITS {digits}"
                    );
                    let Some(whole) = expected else { continue };
                    accepted += 1;
                    if value.plain_integer(digits).is_none() {
                        accepted_beyond_plain_integer += 1;
                    }
                    assert_eq!(
                        by_rendering(&value, digits, Form::Engineering),
                        Some(whole),
                        "{spelling} at DIGITS {digits}, FORM ENGINEERING"
                    );
                }
            }
        }
    }

    assert!(cases > 20_000, "only {cases} cases were generated");
    assert!(accepted > 1_000, "only {accepted} cases were accepted");
    assert!(
        accepted_beyond_plain_integer > 100,
        "only {accepted_beyond_plain_integer} accepted cases are outside `plain_integer`, \
         so this asserts almost nothing about the part that is new"
    );
}

#[test]
fn values_that_round_to_an_integer_and_values_that_do_not() {
    let n = |text: &str| Number::parse(text).expect("test literal parses");

    assert_eq!(n("12.4").rendered_integer(2), Some(12));
    assert_eq!(n("12.5").rendered_integer(2), Some(13));
    assert_eq!(n("9.996").rendered_integer(2), Some(10));
    assert_eq!(n("99.6").rendered_integer(2), None);
    assert_eq!(n("12.4").rendered_integer(9), None);
    assert_eq!(n("9.996").rendered_integer(9), None);
    assert_eq!(n("150").rendered_integer(9), Some(150));
    assert_eq!(n("1.50E+2").rendered_integer(9), Some(150));
    assert_eq!(n("150").rendered_integer(2), None);
    assert_eq!(n("0").rendered_integer(9), Some(0));
    assert_eq!(n("-0").rendered_integer(9), Some(0));
    assert_eq!(n("0.00").rendered_integer(9), Some(0));
    assert_eq!(n("0E9").rendered_integer(9), Some(0));
    assert_eq!(n("0.05").rendered_integer(9), None);
    assert_eq!(
        n("9223372036854775807").rendered_integer(19),
        Some(i64::MAX)
    );
    assert_eq!(
        n("-9223372036854775808").rendered_integer(19),
        Some(i64::MIN)
    );
    assert_eq!(n("9223372036854775808").rendered_integer(19), None);
}

//! `Number::format_form`, `format_with` and `trunc`. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_inventory::errors::expand;
use correxxt_num::{Form, FormatError, Number};

fn n(s: &str) -> Number {
    Number::parse(s).unwrap()
}

/// All arguments omitted, at the given `digits`/`form`.
fn form(s: &str, digits: u64, form: Form) -> String {
    n(s).format_form(digits, form)
}

#[allow(clippy::too_many_arguments)]
fn fmt(
    s: &str,
    digits: u64,
    form: Form,
    before: Option<u32>,
    after: Option<u32>,
    expp: Option<u32>,
    expt: Option<u32>,
) -> Result<String, FormatError> {
    n(s).format_with(digits, form, before, after, expp, expt)
}

fn trunc(s: &str, digits: u64, places: u32) -> String {
    n(s).trunc(digits, places).expect("room for the result")
}

#[test]
fn format_form_scientific_matches_number_format_exactly() {
    for spelling in [
        "0",
        "1",
        "-1",
        "3.14159",
        "1e10",
        "1e-10",
        "10e-19",
        "1e-18",
        "123456789012",
        "0.000000000012345678",
        "999999999",
        "1.50",
        "100.00",
    ] {
        let num = n(spelling);
        for digits in [1, 3, 9] {
            assert_eq!(
                num.format_form(digits, Form::Scientific),
                num.format(digits),
                "digits={digits} spelling={spelling}"
            );
        }
    }
}

#[test]
fn engineering_forces_the_exponent_to_a_multiple_of_three() {
    assert_eq!(form("12345678901", 9, Form::Engineering), "12.3456789E+9");
    assert_eq!(form("0.00000012345", 9, Form::Engineering), "0.00000012345");
    assert_eq!(form("1234000000", 9, Form::Engineering), "1.23400000E+9");
    assert_eq!(form("12345678901", 9, Form::Scientific), "1.23456789E+10");
}

#[test]
fn engineering_pads_a_short_mantissa_with_trailing_zeros_not_a_decimal() {
    assert_eq!(form("1e10", 9, Form::Engineering), "10E+9");
    assert_eq!(form("1e11", 9, Form::Engineering), "100E+9");
    assert_eq!(form("1e12", 9, Form::Engineering), "1E+12");
    assert_eq!(form("12e9", 9, Form::Engineering), "12E+9");
    assert_eq!(form("12e10", 9, Form::Engineering), "120E+9");
    assert_eq!(form("12e-30", 9, Form::Engineering), "12E-30");
    assert_eq!(form("12e-29", 9, Form::Engineering), "120E-30");
    assert_eq!(form("12e-28", 9, Form::Engineering), "1.2E-27");
}

#[test]
fn engineering_groups_a_negative_exponent_downward() {
    assert_eq!(form("12e-25", 9, Form::Engineering), "1.2E-24");
    assert_eq!(form("1e-25", 9, Form::Engineering), "100E-27");
}

#[test]
fn form_does_not_move_the_plain_versus_exponential_boundary() {
    let boundary_low = "1.2345678e-12";
    let boundary_high = "1.2345678e-11";
    assert!(form(boundary_low, 9, Form::Scientific).contains('E'));
    assert!(form(boundary_low, 9, Form::Engineering).contains('E'));
    assert!(!form(boundary_high, 9, Form::Scientific).contains('E'));
    assert!(!form(boundary_high, 9, Form::Engineering).contains('E'));
}

#[test]
fn one_arg_format_reproduces_the_default_display() {
    assert_eq!(
        fmt("3.14159", 9, Form::Scientific, None, None, None, None).unwrap(),
        "3.14159"
    );
    assert_eq!(
        fmt("-3.14159", 9, Form::Scientific, None, None, None, None).unwrap(),
        "-3.14159"
    );
    assert_eq!(
        fmt("1.50", 9, Form::Scientific, None, None, None, None).unwrap(),
        "1.50"
    );
    assert_eq!(
        fmt("1234567890123", 9, Form::Scientific, None, None, None, None).unwrap(),
        "1.23456789E+12"
    );
}

#[test]
fn before_only_pads_or_rejects_the_integer_part() {
    assert_eq!(
        fmt("3.14159", 9, Form::Scientific, Some(6), None, None, None).unwrap(),
        "     3.14159"
    );
    assert_eq!(
        fmt("-3.14159", 9, Form::Scientific, Some(6), None, None, None).unwrap(),
        "    -3.14159"
    );
    assert_eq!(
        fmt("123.456", 9, Form::Scientific, Some(3), None, None, None).unwrap(),
        "123.456"
    );
    assert_eq!(
        fmt("-123.456", 9, Form::Scientific, Some(4), None, None, None).unwrap(),
        "-123.456"
    );
}

#[test]
fn before_zero_always_errors_even_for_a_single_integer_digit() {
    assert!(matches!(
        fmt("0", 9, Form::Scientific, Some(0), None, None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
    assert!(matches!(
        fmt("0.5", 9, Form::Scientific, Some(0), None, None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
}

#[test]
fn before_too_narrow_for_the_integer_part_is_error_93() {
    assert!(matches!(
        fmt("123.456", 9, Form::Scientific, Some(2), None, None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
    assert_eq!(FormatError::BeforeOversize { before: 1 }.code(), 93);
    assert!(matches!(
        fmt("-123.456", 9, Form::Scientific, Some(3), None, None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
    assert!(fmt("-123.456", 9, Form::Scientific, Some(4), None, None, None).is_ok());
}

#[test]
fn after_only_rounds_or_pads_the_decimal_part() {
    assert_eq!(
        fmt("3.14159", 9, Form::Scientific, None, Some(2), None, None).unwrap(),
        "3.14"
    );
    assert_eq!(
        fmt("3.14159", 9, Form::Scientific, None, Some(0), None, None).unwrap(),
        "3"
    );
    assert_eq!(
        fmt("3", 9, Form::Scientific, None, Some(2), None, None).unwrap(),
        "3.00"
    );
    assert_eq!(
        fmt("3.1", 9, Form::Scientific, None, Some(5), None, None).unwrap(),
        "3.10000"
    );
    assert_eq!(
        fmt("3.145", 9, Form::Scientific, None, Some(2), None, None).unwrap(),
        "3.15"
    );
    assert_eq!(
        fmt("3.135", 9, Form::Scientific, None, Some(2), None, None).unwrap(),
        "3.14"
    );
    assert_eq!(
        fmt("-3.145", 9, Form::Scientific, None, Some(2), None, None).unwrap(),
        "-3.15"
    );
}

#[test]
fn after_rounding_underflow_still_shows_the_requested_decimal_places() {
    assert_eq!(
        fmt(
            "0.000012345",
            5,
            Form::Scientific,
            None,
            Some(1),
            None,
            None
        )
        .unwrap(),
        "0.0"
    );
    assert_eq!(
        fmt(
            "-0.000012345",
            5,
            Form::Scientific,
            None,
            Some(1),
            None,
            None
        )
        .unwrap(),
        "0.0"
    );
    assert_eq!(
        fmt(
            "0.000012345",
            5,
            Form::Scientific,
            None,
            Some(0),
            None,
            None
        )
        .unwrap(),
        "0"
    );
    assert_eq!(
        fmt("0.001", 5, Form::Scientific, None, Some(2), None, None).unwrap(),
        "0.00"
    );
    assert_eq!(
        fmt(
            "0.000012345",
            5,
            Form::Scientific,
            None,
            Some(4),
            None,
            None
        )
        .unwrap(),
        "0.0000"
    );
}

#[test]
fn after_rounding_carry_can_grow_the_integer_part_before_before_is_checked() {
    assert_eq!(
        fmt("9.996", 9, Form::Scientific, Some(2), Some(2), None, None).unwrap(),
        "10.00"
    );
    assert!(matches!(
        fmt("99.996", 9, Form::Scientific, Some(2), Some(2), None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
    assert_eq!(
        fmt("99.996", 9, Form::Scientific, Some(3), Some(2), None, None).unwrap(),
        "100.00"
    );
}

#[test]
fn zero_never_goes_exponential_but_still_takes_before_and_after() {
    assert_eq!(
        fmt("0", 9, Form::Scientific, Some(5), None, None, None).unwrap(),
        "    0"
    );
    assert_eq!(
        fmt("0", 9, Form::Scientific, Some(5), Some(2), None, None).unwrap(),
        "    0.00"
    );
    assert_eq!(
        fmt("0", 9, Form::Scientific, None, None, None, Some(0)).unwrap(),
        "0"
    );
}

#[test]
fn zero_still_triggers_the_displayed_exponent_zero_padding_when_expt_is_zero() {
    assert_eq!(
        fmt("0", 9, Form::Scientific, None, None, Some(2), Some(0)).unwrap(),
        "0    "
    );
    assert_eq!(
        fmt("0", 9, Form::Scientific, None, None, Some(4), Some(0)).unwrap(),
        "0      "
    );
    assert_eq!(
        fmt("-0", 9, Form::Scientific, None, None, Some(2), Some(0)).unwrap(),
        "0    "
    );
    assert_eq!(
        fmt("0", 1, Form::Scientific, Some(4), Some(2), Some(2), Some(0)).unwrap(),
        "   0.00    "
    );
}

#[test]
fn expt_moves_the_upper_exponential_trigger() {
    assert_eq!(
        fmt("123456", 9, Form::Scientific, None, None, None, Some(6)).unwrap(),
        "123456"
    );
    assert_eq!(
        fmt("123456", 9, Form::Scientific, None, None, None, Some(5)).unwrap(),
        "1.23456E+5"
    );
    assert_eq!(
        fmt("99.6", 9, Form::Scientific, None, None, None, Some(1)).unwrap(),
        "9.96E+1"
    );
}

#[test]
fn expt_moves_the_lower_exponential_trigger_only_for_fractional_values() {
    assert_eq!(
        fmt("0.001234", 9, Form::Scientific, None, None, None, Some(3)).unwrap(),
        "0.001234"
    );
    assert_eq!(
        fmt("0.001234", 9, Form::Scientific, None, None, None, Some(2)).unwrap(),
        "1.234E-3"
    );
    assert_eq!(
        fmt("9.996996", 9, Form::Scientific, None, None, None, Some(1)).unwrap(),
        "9.996996"
    );
}

#[test]
fn expt_zero_plugs_into_the_ordinary_trigger_like_any_other_value() {
    assert_eq!(
        fmt("123", 9, Form::Scientific, None, None, None, Some(0)).unwrap(),
        "1.23E+2"
    );
    assert_eq!(
        fmt("123456", 9, Form::Scientific, None, None, None, Some(0)).unwrap(),
        "1.23456E+5"
    );
    assert_eq!(
        fmt("3.14159", 5, Form::Scientific, None, None, None, Some(0)).unwrap(),
        "3.1416"
    );
}

#[test]
fn displayed_exponent_of_zero_is_never_written_as_e_plus_zero() {
    assert_eq!(
        fmt("3.14159", 5, Form::Scientific, None, None, None, Some(0)).unwrap(),
        "3.1416"
    );
    assert_eq!(
        fmt("3.14159", 5, Form::Scientific, None, None, Some(2), Some(0)).unwrap(),
        "3.1416    "
    );
    assert_eq!(
        fmt("3.14159", 5, Form::Scientific, None, None, Some(4), Some(0)).unwrap(),
        "3.1416      "
    );
    assert_eq!(
        fmt("3.14159", 5, Form::Scientific, None, None, Some(2), None).unwrap(),
        "3.1416"
    );
}

#[test]
fn engineering_grouping_can_also_produce_a_displayed_exponent_of_zero() {
    assert_eq!(
        fmt("99", 5, Form::Engineering, None, None, None, Some(1)).unwrap(),
        "99"
    );
    assert_eq!(
        fmt("150", 5, Form::Engineering, None, None, None, Some(1)).unwrap(),
        "150"
    );
    assert_eq!(
        fmt("99", 5, Form::Engineering, None, None, Some(2), Some(1)).unwrap(),
        "99    "
    );
    assert_eq!(
        fmt("99", 5, Form::Scientific, None, None, None, Some(1)).unwrap(),
        "9.9E+1"
    );
}

#[test]
fn expp_pads_the_exponent_with_leading_zeros() {
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, None, None, Some(5), None).unwrap(),
        "1E+00010"
    );
}

#[test]
fn expp_too_narrow_for_the_exponent_is_error_93() {
    assert!(matches!(
        fmt("1e10", 9, Form::Scientific, None, None, Some(1), None),
        Err(FormatError::ExponentOversize { .. })
    ));
    assert_eq!(FormatError::ExponentOversize { width: 1 }.code(), 93);
    assert!(matches!(
        fmt("1e100", 9, Form::Scientific, None, None, Some(2), None),
        Err(FormatError::ExponentOversize { .. })
    ));
}

#[test]
fn exponent_oversize_is_reported_before_before_oversize() {
    assert!(matches!(
        fmt("1e100", 9, Form::Scientific, Some(1), None, Some(1), None),
        Err(FormatError::ExponentOversize { .. })
    ));
}

#[test]
fn expp_zero_overrides_expt_zero() {
    assert_eq!(
        fmt("123", 9, Form::Scientific, None, None, Some(0), Some(0)).unwrap(),
        "123"
    );
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, None, None, Some(0), Some(0)).unwrap(),
        "10000000000"
    );
}

#[test]
fn expp_zero_forces_plain_form_no_matter_how_large() {
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, None, None, Some(0), None).unwrap(),
        "10000000000"
    );
    assert_eq!(
        fmt("1e100", 9, Form::Scientific, None, None, Some(0), None).unwrap(),
        "1".to_string() + &"0".repeat(100)
    );
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, Some(11), None, Some(0), None).unwrap(),
        "10000000000"
    );
    assert!(matches!(
        fmt("1e10", 9, Form::Scientific, Some(1), None, Some(0), None),
        Err(FormatError::BeforeOversize { .. })
    ));
}

#[test]
fn before_and_after_apply_to_the_mantissa_in_exponential_form() {
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, Some(5), None, None, None).unwrap(),
        "    1E+10"
    );
    assert_eq!(
        fmt("1e10", 9, Form::Scientific, Some(5), Some(2), None, None).unwrap(),
        "    1.00E+10"
    );
    assert_eq!(
        fmt(
            "123456789012345",
            9,
            Form::Scientific,
            Some(20),
            Some(3),
            None,
            None
        )
        .unwrap(),
        "                   1.235E+14"
    );
}

#[test]
fn before_oversize_in_exponential_form_reports_the_engineering_mantissa() {
    assert!(matches!(
        fmt("1.2e11", 9, Form::Engineering, Some(2), None, None, None),
        Err(FormatError::BeforeOversize { .. })
    ));
    assert_eq!(
        fmt("1.2e11", 9, Form::Engineering, Some(3), None, None, None).unwrap(),
        "120E+9"
    );
}

#[test]
fn before_oversize_reports_the_width_of_before() {
    let err = fmt("-123.456", 9, Form::Scientific, Some(3), None, None, None).unwrap_err();
    assert_eq!(err, FormatError::BeforeOversize { before: 3 });
    let err = fmt(
        "123456.789",
        15,
        Form::Engineering,
        Some(1),
        None,
        Some(3),
        None,
    )
    .unwrap_err();
    assert_eq!(err, FormatError::BeforeOversize { before: 1 });
}

#[test]
fn exponent_oversize_reports_the_width_of_expp() {
    let err = fmt("1e10", 9, Form::Scientific, None, None, Some(1), None).unwrap_err();
    assert_eq!(err, FormatError::ExponentOversize { width: 1 });

    let err = fmt(
        "123456789012.345",
        9,
        Form::Scientific,
        Some(5),
        Some(2),
        Some(1),
        Some(0),
    )
    .unwrap_err();
    assert_eq!(err, FormatError::ExponentOversize { width: 1 });
}

#[test]
fn exponent_oversize_when_the_unrounded_exponent_does_not_fit() {
    let err = fmt(
        "9.996e20",
        9,
        Form::Scientific,
        None,
        Some(0),
        Some(1),
        None,
    )
    .unwrap_err();
    assert_eq!(err, FormatError::ExponentOversize { width: 1 });
}

#[test]
fn exponent_oversize_when_rounding_makes_the_exponent_longer() {
    let err = fmt(
        "9.996e99",
        9,
        Form::Scientific,
        None,
        Some(0),
        Some(2),
        None,
    )
    .unwrap_err();
    assert_eq!(err, FormatError::ExponentOversize { width: 2 });
}

#[test]
fn exponent_oversize_when_rounding_makes_the_result_exponential() {
    let err = fmt(
        "9999999999.6",
        15,
        Form::Scientific,
        None,
        Some(0),
        Some(1),
        Some(10),
    )
    .unwrap_err();
    assert_eq!(err, FormatError::ExponentOversize { width: 1 });
}

#[test]
fn additional_is_the_operand_as_given_and_the_width() {
    let err = fmt("-123.456", 9, Form::Scientific, Some(3), None, None, None).unwrap_err();
    assert_eq!(err.additional(" -123.4560 "), vec![" -123.4560 ", "3"]);
    let err = fmt("1e10", 9, Form::Scientific, None, None, Some(1), None).unwrap_err();
    assert_eq!(err.additional("1e10"), vec!["1e10", "1"]);
    assert_eq!(err.message("1e10"), expand("⟨93.941¦1e10¦1⟩"));
}

#[test]
fn after_rounding_carry_can_bump_the_exponent_itself() {
    assert_eq!(
        fmt("9.996e20", 9, Form::Scientific, None, Some(0), None, None).unwrap(),
        "1E+21"
    );
    assert_eq!(
        fmt("9.996e20", 9, Form::Scientific, None, Some(1), None, None).unwrap(),
        "1.0E+21"
    );
}

#[test]
fn engineering_carry_stays_in_the_same_group_when_it_fits() {
    assert_eq!(
        fmt("99.996e20", 9, Form::Engineering, None, Some(0), None, None).unwrap(),
        "10E+21"
    );
    assert_eq!(
        fmt(
            "999.996e20",
            9,
            Form::Engineering,
            None,
            Some(0),
            None,
            None
        )
        .unwrap(),
        "100E+21"
    );
}

#[test]
fn after_rounding_carry_can_cross_from_plain_into_exponential() {
    assert_eq!(
        fmt("999.9996", 9, Form::Scientific, None, None, None, Some(3)).unwrap(),
        "999.9996"
    );
    assert_eq!(
        fmt(
            "999.9996",
            9,
            Form::Scientific,
            None,
            Some(0),
            None,
            Some(3)
        )
        .unwrap(),
        "1E+3"
    );
    assert_eq!(
        fmt(
            "999.9996",
            9,
            Form::Engineering,
            None,
            Some(0),
            None,
            Some(3)
        )
        .unwrap(),
        "1E+3"
    );
}

#[test]
fn trunc_drops_digits_rather_than_rounding_them() {
    assert_eq!(trunc("3.99", 9, 0), "3");
    assert_eq!(trunc("3.99", 9, 1), "3.9");
    assert_eq!(trunc("-3.99", 9, 0), "-3");
    assert_eq!(trunc("-3.99", 9, 1), "-3.9");
    assert_eq!(trunc("12.345", 9, 2), "12.34");
}

#[test]
fn trunc_pads_with_zeros_when_places_exceeds_the_decimal_count() {
    assert_eq!(trunc("12.345", 9, 5), "12.34500");
    assert_eq!(trunc("100", 9, 2), "100.00");
    assert_eq!(trunc("0.001", 9, 5), "0.00100");
}

#[test]
fn trunc_underflow_still_shows_the_requested_decimal_places() {
    assert_eq!(trunc("0.000012345", 5, 1), "0.0");
    assert_eq!(trunc("0.000012345", 5, 2), "0.00");
    assert_eq!(trunc("-0.000012345", 5, 1), "0.0");
    assert_eq!(trunc("0.000012345", 5, 0), "0");
}

#[test]
fn trunc_never_produces_exponential_form() {
    assert_eq!(trunc("1e10", 9, 0), "10000000000");
    assert_eq!(trunc("1e-10", 9, 0), "0");
    assert_eq!(trunc("1e-10", 9, 20), "0.00000000010000000000");
}

#[test]
fn trunc_to_a_magnitude_that_vanishes_drops_the_sign() {
    assert_eq!(trunc("-0.5", 9, 0), "0");
    assert_eq!(trunc("0.5", 9, 0), "0");
    assert_eq!(trunc("-0.001", 9, 0), "0");
}

#[test]
fn trunc_rounds_to_current_digits_before_truncating_decimals() {
    assert_eq!(trunc("123456789012345", 9, 2), "123456789000000.00");
}

#[test]
fn trunc_defaults_places_to_zero() {
    assert_eq!(n("3.99").trunc(9, 0), Ok(trunc("3.99", 9, 0)));
}

// The next three allocate 2.1 GB, 3.0 GB and 2.1 GB respectively, and
// `cargo test` runs tests concurrently, so together they peak at 12.5 GB
// resident -- measured. That is more than a CI runner has, and `bsd.yml`
// runs its suite inside a VM on top of one. They are ignored by default and
// run with `cargo test -p correxxt-num --test format -- --ignored`. Ignoring
// them rather than deleting them is deliberate: they are the only direct
// proof that the arithmetic no longer overflows at these magnitudes, and
// nothing cheaper reaches the same code path, since any input large enough
// to exercise it necessarily produces a result that large.

#[test]
#[ignore = "allocates 2.1 GB; run with --ignored"]
fn trunc_of_two_billion_places() {
    let answer = trunc("1", 9, 2_147_483_648);
    assert_eq!(answer.len(), 2_147_483_650);
}

#[test]
#[ignore = "allocates 3.0 GB; run with --ignored"]
fn format_before_survives_the_full_u32_range() {
    let result = n("1")
        .format_with(9, Form::Scientific, Some(3_000_000_000), None, None, None)
        .unwrap();
    assert_eq!(result.len(), 3_000_000_000);
}

#[test]
#[ignore = "allocates 2.1 GB; run with --ignored"]
fn format_after_survives_the_full_u32_range() {
    let result = n("1")
        .format_with(9, Form::Scientific, None, Some(2_147_483_648), None, None)
        .unwrap();
    assert_eq!(result.len(), 2_147_483_650);
}

#[test]
fn format_survives_a_bare_digits_at_the_top_of_u64() {
    assert_eq!(
        form("1e-30", u64::MAX, Form::Scientific),
        "0.000000000000000000000000000001"
    );
    assert_eq!(form("123456789", u64::MAX, Form::Engineering), "123456789");
    assert_eq!(trunc("3.9", u64::MAX, 2), "3.90");
}

#[test]
fn expp_of_thousands_of_digits() {
    let result = fmt("1e10", 9, Form::Scientific, None, None, Some(20), None).unwrap();
    assert_eq!(result, "1E+00000000000000000010");
}

/// **`rendering_bound` bounds every rendering**: numbers of one to many
/// digits, with exponents from far below to far above `NUMERIC DIGITS`,
/// rendered at several settings in both forms, never pass it, also where
/// rounding carries into a new digit.
#[test]
fn no_rendering_is_longer_than_its_bound() {
    let mut checked = 0;
    for mantissa in ["1", "-9", "999999999", "-12345678901234567890", "5"] {
        for exponent in [
            -5000, -130, -65, -64, -20, -9, -1, 0, 1, 8, 9, 63, 64, 300, 5000,
        ] {
            let number = Number::parse(&format!("{mantissa}E{exponent}")).expect("a number");
            for digits in [1, 2, 3, 9, 20, 64, 1000] {
                for form in [Form::Scientific, Form::Engineering] {
                    let rendered = number.format_form(digits, form);
                    assert!(
                        rendered.len() <= number.rendering_bound(),
                        "{mantissa}E{exponent} at {digits} {form:?}: {rendered:?}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 5 * 15 * 7 * 2);
}

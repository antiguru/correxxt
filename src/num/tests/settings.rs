//! `Settings`: which values the setters take, and what a refusal reports. The expected values are
//! what a Rexx program shows for the same operation.

use correxxt_inventory::errors::expand;
use correxxt_num::{Form, Settings, SettingsError};

#[test]
fn the_defaults_are_the_ones_the_interpreter_starts_with() {
    let s = Settings::default();
    assert_eq!(s.digits(), 9);
    assert_eq!(s.fuzz(), 0);
    assert_eq!(s.form(), Form::Scientific);
}

#[test]
fn digits_must_be_a_positive_whole_number() {
    let mut s = Settings::default();
    assert!(matches!(
        s.set_digits_str("0"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(matches!(
        s.set_digits_str("-1"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(matches!(
        s.set_digits_str("1.5"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(matches!(
        s.set_digits_str("abc"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(s.set_digits_str("1").is_ok());
    assert!(matches!(
        s.set_digits_str("1e3"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    let mut s = Settings::default();
    assert!(s.set_digits_str("1e3").is_ok());
    assert_eq!(s.digits(), 1000);
}

#[test]
fn a_new_digits_value_must_fit_the_digits_currently_in_force() {
    let mut s = Settings::default();
    s.set_digits_str("3").unwrap();
    assert!(matches!(
        s.set_digits_str("1000"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(matches!(
        s.set_digits_str("12345"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(s.set_digits_str("999").is_ok());

    let mut s = Settings::default();
    s.set_digits_str("1").unwrap();
    assert!(matches!(
        s.set_digits_str("10"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    let mut s = Settings::default();
    s.set_digits_str("2").unwrap();
    assert!(matches!(
        s.set_digits_str("1e2"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));

    let mut s = Settings::default();
    assert!(s.set_digits_str("999999999").is_ok());
    let mut s = Settings::default();
    assert!(matches!(
        s.set_digits_str("1000000000"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));

    let mut s = Settings::default();
    s.set_digits_str("10").unwrap();
    assert!(s.set_digits_str("1000000000").is_ok());
    assert_eq!(s.digits(), 1_000_000_000);
}

#[test]
fn the_largest_digits_setting() {
    let mut s = Settings::default();
    s.set_digits_str("10").unwrap();
    assert!(s.set_digits_str("4294967296").is_ok());
    assert_eq!(s.digits(), 4_294_967_296);

    let mut s = Settings::default();
    s.set_digits_str("18").unwrap();
    assert!(s.set_digits_str("999999999999999999").is_ok());
    assert_eq!(s.digits(), 999_999_999_999_999_999);

    let mut s = Settings::default();
    s.set_digits_str("30").unwrap();
    assert!(matches!(
        s.set_digits_str("1000000000000000000"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(s.set_digits_str("999999999999999999").is_ok());
}

#[test]
fn the_candidate_is_rounded_at_the_digits_in_force_before_the_check() {
    let mut s = Settings::default();
    s.set_digits_str("4").unwrap();
    assert!(s.set_digits_str("999.9999").is_ok());
    assert_eq!(s.digits(), 1000);

    let mut s = Settings::default();
    s.set_digits_str("3").unwrap();
    assert!(matches!(
        s.set_digits_str("999.6"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(s.set_digits_str("999.4").is_ok());
    assert_eq!(s.digits(), 999);

    let mut s = Settings::default();
    assert!(s.set_digits_str("0.99999999995").is_ok());
    assert_eq!(s.digits(), 1);
    let mut s = Settings::default();
    assert!(matches!(
        s.set_digits_str("10.5"),
        Err(SettingsError::DigitsNotWhole { .. })
    ));
    assert!(s.set_digits_str("10.0").is_ok());
}

#[test]
fn fuzz_conversion_uses_the_digits_in_force_and_reports_26_006() {
    let mut s = Settings::default();
    s.set_digits_str("3").unwrap();
    assert!(matches!(
        s.set_fuzz_str("12345"),
        Err(SettingsError::FuzzNotWhole { .. })
    ));
    assert!(matches!(
        s.set_fuzz_str("1000"),
        Err(SettingsError::FuzzNotWhole { .. })
    ));
    assert!(matches!(
        s.set_fuzz_str("12"),
        Err(SettingsError::FuzzNotBelowDigits { .. })
    ));

    let mut s = Settings::default();
    s.set_digits_str("18").unwrap();
    s.set_digits_str("999999999999999999").unwrap();
    assert!(s.set_fuzz_str("999999999999999998").is_ok());
    assert_eq!(s.fuzz(), 999_999_999_999_999_998);
}

#[test]
fn fuzz_must_be_non_negative() {
    let mut s = Settings::default();
    assert!(matches!(
        s.set_fuzz_str("-1"),
        Err(SettingsError::FuzzNotWhole { .. })
    ));
    assert!(s.set_fuzz_str("0").is_ok());
}

#[test]
fn fuzz_must_stay_below_digits_whichever_of_the_two_is_being_set() {
    let mut s = Settings::default();
    s.set_digits_str("5").unwrap();
    assert!(matches!(
        s.set_fuzz_str("5"),
        Err(SettingsError::FuzzNotBelowDigits { .. })
    ));
    assert!(s.set_fuzz_str("4").is_ok());
    assert!(matches!(
        s.set_digits_str("4"),
        Err(SettingsError::FuzzNotBelowDigits { .. })
    ));
}

#[test]
fn form_accepts_exactly_the_two_uppercase_spellings_and_nothing_else() {
    let mut s = Settings::default();
    assert!(s.set_form_str("ENGINEERING").is_ok());
    assert_eq!(s.form(), Form::Engineering);
    assert!(s.set_form_str("SCIENTIFIC").is_ok());
    assert_eq!(s.form(), Form::Scientific);
    for rejected in [
        "scientific",
        "engineering",
        "Engineering",
        "ENG",
        " ENGINEERING",
        "BOGUS",
    ] {
        assert!(
            matches!(
                s.set_form_str(rejected),
                Err(SettingsError::InvalidForm { .. })
            ),
            "{rejected:?} must be error 25.011"
        );
    }
    assert_eq!(s.form(), Form::Scientific);
}

#[test]
fn each_error_carries_the_interpreters_number() {
    assert_eq!(
        Settings::default()
            .set_digits_str("abc")
            .unwrap_err()
            .code(),
        26
    );
    assert_eq!(
        Settings::default().set_fuzz_str("-1").unwrap_err().code(),
        26
    );
    let mut s = Settings::default();
    s.set_digits_str("5").unwrap();
    assert_eq!(s.set_fuzz_str("5").unwrap_err().code(), 33);
    assert_eq!(
        Settings::default()
            .set_form_str("BOGUS")
            .unwrap_err()
            .code(),
        25
    );
}

#[test]
fn digits_not_whole_number_message_is_26_005() {
    let err = Settings::default().set_digits_str("abc").unwrap_err();
    assert_eq!(err.message(), expand("⟨26.5¦abc⟩"));
}

#[test]
fn fuzz_not_whole_number_message_is_26_006() {
    let err = Settings::default().set_fuzz_str("-1").unwrap_err();
    assert_eq!(err.message(), expand("⟨26.6¦-1⟩"));
}

#[test]
fn invalid_form_message_is_25_011() {
    let err = Settings::default().set_form_str("bogus form").unwrap_err();
    assert_eq!(err.message(), expand("⟨25.11¦bogus form⟩"));
}

#[test]
fn fuzz_not_below_digits_message_substitutes_the_pending_pair_not_the_stored_one() {
    let mut s = Settings::default();
    s.set_digits_str("5").unwrap();
    let err = s.set_fuzz_str("10").unwrap_err();
    assert_eq!(err.message(), expand("⟨33.1¦5¦10⟩"));

    let mut s = Settings::default();
    s.set_fuzz_str("5").unwrap();
    let err = s.set_digits_str("3").unwrap_err();
    assert_eq!(err.message(), expand("⟨33.1¦3¦5⟩"));
}

#[test]
fn additional_carries_the_raw_found_text_for_the_not_whole_errors() {
    assert_eq!(
        Settings::default()
            .set_digits_str("abc")
            .unwrap_err()
            .additional(),
        vec!["abc"]
    );
    assert_eq!(
        Settings::default()
            .set_fuzz_str("-1")
            .unwrap_err()
            .additional(),
        vec!["-1"]
    );
    assert_eq!(
        Settings::default()
            .set_form_str("bogus form")
            .unwrap_err()
            .additional(),
        vec!["bogus form"]
    );
}

#[test]
fn additional_carries_the_pending_digits_fuzz_pair_as_two_values() {
    let mut s = Settings::default();
    s.set_digits_str("5").unwrap();
    assert_eq!(
        s.set_fuzz_str("10").unwrap_err().additional(),
        vec!["5", "10"]
    );
}

#[test]
fn additional_and_message_agree_on_every_placeholder() {
    let err = Settings::default().set_digits_str("abc").unwrap_err();
    let subs = err.additional();
    assert!(err.message().contains(&subs[0]));
}

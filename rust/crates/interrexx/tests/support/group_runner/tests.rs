use super::*;

/// A version line, as each side prints it.
const OURS: &str = "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 Nov 2026";

/// The build date is the only part of a version line masked: two dates mask
/// alike, and a change to any other word, the language level included, still
/// differs.
#[test]
fn only_the_build_date_of_a_version_line_is_masked() {
    let masked_text = |line: &str| String::from_utf8(masked(line.as_bytes())).unwrap();
    assert_eq!(
        masked_text(OURS),
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07"
    );
    assert_eq!(
        masked_text(&OURS.replace("14 Nov", "30 Jul")),
        masked_text(OURS)
    );
    for (from, to) in [
        ("Interpreter:", "Interpreter:x"),
        ("5.3.0", "5.3.1"),
        ("(MT)", "(ST)"),
        ("64-bit", "32-bit"),
        ("6.07", "6.06"),
        ("6.07", "6.07 extra"),
    ] {
        assert_ne!(
            masked_text(&OURS.replacen(from, to, 1)),
            masked_text(OURS),
            "{from} -> {to}"
        );
    }
}

#[test]
fn a_version_line_without_that_date_shape_is_kept_whole() {
    for line in [
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 2026-11-15",
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 Nov 2026 extra",
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 November 2026",
        "Interpreter: 2026",
    ] {
        assert_eq!(without_build_date(line), line);
    }
}

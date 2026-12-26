//! Three-way check: independently written expected values, native calls,
//! and ordinary Rexx reference routines. No alternative dispatch or runtime
//! configuration is needed. Keep each expected-output row accountable.

use super::{Invocation, watchdog};
use std::fmt::Write as _;

const BODIES: &str = include_str!("bodies.rex");

fn check(driver: &str, expected: &str) {
    let source = [driver, "\n", BODIES].concat();
    let result = watchdog::run_bounded(
        "reference-semantics.rex",
        source.into_bytes(),
        Invocation::none(),
    );
    assert_eq!(result.exit_code, 0, "{:?}", result.stderr);
    assert!(result.stderr.is_empty(), "{:?}", result.stderr);
    let actual = String::from_utf8(result.stdout).unwrap();
    let actual_rows: Vec<_> = actual.lines().collect();
    let expected_rows: Vec<_> = expected.lines().collect();
    assert_eq!(actual_rows.len(), expected_rows.len(), "row census");
    for (row, (actual, expected)) in actual_rows.iter().zip(expected_rows).enumerate() {
        assert_eq!(*actual, expected, "row {}", row + 1);
    }
    assert_eq!(actual, expected, "output line endings");
}

/// Compute literal expectations from the input bytes, not from native
/// REVERSE, WORDS, SUBSTR, LENGTH, or the Rexx reference itself.
fn string_row(expected: &mut String, input: &[u8]) {
    let mut hex = String::new();
    for byte in input.iter().rev() {
        write!(hex, "{byte:02X}").unwrap();
    }
    let count = input
        .split(|byte| matches!(byte, b' ' | b'\t'))
        .filter(|word| !word.is_empty())
        .count();
    writeln!(expected, "{hex}:{hex}:{hex}").unwrap();
    writeln!(expected, "{count}:{count}:{count}").unwrap();
}

#[test]
fn string_reference_semantics() {
    let mut expected = String::new();
    string_row(&mut expected, b"");
    for byte in 0..=255u8 {
        string_row(&mut expected, &[byte]);
        string_row(
            &mut expected,
            &[b"left".as_slice(), &[byte], b"right"].concat(),
        );
        string_row(&mut expected, &[byte, b' ', byte, b'\t', byte]);
    }
    for input in [
        b"\xc3\xa9".as_slice(),
        b"  ab  cd \t",
        b"\t\t ",
        b"123",
        &b"a ".repeat(200),
    ] {
        string_row(&mut expected, input);
    }
    check(include_str!("strings.rex"), &expected);
}

#[test]
fn array_reference_semantics() {
    // Independently specified occupancy after new, write NIL, overwrite,
    // copy, remove from only the copy, append and empty. In particular,
    // neither the expectation nor the slot reference reads the item cache.
    let counts = [0, 0, 1, 1, 2, 1, 1, 0, 1, 0, 1, 0, 0, 1, 0];
    let mut expected = String::new();
    for count in counts {
        let empty = if count == 0 { 1 } else { 0 };
        writeln!(expected, "{empty}:{empty}:{count}").unwrap();
    }
    check(include_str!("arrays.rex"), &expected);
}

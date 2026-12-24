//! What the conversions between numbers, digits and characters do with long numbers and with
//! lengths past them.

use crate::{Invocation, run_program};

/// What the program `source` prints.
fn output(source: &str) -> String {
    let outcome = run_program("/t.rex", source.as_bytes().to_vec(), Invocation::none());
    let errors = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{errors}");
    String::from_utf8(outcome.stdout).expect("ASCII output")
}

#[test]
fn a_number_of_many_digits_comes_back() {
    // Quadratic work on 6,000 digits is no matter; cubic work would take minutes.
    let source = "numeric digits 6000\n\
         number = copies('1234567890', 599) || '123456789'\n\
         say (x2d(d2x(number)) == number) (c2d(d2c(number)) == number)\n\
         negative = '-'number\n\
         say (x2d(d2x(negative, 5000), 5000) == negative) (c2d(d2c(negative, 2500), 2500) == negative)\n\
         say length(d2x(copies('9', 6000)))\n";
    assert_eq!(output(source), "1 1\n1 1\n4983\n");
}

#[test]
fn the_last_length_that_makes_a_number_negative_is_its_own() {
    let source = "numeric digits 60\n\
         hex = '8' || copies('0', 40)\n\
         say (x2d(hex, 41) == -(8 * 16 ** 40))\n\
         say (x2d(hex, 42) == 8 * 16 ** 40) (x2d(hex, 40) == 0)\n\
         say x2d(hex, 999999999999999999) == 8 * 16 ** 40\n\
         say x2d(copies('f', 41), 41) c2d(copies('ff'x, 20), 20)\n";
    assert_eq!(output(source), "1\n1 1\n1\n-1 -1\n");
}

#[test]
fn a_length_longer_than_the_number_repeats_its_sign() {
    let source = "say d2x(-1, 40) == copies('F', 40)\n\
         say d2x(-4294967296, 9) d2x(-4294967295, 9) d2x(-4294967296, 8)\n\
         say c2x(d2c(-2147483648, 5)) c2x(d2c(2147483648, 5))\n";
    let source = format!("numeric digits 12\n{source}");
    assert_eq!(
        output(&source),
        "1\nF00000000 F00000001 00000000\nFF80000000 0080000000\n"
    );
}

#[test]
fn a_number_is_read_by_its_value_however_it_is_written() {
    let source = "say d2x('0.05e2') d2x('00012300.000e-2') d2x(' - 0.0 ') d2x('.5E1') d2x('5.')\n\
         say d2x('0e999999999') d2x('-0', 2) d2x('1e8') d2x('+ 7e0')\n\
         call try '1e9'; call try '0.5'; call try '1.5'; call try '1e-9'; call try '1e999999999'\n\
         exit\n\
         try: signal on syntax name bad\n\
         say d2x(arg(1)); return\n\
         bad: say condition('o')~code; return\n";
    let lines = output(source);
    let mut lines = lines.lines();
    assert_eq!(lines.next(), Some("5 7B 0 5 5"));
    assert_eq!(lines.next(), Some("0 00 5F5E100 7"));
    assert_eq!(lines.collect::<Vec<_>>(), ["93.928"; 5]);
}

#[test]
fn blanks_at_the_end_are_a_fault_whatever_the_groups_are() {
    let source = "do text over .array~of('41  ', '4 1 ', '4 ', '1 0101 ')\n\
         say try('x2c', text) try('b2x', translate(text, '0', '4'))\n\
         end\n\
         exit\n\
         try: signal on syntax name bad\n\
         interpret 'return c2x('arg(1)'(arg(2)))'\n\
         bad: return condition('o')~code\n";
    let lines = output(source);
    assert!(
        lines
            .split_whitespace()
            .all(|code| code.starts_with("93.9")),
        "{lines}"
    );
}

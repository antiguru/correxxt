//! Results that are longer than a string can be, and lengths and positions that only say where to
//! read. A number of 18 digits is past every string on every target.

use crate::{Invocation, run_program};

/// What each of `calls` answers: its text, or the code of the error. `n` is `number`.
fn answers(number: &str, calls: &[&str]) -> Vec<String> {
    let mut source = format!("n = {number}\n");
    for call in calls {
        source.push_str(&format!("say answer(n, \"{call}\")\n"));
    }
    source.push_str(
        "::routine answer\n\
         use arg n, call; numeric digits 20\n\
         signal on syntax\n\
         interpret 'r =' call\n\
         if r~length > 40 then return r~length 'characters'\n\
         return '['r~string']'\n\
         syntax: return condition('o')~code\n",
    );
    let outcome = run_program("/t.rex", source.into_bytes(), Invocation::none());
    let errors = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{errors}");
    let answers = String::from_utf8(outcome.stdout).expect("ASCII output");
    answers.lines().map(str::to_owned).collect()
}

fn assert_too_long(number: &str, calls: &[&str]) {
    for (call, answer) in calls.iter().zip(answers(number, calls)) {
        assert_eq!(answer, "5.0", "{call} with n = {number}");
    }
}

/// The calls whose result has about `n` characters.
const AS_LONG_AS_N: &[&str] = &[
    "substr('a', 1, n)",
    "overlay('x', 'a', n)",
    "overlay('', 'a', n + 1)",
    "overlay('x', 'a', 1, n)",
    "insert('', 'a', n)",
    "insert('x', 'a', n)",
    "insert('', '', 0, n)",
    "insert('', 'a', n, n)",
    "copies('a', n)",
    "copies('ab', n)",
    "space('a b', n)",
    "left('a', n)",
    "right('a', n)",
    "center('a', n)",
    "d2x(1, n)",
    "d2x(-1, n)",
    "d2c(1, n)",
    "format(1, n)",
    "format(1, 1, n)",
    "trunc(1, n)",
    "'a'~substr(1, n)",
    "'a'~left(n)",
    "'a'~copies(n)",
    "'a'~insert('', n)",
    "'a'~overlay('x', n)",
    "'a'~replaceAt('', n + 1)",
    "'a'~replaceAt('xyz', n)",
    "'a b'~space(n)",
    "1~d2x(n)",
    ".MutableBuffer~new('a')~insert('x', n)",
    ".MutableBuffer~new('a')~overlay('x', n)",
    ".MutableBuffer~new('a')~replaceAt('x', n)",
    ".MutableBuffer~new('a b')~space(n)",
    ".MutableBuffer~new('a', n)",
];

#[test]
fn a_result_too_long_for_a_string_is_5_0() {
    assert_too_long("99999999999999999", AS_LONG_AS_N);
    #[cfg(target_pointer_width = "32")]
    for number in ["2147483648", "4294967295", "4294967296", "4294967297"] {
        assert_too_long(number, AS_LONG_AS_N);
    }
}

/// Each length alone would do, but the result has one character more than fits, or more.
#[cfg(target_pointer_width = "32")]
#[test]
fn a_result_made_of_several_parts_is_measured_as_a_whole() {
    assert_too_long(
        "2147483645",
        &[
            "format(1.5, 2, n)",
            "format(1.5, n, 2)",
            "format(1.5, 1200000000, 1200000000)",
            "format(1.5, n, n)",
            "format(1e10, n, n, n, 2)",
            "1.5~format(2, n)",
            "trunc(-1.5, n)",
            "12345.5~trunc(n)",
            "insert('abc', 'x', n)",
            "overlay('abcd', 'x', n)",
            "'abc'~replaceAt('xyza', n)",
            "'abc'~replaceAt('xyza', 4294967294)",
            ".MutableBuffer~new('abc')~replaceAt('xyzab', 4294967292)",
            "space('a b c', 1073741823)",
            "copies('abc', 715827883)",
        ],
    );
}

#[test]
fn a_number_that_says_where_to_read_can_be_past_every_string() {
    let calls = [
        ("substr('abc', n)", "[]"),
        ("substr('abc', n, 2)", "[  ]"),
        ("delstr('abc', 2, n)", "[a]"),
        ("delstr('abc', n, n)", "[abc]"),
        ("pos('b', 'abc', 1, n)", "[2]"),
        ("pos('b', 'abc', n)", "[0]"),
        ("lastpos('b', 'abc', n, n)", "[2]"),
        ("x2d('ff', n)", "[255]"),
        ("subword('a b c', 2, n)", "[b c]"),
        ("delword('a b c', n, n)", "[a b c]"),
        ("word('a b', n)", "[]"),
        ("space('a', n)", "[a]"),
        ("copies('', n)", "[]"),
        ("verify('abc', 'b', , 2, n)", "[3]"),
        ("translate('abc', 'x', 'b', , 2, n)", "[axc]"),
        ("upper('abc', 2, n)", "[aBC]"),
        ("abbrev('abc', 'ab', n)", "[0]"),
        ("changestr('b', 'abc', 'x', n)", "[axc]"),
        ("'abc'~substr(n)", "[]"),
        ("'abc'~substr(n, 2)", "[  ]"),
        ("'abc'~delstr(2, n)", "[a]"),
        ("'abc'~pos('b', 1, n)", "[2]"),
        ("'abc'~lastPos('b', n, n)", "[2]"),
        ("'a b c'~subWord(2, n)", "[b c]"),
        ("'abc'~upper(2, n)", "[aBC]"),
        ("'abc'~upper(n, n)", "[abc]"),
        ("'abc'~verify('b', , 2, n)", "[3]"),
        ("'abc'~match(1, 'abc', 1, n)", "[0]"),
        ("'abc'~compareTo('abd', 2, n)", "[-1]"),
        ("'abc'~replaceAt('x', 2, n)", "[ax]"),
        ("'abc'~changeStr('b', 'x', n)", "[axc]"),
        (".MutableBuffer~new('abc')~replaceAt('x', 2, n)", "[ax]"),
        (".MutableBuffer~new('abc')~delete(2, n)", "[a]"),
    ];
    for number in [
        "2147483648",
        "4294967295",
        "4294967297",
        "99999999999999999",
    ] {
        let answers = answers(number, &calls.map(|(call, _)| call));
        for ((call, expected), answer) in calls.iter().zip(answers) {
            assert_eq!(answer, *expected, "{call} with n = {number}");
        }
    }
}

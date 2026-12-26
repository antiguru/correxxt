//! Core execution, one test per claim: output, variable slots, loud failure,
//! recursion limits.

use correxxt::{NOT_IMPLEMENTED_EXIT, run_program};
use correxxt_inventory::errors::expand;

/// The path these tests report programs under.
const PROGRAM_PATH: &str = "/nonexistent/program.rex";

/// The smallest program that prints.
#[test]
fn say_hello_prints_hello() {
    let outcome = run_program(
        PROGRAM_PATH,
        b"say 'hello'\n".to_vec(),
        correxxt::Invocation::none(),
    );
    assert_eq!(outcome.stdout, b"hello\n");
    assert_eq!(outcome.stderr, b"");
    assert_eq!(outcome.exit_code, 0);
}

/// The variable pool, without a fragment anywhere near it: a value assigned to
/// a slot, read back out of it, and concatenated.
/// ```text
/// greeting = 'hello'
/// say greeting || ', world'
/// ```
#[test]
fn a_variable_round_trips_through_its_slot() {
    let outcome = run_program(
        PROGRAM_PATH,
        b"greeting = 'hello'\nsay greeting || ', world'\n".to_vec(),
        correxxt::Invocation::none(),
    );
    assert_eq!(outcome.stdout, b"hello, world\n");
    assert_eq!(outcome.exit_code, 0);
}

/// An uninitialised read yields the derived name, upcased.
#[test]
fn an_unset_variable_reads_as_its_own_name() {
    let outcome = run_program(
        PROGRAM_PATH,
        b"say nosuchvariable\n".to_vec(),
        correxxt::Invocation::none(),
    );
    assert_eq!(outcome.stdout, b"NOSUCHVARIABLE\n");
    assert_eq!(outcome.exit_code, 0);
}

/// The loud-failure code is outside the band a Rexx error can produce, so a
/// differential run can never mistake an implementation gap for a condition.
#[test]
fn the_loud_failure_code_cannot_be_confused_with_a_rexx_error() {
    assert!(
        !(157..=253).contains(&NOT_IMPLEMENTED_EXIT),
        "256 - major lives in 157..=253 for majors 3 to 99"
    );
    let outcome = run_program(
        PROGRAM_PATH,
        b"say 'ZZZ'~send('OBJECTNAME=', 'n')\n".to_vec(),
        correxxt::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, NOT_IMPLEMENTED_EXIT);
    assert_eq!(
        String::from_utf8(outcome.stderr).expect("the loud message is ASCII"),
        "correxxt: OBJECTNAME= on a String is refused because a String is value-based \
         (Deviation 36)\n"
    );
}

/// A loud failure names the **form** and never formats the node, so the
/// message stays a constant size however big the expression behind it is.
#[test]
fn a_loud_failure_message_does_not_grow_with_the_expression() {
    const BOUND: usize = 300;

    let small = run_program(
        PROGRAM_PATH,
        b"say 'ZZZ'~send('OBJECTNAME=', 'n')\n".to_vec(),
        correxxt::Invocation::none(),
    );
    assert_eq!(small.exit_code, NOT_IMPLEMENTED_EXIT);

    // The same refusal with its message name built by a three-thousand-term
    // concatenation, which is what a message formatting the node would print.
    let mut deep = b"say 'ZZZ'~send(".to_vec();
    for _ in 0..3_000 {
        deep.extend_from_slice(b"'' || ");
    }
    deep.extend_from_slice(b"'OBJECTNAME=', 'n')\n");
    let deep = run_program(PROGRAM_PATH, deep, correxxt::Invocation::none());
    assert_eq!(deep.exit_code, NOT_IMPLEMENTED_EXIT);

    assert_eq!(
        small.stderr, deep.stderr,
        "the same unimplemented form should give the same message whatever is under it"
    );
    assert!(
        deep.stderr.len() < BOUND,
        "a loud message for a 3000-term expression was {} bytes, over the {BOUND}-byte bound",
        deep.stderr.len()
    );
    let stderr = String::from_utf8(deep.stderr).expect("the loud message is ASCII");
    assert!(
        stderr.contains("OBJECTNAME="),
        "the message should name the form it could not evaluate, and was {stderr:?}"
    );
}

/// The wiring between the instruction loop and `Raised::report`: which clause
/// the echo names, which line it resolves to, and the `256 - major` exit code.
/// ```text
/// a
/// b
///      3 *-* say 2 & 1
/// Error 34 running /abs/pin.rex line 3:  <text of 34>
/// Error 34.901:  <text of 34.901, naming 2>
/// ```
#[test]
fn a_raised_condition_reports_the_failing_clause() {
    let outcome = run_program(
        PROGRAM_PATH,
        b"say 'a'\nsay 'b'\nsay 2 & 1\n".to_vec(),
        correxxt::Invocation::none(),
    );

    assert_eq!(outcome.stdout, b"a\nb\n");
    assert_eq!(outcome.exit_code, 256 - 34);
    assert_eq!(
        String::from_utf8(outcome.stderr).expect("the report is ASCII"),
        expand(&format!(
            "     3 *-* say 2 & 1\n\
             Error 34 running {PROGRAM_PATH} line 3:  ⟨34⟩\n\
             Error 34.901:  ⟨34.901¦2⟩\n"
        ))
    );
}

/// Unbounded `CALL` recursion is a reportable 11.1 condition, not a
/// native abort.
#[test]
fn unbounded_call_recursion_raises_11_1_rather_than_overflowing() {
    let outcome = run_program(
        PROGRAM_PATH,
        b"n = 0\ncall sub\nexit\nsub:\nn = n + 1\ncall sub\nreturn\n".to_vec(),
        correxxt::Invocation::none(),
    );

    assert_eq!(outcome.exit_code, 256 - 11);
    let stderr = String::from_utf8(outcome.stderr).expect("the report is ASCII");
    // The report's own two lines, verbatim from the oracle. Everything above
    // them is the echo stack, one `call sub` per activation the recursion
    // reached, the shape the oracle prints. Their count is the depth bound
    // (`MAX_ACTIVATION_DEPTH`); the oracle's follows its native stack.
    assert!(
        stderr.ends_with(&expand(&format!(
            "     2 *-* call sub\n\
             Error 11 running {PROGRAM_PATH} line 6:  ⟨11⟩\n\
             Error 11.1:  ⟨11.1⟩\n"
        ))),
        "expected the 11.1 report, got the last 200 bytes {:?}",
        &stderr[stderr.len().saturating_sub(200)..]
    );
    assert_eq!(
        stderr.lines().filter(|l| l.ends_with("call sub")).count(),
        100_000,
        "one echo per activation, and every one of them popped again on the \
         way out rather than the stack unwinding through a native abort"
    );
}

/// The same for an external routine recursing on itself, whose levels each
/// run a nested driver.
#[test]
fn unbounded_external_recursion_raises_11_1_rather_than_overflowing() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("external-recursion");
    std::fs::create_dir_all(&dir).expect("the run directory");
    std::fs::write(
        dir.join("extf.rex"),
        "use arg n\n.environment~depth = n\nreturn extf(n + 1)\n",
    )
    .expect("the external routine");
    let outcome = run_program(
        &dir.join("main.rex").to_string_lossy(),
        b"signal on syntax\nsay extf(0)\nexit\nsyntax: say condition('o')~code .depth\n".to_vec(),
        correxxt::Invocation::none().with_directory(dir),
    );

    // Each level runs a nested driver on the Rust stack, so the stack check
    // ends this recursion: past 10,000 levels in the optimised test build, and
    // well short of the 100,000 depth bound, which would stop it within a few
    // levels of the bound.
    let stdout = String::from_utf8_lossy(&outcome.stdout);
    let depth = stdout
        .strip_prefix("11.1 ")
        .and_then(|rest| rest.trim_end().parse::<usize>().ok())
        .unwrap_or_else(|| panic!("{stdout}{}", String::from_utf8_lossy(&outcome.stderr)));
    assert!(depth > 10_000 && depth < 90_000, "{depth} levels");
    assert_eq!(outcome.exit_code, 0);
}

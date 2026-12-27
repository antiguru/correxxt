//! The value of a program without a file, and the options that a run starts with.

use super::*;
use crate::Invocation;

/// The outcome of a program that ended with `result`, whose value is `exit_code` in a file.
fn ended(result: &str, exit_code: i32) -> Outcome {
    let mut outcome = Outcome::new(exit_code, Vec::new(), Vec::new());
    outcome.result = Some(result.as_bytes().to_vec());
    outcome.number = Number::parse(result);
    outcome
}

/// `env.invocation.status`
#[test]
fn a_value_is_read_at_nine_digits_and_as_16_bits() {
    for (result, in_a_file, short) in [
        ("5", 5, 5),
        ("-32768", -32768, -32768),
        ("32768", 32768, 0),
        ("1.00000000001", 0, 1),
        ("0.9999999999", 0, 1),
        ("1.00000001", 0, 0),
        ("99999999999999999999", 0, 0),
        ("x", 0, 0),
    ] {
        assert_eq!(short_code(&ended(result, in_a_file)), short, "{result}");
    }
    assert_eq!(short_code(&Outcome::new(0, Vec::new(), Vec::new())), 0);
}

/// `env.invocation.status`, `instr.exit.code`: an object counts as the string it is replaced by,
/// which is asked for once.
#[test]
fn an_object_is_read_at_nine_digits_too() {
    let class = "\n::class a\n::method makestring\nsay 'asked'\nreturn";
    for (value, in_a_file, short) in [
        (".array~of('1.00000000001')", 0, 1),
        (".array~of(33000)", 33000, 0),
        (".array~of(5)", 5, 5),
        (".array~of(5, 6)", 0, 0),
        (".mutablebuffer~new('1.00000000001')", 0, 1),
    ] {
        let program = format!("exit {value}").into_bytes();
        let outcome = crate::run_program("/t.rex", program, Invocation::none());
        assert_eq!(outcome.exit_code, in_a_file, "{value}");
        assert_eq!(short_code(&outcome), short, "{value}");
    }
    let program = format!("exit .a~new{class} '1.00000000001'\n::method string\nreturn 7");
    let outcome = crate::run_program("/t.rex", program.into_bytes(), Invocation::none());
    assert_eq!((outcome.exit_code, short_code(&outcome)), (0, 1));
    assert_eq!(outcome.stdout, b"asked\n");
}

/// `env.invocation.status`
#[test]
fn what_ended_a_run_counts_before_the_value_of_the_program() {
    let mut raised = Outcome::new(214, Vec::new(), Vec::new());
    raised.error = Some(42);
    assert_eq!(short_code(&raised), 214);
    // The program ended with a value, and then something else ended the run.
    assert_eq!(short_code(&ended("5", 124)), 124);
    assert_eq!(short_code(&ended("1.00000000001", 124)), 124);
    assert_eq!(short_code(&Outcome::new(70000, Vec::new(), Vec::new())), 0);
}

fn with_options(directive: &str, count: i64) -> Outcome {
    let program = b"say digits() .package~new('p', 'nop')~digits".to_vec();
    let invocation = Invocation::none().with_default_options(directive.as_bytes().to_vec(), count);
    crate::run_program_collect_every_alloc("/t.rex", program, invocation)
}

/// `env.invocation.optstring`, with a collection at every object that is made
#[test]
fn the_options_outlive_every_collection() {
    // Longer than a string that is held without an object of its own.
    let directive = format!("::OPTIONS{:200}digits 12", "");
    for (count, digits) in [(1, "12 9\n"), (-1, "12 12\n")] {
        let outcome = with_options(&directive, count);
        assert_eq!(outcome.stderr, b"", "{count}");
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), digits, "{count}");
        assert!(outcome.collections > 0);
    }
}

/// `env.invocation.optstring`
#[test]
fn a_refused_directive_ends_the_run_before_the_program() {
    for (directive, status, text) in [
        ("", 168, "Error 88.908:"),
        ("x:", 168, "Error 88.939:"),
        ("::OPTIONS bogus", 231, "Error 25.924:"),
    ] {
        let outcome = with_options(directive, 1);
        assert_eq!(outcome.exit_code, status, "{directive}");
        assert_eq!(outcome.stdout, b"", "{directive}");
        // By this `start` tells such a run from one that never read the options.
        assert!(outcome.stack.max_depth > 0, "{directive}");
        let report = String::from_utf8_lossy(&outcome.stderr).into_owned();
        assert!(report.contains(text), "{directive}: {report}");
        // Only an error inside the directive has a place, which is the directive.
        assert_eq!(report.contains(" line 1:"), status == 231, "{report}");
    }
}

/// A run that an error ended has that error's status (`env.invocation.status`), and one that a
/// refusal ended after the error keeps the refusal's, which a status equal to an error's must not
/// change either: on Windows the error's status is its number negated.
#[test]
fn the_status_is_the_errors_only_where_the_error_ended_the_run() {
    let errored = crate::run_program("/t.rex", b"x = 1 + 'a'\n".to_vec(), Invocation::none());
    assert_eq!((errored.error, errored.status_from_error), (Some(41), true));
    assert_eq!(
        super::cli::status_of(&errored, errored.exit_code),
        super::error_status(41)
    );
    // A started method waits for its own message's result, and the main program then raises an
    // error: the error is reported, and the wait is refused only then.
    let source = b"m = .message~new(.k~new, 'run')\n\
                   .environment~mm = m\n\
                   m~start\n\
                   call SysSleep 0.2\n\
                   x = 1 + 'a'\n\
                   ::class k\n\
                   ::method run\n\
                   \x20 say .environment~mm~result\n";
    let refused = crate::run_program("/t.rex", source.to_vec(), Invocation::none());
    assert_eq!(
        (refused.exit_code, refused.error, refused.status_from_error),
        (120, Some(41), false)
    );
    assert_eq!(super::cli::status_of(&refused, refused.exit_code), 120);
    let exited = Outcome {
        error: Some(41),
        ..Outcome::new(215, Vec::new(), Vec::new())
    };
    assert_eq!(super::cli::status_of(&exited, 215), 215);
}

//! Running a generated program in this process.

use std::time::Duration;

use correxxt::{Invocation, run_program};

/// What a program printed and the error it ended on. The error's text is not
/// part of it, because the specification leaves the text open.
#[derive(Debug, PartialEq, Eq)]
pub struct Ran {
    pub output: String,
    pub error: Option<i32>,
}

/// Runs `program`, which is one that a generator made: it names no command,
/// file or library.
pub fn run(program: &str) -> Ran {
    let invocation = Invocation::none()
        .with_environment(Vec::new())
        .with_deadline(Duration::from_secs(60));
    let outcome = run_program(
        "/nonexistent/generated.rex",
        program.as_bytes().to_vec(),
        invocation,
    );
    assert_eq!(
        outcome.chunks_refused, 0,
        "the compiler refuses its own code"
    );
    Ran {
        output: String::from_utf8_lossy(&outcome.stdout).into_owned(),
        error: outcome.error,
    }
}

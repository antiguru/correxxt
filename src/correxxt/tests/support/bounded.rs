//! The check every test makes on a run it started through `bounded-run`: a run stopped at its
//! bound fails the test, with what it printed in the message, however much of the expected
//! output it had printed before it was stopped. A run that prints its answer and then hangs
//! would otherwise pass on that answer.

#![allow(dead_code)]

use std::process::{ExitStatus, Output};

/// The statuses `bounded-run` answers when it stopped the command at its bound: 124 when the
/// command ended on the first signal, 137 when it took a SIGKILL. A command that ended on a
/// SIGKILL `bounded-run` did not send reads 137 too.
pub const CUT_OFF: [i32; 2] = [124, 137];

/// Whether `status` is one [`CUT_OFF`] names.
pub fn cut_off(status: ExitStatus) -> bool {
    status.code().is_some_and(|code| CUT_OFF.contains(&code))
}

/// Fails, naming `what` and showing the status, `stdout` and `stderr`, where `status` says
/// `bounded-run` stopped the run at its bound.
pub fn assert_ended_on_its_own(status: ExitStatus, what: &str, stdout: &[u8], stderr: &[u8]) {
    assert!(
        !cut_off(status),
        "{what} did not end on its own: {status}\n--- stdout\n{}\n--- stderr\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
}

/// [`assert_ended_on_its_own`] on a captured run, which it hands back.
pub fn ended_on_its_own(output: Output, what: &str) -> Output {
    assert_ended_on_its_own(output.status, what, &output.stdout, &output.stderr);
    output
}

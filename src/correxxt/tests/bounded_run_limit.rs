//! `bounded-run -v`: the address-space limit the tests put on a program they start; and the
//! check the tests make on a run `bounded-run` stopped at its bound.
#![cfg(target_os = "linux")]

#[path = "support/bounded.rs"]
mod bounded;

use std::process::Command;

/// The `Max address space` soft limit a command started under `args` reads from
/// `/proc/self/limits`.
fn soft_limit_under(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(args)
        .args([
            "20",
            "sh",
            "-c",
            "grep '^Max address space' /proc/self/limits",
        ])
        .output()
        .expect("bounded-run starts");
    assert!(output.status.success(), "{output:?}");
    let line = String::from_utf8(output.stdout).expect("the limits are text");
    line.split_whitespace()
        .nth(3)
        .expect("a soft limit")
        .to_owned()
}

#[test]
fn the_command_runs_under_the_address_space_limit_in_kib() {
    assert_eq!(soft_limit_under(&["-v", "262144"]), "268435456");
}

#[test]
fn a_limit_above_the_hard_one_leaves_the_hard_one() {
    let output = Command::new("sh")
        .args(["-c", "ulimit -v 1048576 && exec \"$@\"", "sh"])
        .arg(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", "4194304", "20", "sh", "-c"])
        .arg("grep '^Max address space' /proc/self/limits")
        .output()
        .expect("sh starts");
    assert!(output.status.success(), "{output:?}");
    let line = String::from_utf8(output.stdout).expect("the limits are text");
    let fields: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(fields[3..5], ["1073741824", "1073741824"], "{line}");
}

#[test]
fn a_limit_that_is_not_a_number_is_a_usage_error() {
    let status = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", "4G", "20", "true"])
        .status()
        .expect("bounded-run starts");
    assert_eq!(status.code(), Some(125));
}

/// What `ended_on_its_own` panics with on a run of `sh -c script` under `bounded-run` with
/// `options` and a bound of half a second, or `None` where it hands the run back.
fn cut_off_message(options: &[&str], script: &str) -> Option<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(options)
        .args(["0.5", "sh", "-c", script])
        .output()
        .expect("bounded-run starts");
    std::panic::catch_unwind(|| bounded::ended_on_its_own(output, "the probe"))
        .err()
        .map(|panic| {
            panic
                .downcast_ref::<String>()
                .cloned()
                .expect("a formatted message")
        })
}

/// A run that printed its answer and then hung fails the check, which shows what it printed,
/// whether the first signal ended it or a SIGKILL did.
#[test]
fn a_run_stopped_at_its_bound_fails_with_what_it_printed() {
    for options in [&[][..], &["-s", "KILL"], &["-s", "USR1", "-k", "0.5"]] {
        let message = cut_off_message(
            options,
            "echo the answer; echo a complaint >&2; trap '' USR1; sleep 30",
        )
        .unwrap_or_else(|| panic!("{options:?}: a run stopped at its bound passed"));
        assert!(
            message.starts_with("the probe did not end on its own")
                && message.contains("the answer")
                && message.contains("a complaint"),
            "{options:?}: {message}"
        );
    }
}

/// A run that ends by itself passes the check, whatever its status.
#[test]
fn a_run_that_ends_by_itself_passes_the_check() {
    assert_eq!(cut_off_message(&[], "echo the answer"), None);
    assert_eq!(cut_off_message(&[], "exit 3"), None);
}

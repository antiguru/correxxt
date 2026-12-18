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

/// What [`bounded::Report::ended_on_its_own`] panics with on a run of `sh -c script` under
/// `bounded-run -r` and a bound of half a second, with the run's status; `None` where it hands
/// the run back.
fn reported_message(options: &[&str], script: &str) -> (Option<String>, Option<i32>) {
    let report = bounded::Report::new();
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(report.options())
        .args(options)
        .args(["0.5", "sh", "-c", script])
        .output()
        .expect("bounded-run starts");
    let status = output.status.code();
    let message = std::panic::catch_unwind(|| report.ended_on_its_own(output, "the probe"))
        .err()
        .map(|panic| {
            panic
                .downcast_ref::<String>()
                .cloned()
                .expect("a formatted message")
        });
    (message, status)
}

/// A run that a SIGKILL of its own ends reads 137, as one cut off by a SIGKILL does; the report
/// tells them apart where the status cannot.
#[test]
fn the_report_tells_a_cut_off_from_a_sigkill_of_the_runs_own() {
    assert_eq!(
        reported_message(&[], "echo the answer; kill -9 $$"),
        (None, Some(137))
    );
    assert_eq!(reported_message(&[], "exit 124"), (None, Some(124)));
    for options in [&[][..], &["-s", "KILL"]] {
        let (message, _) =
            reported_message(options, "echo the answer; echo a complaint >&2; sleep 30");
        let message =
            message.unwrap_or_else(|| panic!("{options:?}: a run stopped at its bound passed"));
        assert!(
            message.starts_with("the probe did not end on its own")
                && message.contains("cut off")
                && message.contains("the answer")
                && message.contains("a complaint"),
            "{options:?}: {message}"
        );
    }
}

/// A run whose report was never written fails the check: nothing says it ended by itself.
#[test]
fn a_missing_report_fails_the_check() {
    let report = bounded::Report::new();
    let output = Command::new("true").output().expect("true runs");
    let failed = std::panic::catch_unwind(|| report.ended_on_its_own(output, "the probe"));
    assert!(failed.is_err(), "a run with no report passed");
}

/// A test that panics while it drives a child does not leave the child running: the guard
/// kills it as the panic unwinds. The child carries a marker no other process has, which
/// `pgrep -f`, run directly and so not matching itself, looks for.
#[test]
fn a_panicking_test_leaves_no_child_running() {
    let marker = format!("bounded-owned-panicking-test-{}", std::process::id());
    let running = || {
        Command::new("pgrep")
            .args(["-f", &marker])
            .output()
            .expect("pgrep runs")
            .status
            .success()
    };
    let child = Command::new("sh")
        .args(["-c", "sleep 60", &marker])
        .spawn()
        .expect("sh starts");
    assert!(running(), "pgrep does not see the child");
    let panicked = std::panic::catch_unwind(move || {
        let _owned = bounded::Owned::new(child);
        panic!("the test fails while its child runs");
    });
    assert!(panicked.is_err());
    assert!(!running(), "the child outlived the test's panic");
}

/// A child that does not end within its bound fails the check, with what it printed, and is
/// killed then rather than waited for.
#[test]
#[expect(clippy::disallowed_methods, reason = "the check is timed in real time")]
fn a_child_past_its_bound_fails_with_what_it_printed() {
    let begun = std::time::Instant::now();
    let child = Command::new("sh")
        .args(["-c", "echo the answer; exec sleep 60"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("sh starts");
    let pid = child.id();
    let failed = std::panic::catch_unwind(|| {
        bounded::Owned::new(child).output_within(std::time::Duration::from_millis(500), "the probe")
    });
    let message = failed
        .expect_err("a child past its bound passed")
        .downcast_ref::<String>()
        .cloned()
        .expect("a formatted message");
    assert!(
        message.starts_with("the probe did not end within") && message.contains("the answer"),
        "{message}"
    );
    assert!(
        begun.elapsed() < std::time::Duration::from_secs(30),
        "the check waited for the child to end"
    );
    assert!(
        !std::path::Path::new(&format!("/proc/{pid}")).exists(),
        "the child is still running"
    );
}

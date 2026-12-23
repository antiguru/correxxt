//! Which error a run ends on when the close of a stream a security manager
//! replaced fails as the program ends (`r[env.security.stream.close]`), for the
//! endings that page's examples cannot show: a program that a `CALL` ran as an
//! external routine, ending on an error or leaving its replacement to its
//! caller, and a run abandoned at its deadline.

use std::time::Duration;

use correxxt::{DEADLINE_EXIT, DEADLINE_REPORT, Invocation, run_program};

/// Opens a replacement for a stream whose `CLOSE` the replacement does not
/// understand, so the program's end fails to close it, then runs `ending`.
fn holding_a_replacement(ending: &str) -> String {
    format!(
        "src = 'call lineout \"stream_close_ending.tmp\", \"a line\"'\n\
         r = .routine~new('run', src)\n\
         r~setSecurityManager(.manager~new(.noClose~new))\n\
         r~call\n\
         {ending}\n\
         ::class manager\n\
         ::method init\n  expose replacement\n  use arg replacement\n\
         ::method stream\n  expose replacement\n  use arg info\n  \
         info~stream = replacement\n  return 1\n\
         ::class noClose\n\
         ::method lineOut\n  say 'write' arg(1)\n  return 0\n"
    )
}

/// The called program's error goes back to its caller, which ends on it: the
/// callee's failed close does not replace it with 97.1.
#[test]
fn a_called_program_keeps_its_error_for_its_caller() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("stream_close_ending");
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("ext.rex"), holding_a_replacement("say 1/0"))
        .expect("the called program");
    let caller = dir.join("caller.rex");
    let text = b"call 'ext.rex'\nsay 'back'\n".to_vec();
    std::fs::write(&caller, &text).expect("the caller");
    let outcome = run_program(
        caller.to_str().expect("a UTF-8 path"),
        text,
        Invocation::none().with_directory(dir.clone()),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 214, "{stderr}");
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "write a line\n");
    assert!(stderr.contains("Error 42 running"), "{stderr}");
    assert!(!stderr.contains("Error 97"), "{stderr}");
    assert!(
        !dir.join("stream_close_ending.tmp").exists(),
        "the replaced file was written"
    );
}

/// A called program borrows its caller's table (#1615), so a replacement it
/// leaves open closes only when the caller ends: the caller's clauses run first,
/// and the failed close is reported at the caller's last clause.
#[test]
fn a_called_programs_replacement_closes_when_its_caller_ends() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("stream_close_borrowed");
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("ext.rex"), holding_a_replacement("exit 3"))
        .expect("the called program");
    let caller = dir.join("caller.rex");
    let text = b"call 'ext.rex'\nsay 'back' result\n".to_vec();
    std::fs::write(&caller, &text).expect("the caller");
    let outcome = run_program(
        caller.to_str().expect("a UTF-8 path"),
        text,
        Invocation::none().with_directory(dir.clone()),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "write a line\nback 3\n",
        "{stderr}"
    );
    assert_eq!(outcome.exit_code, 159, "{stderr}");
    assert!(stderr.contains("Error 97 running"), "{stderr}");
    assert!(stderr.contains("2 *-* say 'back' result"), "{stderr}");
}

/// A run abandoned at its deadline reached no error, so the failed close does
/// not report one: the run ends as any other run at its deadline does.
#[test]
fn a_run_at_its_deadline_reports_no_close_error() {
    let text = holding_a_replacement("do forever; nop; end");
    let outcome = run_program(
        "<stream close ending>",
        text.into_bytes(),
        Invocation::none().with_deadline(Duration::from_millis(500)),
    );
    assert_eq!(
        outcome.exit_code,
        DEADLINE_EXIT,
        "stderr={:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.stderr, DEADLINE_REPORT);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "write a line\n");
}

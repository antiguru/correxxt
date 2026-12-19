//! `SysSetPriority` changes the niceness of the whole process
//! (`r[util.syssetpriority.deviation.156]`). Linux keeps it per thread and the
//! interpreter does not run on the process's first thread, which `ps` and
//! `/proc/self/stat` report, so each test runs `rexx` as a process of its own:
//! an in-process run can have the interpreter on that first thread.

#![cfg(target_os = "linux")]
#![expect(clippy::disallowed_methods, reason = "this harness runs a real process")]

use std::path::Path;
use std::process::{Command, Stdio};

/// The program's tail: `niceOf()`, the niceness that `/proc/self/stat`
/// reports, its nineteenth field once the program name is skipped.
const NICE_OF: &str = "niceOf: procedure\n\
    \x20 line = linein('/proc/self/stat')\n\
    \x20 parse value substr(line, lastpos(')', line) + 2) with . . . . . . . . . . . . . . . . nice .\n\
    \x20 return nice\n";

/// Runs `source` as `name`'s program and answers its standard output.
fn run(name: &str, source: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("main.rex"), source).expect("the program is writable");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg("main.rex")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("rexx spawns");
    assert_eq!(
        (output.status.code(), output.stderr),
        (Some(0), Vec::new()),
        "the run"
    );
    String::from_utf8(output.stdout).expect("text")
}

/// **A call from the main activity changes the niceness the system reports
/// for the process.**
#[test]
fn a_call_from_the_main_activity_reaches_the_first_thread() {
    let out = run(
        "set_priority_main",
        &format!("call SysSetPriority 1, -19\nsay niceOf()\nexit\n{NICE_OF}"),
    );
    assert_eq!(out, "19\n");
}

/// **A call from a second activity changes it too.**
#[test]
fn a_call_from_a_second_activity_reaches_the_first_thread() {
    let out = run(
        "set_priority_second",
        &format!(
            "m = .t~new~start('q')\nsay m~result\nsay niceOf()\nexit\n{NICE_OF}\
             ::class t\n::method q unguarded\n  return SysSetPriority(1, -19)\n"
        ),
    );
    assert_eq!(out, "0\n19\n");
}

//! A condition thrown in Rexx code that a registered command handler calls
//! back into, and that the handler leaves in place, through the extension in
//! `thrown_command_handler/`, compiled with `c++` against this worktree's
//! `include/` into a directory of this run's own.

#![cfg(target_os = "linux")]
#![expect(
    clippy::disallowed_methods,
    reason = "this harness builds and runs a real extension"
)]

mod watchdog;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use correxxt::{Invocation, Outcome, run_program};

fn worktree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Builds `thrown_command_handler/probe.cpp` into `dir` as `libprobe.so`.
fn build_library(dir: &Path) {
    let api = worktree().join("include");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/thrown_command_handler/probe.cpp");
    let built = Command::new("c++")
        .args(["-shared", "-fPIC", "-O1", "-Wall", "-Werror"])
        .arg(format!("-I{}", api.display()))
        .arg(format!("-I{}", api.join("platform/unix").display()))
        .arg(&source)
        .arg("-o")
        .arg(dir.join("libprobe.so"))
        .status()
        .expect("`c++` runs, which this test needs to build its extension");
    assert!(built.success(), "libprobe.so did not build");
}

/// A fresh directory of this run's own, named for `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("a directory of this run's own");
    dir
}

/// **A thrown condition the handler leaves in place goes on from the
/// command's clause as a thrown one** (`r[instr.throw.propagation]`): past
/// the routine that issued the command, to the CATCH clause of its caller,
/// with `THROWN` `1`. Measured on the oracle with the same program: this
/// stdout, empty stderr, rc 0.
#[test]
fn a_condition_thrown_in_a_command_handlers_callback_travels() {
    let dir = fresh_dir("thrown-command-handler");
    build_library(&dir);
    let program = "call AddProbe\n\
                   .local~probe = .Probe~new\n\
                   do\n\
                   \x20 call sub\n\
                   \x20 say 'not here'\n\
                   catch c = user boom\n\
                   \x20 say 'caught' c~description c~thrown\n\
                   end\n\
                   exit\n\
                   sub:\n\
                   \x20 address probe 'go'\n\
                   \x20 say 'after command rc='rc\n\
                   \x20 return\n\
                   ::routine AddProbe external 'LIBRARY probe AddProbe'\n\
                   ::class Probe\n\
                   ::method run\n\
                   \x20 throw user boom description 'from callback'\n";
    let invocation = Invocation::none()
        .with_directory(dir.clone())
        .with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            dir.as_os_str().as_encoded_bytes().to_vec(),
        )])
        .with_deadline(Duration::from_secs(60));
    let path = dir.join("probe.rex").to_string_lossy().into_owned();
    let outcome: Outcome = run_program(&path, program.as_bytes().to_vec(), invocation);
    assert_eq!(
        (
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
            outcome.exit_code,
        ),
        ("caught from callback 1\n".to_owned(), String::new(), 0)
    );
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

/// Runs `program` as `name` in `dir`, where `libprobe.so` was built.
fn run_in(dir: &Path, name: &str, program: &str) -> Outcome {
    let invocation = Invocation::none()
        .with_directory(dir.to_path_buf())
        .with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            dir.as_os_str().as_encoded_bytes().to_vec(),
        )])
        .with_deadline(Duration::from_secs(60));
    let path = dir.join(name).to_string_lossy().into_owned();
    watchdog::finished(
        run_program(&path, program.as_bytes().to_vec(), invocation),
        &path,
    )
}

/// **A `SYNTAX` or thrown condition the handler leaves in place is raised at
/// the command's clause** (`r[native.calls.throw.handler]`): its `POSITION`
/// is that clause's line, and so is the line the error report names, while
/// the traceback still echoes the clauses the callback ran. Measured on the
/// oracle with the same programs: each trapped run prints the command's line
/// 7 as `POSITION` (and as `SIGL` under SIGNAL ON) and these three traceback
/// lines, and each untrapped report names line 6.
#[test]
fn a_condition_left_by_a_command_handlers_callback_is_raised_at_the_command() {
    let dir = fresh_dir("command-handler-position");
    build_library(&dir);
    let signal_on = |condition: &str, raise: &str| {
        format!(
            "call AddProbe\n\
             .local~probe = .Probe~new\n\
             call sub\n\
             exit\n\
             sub:\n\
             \x20 signal on {condition} name trapped\n\
             \x20 address probe 'go'\n\
             \x20 return\n\
             trapped:\n\
             \x20 c = condition('o')\n\
             \x20 say sigl c~position\n\
             \x20 do l over c~traceback; say l; end\n\
             \x20 return\n\
             ::routine AddProbe external 'LIBRARY probe AddProbe'\n\
             ::class Probe\n\
             ::method run\n\
             \x20 {raise}\n"
        )
    };
    let caught = "call AddProbe\n\
                  .local~probe = .Probe~new\n\
                  call sub\n\
                  exit\n\
                  sub:\n\
                  \x20 do\n\
                  \x20   address probe 'go'\n\
                  \x20   say 'not here'\n\
                  \x20 catch c = user boom\n\
                  \x20   say c~position\n\
                  \x20   do l over c~traceback; say l; end\n\
                  \x20 end\n\
                  \x20 return\n\
                  ::routine AddProbe external 'LIBRARY probe AddProbe'\n\
                  ::class Probe\n\
                  ::method run\n\
                  \x20 throw user boom\n";
    for (program, expected) in [
        (
            signal_on("syntax", "x = 1/0"),
            "7 7\n    17 *-* x = 1/0\n     7 *-*   address probe 'go'\n     3 *-* call sub\n",
        ),
        (
            signal_on("user boom", "throw user boom"),
            "7 7\n    17 *-* throw user boom\n     7 *-*   address probe 'go'\n     3 *-* call sub\n",
        ),
        (
            caught.to_owned(),
            "7\n    17 *-* throw user boom\n     7 *-*     address probe 'go'\n     3 *-* call sub\n",
        ),
    ] {
        let outcome = run_in(&dir, "trapped.rex", &program);
        assert_eq!(
            (
                String::from_utf8_lossy(&outcome.stdout).into_owned(),
                outcome.exit_code
            ),
            (expected.to_owned(), 0),
            "{program}"
        );
    }
    for (raise, report) in [
        ("x = 1/0", "Arithmetic overflow/underflow."),
        ("throw user boom", "Program interrupted."),
    ] {
        let untrapped = format!(
            "call AddProbe\n\
             .local~probe = .Probe~new\n\
             call sub\n\
             exit\n\
             sub:\n\
             \x20 address probe 'go'\n\
             \x20 return\n\
             ::routine AddProbe external 'LIBRARY probe AddProbe'\n\
             ::class Probe\n\
             ::method run\n\
             \x20 {raise}\n"
        );
        let outcome = run_in(&dir, "untrapped.rex", &untrapped);
        let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(
            lines.first().map(|line| line.trim_start()),
            Some(format!("11 *-* {raise}").as_str()),
            "{stderr}"
        );
        let major = lines
            .iter()
            .find(|line| line.starts_with("Error ") && line.contains(" running "))
            .unwrap_or_else(|| panic!("no major line in {stderr}"));
        assert!(
            major.ends_with(&format!("untrapped.rex line 6:  {report}")),
            "{stderr}"
        );
    }
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

/// **A `SYNTAX` condition of a redirecting handler is the one raised**, and not
/// one that a target raised for a line the handler wrote before; the files of
/// the redirection are closed first (`r[instr.address.with.ended]`). Measured
/// on the oracle with the same program: this stdout, empty stderr, rc 0.
#[test]
fn a_redirecting_handlers_error_wins_over_its_targets_and_closes_the_files() {
    let dir = fresh_dir("command-handler-redirect");
    build_library(&dir);
    let program = "call AddProbe\n\
                   signal on syntax\n\
                   target = .refuses~new\n\
                   address writer 'x' with output using (target) error stream 'err.txt'\n\
                   say 'not here'\n\
                   syntax:\n\
                   \x20 say condition('o')~code target~got\n\
                   \x20 address system 'ls -l /proc/$PPID/fd 2>/dev/null | grep -c err.txt' with output stem open.\n\
                   \x20 say open.1\n\
                   ::routine AddProbe external 'LIBRARY probe AddProbe'\n\
                   ::class refuses inherit OutputStream\n\
                   ::attribute got get\n\
                   ::method lineOut\n\
                   \x20 expose got\n\
                   \x20 use arg got\n\
                   \x20 raise syntax 93.900 array('x')\n";
    let outcome = run_in(&dir, "redirect.rex", program);
    assert_eq!(
        (
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
            outcome.exit_code,
        ),
        ("40.1 out\n0\n".to_owned(), String::new(), 0)
    );
    fs::remove_dir_all(&dir).expect("the run's directory is removable");
}

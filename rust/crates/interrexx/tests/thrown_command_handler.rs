//! A condition thrown in Rexx code that a registered command handler calls
//! back into, and that the handler leaves in place, through the extension in
//! `thrown_command_handler/`, compiled with `c++` against this worktree's
//! `include/` into a directory of this run's own.

#![cfg(target_os = "linux")]
#![expect(
    clippy::disallowed_methods,
    reason = "this harness builds and runs a real extension"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use interrexx::{Invocation, Outcome, run_program};

fn worktree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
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

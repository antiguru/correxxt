//! A start whose new activity the host has no memory for raises `SYNTAX 48.1`
//! there, which the program can trap, as ooRexx does where it cannot create
//! the activity's thread (`r[class.message.start.memory]`). The refusal needs
//! a host that refuses, so the run is capped by `ulimit -v`, which an
//! in-process run cannot be.
//!
//! Linux only: macOS refuses `setrlimit(RLIMIT_AS)` below what a process has
//! already reserved, as `buffer_growth_error_exit` says.

#![cfg(target_os = "linux")]
#![expect(clippy::disallowed_methods, reason = "this harness bounds a real run")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The address-space cap, in KiB: room for the interpreter and hundreds of
/// retained buffer reservations, independent of the activity's frame size.
const CAP_KIB: u32 = 1_500_000;

/// A directory of this run's own, holding `program` as `main.rex`.
fn probe(name: &str, program: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("a probe directory of this run's own");
    fs::write(dir.join("main.rex"), program).expect("the program is writable");
    dir
}

/// The capped run's exit code, standard output and standard error.
fn capped_run(dir: &Path) -> (Option<i32>, String, String) {
    let output = Command::new("bash")
        .arg("-c")
        .arg(format!(
            "ulimit -v {CAP_KIB} && exec timeout -s KILL 120 \"$0\" main.rex"
        ))
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("the capped run spawns");
    let _ = fs::remove_dir_all(dir);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// **Starts past what the capped host holds raise 48.1 at the start, which a
/// `SIGNAL ON SYNTAX` trap takes, after many have started.** Retained
/// empty buffer capacity supplies address-space pressure independently of
/// register-frame sizing, without filling the reserved pages.
// spec: class.message.start.memory
#[test]
fn a_start_the_host_has_no_memory_for_raises_48_1() {
    let dir = probe(
        "activity-start",
        "signal on syntax\n\
         ms = .array~new\n\
         buffers = .array~new\n\
         do i = 1 to 3000\n\
           buffers~append(.MutableBuffer~new('', 2097152))\n\
           ms~append(.w~new~start('run'))\n\
         end\n\
         say 'started all'\n\
         exit\n\
         syntax:\n\
         say condition('o')~code (i > 100)\n\
         ::class w\n\
         ::method run\n  call SysSleep 0.3\n",
    );
    assert_eq!(
        capped_run(&dir),
        (Some(0), "48.1 1\n".to_owned(), String::new())
    );
}

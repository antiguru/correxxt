//! `NewBufferString` of a length there is no room for, through the extension in
//! `buffer_string_room/`, compiled with `c++` against this worktree's `include/` into a directory
//! of this run's own.

#![cfg(target_os = "linux")]
#![expect(
    clippy::disallowed_methods,
    reason = "this harness builds and runs a real extension"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use correxxt::{Invocation, run_program};

/// Builds `buffer_string_room/room.cpp` into `dir` as `libroom.so`.
fn build_library(dir: &Path) {
    let api = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../include");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/buffer_string_room/room.cpp");
    let built = Command::new("c++")
        .args(["-shared", "-fPIC", "-O1", "-Wall", "-Werror"])
        .arg(format!("-I{}", api.display()))
        .arg(format!("-I{}", api.join("platform/unix").display()))
        .arg(&source)
        .arg("-o")
        .arg(dir.join("libroom.so"))
        .status()
        .expect("`c++` runs, which this test needs to build its extension");
    assert!(built.success(), "libroom.so did not build");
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

/// Calls `RoomFor(power)` under `invocation`, traps the condition it leaves and answers stdout,
/// stderr and the exit code.
fn room_for(dir: &Path, power: u32, invocation: Invocation) -> (String, String, i32) {
    let program = format!(
        "signal on syntax\nsay 'answered' RoomFor({power})\nexit\n\
         syntax: say 'raised' condition('o')~code\n\
         say 'the routine said' result\n\
         ::requires 'room' LIBRARY\n"
    );
    let invocation = invocation
        .with_directory(dir.to_path_buf())
        .with_environment(vec![(
            b"LD_LIBRARY_PATH".to_vec(),
            dir.as_os_str().as_encoded_bytes().to_vec(),
        )])
        .with_deadline(Duration::from_secs(60));
    let path = dir.join("room.rex").to_string_lossy().into_owned();
    let outcome = run_program(&path, program.into_bytes(), invocation);
    (
        String::from_utf8_lossy(&outcome.stdout).into_owned(),
        String::from_utf8_lossy(&outcome.stderr).into_owned(),
        outcome.exit_code,
    )
}

/// A length the system can't allocate answers null with Error 5 pending, which raises as the
/// routine returns. ooRexx r14385 answers the same for 2 to the 62 and 2 to the 40 bytes, and ends
/// with a segmentation fault for `SIZE_MAX`. 2 to the 62 is asked for on a 64-bit host only, since
/// the library shifts a `size_t` by the power.
// spec: native.calls.raise
#[test]
fn a_buffer_string_there_is_no_room_for_answers_null_and_raises_error_5() {
    let dir = fresh_dir("buffer-string-room");
    build_library(&dir);
    let powers: &[u32] = if cfg!(target_pointer_width = "64") {
        &[62, 64]
    } else {
        &[64]
    };
    for &power in powers {
        assert_eq!(
            room_for(&dir, power, Invocation::none()),
            (
                "raised 5.0\nthe routine said RESULT\n".to_owned(),
                String::new(),
                0
            ),
            "2 to the {power}"
        );
    }
}

/// A length past the heap limit answers null with Error 5 pending as well
/// (`r[env.invocation.heap-limit.raise]`), and one within it a string.
// spec: env.invocation.heap-limit.raise
#[test]
fn a_buffer_string_past_the_heap_limit_answers_null_and_raises_error_5() {
    let dir = fresh_dir("buffer-string-limit");
    build_library(&dir);
    let limit = || Invocation::none().with_heap_limit(64 << 20);
    assert_eq!(
        room_for(&dir, 27, limit()).0,
        "raised 5.0\nthe routine said RESULT\n"
    );
    assert_eq!(room_for(&dir, 20, limit()).0, "answered made, pending 0\n");
}

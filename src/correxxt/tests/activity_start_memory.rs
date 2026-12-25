//! Started activities cost little resident memory: each one's frame block is
//! reserved, and only the pages its frames touch take memory. The check of
//! room at each start allocates and frees a probe, and on glibc a freed
//! mapped block no larger than its highest dynamic `mmap` threshold raises the
//! threshold, so a probe that size moves later frame blocks onto the heap,
//! where every page of them is cleared and so resident.
//!
//! Linux with glibc only: the resident size is read from `/proc`, and the
//! threshold is glibc's.

#![cfg(all(target_os = "linux", target_env = "gnu", target_pointer_width = "64"))]
#![expect(clippy::disallowed_methods, reason = "this harness bounds a real run")]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// How many activities the program starts.
const ACTIVITIES: u64 = 300;

/// The most resident memory each started activity may add, in KiB: a quarter
/// of its 1 MiB frame block, where one activity takes some tens of KiB.
const MOST_PER_ACTIVITY_KIB: u64 = 256;

/// **300 started activities add far less than 1 MiB each to the resident
/// size.** With a 16 MiB probe at each start, each one adds its whole frame
/// block, about 1 MiB.
#[test]
fn started_activities_cost_little_resident_memory() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "activity-start-memory-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("a directory of this run's own");
    fs::write(
        dir.join("main.rex"),
        format!(
            "'grep VmRSS /proc/$PPID/status'\n\
             ms = .array~new\n\
             do i = 1 to {ACTIVITIES}; ms~append(.w~new~start('run')); end\n\
             'grep VmRSS /proc/$PPID/status'\n\
             ::class w\n\
             ::method run\n  call SysSleep 1\n"
        ),
    )
    .expect("the program is writable");
    let output = Command::new("timeout")
        .args(["-s", "KILL", "120", env!("CARGO_BIN_EXE_rexx"), "main.rex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("the run spawns");
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    let resident: Vec<u64> = stdout
        .lines()
        .map(|line| {
            line.split_whitespace()
                .nth(1)
                .and_then(|kib| kib.parse().ok())
                .unwrap_or_else(|| panic!("a resident size in KiB: {line:?}"))
        })
        .collect();
    let [before, after] = resident[..] else {
        panic!("two resident sizes: {stdout:?}");
    };
    let added = after.saturating_sub(before);
    assert!(
        added < ACTIVITIES * MOST_PER_ACTIVITY_KIB,
        "{ACTIVITIES} activities added {added} KiB of resident memory"
    );
}

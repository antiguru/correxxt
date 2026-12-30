//! A directory of a test's own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Makes an empty directory under Cargo's directory for this target's tests that no other test
/// uses, and answers its path. The path begins with `name`. A program needs one because an
/// unresolved Rexx name searches the current directory for an external routine, so another
/// program's file there can run in its place.
///
/// The process ID and a count name the directory, not a clock: tests of one process that start
/// together can read the same time. `create_dir` refuses a name that is taken, as by the
/// directory that a killed run left behind, and the next count is tried.
pub fn fresh(name: &str) -> PathBuf {
    static MADE: AtomicUsize = AtomicUsize::new(0);
    // Cargo makes the directory as it builds the tests, and CI runs them from an archive that
    // leaves it out.
    let parent = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(parent)
        .unwrap_or_else(|error| panic!("cannot create {}: {error}", parent.display()));
    loop {
        let count = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!("{name}-{}-{count}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => panic!("cannot create {}: {error}", dir.display()),
        }
    }
}

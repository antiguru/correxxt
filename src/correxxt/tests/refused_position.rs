//! A position the system refuses for a file, one past the largest file its
//! file system can hold (Deviation 255). ext4 holds a little under 16 TiB, so
//! the tests position at 2**44 + 1 in a file under `CARGO_TARGET_TMPDIR`.
//! Where that file system takes the position, as XFS or tmpfs do, the tests
//! fail naming the reason; they do not skip (`docs/developing.md`).

#![cfg(target_os = "linux")]

use std::io::{Seek as _, SeekFrom};
use std::path::PathBuf;

use correxxt::{Invocation, run_program};

/// Character 2**44 + 1, at byte offset 2**44.
const POSITION: u64 = (1 << 44) + 1;

/// A directory of its own holding `f`, three characters long, on a file
/// system that refuses [`POSITION`].
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let file = dir.join("f");
    std::fs::write(&file, b"abc").expect("the file");
    let taken = std::fs::File::open(&file)
        .expect("the file opens")
        .seek(SeekFrom::Start(POSITION - 1));
    assert!(
        taken.is_err(),
        "the file system under {} takes byte offset {}, so no position past its largest file \
         can be tested here: run the test where that directory is on ext4",
        dir.display(),
        POSITION - 1
    );
    dir
}

fn run(dir: &PathBuf, program: &str) -> String {
    let outcome = run_program(
        dir.join("p.rex").to_str().expect("a UTF-8 path"),
        program
            .replace("POSITION", &POSITION.to_string())
            .into_bytes(),
        Invocation::none().with_directory(dir.clone()),
    );
    let _ = std::fs::remove_dir_all(dir);
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// `SEEK` answers 0, leaves the state `ERROR` with the system's reason and
/// both positions where they were, and raises `NOTREADY`. The stream reads and
/// seeks as before.
// spec: bif.stream.deviation.255
#[test]
fn a_seek_the_system_refuses_answers_0_and_moves_nothing() {
    let dir = scratch("refused_seek");
    let stdout = run(
        &dir,
        "n = 0\n\
         call on notready name nr\n\
         say stream('f', 'c', 'open both') stream('f', 'c', 'seek 2')\n\
         r = stream('f', 'c', 'seek POSITION read')\n\
         say r stream('f', 'd') n\n\
         say stream('f', 'c', 'query position read') stream('f', 'c', 'query position write')\n\
         r = stream('f', 'c', 'seek POSITION write')\n\
         say r stream('f', 'd') n\n\
         say charin('f') stream('f', 'd') stream('f', 'c', 'seek 1') n\n\
         exit\n\
         nr: n = n + 1\n\
         return\n",
    );
    assert_eq!(
        stdout,
        "READY: 2\n\
         0 ERROR:22 Invalid argument 1\n\
         2 2\n\
         0 ERROR:22 Invalid argument 2\n\
         b READY: 1 2\n"
    );
}

/// A `CHAROUT` from a start the system refuses writes nothing and fails as a
/// write does: it answers the count of characters not written, leaves the
/// state `ERROR` and raises `NOTREADY`. The bytes are not held for a later
/// flush that would lose them.
// spec: bif.stream.deviation.255
#[test]
fn a_charout_from_a_start_the_system_refuses_writes_nothing() {
    let dir = scratch("refused_charout");
    let stdout = run(
        &dir,
        "n = 0\n\
         call on notready name nr\n\
         say charout('f', 'xy', POSITION) stream('f', 'd')\n\
         say n stream('f', 'c', 'query position write')\n\
         say stream('f', 'c', 'close') n stream('f', 'c', 'query size')\n\
         exit\n\
         nr: n = n + 1\n\
         return\n",
    );
    assert_eq!(stdout, "2 ERROR:22 Invalid argument\n1 4\nREADY: 1 3\n");
}

//! An `OPEN` for reading of a FIFO that waits for a writer, run as a process of
//! its own: under a parent that ignores the signal the interpreter breaks the
//! system's open off with, and against another activity's `CLOSE` of the same
//! stream object.

#![cfg(unix)]

#[path = "support/bounded.rs"]
mod bounded;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bounded::Owned;

/// How long a program gets to end.
const BOUND: Duration = Duration::from_secs(60);

/// The signal the interpreter breaks a FIFO's open off with, as `bash`'s
/// `trap` names it.
#[cfg(target_os = "linux")]
const BREAK_SIGNAL: &str = "RTMIN+3";
#[cfg(not(target_os = "linux"))]
const BREAK_SIGNAL: &str = "URG";

/// A fresh directory for the test `name`, holding the FIFO `f` and `p.rex`
/// with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "a FIFO");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// The standard output of `p.rex` in `dir`, run by `bash` with `prefix`
/// before it execs `rexx`, after checking that it ended on its own and
/// successfully.
fn output(dir: &Path, prefix: &str) -> String {
    let child = Owned::new(
        Command::new("bash")
            .arg("-c")
            .arg(format!("{prefix} exec \"$0\" p.rex"))
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let output = child.output_within(BOUND, "rexx");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// **A halt the signal cannot serve leaves the `OPEN` waiting for a writer,
/// as ooRexx's does, and the other activities run meanwhile.** The process
/// starts with the signal ignored, so the signal never breaks the open off:
/// the `OPEN` answers `READY:` once the writer has come, and the halt is
/// raised after it. The writer is the program's own main activity, which
/// sleeps after the halt so that the halted activity runs first. Before, the
/// halt waited for the signal with the run held, so the writer never came and
/// the program never ended.
// spec: bif.stream.deviation.280
#[test]
fn a_halt_the_signal_cannot_serve_waits_for_the_writer() {
    let dir = fixture(
        "fifo-open-halt-ignored",
        "s = .stream~new('f')\n\
         .environment~s = s\n\
         r = .rd~new~start('go')\n\
         call syssleep 0.3\n\
         r~halt\n\
         call syssleep 0.2\n\
         say 'the program runs on'\n\
         call lineout 'f', 'a line'\n\
         call lineout 'f'\n\
         say r~result\n\
         ::class rd\n\
         ::method go\n\
         \x20 signal on halt\n\
         \x20 answer = .s~open('read')\n\
         \x20 return 'not halted' answer\n\
         halt:\n\
         \x20 return 'halted:' .s~description .s~linein\n",
    );
    assert_eq!(
        output(&dir, &format!("trap '' {BREAK_SIGNAL};")),
        "the program runs on\nhalted: READY: a line\n"
    );
}

/// **Another activity's `CLOSE` of the stream object waits for the `OPEN`, and
/// the stream ends closed**, as on ooRexx: the `CLOSE` answers `READY:` once
/// the writer has come and the `OPEN` has answered.
// spec: bif.stream.open.fifo
#[test]
fn a_close_from_another_activity_waits_for_the_open() {
    let dir = fixture(
        "fifo-open-close",
        "s = .stream~new('f')\n\
         .environment~s = s\n\
         r = .rd~new~start('go')\n\
         call syssleep 0.3\n\
         address system '(sleep 1; echo a line > f) &'\n\
         say 'close:' s~close\n\
         say 'reader:' r~result\n\
         say 'state:' s~state\n\
         ::class rd\n\
         ::method go\n\
         \x20 return .s~open('read')\n",
    );
    assert_eq!(
        output(&dir, ""),
        "close: READY:\nreader: READY:\nstate: UNKNOWN\n"
    );
}

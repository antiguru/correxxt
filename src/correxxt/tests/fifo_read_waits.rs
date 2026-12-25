//! A read of a FIFO that waits for data, run as a process of its own: the
//! other activities run meanwhile, another activity's `CLOSE` of the same
//! stream object waits for the read, and a line that comes in pieces is read
//! whole, by the `LINEIN` function as by the stream object's method.

#![cfg(unix)]

#[path = "support/bounded.rs"]
mod bounded;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bounded::Owned;

/// How long a program gets to end.
const BOUND: Duration = Duration::from_secs(60);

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

/// The standard output of `p.rex` in `dir`, after checking that it ended on
/// its own and successfully.
fn output(dir: &Path) -> String {
    let child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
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

/// **A line that comes in two pieces is read whole, and the main activity
/// runs while the reader waits for each**, by the `LINEIN` function, whose
/// read waits inside the call, and by the stream object's method. The FIFO is
/// opened by the read itself, which needs no writer to open it.
// spec: bif.linein.transient
#[test]
fn a_line_in_pieces_is_read_whole_while_the_others_run() {
    for (name, read) in [
        ("function", "linein(.f)"),
        ("method", ".stream~new(.f)~linein"),
    ] {
        let dir = fixture(
            &format!("fifo-read-pieces-{name}"),
            &format!(
                ".environment~f = 'f'\n\
                 address system '(printf \"a li\"; sleep 0.5; printf \"ne\\\\n\"; sleep 0.3) > f &'\n\
                 r = .rd~new~start('go')\n\
                 do i = 1 to 4; call syssleep 0.2; say 'tick' i; end\n\
                 say 'reader:' r~result\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 return {read}\n"
            ),
        );
        assert_eq!(
            output(&dir),
            "tick 1\ntick 2\ntick 3\ntick 4\nreader: a line\n",
            "{name}"
        );
    }
}

/// **Another activity's `CLOSE` of the stream object waits for the read, and
/// the reader gets its line**, as on ooRexx: the `CLOSE` answers `READY:`
/// once the line has come and the read has answered.
// spec: bif.linein.transient
#[test]
fn a_close_from_another_activity_waits_for_the_read() {
    let dir = fixture(
        "fifo-read-close",
        "s = .stream~new('f')\n\
         .environment~s = s\n\
         address system '(sleep 1.8; echo a line; sleep 0.5) > f &'\n\
         r = .rd~new~start('go')\n\
         call syssleep 1\n\
         say 'close:' s~close\n\
         say 'reader:' r~result\n\
         say 'state:' s~state\n\
         ::class rd\n\
         ::method go\n\
         \x20 say 'open:' .s~open('read')\n\
         \x20 return .s~linein\n",
    );
    assert_eq!(
        output(&dir),
        "open: READY:\nclose: READY:\nreader: a line\nstate: UNKNOWN\n"
    );
}

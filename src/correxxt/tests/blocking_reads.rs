//! A read that blocks holds every activity (Deviations 13 and 16). Each test
//! runs `rexx` as a process of its own, starts an activity that counts about
//! a hundred times a second, and has its main activity read a line that this
//! test writes a second later. The program prints the line, how far the count
//! went during the read and whether the read waited.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "the line is written a real second after the program starts reading"
)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The program, with `read` as the clause that reads the line into `line`.
fn program(read: &str) -> String {
    format!(
        ".local~n = 0\n\
         .local~stop = 0\n\
         .counter~new~start('run')\n\
         do while .local~n = 0; call syssleep 0.01; end\n\
         a = .local~n\n\
         call time 'R'\n\
         {read}\n\
         e = time('E')\n\
         b = .local~n\n\
         .local~stop = 1\n\
         say '['line']' (b - a) (e > 0.5)\n\
         exit\n\
         ::class counter\n\
         ::method run\n\
         \x20 do until .local~stop = 1\n\
         \x20   .local~n = .local~n + 1\n\
         \x20   call syssleep 0.01\n\
         \x20 end\n"
    )
}

/// A fresh directory for the test `name`, holding `p.rex` with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// How far the count went during the read, from the program's output, after
/// checking the line it read and that the read waited.
fn counted(output: &std::process::Output) -> u64 {
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    let rest = stdout
        .strip_prefix("[hello] ")
        .and_then(|rest| rest.strip_suffix(" 1\n"))
        .unwrap_or_else(|| panic!("unexpected output {stdout:?}"));
    rest.parse().expect("a count")
}

/// While the main activity reads the default input stream, the counting
/// activity does not run. The oracle counts about 95 during the read.
// spec: conc.activities.deviation.13
#[test]
fn reading_the_default_input_stream_holds_every_activity() {
    let dir = fixture("blocking-read-stdin", &program("parse pull line"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg("p.rex")
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    let mut stdin = child.stdin.take().expect("a piped stdin");
    std::thread::sleep(Duration::from_secs(1));
    stdin.write_all(b"hello\n").expect("the line written");
    drop(stdin);
    let output = child.wait_with_output().expect("rexx ends");
    let _ = std::fs::remove_dir_all(&dir);
    let count = counted(&output);
    assert!(count < 10, "the count went {count} during the read");
}

/// While the main activity's LINEIN waits on a FIFO, the counting activity
/// does not run. The oracle counts about 95 during the read.
// spec: conc.activities.deviation.16
#[test]
fn a_blocked_stream_builtin_holds_every_activity() {
    let dir = fixture("blocking-read-fifo", &program("line = linein('f')"));
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let fifo = dir.join("f");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        // Opening for writing waits until the program opens the FIFO to read.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&fifo)
            .expect("the FIFO opened to write");
        file.write_all(b"hello\n").expect("the line written");
    });
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg("p.rex")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("rexx runs");
    writer.join().expect("the writer ends");
    let _ = std::fs::remove_dir_all(&dir);
    let count = counted(&output);
    assert!(count < 10, "the count went {count} during the read");
}

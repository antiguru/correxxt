//! CHARIN with a count on a standard input that is a pipe waits until the
//! count has come or the input ends (`r[bif.charin.transient]`). Each test
//! runs `rexx` as a process of its own, with a writer on its standard input
//! that sends its parts with pauses between them, or all at once.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "the writer pauses for real between the parts it sends"
)]

#[path = "support/bounded.rs"]
mod bounded;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bounded::Owned;

/// How long `rexx` gets to end.
const BOUND: Duration = Duration::from_secs(60);

/// The pause after each part the writer sends.
const PAUSE: Duration = Duration::from_millis(300);

/// A fresh directory for the test `name`, holding `p.rex` with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// Starts `rexx` on the fixture in `dir` with a pipe for its standard input.
fn started(dir: &Path) -> Owned {
    Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(dir.join("p.rex"))
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    )
}

/// What the program prints when a writer sends `parts` with a pause after
/// each and then closes the pipe.
fn printed(name: &str, source: &str, parts: &[&[u8]]) -> String {
    let dir = fixture(name, source);
    let mut child = started(&dir);
    let mut stdin = child.child().stdin.take().expect("a piped stdin");
    let parts: Vec<Vec<u8>> = parts.iter().map(|part| part.to_vec()).collect();
    let writer = std::thread::spawn(move || {
        for part in parts {
            if stdin.write_all(&part).and_then(|()| stdin.flush()).is_err() {
                return;
            }
            std::thread::sleep(PAUSE);
        }
    });
    let output = child.output_within(BOUND, "rexx");
    writer.join().expect("the writer ends");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// A count waits for parts that come later, and one past the end answers
/// what came, with NOTREADY. The oracle prints the same.
// spec: bif.charin.transient
#[test]
fn a_count_waits_for_the_parts_that_come_later() {
    let source = "call on notready name nr\n\
                  say charin(,,8) stream('stdin')\n\
                  say charin(,,1) stream('stdin')\n\
                  say '['charin(,,5)']' stream('stdin', 'd')\n\
                  exit\n\
                  nr: say 'notready'; return\n";
    assert_eq!(
        printed("stdin-charin-parts", source, &[b"abc", b"def", b"ghi"]),
        "abcdefgh READY\ni READY\n[] NOTREADY:EOF\nnotready\n"
    );
}

/// The same reads through `.stdin`, `.input` and `stdin`, the last with
/// what came before the end, and through `HANDLE:0`. The oracle prints the
/// same.
// spec: bif.charin.transient
#[test]
fn every_name_of_the_standard_input_waits_for_the_count() {
    let source = "call on notready name nr\n\
                  say .stdin~charIn(,4) .input~charIn(,3) charin(,,3) stream('stdin')\n\
                  exit\n\
                  nr: say 'notready'; return\n";
    assert_eq!(
        printed("stdin-charin-names", source, &[b"ab", b"cdef", b"ghi"]),
        "abcd efg hi NOTREADY\nnotready\n"
    );
    let source = "say charin('HANDLE:0',,4) charin('HANDLE:0',,4) stream('HANDLE:0')\n";
    assert_eq!(
        printed("stdin-charin-handle", source, &[b"ab", b"cdef", b"ghi"]),
        "abcd efgh READY\n"
    );
}

/// A writer that sends more than one read of the pipe holds, all at once:
/// the count is answered whole. The oracle prints the same.
// spec: bif.charin.transient
#[test]
fn a_large_count_is_answered_whole() {
    let source = "call on notready name nr\n\
                  say charin(,,1000000)~length stream('stdin')\n\
                  exit\n\
                  nr: say 'notready'; return\n";
    let data = vec![b'x'; 960_000];
    assert_eq!(
        printed("stdin-charin-large", source, &[&data]),
        "960000 NOTREADY\nnotready\n"
    );
}

/// A HALT that a signal asks for ends the wait as a read that fails: the
/// state is `ERROR` and what had come is dropped. The oracle prints the same.
/// A count beyond what memory holds answers what came before the end, as it
/// does on a file, rather than ending the interpreter.
// spec: bif.charin.transient
#[test]
fn a_count_beyond_memory_answers_what_came() {
    let source = "call on notready name nr\n\
                  say charin(,,99999999999) stream('stdin', 'd')\n\
                  say .stdin~charIn(, 99999999999)~length\n\
                  exit\n\
                  nr: say 'notready'; return\n";
    assert_eq!(
        printed("stdin-charin-beyond-memory", source, &[b"hel", b"lo"]),
        "hello NOTREADY:EOF\nnotready\n0\nnotready\n"
    );
}

/// A halt ends a CHARIN's wait on the standard input as a failed read, and
/// the characters it had taken stay for the next read, which returns them
/// first; ooRexx loses them, so that its next read answers `def`
/// (Deviation 10).
// spec: bif.charin.transient
#[test]
fn a_halt_ends_the_wait_as_a_failed_read() {
    let source = "signal on halt name h\n\
                  call on notready name nr\n\
                  call lineout 'reading', 'x'; call lineout 'reading'\n\
                  x = 'unset'\n\
                  x = charin(,,8)\n\
                  say 'no halt' x\n\
                  exit\n\
                  h: say 'halt' x stream('stdin', 'd')~left(7)\n\
                  say charin(,,3) stream('stdin')\n\
                  exit\n\
                  nr: say 'notready'; return\n";
    let dir = fixture("stdin-charin-halt", source);
    let mut child = started(&dir);
    let mut stdin = child.child().stdin.take().expect("a piped stdin");
    stdin.write_all(b"abc").expect("the first part written");
    stdin.flush().expect("the first part sent");
    let marker = dir.join("reading");
    while std::fs::read(&marker).map_or(true, |text| text.is_empty()) {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(PAUSE);
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("the child's pid");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    std::thread::sleep(PAUSE);
    // The pipe may be closed by now if the program ended; the output tells.
    let _ = stdin.write_all(b"defghi");
    drop(stdin);
    let output = child.output_within(BOUND, "rexx");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt unset ERROR:4\nnotready\nabc READY\n"
    );
}

/// A `SIGNAL ON NOTREADY` takes the NOTREADY of a LINEIN that a halt ended,
/// through `.INPUT` too, and the HALT comes in the first clause it reaches:
/// with no HALT trap the program ends there with `Error 4.1`, before the
/// handler says its line, as in ooRexx.
// spec: bif.linein.stdin.halt
#[test]
fn a_signal_on_notready_comes_before_the_halt_of_a_linein() {
    for (name, read) in [
        ("function", "r = linein()"),
        ("method", "r = .input~linein"),
    ] {
        let source = format!(
            "signal on notready name nr\n\
             call lineout 'reading', 'x'; call lineout 'reading'\n\
             {read}\n\
             say 'no halt'\n\
             exit\n\
             nr: say 'notready'\n\
             exit\n"
        );
        let dir = fixture(&format!("stdin-linein-halt-signal-{name}"), &source);
        let mut child = started(&dir);
        let stdin = child.child().stdin.take().expect("a piped stdin");
        reached(&dir, "reading");
        let pid = i32::try_from(child.child().id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .expect("the child's pid");
        rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
        let output = child.output_within(BOUND, "rexx");
        drop(stdin);
        let _ = std::fs::remove_dir_all(&dir);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).as_ref()
            ),
            (Some(252), ""),
            "{name}: {stderr}"
        );
        assert!(
            stderr.contains("line 6:") && stderr.contains("Error 4.1:"),
            "{name}: {stderr}"
        );
    }
}

/// Waits until the program has written `name` in `dir`, which it does just
/// before a read that is to wait.
fn reached(dir: &Path, name: &str) {
    let marker = dir.join(name);
    while std::fs::read(&marker).map_or(true, |text| text.is_empty()) {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(PAUSE);
}

/// After a halt ended a CHARIN's wait, a LINEIN reads first what the CHARIN
/// had taken, and the earlier halted LINEIN before it, and then the line that
/// comes later, whole. ooRexx drops what the CHARIN had taken, so that its
/// LINEIN reads `ab` (Deviation 10).
// spec: bif.charin.transient bif.linein.stdin.halt
#[test]
fn a_line_after_a_halted_count_is_read_whole() {
    let source = "call on halt name h\n\
                  call lineout 'line', 'x'; call lineout 'line'\n\
                  say 'L1 <'linein()'>'\n\
                  call lineout 'count', 'x'; call lineout 'count'\n\
                  say 'C1 <'charin(,,10)'>'\n\
                  say 'L2 <'linein()'>'\n\
                  say 'L3 <'linein()'>'\n\
                  exit\n\
                  h: say 'halt at' sigl\n\
                  return\n";
    let dir = fixture("stdin-charin-halt-line", source);
    let mut child = started(&dir);
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("the child's pid");
    let mut stdin = child.child().stdin.take().expect("a piped stdin");
    stdin.write_all(b"abc").expect("the first part written");
    stdin.flush().expect("the first part sent");
    reached(&dir, "line");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    reached(&dir, "count");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    std::thread::sleep(PAUSE);
    // The pipe may be closed by now if the program ended; the output tells.
    let _ = stdin.write_all(b"ab\ncd\n");
    drop(stdin);
    let output = child.output_within(BOUND, "rexx");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "L1 <>\nhalt at 3\nC1 <>\nhalt at 5\nL2 <abcab>\nL3 <cd>\n"
    );
}

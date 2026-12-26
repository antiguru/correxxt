//! CHARS and LINES of a pipe or a FIFO wait for a character, or for the end of
//! the input (`r[bif.chars.transient]`). Each test runs `rexx` as a process of
//! its own and writes to the stream it reads a real moment after the program
//! starts to wait.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "the writer writes a real moment after the program starts waiting"
)]

#[path = "support/bounded.rs"]
mod bounded;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bounded::Owned;

/// How long `rexx` gets to reach its wait, and then to end after it.
const BOUND: Duration = Duration::from_secs(60);

/// How long the test lets the program wait before it writes, closes or
/// signals: long enough that the program's `time('E')` tells a wait apart
/// from an answer at once.
const PAUSE: Duration = Duration::from_millis(500);

/// A fresh directory for the test `name`, holding `p.rex` with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// Waits until the program has written the file `name` in `dir`, failing the
/// test if `child` ends first or `BOUND` passes.
fn await_marker(child: &mut Owned, dir: &Path, name: &str) {
    let marker = dir.join(name);
    let deadline = Instant::now() + BOUND;
    while std::fs::read(&marker).map_or(true, |text| text.is_empty()) {
        assert!(Instant::now() < deadline, "rexx never wrote {name}");
        assert!(
            child
                .child()
                .try_wait()
                .expect("the child's state")
                .is_none(),
            "rexx ended before it wrote {name}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Starts `rexx` on `p.rex` in `dir` with the read end of a pipe as its
/// descriptor 3 and `/dev/null` as its standard input, and answers it with the
/// pipe's write end, once the program has written the file `waiting`.
fn started_on_a_pipe(dir: &Path) -> (Owned, std::process::ChildStdin) {
    let mut child = Owned::new(
        Command::new("sh")
            .args(["-c", r#"exec "$0" p.rex 3<&0 0</dev/null"#])
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let writer = child.child().stdin.take().expect("a piped stdin");
    await_marker(&mut child, dir, "waiting");
    (child, writer)
}

/// The program's output, after checking that it ended with status 0 and wrote
/// nothing to its standard error.
fn finished(child: Owned) -> String {
    let output = child.output_within(BOUND, "rexx");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// The program that waits: it writes `waiting`, asks `count` of the pipe it
/// has as `HANDLE:3`, and says the answer, whether the call waited, and what
/// the reads that follow find.
fn pipe_program(count: &str) -> String {
    format!(
        "h = 'HANDLE:3'\n\
         call lineout 'waiting', 'x'; call lineout 'waiting'\n\
         call time 'R'\n\
         n = {count}\n\
         e = time('E')\n\
         say n (e > 0.3) '[' || charin(h) || charin(h) || ']' chars(h)\n"
    )
}

/// CHARS, and LINES with each option, of a pipe that is empty when asked wait
/// for the character a writer sends later, and the reads then find it.
#[test]
fn a_count_of_a_pipe_waits_for_its_first_character() {
    for count in ["chars(h)", "lines(h)", "lines(h, 'N')", "lines(h, 'C')"] {
        let dir = fixture("transient-counts-data", &pipe_program(count));
        let (child, mut writer) = started_on_a_pipe(&dir);
        std::thread::sleep(PAUSE);
        writer.write_all(b"ab").expect("the data written");
        drop(writer);
        let stdout = finished(child);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(stdout, "1 1 [ab] 0\n", "{count}");
    }
}

/// CHARS of a pipe whose writer closes it without writing waits for that end,
/// and answers 0.
#[test]
fn a_count_of_a_pipe_waits_for_the_end_of_its_input() {
    let dir = fixture("transient-counts-end", &pipe_program("chars(h)"));
    let (child, writer) = started_on_a_pipe(&dir);
    std::thread::sleep(PAUSE);
    drop(writer);
    let stdout = finished(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(stdout, "0 1 [] 0\n");
}

/// A SIGINT ends a CHARS that waits on a FIFO: CHARS answers 0 and the HALT is
/// taken at the end of that clause. CHARS and LINES then answer 0 without
/// waiting, until a read of the stream, after which CHARS waits again.
// spec: bif.chars.transient
#[test]
fn a_halt_ends_the_wait_of_a_count() {
    let dir = fixture(
        "transient-counts-halt",
        "f = 'f'\n\
         signal on halt name h\n\
         call lineout 'waiting', 'x'; call lineout 'waiting'\n\
         c = 'unset'\n\
         c = chars(f)\n\
         say 'after' c\n\
         exit\n\
         h:\n\
         say 'halted' c sigl\n\
         say 'again' chars(f) lines(f) lines(f, 'C')\n\
         call lineout 'halted', 'x'; call lineout 'halted'\n\
         say 'read' charin(f) chars(f) charin(f)\n\
         call stream f, 'c', 'close'\n",
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    await_marker(&mut child, &dir, "waiting");
    std::thread::sleep(PAUSE);
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("a pid");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    await_marker(&mut child, &dir, "halted");
    // The program holds the FIFO open for reading, so this open does not wait.
    let mut fifo = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("f"))
        .expect("the FIFO opened to write");
    fifo.write_all(b"xy").expect("the data written");
    drop(fifo);
    let stdout = finished(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(stdout, "halted 0 5\nagain 0 0 0\nread x 1 y\n");
}

/// A SIGINT ends a CHARIN that waits on a FIFO as a read that fails: CHARIN answers the null
/// string, also when some of the characters it asked for had come, leaves `ERROR:4`, raises
/// NOTREADY, and the HALT is taken at the end of that clause, before the clause after it, with or
/// without a NOTREADY trap, as in ooRexx. A later read gets the characters that had come and then
/// what was written after (Deviation 10); ooRexx loses those that had come.
// spec: bif.charin.transient
#[test]
fn a_halt_ends_the_wait_of_a_read() {
    for (before, trap) in [("", "1"), ("ab", "1"), ("ab", "0")] {
        let dir = fixture(
            "transient-read-halt",
            "f = 'f'\n\
             n = 0\n\
             parse arg trap count\n\
             if trap then call on notready name nr\n\
             signal on halt name h\n\
             call lineout 'waiting', 'x'; call lineout 'waiting'\n\
             c = 'unset'\n\
             c = charin(f, , 3)\n\
             say 'after' c\n\
             exit\n\
             h:\n\
             say 'halted [' || c || ']' sigl stream(f, 'd') n\n\
             call lineout 'halted', 'x'; call lineout 'halted'\n\
             say 'read' charin(f, , count)\n\
             call stream f, 'c', 'close'\n\
             exit\n\
             nr: n = n + 1; return\n",
        );
        let made = Command::new("mkfifo")
            .arg(dir.join("f"))
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "mkfifo failed");
        let mut child = Owned::new(
            Command::new(env!("CARGO_BIN_EXE_rexx"))
                .args(["p.rex", trap, &(before.len() + 1).to_string()])
                .current_dir(&dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("rexx starts"),
        );
        await_marker(&mut child, &dir, "waiting");
        // The program holds the FIFO open for reading, so this open does not wait.
        let mut fifo = std::fs::OpenOptions::new()
            .write(true)
            .open(dir.join("f"))
            .expect("the FIFO opened to write");
        fifo.write_all(before.as_bytes())
            .expect("the first data written");
        std::thread::sleep(PAUSE);
        let pid = i32::try_from(child.child().id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .expect("a pid");
        rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
        await_marker(&mut child, &dir, "halted");
        fifo.write_all(b"z").expect("the later data written");
        drop(fifo);
        let stdout = finished(child);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            stdout,
            format!("halted [] 8 ERROR:4 Interrupted system call {trap}\nread {before}z\n"),
            "{before:?} before the signal, NOTREADY trapped: {trap}"
        );
    }
}

/// A SIGINT ends a LINEIN that waits for a line of a FIFO as a read that fails: LINEIN answers
/// the null string, leaves `ERROR:4`, raises NOTREADY, and the HALT is taken at the end of that
/// clause. The part of the line that had come is kept: CHARS and LINES count it, and the next
/// LINEIN returns it with the rest of the line (Deviation 10).
// spec: bif.linein.transient
#[test]
fn a_halt_ends_the_wait_of_a_line_and_keeps_its_part() {
    halt_a_line_wait("transient-line-halt", "call on notready name nr", 1);
}

/// The same halted LINEIN with no NOTREADY trap: the HALT is still taken in the clause of the
/// LINEIN, not after a later read.
// spec: bif.linein.transient
#[test]
fn a_halt_ends_the_wait_of_a_line_with_no_notready_trap() {
    halt_a_line_wait("transient-line-halt-untrapped", "nop", 0);
}

fn halt_a_line_wait(name: &str, trap: &str, raised: u32) {
    let dir = fixture(
        name,
        &format!(
            "f = 'f'\n\
         n = 0\n\
         {trap}\n\
         signal on halt name h\n\
         call lineout 'waiting', 'x'; call lineout 'waiting'\n\
         c = 'unset'\n\
         c = linein(f)\n\
         say 'after' c\n\
         exit\n\
         h:\n\
         say 'halted [' || c || ']' sigl stream(f, 'd') n chars(f) lines(f)\n\
         call lineout 'halted', 'x'; call lineout 'halted'\n\
         say 'next [' || linein(f) || ']' stream(f, 'd')\n\
         call stream f, 'c', 'close'\n\
         exit\n\
         nr: n = n + 1; return\n"
        ),
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    await_marker(&mut child, &dir, "waiting");
    // The program holds the FIFO open for reading, so this open does not wait.
    let mut fifo = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("f"))
        .expect("the FIFO opened to write");
    fifo.write_all(b"ab").expect("the first data written");
    std::thread::sleep(PAUSE);
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("a pid");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    await_marker(&mut child, &dir, "halted");
    fifo.write_all(b"c\n")
        .expect("the rest of the line written");
    drop(fifo);
    let stdout = finished(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        stdout,
        format!("halted [] 7 ERROR:4 Interrupted system call {raised} 1 1\nnext [abc] READY:\n")
    );
}

/// The part of a line a halted LINEIN kept outlasts a second halted read: a CHARIN that takes it
/// and then waits for more, which a second SIGINT ends, keeps it again, and the next LINEIN
/// returns it with the rest of the line.
// spec: bif.linein.transient
#[test]
fn a_kept_part_of_a_line_outlasts_a_second_halted_read() {
    let dir = fixture(
        "transient-line-halt-twice",
        "f = 'f'\n\
         signal on halt name h1\n\
         call lineout 'waiting', 'x'; call lineout 'waiting'\n\
         c = linein(f)\n\
         exit\n\
         h1:\n\
         signal on halt name h2\n\
         call lineout 'halted', 'x'; call lineout 'halted'\n\
         d = 'unset'\n\
         d = charin(f, , 5)\n\
         exit\n\
         h2:\n\
         say 'second [' || d || ']' stream(f, 'd') chars(f)\n\
         call lineout 'again', 'x'; call lineout 'again'\n\
         say 'next [' || linein(f) || ']'\n\
         call stream f, 'c', 'close'\n\
         exit\n",
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    await_marker(&mut child, &dir, "waiting");
    // The program holds the FIFO open for reading, so this open does not wait.
    let mut fifo = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("f"))
        .expect("the FIFO opened to write");
    fifo.write_all(b"ab").expect("the first data written");
    std::thread::sleep(PAUSE);
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("a pid");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("first SIGINT sent");
    await_marker(&mut child, &dir, "halted");
    std::thread::sleep(PAUSE);
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("second SIGINT sent");
    await_marker(&mut child, &dir, "again");
    fifo.write_all(b"cd\n")
        .expect("the rest of the line written");
    drop(fifo);
    let stdout = finished(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        stdout,
        "second [] ERROR:4 Interrupted system call 1\nnext [abcd]\n"
    );
}

/// The part of a line that a halted LINEIN of the standard input kept outlasts a halted CHARIN:
/// the CHARIN takes it, a second SIGINT ends the CHARIN's wait, and the CHARIN gives it back with
/// what else it had taken, so the next read returns it first (Deviation 10). ooRexx loses it.
// spec: bif.charin.transient
#[test]
fn a_halted_charin_of_the_standard_input_gives_back_what_it_took() {
    let dir = fixture(
        "stdin-halt-give-back",
        "call on halt name h\n\
         call on notready name nr\n\
         call lineout 'first', 'x'; call lineout 'first'\n\
         a = linein()\n\
         say 'r1 [' || a || ']'\n\
         call lineout 'second', 'x'; call lineout 'second'\n\
         b = charin(, , 5)\n\
         say 'r2 [' || b || ']'\n\
         call lineout 'third', 'x'; call lineout 'third'\n\
         c = charin(, , 4)\n\
         say 'r3 [' || c || ']'\n\
         exit\n\
         h: say 'halted'; return\n\
         nr: say 'notready'; return\n",
    );
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let mut stdin = child.child().stdin.take().expect("the standard input");
    let pid = i32::try_from(child.child().id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .expect("a pid");
    await_marker(&mut child, &dir, "first");
    stdin.write_all(b"ab").expect("the first data written");
    std::thread::sleep(PAUSE);
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("first SIGINT sent");
    await_marker(&mut child, &dir, "second");
    stdin.write_all(b"c").expect("the second data written");
    std::thread::sleep(PAUSE);
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("second SIGINT sent");
    await_marker(&mut child, &dir, "third");
    stdin.write_all(b"def\n").expect("the last data written");
    drop(stdin);
    let stdout = finished(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        stdout,
        "halted\nnotready\nr1 []\nhalted\nnotready\nr2 []\nr3 [abcd]\n"
    );
}

//! A read of a FIFO opened as a stream of records holds every activity
//! (Deviation 16), but a read of the default input stream does not
//! (`conc.activities.stdin`), nor do a stream builtin's other reads of a FIFO
//! (`bif.linein.transient`), nor a write or copy to one that waits for room
//! (`bif.charout.apart`, `util.sysfilecopy.apart`). Each test
//! runs `rexx` as a process of its own, starts an activity that counts about
//! a hundred times a second, and has its main activity write the file
//! `reading` and then read a line that this test writes a second after it sees
//! that file. The program prints the line, how far the count went during the
//! read and whether the read waited.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "the line is written a real second after the program starts reading"
)]

#[path = "support/bounded.rs"]
mod bounded;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bounded::Owned;

/// How long `rexx` gets to reach its read, and then to end after it.
const BOUND: Duration = Duration::from_secs(60);

/// The program, with `read` as the clause that reads the line into `line`.
fn program(read: &str) -> String {
    format!(
        ".local~n = 0\n\
         .local~stop = 0\n\
         .counter~new~start('run')\n\
         do while .local~n = 0; call syssleep 0.01; end\n\
         a = .local~n\n\
         call lineout 'reading', 'x'; call lineout 'reading'\n\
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

/// Starts `rexx` on the fixture in `dir` with `stdin`, and returns it once it
/// has written the file `reading`, just before its read. The program is named
/// by its full path, which a test can look for among the running processes. A
/// program that has not reached its read within `bound` fails the test, and is
/// killed.
fn started(dir: &Path, stdin: Stdio, bound: Duration) -> Owned {
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(dir.join("p.rex"))
            .current_dir(dir)
            .stdin(stdin)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let marker = dir.join("reading");
    let deadline = Instant::now() + bound;
    while std::fs::read(&marker).map_or(true, |text| text.is_empty()) {
        assert!(Instant::now() < deadline, "rexx never reached its read");
        assert!(
            child
                .child()
                .try_wait()
                .expect("the child's state")
                .is_none(),
            "rexx ended before its read"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    child
}

/// How far the count went during the read, from the program's output, after
/// checking the line it read and that the read waited.
fn counted(child: Owned) -> u64 {
    let output = child.output_within(BOUND, "rexx");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    let count = stdout
        .strip_prefix("[hello] ")
        .and_then(|rest| rest.strip_suffix(" 1\n"))
        .unwrap_or_else(|| panic!("unexpected output {stdout:?}"));
    count.parse().expect("a count")
}

/// While the main activity reads the default input stream, the counting
/// activity runs on, as on the oracle, which counts about 95 during the read.
// spec: conc.activities.stdin
#[test]
fn reading_the_default_input_stream_lets_the_others_run() {
    let dir = fixture("blocking-read-stdin", &program("parse pull line"));
    let mut child = started(&dir, Stdio::piped(), BOUND);
    let mut stdin = child.child().stdin.take().expect("a piped stdin");
    std::thread::sleep(Duration::from_secs(1));
    stdin.write_all(b"hello\n").expect("the line written");
    drop(stdin);
    let count = counted(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(count > 50, "the count went only {count} during the read");
}

/// A HALT that `halt` sends to the message of an activity that waits for a
/// line of the default input stream ends the wait, as it ends a wait on a FIFO,
/// though no line ever comes. The oracle goes on waiting (Deviation 10).
// spec: bif.linein.stdin.halt
#[test]
fn a_message_halt_ends_a_read_of_the_default_input_stream() {
    let source = ".local~reading = 0\n\
                  m = .r~new~start('run')\n\
                  do while .local~reading = 0; call syssleep 0.01; end\n\
                  call syssleep 0.2\n\
                  m~halt\n\
                  m~wait\n\
                  say 'ended' m~hasError\n\
                  exit\n\
                  ::class r\n\
                  ::method run\n\
                  \x20 signal on halt\n\
                  \x20 .local~reading = 1\n\
                  \x20 l = linein()\n\
                  \x20 say 'read ['l']'\n\
                  \x20 return\n\
                  halt: say 'halted' '['l']'\n";
    let dir = fixture("blocking-read-stdin-halt", source);
    let mut child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(dir.join("p.rex"))
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    // Held open and never written, so that only the halt can end the read.
    let stdin = child.child().stdin.take().expect("a piped stdin");
    let output = child.output_within(BOUND, "rexx");
    drop(stdin);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).as_ref()
        ),
        (true, "halted [L]\nended 0\n"),
        "{output:?}"
    );
}

/// While the main activity's LINEIN waits on a FIFO, the counting activity
/// runs on, as on the oracle, which counts about 95 during the read.
// spec: bif.linein.transient
#[test]
fn a_stream_builtin_waiting_on_a_fifo_lets_the_others_run() {
    let dir = fixture("blocking-read-fifo", &program("line = linein('f')"));
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let child = started(&dir, Stdio::null(), BOUND);
    std::thread::sleep(Duration::from_secs(1));
    // Opening for writing waits until the program has opened the FIFO to read.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("f"))
        .expect("the FIFO opened to write");
    file.write_all(b"hello\n").expect("the line written");
    drop(file);
    let count = counted(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(count > 50, "the count went only {count} during the read");
}

/// While the main activity's CHARIN waits on a FIFO opened as a stream of
/// records, the counting activity runs on, as in the oracle. The stream opens
/// the FIFO for writing too, so the open waits for nothing.
// spec: bif.charin.transient
#[test]
fn a_record_read_of_a_fifo_lets_the_others_run() {
    let dir = fixture(
        "blocking-read-fifo-records",
        &program("call stream 'f', 'c', 'open both binary reclength 5'; line = charin('f', , 5)"),
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let child = started(&dir, Stdio::null(), BOUND);
    std::thread::sleep(Duration::from_secs(1));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("f"))
        .expect("the FIFO opened to write");
    file.write_all(b"hello").expect("the record written");
    drop(file);
    let count = counted(child);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(count > 50, "the count went only {count} during the read");
}

/// While the main activity's CHAROUT waits for room in a FIFO that nothing
/// reads yet, the counting activity runs, as on the oracle. The stream opens
/// the FIFO for reading too, so the open waits for nothing; the test reads the
/// FIFO a second in.
// spec: conc.activities.deviation.16
// spec: bif.charout.apart
#[test]
fn a_write_that_waits_for_room_in_a_fifo_lets_the_others_run() {
    let dir = fixture(
        "blocking-write-fifo",
        &program(
            "call stream 'f', 'c', 'open both'; line = 'hello'; \
             call charout 'f', copies('x', 300000)",
        ),
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let child = started(&dir, Stdio::null(), BOUND);
    std::thread::sleep(Duration::from_secs(1));
    let path = dir.join("f");
    let drained = std::thread::spawn(move || {
        use std::io::Read as _;
        let mut file = std::fs::File::open(path).expect("the FIFO opened to read");
        let mut sink = vec![0; 65536];
        let mut total = 0;
        while total < 300_000 {
            match file.read(&mut sink) {
                Ok(0) | Err(_) => break,
                Ok(read) => total += read,
            }
        }
        total
    });
    let count = counted(child);
    let drained = drained.join().expect("the FIFO drained");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(drained, 300_000);
    assert!(count > 50, "the count went only {count} during the write");
}

/// While the main activity's SysFileCopy of a long file waits for a reader of the
/// FIFO it copies to, the counting activity runs, as on the oracle.
// spec: util.sysfilecopy.apart
#[test]
fn a_long_copy_to_a_fifo_lets_the_others_run() {
    let dir = fixture(
        "blocking-copy-fifo",
        &program(
            "call charout 'big', copies('y', 2000000); call charout 'big'; line = 'hello'; \
             call sysFileCopy 'big', 'f'",
        ),
    );
    let made = Command::new("mkfifo")
        .arg(dir.join("f"))
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo failed");
    let child = started(&dir, Stdio::null(), BOUND);
    std::thread::sleep(Duration::from_secs(1));
    let path = dir.join("f");
    let drained = std::thread::spawn(move || {
        let mut file = std::fs::File::open(path).expect("the FIFO opened to read");
        std::io::copy(&mut file, &mut std::io::sink()).expect("the copy read")
    });
    let count = counted(child);
    let drained = drained.join().expect("the FIFO drained");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(drained, 2_000_000);
    assert!(count > 50, "the count went only {count} during the copy");
}

/// While the main activity's SysFileCopy waits for a writer of the FIFO it copies, or for a reader
/// of the one it copies a short file to, the counting activity runs, as on the oracle.
// spec: util.sysfilecopy.waiting
#[test]
fn a_copy_from_or_to_a_fifo_lets_the_others_run() {
    let copies = [
        ("from", "call SysFileCopy 'f', 't'; line = linein('t')"),
        (
            "to",
            "call lineout 't', 'hello'; call lineout 't'; line = linein('t'); \
             call SysFileCopy 't', 'f'",
        ),
    ];
    for (way, copy) in copies {
        let dir = fixture(&format!("blocking-copy-{way}-fifo"), &program(copy));
        let made = Command::new("mkfifo")
            .arg(dir.join("f"))
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "mkfifo failed");
        let child = started(&dir, Stdio::null(), BOUND);
        std::thread::sleep(Duration::from_secs(1));
        if way == "from" {
            std::fs::write(dir.join("f"), "hello\n").expect("the line written");
        } else {
            let read = std::fs::read(dir.join("f")).expect("the copy read");
            assert_eq!(read, b"hello\n");
        }
        let count = counted(child);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(count > 50, "{way}: the count went only {count}");
    }
}

/// While the main activity's SysWait waits for the child of another activity's command, the
/// counting activity runs, as on the oracle.
// spec: util.syswait.waiting
#[test]
fn a_syswait_lets_the_others_run() {
    let source = program(
        ".sleeper~new~start('go'); do until SysFileExists('there'); call SysSleep 0.01; end; \
         call SysWait; line = 'hello'",
    ) + "::class sleeper\n::method go\n  address system ': > there; sleep 1.5'\n";
    let dir = fixture("blocking-syswait", &source);
    let count = counted(started(&dir, Stdio::null(), BOUND));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(count > 50, "the count went only {count} during the wait");
}

/// A program that never reaches its read fails the test, and is not left running: the
/// panic in [`started`] kills it. `pgrep -f`, run directly and so not matching itself, looks
/// for the program's full path, which only this test's run carries.
#[test]
fn a_program_that_never_reaches_its_read_is_not_left_running() {
    let dir = fixture(
        &format!("blocking-read-never-{}", std::process::id()),
        "call syssleep 60\n",
    );
    let path = dir.join("p.rex");
    let path = path.to_str().expect("a UTF-8 path").to_owned();
    let running = || {
        Command::new("pgrep")
            .args(["-f", &path])
            .output()
            .expect("pgrep runs")
            .status
            .success()
    };
    let failed = std::panic::catch_unwind(|| {
        started(&dir, Stdio::null(), Duration::from_secs(1));
    });
    let message = failed
        .expect_err("a program that never reached its read passed")
        .downcast_ref::<&str>()
        .copied()
        .unwrap_or_default();
    assert_eq!(message, "rexx never reached its read");
    assert!(!running(), "the program outlived the test's panic");
    let _ = std::fs::remove_dir_all(&dir);
}

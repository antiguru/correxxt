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
/// read waits inside the call, by the stream object's method, and by a
/// `CHARIN` of the line's six characters. The FIFO is
/// opened by the read itself, which needs no writer to open it.
// spec: bif.linein.transient
// spec: bif.charin.transient
#[test]
fn a_line_in_pieces_is_read_whole_while_the_others_run() {
    for (name, read) in [
        ("function", "linein(.f)"),
        ("method", ".stream~new(.f)~linein"),
        ("charin", "charin(.f, , 6)"),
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

/// **A read of a stream of records waits for its record while the others
/// run**, by LINEIN, CHARIN and ARRAYIN of six-byte records: the main activity
/// has ticked five times when the record comes 1.5 seconds in, and the read
/// answers the record whole, ARRAYIN each record up to the end of the input.
// spec: bif.linein.transient
// spec: bif.charin.transient
#[test]
fn a_record_is_read_while_the_others_run() {
    record_variant(&[]);
}
#[test]
fn diag_record_charin() {
    for _ in 0..8 { record_variant(&[("charin", "s~charin(, 6)")]); }
}
#[test]
fn diag_record_arrayin() {
    for _ in 0..4 { record_variant(&[("arrayin", "s~arrayin~toString('L', ',')")]); }
}
#[test]
fn diag_record_linein() {
    for _ in 0..4 { record_variant(&[("linein", "s~linein")]); }
}
fn record_variant(variants: &[(&str, &str)]) {
    for &(name, read) in variants {
        let dir = fixture(
            &format!("fifo-read-record-{name}"),
            &format!(
                ".environment~ticks = 0\n\
                 address system '(sleep 1.5; printf \"a line\"; sleep 0.3; printf \"b line\") > f &'\n\
                 s = .stream~new('f')\n\
                 .error~lineout('open' time('l') s~open('read binary reclength 6'))\n\
                 r = .rd~new~start('go', s)\n\
                 do 5; call syssleep 0.2; .environment~ticks += 1; .error~lineout('tick' time('l')); end\n\
                 .error~lineout('waiting' time('l'))\n\
                 say 'reader:' r~result\n\
                 .error~lineout('ended' time('l'))\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 use arg s\n\
                 \x20 .error~lineout('reading' time('l') s~description)\n\
                 \x20 got = {read}\n\
                 \x20 .error~lineout('read' time('l') s~description length(got))\n\
                 \x20 return got 'after' .ticks 'ticks'\n"
            ),
        );
        let got = if name == "arrayin" {
            "a line,b line"
        } else {
            "a line"
        };
        assert_eq!(
            output(&dir),
            format!("reader: {got} after 5 ticks\n"),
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

/// **A `halt` of the message ends a LINEIN or CHARIN that waits for the rest
/// of its input as a read that fails** (Deviation 10): NOTREADY with the
/// state `ERROR:4`, after the HALT's own trap, as a signal does. LINEIN keeps
/// the part of its line for the next read, and CHARIN what it had read, also
/// where it came in two pieces, and a record of a stream of records keeps its
/// part too. ooRexx goes on waiting.
// spec: bif.linein.transient
// spec: bif.charin.transient
#[test]
fn a_halt_of_the_message_ends_the_read() {
    for (name, read, after, kept) in [
        (
            "linein",
            "linein('f')",
            "stream('f', 'd') '['charin('f', , 4)']'",
            " [a li]",
        ),
        (
            "linein-method",
            "s~linein",
            "s~description '['s~charin(, 4)']'",
            " [a li]",
        ),
        (
            "charin",
            "charin('f', , 10)",
            "stream('f', 'd') '['charin('f', , 4)']'",
            " [a li]",
        ),
        (
            "charin-method",
            "s~charin(, 10)",
            "s~description '['s~charin(, 4)']'",
            " [a li]",
        ),
        (
            "record",
            "s~~open('read binary reclength 10')~linein",
            "s~description '['s~charin(, 4)']'",
            " [a li]",
        ),
    ] {
        let dir = fixture(
            &format!("fifo-read-halt-{name}"),
            &format!(
                "address system '(printf \"a \"; sleep 0.2; printf \"li\"; sleep 1; printf \"wxyz\"; sleep 3) > f &'\n\
                 m = .message~new(.rd~new, 'go')\n\
                 m~start\n\
                 call syssleep 0.6\n\
                 m~halt\n\
                 say 'result:' m~result\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 s = .stream~new('f')\n\
                 \x20 signal on notready\n\
                 \x20 call on halt name h\n\
                 \x20 r = {read}\n\
                 \x20 return 'read' r\n\
                 notready: return {after}\n\
                 h: say 'halted'; return\n"
            ),
        );
        assert_eq!(
            output(&dir),
            format!("halted\nresult: ERROR:4 Interrupted system call{kept}\n"),
            "{name}"
        );
    }
}

/// Probe of what poll answers for a FIFO on this host (throwaway).
#[test]
fn diag_poll_probe() {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::io::Read as _;
    let dir = fixture("fifo-poll-probe", "");
    let fifo = dir.join("f");
    let mut writer = Command::new("sh")
        .arg("-c")
        .arg("(printf ab; sleep 0.6) > f")
        .current_dir(&dir)
        .spawn()
        .expect("writer");
    let mut file = std::fs::File::open(&fifo).expect("open");
    let mut report = Vec::new();
    let probe = |file: &std::fs::File, report: &mut Vec<String>, label: &str, ms: i64| {
        let mut fds = [PollFd::new(file, PollFlags::IN)];
        let t = Timespec { tv_sec: ms / 1000, tv_nsec: (ms % 1000) * 1_000_000 };
        let r = poll(&mut fds, Some(&t));
        report.push(format!("{label}: {r:?} revents={:?}", fds[0].revents()));
    };
    std::thread::sleep(Duration::from_millis(200));
    probe(&file, &mut report, "after writer wrote", 0);
    let mut buf = [0u8; 2];
    let n = file.read(&mut buf).expect("read");
    report.push(format!("read {n}"));
    probe(&file, &mut report, "writer open, no data, zero timeout", 0);
    probe(&file, &mut report, "writer open, no data, waits up to 2s", 2000);
    let _ = writer.wait();
    probe(&file, &mut report, "after writer exited, zero timeout", 0);
    probe(&file, &mut report, "after writer exited, 1s timeout", 1000);
    let n = file.read(&mut buf).expect("read");
    report.push(format!("read {n}"));
    probe(&file, &mut report, "after the end was read", 1000);
    panic!("{}", report.join("\n"));
}

/// Probe: a poll on a kqueue that watches the FIFO (throwaway).
#[cfg(target_vendor = "apple")]
#[test]
fn diag_kqueue_probe() {
    use rustix::event::kqueue::{Event, EventFilter, EventFlags, kevent, kqueue};
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::io::Read as _;
    use std::os::fd::AsRawFd as _;
    let dir = fixture("fifo-kqueue-probe", "");
    let mut writer = Command::new("sh")
        .arg("-c")
        .arg("(printf ab; sleep 0.6) > f")
        .current_dir(&dir)
        .spawn()
        .expect("writer");
    let mut file = std::fs::File::open(dir.join("f")).expect("open");
    let kq = kqueue().expect("kqueue");
    let change = [Event::new(EventFilter::Read(file.as_raw_fd()), EventFlags::ADD, std::ptr::null_mut())];
    let mut none: Vec<Event> = Vec::new();
    // SAFETY: the event names a descriptor that `file` keeps open, and carries no user data.
    unsafe { kevent(&kq, &change, &mut none, Some(Duration::ZERO)) }.expect("register");
    let mut report = Vec::new();
    let probe = |report: &mut Vec<String>, label: &str, ms: i64| {
        let mut fds = [PollFd::new(&kq, PollFlags::IN)];
        let t = Timespec { tv_sec: ms / 1000, tv_nsec: (ms % 1000) * 1_000_000 };
        let r = poll(&mut fds, Some(&t));
        let mut events: Vec<Event> = Vec::with_capacity(1);
        // SAFETY: no change is made, and the events are only read.
        let got = unsafe { kevent(&kq, &[], &mut events, Some(Duration::ZERO)) };
        let shown: Vec<String> = events.iter().map(|e| format!("data={} flags={:?}", e.data(), e.flags())).collect();
        report.push(format!("{label}: poll {r:?} {:?}; kevent {got:?} {shown:?}", fds[0].revents()));
    };
    std::thread::sleep(Duration::from_millis(200));
    probe(&mut report, "data waiting", 0);
    let mut buf = [0u8; 2];
    let n = file.read(&mut buf).expect("read");
    report.push(format!("read {n}"));
    probe(&mut report, "writer open, no data", 0);
    let start = std::time::Instant::now();
    probe(&mut report, "poll up to 3s while the writer goes", 3000);
    report.push(format!("that poll took {:?}", start.elapsed()));
    let _ = writer.wait();
    probe(&mut report, "after writer exited", 0);
    let n = file.read(&mut buf).expect("read");
    report.push(format!("read {n}"));
    panic!("{}", report.join("\n"));
}

/// Probe: a line read without records that waits for the end of input (throwaway).
#[test]
fn diag_line_reads_to_the_end() {
    for (name, read) in [
        ("arrayin-lines", "s~arrayin~toString('L', ',')"),
        ("linein-partial", "s~linein"),
        ("charin-past", "s~charin(, 20)"),
    ] {
        let dir = fixture(
            &format!("fifo-read-end-{name}"),
            &format!(
                "address system '(sleep 0.5; printf \"a line\\\\nb li\"; sleep 0.3) > f &'\n\
                 s = .stream~new('f')\n\
                 .error~lineout('open' time('l') s~open('read'))\n\
                 r = .rd~new~start('go', s)\n\
                 say 'reader:' r~result\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 use arg s\n\
                 \x20 got = {read}\n\
                 \x20 .error~lineout('read' time('l') s~description)\n\
                 \x20 return got\n"
            ),
        );
        let out = output(&dir);
        assert!(out.starts_with("reader:"), "{name}: {out}");
    }
}

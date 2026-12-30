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
    for (name, read) in [
        ("linein", "s~linein"),
        ("charin", "s~charin(, 6)"),
        ("arrayin", "s~arrayin~toString('L', ',')"),
    ] {
        let dir = fixture(
            &format!("fifo-read-record-{name}"),
            &format!(
                ".environment~ticks = 0\n\
                 address system '(sleep 1.5; printf \"a line\"; sleep 0.3; printf \"b line\") > f &'\n\
                 s = .stream~new('f')\n\
                 s~open('read binary reclength 6')\n\
                 r = .rd~new~start('go', s)\n\
                 do 5; call syssleep 0.2; .environment~ticks += 1; end\n\
                 say 'reader:' r~result\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 use arg s\n\
                 \x20 got = {read}\n\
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

/// **A read that waits for the end of input ends once the writer has gone**, by ARRAYIN of
/// lines, by a LINEIN of a last line with no line end and by a CHARIN of more than came. The
/// writer writes a line and a part of one and leaves; each read answers what came, as at the end
/// of a file. On macOS a `poll` of the FIFO never reports the writer's going, and each of these
/// waited for ever.
// spec: bif.linein.transient
// spec: bif.charin.transient
#[test]
fn a_read_that_waits_for_the_end_ends_once_the_writer_has_gone() {
    for (name, read, got) in [
        ("arrayin", "s~arrayin~toString('L', ',')", "a line,b li"),
        ("linein", "s~linein s~linein", "a line b li"),
        (
            "charin",
            "s~charin(, 20)~changeStr('0a'x, '/')",
            "a line/b li",
        ),
    ] {
        let dir = fixture(
            &format!("fifo-read-end-{name}"),
            &format!(
                "address system '(sleep 0.5; printf \"a line\\\\nb li\"; sleep 0.3) > f &'\n\
                 s = .stream~new('f')\n\
                 s~open('read')\n\
                 r = .rd~new~start('go', s)\n\
                 say 'reader:' r~result\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 use arg s\n\
                 \x20 return {read}\n"
            ),
        );
        assert_eq!(output(&dir), format!("reader: {got}\n"), "{name}");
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

/// **A `halt` of the message ends a SysFileCopy from or to a FIFO** (Deviation 10): it answers 4,
/// also where the FIFO's writer never pauses, so that no read of the copy waits. The target keeps
/// what the copy had written, and is not made where nothing had come. ooRexx goes on waiting.
// spec: util.sysfilecopy.deviation.10
#[test]
fn a_halt_of_the_message_ends_a_copy() {
    for (name, other_end, from, to, target) in [
        (
            "part",
            "(printf part; exec sleep 3) > f 2>&1 &",
            "f",
            "t",
            "1 4",
        ),
        ("opening", ":", "f", "t", "0"),
        (
            "fast",
            "(exec timeout 9 yes) > f 2>&1 &",
            "f",
            "/dev/null",
            "0",
        ),
        ("to-opening", "echo x > t", "t", "f", "1 2"),
        (
            "to-full",
            "(exec 3< f; exec sleep 3 >/dev/null 2>&1) & head -c 300000 /dev/zero > t",
            "t",
            "f",
            "1 300000",
        ),
    ] {
        let dir = fixture(
            &format!("fifo-copy-halt-{name}"),
            &format!(
                ".local~begun = 0\n\
                 address system '{other_end}'\n\
                 m = .message~new(.rd~new, 'go')\n\
                 m~start\n\
                 do while .local~begun = 0; call SysSleep 0.01; end; call SysSleep 0.5\n\
                 say 'halt:' m~completed m~halt\n\
                 say 'result:' m~result\n\
                 say 'target:' SysFileExists('t') stream('t', 'c', 'query size')\n\
                 ::class rd\n\
                 ::method go\n\
                 \x20 signal on halt\n\
                 \x20 r = 'none'\n\
                 \x20 .local~begun = 1\n\
                 \x20 r = SysFileCopy('{from}', '{to}')\n\
                 \x20 return 'copied' r\n\
                 halt: return 'halted' r\n"
            ),
        );
        assert_eq!(
            output(&dir).trim_end(),
            format!("halt: 0 1\nresult: halted 4\ntarget: {target}"),
            "{name}"
        );
    }
}

/// **A child is still there for a SysWait after one that a `halt` ended** (Deviation 10): the first
/// answers -1, and the second the status of the child, which ends a second later. The child is one
/// that the shell started before it became `rexx`, so that nothing else waits for it.
// spec: util.syswait.deviation.10
#[test]
fn a_syswait_after_a_halted_one_gets_the_child() {
    let dir = fixture(
        "syswait-halt",
        ".local~begun = 0\n\
         m = .w~new~start('waits')\n\
         do until .local~begun; call SysSleep 0.01; end; call SysSleep 0.2\n\
         say 'halt:' m~completed m~halt\n\
         say 'result:' m~result\n\
         ::class w\n\
         ::method waits\n\
         \x20 signal on halt\n\
         \x20 r = 'none'\n\
         \x20 .local~begun = 1\n\
         \x20 r = SysWait()\n\
         \x20 return 'waited' r\n\
         halt: return 'halted' r SysWait()\n",
    );
    let child = Owned::new(
        Command::new("sh")
            .args(["-c", "(sleep 1.6; exit 3) & exec \"$0\" p.rex"])
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("a shell starts"),
    );
    let output = child.output_within(BOUND, "rexx");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "halt: 0 1\nresult: halted -1 768\n",
        "{output:?}"
    );
}

/// **A `halt` of the message ends a CHAROUT or LINEOUT that waits for room in a FIFO as a write
/// that fails** (Deviation 10): NOTREADY with the state `ERROR:4`, after the HALT's own trap,
/// as a halted read does. The FIFO is opened for reading and writing by the program, which reads
/// nothing, or for writing alone, with a reader that reads nothing; either way the write fills
/// it and waits. ooRexx goes on waiting.
// spec: bif.charout.apart
#[test]
fn a_halt_of_the_message_ends_a_write_that_waits_for_room() {
    for (name, open, write, state) in [
        (
            "charout-both",
            "s~open('both')",
            "s~charout(copies('x', 300000))",
            "s~description",
        ),
        (
            "lineout-both",
            "s~open('both')",
            "s~lineout(copies('x', 300000))",
            "s~description",
        ),
        (
            "charout-function",
            "address system 'sleep 3 < f &'; call stream 'f', 'c', 'open write'",
            "charout('f', copies('x', 300000))",
            "stream('f', 'd')",
        ),
    ] {
        let dir = fixture(
            &format!("fifo-write-halt-{name}"),
            &format!(
                "s = .stream~new('f')\n\
                 {open}\n\
                 q = .queue~new\n\
                 m = .message~new(.wr~new, 'go', 'i', s, q)\n\
                 m~start\n\
                 do while q~items = 0; call syssleep 0.01; end\n\
                 call syssleep 0.3\n\
                 m~halt\n\
                 say 'result:' m~result\n\
                 ::class wr\n\
                 ::method go\n\
                 \x20 use arg s, q\n\
                 \x20 signal on notready\n\
                 \x20 call on halt name h\n\
                 \x20 q~queue('begun')\n\
                 \x20 r = {write}\n\
                 \x20 return 'wrote' r\n\
                 notready: return {state}\n\
                 h: say 'halted'; return\n"
            ),
        );
        assert_eq!(
            output(&dir),
            "halted\nresult: ERROR:4 Interrupted system call\n",
            "{name}"
        );
    }
}

/// **A `halt` of the message ends a write that waits for room in a FIFO in a process that SysFork
/// made**, also where another activity's wait for a FIFO has the parent's main activity fork on a
/// thread other than the program's first: the child writes, and signals the write, on threads of
/// its own.
// spec: bif.charout.apart util.sysfork.answer
#[test]
fn a_halt_ends_a_forked_childs_write_that_waits_for_room() {
    for (name, before, after) in [
        ("alone", "", ""),
        (
            "beside",
            "address system 'mkfifo g'\n.reader~new~start('reads')\ncall syssleep 0.3\n",
            "address system 'echo > g'\n",
        ),
    ] {
        let dir = fixture(
            &format!("fifo-write-halt-forked-{name}"),
            &format!(
                "{before}\
                 if SysFork() > 0 then do\n\
                 \x20 ended = SysWait() / 256\n\
                 \x20 {after}\
                 \x20 say 'ended' ended\n\
                 \x20 exit\n\
                 end\n\
                 s = .stream~new('f')\n\
                 s~open('both')\n\
                 q = .queue~new\n\
                 m = .message~new(.wr~new, 'go', 'i', s, q)\n\
                 m~start\n\
                 do while q~items = 0; call syssleep 0.01; end\n\
                 call syssleep 0.3\n\
                 m~halt\n\
                 say 'result:' m~result\n\
                 exit 5\n\
                 ::class reader\n\
                 ::method reads\n\
                 \x20 call linein 'g'\n\
                 ::class wr\n\
                 ::method go\n\
                 \x20 use arg s, q\n\
                 \x20 signal on notready\n\
                 \x20 call on halt name h\n\
                 \x20 q~queue('begun')\n\
                 \x20 r = s~charout(copies('x', 300000))\n\
                 \x20 return 'wrote' r\n\
                 notready: return s~description\n\
                 h: say 'halted'; return\n"
            ),
        );
        assert_eq!(
            output(&dir),
            "halted\nresult: ERROR:4 Interrupted system call\nended 5\n",
            "{name}"
        );
    }
}

/// **A halted write to a FIFO whose reader reads is written whole** (Deviation 10): after the
/// `halt` of the message, the write goes on while the reader makes room, and the HALT's trap runs
/// once it has ended. The reader takes 4 KiB at a time, with a short pause between, so the pipe
/// is full when the halt comes.
// spec: bif.charout.apart
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the reader's pauses are real ones, so that the pipe is full when the halt comes"
)]
fn a_halted_write_to_a_fifo_whose_reader_reads_is_written_whole() {
    use std::io::Read as _;
    let dir = fixture(
        "fifo-write-halt-read",
        "s = .stream~new('f')\n\
         s~open('write')\n\
         q = .queue~new\n\
         m = .message~new(.wr~new, 'go', 'i', s, q)\n\
         m~start\n\
         do while q~items = 0; call syssleep 0.01; end\n\
         call syssleep 0.3\n\
         m~halt\n\
         say 'result:' m~result\n\
         s~close\n\
         ::class wr\n\
         ::method go\n\
         \x20 use arg s, q\n\
         \x20 signal on notready\n\
         \x20 call on halt name h\n\
         \x20 q~queue('begun')\n\
         \x20 r = s~charout(copies('x', 1000000))\n\
         \x20 return 'wrote' r\n\
         notready: return s~description\n\
         h: say 'halted'; return\n",
    );
    let fifo = dir.join("f");
    let reader = std::thread::spawn(move || {
        let mut file = std::fs::File::open(fifo).expect("the FIFO opened for reading");
        let mut piece = [0; 4096];
        let mut taken = 0;
        loop {
            match file.read(&mut piece) {
                Ok(0) => break taken,
                Ok(count) => taken += count,
                Err(error) => panic!("the read failed: {error}"),
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    assert_eq!(output(&dir), "halted\nresult: wrote 0\n");
    assert_eq!(reader.join().expect("the reader"), 1_000_000);
}

/// **The writing clause takes the HALT of a write that a `halt` of the message ends**: under
/// `CALL ON HALT` and `CALL ON NOTREADY` both handlers run as the CHAROUT's clause ends, the
/// HALT's first, with `SIGL` that clause's line, as for a halted write to the standard output.
// spec: bif.charout.apart
#[test]
fn the_halt_of_a_write_to_a_fifo_is_its_clause_s() {
    let dir = fixture(
        "fifo-write-halt-clause",
        "s = .stream~new('f')\n\
         s~open('both')\n\
         q = .queue~new\n\
         m = .message~new(.wr~new, 'go', 'i', s, q)\n\
         m~start\n\
         do while q~items = 0; call syssleep 0.01; end\n\
         call syssleep 0.3\n\
         m~halt\n\
         say 'result:' m~result\n\
         ::class wr\n\
         ::method go\n\
         \x20 use arg s, q\n\
         \x20 call on notready name n\n\
         \x20 call on halt name h\n\
         \x20 q~queue('begun')\n\
         \x20 r = s~charout(copies('x', 300000))\n\
         \x20 nop\n\
         \x20 return r\n\
         n: say 'notready at' sigl; return\n\
         h: say 'halt at' sigl; return\n",
    );
    assert_eq!(output(&dir), "halt at 16\nnotready at 16\nresult: 300000\n");
}

/// **A halted write to a FIFO goes on while a slow reader makes room**: the reader takes 1 KiB
/// every 40 ms, and Linux reports room in a pipe once a whole page of it is free, so room comes
/// about every 160 ms, longer than a tenth of a second and well within the half second that a
/// halted write waits for room. The write ends whole, and the HALT's trap runs then.
// spec: bif.charout.apart
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the reader's pauses are real ones, so that room comes seldom after the halt"
)]
fn a_halted_write_to_a_fifo_goes_on_while_a_slow_reader_makes_room() {
    use std::io::Read as _;
    let dir = fixture(
        "fifo-write-halt-slow",
        "s = .stream~new('f')\n\
         s~open('write')\n\
         q = .queue~new\n\
         m = .message~new(.wr~new, 'go', 'i', s, q)\n\
         m~start\n\
         do while q~items = 0; call syssleep 0.01; end\n\
         call syssleep 0.3\n\
         m~halt\n\
         say 'result:' m~result\n\
         s~close\n\
         ::class wr\n\
         ::method go\n\
         \x20 use arg s, q\n\
         \x20 signal on notready\n\
         \x20 call on halt name h\n\
         \x20 q~queue('begun')\n\
         \x20 r = s~charout(copies('x', 120000))\n\
         \x20 return 'wrote' r\n\
         notready: return s~description\n\
         h: say 'halted'; return\n",
    );
    let fifo = dir.join("f");
    let reader = std::thread::spawn(move || {
        let mut file = std::fs::File::open(fifo).expect("the FIFO opened for reading");
        let mut piece = [0; 1024];
        let mut taken = 0;
        loop {
            match file.read(&mut piece) {
                Ok(0) => break taken,
                Ok(count) => taken += count,
                Err(error) => panic!("the read failed: {error}"),
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    });
    assert_eq!(output(&dir), "halted\nresult: wrote 0\n");
    assert_eq!(reader.join().expect("the reader"), 120_000);
}

/// **A halt leaves an append to a file whole**: a file takes a write without waiting for a
/// reader, so the `halt` of the message ends nothing, and the HALT's trap runs once the write has
/// ended. The system does not break off a write to a file for a signal, so this test only pins
/// that a file's write is not broken off; no change of the pipe's halt makes it fail.
// spec: bif.charout.apart
#[test]
fn a_halt_leaves_an_append_to_a_file_whole() {
    let dir = fixture(
        "file-append-halt",
        "s = .stream~new('g')\n\
         s~open('write append')\n\
         r = s~charout('start')\n\
         q = .queue~new\n\
         m = .message~new(.wr~new, 'go', 'i', s, q)\n\
         m~start\n\
         do while q~items = 0; end\n\
         m~halt\n\
         say 'result:' m~result\n\
         s~close\n\
         say stream('g', 'c', 'query size')\n\
         ::class wr\n\
         ::method go\n\
         \x20 use arg s, q\n\
         \x20 call on halt name h\n\
         \x20 q~queue('begun')\n\
         \x20 r = s~charout(copies('x', 50000000))\n\
         \x20 return 'wrote' r\n\
         h: say 'halted'; return\n",
    );
    assert_eq!(output(&dir), "halted\nresult: wrote 0\n50000005\n");
}

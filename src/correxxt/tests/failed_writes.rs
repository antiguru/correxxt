//! Writes that the system refuses are told to whoever asked for them: by the
//! close of a stream that held them, by `SysFileCopy` and `SysFileMove`, and by
//! `rexxc`, which also leaves the output file as it was.
//!
//! The programs run under a shell that lets no file grow past [`LIMIT`] and
//! ignores the signal for it, so that a write past it fails with `EFBIG`, 27.
//! A write that ends past it takes the part there is room for.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::Read as _;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The size no file grows past, in bytes: ten of the 512-byte blocks that
/// `ulimit -f` counts in. It is more than a stream's buffer holds.
const LIMIT: usize = 5120;

/// A directory of this run's own under `parent`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(parent: &Path, name: &str) -> Scratch {
        let path = parent.join(format!("failed-writes-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).expect("a scratch directory");
        Scratch(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// What `binary` with `args` answers from this directory, under the limit.
    fn limited(&self, binary: &str, args: &[&str]) -> Output {
        Command::new("sh")
            .args([
                "-c",
                &format!(
                    "trap '' XFSZ; ulimit -S -f {}; exec \"$0\" \"$@\"",
                    LIMIT / 512
                ),
            ])
            .arg(binary)
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::null())
            .output()
            .expect("the program starts")
    }

    /// The standard output of the Rexx program `text`, run under the limit.
    fn rexx(&self, text: &str) -> String {
        fs::write(self.join("p.rex"), text).expect("the program");
        let output = self.limited(env!("CARGO_BIN_EXE_rexx"), &["p.rex"]);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "",
            "the program reports nothing"
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    Scratch::new(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

/// Writes sixty lines of a hundred characters to `t`, each of which is
/// answered 0, does `then`, and says what it answered. The stream holds the
/// last lines when `then` runs, and the file has no room for all of them.
fn held(name: &str, then: &str) -> String {
    let dir = scratch(name);
    let write = match then.contains("s~") {
        true => "s~lineout(line)",
        false => "lineout(f, line)",
    };
    let answer = dir.rexx(&format!(
        "f = 't'\n\
         s = .stream~new(f)\n\
         call on notready name nr\n\
         told = ''\n\
         refused = 0\n\
         line = copies('d', 99)\n\
         do 60\n\
         refused = refused + {write}\n\
         end\n\
         {then}\n\
         say refused '|' answer '|' told\n\
         exit\n\
         nr: told = told condition('d')\n\
         return\n"
    ));
    assert_eq!(
        fs::metadata(dir.join("t")).expect("the file").len(),
        u64::try_from(LIMIT).expect("a size"),
        "the file is full"
    );
    answer
}

/// Each way a program closes a stream says that a line the stream held was
/// not written, and raises `NOTREADY` once; the stream is closed all the same,
/// so a close after it finds nothing to close.
// spec: bif.stream.write.failed.close
#[test]
fn a_close_reports_the_held_lines_it_could_not_write() {
    for (name, then, expected) in [
        (
            "close-lineout",
            "answer = lineout(f) stream(f) '['stream(f, 'c', 'close')']'",
            "1 UNKNOWN []",
        ),
        // CHAROUT answers how many characters of its string were not written,
        // and here it is given none.
        (
            "close-charout",
            "answer = charout(f) stream(f) stream(f, 'd') '['stream(f, 'c', 'close')']'",
            "0 ERROR ERROR:27 File too large []",
        ),
        (
            "close-command",
            "answer = stream(f, 'c', 'close') stream(f) '['stream(f, 'c', 'close')']'",
            "ERROR:27 UNKNOWN []",
        ),
        (
            "close-method",
            "answer = s~close s~description '['s~close']' s~state",
            "ERROR:27 ERROR:27 File too large [] UNKNOWN",
        ),
        (
            "close-reopen",
            "answer = s~open('both') s~description '['s~close']' s~open('both') s~state",
            "ERROR:27 ERROR:27 File too large [] READY: READY",
        ),
    ] {
        assert_eq!(held(name, then), format!("0 | {expected} |  t\n"), "{then}");
    }
}

/// A read, a count of lines or a position writes what the stream holds first.
/// Where that fails nothing is read or moved and `NOTREADY` is raised, and the
/// lines are still held, so the close fails too. The size and the characters
/// left are those of the file.
// spec: bif.stream.write.failed.read
#[test]
fn nothing_is_read_or_moved_while_the_held_lines_cannot_be_written() {
    let refused = " t t";
    let asked = " t";
    for (name, then, expected, told) in [
        (
            "read-size",
            "got = s~query('size') s~state",
            "5120 READY",
            asked,
        ),
        ("read-chars", "got = s~chars s~state", "5120 READY", asked),
        ("read-lines", "got = s~lines s~state", "0 NOTREADY", refused),
        (
            "read-line",
            "got = s~linein(1) s~state",
            " NOTREADY",
            refused,
        ),
        (
            "read-none",
            "got = s~linein(1, 0) s~state",
            " NOTREADY",
            refused,
        ),
        (
            "read-char",
            "got = s~charin(1, 3) s~state",
            " NOTREADY",
            refused,
        ),
        (
            "read-array",
            "got = s~arrayin~items s~state",
            "0 NOTREADY",
            asked,
        ),
        (
            "read-seek",
            "got = s~seek('=2 read line') s~state",
            "0 NOTREADY",
            refused,
        ),
        (
            "write-seek",
            "got = s~seek('=1 write') s~state",
            "0 NOTREADY",
            refused,
        ),
        (
            "write-start",
            "got = s~charout('ab', 1) s~state",
            "2 NOTREADY",
            refused,
        ),
        (
            "write-line",
            "got = s~lineout('ab', 1) s~state",
            "1 NOTREADY",
            refused,
        ),
        (
            "write-position",
            "got = s~query('position write line') s~state",
            "ERROR:27 File too large ERROR",
            refused,
        ),
    ] {
        assert_eq!(
            held(
                name,
                &format!(
                    "{then}; at = s~query('position read') s~query('position write')\n\
                     answer = '['got']' at s~close"
                )
            ),
            format!("0 | [{expected}] 1 6001 ERROR:27 | {told}\n"),
            "{then}"
        );
    }
}

/// A flush that fails keeps the lines, so the close after it fails too.
// spec: bif.stream.write.failed.held
#[test]
fn a_close_after_a_failed_flush_fails_too() {
    assert_eq!(
        held("flush", "answer = s~flush s~close"),
        "0 | ERROR:27 ERROR:27 |  t t\n"
    );
}

/// A file that has room again gets every line in its place: the ones that a
/// failed write left, and the refused one, of which nothing was taken, when
/// the program writes it again.
// spec: bif.stream.write.failed.held
#[test]
fn what_a_failed_write_did_not_take_can_be_written_later() {
    let dir = scratch("again");
    let room = "address system 'prlimit --pid $PPID --fsize=unlimited'\n";
    let answer = dir.rexx(&format!(
        "s = .stream~new('t')\n\
         call on notready name nr\n\
         told = 0\n\
         refused = 0\n\
         do n = 1 to 100\n\
         line = right(n, 99)\n\
         at = s~query('position write')\n\
         if s~lineout(line) = 0 then iterate\n\
         refused = refused + 1\n\
         say (at = s~query('position write')) s~flush\n\
         {room}\
         say s~flush (at = s~query('size') + 1)\n\
         say s~lineout(line) s~state\n\
         end\n\
         say refused told s~close\n\
         exit\n\
         nr: told = told + 1\n\
         return\n"
    ));
    assert_eq!(answer, "1 ERROR:27\nREADY: 1\n0 READY\n1 2 READY:\n");
    let lines: String = (1..=100).map(|n| format!("{n:>99}\n")).collect();
    assert_eq!(fs::read(dir.join("t")).expect("the file"), lines.as_bytes());
}

/// The stream that a redirection writes is closed for the program, which hears
/// of a line that the stream held as it does of one that it did not.
#[test]
fn a_redirection_reports_the_held_lines_it_could_not_write() {
    let dir = scratch("redirect");
    let answer = dir.rexx(
        "call on notready name nr\n\
         told = 0\n\
         lines = .array~new\n\
         do 60; lines~append(copies('d', 99)); end\n\
         address system 'cat' with input using (lines) output stream 't'\n\
         say told\n\
         exit\n\
         nr: told = told + 1\n\
         return\n",
    );
    assert_eq!(answer, "1\n");
}

/// The stream that a method opened by name is closed as the method returns.
/// Its caller did not ask for that, so no trap of the caller's is called.
// spec: bif.stream.close.unasked
#[test]
fn a_close_that_a_method_end_makes_is_not_told_to_its_caller() {
    let dir = scratch("method");
    let answer = dir.rexx(
        "call on notready name nr\n\
         told = 0\n\
         .x~new~go\n\
         say told\n\
         exit\n\
         nr: told = told + 1\n\
         return\n\
         ::class x\n\
         ::method go\n\
         do 60; call lineout 't', copies('d', 99); end\n",
    );
    assert_eq!(answer, "0\n");
    assert_eq!(fs::read(dir.join("t")).expect("the file").len(), LIMIT);
}

/// Nor does the end of the program say anything of a stream it closes.
// spec: bif.stream.close.unasked
#[test]
fn a_close_that_the_program_end_makes_is_silent() {
    let dir = scratch("end");
    let answer = dir.rexx(
        "signal on notready\n\
         do 60; call lineout 't', copies('d', 99); end\n\
         say 'end'\n\
         exit\n\
         notready: say 'told'\n",
    );
    assert_eq!(answer, "end\n");
    assert_eq!(fs::read(dir.join("t")).expect("the file").len(), LIMIT);
}

/// The writes that fail while a command handler written in Rexx runs are told to
/// the program that sent the command, once for each stream and by the time its
/// clause has ended, and not to the handler.
// spec: class.commandoutput.written
#[test]
fn a_write_that_fails_in_a_handler_is_told_to_the_sender_of_its_command() {
    let dir = scratch("handler");
    let answer = dir.rexx(
        "x = .commandhandler~register('H', .h~new)\n\
         call on notready name nr\n\
         told = 0\n\
         address h 'x' with output stream 't' error stream 'e'\n\
         say told rc\n\
         told = 0\n\
         s = .stream~new('s')\n\
         address h 'x' with output using (s) error stream 'e'\n\
         say told rc\n\
         exit\n\
         nr: told = told + 1\n\
         return\n\
         ::class h inherit commandhandler\n\
         ::method command\n\
         use arg command, context\n\
         signal on notready\n\
         do 200\n\
         context~output~lineOut(copies('d', 99))\n\
         context~error~lineOut(copies('e', 99))\n\
         end\n\
         say 'ended'\n\
         return 7\n\
         notready: say 'told the handler'\n\
         return 8\n",
    );
    assert_eq!(answer, "ended\n2 7\nended\n2 7\n");
}

/// A stream of the program's own on standard output holds no write, so the
/// write that the descriptor refuses reports it, and the close finds nothing
/// left to write.
// spec: class.stream.standard.unbuffered
#[test]
fn a_standard_output_stream_reports_a_refused_write_at_the_write() {
    let dir = scratch("stdout");
    fs::write(
        dir.join("p.rex"),
        "o = .stream~new('STDOUT')\n\
         r = o~lineout('a') o~close '['o~close']'\n\
         r = r lineout('STDOUT', 'b') lineout('STDOUT')\n\
         call lineout 'STDERR', r\n",
    )
    .expect("the program");
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg("p.rex")
        .current_dir(&dir.0)
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(Stdio::piped())
        .output()
        .expect("rexx starts");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "1 READY: [] 1 0\n");
}

/// A record is filled up with blanks a part at a time, so a record length far
/// above the memory of the machine writes what the file has room for and
/// reports the refused rest.
// spec: bif.stream.open.binary, bif.stream.write.failed
#[test]
fn a_record_longer_than_memory_is_written_as_far_as_the_file_takes_it() {
    let dir = scratch("record");
    let answer = dir.rexx(
        "call on notready name nr\n\
         say stream('t', 'c', 'open write binary reclength 1099511627776')\n\
         say lineout('t', 'Z') stream('t', 'd')\n\
         say stream('t', 'c', 'query position write')\n\
         exit\n\
         nr: say 'told' condition('d')\n\
         return\n",
    );
    assert_eq!(answer, "READY:\n1 ERROR:27 File too large\ntold t\n7938\n");
    let mut record = vec![b' '; LIMIT];
    record[0] = b'Z';
    assert_eq!(fs::read(dir.join("t")).expect("the file"), record);
}

/// An instance of `Stream` raises one `NOTREADY` for a command, however many of
/// its writes failed, also where it takes both output and error, and stays open.
// spec: bif.stream.deviation.265
#[test]
fn a_redirection_reports_an_instance_once() {
    let dir = scratch("redirect-instance");
    let answer = dir.rexx(
        "call on notready name nr\n\
         told = 0\n\
         lines = .array~new\n\
         do 1000; lines~append(copies('d', 99)); end\n\
         s = .stream~new('t')\n\
         address system 'cat; exit 3' with input using (lines) output using (s)\n\
         say 'one' told rc\n\
         e = .stream~new('u')\n\
         told = 0\n\
         address system 'tee /dev/stderr' with input using (lines) output using (s) error using (e)\n\
         say 'two' told\n\
         told = 0\n\
         address system 'tee /dev/stderr' with input using (lines) output using (s) error using (s)\n\
         say 'shared' told\n\
         exit\n\
         nr: told = told + 1\n\
         say condition('d')~right(1) condition('o')~result condition('o')~additional~state\n\
         return\n",
    );
    assert_eq!(
        answer,
        "t 1 ERROR\none 1 3\nt 1 ERROR\nu 1 ERROR\ntwo 2\nt 1 ERROR\nshared 1\n"
    );
}

/// A stream that the instruction names raises one `NOTREADY` as it is closed,
/// however many of its writes failed, and each of two such streams raises its
/// own. A trap of `SIGNAL ON` takes it after the command has ended and the other
/// stream is closed.
// spec: instr.address.with.stream.refused
#[test]
fn a_redirection_reports_a_named_stream_once() {
    let dir = scratch("redirect-once");
    let answer = dir.rexx(
        "call on notready name nr\n\
         told = 0\n\
         lines = .array~new\n\
         do 1000; lines~append(copies('d', 99)); end\n\
         address system 'cat; exit 3' with input using (lines) output stream 't'\n\
         say 'one' told rc\n\
         told = 0\n\
         address system 'tee /dev/stderr' with input using (lines) output stream 't' error stream 'u'\n\
         say 'two' told\n\
         call signalled\n\
         exit\n\
         nr: told = told + 1\n\
         say condition('o')~result condition('o')~additional~state\n\
         return\n\
         signalled: signal on notready\n\
         address system 'cat; echo done >&2' with input using (lines) output stream 't' error stream 'ended'\n\
         say 'not reached'\n\
         notready: say 'signalled' linein('ended')\n\
         return\n",
    );
    assert_eq!(
        answer,
        "ERROR:27 ERROR\none 1 3\nERROR:27 ERROR\nERROR:27 ERROR\ntwo 2\nsignalled done\n"
    );
}

/// `SysFileCopy` answers why it could not copy all of a file, whether the write
/// that is cut short is its last or not, and keeps the part it wrote.
// spec: util.sysfilecopy.deviation.265
#[test]
fn a_copy_that_does_not_fit_is_refused() {
    let dir = scratch("copy");
    for size in [LIMIT + 1, 100 * LIMIT] {
        let _ = fs::remove_file(dir.join("to"));
        fs::write(dir.join("from"), vec![b'x'; size]).expect("the source");
        assert_eq!(dir.rexx("say SysFileCopy('from', 'to')\n"), "27\n");
        assert_eq!(fs::read(dir.join("to")).expect("the part").len(), LIMIT);
    }
    fs::write(dir.join("from"), vec![b'x'; LIMIT]).expect("the source");
    assert_eq!(dir.rexx("say SysFileCopy('from', 'to')\n"), "0\n");
    assert_eq!(fs::read(dir.join("to")).expect("the copy").len(), LIMIT);
}

/// `SysFileMove` across file systems copies, and a copy that does not fit
/// changes nothing: the source stays and the target is not made. `/dev/shm` is
/// a file system of its own; where it is not, the test fails saying so.
// spec: util.sysfilemove.fail
// spec: util.sysfilemove.deviation.265
#[test]
fn a_move_that_does_not_fit_keeps_the_source() {
    let dir = scratch("move");
    let there = Scratch::new(Path::new("/dev/shm"), "move");
    let device = |path: &Path| fs::metadata(path).expect("a directory").dev();
    assert_ne!(
        device(&dir.0),
        device(&there.0),
        "/dev/shm and {} are one file system, where a move copies nothing",
        dir.0.display()
    );
    let content: Vec<u8> = (0..=LIMIT)
        .map(|at| u8::try_from(at % 251).expect("a byte"))
        .collect();
    fs::write(dir.join("from"), &content).expect("the source");
    let to = there.join("to");
    let program = format!("say SysFileMove('from', '{}')\n", to.display());
    assert_eq!(dir.rexx(&program), "27\n");
    assert!(
        fs::read(dir.join("from")).expect("the source stays") == content,
        "the source has all of its bytes"
    );
    assert!(!to.exists(), "no part of the file is left at the target");
}

/// A program whose image is larger than `size` bytes.
fn large_program(dir: &Scratch, size: usize) {
    let line = format!("say '{}'\n", "x".repeat(90));
    fs::write(dir.join("large.rex"), line.repeat(size / 90 + 1)).expect("the program");
}

fn rexxc(dir: &Scratch, output: &str) -> Output {
    dir.limited(env!("CARGO_BIN_EXE_rexxc"), &["large.rex", output, "-s"])
}

fn assert_unwritable(output: &Output, name: &str) {
    assert_eq!(output.status.code(), Some(253), "{output:?}");
    let report = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        report.contains("Error 3.902:") && report.contains(name),
        "{report}"
    );
}

/// An output that does not fit leaves an existing file as it was, whether it
/// is shorter than the part that fits or longer than the image's part that
/// does, and leaves no file where there was none.
// spec: env.invocation.rexxc.output, env.invocation.deviation.277
#[test]
fn an_output_that_does_not_fit_leaves_the_file_as_it_was() {
    let dir = scratch("rexxc-full");
    large_program(&dir, 2 * LIMIT);
    for old in [b"".to_vec(), b"old\n".to_vec(), vec![b'o'; LIMIT]] {
        fs::write(dir.join("out"), &old).expect("the old output");
        assert_unwritable(&rexxc(&dir, "out"), "out");
        assert!(
            fs::read(dir.join("out")).expect("the old output stays") == old,
            "a file of {} bytes is as it was",
            old.len()
        );
    }
    assert_unwritable(&rexxc(&dir, "new"), "new");
    assert!(!dir.join("new").exists(), "no file is left");
    std::os::unix::fs::symlink("nowhere", dir.join("link")).expect("a link");
    assert_unwritable(&rexxc(&dir, "link"), "link");
    assert!(
        fs::symlink_metadata(dir.join("link")).is_ok() && !dir.join("nowhere").exists(),
        "the link stays, and the file it names is not made"
    );
}

/// An output that can be written replaces the content of the file, whatever
/// its size was, and the file stays the one it was.
// spec: env.invocation.rexxc.output
#[test]
fn an_output_replaces_the_content_of_the_file() {
    let dir = scratch("rexxc-replace");
    fs::write(dir.join("large.rex"), "say 1\n").expect("the program");
    assert!(rexxc(&dir, "fresh").status.success());
    let image = fs::read(dir.join("fresh")).expect("the image");
    assert!(image.len() < LIMIT, "the image fits");
    for size in [0, 4, image.len(), LIMIT] {
        fs::write(dir.join("out"), vec![b'o'; size]).expect("the old output");
        fs::set_permissions(dir.join("out"), fs::Permissions::from_mode(0o640)).expect("its mode");
        let _ = fs::remove_file(dir.join("other"));
        fs::hard_link(dir.join("out"), dir.join("other")).expect("another name");
        assert!(rexxc(&dir, "out").status.success(), "over {size} bytes");
        assert!(
            fs::read(dir.join("other")).expect("the output") == image,
            "over {size} bytes, under its other name"
        );
        let mode = fs::metadata(dir.join("out")).expect("the output").mode();
        assert_eq!(mode & 0o777, 0o640);
    }
}

/// A pipe is written as it comes, and one that nobody reads to its end is an
/// output that cannot be written, which stays where it was.
// spec: env.invocation.rexxc.output
#[test]
fn an_output_that_is_a_pipe_is_not_removed() {
    let dir = scratch("rexxc-pipe");
    // More than a pipe holds, so that `rexxc` still writes when its reader
    // goes away.
    large_program(&dir, 1 << 20);
    let made = Command::new("mkfifo")
        .arg(dir.join("pipe"))
        .status()
        .expect("mkfifo starts");
    assert!(made.success());
    let pipe = dir.join("pipe");
    let reader = std::thread::spawn(move || {
        let mut first = [0; 1];
        fs::File::open(pipe)
            .and_then(|mut pipe| pipe.read_exact(&mut first))
            .expect("the image starts");
    });
    assert_unwritable(&rexxc(&dir, "pipe"), "pipe");
    reader.join().expect("the reader ends");
    assert!(
        fs::symlink_metadata(dir.join("pipe"))
            .expect("the pipe stays")
            .file_type()
            .is_fifo()
    );
}

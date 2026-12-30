//! What opening and positioning do where only a program shows it.

use correxxt_core::{Body, Decoded, Heap, NativeState, ObjRef, StreamState};

use super::OpenedStreams;
use super::opening::shares_offset;
use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// A path for `test` that no other call answers, also in another run of the tests.
fn own_path(test: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("rexx-stream-{}-{call}-{test}", std::process::id()))
}

/// What `source` prints. In it, `f` is the name of a file of `test`'s own, which isn't there when
/// the program starts and goes when it has ended.
fn printed(test: &str, source: &str) -> String {
    let path = own_path(test);
    let _ = std::fs::remove_file(&path);
    let text = format!("f = '{}'\n{source}", path.display()).into_bytes();
    let once = run_program("/t.rex", text.clone(), Invocation::none());
    let _ = std::fs::remove_file(&path);
    // Nothing that a stream method makes may be freed while it is still in use.
    let collecting = run_program_collect_every_alloc("/t.rex", text, Invocation::none());
    let _ = std::fs::remove_file(&path);
    let stderr = String::from_utf8_lossy(&once.stderr);
    assert_eq!(once.exit_code, 0, "{stderr}");
    assert_eq!(collecting.stdout, once.stdout, "with collections");
    String::from_utf8(once.stdout).expect("the programs print text")
}

/// The options of an OPEN are gone when the next one fails or the stream is closed, and the next use
/// opens it with none (`r[bif.stream.open.again]`, `r[bif.index.stream.lifetime]`).
#[test]
fn a_use_after_an_open_has_ended_has_none_of_its_options() {
    let out = printed(
        "options-gone",
        "s = .stream~new(f)
s~lineout('one'); s~lineout('two')
say s~open('append binary reclength 2') s~query('position write line')
call refused s
say s~linein s~charout('X', 1) s~query('position write')
s~close
say s~linein s~open('append') s~close s~seek('1 write') s~charout('Y') s~linein
s~close
exit
refused: signal on syntax
  arg(1)~open('bogus')
syntax: say condition('o')~code arg(1)~state '['arg(1)~query('position')']'
  return
",
    );
    assert_eq!(
        out, "READY: 5\n93.0 UNKNOWN []\none 0 2\nXne READY: READY: 1 0 Yne\n",
        "the line of text shows the records gone, and the write at 1 the APPEND"
    );
}

/// A record's place is counted in 63 bits, and one that doesn't fit is below 1
/// (`r[bif.stream.deviation.59]`).
#[test]
fn a_record_past_63_bits_is_no_place() {
    let out = printed(
        "far-record",
        "s = .stream~new(f)
say s~open('both binary reclength 3') s~charout('abcdefghij')
do line over 2, 9223372036854775807, 4611686018427387905
  say s~seek(line 'line') s~description s~query('position') s~query('position write')
end
say s~open('both binary reclength 18446744073709551615')
say s~seek('1 line') s~seek('2 read line') s~state
s~close
",
    );
    assert_eq!(
        out,
        "READY: 0\n2 READY: 4 4\n0 NOTREADY:EOF 4 4\n0 NOTREADY:EOF 4 4\nREADY:\n1 0 NOTREADY\n"
    );
}

/// A program that prints what `calls`, an array of LINEIN and LINEOUT with `line` in them, do for
/// each of `lines` in records of three: the answer, the state, whether NOTREADY was raised, the
/// four positions, and what the CLOSE and the file have to say afterwards.
fn far_records(lines: &str, calls: &str) -> String {
    format!(
        "say charout(f, 'abcdefghijkl') stream(f, 'c', 'close')
do line over {lines}
  do call over {calls}
    s = .stream~new(f)~~open('both binary reclength 3'); s~linein
    x = stream(f, 'c', 'open both binary reclength 3'); x = linein(f)
    interpret 'call one \"s~'call'\"'
    interpret 'call one \"'call~changestr('(', '(f, ')'\"'
    say s~state s~description '|' places(s) '|' stream(f, 's') places(f)
    say s~close stream(f, 'c', 'close') charin(f, 1, 99) stream(f, 'c', 'close')
  end
end
exit
places: use arg of
  if of~isA(.stream) then parse value of~query('position read') of~query('position write') -
    of~query('position read line') of~query('position write line') with text
  else parse value stream(of, 'c', 'query position read') -
    stream(of, 'c', 'query position write') stream(of, 'c', 'query position read line') -
    stream(of, 'c', 'query position write line') with text
  return text
one: call on notready
  raised = 0
  interpret 'answer =' arg(1)
  say '<'answer'>' raised
  return
notready: raised = 1
  return
"
    )
}

/// LINEIN and LINEOUT refuse a record that starts where 63 bits don't hold it, as SEEK does: they
/// leave `NOTREADY:EOF`, the positions and the file as it was (`r[bif.stream.deviation.275]`).
// spec: bif.stream.deviation.275
#[test]
fn a_record_past_63_bits_is_neither_read_nor_written() {
    let lines = [
        "3074457345618258604",
        "6148914691236517206",
        "6148914691236517207",
        "9223372036854775807",
    ];
    let calls = [
        ("lineout('xyz', line)", "1"),
        ("lineout(, line)", "1"),
        ("linein(line)", ""),
        ("linein(line, 0)", ""),
    ];
    for (call, answer) in calls {
        let out = printed(
            "far-read-and-write",
            &far_records(
                &format!("({})", lines.join(", ")),
                &format!("(\"{call}\", \"{call}\")"),
            ),
        );
        let once = format!(
            "<{answer}> 1\n<{answer}> 1\nNOTREADY NOTREADY:EOF | 4 13 2 5 | NOTREADY 4 13 2 5\n\
             READY: READY: abcdefghijkl READY:\n"
        );
        assert_eq!(out, format!("0 READY:\n{}", once.repeat(8)), "{call}");
    }
}

/// A record that starts where the file system has no place for it is an error at once, and a LINEOUT
/// leaves nothing for the CLOSE to write. A LINEIN has moved the read position there, and one of no
/// lines needs no more than that. A file system that takes the place has nothing to refuse.
// spec: bif.stream.deviation.255
#[test]
fn a_record_past_the_largest_file_is_an_error() {
    use std::io::{Seek, SeekFrom};
    let line = 3_074_457_345_618_258_603_u64;
    let start = (line - 1) * 3 + 1;
    let path = own_path("largest");
    let mut file = std::fs::File::create(&path).expect("the file opens");
    let refused = file.seek(SeekFrom::Start(start - 1)).err();
    let _ = std::fs::remove_file(&path);
    let Some(number) = refused.and_then(|error| error.raw_os_error()) else {
        return;
    };
    for (call, answer) in [
        ("lineout('xyz', line)", "<1> 1"),
        ("lineout(, line)", "<1> 1"),
        ("linein(line)", "<> 1"),
        ("linein(line, 0)", "<> 0"),
    ] {
        let out = printed(
            "largest-file",
            &far_records(
                &format!("({line}, {line})"),
                &format!("(\"{call}\", \"{call}\")"),
            ),
        );
        let read = call.starts_with("linein");
        let places = if read {
            format!("{start} 13 {line} 5")
        } else {
            "4 13 2 5".to_owned()
        };
        let mut lines = out.lines();
        assert_eq!(lines.next(), Some("0 READY:"));
        for _ in 0..4 {
            assert_eq!(lines.next(), Some(answer), "{call}");
            assert_eq!(lines.next(), Some(answer), "{call}, the function");
            let state = lines.next().expect("the states are printed");
            let word = if call == "linein(line, 0)" {
                assert!(state.starts_with("READY READY: |"), "{call}: {state}");
                "READY"
            } else {
                let error = format!("ERROR ERROR:{number} ");
                assert!(state.starts_with(&error), "{call}: {state}");
                "ERROR"
            };
            let positions = format!("| {places} | {word} {places}");
            assert!(state.ends_with(&positions), "{call}: {state}");
            assert_eq!(
                lines.next(),
                Some("READY: READY: abcdefghijkl READY:"),
                "{call}"
            );
        }
        assert_eq!(lines.next(), None);
    }
}

/// The condition holds the stream and its name as the program wrote it, and the method goes on
/// with the answer (`r[class.stream.notready]`, `r[cond.notready.information]`).
#[test]
fn a_failed_open_raises_notready_with_the_stream() {
    let out = printed(
        "notready",
        "call on notready
s = .stream~new(f'/none')
answer = s~open('read')
say answer s~state
exit
notready: o = condition('o')
  say (o~additional == s) (o~description == f'/none') (o~result == 'ERROR:2') answer
  return
",
    );
    // The command and its assignment have ended when the trap runs.
    assert_eq!(out, "1 1 1 ERROR:2\nERROR:2 ERROR\n");
}

/// The host's number for a count that fails is the answer and the state of a query, and the state
/// after a SEEK that answers 0 (`r[bif.stream.query.position]`, `r[bif.stream.seek.line]`). An OPEN
/// takes the mode that it names, whatever the descriptor's is (`r[bif.stream.handle]`), so this
/// stream has a file that every read of fails. Its positions by character need none.
#[cfg(unix)]
#[test]
fn a_count_of_lines_that_fails_is_an_error() {
    use std::os::fd::AsRawFd;
    let path = own_path("count");
    std::fs::write(&path, "one\ntwo\nthree").expect("the file is written");
    let writing = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("the file opens");
    let out = printed(
        "handle",
        &format!(
            "s = .stream~new('HANDLE:{}')
say s~open('read') s~query('position line') s~seek('<0') s~seek(9) s~query('position')
say s~query('position line') '|' s~state
do to over '=2', '+1', '<1'
  say s~seek(9) s~seek(to 'line') s~description~word(1) s~query('position')
end
",
            writing.as_raw_fd()
        ),
    );
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        out,
        "READY: 1 14 9 9\nERROR:9 Bad file descriptor | ERROR\n9 0 ERROR:9 9\n9 0 ERROR:9 9\n\
         9 0 ERROR:9 9\n"
    );
}

/// An OPEN for writing doesn't wait for a reader, and a transient stream is at 1 whatever is asked.
#[cfg(unix)]
#[test]
fn a_named_pipe_opens_at_once_and_has_no_positions() {
    let out = printed(
        "pipe",
        "address system 'mkfifo' f
s = .stream~new(f)
say s~open('write') s~lineout('one') s~query('streamtype')
say s~query('position') s~query('position sys') s~query('position write line')
say s~close
address system 'rm' f
",
    );
    assert_eq!(out, "READY: 0 TRANSIENT\n1 1 1\nREADY:\n");
}

/// A record that starts beyond 63 bits is neither written nor read, and nothing moves. The products
/// of these lines and the length of a record come out as 3, 0 and -2 where only 64 bits are kept.
// spec: bif.stream.deviation.275
#[test]
fn a_record_beyond_63_bits_is_refused() {
    let out = printed(
        "refused-record",
        "do line over 6148914691236517207, 6148914691236517206, 9223372036854775807
  call sysfiledelete f; call charout f, 'abcdef'; call stream f, 'c', 'close'
  s = .stream~new(f); s~open('both binary reclength 3'); s~linein
  call on notready
  hit = 0; w = s~lineout('x', line); say w s~state hit s~query('position write')
  hit = 0; r = s~linein(line); say '['r']' s~state hit s~query('position read') s~linein
  call off notready
  s~close; say charin(f, 1, 9); call stream f, 'c', 'close'
end
exit
notready: hit = 1; return
",
    );
    assert_eq!(
        out,
        "1 NOTREADY 1 7\n[] NOTREADY 1 4 def\nabcdef\n".repeat(3)
    );
}

/// What was written before a SEEK is in the file when it returns, whether or not it moved
/// anything, so that another stream or a command finds it there.
#[test]
fn a_seek_leaves_what_was_written_in_the_file() {
    let out = printed(
        "seek-writes",
        "s = .stream~new(f)
say s~open('write replace') s~lineout('data') s~seek('1 write') .stream~new(f)~query('size')
say s~charout('late', 6) s~seek(0) .stream~new(f)~query('size')
s~close
",
    );
    assert_eq!(out, "READY: 0 1 5\n0 0 9\n");
}

/// A SEEK that names neither position opens a closed stream and sets both, but only the position
/// that the last OPEN gave one that was open for reading or writing only (`r[bif.stream.seek]`).
#[test]
fn a_seek_of_a_closed_stream_goes_by_how_it_was_open() {
    let out = printed(
        "seek-closed",
        "s = .stream~new(f)~~open('write'); s~charout('0123456789ab'); s~close
say s~seek('3') s~query('position') s~query('position write') s~charin s~close
s~open('write'); s~close
say s~seek('-1') s~query('position') s~query('position write') s~close
s~open('read'); s~close
say s~seek('3') s~query('position') s~query('position write') s~charin s~close
s~open('both'); s~close
say s~seek('3') s~query('position') s~query('position write') s~charin s~close
say .stream~new(f)~~seek('3')~charin
",
    );
    assert_eq!(
        out,
        "3 1 3 0 READY:\n12 1 12 READY:\n3 3 13 2 READY:\n3 3 3 2 READY:\n2\n"
    );
}

/// REPLACE empties a file that can be written and not read, as any other, and the write position
/// is at its start (`r[bif.stream.open.write-only]`).
#[cfg(unix)]
#[test]
fn replace_empties_a_file_that_can_only_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let path = own_path("write-only");
    std::fs::write(&path, "abcdef").expect("the file is written");
    let allow = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
    allow(0o200).expect("the file is ours");
    let out = run_program(
        "/t.rex",
        format!(
            "s = .stream~new('{}')\nsay s~open('write replace') s~query('position write')\n\
             say s~charout('X') s~close\n",
            path.display()
        )
        .into_bytes(),
        Invocation::none(),
    );
    allow(0o600).expect("the file is ours");
    let left = std::fs::read(&path).expect("the file can be read now");
    let _ = std::fs::remove_file(&path);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "READY: 1\n0 READY:\n");
    assert_eq!(left, b"X");
}

/// A SEEK of a program's own stream on standard output moves the offset that all of the program's
/// output shares, and one of the read position, or one that fails, leaves it. A program here has no
/// standard output of its own, so a file stands for it.
#[test]
fn a_seek_of_standard_output_moves_what_is_written_next() {
    use super::opening::mode_for;
    use super::options::{Access, SeekOptions};
    use super::seeking::seek_standard_output;
    use correxxt_core::OpenFile;
    use std::io::Write;

    let path = own_path("stdout");
    // The seek, its answer, and what the stream's `X` and another writer's `Y` leave of `ab`, a
    // line end and `cd`.
    let after_own = [
        ("1 write", Some(1), "XY\ncd"),
        ("2", Some(2), "aXYcd"),
        ("-1 write", Some(5), "ab\ncXY"),
        ("9 write", Some(9), "ab\ncd\0\0\0XY"),
        ("2 write line", Some(2), "ab\nXY"),
        ("1 read", Some(1), "ab\ncdXY"),
        ("2 read line", Some(2), "ab\ncdXY"),
        ("0 write", None, "ab\ncdXY"),
        ("<9", None, "ab\ncdXY"),
    ];
    // The same where the other writer wrote the data, and the stream nothing yet.
    let after_other = [
        ("1 write", Some(1), "XY\ncd"),
        ("2", Some(2), "aXYcd"),
        ("<0 write", Some(6), "ab\ncdXY"),
    ];
    // A stream that has written nothing starts at 1 unless a SEEK moves it.
    let unmoved = [("1 read", Some(1), "ab\ncdXY"), ("0", None, "ab\ncdXY")];
    let check = |own: bool, rows: &[(&str, Option<i64>, &str)]| {
        for (seek, answer, left) in rows {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&path)
                .expect("the file opens");
            let mut other = file.try_clone().expect("the descriptor is duplicated");
            let mut open = OpenFile::standard_output(file);
            if own {
                open.write_standard_output(b"ab\ncd").expect("a write");
            } else {
                other.write_all(b"ab\ncd").expect("a write");
            }
            let options = SeekOptions::parse(seek.as_bytes()).expect("the options are right");
            let offset = options.offset.expect("there is an offset");
            let moved = seek_standard_output(&mut open, mode_for(Access::Both), options, offset);
            assert_eq!(moved.ok(), *answer, "{seek}");
            open.write_standard_output(b"X").expect("a write");
            let next = left.find('Y').expect("every row has it") + 1;
            assert_eq!(
                open.write_position,
                crate::lines::memory_count(next),
                "{seek}"
            );
            open.flush().expect("a flush");
            other.write_all(b"Y").expect("a write");
            let file = std::fs::read_to_string(&path).expect("the file is text");
            assert_eq!(file, *left, "{seek}, own: {own}");
        }
    };
    check(true, &after_own);
    check(false, &after_other);
    check(false, &unmoved);
    let _ = std::fs::remove_file(&path);
}

/// The lines of standard output are counted though its file is open for writing only, and the
/// offset that the program's output shares stays (`r[bif.stream.query.position]`).
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
#[test]
fn the_lines_of_standard_output_are_counted_in_its_file() {
    use super::query::line_of_output;
    use std::io::{Seek, Write};

    let path = own_path("output-lines");
    let mut file = std::fs::File::create(&path).expect("the file opens");
    file.write_all(b"one\ntwo\nabc").expect("a write");
    let line = |file: &mut std::fs::File, position| {
        line_of_output(file, position).expect("the lines are counted")
    };
    assert_eq!(line(&mut file, 1), 1);
    assert_eq!(line(&mut file, 5), 2);
    assert_eq!(line(&mut file, 12), 3);
    assert_eq!(file.stream_position().expect("a position"), 11);
    let _ = std::fs::remove_file(&path);
}

/// A FIFO of `test`'s own, made with `mkfifo`.
#[cfg(unix)]
fn own_fifo(test: &str) -> std::path::PathBuf {
    let path = own_path(test);
    let _ = std::fs::remove_file(&path);
    let made = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "a FIFO");
    path
}

/// What a halted FIFO open does to its helper, here on the test's own thread: signals it until it
/// has stopped.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "a pause between two signals to the helper"
)]
fn halt_until_stopped(shared: &std::sync::Mutex<super::FifoShared>) {
    super::fifo_shared(shared).halting = true;
    loop {
        {
            let state = super::fifo_shared(shared);
            if state.done {
                return;
            }
            if let Some(interrupter) = state.interrupter.as_ref() {
                interrupter.interrupt();
            }
        }
        std::thread::sleep(super::FIFO_HALT_PAUSE);
    }
}

/// A halt breaks off the helper's open of a FIFO no writer has opened, and the helper stops with
/// nothing opened, so that no reader of the FIFO is left behind: a writer that opens it without
/// waiting then finds none (`ENXIO`), and another program's reader isn't woken by a writer of
/// ours (`bif.stream.deviation.280`).
#[cfg(unix)]
#[test]
fn a_halted_fifo_open_leaves_no_reader_behind() {
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::sync::{Arc, Mutex};
    let path = own_fifo("halted-open");
    let shared = Arc::new(Mutex::from(super::FifoShared::default()));
    let mark = crate::builtin::rxsock::EndMark::unregistered();
    let (helper_shared, helper_path, helper_mark) =
        (Arc::clone(&shared), path.clone(), Arc::clone(&mark));
    let helper = std::thread::spawn(move || {
        super::open_fifo_on_helper(&helper_path, &helper_shared, &helper_mark);
    });
    // The helper is inside its open once the FIFO has a reader that waits; a writer that does not
    // wait would then succeed, so the test asks nothing of the FIFO before the halt.
    while super::fifo_shared(&shared).interrupter.is_none() {
        std::thread::yield_now();
    }
    halt_until_stopped(&shared);
    helper.join().expect("the helper ends");
    assert!(
        super::fifo_shared(&shared).answer.is_none(),
        "nothing was opened"
    );
    let writer = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        writer.err().and_then(|error| error.raw_os_error()),
        Some(libc::ENXIO),
        "no reader is left"
    );
    assert!(mark.ended(), "a broken-off open wakes the halted activity");
}

/// What `source` prints, and what [`crate::lines::file_work`] says of its run. In it, `f` is the
/// name of a file that holds `data`.
fn file_work(test: &str, data: &[u8], source: &str) -> (String, usize, usize) {
    let path = own_path(test);
    std::fs::write(&path, data).expect("the data is written");
    let text = format!("f = '{}'\n{source}", path.display()).into_bytes();
    // The counts are those of one thread, so the run gets its own.
    let (outcome, (bytes, sizes)) = std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let outcome = crate::execute_on(
                b"/t.rex",
                text,
                false,
                Invocation::none(),
                Some(crate::INTERPRETER_STACK_BYTES),
            );
            (outcome, crate::lines::file_work())
        })
        .expect("the interpreter thread")
        .join()
        .expect("the run did not panic");
    let _ = std::fs::remove_file(&path);
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    let printed = String::from_utf8(outcome.stdout).expect("the programs print text");
    (printed, bytes, sizes)
}

/// A walk over the lines of a file reads the file once to count them. No later LINES reads a line
/// again that a LINEIN has just read, and each asks for the size of the file once. The file is too
/// large for the checks of a debug build, which read more.
#[test]
fn a_walk_over_lines_counts_them_once() {
    const ROWS: usize = 4096;
    let mut data = b"twenty characters..\n".repeat(ROWS - 1);
    data.extend_from_slice(b"no line end");
    let length = data.len() - (ROWS - 1);
    let summed = format!("{ROWS} {length}\n");

    let (out, bytes, sizes) = file_work(
        "walk-lines",
        &data,
        "s = .stream~new(f); n = 0; m = 0
do while s~lines > 0; n += 1; m += s~linein~length; end
say n m
",
    );
    assert_eq!(out, summed);
    assert_eq!(bytes, data.len(), "bytes read beside the lines themselves");
    assert_eq!(sizes, 1 + ROWS + 1, "one size for the OPEN and each LINES");

    let (out, bytes, _) = file_work(
        "walk-array",
        &data,
        "s = .stream~new(f); a = s~arrayin
say a~items a~makestring('line', '')~length s~lines s~query('position read line')
",
    );
    assert_eq!(out, format!("{ROWS} {length} 0 {ROWS}\n"));
    assert_eq!(bytes, data.len(), "bytes read beside the lines of arrayIn");

    // The seek to each line looks at the character before the mark, and no more.
    let (out, bytes, _) = file_work(
        "walk-numbers",
        &data,
        "s = .stream~new(f); n = 0; m = 0
do i = 1 to s~lines; n += 1; m += s~linein(i)~length; end
say n m
",
    );
    assert_eq!(out, summed);
    assert_eq!(bytes, data.len() + ROWS - 1, "bytes read to find each line");

    // A write drops the count, and the next LINES makes it again in one read of the file.
    let (out, bytes, _) = file_work(
        "walk-append",
        &data,
        "s = .stream~new(f); s~open('both'); m = 0
do 9; m += s~lines; m += s~linein~length; s~lineout('nineteen characters'); end
say m
",
    );
    let grown: usize = (0..9).map(|lines| data.len() + 20 * lines).sum();
    // The first line written ends the last one, and each later one makes up for the line just read.
    assert_eq!(out, format!("{}\n", ROWS + 8 * (ROWS - 1) + 9 * 19));
    assert_eq!(
        bytes, grown,
        "bytes read to count the lines after each write"
    );
}

/// Streams that a test opens and closes one by one, all on one file.
struct Streams {
    interp: Box<crate::Interp>,
    path: std::path::PathBuf,
}

impl Streams {
    fn new(test: &str) -> Streams {
        let path = own_path(test);
        std::fs::write(&path, b"0123456789").expect("the file is written");
        let mut interp = crate::Interp::new();
        interp
            .bootstrap_library()
            .expect("the library bootstrap runs");
        Streams { interp, path }
    }

    /// A stream that has the file open.
    fn opened(&mut self) -> ObjRef {
        let name = self.path.display().to_string().into_bytes();
        let stream = self
            .interp
            .new_stream_object(&name)
            .expect("the stream is made");
        self.interp.roots.activity_mut().push_temp(stream);
        // A collection takes it at once, as no UNINIT has to run first.
        self.interp.heap.clear_uninit_all(&[stream]);
        self.open(stream);
        stream
    }

    fn open(&mut self, stream: ObjRef) {
        let opened = super::ensure_open(&mut self.interp, stream, false, b"");
        assert!(opened.expect("the open raises nothing"));
    }

    fn close(&mut self, stream: ObjRef) {
        super::close_stream(&mut self.interp, stream).expect("the stream closes");
    }

    /// How many streams are held after `pair` has been opened again a thousand times each, one of
    /// them open at any time.
    fn held_after_opens(&mut self, pair: [ObjRef; 2]) -> usize {
        for _ in 0..1000 {
            for stream in pair {
                self.close(stream);
                self.open(stream);
            }
        }
        self.interp.opened_streams.len()
    }
}

/// An open of a descriptor visits the streams that are open, and not each that a program has opened:
/// one that was opened again is held once, and one that is closed or collected goes.
#[test]
fn the_streams_held_are_those_that_are_open() {
    const MANY: usize = 40;
    let mut streams = Streams::new("streams-held");
    let pair = [streams.opened(), streams.opened()];
    assert!(streams.held_after_opens(pair) <= OpenedStreams::FEW);

    let open: Vec<ObjRef> = (0..MANY).map(|_| streams.opened()).collect();
    assert!(streams.held_after_opens(pair) >= MANY, "these are open");
    for stream in open {
        streams.close(stream);
    }
    assert!(streams.held_after_opens(pair) <= OpenedStreams::FEW);

    let temps = streams.interp.roots.activity().temps_len();
    for _ in 0..MANY {
        streams.opened();
    }
    streams.interp.roots.activity_mut().truncate_temps(temps);
    streams.interp.collect_now();
    assert!(streams.held_after_opens(pair) <= OpenedStreams::FEW);

    streams
        .interp
        .opened_streams
        .share(&mut streams.interp.heap);
    assert_eq!(streams.interp.opened_streams.len(), 0);
    let _ = std::fs::remove_file(&streams.path);
}

/// A stream object with a file of its own open, which belongs at byte 4 and is at byte 0.
fn own_offset(heap: &mut Heap, path: &std::path::Path) -> ObjRef {
    let file = std::fs::File::open(path).expect("the file opens");
    let mut open = correxxt_core::OpenFile::new(file, 1, false, true).with_own_offset();
    open.leave_at(4);
    let mut state = StreamState::new(Vec::new(), Box::default());
    state.open = Some(open);
    heap.alloc(Body::Instance {
        class: ObjRef::NIL,
        behaviour: correxxt_core::BehaviourHandle::new(0),
        name: None,
        pools: correxxt_core::ScopePools::new(),
        own: None,
        native: Some(Box::new(NativeState::Stream(Box::new(state)))),
    })
}

/// The byte where the descriptor of a stream is.
fn descriptor_at(heap: &mut Heap, stream: ObjRef) -> u64 {
    use std::io::Seek;
    let open = super::opening::open_file(heap, stream).expect("the stream is open");
    let mut file = open.file();
    file.stream_position().expect("the file has a position")
}

/// Every stream that was added has its descriptor put where it belongs. The one that has taken the
/// place of a collected stream in the heap is another stream.
#[test]
fn a_collected_stream_does_not_stand_for_the_next_in_its_slot() {
    let path = own_path("stream-slot");
    std::fs::write(&path, b"0123456789").expect("the file is written");
    let mut interp = crate::Interp::new();
    // So that the next slot freed is the first one taken.
    interp.collect_now();

    let collected = own_offset(&mut interp.heap, &path);
    interp.opened_streams.add(&mut interp.heap, collected);
    interp.collect_now();
    let next = own_offset(&mut interp.heap, &path);
    let slot = |stream: ObjRef| match stream.decode() {
        Decoded::Heap { slot, .. } => slot,
        other => panic!("a heap object, not {other:?}"),
    };
    assert_eq!(slot(next), slot(collected));
    interp.opened_streams.share(&mut interp.heap);
    assert_eq!(descriptor_at(&mut interp.heap, next), 0);

    let other = own_offset(&mut interp.heap, &path);
    interp.opened_streams.add(&mut interp.heap, next);
    interp.opened_streams.add(&mut interp.heap, other);
    interp.opened_streams.share(&mut interp.heap);
    assert_eq!(descriptor_at(&mut interp.heap, next), 4);
    assert_eq!(descriptor_at(&mut interp.heap, other), 4);
    let _ = std::fs::remove_file(&path);
}

/// The files that can be on a descriptor that the process has already: a `HANDLE:n` stream's, and
/// where an open of `/dev/fd/n` can duplicate descriptor `n`, one of such a path.
#[test]
fn a_path_can_name_a_descriptor() {
    let duplicated = cfg!(not(any(target_os = "linux", target_os = "android")));
    for (path, named) in [
        ("/dev/fd/5", duplicated),
        ("/dev/stdin", duplicated),
        ("/tmp/dev/fd/5", false),
        ("data.txt", false),
    ] {
        assert_eq!(shares_offset(false, path.as_bytes()), named, "{path}");
    }
    assert!(shares_offset(true, b"HANDLE:5"));
}

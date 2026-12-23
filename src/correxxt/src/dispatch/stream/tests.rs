//! What opening and positioning do where only a program shows it.

use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What `source` prints. In it, `f` is the name of a file of `test`'s own, which isn't there when
/// the program starts and goes when it has ended.
fn printed(test: &str, source: &str) -> String {
    let path = std::env::temp_dir().join(format!("rexx-stream-{}-{test}", std::process::id()));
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
    let path = std::env::temp_dir().join(format!("rexx-stream-{}-count", std::process::id()));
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
#[test]
fn a_record_beyond_63_bits_is_refused() {
    let out = printed(
        "far-record",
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

//! The positions of a program's own stream on standard output that is a file, which only a process
//! of its own shows.

#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Stdio};

#[path = "support/oracle_runtime.rs"]
mod oracle_runtime;

/// How the file is opened that standard output goes to, and what it holds then.
#[derive(Clone, Copy, Debug)]
enum Output {
    /// As by `>`: emptied, and for writing only.
    Emptied,
    /// As by `1<>`: also for reading, with the data that it had.
    Kept,
    /// As by `>>`: every write goes to the end.
    Appended,
}

const OUTPUTS: [Output; 3] = [Output::Emptied, Output::Kept, Output::Appended];

/// Runs `source` with standard output going to a file that held `data`, and answers what the file
/// and standard error hold in the end.
fn left_by(source: &str, output: Output, data: &str) -> (String, String) {
    left_by_on(source, output, data, false)
}

/// Whether the comparisons with the oracle run (`REXX_CORPUS_GATE`).
fn gate_mode() -> bool {
    std::env::var("REXX_CORPUS_GATE").is_ok_and(|value| !value.is_empty() && value != "0")
}

/// [`left_by`] on this crate's `rexx`, or on the oracle's where `oracle`.
fn left_by_on(source: &str, output: Output, data: &str, oracle: bool) -> (String, String) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let name = format!("rexx-output-positions-{}-{call}", std::process::id());
    let program = std::env::temp_dir().join(format!("{name}.rex"));
    let path = std::env::temp_dir().join(format!("{name}.out"));
    std::fs::write(&program, source).expect("the program is written");
    std::fs::write(&path, data).expect("the data is written");
    let mut options = std::fs::OpenOptions::new();
    match output {
        Output::Emptied => options.write(true).truncate(true),
        Output::Kept => options.read(true).write(true),
        Output::Appended => options.append(true),
    };
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command.args(["-v", "8388608", "-s", "KILL", "60"]);
    if oracle {
        let root = Path::new(env!("REXX_ORACLE_ROOT"));
        command
            .arg(root.join("bin/rexx"))
            .env("LD_LIBRARY_PATH", root.join("lib"))
            .env("XDG_RUNTIME_DIR", oracle_runtime::dir());
    } else {
        command.arg(env!("CARGO_BIN_EXE_rexx"));
    }
    let ended = command
        .arg(&program)
        .stdin(Stdio::null())
        .stdout(options.open(&path).expect("the output file opens"))
        .stderr(Stdio::piped())
        .output()
        .expect("bounded-run starts");
    let left = std::fs::read(&path).expect("the output file is read");
    let _ = std::fs::remove_file(&program);
    let _ = std::fs::remove_file(&path);
    (
        String::from_utf8_lossy(&left).into_owned(),
        String::from_utf8_lossy(&ended.stderr).into_owned(),
    )
}

/// Each program begins with `s`, a stream of its own on standard output. What it leaves in a file
/// that was empty, however that is opened, and what it writes to standard error.
fn check(rows: &[(&str, &str, &str)]) {
    for (source, left, said) in rows {
        let source = format!("s = .stream~new('stdout')\n{source}\n");
        for output in [Output::Emptied, Output::Kept] {
            let (file, error) = left_by(&source, output, "");
            assert_eq!(file, *left, "{source}{output:?}, said: {error}");
            assert_eq!(error, *said, "{source}{output:?}");
        }
    }
}

/// What each program, begun as in [`check`], leaves in a file that held `old old old` and `zz`, for
/// each of [`OUTPUTS`].
fn check_outputs(rows: &[(&str, [&str; 3])]) {
    for (source, left) in rows {
        let source = format!("s = .stream~new('stdout')\n{source}\n");
        for (output, left) in OUTPUTS.into_iter().zip(left) {
            let (file, error) = left_by(&source, output, "old old old\nzz\n");
            assert_eq!(file, *left, "{source}{output:?}, said: {error}");
            assert_eq!(error, "", "{source}{output:?}");
        }
    }
}

/// Runs `source`, begun as in [`check`], for each line `n` from 1 to 5, with a file by `>`. `left` is
/// what the file holds for line 1, 2 and 3, and for lines 4 and 5.
fn check_lines(source: &str, left: [&str; 4]) {
    for (n, left) in (1..=5).zip(left.into_iter().chain([left[3]])) {
        let source = format!("n = {n}; s = .stream~new('stdout')\n{source}\n");
        let (file, error) = left_by(&source, Output::Emptied, "");
        assert_eq!(file, left, "{source}said: {error}");
        assert_eq!(error, "", "{source}");
    }
}

/// A SEEK of the write position moves the place that all output goes to (`r[bif.stream.seek]`).
#[test]
fn a_seek_moves_where_the_output_goes() {
    check(&[
        (
            "s~charOut('abc'); s~seek('1 write'); s~charOut('X')",
            "Xbc",
            "",
        ),
        ("say 'abcdef'; s~seek('1 write'); say 'YZ'", "YZ\ndef\n", ""),
    ]);
}

/// The start that a CHAROUT names is the write position (`r[bif.charout.start]`), whatever moved it
/// before, with or without a string (`r[bif.charout.position-only]`), and for every stream on
/// standard output.
#[test]
fn a_start_is_where_charout_writes() {
    check(&[
        (
            "s~charOut('abcde'); s~seek('3 write'); s~charOut('X', 1)",
            "Xbcde",
            "",
        ),
        (
            "s~charOut('abcde'); s~charOut(, 4); a = s~query('position write'); s~charOut('X')
.error~charOut(a s~query('position write'))",
            "abcXe",
            "4 5",
        ),
    ]);
    check_outputs(&[
        (
            "s~charOut('abcde'); s~charOut('X', 1); s~charOut('Y')",
            ["XYcde", "XYcdeld old\nzz\n", "old old old\nzz\nabcdeXY"],
        ),
        (
            "s~charOut('abcde'); s~charOut('X', 9)",
            [
                "abcde\0\0\0X",
                "abcdeld Xld\nzz\n",
                "old old old\nzz\nabcdeX",
            ],
        ),
        (
            "call charout , 'abcde'; call charout , 'X', 1; call charout 'stdout', 'Y', 4",
            ["XbcYe", "XbcYeld old\nzz\n", "old old old\nzz\nabcdeXY"],
        ),
    ]);
}

/// The line that a LINEOUT names is where it writes (`r[bif.lineout.line]`), and without a string
/// only the position is set (`r[bif.lineout.position-only]`). In a file that is open for writing
/// only, lines 1 and 2 are the start after two lines.
#[test]
fn a_line_is_where_lineout_writes() {
    check_outputs(&[
        (
            "s~lineOut('one'); s~lineOut('two'); s~seek('1 write'); s~lineOut('X', 2)",
            [
                "X\ne\ntwo\n",
                "one\nX\no\nold\nzz\n",
                "old old old\nzz\none\ntwo\nX\n",
            ],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut('X', 2); s~lineOut('Y')",
            [
                "X\nY\ntwo\n",
                "one\nX\nY\nold\nzz\n",
                "old old old\nzz\none\ntwo\nX\nY\n",
            ],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut(, 1); s~lineOut('Y')",
            [
                "Y\ne\ntwo\n",
                "Y\ne\ntwo\nold\nzz\n",
                "old old old\nzz\none\ntwo\nY\n",
            ],
        ),
    ]);
}

/// In a file that is open for writing only no line can be found. The line after those that the
/// stream has written with LINEOUT, or any after it, is where the last of them ended, and an earlier
/// one the start, from where they are counted anew (`r[bif.index.stream.counted.own]`).
// spec: bif.index.stream.counted.own
#[test]
fn a_line_past_those_written_follows_them_in_an_output_that_cannot_be_read() {
    // The file for line 1, for line 2, and for the rest.
    let rows = [
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n", "X\nY\ntwo\n", "one\ntwo\nX\nY\n"],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~seek('1 write'); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n", "X\nY\ntwo\n", "one\ntwo\nX\nY\n"],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~seek('6 write'); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n", "X\nY\ntwo\n", "one\ntwo\nX\nY\n"],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut(, n); s~lineOut('Y')",
            ["Y\ne\ntwo\n", "Y\ne\ntwo\n", "one\ntwo\nY\n"],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut(, n); say 'Y'",
            ["Y\ne\ntwo\n", "Y\ne\ntwo\n", "one\ntwo\nY\n"],
        ),
        (
            "s~lineOut('one'); s~lineOut('two'); s~lineOut('tre', 2); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n", "tre\nX\nY\n", "tre\nX\nY\n"],
        ),
        (
            "say 'one'; say 'two'; s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n"; 3],
        ),
        (
            "s~charOut('one'||'0a'x||'two'||'0a'x); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n"; 3],
        ),
        (
            "s = .stdout; s~lineOut('one'); s~lineOut('two'); s~lineOut('X', n); s~lineOut('Y')",
            ["X\nY\ntwo\n", "X\nY\ntwo\n", "one\ntwo\nX\nY\n"],
        ),
        (
            "s = .stream~new('HANDLE:1'); s~lineOut('one'); s~lineOut('two'); s~lineOut('X', n)
s~lineOut('Y')",
            ["X\nY\ntwo\n", "X\nY\ntwo\n", "one\ntwo\nX\nY\n"],
        ),
    ];
    for (source, [first, second, rest]) in rows {
        check_lines(source, [first, second, rest, rest]);
    }
}

/// SAY, `.stdout`, `.output`, and CHAROUT and LINEOUT that name no other stream write to one output
/// in a file by `>`. Its lines are those that a SAY or a LINEOUT has written, whatever a line holds,
/// and what else is written there is no line (`r[bif.index.stream.counted]`).
// spec: bif.index.stream.counted
#[test]
fn a_line_of_the_programs_own_output_counts_what_say_and_lineout_wrote() {
    let after_two = ["C\nB\n", "C\nB\n", "A\nB\nC\n", "A\nB\nC\n"];
    for lineout in [
        "call lineout , 'C', n",
        ".stdout~lineOut('C', n)",
        ".output~lineOut('C', n)",
        "call lineout 'stdout', 'C', n",
        "call lineout 'STDOUT:', 'C', n",
        "x = .stdout~seek('1 write'); call lineout , 'C', n",
        "call lineout , , n; say 'C'",
    ] {
        check_lines(&format!("say 'A'; say 'B'; {lineout}"), after_two);
    }
    for (source, left) in [
        (
            "call lineout , 'A'; say 'B'; say 'D'; call lineout , 'C', n",
            ["C\nB\nD\n", "C\nB\nD\n", "C\nB\nD\n", "A\nB\nD\nC\n"],
        ),
        (
            "say 'A'; say 'B'; call lineout , 'C'||'0a'x||'D'; call lineout , 'E', n",
            [
                "E\nB\nC\nD\n",
                "E\nB\nC\nD\n",
                "E\nB\nC\nD\n",
                "A\nB\nC\nD\nE\n",
            ],
        ),
        (
            "say 'A'; say 'B'; call lineout , 'C', 1; call lineout , 'D', n",
            ["D\nB\n", "C\nD\n", "C\nD\n", "C\nD\n"],
        ),
        (
            "call charout , 'A'||'0a'x||'B'||'0a'x; call lineout , 'C', n",
            ["C\nB\n"; 4],
        ),
        (
            "say 'A'; call charout , 'B'; call lineout , 'C', n",
            ["C\nB", "A\nC\n", "A\nC\n", "A\nC\n"],
        ),
        (
            "call charout , 'A'; say 'B'; call lineout , 'C', n",
            ["C\n\n", "AB\nC\n", "AB\nC\n", "AB\nC\n"],
        ),
        (
            "say 'A'; say 'B'; say 'E'; call charout , 'x', 1; call lineout , 'D', n",
            ["D\nB\nE\n", "D\nB\nE\n", "D\nB\nE\n", "x\nB\nE\nD\n"],
        ),
        (
            "address system 'echo A'; say 'B'; call lineout , 'C', n",
            ["C\nB\n", "A\nB\nC\n", "A\nB\nC\n", "A\nB\nC\n"],
        ),
        (
            "say 'A'; address system 'echo B'; call lineout , 'C', n",
            ["C\nB\n", "A\nC\n", "A\nC\n", "A\nC\n"],
        ),
        // A stream that the program makes has other lines than its own output has.
        (
            "say 'A'; say 'B'; x = .stream~new('HANDLE:1')~lineOut('C', n)",
            ["C\nB\n"; 4],
        ),
        (
            "call lineout , 'A'; x = s~seek('1 write'); call lineout , 'C', n",
            ["C\n", "A\nC\n", "A\nC\n", "A\nC\n"],
        ),
        (
            "call lineout , 'AAA'; s~charOut(, 3); call lineout , 'C', n",
            ["C\nA\n", "AAA\nC\n", "AAA\nC\n", "AAA\nC\n"],
        ),
    ] {
        check_lines(source, left);
    }
}

/// A query of the line that a stream writes next changes nothing about where its output goes. The
/// stream's own output is in the file at once (`r[class.stream.standard.unbuffered]`), so a write at
/// the start of the file goes over it, and a line after the one that the query answered starts at
/// the stream's own write position, over what other output came after it.
#[test]
fn a_query_of_the_write_line_moves_no_output() {
    for (source, left) in [
        (
            "s~lineOut('AAA'); x = s~query('position write line'); call lineout , 'CCC', n",
            ["CCC\n"; 4],
        ),
        (
            "s~lineOut('AAA', 2); x = s~query('position write line'); call lineout , 'CCC', n",
            ["CCC\n"; 4],
        ),
        (
            "s~lineOut('AAA'); x = s~query('position write line'); call charout , 'CCC', 1",
            ["CCC\n"; 4],
        ),
        (
            "s~charOut('AAA'); x = s~query('position write line'); call lineout , 'CCC', n",
            ["CCC\n"; 4],
        ),
        (
            "s~charOut('AAA', 1); x = s~query('position write line'); call charout , 'CCC', 1",
            ["CCC"; 4],
        ),
        (
            "s~charOut('AAA'); x = s~query('position write line'); s~lineOut('CCC', n)",
            ["CCC\n", "AAACCC\n", "AAACCC\n", "AAACCC\n"],
        ),
        (
            "s~charOut('AAA'); say 'BBB'; x = s~query('position write line'); s~lineOut('CCC', n + 1)",
            ["AAACCC\n"; 4],
        ),
    ] {
        check_lines(source, left);
    }
    check(&[(
        "s~lineOut('one'); s~charOut('two'||'0a'x||'three'); a = s~query('position write line')
s~lineOut('four'); .error~charOut(a s~query('position write line'))",
        "one\ntwo\nthreefour\n",
        "3 4",
    )]);
}

/// What a `HANDLE:1` stream writes isn't written over by another stream on standard output that
/// goes back in the file, nor by that stream's first write. No rule promises that
/// (`r[bif.index.stream.shared]`).
// spec: bif.index.stream.shared
#[test]
fn what_a_handle_stream_writes_beside_another_one_stays() {
    // What has to be in the file for each `n`, in an order that is left open.
    let rows: [(&str, [&[&str]; 4]); 9] = [
        (
            "s~lineOut('one'); t~lineOut('two'); s~lineOut('X', n)",
            [
                &["two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
            ],
        ),
        (
            "s~lineOut('one'); call lineout 'HANDLE:1', 'two'; s~lineOut('X', n)",
            [
                &["two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
            ],
        ),
        (
            "s~lineOut('one'); call charout 'HANDLE:1', 'two'; s~lineOut('X', n)",
            [
                &["two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
            ],
        ),
        (
            "s~lineOut('AAA'); t~lineOut('BBB'); call lineout , 'CCC', 2",
            [&["BBB", "CCC"]; 4],
        ),
        (
            "t~lineOut('AAA'); t~lineOut('BBB', 1); s~lineOut('CCC')",
            [&["BBB", "CCC"]; 4],
        ),
        (
            "say 'AAA'; t~lineOut('BBB', 1); s~lineOut('CCC')",
            [&["BBB", "CCC"]; 4],
        ),
        (
            "s = .stdout; s~lineOut('one'); t~lineOut('two'); s~lineOut('X', n + 1)",
            [&["one", "two", "X"]; 4],
        ),
        (
            "s = .stdout; t~lineOut('zero'); s~lineOut('one'); t~lineOut('two'); s~lineOut('X', n + 1)",
            [&["zero", "one", "two", "X"]; 4],
        ),
        (
            "t~lineOut('one'); say 'two'; t~lineOut('X', n)",
            [
                &["one", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
                &["one", "two", "X"],
            ],
        ),
    ];
    for (source, kept) in rows {
        for (n, kept) in (1..=4).zip(kept) {
            let source = format!(
                "n = {n}; s = .stream~new('stdout'); t = .stream~new('HANDLE:1')\n{source}\n"
            );
            let (file, error) = left_by(&source, Output::Emptied, "");
            assert_eq!(error, "", "{source}");
            for text in kept {
                assert!(file.contains(text), "{text} in {file:?} of {source}");
            }
        }
    }
}

/// A SEEK of the program's own output moves the place where that goes on (`r[bif.stream.seek]`),
/// from where a `-` counts too, as nothing is read there.
#[test]
fn a_seek_of_the_programs_own_output_moves_it() {
    check(&[
        ("say 'AAA'; x = .stdout~seek('=1'); say 'CC'", "CC\n\n", ""),
        (
            "say 'AAA'; x = .stdout~seek('=1'); call lineout , 'CC'",
            "CC\n\n",
            "",
        ),
        (
            "say 'AAA'; x = .stdout~seek('=1'); call charout , 'CC'",
            "CCA\n",
            "",
        ),
        ("say 'AAA'; x = .stdout~seek('-2'); say 'CC'", "AACC\n", ""),
        (
            "say 'AAA'; x = .stdout~seek('=6'); say 'CC'; say 'DD'",
            "AAA\n\0CC\nDD\n",
            "",
        ),
        (
            "say 'AAAA'; x = .stdout~seek('=20'); say 'B'; call charout , 'X', 2
call lineout , 'YYYYYY'",
            "AXYYYYYY\n\0\0\0\0\0\0\0\0\0\0B\n",
            "",
        ),
        (
            "say 'AAAA'; call stream 'STDOUT', 'c', 'seek =20'; say 'B'; call charout , 'X', 2
call lineout , 'YYYYYY'",
            "AXYYYYYY\n\0\0\0\0\0\0\0\0\0\0B\n",
            "",
        ),
        // One of the read position, or one that fails, moves nothing.
        (
            "say 'AAA'; x = .stdout~seek('1 read'); say 'CC'",
            "AAA\nCC\n",
            "",
        ),
        (
            "say 'AAA'; a = .stdout~seek('-9') .stdout~state .stdout~seek('2') .stdout~state
say 'CC'; .error~charOut(a .stdout~query('position write'))",
            "ACC\n",
            "0 NOTREADY 2 READY 5",
        ),
    ]);
}

/// After a SEEK that names neither position the lines of the program's own output are counted anew,
/// from the end of the last one, unless a CHAROUT has written: then every line is the start, until
/// one is written there.
// spec: bif.index.stream.counted.seek
#[test]
fn a_line_after_a_seek_goes_by_the_last_line() {
    let after_two = [
        "CC\n\nBBB\n",
        "AAA\nBBB\nCC\n",
        "AAA\nBBB\nCC\n",
        "AAA\nBBB\nCC\n",
    ];
    for (source, left) in [
        (
            "say 'AAA'; say 'BBB'; x = .stdout~seek('=1'); call lineout , 'CC', n",
            after_two,
        ),
        (
            "say 'AAA'; say 'BBB'; x = .stdout~seek('=1'); say 'CC'; call lineout , 'DD', n",
            ["DD\n\nBBB\n", "CC\nDD\nB\n", "CC\nDD\nB\n", "CC\nDD\nB\n"],
        ),
        (
            "say 'AAA'; call charout , 'BBB'; x = .stdout~seek('=1'); call lineout , 'DDD', n",
            ["DDD\nBBB"; 4],
        ),
        (
            "call charout , 'AAA'; x = .stdout~seek('=1'); say 'CCC'; call lineout , 'DDD', n",
            ["DDD\n"; 4],
        ),
        (
            "call charout , 'AAA'; x = .stdout~seek('=1'); call lineout , 'CCC', 1
call lineout , 'DDD', n",
            ["DDD\n", "CCC\nDDD\n", "CCC\nDDD\n", "CCC\nDDD\n"],
        ),
    ] {
        check_lines(source, left);
    }
    check_outputs(&[
        (
            "say 'AAA'; x = .stdout~seek('=1'); call lineout , 'CCC', 2",
            [
                "AAA\nCCC\n",
                "AAA\nold old\nCCC\n",
                "old old old\nzz\nAAA\nCCC\n",
            ],
        ),
        (
            "x = .stdout~seek('=1'); call lineout , 'BBB', 2; call lineout , 'CCC', 2",
            [
                "BBB\nCCC\n",
                "old old old\nCCC\n",
                "old old old\nzz\nBBB\nCCC\n",
            ],
        ),
    ]);
}

/// The end of the last line is known however much has been written, and however often what is held
/// has been handed over since.
#[test]
fn a_line_of_a_long_output_follows_the_last_one() {
    let lines = "0123456789\n".repeat(20_000);
    let source = "do 20000; say '0123456789'; end; call charout , copies('x', 200000)
call lineout , 'C', 20001; call lineout , 'D', 20002; call charout , 'E'";
    let (file, error) = left_by(source, Output::Emptied, "");
    assert_eq!(error, "");
    assert!(
        file.starts_with(&format!("{lines}C\nD\nExxx")),
        "{} characters",
        file.len()
    );
    assert_eq!(file.len(), lines.len() + 200_000);
}

/// The write line is counted in the file, and what is written next follows what was there
/// (`r[bif.stream.query.position]`).
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
#[test]
fn a_query_of_the_write_line_loses_no_output() {
    check(&[(
        "x = s~open('nobuffer'); s~lineOut('one'); a = s~query('position write line'); s~charOut('two')
.error~charOut(a s~state)",
        "one\ntwo",
        "2 READY",
    )]);
}

/// A SEEK by line of a stream on standard output answers 0 and moves nothing, so SAY output after
/// it goes on where the output stood, over none of what was written before
/// (`r[bif.index.stream.counted.line-seek]`). Under `REXX_CORPUS_GATE` the oracle must leave the
/// same.
#[test]
fn a_line_seek_of_standard_output_moves_no_output() {
    let source = "s = .stream~new('stdout'); s~charOut('T1', 1); say 'T2'
a = .stdout~seek('2 line') .stdout~state s~seek('1 write line') s~state; say 'T7'
.error~lineOut(a)
";
    let left = ("T1T2\nT7\n".to_string(), "0 READY 0 READY\n".to_string());
    for output in [Output::Kept, Output::Emptied] {
        assert_eq!(left_by(source, output, ""), left, "{output:?}");
        if gate_mode() {
            assert_eq!(
                left_by_on(source, output, "", true),
                left,
                "the oracle, {output:?}"
            );
        }
    }
}

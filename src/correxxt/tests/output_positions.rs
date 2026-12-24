//! The positions of a program's own stream on standard output that is a file, which only a process
//! of its own shows.

#![cfg(unix)]

use std::process::{Command, Stdio};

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
    let ended = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", "8388608", "-s", "KILL", "60"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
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
/// one the start, from where they are counted anew (`r[bif.index.stream.transient]`).
#[test]
fn a_line_past_those_written_follows_them_in_an_output_that_cannot_be_read() {
    // `n` in a program is the line, from 1 to 5. The file for line 1, for line 2, and for the rest.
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
    for (source, left) in rows {
        for (n, left) in (1..=5).zip(left.into_iter().chain([left[2]; 2])) {
            let source = format!("n = {n}; s = .stream~new('stdout')\n{source}\n");
            let (file, error) = left_by(&source, Output::Emptied, "");
            assert_eq!(file, left, "{source}said: {error}");
            assert_eq!(error, "", "{source}");
        }
    }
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

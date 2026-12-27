//! The named persistent-stream reader, at a chunk boundary and across calls,
//! and loops that read a file until no lines are left.

#[path = "support/bounded.rs"]
mod bounded;

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use correxxt::{Invocation, run_program};

fn check(case: &str, data: &[u8], program: &str, expected: &str) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    fs::create_dir_all(&dir).expect("a scratch directory");
    fs::write(dir.join("data.txt"), data).expect("the input file");
    let outcome = run_program(
        "persistent_linein.rex",
        program.as_bytes().to_vec(),
        Invocation::none().with_directory(dir),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(outcome.stderr.is_empty());
    assert_eq!(outcome.stdout, expected.as_bytes());
}

#[test]
fn linein_drops_crlf_across_chunks_but_keeps_an_unterminated_cr() {
    let mut data = vec![b'x'; 4095];
    data.extend_from_slice(b"\r\n\nlast\r");
    check(
        "linein-chunk-boundary",
        &data,
        "signal on notready\n\
         say length(linein('data.txt'))\n\
         say stream('data.txt', 'c', 'query position read')\n\
         say '[' || linein('data.txt') || ']'\n\
         say c2x(linein('data.txt'))\n\
         x = linein('data.txt')\n\
         exit 1\n\
         notready: say condition('C')\n",
        "4095\n4098\n[]\n6C6173740D\nNOTREADY\n",
    );
}

#[test]
fn linein_sees_an_overwrite_from_another_handle_between_calls() {
    check(
        "linein-overwrite",
        b"a\nold\n",
        "r = .Stream~new('data.txt')\n\
         w = .Stream~new('data.txt')\n\
         say r~linein\n\
         w~open('both nobuffer')\n\
         say w~charout('NEW', 3)\n\
         w~close\n\
         say r~linein\n",
        "a\n0\nNEW\n",
    );
}

/// `QUERY POSITION SYS` answers the end of what a LINEIN read from the file, and so it does after a
/// SEEK past the end, and the end of a write after that write.
#[test]
fn the_host_offset_is_behind_what_a_line_read_took() {
    check(
        "linein-host-offset",
        &b"0123456789abcde\n".repeat(300),
        "s = .Stream~new('data.txt')\n\
         say s~open('both nobuffer') s~query('position sys')\n\
         say s~linein s~query('position sys') s~query('position read')\n\
         say s~linein(3) s~query('position sys')\n\
         say s~seek('9999 read') s~query('position sys')\n\
         say s~seek('4001 read') s~linein s~query('position sys')\n\
         say s~charout('X', 1) s~query('position sys') s~linein s~query('position sys')\n",
        "READY: 0\n0123456789abcde 4096 17\n0123456789abcde 4128\n9999 4128\n\
         4001 0123456789abcde 4800\n0 1 0123456789abcde 4800\n",
    );
}

/// The descriptor that `QUERY HANDLE` tells stands where the stream's line reads have left it,
/// those before the query and those after it.
#[cfg(unix)]
#[test]
fn a_told_descriptor_moves_with_the_line_reads() {
    check(
        "linein-told-handle",
        &b"0123456789abcde\n".repeat(300),
        "s = .Stream~new('data.txt')\n\
         x = s~linein\n\
         h = .Stream~new('HANDLE:' || s~query('handle'))\n\
         say h~open('read') h~query('position sys')\n\
         say s~linein h~query('position sys')\n\
         say h~linein(4) s~query('position sys')\n",
        "READY: 4096\n0123456789abcde 4112\n0123456789abcde 4144\n",
    );
}

/// Files whose last line has no line end, or has one, with sizes around one and two 4096-byte
/// chunks: a name, the bytes, and the number of lines and the length of the last one.
fn chunk_sized_files() -> Vec<(String, Vec<u8>, String)> {
    let mut files = Vec::new();
    for size in [4095, 4096, 4097, 8192] {
        let one = vec![b'x'; size];
        let mut two = one.clone();
        two[2000] = b'\n';
        let mut ended = two.clone();
        ended[size - 1] = b'\n';
        files.push((format!("{size}-one"), one, format!("1 {size}\n")));
        files.push((format!("{size}-two"), two, format!("2 {}\n", size - 2001)));
        files.push((
            format!("{size}-ended"),
            ended,
            format!("2 {}\n", size - 2002),
        ));
    }
    files
}

#[test]
fn a_loop_while_a_stream_has_lines_reads_every_line() {
    for (name, data, expected) in chunk_sized_files() {
        check(
            &format!("stream-lines-{name}"),
            &data,
            "s = .Stream~new('data.txt')\n\
             n = 0\n\
             do while s~lines > 0; last = s~linein; n = n + 1; end\n\
             s~close\n\
             say n length(last)\n",
            &expected,
        );
    }
}

#[test]
fn a_loop_while_lines_counts_some_reads_every_line() {
    for (name, data, expected) in chunk_sized_files() {
        check(
            &format!("lines-count-{name}"),
            &data,
            "n = 0\n\
             do while lines('data.txt', 'C') > 0; last = linein('data.txt'); n = n + 1; end\n\
             say n length(last)\n",
            &expected,
        );
    }
}

#[test]
fn a_loop_while_a_redirected_standard_input_has_lines_reads_every_line() {
    for (name, data, expected) in chunk_sized_files() {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stdin-lines-{name}"));
        fs::create_dir_all(&dir).expect("a scratch directory");
        let program = dir.join("p.rex");
        fs::write(
            &program,
            "n = 0\n\
             do while lines(, 'C') > 0; last = linein(); n = n + 1; end\n\
             say n length(last)\n",
        )
        .expect("the program");
        fs::write(dir.join("data.txt"), data).expect("the input file");
        let input = fs::File::open(dir.join("data.txt")).expect("the input file opens");
        let child = Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(&program)
            .stdin(Stdio::from(input))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts");
        let output =
            bounded::Owned::new(child).output_within(Duration::from_secs(60), "the loop of reads");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{name}, stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Routines for the programs below, whose file is `data.txt`: `put` gives it other data, `add`
/// appends to it and `over` writes from a position on, all as another writer does, and `at` tells the line that the read position of a
/// stream is in and the lines left from there.
const OTHERS: &str = "\nexit\n\
     put: .stream~new('data.txt')~~open('write replace')~~charout(arg(1))~close; return\n\
     add: .stream~new('data.txt')~~open('write append')~~charout(arg(1))~close; return\n\
     over: .stream~new('data.txt')~~open('both')~~charout(arg(1), arg(2))~close; return\n\
     at: return arg(1)~query('position read line')':'arg(1)~lines\n";

fn check_with_others(case: &str, data: &[u8], program: &str, expected: &str) {
    let program = format!("lf = '0a'x; cr = '0d'x; s = .stream~new('data.txt')\n{program}{OTHERS}");
    check(case, data, &program, expected);
}

/// Each line read takes the position to the next line, whatever ends it, and an unterminated last
/// line leaves it in that line.
#[test]
fn the_line_number_follows_each_read() {
    let mut data = b"a\r\nb\rc\n\n\r\n".to_vec();
    data.extend_from_slice(&[b'x'; 4096]);
    data.push(b'\n');
    data.extend_from_slice(&[b'y'; 9000]);
    data.extend_from_slice(b"\r\nlast");
    check_with_others(
        "linein-line-numbers",
        &data,
        "say s~lines\n\
         do 9; t = s~linein~translate('|', cr); say t~length t~left(3)'.' at(s) s~state; end\n",
        "7\n\
         1 a  . 2:6 READY\n\
         3 b|c. 3:5 READY\n\
         0    . 4:4 READY\n\
         0    . 5:3 READY\n\
         4096 xxx. 6:2 READY\n\
         9000 yyy. 7:1 READY\n\
         4 las. 7:0 READY\n\
         0    . 7:0 NOTREADY\n\
         0    . 7:0 NOTREADY\n",
    );
    check_with_others(
        "linein-line-numbers-empty",
        b"",
        "say s~lines '['s~linein']' s~state at(s)\n",
        "0 [] NOTREADY 1:0\n",
    );
}

/// The position after an unterminated last line stays in that line when the file grows, and what
/// was added to the line is the rest of it.
#[test]
fn an_unterminated_last_line_can_grow() {
    check_with_others(
        "linein-last-line-grows",
        b"a\nbc",
        "say s~lines s~linein s~linein s~query('position read line')\n\
         say s~linein(2) s~query('position read line')\n\
         call add 'd'lf'e'lf\n\
         say s~query('position read line') s~chars at(s)\n\
         say s~linein at(s)\n\
         say s~linein at(s)\n\
         call add 'f'\n\
         say at(s) s~linein at(s)\n\
         call add lf\n\
         say at(s) '['s~linein']' at(s)\n",
        "2 a bc 2\nbc 2\n2 4 2:2\nd 3:1\ne 4:0\n4:1 f 4:0\n4:1 [] 5:0\n",
    );
}

/// Lines written before, at and behind the read position, between reads.
#[test]
fn writes_between_reads_are_counted() {
    check_with_others(
        "linein-writes-between",
        b"aaaa\nbbbb\ncccc\ndddd\n",
        "s~open('both')\n\
         say s~lines s~linein at(s)\n\
         say s~charout('x'lf'yy', 1) at(s) s~query('position write line')\n\
         say s~linein at(s)\n\
         say s~lineout('BB'lf'B', 3) at(s) s~linein at(s)\n\
         s~seek('<0 write')\n\
         say s~lineout('eeee') at(s) s~linein s~linein at(s)\n\
         say s~charout('f') at(s) s~linein at(s)\n",
        "4 aaaa 2:3\n0 3:3 2\nbbbb 4:2\n0 5:2 cccc 6:1\n0 6:2 dddd eeee 8:0\n0 8:1 f 8:0\n",
    );
}

/// A line read from elsewhere than where the lines were last counted: past the end of a line by
/// CHARIN, and back or ahead by a seek.
#[test]
fn a_read_from_another_position_keeps_the_lines_right() {
    check_with_others(
        "linein-other-position",
        b"a\nb\nc\nd\ne\n",
        "say s~lines s~charin(, 3) at2(s~linein) s~linein at(s)\n\
         s~seek('=1 read char')\n\
         say s~linein at(s) s~linein at(s)\n\
         s~seek('=7 read char')\n\
         say s~linein at(s)\n\
         s~position('-2 read line')\n\
         say s~linein at(s)\n\
         s~seek('=2 read char')\n\
         say '['s~linein']' s~charin(4, 1) at(s) s~linein at(s)\n\
         exit\n\
         at2: return '['arg(1)']'\n",
        "5 a\nb [] c 4:2\na 2:4 b 3:3\nd 5:1\nc 4:2\n[] \n 3:3 c 4:2\n",
    );
}

/// LINEIN of a numbered line after a count of the lines: each in turn, the same again, one before,
/// and the line that the read position is in the middle of.
#[test]
fn numbered_lines_are_found_after_a_count() {
    check_with_others(
        "linein-numbered",
        b"one\ntwo\n\nfour\nfive",
        "say s~lines\n\
         do i over 1, 2, 3, 4, 5, 5, 4, 4, 3, 1, 2; say i s~linein(i) at(s); end\n\
         say s~linein(6)'.' s~state at(s)\n\
         say s~charin(6, 1) at(s) s~linein(2) at(s)\n\
         say s~linein(4, 0) at(s) s~linein at(s)\n",
        "5\n\
         1 one 2:4\n2 two 3:3\n3  4:2\n4 four 5:1\n5 five 5:0\n5 five 5:0\n4 four 5:1\n\
         4 four 5:1\n3  4:2\n1 one 2:4\n2 two 3:3\n\
         . NOTREADY 5:0\n\
         w 2:4 two 3:3\n \
         4:2 four 5:1\n",
    );
}

/// Another writer gives the file other lines and another size, after a count of the lines and a
/// read. What comes next answers for the file as it is then.
#[test]
fn a_replaced_file_is_counted_again() {
    let old = b"a\nb\nc\nd\n";
    for (case, call, expected) in [
        ("lines", "s~lines", "3\n"),
        ("query", "s~query('position read line')", "1\n"),
        ("numbered", "s~linein(2)", "second\n"),
        ("numbered-later", "s~linein(3)", "third\n"),
        ("again", "s~linein(1) s~linein(2)", "long first second\n"),
        ("seek", "s~seek('+1 read line') s~linein", "2 second\n"),
        ("read", "s~linein at(s)", "ng first 2:2\n"),
    ] {
        check_with_others(
            &format!("linein-replaced-{case}"),
            old,
            &format!("s~lines; s~linein; call put 'long first'lf'second'lf'third'; say {call}\n"),
            expected,
        );
    }
    // The first change is seen by a LINEIN of a numbered line or by a query, the second by LINES.
    for call in ["s~linein(3, 0)", "s~query('position read line')"] {
        check_with_others(
            "linein-replaced-twice",
            old,
            &format!(
                "s~lines; s~linein; call add 'e'lf; {call}; s~linein\n\
                 call put copies('x', 20)lf'y'; say s~lines\n"
            ),
            "2\n",
        );
    }
}

/// Another writer joins two lines that were read, and the file keeps its size. After a write of the
/// stream's own, the lines are counted as they are then, by whatever asks for them.
#[test]
fn joined_lines_are_counted_after_an_own_write() {
    for (case, call, expected) in [
        ("lines", "s~lines at(s)", "4 2:4\n"),
        ("query", "s~query('position read line')", "2\n"),
        ("numbered", "s~linein(5) at(s)", "7 6:0\n"),
        ("seek", "s~seek('+1 read line') s~linein", "3 5\n"),
        ("position", "s~position('=5 read line') s~linein", "5 7\n"),
    ] {
        check_with_others(
            &format!("linein-joined-{case}"),
            b"1\n2\n3\n4\n5\n6\n",
            &format!(
                "s~open('both'); s~lines; do 3; s~linein; end; s~lineout('7'); s~flush\n\
                 call over 'xxxx', 1; say {call}\n"
            ),
            expected,
        );
    }
}

/// Lines joined after a LINEIN of a numbered line and before the first count of the lines.
#[test]
fn joined_lines_are_found_after_a_later_count() {
    check_with_others(
        "linein-joined-uncounted",
        b"1\n2\n3\n4\n5\n6\n",
        "s~open('both'); s~linein(4, 0); call over 'xxx', 1\n\
         say s~seek('<1 read line') s~linein at(s)\n",
        "4 5 5:1\n",
    );
}

/// The same with no count of the lines before the read.
#[test]
fn a_replaced_file_is_counted_after_a_read() {
    let data = b"a\nb\nc\nd\n";
    check_with_others(
        "linein-replaced-uncounted",
        data,
        "s~open('read'); say s~query('position read line') s~linein\n\
         call put 'long first'lf'second'\n\
         say s~lines at(s)\n",
        "1 a\n2 1:2\n",
    );
    check_with_others(
        "linein-replaced-uncounted-line",
        data,
        "s~linein(2, 0); call put lf||lf'third'; say '['s~linein(2)']'\n\
         s~linein(2, 0); call put 'long first'lf'second'; say s~linein(2)\n",
        "[]\nsecond\n",
    );
}

/// The file loses the lines that were read, and the position is past its end until it grows.
#[test]
fn a_shrunk_file_has_no_lines_left() {
    check_with_others(
        "linein-shrunk",
        b"a\nb\nc\nd\n",
        "say s~lines s~linein s~linein s~linein at(s)\n\
         call put 'a'lf'b'\n\
         say s~chars at(s) '['s~linein']' s~state s~query('position read')\n\
         call add lf'c'lf'dd'lf\n\
         say s~chars at(s) s~linein at(s)\n",
        "4 a b c 4:1\n0 2:0 [] NOTREADY 7\n3 4:1 dd 5:0\n",
    );
}

/// The records of a stream have no line ends, whatever characters they hold.
#[test]
fn records_are_not_counted_by_line_ends() {
    check_with_others(
        "linein-records",
        b"a\nb\nc\nde",
        "s~open('read binary reclength 3')\n\
         say s~lines s~linein~length at(s) s~linein~length at(s) s~linein~length at(s) s~state\n\
         say s~linein(2)~length at(s) s~linein(1)~length at(s)\n",
        "3 3 2:2 3 3:1 2 3:0 NOTREADY\n3 3:1 3 2:2\n",
    );
}

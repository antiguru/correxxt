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

//! The named persistent-stream reader, at a chunk boundary and across calls.

use std::fs;
use std::path::Path;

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

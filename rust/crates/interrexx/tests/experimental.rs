//! The experimental features (`docs/design/experimental.md`): what a package
//! that opts in with `::OPTIONS EXPERIMENTAL` means, and that a package that
//! does not means what it always did. Each case in `tests/experimental_cases/`
//! is a program and its answer, which the nightly build computes and the
//! stable build refuses.
//!
//! Directives:
//!
//! * `program`: the answer is the program's standard output.
//! * `error`: the answer is the exit code on one line, then the traceback
//!   (`*-*`) and `Error ...` lines the program wrote to standard error, in
//!   order.
//!
//! A line `=====name` in a case's input ends the program and starts the text of
//! a file `name` written beside it, which the program may require.
//!
//! The channel is read at run time, so the same cases run on both builds: a
//! case with a line that starts with `::options experimental` must be refused on the
//! stable build with 25.924, which exits 231 and writes nothing to standard
//! output, and then the case's expected block is not compared. Every other
//! case is compared on both builds.

use interrexx::{Invocation, NIGHTLY, run_program};
use std::path::PathBuf;

const CASES: &str = "tests/experimental_cases";

/// The exit code of `SYNTAX 25.924`, the refusal of an unknown `::OPTIONS`
/// keyword. A case that the stable build runs and finds refused with it, and
/// with nothing written, is the stable refusal end to end.
// spec: exp.index.stable
const REFUSED: i32 = 231;

/// A directory of its own for the files one case writes.
fn scratch(case: usize) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "interrexx-experimental-{}-{case}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// The expected block the file holds for `input`. `datadriven` keeps it
/// private, and the stable build, which refuses the case, must hand it back
/// unchanged.
fn expected_in(filename: &str, input: &str) -> String {
    let text = std::fs::read_to_string(filename).expect("the case file");
    let head = format!("\n{input}----\n");
    assert_eq!(text.matches(&head).count(), 1, "{input}: one case holds it");
    let start = text.find(&head).expect("counted") + head.len();
    let block = text[start..]
        .split("\n\n")
        .next()
        .expect("a split has a head");
    format!("{}\n", block.trim_end_matches('\n'))
}

/// Whether a line of `program` is the directive that opts in: it starts, after
/// blanks and in any case, with `::options experimental`. The same words inside
/// a string are program text.
fn opts_in(program: &str) -> bool {
    program.lines().any(|line| {
        line.trim_start()
            .to_lowercase()
            .starts_with("::options experimental")
    })
}

#[test]
fn experimental() {
    let mut cases = 0;
    datadriven::walk(CASES, |file| {
        let filename = file.filename.clone();
        file.run(|case| {
            cases += 1;
            let (program, files) = match case.input.split_once("\n=====") {
                Some((program, rest)) => {
                    let (name, text) = rest.split_once('\n').expect("a file name line");
                    (
                        format!("{program}\n"),
                        vec![(name.to_string(), text.to_string())],
                    )
                }
                None => (case.input.clone(), Vec::new()),
            };
            let dir = scratch(cases);
            for (name, text) in &files {
                std::fs::write(dir.join(name), text).expect("a required file");
            }
            let path = dir.join("t.rex");
            let outcome = run_program(
                path.to_str().expect("a UTF-8 path"),
                program.clone().into_bytes(),
                Invocation::none(),
            );
            let stdout = String::from_utf8_lossy(&outcome.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&outcome.stderr)
                .replace(path.to_str().expect("a UTF-8 path"), "t.rex");
            let _ = std::fs::remove_dir_all(&dir);
            if !NIGHTLY && opts_in(&program) {
                assert_eq!(outcome.exit_code, REFUSED, "{program}: {stderr}");
                assert!(
                    stderr.lines().any(|line| line.starts_with("Error 25.924")),
                    "{program}: {stderr}"
                );
                assert_eq!(stdout, "", "{program}");
                return expected_in(&filename, &case.input);
            }
            match case.directive.as_str() {
                "program" => {
                    assert_eq!(outcome.exit_code, 0, "{program}: {stderr}");
                    stdout
                }
                "error" => {
                    let mut answer = format!("{}\n", outcome.exit_code);
                    for line in stderr
                        .lines()
                        .filter(|line| line.starts_with("Error ") || line.contains(" *-* "))
                    {
                        answer.push_str(line);
                        answer.push('\n');
                    }
                    answer
                }
                other => panic!("unknown directive {other:?}"),
            }
        });
    });
    assert!(cases > 0, "{CASES} ran no case");
}

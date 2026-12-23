//! A program run by `CALL`, by a function call or by `::REQUIRES` shares its
//! caller's streams (`r[bif.index.stream.lifetime]`, #1615): a stream it opens
//! and leaves open stays open after it returns, with its positions. The page's
//! example shows `CALL`; these show the function call and `::REQUIRES`, which
//! runs its prologue before the program that names it starts.

use correxxt::{Invocation, run_program};

/// Writes `files` into a scratch directory named `name` and runs the first of
/// them there, answering its standard output.
fn run_in(name: &str, files: &[(&str, &str)]) -> String {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    for (file, text) in files {
        std::fs::write(dir.join(file), text).expect("a program file");
    }
    let (main, text) = files[0];
    let outcome = run_program(
        dir.join(main).to_str().expect("a UTF-8 path"),
        text.as_bytes().to_vec(),
        Invocation::none().with_directory(dir.clone()),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// A program run as a function leaves its stream open in the caller: the
/// caller reads on from where the program's read stopped and writes after
/// what the program wrote.
#[test]
fn a_program_run_as_a_function_shares_its_callers_streams() {
    let out = run_in(
        "called_program_streams_function",
        &[
            (
                "main.rex",
                "f = 'function.tmp'\n\
                 call sysfiledelete f\n\
                 say writer(f)\n\
                 say stream(f, 'S') charin(f)\n\
                 call charout f, 'd'\n\
                 say charin(f, 1, 9)\n\
                 call sysfiledelete f\n",
            ),
            (
                "writer.rex",
                "use arg f\ncall charout f, 'abc'\nreturn charin(f, 1, 1)\n",
            ),
        ],
    );
    assert_eq!(out, "a\nREADY b\nabcd\n");
}

/// A program that `::REQUIRES` names, one that program names in turn, and one
/// that a second directive names write to one stream that stays open from one
/// to the next and for the program that names them: its size counts their
/// writes before it closes the stream, and what the program writes then
/// follows theirs.
#[test]
fn required_programs_share_the_requiring_programs_streams() {
    let out = run_in(
        "called_program_streams_requires",
        &[
            (
                "main.rex",
                "f = 'requires.tmp'\n\
                 say 'main' stream(f, 'S') stream(f, 'C', 'QUERY SIZE')\n\
                 call charout f, 'M'\n\
                 call charout f\n\
                 say charin(f, 1, 9)\n\
                 call sysfiledelete f\n\
                 ::requires 'outer.rex'\n\
                 ::requires 'sibling.rex'\n",
            ),
            (
                "outer.rex",
                "call charout 'requires.tmp', 'A'\n::requires 'inner.rex'\n",
            ),
            (
                "inner.rex",
                "call sysfiledelete 'requires.tmp'\n\
                 call charout 'requires.tmp', 'B'\n\
                 say 'inner' stream('requires.tmp', 'S')\n",
            ),
            (
                "sibling.rex",
                "say 'sibling' stream('requires.tmp', 'S')\n\
                 call charout 'requires.tmp', 'S'\n",
            ),
        ],
    );
    assert_eq!(out, "inner READY\nsibling READY\nmain READY 3\nBASM\n");
}

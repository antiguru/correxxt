//! The refusal of a block with a FINALLY (`r[instr.finally.deviation.179]`):
//! the program ends with exit code 120 and a message that names the FINALLY,
//! not the DO, LOOP or SELECT it belongs to. The specification's examples
//! compare standard output and the exit code; each case in
//! `tests/finally_refusal_cases/` also records standard error.
//!
//! Directive `program`: the answer is the exit code on one line, then
//! standard output and standard error, each line tagged `out>` or `err>`.

use interrexx::{Invocation, run_program};

const CASES: &str = "tests/finally_refusal_cases";

#[test]
fn a_block_with_a_finally_is_refused_by_its_finally() {
    let mut cases = 0;
    datadriven::walk(CASES, |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(case.directive, "program", "unknown directive");
            let outcome = run_program(
                "/nonexistent/finally-refusal.rex",
                case.input.clone().into_bytes(),
                Invocation::none(),
            );
            let mut answer = format!("rc> {}\n", outcome.exit_code);
            for line in String::from_utf8_lossy(&outcome.stdout).lines() {
                answer.push_str(&format!("out> {line}\n"));
            }
            for line in String::from_utf8_lossy(&outcome.stderr).lines() {
                answer.push_str(&format!("err> {line}\n"));
            }
            answer
        });
    });
    assert!(cases > 0, "{CASES} ran no case");
}

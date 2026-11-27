//! The traceback of an untrapped condition raised in a block with CATCH
//! clauses, which is written to stderr and so is out of reach of a
//! specification example.

use interrexx::{Invocation, run_program};

/// The stderr of `program` run to its end.
fn stderr_of(program: &str) -> String {
    let outcome = run_program(
        "/catch.rex",
        program.as_bytes().to_vec(),
        Invocation::none(),
    );
    String::from_utf8_lossy(&outcome.stderr).into_owned()
}

/// spec: instr.catch.deviation.187
///
/// A HALT or NOMETHOD that RAISE raises in a block with a CATCH clause, and
/// that nothing catches, is reported with the RAISE at its block's
/// indentation, exactly as in the same block without the clause.
#[test]
fn an_untrapped_raise_keeps_its_block_indentation_under_a_catch() {
    for condition in ["halt", "nomethod"] {
        let plain = stderr_of(&format!(
            "call r\nexit\nr:\ndo\n  raise {condition}\n  nop\n  nop\nend\n"
        ));
        let guarded = stderr_of(&format!(
            "call r\nexit\nr:\ndo\n  raise {condition}\ncatch notready\n  nop\nend\n"
        ));
        let first = guarded.lines().next().expect("a traceback line");
        assert_eq!(
            first,
            format!("     5 *-*     raise {condition}"),
            "{guarded}"
        );
        assert_eq!(guarded, plain, "{condition}");
    }
}

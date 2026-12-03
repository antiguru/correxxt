//! The traceback of an untrapped condition raised in a block with CATCH or
//! FINALLY clauses, which is written to stderr and so is out of reach of a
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
/// A HALT or NOMETHOD that RAISE raises below a block with a CATCH clause,
/// and that nothing catches, is reported with each clause at its block's
/// indentation, exactly as with the same blocks without the clause: the
/// RAISE in a guarded block of an internal routine, the CALL in a guarded
/// block of the program, and a CALL in a block nested in a guarded one.
#[test]
fn an_untrapped_raise_keeps_its_block_indentation_under_a_catch() {
    // Each case: the program with `{guard}` standing for the line that is a
    // CATCH clause or a NOP, and the traceback line to find.
    let cases = [
        (
            "call r\nexit\nr:\ndo\n  raise {condition}\n{guard}\n  nop\nend\n",
            "     5 *-*     raise {condition}",
        ),
        (
            "do\n  call r\n{guard}\nend\nexit\nr: raise {condition}\n",
            "     2 *-*   call r",
        ),
        (
            "do\n  do\n    call r\n  end\n{guard}\nend\nexit\nr: raise {condition}\n",
            "     3 *-*     call r",
        ),
    ];
    for condition in ["halt", "nomethod"] {
        for (shape, line) in cases {
            let program = shape.replace("{condition}", condition);
            let plain = stderr_of(&program.replace("{guard}", "  nop"));
            let guarded = stderr_of(&program.replace("{guard}", "catch notready"));
            let line = line.replace("{condition}", condition);
            assert!(guarded.lines().any(|at| at == line), "{line}\n{guarded}");
            assert_eq!(guarded, plain, "{program}");
        }
    }
}

/// spec: instr.finally.deviation.187
///
/// The same for a block with a FINALLY clause, which runs before the report.
#[test]
fn an_untrapped_raise_keeps_its_block_indentation_under_a_finally() {
    for condition in ["halt", "nomethod"] {
        let plain = stderr_of(&format!(
            "call r\nexit\nr:\ndo\n  raise {condition}\n  nop\n  nop\nend\n"
        ));
        let guarded = stderr_of(&format!(
            "call r\nexit\nr:\ndo\n  raise {condition}\nfinally\n  nop\nend\n"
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

/// spec: instr.catch.handlers, instr.finally.handlers, cond.traps.signal.call
///
/// An error that nothing takes, raised by a `CALL ON` handler that a failing
/// clause queued and that runs as a CATCH or FINALLY clause of its block
/// starts, has the failing clause as the handler's caller at the end of its
/// traceback, echoed at the indentation of the clause's instructions, which is
/// the one the handler runs at. The same clause, failing to a `SIGNAL ON`
/// trap, is echoed where it stands. The lines are ooRexx's.
#[test]
fn a_handler_run_as_a_clause_takes_a_failure_has_the_failed_clause_as_its_caller() {
    let flat = "call on notready\ndo\n  x = linein('/nonexistent/zz') || (1/0)\n{guard}\n  \
                say 'clause'\nend\nexit\nnotready: y = 1/0\n";
    let nested = "call on notready\ndo\n  do\n    x = linein('/nonexistent/zz') ||,\n      \
                  (1/0)\n  end\n{guard}\n  say 'clause'\nend\nexit\nnotready: call sub\nsub: \
                  y = 1/0\n";
    for guard in ["catch syntax", "finally"] {
        let traceback = stderr_of(&flat.replace("{guard}", guard));
        let lines: Vec<&str> = traceback.lines().take(2).collect();
        assert_eq!(
            lines,
            [
                "     8 *-*     y = 1/0",
                "     3 *-*   x = linein('/nonexistent/zz') || (1/0)",
            ],
            "{guard}\n{traceback}"
        );
        let traceback = stderr_of(&nested.replace("{guard}", guard));
        let lines: Vec<&str> = traceback.lines().take(3).collect();
        assert_eq!(
            lines,
            [
                "    12 *-*       y = 1/0",
                "    11 *-*     call sub",
                "     4 *-*   x = linein('/nonexistent/zz') ||,      (1/0)",
            ],
            "{guard}\n{traceback}"
        );
    }
    let traceback = stderr_of(
        "call on notready\nsignal on novalue\ndo\n  do\n    x = linein('/nonexistent/zz') || \
         zz\n  end\nend\nexit\nnovalue: say 'nv'; exit\nnotready: y = 1/0\n",
    );
    let lines: Vec<&str> = traceback.lines().take(3).collect();
    assert_eq!(
        lines,
        [
            "    10 *-*       y = 1/0",
            "     5 *-*     x = linein('/nonexistent/zz') || zz",
            "Error 42 running /catch.rex line 10:  Arithmetic overflow/underflow.",
        ],
        "{traceback}"
    );
}

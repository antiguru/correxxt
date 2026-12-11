//! The traceback of an untrapped condition raised in a block with CATCH or
//! FINALLY clauses, which is written to stderr and so is out of reach of a
//! specification example.

use correxxt::{Invocation, run_program};

/// The stderr of `program` run to its end.
fn stderr_of(program: &str) -> String {
    let outcome = run_program(
        "/catch.rex",
        program.as_bytes().to_vec(),
        Invocation::none(),
    );
    String::from_utf8_lossy(&outcome.stderr).into_owned()
}

/// spec: instr.trace.indent, instr.catch.covers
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
/// The same for a block with a FINALLY clause, which runs before the report,
/// and for a `RAISE SYNTAX`.
#[test]
fn an_untrapped_raise_keeps_its_block_indentation_under_a_finally() {
    for condition in ["halt", "nomethod", "syntax 41.1 array('a')"] {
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
            "    10 *-*   y = 1/0",
            "     9 *-* say 'nv';",
            "Error 42 running /catch.rex line 10:  Arithmetic overflow/underflow.",
        ],
        "{traceback}"
    );
}

/// spec: instr.finally.trace
///
/// A FINALLY clause traced ahead of a `CALL ON` handler that then fails is
/// traced again the next time control reaches it, as the oracle traces it:
/// once in each pass of the loop.
#[test]
fn a_finally_clause_traced_ahead_of_a_failing_handler_is_traced_when_next_reached() {
    let program = "call on notready\ntrace r\ndo i = 1 to 2\n  do\n    do\n      \
                   if i = 1 then x = linein('/nonexistent/zz') || (1/0)\n      \
                   else x = 1\n    finally\n      say 'fin' i\n    end\n  catch syntax\n    \
                   say 'c' i\n  end\nend\nexit\nnotready: y = 1/0; return\n";
    let trace = stderr_of(program);
    let finally = trace
        .lines()
        .filter(|line| *line == "     8 *-*     finally")
        .count();
    assert_eq!(finally, 2, "{trace}");
}

/// spec: instr.finally.trace, instr.finally.handlers
///
/// Without a SIGNAL trap the handler runs on entry to FINALLY. With one,
/// FINALLY finishes and the original label executes its first clause before
/// the handler runs. Its error traceback names that clause as the caller.
#[test]
fn a_finally_clause_a_handler_ends_is_still_traced() {
    let untrapped = stderr_of(
        "trace r\ncall on notready name r\ndo\n  x = linein('no-such-file.txt') || (1/0)\n\
         finally\n  say 'clause'\nend\nexit\n::routine r\n  say 'r'\n  y = 1 + 'a'\n",
    );
    let lines: Vec<&str> = untrapped.lines().take(5).collect();
    assert_eq!(
        lines,
        [
            "     2 *-* call on notready name r",
            "     3 *-* do",
            "     4 *-*   x = linein('no-such-file.txt') || (1/0)",
            "     5 *-* finally",
            "    11 *-* y = 1 + 'a'",
        ],
        "{untrapped}"
    );
    let trapped = stderr_of(
        "trace r\ncall on notready name r\nsignal on syntax\ndo\n  \
         x = linein('no-such-file.txt') || (1/0)\nfinally\n  say 'clause'\nend\nexit\n\
         syntax: say 'syntax' sigl rc; exit\n::routine r\n  say 'r'\n  y = 1 + 'a'\n",
    );
    let lines: Vec<&str> = trapped.lines().take(13).collect();
    assert_eq!(
        lines,
        [
            "     2 *-* call on notready name r",
            "     3 *-* signal on syntax",
            "     4 *-* do",
            "     5 *-*   x = linein('no-such-file.txt') || (1/0)",
            "     6 *-* finally",
            "     7 *-*   say 'clause'",
            "       >>>     \"clause\"",
            "     8 *-* end",
            "    10 *-* syntax:",
            "    10 *-* say 'syntax' sigl rc;",
            "       >>>   \"syntax 5 42\"",
            "    13 *-* y = 1 + 'a'",
            "    10 *-* say 'syntax' sigl rc;",
        ]
    );
    // The handler's error ends the first iteration before the label can loop.
    let again = stderr_of(
        "trace r\ncall on notready name r\nsignal on syntax\nn = 0\nagain:\ndo\n  \
         if n = 0 then x = linein('no-such-file.txt') || (1/0)\nfinally\n  say 'clause'\nend\n\
         exit\nsyntax: n = 1; signal on syntax; signal again\n::routine r\n  say 'r'\n  \
         y = 1 + 'a'\n",
    );
    let finally = again
        .lines()
        .filter(|line| *line == "     8 *-* finally")
        .count();
    assert_eq!(finally, 1, "{again}");
}

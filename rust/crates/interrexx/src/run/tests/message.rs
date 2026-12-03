use super::*;
use interrexx_inventory::errors::expand;

/// A bound on every run here: some start activities, and a program end
/// waits for an activity nothing can wake.
const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// **The two message-send indents, pinned here because nothing else in the
/// tree can pin them**, for the reason
/// [`super::result::task_9s_two_new_indents_are_the_oracles_own_and_normalisation_cannot_see_them`]
/// gives: `tests/trace_oracle.rs` and `tests/corpus.rs` both compare through
/// DEVIATION 0's `normalize_stderr`, which collapses exactly the space run
/// these two lines differ in. A unit test's own `assert_eq!` is outside
/// either comparison function.
#[test]
fn a_message_sends_two_indents_are_the_oracles_own_and_normalisation_cannot_see_them() {
    let mut interp = Interp::new();
    run_source(
        &mut interp,
        b"trace i\ndo ii = 1 to 1\n  say 'abc'~length\nend\n",
    )
    .expect("the program runs");
    assert_eq!(
        String::from_utf8(interp.trace.clone()).expect("trace is UTF-8"),
        concat!(
            "     2 *-* do ii = 1 to 1\n",
            "       >L>   \"1\"\n",
            "       >L>   \"1\"\n",
            "       >K>   \"TO\" => \"1\"\n",
            "       >=>   II <= \"1\"\n",
            "     3 *-*   say 'abc'~length\n",
            "       >L>     \"abc\"\n",
            "       >M>     \"LENGTH\" => \"3\"\n",
            "       >>>     \"3\"\n",
            "     4 *-* end\n",
            "     2 *-* do ii = 1 to 1\n",
            "       >V>     II => \"1\"\n",
            "       >>>     \"1\"\n",
            "       >>>     \"2\"\n",
            "       >=>     II <= \"2\"\n",
        )
    );

    let outcome = crate::run_program(
        "/abs/nested.rex",
        b"do ii = 1 to 1\n  do jj = 1 to 1\n    say 'abc'~length(1)\n  end\nend\n".to_vec(),
        crate::Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        String::from_utf8(outcome.stderr).expect("the report is UTF-8"),
        expand(concat!(
            "       *-* ⟨101.20¦LENGTH¦String⟩\n",
            "     3 *-*     say 'abc'~length(1)\n",
            "Error 93 running /abs/nested.rex line 3:  ⟨93⟩\n",
            "Error 93.902:  ⟨93.902¦0⟩\n",
        ))
    );
}

/// The corpus program `rel` reads as a source string, so that a trace
/// expectation and the program it was captured from cannot drift apart:
/// editing the `.rex` file changes what this test runs, and the assertion
/// below then names the line it no longer matches.
macro_rules! corpus_source {
    ($rel:literal) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/", $rel))
    };
}

/// Runs `source` at `path` and asserts stderr is exactly `expected`.
fn assert_stderr(path: &str, source: &str, expected: &str) {
    let outcome = crate::run_program(
        path,
        source.as_bytes().to_vec(),
        crate::Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        String::from_utf8(outcome.stderr).expect("the trace is UTF-8"),
        expand(expected),
        "the compiled stream"
    );
}

/// **A `::METHOD` activation's own trace indents, pinned here because
/// nothing else in the tree can pin them.**
#[test]
fn a_method_activations_trace_indents_are_the_oracles_own_and_normalisation_cannot_see_them() {
    assert_stderr(
        "/abs/method_trace_invocation.rex",
        corpus_source!("lang/method_trace_invocation.rex"),
        concat!(
            "     2 *-* say .K~m(3)\n",
            "       >E>   .K => \"The K class\"\n",
            "       >L>   \"3\"\n",
            "       >A>   \"3\"\n",
            "       >I> ⟨101.19¦M¦K¦/abs/method_trace_invocation.rex⟩\n",
            "     9 *-* use arg n\n",
            "       >>>   \"3\"\n",
            "       >=>   N <= \"3\"\n",
            "    10 *-* return n + 1\n",
            "       >V>   N => \"3\"\n",
            "       >L>   \"1\"\n",
            "       >O>   \"+\" => \"4\"\n",
            "       >>>   \"4\"\n",
            "       <I< ⟨101.19¦M¦K¦/abs/method_trace_invocation.rex⟩\n",
            "       >M>   \"M\" => \"4\"\n",
            "       >>>   \"4\"\n",
            "     3 *-* say 'after'\n",
            "       >L>   \"after\"\n",
            "       >>>   \"after\"\n",
        ),
    );

    assert_stderr(
        "/abs/method_trace_nested.rex",
        corpus_source!("lang/method_trace_nested.rex"),
        concat!(
            "     2 *-* do i = 1 to 1\n",
            "       >L>   \"1\"\n",
            "       >L>   \"1\"\n",
            "       >K>   \"TO\" => \"1\"\n",
            "       >=>   I <= \"1\"\n",
            "     3 *-*   say .K~outer\n",
            "       >E>     .K => \"The K class\"\n",
            "       >I> ⟨101.19¦OUTER¦K¦/abs/method_trace_nested.rex⟩\n",
            "    10 *-* return .K~inner\n",
            "       >E>   .K => \"The K class\"\n",
            "       >I> ⟨101.19¦INNER¦K¦/abs/method_trace_nested.rex⟩\n",
            "    14 *-* return 'deep'\n",
            "       >L>   \"deep\"\n",
            "       >>>   \"deep\"\n",
            "       <I< ⟨101.19¦INNER¦K¦/abs/method_trace_nested.rex⟩\n",
            "       >M>   \"INNER\" => \"deep\"\n",
            "       >>>   \"deep\"\n",
            "       <I< ⟨101.19¦OUTER¦K¦/abs/method_trace_nested.rex⟩\n",
            "       >M>     \"OUTER\" => \"deep\"\n",
            "       >>>     \"deep\"\n",
            "     4 *-* end\n",
            "     2 *-* do i = 1 to 1\n",
            "       >V>     I => \"1\"\n",
            "       >>>     \"1\"\n",
            "       >>>     \"2\"\n",
            "       >=>     I <= \"2\"\n",
        ),
    );
}

/// **An untrapped condition inside a `::METHOD` body echoes two clauses,
/// innermost first, and neither carries an indent from the other.**
#[test]
fn a_condition_inside_a_method_body_echoes_the_body_and_then_the_send() {
    assert_stderr(
        "/abs/method_body_raises.rex",
        corpus_source!("lang/method_body_raises.rex"),
        concat!(
            "     9 *-* say 1/0\n",
            "     4 *-* say .K~boom\n",
            "Error 42 running /abs/method_body_raises.rex line 9:  ⟨42⟩\n",
            "Error 42.3:  ⟨42.3⟩\n",
        ),
    );
}

/// **The receiver a callee's calling convention carries**: an internal
/// routine has its caller's, however it was entered, a `CALL ON` trap included
/// (whose effect `r[instr.call.on.receiver]`'s example shows), and a `::ROUTINE`
/// has none.
#[test]
fn an_internal_routine_carries_its_callers_receiver_and_a_routine_none() {
    let caller = ObjRef::small_int(7).expect("7 fits the tag");
    let label = Entered::Label(0);
    let routine = Entered::Routine(crate::InstalledRoutine {
        program: ProgramId::nth(0),
        directive: 0,
    });

    assert_eq!(
        entered_receiver(label, Some(caller)),
        Some(caller),
        "an internal routine did not inherit its caller's receiver"
    );
    assert_eq!(
        entered_receiver(routine, Some(caller)),
        None,
        "a ::ROUTINE inherited a receiver"
    );
    // A caller with no receiver of its own has none to pass on, whichever
    // route is taken: the top-level control's own state.
    for entered in [label, routine] {
        assert_eq!(entered_receiver(entered, None), None);
    }
}

/// **What a `REPLY` leaves on stderr, in every `cargo test` rather than only
/// under the corpus gate.**
#[test]
fn a_value_returned_after_a_reply_reports_the_oracles_own_98_936() {
    assert_stderr(
        "/abs/method_reply.rex",
        corpus_source!("lang/method_reply.rex"),
        concat!(
            "    20 *-* return 'returned'\n",
            "Error 98 running /abs/method_reply.rex line 20:  ⟨98⟩\n",
            "Error 98.936:  ⟨98.936⟩\n",
        ),
    );

    // The same raise from a program whose main body chose its own exit status,
    // which is where a raise that settled the status would show.
    assert_stderr(
        "/abs/method_reply_exit_status.rex",
        corpus_source!("lang/method_reply_exit_status.rex"),
        concat!(
            "    17 *-* return 'boom'\n",
            "Error 98 running /abs/method_reply_exit_status.rex line 17:  ⟨98⟩\n",
            "Error 98.936:  ⟨98.936⟩\n",
        ),
    );
    let outcome = crate::run_program(
        "/abs/method_reply_exit_status.rex",
        corpus_source!("lang/method_reply_exit_status.rex")
            .as_bytes()
            .to_vec(),
        crate::Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 7, "the compiled stream");

    // The adjacent success: a bare `RETURN` after a `REPLY` is legal, and the
    // rest of the body's own `SAY` still reaches stdout.
    let outcome = crate::run_program(
        "/abs/bare-return-after-reply.rex",
        b"say .K~m\n::class K\n::method m class\n  reply 'replied'\n  say 'tail'\n  return\n"
            .to_vec(),
        crate::Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.stderr, b"", "the compiled stream");
    assert_eq!(outcome.stdout, b"replied\ntail\n", "the compiled stream");
    assert_eq!(outcome.exit_code, 0, "the compiled stream");
}

/// **A second `REPLY` reports the oracle's own 98.935**, on the terms the test
/// above states for 98.936: a `cargo test` instrument for a refusal whose
/// whole difference is on stderr.
#[test]
fn a_second_reply_reports_the_oracles_own_98_935() {
    assert_stderr(
        "/abs/method_reply_twice.rex",
        corpus_source!("lang/method_reply_twice.rex"),
        concat!(
            "    14 *-* reply 'two'\n",
            "Error 98 running /abs/method_reply_twice.rex line 14:  ⟨98⟩\n",
            "Error 98.935:  ⟨98.935⟩\n",
        ),
    );
}

/// **What `GUARD` answers, and the refusals beside it, in every `cargo
/// test`.**
#[test]
fn the_guard_instructions_answers_and_their_refusals() {
    struct Row {
        name: &'static str,
        source: &'static str,
        stdout: &'static [u8],
        exit_code: i32,
        stderr_contains: &'static str,
    }
    let rows = [
        Row {
            name: "every spelling in a class method, each a no-op",
            source: corpus_source!("lang/method_guard_instruction.rex"),
            stdout: b"guarded\n",
            exit_code: 0,
            stderr_contains: "",
        },
        Row {
            name: "GUARD outside a method invocation, 99.911",
            source: "say 'before'\nguard on\n",
            stdout: b"before\n",
            exit_code: 157,
            stderr_contains: "⟨99.911⟩",
        },
        Row {
            name: "a WHEN whose value is neither 0 nor 1, GUARD's own 34.902",
            source: "say .K~m\n::class K\n::method m class\n  expose v\n  v = 'x'\n  \
                     guard on when v\n  return 'no'\n",
            stdout: b"",
            exit_code: 222,
            stderr_contains: "Value of expression following GUARD keyword must be exactly",
        },
        Row {
            name: "a WHEN that does not hold with no other activity, where the oracle \
                   blocks for ever",
            source: "say .K~m\n::class K\n::method m class\n  expose v\n  v = 0\n  \
                     guard on when v = 1\n  return 'no'\n",
            stdout: b"",
            exit_code: crate::NOT_IMPLEMENTED_EXIT,
            stderr_contains: "a wait that nothing left to run can end",
        },
    ];
    for row in rows {
        let outcome = crate::run_program(
            "/abs/guard-surface.rex",
            row.source.as_bytes().to_vec(),
            crate::Invocation::none().with_deadline(RUN_DEADLINE),
        );
        let stderr = String::from_utf8_lossy(&outcome.stderr).into_owned();
        assert_eq!(outcome.stdout, row.stdout, "{}", row.name);
        assert_eq!(outcome.exit_code, row.exit_code, "{}", row.name);
        if row.stderr_contains.is_empty() {
            assert_eq!(stderr, "", "{}", row.name);
        } else {
            assert!(
                stderr.contains(&expand(row.stderr_contains)),
                "{}: stderr was {stderr:?}",
                row.name
            );
        }
    }
}

/// A started send that raises: its traceback on its own activity at once,
/// `~hasError` answering `1` once waited on, and `~result` raising it again
/// with the condition object's own traceback and the `~result` clause's line.
#[test]
fn a_started_method_that_raises_has_an_error_and_reraises_at_result() {
    const PATH: &str = "/tmp/message-has-error.rex";
    let source = b"o = .K~new\n\
                   m = o~start('M')\n\
                   m~wait\n\
                   say 'haserror' m~hasError 'completed' m~completed\n\
                   say 'result' m~result\n\
                   say 'never'\n\
                   ::class K\n\
                   ::method M\n\
                   \x20 return 1/0\n";
    let outcome = crate::run_program(
        PATH,
        source.to_vec(),
        crate::Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 214, "256 - 42");
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "haserror 1 completed 1\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stderr),
        expand(&format!(
            "\x20    9 *-* return 1/0\n\
             Error 42 running {PATH} line 9:  ⟨42⟩\n\
             Error 42.3:  ⟨42.3⟩\n\
             \x20    9 *-* return 1/0\n\
             Error 42 running {PATH} line 5:  ⟨42⟩\n\
             Error 42.3:  ⟨42.3⟩\n"
        ))
    );
}

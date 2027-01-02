//! What the driver did: which bodies it drove and which clauses it stepped.

use super::super::{CALL_SITE_CACHE, QUICKENING};
use super::{
    arith_hint_skips, call_site_hits, clause_op_entries, cold_parts, condition_runs, const_builds,
    exec_splits, forget_value_regions, frame_floor_high_water, load_constant_builds, loop_tests,
    run_chunk_entries, stackless_entries, trace_op_echoes, value_region_ends, value_region_runs,
};
use crate::scheduler::{Scripted, script, take_scripted};
use crate::{Invocation, Outcome, execute, run_program};

/// A bound on every run here: some start activities, and a program end
/// waits for an activity nothing can wake.
const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// The path these programs are reported under. Nothing reads it back: no
/// program below raises, so it never reaches a report.
const TEST_PATH: &str = "/nonexistent/ir-drive-test.rex";

#[test]
fn literal_parse_in_interpret_writes_to_the_callers_slots() {
    let outcome = run_program(
        TEST_PATH,
        br#"
a = 'A'; b = 'B'; c = 'C'
yy = 'Y'; zz = 'Z'
interpret "parse value 'foo bar' with zz yy; parse value 'new' with fresh"
say a b c zz yy value('fresh')
"#
        .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(outcome.stdout, b"A B C foo bar new\n");
}

#[test]
fn use_arg_runs_only_the_needed_defaults_after_binding_earlier_targets() {
    let outcome = run_program(
        TEST_PATH,
        br#"
value = 40
call fill >value, , 'provided'
call fill >value, 10, ''
call fill >value, , , 'after'
say value
call countFirst
exit
fill:
  procedure
  trace i
  use strict arg >base, derived = (base + 1), tag = (mark()), suffix = '.'
  trace off
  say derived '['tag']' suffix
  base = base + 1
  return
countFirst:
  signal on syntax name refused
  use strict arg optional = (mark()), required
  return
refused:
  say condition('o')~code
  return
mark:
  say 'default ran'
  return 'default'
"#
        .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(
        outcome.stdout,
        b"41 [provided] .\n10 [] .\ndefault ran\n43 [default] after\n43\n40.3\n"
    );
    assert_eq!(stderr.matches("MARK =>").count(), 1, "{stderr}");
    assert_eq!(stderr.matches(">R>").count(), 3, "{stderr}");
}

/// A program that enters three bodies: its own main body, the internal label
/// `sub` a `CALL` transfers to, and the `::ROUTINE` body a second `CALL`
/// resolves to.
const THREE_BODIES: &[u8] = b"\
call sub
call rtn
exit
sub:
  return
::routine rtn
  return
";

/// Runs [`THREE_BODIES`] on `engine`, on **this** thread.
fn drive() -> (Outcome, usize) {
    let before = run_chunk_entries();
    let outcome = execute(
        TEST_PATH,
        THREE_BODIES.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    (outcome, run_chunk_entries() - before)
}

#[test]
fn the_ir_engine_drives_every_body_the_program_enters() {
    let (outcome, driven) = drive();
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        driven, 3,
        "the IR engine drove {driven} chunks where the program has three \
         bodies: its main body, the CALLed label, and the ::ROUTINE. Fewer \
         means a way of entering an activation did not reach the compiled \
         stream, which every later promotion would then silently skip"
    );
}

/// A three-pass loop over a one-clause body: the loop's `DO` clause and each
/// of the three body clauses are stepped from the chunk.
#[test]
fn the_ir_engine_steps_a_loop_body_from_the_chunk() {
    const COUNTED_LOOP: &[u8] = b"do i = 1 to 3\n  nop\nend\n";

    let before = clause_op_entries();
    let outcome = execute(
        TEST_PATH,
        COUNTED_LOOP.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stepped = clause_op_entries() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        stepped, 4,
        "the IR engine stepped {stepped} clauses from the chunk where a \
         three-pass loop over a one-clause body has four: its own DO clause \
         and one body clause per pass"
    );
}

/// A `DO ... END` block's two body clauses and its `END` are stepped from the
/// chunk too.
#[test]
fn the_ir_engine_steps_a_simple_blocks_body_from_the_chunk() {
    let before = clause_op_entries();
    let outcome = execute(
        TEST_PATH,
        b"do\n  nop\n  nop\nend\n".to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stepped = clause_op_entries() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        stepped, 4,
        "the IR engine stepped {stepped} clauses from the chunk where a block \
         over two clauses has four: its own DO clause, both body clauses and its END"
    );
}

/// An `IF`'s chosen branch is stepped from the chunk, on both paths.
#[test]
fn the_ir_engine_steps_an_ifs_chosen_branch_from_the_chunk() {
    // `IF`, `THEN`, `say 'a'`, `ELSE`, `say 'b'`, `say 'c'` -- four clauses
    // run on either path, and which four is what differs.
    for (condition, expected, path) in [("1 = 1", 4, "then"), ("1 = 0", 4, "else")] {
        let program = format!("if {condition} then say 'a'\nelse say 'b'\nsay 'c'\n");
        let before = clause_op_entries();
        let outcome = execute(
            TEST_PATH,
            program.into_bytes(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        let stepped = clause_op_entries() - before;
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            stepped, expected,
            "the IR engine stepped {stepped} clauses from the chunk on the {path} path, where \
             the IF's own clause, the branch marker, the branch body and the clause after the \
             whole construct are four"
        );
    }
}

/// A `SELECT`'s own header, every listed `WHEN` it tests, and the branch that
/// wins are all stepped from the chunk.
#[test]
fn the_ir_engine_steps_a_selects_chosen_branch_from_the_chunk() {
    // The matched path: the `SELECT` clause, both `WHEN` clauses, the winning
    // `THEN` marker and its body, and the clause after the whole construct.
    // The `END` is not among them and is not missing: one true `WHEN` resumes
    // past it.
    for (program, expected, path) in [
        (
            "select\n  when 1 = 0 then nop\n  when 2 = 2 then nop\n  otherwise nop\nend\nnop\n",
            6,
            "matched when",
        ),
        (
            "select\n  when 1 = 0 then nop\n  otherwise nop\nend\nnop\n",
            6,
            "otherwise",
        ),
    ] {
        let before = clause_op_entries();
        let outcome = execute(
            TEST_PATH,
            program.as_bytes().to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        let stepped = clause_op_entries() - before;
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            stepped, expected,
            "the IR engine stepped {stepped} clauses from the chunk on the {path} path, where \
             the SELECT's own clause, each listed WHEN's clause, the chosen branch's clauses and \
             the clause after the whole construct are {expected}"
        );
    }
}

/// A body entered with `TRACE R` already in force echoes its promoted clauses
/// from the chunk's own [`crate::ir::Op::TraceClause`], rather than from the
/// clause unit's run-time gate.
#[test]
fn a_body_entered_under_trace_r_echoes_its_promoted_clause_from_the_chunk() {
    const ENTERED_TRACED: &[u8] = b"\
trace r
call sub
exit
sub:
  if 1 = 1 then nop
  return
";
    let before = trace_op_echoes();
    let outcome = execute(
        TEST_PATH,
        ENTERED_TRACED.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let echoed = trace_op_echoes() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        echoed, 5,
        "the compiled stream emitted {echoed} clause echoes from a trace op where the callee's \
         promoted clauses -- its label, its IF, its THEN, its NOP and its RETURN -- owe one each, \
         so either its chunk was not compiled for the setting it was entered under or the ops it \
         carries did not run"
    );
}

/// The negative control for the count above: the identical construct with
/// everything but `TRACE` unchanged emits no clause echo from a trace op.
#[test]
fn no_trace_op_echoes_without_the_setting() {
    const ENTERED_UNTRACED: &[u8] = b"call sub\nexit\nsub:\n  if 1 = 1 then nop\n  return\n";

    let before = trace_op_echoes();
    let outcome = execute(
        TEST_PATH,
        ENTERED_UNTRACED.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let echoed = trace_op_echoes() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        echoed, 0,
        "{echoed} clause echoes came from a trace op where no TRACE is in force, so the count \
         no longer tracks the compiled emission decision"
    );
}

/// A quickened arithmetic site handed operands the small-integer path cannot
/// take answers what the general path answers.
#[test]
fn a_quickened_site_falls_through_to_the_general_path() {
    // A `SELECT` rather than a table of programs, because a fresh program is a
    // fresh chunk with a fresh patch table: what this test needs is one site
    // reached repeatedly, having already been quickened by an earlier pass.
    const QUICKENED_THEN_WIDENED: &[u8] = b"\
numeric digits 3
zn = 1
do zi = 1 to 4
  say zn - 25
  say zn * 500
  select
    when zi = 1 then zn = 1000
    when zi = 2 then zn = 500
    when zi = 3 then zn = 0.5
    otherwise nop
  end
end
";

    let before = arith_hint_skips();
    let outcome = execute(
        TEST_PATH,
        QUICKENED_THEN_WIDENED.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let skipped = arith_hint_skips() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "-24\n500\n980\n5.00E+5\n475\n2.50E+5\n-24.5\n250\n",
        "a quickened arithmetic site answered something other than the general path's answer \
         for operands the small-integer path cannot take"
    );
    // Two sites, each falling through on the second pass and skipping the
    // attempt on the two after it.
    let expected = if QUICKENING { 4 } else { 0 };
    assert_eq!(
        skipped, expected,
        "the two sites skipped the small-integer attempt {skipped} times where {expected} was \
         due, so the hint is not being read back"
    );
}

/// The compiler finds no defect of its own (an op naming a register outside
/// its chunk, or a body shape the parser never builds) in an ordinary
/// program, so the counter `Interp::chunk_for` bumps on that loud refusal
/// stays at zero.
#[test]
fn no_body_is_refused() {
    let outcome = run_program(
        TEST_PATH,
        THREE_BODIES.to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        outcome.chunks_refused, 0,
        "the compiler refused a body as its own defect {} times in a three-body program",
        outcome.chunks_refused
    );
}

/// A call site reached on every pass of a loop resolves **once** and answers
/// from what it kept on every pass after that.
#[test]
fn a_call_site_resolves_once_and_answers_from_what_it_kept() {
    const TWO_SITES_IN_A_LOOP: &[u8] = b"\
do zi = 1 to 4
  call zsub zi
  say result
  call length 'abcde'
  say result
end
exit
zsub:
  use arg zn
  return zn * 10
";

    let before = call_site_hits();
    let outcome = execute(
        TEST_PATH,
        TWO_SITES_IN_A_LOOP.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let hits = call_site_hits() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "10\n5\n20\n5\n30\n5\n40\n5\n",
        "a call site answered from a resolution that was not its own"
    );
    // Two sites, each resolving on the first pass and answering from the site
    // on the three after it.
    let expected = if CALL_SITE_CACHE { 6 } else { 0 };
    assert_eq!(
        hits, expected,
        "the two sites answered from a kept resolution {hits} times where {expected} was due, so \
         the table is not being read back"
    );
}
/// **A slot resolved before the loop still names its own variable after the
/// frame has grown under it**, which is the wrong-answer risk a compiled write
/// and a kept control slot both carry.
#[test]
fn a_resolved_slot_still_names_its_variable_after_the_frame_grows() {
    const GROWS_UNDER_A_CACHED_SLOT: &[u8] = b"\
zc = 0
do zi = 1 to 4
  interpret 'zn' || zi || ' = ' || (zi * 10)
  zc = zc + zi
end
say zc zi
say zn1 zn2 zn3 zn4
call sub
say 'caller' zg
exit
sub: procedure expose zg
  zg = 2
  do zj = 1 to 3
    zg = zg + zj
  end
  interpret 'zfresh = 9'
  zg = zg + zfresh
  say 'callee' zg zj
  return
";

    let outcome = execute(
        TEST_PATH,
        GROWS_UNDER_A_CACHED_SLOT.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "10 5\n10 20 30 40\ncallee 17 4\ncaller 17\n",
        "the compiled stream did not answer the oracle's own bytes for this program"
    );
}

/// The adjacent case the test above needs to be pinned rather than
/// coincidental: **a control variable whose slot must not be resolved early at
/// all.**
#[test]
fn a_compound_control_resolves_its_tail_on_every_pass() {
    const A_MOVING_TAIL: &[u8] = b"\
za. = 0
zi = 1
do za.zi = 1 to 3
  if zi > 7 then leave
  zi = zi + 1
end
say zi za.1 za.2 za.3 za.8
";

    let outcome = execute(
        TEST_PATH,
        A_MOVING_TAIL.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "8 1 1 1 1\n",
        "a compound control's tail was resolved once instead of on every pass"
    );
}

/// A raise that escapes two open loops leaves the frame stack where it found
/// it, once per trap, however many times it happens.
#[test]
fn a_trapped_raise_gives_back_every_frame_the_loops_it_escaped_opened() {
    const TRAPS_OUT_OF_LOOPS: &[u8] = b"\
signal on syntax
zc = 0
retry:
do i = 1 to 2
  do k = 1 to 2
    zq = 1 / 0
  end
end
exit 1

syntax:
signal on syntax
zc = zc + 1
if zc > 4 then do
  say 'traps' zc
  exit 0
  end
signal retry
";

    let before = frame_floor_high_water();
    let outcome = execute(
        TEST_PATH,
        TRAPS_OUT_OF_LOOPS.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    // The adjacent success: five traps fired and the handler ran to its own
    // `EXIT`, so the frames really were opened and really were escaped. Without
    // this the assertion below is satisfied by a driver that never pushes one.
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "traps 5\n",
        "the program did not trap five times out of its loops, so what the \
         floor below says about frames is about some other program"
    );
    assert_eq!(
        frame_floor_high_water(),
        before,
        "an entry found frames another level had left open. Every driver \
         entry in this program is the activation's own, so each starts at a \
         floor of zero unless a raise walked out over open frames without \
         giving them back"
    );
}

/// A constant is built once however many times its op runs.
#[test]
fn a_long_constant_is_built_once_however_many_passes_read_it() {
    const ONE_CONSTANT: &[u8] = b"\
do i = 1 to 3
  zs = 'a literal too long to live in the handle'
end
say zs
";
    const TWO_CONSTANTS: &[u8] = b"\
do i = 1 to 3
  zs = 'a literal too long to live in the handle'
  zt = 'a second literal, also too long for the handle'
end
say zs zt
";

    let before = const_builds();
    let outcome = execute(
        TEST_PATH,
        ONE_CONSTANT.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let one = const_builds() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "a literal too long to live in the handle\n",
        "the program did not run its loop, so the build count is about some other program"
    );
    assert_eq!(
        one, 1,
        "one constant read on three passes was built {one} times, so `Op::Const` is \
         rebuilding its value instead of reading the one it interned"
    );

    let before = const_builds();
    let outcome = execute(
        TEST_PATH,
        TWO_CONSTANTS.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let two = const_builds() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "a literal too long to live in the handle a second literal, also too long for the \
         handle\n",
        "the program did not run its loop, so the build count is about some other program"
    );
    assert_eq!(
        two, 2,
        "two distinct constants over three passes were built {two} times, where one build \
         each is the whole of what the cache promises"
    );
}

/// A constant symbol is built once however many times its op runs, and each
/// distinct symbol gets its own entry.
#[test]
fn a_constant_symbol_is_built_once_and_each_one_gets_its_own_entry() {
    const THREE_PASSES: &[u8] = b"\
do i = 1 to 3
  zs = 1.50000000000
end
say zs
";
    const THIRTY_PASSES: &[u8] = b"\
do i = 1 to 30
  zs = 1.50000000000
end
say zs
";
    const TWO_SYMBOLS: &[u8] = b"\
do i = 1 to 3
  zs = 1.50000000000
  zt = 2.50000000000
end
say zs zt
";

    fn builds(program: &[u8], expected: &str) -> usize {
        let before = load_constant_builds();
        let outcome = execute(
            TEST_PATH,
            program.to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            expected,
            "the program did not produce its own values, so the build count below is \
             about some other program"
        );
        load_constant_builds() - before
    }

    let three = builds(THREE_PASSES, "1.50000000000\n");
    let thirty = builds(THIRTY_PASSES, "1.50000000000\n");
    let two = builds(TWO_SYMBOLS, "1.50000000000 2.50000000000\n");

    assert_eq!(
        three, thirty,
        "three passes built {three} constants and thirty built {thirty}, so \
         `Op::LoadConstant` is rebuilding its value per execution rather than reading \
         the one it interned"
    );
    assert_eq!(
        two,
        three + 1,
        "adding a second distinct constant symbol took the count from {three} to {two}, \
         where exactly one more build is what a table keyed by the symbol's own id \
         promises"
    );
}

/// Runs `program` on this thread, and how many callees the driver entered
/// by parking their caller's level.
fn stackless(program: &[u8]) -> (Outcome, usize) {
    let before = stackless_entries();
    let outcome = execute(
        TEST_PATH,
        program.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    (outcome, stackless_entries() - before)
}

/// Every Rexx-to-Rexx call a body's own ops make -- a `CALL`, a function
/// call, recursive, and a `::ROUTINE` either way -- runs its callee on the
/// driver's frame.
#[test]
fn a_call_op_runs_its_callee_on_the_drivers_own_frame() {
    let (outcome, entered) = stackless(
        b"call sub\nx = f(2)\ncall rtn\ny = rtn2()\nsay x y\nexit\n\
          sub:\n  return\nf: procedure\n  if arg(1) = 0 then return 0\n  \
          return f(arg(1) - 1) + 1\n::routine rtn\n  return\n::routine rtn2\n  return 'r'\n",
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "2 r\n");
    assert_eq!(
        entered, 6,
        "sub, f three times, rtn and rtn2 are the calls this program makes"
    );
}

/// An `INTERPRET`'s text runs on the driver's own frame, as a call in it does.
#[test]
fn an_interprets_text_runs_on_the_drivers_own_frame() {
    let (outcome, entered) = stackless(b"interpret 'call sub'\nexit\nsub:\n  say 'in'\n  return\n");
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "in\n");
    assert_eq!(entered, 2);
}

/// A block in an `INTERPRET`'s text catches what the text raises and goes on
/// there, and the `EXIT` of a handler that runs as its CATCH starts leaves
/// through its FINALLY.
#[test]
fn an_interprets_text_catches_in_its_own_blocks() {
    let run = |program: &str| {
        let outcome = crate::run_program(
            TEST_PATH,
            program.as_bytes().to_vec(),
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        (
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
        )
    };
    assert_eq!(
        run(
            "interpret \"do; say 1/0; catch syntax; say 'caught' rc; finally; say 'last'; end; \
             say 'on'\"\nsay 'after'\n"
        ),
        (0, "caught 42\nlast\non\nafter\n".to_owned(), String::new())
    );
    assert_eq!(
        run("call on user z name h\n\
             interpret \"do; say f() + 1/0; catch syntax; say 'caught'; finally; say 'last'; \
             end; say 'on'\"\nsay 'after'\nexit\n\
             f: raise user z return 1\nh: say 'handler'; exit 5\n"),
        (5, "handler\nlast\n".to_owned(), String::new())
    );
    // The blocks a failure leaves open in the text end with it.
    assert_eq!(
        run("do i = 1 to 2\ndo\n\
             interpret 'do j = 1 to 2; do; x = 1/0; end; end'\n\
             catch syntax\nsay 'caught' i\nend\nend\nsay 'after'\n"),
        (0, "caught 1\ncaught 2\nafter\n".to_owned(), String::new())
    );
}

/// Recursion by function call adds one call level per call and no native
/// stack: every level's call op is entered from the same driver frame.
#[test]
fn recursion_by_function_call_keeps_the_native_stack_flat() {
    let span = |depth: usize| {
        let program = format!(
            "say f({depth})\nexit\nf: procedure\n  if arg(1) = 0 then return 0\n  \
             return f(arg(1) - 1) + 1\n"
        );
        let outcome = crate::run_program(
            "flat.rex",
            program.into_bytes(),
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            format!("{depth}\n")
        );
        assert!(outcome.stack.max_depth > depth, "{:?}", outcome.stack);
        outcome.stack.bytes
    };
    let (shallow, deep) = (span(50), span(2000));
    assert!(
        deep <= shallow + 1024,
        "2000 levels took {deep} stack bytes against {shallow} for 50"
    );
}

/// Nested `INTERPRET`s take no native stack per level, whether the text itself
/// holds the next one or a routine it calls does, and one past the nesting
/// limit raises 11.1, which a trap outside them all takes.
#[test]
fn nested_interprets_keep_the_native_stack_flat() {
    // Eight mebibytes beyond the margin the interpreter keeps free.
    let run = |program: &str| {
        let outcome = crate::run_program_on_stack(
            TEST_PATH,
            program.as_bytes().to_vec(),
            Invocation::none().with_deadline(RUN_DEADLINE),
            40 * 1024 * 1024,
        );
        (
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
        )
    };
    let clean = |stdout: &str| (0, stdout.to_owned(), String::new());
    assert_eq!(
        run("n = 0\nz = 'n = n + 1; if n < 40000 then interpret z'\ninterpret z\nsay n\n"),
        clean("40000\n")
    );
    assert_eq!(
        run("n = 0\ncall r\nsay n\nexit\n\
             r: n = n + 1; if n < 20000 then interpret 'call r'; return\n"),
        clean("20000\n")
    );
    let limit = crate::run::MAX_ACTIVATION_DEPTH - 1;
    assert_eq!(
        run(
            "n = 0\nsignal on syntax\nz = 'n = n + 1; interpret z'\ninterpret z\n\
             syntax: say n condition('o')~code sigl\n"
        ),
        clean(&format!("{limit} 11.1 4\n"))
    );
}

/// A send made by an op of a body -- as a clause, as a value, in an argument,
/// and through each primitive method that runs a Rexx body -- runs that body
/// on the driver's frame. The method has two clauses so these sends exercise
/// the activation and resume path.
#[test]
fn a_send_op_runs_its_method_on_the_drivers_own_frame() {
    let (outcome, entered) = stackless(
        b"o = .c~new(1)\no~m\nx = o~m\nsay f(o~m) x\n\
          say .message~new(o, 'M')~send o~send('M') o~start('M')~result\n\
          say .context~package~findRoutine('R')~call\nexit\n\
          f: return arg(1)\n\
          ::routine r\n  return 'r'\n\
          ::class c\n::method init\n  return\n::method m\n  nop\n  return 'm'\n",
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "m m\nm m m\nr\n");
    assert_eq!(
        entered, 8,
        "INIT, m by clause, by value and in f's argument, f, m by Message~send and by \
         Object~send, and r by Routine~call are the bodies this program enters; Object~start's \
         m is its started activity's root"
    );
}

/// `~new` into a subclass's `INIT` that sends `~new` again adds no native
/// stack per level, for every class whose own `NEW` sends `INIT`.
#[test]
fn recursion_by_new_into_init_keeps_the_native_stack_flat() {
    let mut recursive = Vec::new();
    for (class, args) in [
        ("Object", ""),
        ("Array", ""),
        ("Directory", ""),
        ("StringTable", ""),
        ("Table", ""),
        ("IdentityTable", ""),
        ("Set", ""),
        ("Bag", ""),
        ("Relation", ""),
        ("Class", "'Z'"),
        ("MutableBuffer", ""),
        ("WeakReference", "1"),
    ] {
        let span = |depth: usize| {
            let program = format!(
                ".local~n = {depth}\nx = .k~new({args})\nsay .local~n\n\
                 ::class k subclass {class}\n::method init\n  .local~n = .local~n - 1\n  \
                 if .local~n > 0 then y = .k~new({args})\n"
            );
            let outcome = crate::run_program(
                "flat.rex",
                program.into_bytes(),
                Invocation::none().with_deadline(RUN_DEADLINE),
            );
            assert_eq!(outcome.exit_code, 0, "{class}: {:?}", outcome.stderr);
            assert_eq!(String::from_utf8_lossy(&outcome.stdout), "0\n", "{class}");
            assert!(
                outcome.stack.max_depth > depth,
                "{class}: {:?}",
                outcome.stack
            );
            outcome.stack.bytes
        };
        let (shallow, deep) = (span(50), span(500));
        if deep > shallow + 1024 {
            recursive.push(format!("{class}: {shallow} for 50, {deep} for 500"));
        }
    }
    assert!(recursive.is_empty(), "{recursive:#?}");
}

/// Recursion by send adds no native stack per level.
#[test]
fn recursion_by_send_keeps_the_native_stack_flat() {
    let span = |depth: usize| {
        let program = format!(
            "say .c~new~f({depth})\nexit\n::class c\n::method f\n  use arg n\n  \
             if n = 0 then return 0\n  return self~f(n - 1) + 1\n"
        );
        let outcome = crate::run_program(
            "flat.rex",
            program.into_bytes(),
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            format!("{depth}\n")
        );
        assert!(outcome.stack.max_depth > depth, "{:?}", outcome.stack);
        outcome.stack.bytes
    };
    let (shallow, deep) = (span(50), span(2000));
    assert!(
        deep <= shallow + 1024,
        "2000 levels took {deep} stack bytes against {shallow} for 50"
    );
}

/// Runs `program` on this thread with `outcomes` queued for its `Op::Exec`
/// instructions, and how many splits the driver handled.
fn scripted(program: &[u8], outcomes: &[Scripted]) -> (Outcome, usize) {
    let splits = exec_splits();
    script(outcomes);
    let outcome = execute(
        TEST_PATH,
        program.to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert!(
        take_scripted().is_none(),
        "a scripted outcome was not taken"
    );
    (outcome, exec_splits() - splits)
}

/// An `Op::Exec` or `Op::ExecWith` that answers `Park` waits, whether the
/// driver runs its region or a nested Rust frame does, and its instruction
/// runs once the activity wakes, and only then. `INTERPRET` is an
/// `Op::ExecWith`, which re-runs from its value without evaluating the
/// expression again; `DROP` is an `Op::Exec`.
#[test]
fn a_parked_exec_runs_its_instruction_once_woken() {
    for program in [
        &b"n = 0\nsay 'before'\ninterpret 'n = n + 1'\nsay 'after' n\n"[..],
        b"n = 0\nsay 'before'\ndo label l\n  interpret 'n = n + 1'\nend\nsay 'after' n\n",
        b"n = 1\nsay 'before'\ndrop m\nsay 'after' n\n",
    ] {
        let (parked, splits) = scripted(program, &[Scripted::Park]);
        assert_eq!(parked.exit_code, 0, "stderr: {:?}", parked.stderr);
        assert_eq!(String::from_utf8_lossy(&parked.stdout), "before\nafter 1\n");
        assert_eq!(splits, 0);
    }
}

/// A `REPLY` answers `Split`, once, and its body goes on past it.
#[test]
fn a_reply_splits_once() {
    let (outcome, splits) = scripted(
        b"say .k~new~m\n::class k\n::method m\n  reply 1\n  say 'rest'\n",
        &[],
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "1\nrest\n");
    assert_eq!(splits, 1);
}

#[test]
fn parse_trigger_calls_see_earlier_targets() {
    let (outcome, _) = scripted(
        b"parse value input() with head ' ' middle (separator(head)) tail, \
          empty +(position(tail)) last\n\
          say '['head']['middle']['tail']['empty']['last']'\nexit\n\
          input:\n  say 'source'\n  return 'x middlextail'\n\
          separator:\n  use arg value\n  say 'separator:' value\n  return value\n\
          position:\n  use arg value\n  say 'position:' value\n  return 2\n",
        &[],
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        outcome.stdout,
        b"source\nseparator: x\nposition: tail\n[x][middle][tail][][]\n"
    );
}

/// A `REPLY`'s expression runs as the method chunk's own ops: a call in it
/// resolves at its call site once and answers from the site on every later
/// invocation. Outside a method the
/// refusal comes before the expression, so a call in it does not run.
#[test]
fn a_reply_value_runs_from_its_compiled_ops() {
    let before = call_site_hits();
    let (outcome, splits) = scripted(
        b"o = .k~new\ndo zi = 1 to 4\n  say o~m(zi)\nend\n::class k\n::method m unguarded\n  \
          use arg zn\n  reply zf(zn) + 1\n::routine zf\n  use arg zv\n  return zv * 10\n",
        &[],
    );
    let hits = call_site_hits() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "11\n21\n31\n41\n");
    assert_eq!(splits, 4);
    let expected = if CALL_SITE_CACHE { 3 } else { 0 };
    assert_eq!(
        hits, expected,
        "the REPLY's call answered from its site {hits} times where {expected} was due, so its \
         expression did not run from the chunk"
    );

    let (outcome, splits) = scripted(
        b"say .k~new~m\n::class k\n::method m\n  call sub\n  return 'm'\nsub:\n  \
          reply zf()\n  return\n::routine zf\n  say 'zf ran'\n  return 1\n",
        &[],
    );
    assert_eq!(outcome.exit_code, 157, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "",
        "a REPLY outside a method evaluated its expression before refusing"
    );
    assert_eq!(splits, 0);
}

/// A `RAISE`'s expressions run as the chunk's own ops: a call in one resolves
/// at its call site once and answers from the site on every later
/// invocation. A bad `SYNTAX`
/// number is refused before `DESCRIPTION` runs. An `ADDITIONAL` array
/// request waits for `RETURN`'s expression.
#[test]
fn a_raise_runs_its_expressions_from_its_compiled_ops() {
    let before = call_site_hits();
    let outcome = execute(
        TEST_PATH,
        b"call on user zu name zh\ndo zi = 1 to 4\n  call zr zi\n  say result\nend\nexit\n\
          zh: return\n::routine zr\n  use arg zn\n  \
          raise user zu description (zf(zn)) return (zf(zn) + 1)\n\
          ::routine zf\n  use arg zv\n  return zv * 10\n"
            .to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let hits = call_site_hits() - before;
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "11\n21\n31\n41\n");
    // Three sites, the `CALL` and the RAISE's two, each resolving on the
    // first pass and answering from the site on the three after it. Walked,
    // the RAISE's two never answer from a site.
    let expected = if CALL_SITE_CACHE { 9 } else { 0 };
    assert_eq!(
        hits, expected,
        "the RAISE's calls answered from their sites {hits} times where {expected} was due, so \
         its expressions did not run from the chunk"
    );

    for (program, stdout) in [
        (
            &b"signal on syntax name zs\nraise syntax ('abc') description (zf('d')) \
               return (zf('r'))\nzs: say condition('o')~code\nexit\n\
               ::routine zf\n  say 'zf ran' arg(1)\n  return 1\n"[..],
            "33.904\n",
        ),
        (
            &b"signal on syntax name zs\nraise syntax 40.1 additional (.nil) \
               return (zf('r'))\nzs: say condition('o')~code\nexit\n\
               ::routine zf\n  say 'zf ran' arg(1)\n  return 1\n"[..],
            "zf ran r\n98.939\n",
        ),
    ] {
        let outcome = execute(
            TEST_PATH,
            program.to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            stdout,
            "a RAISE evaluated an expression past the check that fails it"
        );
    }
}

/// A loop's `WHILE` and `UNTIL` run from the chunk's compiled condition ops on
/// every test, the `DO`'s own first one included; a condition holding a call
/// does not compile there, and under `TRACE I` the loop's test region runs
/// it instead.
#[test]
fn loop_conditions_run_from_their_compiled_ops() {
    let runs = |program: &[u8], expected_stdout: &str| {
        let before = condition_runs();
        let outcome = execute(
            TEST_PATH,
            program.to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        let ran = condition_runs() - before;
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        ran
    };
    // Tested at k = 0, 1, 2 and 3: four tests, the last ending the loop.
    assert_eq!(
        runs(b"k = 0\ndo while k < 3\n  k = k + 1\nend\nsay k\n", "3\n"),
        4
    );
    // Tested after each of three passes.
    assert_eq!(
        runs(b"k = 3\ndo until k = 0\n  k = k - 1\nend\nsay k\n", "0\n"),
        3
    );
    // A chain whose links are marked to append, run here as copies.
    assert_eq!(
        runs(
            b"s = ''\ndo until s || '-' || s || '-' || s == 'xx-xx-xx'\n  s = s || 'x'\nend\nsay s\n",
            "xx\n"
        ),
        2
    );
    assert_eq!(
        runs(
            b"t = 'ab'\ndo while length(t) > 0\n  t = substr(t, 2)\nend\nsay t'.'\n",
            ".\n"
        ),
        0,
        "a condition that calls a function ran from the side table, which cannot park"
    );
    // Tested at the `DO` and after each `ITERATE`: the pass boundary an
    // `ITERATE` reaches runs the compiled condition too.
    assert_eq!(
        runs(
            b"k = 0\ndo while k < 3\n  k = k + 1\n  iterate\nend\nsay k\n",
            "3\n"
        ),
        4
    );
    assert_eq!(
        runs(
            b"trace i\nk = 0\ndo while k < 1\n  k = k + 1\nend\ntrace o\nsay k\n",
            "1\n"
        ),
        0,
        "a condition run from ops under TRACE I would drop its intermediate lines"
    );
}

/// A loop's `WHILE` or `UNTIL` that the side table does not take runs from
/// the loop's test region: under `TRACE I`, as a comma list, where its
/// clause can change the `TRACE` setting, and under interactive debug.
#[test]
fn loop_conditions_the_side_table_leaves_run_from_their_test_region() {
    let runs = |program: &str, expected_stdout: &str| {
        let before = (condition_runs(), loop_tests(), value_region_runs());
        let outcome = execute(
            TEST_PATH,
            program.as_bytes().to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        (
            condition_runs() - before.0,
            loop_tests() - before.1,
            value_region_runs() - before.2,
        )
    };
    // Tested at k = 0, 1 and 2, under `TRACE I`: reads and operators, then a
    // call.
    assert_eq!(
        runs(
            "trace i\nk = 0\ndo while k < 2\n  k = k + 1\nend\ntrace o\nsay k\n",
            "2\n"
        ),
        (0, 3, 0)
    );
    assert_eq!(
        runs(
            "trace i\nk = 0\ndo while length(k) < 2 & k < 2\n  k = k + 1\nend\ntrace o\nsay k\n",
            "2\n"
        ),
        (0, 3, 0)
    );
    // An `UNTIL` comma list, tested after each of two passes.
    assert_eq!(
        runs(
            "k = 0\ndo until k > 0, k > 1\n  k = k + 1\nend\nsay k\n",
            "2\n"
        ),
        (0, 2, 0)
    );
    // A `WHILE` comma list holding a call.
    assert_eq!(
        runs(
            "k = 0\ndo while k < 2, length(k) = 1\n  k = k + 1\nend\nsay k\n",
            "2\n"
        ),
        (0, 3, 0)
    );
    // A `TRACE()` call in the condition.
    assert_eq!(
        runs(
            "k = 0\ndo while trace('o') \\== 'x' & k < 2\n  k = k + 1\nend\nsay k\n",
            "2\n"
        ),
        (0, 3, 0)
    );
    // Interactive debug, its pauses reading the queued lines.
    assert_eq!(
        runs(
            "do 50\n  queue ''\nend\ntrace ?r\nk = 0\ndo while length(k) = 1 & k < 2\n  \
             k = k + 1\nend\nsay k\n",
            "2\n"
        ),
        (0, 3, 0)
    );
}

/// Under interactive debug a loop condition run from the loop's test region
/// pauses where the `DO` clause did: once after the `DO`'s own first test,
/// before the traps that test raised, not after an `END`'s test, and after
/// the test an `ITERATE` ran. An `=` at the `DO`'s pause runs the whole `DO`
/// clause again, its control variable's start included. Each pause runs the
/// line `say "@" k`, then goes on.
#[test]
fn a_loop_test_region_pauses_where_its_do_clause_did() {
    let runs = |program: &str, first: &str| {
        let mut input = first.as_bytes().to_vec();
        for _ in 0..40 {
            input.extend_from_slice(b"say \"@\" k\n\n");
        }
        let outcome = execute(
            TEST_PATH,
            program.as_bytes().to_vec(),
            false,
            Invocation::none()
                .with_input(crate::ProgramInput::Bytes(input))
                .with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        String::from_utf8_lossy(&outcome.stdout).into_owned()
    };
    let iterates = "k = 0\ntrace ?r\ndo while k < 3\n  k = k + 1\n  if k = 2 then iterate\n  \
                    say 'body' k\nend\ntrace o\nsay 'k' k\n";
    assert_eq!(
        runs(iterates, ""),
        "@ 0\n@ 1\n@ 1\nbody 1\n@ 1\n@ 2\n@ 2\n@ 2\n@ 3\n@ 3\nbody 3\n@ 3\n@ 3\nk 3\n@ 3\n"
    );
    // The condition reads a stream that is not there, so each of its tests
    // raises `NOTREADY`, delivered after that test's pause.
    let traps = "call on notready\nk = 0\ntrace ?r\n\
                 do while linein('/nonexistent/x') == '' & k < 3\n  k = k + 1\n  \
                 if k = 2 then iterate\n  say 'body' k\nend\ntrace o\nsay 'k' k\nexit\n\
                 notready: say 'trap' k\nreturn\n";
    let once = "@ 0\n@ 0\ntrap 0\n@ 0\n@ 1\n@ 1\nbody 1\n@ 1\n@ 1\ntrap 1\n@ 1\n@ 2\n@ 2\n\
                @ 2\ntrap 2\n@ 2\n@ 2\n@ 3\n@ 3\nbody 3\n@ 3\n@ 3\ntrap 3\n@ 3\n@ 3\nk 3\n@ 3\n";
    assert_eq!(runs(traps, ""), once);
    // The `=` puts `i` back to 1 after the line before it set it to 5.
    assert_eq!(
        runs(
            "k = 0\ntrace ?r\ndo i = 1 to 2 while k < 3\n  k = k + 1\n  say 'body' i k\nend\n\
             trace o\nsay 'k' k\n",
            "i = 5\n=\n"
        ),
        "@ 0\n@ 1\nbody 1 1\n@ 1\n@ 2\nbody 2 2\n@ 2\n@ 2\nk 2\n@ 2\n"
    );
    assert_eq!(runs(traps, "=\n"), format!("@ 0\n@ 0\ntrap 0\n{}", once));
    // The test after the `ITERATE` raises, so the first loop ends with that
    // clause's pause still owed. The next loop doesn't take it over.
    assert_eq!(
        runs(
            "signal on syntax name failed\nk = 0\ntrace ?r\ndo while 3 / (1 - k) > 0\n  \
             k = k + 1\n  iterate\nend\nfailed:\ndo while k < 3\n  k = k + 1\n  \
             say 'body' k\nend\ntrace o\nsay 'k' k\n",
            ""
        ),
        "@ 0\n@ 1\n@ 1\n@ 1\n@ 2\nbody 2\n@ 2\n@ 3\nbody 3\n@ 3\n@ 3\nk 3\n@ 3\n"
    );
}

/// A `GUARD ... WHEN` runs its condition from its clause's own ops in every
/// setting: reads and operators, a call, a comma list, and under `TRACE I`.
/// None runs from the side table or a value region.
#[test]
fn guard_conditions_run_in_their_own_clause() {
    let runs = |method: &str, expected_stdout: &str| {
        let program = format!(
            "say .g~new~m\n::class g\n::method init\n  expose n\n  n = 2\n::method m\n  expose n\n{method}\n  return n\n"
        );
        let before = (condition_runs(), value_region_runs());
        let outcome = execute(
            TEST_PATH,
            program.into_bytes(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        let ran = (condition_runs() - before.0, value_region_runs() - before.1);
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        ran
    };
    assert_eq!(runs("  guard on when n * 2 = 4", "2\n"), (0, 0));
    assert_eq!(runs("  guard off when n > 1", "2\n"), (0, 0));
    assert_eq!(runs("  guard on when length(n) = 1", "2\n"), (0, 0));
    assert_eq!(runs("  guard on when n = 2, n > 1", "2\n"), (0, 0));
    assert_eq!(
        runs("  trace i\n  guard on when n = 2\n  trace o", "2\n"),
        (0, 0)
    );
}

/// A `GUARD ... WHEN` re-tested after a pinned wait -- reached from a method a
/// native method calls -- tests its condition from its clause's ops again,
/// as its first test did, and runs no value region.
#[test]
fn a_guard_retested_after_a_pinned_wait_tests_in_its_clause_again() {
    let program = "o = .g~new\nm = o~start('waiter')\ncall SysSleep 0.05\no~set\nsay m~result\n\
                   ::class g\n::method init\n  expose v\n  v = 0\n\
                   ::method set unguarded\n  expose v\n  v = 1\n\
                   ::method waiter unguarded\n  a = .array~of(2, 1)\n  a~sortWith(self)\n  \
                   return a~makeString('l', ' ')\n\
                   ::method compare unguarded\n  expose v\n  use arg l, r\n  \
                   guard off when check(v)\n  return l - r\n\
                   ::routine check\n  return arg(1) = 1\n";
    let before = value_region_runs();
    let outcome = execute(
        TEST_PATH,
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(outcome.stdout, b"1 2\n");
    assert_eq!(value_region_runs() - before, 0);
}

/// A `GUARD ... WHEN` whose condition raises, caught by a `CATCH` in a
/// method its own outer `WHEN` calls, leaves no test open behind it: the
/// outer `WHEN`'s test is its own.
#[test]
fn a_guard_condition_that_raises_leaves_no_test_open() {
    let program = "say .g~new~m\n::class g\n::method init\n  expose n\n  n = 2\n\
                   ::method m\n  expose n\n  guard on when n = 2 & self~probe = 1\n  \
                   return 'ok'\n::method probe\n  expose n\n  z = 0\n  do\n    \
                   guard on when n / z > 0\n  catch c = syntax\n    nop\n  end\n  return 1\n";
    let outcome = execute(
        TEST_PATH,
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(outcome.stdout, b"ok\n");
}

/// A `GUARD ... WHEN` whose condition is false but changed a variable the
/// `GUARD` watches while it ran tests again at once, where nothing else would
/// wake its wait: the method a condition calls bumps `v` each time, so the
/// fourth test holds.
#[test]
fn a_guard_condition_that_changes_its_watched_variable_tests_again() {
    let program = "o = .k~new\nsay o~m\n::class k\n::method init\n  expose v\n  v = 0\n\
                   ::method m\n  expose v\n  guard on when self~bump(v)\n  return 'v' v\n\
                   ::method bump unguarded\n  expose v\n  use arg seen\n  v += 1\n  \
                   return seen > 2\n";
    let outcome = execute(
        TEST_PATH,
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(outcome.stdout, b"v 4\n");
}

/// A value region's run leaves the construct frames and the temporaries as it
/// found them, both where it answers and where it raises: a `::CONSTANT`
/// expression's value chunk, whose region is the whole stream.
#[test]
fn a_value_region_leaves_the_frames_and_temporaries_as_it_found_them() {
    let before = value_region_ends();
    for (constant, code, stdout) in [("k (length('ab'))", 0, "2\n"), ("k (1 / 0)", 214, "")] {
        let program = format!("say .g~k\n::class g\n::constant {constant}\n");
        let outcome = execute(
            TEST_PATH,
            program.into_bytes(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, code, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), stdout);
    }
    let after = value_region_ends();
    assert_eq!(
        [
            after[0] - before[0],
            after[1] - before[1],
            after[2] - before[2]
        ],
        [1, 1, 0],
        "one run answered, one raised, and every run left both as it found them"
    );
}

/// A step function that finds no value region for its expression ends the
/// run loudly: a compiler gap, not a program error.
#[test]
fn a_value_region_lookup_that_misses_is_loud() {
    forget_value_regions(true);
    let outcome = execute(
        TEST_PATH,
        b"say .g~k\n::class g\n::constant k (length('ab'))\n".to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    forget_value_regions(false);
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert!(outcome.stdout.is_empty(), "{stderr}");
    assert!(
        stderr.contains("no value region for an expression a step function evaluates"),
        "{stderr}"
    );
}

/// A `PARSE` pattern operand, folded or traced, and each part of a
/// message-term target of `PARSE` and `USE ARG` run from their ops, and none
/// runs a value region.
#[test]
fn parse_operands_and_message_targets_run_their_ops() {
    let runs = |program: &str, expected_stdout: &str| {
        let before = value_region_runs();
        let outcome = execute(
            TEST_PATH,
            program.as_bytes().to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        value_region_runs() - before
    };
    let f = "exit\nf: return '-'\n";
    assert_eq!(
        runs(
            &format!("s.1 = 'a-b'\nparse var s.1 x (f()) y\nsay x y\n{f}"),
            "a b\n"
        ),
        0,
        "a compound source"
    );
    assert_eq!(
        runs(
            &format!("parse upper value 'a-b' with x (f()) y\nsay x y\n{f}"),
            "A B\n"
        ),
        0,
        "a folded source, filed past its operand"
    );
    // A parse string that is not a string is asked for its string value by
    // the walk's opening, which then runs the pattern's ops: an object, a
    // number too long to carry in a handle, a stem, and a later argument.
    assert_eq!(
        runs(
            &format!("parse value .object~new with x (f()) y\nsay x '|' y\n{f}"),
            "an Object | \n"
        ),
        0,
        "an object source"
    );
    assert_eq!(
        runs(
            &format!("n = 2**70\nparse var n x (f()) y\nsay x '|' y\n{f}"),
            "1.18059162E+21 | \n"
        ),
        0,
        "a number source"
    );
    assert_eq!(
        runs(
            &format!("s. = 'a-b'\nparse value s. with x (f()) y\nsay x y\n{f}"),
            "a b\n"
        ),
        0,
        "a stem source"
    );
    assert_eq!(
        runs(
            "call g 'a', .object~new\nexit\ng: parse arg x, y (f()) z\nsay x '|' y '|' z\nreturn\n\
             f: return 'Ob'\n",
            "a | an  | ject\n"
        ),
        0,
        "an object argument past a comma"
    );
    // A line read or built by the interpreter is walked by the opening too.
    assert_eq!(
        runs(
            &format!("queue 'a-b'\nparse pull x (f()) y\nsay x y\n{f}"),
            "a b\n"
        ),
        0,
        "a pulled line"
    );
    assert_eq!(
        runs(
            &format!("parse linein x (f()) y\nsay x '|' y\n{f}"),
            " | \n"
        ),
        0,
        "a line from LINEIN"
    );
    assert_eq!(
        runs(
            &format!("parse version x (f()) y (f()) .\nsay x\n{f}"),
            "REXX\n"
        ),
        0,
        "the version string"
    );
    assert_eq!(
        runs(
            "parse source x (f()) .\nsay x\nexit\nf: return ' '\n",
            &format!("{}\n", String::from_utf8_lossy(crate::version::PLATFORM))
        ),
        0,
        "the source string"
    );
    assert_eq!(
        runs(
            &format!("trace i\nparse value 'a-b c' with x (f()) y ' ' z\ntrace o\nsay x y z\n{f}"),
            "a b c\n"
        ),
        0,
        "under TRACE I, the operand from its ops and a literal pattern read in place"
    );
    assert_eq!(
        runs(
            "d = .directory~new\nparse value 'a b' with d~x d[k()]\nsay d~x d['K']\nexit\n\
             k: return 'K'\n",
            "a b\n"
        ),
        0,
        "the compiled walk's message-term targets: two receivers and an argument"
    );
    assert_eq!(
        runs(
            "d = .directory~new\ncall r 1\ncall r\nsay d~a d['K']\nexit\n\
             r: use arg d~a, d[k()] = 'z'\nreturn\nk: return 'K'\n",
            "1 z\n"
        ),
        0,
        "USE ARG's message-term targets, bound, defaulted and omitted"
    );
}

/// The compiled walk folds a `PARSE UPPER` or `PARSE LOWER` source, and `ARG`'s
/// strings, before it splits them: past a pattern operand its opening
/// evaluates, into a whole-string piece taken after it, over a later
/// argument, and for a string the fold leaves as it is.
#[test]
fn the_compiled_walk_folds_its_source() {
    let outcome = execute(
        TEST_PATH,
        b"parse upper value 'ab-cd ef' with x (f()) y z\nsay x '|' y '|' z\n\
          parse lower value 'AB-CD EF' with x (f()) y\nsay x '|' y\n\
          s = 'Gh-Ij'\nparse upper var s x (f()) +0 y\nsay x '|' y '|' s\n\
          call g 'kl-mn', 'Op qr'\nparse upper value 'ST-12' with x (f()) y\nsay x '|' y\nexit\n\
          f: return '-'\n\
          g: arg x (f()) y, z w\nsay x '|' y '|' z '|' w\nreturn\n"
            .to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "AB | CD | EF\nab | cd ef\nGH | -IJ | Gh-Ij\nKL | MN | OP | QR\nST | 12\n"
    );
}

/// The setter of a message-term target gets the assigned value ahead of the
/// term's arguments, leaves `RESULT` alone whatever it answers, and fails in
/// the clause of its `PARSE`, after the targets before it. A `USE ARG` with
/// no argument for the target sends none.
#[test]
fn a_message_target_sends_its_setter_and_keeps_result() {
    let outcome = execute(
        TEST_PATH,
        br"o = .c~new; result = 'kept'
parse value 'p q' with o~a[1] o~m(3,,5)
say o~log result
call r o, 1
o~log = ''
call r o
say o~log
signal on syntax name failed
parse value 'p q r' with x o~bad y
say 'not reached'
failed: say sigl condition('o')~code x symbol('Y')
exit
r: use arg o, o~m(7); say o~log symbol('RESULT'); result = 0; return
::class c
::attribute log
::method init
  expose log a; log = ''; a = self
::method a
  expose a; return a
::method '[]='
  expose log; log = log '[]='arg(1)'|'arg(2); return 'answer'
::method 'M='
  expose log; log = log 'm='arg(1)'|'arg(2)'|'arg(3, 'o')'|'arg(4)'|'arg(); return 'answer'
::method 'BAD='
  return 1/0
"
        .to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        concat!(
            " []=p|1 m=q|3|1|5|4 kept\n",
            " []=p|1 m=q|3|1|5|4 m=1|7|1||2 VAR\n",
            " LIT\n",
            "\n",
            "9 42.3 p LIT\n"
        )
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
}

/// A message-term target's parts are evaluated into registers apart from the
/// walk's own: the walk's filed parse string is all that roots it while the
/// walk reads it in place, so a part that reused its register would leave the
/// string to a collection inside the target's setter, and the pieces after
/// the target would read a dead string.
#[test]
fn a_parse_target_leaves_the_parse_string_rooted() {
    let outcome = crate::run_program_collect_every_alloc(
        TEST_PATH,
        b"d = .directory~new\ns = copies('ab', 20)\n\
          parse value s 'tail end' with x d~y z\nsay x '|' d~y '|' z\n"
            .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "abababababababababababababababababababab | tail | end\n"
    );
}

/// A `USE ARG` message-term target's value, the argument or its default, is
/// held in a register the target's parts do not reuse: a call in the target's
/// argument collects, and the setter must still be sent the default.
#[test]
fn a_use_arg_target_leaves_the_default_rooted() {
    let outcome = crate::run_program_collect_every_alloc(
        TEST_PATH,
        b"d = .directory~new\ncall r\nsay d['K']\nexit\n\
          r: use arg d[k()] = (copies('ab', 20))\nreturn\nk: return 'K'\n"
            .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "abababababababababababababababababababab\n"
    );
}

/// A loop's `WHILE` or `UNTIL` that calls or sends runs from the loop's test
/// region on every test -- the `DO`'s, after a pass that fell through, and
/// after an `ITERATE` -- and a Rexx method it sends to runs on the driver's
/// own frame. `TRACE I` runs it from the test region too.
#[test]
fn loop_conditions_that_send_run_from_their_test_region() {
    let run = |program: &[u8], expected_stdout: &str| {
        let (tests, entered) = (loop_tests(), stackless_entries());
        let outcome = execute(
            TEST_PATH,
            program.to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        (loop_tests() - tests, stackless_entries() - entered)
    };
    const COUNTER: &str = "::class c\n::method init\n  expose n\n  n = 0\n\
        ::method more\n  expose n\n  n = n + 1\n  return n < 5\n\
        ::method n\n  expose n\n  return n\n";
    // `more` is sent at n = 1 .. 5, and passes 2 and 4 end in an `ITERATE`.
    let program = format!(
        "o = .c~new\ndo while o~more\n  if o~n // 2 = 0 then iterate\n  say o~n\nend\nexit\n{COUNTER}"
    );
    let (tests, entered) = run(program.as_bytes(), "1\n3\n");
    assert_eq!(
        tests, 5,
        "a WHILE tested at the DO, two ENDs and two ITERATEs"
    );
    // INIT, and `more` five times; `n` six times from the body's clauses.
    assert_eq!(entered, 12);
    // An `UNTIL`'s first pass has no test.
    let program = format!("o = .c~new\ndo until \\o~more\nend\nsay o~n\nexit\n{COUNTER}");
    let (tests, entered) = run(program.as_bytes(), "5\n");
    assert_eq!(tests, 5);
    assert_eq!(entered, 7, "INIT, more five times and n");
    // `TRACE I` runs it from the test region too, its echo ops in it.
    let program =
        format!("trace i\no = .c~new\ndo while o~more\nend\ntrace o\nsay o~n\nexit\n{COUNTER}");
    let (tests, _) = run(program.as_bytes(), "5\n");
    assert_eq!(tests, 5);
}

#[test]
fn forward_checks_and_converts_options_before_evaluating_later_ones() {
    let outcome = run_program(
        TEST_PATH,
        br#"
o = .relay~new
say o~ordered
say o~badClass
say o~viaArrayRequest
call outside
exit
outside:
  signal on syntax name refused
  forward to (o~step('outside option', o)) message 'receive'
refused:
  say 'outside' condition('o')~code
  return
::class destination
::method receive
  return arg() arg(1) arg(2, 'o') arg(3)
::class relay subclass destination
::method step
  use arg label, value
  say label
  return value
::method ordered
  trace i
  forward array (self~step('first', 'x'), , self~step('third', 'z')),
    class (self~step('class', .destination)),
    message (self~step('message', .spelling~new)),
    to (self~step('to', self)) continue
  trace off
  return 'continued' result
::method badClass
  signal on syntax name refused
  forward class (self~step('invalid class', 5)) array (self~step('late option', 'x'))
refused:
  return condition('o')~code
::method viaArrayRequest
  forward arguments (.arguments~new) message 'receive'
  say 'left after forward'
::class spelling
::method makeString
  say 'MAKESTRING'
  return 'receive'
::class arguments
::method makeArray
  say 'MAKEARRAY'
  return .array~of('x', , 'z')
"#
        .to_vec(),
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(
        outcome.stdout,
        b"to\nmessage\nMAKESTRING\nclass\nfirst\nthird\ncontinued 3 x 1 z\n\
          invalid class\n88.914\nMAKEARRAY\n3 x 1 z\noutside 98.947\n",
        "{stderr}"
    );
    let keyword_lines: Vec<_> = stderr.lines().filter(|line| line.contains(">K>")).collect();
    assert_eq!(keyword_lines.len(), 4, "{stderr}");
    for (line, keyword) in keyword_lines
        .into_iter()
        .zip(["TO", "MESSAGE", "CLASS", "ARRAY"])
    {
        assert!(line.contains(&format!("\"{keyword}\" =>")), "{line}");
    }
}

/// Runs `program` on this thread and answers how many activations had their
/// cold part allocated.
fn cold_parts_of(program: String) -> usize {
    let before = cold_parts();
    let outcome = execute(
        TEST_PATH,
        program.into_bytes(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    cold_parts() - before
}

/// A routine or a method whose body runs off its end, untraced, allocates no
/// cold part: what it records for the `<I<` line of a traced call is not
/// recorded when no `<I<` can follow. That holds for a body of two clauses,
/// whose trace entry is spent by then, and for an empty one, whose entry is
/// still pending. So running ten more of each call allocates no more cold
/// parts.
#[test]
fn an_untraced_body_that_runs_off_its_end_allocates_no_cold_part() {
    let program = |calls: usize| {
        format!(
            "o = .c~new\n\
             do {calls}\n  call rtn 1\n  o~m(1)\n  call none\n  o~nothing\nend\n\
             exit\n\
             ::routine rtn\n  x = arg(1)\n  y = x\n\
             ::routine none\n\
             ::class c\n::method m\n  x = arg(1)\n  y = x\n\
             ::method nothing\n"
        )
    };
    let few = cold_parts_of(program(1));
    let more = cold_parts_of(program(11));
    assert_eq!(
        more,
        few,
        "ten more calls of routines and methods that run off their ends \
         allocated {} more cold parts",
        more - few
    );
}

/// A SYNTAX error that a CATCH clause's `==` raises while a FINALLY clause
/// is owed takes the place of the ERROR it was matching
/// (`r[instr.catch.code.object]`): the search at the raise has the clause
/// take the ERROR, and the one that claims a trap before the inner block's
/// FINALLY clause runs gets 42.3 from `==`, which the same block's
/// `CATCH SYNTAX` takes after the FINALLY clause has run. ooRexx prints the
/// same.
#[test]
fn a_syntax_error_from_eq_while_a_finally_is_owed_replaces_the_error() {
    let program = "\
.local~calls = 0
flaky = .flaky~new
do
  do
    call fail .object~new
  finally
    say 'finally'
  end
catch error flaky
  say 'caught error'
catch c = syntax
  say 'syntax' c~code 'after' .calls 'calls'
end
exit
::routine fail
  use arg rc
  raise error (rc)
::class flaky
::method '=='
  .local~calls = .calls + 1
  if .calls = 1 then return .true
  return 1/0
";
    let outcome = execute(
        TEST_PATH,
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "finally\nsyntax 42.3 after 2 calls\n"
    );
}

/// The expressions of an `ADDRESS env command WITH ...`'s own redirections
/// run from the clause's ops, and none runs a value region; an issue opened
/// in a callee its expression calls, or left behind by a raise out of one of
/// them, leaves the command that opened around it its own.
#[test]
fn address_with_expressions_run_their_ops() {
    let runs = |program: &str, expected_stdout: &str| {
        let before = value_region_runs();
        let outcome = execute(
            TEST_PATH,
            program.as_bytes().to_vec(),
            false,
            Invocation::none().with_deadline(RUN_DEADLINE),
        );
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected_stdout);
        value_region_runs() - before
    };
    assert_eq!(
        runs(
            "i = .array~of('in')\na = .array~new\ne = .array~new\n\
             address system 'cat; echo err >&2' with input using (i) output using (pick(a)) \
             error using (e)\nsay a[1] e[1]\nexit\npick: return arg(1)\n",
            "in err\n"
        ),
        0,
        "every stream from an expression"
    );
    assert_eq!(
        runs(
            "a = .array~new\naddress system 'echo outer' with output using (inner(a))\n\
             say a[1]\nexit\n\
             inner: b = .array~new\n  address system 'echo inner' with output using (b)\n  \
             say b[1]\n  return arg(1)\n",
            "inner\nouter\n"
        ),
        0,
        "a command issued inside the expression of another"
    );
    assert_eq!(
        runs(
            "do n = 1 to 2\n  a = .array~new\n  do\n    \
             address system 'echo' n with output using (pick(n, a))\n    say a[1]\n  \
             catch syntax\n    say 'caught' n\n  end\nend\nexit\n\
             pick: if arg(1) = 1 then return 1 / 0\n  return arg(2)\n",
            "caught 1\n2\n"
        ),
        0,
        "a command opened again after a raise left the first one behind"
    );
}

/// An issue that a raise out of an `ADDRESS ... WITH` left behind in a called
/// routine goes when the routine returns: each later call opens its command
/// with only its own issue held, rather than one more for every earlier call
/// that caught the raise.
#[test]
fn a_routine_that_returns_drops_the_issue_a_raise_left() {
    let program = "\
do i = 1 to 3
  call f
end
say 'done'
exit
f: procedure
  a = .array~of('x')
  do
    address system 'cat' with input using (a) output using (.nil~zzz)
  catch syntax
  end
  return
";
    crate::redirect::take_most_issues_held();
    let outcome = execute(
        TEST_PATH,
        program.as_bytes().to_vec(),
        false,
        Invocation::none().with_deadline(RUN_DEADLINE),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "done\n");
    assert_eq!(crate::redirect::take_most_issues_held(), 1);
}

#[test]
fn only_resolved_literal_builtins_take_a_folded_answer() {
    let check = |source: &[u8], expected: &[u8], calls| {
        let before = super::FOLDED_CALLS.get();
        let ran = execute(TEST_PATH, source.to_vec(), true, Invocation::none());
        assert_eq!(ran.exit_code, 0, "{ran:?}");
        assert_eq!(ran.stdout, expected);
        assert_eq!(super::FOLDED_CALLS.get() - before, calls);
    };
    check(
        b"numeric digits 1; say substr(1234'5678',6,2); say length('a' 'b'); say substr('a',1,3)",
        b"67\n3\na  \n",
        3,
    );
    check(
        b"t='Off'; trace value t; say substr(1234'5678',6,2); say substr(1234,1,1)",
        b"67\n1\n",
        2,
    );
    check(
        b"say substr('abcd',1,1); exit; substr: return 'local'",
        b"local\n",
        0,
    );
    check(
        b"i=2; say substr('abc',i,1); say substr('abc',1,1,'-')",
        b"b\na\n",
        0,
    );
}

#[test]
fn a_precomputed_call_observes_limits_and_serves_posted_halts() {
    let chunk = crate::ir::golden_tests::compile_for_test(b"say length('abc')").unwrap();
    let target = crate::builtin::resolve(b"LENGTH").unwrap();
    let mut interp = crate::Interp::new();
    interp.heap_limit = Some(1 << 20);
    assert!(interp.precomputed_builtin(&chunk, 0, target).is_none());
    interp.heap_limit = None;
    interp.timer.requests().set(crate::timer::HALT);
    assert!(interp.precomputed_builtin(&chunk, 0, target).is_some());
    assert!(!interp.timer.requests().pending(crate::timer::HALT));
}

#[test]
fn a_precomputed_call_still_echoes_the_argument_expression() {
    let before = super::FOLDED_CALLS.get();
    let ran = execute(
        TEST_PATH,
        b"trace i; say substr(1234'5678',6,2)".to_vec(),
        true,
        Invocation::none(),
    );
    assert_eq!(ran.stdout, b"67\n");
    let trace = String::from_utf8_lossy(&ran.stderr);
    for (event, count) in [(">L>", 4), (">O>", 1), (">A>", 3), (">F>", 1)] {
        assert_eq!(trace.matches(event).count(), count, "{trace}");
    }
    assert_eq!(super::FOLDED_CALLS.get() - before, 1);
}

#[test]
fn private_joins_keep_their_bytes_and_do_not_change_a_later_use() {
    use crate::ir::golden_tests::compile_for_test;
    let program = b"do i=1 to 2; say ('a' 'b'||'00'x)||i; end";
    let compiled = compile_for_test(program).unwrap();
    assert_eq!(
        compiled
            .ops
            .iter()
            .filter(|op| matches!(op, super::Op::Binary { .. }))
            .count(),
        1
    );
    let ran = execute(TEST_PATH, program.to_vec(), true, Invocation::none());
    assert_eq!(ran.stdout, b"a b\x001\na b\x002\n");
}

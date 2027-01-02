//! Programs whose loops run past [`super::THRESHOLD`], run with the `jit`
//! feature, against what the interpreter prints for them
//! (`src/ir/drive/jit_cases`). Each case also says which loops ran compiled,
//! by the line of their `DO`, so a case whose loop stopped compiling fails
//! rather than passing on the driver alone, and one whose outer loop the gate
//! refuses does not pass on its inner loop's compile.

use correxxt_cast::CastFrom;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{
    compiled_lines, compiled_runs, handed_back, host_boundaries, quiet_calls, quiet_compounds,
    reset_compiled_runs, retirements,
};

#[test]
fn loop_tables_stop_at_the_last_repeating_header() {
    use crate::ir::Chunk;
    use crate::ir::golden_tests::compile_for_test;

    let block = compile_for_test(b"do\n  x = 1\nend\nsay x\n").unwrap();
    assert!(block.jit.is_none());
    assert!(Chunk::from_code(block.immutable_code()).jit.is_none());

    // A gap between headers distinguishes the instruction index from the
    // number of loops. The innermost pass boundary is emitted first.
    let nested = compile_for_test(b"do 2\n  nop\n  do 3\n    nop\n  end\nend\nsay 1\n").unwrap();
    let other = Chunk::from_code(nested.immutable_code());
    let original = nested.jit.as_ref().unwrap();
    let fresh = other.jit.as_ref().unwrap();
    assert_eq!(original.state.len(), 3);
    assert_eq!(fresh.state.len(), 3);
    nested.retire_loop(2);
    assert_eq!(original.state[2].get(), super::REFUSED);
    assert_eq!(original.state[0].get(), 0);
    assert_eq!(fresh.state[2].get(), 0);
    assert!(other.without_jit().jit.is_none());
}

#[test]
fn compiled_loops_print_what_the_interpreter_prints() {
    datadriven::walk("src/ir/drive/jit_cases", |file| {
        file.run(|case| {
            assert_eq!(case.directive, "run", "the one directive");
            // Counted on the interpreter's own thread, which is where the
            // counter lives, and handed back.
            let runs = Arc::new(std::sync::Mutex::from(Vec::new()));
            let seen = Arc::clone(&runs);
            let quiet = Arc::new(AtomicUsize::new(0));
            let quiet_seen = Arc::clone(&quiet);
            let compounds = Arc::new(AtomicUsize::new(0));
            let compounds_seen = Arc::clone(&compounds);
            let text = case.input.as_bytes().to_vec();
            let outcome = crate::on_thread_of(crate::INTERPRETER_STACK_BYTES, move || {
                reset_compiled_runs();
                let ran = crate::execute_kept(
                    b"t.rex",
                    text,
                    crate::Entry::Run,
                    crate::Invocation::none(),
                    Some(crate::RunStack::Own(crate::INTERPRETER_STACK_BYTES)),
                );
                if compiled_runs() > 0 {
                    *seen.lock().expect("one writer") = compiled_lines();
                }
                quiet_seen.store(quiet_calls(), Ordering::Relaxed);
                compounds_seen.store(quiet_compounds(), Ordering::Relaxed);
                ran
            });
            // Which loops ran compiled, by the line of their `DO`: an outer
            // loop the gate refuses while its inner loop compiles alone
            // names the inner loop's line, not the outer's.
            let lines = runs.lock().expect("one writer").clone();
            let compiled = match lines.as_slice() {
                [] => "no".to_string(),
                [line] => format!("line {line}"),
                lines => format!(
                    "lines {}",
                    lines
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            // Whether a builtin call took the quiet path, printed only where
            // one did, so the cases with no builtin call read as before.
            let quiet = if quiet.load(Ordering::Relaxed) > 0 {
                "quiet builtin calls: yes\n"
            } else {
                ""
            };
            let compounds = if compounds.load(Ordering::Relaxed) > 0 {
                "quiet compound accesses: yes\n"
            } else {
                ""
            };
            format!(
                "{}{}compiled: {compiled}\n{quiet}{compounds}",
                String::from_utf8_lossy(&outcome.stdout),
                String::from_utf8_lossy(&outcome.stderr)
            )
        });
    });
}

/// Compiled register accesses must fit the actual frame, even when the
/// initial arena block is smaller than a single compiled chunk.
#[cfg(target_pointer_width = "64")]
#[test]
fn compiled_loops_run_with_minimum_frame_block() {
    let outcome = crate::on_thread_of(crate::INTERPRETER_STACK_BYTES, || {
        reset_compiled_runs();
        let outcome = crate::execute_kept(
            b"t.rex",
            b"t = 0\ndo i = 1 to 40000\n  t = t + i\nend\nsay t\n".to_vec(),
            crate::Entry::Run,
            crate::Invocation::none().with_frame_block(
                correxxt_core::FrameBlock::new(correxxt_core::FrameBlock::MIN).unwrap(),
            ),
            Some(crate::RunStack::Own(crate::INTERPRETER_STACK_BYTES)),
        );
        assert!(
            compiled_runs() > 0,
            "the witness never entered compiled code"
        );
        outcome
    });
    assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
    assert_eq!(outcome.stdout, b"800020000\n");
    assert!(outcome.stderr.is_empty());
}

/// Runs `source` as a program on this thread, as `run::tests::run_source`
/// does, and answers the interpreter after it.
fn ran(source: &[u8]) -> Box<crate::Interp> {
    use crate::plan::BodyKey;
    use std::rc::Rc;
    let mut interp = crate::Interp::new();
    let program = Rc::new(crate::loaded::LoadedProgram::from(
        correxxt_parse::parse_program(source.to_vec()).expect("test program parses"),
    ));
    let program_id = interp.programs.insert(Rc::clone(&program));
    let plan = interp.plan_for(
        BodyKey {
            program: program_id,
            directive: None,
        },
        &program.main,
        &program.symbols,
        &program.source,
    );
    let frame = interp.roots.push_slots(plan.len());
    let id = interp.next_activation_id();
    interp.push_activation(crate::Activation::new(
        id,
        Rc::clone(&program),
        program_id,
        plan,
        frame,
    ));
    interp.run_activation().expect("test program runs");
    interp
}

#[cfg(not(jit_eager))]
#[test]
fn a_short_counted_tail_waits_for_another_invocation() {
    for header in ["do n", "do i = 1 for n", "do i = n to 1 by -1"] {
        let entries = |last: u32| {
            reset_compiled_runs();
            ran(format!(
                "x = 0; n = {}\n\
                 do 2\n\
                   {header}\n\
                     x = x + 1; y = x + 2\n\
                   end\n\
                   n = {last}\n\
                 end\n\
                 if y \\= {} + {last} + 2 then bad = 1 / 0",
                super::THRESHOLD,
                super::THRESHOLD
            )
            .as_bytes());
            compiled_runs()
        };
        assert_eq!(entries(super::THRESHOLD + 1), 0, "{header}");
        assert_eq!(entries(super::THRESHOLD * 2), 1, "{header}");
    }
}

/// The same small loop sends a message on every pass. Only the Rexx
/// wrapper parks its caller, even when guarded methods are enabled.
#[cfg(not(jit_eager))]
#[test]
fn a_small_loop_waits_if_its_wrapper_keeps_parking_it() {
    let entries = |receiver: &str| {
        reset_compiled_runs();
        let limit = super::THRESHOLD * 2 + 2000;
        let source = format!(
            "o = {receiver}; s = 0\n\
             do i = 1 to {limit}\n\
               s += o~substr(i // 2 + 1, 1)\n\
             end\n\
             if s \\= {limit} then bad = 1 / 0\n\
             ::class wrapper\n\
             ::method substr\n\
               expose last\n\
               last = arg(1)\n\
               return '11'~substr(last, arg(2))"
        );
        let outcome = crate::execute(
            "jit-wrapper.rex",
            source.into_bytes(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(outcome.exit_code, 0, "{outcome:?}");
        compiled_runs()
    };
    assert_eq!(entries(".wrapper~new"), 0);
    assert!(entries("'11'") > 0);
}

/// A guarded call finishes in the helper. A loop that sends on every
/// iteration can still be profitable if it rarely needs to resume.
#[cfg(all(feature = "adaptive", not(jit_eager)))]
#[test]
fn a_hot_conditional_send_keeps_the_loop_in_generated_code() {
    reset_compiled_runs();
    let outcome = crate::execute(
        "mixed.rex",
        br#"
o = .adjust~new
x = 0
y = 0
do i = 1 to 20000
  a = i + 1; b = a + 2; c = b - 1; d = c + 2
  e = d - 1; f = e + 2; g = f - 1; h = g - 1
  x = x + (h // 5)
  y = y + o~step(i)
end
say x y
::class adjust
::method step
  use strict arg n
  if n > 10000 then return 2
  return 1
"#
        .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"40000 30000\n");
    assert!(compiled_runs() > 0);
    let resumes = super::COMPILED_RESUMES.with(std::cell::Cell::get);
    assert!(resumes < 500, "{resumes} resumptions");
}

#[test]
fn prepared_parse_stays_in_generated_code_with_numeric_fuzz() {
    reset_compiled_runs();
    let limit = super::THRESHOLD + 2000;
    ran(format!(
        "numeric fuzz 1\n\
         do {limit}\n\
           parse value 'alpha beta' with a b\n\
         end\n\
         if a \\== 'alpha' | b \\== 'beta' then bad = 1 / 0"
    )
    .as_bytes());
    assert!(compiled_runs() > 0);
    assert_eq!(super::HOST_PARSE_GUARDS.with(std::cell::Cell::get), 0);
}

/// The most temporaries live at once in a run of `body` in a compiled loop
/// of `n` passes, which also ran `counted` quietly.
fn temps_high_water(body: &str, n: usize, counted: fn() -> usize) -> usize {
    reset_compiled_runs();
    let interp = ran(format!("x = 0; t. = 0\ndo i = 1 to {n}\n  {body}\nend\nsay x").as_bytes());
    assert!(
        compiled_runs() > 0 && counted() > 0,
        "{n} passes compiled, quietly"
    );
    interp.roots.activity().temps_capacity()
}

/// A quiet builtin that roots temporaries (`MAX` does) leaves none behind it
/// in a clause compiled code opened: the most live at once is the same for a
/// long compiled loop as for a short one.
#[test]
fn quiet_builtin_calls_do_not_accumulate_temps() {
    let body = "x = x + max(i // 7, 3)";
    let long = temps_high_water(body, 40000, quiet_calls);
    assert!(
        long < 1000,
        "{long} temporaries live at once after 40000 passes"
    );
    assert_eq!(
        temps_high_water(body, 10000, quiet_calls),
        long,
        "the mark grows with the passes"
    );
}

/// A quiet compound write roots its value, and releases it with the write.
#[test]
fn quiet_compound_writes_do_not_accumulate_temps() {
    let body = "k = i // 7; t.k = i";
    let long = temps_high_water(body, 40000, quiet_compounds);
    assert!(
        long < 1000,
        "{long} temporaries live at once after 40000 passes"
    );
    assert_eq!(
        temps_high_water(body, 10000, quiet_compounds),
        long,
        "the mark grows with the passes"
    );
}

/// A block whose start the host runs, as it does where the countdown has
/// one clause left in it, hands back to compiled code at the start's own
/// clause end: the loop is entered compiled once, however many slices its
/// passes cross.
#[test]
fn a_block_started_on_the_host_carries_on_compiled() {
    reset_compiled_runs();
    ran(b"a = 0\ndo i = 1 to 40000\n  do\n    a = a + i\n  end\nend\nsay a");
    assert!(handed_back() > 0, "no block start ran on the host");
    assert_eq!(
        compiled_runs(),
        1,
        "the loop left compiled code at a block start"
    );
}

/// A loop whose body does work of its own around an inner loop compiles
/// whole once it is hot. Its inner loop, three times as hot, compiles first
/// and is entered on every outer pass until then; from the outer loop's
/// compile on, compiled code is not left, so the entries do not grow with the
/// passes after it.
#[test]
fn an_outer_loop_compiles_with_its_inner_loop() {
    let entries = |n: u32| {
        reset_compiled_runs();
        ran(format!(
            "a = 0; b = 0; c = 0; t = 0\n\
             do i = 1 to {n}\n\
             \x20 a = a + i; b = b + a // 7; c = c + b - a // 3\n\
             \x20 d = a * 2; e = d - c; f = e + 1; g = f // 5; h = g + a\n\
             \x20 do j = 1 to 3\n\
             \x20   t = t + j\n\
             \x20 end\n\
             \x20 a = a - h // 11\n\
             end\n\
             say a b c t"
        )
        .as_bytes());
        compiled_runs()
    };
    let short = entries(super::THRESHOLD + 2000);
    assert_eq!(
        entries(super::THRESHOLD + 20000),
        short,
        "compiled code was left on outer passes after the outer loop compiled"
    );
}

/// A loop whose `WHILE` calls a builtin runs its test region in its compiled
/// passes: once hot it is entered once, not once a pass.
#[test]
fn a_loop_with_a_test_region_is_entered_once() {
    reset_compiled_runs();
    ran(format!(
        "n = 0; m = 0\n\
         do i = 1 while length(i) < 6 & i <= {}\n\
         \x20 n = n + i; a = n // 7; b = a * 3; c = b - i; d = c + a\n\
         \x20 m = m + d; e = m // 11; g = e - b; h = g + c; k = h // 5\n\
         end\n\
         say n m k i",
        super::THRESHOLD + 5000
    )
    .as_bytes());
    assert_eq!(
        compiled_runs(),
        1,
        "the loop left compiled code at its test"
    );
}

/// An inner loop whose `WHILE` calls a builtin ends in its test region, which
/// settles in compiled code: from the outer loop's compile on, the entries do
/// not grow with the passes.
#[test]
fn an_inner_loop_ending_in_its_test_settles_in_compiled_code() {
    let entries = |n: u32| {
        reset_compiled_runs();
        ran(format!(
            "t = 0; s = 0\n\
             do i = 1 to {n}\n\
             \x20 a = i * 3; b = a // 7; c = b + i; d = c - a; e = d * 2; g = e // 9\n\
             \x20 do j = 1 while min(j, 99) <= 2\n\
             \x20   t = t + j\n\
             \x20 end\n\
             \x20 h = t // 13; m = h + g; n = m - b; p = n * 2; q = p // 3; r = q + s\n\
             end\n\
             say t r"
        )
        .as_bytes());
        compiled_runs()
    };
    let short = entries(super::THRESHOLD + 2000);
    assert_eq!(
        entries(super::THRESHOLD + 20000),
        short,
        "compiled code was left where an inner loop's test ended it"
    );
}

/// A loop with a `FOR` budget or a test from `Chunk::conditions` has its pass
/// boundary taken by generated code. The host sets up the record, takes the
/// last boundary when the condition ends the loop or the budget runs out,
/// and handles the clause countdown running out.
#[test]
fn budgets_and_value_only_conditions_are_checked_in_generated_code() {
    for header in [
        "do i = 1 while i <= LIMIT",
        "do i = 1 until i >= LIMIT",
        "do LIMIT while n >= 0 & p < LIMIT",
        "do while p < LIMIT | n < 0",
        "do i = 1 for LIMIT",
        "do i = 1 for LIMIT while i > 0",
        "do i = 1 for LIMIT until i < 0",
    ] {
        let boundaries = |limit: u32| {
            reset_compiled_runs();
            let header = header.replace("LIMIT", &limit.to_string());
            ran(format!(
                "n = 0; m = 0; p = 0\n\
                 {header}\n\
                 \x20 n = n + 1; p = p + 1; a = n // 7; b = a * 3; c = b - 1; d = c + a\n\
                 \x20 m = m + d // 5; e = m // 11; g = e - b; h = g + c; k = h // 5\n\
                 end\n\
                 say n m k p"
            )
            .as_bytes());
            host_boundaries()
        };
        let more = 18000;
        let short = boundaries(super::THRESHOLD + 2000);
        let long = boundaries(super::THRESHOLD + 2000 + more);
        assert!(
            long - short < usize::cast_from(more) / 100,
            "{header}: the host took {} of {more} more pass boundaries",
            long - short
        );
    }
}

#[test]
fn exhausted_for_still_checks_the_control_variable_after_native_passes() {
    let boundaries = |limit| {
        reset_compiled_runs();
        ran(format!(
            "signal on novalue\n\
             n = 0\n\
             do i = 1 for {limit}\n\
               n = n + 1\n\
               if n = {limit} then drop i\n\
             end\n\
             bad = 1 / 0\n\
             novalue: if n \\= {limit} | sigl \\= 6 then bad = 1 / 0\n"
        )
        .as_bytes());
        assert!(compiled_runs() > 0);
        host_boundaries()
    };
    let short = boundaries(super::THRESHOLD + 2000);
    let more = 18000;
    let long = boundaries(super::THRESHOLD + 2000 + more);
    assert!(
        long - short < usize::cast_from(more) / 100,
        "the host took {} of {more} more pass boundaries",
        long - short
    );
}

#[test]
fn a_constant_used_only_in_while_can_run_in_generated_code() {
    check_header_constant("while i <= LIMIT");
}

#[test]
fn a_constant_used_only_in_until_can_run_in_generated_code() {
    check_header_constant("until i >= LIMIT");
}

#[test]
fn a_routine_call_in_a_loop_test_resumes_the_compiled_caller() {
    reset_compiled_runs();
    let limit = super::THRESHOLD + 2000;
    ran(format!(
        "n = 0; hits = 0; m = 0\n\
         do i = 1 while n + f(i) < {limit} * 2\n\
           n = n + 1; a = n // 7; b = a * 3; c = b - i; d = c + a\n\
           m = m + d; e = m // 11; g = e - b; h = g + c; k = h // 5\n\
           a = k + d; b = a * 2; c = b - i; d = c + a; e = d // 5\n\
           g = e + h; h = g - c; k = h // 7; a = k + d; b = a * 3\n\
         end\n\
         if n \\= {limit} | hits \\= {limit} + 1 then bad = 1 / 0\n\
         exit\n\
         f: hits = hits + 1\n\
         return arg(1)"
    )
    .as_bytes());
    assert!(super::COMPILED_RESUMES.with(std::cell::Cell::get) > 1900);
}

#[test]
fn a_method_send_in_a_loop_body_resumes_with_live_operands() {
    let limit = super::THRESHOLD + 2000;
    let source = format!(
        "o = .probe~new; hits = 0; m = 0\n\
         do i = 1 to {limit}\n\
           x = i + o~next(i) + 3\n\
           if x \\= i * 2 + 3 then bad = 1 / 0\n\
           a = x // 7; b = a * 3; c = b - i; d = c + a\n\
           m = m + d; e = m // 11; g = e - b; h = g + c; k = h // 5\n\
         end\n\
         if o~hits \\= {limit} then bad = 1 / 0\n\
         ::class probe\n\
         ::method init\n\
           expose hits; hits = 0\n\
         ::method next\n\
           expose hits; hits = hits + 1; return arg(1)\n\
         ::method hits\n\
           expose hits; return hits"
    );
    let run = |reject| {
        reset_compiled_runs();
        super::REJECT_NEXT_FRAME.set(reject);
        let outcome = crate::execute(
            "jit-resumed-method.rex",
            source.as_bytes().to_vec(),
            false,
            crate::Invocation::none(),
        );
        assert_eq!(outcome.exit_code, 0, "{outcome:?}");
        assert!(!super::REJECT_NEXT_FRAME.get());
        super::COMPILED_RESUMES.get()
    };
    let normal = run(false);
    assert!(normal > 1900);
    // Decline one native continuation after NEXT has changed HITS. The
    // driver must finish the expression with i and the delivered result,
    // without repeating the send.
    assert_eq!(run(true), normal - 1);
}

#[test]
fn a_native_wait_resumes_the_compiled_caller_when_woken() {
    reset_compiled_runs();
    let wait_at = super::THRESHOLD + 1000;
    let limit = wait_at + 1000;
    let source = format!(
        "sem = .EventSemaphore~new; m = 0; x = ''\n\
         do i = 1 to {limit}\n\
           a = i // 7; b = a * 3; c = b - i; d = c + a\n\
           m = m + d; e = m // 11; g = e - b; h = g + c; k = h // 5\n\
           if i = {wait_at} then x = i + sem~wait(0.001) + 3\n\
         end\n\
         if x \\= {wait_at} + 3 | i \\= {limit} + 1 then bad = 1 / 0"
    );
    let outcome = crate::execute(
        "jit-resumed-native-wait.rex",
        source.into_bytes(),
        false,
        crate::Invocation::none().with_deadline(std::time::Duration::from_secs(10)),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(super::COMPILED_RESUMES.with(std::cell::Cell::get), 1);
}

#[test]
fn exclusive_or_in_while_runs_in_generated_code() {
    check_header_constant("while (i <= LIMIT) && (i < 0)");
}

#[test]
fn negation_in_until_runs_in_generated_code() {
    check_header_constant("until \\(i < LIMIT)");
}

fn check_header_constant(condition: &str) {
    let boundaries = |limit: u32| {
        reset_compiled_runs();
        let condition = condition.replace("LIMIT", &limit.to_string());
        ran(format!("n = 0\ndo i = 1 {condition}\n  n = n + 1\nend\nsay n i\n").as_bytes());
        assert!(compiled_runs() > 0);
        host_boundaries()
    };
    let short = boundaries(super::THRESHOLD + 2000);
    let more = 18000;
    let long = boundaries(super::THRESHOLD + 2000 + more);
    assert!(
        long - short < usize::cast_from(more) / 100,
        "{condition}: the host took {} of {more} more pass boundaries",
        long - short
    );
}

/// The budget a compiled loop is retired against is per pass of any loop it
/// holds, as the host's ops are counted: an inner loop whose body runs an op
/// on the host on every one of its passes does not retire the outer loop.
#[test]
fn hosted_ops_in_an_inner_body_do_not_retire_the_outer_loop() {
    reset_compiled_runs();
    ran(format!(
        "a = 0; b = 0; c = 0; t = ''\n\
         do i = 1 to {}\n\
         \x20 a = a + i; b = b + a // 7; c = c + b - a // 3\n\
         \x20 d = a * 2; e = d - c; f = e + 1; g = f // 5; h = g + a\n\
         \x20 do j = 1 to 20\n\
         \x20   t = j || ''\n\
         \x20 end\n\
         \x20 a = a - h // 11\n\
         end\n\
         say a b c t",
        super::THRESHOLD + 5000
    )
    .as_bytes());
    assert!(compiled_runs() > 0, "nothing compiled");
    assert_eq!(retirements(), 0, "the outer loop was retired");
}

/// Compiled passes count the clauses the driver counts: an `UNTIL` is a clause
/// of its own in front of the header's, so a loop run compiled runs the
/// countdown out as often as the same loop run under `INTERPRET`, whose
/// chunks never compile.
#[test]
fn compiled_passes_count_the_clauses_the_driver_counts() {
    for header in ["do i = 1 until i >= 40000", "do i = 1 while i <= 40000"] {
        let body = format!(
            "n = 0; m = 0; {header}; n = n + 1; a = n // 7; b = a * 3; c = b - 1; \
             d = c + a; m = m + d // 5; e = m // 11; g = e - b; end"
        );
        let visits = |source: String| {
            reset_compiled_runs();
            let before = crate::clause::countdown_visits();
            ran(source.as_bytes());
            (crate::clause::countdown_visits() - before, compiled_runs())
        };
        let (compiled, runs) = visits(format!("{body}\nsay n m"));
        assert!(runs > 0, "{header}: the loop did not compile");
        let (driven, runs) = visits(format!("interpret '{body}'\nsay n m"));
        assert_eq!(runs, 0, "{header}: the interpreted loop compiled");
        assert!(
            compiled.abs_diff(driven) <= 1,
            "{header}: the countdown ran out {compiled} times compiled and {driven} times driven"
        );
    }
}

/// Consecutive literal writes can bypass the first store. An intervening
/// read prevents the same rewrite. Both programs owe the same charges as
/// their driven versions, including polls between the two writes.
#[test]
fn a_compiled_overwrite_still_charges_both_assignments() {
    for (body, skips, expected) in [
        ("x = 1; x = 2; n += x", true, "80000"),
        ("x = 1; n += x; x = 2", false, "40000"),
    ] {
        let source = format!("n = 0; do i = 1 to 40000; {body}; end; say n x");
        let visits = |source: &str| {
            reset_compiled_runs();
            crate::jit::SKIPPED_STORES.set(0);
            let before = crate::clause::countdown_visits();
            let interp = ran(source.as_bytes());
            assert_eq!(interp.out, format!("{expected} 2\n").as_bytes());
            crate::clause::countdown_visits() - before
        };
        let compiled = visits(&source);
        assert!(compiled_runs() > 0);
        assert_eq!(crate::jit::SKIPPED_STORES.get() > 0, skips);
        let driven = visits(&format!("interpret '{source}'"));
        assert_eq!(compiled_runs(), 0);
        assert!(compiled.abs_diff(driven) <= 1, "{compiled} vs {driven}");
    }
}

/// A block with CATCH and FINALLY clauses in a compiled body opens and closes
/// its guard in compiled code: a pass that raises nothing does not leave it,
/// and one whose condition a CATCH clause takes leaves for the driver, which
/// runs the clause, and the next pass runs compiled again.
#[test]
fn a_guarded_block_stays_compiled_until_a_condition_is_caught() {
    let entries = |every: u32| {
        reset_compiled_runs();
        ran(format!(
            "t = 0; n = 0\n\
             do i = 1 to {}\n\
             \x20 x = i * 3 + 1; y = x - i; z = y * 2; w = z - x + i\n\
             \x20 x = x + 1; y = y + 2; z = z + 3; w = w + 4\n\
             \x20 v = i\n\
             \x20 if i // {every} = 0 then v = 'x'\n\
             \x20 do\n\
             \x20   t = t + v\n\
             \x20 catch syntax\n\
             \x20   n = n + 1\n\
             \x20 finally\n\
             \x20   t = t + 1\n\
             \x20 end\n\
             end\n\
             say t n",
            super::THRESHOLD + 4000
        )
        .as_bytes());
        (compiled_runs(), retirements())
    };
    assert_eq!(entries(100_000), (1, 0), "a pass with no condition left");
    // Caught at 8000, 9000, 10000 and 11000, past the compile.
    assert_eq!(entries(1000), (5, 0), "a caught condition's pass");
}

/// A loop with CATCH and FINALLY clauses of its own compiles: its guard was
/// opened before its first pass, and its clauses run in the driver once the
/// loop has ended.
#[test]
fn a_loop_with_its_own_handlers_compiles() {
    reset_compiled_runs();
    ran(format!(
        "t = 0\n\
         do i = 1 to {}\n\
         \x20 t = t + i; u = t // 7; v = u * 3 - i\n\
         catch syntax\n\
         \x20 say 'caught'\n\
         finally\n\
         \x20 t = t + 1\n\
         end\n\
         say t",
        super::THRESHOLD + 2000
    )
    .as_bytes());
    assert_eq!(compiled_runs(), 1, "the loop did not compile, or left");
}

/// Cranelift has no 32-bit x86 backend, so on such a host `jit::compile`
/// finds no native target and answers nothing: a loop well past the
/// threshold runs on the driver alone. The other tests here expect loops to
/// compile; the i686 job of `test.yml` runs this one.
#[cfg(target_pointer_width = "32")]
#[test]
fn a_32_bit_host_compiles_nothing() {
    reset_compiled_runs();
    ran(format!(
        "t = 0\n\
         do i = 1 to {}\n\
         \x20 t = t + i\n\
         end\n\
         say t",
        super::THRESHOLD + 2000
    )
    .as_bytes());
    assert_eq!(compiled_runs(), 0, "a loop compiled on a 32-bit host");
}

/// Under `--cfg jit_eager` a loop compiles at its first pass boundary, so a
/// loop of three passes runs compiled. The `jit-eager` job runs this to show
/// that the cfg reached the crate: its other tests pass without the JIT too.
#[test]
#[ignore = "run by the jit-eager job, in a build with --cfg jit_eager"]
fn a_short_loop_compiles_under_jit_eager() {
    reset_compiled_runs();
    ran(b"t = 0\ndo i = 1 to 3\n  t = t + i\nend\nsay t");
    assert_eq!(compiled_runs(), 1, "the loop did not compile");
}

/// Counting just ENDs would reach the gate with only 832 passes left,
/// too late to compile. A named escape must warm the loop it reaches.
#[cfg(not(jit_eager))]
#[test]
fn iterate_warms_the_loop_that_consumes_it() {
    for (limit, condition, early, expected) in [
        (16000, "i <= 8000", "iterate", vec![2]),
        (16000, "i <= 8000", "do 1; iterate i; end", vec![2]),
        (12000, "i <= 8000", "iterate", vec![]),
        (24000, "i // 2 = 0", "iterate", vec![]),
        (24000, "i // 10 \\= 0", "iterate", vec![]),
        (24000, "i // 100 = 0", "iterate", vec![2]),
    ] {
        reset_compiled_runs();
        let source = format!(
            "x = 0\n\
             do i = 1 to {limit}\n\
               x = x + 1; a = x + 1; b = a + 1; c = b + 1; d = c + 1\n\
               e = d + 1; f = e + 1; g = f + 1; h = g + 1\n\
               if {condition} then do; {early}; end\n\
             end\n\
             if h \\= {limit} + 8 then bad = 1 / 0"
        );
        #[cfg(feature = "jit-regions")]
        let exits = super::REGION_EXITS.get();
        ran(source.as_bytes());
        assert_eq!(compiled_lines(), expected, "{limit} {condition} {early}");
        #[cfg(feature = "jit-regions")]
        assert_eq!(super::REGION_EXITS.get(), exits, "{condition} {early}");
    }
}

#[cfg(all(feature = "jit-regions", not(jit_eager)))]
#[test]
fn a_prefix_exits_before_the_driven_tail_without_an_extra_advance() {
    let hosted = "parse var s a b\n".repeat(12) + "y = y + 1";
    for tail in ["iterate", hosted.as_str()] {
        let updates = "x = x + 1\n".repeat(12);
        let source = format!(
            "x = 0; y = 0; s = 'ab cd'\n\
             do i = 1 to 24000\n\
               {updates}\
               {tail}\n\
             end\n\
             if x \\= 288000 | i \\= 24001 | y \\= {} then bad = 1 / 0\n\
             exit\n",
            if tail == "iterate" { 0 } else { 24000 }
        );
        let before = super::REGION_EXITS.get();
        ran(source.as_bytes());
        assert!(super::REGION_EXITS.get() > before, "{tail}");
    }
}

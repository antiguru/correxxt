use std::cell::Cell;

use super::tests::BRANCHES;

/// A definition made from text gets a new program. Reusing the slot of a
/// collected definition must leave the new operator with its own constants.
#[test]
fn replacing_a_hot_operator_recycles_its_program_slot() {
    let source = br#"
o = .Runner~new
.local['LIVE'] = o
do phase = 1 to 4
  .runner~define("+", "use strict arg n; if n > 256 then return" phase "+ 1; return" phase)
  call gc "force"
  total = 0
  do i = 1 to 512
    total += (o + i)
  end
  say total
end
::class Runner
"#;
    let (outcome, observed) = crate::run_program_inspected(source.to_vec(), |interp| {
        let freed = &interp.programs.freed;
        let reused = interp.plans.values().any(|plan| {
            plan.adaptive.active.get().is_some_and(|hot| {
                freed.iter().any(|old| {
                    old.slot_index() == hot.key.program.slot_index() && *old != hot.key.program
                })
            })
        });
        let leaked = freed.iter().any(|id| {
            interp.plans.holds_program(*id)
                || interp.chunks.keys().any(|(key, _)| key.program == *id)
        });
        (BRANCHES.with(Cell::get)[1], reused, leaked)
    });
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"768\n1280\n1792\n2304\n");
    let ((yes, no), reused, leaked) = observed.expect("inspected on the interpreter thread");
    assert!(reused, "no specialized method used a recycled slot");
    assert!(!leaked, "a freed method retained a plan or chunk");
    // Three definitions can contribute at most 768 true arms.
    assert!(yes > 800 && no > 400, "{yes} true, {no} false");
}

/// The override has an observable effect on every call. The caller must
/// resume composing the original method after the override goes away.
#[test]
fn a_hot_nested_send_recovers_after_an_effectful_override() {
    BRANCHES.with(|counts| counts.set([(0, 0); 2]));
    let outcome = crate::execute(
        "/override.rex",
        br#"
o = .counter~new
o~ticks = 0
call sample o, 1024
o~replace
call sample o, 128
o~restore
call sample o, 1024
exit
sample:
  use strict arg o, limit
  call gc "force"
  total = 0
  do i = 1 to limit
    total += o~wrap(i)
  end
  say total o~ticks
  return
::class Counter
::attribute ticks
::method replace
  self~setMethod("ANSWER", "self~ticks += 1; return self~ticks")
::method restore
  self~unsetMethod("ANSWER")
::method wrap
  use strict arg n
  return self~answer(n)
::method answer
  use strict arg n
  if n > 512 then return 2
  return 1
"#
        .to_vec(),
        false,
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{outcome:?}");
    assert_eq!(outcome.stdout, b"1536 0\n8256 128\n1536 128\n");
    // The straight-line wrapper's nested branch counters exclude direct
    // calls to ANSWER. Neither warm interval alone can reach this count.
    let (yes, no) = BRANCHES.with(Cell::get)[0];
    assert!(yes > 600 && no > 600, "{yes} true, {no} false");
}

fn run(interp: &mut crate::Interp, source: &[u8]) {
    let program = correxxt_parse::parse_program(source.to_vec()).expect("test program parses");
    interp.run(program).expect("test program runs");
}

/// SetTrace retires the settled chunk even if the plan remains reachable
/// through an object in .LOCAL. Subsequent sends must use the new chunk.
#[test]
fn a_retired_recipe_cannot_bypass_switchable_tracing() {
    let mut interp = crate::Interp::new();
    interp.bootstrap_library().expect("library");
    run(
        &mut interp,
        br#"
.local['PROBE'] = .Reader~new
::class Reader
::method choose
  use strict arg n
  if n > 256 then return 2
  return 1
"#,
    );
    let exercise = br#"
o = .local['PROBE']
total = 0
do i = 1 to 512
  total += o~choose(i)
end
say total
"#;
    BRANCHES.with(|counts| counts.set([(0, 0); 2]));
    run(&mut interp, exercise);
    let before = BRANCHES.with(Cell::get)[1];
    assert!(before.0 > 200 && before.1 > 100, "{before:?}");
    let key = interp
        .plans
        .values()
        .find_map(|plan| plan.adaptive.active.get().map(|hot| hot.key))
        .expect("warm method");
    interp.make_trace_switchable();
    run(&mut interp, exercise);
    assert_eq!(interp.out, b"768\n768\n");
    assert_eq!(BRANCHES.with(Cell::get)[1], before);
    let chunk = &interp.chunks[&(key, crate::trace::ChunkTrace::OFF)];
    assert!(!chunk.settled());
}

/// A non-strict USE ARG accepts omissions and extras that a recipe cannot.
/// Learn the required arity, then admit from a mixed window whose last caller
/// is incompatible. The ordinary live guard still refuses that invocation.
#[test]
fn sampling_keeps_compatible_calls_and_stops_on_admission() {
    use super::{SAMPLE, Shape, THRESHOLD, Warmup};

    let mut interp = crate::Interp::new();
    interp.bootstrap_library().expect("library");
    run(
        &mut interp,
        br#"
.local['PROBE'] = .Reader~new
::class Reader
::method choose
  use arg a, b
  if b > 0 then return b
  return 0
"#,
    );
    let call = |interp: &mut crate::Interp, times: u8, args: &str| {
        let source = format!("o = .local['PROBE']; do {times}; n = o~choose({args}); end; say n");
        run(interp, source.as_bytes());
    };
    let cold = THRESHOLD - SAMPLE;
    call(&mut interp, cold, ",1");
    let plan = interp
        .plans
        .values()
        .find(|p| p.adaptive.warmup.get().entries == cold)
        .cloned()
        .expect("counted method");
    let site = &plan.adaptive;
    assert_eq!(site.warmup.get().shape, Shape::Unknown);
    call(&mut interp, SAMPLE, ",1");
    assert!(site.active.get().is_none());
    assert_eq!(site.warmup.get(), Warmup::default());

    call(&mut interp, THRESHOLD, "1,1,2");
    assert!(site.active.get().is_none());
    assert_eq!(site.warmup.get().shape, Shape::Required(2));
    call(&mut interp, THRESHOLD, "1,1,2");
    assert!(site.active.get().is_none());
    assert_eq!(site.warmup.get().entries, 0);
    assert_eq!(site.warmup.get().shape, Shape::Required(2));

    call(&mut interp, cold, ",1");
    call(&mut interp, 1, "1,1");
    assert!(site.warmup.get().seen_compatible);
    BRANCHES.with(|counts| counts.set([(0, 0); 2]));
    call(&mut interp, SAMPLE - 1, "1,1,2");
    assert!(site.active.get().is_some());
    assert_eq!(BRANCHES.with(Cell::get)[1].0, 0);
    let stopped = site.warmup.get();
    assert_eq!(stopped.entries, u8::MAX);
    assert_eq!(stopped.shape, Shape::Unknown);
    call(&mut interp, 10, "1,1");
    let before = BRANCHES.with(Cell::get)[1].0;
    assert!(before > 0);
    call(&mut interp, 1, ",2");
    assert_eq!(BRANCHES.with(Cell::get)[1].0, before);
    assert_eq!(site.warmup.get(), stopped);
    assert_eq!(interp.out, b"1\n1\n1\n1\n1\n1\n1\n1\n2\n");
}

/// A method called from steadily alternating full and omitted call sites
/// keeps its gain, including when the final sampled call omits an argument.
#[test]
fn recurring_full_calls_among_omissions_admit_the_method() {
    for period in [2, 3] {
        for phase in 0..period {
            let mut interp = crate::Interp::new();
            interp.bootstrap_library().expect("library");
            BRANCHES.with(|counts| counts.set([(0, 0); 2]));
            let source = format!(
                r#"
o = .Reader~new
do i = 1 to 512
  if i // {period} == {phase} then do
    if o~choose(1) \== 0 then signal bad
  end
  else if o~choose(1,1) \== 1 then signal bad
end
say 'ok'
exit
bad:
  say 'wrong'
::class Reader
::method choose
  use arg a, b
  if b == 1 then return b
  return 0
"#
            );
            run(&mut interp, source.as_bytes());
            assert_eq!(interp.out, b"ok\n", "period {period}, phase {phase}");
            let (yes, no) = BRANCHES.with(Cell::get)[1];
            assert!(yes > 100, "period {period}, phase {phase}: {yes} true");
            assert_eq!(no, 0, "an omitted call entered the recipe");
        }
    }
}

/// Losing the last untraced chunk is not a structural refusal: it is allowed
/// to be rebuilt by the driver and admitted at the next compatible window.
#[test]
fn a_missing_chunk_restarts_warmup_and_can_later_admit() {
    use super::{THRESHOLD, Warmup};

    let mut interp = crate::Interp::new();
    interp.bootstrap_library().expect("library");
    run(
        &mut interp,
        br#"
.local['PROBE'] = .Reader~new
::class Reader
::method choose
  use arg a, b
  if b > 0 then return b
  return 0
"#,
    );
    let call = |interp: &mut crate::Interp, times: u8| {
        let source = format!("o = .local['PROBE']; do {times}; n = o~choose(1,1); end; say n");
        run(interp, source.as_bytes());
    };
    call(&mut interp, THRESHOLD - 1);
    let plan = interp
        .plans
        .values()
        .find(|p| p.adaptive.warmup.get().entries == THRESHOLD - 1)
        .cloned()
        .expect("counted method");
    plan.forget_last_chunk();
    call(&mut interp, 1);
    assert!(plan.adaptive.active.get().is_none());
    assert_eq!(plan.adaptive.warmup.get(), Warmup::default());
    BRANCHES.with(|counts| counts.set([(0, 0); 2]));
    call(&mut interp, THRESHOLD + 5);
    assert!(plan.adaptive.active.get().is_some());
    assert!(BRANCHES.with(Cell::get)[1].0 > 0);
    assert_eq!(interp.out, b"1\n1\n1\n");
}

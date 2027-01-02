//! The driver's side of [`crate::jit`]: which flat loops get compiled, the
//! [`Pass`] a loop's body compiles to, and the [`Host`] that code calls back
//! into.
//!
//! **Compiled code runs the driver's own steps, in the driver's order.** The
//! pass boundary is [`Interp::flat_loop_step_top`] counted exactly as
//! `Op::LoopNext` counts it. A clause opens either here, through the same
//! `enter_stepped_clause` `Interp::open_clause` calls, or in compiled code, which
//! does it only while [`Driven::steady`] holds: then every write
//! `enter_stepped_clause` would make is one to the countdown and the clause
//! state, which compiled code makes in [`Native`] and [`Host::enter`] copies
//! across before any Rust code can read them, and every other write it would
//! make is to a value it already has. A clause closes through
//! `finish_plain_clause` or `leave_stepped_clause` as `Interp::clause_region` closes
//! one, except that one compiled code opened and that called nothing closes
//! with no call at all: nothing ran that could have queued anything at its
//! boundary or pushed a temporary. A simple variable's read and write go to
//! its slot directly through the window `RootSet::top_window` gives, which is
//! what `Op::Load`'s and `Op::Store`'s own fast paths reach, and every other
//! op but a constant and the small-integer fast path of `+`, `-` and `*` is
//! run by `Interp::region_ops` itself, one op at a time. Every state compiled code
//! does not handle hands the driver the op it would have run next.

use correxxt_cast::CastFrom;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use correxxt_parse::{Operator, PrefixOp};

use super::*;
use crate::jit::layout::{self, Native};
use crate::jit::{
    self, Arith, BRANCH, CONTINUE, Compare, CondStep, FAST, Host, JUMP, Logic, Pass, STOP, Step,
};
use crate::run::FlatStep;
use crate::run::{QuickKind, QuickTest};

/// Passes a loop runs driven before considering compilation. Compiling a
/// body and the saving on each pass both grow with its length, so estimate
/// the cost in passes.
///
/// Under `--cfg jit_eager`, a test build's setting, it is one: every loop is
/// compiled at its first pass boundary, so that programs whose loops never
/// reach the real threshold, such as the specification's examples and the
/// corpus, run their loops compiled and check that compiled code prints what
/// the interpreter prints.
const THRESHOLD: u32 = if cfg!(jit_eager) { 1 } else { 7168 };
/// Allow even a loop that earns the compile back in a quarter of its
/// warmup, or whose bound is unknown. Defer only clearly short tails.
const MIN_REMAINING: u32 = THRESHOLD / 4;
/// A body is compiled only when it has at least this many steps compiled code
/// does itself for each op the host runs.
const HOSTED_SHARE: usize = 8;
/// Additional native work required when a loop test can leave generated
/// code every pass and resume through a new entry.
const TEST_RESUME_STEPS: usize = 48;
/// Passes a compiled loop runs before its hosted ops are weighed.
const RETIRE_AFTER: u64 = 16;
/// A loop whose body has an op the compiled code does not take.
const REFUSED: u32 = u32::MAX;
/// Keep the existing four bytes per instruction. While warming, the
/// high half counts passes and the low half records the last 16 edges
/// (ITERATE is one). Compiled entries have the top bit set.
const COMPILED: u32 = 1 << 31;
const HISTORY: u32 = 0xffff;
const WARM: u32 = THRESHOLD << 16;

/// Per `DO`/`LOOP` instruction of one chunk: its pass count while it is
/// driven, then where its compiled code is.
pub(crate) struct Loops {
    #[cfg(feature = "jit-regions")]
    regions: RefCell<rustc_hash::FxHashMap<usize, Option<(u32, Compiling)>>>,
    /// Below [`COMPILED`], the warmup sample; [`COMPILED`] plus `k`, the `k`th
    /// entry of `compiled`; [`REFUSED`], never compiled.
    state: Box<[Cell<u32>]>,
    /// Each compiled loop with its budget: how many ops per pass the host
    /// may run before the loop is retired.
    compiled: RefCell<Vec<Compiling>>,
}

/// A compiled loop: its code, its budget, its loop records' loops, and the
/// test each record's quick pass must carry for generated code to take it
/// ([`QuickTest`]), or `None` where generated code never takes it.
type Compiling = (Rc<jit::Compiled>, u64, Rc<[u32]>, Rc<[Option<QuickTest>]>);

#[cfg(test)]
thread_local! {
    static REGION_EXITS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(feature = "jit-regions")]
impl Interp {
    /// Enter only at a real body entry, after the driver resolved the
    /// controlling loop, advanced it, and discharged any ITERATE pause.
    /// A compiled whole loop always has priority.
    #[expect(
        clippy::too_many_arguments,
        reason = "the loop, its frame and the driver range"
    )]
    pub(super) fn jit_region(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        target: u32,
        iterated: bool,
        range: (usize, usize, usize),
    ) -> Option<JitAction> {
        let jit = chunk.jit.as_ref()?;
        let flat = self.activity.flat_top.as_deref()?;
        let index = flat.do_index;
        let state = jit.state.get(index)?.get();
        // Give whole passes priority. A loop still taking only ITERATE
        // after a second warmup may never reach the normal gate.
        let escapes =
            iterated && (2 * WARM..COMPILED).contains(&state) && state & HISTORY == HISTORY;
        if !(state == REFUSED || escapes)
            || flat.op_body != target
            || flat.escape_pause.is_some()
            || flat.end_index >= range.2
            || flat.body_start < range.1
            || jit
                .regions
                .borrow()
                .get(&index)
                .is_some_and(Option::is_none)
            || chunk.loop_test_at(index).is_some()
            || !self.steady(chunk, source)
        {
            return None;
        }
        let owner = u32::try_from(index).ok()?;
        if pass_start(chunk, owner)? != target {
            return None;
        }
        let (end, compiled) = {
            let mut regions = jit.regions.borrow_mut();
            regions
                .entry(index)
                .or_insert_with(|| {
                    prefix(
                        code,
                        chunk,
                        owner,
                        target,
                        chunk.op_at(flat.end_index)?,
                        self.routine_generation,
                    )
                })
                .clone()?
        };
        Some(self.run_jit(
            code,
            chunk,
            registers,
            source,
            (end, owner, target),
            range,
            compiled,
            None,
        ))
    }
}

/// The longest straight-line prefix up to 32 complete clauses. Stop before
/// branches, calls, handlers and unsupported operations. Never start or end
/// with a clause or an argument list open. Cache a refusal too.
#[cfg(feature = "jit-regions")]
fn prefix(
    code: &Code<'_>,
    chunk: &Chunk,
    owner: u32,
    start: u32,
    limit: u32,
    generation: u32,
) -> Option<(u32, Compiling)> {
    let mut end = start;
    let mut work = 0;
    for _ in 0..32 {
        let Some(&Op::Clause { end: next, .. }) = chunk.ops_in(end, limit)?.first() else {
            break;
        };
        if next <= end || next > limit {
            return None;
        }
        let body = chunk.ops_in(end + 1, next)?;
        if !body.iter().all(|op| {
            matches!(
                op,
                Op::Const { .. }
                    | Op::LoadConstant { .. }
                    | Op::Load { .. }
                    | Op::Store { .. }
                    | Op::Arith { .. }
            )
        }) {
            break;
        }
        work += body.len();
        end = next;
    }
    if work < 32 || end >= limit {
        return None;
    }
    let (mut pass, budget) = pass_of(code, chunk, end, owner, generation)?;
    if !pass.steps.iter().all(|step| {
        matches!(
            step,
            Step::Open { tabled: true, .. }
                | Step::Close { .. }
                | Step::Const { .. }
                | Step::Load { .. }
                | Step::Store { .. }
                | Step::Arith { .. }
        )
    }) {
        return None;
    }
    pass.region = true;
    pass.tests.clear();
    let compiled = Rc::new(jit::compile(&pass)?);
    Some((end, (compiled, budget, Rc::from([owner]), Rc::from([None]))))
}

impl Loops {
    pub(crate) fn starts_sample(&self, index: usize) -> bool {
        self.state.get(index).is_some_and(|count| count.get() == 0)
    }

    /// Both edges warm the loop. Only END can enter a whole pass, and a
    /// taken ITERATE hands back to the driver. Require a recent majority
    /// of ENDs so a change of phase can still earn compilation.
    #[inline(always)]
    pub(crate) fn hot(&self, do_index: usize, iterated: bool) -> bool {
        let Some(state) = self.state.get(do_index) else {
            return false;
        };
        let old = state.get();
        if old >= COMPILED {
            return !iterated && old != REFUSED;
        }
        let count = ((old >> 16) + 1).min(0x7fff);
        let history = ((old << 1) & HISTORY) | u32::from(iterated);
        state.set((count << 16) | history);
        !iterated && count >= THRESHOLD && (cfg!(jit_eager) || history.count_ones() < 8)
    }

    pub(crate) fn new(instructions: usize) -> Loops {
        Loops {
            #[cfg(feature = "jit-regions")]
            regions: RefCell::default(),
            state: (0..instructions).map(|_| Cell::new(0)).collect(),
            compiled: RefCell::new(Vec::new()),
        }
    }
}

/// What the `Op::LoopNext` arm does after compiled passes: carry on at an op,
/// or end the range with what `ops_loop` returns. A `Flow` an op answered is
/// settled before the arm sees it, as the driver's own `settle` after a step
/// would: an edge into the driver's step from the arm makes the driver's loop
/// compile worse for every program, compiled or not (#849).
pub(super) enum JitAction {
    At(u32),
    Return(Result<Exit, Failure>),
}

/// How a run of compiled passes ended.
enum JitExit {
    /// Drive on from this op.
    At(u32),
    /// The slice ended before the clause, or the pass boundary, at this op.
    Slice(u32),
    /// The loop is over and this is its answer.
    Done(Flow),
    /// A clause answered this `Flow`, settled from this op.
    Flow(Flow, u32),
    Fail(Failure),
    /// A `SELECT`'s close let this `Flow` escape the range being driven.
    Escaped(Flow),
    /// A call op parked the open clause for its callee: what
    /// `Interp::clause_region` hands `Interp::park_call`.
    Parked {
        park: Park,
        entry: SteppedClause,
        clause_pc: u32,
        end: u32,
        index: usize,
    },
}

/// The clause a compiled pass has open.
struct Open {
    pc: u32,
    index: usize,
    end: u32,
    entry: SteppedClause,
}

/// The compiled loop and its retirement accounting across a parked call.
pub(super) struct JitResume {
    loop_pc: u32,
    do_index: u32,
    passes: u64,
    hosted: u64,
}

impl JitResume {
    /// Validate the proposed native continuation against the caller's IR.
    /// The parked level still owns the entire rooted register frame. The
    /// driver has delivered the result and still owns the charged clause.
    /// Rejecting native re-entry leaves both intact for the driver.
    fn accepts(&self, chunk: &Chunk, first: u32, call: &ParkedCall, registers: u16) -> bool {
        if registers < chunk.registers
            || call.header.is_some()
            || !(first..self.loop_pc).contains(&call.clause_pc)
            || call.end > self.loop_pc
            || call.at > call.end
        {
            return false;
        }
        let op = |pc| chunk.ops.get(usize::cast_from(pc));
        if !matches!(op(self.loop_pc), Some(Op::LoopNext { index }) if *index == self.do_index) {
            return false;
        }
        let Some(
            Op::Clause { index, end }
            | Op::CallingClause { index, end }
            | Op::LoopTest { index, end },
        ) = op(call.clause_pc)
        else {
            return false;
        };
        if usize::cast_from(*index) != call.index || *end != call.end || call.at <= call.clause_pc {
            return false;
        }
        match (op(call.at - 1), call.deliver) {
            (Some(Op::CallArgs { dst, .. }), Deliver::Register(reg)) => {
                *dst == reg && chunk.holds_register(reg)
            }
            (Some(Op::Send { dst, .. } | Op::SendWith { dst, .. }), Deliver::Send) => {
                chunk.holds_register(*dst)
            }
            _ => false,
        }
    }
}

struct Driven<'a, 'c> {
    interp: &'a mut Interp,
    code: &'a Code<'c>,
    chunk: &'a Chunk,
    registers: RegFrame<'a>,
    source: Option<&'a ProgramSource>,
    /// The `Op::LoopNext` this loop's passes end at.
    loop_pc: u32,
    do_index: usize,
    /// Where each pass starts ([`pass_start`]).
    first: u32,
    open: Option<Open>,
    /// The driver's frame base and the instruction range it drives, which a
    /// `SELECT`'s close settles against.
    range: (usize, usize, usize),
    /// Where the last [`JUMP`] answer goes on.
    jump_to: u32,
    /// The loop each of the block's loop records is, by `DO` index: this
    /// loop's own first, then the inner loops its body runs.
    loops: Rc<[u32]>,
    /// The test each loop record's quick pass carries in generated code.
    tests: Rc<[Option<QuickTest>]>,
    /// Per loop record, what [`Host::leave`] keeps of its quick pass.
    loop_state: [LoopState; layout::MAX_LOOPS],

    /// Ops per pass the host may run, and the ops it has run: a loop whose
    /// values keep the compiled code's own paths from answering costs more
    /// compiled than driven, so past its budget it is retired.
    budget: u64,
    hosted: u64,
    /// Whether the loop is being retired: it leaves for the driver at the
    /// next clause opening or pass boundary and is not compiled again.
    retire: bool,
    /// Whether the clause's last op closed it, so its `Step::Close` has
    /// nothing left to do.
    closed: bool,
    exit: Option<JitExit>,
}

impl Interp {
    /// A park in a callee without its own loop still sees the caller's
    /// `flat_top`. Charge only the innermost loop opened by this level.
    pub(super) fn count_loop_park(&mut self, base: usize) {
        if let Some(flat) = self.activity.flat_top.as_deref_mut()
            && let Some(parks) = flat.jit_parks.as_mut()
            && self
                .activity
                .frames
                .iter()
                .skip(base)
                .any(|frame| matches!(frame.kind, FrameKind::Loop))
        {
            *parks = parks.saturating_add(1);
        }
    }

    /// Price the current invocation only if it supplied the whole sample.
    /// Repeated short calls can pay for a compile across invocations.
    /// A body with room for just one host op per pass can spend it on
    /// the call alone. At half a park per pass or more, wait for a
    /// cheaper sample before committing to the cost of re-entry.
    fn defer_compile(&mut self, budget: u64, delayed: bool) -> bool {
        let Some(flat) = self.activity.flat_top.as_deref_mut() else {
            return false;
        };
        let Some(parks) = flat.jit_parks.take() else {
            return false;
        };
        // When the sample ended in repeated escapes, the newly
        // straight tail must repay compilation on its own.
        let minimum = if delayed { THRESHOLD } else { MIN_REMAINING };
        if flat
            .estimated_passes_left()
            .is_some_and(|n| n < u64::from(minimum))
            || (budget == 1 && u32::from(parks) >= THRESHOLD / 2)
        {
            flat.jit_parks = Some(0);
            return true;
        }
        false
    }

    /// Runs the passes of the loop whose `Op::LoopNext` is at `pc`, compiled,
    /// or `None` while it is driven: not yet hot, or refused.
    #[expect(
        clippy::too_many_arguments,
        reason = "the values the Op::LoopNext arm holds"
    )]
    // Cold as well as out of line: the `Op::LoopNext` arm is in the driver's
    // own loop, and a call it makes once per entry into compiled passes is
    // not one the loop should be laid out around.
    #[cold]
    #[inline(never)]
    pub(super) fn jit_passes(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        pc: u32,
        do_index: u32,
        range: (usize, usize, usize),
    ) -> Option<JitAction> {
        let jit = chunk.jit.as_ref()?;
        let state = jit.state.get(usize::cast_from(do_index))?;
        let compiled = match state.get() {
            REFUSED => return None,
            sample if sample < WARM => return None,
            sample if sample < COMPILED => {
                let generation = self.routine_generation;
                let Some((pass, budget)) = pass_of(code, chunk, pc, do_index, generation) else {
                    state.set(REFUSED);
                    return None;
                };
                // A single escape on the threshold delays entry to the
                // next END. Only a full extra sample suggests a new phase.
                let delayed = sample >> 16 >= THRESHOLD + u16::BITS;
                if !cfg!(jit_eager) && self.defer_compile(budget, delayed) {
                    // A changed receiver or a later call can make this pay.
                    state.set(0);
                    return None;
                }
                let Some(compiled) = jit::compile(&pass) else {
                    state.set(REFUSED);
                    return None;
                };
                let tests: Rc<[Option<QuickTest>]> = pass
                    .tests
                    .iter()
                    .map(|test| match test {
                        jit::LoopTest::None => Some(QuickTest::None),
                        jit::LoopTest::Native { until: true, .. } => Some(QuickTest::Until),
                        jit::LoopTest::Native { until: false, .. } => Some(QuickTest::While),
                        jit::LoopTest::Host => None,
                    })
                    .collect();
                let loops: Rc<[u32]> = pass.loops.into();
                let compiled = Rc::new(compiled);
                let mut all = jit.compiled.borrow_mut();
                let slot = u32::try_from(all.len()).ok()?;
                if slot >= REFUSED - COMPILED {
                    state.set(REFUSED);
                    return None;
                }
                state.set(COMPILED + slot);
                all.push((
                    Rc::clone(&compiled),
                    budget,
                    Rc::clone(&loops),
                    Rc::clone(&tests),
                ));
                (compiled, budget, loops, tests)
            }
            at => jit
                .compiled
                .borrow()
                .get(usize::cast_from(at - COMPILED))?
                .clone(),
        };
        let first = pass_start(chunk, do_index)?;
        Some(self.run_jit(
            code,
            chunk,
            registers,
            source,
            (pc, do_index, first),
            range,
            compiled,
            None,
        ))
    }

    /// Takes back a compiled caller only after the driver delivered the call
    /// result. The parked level owns the register frame and the open clause;
    /// there is no generated frame or slot pointer to keep across the call.
    pub(super) fn resume_jit_region(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        range: (usize, usize, usize),
        parked: &mut Option<ParkedCall>,
    ) -> Option<JitAction> {
        let call = parked.as_ref()?;
        let resume = call.jit.as_ref()?;
        let sink = self.chunk_trace();
        if sink.debugging() || sink != chunk.trace() || self.trace_switchable && chunk.settled() {
            return None;
        }
        let jit = chunk.jit.as_ref()?;
        let at = jit.state.get(usize::cast_from(resume.do_index))?.get();
        if at < COMPILED || at == REFUSED {
            return None;
        }
        let compiled = jit
            .compiled
            .borrow()
            .get(usize::cast_from(at - COMPILED))?
            .clone();
        let first = pass_start(chunk, resume.do_index)?;
        let width = registers.len();
        #[cfg(test)]
        let width = if REJECT_NEXT_FRAME.replace(false) {
            0
        } else {
            width
        };
        if !resume.accepts(chunk, first, call, width) || !compiled.0.can_resume(call.at) {
            return None;
        }
        let call = parked.take().expect("the parked call just read");
        let resume = call.jit.expect("the resume record just read");
        let (pc, do_index) = (resume.loop_pc, resume.do_index);
        let open = Open {
            pc: call.clause_pc,
            index: call.index,
            end: call.end,
            entry: call.entry,
        };
        #[cfg(test)]
        COMPILED_RESUMES.with(|runs| runs.set(runs.get() + 1));
        Some(self.run_jit(
            code,
            chunk,
            registers,
            source,
            (pc, do_index, first),
            range,
            compiled,
            Some((open, call.at, resume)),
        ))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the loop, its frame and any open clause"
    )]
    #[inline(never)]
    fn run_jit(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        (pc, do_index, first): (u32, u32, u32),
        range: (usize, usize, usize),
        (compiled, budget, loops, tests): Compiling,
        resume: Option<(Open, u32, JitResume)>,
    ) -> JitAction {
        #[cfg(debug_assertions)]
        let depth = self.activation_depth();
        let (open, resume_at, passes, hosted) = match resume {
            Some((open, at, resume)) => (Some(open), Some(at), resume.passes, resume.hosted),
            None => (None, None, 0, 0),
        };
        let mut driven = Driven {
            interp: self,
            code,
            chunk,
            registers,
            source,
            loop_pc: pc,
            do_index: usize::cast_from(do_index),
            first,
            open,
            range,
            jump_to: 0,
            loops,
            tests,
            loop_state: [LoopState::ASK; layout::MAX_LOOPS],

            budget,
            hosted,
            retire: false,
            closed: false,
            exit: None,
        };
        // The whole-loop admission tests track only whole passes. A
        // rejected loop can still run a prefix and record REGION_EXITS.
        #[cfg(test)]
        if !compiled.region {
            COMPILED_RUNS.with(|runs| runs.set(runs.get() + 1));
            COMPILED_LINES.with(|lines| {
                lines
                    .borrow_mut()
                    .insert(chunk.opening_at(usize::cast_from(do_index)).position.line)
            });
        }
        let (answer, passes) = compiled.run(registers, &mut driven, resume_at, passes);
        if answer == jit::REGION_DONE {
            debug_assert!(driven.open.is_none());
            #[cfg(test)]
            REGION_EXITS.set(REGION_EXITS.get() + 1);
            return JitAction::At(pc);
        }
        let hosted = driven.hosted;
        let retire = driven.retire;
        debug_assert_eq!(answer, STOP, "compiled passes end only on a STOP");
        debug_assert!(
            driven.open.is_none(),
            "compiled passes ended with a clause open"
        );
        let exit = driven
            .exit
            .unwrap_or_else(|| JitExit::Fail(Loud::op_not_driven("a compiled pass").into()));
        // Everything but where the driver goes on is settled here, out of
        // the driver's loop: the `Op::LoopNext` arm's own answers, and
        // `Interp::clause_region`'s for a parked call.
        let (base, start, end) = range;
        let settle = |interp: &mut Interp, flow: Flow, next: u32| {
            // The driver's own check after a step, which a `Flow` settled
            // here no longer passes through.
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                interp.activation_depth(),
                depth,
                "compiled passes left the activation stack changed"
            );
            match interp.settle(code, chunk, registers, base, flow, next, start, end, source) {
                Ok(Settled::At(target)) => JitAction::At(target),
                Ok(Settled::Escaped(other)) => JitAction::Return(Ok(Exit::Flow(other))),
                Err(failure) => JitAction::Return(Err(failure)),
            }
        };
        match exit {
            JitExit::At(target) => JitAction::At(target),
            JitExit::Slice(at) => JitAction::Return(Ok(Exit::Slice(at))),
            JitExit::Done(flow) => {
                self.activity.frames.pop();
                settle(self, flow, pc)
            }
            JitExit::Flow(flow, next) => settle(self, flow, next),
            JitExit::Fail(failure) => JitAction::Return(Err(failure)),
            JitExit::Escaped(flow) => JitAction::Return(Ok(Exit::Flow(flow))),
            JitExit::Parked {
                park,
                entry,
                clause_pc,
                end,
                index,
            } => {
                let resume = (!retire
                    && matches!(park.deliver, Deliver::Register(_) | Deliver::Send))
                .then_some(JitResume {
                    loop_pc: pc,
                    do_index,
                    passes,
                    hosted,
                });
                self.park_call(park, entry, clause_pc, end, index, false, false);
                if let Some(parked) = self.activity.parked_calls.last_mut() {
                    parked.jit = resume;
                }
                if retire {
                    chunk.retire_loop(usize::cast_from(do_index));
                }
                JitAction::Return(Ok(Exit::Parked))
            }
        }
    }
}

/// The body of the loop whose `Op::DO` is instruction `do_index` and whose
/// `Op::LoopNext` is at `loop_pc`, as a [`Pass`], or `None` where it holds
/// anything but plain clause regions of value ops and stores.
fn pass_of(
    code: &Code<'_>,
    chunk: &Chunk,
    loop_pc: u32,
    do_index: u32,
    generation: u32,
) -> Option<(Pass, u64)> {
    // A condition that calls or sends is a test region in the stream, in
    // front of the body (`Chunk::loop_test_at`), where each pass boundary
    // goes on: the pass starts there.
    let first = pass_start(chunk, do_index)?;
    if first >= loop_pc {
        return None;
    }
    // The clauses no pass runs, which are not weighed (`handler_clauses`).
    let unweighed = handler_clauses(code, do_index)?;
    let mut steps = Vec::new();
    // Indices into `steps` of the steps of the clauses `unweighed` holds.
    let mut idle: Vec<std::ops::Range<usize>> = Vec::new();
    let mut test_invokes = 0;
    // The loop each loop record is: this one, then each inner loop in the
    // order its start appears.
    let mut loops = vec![do_index];
    let mut pc = first;
    // An `IF`'s branches stay inside the body, and its `EndBranch` and
    // `Jump` sit between clause regions.
    let inside = |target: u32| (first..=loop_pc).contains(&target);
    while pc < loop_pc {
        let (index, end) = match *chunk.ops_in(pc, pc + 1)?.first()? {
            Op::Clause { index, end } | Op::CallingClause { index, end } => (index, end),
            // A loop's header test region, which the host opens as the
            // driver's `Op::LoopTest` arm does, and whose `Op::LoopTested`
            // the host runs: a clause of its own, whose ops are its
            // condition's.
            Op::LoopTest { index, end } => (index, end),
            Op::EndBranch => {
                steps.push(Step::EndBranch { pc });
                pc += 1;
                continue;
            }
            // A `SELECT`'s own ops, and the opening of the guard of a block
            // with CATCH or FINALLY clauses, which the host runs as the driver
            // does.
            Op::EnterWhen { .. }
            | Op::EnterOtherwise { .. }
            | Op::EndWhen
            | Op::GuardEnter { .. } => {
                steps.push(Step::Between { pc });
                pc += 1;
                continue;
            }
            Op::Jump { target } if inside(land(chunk, target)) => {
                steps.push(Step::Jump {
                    target: land(chunk, target),
                });
                pc += 1;
                continue;
            }
            // An inner loop's pass boundary; its start below is what let the
            // loop into the pass.
            Op::LoopNext { index } if index != do_index => {
                let record = loops.iter().position(|&loop_index| loop_index == index)?;
                steps.push(Step::InnerNext {
                    pc,
                    record: u8::try_from(record).ok()?,
                    body: pass_start(chunk, index)?,
                });
                pc += 1;
                continue;
            }
            _ => return None,
        };
        if end <= pc || end > loop_pc {
            return None;
        }
        let test = matches!(chunk.ops_in(pc, pc + 1)?.first()?, Op::LoopTest { .. });
        let from = steps.len();
        if test {
            steps.push(Step::Test { pc });
        } else {
            let opening = chunk.opening_at(usize::cast_from(index));
            steps.push(Step::Open {
                pc,
                tabled: opening.tabled,
                overwritten: chunk.plain_initial.get(usize::cast_from(index))
                    == Some(&plain::Plain::Overwritten),
                register_top: opening.register_top,
            });
        }
        // The `Step::PushArg`s whose arguments no op has taken yet, as indices
        // into `steps`. Every op that takes pushed arguments takes the
        // `argc` pushed last, so a call's own are the last `argc` here.
        let mut pending: Vec<usize> = Vec::new();
        // An inner loop's `DO` clause: from its first header value on, the
        // clause runs on the host in one region (`Step::Region`), since the
        // header values are filed for the `Op::LoopRun` that follows them.
        // Only a loop the driver flattens.
        let ops = chunk.ops_in(pc + 1, end)?;
        let region = match ops.iter().find_map(|op| match *op {
            Op::LoopRun { index } => Some(index),
            _ => None,
        }) {
            Some(index)
                if matches!(
                    kind_at(code, index),
                    Some(InstructionKind::Do(body) | InstructionKind::Loop(body))
                        if !matches!(body.kind, correxxt_parse::LoopKind::Simple)
                ) =>
            {
                if loops.len() >= layout::MAX_LOOPS {
                    return None;
                }
                loops.push(index);
                (pc + 1..).zip(ops).find_map(|(at, op)| {
                    matches!(
                        op,
                        Op::LoopHeaderValue { .. } | Op::TraceKeyword { .. } | Op::LoopRun { .. }
                    )
                    .then_some(at)
                })
            }
            _ => None,
        };
        for (at, op) in (pc + 1..).zip(ops) {
            if region == Some(at) {
                steps.push(Step::Region { pc: at });
                break;
            }
            match *op {
                // A call its site has resolved to a quiet builtin, with few
                // enough arguments to carry: its pushes are dropped, and the
                // call reads their registers itself (`Host::quiet_builtin`),
                // which nothing writes between the pushes and the call.
                Op::CallArgs { site, argc, .. }
                    if let Some(Resolved::Builtin(target)) =
                        chunk.resolved_call(site, generation)
                        && crate::builtin::quiet(target)
                        && usize::from(argc) <= jit::CARRIED_ARGS
                        && usize::from(argc) <= pending.len() =>
                {
                    let mut args = jit::NO_ARGS;
                    let from = pending.len() - usize::from(argc);
                    for (k, index) in pending.drain(from..).enumerate() {
                        let Step::PushArg { src } = steps[index] else {
                            return None;
                        };
                        steps[index] = Step::Dropped;
                        args = jit::carry_arg(args, k, src);
                    }
                    steps.push(Step::Builtin { pc: at, args });
                    continue;
                }
                // A `do; ... end` block: its start runs on the host, whose
                // region ends at the clause's own end, where compiled code
                // carries on into the block's clauses. An unlabelled block's
                // start is a clause counted; a labelled one's also opens the
                // frame its `END`'s `Op::EndWhen` closes, which the host's
                // `Interp::region_ops` does.
                Op::LoopRun { index }
                    if let Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) = code
                        .body
                        .instructions
                        .get(usize::cast_from(index))
                        .map(|clause| &clause.kind)
                        && matches!(body.kind, correxxt_parse::LoopKind::Simple) =>
                {
                    pending.clear();
                    steps.push(if body.label.is_none() {
                        Step::BlockStart { pc: at }
                    } else {
                        Step::Op { pc: at }
                    });
                    continue;
                }
                // The `END` of such a block answers `Flow::Next` and does
                // nothing else; its clause, which counts it, stays. One whose
                // block has CATCH or FINALLY clauses closes the block's guard,
                // which the host does.
                Op::Exec { index }
                    if matches!(
                        kind_at(code, index),
                        Some(&InstructionKind::End {
                            block: Some(block),
                            ..
                        }) if matches!(
                            code.body.instructions.get(block).map(|clause| &clause.kind),
                            Some(InstructionKind::Do(body))
                                if matches!(body.kind, correxxt_parse::LoopKind::Simple)
                                    && body.label.is_none()
                        ) && !guarded(code, block)
                    ) =>
                {
                    continue;
                }
                Op::PushArg { src } => {
                    pending.push(steps.len());
                    steps.push(Step::PushArg { src });
                    continue;
                }
                Op::CallArgs { argc, .. }
                | Op::CallNamed { argc, .. }
                | Op::CallDynamic { argc, .. }
                | Op::Send { argc, .. }
                | Op::SendWith { argc, .. }
                | Op::List { argc, .. } => {
                    let left = pending.len().saturating_sub(usize::from(argc));
                    pending.truncate(left);
                }
                _ => {}
            }
            let step = match *op {
                Op::Const { dst, konst } => match chunk.interned_konst(konst) {
                    ObjRef::NIL => Step::Op { pc: at },
                    value => Step::Const {
                        dst,
                        bits: value.bits(),
                    },
                },
                Op::LoadConstant { symbol, dst } => match chunk.interned_symbol(symbol) {
                    ObjRef::NIL => Step::Op { pc: at },
                    value => Step::Const {
                        dst,
                        bits: value.bits(),
                    },
                },
                // A site whose small-integer path has already declined
                // (`Chunk::tries_small_int`) is one the host will run.
                Op::Arith { hint, .. } if !chunk.tries_small_int(hint) => Step::Op { pc: at },
                Op::Arith {
                    op, lhs, rhs, dst, ..
                } => match op {
                    Operator::Plus => Step::Arith {
                        pc: at,
                        op: Arith::Add,
                        lhs,
                        rhs,
                        dst,
                    },
                    Operator::Subtract => Step::Arith {
                        pc: at,
                        op: Arith::Subtract,
                        lhs,
                        rhs,
                        dst,
                    },
                    Operator::Multiply => Step::Arith {
                        pc: at,
                        op: Arith::Multiply,
                        lhs,
                        rhs,
                        dst,
                    },
                    Operator::IntDiv => Step::Arith {
                        pc: at,
                        op: Arith::IntDiv,
                        lhs,
                        rhs,
                        dst,
                    },
                    Operator::Remainder => Step::Arith {
                        pc: at,
                        op: Arith::Remainder,
                        lhs,
                        rhs,
                        dst,
                    },
                    _ => Step::Op { pc: at },
                },
                // A comparison the compiler did not route to the string rule.
                Op::Binary {
                    op,
                    lhs,
                    rhs,
                    dst,
                    text: false,
                    ..
                } if let Some(op) = quick_compare(op) => Step::Compare {
                    pc: at,
                    op,
                    lhs,
                    rhs,
                    dst,
                },
                // The test region's last op, which decides the pass.
                Op::LoopTested { .. } if test && at + 1 == end => Step::Tested { pc: at },
                // A comma-list item in the test region, which skips to that
                // last op where it decides the list.
                Op::ListDecide { skip, .. }
                    if test
                        && at.checked_add(skip).and_then(|to| to.checked_add(2)) == Some(end) =>
                {
                    Step::Decide {
                        pc: at,
                        target: end - 1,
                    }
                }
                // A value echo, whose own gate generated code asks: the op
                // through the host while `TRACE` shows intermediates, and
                // nothing otherwise. A body that sets `TRACE` keeps them
                // (#850).
                Op::TraceArgument { .. }
                | Op::TraceFunction { .. }
                | Op::TraceLiteral { .. }
                | Op::TraceRead { .. }
                | Op::TraceOperator { .. }
                | Op::TracePrefix { .. } => Step::Trace { pc: at },
                // A false condition leaves the clause. A true comma-list
                // item, or a `WHEN CASE` value that missed, can fall through
                // to the next item or value in the same clause.
                Op::ConditionJump { reg, target, .. } | Op::JumpUnless { reg, target }
                    if inside(land(chunk, target)) =>
                {
                    Step::Branch {
                        pc: at,
                        reg,
                        target: land(chunk, target),
                        keep_open: at + 1 < end,
                    }
                }
                Op::Load {
                    read: SymbolRead::Simple,
                    at: slot,
                    dst,
                    ..
                } if let Some(slot) = slot.resolved()
                    && let Ok(slot) = u32::try_from(slot) =>
                {
                    Step::Load { pc: at, slot, dst }
                }
                Op::Store { at: slot, src, .. }
                    if let Some(slot) = slot.resolved()
                        && let Ok(slot) = u32::try_from(slot) =>
                {
                    Step::Store { pc: at, slot, src }
                }
                // A compound's read and its write: one call with no bracket
                // where that holds (`Host::quiet_compound`).
                Op::Load {
                    read: SymbolRead::Compound | SymbolRead::CompoundShared,
                    ..
                } => Step::Compound { pc: at },
                Op::Store { index, .. }
                    if matches!(
                        kind_at(code, index),
                        Some(InstructionKind::Assignment { target, .. })
                            if matches!(code.body.exprs.node(*target).kind(), NodeKind::Compound(_))
                    ) =>
                {
                    Step::Compound { pc: at }
                }
                Op::ParseBegin {
                    opening: crate::ir::ParseOpening::Literal,
                    ..
                } => Step::ParseGuard { pc: at },
                Op::ParseStore {
                    slot,
                    value,
                    scratch,
                } => {
                    steps.push(Step::Const {
                        dst: scratch,
                        bits: value.bits(),
                    });
                    Step::Store {
                        pc: at,
                        slot,
                        src: scratch,
                    }
                }
                // Ops that neither jump nor trace, which `general` runs; one
                // that parks the clause for a callee hands it to the driver.
                Op::PushArg { src } => Step::PushArg { src },
                Op::CallArgs { .. } | Op::Send { .. } | Op::SendWith { .. } => {
                    Step::Invoke { pc: at }
                }
                Op::Load { .. }
                | Op::Binary { .. }
                | Op::Prefix { .. }
                | Op::Store { .. }
                | Op::Exec { .. }
                | Op::CallNamed { .. }
                | Op::CallTarget { .. }
                | Op::CallDynamic { .. }
                | Op::SendScope { .. }
                | Op::Reference { .. }
                | Op::ClassAt { .. }
                | Op::SelectCase { .. }
                | Op::CaseTest { .. }
                | Op::ExecValue { .. }
                | Op::ExecWith { .. }
                | Op::CommandOpen { .. }
                | Op::Redirect { .. }
                | Op::ReplyCheck { .. }
                | Op::RaisePart { .. }
                | Op::ForwardPart { .. }
                | Op::List { .. }
                | Op::Say { .. }
                | Op::Queue { .. }
                | Op::ParseBegin { .. }
                | Op::ParseRun { .. }
                | Op::Escape { .. }
                | Op::Return { .. }
                | Op::Signal { .. } => Step::Op { pc: at },
                // A `USE ARG` target with no default binds and goes on, as an
                // `Op::Exec` runs its instruction. One with a default skips the
                // ops that compute it when its argument is there, a jump inside
                // the clause the host does not take, so its loop stays with the
                // driver.
                Op::UseArg(
                    crate::ir::UseArgOp::CheckCount | crate::ir::UseArgOp::Bind { skip: 0, .. },
                ) => Step::Op { pc: at },
                // A refused clause raises, so its loop stays with the driver.
                Op::Exhausted { .. } => return None,
                // A value region's own ends, which stand past the body's last
                // op where no loop's ops reach: `Interp::run_value` runs them,
                // inside the step function of the clause that owns them.
                Op::Answer { .. } => return None,
                // A `GUARD ... WHEN`'s test goes back to the `GUARD`'s own op
                // where the condition is false, and a comma list's item
                // outside a test region skips to the op that reads the list:
                // moves inside the clause the host does not take, so the loop
                // stays with the driver.
                Op::GuardTest { .. } | Op::ListDecide { .. } => return None,
                _ => return None,
            };
            // Any other op the host runs might take pushed arguments the
            // pairing does not see: the pushes before it stay pushes.
            if matches!(step, Step::Op { .. } | Step::Invoke { .. })
                && !matches!(
                    op,
                    Op::CallArgs { .. }
                        | Op::CallNamed { .. }
                        | Op::CallDynamic { .. }
                        | Op::Send { .. }
                        | Op::SendWith { .. }
                        | Op::List { .. }
                )
            {
                pending.clear();
            }
            if test && matches!(step, Step::Invoke { .. }) {
                test_invokes += 1;
            }
            steps.push(step);
        }
        steps.push(Step::Close { next: end });
        if unweighed
            .iter()
            .any(|clauses| clauses.contains(&usize::cast_from(index)))
            || hands_the_pass_back(code, index)
        {
            idle.push(from..steps.len());
        }
        pc = end;
    }
    // **Compiled only where it pays.** An op the host runs costs a call, the
    // block written back and read again, and the driver's own arm, which is
    // several times what the driver spends dispatching it; a body made mostly
    // of those runs slower compiled than driven.
    // An inner loop's own body is what compiling it alone would compile, so
    // it is not this loop's to weigh. What its start and its end cost every
    // pass of this loop, two calls to the host, is.
    // A CATCH clause, and the handlers of the loop being compiled, run only
    // after the driver took a condition or ended the loop, so they cost a
    // pass nothing. Nor does a clause that hands the pass back to the driver
    // (`hands_the_pass_back`), such as the operands of a RAISE on a branch
    // the loop rarely takes.
    let mut hosted = 0;
    let mut native = 0;
    let mut inner = 0usize;
    // Whether the clause being weighed has had a `WHEN CASE` value test
    // counted. Its later values are tested only after the ones before missed,
    // so a clause's value tests weigh one hosted op together.
    let mut case_counted = false;
    for (at, step) in steps.iter().enumerate() {
        let weighed = !idle.iter().any(|steps| steps.contains(&at));
        if matches!(step, Step::Open { .. } | Step::Test { .. }) {
            case_counted = false;
        }
        match step {
            Step::Dropped => {}
            Step::Region { .. } => {
                if weighed {
                    hosted += 2;
                }
                inner += 1;
            }
            Step::InnerNext { .. } => inner = inner.saturating_sub(1),
            _ if !weighed => {}
            // The test region's opening and its end, one call each where the
            // driver takes them in its own arms; an inner loop's are in its
            // `Step::Region`'s weight.
            Step::Test { .. } | Step::Tested { .. } if inner == 0 => hosted += 1,
            Step::Test { .. } | Step::Tested { .. } => {}
            Step::Op { pc }
                if matches!(chunk.ops_in(*pc, *pc + 1), Some([Op::CaseTest { .. }])) =>
            {
                if !case_counted {
                    hosted += 1;
                    case_counted = true;
                }
            }
            Step::Op { .. } | Step::Invoke { .. } | Step::Between { .. } | Step::Decide { .. } => {
                hosted += 1;
            }
            Step::Builtin { .. }
            | Step::Compound { .. }
            | Step::Open { .. }
            | Step::Close { .. }
            | Step::Trace { .. }
            | Step::ParseGuard { .. } => {}
            _ if inner == 0 => native += 1,
            _ => {}
        }
    }
    steps.retain(|step| !matches!(step, Step::Dropped));
    // The cost gate decides speed, not meaning: `--cfg jit_eager` skips it,
    // so that a body of mostly hosted ops is compiled and checked too.
    if !cfg!(jit_eager) && hosted * HOSTED_SHARE + test_invokes * TEST_RESUME_STEPS > native {
        return None;
    }
    let budget = u64::cast_from((native / HOSTED_SHARE).max(1));
    let tests = loops
        .iter()
        .map(|&index| loop_test(code, chunk, index))
        .collect();
    let limited = loops
        .iter()
        .enumerate()
        .fold(0u8, |mask, (record, &index)| {
            let has_budget = matches!(
                code.body.instructions.get(usize::cast_from(index)).map(|clause| &clause.kind),
                Some(InstructionKind::Do(body) | InstructionKind::Loop(body))
                    if matches!(&body.kind, correxxt_parse::LoopKind::Controlled(controlled)
                        if controlled.for_count.is_some())
            );
            mask | (u8::from(has_budget) << record)
        });
    Some((
        Pass {
            region: false,
            steps,
            registers: chunk.registers,
            end: loop_pc,
            loops,
            tests,
            limited,
        },
        budget,
    ))
}

/// The clauses of the body of the loop at instruction `do_index` that no
/// pass runs, by instruction: the CATCH clauses of each block in it, which
/// only a condition the driver took reaches (`r[instr.catch.ends]`), and the
/// loop's own CATCH and FINALLY clauses, which run once it has ended or been
/// left (`r[instr.finally.runs]`). `None` where `do_index` is not a loop
/// with an `END`.
fn handler_clauses(code: &Code<'_>, do_index: u32) -> Option<Vec<std::ops::Range<usize>>> {
    let owner = usize::cast_from(do_index);
    let Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) = kind_at(code, do_index)
    else {
        return None;
    };
    let end = body.end?;
    let mut clauses = Vec::new();
    if let Some(first) = body.handlers.as_deref().and_then(crate::run::first_handler) {
        clauses.push(first..end + 1);
    }
    for index in owner + 1..end {
        let handlers = match kind_at(code, u32::try_from(index).ok()?) {
            Some(InstructionKind::Do(block) | InstructionKind::Loop(block)) => {
                block.handlers.as_deref()
            }
            Some(InstructionKind::Select { handlers, .. }) => handlers.as_deref(),
            _ => None,
        };
        if let Some(handlers) = handlers
            && let Some(&first) = handlers.catches.first()
        {
            let after = match handlers.finally {
                Some(finally) => finally,
                None => block_end(code, index)?,
            };
            clauses.push(first..after);
        }
    }
    Some(clauses)
}

/// Whether the clause at instruction `index` gives the loop up to the driver
/// whenever it runs, so that the passes compiled code speeds up are the ones
/// that do not run it: a RAISE, which ends the code that holds it
/// (`r[instr.raise.leave]`), a THROW, which a CATCH clause, a trap or a
/// caller takes (`r[instr.throw.propagation]`), a SIGNAL to a label, an EXIT
/// and a RETURN. A loop that runs such a clause on every pass anyway, such as
/// a THROW that a CATCH clause inside the body takes, leaves its compiled code
/// and enters it again on each pass; the weighing does not guard against
/// that, and a body whose other steps outweighed the clause was compiled so
/// before.
fn hands_the_pass_back(code: &Code<'_>, index: u32) -> bool {
    match kind_at(code, index) {
        Some(
            InstructionKind::Raise(_)
            | InstructionKind::Throw(_)
            | InstructionKind::Exit { .. }
            | InstructionKind::Return { .. },
        ) => true,
        Some(InstructionKind::Signal(signal)) => matches!(
            **signal,
            correxxt_parse::Signal::Label(_) | correxxt_parse::Signal::Value(_)
        ),
        _ => false,
    }
}

/// The `END` of the `DO`, `LOOP` or `SELECT` at instruction `index`.
fn block_end(code: &Code<'_>, index: usize) -> Option<usize> {
    match kind_at(code, u32::try_from(index).ok()?)? {
        InstructionKind::Do(block) | InstructionKind::Loop(block) => block.end,
        InstructionKind::Select { end, .. } => *end,
        _ => None,
    }
}

/// Whether the `DO`, `LOOP` or `SELECT` at instruction `block` has CATCH or
/// FINALLY clauses.
fn guarded(code: &Code<'_>, block: usize) -> bool {
    match u32::try_from(block)
        .ok()
        .and_then(|index| kind_at(code, index))
    {
        Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) => body.handlers.is_some(),
        Some(InstructionKind::Select { handlers, .. }) => handlers.is_some(),
        _ => false,
    }
}

/// Where control that reaches op `target` goes on: past the `Op::Jump`s
/// there, which do nothing else, such as the one that skips a block's CATCH
/// clauses (`Before::GuardJump`), so that a branch to one lands where its
/// generated code has a label.
fn land(chunk: &Chunk, target: u32) -> u32 {
    let mut at = target;
    while let Some(&Op::Jump { target: next }) = chunk.ops_in(at, at + 1).and_then(<[Op]>::first)
        && next > at
    {
        at = next;
    }
    at
}

/// The kind of instruction `index` of `code`, or `None` past its end.
fn kind_at<'b>(code: &Code<'b>, index: u32) -> Option<&'b InstructionKind> {
    code.body
        .instructions
        .get(usize::cast_from(index))
        .map(|clause| &clause.kind)
}

/// What the pass boundary of the loop whose `Op::DO` is instruction
/// `do_index` tests: its `WHILE` or `UNTIL` from `Chunk::conditions`, as
/// generated code runs it where each op has a quick form, and the host's
/// otherwise.
fn loop_test(code: &Code<'_>, chunk: &Chunk, do_index: u32) -> jit::LoopTest {
    let Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) = code
        .body
        .instructions
        .get(usize::cast_from(do_index))
        .map(|clause| &clause.kind)
    else {
        return jit::LoopTest::Host;
    };
    let Some(conditional) = &body.conditional else {
        return jit::LoopTest::None;
    };
    if body.counter.is_some() || chunk.loop_test_at(usize::cast_from(do_index)).is_some() {
        return jit::LoopTest::Host;
    }
    let Some(condition) = chunk.condition_at(usize::cast_from(do_index)) else {
        return jit::LoopTest::Host;
    };
    let Some(ops) = chunk.condition_ops(condition) else {
        return jit::LoopTest::Host;
    };
    let mut steps = Vec::with_capacity(ops.len());
    for op in ops {
        let step = match *op {
            Op::Const { dst, konst } => match chunk.interned_konst(konst) {
                ObjRef::NIL => return jit::LoopTest::Host,
                value => CondStep::Const {
                    dst,
                    bits: value.bits(),
                },
            },
            Op::LoadConstant { symbol, dst } => match chunk.interned_symbol(symbol) {
                ObjRef::NIL => return jit::LoopTest::Host,
                value => CondStep::Const {
                    dst,
                    bits: value.bits(),
                },
            },
            Op::Load {
                read: SymbolRead::Simple,
                at: slot,
                dst,
                ..
            } if let Some(slot) = slot.resolved()
                && let Ok(slot) = u32::try_from(slot) =>
            {
                CondStep::Load { slot, dst }
            }
            Op::Arith {
                op,
                hint,
                lhs,
                rhs,
                dst,
            } if chunk.tries_small_int(hint) => CondStep::Arith {
                op: match op {
                    Operator::Plus => Arith::Add,
                    Operator::Subtract => Arith::Subtract,
                    Operator::Multiply => Arith::Multiply,
                    Operator::IntDiv => Arith::IntDiv,
                    Operator::Remainder => Arith::Remainder,
                    _ => return jit::LoopTest::Host,
                },
                lhs,
                rhs,
                dst,
            },
            Op::Binary {
                op,
                lhs,
                rhs,
                dst,
                text: false,
                ..
            } if let Some(op) = quick_compare(op) => CondStep::Compare { op, lhs, rhs, dst },
            Op::Binary {
                op: op @ (Operator::And | Operator::Or | Operator::Xor),
                lhs,
                rhs,
                dst,
                ..
            } => CondStep::Logic {
                op: match op {
                    Operator::And => Logic::And,
                    Operator::Or => Logic::Or,
                    Operator::Xor => Logic::Xor,
                    _ => unreachable!("only the three logical operators match"),
                },
                lhs,
                rhs,
                dst,
            },
            Op::Prefix {
                op: PrefixOp::Not,
                src,
                dst,
            } => CondStep::Not { src, dst },
            _ => return jit::LoopTest::Host,
        };
        steps.push(step);
    }
    jit::LoopTest::Native {
        steps,
        dst: condition.dst,
        until: conditional.until,
    }
}

/// Where a pass of the loop whose `Op::DO` is instruction `do_index` starts:
/// its header test region where it has one, its body's first op otherwise.
fn pass_start(chunk: &Chunk, do_index: u32) -> Option<u32> {
    match chunk.loop_test_at(usize::cast_from(do_index)) {
        Some(test) => Some(test.test),
        None => chunk.op_at(usize::cast_from(do_index) + 1),
    }
}

/// What [`Host::leave`] keeps of one loop record's quick pass.
#[derive(Clone, Copy)]
struct LoopState {
    /// Whether the quick pass is to be worked out afresh.
    ask: bool,
    /// The settings it was worked out under, while it stands.
    key: Option<(u64, u64, crate::trace::TraceMode)>,
}

impl LoopState {
    const ASK: LoopState = LoopState {
        ask: true,
        key: None,
    };
}

/// The comparisons [`Step::Compare`] answers, by `compare_op`'s mapping: the
/// non-strict ones, which `small_int_compare` settles for two small integers.
fn quick_compare(op: Operator) -> Option<Compare> {
    Some(match op {
        Operator::Equal => Compare::Equal,
        Operator::BackslashEqual
        | Operator::LessThanGreaterThan
        | Operator::GreaterThanLessThan => Compare::NotEqual,
        Operator::GreaterThan => Compare::Greater,
        Operator::LessThan => Compare::Less,
        Operator::GreaterThanEqual | Operator::BackslashLessThan => Compare::GreaterEqual,
        Operator::LessThanEqual | Operator::BackslashGreaterThan => Compare::LessEqual,
        _ => return None,
    })
}

impl Chunk {
    /// An interpreted fragment has no use for pass counts or compiled loops.
    pub(crate) fn without_jit(mut self) -> Self {
        self.jit = None;
        self
    }

    fn retire_loop(&self, index: usize) {
        if let Some(jit) = &self.jit
            && let Some(state) = jit.state.get(index)
        {
            state.set(REFUSED);
        }
    }
}

impl Driven<'_, '_> {
    /// Leaves for the driver at `pc`, a clause opening or the pass boundary,
    /// and keeps the loop from being compiled again.
    fn retired(&mut self, pc: u32) -> u32 {
        #[cfg(test)]
        RETIREMENTS.with(|retired| retired.set(retired.get() + 1));
        self.chunk.retire_loop(self.do_index);
        self.stop(JitExit::At(pc))
    }

    fn stop(&mut self, exit: JitExit) -> u32 {
        self.exit = Some(exit);
        STOP
    }

    /// Closes the open clause around `ran`: `Interp::clause_region`'s path for a
    /// region that did not end plainly.
    fn leave(&mut self, ran: Result<RegionEnd, Failure>) -> u32 {
        self.leave_from(ran, false, false)
    }

    /// [`Driven::leave`], carrying on in compiled code where `in_place` and
    /// the clause closed with the `Flow::Next` its region answered.
    fn leave_from(
        &mut self,
        ran: Result<RegionEnd, Failure>,
        in_place: bool,
        settles: bool,
    ) -> u32 {
        let Some(open) = self.open.take() else {
            return self.stop(JitExit::Fail(
                Loud::op_not_driven("a close with no clause").into(),
            ));
        };
        let Some(clause) = self.code.body.instructions.get(open.index) else {
            return self.stop(JitExit::Fail(Loud::chunk_map_too_short().into()));
        };
        // `open` hands a debugging clause to the driver, so this is the
        // driver's own test with its `debugging` false.
        let ran = if self.interp.activity.debug_stop_owed.is_some() {
            self.interp.debug_pause_in_region(
                ran,
                self.code,
                self.chunk,
                open.index,
                clause,
                self.source,
                open.pc,
            )
        } else {
            ran
        };
        if ran.is_err() {
            self.interp
                .blame_failed_test(self.code, self.chunk, open.pc, self.source);
        }
        let exit = match self.interp.leave_stepped_clause(
            open.entry,
            self.code,
            open.index,
            clause,
            self.source,
            ran,
        ) {
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::At(next)))) if in_place && next == open.end => {
                #[cfg(test)]
                HANDED_BACK.with(|handed| handed.set(handed.get() + 1));
                self.closed = true;
                return CONTINUE;
            }
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::At(next)))) => JitExit::At(next),
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::Flowed(Flow::Next)))) if in_place => {
                self.closed = true;
                return CONTINUE;
            }
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::Flowed(flow)))) if settles => {
                return self.settle_inner(flow, open.pc);
            }
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::Flowed(flow)))) => JitExit::Flow(flow, open.end),
            Ok(ClauseOutcome::Ran(Err(failure))) | Err(failure) => JitExit::Fail(failure),
            // No loop holds a value region's ops, so none ends one here.
            Ok(ClauseOutcome::Ran(Ok(RegionEnd::Answered(_)))) => {
                JitExit::Fail(Loud::op_not_driven("Answer outside a value region").into())
            }
            Ok(ClauseOutcome::Ended(exit)) => JitExit::Flow(Flow::Exit(exit.value()), open.pc),
        };
        self.stop(exit)
    }
}

impl Host for Driven<'_, '_> {
    fn pass(&mut self) -> u32 {
        #[cfg(test)]
        HOST_BOUNDARIES.with(|taken| taken.set(taken.get() + 1));
        if self.retire {
            return self.retired(self.loop_pc);
        }
        self.loop_state[0].ask = true;
        let counted = match self.interp.count_clause_against_deadline(true) {
            Ok(counted) => counted,
            Err(Failure::Slice) => return self.stop(JitExit::Slice(self.loop_pc)),
            Err(failure) => return self.stop(JitExit::Fail(failure)),
        };
        match self.interp.flat_loop_step_top(
            self.code,
            self.source,
            self.chunk,
            self.registers,
            Flow::Next,
            |_| Ok(counted),
        ) {
            Ok(FlatStep::Body(at)) if at == self.first => CONTINUE,
            Ok(FlatStep::Body(at)) => self.stop(JitExit::At(at)),
            Ok(FlatStep::Done(flow)) => self.stop(JitExit::Done(flow)),
            Err(failure) => self.stop(JitExit::Fail(failure)),
        }
    }

    fn open(&mut self, pc: u32) -> u32 {
        if self.retire {
            return self.retired(pc);
        }
        let Some(&(Op::Clause { index, end } | Op::CallingClause { index, end })) =
            self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        else {
            return self.stop(JitExit::Fail(
                Loud::op_not_driven("a compiled clause").into(),
            ));
        };
        // A clause whose echo the chunk no longer answers for, or one under
        // interactive debug, is the driver's: asked before the clause is
        // counted, so the driver counts it once.
        let sink = self.interp.chunk_trace();
        if self.chunk.trace().clause_echoes() != sink.clause_echoes() || sink.debugging() {
            return self.stop(JitExit::At(pc));
        }
        let counted = match self.interp.count_clause_against_deadline(true) {
            Ok(counted) => counted,
            Err(Failure::Slice) => return self.stop(JitExit::Slice(pc)),
            Err(failure) => return self.stop(JitExit::Fail(failure)),
        };
        let index = usize::cast_from(index);
        let opening = self.chunk.opening_at(index);
        self.registers.clear_from(opening.register_top);
        let entry = self.interp.enter_stepped_clause(
            self.code,
            index,
            self.source,
            (opening.tabled, opening.position),
            true,
            counted,
        );
        self.open = Some(Open {
            pc,
            index,
            end,
            entry,
        });
        CONTINUE
    }

    fn close(&mut self, next: u32) -> u32 {
        if std::mem::take(&mut self.closed) {
            return CONTINUE;
        }
        if self.interp.activity.pending_traps.is_empty() && !self.interp.clause_exits {
            let Some(open) = self.open.take() else {
                return self.stop(JitExit::Fail(
                    Loud::op_not_driven("a close with no clause").into(),
                ));
            };
            self.interp.finish_plain_clause(open.entry);
            return CONTINUE;
        }
        self.leave(Ok(RegionEnd::At(next)))
    }

    fn region(&mut self, pc: u32) -> u32 {
        let Some(end) = self.open.as_ref().map(|open| open.end) else {
            return self.stop(JitExit::Fail(
                Loud::op_not_driven("a region with no clause").into(),
            ));
        };
        // An inner loop that starts here has its record asked already: its
        // first start is asked from the block's own start, and every run of it
        // that ended in compiled code ended in `inner_next` or in its test
        // region's `Op::LoopTested`, which ask it, or in its test region's
        // opening, whose loop has no quick pass.
        self.general_to(pc, end, false)
    }

    fn op(&mut self, pc: u32) -> u32 {
        self.hosted += 1;
        #[cfg(test)]
        if matches!(
            self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first),
            Some(Op::ParseBegin {
                opening: crate::ir::ParseOpening::Literal,
                ..
            })
        ) {
            HOST_PARSE_GUARDS.with(|guards| guards.set(guards.get() + 1));
        }
        // Between clauses: the driver's own arms for these ops.
        match self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first) {
            // An inner loop's pass boundary, as the driver's `Op::LoopNext` arm
            // takes it: not an op the host runs in the driver's stead, so not
            // weighed against the native steps.
            Some(&Op::LoopNext { index }) if usize::cast_from(index) != self.do_index => {
                self.hosted -= 1;
                return self.inner_next(pc);
            }
            // A header test region's boundaries, which the gate weighed, as
            // the driver's `Op::LoopTest` arm and `Interp::region_ops` take them.
            Some(&Op::LoopTest { index, .. }) => {
                self.hosted -= 1;
                return self.test_open(pc, usize::cast_from(index) != self.do_index);
            }
            Some(&Op::LoopTested { index, .. }) => {
                self.hosted -= 1;
                let inner = usize::cast_from(index) != self.do_index;
                if inner && let Some(k) = self.loops.iter().position(|&at| at == index) {
                    self.loop_state[k].ask = true;
                }
                return self.general_to(pc, pc + 1, inner);
            }
            Some(Op::EndBranch) => {
                return match self.interp.end_promoted_branch(Flow::Next) {
                    Ok(Flow::Next) => CONTINUE,
                    Ok(flow) => self.stop(JitExit::Flow(flow, pc + 1)),
                    Err(failure) => self.stop(JitExit::Fail(failure)),
                };
            }
            Some(&Op::EnterWhen { select, when }) => {
                return match self.interp.when_frame(
                    self.code,
                    self.chunk,
                    usize::cast_from(select),
                    usize::cast_from(when),
                ) {
                    Ok(frame) => {
                        self.interp.activity.frames.push(Frame::select(frame));
                        CONTINUE
                    }
                    Err(failure) => self.stop(JitExit::Fail(failure)),
                };
            }
            Some(&Op::EnterOtherwise { select }) => {
                return match self.interp.otherwise_frame(
                    self.code,
                    self.chunk,
                    usize::cast_from(select),
                ) {
                    Ok(frame) => {
                        self.interp.activity.frames.push(Frame::select(frame));
                        CONTINUE
                    }
                    Err(failure) => self.stop(JitExit::Fail(failure)),
                };
            }
            // A comma-list item in a header test region, as the driver's arm
            // takes it: where it decides the list, compiled code goes on at the
            // region's `Op::LoopTested`, `skip` ops on.
            Some(&Op::ListDecide { src, last, skip }) => {
                return match self.interp.list_decide_op(self.registers, src, last) {
                    Ok(false) => CONTINUE,
                    Ok(true) => self.go_on(pc + 1 + skip, pc),
                    Err(failure) => self.leave(Err(failure)),
                };
            }
            // A block with CATCH or FINALLY clauses opens its guard, as the
            // driver's arm does (`r[instr.catch.covers]`).
            Some(&Op::GuardEnter { guard }) => {
                return match self.chunk.guard(guard) {
                    Some(info) => {
                        self.interp.enter_guard(info);
                        CONTINUE
                    }
                    None => self.stop(JitExit::Fail(
                        Loud::op_not_driven("a guard the chunk lacks").into(),
                    )),
                };
            }
            Some(Op::EndWhen) => {
                let (base, start, end) = self.range;
                return match self.interp.leave_ended_select_branch(
                    self.code,
                    self.chunk,
                    self.registers,
                    base,
                    pc,
                    start,
                    end,
                    self.source,
                ) {
                    Ok(BranchEnd::At(target)) => {
                        self.jump_to = target;
                        self.exit = Some(JitExit::At(target));
                        JUMP
                    }
                    Ok(BranchEnd::Escaped(flow)) => self.stop(JitExit::Escaped(flow)),
                    // The driver's `(Flow::Next, pc + 1)`, settled.
                    Ok(BranchEnd::None) => CONTINUE,
                    Err(failure) => self.stop(JitExit::Fail(failure)),
                };
            }
            // A call the site already resolved to a builtin, which runs to
            // completion: the driver's own `begin_call_args`, without the
            // region around it.
            Some(&Op::CallArgs {
                node,
                site,
                argc,
                dst,
            }) if matches!(
                self.chunk
                    .resolved_call(site, self.interp.routine_generation),
                Some(Resolved::Builtin(_))
            ) =>
            {
                return match self
                    .interp
                    .begin_call_args(self.code, self.chunk, node, site, argc)
                {
                    Ok(Started::Ran(value)) => {
                        self.registers.set(dst, value);
                        CONTINUE
                    }
                    Ok(Started::Entered) => self.stop(JitExit::Fail(
                        Loud::op_not_driven("a builtin call that entered a body").into(),
                    )),
                    Err(failure) => self.leave(Err(failure)),
                };
            }
            _ => {}
        }
        // `Op::Load`'s and `Op::Store`'s own fast paths for a simple
        // variable whose slot the plan resolved, taken here for the same
        // reason they are taken there; everything else is `general`.
        match self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first) {
            Some(&Op::Load {
                symbol,
                read: SymbolRead::Simple,
                at,
                dst,
            }) if let Some(slot) = at.resolved() => {
                let (value, novalue) = self.interp.read_slot(self.code, symbol, slot);
                if let Err(failure) = self.interp.novalue_check(novalue, value) {
                    return self.leave(Err(failure));
                }
                self.registers.set(dst, value);
                CONTINUE
            }
            Some(&Op::Store { at, src, .. })
                if let Some(slot) = at.resolved()
                    && !self.interp.trace_mode().results =>
            {
                let value = self.registers.get(src);
                let frame = self.interp.activation().frame;
                self.interp.set_variable(frame, slot, value);
                CONTINUE
            }
            _ => self.general(pc),
        }
    }

    fn quiet_builtin(&mut self, pc: u32, args: u64) -> bool {
        // The checks `begin_call_args` makes for a resolved builtin, and the
        // two the quiet path adds: the builtin is quiet, and no argument is
        // an object whose string value runs Rexx code.
        let Some(&Op::CallArgs {
            site, argc, dst, ..
        }) = self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        else {
            return false;
        };
        let interp = &mut *self.interp;
        let Some(Resolved::Builtin(target)) =
            self.chunk.resolved_call(site, interp.routine_generation)
        else {
            return false;
        };
        // A setting that shows values is the full path's, which has the
        // trace ops. Compiled code does not reach here under one: a clause
        // opened after `TRACE` changes hands the loop to the driver, and the
        // chunk compiled for the clause it changed in has no trace ops. The
        // check keeps that from being what this rests on.
        let mode = interp.trace_mode();
        if !crate::builtin::quiet(target) || mode.results || mode.intermediates {
            return false;
        }
        let argc = usize::from(argc);
        let mut values = [None; jit::CARRIED_ARGS];
        for (k, value) in values.iter_mut().enumerate().take(argc) {
            let src = jit::carried_arg(args, k);
            if src != jit::OMITTED {
                let arg = self.registers.get(src);
                if !interp.plain_string(arg) {
                    return false;
                }
                *value = Some(arg);
            }
        }
        let probe = 0u8;
        // A probe that trips is the full path's to raise.
        if interp.enter_call_level(&raw const probe).is_err() {
            return false;
        }
        // A failure is raised again by the full path, from a clause the
        // interpreter holds: a quiet builtin answers the same failure for the
        // same arguments.
        // The temporaries the builtin roots are its own: released here, as
        // the clause around a call would release them, since a clause
        // compiled code opened has no temporaries frame of its own to close.
        // The answer is rooted in its register from here.
        let frame = interp.roots.activity_mut().push_frame();
        let ran = match interp.precomputed_builtin(self.chunk, site, target) {
            Some(value) => Ok(value),
            None => crate::builtin::run(interp, b"", target, &values[..argc]),
        };
        interp.roots.activity_mut().pop_frame(frame);
        interp.activity.depth -= 1;
        match ran {
            Ok(value) => {
                self.registers.set(dst, value);
                #[cfg(test)]
                QUIET_CALLS.with(|calls| calls.set(calls.get() + 1));
                true
            }
            Err(_) => false,
        }
    }

    fn quiet_compound(&mut self, pc: u32) -> bool {
        let interp = &mut *self.interp;
        // A setting that shows values is the full path's, as for a builtin.
        // No test reaches this: a loop whose setting starts to show values
        // leaves compiled code at its next clause, as for a builtin.
        let mode = interp.trace_mode();
        if mode.results || mode.intermediates {
            return false;
        }
        match self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first) {
            Some(&Op::Load {
                symbol, read, dst, ..
            }) => {
                let shared = match read {
                    SymbolRead::Compound => false,
                    SymbolRead::CompoundShared => true,
                    _ => return false,
                };
                match interp.read_compound_quiet(self.code, symbol, shared) {
                    Some(value) => {
                        self.registers.set(dst, value);
                        #[cfg(test)]
                        QUIET_COMPOUNDS.with(|accesses| accesses.set(accesses.get() + 1));
                        true
                    }
                    None => false,
                }
            }
            Some(&Op::Store {
                index, src, shared, ..
            }) => {
                let Some(InstructionKind::Assignment { target, .. }) = self
                    .code
                    .body
                    .instructions
                    .get(usize::cast_from(index))
                    .map(|clause| &clause.kind)
                else {
                    return false;
                };
                let NodeKind::Compound(id) = *self.code.body.exprs.node(*target).kind() else {
                    return false;
                };
                // The key the write takes: the one the read before it holds,
                // or a tail whose pieces are plain.
                if !(shared && interp.shared_key_for == Some(id)) {
                    let mut key = interp.take_key_buffer();
                    let plain = interp.quiet_tail_key_into(self.code, id, &mut key);
                    interp.give_key_buffer(key);
                    if !plain {
                        return false;
                    }
                }
                let value = self.registers.get(src);
                // The value rooted for the write is released with it, as for
                // a builtin's temporaries.
                let frame = interp.roots.activity_mut().push_frame();
                let wrote = interp.assign_evaluated(self.code, *target, value, None, shared);
                interp.roots.activity_mut().pop_frame(frame);
                // A write that failed is made again by the full path, which
                // raises its failure; a second write of the same value to the
                // same tail is the first.
                #[cfg(test)]
                if wrote.is_ok() {
                    QUIET_COMPOUNDS.with(|accesses| accesses.set(accesses.get() + 1));
                }
                wrote.is_ok()
            }
            _ => false,
        }
    }

    fn stage_args(&mut self, pc: u32, args: u64) {
        let Some(&Op::CallArgs { argc, .. }) =
            self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        else {
            return;
        };
        for k in 0..usize::from(argc) {
            self.push_arg(jit::carried_arg(args, k));
        }
    }

    fn refresh_holds(&mut self, native: &Native) -> bool {
        let mut fresh = Native::new(native.registers);
        // `leave` with the counters it keeps put back as they were.
        let kept = (self.retire, self.loop_state);
        fresh.passes = native.passes;
        fresh.loops = native.loops;
        for state in &mut self.loop_state {
            state.ask = false;
        }
        Host::leave(self, &mut fresh);
        (self.retire, self.loop_state) = kept;
        fresh.slots == native.slots
            && fresh.slot_count == native.slot_count
            && fresh.steady == native.steady
            && fresh.small_int_bound == native.small_int_bound
            && fresh.quick_values == native.quick_values
            && fresh.parse_traced == native.parse_traced
            && fresh.intermediates == native.intermediates
            && fresh.jump_to == native.jump_to
    }

    fn enter(&mut self, native: &mut Native) {
        self.interp.clause_countdown = u32::try_from(native.countdown).unwrap_or(u32::MAX);
        // A record generated code stepped is the innermost loop's: its
        // boundary is taken only while that loop runs innermost, and the host
        // is called before any other loop is.
        let own = &mut native.loops[0];
        if own.dirty != 0 {
            own.dirty = 0;
            self.interp
                .quick_passes_reached(own.value, own.for_remaining);
        }
        if self.loops.len() > 1 {
            for record in &mut native.loops[1..] {
                if record.dirty != 0 {
                    record.dirty = 0;
                    self.interp
                        .quick_passes_reached(record.value, record.for_remaining);
                }
            }
        }
        match std::mem::replace(&mut native.clause_at, layout::CLAUSE_NONE) {
            layout::CLAUSE_NONE => {}
            // A pass boundary's header clause is the loop's `END`, as the
            // driver's `flat_loop_step` makes it (`Interp::quick_pass` takes
            // only a header blamed on the `END`).
            at if at <= layout::clause_header(0)
                && at >= layout::clause_header(layout::MAX_LOOPS - 1) =>
            {
                let record = &native.loops
                    [usize::try_from(layout::clause_header(0) - at).expect("below MAX_LOOPS")];
                self.interp.enter_compiled_clause(
                    usize::try_from(record.end).expect("written from a usize"),
                    usize::try_from(record.line).expect("written from a usize"),
                    usize::try_from(record.indent).expect("written from a usize"),
                );
            }
            // A clause compiled code opened, which `pass_of` took only from
            // an `Op::Clause` or `Op::CallingClause` and the chunk's table.
            pc => {
                let op = u32::try_from(pc)
                    .ok()
                    .and_then(|pc| self.chunk.ops_in(pc, pc + 1))
                    .and_then(<[Op]>::first);
                if let Some(&(Op::Clause { index, .. } | Op::CallingClause { index, .. })) = op {
                    self.interp
                        .enter_steady_clause(self.code, self.chunk, usize::cast_from(index));
                } else {
                    debug_assert!(
                        false,
                        "compiled code opened a clause at {pc}, which no clause op is"
                    );
                }
            }
        }
    }

    fn leave(&mut self, native: &mut Native) {
        native.jump_to = u64::from(self.jump_to);
        native.countdown = u64::from(self.interp.clause_countdown);
        native.steady = u64::from(self.steady());
        let mode = self.interp.trace_mode();
        let interp = &*self.interp;
        let activation = interp.activation();
        let settings = &activation.settings;
        let digits = settings.digits();
        let fuzz = settings.fuzz();
        native.small_int_bound = crate::value::small_int_bound(digits);
        native.quick_values = u64::from(fuzz == 0 && !mode.results);
        let traced = interp.traced_mode();
        native.parse_traced = u64::from(traced.results || traced.intermediates);
        native.intermediates = u64::from(interp.tracing_intermediates());
        // `Op::Load`'s and `Op::Store`'s fast paths reach the slot only for a
        // frame no `EXPOSE` redirects, and a store only while `TRACE` shows no
        // results; the window is offered only where both hold.
        let frame = activation.frame;
        let exposed = activation.exposed.is_some();
        let window = if !exposed && !mode.results {
            self.interp.roots.top_window(frame)
        } else {
            None
        };
        // Kept as raw parts and not as the slice: the interpreter writes these
        // slots through `RootSet` while compiled code is suspended in a call,
        // and its `Vec` may move them then, so no reference may outlive this
        // call. Generated code reads the parts only between calls, and this
        // runs after every one.
        (native.slots, native.slot_count) = match window {
            Some(window) => (window.as_mut_ptr(), u64::cast_from(window.len())),
            None => (std::ptr::null_mut(), 0),
        };
        // Retiring decides speed, not meaning: `--cfg jit_eager` keeps every
        // loop compiled.
        if !cfg!(jit_eager)
            && !self.retire
            && native.passes >= RETIRE_AFTER
            && self.hosted > native.passes * self.budget
        {
            self.retire = true;
        }
        if self.retire || native.steady == 0 {
            // Every opening and boundary goes through the host: a retired
            // loop leaves there, and an unsteady one is the host's to step.
            if self.retire {
                native.steady = 0;
            }
            for record in &mut native.loops {
                record.ready = 0;
            }
            for state in &mut self.loop_state {
                state.key = None;
            }
            return;
        }
        // The record worked out is the innermost running loop's, the only one
        // whose boundary generated code can reach before the host is called
        // again. A loop that left for an inner one and is innermost again
        // has the state it had: its record stands. A pass that holds no inner
        // loop has only its own record, and its loop is the innermost
        // whenever the host is called.
        let key = (digits, fuzz, mode);
        if self.loops.len() == 1 {
            self.refresh_loop(native, 0, key);
        } else {
            let top = self
                .interp
                .activity
                .flat_top
                .as_ref()
                .map(|flat| flat.do_index);
            if let Some(k) = top.and_then(|top| {
                self.loops
                    .iter()
                    .position(|&index| usize::cast_from(index) == top)
            }) {
                self.refresh_loop(native, k, key);
            }
        }
    }

    fn release(&mut self) -> u32 {
        if !self.interp.activity.pending_traps.is_empty() || self.interp.clause_exits {
            return CONTINUE;
        }
        // The region's last op may have closed the clause already.
        let Some(open) = self.open.take() else {
            return CONTINUE;
        };
        self.interp.finish_plain_clause(open.entry);
        FAST
    }

    fn push_arg(&mut self, src: u16) {
        self.interp.push_call_arg(self.registers, src);
    }

    fn window_holds(&mut self, native: &Native) -> bool {
        let frame = self.interp.activation().frame;
        match self.interp.roots.top_window(frame) {
            Some(window) => {
                native.slots.is_null()
                    || (window.as_mut_ptr() == native.slots
                        && u64::cast_from(window.len()) == native.slot_count)
            }
            None => native.slots.is_null(),
        }
    }

    fn adopt(&mut self, pc: u32) -> u32 {
        let Some(&(Op::Clause { index, end } | Op::CallingClause { index, end })) =
            self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        else {
            return self.stop(JitExit::Fail(
                Loud::op_not_driven("a compiled clause").into(),
            ));
        };
        let entry = self.interp.adopt_stepped_clause();
        self.open = Some(Open {
            pc,
            index: usize::cast_from(index),
            end,
            entry,
        });
        CONTINUE
    }
}

impl Driven<'_, '_> {
    /// Whether compiled code may open a clause itself.
    fn steady(&self) -> bool {
        self.interp.steady(self.chunk, self.source)
    }
}

impl Driven<'_, '_> {
    /// [`Host::leave`]'s quick pass for loop record `k`, under the settings
    /// `key`: worked out afresh where it was asked for or `key` moved, else
    /// left as it stands.
    #[inline(always)]
    fn refresh_loop(
        &mut self,
        native: &mut Native,
        k: usize,
        key: (u64, u64, crate::trace::TraceMode),
    ) {
        let record = &mut native.loops[k];
        let state = &mut self.loop_state[k];
        // **What the quick pass rests on that a call can change**: `DIGITS`
        // and `FUZZ`, which only this activation's own instructions set, and
        // the trace setting, which a `TRACE()` call also sets. The loop's own
        // state changes only at a pass boundary the host takes, which asks
        // again; the control variable is read from its slot on every pass.
        if !std::mem::take(&mut state.ask) && state.key == Some(key) {
            if record.kind == layout::LOOP_CONTROLLED && record.slot >= native.slot_count {
                record.ready = 0;
            }
            return;
        }
        record.ready = 0;
        state.key = None;
        // A loop whose boundary generated code never takes needs no record.
        let Some(compiled) = self.tests.get(k).copied().flatten() else {
            return;
        };
        if let Some(quick) = self.interp.quick_pass(usize::cast_from(self.loops[k])) {
            // Both read off the loop's own instruction.
            debug_assert_eq!(
                compiled, quick.test,
                "loop record {k}'s quick pass is not what its code was compiled for"
            );
            match quick.kind {
                QuickKind::Controlled {
                    slot,
                    step,
                    to,
                    for_remaining,
                } if u64::cast_from(slot) < native.slot_count => {
                    record.ready = 1;
                    record.kind = layout::LOOP_CONTROLLED;
                    record.slot = u64::cast_from(slot);
                    record.step = step;
                    record.to = to;
                    record.for_remaining = for_remaining.unwrap_or(0);
                }
                QuickKind::Controlled { .. } => {}
                QuickKind::Count { remaining } => {
                    record.ready = 1;
                    record.kind = layout::LOOP_COUNT;
                    record.value = i64::try_from(remaining).unwrap_or(i64::MAX);
                }
                QuickKind::Forever => {
                    record.ready = 1;
                    record.kind = layout::LOOP_FOREVER;
                }
            }
            record.line = u64::cast_from(quick.line);
            record.indent = u64::cast_from(quick.open_indent);
            record.end = u64::cast_from(quick.end_index);
            if record.ready != 0 {
                state.key = Some(key);
            }
        }
    }
}

impl Driven<'_, '_> {
    /// An inner loop's `Op::LoopNext` at `pc`: the header clause counted, the
    /// next pass stepped, and where it goes on, as the driver's arm.
    fn inner_next(&mut self, pc: u32) -> u32 {
        #[cfg(test)]
        HOST_BOUNDARIES.with(|taken| taken.set(taken.get() + 1));
        // The inner loop's own state moves here, so its record is asked again.
        if let Some(&Op::LoopNext { index }) = self.chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        {
            // As the driver's arm asserts: every way out of an inner loop
            // other than its own boundary leaves compiled code, so the loop
            // innermost here is the one this op ends a pass of.
            debug_assert_eq!(
                self.interp
                    .activity
                    .flat_top
                    .as_ref()
                    .map(|flat| flat.do_index),
                Some(usize::cast_from(index)),
                "an inner LoopNext ended a pass of a loop other than the one it names"
            );
            if let Some(k) = self
                .loops
                .iter()
                .position(|&loop_index| loop_index == index)
            {
                self.loop_state[k].ask = true;
            }
        }
        let counted = match self.interp.count_clause_against_deadline(true) {
            Ok(counted) => counted,
            Err(Failure::Slice) => return self.stop(JitExit::Slice(pc)),
            Err(failure) => return self.stop(JitExit::Fail(failure)),
        };
        let target = match self.interp.flat_loop_step_top(
            self.code,
            self.source,
            self.chunk,
            self.registers,
            Flow::Next,
            |_| Ok(counted),
        ) {
            Ok(FlatStep::Body(at)) => at,
            Ok(FlatStep::Done(flow)) => {
                self.interp.activity.frames.pop();
                return self.settle_inner(flow, pc);
            }
            Err(failure) => return self.stop(JitExit::Fail(failure)),
        };
        self.go_on(target, pc)
    }

    /// Where an inner loop that answered `flow` at `pc`, its frame already
    /// closed, goes on, as the driver settles it.
    fn settle_inner(&mut self, flow: Flow, pc: u32) -> u32 {
        let (base, start, end) = self.range;
        match self.interp.settle(
            self.code,
            self.chunk,
            self.registers,
            base,
            flow,
            pc,
            start,
            end,
            self.source,
        ) {
            Ok(Settled::At(target)) => self.go_on(target, pc),
            Ok(Settled::Escaped(flow)) => self.stop(JitExit::Escaped(flow)),
            Err(failure) => self.stop(JitExit::Fail(failure)),
        }
    }

    /// Compiled code going on at `target` from the op at `pc`: the next op,
    /// a label of the pass, or the driver at any other op.
    fn go_on(&mut self, target: u32, pc: u32) -> u32 {
        if target == pc + 1 {
            return CONTINUE;
        }
        self.jump_to = target;
        self.exit = Some(JitExit::At(target));
        JUMP
    }

    /// A loop's header test region at `pc`, opened as the driver's
    /// `Op::LoopTest` arm opens it: counted, its clause entered, and its
    /// condition's ops left to run in it. A loop that ends here instead is
    /// settled, an `inner` one's here, the compiled loop's by the driver.
    fn test_open(&mut self, pc: u32, inner: bool) -> u32 {
        if self.retire {
            return self.retired(pc);
        }
        // As for `Host::open`: the driver's, before the clause is counted.
        let sink = self.interp.chunk_trace();
        if self.chunk.trace().clause_echoes() != sink.clause_echoes() || sink.debugging() {
            return self.stop(JitExit::At(pc));
        }
        match self
            .interp
            .loop_test_entry(self.code, self.chunk, self.source, pc)
        {
            Ok(TestEntry::Region(parked)) => {
                self.open = Some(Open {
                    pc,
                    index: parked.index,
                    end: parked.end,
                    entry: parked.entry,
                });
                CONTINUE
            }
            Ok(TestEntry::Done(flow)) => {
                self.interp.activity.frames.pop();
                if inner {
                    self.settle_inner(flow, pc)
                } else {
                    self.stop(JitExit::Flow(flow, pc))
                }
            }
            Ok(TestEntry::Slice) => self.stop(JitExit::Slice(pc)),
            Err(failure) => self.stop(JitExit::Fail(failure)),
        }
    }

    /// The op at `pc`, run by `Interp::region_ops` itself.
    #[inline(always)]
    fn general(&mut self, pc: u32) -> u32 {
        self.general_to(pc, pc + 1, false)
    }

    /// The ops of `[pc, to)` of the open clause, run by `Interp::region_ops` in one
    /// region, as the driver runs a clause's. With `settles`, a `Flow` the
    /// clause answers is settled here rather than by the driver: an inner
    /// loop's test that ended it.
    #[inline(never)]
    fn general_to(&mut self, pc: u32, to: u32, settles: bool) -> u32 {
        let Some(open) = &self.open else {
            return self.stop(JitExit::Fail(
                Loud::op_not_driven("an op with no clause").into(),
            ));
        };
        let index: usize = open.index;
        let end: u32 = open.end;
        let code = self.code;
        let chunk = self.chunk;
        let registers = self.registers;
        let source = self.source;
        let stale = false;
        let Some(ops) = chunk.ops_in(pc, to) else {
            return self.stop(JitExit::Fail(Loud::chunk_map_too_short().into()));
        };
        let interp = &mut *self.interp;
        let ran: Result<RegionEnd, Failure> = 'cold: {
            let next: u32 = 'region: {
                let mut header: Option<LoopHeaderValues> = None;
                let park: Park = 'park: {
                    match interp.region_ops(
                        code,
                        chunk,
                        registers,
                        source,
                        index,
                        stale,
                        &mut header,
                        end,
                        ops,
                        true,
                    ) {
                        RegionExit::Done => return CONTINUE,
                        RegionExit::Next(next) => break 'region next,
                        RegionExit::Cold(ran) => break 'cold ran,
                        RegionExit::Park(park) => break 'park park,
                    }
                };
                let Some(open) = self.open.take() else {
                    break 'cold Err(Loud::op_not_driven("a park with no clause").into());
                };
                return self.stop(JitExit::Parked {
                    park,
                    entry: open.entry,
                    clause_pc: open.pc,
                    end: open.end,
                    index: open.index,
                });
            };
            Ok(RegionEnd::At(next))
        };
        // A jump taken, for a condition that did not hold or a `WHEN CASE`
        // value that matched: the region left for the jump's target, which the
        // driver's hot exit closes plainly when nothing is queued at the
        // boundary.
        if let Ok(RegionEnd::At(next)) = ran
            && let Some(&(Op::ConditionJump { target, .. } | Op::JumpUnless { target, .. })) =
                ops.first()
            && next == target
            && self.interp.activity.pending_traps.is_empty()
            && !self.interp.clause_exits
            && let Some(open) = self.open.take()
        {
            self.interp.finish_plain_clause(open.entry);
            return BRANCH;
        }
        // The region's last op answering `Flow::Next` is the clause done, which
        // the driver settles at `end`: the op after this one, where compiled
        // code carries on.
        // So is a region that ended at the clause's own end, as a block's
        // start does.
        let in_place = to == end
            && (matches!(ran, Ok(RegionEnd::Flowed(Flow::Next)))
                || matches!(ran, Ok(RegionEnd::At(next)) if next == end));
        self.leave_from(ran, in_place, settles)
    }
}

// Test-only instrumentation: how many times compiled passes have run on this
// thread.
#[cfg(test)]
thread_local! {
    static COMPILED_RUNS: Cell<usize> = const { Cell::new(0) };
    static COMPILED_RESUMES: Cell<usize> = const { Cell::new(0) };
    // Report a missing register frame once, without disturbing the driver's roots.
    static REJECT_NEXT_FRAME: Cell<bool> = const { Cell::new(false) };
    static QUIET_CALLS: Cell<usize> = const { Cell::new(0) };
    static QUIET_COMPOUNDS: Cell<usize> = const { Cell::new(0) };
    static HANDED_BACK: Cell<usize> = const { Cell::new(0) };
    static HOST_BOUNDARIES: Cell<usize> = const { Cell::new(0) };
    static HOST_PARSE_GUARDS: Cell<usize> = const { Cell::new(0) };
    static RETIREMENTS: Cell<usize> = const { Cell::new(0) };
    static COMPILED_LINES: RefCell<std::collections::BTreeSet<u32>> =
        const { RefCell::new(std::collections::BTreeSet::new()) };
}

/// The source lines of the `DO`s whose compiled passes have run on this
/// thread.
#[cfg(test)]
fn compiled_lines() -> Vec<u32> {
    COMPILED_LINES.with(|lines| lines.borrow().iter().copied().collect())
}

#[cfg(test)]
fn compiled_runs() -> usize {
    COMPILED_RUNS.with(Cell::get)
}

#[cfg(test)]
fn reset_compiled_runs() {
    COMPILED_RUNS.with(|runs| runs.set(0));
    COMPILED_RESUMES.with(|runs| runs.set(0));
    QUIET_CALLS.with(|calls| calls.set(0));
    QUIET_COMPOUNDS.with(|accesses| accesses.set(0));
    HANDED_BACK.with(|handed| handed.set(0));
    HOST_BOUNDARIES.with(|taken| taken.set(0));
    HOST_PARSE_GUARDS.with(|guards| guards.set(0));
    RETIREMENTS.with(|retired| retired.set(0));
    COMPILED_LINES.with(|lines| lines.borrow_mut().clear());
}

/// How many pass boundaries of compiled loops, theirs or an inner loop's,
/// the host has taken on this thread.
#[cfg(test)]
fn host_boundaries() -> usize {
    HOST_BOUNDARIES.with(Cell::get)
}

/// How many compiled loops have been retired on this thread.
#[cfg(test)]
fn retirements() -> usize {
    RETIREMENTS.with(Cell::get)
}

/// How many regions that ended at their clause's end the host has closed in
/// place, for compiled code to carry on, on this thread.
#[cfg(test)]
fn handed_back() -> usize {
    HANDED_BACK.with(Cell::get)
}

/// How many compound reads and writes `Host::quiet_compound` has made on
/// this thread.
#[cfg(test)]
fn quiet_compounds() -> usize {
    QUIET_COMPOUNDS.with(Cell::get)
}

/// How many builtin calls `Host::quiet_builtin` has run on this thread.
#[cfg(test)]
fn quiet_calls() -> usize {
    QUIET_CALLS.with(Cell::get)
}

#[cfg(test)]
mod tests;

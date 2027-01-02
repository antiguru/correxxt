//! The driver: what runs a compiled [`Chunk`] for the activation on top of
//! the stack.

use correxxt_cast::CastFrom;
use std::rc::Rc;

use correxxt_core::{FrameId, ObjRef, ParkedFrame, RegFrame};
use correxxt_parse::{
    Call, ExprId, Handlers, Instruction, InstructionKind, NodeKind, ProgramSource, SymbolId,
};

use super::{Chunk, ConditionKeyword, ConditionOps, Op, SendForm};
use crate::activation::body_of;
use crate::clause::{ClauseOutcome, ClauseValue};
use crate::eval::{SymbolRead, call_target_name};
use crate::loaded::LoadedProgram;
use crate::plan::Plan;
use crate::run::interpret::Pause;
use crate::run::{
    Absorbed, ConditionTrace, Ended, Flow, LoopHeaderValues, QueueKeyword, Resolved, ReturnKeyword,
    SelectEscape, SelectResume, SiteCall, SiteKeep, Started, SteppedClause, absorb,
    clause_run_last, escape_finds_no_target, otherwise_range, otherwise_resume, select_escape,
    select_parts, when_resume, when_targets,
};
use crate::scheduler::{ExecOutcome, Scheduler};
use crate::{Code, Failure, Interp, Loud, Raised};

#[cfg(test)]
use super::counters::{
    arith_hint_skips, call_site_hits, clause_op_entries, condition_runs, const_builds,
    count_arith_hint_skip, count_call_site_hit, count_clause_op_entry, count_condition_run,
    count_const_build, count_exec_split, count_load_constant_build, count_loop_test,
    count_run_chunk_entry, count_stackless_entry, count_trace_op_echo, count_value_region_run,
    exec_splits, forget_value_regions, frame_floor_high_water, load_constant_builds, loop_tests,
    record_frame_floor, record_value_region_end, run_chunk_entries, stackless_entries,
    trace_op_echoes, value_region_ends, value_region_runs,
};
#[cfg(test)]
pub(crate) use super::counters::{
    cold_parts, count_cold_part, counting, resume_counters, suspend_counters,
};

/// What a body that runs off its own end answers.
const END_OF_BODY: Ended = Ended::Exited(None);

/// The grant position of an [`Interp::ops_loop`] with no clause to grant the
/// first-instruction permission to.
const NO_GRANT: u32 = u32::MAX;

/// The code one level of [`Interp::drive`] runs, owned so that a parked level
/// keeps it.
pub(crate) enum Level {
    /// The body of an activation.
    Body(BodyLevel),
    /// The text of an `INTERPRET`, or a line typed at an interactive pause,
    /// on the activation of the clause it belongs to.
    Text(Box<crate::run::Text>),
}

/// One activation's compiled body.
#[derive(Clone)]
pub(crate) struct BodyLevel {
    pub(crate) program: Rc<LoadedProgram>,
    pub(crate) plan: Rc<Plan>,
    pub(crate) chunk: Rc<Chunk>,
    pub(crate) selector: Option<usize>,
}

/// Where [`Interp::drive_from`] starts.
pub(crate) enum DriveStart {
    /// A body, from its activation's own `pc`.
    Level(Level),
    /// The level a park left at `floor`, with what the parked send answered.
    Woken {
        floor: usize,
        sent: Result<Option<ObjRef>, Failure>,
    },
    /// The level a slice left at `floor`, from the clause at op `at`.
    Sliced { floor: usize, at: u32 },
}

/// How [`Interp::drive_from`] stopped.
pub(crate) enum Driven {
    Ended(Ended),
    /// The text it started from ended with this `Flow`.
    Text(Flow),
    /// A primitive method parked the activity, whose levels down to this floor
    /// are parked on it.
    Parked(usize),
    /// The activity's slice ended before the clause at op `at` began, with
    /// its levels down to `floor` parked.
    Sliced {
        floor: usize,
        at: u32,
    },
}

/// A level [`Interp::drive`] left for a callee: its body, its register frame
/// and temps, and the floor of the constructs it has open.
pub(crate) struct ParkedLevel {
    /// `None` for a level whose callee runs the same body from the same
    /// chunk, and so holds it.
    level: Option<Level>,
    registers: ParkedFrame,
    temps: FrameId,
    base: usize,
}

/// The replying level a `REPLY`'s continuation resumes, its registers rooted
/// as parked values until the continuation first runs: a pending
/// continuation opens no arena block.
pub(crate) struct RepliedLevel {
    level: BodyLevel,
    registers: correxxt_core::Parked,
    temps: FrameId,
}

/// A clause region stopped at a call op whose callee has yet to run.
pub(crate) struct ParkedCall {
    /// The region's own `Op::Clause`.
    clause_pc: u32,
    /// The op after the call, where the region resumes.
    at: u32,
    /// One past the region's last op.
    end: u32,
    index: usize,
    entry: SteppedClause,
    stale: bool,
    debugging: bool,
    /// A `DO`/`LOOP` header's values the region had accumulated.
    header: Option<Box<LoopHeaderValues>>,
    deliver: Deliver,
    #[cfg(feature = "jit")]
    jit: Option<jit_host::JitResume>,
}

/// Where a parked call's answer goes.
#[derive(Clone, Copy)]
enum Deliver {
    /// A function call's value, into this register.
    Register(u16),
    /// A `CALL`'s `RESULT`, settled at this indent, and the `Flow` that ends
    /// its clause.
    Flow(usize),
    /// Where the [`Op::Send`] in front of the resume point says.
    Send,
    /// Nowhere: the [`Op::Exec`] in front of the resume point runs its
    /// instruction again.
    Exec,
    /// A `FORWARD`'s answer, as the forwarding activation's `RETURN`.
    ForwardReturn,
    /// A `FORWARD CONTINUE`'s answer, as `RESULT`, its `>>>` line traced at
    /// the clause's value indent, which resuming the clause restores.
    ForwardContinue,
    /// An `INTERPRET`'s text, whose `Flow` ends its clause.
    Text,
}

/// What [`Interp::loop_test_entry`] made of a loop's header test region.
enum TestEntry {
    /// The region, opened, to run from the op after its `Op::LoopTest`.
    Region(ParkedCall),
    /// The header ended the loop before its condition was needed.
    Done(Flow),
    /// The slice ended at the region, which runs afresh from its opening op.
    Slice,
}

/// What [`Interp::exec_suspends`] makes of an [`Op::Exec`] outcome other
/// than `Done`.
enum Suspended {
    /// The region's answer.
    Region(Result<RegionEnd, Failure>),
    /// The region parks at the op and resumes through [`Deliver::Exec`].
    Parked,
    /// The region parks at the op and resumes through
    /// [`Deliver::ForwardReturn`].
    ForwardReturn,
    /// The region parks at the op and resumes through
    /// [`Deliver::ForwardContinue`].
    ForwardContinue,
    /// The region parks at the op for its `INTERPRET`'s text and resumes
    /// through [`Deliver::Text`].
    Text,
    /// A `GUARD`'s `WHEN` is to be tested: the region goes on to the
    /// condition's ops behind the op.
    Proceed,
}

/// Where [`Interp::drive`] goes on with the level it holds.
#[derive(Clone, Copy)]
enum Next {
    /// The body, at its activation's own `pc`.
    Body,
    /// The body, from this op, past the granting instance.
    At(u32),
    /// The call it parked, whose callee has ended.
    Resume,
    /// The send it parked, whose activity has woken.
    Woken,
    /// The body, from the clause at this op, which a slice left unopened.
    Sliced(u32),
}

/// Why [`Interp::drive`] let go of the body it holds.
enum Left {
    /// A call op's callee runs this other one.
    Entered(Level),
    /// The callee ended, and its caller runs this one.
    Resumed(Level),
    /// A primitive method parked the activity.
    Parked,
    /// The activity's slice ended before the clause at this op.
    Sliced(u32),
    /// The text it runs ended.
    Text(Result<Flow, Failure>),
}

/// Where the level of a text goes on after a pass of [`Interp::ops_loop`]
/// ended.
enum TextStep {
    /// At this op, a CATCH or FINALLY clause's.
    At(u32),
    /// Nowhere: this is what the text answers.
    Ended(Result<Flow, Failure>),
}

/// How a pass of [`Interp::ops_loop`] ended.
enum Exit {
    /// A `Flow` the range does not absorb.
    Flow(Flow),
    /// The rest of the range, from this op, for the instance that never asks
    /// for the permission.
    At(u32),
    /// A call op parked its clause region on
    /// [`Activity::parked_calls`](crate::activity::Activity).
    Parked,
    /// The activity's slice ended before the clause at this op began.
    Slice(u32),
}

/// What a call op that entered its callee leaves its region to park.
struct Park {
    /// The op after the call.
    at: u32,
    header: Option<Box<LoopHeaderValues>>,
    deliver: Deliver,
}

/// One construct the driver has open: a `SELECT` branch that is running, and
/// everything an escaping `Flow` needs in order to leave it.
pub(crate) struct SelectFrame {
    /// The `SELECT` instruction this branch belongs to.
    select: usize,
    /// `SELECT LABEL name`'s own label.
    label: Option<SymbolId>,
    /// That `SELECT`'s own `OTHERWISE` marker, for [`select_escape`].
    otherwise: Option<usize>,
    /// The branch's own instruction range, which an escaping `Flow` is
    /// absorbed against here.
    start: usize,
    end: usize,
    /// Where `leave_select` resumes this branch, which is two answers rather
    /// than one ([`SelectResume`]).
    resume: SelectResume,
    /// The `SELECT`'s own `END`, as the node records it, for
    /// [`Interp::leave_otherwise`] to build the same answer from.
    select_end: Option<usize>,
    /// One past the branch's last op. **Reaching it is the branch running off
    /// its own end**, and it is an op position rather than an instruction one
    /// because that is the space the counter walks.
    op_end: u32,
    /// Which branch this is, which decides how it is left.
    branch: Branch,
}

/// One construct this level has open: a `SELECT`'s branch, or a
/// flattened `DO`/`LOOP`.
pub(crate) struct Frame {
    /// One past this frame's last op, which reaching means the frame's own
    /// range ran out.
    op_end: u32,
    /// The instruction range an escaping `Flow` is absorbed against.
    start: usize,
    end: usize,
    kind: FrameKind,
}

pub(crate) enum FrameKind {
    Select(SelectFrame),
    /// Boxed so that the stack's element stays near a `SelectFrame`'s width:
    /// a loop's state holds the header's `Number`s and is several times that.
    /// The state is on `Activity::flat_loops`, innermost last, which is the same
    /// order this stack is in -- so the loop a frame belongs to is that stack's
    /// top when the frame is the innermost one, and no index is needed.
    Loop,
    /// A labelled `DO` block, which only a `LEAVE` naming its label or one
    /// passing through leaves other than by running off its `END`.
    Block(BlockFrame),
    /// The guard of a block with CATCH clauses, under the block's own frame.
    Guard(catch::GuardFrame),
}

/// The frames the op driver has open on one activity, innermost last, with
/// how many of them are guards, so that a `RETURN`, `EXIT` or `SIGNAL` and
/// a raised condition learn that no CATCH or FINALLY clause is open without a
/// walk over every level's frames.
#[derive(Default)]
pub(crate) struct Frames {
    stack: Vec<Frame>,
    guards: usize,
}

impl Frames {
    fn counted(frame: &Frame) -> usize {
        usize::from(matches!(frame.kind, FrameKind::Guard(_)))
    }

    /// Pushes `frame`. A guard is one of the running activation, so the
    /// guards are in the order of their activations, outermost first.
    pub(crate) fn push(&mut self, frame: Frame) {
        debug_assert!(
            match &frame.kind {
                FrameKind::Guard(pushed) => self
                    .stack
                    .iter()
                    .rev()
                    .find_map(|open| match &open.kind {
                        FrameKind::Guard(guard) => Some(guard.activation <= pushed.activation),
                        _ => None,
                    })
                    .unwrap_or(true),
                _ => true,
            },
            "the guards are in the order of their activations"
        );
        self.guards += Self::counted(&frame);
        self.stack.push(frame);
    }

    pub(crate) fn pop(&mut self) -> Option<Frame> {
        let frame = self.stack.pop()?;
        self.guards -= Self::counted(&frame);
        Some(frame)
    }

    pub(crate) fn pop_if(&mut self, pred: impl FnOnce(&mut Frame) -> bool) -> Option<Frame> {
        let frame = self.stack.pop_if(pred)?;
        self.guards -= Self::counted(&frame);
        Some(frame)
    }

    /// The frames from `at` on, which this stack no longer holds.
    pub(crate) fn split_off(&mut self, at: usize) -> Frames {
        let stack = self.stack.split_off(at);
        let guards = stack.iter().map(Self::counted).sum();
        self.guards -= guards;
        Frames { stack, guards }
    }

    /// Whether any frame is a guard.
    pub(crate) fn guards_open(&self) -> bool {
        debug_assert_eq!(
            self.guards,
            self.stack.iter().map(Self::counted).sum::<usize>(),
            "the guard count matches the frames"
        );
        self.guards != 0
    }
}

impl std::ops::Deref for Frames {
    type Target = [Frame];

    fn deref(&self) -> &[Frame] {
        &self.stack
    }
}

impl std::ops::DerefMut for Frames {
    fn deref_mut(&mut self) -> &mut [Frame] {
        &mut self.stack
    }
}

/// What an open labelled block needs to answer an escaping `Flow`.
pub(crate) struct BlockFrame {
    label: Option<SymbolId>,
    /// The instruction after the block's `END`, where a `LEAVE` naming the
    /// label resumes.
    resume: usize,
}

impl Frame {
    fn select(frame: SelectFrame) -> Self {
        Frame {
            op_end: frame.op_end,
            start: frame.start,
            end: frame.end,
            kind: FrameKind::Select(frame),
        }
    }

    /// The frame over the labelled block at `index` whose `END` is
    /// `end_index`, which the op in front of `body_end` closes: that `END`,
    /// or the block's first CATCH or FINALLY clause.
    fn block(
        chunk: &Chunk,
        index: usize,
        body_end: usize,
        end_index: usize,
        label: Option<SymbolId>,
    ) -> Result<Self, Failure> {
        Ok(Frame {
            op_end: op_at(chunk, body_end)?,
            start: index + 1,
            end: body_end,
            kind: FrameKind::Block(BlockFrame {
                label,
                resume: end_index + 1,
            }),
        })
    }

    fn loop_pass(body_start: usize, end_index: usize) -> Self {
        Frame {
            op_end: u32::MAX,
            start: body_start,
            end: end_index,
            kind: FrameKind::Loop,
        }
    }
}

/// Which of a `SELECT`'s two kinds of branch a [`SelectFrame`] is open over.
enum Branch {
    /// A matched listed `WHEN`'s branch.
    When,
    /// The `OTHERWISE` branch.
    Otherwise,
}

/// Where a `Flow` leaves the counter, once every open frame and the range
/// itself have had their say.
enum Settled {
    /// Continue at this op.
    At(u32),
    /// Nothing absorbed it: it is the whole range's answer.
    Escaped(Flow),
}

/// What a promoted clause's own ops answered: where they left the program
/// counter, or the `Flow` a construct they resolved produced.
enum RegionEnd {
    /// Continue at this op.
    At(u32),
    /// The construct this clause resolves inside itself answered this `Flow`,
    /// which the enclosing range settles.
    Flowed(Flow),
    /// A value region ended at its [`Op::Answer`] with
    /// its value in this register, which only [`Interp::run_value`] reads:
    /// anywhere else it is an op the driver has no arm for.
    Answered(u16),
}

impl ClauseValue for RegionEnd {
    fn rooted(&self) -> Option<ObjRef> {
        match self {
            RegionEnd::At(_) => None,
            RegionEnd::Flowed(flow) => flow.rooted(),
            // The value is in a register of the frame, which roots it.
            RegionEnd::Answered(_) => None,
        }
    }
}

/// The name [`Loud::op_not_driven`] reports for an op the driver's own loop
/// has no arm for.
#[cold]
fn undriven_op_name(op: &Op) -> &'static str {
    match op {
        Op::TraceKeyword { .. } => "TraceKeyword",
        Op::LoopHeaderValue { .. } => "LoopHeaderValue",
        Op::LoopRun { .. } => "LoopRun",
        Op::LoopNext { .. } => "LoopNext",
        Op::LoopTest { .. } => "LoopTest",
        Op::SelectCase { .. } => "SelectCase",
        Op::LoopTested { .. } => "LoopTested",
        Op::Clause { .. } => "Clause",
        Op::CallingClause { .. } => "CallingClause",
        Op::TraceClause { .. } => "TraceClause",
        Op::PushArg { .. } => "PushArg",
        Op::CommandOpen { .. } => "CommandOpen",
        Op::Redirect { .. } => "Redirect",
        Op::TargetArgument { .. } => "TargetArgument",
        Op::AssignTarget { .. } => "AssignTarget",
        Op::TraceArgument { .. } => "TraceArgument",
        Op::CallArgs { .. } => "CallArgs",
        Op::TraceFunction { .. } => "TraceFunction",
        Op::CaseTest { .. } => "CaseTest",
        Op::EndBranch => "EndBranch",
        Op::EndWhen => "EndWhen",
        Op::EnterWhen { .. } => "EnterWhen",
        Op::EnterOtherwise { .. } => "EnterOtherwise",
        Op::GuardEnter { .. } => "GuardEnter",
        Op::Const { .. } => "Const",
        Op::LoadConstant { .. } => "LoadConstant",
        Op::TraceLiteral { .. } => "TraceLiteral",
        Op::Load { .. } => "Load",
        Op::TraceRead { .. } => "TraceRead",
        Op::Arith { .. } => "Arith",
        Op::Binary { .. } => "Binary",
        Op::TraceOperator { .. } => "TraceOperator",
        Op::Prefix { .. } => "Prefix",
        Op::TracePrefix { .. } => "TracePrefix",
        Op::Store { .. } => "Store",
        Op::Say { .. } => "Say",
        Op::Signal { .. } => "Signal",
        Op::UseArg(..) => "UseArg",
        Op::ParseBegin { .. } => "ParseBegin",
        Op::ParseStore { .. } => "ParseStore",
        Op::ParseRun { .. } => "ParseRun",
        Op::Return { .. } => "Return",
        Op::Queue { .. } => "Queue",
        Op::CallNamed { .. } => "CallNamed",
        Op::CallTarget { .. } => "CallTarget",
        Op::CallDynamic { .. } => "CallDynamic",
        Op::Expose { .. } => "Expose",
        Op::Exec { .. } => "Exec",
        Op::Escape { .. } => "Escape",
        Op::Exhausted { .. } => "Exhausted",
        Op::Jump { .. } => "Jump",
        Op::JumpUnless { .. } => "JumpUnless",
        Op::ConditionJump { .. } => "ConditionJump",
        Op::Send { .. } => "Send",
        Op::SendWith { .. } => "SendWith",
        Op::SendScope { .. } => "SendScope",
        Op::ExecValue { .. } => "ExecValue",
        Op::ExecWith { .. } => "ExecWith",
        Op::ReplyCheck { .. } => "ReplyCheck",
        Op::RaisePart { .. } => "RaisePart",
        Op::ForwardPart { .. } => "ForwardPart",
        Op::Reference { .. } => "Reference",
        Op::ClassAt { .. } => "ClassAt",
        Op::List { .. } => "List",
        Op::Answer { .. } => "Answer",
        Op::ListDecide { .. } => "ListDecide",
        Op::GuardTest { .. } => "GuardTest",
    }
}

/// What [`Interp::leave_ended_select_branch`] found.
enum BranchEnd {
    /// No frame ended here.
    None,
    /// A frame ended and the driver resumes at this op.
    At(u32),
    /// A frame ended and its `Flow` escaped the range being driven.
    Escaped(Flow),
}

/// How [`Interp::region_ops`] left its region.
enum RegionExit {
    /// Every op ran: the region ends where its clause does.
    Done,
    /// An op sent the counter to this op.
    Next(u32),
    /// A `Flow` the enclosing range settles, or a failure.
    Cold(Result<RegionEnd, Failure>),
    /// An op parked: a call entered its callee, or an instruction parked or
    /// forwarded.
    Park(Park),
}

impl Interp {
    /// Runs the ops of one clause region, `ops`, from `from`, as `Op::Clause`'s
    /// arm does, and answers how the region left as a [`RegionExit`]. The
    /// region parks only where `top` holds. `header` holds a `DO`/`LOOP`
    /// header's values across the region.
    ///
    /// Always inlined, so that each caller gets the whole dispatch in its own
    /// frame.
    ///
    /// The `'cold`, `'region` and `'park` blocks are kept on purpose. Measure a
    /// change to the method's shape.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the region's state, which the callers hold as locals"
    )]
    fn region_ops<'c>(
        &mut self,
        code: &Code<'_>,
        chunk: &'c Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        index: usize,
        stale: bool,
        header: &mut Option<LoopHeaderValues>,
        end: u32,
        ops: &'c [Op],
        top: bool,
    ) -> RegionExit {
        let ran: Result<RegionEnd, Failure> = 'cold: {
            // The clause the region is of, read by the ops that need more of
            // it than its index: an ordinary one runs without.
            macro_rules! region_clause {
                () => {
                    match code.body.instructions.get(index) {
                        Some(clause) => clause,
                        None => break 'cold Err(Loud::chunk_map_too_short().into()),
                    }
                };
            }
            // What a debug assertion reads of it.
            macro_rules! region_kind {
                () => {
                    &code.body.instructions[index].kind
                };
            }
            // Asserts, in debug, that the op naming instruction `$at` names
            // the region's own clause: a macro for the `index` it reads, which
            // most arms shadow.
            macro_rules! debug_assert_names_the_clause {
                ($at:expr, $op:literal) => {
                    debug_assert_names_the_clause($at, index, $op)
                };
            }
            let next: u32 = 'region: {
                let park: Park = 'park: {
                    let mut remaining = ops.iter();
                    'region_loop: while let Some(region_op) = remaining.next() {
                        #[cfg(feature = "ir-view")]
                        if self.stepping() {
                            self.step(
                                code,
                                chunk,
                                registers,
                                source,
                                end - u32::try_from(remaining.len())
                                    .expect("a part of a stream that u32 indexes")
                                    - 1,
                            );
                        }
                        let deliver: Deliver = 'entered: {
                            match region_op {
                                // **No gate**: this op exists only in a chunk
                                // compiled under a setting that echoes, which is
                                // the decision. `stale` is the one thing that
                                // can withdraw it, and then the clause unit has
                                // already asked the current setting instead.
                                Op::TraceClause { index } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "TraceClause");
                                    if !stale && !self.echo_withheld(code, usize::cast_from(*index))
                                    {
                                        #[cfg(test)]
                                        count_trace_op_echo();
                                        // The indent this clause's own entry
                                        // computed, read back rather than
                                        // recomputed: `enter_stepped_clause`
                                        // sets this field to `printed_indent`
                                        // for the clause it is opening and
                                        // nothing between there and here writes
                                        // it, so the two engines cannot come to
                                        // print an echo at two different indents
                                        // for one clause.
                                        let indent =
                                            self.activity.clause_state.current_value_indent;
                                        self.echo_compiled_clause(source, clause, indent);
                                        // A failed delivery abandons the clause it echoes.
                                        if !self.activity.pending_traps.is_empty()
                                            && let Some(failure) = self.take_trace_failure()
                                        {
                                            break 'cold Err(failure);
                                        }
                                    }
                                }
                                // **Every one of these bodies is behind
                                // a call.** What they do is small, but
                                // what they *contain* is not -- a `Vec`
                                // push carries its own growth path and an
                                // argument echo builds a rendering -- and
                                // inlining either into the driver's frame
                                // is paid by every op in the stream.
                                // Measured with the bodies written out
                                // here, `varlookup` -- which never
                                // executes one -- retired 5.97% more
                                // instructions, `compound` 4.14%.
                                Op::PushArg { src } => {
                                    self.push_call_arg(registers, *src);
                                }
                                Op::TraceArgument { src } => {
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    if self.trace_call_arg_op(registers, *src) {
                                        break 'cold Err(self.take_held_trace_failure());
                                    }
                                }
                                Op::CallArgs {
                                    node,
                                    site,
                                    argc,
                                    dst,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // **The body is behind a call and not
                                    // written here**, which is layout
                                    // rather than style: a call's
                                    // resolution, its argument run and its
                                    // outcome are wide, and inlining them
                                    // into the driver's own frame raises
                                    // the register pressure every *other*
                                    // op then pays. Measured: with this
                                    // body inline, `varlookup` -- which
                                    // calls nothing at all -- retired 4.9%
                                    // more instructions.
                                    if top {
                                        match self.begin_call_args(code, chunk, *node, *site, *argc)
                                        {
                                            Ok(Started::Ran(value)) => registers.set(*dst, value),
                                            Ok(Started::Entered) => {
                                                break 'entered Deliver::Register(*dst);
                                            }
                                            Err(failure) => break 'cold Err(failure),
                                        }
                                        continue 'region_loop;
                                    }
                                    match self.run_call_args(code, chunk, *node, *site, *argc) {
                                        Ok(value) => {
                                            registers.set(*dst, value);
                                        }
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                // The `>F>` line the op above owes, emitted
                                // behind it: a value line follows the value.
                                Op::TraceFunction { node, src } => {
                                    // **The gate in front of the lookup, not
                                    // only inside `trace_intermediate`.** That
                                    // function returns immediately under the
                                    // same condition, so this changes no
                                    // output; what it changes is that an
                                    // untraced run reads no node it is not
                                    // going to print.
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    let value = registers.get(*src);
                                    if let Err(failure) =
                                        self.trace_intermediate_op(code, *node, value)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                // A send whose receiver and arguments ops of this region
                                // computed. Its body is behind a call for the reason
                                // `Op::CallArgs`'s arm gives.
                                Op::Send { recv, dst, .. } | Op::SendWith { recv, dst, .. } => {
                                    debug_assert!(
                                        chunk.holds_register(*recv) && chunk.holds_register(*dst),
                                        "op reads or writes a register outside the region the chunk \
                             reserved"
                                    );
                                    if top {
                                        match self.begin_send_op(chunk, registers, region_op) {
                                            Ok(Started::Ran(value)) => registers.set(*dst, value),
                                            Ok(Started::Entered) => {
                                                break 'entered Deliver::Send;
                                            }
                                            Err(failure) => break 'cold Err(failure),
                                        }
                                        continue 'region_loop;
                                    }
                                    if let Err(failure) =
                                        self.run_send_op(chunk, registers, region_op)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::Reference { node, dst } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk reserved"
                                    );
                                    match self.reference_op(code, *node) {
                                        Ok(value) => registers.set(*dst, value),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::ClassAt { node, dst } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk reserved"
                                    );
                                    match self.class_at_op(code, *node) {
                                        Ok(value) => registers.set(*dst, value),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::SendScope { recv, scope } => {
                                    debug_assert!(
                                        chunk.holds_register(*recv) && chunk.holds_register(*scope),
                                        "op reads a register outside the region the chunk reserved"
                                    );
                                    if let Err(failure) = self.check_send_scope(
                                        registers.get(*recv),
                                        registers.get(*scope),
                                    ) {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::List { argc, dst } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    if let Err(failure) = self.build_list(registers, *argc, *dst) {
                                        break 'cold Err(failure);
                                    }
                                }
                                // **A native expression op**:
                                // the literal's value, built from the chunk's
                                // own interned bytes through `Interp::literal`.
                                // It emits nothing -- `Op::TraceLiteral` below
                                // is the line that loading a literal owes.
                                Op::Const { dst, konst } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // **Built once for the whole run.** The
                                    // value is interned into the chunk on the
                                    // first execution and read from it after
                                    // that, which is what stops this op
                                    // allocating a fresh object for a literal
                                    // longer than the handle carries inline --
                                    // 560,000 times on the pinned `rexxcps`
                                    // before this. `Chunk::interned`'s own doc
                                    // has why the shared value is safe and why
                                    // `NIL` is the empty state.
                                    let mut value = chunk.interned_konst(*konst);
                                    if value == ObjRef::NIL {
                                        let Some(bytes) = chunk.konst(*konst) else {
                                            break 'cold Err(Loud::constant_out_of_range().into());
                                        };
                                        #[cfg(test)]
                                        count_const_build();
                                        value = self.interned_literal(bytes);
                                        debug_assert_ne!(
                                            value,
                                            ObjRef::NIL,
                                            "a constant interned to the handle that means \
                                 'not built yet', so it would be rebuilt on every \
                                 execution and the cache would be dead code"
                                        );
                                        chunk.remember_konst(*konst, value);
                                    }
                                    registers.set(*dst, value);
                                }
                                // A constant symbol's own value: its upcased
                                // spelling, built through the same
                                // `Interp::literal` `Op::Const` above uses and
                                // read out of the symbol table `code` carries.
                                // It emits nothing -- the
                                // `Op::TraceLiteral` below is the line it owes
                                // too, because both print `>L>`.
                                Op::LoadConstant { symbol, dst } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // Interned exactly as `Op::Const`'s value
                                    // is, and keyed by the symbol's own id --
                                    // so the symbol table is read once for the
                                    // whole run rather than on every execution.
                                    let mut value = chunk.interned_symbol(*symbol);
                                    if value == ObjRef::NIL {
                                        #[cfg(test)]
                                        count_load_constant_build();
                                        value = self.interned_literal(
                                            code.symbols.name(*symbol).as_bytes(),
                                        );
                                        debug_assert_ne!(
                                            value,
                                            ObjRef::NIL,
                                            "a constant symbol interned to the handle that means \
                                 'not built yet', so it would be rebuilt on every \
                                 execution and the cache would be dead code"
                                        );
                                        chunk.remember_symbol(*symbol, value);
                                    }
                                    registers.set(*dst, value);
                                }
                                // The `>L>` line of one literal. **Its own op**,
                                // because the load emits nothing and `eval.rs`
                                // emits this as a side effect of evaluating --
                                // so a promoted clause with no such op drops the
                                // line while every line after it still matches.
                                Op::TraceLiteral { src } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    // **The gate in front of the register read,
                                    // not only inside `echo_literal`.** That
                                    // function returns immediately under the
                                    // same condition, so this changes no output;
                                    // what it changes is that an untraced run
                                    // does not reach for a value it is not going
                                    // to print, and a register read is a load
                                    // per echo op in a stream that
                                    // carries one behind every literal, read
                                    // and operator. Measured over this arm and
                                    // the other value-echo arms carrying the
                                    // same gate, with the read moved behind it:
                                    // `bench/programs/varlookup.rex` 23.751 to
                                    // 21.737 billion user instructions and the
                                    // pinned `rexxcps` 11.427 to 11.060
                                    // billion.
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    let value = registers.get(*src);
                                    self.echo_literal(value);
                                }
                                // **The second native expression op**: one bare
                                // symbol's own value, through
                                // `Interp::read_symbol`. It emits
                                // nothing -- `Op::TraceRead` below is what
                                // reading a symbol owes.
                                Op::Load {
                                    symbol,
                                    read,
                                    at,
                                    dst,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    let at = at.resolved();
                                    // **The tripwire for a chunk run against a
                                    // plan that is not the one it was compiled
                                    // from.** `at` was read out of that plan's
                                    // `by_symbol`, which is the map `Code::slot_for`
                                    // reads, so a mismatch here is two
                                    // different plans for one body -- and it
                                    // would read somebody else's slot rather
                                    // than fail, which is a wrong value found by
                                    // chasing it.
                                    debug_assert!(
                                        at.is_none()
                                            || matches!(read, SymbolRead::Environment)
                                            || code.slot_for(*symbol) == at,
                                        "a compiled read names a slot this body's plan does not \
                             give its symbol"
                                    );
                                    // **The simple read is resolved here rather
                                    // than through `read_symbol`, and that is a
                                    // measurement.** A simple read is a slot
                                    // index; reaching it through the shared
                                    // function costs an out-of-line call, a
                                    // match on `SymbolRead`, a tuple return and
                                    // a `Result` return, per read. Measured with
                                    // the marginal method -- a body run at N and
                                    // 2N iterations, differenced -- `z = a` costs
                                    // 479 user instructions per execution through
                                    // `read_symbol` and 431 resolved here, while
                                    // `z = 1` is unmoved at 367, which is the
                                    // control saying the change reached the read
                                    // and nothing else.
                                    let value = match read {
                                        SymbolRead::Simple => {
                                            let (value, novalue) = match at {
                                                Some(slot) => self.read_slot(code, *symbol, slot),
                                                None => self.read_at(code, *symbol, None),
                                            };
                                            if let Err(failure) = self.novalue_check(novalue, value)
                                            {
                                                break 'cold Err(failure);
                                            }
                                            value
                                        }
                                        SymbolRead::Stem
                                        | SymbolRead::Compound
                                        | SymbolRead::CompoundShared
                                        | SymbolRead::Environment => {
                                            match self.read_symbol(
                                                code,
                                                Some(chunk),
                                                *read,
                                                *symbol,
                                                at,
                                            ) {
                                                Ok(value) => value,
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                        }
                                    };
                                    registers.set(*dst, value);
                                }
                                // The `>V>` line one read owes, and the `>C>`
                                // line in front of it when the read is a
                                // compound. **Its own op**, because the load
                                // emits nothing and `eval.rs` emits these as a
                                // side effect of evaluating -- so a promoted
                                // clause with no such op drops them while every
                                // line after them still matches.
                                Op::TraceRead { symbol, src, .. } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    // The gate in front of the register read,
                                    // for `Op::TraceLiteral`'s own reason.
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    let value = registers.get(*src);
                                    if self.echo_symbol_read_op(code, *symbol, value) {
                                        break 'cold Err(self.take_held_trace_failure());
                                    }
                                }
                                // **A native expression op**: one arithmetic
                                // operator applied to two registers, through
                                // `Interp::arith_small_int` and
                                // `Interp::arith_general`; the operands are
                                // what the ops in front of this one left.
                                // It emits nothing --
                                // `Op::TraceOperator` below is what applying an
                                // operator owes.
                                Op::Arith {
                                    op,
                                    hint,
                                    lhs,
                                    rhs,
                                    dst,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*lhs) && chunk.holds_register(*rhs),
                                        "op reads registers {lhs}/{rhs} outside the region the \
                             chunk reserved"
                                    );
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // **Both read before either is written**,
                                    // which is what makes `lhs == dst` -- the
                                    // shape a chain compiles to -- safe.
                                    let left = registers.get(*lhs);
                                    let right = registers.get(*rhs);
                                    // The operands are rooted by the registers
                                    // they came from, which is what
                                    // `arith_general` requires of a caller and
                                    // is why no frame is pushed here.
                                    let mut quick = None;
                                    if chunk.tries_small_int(*hint) {
                                        quick = self.arith_small_int(*op, left, right);
                                        // The one state change a site makes,
                                        // and it makes it at most once: a site
                                        // that has fallen through skips the
                                        // attempt from here on, so the store
                                        // never repeats and the line the table
                                        // sits on is not dirtied again.
                                        if quick.is_none() {
                                            chunk.saw_general(*hint);
                                        }
                                    } else {
                                        #[cfg(test)]
                                        count_arith_hint_skip();
                                    }
                                    let value = match quick {
                                        Some(value) => value,
                                        None => match self.arith_general(*op, left, right) {
                                            Ok(value) => value,
                                            Err(failure) => break 'cold Err(failure),
                                        },
                                    };
                                    registers.set(*dst, value);
                                }
                                // **Every other binary operator**: one
                                // concatenation, comparison or logical
                                // operator applied to two registers, through
                                // `Interp::apply_binary`; the operands are what
                                // the ops in front of this one left. It emits
                                // nothing --
                                // `Op::TraceOperator` below is what applying an
                                // operator owes.
                                Op::Binary {
                                    op,
                                    lhs,
                                    rhs,
                                    dst,
                                    text,
                                    onto,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*lhs) && chunk.holds_register(*rhs),
                                        "op reads registers {lhs}/{rhs} outside the region the \
                             chunk reserved"
                                    );
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // **Both read before either is written**,
                                    // which is what makes `lhs == dst` -- the
                                    // shape a chain compiles to -- safe.
                                    let left = registers.get(*lhs);
                                    let right = registers.get(*rhs);
                                    // The operands are rooted by the registers
                                    // they came from, which is what
                                    // `apply_binary` requires of a caller and
                                    // is why no frame is pushed here.
                                    // **A chain appends to the string it is building**
                                    // where the op before it built one: `onto` says the
                                    // left operand came from that op, and the comparison
                                    // says it is still the string that op made rather than
                                    // an object's answer to the operator.
                                    let applied = if *onto && left == self.fresh_concat {
                                        self.concat_onto(*op, left, right)
                                    } else {
                                        self.apply_binary_op(*op, *text, left, right)
                                    };
                                    let value = match applied {
                                        Ok(value) => value,
                                        Err(failure) => break 'cold Err(failure),
                                    };
                                    registers.set(*dst, value);
                                }
                                // The `>O>` line one operator owes. **Its own
                                // op**, because the operation emits nothing and
                                // `eval.rs` emits this as a side effect of
                                // evaluating -- so a promoted clause with no
                                // such op drops the line while every line after
                                // it still matches.
                                Op::TraceOperator { op, src } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    // The gate in front of the register read,
                                    // for `Op::TraceLiteral`'s own reason.
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    let value = registers.get(*src);
                                    self.echo_operator(*op, value);
                                }
                                // **A prefix operator**: `+`, `-` or `\`
                                // applied to one register, through
                                // `Interp::apply_prefix`; the operand is what
                                // the ops in front of this one left. It emits
                                // nothing --
                                // `Op::TracePrefix` below is what applying an
                                // operator owes.
                                Op::Prefix { op, src, dst } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    debug_assert!(
                                        chunk.holds_register(*dst),
                                        "op writes register {dst} outside the region the chunk \
                             reserved"
                                    );
                                    // **Read before the destination is
                                    // written**, which is what makes `src ==
                                    // dst` -- the shape a prefix compiles to --
                                    // safe.
                                    let value = registers.get(*src);
                                    // The operand is rooted by the register it
                                    // came from, which is what `apply_prefix`
                                    // requires of a caller and is why no frame
                                    // is pushed here.
                                    let value = match self.apply_prefix(*op, value) {
                                        Ok(value) => value,
                                        Err(failure) => break 'cold Err(failure),
                                    };
                                    registers.set(*dst, value);
                                }
                                // The `>P>` line one prefix operator owes.
                                // **Its own op**, for the reason
                                // `Op::TraceOperator` above is, and a different
                                // op from it because `>P>` is a different line
                                // from `>O>`.
                                Op::TracePrefix { op, src } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    // The gate in front of the register read,
                                    // for `Op::TraceLiteral`'s own reason.
                                    if !self.tracing_intermediates() {
                                        continue 'region_loop;
                                    }
                                    let value = registers.get(*src);
                                    self.echo_prefix_op(*op, value);
                                }
                                // The write, through `Interp::assign_evaluated`
                                // -- the whole of what `step`'s own
                                // `Assignment` arm does past the evaluation, so
                                // the `>>>`/`>C>`/`>=>` lines and the stem and
                                // compound dispatch are that arm's rather than a
                                // second copy.
                                Op::Store {
                                    index,
                                    at,
                                    src,
                                    shared,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    debug_assert_names_the_clause!(*index, "Store");
                                    let at = at.resolved();
                                    let value = registers.get(*src);
                                    // **A resolved slot is a simple target's slot write**, taken
                                    // here rather than through `assign_evaluated`, which roots the
                                    // value, materialises the `Option` its `>>>` line would want,
                                    // reads the clause indent, and then matches the target's shape
                                    // to reach the same store. `write_slot` resolves a slot only
                                    // for a `Variable` target, so the fast path does not read the
                                    // clause at all. An untraced run renders nothing on either
                                    // path: `result_text` and `trace_result` gate on
                                    // `trace_mode().results` themselves.
                                    if let Some(slot) = at
                                        && !self.trace_mode().results
                                    {
                                        // `Op::Load`'s own tripwire, on the writing side: `at`
                                        // came out of the plan this chunk was compiled from, and a
                                        // mismatch is two different plans for one body -- which
                                        // would write into somebody else's slot rather than fail.
                                        debug_assert!(
                                            match region_kind!() {
                                                InstructionKind::Assignment { target, .. } => {
                                                    matches!(
                                                        *code.body.exprs.node(*target).kind(),
                                                        NodeKind::Variable(id)
                                                            if code.slot_for(id) == at
                                                    )
                                                }
                                                _ => false,
                                            },
                                            "a compiled write names a slot this body's plan does not give \
                                     its target"
                                        );
                                        let frame = self.activation().frame;
                                        self.set_variable(frame, slot, value);
                                    } else {
                                        let clause = region_clause!();
                                        let InstructionKind::Assignment { target, .. } =
                                            &clause.kind
                                        else {
                                            break 'cold Err(Loud::store_op_off_its_node().into());
                                        };
                                        if let Err(failure) =
                                            self.assign_evaluated(code, *target, value, at, *shared)
                                        {
                                            break 'cold Err(failure);
                                        }
                                    }
                                }
                                // The print, through `Interp::say_evaluated`,
                                // for the same reason `Op::Store` goes through
                                // `assign_evaluated`.
                                // **`SIGNAL`, all three forms**, each doing
                                // what `step`'s own arm does and nothing else:
                                // the two transferring forms answer
                                // `Flow::Signal` and end the region, the trap
                                // form edits the activation's table and falls
                                // through with whatever `exec_condition_trap`
                                // answers.
                                Op::Signal { index, src } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "Signal");
                                    let InstructionKind::Signal(signal) = &clause.kind else {
                                        break 'cold Err(Loud::instruction(&clause.kind).into());
                                    };
                                    let flow = match (&**signal, src) {
                                        (correxxt_parse::Signal::Label(name), None) => {
                                            match self.signal_to_label(name) {
                                                Ok(flow) => flow,
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                        }
                                        (correxxt_parse::Signal::Value(_), Some(register)) => {
                                            debug_assert!(
                                                chunk.holds_register(*register),
                                                "op reads register {register} outside the region the chunk \
                                         reserved"
                                            );
                                            let value = registers.get(*register);
                                            match self.signal_to_value(value) {
                                                Ok(flow) => flow,
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                        }
                                        (correxxt_parse::Signal::Trap(trap), None) => {
                                            match self.exec_condition_trap(trap, false) {
                                                Ok(flow) => flow,
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                        }
                                        // A form whose operand does not match
                                        // the op's own: loud rather than a
                                        // guess about which of the two is right.
                                        _ => {
                                            break 'cold Err(Loud::signal_op_off_its_node().into());
                                        }
                                    };
                                    break 'cold Ok(RegionEnd::Flowed(flow));
                                }
                                // `PARSE`/`ARG`/`PULL`: the compiled walk, or the
                                // whole instruction run by `exec_parse`, which can read
                                // a line or run Rexx code and so ends the region as a
                                // settled `Flow`, with the runs after this op not driven.
                                Op::ParseBegin {
                                    index,
                                    src,
                                    base,
                                    to,
                                    opening,
                                } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "ParseBegin");
                                    match self.parse_begin(
                                        code, clause, registers, *src, *base, *to, *opening,
                                    ) {
                                        Ok(true) => {}
                                        Ok(false) => break 'cold Ok(RegionEnd::Flowed(Flow::Next)),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::ParseStore { slot, value, .. } => {
                                    let frame = self.activation().frame;
                                    self.set_variable(
                                        frame,
                                        usize::cast_from(*slot),
                                        value.object(),
                                    );
                                }
                                Op::ParseRun {
                                    index,
                                    base,
                                    from,
                                    to,
                                    operand,
                                } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "ParseRun");
                                    if let Err(failure) = self.parse_run(
                                        code, clause, registers, *base, *from, *to, *operand,
                                    ) {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::TargetArgument { src } => {
                                    let value =
                                        (*src != Op::ARG_OMITTED).then(|| registers.get(*src));
                                    if let Err(failure) = self.trace_target_argument(value) {
                                        break 'cold Err(failure);
                                    }
                                }
                                // An `ADDRESS env command WITH ...`: the
                                // command's string request and `>>>` line,
                                // then one stream at a time, each after the
                                // ops of its own expression.
                                Op::CommandOpen { index: at, src } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*at, "CommandOpen");
                                    let value = registers.get(*src);
                                    if let Err(failure) = pinned!(
                                        self,
                                        crate::pinning::PinKind::OpExec,
                                        self.command_open(clause, index, value)
                                    ) {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::Redirect {
                                    index: at,
                                    stream,
                                    src,
                                } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*at, "Redirect");
                                    let value =
                                        (*src != Op::ARG_OMITTED).then(|| registers.get(*src));
                                    let issuing = crate::redirect::Issuing {
                                        clause,
                                        index,
                                        source,
                                    };
                                    if let Err(failure) =
                                        self.redirect_op(code, issuing, *stream, value)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::AssignTarget {
                                    node,
                                    value,
                                    parts,
                                    count,
                                } => {
                                    if let Err(failure) = self.assign_target(
                                        code, registers, *node, *value, *parts, *count,
                                    ) {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::Say { index, src } => {
                                    debug_assert_names_the_clause!(*index, "Say");
                                    debug_assert!(
                                        matches!(
                                            region_kind!(),
                                            InstructionKind::Say { expression }
                                                if expression.is_some() == src.is_some()
                                        ),
                                        "a Say op names an instruction that is not a SAY of \
                             matching arity"
                                    );
                                    let value = src.map(|register| {
                                        debug_assert!(
                                            chunk.holds_register(register),
                                            "op reads register {register} outside the region the \
                                 chunk reserved"
                                        );
                                        registers.get(register)
                                    });
                                    if let Err(failure) = self.say_evaluated(value) {
                                        break 'cold Err(failure);
                                    }
                                }
                                // The end of the activation, through
                                // `Interp::returned_value`, for the same
                                // reason `Op::Say` goes through
                                // `say_evaluated`: the `>>>` line, the root
                                // and the choice between `Flow::Return` and
                                // `Flow::Exit` are that function's rather than
                                // a second copy.
                                Op::Return {
                                    index,
                                    src,
                                    keyword,
                                } => {
                                    debug_assert_names_the_clause!(*index, "Return");
                                    debug_assert!(
                                        matches!(
                                            region_kind!(),
                                            InstructionKind::Return { expression }
                                                | InstructionKind::Exit { expression }
                                                if expression.is_some() == src.is_some()
                                        ),
                                        "a Return op names an instruction that is not a RETURN or \
                             an EXIT of matching arity"
                                    );
                                    debug_assert!(
                                        matches!(
                                            (region_kind!(), keyword),
                                            (InstructionKind::Return { .. }, ReturnKeyword::Return)
                                                | (
                                                    InstructionKind::Exit { .. },
                                                    ReturnKeyword::Exit
                                                )
                                        ),
                                        "a Return op's keyword names the other half of the pair \
                             from the clause it ends"
                                    );
                                    let value = src.map(|register| {
                                        debug_assert!(
                                            chunk.holds_register(register),
                                            "op reads register {register} outside the region the \
                                 chunk reserved"
                                        );
                                        registers.get(register)
                                    });
                                    // `break 'cold Err` rather than `?`,
                                    // which is what puts this failure
                                    // through `leave_stepped_clause` below
                                    // and so gets the clause echoed. A
                                    // `RETURN`/`EXIT` carrying a value
                                    // after a `REPLY` is the failure this
                                    // op can produce; measured, `?` here
                                    // reported `0 *-* <no failing clause
                                    // recorded>` instead of the `return`
                                    // clause.
                                    let flow = match self.returned_value(value, *keyword) {
                                        Ok(flow) => flow,
                                        Err(failure) => break 'cold Err(failure),
                                    };
                                    break 'cold Ok(RegionEnd::Flowed(flow));
                                }
                                // The queue write and its `>>>`, through
                                // `Interp::queue_evaluated`. This one does not
                                // end the region: a `PUSH` and a `QUEUE`
                                // answer `Flow::Next`, so the region ends
                                // where a `SAY`'s does.
                                Op::Queue {
                                    index,
                                    src,
                                    keyword,
                                } => {
                                    debug_assert_names_the_clause!(*index, "Queue");
                                    debug_assert!(
                                        matches!(
                                            region_kind!(),
                                            InstructionKind::Push { expression }
                                                | InstructionKind::Queue { expression }
                                                if expression.is_some() == src.is_some()
                                        ),
                                        "a Queue op names an instruction that is not a PUSH or a \
                             QUEUE of matching arity"
                                    );
                                    debug_assert!(
                                        matches!(
                                            (region_kind!(), keyword),
                                            (InstructionKind::Push { .. }, QueueKeyword::Push)
                                                | (
                                                    InstructionKind::Queue { .. },
                                                    QueueKeyword::Queue
                                                )
                                        ),
                                        "a Queue op's keyword names the other half of the pair \
                             from the clause it writes for"
                                    );
                                    let value = src.map(|register| {
                                        debug_assert!(
                                            chunk.holds_register(register),
                                            "op reads register {register} outside the region the \
                                 chunk reserved"
                                        );
                                        registers.get(register)
                                    });
                                    if let Err(failure) = self.queue_evaluated(value, *keyword) {
                                        break 'cold Err(failure);
                                    }
                                }
                                // A `CALL (expr)`'s target, converted and traced
                                // before its arguments' ops run.
                                Op::CallTarget { index: at, src } => {
                                    debug_assert_names_the_clause!(*at, "CallTarget");
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk reserved"
                                    );
                                    match self.dynamic_call_target(registers.get(*src)) {
                                        Ok(name) => registers.set(*src, name),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                // The same clause with its arguments
                                // already computed by ops of this region.
                                // The body is behind a call for the reason
                                // `Op::CallArgs`'s arm gives.
                                Op::CallNamed { index: at, .. }
                                | Op::CallDynamic { index: at, .. } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*at, "CallNamed or CallDynamic");
                                    if top {
                                        match self.begin_call_op(
                                            code, clause, chunk, registers, region_op,
                                        ) {
                                            Ok((Started::Ran(ended), base_indent)) => {
                                                break 'cold self
                                                    .settle_call_result(ended, base_indent)
                                                    .map(RegionEnd::Flowed);
                                            }
                                            Ok((Started::Entered, base_indent)) => {
                                                break 'entered Deliver::Flow(base_indent);
                                            }
                                            Err(failure) => break 'cold Err(failure),
                                        }
                                    }
                                    match self
                                        .run_call_op(code, clause, chunk, registers, region_op)
                                    {
                                        Ok(flow) => break 'cold Ok(RegionEnd::Flowed(flow)),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                // `EXPOSE`, through `exec_expose` with the one
                                // field it reads.
                                Op::Expose { index } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "Expose");
                                    let InstructionKind::Expose { variables } = &clause.kind else {
                                        break 'cold Err(Loud::instruction(&clause.kind).into());
                                    };
                                    if let Err(failure) = self.exec_expose(code, variables) {
                                        break 'cold Err(failure);
                                    }
                                    break 'cold Ok(RegionEnd::Flowed(Flow::Next));
                                }
                                // The instruction's own work, from
                                // `Interp::exec_instruction`.
                                // `Op::ExecWith` shares the arm: its value is the one
                                // difference, and a second copy of the outcome handling here
                                // costs every op of every clause in the driver's codegen.
                                Op::Exec { index: at } | Op::ExecWith { index: at, .. } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*at, "Exec");
                                    let src = match region_op {
                                        Op::ExecWith { src, .. } => {
                                            debug_assert!(
                                                chunk.holds_register(*src),
                                                "op reads register {src} outside the region the chunk reserved"
                                            );
                                            Some(*src)
                                        }
                                        _ => None,
                                    };
                                    match pinned!(
                                        self,
                                        crate::pinning::PinKind::OpExec,
                                        self.exec_op(code, registers, index, clause, source, src)
                                    ) {
                                        Ok(ExecOutcome::Done(flow)) => {
                                            break 'cold Ok(RegionEnd::Flowed(flow));
                                        }
                                        // A `GUARD`'s `WHEN`: its ops follow.
                                        Ok(ExecOutcome::Proceed) => {}
                                        Ok(outcome) => match self.exec_suspends(
                                            outcome, top, code, index, clause, source,
                                        ) {
                                            Suspended::Region(region) => break 'cold region,
                                            Suspended::Parked => break 'entered Deliver::Exec,
                                            Suspended::ForwardReturn => {
                                                break 'entered Deliver::ForwardReturn;
                                            }
                                            Suspended::ForwardContinue => {
                                                break 'entered Deliver::ForwardContinue;
                                            }
                                            Suspended::Text => break 'entered Deliver::Text,
                                            Suspended::Proceed => {}
                                        },
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                // A clause past a width of one clause raises `SYNTAX 5` as it
                                // runs, so the failing clause is this region's.
                                Op::Exhausted { index: at } => {
                                    debug_assert_names_the_clause!(*at, "Exhausted");
                                    break 'cold Err(Raised::system_resources().into());
                                }
                                // `LEAVE`/`ITERATE`, through `leave_origin`
                                // with the clause this region has open; which `Flow`
                                // carries it is the only thing the two keywords
                                // differ in, and the clause is what says which.
                                Op::Escape { index: at } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*at, "Escape");
                                    let origin = self.leave_origin(code, index);
                                    let flow = match clause.kind {
                                        InstructionKind::Leave { name } => {
                                            Flow::Leave(name, origin)
                                        }
                                        InstructionKind::Iterate { name } => {
                                            Flow::Iterate(name, origin)
                                        }
                                        _ => {
                                            break 'cold Err(Loud::instruction(&clause.kind).into());
                                        }
                                    };
                                    break 'cold Ok(RegionEnd::Flowed(flow));
                                }
                                // An `IF`'s or a plain `WHEN`'s condition
                                // validation and its `>>>` line, through the
                                // same `Interp::condition_value`
                                // -- so the trace, the temps frame, the
                                // readback and the raiser are that function's
                                // rather than a second copy. One arm for both
                                // keywords, because the raiser is the only
                                // thing that differs and the op carries it.
                                // The validated value is branched on here
                                // rather than written back to `reg`: the
                                // branch was its only reader, so `reg` keeps
                                // the unvalidated value it came in with and
                                // nothing downstream looks at it.
                                Op::ConditionJump {
                                    index,
                                    reg,
                                    keyword,
                                    target,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*reg),
                                        "op reads register {reg} outside the region the chunk \
                             reserved"
                                    );
                                    debug_assert_names_the_clause!(*index, "ConditionJump");
                                    debug_assert!(
                                        matches!(
                                            (region_kind!(), keyword),
                                            (InstructionKind::If { .. }, ConditionKeyword::If)
                                                | (
                                                    InstructionKind::When { .. },
                                                    ConditionKeyword::When
                                                )
                                                | (
                                                    InstructionKind::If { .. }
                                                        | InstructionKind::When { .. },
                                                    ConditionKeyword::ListItem
                                                        | ConditionKeyword::ListLast
                                                )
                                        ),
                                        "a ConditionJump op's keyword does not name the clause whose \
                             condition it is validating"
                                    );
                                    let value = registers.get(*reg);
                                    // Read live rather than compiled in: a
                                    // nested activation moves it.
                                    let indent = self.activity.clause_state.current_value_indent;
                                    // **A value that is already a logical
                                    // needs neither a frame nor the general
                                    // test.** `condition_value` opens a temps
                                    // frame and roots the value, which its own
                                    // doc explains is for `WHILE`/`UNTIL`: they
                                    // re-test once per pass inside the
                                    // enclosing `DO`'s single frame. An
                                    // `IF`/`WHEN` tests once, and its value is
                                    // already rooted in the register it came
                                    // from.
                                    let holds = match keyword {
                                        ConditionKeyword::ListItem | ConditionKeyword::ListLast => {
                                            match self.condition_list_item(
                                                value,
                                                indent,
                                                matches!(keyword, ConditionKeyword::ListLast),
                                            ) {
                                                Ok(holds) => holds,
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                        }
                                        _ => match crate::eval::truth_without_conversion(value) {
                                            Some(holds) if !self.trace_mode().results => holds,
                                            _ => match self.condition_value(
                                                value,
                                                ConditionTrace::Result(indent),
                                                false,
                                                keyword.raiser(),
                                            ) {
                                                Ok(holds) => holds,
                                                Err(failure) => break 'cold Err(failure),
                                            },
                                        },
                                    };
                                    if !holds {
                                        break 'region *target;
                                    }
                                }
                                Op::JumpUnless { reg, target } => {
                                    debug_assert!(
                                        chunk.holds_register(*reg),
                                        "op reads register {reg} outside the region the chunk \
                             reserved"
                                    );
                                    match self.register_holds(registers, *reg) {
                                        Ok(true) => {}
                                        Ok(false) => break 'region *target,
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::CaseTest {
                                    index,
                                    case,
                                    src,
                                    dst,
                                } => {
                                    debug_assert!(
                                        chunk.holds_register(*case)
                                            && chunk.holds_register(*src)
                                            && chunk.holds_register(*dst),
                                        "op uses a register outside the region the chunk reserved"
                                    );
                                    debug_assert_names_the_clause!(*index, "CaseTest");
                                    if let Err(failure) =
                                        self.case_test_op(registers, *case, *src, *dst)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                // The `>K>` line of one header value. **The emission is its own
                                // op**, which is what lets the stream reproduce the order a
                                // loop header is evaluated and echoed in: evaluate `TO`, echo
                                // it, evaluate `BY`, echo it.
                                Op::TraceKeyword { role, src } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    let value = registers.get(*src);
                                    if self.echo_header_value_op(*role, value) {
                                        break 'cold Err(self.take_held_trace_failure());
                                    }
                                }
                                // One header value's own validation, in front of
                                // the next value's evaluation because that order
                                // is observable (`Op::LoopHeaderValue`'s own doc
                                // comment).
                                Op::LoopHeaderValue { role, src } => {
                                    let clause = region_clause!();
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    let value = registers.get(*src);
                                    let values =
                                        header.get_or_insert_with(LoopHeaderValues::default);
                                    if let Err(failure) = self
                                        .file_header_value(code, clause, *role, *src, value, values)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                // The construct itself, from the values the ops
                                // above filed, started by `flat_loop_start`.
                                Op::LoopRun { index } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "LoopRun");
                                    let index = usize::cast_from(*index);
                                    let (InstructionKind::Do(body) | InstructionKind::Loop(body)) =
                                        &clause.kind
                                    else {
                                        break 'cold Err(Loud::loop_op_off_its_node().into());
                                    };
                                    let values =
                                        header.get_or_insert_with(LoopHeaderValues::default);
                                    // Flattened when this is a
                                    // shape the flat path drives: the frame goes
                                    // on the stack, the region ends, and the
                                    // counter falls into the body's first op,
                                    // which is the op after this region.
                                    let started = self.flat_loop_start(
                                        code, index, clause, body, source, values, end, chunk,
                                        registers,
                                    );
                                    // The region's next loop files values of its own.
                                    *header = None;
                                    match started {
                                        Ok(crate::run::FlatStart::Flat {
                                            body_start,
                                            end_index,
                                        }) => {
                                            self.activity
                                                .frames
                                                .push(Frame::loop_pass(body_start, end_index));
                                            // Past the loop's test region where it has one.
                                            break 'region self
                                                .activity
                                                .flat_top
                                                .as_ref()
                                                .map_or(end, |flat| flat.op_body);
                                        }
                                        // The first test is the loop's test region's, which
                                        // the region's end leaves the counter at.
                                        Ok(crate::run::FlatStart::Test {
                                            body_start,
                                            end_index,
                                            test,
                                        }) => {
                                            self.activity
                                                .frames
                                                .push(Frame::loop_pass(body_start, end_index));
                                            break 'region test;
                                        }
                                        Ok(crate::run::FlatStart::Ended(flow)) => {
                                            break 'cold Ok(RegionEnd::Flowed(flow));
                                        }
                                        Ok(crate::run::FlatStart::Block) => break 'region end,
                                        Ok(crate::run::FlatStart::LabelledBlock) => {
                                            let end_index = body.end.expect(
                                        "an unclosed DO is error 14.1, so a body that parsed has this set",
                                    );
                                            let body_end =
                                                crate::run::block_body_end(body, end_index);
                                            match Frame::block(
                                                chunk, index, body_end, end_index, body.label,
                                            ) {
                                                Ok(frame) => self.activity.frames.push(frame),
                                                Err(failure) => break 'cold Err(failure),
                                            }
                                            break 'region end;
                                        }
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::UseArg(step) => {
                                    let clause = region_clause!();
                                    match self.use_arg_op(code, clause, registers, *step) {
                                        Ok(0) => {}
                                        Ok(skip) => {
                                            if remaining.nth(skip - 1).is_none() {
                                                break 'cold Err(Loud::jump_out_of_range().into());
                                            }
                                        }
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                Op::Jump { target } => {
                                    break 'region *target;
                                }
                                Op::LoopNext { .. } => {
                                    break 'cold Err(Loud::op_not_driven("LoopNext").into());
                                }
                                Op::Clause { .. } => {
                                    break 'cold Err(Loud::op_not_driven("Clause").into());
                                }
                                Op::CallingClause { .. } => {
                                    break 'cold Err(Loud::op_not_driven("CallingClause").into());
                                }
                                Op::LoopTest { .. } => {
                                    break 'cold Err(Loud::op_not_driven("LoopTest").into());
                                }
                                // `Op::RaisePart` shares the arm, for the reason `Exec`'s arm
                                // gives for sharing its own: a second call here costs every op
                                // of every clause in the driver's codegen.
                                Op::ExecValue { index, .. }
                                | Op::RaisePart { index, .. }
                                | Op::ForwardPart { index, .. } => {
                                    let clause = region_clause!();
                                    debug_assert_names_the_clause!(*index, "ExecValue");
                                    if let Err(failure) =
                                        self.exec_value(code, clause, registers, region_op)
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                Op::ReplyCheck { index } => {
                                    debug_assert_names_the_clause!(*index, "ReplyCheck");
                                    // The test is inline and only the refusal is out of line:
                                    // a call from this arm costs every op of every clause in
                                    // the driver's codegen, as a second copy of `Exec`'s arm
                                    // did.
                                    if self.activation().method_identity.is_none() {
                                        break 'cold Err(crate::Interp::reply_refused());
                                    }
                                }
                                Op::SelectCase { index, src } => {
                                    debug_assert_names_the_clause!(*index, "SelectCase");
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    if let Err(failure) =
                                        self.select_case_value(registers.get(*src))
                                    {
                                        break 'cold Err(failure);
                                    }
                                }
                                // The end of a loop's header test region: the pass it
                                // decided, from the condition's value, and the header
                                // clause's boundary. A loop that is over leaves its frame
                                // here, as `Op::LoopNext` leaves it when its step is.
                                Op::LoopTested { index, src, list } => {
                                    debug_assert_names_the_clause!(*index, "LoopTested");
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk \
                             reserved"
                                    );
                                    match self
                                        .loop_tested_op(code, source, chunk, registers, *src, *list)
                                    {
                                        Ok(op_body) => break 'region op_body,
                                        Err(ended) => break 'cold ended,
                                    }
                                }
                                Op::EnterWhen { .. } => {
                                    break 'cold Err(Loud::op_not_driven("EnterWhen").into());
                                }
                                Op::EnterOtherwise { .. } => {
                                    break 'cold Err(Loud::op_not_driven("EnterOtherwise").into());
                                }
                                Op::GuardEnter { .. } => {
                                    break 'cold Err(Loud::op_not_driven("GuardEnter").into());
                                }
                                Op::EndBranch => {
                                    break 'cold Err(Loud::op_not_driven("EndBranch").into());
                                }
                                Op::EndWhen => {
                                    break 'cold Err(Loud::op_not_driven("EndWhen").into());
                                }
                                // A value region's end, which only `Interp::run_value` runs:
                                // the value goes back to the step function that asked for it.
                                Op::Answer { src } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk reserved"
                                    );
                                    break 'cold Ok(RegionEnd::Answered(*src));
                                }
                                // A comma list's item in a clause's own ops: a
                                // false one skips to the op that reads the
                                // list's value.
                                Op::ListDecide { src, last, skip } => {
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk reserved"
                                    );
                                    match self.list_decide_op(registers, *src, *last) {
                                        Ok(false) => {}
                                        Ok(true) => {
                                            if *skip > 0
                                                && remaining
                                                    .nth(usize::cast_from(*skip) - 1)
                                                    .is_none()
                                            {
                                                break 'cold Err(Loud::jump_out_of_range().into());
                                            }
                                        }
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                                // A `GUARD ... WHEN`'s test. A false condition
                                // takes the clause back to the `GUARD`'s
                                // `Op::Exec`, which waits for a change or tests
                                // again: the one op that runs the region from
                                // an earlier op of its own.
                                Op::GuardTest {
                                    index: at,
                                    src,
                                    list,
                                    exec,
                                } => {
                                    debug_assert_names_the_clause!(*at, "GuardTest");
                                    debug_assert!(
                                        chunk.holds_register(*src),
                                        "op reads register {src} outside the region the chunk reserved"
                                    );
                                    match self.guard_test_op(
                                        chunk, registers, *at, *src, *list, *exec, end,
                                    ) {
                                        Ok(None) => {}
                                        Ok(Some(again)) => remaining = again.iter(),
                                        Err(failure) => break 'cold Err(failure),
                                    }
                                }
                            }
                            continue 'region_loop;
                        };
                        break 'park Park {
                            at: chunk.op_after(region_op),
                            header: header.take().map(Box::new),
                            deliver,
                        };
                    }
                    return RegionExit::Done;
                };
                return RegionExit::Park(park);
            };
            return RegionExit::Next(next);
        };
        RegionExit::Cold(ran)
    }
}

/// A clause region as [`Interp::open_clause`] opens it.
struct OpenedClause {
    index: usize,
    /// One past the region's last op.
    region_end: u32,
    /// Whether the setting in force is not the one the chunk's trace ops were
    /// emitted for.
    stale: bool,
    debugging: bool,
    entry: SteppedClause,
    /// The first op of the region to run.
    from: u32,
}

impl Interp {
    /// The opening half of an [`Op::Clause`] or [`Op::CallingClause`] arm at
    /// `pc`, once the clause is counted: the clause `op_index` names entered,
    /// and the region's state.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the clause op's fields and the loop's state, which the caller holds as locals"
    )]
    fn open_clause(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        source: Option<&ProgramSource>,
        registers: RegFrame<'_>,
        pc: u32,
        op_index: u32,
        op_end: u32,
        granting: &mut bool,
        grants: bool,
        counted: crate::clause::DeadlineCounted,
    ) -> Result<OpenedClause, Failure> {
        #[cfg(test)]
        count_clause_op_entry();
        let index = usize::cast_from(op_index);
        let region_end = op_end;
        // The instruction this whole region names is not fetched here: an
        // ordinary clause never reads it, and the ops that do look it up.
        // `compile::invariants::assert_region_ops_name_their_clause` checks
        // that every op of the region names the same one.
        if *granting {
            let Some(clause) = code.body.instructions.get(index) else {
                return Err(Loud::chunk_map_too_short().into());
            };
            self.grant_procedure_permission(clause);
            // **A label leaves the permission alone**, so a label
            // reading `false` here is not the permission being
            // spent: `sub: procedure expose zg` grants at the
            // `PROCEDURE`, one clause after the label.
            *granting = self.activity.procedure_permitted()
                || matches!(clause.kind, InstructionKind::Label { .. });
        }
        // **Whether the setting in force is still the one this
        // chunk's trace ops were emitted for**, and the whole of
        // what makes a compiled-in emission decision safe.
        // **One read of the setting answers both questions.**
        // Asking `self` again after the clause for the debug flag
        // cost `bench/programs/emptyloop.rex` 1.52% and
        // `dispatch.rex` 1.14% in `instructions:u`, measured.
        let sink = self.chunk_trace();
        // **The analysis, checked at the clause it answered for.**
        // A `Known` answer is a claim that this clause always runs
        // under exactly that setting, and the claim is what a
        // compile-time emission decision rests on; a missing
        // control-flow edge shows up here as a mismatch rather
        // than as a program that silently stops tracing.
        // A silenced activation is excluded because
        // [`Interp::traced_mode`] answers `OFF` under it by
        // design, which is not the program's own setting. So is a
        // run another thread's `SetTrace` has reached
        // (`r[native.threads.trace]`), or a `SetThreadTrace`: a frame
        // that was running a settled chunk then runs it to its end
        // under the setting switched from outside, which the claim
        // did not foresee (`r[native.threads.trace.deviation.166]`).
        #[cfg(debug_assertions)]
        if !self.silenced()
            && !self.trace_switchable
            && let Some(crate::ir::trace_flow::Setting::Known(claimed)) = chunk.setting_at(index)
        {
            debug_assert_eq!(
                claimed, sink,
                "the trace analysis answered {claimed:?} for instruction {}, and \
             the setting in force when it ran is not that one",
                index
            );
        }
        let stale = chunk.trace().clause_echoes() != sink.clause_echoes();
        let debugging = sink.debugging();
        // **`stale` moves the clause echo from the stream back to
        // the run-time gate, in both directions at once.** The
        // region's own [`Op::TraceClause`] is skipped and
        // the clause opening asks the current setting, so a chunk compiled
        // to echo under a setting that no longer does prints nothing,
        // and one compiled silent under a setting that now echoes
        // prints the line the setting now asks for. The two have
        // to be one decision: doing only the first would leave a
        // `TRACE R` inside a body invisible to every promoted
        // clause after it, and only the second would leave `TRACE
        // N` unable to switch one off.
        let opening = chunk.opening_at(index);
        // Every register at or above the clause's top is dead as it opens.
        registers.clear_from(opening.register_top);
        // **The clause unit, entered by its two halves rather than
        // by its closure form**, which is what puts the region's
        // ops in this function's own frame instead of a callee's.
        // There is one implementation of the clause boundary --
        // `Interp::enter_stepped_clause` and
        // `Interp::leave_stepped_clause`, which
        // `crate::ir::Op::Clause` is itself defined in
        // terms of -- so a promoted clause and an unpromoted one
        // discharge the same list from the same code.
        let entry = self.enter_stepped_clause(
            code,
            index,
            source,
            (opening.tabled, opening.position),
            grants,
            counted,
        );
        let from = if stale
            && !self.echo_withheld(code, index)
            && self.open_with_runtime_trace(code, source, index)
        {
            // Route the refusal through the region's existing cold exit.
            u32::MAX
        } else {
            pc + 1
        };
        Ok(OpenedClause {
            index,
            region_end,
            stale,
            debugging,
            entry,
            from,
        })
    }
}

/// How [`Interp::clause_region`] left its clause.
enum ClauseExit {
    /// The clause is done and the counter goes to this op.
    At(u32),
    /// The `Flow` the enclosing range settles, and the op it is settled from.
    Settled(Flow, u32),
    /// An op handed the activity to another activation, and the region is
    /// parked until it comes back.
    Parked,
}

impl Interp {
    /// The rest of an [`Op::Clause`] or [`Op::CallingClause`] arm, from the
    /// region's state: its ops from `from`, and the clause boundary, answering
    /// where the clause left the counter as a [`ClauseExit`].
    ///
    /// Always inlined, so that the driver gets the whole clause in its own
    /// frame.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the region's state, which the caller holds as locals"
    )]
    fn clause_region(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        clause_pc: u32,
        index: usize,
        stale: bool,
        debugging: bool,
        entry: SteppedClause,
        end: u32,
        from: u32,
        // A `DO`/`LOOP` header's values, accumulated across the region's own
        // ops because they are not `ObjRef`s and so have no register to live
        // in: a bound is a `Number` and a budget is a count.
        header: &mut Option<LoopHeaderValues>,
        top: bool,
    ) -> Result<ClauseExit, Failure> {
        // The ops of this clause region, `[from, end)`, and where
        // they leave the counter.
        let (flow, next) = 'arm: {
            let park: Park = 'park: {
                let ran: Result<RegionEnd, Failure> = 'cold: {
                    // **The region answers an op index and nothing else.**
                    // Where a clause leaves the counter is the whole of what
                    // an ordinary one has to say, and carrying that in a
                    // `Result<RegionEnd, Failure>` costs a 24-byte value
                    // built and moved per clause. The two answers that do
                    // need one -- a `Flow` the enclosing range settles, and a
                    // failure -- leave through `'cold` instead, so the
                    // discriminant rides the program counter on the path
                    // every clause takes and the value exists only on the
                    // paths that have something to put in it.
                    let next: u32 = {
                        let Some(ops) = chunk.ops_in(from, end) else {
                            if from == u32::MAX
                                && let Some(failure) = self.take_trace_failure()
                            {
                                break 'cold Err(failure);
                            }
                            break 'cold Err(Loud::chunk_map_too_short().into());
                        };
                        match self.region_ops(
                            code, chunk, registers, source, index, stale, header, end, ops, top,
                        ) {
                            RegionExit::Done => end,
                            RegionExit::Next(next) => next,
                            RegionExit::Cold(ran) => break 'cold ran,
                            RegionExit::Park(park) => break 'park park,
                        }
                    };
                    // **The hot exit, and the whole point of the split.**
                    // `leave_clause`'s own fast path is this same question,
                    // so asking it here reaches the same answer without
                    // building the value that answer would travel in.
                    // `finish_plain_clause` discharges what is left of the
                    // boundary.
                    // **Interactive debug takes the cold exit**, whose pause
                    // comes before the boundary that delivers what the clause
                    // queued. Asked of the setting and not of `stale`:
                    // staleness heals -- the chunk is recompiled under the
                    // setting now in force -- so a skip count set at a pause
                    // would stop running down after the first clause.
                    // Measured: `trace -2` then suppressed every later clause
                    // instead of two.
                    if self.activity.pending_traps.is_empty() && !debugging && !self.clause_exits {
                        debug_assert!(
                            header.is_none(),
                            "a region ran to its end with header values that no `LoopRun` took"
                        );
                        self.finish_plain_clause(entry);
                        return Ok(ClauseExit::At(next));
                    }
                    Ok(RegionEnd::At(next))
                };
                // A header that failed leaves the values it had.
                *header = None;
                let Some(clause) = code.body.instructions.get(index) else {
                    return Err(Loud::chunk_map_too_short().into());
                };
                let ran = if debugging || self.activity.debug_stop_owed.is_some() {
                    self.debug_pause_in_region(ran, code, chunk, index, clause, source, clause_pc)
                } else {
                    ran
                };
                if ran.is_err() {
                    self.blame_failed_test(code, chunk, clause_pc, source);
                }
                break 'arm match self
                    .leave_stepped_clause(entry, code, index, clause, source, ran)?
                {
                    ClauseOutcome::Ran(region) => match region? {
                        // A promoted clause produces no `Flow` of its own:
                        // where it leaves the counter *is* its answer, which
                        // is what a jump op is for. Only its boundary can
                        // end the activation, and that is the `Ended` below.
                        RegionEnd::At(next) => return Ok(ClauseExit::At(next)),
                        // Settled against this range from the op past the
                        // region, which is where an absorbed `Flow::Next`
                        // continues -- the same position `pc + 1` is for an
                        // op that runs one clause and no more.
                        RegionEnd::Flowed(flow) => (flow, end),
                        RegionEnd::Answered(_) => {
                            return Err(Loud::op_not_driven("Answer outside a value region").into());
                        }
                    },
                    ClauseOutcome::Ended(exit) => (Flow::Exit(exit.value()), clause_pc),
                };
            };
            self.park_call(park, entry, clause_pc, end, index, stale, debugging);
            return Ok(ClauseExit::Parked);
        };
        Ok(ClauseExit::Settled(flow, next))
    }
}

impl Interp {
    /// One [`crate::ir::Op::PushArg`]: the register's value, or an omitted
    /// position, onto the argument stack.
    #[inline(never)]
    fn push_call_arg(&mut self, registers: RegFrame<'_>, src: u16) {
        let value = if src == Op::ARG_OMITTED {
            None
        } else {
            Some(registers.get(src))
        };
        self.activity.value_buffer.push(value);
    }

    /// A trace op's call: `traced` held for [`Interp::take_held_trace_failure`],
    /// answering whether it failed. The region loop takes the flag rather
    /// than the `Result`: measured by callgrind, the `Result` costs `nop`
    /// +6.5% and `assign` +4.3%.
    pub(crate) fn hold_trace_failure(&mut self, traced: Result<(), Failure>) -> bool {
        match traced {
            Ok(()) => false,
            Err(failure) => {
                self.held_trace_failure = Some(failure);
                true
            }
        }
    }

    /// The condition [`Interp::hold_trace_failure`] held.
    #[cold]
    #[inline(never)]
    pub(crate) fn take_held_trace_failure(&mut self) -> Failure {
        self.held_trace_failure
            .take()
            .expect("a trace op that failed held its condition")
    }

    /// [`Interp::trace_call_arg`] for its op.
    #[inline(never)]
    fn trace_call_arg_op(&mut self, registers: RegFrame<'_>, src: u16) -> bool {
        let traced = self.trace_call_arg(registers, src);
        self.hold_trace_failure(traced)
    }

    // The rare ops below (an intermediate trace line, a `>name` reference,
    // a `ns:name` class) read the node they name here, cold and out of line,
    // rather than in their `region_ops` arm, so that the lookup's code stays
    // out of the op loop that every clause runs through. A node id is the
    // compiler's, from this chunk's own body, so it is in range.

    /// [`Interp::trace_intermediate`] for its op, on the node the op names.
    #[cold]
    #[inline(never)]
    fn trace_intermediate_op(
        &mut self,
        code: &Code<'_>,
        node: ExprId,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let expr = code.body.expr(node);
        let traced = self.trace_intermediate(code, expr, value);
        if self.hold_trace_failure(traced) {
            return Err(self.take_held_trace_failure());
        }
        Ok(())
    }

    /// `Op::Reference`: the variable reference the op names.
    #[cold]
    #[inline(never)]
    fn reference_op(&mut self, code: &Code<'_>, node: ExprId) -> Result<ObjRef, Failure> {
        let NodeKind::VariableReference { symbol, stem } = *code.body.exprs.node(node).kind()
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        self.variable_reference(code, symbol, stem)
    }

    /// `Op::ClassAt`: the class the op's `namespace:name` node names.
    #[cold]
    #[inline(never)]
    fn class_at_op(&mut self, code: &Code<'_>, node: ExprId) -> Result<ObjRef, Failure> {
        let NodeKind::ClassResolver { namespace, name } = *code.body.exprs.node(node).kind() else {
            return Err(Loud::call_op_off_its_node().into());
        };
        self.resolve_class_at(code, namespace, name)
    }

    /// [`Interp::echo_symbol_read`] for its op.
    #[inline(never)]
    fn echo_symbol_read_op(&mut self, code: &Code<'_>, symbol: SymbolId, value: ObjRef) -> bool {
        let traced = self.echo_symbol_read(code, symbol, value);
        self.hold_trace_failure(traced)
    }

    /// [`Interp::echo_header_value`] for its op.
    #[inline(never)]
    fn echo_header_value_op(&mut self, role: crate::run::HeaderRole, value: ObjRef) -> bool {
        let traced = self.echo_header_value(role, value);
        self.hold_trace_failure(traced)
    }

    /// One [`crate::ir::Op::TraceArgument`]'s `>A>` line, its gate already
    /// answered by the caller.
    #[inline(never)]
    fn trace_call_arg(&mut self, registers: RegFrame<'_>, src: u16) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        if src == Op::ARG_OMITTED {
            self.trace_argument(indent, b"");
            return Ok(());
        }
        let value = registers.get(src);
        if let Some(rendered) = self.intermediate_text(value)? {
            self.trace_argument(indent, &rendered);
        }
        Ok(())
    }

    /// One [`crate::ir::Op::CallArgs`]: resolve the callee, then run it over
    /// the `argc` arguments its own ops left on the argument stack.
    #[inline(never)]
    fn run_call_args(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        node: ExprId,
        site: u16,
        argc: u16,
    ) -> Result<ObjRef, Failure> {
        match self.begin_call_args(code, chunk, node, site, argc)? {
            Started::Ran(value) => Ok(value),
            Started::Entered if self.activity.native_park.is_some() => {
                self.activity.depth -= 1;
                self.end_entered_keep(chunk, false);
                Err(self.refuse_unrooted_park())
            }
            Started::Entered => {
                let ended = self.run_entered(chunk);
                self.finish_function_op(ended)
            }
        }
    }

    /// [`Interp::run_call_args`] up to the point its callee's body would run.
    /// An entered callee keeps the call level it counted until
    /// [`Interp::finish_function_op`].
    #[inline(never)]
    fn begin_call_args(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        node: ExprId,
        site: u16,
        argc: u16,
    ) -> Result<Started<ObjRef>, Failure> {
        let Some(mark) = self
            .activity
            .value_buffer
            .len()
            .checked_sub(usize::from(argc))
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        // **A kept builtin is the one resolution that runs without the
        // spelling**: it dispatches through the row the site holds. Every
        // other resolution passes the name on, to a traceback line or the
        // security manager.
        let node = code.body.exprs.node(node).kind();
        let mut spelling: &[u8] = b"";
        let (resolved, keep) = match chunk.resolved_call(site, self.routine_generation) {
            Some(resolved) => {
                #[cfg(test)]
                count_call_site_hit();
                if !matches!(resolved, Resolved::Builtin(_)) {
                    let NodeKind::Call { target, .. } = *node else {
                        return Err(Loud::call_op_off_its_node().into());
                    };
                    spelling = call_target_name(code, target).0;
                }
                (resolved, None)
            }
            None => match *node {
                NodeKind::Call { target, .. } => {
                    let (name, search_labels) = call_target_name(code, target);
                    spelling = name;
                    // Read before resolving, which may give up the baton
                    // while it asks the API service: a routine table another
                    // activity writes meanwhile moves it past the answer.
                    let generation = self.routine_generation;
                    let resolved = self.resolve_call(name, search_labels)?;
                    (
                        resolved,
                        self.missed_site(chunk, site, resolved, generation),
                    )
                }
                NodeKind::QualifiedCall {
                    namespace, name, ..
                } => {
                    let namespace = code.symbols.name(namespace).as_bytes();
                    spelling = code.symbols.name(name).as_bytes();
                    (self.resolve_qualified_call(namespace, spelling)?, None)
                }
                _ => return Err(Loud::call_op_off_its_node().into()),
            },
        };
        if let Some(keep) = keep {
            return self.begin_kept_call_args(chunk, site, resolved, spelling, mark, keep);
        }
        let probe = 0u8;
        self.enter_call_level(&raw const probe)?;
        let started = if let Resolved::Builtin(target) = resolved
            && let Some(value) = self.precomputed_builtin(chunk, site, target)
        {
            self.activity.value_buffer.truncate(mark);
            Ok(Started::Ran(value))
        } else {
            self.begin_call_over_pushed_args(resolved, spelling, mark)
        };
        if !matches!(started, Ok(Started::Entered)) {
            self.activity.depth -= 1;
        }
        started
    }

    /// Both drivers have entered the call level and resolved the target.
    /// Keep the ordinary heap-limit checks and builtin completion protocol.
    fn precomputed_builtin(
        &mut self,
        chunk: &Chunk,
        site: u16,
        target: crate::builtin::BuiltinTarget,
    ) -> Option<ObjRef> {
        let answer = chunk.folded_call(site, target)?;
        if self.heap_limit.is_some() {
            return None;
        }
        self.activity.builtin_answered_nothing = false;
        self.serve_posted_halt();
        #[cfg(test)]
        FOLDED_CALLS.set(FOLDED_CALLS.get() + 1);
        Some(answer)
    }

    /// [`Interp::begin_call_args`] past a resolution its site is to keep
    /// once the call returns.
    #[cold]
    #[inline(never)]
    fn begin_kept_call_args(
        &mut self,
        chunk: &Chunk,
        site: u16,
        resolved: Resolved,
        spelling: &[u8],
        mark: usize,
        keep: SiteKeep,
    ) -> Result<Started<ObjRef>, Failure> {
        let probe = 0u8;
        if let Err(failure) = self.enter_call_level(&raw const probe) {
            self.end_site_keep(chunk, keep, false);
            return Err(failure);
        }
        let started = self.begin_kept_call_over_pushed_args(
            resolved,
            spelling,
            mark,
            chunk.call_site_slot(site),
            keep,
        );
        if !matches!(started, Ok(Started::Entered)) {
            self.activity.depth -= 1;
        }
        started
    }

    /// A function call op's value once its callee's body has ended `ended`,
    /// with the call level its start counted given back.
    fn finish_function_op(&mut self, ended: Result<Ended, Failure>) -> Result<ObjRef, Failure> {
        let value = self.finish_function(ended);
        self.activity.depth -= 1;
        value
    }

    /// One [`crate::ir::Op::CallNamed`] or [`crate::ir::Op::CallDynamic`]:
    /// resolve the callee, then run it over the arguments its own ops left on
    /// the argument stack.
    #[inline(never)]
    fn run_call_op(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
    ) -> Result<Flow, Failure> {
        let (started, base_indent) = self.begin_call_op(code, clause, chunk, registers, op)?;
        self.complete_site_subroutine(chunk, started, base_indent)
    }

    /// [`Interp::run_call_op`] up to the point its callee's body would run,
    /// and the indent its `RESULT` is settled at.
    #[inline(never)]
    fn begin_call_op(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
    ) -> Result<(Started<Ended>, usize), Failure> {
        match *op {
            Op::CallNamed { site, argc, .. } => {
                self.begin_call_named(code, clause, chunk, site, argc)
            }
            Op::CallDynamic { src, argc, .. } => self.begin_call_dynamic(registers, src, argc),
            _ => Err(Loud::call_op_off_its_node().into()),
        }
    }

    /// [`Interp::begin_call_op`] for an [`crate::ir::Op::CallDynamic`]: the
    /// name `Op::CallTarget` left in register `src`, searched for now that
    /// the arguments have run, labels first (r[instr.call.expr],
    /// r[instr.call.search]).
    fn begin_call_dynamic(
        &mut self,
        registers: RegFrame<'_>,
        src: u16,
        argc: u16,
    ) -> Result<(Started<Ended>, usize), Failure> {
        let Some(mark) = self
            .activity
            .value_buffer
            .len()
            .checked_sub(usize::from(argc))
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let name = self.to_text(registers.get(src)).to_vec();
        let resolved = self.resolve_call(&name, true)?;
        // Captured before the callee runs, which overwrites
        // `current_value_indent` with its own clauses'.
        let base_indent = self.activity.clause_state.current_value_indent;
        let started = self.begin_subroutine_over_pushed_args(resolved, &name, mark)?;
        Ok((started, base_indent))
    }

    /// [`Interp::begin_call_op`] for an [`crate::ir::Op::CallNamed`]: the
    /// callee off the site or the instruction's own name.
    fn begin_call_named(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        chunk: &Chunk,
        site: u16,
        argc: u16,
    ) -> Result<(Started<Ended>, usize), Failure> {
        let InstructionKind::Call(call) = &clause.kind else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let Some(mark) = self
            .activity
            .value_buffer
            .len()
            .checked_sub(usize::from(argc))
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let (name, literal) = match &**call {
            Call::Named { name, literal, .. } => (name, literal),
            Call::Qualified {
                namespace, name, ..
            } => {
                let namespace = code.symbols.name(*namespace).as_bytes();
                let name = code.symbols.name(*name).as_bytes();
                let resolved = self.resolve_qualified_call(namespace, name)?;
                let base_indent = self.activity.clause_state.current_value_indent;
                let started = self.begin_subroutine_over_pushed_args(resolved, name, mark)?;
                return Ok((started, base_indent));
            }
            _ => return Err(Loud::call_op_off_its_node().into()),
        };
        // The site's own kept answer, and the resolution when it has none.
        // The name comes off the instruction here rather than off a node,
        // which is why this op names no node where `Op::CallArgs` does.
        let generation = self.routine_generation;
        let (resolved, keep) = match chunk.resolved_call(site, generation) {
            Some(resolved) => {
                #[cfg(test)]
                count_call_site_hit();
                (resolved, None)
            }
            None => {
                let resolved = self.resolve_call(name, !*literal)?;
                (
                    resolved,
                    self.missed_site(chunk, site, resolved, generation),
                )
            }
        };
        // Captured before the callee runs, which overwrites
        // `current_value_indent` with its own clauses'.
        let base_indent = self.activity.clause_state.current_value_indent;
        if let Some(keep) = keep {
            let started = self.begin_kept_subroutine(chunk, site, resolved, name, mark, keep)?;
            return Ok((started, base_indent));
        }
        let started = self.begin_subroutine_over_pushed_args(resolved, name, mark)?;
        Ok((started, base_indent))
    }

    /// [`Interp::begin_call_named`]'s call for a resolution its site keeps
    /// once the call returns.
    #[cold]
    #[inline(never)]
    fn begin_kept_subroutine(
        &mut self,
        chunk: &Chunk,
        site: u16,
        resolved: Resolved,
        name: &[u8],
        mark: usize,
        keep: SiteKeep,
    ) -> Result<Started<Ended>, Failure> {
        let started = self.begin_subroutine_over_pushed_args(resolved, name, mark);
        self.site_call(chunk.call_site_slot(site), keep, SiteCall::of(&started));
        started
    }

    /// One [`Op::Send`] up to the point a Rexx body it enters would run, or
    /// the value its `dst` takes where it answered without entering one. An
    /// entered body keeps the call level this counted until
    /// [`Interp::finish_send_op`].
    #[inline(never)]
    fn begin_send_op(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
    ) -> Result<Started<ObjRef>, Failure> {
        let Op::Send {
            site, recv, argc, ..
        } = *op
        else {
            return self.begin_send_with_op(chunk, registers, op);
        };
        let (Some((name, memo)), Some(mark)) = (
            chunk.send_site(site),
            self.activity
                .value_buffer
                .len()
                .checked_sub(usize::from(argc)),
        ) else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let receiver = registers.get(recv);
        let probe = 0u8;
        self.enter_call_level(&raw const probe)?;
        let caller = self.caller();
        let mut values = std::mem::take(&mut self.activity.value_buffer);
        let started = self.begin_send_at(receiver, name, memo, &values[mark..], caller);
        values.truncate(mark);
        self.lend_stack(
            matches!(started, Ok(Started::Entered)) && self.activity.native_park.is_none(),
            values,
        );
        match started {
            Ok(Started::Entered) => Ok(Started::Entered),
            Ok(Started::Ran(sent)) => {
                self.activity.depth -= 1;
                self.deliver_sent(chunk, registers, op, sent)
                    .map(Started::Ran)
            }
            Err(failure) => {
                self.activity.depth -= 1;
                Err(failure)
            }
        }
    }

    /// One [`Op::Send`], a Rexx body it enters run on this Rust stack.
    #[inline(never)]
    fn run_send_op(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
    ) -> Result<(), Failure> {
        let value = match self.begin_send_op(chunk, registers, op)? {
            Started::Ran(value) => value,
            Started::Entered if self.activity.native_park.is_some() => {
                self.activity.depth -= 1;
                return Err(self.refuse_unrooted_park());
            }
            Started::Entered => {
                let ended = self.run_activation();
                return self.finish_sent(chunk, registers, op, ended);
            }
        };
        if let Op::Send { dst, .. } | Op::SendWith { dst, .. } = *op {
            registers.set(dst, value);
        }
        Ok(())
    }

    /// The [`Op::Send`] in front of op `at`, once the body it entered has
    /// ended `ended`.
    #[inline(never)]
    fn finish_send_op(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        at: u32,
        ended: Result<Ended, Failure>,
    ) -> Result<(), Failure> {
        let op = at
            .checked_sub(1)
            .and_then(|send| chunk.ops_in(send, at))
            .and_then(<[Op]>::first);
        let Some(op) = op else {
            return Err(Loud::chunk_map_too_short().into());
        };
        self.finish_sent(chunk, registers, op, ended)
    }

    /// The [`Op::Send`] in front of op `at`, whose activity parked and has
    /// woken with `sent`.
    fn deliver_woken_send(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        at: u32,
        sent: Result<Option<ObjRef>, Failure>,
    ) -> Result<(), Failure> {
        let op = at
            .checked_sub(1)
            .and_then(|send| chunk.ops_in(send, at))
            .and_then(<[Op]>::first);
        let Some(op) = op else {
            return Err(Loud::chunk_map_too_short().into());
        };
        self.activity.depth -= 1;
        let value = self.deliver_sent(chunk, registers, op, sent?)?;
        if let Op::Send { dst, .. } | Op::SendWith { dst, .. } = *op {
            registers.set(dst, value);
        }
        Ok(())
    }

    /// [`Interp::finish_send_op`] with the op in hand.
    fn finish_sent(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
        ended: Result<Ended, Failure>,
    ) -> Result<(), Failure> {
        let sent = self.finish_send(ended);
        self.activity.depth -= 1;
        let value = self.deliver_sent(chunk, registers, op, sent?)?;
        if let Op::Send { dst, .. } | Op::SendWith { dst, .. } = *op {
            registers.set(dst, value);
        }
        Ok(())
    }

    /// [`Op::Send`] `op`'s answer `sent` settled, and the `>M>` line it
    /// owes, and what its `dst` takes: the answer for a send in an
    /// expression, and `.nil` for the other forms, whose answer goes to
    /// `RESULT` or nowhere. The line comes before `RESULT` is settled.
    #[inline(always)]
    fn deliver_sent(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
        sent: Option<ObjRef>,
    ) -> Result<ObjRef, Failure> {
        let Op::Send { site, form, .. } = *op else {
            return self.deliver_sent_with(chunk, registers, op, sent);
        };
        self.deliver_answer(chunk, site, form, sent)
    }

    /// [`Interp::deliver_sent`] past the op: what a send at `site` that
    /// answered `sent` owes, delivered as `form` says.
    #[inline(always)]
    fn deliver_answer(
        &mut self,
        chunk: &Chunk,
        site: u32,
        form: SendForm,
        sent: Option<ObjRef>,
    ) -> Result<ObjRef, Failure> {
        if form == SendForm::Value && sent.is_none() {
            return Err(Raised::no_result(chunk.send_name(site).unwrap_or_default()).into());
        }
        if form == SendForm::Target {
            if let Some(answer) = sent {
                let indent = self.activity.clause_state.current_value_indent;
                let setter = chunk.send_name(site).unwrap_or_default();
                self.trace_target_answer(setter, answer, indent)?;
            }
            return Ok(ObjRef::NIL);
        }
        if let Some(value) = sent
            && self.tracing_intermediates()
        {
            self.trace_sent(chunk.send_name(site).unwrap_or_default(), value)?;
        }
        if form == SendForm::Value {
            return Ok(sent.unwrap_or(ObjRef::NIL));
        }
        self.settle_result(sent);
        Ok(ObjRef::NIL)
    }

    /// `RESULT` set to what a message instruction answered, `sent`.
    #[inline(always)]
    fn settle_result(&mut self, sent: Option<ObjRef>) {
        let slot = self.reserved_result_slot();
        let frame = self.activation().frame;
        // **A send that produced no value drops `RESULT`** rather than
        // leaving the previous one in place (r[instr.message.result]).
        match sent {
            Some(value) => {
                self.roots.activity_mut().push_temp(value);
                self.set_variable(frame, slot, value);
            }
            None => self.clear_variable(frame, slot),
        }
    }

    /// A loop's header test region at op `pc`, which a pass boundary jumped
    /// to: its clause counted and opened, as a clause region is, though its
    /// echo, line and indent are the boundary's. The region is handed back as
    /// a parked one, which the driver resumes at the op after
    /// [`Op::LoopTest`] the way it resumes a region a callee returned to.
    #[cold]
    #[inline(never)]
    fn loop_test_entry(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        source: Option<&ProgramSource>,
        pc: u32,
    ) -> Result<TestEntry, Failure> {
        let counted = match self.count_clause_against_deadline(true) {
            Ok(counted) => counted,
            Err(Failure::Slice) => return Ok(TestEntry::Slice),
            Err(failure) => return Err(failure),
        };
        let Some(&Op::LoopTest { index, end }) = chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first)
        else {
            return Err(Loud::op_not_driven("LoopTest").into());
        };
        match self.open_loop_test(code, source, counted)? {
            crate::run::TestOpen::Run(opened) => {
                #[cfg(test)]
                count_loop_test();
                let sink = self.chunk_trace();
                Ok(TestEntry::Region(ParkedCall {
                    clause_pc: pc,
                    at: pc + 1,
                    end,
                    index: usize::cast_from(index),
                    entry: self.enter_loop_test_clause(opened),
                    stale: chunk.trace().clause_echoes() != sink.clause_echoes(),
                    debugging: sink.debugging(),
                    header: None,
                    #[cfg(feature = "jit")]
                    jit: None,
                    deliver: Deliver::Exec,
                }))
            }
            crate::run::TestOpen::Done(flow) => Ok(TestEntry::Done(flow)),
        }
    }

    /// A failure of the region opened at `clause_pc`, blamed by the loop
    /// whose header test the region is ([`Op::LoopTest`]), and by nothing
    /// for any other region. A `GUARD ... WHEN` test the failure cut short
    /// ([`Op::GuardTest`]) ends here too.
    #[cold]
    #[inline(never)]
    fn blame_failed_test(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        clause_pc: u32,
        source: Option<&ProgramSource>,
    ) {
        if let Some(Op::LoopTest { .. }) = chunk
            .ops_in(clause_pc, clause_pc + 1)
            .and_then(<[Op]>::first)
        {
            self.blame_loop_test_failure(code, source);
        }
        // A `GUARD ... WHEN` whose condition failed before its test: the run
        // its `Op::Exec` filed ends, its watches withdrawn.
        if let Some(id) = self.running_activation().map(|activation| activation.id) {
            while self
                .activity
                .guard_tests
                .last()
                .is_some_and(|exec| exec.activation == id)
            {
                if let Some(exec) = self.activity.guard_tests.pop() {
                    self.end_guard_exec(exec);
                }
            }
        }
    }

    /// [`Op::LoopTested`]: the body's first op for another pass, or the
    /// region's answer, the loop's `Flow` once its frame is closed or a
    /// failure.
    #[cold]
    #[inline(never)]
    fn loop_tested_op(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        src: u16,
        list: bool,
    ) -> Result<u32, Result<RegionEnd, Failure>> {
        let value = registers.get(src);
        match self.loop_tested(code, source, chunk, registers, value, list) {
            Ok(crate::run::FlatStep::Body(op_body)) => Ok(op_body),
            Ok(crate::run::FlatStep::Done(flow)) => {
                self.activity.frames.pop();
                Err(Ok(RegionEnd::Flowed(flow)))
            }
            Err(failure) => Err(Err(failure)),
        }
    }

    /// [`Interp::begin_send_op`] for an [`Op::SendWith`]: a scoped send
    /// looks its method up from the class in its `scope` register, and a
    /// cascade from its receiver's.
    #[cold]
    #[inline(never)]
    fn begin_send_with_op(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
    ) -> Result<Started<ObjRef>, Failure> {
        let Op::SendWith {
            site,
            recv,
            argc,
            scope,
            ..
        } = *op
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let (Some((name, _)), Some(mark)) = (
            chunk.send_site(site),
            self.activity
                .value_buffer
                .len()
                .checked_sub(usize::from(argc)),
        ) else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let receiver = registers.get(recv);
        let probe = 0u8;
        self.enter_call_level(&raw const probe)?;
        let caller = self.caller();
        let mut values = std::mem::take(&mut self.activity.value_buffer);
        // Without the site's memo, which keeps `begin_send_at` to the one
        // caller an ordinary send's path inlines it into.
        let scope = (scope != Op::NO_SCOPE).then(|| registers.get(scope));
        let started = self.begin_send(receiver, name, scope, &values[mark..], caller);
        values.truncate(mark);
        self.lend_stack(
            matches!(started, Ok(Started::Entered)) && self.activity.native_park.is_none(),
            values,
        );
        match started {
            Ok(Started::Entered) => Ok(Started::Entered),
            Ok(Started::Ran(sent)) => {
                self.activity.depth -= 1;
                self.deliver_sent(chunk, registers, op, sent)
                    .map(Started::Ran)
            }
            Err(failure) => {
                self.activity.depth -= 1;
                Err(failure)
            }
        }
    }

    /// [`Interp::deliver_sent`] for an [`Op::SendWith`].
    #[cold]
    #[inline(never)]
    fn deliver_sent_with(
        &mut self,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        op: &Op,
        sent: Option<ObjRef>,
    ) -> Result<ObjRef, Failure> {
        let Op::SendWith {
            site, recv, form, ..
        } = *op
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        match form {
            SendForm::Cascade => self.deliver_cascade(chunk, registers.get(recv), site),
            // The receiver is the answer the instruction settles `RESULT`
            // to, the `>M>` line showing it as for a `~~` term
            // (r[instr.message.result]).
            SendForm::CascadeClause => {
                let receiver = self.deliver_cascade(chunk, registers.get(recv), site)?;
                self.settle_result(Some(receiver));
                Ok(ObjRef::NIL)
            }
            _ => self.deliver_answer(chunk, site, form, sent),
        }
    }

    /// [`Op::SendScope`]: the scope override `scope` of a send to `receiver`
    /// is a class, and one in the receiver's behaviour, checked in that order,
    /// both before the arguments run.
    #[inline(never)]
    fn check_send_scope(&mut self, receiver: ObjRef, scope: ObjRef) -> Result<(), Failure> {
        if !self.heap.is_class(scope) {
            return Err(Raised::scope_override_not_a_class().into());
        }
        self.validate_scope_override(receiver, Some(scope))
    }

    /// A `~~` send's delivery: it answers its receiver `receiver` in place
    /// of what the send answered, and the `>M>` line shows the receiver.
    #[cold]
    #[inline(never)]
    fn deliver_cascade(
        &mut self,
        chunk: &Chunk,
        receiver: ObjRef,
        site: u32,
    ) -> Result<ObjRef, Failure> {
        if self.tracing_intermediates() {
            self.trace_sent(chunk.send_name(site).unwrap_or_default(), receiver)?;
        }
        Ok(receiver)
    }

    /// The `>M>` line a send of `name` that answered `value` owes.
    #[cold]
    #[inline(never)]
    pub(crate) fn trace_sent(&mut self, name: &[u8], value: ObjRef) -> Result<(), Failure> {
        // Rooted across the rendering, which can run a `STRING` method.
        self.roots.activity_mut().push_temp(value);
        if let Some(rendered) = self.intermediate_text(value)? {
            let indent = self.activity.clause_state.current_value_indent;
            self.trace_message(indent, name, &rendered);
        }
        Ok(())
    }

    /// One [`Op::List`]: the array of the `argc` values on top of the argument
    /// stack, into `dst`, and the `>>>` line it owes.
    #[inline(never)]
    fn build_list(&mut self, registers: RegFrame<'_>, argc: u16, dst: u16) -> Result<(), Failure> {
        let Some(mark) = self
            .activity
            .value_buffer
            .len()
            .checked_sub(usize::from(argc))
        else {
            return Err(Loud::call_op_off_its_node().into());
        };
        let slots = self.activity.value_buffer.split_off(mark);
        let array = self.alloc_charged(
            correxxt_core::BehaviourId::ARRAY,
            correxxt_core::Body::array(slots),
        );
        registers.set(dst, array);
        if let Some(rendered) = self.result_text(array)? {
            let indent = self.activity.clause_state.current_value_indent;
            self.trace_result(indent, &rendered);
        }
        Ok(())
    }

    /// The debug pause a clause region owes on its cold exit, ahead of the
    /// clause boundary as the pause comes ahead of the trap check. `=` answers
    /// the region's own first op, or a loop test's `DO` clause, and a failure
    /// the pause raises is the clause's.
    #[cold]
    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the region's outcome, its clause and where it starts, and the chunk it is in"
    )]
    fn debug_pause_in_region(
        &mut self,
        ran: Result<RegionEnd, Failure>,
        code: &Code<'_>,
        chunk: &Chunk,
        index: usize,
        clause: &Instruction,
        source: Option<&ProgramSource>,
        clause_pc: u32,
    ) -> Result<RegionEnd, Failure> {
        // **A loop's header test in its test region** pauses as the
        // `DO`/`LOOP` clause on its first test, and not at all on a re-test:
        // the `END` takes no pause, and an `ITERATE` took its own once the
        // test had run (`Interp::escape_pause`). The `DO`'s own region,
        // which hands its first test on, leaves the pause to the test's.
        let mut again = clause_pc;
        if matches!(
            clause.kind,
            InstructionKind::Do(_) | InstructionKind::Loop(_)
        ) {
            let test_at = |pc: u32| {
                matches!(
                    chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first),
                    Some(Op::LoopTest { index: at, .. }) if usize::cast_from(*at) == index
                )
            };
            if test_at(clause_pc) {
                if !self.activity.tested_by_do {
                    return ran;
                }
                // `=` runs the whole `DO` clause again, as at its own pause.
                again = op_at(chunk, index)?;
            } else if let Ok(RegionEnd::At(next)) = &ran
                && test_at(*next)
            {
                return ran;
            }
        }
        // A call of the `TRACE` function that turned interactive tracing on
        // in this clause owes the stop at once, but not to an assignment,
        // which the first stop follows (`r[env.debugging.start]`).
        if self.activity.debug_stop_owed == Some(self.activation().id) {
            self.activity.debug_stop_owed = None;
            self.restore_clause_exits();
            if matches!(clause.kind, InstructionKind::Assignment { .. }) {
                return ran;
            }
        }
        let flow = match &ran {
            Ok(RegionEnd::At(_)) => None,
            Ok(RegionEnd::Flowed(flow)) => Some(flow),
            Ok(RegionEnd::Answered(_)) | Err(_) => return ran,
        };
        match self.debug_pause_after_clause(code, index, clause, source, flow) {
            Ok(Pause::Again) => Ok(RegionEnd::At(again)),
            Ok(Pause::Transfer(flow)) => Ok(RegionEnd::Flowed(flow)),
            // A `DO`/`LOOP` header owes no boundary of its own, but its traps
            // are checked after the header's pause as after any clause, so a
            // condition the pause's read queued is delivered here.
            Ok(Pause::Go)
                if matches!(
                    clause.kind,
                    InstructionKind::Do(_) | InstructionKind::Loop(_)
                ) && !self.activity.pending_traps.is_empty() =>
            {
                match self.deliver_pending_traps()? {
                    Some(exit) => Ok(RegionEnd::Flowed(Flow::Exit(exit.value()))),
                    None => ran,
                }
            }
            Ok(Pause::Go) => ran,
            Err(failure) => Err(failure),
        }
    }

    /// The value chunk `chunk` ([`crate::ir::compile_value`]) of an
    /// expression of `code`, run for the step function of the clause at
    /// `index` of the code that is running, which need not be `code`: a stored `ADDRESS ... WITH` redirection is read in the code it
    /// was stored from and evaluated for the command that issues it. It runs
    /// as [`Interp::run_kept_value_chunk`] runs it, and then gives back what
    /// the chunk took, since nothing runs it again.
    pub(crate) fn run_value_chunk(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        index: usize,
        source: Option<&ProgramSource>,
    ) -> Result<ObjRef, Failure> {
        let ran = self.run_kept_value_chunk(code, chunk, index, source);
        // Released on both paths, as `INTERPRET` releases its chunk's.
        self.heap
            .release_immortal(chunk.interned_values().collect());
        if !self.pinned_copies.is_empty() || self.site_hold_count != 0 {
            self.unpin_chunk_copies(chunk);
        }
        ran
    }

    /// A value chunk run by [`Interp::run_value`], in a
    /// register frame of its own, **keeping what the chunk took**: the
    /// literals it interned, the copies its call sites pin and their holds
    /// stay with the chunk, for a caller that keeps the chunk to run again
    /// and gives them back when it drops it.
    pub(crate) fn run_kept_value_chunk(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        index: usize,
        source: Option<&ProgramSource>,
    ) -> Result<ObjRef, Failure> {
        let Some(root) = chunk.value_regions().first().map(|region| region.root) else {
            return Err(Loud::value_region_missing().into());
        };
        let arena = self.roots.activity().frames();
        let registers = arena.reserve(chunk.registers);
        let ran = self.run_value(code, chunk, registers, index, root, source);
        arena.release(registers);
        ran
    }

    /// The value region of the slot rooted at `root`, run for the clause
    /// `clause` at `index`, answering the slot's value: a value chunk's whole
    /// stream ([`Interp::run_kept_value_chunk`]).
    ///
    /// **One run of the driver's own region loop**, over the region's ops,
    /// with that clause: the same loop, not a second one. A call or send
    /// inside it runs its callee on this Rust stack (`top` is false), so the
    /// run is pinned. It runs no CATCH clause: a failure goes back to its
    /// caller as its `Err`, and the clause that asked for the value is where
    /// a CATCH clause meets it, once. It leaves the construct frames and the
    /// temporaries as it found them, on both paths.
    pub(crate) fn run_value(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        index: usize,
        root: ExprId,
        source: Option<&ProgramSource>,
    ) -> Result<ObjRef, Failure> {
        let Some((start, end)) = chunk.value_region(root) else {
            return Err(Loud::value_region_missing().into());
        };
        #[cfg(test)]
        count_value_region_run();
        let frames = self.activity.frames.len();
        #[cfg(test)]
        let temps_before = self.roots.activity_mut().temps_len();
        let temps = self.roots.activity_mut().push_frame();
        let ran = pinned!(
            self,
            crate::pinning::PinKind::ValueRegion,
            self.value_region_ops(code, chunk, registers, index, start, end, source)
        );
        self.roots.activity_mut().pop_frame(temps);
        if self.activity.frames.len() > frames {
            self.unwind_frames(frames);
        }
        #[cfg(test)]
        record_value_region_end(
            ran.is_ok(),
            self.activity.frames.len() == frames
                && self.roots.activity_mut().temps_len() == temps_before,
        );
        ran
    }

    /// [`Interp::run_value`]'s region loop over the ops of `[from, end)`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the region's chunk and frame, its bounds, and the clause it runs for"
    )]
    #[inline(never)]
    fn value_region_ops(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        index: usize,
        from: u32,
        end: u32,
        source: Option<&ProgramSource>,
    ) -> Result<ObjRef, Failure> {
        let Some(ops) = chunk.ops_in(from, end) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        let stale = false;
        let ran: Result<RegionEnd, Failure> = 'cold: {
            let next: u32 = 'region: {
                let mut header: Option<LoopHeaderValues> = None;
                let _park: Park = 'park: {
                    match self.region_ops(
                        code,
                        chunk,
                        registers,
                        source,
                        index,
                        stale,
                        &mut header,
                        end,
                        ops,
                        false,
                    ) {
                        RegionExit::Done => {}
                        RegionExit::Next(next) => break 'region next,
                        RegionExit::Cold(ran) => break 'cold ran,
                        RegionExit::Park(park) => break 'park park,
                    }
                    break 'region end;
                };
                // A call op parks its region only on a root driver's level.
                break 'cold Err(Loud::op_not_driven("a park inside a value region").into());
            };
            Ok(RegionEnd::At(next))
        };
        match ran {
            Ok(RegionEnd::Answered(src)) => Ok(registers.get(src)),
            // Run off its end or jumped: the region the compiler built ends in
            // an op that answers, and holds no jump.
            Ok(RegionEnd::At(_) | RegionEnd::Flowed(_)) => {
                Err(Loud::op_not_driven("a value region that answers nothing").into())
            }
            Err(failure) => Err(failure),
        }
    }

    /// One [`Op::ListDecide`]: the `>>>` line of the item in register `src`
    /// and its test as a comma-list element (34.6 for a value that is not `0`
    /// or `1`, whatever the keyword). Where the item decides the list, `0` at
    /// a false item and `1` at a true last one, it leaves the list's value in
    /// `src` and answers true; it answers false where the next item's ops
    /// follow.
    #[inline(never)]
    fn list_decide_op(
        &mut self,
        registers: RegFrame<'_>,
        src: u16,
        last: bool,
    ) -> Result<bool, Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let holds = self.logical_list_item(registers.get(src), indent)?;
        if holds && !last {
            return Ok(false);
        }
        registers.set(src, crate::eval::logical(holds));
        Ok(true)
    }

    /// One [`Op::GuardTest`]: the test [`Interp::guard_test`] makes of the
    /// value in register `src`, and, where the condition is false, the ops
    /// of the clause from the `GUARD`'s [`Op::Exec`] at `exec`, which the
    /// region runs again.
    #[expect(
        clippy::too_many_arguments,
        reason = "the op's fields, and the chunk and frame it reads"
    )]
    #[inline(never)]
    fn guard_test_op<'c>(
        &mut self,
        chunk: &'c Chunk,
        registers: RegFrame<'_>,
        index: u32,
        src: u16,
        list: bool,
        exec: u32,
        end: u32,
    ) -> Result<Option<&'c [Op]>, Failure> {
        if self.guard_test(usize::cast_from(index), registers.get(src), list)? {
            return Ok(None);
        }
        match chunk.ops_in(exec, end) {
            Some(again) => Ok(Some(again)),
            None => Err(Loud::jump_out_of_range().into()),
        }
    }

    /// Runs the compiled `WHILE`/`UNTIL` condition `condition` of
    /// [`crate::ir::ChunkCode::conditions`] and answers its value, which it leaves in its
    /// register too. **The same ops, run the same way, as the region arms of
    /// the same names**: a condition holds nothing else, which `compile`
    /// checks as it emits one, and nothing here echoes, because a condition
    /// is kept here only where its clause echoes no values. A frame running
    /// a chunk compiled before native code first switched the trace runs it
    /// here under the setting switched to, which leaves out the lines
    /// `r[native.threads.trace.deviation.166]` names.
    pub(crate) fn run_condition(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        condition: ConditionOps,
    ) -> Result<ObjRef, Failure> {
        let Some(ops) = chunk.condition_ops(condition) else {
            return Err(Loud::op_not_driven("a loop condition outside the chunk").into());
        };
        #[cfg(test)]
        count_condition_run();
        for op in ops {
            match op {
                Op::Const { dst, konst } => {
                    let mut value = chunk.interned_konst(*konst);
                    if value == ObjRef::NIL {
                        let Some(bytes) = chunk.konst(*konst) else {
                            return Err(Loud::constant_out_of_range().into());
                        };
                        value = self.interned_literal(bytes);
                        chunk.remember_konst(*konst, value);
                    }
                    registers.set(*dst, value);
                }
                Op::LoadConstant { symbol, dst } => {
                    let mut value = chunk.interned_symbol(*symbol);
                    if value == ObjRef::NIL {
                        value = self.interned_literal(code.symbols.name(*symbol).as_bytes());
                        chunk.remember_symbol(*symbol, value);
                    }
                    registers.set(*dst, value);
                }
                Op::Load {
                    symbol,
                    read,
                    at,
                    dst,
                } => {
                    let at = at.resolved();
                    let value = match read {
                        SymbolRead::Simple => {
                            let (value, novalue) = match at {
                                Some(slot) => self.read_slot(code, *symbol, slot),
                                None => self.read_at(code, *symbol, None),
                            };
                            self.novalue_check(novalue, value)?;
                            value
                        }
                        SymbolRead::Stem
                        | SymbolRead::Compound
                        | SymbolRead::CompoundShared
                        | SymbolRead::Environment => {
                            self.read_symbol(code, Some(chunk), *read, *symbol, at)?
                        }
                    };
                    registers.set(*dst, value);
                }
                Op::Arith {
                    op,
                    hint,
                    lhs,
                    rhs,
                    dst,
                } => {
                    let left = registers.get(*lhs);
                    let right = registers.get(*rhs);
                    let mut quick = None;
                    if chunk.tries_small_int(*hint) {
                        quick = self.arith_small_int(*op, left, right);
                        if quick.is_none() {
                            chunk.saw_general(*hint);
                        }
                    }
                    let value = match quick {
                        Some(value) => value,
                        None => self.arith_general(*op, left, right)?,
                    };
                    registers.set(*dst, value);
                }
                Op::Binary {
                    op,
                    lhs,
                    rhs,
                    dst,
                    text,
                    // A condition's chain copies at every link rather than
                    // appending: `concat_onto` is the region arm's, and
                    // `apply_binary_op` keeps `fresh_concat` as every other
                    // concatenation does.
                    onto: _,
                } => {
                    let left = registers.get(*lhs);
                    let right = registers.get(*rhs);
                    let value = self.apply_binary_op(*op, *text, left, right)?;
                    registers.set(*dst, value);
                }
                Op::Prefix { op, src, dst } => {
                    let value = self.apply_prefix(*op, registers.get(*src))?;
                    registers.set(*dst, value);
                }
                other => return Err(Loud::op_not_driven(undriven_op_name(other)).into()),
            }
        }
        Ok(registers.get(condition.dst))
    }

    /// [`Interp::flat_loop_step_top`] for a flow that escaped to a flat
    /// loop's frame, with the pause a `LEAVE` or an `ITERATE` owes once the
    /// loop has taken it ([`Interp::escape_pause`]): here, or after the
    /// loop's test region where the step goes on to it.
    #[inline(never)]
    fn flat_loop_step_escaped(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        arrival: Flow,
    ) -> Result<crate::run::FlatStep, Failure> {
        let iterated = match &arrival {
            Flow::Iterate(_, origin) | Flow::Leave(_, origin) => Some(origin.index()),
            _ => None,
        };
        // The one boundary of a `LEAVE` or an `ITERATE` clause has run by now
        // (`Interp::leave_stepped_clause` for a `LEAVE`, the loop's re-test
        // for an `ITERATE`), so what its handlers queued waits for the next
        // clause's boundary; only what the debug pause queues is delivered here.
        let boundary_done = matches!(&arrival, Flow::Iterate(..) | Flow::Leave(..));
        let is_leave = matches!(&arrival, Flow::Leave(..));
        let paused_clause = self.save_clause_state();
        let indents = self
            .activity
            .flat_top
            .as_ref()
            .map(|flat| (flat.do_indent, flat.loop_indent));
        let step = self.flat_loop_step_top(code, source, chunk, registers, arrival, |it| {
            it.count_clause_against_deadline(false)
        })?;
        let Some(index) = iterated else {
            return Ok(step);
        };
        let pause = crate::run::EscapePause {
            index,
            is_leave,
            boundary_done,
            paused_clause,
            indents,
        };
        // An `ITERATE` whose re-test is the loop's test region pauses once
        // that region has run it, as one whose loop ran the test here does.
        if let Some(flat) = self.activity.flat_top.as_deref_mut()
            && flat.tests_in_region(&step)
        {
            flat.escape_pause = Some(Box::new(pause));
            return Ok(step);
        }
        self.escape_pause(chunk, pause, step)
    }

    /// The pause a `LEAVE` or an `ITERATE` (`pause`) owes once its loop has
    /// taken it and stepped to `step`, and the boundary that delivers what
    /// the pause queued. `=` runs the instruction again.
    pub(crate) fn escape_pause(
        &mut self,
        chunk: &Chunk,
        pause: crate::run::EscapePause,
        step: crate::run::FlatStep,
    ) -> Result<crate::run::FlatStep, Failure> {
        let crate::run::EscapePause {
            index,
            is_leave,
            boundary_done,
            paused_clause,
            indents,
        } = pause;
        if !matches!(
            step,
            crate::run::FlatStep::Body(_) | crate::run::FlatStep::Done(Flow::Goto(_))
        ) {
            return Ok(step);
        }
        // The pause, and the boundary that delivers what it queued, belong to
        // the `LEAVE`/`ITERATE` clause and not to the step's re-echo.
        let stepped = self.save_clause_state();
        self.restore_clause_state(paused_clause);
        let queued_before_pause = self.activity.pending_traps.len();
        match self.debug_pause_instruction()? {
            Pause::Go => {}
            Pause::Again => {
                // The clause is echoed again at the indent of the loop level
                // it reached: the body's for an `ITERATE`, the `DO`'s for a
                // `LEAVE`.
                if let Some((do_indent, loop_indent)) = indents {
                    self.activity.replace_rerun_indent(Some(if is_leave {
                        do_indent
                    } else {
                        loop_indent
                    }));
                }
                return Ok(match step {
                    crate::run::FlatStep::Body(_) => {
                        crate::run::FlatStep::Body(op_at(chunk, index)?)
                    }
                    crate::run::FlatStep::Done(_) => crate::run::FlatStep::Done(Flow::Goto(index)),
                });
            }
            Pause::Transfer(flow) => {
                if let crate::run::FlatStep::Body(_) = step {
                    self.close_flat_top();
                }
                return Ok(crate::run::FlatStep::Done(flow));
            }
        }
        let exit = if self.activity.pending_traps.is_empty()
            || (boundary_done && self.activity.pending_traps.len() == queued_before_pause)
        {
            None
        } else {
            // Its handlers run at the loop's indent: the body's for a pass
            // that goes on, the `DO`'s for a loop that ended.
            if let Some((do_indent, loop_indent)) = indents {
                self.activity.clause_state.current_value_indent = match step {
                    crate::run::FlatStep::Body(_) => loop_indent,
                    crate::run::FlatStep::Done(_) => do_indent,
                };
            }
            self.deliver_pending_traps()?
        };
        self.restore_clause_state(stepped);
        match exit {
            None => Ok(step),
            Some(exit) => {
                if let crate::run::FlatStep::Body(_) = step {
                    self.close_flat_top();
                }
                Ok(crate::run::FlatStep::Done(Flow::Exit(exit.value())))
            }
        }
    }

    /// Parks the clause region `park` stopped at, for its callee to run:
    /// everything [`Interp::ops_loop`] needs to go on from `park.at`.
    #[expect(
        clippy::too_many_arguments,
        reason = "every argument is one the driver already holds for the clause it has open"
    )]
    #[inline(always)]
    fn park_call(
        &mut self,
        park: Park,
        entry: SteppedClause,
        clause_pc: u32,
        end: u32,
        index: usize,
        stale: bool,
        debugging: bool,
    ) {
        let Park {
            at,
            header,
            deliver,
        } = park;
        self.activity.parked_calls.push(ParkedCall {
            clause_pc,
            at,
            end,
            index,
            entry,
            stale,
            debugging,
            header,
            #[cfg(feature = "jit")]
            jit: None,
            deliver,
        });
    }

    /// An [`Op::Exec`] outcome other than `Done`, as its region's answer, or,
    /// where the region parks at the op, how it resumes. An instruction that
    /// parked its activity at a level of a root driver (`top`) that nothing
    /// pins parks the region, and the op runs the instruction again once the
    /// activity wakes. Anywhere else a park is a pinned wait, after which the
    /// instruction runs again, a `GUARD` through `exec_guard`, which can
    /// answer that its condition's ops are to run next, and anything else
    /// through `exec_instruction`. A split is recorded on the replying activation
    /// and served at the next countdown visit, which this makes the next
    /// clause boundary. A `FORWARD` is sent by [`Interp::begin_forward`].
    #[cold]
    #[inline(never)]
    fn exec_suspends(
        &mut self,
        mut outcome: ExecOutcome,
        top: bool,
        code: &Code<'_>,
        index: usize,
        clause: &Instruction,
        source: Option<&ProgramSource>,
    ) -> Suspended {
        while let ExecOutcome::Park(reason) = outcome {
            if top && self.activity.pin_depth == 0 {
                self.park_instruction(reason);
                return Suspended::Parked;
            }
            if let Some(failure) = self.pinned_wait(reason) {
                self.abandon_guard_exec();
                return Suspended::Region(Err(failure));
            }
            outcome = match pinned!(
                self,
                crate::pinning::PinKind::OpExec,
                match &clause.kind {
                    InstructionKind::Guard(guard) => self.exec_guard(index, guard),
                    _ => self.exec_instruction(code, index, clause, source, false),
                }
            ) {
                Ok(outcome) => outcome,
                Err(failure) => return Suspended::Region(Err(failure)),
            };
        }
        Suspended::Region(match outcome {
            ExecOutcome::Done(flow) => Ok(RegionEnd::Flowed(flow)),
            ExecOutcome::Proceed => return Suspended::Proceed,
            ExecOutcome::Forward(send) => {
                debug_assert!(top, "a FORWARD ran in a value region");
                return self.begin_forward(*send);
            }
            ExecOutcome::Interpret(text) => {
                debug_assert!(top, "an INTERPRET ran in a value region");
                self.activity.entering_text = Some(text);
                return Suspended::Text;
            }
            ExecOutcome::Park(_) => unreachable!("the loop above runs every park"),
            ExecOutcome::Split(value, prepared) => {
                #[cfg(test)]
                count_exec_split();
                self.activation_mut().replied = Some(Box::new(crate::activation::Replied {
                    value,
                    continuation: None,
                    prepared: Some(prepared),
                }));
                self.activity.splits_owed += 1;
                self.clause_countdown = 1;
                Ok(RegionEnd::Flowed(Flow::Next))
            }
        })
    }

    /// A `FORWARD`'s send, on a root driver's level: a value region, the one
    /// place a region runs elsewhere, holds an expression's ops alone. A Rexx
    /// body it enters runs as this driver's next level, as an [`Op::Send`]'s
    /// does, so a park inside it is not pinned under the forwarding clause; the
    /// forwarding activation stays on the chain below it, marked forwarded,
    /// until [`Interp::settle_forwarded`] takes the answer.
    #[cold]
    #[inline(never)]
    fn begin_forward(&mut self, send: crate::run::ForwardSend) -> Suspended {
        let crate::run::ForwardSend {
            target,
            message,
            start_scope,
            mark,
            continue_,
            indent,
        } = send;
        let caller = self.caller();
        let mut values = std::mem::take(&mut self.activity.value_buffer);
        let started = self.begin_send(target, &message, start_scope, &values[mark..], caller);
        values.truncate(mark);
        self.lend_stack(
            matches!(started, Ok(Started::Entered)) && self.activity.native_park.is_none(),
            values,
        );
        match started {
            Ok(Started::Entered) if continue_ => Suspended::ForwardContinue,
            Ok(Started::Entered) => Suspended::ForwardReturn,
            Ok(Started::Ran(sent)) => Suspended::Region(
                self.settle_forwarded(sent, continue_, indent)
                    .map(RegionEnd::Flowed),
            ),
            Err(failure) => Suspended::Region(Err(failure)),
        }
    }

    /// The level [`Interp::drive`] has just taken back, run on from
    /// `parked`, a `FORWARD` whose target's body has ended `ended`. Reached
    /// through [`Interp::resume_region`], so that the driver loop every call
    /// op resumes through keeps its two-way dispatch on [`Deliver`].
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[cold]
    #[inline(never)]
    fn resume_forward(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        ended: Result<Ended, Failure>,
    ) -> Result<Exit, Failure> {
        let sent = self.finish_send(ended);
        let ran = self.settle_parked_forward(parked.deliver, sent);
        self.leave_parked(code, chunk, registers, source, base, len, parked, ran)
    }

    /// The `FORWARD` a parked region answers through `deliver`, given what
    /// its send answered.
    fn settle_parked_forward(
        &mut self,
        deliver: Deliver,
        sent: Result<Option<ObjRef>, Failure>,
    ) -> Result<RegionEnd, Failure> {
        let continue_ = matches!(deliver, Deliver::ForwardContinue);
        let indent = self.activity.clause_state.current_value_indent;
        sent.and_then(|sent| self.settle_forwarded(sent, continue_, indent))
            .map(RegionEnd::Flowed)
    }

    /// Closes the innermost `SELECT` branch if it runs out at `pc`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the range `settle` absorbs against, and every argument is one the driver \
                  already holds"
    )]
    fn leave_ended_select_branch(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        base: usize,
        pc: u32,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
    ) -> Result<BranchEnd, Failure> {
        if self.activity.frames.len() <= base {
            return Ok(BranchEnd::None);
        }
        let Some(frame) = self.activity.frames.pop_if(|frame| pc >= frame.op_end) else {
            return Ok(BranchEnd::None);
        };
        let frame = match frame.kind {
            FrameKind::Select(frame) => frame,
            // Running off the block's end leaves it: its `END` is the next
            // clause.
            FrameKind::Block(_) => return Ok(BranchEnd::None),
            FrameKind::Loop => {
                return Err(Loud::op_not_driven("a loop frame ran off its own end").into());
            }
            FrameKind::Guard(_) => {
                return Err(Loud::op_not_driven("a guard frame ran off its own end").into());
            }
        };
        let flow = self.leave_branch(code, source, &frame, Flow::Next)?;
        Ok(
            match self.settle(code, chunk, registers, base, flow, pc, start, end, source)? {
                Settled::At(target) => BranchEnd::At(target),
                Settled::Escaped(other) => BranchEnd::Escaped(other),
            },
        )
    }
}

impl Level {
    /// What it runs from.
    fn chunk(&self) -> &Chunk {
        match self {
            Level::Body(level) => &level.chunk,
            Level::Text(text) => &text.chunk,
        }
    }
}

impl Interp {
    /// Runs `root`'s body for the activation on top of the stack, and the
    /// body of every callee a call op of a driven region enters, on this one
    /// Rust frame.
    pub(crate) fn drive(&mut self, root: Level) -> Result<Ended, Failure> {
        // Once a second activity exists, a slice may end at any clause of
        // this driver, and only a pinned frame defers it.
        debug_assert!(
            self.activity.pin_depth > 0 || self.activities_spawned() == 0,
            "a nested driver runs under no pinned frame"
        );
        // The caller's pushed arguments are lent out: every clause of the
        // body empties the buffer.
        let lent = std::mem::take(&mut self.activity.value_buffer);
        let driven = self.drive_from(DriveStart::Level(root), false);
        self.activity.value_buffer = lent;
        match driven? {
            Driven::Ended(ended) => Ok(ended),
            Driven::Text(_) => Err(Loud::text_off_its_clause().into()),
            Driven::Parked(_) | Driven::Sliced { .. } => Err(Loud::scheduler_inconsistency(
                "a wait outside every root driver and pinned frame",
            )
            .into()),
        }
    }

    /// [`Interp::drive`] for `text`, a line typed at an interactive pause: the
    /// pause waits for its `Flow` on this Rust stack.
    pub(crate) fn drive_text(&mut self, text: Box<crate::run::Text>) -> Result<Flow, Failure> {
        let lent = std::mem::take(&mut self.activity.value_buffer);
        let driven = self.drive_from(DriveStart::Level(Level::Text(text)), false);
        self.activity.value_buffer = lent;
        match driven? {
            Driven::Text(flow) => Ok(flow),
            Driven::Ended(_) => Err(Loud::text_off_its_clause().into()),
            Driven::Parked(_) | Driven::Sliced { .. } => Err(Loud::scheduler_inconsistency(
                "a wait outside every root driver and pinned frame",
            )
            .into()),
        }
    }

    /// [`Interp::drive`] from `start`. Where `parkable`, this is the running
    /// activity's root driver and a primitive method's park parks it.
    pub(crate) fn drive_from(
        &mut self,
        start: DriveStart,
        parkable: bool,
    ) -> Result<Driven, Failure> {
        let outer = std::mem::replace(&mut self.activity.driver_pins, self.activity.pin_depth);
        let driven = self.drive_levels(start, parkable);
        self.activity.driver_pins = outer;
        driven
    }

    /// [`Interp::drive_from`]'s loop.
    fn drive_levels(&mut self, start: DriveStart, parkable: bool) -> Result<Driven, Failure> {
        #[cfg(test)]
        count_run_chunk_entry();

        let arena = self.roots.activity().frames();
        let (floor, mut level, mut temps, mut registers, mut base, mut next, mut callee) =
            match start {
                DriveStart::Level(root) => {
                    // Truncated on the way out of each level, so a temp its
                    // chunk leaks does not outlive it.
                    let temps = self.roots.activity_mut().push_frame();
                    let registers = arena.reserve(root.chunk().registers);
                    (
                        self.activity.parked_levels.len(),
                        root,
                        temps,
                        registers,
                        self.activity.frames.len(),
                        Next::Body,
                        Ok(END_OF_BODY),
                    )
                }
                DriveStart::Woken { floor, sent } => {
                    let Some(ParkedLevel {
                        level: Some(level),
                        registers,
                        temps,
                        base,
                    }) = self.activity.parked_levels.pop()
                    else {
                        return Err(Loud::op_not_driven("a parked level").into());
                    };
                    (
                        floor,
                        level,
                        temps,
                        arena.unpark(registers),
                        base,
                        Next::Woken,
                        sent.map(Ended::Returned),
                    )
                }
                DriveStart::Sliced { floor, at } => {
                    let Some(ParkedLevel {
                        level: Some(level),
                        registers,
                        temps,
                        base,
                    }) = self.activity.parked_levels.pop()
                    else {
                        return Err(Loud::op_not_driven("a parked level").into());
                    };
                    (
                        floor,
                        level,
                        temps,
                        arena.unpark(registers),
                        base,
                        Next::Sliced(at),
                        Ok(END_OF_BODY),
                    )
                }
            };
        // What a text answered, for the `INTERPRET` clause that resumes.
        let mut answered: Result<Flow, Failure> = Ok(Flow::Next);
        loop {
            let left = 'level: {
                let chunk = level.chunk();
                let (code, source, is_text) = match &level {
                    Level::Body(level) => (
                        body_of(&level.program, level.selector).map(|body| Code {
                            body,
                            symbols: &level.program.symbols,
                            plan: Some(&level.plan),
                        }),
                        Some(&level.program.source),
                        false,
                    ),
                    Level::Text(text) => (
                        Some(Code {
                            body: &text.fragment.body,
                            symbols: &text.fragment.symbols,
                            plan: Some(&text.plan),
                        }),
                        Some(&text.fragment.source),
                        true,
                    ),
                };
                loop {
                    // Whether the body ended by running off its end rather
                    // than at an `EXIT`, `RETURN` or error.
                    let mut ran_off = false;
                    let ended: Result<Ended, Failure> = 'ended: {
                        let Some(code) = &code else {
                            break 'ended Err(Loud::missing_body().into());
                        };
                        let len = code.body.instructions.len();
                        loop {
                            let ran = match next {
                                // A text runs on the activation of the clause
                                // it belongs to, which is stopped there, so it
                                // starts at its own first op. The frames below
                                // `base` belong to the levels under it, and
                                // every check stops there, so an escaping
                                // `Flow` meets exactly the constructs the text
                                // opened, in the order it opened them.
                                Next::Body if is_text => {
                                    let Some(at) = chunk.op_at(0) else {
                                        break 'ended Err(Loud::chunk_map_too_short().into());
                                    };
                                    #[cfg(test)]
                                    record_frame_floor(base);
                                    self.ops_loop_steady(
                                        code, chunk, registers, at, 0, len, source, base, NO_GRANT,
                                        None,
                                    )
                                }
                                // The activation's own `pc` is where a body is entered at -- `0`
                                // for a program, a label's index for a `CALL`, a handler's for a
                                // trap -- and `apply_flow` is what moves it afterwards.
                                Next::Body if self.activation().pc >= len => {
                                    // A body with no clause serves its
                                    // method's pending reserve here.
                                    if !self.activity.guard_waits.is_empty() {
                                        match self.serve_guard_wait(parkable) {
                                            Ok(()) => {}
                                            Err(Failure::Slice) => {
                                                let entry = self.activation().pc;
                                                let Some(at) = chunk.op_at(entry) else {
                                                    break 'ended Err(
                                                        Loud::chunk_map_too_short().into()
                                                    );
                                                };
                                                break 'level Left::Sliced(at);
                                            }
                                            Err(failure) => break 'ended Err(failure),
                                        }
                                    }
                                    // The end is reached below, as a body
                                    // whose last clause ran reaches it. A
                                    // SIGNAL to a trailing label comes here,
                                    // and no block holds that label: the
                                    // traceback names it either way, and no
                                    // probe made its indent differ, since the
                                    // close runs at the owner level.
                                    Ok(Exit::Flow(Flow::Next))
                                }
                                Next::Body => {
                                    let entry = self.activation().pc;
                                    let Some(at) = chunk.op_at(entry) else {
                                        break 'ended Err(Loud::chunk_map_too_short().into());
                                    };
                                    #[cfg(test)]
                                    record_frame_floor(base);
                                    // `[0, len]` is the whole body, so every `Goto` a clause of it
                                    // produces is absorbed here and only the flows that end or
                                    // redirect the activation come back.
                                    match self.grant_for(code, chunk, at) {
                                        Some(grant) => self.ops_loop_steady(
                                            code, chunk, registers, at, 0, len, source, base,
                                            grant, None,
                                        ),
                                        None => self.ops_loop_granting(
                                            code, chunk, registers, at, 0, len, source, base,
                                        ),
                                    }
                                }
                                Next::At(at) => self.ops_loop_steady(
                                    code, chunk, registers, at, 0, len, source, base, NO_GRANT,
                                    None,
                                ),
                                // As `Next::Body` enters, from the clause the
                                // slice left: the permission is still pending
                                // where that clause is the body's first.
                                Next::Sliced(at) => {
                                    // The clause was counted when the slice
                                    // ended at it.
                                    self.clause_countdown += 1;
                                    let grant = if is_text {
                                        Some(NO_GRANT)
                                    } else {
                                        self.grant_for(code, chunk, at)
                                    };
                                    match grant {
                                        Some(grant) => self.ops_loop_steady(
                                            code, chunk, registers, at, 0, len, source, base,
                                            grant, None,
                                        ),
                                        None => self.ops_loop_granting(
                                            code, chunk, registers, at, 0, len, source, base,
                                        ),
                                    }
                                }
                                Next::Resume => {
                                    let ended = std::mem::replace(&mut callee, Ok(END_OF_BODY));
                                    match self.activity.parked_calls.pop() {
                                        Some(parked) => match parked.deliver {
                                            Deliver::Flow(base_indent) => self.resume_call(
                                                code,
                                                chunk,
                                                registers,
                                                source,
                                                base,
                                                len,
                                                parked,
                                                base_indent,
                                                ended,
                                            ),
                                            Deliver::Register(_)
                                            | Deliver::Send
                                            | Deliver::Exec
                                            | Deliver::ForwardReturn
                                            | Deliver::ForwardContinue => self.resume_region(
                                                code, chunk, registers, source, base, len, parked,
                                                ended,
                                            ),
                                            Deliver::Text => {
                                                let ran = std::mem::replace(
                                                    &mut answered,
                                                    Ok(Flow::Next),
                                                )
                                                .map(RegionEnd::Flowed);
                                                self.leave_interpret(
                                                    code, chunk, registers, source, base, len,
                                                    parked, ran,
                                                )
                                            }
                                        },
                                        None => Err(Loud::op_not_driven("a parked call").into()),
                                    }
                                }
                                Next::Woken => {
                                    let sent = std::mem::replace(&mut callee, Ok(END_OF_BODY))
                                        .map(Ended::value);
                                    match self.activity.parked_calls.pop() {
                                        Some(parked) => self.resume_woken(
                                            code, chunk, registers, source, base, len, parked, sent,
                                        ),
                                        None => Err(Loud::op_not_driven("a parked call").into()),
                                    }
                                }
                            };
                            #[cfg(feature = "jit")]
                            if matches!(ran, Ok(Exit::Parked)) {
                                self.count_loop_park(base);
                            }
                            let flow = match ran {
                                // A text answers its clause, whose activation
                                // owns the traps.
                                ran @ (Ok(Exit::Flow(_)) | Err(_)) if is_text => {
                                    match self
                                        .leave_text(code, chunk, registers, source, base, len, ran)
                                    {
                                        TextStep::At(at) => {
                                            next = Next::At(at);
                                            continue;
                                        }
                                        TextStep::Ended(ended) => break 'level Left::Text(ended),
                                    }
                                }
                                Ok(Exit::Flow(flow)) => flow,
                                Ok(Exit::At(at)) => {
                                    next = Next::At(at);
                                    continue;
                                }
                                Ok(Exit::Slice(at)) => {
                                    if self.split_due() {
                                        let Level::Body(level) = &level else {
                                            break 'ended Err(Loud::text_off_its_clause().into());
                                        };
                                        break 'ended self
                                            .split_level(level, registers, base, at)
                                            .map(|()| END_OF_BODY);
                                    }
                                    debug_assert!(
                                        parkable,
                                        "a slice ended in a driver no pinned frame counts"
                                    );
                                    if parkable {
                                        break 'level Left::Sliced(at);
                                    }
                                    next = Next::Sliced(at);
                                    continue;
                                }
                                Ok(Exit::Parked) if self.activity.native_park.is_some() => {
                                    if parkable {
                                        break 'level Left::Parked;
                                    }
                                    callee = Err(self.refuse_unrooted_park());
                                    next = Next::Woken;
                                    continue;
                                }
                                Ok(Exit::Parked) => match self.callee_level(&level) {
                                    Ok(None) => {
                                        self.activity.parked_levels.push(ParkedLevel {
                                            level: None,
                                            registers: arena.park(registers),
                                            temps,
                                            base,
                                        });
                                        temps = self.roots.activity_mut().push_frame();
                                        registers = arena.reserve(chunk.registers);
                                        base = self.activity.frames.len();
                                        next = Next::Body;
                                        #[cfg(test)]
                                        count_run_chunk_entry();
                                        #[cfg(test)]
                                        count_stackless_entry();
                                        continue;
                                    }
                                    Ok(Some(entered)) => break 'level Left::Entered(entered),
                                    // The callee's body never ran, and its caller
                                    // resumes with the failure.
                                    Err(failure) => {
                                        callee = Err(failure);
                                        next = Next::Resume;
                                        continue;
                                    }
                                },
                                // `offer_to_trap` answers `Flow::Signal` for a trap that
                                // fired and `Flow::Exit` for a handler that ended the
                                // program, never `Flow::Next`, so a trapped condition
                                // redirects this loop rather than ending it.
                                Err(failure) => {
                                    // A CATCH clause of a block this level has open
                                    // comes before the level's traps
                                    // (`r[instr.catch.precedence]`).
                                    let left = match self.catch_failure(code, source, base, failure)
                                    {
                                        Ok(Caught::At(at)) => {
                                            next = Next::At(at);
                                            continue;
                                        }
                                        // A handler's EXIT leaves through the
                                        // FINALLY clauses of the blocks still
                                        // open, as any EXIT does
                                        // (`r[instr.finally.runs]`).
                                        Ok(Caught::Exit(value)) => match self.settle(
                                            code,
                                            chunk,
                                            registers,
                                            base,
                                            Flow::Exit(value),
                                            0,
                                            0,
                                            len,
                                            source,
                                        ) {
                                            Ok(Settled::At(at)) => {
                                                next = Next::At(at);
                                                continue;
                                            }
                                            Ok(Settled::Escaped(flow)) => Ok(flow),
                                            Err(failure) => Err(failure),
                                        },
                                        Err(failure) => Err(failure),
                                    };
                                    match left {
                                        Ok(flow) => flow,
                                        Err(failure) => {
                                            // A `Flow` that left through `settle` has
                                            // already popped every frame this level
                                            // opened, so this fires only where a
                                            // `Failure` unwound past them.
                                            if self.activity.frames.len() > base {
                                                self.unwind_frames(base);
                                            }
                                            match self.offer_to_trap(failure) {
                                                Ok(flow) => flow,
                                                Err(failure) => break 'ended Err(failure),
                                            }
                                        }
                                    }
                                }
                            };
                            // `Flow::Next` is `ops_loop` reaching the end of its
                            // range, and the range here is the whole body -- so
                            // it is the end of the body itself rather than one
                            // clause finishing, and there is no `pc` to advance.
                            // Everything else is a flow the activation itself
                            // owns; a `Signal` writes the `pc` that `Next::Body`
                            // then reads back.
                            //
                            // An internal routine running off the end of its
                            // code is an `EXIT`, whose 98.953 the routine's own
                            // traps are offered first, as any clause's error is
                            // (`r[instr.finally.dynamic]`).
                            let mut flow = if matches!(flow, Flow::Next) {
                                match self.finally_left_at_end(code, source) {
                                    Ok(()) => {
                                        ran_off = true;
                                        break 'ended Ok(END_OF_BODY);
                                    }
                                    Err(failure) => match self.offer_to_trap(failure) {
                                        Ok(trapped) => trapped,
                                        Err(failure) => break 'ended Err(failure),
                                    },
                                }
                            } else {
                                flow
                            };
                            loop {
                                match self.apply_flow(code, source, flow) {
                                    Ok(Some(ended)) => break 'ended Ok(ended),
                                    Ok(None) => break,
                                    // A `LEAVE` or `ITERATE` that matched nothing raises
                                    // 28.x here, and it is trapped like any clause's error.
                                    Err(failure) => match self.offer_to_trap(failure) {
                                        Ok(trapped) => flow = trapped,
                                        Err(failure) => break 'ended Err(failure),
                                    },
                                }
                            }
                            next = Next::Body;
                        }
                    };
                    // Read only by a `<I<` line, which a body owes once it
                    // has announced `>I>` or may still be made to: one whose
                    // entry is `Pending` or `Spent` here owes none, so it
                    // allocates no cold part for the flag.
                    if ran_off
                        && !matches!(
                            self.activation().trace_entry(),
                            crate::activation::TraceEntry::Pending
                                | crate::activation::TraceEntry::Spent
                        )
                    {
                        self.activation_mut().cold_mut().ran_off = true;
                    }
                    // A replied activation's table goes with it to the
                    // continuation, which closes it where the rest of the
                    // body ends, so a close that fails is an error after the
                    // `REPLY` and its caller is left alone
                    // (`r[env.security.stream.close.reply]`). That is where
                    // the split ran, or where the body ran off its end with
                    // no clause after the `REPLY`. A `CALL ON` handler the
                    // `REPLY` clause queued that exits or fails ends the
                    // method before its split, and the table is closed here,
                    // after any FINALLY clause it left, which makes no split
                    // ([`Interp::ending_before_split`]).
                    // An `EXIT` that came back through the clause that called
                    // it recorded that clause at its own indent as it passed.
                    // The record is dropped before the close, so a close that
                    // fails names the clause at the indent worked out below,
                    // under the levels of a `CLOSE` method that failed.
                    if matches!(ended, Err(Failure::Exited(_)))
                        && self.activation().streams.is_some()
                    {
                        self.activity.failure_site = None;
                    }
                    // A FINALLY clause that held the `EXIT` or `RETURN` left
                    // the running clause at its block's `END`. The level
                    // ended at the `EXIT` or `RETURN`, so its `<I<` frame and
                    // a close that fails have that clause's line as their
                    // position (`r[env.security.stream.close]`).
                    if self.activation().flags.left_finally()
                        && matches!(ended, Ok(_) | Err(Failure::Exited(_)))
                        && let Some(code) = code.as_ref()
                        && let Some(instruction) = code
                            .body
                            .instructions
                            .get(self.activity.clause_state.current_clause_index)
                        && let Some((line, _)) = self.clause_site(source, instruction)
                    {
                        self.activity.clause_state.relocate(line);
                    }
                    let ended = if self.activation().streams.is_some()
                        && !self
                            .activation()
                            .replied
                            .as_ref()
                            .is_some_and(|replied| replied.continuation.is_some() || ran_off)
                        && let Some(code) = code.as_ref()
                        && let Some(failure) = self.close_stream_replacements(&ended)
                    {
                        // The close fails at the clause that ended the
                        // activation, which is this level's line in the
                        // report: the `EXIT` or `RETURN`, or the clause that
                        // ran one in a callee or an `INTERPRET`, at the indent
                        // of the outermost loop, labelled block, `SELECT` or
                        // block with CATCH or FINALLY clauses holding it; or,
                        // where the body ran off its end, the last clause it
                        // ran, at no indent, as every block has been left
                        // (`r[env.security.stream.close]`).
                        let mut index = self.activity.clause_state.current_clause_index;
                        if ran_off {
                            index = clause_run_last(code, index);
                        }
                        let indent = self.ending_clause_indent(code, index, ran_off.then_some(0));
                        if let Some(instruction) = code.body.instructions.get(index) {
                            self.record_failure_at(source, instruction, indent);
                        }
                        match self.offer_to_trap(failure) {
                            Ok(flow) => match self.apply_flow(code, source, flow) {
                                Ok(Some(ended)) => Ok(ended),
                                Ok(None) => {
                                    next = Next::Body;
                                    continue;
                                }
                                Err(failure) => Err(failure),
                            },
                            Err(failure) => Err(failure),
                        }
                    } else {
                        ended
                    };
                    // Released on both paths rather than only on `Ok`: the loud
                    // and raised paths leave the activation for its caller to
                    // tear down, and a frame left behind would keep its
                    // registers rooted for the rest of the run.
                    arena.release(registers);
                    self.roots.activity_mut().pop_frame(temps);
                    if self.activity.parked_levels.len() == floor {
                        return ended.map(Driven::Ended);
                    }
                    let Some(parked) = self.activity.parked_levels.pop() else {
                        return Err(Loud::op_not_driven("a parked level").into());
                    };
                    registers = arena.unpark(parked.registers);
                    temps = parked.temps;
                    base = parked.base;
                    callee = ended;
                    next = Next::Resume;
                    if let Some(caller) = parked.level {
                        break 'level Left::Resumed(caller);
                    }
                }
            };
            match left {
                Left::Entered(entered) => {
                    self.activity.parked_levels.push(ParkedLevel {
                        level: Some(std::mem::replace(&mut level, entered)),
                        registers: arena.park(registers),
                        temps,
                        base,
                    });
                    temps = self.roots.activity_mut().push_frame();
                    registers = arena.reserve(level.chunk().registers);
                    base = self.activity.frames.len();
                    next = Next::Body;
                    #[cfg(test)]
                    count_run_chunk_entry();
                    #[cfg(test)]
                    count_stackless_entry();
                }
                Left::Resumed(caller) => level = caller,
                Left::Text(mut ran) => {
                    // Released on both paths, as a body's are above.
                    arena.release(registers);
                    self.roots.activity_mut().pop_frame(temps);
                    let Level::Text(text) = &level else {
                        return Err(Loud::text_off_its_clause().into());
                    };
                    pinned!(
                        self,
                        crate::pinning::PinKind::Interpret,
                        self.end_text(text, &mut ran)
                    );
                    if self.activity.parked_levels.len() == floor {
                        return ran.map(Driven::Text);
                    }
                    let Some(ParkedLevel {
                        level: Some(caller),
                        registers: caller_registers,
                        temps: caller_temps,
                        base: caller_base,
                    }) = self.activity.parked_levels.pop()
                    else {
                        return Err(Loud::op_not_driven("a parked level").into());
                    };
                    registers = arena.unpark(caller_registers);
                    temps = caller_temps;
                    base = caller_base;
                    let clause = match std::mem::replace(&mut level, caller) {
                        Level::Text(text) => text.clause,
                        Level::Body(_) => None,
                    };
                    let Some(clause) = clause else {
                        return Err(Loud::text_off_its_clause().into());
                    };
                    answered = pinned!(
                        self,
                        crate::pinning::PinKind::Interpret,
                        self.finish_interpret(clause, ran)
                    );
                    next = Next::Resume;
                }
                Left::Parked => {
                    if let Some(park) = self.activity.native_park.as_ref() {
                        let reason = park.reason();
                        self.park(reason);
                    }
                    self.activity.parked_levels.push(ParkedLevel {
                        level: Some(level),
                        registers: arena.park(registers),
                        temps,
                        base,
                    });
                    return Ok(Driven::Parked(floor));
                }
                Left::Sliced(at) => {
                    self.activity.parked_levels.push(ParkedLevel {
                        level: Some(level),
                        registers: arena.park(registers),
                        temps,
                        base,
                    });
                    return Ok(Driven::Sliced { floor, at });
                }
            }
        }
    }

    /// Moves the replying level to a new activity's record, parked to resume
    /// at the op `at`: its registers, the constructs it has open from `base`
    /// with their loops, and its level and clause state.
    /// Its activation and slot frame follow from
    /// [`Interp::release_method_activation`].
    #[cold]
    #[inline(never)]
    fn split_level(
        &mut self,
        level: &BodyLevel,
        registers: RegFrame<'_>,
        base: usize,
        at: u32,
    ) -> Result<(), Failure> {
        let spawner = self.spawner_of_running()?;
        let prepared =
            (self.activation_mut().replied.as_mut()).and_then(|replied| replied.prepared.take());
        let mut idle = prepared.unwrap_or_else(|| self.new_activity());
        idle.activity.spawner = Some(spawner);
        let values = (0..registers.len())
            .map(|index| registers.get(index))
            .collect();
        let registers = idle.roots.park(values);
        let temps = idle.roots.push_frame();
        let continuation = &mut idle.activity;
        continuation.replied_level = Some(Box::new(RepliedLevel {
            level: level.clone(),
            registers,
            temps,
        }));
        continuation.sliced = Some((0, at));
        let loops = self.activity.frames[base..]
            .iter()
            .filter(|frame| matches!(frame.kind, FrameKind::Loop))
            .count();
        continuation.frames = self.activity.frames.split_off(base);
        if loops > 0 {
            let outer = self.activity.flat_loops.len() + 1 - loops;
            continuation.flat_loops = self.activity.flat_loops.split_off(outer);
            let enclosing = self.activity.flat_loops.pop();
            continuation.flat_top = std::mem::replace(&mut self.activity.flat_top, enclosing);
            let moved: Vec<usize> = (continuation.flat_loops.iter())
                .chain(continuation.flat_top.iter())
                .filter_map(|flat| flat.object_key())
                .collect();
            if !moved.is_empty() {
                let (going, staying) = std::mem::take(&mut self.activity.loop_objects)
                    .into_iter()
                    .partition(|(key, _)| moved.contains(key));
                continuation.loop_objects = going;
                self.activity.loop_objects = staying;
            }
        }
        // A trap the `REPLY` clause queued was delivered at that clause's end.
        debug_assert!(
            !self
                .activity
                .pending_traps
                .iter()
                .any(|pending| pending.activation == self.activation().id),
            "a trap queued for a replying activation outlived its clause"
        );
        continuation.clause_state = self.save_clause_state().into_state();
        continuation.activation_indent = self.activity.activation_indent;
        continuation.replace_clause_line_override(self.activity.clause_line_override());
        if let Some(replied) = self.activation_mut().replied.as_mut() {
            replied.continuation = Some(idle);
        }
        self.activity.splits_owed -= 1;
        Ok(())
    }

    /// The continuation of `callee`, a replied activation just popped whose
    /// body ended before its next clause: an activity with no level to
    /// resume, which announces its `>I>` and `<I<` there. `callee` is the running
    /// level again while its frame is recorded as the spawner's.
    #[cold]
    #[inline(never)]
    pub(crate) fn empty_continuation(
        &mut self,
        callee: Box<crate::activation::Activation>,
        prepared: Option<Box<crate::scheduler::Idle>>,
    ) -> (
        Box<crate::activation::Activation>,
        Option<Box<crate::scheduler::Idle>>,
    ) {
        let caller = self.activity.running.replace(callee);
        let spawner = self.spawner_of_running();
        let callee = std::mem::replace(&mut self.activity.running, caller)
            .expect("the callee was made the running level");
        let Ok(spawner) = spawner else {
            if let Some(prepared) = prepared {
                self.unused_activity(prepared);
            }
            return (callee, None);
        };
        let mut idle = prepared.unwrap_or_else(|| self.new_activity());
        idle.activity.spawner = Some(spawner);
        let continuation = &mut idle.activity;
        continuation.clause_state = self.save_clause_state().into_state();
        continuation.activation_indent = self.activity.activation_indent;
        continuation.replace_clause_line_override(self.activity.clause_line_override());
        self.activity.splits_owed -= 1;
        (callee, Some(idle))
    }

    /// Parks the level [`Interp::split_level`] moved, its registers now in
    /// this activity's arena, for the continuation's first slice to resume.
    #[cold]
    #[inline(never)]
    pub(crate) fn open_replied_level(&mut self) {
        let Some(replied) = self.activity.replied_level.take() else {
            return;
        };
        let RepliedLevel {
            level,
            registers,
            temps,
        } = *replied;
        let values = self.roots.activity_mut().take_parked(registers);
        let arena = self.roots.activity().frames();
        let len = u16::try_from(values.len()).expect("a register frame's length is a u16");
        let moved = arena.reserve(len);
        for (index, value) in (0..len).zip(values) {
            moved.set(index, value);
        }
        self.activity.parked_levels.push(ParkedLevel {
            level: Some(Level::Body(level)),
            registers: arena.park(moved),
            temps,
            base: 0,
        });
    }

    /// The body the callee a call op of `caller` entered runs: [`Interp::
    /// prepare_level`]'s, or `None` where that is `caller`'s own. An
    /// `INTERPRET` of `caller` runs its text.
    fn callee_level(&mut self, caller: &Level) -> Result<Option<Level>, Failure> {
        if let Some(text) = self.activity.entering_text.take() {
            return Ok(Some(Level::Text(text)));
        }
        self.record_call_convention();
        let Level::Body(caller) = caller else {
            return self.running_level().map(Some);
        };
        let running = self.activation();
        // An internal routine entered after the first `SetTrace` or
        // `SetThreadTrace` prints every line (`r[native.threads.trace]`), so it
        // does not run on a settled chunk its caller kept: only the caller's
        // own run is what `r[native.threads.trace.deviation.166]` declares.
        if running.body == caller.selector
            && Rc::ptr_eq(&running.plan, &caller.plan)
            && caller.chunk.trace() == self.chunk_trace()
            && !(self.trace_switchable && caller.chunk.settled())
        {
            return Ok(None);
        }
        self.running_level().map(Some)
    }

    /// A parked `CALL`, whose op ends its clause region: its `RESULT` settled
    /// at `base_indent`, and the clause boundary.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[inline(never)]
    fn resume_call(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        base_indent: usize,
        ended: Result<Ended, Failure>,
    ) -> Result<Exit, Failure> {
        if !self.activity.parked_keeps.is_empty() {
            self.end_parked_keep(chunk, ended.is_ok());
        }
        let ran = self
            .finish_call(ended)
            .and_then(|ended| self.settle_call_result(ended, base_indent))
            .map(RegionEnd::Flowed);
        self.leave_parked(code, chunk, registers, source, base, len, parked, ran)
    }

    /// The level [`Interp::drive`] has just taken back from
    /// [`Activity::parked_levels`](crate::activity::Activity), run on from
    /// `parked`, a function call or send op (or a `FORWARD`, which
    /// [`Interp::resume_forward`] takes), with `ended`, what the callee's
    /// body answered: the answer delivered, then the rest of its clause
    /// region in [`Interp::ops_loop_steady`].
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[inline(never)]
    fn resume_region(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        ended: Result<Ended, Failure>,
    ) -> Result<Exit, Failure> {
        let delivered = match parked.deliver {
            Deliver::Register(dst) => {
                if !self.activity.parked_keeps.is_empty() {
                    self.end_parked_keep(chunk, ended.is_ok());
                }
                self.finish_function_op(ended)
                    .map(|value| registers.set(dst, value))
            }
            Deliver::Send => self.finish_send_op(chunk, registers, parked.at, ended),
            Deliver::Flow(_) => Err(Loud::op_not_driven("a parked CALL resumed mid-region").into()),
            Deliver::Exec => Err(Loud::op_not_driven("a parked instruction with a callee").into()),
            Deliver::Text => Err(Loud::text_off_its_clause().into()),
            Deliver::ForwardReturn | Deliver::ForwardContinue => {
                return self
                    .resume_forward(code, chunk, registers, source, base, len, parked, ended);
            }
        };
        match delivered {
            Ok(()) => {
                self.resume_delivered_region(code, chunk, registers, source, base, len, parked)
            }
            Err(failure) => self.leave_parked(
                code,
                chunk,
                registers,
                source,
                base,
                len,
                parked,
                Err(failure),
            ),
        }
    }

    /// 44.1 for the function call op in front of `parked`'s resume point,
    /// whose callee parked and answered nothing, named as its spelling is.
    #[cold]
    fn no_data_from_parked_call(
        &self,
        code: &Code<'_>,
        chunk: &Chunk,
        parked: &ParkedCall,
    ) -> Failure {
        let op = parked
            .at
            .checked_sub(1)
            .and_then(|call| chunk.ops_in(call, parked.at))
            .and_then(<[Op]>::first);
        let Some(Op::CallArgs { node, .. }) = op else {
            return Loud::call_op_off_its_node().into();
        };
        match *code.body.exprs.node(*node).kind() {
            NodeKind::Call { target, .. } => {
                Raised::no_data_returned(call_target_name(code, target).0).into()
            }
            NodeKind::QualifiedCall { name, .. } => {
                Raised::no_data_returned(code.symbols.name(name).as_bytes()).into()
            }
            _ => Loud::call_op_off_its_node().into(),
        }
    }

    /// [`Interp::resume_region`] for a call or send op whose activity parked
    /// and has woken with `sent`.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[cold]
    #[inline(never)]
    fn resume_woken(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        sent: Result<Option<ObjRef>, Failure>,
    ) -> Result<Exit, Failure> {
        if matches!(parked.deliver, Deliver::Register(_) | Deliver::Flow(_))
            && !self.activity.parked_keeps.is_empty()
        {
            self.end_parked_keep(chunk, sent.is_ok());
        }
        let delivered = match parked.deliver {
            Deliver::Send => self.deliver_woken_send(chunk, registers, parked.at, sent),
            Deliver::Exec => sent.map(|_| ()).inspect_err(|_| self.abandon_guard_exec()),
            Deliver::Register(dst) => {
                self.activity.depth -= 1;
                match sent {
                    Ok(Some(value)) => {
                        registers.set(dst, value);
                        Ok(())
                    }
                    Ok(None) => Err(self.no_data_from_parked_call(code, chunk, &parked)),
                    Err(failure) => Err(failure),
                }
            }
            Deliver::Flow(base_indent) => {
                let ran = sent
                    .and_then(|value| self.settle_call_result(Ended::Returned(value), base_indent))
                    .map(RegionEnd::Flowed);
                return self.leave_parked(code, chunk, registers, source, base, len, parked, ran);
            }
            Deliver::Text => Err(Loud::text_off_its_clause().into()),
            Deliver::ForwardReturn | Deliver::ForwardContinue => {
                let ran = self.settle_parked_forward(parked.deliver, sent);
                return self.leave_parked(code, chunk, registers, source, base, len, parked, ran);
            }
        };
        let mut parked = parked;
        if matches!(parked.deliver, Deliver::Exec) {
            // The region goes on from the instruction's own op.
            parked.at -= 1;
        }
        match delivered {
            Ok(()) => {
                self.resume_delivered_region(code, chunk, registers, source, base, len, parked)
            }
            Err(failure) => self.leave_parked(
                code,
                chunk,
                registers,
                source,
                base,
                len,
                parked,
                Err(failure),
            ),
        }
    }

    /// Continues a clause after the driver delivered its parked call's result.
    #[expect(
        clippy::too_many_arguments,
        reason = "the caller's original register frame and range"
    )]
    #[inline]
    fn resume_delivered_region(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
    ) -> Result<Exit, Failure> {
        let at = parked.at;
        #[cfg(feature = "jit")]
        let (at, parked) = if parked.jit.is_some() {
            let mut parked = Some(parked);
            match self.resume_jit_region(
                code,
                chunk,
                registers,
                source,
                (base, 0, len),
                &mut parked,
            ) {
                Some(jit_host::JitAction::At(target)) => (target, None),
                Some(jit_host::JitAction::Return(exit)) => return exit,
                None => (at, parked),
            }
        } else {
            (at, Some(parked))
        };
        #[cfg(not(feature = "jit"))]
        let parked = Some(parked);
        self.ops_loop_steady(
            code, chunk, registers, at, 0, len, source, base, NO_GRANT, parked,
        )
    }

    /// `parked`'s clause left with `ran` rather than running on: the clause
    /// boundary, and where the counter goes after it.
    #[expect(
        clippy::too_many_arguments,
        reason = "every argument is a value each caller already holds"
    )]
    #[inline(always)]
    fn leave_parked(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        ran: Result<RegionEnd, Failure>,
    ) -> Result<Exit, Failure> {
        let ParkedCall {
            clause_pc,
            end,
            index,
            entry,
            debugging,
            ..
        } = parked;
        let Some(clause) = code.body.instructions.get(index) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        let ran = if debugging || self.activity.debug_stop_owed.is_some() {
            self.debug_pause_in_region(ran, code, chunk, index, clause, source, clause_pc)
        } else {
            ran
        };
        if ran.is_err() {
            self.blame_failed_test(code, chunk, clause_pc, source);
        }
        let (flow, next) =
            match self.leave_stepped_clause(entry, code, index, clause, source, ran)? {
                ClauseOutcome::Ran(region) => match region? {
                    RegionEnd::At(next) => return Ok(Exit::At(next)),
                    RegionEnd::Flowed(flow) => (flow, end),
                    RegionEnd::Answered(_) => {
                        return Err(Loud::op_not_driven("Answer outside a value region").into());
                    }
                },
                ClauseOutcome::Ended(exit) => (Flow::Exit(exit.value()), clause_pc),
            };
        Ok(
            match self.settle(code, chunk, registers, base, flow, next, 0, len, source)? {
                Settled::At(pc) => Exit::At(pc),
                Settled::Escaped(other) => Exit::Flow(other),
            },
        )
    }

    /// [`Interp::leave_parked`] for an `INTERPRET` clause whose text has ended,
    /// out of line, so that the loop of [`Interp::drive_levels`] holds no
    /// second copy of it.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[inline(never)]
    fn leave_interpret(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        parked: ParkedCall,
        ran: Result<RegionEnd, Failure>,
    ) -> Result<Exit, Failure> {
        self.leave_parked(code, chunk, registers, source, base, len, parked, ran)
    }

    /// Where the level of a text goes on after a pass over its ops answered
    /// `ran`: at a CATCH or FINALLY clause of a block the text has open, or
    /// nowhere, its blocks closed.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[inline(never)]
    fn leave_text(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        base: usize,
        len: usize,
        ran: Result<Exit, Failure>,
    ) -> TextStep {
        let mut failure = match ran {
            Ok(Exit::Flow(flow)) => return TextStep::Ended(Ok(flow)),
            Ok(_) => Loud::text_off_its_clause().into(),
            Err(failure) => failure,
        };
        let ended = loop {
            // A CATCH clause of a block this text has open
            // (`r[instr.catch.covers]`).
            match self.catch_failure(code, source, base, failure) {
                Ok(Caught::At(at)) => return TextStep::At(at),
                // A handler's EXIT leaves through the FINALLY clauses of
                // the blocks still open, as any EXIT does
                // (`r[instr.finally.runs]`).
                Ok(Caught::Exit(value)) => match self.settle(
                    code,
                    chunk,
                    registers,
                    base,
                    Flow::Exit(value),
                    0,
                    0,
                    len,
                    source,
                ) {
                    Ok(Settled::At(at)) => return TextStep::At(at),
                    Ok(Settled::Escaped(flow)) => break Ok(flow),
                    Err(next) => failure = next,
                },
                Err(failure) => break Err(failure),
            }
        };
        // A `Flow` that left through `settle` has already popped every frame
        // this level opened, so this fires only where a `Failure` unwound past
        // them.
        if self.activity.frames.len() > base {
            self.unwind_frames(base);
        }
        TextStep::Ended(ended)
    }

    /// [`Interp::ops_loop`]'s instance for a body [`Interp::drive`] runs.
    /// Its own function rather than inlined into `drive`: measured,
    /// `bench/programs/nop.rex` retires 5.2% fewer instructions this way.
    #[expect(
        clippy::too_many_arguments,
        reason = "every argument is a value each caller already holds"
    )]
    #[inline(never)]
    fn ops_loop_steady(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        at: u32,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
        base: usize,
        grant: u32,
        resume: Option<ParkedCall>,
    ) -> Result<Exit, Failure> {
        self.ops_loop::<false>(
            code, chunk, registers, at, start, end, source, base, grant, resume,
        )
    }

    /// [`Interp::ops_loop`]'s granting instance, for a body whose entry
    /// [`Interp::grant_for`] cannot place the permission for.
    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, and every argument is a value it already holds"
    )]
    #[cold]
    #[inline(never)]
    fn ops_loop_granting(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        at: u32,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
        base: usize,
    ) -> Result<Exit, Failure> {
        self.ops_loop::<true>(
            code, chunk, registers, at, start, end, source, base, NO_GRANT, None,
        )
    }

    /// The op of the clause a body entered at op `at` opens first once past
    /// its labels, which the running activation's first-instruction
    /// permission goes to in [`Interp::ops_loop_steady`]: [`NO_GRANT`] where
    /// there is no permission, and `None` for an entry at anything but a run
    /// of clauses.
    fn grant_for(&self, code: &Code<'_>, chunk: &Chunk, at: u32) -> Option<u32> {
        if !self.activation().first_instruction_pending {
            return Some(NO_GRANT);
        }
        let mut pc = at;
        loop {
            let (index, end) = match chunk.ops_in(pc, pc + 1).and_then(<[Op]>::first) {
                Some(Op::Clause { index, end } | Op::CallingClause { index, end }) => {
                    (*index, *end)
                }
                _ => return None,
            };
            match code.body.instructions.get(usize::cast_from(index)) {
                Some(clause) if matches!(clause.kind, InstructionKind::Label { .. }) => pc = end,
                Some(_) => return Some(pc),
                None => return None,
            }
        }
    }

    /// Runs `chunk`'s ops from op `at` until one of them produces a `Flow`
    /// that `[start, end]` does not absorb, or a call op parks its clause
    /// region for its callee; `grant` is the op of the clause the first-instruction
    /// permission goes to, and `resume` a parked region whose callee has
    /// ended and whose answer is delivered, run on first.
    #[expect(
        clippy::too_many_arguments,
        reason = "every argument is a value each caller already holds"
    )]
    // Bundling the range-invariant arguments into a struct was tried and
    // rejected (58fa69950). It does what it promises to `instructions:u` -- 6
    // fewer per range entry, 1 fewer per `Op::Generic` clause -- and on
    // `cycles:u` it moved `bench/programs/emptyloop.rex` the wrong way: the
    // compiled arm from 8.63 to 9.12 billion cycles, while the tree-walking arm
    // then beside it, which never entered this function, went from 8.61 to 7.96.
    // Reproduced across two sittings and two builds, with branch misses at
    // 70,000 out of 6.3 billion branches either way, so it is not prediction.
    // No mechanism below "the layout changed" was found, and a change with that
    // profile is not worth 7 instructions.
    #[inline(always)]
    fn ops_loop<const GRANTING: bool>(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        at: u32,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
        base: usize,
        grant: u32,
        mut resume: Option<ParkedCall>,
    ) -> Result<Exit, Failure> {
        let Some(stop) = chunk.op_at(end) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        // **The stream cut to this range's own bound, taken once.** The loop
        // below continues only while `pc < stop`, and this slice is `stop`
        // long, so every read of it under that guard is in range already and
        // the per-op check goes. A stream shorter than `stop` is the same
        // fault the per-op read used to report, found here instead.
        let Some(full) = chunk.ops_upto(stop) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        // Cut short at the clause the permission goes to, so the bound check
        // every op already makes is what finds that clause too.
        let mut stream = full.get(..usize::cast_from(grant)).unwrap_or(full);
        let depth = self.activation_depth();
        // Whether the permission is still worth asking about. It is granted to
        // this activation's first instruction and cleared by the one after it;
        // the first clause that finds it spent hands the rest of the range to
        // the instance that never asks.
        let mut granting = GRANTING;
        // The `DO`/`LOOP` header values of the region that runs. One place for
        // every region, `None` between them, so that a region without any
        // neither stores nor drops one.
        let mut header: Option<LoopHeaderValues> = None;
        // A parked region to resume starts the counter past `stop`, so the
        // bound check every op already makes is what finds it.
        let mut pc = if resume.is_some() { u32::MAX } else { at };
        'ops: loop {
            let (flow, next) = 'step: {
                // An `Op::CallingClause` region's state, opened here or resumed:
                // assigned in place on each path rather than built as one
                // value, which the region's hot path would then copy.
                let clause_pc;
                let index;
                let region_end;
                let stale;
                let debugging;
                let entry;
                let from;
                'calling: {
                    // **A branch that runs out exactly at this range's own end.**
                    // `stop` is `Chunk::op_of`'s entry for `end`, which is where the
                    // branch's own `Op::EndWhen` sits -- so the op is one past what
                    // this range drives and the boundary owes the close itself.
                    if usize::cast_from(pc) >= stream.len() {
                        if let Some(parked) = resume.take() {
                            clause_pc = parked.clause_pc;
                            index = parked.index;
                            region_end = parked.end;
                            stale = parked.stale;
                            debugging = parked.debugging;
                            entry = parked.entry;
                            // A move of the whole only where there is one.
                            if let Some(values) = parked.header {
                                header = Some(*values);
                            }
                            from = parked.at;
                            break 'calling;
                        }
                        if stream.len() < full.len() {
                            stream = full;
                            if pc == grant {
                                let pending = std::mem::take(
                                    &mut self.activation_mut().first_instruction_pending,
                                );
                                self.activity.permit_procedure(pending);
                            }
                            continue 'ops;
                        }
                        match self.leave_ended_select_branch(
                            code, chunk, registers, base, pc, start, end, source,
                        )? {
                            BranchEnd::At(target) => {
                                pc = target;
                                continue 'ops;
                            }
                            BranchEnd::Escaped(other) => return Ok(Exit::Flow(other)),
                            BranchEnd::None => return Ok(Exit::Flow(Flow::Next)),
                        }
                    }
                    // **The tripwire for the op that replaced the check that used to
                    // stand here.** A frame is overdue only at the position its own
                    // `Op::EndWhen` occupies; anywhere else means a branch outlived
                    // the op that closes it, which is a `SELECT` running on into what
                    // follows it and is silent in any program whose branches happen to
                    // agree.
                    //
                    // **A labelled block's frame is overdue from the boundaries of the
                    // `IF`s that end in front of its `END`** too: they run inside the
                    // block, ahead of the `Op::EndWhen` that closes it.
                    #[cfg(debug_assertions)]
                    if !matches!(stream.get(usize::cast_from(pc)), Some(Op::EndWhen)) {
                        debug_assert!(
                            !(self.activity.frames.len() > base
                                && self.activity.frames.last().is_some_and(|frame| {
                                    pc >= frame.op_end
                                        && !(matches!(frame.kind, FrameKind::Block(_))
                                            && matches!(
                                                stream.get(usize::cast_from(pc)),
                                                Some(Op::EndBranch)
                                            ))
                                })),
                            "the innermost SELECT frame ended before op {pc}, which is not its own EndWhen"
                        );
                    }
                    let op = &stream[usize::cast_from(pc)];
                    // The ops left out can hand the activity over in front of themselves and
                    // then run again, so they stop past that point.
                    #[cfg(feature = "ir-view")]
                    if self.stepping()
                        && !matches!(
                            op,
                            Op::Clause { .. }
                                | Op::CallingClause { .. }
                                | Op::LoopNext { .. }
                                | Op::LoopTest { .. }
                        )
                    {
                        self.step(code, chunk, registers, source, pc);
                    }
                    match op {
                        Op::Clause {
                            index: op_index,
                            end: op_end,
                        } => {
                            if GRANTING && !granting {
                                return Ok(Exit::At(pc));
                            }
                            if !GRANTING
                                && matches!(
                                    chunk.plain_at(usize::cast_from(*op_index)),
                                    plain::Plain::Starts | plain::Plain::Overwritten
                                )
                            {
                                let next =
                                    self.plain_run(code, chunk, registers, source, stream, pc);
                                if next != pc {
                                    pc = next;
                                    continue 'ops;
                                }
                            }
                            // Counted ahead of everything the clause's opening does, so a slice
                            // that ends here leaves it to be opened afresh from `pc`.
                            let counted = match self.count_clause_against_deadline(true) {
                                Ok(counted) => counted,
                                Err(Failure::Slice) => return Ok(Exit::Slice(pc)),
                                Err(failure) => return Err(failure),
                            };
                            #[cfg(feature = "ir-view")]
                            if self.stepping() {
                                self.step(code, chunk, registers, source, pc);
                            }
                            let opened = self.open_clause(
                                code,
                                chunk,
                                source,
                                registers,
                                pc,
                                *op_index,
                                *op_end,
                                &mut granting,
                                true,
                                counted,
                            )?;
                            // Where this region starts, which is where `=` at an
                            // interactive-debug pause sends the counter back to.
                            let clause_pc = pc;
                            let index = opened.index;
                            let region_end = opened.region_end;
                            let stale = opened.stale;
                            let debugging = opened.debugging;
                            let entry = opened.entry;
                            let from = opened.from;
                            let end = region_end;
                            match self.clause_region(
                                code,
                                chunk,
                                registers,
                                source,
                                clause_pc,
                                index,
                                stale,
                                debugging,
                                entry,
                                end,
                                from,
                                &mut header,
                                true,
                            )? {
                                ClauseExit::At(next) => {
                                    pc = next;
                                    continue 'ops;
                                }
                                ClauseExit::Settled(flow, next) => break 'step (flow, next),
                                ClauseExit::Parked => return Ok(Exit::Parked),
                            }
                        }
                        Op::CallingClause {
                            index: op_index,
                            end: op_end,
                        } => {
                            if GRANTING && !granting {
                                return Ok(Exit::At(pc));
                            }
                            // Counted ahead of everything the clause's opening does, so a slice
                            // that ends here leaves it to be opened afresh from `pc`.
                            let counted = match self.count_clause_against_deadline(true) {
                                Ok(counted) => counted,
                                Err(Failure::Slice) => return Ok(Exit::Slice(pc)),
                                Err(failure) => return Err(failure),
                            };
                            #[cfg(feature = "ir-view")]
                            if self.stepping() {
                                self.step(code, chunk, registers, source, pc);
                            }
                            let opened = self.open_clause(
                                code,
                                chunk,
                                source,
                                registers,
                                pc,
                                *op_index,
                                *op_end,
                                &mut granting,
                                true,
                                counted,
                            )?;
                            // Where this region starts, which is where `=` at an
                            // interactive-debug pause sends the counter back to.
                            clause_pc = pc;
                            index = opened.index;
                            region_end = opened.region_end;
                            stale = opened.stale;
                            debugging = opened.debugging;
                            entry = opened.entry;
                            from = opened.from;
                        }
                        // **A jump past this range's end is loud rather than a
                        // stop.** `absorb` cannot check it -- a jump target is an op
                        // index and absorption is decided in instruction space -- so
                        // without this the loop's own `pc < stop` reads an escaping
                        // jump as "the range completed" and answers `Flow::Next`,
                        // which is a construct silently finishing where it should have
                        // propagated. Landing exactly on `stop` *is* completion, which
                        // is what a branch-end jump at a range boundary does, so the
                        // comparison is strict. A backward jump out of the range is
                        // not checked and is not emitted: it would re-run ops inside
                        // the range, which is a wrong answer rather than a silent one,
                        // and checking it costs a second `op_at` on the hot path.
                        Op::Jump { target } => {
                            if *target > stop {
                                return Err(Loud::jump_out_of_range().into());
                            }
                            pc = *target;
                            continue 'ops;
                        }
                        // The boundary wrapper around an
                        // `IF`'s whole arm runs, which a flattened construct has no
                        // wrapper to run. `Interp::end_promoted_branch`'s doc comment
                        // has the program that says it is not a spare one.
                        Op::EndBranch => {
                            break 'step (self.end_promoted_branch(Flow::Next)?, pc + 1);
                        }
                        Op::EndWhen => {
                            match self.leave_ended_select_branch(
                                code, chunk, registers, base, pc, start, end, source,
                            )? {
                                BranchEnd::At(target) => {
                                    pc = target;
                                    continue 'ops;
                                }
                                BranchEnd::Escaped(other) => return Ok(Exit::Flow(other)),
                                // The scan's own landing place when the branch this
                                // ends was never entered.
                                BranchEnd::None => break 'step (Flow::Next, pc + 1),
                            }
                        }
                        Op::EnterWhen { select, when } => {
                            let frame = self.when_frame(
                                code,
                                chunk,
                                usize::cast_from(*select),
                                usize::cast_from(*when),
                            )?;
                            self.activity.frames.push(Frame::select(frame));
                            pc += 1;
                            continue 'ops;
                        }
                        Op::EnterOtherwise { select } => {
                            let frame =
                                self.otherwise_frame(code, chunk, usize::cast_from(*select))?;
                            self.activity.frames.push(Frame::select(frame));
                            pc += 1;
                            continue 'ops;
                        }
                        Op::GuardEnter { guard } => {
                            let Some(info) = chunk.guard(*guard) else {
                                return Err(Loud::op_not_driven("a guard the chunk lacks").into());
                            };
                            self.enter_guard(info);
                            pc += 1;
                            continue 'ops;
                        }
                        // A loop's header test region, which a pass
                        // boundary jumped to: counted and opened here, like
                        // a clause, though its echo, line and indent are the
                        // boundary's. The condition's ops and `LoopTested`
                        // run as the region's ops.
                        Op::LoopTest { .. } => {
                            match self.loop_test_entry(code, chunk, source, pc)? {
                                TestEntry::Region(parked) => {
                                    #[cfg(feature = "ir-view")]
                                    if self.stepping() {
                                        self.step(code, chunk, registers, source, pc);
                                    }
                                    resume = Some(parked);
                                    pc = u32::MAX;
                                    continue 'ops;
                                }
                                TestEntry::Done(flow) => {
                                    self.activity.frames.pop();
                                    break 'step (flow, pc);
                                }
                                TestEntry::Slice => return Ok(Exit::Slice(pc)),
                            }
                        }
                        // The bottom of a flattened pass, reached by the
                        // body falling out of its last clause into the `END`'s own op.
                        Op::LoopNext { index } => {
                            if self.activity.frames.len() <= base
                                || !matches!(
                                    self.activity.frames.last().map(|f| &f.kind),
                                    Some(FrameKind::Loop)
                                )
                            {
                                return Err(self.end_of_closed_loop(code, source, *index));
                            }
                            debug_assert_eq!(
                                self.activity.flat_top.as_ref().map(|flat| flat.do_index),
                                Some(usize::cast_from(*index)),
                                "a LoopNext op ended a pass of a loop other than the one it names"
                            );
                            // Compiled passes, once the loop is hot: the
                            // same boundary and clauses, run until one of
                            // them needs the driver.
                            #[cfg(feature = "jit")]
                            if !GRANTING
                                && chunk
                                    .jit
                                    .as_ref()
                                    .is_some_and(|jit| jit.hot(usize::cast_from(*index), false))
                                && stream.len() == full.len()
                                && let Some(action) = self.jit_passes(
                                    code,
                                    chunk,
                                    registers,
                                    source,
                                    pc,
                                    *index,
                                    (base, start, end),
                                )
                            {
                                match action {
                                    jit_host::JitAction::At(target) => {
                                        pc = target;
                                        continue 'ops;
                                    }
                                    jit_host::JitAction::Return(exit) => return exit,
                                }
                            }
                            // The pass's header clause, counted here so a
                            // slice that ends at it leaves this op to run
                            // afresh.
                            let counted = match self.count_clause_against_deadline(true) {
                                Ok(counted) => counted,
                                Err(Failure::Slice) => return Ok(Exit::Slice(pc)),
                                Err(failure) => return Err(failure),
                            };
                            #[cfg(feature = "ir-view")]
                            if self.stepping() {
                                self.step(code, chunk, registers, source, pc);
                            }
                            match self.flat_loop_step_top(
                                code,
                                source,
                                chunk,
                                registers,
                                Flow::Next,
                                |_| Ok(counted),
                            )? {
                                crate::run::FlatStep::Body(op_body) => {
                                    #[cfg(feature = "jit-regions")]
                                    if !GRANTING
                                        && stream.len() == full.len()
                                        && let Some(action) = self.jit_region(
                                            code,
                                            chunk,
                                            registers,
                                            source,
                                            op_body,
                                            false,
                                            (base, start, end),
                                        )
                                    {
                                        match action {
                                            jit_host::JitAction::At(target) => {
                                                pc = target;
                                                continue 'ops;
                                            }
                                            jit_host::JitAction::Return(exit) => return exit,
                                        }
                                    }
                                    pc = op_body;
                                    continue 'ops;
                                }
                                crate::run::FlatStep::Done(flow) => {
                                    self.activity.frames.pop();
                                    break 'step (flow, pc);
                                }
                            }
                        }
                        // The ops below are only meaningful inside a `Clause` region,
                        // which the `Op::Clause` arm above walks: reaching one here
                        // means a jump landed in the middle of a region rather than on
                        // its `Clause`. Loud rather than a panic, which is this crate's
                        // standing rule for a state the type system admits and the
                        // compiler does not produce.
                        // Every op that belongs inside a clause region, which this
                        // loop does not drive -- `undriven_op_name` has why they are
                        // one arm rather than one each.
                        _ => return Err(Loud::op_not_driven(undriven_op_name(op)).into()),
                    }
                };
                let end = region_end;
                match self.clause_region(
                    code,
                    chunk,
                    registers,
                    source,
                    clause_pc,
                    index,
                    stale,
                    debugging,
                    entry,
                    end,
                    from,
                    &mut header,
                    true,
                )? {
                    ClauseExit::At(next) => {
                        pc = next;
                        continue 'ops;
                    }
                    ClauseExit::Settled(flow, next) => (flow, next),
                    ClauseExit::Parked => return Ok(Exit::Parked),
                }
            };
            // **Per clause, not per escaping flow.** A clause that left the
            // activation stack changed makes this loop's `code` describe a
            // frame it is no longer running, and every op after it is stepped
            // against the wrong body -- so the check has to sit where a clause
            // finishes rather than where control leaves this function.
            debug_assert_eq!(
                self.activation_depth(),
                depth,
                "a clause left the activation stack changed, so this loop's `code` and its `pc` \
                 no longer describe the same frame"
            );
            #[cfg(feature = "jit-regions")]
            let iterating =
                !GRANTING && stream.len() == full.len() && matches!(flow, Flow::Iterate(..));
            match self.settle(code, chunk, registers, base, flow, next, start, end, source)? {
                Settled::At(target) => {
                    pc = target;
                    #[cfg(feature = "jit-regions")]
                    if iterating
                        && let Some(action) = self.jit_region(
                            code,
                            chunk,
                            registers,
                            source,
                            target,
                            true,
                            (base, start, end),
                        )
                    {
                        match action {
                            jit_host::JitAction::At(at) => pc = at,
                            jit_host::JitAction::Return(exit) => return exit,
                        }
                    }
                }
                Settled::Escaped(other) => return Ok(Exit::Flow(other)),
            }
        }
    }

    /// The end of the body of the loop at `index` reached with that loop not
    /// open: a `SIGNAL` ended it, as it ends every loop of its level, or a
    /// `CALL` to a label entered a level that never opened it, and the body
    /// ran on from a label in it. The clause that closes the body has no loop
    /// to close, so it raises as the clause it is (`r[instr.signal.ends]`),
    /// which [`Interp::end_of_closed_block`] picks.
    #[cold]
    #[inline(never)]
    fn end_of_closed_loop(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        index: u32,
    ) -> Failure {
        let index = usize::cast_from(index);
        let Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) = code
            .body
            .instructions
            .get(index)
            .map(|instruction| &instruction.kind)
        else {
            return Loud::op_not_driven("LoopNext").into();
        };
        self.end_of_closed_block(code, source, body.handlers.as_deref(), body.end, None)
    }

    /// The failure of the clause that closes a block reached with the block
    /// not open: the first `CATCH` past the run's landing raises 10.8, else
    /// the `FINALLY` 10.12, else the `END` 10.1 (`r[instr.signal.ends]`).
    /// The clause state points at that clause with the activation's own
    /// indent, since the blocks are all closed, and it is echoed under
    /// `TRACE R` unless it is `echoed`, the clause whose own region already
    /// echoed it.
    #[cold]
    #[inline(never)]
    pub(crate) fn end_of_closed_block(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        handlers: Option<&Handlers>,
        end: Option<usize>,
        echoed: Option<usize>,
    ) -> Failure {
        let (closer, subcode) = self.closer_of_closed_block(handlers, end);
        if let Some(closer) = closer
            && let Some(instruction) = code.body.instructions.get(closer)
        {
            if let Some(line) = self.clause_line_at(code, closer, instruction, source) {
                self.activity.clause_state.relocate(line);
            }
            self.enter_clause_index(closer);
            // The body's blocks are all closed, so the clause has none of
            // their indent, on the error report and on the condition's
            // traceback alike.
            let indent = self.activity.activation_indent;
            self.activity.clause_state.current_value_indent = indent;
            // Echoed as any clause is before it runs, ahead of the traceback.
            if echoed != Some(closer)
                && self.trace_mode().all
                && let Some((line, text)) = self.clause_site(source, instruction)
            {
                self.trace_clause(line, indent, &text);
            }
            self.record_failure_at(source, instruction, indent);
        }
        Raised::syntax(10, subcode, Vec::new()).into()
    }

    /// The clause that closes a block reached with the block not open, and
    /// the subcode of the 10 it raises: the first CATCH past the run's
    /// landing 8, else the FINALLY 12, else the `END` 1. A run that landed in
    /// a CATCH or FINALLY clause's own instructions meets only what follows
    /// them.
    fn closer_of_closed_block(
        &self,
        handlers: Option<&Handlers>,
        end: Option<usize>,
    ) -> (Option<usize>, u16) {
        let landed = self.activation().landed_at().unwrap_or(0);
        let catch = handlers.and_then(|handlers| {
            handlers
                .catches
                .iter()
                .copied()
                .find(|&catch| catch > landed)
        });
        let finally = handlers
            .and_then(|handlers| handlers.finally)
            .filter(|&finally| finally > landed);
        if let Some(catch) = catch {
            (Some(catch), 8)
        } else if let Some(finally) = finally {
            (Some(finally), 12)
        } else {
            (end, 1)
        }
    }

    /// Whether the clause at `index` is the `END` or the FINALLY clause of a
    /// block the run landed in, reached when an earlier clause of the block
    /// closes it: the body's end jumps past the CATCH clauses to it, but the
    /// run meets the first CATCH and raises there, so it is not echoed
    /// (`r[instr.signal.ends]`).
    #[cold]
    #[inline(never)]
    fn passed_by_closer(&self, code: &Code<'_>, index: usize) -> bool {
        let block = match code.body.instructions.get(index).map(|i| &i.kind) {
            Some(InstructionKind::End {
                block: Some(block), ..
            }) => *block,
            Some(InstructionKind::Finally { block: Some(block) }) => *block,
            _ => return false,
        };
        let (handlers, end) = match code.body.instructions.get(block).map(|i| &i.kind) {
            Some(InstructionKind::Do(body) | InstructionKind::Loop(body)) => {
                (body.handlers.as_deref(), body.end)
            }
            Some(InstructionKind::Select { handlers, end, .. }) => (handlers.as_deref(), *end),
            _ => return false,
        };
        let Some(end) = end else {
            return false;
        };
        self.landed_inside(code, block, end)
            && self
                .closer_of_closed_block(handlers, Some(end))
                .0
                .is_some_and(|closer| closer < index)
    }

    /// Whether the echo of the clause at `index`, about to open, is withheld:
    /// a CATCH clause already echoed as it took its condition
    /// ([`Interp::take_catch_echo`]), or a clause the run never reaches
    /// ([`Interp::passed_by_closer`]).
    #[inline]
    pub(crate) fn echo_withheld(&mut self, code: &Code<'_>, index: usize) -> bool {
        self.take_catch_echo(index)
            || (self.activation().landed_at().is_some() && self.passed_by_closer(code, index))
    }

    /// The failure of the clause at `here`, which closes the block opening at
    /// `block`, when the landing of this activation's run closed that block
    /// ([`Interp::landed_inside`]), and `None` when the block is open.
    #[inline]
    pub(crate) fn closed_block_raises(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        block: usize,
        here: usize,
    ) -> Option<Failure> {
        // Most runs never land inside a block; this is the test they take.
        if self
            .activation()
            .landed_at()
            .is_none_or(|landed| landed <= block)
        {
            return None;
        }
        let (handlers, end) = match &code.body.instructions.get(block)?.kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                (body.handlers.as_deref(), body.end?)
            }
            InstructionKind::Select { handlers, end, .. } => (handlers.as_deref(), (*end)?),
            _ => return None,
        };
        if !self.landed_inside(code, block, end) {
            return None;
        }
        Some(self.end_of_closed_block(code, source, handlers, Some(end), Some(here)))
    }

    /// Whether the block that opens at `block` and closes at `end` was closed
    /// by the landing of this activation's run: a `SIGNAL` to a label inside
    /// it, or a `CALL` that started the run there. A block in an `INTERPRET`
    /// fragment never is, since a `SIGNAL` lands only in the activation's own
    /// body.
    pub(crate) fn landed_inside(&self, code: &Code<'_>, block: usize, end: usize) -> bool {
        self.activation()
            .landed_at()
            .is_some_and(|landed| block < landed && landed < end)
            && body_of(&self.activation().program, self.activation().body)
                .is_some_and(|body| std::ptr::eq(body, code.body))
    }

    /// Drops every frame this level opened, and the loop state each open loop
    /// frame stands for.
    #[cold]
    #[inline(never)]
    fn unwind_frames(&mut self, base: usize) {
        while self.activity.frames.len() > base {
            let Some(frame) = self.activity.frames.pop() else {
                return;
            };
            if matches!(frame.kind, FrameKind::Loop) {
                // The innermost open loop is the one this frame stands for.
                // `None` is a pass boundary having taken it out and then
                // raised, which loses one box to the allocator and no state.
                if let Some(flat) = self.activity.flat_top.take() {
                    self.release_loop_objects(&flat);
                    self.activity.flat_spares.push(flat);
                }
                // Uncovering the loop enclosing it is the same line
                // `Interp::flat_loop_step_top` runs for a loop that ends
                // normally, and it is what keeps `flat_top` meaning "the
                // innermost loop still open" without a repair pass after this
                // one. `None` is the last of them having gone.
                self.activity.flat_top = self.activity.flat_loops.pop();
            }
        }
    }

    /// Where `flow` leaves the counter, once every open frame and then the
    /// range itself have had their say.
    #[expect(
        clippy::too_many_arguments,
        reason = "two callers inside one loop, and every argument is a value that loop holds"
    )]
    #[inline(always)]
    fn settle(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        base: usize,
        mut flow: Flow,
        next: u32,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
    ) -> Result<Settled, Failure> {
        // `Flow::Next` settles at `next` whatever is open: `absorb`
        // answers `Advance` for it against every range, and every arm below
        // turns `Advance` into `At(next)`. So the walk over the open frames is
        // skipped for the one flow that every clause of every body produces,
        // which is what makes a frame affordable to hold open across a loop's
        // whole body rather than only across a `WHEN`'s branch.
        if matches!(flow, Flow::Next) {
            return Ok(Settled::At(next));
        }
        loop {
            // Copied out rather than held, because the `Escaped` arm pops the
            // frame this came from. **`base` and not emptiness** is what ends
            // the walk: the frames below it are another level's, and this one's
            // own range has the next say.
            let Some((frame_start, frame_end)) = (self.activity.frames.len() > base)
                .then(|| self.activity.frames.last().map(|f| (f.start, f.end)))
                .flatten()
            else {
                return Ok(match absorb(flow, start, end) {
                    Absorbed::Advance => Settled::At(next),
                    Absorbed::Resume(target) => Settled::At(op_at(chunk, target)?),
                    Absorbed::Escaped(other) => Settled::Escaped(other),
                });
            };
            match absorb(flow, frame_start, frame_end) {
                Absorbed::Advance => return Ok(Settled::At(next)),
                // `target` can be the branch's own `end`, which is one past its
                // last instruction: `op_at` answers this frame's `op_end`
                // there, and the loop's own check closes the frame on the next
                // pass rather than a second rule doing it here.
                Absorbed::Resume(target) => return Ok(Settled::At(op_at(chunk, target)?)),
                Absorbed::Escaped(other) => {
                    match self
                        .activity
                        .frames
                        .pop()
                        .expect("the check above just observed one")
                        .kind
                    {
                        FrameKind::Select(frame) => {
                            flow = self.leave_branch(code, source, &frame, other)?;
                        }
                        FrameKind::Block(frame) => {
                            let resume = SelectResume {
                                done: frame.resume,
                                left: frame.resume,
                            };
                            flow = self.leave_select(code, source, frame.label, resume, other)?;
                        }
                        FrameKind::Guard(guard) => match self.settle_guard(
                            code,
                            source,
                            guard,
                            frame_start,
                            frame_end,
                            other,
                        )? {
                            finally::GuardLeft::Flow(left) => flow = left,
                            finally::GuardLeft::At(at) => return Ok(Settled::At(at)),
                        },
                        // A `LEAVE`/`ITERATE` that reached this
                        // loop, decided by the same `do_body_outcome` the
                        // nested form hands the answering `Flow` to. An
                        // `ITERATE` this loop consumes puts the frame back and
                        // resumes at the body's first op -- the same place
                        // `Op::LoopNext` resumes a pass that fell through.
                        FrameKind::Loop => {
                            match self
                                .flat_loop_step_escaped(code, chunk, registers, source, other)?
                            {
                                crate::run::FlatStep::Body(op_body) => {
                                    self.activity.frames.push(Frame {
                                        op_end: u32::MAX,
                                        start: frame_start,
                                        end: frame_end,
                                        kind: FrameKind::Loop,
                                    });
                                    return Ok(Settled::At(op_body));
                                }
                                crate::run::FlatStep::Done(escape) => flow = escape,
                            }
                        }
                    }
                }
            }
        }
    }

    /// What a `SELECT` does with a `Flow` that left one of its branches:
    /// `select_escape` and `leave_select`, exactly what `step`'s own `Select`
    /// arm and `Op::EnterOtherwise` do with the same `Flow`, and then the boundary
    /// wrapper around the whole arm runs.
    fn leave_branch(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        frame: &SelectFrame,
        flow: Flow,
    ) -> Result<Flow, Failure> {
        let flow = match frame.branch {
            Branch::When => match select_escape(frame.otherwise, flow) {
                // Still inside this `SELECT`: `EnterOtherwise` at the target's
                // own entry opens the next branch's frame, and this `WHEN`'s
                // branch did not finish -- control was redirected out of it,
                // so the end-of-branch boundary below is not owed.
                SelectEscape::Otherwise(target) => return Ok(Flow::Goto(target)),
                SelectEscape::Forward(flow) => flow,
            },
            // `Interp::leave_otherwise` is the whole of leaving this branch,
            // shared with `Op::EnterOtherwise`: the escape elevation is restored
            // and `leave_select` decides where control goes. **And no
            // end-of-branch boundary follows it**, because `OTHERWISE`'s
            // branch ends at the `END`, a real instruction with a boundary of
            // its own -- measured, a handler queued by the last clause of an
            // `OTHERWISE` and re-queued by its own handler is delivered at the
            // `END`'s line, not at the branch's.
            Branch::Otherwise => {
                return self.leave_otherwise(
                    code,
                    source,
                    frame.select,
                    frame.label,
                    frame.end,
                    frame.select_end,
                    flow,
                );
            }
        };
        let flow = self.leave_select(code, source, frame.label, frame.resume, flow)?;
        // A `LEAVE` or `ITERATE` that nothing around this `SELECT` can select
        // fails as it runs, so its branch never finishes and owes no boundary
        // (`r[instr.leave.error.trap]`).
        if (self.clause_exits || !self.activity.pending_traps.is_empty())
            && escape_finds_no_target(code, frame.select, &flow)
        {
            return Ok(flow);
        }
        // A matched `WHEN`'s branch is one closed with a synthetic instruction,
        // so it owes that instruction's boundary.
        self.end_promoted_branch(flow)
    }

    /// The frame [`Op::EnterWhen`] opens: the matched branch of the listed
    /// `WHEN` at `when`, belonging to the `SELECT` at `select`.
    fn when_frame(
        &self,
        code: &Code<'_>,
        chunk: &Chunk,
        select: usize,
        when: usize,
    ) -> Result<SelectFrame, Failure> {
        let (Some(select_instruction), Some(when_instruction)) = (
            code.body.instructions.get(select),
            code.body.instructions.get(when),
        ) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        let Some(parts) = select_parts(&select_instruction.kind) else {
            return Err(Loud::select_op_off_its_node().into());
        };
        let targets = when_targets(&when_instruction.kind, code.body.instructions.len());
        Ok(SelectFrame {
            select,
            label: parts.label,
            otherwise: parts.otherwise,
            select_end: parts.end,
            start: when + 1,
            end: targets.body_end,
            resume: when_resume(&targets),
            op_end: op_at(chunk, targets.body_end)?,
            branch: Branch::When,
        })
    }

    /// The frame [`Op::EnterOtherwise`] opens: the `OTHERWISE` branch of the
    /// `SELECT` at `select`.
    fn otherwise_frame(
        &self,
        code: &Code<'_>,
        chunk: &Chunk,
        select: usize,
    ) -> Result<SelectFrame, Failure> {
        let Some(select_instruction) = code.body.instructions.get(select) else {
            return Err(Loud::chunk_map_too_short().into());
        };
        let Some(parts) = select_parts(&select_instruction.kind) else {
            return Err(Loud::select_op_off_its_node().into());
        };
        let Some(otherwise) = parts.otherwise else {
            return Err(Loud::select_op_off_its_node().into());
        };
        let otherwise_end = parts
            .handlers
            .unwrap_or_else(|| otherwise_range(code.body.instructions.len(), parts.end));
        Ok(SelectFrame {
            select,
            label: parts.label,
            otherwise: parts.otherwise,
            select_end: parts.end,
            start: otherwise,
            end: otherwise_end,
            resume: otherwise_resume(code.body.instructions.len(), parts.end),
            op_end: op_at(chunk, otherwise_end)?,
            branch: Branch::Otherwise,
        })
    }

    /// One [`Op::CaseTest`]: whether register `case` answers true to `==`
    /// with register `src`, stored in `dst` as whether the value missed.
    #[inline(never)]
    fn case_test_op(
        &mut self,
        registers: RegFrame<'_>,
        case: u16,
        src: u16,
        dst: u16,
    ) -> Result<(), Failure> {
        let holds = self.case_test(registers.get(case), registers.get(src))?;
        // In range unconditionally: `SMALL_INT_MAX` is far above one. Stored
        // as the logical value `Op::JumpUnless` reads back.
        let missed = ObjRef::small_int(i64::from(!holds)).unwrap_or(ObjRef::NIL);
        registers.set(dst, missed);
        Ok(())
    }

    /// Whether register `reg` holds the Rexx logical value `1`.
    fn register_holds(&self, registers: RegFrame<'_>, reg: u16) -> Result<bool, Failure> {
        // A register this reads was written with a logical constant or the
        // small int `Op::CaseTest` stores, so no conversion is owed.
        crate::eval::truth_without_conversion(registers.get(reg))
            .ok_or_else(|| Loud::register_not_logical().into())
    }
}

/// Asserts, in debug, that the op naming instruction `named` from inside the
/// region of clause `index` names that region's own clause. Out of line, so
/// that what the message needs isn't in the frame of the driver's loop.
#[cfg_attr(debug_assertions, inline(never))]
fn debug_assert_names_the_clause(named: u32, index: usize, op: &str) {
    debug_assert_eq!(
        usize::cast_from(named),
        index,
        "a {op} op names an instruction that is not the clause of the region it sits in"
    );
}

/// The op instruction `target` resumes at, or the loud failure a chunk whose
/// map is shorter than its own body earns.
fn op_at(chunk: &Chunk, target: usize) -> Result<u32, Failure> {
    chunk
        .op_at(target)
        .ok_or_else(|| Loud::chunk_map_too_short().into())
}

impl Interp {
    /// What call site `site` does with `resolved`, which a call that found
    /// nothing kept there resolved under `generation`: a label or a builtin is
    /// kept at once, as both are fixed when the clause resolves, and anything
    /// else is a [`SiteKeep`] for when the call returns.
    #[inline(always)]
    fn missed_site(
        &mut self,
        chunk: &Chunk,
        site: u16,
        resolved: Resolved,
        generation: u32,
    ) -> Option<SiteKeep> {
        if let Resolved::Label(_) | Resolved::Builtin(_) = resolved {
            let repin = chunk.remember_call(site, resolved, generation, None);
            self.repin(repin);
            return None;
        }
        Some(self.site_keep(site, resolved, generation))
    }

    /// Runs the body a call op of `chunk` just entered, ending the keep it
    /// filed ([`Interp::take_entered_keep`]).
    fn run_entered(&mut self, chunk: &Chunk) -> Result<Ended, Failure> {
        let keep = self.take_entered_keep();
        let ended = self.run_activation();
        if let Some(keep) = keep {
            self.end_site_keep(chunk, keep, ended.is_ok());
        }
        ended
    }

    /// [`Interp::complete_subroutine`] for a `CALL` op of `chunk`, ending the
    /// keep an entered callee left.
    fn complete_site_subroutine(
        &mut self,
        chunk: &Chunk,
        started: Started<Ended>,
        base_indent: usize,
    ) -> Result<Flow, Failure> {
        match started {
            Started::Entered if self.activity.native_park.is_some() => {
                self.end_entered_keep(chunk, false);
                Err(self.refuse_unrooted_park())
            }
            Started::Entered => {
                let ended = self.run_entered(chunk);
                let ended = self.finish_call(ended)?;
                self.settle_call_result(ended, base_indent)
            }
            Started::Ran(_) => self.complete_subroutine(started, base_indent),
        }
    }

    /// Ends the keep of the parked call just popped, if it has one, for its
    /// callee that `returned` or not.
    #[cold]
    #[inline(never)]
    fn end_parked_keep(&mut self, chunk: &Chunk, returned: bool) {
        let popped = self.activity.parked_calls.len();
        if self
            .activity
            .parked_keeps
            .last()
            .is_some_and(|(at, _)| *at == popped)
            && let Some((_, keep)) = self.activity.parked_keeps.pop()
        {
            self.end_site_keep(chunk, keep, returned);
        }
    }
}

#[cfg(feature = "jit")]
pub(crate) mod jit_host;

#[cfg(test)]
thread_local! {
    pub(super) static FOLDED_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

mod catch;
pub(crate) mod plain;
pub(crate) use catch::{CallersCaught, CatchCompares, Caught, GuardInfo, RaisedCode};
mod finally;
pub(crate) use finally::ClaimedTrap;

#[cfg(test)]
mod tests;

//! `DO`/`LOOP`: the header, each kind of repetition, and the flat-loop path the op driver takes.

use super::{
    ArithError, BehaviourId, Body, ClauseOutcome, Code, CodeBody, CompareOp, ConditionTrace, Cow,
    Decoded, ExprRef, Failure, Flow, Instruction, InstructionKind, Interp, Loop, LoopConditional,
    LoopKind, Loud, NameShape, Novalue, Number, ObjRef, ProgramSource, Raised, RegFrame, SymbolId,
    compare_decoded, exact_small_int, raised_available_not_logical, raised_for_count_not_whole,
    raised_iterate_wrong_kind, raised_repetition_count_not_whole, raised_until_not_logical,
    raised_while_not_logical, shape_of, within_digits,
};
use crate::clause::{ClauseEntry, DeadlineCounted};
use crate::ir::Chunk;
use correxxt_cast::CastFrom;
use correxxt_num::Scaled;

/// [`FlatLoop::op_test`] for a loop whose condition is not in the stream.
const NO_TEST: u32 = u32::MAX;

/// What one pass of a `DO`/`LOOP` body just did, from `do_body_outcome`.
enum DoOutcome {
    /// The body ran off its end into the `END` clause.
    FellThrough,
    /// The `ITERATE` at `index`, naming this construct, cut the pass short. It
    /// is what the loop's next re-test is attributed to, because the loop is
    /// re-entered from inside the `ITERATE`, with it still the current
    /// instruction -- see [`HeaderClause::Iterate`].
    Iterated { index: usize },
    /// Stop: this `Flow` is the whole construct's final answer.
    Escaped(Flow),
}

/// Which clause a repeating `DO`/`LOOP`'s own header evaluation -- the
/// control advance, a `WHILE` test, an `UNTIL` test -- belongs to on this
/// pass.
#[derive(Clone, Copy)]
enum HeaderClause {
    /// The first pass: the `DO`/`LOOP` clause's own line.
    Do,
    /// The previous pass fell through to `END`.
    End,
    /// The previous pass ended in an `ITERATE`.
    Iterate {
        /// That `ITERATE`'s own index, so that a re-test which *fails* can be
        /// blamed on it: without it the failure is misattributed to the `DO`
        /// clause. **Not** at its `LeaveOrigin::indent`, which is that clause's
        /// own lexical one: measured, an `ITERATE` nested two blocks deep
        /// inside the body echoes at its own depth when it steps and at the
        /// *loop body's* depth on the failure path.
        index: usize,
        /// That `ITERATE` clause's own line -- `SIGL`'s quantity, which
        /// honours `clause_line_override` inside an `INTERPRET`.
        line: usize,
    },
}

/// One repeating loop being driven from the op
/// driver's own frame: the state a pass loop needs between passes, held here
/// because the pass loop is the driver's.
pub(crate) struct FlatLoop {
    /// The first op of the body, where every pass starts.
    pub(crate) op_body: u32,
    /// Where a pass boundary that does not end the loop continues:
    /// [`FlatLoop::op_body`], or [`FlatLoop::op_test`] where the `WHILE`'s
    /// test is left to its test region ([`Interp::flat_loop_header_general`]).
    op_next: u32,
    /// The loop's header test region ([`crate::ir::Op::LoopTest`]), or
    /// [`NO_TEST`] where its condition is not in the stream.
    op_test: u32,
    /// The body's own instruction range, which an escaping `Flow` is absorbed
    /// against exactly as the driver's own bounds absorb it.
    pub(crate) body_start: usize,
    pub(crate) end_index: usize,
    pub(crate) do_index: usize,
    resume: usize,
    label: Option<SymbolId>,
    pub(crate) do_indent: usize,
    pub(crate) loop_indent: usize,
    do_line: usize,
    end_line: usize,
    header_clause: HeaderClause,
    /// What a pass boundary tests beyond the advance. **The condition's own
    /// node is not held here**, because this outlives the borrow of `code` a
    /// reference to it would need; the node is read back off the `DO`
    /// instruction at the one point per pass that tests it.
    test: PassTest,
    counter: Option<LoopCounter>,
    state: LoopState,
    /// Parks during a full JIT warmup in this invocation. A loop already
    /// warm at entry shares its sample with other invocations.
    #[cfg(feature = "jit")]
    pub(crate) jit_parks: Option<u16>,
    /// The interactive-debug pause an `ITERATE` owes once its re-test has
    /// run, where that test is the loop's test region: taken by the region's
    /// [`crate::ir::Op::LoopTested`] ([`Interp::loop_tested`]).
    pub(crate) escape_pause: Option<Box<EscapePause>>,
}

/// What an `ITERATE`'s pause needs once the loop has taken the `ITERATE`
/// ([`Interp::escape_pause`]): the clause it pauses on, the state that clause
/// left, and the loop's indents for an `=` to echo it again at.
pub(crate) struct EscapePause {
    pub(crate) index: usize,
    pub(crate) is_leave: bool,
    pub(crate) boundary_done: bool,
    pub(crate) paused_clause: crate::clause::SavedClauseState,
    pub(crate) indents: Option<(usize, usize)>,
}

/// A flat loop's per-pass tests: `UNTIL` after the body, whether the header
/// takes [`Interp::flat_loop_header_general`] for a `WHILE` or a `COUNTER`,
/// and whether the condition is in a test region of the stream
/// ([`FlatLoop::op_test`]). They are bits of one byte, so a loop with none of
/// them pays one test of it per pass.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum PassTest {
    Plain = 0,
    Until = 1,
    General = 2,
    UntilGeneral = 3,
    StreamedUntil = 5,
    StreamedGeneral = 6,
    StreamedUntilGeneral = 7,
}

impl PassTest {
    fn of(body: &Loop) -> PassTest {
        match (&body.conditional, body.counter.is_some()) {
            (Some(cond), counted) if cond.until => {
                if counted {
                    PassTest::UntilGeneral
                } else {
                    PassTest::Until
                }
            }
            (Some(_), _) | (None, true) => PassTest::General,
            (None, false) => PassTest::Plain,
        }
    }

    /// The test's bits: its discriminant.
    fn bits(self) -> u8 {
        match self {
            PassTest::Plain => 0,
            PassTest::Until => 1,
            PassTest::General => 2,
            PassTest::UntilGeneral => 3,
            PassTest::StreamedUntil => 5,
            PassTest::StreamedGeneral => 6,
            PassTest::StreamedUntilGeneral => 7,
        }
    }

    fn until(self) -> bool {
        self.bits() & 1 != 0
    }

    fn general(self) -> bool {
        self.bits() & 2 != 0
    }

    /// Whether the condition is in a test region.
    fn streamed(self) -> bool {
        self.bits() & 4 != 0
    }

    /// This, for a loop whose condition is in a test region.
    fn with_stream(self) -> PassTest {
        match self {
            PassTest::Until | PassTest::StreamedUntil => PassTest::StreamedUntil,
            PassTest::General | PassTest::StreamedGeneral => PassTest::StreamedGeneral,
            PassTest::UntilGeneral | PassTest::StreamedUntilGeneral => {
                PassTest::StreamedUntilGeneral
            }
            // A loop with no condition has no test region.
            PassTest::Plain => PassTest::Plain,
        }
    }
}

impl FlatLoop {
    /// A `FlatLoop` naming nothing, which exists only to give
    /// [`Interp::flat_loop_start`] a box to write a real one into when the
    /// spare pool is empty. Every field is overwritten before anything reads
    /// one.
    const fn vacant() -> FlatLoop {
        FlatLoop {
            op_body: 0,
            op_next: 0,
            op_test: NO_TEST,
            body_start: 0,
            end_index: 0,
            do_index: 0,
            resume: 0,
            label: None,
            do_indent: 0,
            loop_indent: 0,
            do_line: 0,
            end_line: 0,
            header_clause: HeaderClause::Do,
            test: PassTest::Plain,
            counter: None,
            state: LoopState::Forever,
            #[cfg(feature = "jit")]
            jit_parks: None,
            escape_pause: None,
        }
    }

    /// Whether the pass boundary's `step` went on to this loop's test
    /// region, whose `LoopTested` then owes an `ITERATE`'s pause.
    pub(crate) fn tests_in_region(&self, step: &FlatStep) -> bool {
        matches!(step, FlatStep::Body(at) if *at == self.op_test && self.op_test != NO_TEST)
    }

    /// The instruction a failing `UNTIL` is blamed on: the `ITERATE` that came
    /// back to the loop, or the `END` the pass fell through to.
    fn until_index(&self) -> usize {
        match self.header_clause {
            HeaderClause::Iterate { index, .. } => index,
            HeaderClause::Do | HeaderClause::End => self.end_index,
        }
    }

    /// Which clause a header or `UNTIL` test on this pass belongs to.
    fn header_line(&self) -> usize {
        match self.header_clause {
            HeaderClause::Do => self.do_line,
            HeaderClause::End => self.end_line,
            HeaderClause::Iterate { line, .. } => line,
        }
    }
}

/// What a header clause's own answer means: `Some(flow)` is the
/// loop finishing, `None` is one more pass.
fn flat_header_outcome(
    header: ClauseOutcome<bool>,
    resume: usize,
) -> Result<Option<Flow>, Failure> {
    match header {
        ClauseOutcome::Ended(exit) => Ok(Some(Flow::Exit(exit.value()))),
        ClauseOutcome::Ran(Err(failure)) => Err(failure),
        ClauseOutcome::Ran(Ok(false)) => Ok(Some(Flow::Goto(resume))),
        ClauseOutcome::Ran(Ok(true)) => Ok(None),
    }
}

/// The `WHILE`/`UNTIL` of the `DO`/`LOOP` at `index`, read back off
/// the instruction because a [`FlatLoop`] outlives any borrow of `code`.
fn loop_conditional_of<'a>(code: &'a Code<'_>, index: usize) -> Option<&'a LoopConditional> {
    match &code.body.instructions.get(index)?.kind {
        InstructionKind::Do(body) | InstructionKind::Loop(body) => body.conditional.as_ref(),
        _ => None,
    }
}

/// What `Interp::flat_loop_start` decided.
pub(crate) enum FlatStart {
    /// Driven from the driver's frame. The state is on `Activity::flat_loops`;
    /// this is the body's own instruction range, which the driver's frame
    /// absorbs an escaping `Flow` against.
    Flat { body_start: usize, end_index: usize },
    /// Driven from the driver's frame as [`FlatStart::Flat`] is, with the
    /// first header test still to run, from the region at op `test`.
    Test {
        body_start: usize,
        end_index: usize,
        test: u32,
    },
    /// The header said zero passes, so the construct is already over.
    Ended(Flow),
    /// An unlabelled `DO; ... END` block whose `DO` clause has run: the body
    /// runs inline and its `END` is an ordinary clause, with nothing pushed.
    Block,
    /// A `DO LABEL name; ... END` block whose `DO` clause has run: the body
    /// runs inline like [`FlatStart::Block`]'s, under a frame that a `LEAVE`
    /// naming the label leaves it through, and which the compiled op in front
    /// of the `END` closes (`r[instr.reply.group]`).
    LabelledBlock,
}

/// What one pass boundary decided.
/// [`Interp::quick_pass`]'s answer.
#[cfg(feature = "jit")]
pub(crate) struct QuickPass {
    pub(crate) kind: QuickKind,
    /// The `END`'s line, which the header clause runs at.
    pub(crate) line: usize,
    /// The `END`'s instruction, which the header clause is, as
    /// `flat_loop_step` makes it for a header blamed on the `END`.
    pub(crate) end_index: usize,
    /// The value indent a pass that carries on leaves.
    pub(crate) open_indent: usize,
    /// The loop's `WHILE` or `UNTIL`, run from its ops in
    /// `Chunk::conditions`, which compiled code tests as the pass boundary
    /// would: an `UNTIL` in its own clause in front of the step, a `WHILE`
    /// after it in the header's.
    pub(crate) test: QuickTest,
}

/// Which condition a [`QuickPass`] tests.
#[cfg(feature = "jit")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum QuickTest {
    None,
    While,
    Until,
}

/// What a quick pass steps.
#[cfg(feature = "jit")]
pub(crate) enum QuickKind {
    /// The control variable in `slot`, by `step`, while it has not passed
    /// `to` or counted out its `FOR` budget.
    Controlled {
        slot: usize,
        step: i64,
        to: i64,
        for_remaining: Option<u64>,
    },
    /// `DO expr`: one fewer of `remaining`, while any are left.
    Count { remaining: u64 },
    /// `DO FOREVER`: nothing but the header clause.
    Forever,
}

pub(crate) enum FlatStep {
    /// One more pass, from this op.
    Body(u32),
    /// The construct is over and this is its answer.
    Done(Flow),
}

/// What [`Interp::open_loop_test`] decided.
pub(crate) enum TestOpen {
    /// The header clause is open and the condition's ops come next.
    Run(ClauseEntry),
    /// The header ended the loop before its condition was needed.
    Done(Flow),
}

/// What drives one repeating `DO`/`LOOP`'s own iteration, once its header
/// has already been evaluated and validated -- everything `LoopKind` can be
/// except `Simple` (a block, which never repeats and never builds one of
/// these).
enum LoopState {
    Forever,
    /// `DO expr`: a fixed repeat count, decremented to zero.
    Count {
        remaining: u64,
    },
    /// `DO name OVER expr`: binds `control` to each of `items` in turn. A stem
    /// target iterates its tails in this crate's order (Deviation 1).
    OverItems {
        control: SymbolId,
        /// [`control_slot`], taken once when this loop was entered.
        at: Option<usize>,
        snapshot: ObjRef,
        items: Vec<ObjRef>,
        next: usize,
        remaining: Option<u64>,
    },
    /// `DO i = initial TO to BY by FOR for_count`. `to`/`for_remaining` are
    /// `None` when that keyword was not written at all (an absent `TO`
    /// loops until `LEAVE` or `FOR` stops it, exactly like `FOREVER` with a
    /// control variable riding along); `by` is never absent here --
    /// `setup_controlled` already defaulted it to `1`.
    Controlled {
        control: SymbolId,
        /// [`control_slot`], taken once when this loop was entered.
        at: Option<usize>,
        current: ControlValue,
        to: Option<Number>,
        by: Number,
        for_remaining: Option<u64>,
        /// `TO`/`BY` as plain integers, and the precision they hold for.
        cached_digits: u64,
        to_int: Option<i64>,
        by_int: Option<i64>,
        /// `TO`/`BY` as [`Scaled`] values, where their digits fit one.
        to_scaled: Option<Scaled>,
        by_scaled: Option<Scaled>,
        /// Whether the control variable is spelled simple, stem or compound.
        shape: NameShape,
        /// Whether at least one candidate iteration has already been decided, which
        /// is exactly the "not the first pass" test: it selects between "read the
        /// value the header computed" and "increment it, tracing on both sides of
        /// the addition". A `bool` on the state rather than a flag threaded through
        /// the pass loop because `loop_advance` is the only reader and the only
        /// writer, and because it has to survive an `ITERATE`, which re-enters that
        /// function without passing through the top of the driver's loop.
        stepped: bool,
    },
    /// `DO WITH INDEX i ITEM v OVER expr`: steps the supplier the target
    /// answered `SUPPLIER` with.
    With(Box<WithState>),
    /// A controlled loop whose header value or control variable is an object:
    /// driven by message, as every controlled loop is driven.
    ObjectControlled(Box<ObjectControl>),
}

/// A controlled loop driven by the operator sends themselves: `+` with `BY`
/// at the increment and the `TO` comparison on what the control holds, each
/// answer kept as it is.
struct ObjectControl {
    control: SymbolId,
    /// [`control_slot`], taken once when this loop was entered.
    at: Option<usize>,
    shape: NameShape,
    /// The first pass's value, until that pass binds it.
    initial: Option<ObjRef>,
    to: Option<ObjRef>,
    by: ObjRef,
    /// Whether the comparison is `<` (a negative `BY`) rather than `>`.
    descending: bool,
    for_remaining: Option<u64>,
    stepped: bool,
}

/// A controlled header's `+` answers where one of its values is an object.
#[derive(Default)]
pub(crate) struct ObjectHeader {
    initial: Option<ObjRef>,
    to: Option<ObjRef>,
    by: Option<ObjRef>,
    descending: bool,
}

impl FlatLoop {
    /// Estimate the passes still to run at a backedge from the last
    /// header's numbers. A body can change the control variable and an
    /// early exit can shorten the loop. Only use this to price compilation.
    #[cfg(feature = "jit")]
    pub(crate) fn estimated_passes_left(&self) -> Option<u64> {
        match &self.state {
            LoopState::Count { remaining } => Some(*remaining),
            LoopState::Controlled {
                current: ControlValue::Small(value),
                to_int: Some(bound),
                by_int: Some(step),
                for_remaining,
                ..
            } if *step != 0 => {
                let remaining = bound.abs_diff(*value) / step.unsigned_abs();
                Some(remaining.min(for_remaining.unwrap_or(u64::MAX)))
            }
            LoopState::Controlled { for_remaining, .. } => *for_remaining,
            _ => None,
        }
    }

    /// The key [`Activity::loop_objects`] holds this loop's objects under
    /// where it is driven by message: its boxed state's address, which stays
    /// put for the loop's life.
    ///
    /// [`Activity::loop_objects`]: crate::activity::Activity::loop_objects
    pub(crate) fn object_key(&self) -> Option<usize> {
        match &self.state {
            LoopState::ObjectControlled(ctl) => Some(object_key(ctl)),
            _ => None,
        }
    }
}

/// [`FlatLoop::object_key`] for the boxed state itself.
fn object_key(ctl: &ObjectControl) -> usize {
    std::ptr::from_ref(ctl).addr()
}

/// A `DO WITH` loop's supplier and the names it binds.
struct WithState {
    index: Option<SymbolId>,
    item: Option<SymbolId>,
    supplier: ObjRef,
    /// Whether the next advance is the first, which reads the supplier's
    /// current pair rather than stepping past it.
    first: bool,
    remaining: Option<u64>,
}

/// A loop's `COUNTER` variable and the passes entered so far
#[derive(Clone, Copy)]
struct LoopCounter {
    name: SymbolId,
    /// [`control_slot`], taken once when this loop was entered.
    at: Option<usize>,
    shape: NameShape,
    passes: u64,
}

impl LoopCounter {
    fn of(code: &Code<'_>, body: &Loop) -> Option<LoopCounter> {
        let name = body.counter?;
        Some(LoopCounter {
            name,
            at: control_slot(code, name),
            shape: shape_of(code.symbols.name(name).as_bytes()),
            passes: 0,
        })
    }
}

/// A controlled loop's running control value.
enum ControlValue {
    Small(i64),
    Wide(Number),
    /// A short value, with the inline handle the pass that made it bound:
    /// while the control variable still holds that handle, the value is
    /// this one without the variable being read as a number.
    Scaled {
        value: Scaled,
        handle: ObjRef,
    },
}

impl ControlValue {
    /// The value as a `Number`, borrowed when it already is one.
    fn number(&self) -> Cow<'_, Number> {
        match self {
            ControlValue::Small(value) => Cow::Owned(Number::from_i64(*value)),
            ControlValue::Wide(number) => Cow::Borrowed(number),
            ControlValue::Scaled { value, .. } => Cow::Owned(value.to_number()),
        }
    }

    /// `number` as the value a pass bound as `handle`: kept as a [`Scaled`]
    /// where the handle carries the value's rendering, so the next pass can
    /// recognise it.
    fn bound(number: Number, handle: ObjRef) -> ControlValue {
        if let Decoded::Text(_) = handle.decode()
            && let Some(value) = number.scaled()
        {
            return ControlValue::Scaled { value, handle };
        }
        ControlValue::Wide(number)
    }

    /// The value as an integer the bound test may compare exactly, or `None`
    /// when the fuzzed comparison has to run instead. The caller supplies the
    /// other half of the interpreter's condition, that `NUMERIC FUZZ` is zero.
    fn small(&self, digits: u64) -> Option<i64> {
        match self {
            ControlValue::Small(value) => within_digits(*value, digits).then_some(*value),
            ControlValue::Wide(_) | ControlValue::Scaled { .. } => None,
        }
    }
}

/// What one expression of a `DO`/`LOOP` header is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HeaderRole {
    /// A controlled loop's own starting value. Echoed under no tag at all:
    /// measured, `trace i` over `do ii = 1 to 2` shows the initial value's
    /// `>L>` line and then `>K>   "TO"`, with no `>K>` of its own.
    Initial,
    To,
    By,
    /// A controlled loop's `FOR`.
    For,
    /// A bare `DO expr`'s repeat count, **echoed under the `FOR` tag** (a bare
    /// repeat count is traced under `FOR`, the same as an explicit `DO ... FOR
    /// n`), and validated against 26.2 where a `FOR` is 26.3.
    Count,
    /// `DO name OVER expr`'s target, echoed under the `OVER` tag.
    Over,
    /// `DO WITH ... OVER expr`'s target, echoed under the `WITH` tag.
    With,
    /// A `COUNTER` variable's reset to `0`, ahead of every header
    /// expression. Its slot has no expression.
    Counter,
    /// The `FOR` count of `DO name OVER expr FOR expr` and of `DO WITH ... OVER
    /// expr FOR expr`, **echoed under the `FOR` tag** (`do qq over zs for 1`
    /// prints `>K> "FOR" => "1"`, on both `trace i` and `trace r` -- the same
    /// tag a controlled loop's own `FOR` and a bare `DO`'s repeat count carry;
    /// `do_with_trace.rex` measures the `DO WITH` form).
    OverFor,
}

impl HeaderRole {
    /// The `>K>` tag this value's own echo carries, or `None` for the one role
    /// that echoes nothing: `Initial`, a control variable's own starting value
    /// (its own doc has the transcript).
    pub(crate) fn keyword(self) -> Option<&'static str> {
        match self {
            HeaderRole::Initial => None,
            HeaderRole::To => Some("TO"),
            HeaderRole::By => Some("BY"),
            HeaderRole::For | HeaderRole::Count | HeaderRole::OverFor => Some("FOR"),
            HeaderRole::Over => Some("OVER"),
            HeaderRole::With => Some("WITH"),
            HeaderRole::Counter => Some("COUNTER"),
        }
    }
}

/// The header expressions of one `DO`/`LOOP`, in **the order they are
/// evaluated**, which is the order they were written in
/// (`Controlled::order`, recorded because an expression can have side
/// effects).
pub(crate) struct HeaderPlan {
    roles: [HeaderRole; 5],
    len: usize,
}

impl HeaderPlan {
    fn new() -> HeaderPlan {
        HeaderPlan {
            roles: [HeaderRole::Initial; 5],
            len: 0,
        }
    }

    fn push(&mut self, role: HeaderRole) {
        debug_assert!(
            self.len < self.roles.len(),
            "a DO/LOOP header has more slots than a COUNTER, TO, BY, FOR and one control value"
        );
        self.roles[self.len] = role;
        self.len += 1;
    }

    /// The roles in evaluation order.
    pub(crate) fn roles(&self) -> &[HeaderRole] {
        &self.roles[..self.len]
    }
}

/// The header of `body`.
pub(crate) fn loop_header_plan(body: &Loop) -> HeaderPlan {
    let mut plan = HeaderPlan::new();
    if body.counter.is_some() {
        plan.push(HeaderRole::Counter);
    }
    match &body.kind {
        // A block and a `FOREVER` loop each have no header expression at all.
        LoopKind::Simple | LoopKind::Forever => {}
        // `count_loop`'s own parser always calls `opt_expr`, which can answer
        // `None`; nothing in this crate's tests reaches `DO` with truly
        // nothing after it and no recognised keyword either, because
        // `create_loop`'s own `at_end()` check catches a bare `DO` first and
        // builds `LoopKind::Simple` instead.
        LoopKind::Count(None) => {}
        LoopKind::Count(Some(_)) => plan.push(HeaderRole::Count),
        LoopKind::Controlled(ctrl) => {
            plan.push(HeaderRole::Initial);
            // In the order they are written in, which is the order of the ids
            // (r[instr.do.control]).
            let mut parts = [
                (ctrl.to, HeaderRole::To),
                (ctrl.by, HeaderRole::By),
                (ctrl.for_count, HeaderRole::For),
            ];
            parts.sort_unstable_by_key(|&(expr, _)| expr);
            for (expr, role) in parts {
                if expr.is_some() {
                    plan.push(role);
                }
            }
        }
        LoopKind::Over { for_count, .. } => {
            plan.push(HeaderRole::Over);
            if for_count.is_some() {
                plan.push(HeaderRole::OverFor);
            }
        }
        LoopKind::With { for_count, .. } => {
            plan.push(HeaderRole::With);
            if for_count.is_some() {
                plan.push(HeaderRole::OverFor);
            }
        }
    }
    plan
}

/// The expression `role` names in `kind`, or `None` when that kind has no
/// expression for it.
fn header_expr_for<'a>(
    body: &'a CodeBody,
    kind: &'a LoopKind,
    role: HeaderRole,
) -> Option<ExprRef<'a>> {
    let expr = match (kind, role) {
        (LoopKind::Count(expr), HeaderRole::Count) => expr.as_ref(),
        (LoopKind::Controlled(ctrl), HeaderRole::Initial) => Some(&ctrl.initial),
        (LoopKind::Controlled(ctrl), HeaderRole::To) => ctrl.to.as_ref(),
        (LoopKind::Controlled(ctrl), HeaderRole::By) => ctrl.by.as_ref(),
        (LoopKind::Controlled(ctrl), HeaderRole::For) => ctrl.for_count.as_ref(),
        (LoopKind::Over { target, .. }, HeaderRole::Over) => Some(target),
        (LoopKind::Over { for_count, .. }, HeaderRole::OverFor) => for_count.as_ref(),
        (LoopKind::With { target, .. }, HeaderRole::With) => Some(target),
        (LoopKind::With { for_count, .. }, HeaderRole::OverFor) => for_count.as_ref(),
        _ => None,
    };
    expr.map(|expr| body.expr(*expr))
}

/// The expression of `body`'s header at `slot` -- the compiled stream's own
/// addressing, where a slot is a position in [`HeaderPlan::roles`].
pub(crate) fn loop_header_slot<'a>(
    code: &'a CodeBody,
    header: &'a Loop,
    slot: u32,
) -> Option<ExprRef<'a>> {
    let plan = loop_header_plan(header);
    let role = *plan.roles().get(usize::cast_from(slot))?;
    header_expr_for(code, &header.kind, role)
}

/// One `DO`/`LOOP` header's evaluated and validated values.
#[derive(Default)]
pub(crate) struct LoopHeaderValues {
    /// A controlled loop's starting value, rounded at the digits in force,
    /// **in the representation the header's own value was in** -- an integer
    /// stays one, so the first pass's bound test can be the exact comparison
    /// the interpreter makes for two integer objects.
    initial: Option<ControlValue>,
    to: Option<Number>,
    by: Option<Number>,
    /// A `FOR`'s own budget, from either a controlled loop's `FOR` or a
    /// `DO OVER`'s.
    for_remaining: Option<u64>,
    /// A `DO OVER`'s target value.
    over: Option<ObjRef>,
    /// The supplier a `DO WITH`'s target answered `SUPPLIER` with.
    supplier: Option<ObjRef>,
    /// The register `over` or the `DO WITH` target was evaluated into, `None`
    /// off the compiled engine and for every other loop.
    /// [`Interp::flat_loop_start`] writes the snapshot or the supplier back
    /// into it, which roots it while the loop runs.
    pub(crate) over_register: Option<u16>,
    /// A bare `DO expr`'s repeat count.
    count: Option<u64>,
    /// Where a controlled header's value is an object, every `+` answer.
    objects: Option<Box<ObjectHeader>>,
}

impl Interp {
    /// One header value's own `>K>` line, at the `DO`/`LOOP` clause's own
    /// indent, for the roles that echo one.
    pub(crate) fn echo_header_value(
        &mut self,
        role: HeaderRole,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let Some(keyword) = role.keyword() else {
            return Ok(());
        };
        // `trace_keyword` carries its own `results` gate, so this is not a second
        // decision about whether to *print*: it decides whether to render the
        // value into a `Vec` at all, which an untraced run has no use for. The
        // same shape and the same reason as `bind_control`'s own check, one level
        // down from where that one sits.
        if !self.trace_mode().results {
            return Ok(());
        }
        let text = self.traced_string_value_text(value)?;
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            keyword,
            &text,
        );
        // A refused header line stops setup before the next expression
        // or the initial control binding. A COUNTER reset has already
        // stored zero, but the rest of its header must not run either.
        self.raise_refused_trace()
    }

    /// One `Op::LoopHeaderValue`: a `COUNTER`'s reset, or `value` validated
    /// and filed in `values` with the register `src` it came from where that
    /// register roots the running loop's snapshot or supplier.
    pub(crate) fn file_header_value(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        role: HeaderRole,
        src: u16,
        value: ObjRef,
        values: &mut LoopHeaderValues,
    ) -> Result<(), Failure> {
        match role {
            HeaderRole::Counter => return self.reset_loop_counter(code, instruction, value),
            HeaderRole::Over | HeaderRole::With => values.over_register = Some(src),
            _ => {}
        }
        self.accept_header_value(role, value, values)
    }

    /// Validates one header value against whatever its role requires and files
    /// it in `values`.
    fn accept_header_value(
        &mut self,
        role: HeaderRole,
        value: ObjRef,
        values: &mut LoopHeaderValues,
    ) -> Result<(), Failure> {
        match role {
            // **The rounded value and the representation it arrived in.** For
            // an integer inside `DIGITS` it is a no-op, so the two arms carry
            // the same worth and differ only in what [`ControlValue::small`]
            // may then answer.
            HeaderRole::Initial => {
                let digits = self.activation().settings.digits();
                // **The `Number` is built only by the arm that keeps it.**
                // `ControlValue::Small` carries the `i64` the tag already
                // holds, so asking `header_number` first and then discarding
                // its answer builds a digit vector for every ordinary counted
                // loop and throws it away. What that call would have checked
                // -- an object in an operand position, a non-numeric value --
                // a tagged integer cannot fail.
                values.initial = Some(match value.decode() {
                    Decoded::SmallInt(small) if within_digits(small, digits) => {
                        ControlValue::Small(small)
                    }
                    _ => {
                        let mut number = None;
                        self.header_number(value, &mut number)?;
                        match number {
                            Some(number) => ControlValue::Wide(number),
                            None => return self.accept_object_header(role, value, values),
                        }
                    }
                });
            }
            // An object goes by message; the other values stay numbers, which
            // [`Interp::object_control_state`] turns into the objects their
            // `+` would answer.
            HeaderRole::To | HeaderRole::By => {
                let place = if role == HeaderRole::To {
                    &mut values.to
                } else {
                    &mut values.by
                };
                if !self.header_number(value, place)? {
                    self.accept_object_header(role, value, values)?;
                }
            }
            // **The rendering is built inside the failing arm**, because a
            // count is nearly always whole and the copy only ever reaches the
            // message: hoisting it renders and frees a string per loop header
            // to serve a branch that is not taken.
            // **`exprf` and `exprr` are the two `reqstr` contexts in a `DO`
            // header, and the three numeric positions above are not.**
            // `FOR` and `WHILE` convert with
            // the string request followed by a number conversion,
            // where a controlled loop sends `+`
            // to the value instead, which is a message to the object
            // and is 97.1 rather than a conversion -- `eval.rs`'s
            // `object_operand_tests` is that half.
            HeaderRole::For | HeaderRole::OverFor => {
                let converted = self.required_string_value(value)?;
                self.count_lostdigits(converted)?;
                values.for_remaining = Some(match self.whole_nonneg(converted) {
                    Some(count) => count,
                    None => {
                        let found = self.error_name_text(value)?;
                        return Err(raised_for_count_not_whole(&found).into());
                    }
                });
            }
            HeaderRole::Count => {
                let converted = self.required_string_value(value)?;
                self.count_lostdigits(converted)?;
                values.count = Some(match self.whole_nonneg(converted) {
                    Some(count) => count,
                    None => {
                        let found = self.error_name_text(value)?;
                        return Err(raised_repetition_count_not_whole(&found).into());
                    }
                });
            }
            // `DO OVER` hands its target to the array request -- see
            // [`Interp::over_snapshot`].
            HeaderRole::Over => values.over = Some(value),
            HeaderRole::With => values.supplier = Some(self.with_supplier(value)?),
            // [`Interp::file_header_value`] answers this role itself.
            HeaderRole::Counter => {}
        }
        Ok(())
    }

    /// The supplier `value` answers `SUPPLIER` with, 98.994
    /// when that is not a `Supplier`.
    fn with_supplier(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        let caller = self.caller();
        let answered = pinned!(
            self,
            crate::pinning::PinKind::LoopHeader,
            self.send_message(value, b"SUPPLIER", None, &[], caller)
        )?;
        if let Some(supplier) = answered {
            self.roots.activity_mut().push_temp(supplier);
            let class = self.class_of_value(supplier);
            let wanted = self.object_model().held.supplier;
            if let Some(class) = class
                && self.classes().is_a(class, wanted)
            {
                return Ok(supplier);
            }
        }
        let found = self.error_name_text(value)?;
        Err(Raised::syntax(98, 994, vec![found]).into())
    }

    /// A `COUNTER`'s reset to `value` and its `>K>` line, at the `DO`/`LOOP`
    /// clause's own indent, before any header expression runs.
    fn reset_loop_counter(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let (InstructionKind::Do(body) | InstructionKind::Loop(body)) = &instruction.kind else {
            return Err(Loud::loop_op_off_its_node().into());
        };
        let Some(counter) = LoopCounter::of(code, body) else {
            return Err(Loud::loop_op_off_its_node().into());
        };
        let indent = self.activity.clause_state.current_value_indent;
        self.bind_control(code, counter.name, indent, value, counter.at, counter.shape)?;
        self.echo_header_value(HeaderRole::Counter, value)?;
        Ok(())
    }

    /// One pass's `COUNTER` assignment and its `>K>` line, at the loop body's
    /// indent.
    fn count_pass(
        &mut self,
        code: &Code<'_>,
        counter: &mut LoopCounter,
        loop_indent: usize,
    ) -> Result<(), Failure> {
        counter.passes += 1;
        let value = self.counted(usize::try_from(counter.passes).unwrap_or(usize::MAX));
        // A pass's own frame: the counter variable roots `value` once it is
        // bound, so nothing pushed here outlives the pass.
        let pass = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(value);
        self.bind_control(
            code,
            counter.name,
            loop_indent,
            value,
            counter.at,
            counter.shape,
        )?;
        if self.trace_mode().results {
            let text = self.traced_string_value_text(value)?;
            self.trace_keyword(loop_indent, "COUNTER", &text);
        }
        self.roots.activity_mut().pop_frame(pass);
        Ok(())
    }

    /// The conversion for `DO OVER`:
    /// the array whose items it binds in turn.
    fn over_target_array(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        if self.array_slots_of(value).is_some() {
            return Ok(value);
        }
        let converted = self.request_array_value(value)?;
        if let Some(converted) = converted
            && self.array_slots_of(converted).is_some()
        {
            return Ok(converted);
        }
        let found = self.error_name_text(value)?;
        Err(Raised::object_not_single_dimensional(&found).into())
    }

    /// The array conversion, which is a message
    /// send on one path and a direct call on the other: `None` where a
    /// primitive has no `MAKEARRAY`, and otherwise what the send answers.
    pub(crate) fn request_array_value(&mut self, value: ObjRef) -> Result<Option<ObjRef>, Failure> {
        let caller = self.caller();
        if self.is_base_class(value) {
            if self.lookup(value, b"MAKEARRAY", None).is_none() {
                return Ok(None);
            }
            return pinned!(
                self,
                crate::pinning::PinKind::Conversion,
                self.send_message(value, b"MAKEARRAY", None, &[], caller)
            );
        }
        let wanted = self.text_built(b"ARRAY".to_vec());
        self.roots.activity_mut().push_temp(wanted);
        pinned!(
            self,
            crate::pinning::PinKind::Conversion,
            self.send_message(value, b"REQUEST", None, &[Some(wanted)], caller)
        )
    }

    /// The values a `DO OVER` binds its control variable to: the **non-empty**
    /// slots of what [`Interp::over_target_array`] converts the target into.
    fn over_snapshot(&mut self, value: ObjRef) -> Result<(ObjRef, Vec<ObjRef>), Failure> {
        let array = self.over_target_array(value)?;
        // Rooted before its slots are read out: a converted array is a
        // different object from the target the source named, and its items
        // are reachable only through it.
        if array != value {
            self.roots.activity_mut().push_temp(array);
        }
        let items: Vec<ObjRef> = match self.heap.get(array).map(|object| &object.body) {
            Some(Body::Array { slots, .. }) => slots.iter().flatten().copied().collect(),
            _ => vec![array],
        };
        // Every item is already reachable here, which is what `alloc_with`
        // collecting before it allocates asks of this site.
        let snapshot = self.alloc_charged(
            BehaviourId::ARRAY,
            Body::array(items.iter().copied().map(Some).collect()),
        );
        self.roots.activity_mut().push_temp(snapshot);
        debug_assert_eq!(
            unshared!(
                self,
                self.array_slots(snapshot).map(|slots| slots
                    .iter()
                    .copied()
                    .flatten()
                    .collect::<Vec<_>>())
            )
            .as_deref(),
            Some(items.as_slice()),
            "a DO OVER's cursor is not the snapshot's own slots, so the snapshot does not root it"
        );
        Ok((snapshot, items))
    }

    /// One controlled-loop header value as the `Number` the loop runs on:
    /// numeric (41.1 if not) and rounded at the digits in force, filed in
    /// `place`. `false`, with nothing filed, for an operator receiver, which
    /// the header sends `+` instead.
    fn header_number(
        &mut self,
        value: ObjRef,
        place: &mut Option<Number>,
    ) -> Result<bool, Failure> {
        let entry_digits = self.activation().settings.digits();
        // **A tagged integer no wider than `DIGITS` is its own rounding**, so
        // the unary `+` below has nothing to do to it and the general path
        // only spends: `arith_operand` builds a `Number`, the addition copies
        // it into a zero-left fast path, rounds it, and copies it out again.
        // Neither of the two checks the general path makes can fail here --
        // the tag holds no object for `operator_operand_gap` to find, and an
        // integer is numeric -- so this answers directly.
        if let Decoded::SmallInt(small) = value.decode()
            && within_digits(small, entry_digits)
        {
            let shortcut = Number::from_i64(small);
            // The tripwire, not the test: a disagreement is invisible in the
            // answer for every program that stays inside the tag, which is
            // why it is asserted on every header of every program the debug
            // gate runs rather than probed once.
            debug_assert_eq!(
                Ok(&shortcut),
                round_via_unary_plus(Number::from_i64(small), entry_digits).as_ref(),
                "a tagged integer within DIGITS {entry_digits} is not its own unary +"
            );
            *place = Some(shortcut);
            return Ok(true);
        }
        // **A short number spelled in the handle is its own rounding too**:
        // no longer than DIGITS, so LOSTDIGITS has nothing to say and the
        // unary `+` hands it back unchanged, and text in a handle is no
        // object for an operator to be sent to.
        if let Decoded::Text(_) = value.decode()
            && let crate::value::QuickOperand::Scaled(scaled, _) = self.quick_operand(value)
            && u64::from(scaled.digit_count()) <= entry_digits
            && let Ok(number) = self.to_number(value)
        {
            debug_assert_eq!(
                Ok(&number),
                round_via_unary_plus(number.clone(), entry_digits).as_ref(),
                "a short number within DIGITS {entry_digits} is not its own unary +"
            );
            *place = Some(number);
            return Ok(true);
        }
        let result = self.header_number_body(value, entry_digits);
        // Blamed on any failure past the object-position check above, not
        // only `arith_operand`'s own conversion -- the same reason
        // `Interp::arith_general` (`eval.rs`) blames its own whole
        // computation rather than only `Interp::arith_left_operand`'s.
        // Measured: `numeric digits 1; s. = '9.9E999999999'; do i = s. to
        // 5` is 42.901 with the frame, past a conversion that already
        // succeeded -- `round_via_unary_plus`'s own range check is what
        // raises, still inside the same forwarded unary `+`.
        if result.is_err() {
            self.blame_forwarded_operator(b"+", value);
        }
        self.serve_posted_halt();
        *place = result?;
        Ok(place.is_some())
    }

    /// A controlled header value once the header holds an object:
    /// the setup's `+`, a message
    /// to an object (97.1 where it has no `+`), whose answer is kept as it is.
    /// `BY`'s answer is sent the setup's `<` against 0 for the direction.
    #[cold]
    #[inline(never)]
    fn accept_object_header(
        &mut self,
        role: HeaderRole,
        value: ObjRef,
        values: &mut LoopHeaderValues,
    ) -> Result<(), Failure> {
        let answer = self.apply_prefix(correxxt_parse::PrefixOp::Plus, value)?;
        self.roots.activity_mut().push_temp(answer);
        let descending = if role == HeaderRole::By {
            let zero = self.counted(0);
            let below = self.apply_binary(correxxt_parse::Operator::LessThan, answer, zero)?;
            self.truth(below, Raised::not_logical)?
        } else {
            false
        };
        let objects = values.objects.get_or_insert_with(Box::default);
        match role {
            HeaderRole::Initial => objects.initial = Some(answer),
            HeaderRole::To => objects.to = Some(answer),
            _ => {
                objects.by = Some(answer);
                objects.descending = descending;
            }
        }
        Ok(())
    }

    /// The loop state for a controlled header that holds an object; a value
    /// the header converted as a number stays one.
    fn object_control_state(
        &mut self,
        code: &Code<'_>,
        control: SymbolId,
        values: &LoopHeaderValues,
        objects: &ObjectHeader,
    ) -> LoopState {
        let digits = self.activation().settings.digits();
        let initial = match (objects.initial, &values.initial) {
            (Some(initial), _) => initial,
            (None, Some(initial)) => self.control_number_object(initial.number().as_ref(), digits),
            (None, None) => ObjRef::NIL,
        };
        let to = match (objects.to, &values.to) {
            (Some(to), _) => Some(to),
            (None, Some(to)) => Some(self.control_number_object(to, digits)),
            (None, None) => None,
        };
        let (by, descending) = match (objects.by, &values.by) {
            (Some(by), _) => (by, objects.descending),
            (None, Some(by)) => (self.control_number_object(by, digits), by.signum() < 0),
            (None, None) => (self.counted(1), false),
        };
        self.hold_object_control(Box::new(ObjectControl {
            control,
            at: control_slot(code, control),
            shape: shape_of(code.symbols.name(control).as_bytes()),
            initial: Some(initial),
            to,
            by,
            descending,
            for_remaining: values.for_remaining,
            stepped: false,
        }))
    }

    /// Roots `ctl`'s objects in [`Activity::loop_objects`] for the loop's
    /// life, which a pass boundary needs: it takes the loop out of
    /// `flat_top` while user code may run.
    ///
    /// [`Activity::loop_objects`]: crate::activity::Activity::loop_objects
    fn hold_object_control(&mut self, ctl: Box<ObjectControl>) -> LoopState {
        let key = object_key(&ctl);
        let held = &mut self.activity.loop_objects;
        held.extend(ctl.initial.map(|object| (key, object)));
        held.extend(ctl.to.map(|object| (key, object)));
        held.push((key, ctl.by));
        LoopState::ObjectControlled(ctl)
    }

    /// Drops what [`Interp::hold_object_control`] held for `flat`, once its
    /// loop is over.
    #[cold]
    #[inline(never)]
    pub(crate) fn release_loop_objects(&mut self, flat: &FlatLoop) {
        if self.activity.loop_objects.is_empty() {
            return;
        }
        if let Some(key) = flat.object_key() {
            self.activity.loop_objects.retain(|(held, _)| *held != key);
        }
    }

    /// `number` as the object a header's `+` answers, rooted as a temp
    /// until [`Interp::hold_object_control`] holds it.
    fn control_number_object(&mut self, number: &Number, digits: u64) -> ObjRef {
        let form = self.activation().settings.form();
        let object = self.number(number.clone(), crate::eval::saturate_digits(digits), form);
        self.roots.activity_mut().push_temp(object);
        object
    }

    /// [`Interp::header_number`]'s own computation for a position that
    /// reaches it (`Initial`, `To` and `By` -- see that function's own
    /// doc), wrapped by it so every failing step is blamed once.
    fn header_number_body(
        &mut self,
        value: ObjRef,
        entry_digits: u64,
    ) -> Result<Option<Number>, Failure> {
        // An operator receiver never converts, so it is asked for only once
        // the conversion has failed.
        let operand = match self.operand_number(value) {
            Ok(operand) => operand,
            Err(_) if self.operator_message_receiver(value).is_some() => return Ok(None),
            Err(_) => self.arith_operand(value)?,
        };
        // The header rounds through a unary `+`, so its three numeric
        // positions carry an operand exactly as an operator's do -- measured,
        // `do k = 1 to 123456789` and `... by 123456789` are both 98.972 at
        // DIGITS 3.
        self.lostdigits_check(&operand, value)?;
        Ok(Some(
            round_via_unary_plus(operand, entry_digits).map_err(Raised::from)?,
        ))
    }

    /// A `DO WITH`'s state, from the supplier its header filed.
    fn with_state(
        &self,
        index: Option<SymbolId>,
        item: Option<SymbolId>,
        values: &LoopHeaderValues,
    ) -> LoopState {
        LoopState::With(Box::new(WithState {
            index,
            item,
            supplier: values
                .supplier
                .expect("a DO WITH's plan always names its target"),
            first: true,
            remaining: values.for_remaining,
        }))
    }

    /// Leaves `current_value_indent` at the indent a **block instruction's**
    /// own clause **boundary** runs at: one level in when that instruction's
    /// block is still open once the clause has finished, the clause's own
    /// indent when it is not.
    /// ```text
    /// do zi = 1 to raiser()      raiser returns 1 -> 10 *-*     h:
    /// do zi = 1 to raiser()      raiser returns 0 -> 10 *-*   h:
    /// do while raiser() < 1      test false       -> 10 *-*   h:
    /// do while raiser() < 1      test true        -> 12 *-*     h:
    /// do until raiser() > 0      test true        -> 10 *-*   h:
    /// do until raiser() > 0      test false       -> 13 *-*     h:
    /// select case raiser()       always open      -> 12 *-*     h:
    /// ```
    pub(super) fn settle_block_indent(&mut self, open: bool, clause_indent: usize) {
        self.activity.clause_state.current_value_indent = if open {
            clause_indent + 2
        } else {
            clause_indent
        };
    }

    /// What one repeating `Do`/`Loop`'s own body just produced, translated
    /// into what the construct does next.
    fn do_body_outcome(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        label: Option<SymbolId>,
        is_loop: bool,
        resume: usize,
        flow: Flow,
    ) -> Result<DoOutcome, Failure> {
        match flow {
            Flow::Next => Ok(DoOutcome::FellThrough),
            Flow::Leave(name, origin) => {
                let matched = match name {
                    None => is_loop,
                    Some(n) => label == Some(n),
                };
                if matched {
                    Ok(DoOutcome::Escaped(Flow::Goto(resume)))
                } else {
                    Ok(DoOutcome::Escaped(Flow::Leave(name, origin)))
                }
            }
            Flow::Iterate(name, origin) => {
                let matched = match name {
                    None => is_loop,
                    Some(n) => label == Some(n),
                };
                if !matched {
                    return Ok(DoOutcome::Escaped(Flow::Iterate(name, origin)));
                }
                if !is_loop {
                    let name = name.expect(
                        "is_loop is false and matched is true only through the named branch above",
                    );
                    self.record_leave_failure(code.body, source, origin);
                    return Err(
                        raised_iterate_wrong_kind(code.symbols.name(name).as_bytes()).into(),
                    );
                }
                Ok(DoOutcome::Iterated {
                    index: origin.index(),
                })
            }
            other => Ok(DoOutcome::Escaped(other)),
        }
    }

    /// Sets a repeating loop up to be driven from
    /// the op driver's own frame, or finishes the construct at once (a header
    /// that says zero passes, a block).
    #[allow(
        clippy::too_many_arguments,
        reason = "every parameter is state one DO/LOOP needs"
    )]
    pub(crate) fn flat_loop_start(
        &mut self,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        body: &Loop,
        source: Option<&ProgramSource>,
        values: &mut LoopHeaderValues,
        op_body: u32,
        chunk: &Chunk,
        registers: RegFrame<'_>,
    ) -> Result<FlatStart, Failure> {
        // A block runs inline. A labelled one is left by a `LEAVE` naming it,
        // so the driver opens a frame over it to absorb that.
        if matches!(body.kind, LoopKind::Simple) {
            return Ok(
                match self.flat_block_start(code, index, instruction, source)? {
                    FlatStart::Block if body.label.is_some() => FlatStart::LabelledBlock,
                    started => started,
                },
            );
        }
        let over_register = values.over_register;
        // **Filled in where it lives, field by field.** A `FlatLoop` or a
        // `LoopState` made as a value first is written on the stack and then
        // copied, and the copy waits for the writes right before it: without
        // the copies, a program that enters a loop of two passes a million
        // times takes 15% less time for 1.7% fewer instructions.
        let mut boxed = match self.activity.flat_spares.pop() {
            Some(spare) => spare,
            None => Box::new(FlatLoop::vacant()),
        };
        // Drops what the box's last loop held, so that the new state is
        // written over nothing.
        boxed.state = LoopState::Forever;
        match &body.kind {
            LoopKind::Forever => {}
            LoopKind::Count(_) => {
                boxed.state = LoopState::Count {
                    remaining: values.count.unwrap_or(1),
                }
            }
            LoopKind::Controlled(ctrl) if values.objects.is_some() => {
                let objects = values.objects.as_deref().expect("tested by the guard");
                boxed.state = self.object_control_state(code, ctrl.control, values, objects);
            }
            LoopKind::Controlled(ctrl) => {
                boxed.state = LoopState::Controlled {
                    to_scaled: values.to.as_ref().and_then(Number::scaled),
                    by_scaled: match &values.by {
                        Some(by) => by.scaled(),
                        None => Number::one().scaled(),
                    },
                    control: ctrl.control,
                    at: control_slot(code, ctrl.control),
                    current: values
                        .initial
                        .take()
                        .expect("a controlled loop's plan always names its initial value"),
                    to: values.to.take(),
                    by: match values.by.take() {
                        Some(by) => by,
                        None => Number::one(),
                    },
                    for_remaining: values.for_remaining,
                    cached_digits: u64::MAX,
                    to_int: None,
                    by_int: None,
                    shape: shape_of(code.symbols.name(ctrl.control).as_bytes()),
                    stepped: false,
                }
            }
            LoopKind::Over { control, .. } => {
                let (snapshot, items) = self.over_snapshot(
                    values
                        .over
                        .expect("a DO OVER's plan always names its target"),
                )?;
                boxed.state = LoopState::OverItems {
                    control: *control,
                    at: control_slot(code, *control),
                    snapshot,
                    items,
                    next: 0,
                    remaining: values.for_remaining,
                };
            }
            LoopKind::With {
                index: with_index,
                item,
                ..
            } => boxed.state = self.with_state(*with_index, *item, values),
            // A block, which returned above.
            LoopKind::Simple => unreachable!("a block returned above"),
        }
        // **The snapshot's only root once this answers `Flat`**: the driver
        // then closes this clause and pops the temps frame `over_snapshot`
        // pushed into, while the loop runs on. A loop header's registers are
        // allocated in the enclosing scope and released past the whole loop
        // (`ir/compile.rs`), and nothing reads the target again, so its
        // register holds the snapshot instead.
        if let Some(register) = over_register {
            match &boxed.state {
                LoopState::OverItems { snapshot, .. } => registers.set(register, *snapshot),
                LoopState::With(with) => registers.set(register, with.supplier),
                _ => {}
            }
        }
        let end_index = body
            .end
            .expect("an unclosed DO/LOOP is error 14.1/14.5, so a body that parsed has this set");
        // A condition in the stream puts the body past its test region, and
        // a `WHILE`'s first test is that region's, which counts its own
        // clause.
        let (op_body, op_test) = match chunk.loop_test_at(index) {
            Some(test) => (test.body, test.test),
            None => (op_body, NO_TEST),
        };
        let test = if op_test == NO_TEST {
            PassTest::of(body)
        } else {
            PassTest::of(body).with_stream()
        };
        let streamed = test.streamed() && !test.until();
        let do_indent = self.activity.clause_state.current_value_indent;
        let end_line = self
            .clause_line_at(code, end_index, &code.body.instructions[end_index], source)
            .unwrap_or(0);
        let do_line = self
            .clause_line_at(code, index, instruction, source)
            .unwrap_or_else(|| self.activity.clause_state.line());
        let counted = self.count_clause_against_deadline(false)?;
        // Every field by name: a box used before still holds its last loop's,
        // and a field added later has to be given its value here.
        let FlatLoop {
            op_body: op_body_field,
            op_next,
            op_test: op_test_field,
            body_start,
            end_index: end_index_field,
            do_index,
            resume,
            label,
            do_indent: do_indent_field,
            loop_indent,
            do_line: do_line_field,
            end_line: end_line_field,
            header_clause,
            test: test_field,
            counter,
            state: _,
            #[cfg(feature = "jit")]
            jit_parks,
            escape_pause,
        } = &mut *boxed;
        *op_body_field = op_body;
        *op_next = op_body;
        *op_test_field = op_test;
        *body_start = index + 1;
        *end_index_field = end_index;
        *do_index = index;
        *resume = end_index + 1;
        *label = body.label;
        *do_indent_field = do_indent;
        *loop_indent = do_indent + 2;
        *do_line_field = do_line;
        *end_line_field = end_line;
        *header_clause = HeaderClause::Do;
        *test_field = test;
        *counter = LoopCounter::of(code, body);
        #[cfg(feature = "jit")]
        {
            *jit_parks = chunk
                .jit
                .as_ref()
                .is_some_and(|jit| jit.starts_sample(index))
                .then_some(0);
        }
        *escape_pause = None;
        if streamed {
            // The test region counts the header clause as it opens it.
            self.uncount_clause(counted);
            let range = (boxed.body_start, boxed.end_index);
            if let Some(enclosing) = self.activity.flat_top.replace(boxed) {
                self.activity.flat_loops.push(enclosing);
            }
            return Ok(FlatStart::Test {
                body_start: range.0,
                end_index: range.1,
                test: op_test,
            });
        }
        let header =
            match self.flat_loop_header(code, source, chunk, registers, &mut boxed, counted) {
                Ok(header) => header,
                Err(failure) => {
                    self.release_loop_objects(&boxed);
                    self.activity.flat_spares.push(boxed);
                    return Err(failure);
                }
            };
        match header {
            Some(flow) => {
                // The header ended the loop, so nothing will drive it and
                // this box is spare again rather than leaked back to the
                // allocator.
                self.release_loop_objects(&boxed);
                self.activity.flat_spares.push(boxed);
                Ok(FlatStart::Ended(flow))
            }
            None => {
                let range = (boxed.body_start, boxed.end_index);
                // The loop just entered becomes the innermost, and whatever
                // was innermost joins the ones enclosing it.
                if let Some(enclosing) = self.activity.flat_top.replace(boxed) {
                    self.activity.flat_loops.push(enclosing);
                }
                Ok(FlatStart::Flat {
                    body_start: range.0,
                    end_index: range.1,
                })
            }
        }
    }

    /// The block's own clause, run inside the `DO`'s, so a condition queued before the `DO` is
    /// delivered with the block open.
    fn flat_block_start(
        &mut self,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
    ) -> Result<FlatStart, Failure> {
        let do_indent = self.activity.clause_state.current_value_indent;
        let do_line = self
            .clause_line_at(code, index, instruction, source)
            .unwrap_or_else(|| self.activity.clause_state.line());
        match self.in_clause(do_line, |it| {
            it.settle_block_indent(true, do_indent);
            Ok(())
        })? {
            ClauseOutcome::Ended(exit) => Ok(FlatStart::Ended(Flow::Exit(exit.value()))),
            ClauseOutcome::Ran(ran) => ran.map(|()| FlatStart::Block),
        }
    }

    /// The innermost flat loop's next pass, when it is
    /// [`Interp::loop_advance_quick`]'s ordinary counted one and the header
    /// clause it runs in is a plain `END` with nothing to echo: what compiled
    /// code needs to take that pass itself (`crate::ir::drive::jit_host`).
    /// Such a pass is a countdown tick, the clause line and indent, and the
    /// control variable's read, add, write and compare, and its `FOR` budget.
    /// A loop whose `WHILE` or `UNTIL` runs from `Chunk::conditions` and
    /// echoes nothing has one too, with the test besides (`QuickPass::test`).
    #[cfg(feature = "jit")]
    pub(crate) fn quick_pass(&self, do_index: usize) -> Option<QuickPass> {
        let flat = self.activity.flat_top.as_deref()?;
        if flat.do_index != do_index || !matches!(flat.header_clause, HeaderClause::End) {
            return None;
        }
        // A `COUNTER` is the general header's to count, and a condition in a
        // test region is the region's to run.
        let test = match flat.test {
            PassTest::Plain => QuickTest::None,
            PassTest::Until if flat.counter.is_none() => QuickTest::Until,
            PassTest::General if flat.counter.is_none() => QuickTest::While,
            _ => return None,
        };
        let mode = self.trace_mode();
        // `flat_loop_step` echoes the `END` and the header under this, and a
        // condition run from its ops echoes its result under `TRACE R` and
        // its intermediates under `TRACE I`.
        if mode.all || (test != QuickTest::None && (mode.results || mode.intermediates)) {
            return None;
        }
        let kind = match &flat.state {
            LoopState::Controlled {
                at: Some(slot),
                current: ControlValue::Small(_),
                for_remaining,
                cached_digits,
                to,
                to_int,
                by_int: Some(step),
                shape: NameShape::Simple,
                stepped: true,
                ..
            } => {
                // No `TO` at all is a bound the value never passes: the
                // `DIGITS` test on the stepped value is what stops it.
                let to = match (to_int, to) {
                    (Some(to), _) => *to,
                    (None, None) if *step < 0 => i64::MIN,
                    (None, None) => i64::MAX,
                    (None, Some(_)) => return None,
                };
                let settings = &self.activation().settings;
                if *cached_digits != settings.digits()
                    || settings.fuzz() != 0
                    || mode.results
                    || mode.intermediates
                {
                    return None;
                }
                QuickKind::Controlled {
                    slot: *slot,
                    step: *step,
                    to,
                    for_remaining: *for_remaining,
                }
            }
            LoopState::Count { remaining } => QuickKind::Count {
                remaining: *remaining,
            },
            LoopState::Forever => QuickKind::Forever,
            _ => return None,
        };
        Some(QuickPass {
            kind,
            line: flat.end_line,
            end_index: flat.end_index,
            open_indent: flat.do_indent + 2,
            test,
        })
    }

    /// Copies the innermost loop's control value and `FOR` budget back from
    /// generated code. A `DO expr` keeps its remaining passes in `value`.
    #[cfg(feature = "jit")]
    pub(crate) fn quick_passes_reached(&mut self, value: i64, remaining: u64) {
        match self
            .activity
            .flat_top
            .as_deref_mut()
            .map(|flat| &mut flat.state)
        {
            Some(LoopState::Controlled {
                current: ControlValue::Small(running),
                for_remaining,
                ..
            }) => {
                *running = value;
                if let Some(count) = for_remaining {
                    *count = remaining;
                }
            }
            Some(LoopState::Count { remaining }) => *remaining = value.cast_unsigned(),
            _ => {}
        }
    }

    /// One pass boundary of the innermost flat loop: the state is
    /// taken out of `Activity::flat_top` so that this can hold a `&mut Interp`
    /// beside it, and put back when another pass follows.
    pub(crate) fn flat_loop_step_top(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        arrival: Flow,
        counted: impl FnOnce(&mut Self) -> Result<DeadlineCounted, Failure>,
    ) -> Result<FlatStep, Failure> {
        let Some(mut top) = self.activity.flat_top.take() else {
            return Err(Loud::op_not_driven("a pass boundary with no loop open").into());
        };
        // A loop that user code run by the step opens and closes (a `WHILE`
        // or `UNTIL` calling a routine that loops) ends by uncovering the
        // loop enclosing `top` into `flat_top`, so each arm below finds either
        // `None` or that enclosing loop there.
        let stepped =
            self.flat_loop_step(code, source, chunk, registers, &mut top, arrival, counted);
        self.return_flat_top(top, stepped)
    }

    /// Puts the innermost flat loop `top`, taken out of `Activity::flat_top`
    /// for a pass boundary, back where `stepped` leaves it: in place for
    /// another pass or a test to come, and spare once the loop is over.
    #[inline(always)]
    fn return_flat_top(
        &mut self,
        top: Box<FlatLoop>,
        stepped: Result<FlatStep, Failure>,
    ) -> Result<FlatStep, Failure> {
        match stepped {
            Ok(FlatStep::Body(op_body)) => {
                if let Some(enclosing) = self.activity.flat_top.replace(top) {
                    self.cover_enclosing_loop(enclosing);
                }
                Ok(FlatStep::Body(op_body))
            }
            Ok(FlatStep::Done(flow)) => {
                self.release_loop_objects(&top);
                self.activity.flat_spares.push(top);
                // The loop that just ended uncovers the one enclosing it, and
                // `None` here is the outermost of a nest having ended.
                if self.activity.flat_top.is_none() {
                    self.activity.flat_top = self.activity.flat_loops.pop();
                }
                Ok(FlatStep::Done(flow))
            }
            // `top` is dropped rather than handed back, and this loop's own
            // frame is still standing: `unwind_frames` finds `flat_top`
            // already empty and takes the enclosing box for that frame, so one
            // box reaches the allocator instead of `flat_spares` and no state
            // is lost. Its own `if let Some` is what tolerates the last frame
            // finding nothing left, which is the same tolerance the pop off
            // `flat_loops` needed before this field existed.
            Err(failure) => {
                self.release_loop_objects(&top);
                if let Some(enclosing) = self.activity.flat_top.take() {
                    self.cover_enclosing_loop(enclosing);
                }
                Err(failure)
            }
        }
    }

    /// Puts `enclosing` back beneath the innermost flat loop, where a loop
    /// closed during that loop's own pass boundary uncovered it.
    #[cold]
    #[inline(never)]
    fn cover_enclosing_loop(&mut self, enclosing: Box<FlatLoop>) {
        self.activity.flat_loops.push(enclosing);
    }

    /// Ends the innermost flat loop away from a pass boundary: its objects
    /// released, its box spare, and the loop enclosing it uncovered.
    pub(crate) fn close_flat_top(&mut self) {
        if let Some(top) = self.activity.flat_top.take() {
            self.release_loop_objects(&top);
            self.activity.flat_spares.push(top);
        }
        self.activity.flat_top = self.activity.flat_loops.pop();
    }

    /// One pass boundary: what the body just answered, then the
    /// next pass's header test, whose first clause `counted` counts.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the chunk and register file a compiled loop condition runs against travel \
                  as two arguments: one struct of them cost every pass a store of it"
    )]
    fn flat_loop_step(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        flat: &mut FlatLoop,
        arrival: Flow,
        counted: impl FnOnce(&mut Self) -> Result<DeadlineCounted, Failure>,
    ) -> Result<FlatStep, Failure> {
        // **Read once per pass boundary and used for both echoes.** The two
        // events are one boundary and nothing between them can run a `TRACE`,
        // so the second read could only ever answer what the first did.
        let echoing = self.trace_mode().all;
        // **A pass that fell out of its body needs nothing decided.**
        // `do_body_outcome`'s own `Flow::Next` arm answers `FellThrough` and
        // reads none of its other arguments, and that is the arrival of every
        // pass that did not end in a `LEAVE`, an `ITERATE` or an escape -- so
        // asking is a call per pass for an answer the discriminant already
        // gives.
        let outcome = if matches!(arrival, Flow::Next) {
            DoOutcome::FellThrough
        } else {
            self.do_body_outcome(code, source, flat.label, true, flat.resume, arrival)?
        };
        match outcome {
            DoOutcome::Escaped(escape) => return Ok(FlatStep::Done(escape)),
            DoOutcome::Iterated { index } => {
                // Count the backedge only after unwinding to the loop
                // that took it. Only a normal boundary can enter compiled
                // code without repeating this advance or pause.
                #[cfg(feature = "jit")]
                if let Some(jit) = &chunk.jit {
                    jit.hot(flat.do_index, true);
                }
                let line = self
                    .clause_line_at(code, index, &code.body.instructions[index], source)
                    .unwrap_or_else(|| self.activity.clause_state.line());
                flat.header_clause = HeaderClause::Iterate { index, line };
            }
            DoOutcome::FellThrough => {
                flat.header_clause = HeaderClause::End;
                self.enter_clause_index(flat.end_index);
                // `END` echoes for a pass that fell through to it and for no
                // other, as every repeating loop's trace requires.
                if echoing
                    && let Some((line, text)) =
                        self.clause_site(source, &code.body.instructions[flat.end_index])
                {
                    self.trace_clause(line, flat.do_indent, &text);
                }
            }
        }
        // **`UNTIL`'s own test, and its own re-echo of the `DO`/`LOOP`
        // clause.** The loop
        // instruction is re-entered to make this decision as much as to test
        // `WHILE` or advance a control variable, so the echo here is
        // unconditional rather than sharing the top-of-loop one below -- which
        // is why that one is not emitted at all for an `UNTIL` loop.
        if flat.test.until() {
            if echoing
                && let Some((line, text)) =
                    self.clause_site(source, &code.body.instructions[flat.do_index])
            {
                self.trace_clause(line, flat.do_indent, &text);
            }
            // The test at the end of a pass has a moment of its own. Only an `UNTIL` or a `WHILE`
            // evaluates an expression here, so a plain loop's pass skips the store.
            self.activation_mut().clock.begin_clause();
            if flat.test.streamed() {
                return self.hand_test_to_region(flat, counted);
            }
            let counted = counted(self)?;
            if let Some(flow) =
                self.flat_loop_until(code, source, chunk, registers, flat, counted)?
            {
                return Ok(FlatStep::Done(flow));
            }
            let counted = self.count_clause_against_deadline(false)?;
            return match self.flat_loop_header(code, source, chunk, registers, flat, counted)? {
                Some(flow) => Ok(FlatStep::Done(flow)),
                None => Ok(FlatStep::Body(flat.op_body)),
            };
        } else if echoing
            // **The re-echo of the `DO`/`LOOP` clause itself, once per pass
            // after the first**, and it is asked here rather than at the
            // loop's entry because a `TRACE` in the body changes the answer:
            // measured, an `ir_recorded` case that switches tracing on inside the
            // body loses this line and `END`'s when the decision is made once
            // on the way in.
            && let Some((line, text)) =
                self.clause_site(source, &code.body.instructions[flat.do_index])
        {
            self.trace_clause(line, flat.do_indent, &text);
        }
        let counted = counted(self)?;
        match self.flat_loop_header(code, source, chunk, registers, flat, counted)? {
            Some(flow) => Ok(FlatStep::Done(flow)),
            None => Ok(FlatStep::Body(flat.op_next)),
        }
    }

    /// An `UNTIL` loop's own bottom-of-pass test: `Some(flow)` is
    /// the loop finishing, `None` is carrying on to the header.
    fn flat_loop_until(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        flat: &FlatLoop,
        counted: DeadlineCounted,
    ) -> Result<Option<Flow>, Failure> {
        if loop_conditional_of(code, flat.do_index).is_none() {
            return Err(Loud::instruction(&code.body.instructions[flat.do_index].kind).into());
        }
        let until_line = flat.header_line();
        if matches!(flat.header_clause, HeaderClause::End) {
            self.enter_clause_index(flat.end_index);
        }
        let (do_indent, loop_indent, resume) = (flat.do_indent, flat.loop_indent, flat.resume);
        // The re-echoed `END` clause just above leaves `current_value_indent`
        // untouched -- `trace_clause` does not set it -- so without this the
        // `UNTIL`'s intermediates would read the `DO`'s own indent.
        self.activity.clause_state.current_value_indent = loop_indent;
        let tested = self.in_counted_clause(until_line, counted, |it| {
            // The pass's own temps frame, as the header's: the enclosing
            // region is the whole `DO` instruction's, so without it what the
            // condition's evaluation roots stays rooted until the loop ends.
            // The `?` path leaves the pop to the outer truncation.
            let pass = it.roots.activity_mut().push_frame();
            let held = pinned!(
                it,
                crate::pinning::PinKind::LoopHeader,
                it.loop_condition(
                    code,
                    chunk,
                    registers,
                    flat.do_index,
                    ConditionTrace::Keyword(loop_indent, "UNTIL"),
                    raised_until_not_logical,
                )
            )?;
            it.roots.activity_mut().pop_frame(pass);
            // An `UNTIL` that held ends the loop, so this clause's own
            // boundary sits outside the block.
            it.settle_block_indent(!held, do_indent);
            Ok(held)
        });
        let tested = match tested {
            Ok(tested) => tested,
            // The boundary's own failure, a requested `HALT`, is blamed as the
            // condition's is.
            Err(failure) => {
                let blame = &code.body.instructions[flat.until_index()];
                self.record_failure_at(source, blame, loop_indent);
                return Err(failure);
            }
        };
        match tested {
            ClauseOutcome::Ended(exit) => Ok(Some(Flow::Exit(exit.value()))),
            ClauseOutcome::Ran(Ok(true)) => Ok(Some(Flow::Goto(resume))),
            ClauseOutcome::Ran(Ok(false)) => Ok(None),
            ClauseOutcome::Ran(Err(failure)) => {
                let blame = &code.body.instructions[flat.until_index()];
                self.record_failure_at(source, blame, loop_indent);
                Err(failure)
            }
        }
    }

    /// The opening of the innermost flat loop's header test, from its test
    /// region: the clause the test runs in, and for a `WHILE` the advance
    /// in front of the condition, which can end the loop before the
    /// condition is needed. The `UNTIL` and `WHILE` halves of
    /// [`Interp::flat_loop_until`] and [`Interp::flat_loop_header_general`]
    /// in front of the condition, in the same order.
    #[inline(never)]
    pub(crate) fn open_loop_test(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        counted: DeadlineCounted,
    ) -> Result<TestOpen, Failure> {
        let Some(mut top) = self.activity.flat_top.take() else {
            return Err(Loud::op_not_driven("a loop test with no loop open").into());
        };
        let first = matches!(top.header_clause, HeaderClause::Do);
        let do_index = top.do_index;
        let opened = self.open_loop_test_in(code, source, &mut top, counted);
        let (stepped, entry) = match opened {
            Ok(TestOpen::Run(entry)) => (Ok(FlatStep::Body(top.op_test)), Some(entry)),
            Ok(TestOpen::Done(flow)) => (Ok(FlatStep::Done(flow)), None),
            Err(failure) => (Err(failure), None),
        };
        // The first test ran inside the `DO` clause before it was a region of
        // its own, and a failure there the loop does not blame is the `DO`'s.
        if first && stepped.is_err() {
            self.record_failure_site(code, do_index, source, &code.body.instructions[do_index]);
        }
        match (self.return_flat_top(top, stepped)?, entry) {
            (FlatStep::Body(_), Some(entry)) => Ok(TestOpen::Run(entry)),
            (FlatStep::Done(flow), _) => Ok(TestOpen::Done(flow)),
            _ => Err(Loud::op_not_driven("a loop test that opened no clause").into()),
        }
    }

    fn open_loop_test_in(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        flat: &mut FlatLoop,
        counted: DeadlineCounted,
    ) -> Result<TestOpen, Failure> {
        let header_line = flat.header_line();
        let (do_index, end_index) = (flat.do_index, flat.end_index);
        let (do_indent, loop_indent, resume) = (flat.do_indent, flat.loop_indent, flat.resume);
        let blame = flat.header_clause;
        if flat.test.until() {
            if matches!(blame, HeaderClause::End) {
                self.enter_clause_index(end_index);
            }
            self.activity.clause_state.current_value_indent = loop_indent;
            return Ok(TestOpen::Run(self.enter_clause(header_line, counted)));
        }
        if matches!(blame, HeaderClause::End) {
            self.enter_clause_index(end_index);
        }
        if !matches!(blame, HeaderClause::Do) {
            self.activation_mut().clock.begin_clause();
        }
        let entry = self.enter_clause(header_line, counted);
        let state = &mut flat.state;
        let ran = match self.loop_advance(code, state, do_indent, loop_indent) {
            Ok(true) => {
                self.activity.clause_state.current_value_indent = loop_indent;
                return Ok(TestOpen::Run(entry));
            }
            Ok(false) => {
                self.settle_block_indent(false, do_indent);
                Ok(false)
            }
            Err(failure) => {
                if by_message_first_pass(blame, state) {
                    self.blame_while_failure(code, source, do_index, loop_indent);
                }
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                Err(failure)
            }
        };
        let header = match self.leave_clause(entry, ran) {
            Ok(header) => header,
            Err(failure) => {
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                return Err(failure);
            }
        };
        match flat_header_outcome(header, resume)? {
            Some(flow) => Ok(TestOpen::Done(flow)),
            None => Err(Loud::op_not_driven("a loop that did not advance went on").into()),
        }
    }

    /// The end of the innermost flat loop's header test, whose condition
    /// answered `value`, a comma list's (`list`) as its items decided it: the
    /// halves of [`Interp::flat_loop_until`] and
    /// [`Interp::flat_loop_header_general`] behind the condition, the header
    /// clause's boundary included, and for an `UNTIL` that did not hold the
    /// header clause after it.
    #[inline(never)]
    pub(crate) fn loop_tested(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        value: ObjRef,
        list: bool,
    ) -> Result<FlatStep, Failure> {
        let Some(mut top) = self.activity.flat_top.take() else {
            return Err(Loud::op_not_driven("a loop test with no loop open").into());
        };
        let owed = top.escape_pause.take();
        self.activity.tested_by_do = matches!(top.header_clause, HeaderClause::Do);
        let stepped = self.loop_tested_in(code, source, chunk, registers, &mut top, value, list);
        let step = self.return_flat_top(top, stepped)?;
        match owed {
            None => Ok(step),
            Some(pause) => self.escape_pause(chunk, *pause, step),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "loop_tested's own, plus the loop it took off the stack"
    )]
    fn loop_tested_in(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        flat: &mut FlatLoop,
        value: ObjRef,
        list: bool,
    ) -> Result<FlatStep, Failure> {
        let (do_index, end_index) = (flat.do_index, flat.end_index);
        let (do_indent, loop_indent, resume) = (flat.do_indent, flat.loop_indent, flat.resume);
        if flat.test.until() {
            let held = self
                .condition_value(
                    value,
                    ConditionTrace::Keyword(loop_indent, "UNTIL"),
                    list,
                    raised_until_not_logical,
                )
                .inspect(|held| self.settle_block_indent(!held, do_indent));
            let blame = &code.body.instructions[flat.until_index()];
            return match self.clause_boundary(held) {
                Ok(ClauseOutcome::Ended(exit)) => Ok(FlatStep::Done(Flow::Exit(exit.value()))),
                Ok(ClauseOutcome::Ran(Ok(true))) => Ok(FlatStep::Done(Flow::Goto(resume))),
                Ok(ClauseOutcome::Ran(Ok(false))) => {
                    let counted = self.count_clause_against_deadline(false)?;
                    match self.flat_loop_header(code, source, chunk, registers, flat, counted)? {
                        Some(flow) => Ok(FlatStep::Done(flow)),
                        None => Ok(FlatStep::Body(flat.op_body)),
                    }
                }
                Ok(ClauseOutcome::Ran(Err(failure))) | Err(failure) => {
                    self.record_failure_at(source, blame, loop_indent);
                    Err(failure)
                }
            };
        }
        let blame = flat.header_clause;
        let ran = match self.condition_value(
            value,
            ConditionTrace::Keyword(loop_indent, "WHILE"),
            list,
            raised_while_not_logical,
        ) {
            Ok(false) => {
                self.settle_block_indent(false, do_indent);
                Ok(false)
            }
            Ok(true) => match flat.counter.as_mut() {
                Some(counter) => self.count_pass(code, counter, loop_indent).map(|()| true),
                None => Ok(true),
            }
            .inspect(|_| self.settle_block_indent(true, do_indent)),
            Err(failure) => {
                match blame {
                    HeaderClause::Do => {
                        self.blame_while_failure(code, source, do_index, loop_indent);
                    }
                    _ => self.blame_header_failure(code, source, blame, end_index, loop_indent),
                }
                Err(failure)
            }
        };
        // Under interactive debug the `DO`'s own first test leaves the
        // boundary to follow the clause's pause, at the region's end.
        let header = if self.header_defers_boundary(blame) {
            Ok(ClauseOutcome::Ran(ran))
        } else {
            self.clause_boundary(ran)
        };
        let header = match header {
            Ok(header) => header,
            Err(failure) => {
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                return Err(failure);
            }
        };
        match flat_header_outcome(header, resume)? {
            Some(flow) => Ok(FlatStep::Done(flow)),
            None => Ok(FlatStep::Body(flat.op_body)),
        }
    }

    /// A pass boundary's answer for a loop whose header test is its test
    /// region's: the region at [`FlatLoop::op_test`] runs next, as the next
    /// pass's body would, and it counts the header clause as it opens it, so
    /// the count `counted` stands for is handed back.
    #[cold]
    #[inline(never)]
    fn hand_test_to_region(
        &mut self,
        flat: &FlatLoop,
        counted: impl FnOnce(&mut Self) -> Result<DeadlineCounted, Failure>,
    ) -> Result<FlatStep, Failure> {
        let counted = counted(self)?;
        self.uncount_clause(counted);
        Ok(FlatStep::Body(flat.op_test))
    }

    /// Blames a failure of the innermost flat loop's header test, raised by
    /// its condition's ops, as a failure of the condition the boundary
    /// evaluated itself is blamed: on the clause that came back to the header,
    /// which for the first test of a `WHILE` is the `DO`.
    #[cold]
    #[inline(never)]
    pub(crate) fn blame_loop_test_failure(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
    ) {
        let Some(flat) = self.activity.flat_top.take() else {
            return;
        };
        if flat.test.until() {
            self.record_failure_at(
                source,
                &code.body.instructions[flat.until_index()],
                flat.loop_indent,
            );
        } else {
            match flat.header_clause {
                HeaderClause::Do => {
                    self.blame_while_failure(code, source, flat.do_index, flat.loop_indent);
                }
                blame => {
                    self.blame_header_failure(code, source, blame, flat.end_index, flat.loop_indent)
                }
            }
        }
        self.activity.flat_top = Some(flat);
    }

    /// Who a failing header re-test is blamed on: the clause that
    /// transferred control back to the loop, at the body's indent.
    #[cold]
    #[inline(never)]
    fn blame_header_failure(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        blame: HeaderClause,
        end_index: usize,
        loop_indent: usize,
    ) {
        match blame {
            HeaderClause::Do => {}
            HeaderClause::End => {
                self.record_failure_at(source, &code.body.instructions[end_index], loop_indent);
            }
            HeaderClause::Iterate { index, .. } => {
                self.record_failure_at(source, &code.body.instructions[index], loop_indent);
            }
        }
    }

    /// A `WHILE` that failed, blamed on the `DO`/`LOOP` clause at
    /// the body's indent. `#[cold]` for the reason above.
    #[cold]
    #[inline(never)]
    fn blame_while_failure(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        do_index: usize,
        loop_indent: usize,
    ) {
        self.record_failure_at(source, &code.body.instructions[do_index], loop_indent);
    }

    /// Whether the first header test of a `DO`/`LOOP` leaves the boundary for
    /// its clause's pause to precede. Under interactive debug the pause after
    /// the header comes before the traps the header queued are delivered, so
    /// the clause's own boundary delivers them.
    #[inline(always)]
    fn header_defers_boundary(&self, blame: HeaderClause) -> bool {
        matches!(blame, HeaderClause::Do) && self.chunk_trace().debugging()
    }

    /// The header re-test, in its own clause: `Some(flow)` is the
    /// loop finishing, `None` is one more pass.
    #[inline(always)]
    fn flat_loop_header(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        flat: &mut FlatLoop,
        counted: DeadlineCounted,
    ) -> Result<Option<Flow>, Failure> {
        if flat.test.general() {
            return self.flat_loop_header_general(code, source, chunk, registers, flat, counted);
        }
        let header_line = flat.header_line();
        let do_indent = flat.do_indent;
        let loop_indent = flat.loop_indent;
        let resume = flat.resume;
        let end_index = flat.end_index;
        let blame = flat.header_clause;
        let state = &mut flat.state;
        // `in_counted_clause` spelled out rather than given a closure: the
        // closure's inlining into the driver is a codegen decision that
        // unrelated changes to the flat path flip (+18.6% on `emptyloop`).
        let entry = self.enter_clause(header_line, counted);
        let ran = match self.loop_advance(code, state, do_indent, loop_indent) {
            Ok(advanced) => {
                self.settle_block_indent(advanced, do_indent);
                Ok(advanced)
            }
            Err(failure) => {
                if by_message_first_pass(blame, state) {
                    self.blame_while_failure(code, source, flat.do_index, loop_indent);
                }
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                Err(failure)
            }
        };
        let header = if self.header_defers_boundary(blame) {
            self.leave_clause_without_boundary(entry, ran)
        } else {
            self.leave_clause(entry, ran)
        };
        let header = match header {
            Ok(header) => header,
            // The boundary's own failure, a requested `HALT`, is blamed as the
            // header's is.
            Err(failure) => {
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                return Err(failure);
            }
        };
        flat_header_outcome(header, resume)
    }

    /// [`Interp::flat_loop_header`] for a loop that carries a `WHILE` or a
    /// `COUNTER`: the same advance, then the condition, then the counter, all
    /// inside the one clause re-entered to make this decision.
    #[inline(never)]
    fn flat_loop_header_general(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        flat: &mut FlatLoop,
        counted: DeadlineCounted,
    ) -> Result<Option<Flow>, Failure> {
        let tests_while = loop_conditional_of(code, flat.do_index).is_some_and(|cond| !cond.until);
        let header_line = flat.header_line();
        let do_indent = flat.do_indent;
        let loop_indent = flat.loop_indent;
        let resume = flat.resume;
        let (do_index, end_index) = (flat.do_index, flat.end_index);
        let blame = flat.header_clause;
        // The `END` is the clause a test that calls a routine runs in, as the
        // frame readers see it.
        if matches!(blame, HeaderClause::End) {
            self.enter_clause_index(end_index);
        }
        let state = &mut flat.state;
        let counter = &mut flat.counter;
        // **A `WHILE` in a test region is left to the region**, which counts
        // the header clause as it opens it, and the boundary continues there.
        if flat.test.streamed() && !flat.test.until() {
            self.uncount_clause(counted);
            flat.op_next = flat.op_test;
            return Ok(None);
        }
        // A pass boundary's `WHILE` reads a fresh clock (`flat_loop_step`'s
        // `UNTIL` store). The first test belongs to the `DO` clause and
        // shares its reading.
        if !matches!(blame, HeaderClause::Do) {
            self.activation_mut().clock.begin_clause();
        }
        let entry = self.enter_clause(header_line, counted);
        let defers = self.header_defers_boundary(blame);
        let ran = (|it: &mut Self| {
            let advanced = match it.loop_advance(code, state, do_indent, loop_indent) {
                Ok(advanced) => advanced,
                Err(failure) => {
                    if by_message_first_pass(blame, state) {
                        it.blame_while_failure(code, source, do_index, loop_indent);
                    }
                    it.blame_header_failure(code, source, blame, end_index, loop_indent);
                    return Err(failure);
                }
            };
            if !advanced {
                it.settle_block_indent(false, do_indent);
                return Ok(false);
            }
            if tests_while {
                // Overrides what stepping the `DO`/`LOOP` instruction set:
                // `WHILE`'s condition is evaluated here, inside that same step,
                // never through a `Op::Clause`'s region of its own.
                it.activity.clause_state.current_value_indent = loop_indent;
                let held = match pinned!(
                    it,
                    crate::pinning::PinKind::LoopHeader,
                    it.loop_condition(
                        code,
                        chunk,
                        registers,
                        do_index,
                        ConditionTrace::Keyword(loop_indent, "WHILE"),
                        raised_while_not_logical,
                    )
                ) {
                    Ok(held) => held,
                    Err(failure) => {
                        match blame {
                            HeaderClause::Do => {
                                it.blame_while_failure(code, source, do_index, loop_indent);
                            }
                            _ => {
                                it.blame_header_failure(code, source, blame, end_index, loop_indent)
                            }
                        }
                        return Err(failure);
                    }
                };
                if !held {
                    it.settle_block_indent(false, do_indent);
                    return Ok(false);
                }
            }
            if let Some(counter) = counter.as_mut() {
                it.count_pass(code, counter, loop_indent)?;
            }
            it.settle_block_indent(true, do_indent);
            Ok(true)
        })(self);
        let header = if defers {
            self.leave_clause_without_boundary(entry, ran)
        } else {
            self.leave_clause(entry, ran)
        };
        let header = match header {
            Ok(header) => header,
            // The boundary's own failure, a requested `HALT`, is blamed as the
            // header's is.
            Err(failure) => {
                self.blame_header_failure(code, source, blame, end_index, loop_indent);
                return Err(failure);
            }
        };
        flat_header_outcome(header, resume)
    }

    /// The passes [`Interp::loop_advance`] answers without reaching
    /// [`Interp::loop_advance_general`], or `None` for every other:
    /// `FOREVER`, a bare count, and the ordinary counted pass of a controlled
    /// loop.
    #[inline(always)]
    fn loop_advance_quick(&mut self, code: &Code<'_>, state: &mut LoopState) -> Option<bool> {
        match state {
            LoopState::Forever => Some(true),
            LoopState::Count { remaining } => {
                if *remaining == 0 {
                    return Some(false);
                }
                *remaining -= 1;
                Some(true)
            }
            LoopState::Controlled {
                control,
                at,
                current,
                to,
                by,
                for_remaining,
                cached_digits,
                to_int,
                by_int,
                to_scaled,
                by_scaled,
                shape,
                stepped,
                ..
            } => {
                let digits = self.activation().settings.digits();
                // **The ordinary counted pass, answered without reaching any
                // of the code below.** Every branch of the arm from here on
                // exists for a shape this test excludes: a control variable
                // that is not a plain name, a value or a bound too wide for
                // the tag, a `FOR` budget, a `TRACE` that has to render the
                // value, or the first pass, whose value the header already
                // computed. What is left is read the slot, add, write the
                // slot, compare -- and, because both handles are tagged
                // integers rather than heap objects, no temporaries frame
                // for the collector to walk.
                if *stepped
                    && *shape == NameShape::Simple
                    && *cached_digits == digits
                    && for_remaining.is_none()
                    && let Some(slot) = *at
                    && let Some(step) = *by_int
                    && let Some(bound) = *to_int
                    && let ControlValue::Small(running) = current
                {
                    let mode = self.trace_mode();
                    // `FUZZ` sits here rather than in the conjunction above so
                    // a pass that fails an earlier test never reads it: the
                    // arm below is the only one that answers the bound test
                    // without consulting it, and the general path reads it once
                    // on its own account.
                    if !mode.results
                        && !mode.intermediates
                        && self.activation().settings.fuzz() == 0
                    {
                        let frame = self.activation().frame;
                        // The read is `Interp::variable` rather than
                        // `read_at`: the shape is `Simple` and the slot is
                        // the loop's own, so the two agree, and an
                        // uninitialised slot answers `None` here instead of
                        // building a derived name -- which is one of the
                        // shapes this path declines, since it goes on to
                        // fail 41.1 below.
                        if let Some(previous) = self.variable(frame, slot)
                            && let Decoded::SmallInt(value) = previous.decode()
                            && within_digits(value, digits)
                            && let Some(sum) = value.checked_add(step)
                            && within_digits(sum, digits)
                            && let Some(handle) = exact_small_int(sum, digits)
                        {
                            debug_assert_eq!(
                                *shape,
                                shape_of(code.symbols.name(*control).as_bytes()),
                                "the loop's cached control-variable shape is not the one its name gives"
                            );
                            debug_assert_eq!(
                                *to_int,
                                to.as_ref().and_then(|bound| bound.plain_integer(digits)),
                                "the loop's cached TO disagrees with DIGITS {digits}"
                            );
                            debug_assert_eq!(
                                *by_int,
                                by.plain_integer(digits),
                                "the loop's cached BY disagrees with DIGITS {digits}"
                            );
                            // In place: the arm is known, so there is no old
                            // value to drop.
                            *running = sum;
                            self.set_variable(frame, slot, handle);
                            return Some(if step < 0 { sum >= bound } else { sum <= bound });
                        }
                    }
                }
                // **The same pass for control values in `Scaled` form**, the
                // decimal steps `Number::plain_integer` refuses (`do j = 0.5
                // to 4 by 0.5`).
                if *stepped
                    && *shape == NameShape::Simple
                    && *cached_digits == digits
                    && for_remaining.is_none()
                    && let Some(slot) = *at
                    && let Some(bound) = to.as_ref()
                {
                    let mode = self.trace_mode();
                    if !mode.results
                        && !mode.intermediates
                        && self.activation().settings.fuzz() == 0
                    {
                        let frame = self.activation().frame;
                        // **The step, the bound test and the rendering on
                        // machine integers**, while the variable still holds
                        // what the last pass bound and each operation is one
                        // `Scaled` answers exactly. Any of them declining
                        // sends the pass down the `Number` route below.
                        if let Some(previous) = self.variable(frame, slot)
                            && let ControlValue::Scaled { value, handle } = current
                            && previous == *handle
                            && let Some(step) = *by_scaled
                            && let Some(limit) = *to_scaled
                            && let Some(sum) = value.add(step, digits)
                            && let Some(order) = sum.order(limit, digits)
                            && let Some(next) = crate::value::scaled_handle(sum, digits)
                        {
                            debug_assert_eq!(
                                Ok(sum.to_number()),
                                value.to_number().add(by, digits),
                                "a scaled step disagrees with the addition"
                            );
                            debug_assert_eq!(
                                Ok(order != std::cmp::Ordering::Greater),
                                numeric_less(bound, &sum.to_number(), digits, 0).map(|past| !past),
                                "a scaled bound test disagrees with the comparison"
                            );
                            self.set_variable(frame, slot, next);
                            *current = ControlValue::Scaled {
                                value: sum,
                                handle: next,
                            };
                            return Some(if step.is_negative() {
                                order != std::cmp::Ordering::Less
                            } else {
                                order != std::cmp::Ordering::Greater
                            });
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Decides whether one more candidate iteration of `state` should run:
    /// [`Interp::loop_advance_quick`]'s answer, or
    /// [`Interp::loop_advance_general`]'s for a pass it does not answer.
    /// **Split so that the ordinary pass does not pay for the general one's
    /// frame**: one function holding both saved its registers and reserved
    /// a frame sized for the general arms on every call, which was a large
    /// share of what an ordinary counted pass cost.
    fn loop_advance(
        &mut self,
        code: &Code<'_>,
        state: &mut LoopState,
        do_indent: usize,
        loop_indent: usize,
    ) -> Result<bool, Failure> {
        match self.loop_advance_quick(code, state) {
            Some(advanced) => Ok(advanced),
            None => self.loop_advance_general(code, state, do_indent, loop_indent),
        }
    }

    /// [`Interp::loop_advance`] for a pass [`Interp::loop_advance_quick`]
    /// did not answer, consuming whatever budget (`FOR`, a bare count) applies and binding
    /// a control variable **before** the decision is answered, not after --
    /// measured, `do i = 5 to 3 / say never / end / say i` prints `5`: the
    /// control variable is bound to its own value even for a loop that ends
    /// up running zero iterations.
    #[inline(never)]
    fn loop_advance_general(
        &mut self,
        code: &Code<'_>,
        state: &mut LoopState,
        do_indent: usize,
        loop_indent: usize,
    ) -> Result<bool, Failure> {
        match state {
            LoopState::Forever => Ok(true),
            LoopState::Count { remaining } => {
                if *remaining == 0 {
                    return Ok(false);
                }
                *remaining -= 1;
                Ok(true)
            }
            LoopState::With(with) => self.with_advance(code, with, loop_indent),
            LoopState::ObjectControlled(ctl) => {
                self.object_control_advance(code, ctl, do_indent, loop_indent)
            }
            LoopState::OverItems {
                control,
                at,
                snapshot: _,
                items,
                next,
                remaining,
            } => {
                // **The item is bound before `FOR`'s budget is consulted**,
                // which is the order of the steps: the `OVER` check assigns the
                // control variable and only then is `FOR` consulted. With `a =
                // (10,20,30,40)` with `do e over a for 2` leaves `e` at `30`,
                // and `do e over 'abc' for 0` leaves it at `abc` with the body
                // never entered. Under `trace i` the terminating pass still
                // shows its own `>=>` line.
                let Some(value) = items.get(*next).copied() else {
                    return Ok(false);
                };
                *next += 1;
                self.bind_control(
                    code,
                    *control,
                    loop_indent,
                    value,
                    *at,
                    shape_of(code.symbols.name(*control).as_bytes()),
                )?;
                if let Some(r) = remaining {
                    if *r == 0 {
                        return Ok(false);
                    }
                    *r -= 1;
                }
                Ok(true)
            }
            LoopState::Controlled {
                control,
                at,
                current,
                to,
                by,
                for_remaining,
                cached_digits,
                to_int,
                by_int,
                to_scaled,
                by_scaled: _,
                shape,
                stepped,
            } => {
                // **The re-tested pass's own four lines.** The control check on
                // a re-tested pass does four traceable things in this order:
                // read the control variable (which traces `>V>`), trace that
                // value (`>>>`), add `BY`, trace the sum, then assign it
                // (`>=>`). "Not the first pass" is exactly `stepped` here.
                // `trace i` / `do ii = 1 to 2`'s own second pass:
                // ```text
                //   >V>     II => "1"
                //   >>>     "1"
                //   >>>     "2"
                //   >=>     II <= "2"
                // ```
                let digits = self.activation().settings.digits();
                // **The same shortcut for the control values the arm above
                // cannot take.** `Number::plain_integer` opens by rejecting a
                // negative exponent, so a bound written `1.0` is refused as
                // flatly as `1.1`: measured, `do j=1.0 to 3.0 by 1.0` and `do
                // j=1.1 to 3.3 by 1.1` differ by 594 instructions in 3.6
                // billion, because both reach the general path below. What
                // that path costs over this one is its own bookkeeping -- a GC
                // frame per pass, the `NOVALUE` check, two temps, the trace
                // renderings and `bind_control`'s dispatch on shape -- none of
                // which a simple untraced control variable needs.
                if *stepped
                    && *shape == NameShape::Simple
                    && *cached_digits == digits
                    && for_remaining.is_none()
                    && let Some(slot) = *at
                    && let Some(bound) = to.as_ref()
                {
                    let mode = self.trace_mode();
                    let fuzz = self.activation().settings.fuzz();
                    if !mode.results && !mode.intermediates && fuzz == 0 {
                        let frame = self.activation().frame;
                        if let Some(previous) = self.variable(frame, slot)
                            && matches!(previous.decode(), Decoded::Heap { .. } | Decoded::Text(_))
                            && let Some(sum) = self.controlled_step_wide(previous, by, digits)?
                        {
                            let stepped_value = ControlValue::Wide(sum);
                            let within = self.controlled_within_wide(
                                &stepped_value,
                                bound,
                                by,
                                digits,
                                fuzz,
                            )?;
                            let form = self.activation().settings.form();
                            let handle = self.controlled_value_wide(&stepped_value, digits, form);
                            self.set_variable(frame, slot, handle);
                            let ControlValue::Wide(sum) = stepped_value else {
                                unreachable!("built as Wide above");
                            };
                            *current = ControlValue::bound(sum, handle);
                            return Ok(within);
                        }
                    }
                }
                let fuzz = self.activation().settings.fuzz();
                let form = self.activation().settings.form();
                if *cached_digits != digits {
                    *cached_digits = digits;
                    *to_int = to.as_ref().and_then(|bound| bound.plain_integer(digits));
                    *by_int = by.plain_integer(digits);
                }
                // The cache is only ever as good as its invalidation, so the
                // debug gate re-derives both on every pass and compares. This
                // is the tripwire, not the test: a stale entry is invisible in
                // the answer for every program tried, which is exactly why it
                // needs an assertion rather than a probe.
                debug_assert_eq!(
                    *to_int,
                    to.as_ref().and_then(|bound| bound.plain_integer(digits)),
                    "the loop's cached TO disagrees with DIGITS {digits}"
                );
                debug_assert_eq!(
                    *by_int,
                    by.plain_integer(digits),
                    "the loop's cached BY disagrees with DIGITS {digits}"
                );
                let (to_int, by_int) = (*to_int, *by_int);
                // The same tripwire for the control variable's shape, which
                // needs no invalidation at all: it is a property of a name
                // the parse fixed, so nothing can move it. The assertion is
                // what says so on every pass of every program the debug gate
                // runs, rather than a comment claiming it.
                debug_assert_eq!(
                    *shape,
                    shape_of(code.symbols.name(*control).as_bytes()),
                    "the loop's cached control-variable shape is not the one its name gives"
                );
                let shape = *shape;
                let re_tested = std::mem::replace(stepped, true);
                // **One pass's own temps frame, released before the next pass
                // opens one.** The enclosing `Op::Clause`'s region belongs to
                // the whole `DO` instruction, so without this every root
                // pushed below survives until the *loop* ends rather than
                // until the *pass* does -- one `ObjRef` per iteration, and
                // each one pins whatever heap object it names. Popped after
                // `bind_control` has written the new value into the control
                // variable's own storage, which is what roots it from there
                // on; the `?` paths below leave it to the outer truncation,
                // exactly as `pop_frame`'s own doc describes.
                let pass = self.roots.activity_mut().push_frame();
                let mut by_message = None;
                if re_tested {
                    let previous =
                        self.read_control_traced(code, *control, *at, shape, loop_indent)?;
                    // The increment, on integers when it can be. `previous`
                    // comes back out of the variable pool as a tagged small
                    // integer for every ordinary counted loop, and `BY` is
                    // whole; the guard is the same one the arithmetic fast
                    // path (`Interp::arith_small_int`) uses, and for the same reason --
                    // an operand too wide for `DIGITS` is rounded before the
                    // addition, so the exact `i64` sum would be the wrong
                    // answer.
                    let stepped = match (&*current, previous.decode()) {
                        (ControlValue::Small(_), Decoded::SmallInt(value))
                            if within_digits(value, digits) =>
                        {
                            by_int
                                .and_then(|step| value.checked_add(step))
                                .filter(|sum| within_digits(*sum, digits))
                        }
                        _ => None,
                    };
                    // **Written inside each arm rather than assigned from the
                    // `match`'s own value**, which is layout rather than
                    // style. A single assignment site has to write a whole
                    // `ControlValue`, and that is as wide as the `Number` its
                    // other arm carries, so the integer arm pays that width
                    // to deliver a tag and an `i64`; per arm, each writes
                    // only the bytes it has. Measured, 10 instructions a pass
                    // -- 190,000,000 across `bench/programs/varlookup.rex`.
                    match stepped {
                        Some(sum) => *current = ControlValue::Small(sum),
                        // An object in the control variable: the loop goes on
                        // by message from here.
                        None => match self.controlled_step_wide(previous, by, digits)? {
                            Some(sum) => *current = ControlValue::Wide(sum),
                            None => by_message = Some(previous),
                        },
                    }
                }
                if let Some(previous) = by_message {
                    *state = self.object_control_from_numbers(
                        (*control, *at, shape),
                        to.as_ref(),
                        by,
                        *for_remaining,
                        digits,
                    );
                    let LoopState::ObjectControlled(ctl) = state else {
                        unreachable!("the state was written on the line above");
                    };
                    let more = self.object_control_pass(
                        code,
                        ctl,
                        Some(previous),
                        do_indent,
                        loop_indent,
                    )?;
                    self.roots.activity_mut().pop_frame(pass);
                    return Ok(more);
                }
                // The first pass takes the value the header already computed,
                // unincremented and with no line of its own beyond the `>=>`
                // below -- it is read without tracing: the initial assignment
                // was already traced during setup, and tracing here too would
                // show an extra add-looking item.
                let value = if let ControlValue::Small(small) = current
                    && let Some(handle) = exact_small_int(*small, digits)
                {
                    handle
                } else {
                    self.controlled_value_wide(current, digits, form)
                };
                // Rooted before anything else can allocate: the render below
                // builds a `Vec`, and `bind_control`'s compound arm resolves a
                // tail key, which allocates in the arena. Nothing collected
                // between this allocation and the write before the trigger
                // existed, so this push closes a window that was inert rather
                // than absent.
                self.roots.activity_mut().push_temp(value);
                let bind_indent = if re_tested { loop_indent } else { do_indent };
                if re_tested && let Some(rendered) = self.result_text(value)? {
                    self.trace_result(loop_indent, &rendered);
                }
                self.bind_control(code, *control, bind_indent, value, *at, shape)?;
                if let ControlValue::Wide(number) = current
                    && let Decoded::Text(_) = value.decode()
                {
                    let number = std::mem::replace(number, Number::zero());
                    *current = ControlValue::bound(number, value);
                }
                // The control variable's own storage now roots `value`, and
                // `previous` is dead, so the pass's frame goes here. The three
                // `return Ok(false)` paths below end the loop, whose enclosing
                // frame truncates past this one anyway.
                self.roots.activity_mut().pop_frame(pass);

                if let Some(r) = for_remaining
                    && *r == 0
                {
                    return Ok(false);
                }
                if let Some(to) = to {
                    // The bound test, on integers when it can be.
                    // `numeric_less` reaches it through a subtraction, which
                    // allocates twice per pass for what an `i64` comparison
                    // answers outright.
                    let within = match (current.small(digits), to_int, by_int) {
                        (Some(current), Some(to), Some(by)) if fuzz == 0 => {
                            if by < 0 {
                                current >= to
                            } else {
                                current <= to
                            }
                        }
                        _ => match (&*current, *to_scaled) {
                            (ControlValue::Scaled { value, .. }, Some(limit))
                                if fuzz == 0
                                    && let Some(order) = value.order(limit, digits) =>
                            {
                                if by.signum() < 0 {
                                    order != std::cmp::Ordering::Less
                                } else {
                                    order != std::cmp::Ordering::Greater
                                }
                            }
                            _ => self.controlled_within_wide(current, to, by, digits, fuzz)?,
                        },
                    };
                    if !within {
                        return Ok(false);
                    }
                }
                if let Some(r) = for_remaining {
                    *r -= 1;
                }
                Ok(true)
            }
        }
    }

    /// The read of the control variable at a re-test:
    /// an evaluation, so it can raise `NOVALUE`, traced `>C>`, `>V>` and
    /// `>>>`, and rooted.
    #[inline(always)]
    fn read_control_traced(
        &mut self,
        code: &Code<'_>,
        control: SymbolId,
        at: Option<usize>,
        shape: NameShape,
        loop_indent: usize,
    ) -> Result<ObjRef, Failure> {
        // **`read`, not `read_by_name`: this is an evaluation and it can raise
        // `NOVALUE`**. The control variable is read by a full expression
        // evaluation, so a body that `DROP`s the control variable makes the
        // next re-test raise `NOVALUE` rather than read a derived name. With
        // `signal on novalue name nv` around `do ii = 1 to 3 ; drop ii ; end`
        // the handler runs and the exit is 0, where `read_by_name` would give a
        // spurious 41.1 at rc 215. `read_by_name` reports nothing to its caller
        // and cannot express that.
        let (previous, novalue, resolved) = match shape {
            NameShape::Simple => {
                // `read_at` with the slot `control_slot` took when
                // the loop was entered, which is the same
                // resolution this read made for itself on every
                // pass before -- `None` still makes it, so the two
                // shapes below and a control this resolution does
                // not reach are unaffected.
                let (value, novalue) = self.read_at(code, control, at);
                (value, novalue, None)
            }
            // A bare stem never raises `NOVALUE` on read (`eval_
            // node`'s own `NodeKind::Stem` arm has the citation),
            // so there is no fallible read to thread through.
            // The slot comes off the entry rather than from the
            // loop's kept `at`, which is the same source the write
            // half of this pass uses and the reason `control_slot`
            // declines a stem.
            NameShape::Stem => {
                let at = code.compound(control).and_then(|entry| entry.stem_at);
                let name = code.symbols.name(control).as_bytes();
                (self.read_stem_at(name, at), Novalue::Set, None)
            }
            NameShape::Compound => {
                let (stem_name, stem_at) = code.stem(control);
                let key = self.tail_key(code, control)?;
                let (value, novalue) = self.stem_get_at(stem_name, stem_at, &key);
                let mut resolved = stem_name.to_vec();
                resolved.extend_from_slice(&key);
                (value, novalue, Some(resolved))
            }
        };
        self.novalue_check(novalue, previous)?;
        self.roots.activity_mut().push_temp(previous);
        // `>C>` before `>V>`, both self-gated on `intermediates`
        // like every other value-bearing prefix -- `stem_get`'s
        // own read announces the fully-resolved name it used
        // before either of the value lines shows what is stored
        // there, the same order an ordinary compound read and its
        // trace line use.
        if let Some(resolved) = &resolved {
            let name = code.symbols.name(control).as_bytes();
            self.trace_compound_name(loop_indent, name, resolved);
        }
        // `result_text` for the pair, not `intermediate_text`:
        // `>V>` is `intermediates` and `>>>` is `results`, and
        // `results` is the weaker of the two, so it renders for
        // either and drops neither.
        if let Some(rendered) = self.result_text(previous)? {
            let name = code.symbols.name(control).as_bytes();
            self.trace_variable(loop_indent, name, &rendered, previous);
            self.trace_result(loop_indent, &rendered);
        }
        Ok(previous)
    }

    /// One controlled pass's step where the control variable is not an
    /// integer the tag holds, or the sum leaves what `DIGITS` admits; `None`
    /// where it holds an operator receiver, which goes on by message.
    #[inline(never)]
    fn controlled_step_wide(
        &mut self,
        previous: ObjRef,
        by: &Number,
        digits: u64,
    ) -> Result<Option<Number>, Failure> {
        let read = match self.operand_number(previous) {
            Ok(read) => read,
            Err(_) if self.operator_message_receiver(previous).is_some() => return Ok(None),
            Err(_) => self.arith_operand(previous)?,
        };
        read.add(by, digits)
            .map(Some)
            .map_err(Raised::from)
            .map_err(Failure::from)
    }

    /// [`Interp::object_control_pass`] with its own temps frame and, at a
    /// re-test, the control variable's read.
    #[cold]
    #[inline(never)]
    fn object_control_advance(
        &mut self,
        code: &Code<'_>,
        ctl: &mut ObjectControl,
        do_indent: usize,
        loop_indent: usize,
    ) -> Result<bool, Failure> {
        let pass = self.roots.activity_mut().push_frame();
        let previous = if ctl.stepped {
            Some(self.read_control_traced(code, ctl.control, ctl.at, ctl.shape, loop_indent)?)
        } else {
            None
        };
        let more = self.object_control_pass(code, ctl, previous, do_indent, loop_indent)?;
        self.roots.activity_mut().pop_frame(pass);
        Ok(more)
    }

    /// A numeric controlled loop's state carried over once its control
    /// variable holds an object: `TO` and `BY` become the objects their
    /// numbers are, once for the rest of the loop, and the direction comes from
    /// `BY`'s sign.
    #[cold]
    #[inline(never)]
    fn object_control_from_numbers(
        &mut self,
        (control, at, shape): (SymbolId, Option<usize>, NameShape),
        to: Option<&Number>,
        by: &Number,
        for_remaining: Option<u64>,
        digits: u64,
    ) -> LoopState {
        let to = to.map(|to| self.control_number_object(to, digits));
        let descending = by.signum() < 0;
        let by = self.control_number_object(by, digits);
        self.hold_object_control(Box::new(ObjectControl {
            control,
            at,
            shape,
            initial: None,
            to,
            by,
            descending,
            for_remaining,
            stepped: true,
        }))
    }

    /// One pass of an [`ObjectControl`] loop: at a
    /// re-test `+` is sent to `previous` with `BY` and the answer traced; the
    /// value is bound as it is, then sent the `TO` comparison, and the loop
    /// ends where that answers true. An object without the method is 97.1.
    #[cold]
    #[inline(never)]
    fn object_control_pass(
        &mut self,
        code: &Code<'_>,
        ctl: &mut ObjectControl,
        previous: Option<ObjRef>,
        do_indent: usize,
        loop_indent: usize,
    ) -> Result<bool, Failure> {
        let (value, bind_indent) = match previous {
            Some(previous) => {
                let sum = self.arith_general(correxxt_parse::Operator::Plus, previous, ctl.by)?;
                self.roots.activity_mut().push_temp(sum);
                if let Some(rendered) = self.result_text(sum)? {
                    self.trace_result(loop_indent, &rendered);
                }
                (sum, loop_indent)
            }
            None => {
                let initial = ctl.initial.take().unwrap_or(ObjRef::NIL);
                self.roots.activity_mut().push_temp(initial);
                (initial, do_indent)
            }
        };
        ctl.stepped = true;
        self.bind_control(code, ctl.control, bind_indent, value, ctl.at, ctl.shape)?;
        if let Some(to) = ctl.to {
            let compare = if ctl.descending {
                correxxt_parse::Operator::LessThan
            } else {
                correxxt_parse::Operator::GreaterThan
            };
            let past = self.apply_binary(compare, value, to)?;
            if self.truth(past, Raised::not_logical)? {
                return Ok(false);
            }
        }
        if let Some(remaining) = &mut ctl.for_remaining {
            if *remaining == 0 {
                return Ok(false);
            }
            *remaining -= 1;
        }
        Ok(true)
    }

    /// The handle a controlled pass binds when [`exact_small_int`] declines
    /// the control value. Out of line for the reason
    /// [`Interp::controlled_step_wide`] gives.
    #[inline(never)]
    fn controlled_value_wide(
        &mut self,
        current: &ControlValue,
        digits: u64,
        form: correxxt_num::Form,
    ) -> ObjRef {
        // A value whose digits fit a `Scaled` and whose handle is a tagged
        // integer or a short fraction is that handle, made without a
        // `Number` copied or rendered.
        let scaled = match current {
            ControlValue::Scaled { value, .. } => Some(*value),
            ControlValue::Wide(number) => number.scaled(),
            ControlValue::Small(_) => None,
        };
        if let Some(scaled) = scaled
            && let Some(handle) = crate::value::scaled_handle(scaled, digits)
        {
            return handle;
        }
        let number = current.number().into_owned();
        self.number(number, crate::eval::saturate_digits(digits), form)
    }

    /// A controlled loop's `TO` test where either side is wider than an
    /// `i64` comparison answers. Out of line for the reason
    /// [`Interp::controlled_step_wide`] gives.
    /// Under FUZZ the test can raise LOSTDIGITS, the variable named first.
    #[inline(never)]
    fn controlled_within_wide(
        &mut self,
        current: &ControlValue,
        to: &Number,
        by: &Number,
        digits: u64,
        fuzz: u64,
    ) -> Result<bool, Failure> {
        let current = current.number();
        if fuzz != 0 {
            let form = self.activation().settings.form();
            self.lostdigits_check_fuzz(
                &current,
                |_| current.render_unrounded(digits, form).into_bytes(),
                to,
                |_| to.render_unrounded(digits, form).into_bytes(),
                fuzz,
            )?;
        }
        let within = if by.signum() < 0 {
            !numeric_less(&current, to, digits, fuzz).map_err(Raised::from)?
        } else {
            !numeric_less(to, &current, digits, fuzz).map_err(Raised::from)?
        };
        Ok(within)
    }

    /// The `WITH` iteration check and then the `FOR` budget: steps the
    /// supplier past the first pass, binds `INDEX` and then `ITEM`, and
    /// consults `FOR` only after both are bound.
    #[inline(never)]
    fn with_advance(
        &mut self,
        code: &Code<'_>,
        with: &mut WithState,
        loop_indent: usize,
    ) -> Result<bool, Failure> {
        let supplier = with.supplier;
        // A pass's own frame, as `count_pass`'s: the bound variables root
        // INDEX and ITEM once written. The `?` paths leave it to the outer
        // truncation.
        let pass = self.roots.activity_mut().push_frame();
        if !with.first {
            self.supplier_send(supplier, b"NEXT")?;
        }
        with.first = false;
        // An `available` that answers nothing is no truth value: 91.999, as
        // an IF's (`r[expr.logical.truth]`).
        let available = self.supplier_answer(supplier, b"AVAILABLE")?;
        self.roots.activity_mut().push_temp(available);
        if !self.truth(available, raised_available_not_logical)? {
            self.roots.activity_mut().pop_frame(pass);
            return Ok(false);
        }
        for (name, message) in [(with.index, &b"INDEX"[..]), (with.item, &b"ITEM"[..])] {
            if let Some(name) = name {
                // An `index` or `item` that answers nothing raises 91.999,
                // as the same send used as a term would (`r[instr.do.with]`).
                let value = self.supplier_answer(supplier, message)?;
                self.roots.activity_mut().push_temp(value);
                self.bind_control(
                    code,
                    name,
                    loop_indent,
                    value,
                    control_slot(code, name),
                    shape_of(code.symbols.name(name).as_bytes()),
                )?;
            }
        }
        self.roots.activity_mut().pop_frame(pass);
        if let Some(remaining) = with.remaining.as_mut() {
            if *remaining == 0 {
                return Ok(false);
            }
            *remaining -= 1;
        }
        Ok(true)
    }

    /// `message` sent to a `DO WITH`'s supplier, and its answer if it gave one.
    fn supplier_send(
        &mut self,
        supplier: ObjRef,
        message: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        let caller = self.caller();
        pinned!(
            self,
            crate::pinning::PinKind::LoopHeader,
            self.send_message(supplier, message, None, &[], caller)
        )
    }

    /// `message` sent to a `DO WITH`'s supplier for a value: one that answers
    /// nothing raises 91.999 naming it.
    fn supplier_answer(&mut self, supplier: ObjRef, message: &[u8]) -> Result<ObjRef, Failure> {
        self.supplier_send(supplier, message)?
            .ok_or_else(|| Failure::from(Raised::no_result(message)))
    }

    /// Writes `value` into `control`'s own variable, through whichever of
    /// the three shapes (`shape_of`) its own spelling is.
    fn bind_control(
        &mut self,
        code: &Code<'_>,
        control: SymbolId,
        indent: usize,
        value: ObjRef,
        at: Option<usize>,
        shape: NameShape,
    ) -> Result<(), Failure> {
        debug_assert_eq!(
            shape,
            shape_of(code.symbols.name(control).as_bytes()),
            "a control variable's write was told a shape its name does not give"
        );
        match shape {
            NameShape::Simple => {
                // The tripwire `crate::ir::Op::Load` and `Op::Store` each carry,
                // on the one write that keeps its slot across passes rather
                // than reading it out of an op: a kept index that is not the
                // one this body's plan gives the name would write into another
                // variable's slot rather than fail.
                debug_assert!(
                    at.is_none() || control_slot(code, control) == at,
                    "a loop's kept control slot is not the one this body's plan gives its name"
                );
                let slot = match at {
                    Some(slot) => slot,
                    // The name is looked up here rather than above the
                    // `match`, so that a loop whose slot was resolved when it
                    // was entered -- every counted loop -- never asks for its
                    // own name again on a pass.
                    None => self.slot_of(code.symbols.name(control).as_bytes()),
                };
                let frame = self.activation().frame;
                self.set_variable(frame, slot, value);
                // `trace_assignment` carries its own `intermediates` gate, so
                // the check below is not a second decision about whether to
                // *print*: it decides whether to *build* the two `Vec`s, and
                // it exists because this function runs once per loop pass.
                if self.tracing_intermediates() {
                    let name = code.symbols.name(control).as_bytes().to_vec();
                    let rendered = self.traced_string_value_text(value)?;
                    self.trace_assignment(indent, &name, &rendered, value);
                }
                Ok(())
            }
            NameShape::Stem => {
                // `None`, and a literal one rather than the loop's kept
                // slot: `assign_name_target`'s `Stem` arm finds this stem's
                // slot on its own entry, and a value here in place of the
                // constant costs every controlled loop 2 instructions a pass
                // (`control_slot`'s doc has the measurement).
                self.assign_name_target(code, NameShape::Stem, control, value, indent, None)
            }
            NameShape::Compound => {
                // `None` because a compound writes one tail through a key
                // resolved on this pass, so the symbol's own slot is not what
                // is written and there is none to carry.
                self.assign_name_target(code, NameShape::Compound, control, value, indent, None)
            }
        }
    }

    /// LOSTDIGITS for a repetitor or `FOR` count with more digits than
    /// DIGITS, which is checked as a whole number at that precision and so is
    /// rounded as though added to 0; the description is the count's number,
    /// unrounded, rendered at DIGITS, whether it was written as a literal or a
    /// string.
    #[inline(always)]
    fn count_lostdigits(&mut self, value: ObjRef) -> Result<(), Failure> {
        if !self.lostdigits_armed {
            return Ok(());
        }
        self.count_lostdigits_raise(value)
    }

    #[cold]
    #[inline(never)]
    fn count_lostdigits_raise(&mut self, value: ObjRef) -> Result<(), Failure> {
        let Ok(number) = self.to_number(value) else {
            return Ok(());
        };
        let digits = self.activation().settings.digits();
        let form = self.activation().settings.form();
        self.lostdigits_check_with(&number, |_| {
            number.render_unrounded(digits, form).into_bytes()
        })
    }

    /// Validates `value` as "zero or a positive whole number" -- the rule a
    /// bare `DO`'s own repeat count and a `FOR` expression share (26.2/26.3
    /// respectively; the caller supplies which raiser applies, since that
    /// is the only way the two differ), and answers it as a `u64`, or
    /// `None` if it fails either check.
    pub(crate) fn whole_nonneg(&mut self, value: ObjRef) -> Option<u64> {
        let digits = usize::try_from(self.activation().settings.digits()).ok()?;
        // **A tagged integer already is the answer**, when it is small enough
        // that `whole_value` would round nothing -- which is what `whole_i64`
        // decides, and `builtin::whole_number` takes the same shortcut against
        // its own fixed width. Going the long way builds a `Number` out of the
        // tag, digit by digit, and takes the `i64` straight back out of it. A
        // `None` here means only that the rounding rule has to run, so the
        // general path below still does.
        if let Decoded::SmallInt(small) = value.decode()
            && let Some(whole) = correxxt_num::whole_i64(small, digits)
        {
            return u64::try_from(whole).ok();
        }
        let number = self.to_number(value).ok()?;
        let whole = number.whole_value(digits)?;
        u64::try_from(whole).ok()
    }

    /// [`Interp::whole_nonneg`] for a value that is not a string or a number,
    /// read through its string value first (`Interp::requested_number`).
    pub(crate) fn whole_nonneg_requested(&mut self, value: ObjRef) -> Result<Option<u64>, Failure> {
        let Ok(digits) = usize::try_from(self.activation().settings.digits()) else {
            return Ok(None);
        };
        let Some(number) = self.requested_number(value)? else {
            return Ok(None);
        };
        Ok(number
            .whole_value(digits)
            .and_then(|whole| u64::try_from(whole).ok()))
    }
}

/// The frame slot a loop's control variable writes and re-reads, resolved
/// **once, when the loop is entered**, or `None` for a control this cannot
/// answer for.
fn control_slot(code: &Code<'_>, control: SymbolId) -> Option<usize> {
    match shape_of(code.symbols.name(control).as_bytes()) {
        NameShape::Simple => code.slot_for(control),
        NameShape::Stem | NameShape::Compound => None,
    }
}

/// Whether `a < b`, numerically, through `correxxt-num`'s own `compare_decoded`
/// rather than a hand-rolled sign comparison -- this crate's standing rule
/// against a second copy of a comparison `correxxt-num` already owns
/// (`compare_values`' own doc comment states it for the expression
/// operators; a controlled loop's own bound test and its `BY`'s sign are
/// the same rule applied to two `Number`s this crate already holds, not a
/// different one).
pub(super) fn numeric_less(
    a: &Number,
    b: &Number,
    digits: u64,
    fuzz: u64,
) -> Result<bool, ArithError> {
    compare_decoded(b"", Some(a), b"", Some(b), digits, fuzz, CompareOp::Less)
}

/// Rounds `number` under `digits`, as a unary `+` does, at a controlled loop's entry:
/// `initial`, `to` and `by` are all rounded before the loop ever starts. This is invisible
/// while `NUMERIC DIGITS` stays constant (every later use re-rounds to the same width
/// anyway) and matters the moment digits changes inside the loop body: `numeric digits 3;
/// do i = 1.23456 to 3; say i; numeric digits 9; end` is `1.23 / 2.23 / 3.23`, the header
/// values having been rounded once, at entry, under digits 3, and staying that width even
/// after digits widens.
fn round_via_unary_plus(number: Number, digits: u64) -> Result<Number, ArithError> {
    number.plus(digits)
}

/// Whether a failed advance is a message-driven loop's first test, which is
/// made inside the block just opened: blamed on the `DO` clause at the body's
/// indent, as a `WHILE` is.
fn by_message_first_pass(blame: HeaderClause, state: &LoopState) -> bool {
    matches!(blame, HeaderClause::Do) && matches!(state, LoopState::ObjectControlled(_))
}

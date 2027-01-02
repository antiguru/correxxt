//! The register-based instruction stream: `Op`, `Chunk`, and the
//! shapes they compile from.

use correxxt_cast::CastFrom;
use std::cell::Cell;
use std::sync::Arc;

use correxxt_core::{CarriedText, ObjRef};
use correxxt_parse::{ExprId, Operator, PrefixOp, SymbolId};

use crate::error::Raised;
use crate::eval::SymbolRead;
use crate::run::{
    ForwardPart, HeaderRole, ProgramRepin, QueueKeyword, RaisePart, Repin, Resolved, ReturnKeyword,
    SiteHold, raised_if_not_logical, raised_when_not_logical,
};
use crate::trace::ChunkTrace;

pub(crate) mod affinity;
mod compile;
#[cfg(test)]
mod counters;
pub(crate) mod drive;
mod effects;
#[cfg(feature = "adaptive")]
pub(crate) mod lower;
mod overwrite;
pub(crate) mod trace_flow;
mod valid;
mod widths;
pub(crate) use compile::{compile, compile_unsettled, compile_value};
pub(crate) use drive::{BodyLevel, DriveStart, Driven, Level};
pub(crate) use golden::render_annotated;
pub(crate) use widths::{Width, Widths};

#[cfg(feature = "ir-view")]
pub(crate) mod view;

// `render` serialises an op stream back to text. Nothing the interpreter does
// at run time reads a chunk that way; its callers are the golden tests and
// `crate::render_ir`, which the `rexx-ir` binary prints.
mod golden;

#[cfg(test)]
mod golden_tests;

#[cfg(test)]
mod width_tests;

// The corpus-wide statement of the same promotion set `golden_tests` pins per
// construct: an invariant derived from each body's own instructions rather
// than a committed stream, so it holds over every corpus program without
// anything to regenerate. Its module doc has what it cannot see.
#[cfg(test)]
mod corpus_shape_tests;

/// **The stream's width, asserted so that a change to it is a compile error.**
/// Every op in every chunk is as wide as the widest variant, so the width is a
/// fact about the whole array rather than about the variant that sets it, and a
/// variant that outgrows this number grows every op there is. That is what this
/// line catches, at the moment it happens, rather than leaving it to a
/// measurement somebody has to take again. The widest payload has tail padding
/// for the discriminant to sit in, which is why sixteen is an equality and not
/// a bound.
const _: () = assert!(size_of::<Op>() == 16);

impl Op {
    /// The `src` an [`Op::PushArg`] or [`Op::TraceArgument`] carries for an
    /// omitted argument position.
    pub(crate) const ARG_OMITTED: u16 = u16::MAX;

    /// The `scope` an [`Op::SendWith`] carries for a send with no `:scope`
    /// override.
    pub(crate) const NO_SCOPE: u16 = u16::MAX;
}

/// One step in a compiled stream.
pub(crate) enum Op {
    /// Opens the promoted clause of the instruction at `index`. `end` is the
    /// op index one past this clause's last op -- the mark the register
    /// allocator releases to when the clause finishes (the plan's Decisions
    /// section: "a promoted clause takes a mark when its `Clause` op is
    /// emitted and releases to it at `end`").
    Clause { index: u32, end: u32 },
    /// [`Op::Clause`] for a region holding an op a callee can resume after:
    /// [`Op::CallArgs`] or [`Op::Send`].
    CallingClause { index: u32, end: u32 },
    /// Echoes the `>K>` line of one `DO`/`LOOP` header value, from register
    /// `src`, under the tag [`HeaderRole`] gives it.
    TraceKeyword { role: HeaderRole, src: u16 },
    /// Validates the `DO`/`LOOP` header value in register `src` for the role
    /// it plays and files it for [`Op::LoopRun`].
    LoopHeaderValue { role: HeaderRole, src: u16 },
    /// Runs the `DO`/`LOOP` at `index` from the header values the ops before it
    /// filed, with **its body's clauses stepped from this chunk**.
    LoopRun { index: u32 },
    /// The bottom of one pass of the flattened
    /// `DO`/`LOOP` at `index`: what the body just did, then the next pass's
    /// header test, then either back to the body or on past the `END`.
    LoopNext { index: u32 },
    /// Opens the header test of the flat `DO`/`LOOP` at `index` whose
    /// `WHILE` or `UNTIL` condition compiled into the stream, as a region of
    /// that instruction ending at `end`: the clause the test runs in, at the
    /// header's own line, entered here rather than by the pass boundary that
    /// jumped to it. The condition's ops follow, and [`Op::LoopTested`] ends
    /// the region.
    LoopTest { index: u32, end: u32 },
    /// The end of the header test [`Op::LoopTest`] opened: the condition
    /// value in register `src` decides the pass, a comma list's (`list`) as
    /// its [`Op::ListDecide`]s decided it, and the header clause's boundary
    /// runs. Continues at the body or settles the loop's answer.
    LoopTested { index: u32, src: u16, list: bool },
    /// Files the `SELECT CASE` value of the instruction at `index`, which the
    /// ops before it left in register `src`: rooted, echoed as `>K>` and the
    /// block opened.
    SelectCase { index: u32, src: u16 },
    /// Runs the instruction at `index` from the value its expression left in
    /// register `src`: everything the instruction does past evaluating it.
    ExecValue { index: u32, src: u16 },
    /// Runs the instruction at `index` from the value its expression left in
    /// register `src`, as [`Op::Exec`] runs a whole instruction: pinned, and
    /// answering an `ExecOutcome` whose `Flow` ends the region. For the
    /// instructions whose work past the evaluation can transfer control or
    /// run Rexx code of its own, which [`Op::ExecValue`]'s cannot. A `RAISE`
    /// raises from the registers its [`Op::RaisePart`]s filled, the first of
    /// which is `src`.
    ExecWith { index: u32, src: u16 },
    /// Opens the command the `ADDRESS env command WITH ...` at `index` issues,
    /// from the value its expression left in register `src`: the string
    /// request, the `>>>` line, and the configuration the environment has
    /// stored. Its three [`Op::Redirect`]s follow, then the
    /// [`Op::ExecWith`] that issues it (`r[instr.address.with.using]`).
    CommandOpen { index: u32, src: u16 },
    /// Resolves the `stream` redirection of the command the `ADDRESS` at
    /// `index` opened ([`Op::CommandOpen`]): from the value in register
    /// `src`, which the ops before it evaluated, where the instruction's own
    /// `WITH` names an expression for that stream, and otherwise from what
    /// the instruction or the stored configuration names, `src` being
    /// [`Op::ARG_OMITTED`].
    Redirect {
        index: u32,
        stream: crate::redirect::Stream,
        src: u16,
    },
    /// The check the `REPLY` at `index` makes before it evaluates its
    /// expression, ahead of that expression's ops: its refusal outside a
    /// method, so that the expression does not run where the instruction may
    /// not.
    ReplyCheck { index: u32 },
    /// A `FORWARD` option's check, conversion or keyword trace, before the
    /// next option is evaluated. The opening method check reads no register.
    ForwardPart {
        index: u32,
        part: ForwardPart,
        src: u16,
    },
    /// One part of the `RAISE` at `index`: what the instruction does with the
    /// value its expression left in register `src` before it evaluates the
    /// next, its results kept in the registers [`crate::run::RaiseLayout`]
    /// gives the part. [`Op::ExecWith`] then raises from them.
    RaisePart {
        index: u32,
        part: RaisePart,
        src: u16,
    },
    /// Echoes the `*-*` line of the clause of the instruction at `index`.
    TraceClause { index: u32 },
    /// Appends the value in `src` to the driver's argument stack, or an
    /// omitted position when `src` is [`Op::ARG_OMITTED`].
    PushArg { src: u16 },
    /// The `>A>` line one argument owes, for the value now in `src`, or the
    /// **empty** value line an omitted position owes when `src` is
    /// [`Op::ARG_OMITTED`] -- which is not the absence of a line.
    TraceArgument { src: u16 },
    /// The `>>>` line one argument of a message-term target owes, for the
    /// value now in `src`, or the empty one an omitted position owes when
    /// `src` is [`Op::ARG_OMITTED`].
    TargetArgument { src: u16 },
    /// Assigns the value in register `value` through the message-term target
    /// at `node` of a `PARSE` or `USE ARG` (`r[parse.templates.targets]`,
    /// `r[instr.use.message]`), where the term has a `:scope` or its clause
    /// may trace results; any other setter is an [`Op::Send`]'s, of the form
    /// [`SendForm::Target`]. It sends the setter to the receiver in register
    /// `parts`, scoped to the class in the register after it where the term
    /// names one, with the value ahead of the term's arguments in the
    /// registers after those, `count` registers from `parts` in all. An
    /// omitted argument's register is not read.
    AssignTarget {
        node: ExprId,
        value: u16,
        parts: u16,
        count: u16,
    },
    /// The call at `node` over the `argc` arguments now on top of the
    /// driver's argument stack, into register `dst`, through the resolution
    /// site `site` keeps.
    CallArgs {
        node: ExprId,
        site: u16,
        argc: u16,
        dst: u16,
    },
    /// The value line the node at `node` owes, for the value now in `src`:
    /// `>F>` behind [`Op::CallArgs`], `>O>` behind [`Op::Reference`], `>N>`
    /// behind [`Op::ClassAt`].
    TraceFunction { node: ExprId, src: u16 },
    /// Tests one value of the `WHEN CASE` at `index`, in register `src`,
    /// against the `SELECT CASE` value in register `case`: traces the value
    /// and the answer of `==` sent to the case value with it, raises 34.905
    /// for an answer that is not `0` or `1`, and stores in register `dst`
    /// whether the value **missed**, as the Rexx logical value the
    /// [`Op::JumpUnless`] behind it reads back to leave for the branch.
    CaseTest {
        index: u32,
        case: u16,
        src: u16,
        dst: u16,
    },
    /// Ends the value region it closes, answering the value in register
    /// `src` to the step function that ran the region
    /// ([`Chunk::value_region`]). Only a value region holds one.
    Answer { src: u16 },
    /// Judges one item of a comma list in register `src`, in a clause's own
    /// ops: emits its `>>>` line and raises 34.6 for a value that is not `0`
    /// or `1`. A false item leaves `0` in `src` and
    /// skips the `skip` ops after it, to the op that reads the list's value; a
    /// true `last` item leaves `1` there. A true item that is not last falls
    /// through to the next item's ops.
    ListDecide { src: u16, last: bool, skip: u32 },
    /// The test of the `GUARD ... WHEN` at `index`, behind its condition's
    /// ops: the value in register `src` decides it, a comma list's (`list`)
    /// as its [`Op::ListDecide`]s left it. Where it holds the clause goes on
    /// to its end. Where it does not, the clause goes back to the `GUARD`'s
    /// [`Op::Exec`] at `exec`, which waits for a change or tests again, in the
    /// same clause.
    GuardTest {
        index: u32,
        src: u16,
        list: bool,
        exec: u32,
    },
    /// Closes the branch control has just run off the end of: the clause
    /// boundary a promoted construct owes where wrapper
    /// around the whole arm runs one.
    EndBranch,
    /// Closes the [`Op::EnterWhen`]/[`Op::EnterOtherwise`] frame whose branch
    /// ends here, if one is open.
    EndWhen,
    /// Opens a frame over the branch of the listed `WHEN` at `when`, which
    /// belongs to the `SELECT` at `select`.
    EnterWhen { select: u32, when: u32 },
    /// Opens a frame over the `OTHERWISE` branch of the `SELECT` at `select`,
    /// which is [`Op::EnterWhen`]'s counterpart for the branch no `WHEN`
    /// owns.
    EnterOtherwise { select: u32 },
    /// Opens the guard of the block whose CATCH clauses [`crate::ir::ChunkCode::guards`]
    /// entry `guard` describes, ahead of the block's own clause, so that its
    /// header is covered too (`r[instr.catch.covers]`).
    GuardEnter { guard: u32 },
    /// Loads constant `konst` of [`crate::ir::ChunkCode::consts`] into register `dst`.
    Const { dst: u16, konst: u32 },
    /// Loads the value of the constant symbol `symbol` into register `dst`:
    /// its own upcased spelling, which is observable rather than incidental --
    /// `say 1e5` prints `1E5`.
    LoadConstant { symbol: SymbolId, dst: u16 },
    /// Echoes the `>L>` line of the literal or constant symbol in register
    /// `src`.
    TraceLiteral { src: u16 },
    /// Loads the value of the bare symbol `symbol` into register `dst`, by the
    /// read [`SymbolRead`] names. `at` is the symbol's frame slot, except for
    /// [`SymbolRead::Environment`], which has none: there it is the chunk's
    /// memo site for the read ([`Chunk::environment_site`]).
    Load {
        symbol: SymbolId,
        read: SymbolRead,
        at: PlanSlot,
        dst: u16,
    },
    /// Echoes the `>V>` line of the read in register `src`, and the `>C>` line
    /// a compound read owes in front of it.
    TraceRead {
        symbol: SymbolId,
        read: SymbolRead,
        src: u16,
    },
    /// Computes `lhs op rhs` into register `dst`, for the operators
    /// `eval::is_arithmetic` names.
    Arith {
        op: Operator,
        /// This site's own slot in [`Chunk::hints`] -- **not** a position in
        /// the op stream. The table is dense over the ops that can specialise,
        /// keyed off the op the way [`crate::ir::ChunkCode::consts`] is, so a stream carries
        /// no entry for the ops that never quicken and the driver's own loop
        /// needs no counter walking beside it to find one.
        hint: u32,
        lhs: u16,
        rhs: u16,
        dst: u16,
    },
    /// Computes `lhs op rhs` into register `dst`, for the concatenation,
    /// comparison and logical operators -- every operator `eval::
    /// is_native_binary` names and `eval::is_arithmetic` does not.
    Binary {
        op: Operator,
        lhs: u16,
        rhs: u16,
        dst: u16,
        /// A comparison operator one of whose operands is a literal that is
        /// not a number ([`crate::eval::never_a_number`]), decided where the
        /// op is compiled: two plain strings then compare by the string rule
        /// at once, the answer the numeric attempt would come to.
        text: bool,
        /// A concatenation whose left operand is the concatenation compiled
        /// just before it in the same chain, `(a || b) || c`: what is in `lhs`
        /// is the string that op built, if it built one, and this op may
        /// append to it ([`Interp::concat_onto`]) rather than copy it. The
        /// driver checks that it is that string before relying on it.
        ///
        /// [`Interp::concat_onto`]: crate::Interp::concat_onto
        onto: bool,
    },
    /// Echoes the `>O>` line of the operator result in register `src`.
    TraceOperator { op: Operator, src: u16 },
    /// Computes `op src` into register `dst`, for the prefix operators `+`,
    /// `-` and `\`.
    Prefix { op: PrefixOp, src: u16, dst: u16 },
    /// Echoes the `>P>` line of the prefix-operator result in register `src`.
    TracePrefix { op: PrefixOp, src: u16 },
    /// Writes register `src` through the target of the `Assignment` at
    /// `index`, and traces the write. `shared` says that the target is a
    /// compound its value reads with [`SymbolRead::CompoundShared`], whose
    /// key the write uses.
    Store {
        index: u32,
        at: PlanSlot,
        src: u16,
        shared: bool,
    },
    /// Prints the `SAY` at `index` from register `src`, or a blank line when
    /// it has no expression at all.
    Say { index: u32, src: Option<u16> },
    /// The `SIGNAL` at `index`, in whichever of its three forms that
    /// instruction carries.
    Signal { index: u32, src: Option<u16> },
    /// One step of a `USE ARG` clause.
    UseArg(UseArgOp),
    /// The `PARSE`, `ARG` or `PULL` at `index`: takes its first parse
    /// string, from register `src` for `PARSE VALUE`, and walks the
    /// template's entries up to `to`, the first whose operand the stream
    /// evaluates, or to its first message-term target ([`Op::ParseRun`]).
    /// Where entries are left it files the walk in the registers from `base`
    /// on for the [`Op::ParseRun`]s after it:
    /// [`crate::parse_template::WALK_REGISTERS`] of them, or
    /// [`crate::parse_template::STOPPING_WALK_REGISTERS`] for a template
    /// with a message-term target. A template with neither has `base`
    /// [`Op::ARG_OMITTED`]. A parse string that is not a string is asked for
    /// its string value here, and `PULL` or `LINEIN` reads its line here. A
    /// clause the walk does not take -- `PARSE VAR` into words alone, none a
    /// message term, or literal pieces the plan prepared where a line will be
    /// traced -- is run whole by `Interp::exec_parse`, and the ops after this
    /// one are not driven.
    ParseBegin {
        index: u32,
        src: u16,
        base: u16,
        to: u16,
        opening: ParseOpening,
    },
    /// A literal template piece prepared by the plan, after the opening
    /// checked that the clause doesn't owe parse trace lines.
    ParseStore {
        slot: u32,
        value: CarriedText,
        scratch: u16,
    },
    /// Walks template entries `from..to` of the `PARSE` at `index` on from
    /// the walk filed from register `base`: entry `from` with its operand in
    /// register `operand`, and the entries after it, whose operands are read
    /// off the template. Where `operand` is [`Op::ARG_OMITTED`] the walk
    /// stopped at a message-term target of entry `from`, which an
    /// [`Op::Send`] or [`Op::AssignTarget`] then assigned, and goes on from the target after
    /// it. A walk stops at each message-term target it reaches: it files the
    /// target's piece and its own place, and the ops after it evaluate the
    /// target's parts and assign it.
    ParseRun {
        index: u32,
        base: u16,
        from: u16,
        to: u16,
        operand: u16,
    },
    /// Ends the activation at `index` with the value in register `src`, or
    /// with no value at all for the bare form, and answers the `Flow` its
    /// keyword calls for.
    Return {
        index: u32,
        src: Option<u16>,
        keyword: ReturnKeyword,
    },
    /// Queues the line in register `src` at the end its keyword names, or the
    /// null string for the bare form, for the `PUSH`/`QUEUE` at `index`.
    Queue {
        index: u32,
        src: Option<u16>,
        keyword: QueueKeyword,
    },
    /// Runs the named or qualified `CALL` at `index` with its `argc`
    /// arguments on the driver's argument stack, which is what
    /// [`Op::PushArg`] put there, and settles `RESULT` from what came back.
    /// Only a call without a namespace can cache its target.
    CallNamed { index: u32, site: u16, argc: u16 },
    /// The computed target of the `CALL (expr)` at `index`, in register
    /// `src`: converted to a string, which replaces it in `src`, and traced
    /// as the clause's `>>>` line, before any argument runs
    /// (r[instr.call.expr]).
    CallTarget { index: u32, src: u16 },
    /// Runs the `CALL (expr)` at `index` whose name [`Op::CallTarget`] left
    /// in register `src`, with its `argc` arguments on the driver's argument
    /// stack, and settles `RESULT` as [`Op::CallNamed`] does. The name is
    /// searched for once the arguments have run, labels first
    /// (r[instr.call.search]); it has no site, since the name can differ at
    /// every run.
    CallDynamic { index: u32, src: u16, argc: u16 },
    /// Binds the `EXPOSE` at `index` -- its names to the receiving object's
    /// pool for the running method's scope, through `Interp::exec_expose`,
    /// which is arm.
    Expose { index: u32 },
    /// Runs the instruction at `index` through the arm of
    /// `Interp::exec_instruction` that its kind names -- the shared
    /// implementation named, entered without `Op::Clause`'s region around it.
    Exec { index: u32 },
    /// Raises `SYNTAX 5`, with no subcode, at the clause at `index`: the
    /// clause passed a width of one clause, and compiled to its region and
    /// this op alone (`docs/design/expressions.md`, "Where Error 5 is
    /// raised").
    Exhausted { index: u32 },
    /// Answers the `Flow` the `LEAVE`/`ITERATE` at `index` resolves to: the
    /// instruction's own name, if it has one, and the [`crate::run::
    /// LeaveOrigin`] captured here rather than reconstructed later.
    Escape { index: u32 },
    /// Continues at op `target`.
    Jump { target: u32 },
    /// Continues at op `target` unless register `reg` holds the logical value
    /// `1`, and at the next op if it does.
    JumpUnless { reg: u16, target: u32 },
    /// Validates the condition value in `reg`, emits the `>>>` line it owes,
    /// and continues at op `target` unless it holds -- [`Op::JumpUnless`]'s
    /// own branch, taken from the logical value rather than from a register
    /// this op would have to write it to first.
    ConditionJump {
        index: u32,
        reg: u16,
        keyword: ConditionKeyword,
        target: u32,
    },
    /// Sends the message [`Chunk`]'s send site `site` names to the receiver
    /// in `recv`, over the `argc` arguments on top of the driver's argument
    /// stack, and delivers the answer as `form` says.
    Send {
        site: u32,
        recv: u16,
        argc: u16,
        dst: u16,
        form: SendForm,
    },
    /// [`Op::Send`] for a send with a `:scope` override or a `~~` cascade:
    /// the method is looked up from the class in register `scope`, which
    /// [`Op::SendScope`] has checked, or from the receiver's own where it is
    /// [`Op::NO_SCOPE`], and a [`SendForm::Cascade`] or
    /// [`SendForm::CascadeClause`] answers the receiver.
    /// An op of its own, so that an ordinary send's path makes neither
    /// test.
    SendWith {
        site: u32,
        recv: u16,
        argc: u16,
        dst: u16,
        scope: u16,
        form: SendForm,
    },
    /// The `>name`/`<name` reference at `node`, into register `dst`: the
    /// variable itself rather than its value.
    Reference { node: ExprId, dst: u16 },
    /// The class the `namespace:Name` at `node` resolves to, into register
    /// `dst`.
    ClassAt { node: ExprId, dst: u16 },
    /// Checks the scope override in register `scope` of a send to the
    /// receiver in `recv`: a class, and one in the receiver's behaviour.
    /// Between the override's own ops and the arguments', which is the
    /// order the checks are made in.
    SendScope { recv: u16, scope: u16 },
    /// Builds the array a parenthesised list is from the `argc` values on top
    /// of the driver's argument stack, into register `dst`.
    List { argc: u16, dst: u16 },
}

/// Where an [`Op::Send`]'s answer goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SendForm {
    /// Into `dst`, as an expression's value, which a send that answers
    /// nothing cannot give.
    Value,
    /// The receiver into `dst`, for a `~~` term, whatever the send answered
    /// ([`Op::SendWith`] only).
    Cascade,
    /// Into `RESULT`, as the message instruction does.
    Clause,
    /// The receiver into `RESULT`, for a `~~` message instruction, whatever
    /// the send answered, nothing included ([`Op::SendWith`] only).
    CascadeClause,
    /// Into `RESULT`, for the message-assignment form, whose message name is
    /// the term's own with `=` appended.
    Assign,
    /// Nowhere, for a message-term target of `PARSE` or `USE ARG`, whose
    /// message name is the term's own with `=` appended.
    Target,
}

/// Which keyword's condition an [`Op::ConditionJump`] is validating.
#[derive(Clone, Copy)]
pub(crate) enum ConditionKeyword {
    If,
    When,
    ListItem,
    ListLast,
}

impl ConditionKeyword {
    /// The raiser for a condition value that is not exactly `0` or `1`.
    pub(crate) fn raiser(self) -> fn(&[u8]) -> Raised {
        match self {
            ConditionKeyword::If => raised_if_not_logical,
            ConditionKeyword::When => raised_when_not_logical,
            ConditionKeyword::ListItem | ConditionKeyword::ListLast => Raised::logical_list_element,
        }
    }
}

/// How an [`Op::ParseBegin`] takes its clause, as far as the compiler can
/// tell: the template engine whole, or the walk over its source's string
/// value, which traces the lines the engine would. The literal pieces the
/// plan prepared go back to the engine where a line will be traced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum ParseOpening {
    /// `PARSE VAR` into words alone, none a message term, which the
    /// template engine has a walk of its own for.
    Engine,
    /// `PARSE VALUE`, from the op's `src` or the null string.
    Value,
    /// The following ops assign the literal pieces while no value is traced.
    Literal,
    /// `PARSE VAR` of a simple name.
    Var,
    /// `PARSE VAR s a (p) b` with simple variables in bound slots.
    Split,
    /// `PARSE VAR` of a stem or a compound, read with its tail resolved.
    Compound,
    /// `PARSE ARG`, over the call's arguments.
    Arg,
    /// `PARSE LINEIN`, `PULL`, `SOURCE` or `VERSION`: a line read, or a
    /// string the interpreter builds.
    Line,
}

/// A `USE ARG` clause checks its argument count before binding targets
/// in order. Only an absent argument runs its default's ops.
#[derive(Clone, Copy, Debug)]
pub(crate) enum UseArgOp {
    CheckCount,
    Bind {
        slot: u16,
        skip: u32,
    },
    BindDefault {
        slot: u16,
        src: u16,
    },
    /// A message-term target's argument, held in register `held` for the
    /// [`Op::Send`] or [`Op::AssignTarget`] after its parts' ops. Skips `skip` ops: its
    /// default's where the argument is there, or, for a target with no
    /// default, its parts' and the assignment's where it is not.
    Hold {
        slot: u16,
        held: u16,
        skip: u32,
    },
}

/// The frame slot a symbol resolves to, worked out when this chunk was
/// compiled, or the absence of one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlanSlot(u32);

impl PlanSlot {
    /// No slot resolved: the read or write works its own out, which is what
    /// every one of them did before there was a compiler to do it earlier.
    pub(crate) const UNRESOLVED: PlanSlot = PlanSlot(u32::MAX);

    /// The slot `at`, or [`PlanSlot::UNRESOLVED`] when it does not fit this
    /// width.
    pub(crate) fn of(at: usize) -> PlanSlot {
        match u32::try_from(at) {
            Ok(at) if at != PlanSlot::UNRESOLVED.0 => PlanSlot(at),
            _ => PlanSlot::UNRESOLVED,
        }
    }

    /// The slot, or `None` when this op carries none.
    pub(crate) fn resolved(self) -> Option<usize> {
        (self != PlanSlot::UNRESOLVED).then_some(usize::cast_from(self.0))
    }
}

/// Why [`compile()`] answered no chunk. Neither is a language construct the
/// compiler refuses: every instruction compiles.
#[derive(Debug)]
pub(crate) enum Refused {
    /// The body passes a width of the compiled form, which raises `SYNTAX 5`
    /// when the body is entered (`docs/design/expressions.md`, "Where Error 5
    /// is raised").
    Body(Width),
    /// The compiler is wrong, and the run ends loudly: an op names a
    /// register outside the chunk's register count, or the body holds a
    /// shape the parser and the image decoder never build (a node or a
    /// header slot the compiler has no op for).
    Operand,
}

impl From<Width> for Refused {
    fn from(width: Width) -> Refused {
        Refused::Body(width)
    }
}

/// Whether a compiled arithmetic site keeps a hint about which path to try
/// first.
const QUICKENING: bool = true;

/// The state a site starts in and stays in while the small-integer path keeps
/// answering: try that path first.
const TRY_SMALL_INT: u32 = 0;

/// The state a site moves to the first time the small-integer path answers
/// `None`: go straight to the general one.
const GENERAL: u32 = 1;

/// One arithmetic site's hint.
struct PatchSlot(Cell<u32>);

impl PatchSlot {
    fn new() -> PatchSlot {
        PatchSlot(Cell::new(TRY_SMALL_INT))
    }

    fn get(&self) -> u32 {
        self.0.get()
    }

    fn set(&self, state: u32) {
        self.0.set(state);
    }
}

/// One chunk's patch table: a hint per [`Op::Arith`], indexed by that op's own
/// `hint` field.
struct Hints {
    /// One slot per arithmetic op, or **empty** when [`QUICKENING`] is off.
    slots: Vec<PatchSlot>,
    /// How many arithmetic ops have taken a slot.
    #[cfg(test)]
    next: usize,
}

/// The count of arithmetic sites, independent of their quickening state.
#[derive(Default)]
struct HintLayout(usize);

impl HintLayout {
    fn new() -> Self {
        Self::default()
    }
    fn reserve(&mut self) -> u32 {
        let at = self.0;
        self.0 += 1;
        u32::try_from(at).unwrap_or(u32::MAX)
    }
    fn len(&self) -> usize {
        self.0
    }
}

impl Hints {
    fn from_layout(layout: &HintLayout) -> Self {
        let slots = if QUICKENING {
            std::iter::repeat_with(PatchSlot::new)
                .take(layout.0)
                .collect()
        } else {
            Vec::new()
        };
        Self {
            slots,
            #[cfg(test)]
            next: layout.0,
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.next
    }

    /// Whether site `at` is still worth trying the small-integer path for.
    fn tries_small_int(&self, at: u32) -> bool {
        !QUICKENING
            || self
                .slots
                .get(usize::cast_from(at))
                .is_none_or(|slot| slot.get() == TRY_SMALL_INT)
    }

    /// Records that site `at` has had the small-integer path answer `None`.
    fn saw_general(&self, at: u32) {
        if QUICKENING && let Some(slot) = self.slots.get(usize::cast_from(at)) {
            slot.set(GENERAL);
        }
    }
}

/// Whether a compiled call site keeps the resolution it made.
const CALL_SITE_CACHE: bool = true;

/// A call whose target is resolved anew on each entry, with no cache slot.
const UNCACHED_CALL: u16 = u16::MAX;

/// One call site's kept resolution, or none yet, with the
/// `Interp::routine_generation` it was made under. A `Routine` copy the kept
/// resolution names is pinned, and the program of a `::ROUTINE` it names in
/// another program is held ([`Interp::repin`](crate::Interp::repin)), while the site keeps it.
struct CallSite {
    resolved: Cell<Option<Resolved>>,
    generation: Cell<u32>,
    held: Cell<Option<SiteHold>>,
}

impl CallSite {
    fn new() -> CallSite {
        CallSite {
            resolved: Cell::new(None),
            generation: Cell::new(0),
            held: Cell::new(None),
        }
    }

    /// The copy the kept resolution names, or `.nil`.
    fn pinned(&self) -> ObjRef {
        self.resolved.get().map_or(ObjRef::NIL, Resolved::copy)
    }

    /// The kept resolution, or `None` where it is one looked up on every call
    /// and `generation` has moved on.
    fn get(&self, generation: u32) -> Option<Resolved> {
        let resolved = self.resolved.get()?;
        if resolved.kept_until_routines_change() && self.generation.get() != generation {
            return None;
        }
        Some(resolved)
    }

    /// Keeps `resolved` under `generation`, with `hold` on its program.
    fn set(&self, resolved: Resolved, generation: u32, hold: Option<SiteHold>) -> Repin {
        let mut repin = Repin::to(self.pinned(), resolved.copy());
        if hold.is_some() || self.held.get().is_some() {
            let release = self.held.replace(hold);
            if release != hold {
                repin.program = Some(ProgramRepin { release, hold });
            }
        }
        self.resolved.set(Some(resolved));
        self.generation.set(generation);
        repin
    }
}

/// One [`Op::Send`]'s message name, and the method the site last resolved
/// it to.
struct SendSite {
    name: Arc<[u8]>,
    memo: Cell<Option<crate::dispatch::SendMemo>>,
}

/// One chunk's resolution table: a slot per call op -- [`Op::CallNamed`] and
/// [`Op::CallArgs`] alike -- indexed by that op's own `site` field, and the
/// send site each [`Op::Send`]'s `site` names.
struct Calls {
    /// One slot per call op, or **empty** when [`CALL_SITE_CACHE`] is off.
    slots: Vec<CallSite>,
    sends: Vec<SendSite>,
    /// One memo per `.NAME` read, indexed by its [`Op::Load`]'s `at`.
    environments: Vec<Cell<Option<crate::environment::EnvMemo>>>,
    /// How many call ops have taken a slot, kept separately from `slots.len()`
    /// so that the indices the ops carry are the same whether or not the table
    /// exists -- `HintLayout::len`'s own reason, so that a golden op stream reads
    /// identically under either setting.
    #[cfg(test)]
    next: usize,
}

/// Indices and send spellings fixed when the chunk is compiled. In
/// particular no resolution or reference into an interpreter lives here.
#[derive(Default)]
struct CallLayout {
    /// Sparse, in site order. Only immediate handles can cross interpreters.
    folded: Vec<FoldedCall>,
    send_names: Vec<Arc<[u8]>>,
    environments: usize,
    next: usize,
}

struct FoldedCall {
    site: u16,
    target: crate::builtin::BuiltinTarget,
    answer: FoldedValue,
}

enum FoldedValue {
    Text(CarriedText),
    Length(u32),
}

impl Chunk {
    /// The spelling alone is not a resolution. Recheck the actual target
    /// after the ordinary generation check, even on a warm site.
    fn folded_call(&self, site: u16, target: crate::builtin::BuiltinTarget) -> Option<ObjRef> {
        let entries = &self.call_layout.folded;
        let at = entries
            .binary_search_by_key(&site, |entry| entry.site)
            .ok()?;
        let entry = &entries[at];
        if entry.target != target {
            return None;
        }
        match entry.answer {
            FoldedValue::Text(value) => Some(value.object()),
            FoldedValue::Length(len) => ObjRef::small_int(i64::from(len)),
        }
    }
}

impl CallLayout {
    fn new() -> Self {
        Self::default()
    }
    fn reserve_send(&mut self, name: &[u8]) -> u32 {
        let at = u32::try_from(self.send_names.len()).unwrap_or(u32::MAX);
        self.send_names.push(Arc::from(name));
        at
    }
    fn reserve_environment(&mut self) -> PlanSlot {
        let at = PlanSlot::of(self.environments);
        if at != PlanSlot::UNRESOLVED {
            self.environments += 1;
        }
        at
    }
    fn reserve(&mut self) -> u16 {
        let at = self.next;
        self.next += 1;
        u16::try_from(at).unwrap_or(UNCACHED_CALL)
    }
}

impl Calls {
    fn from_layout(layout: &CallLayout) -> Self {
        let slots = if CALL_SITE_CACHE {
            std::iter::repeat_with(CallSite::new)
                .take(layout.next.min(usize::from(UNCACHED_CALL)))
                .collect()
        } else {
            Vec::new()
        };
        let sends = layout
            .send_names
            .iter()
            .map(|name| SendSite {
                name: Arc::clone(name),
                memo: Cell::new(None),
            })
            .collect();
        Self {
            slots,
            sends,
            environments: vec![Cell::new(None); layout.environments],
            #[cfg(test)]
            next: layout.next,
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.next
    }

    /// What site `at` resolved to last time, or `None` for a site that has not
    /// resolved yet or has no slot at all -- which is what makes
    /// [`CALL_SITE_CACHE`] off behave as no table rather than as a table that
    /// answers wrongly.
    fn resolved(&self, at: u16, generation: u32) -> Option<Resolved> {
        self.slots
            .get(usize::cast_from(at))
            .and_then(|slot| slot.get(generation))
    }

    /// Records what site `at` resolved to, under `generation`.
    ///
    /// **A miss is never kept.** `Resolved::Unresolved` is the answer for a
    /// name nothing has yet, and a file the search would find next time must
    /// not be masked by this table -- the same reason a raising resolution
    /// was never cached.
    fn remember(
        &self,
        at: u16,
        resolved: Resolved,
        generation: u32,
        hold: Option<SiteHold>,
    ) -> Repin {
        if matches!(resolved, Resolved::Unresolved) {
            return Repin::NONE;
        }
        match self.slots.get(usize::cast_from(at)) {
            Some(slot) => slot.set(resolved, generation, hold),
            None => Repin::NONE,
        }
    }
}

/// One body's compiled instruction stream, cached on `Interp` under its
/// `Plan`'s `BodyKey` **and the [`ChunkTrace`] it was compiled under**
/// (`Interp::chunk_for`, in `plan.rs`).
/// A clause's source line and its nesting indent, both fixed by the source
/// text and so decided once, where the chunk is compiled.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct ClausePosition {
    /// `Plan::lines`' own entry: the source line the clause starts on.
    pub(crate) line: u32,
    /// `Plan::indents`' own entry: the nesting indent **before**
    /// `Activity::activation_indent` is added,
    /// which is what `Interp::printed_indent` adds to it.
    pub(crate) indent: u32,
}

/// What [`Chunk::opening_at`] answers for one clause.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct ClauseOpening {
    /// The clause's line and indent, meaningful only where `tabled`.
    pub(crate) position: ClausePosition,
    /// Whether `position` holds the clause's own answer. **False for every
    /// clause of a body whose plan cannot supply every entry** -- a body
    /// planned without source has no line table, and a clause line or indent
    /// too wide for a `u32` has no entry either -- and then the driver reads
    /// the tables as it always did, so this is a shortcut and never the only
    /// route to an answer.
    pub(crate) tabled: bool,
    /// The register top when the clause opens: every register at or above it
    /// is dead there, because the allocator is a stack and what an enclosing
    /// construct keeps live across its clauses (a loop header's values, a
    /// `SELECT CASE` value) sits below it. The driver clears them as the
    /// clause opens, so that no value a finished clause computed stays rooted
    /// by its register.
    pub(crate) register_top: u16,
}

/// Where a loop's header test sits in the stream: its [`Op::LoopTest`], and
/// the body's first op, past the test's region.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoopTestOps {
    pub(crate) test: u32,
    pub(crate) body: u32,
}

/// Where a loop's `WHILE` or `UNTIL` condition sits in
/// [`crate::ir::ChunkCode::conditions`]: the ops of `[start, end)` leave its value in
/// register `dst`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ConditionOps {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) dst: u16,
}

/// Where a value region sits in [`Chunk`]'s ops: the expression slot rooted
/// at `root` compiled to the ops of `[start, end)`, past the body's last op,
/// whose last op is an [`Op::Answer`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ValueRegion {
    pub(crate) root: ExprId,
    pub(crate) start: u32,
    pub(crate) end: u32,
}

pub(crate) struct ChunkCode {
    /// The trace setting this stream's ops were emitted for, which is half of
    /// the key it is cached under and the thing the driver compares the
    /// setting in force against.
    trace: ChunkTrace,
    /// Whether `trace_flow` settled each clause's setting at compile time and
    /// left out the echoes it found would not print (`compile`), rather than
    /// keeping every echo behind its run-time gate (`compile_unsettled`).
    settled: bool,
    /// Width of the pass counters indexed by repeating loop header, zero
    /// when no instruction has a pass boundary.
    #[cfg(feature = "jit")]
    loop_slots: usize,
    /// One entry per instruction, in instruction order: every instruction
    /// compiles, so an instruction no specialised op covers still gets one.
    ops: valid::ValidOps,
    /// Instruction index -> **the op control resumes at** when it arrives at
    /// that instruction. One entry per instruction, in order, plus one final
    /// entry at `ops.len()`: the driver's absorption guard is inclusive,
    /// so a construct's resume point can be one past its last instruction,
    /// and a map that stopped at `len - 1` would panic there instead of
    /// failing loudly at compile.
    op_of: Vec<u32>,
    /// The register allocator's high-water mark (the plan's Decisions
    /// section: "the chunk records its high-water mark").
    /// The driver reserves this many registers before running a
    /// chunk and truncates them away on the way out, for the chunk an
    /// `INTERPRET` compiles too.
    pub(crate) registers: u16,
    /// Instruction index -> what the driver reads as that clause opens, one
    /// entry per instruction in instruction order. One table rather than one
    /// per field, so opening a clause pays for one bounds check and one base
    /// pointer.
    openings: Box<[ClauseOpening]>,
    /// Initial plain-clause classification, copied into each runtime chunk.
    plain_initial: Box<[drive::plain::Plain]>,
    /// The literal values [`Op::Const`] loads, **one entry per distinct
    /// literal** rather than one per occurrence.
    consts: Vec<Box<[u8]>>,
    /// Width of the per-interpreter constant-symbol memo table.
    symbol_slots: usize,
    /// What `trace_flow::analyse` answered for each instruction, kept only
    /// where `debug_assert` is compiled in: the driver checks a `Known`
    /// answer against the setting actually in force at that clause, which is
    /// what makes the analysis checked rather than argued.
    #[cfg(debug_assertions)]
    settings: Box<[trace_flow::Setting]>,
    /// Layout of the independent runtime hints and resolution tables.
    hint_layout: HintLayout,
    call_layout: CallLayout,
    /// **The `WHILE`/`UNTIL` conditions, outside the stream.** A loop's
    /// condition is evaluated inside its header's own clause, which the flat
    /// loop opens and closes around it, so it is not a region the driver
    /// walks: `Interp::run_condition` runs these ops for it. Value ops only
    /// -- loads, constants and operators -- and no trace op, so a condition
    /// is run from here only while `TRACE` shows no intermediates.
    conditions: valid::ValidOps,
    /// Instruction index -> the range of [`crate::ir::ChunkCode::conditions`] its loop's
    /// condition compiled to, for a `DO`/`LOOP` whose condition did.
    condition_of: Box<[Option<ConditionOps>]>,
    /// Instruction index -> the header test region of a `DO`/`LOOP` whose
    /// condition calls or sends, which [`crate::ir::ChunkCode::conditions`] cannot hold
    /// because a call op parks the region it is in.
    loop_test_of: Box<[Option<LoopTestOps>]>,
    /// The blocks with CATCH clauses, which [`Op::GuardEnter`] indexes.
    /// `None` for the chunk of a body that has none, which is nearly every
    /// one. The slice is boxed again so that the field is one word, as the
    /// `jit` field is boxed: a boxed slice is two, a pointer and a length.
    guards: GuardTable,
    /// **The value regions, sorted by root.** An expression a step function
    /// evaluates in the middle of its work -- a loop condition its test
    /// region does not take, an `ADDRESS` command's `WITH` redirection --
    /// compiles to a region of its own after the body's last op, where no op
    /// of the body jumps or falls through, and the step function runs it by
    /// the slot's root ([`Chunk::value_region`]). Boxed twice, as
    /// [`crate::ir::ChunkCode::guards`] is, so that the field is one word.
    value_regions: ValueRegions,
}

/// One interpreter's execution state, over immutable, validated code. Only
/// this wrapper may contain GC roots, quickening hints, cached resolutions,
/// holds on loaded programs, or JIT code.
pub(crate) struct Chunk {
    code: Arc<ChunkCode>,
    /// The value each entry of [`crate::ir::ChunkCode::consts`] was interned to, or
    /// [`ObjRef::NIL`] for one not built yet.
    interned: Vec<Cell<ObjRef>>,
    /// The same for [`Op::LoadConstant`], indexed by the constant symbol's own
    /// `SymbolId` rather than by a slot `compile` assigned.
    interned_symbols: Vec<Cell<ObjRef>>,
    plain: Box<[Cell<drive::plain::Plain>]>,
    hints: Hints,
    calls: Calls,
    /// Present only for chunks with pass boundaries. The box keeps the
    /// field one word wide in the driver's hot loop.
    #[cfg(feature = "jit")]
    pub(crate) jit: Option<Box<drive::jit_host::Loops>>,
}

impl std::ops::Deref for Chunk {
    type Target = ChunkCode;

    #[inline(always)]
    fn deref(&self) -> &ChunkCode {
        &self.code
    }
}

impl ChunkCode {
    /// Cache-retained allocation estimate, bounding even a large derived
    /// table from a small source. Runtime memo state is deliberately absent.
    pub(crate) fn cache_bytes(&self) -> usize {
        let mut bytes = size_of::<Self>()
            + self.ops.cache_bytes()
            + self.conditions.cache_bytes()
            + self.op_of.capacity() * size_of::<u32>()
            + self.openings.len() * size_of::<ClauseOpening>()
            + self.plain_initial.len() * size_of::<drive::plain::Plain>()
            + self.consts.capacity() * size_of::<Box<[u8]>>()
            + self.condition_of.len() * size_of::<Option<ConditionOps>>()
            + self.loop_test_of.len() * size_of::<Option<LoopTestOps>>()
            + self.call_layout.folded.capacity() * size_of::<FoldedCall>()
            + self.call_layout.send_names.capacity() * size_of::<Arc<[u8]>>();
        bytes += self.consts.iter().map(|name| name.len()).sum::<usize>();
        bytes += self
            .call_layout
            .send_names
            .iter()
            .map(|name| name.len() + 2 * size_of::<usize>())
            .sum::<usize>();
        if let Some(guards) = &self.guards {
            bytes += size_of::<Box<[Arc<drive::GuardInfo>]>>()
                + guards.len() * size_of::<Arc<drive::GuardInfo>>();
            for guard in guards.iter() {
                bytes += guard.cache_bytes();
            }
        }
        if let Some(regions) = &self.value_regions {
            bytes += size_of::<Box<[ValueRegion]>>() + regions.len() * size_of::<ValueRegion>();
        }
        #[cfg(debug_assertions)]
        {
            bytes += self.settings.len() * size_of::<trace_flow::Setting>();
        }
        bytes
    }
}

/// [`Chunk::value_regions`]' type, one word wide.
type ValueRegions = Option<Box<Box<[ValueRegion]>>>;

const _: () = assert!(size_of::<ValueRegions>() == size_of::<usize>());

/// [`crate::ir::ChunkCode::guards`]' type, one word wide.
type GuardTable = Option<Box<Box<[Arc<drive::GuardInfo>]>>>;

const _: () = assert!(size_of::<GuardTable>() == size_of::<usize>());

impl Chunk {
    pub(crate) fn from_code(code: Arc<ChunkCode>) -> Chunk {
        let plain = code.plain_initial.iter().copied().map(Cell::new).collect();
        Chunk {
            interned: vec![Cell::new(ObjRef::NIL); code.consts.len()],
            interned_symbols: vec![Cell::new(ObjRef::NIL); code.symbol_slots],
            plain,
            hints: Hints::from_layout(&code.hint_layout),
            calls: Calls::from_layout(&code.call_layout),
            #[cfg(feature = "jit")]
            jit: (code.loop_slots != 0)
                .then(|| Box::new(drive::jit_host::Loops::new(code.loop_slots))),
            code,
        }
    }

    pub(crate) fn immutable_code(&self) -> Arc<ChunkCode> {
        Arc::clone(&self.code)
    }

    /// The length of each body-wide table: the constants, the arithmetic
    /// hints, the send sites, the call sites and the `.NAME` memos.
    #[cfg(test)]
    pub(crate) fn table_lengths(&self) -> [usize; 5] {
        [
            self.consts.len(),
            self.hints.len(),
            self.calls.sends.len(),
            self.calls.len(),
            self.calls.environments.len(),
        ]
    }

    /// The op instruction `index` starts at, or `None` when the map is
    /// shorter than the body it belongs to.
    fn op_at(&self, index: usize) -> Option<u32> {
        self.op_of.get(index).copied()
    }

    /// Whether the clause at instruction `index` can be part of a run of plain
    /// clauses (`drive/plain.rs`).
    #[inline(always)]
    fn plain_at(&self, index: usize) -> drive::plain::Plain {
        self.plain
            .get(index)
            .map_or(drive::plain::Plain::No, Cell::get)
    }

    /// Sets what [`Chunk::plain_at`] answers.
    fn set_plain(&self, index: usize, plain: drive::plain::Plain) {
        if let Some(slot) = self.plain.get(index) {
            slot.set(plain);
        }
    }

    /// The clause at instruction index `index`'s own [`ClauseOpening`], or,
    /// for an index past the table, an untabled one whose register top is
    /// the whole file, which clears nothing.
    #[inline(always)]
    pub(crate) fn opening_at(&self, index: usize) -> ClauseOpening {
        match self.openings.get(index) {
            Some(opening) => *opening,
            None => ClauseOpening {
                position: ClausePosition { line: 0, indent: 0 },
                tabled: false,
                register_top: self.registers,
            },
        }
    }

    /// The ops of `[0, stop)`, or `None` when this stream is shorter than
    /// that. A counter guarded against the answer's own length is in range
    /// without a second check per op.
    #[inline]
    fn ops_upto(&self, stop: u32) -> Option<&[Op]> {
        self.ops.get(..usize::cast_from(stop))
    }

    /// The ops of `[at, end)`, or `None` when that is not a range of this
    /// stream.
    /// The index of the op after `op`, which is one of this chunk's own.
    pub(crate) fn op_after(&self, op: &Op) -> u32 {
        let offset =
            (std::ptr::from_ref(op).addr() - self.ops.as_ptr().addr()) / std::mem::size_of::<Op>();
        debug_assert!(
            std::ptr::eq(&self.ops[offset], op),
            "an op outside the chunk it was found in"
        );
        u32::try_from(offset).expect("a position in a stream op_index holds to u32") + 1
    }

    fn ops_in(&self, at: u32, end: u32) -> Option<&[Op]> {
        self.ops.get(usize::cast_from(at)..usize::cast_from(end))
    }

    /// The guard [`Op::GuardEnter`] entry `guard` opens.
    pub(crate) fn guard(&self, guard: u32) -> Option<&Arc<drive::GuardInfo>> {
        self.guards.as_deref()?.get(usize::cast_from(guard))
    }

    /// The ops `[start, end)` of the value region of the slot rooted at
    /// `root`, or `None` where the compiler built none for it.
    pub(crate) fn value_region(&self, root: ExprId) -> Option<(u32, u32)> {
        #[cfg(test)]
        if counters::value_regions_forgotten() {
            return None;
        }
        let regions = self.value_regions.as_deref()?;
        let at = regions
            .binary_search_by_key(&root.index(), |region| region.root.index())
            .ok()?;
        let region = regions[at];
        Some((region.start, region.end))
    }

    /// Every value region, in root order.
    pub(crate) fn value_regions(&self) -> &[ValueRegion] {
        self.value_regions
            .as_deref()
            .map_or(&[], |regions| &regions[..])
    }

    /// The compiled condition of the loop at instruction `index`, if it
    /// compiled to [`crate::ir::ChunkCode::conditions`].
    pub(crate) fn condition_at(&self, index: usize) -> Option<ConditionOps> {
        self.condition_of.get(index).copied().flatten()
    }

    /// The header test region of the loop at instruction `index`, if its
    /// condition compiled into the stream.
    pub(crate) fn loop_test_at(&self, index: usize) -> Option<LoopTestOps> {
        self.loop_test_of.get(index).copied().flatten()
    }

    /// The ops of `condition`, or `None` when its range is not one of
    /// [`crate::ir::ChunkCode::conditions`].
    #[inline]
    pub(crate) fn condition_ops(&self, condition: ConditionOps) -> Option<&[Op]> {
        self.conditions
            .get(usize::cast_from(condition.start)..usize::cast_from(condition.end))
    }

    /// The setting this chunk's trace ops were emitted for.
    fn trace(&self) -> ChunkTrace {
        self.trace
    }

    /// Whether this stream was compiled with each clause's setting settled
    /// ([`Chunk::settled`]).
    pub(crate) fn settled(&self) -> bool {
        self.settled
    }

    /// What the analysis answered for instruction `index`.
    #[cfg(debug_assertions)]
    fn setting_at(&self, index: usize) -> Option<trace_flow::Setting> {
        self.settings.get(index).copied()
    }

    /// The bytes of constant `at`, or `None` when the index is outside the
    /// table this chunk was compiled with.
    fn konst(&self, at: u32) -> Option<&[u8]> {
        self.consts
            .get(usize::cast_from(at))
            .map(|bytes| &bytes[..])
    }

    /// The value constant `at` was interned to, or [`ObjRef::NIL`] when it has
    /// not been built yet or the index names no entry.
    fn interned_konst(&self, at: u32) -> ObjRef {
        match self.interned.get(usize::cast_from(at)) {
            Some(cell) => cell.get(),
            None => ObjRef::NIL,
        }
    }

    /// Records what constant `at` was interned to.
    fn remember_konst(&self, at: u32, value: ObjRef) {
        if let Some(cell) = self.interned.get(usize::cast_from(at)) {
            cell.set(value);
        }
    }

    /// The value constant symbol `symbol` was interned to, or [`ObjRef::NIL`]
    /// when it has not been built yet.
    fn interned_symbol(&self, symbol: SymbolId) -> ObjRef {
        match self.interned_symbols.get(symbol.index()) {
            Some(cell) => cell.get(),
            None => ObjRef::NIL,
        }
    }

    /// Records what constant symbol `symbol` was interned to.
    fn remember_symbol(&self, symbol: SymbolId, value: ObjRef) {
        if let Some(cell) = self.interned_symbols.get(symbol.index()) {
            cell.set(value);
        }
    }

    /// Every value this chunk interned, for the caller dropping it.
    pub(crate) fn interned_values(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.interned
            .iter()
            .chain(&self.interned_symbols)
            .map(Cell::get)
            .filter(|value| *value != ObjRef::NIL)
    }

    /// Whether `reg` is inside the frame `Interp::drive` reserves for this
    /// chunk.
    fn holds_register(&self, reg: u16) -> bool {
        reg < self.registers
    }

    /// Whether arithmetic site `at` is still worth trying the small-integer
    /// path for ([`Hints::tries_small_int`]).
    fn tries_small_int(&self, at: u32) -> bool {
        self.hints.tries_small_int(at)
    }

    /// Records that arithmetic site `at` has fallen through to the general
    /// path ([`Hints::saw_general`]).
    fn saw_general(&self, at: u32) {
        self.hints.saw_general(at);
    }

    /// What call site `at` resolved to last time ([`Calls::resolved`]).
    fn resolved_call(&self, at: u16, generation: u32) -> Option<Resolved> {
        self.calls.resolved(at, generation)
    }

    /// Records what call site `at` resolved to ([`Calls::remember`]).
    fn remember_call(
        &self,
        at: u16,
        resolved: Resolved,
        generation: u32,
        hold: Option<SiteHold>,
    ) -> Repin {
        self.calls.remember(at, resolved, generation, hold)
    }

    /// Every hold this chunk's call sites have, for the caller dropping it.
    pub(crate) fn site_holds(&self) -> impl Iterator<Item = SiteHold> + '_ {
        self.calls.slots.iter().filter_map(|slot| slot.held.get())
    }

    /// Every `Routine` copy this chunk's call sites pin, for the caller
    /// dropping it.
    pub(crate) fn pinned_copies(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.calls
            .slots
            .iter()
            .map(CallSite::pinned)
            .filter(|copy| *copy != ObjRef::NIL)
    }

    /// The message name send site `at` sends, or `None` for a site this
    /// chunk does not have.
    pub(crate) fn send_name(&self, at: u32) -> Option<&[u8]> {
        self.calls
            .sends
            .get(usize::cast_from(at))
            .map(|site| &site.name[..])
    }

    /// Send site `at`'s message name and the memo of its last resolution.
    pub(crate) fn send_site(
        &self,
        at: u32,
    ) -> Option<(&[u8], &Cell<Option<crate::dispatch::SendMemo>>)> {
        self.calls
            .sends
            .get(usize::cast_from(at))
            .map(|site| (&site.name[..], &site.memo))
    }

    /// The memo of `.NAME` read site `at`, or `None` for a site this chunk
    /// does not have.
    pub(crate) fn environment_site(
        &self,
        at: usize,
    ) -> Option<&Cell<Option<crate::environment::EnvMemo>>> {
        self.calls.environments.get(at)
    }

    /// Call site `at`, lent to a call that resolves after its arguments.
    pub(crate) fn call_site_slot(&self, at: u16) -> CallSiteSlot<'_> {
        CallSiteSlot { chunk: self, at }
    }
}

/// One chunk's call site, lent to a call that settles its resolution once its
/// arguments have run.
#[derive(Clone, Copy)]
pub(crate) struct CallSiteSlot<'a> {
    chunk: &'a Chunk,
    at: u16,
}

impl CallSiteSlot<'_> {
    /// Records `resolved` at the site, under `generation`, with `hold`.
    pub(crate) fn remember(
        self,
        resolved: Resolved,
        generation: u32,
        hold: Option<SiteHold>,
    ) -> Repin {
        self.chunk
            .remember_call(self.at, resolved, generation, hold)
    }
}

impl<'a> CallSiteSlot<'a> {
    /// The chunk the site is in.
    pub(crate) fn chunk(self) -> &'a Chunk {
        self.chunk
    }
}

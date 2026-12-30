//! The instruction loop: `Flow`, `step`, and the two functions that run it.

mod assignment;
mod use_args;

use crate::activation::{
    Activation, AutoExpose, CallType, Entry, ExtraNames, InstanceVar, ReplyState, TraceEntry, Trap,
    TrappedCondition, body_of,
};
use crate::activity::Opening;
use crate::builtin;
use crate::clause::{ClauseEntry, ClauseOutcome, ClauseValue, HandlerExit};
use crate::error::{FailureSite, FailureSites, Raised, Search};
use crate::plan::{BodyKey, CompoundName, Package, TailPiece};
use crate::scheduler::ExecOutcome;
use crate::stream_table::StreamEntry;
use crate::trace::{
    Announced, is_whole_number, raised_invalid_trace_letter, raised_numeric_trace_interactive_only,
};
use crate::value::{exact_small_int, within_digits};
use crate::{
    ActiveCondition, CallContext, Code, Failure, InstalledRoutine, Interp, Loud, Novalue,
    PendingTrap, VarHome,
};
use correxxt_cast::CastFrom;
use correxxt_core::{
    BehaviourId, Body, Decoded, FrameId, ObjRef, RegFrame, ScopePools, SlotFrame, VarRefHome,
};
use correxxt_num::{ArithError, CompareOp, Form, Number, SettingsError, compare_decoded};
use correxxt_parse::{
    CodeBody, ConditionTrap, DirectiveKind, ExprRef, Forward, Fragment, Guard, Instruction,
    InstructionKind, Loop, LoopConditional, LoopKind, NodeKind, NumericSetting, ProgramSource,
    Raise, SymbolId, Trace, Use, UseTarget, VariableRef,
};
use std::borrow::Cow;
use std::rc::Rc;

// Each clause's static nesting indent, and the printed indent built on it.
mod indent;
pub(crate) use indent::{all_indents, static_indent};

// The `Raised` constructors for the conditions the instruction loop raises.
pub(crate) mod raised;
use raised::{
    names_no_error, raised_available_not_logical, raised_digit_led, raised_dot_led,
    raised_for_count_not_whole, raised_guard_not_logical, raised_iterate_no_loop,
    raised_iterate_no_match, raised_iterate_wrong_kind, raised_leave_no_loop,
    raised_leave_no_match, raised_naming_the_operand, raised_repetition_count_not_whole,
    raised_select_no_when, raised_symbol_expected, raised_until_not_logical,
    raised_when_case_not_logical, raised_while_not_logical, throw_syntax_condition,
};
pub(crate) use raised::{
    raised_for_code, raised_from_settings, raised_if_not_logical, raised_when_not_logical,
};

// `SELECT`'s own clauses, and where `IF`, `WHEN` and `SELECT` send control.
mod select;
pub(crate) use select::{
    Absorbed, SelectEscape, SelectResume, absorb, block_body_end, first_handler, if_targets,
    otherwise_range, otherwise_resume, select_escape, select_parts, when_resume, when_targets,
};

// `INTERPRET` fragments, `DROP`, and the interactive debug pause.
pub(crate) mod interpret;
pub(crate) use interpret::Text;

// `ADDRESS`, `NUMERIC` and `TRACE`, and the `>I>`/`<I<` invocation lines.
mod settings;

// Condition traps and their delivery, `RAISE`, and `SIGNAL`.
mod condition;
pub(crate) use condition::{CatchOpening, RaiseLayout, RaisePart, TrapInForce, trap_in_force};

// `CALL` and function calls: resolving the name, running the arguments, entering the callee.
mod call;
pub(crate) use call::{
    Begun, CallTail, InternalName, MAX_ACTIVATION_DEPTH, SiteCall, SiteKeep, Started,
};
#[cfg(test)]
use call::{Entered, entered_receiver};

// `DO`/`LOOP`: the header, each kind of repetition, and the flat-loop path the op driver takes.
mod loops;
#[cfg(feature = "jit")]
pub(crate) use loops::QuickKind;
#[cfg(feature = "jit")]
pub(crate) use loops::QuickTest;
#[cfg(test)]
use loops::numeric_less;
pub(crate) use loops::{
    EscapePause, FlatLoop, FlatStart, FlatStep, HeaderRole, LoopHeaderValues, TestOpen,
    loop_header_plan, loop_header_slot,
};

/// A `FORWARD` with its options evaluated and checked, whose send the driver
/// begins: entering the target's Rexx body on its own level where it can, so
/// that a park in that body is not pinned under the forwarding clause.
pub(crate) struct ForwardSend {
    pub(crate) target: ObjRef,
    pub(crate) message: Rc<[u8]>,
    pub(crate) start_scope: Option<ObjRef>,
    /// Where the arguments start on the activity's value buffer.
    pub(crate) mark: usize,
    pub(crate) continue_: bool,
    /// The clause's value indent, which the `>>>` line of a `CONTINUE`'s
    /// result is traced at.
    pub(crate) indent: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ForwardPart {
    Method,
    To,
    Message,
    Class,
    Arguments,
}

/// Scalar options in evaluation order. The index also addresses the option
/// expression in the instruction; `ARRAY` items follow these four slots.
pub(crate) fn forward_option_parts<'a>(
    body: &'a CodeBody,
    forward: &'a Forward,
) -> [(ForwardPart, Option<ExprRef<'a>>); 4] {
    [
        (ForwardPart::To, forward.to.as_ref().map(|e| body.expr(*e))),
        (
            ForwardPart::Message,
            forward.message.as_ref().map(|e| body.expr(*e)),
        ),
        (
            ForwardPart::Class,
            forward.class.as_ref().map(|e| body.expr(*e)),
        ),
        (
            ForwardPart::Arguments,
            forward.arguments.as_ref().map(|e| body.expr(*e)),
        ),
    ]
}

/// The option parts a compiled `FORWARD` takes registers for ahead of its
/// `ARRAY` items: an `ARRAY` of more items than `u16::MAX` less these is a
/// width of the clause.
pub(crate) const FORWARD_ARRAY_SLOT: u32 = 4;

/// Where control goes after one instruction (the design's "Control flow").
pub(crate) enum Flow {
    Next,
    /// `If`/`Select` each resolve to one `Goto` that
    /// skips straight to their construct's true resume point, and
    /// the driver's own loop applies one whenever a nested
    /// construct's target lands inside its range.
    Goto(usize),
    Exit(Option<ObjRef>),
    /// `RETURN`, with the expression's value or `None` for the bare form.
    Return(Option<ObjRef>),
    /// `LEAVE`, bare (`None`) or by name, with where the instruction itself
    /// sits (see `LeaveOrigin`).
    Leave(Option<SymbolId>, LeaveOrigin),
    /// `ITERATE`, bare or by name. See `Leave`'s own doc comment; the two
    /// variants are handled by nearly identical logic in `Do`/`Select`'s own
    /// arms, differing only in which of the asymmetries applies (`Select` never
    /// consumes a bare `Iterate` at all, and a named one that matches its own
    /// label but is not a loop is 28.5, not simply "not mine, keep looking").
    Iterate(Option<SymbolId>, LeaveOrigin),
    /// `SIGNAL label` and `SIGNAL VALUE`, once the target resolves to an
    /// instruction index.
    Signal(usize),
}

/// How one activation finished, which is not the same question as what value
/// it produced.
pub(crate) enum Ended {
    /// `RETURN`: the caller resumes at its next clause, with this value in
    /// `RESULT`.
    Returned(Option<ObjRef>),
    /// `EXIT`, **or the body running out of instructions.** The whole program
    /// stops. Falling off the end belongs here rather than with `Returned`
    /// and that is measured, not assumed: a callee whose label is the last
    /// thing in the file ends the program -- `trace r` / `call sub` / `say
    /// 'after'` / `exit` / `sub:` / `hh = 1` echoes the callee's clauses, then
    /// stops at rc 0 with `after` neither printed nor echoed.
    Exited(Option<ObjRef>),
}

impl Ended {
    /// The value, whichever way the activation finished -- what the *top*
    /// level wants, where the distinction carries no information.
    pub(crate) fn value(self) -> Option<ObjRef> {
        match self {
            Ended::Returned(value) | Ended::Exited(value) => value,
        }
    }

    /// [`Ended::value`] without consuming it.
    pub(crate) fn value_ref(&self) -> Option<ObjRef> {
        match self {
            Ended::Returned(value) | Ended::Exited(value) => *value,
        }
    }
}

/// A stepped clause that is open: [`Interp::enter_stepped_clause`] makes one
/// and [`Interp::leave_stepped_clause`] spends it.
#[must_use]
pub(crate) struct SteppedClause {
    /// The clause boundary this entry opened.
    entry: ClauseEntry,
    /// The GC temps frame the clause's own work pushes into.
    frame: FrameId,
    /// `ActivityRoots::temps_len` as the clause was opened.
    temps_at_entry: usize,
}

/// What a called name resolved to: a label or a builtin before the arguments
/// run, anything else after them.
#[derive(Clone, Copy)]
pub(crate) enum Resolved {
    /// A label in the *running activation's* body, at this instruction index.
    Label(usize),
    /// A builtin function name, and **which** builtin -- a row index, not a
    /// copy of the row, so nothing here can drift from the arity check and
    /// the code that live on that row together.
    Builtin(crate::builtin::BuiltinTarget),
    /// A `::ROUTINE` this program installed. `InstalledRoutine::directive` is
    /// the same integer `Activation::body` and `BodyKey::directive` carry.
    Routine(InstalledRoutine),
    /// A routine of the `REXX` or `REXXUTIL` package that this crate has a
    /// body for. Like a builtin it runs no activation; unlike one it is not in
    /// the builtin table, which is why its argument errors are
    /// the native-routine family.
    Internal(&'static crate::internal_routines::InternalRoutine),
    /// A routine a loaded library exports, as the index of its
    /// `Interp::package_routines` slot. Like [`Resolved::Internal`] it runs
    /// no activation.
    LibraryRoutine(usize),
    /// A library routine a `::REQUIRES ... LIBRARY` merged into the running
    /// package's own lookup, as its `Interp::library_codes` row: found where a
    /// `::ROUTINE` is, before the security manager is asked, and run under the
    /// name as the call wrote it. The object is the `Routine` the lookup found
    /// where it is not the one standing for the row, a copy a program added,
    /// and `.nil` where it is: an `Option` would widen every `Resolved`.
    MergedLibraryRoutine(usize, ObjRef),
    /// An internal package routine a `::REQUIRES ... LIBRARY` merged into the
    /// running package's own lookup, found and run as
    /// [`Resolved::MergedLibraryRoutine`] is, with the `Routine` the lookup
    /// found where it is not the one standing for the row and `.nil` where it
    /// is.
    MergedInternal(&'static crate::internal_routines::InternalRoutine, ObjRef),
    /// An external Rexx file the search found for this name, entered the way
    /// the command line's program is: a whole program with its own directives
    /// and its own `ProgramId`.
    ///
    /// **It carries no path**, and the consumer searches again to recover it.
    /// A `Resolved` is kept per call site in a `Cell`, so it has to be
    /// `Copy`, and the resolver is `&self` and can neither intern a path nor
    /// hand out an index. The second search is stats only, against a call that
    /// re-reads and re-parses the file anyway.
    External,
    /// A macro the service's macrospace holds under this name, searched before the internal
    /// packages' routines or after the external file search as its position says. Its image is
    /// fetched again where it is entered.
    Macro,
    /// A classic function handler registered under this name (`RxFuncAdd`,
    /// `RexxRegisterFunctionDll`/`RexxRegisterFunctionExe`), found in `Interp::classic_functions` where it is entered.
    Registered,
    /// Nothing answers this name. **Not an error here**: the security
    /// manager's `CALL` checkpoint runs before 43.1 is reported, and it needs
    /// the arguments. The raise happens where
    /// the checkpoint declines.
    Unresolved,
}

impl Resolved {
    /// Whether a call site keeps this resolution only until
    /// `Interp::routine_generation` moves, rather than for as long as the
    /// site's compiled body lives.
    ///
    /// A routine is handed back to the instruction from the external-call
    /// search's second step alone, so a `::ROUTINE` or an imported routine
    /// stays at the instruction, a label and a builtin are fixed when the
    /// clause resolves, and everything later in the search (the REXX package's
    /// routines, a registered library routine, an external file) is looked up
    /// again on every call. Those are the ones answered here, used again only
    /// while the generation has not moved; it is one counter for the
    /// interpreter, so a routine-table write in any package or any library
    /// registering routines drops all of them.
    pub(crate) fn kept_until_routines_change(self) -> bool {
        matches!(
            self,
            Resolved::Internal(_)
                | Resolved::LibraryRoutine(_)
                | Resolved::External
                | Resolved::Macro
                | Resolved::Registered
        )
    }

    /// The `Routine` copy this resolution names, or `.nil`.
    pub(crate) fn copy(self) -> ObjRef {
        match self {
            Resolved::MergedLibraryRoutine(_, copy) | Resolved::MergedInternal(_, copy) => copy,
            _ => ObjRef::NIL,
        }
    }
}

/// How a call site's pins changed when it remembered a resolution: the copy
/// it no longer holds and the one it holds now, each `.nil` for none, and the
/// change in the program it holds.
/// [`Interp::repin`] applies it.
#[must_use]
#[derive(Clone, Copy)]
pub(crate) struct Repin {
    pub(crate) unpin: ObjRef,
    pub(crate) pin: ObjRef,
    pub(crate) program: Option<ProgramRepin>,
}

/// How the program a call site holds changed: the hold it drops and the one
/// it takes.
#[derive(Clone, Copy)]
pub(crate) struct ProgramRepin {
    pub(crate) release: Option<SiteHold>,
    pub(crate) hold: Option<SiteHold>,
}

/// A call site's hold on the program of the `::ROUTINE` it keeps: `holder`,
/// the program of the activation the site runs in, holds `program`'s package
/// in its own ([`Interp::hold_site_program`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SiteHold {
    pub(crate) holder: crate::plan::ProgramId,
    pub(crate) program: crate::plan::ProgramId,
}

impl Repin {
    /// No change.
    pub(crate) const NONE: Repin = Repin {
        unpin: ObjRef::NIL,
        pin: ObjRef::NIL,
        program: None,
    };

    /// The change from holding the copy `held` to holding `pin`.
    pub(crate) fn to(held: ObjRef, pin: ObjRef) -> Repin {
        if pin == held {
            return Repin::NONE;
        }
        Repin {
            unpin: held,
            pin,
            program: None,
        }
    }
}

/// Where a `LEAVE`/`ITERATE` instruction itself sits. A search that ends in
/// 28.1 to 28.5 reports this clause, at this indent, only after control has
/// unwound past every construct the search walked out through. The search
/// never leaves the instruction's own body or fragment, so the clause's line
/// and text are read there by `index` when a report needs them.
#[derive(Clone, Copy)]
pub(crate) struct LeaveOrigin {
    /// The instruction's own index, which `=` at the pause after an
    /// `ITERATE` runs again.
    index: u32,
    /// The clause's own indent, as `failure_indent` gives it where the
    /// instruction steps, captured there because no later point can read it
    /// back. The constructs the search is forwarded past leave it unchanged.
    indent: u32,
}

impl LeaveOrigin {
    /// The instruction's own index.
    pub(crate) fn index(self) -> usize {
        usize::cast_from(self.index)
    }
}

/// What [`Interp::condition_value`] should do with the value a condition
/// computed, beyond answering the caller's `bool` -- a caller-chosen variant
/// rather than a decision `condition_value` makes on its own, because the
/// same function serves
/// `IF`/`WHEN` (their own `>>>`) and `WHILE`/`UNTIL` (their own `>K>` instead,
/// never a bare `>>>` alongside it) and the two are genuinely different
/// behaviours, not two spellings of one.
pub(crate) enum ConditionTrace<'a> {
    /// `IF`/`WHEN`'s own `>>>`.
    Result(usize),
    /// `WHILE`/`UNTIL`'s own `>K>`, tagged `"WHILE"`/`"UNTIL"`.
    Keyword(usize, &'a str),
}

/// Which keyword ended the activation, for [`Interp::returned_value`].
#[derive(Clone, Copy)]
enum Conversion {
    /// An array answers itself.
    Array,
    /// The lines of the value's own text.
    Lines,
    /// The stem's assigned tails.
    Tails,
    /// `.nil`, which `FORWARD` reports as 98.946.
    Refused,
    /// [`Interp::request_array_value`]'s send.
    Requested,
}

/// Splits on the default separator:
/// a piece per line end, one `\r` dropped from a piece that ends in one, and
/// a trailing piece only where the text does not end at a separator.
fn makearray_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut pieces = Vec::new();
    let mut start = 0;
    while let Some(offset) = text[start..].iter().position(|byte| *byte == b'\n') {
        let separator = start + offset;
        let mut end = separator;
        if end > start && text[end - 1] == b'\r' {
            end -= 1;
        }
        pieces.push(&text[start..end]);
        start = separator + 1;
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

#[derive(Clone, Copy)]
pub(crate) enum ReturnKeyword {
    Return,
    Exit,
}

/// Which end of the queue a line lands on, for [`Interp::queue_evaluated`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueKeyword {
    Push,
    Queue,
}

/// The levels a failure has left on the activity, set aside by
/// [`Interp::write_holding_last`] and kept across a trace line's delivery.
#[derive(Clone)]
pub(crate) struct FailureLevels {
    site: Option<FailureSite>,
    sites: FailureSites,
    frame: Option<ObjRef>,
    frames: Vec<ObjRef>,
    origin: Option<(Package, Option<usize>)>,
    propagated: crate::activity::Propagated,
    reraised: bool,
    reraised_object: Option<ObjRef>,
    traceback_object: Option<ObjRef>,
    reraise_leaving: usize,
    propagate_absorb: usize,
    failed_sends: Vec<ObjRef>,
    /// The [`ThrownObjects`] of a thrown condition held by a native call,
    /// which belong to that condition and not to the activity
    /// (`r[instr.throw.information]`): a call that clears the condition
    /// drops them with it.
    thrown_objects: ThrownObjects,
}

/// The `DESCRIPTION`, `RC` and other entries
/// ([`crate::activity::Activity::pending_entries`]) a thrown condition was
/// thrown with, in that order.
pub(crate) type ThrownObjects = [Option<ObjRef>; 3];

impl FailureLevels {
    /// Puts the condition's thrown objects back on `activity` for the
    /// condition object built from them, where it was thrown with any.
    pub(crate) fn thrown_objects_pending(&self, activity: &mut crate::activity::Activity) {
        let [description, rc, entries] = self.thrown_objects;
        if self.thrown_objects.iter().any(Option::is_some) {
            activity.pending_description = description;
            activity.pending_rc = rc;
            activity.pending_entries = entries;
        }
    }

    /// The levels a condition object built from these lists: their sites
    /// and sealed frames, the innermost level with a package, and how the
    /// failure travelled.
    pub(crate) fn unwound(&self) -> crate::condition::Unwound<'_> {
        crate::condition::Unwound {
            sites: &self.sites,
            frames: self.frames.clone(),
            origin: self.origin,
            propagated: self.propagated.level,
            reraised: self.reraised,
        }
    }

    /// The condition object a level re-raised, which a condition object
    /// built from these levels is.
    pub(crate) fn reraised_object(&self) -> Option<ObjRef> {
        self.reraised_object
    }

    /// Hands the condition's own objects to these levels, which keep them
    /// for as long as the condition is held.
    pub(crate) fn hold_thrown_objects(&mut self, objects: ThrownObjects) {
        self.thrown_objects = objects;
    }

    /// The objects these levels name, for a holder's roots.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        out.extend(self.frame);
        out.extend(self.frames.iter().copied());
        out.extend(self.reraised_object);
        out.extend(self.traceback_object);
        out.extend(self.thrown_objects.iter().flatten().copied());
        out.extend(self.failed_sends.iter().copied());
    }
}

impl Interp {
    // ---- the instruction loop ----

    /// Runs the current activation's body to completion.
    /// ```text
    /// fn run_activation_wrong(&mut self) -> Result<Option<ObjRef>, Loud> {
    ///     let body = &self.activations.last().expect("a live activation").program.main;
    ///     while let Some(instruction) = body.instructions.get(self.activation().pc) {
    ///         self.step_wrong(body, instruction)?;
    ///     }
    ///     Ok(None)
    /// }
    /// ```
    /// ```text
    /// error[E0502]: cannot borrow `*self` as mutable because it is also borrowed as immutable
    ///    --> src/correxxt/src/lib.rs:851:13
    ///     |
    /// 849 |         let body = &self.activations.last().expect("a live activation").program.main;
    ///     |                     ---------------- immutable borrow occurs here
    /// 850 |         while let Some(instruction) = body.instructions.get(self.activation().pc) {
    ///     |                                       ----------------- immutable borrow later used here
    /// 851 |             self.step_wrong(body, instruction)?;
    ///     |             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ mutable borrow occurs here
    /// ```
    /// ```
    /// use std::rc::Rc;
    /// struct CodeBody { instructions: Vec<u32> }
    /// struct Frame { program: Rc<CodeBody>, pc: usize }
    /// struct Interp { activations: Vec<Frame> }
    /// impl Interp {
    ///     fn step(&mut self, _instruction: &u32) {}
    ///     fn run(&mut self) {
    ///         let program = Rc::clone(&self.activations.last().unwrap().program);
    ///         let body = &program.instructions;
    ///         while let Some(instruction) = body.get(self.activations.last().unwrap().pc) {
    ///             self.step(instruction);
    ///             self.activations.last_mut().unwrap().pc += 1;
    ///         }
    ///     }
    /// }
    /// ```
    /// ```compile_fail
    /// use std::rc::Rc;
    /// struct CodeBody { instructions: Vec<u32> }
    /// struct Frame { program: Rc<CodeBody>, pc: usize }
    /// struct Interp { activations: Vec<Frame> }
    /// impl Interp {
    ///     fn step(&mut self, _instruction: &u32) {}
    ///     fn run(&mut self) {
    ///         let body = &self.activations.last().unwrap().program.instructions;
    ///         while let Some(instruction) = body.get(self.activations.last().unwrap().pc) {
    ///             self.step(instruction);
    ///             self.activations.last_mut().unwrap().pc += 1;
    ///         }
    ///     }
    /// }
    /// ```
    pub(crate) fn run_activation(&mut self) -> Result<Ended, Failure> {
        self.prepare_level().and_then(|level| self.drive(level))
    }

    /// Everything [`Interp::run_activation`] does before its body runs: the
    /// calling convention recorded on the activation, and the body's program,
    /// plan and chunk.
    #[inline(always)]
    pub(crate) fn prepare_level(&mut self) -> Result<crate::ir::Level, Failure> {
        self.record_call_convention();
        self.running_level()
    }

    /// The calling convention [`Interp::prepare_level`] records on the
    /// running activation.
    #[inline(always)]
    pub(crate) fn record_call_convention(&mut self) {
        let arguments = Rc::clone(&self.activity.call_context.arguments);
        // **The name is shared only where nothing else records it.** A
        // method activation already carries the message name it was entered
        // under on `Activation::method_identity`, and that is the hot path:
        // measured, `instructions:u` on `bench/programs/dispatch.rex`, one
        // no-argument send per iteration, +1.732% against BASE with an
        // `Rc<[u8]>` built here for every send and +0.093% with this test in
        // front of it.
        let name = (self.activation().entry != crate::activation::Entry::Method)
            .then(|| Rc::clone(&self.activity.call_context.name));
        let activation = self.activation_mut();
        if let Some(name) = name {
            activation.call_name = Some(name);
        }
        activation.call_arguments = Some(arguments);
    }

    /// The running activation's program, plan and chunk.
    #[inline(always)]
    pub(crate) fn running_level(&mut self) -> Result<crate::ir::Level, Failure> {
        let program = Rc::clone(&self.activation().program);
        let plan = Rc::clone(&self.activation().plan);
        let selector = self.activation().body;
        // The key this body's plan was cached under, and the key its chunk is
        // cached under. **They have to be the same key**, and nothing but this
        // says so: `plan` is read off the activation while `key` is rebuilt
        // from the activation's program id and body selector, so a push that
        // paired a plan with the wrong id would put a body's chunk under
        // another body's name -- a wrong answer rather than a miss, exactly
        // what `BodyKey::directive`'s own doc says about the selector.
        let key = self.activation().body_key();
        debug_assert!(
            self.plans
                .get(&key)
                .is_some_and(|cached| Rc::ptr_eq(cached, &plan)),
            "the running activation's body key does not name the plan it is running with, so \
             its chunk would be cached under another body's name"
        );

        // **Every activation's body runs from a compiled chunk.** There is
        // no second engine and no selection left to make.
        let trace = self.chunk_trace();
        let chunk = match plan.last_chunk(key, trace) {
            Some(chunk) => chunk,
            None => {
                // A selector that resolves to nothing is an internal inconsistency
                // and not a program error: it can only be built by a resolution step
                // that already looked the body up. Loud rather than a panic, matching
                // this crate's standing rule -- an abort is precisely the outcome
                // that rule exists to exclude.
                let Some(body) = body_of(&program, selector) else {
                    return Err(Loud::missing_body().into());
                };
                // A body past a width of its compiled form raises 5 in the
                // activation that enters it, before any of its clauses runs
                // (`docs/design/expressions.md`, "Where Error 5 is raised").
                match self.chunk_for(key, trace, body, &program.symbols, &plan) {
                    Ok(chunk) => chunk,
                    Err(crate::ir::Refused::Body(_)) => {
                        return Err(Raised::system_resources().into());
                    }
                    Err(crate::ir::Refused::Operand) => {
                        return Err(Loud::chunk_refused().into());
                    }
                }
            }
        };
        Ok(crate::ir::Level::Body(crate::ir::BodyLevel {
            program,
            plan,
            chunk,
            selector,
        }))
    }

    /// Transfers "is this the first instruction executed in this activation"
    /// to the step about to run, which `PROCEDURE` and `USE LOCAL` are the
    /// only readers of.
    pub(crate) fn grant_procedure_permission(&mut self, instruction: &Instruction) {
        if !matches!(instruction.kind, InstructionKind::Label { .. }) {
            let pending = std::mem::take(&mut self.activation_mut().first_instruction_pending);
            self.activity.permit_procedure(pending);
        }
    }

    /// Applies one clause's `Flow` to this activation.
    pub(crate) fn apply_flow(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        flow: Flow,
    ) -> Result<Option<Ended>, Failure> {
        match flow {
            Flow::Next => self.activation_mut().pc += 1,
            Flow::Goto(target) => self.activation_mut().pc = target,
            // `SIGNAL`, once its target has escaped every nested construct
            // and every `INTERPRET` fragment it fired from (`Flow::Signal`'s
            // own doc comment has why it cannot ride `Goto` to get here).
            // The only consumer, matching `Goto`'s own arm exactly: `target`
            // already resolved against this activation's own body
            // (`resolve_signal_target`), which is exactly the body `code` is
            // bound to.
            Flow::Signal(target) => {
                let activation = self.activation_mut();
                activation.pc = target;
                activation.land_at(target);
                self.activity.activation_indent = 0;
            }
            // **The one place an activation's value stops being a clause's
            // temporary**, which is why the root that outlives the temps
            // stack is taken here rather than at each of the half-dozen
            // constructs that can produce one. `EXIT`, a top-level `RETURN`,
            // a `RAISE` with an `EXIT` tail and a handler's own exit all
            // arrive as one of these two variants; every one of them can end
            // up as the value `execute` hands `exit_code_for`, and by then
            // the frame that rooted it has been popped. See
            // [`Interp::root_exit_value`] for the measurement.
            Flow::Exit(value) => {
                if let Some(value) = value {
                    self.root_exit_value(value);
                }
                return Ok(Some(Ended::Exited(value)));
            }
            // The activation boundary `Flow::Return` was added to reach.
            // Every construct between the `RETURN` and here forwarded it
            // untouched; this is the one consumer.
            Flow::Return(value) => {
                if let Some(value) = value {
                    self.root_exit_value(value);
                }
                return Ok(Some(Ended::Returned(value)));
            }
            // A `LEAVE`/`ITERATE` that reached the very top of the
            // program -- nothing anywhere, at any nesting depth, ever
            // matched it. This is the exhausted-search family, 28.1 (bare
            // `LEAVE`)/28.2 (bare `ITERATE`)/28.3 (named `LEAVE`)/28.4
            // (named `ITERATE`). `origin.indent` is the `LEAVE`/`ITERATE`
            // clause's own indent, captured as it stepped: the
            // `Select`/`Do` constructs the search walked through on the way
            // up forwarded the origin unchanged, so the report shows the
            // clause at its own depth. 28.5 (a
            // named `ITERATE` that *did* match something, just not a loop)
            // is a different family, raised where the match was found, in
            // `Select`/`Do`'s own arms, and never reaches here.
            Flow::Leave(name, origin) => {
                self.record_leave_failure(code.body, source, origin);
                let raised = match name {
                    None => raised_leave_no_loop(),
                    Some(n) => raised_leave_no_match(code.symbols.name(n).as_bytes()),
                };
                return Err(raised.into());
            }
            Flow::Iterate(name, origin) => {
                self.record_leave_failure(code.body, source, origin);
                let raised = match name {
                    None => raised_iterate_no_loop(),
                    Some(n) => raised_iterate_no_match(code.symbols.name(n).as_bytes()),
                };
                return Err(raised.into());
            }
        }
        Ok(None)
    }

    /// One instruction's own work, entered by [`crate::ir::Op::Exec`] from
    /// inside the [`crate::ir::Op::Clause`] region that already opened the
    /// clause, and what the driver does next.
    pub(crate) fn exec_instruction(
        &mut self,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        first_instruction: bool,
    ) -> Result<ExecOutcome, Failure> {
        #[cfg(test)]
        if let Some(parked) = self.scripted_park() {
            return Ok(parked);
        }
        match &instruction.kind {
            // A GUARD runs from its op: `exec_op` and, after a pinned wait,
            // `exec_suspends` call `exec_guard` with the chunk its condition's
            // ops are in, so nothing reaches this arm with one.
            InstructionKind::Guard(_) => Err(Loud::instruction(&instruction.kind).into()),
            // A bare `REPLY`; one with an expression runs from its value
            // (`Op::ExecWith`).
            InstructionKind::Reply { expression: None } => self.exec_reply(),
            // A bare `FORWARD`; one with an option runs from its parts. See
            // `exec_forward`.
            InstructionKind::Forward(forward) => self.exec_forward(code, instruction, forward),
            // A command that blocked with its activity pinned is resumed
            // here, whatever op its clause compiled to: a pinned wait re-enters
            // the clause through this function (`exec_suspends`). It ends the
            // command and evaluates nothing again.
            InstructionKind::Command { .. } | InstructionKind::Address(_)
                if self.blocked_command_woken(index) =>
            {
                self.end_blocked_command(index, instruction, source)
            }
            // A command clause, and an `ADDRESS` that issues a command, run
            // from their expression's ops (`Op::ExecWith`), so neither reaches
            // here with an expression, and that is loud. A command clause with
            // none is a null clause, which the parser drops before this: `;`,
            // a blank line and `;;` each run nothing at all. The assertion is
            // the tripwire rather than a sentence claiming it cannot happen.
            InstructionKind::Command { expression } => {
                debug_assert!(
                    expression.is_some(),
                    "a command clause reached execution with no expression"
                );
                match expression {
                    Some(_) => Err(Loud::instruction(&instruction.kind).into()),
                    None => Ok(ExecOutcome::Done(Flow::Next)),
                }
            }
            InstructionKind::Address(address) if address.command.is_some() => {
                Err(Loud::instruction(&instruction.kind).into())
            }
            // `ADDRESS`: the forms that evaluate nothing -- the constant
            // `ADDRESS env` and the bare toggle -- go to `exec_address`; the
            // computed `ADDRESS VALUE expr` runs from its value
            // (`Op::ExecValue`).
            InstructionKind::Address(address) => {
                self.exec_address(code, instruction, address)?;
                Ok(ExecOutcome::Done(Flow::Next))
            }
            _ => self
                .exec_flow(code, index, instruction, source, first_instruction)
                .map(ExecOutcome::Done),
        }
    }

    /// [`Interp::exec_instruction`] for the instructions that always run to
    /// their `Flow`.
    fn exec_flow(
        &mut self,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        first_instruction: bool,
    ) -> Result<Flow, Failure> {
        match &instruction.kind {
            // A simple variable back to unset (`Interp::clear_variable`, added
            // expressly for this and never `ObjRef::NIL`, which is a value
            // and not an absence -- `x = .nil; say x` and `y = .nil; drop y;
            // say y` render differently, measured in `drop_variable`'s own
            // doc comment), a whole stem, one tail, or the `(v)` indirect
            // form. See `drop_variable`.
            InstructionKind::Drop { variables } => {
                for variable in variables {
                    self.drop_variable(code, variable)?;
                }
                Ok(Flow::Next)
            }

            // A bare `NUMERIC DIGITS`/`FUZZ`/`FORM`, back to its default. One
            // with an expression runs from its value (`Op::ExecValue`).
            InstructionKind::Numeric {
                setting,
                expression: None,
            } => {
                self.exec_numeric_value(setting, None)?;
                Ok(Flow::Next)
            }

            // `TRACE`: sets the running activation's own trace mode, or
            // raises 24.901 for
            // the interactive-only skip-count forms. See `exec_trace`.
            InstructionKind::Trace(setting) => {
                self.exec_trace(code, instruction, setting)?;
                Ok(Flow::Next)
            }

            // A label is a traced no-op: executing a label instruction only
            // traces it (a `Label` clause is echoed here via `Op::Clause`'s
            // region, same as any other instruction) and does nothing else
            // besides. `SIGNAL`/`CALL` reach a label by jumping to the
            // instruction after it; nothing ever executes the label node for
            // its own effect.
            InstructionKind::Label { .. } => Ok(Flow::Next),

            InstructionKind::Nop => Ok(Flow::Next),

            // `IF`/`THEN`/`ELSE`. This arm resolves the whole construct
            // itself rather than leaving the outer loop to fall through the
            // flat list -- see `Interp::ops_loop`'s doc comment for why that is
            // not optional. `false_target`'s own doc comment: "the ELSE if
            // there is one, otherwise the instruction after the THEN
            // branch". It is the
            // `Else` instruction's own index when there is one, landing
            // *on* it rather than past it.

            // A pure marker: only ever reached inside `If`'s own bounded
            // sub-loop (the true branch, right after the `IF`) or via
            // ordinary fallthrough on the false path. Never independently
            // dispatched for a decision of its own.
            InstructionKind::Then => Ok(Flow::Next),

            // Also a pure marker (`ast.rs`'s own doc comment: "executing an
            // ELSE only traces"). Reached only by ordinary fallthrough on
            // the false path -- the true path's `Goto` in the `If` arm above
            // skips straight past it to `then_exit`, so this is never asked
            // to decide anything.
            InstructionKind::Else { .. } => Ok(Flow::Next),

            // `SELECT`/`SELECT CASE`. Evaluates `case` at most once (if this
            // is a `SELECT CASE`), then tests each of its own *listed*
            // `whens` in source order by reading the `When`/`WhenCase` node
            // directly as data (`condition`/`values`, `false_target`,
            // `exit`) rather than dispatching through `Op::Clause`'s region
            // -- a *listed* `When`/`WhenCase` node (one collected into this
            // `whens` list, `ast.rs`'s own doc comment) must never be
            // independently stepped for a decision of its own, only ever
            // run past inside a bounded sub-loop.
            InstructionKind::Otherwise => Ok(Flow::Next),
            // A CATCH clause runs only when its block caught a condition,
            // which is how control reaches it (`r[instr.catch.variable]`).
            InstructionKind::Catch(catch) => {
                if let Some(block) = catch.block
                    && let Some(failure) = self.closed_block_raises(code, source, block, index)
                {
                    return Err(failure);
                }
                self.enter_catch_clause(code, catch)?;
                Ok(Flow::Next)
            }
            // A FINALLY clause runs whenever control leaves its block
            // (`r[instr.finally.runs]`).
            InstructionKind::Finally { block } => {
                if let Some(block) = *block
                    && let Some(failure) = self.closed_block_raises(code, source, block, index)
                {
                    return Err(failure);
                }
                self.enter_finally(code, source, *block)?;
                Ok(Flow::Next)
            }

            // `DO`/`LOOP`, `IF` and `SELECT` are **not** reachable here, and
            // neither is a `WHEN`/`WHEN CASE`: every one is a listed branch of
            // its `SELECT`, which tests it without stepping it, since the
            // parser refuses a `WHEN` anywhere else with 9.1.
            InstructionKind::Do(_)
            | InstructionKind::Loop(_)
            | InstructionKind::If { .. }
            | InstructionKind::Select { .. }
            | InstructionKind::When { .. }
            | InstructionKind::WhenCase { .. } => Err(Loud::instruction(&instruction.kind).into()),

            // `LEAVE`/`ITERATE`, bare or by name. Resolves to
            // data, not a failure (`Flow::Leave`'s own doc comment): whether
            // this instruction's own name matches anything is answered by
            // whichever `Do`/`Select` (or `run_activation`'s own top level,
            // if none does) inspects the `Flow` this returns, never here.
            InstructionKind::Leave { name } => {
                Ok(Flow::Leave(*name, self.leave_origin(code, index)))
            }
            InstructionKind::Iterate { name } => {
                Ok(Flow::Iterate(*name, self.leave_origin(code, index)))
            }

            // The END of a SELECT without an OTHERWISE is reached only when no
            // WHEN was true, which is error 7.3 (r[instr.select.none]). Every
            // other END is where its block ends.
            InstructionKind::End { block, .. } => {
                let block = block.expect("a parsed END has its block");
                if let Some(flow) = self.end_guarded_block(code, block, index, source)? {
                    return Ok(flow);
                }
                if let Some(failure) = self.closed_block_raises(code, source, block, index) {
                    return Err(failure);
                }
                match code.body.instructions[block].kind {
                    InstructionKind::Select {
                        otherwise: None, ..
                    } => Err(raised_select_no_when().into()),
                    _ => Ok(Flow::Next),
                }
            }

            // `CALL ON cond NAME label` / `CALL OFF cond`. Shares every line of
            // its implementation with `SIGNAL ON`/`OFF` except the one `bool`
            // that decides how the handler runs -- see `exec_condition_trap`,
            // and `Trap`'s own doc comment (`activation.rs`) for the two
            // measured behaviours that `bool` selects between. The other `CALL`
            // forms run from their ops (`Op::CallNamed`, `Op::CallDynamic`).
            InstructionKind::Call(call) if let correxxt_parse::Call::Trap(trap) = &**call => {
                self.exec_condition_trap(trap, true)
            }

            // `PROCEDURE`, bare or with an `EXPOSE` list (D9r). Isolates the
            // callee's variable pool and aliases the exposed names back into
            // the pool they came from. See `exec_procedure`.
            InstructionKind::Procedure { variables } => {
                self.exec_procedure(code, variables, first_instruction)?;
                Ok(Flow::Next)
            }

            // `EXPOSE`: binds this method's names to the receiving object's
            // pool for the scope the method was declared in. See
            // `exec_expose`.
            InstructionKind::Expose { variables } => {
                self.exec_expose(code, variables)?;
                Ok(Flow::Next)
            }

            // `USE LOCAL`. See `exec_use_local`.
            InstructionKind::Use(use_) => match &**use_ {
                Use::Local { variables } => {
                    self.exec_use_local(code, variables, first_instruction)?;
                    Ok(Flow::Next)
                }
                // A `USE ARG` runs from its ops (`Op::UseArg`), so nothing
                // reaches this arm with one.
                Use::Arg { .. } => Err(Loud::instruction(&instruction.kind).into()),
            },

            // `RAISE`, in all of its forms. See `exec_raise`, whose doc
            // comment carries the delivery table -- which is the whole of
            // this instruction and is not derivable from the grammar.
            InstructionKind::Raise(raise) => self.exec_raise(instruction, raise, false),
            // `THROW`, RAISE's operands raised to travel level to level
            // (`r[instr.throw.propagation]`).
            InstructionKind::Throw(raise) => self.exec_raise(instruction, raise, true),

            // `PARSE`, `ARG` and `PULL` run from their ops (`Op::ParseBegin`),
            // so nothing reaches this arm with one.
            InstructionKind::Parse(_) | InstructionKind::Arg(_) | InstructionKind::Pull(_) => {
                Err(Loud::instruction(&instruction.kind).into())
            }

            // An instruction that evaluates an expression runs from the ops its
            // expression compiled to (`SAY`, an assignment, `EXIT`, `RETURN`,
            // `SIGNAL`, `PUSH`/`QUEUE`, `INTERPRET`, `OPTIONS`, `NUMERIC`
            // with a value, the `CALL` forms but `ON`/`OFF`), so none reaches
            // here.
            other => Err(Loud::instruction(other).into()),
        }
    }

    /// `PROCEDURE`, with or without an `EXPOSE` list (D9r). Out of line:
    /// measured, inlined into `exec_flow` it costs `bench/programs/fibcall.rex`
    /// 2.4% in instructions.
    #[inline(never)]
    fn exec_procedure(
        &mut self,
        code: &Code<'_>,
        variables: &[VariableRef],
        first_instruction: bool,
    ) -> Result<(), Failure> {
        // 17.1 covers every shape but one: the first instruction executed
        // after an internal `CALL` or function invocation. Both halves are
        // needed -- every other entry fails the second, and anything after
        // another instruction in the same activation fails the first.
        let entered_by_internal_call = match self.activation().entry {
            Entry::InternalCall => true,
            Entry::TopLevel | Entry::Routine | Entry::Method => false,
        };
        if !(first_instruction && entered_by_internal_call) {
            return Err(Raised::procedure_out_of_place().into());
        }

        // The swap at the end of this function gives the callee a frame of
        // its own, and an activation that already owned one would be pushing
        // a second onto the same stack. That is the state
        // `ActivityRoots::pop_slots` catches a step or two later,
        // by which time the instruction that caused it has returned, so the
        // invariant is asserted where it is established rather than where
        // the damage surfaces. `Activation::nested` builds the entry kind
        // admitted above, and it starts the callee sharing.
        assert!(
            !self.activation().owns_frame,
            "a PROCEDURE admitted in an activation that already owns its frame"
        );

        if variables.is_empty() {
            // A line typed at the label's trace pause can have bound a name.
            self.hand_names_to_caller();
            let outer = self.activation().frame;
            let inner = self
                .roots
                .push_slots(self.roots.activity().frame_len(outer));
            self.isolate_pool(inner, ExtraNames::default(), None);
        } else {
            self.expose_from_caller(code, variables)?;
        }
        self.serve_posted_halt();
        Ok(())
    }

    /// The pool of a `PROCEDURE EXPOSE` that [`Interp::exec_procedure`]
    /// admitted: a frame of its own, with the names in `variables` bound to
    /// the caller's.
    #[inline(never)]
    fn expose_from_caller(
        &mut self,
        code: &Code<'_>,
        variables: &[VariableRef],
    ) -> Result<(), Failure> {
        let names = self.expose_names(code, variables)?;

        // Resolved against the pool still in force, which is the caller's:
        // this activation has not swapped in a frame of its own yet.
        let outer = self.activation().frame;
        let mut bindings: Vec<(Box<[u8]>, usize, VarHome)> = Vec::with_capacity(names.len());
        let mut tails: Vec<(Box<[u8]>, Box<[u8]>, Vec<u8>, ObjRef, bool)> = Vec::new();
        for (name, traced) in names {
            // Whole stems alias fine -- the stem object lives in one slot, so
            // aliasing that slot shares the object and every measured stem
            // transcript falls out of it. A single tail is exposed once the
            // callee has a frame of its own: it is resolved and made in the
            // caller, and the caller's stem is found here, in the caller's
            // pool.
            let shape = shape_of(&name);
            if shape == NameShape::Compound {
                let (stem_name, key) = self.split_compound(&name)?;
                let home = self.read_stem(&stem_name);
                tails.push((name, stem_name, key, home, traced));
                continue;
            }
            let slot = self.slot_of(&name);
            // Exposing a stem uses the caller's stem variable, which creates it.
            if shape == NameShape::Stem && self.variable(outer, slot).is_none() {
                self.create_stem_variable(outer, slot, &name);
            }
            // A name the enclosing method exposed has no frame storage to
            // alias: its home is the object's pool, and the callee gets the
            // same home rather than a slot. Measured -- a class method
            // exposing `v` and calling `inner: procedure expose v`, which
            // assigns `v` -- the object variable is what changes.
            let target = match self.exposure(outer, slot) {
                Some(var) => VarHome::Instance(Box::new(var.clone())),
                None => VarHome::Slot(self.roots.activity().slot_ref(outer, slot)),
            };
            bindings.push((name, slot, target));
        }

        // Any name that needed a fresh slot just grew the caller's frame and
        // was recorded in this activation's `extra`.
        self.hand_names_to_caller();

        // Sized from the caller's *current* frame length rather than from
        // `plan.len()`: an exposed name may sit at an index the caller grew
        // into, and that same index has to address something on this side of
        // the alias too.
        let len = self.roots.activity().frame_len(outer);
        let inner = self.roots.push_slots(len);
        let mut exposed: Vec<(usize, InstanceVar)> = Vec::new();
        for (_, slot, target) in &bindings {
            match target {
                VarHome::Slot(target) => {
                    self.roots.activity_mut().alias_slot(inner, *slot, *target)
                }
                VarHome::Instance(var) => exposed.push((*slot, (**var).clone())),
            }
        }

        // The callee's own run-time bindings start empty -- that is the
        // isolation -- except for exposed names the plan never saw, which
        // must keep resolving to the index the alias was installed at.
        let plan = Rc::clone(&self.activation().plan);
        let mut extra = ExtraNames::default();
        for (name, slot, _) in bindings {
            if plan.slot_of(&name).is_none() {
                extra.insert(self.hash_seed, name, slot);
            }
        }

        let exposed = (!exposed.is_empty())
            .then(|| Box::new(crate::activation::Exposures::from_list(exposed)));
        self.isolate_pool(inner, extra, exposed);
        for (name, stem_name, key, home, traced) in tails {
            self.expose_tail(home, &stem_name, &key);
            if !traced {
                self.trace_exposed_tail(&name, &stem_name, &key);
            }
        }
        Ok(())
    }

    /// Moves the running activation's run-time name bindings to its caller,
    /// whose pool they name, before a `PROCEDURE` replaces the table with an
    /// isolated one.
    #[inline(always)]
    fn hand_names_to_caller(&mut self) {
        let resolved = std::mem::take(&mut self.activation_mut().extra);
        if let Some(caller) = self.caller_activation_mut() {
            caller.extra = resolved;
        }
    }

    /// Gives the running activation, whose `PROCEDURE` runs, the pool `inner`
    /// with the names `extra` binds in it and the object variables `exposed`.
    #[inline(always)]
    fn isolate_pool(
        &mut self,
        inner: SlotFrame,
        extra: ExtraNames,
        exposed: Option<Box<crate::activation::Exposures>>,
    ) {
        let activation = self.activation_mut();
        activation.frame = inner;
        activation.owns_frame = true;
        activation.extra = extra;
        // **Replaced, not extended.** This activation inherited the caller's
        // exposures when it was pushed, and a `PROCEDURE` isolates the pool:
        // a name the caller exposed and this list does not name is an
        // ordinary local here. Measured -- a class method exposing `v` and
        // calling `inner: procedure` with no list, which assigns `v` -- the
        // object variable is unchanged.
        activation.exposed = exposed;
        if let Some(cold) = activation.cold.as_deref_mut() {
            cold.auto_expose = None;
        }
    }

    /// `EXPOSE`: bind every name it lists to the receiving object's variable
    /// pool for the scope the running method was declared in.
    pub(crate) fn exec_expose(
        &mut self,
        code: &Code<'_>,
        variables: &[VariableRef],
    ) -> Result<(), Failure> {
        let Some(identity) = self.activation().method_identity.as_ref() else {
            return Err(Raised::expose_outside_method().into());
        };
        let scope = identity.scope;
        let receiver = identity.receiver;
        let owner = self.pool_owner(receiver)?;
        for variable in variables {
            match variable {
                VariableRef::Direct(id) => {
                    let name = match code.plan {
                        Some(plan) => plan.exposed_name(*id, code.symbols),
                        None => code.symbols.name(*id).as_bytes().into(),
                    };
                    match simple_slot(code, *id) {
                        Some(slot) => self.expose_slot(slot, InstanceVar { owner, scope, name }),
                        None => self.bind_exposed(owner, scope, name)?,
                    }
                }
                // **The selector's own name is bound before its value is
                // read**, and the order is observable rather than tidy.
                // Measured: with a class-scope `LISTER` holding `'BETA'` and a
                // class-scope `BETA` holding `'beta-value'`, `expose (lister)`
                // in a third method reads `[BETA][beta-value]` -- so `LISTER`
                // was read out of the object's pool and `BETA` was exposed
                // from it. Reading the selector first, out of the frame, gets
                // `[BETA][BETA]`: the frame's `LISTER` is unset, so its
                // derived name `LISTER` is what spells the list.
                VariableRef::Indirect(id) => {
                    let name = code.symbols.name(*id).as_bytes().into();
                    self.bind_exposed(owner, scope, name)?;
                    let value = self.read_list_selector(code, *id)?;
                    // The conversion goes through the string request, so a
                    // selector holding an object spells its list from the
                    // conversion. For example, `zz = 1; x = .K; drop (x)` with
                    // a class-side `makeString` returning `'zz'` leaves
                    // `SYMBOL('ZZ')` at `LIT`.
                    let value = self.required_string_value(value)?;
                    let text = self.to_text(value).into_owned();
                    for word in split_indirect_words(&text) {
                        let word = validate_indirect_word(word)?;
                        self.bind_exposed(owner, scope, word.into())?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Binds one name to `scope`'s pool on `owner`, for the rest of this
    /// activation. A simple symbol the body's plan bound a slot to goes
    /// straight to [`Interp::expose_slot`] instead: see [`simple_slot`].
    fn bind_exposed(
        &mut self,
        owner: ObjRef,
        scope: ObjRef,
        name: Rc<[u8]>,
    ) -> Result<(), Failure> {
        // A whole stem is one value in one pool entry, so it binds like any
        // other name; a single tail is aliasing *inside* a stem object. For
        // example, `expose a.1` in one class method assigning `a.1` and `a.2`
        // and the same in another reading them back: `[tail-one][A.2]`, so tail
        // 1 is shared and tail 2 is the method's own local.
        match shape_of(&name) {
            NameShape::Simple => {
                let slot = self.slot_of(&name);
                self.expose_slot(slot, InstanceVar { owner, scope, name });
                Ok(())
            }
            NameShape::Compound => self.expose_object_tail(owner, scope, &name),
            NameShape::Stem => self.expose_object_stem(InstanceVar { owner, scope, name }),
        }
    }

    /// [`Interp::bind_exposed`] for a whole stem: exposing it uses the
    /// object's stem variable, which creates it.
    #[cold]
    #[inline(never)]
    fn expose_object_stem(&mut self, var: InstanceVar) -> Result<(), Failure> {
        let slot = self.slot_of(&var.name);
        let name = Rc::clone(&var.name);
        self.expose_slot(slot, var);
        let frame = self.activation().frame;
        if self.variable(frame, slot).is_none() {
            self.create_stem_variable(frame, slot, &name);
        }
        Ok(())
    }

    /// Binds slot `slot` of the running activation to `var`.
    fn expose_slot(&mut self, slot: usize, var: InstanceVar) {
        let spare = match self.activation().exposed {
            None => self.activity.spare_exposed.take(),
            Some(_) => None,
        };
        self.activation_mut()
            .exposed
            .get_or_insert_with(|| spare.unwrap_or_default())
            .bind(slot, var);
    }

    /// The tail `name` spells becomes the same
    /// tail of `scope`'s stem on `owner`, which is made if the object has
    /// none, and the resolved name is traced.
    fn expose_object_tail(
        &mut self,
        owner: ObjRef,
        scope: ObjRef,
        name: &[u8],
    ) -> Result<(), Failure> {
        let (stem_name, key) = self.split_compound(name)?;
        let home = match self
            .pools_of(owner)
            .and_then(|pools| pools.get(scope, &stem_name))
        {
            Some(stem) => stem,
            None => {
                let stem = self.empty_stem(&stem_name);
                self.set_pool_variable(owner, scope, &stem_name, stem);
                stem
            }
        };
        self.expose_tail(home, &stem_name, &key);
        self.trace_exposed_tail(name, &stem_name, &key);
        // A long key takes as long to free as it took to build, so a halt
        // posted meanwhile is served once it is freed and not at the next
        // clause's first check (`r[conc.halt.signal.work]`).
        drop(key);
        self.serve_posted_halt();
        Ok(())
    }

    /// The `>C>` line an exposed tail gets.
    fn trace_exposed_tail(&mut self, name: &[u8], stem_name: &[u8], key: &[u8]) {
        if self.tracing_intermediates() {
            let mut resolved = stem_name.to_vec();
            resolved.extend_from_slice(key);
            let indent = self.activity.clause_state.current_value_indent;
            self.trace_compound_name(indent, name, &resolved);
        }
    }

    /// The object whose [`correxxt_core::ScopePools`] a send to `receiver` binds
    /// into.
    pub(crate) fn pool_owner(&mut self, receiver: ObjRef) -> Result<ObjRef, Failure> {
        if !self.heap.is_class(receiver) {
            if matches!(
                self.heap.get(receiver).map(|object| &object.body),
                Some(Body::Instance { .. })
            ) {
                return Ok(receiver);
            }
            return Err(Loud::expose_receiver().into());
        }
        if let Some(owner) = self.class_variables.get(&receiver) {
            return Ok(*owner);
        }
        // The pools of the class *object*, whose own class is its metaclass --
        // what `.K~class` answers. This object is storage and never a value a
        // program holds.
        let holds = self.classes().class_of(receiver);
        let behaviour = self.classes().instance_view(holds);
        let owner = self.alloc_with(
            BehaviourId::OBJECT,
            Body::Instance {
                class: holds,
                behaviour,
                name: None,
                pools: ScopePools::new(),
                own: None,
                native: None,
            },
        );
        // Held by the class before anything else can allocate, which is the
        // rule `.environment` and `.local` are created under.
        self.class_owns(receiver, owner);
        self.class_variables.insert(receiver, owner);
        Ok(owner)
    }

    /// Every name one `PROCEDURE EXPOSE` list names, in source order, each
    /// with whether its `>C>` line has already been traced.
    fn expose_names(
        &mut self,
        code: &Code<'_>,
        variables: &[VariableRef],
    ) -> Result<Vec<(Box<[u8]>, bool)>, Failure> {
        let mut names: Vec<(Box<[u8]>, bool)> = Vec::new();
        for variable in variables {
            match variable {
                VariableRef::Direct(id) => {
                    names.push((code.symbols.name(*id).as_bytes().into(), false));
                }
                VariableRef::Indirect(id) => {
                    // The selector itself, then the names its value spells.
                    let name: Box<[u8]> = code.symbols.name(*id).as_bytes().into();
                    let value = if shape_of(&name) == NameShape::Compound {
                        let (stem_name, key) = self.split_compound(&name)?;
                        self.trace_exposed_tail(&name, &stem_name, &key);
                        names.push((name, true));
                        self.procedure_selector_value(code, *id, &names)?
                    } else {
                        names.push((name, false));
                        self.read_list_selector(code, *id)?
                    };
                    let value = self.required_string_value(value)?;
                    let text = self.to_text(value).into_owned();
                    for word in split_indirect_words(&text) {
                        names.push((validate_indirect_word(word)?.into(), false));
                    }
                }
            }
        }
        Ok(names)
    }

    /// A compound `PROCEDURE EXPOSE` selector's value as the procedure's own
    /// frame reads it (the read comes after
    /// exposing): a tail variable and the compound itself have a value only
    /// through a name `exposed` already holds, and are unset otherwise, with
    /// the `NOVALUE` check and `TRACE I` lines of an ordinary read.
    fn procedure_selector_value(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        exposed: &[(Box<[u8]>, bool)],
    ) -> Result<ObjRef, Failure> {
        let spelling = code.symbols.name(id).as_bytes().to_vec();
        let compound = CompoundName::split(&String::from_utf8_lossy(&spelling));
        let visible = |name: &[u8]| exposed.iter().any(|(held, _)| **held == *name);
        let mut key = Vec::new();
        for (index, piece) in compound.tails.iter().enumerate() {
            if index > 0 {
                key.push(b'.');
            }
            match piece {
                TailPiece::Constant(text) => key.extend_from_slice(text),
                TailPiece::Variable { name, .. } if visible(name) => {
                    let value = self.read_by_name(name);
                    let value = self.required_string_value(value)?;
                    self.write_text(value, &mut key);
                }
                TailPiece::Variable { name, .. } => key.extend_from_slice(name),
            }
        }
        let mut resolved = compound.stem.to_vec();
        resolved.extend_from_slice(&key);
        if self.tracing_intermediates() {
            let indent = self.activity.clause_state.current_value_indent;
            self.trace_compound_name(indent, &spelling, &resolved);
        }
        let mut reachable = visible(&compound.stem);
        for (held, _) in exposed {
            if reachable {
                break;
            }
            if shape_of(held) == NameShape::Compound {
                let (stem_name, held_key) = self.split_compound(held)?;
                reachable = stem_name == compound.stem && held_key == key;
            }
        }
        let (value, novalue) = if reachable {
            self.stem_get_at(&compound.stem, None, &key)
        } else {
            let derived = self.text(&resolved);
            (self.novalue_answer(derived), Novalue::Unset)
        };
        self.novalue_check(novalue, value)?;
        if self.tracing_intermediates() {
            let indent = self.activity.clause_state.current_value_indent;
            let text = self.traced_string_value_text(value)?;
            self.trace_variable(indent, &spelling, &text, value);
        }
        Ok(value)
    }

    /// Everything one `SAY` does once its expression has been evaluated:
    /// `>>>`, then the line itself.
    #[inline]
    pub(crate) fn say_evaluated(&mut self, value: Option<ObjRef>) -> Result<(), Failure> {
        let line = match value {
            Some(value) => {
                self.roots.activity_mut().push_temp(value);
                let value = self.required_string_value(value)?;
                // With no trace, exit or route to read the line, its bytes go
                // from the value to the buffer, and no third copy of a large
                // value is made on the way.
                if !self.traced_mode().results
                    && self.exits.is_none()
                    && self.output_route()?.is_none()
                {
                    let rendered = self.render(value);
                    let start = self.out.len();
                    let mut out = std::mem::take(&mut self.out);
                    let text = rendered.text(self);
                    // Room for the newline too: growing a buffer the line
                    // filled exactly can move it, and a host whose
                    // reallocation copies then holds the line twice.
                    out.reserve(text.len() + 1);
                    out.extend_from_slice(text);
                    self.out = out;
                    let before = crate::standard_streams::halts();
                    self.moving_output(start, |interp| interp.write_out_line(b""));
                    self.take_output_failure()?;
                    return self.say_written(before);
                }
                self.to_text(value).to_vec()
            }
            None => Vec::new(),
        };
        self.trace_result_before_effect(self.activity.clause_state.current_value_indent, &line)?;
        // The I/O exit's first pass.
        if self.exits.is_some() && self.say_exit(&line)? {
            return Ok(());
        }
        // `.OUTPUT` gets the line as a `SAY` message and its reply is dropped;
        // an entry
        // that is missing **or holds `.nil`** takes the buffer instead.
        //
        // The `.nil` test belongs here rather than in `resolve_stream`, and
        // the asymmetry is measured: `.local~output = .nil` then `say` then
        // `lineout(,)` prints the `SAY` line and *then* fails 97.1 on the
        // builtin, because the stream lookup has no such test and sends to the
        // `.nil` it found.
        // **The direct write when nothing has redirected `.OUTPUT`**, which is
        // the same bytes the monitor would forward and none of the cost:
        // measured, delivering every `SAY` is 16,360 instructions a line and
        // puts `sayloop` at 9.63x. A match guard cannot ask, because a guard
        // may not borrow `self` mutably.
        match self.output_route()? {
            Some(route) => {
                let argument = self.text_built(line);
                // **Rooted before the send.** The line can be long enough to
                // take the owned-`Bytes` path, and the send allocates: without
                // this the collect-on-every-allocation gate fails `a live
                // value` at `dispatch.rs:1465`. Measured, adding it takes the
                // library suite from 788 to 790.
                self.roots.activity_mut().push_temp(argument);
                let caller = self.caller();
                pinned!(
                    self,
                    crate::pinning::PinKind::OutputWrapper,
                    self.send_message(route, crate::dispatch::SAY, None, &[Some(argument)], caller)
                )?;
            }
            _ => {
                let before = crate::standard_streams::halts();
                let start = self.out.len();
                self.moving_output(start, |interp| interp.write_out_line(&line));
                self.take_output_failure()?;
                return self.say_written(before);
            }
        }
        Ok(())
    }

    /// What a `SAY` written to the buffer ends with: the write the `Stream`
    /// native method's return would have ended with. `before` is the count of halting signals
    /// before the SAY wrote.
    fn say_written(&mut self, before: u32) -> Result<(), Failure> {
        if !self.uninit_ready.is_empty() {
            self.run_uninits_at_return(None)?;
        }
        // A halting signal broke the write off, or came while it was written
        // (`r[instr.say.halt]`): the halt is the SAY clause's HALT, taken before another clause
        // writes, and the next write tries the descriptor again.
        #[cfg(unix)]
        if self.sink_errors[0] == Some(libc::EINTR) || crate::standard_streams::halts() != before {
            self.raise_write_halt()?;
        }
        #[cfg(not(unix))]
        let _ = before;
        Ok(())
    }

    /// `GUARD ON`/`GUARD OFF`, with or without a `WHEN` expression.
    /// A reserve another activity holds the lock for, and a `WHEN` that was
    /// false, answer a park; the instruction's op runs it again once woken,
    /// and it goes on from the wait. Where a `WHEN` is to be tested it answers
    /// [`ExecOutcome::Proceed`], with the run filed for the
    /// [`crate::ir::Op::GuardTest`] behind the condition's ops, which comes
    /// back here where the condition is false.
    #[inline(never)]
    pub(crate) fn exec_guard(
        &mut self,
        index: usize,
        guard: &Guard,
    ) -> Result<ExecOutcome, Failure> {
        use crate::guards::{GuardExec, GuardExecWait};
        let Some(key) = crate::guards::GuardKey::of(self.activation()) else {
            return Err(Raised::guard_outside_method().into());
        };
        #[derive(Clone, Copy)]
        enum Step {
            Reserve,
            Evaluate,
            Done,
        }
        let reserved = if guard.condition.is_some() {
            Step::Evaluate
        } else {
            Step::Done
        };
        // **The wait for a change, entered where the test filed it**, without
        // taking the run out of its box: the test boxed it, and boxing it again
        // here cost an allocation on every wait.
        let id = self.activation().id;
        if let Some(parked) = self.activity.guard_exec.as_deref_mut()
            && parked.activation == id
            && parked.index == index
            && let GuardExecWait::Owed { reacquire } = parked.wait
        {
            parked.wait = GuardExecWait::When { reacquire };
            return Ok(ExecOutcome::Park(crate::scheduler::ParkReason::GuardWhen));
        }
        let (mut exec, mut step) = match self.take_guard_exec(index) {
            Some(mut exec) => {
                let step = match exec.wait {
                    GuardExecWait::Reserve => {
                        debug_assert!(self.granted(key), "a GUARD woke without its lock");
                        self.activation_mut().flags.set_reserved(true);
                        reserved
                    }
                    GuardExecWait::When { reacquire: true } => Step::Reserve,
                    GuardExecWait::When { reacquire: false } => Step::Evaluate,
                    // The test found the condition false and nothing changed
                    // while it ran: the wait for a change, which the branch
                    // above enters for every such run.
                    GuardExecWait::Owed { reacquire } => {
                        debug_assert!(false, "an owed GUARD wait reached the take");
                        exec.wait = GuardExecWait::When { reacquire };
                        self.activity.guard_exec = Some(Box::new(exec));
                        return Ok(ExecOutcome::Park(crate::scheduler::ParkReason::GuardWhen));
                    }
                };
                (exec, step)
            }
            None => {
                park_point!(
                    self,
                    match guard.condition {
                        Some(_) => Some(crate::pinning::ParkKind::GuardWhen),
                        None => guard.on.then_some(crate::pinning::ParkKind::GuardOn),
                    }
                );
                let watched = self.watch_guard_variables(&guard.watched);
                let exec = GuardExec {
                    activation: self.activation().id,
                    index,
                    wait: GuardExecWait::Reserve,
                    watched,
                    halted: false,
                };
                let step = if guard.on {
                    Step::Reserve
                } else {
                    self.guard_off(key);
                    reserved
                };
                (exec, step)
            }
        };
        loop {
            step = match step {
                Step::Reserve => match self.guard_on(key) {
                    Ok(true) => reserved,
                    Ok(false) => {
                        exec.wait = GuardExecWait::Reserve;
                        self.activity.guard_exec = Some(Box::new(exec));
                        return Ok(ExecOutcome::Park(crate::scheduler::ParkReason::Guard(key)));
                    }
                    Err(failure) => {
                        self.end_guard_exec(exec);
                        return Err(failure);
                    }
                },
                // The condition's own ops run next, in this clause, and its
                // `Op::GuardTest` takes the run back.
                Step::Evaluate => {
                    self.activity.guard_posted = false;
                    exec.halted = std::mem::take(&mut self.activity.woken_by_halt);
                    self.activity.guard_tests.push(exec);
                    return Ok(ExecOutcome::Proceed);
                }
                Step::Done => break,
            };
        }
        self.end_guard_exec(exec);
        Ok(ExecOutcome::Done(Flow::Next))
    }

    /// [`crate::ir::Op::GuardTest`]: whether the `WHEN` condition of the
    /// `GUARD` at `index`, whose value is `value`, holds, a comma list's
    /// (`list`) as its items decided it. Where it does not, the lock is
    /// released, and the run is filed for the `GUARD`'s
    /// [`crate::ir::Op::Exec`], which the clause runs again: to wait for a
    /// change to a watched variable, or, where one changed while the
    /// condition ran, to test again, reserving the lock again first where the
    /// method held it.
    #[inline(never)]
    pub(crate) fn guard_test(
        &mut self,
        index: usize,
        value: ObjRef,
        list: bool,
    ) -> Result<bool, Failure> {
        use crate::guards::GuardExecWait;
        let id = self.activation().id;
        if !self
            .activity
            .guard_tests
            .last()
            .is_some_and(|exec| exec.activation == id && exec.index == index)
        {
            return Err(Loud::guard_test_unopened().into());
        }
        let Some(mut exec) = self.activity.guard_tests.pop() else {
            return Err(Loud::guard_test_unopened().into());
        };
        let Some(key) = crate::guards::GuardKey::of(self.activation()) else {
            self.end_guard_exec(exec);
            return Err(Raised::guard_outside_method().into());
        };
        let trace =
            ConditionTrace::Keyword(self.activity.clause_state.current_value_indent, "WHEN");
        match self.condition_value(value, trace, list, raised_guard_not_logical) {
            Ok(true) => {
                self.end_guard_exec(exec);
                Ok(true)
            }
            Ok(false) => {
                let reacquire = self.activation().flags.reserved();
                self.guard_off(key);
                exec.wait = if self.activity.guard_posted {
                    GuardExecWait::When { reacquire }
                } else {
                    // A `CALL ON HALT` trap queues, and the wait parks again.
                    if exec.halted
                        && let Err(failure) = self.take_requested_halt()
                    {
                        self.end_guard_exec(exec);
                        return Err(failure);
                    }
                    GuardExecWait::Owed { reacquire }
                };
                self.activity.guard_exec = Some(Box::new(exec));
                Ok(false)
            }
            Err(failure) => {
                self.end_guard_exec(exec);
                Err(failure)
            }
        }
    }

    /// A bare `REPLY`.
    fn exec_reply(&mut self) -> Result<ExecOutcome, Failure> {
        self.reply_permitted()?;
        park_point!(self, crate::pinning::ParkKind::Reply);
        self.exec_reply_value(None)
    }

    /// `REPLY`'s check before its expression: 99.919 outside a method, which
    /// is raised before the expression is evaluated, so a call in it does
    /// not run.
    fn reply_permitted(&self) -> Result<(), Failure> {
        if self.activation().method_identity.is_none() {
            return Err(Self::reply_refused());
        }
        Ok(())
    }

    /// `REPLY`'s refusal outside a method, which [`crate::ir::Op::ReplyCheck`]
    /// raises too.
    #[cold]
    #[inline(never)]
    pub(crate) fn reply_refused() -> Failure {
        Raised::reply_outside_method().into()
    }

    /// `REPLY`'s work after its expression, from its value: the `>>>` line,
    /// then the checks made after the evaluation (98.935 for a second
    /// `REPLY`), then the split. `Op::ExecWith` runs it, and a bare `REPLY`
    /// with no value.
    fn exec_reply_value(&mut self, value: Option<ObjRef>) -> Result<ExecOutcome, Failure> {
        // The rooting and the `>>>` line are `RETURN`'s, for the same reason
        // and at the same indent: the expression evaluation is shared.
        if let Some(value) = value {
            self.roots.activity_mut().push_temp(value);
            if let Some(rendered) = self.result_text(value)? {
                self.trace_result(self.activity.clause_state.current_value_indent, &rendered);
            }
        }
        if self.activation().reply != ReplyState::None {
            return Err(Raised::reply_twice().into());
        }
        // Past its driver's level the only pin is this `Op::Exec`'s or
        // `Op::ExecWith`'s own.
        if self.activity.pin_depth != self.activity.driver_pins + 1 {
            immovable_reply!(self);
            return Err(Loud::immovable_reply().into());
        }
        // The rest of the body's activity is made here, so that one the
        // process has no memory for is `SYNTAX 48.1` at this clause, before
        // anything is replied (`r[instr.reply.memory]`).
        let continuation = self.new_started_activity()?;
        let activation = self.activation_mut();
        activation.reply = ReplyState::Owed;
        activation.replied_a_value = value.is_some();
        Ok(ExecOutcome::Split(value, continuation))
    }

    /// A bare `FORWARD`, with `CONTINUE` or without, up to its send: this
    /// method's message, to its receiver, with the arguments it received. One
    /// with an option runs from its parts (`Op::ForwardPart`, `Op::ExecWith`),
    /// so it is loud here. Kept out of line so that
    /// [`Interp::exec_instruction`], which every [`crate::ir::Op::Exec`]
    /// instruction enters, does not carry its frame.
    #[inline(never)]
    fn exec_forward(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        forward: &Forward,
    ) -> Result<ExecOutcome, Failure> {
        if forward.array.is_some()
            || forward_option_parts(code.body, forward)
                .iter()
                .any(|(_, expr)| expr.is_some())
        {
            return Err(Loud::instruction(&instruction.kind).into());
        }
        let Some(identity) = self.activation().method_identity.as_ref() else {
            return Err(Raised::forward_outside_method().into());
        };
        let target = identity.receiver;
        let message = Rc::clone(&identity.name);
        let indent = self.activity.clause_state.current_value_indent;
        let (mut values, mark) = self.take_value_buffer();
        self.forward_original_arguments(&mut values);
        self.prepare_forward(
            ForwardSend {
                target,
                message,
                start_scope: None,
                mark,
                continue_: forward.continue_,
                indent,
            },
            values,
            Ok(()),
        )
    }

    /// Read the checked scalar options from their consecutive registers, and
    /// take the arguments this clause's ops pushed for ARRAY, if any.
    #[inline(never)]
    fn exec_forward_evaluated(
        &mut self,
        code: &Code<'_>,
        forward: &Forward,
        registers: RegFrame<'_>,
        mut src: u16,
    ) -> Result<ExecOutcome, Failure> {
        let Some(identity) = self.activation().method_identity.as_ref() else {
            return Err(Raised::forward_outside_method().into());
        };
        let [target, message, start_scope, arguments] = forward_option_parts(code.body, forward)
            .map(|(_, expr)| {
                expr.map(|_| {
                    let value = registers.get(src);
                    src += 1;
                    value
                })
            });
        let target = target.unwrap_or(identity.receiver);
        let message = match message {
            None => Rc::clone(&identity.name),
            Some(text) => Rc::from(self.to_text(text).to_ascii_uppercase()),
        };
        let indent = self.activity.clause_state.current_value_indent;
        let (values, mark, evaluated) = if let Some(items) = &forward.array {
            let Some(mark) = self.activity.value_buffer.len().checked_sub(items.len()) else {
                return Err(Loud::op_not_driven("FORWARD ARRAY with no pushed arguments").into());
            };
            let values = std::mem::take(&mut self.activity.value_buffer);
            self.trace_forward_array();
            (values, mark, Ok(()))
        } else {
            let (mut values, mark) = self.take_value_buffer();
            let evaluated = if let Some(value) = arguments {
                self.convert_forward_arguments(value, &mut values, mark)
            } else {
                self.forward_original_arguments(&mut values);
                Ok(())
            };
            (values, mark, evaluated)
        };
        self.prepare_forward(
            ForwardSend {
                target,
                message,
                start_scope,
                mark,
                continue_: forward.continue_,
                indent,
            },
            values,
            evaluated,
        )
    }

    fn prepare_forward(
        &mut self,
        send: ForwardSend,
        values: Vec<Option<ObjRef>>,
        evaluated: Result<(), Failure>,
    ) -> Result<ExecOutcome, Failure> {
        // A non-continuing FORWARD cannot answer a sender already answered
        // by REPLY. Ask after the options, before committing to the send.
        let owed = evaluated.and_then(|()| self.forward_after_reply(send.continue_));
        // Conditions from a non-continuing send bypass this level's traps.
        if owed.is_ok() && !send.continue_ {
            self.activation_mut().flags.set_forwarded(true);
        }
        if let Err(failure) =
            owed.and_then(|()| self.validate_scope_override(send.target, send.start_scope))
        {
            self.give_value_buffer(values, send.mark);
            return Err(failure);
        }
        self.activity.value_buffer = values;
        Ok(ExecOutcome::Forward(Box::new(send)))
    }

    /// A `FORWARD`'s send run on this Rust stack, under a pinned frame, for a
    /// driver that cannot enter the target's body itself.
    pub(crate) fn send_forward_nested(&mut self, send: ForwardSend) -> Result<Flow, Failure> {
        let ForwardSend {
            target,
            message,
            start_scope,
            mark,
            continue_,
            indent,
        } = send;
        let values = std::mem::take(&mut self.activity.value_buffer);
        let caller = self.caller();
        let sent = pinned!(
            self,
            crate::pinning::PinKind::Forward,
            self.send_message(target, &message, start_scope, &values[mark..], caller)
        );
        self.give_value_buffer(values, mark);
        self.settle_forwarded(sent?, continue_, indent)
    }

    /// A `FORWARD`'s answer `sent` as the forwarding clause's `Flow`: without
    /// `CONTINUE` it is the activation's `RETURN` value; with it, it is set as
    /// `RESULT` (dropped where the send answered nothing) after its `>>>` line,
    /// traced at the clause's `indent`.
    pub(crate) fn settle_forwarded(
        &mut self,
        sent: Option<ObjRef>,
        continue_: bool,
        indent: usize,
    ) -> Result<Flow, Failure> {
        if !continue_ {
            return Ok(Flow::Return(sent));
        }
        let slot = self.reserved_result_slot();
        let frame = self.activation().frame;
        match sent {
            Some(value) => {
                self.roots.activity_mut().push_temp(value);
                if let Some(rendered) = self.result_text(value)? {
                    self.trace_result(indent, &rendered);
                }
                self.set_variable(frame, slot, value);
            }
            None => self.clear_variable(frame, slot),
        }
        Ok(Flow::Next)
    }

    /// 98.937 for a non-continuing `FORWARD` under a `REPLY` that carried a
    /// value, which is the one legality question `FORWARD` asks that is not
    /// about `FORWARD`.
    fn forward_after_reply(&self, continue_: bool) -> Result<(), Failure> {
        if continue_ || !self.activation().replied_a_value {
            return Ok(());
        }
        Err(Raised::exit_after_reply().into())
    }

    fn forward_part(
        &mut self,
        registers: RegFrame<'_>,
        part: ForwardPart,
        src: u16,
    ) -> Result<(), Failure> {
        if matches!(part, ForwardPart::Method) {
            return if self.activation().method_identity.is_some() {
                Ok(())
            } else {
                Err(Raised::forward_outside_method().into())
            };
        }
        let value = registers.get(src);
        match part {
            ForwardPart::To => self.trace_forward_keyword("TO", value),
            ForwardPart::Message => {
                self.trace_forward_keyword("MESSAGE", value)?;
                let text = self.required_string_value(value)?;
                // Later options can run Rexx code. Snapshot a value whose
                // textual representation can change before the send.
                let text = if self.plain_string(text) {
                    text
                } else {
                    let bytes = self.to_text(text).into_owned();
                    self.text_built(bytes)
                };
                registers.set(src, text);
                Ok(())
            }
            ForwardPart::Class => self.forward_class(value),
            ForwardPart::Arguments => self.trace_forward_keyword("ARGUMENTS", value),
            ForwardPart::Method => unreachable!("method check takes no register"),
        }
    }

    fn forward_class(&mut self, value: ObjRef) -> Result<(), Failure> {
        if !self.heap.is_class(value) {
            return Err(Raised::scope_override_not_a_class().into());
        }
        self.trace_forward_keyword("CLASS", value)
    }

    /// One `FORWARD` option's `>K>` line, from the value its part's ops left.
    fn trace_forward_keyword(&mut self, keyword: &str, value: ObjRef) -> Result<(), Failure> {
        let traced = self.traced_string_value_text(value)?;
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            keyword,
            &traced,
        );
        Ok(())
    }

    fn trace_forward_array(&mut self) {
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            "ARRAY",
            crate::dispatch::ARRAY_DEFAULT_NAME,
        );
    }

    fn forward_original_arguments(&mut self, values: &mut Vec<Option<ObjRef>>) {
        values.extend(self.activity.call_context.arguments.iter().copied());
        // Rooted here rather than relied on through `call_context`, which the
        // collector does not walk.
        for value in values.iter().flatten() {
            self.roots.activity_mut().push_temp(*value);
        }
    }

    fn convert_forward_arguments(
        &mut self,
        value: ObjRef,
        values: &mut Vec<Option<ObjRef>>,
        mark: usize,
    ) -> Result<(), Failure> {
        self.forward_arguments_converted(value, values)?;
        // A call evaluating this FORWARD can have its own omitted arguments
        // below the mark. Only trim the arguments of this send.
        while values.len() > mark && values.last().is_some_and(Option::is_none) {
            values.pop();
        }
        Ok(())
    }

    /// `ARGUMENTS expr`'s value through the array request,
    /// appended to `values`.
    fn forward_arguments_converted(
        &mut self,
        value: ObjRef,
        values: &mut Vec<Option<ObjRef>>,
    ) -> Result<(), Failure> {
        match self.forward_arguments_conversion(value) {
            Conversion::Array => {
                let slots = self.array_slots_of(value).unwrap_or_default();
                values.extend(slots);
            }
            Conversion::Lines => {
                let text = self.to_text(value).into_owned();
                for line in makearray_lines(&text) {
                    self.push_converted_argument(line, values);
                }
            }
            Conversion::Tails => {
                for tail in self.stem_assigned_tails(value) {
                    self.push_converted_argument(&tail, values);
                }
            }
            Conversion::Refused => return Err(Raised::forward_arguments().into()),
            Conversion::Requested => match self.single_dimension_request(value)? {
                Some((_, store)) => {
                    let slots = self.array_slots_of(store).unwrap_or_default();
                    values.extend(slots);
                }
                None => return Err(Raised::forward_arguments().into()),
            },
        }
        Ok(())
    }

    /// An array request over `value` when it answers a single-dimensional
    /// array, rooted: the answer and the array that holds its items, which
    /// differ for an instance of an `Array` subclass; `None` where the answer
    /// is `.nil`, no array or multi-dimensional.
    pub(crate) fn single_dimension_request(
        &mut self,
        value: ObjRef,
    ) -> Result<Option<(ObjRef, ObjRef)>, Failure> {
        let Some(array) = self.request_array_value(value)? else {
            return Ok(None);
        };
        self.roots.activity_mut().push_temp(array);
        let store = crate::dispatch::array_store(self, array);
        if self.array_slots_of(store).is_none() || self.is_multi_dimensional_array(store) {
            return Ok(None);
        }
        Ok(Some((array, store)))
    }

    /// Which arm of the array request this value takes.
    fn forward_arguments_conversion(&self, value: ObjRef) -> Conversion {
        match value.decode() {
            Decoded::Nil => return Conversion::Refused,
            // An integer and a number both
            // hand the work to their string value's.
            Decoded::SmallInt(_) | Decoded::Text(_) => return Conversion::Lines,
            Decoded::Heap { .. } => {}
        }
        match self.heap.get(value).map(|object| &object.body) {
            // A class object is a primitive with no `makeArray` of its own,
            // so the array request stops at `.nil`.
            Some(Body::Class { .. }) => Conversion::Refused,
            // A multi-dimensional array shares `.nil`'s raise rather
            // than converting.
            Some(Body::Array { .. }) => {
                if self.is_multi_dimensional_array(value) {
                    Conversion::Refused
                } else {
                    Conversion::Array
                }
            }
            Some(Body::Text { .. } | Body::Num { .. }) => Conversion::Lines,
            // A stem converts to its assigned
            // tails and never the default: measured, `a. = 'dflt'` with no
            // tail assigned forwards no arguments at all.
            Some(Body::Stem { .. }) => Conversion::Tails,
            // The array request sends `REQUEST('ARRAY')` for a non-primitive,
            // which looks `MAKEARRAY` up in the behaviour and sends it, and
            // otherwise answers `.nil`.
            Some(Body::Instance { .. }) => Conversion::Requested,
            // **Not the referent's conversion**, which is what
            // `~request('ARRAY')` answers and is a different route: the array
            // request looks `MAKEARRAY` up in the receiver's own behaviour
            // rather than sending it, and a reference's behaviour holds no such
            // name, so the lookup fails and `.nil` is the answer. For example,
            // `forward arguments (>v)` over a `v` holding `'val'` is `98.946`,
            // where the same instruction over `v` itself is rc 0 -- so this arm
            // may not chase the way the string conversion beside it does.
            Some(Body::VarRef(_)) => Conversion::Refused,
            Some(Body::Native(_) | Body::WeakRef(_) | Body::Cell(..) | Body::Hash(_)) | None => {
                Conversion::Requested
            }
        }
    }

    /// One converted `ARGUMENTS` item, rooted as it is appended.
    fn push_converted_argument(&mut self, bytes: &[u8], values: &mut Vec<Option<ObjRef>>) {
        let item = self.text(bytes);
        self.roots.activity_mut().push_temp(item);
        values.push(Some(item));
    }

    /// A stem's assigned tails, in assignment order
    /// (`r[class.stem.deviation.1]`).
    fn stem_assigned_tails(&self, value: ObjRef) -> Vec<Vec<u8>> {
        self.stem_live_tails(value)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    /// Everything a `RETURN` or an `EXIT` does once its expression has been
    /// evaluated: its `>>>`, and the `Flow` that leaves the activation.
    pub(crate) fn returned_value(
        &mut self,
        value: Option<ObjRef>,
        keyword: ReturnKeyword,
    ) -> Result<Flow, Failure> {
        if let Some(value) = value {
            self.roots.activity_mut().push_temp(value);
            if let Some(rendered) = self.result_text(value)? {
                self.trace_result(self.activity.clause_state.current_value_indent, &rendered);
            }
        }
        // **LEGALITY.** A `REPLY` has already answered the sender, so a value
        // here has nobody to go to whatever activity the rest of the body runs
        // on: 98.936 for `RETURN`, 98.937 for `EXIT`. Both are asked **after**
        // the trace line above, which is the order of the checks: `RETURN`
        // evaluates its expression first and only then checks. `EXIT` checks in
        // the same order. The bare form of either is legal after a reply:
        // `reply 'v'` then `say 'tail'` then `return` is rc 0 with both lines
        // printed and an empty stderr. Which of 98.936/98.937 and 98.953 an
        // instruction that has both faults raises is unspecified
        // (`r[conv.error.precedence]`): `RETURN` checks the reply first and
        // `EXIT` the FINALLY clause first, so a refused `EXIT` leaves the
        // reply as it was.
        match keyword {
            ReturnKeyword::Return => {
                if value.is_some() && self.activation().reply != ReplyState::None {
                    return Err(Raised::return_after_reply().into());
                }
                self.finally_left_by("RETURN", false)?;
                Ok(Flow::Return(value))
            }
            ReturnKeyword::Exit => {
                self.finally_left_by("EXIT", true)?;
                self.exit_after_reply(value)?;
                Ok(Flow::Exit(value))
            }
        }
    }

    /// An `EXIT`'s reply check, made on the activation it ends: the innermost
    /// that is not an internal call (`EXIT` walks up to it). An `EXIT` in a
    /// `CALL ON` handler run at the `REPLY` clause's end ends the method
    /// before its split, and its result replaces the reply's, so the sender
    /// receives none.
    #[cold]
    fn exit_after_reply(&mut self, value: Option<ObjRef>) -> Result<(), Failure> {
        let Some(ended) = self.top_level_activation_mut() else {
            return Ok(());
        };
        if ended.reply == ReplyState::None {
            return Ok(());
        }
        if value.is_some() {
            return Err(Raised::exit_after_reply().into());
        }
        if let Some(replied) = ended.replied.as_mut() {
            replied.value = None;
        }
        Ok(())
    }

    /// Everything a `PUSH` or a `QUEUE` does once its expression has been
    /// evaluated: the `>>>` line, and the line itself onto one end of the
    /// queue.
    pub(crate) fn queue_evaluated(
        &mut self,
        value: Option<ObjRef>,
        keyword: QueueKeyword,
    ) -> Result<(), Failure> {
        let line = match value {
            Some(value) => {
                self.roots.activity_mut().push_temp(value);
                // The same string request again, so the `>>>` below traces
                // the conversion: measured, `trace r` over `push .K` with a
                // class-side `makeString` returning `'pv'` prints
                // `>>>   "pv"` and `pull` reads `PV`.
                let value = self.required_string_value(value)?;
                self.to_text(value).to_vec()
            }
            None => Vec::new(),
        };
        self.trace_result_before_effect(self.activity.clause_state.current_value_indent, &line)?;
        // The queue exit's first pass (`Activity::queue`).
        if self.exits.is_some() && self.push_exit(&line, keyword == QueueKeyword::Push)? {
            return Ok(());
        }
        // Without the entry the line goes nowhere (r[env.objects.missing]).
        let Some(queue) = self.local_route(b"STDQUE")? else {
            return Ok(());
        };
        let message: &[u8] = match keyword {
            QueueKeyword::Push => b"PUSH",
            QueueKeyword::Queue => b"QUEUE",
        };
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(queue);
        let line = self.text(&line);
        self.roots.activity_mut().push_temp(line);
        let caller = self.caller();
        let sent = pinned!(
            self,
            crate::pinning::PinKind::PullWrapper,
            self.send_message(queue, message, None, &[Some(line)], caller)
        );
        self.roots.activity_mut().pop_frame(frame);
        sent.map(drop)
    }

    /// Assigns `value` to the variable, whole stem, or one verbatim-keyed
    /// tail that `name`'s own spelling names.
    pub(crate) fn assign_by_name(&mut self, name: &[u8], value: ObjRef) {
        match shape_of(name) {
            NameShape::Simple => {
                let slot = self.slot_of(name);
                let frame = self.activation().frame;
                self.set_variable(frame, slot, value);
            }
            NameShape::Stem => self.stem_assign(name, value),
            NameShape::Compound => {
                let dot = name
                    .iter()
                    .position(|&b| b == b'.')
                    .expect("NameShape::Compound guarantees at least one period");
                let (stem_name, key) = name.split_at(dot + 1);
                self.stem_set(stem_name, key, value);
            }
        }
    }

    /// `SIGL`, set at the point of every control transfer -- `SIGNAL` and
    /// `Interp::begin_call` (`CALL`, and `NodeKind::Call`'s expression form)
    /// -- to `line`, always `self.
    /// current_clause_line` at the call site (`lib.rs`'s own doc comment on
    /// that field has why it is a field and not a parameter here).
    fn set_sigl(&mut self, line: usize) {
        // A tagged integer, which renders its digits whatever `NUMERIC
        // DIGITS` is, as the text of them does.
        let value = self.counted(line);
        self.restore_sigl(value);
    }

    /// The running activation's `SIGL`, which a `SIGNAL` held by a FINALLY
    /// clause sets again once the clause has run (`r[instr.finally.resume]`).
    pub(crate) fn sigl_value(&mut self) -> Option<ObjRef> {
        let slot = self.sigl_slot();
        self.variable(self.activation().frame, slot)
    }

    /// Sets `SIGL` to `value`.
    pub(crate) fn restore_sigl(&mut self, value: ObjRef) {
        let slot = self.sigl_slot();
        let frame = self.activation().frame;
        self.set_variable(frame, slot, value);
    }

    /// The slot `SIGL` lives in. Not through `assign_by_name`: that reads the
    /// name's shape and then hashes it, and `SIGL` is a simple name whose slot
    /// the plan already holds. The fallback covers a plan with no name map at
    /// all.
    fn sigl_slot(&mut self) -> usize {
        match self.activation().plan.sigl_slot {
            Some(slot) => slot,
            None => self.slot_of(b"SIGL"),
        }
    }

    /// The slot `RESULT` lives in, from the plan when it has one.
    pub(crate) fn reserved_result_slot(&mut self) -> usize {
        match self.activation().plan.result_slot {
            Some(slot) => slot,
            None => self.slot_of(b"RESULT"),
        }
    }

    /// Opens a stepped clause of `code`: everything
    /// [`crate::ir::Op::Clause`] owes before the clause's own work
    /// runs.
    #[inline(always)]
    pub(crate) fn enter_stepped_clause(
        &mut self,
        code: &Code<'_>,
        index: usize,
        source: Option<&ProgramSource>,
        position: (bool, crate::ir::ClausePosition),
        grants: bool,
        counted: crate::clause::DeadlineCounted,
    ) -> SteppedClause {
        // Every clause has one moment for `DATE` and `TIME`
        // (`r[bif.index.dt.stamp]`), and a clause begins here, one nested in
        // an `IF`, `SELECT` or `DO` and one of an `INTERPRET` included. A routine
        // that a clause calls begins its own clauses on its own activation. A loop's
        // later tests begin theirs in `run/loops.rs`.
        let activation = self.activation_mut();
        activation.clock.begin_clause();
        // `>I>`'s own "am I still on the first instruction" decay
        // (`TraceEntry`, `activation.rs`), spent **here** and not in
        // `run_activation`'s loop. The flag is cleared at the bottom of the
        // instruction loop, and an `IF`'s then-clause, a `DO` body clause and a
        // fragment's clauses are each a separate instruction in that loop --
        // where here they are nested inside their enclosing clause's step. This
        // function is the one place a clause is stepped at any depth, so it is
        // the only site that counts them all. Before the move, `if 1=1 then
        // trace l` as a routine's first clause announced the pair here where it
        // should announce nothing.
        // Past an activation's second clause the state is settled, and one
        // test finds that and that no landing moves the indent below.
        let landed = if activation.is_settled() {
            None
        } else {
            activation.settle()
        };
        // `TRACE`'s own `*-*` clause echo, and the single insertion point for
        // it, since this is the one place the driver's loop (this function's
        // only non-test caller) visits every flat instruction position it
        // steps, markers (`Then`/`Else`/ `Otherwise`/`When`/`WhenCase`/`Label`)
        // included, so every one of those is traced from its own execution.
        let (tabled, position) = position;
        // One test for every state of the activity an opening acts on. The
        // permission to be a `PROCEDURE` is taken on entry, because it is spent
        // by whichever clause the activation granted it to; where `grants` does
        // not hold there is none to take.
        let opening = self.activity.opening();
        let ordinary = if opening.is_ordinary() {
            true
        } else {
            self.activity.take_procedure_permission(grants);
            !opening.has(Opening::RERUN) && !opening.has(Opening::LINE_OVERRIDE)
        };
        // One branch tells an ordinary clause, whose line and indent the
        // chunk's table has, from every other. The rest is behind a call, so
        // that the driver holds no value of it across the opening.
        let shortcut = ordinary && tabled && source.is_some();
        let (line, indent) = if shortcut {
            let mut indent = usize::cast_from(position.indent);
            if let Some(landed) = landed {
                indent = indent.saturating_sub(self.indent_landed_at(code, landed));
            }
            indent += self.activity.activation_indent;
            debug_assert_eq!(
                indent,
                self.printed_indent(code, index),
                "the chunk's indent table disagrees with the plan's for instruction {index}"
            );
            let line = usize::cast_from(position.line);
            debug_assert_eq!(
                Some(line),
                code.body
                    .instructions
                    .get(index)
                    .and_then(|instruction| self.clause_line_at(code, index, instruction, source)),
                "the chunk's line table disagrees with the plan's for instruction {index}"
            );
            // [`Interp::enter_clause_index`] where no fragment is running.
            self.activity.clause_state.current_clause_index = index;
            (line, indent)
        } else {
            self.enter_untabled_clause(code, index, source)
        };
        self.activity.clause_state.current_value_indent = indent;
        // Set here with the indent, and for the same reason that one is: this
        // is the one place every stepped instruction passes before its `step`
        // call runs, which is where it is read. See the field.
        self.activity.clause_state.instructions_traced_at_entry = self.trace_mode().all;
        // Set unconditionally, exactly like `current_value_indent` just
        // above and for the identical reason (that field's own doc comment):
        // `SIGL` (`lib.rs`'s doc on `current_clause_line`) has to stay
        // correct whether or not `TRACE` is on, and this is the one place
        // every stepped instruction, `SIGNAL`/`CALL` included, passes
        // through before its own `step` call runs.
        // `enter_clause` rather than a bare assignment: the clause line and
        // the clause boundary are one operation (`clause.rs`), and the
        // `ClauseEntry` this hands back is what `leave_stepped_clause` spends
        // on the matching half.
        let entry = self.enter_clause(line, counted);
        // The debug tripwire I22 asks for, alongside `ActivityRoots::temps_len`, its
        // one prerequisite. `SteppedClause` carries the watermark and the
        // frame across to the matching half, which is where the check reads
        // them; that type's own doc comment has what it checks and why it is
        // there rather than in `pop_frame`.
        let temps_at_entry = self.roots.activity().temps_len();
        let frame = self.roots.activity_mut().push_frame();
        SteppedClause {
            entry,
            frame,
            temps_at_entry,
        }
    }

    /// Makes the clause at `index` the one the frame readers see, and answers
    /// the line and the printed indent of a clause that
    /// [`Interp::enter_stepped_clause`] opens without the chunk's table: one of
    /// an `INTERPRET` fragment, one with no table or source, or any clause while
    /// an interactive-debug `=` has something pending ([`Interp::note_rerun`]).
    #[inline(never)]
    fn enter_untabled_clause(
        &mut self,
        code: &Code<'_>,
        index: usize,
        source: Option<&ProgramSource>,
    ) -> (usize, usize) {
        let rerun = if self.activity.rerun_pending() {
            self.note_rerun(index)
        } else {
            None
        };
        let indent = rerun.unwrap_or_else(|| self.printed_indent(code, index));
        let line = code
            .body
            .instructions
            .get(index)
            .and_then(|instruction| self.clause_line_at(code, index, instruction, source))
            .unwrap_or_else(|| self.activity.clause_state.line());
        // The frame readers' own view of this clause
        // ([`crate::activation::ClauseSnapshot`], which carries where this has
        // to be and why the line cannot come from `Activation::pc`). **Skipped
        // while a fragment is running**, so the enclosing `INTERPRET` clause
        // stays in force for this activation -- the answer given for the frame
        // beneath the `INTERPRET` one.
        self.enter_clause_index(index);
        (line, indent)
    }

    /// `INTERPRET`'s work after its expression, from its value, which
    /// `Op::ExecWith` runs: the string request, the `>>>` line, the debug
    /// pause and the text's translation. The driver runs the text it answers,
    /// and [`Interp::finish_interpret`] ends the clause.
    pub(crate) fn exec_interpret_value(
        &mut self,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        value: ObjRef,
    ) -> Result<ExecOutcome, Failure> {
        self.roots.activity_mut().push_temp(value);
        // The string request every instruction that evaluates a
        // single string expression shares -- so the `>>>` below traces the
        // conversion, measured: `trace r` over `interpret .K` with a
        // class-side `makeString` returning `'nop'` prints
        // `>>>   "nop"` and then the fragment's own `*-* nop`.
        let value = self.required_string_value(value)?;
        let text = self.to_text(value).to_vec();
        // `>>>` on the interpreted text itself, before the fragment
        // runs -- the same `trace_result` every other value-producing
        // arm calls (`Say`, `Assignment`), at the same
        // `current_value_indent`. Review finding I1(a): the arm shipped
        // without this and was the only value-producing arm in the
        // crate that traced nothing. With `trace r`, `zz = 'nop'` and
        // `interpret zz`, the trace shows
        // ```text
        //      3 *-* interpret zz
        //        >>>   "nop"
        //      3 *-* nop
        // ```
        self.trace_result(self.activity.clause_state.current_value_indent, &text);
        // A transfer typed at the pause waits for the text, and a transfer in
        // the text goes first, but for an EXIT typed in an internal routine or
        // in the text of another INTERPRET, which ends the program at once
        // (`r[env.debugging.input.transfer.interpret]`).
        let typed = match self.debug_pause_instruction()? {
            interpret::Pause::Go => None,
            interpret::Pause::Again => return Ok(ExecOutcome::Done(Flow::Goto(index))),
            interpret::Pause::Transfer(flow @ Flow::Exit(_))
                if self.exit_typed_leaves_at_once() =>
            {
                return Ok(ExecOutcome::Done(flow));
            }
            interpret::Pause::Transfer(flow) => {
                // Kept for as long as the text runs.
                if let Flow::Exit(Some(value)) | Flow::Return(Some(value)) = flow {
                    self.roots.activity_mut().push_temp(value);
                }
                Some(flow)
            }
        };
        // **Nested fragments are bounded as calls are.** Without this,
        // `zs = 'interpret zs'; interpret zs` nests until the memory is gone
        // instead of raising 11.1.
        // After the `>>>` line and the pause, as on the oracle: under `trace
        // r` the deepest `INTERPRET` still traces its value before the 11.1.
        // Before anything below is saved, so the raise leaves nothing to undo.
        let probe = 0u8;
        if self.nesting_depth() >= MAX_ACTIVATION_DEPTH || self.stack_exhausted(&raw const probe) {
            return Err(Raised::insufficient_stack().into());
        }
        // **The fragment's level, with delta 0.** Measured: a
        // fragment's clauses print at the enclosing `INTERPRET`
        // clause's own absolute indent plus whatever nests them
        // *inside* the fragment -- `interpret "do jj = 1 to 1; say 2
        // & 1; end"` at top level echoes the inner clause at 2 and
        // the `INTERPRET` at 0, and the identical fragment two `DO`s
        // deep echoes them at 6 and 4. So the base is the enclosing
        // clause's printed indent exactly, with no bump of its own --
        // unlike a called routine's, which the same measurements put
        // two spaces further in (`call sub1` at printed indent 4 into
        // a flat routine echoes the callee's clause at 6).
        let base_indent = self.activity.clause_state.current_value_indent;
        let base_line = self.clause_site(source, instruction).map(|(line, _)| line);
        // A fragment that only `EXPOSE`s precede may announce `>I>`, as a
        // `TRACE` there may; read before the override below marks a fragment
        // as running.
        self.allow_entry_after_own_exposes();
        let indent = std::mem::replace(&mut self.activity.activation_indent, base_indent);
        let line_override = self.activity.replace_clause_line_override(base_line);
        // **The fragment's own condition queue**, which the depth is the
        // key to rather than a second collection --
        // `Activity::fragment_depth` has why a fragment has one.
        // Incremented rather than replaced the way the values saved
        // above are, because a nested fragment inherits each of those
        // and needs a level of its own here.
        self.activity.fragment_depth += 1;
        let line = base_line.unwrap_or_else(|| self.activity.clause_state.line());
        self.enter_fragment_level(line, base_indent);
        // `line_override` read before the replace above is also the
        // answer to "is a fragment already running", which is the one
        // extra thing `enter_fragment` needs and the only place it is
        // in hand. Nothing new is tracked for it.
        let entry = self.enter_fragment(line_override.is_some());
        let clause = interpret::TextClause {
            base_indent,
            indent,
            line_override,
            entry,
            typed,
        };
        #[cfg(any(test, feature = "pinning"))]
        let pinned = text.starts_with(interpret::PINNED_TEXT);
        match self.prepare_text(text) {
            #[cfg(any(test, feature = "pinning"))]
            Ok(text) if pinned => {
                let ran = pinned!(
                    self,
                    crate::pinning::PinKind::Interpret,
                    self.drive_text(Box::new(text))
                );
                self.finish_interpret(clause, ran).map(ExecOutcome::Done)
            }
            Ok(text) => Ok(ExecOutcome::Interpret(Box::new(text.of_clause(clause)))),
            Err(failure) => self
                .finish_interpret(clause, Err(failure))
                .map(ExecOutcome::Done),
        }
    }

    /// The rest of the `INTERPRET` clause that `clause` was kept for, whose
    /// text answered `flow`: the conditions the text leaves queued, and the
    /// clause's own state put back.
    pub(crate) fn finish_interpret(
        &mut self,
        clause: interpret::TextClause,
        flow: Result<Flow, Failure>,
    ) -> Result<Flow, Failure> {
        let interpret::TextClause {
            base_indent,
            indent,
            line_override,
            entry,
            typed,
        } = clause;
        // A condition still queued at this depth when the fragment runs to
        // its end is owed by the `INTERPRET` clause, whose own boundary
        // delivers it: the fragment's last boundary has run, so only a
        // condition that a handler it delivered queued can be left
        // (`r[instr.interpret.deviation.199]`). Where the fragment failed
        // with a condition, the `CALL ON` routines its failing clause queued
        // are owed by the `INTERPRET` clause too, as by a clause written
        // directly, and run where that condition is taken: before control
        // goes to a SIGNAL trap's label (`r[cond.traps.signal.call]`), or
        // where the CATCH or FINALLY clause that takes it starts
        // (`r[instr.interpret.pending.handlers]`). A `RETURN` in the text ends
        // the INTERPRET clause's own activation, and a `SIGNAL` goes to its
        // label, and in both the clause's boundary delivers it first. One
        // left when the fragment ends by `EXIT` dies with it, as every
        // other handler that activation still owes does, and so does one
        // left by a `LEAVE` or `ITERATE` out of the text, which are errors
        // there; the drop also keeps an `INTERPRET` in a loop from
        // accumulating undeliverable ones.
        let depth = self.activity.fragment_depth;
        if matches!(
            &flow,
            Err(Failure::Raised(_)) | Ok(Flow::Next | Flow::Return(_) | Flow::Signal(_))
        ) {
            for pending in &mut self.activity.pending_traps {
                if pending.fragment_depth == depth {
                    pending.fragment_depth = depth - 1;
                }
            }
        } else {
            self.activity
                .pending_traps
                .retain(|pending| pending.fragment_depth != depth);
            if !self.activity.pending_traps.is_empty()
                && matches!(&flow, Ok(Flow::Exit(_)) | Err(Failure::Exited(_)))
            {
                self.pass_halt_out_of_exit();
            }
        }
        // **Nothing deeper than the fragment just left may survive
        // it**, which is the invariant that lets the delivery key be
        // an equality rather than a comparison: a deeper entry would
        // belong to a fragment that already ran this same discard on
        // its own way out, and a boundary out here would then have to
        // decide whether it inherits one. Asserted rather than
        // reasoned about, because the discard runs inside a
        // `deliver_pending_traps` that a handler can have re-entered.
        debug_assert!(
            self.activity
                .pending_traps
                .iter()
                .all(|pending| pending.fragment_depth < depth),
            "a condition queued inside a fragment outlived that fragment's own exit"
        );
        self.activity.fragment_depth -= 1;
        self.leave_fragment_level();
        self.leave_fragment(entry);
        // A `RAISE`'s `EXIT` leaves the frame where its `RETURN` would. One
        // that ended an internal call made in the fragment has already marked
        // this activation, when that call returned.
        let exit_raised = self
            .activation()
            .cold
            .as_deref()
            .is_some_and(|cold| cold.exit_raised);
        if matches!(&flow, Ok(Flow::Return(_))) || exit_raised && matches!(&flow, Ok(Flow::Exit(_)))
        {
            self.activation_mut().cold_mut().ended_in_fragment = true;
        }
        // The `INTERPRET` clause is the one stopped on again.
        self.activity.clause_state.current_value_indent = base_indent;
        self.activity.activation_indent = indent;
        self.activity.replace_clause_line_override(line_override);
        // The string's clauses are code of their own for settling a failed
        // send, as an internal routine's are (`r[class.message.send.settled]`).
        match (self.settle_text_sends(flow), typed) {
            (Ok(Flow::Next), Some(typed)) => Ok(typed),
            // An error in the text that no trap takes is reported as an error
            // of a line read at the stop, and a typed EXIT still ends the
            // program (`r[env.debugging.input.transfer.interpret.error]`).
            (Err(Failure::Raised(raised)), Some(exit @ Flow::Exit(_)))
                if self.untrapped_syntax(&raised) =>
            {
                self.report_debug_error(&raised);
                Ok(exit)
            }
            // The mark of an error in reading the text is this clause's alone,
            // so it does not reach an INTERPRET that runs this one.
            (Err(Failure::Raised(mut raised)), _) if raised.delivery.marks.unread_text() => {
                raised.delivery.marks.clear_unread_text();
                Err(Failure::Raised(raised))
            }
            (flow, _) => flow,
        }
    }

    /// Whether `raised` is a `SYNTAX` error that the typed EXIT goes before:
    /// one that no trap of the running code takes, and, though a trap would
    /// take them, one that a RAISE without RETURN raised and the error of
    /// reading the text. A CATCH clause does not count.
    #[cold]
    #[inline(never)]
    fn untrapped_syntax(&self, raised: &crate::error::Raised) -> bool {
        raised.condition == "SYNTAX"
            && (raised.delivery.search != crate::error::Search::Here
                || raised.delivery.marks.unread_text()
                || self.trap_for(b"SYNTAX").is_none())
    }

    /// Whether the code stopped at an `INTERPRET` clause is an internal
    /// routine or the text of another `INTERPRET`, where an EXIT typed at the
    /// stop does not wait for the clause's text.
    fn exit_typed_leaves_at_once(&self) -> bool {
        let activation = self.activation();
        activation.entry == crate::activation::Entry::InternalCall
            || self
                .activity
                .fragments
                .last()
                .is_some_and(|level| level.owner == activation.id)
    }

    /// `OPTIONS`'s work after its expression, from its value: the string
    /// request and the `>>>` line, and nothing else, which `Op::ExecValue`
    /// runs.
    pub(crate) fn exec_options_value(&mut self, value: ObjRef) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        let value = self.required_string_value(value)?;
        let text = self.to_text(value).to_vec();
        self.trace_result(self.activity.clause_state.current_value_indent, &text);
        Ok(())
    }

    /// The expression an instruction [`crate::ir::Op::ExecValue`] runs is
    /// evaluated from, at slot `0`: `NUMERIC`'s operand, `TRACE VALUE`'s, the
    /// environment-naming `ADDRESS VALUE`'s, `OPTIONS`'s, `INTERPRET`'s, a
    /// command clause's, the command of `ADDRESS env command` and `REPLY`'s.
    /// `None` for every other instruction, which compiles as before.
    pub(crate) fn exec_value_expression<'a>(
        body: &'a CodeBody,
        kind: &'a InstructionKind,
    ) -> Option<ExprRef<'a>> {
        let expression = match kind {
            InstructionKind::Numeric {
                expression: Some(expression),
                ..
            }
            | InstructionKind::Trace(correxxt_parse::Trace::Value(expression)) => expression,
            InstructionKind::Address(address)
                if address.command.is_none() && address.environment.is_none() =>
            {
                address.dynamic.as_ref()?
            }
            // The command alone: its environment is a name, never computed
            // (`r[instr.address.command]`), which the image decoder checks.
            InstructionKind::Address(address) if address.command.is_some() => {
                address.command.as_ref()?
            }
            InstructionKind::Options { expression } | InstructionKind::Interpret { expression } => {
                expression
            }
            InstructionKind::Command { expression } | InstructionKind::Reply { expression } => {
                expression.as_ref()?
            }
            _ => return None,
        };
        Some(body.expr(*expression))
    }

    /// Whether the instruction [`Interp::exec_value_expression`] names runs
    /// from its value as [`crate::ir::Op::ExecWith`], whose rest answers an
    /// `ExecOutcome`, rather than as [`crate::ir::Op::ExecValue`].
    pub(crate) fn exec_value_transfers(kind: &InstructionKind) -> bool {
        matches!(
            kind,
            InstructionKind::Interpret { .. }
                | InstructionKind::Command { .. }
                | InstructionKind::Reply { .. }
        ) || matches!(kind, InstructionKind::Address(address) if address.command.is_some())
    }

    /// [`crate::ir::Op::Exec`]'s work, or [`crate::ir::Op::ExecWith`]'s from
    /// register `src`: the one arm both ops share in the driver.
    #[inline]
    pub(crate) fn exec_op(
        &mut self,
        code: &Code<'_>,
        registers: RegFrame<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        src: Option<u16>,
    ) -> Result<ExecOutcome, Failure> {
        match src {
            None if let InstructionKind::Guard(guard) = &instruction.kind => {
                #[cfg(test)]
                if let Some(parked) = self.scripted_park() {
                    return Ok(parked);
                }
                self.exec_guard(index, guard)
            }
            None => self.exec_instruction(
                code,
                index,
                instruction,
                source,
                self.activity.region_procedure_permitted(),
            ),
            Some(src) => self.exec_with(code, registers, index, instruction, source, src),
        }
    }

    /// The outcome a test scripted for the next [`crate::ir::Op::Exec`] or
    /// [`crate::ir::Op::ExecWith`] to answer in place of running its
    /// instruction (`crate::scheduler::script`).
    #[cfg(test)]
    fn scripted_park(&self) -> Option<ExecOutcome> {
        match crate::scheduler::take_scripted() {
            Some(crate::scheduler::Scripted::Park) => {
                Some(ExecOutcome::Park(crate::scheduler::ParkReason::Sleep {
                    deadline: self.now(),
                }))
            }
            _ => None,
        }
    }

    /// [`crate::ir::Op::ExecWith`]: the instruction `instruction` from the
    /// value its expression left in register `src`, with what `Op::Exec`
    /// hands `exec_instruction`. A `RAISE` or a `THROW` runs from the
    /// registers its parts filled from `src` on.
    #[inline(never)]
    pub(crate) fn exec_with(
        &mut self,
        code: &Code<'_>,
        registers: RegFrame<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        src: u16,
    ) -> Result<ExecOutcome, Failure> {
        debug_assert!(
            (Self::exec_value_expression(code.body, &instruction.kind).is_some()
                && Self::exec_value_transfers(&instruction.kind))
                || matches!(&instruction.kind,
                    InstructionKind::Raise(raise) | InstructionKind::Throw(raise)
                    if matches!(RaiseLayout::of(raise), Ok(Some(_))))
                || matches!(&instruction.kind, InstructionKind::Forward(_)),
            "Op::ExecWith on an instruction exec_value_transfers does not name"
        );
        #[cfg(test)]
        if let Some(parked) = self.scripted_park() {
            return Ok(parked);
        }
        if let InstructionKind::Interpret { .. } = &instruction.kind {
            return self.exec_interpret_value(index, instruction, source, registers.get(src));
        }
        if let InstructionKind::Raise(_) | InstructionKind::Throw(_) = &instruction.kind {
            return self
                .raise_from_registers(instruction, registers, src)
                .map(ExecOutcome::Done);
        }
        if let InstructionKind::Forward(forward) = &instruction.kind {
            return self.exec_forward_evaluated(code, forward, registers, src);
        }
        let value = registers.get(src);
        match &instruction.kind {
            // A command that blocked re-runs this op when it is woken, as a
            // blocked `Op::Exec` re-runs its instruction, and ends there: the
            // command is neither evaluated nor issued again.
            InstructionKind::Command { .. } | InstructionKind::Address(_)
                if self.blocked_command_woken(index) =>
            {
                self.end_blocked_command(index, instruction, source)
            }
            // An `ADDRESS env command WITH ...` opened its command and
            // resolved its redirections in ops of its own.
            InstructionKind::Address(address) if address.io.is_some() => {
                self.exec_opened_command(instruction, index, source)
            }
            InstructionKind::Command { .. } | InstructionKind::Address(_) => {
                let environment = match &instruction.kind {
                    // A computed environment is never written with a command
                    // (`r[instr.address.command]`), and the image decoder
                    // refuses one.
                    InstructionKind::Address(address) if address.dynamic.is_some() => {
                        return Err(Loud::instruction(&instruction.kind).into());
                    }
                    InstructionKind::Address(address) => {
                        Some(address.environment.as_deref().unwrap_or_default())
                    }
                    _ => None,
                };
                // Before the expression's ops, the clause read this indent,
                // and they put it back: a call in the expression that returns
                // has restored it, and one that does not (a `SIGNAL` out of
                // the callee, a raise) leaves the clause before this op runs.
                let indent = self.activity.clause_state.current_value_indent;
                // **The configuration is this command's alone.** An `ADDRESS`
                // that carries a command never sets the address, so it stores
                // nothing under the name -- measured, a later command in the
                // same program is not redirected and the stem it filled keeps
                // its one line.
                self.exec_command_value(
                    code,
                    instruction,
                    index,
                    source,
                    value,
                    indent,
                    environment,
                )
            }
            // `Op::ReplyCheck` made the check that comes before the
            // expression.
            InstructionKind::Reply { .. } => {
                debug_assert!(
                    self.activation().method_identity.is_some(),
                    "Op::ExecWith replied outside a method, past an Op::ReplyCheck that refuses it"
                );
                // Recorded after the expression's ops, which have finished,
                // so the pins in force are the clause's own.
                park_point!(self, crate::pinning::ParkKind::Reply);
                self.exec_reply_value(Some(value))
            }
            kind => Err(Loud::instruction(kind).into()),
        }
    }

    /// [`crate::ir::Op::ExecValue`] `op`: the instruction `instruction` from
    /// the value its expression left in the op's register; or
    /// [`crate::ir::Op::RaisePart`], which shares the driver's arm.
    #[inline(never)]
    pub(crate) fn exec_value(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        registers: RegFrame<'_>,
        op: &crate::ir::Op,
    ) -> Result<(), Failure> {
        let src = match *op {
            crate::ir::Op::RaisePart { part, src, .. } => {
                return self.raise_part(instruction, registers, part, src);
            }
            crate::ir::Op::ForwardPart { part, src, .. } => {
                return self.forward_part(registers, part, src);
            }
            crate::ir::Op::ExecValue { src, .. } => src,
            _ => return Err(Loud::instruction(&instruction.kind).into()),
        };
        let value = registers.get(src);
        debug_assert!(
            Self::exec_value_expression(code.body, &instruction.kind).is_some()
                && !Self::exec_value_transfers(&instruction.kind),
            "Op::ExecValue on an instruction exec_value_expression does not name, or one \
             that runs as Op::ExecWith"
        );
        match &instruction.kind {
            InstructionKind::Numeric { setting, .. } => {
                self.exec_numeric_value(setting, Some(value))
            }
            InstructionKind::Trace(correxxt_parse::Trace::Value(_)) => {
                self.exec_trace_value(code, value)
            }
            InstructionKind::Address(address) => self.exec_address_value(code, address, value),
            InstructionKind::Options { .. } => self.exec_options_value(value),
            kind => Err(Loud::instruction(kind).into()),
        }
    }

    /// The stepped clause a loop's test region runs in, around the header
    /// clause `entry` [`Interp::open_loop_test`] opened: only the temps frame
    /// the condition's evaluation pushes into, since the echo, the line and
    /// the indent are the pass boundary's. The region closes as a `DO`
    /// region does, with no boundary, because `Op::LoopTested` runs the
    /// header clause's own.
    #[inline(never)]
    pub(crate) fn enter_loop_test_clause(&mut self, entry: ClauseEntry) -> SteppedClause {
        let temps_at_entry = self.roots.activity().temps_len();
        let frame = self.roots.activity_mut().push_frame();
        SteppedClause {
            entry,
            frame,
            temps_at_entry,
        }
    }

    /// The [`SteppedClause`] for a clause compiled code opened itself, with
    /// every write [`Interp::enter_stepped_clause`] makes already made
    /// (`crate::ir::drive::jit_host`), so that the interpreter can close it.
    #[cfg(feature = "jit")]
    pub(crate) fn adopt_stepped_clause(&mut self) -> SteppedClause {
        let entry = self.adopt_clause_entry();
        let temps_at_entry = self.roots.activity().temps_len();
        let frame = self.roots.activity_mut().push_frame();
        SteppedClause {
            entry,
            frame,
            temps_at_entry,
        }
    }

    /// [`Interp::enter_stepped_clause`]'s bookkeeping for a clause an
    /// interactive-debug `=` re-runs: takes and answers the indent it is
    /// re-run at, or ends the one recorded for an earlier clause.
    #[cold]
    #[inline(never)]
    fn note_rerun(&mut self, index: usize) -> Option<usize> {
        let rerun = self.activity.replace_rerun_indent(None);
        let here = self.running_activation().map(|activation| activation.id);
        match (rerun, here) {
            (Some(indent), Some(program)) => {
                self.activity
                    .set_rerun_failure_indent(Some((program, index, indent)));
            }
            _ => {
                if self
                    .activity
                    .rerun_failure_indent()
                    .is_some_and(|(program, at, _)| Some(program) == here && at == index)
                {
                    self.activity.set_rerun_failure_indent(None);
                }
            }
        }
        rerun
    }

    /// Makes the instruction at `index` the clause the frame readers see:
    /// the activation's own, or the running fragment's.
    #[inline(always)]
    pub(crate) fn enter_clause_index(&mut self, index: usize) {
        if self.activity.clause_line_override().is_none() {
            self.activity.clause_state.current_clause_index = index;
        } else {
            self.activity.fragment_clause = index;
        }
    }

    /// Closes the stepped clause `entry` opened, around `ran` -- everything
    /// [`crate::ir::Op::Clause`] owes once the clause's own work has
    /// run.
    #[inline(always)]
    pub(crate) fn leave_stepped_clause<T: ClauseValue>(
        &mut self,
        entry: SteppedClause,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        ran: Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        debug_assert!(
            ran.is_err() || self.roots.activity().temps_len() >= entry.temps_at_entry,
            "step popped below its own temps watermark ({} -> {}), so it \
             discarded roots it did not push",
            entry.temps_at_entry,
            self.roots.activity().temps_len()
        );
        self.roots.activity_mut().pop_frame(entry.frame);
        if ran.is_err() {
            self.record_failure_site(code, index, source, instruction);
        }
        // **A `DO`/`LOOP`'s step is not a clause, so it owes no boundary** --
        // `Interp::leave_clause_without_boundary` has the mechanism and the
        // transcript. **An `ITERATE` owes none either**: the loop is re-tested
        // from inside the instruction, so the one boundary of that clause
        // follows the re-test -- the header clause the loop runs for it,
        // `Interp::flat_loop_step_escaped` for the flat one.
        // **Nor does a `LEAVE` whose search finds nothing to leave**: its
        // 28.1 or 28.3 is the clause's own failure, so the trap handlers a
        // boundary would deliver never run (`r[instr.leave.error.trap]`).
        // The check runs only when the boundary has something to do.
        let outcome = match &instruction.kind {
            InstructionKind::Do(_) | InstructionKind::Loop(_) | InstructionKind::Iterate { .. } => {
                self.leave_clause_without_boundary(entry.entry, ran)
            }
            // Labels and the CATCH header precede the executable clause
            // that delivers calls postponed by a transfer.
            InstructionKind::Label { .. }
            | InstructionKind::Catch(_)
            | InstructionKind::Finally { .. }
                if !self.clause_exits
                    && self.activity.pending_traps.iter().any(|pending| {
                        pending.activation == self.activation().id
                            && pending.fragment_depth == self.activity.fragment_depth
                            && pending.boundary == crate::TrapBoundary::AfterTransfer
                    }) =>
            {
                self.leave_clause_without_boundary(entry.entry, ran)
            }
            InstructionKind::Leave { name }
                if (self.clause_exits || !self.activity.pending_traps.is_empty())
                    && leave_finds_no_target(code, index, *name) =>
            {
                self.leave_clause_without_boundary(entry.entry, ran)
            }
            _ => self.leave_clause(entry.entry, ran),
        };
        // The clause's *own* failure came back as `Ran(Err(_))` and was
        // recorded just above; this `Err` is the boundary's, and it is the
        // same clause that owes the site. Recording it twice is harmless --
        // `record_failure_at`'s first-wins guard makes the second call a
        // no-op -- and recording it in neither place is what the measurement
        // in `Op::Clause`'s region's doc comment describes.
        if outcome.is_err() {
            self.record_failure_site(code, index, source, instruction);
        }
        outcome
    }

    /// The stepped-clause boundary for a clause that produced **neither a
    /// `Flow` nor a failure**, with nothing queued to deliver.
    #[inline(always)]
    pub(crate) fn finish_plain_clause(&mut self, entry: SteppedClause) {
        debug_assert!(
            self.roots.activity().temps_len() >= entry.temps_at_entry,
            "step popped below its own temps watermark ({} -> {}), so it \
             discarded roots it did not push",
            entry.temps_at_entry,
            self.roots.activity().temps_len()
        );
        self.roots.activity_mut().pop_frame(entry.frame);
        self.spend_clause_entry(entry.entry);
    }

    /// Emits the runtime-gated opening line and reports a refusal, which the
    /// driver raises before running any operation of the clause.
    #[cold]
    #[inline(never)]
    pub(crate) fn open_with_runtime_trace(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        index: usize,
    ) -> bool {
        let Some(instruction) = code.body.instructions.get(index) else {
            return false;
        };
        let indent = self.activity.clause_state.current_value_indent;
        let is_label = matches!(instruction.kind, InstructionKind::Label { .. });
        let is_command = crate::trace::echoes_as_command(&instruction.kind);
        if self.tracing_clause(is_label, is_command)
            && let Some((line, text)) = self.clause_site(source, instruction)
        {
            self.trace_stepped_clause(is_label, is_command, line, indent, &text);
        }
        !self.activity.pending_traps.is_empty() && self.trace_failure_queued()
    }

    /// Whether the clause at `index` of the running activation is a CATCH
    /// clause that was echoed as it took its condition, which its opening
    /// does not echo again. Answered once.
    pub(crate) fn take_catch_echo(&mut self, index: usize) -> bool {
        if self.activity.catch_echoed.is_none() {
            return false;
        }
        let here = (self.activation().id, index);
        self.activity
            .catch_echoed
            .take_if(|echoed| *echoed == here)
            .is_some()
    }

    /// What the pause taken as the CATCH clause at `index` of the running
    /// activation took its condition answered, which the clause answers in
    /// place of a pause of its own. Answered once.
    pub(crate) fn take_catch_pause(
        &mut self,
        index: usize,
    ) -> Option<crate::run::interpret::Pause> {
        self.activity.catch_paused.as_ref()?;
        let here = self.activation().id;
        self.activity
            .catch_paused
            .take_if(|(activation, at, _)| *activation == here && *at == index)
            .map(|(_, _, pause)| pause)
    }

    /// The same echo with **no gate at all**, for a caller that has already
    /// decided ([`crate::ir::Op::TraceClause`], whose presence in a chunk is
    /// that decision).
    pub(crate) fn echo_compiled_clause(
        &mut self,
        source: Option<&ProgramSource>,
        instruction: &Instruction,
        indent: usize,
    ) {
        // The banner the stepped path owes too, and this path owes it for the
        // same reason: it is the first traced clause of the activation that
        // carries it. Reached when the setting was already `?R` at compile
        // time -- `RXTRACE=ON` is the case, where a `TRACE ?R` instruction
        // leaves the chunk stale and takes the stepped path instead.
        self.trace_debug_source();
        if let Some((line, text)) = self.clause_site(source, instruction) {
            let start = self.trace.len();
            crate::trace::push_clause(&mut self.trace, line, indent, &text);
            self.route_trace_line(start);
        }
    }

    /// The indent the error report echoes the clause at `index` with: the
    /// indent a debug pause's `=` echoed it at when it ran the clause again
    /// (`r[env.debugging.input.iterate]`), else its own printed indent.
    fn failure_indent(&self, code: &Code<'_>, index: usize) -> usize {
        let here = self.running_activation().map(|activation| activation.id);
        match self.activity.rerun_failure_indent() {
            Some((program, at, indent)) if Some(program) == here && at == index => indent,
            _ => self.printed_indent(code, index),
        }
    }

    /// Resolves `instruction`'s own clause (and its statically-derived
    /// indent, `static_indent`) into `self.failure_site`, first call wins,
    /// when `source` is `Some`.
    pub(crate) fn record_failure_site(
        &mut self,
        code: &Code<'_>,
        index: usize,
        source: Option<&ProgramSource>,
        instruction: &Instruction,
    ) {
        let indent = self.failure_indent(code, index);
        self.record_failure_at(source, instruction, indent);
    }

    /// Assigns `blame`'s own clause to `self.failure_site` at exactly
    /// `indent` spaces, first call wins, when `source` is `Some`.
    pub(crate) fn record_failure_at(
        &mut self,
        source: Option<&ProgramSource>,
        blame: &Instruction,
        indent: usize,
    ) {
        if self.activity.failure_site.is_some() {
            return;
        }
        if let Some((line, text)) = self.clause_site(source, blame) {
            let traceable = source.is_none_or(ProgramSource::is_traceable);
            self.activity.failure_site =
                Some(match self.sourceless_site(line, indent, traceable) {
                    Some(site) => site,
                    None => match self.compiled_method_site(line, &text, indent) {
                        Some(site) => site,
                        None => match self.required_package_site(line, &text, indent) {
                            Some(site) => site,
                            None => FailureSite::Clause { line, text, indent },
                        },
                    },
                });
        }
    }

    /// The frame a level in a package a `::REQUIRES` loaded contributes, or
    /// `None` for a level in the program the command line started.
    fn required_package_site(
        &self,
        line: usize,
        text: &[u8],
        indent: usize,
    ) -> Option<FailureSite> {
        let program_id = self.running_activation()?.program_id;
        let name = self.required_paths.get(&program_id)?.to_vec();
        Some(FailureSite::Named {
            line,
            indent,
            text: text.to_vec(),
            name,
        })
    }

    /// The name a level of `program_id` reports in place of the program's
    /// path: a method or routine made from source text names itself, and
    /// a required package its path. `None` for the program's own code.
    pub(crate) fn reported_program_name(
        &self,
        program_id: crate::plan::ProgramId,
    ) -> Option<Vec<u8>> {
        self.compiled_method_names
            .get(&program_id)
            .or_else(|| self.required_paths.get(&program_id))
            .map(|name| name.to_vec())
    }

    /// The frame a level inside a method compiled from source text
    /// contributes, or `None` for a level in a program's own body.
    fn compiled_method_site(&self, line: usize, text: &[u8], indent: usize) -> Option<FailureSite> {
        let program_id = self.running_activation()?.program_id;
        let name = self.compiled_method_names.get(&program_id)?.to_vec();
        Some(FailureSite::Named {
            line,
            indent,
            text: text.to_vec(),
            name,
        })
    }

    /// The frame a level in the interpreter's own library or in code whose
    /// source is not `traceable` contributes, or `None` for a level whose
    /// clause the traceback shows.
    fn sourceless_site(
        &mut self,
        line: usize,
        indent: usize,
        traceable: bool,
    ) -> Option<FailureSite> {
        let program_id = self.running_activation()?.program_id;
        let library = self.library_programs.contains(&program_id);
        if traceable && !library {
            return None;
        }
        let package = match library {
            true => crate::LIBRARY_PACKAGE_NAME.to_vec(),
            false => self.program_display_name(program_id).to_vec(),
        };
        let mut text = self.sourceless_line(0, &package);
        // Under the library-debug switch (debug builds only), a frame inside
        // a replacement class names our own file and line.
        if library && let Some(shown) = correxxt_lib::debug_frame(line) {
            text = shown.into_bytes();
        }
        Some(FailureSite::Named {
            line,
            indent,
            text,
            name: package,
        })
    }

    /// The sourceless trace line for the activation at `depth`, in `package`: a
    /// method names itself and its scope, a routine (an external call: a
    /// `::ROUTINE`, a `Routine` object, an external program and a package's
    /// prologue) its name, and the program `rexx` started and an internal call
    /// neither.
    #[cold]
    #[inline(never)]
    pub(crate) fn sourceless_line(&mut self, depth: usize, package: &[u8]) -> Vec<u8> {
        let Some(activation) = self.frame_at(depth) else {
            return Raised::sourceless_program_line(package);
        };
        // Copied out rather than borrowed: the scope's `~id` is read through
        // `self.classes()`, which takes `&mut self`.
        let identity = activation
            .method_identity
            .as_ref()
            .map(|identity| (identity.name.to_vec(), identity.scope));
        let routine = match activation.entry {
            crate::activation::Entry::Routine => true,
            crate::activation::Entry::TopLevel => {
                activation.call_type != crate::activation::CallType::Command
            }
            crate::activation::Entry::InternalCall | crate::activation::Entry::Method => false,
        };
        // A package's prologue is named for its package, as its frame is.
        let name = match (activation.entry, activation.call_type) {
            (crate::activation::Entry::TopLevel, crate::activation::CallType::Requires) => {
                self.program_display_name(activation.program_id).to_vec()
            }
            _ => activation.invoked_as().to_vec(),
        };
        match identity {
            Some((name, scope)) => {
                let scope = self.scope_id(scope);
                Raised::sourceless_method_line(&name, &scope, package)
            }
            None if routine => Raised::sourceless_routine_line(&name, package),
            // The library's own prologue is a program rather than a method.
            // Reachable only if the bootstrap itself fails, which ends the
            // interpreter -- rendered rather than left to the clause echo so
            // that path does not print a library source line.
            None => Raised::sourceless_program_line(package),
        }
    }

    /// Captures where the `LEAVE`/`ITERATE` at `index` sits, the instant it
    /// steps and before any propagation: see `LeaveOrigin`.
    #[inline]
    pub(crate) fn leave_origin(&self, code: &Code<'_>, index: usize) -> LeaveOrigin {
        let indent = self.failure_indent(code, index);
        LeaveOrigin {
            index: u32::try_from(index).expect("a compiled body's indexes fit its ops"),
            // An indent past the range is one no line can be printed at.
            indent: u32::try_from(indent).unwrap_or(u32::MAX),
        }
    }

    /// Records the `LEAVE`/`ITERATE` at `origin` as the failing clause, first
    /// call wins, at `origin`'s own captured indent.
    #[cold]
    #[inline(never)]
    pub(crate) fn record_leave_failure(
        &mut self,
        body: &CodeBody,
        source: Option<&ProgramSource>,
        origin: LeaveOrigin,
    ) {
        if let Some(instruction) = body.instructions.get(origin.index()) {
            self.record_failure_at(source, instruction, usize::cast_from(origin.indent));
        }
    }

    /// The condition a source that does not parse raises, its failing clause
    /// recorded as a level of its own.
    /// `name` is the source's where it is not the running program: a file or
    /// a package compiled from lines. An `INTERPRET` fragment's clause is
    /// reported at the line of the clause running it.
    ///
    /// An `EXTERNAL` the parse passed the resolution point for
    /// ([`correxxt_parse::Rejected::binds`]) is resolved first, and its refusal is
    /// reported in place of the parse error, as translation meets it first.
    pub(crate) fn raise_parse_failure(
        &mut self,
        rejected: &correxxt_parse::Rejected,
        name: Option<&[u8]>,
    ) -> Failure {
        let source = &rejected.source;
        for directive in &rejected.binds {
            let Err(refusal) = self.resolve_external(&directive.kind) else {
                continue;
            };
            let Failure::Raised(mut raised) = refusal.failure else {
                return refusal.failure;
            };
            let line = source.line_of(directive.clause_span.start);
            raised.position = u32::try_from(line).unwrap_or(0);
            let text = source
                .join_span(directive.clause_span.clone())
                .map(std::borrow::Cow::into_owned)
                .unwrap_or_default();
            self.untranslated_origin(source, line, name);
            return self.raise_translation_failure(*raised, line, text, name);
        }
        let line = match source.kind() {
            correxxt_parse::SourceKind::Interpret => self.activity.clause_state.line(),
            correxxt_parse::SourceKind::Program | correxxt_parse::SourceKind::Lines => {
                rejected.error.line(source)
            }
        };
        let (mut raised, text) = Raised::parse_failure(&rejected.error, source, line);
        if source.kind() == correxxt_parse::SourceKind::Interpret {
            raised.delivery.marks.set_unread_text();
        }
        self.untranslated_origin(source, line, name);
        self.raise_translation_failure(raised, line, text, name)
    }

    /// Makes the source named `name` that failed to translate at `line` the
    /// failure's origin: the condition object's `PROGRAM` names it and its
    /// `PACKAGE` is a package of its own holding the source and nothing it
    /// declares, as the parser builds one before it translates.
    #[cold]
    fn untranslated_origin(
        &mut self,
        source: &correxxt_parse::ProgramSource,
        line: usize,
        name: Option<&[u8]>,
    ) {
        let Some(name) = name else {
            return;
        };
        if self.activity.failure_origin.is_some() {
            return;
        }
        let lines: Vec<&[u8]> = (1..=source.line_count())
            .map(|n| source.line(n).unwrap_or_default())
            .collect();
        let Ok(mut untranslated) =
            correxxt_parse::program_from(correxxt_parse::ProgramSource::from_lines(&[]))
        else {
            return;
        };
        untranslated.source = correxxt_parse::ProgramSource::from_lines(&lines);
        let program = self.load_program(Rc::new(untranslated.into()));
        self.compiled_method_names.insert(program, name.into());
        self.activity.failure_origin = Some((Package::Program(program), Some(line)));
    }

    /// [`Interp::raise_parse_failure`]'s condition, `raised` echoing `text`
    /// on `line`.
    fn raise_translation_failure(
        &mut self,
        raised: Raised,
        line: usize,
        text: Vec<u8>,
        name: Option<&[u8]>,
    ) -> Failure {
        let site = match name {
            Some(name) => FailureSite::Named {
                line,
                indent: 0,
                text,
                name: name.to_vec(),
            },
            // An `INTERPRET` string's clause, reported as a level of the
            // code running it: a method built from strings or a package a
            // `::REQUIRES` loaded is named on the major line as the clause's
            // own level is.
            None => match self
                .compiled_method_site(line, &text, 0)
                .or_else(|| self.required_package_site(line, &text, 0))
            {
                Some(site) => site,
                None => FailureSite::Clause {
                    line,
                    text,
                    indent: 0,
                },
            },
        };
        let program = match name {
            Some(name) => name.to_vec(),
            None => self
                .running_program()
                .map(|id| self.program_display_name(id).to_vec())
                .unwrap_or_default(),
        };
        self.record_compile_frame(&site, &program);
        self.activity.failure_site.get_or_insert(site);
        self.seal_site_level();
        raised.into()
    }

    /// The `COMPILE` frame of a translation of `program` failing at `site`,
    /// unless a frame is already recorded.
    pub(crate) fn record_compile_frame(&mut self, site: &FailureSite, program: &[u8]) {
        if self.activity.failure_frame.is_some() {
            return;
        }
        let Some(line) = site.line() else {
            return;
        };
        let mut trace_line = Vec::new();
        site.push_trace_line(&mut trace_line);
        // A compile frame has no executable.
        if let Ok(frame) = crate::dispatch::context::build_ended_frame(
            self,
            b"COMPILE",
            program,
            line,
            &[],
            &trace_line,
            Some(ObjRef::NIL),
            None,
        ) {
            self.activity.failure_frame = Some(frame);
        }
    }

    /// `text`, a file's, parsed as `form` says, or restored where it is
    /// a compiled image, or the condition it raises reported as `name`'s.
    pub(crate) fn parse_file(
        &mut self,
        text: Vec<u8>,
        name: &[u8],
        form: crate::loaded::ReadAs,
    ) -> Result<crate::loaded::LoadedProgram, Failure> {
        let source = crate::compiled::program_source(text, name)?;
        crate::loaded::read(source, form)
            .map_err(|rejected| self.raise_parse_failure(&rejected, Some(name)))
    }

    /// Closes off the level that is unwinding now, so the level above it can
    /// record its own clause.
    pub(crate) fn seal_site_level(&mut self) {
        if self.activity.propagate_absorb > 0 {
            self.activity.propagate_absorb -= 1;
            self.activity.failure_frame = None;
            return;
        }
        if matches!(
            self.activity.failure_site,
            Some(FailureSite::Reraised { .. })
        ) {
            return;
        }
        if let Some(site) = self.activity.failure_site.take() {
            self.activity.failure_sites.push(site);
        }
        if let Some(frame) = self.activity.failure_frame.take() {
            self.activity.failure_frames.push(frame);
        }
    }

    /// Builds the `StackFrame` of the running activation, which `failure` is
    /// about to leave, for a trap further out: the condition object has every
    /// frame there was at the raise, so the frames a trap unwinds are still
    /// in it.
    pub(crate) fn capture_activation_frame(&mut self, failure: &Failure) {
        let Failure::Raised(raised) = failure else {
            return;
        };
        if raised.travels() {
            self.activity.failure_propagated.level = true;
            if self.activation().entry != Entry::InternalCall {
                self.activity.failure_propagated.routine = true;
            }
        }
        if self.activity.reraise_leaving > 0 {
            self.activity.reraise_leaving -= 1;
            return;
        }
        if self.activity.failure_frame.is_some() {
            return;
        }
        let arguments =
            raised.delivery.search != Search::Top || self.activation().entry != Entry::InternalCall;
        let Ok(frame) = crate::dispatch::context::build_frame_with(self, 0, arguments) else {
            return;
        };
        self.activity.failure_frame = Some(frame);
        let origin = (
            Package::Program(self.activation().program_id),
            Some(self.activity.clause_state.line()),
        );
        self.activity.failure_origin.get_or_insert(origin);
    }

    /// The frame of a level `failure` is leaving that no activation of this
    /// crate's stands for: an ended frame of `kind` whose line and traceback
    /// line are the level's own site, and whose program is the origin.
    pub(crate) fn capture_site_frame(
        &mut self,
        failure: &Failure,
        kind: &[u8],
        name: &[u8],
        arguments: &[Option<ObjRef>],
        program: crate::plan::ProgramId,
    ) {
        if matches!(failure, Failure::Raised(raised) if raised.travels()) {
            self.activity.failure_propagated = crate::activity::Propagated::BOTH;
        }
        if self.activity.failure_frame.is_some() {
            return;
        }
        let Some((line, text)) = self.activity.failure_site.as_ref().and_then(|site| {
            let line = site.line()?;
            let mut text = Vec::new();
            site.push_trace_line(&mut text);
            Some((line, text))
        }) else {
            return;
        };
        let Ok(frame) = crate::dispatch::context::build_ended_frame(
            self, kind, name, line, arguments, &text, None, None,
        ) else {
            return;
        };
        self.activity.failure_frame = Some(frame);
        self.activity
            .failure_origin
            .get_or_insert((Package::Program(program), Some(line)));
    }

    /// The same for an `INTERPRET` fragment `failure` is leaving, whose frame
    /// is the one an interpret activation gets: no name, target or arguments,
    /// and its own invocation and context.
    pub(crate) fn capture_fragment_frame(&mut self, failure: &Failure) {
        if !matches!(failure, Failure::Raised(_)) || self.activity.failure_frame.is_some() {
            return;
        }
        let Some((line, text)) = self.activity.failure_site.as_ref().and_then(|site| {
            let line = site.line()?;
            let mut text = Vec::new();
            site.push_trace_line(&mut text);
            Some((line, text))
        }) else {
            return;
        };
        let Ok(frame) = crate::dispatch::context::build_interpret_frame(self, line, &text) else {
            return;
        };
        self.activity.failure_frame = Some(frame);
        let origin = (Package::Program(self.activation().program_id), Some(line));
        self.activity.failure_origin.get_or_insert(origin);
    }

    /// Raises the
    /// condition again from the level that is failing now, so
    /// `POSITION`, the program and the report's `line <n>` are that level's,
    /// while every level already left keeps its traceback line. A native
    /// level that named its package for the major line
    /// ([`FailureSite::Packaged`]) is one of those levels and names nothing.
    pub(crate) fn reraise_failure_levels(&mut self) {
        self.activity.failure_origin = None;
        self.activity.failure_propagated = crate::activity::Propagated::BOTH;
        self.activity.failure_reraised = true;
        self.render_failure_sites();
    }

    /// Turns the levels recorded so far into echoed lines alone, so that
    /// none of them is the line the report names: that is the line of the
    /// next level to record a clause.
    pub(crate) fn render_failure_sites(&mut self) {
        self.activity.failure_sites.render();
        if let Some(site) = &mut self.activity.failure_site {
            site.render();
        }
    }

    /// The levels an untrapped `raised` is reported with, `sites`, replaced
    /// by the lines of the `TRACEBACK` the activity kept, where it kept one:
    /// a propagated SYNTAX condition shows its object's `TRACEBACK`, every
    /// line by its string value (`r[instr.raise.propagate.traceback]`), and
    /// so does a SYNTAX or thrown condition a native call raised from a
    /// Directory that kept its lists
    /// (`r[native.calls.condition-object.frames]`), on main and on an
    /// activity a `REPLY` or `START` began alike. Read while the activity
    /// still holds the object, which roots it: the read allocates. The echo
    /// lines are replaced and the position is not: the major line still
    /// names the clause the condition was raised again in
    /// (`r[instr.raise.propagate]`).
    pub(crate) fn show_kept_traceback(&mut self, sites: &mut FailureSites, raised: &Raised) {
        let Some(object) = self.activity.traceback_object else {
            return;
        };
        if !raised.travels() {
            return;
        }
        let Ok(lines) = self.traceback_lines(object) else {
            return;
        };
        let position = sites
            .outward()
            .into_iter()
            .find(|site| site.positions())
            .and_then(|site| {
                let name = site.reported_name().map(<[u8]>::to_vec);
                match site {
                    // An object with no `POSITION` names its program with no line
                    // (`r[instr.throw.propagate.position]`).
                    FailureSite::Reraised { line: None, .. } => {
                        Some(FailureSite::Reraised { line: None, name })
                    }
                    _ => Some(FailureSite::Reraised {
                        line: Some(site.line()?),
                        name,
                    }),
                }
            });
        *sites = lines
            .into_iter()
            .map(|text| FailureSite::Rendered { text })
            .chain(position)
            .collect();
    }

    /// A message's `RESULT` raising the condition its send failed with
    /// again, `object` being that condition's object and `traceback` its
    /// `TRACEBACK` lines: the report echoes those lines and
    /// names this clause's line.
    pub(crate) fn reraise_kept_condition(
        &mut self,
        mut raised: Raised,
        object: ObjRef,
        traceback: Vec<Vec<u8>>,
    ) -> Result<Option<ObjRef>, Failure> {
        let sites = traceback
            .into_iter()
            .map(|text| FailureSite::Rendered { text })
            .collect();
        self.clear_failure_levels();
        let line = self.activity.clause_state.line();
        let name = self
            .compiled_method_site(line, &[], 0)
            .or_else(|| self.required_package_site(line, &[], 0))
            .and_then(|site| site.reported_name().map(<[u8]>::to_vec));
        let package = self
            .running_program()
            .map_or(Package::Rexx, Package::Program);
        self.activity.failure_sites = sites;
        self.activity.failure_site = Some(FailureSite::Reraised {
            line: Some(line),
            name,
        });
        self.activity.failure_origin = Some((package, Some(line)));
        self.activity.failure_propagated = crate::activity::Propagated::BOTH;
        self.activity.failure_reraised = true;
        self.activity.reraised_object = Some(object);
        raised.position = 0;
        // Raised again here, whatever the send's own delivery was: a
        // `RAISE PROPAGATE` that ended the send untrapped left it for no
        // level and with no position, and here it is offered to this
        // clause's traps and named at its line
        // (`r[class.message.result]`).
        raised.delivery.search = Search::Here;
        raised.delivery.positionless = false;
        Err(raised.into())
    }

    /// Runs `write`, a redirect target's write, where `held` may already hold a
    /// SYNTAX or thrown condition an earlier write raised: such a condition
    /// `write` raises replaces it, with its own levels in place of the earlier
    /// one's, as the handler keeps the last one its callbacks raised
    /// (`r[instr.throw.propagation]`). Any other condition, which only a
    /// `SIGNAL ON` trap of the clause's activation lets through, and any other
    /// failure is answered at once, unwinding through the handler.
    pub(crate) fn write_holding_last(
        &mut self,
        held: &mut Option<Failure>,
        write: impl FnOnce(&mut Interp) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let kept = held.is_some().then(|| self.take_failure_levels());
        match write(self) {
            Ok(()) => {
                if let Some(kept) = kept {
                    self.restore_failure_levels(kept);
                }
                Ok(())
            }
            Err(Failure::Raised(raised)) if raised.travels() => {
                *held = Some(Failure::Raised(raised));
                Ok(())
            }
            Err(failure) => Err(failure),
        }
    }

    /// Runs `end`, a step of the end of a command's redirection, while a
    /// condition that ended the command is about to be raised. A condition that
    /// `end` meets is ignored, whatever traps are in force
    /// (`r[class.commandhandler.conditions.redirected]`). Any other failure is
    /// answered.
    pub(crate) fn behind_condition(
        &mut self,
        end: impl FnOnce(&mut Interp) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        self.beside_condition(|interp| match interp.dispatching(end).0 {
            Err(Failure::Raised(_)) => Ok(()),
            ended => ended,
        })
    }

    /// Runs `step` while a condition is about to be raised, which keeps its
    /// levels and the objects that it brings, such as its `ADDITIONAL`. A
    /// SYNTAX or thrown condition that `step` meets is dropped, as the one
    /// about to be raised came later. Any other failure is answered with its
    /// own levels in place: one that a `SIGNAL ON` trap takes unwinds at once.
    pub(crate) fn beside_condition(
        &mut self,
        step: impl FnOnce(&mut Interp) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let kept = self.take_failure_levels();
        let activity = &mut self.activity;
        let brought = [
            activity.pending_additional.take(),
            activity.pending_result.take(),
            activity.pending_description.take(),
            activity.pending_rc.take(),
            activity.pending_entries.take(),
        ];
        for object in brought.into_iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        match step(self) {
            Ok(()) => {}
            Err(Failure::Raised(raised)) if raised.travels() => {}
            Err(failure) => return Err(failure),
        }
        self.clear_failure_levels();
        self.restore_failure_levels(kept);
        let activity = &mut self.activity;
        [
            activity.pending_additional,
            activity.pending_result,
            activity.pending_description,
            activity.pending_rc,
            activity.pending_entries,
        ] = brought;
        Ok(())
    }

    /// Runs `body` with a dispatcher that takes each condition raised straight
    /// into the running activation, ahead of its traps
    /// ([`Interp::dispatcher_takes`]), and answers whether it took one.
    pub(crate) fn dispatching<R>(&mut self, body: impl FnOnce(&mut Interp) -> R) -> (R, bool) {
        let dispatcher = self.running_activation().map(|activation| activation.id);
        let outer = std::mem::replace(&mut self.activity.dispatcher, dispatcher);
        let outer_trapped = std::mem::take(&mut self.activity.dispatcher_trapped);
        let ran = body(self);
        self.activity.dispatcher = outer;
        let trapped = std::mem::replace(&mut self.activity.dispatcher_trapped, outer_trapped);
        (ran, trapped)
    }

    /// The levels a failure has left, taken out with their objects pushed as
    /// temps of the frame in force, which must outlive the matching
    /// [`Interp::restore_failure_levels`].
    pub(crate) fn take_failure_levels(&mut self) -> FailureLevels {
        let activity = &mut self.activity;
        let kept = FailureLevels {
            site: activity.failure_site.take(),
            sites: std::mem::take(&mut activity.failure_sites),
            frame: activity.failure_frame.take(),
            frames: std::mem::take(&mut activity.failure_frames),
            origin: activity.failure_origin.take(),
            propagated: std::mem::take(&mut activity.failure_propagated),
            reraised: std::mem::take(&mut activity.failure_reraised),
            reraised_object: activity.reraised_object.take(),
            traceback_object: activity.traceback_object.take(),
            reraise_leaving: std::mem::take(&mut activity.reraise_leaving),
            propagate_absorb: std::mem::take(&mut activity.propagate_absorb),
            failed_sends: std::mem::take(&mut activity.failed_sends),
            thrown_objects: [None; 3],
        };
        self.root_failure_levels(&kept);
        kept
    }

    /// A copy of the levels a failure has left, which stay in place, with
    /// their objects pushed as temps as [`Interp::take_failure_levels`] does.
    pub(crate) fn copy_failure_levels(&mut self) -> FailureLevels {
        let activity = &self.activity;
        let kept = FailureLevels {
            site: activity.failure_site.clone(),
            sites: activity.failure_sites.clone(),
            frame: activity.failure_frame,
            frames: activity.failure_frames.clone(),
            origin: activity.failure_origin,
            propagated: activity.failure_propagated,
            reraised: activity.failure_reraised,
            reraised_object: activity.reraised_object,
            traceback_object: activity.traceback_object,
            reraise_leaving: activity.reraise_leaving,
            propagate_absorb: activity.propagate_absorb,
            failed_sends: activity.failed_sends.clone(),
            thrown_objects: [None; 3],
        };
        self.root_failure_levels(&kept);
        kept
    }

    fn root_failure_levels(&mut self, kept: &FailureLevels) {
        let temps = self.roots.activity_mut();
        for &object in kept
            .frame
            .iter()
            .chain(&kept.frames)
            .chain(&kept.reraised_object)
            .chain(&kept.traceback_object)
            .chain(&kept.failed_sends)
            .chain(kept.thrown_objects.iter().flatten())
        {
            temps.push_temp(object);
        }
        #[cfg(test)]
        {
            self.failure_level_roots += kept.frames.len()
                + usize::from(kept.frame.is_some())
                + usize::from(kept.reraised_object.is_some())
                + usize::from(kept.traceback_object.is_some())
                + kept.failed_sends.len();
        }
    }

    pub(crate) fn restore_failure_levels(&mut self, kept: FailureLevels) {
        let activity = &mut self.activity;
        kept.thrown_objects_pending(activity);
        activity.failure_site = kept.site;
        activity.failure_sites = kept.sites;
        activity.failure_frame = kept.frame;
        activity.failure_frames = kept.frames;
        activity.failure_origin = kept.origin;
        activity.failure_propagated = kept.propagated;
        activity.failure_reraised = kept.reraised;
        activity.reraised_object = kept.reraised_object;
        activity.traceback_object = kept.traceback_object;
        activity.reraise_leaving = kept.reraise_leaving;
        activity.propagate_absorb = kept.propagate_absorb;
        activity.failed_sends = kept.failed_sends;
    }

    /// Forgets every level a failure has left, which a trap or a report has
    /// already taken what it needs from.
    pub(crate) fn clear_failure_levels(&mut self) {
        self.forget_own_failed_sends();
        self.activity.failure_site = None;
        self.activity.failure_sites.clear();
        self.activity.failure_frame = None;
        self.activity.failure_frames.clear();
        self.activity.failure_origin = None;
        self.activity.failure_propagated = crate::activity::Propagated::default();
        self.activity.failure_reraised = false;
        self.activity.reraised_object = None;
        self.activity.traceback_object = None;
        self.activity.reraise_leaving = 0;
        self.activity.propagate_absorb = 0;
    }

    /// The clause boundary a promoted construct owes once the branch it chose
    /// has finished, which flattening removed.
    /// ```text
    /// call on user zx name h        /* h raises zy */
    /// call on user zy name g        /* g says SIGL */
    /// select
    /// when 1 = 1 then zq = raiser()
    /// end
    /// say 'after'
    /// ```
    pub(crate) fn end_promoted_branch(&mut self, flow: Flow) -> Result<Flow, Failure> {
        let line = self.activity.clause_state.line();
        match self.in_clause(line, move |_| Ok(flow))? {
            ClauseOutcome::Ran(ran) => ran,
            ClauseOutcome::Ended(exit) => Ok(Flow::Exit(exit.value())),
        }
    }

    /// Whether the `WHILE`/`UNTIL` condition of the loop at `do_index` holds,
    /// run from [`crate::ir::Chunk::conditions`]. Only a condition that reads
    /// values and is never a comma list is kept there, and only where its
    /// clause echoes no values; every other one is the loop's test region,
    /// which never comes here. A frame that runs a chunk compiled before
    /// native code first switched the trace runs it here under the setting
    /// switched to, which leaves out the lines [Deviation
    /// 166](r:native.threads.trace.deviation.166) names.
    #[inline(always)]
    pub(crate) fn loop_condition(
        &mut self,
        code: &Code<'_>,
        chunk: &crate::ir::Chunk,
        registers: RegFrame<'_>,
        do_index: usize,
        trace: ConditionTrace<'_>,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        let Some(compiled) = chunk.condition_at(do_index) else {
            return Err(Loud::loop_condition_uncompiled().into());
        };
        let value = self.run_condition(code, chunk, registers, compiled)?;
        // Never a comma list, which the test region takes.
        self.condition_value(value, trace, false, raise)
    }

    /// A compiled comma-list element owns its result line, followed by the
    /// list's result line only when the list is decided.
    #[cold]
    #[inline(never)]
    pub(crate) fn condition_list_item(
        &mut self,
        value: ObjRef,
        indent: usize,
        last: bool,
    ) -> Result<bool, Failure> {
        let holds = self.logical_list_item(value, indent)?;
        if last || !holds {
            self.trace_result(indent, if holds { b"1" } else { b"0" });
        }
        Ok(holds)
    }

    /// Everything an evaluated condition value still owes: its `>>>` or `>K>`
    /// line, and the answer to whether it holds.
    pub(crate) fn condition_value(
        &mut self,
        value: ObjRef,
        trace: ConditionTrace<'_>,
        checked: bool,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        // **The test's own temps frame, and it is a per-pass frame for the two
        // callers that are loop headers.** `WHILE` and `UNTIL` re-evaluate
        // their condition once per pass inside the enclosing `DO`
        // instruction's single frame, so the push below accumulates one
        // `ObjRef` per pass -- and one pinned heap object per pass whenever
        // the condition's result is one -- for the whole of the loop's run.
        // The value is never handed back (this answers a `bool`), so a frame
        // closed here releases it at the right time for every caller,
        // `IF`/`WHEN` included. The `?` path below leaves the pop to the outer
        // truncation, as `pop_frame`'s own doc describes.
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(value);
        if self.trace_mode().results {
            let text = self.to_text(value).to_vec();
            match trace {
                // `IF`/plain `WHEN`'s own `>>>` (`select` / `when 1 = 1 then`
                // measured to show the identical
                // shape) -- measured, `WHILE`/`UNTIL` never get this (this
                // task's report: `trace r` over a `DO WHILE` shows only `>K>
                // "WHILE" => ...`, no bare `>>>` alongside it), which is why
                // this is a variant a caller picks rather than something
                // `condition_value` decides on its own. `SELECT CASE`'s own
                // `WHEN`/`WhenCase` comparison never reaches this function at
                // all -- see `case_test`'s own trace calls instead.
                ConditionTrace::Result(indent) => self.trace_result(indent, &text),
                // `WHILE`/`UNTIL`'s own `>K>` -- re-fires every pass because the
                // condition is re-evaluated every pass, which the flat loop's
                // own call site already does.
                ConditionTrace::Keyword(indent, keyword) => {
                    self.trace_keyword(indent, keyword, &text);
                }
            }
        }
        // A comma list answers a logical constant of its own, its elements
        // having been judged one by one.
        debug_assert!(
            !checked || crate::eval::truth_without_conversion(value).is_some(),
            "a checked condition answered something other than a logical constant"
        );
        let decided = self.truth(value, raise);
        self.roots.activity_mut().pop_frame(frame);
        decided
    }

    /// [`Interp::trace_result`] for `value`'s rendering, copied only when the
    /// line prints.
    pub(crate) fn trace_value_result(&mut self, indent: usize, value: ObjRef) {
        if self.traced_mode().results {
            let text = self.to_text(value).to_vec();
            self.trace_result(indent, &text);
        }
    }

    /// `instruction`'s own clause text and the 1-based line to print it against,
    /// or `None` when `source` is `None`.
    pub(crate) fn clause_site(
        &self,
        source: Option<&ProgramSource>,
        instruction: &Instruction,
    ) -> Option<(usize, Vec<u8>)> {
        let line = self.clause_line(source, instruction)?;
        let source = source?;
        Some((
            line,
            source
                .join_span(instruction.clause_span.clone())
                .map_or_else(
                    // Visible rather than silent, matching `Raised::message`'s
                    // own reasoning for a catalogue miss: the error path is the
                    // worst place to turn a reportable condition into a crash or
                    // a blank line.
                    || b"<clause span outside the retained source>".to_vec(),
                    |bytes| bytes.into_owned(),
                ),
        ))
    }

    /// `clause_site`'s own line half, alone -- extracted so `current_clause_
    /// line` (`lib.rs`'s own doc comment on the field) can be kept fresh on
    /// every step without paying for `clause_site`'s own `join_span` text
    /// extraction, which nothing needs when only `SIGL`'s value is being
    /// computed. Identical rule, same `clause_line_override` honoured the
    /// same way, so a `SIGNAL`/`CALL` fired from inside an `INTERPRET`
    /// fragment reads the enclosing clause's own line here exactly as
    /// `clause_site` already gives the trace/error paths.
    pub(crate) fn clause_line(
        &self,
        source: Option<&ProgramSource>,
        instruction: &Instruction,
    ) -> Option<usize> {
        let source = source?;
        Some(
            self.activity
                .clause_line_override()
                .unwrap_or_else(|| source.line_of(instruction.clause_span.start)),
        )
    }

    /// [`Interp::clause_line`] for a caller that knows the instruction's
    /// **index**, which is what lets the answer come from `Plan::lines`
    /// rather than from a search.
    pub(crate) fn clause_line_at(
        &self,
        code: &Code<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
    ) -> Option<usize> {
        let source = source?;
        if let Some(line) = self.activity.clause_line_override() {
            return Some(line);
        }
        debug_assert!(
            code.body
                .instructions
                .get(index)
                .is_some_and(|at| std::ptr::eq(at, instruction)),
            "clause_line_at was given index {index} and an instruction that is not the one at \
             that index, so the table would be read for a different clause"
        );
        Some(match code.plan {
            Some(plan) => plan.line_at(instruction, source, index),
            None => source.line_of(instruction.clause_span.start),
        })
    }

    // `fragment_plan` and `slot_of` live in `plan.rs`, beside `Plan`
    // itself; `stem_assign`/`stem_set`/`stem_drop`/`stem_drop_tail`/
    // `tail_key` live in `stem.rs`, beside the rest of the stem
    // library. `read` lives in `variables.rs`, beside `Interp`'s other variable
    // entry points.
}

/// Which of the three variable shapes `name`'s own spelling is, from an
/// already-interned (or already-upcased runtime) name alone.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum NameShape {
    Simple,
    Stem,
    Compound,
}

pub(crate) fn shape_of(name: &[u8]) -> NameShape {
    // The first dot decides it: none is a simple name, one in the last
    // position is the only dot there is, and anywhere else makes a tail.
    // Found by a search that stops there rather than by counting every dot,
    // which compiled to a vectorised count on every variable read by name.
    match name.iter().position(|&b| b == b'.') {
        None => NameShape::Simple,
        Some(at) if at + 1 == name.len() => NameShape::Stem,
        Some(_) => NameShape::Compound,
    }
}

/// Splits an indirect wrapper's value into its subsidiary list's words --
/// `DROP (v)`, `EXPOSE (v)` and `PROCEDURE EXPOSE (v)` all spell the same
/// list and reach the same split.
fn split_indirect_words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&b| b == b' ' || b == b'\t')
        .filter(|word| !word.is_empty())
}

/// One legal symbol character, by the scanner's own character table
/// (`correxxt-parse`'s `character.rs`: `! . ? _ 0-9 A-Z a-z`, ASCII only --
/// `SymbolTable::intern`'s own doc says a non-ASCII byte cannot be part of a
/// symbol at all).
fn is_symbol_byte(b: u8) -> bool {
    matches!(b, b'!' | b'.' | b'?' | b'_' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z')
}

/// The longest name a subsidiary-list word may have, counted over the whole
/// compound symbol with its periods.
const MAX_SYMBOL_LENGTH: usize = 250;

/// Validates one word of an indirect subsidiary list and answers its upcased
/// name, or the condition raised for it.
fn validate_indirect_word(word: &[u8]) -> Result<Vec<u8>, Failure> {
    if !word.iter().copied().all(is_symbol_byte) {
        return Err(raised_symbol_expected(word).into());
    }
    match word[0] {
        b'0'..=b'9' => return Err(raised_digit_led(word).into()),
        b'.' => return Err(raised_dot_led(word).into()),
        _ => {}
    }
    if word.len() > MAX_SYMBOL_LENGTH {
        return Err(raised_symbol_expected(word).into());
    }
    Ok(word.to_ascii_uppercase())
}

/// Whether a `LEAVE`, bare or naming `name`, that searches outward from the
/// instruction at `index` (the `LEAVE` itself, or a block it is leaving) has
/// nothing around it that it could leave: no enclosing repeating `DO`/`LOOP`
/// for a bare one, and no enclosing `DO`, `LOOP` or `SELECT` with that label
/// for a named one. Its search ends in 28.1 or 28.3 then, because the search crosses
/// neither an `INTERPRET` nor a call. An enclosing block counts whatever path
/// reached the `LEAVE`, so the answer errs towards a target.
#[cold]
#[inline(never)]
pub(crate) fn leave_finds_no_target(code: &Code<'_>, index: usize, name: Option<SymbolId>) -> bool {
    let encloses = |end: Option<usize>| end.is_none_or(|end| end > index);
    !code.body.instructions[..index]
        .iter()
        .any(|instruction| match &instruction.kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                encloses(body.end)
                    && match name {
                        None => body.kind != LoopKind::Simple,
                        Some(name) => body.label == Some(name),
                    }
            }
            InstructionKind::Select { label, end, .. } => {
                name.is_some() && *label == name && encloses(*end)
            }
            _ => false,
        })
}

/// Whether the `LEAVE` or `ITERATE` that `flow` carries out of the block at
/// `index` has nothing around that block that it could select, so that its
/// search ends in an error (`r[instr.leave.error.trap]`). An `ITERATE` can
/// select only a repeating `DO` or `LOOP`, so a label on any other block
/// does not count for it.
pub(crate) fn escape_finds_no_target(code: &Code<'_>, index: usize, flow: &Flow) -> bool {
    match flow {
        Flow::Leave(name, _) => leave_finds_no_target(code, index, *name),
        Flow::Iterate(name, _) => {
            !code.body.instructions[..index]
                .iter()
                .any(|instruction| match &instruction.kind {
                    InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                        body.end.is_none_or(|end| end > index)
                            && body.kind != LoopKind::Simple
                            && name.is_none_or(|name| body.label == Some(name))
                    }
                    _ => false,
                })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;

impl Interp {
    /// The object a stream builtin sends its
    /// message to. An omitted or empty name and `STDIN`/`STDOUT`/`STDERR`
    /// (caselessly, with or without a trailing colon) are the standard
    /// streams; anything else is qualified and looked up in the owning
    /// activation's table by that qualified name, and a miss builds a
    /// `Stream` with the name **as written** -- `~string` answers what the
    /// program passed, while the key is the resolved path, so `a.txt` and
    /// `./a.txt` are one entry.
    ///
    /// `added` says whether a hit-or-miss may populate the table: every
    /// builtin passes it except `STATE`, `DESCRIPTION` and a `STREAM` command
    /// that is not OPEN, CLOSE or SEEK, which is why `stream(n,'S')` on an
    /// unknown name leaves nothing behind.
    ///
    /// `None` is a standard stream whose entry `.local` does not hold: each
    /// builtin answers that itself (r[env.objects.missing]).
    pub(crate) fn resolve_stream(
        &mut self,
        name: &[u8],
        input: bool,
        added: bool,
    ) -> Result<Option<ObjRef>, Failure> {
        if let Some(entry) = standard_stream_name(name, input) {
            // **The entry of `.local`, not the symbol**: a class of that name,
            // a package's `local` entry or an `.environment` entry changes what
            // `.OUTPUT` finds and not where the builtins write.
            return self.local_route(entry);
        }
        let qualified = crate::builtin::platform::qualify_name(self, name);
        if let Some(found) = self.stream_table().and_then(|table| table.get(&qualified)) {
            let directory = self.cwd_bytes().to_vec();
            if let Some(table) = self.stream_table_mut().and_then(Option::as_deref_mut) {
                table.remember(name, &directory, found.object());
            }
            return Ok(Some(found.object()));
        }
        // **The manager sees the qualified name, and only a table miss.**
        // `.Stream~new` reaches none of this, so a program that builds its
        // own stream object is never checked.
        if let Some(replacement) = self.check_stream_access(&qualified)? {
            if let Some(table) = self.stream_table_mut() {
                table.get_or_insert_with(Box::default).insert(
                    qualified.into_boxed_slice(),
                    StreamEntry::Replacement(replacement),
                );
            }
            return Ok(Some(replacement));
        }
        let built = self.new_stream_object(name)?;
        if added && let Some(table) = self.stream_table_mut() {
            table
                .get_or_insert_with(Box::default)
                .insert(qualified.into_boxed_slice(), StreamEntry::Opened(built));
        }
        Ok(Some(built))
    }

    /// What [`Interp::resolve_stream`] answers for the name `value`, where the
    /// owning activation's table still knows it from the last calls, and
    /// `None` where it has to be asked.
    pub(crate) fn remembered_stream(&self, value: ObjRef) -> Option<ObjRef> {
        let table = self.stream_table()?;
        let directory = self.cwd_bytes();
        match value.decode() {
            Decoded::Text(inline) => table.spelled(&inline, directory),
            _ => table.spelled(self.try_text(value)?, directory),
        }
    }

    /// `.Stream~new(name)`, with the name as written, in no table.
    pub(crate) fn new_stream_object(&mut self, name: &[u8]) -> Result<ObjRef, Failure> {
        let Some(class) = self.rexx_package_class(b"STREAM") else {
            // Only before the stream class library has installed, which is the
            // library bootstrap's own step.
            return Err(Loud::environment_symbol(b".STREAM").into());
        };
        let argument = self.text(name);
        self.roots.activity_mut().push_temp(argument);
        let caller = self.caller();
        pinned!(
            self,
            crate::pinning::PinKind::StreamWrapper,
            self.send_message(class, b"NEW", None, &[Some(argument)], caller)
        )?
        .ok_or_else(|| Failure::from(Raised::no_result(b"NEW")))
    }
}

impl Interp {
    /// The security manager's `STREAM` checkpoint:
    /// the object to use in place of a new `Stream`, or `None` where the manager declined or none
    /// is installed.
    ///
    /// **The manager's entry is `STREAM`, not `RESULT`.**
    fn check_stream_access(&mut self, qualified: &[u8]) -> Result<Option<ObjRef>, Failure> {
        if self.effective_security_manager().is_none() {
            return Ok(None);
        }
        let name = self.text(qualified);
        self.roots.activity_mut().push_temp(name);
        let entries = [(crate::security::key::NAME, name)];
        let Some(info) = self.security_check(crate::security::message::STREAM, &entries)? else {
            return Ok(None);
        };
        self.security_entry(info, crate::security::key::STREAM)
    }

    /// Drops `name`'s entry from the owning activation's table, which is what
    /// `LINEOUT(name)` with no string and a `CLOSE` command do after their
    /// send: the stream stays closed and the next builtin to name it builds a
    /// fresh one.
    pub(crate) fn forget_stream(&mut self, name: &[u8]) {
        let qualified = crate::builtin::platform::qualify_name(self, name);
        if let Some(table) = self.stream_table_mut().and_then(Option::as_deref_mut) {
            table.remove(&qualified);
        }
    }

    /// A manager's replacement is closed in the owning level. Removing the
    /// entries before the sends lets a trap after a failed close use the
    /// names again (spec: env.security.stream.close).
    #[cold]
    #[inline(never)]
    pub(crate) fn close_stream_replacements(
        &mut self,
        ended: &Result<Ended, Failure>,
    ) -> Option<Failure> {
        let table = self.activation_mut().streams.as_deref_mut()?;
        let replacements = table.take_replacements();
        if replacements.is_empty() {
            return None;
        }

        let frame = self.roots.activity_mut().push_frame();
        let returned = match ended {
            Ok(ended) => ended.value_ref(),
            Err(Failure::Exited(value)) => *value,
            _ => None,
        };
        for object in replacements.iter().copied().chain(returned) {
            self.roots.activity_mut().push_temp(object);
        }
        // A close that fails ends an owner that returned, exited or ran off
        // its end; one that ends on an error or a condition keeps it, and the
        // close's error is dropped (`r[env.security.stream.close.kept]`).
        let previous = match ended {
            Ok(_) | Err(Failure::Exited(_)) => None,
            Err(_) => Some(self.take_stream_close_condition()),
        };
        let failure_stands = previous.is_some();
        let mut first = None;
        for stream in replacements {
            let caller = self.caller();
            let closed = pinned!(
                self,
                crate::pinning::PinKind::StreamWrapper,
                self.send_message(stream, b"CLOSE", None, &[], caller)
            );
            if let Err(failure) = closed {
                let condition = self.take_stream_close_condition();
                if first.is_none() && !failure_stands {
                    first = Some((failure, condition));
                }
            }
        }
        let (failure, condition) = match first {
            Some((failure, condition)) => (Some(failure), Some(condition)),
            None => (None, previous),
        };
        if let Some((levels, [additional, result, description, rc, entries])) = condition {
            self.restore_failure_levels(levels);
            self.activity.pending_additional = additional;
            self.activity.pending_result = result;
            self.activity.pending_description = description;
            self.activity.pending_rc = rc;
            self.activity.pending_entries = entries;
        }
        self.roots.activity_mut().pop_frame(frame);
        failure
    }

    /// Roots a condition while the remaining `CLOSE` sends run.
    fn take_stream_close_condition(&mut self) -> (FailureLevels, [Option<ObjRef>; 5]) {
        let levels = self.take_failure_levels();
        self.hold_origin_package(levels.origin);
        let pending = [
            self.activity.pending_additional.take(),
            self.activity.pending_result.take(),
            self.activity.pending_description.take(),
            self.activity.pending_rc.take(),
            self.activity.pending_entries.take(),
        ];
        for object in pending.into_iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        (levels, pending)
    }
}

/// The `.local` name a stream name spells, or `None` for an ordinary one.
/// Matched caselessly with an optional trailing colon, and an omitted or empty
/// name is the default input or output rather than a file.
///
/// **The monitors, not the streams behind them.** the stream lookup answers
/// `.INPUT`, `.OUTPUT` and `.ERROR`, so a redirected route is followed: with
/// `.output~destination(.stderr)` pushed, `SAY`, `LINEOUT(,)` and `CHAROUT(,)`
/// go to stderr while `.stdout~lineout` stays on stdout. Note `STDERR` reaches
/// `.ERROR` rather than an `.STDERR` monitor, which is absent.
fn standard_stream_name(name: &[u8], input: bool) -> Option<&'static [u8]> {
    let bare = name.strip_suffix(b":").unwrap_or(name);
    // An omitted or empty name is the default input or output, and which one
    // depends on the caller -- measured with stdin redirected from a file,
    // `linein()` reads `l1` and `chars()` answers 9, while `charout( ,'W')`
    // writes `W` to stdout.
    if bare.is_empty() {
        return Some(if input { b"INPUT" } else { b"OUTPUT" });
    }
    if bare.eq_ignore_ascii_case(b"STDIN") {
        return Some(b"INPUT");
    }
    if bare.eq_ignore_ascii_case(b"STDOUT") {
        return Some(b"OUTPUT");
    }
    if bare.eq_ignore_ascii_case(b"STDERR") {
        return Some(b"ERROR");
    }
    None
}

/// The slot `code`'s plan bound symbol `id` to, where `id` is a simple name:
/// what [`Interp::bind_exposed`] finds by the name's shape and
/// [`Interp::slot_of`], answered from the plan. The plan splits every name
/// with a period, a stem's included, so a symbol with a slot and no split
/// is simple.
fn simple_slot(code: &Code<'_>, id: SymbolId) -> Option<usize> {
    let plan = code.plan?;
    if plan.compounds.get(id)?.is_some() {
        return None;
    }
    plan.slot_for_symbol(id)
}

/// Whether the block opened at `opener` and closed at `end` holds the
/// instruction at `index`.
fn block_holds(opener: usize, end: Option<usize>, index: usize) -> bool {
    opener < index && end.is_none_or(|end| end > index)
}

/// The block that the `LEAVE` or `ITERATE` at `index` leaves or iterates.
pub(crate) fn block_left_at(
    instructions: &[correxxt_parse::Instruction],
    index: usize,
) -> Option<usize> {
    let (name, leave) = match &instructions.get(index)?.kind {
        InstructionKind::Leave { name } => (name, true),
        InstructionKind::Iterate { name } => (name, false),
        _ => return None,
    };
    instructions[..index]
        .iter()
        .enumerate()
        .rev()
        .find(|(at, opener)| match &opener.kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                block_holds(*at, body.end, index)
                    && match name {
                        None => body.kind != LoopKind::Simple,
                        Some(name) => body.label == Some(*name),
                    }
            }
            InstructionKind::Select { label, end, .. } => {
                leave && name.is_some() && label == name && block_holds(*at, *end, index)
            }
            _ => false,
        })
        .map(|(at, _)| at)
}

/// The clause an activation that ran off the end of its body last ran, when
/// `index` is the last clause it reached on its own: each `DO` or `LOOP`
/// holding that clause ran its `END` on the way out, so the last clause run
/// is the `END` of the outermost of them. A `LEAVE` skips the `END` of the
/// block it leaves and of every block inside that one, so only the blocks
/// holding its target count; an `ITERATE` whose loop then ends does the same
/// for the loop it iterates. A `SELECT`'s `END` is no clause of its own
/// (`r[env.security.stream.close]`).
pub(crate) fn clause_run_last(code: &Code<'_>, index: usize) -> usize {
    let instructions = &code.body.instructions;
    let Some(instruction) = instructions.get(index) else {
        return index;
    };
    let from = match &instruction.kind {
        InstructionKind::Leave { .. } | InstructionKind::Iterate { .. } => {
            match block_left_at(instructions, index) {
                Some(at) => at,
                None => return index,
            }
        }
        _ => index,
    };
    instructions[..from]
        .iter()
        .enumerate()
        .find_map(|(at, opener)| match &opener.kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body)
                if block_holds(at, body.end, from) =>
            {
                body.end
            }
            _ => None,
        })
        .unwrap_or(index)
}

/// The clause whose indent a failed stream close's traceback line takes
/// when the close is reported at `index`: the outermost loop, labelled
/// block, block with CATCH or FINALLY clauses or `SELECT` holding that
/// clause, or the clause itself where none does
/// (`r[env.security.stream.close]`).
pub(crate) fn close_indent_clause(code: &Code<'_>, index: usize) -> usize {
    code.body.instructions[..index.min(code.body.instructions.len())]
        .iter()
        .enumerate()
        .find(|(at, opener)| match &opener.kind {
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                block_holds(*at, body.end, index)
                    && (body.kind != LoopKind::Simple
                        || body.label.is_some()
                        || body.handlers.is_some())
            }
            InstructionKind::Select { end, .. } => block_holds(*at, *end, index),
            _ => false,
        })
        .map_or(index, |(at, _)| at)
}

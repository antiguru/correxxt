//! The instruction loop: `Flow`, `step`, and the two functions that run it.

mod assignment;
mod use_args;

use crate::activation::{
    Activation, AutoExpose, CallType, Entry, ExtraNames, Inherited, InstanceVar, ReplyState,
    StreamEntry, TraceEntry, Trap, TrappedCondition, body_of,
};
use crate::builtin;
use crate::clause::{ClauseEntry, ClauseOutcome, ClauseValue, HandlerExit};
use crate::error::{FailureSite, Raised, Search};
use crate::ir::{BodyEngine, NodePath};
use crate::plan::{BodyKey, CompoundName, Package, TailPiece};
use crate::scheduler::ExecOutcome;
use crate::trace::{
    Announced, is_whole_number, raised_invalid_trace_letter, raised_numeric_trace_interactive_only,
};
use crate::value::{exact_small_int, within_digits};
use crate::{
    ActiveCondition, CallContext, Code, Failure, InstalledRoutine, Interp, Loud, Novalue,
    PendingTrap, VarHome,
};
use interrexx_cast::CastFrom;
use interrexx_core::{
    BehaviourId, Body, Decoded, FrameId, ObjRef, RegFrame, ScopePools, SlotFrame, VarRefHome,
};
use interrexx_num::{ArithError, CompareOp, Form, Number, SettingsError, compare_decoded};
use interrexx_parse::{
    Args, Branches, CodeBody, ConditionTrap, ControlExpr, DirectiveKind, EndStyle, ExprId, ExprRef,
    ExprView, Forward, Fragment, Guard, Instruction, InstructionKind, Loop, LoopConditional,
    LoopKind, NumericSetting, ProgramSource, Raise, SymbolId, Trace, Use, UseTarget, VariableRef,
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

// `ADDRESS`, `NUMERIC` and `TRACE`, and the `>I>`/`<I<` invocation lines.
mod settings;

// Condition traps and their delivery, `RAISE`, and `SIGNAL`.
mod condition;
pub(crate) use condition::{RaiseLayout, RaisePart, raise_slot};

// `CALL` and function calls: resolving the name, running the arguments, entering the callee.
mod call;
pub(crate) use call::{
    Begun, CallResolution, CallTail, InternalName, MAX_ACTIVATION_DEPTH, SiteCall, SiteKeep,
    Started, function_started, subroutine_started,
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
    FlatLoop, FlatStart, FlatStep, HeaderRole, LOOP_CONDITION_SLOT, LoopHeaderValues, TestOpen,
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

pub(crate) const FORWARD_ARRAY_SLOT: u32 = 4;

fn forward_slot<'a>(body: &'a CodeBody, forward: &'a Forward, slot: u32) -> Option<ExprRef<'a>> {
    if let Some(item) = slot.checked_sub(FORWARD_ARRAY_SLOT) {
        return forward
            .array
            .as_ref()?
            .get(usize::cast_from(item))?
            .as_ref()
            .map(|e| body.expr(*e));
    }
    forward_option_parts(body, forward)[usize::cast_from(slot)].1
}

/// Where control goes after one instruction (the design's "Control flow").
pub(crate) enum Flow {
    Next,
    /// `If`/`Select` each resolve to one `Goto` that
    /// skips straight to their construct's true resume point, and
    /// `run_bounded`'s own internal loop applies one whenever a nested
    /// construct's target lands inside its range.
    Goto(usize),
    Exit(Option<ObjRef>),
    /// `RETURN`, with the expression's value or `None` for the bare form.
    Return(Option<ObjRef>),
    /// `LEAVE`, bare (`None`) or by name.
    Leave(Option<SymbolId>, Box<LeaveOrigin>),
    /// `ITERATE`, bare or by name. See `Leave`'s own doc comment; the two
    /// variants are handled by nearly identical logic in `Do`/`Select`'s own
    /// arms, differing only in which of the asymmetries applies (`Select` never
    /// consumes a bare `Iterate` at all, and a named one that matches its own
    /// label but is not a loop is 28.5, not simply "not mine, keep looking").
    Iterate(Option<SymbolId>, Box<LeaveOrigin>),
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

/// Where a `LEAVE`/`ITERATE` instruction itself sits, captured the instant
/// it steps rather than reconstructed later -- see `Flow::Leave`'s own doc
/// comment for why eagerly.
pub(crate) struct LeaveOrigin {
    /// `None` only when `source` was `None` at the moment this instruction
    /// stepped, which **no caller produces**: `run_fragment` passes its own
    /// fragment source, so a `LEAVE`/`ITERATE` inside fragment text resolves a
    /// real site and becomes the report's innermost echo. See
    /// `Interp::clause_site`.
    site: Option<(usize, Vec<u8>)>,
    indent: usize,
    /// This `LEAVE`/`ITERATE` clause's own line, captured the same way and at
    /// the same moment as `site` and `indent`, and for the same reason.
    clause_line: usize,
    /// The instruction's own index, which `=` at the pause after an
    /// `ITERATE` runs again.
    pub(crate) index: usize,
}

/// What `eval_condition` should do with the value it just computed, beyond
/// answering the caller's `bool` -- a caller-chosen variant rather than a
/// decision `eval_condition` makes on its own, because the same function serves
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
    sites: Vec<FailureSite>,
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
    ///    --> crates/interrexx/src/lib.rs:851:13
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
        let level = self.prepare_level()?;
        self.drive(level)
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
        // measured, `instructions:u` on `bench-programs/dispatch.rex`, one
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
                let Some(chunk) = self.chunk_for(key, trace, body, &program.symbols, &plan) else {
                    return Err(Loud::chunk_refused().into());
                };
                chunk
            }
        };
        Ok(crate::ir::Level {
            program,
            plan,
            chunk,
            selector,
        })
    }

    /// Transfers "is this the first instruction executed in this activation"
    /// to the step about to run, which `PROCEDURE` and `USE LOCAL` are the
    /// only readers of.
    pub(crate) fn grant_procedure_permission(&mut self, instruction: &Instruction) {
        if !matches!(instruction.kind, InstructionKind::Label { .. }) {
            self.activity.procedure_permitted =
                std::mem::take(&mut self.activation_mut().first_instruction_pending);
        }
    }

    /// Applies one clause's `Flow` to this activation.
    pub(crate) fn apply_flow(
        &mut self,
        code: &Code<'_>,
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
                self.activation_mut().pc = target;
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
            // (named `ITERATE`). `origin.indent` already holds this family's
            // own answer by the time it gets here -- every `Select`/`Do`
            // frame the search walked through on the way up has already
            // reset it to its own `static_indent` as it forwarded past
            // (`LeaveOrigin`'s own doc comment has the rule: it is **not**
            // always zero, only when every popped
            // frame along the way happened to sit at top level). 28.5 (a
            // named `ITERATE` that *did* match something, just not a loop)
            // is a different family, raised where the match was found, in
            // `Select`/`Do`'s own arms, and never reaches here.
            Flow::Leave(name, origin) => {
                self.record_leave_failure(&origin);
                let raised = match name {
                    None => raised_leave_no_loop(),
                    Some(n) => raised_leave_no_match(code.symbols.name(n).as_bytes()),
                };
                return Err(raised.into());
            }
            Flow::Iterate(name, origin) => {
                self.record_leave_failure(&origin);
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
            InstructionKind::Guard(guard) => self.exec_guard(code, index, guard, None),
            InstructionKind::Reply { expression } => {
                self.exec_reply(code, expression.as_ref().map(|e| code.body.expr(*e)))
            }
            // `FORWARD` and its options. See `exec_forward`.
            InstructionKind::Forward(forward) => self.exec_forward(code, forward),
            InstructionKind::Command { .. } | InstructionKind::Address(_)
                if self.blocked_command_woken(index) =>
            {
                self.end_blocked_command(index, instruction, source)
            }
            // A command clause: the string is evaluated, handed to the
            // `ADDRESS` environment in force, and its return code settles
            // `RC`, `.RS` and any condition. See `command.rs`.
            //
            // The expression is `Option` because `opt_expr` builds it, but a
            // clause reaching the command fallback has a term in it -- an empty
            // one is a null clause and is dropped before this. For example,
            // `;`, a blank line and `;;` each run nothing at all, and the null
            // it would need would fault. The assertion is the tripwire rather
            // than a sentence claiming it cannot happen.
            InstructionKind::Command { expression } => {
                debug_assert!(
                    expression.is_some(),
                    "a command clause reached execution with no expression"
                );
                match expression {
                    Some(expression) => self.exec_command(
                        code,
                        index,
                        instruction,
                        source,
                        code.body.expr(*expression),
                        None,
                        None,
                    ),
                    None => Ok(ExecOutcome::Done(Flow::Next)),
                }
            }
            // `ADDRESS`: the forms that only name an environment -- the
            // constant `ADDRESS env`, the computed `ADDRESS VALUE expr` and
            // the bare toggle -- go to `exec_address`. `ADDRESS env command`
            // runs one command against that name and writes neither half of
            // the activation's pair, measured. `WITH`'s redirection is what
            // is still owed.
            InstructionKind::Address(address) => {
                if let Some(command) = &address.command {
                    let environment = match (&address.environment, &address.dynamic) {
                        (Some(name), _) => name.to_vec(),
                        (None, Some(expression)) => {
                            let value = self.eval(code, code.body.expr(*expression))?;
                            self.roots.activity_mut().push_temp(value);
                            let value = self.required_string_value(value)?;
                            self.to_text(value).into_owned()
                        }
                        (None, None) => Vec::new(),
                    };
                    // **The configuration is this command's alone.** The
                    // arm that carries a command never sets the address,
                    // so it stores nothing under the name -- measured, a
                    // later command in the same program is not redirected
                    // and the stem it filled keeps its one line.
                    return self.exec_command(
                        code,
                        index,
                        instruction,
                        source,
                        code.body.expr(*command),
                        Some(&environment),
                        address.io.as_deref(),
                    );
                }
                self.exec_address(code, address)?;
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
            InstructionKind::Say { expression } => {
                let value = match expression {
                    Some(expression) => Some(self.eval(code, code.body.expr(*expression))?),
                    None => None,
                };
                self.say_evaluated(value)?;
                Ok(Flow::Next)
            }

            InstructionKind::Assignment { target, value } => {
                let value = self.eval(code, code.body.expr(*value))?;
                // `None`: this engine resolves nothing ahead of time, so the
                // write resolves its own slot the way it always has.
                self.assign_evaluated(code, *target, value, None, false)?;
                Ok(Flow::Next)
            }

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

            // `NUMERIC DIGITS`/`FUZZ`/`FORM`, every spelling `NumericSetting`
            // has. See `exec_numeric`.
            InstructionKind::Numeric {
                setting,
                expression,
            } => {
                self.exec_numeric(
                    code,
                    setting,
                    expression.as_ref().map(|e| code.body.expr(*e)),
                )?;
                Ok(Flow::Next)
            }

            // `TRACE`: sets the running activation's own trace mode, or
            // raises 24.901 for
            // the interactive-only skip-count forms. See `exec_trace`.
            InstructionKind::Trace(setting) => {
                self.exec_trace(code, setting)?;
                Ok(Flow::Next)
            }

            // `EXIT`, bare or with a result. The value crosses out of the instruction loop
            // as `Flow::Exit`, unconverted -- `Interp::exit_code_for` (`lib.rs`)
            // is what turns it into a process exit code, and it runs once in
            // `execute` rather than here, because a `Flow::Exit` can also
            // come from inside a fragment (`run_fragment`'s own propagating
            // arm), and the conversion needs nothing this loop knows
            // that `execute` does not already have.
            InstructionKind::Exit { expression } => {
                let value = match expression {
                    Some(expression) => Some(self.eval(code, code.body.expr(*expression))?),
                    None => None,
                };
                self.returned_value(value, ReturnKeyword::Exit)
            }

            // A label is a traced no-op: executing a label instruction only
            // traces it (a `Label` clause is echoed here via `Op::Clause`'s
            // region, same as any other instruction) and does nothing else
            // besides. `SIGNAL`/`CALL` reach a label by jumping to the
            // instruction after it; nothing ever executes the label node for
            // its own effect.
            InstructionKind::Label { .. } => Ok(Flow::Next),

            InstructionKind::Nop => Ok(Flow::Next),

            // `INTERPRET expr`: evaluate to a string, parse it as a fragment,
            // run it against **this** activation, through `run_fragment`. The
            // arm is thin because `run_fragment` is where the work is.
            InstructionKind::Interpret { expression } => {
                let value = self.eval(code, code.body.expr(*expression))?;
                self.exec_interpret_value(index, instruction, source, value)
            }

            // `IF`/`THEN`/`ELSE`. This arm resolves the whole construct
            // itself rather than leaving the outer loop to fall through the
            // flat list -- see `run_bounded`'s doc comment for why that is
            // not optional. `false_target`'s own doc comment: "the ELSE if
            // there is one, otherwise the instruction after the THEN
            // branch" -- confirmed by tracing `block.rs` by hand, it is the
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
                self.enter_catch_clause(code, catch)?;
                Ok(Flow::Next)
            }
            // A FINALLY clause runs whenever control leaves its block
            // (`r[instr.finally.runs]`).
            InstructionKind::Finally { block } => {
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
            InstructionKind::Leave { name } => Ok(Flow::Leave(
                *name,
                Box::new(self.leave_origin(code, index, source, instruction)),
            )),
            InstructionKind::Iterate { name } => Ok(Flow::Iterate(
                *name,
                Box::new(self.leave_origin(code, index, source, instruction)),
            )),

            // `END`. `Select`'s two non-7.3 closings (`OTHERWISE` present)
            // are reached only by that `OTHERWISE`'s own ordinary body
            // fallthrough and do nothing. `EndStyle::Select`'s own doc
            // comment: "Reaching this END at run time is error 7.3, because
            // every WHEN was false" -- `Select`'s own arm sends every other
            // path around this instruction.
            InstructionKind::End { closes, .. } => {
                let closes = closes
                    .as_ref()
                    .expect("an End's closes is only None while its body is still being assembled");
                if let Some(flow) = self.end_guarded_block(code, closes.block, index, source)? {
                    return Ok(flow);
                }
                match closes.style {
                    EndStyle::Select => Err(raised_select_no_when().into()),
                    EndStyle::Otherwise
                    | EndStyle::LabeledOtherwise
                    | EndStyle::Do
                    | EndStyle::LabeledDo
                    | EndStyle::Loop => Ok(Flow::Next),
                }
            }

            // `CALL name`, `CALL "name"`, `CALL (expr)` and `CALL ON`/`CALL
            // OFF`.
            InstructionKind::Call(call) => match &**call {
                // `name` arrives already upcased for the symbol form and
                // verbatim for the quoted one (`interrexx-parse`'s own `Call`
                // doc). `literal` inverts into "may this search the label
                // table": measured, `call "SUB"` with `sub:` present is
                // Error 43.1 and not a call, so the quoted form bypasses the
                // search entirely rather than merely matching case-sensitively.
                interrexx_parse::Call::Named {
                    name,
                    literal,
                    args,
                } => self.exec_call(code, name, !*literal, code.body.args(args)),
                // `CALL (expr)`: the target is evaluated in the caller, its
                // value is traced, and the **verbatim** text is what the
                // label search sees. Both halves are measured and they pull
                // in opposite directions from the quoted form: `nm = 'SUB';
                // call (nm)` runs `sub:`, so this form *does* search labels,
                // while `nm = 'sub'; call (nm)` is Error 43.1 naming `sub`,
                // so the value is not upcased on the way in.
                interrexx_parse::Call::Dynamic { target, args } => {
                    let value = self.eval(code, code.body.expr(*target))?;
                    self.exec_dynamic_call(code, value, code.body.args(args))
                }
                // `CALL ON cond NAME label` / `CALL OFF cond`. Shares every
                // line of its implementation with `SIGNAL ON`/`OFF` except
                // the one `bool` that decides how the handler runs -- see
                // `exec_condition_trap`, and `Trap`'s own doc comment
                // (`activation.rs`) for the two measured behaviours that
                // `bool` selects between.
                interrexx_parse::Call::Trap(trap) => self.exec_condition_trap(trap, true),
                // `CALL ns:name`, whose target is a public routine of that
                // namespace and nothing else.
                // It settles
                // `RESULT` exactly as `Named` does, which is why it joins the
                // same second half; what it does not do is search labels or
                // builtins, so it has no `search_labels` to pass.
                interrexx_parse::Call::Qualified {
                    namespace,
                    name,
                    args,
                } => {
                    let namespace = code.symbols.name(*namespace).as_bytes();
                    let name = code.symbols.name(*name).as_bytes();
                    self.invoke_named_call(
                        code,
                        CallResolution::Qualified { namespace },
                        name,
                        code.body.args(args),
                    )
                }
            },

            // `RETURN`, bare or with a value. Unwinds to the activation
            // boundary; `Flow::Return`'s own doc comment has why none of the
            // other variants expresses that, and why the main body's own
            // `RETURN` ends the program.
            InstructionKind::Return { expression } => {
                let value = match expression {
                    Some(expression) => Some(self.eval(code, code.body.expr(*expression))?),
                    None => None,
                };
                self.returned_value(value, ReturnKeyword::Return)
            }

            // `SIGNAL label` and `SIGNAL VALUE`.
            InstructionKind::Signal(signal) => match &**signal {
                // `name` is already upcased for a bare symbol and verbatim
                // for a quoted one (`interrexx-parse`'s own `Signal` doc), and
                // **both forms search the label table** -- unlike `CALL
                // "name"`, which never does, because `SIGNAL` has no
                // builtin/external fallback for a literal spelling to
                // deliberately bypass into. Measured: `signal "sub"` with
                // `sub:` present still raises 16.1 (case-sensitive against
                // the label's own upcased spelling, so the lowercase quoted
                // form does not match), while `signal Sub` (bare, mixed
                // case) and `signal "SUB"` both run it.
                interrexx_parse::Signal::Label(name) => self.signal_to_label(name),
                // `SIGNAL VALUE expr`. Its own `>K>` -- `"VALUE" => text`, at
                // this clause's own indent with no `+2` the way `WHILE`/
                // `UNTIL` carry (measured one `DO` deep: `signal value
                // target` traces `>K>     "VALUE" => "THERE"` at the same
                // indent as its own clause echo, unlike those two, which are
                // evaluated as part of the *enclosing* `DO`/`LOOP`'s own
                // step). The rendered text is then searched exactly like
                // `Label`'s own bytes, with **no shape check on the value at
                // all** -- measured, a number, an empty string and an
                // ordinary non-label string all raise 16.1 naming that exact
                // text, none of them a different error.
                interrexx_parse::Signal::Value(expr) => {
                    let value = self.eval(code, code.body.expr(*expr))?;
                    // Rooted here rather than inside `signal_to_value`, which
                    // the compiled stream reaches with the value already in a
                    // register: the temp is what roots it across the render
                    // there, and a second one would be a frame this clause
                    // does not own.
                    self.roots.activity_mut().push_temp(value);
                    self.signal_to_value(value)
                }
                // `SIGNAL ON cond NAME label` / `SIGNAL OFF cond`. Unlike the
                // two arms above it transfers no control of its own: it edits
                // this activation's trap table and falls through to the next
                // clause, and the transfer happens later, if the condition is
                // ever raised.
                interrexx_parse::Signal::Trap(trap) => self.exec_condition_trap(trap, false),
            },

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

            // `USE ARG`/`USE STRICT ARG`/`USE LOCAL`. See `exec_use`.
            InstructionKind::Use(use_) => {
                self.exec_use(code, use_, first_instruction)?;
                Ok(Flow::Next)
            }

            // `RAISE`, in all of its forms. See `exec_raise`, whose doc
            // comment carries the delivery table -- which is the whole of
            // this instruction and is not derivable from the grammar.
            InstructionKind::Raise(raise) => self.exec_raise(code, raise, false),
            // `THROW`, RAISE's operands raised to travel level to level
            // (`r[instr.throw.propagation]`).
            InstructionKind::Throw(raise) => self.exec_raise(code, raise, true),

            // `PUSH`/`QUEUE line`. One arm, not two copies that can
            // drift: the two spellings differ only in
            // which end of the queue the value lands on, decided below by
            // which variant matched. The rendering, the `>>>` line and the
            // write are `Interp::queue_evaluated`'s, shared with
            // `crate::ir::Op::Queue`.
            InstructionKind::Push { expression } | InstructionKind::Queue { expression } => {
                let value = match expression {
                    Some(expression) => Some(self.eval(code, code.body.expr(*expression))?),
                    None => None,
                };
                let keyword = if matches!(instruction.kind, InstructionKind::Push { .. }) {
                    QueueKeyword::Push
                } else {
                    QueueKeyword::Queue
                };
                self.queue_evaluated(value, keyword)?;
                Ok(Flow::Next)
            }

            // `PARSE`, in every source spelling, plus the two short forms that
            // are the same instruction with `UPPER` already set: `ARG
            // template` is `PARSE UPPER ARG template` and `PULL template` is
            // `PARSE UPPER PULL template`. One arm, because `interrexx-parse`
            // builds the identical `Parse` body for all three (its
            // `parse_instruction_body` takes the implied source and sets
            // `upper` from it), so a second arm here would be a second copy of
            // the dispatch and nothing else.
            InstructionKind::Parse(parse)
            | InstructionKind::Arg(parse)
            | InstructionKind::Pull(parse) => {
                self.exec_parse(code, parse, None)?;
                Ok(Flow::Next)
            }

            // A message send as a whole clause: `q~append(1)`, `q~~append(1)`
            // and the message-assignment form `q[1] = 2`. See
            // `exec_message`.
            InstructionKind::Message { term, value } => self.exec_message(code, *term, *value),

            // `OPTIONS`: the expression is evaluated, converted and traced, and
            // nothing else.
            InstructionKind::Options { expression } => {
                let value = self.eval(code, code.body.expr(*expression))?;
                self.exec_options_value(value)?;
                Ok(Flow::Next)
            }

            other => Err(Loud::instruction(other).into()),
        }
    }

    /// A message send that is a clause of its own: `term` and the
    /// assignment form's `value`, as nodes of `code`'s body.
    pub(crate) fn exec_message(
        &mut self,
        code: &Code<'_>,
        term: ExprId,
        value: Option<ExprId>,
    ) -> Result<Flow, Failure> {
        let term = code.body.expr(term);
        let value = value.map(|value| code.body.expr(value));
        let ExprView::Message {
            target,
            name,
            super_class,
            args,
            cascade,
        } = term.kind()
        else {
            // `interrexx-parse` builds this variant only from a message term
            // (`instruction.rs`'s `message`), so nothing else can arrive;
            // loud rather than a panic, on the standing rule that a parser
            // guarantee the type system does not carry must not abort.
            return Err(Loud::expression(term.kind()).into());
        };
        // **`message_term` directly rather than through `Interp::eval`**,
        // even for the form that is an ordinary expression: `eval`'s own
        // `NodeKind::Message` arm turns a valueless send into 91.999, which
        // is the expression position's error and not this one's -- measured,
        // a whole-clause `.K~m` on a method ending in a bare `return` is
        // rc 0.
        let mut assigned_name;
        let result = match value {
            None => {
                let probe = 0u8;
                self.enter_eval_node(&raw const probe)?;
                let sent = self.message_term(
                    code,
                    &crate::dispatch::MessageTerm {
                        target,
                        name,
                        super_class,
                        args,
                        cascade,
                        assigned: None,
                    },
                );
                self.activity.depth -= 1;
                sent?
            }
            Some(value) => {
                assigned_name = name.to_vec();
                assigned_name.push(b'=');
                self.message_term(
                    code,
                    &crate::dispatch::MessageTerm {
                        target,
                        name: &assigned_name,
                        super_class,
                        args,
                        // This form is built as `KEYWORD_MESSAGE` whatever the
                        // term's own tilde count, so a `~~` written here is not
                        // a cascade.
                        cascade: false,
                        assigned: Some(value),
                    },
                )?
            }
        };
        let slot = self.reserved_result_slot();
        let frame = self.activation().frame;
        // **A send that produced no value drops `RESULT`** rather than
        // leaving the previous one in place -- the same rule a bare `return`
        // from a `CALL` follows. Measured: `result = 'unset'` then `.K~m`
        // then `symbol('RESULT')` is `LIT`.
        match result {
            Some(result) => {
                self.roots.activity_mut().push_temp(result);
                self.set_variable(frame, slot, result);
            }
            None => self.clear_variable(frame, slot),
        }
        Ok(Flow::Next)
    }

    /// `PROCEDURE`, with or without an `EXPOSE` list (D9r). Out of line:
    /// measured, inlined into `exec_flow` it costs `bench-programs/fibcall.rex`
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
        // was recorded in this activation's `extra`. Move those bindings
        // to the caller before replacing the table with the isolated one.
        let resolved = std::mem::take(&mut self.activation_mut().extra);
        if let Some(caller) = self.caller_activation_mut() {
            caller.extra = resolved;
        }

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
                extra.insert(name, slot);
            }
        }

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
        activation.exposed = (!exposed.is_empty())
            .then(|| Box::new(crate::activation::Exposures::from_list(exposed)));
        if let Some(cold) = activation.cold.as_deref_mut() {
            cold.auto_expose = None;
        }
        for (name, stem_name, key, home, traced) in tails {
            self.expose_tail(home, &stem_name, &key);
            if !traced {
                self.trace_exposed_tail(&name, &stem_name, &key);
            }
        }
        Ok(())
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

    /// The object whose [`interrexx_core::ScopePools`] a send to `receiver` binds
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
        let behaviour = self.classes().instance_behaviour_handle(holds);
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
                    let mut out = std::mem::take(&mut self.out);
                    let text = rendered.text(self);
                    // Room for the newline too: growing a buffer the line
                    // filled exactly can move it, and a host whose
                    // reallocation copies then holds the line twice.
                    out.reserve(text.len() + 1);
                    out.extend_from_slice(text);
                    self.out = out;
                    self.write_out_line(b"");
                    return self.say_written();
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
                self.write_out_line(&line);
                return self.say_written();
            }
        }
        Ok(())
    }

    /// What a `SAY` written to the buffer ends with: the write the `Stream`
    /// native method's return would have ended with.
    fn say_written(&mut self) -> Result<(), Failure> {
        if !self.uninit_ready.is_empty() {
            self.run_uninits_at_return(None)?;
        }
        Ok(())
    }

    /// `GUARD ON`/`GUARD OFF`, with or without a `WHEN` expression.
    /// A reserve another activity holds the lock for, and a `WHEN` that is
    /// false, answer a park; the instruction's op runs it again once woken,
    /// and it goes on from the wait.
    #[inline(never)]
    fn exec_guard(
        &mut self,
        code: &Code<'_>,
        index: usize,
        guard: &Guard,
        compiled: Option<(&crate::ir::Chunk, RegFrame<'_>)>,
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
        let (mut exec, mut step) = match self.take_guard_exec(index) {
            Some(exec) => {
                let step = match exec.wait {
                    GuardExecWait::Reserve => {
                        debug_assert!(self.granted(key), "a GUARD woke without its lock");
                        self.activation_mut().flags.set_reserved(true);
                        reserved
                    }
                    GuardExecWait::When { reacquire: true } => Step::Reserve,
                    GuardExecWait::When { reacquire: false } => Step::Evaluate,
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
                Step::Evaluate => {
                    let Some(condition) = &guard.condition else {
                        break;
                    };
                    self.activity.guard_posted = false;
                    let halted = std::mem::take(&mut self.activity.woken_by_halt);
                    let frame = self.roots.activity_mut().push_frame();
                    let trace = ConditionTrace::Keyword(
                        self.activity.clause_state.current_value_indent,
                        "WHEN",
                    );
                    // The chunk's side-table ops where it compiled them and
                    // `TRACE` shows no intermediates, as a loop condition's.
                    let holds = match compiled {
                        Some((chunk, registers)) => self.loop_condition(
                            code,
                            chunk,
                            registers,
                            index,
                            code.body.expr(*condition),
                            trace,
                            raised_guard_not_logical,
                        ),
                        None => self.eval_condition(
                            code,
                            code.body.expr(*condition),
                            trace,
                            raised_guard_not_logical,
                        ),
                    };
                    self.roots.activity_mut().pop_frame(frame);
                    match holds {
                        Ok(true) => Step::Done,
                        Ok(false) => {
                            let reacquire = self.activation().flags.reserved();
                            self.guard_off(key);
                            if !self.activity.guard_posted {
                                // A `CALL ON HALT` trap queues, and the wait
                                // parks again.
                                if halted && let Err(failure) = self.take_requested_halt() {
                                    self.end_guard_exec(exec);
                                    return Err(failure);
                                }
                                exec.wait = GuardExecWait::When { reacquire };
                                self.activity.guard_exec = Some(Box::new(exec));
                                return Ok(ExecOutcome::Park(
                                    crate::scheduler::ParkReason::GuardWhen,
                                ));
                            }
                            if reacquire {
                                Step::Reserve
                            } else {
                                Step::Evaluate
                            }
                        }
                        Err(failure) => {
                            self.end_guard_exec(exec);
                            return Err(failure);
                        }
                    }
                }
                Step::Done => break,
            };
        }
        self.end_guard_exec(exec);
        Ok(ExecOutcome::Done(Flow::Next))
    }

    /// `REPLY`, bare or with a value.
    fn exec_reply(
        &mut self,
        code: &Code<'_>,
        expression: Option<ExprRef<'_>>,
    ) -> Result<ExecOutcome, Failure> {
        self.reply_permitted()?;
        park_point!(self, crate::pinning::ParkKind::Reply);
        let value = match expression {
            Some(expression) => Some(self.eval(code, expression)?),
            None => None,
        };
        self.exec_reply_value(value)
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
    /// `REPLY`), then the split. The walked instruction and `Op::ExecWith`
    /// both run it.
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
        let activation = self.activation_mut();
        activation.reply = ReplyState::Owed;
        activation.replied_a_value = value.is_some();
        Ok(ExecOutcome::Split(value))
    }

    /// `FORWARD`, with any of `TO`, `MESSAGE`, `CLASS`, `ARGUMENTS`, `ARRAY`
    /// and `CONTINUE`, up to its send. Kept out of line so that
    /// [`Interp::exec_instruction`], which every [`crate::ir::Op::Exec`]
    /// instruction enters, does not carry its frame.
    #[inline(never)]
    fn exec_forward(&mut self, code: &Code<'_>, forward: &Forward) -> Result<ExecOutcome, Failure> {
        let Some(identity) = self.activation().method_identity.as_ref() else {
            return Err(Raised::forward_outside_method().into());
        };
        let receiver = identity.receiver;
        let own_name = Rc::clone(&identity.name);
        let indent = self.activity.clause_state.current_value_indent;

        // The option order is observable in the trace: `TO`, `MESSAGE`,
        // `CLASS`, then whichever of `ARGUMENTS` and `ARRAY` is present. Under
        // `trace i`, `forward to (t) message('OTHER') array(1,2)` emits `>K>
        // "TO"`, `>K> "MESSAGE"` and `>K> "ARRAY"` in that order, with the
        // `ARRAY` items' own `>A>` lines ahead of its keyword line.
        let target = match &forward.to {
            None => receiver,
            Some(expr) => self.forward_keyword(code, code.body.expr(*expr), "TO")?,
        };
        let message = match &forward.message {
            None => own_name,
            Some(expr) => {
                let value = self.forward_keyword(code, code.body.expr(*expr), "MESSAGE")?;
                let text = self.required_string_value(value)?;
                Rc::from(self.to_text(text).to_ascii_uppercase())
            }
        };
        let start_scope = match &forward.class {
            None => None,
            Some(expr) => {
                let value = self.eval(code, code.body.expr(*expr))?;
                self.roots.activity_mut().push_temp(value);
                self.forward_class(value)?;
                Some(value)
            }
        };

        let (mut values, mark) = self.take_value_buffer();
        let evaluated = self.forward_arguments(code, forward, &mut values, mark);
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

    /// One `FORWARD` option that is a single expression: its value, rooted,
    /// with its `>K>` line.
    fn forward_keyword(
        &mut self,
        code: &Code<'_>,
        expr: ExprRef<'_>,
        keyword: &str,
    ) -> Result<ObjRef, Failure> {
        let value = self.eval(code, expr)?;
        self.roots.activity_mut().push_temp(value);
        self.trace_forward_keyword(keyword, value)?;
        Ok(value)
    }

    /// One `FORWARD` option's `>K>` line, for a caller that has to evaluate
    /// and trace at separate points.
    fn trace_forward_keyword(&mut self, keyword: &str, value: ObjRef) -> Result<(), Failure> {
        let traced = self.traced_string_value_text(value)?;
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            keyword,
            &traced,
        );
        Ok(())
    }

    /// The argument list a `FORWARD` sends, into a borrowed buffer so that
    /// [`Interp::exec_forward`] returns it on the failure path too.
    fn forward_arguments(
        &mut self,
        code: &Code<'_>,
        forward: &Forward,
        values: &mut Vec<Option<ObjRef>>,
        mark: usize,
    ) -> Result<(), Failure> {
        if let Some(expr) = &forward.arguments {
            let value = self.forward_keyword(code, code.body.expr(*expr), "ARGUMENTS")?;
            return self.convert_forward_arguments(value, values, mark);
        }
        if let Some(items) = &forward.array {
            for item in items {
                match item {
                    None => {
                        self.trace_argument(self.activity.clause_state.current_value_indent, b"");
                        values.push(None);
                    }
                    Some(expr) => {
                        values.push(Some(
                            self.eval_traced_argument(code, code.body.expr(*expr))?,
                        ));
                    }
                }
            }
            self.trace_forward_array();
            return Ok(());
        }
        self.forward_original_arguments(values);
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
            Some(Body::Native(_) | Body::WeakRef(_) | Body::Cell(..)) | None => {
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
        let Some(queue) = self.local_route(b"STDQUE")? else {
            match keyword {
                QueueKeyword::Push => self.queue.push(line),
                QueueKeyword::Queue => self.queue.queue(line),
            }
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

    /// `SIGL`, set at the point of every control transfer -- `SIGNAL`'s own
    /// two `step` arms and `Interp::invoke_call` (`CALL`, and `NodeKind::
    /// Call` through `eval_call`, `eval.rs`) -- to `line`, always `self.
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
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        position: (bool, crate::ir::ClausePosition),
        counted: crate::clause::DeadlineCounted,
    ) -> SteppedClause {
        // `DATE`/`TIME`'s per-clause clock cache (`activation.rs`'s own doc on
        // `Activation::clock_stale`) is invalidated **unconditionally, once per
        // call, on whichever activation is executing right now**, so the
        // timestamp is invalidated right after each instruction executes. This
        // is that same one place every flat instruction position -- including
        // one nested inside `IF`/ `SELECT`/`DO`/`INTERPRET`, per this
        // function's own doc, and including a callee's own body reached through
        // `resolve_and_run_ call` -- passes through, so a clause's first clock
        // read gets a fresh one, any further read of the same clause sees the
        // value that read cached, and a callee's own instructions invalidate
        // only the callee's own cache rather than reaching back into the
        // caller's. The cached *value* itself (`Activation::cached_clock`) is
        // left untouched here -- `TIME('R')`'s own lazy reset needs it still
        // readable one call later, and clearing it here is what an earlier
        // version of this did instead.
        let activation = self.activation_mut();
        activation.clock_stale = true;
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
        // Written only where it changes: past an activation's second clause
        // the state is settled, and a store per clause is what it would cost.
        if activation.trace_entry.steps() {
            activation.trace_entry = activation.trace_entry.stepped();
        }
        // `TRACE`'s own `*-*` clause echo, and the single insertion point for
        // it -- exactly the analogue of `eval`'s own split from `eval_node`,
        // since this is the one place `run_bounded`'s loop (this function's
        // only non-test caller) visits every flat instruction position it
        // steps, markers (`Then`/`Else`/ `Otherwise`/`When`/`WhenCase`/`Label`)
        // included, so every one of those is traced from its own execution.
        let (tabled, position) = position;
        // Both halves are about a clause an interactive-debug `=` re-runs, so
        // a clause with neither pending reads the two fields and writes
        // nothing.
        let rerun = if self.activity.rerun_pending() {
            self.note_rerun(index)
        } else {
            None
        };
        let shortcut = tabled
            && source.is_some()
            && self.activity.clause_line_override.is_none()
            && rerun.is_none();
        let indent = if let Some(indent) = rerun {
            indent
        } else if shortcut {
            usize::cast_from(position.indent) + self.activity.activation_indent
        } else {
            self.printed_indent(code, index)
        };
        debug_assert!(
            rerun.is_some() || indent == self.printed_indent(code, index),
            "the chunk's indent table disagrees with the plan's for instruction {index}"
        );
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
        let line = if shortcut {
            usize::cast_from(position.line)
        } else {
            self.clause_line_at(code, index, instruction, source)
                .unwrap_or_else(|| self.activity.clause_state.line())
        };
        debug_assert_eq!(
            line,
            self.clause_line_at(code, index, instruction, source)
                .unwrap_or_else(|| self.activity.clause_state.line()),
            "the chunk's line table disagrees with the plan's for instruction {index}"
        );
        // The frame readers' own view of this clause
        // ([`crate::activation::ClauseSnapshot`], which carries where this has
        // to be and why the line cannot come from `Activation::pc`). **Skipped
        // while a fragment is running**, so the enclosing `INTERPRET` clause
        // stays in force for this activation -- the answer given for the frame
        // beneath the `FRAME_INTERPRET` one.
        self.enter_clause_index(index);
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

    /// `INTERPRET`'s work after its expression, from its value: the string
    /// request, the `>>>` line, the debug pause and the fragment's run. The
    /// walked instruction and `Op::ExecWith` both run it.
    pub(crate) fn exec_interpret_value(
        &mut self,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        value: ObjRef,
    ) -> Result<Flow, Failure> {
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
        match self.debug_pause_instruction()? {
            interpret::Pause::Go => {}
            interpret::Pause::Again => return Ok(Flow::Goto(index)),
            interpret::Pause::Transfer(flow) => return Ok(flow),
        }
        // **Nested fragments are bounded by the stack, as calls are.** A
        // fragment runs on this activation, so no activation count grows, and
        // `Op::ExecWith` hands over a value read from a register, so no
        // expression level checked the stack on the way here either. Without
        // this, `zs = 'interpret zs'; interpret zs` overflows the interpreter
        // thread's stack and aborts the process instead of raising 11.1.
        // After the `>>>` line and the pause, as on the oracle: under `trace
        // r` the deepest `INTERPRET` still traces its value before the 11.1.
        // Before anything below is saved, so the raise leaves nothing to undo.
        let probe = 0u8;
        if self.stack_exhausted(&raw const probe) {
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
        let saved_base = std::mem::replace(&mut self.activity.activation_indent, base_indent);
        let saved_line = std::mem::replace(&mut self.activity.clause_line_override, base_line);
        // **The fragment's own condition queue**, which the depth is the
        // key to rather than a second collection --
        // `Activity::fragment_depth` has why a fragment has one.
        // Incremented rather than replaced the way the values saved
        // above are, because a nested fragment inherits each of those
        // and needs a level of its own here.
        self.activity.fragment_depth += 1;
        let line = base_line.unwrap_or_else(|| self.activity.clause_state.line());
        self.enter_fragment_level(line, base_indent);
        // `saved_line` read before the replace above is also the
        // answer to "is a fragment already running", which is the one
        // extra thing `enter_fragment` needs and the only place it is
        // in hand. Nothing new is tracked for it.
        let saved_entry = self.enter_fragment(saved_line.is_some());
        // The string's clauses are code of their own for settling a failed
        // send, as an internal routine's are (`r[class.message.send.settled]`).
        let flow = pinned!(
            self,
            crate::pinning::PinKind::Interpret,
            self.run_fragment(text)
        );
        // **A condition still queued at this depth dies with the
        // fragment**, on the failing path as well as this one, because
        // the activation whose queue it was in is what ends. With
        // `interpret 'zq = raiser()'` and a handler that requeues, the
        // first handler runs and the second never does, and the
        // enclosing clause's own boundary does not pick it up. Dropping
        // the entries also keeps a program that runs `INTERPRET` in a
        // loop from accumulating undeliverable ones.
        let depth = self.activity.fragment_depth;
        self.activity
            .pending_traps
            .retain(|pending| pending.fragment_depth != depth);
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
        self.leave_fragment(saved_entry);
        // The `INTERPRET` clause is the one stopped on again.
        self.activity.clause_state.current_value_indent = base_indent;
        self.activity.activation_indent = saved_base;
        self.activity.clause_line_override = saved_line;
        self.settle_text_sends(flow)
    }

    /// `OPTIONS`'s work after its expression, from its value: the string
    /// request and the `>>>` line, and nothing else. The walked instruction
    /// and `Op::ExecValue` both run it.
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
    /// command clause's and `REPLY`'s. `None` for every other
    /// instruction, which compiles as before.
    pub(crate) fn exec_value_expression<'a>(
        body: &'a CodeBody,
        kind: &'a InstructionKind,
    ) -> Option<ExprRef<'a>> {
        let expression = match kind {
            InstructionKind::Numeric {
                expression: Some(expression),
                ..
            }
            | InstructionKind::Trace(interrexx_parse::Trace::Value(expression)) => expression,
            InstructionKind::Address(address)
                if address.command.is_none() && address.environment.is_none() =>
            {
                address.dynamic.as_ref()?
            }
            InstructionKind::Options { expression } | InstructionKind::Interpret { expression } => {
                expression
            }
            InstructionKind::Command { expression } | InstructionKind::Reply { expression } => {
                expression.as_ref()?
            }
            InstructionKind::Call(call) => match &**call {
                interrexx_parse::Call::Dynamic { target, .. } => target,
                _ => return None,
            },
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
        ) || matches!(kind, InstructionKind::Call(call)
            if matches!(&**call, interrexx_parse::Call::Dynamic { .. }))
    }

    /// [`crate::ir::Op::Exec`]'s work, or [`crate::ir::Op::ExecWith`]'s from
    /// register `src`: the one arm both ops share in the driver. A `GUARD` whose
    /// `WHEN` the chunk compiled into its side table runs it from there.
    #[inline]
    #[expect(
        clippy::too_many_arguments,
        reason = "what the driver's shared arm holds, which the guard's compiled condition reads"
    )]
    pub(crate) fn exec_op(
        &mut self,
        code: &Code<'_>,
        chunk: &crate::ir::Chunk,
        registers: RegFrame<'_>,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        src: Option<u16>,
    ) -> Result<ExecOutcome, Failure> {
        match src {
            None if let InstructionKind::Guard(guard) = &instruction.kind
                && chunk.condition_at(index).is_some() =>
            {
                #[cfg(test)]
                if let Some(parked) = self.scripted_park() {
                    return Ok(parked);
                }
                self.exec_guard(code, index, guard, Some((chunk, registers)))
            }
            None => self.exec_instruction(
                code,
                index,
                instruction,
                source,
                self.activity.region_procedure_permitted,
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
    /// hands `exec_instruction`. A `RAISE` runs from the registers its parts
    /// filled from `src` on.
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
                || matches!(&instruction.kind, InstructionKind::Raise(raise)
                    if RaiseLayout::of(raise).is_some())
                || matches!(&instruction.kind, InstructionKind::Forward(_)),
            "Op::ExecWith on an instruction exec_value_transfers does not name"
        );
        #[cfg(test)]
        if let Some(parked) = self.scripted_park() {
            return Ok(parked);
        }
        if let InstructionKind::Raise(_) = &instruction.kind {
            return self
                .raise_from_registers(instruction, registers, src)
                .map(ExecOutcome::Done);
        }
        if let InstructionKind::Forward(forward) = &instruction.kind {
            return self.exec_forward_evaluated(code, forward, registers, src);
        }
        let value = registers.get(src);
        match &instruction.kind {
            InstructionKind::Interpret { .. } => self
                .exec_interpret_value(index, instruction, source, value)
                .map(ExecOutcome::Done),
            InstructionKind::Call(call)
                if let interrexx_parse::Call::Dynamic { args, .. } = &**call =>
            {
                self.exec_dynamic_call(code, value, code.body.args(args))
                    .map(ExecOutcome::Done)
            }
            // A command that blocked re-runs this op when it is woken, as a
            // blocked `Op::Exec` re-runs its instruction, and ends there.
            InstructionKind::Command { .. } if self.blocked_command_woken(index) => {
                self.end_blocked_command(index, instruction, source)
            }
            InstructionKind::Command { .. } => {
                // The walked clause reads this before evaluating, and the
                // expression's ops ran before this op. The two agree: a call
                // in the expression that returns has put the indent back, and
                // one that does not (a `SIGNAL` out of the callee, a raise)
                // leaves the clause before this op runs.
                let indent = self.activity.clause_state.current_value_indent;
                self.exec_command_value(code, index, instruction, source, value, indent, None, None)
            }
            // `Op::ReplyCheck` made the check that comes before the
            // expression.
            InstructionKind::Reply { .. } => {
                debug_assert!(
                    self.activation().method_identity.is_some(),
                    "Op::ExecWith replied outside a method, past an Op::ReplyCheck that refuses it"
                );
                // Recorded after the expression's ops, where the walked
                // `exec_reply` records it before evaluating. Once the ops have
                // finished the pins in force are the same at both points, but
                // a pinning report for a `REPLY` whose expression parks, which
                // only the walked path can do, differs between the two.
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
            InstructionKind::Trace(interrexx_parse::Trace::Value(_)) => {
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
        if self.activity.clause_line_override.is_none() {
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
        let outcome = match &instruction.kind {
            InstructionKind::Do(_) | InstructionKind::Loop(_) | InstructionKind::Iterate { .. } => {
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
        source: Option<&ProgramSource>,
        instruction: &Instruction,
    ) -> bool {
        let indent = self.activity.clause_state.current_value_indent;
        let is_label = matches!(instruction.kind, InstructionKind::Label { .. });
        let is_command = matches!(instruction.kind, InstructionKind::Command { .. });
        if self.tracing_clause(is_label, is_command)
            && let Some((line, text)) = self.clause_site(source, instruction)
        {
            self.trace_stepped_clause(is_label, is_command, line, indent, &text);
        }
        !self.activity.pending_traps.is_empty() && self.trace_failure_queued()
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
    fn record_failure_at(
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
        if library && let Some(shown) = interrexx_lib::debug_frame(line) {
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

    /// Captures a `LEAVE`/`ITERATE` instruction's own clause site and static
    /// indent the instant it steps, before any propagation -- see
    /// `Flow::Leave`'s own doc comment for why eagerly, and `LeaveOrigin`'s
    /// own doc comment for why `indent` is computed here rather than read
    /// back later. `clause_site` is the free function `record_failure_site`
    /// itself resolves through, shared rather than duplicated: this needs
    /// the same (line, text) pair, just held onto instead of assigned to
    /// `self.failure_site` immediately, since a `LEAVE`/`ITERATE` might
    /// still be consumed by an enclosing `Do`/`Select` rather than ever
    /// becoming a failure at all.
    pub(crate) fn leave_origin(
        &self,
        code: &Code<'_>,
        index: usize,
        source: Option<&ProgramSource>,
        instruction: &Instruction,
    ) -> LeaveOrigin {
        LeaveOrigin {
            site: self.clause_site(source, instruction),
            indent: self.failure_indent(code, index),
            // Already this instruction's own line: `Op::Clause`'s region's
            // `in_clause` set it before dispatching this `step`, through the
            // same `clause_line` call `SIGL` reads.
            clause_line: self.activity.clause_state.line(),
            index,
        }
    }

    /// Assigns `origin`'s own captured site to `self.failure_site`, first
    /// call wins, at `origin`'s own captured indent.
    pub(crate) fn record_leave_failure(&mut self, origin: &LeaveOrigin) {
        self.record_failure_site_at(origin.site.clone(), origin.indent);
    }

    /// The same first-wins record from an already-resolved `(line, text)`
    /// pair rather than from an `&Instruction`, for the one caller that has
    /// no instruction left to resolve: a loop re-test blamed on the
    /// `ITERATE` that transferred control back to it, whose site was
    /// captured a pass earlier (`HeaderClause::Iterate`). `indent` is the
    /// caller's, because that blame prints at the loop body's indent rather
    /// than at the `ITERATE`'s own -- see that variant's doc comment.
    fn record_failure_site_at(&mut self, site: Option<(usize, Vec<u8>)>, indent: usize) {
        if self.activity.failure_site.is_some() {
            return;
        }
        if let Some((line, text)) = site {
            self.activity.failure_site = Some(FailureSite::Clause { line, text, indent });
        }
    }

    /// The condition a source that does not parse raises, its failing clause
    /// recorded as a level of its own.
    /// `name` is the source's where it is not the running program: a file or
    /// a package compiled from lines. An `INTERPRET` fragment's clause is
    /// reported at the line of the clause running it.
    ///
    /// An `EXTERNAL` the parse passed the resolution point for
    /// ([`interrexx_parse::Rejected::binds`]) is resolved first, and its refusal is
    /// reported in place of the parse error, as translation meets it first.
    pub(crate) fn raise_parse_failure(
        &mut self,
        rejected: &interrexx_parse::Rejected,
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
            interrexx_parse::SourceKind::Interpret => self.activity.clause_state.line(),
            interrexx_parse::SourceKind::Program | interrexx_parse::SourceKind::Lines => {
                rejected.error.line(source)
            }
        };
        let (raised, text) = Raised::parse_failure(&rejected.error, source, line);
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
        source: &interrexx_parse::ProgramSource,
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
            interrexx_parse::program_from(interrexx_parse::ProgramSource::from_lines(&[]))
        else {
            return;
        };
        untranslated.source = interrexx_parse::ProgramSource::from_lines(&lines);
        let program = self.load_program(Rc::new(untranslated));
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
            None => FailureSite::Clause {
                line,
                text,
                indent: 0,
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

    /// `text`, a file's, parsed as a whole program, or restored where it is
    /// a compiled image, or the condition it raises reported as `name`'s.
    pub(crate) fn parse_file(
        &mut self,
        text: Vec<u8>,
        name: &[u8],
    ) -> Result<interrexx_parse::Program, Failure> {
        let source = crate::compiled::program_source(text, name)?;
        interrexx_parse::program_from(source)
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
    /// about to leave, for a trap further out: `Activity::
    /// generateProgramInformation` takes every frame at the raise, so the
    /// frames a trap unwinds are still in the condition object.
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
        for site in self
            .activity
            .failure_sites
            .iter_mut()
            .chain(self.activity.failure_site.as_mut())
        {
            if let FailureSite::Packaged { text, .. } = site {
                *site = FailureSite::Rendered {
                    text: std::mem::take(text),
                };
            } else if site.line().is_some() && !matches!(site, FailureSite::Reraised { .. }) {
                let mut text = Vec::new();
                site.push_trace_line(&mut text);
                *site = FailureSite::Rendered { text };
            }
        }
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
        self.activity.failure_site = Some(FailureSite::Reraised { line, name });
        self.activity.failure_origin = Some((package, Some(line)));
        self.activity.failure_propagated = crate::activity::Propagated::BOTH;
        self.activity.failure_reraised = true;
        self.activity.reraised_object = Some(object);
        raised.position = 0;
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

    /// Runs `code.body.instructions[start..end]` in place, one instruction at
    /// a time through `Op::Clause`'s region, and answers what happened.
    fn run_bounded(
        &mut self,
        code: &Code<'_>,
        start: usize,
        end: usize,
        source: Option<&ProgramSource>,
        engine: BodyEngine<'_>,
    ) -> Result<Flow, Failure> {
        let BodyEngine::Chunk { chunk, registers } = engine;
        self.run_bounded_from_chunk(code, chunk, registers, start, end, source)
    }

    /// An `IF`'s own condition, evaluated as the whole of the `IF` clause's
    /// work.
    fn eval_if_condition(
        &mut self,
        code: &Code<'_>,
        condition: ExprRef<'_>,
    ) -> Result<bool, Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        self.eval_condition(
            code,
            condition,
            ConditionTrace::Result(indent),
            raised_if_not_logical,
        )
    }

    /// The expression an op's address names: expression `slot` of
    /// `instruction`, then `path`'s steps down from that slot's root.
    pub(crate) fn chunk_node_at<'a>(
        body: &'a CodeBody,
        instruction: &'a Instruction,
        slot: u16,
        path: NodePath,
    ) -> Option<ExprRef<'a>> {
        let mut node = match (&instruction.kind, slot) {
            (InstructionKind::Assignment { value, .. }, 0) => body.expr(*value),
            // The one expression of an instruction that computes a value and
            // does something with it, slot `0`. A bare form holds no
            // expression at all, so it names no node and matches no arm here.
            (
                InstructionKind::Say {
                    expression: Some(expression),
                }
                | InstructionKind::Return {
                    expression: Some(expression),
                }
                | InstructionKind::Exit {
                    expression: Some(expression),
                }
                | InstructionKind::Push {
                    expression: Some(expression),
                }
                | InstructionKind::Queue {
                    expression: Some(expression),
                },
                0,
            ) => body.expr(*expression),
            (InstructionKind::Forward(forward), slot) => {
                forward_slot(body, forward, u32::from(slot))?
            }
            // The two instructions whose slot `0` exists only in one of their
            // forms. Both are reachable: the expression is compiled through
            // `push_value` like any other, so a call inside it emits an
            // `Op::CallExpr` that addresses the node from here.
            (InstructionKind::Signal(signal), 0) => match &**signal {
                interrexx_parse::Signal::Value(expression) => body.expr(*expression),
                interrexx_parse::Signal::Label(_) | interrexx_parse::Signal::Trap(_) => {
                    return None;
                }
            },
            (
                InstructionKind::Parse(parse)
                | InstructionKind::Arg(parse)
                | InstructionKind::Pull(parse),
                0,
            ) => match &parse.source {
                interrexx_parse::ParseSource::Value(Some(expression)) => body.expr(*expression),
                _ => return None,
            },
            (
                InstructionKind::Parse(parse)
                | InstructionKind::Arg(parse)
                | InstructionKind::Pull(parse),
                slot,
            ) => body.expr(parse.template.get(usize::from(slot) - 1)?.as_ref()?.value?),
            (InstructionKind::If { condition, .. }, 0) => body.expr(*condition),
            // An instruction run by `Op::ExecValue`, whose expression is
            // slot `0`.
            (kind, 0) if let Some(expression) = Self::exec_value_expression(body, kind) => {
                expression
            }
            // A `SELECT CASE`'s expression.
            (
                InstructionKind::Select {
                    case: Some(case), ..
                },
                0,
            ) => body.expr(*case),
            (InstructionKind::When { condition, .. }, 0) => body.expr(*condition),
            (
                InstructionKind::If { condition, .. } | InstructionKind::When { condition, .. },
                slot,
            ) => match body.expr(*condition).kind() {
                ExprView::Logical(items) => items.get(usize::from(slot - 1))??,
                _ => return None,
            },
            // A `DO`/`LOOP` header's `slot`th expression, resolved through the
            // same `loop_header_slot` the compiler emitted the slot's ops from
            // and the same one `eval_chunk_expr` evaluates a declining slot
            // with. Every slot of a header is addressable, not just one, which
            // is why this arm binds `slot` rather than matching a number.
            // Its `WHILE`/`UNTIL` condition, compiled into the loop's test
            // region, at the one slot no header expression takes.
            (InstructionKind::Do(loop_body) | InstructionKind::Loop(loop_body), slot)
                if u32::from(slot) == LOOP_CONDITION_SLOT =>
            {
                body.expr(loop_body.conditional.as_ref()?.condition)
            }
            (InstructionKind::Do(loop_body) | InstructionKind::Loop(loop_body), slot) => {
                loop_header_slot(body, loop_body, u32::from(slot))?
            }
            // A `CALL`'s argument `slot`.
            (InstructionKind::Call(call), slot) => match &**call {
                interrexx_parse::Call::Named { args, .. }
                | interrexx_parse::Call::Qualified { args, .. } => {
                    body.args(args).get(usize::from(slot))??
                }
                _ => return None,
            },
            // A message instruction's term, and the assignment form's value.
            (InstructionKind::Message { term, .. }, 0) => body.expr(*term),
            (
                InstructionKind::Message {
                    value: Some(value), ..
                },
                1,
            ) => body.expr(*value),
            // A `RAISE`'s expression `slot`, as `raise_slot` numbers them.
            (InstructionKind::Raise(raise), slot) => raise_slot(body, raise, slot)?,
            (InstructionKind::Use(use_), slot) => {
                Self::use_arg_default(body, use_, usize::from(slot))?
            }
            _ => return None,
        };
        let mut steps = path.steps();
        while let Some(step) = steps.next() {
            node = match (node.branches(), step) {
                (Branches::Binary(left, _), false) => left,
                (Branches::Binary(_, right), true) => right,
                (Branches::Prefix(operand), false) => operand,
                // A list step: its index in clear steps, then a set one.
                (Branches::Items(args), _) => {
                    let index = list_step(step, &mut steps)?;
                    args.get(index)??
                }
                (Branches::Message { target, args }, _) => {
                    match list_step(step, &mut steps)?.checked_sub(1) {
                        None => target,
                        Some(index) => args.get(index)??,
                    }
                }
                _ => return None,
            };
        }
        Some(node)
    }

    /// Expression `slot` of `instruction`, evaluated as the compiled stream's
    /// [`crate::ir::Op::EvalExpr`] asks.
    pub(crate) fn eval_chunk_expr(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        slot: u32,
    ) -> Result<ObjRef, Failure> {
        match (&instruction.kind, slot) {
            (kind, 0) if let Some(expression) = Self::exec_value_expression(code.body, kind) => {
                self.eval(code, expression)
            }
            (InstructionKind::Use(use_), slot) => {
                let Some(expr) = Self::use_arg_default(code.body, use_, usize::cast_from(slot))
                else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, expr)
            }
            // A `RAISE`'s expression `slot`, evaluated and nothing else: each
            // part's work is its own `Op::RaisePart`.
            (InstructionKind::Raise(raise), slot) => {
                let Some(expr) = u16::try_from(slot)
                    .ok()
                    .and_then(|slot| raise_slot(code.body, raise, slot))
                else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, expr)
            }
            (InstructionKind::If { condition, .. }, 0) => {
                let holds = self.eval_if_condition(code, code.body.expr(*condition))?;
                // In range unconditionally: `SMALL_INT_MAX` is far above one.
                Ok(ObjRef::small_int(i64::from(holds)).unwrap_or(ObjRef::NIL))
            }
            (
                InstructionKind::Select {
                    case: Some(case_expr),
                    ..
                },
                0,
            ) => self.select_case(code, code.body.expr(*case_expr)),
            // A `DO`/`LOOP` header's `slot`th expression, in the order
            // `loop_header_plan` puts them in -- the order they were written,
            // which is the order they are evaluated. The expression is
            // evaluated and nothing else: its `>K>` echo and its validation are
            // ops of their own, because both have to happen before the next
            // expression is evaluated at all.
            (InstructionKind::Do(body) | InstructionKind::Loop(body), slot) => {
                let Some(expr) = loop_header_slot(code.body, body, slot) else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, expr)
            }
            // An `Assignment`'s value, and the one expression of a `SAY`, a
            // `RETURN`, an `EXIT`, a `PUSH` or a `QUEUE`, slot `0`: whatever
            // the expression came to, unvalidated and untagged. Each reaches
            // this arm only for an expression `compile` did not emit a native
            // op for -- a literal is `crate::ir::Op::Const` and a bare symbol
            // is `crate::ir::Op::Load` instead -- and each is trace-identical
            // to arm here because this is the same
            // `eval` call it makes.
            (InstructionKind::Forward(forward), slot) => {
                let Some(expr) = forward_slot(code.body, forward, slot) else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, expr)
            }
            // `SIGNAL VALUE`'s own expression, for the shapes `compile` emits
            // no native op for. The `>K>` echo and the search are
            // `Op::Signal`'s, not this arm's, exactly as a loop header's
            // validation is its own op.
            (InstructionKind::Signal(signal), 0) => {
                let interrexx_parse::Signal::Value(expr) = &**signal else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, code.body.expr(*expr))
            }
            // `PARSE VALUE expr WITH`'s own expression, on the same terms. The
            // `>K>` echo belongs to `Op::ParseBegin`. This fallback is only for
            // the source expression, since an unsupported trigger always runs
            // in the template engine.
            (
                InstructionKind::Parse(parse)
                | InstructionKind::Arg(parse)
                | InstructionKind::Pull(parse),
                0,
            ) => {
                let interrexx_parse::ParseSource::Value(Some(expr)) = &parse.source else {
                    return Err(Loud::instruction(&instruction.kind).into());
                };
                self.eval(code, code.body.expr(*expr))
            }
            (InstructionKind::Assignment { value, .. }, 0) => {
                self.eval(code, code.body.expr(*value))
            }
            (
                InstructionKind::Say {
                    expression: Some(expression),
                }
                | InstructionKind::Return {
                    expression: Some(expression),
                }
                | InstructionKind::Exit {
                    expression: Some(expression),
                }
                | InstructionKind::Push {
                    expression: Some(expression),
                }
                | InstructionKind::Queue {
                    expression: Some(expression),
                },
                0,
            ) => self.eval(code, code.body.expr(*expression)),
            (kind, _) => Err(Loud::instruction(kind).into()),
        }
    }

    /// [`Interp::eval_condition`] for the `WHILE`/`UNTIL` of the loop at
    /// `do_index`, running the ops its condition compiled to
    /// ([`crate::ir::Chunk::conditions`]) instead of walking it, where
    /// `TRACE` shows no intermediates. A condition that calls or sends is
    /// not here at all where the loop's test region takes it
    /// ([`Interp::streams_loop_tests`]), and walks only where that region
    /// is not entered.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the chunk and register file the compiled condition runs against, beside \
                  everything `eval_condition` takes"
    )]
    pub(crate) fn loop_condition(
        &mut self,
        code: &Code<'_>,
        chunk: &crate::ir::Chunk,
        registers: RegFrame<'_>,
        do_index: usize,
        condition: ExprRef<'_>,
        trace: ConditionTrace<'_>,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        if let Some(compiled) = chunk.condition_at(do_index)
            && !self.tracing_intermediates()
        {
            let value = self.run_condition(code, chunk, registers, compiled)?;
            // Never a comma list, which `compile` does not compile.
            return self.condition_value(value, trace, false, raise);
        }
        self.eval_condition(code, condition, trace, raise)
    }

    /// Evaluates `condition` and answers whether it holds, for `IF`/`WHEN`.
    fn eval_condition(
        &mut self,
        code: &Code<'_>,
        condition: ExprRef<'_>,
        trace: ConditionTrace<'_>,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        let value = self.eval(code, condition)?;
        let checked = matches!(condition.kind(), ExprView::Logical(_));
        self.condition_value(value, trace, checked, raise)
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
                // `eval_condition` decides on its own. `SELECT CASE`'s own
                // `WHEN`/`WhenCase` comparison never reaches this function at
                // all -- see `test_case_when`'s own trace calls instead.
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

    /// Whether the `SELECT CASE` value `case` answers true to `==` with any
    /// of a `WHEN CASE`'s `values`, matching on the first that does
    /// (the case value is the receiver, and a non-logical answer is 34.905).
    fn test_case_when(
        &mut self,
        code: &Code<'_>,
        values: Args<'_>,
        case: ObjRef,
        indent: usize,
    ) -> Result<bool, Failure> {
        for value in values.iter().flatten() {
            let value = self.eval(code, value)?;
            self.roots.activity_mut().push_temp(value);
            self.trace_value_result(indent, value);
            let answer = self.apply_binary(interrexx_parse::Operator::StrictEqual, case, value)?;
            self.roots.activity_mut().push_temp(answer);
            self.trace_value_result(indent, answer);
            if self.truth(answer, raised_when_case_not_logical)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// [`Interp::trace_result`] for `value`'s rendering, copied only when the
    /// line prints.
    fn trace_value_result(&mut self, indent: usize, value: ObjRef) {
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
                .clause_line_override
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
        if let Some(line) = self.activity.clause_line_override {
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

/// The index a list step names, `first` its first step and `rest` the ones
/// after it: how many clear steps come before a set one.
fn list_step(first: bool, rest: &mut impl Iterator<Item = bool>) -> Option<usize> {
    let mut index = 0;
    let mut step = first;
    while !step {
        index += 1;
        step = rest.next()?;
    }
    Some(index)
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
/// (`scanner.rs`'s `is_symbol_char`: `! . ? _ 0-9 A-Z a-z`, ASCII only --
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
    pub(crate) fn resolve_stream(
        &mut self,
        name: &[u8],
        input: bool,
        added: bool,
    ) -> Result<ObjRef, Failure> {
        if let Some(standard) = standard_stream_name(name, input) {
            // **The entry of `.local`, not the symbol**: a class of that name
            // or a package's `local` entry changes what `.OUTPUT` finds and
            // not where the builtins write. A `.local` without the entry
            // falls back to the symbol.
            let entry = standard.strip_prefix(b".").unwrap_or(standard);
            return match self.local_route(entry)? {
                Some(found) => Ok(found),
                None => self.dot_variable(standard),
            };
        }
        let qualified = crate::builtin::platform::qualify_name(self, name);
        if let Some(found) = self
            .stream_table()
            .and_then(|table| table.get(qualified.as_slice()))
        {
            return Ok(found.object());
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
            return Ok(replacement);
        }
        let Some(class) = self.rexx_package_class(b"STREAM") else {
            // Only before the stream class library has installed, which is the
            // library bootstrap's own step.
            return Err(Loud::environment_symbol(b".STREAM").into());
        };
        let argument = self.text(name);
        self.roots.activity_mut().push_temp(argument);
        let caller = self.caller();
        let built = pinned!(
            self,
            crate::pinning::PinKind::StreamWrapper,
            self.send_message(class, b"NEW", None, &[Some(argument)], caller)
        )?
        .ok_or_else(|| Failure::from(Raised::no_result(b"NEW")))?;
        if added && let Some(table) = self.stream_table_mut() {
            table
                .get_or_insert_with(Box::default)
                .insert(qualified.into_boxed_slice(), StreamEntry::Opened(built));
        }
        Ok(built)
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
            table.remove(qualified.as_slice());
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
        let mut replacements = Vec::new();
        table.retain(|_, entry| match *entry {
            StreamEntry::Opened(_) => true,
            StreamEntry::Replacement(object) => {
                replacements.push(object);
                false
            }
        });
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
        let program_failed = self.activation().entry == Entry::TopLevel
            && matches!(ended, Err(failure) if !matches!(failure, Failure::Exited(_)));
        let previous = match ended {
            Ok(_) | Err(Failure::Exited(_)) => None,
            Err(_) => Some(self.take_stream_close_condition()),
        };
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
                if first.is_none() && !program_failed {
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
        return Some(if input { b".INPUT" } else { b".OUTPUT" });
    }
    if bare.eq_ignore_ascii_case(b"STDIN") {
        return Some(b".INPUT");
    }
    if bare.eq_ignore_ascii_case(b"STDOUT") {
        return Some(b".OUTPUT");
    }
    if bare.eq_ignore_ascii_case(b"STDERR") {
        return Some(b".ERROR");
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

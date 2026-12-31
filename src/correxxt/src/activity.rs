//! The state of one execution, apart from the interpreter it runs in.

use std::collections::VecDeque;
use std::rc::Rc;

use correxxt_core::ObjRef;

use crate::activation::{Activation, ActivationId};
use crate::clause::ClauseState;
use crate::error::{Failure, FailureSite, FailureSites};
use crate::plan::Package;
use crate::{CallContext, FragmentLevel, NativeFrame, PendingTrap};

/// One trace line's delivery, on [`Activity::delivery`].
#[derive(Default)]
pub(crate) struct Delivery {
    /// `None` until the line's `TraceObject` is made, then how many
    /// activations the activity held when its destination was sent `LINEOUT`:
    /// those above are the destination's.
    pub(crate) floor: Option<usize>,
    /// While a slice waits, how many clauses each activation of the stack has
    /// run since the slice fell due, outermost first. A caller's count is kept
    /// while its callees run.
    pub(crate) counts: Vec<(crate::activation::ActivationId, u32)>,
    /// The slices that fell due while the destination held a guard.
    pub(crate) guarded_slices: u32,
}

/// The states of an activity that a clause's opening has to act on, as one
/// word, so that an opening tests all of them at once. An ordinary clause finds
/// none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Opening(u8);

impl Opening {
    /// `rerun_indent` or `rerun_failure_indent` is set: an interactive-debug
    /// re-run is pending for some clause.
    pub(crate) const RERUN: Opening = Opening(1);
    /// An `INTERPRET` fragment runs, whose clauses echo another line.
    pub(crate) const LINE_OVERRIDE: Opening = Opening(2);
    /// The next clause is allowed to be a `PROCEDURE`.
    const PERMITTED: Opening = Opening(4);
    /// The running clause was opened with that permission.
    const REGION_PERMITTED: Opening = Opening(8);

    /// Whether nothing is to be acted on.
    #[inline(always)]
    pub(crate) fn is_ordinary(self) -> bool {
        self.0 == 0
    }

    /// Whether any state of `states` holds.
    #[inline(always)]
    pub(crate) fn has(self, states: Opening) -> bool {
        self.0 & states.0 != 0
    }

    #[inline(always)]
    fn set(&mut self, states: Opening, on: bool) {
        self.0 = if on {
            self.0 | states.0
        } else {
            self.0 & !states.0
        };
    }
}

/// What each execution of the interpreter needs its own copy of.
pub(crate) struct Activity {
    /// Set by a stream builtin whose message answered nothing, just before it
    /// returns the 44.1 a function call would raise; a `CALL` takes it and
    /// leaves `RESULT` dropped instead (`builtin::answered_nothing`).
    pub(crate) builtin_answered_nothing: bool,
    /// A buffer lent out for a builtin call's evaluated argument values.
    pub(crate) value_buffer: Vec<Option<ObjRef>>,
    /// The activation running right now, held in a field of its own rather
    /// than at the top of [`Activity::suspended`].
    pub(crate) running: Option<Box<Activation>>,
    /// The `TRACE` setting of whatever [`Activity::running`] holds, kept beside
    /// it rather than read through it.
    pub(crate) trace_cache: crate::trace::TraceCache,
    /// A debug input handler may trace its clauses, but cannot open another
    /// interactive stop while it is supplying the current stop's input.
    pub(crate) reading_debug_input: bool,
    /// The activations that entered before [`Activity::running`], oldest
    /// first, so `suspended.last()` is the running activation's own caller.
    #[expect(
        clippy::vec_box,
        reason = "the box is the same one `running` holds, so suspending and \
                  resuming move a pointer instead of the activation"
    )]
    pub(crate) suspended: Vec<Box<Activation>>,
    /// Boxes whose activations have ended, kept for the next push rather than
    /// returned to the allocator. `Interp::recycle_activation` is what fills
    /// it and `Interp::push_activation` what drains it; both carry the
    /// reasoning.
    #[expect(
        clippy::vec_box,
        reason = "the box is the allocation being kept, so unboxing here would \
                  return the very thing this parks"
    )]
    pub(crate) spare_activations: Vec<Box<Activation>>,
    /// The argument lists ended activations were entered with, for
    /// [`Interp::entry_arguments`].
    ///
    /// [`Interp::entry_arguments`]: crate::Interp::entry_arguments
    pub(crate) spare_arguments: crate::SpareArguments,
    /// The time zone that `DATE` and `TIME` read with the clock, for each clause here
    /// that has read it: a `TZ` set later does not move that clause.
    pub(crate) zone_readings: crate::clause_clock::ZoneReadings,
    /// An ended method activation's emptied `EXPOSE` list, kept for its
    /// allocations until the next `EXPOSE` takes it.
    pub(crate) spare_exposed: Option<Box<crate::activation::Exposures>>,
    /// The stream table an installing level left as it ended with no
    /// activation below it but an embedding's instance root, for the next
    /// level so placed, and at last the program (or the package's prologue)
    /// whose install ran them, to take: the `::REQUIRES` prologues and that
    /// program share one table (#1615).
    /// An outermost run clears it as it starts and where its install fails,
    /// so nothing passes from one top-level program or loaded package to the
    /// next.
    pub(crate) outer_streams: Option<Box<crate::stream_table::StreamTable>>,
    /// The native activations on the stack, innermost last. Each carries the
    /// objects an extension's handles name (D5), rooted by
    /// [`Activity::object_roots`] for exactly as long as the frame is on this
    /// stack, so a handle that outlives its activation resolves to nothing.
    #[expect(
        clippy::vec_box,
        reason = "pushing, popping and abandoning a native call move a pointer \
                  instead of the frame"
    )]
    pub(crate) native_handles: Vec<Box<NativeFrame>>,
    /// Frames popped off [`Activity::native_handles`] with the buffers that held
    /// objects cleared, whose allocations the next native call reuses.
    #[expect(
        clippy::vec_box,
        reason = "the box is the allocation being kept for the next native call"
    )]
    pub(crate) native_spares: Vec<Box<NativeFrame>>,
    /// The routines of an internal package running on this activity,
    /// innermost last, below [`Activity::internal_depth`]; the slots above it
    /// are kept for the next call to fill.
    pub(crate) internal_levels: Vec<InternalLevel>,
    /// How many of [`Activity::internal_levels`] are running.
    pub(crate) internal_depth: usize,
    /// The primitive methods running Rexx code on this Rust stack, innermost
    /// last.
    pub(crate) method_levels: Vec<MethodLevel>,
    /// The level of the primitive running a [`crate::Interp::deferred_level`]
    /// body, until Rexx code starts and pushes it onto
    /// [`Activity::method_levels`].
    pub(crate) deferred_level: Option<DeferredLevel>,
    /// While [`crate::Interp::run_loaded`] installs a program's directives, the
    /// settings `::OPTIONS NUMERIC INHERIT` inherits from there: the outer
    /// `Some` says an install is running, the inner value is its caller's.
    /// The install runs in the activation that then runs the main body, so
    /// a `::CONSTANT` expression and a `::REQUIRES` prologue start from it.
    pub(crate) install_caller: Option<Option<correxxt_num::Settings>>,
    /// While a package's directives install, how the activation that installs
    /// them was entered, which a `::CONSTANT` expression's level lists below
    /// it.
    pub(crate) install_call: Option<crate::activation::CallType>,
    /// The thread context every native call and package hook is handed,
    /// which an extension may keep for as long as this interpreter runs;
    /// made by the first ([`crate::Interp::thread_context`]).
    pub(crate) thread: Option<correxxt_api::ffi::ThreadContext>,
    /// Whether this is an attached activity (`r[native.threads.attach]`):
    /// driven by the thread attached to its thread context, which runs it for
    /// each callback, and idle between them, which is its wake source.
    pub(crate) attached: bool,
    /// `current_value_indent` and `current_clause_line`, bundled -- see
    /// `ClauseState`'s own doc comment for what the two share, the property
    /// that decides what belongs alongside them, and why they are one field
    /// rather than two.
    pub(crate) clause_state: ClauseState,
    /// The flattened `DO`/`LOOP`s the op driver has open, innermost
    /// last.
    #[expect(
        clippy::vec_box,
        reason = "the box is the point: a pass boundary takes the top out to hand it a &mut Interp beside it, and moves a pointer rather than the header's Numbers"
    )]
    pub(crate) flat_loops: Vec<Box<crate::run::FlatLoop>>,
    /// The innermost open flat loop, held apart from the stack of
    /// the ones enclosing it.
    pub(crate) flat_top: Option<Box<crate::run::FlatLoop>>,
    /// The objects each open loop driven by message sends to, keyed by its
    /// state (`FlatLoop::object_key`).
    pub(crate) loop_objects: Vec<(usize, ObjRef)>,
    /// The constructs the op driver has open, innermost last, across
    /// every level of it at once.
    pub(crate) frames: crate::ir::drive::Frames,
    /// The level state each call whose callee is running saved, innermost
    /// last.
    pub(crate) call_tails: Vec<crate::run::CallTail>,
    /// The clause regions `Interp::drive`'s levels stopped at a call op,
    /// innermost last.
    pub(crate) parked_calls: Vec<crate::ir::drive::ParkedCall>,
    /// What the call sites of entered call ops keep once their callees
    /// return, each with its op's parked call's index in
    /// [`Activity::parked_calls`], innermost last.
    pub(crate) parked_keeps: Vec<(usize, crate::run::SiteKeep)>,
    /// The levels `Interp::drive` left for a callee, innermost last.
    pub(crate) parked_levels: Vec<crate::ir::drive::ParkedLevel>,
    /// The text an `INTERPRET` parked its clause for, until the driver takes
    /// it as its next level.
    pub(crate) entering_text: Option<Box<crate::run::Text>>,
    /// A `REPLY` continuation's level, until its first run parks it
    /// ([`crate::Interp::open_replied_level`]).
    pub(crate) replied_level: Option<Box<crate::ir::drive::RepliedLevel>>,
    /// The work each primitive method whose Rexx activation is running has
    /// left, innermost last.
    pub(crate) native_tails: Vec<crate::dispatch::NativeTail>,
    /// Boxes a finished loop handed back, so that entering a loop
    /// is a write into an allocation this interpreter already owns. A loop
    /// entered once per two passes is common enough -- `samples/rexxcps.rex`
    /// enters one 140,000 times to run 280,000 passes -- that an allocation
    /// per entry is charged against a saving per pass.
    #[expect(
        clippy::vec_box,
        reason = "these are allocations handed back for reuse, so the box is what is being kept"
    )]
    pub(crate) flat_spares: Vec<Box<crate::run::FlatLoop>>,
    /// A condition raised by `RAISE` whose `CALL ON` handler has not run yet.
    pub(crate) pending_traps: VecDeque<PendingTrap>,
    /// The CATCH clause, by its activation and instruction, that a caught
    /// condition echoed before the `CALL ON` handlers the failing clause
    /// queued ran (`r[instr.catch.handlers]`), so that the clause does not
    /// echo it again when it starts.
    pub(crate) catch_echoed: Option<(ActivationId, usize)>,
    /// What the pause after that CATCH clause answered, which the clause
    /// answers in place of a pause of its own.
    pub(crate) catch_paused: Option<(ActivationId, usize, crate::run::interpret::Pause)>,
    /// The object a `RAISE ... ADDITIONAL` named, held from the raise until
    /// the condition object is built. **The raise's own value and not a
    /// rebuild of it**: measured, `additional 'JUSTONE'` puts a `String` in
    /// the directory and `additional (.array~new)` an empty `Array`, where
    /// reconstructing from the substitution list gives a one-item `Array` and
    /// nothing at all. It lives on `Activity` rather than on `Raised` because a
    /// `Raised` travels inside a `Failure` on the Rust stack, where no
    /// destructure can root it, and this field is covered by the exhaustive
    /// match in `object_roots`.
    pub(crate) pending_additional: Option<ObjRef>,
    /// Condition objects a `CALL ON` trap queued inside a `LIBRARY REXX`
    /// method, owed that method's frame once it returns.
    pub(crate) native_frames_owed: Vec<ObjRef>,
    /// The `RESULT` a condition an extension raised names, held from the
    /// raise until the condition object is built, as
    /// [`Activity::pending_additional`] is.
    pub(crate) pending_result: Option<ObjRef>,
    /// The object a trapped `RAISE` named for `DESCRIPTION`, held from the
    /// raise until the condition object is built, as
    /// [`Activity::pending_additional`] is: `RAISE` allows any object there,
    /// and the condition object has it as it is, where `CONDITION('D')` has
    /// its string value.
    pub(crate) pending_description: Option<ObjRef>,
    /// The `RC` a condition a registered command handler raised carries, held
    /// as [`Activity::pending_additional`] is: an object where the entry's value
    /// is not a rendering of the command's code, `.nil` for an entry present
    /// with no value.
    pub(crate) pending_rc: Option<ObjRef>,
    /// The `==` answers of the CATCH searches being resolved
    /// (`r[instr.catch.code.object]`).
    pub(crate) catch_compares: crate::ir::drive::CatchCompares,
    /// The last answer of [`crate::Interp::callers_catch`], for the levels below the
    /// one that asked.
    pub(crate) callers_caught: std::cell::RefCell<Option<crate::ir::drive::CallersCaught>>,
    /// A copy of the condition object an extension raised a condition from,
    /// held as [`Activity::pending_rc`] is: the condition object it gets
    /// keeps every entry of it that the condition does not set itself
    /// (`r[native.calls.condition-object.entries]`).
    pub(crate) pending_entries: Option<ObjRef>,
    /// The condition object a `RAISE PROPAGATE` re-raises in its caller, from
    /// the propagate until a trap takes it.
    pub(crate) reraised_object: Option<ObjRef>,
    /// The condition object a `RAISE PROPAGATE` of a SYNTAX condition passed
    /// on, whose `TRACEBACK` the report shows as it stands when the condition
    /// reaches the top untrapped (`r[instr.raise.propagate.traceback]`).
    pub(crate) traceback_object: Option<ObjRef>,
    /// How many of the levels that `RAISE PROPAGATE` leaves are still to be
    /// left, which add no frame and no origin: the object has its frames.
    pub(crate) reraise_leaving: usize,
    /// What `SysGeterrno` answers: the `errno` the last failing OS call of
    /// the `rxunixsys` library made on this activity, 0 before any
    /// (`extensions-behaviour.md`, Rulings, errno). The interpreter's own I/O
    /// does not touch it.
    #[cfg(unix)]
    pub(crate) rxunixsys_errno: i32,
    /// What `SockSock_Errno` answers: the `errno` the last OS call of the
    /// `rxsock` library made on this activity, 0 for a success or before any
    /// (`extensions-behaviour.md`, Rulings, errno).
    #[cfg(any(unix, windows))]
    pub(crate) rxsock_errno: i32,
    /// An `rxsock` call waiting for its sockets, which its park polls.
    #[cfg(any(unix, windows))]
    pub(crate) socket_wait: Option<Box<crate::builtin::rxsock::SocketWait>>,
    /// How many level boundaries a `RAISE PROPAGATE` still crosses below the
    /// level whose trap took the condition, which seal no site: the trapping
    /// level's own site is the one the propagate restored.
    pub(crate) propagate_absorb: usize,
    /// The trap a failure took on its way out of a block with a FINALLY
    /// clause, from the end of the clause that held it to the trap or the
    /// next clause the failure reaches.
    pub(crate) finally_claim: Option<Box<crate::ir::drive::ClaimedTrap>>,
    /// The absolute indent the next clause echoes at, in place of the one its
    /// position gives: a `LEAVE` or `ITERATE` that `=` runs again at a debug
    /// pause echoes at the indent of the loop level it reached, not the one
    /// it is nested at. Taken by the clause that uses it.
    rerun_indent: Option<usize>,
    /// The activation, clause index and indent [`Activity::rerun_indent`] gave a
    /// clause that ran again, which the error report echoes the clause at too
    /// if it raises. Other clauses run in between (a debug destination's own
    /// methods), so it is matched by activation and index and cleared when that
    /// clause next starts without a rerun.
    rerun_failure_indent: Option<(ActivationId, usize, usize)>,
    /// What makes a clause's opening more than its ordinary writes, in one
    /// word: the one test an opening makes for all of it.
    opening: Opening,
    /// The absolute printed indent every clause of the **current activation
    /// level** starts from -- `0` for a program's own body, and an
    /// `INTERPRET` fragment's enclosing clause's own printed indent for the
    /// life of that fragment.
    pub(crate) activation_indent: usize,
    /// The clause a `Raised` condition escaped from, as the 1-based line and
    /// the bytes `TRACE` would echo, or `None` if nothing raised.
    pub(crate) failure_site: Option<FailureSite>,
    /// The levels that have already finished failing, innermost first --
    /// `Raised::report`'s echo stack minus its last entry.
    pub(crate) failure_sites: FailureSites,
    /// The `StackFrame` of the level [`Activity::failure_site`] belongs to,
    /// built before that level ends.
    pub(crate) failure_frame: Option<ObjRef>,
    /// The `StackFrame`s of the levels in [`Activity::failure_sites`] that have
    /// one, innermost first: what a trapped condition's `STACKFRAMES` holds
    /// above the trapping activation.
    pub(crate) failure_frames: Vec<ObjRef>,
    /// Whether the failure an extension's method or routine call is answering
    /// is the condition it raised while running, which the native boundary
    /// re-raises in the caller, rather than one its arguments' conversion
    /// raised on the way in.
    pub(crate) native_reraise: bool,
    /// The threads the activity's native code has run on, as
    /// [`crate::signal::current_thread`] names them, each once: what
    /// `RexxSetHalt` finds the activity by ([`crate::scheduler::Named`]).
    pub(crate) native_threads: Vec<usize>,
    /// Whether the failure an extension's method or routine call is answering
    /// is the error the native boundary reports for an untrapped `HALT` or
    /// `NOMETHOD` the call raised. It is reported from the native level, which
    /// has a package and no line, so the report names that package with no
    /// line; and the native call has given up a method's receiver by then, so
    /// a method's level reports itself as a routine's.
    pub(crate) native_reported_on_return: bool,
    /// The activation that [`Interp::dispatching`](crate::Interp::dispatching)
    /// runs code from: a redirection's input reader sending `LINEIN`, or the
    /// end of the redirection of a command that a condition ended. A condition
    /// raised straight into it is taken by the dispatcher and meets no trap.
    pub(crate) dispatcher: Option<crate::activation::ActivationId>,
    /// The innermost message to a stream that a redirection writes, while it
    /// runs.
    pub(crate) target_write: Option<crate::redirect::TargetWrite>,
    /// The `CallRoutine` and `CallProgram` calls in progress, innermost last:
    /// each runs its code on a fresh activation stack, with no Rexx caller.
    pub(crate) api_bases: Vec<ApiBase>,
    /// Whether the dispatcher took a condition during the current send.
    pub(crate) dispatcher_trapped: bool,
    /// A SYNTAX or thrown condition the dispatcher took, which is
    /// handed to the command's own callout to raise once the
    /// command completes.
    pub(crate) input_dispatch_syntax: Option<Failure>,
    /// The innermost of those levels that has a package: its program, whose
    /// file and package a trapped condition names, and its line, which is
    /// the condition's `POSITION` (a native level has none).
    pub(crate) failure_origin: Option<(Package, Option<usize>)>,
    /// How far the failure has travelled from the level that raised it,
    /// which the `PROPAGATED` entry of the object a trap takes says.
    pub(crate) failure_propagated: Propagated,
    /// Whether it was re-raised, so that `POSITION` is no longer the raise's.
    pub(crate) failure_reraised: bool,
    /// The line number every clause echo prints while an `INTERPRET`
    /// fragment is running, overriding the clause's own line in its own
    /// source. Written by [`Activity::replace_clause_line_override`] alone,
    /// which keeps [`Opening::LINE_OVERRIDE`].
    clause_line_override: Option<usize>,
    /// How many `INTERPRET` fragments are running, counted from zero outside
    /// any of them.
    pub(crate) fragment_depth: usize,
    /// The activation, and the [`Activity::fragment_depth`] of its clause,
    /// that takes a halt asked of this activity while a method that correxxt
    /// writes in Rexx runs for the command that clause issued, before or after
    /// the handler written in Rexx has it: the `init`, `finish` and `pending`
    /// of its `CommandContext`. Such a halt is the issuing code's, as it is for
    /// a command issued directly (`r[class.nativecommandhandler.command.halt]`).
    pub(crate) halt_owner: Option<(crate::activation::ActivationId, usize)>,
    /// The activation whose running clause turned interactive tracing on
    /// through a call of the `TRACE` function, so that the clause owes a stop
    /// at its end (`r[env.debugging.start]`). Keyed by activation because the
    /// lines the clause traces can run another activation's clauses first.
    pub(crate) debug_stop_owed: Option<crate::activation::ActivationId>,
    /// Whether the loop test region that ran last was the `DO`/`LOOP`
    /// clause's own first test, whose pause under interactive debug the
    /// region's end takes; a re-test after an `END` takes none, and one after
    /// an `ITERATE` takes the `ITERATE`'s ([`crate::run::EscapePause`]).
    pub(crate) tested_by_do: bool,
    /// A `SetThreadTrace` that native code made through the thread context of a call this
    /// activity runs: the setting, on or off, and the activation depth of the clause that
    /// made the call. The clause boundary that ends that clause, or one of an activation it
    /// returns to, serves it on this activity alone (`r[native.threads.trace]`).
    pub(crate) trace_request: Option<(bool, usize)>,
    /// Each running fragment, outermost first.
    pub(crate) fragments: Vec<FragmentLevel>,
    /// The index, in the innermost running fragment's body, of its clause
    /// being stepped.
    pub(crate) fragment_clause: usize,
    /// Whether a trace line is being delivered to `.TRACEOUTPUT`. A traced
    /// clause inside that delivery writes to the buffer instead of routing
    /// again, so the delivery terminates; the reference run of the one shape
    /// that reaches this answers rc 0 with the trace lines on stderr
    /// (`corpus/oracle-crashes.txt` entry 14, dropped).
    pub(crate) routing_trace: bool,
    /// The delivery, while there is one ([`Activity::routing_trace`]).
    pub(crate) delivery: Option<Box<Delivery>>,
    /// Whether this activity delivers a trace line another activity wrote, to
    /// the end of that line's `LINEOUT`.
    pub(crate) delivering: bool,
    /// The activity whose line a delivering activity delivers, while that
    /// activity waits for it: the one whose number `.CONTEXT~THREAD`
    /// answers, whichever activity asks (`r[instr.trace.delivery.thread]`).
    pub(crate) delivers_for: Option<crate::scheduler::ActivityId>,
    /// The clauses a delivering activity has run since a slice fell due.
    pub(crate) delivery_clauses: u32,
    /// The nesting depth of the code whose trace line this activity
    /// delivers, which its own depth counts on top of.
    pub(crate) depth_base: usize,
    /// Slices a delivering activity let pass while pinned and holding a
    /// guard.
    pub(crate) guarded_slices: u32,
    /// The call and send levels in flight ([`Interp::enter_call_level`]),
    /// and the most there have been.
    ///
    /// [`Interp::enter_call_level`]: crate::Interp::enter_call_level
    pub(crate) depth: usize,
    pub(crate) max_depth: usize,
    /// The depth-1 address of the chain currently being evaluated, kept aside
    /// until that chain turns out to be the deepest one.
    pub(crate) stack_entry: usize,
    /// The two ends of the span, both from the chain that reached
    /// `max_depth`, written together so they can never disagree.
    pub(crate) stack_first: usize,
    pub(crate) stack_deepest: usize,
    /// The call that entered the running activation: what `USE ARG` reads.
    pub(crate) call_context: CallContext,
    /// The name the last call entered under, which the next one under the
    /// same name shares ([`Activity::invocation_name`]). A method's is kept on
    /// its plan ([`Plan::invocation_name`](crate::plan::Plan::invocation_name)).
    last_name: Option<Rc<[u8]>>,
    /// The generator each top-level activation's `RANDOM` seed is drawn from,
    /// `None` until the first is drawn.
    pub(crate) random_source: Option<u64>,
    /// The resolved paths whose `::REQUIRES` directives are still installing on
    /// this activity.
    pub(crate) requires_installing: Vec<Box<[u8]>>,
    /// How many Rust frames pin this activity between the scheduler and its
    /// running driver.
    pub(crate) pin_depth: u32,
    /// The pin depth where the innermost running driver was entered.
    pub(crate) driver_pins: u32,
    /// The park a primitive method answered, from its answer until the
    /// activity wakes.
    pub(crate) native_park: Option<Box<crate::dispatch::NativePark>>,
    #[cfg(windows)]
    pub(crate) windows_util_wait: Option<crate::builtin::rexxutil::windows_interaction::Pending>,
    /// A native call that leaves its driver, from its `prepare` until its
    /// `finish`.
    pub(crate) native_call: Option<Box<crate::dispatch::library::NativeInFlight>>,
    /// A command clause whose child waits off the baton, until the clause
    /// settles it.
    pub(crate) blocked: crate::command::Blocks,
    /// The commands `ADDRESS env command WITH ...` clauses have opened and
    /// not yet issued, innermost last ([`crate::redirect::Issue`]).
    pub(crate) issues: Vec<crate::redirect::Issue>,
    /// Whether a park's continuation is running, outside every driver, so a
    /// native call it makes does not leave one and a Rust routine it runs
    /// waits pinned. A primitive method it runs may still park
    /// (`Interp::park_native`): the park replaces the one resumed, whose
    /// remaining work moves onto it, and the driver parks the activity again
    /// (`Interp::resume_native_park`).
    pub(crate) resuming: bool,
    /// A new activity's first step, until it runs.
    pub(crate) first: Option<crate::scheduler::First>,
    /// Where a started activity records its send's outcome.
    pub(crate) root_then: Option<crate::dispatch::Then>,
    /// The started message whose failure the activity is reporting, once its outcome is
    /// recorded and `root_then` is spent: a `Message~halt` of it reaches the report's delivery
    /// (`r[instr.trace.delivery.owner]`).
    pub(crate) reporting_for: Option<ObjRef>,
    /// The floor of the driver a parked activity left, `None` where it parked
    /// outside one.
    pub(crate) drive_floor: Option<usize>,
    /// The floor of the driver a slice left, and the op of the clause it
    /// resumes at.
    pub(crate) sliced: Option<(usize, u32)>,
    /// How main's root driver ended where a loop other than its own ran it.
    pub(crate) root_end: Option<Result<crate::run::Ended, Failure>>,
    /// The failure a delivery of this activity's trace line ended with,
    /// handed back as it was raised, its levels already on this record.
    pub(crate) delivery_failure: Option<Failure>,
    /// What `.context~thread` answers, assigned on first use
    /// ([`crate::Interp::activity_number`]).
    pub(crate) number: Option<u32>,
    /// What started this activity, for a `>I>` line's `CALLERSTACKFRAME`
    /// where no frame lies below the traced one; `None` for main.
    pub(crate) spawner: Option<Spawner>,
    /// The traceback line of the clause the last source-backed `StackFrame`
    /// was built for, which the frames of every trace line that clause
    /// produces share.
    pub(crate) frame_line: Option<FrameLine>,
    /// How many of this activity's activations have replied and wait for
    /// their split, which a trap handler run at the `REPLY` clause's end
    /// delays to the replier's next clause.
    pub(crate) splits_owed: u32,
    /// The messages whose send failed with the condition now unwinding,
    /// until its condition object is built.
    pub(crate) failed_sends: Vec<ObjRef>,
    /// The first node of the chain of running levels that the last send to be
    /// settled was given ([`crate::Interp::settlement_record`]), for the next
    /// one to share. Not a root: where nothing else holds the chain, the next
    /// one is made anew.
    pub(crate) settled_running: Option<ObjRef>,
    /// The last node of the chain of levels left that it was given, and the
    /// number of its nodes; not a root either.
    pub(crate) settled_left: Option<(ObjRef, usize)>,
    /// The guard locks methods entered by a send wait to reserve, until a
    /// clause boundary of each takes it or parks for it.
    pub(crate) guard_waits: Vec<crate::guards::GuardWait>,
    /// A send to a guarded method other than a Rexx body, run once its
    /// guard lock is granted.
    pub(crate) guarded_send: Option<Box<crate::dispatch::GuardedSend>>,
    /// The guard lock of the method an attached activity's callback entered,
    /// with its `>I>` written, before it gave the baton back to send again
    /// (`Interp::retries_entry_guard`), until the send's next entry.
    pub(crate) retraced: Option<crate::guards::GuardKey>,
    /// Whether a release granted the guard lock this activity's callback
    /// waited for to an activity the callback's lend stopped, which ended
    /// the wait (`Interp::release_guard`), until its next pinned wait.
    pub(crate) lock_to_lender: bool,
    /// Where, in the queue of the guard lock that [`Activity::lock_to_lender`]
    /// says went to a lender, the wait it ended had its place, given up when
    /// the wait ended (`Interp::cancel_wait`), until its next pinned wait.
    pub(crate) kept_place: Option<usize>,
    /// The methods other than Rexx bodies and attributes that are running on
    /// this activity's Rust stack, innermost last.
    pub(crate) running_methods: Vec<correxxt_classes::MethodId>,
    /// A `GUARD` instruction parked for its lock or its `WHEN`.
    pub(crate) guard_exec: Option<Box<crate::guards::GuardExec>>,
    /// The `GUARD WHEN` runs whose conditions are being evaluated, from
    /// their [`crate::ir::Op::Exec`] to their [`crate::ir::Op::GuardTest`],
    /// innermost last: a condition can call a method that runs a `GUARD` of
    /// its own before the test.
    pub(crate) guard_tests: Vec<crate::guards::GuardExec>,
    /// Whether a watched variable changed since the running `GUARD WHEN` last
    /// began evaluating.
    pub(crate) guard_posted: bool,
    /// Whether the activity is parked in a `GUARD WHEN`.
    pub(crate) when_parked: bool,
    /// Its `SysSleep`'s order among the sleepers, while that sleep parks it.
    pub(crate) asleep: Option<u64>,
    /// Whether a halt ended its park early.
    pub(crate) woken_by_halt: bool,
    /// Whether the last HALT raised in it was a signal's, whose report does not wait for room in
    /// standard error ([`crate::Interp::write_trace_report_lines`]).
    pub(crate) halted_by_signal: bool,
    /// A `RexxQueue~lineIn` waiting for its line.
    pub(crate) queue_wait: Option<Box<crate::queue::QueueWait>>,
    /// The guard lock the running scoped native method holds, which it may give up
    /// (`SetGuardOff`) by taking it.
    pub(crate) scoped_guard: Option<crate::guards::GuardKey>,
    /// While it is parked in a semaphore wait, that wait's sleeper order
    /// where it is timed.
    pub(crate) semaphore_wait: Option<Option<u64>>,
    /// The token of the command wait it is parked on, from the park until
    /// the clause runs again; `None` while it runs or is parked on anything
    /// else.
    pub(crate) parked_block: Option<u64>,
    /// The token of the socket wait it is parked on, until that wait's end
    /// has been posted; `None` while it runs or is parked on
    /// anything else.
    pub(crate) parked_socket: Option<u64>,
    /// For a `>K>` line of a `GUARD`'s `WHEN` being routed, whether its value
    /// starts with `0`: the `TraceObject`'s `ISWAITING`.
    pub(crate) waiting_traced: Option<bool>,
    #[cfg(feature = "pinning")]
    pub(crate) pins: crate::pinning::PinStack,
    /// The heap's tag for this activity, `Heap::sharing_tag`.
    #[cfg(feature = "sharing")]
    pub(crate) sharing_tag: u32,
}

/// A [`MethodLevel`] not yet pushed: what pushing it needs, and where it
/// belongs.
pub(crate) struct DeferredLevel {
    /// The activation the method was sent from, which is running while the
    /// level may be pushed.
    pub(crate) caller: Option<crate::activation::ActivationId>,
    pub(crate) name: &'static [u8],
    pub(crate) resolution: Option<crate::dispatch::Resolution>,
    pub(crate) receiver: ObjRef,
    pub(crate) arguments: [Option<ObjRef>; DeferredLevel::MAX_ARGUMENTS],
    pub(crate) count: usize,
}

impl DeferredLevel {
    /// The most arguments a deferred level keeps; a method sent more takes its
    /// level at once.
    pub(crate) const MAX_ARGUMENTS: usize = 2;

    pub(crate) fn arguments(&self) -> &[Option<ObjRef>] {
        &self.arguments[..self.count]
    }
}

/// A `CallRoutine` or `CallProgram` call in progress. It runs on a new
/// activation stack: the code it runs has no Rexx caller, and the activations
/// below the native code that called the API are out of its reach.
pub(crate) struct ApiBase {
    /// The activation running when the call was made, which the code the
    /// call runs must not reach as its caller.
    pub(crate) below: Option<crate::activation::ActivationId>,
    /// The row in [`Activity::native_handles`] of the native call that made
    /// it, which keeps a condition the code `RAISE`s for its
    /// `CheckCondition` and `GetConditionInfo`.
    pub(crate) native: usize,
}

/// A primitive method that is running Rexx code, which runs under an internal
/// activation frame.
pub(crate) struct MethodLevel {
    /// The activation the method was sent from.
    pub(crate) caller: Option<crate::activation::ActivationId>,
    /// The message the method runs under.
    pub(crate) name: Box<[u8]>,
    /// The scope and identity of the method the dispatch ran, or `None` for
    /// the primitive `name` runs for the receiver
    /// ([`Interp::running_primitive`](crate::Interp::running_primitive)).
    pub(crate) resolution: Option<crate::dispatch::Resolution>,
    pub(crate) receiver: ObjRef,
    pub(crate) arguments: Box<[Option<ObjRef>]>,
}

/// A routine of an internal package that is running, which runs as a native
/// activation.
pub(crate) struct InternalLevel {
    /// The activation the call was made from.
    pub(crate) caller: Option<crate::activation::ActivationId>,
    pub(crate) row: &'static crate::internal_routines::InternalRoutine,
    pub(crate) name: LevelName,
    /// The name a [`LevelName::Called`] level was called by.
    pub(crate) called: Vec<u8>,
    /// The caller's argument buffer, lent for the call and shared with the
    /// routine's body, so neither copies it.
    pub(crate) arguments: Rc<Vec<Option<ObjRef>>>,
    /// Where the call's arguments start in [`InternalLevel::arguments`].
    pub(crate) from: usize,
    /// The `Routine` object the call ran, or `.nil` for the one standing
    /// for the row.
    pub(crate) executable: ObjRef,
}

/// The name an [`InternalLevel`]'s frame reports.
#[derive(Clone, Copy)]
pub(crate) enum LevelName {
    /// The row's name, upcased.
    Upper,
    /// The row's name as the row spells it.
    Row,
    /// [`InternalLevel::called`].
    Called,
}

impl InternalLevel {
    /// A slot no call has filled yet.
    pub(crate) fn spare() -> InternalLevel {
        InternalLevel {
            caller: None,
            row: &crate::internal_routines::INTERNAL_ROUTINES[0],
            name: LevelName::Upper,
            called: Vec::new(),
            arguments: Rc::new(Vec::new()),
            from: 0,
            executable: ObjRef::NIL,
        }
    }
}

/// A clause's traceback line as a `StackFrame` carries it, rendered once.
///
/// `TRACE I` writes a line per term of a clause, and each line's
/// `TraceObject` carries the frame of the traced level, whose `TRACELINE` is
/// the whole clause. The frames of one clause's trace lines share this one
/// rendering, so tracing a clause costs time linear in its length.
pub(crate) struct FrameLine {
    /// The clause rendered, as the frame's builder sees it.
    pub(crate) key: FrameLineKey,
    /// The rendering, which each frame takes as its string value.
    pub(crate) text: Rc<[u8]>,
    /// The string each frame holds as its `TRACELINE`.
    pub(crate) string: ObjRef,
}

/// Everything a source-backed clause's traceback line is made from: the
/// program's source, by its generational id, the clause in it, and the line
/// and indent it was traced at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameLineKey {
    pub(crate) program: crate::plan::ProgramId,
    pub(crate) body: Option<usize>,
    pub(crate) index: usize,
    pub(crate) line: usize,
    pub(crate) indent: usize,
}

/// What a spawned activity keeps of the activity and frame that started it.
pub(crate) enum Spawner {
    /// The spawner's number, and the `StackFrame` and executable of its
    /// innermost level where it had one.
    Frame {
        thread: u32,
        frame: Option<(ObjRef, ObjRef)>,
    },
    /// The `StringTable` built from those, shared by every later line.
    Table(ObjRef),
}

impl Activity {
    /// Whether the halt request queued for this activity ends the command
    /// whose wait it ends: a program or native code asked for it, and no
    /// signal. Ctrl-C at a terminal reaches the command by itself, which a
    /// signal's request would interrupt a second time
    /// (`r[conc.halt.pending.deviation.10]`).
    pub(crate) fn halt_ends_command(&self) -> bool {
        (self.pending_traps.iter()).any(|pending| pending.request && pending.signals.is_empty())
    }

    /// The objects the raise of a condition supplied for its condition object:
    /// `ADDITIONAL`, `RESULT`, `DESCRIPTION`, `RC`, and the object it was
    /// raised from.
    pub(crate) fn supplied(&self) -> [Option<ObjRef>; 5] {
        [
            self.pending_additional,
            self.pending_result,
            self.pending_description,
            self.pending_rc,
            self.pending_entries,
        ]
    }

    /// Puts `supplied` in place of what [`Activity::supplied`] answers, which
    /// is returned.
    pub(crate) fn swap_supplied(&mut self, supplied: [Option<ObjRef>; 5]) -> [Option<ObjRef>; 5] {
        let was = self.supplied();
        [
            self.pending_additional,
            self.pending_result,
            self.pending_description,
            self.pending_rc,
            self.pending_entries,
        ] = supplied;
        was
    }

    /// Whether an interactive-debug re-run's indent is pending for some
    /// clause: [`Activity::rerun_indent`] or
    /// [`Activity::rerun_failure_indent`] is set.
    #[inline(always)]
    pub(crate) fn rerun_pending(&self) -> bool {
        self.opening.has(Opening::RERUN)
    }

    /// What the next clause's opening has to do beyond its ordinary writes.
    #[inline(always)]
    pub(crate) fn opening(&self) -> Opening {
        self.opening
    }

    /// The line every clause echo prints while an `INTERPRET` fragment is
    /// running, or `None` outside one.
    #[inline(always)]
    pub(crate) fn clause_line_override(&self) -> Option<usize> {
        self.clause_line_override
    }

    /// Sets the line [`Activity::clause_line_override`] answers, answering the
    /// one it replaces.
    #[inline]
    pub(crate) fn replace_clause_line_override(&mut self, line: Option<usize>) -> Option<usize> {
        self.opening.set(Opening::LINE_OVERRIDE, line.is_some());
        std::mem::replace(&mut self.clause_line_override, line)
    }

    /// Whether the instruction about to be stepped is allowed to be a
    /// `PROCEDURE` -- and, read the other way, whether it is the first
    /// instruction executed in its activation.
    #[inline(always)]
    pub(crate) fn procedure_permitted(&self) -> bool {
        self.opening.has(Opening::PERMITTED)
    }

    /// Sets what [`Activity::procedure_permitted`] answers.
    #[inline(always)]
    pub(crate) fn permit_procedure(&mut self, permitted: bool) {
        self.opening.set(Opening::PERMITTED, permitted);
    }

    /// What [`Activity::procedure_permitted`] answered when the running
    /// [`crate::ir::Op::Clause`] region opened, for the one op that needs it.
    #[inline(always)]
    pub(crate) fn region_procedure_permitted(&self) -> bool {
        self.opening.has(Opening::REGION_PERMITTED)
    }

    /// Sets what [`Activity::region_procedure_permitted`] answers.
    #[inline(always)]
    pub(crate) fn permit_region_procedure(&mut self, permitted: bool) {
        self.opening.set(Opening::REGION_PERMITTED, permitted);
    }

    /// Moves the permission to the clause that opens, which spends it, where
    /// `grants`; a clause outside a driven body has none.
    pub(crate) fn take_procedure_permission(&mut self, grants: bool) {
        debug_assert!(
            grants || !self.procedure_permitted(),
            "a permission granted outside a driven body"
        );
        let permitted = grants && self.procedure_permitted();
        self.permit_region_procedure(permitted);
        if grants {
            self.permit_procedure(false);
        }
    }

    /// Whether the activity allows a leaf method to skip activation entry.
    /// Name every field so new activity state is reviewed against the shortcut.
    #[inline]
    pub(crate) fn leaf_method_is_quiet(&self) -> bool {
        let Self {
            pending_traps,
            guard_waits,
            splits_owed,
            deferred_level,
            routing_trace,
            delivery: _,
            opening,
            // State the shortcut does not consult.
            // A quiet method raises nothing, so no trap a FINALLY clause
            // claimed is released in it.
            finally_claim: _,
            // Set only between a CATCH clause taking a condition and the
            // clause's opening, which no quiet method runs between.
            catch_echoed: _,
            catch_paused: _,
            builtin_answered_nothing: _,
            // Read only by a refusal a running primitive raises.
            install_caller: _,
            install_call: _,
            value_buffer: _,
            running: _,
            trace_cache: _,
            reading_debug_input: _,
            suspended: _,
            spare_activations: _,
            spare_arguments: _,
            zone_readings: _,
            spare_exposed: _,
            outer_streams: _,
            native_handles: _,
            native_spares: _,
            internal_levels: _,
            internal_depth: _,
            method_levels: _,
            thread: _,
            attached: _,
            clause_state: _,
            flat_loops: _,
            flat_top: _,
            loop_objects: _,
            frames: _,
            call_tails: _,
            parked_calls: _,
            parked_keeps: _,
            parked_levels: _,
            // Set and taken between an `INTERPRET`'s op and its level.
            entering_text: _,
            replied_level: _,
            native_tails: _,
            flat_spares: _,
            pending_additional: _,
            native_frames_owed: _,
            pending_result: _,
            pending_description: _,
            pending_rc: _,
            // Filled only while a CATCH search sends `==`, which a quiet
            // method's own sends do not reach.
            catch_compares: _,
            // Holds no object, and is checked against each level it is read for.
            callers_caught: _,
            pending_entries: _,
            reraised_object: _,
            traceback_object: _,
            reraise_leaving: _,
            #[cfg(unix)]
                rxunixsys_errno: _,
            #[cfg(any(unix, windows))]
                rxsock_errno: _,
            #[cfg(any(unix, windows))]
                socket_wait: _,
            propagate_absorb: _,
            rerun_indent: _,
            rerun_failure_indent: _,
            activation_indent: _,
            failure_site: _,
            failure_sites: _,
            failure_frame: _,
            failure_frames: _,
            native_reraise: _,
            native_threads: _,
            native_reported_on_return: _,
            dispatcher: _,
            target_write: _,
            api_bases: _,
            dispatcher_trapped: _,
            input_dispatch_syntax: _,
            failure_origin: _,
            failure_propagated: _,
            failure_reraised: _,
            clause_line_override: _,
            fragment_depth: _,
            halt_owner: _,
            debug_stop_owed: _,
            tested_by_do: _,
            trace_request: _,
            fragments: _,
            fragment_clause: _,
            delivering: _,
            delivers_for: _,
            delivery_clauses: _,
            depth_base: _,
            guarded_slices: _,
            depth: _,
            max_depth: _,
            stack_entry: _,
            stack_first: _,
            stack_deepest: _,
            call_context: _,
            last_name: _,
            random_source: _,
            requires_installing: _,
            pin_depth: _,
            driver_pins: _,
            native_park: _,
            #[cfg(windows)]
                windows_util_wait: _,
            native_call: _,
            blocked: _,
            issues: _,
            resuming: _,
            first: _,
            root_then: _,
            reporting_for: _,
            drive_floor: _,
            sliced: _,
            root_end: _,
            delivery_failure: _,
            number: _,
            spawner: _,
            frame_line: _,
            failed_sends: _,
            settled_running: _,
            settled_left: _,
            guarded_send: _,
            retraced: _,
            lock_to_lender: _,
            kept_place: _,
            running_methods: _,
            guard_exec: _,
            guard_tests: _,
            guard_posted: _,
            when_parked: _,
            asleep: _,
            woken_by_halt: _,
            halted_by_signal: _,
            queue_wait: _,
            scoped_guard: _,
            semaphore_wait: _,
            parked_block: _,
            parked_socket: _,
            waiting_traced: _,
            #[cfg(feature = "pinning")]
                pins: _,
            #[cfg(feature = "sharing")]
                sharing_tag: _,
        } = self;
        pending_traps.is_empty()
            && guard_waits.is_empty()
            && *splits_owed == 0
            && deferred_level.is_none()
            && !*routing_trace
            && !opening.has(Opening::RERUN)
    }

    /// Sets [`Activity::rerun_indent`], answering the one it replaces.
    pub(crate) fn replace_rerun_indent(&mut self, indent: Option<usize>) -> Option<usize> {
        let old = std::mem::replace(&mut self.rerun_indent, indent);
        self.note_rerun_pending();
        old
    }

    /// Keeps [`Opening::RERUN`] in step with the two fields it stands for,
    /// after a write of either.
    fn note_rerun_pending(&mut self) {
        let pending = self.rerun_indent.is_some() || self.rerun_failure_indent.is_some();
        self.opening.set(Opening::RERUN, pending);
    }

    /// The clause a re-run's indent also applies to in an error report.
    pub(crate) fn rerun_failure_indent(&self) -> Option<(ActivationId, usize, usize)> {
        self.rerun_failure_indent
    }

    /// Sets [`Activity::rerun_failure_indent`].
    pub(crate) fn set_rerun_failure_indent(&mut self, at: Option<(ActivationId, usize, usize)>) {
        self.rerun_failure_indent = at;
        self.note_rerun_pending();
    }

    /// `name` for a call's calling convention, shared with the last call's
    /// when the bytes are the same.
    #[inline]
    pub(crate) fn invocation_name(&mut self, name: &[u8]) -> Rc<[u8]> {
        match &self.last_name {
            Some(last) if **last == *name => Rc::clone(last),
            _ => self.new_invocation_name(name),
        }
    }

    /// [`Activity::invocation_name`] for a name other than the last one.
    #[cold]
    #[inline(never)]
    fn new_invocation_name(&mut self, name: &[u8]) -> Rc<[u8]> {
        let shared: Rc<[u8]> = Rc::from(name);
        self.last_name = Some(Rc::clone(&shared));
        shared
    }

    pub(crate) fn new() -> Activity {
        Activity {
            builtin_answered_nothing: false,
            value_buffer: Vec::new(),
            running: None,
            suspended: Vec::new(),
            spare_activations: Vec::new(),
            spare_arguments: crate::SpareArguments::default(),
            zone_readings: crate::clause_clock::ZoneReadings::default(),
            spare_exposed: None,
            outer_streams: None,
            thread: None,
            attached: false,
            native_handles: Vec::new(),
            native_spares: Vec::new(),
            internal_levels: Vec::new(),
            internal_depth: 0,
            method_levels: Vec::new(),
            deferred_level: None,
            install_caller: None,
            install_call: None,
            clause_state: ClauseState::new(),
            flat_loops: Vec::new(),
            flat_top: None,
            loop_objects: Vec::new(),
            flat_spares: Vec::new(),
            frames: crate::ir::drive::Frames::default(),
            call_tails: Vec::new(),
            parked_calls: Vec::new(),
            parked_keeps: Vec::new(),
            parked_levels: Vec::new(),
            entering_text: None,
            replied_level: None,
            native_tails: Vec::new(),
            pending_traps: VecDeque::new(),
            catch_echoed: None,
            catch_paused: None,
            pending_additional: None,
            native_frames_owed: Vec::new(),
            reraised_object: None,
            traceback_object: None,
            reraise_leaving: 0,
            #[cfg(unix)]
            rxunixsys_errno: 0,
            #[cfg(any(unix, windows))]
            rxsock_errno: 0,
            #[cfg(any(unix, windows))]
            socket_wait: None,
            propagate_absorb: 0,
            finally_claim: None,
            pending_result: None,
            pending_description: None,
            pending_rc: None,
            catch_compares: Default::default(),
            callers_caught: Default::default(),
            pending_entries: None,
            rerun_indent: None,
            rerun_failure_indent: None,
            opening: Opening::default(),
            activation_indent: 0,
            failure_site: None,
            failure_sites: FailureSites::default(),
            failure_frame: None,
            failure_frames: Vec::new(),
            failure_origin: None,
            failure_propagated: Propagated::default(),
            failure_reraised: false,
            native_reraise: false,
            native_threads: Vec::new(),
            native_reported_on_return: false,
            dispatcher: None,
            target_write: None,
            api_bases: Vec::new(),
            dispatcher_trapped: false,
            input_dispatch_syntax: None,
            clause_line_override: None,
            fragment_depth: 0,
            halt_owner: None,
            debug_stop_owed: None,
            tested_by_do: false,
            trace_request: None,
            fragments: Vec::new(),
            fragment_clause: 0,
            routing_trace: false,
            delivery: None,
            delivering: false,
            delivers_for: None,
            delivery_clauses: 0,
            depth_base: 0,
            guarded_slices: 0,
            depth: 0,
            max_depth: 0,
            stack_entry: 0,
            stack_first: 0,
            stack_deepest: 0,
            call_context: CallContext::default(),
            last_name: None,
            random_source: None,
            requires_installing: Vec::new(),
            pin_depth: 0,
            driver_pins: 0,
            native_park: None,
            #[cfg(windows)]
            windows_util_wait: None,
            native_call: None,
            blocked: crate::command::Blocks::default(),
            issues: Vec::new(),
            resuming: false,
            first: None,
            root_then: None,
            reporting_for: None,
            drive_floor: None,
            sliced: None,
            root_end: None,
            delivery_failure: None,
            number: None,
            spawner: None,
            frame_line: None,
            splits_owed: 0,
            failed_sends: Vec::new(),
            settled_running: None,
            settled_left: None,
            guard_waits: Vec::new(),
            guarded_send: None,
            retraced: None,
            lock_to_lender: false,
            kept_place: None,
            running_methods: Vec::new(),
            guard_exec: None,
            guard_tests: Vec::new(),
            guard_posted: false,
            when_parked: false,
            asleep: None,
            woken_by_halt: false,
            halted_by_signal: false,
            queue_wait: None,
            scoped_guard: None,
            semaphore_wait: None,
            parked_block: None,
            parked_socket: None,
            waiting_traced: None,
            trace_cache: crate::trace::TraceCache::of(crate::trace::TraceMode::OFF, false),
            reading_debug_input: false,
            #[cfg(feature = "pinning")]
            pins: crate::pinning::PinStack::default(),
            #[cfg(feature = "sharing")]
            sharing_tag: 0,
        }
    }

    /// Appends the program of each activation on this activity's stack, and
    /// of the level the failure being unwound came from.
    ///
    /// A replied activation's continuation holds no activation of its own:
    /// the replying activation stays on this stack, and so in this walk,
    /// until it ends and moves into the continuation's activity.
    pub(crate) fn running_programs(&self, out: &mut Vec<crate::plan::ProgramId>) {
        if let Some((crate::plan::Package::Program(program), _)) = self.failure_origin {
            out.push(program);
        }
        out.extend(
            self.running
                .iter()
                .map(std::ops::Deref::deref)
                .chain(self.suspended.iter().map(Box::as_ref))
                .map(|activation| activation.program_id),
        );
    }

    /// Calls `visit` on every activation on the activity's stack.
    pub(crate) fn for_each_activation_mut(&mut self, visit: &mut impl FnMut(&mut Activation)) {
        for activation in self.running.iter_mut().chain(self.suspended.iter_mut()) {
            visit(activation);
        }
    }

    /// Appends the program and directive of every activation on the
    /// activity's stack, the ones [`Activity::running_programs`] names.
    pub(crate) fn running_bodies(&self, out: &mut Vec<(crate::plan::ProgramId, Option<usize>)>) {
        out.extend(
            self.running
                .iter()
                .map(std::ops::Deref::deref)
                .chain(self.suspended.iter().map(Box::as_ref))
                .map(|activation| (activation.program_id, activation.body)),
        );
    }

    /// Appends every method other than a Rexx body that runs on this
    /// activity or waits on it to run: one on its Rust stack, a native call
    /// away on another thread, and a send parked for its guard lock.
    pub(crate) fn running_methods(&self, out: &mut Vec<correxxt_classes::MethodId>) {
        out.extend(self.running_methods.iter().copied());
        out.extend(self.native_call.as_ref().and_then(|call| call.method()));
        out.extend(self.guarded_send.as_ref().map(|send| send.method()));
    }

    /// Appends every `ObjRef` the activity must hand the collector to `out`,
    /// and names every field that does not need to be handed over.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        let Activity {
            // Every push site roots the value as a temp before it lands here.
            value_buffer: _,
            // An activation and an instruction, which hold no object.
            catch_echoed: _,
            // A value it holds was pushed as a temp when it was set.
            catch_paused: _,
            builtin_answered_nothing: _,
            running,
            trace_cache: _,
            reading_debug_input: _,
            suspended,
            // A finished activation's leftovers, overwritten at reuse and read
            // by nothing in between.
            spare_activations: _,
            spare_arguments: _,
            zone_readings: _,
            // Empty whenever it is kept.
            spare_exposed: _,
            outer_streams,
            // Handles for constants that are not heap objects, and the
            // innermost native call, whose frame `native_handles` roots.
            thread: _,
            attached: _,
            native_handles,
            // A pop clears the buffers that held objects, and a push
            // overwrites the handle fields before anything reads them, so a
            // spare names nothing to root.
            native_spares: _,
            // A running call's arguments are its caller's temps, and a slot
            // above the depth holds an emptied buffer.
            internal_levels,
            internal_depth,
            method_levels,
            deferred_level,
            // An identity, which holds no object.
            install_caller: _,
            install_call: _,
            clause_state: _,
            // The `DO OVER` snapshot sits in a register held for the loop's
            // lifetime, and `RootSet` reaches a register as a temp.
            flat_loops: _,
            flat_top: _,
            loop_objects,
            frames,
            // A saved convention is the caller's, whose arguments and
            // receiver that caller's temps and registers root; a lent argument
            // stack holds values its caller's registers root; a parked level's
            // registers stay reserved in the arena.
            call_tails: _,
            parked_calls: _,
            // A kept copy is pinned while its call runs.
            parked_keeps: _,
            parked_levels: _,
            // Taken before anything else runs, and its transfer's value is a temp.
            entering_text: _,
            // Its registers are the record's parked values.
            replied_level: _,
            native_tails,
            // Overwritten at reuse, as `spare_activations` is.
            flat_spares: _,
            pending_traps,
            pending_additional,
            native_frames_owed,
            reraised_object,
            traceback_object,
            reraise_leaving: _,
            #[cfg(unix)]
                rxunixsys_errno: _,
            #[cfg(any(unix, windows))]
                rxsock_errno: _,
            #[cfg(any(unix, windows))]
                socket_wait: _,
            propagate_absorb: _,
            // A trap, which holds a label and no object.
            finally_claim: _,
            pending_result,
            pending_description,
            pending_rc,
            catch_compares,
            callers_caught: _,
            pending_entries,
            rerun_indent: _,
            rerun_failure_indent: _,
            opening: _,
            activation_indent: _,
            failure_site: _,
            failure_sites: _,
            failure_frame,
            failure_frames,
            // A package identity and a line.
            failure_origin: _,
            failure_propagated: _,
            failure_reraised: _,
            // Thread names.
            native_threads: _,
            // Flags and an activation identity.
            native_reraise: _,
            native_reported_on_return: _,
            dispatcher: _,
            target_write,
            // Activation identities and native rows.
            api_bases: _,
            dispatcher_trapped: _,
            // A condition, whose ADDITIONAL `pending_additional` roots.
            input_dispatch_syntax: _,
            clause_line_override: _,
            fragment_depth: _,
            halt_owner: _,
            debug_stop_owed: _,
            tested_by_do: _,
            trace_request: _,
            fragments: _,
            fragment_clause: _,
            routing_trace: _,
            delivery: _,
            delivering: _,
            delivers_for: _,
            delivery_clauses: _,
            depth_base: _,
            guarded_slices: _,
            depth: _,
            max_depth: _,
            stack_entry: _,
            stack_first: _,
            stack_deepest: _,
            // A running call's arguments and receiver are the caller's temps;
            // `CallContext::object_roots` is the parked case's other route.
            call_context: _,
            last_name: _,
            random_source: _,
            requires_installing: _,
            pin_depth: _,
            driver_pins: _,
            native_park,
            native_call,
            blocked,
            issues,
            resuming: _,
            first,
            root_then,
            reporting_for,
            drive_floor: _,
            sliced: _,
            root_end,
            delivery_failure,
            number: _,
            spawner,
            frame_line,
            splits_owed: _,
            failed_sends,
            // Handles whose objects the heap may have freed.
            settled_running: _,
            settled_left: _,
            // Each key's object is its waiting activation's receiver.
            guard_waits: _,
            guarded_send,
            retraced,
            lock_to_lender: _,
            kept_place: _,
            running_methods: _,
            guard_exec,
            guard_tests,
            guard_posted: _,
            when_parked: _,
            asleep: _,
            #[cfg(windows)]
                windows_util_wait: _,
            woken_by_halt: _,
            halted_by_signal: _,
            queue_wait: _,
            scoped_guard: _,
            semaphore_wait: _,
            parked_block: _,
            parked_socket: _,
            waiting_traced: _,
            #[cfg(feature = "pinning")]
                pins: _,
            #[cfg(feature = "sharing")]
                sharing_tag: _,
        } = self;
        for exec in guard_exec
            .iter()
            .map(|exec| &**exec)
            .chain(guard_tests.iter())
        {
            out.extend(exec.watched.iter().flat_map(|var| [var.owner, var.scope]));
        }
        out.extend(loop_objects.iter().map(|(_, object)| *object));
        // What a running FINALLY clause holds: a value to return, or a
        // condition's objects (`r[instr.finally.resume]`).
        for frame in frames.iter() {
            frame.held_objects(out);
        }
        if let Some(send) = guarded_send {
            send.object_roots(out);
        }
        out.extend(retraced.iter().flat_map(|key| [key.object, key.scope]));
        // The raise's own `ADDITIONAL`, alive between the raise and the
        // condition object that will hold it.
        out.extend(*pending_additional);
        blocked.object_roots(out);
        for issue in issues {
            issue.object_roots(out);
        }
        out.extend(native_frames_owed.iter().copied());
        out.extend(*pending_result);
        out.extend(*pending_description);
        out.extend(*pending_rc);
        catch_compares.object_roots(out);
        out.extend(*pending_entries);
        out.extend(*reraised_object);
        out.extend(*traceback_object);
        out.extend(*failure_frame);
        out.extend(failure_frames.iter().copied());
        out.extend(failed_sends.iter().copied());
        match spawner {
            Some(Spawner::Frame {
                frame: Some((frame, executable)),
                ..
            }) => out.extend([*frame, *executable]),
            Some(Spawner::Table(table)) => out.push(*table),
            _ => {}
        }
        out.extend(frame_line.as_ref().map(|line| line.string));
        if let Some(Failure::Exited(value)) = delivery_failure {
            out.extend(*value);
        }
        match root_end {
            Some(Ok(crate::run::Ended::Returned(value) | crate::run::Ended::Exited(value)))
            | Some(Err(Failure::Exited(value))) => out.extend(*value),
            _ => {}
        }
        for tail in native_tails {
            tail.object_roots(out);
        }
        for level in method_levels {
            out.push(level.receiver);
            out.extend(level.arguments.iter().flatten().copied());
        }
        if let Some(level) = deferred_level {
            out.push(level.receiver);
            out.extend(level.arguments().iter().flatten().copied());
        }
        out.extend(
            internal_levels[..*internal_depth]
                .iter()
                .map(|level| level.executable)
                .filter(|executable| *executable != ObjRef::NIL),
        );
        if let Some(park) = native_park {
            park.object_roots(out);
        }
        if let Some(call) = native_call {
            call.object_roots(out);
        }
        if let Some(crate::scheduler::First::Send(send)) = first {
            send.object_roots(out);
        }
        if let Some(then) = root_then {
            then.object_roots(out);
        }
        out.extend(*reporting_for);
        // Everything a native call has been handed, and the receiver it is
        // writing object variables through. Held here rather than by the
        // collector's other routes because an extension's handle is the only
        // reference to it: nothing on the Rexx side names an object a native
        // method allocated and has not returned yet.
        for frame in native_handles {
            frame.object_roots(out);
        }
        // Each queued trap's condition object. Destructured rather than
        // reached by field: the match above guards `Activity`'s own fields, and
        // an `ObjRef` added inside this `VecDeque` would otherwise arrive
        // unrooted with nothing to say so.
        for PendingTrap {
            condition: _,
            rc: _,
            description: _,
            object,
            activation: _,
            boundary: _,
            request: _,
            polled: _,
            wakes: _,
            signals: _,
            fragment_depth: _,
            trace_failure: _,
        } in pending_traps
        {
            out.extend(*object);
        }
        for write in target_write
            .iter()
            .filter_map(|write| write.refused.as_ref())
        {
            out.extend([write.stream, write.result]);
        }
        // Everything each activation on the stack holds
        // (`Activation::object_roots`). Among it: the context object, which
        // `Interp::context_object` creates and nothing else refers to; a
        // `REPLY`'s value and moved continuation, until its activation ends;
        // the `Method` object a method no dictionary entry names runs for,
        // which a method that took its own entry back holds nowhere else; the
        // trapped condition's object, which a `CALL ON` handler's activation
        // and every callee that inherits its `CONDITION()` hold once the queue
        // has handed it over; and the streams the builtins opened by name,
        // which only the table holds. Handed over here rather than kept
        // rooted per activation because the alternative is a global root
        // whose key has to be minted, replaced and retired as activations come
        // and go, and this pays only when a collection actually happens.
        for activation in running
            .iter()
            .map(std::ops::Deref::deref)
            .chain(suspended.iter().map(Box::as_ref))
        {
            activation.object_roots(out);
        }
        // The streams a `::REQUIRES` prologue left for the program after it,
        // which only this table holds until that program takes it.
        if let Some(table) = outer_streams {
            out.extend(table.objects());
        }
    }
}

/// How far a failure now unwinding has travelled (`r[cond.information.propagated]`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Propagated {
    /// It has left a level, or was raised again: what a `SIGNAL ON` trap
    /// further out sees.
    pub(crate) level: bool,
    /// It has left a level that is not an internal routine, or was raised
    /// again: what a CATCH clause sees, which takes a condition from the
    /// internal routines it covers as from its own block
    /// (`r[instr.catch.information]`).
    pub(crate) routine: bool,
}

impl Propagated {
    /// Left a level of every kind.
    pub(crate) const BOTH: Propagated = Propagated {
        level: true,
        routine: true,
    };
}

impl std::ops::BitOrAssign for Propagated {
    fn bitor_assign(&mut self, other: Propagated) {
        self.level |= other.level;
        self.routine |= other.routine;
    }
}

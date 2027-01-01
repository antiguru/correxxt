//! Running a method whose body is a procedure of a loaded shared library, and
//! the [`Host`] the boundary reaches this interpreter through.
//!
//! The call is a native-method run, and the native frame that runs it is also
//! what serves the context, which is why one frame carries both the receiver's
//! pool and the local references.

use correxxt_cast::{CastFrom, CastLossy};
use std::borrow::Cow;
use std::rc::Rc;

use correxxt_api::handles::Table;
use correxxt_api::invoke::{self, Completion, NativeCall};
use correxxt_api::layout::POINTER;
use correxxt_api::load::{CommandHandler, HeldMethod, HeldRoutine, Hook, Library};
use correxxt_api::redirect::Redirector;
use correxxt_api::values::{
    Activation, CStringPool, Class, Constants, Conversion, Failure as Refused, GuardReserve, Host,
    HostRef, Need, Numeric, Raised as Condition, TakeFor,
};
use correxxt_core::{BehaviourId, Body, Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};

use super::Resolution;
use crate::builtin::datatype::{SymbolKind, classify};
use crate::error::Raised;
use crate::guards::{CallGuard, GuardKey};
use crate::island::{InterpBaton, Islanded, Lent};
use crate::redirect::IoContext;
use crate::run::Started;
use crate::scheduler::{
    ActivityId, Asks, Posted, Recall, RecallStack, Recaller, Scheduler, StackBounds,
};
use crate::sync::Arc;
use crate::timer::Inbox;
use crate::{Failure, Interp, LibraryBinding, Loud, NativeFrame, PendingTrap};

/// The bytes a small integer or an inline string renders as, for a reader
/// that cannot allocate into the interpreter.
fn rendered(value: ObjRef) -> Option<Vec<u8>> {
    match value.decode() {
        Decoded::SmallInt(number) => Some(number.to_string().into_bytes()),
        Decoded::Text(inline) => Some(inline.to_vec()),
        _ => None,
    }
}

/// The pool name an extension's spelling addresses, a simple or a stem name,
/// or `None` for any other text: the variable lookup answers nothing for it,
/// and a write does nothing, which is all the API can see of the refusal
/// (`r[native.calls.method.names]`).
pub(crate) fn pool_variable_name(name: &[u8]) -> Option<Vec<u8>> {
    matches!(classify(name), SymbolKind::Name | SymbolKind::Stem).then(|| name.to_ascii_uppercase())
}

/// Whether `name`, a constant symbol that is no number, is an environment
/// symbol where native code names a variable
/// (`r[native.calls.variables.symbols]`): it starts with a period and is not
/// one of `.E`, `.E5` and `.5E`, a number but for the digits missing at its
/// `E`, which reads as itself.
fn is_environment_symbol(name: &[u8]) -> bool {
    let Some(rest) = name.strip_prefix(b".") else {
        return false;
    };
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    !matches!(&rest[digits..], [b'E' | b'e', exponent @ ..] if exponent.iter().all(u8::is_ascii_digit))
}

/// Whether a use of the object variable `name` takes the guard lock of the
/// running method's scope (`r[native.calls.guard.names]`): where a variable
/// can have the name, and for an environment symbol, for which there is no
/// variable.
pub(crate) fn name_takes_guard(name: &[u8]) -> bool {
    match classify(name) {
        SymbolKind::Name | SymbolKind::Stem => true,
        SymbolKind::Literal => is_environment_symbol(name),
        SymbolKind::Bad
        | SymbolKind::CompoundName
        | SymbolKind::LiteralDot
        | SymbolKind::Numeric => false,
    }
}

impl Interp {
    /// Whether a send to the guarded method `binding` runs takes the guard
    /// lock `key` only once its call first uses an object variable
    /// (`r[native.calls.guard]`): not where the method runs in Rust, whose
    /// body uses them unseen, and not where another activity holds the lock
    /// and the method declares a `CSELF`, whose conversion would wait for it
    /// before the call, with the activity pinned.
    pub(super) fn guards_on_use(&mut self, binding: &LibraryBinding, key: GuardKey) -> bool {
        let Some(entry) = binding
            .method
            .and_then(|method| binding.library.method_at(method))
        else {
            return false;
        };
        if !entry.has_entry_point() {
            return false;
        }
        let owner = self.activities.guards.owner(key);
        owner.is_none_or(|owner| owner == self.running_activity())
            || !self.declares_cself(&entry.held(), key)
    }

    /// Whether the library method `held` declares a `CSELF` argument, asked
    /// of its stub in a native frame of its own for the lock `key`.
    #[cold]
    fn declares_cself(&mut self, held: &HeldMethod, key: GuardKey) -> bool {
        use correxxt_api::values::{argument_type, code};
        let thread = self.thread_context();
        self.push_native_frame(key.object, key.scope, Some(key.object), b"", &[], None);
        let frame = self.native_token();
        let mut strings = CStringPool::new();
        let activation = Activation::new(Conversion {
            host: self.into(),
            strings: &mut strings,
        });
        activation.set_frame(frame);
        let signature = thread.enter(&activation, |contexts| {
            invoke::held_signature(held, &contexts.method())
        });
        drop(activation);
        self.pop_native_frame();
        signature.is_ok_and(|types| {
            (types.iter().skip(1)).any(|declared| argument_type(*declared) == code::CSELF)
        })
    }

    /// Runs `binding`'s procedure against `args` with `receiver` as its self,
    /// and answers what the extension returned, or `Entered` with the
    /// activity parked for the call's driver exit
    /// ([`Interp::leaves_driver`]).
    ///
    /// # Errors
    /// The condition the extension raised, whatever converting an argument or
    /// the result refuses, and [`Loud`] for a conversion this crate has not
    /// written.
    /// `guard` is what the send has of the method's guard lock, which the
    /// call's frame then has and releases where it still holds it.
    pub(super) fn run_library_method(
        &mut self,
        binding: &LibraryBinding,
        resolution: Resolution,
        receiver: ObjRef,
        name: &[u8],
        args: &[Option<ObjRef>],
        guard: CallGuard,
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        let owner = self.pool_owner(receiver)?;
        let Some(entry) = binding
            .method
            .and_then(|method| binding.library.method_at(method))
        else {
            return Err(Loud::library_procedure_gone().into());
        };
        if !entry.has_entry_point()
            && let Some(body) = crate::extensions::method_body(&binding.library, &entry.name)
        {
            return self.run_rust_method(body, owner, resolution, receiver, name, args, guard);
        }
        let held = HeldCall::Method(entry.held(), resolution.method);
        let exits = self.leaves_driver();
        self.push_native_frame(owner, resolution.scope, Some(receiver), name, args, None);
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let package = self.external_package_program(resolution.method);
        self.native_frame_mut().package = package;
        self.native_frame_mut().guard = guard;
        let Some((answered, pending)) =
            self.native_call(held, args, exits, receiver, resume_library_method)
        else {
            return Ok(Started::Entered);
        };
        self.end_library_method(answered, pending, package.is_some())
            .map(Started::Ran)
    }

    /// What a library method answers once its stub has returned `answered`,
    /// with the call's frame still pushed and pinned: its frame popped, its
    /// guard lock released where the frame still held it, and then its
    /// condition or its value.
    #[inline(always)]
    fn end_library_method(
        &mut self,
        answered: Result<Option<ObjRef>, Refused>,
        pending: Option<usize>,
        packaged: bool,
    ) -> Result<Option<ObjRef>, Failure> {
        self.root_native_answer(&answered);
        let trapped = self.call_trapped_native_condition();
        let popped = self.pop_native_frame();
        pin_leave!(self);
        self.serve_signal_now();
        self.collect_under_stress();
        self.end_call_guard(popped.guard);
        let trapped = trapped?;

        // The condition first, because it is raised in the caller's frame once
        // the call has returned and before anything is done with the value the
        // extension wrote. For example, `.MyRe~new('[')` over `RegExp_Init` is
        // error 38 at rc 218, and the extension returned zero on that path.
        if let Some(number) = pending {
            self.activity.native_reraise = true;
            return Err(condition_of(number));
        }
        self.settle_native_call(answered, popped, packaged, trapped)
    }

    /// What a call by name to library code `code` ran: the copy the lookup
    /// found, or for `.nil` the one object standing for `code`. The copy is
    /// live: the call site that kept it pins it ([`Interp::repin`]), and one
    /// just looked up is in the table the lookup read.
    pub(crate) fn found_routine_object(&self, code: usize, copy: ObjRef) -> crate::RoutineObject {
        if copy == ObjRef::NIL {
            return crate::RoutineObject::OfCode;
        }
        debug_assert!(
            self.heap.peek(copy).is_some()
                && match self.executable_sources.get(&copy) {
                    Some(crate::ExecutableRecord {
                        source: crate::ExecutableSource::Loaded { code: held },
                        ..
                    }) => *held == code,
                    // The copy of a directive's own routine.
                    Some(crate::ExecutableRecord {
                        routine: Some((program, directive)),
                        ..
                    }) => {
                        self.library_routine_code(crate::InstalledRoutine {
                            program: *program,
                            directive: *directive,
                        }) == Some(code)
                    }
                    _ => false,
                },
            "a call by name found a Routine copy that is gone or runs other code"
        );
        crate::RoutineObject::Given(copy)
    }

    /// Applies a call site's [`crate::run::Repin`]: a `Routine` copy stays
    /// rooted while any call site keeps it, and a kept `::ROUTINE`'s program is
    /// held by the package of the program owning the site, as the instruction
    /// keeps its routine for the instruction's life.
    #[inline]
    pub(crate) fn repin(&mut self, repin: crate::run::Repin) {
        if repin.pin == ObjRef::NIL && repin.unpin == ObjRef::NIL && repin.program.is_none() {
            return;
        }
        self.repin_held(repin);
    }

    /// [`Interp::repin`] for a change that pins or unpins something.
    #[cold]
    #[inline(never)]
    fn repin_held(&mut self, repin: crate::run::Repin) {
        if repin.pin != ObjRef::NIL {
            self.pin_copy(repin.pin);
        }
        if repin.unpin != ObjRef::NIL {
            self.unpin_copy(repin.unpin);
        }
        if let Some(change) = repin.program {
            if let Some(hold) = change.hold {
                self.hold_site_program(hold, true);
            }
            if let Some(hold) = change.release {
                self.hold_site_program(hold, false);
            }
        }
    }

    /// Takes (`take`) or drops one call site's hold: the holder's package
    /// traces the held program's while any of its sites holds it, an edge
    /// rather than a root, so packages whose sites keep each other's routines
    /// are collected together.
    #[cold]
    pub(crate) fn hold_site_program(&mut self, hold: crate::run::SiteHold, take: bool) {
        debug_assert!(
            take || self.site_hold_count != 0,
            "a site drops a hold no count has"
        );
        self.site_hold_count = match take {
            true => self.site_hold_count + 1,
            false => self.site_hold_count - 1,
        };
        let (Some(held), Some(package)) = (
            self.program_package(hold.program),
            self.program_package(hold.holder),
        ) else {
            return;
        };
        let Some(data) = self.package_data_mut(package) else {
            return;
        };
        if take {
            *data.site_held.entry(held).or_insert(0) += 1;
        } else if let Some(count) = data.site_held.get_mut(&held) {
            *count -= 1;
            if *count == 0 {
                data.site_held.remove(&held);
            }
        }
    }

    #[cold]
    pub(crate) fn pin_copy(&mut self, copy: ObjRef) {
        let count = self.pinned_copies.entry(copy).or_insert(0);
        *count += 1;
        if *count == 1 {
            self.roots.add_global(&pinned_copy_key(copy), copy);
        }
    }

    /// Drops the holds `chunk`'s call sites have, for a chunk being dropped
    /// while the program holding them runs.
    #[cold]
    pub(crate) fn unpin_chunk_copies(&mut self, chunk: &crate::ir::Chunk) {
        for copy in chunk.pinned_copies().collect::<Vec<_>>() {
            self.unpin_copy(copy);
        }
        for hold in chunk.site_holds().collect::<Vec<_>>() {
            self.hold_site_program(hold, false);
        }
    }

    /// Drops one call site's hold on `copy`.
    #[cold]
    pub(crate) fn unpin_copy(&mut self, copy: ObjRef) {
        let Some(count) = self.pinned_copies.get_mut(&copy) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            self.pinned_copies.remove(&copy);
            self.roots.remove_global(&pinned_copy_key(copy));
        }
    }

    /// `StackFrame~executable` for a library routine's frame that held `ran`
    /// and ran library code `code`: the object `~call` was sent to or a call by
    /// name found.
    pub(crate) fn routine_executable(
        &mut self,
        ran: crate::RoutineObject,
        code: Option<usize>,
    ) -> Option<ObjRef> {
        match ran {
            crate::RoutineObject::OfCode => code.map(|code| self.library_routine_object(code)),
            crate::RoutineObject::Given(object)
            | crate::RoutineObject::Sent {
                routine: object, ..
            } => Some(object),
        }
    }

    /// Runs the routine a [`Interp::package_routine`] slot names, as the call
    /// named `name` passed it.
    ///
    /// # Errors
    /// As [`Interp::run_library_routine`].
    pub(crate) fn run_package_routine(
        &mut self,
        slot: usize,
        name: &[u8],
        args: &[Option<ObjRef>],
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        let code = self.package_routine_code(slot);
        self.run_library_routine(
            code,
            &name.to_ascii_uppercase(),
            args,
            crate::RoutineObject::OfCode,
        )
    }

    /// Runs the library routine [`Interp::library_codes`] row `code` is
    /// against `args`, and answers what the extension returned, or `Entered`
    /// as [`Interp::run_library_method`] does.
    ///
    /// `name` is the name the traceback's built-in routine line gives, and
    /// `executable` what the routine's `StackFrame` answers.
    ///
    /// # Errors
    /// The condition the extension raised, whatever converting an argument or
    /// the result refuses, and [`Loud`] for a conversion or a routine style
    /// this crate does not implement.
    pub(crate) fn run_library_routine(
        &mut self,
        code: usize,
        name: &[u8],
        args: &[Option<ObjRef>],
        executable: crate::RoutineObject,
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        let Some((library, index)) = self.library_code_routine(code) else {
            return Err(Loud::library_procedure_gone().into());
        };
        let Some(entry) = library.routine_at(index) else {
            return Err(Loud::library_procedure_gone().into());
        };
        if !entry.has_entry_point()
            && let Some(body) = crate::extensions::routine_body(library, &entry.name)
        {
            return self.run_rust_routine(body, code, name, args, executable);
        }
        if let Some(held) = entry.held_classic() {
            return self
                .call_classic_entry(name, args, |name, arguments, queue| {
                    held.call_function(name, arguments, queue)
                })
                .map(Started::Ran);
        }
        let held = HeldCall::Routine(entry.held());
        let exits = self.leaves_driver();
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, name, args, Some(code));
        self.native_frame_mut().executable = executable;
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let program = self.library_code_program(code);
        self.native_frame_mut().package = program;
        let call = self.native_call(held, args, exits, ObjRef::NIL, resume_library_routine);
        let Some((answered, pending)) = call else {
            return Ok(Started::Entered);
        };
        self.end_library_routine(answered, pending, name, program, args)
            .map(Started::Ran)
    }

    /// [`Interp::run_library_method`] for a method of a library this crate
    /// runs in Rust: the same frame, pin and guard as a native call, around
    /// `body` in place of the stub. A body that parked its activity
    /// ([`Interp::park_rust_routine`]) answers `Entered`, its frame gone: its
    /// continuation answers the send once the activity wakes.
    #[expect(
        clippy::too_many_arguments,
        reason = "the native call's own inputs, which run_library_method passes through"
    )]
    fn run_rust_method(
        &mut self,
        body: crate::extensions::MethodBody,
        owner: ObjRef,
        resolution: Resolution,
        receiver: ObjRef,
        name: &[u8],
        args: &[Option<ObjRef>],
        guard: CallGuard,
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        self.push_native_frame(owner, resolution.scope, Some(receiver), name, args, None);
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let package = self.external_package_program(resolution.method);
        self.native_frame_mut().package = package;
        self.native_frame_mut().guard = guard;
        // A failure is held on the frame as a callback's condition is, which
        // settles the sends it ended where the call returns.
        let answered = match body(self, receiver, resolution.scope, args) {
            Ok(value) => {
                if let Some(value) = value {
                    self.roots.activity_mut().push_temp(value);
                }
                value
            }
            Err(failure) => {
                self.hold_native_condition(failure);
                None
            }
        };
        let mut popped = self.pop_native_frame();
        pin_leave!(self);
        self.serve_signal_now();
        self.collect_under_stress();
        self.end_call_guard(popped.guard);
        match popped.raise(self) {
            Some(failure) => {
                self.reraise_in_caller(&failure);
                Err(failure)
            }
            None if self.activity.native_park.is_some() => Ok(Started::Entered),
            None => Ok(Started::Ran(answered)),
        }
    }

    /// Marks `failure`, a condition a native call ended with, as re-raised in the
    /// call's caller when it is a `SYNTAX` or a thrown condition, as
    /// [`Interp::raise_held_condition`] does: its POSITION, PROGRAM, PACKAGE and
    /// report line become the caller's clause's, PROPAGATED is 1, and its
    /// traceback keeps the raising line. For example, over `RxCalcSqrt` (by name
    /// and through `::routine ... external`), `RegExp_Match` and `RegExp_Parse`:
    /// the boundary's refusal of an argument (88.921, 88.909) and a raise in the
    /// argument's MAKESTRING (40.1) alike (`lang/library_refusal_reraised.rex`,
    /// `lang/library_string_argument.rex`).
    fn reraise_in_caller(&mut self, failure: &Failure) {
        if !matches!(failure, Failure::Raised(held) if !held.travels()) {
            self.activity.native_reraise = true;
        }
    }

    /// [`Interp::run_library_routine`] for a routine of a library this crate
    /// runs in Rust, blamed as a native routine is. A body that parked its
    /// activity ([`Interp::park_rust_routine`]) answers `Entered`, its frame
    /// gone: its continuation answers the call once the activity wakes.
    fn run_rust_routine(
        &mut self,
        body: crate::extensions::RoutineBody,
        code: usize,
        name: &[u8],
        args: &[Option<ObjRef>],
        executable: crate::RoutineObject,
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, name, args, Some(code));
        self.native_frame_mut().executable = executable;
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let program = self.library_code_program(code);
        self.native_frame_mut().package = program;
        let answered = match body(self, args) {
            Ok(value) => {
                self.roots.activity_mut().push_temp(value);
                Some(value)
            }
            Err(failure) => {
                self.hold_native_condition(failure);
                None
            }
        };
        let (ran, code) = (self.native_frame().executable, self.native_frame().code);
        let mut popped = self.pop_native_frame();
        pin_leave!(self);
        self.serve_signal_now();
        self.collect_under_stress();
        match popped.raise(self) {
            None if self.activity.native_park.is_some() => Ok(Started::Entered),
            None => Ok(Started::Ran(answered)),
            Some(failure) => {
                self.reraise_in_caller(&failure);
                self.blame_native_routine(name, program, args, ran, code);
                Err(failure)
            }
        }
    }

    /// What a library routine answers once its stub has returned `answered`,
    /// as [`Interp::end_library_method`] does for a method, with the routine
    /// blamed for a failure.
    #[inline(always)]
    fn end_library_routine(
        &mut self,
        answered: Result<Option<ObjRef>, Refused>,
        pending: Option<usize>,
        name: &[u8],
        program: Option<crate::ProgramId>,
        args: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, Failure> {
        self.root_native_answer(&answered);
        let trapped = self.call_trapped_native_condition();
        let (ran, code) = (self.native_frame().executable, self.native_frame().code);
        let popped = self.pop_native_frame();
        pin_leave!(self);
        self.serve_signal_now();
        self.collect_under_stress();
        let outcome = match (pending, trapped) {
            (Some(number), _) => {
                self.activity.native_reraise = true;
                Err(condition_of(number))
            }
            (None, Err(failure)) => Err(failure),
            (None, Ok(trapped)) => {
                self.settle_native_call(answered, popped, program.is_some(), trapped)
            }
        };
        if outcome.is_err() {
            self.blame_native_routine(name, program, args, ran, code);
        }
        outcome
    }

    /// The native call `held` against `args`, its frame pushed and pinned:
    /// its answer and the condition it holds, run back to back on the baton;
    /// or, where it `exits`, `None` with the call prepared on the activity's
    /// record and the activity parked, its continuation `resume` on
    /// `receiver`, and the frame unpinned.
    #[inline(always)]
    fn native_call(
        &mut self,
        held: HeldCall,
        args: &[Option<ObjRef>],
        exits: bool,
        receiver: ObjRef,
        resume: super::NativeResume,
    ) -> Option<(Result<Option<ObjRef>, Refused>, Option<usize>)> {
        let mut strings = CStringPool::new();
        let thread = self.thread_context();
        let frame = self.native_token();
        if !exits {
            // Registered ahead of the activation, which holds the interpreter: nothing reads
            // the registration but `RexxSetHalt` from another thread.
            let _reachable = self.enter_native();
            let stress = self.stress_collect;
            let pool = self.opens_variable_pool(&held);
            // A deterministic switch mode runs every native call on the baton.
            if self.switch.is_none() {
                return Some(self.vacated_native_call(
                    &held,
                    args,
                    &thread,
                    frame,
                    (pool, stress),
                    &mut strings,
                ));
            }
            let activation = Activation::new(Conversion {
                host: self.into(),
                strings: &mut strings,
            });
            activation.set_frame(frame);
            activation.set_between_halves(stress);
            if pool {
                activation.open_variable_pool();
            }
            let answered = thread.enter(&activation, |contexts| match &held {
                HeldCall::Method(held, _) => {
                    invoke::held_method(held, &contexts.method(), &activation, args)
                }
                HeldCall::Routine(held) => {
                    invoke::held_routine(held, &contexts.call(), &activation, args)
                }
            });
            return Some((answered, activation.pending()));
        }
        let mut native = NativeCall::empty();
        let (prepared, pending) = {
            let activation = Activation::new(Conversion {
                host: self.into(),
                strings: &mut strings,
            });
            activation.set_frame(frame);
            let prepared = thread.enter(&activation, |contexts| {
                let signature = match &held {
                    HeldCall::Method(held, _) => invoke::held_signature(held, &contexts.method()),
                    HeldCall::Routine(held) => {
                        invoke::held_routine_signature(held, &contexts.call())
                    }
                };
                signature.and_then(|signature| {
                    invoke::prepare(&mut native, &signature, &activation, args)
                })
            });
            (prepared, activation.pending())
        };
        if let Err(refused) = prepared {
            return Some((Err(refused), pending));
        }
        pin_leave!(self);
        let method = match &held {
            HeldCall::Method(_, method) => Some(*method),
            HeldCall::Routine(_) => None,
        };
        self.activity.native_call = Some(Box::new(NativeInFlight {
            method,
            call: Some(Box::new(OffBaton {
                pool: self.opens_variable_pool(&held),
                held,
                native,
                strings,
            })),
            frame,
            pending,
            stage: Stage::Prepared,
            park: None,
        }));
        self.activity.native_park = Some(Box::new(super::NativePark {
            reason: crate::scheduler::ParkReason::Native,
            resume,
            receiver,
            thens: Vec::new(),
        }));
        None
    }

    /// [`Interp::native_call`]'s call `held` on the baton, in the native frame
    /// `frame` of the running activity whose thread context is `thread`, with
    /// the baton vacated while the stub runs (`r[native.threads.attach]`): a
    /// thread the stub waits for may call back meanwhile. Its signature, its
    /// arguments and its result are converted on the baton. `opens` says
    /// whether the call opens the variable pool and whether it collects
    /// between its halves.
    fn vacated_native_call(
        &mut self,
        held: &HeldCall,
        args: &[Option<ObjRef>],
        thread: &correxxt_api::ffi::ThreadContext,
        frame: u64,
        opens: (bool, bool),
        strings: &mut CStringPool,
    ) -> (Result<Option<ObjRef>, Refused>, Option<usize>) {
        let (pool, stress) = opens;
        let vacated = self.vacated(frame);
        let (answered, pending) = {
            let activation = Activation::new(Conversion {
                host: HostRef::through(&vacated),
                strings,
            });
            activation.set_frame(frame);
            activation.set_between_halves(stress);
            if pool {
                activation.open_variable_pool();
            }
            let answered = thread.enter(&activation, |contexts| {
                let mut native = NativeCall::empty();
                let signature = match held {
                    HeldCall::Method(held, _) => invoke::held_signature(held, &contexts.method()),
                    HeldCall::Routine(held) => {
                        invoke::held_routine_signature(held, &contexts.call())
                    }
                }?;
                invoke::prepare(&mut native, &signature, &activation, args)?;
                if activation.between_halves() {
                    activation.conversion().host.between_halves();
                }
                let completion = vacated.around(|| held.call(&mut native, contexts));
                if activation.between_halves() {
                    activation.conversion().host.between_halves();
                }
                invoke::finish(&activation, completion)
            });
            (answered, activation.pending())
        };
        drop(vacated);
        self.pop_vacancy(frame);
        (answered, pending)
    }

    /// Embedding root lifecycle without a Rexx activation or a library stub.
    /// Keep the explicit native base and its physical vacancy until Terminate;
    /// each root API member opens its own lexical Room.
    pub(crate) fn wait_explicit_embedding_root(
        &mut self,
        thread: &correxxt_api::ffi::ThreadContext,
    ) {
        assert!(
            self.running_activation().is_none() && self.activity.native_handles.is_empty(),
            "the embedding root begins at an empty native base"
        );
        self.push_attached_frame();
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let frame = self.native_token();
        self.note_root_call(frame);
        let root = thread.make_explicit_root(frame);
        let _reachable = self.enter_native();
        let vacated = self.vacated(frame);
        // The native base has no permanent FFI activation. Its owning
        // host's callbacks each open a Room under the baton, keeping the
        // same admission and string pool until Terminate.
        let answered = vacated.around(|| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::embedding::wait_in_root(thread.address())
                }));
                root.close();
                match waited {
                    Ok(waited) => waited,
                    Err(payload) => std::panic::resume_unwind(payload),
                }
            }))
        });
        drop(vacated);
        // Retain native-base pointer copies until the same reclamation
        // point as the old permanent FFI activation.
        root.clear();
        self.pop_vacancy(frame);
        self.end_root_call(frame);
        pin_leave!(self);
        assert!(
            self.running_activation().is_none()
                && self.activity.native_handles.len() == 1
                && self.native_token() == frame,
            "Terminate reclaims the embedding root's native base"
        );
        // A refusal is not a Rexx condition: preserve it for the host's
        // termination report even though this native base has no caller.
        correxxt_api::callbacks::Surface::clear_condition(self);
        self.pop_attached_frame();
        match answered {
            Ok(waited) => assert!(waited, "an explicit embedding root is registered"),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// The baton as the running activity's native call in the native frame
    /// `frame` vacates it, recorded ([`Interp::push_vacancy`]) until
    /// [`Interp::pop_vacancy`]. Where another activity is alive, a call that
    /// has not returned a slice after it vacated has its vacancy handed to a
    /// pool thread, which runs the other activities until it returns, so
    /// that a call that blocks does not stop them
    /// (`r[native.threads.blocking]`); a call that returns within the slice
    /// costs no thread. Where none is, the slice starts once one is
    /// ([`Interp::watch_vacancies_awaiting_others`]), as where a callback of
    /// the call starts the activity the call then waits for; until then the
    /// call costs the timer nothing. A call made by a callback that a thread
    /// lent the baton for, as one that serves a vacancy below does, is
    /// served by that thread rather than a pool thread
    /// ([`Interp::start_vacancy_server`]). A trace delivery that holds a
    /// guard has none served so ([`Interp::delivery_keeps_the_kernel`]).
    /// Otherwise, and before the slice has passed, the first thread that
    /// recalls the baton from elsewhere while it is vacated starts one
    /// ([`crate::island::wait_served`]), and a call nobody calls back from
    /// elsewhere starts none.
    ///
    /// The interpreter is reached through the answer only, until it drops:
    /// its root pointer is derived last, from this borrow.
    pub(crate) fn vacated(&mut self, frame: u64) -> Vacated {
        let watched = !self.delivery_keeps_the_kernel();
        let watch = watched.then(|| (self.timer.handle(), self.others_live()));
        let signal_watch = self
            .is_embedding_root_call(frame)
            .then(|| self.timer.handle());
        self.push_vacancy(frame);
        Vacated {
            watch,
            signal_watch,
            baton: Arc::clone(&self.baton),
            inbox: self.timer.inbox(),
            activity: self.running_activity(),
            frame,
            stack: self.stack,
            vacancy: std::cell::Cell::new(None),
            served: std::cell::Cell::new(false),
            own: crate::island::Island::of(self),
            #[cfg(debug_assertions)]
            thread: crate::baton::this_thread(),
        }
    }

    /// Whether a native call made now leaves its driver: from a resumable entry nothing pins, and where another activity
    /// is alive or a test mode asks for every exit. A lone activity's call
    /// runs on the baton, which costs a single-activity program nothing.
    pub(crate) fn leaves_driver(&self) -> bool {
        self.activity.pin_depth == 0
            && !self.activity.resuming
            && (self.switch.is_some() || self.stress_collect || self.others_live())
    }

    /// The running activity's native call, its completion drained: its
    /// record, with the call's frame pinned again and, under the collect
    /// stress mode, a collection before `finish` reads it.
    fn resume_native_call(&mut self) -> Result<(Box<NativeInFlight>, Completion), Failure> {
        let mut call =
            self.activity.native_call.take().ok_or_else(|| {
                Loud::scheduler_inconsistency("a native call resumed with no record")
            })?;
        self.end_root_call(call.frame());
        let Stage::Completed(completion) = std::mem::replace(&mut call.stage, Stage::Prepared)
        else {
            return Err(
                Loud::scheduler_inconsistency("a native call resumed before it completed").into(),
            );
        };
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        if self.stress_collect {
            self.collect_now();
        }
        Ok((call, completion))
    }

    /// `finish` for `call` as the activity that made it, and the condition
    /// it then holds.
    fn finish_native_call(
        &mut self,
        call: &NativeInFlight,
        completion: Completion,
    ) -> (Result<Option<ObjRef>, Refused>, Option<usize>) {
        let mut strings = CStringPool::new();
        let activation = Activation::new(Conversion {
            host: self.into(),
            strings: &mut strings,
        });
        activation.set_frame(call.frame);
        if let Some(number) = call.pending {
            activation.raise(number);
        }
        let answered = invoke::finish(&activation, completion);
        (answered, activation.pending())
    }

    /// Drops the running activity's native call whose wait was ended by
    /// `failure` in place of its completion: its frame popped and its guard
    /// lock released. The native may still be running, so the frame keeps
    /// what it holds for the native -- its handles' objects, kept strings and
    /// lent buffers -- until the completion is drained
    /// ([`Interp::end_abandoned_call`]).
    pub(crate) fn abandon_native_call(&mut self) {
        let Some(call) = self.activity.native_call.take() else {
            return;
        };
        self.end_root_call(call.frame());
        let popped = if call.unstarted() {
            // No native body can still use kept objects or lent buffers.
            self.pop_native_frame()
        } else {
            let token = self.native_token();
            let (popped, frame) = self.take_native_frame(false);
            self.activities.keep_abandoned(token, frame);
            popped
        };
        self.end_call_guard(popped.guard);
    }

    /// Runs `library`'s `hook` in a native frame of its own, as
    /// `Activity::run` runs a callback dispatcher, with the baton vacated
    /// while the hook runs (`r[native.loading.reentrant]`), as an external
    /// call runs: a thread the hook waits for may call into this interpreter
    /// meanwhile. A deterministic switch mode keeps the baton, as it does for
    /// every native call. `loading`, the guard of a loader's load, is
    /// dropped as soon as the hook has returned or unwound.
    ///
    /// # Errors
    /// The condition the hook raised, and [`Loud`] for an interface member it
    /// reached that this crate has not written.
    pub(crate) fn run_package_hook(
        &mut self,
        library: &Library,
        hook: Hook,
        loading: Option<crate::libraries::Loading>,
    ) -> Result<(), Failure> {
        if !library.has_hook(hook) {
            return Ok(());
        }
        // Dropped before the baton is taken back: a load waiting for this
        // loader may hold a lend above the vacancy, through a thread the
        // loader called into this interpreter for, and the baton comes back
        // only once that lend has ended (`r[native.loading.shared]`).
        let returned = move |ran| {
            drop(loading);
            ran
        };
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        pin_enter!(self, crate::pinning::PinKind::LibraryEntry);
        let mut strings = CStringPool::new();
        let thread = self.thread_context();
        let reachable = self.enter_native();
        let frame = self.native_token();
        // A loader or unloader is external code, so it runs as
        // `run_classic_handler` runs a classic handler. The vacancy's root
        // pointer is derived from this borrow of the whole interpreter, as
        // the last use of `self` until it is popped, so every callback the
        // hook makes reaches the interpreter through it.
        let (ran, pending) = if self.switch.is_none() {
            let vacated = self.vacated(frame);
            let ran = {
                let activation = Activation::new(Conversion {
                    host: HostRef::through(&vacated),
                    strings: &mut strings,
                });
                activation.set_frame(frame);
                let ran = thread.enter(&activation, |contexts| {
                    vacated.around(|| returned(invoke::hook(library, hook, contexts, &activation)))
                });
                (ran, activation.pending())
            };
            drop(vacated);
            self.pop_vacancy(frame);
            ran
        } else {
            let activation = Activation::new(Conversion {
                host: self.into(),
                strings: &mut strings,
            });
            activation.set_frame(frame);
            let ran = thread.enter(&activation, |contexts| {
                returned(invoke::hook(library, hook, contexts, &activation))
            });
            (ran, activation.pending())
        };
        drop(reachable);
        let popped = self.pop_native_frame();
        pin_leave!(self);
        if let Some(number) = pending {
            return Err(condition_of(number));
        }
        let settled = self.settle_native_call(ran.map(|()| None), popped, true, None);
        // A hook is no level of the failure's, so nothing re-raises it.
        self.activity.native_reraise = false;
        self.activity.native_reported_on_return = false;
        settled.map(|_| ())
    }

    /// Runs the registered command handler `handler` for `command`, issued to
    /// `environment`, in a native frame of its own, as `Activity::run` runs a
    /// context command-handler dispatcher.
    ///
    /// # Errors
    /// A condition a string conversion raised, and [`Loud`] for an interface
    /// member the handler reached that this crate has not written. A
    /// condition the handler raised is answered, not returned as an error.
    pub(crate) fn run_command_handler(
        &mut self,
        handler: &CommandHandler,
        environment: &[u8],
        command: &[u8],
        redirector: &Redirector,
        redirection: Option<Rc<IoContext>>,
    ) -> Result<HandledCommand, Failure> {
        let address = self.text(environment);
        self.roots.activity_mut().push_temp(address);
        let issued = self.text(command);
        self.roots.activity_mut().push_temp(issued);
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        let frame = self.native_frame_mut();
        frame.handler = true;
        frame.redirection = redirection;
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let mut strings = CStringPool::new();
        let thread = self.thread_context();
        let reachable = self.enter_native();
        let (answered, pending) = {
            let frame = self.native_token();
            let activation = Activation::new(Conversion {
                host: self.into(),
                strings: &mut strings,
            });
            activation.set_frame(frame);
            let answered = thread.enter(&activation, |contexts| {
                invoke::command(handler, contexts, &activation, address, issued, redirector)
            });
            (answered, activation.pending())
        };
        drop(reachable);
        let trapped = self.hold_trapped_write();
        let mut popped = self.pop_native_frame();
        pin_leave!(self);
        if let Some(number) = pending {
            return Err(condition_of(number));
        }
        if trapped && let Some(raised) = popped.raise(self) {
            return Err(raised);
        }
        let value = match answered {
            Ok(value) => value,
            Err(Refused::Raised) => {
                return Err(popped
                    .raise(self)
                    .expect("a host answering Raised holds the condition it raised"));
            }
            Err(refused) => return Err(self.refusal(refused, true, false)),
        };
        if let Some(value) = value {
            self.roots.activity_mut().push_temp(value);
        }
        let raised = popped.raise(self);
        // A condition that does not travel keeps its `RC` object and its
        // entries for the condition object the command raises, and the end of
        // the redirection can run code before any condition is raised.
        let kept = [popped.rc, popped.entries, popped.additional, popped.result];
        for object in kept.into_iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        Ok(HandledCommand {
            value,
            raised,
            additional: popped.additional,
            result: popped.result,
            rc: popped.rc.take(),
            entries: popped.entries.take(),
        })
    }

    /// The two steps of the interpreter's end that run extension or
    /// Rexx code: the last-chance `UNINIT`s, then the package unloaders.
    /// Answers the refusals they met.
    ///
    /// Both run on a thread context of their own, as they run on the instance
    /// created to terminate on: the running activity's context is retired
    /// ([`correxxt_api::ffi::ThreadContext::retire`]) and set aside for the
    /// length of the two steps, so the first native call or hook among them
    /// makes a new one.
    pub(crate) fn terminate(&mut self) -> Vec<Loud> {
        // A thread that attaches or calls back from now on is not served: the
        // attached activities end with the interpreter (`r[native.threads.end]`).
        // A `Halt` or `SetTrace` through the instance still reaches the
        // last-chance `UNINIT`s and the unloaders, and posts nothing once
        // they have run.
        self.timer.inbox().end();
        let running = self.activity.thread.take();
        if let Some(running) = &running {
            running.retire();
        }
        let mut refused = self.run_termination_uninits();
        refused.extend(self.run_package_unloaders());
        let terminated = std::mem::replace(&mut self.activity.thread, running);
        if terminated.is_some() {
            self.termination_thread = terminated;
        }
        self.timer.inbox().close();
        refused
    }

    /// each held library's unloader, in the order the library table walks them,
    /// each library closed straight after its own, answering the refusal that
    /// ended the walk if one did. For example, a condition raised inside an
    /// unloader ends the walk, reports nothing, leaves the exit status alone
    /// and leaves that library and every later one open. A refusal ends it too.
    ///
    /// The libraries are those of every instance of the process, and they are
    /// walked only where this interpreter is the last live instance
    /// (`r[native.loading.unload]`).
    fn run_package_unloaders(&mut self) -> Option<Loud> {
        // Held until the walk ends, however it ends, so that no instance is
        // created while an unloader runs (`r[native.loading.again]`).
        let mut unloading = self.libraries.end()?;
        // A library an unloader loads is walked after the ones before it, in
        // the same termination (`r[native.loading.unload]`).
        let refused = 'walk: loop {
            let mut batch = unloading.next();
            if batch.is_empty() {
                match unloading.finish() {
                    crate::libraries::Finish::Done => break None,
                    crate::libraries::Finish::More(more) => batch = more,
                    // A loader another thread runs through this instance may
                    // call into it, so the wait vacates the baton.
                    crate::libraries::Finish::Wait(holders) => {
                        self.wait_vacated(|| crate::libraries::await_holders(holders));
                        continue;
                    }
                }
            }
            for (_, unload) in batch {
                let library = unload.library();
                match self.run_package_hook(&library, Hook::Unloader, None) {
                    Ok(()) => {
                        // A registered handler's code may be in this library, and
                        // nothing ties the two together.
                        if library.close() {
                            self.command_handlers.clear();
                            self.environments.close_registered();
                            self.libraries.note_closed();
                        }
                    }
                    Err(Failure::Loud(loud)) => break 'walk Some(*loud),
                    Err(_) => break 'walk None,
                }
            }
        };
        self.libraries.unloaded(unloading);
        refused
    }

    /// Runs `wait`, which must not touch this interpreter, with the baton
    /// vacated (`r[native.threads.attach]`), in a native frame of its own, as
    /// an external call runs: a thread that `wait` waits for may call into
    /// this interpreter meanwhile. A deterministic switch mode keeps the
    /// baton, as it does for every native call.
    pub(crate) fn wait_vacated(&mut self, wait: impl FnOnce()) {
        self.wait_vacated_holding(&[], wait);
    }

    /// [`Interp::wait_vacated`], with the objects in `held` rooted as the
    /// arguments of the wait's native frame until it returns: objects its
    /// caller uses once `wait` has run, which the other activities' collections
    /// meanwhile must not free. Answers what `wait` answers.
    pub(crate) fn wait_vacated_holding<R>(
        &mut self,
        held: &[Option<ObjRef>],
        wait: impl FnOnce() -> R,
    ) -> R {
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", held, None);
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let answer = if self.switch.is_none() {
            let frame = self.native_token();
            let vacated = self.vacated(frame);
            let answer = vacated.around(wait);
            drop(vacated);
            self.pop_vacancy(frame);
            answer
        } else {
            wait()
        };
        let _ = self.pop_native_frame();
        pin_leave!(self);
        answer
    }

    /// What a native call answers once its frame is off the stack: the value,
    /// the condition its string conversion raised, or the boundary's own
    /// refusal. `packaged` is whether the code reports a package, which is
    /// what a refusal before the call is reported against with no line; one
    /// that reports none is reported against the caller's clause.
    ///
    /// `trapped` is the object [`Interp::call_trapped_native_condition`]
    /// built before the frame came off.
    fn settle_native_call(
        &mut self,
        answered: Result<Option<ObjRef>, Refused>,
        mut popped: Popped,
        packaged: bool,
        trapped: Option<ObjRef>,
    ) -> Result<Option<ObjRef>, Failure> {
        match answered {
            Err(Refused::Raised) => {
                let raised = popped
                    .raise(self)
                    .expect("a host answering Raised holds the condition it raised");
                // A thrown condition's ADDITIONAL object goes with it, as
                // [`Interp::raise_held_condition`] sends it.
                if popped.additional.is_some() {
                    self.activity.pending_additional = popped.additional;
                }
                self.reraise_in_caller(&raised);
                Err(raised)
            }
            Ok(value) => match popped.raise(self) {
                None => Ok(value),
                Some(raised) => self.raise_held_condition(raised, popped, value, trapped),
            },
            Err(refused) => {
                let failure = self.refusal(refused, packaged, popped.method);
                self.reraise_in_caller(&failure);
                Err(failure)
            }
        }
    }

    /// A condition a callback raised and the extension did not clear, raised
    /// once the call has returned: a `SYNTAX` or a thrown condition as the
    /// call's failure (`r[instr.throw.propagation]`); any other is offered to the caller's trap, and the call answers the
    /// condition's `RESULT` where no `SIGNAL ON` takes it, or else `returned`,
    /// what the call itself returned. As with `RAISE`, an untrapped `HALT` or
    /// `NOMETHOD` is an error. `popped` has the condition's `ADDITIONAL`,
    /// `RESULT` and `RC` objects; the `RC` object goes on only to the condition
    /// object a trap takes (`r[native.calls.condition-object]`).
    fn raise_held_condition(
        &mut self,
        mut raised: Failure,
        popped: Popped,
        returned: Option<ObjRef>,
        trapped: Option<ObjRef>,
    ) -> Result<Option<ObjRef>, Failure> {
        let Popped {
            additional,
            result,
            rc,
            entries,
            object: shared,
            ..
        } = popped;
        let answer = result.or(returned);
        let condition = match &raised {
            Failure::Raised(held) if !held.travels() => held.condition.to_string(),
            _ => {
                if additional.is_some() {
                    self.activity.pending_additional = additional;
                }
                self.activity.native_reraise = true;
                return Err(raised);
            }
        };
        if let Failure::Raised(held) = &mut raised
            && matches!(condition.as_str(), "ERROR" | "FAILURE")
        {
            held.set_rc_object(self.rc_object(rc));
        }
        let Failure::Raised(held) = &raised else {
            unreachable!("matched as a raise above")
        };
        let code = crate::ir::drive::RaisedCode::of(held);
        let keep: Vec<ObjRef> = [additional, result, rc, entries, returned, trapped]
            .into_iter()
            .flatten()
            .collect();
        // Where native code made the call through the interface, the traps
        // are of the code that called that native code.
        let trap = if self.called_by_native_code() {
            None
        } else {
            self.resolve_catch(code, &keep, |interp| {
                interp.trap_or_catch_for(condition.as_bytes(), code)
            })?
        };
        match trap {
            Some(trap) if trap.call => {
                let object = match trapped {
                    Some(object) => object,
                    None => {
                        self.activity.pending_additional = additional;
                        self.activity.pending_result = result;
                        self.activity.pending_rc = rc;
                        self.activity.pending_entries = entries;
                        self.build_condition_object(held, Some(true))?
                    }
                };
                // The handler's `RC` variable is the condition object's `RC`.
                self.activity.pending_traps.push_back(PendingTrap {
                    condition: condition.as_bytes().into(),
                    rc: held.rc.clone(),
                    description: held.description.clone(),
                    object: Some(object),
                    activation: self.activation().id,
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    signals: Vec::new(),
                    fragment_depth: self.activity.fragment_depth,
                    trace_failure: None,
                });
                Ok(answer)
            }
            Some(_) => {
                self.activity.pending_rc = rc;
                if let (Some(object), Failure::Raised(held)) = (shared, &mut raised) {
                    // The trap names its instruction in the call's own
                    // condition object and leaves the rest of it.
                    self.activity.reraised_object = Some(object);
                    held.delivery.held = true;
                    return Err(raised);
                }
                self.activity.pending_additional = additional;
                self.activity.pending_result = result;
                self.activity.pending_entries = entries;
                Err(raised)
            }
            None if condition == "HALT" => {
                self.activity.native_reported_on_return = true;
                Err(Raised::halt().into())
            }
            None if condition == "NOMETHOD" => {
                let raised = match (additional, held.description.as_deref()) {
                    (Some(receiver), Some(description)) => {
                        // The "no method name" error's substitutions are the
                        // receiver object itself and the message name.
                        let name = self.text(description);
                        self.roots.activity_mut().push_temp(name);
                        let array = correxxt_api::callbacks::Surface::new_array(
                            self,
                            &[Some(receiver), Some(name)],
                        );
                        self.roots.activity_mut().push_temp(array);
                        let receiver = self.error_name_text(receiver)?;
                        self.activity.pending_additional = Some(array);
                        Raised::no_method(&receiver, description)
                    }
                    _ => Raised::syntax(97, 5, Vec::new()),
                };
                self.activity.native_reported_on_return = true;
                Err(raised.into())
            }
            None => Ok(answer),
        }
    }

    /// Whether native code is what called the code whose frame has just come
    /// off: a native call is in progress that no Rexx code was called in since,
    /// the host's own on an instance's root included.
    fn called_by_native_code(&self) -> bool {
        let running = self.running_activation().map(|running| running.id);
        self.activity
            .native_handles
            .last()
            .is_some_and(|frame| frame.caller == running)
    }

    /// The object a `CALL ON` trap takes for the condition other than `SYNTAX`
    /// that the innermost native call holds. It is built while that call's
    /// frame still leads the stack, so that its `STACKFRAMES` and `TRACEBACK`
    /// start with the call's own frame (r[native.calls.condition.frames]).
    fn call_trapped_native_condition(&mut self) -> Result<Option<ObjRef>, Failure> {
        let Some(Failure::Raised(held)) = &self.native_frame().raised else {
            return Ok(None);
        };
        if held.travels() {
            return Ok(None);
        }
        let mut held = held.clone();
        if matches!(held.condition.as_ref(), "ERROR" | "FAILURE") {
            held.set_rc_object(self.rc_object(self.native_frame().rc));
        }
        // The trap `raise_held_condition` hands the condition to, so a CATCH
        // clause that comes first keeps the `RC` object and the entries.
        let code = crate::ir::drive::RaisedCode::of(&held);
        let trap = self.resolve_catch(code, &[], |interp| {
            interp.trap_or_catch_for(held.condition.as_bytes(), code)
        })?;
        if !trap.is_some_and(|trap| trap.call) {
            return Ok(None);
        }
        // An object the call has asked for is the one the handler gets
        // (`r[native.calls.condition-object.shared]`).
        if let Some(object) = self.native_frame().condition {
            self.call_trap_condition_object(object)?;
            return Ok(Some(object));
        }
        // The `RC` object goes to this condition object, and to no other.
        let rc = self.native_frame_mut().rc.take();
        let entries = self.native_frame_mut().entries.take();
        let frame = self.native_frame();
        (
            self.activity.pending_additional,
            self.activity.pending_result,
            self.activity.pending_rc,
            self.activity.pending_entries,
        ) = (frame.additional, frame.result, rc, entries);
        let object = self.build_trapped_native_condition_object(&held)?;
        self.roots.activity_mut().push_temp(object);
        Ok(Some(object))
    }

    /// Pushes the frame of a native call: a method's when `receiver` is
    /// given, a routine's otherwise.
    pub(crate) fn push_native_frame(
        &mut self,
        owner: ObjRef,
        scope: ObjRef,
        receiver: Option<ObjRef>,
        name: &[u8],
        args: &[Option<ObjRef>],
        code: Option<usize>,
    ) {
        // A native call pushes no activation, and through `SetObjectVariable`
        // or `SetContextVariable` it can assign a tail variable all the same.
        self.shared_key_for = None;
        let mut frame = self.activity.native_spares.pop().unwrap_or_else(|| {
            Box::new(NativeFrame {
                owner: ObjRef::NIL,
                scope: ObjRef::NIL,
                method: false,
                receiver: ObjRef::NIL,
                name: Vec::new(),
                arguments: Vec::new(),
                argument_list: None,
                locals: Table::new(&self.handle_space),
                raised: None,
                additional: None,
                result: None,
                rc: None,
                entries: None,
                condition: None,
                callee: false,
                levels: None,
                callerless: false,
                code: None,
                executable: crate::RoutineObject::OfCode,
                kept: rustc_hash::FxHashSet::default(),
                orphans: Vec::new(),
                lent: Vec::new(),
                caller: None,
                id: 0,
                package: None,
                guard: CallGuard::Free,
                lends: 0,
                base: false,
                handler: false,
                redirection: None,
                trapped: None,
                temps_floor: 0,
            })
        });
        frame.owner = owner;
        frame.scope = scope;
        frame.method = receiver.is_some();
        frame.receiver = receiver.unwrap_or(ObjRef::NIL);
        frame.code = code;
        frame.executable = crate::RoutineObject::OfCode;
        frame.caller = self.running_activation().map(|activation| activation.id);
        // A native routine a `CallRoutine` call runs has no calling
        // activation, though it runs above the one the call was made from.
        frame.callerless = frame.caller.is_none_or(|id| self.below_api_base(id));
        frame.id = self.next_native_id();
        frame.package = None;
        frame.guard = CallGuard::Free;
        frame.lends = self.activities.lends_made();
        frame.base = false;
        frame.handler = false;
        frame.redirection = None;
        frame.trapped = None;
        frame.temps_floor = self.roots.activity().temps_len();
        frame.name.extend_from_slice(name);
        frame.arguments.extend_from_slice(args);
        self.activity.native_handles.push(frame);
    }

    /// Roots the object a native call answered as a temporary, which its
    /// frame's `locals` may have been alone in rooting.
    fn root_native_answer(&mut self, answered: &Result<Option<ObjRef>, Refused>) {
        if let Ok(Some(object)) = answered {
            self.roots.activity_mut().push_temp(*object);
        }
    }

    /// Under the collect stress mode, a collection once a native call's frame
    /// has popped, while its answer is rooted only as a temporary.
    fn collect_under_stress(&mut self) {
        if self.stress_collect {
            self.collect_now();
        }
    }

    /// Pops the innermost native frame, answering the condition it holds and
    /// whether it was a method's, and keeps its cleared buffers for the next
    /// call to refill. The held condition's objects stay rooted as temps.
    fn pop_native_frame(&mut self) -> Popped {
        let (answer, mut frame) = self.take_native_frame(true);
        self.end_native_frame(&mut frame);
        self.activity.native_spares.push(frame);
        // A request the call made of this interpreter -- `RexxSetHalt` naming the thread it
        // runs on -- is served at the end of the clause that made the call, where the clause
        // boundary takes it, rather than when the countdown next runs out.
        if self.timer.requests().pending(crate::timer::BOUNDARY) {
            self.timer.requests().clear(crate::timer::BOUNDARY);
            self.boundary_posts = Some(self.activation_depth());
            self.clause_exits = true;
        }
        answer
    }

    /// Pushes the base native frame of an attached activity, the running one,
    /// which has no Rexx caller: the frame every callback through its thread
    /// context runs in, holding the references they make and the condition
    /// one leaves (`r[native.threads.attach]`).
    pub(crate) fn push_attached_frame(&mut self) {
        self.push_native_frame(ObjRef::NIL, ObjRef::NIL, None, b"", &[], None);
        self.native_frame_mut().base = true;
    }

    /// Pops [`Interp::push_attached_frame`]'s frame off the running activity,
    /// releasing what it holds.
    pub(crate) fn pop_attached_frame(&mut self) {
        if let Some(mut frame) = self.activity.native_handles.pop() {
            self.end_native_frame(&mut frame);
        }
    }

    /// Releases what the native frame of an abandoned call, named by the
    /// frame token `token`, holds, once that call's completion is drained.
    pub(crate) fn end_abandoned_call(&mut self, token: u64) {
        if let Some(mut frame) = self.activities.take_abandoned(token) {
            self.end_native_frame(&mut frame);
        }
    }

    /// Pops the innermost native frame and takes its held condition out of
    /// it, leaving the rest held. `raising` is false for a call that drops its
    /// condition unraised, whose levels and thrown objects then go to no
    /// other condition.
    fn take_native_frame(&mut self, raising: bool) -> (Popped, Box<crate::NativeFrame>) {
        self.sync_api_changes();
        let mut frame = self
            .activity
            .native_handles
            .pop()
            .expect("the frame pushed for this call is still the innermost");
        // A condition `RAISE`d with no Rexx caller stops here.
        if std::mem::take(&mut frame.callee) || !raising {
            frame.raised = None;
            frame.additional = None;
            frame.result = None;
            frame.rc = None;
            frame.entries = None;
            frame.condition = None;
        }
        let answer = Popped {
            raised: frame.raised.take(),
            method: frame.method,
            guard: std::mem::take(&mut frame.guard),
            additional: frame.additional.take(),
            result: frame.result.take(),
            rc: frame.rc.take(),
            entries: frame.entries.take(),
            object: frame.condition.take(),
        };
        // The levels of a condition the call raises again go back on the
        // activity for its report; a cleared one's are forgotten.
        if let Some(levels) = frame.levels.take()
            && answer.raised.is_some()
        {
            self.restore_failure_levels(levels);
        }
        for object in [
            answer.additional,
            answer.result,
            answer.rc,
            answer.entries,
            answer.object,
        ]
        .into_iter()
        .flatten()
        {
            self.roots.activity_mut().push_temp(object);
        }
        (answer, frame)
    }

    /// Clears `frame` for reuse, ending its hold on its kept strings and lent
    /// buffers.
    fn end_native_frame(&mut self, frame: &mut crate::NativeFrame) {
        frame.name.clear();
        frame.arguments.clear();
        frame.argument_list = None;
        frame.locals.clear();
        // A drain walks every bucket of a table that once held a kept string, empty or not.
        if !frame.kept.is_empty() {
            for object in frame.kept.drain() {
                self.release_kept(object);
            }
        }
        frame.orphans.clear();
        for buffer in frame.lent.drain(..) {
            if let Some(state) = self.buffer_mut(buffer) {
                state.bytes.release();
            }
        }
    }

    /// Drops the kept copy of every handle-carried value no call in flight
    /// and no global reference holds, as a collection does. These copies
    /// grow without the heap growing, so a run of calls that allocates
    /// nothing would otherwise never meet a collection; this runs whenever
    /// their number passes twice what the last pass left, and 4096.
    pub(crate) fn drop_loose_kept_strings(&mut self) {
        let (holders, globals) = (&self.kept_holders, &self.global_references);
        self.kept_strings.retain(|object, _| {
            matches!(object.decode(), correxxt_core::Decoded::Heap { .. })
                || holders.contains_key(object)
                || globals.holds(*object)
        });
        self.kept_carried = self
            .kept_strings
            .keys()
            .filter(|object| !matches!(object.decode(), correxxt_core::Decoded::Heap { .. }))
            .count();
        self.kept_carried_limit = (self.kept_carried * 2).max(4096);
    }

    /// One native call's end for a handle-carried value's kept copy, which
    /// the next collection may then drop.
    fn release_kept(&mut self, object: ObjRef) {
        let std::collections::hash_map::Entry::Occupied(mut holders) =
            self.kept_holders.entry(object)
        else {
            return;
        };
        *holders.get_mut() -= 1;
        if *holders.get() == 0 {
            holders.remove();
        }
    }

    /// What the boundary's own refusal reports.
    fn refusal(&mut self, refused: Refused, packaged: bool, method: bool) -> Failure {
        let mut raised = match refused {
            Refused::MissingArgument { position } => Raised::missing_native_argument(position),
            Refused::NoStringValue { position } => {
                Raised::native_argument_needs_a_string_value(position)
            }
            // `found` is the argument's name, which is not its string
            // conversion: an array is `found "an Array".` for 88.921 and 88.905
            // where its string conversion joins its items. `NotLogical` below is
            // the exception: its `found` is the string the conversion answered,
            // `found "1\n2"` for that same array.
            Refused::InvalidDouble { position, argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_a_double(position, &found)
            }
            Refused::NotPositive { position, argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_positive(position, &found)
            }
            Refused::NotNonnegative { position, argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_nonnegative(position, &found)
            }
            Refused::OutOfRange {
                position,
                min,
                max,
                argument,
            } => {
                let found = self.native_found(argument);
                Raised::native_argument_outside_range(position, min, max, &found)
            }
            Refused::NotLogical { found } => {
                let found = self.native_found(found);
                Raised::native_argument_not_logical(&found)
            }
            Refused::NotArray { argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_an_array(&found)
            }
            Refused::NotInstance { position, class } => {
                Raised::native_argument_not_an_instance(position, class.id())
            }
            Refused::NotPointerString { position, argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_a_pointer(position, &found)
            }
            Refused::NoStem { position, argument } => {
                let found = self.native_found(argument);
                Raised::native_argument_not_a_stem(method, position, &found)
            }
            Refused::TooManyArguments { expected } => Raised::too_many_external_arguments(expected),
            Refused::Signature | Refused::ResultSignature => {
                let number = refused
                    .error_number(method)
                    .expect("a signature refusal carries its number");
                Raised::incorrect_native_signature(number, refused == Refused::Signature)
            }
            Refused::ClassicStyle => return Loud::classic_style_routine().into(),
            Refused::UnfilledSlot { entry } => return Loud::unfilled_slot(entry).into(),
            // A handle naming no live object stays refused: a kept handle
            // whose object was collected, or an address no handle encodes,
            // is a use the API does not define (Deviation 95).
            Refused::StaleHandle => return Loud::stale_handle().into(),
            Refused::Raised => return Loud::conversion_raised().into(),
        };
        if !packaged {
            raised.delivery.lineless = false;
        }
        raised.into()
    }
}

/// What a registered command handler left once its frame is off the stack:
/// the object it returned and the condition it raised, each rooted as a temp.
pub(crate) struct HandledCommand {
    pub(crate) value: Option<ObjRef>,
    pub(crate) raised: Option<Failure>,
    pub(crate) additional: Option<ObjRef>,
    pub(crate) result: Option<ObjRef>,
    /// The `RC` object of a condition the handler raised from a condition
    /// object, held as [`Popped`] holds it.
    pub(crate) rc: Option<ObjRef>,
    /// That condition object's other entries, held as [`Popped`] holds them.
    pub(crate) entries: Option<ObjRef>,
}

/// What [`Interp::pop_native_frame`] answers.
struct Popped {
    raised: Option<Failure>,
    method: bool,
    /// What the frame still had of its method's guard lock.
    guard: CallGuard,
    additional: Option<ObjRef>,
    result: Option<ObjRef>,
    /// The `RC` object the held condition was given, which goes on to a
    /// condition object only where one is built for that condition
    /// ([`Popped::raise`], [`Interp::raise_held_condition`]).
    rc: Option<ObjRef>,
    /// The held condition's other entries
    /// ([`crate::activity::Activity::pending_entries`]), which go where its
    /// `RC` object goes.
    entries: Option<ObjRef>,
    /// The held condition's object, where the call asked for it: the
    /// condition goes on with that object and the entries it has now
    /// (`r[native.calls.condition-object.shared]`).
    object: Option<ObjRef>,
}

impl Popped {
    /// The held condition, for the caller to raise. A `SYNTAX` or thrown
    /// condition hands its `RC` object and its other entries to the
    /// condition object built where it is taken
    /// (`r[native.calls.throw.names]`,
    /// `r[native.calls.condition-object.entries]`); any other keeps them
    /// here, for [`Interp::raise_held_condition`] to hand on only where a
    /// trap takes the condition. A condition left untrapped, or dropped as an
    /// abandoned call drops it, leaves its object to no other condition
    /// (`r[native.calls.condition-object]`).
    fn raise(&mut self, interp: &mut Interp) -> Option<Failure> {
        let mut raised = self.raised.take();
        if let (Some(Failure::Raised(held)), Some(object)) = (&mut raised, self.object) {
            self.take_from_object(interp, held, object);
        }
        if let Some(Failure::Raised(held)) = &raised
            && held.travels()
        {
            let activity = &mut interp.activity;
            if let Some(rc) = self.rc.take() {
                activity.pending_rc = Some(rc);
            }
            if let Some(entries) = self.entries.take() {
                activity.pending_entries = Some(entries);
                // An untrapped `SYNTAX` or thrown condition is reported with
                // the Directory's `TRACEBACK` where it kept its lists
                // (`r[native.calls.condition-object.frames]`).
                if interp.supplied_condition_frames(entries).is_some() {
                    interp.activity.traceback_object = Some(entries);
                }
            }
        }
        raised
    }

    /// Has the condition `held` go on with `object`, its condition object
    /// that the call has asked for and may have changed. A `SYNTAX` or thrown
    /// condition is raised again with it; of any other, what a trap and an
    /// untrapped condition's default action read is taken from it here.
    #[cold]
    fn take_from_object(&mut self, interp: &mut Interp, held: &mut Raised, object: ObjRef) {
        if held.travels() {
            // A put on the interpreter's own Directory raises nothing.
            if held.condition == "SYNTAX" && interp.restate_syntax(object, held).is_err() {
                return;
            }
            interp.activity.reraised_object = Some(object);
            self.additional = None;
            self.rc = None;
            if let Some(entries) = self.entries.take()
                && interp.supplied_condition_frames(entries).is_some()
            {
                interp.activity.traceback_object = Some(entries);
            }
            return;
        }
        let mut entry = |name: &[u8]| {
            let item = interp.condition_entry_held(object, name);
            if let Some(item) = item {
                interp.roots.activity_mut().push_temp(item);
            }
            item
        };
        self.additional = entry(b"ADDITIONAL");
        self.result = entry(b"RESULT");
        self.rc = entry(b"RC");
        let description = entry(b"DESCRIPTION");
        self.entries = Some(object);
        held.rc = self.rc.map(|rc| interp.unsent_string_value_text(rc));
        held.description = description.map(|text| interp.unsent_string_value_text(text));
    }
}

/// A native call that leaves its driver, on its activity's record from
/// `prepare` until `finish`.
pub(crate) struct NativeInFlight {
    /// What the call reads and writes, taken by the thread that runs it.
    call: Option<Box<OffBaton>>,
    /// The call's native frame, as [`Interp::native_token`] names it.
    frame: u64,
    /// The condition a host without a surface recorded during the call.
    pending: Option<usize>,
    stage: Stage,
    /// The activity's park while the call runs, so that a park recorded by
    /// Rexx code a callback runs is told apart from it.
    park: Option<Box<super::NativePark>>,
    /// The method the call runs, kept while [`NativeInFlight::call`] is
    /// away on the thread that runs it: a release must not let it go
    /// (`r[class.methods.running]`). `None` for a routine.
    method: Option<super::MethodId>,
}

/// The part of a native call its run off the baton takes.
pub(crate) struct OffBaton {
    held: HeldCall,
    native: NativeCall,
    /// The call's C strings, which its descriptors point into.
    strings: CStringPool,
    /// Whether `RexxVariablePool` reaches the call's caller's variables.
    pool: bool,
}

/// The row a [`NativeInFlight`] calls.
enum HeldCall {
    /// A method's row, with the resolved method a failure blames.
    Method(HeldMethod, super::MethodId),
    Routine(HeldRoutine),
}

/// Where a [`NativeInFlight`] has got to.
enum Stage {
    /// Prepared, its driver not yet exited.
    Prepared,
    /// Worker creation failed before the native body started.
    SpawnFailed(Failure),
    /// Left its driver; its completion not yet drained.
    Left,
    Completed(Completion),
}

impl NativeInFlight {
    /// The method the call runs; `None` for a routine.
    pub(crate) fn method(&self) -> Option<super::MethodId> {
        self.method
    }

    /// Records failed worker creation before the call leaves its driver.
    pub(crate) fn spawn_failed(&mut self, failure: Failure) {
        debug_assert!(self.awaits_exit());
        self.stage = Stage::SpawnFailed(failure);
    }

    /// Takes the failure for the original parked continuation to handle.
    pub(crate) fn take_spawn_failure(&mut self) -> Option<Failure> {
        if !matches!(self.stage, Stage::SpawnFailed(_)) {
            return None;
        }
        let Stage::SpawnFailed(failure) = std::mem::replace(&mut self.stage, Stage::Prepared)
        else {
            unreachable!()
        };
        Some(failure)
    }

    /// Whether no native body has run or can still access the frame.
    fn unstarted(&self) -> bool {
        matches!(self.stage, Stage::Prepared | Stage::SpawnFailed(_))
    }

    /// Whether the call has left its driver and its completion is not yet
    /// drained.
    pub(crate) fn left(&self) -> bool {
        matches!(self.stage, Stage::Left)
    }

    /// Whether the call waits for its driver exit.
    pub(crate) fn awaits_exit(&self) -> bool {
        matches!(self.stage, Stage::Prepared)
    }

    /// The call's native frame, as [`Interp::native_token`] names it.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// Readies the call to leave its driver, keeping `park`, the
    /// activity's, for the call's length, and answers what the call reads
    /// and writes, its frame, and the condition recorded so far.
    pub(crate) fn leave(
        &mut self,
        park: Option<Box<super::NativePark>>,
    ) -> (Box<OffBaton>, u64, Option<usize>) {
        self.park = park;
        self.stage = Stage::Left;
        let call = self
            .call
            .take()
            .expect("a prepared call holds what it runs");
        (call, self.frame, self.pending)
    }

    /// Takes back what [`NativeInFlight::leave`] answered once the call has
    /// run, with the condition a host without a surface recorded during it,
    /// and answers the activity's park.
    pub(crate) fn back(
        &mut self,
        call: Box<OffBaton>,
        pending: Option<usize>,
    ) -> Option<Box<super::NativePark>> {
        self.call = Some(call);
        self.pending = pending;
        self.park.take()
    }

    /// The activity's park, kept here while the call runs on a pool thread,
    /// for a failure that ends it first.
    pub(crate) fn take_park(&mut self) -> Option<Box<super::NativePark>> {
        self.park.take()
    }

    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        if let Some(park) = &self.park {
            park.object_roots(out);
        }
    }

    /// Records the call's drained completion.
    pub(crate) fn complete(&mut self, completion: Completion) {
        self.stage = Stage::Completed(completion);
    }
}

/// A library method's continuation once its call has completed: `finish`,
/// then its end and its blame, as [`Interp::run_other`] blames.
fn resume_library_method(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let (mut call, completion) = interp.resume_native_call()?;
    let frame = interp.native_frame();
    let (scope, name, args, packaged) = (
        frame.scope,
        frame.name.clone(),
        frame.arguments.clone(),
        frame.package.is_some(),
    );
    let (answered, pending) = interp.finish_native_call(&call, completion);
    let Some(HeldCall::Method(_, method)) = call.call.take().map(|call| call.held) else {
        return Err(Loud::scheduler_inconsistency("a method resumed from a routine's call").into());
    };
    drop(call);
    let outcome = interp.end_library_method(answered, pending, packaged);
    if outcome.is_err() {
        let scope_name = interp.scope_id(scope);
        let reraised = std::mem::take(&mut interp.activity.native_reraise);
        interp.blame_external_method(&name, &scope_name, method, receiver, &args, reraised);
    }
    outcome
}

/// A library routine's continuation once its call has completed, as
/// [`resume_library_method`] is a method's.
fn resume_library_routine(
    interp: &mut Interp,
    _receiver: ObjRef,
) -> Result<Option<ObjRef>, Failure> {
    let (call, completion) = interp.resume_native_call()?;
    let frame = interp.native_frame();
    let (name, args, code) = (frame.name.clone(), frame.arguments.clone(), frame.code);
    let program = code.and_then(|code| interp.library_code_program(code));
    let (answered, pending) = interp.finish_native_call(&call, completion);
    drop(call);
    interp.end_library_routine(answered, pending, &name, program, &args)
}

impl OffBaton {
    /// Runs the call on the thread holding `baton`, which keeps it: a thread
    /// may hold it by a lend, which only a give-back ends. `host` is reached
    /// through a [`HostRef::guarded`], as the native frame `frame` holding the
    /// condition `pending`; the completion goes to `post`. Answers the
    /// condition then held.
    pub(crate) fn run(
        &mut self,
        frame: u64,
        pending: Option<usize>,
        host: &mut Interp,
        baton: &InterpBaton,
        thread: &correxxt_api::ffi::ThreadContext,
        post: impl FnOnce(Completion),
    ) -> Option<usize> {
        let _reachable = host.enter_native();
        let OffBaton {
            held,
            native,
            strings,
            pool,
        } = self;
        let activation = Activation::new(Conversion {
            host: HostRef::guarded(host, baton),
            strings,
        });
        activation.set_frame(frame);
        if let Some(number) = pending {
            activation.raise(number);
        }
        if *pool {
            activation.open_variable_pool();
        }
        thread.enter(&activation, |contexts| post(held.call(native, contexts)));
        activation.pending()
    }
}

impl HeldCall {
    /// Calls the row's stub with `native`'s descriptors.
    fn call(
        &self,
        native: &mut NativeCall,
        contexts: &mut correxxt_api::ffi::Contexts<'_, '_>,
    ) -> Completion {
        match self {
            HeldCall::Method(held, _) => invoke::call_held_method(native, held, &contexts.method()),
            HeldCall::Routine(held) => invoke::call_held_routine(native, held, &contexts.call()),
        }
    }
}

/// A native call a pool thread runs: the baton's holder
/// lends it the baton to enter the call, and it recalls the baton for each
/// callback and for the call's end, so that each runs as the call's activity.
pub(crate) struct PooledCall {
    work: Islanded<(Box<OffBaton>, correxxt_api::ffi::ThreadContext)>,
    frame: u64,
    pending: Option<usize>,
    activity: ActivityId,
    baton: Arc<InterpBaton>,
}

impl PooledCall {
    /// The call `call` in the native frame `frame` holding the condition
    /// `pending`, with `thread` as `activity`'s thread context.
    pub(crate) fn new(
        call: Box<OffBaton>,
        thread: correxxt_api::ffi::ThreadContext,
        frame: u64,
        pending: Option<usize>,
        activity: ActivityId,
        baton: &Arc<InterpBaton>,
    ) -> PooledCall {
        PooledCall {
            work: Islanded::new((call, thread), baton),
            frame,
            pending,
            activity,
            baton: Arc::clone(baton),
        }
    }

    /// On the pool thread: enters the call under the lend the holder makes,
    /// gives the baton back, calls the stub, and once it returns recalls the
    /// baton to leave the call, put its parts back on the activity's record
    /// and post its completion. A stub that panics recalls it to unwind.
    pub(crate) fn run(self, posts: &Inbox<Posted>, bound: Option<std::time::Duration>) {
        let probe = 0u8;
        let recalling = Recalling {
            baton: &self.baton,
            inbox: posts,
            activity: self.activity,
            frame: self.frame,
            base: (&raw const probe).addr(),
        };
        let mut entered = Lent::wait(&self.baton);
        let _reachable = entered.interp().enter_native_of(self.activity);
        let (mut call, thread) = self.work.take(&self.baton);
        let (completion, mut ended, pending, blocked) = {
            let OffBaton {
                held,
                native,
                strings,
                pool,
            } = &mut *call;
            let activation = Activation::new(Conversion {
                host: HostRef::through(&recalling),
                strings,
            });
            activation.set_frame(self.frame);
            if let Some(number) = self.pending {
                activation.raise(number);
            }
            if *pool {
                activation.open_variable_pool();
            }
            let (completion, ended, blocked) = thread.enter(&activation, |contexts| {
                drop(entered);
                let watch = bound.map(crate::sim::native_watch::Watch::start);
                let completion = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    held.call(native, contexts)
                }));
                let blocked = watch.is_some_and(crate::sim::native_watch::Watch::finish);
                let ended = recalling.recall(Asks::End);
                match completion {
                    Ok(completion) => (completion, ended, blocked),
                    // Unwound under the lend: the call's state drops on the
                    // baton.
                    Err(payload) => std::panic::resume_unwind(payload),
                }
            });
            (completion, ended, activation.pending(), blocked)
        };
        let interp = ended.interp();
        if blocked {
            interp.sim_mark_blocked_native();
        }
        #[cfg(test)]
        if let Some(path) = &interp.panic_at_call_end {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(path)
                .expect("the test's file");
            writeln!(file, "end").expect("a line written");
            panic!("a call's end panicked under a lend");
        }
        if let Some(record) = interp
            .activity
            .native_call
            .as_mut()
            .filter(|record| record.frame == self.frame)
        {
            interp.activity.native_park = record.back(call, pending);
        }
        drop(thread);
        Interp::post_completion(posts, self.activity, self.frame, completion);
    }
}

/// The baton as a pool thread running a native call reaches it: a thread
/// that does not hold it recalls it from the holder, which lends it with the
/// call's activity running.
struct Recalling<'p> {
    baton: &'p InterpBaton,
    inbox: &'p Inbox<Posted>,
    activity: ActivityId,
    frame: u64,
    base: usize,
}

impl<'p> Recalling<'p> {
    /// Recalls the baton for `asks` and waits until it is lent.
    fn recall(&self, asks: Asks) -> Lent<'p> {
        self.inbox.post(Posted::Recall(Recall {
            by: Recaller::Call {
                activity: self.activity,
                frame: self.frame,
            },
            thread: crate::baton::this_thread(),
            stack: RecallStack::Pool(self.base),
            asks,
        }));
        crate::island::wait_served(self.baton, false).expect("a wait that is never closed")
    }
}

/// The baton as a native call made on it reaches it while it runs with the
/// baton vacated ([`Interp::vacated`]): the call's own thread takes the
/// vacancy back for a callback where nobody holds it, as a kernel lock is
/// taken, and recalls the baton from the thread serving the vacancy where one
/// does, as a pool thread recalls it for a callback of its call.
pub(crate) struct Vacated {
    /// Where the vacancy is to be watched, the timer entry that hands it to a
    /// pool thread once the call has run a slice
    /// ([`crate::island::serve_late`]), and whether another activity was
    /// alive as the call began: where none was, the watch starts once one is.
    watch: Option<(crate::timer::TimerHandle, bool)>,
    /// A root waiting in the host must serve a signal even while it is idle.
    signal_watch: Option<crate::timer::TimerHandle>,
    baton: Arc<InterpBaton>,
    inbox: Arc<Inbox<Posted>>,
    activity: ActivityId,
    frame: u64,
    /// The calling thread's stack bounds, for Rexx code a callback runs
    /// under the serving thread's lend.
    stack: StackBounds,
    /// The vacancy's number while the stub runs, and `None` outside
    /// [`Vacated::around`], where the calling thread holds the baton: it held
    /// it to make this, and `around` takes it back before it returns.
    vacancy: std::cell::Cell<Option<u64>>,
    /// Whether another thread served the last recall, rather than this thread
    /// taking its vacancy back.
    served: std::cell::Cell<bool>,
    /// The interpreter's root pointer, derived from the calling thread's own
    /// borrow, which reaches it until this drops.
    own: crate::island::Island,
    /// The calling thread, the only one that finds this outside
    /// [`Vacated::around`]. Another thread reaches the activation whose host
    /// this is through a callback on the call's context
    /// (`r[native.threads.context.deviation.19]`), which takes the baton
    /// before it asks, and the calling thread holds the baton outside
    /// `around`, so that callback finds this inside it.
    #[cfg(debug_assertions)]
    thread: std::thread::ThreadId,
}

impl Vacated {
    /// Whether the calling thread holds the baton without asking it: outside
    /// [`Vacated::around`] it does, which is where a call converts its
    /// arguments and its result, so those callbacks skip the baton's own
    /// check.
    fn held_outside_around(&self) -> bool {
        let outside = self.vacancy.get().is_none();
        #[cfg(debug_assertions)]
        debug_assert!(
            !outside || crate::baton::this_thread() == self.thread,
            "a vacated call's baton reached from another thread outside `around`"
        );
        outside
    }

    /// Whether the calling thread holds the baton, asking the baton only
    /// inside [`Vacated::around`].
    fn holds(&self) -> bool {
        if self.held_outside_around() {
            return true;
        }
        #[cfg(test)]
        VACATED_ASKS.with(|asks| asks.set(asks.get() + 1));
        self.baton.held_here()
    }

    /// Runs `call`, which touches nothing of the interpreter's but through
    /// callbacks, with the baton vacated, and takes it back: directly where
    /// it is free, else once the thread it was handed to has seen the call
    /// return and given it back.
    pub(crate) fn around<R>(&self, call: impl FnOnce() -> R) -> R {
        let vacancy = match self.watch {
            Some((timer, true)) => {
                let vacancy = self.baton.vacate(self.own);
                timer.watch(Arc::clone(&self.baton), vacancy);
                vacancy
            }
            Some((_, false)) => self.baton.vacate_awaiting(self.own, true),
            None => self.baton.vacate(self.own),
        };
        self.vacancy.set(Some(vacancy));
        if let Some(timer) = self.signal_watch {
            timer.watch_signal(Arc::clone(&self.baton), vacancy);
        }
        let answer = call();
        if !self.baton.reclaim_free(vacancy) {
            self.inbox.post(Posted::Returned {
                activity: self.activity,
                frame: self.frame,
            });
            // A turn comes only once the call's return has been filed: the
            // vacancy stays the base of its server's strand, which ends it.
            let _ = self.baton.await_return(vacancy);
        }
        self.vacancy.set(None);
        answer
    }
}

impl correxxt_api::values::Baton for Vacated {
    fn take_unless_held(&self) -> bool {
        self.take_for_need(Need::Run)
    }

    fn take_for_need(&self, need: Need) -> bool {
        if self.holds() {
            return false;
        }
        // A thread that claimed the vacancy may find no pool thread to hand it
        // to and free it again, at once or once the callback it runs in it
        // has returned. Only a thread that serves the vacancy, or
        // holds a lend above it, serves a recall, so the recall is posted only
        // then, and this thread, whose call the vacancy is, never claims it.
        // Where the claimer has lent the baton on and a vacancy made above
        // that lend is free, this thread claims that one and runs the callback
        // in it: its maker may be waiting at native level for this callback.
        let recall = || Recall {
            by: Recaller::Call {
                activity: self.activity,
                frame: self.frame,
            },
            thread: crate::baton::this_thread(),
            stack: RecallStack::Measured(self.stack),
            asks: need.into(),
        };
        self.served.set(true);
        if let Some(vacancy) = self.vacancy.get() {
            match self.baton.take_vacancy(vacancy) {
                crate::baton::Took::Back => {
                    self.served.set(false);
                    return true;
                }
                crate::baton::Took::Above(island) => {
                    std::mem::forget(crate::island::serve_above(&self.baton, island, recall()));
                    return true;
                }
                // The claimer's callback may wait at native level for this
                // one, so the strand in force serves it; but where its call
                // returns first and the claimer frees the vacancy, nothing
                // may hold the baton to serve it, so this thread takes the
                // vacancy back and its recall with it (#1795).
                crate::baton::Took::Recall => {
                    self.inbox.post(Posted::Recall(recall()));
                    #[cfg(test)]
                    if let Some(path) = RECALL_POSTED.with(|path| path.borrow().clone()) {
                        std::fs::write(path, b"x").expect("the test's file is writable");
                    }
                    match self.baton.await_lend_or_back(vacancy) {
                        crate::baton::Recalled::Lent(_) => {}
                        crate::baton::Recalled::Back => crate::island::withdraw_recall(self.own),
                        crate::baton::Recalled::Above(island) => {
                            crate::island::withdraw_recall(island);
                            std::mem::forget(crate::island::serve_above(
                                &self.baton,
                                island,
                                recall(),
                            ));
                        }
                    }
                    return true;
                }
                crate::baton::Took::Served => {}
            }
        }
        self.inbox.post(Posted::Recall(recall()));
        std::mem::forget(crate::island::Lent::wait(&self.baton));
        true
    }

    fn was_served(&self) -> bool {
        self.served.get()
    }

    fn release(&self) {
        self.baton.give_back_or_free();
    }

    fn held_here(&self) -> bool {
        self.holds()
    }

    /// The host lent with a lend above the vacancy, a serving thread's for a
    /// callback, else the calling thread's own.
    fn host(&self) -> Option<std::ptr::NonNull<dyn correxxt_api::values::Host>> {
        let lent = (self.vacancy.get()).and_then(|vacancy| self.baton.lent_above(vacancy));
        Some(lent.unwrap_or(self.own).host())
    }
}

/// The baton as a thread running no native call of the interpreter's
/// reaches it: it recalls the baton as a pool thread
/// does, and the holder serves it at its next drain.
pub(crate) struct Requester {
    baton: Arc<InterpBaton>,
    inbox: Arc<Inbox<Posted>>,
}

impl Requester {
    pub(crate) fn new(baton: &Arc<InterpBaton>, inbox: Arc<Inbox<Posted>>) -> Requester {
        Requester {
            baton: Arc::clone(baton),
            inbox,
        }
    }
}

impl correxxt_api::values::Baton for Requester {
    fn take_unless_held(&self) -> bool {
        if self.baton.held_here() {
            return false;
        }
        #[cfg(test)]
        self.baton.count_take();
        self.inbox.post(self.recall(0));
        std::mem::forget(
            crate::island::wait_served(&self.baton, false).expect("a wait that is never closed"),
        );
        true
    }

    /// Refused where the interpreter has terminated: the inbox is closed, so
    /// nothing is posted, or it closed before the recall was served, so the
    /// baton lent for it is given straight back, or the interpreter was
    /// dropped with the recall unserved, so nothing will lend the baton
    /// (`r[native.threads.end]`).
    fn take_for(&self, context: usize) -> TakeFor {
        if self.baton.held_here() {
            return TakeFor::Held;
        }
        #[cfg(test)]
        self.baton.count_take();
        if !self.inbox.post_unless_closed(self.recall(context)) {
            return TakeFor::Refused;
        }
        let Some(lent) = crate::island::wait_served(&self.baton, true) else {
            return TakeFor::Refused;
        };
        // The holder ends the inbox, and it lends nothing while it does, so
        // this reads what it was when the lend was made.
        if self.inbox.is_ending() {
            drop(lent);
            return TakeFor::Refused;
        }
        std::mem::forget(lent);
        TakeFor::Taken
    }

    fn ended(&self) -> bool {
        self.inbox.is_closed()
    }

    fn ending(&self) -> bool {
        self.inbox.is_ending()
    }

    fn release(&self) {
        self.baton.give_back();
    }

    fn held_here(&self) -> bool {
        self.baton.held_here()
    }

    fn host(&self) -> Option<std::ptr::NonNull<dyn correxxt_api::values::Host>> {
        self.baton.lent().map(crate::island::Island::host)
    }

    /// In the simulation mode, where the callback's timing is real, noting
    /// it for the baton's holder to refuse at its next clause boundary.
    fn refuses_foreign(&self) -> bool {
        let requests = self.inbox.requests();
        if !requests.pending(crate::timer::SIM) {
            return false;
        }
        requests.set(crate::timer::FOREIGN);
        true
    }

    /// In the simulation mode, where the attach's timing is real, noting it
    /// for the baton's holder to refuse at its next clause boundary.
    fn refuses_attach(&self) -> bool {
        let requests = self.inbox.requests();
        if !requests.pending(crate::timer::SIM) {
            return false;
        }
        requests.set(crate::timer::ATTACH);
        true
    }

    fn post_halt(&self) {
        self.inbox.post_halt();
    }

    fn post_trace(&self, on: bool) {
        self.inbox.post_trace_all(on);
    }

    /// Recalls the baton as a callback does, with the running activity left
    /// as it is, and ends the attached activity under the lend.
    fn detach_activity(&self, context: usize) -> bool {
        self.lend_here()
            .is_some_and(|mut lent| lent.interp().detach_activity(context))
    }
}

impl Requester {
    /// The recall a callback through the context at `context` posts, `0`
    /// for one that leaves the running activity as it is. A thread attached
    /// to an embedding instance runs Rexx code on its own stack, as far as
    /// the part of it below a quarter's reserve.
    fn recall(&self, context: usize) -> Posted {
        let stack = correxxt_api::ffi::attached_stack();
        Posted::Recall(Recall {
            by: Recaller::Context(context),
            thread: crate::baton::this_thread(),
            stack: stack.map_or(RecallStack::Unknown, |(top, size)| {
                RecallStack::Measured(StackBounds::host(top, size))
            }),
            asks: Asks::Run,
        })
    }

    /// The baton, recalled from its holder and lent to this thread with the
    /// running activity left as it is, until the answer drops. `None` where
    /// this thread holds it already, or the interpreter has terminated, so
    /// nothing would lend it.
    fn lend_here(&self) -> Option<Lent<'_>> {
        if self.baton.held_here() {
            return None;
        }
        let posted = self.inbox.post_unless_closed(Posted::Recall(Recall {
            by: Recaller::Context(0),
            thread: crate::baton::this_thread(),
            stack: RecallStack::Unknown,
            asks: Asks::Run,
        }));
        if !posted {
            return None;
        }
        // Posted just before the interpreter closed its inbox, and dropped
        // with it unserved: nothing lends the baton.
        crate::island::wait_served(&self.baton, true)
    }
}

impl correxxt_api::values::Baton for Recalling<'_> {
    fn take_unless_held(&self) -> bool {
        self.take_for_need(Need::Run)
    }

    fn take_for_need(&self, need: Need) -> bool {
        if self.baton.held_here() {
            return false;
        }
        #[cfg(test)]
        self.baton.count_take();
        std::mem::forget(self.recall(need.into()));
        true
    }

    fn release(&self) {
        self.baton.give_back();
    }

    fn held_here(&self) -> bool {
        self.baton.held_here()
    }

    fn host(&self) -> Option<std::ptr::NonNull<dyn correxxt_api::values::Host>> {
        self.baton.lent().map(crate::island::Island::host)
    }
}

#[cfg(test)]
thread_local! {
    /// How many times a callback took the baton of an interpreter this
    /// thread ran.
    static CALLBACK_TAKES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// How many times a vacated native call this thread made asked its
    /// baton whether this thread holds it ([`Vacated::holds`]).
    static VACATED_ASKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// A file a vacated native call of this thread's writes once it has
    /// posted a recall for a vacancy that its strand does not hold in force
    /// ([`set_recall_posted`]).
    static RECALL_POSTED: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Has a vacated native call of this thread's write `path` once it has
/// posted such a recall, for a test to order what follows after it.
#[cfg(test)]
pub(crate) fn set_recall_posted(path: std::path::PathBuf) {
    RECALL_POSTED.with(|posted| *posted.borrow_mut() = Some(path));
}

/// [`RECALL_POSTED`]'s file, for the interpreters this thread makes.
#[cfg(test)]
pub(crate) fn recall_posted() -> Option<std::path::PathBuf> {
    RECALL_POSTED.with(|posted| posted.borrow().clone())
}

/// [`VACATED_ASKS`]'s count.
#[cfg(test)]
pub(crate) fn vacated_asks() -> u64 {
    VACATED_ASKS.with(std::cell::Cell::get)
}

/// [`CALLBACK_TAKES`]'s count.
#[cfg(test)]
pub(crate) fn callback_takes() -> u64 {
    CALLBACK_TAKES.with(std::cell::Cell::get)
}

/// Adds `takes` to [`CALLBACK_TAKES`].
#[cfg(test)]
pub(crate) fn note_callback_takes(takes: u64) {
    CALLBACK_TAKES.with(|counted| counted.set(counted.get() + takes));
}

impl correxxt_api::values::Baton for InterpBaton {
    fn take_unless_held(&self) -> bool {
        let took = crate::baton::Baton::take_unless_held(self);
        #[cfg(test)]
        if took {
            self.count_take();
        }
        took
    }

    fn release(&self) {
        crate::baton::Baton::release(self);
    }

    fn held_here(&self) -> bool {
        crate::baton::Baton::held_here(self)
    }
}

/// Whether `object` is one the heap has not swept.
fn lives(heap: &correxxt_core::Heap, object: ObjRef) -> bool {
    !matches!(object.decode(), correxxt_core::Decoded::Heap { .. }) || heap.peek(object).is_some()
}

/// The condition an extension raised, whose number is the major and the minor
/// packed as `major * 1000 + minor`.
fn condition_of(number: usize) -> Failure {
    let major = u16::try_from(number / 1000).unwrap_or(u16::MAX);
    let minor = u16::try_from(number % 1000).unwrap_or(0);
    Raised::syntax_named(major, minor, Vec::new()).into()
}

impl Host for Interp {
    fn is_method(&self) -> bool {
        self.activity
            .native_handles
            .last()
            .is_some_and(|frame| frame.method)
    }

    fn string_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Condition> {
        match self.blamed_string_conversion(object) {
            Ok(converted) => {
                if let Some(text) = converted {
                    self.roots.activity_mut().push_temp(text);
                }
                Ok(converted)
            }
            Err(failure) => Err(self.hold_native_condition(failure)),
        }
    }

    fn string_bytes(&self, object: ObjRef) -> Option<Cow<'_, [u8]>> {
        if let Some(bytes) = rendered(object) {
            return Some(Cow::Owned(bytes));
        }
        match &self.heap.get(object)?.body {
            Body::Text { bytes, .. } => Some(Cow::Borrowed(bytes.as_slice())),
            // Rendered as `num_rendering` renders it, without the cache, which
            // a shared borrow cannot fill.
            Body::Num {
                value,
                created_digits,
                created_form,
                text,
            } => Some(match text {
                Some(text) => Cow::Borrowed(text.as_slice()),
                None => Cow::Owned(
                    value
                        .format_form(u64::from(*created_digits), *created_form)
                        .into_bytes(),
                ),
            }),
            _ => None,
        }
    }

    fn cself(&mut self) -> Result<Option<POINTER>, Condition> {
        if let GuardReserve::Refused = self.reserve_call_guard(Some(b"CSELF"), false) {
            return Err(Condition);
        }
        let frame = self.native_frame();
        let (receiver, scope) = (frame.receiver, frame.scope);
        // the receiver's, from the running method's scope upwards.
        Ok(correxxt_api::callbacks::Surface::object_cself(
            self,
            receiver,
            Some(scope),
        ))
    }

    fn reserve_guard(&mut self, variable: Option<&[u8]>, gives_back: bool) -> GuardReserve {
        self.reserve_call_guard(variable, gives_back)
    }

    fn constants(&mut self) -> Constants<ObjRef> {
        constant_objects()
    }

    fn set_object_variable(&mut self, name: &[u8], value: Option<ObjRef>) {
        if self.activity.native_handles.is_empty() {
            return;
        }
        let Some(name) = pool_variable_name(name) else {
            return;
        };
        let frame = self.native_frame();
        let (owner, scope) = (frame.owner, frame.scope);
        let stem = crate::run::shape_of(&name) == crate::run::NameShape::Stem;
        match value {
            // `st. = value`'s rule: a stem is shared, anything else becomes a
            // fresh stem's default.
            Some(value) if stem => {
                let value = self.stem_assignment_value(&name, value);
                self.set_pool_variable(owner, scope, &name, value);
            }
            Some(value) => self.set_pool_variable(owner, scope, &name, value),
            // A stem variable always has a value, so a drop leaves a fresh
            // one.
            None if stem => {
                let fresh = self.empty_stem(&name);
                self.set_pool_variable(owner, scope, &name, fresh);
            }
            None => self.clear_pool_variable(owner, scope, &name),
        }
    }

    fn drop_object_variable(&mut self, name: &[u8]) {
        self.set_object_variable(name, None);
    }

    fn whole_number(&mut self, value: i64) -> ObjRef {
        match ObjRef::small_int(value) {
            Some(object) => object,
            None => self.new_string(value.to_string().as_bytes()),
        }
    }

    fn new_pointer(&mut self, value: POINTER) -> ObjRef {
        let class = self.object_model().held.pointer;
        let behaviour = self.classes().instance_view(class);
        let body = Body::pointer(class, behaviour, value);
        let object = self.alloc_with(BehaviourId::OBJECT, body);
        self.roots.activity_mut().push_temp(object);
        object
    }

    fn numeric(&self) -> Numeric {
        numeric_of(&self.activation().settings)
    }

    fn double_value(&mut self, object: ObjRef) -> Result<Option<f64>, Condition> {
        if let Decoded::SmallInt(number) = object.decode() {
            // The oracle converts a whole number in the same way.
            return Ok(Some(f64::cast_lossy(number)));
        }
        let text = self.native_string_conversion(object)?;
        let bytes = self.to_text(text);
        if let Some(number) = Number::parse_bytes(&bytes) {
            return Ok(Some(double_of(&number)));
        }
        Ok(match &bytes[..] {
            b"nan" => Some(f64::NAN),
            b"+infinity" => Some(f64::INFINITY),
            b"-infinity" => Some(f64::NEG_INFINITY),
            _ => None,
        })
    }

    fn signed_integer(
        &mut self,
        object: ObjRef,
        min: i64,
        max: i64,
    ) -> Result<Option<i64>, Condition> {
        let value = match object.decode() {
            Decoded::SmallInt(number) => Some(number),
            _ => {
                let text = self.native_string_conversion(object)?;
                let bytes = self.to_text(text);
                Number::parse_bytes(&bytes).and_then(|number| number.int64_value(DIGITS64))
            }
        };
        Ok(value.filter(|number| (min..=max).contains(number)))
    }

    fn unsigned_integer(&mut self, object: ObjRef, max: u64) -> Result<Option<u64>, Condition> {
        let value = match object.decode() {
            Decoded::SmallInt(number) => u64::try_from(number).ok(),
            _ => {
                let text = self.native_string_conversion(object)?;
                let bytes = self.to_text(text);
                Number::parse_bytes(&bytes).and_then(|number| number.unsigned_int64_value(DIGITS64))
            }
        };
        Ok(value.filter(|number| *number <= max))
    }

    fn logical(&mut self, object: ObjRef) -> Result<Result<bool, ObjRef>, Condition> {
        if let Decoded::SmallInt(number) = object.decode() {
            return Ok(match number {
                0 => Ok(false),
                1 => Ok(true),
                _ => Err(object),
            });
        }
        let text = match self.required_string_value(object) {
            Ok(text) => {
                self.roots.activity_mut().push_temp(text);
                text
            }
            Err(failure) => return Err(self.hold_native_condition(failure)),
        };
        // A string is its own string value, so the only failure is its not
        // being logical, which the boundary reports with `text`.
        Ok(self.truth(text, Raised::not_logical).map_err(|_| text))
    }

    fn array_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Condition> {
        let converted = if self.array_slots_of(object).is_some() {
            Some(object)
        } else {
            match self.request_array_value(object) {
                Ok(converted) => converted,
                Err(failure) => return Err(self.hold_native_condition(failure)),
            }
        };
        let Some(array) = converted else {
            return Ok(None);
        };
        self.roots.activity_mut().push_temp(array);
        // An array with a dimension list of any length but one.
        Ok(match self.array_body(array) {
            Some((_, dimensions)) if dimensions.is_none_or(|shape| shape.len() == 1) => Some(array),
            _ => None,
        })
    }

    fn is_stem(&self, object: ObjRef) -> bool {
        matches!(
            self.heap.get(object).map(|found| &found.body),
            Some(Body::Stem { .. })
        )
    }

    fn context_stem(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Condition> {
        if self.native_callerless() {
            return Ok(None);
        }
        let text = self.native_string_conversion(object)?;
        let name = self.to_text(text).into_owned();
        Ok(self.context_stem_named(&name))
    }

    fn is_instance_of(&mut self, object: ObjRef, class: Class) -> bool {
        if class == Class::Class {
            return self.is_class_object(object);
        }
        let (Some(held), Some(wanted)) =
            (self.class_of_value(object), self.native_class(class.id()))
        else {
            return false;
        };
        self.classes().is_a(held, wanted)
    }

    fn pointer_value(&self, object: ObjRef) -> Option<POINTER> {
        match &self.heap.get(object)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => state.pointer(),
            _ => None,
        }
    }

    fn string_value_text(&mut self, object: ObjRef) -> Vec<u8> {
        match Interp::string_value_text(self, object) {
            Ok(text) => text,
            Err(failure) => {
                if !self.activity.native_handles.is_empty() {
                    self.hold_native_condition(failure);
                }
                self.unsent_string_value_text(object)
            }
        }
    }

    fn receiver(&mut self) -> ObjRef {
        self.native_frame().receiver
    }

    fn scope(&mut self) -> ObjRef {
        self.native_frame().scope
    }

    fn super_scope(&mut self) -> ObjRef {
        let frame = self.native_frame();
        let (receiver, scope) = (frame.receiver, frame.scope);
        self.super_scope_of(receiver, scope).unwrap_or(ObjRef::NIL)
    }

    fn arguments(&mut self) -> ObjRef {
        let frame = self.native_frame();
        if let Some(list) = frame.argument_list {
            return list;
        }
        let slots = frame.arguments.clone();
        let list = self.alloc_charged(
            BehaviourId::ARRAY,
            Body::Array {
                dimensions: None,
                slots: slots.into(),
            },
        );
        self.activity
            .native_handles
            .last_mut()
            .expect("a native activation is running")
            .argument_list = Some(list);
        list
    }

    fn message_name(&mut self) -> Vec<u8> {
        self.native_frame().name.clone()
    }

    fn unsigned_number(&mut self, value: u64) -> ObjRef {
        let object = match i64::try_from(value).ok().and_then(ObjRef::small_int) {
            Some(object) => object,
            None => self.text(value.to_string().as_bytes()),
        };
        self.roots.activity_mut().push_temp(object);
        object
    }

    fn new_string(&mut self, bytes: &[u8]) -> ObjRef {
        let object = self.text(bytes);
        self.roots.activity_mut().push_temp(object);
        object
    }

    fn double_object(&mut self, value: f64, precision: usize) -> ObjRef {
        let object = self.text(&double_text(value, precision));
        self.roots.activity_mut().push_temp(object);
        object
    }

    fn locals(&mut self) -> &mut Table {
        &mut self
            .activity
            .native_handles
            .last_mut()
            .expect("a native activation is running")
            .locals
    }

    fn resolve(&mut self, handle: correxxt_api::layout::RexxObjectPtr) -> Option<ObjRef> {
        let heap = &self.heap;
        self.activity
            .native_handles
            .last()
            .expect("a native activation is running")
            .locals
            .resolve_live(handle, |object| lives(heap, object))
            .or_else(|| {
                self.global_references
                    .resolve_live(handle, |object| lives(heap, object))
            })
            .or_else(|| {
                let object = *self.borrowed_native_handles.get(&handle.addr())?;
                lives(heap, object).then_some(object)
            })
            .or_else(|| {
                // A handle a call made, kept by the extension past it: a
                // heap object's names it while it lives, if this interpreter
                // lent it (never one of another instance's that only shares
                // its bits with an object here nothing native was handed); a
                // carried value's is that value.
                let object = self.handle_space.decode(handle)?;
                match object.decode() {
                    correxxt_core::Decoded::Heap { .. } => {
                        heap.peek(object)?.lent().then_some(object)
                    }
                    _ => Some(object),
                }
            })
    }

    fn register_local(&mut self, object: ObjRef) -> correxxt_api::layout::RexxObjectPtr {
        let frame = self
            .activity
            .native_handles
            .last_mut()
            .expect("a native activation is running");
        let handle = frame.locals.register(object);
        let floor = frame.temps_floor;
        // An extension may keep the handle past this call, as ooRexx's
        // pointers allow while the object lives: it resolves from any later
        // call on this interpreter until a collection frees the object.
        let lent = self
            .heap
            .peek_mut(object)
            .map(correxxt_core::Object::mark_lent);
        // On a 32-bit target a handle the address cannot carry is a number,
        // which the interpreter holds for later calls as it holds any
        // borrowed handle's, until a collection finds the object gone.
        #[cfg(not(target_pointer_width = "64"))]
        if lent.is_some() && handle.addr() & 1 == 0 {
            self.borrow_native_handle(object);
        }
        #[cfg(target_pointer_width = "64")]
        let _ = lent;
        self.roots.activity_mut().pop_temp_above(floor, object);
        handle
    }

    fn release_local(&mut self, handle: correxxt_api::layout::RexxObjectPtr) {
        let heap = &self.heap;
        let frame = self
            .activity
            .native_handles
            .last_mut()
            .expect("a native activation is running");
        let released = frame.locals.resolve(handle);
        frame.locals.release(handle, |object| lives(heap, object));
        // A collection drops the kept copy of an object it frees, and the object is free to go once
        // its last local reference is, so the copy moves to the call (`StringData`'s contract).
        if !frame.base
            && let Some(object) = released
            && matches!(object.decode(), correxxt_core::Decoded::Heap { .. })
            && !frame.locals.holds(object)
            && let Some(copy) = self.kept_strings.remove(&object)
        {
            frame.orphans.push(copy);
        }
    }

    fn mark_temporaries(&mut self) -> usize {
        self.roots.activity().temps_len()
    }

    fn release_temporaries(&mut self, mark: usize) {
        self.roots.activity_mut().truncate_temps(mark);
    }

    fn surface(&mut self) -> Option<&mut dyn correxxt_api::callbacks::Surface> {
        Some(self)
    }

    fn kept_c_string(
        &mut self,
        object: ObjRef,
        bytes: &[u8],
    ) -> Option<correxxt_api::layout::CSTRING> {
        if !matches!(object.decode(), correxxt_core::Decoded::Heap { .. }) {
            let frame = self.activity.native_handles.last_mut()?;
            if frame.kept.insert(object) {
                *self.kept_holders.entry(object).or_default() += 1;
            }
            if !self.kept_strings.contains_key(&object) {
                self.kept_carried += 1;
                if self.kept_carried > self.kept_carried_limit {
                    self.drop_loose_kept_strings();
                }
            }
        }
        let kept = self
            .kept_strings
            .entry(object)
            .or_insert_with(|| terminated(bytes));
        Some(kept.as_ptr().cast())
    }

    fn kept_name(&mut self, name: &[u8]) -> Option<correxxt_api::layout::CSTRING> {
        let kept = self
            .kept_names
            .entry(name.into())
            .or_insert_with(|| terminated(name));
        Some(kept.as_ptr().cast())
    }

    fn between_halves(&mut self) {
        if self.stress_collect {
            self.collect_now();
        }
    }

    fn runs_frame(&self, frame: u64) -> bool {
        self.runs_native_frame(frame)
    }
}

impl Interp {
    /// Keeps `object`'s handle resolving across callbacks without rooting it,
    /// holding the handle's number until a collection finds the object gone.
    pub(crate) fn borrow_native_handle(&mut self, object: ObjRef) {
        let held = self.handle_space.peek(object);
        if held.is_some_and(|address| self.borrowed_native_handles.contains_key(&address)) {
            return;
        }
        let address = self.handle_space.hold(object);
        self.borrowed_native_handles.insert(address, object);
    }

    /// A native refusal's `found` insert: the object's name, which
    /// for an instance sends `OBJECTNAME` and so runs a class's own
    /// `defaultName`, and which falls back to the default name where that send
    /// raises, as message substitution does.
    pub(crate) fn native_found(&mut self, object: ObjRef) -> Vec<u8> {
        let sends = match self.heap.get(object).map(|held| &held.body) {
            // A state that renders its own name answers without a
            // send, which is the arm `Interp::to_text` takes for one; every
            // other instance is sent `OBJECTNAME`.
            Some(Body::Instance {
                native: Some(state),
                ..
            }) => !state.renders_its_own_string_value(),
            Some(Body::Instance { .. }) => true,
            _ => false,
        };
        if sends {
            let caller = self.caller();
            if let Ok(Some(answered)) =
                self.send_message(object, super::OBJECTNAME, None, &[], caller)
            {
                self.roots.activity_mut().push_temp(answered);
                return self.unsent_string_value_text(answered);
            }
        }
        self.unsent_string_value_text(object)
    }

    /// The string request for a native argument, holding a raised condition on
    /// the running native frame as [`Host::string_value`] does.
    fn native_string_conversion(&mut self, object: ObjRef) -> Result<ObjRef, Condition> {
        match self.required_string_value(object) {
            Ok(text) => {
                self.roots.activity_mut().push_temp(text);
                Ok(text)
            }
            Err(failure) => Err(self.hold_native_condition(failure)),
        }
    }

    /// Holds `failure` on the running native frame for the call to raise once
    /// the boundary has answered [`Refused::Raised`].
    pub(crate) fn hold_native_condition(&mut self, failure: Failure) -> Condition {
        crate::scheduler::drop_ended_halts(&mut self.activity);
        let refused = match &failure {
            Failure::Raised(raised) => self.settle_failed_sends(raised).err(),
            _ => None,
        };
        let failure = refused.unwrap_or(failure);
        // A thrown condition carries its ADDITIONAL object to the native
        // call, as a raised one carries it in its condition object.
        let thrown = matches!(&failure, Failure::Raised(raised) if raised.delivery.marks.thrown());
        let additional = match thrown {
            true => self.activity.pending_additional.take(),
            false => None,
        };
        // A refusal in a message an attached thread sent has no call whose
        // return would end the program with it, so the program's end reports
        // it, as it does another activity's (`r[native.threads.attach]`).
        if let Failure::Loud(loud) = &failure
            && self.activity.attached
            && self.activity.native_handles.len() == 1
        {
            self.keep_late_failure(Failure::Loud(loud.clone()));
        }
        let mut levels = self.take_failure_levels();
        // The thrown condition's own description and RC objects go with it,
        // so a call that clears it leaves nothing for the next condition. The
        // entries a raised SYNTAX keeps from its condition object stay on the
        // frame, where `GetConditionInfo` reads them, and go when the call
        // clears the condition (`r[native.calls.condition-object.entries]`).
        let mut entries = None;
        if thrown {
            levels.hold_thrown_objects([
                self.activity.pending_description.take(),
                self.activity.pending_rc.take(),
                self.activity.pending_entries.take(),
            ]);
        } else {
            entries = self.activity.pending_entries.take();
        }
        let frame = self
            .activity
            .native_handles
            .last_mut()
            .expect("a native activation is running");
        frame.raised = Some(failure);
        frame.additional = additional;
        frame.result = None;
        frame.condition = None;
        frame.rc = None;
        frame.entries = entries;
        frame.callee = false;
        frame.levels = Some(levels);
        Condition
    }

    /// Holds `failure`, which a source or a target of the running command
    /// handler's redirection raised, and answers whether a trap of the code that
    /// sent the command takes it.
    ///
    /// The handler can't be left from here, so it runs on, sees the condition as
    /// one it holds, and can clear it or raise another. The trap takes this one
    /// all the same.
    pub(crate) fn hold_redirected(&mut self, failure: Failure) -> bool {
        let trapped = matches!(&failure, Failure::Raised(raised) if !raised.travels());
        self.hold_native_condition(failure);
        if trapped {
            let frame = self.native_frame_mut();
            frame.trapped = match (&frame.raised, &frame.levels) {
                (Some(Failure::Raised(raised)), Some(levels)) => {
                    Some(Box::new(crate::TrappedLine {
                        raised: raised.clone(),
                        entries: frame.entries,
                        levels: levels.clone(),
                    }))
                }
                _ => None,
            };
        }
        trapped
    }

    /// Holds the running command handler's [`TrappedLine`](crate::TrappedLine), if it has one, in
    /// place of any condition the handler holds, and answers whether it had one.
    fn hold_trapped_write(&mut self) -> bool {
        let frame = self.native_frame_mut();
        let Some(trapped) = frame.trapped.take() else {
            return false;
        };
        frame.raised = Some(Failure::Raised(trapped.raised));
        frame.additional = None;
        frame.result = None;
        frame.rc = None;
        frame.entries = trapped.entries;
        frame.condition = None;
        frame.callee = false;
        frame.levels = Some(trapped.levels);
        true
    }

    /// Holds `raised`, whose condition object is `object`, for the native
    /// call that made the `CallRoutine` or `CallProgram` call in progress:
    /// Rexx code that call ran `RAISE`d it with no Rexx caller to offer it
    /// to. The call's `CheckCondition` and `GetConditionInfo` see it, and it
    /// is not raised again when the call returns.
    pub(crate) fn hold_callee_condition(&mut self, raised: Raised, object: ObjRef) {
        let row = self
            .activity
            .api_bases
            .last()
            .expect("a CallRoutine call is in progress")
            .native;
        let frame = &mut self.activity.native_handles[row];
        frame.raised = Some(raised.into());
        frame.additional = None;
        frame.result = None;
        frame.condition = Some(object);
        frame.callee = true;
        frame.levels = None;
    }

    /// Whether the running native call has no calling activation, as a native
    /// routine a `CallRoutine` call runs has none: its caller's variables do
    /// not exist, and the context accessors answer nothing. A Rust library,
    /// which reaches the surface with no native frame, has the running
    /// activation for its caller.
    pub(crate) fn native_callerless(&self) -> bool {
        self.activity
            .native_handles
            .last()
            .is_some_and(|frame| frame.callerless)
    }

    /// Whether `held`'s call reaches its caller's variables through
    /// `RexxVariablePool`: a routine's that has a calling activation.
    fn opens_variable_pool(&self, held: &HeldCall) -> bool {
        matches!(held, HeldCall::Routine(_)) && !self.native_callerless()
    }

    /// [`Interp::native_frame`], mutably.
    ///
    /// # Panics
    /// As [`Interp::native_frame`].
    pub(crate) fn native_frame_mut(&mut self) -> &mut NativeFrame {
        self.activity
            .native_handles
            .last_mut()
            .expect("a native activation is running")
    }

    /// The running native activation's name for correxxt-api: its row in
    /// [`Activity::native_handles`] above its number, so no two live frames
    /// share one.
    ///
    /// # Panics
    /// As [`Interp::native_frame`].
    ///
    /// [`Activity::native_handles`]: crate::activity::Activity::native_handles
    pub(crate) fn native_token(&self) -> u64 {
        let row = self.activity.native_handles.len() - 1;
        u64::cast_from(row) << 32 | u64::from(self.activity.native_handles[row].id)
    }

    /// The running native activation.
    ///
    /// # Panics
    /// If no native activation is running, which is the only time the host is
    /// asked.
    pub(crate) fn native_frame(&self) -> &NativeFrame {
        self.activity
            .native_handles
            .last()
            .expect("a native activation is running")
    }
}

/// The `NUMERIC` settings a call context reports for an activation's
/// `settings`.
pub(super) fn numeric_of(settings: &correxxt_num::Settings) -> Numeric {
    Numeric {
        digits: usize::try_from(settings.digits()).unwrap_or(usize::MAX),
        fuzz: usize::try_from(settings.fuzz()).unwrap_or(usize::MAX),
        engineering: settings.form() == correxxt_num::Form::Engineering,
    }
}

/// A Rexx number as the C `double` `strtod` reads from its digits.
///
/// Rendered at as many digits as the number has, which keeps every digit.
/// `Number::format` takes the exponential form where the plain one would
/// pad the integer part with zeros or put more zeros after the point than
/// there are digits, so the text stays within about twice the digits.
pub(super) fn double_of(number: &Number) -> f64 {
    let written = double_literal(number);
    written
        .parse()
        .unwrap_or_else(|_| unreachable!("a formatted Rexx number is a float literal: {written}"))
}

/// The float literal [`double_of`] reads.
fn double_literal(number: &Number) -> String {
    let digits = u64::try_from(number.digit_count()).unwrap_or(u64::MAX);
    number.format(digits)
}

/// The number that a double makes at a precision, as its string
/// value: `%.*g` at two digits past the precision, capped at sixteen, then
/// rounded to the precision and formatted at it.
pub(crate) fn double_text(value: f64, precision: usize) -> Vec<u8> {
    if value.is_nan() {
        return b"nan".to_vec();
    }
    if value == f64::INFINITY {
        return b"+infinity".to_vec();
    }
    if value == f64::NEG_INFINITY {
        return b"-infinity".to_vec();
    }
    if precision == 0 {
        return no_digit_text(value);
    }
    let printed = percent_g(value, precision.min(16) + 2);
    let digits = u64::try_from(precision).unwrap_or(u64::MAX);
    Number::parse(&printed)
        .unwrap_or_else(|| unreachable!("%g prints a Rexx number: {printed}"))
        .into_round(digits)
        .format(digits)
        .into_bytes()
}

/// A new number at precision 0: truncation keeps no digit and moves only the
/// exponent, rounding adds one to it where the first digit dropped is 5 or
/// more, and the digitless number renders so: the sign alone at
/// exponent 0, else `0` with any exponent past the first place.
fn no_digit_text(value: f64) -> Vec<u8> {
    if value == 0.0 {
        return b"0".to_vec();
    }
    let printed = percent_g(value, 2);
    let (sign, body) = match printed.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", printed.as_str()),
    };
    let (mantissa, scale) = match body.split_once('e') {
        Some((mantissa, scale)) => (
            mantissa,
            scale
                .parse::<i64>()
                .unwrap_or_else(|_| unreachable!("%g prints a decimal exponent: {printed}")),
        ),
        None => (body, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    let width = |text: &str| i64::try_from(text.len()).unwrap_or(i64::MAX);
    let mut exponent = scale - width(fraction) + width(digits);
    if digits
        .as_bytes()
        .first()
        .is_some_and(|first| *first >= b'5')
    {
        exponent += 1;
    }
    if exponent == 0 {
        return sign.as_bytes().to_vec();
    }
    let shown = exponent - 1;
    let mut out = format!("{sign}0");
    if shown != 0 {
        let direction = if shown > 0 { '+' } else { '-' };
        out.push_str(&format!("E{direction}{}", shown.unsigned_abs()));
    }
    out.into_bytes()
}

/// C's `%.*g` with `significant` digits: the style `%e` would take where its
/// exponent is below -4 or not below `significant`, the style `%f` takes
/// otherwise, and in either no trailing zero after the point.
fn percent_g(value: f64, significant: usize) -> String {
    let scientific = format!("{:.*e}", significant - 1, value);
    let (mantissa, exponent) = scientific
        .split_once('e')
        .unwrap_or_else(|| unreachable!("{{:e}} prints an exponent: {scientific}"));
    let exponent: i64 = exponent
        .parse()
        .unwrap_or_else(|_| unreachable!("{{:e}} prints a decimal exponent: {scientific}"));
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let width = i64::try_from(significant).unwrap_or(i64::MAX);
    if exponent < -4 || exponent >= width {
        let kept = digits.trim_end_matches('0');
        let kept = if kept.is_empty() { "0" } else { kept };
        let (first, rest) = kept.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        return format!("{sign}{first}{point}{rest}e{exponent}");
    }
    if exponent >= 0 {
        let (whole, fraction) = digits.split_at(usize::try_from(exponent + 1).unwrap_or(0));
        let fraction = fraction.trim_end_matches('0');
        if fraction.is_empty() {
            return format!("{sign}{whole}");
        }
        return format!("{sign}{whole}.{fraction}");
    }
    let zeros = "0".repeat(usize::try_from(-exponent - 1).unwrap_or(0));
    format!("{sign}0.{zeros}{}", digits.trim_end_matches('0'))
}

mod pool;
mod surface;
#[cfg(test)]
mod tests;

/// `bytes` with a NUL after them.
fn terminated(bytes: &[u8]) -> Box<[u8]> {
    let mut owned = Vec::with_capacity(bytes.len() + 1);
    owned.extend_from_slice(bytes);
    owned.push(0);
    owned.into_boxed_slice()
}

/// The [`correxxt_core::RootSet::add_global`] key a pinned `Routine` copy is held
/// under.
fn pinned_copy_key(copy: ObjRef) -> String {
    format!("a Routine copy a call site keeps, {}", copy.bits())
}

/// The interpreter's constants a thread table's data members carry: `.nil`,
/// `.true`, `.false` and the null string, each an immediate, so the same for
/// every interpreter and from its start.
pub(crate) fn constant_objects() -> Constants<ObjRef> {
    Constants {
        nil: ObjRef::NIL,
        // #599, ruling D15: the handles of `.true` and `.false`.
        true_object: crate::eval::LOGICAL_TRUE,
        false_object: crate::eval::LOGICAL_FALSE,
        null_string: ObjRef::inline_text(b"").expect("the null string is inline"),
    }
}

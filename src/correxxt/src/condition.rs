//! The condition object a trap holds, whose copy `CONDITION('O')` answers: the
//! Directory with the entries the raised condition's own kind carries.

pub(crate) mod deferred;

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;

use crate::Interp;
use crate::dispatch::context::LiveLevel;
use crate::dispatch::{MESSAGE_CONDITION, MESSAGE_RECORD};
use crate::error::{Failure, FailureSite, FailureSites, Raised};
use crate::plan::Package;

/// What the levels a trapped failure left contribute to its condition object:
/// the frames taken at the raise, which this crate can only take as each level
/// ends.
pub(crate) struct Unwound<'a> {
    /// Innermost first, as [`Activity::failure_sites`] holds them.
    ///
    /// [`Activity::failure_sites`]: crate::activity::Activity::failure_sites
    pub(crate) sites: &'a FailureSites,
    /// The `StackFrame`s of those levels, innermost first; each is rooted by
    /// the caller.
    pub(crate) frames: Vec<ObjRef>,
    /// The innermost level with a package, and its line if it has one.
    pub(crate) origin: Option<(Package, Option<usize>)>,
    /// `PROPAGATED`.
    pub(crate) propagated: bool,
    /// Whether a level re-raised it, whose line replaces the raise's own.
    pub(crate) reraised: bool,
}

/// An unwinding failure's record on [`crate::activity::Activity`].
struct Unwinding {
    site: Option<FailureSite>,
    sites: FailureSites,
    frame: Option<ObjRef>,
    frames: Vec<ObjRef>,
    origin: Option<(Package, Option<usize>)>,
    propagated: crate::activity::Propagated,
    reraised: bool,
    reraised_object: Option<ObjRef>,
}

/// The entries of a condition object, a directory.
#[derive(Clone, Copy)]
enum Key {
    Additional,
    Code,
    Condition,
    Description,
    ErrorText,
    Instruction,
    Message,
    Package,
    Position,
    Program,
    Propagated,
    Rc,
    Result,
    StackFrames,
    Thrown,
    Traceback,
}

impl Key {
    /// The order of a `SYNTAX` condition's entries, then the trap's
    /// `INSTRUCTION`; iteration order depends on it.
    const SYNTAX_ORDER: [Key; 16] = [
        Key::Code,
        Key::Rc,
        Key::ErrorText,
        Key::Additional,
        Key::Message,
        Key::Description,
        Key::Result,
        Key::StackFrames,
        Key::Traceback,
        Key::Position,
        Key::Program,
        Key::Package,
        Key::Condition,
        Key::Propagated,
        Key::Thrown,
        Key::Instruction,
    ];

    /// The order for every other condition, which has no `CODE`, `ERRORTEXT`
    /// or `MESSAGE`.
    const ORDER: [Key; 13] = [
        Key::Condition,
        Key::Description,
        Key::Propagated,
        Key::Thrown,
        Key::Rc,
        Key::Additional,
        Key::Result,
        Key::StackFrames,
        Key::Traceback,
        Key::Position,
        Key::Program,
        Key::Package,
        Key::Instruction,
    ];

    /// The entry's place in [`Entries::values`].
    #[expect(
        clippy::as_conversions,
        reason = "the discriminant of a field-less enum"
    )]
    fn place(self) -> usize {
        self as usize
    }

    /// The index the entry has in the object.
    fn name(self) -> &'static [u8] {
        match self {
            Key::Additional => b"ADDITIONAL",
            Key::Code => b"CODE",
            Key::Condition => b"CONDITION",
            Key::Description => b"DESCRIPTION",
            Key::ErrorText => b"ERRORTEXT",
            Key::Instruction => b"INSTRUCTION",
            Key::Message => b"MESSAGE",
            Key::Package => b"PACKAGE",
            Key::Position => b"POSITION",
            Key::Program => b"PROGRAM",
            Key::Propagated => b"PROPAGATED",
            Key::Rc => b"RC",
            Key::Result => b"RESULT",
            Key::StackFrames => b"STACKFRAMES",
            Key::Thrown => b"THROWN",
            Key::Traceback => b"TRACEBACK",
        }
    }
}

/// The values of a condition object being built, set in any order and read in
/// the object's.
struct Entries {
    order: &'static [Key],
    /// By [`Key::place`].
    values: [Option<ObjRef>; Key::SYNTAX_ORDER.len()],
}

impl Entries {
    fn new(syntax: bool) -> Entries {
        Entries {
            order: if syntax {
                &Key::SYNTAX_ORDER
            } else {
                &Key::ORDER
            },
            values: [None; Key::SYNTAX_ORDER.len()],
        }
    }

    /// Sets the entry `key`, in place of a value set before.
    fn set(&mut self, key: Key, value: ObjRef) {
        debug_assert!(
            self.order
                .iter()
                .any(|ordered| ordered.place() == key.place()),
            "an entry its kind of condition has no place for"
        );
        self.values[key.place()] = Some(value);
    }

    fn iter(&self) -> impl Iterator<Item = (&'static [u8], ObjRef)> + '_ {
        self.order
            .iter()
            .filter_map(|&key| Some((key.name(), self.values[key.place()]?)))
    }
}

impl Interp {
    /// The condition object for `raised`, as the handler will read it back.
    ///
    /// `call` is whether a `CALL ON` trap took it, which is what
    /// `INSTRUCTION` names -- **the trapping instruction, not the raising
    /// clause**, measured `CALL` under `CALL ON` and `SIGNAL` under `SIGNAL
    /// ON` for the same failing command. `None` is an object a native call
    /// asked for before any trap took it, which has no `INSTRUCTION`
    /// (measured through `GetConditionInfo`).
    ///
    /// **Which indexes appear depends on the condition**, measured on four
    /// kinds. Those every kind carries are always there, `INSTRUCTION` among
    /// them once a trap took it; `RC` joins them wherever the raise
    /// carries one; `RESULT` on the command path and where an extension's
    /// `RaiseCondition` named one; and a `SYNTAX` condition adds
    /// `ADDITIONAL`, `CODE`, `ERRORTEXT` and `MESSAGE`. A directory that
    /// carried all of them for every kind would answer plausibly and wrongly.
    pub(crate) fn build_condition_object(
        &mut self,
        raised: &Raised,
        call: Option<bool>,
    ) -> Result<ObjRef, Failure> {
        self.build_condition_object_from(raised, call, false, None)
    }

    /// [`Interp::build_condition_object`] for a condition a `SIGNAL ON` trap
    /// took after it left `unwound`'s levels, whose frames lead `STACKFRAMES`
    /// and `TRACEBACK` and whose innermost line is `POSITION`.
    pub(crate) fn build_trapped_condition_object(
        &mut self,
        raised: &Raised,
        unwound: &Unwound<'_>,
    ) -> Result<ObjRef, Failure> {
        self.build_condition_object_from(raised, Some(false), false, Some(unwound))
    }

    /// The re-raise over `object`: `POSITION`, `PROGRAM` and `PACKAGE` become
    /// those of the level it was re-raised in, `origin` when that level has
    /// since been left, and it is `PROPAGATED`. Where no Rexx code runs, as in
    /// a host's own calls, it has an empty `PROGRAM` and neither of the others
    /// (`r[cond.information.object.unpositioned]`).
    pub(crate) fn reraise_condition_object(
        &mut self,
        object: ObjRef,
        origin: Option<(Package, Option<usize>)>,
    ) -> Result<ObjRef, Failure> {
        self.roots.activity_mut().push_temp(object);
        if origin.is_none() && self.running_program().is_none() {
            let program = self.text(b"");
            self.condition_put(object, Key::Program.name(), program)?;
            for key in [Key::Position, Key::Package] {
                let index = self.text(key.name());
                self.roots.activity_mut().push_temp(index);
                crate::dispatch::hash::store_remove(self, object, index)?;
            }
            self.condition_put(object, Key::Propagated.name(), crate::eval::LOGICAL_TRUE)?;
            return Ok(object);
        }
        let (package, line) = match origin {
            Some(origin) => origin,
            None => (
                self.running_program()
                    .map_or(Package::Rexx, Package::Program),
                Some(self.activity.clause_state.line()),
            ),
        };
        let package = self.reported_package(package);
        if let Some(line) = line {
            let position = self.counted(line);
            self.condition_put(object, Key::Position.name(), position)?;
        }
        let program = match package {
            Package::Program(id) => self.program_display_name(id).to_vec(),
            Package::Rexx => crate::LIBRARY_PACKAGE_NAME.to_vec(),
        };
        let program = self.text_built(program);
        self.condition_put(object, Key::Program.name(), program)?;
        let package = self.package_object(package)?;
        self.condition_put(object, Key::Package.name(), package)?;
        let propagated = crate::eval::LOGICAL_TRUE;
        self.condition_put(object, Key::Propagated.name(), propagated)?;
        Ok(object)
    }

    /// The package a condition object names for code in `package`: the
    /// interpreter's own library programs are the `REXX` package. Measured,
    /// a trapped 88.902 from `.Validate~number` names `REXX` as its `PACKAGE`
    /// and `PROGRAM`.
    pub(crate) fn reported_package(&self, package: Package) -> Package {
        match package {
            Package::Program(id) if self.library_programs.contains(&id) => Package::Rexx,
            package => package,
        }
    }

    /// Gives every message whose send the unwinding failure ended the
    /// condition object no trap built: the object of the levels it has left,
    /// or the kept object a level raised again.
    pub(crate) fn settle_failed_sends(&mut self, raised: &Raised) -> Result<(), Failure> {
        if self.activity.failed_sends.is_empty() {
            return Ok(());
        }
        #[cfg(test)]
        let settlement = settlement_observer::Settlement::start(self);
        let frame = self.roots.activity_mut().push_frame();
        let (entry, object) = match self.defers_settlement() {
            true => (MESSAGE_RECORD, self.settlement_record(raised)),
            false => (MESSAGE_CONDITION, self.settlement_object(raised)),
        };
        let attached = object.map(|object| {
            #[cfg(test)]
            let before = settlement.before_attach(self);
            self.give_failed_sends(entry, object);
            #[cfg(test)]
            settlement.finish(self, entry, object, before);
        });
        if attached.is_err() {
            self.forget_own_failed_sends();
        }
        self.roots.activity_mut().pop_frame(frame);
        attached
    }

    /// The condition object the failed sends `raised` ended are given where
    /// no trap builds one: that of the levels it has left, or a copy of the
    /// kept object a level raised again, which the trap that takes it goes
    /// on to change, without the `INSTRUCTION` a trap gave it
    /// (`r[class.message.errorcondition.fixed]`).
    fn settlement_object(&mut self, raised: &Raised) -> Result<ObjRef, Failure> {
        let origin = self.activity.failure_origin;
        match self.activity.reraised_object {
            // One that `THROW PROPAGATE` passed on keeps the entries it was
            // taken with, as a trap takes it (`r[instr.throw.propagate]`),
            // in a copy of its own (`r[class.message.errorcondition.fixed]`).
            Some(object) if raised.delivery.marks.thrown() && !self.activity.failure_reraised => {
                let copy = self.condition_copy(object)?;
                crate::dispatch::hash::directory_remove(self, copy, Key::Instruction.name())?;
                let propagated = self.activity.failure_propagated.level;
                self.propagate_thrown_condition_object(copy, propagated)
            }
            Some(object) => {
                let copy = self.condition_copy(object)?;
                crate::dispatch::hash::directory_remove(self, copy, Key::Instruction.name())?;
                self.reraise_condition_object(copy, origin)
            }
            None => {
                // The levels already left, as a trap takes them: a level still
                // running contributes its live frame instead.
                let sites = self.activity.failure_sites.clone();
                let unwound = Unwound {
                    sites: &sites,
                    frames: self.activity.failure_frames.clone(),
                    origin,
                    propagated: self.activity.failure_propagated.level,
                    reraised: self.activity.failure_reraised,
                };
                self.build_condition_object_from(raised, None, false, Some(&unwound))
            }
        }
    }

    /// The failed sends of the activity completed, and taken off its list.
    pub(crate) fn forget_own_failed_sends(&mut self) {
        self.complete_failed_sends();
        self.activity.failed_sends.clear();
    }

    /// Every message whose send the unwinding failure ended completed, with
    /// that failure as its error (`r[class.message.send.settled]`).
    pub(crate) fn complete_failed_sends(&mut self) {
        for at in 0..self.activity.failed_sends.len() {
            let message = self.activity.failed_sends[at];
            if let Some(raised) = self.unsettled_sends.remove(&message) {
                self.message_outcomes.insert(message, Some(raised));
                self.message_completed(message);
            }
        }
    }

    /// What `Message~errorCondition` answers for every message whose send the
    /// condition behind `object` ended.
    pub(crate) fn attach_condition(&mut self, object: ObjRef) {
        self.give_failed_sends(MESSAGE_CONDITION, object);
    }

    /// Completes the activity's failed sends with `object`, their condition
    /// object ([`MESSAGE_CONDITION`]) or what it is built from
    /// ([`MESSAGE_RECORD`]), in place of what an earlier failure gave them.
    fn give_failed_sends(&mut self, entry: &[u8], object: ObjRef) {
        self.complete_failed_sends();
        let frame = self.roots.activity_mut().push_frame();
        let own = std::mem::take(&mut self.activity.failed_sends);
        for &message in &own {
            self.roots.activity_mut().push_temp(message);
        }
        for message in own {
            // A record comes before a condition object.
            self.remove_native_entry(message, MESSAGE_RECORD);
            self.set_native_entry(message, entry, object);
        }
        self.roots.activity_mut().pop_frame(frame);
    }

    /// [`Interp::attach_condition`] for a trap or CATCH clause that takes the
    /// condition, with `object` the trap's own, which holds its
    /// `INSTRUCTION` and which the trap goes on to change. No failed send is
    /// ever settled with it: every failed send whose condition this is was
    /// settled with an object of its own as the condition reached the code
    /// that made it ([`Interp::settle_failed_sends`]), so none is left on the
    /// activity's list for `object` to reach
    /// (`r[class.message.errorcondition.fixed]`).
    pub(crate) fn attach_trapped_condition(&mut self, object: ObjRef) {
        debug_assert!(
            self.activity.failed_sends.is_empty(),
            "a failed send would be settled with the trap's condition object"
        );
        self.attach_condition(object);
    }

    /// `value`'s [`Interp::string_value_text`], rendered with the record of
    /// any failure now unwinding set aside, or `None` where the rendering
    /// raised a condition: that condition is dropped with the levels it
    /// unwound, and the record set aside is put back as it was. Any other
    /// failure keeps its own record, with the set-aside one below it.
    #[cold]
    pub(crate) fn string_value_text_aside(
        &mut self,
        value: ObjRef,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(value);
        // What a raise supplied for the condition object still to be built:
        // a condition the rendering raised and that is dropped must not leave
        // its own in their place.
        let activity = &self.activity;
        let supplied = [
            activity.pending_additional,
            activity.pending_result,
            activity.pending_description,
            activity.pending_rc,
        ];
        for object in supplied.into_iter().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        let unwinding = self.set_aside_unwinding();
        let answer = match self.string_value_text(value) {
            Ok(text) => {
                self.restore_unwinding(unwinding);
                self.restore_supplied(supplied);
                Ok(Some(text))
            }
            Err(Failure::Raised(_)) => {
                self.restore_unwinding(unwinding);
                self.restore_supplied(supplied);
                Ok(None)
            }
            Err(failure) => {
                self.restore_unwinding_below(unwinding);
                Err(failure)
            }
        };
        self.roots.activity_mut().pop_frame(frame);
        answer
    }

    /// Puts back the `ADDITIONAL`, `RESULT`, `DESCRIPTION` and `RC` a raise
    /// supplied, as [`Interp::string_value_text_aside`] took them.
    fn restore_supplied(&mut self, [additional, result, description, rc]: [Option<ObjRef>; 4]) {
        let activity = &mut self.activity;
        activity.pending_additional = additional;
        activity.pending_result = result;
        activity.pending_description = description;
        activity.pending_rc = rc;
    }

    /// The objects `message`'s `~notify` named sent `messageComplete` while the
    /// condition its send failed with unwinds, its record set aside meanwhile.
    /// A notifier's failure is answered with its own record in the activity's,
    /// and the set-aside one below it where `keep` is set: a held send's
    /// notifier runs above the levels the condition was raised in, and a
    /// started one's after they have gone.
    pub(crate) fn notify_failed_send(
        &mut self,
        message: ObjRef,
        keep: bool,
    ) -> Result<(), Failure> {
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(message);
        let unwinding = self.set_aside_unwinding();
        let notified = self.notify_parties(message);
        match &notified {
            Ok(()) => self.restore_unwinding(unwinding),
            Err(_) if keep => self.restore_unwinding_below(unwinding),
            Err(_) => {}
        }
        self.roots.activity_mut().pop_frame(frame);
        notified
    }

    /// What `run` answers, run with the running activity's record of the
    /// failure now unwinding and the sends it ended set aside, and put back
    /// as they were once it has run: Rexx code that `run` reaches, such as a
    /// trace destination writing the failure's report, neither completes
    /// those sends nor changes the record they are settled from
    /// (`r[class.message.start.report]`).
    pub(crate) fn with_unwinding_aside<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        let frame = self.roots.activity_mut().push_frame();
        let unwinding = self.set_aside_unwinding();
        let sends = std::mem::take(&mut self.activity.failed_sends);
        for &message in &sends {
            self.roots.activity_mut().push_temp(message);
        }
        let leaving = self.activity.reraise_leaving;
        let absorb = self.activity.propagate_absorb;
        let answer = run(self);
        self.restore_unwinding(unwinding);
        let activity = &mut self.activity;
        activity.failed_sends = sends;
        activity.reraise_leaving = leaving;
        activity.propagate_absorb = absorb;
        self.roots.activity_mut().pop_frame(frame);
        answer
    }

    /// The running activity's record of the failure now unwinding, taken
    /// off it with its objects on the temps.
    fn set_aside_unwinding(&mut self) -> Unwinding {
        let activity = &mut self.activity;
        let unwinding = Unwinding {
            site: activity.failure_site.take(),
            sites: std::mem::take(&mut activity.failure_sites),
            frame: activity.failure_frame.take(),
            frames: std::mem::take(&mut activity.failure_frames),
            origin: activity.failure_origin.take(),
            propagated: std::mem::take(&mut activity.failure_propagated),
            reraised: std::mem::take(&mut activity.failure_reraised),
            reraised_object: activity.reraised_object.take(),
        };
        let temps = self.roots.activity_mut();
        for &object in unwinding
            .frame
            .iter()
            .chain(&unwinding.frames)
            .chain(&unwinding.reraised_object)
        {
            temps.push_temp(object);
        }
        self.hold_origin_package(unwinding.origin);
        unwinding
    }

    /// Roots, as a temp, the package of the level a failure came from, which
    /// its condition object names once built: that level may be the last
    /// thing that reached it, and it has unwound.
    pub(crate) fn hold_origin_package(&mut self, origin: Option<(Package, Option<usize>)>) {
        if let Some((Package::Program(program), _)) = origin
            && let Some(package) = self.program_package(program)
        {
            self.roots.activity_mut().push_temp(package);
        }
    }

    /// Puts what [`Interp::set_aside_unwinding`] took below the record of
    /// the failure unwinding now: its levels outside this one's.
    fn restore_unwinding_below(&mut self, unwinding: Unwinding) {
        let activity = &mut self.activity;
        let site = activity.failure_site.take();
        activity.failure_sites.extend(site);
        activity.failure_sites.extend(unwinding.sites);
        activity.failure_site = unwinding.site;
        let frame = activity.failure_frame.take();
        activity.failure_frames.extend(frame);
        activity.failure_frames.extend(unwinding.frames);
        activity.failure_frame = unwinding.frame;
        if activity.failure_origin.is_none() {
            activity.failure_origin = unwinding.origin;
        }
        activity.failure_propagated |= unwinding.propagated;
    }

    /// Puts back what [`Interp::set_aside_unwinding`] took.
    fn restore_unwinding(&mut self, unwinding: Unwinding) {
        let activity = &mut self.activity;
        activity.failure_site = unwinding.site;
        activity.failure_sites = unwinding.sites;
        activity.failure_frame = unwinding.frame;
        activity.failure_frames = unwinding.frames;
        activity.failure_origin = unwinding.origin;
        activity.failure_propagated = unwinding.propagated;
        activity.failure_reraised = unwinding.reraised;
        activity.reraised_object = unwinding.reraised_object;
    }

    /// [`Interp::reraise_condition_object`] for a `SIGNAL ON` trap, which
    /// names its instruction in the object.
    pub(crate) fn trap_reraised_condition_object(
        &mut self,
        object: ObjRef,
        origin: Option<(Package, Option<usize>)>,
    ) -> Result<ObjRef, Failure> {
        let object = self.reraise_condition_object(object, origin)?;
        let instruction = self.text(b"SIGNAL");
        self.condition_put(object, Key::Instruction.name(), instruction)?;
        Ok(object)
    }

    /// Puts the native method frame `frame`, whose traceback line is `text`,
    /// first in `object`'s `STACKFRAMES` and `TRACEBACK`, and names the
    /// `REXX` package that method is in, which has no `POSITION`.
    pub(crate) fn lead_with_native_frame(
        &mut self,
        object: ObjRef,
        frame: ObjRef,
        text: &[u8],
    ) -> Result<(), Failure> {
        let held = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(frame);
        let line = self.text(text);
        self.roots.activity_mut().push_temp(line);
        for (name, item) in [
            (Key::StackFrames.name(), frame),
            (Key::Traceback.name(), line),
        ] {
            if let Some(list) = self.condition_entry(object, name) {
                let caller = self.caller();
                self.send_message(
                    list,
                    b"INSERT",
                    None,
                    &[Some(item), Some(ObjRef::NIL)],
                    caller,
                )?;
            }
        }
        crate::dispatch::hash::directory_remove(self, object, Key::Position.name())?;
        let program = self.text(crate::LIBRARY_PACKAGE_NAME);
        self.condition_put(object, Key::Program.name(), program)?;
        let package = self.package_object(Package::Rexx)?;
        self.condition_put(object, Key::Package.name(), package)?;
        self.roots.activity_mut().pop_frame(held);
        Ok(())
    }

    /// Marks a condition object `PROPAGATED` and taken by a `SIGNAL ON` trap,
    /// as `RAISE PROPAGATE` passes a condition other than SYNTAX on.
    pub(crate) fn trap_propagated_condition_object(
        &mut self,
        object: ObjRef,
    ) -> Result<ObjRef, Failure> {
        self.roots.activity_mut().push_temp(object);
        let propagated = crate::eval::LOGICAL_TRUE;
        self.condition_put(object, Key::Propagated.name(), propagated)?;
        let instruction = self.text(b"SIGNAL");
        self.condition_put(object, Key::Instruction.name(), instruction)?;
        Ok(object)
    }

    /// The object a `THROW PROPAGATE` passed on, taken by a trap: `PROPAGATED`
    /// says whether it left a level that is not an internal routine since it
    /// was thrown again, and the rest is what it was taken with
    /// (`r[instr.throw.propagate]`).
    pub(crate) fn trap_thrown_condition_object(
        &mut self,
        object: ObjRef,
        propagated: bool,
    ) -> Result<ObjRef, Failure> {
        let object = self.propagate_thrown_condition_object(object, propagated)?;
        let instruction = self.text(b"SIGNAL");
        self.condition_put(object, Key::Instruction.name(), instruction)?;
        Ok(object)
    }

    /// The object a `THROW PROPAGATE` passed on, with `PROPAGATED` saying
    /// whether it left a level since it was thrown again; its other entries
    /// are what it was taken with (`r[instr.throw.propagate]`).
    fn propagate_thrown_condition_object(
        &mut self,
        object: ObjRef,
        propagated: bool,
    ) -> Result<ObjRef, Failure> {
        self.roots.activity_mut().push_temp(object);
        let propagated = match propagated {
            true => crate::eval::LOGICAL_TRUE,
            false => crate::eval::LOGICAL_FALSE,
        };
        self.condition_put(object, Key::Propagated.name(), propagated)?;
        Ok(object)
    }

    /// Marks the object of a condition held while its trap was delayed as
    /// taken by the `SIGNAL ON` trap that released it; the rest of it is the
    /// raise's (rexxref `condtra.xml`, CALL ON: the update of the condition
    /// information is what waits).
    #[cold]
    #[inline(never)]
    pub(crate) fn trap_held_condition_object(&mut self, object: ObjRef) -> Result<ObjRef, Failure> {
        self.roots.activity_mut().push_temp(object);
        let instruction = self.text(b"SIGNAL");
        self.condition_put(object, Key::Instruction.name(), instruction)?;
        Ok(object)
    }

    /// Marks the condition object a native call has asked for as taken by a
    /// `CALL ON` trap, leaving its other entries.
    #[cold]
    pub(crate) fn call_trap_condition_object(&mut self, object: ObjRef) -> Result<(), Failure> {
        let instruction = self.text(b"CALL");
        self.condition_put(object, Key::Instruction.name(), instruction)
    }

    /// Marks a condition object `PROPAGATED` and taken by a `CALL ON` trap,
    /// as `RAISE PROPAGATE` passes it to the caller's trap.
    pub(crate) fn propagate_to_call_trap(&mut self, object: ObjRef) -> Result<(), Failure> {
        let propagated = crate::eval::LOGICAL_TRUE;
        self.condition_put(object, Key::Propagated.name(), propagated)?;
        let instruction = self.text(b"CALL");
        self.condition_put(object, Key::Instruction.name(), instruction)
    }

    /// `put` of `value` under `name` on a condition object, rooting `value`
    /// across the index's allocation.
    pub(crate) fn condition_put(
        &mut self,
        object: ObjRef,
        name: &[u8],
        value: ObjRef,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        crate::dispatch::hash::directory_put(self, object, name, value)
    }

    /// [`Interp::build_condition_object`] for a condition the innermost native
    /// call raised, whose own frame leads `STACKFRAMES` and `TRACEBACK`. Where
    /// it is a callback's failure, `levels` are the levels it left, whose
    /// frames lead those, as the object is built at the raise.
    pub(crate) fn build_native_condition_object(
        &mut self,
        raised: &Raised,
        levels: Option<&crate::run::FailureLevels>,
    ) -> Result<ObjRef, Failure> {
        let Some(levels) = levels else {
            return self.build_condition_object_from(raised, None, true, None);
        };
        let frame = self.roots.activity_mut().push_frame();
        let mut roots = Vec::new();
        levels.object_roots(&mut roots);
        for object in roots {
            self.roots.activity_mut().push_temp(object);
        }
        let unwound = levels.unwound();
        levels.thrown_objects_pending(&mut self.activity);
        let object = match levels.reraised_object() {
            // One that `THROW PROPAGATE` passed on keeps the entries it was
            // taken with, as a trap takes it (`r[instr.throw.propagate]`).
            Some(object) if raised.delivery.marks.thrown() && !unwound.reraised => {
                self.propagate_thrown_condition_object(object, unwound.propagated)
            }
            Some(object) => self.reraise_condition_object(object, unwound.origin),
            None => self.build_condition_object_from(raised, None, true, Some(&unwound)),
        };
        self.roots.activity_mut().pop_frame(frame);
        object
    }

    /// The condition object of `raised` for a `CALL ON` trap of the running
    /// activation, which it has unwound to: the one it was raised again with,
    /// or one of the levels it has left.
    pub(crate) fn call_trap_object_of_unwound(
        &mut self,
        raised: &Raised,
    ) -> Result<ObjRef, Failure> {
        if let Some(object) = self.activity.reraised_object {
            match raised.delivery.held {
                true => self.call_trap_condition_object(object)?,
                false => self.propagate_to_call_trap(object)?,
            }
            return Ok(object);
        }
        let sites = self.activity.failure_sites.clone();
        let unwound = Unwound {
            sites: &sites,
            frames: self.activity.failure_frames.clone(),
            origin: self.activity.failure_origin,
            propagated: self.activity.failure_propagated.level,
            reraised: self.activity.failure_reraised,
        };
        self.build_condition_object_from(raised, Some(true), false, Some(&unwound))
    }

    /// [`Interp::build_native_condition_object`] for a `CALL ON` trap, which
    /// names its instruction.
    pub(crate) fn build_trapped_native_condition_object(
        &mut self,
        raised: &Raised,
    ) -> Result<ObjRef, Failure> {
        self.build_condition_object_from(raised, Some(true), true, None)
    }

    /// The condition object of `raised`, built with room for its sends where
    /// `raised` is the 11.1 of a stack used up: one of them failing for want
    /// of stack would raise 11.1 in its place, for the same trap to take.
    fn build_condition_object_from(
        &mut self,
        raised: &Raised,
        call: Option<bool>,
        native: bool,
        unwound: Option<&Unwound<'_>>,
    ) -> Result<ObjRef, Failure> {
        self.within_stack_margin(|interp| {
            interp.build_condition_object_in_room(raised, call, native, unwound, None)
        })
    }

    /// Builds it from `stack` where one is given, a stack that has unwound
    /// since, and from the running one where none is.
    fn build_condition_object_in_room(
        &mut self,
        raised: &Raised,
        call: Option<bool>,
        native: bool,
        unwound: Option<&Unwound<'_>>,
        stack: Option<&deferred::Stack>,
    ) -> Result<ObjRef, Failure> {
        let (running, line) = match stack {
            Some(stack) => (stack.program, stack.line),
            None => (self.running_program(), self.activity.clause_state.line()),
        };
        let frame = self.roots.activity_mut().push_frame();
        let supplied = self.activity.pending_entries.take();
        if let Some(supplied) = supplied {
            self.roots.activity_mut().push_temp(supplied);
        }

        let syntax = raised.condition == "SYNTAX";
        let (frames, traceback, frame_line) = self.condition_frames(native, unwound, stack)?;
        // r[native.calls.condition-object.frames]: the Directory's own lists,
        // and, for a condition neither `SYNTAX` nor thrown, its own place.
        let kept_frames = supplied.and_then(|supplied| self.supplied_condition_frames(supplied));
        let (frames, traceback) = kept_frames.unwrap_or((frames, traceback));
        let placed = syntax || raised.delivery.marks.thrown() || kept_frames.is_none();

        // Each value is rooted as it is made: the allocations after it can
        // collect any that are not.
        let mut entries = Entries::new(syntax);
        let condition = self.text(raised.condition.as_bytes());
        self.roots.activity_mut().push_temp(condition);
        entries.set(Key::Condition, condition);
        // A condition raised from a condition object keeps that object's
        // `DESCRIPTION` as it is, a string or not
        // (`r[native.calls.condition-object.description]`).
        let kept = supplied.and_then(|supplied| {
            let index = self.text(Key::Description.name());
            crate::dispatch::hash::store_item(self, supplied, index)
        });
        let description = match self.activity.pending_description.take().or(kept) {
            Some(object) => object,
            None => self.text(raised.description.as_deref().unwrap_or(b"")),
        };
        self.roots.activity_mut().push_temp(description);
        entries.set(Key::Description, description);
        if let Some(call) = call {
            let instruction = self.text(if call { b"CALL" } else { b"SIGNAL" });
            self.roots.activity_mut().push_temp(instruction);
            entries.set(Key::Instruction, instruction);
        }
        let unwound_origin = unwound.and_then(|unwound| unwound.origin);
        // A condition held for a native call stands in the call, whose code has
        // a package but no line, unless it left a level of Rexx code or was
        // raised again as another native call returned.
        let reraised = unwound.is_some_and(|unwound| unwound.reraised);
        let native_package = match native && unwound_origin.is_none() && !reraised {
            true => (self.activity.native_handles.last()).and_then(|frame| frame.package),
            false => None,
        };
        let origin = unwound_origin
            .map(|(package, _)| package)
            .or_else(|| native_package.or(running).map(Package::Program))
            .map_or(Package::Rexx, |package| self.reported_package(package));
        // A failure that never had a Rexx level (no level left a line or a
        // package, and none is running) has no Rexx frame to describe, so the
        // object has no `PACKAGE` or `POSITION` and an empty `PROGRAM`. A
        // callback that raises in the frame of its host's calls leaves none.
        let frameless = running.is_none()
            && native_package.is_none()
            && match unwound {
                Some(unwound) => {
                    unwound.origin.is_none()
                        && unwound.sites.inward().all(|site| site.line().is_none())
                }
                None => native && self.native_frame().base,
            };
        // A failure that no level positions, with no level running, as for
        // a `RAISE PROPAGATE` out of the last level of an activity or a body
        // refused before its first clause, has no `POSITION`, `PROGRAM` or
        // `PACKAGE`, as its report names no program or line
        // (`r[cond.information.object.unpositioned]`). The same test as
        // `Raised::report_lines`'s positionless frame.
        let unpositioned = !frameless
            && running.is_none()
            && native_package.is_none()
            && unwound.is_some_and(|unwound| {
                raised.delivery.positionless || !unwound.sites.inward().any(FailureSite::positions)
            });
        let placed = placed && !unpositioned;
        if !frameless && placed {
            let package = self.package_object(origin)?;
            self.roots.activity_mut().push_temp(package);
            entries.set(Key::Package, package);
        }
        // There is no `POSITION` where the frame the package comes from is
        // native, which has no line.
        let position = if native_package.is_some() || frameless || !placed {
            None
        } else if raised.position != 0 && !reraised {
            // Captured at the raise, which is the only correct source when
            // the raising activation has since unwound.
            Some(self.counted(usize::cast_from(raised.position)))
        } else {
            match (unwound_origin, frame_line) {
                (Some((_, line)), _) => line.map(|line| self.counted(line)),
                (None, Some(line)) => Some(line),
                // No frame at all, which a raise from outside any activation
                // would be; the clause state is the only line there is.
                (None, None) => Some(self.counted(line)),
            }
        };
        if let Some(position) = position {
            self.roots.activity_mut().push_temp(position);
            entries.set(Key::Position, position);
        }
        let program = match origin {
            _ if frameless => Vec::new(),
            Package::Program(id) => self.program_display_name(id).to_vec(),
            Package::Rexx => crate::LIBRARY_PACKAGE_NAME.to_vec(),
        };
        if placed {
            let program = self.text_built(program);
            self.roots.activity_mut().push_temp(program);
            entries.set(Key::Program, program);
        }
        let propagated = match unwound.is_some_and(|unwound| unwound.propagated) {
            true => crate::eval::LOGICAL_TRUE,
            false => crate::eval::LOGICAL_FALSE,
        };
        entries.set(Key::Propagated, propagated);
        // r[cond.information.object.thrown]
        let thrown = match raised.delivery.marks.thrown() {
            true => crate::eval::LOGICAL_TRUE,
            false => crate::eval::LOGICAL_FALSE,
        };
        entries.set(Key::Thrown, thrown);
        self.roots.activity_mut().push_temp(frames);
        entries.set(Key::StackFrames, frames);
        self.roots.activity_mut().push_temp(traceback);
        entries.set(Key::Traceback, traceback);

        if let Some(rc) = self.activity.pending_rc.take() {
            self.roots.activity_mut().push_temp(rc);
            entries.set(Key::Rc, rc);
        } else if let Some(rc) = raised.rc.as_deref() {
            let rc = self.text(rc);
            self.roots.activity_mut().push_temp(rc);
            entries.set(Key::Rc, rc);
        }
        // The same bytes as `RC`, which is why `Raised` carries a flag
        // rather than the value.
        if raised.result_is_rc
            && let Some(rc) = raised.rc.as_deref()
        {
            let result = self.text(rc);
            self.roots.activity_mut().push_temp(result);
            entries.set(Key::Result, result);
        }
        if syntax {
            let code = match raised
                .rare
                .as_ref()
                .and_then(|rare| rare.original_code.as_ref())
            {
                Some(code) => self.text(code),
                None => self.text(format!("{}.{}", raised.number, raised.sub).as_bytes()),
            };
            self.roots.activity_mut().push_temp(code);
            entries.set(Key::Code, code);
            let (errortext, message) = self.syntax_texts(raised);
            entries.set(Key::ErrorText, errortext);
            entries.set(Key::Message, message);
        }
        // **Rendered bytes, not the object the raise named.** `Raised`
        // carries its substitutions as bytes, so a `RAISE ... ADDITIONAL (an
        // array)` rebuilds an Array of that array's strings rather than
        // handing back the original. Right for `SYNTAX`, whose substitutions
        // are text to begin with; an approximation for `USER`.
        if let Some(result) = self.activity.pending_result.take() {
            self.roots.activity_mut().push_temp(result);
            entries.set(Key::Result, result);
        }
        match self.activity.pending_additional.take() {
            // The raise's own object, whatever its class.
            Some(object) => {
                self.roots.activity_mut().push_temp(object);
                entries.set(Key::Additional, object);
            }
            // A `SYNTAX` condition always carries the entry, as the Array its
            // substitutions make -- empty for one raised with none, measured
            // as an `Array` of no items rather than `.NIL`.
            None if syntax => {
                let additional = self.additional_array(&raised.additional);
                self.roots.activity_mut().push_temp(additional);
                entries.set(Key::Additional, additional);
            }
            None => {}
        }

        let object = crate::dispatch::hash::directory_of_names(self, entries.iter())?;
        // The condition object an extension raised the condition from keeps
        // every entry the condition does not set
        // (`r[native.calls.condition-object.entries]`).
        if let Some(supplied) = supplied {
            for index in crate::dispatch::hash::store_indexes(self, supplied) {
                let name = self.unsent_string_value_text(index);
                if entries.iter().any(|(built, _)| built == name.as_slice()) {
                    continue;
                }
                if let Some(item) = crate::dispatch::hash::store_item(self, supplied, index) {
                    crate::dispatch::hash::store_insert(self, object, index, item)?;
                }
            }
        }
        self.roots.activity_mut().pop_frame(frame);
        self.roots.activity_mut().push_temp(object);
        Ok(object)
    }

    /// The `ERRORTEXT` and `MESSAGE` entries of the `SYNTAX` condition
    /// `raised`, both rooted.
    fn syntax_texts(&mut self, raised: &Raised) -> (ObjRef, ObjRef) {
        let errortext = raised.message(raised.number, 0);
        let errortext = self.text_built(errortext);
        self.roots.activity_mut().push_temp(errortext);
        // A code with no sub has no secondary message: measured, `raise
        // syntax 93` carries `MESSAGE` `.nil`.
        let message = match raised.sub {
            0 => ObjRef::NIL,
            sub => {
                let message = raised.message(raised.number, sub);
                self.text_built(message)
            }
        };
        self.roots.activity_mut().push_temp(message);
        (errortext, message)
    }

    /// Puts back, in the condition object a native call has asked for and may
    /// have changed, the entries that `raised`, a `SYNTAX` condition, sets
    /// from its code (`r[native.calls.condition-object.shared]`).
    #[cold]
    pub(crate) fn restate_syntax(
        &mut self,
        object: ObjRef,
        raised: &Raised,
    ) -> Result<(), Failure> {
        if let Some(rc) = raised.rc.as_deref() {
            let rc = self.text(rc);
            self.condition_put(object, Key::Rc.name(), rc)?;
        }
        if self
            .condition_entry_held(object, Key::Additional.name())
            .is_none()
        {
            let additional = self.additional_array(&[]);
            self.condition_put(object, Key::Additional.name(), additional)?;
        }
        let (errortext, message) = self.syntax_texts(raised);
        self.condition_put(object, Key::ErrorText.name(), errortext)?;
        self.condition_put(object, Key::Message.name(), message)
    }

    /// A copy of the entries `directory` holds, for the condition object of
    /// a condition an extension raises from it
    /// (`r[native.calls.condition-object.entries]`): taken at the raise, as
    /// the condition object is not the directory itself.
    pub(crate) fn condition_entries_copy(&mut self, directory: ObjRef) -> Result<ObjRef, Failure> {
        let indexes = crate::dispatch::hash::store_indexes(self, directory);
        let copy = crate::dispatch::hash::new_directory(self, indexes.len())?;
        self.roots.activity_mut().push_temp(copy);
        for index in indexes {
            if let Some(item) = crate::dispatch::hash::store_item(self, directory, index) {
                crate::dispatch::hash::store_insert(self, copy, index, item)?;
            }
        }
        Ok(copy)
    }

    /// A copy of the condition object, what `CONDITION('O')` answers.
    pub(crate) fn condition_copy(&mut self, object: ObjRef) -> Result<ObjRef, Failure> {
        let caller = self.caller();
        let copy = self
            .send_message(object, b"COPY", None, &[], caller)?
            .unwrap_or(ObjRef::NIL);
        self.roots.activity_mut().push_temp(copy);
        Ok(copy)
    }

    /// The `STACKFRAMES` and `TRACEBACK` pair, innermost first. Both walk the
    /// same frames: the first holds the `StackFrame` objects and the second
    /// the trace line each one renders as, which is why they print alike and
    /// answer different classes.
    fn condition_frames(
        &mut self,
        native: bool,
        unwound: Option<&Unwound<'_>>,
        stack: Option<&deferred::Stack>,
    ) -> Result<(ObjRef, ObjRef, Option<ObjRef>), Failure> {
        // The frames are rooted by what builds them, or by the caller, and the
        // lines here or by their frame; the lists are built whole from them.
        let mut frames: Vec<ObjRef> = Vec::new();
        let mut lines: Vec<ObjRef> = Vec::new();
        // `POSITION` is the **innermost frame's** line, not
        // `clause_state.line()`. By the time a raise is trapped from a called
        // routine the clause state has moved to the caller -- 4 for a `RAISE
        // ERROR 5` inside a routine where the caller's own clause is line 2.
        // The frame already carries the right number, so it is read back rather
        // than derived a second way.
        let mut position = None;
        if let Some(unwound) = unwound {
            frames.extend(&unwound.frames);
            for site in unwound.sites.outward() {
                let mut text = Vec::new();
                site.push_trace_line(&mut text);
                let line = self.text_built(text);
                self.roots.activity_mut().push_temp(line);
                lines.push(line);
            }
        }
        if let Some(stack) = stack {
            for &frame in &stack.frames {
                let (_, line) = crate::dispatch::context::frame_place(self, frame)?;
                frames.push(frame);
                lines.push(line);
            }
            // `stack.line` is the line of the innermost.
            let (frames, lines) = self.frame_lists(&frames, &lines)?;
            return Ok((frames, lines, None));
        }
        let mut levels = crate::dispatch::context::live_levels(self);
        // A native call's own condition leads with its frame even where no
        // activation called it.
        if native
            && let Some(row) = self.activity.native_handles.len().checked_sub(1)
            && !self.activity.native_handles[row].base
            && !levels.contains(&LiveLevel::Native(row))
        {
            levels.insert(0, LiveLevel::Native(row));
        }
        for level in levels {
            let frame = crate::dispatch::context::build_live_frame(self, level)?;
            self.roots.activity_mut().push_temp(frame);
            let (at, line) = crate::dispatch::context::frame_place(self, frame)?;
            frames.push(frame);
            lines.push(line);
            if level == LiveLevel::Activation(0) {
                position = Some(at);
            }
        }
        for frame in crate::dispatch::context::owner_live_frames(self)? {
            let (_, line) = crate::dispatch::context::frame_place(self, frame)?;
            frames.push(frame);
            lines.push(line);
        }
        let (frames, lines) = self.frame_lists(&frames, &lines)?;
        Ok((frames, lines, position))
    }

    /// The two lists of [`Interp::condition_frames`], of `frames` and their
    /// trace `lines`.
    fn frame_lists(
        &mut self,
        frames: &[ObjRef],
        lines: &[ObjRef],
    ) -> Result<(ObjRef, ObjRef), Failure> {
        let frames = crate::dispatch::list_of(self, frames)?;
        let lines = crate::dispatch::list_of(self, lines)?;
        Ok((frames, lines))
    }

    /// The `STACKFRAMES` and `TRACEBACK` entries of `supplied`, the Directory
    /// an extension raised a condition from, where both are instances of List
    /// itself: the condition object keeps those lists in place of its own,
    /// and an untrapped `SYNTAX` condition is reported with that `TRACEBACK`
    /// (`r[native.calls.condition-object.frames]`).
    pub(crate) fn supplied_condition_frames(
        &mut self,
        supplied: ObjRef,
    ) -> Option<(ObjRef, ObjRef)> {
        let list = self.classes().lookup("List")?;
        let list_entry = |interp: &mut Interp, name: &[u8]| {
            interp
                .condition_entry_held(supplied, name)
                .filter(|&entry| interp.class_of_value(entry) == Some(list))
        };
        let frames = list_entry(self, Key::StackFrames.name())?;
        let traceback = list_entry(self, Key::Traceback.name())?;
        Some((frames, traceback))
    }

    /// One entry of a condition object, or `None` where it has none.
    /// `CONDITION('A')` reads `ADDITIONAL` back through this rather than
    /// re-deriving it, so the two cannot disagree.
    pub(crate) fn condition_entry(&mut self, object: ObjRef, name: &[u8]) -> Option<ObjRef> {
        let index = self.text(name);
        self.roots.activity_mut().push_temp(index);
        let caller = self.caller();
        self.send_message(object, b"AT", None, &[Some(index)], caller)
            .ok()
            .flatten()
            .filter(|answer| *answer != ObjRef::NIL)
    }

    /// `object`'s entry for `name`, `.nil` included, or `None` where it has
    /// none.
    pub(crate) fn condition_entry_held(&mut self, object: ObjRef, name: &[u8]) -> Option<ObjRef> {
        let index = self.text(name);
        self.roots.activity_mut().push_temp(index);
        crate::dispatch::hash::store_item(self, object, index)
    }

    /// `ADDITIONAL`: an Array of the raise's substitutions, empty for a
    /// `SYNTAX` condition that carried none -- measured, `1/0` answers an
    /// Array with no items rather than `.NIL`.
    pub(crate) fn additional_array(&mut self, values: &[Vec<u8>]) -> ObjRef {
        let frame = self.roots.activity_mut().push_frame();
        let mut slots = Vec::with_capacity(values.len());
        for value in values {
            let item = self.text(value);
            self.roots.activity_mut().push_temp(item);
            slots.push(Some(item));
        }
        let array = self.alloc_charged(
            correxxt_core::BehaviourId::ARRAY,
            correxxt_core::Body::array(slots),
        );
        self.roots.activity_mut().pop_frame(frame);
        self.roots.activity_mut().push_temp(array);
        array
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod settlement_observer;

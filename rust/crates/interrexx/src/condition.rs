//! The condition object a trap holds, whose copy `CONDITION('O')` answers: the
//! Directory with the entries the raised condition's own kind carries.

use interrexx_cast::CastFrom;
use interrexx_core::ObjRef;

use crate::Interp;
use crate::activity::{HeldSend, WaitingSend};
use crate::dispatch::context::LiveLevel;
use crate::error::{Failure, FailureSite, Raised};
use crate::plan::Package;

/// What the levels a trapped failure left contribute to its condition object:
/// the frames taken at the raise, which this crate can only take as each level
/// ends.
pub(crate) struct Unwound<'a> {
    /// Innermost first, as [`Activity::failure_sites`] holds them.
    pub(crate) sites: &'a [FailureSite],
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
    sites: Vec<FailureSite>,
    frame: Option<ObjRef>,
    frames: Vec<ObjRef>,
    origin: Option<(Package, Option<usize>)>,
    propagated: crate::activity::Propagated,
    reraised: bool,
    reraised_object: Option<ObjRef>,
}

/// The indexes a condition's directory is keyed by.
mod key {
    pub(super) const ADDITIONAL: &[u8] = b"ADDITIONAL";
    pub(super) const CODE: &[u8] = b"CODE";
    pub(super) const CONDITION: &[u8] = b"CONDITION";
    pub(super) const DESCRIPTION: &[u8] = b"DESCRIPTION";
    pub(super) const ERRORTEXT: &[u8] = b"ERRORTEXT";
    pub(super) const INSTRUCTION: &[u8] = b"INSTRUCTION";
    pub(super) const MESSAGE: &[u8] = b"MESSAGE";
    pub(super) const PACKAGE: &[u8] = b"PACKAGE";
    pub(super) const POSITION: &[u8] = b"POSITION";
    pub(super) const PROGRAM: &[u8] = b"PROGRAM";
    pub(super) const PROPAGATED: &[u8] = b"PROPAGATED";
    pub(super) const RC: &[u8] = b"RC";
    pub(super) const RESULT: &[u8] = b"RESULT";
    pub(super) const STACKFRAMES: &[u8] = b"STACKFRAMES";
    pub(super) const THROWN: &[u8] = b"THROWN";
    pub(super) const TRACEBACK: &[u8] = b"TRACEBACK";

    /// The order of a `SYNTAX` condition's entries, then the trap's
    /// `INSTRUCTION`; iteration order depends on it.
    pub(super) const SYNTAX_ORDER: &[&[u8]] = &[
        CODE,
        RC,
        ERRORTEXT,
        ADDITIONAL,
        MESSAGE,
        DESCRIPTION,
        RESULT,
        STACKFRAMES,
        TRACEBACK,
        POSITION,
        PROGRAM,
        PACKAGE,
        CONDITION,
        PROPAGATED,
        THROWN,
        INSTRUCTION,
    ];

    /// The order for every other condition.
    pub(super) const ORDER: &[&[u8]] = &[
        CONDITION,
        DESCRIPTION,
        PROPAGATED,
        THROWN,
        RC,
        ADDITIONAL,
        RESULT,
        STACKFRAMES,
        TRACEBACK,
        POSITION,
        PROGRAM,
        PACKAGE,
        INSTRUCTION,
    ];

    /// The order for a condition object that has `CODE`, which only a
    /// `SYNTAX` condition has, or not.
    pub(super) fn order(syntax: bool) -> &'static [&'static [u8]] {
        if syntax { SYNTAX_ORDER } else { ORDER }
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
    /// since been left, and it is `PROPAGATED`.
    pub(crate) fn reraise_condition_object(
        &mut self,
        object: ObjRef,
        origin: Option<(Package, Option<usize>)>,
    ) -> Result<ObjRef, Failure> {
        self.roots.activity_mut().push_temp(object);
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
            self.condition_put(object, key::POSITION, position)?;
        }
        let program = match package {
            Package::Program(id) => self.program_display_name(id).to_vec(),
            Package::Rexx => crate::LIBRARY_PACKAGE_NAME.to_vec(),
        };
        let program = self.text_built(program);
        self.condition_put(object, key::PROGRAM, program)?;
        let package = self.package_object(package)?;
        self.condition_put(object, key::PACKAGE, package)?;
        let propagated = crate::eval::LOGICAL_TRUE;
        self.condition_put(object, key::PROPAGATED, propagated)?;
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
    /// or the kept object a level raised again. A send whose condition
    /// another replaced is given its own object
    /// (`r[class.message.send.settled.replaced]`).
    pub(crate) fn settle_failed_sends(&mut self, raised: &Raised) -> Result<(), Failure> {
        self.settle_replaced_sends();
        if !self.has_own_failed_sends() {
            return Ok(());
        }
        #[cfg(test)]
        let settlement = settlement_observer::Settlement::start(self);
        let frame = self.roots.activity_mut().push_frame();
        let object = self.settlement_object(raised);
        let attached = object.map(|object| {
            #[cfg(test)]
            let before = settlement.before_attach(self);
            self.attach_condition(object);
            #[cfg(test)]
            settlement.finish(self, object, before);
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
                crate::dispatch::hash::directory_remove(self, copy, key::INSTRUCTION)?;
                let propagated = self.activity.failure_propagated.level;
                self.propagate_thrown_condition_object(copy, propagated)
            }
            Some(object) => {
                let copy = self.condition_copy(object)?;
                crate::dispatch::hash::directory_remove(self, copy, key::INSTRUCTION)?;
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

    /// The running activation's failed sends that `failure`, about to be
    /// held by a FINALLY clause, ended: each is given its own condition
    /// object now, and is not settled while the clause runs
    /// (`r[class.message.send.settled.replaced]`). A send whose condition
    /// another had replaced keeps the object it has.
    pub(crate) fn hold_failed_sends(&mut self, failure: &Failure) -> Vec<HeldSend> {
        let Failure::Raised(raised) = failure else {
            return Vec::new();
        };
        let own: Vec<ObjRef> = self
            .activity
            .failed_sends
            .iter()
            .copied()
            .filter(|&message| self.settles_here(message))
            .collect();
        let mut held = Vec::new();
        let mut built = None;
        for message in own {
            if let Some(waiting) = self
                .activity
                .waiting_sends
                .iter_mut()
                .find(|waiting| waiting.message == message)
            {
                waiting.held = true;
                held.push(HeldSend {
                    message,
                    built: false,
                });
                continue;
            }
            if !raised.travels() {
                continue;
            }
            let object = match built {
                Some(object) => object,
                None => {
                    // The trap that later takes the condition builds its own
                    // object with the raise's objects too
                    // (`r[instr.raise.description]`,
                    // `r[instr.raise.additional]`,
                    // `r[instr.throw.information]`), so this build leaves them
                    // in place. The build roots each it takes as a temporary
                    // of this frame, and they are back before the frame goes.
                    let kept = (
                        self.activity.pending_description,
                        self.activity.pending_rc,
                        self.activity.pending_additional,
                        self.activity.pending_result,
                        self.activity.pending_entries,
                    );
                    let frame = self.roots.activity_mut().push_frame();
                    let object = self.settlement_object(raised);
                    (
                        self.activity.pending_description,
                        self.activity.pending_rc,
                        self.activity.pending_additional,
                        self.activity.pending_result,
                        self.activity.pending_entries,
                    ) = kept;
                    self.roots.activity_mut().pop_frame(frame);
                    // A send whose object cannot be built is settled as the
                    // condition goes on, as one no FINALLY clause holds is.
                    let Ok(object) = object else {
                        return held;
                    };
                    built = Some(object);
                    object
                }
            };
            self.activity.waiting_sends.push(WaitingSend {
                message,
                object,
                held: true,
            });
            held.push(HeldSend {
                message,
                built: true,
            });
        }
        held
    }

    /// The failed sends a FINALLY clause held let go: where the clause ended
    /// normally its condition goes on and settles them as it would have, and
    /// where another condition ended it each waits to be settled with its
    /// own object (`r[class.message.send.settled.replaced]`).
    pub(crate) fn release_held_sends(&mut self, held: &[HeldSend], ended: bool) {
        for send in held {
            let Some(at) = self
                .activity
                .waiting_sends
                .iter()
                .position(|waiting| waiting.message == send.message)
            else {
                continue;
            };
            if ended && send.built {
                self.activity.waiting_sends.remove(at);
            } else {
                self.activity.waiting_sends[at].held = false;
            }
        }
    }

    /// The running activation's failed sends whose condition another
    /// replaced, completed with their own condition object and taken off the
    /// activity's lists (`r[class.message.send.settled.replaced]`).
    pub(crate) fn settle_replaced_sends(&mut self) {
        let mut at = 0;
        while at < self.activity.waiting_sends.len() {
            let waiting = &self.activity.waiting_sends[at];
            let message = waiting.message;
            if waiting.held
                || !self.activity.failed_sends.contains(&message)
                || !self.settles_here(message)
            {
                at += 1;
                continue;
            }
            let WaitingSend { object, .. } = self.activity.waiting_sends.remove(at);
            let frame = self.roots.activity_mut().push_frame();
            self.roots.activity_mut().push_temp(message);
            self.roots.activity_mut().push_temp(object);
            self.activity
                .failed_sends
                .retain(|&failed| failed != message);
            if let Some((raised, _)) = self.unsettled_sends.remove(&message) {
                self.message_outcomes.insert(message, Some(raised));
                self.message_completed(message);
            }
            self.set_native_entry(message, crate::dispatch::MESSAGE_CONDITION, object);
            self.roots.activity_mut().pop_frame(frame);
        }
    }

    /// The running activation's failed sends whose condition another
    /// replaced, which [`Interp::settle_failed_sends`] settles with their own
    /// object.
    pub(crate) fn replaced_sends(&self) -> Vec<ObjRef> {
        self.activity
            .waiting_sends
            .iter()
            .filter(|waiting| {
                !waiting.held
                    && self.activity.failed_sends.contains(&waiting.message)
                    && self.settles_here(waiting.message)
            })
            .map(|waiting| waiting.message)
            .collect()
    }

    /// Whether `message`, a failed send, is one the running activation may
    /// settle: one another activation made waits for that one to be done with
    /// its condition (`r[class.message.send.settled]`).
    pub(crate) fn settles_here(&self, message: ObjRef) -> bool {
        match self.unsettled_sends.get(&message) {
            Some((_, sender)) => {
                self.activity.running.as_deref().map(|running| running.id) == Some(*sender)
                    && !self.send_held(message)
            }
            None => !self.send_held(message),
        }
    }

    /// Whether a FINALLY clause that is running holds the condition
    /// `message`'s failed send ended (`r[class.message.send.settled.replaced]`).
    fn send_held(&self, message: ObjRef) -> bool {
        self.activity
            .waiting_sends
            .iter()
            .any(|waiting| waiting.message == message && waiting.held)
    }

    /// The running activation's failed sends that other code sent again
    /// before they were settled taken off the activity's list: the new send
    /// alone settles each (`r[class.message.send.settled.again]`).
    pub(crate) fn drop_superseded_sends(&mut self) {
        if self.superseded_sends.is_empty() {
            return;
        }
        let Some(running) = self.activity.running.as_deref().map(|running| running.id) else {
            return;
        };
        let superseded = &mut self.superseded_sends;
        let mut dropped = Vec::new();
        self.activity.failed_sends.retain(|&message| {
            let keep = !superseded.remove(&(message, running));
            if !keep {
                dropped.push(message);
            }
            keep
        });
        // Its object is not wanted any more, and would live on with the entry.
        self.activity
            .waiting_sends
            .retain(|waiting| !dropped.contains(&waiting.message));
        #[cfg(test)]
        send_lists_observer::superseded_dropped(&dropped, &self.activity.waiting_sends);
    }

    /// Whether a failed send is one the running activation may settle.
    pub(crate) fn has_own_failed_sends(&self) -> bool {
        self.activity
            .failed_sends
            .iter()
            .any(|&message| self.settles_here(message))
    }

    /// The failed sends the running activation may settle, taken off the
    /// activity's list, which keeps the others.
    fn take_own_failed_sends(&mut self) -> Vec<ObjRef> {
        let (own, others): (Vec<ObjRef>, Vec<ObjRef>) = self
            .activity
            .failed_sends
            .iter()
            .partition(|&&message| self.settles_here(message));
        self.activity.failed_sends = others;
        own
    }

    /// The failed sends the running activation may settle completed, and
    /// taken off the activity's list.
    pub(crate) fn forget_own_failed_sends(&mut self) {
        self.settle_replaced_sends();
        self.complete_failed_sends();
        self.take_own_failed_sends();
    }

    /// Every message whose send the unwinding failure ended, and that the
    /// running activation may settle, completed, with that failure as its
    /// error (`r[class.message.send.settled]`).
    pub(crate) fn complete_failed_sends(&mut self) {
        for at in 0..self.activity.failed_sends.len() {
            let message = self.activity.failed_sends[at];
            if !self.settles_here(message) {
                continue;
            }
            if let Some((raised, _)) = self.unsettled_sends.remove(&message) {
                self.message_outcomes.insert(message, Some(raised));
                self.message_completed(message);
            }
        }
    }

    /// What `Message~error` answers for every message whose send the
    /// condition behind `object` ended, and that the running activation may
    /// settle.
    pub(crate) fn attach_condition(&mut self, object: ObjRef) {
        self.settle_replaced_sends();
        self.complete_failed_sends();
        let frame = self.roots.activity_mut().push_frame();
        let own = self.take_own_failed_sends();
        for &message in &own {
            self.roots.activity_mut().push_temp(message);
        }
        for message in own {
            self.set_native_entry(message, crate::dispatch::MESSAGE_CONDITION, object);
        }
        self.roots.activity_mut().pop_frame(frame);
    }

    /// [`Interp::attach_condition`] for a trap or CATCH clause that takes the
    /// condition, with `object` the trap's own, which holds its
    /// `INSTRUCTION` and which the trap goes on to change. No failed send is
    /// ever settled with it: every failed send the running activation may
    /// settle and whose condition this is was settled with an object of its
    /// own while the condition unwound to the trap
    /// ([`Interp::settle_failed_sends`]), and one whose condition another
    /// replaced is settled with its own here; so after that, none is left on
    /// the activity's list for `object` to reach
    /// (`r[class.message.errorcondition.fixed]`).
    pub(crate) fn attach_trapped_condition(&mut self, object: ObjRef) {
        self.settle_replaced_sends();
        debug_assert!(
            !self.has_own_failed_sends(),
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
        self.condition_put(object, key::INSTRUCTION, instruction)?;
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
        for (name, item) in [(key::STACKFRAMES, frame), (key::TRACEBACK, line)] {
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
        crate::dispatch::hash::directory_remove(self, object, key::POSITION)?;
        let program = self.text(crate::LIBRARY_PACKAGE_NAME);
        self.condition_put(object, key::PROGRAM, program)?;
        let package = self.package_object(Package::Rexx)?;
        self.condition_put(object, key::PACKAGE, package)?;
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
        self.condition_put(object, key::PROPAGATED, propagated)?;
        let instruction = self.text(b"SIGNAL");
        self.condition_put(object, key::INSTRUCTION, instruction)?;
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
        self.condition_put(object, key::INSTRUCTION, instruction)?;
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
        self.condition_put(object, key::PROPAGATED, propagated)?;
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
        self.condition_put(object, key::INSTRUCTION, instruction)?;
        Ok(object)
    }

    /// Marks a condition object `PROPAGATED` and taken by a `CALL ON` trap,
    /// as `RAISE PROPAGATE` passes it to the caller's trap.
    pub(crate) fn propagate_to_call_trap(&mut self, object: ObjRef) -> Result<(), Failure> {
        let propagated = crate::eval::LOGICAL_TRUE;
        self.condition_put(object, key::PROPAGATED, propagated)?;
        let instruction = self.text(b"CALL");
        self.condition_put(object, key::INSTRUCTION, instruction)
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

    /// [`Interp::build_native_condition_object`] for a `CALL ON` trap, which
    /// names its instruction.
    pub(crate) fn build_trapped_native_condition_object(
        &mut self,
        raised: &Raised,
    ) -> Result<ObjRef, Failure> {
        self.build_condition_object_from(raised, Some(true), true, None)
    }

    fn build_condition_object_from(
        &mut self,
        raised: &Raised,
        call: Option<bool>,
        native: bool,
        unwound: Option<&Unwound<'_>>,
    ) -> Result<ObjRef, Failure> {
        let frame = self.roots.activity_mut().push_frame();
        let supplied = self.activity.pending_entries.take();
        if let Some(supplied) = supplied {
            self.roots.activity_mut().push_temp(supplied);
        }

        let syntax = raised.condition == "SYNTAX";
        let (frames, traceback, frame_line) = self.condition_frames(native, unwound)?;
        // r[native.calls.condition-object.frames]: the Directory's own lists,
        // and, for a condition neither `SYNTAX` nor thrown, its own place.
        let kept_frames = supplied.and_then(|supplied| self.supplied_condition_frames(supplied));
        let (frames, traceback) = kept_frames.unwrap_or((frames, traceback));
        let placed = syntax || raised.delivery.marks.thrown() || kept_frames.is_none();

        // Each value is rooted as it is made: the allocations after it can
        // collect any that are not.
        let mut entries: Vec<(&[u8], ObjRef)> = Vec::new();
        let condition = self.text(raised.condition.as_bytes());
        self.roots.activity_mut().push_temp(condition);
        entries.push((key::CONDITION, condition));
        // A condition raised from a condition object keeps that object's
        // `DESCRIPTION` as it is, a string or not
        // (`r[native.calls.condition-object.description]`).
        let kept = supplied.and_then(|supplied| {
            let index = self.text(key::DESCRIPTION);
            crate::dispatch::hash::store_item(self, supplied, index)
        });
        let description = match self.activity.pending_description.take().or(kept) {
            Some(object) => object,
            None => self.text(raised.description.as_deref().unwrap_or(b"")),
        };
        self.roots.activity_mut().push_temp(description);
        entries.push((key::DESCRIPTION, description));
        if let Some(call) = call {
            let instruction = self.text(if call { b"CALL" } else { b"SIGNAL" });
            self.roots.activity_mut().push_temp(instruction);
            entries.push((key::INSTRUCTION, instruction));
        }
        let unwound_origin = unwound.and_then(|unwound| unwound.origin);
        let origin = unwound_origin
            .map(|(package, _)| package)
            .or_else(|| self.running_program().map(Package::Program))
            .map_or(Package::Rexx, |package| self.reported_package(package));
        // A failure that never had a Rexx level (no level left a line or a
        // package, and none is running) has no Rexx frame to describe, so the
        // object has no `PACKAGE` or `POSITION` and an empty `PROGRAM`.
        let frameless = unwound.is_some_and(|unwound| {
            unwound.origin.is_none() && unwound.sites.iter().all(|site| site.line().is_none())
        }) && self.running_program().is_none();
        if !frameless && placed {
            let package = self.package_object(origin)?;
            self.roots.activity_mut().push_temp(package);
            entries.push((key::PACKAGE, package));
        }
        // There is no `POSITION` where the frame the package comes from is
        // native, which has no line.
        let reraised = unwound.is_some_and(|unwound| unwound.reraised);
        // A level the condition left with a package of its own was where it
        // was raised, and names the line.
        let packaged_native = native
            && unwound_origin.is_none()
            && self
                .activity
                .native_handles
                .last()
                .is_some_and(|frame| frame.packaged);
        let position = if packaged_native || frameless || !placed {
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
                (None, None) => Some(self.counted(self.activity.clause_state.line())),
            }
        };
        if let Some(position) = position {
            self.roots.activity_mut().push_temp(position);
            entries.push((key::POSITION, position));
        }
        let program = match origin {
            _ if frameless => Vec::new(),
            Package::Program(id) => self.program_display_name(id).to_vec(),
            Package::Rexx => crate::LIBRARY_PACKAGE_NAME.to_vec(),
        };
        if placed {
            let program = self.text_built(program);
            self.roots.activity_mut().push_temp(program);
            entries.push((key::PROGRAM, program));
        }
        let propagated = match unwound.is_some_and(|unwound| unwound.propagated) {
            true => crate::eval::LOGICAL_TRUE,
            false => crate::eval::LOGICAL_FALSE,
        };
        entries.push((key::PROPAGATED, propagated));
        // r[cond.information.object.thrown]
        let thrown = match raised.delivery.marks.thrown() {
            true => crate::eval::LOGICAL_TRUE,
            false => crate::eval::LOGICAL_FALSE,
        };
        entries.push((key::THROWN, thrown));
        self.roots.activity_mut().push_temp(frames);
        entries.push((key::STACKFRAMES, frames));
        self.roots.activity_mut().push_temp(traceback);
        entries.push((key::TRACEBACK, traceback));

        if let Some(rc) = self.activity.pending_rc.take() {
            self.roots.activity_mut().push_temp(rc);
            entries.push((key::RC, rc));
        } else if let Some(rc) = raised.rc.as_deref() {
            let rc = self.text(rc);
            self.roots.activity_mut().push_temp(rc);
            entries.push((key::RC, rc));
        }
        // The same bytes as `RC`, which is why `Raised` carries a flag
        // rather than the value.
        if raised.result_is_rc
            && let Some(rc) = raised.rc.as_deref()
        {
            let result = self.text(rc);
            self.roots.activity_mut().push_temp(result);
            entries.push((key::RESULT, result));
        }
        if syntax {
            let code = match raised.original_code.as_deref() {
                Some(code) => self.text(code),
                None => self.text(format!("{}.{}", raised.number, raised.sub).as_bytes()),
            };
            self.roots.activity_mut().push_temp(code);
            entries.push((key::CODE, code));
            let errortext = raised.message(raised.number, 0);
            let errortext = self.text_built(errortext);
            self.roots.activity_mut().push_temp(errortext);
            entries.push((key::ERRORTEXT, errortext));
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
            entries.push((key::MESSAGE, message));
        }
        // **Rendered bytes, not the object the raise named.** `Raised`
        // carries its substitutions as bytes, so a `RAISE ... ADDITIONAL (an
        // array)` rebuilds an Array of that array's strings rather than
        // handing back the original. Right for `SYNTAX`, whose substitutions
        // are text to begin with; an approximation for `USER`.
        if let Some(result) = self.activity.pending_result.take() {
            self.roots.activity_mut().push_temp(result);
            entries.push((key::RESULT, result));
        }
        match self.activity.pending_additional.take() {
            // The raise's own object, whatever its class.
            Some(object) => {
                self.roots.activity_mut().push_temp(object);
                entries.push((key::ADDITIONAL, object));
            }
            // A `SYNTAX` condition always carries the entry, as the Array its
            // substitutions make -- empty for one raised with none, measured
            // as an `Array` of no items rather than `.NIL`.
            None if syntax => {
                let additional = self.additional_array(&raised.additional);
                self.roots.activity_mut().push_temp(additional);
                entries.push((key::ADDITIONAL, additional));
            }
            None => {}
        }

        let order = key::order(syntax);
        entries.sort_by_key(|(name, _)| order.iter().position(|k| k == name));
        let object = self.store_directory(&entries)?;
        // The condition object an extension raised the condition from keeps
        // every entry the condition does not set
        // (`r[native.calls.condition-object.entries]`).
        if let Some(supplied) = supplied {
            for index in crate::dispatch::hash::store_indexes(self, supplied) {
                let name = self.unsent_string_value_text(index);
                if entries.iter().any(|&(built, _)| built == name.as_slice()) {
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

    /// `conditionobj->copy()`, what `CONDITION('O')` answers.
    pub(crate) fn condition_copy(&mut self, object: ObjRef) -> Result<ObjRef, Failure> {
        let caller = self.caller();
        let copy = self
            .send_message(object, b"COPY", None, &[], caller)?
            .unwrap_or(ObjRef::NIL);
        self.roots.activity_mut().push_temp(copy);
        Ok(copy)
    }

    /// A store-backed `Directory` holding `entries`, put in their order. The
    /// caller roots every value.
    fn store_directory(&mut self, entries: &[(&[u8], ObjRef)]) -> Result<ObjRef, Failure> {
        let class = self
            .classes()
            .lookup("Directory")
            .expect("Directory is a native class");
        let caller = self.caller();
        let object = self
            .send_message(class, b"NEW", None, &[], caller)?
            .expect("Directory~new answers an instance");
        self.roots.activity_mut().push_temp(object);
        for &(name, value) in entries {
            let index = self.text(name);
            self.roots.activity_mut().push_temp(index);
            crate::dispatch::hash::store_insert(self, object, index, value)?;
        }
        Ok(object)
    }

    /// The `STACKFRAMES` and `TRACEBACK` pair, innermost first. Both walk the
    /// same frames: the first holds the `StackFrame` objects and the second
    /// the trace line each one renders as, which is why they print alike and
    /// answer different classes.
    fn condition_frames(
        &mut self,
        native: bool,
        unwound: Option<&Unwound<'_>>,
    ) -> Result<(ObjRef, ObjRef, Option<ObjRef>), Failure> {
        let list_class = self
            .classes()
            .lookup("List")
            .expect("List is a native class");
        // **`NEW` rather than `native_instance`.** A `List` is a
        // `Body::Instance` carrying the class's behaviour, which is what
        // `is_list`'s `class_of_value`/`is_a` pair asks about; a
        // `Body::Native` of class `List` matches no `Primitive` arm and every
        // send to it is refused as "one of the interpreter's own objects".
        // Measured: building them that way refused before the program touched
        // the object at all.
        let frames = self.new_list(list_class)?;
        let lines = self.new_list(list_class)?;
        // `POSITION` is the **innermost frame's** line, not
        // `clause_state.line()`. By the time a raise is trapped from a called
        // routine the clause state has moved to the caller -- 4 for a `RAISE
        // ERROR 5` inside a routine where the caller's own clause is line 2.
        // The frame already carries the right number, so it is read back rather
        // than derived a second way.
        let mut position = None;
        if let Some(unwound) = unwound {
            for &frame in &unwound.frames {
                let caller = self.caller();
                self.send_message(frames, b"APPEND", None, &[Some(frame)], caller)?;
            }
            for site in unwound.sites {
                let mut text = Vec::new();
                site.push_trace_line(&mut text);
                let line = self.text_built(text);
                self.roots.activity_mut().push_temp(line);
                let caller = self.caller();
                self.send_message(lines, b"APPEND", None, &[Some(line)], caller)?;
            }
        }
        let mut levels = crate::dispatch::context::live_levels(self);
        // A native call's own condition leads with its frame even where no
        // activation called it.
        if native
            && let Some(row) = self.activity.native_handles.len().checked_sub(1)
            && !levels.contains(&LiveLevel::Native(row))
        {
            levels.insert(0, LiveLevel::Native(row));
        }
        for level in levels {
            let frame = crate::dispatch::context::build_live_frame(self, level)?;
            self.roots.activity_mut().push_temp(frame);
            let caller = self.caller();
            self.send_message(frames, b"APPEND", None, &[Some(frame)], caller)?;
            let caller = self.caller();
            let line = self
                .send_message(frame, b"TRACELINE", None, &[], caller)?
                .unwrap_or(ObjRef::NIL);
            self.roots.activity_mut().push_temp(line);
            let caller = self.caller();
            self.send_message(lines, b"APPEND", None, &[Some(line)], caller)?;
            if level == LiveLevel::Activation(0) {
                let caller = self.caller();
                position = self.send_message(frame, b"LINE", None, &[], caller)?;
            }
        }
        for frame in crate::dispatch::context::owner_live_frames(self)? {
            let caller = self.caller();
            self.send_message(frames, b"APPEND", None, &[Some(frame)], caller)?;
            let caller = self.caller();
            let line = self
                .send_message(frame, b"TRACELINE", None, &[], caller)?
                .unwrap_or(ObjRef::NIL);
            self.roots.activity_mut().push_temp(line);
            let caller = self.caller();
            self.send_message(lines, b"APPEND", None, &[Some(line)], caller)?;
        }
        Ok((frames, lines, position))
    }

    /// An empty `List`, built the way a program's `.List~new` builds one so
    /// that its body kind and behaviour are the ones the collection methods
    /// expect.
    fn new_list(&mut self, list_class: ObjRef) -> Result<ObjRef, Failure> {
        let caller = self.caller();
        let list = self
            .send_message(list_class, b"NEW", None, &[], caller)?
            .expect("List~new answers an instance");
        self.roots.activity_mut().push_temp(list);
        Ok(list)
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
        let frames = list_entry(self, key::STACKFRAMES)?;
        let traceback = list_entry(self, key::TRACEBACK)?;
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
            interrexx_core::BehaviourId::ARRAY,
            interrexx_core::Body::array(slots),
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

#[cfg(test)]
pub(crate) mod send_lists_observer;

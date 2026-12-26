//! Condition traps and their delivery, `RAISE`, and `SIGNAL`.

mod raise;
pub(crate) use raise::{RaiseLayout, RaisePart};

use super::{
    ActiveCondition, Code, ConditionTrap, Cow, Ended, Entry, Failure, Flow, HandlerExit, Interp,
    Loud, Novalue, Number, ObjRef, PendingTrap, Raise, Raised, Rc, ReplyState, Search, Trap,
    TrappedCondition, body_of, names_no_error, throw_syntax_condition,
};
use crate::error::FailureSite;
use crate::run::interpret::Pause;
use correxxt_parse::ProgramSource;

impl Interp {
    /// `SIGNAL ON`/`OFF` and `CALL ON`/`OFF`, which are one instruction with
    /// one flag between them.
    pub(crate) fn exec_condition_trap(
        &mut self,
        trap: &ConditionTrap,
        call: bool,
    ) -> Result<Flow, Failure> {
        let delayed = self
            .activation()
            .traps
            .get(&trap.condition)
            .is_some_and(|entry| entry.delayed);
        match &trap.label {
            Some(label) => {
                // An arming route of the required-string protocol: a
                // NOSTRING trap is what turns an object with no string value
                // from a rendering into a raise. `ANY` counts, measured --
                // `signal on any` over `say .environment` runs the handler
                // with `CONDITION('C')` `NOSTRING`. See
                // `Interp::reqstr_armed` for why this only ever sets.
                if matches!(&trap.condition[..], b"NOSTRING" | b"ANY") {
                    self.reqstr_armed = true;
                }
                // The same for LOSTDIGITS, which only a `SIGNAL ON` trap
                // takes: measured, `CALL ON ANY` over `1 / 9999999999` does
                // not run its handler.
                if !call && matches!(&trap.condition[..], b"LOSTDIGITS" | b"ANY") {
                    self.lostdigits_armed = true;
                }
                let entry = Trap {
                    call,
                    label: std::rc::Rc::from(label.as_ref()),
                    delayed: false,
                    catch: false,
                };
                self.activation_mut()
                    .traps
                    .insert(trap.condition.clone(), entry);
                // Arming a trap also turns
                // off whatever `::OPTIONS ... SYNTAX` asked for the same
                // condition, so the trap takes it rather than a SYNTAX error
                // preempting the trap. `novalue_trapped` is false because the
                // guard is disarming's alone.
                self.activation_mut()
                    .condition_syntax
                    .disable_for(&trap.condition, !call, false);
            }
            None => {
                self.activation_mut().traps.remove(&trap.condition);
                // Disarming has a second half too, with the one guard
                // that arming's does not: a `NOVALUE` or
                // `ANY` trap still in the table keeps `NOVALUE`'s escalation
                // where it was.
                let traps = &self.activation().traps;
                let novalue_trapped = traps.get(b"NOVALUE".as_slice()).is_some()
                    || traps.get(b"ANY".as_slice()).is_some();
                self.activation_mut().condition_syntax.disable_for(
                    &trap.condition,
                    !call,
                    novalue_trapped,
                );
            }
        }
        if delayed {
            return self.release_delayed(&trap.condition, trap.label.is_some(), call);
        }
        Ok(Flow::Next)
    }

    /// What rexxref (`condtra.xml`, CALL ON) does with the conditions held
    /// for the delayed trap `key` once a trap instruction for it has been
    /// processed: after `CALL ON` each handler is called, after `SIGNAL ON`
    /// the first is signalled with the object it was raised with, and after
    /// `CALL OFF` or `SIGNAL OFF` each takes its default action, which only
    /// `HALT`'s reports.
    #[cold]
    #[inline(never)]
    fn release_delayed(&mut self, key: &[u8], on: bool, call: bool) -> Result<Flow, Failure> {
        let Some(delayed) = self.delayed_trap_mut(key) else {
            return Ok(Flow::Next);
        };
        let held = std::mem::take(&mut delayed.held);
        match (on, call) {
            (true, true) => {
                let here = self.activation().id;
                for mut pending in held {
                    pending.activation = here;
                    pending.fragment_depth = self.activity.fragment_depth;
                    pending.boundary = crate::TrapBoundary::Current;
                    self.activity.pending_traps.push_back(pending);
                }
                Ok(Flow::Next)
            }
            (true, false) => {
                let Some(pending) = held.into_iter().next() else {
                    return Ok(Flow::Next);
                };
                let mut raised = Raised::condition(condition_name(&pending.condition));
                raised.rc = pending.rc;
                raised.description = pending.description;
                match pending.object {
                    Some(object) => {
                        self.activity.reraised_object = Some(object);
                        raised.delivery.held = true;
                    }
                    None => {
                        raised.position =
                            u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
                    }
                }
                Err(raised.into())
            }
            (false, _) if held.iter().any(|pending| *pending.condition == *b"HALT") => {
                Err(Raised::halt().into())
            }
            (false, _) => Ok(Flow::Next),
        }
    }

    /// Moves into `held` each condition queued for the running activation's
    /// trap `key` since `queued_before`, while that trap was delayed: a `RAISE
    /// ... RETURN` in the handler offers its condition to this activation. A
    /// condition [`ignored_while_delayed`] is dropped instead.
    #[cold]
    #[inline(never)]
    fn take_queued_for_delayed(
        &mut self,
        queued_before: usize,
        key: &[u8],
        held: &mut Vec<PendingTrap>,
    ) {
        let here = self.activation().id;
        let depth = self.activity.fragment_depth;
        let mut row = queued_before;
        while row < self.activity.pending_traps.len() {
            let pending = &self.activity.pending_traps[row];
            let matches = !pending.request
                && pending.activation == here
                && pending.fragment_depth == depth
                && (*pending.condition == *key
                    || (key == b"ANY"
                        && self.activation().traps.get(&pending.condition).is_none()));
            if matches && let Some(pending) = self.activity.pending_traps.remove(row) {
                if !ignored_while_delayed(&pending.condition) {
                    held.push(pending);
                }
            } else {
                row += 1;
            }
        }
    }

    /// Holds `pending`, whose trap is delayed, for the innermost delayed trap
    /// it matches; a condition [`ignored_while_delayed`] is dropped instead.
    #[cold]
    #[inline(never)]
    fn hold_delayed(&mut self, pending: PendingTrap) {
        if ignored_while_delayed(&pending.condition) {
            return;
        }
        let key: &[u8] = match self
            .trap_frame()
            .is_some_and(|frame| frame.traps.get(&pending.condition).is_some())
        {
            true => &pending.condition,
            false => b"ANY",
        };
        let key: Box<[u8]> = key.into();
        if let Some(delayed) = self.delayed_trap_mut(&key) {
            delayed.held.push(pending);
        }
    }

    /// The innermost activation's trap `key` delayed while its handler runs.
    fn delayed_trap_mut(&mut self, key: &[u8]) -> Option<&mut crate::DelayedTrap> {
        let activity = &mut self.activity;
        activity
            .running
            .as_deref_mut()
            .into_iter()
            .chain(activity.suspended.iter_mut().rev().map(Box::as_mut))
            .filter_map(|activation| activation.cold.as_deref_mut()?.delayed.as_mut())
            .find(|delayed| *delayed.key == *key)
    }

    /// The trap the running activation has enabled for `condition`, if any.
    pub(crate) fn trap_for(&self, condition: &[u8]) -> Option<Trap> {
        let frame = self.trap_frame()?;
        if ignored_in_debug_pause(frame, condition) {
            return None;
        }
        // A delayed trap is answered too: its condition queues as for any
        // `CALL ON` trap, and its delivery holds it (`Interp::hold_delayed`).
        trap_in_force(frame, condition).map(|held| held.trap.clone())
    }

    /// Raises `NOTREADY` for the stream named `name` -- the name **as the
    /// program wrote it**, which is what `CONDITION('D')` answers.
    ///
    /// Three outcomes, all measured. A `SIGNAL ON` trap takes it
    /// as a failure, so the raising clause is abandoned. A `CALL ON` trap
    /// queues it against the running activation, and `leave_clause` runs the
    /// handler once the clause finishes -- measured, the clause prints its
    /// own empty value first and the next clause runs after the handler.
    /// Untrapped it is silent unless `::OPTIONS NOTREADY SYNTAX` is in force,
    /// which makes it 98.974 at rc 158.
    ///
    /// **The caller answers normally after `Ok`**: a raise never changes what
    /// the failing call returns -- the residual, `1`, or the null string.
    /// The condition object carries `stream` as `ADDITIONAL` and `result`, the
    /// value the caller answers, as `RESULT`.
    pub(crate) fn raise_notready(
        &mut self,
        name: &[u8],
        stream: ObjRef,
        result: ObjRef,
    ) -> Result<(), Failure> {
        // A native `LINEIN` the input reader sent runs in the reader's own
        // activation.
        let running = self.running_activation().map(|activation| activation.id);
        if self.input_dispatcher_takes(running) {
            return Ok(());
        }
        if let Some(write) = &mut self.activity.target_write
            && Some(write.writer) == running
        {
            write
                .refused
                .push(crate::command::environments::RefusedWrite {
                    name: name.to_vec(),
                    stream,
                    result,
                });
            return Ok(());
        }
        // One `Raised` for both branches, so the queued form can build its
        // condition object here rather than at delivery.
        let raised = Raised {
            description: Some(name.to_vec()),
            ..Raised::condition(Cow::Borrowed("NOTREADY"))
        };
        let trapping = self
            .trap_frame()
            .map_or(self.activation().id, |activation| activation.id);
        match self.trap_or_catch_for(b"NOTREADY", crate::ir::drive::RaisedCode::None) {
            // Raised again while its handler runs, the trap being delayed. One
            // raised while an earlier one is only queued is held as well, and
            // calls the handler again (`r[cond.traps.delay]`, upstream bug
            // #2084).
            Some(trap) if trap.call && trap.delayed => Ok(()),
            Some(trap) if trap.call => {
                self.activity.pending_additional = Some(stream);
                self.activity.pending_result = Some(result);
                let object = self.build_condition_object(&raised, Some(true))?;
                self.activity.native_frames_owed.push(object);
                self.activity.pending_traps.push_back(PendingTrap {
                    condition: b"NOTREADY".as_slice().into(),
                    rc: None,
                    description: Some(name.to_vec()),
                    object: Some(object),
                    // The activation whose table matched, not its caller: a
                    // native method raises inside the clause that sent to it,
                    // and that clause is still running. Under a non-continuing
                    // `FORWARD` that is the frame beneath the forwarding
                    // phantoms. The routine-return path queues against the
                    // caller because its own activation is being popped;
                    // nothing is popped here.
                    activation: trapping,
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    wakes_socket: false,
                    fragment_depth: self.activity.fragment_depth,
                    trace_failure: None,
                });
                Ok(())
            }
            Some(_) => {
                self.activity.pending_additional = Some(stream);
                self.activity.pending_result = Some(result);
                Err(Raised {
                    description: Some(name.to_vec()),
                    ..Raised::condition(Cow::Borrowed("NOTREADY"))
                }
                .into())
            }
            None => {
                if self.condition_raises_syntax(b"NOTREADY") {
                    return Err(Raised::notready_syntax(name).into());
                }
                Ok(())
            }
        }
    }

    /// Turns an uninitialised variable read into a `NOVALUE` condition --
    /// but only when this activation has a `NOVALUE` trap that could take
    /// it -- or into the failure of the `.local~novalue` hook the read sent.
    #[inline(always)]
    pub(crate) fn novalue_check(&self, novalue: Novalue, read: ObjRef) -> Result<(), Failure> {
        if novalue == Novalue::Set {
            return Ok(());
        }
        self.novalue_raised(read)
    }

    /// [`Interp::novalue_check`]'s uninitialised half: what the read's
    /// `.local~novalue` hook came to where the read sent it, and otherwise
    /// whether the setting in force turns this read into a raised `NOVALUE`,
    /// into `::OPTIONS NOVALUE SYNTAX`'s 98.986, or into neither -- the
    /// derived name `read_at` already produced.
    #[cold]
    #[inline(never)]
    fn novalue_raised(&self, read: ObjRef) -> Result<(), Failure> {
        if let Some(hooked) = self.novalue_hooked.take() {
            return hooked;
        }
        if self
            .trap_or_catch_for(b"NOVALUE", crate::ir::drive::RaisedCode::None)
            .is_none_or(|trap| trap.call)
        {
            if self.condition_raises_syntax(b"NOVALUE") {
                return Err(Raised::unassigned_variable(&self.derived_name_text(read)).into());
            }
            return Ok(());
        }
        // The variable's own derived name, which `CONDITION('D')` and the
        // condition object's `DESCRIPTION` both report: `ZZUNDEF` for `say
        // zzundef` under `SIGNAL ON NOVALUE`. `derived_name_text` is the same
        // value the `::OPTIONS NOVALUE SYNTAX` branch above already builds;
        // leaving it off here is what made both answer empty.
        let mut raised = Raised::condition(Cow::Borrowed("NOVALUE"));
        raised.description = Some(self.derived_name_text(read));
        Err(raised.into())
    }

    /// The value of an uninitialised read whose derived name is `derived`, in
    /// this order: where `::OPTIONS NOVALUE SYNTAX` is about to raise 98.986,
    /// `derived`; otherwise the `.local~novalue` hook's answer, or `derived`
    /// where it answers none. The read is still [`Novalue::Unset`]: where the
    /// hook answered or failed, that outcome waits in `Interp::novalue_hooked`
    /// for the `novalue_check` after the read.
    #[cold]
    #[inline(never)]
    pub(crate) fn novalue_answer(&mut self, derived: ObjRef) -> ObjRef {
        let syntax = self
            .trap_or_catch_for(b"NOVALUE", crate::ir::drive::RaisedCode::None)
            .is_none_or(|trap| trap.call)
            && self.condition_raises_syntax(b"NOVALUE");
        if syntax {
            return derived;
        }
        match self.novalue_hook(derived) {
            Ok(Some(value)) => {
                self.novalue_hooked.set(Some(Ok(())));
                value
            }
            // The `NOVALUE` exit's pass, once the hook has answered none: a value it gives is
            // the variable's from then on.
            Ok(None) if self.exits.is_some() => match self.novalue_exit(derived) {
                Ok(Some(value)) => {
                    let value = value.unwrap_or(ObjRef::NIL);
                    let name = self.derived_name_text(derived);
                    self.assign_by_name(&name, value);
                    self.novalue_hooked.set(Some(Ok(())));
                    value
                }
                Ok(None) => derived,
                Err(failure) => {
                    self.novalue_hooked.set(Some(Err(failure)));
                    derived
                }
            },
            Ok(None) => derived,
            Err(failure) => {
                self.novalue_hooked.set(Some(Err(failure)));
                derived
            }
        }
    }

    /// The object `.local` holds under `NOVALUE`, sent `NOVALUE` with the
    /// uninitialised variable's derived name: an answer other than `.nil` is
    /// the read's value, and the variable stays unset.
    fn novalue_hook(&mut self, read: ObjRef) -> Result<Option<ObjRef>, Failure> {
        let Some(handler) = self.local_route(b"NOVALUE")? else {
            return Ok(None);
        };
        self.roots.activity_mut().push_temp(read);
        let caller = self.caller();
        let answer = pinned!(
            self,
            crate::pinning::PinKind::NovalueHook,
            self.send_message(handler, b"NOVALUE", None, &[Some(read)], caller)
        )?;
        Ok(answer.filter(|value| *value != ObjRef::NIL))
    }

    /// The bytes of the derived name an uninitialised read answered.
    fn derived_name_text(&self, read: ObjRef) -> Vec<u8> {
        match read.decode() {
            correxxt_core::Decoded::Text(inline) => inline.to_vec(),
            correxxt_core::Decoded::Heap { .. } => {
                match self.heap.get(read).map(|object| &object.body) {
                    Some(correxxt_core::Body::Text { bytes, .. }) => bytes.to_vec(),
                    other => {
                        debug_assert!(
                            false,
                            "an uninitialised read answered something other than a string: {other:?}"
                        );
                        Vec::new()
                    }
                }
            }
            other => {
                debug_assert!(
                    false,
                    "an uninitialised read answered something other than a string: {other:?}"
                );
                Vec::new()
            }
        }
    }

    /// Raises LOSTDIGITS where `operand` carries more digits than the
    /// precision in force: to a `SIGNAL ON` trap, else as 98.972 where
    /// `::OPTIONS LOSTDIGITS SYNTAX` is in force.
    #[inline(always)]
    pub(crate) fn lostdigits_check(
        &mut self,
        operand: &Number,
        value: ObjRef,
    ) -> Result<(), Failure> {
        if !self.lostdigits_armed {
            return Ok(());
        }
        self.lostdigits_raise(operand, value)
    }

    /// The two-operand form, so an operator pays the gate once.
    #[inline(always)]
    pub(crate) fn lostdigits_check2(
        &mut self,
        left: &Number,
        left_value: ObjRef,
        right: &Number,
        right_value: ObjRef,
    ) -> Result<(), Failure> {
        if !self.lostdigits_armed {
            return Ok(());
        }
        self.lostdigits_raise(left, left_value)?;
        self.lostdigits_raise(right, right_value)
    }

    /// The comparison form. A numeric comparison is a subtraction carried out
    /// at DIGITS minus FUZZ (rexxref, "Numeric Comparisons"), so under FUZZ
    /// each operand is checked again at that precision, whatever the signs.
    #[inline(always)]
    pub(crate) fn lostdigits_check_compare(
        &mut self,
        left: &Number,
        left_value: ObjRef,
        right: &Number,
        right_value: ObjRef,
        fuzz: u64,
    ) -> Result<(), Failure> {
        if !self.lostdigits_armed {
            return Ok(());
        }
        self.lostdigits_raise(left, left_value)?;
        self.lostdigits_raise(right, right_value)?;
        if fuzz == 0 {
            return Ok(());
        }
        self.lostdigits_fuzz_raise(
            left,
            |interp| interp.unsent_string_value_text(left_value),
            right,
            |interp| interp.unsent_string_value_text(right_value),
            fuzz,
        )
    }

    /// The FUZZ half of [`Interp::lostdigits_check_compare`], for a caller
    /// whose operands carry no object: a `MAX` or `MIN` candidate and the
    /// answer so far, or a controlled loop's variable and its `TO` bound.
    pub(crate) fn lostdigits_check_fuzz(
        &mut self,
        left: &Number,
        left_text: impl FnOnce(&mut Self) -> Vec<u8>,
        right: &Number,
        right_text: impl FnOnce(&mut Self) -> Vec<u8>,
        fuzz: u64,
    ) -> Result<(), Failure> {
        if !self.lostdigits_armed || fuzz == 0 {
            return Ok(());
        }
        self.lostdigits_fuzz_raise(left, left_text, right, right_text, fuzz)
    }

    #[cold]
    #[inline(never)]
    fn lostdigits_fuzz_raise(
        &mut self,
        left: &Number,
        left_text: impl FnOnce(&mut Self) -> Vec<u8>,
        right: &Number,
        right_text: impl FnOnce(&mut Self) -> Vec<u8>,
        fuzz: u64,
    ) -> Result<(), Failure> {
        let digits = self.numeric_settings().digits().saturating_sub(fuzz);
        self.lostdigits_raise_at(left, digits, left_text)?;
        self.lostdigits_raise_at(right, digits, right_text)
    }

    /// [`Interp::lostdigits_check`] with the condition's description from
    /// `description`, which runs only for a raise.
    pub(crate) fn lostdigits_check_with(
        &mut self,
        operand: &Number,
        description: impl FnOnce(&mut Self) -> Vec<u8>,
    ) -> Result<(), Failure> {
        if !self.lostdigits_armed {
            return Ok(());
        }
        self.lostdigits_raise_with(operand, description)
    }

    /// [`Interp::lostdigits_check`]'s armed half. The description is the
    /// operand as written: measured, `' 1111111111 ' + 1` names
    /// `' 1111111111 '` with its blanks.
    #[cold]
    #[inline(never)]
    fn lostdigits_raise(&mut self, operand: &Number, value: ObjRef) -> Result<(), Failure> {
        self.lostdigits_raise_with(operand, |interp| interp.unsent_string_value_text(value))
    }

    /// The operand's own digit count, then the trap, then the per-activation
    /// setting; `description` renders the operand only once one of them takes
    /// it.
    fn lostdigits_raise_with(
        &mut self,
        operand: &Number,
        description: impl FnOnce(&mut Self) -> Vec<u8>,
    ) -> Result<(), Failure> {
        let digits = self.numeric_settings().digits();
        self.lostdigits_raise_at(operand, digits, description)
    }

    /// [`Interp::lostdigits_raise_with`] against `digits` rather than the
    /// setting in force.
    fn lostdigits_raise_at(
        &mut self,
        operand: &Number,
        digits: u64,
        description: impl FnOnce(&mut Self) -> Vec<u8>,
    ) -> Result<(), Failure> {
        let digits = usize::try_from(digits).unwrap_or(usize::MAX);
        if operand.digit_count() <= digits {
            return Ok(());
        }
        if self
            .trap_or_catch_for(b"LOSTDIGITS", crate::ir::drive::RaisedCode::None)
            .is_some_and(|trap| !trap.call)
        {
            let text = description(self);
            return Err(Raised {
                description: Some(text),
                ..Raised::condition(Cow::Borrowed("LOSTDIGITS"))
            }
            .into());
        }
        if self.condition_raises_syntax(b"LOSTDIGITS") {
            let text = description(self);
            return Err(Raised::lostdigits(&text).into());
        }
        Ok(())
    }

    /// Offers a failure escaping the running activation to that activation's
    /// trap table, and either transfers control or hands the failure back to
    /// keep unwinding.
    pub(crate) fn offer_to_trap(&mut self, failure: Failure) -> Result<Flow, Failure> {
        // A trap the condition took before the FINALLY clauses it left ran
        // takes it now, from outside the table, whatever traps the clauses
        // set (`r[instr.finally.replace]`).
        let mut failure = failure;
        let mut claim = match &mut failure {
            Failure::Raised(raised) => self.release_claimed_trap(raised),
            _ => None,
        };
        let offered = self.offer_to_trap_with(failure, &mut claim);
        if let Some(claim) = claim {
            self.unclaim_trap(claim);
        }
        offered
    }

    /// [`Interp::offer_to_trap`], with the trap the failure claimed, if it
    /// did, which it takes where a trap of this activation would.
    fn offer_to_trap_with(
        &mut self,
        failure: Failure,
        claim: &mut Option<crate::ir::drive::ClaimedTrap>,
    ) -> Result<Flow, Failure> {
        let Failure::Raised(raised) = &failure else {
            return Err(failure);
        };
        if let Some(replaced) = self.notify_slot_failure(raised) {
            if let Some(claim) = claim.take() {
                self.unclaim_trap(claim);
            }
            return self.offer_to_trap(replaced);
        }
        match raised.delivery.search {
            Search::Here => {}
            // One level up, and this is that level's turn to decline. The
            // rewrite is what makes the *next* loop out offer it: without
            // it, `Caller` would skip every activation rather than one.
            Search::Caller => {
                let Failure::Raised(mut raised) = failure else {
                    unreachable!("matched Failure::Raised immediately above")
                };
                raised.delivery.search = Search::Here;
                return Err(Failure::Raised(raised));
            }
            // an internal call hands the raise to its parent, and the first
            // activation that is not one raises it, from there outward.
            Search::Top if self.activation().entry == Entry::InternalCall => return Err(failure),
            Search::Top => {
                let Failure::Raised(mut raised) = failure else {
                    unreachable!("matched Failure::Raised immediately above")
                };
                raised.delivery.search = Search::Here;
                return self.offer_to_trap_with(Failure::Raised(raised), claim);
            }
            Search::AboveTop if self.activation().entry == Entry::InternalCall => {
                return Err(failure);
            }
            Search::AboveTop => {
                let Failure::Raised(mut raised) = failure else {
                    unreachable!("matched Failure::Raised immediately above")
                };
                raised.delivery.search = Search::Here;
                return Err(Failure::Raised(raised));
            }
            Search::Nobody => return Err(failure),
        }
        // A phantom does not trap: whether the activation is forwarded is
        // checked before any trap table is looked at, and this crate reaches
        // the frame it drills to by declining here and letting the failure
        // leave this activation. [`Interp::trap_for`] does the drilling for the
        // callers that ask whether a condition would be trapped at all, which
        // is the same question the trap test answers.
        if self
            .running_activation()
            .is_some_and(|a| a.flags.forwarded())
        {
            return Err(failure);
        }
        // It passes the traps of the internal routines between the one that
        // raised it and the CATCH clause that takes it.
        if raised.delivery.marks.passes_traps() && self.activation().entry == Entry::InternalCall {
            return Err(failure);
        }
        // An active CATCH clause of this activation, or of a caller, takes it
        // where the failure reaches that block (`r[instr.catch.precedence]`).
        // A claimed trap is out of the table already.
        let claimed = claim.take().map(|claim| claim.trap);
        let from_claim = claimed.is_some();
        let trap = match claimed {
            Some(trap) => trap,
            None => {
                let code = crate::ir::drive::RaisedCode::of(raised);
                let searched = self.resolve_catch(code, &[], |interp| {
                    interp.signal_or_catch_for(raised.condition.as_bytes(), code)
                });
                match searched {
                    Ok(Some(trap)) => trap,
                    Ok(None) => return Err(failure),
                    // A condition `==` raised replaces this one
                    // (`r[instr.catch.code.object]`).
                    Err(replaced) => return self.offer_to_trap(replaced),
                }
            }
        };
        if trap.call || trap.catch {
            let mut failure = failure;
            if let Failure::Raised(raised) = &mut failure {
                raised.delivery.marks.set_passes_traps(trap.catch);
            }
            return Err(failure);
        }
        // Resolved **before** anything is cleared or removed, because a label
        // that does not exist is not a trap that fired: `signal on syntax name
        // nosuchlabel` with `say 1/0` on line 3 reports `Error 16.1 Label
        // "NOSUCHLABEL" not found` against line 3 -- the raising clause's own
        // site, which is still the one `Op::Clause`'s region recorded a moment
        // ago and which the clearing below would have thrown away. `SIGNAL ON`
        // turns the trap off before it raises 16.1, so the 16.1 is offered to
        // this same table: `signal on novalue` with no `NOVALUE:` label is
        // trapped by `signal on syntax` at the raising clause (defect 1877).
        let target = match self.resolve_signal_target(&trap.label) {
            Ok(target) => target,
            Err(missing) => {
                // A thrown `HALT` that meets the trap calls the halt exit's
                // clear before the 16.1, as one a trap takes does
                // (`take_trapped_condition`): on the oracle (r13624),
                // `signal on halt name nolab; throw halt` prints the clear and
                // then reports 16.1, in the same activation and from a
                // `::routine`.
                if raised.delivery.marks.thrown() {
                    self.clear_taken_halt(raised.condition.as_bytes())?;
                }
                // The 16.1 is raised here, at the raising clause of the Rexx
                // level holding the trap: nothing of the condition that found
                // the trap, nor of the levels it left, belongs to it.
                let site = self.activity.failure_site.take();
                self.clear_failure_levels();
                self.activity.failure_site = site;
                self.activity.pending_additional = None;
                self.activity.pending_result = None;
                self.activity.pending_description = None;
                self.activity.pending_rc = None;
                self.activity.pending_entries = None;
                if !from_claim {
                    self.remove_fired_trap(raised.condition.as_bytes());
                }
                return self.offer_to_trap(missing);
            }
        };
        let Failure::Raised(raised) = failure else {
            unreachable!("matched Failure::Raised immediately above")
        };
        // Only the entry that fired goes off; a specific trap leaves ANY
        // on. A FINALLY claim has already removed its entry.
        let fired = (!from_claim).then(|| raised.condition.as_bytes().to_vec());
        match self.take_trapped_condition(raised, false, fired.as_deref(), None) {
            Ok(Some(exit)) => Ok(Flow::Exit(exit)),
            Ok(None) => Ok(Flow::Signal(target)),
            Err(failure) if fired.is_some() => self.offer_to_trap(failure),
            Err(failure) => Err(failure),
        }
    }

    /// Removes the running activation's trap that `trap_for` finds for
    /// `condition`: its own entry where it has one, else `ANY`.
    fn remove_fired_trap(&mut self, condition: &[u8]) {
        let traps = &mut self.activation_mut().traps;
        match traps.get(condition) {
            Some(_) => traps.remove(condition),
            None => traps.remove(b"ANY".as_slice()),
        };
    }

    /// Whether a trap or a CATCH clause of the running activation may take
    /// `raised` where it is now, rather than the levels it is still to
    /// leave: [`Interp::offer_to_trap`]'s search, without its rewrites.
    pub(crate) fn offered_here(&self, raised: &Raised) -> bool {
        let here = match raised.delivery.search {
            Search::Here => true,
            Search::Top => self.activation().entry != Entry::InternalCall,
            Search::Caller | Search::AboveTop | Search::Nobody => false,
        };
        here && !self
            .running_activation()
            .is_some_and(|a| a.flags.forwarded())
    }

    /// `raised`, taken by a CATCH clause of the running activation: what
    /// taking it by a `SIGNAL ON` trap does, with `CATCH` as the condition
    /// object's `INSTRUCTION` (`r[instr.catch.information]`). `Some` with the
    /// program's exit value where a `CALL ON` handler the raising clause owed
    /// ended it.
    pub(crate) fn take_caught_condition(
        &mut self,
        raised: Box<Raised>,
        clause: CatchOpening<'_, '_>,
    ) -> Result<Option<Option<ObjRef>>, Failure> {
        self.take_trapped_condition(raised, true, None, Some(clause))
    }

    /// [`Interp::take_trapped_condition_in_frame`] in a temps frame of its own,
    /// closed on every way out. The level that takes the condition goes on
    /// running, so a temp left on its frame would hold the condition's objects
    /// until the level ends, one set for each condition a loop takes.
    ///
    /// Nothing that leaves needs the frame. The activation holds the condition
    /// object and the variable pool `RC`; a handler's exit value is not held by
    /// this frame either, and its receiver roots it as it does any `EXIT`'s; and
    /// a failure's objects are in the activity's own fields, which are roots.
    fn take_trapped_condition(
        &mut self,
        raised: Box<Raised>,
        catch: bool,
        fired: Option<&[u8]>,
        opening: Option<CatchOpening<'_, '_>>,
    ) -> Result<Option<Option<ObjRef>>, Failure> {
        let frame = self.roots.activity_mut().push_frame();
        let taken = self.take_trapped_condition_in_frame(raised, catch, fired, opening);
        self.roots.activity_mut().pop_frame(frame);
        taken
    }

    /// The condition information a trap that fired, or a CATCH clause, sets
    /// from `raised`. `fired` names the trap of the running activation that
    /// answered, which is removed once the `CALL ON` routines the clause owes
    /// have run and have not failed.
    fn take_trapped_condition_in_frame(
        &mut self,
        mut raised: Box<Raised>,
        catch: bool,
        fired: Option<&[u8]>,
        opening: Option<CatchOpening<'_, '_>>,
    ) -> Result<Option<Option<ObjRef>>, Failure> {
        raised.delivery.marks.set_passes_traps(false);
        // A thrown `HALT` calls the halt exit's clear at each level that
        // takes it, before anything of the taking is done, as a `RAISE`d one
        // its caller takes does at the raise. Measured on the oracle
        // (r13624) with the `haltclear` driver: taken in the same activation,
        // by an internal routine's caller, by a `::routine`'s caller and two
        // levels up, by a trap or a CATCH clause, once each time and again
        // where a `THROW PROPAGATE` has the next level take it.
        if raised.delivery.marks.thrown() {
            self.clear_taken_halt(raised.condition.as_bytes())?;
        }
        // **Inherited item I11, and the reason it is this task's.** Both
        // halves of the echo stack are dropped: a trapped condition prints
        // no report at all, so the sites it accumulated must not survive to
        // be printed against a *later*, untrapped one. Measured -- `say 1/0`
        // trapped on line 3 and `say 2/0` untrapped on line 8 inside the
        // handler reports line 8, alone, and a version that kept the first
        // site reports line 3.
        let site = self.activity.failure_site.take();
        // The clauses inside a CATCH clause's block are what runs once it
        // takes the condition, and the `CALL ON` handlers the failing clause
        // queued run at their indentation, called from the failing clause
        // echoed at it (`r[instr.catch.handlers]`).
        let catch_indent =
            opening.map(|opening| self.printed_indent(opening.code, opening.index) + 2);
        let caller = match catch_indent {
            Some(indent) => site.clone().map(|site| site.at_indent(indent)),
            None => site.clone(),
        };
        let sites = std::mem::take(&mut self.activity.failure_sites);
        let frames = std::mem::take(&mut self.activity.failure_frames);
        for &frame in &frames {
            self.roots.activity_mut().push_temp(frame);
        }
        self.activity.failure_frame = None;
        let origin = self.activity.failure_origin.take();
        self.hold_origin_package(origin);
        let propagated = std::mem::take(&mut self.activity.failure_propagated);
        let propagated = match catch {
            true => propagated.routine,
            false => propagated.level,
        };
        let reraised = std::mem::take(&mut self.activity.failure_reraised);
        self.activity.propagate_absorb = 0;
        // A propagated condition trapped here is reported by nothing, so a
        // later untrapped one must not show its `TRACEBACK`.
        self.activity.traceback_object = None;
        self.set_sigl(self.activity.clause_state.line());
        let rc = raised.rc.as_ref().map(|rc| {
            // A `RAISE` that named an object for `RC` holds it for the
            // condition object, and the variable has that object.
            let value = match self.activity.pending_rc {
                Some(object) => object,
                None => self.text(rc),
            };
            self.roots.activity_mut().push_temp(value);
            value
        });
        // A SIGNAL trap that fired sets `RC` when control goes to its label,
        // after the routines the clause owes have run, so they see the `RC`
        // it had before (r[cond.traps.signal.call]). A CATCH clause's
        // handlers see the condition's.
        if let Some(value) = rc.filter(|_| fired.is_none()) {
            self.assign_by_name(b"RC", value);
        }
        // What `CONDITION()` reports for the rest of this activation, kept
        // apart from `active_condition` below, which carries the echo sites
        // `RAISE PROPAGATE` puts back.
        // Built here, on the raising clause, because everything in it is a
        // raise-time fact: `POSITION` is the innermost level's line and
        // `STACKFRAMES` the levels left above the stack as it stands now.
        let unwound = crate::condition::Unwound {
            sites: &sites,
            frames,
            origin,
            propagated,
            reraised,
        };
        let object = match self.activity.reraised_object.take() {
            Some(object) if raised.delivery.held => {
                // In the object already, where the raise named one.
                self.activity.pending_rc = None;
                self.trap_held_condition_object(object)?
            }
            // A thrown condition raised again elsewhere, as a message's
            // `RESULT` does, is positioned where it is raised again; one that
            // `THROW PROPAGATE` passed on keeps its position.
            Some(object) if raised.delivery.marks.thrown() && unwound.reraised => {
                self.trap_reraised_condition_object(object, unwound.origin)?
            }
            Some(object) if raised.delivery.marks.thrown() => {
                self.trap_thrown_condition_object(object, unwound.propagated)?
            }
            // Any other condition is re-raised with the
            // object it was built with, where a SYNTAX condition's position
            // moves to this level.
            Some(object) if raised.condition != "SYNTAX" => {
                self.trap_propagated_condition_object(object)?
            }
            Some(object) => self.trap_reraised_condition_object(object, unwound.origin)?,
            None => self.build_trapped_condition_object(&raised, &unwound)?,
        };
        // The object describes this level at the clause that raised the
        // condition, at that clause's indentation; only then does the CATCH
        // clause's own indentation take over (`r[instr.catch.frames]`).
        if let Some(indent) = catch_indent {
            self.activity.clause_state.current_value_indent = indent;
        }
        raised.delivery.held = false;
        if catch {
            let instruction = self.text(b"CATCH");
            self.condition_put(object, b"INSTRUCTION", instruction)?;
        }
        self.attach_trapped_condition(object);
        self.activation_mut()
            .replace_condition(Some(TrappedCondition {
                name: raised.condition.as_bytes().into(),
                call: false,
                description: raised.description.clone(),
                object: Some(object),
            }));
        // What a later `RAISE PROPAGATE` re-raises. See `exec_raise_
        // propagate` for what is and is not measured about it.
        let replied = self.activation().reply != ReplyState::None;
        self.activation_mut().cold_mut().active_condition = Some(Rc::new(ActiveCondition {
            raised: *raised,
            site,
            sites,
            replied,
        }));
        // The trapping level decides where pending calls are due. A SIGNAL
        // takes control immediately. A CATCH can still owe the boundary of
        // the failed clause, unless a previous handler initiated the transfer.
        // The trapped condition takes the place of a heap-limit raise the
        // clause owes (r[env.invocation.heap-limit.raise]), which would
        // otherwise fall on the handler's first clause, past this trap. The
        // collection that found the heap past its limit may have run while
        // the condition object was being built.
        if self.heap_over_limit && self.running_user_program() {
            self.heap_limit_raised();
        }
        // The handlers run as called from the failed clause: an error one of
        // them raises that nothing takes has that clause as the handler's
        // caller in its traceback, as on the FINALLY path
        // (`r[instr.catch.handlers]`). A CATCH clause starts before they
        // run: it is traced, and paused after in interactive tracing, ahead of
        // them (`r[instr.catch.trace]`).
        let delayed = self.activity.pending_traps.iter().any(|pending| {
            pending.activation == self.activation().id
                && pending.fragment_depth == self.activity.fragment_depth
                && pending.boundary == crate::TrapBoundary::AfterTransfer
        });
        let opens = opening.is_some() && !delayed && self.owes_pending_handler();
        let opened = match opening {
            Some(opening) if opens => self.open_catch_clause(opening),
            _ => Ok(()),
        };
        // What the clause was echoed and paused with is held aside while the
        // handlers run, as a CATCH clause of a handler's own opens the same
        // way and must not take it. A handler that fails leaves the clause
        // unopened, and what it held is not owed to the next condition that
        // clause takes.
        let held = opens.then(|| {
            (
                self.activity.catch_echoed.take(),
                self.activity.catch_paused.take(),
            )
        });
        // A SIGNAL trap transfers immediately. Its first completed clause
        // delivers the calls that remain pending at this activation.
        let delivered = opened.and_then(|()| {
            if catch && !delayed {
                self.deliver_pending(false)
            } else {
                self.defer_pending_calls();
                Ok(None)
            }
        });
        if delivered.is_ok() {
            if let Some((echoed, paused)) = held {
                self.activity.catch_echoed = echoed;
                self.activity.catch_paused = paused;
            }
            if let Some(condition) = fired {
                self.remove_fired_trap(condition);
            }
            // A routine that the trap's clause owed may have set `SIGL` and
            // `RC`: a SIGNAL trap's label sees the line of that clause and
            // the condition's `RC` (r[cond.traps.signal.call]).
            if !catch {
                self.set_sigl(self.activity.clause_state.line());
                if let Some(value) = rc {
                    self.assign_by_name(b"RC", value);
                }
            }
        }
        match delivered {
            Ok(Some(exit)) => Ok(Some(exit.value())),
            Ok(None) => Ok(None),
            Err(failure) => {
                if self.activity.failure_site.is_none() {
                    self.activity.failure_site = caller;
                }
                Err(failure)
            }
        }
    }

    /// Whether a `CALL ON` handler is owed to the running activation at this
    /// boundary: a condition [`Interp::deliver_pending`] would deliver here.
    fn owes_pending_handler(&self) -> bool {
        let here = self.activation().id;
        let depth = self.activity.fragment_depth;
        self.activity.pending_traps.iter().any(|pending| {
            pending.activation == here && pending.fragment_depth == depth && !pending.request
        })
    }

    /// Echoes the CATCH clause that took a condition, and takes the pause
    /// interactive tracing owes after it, where the clause starts, which is
    /// before the `CALL ON` handlers the failing clause queued run. The
    /// clause's own opening then echoes nothing and answers what the pause
    /// answered ([`Interp::take_catch_echo`], [`Interp::take_catch_pause`]).
    fn open_catch_clause(&mut self, opening: CatchOpening<'_, '_>) -> Result<(), Failure> {
        let CatchOpening {
            code,
            source,
            index,
        } = opening;
        let Some(instruction) = code.body.instructions.get(index) else {
            return Ok(());
        };
        let here = self.activation().id;
        self.echo_clause_early(code, source, index);
        if self.traced_mode().debug {
            // `=` there runs nothing again: the handlers are what follows.
            let pause =
                match self.debug_pause_after_clause(code, index, instruction, source, None)? {
                    Pause::Again => Pause::Go,
                    pause => pause,
                };
            // A value a line typed at the pause left the clause with lives
            // while the handlers run.
            if let Pause::Transfer(Flow::Exit(Some(value)) | Flow::Return(Some(value))) = &pause {
                self.roots.activity_mut().push_temp(*value);
            }
            self.activity.catch_paused = Some((here, index, pause));
        }
        Ok(())
    }

    /// Echoes the clause at `index` of the running activation where it
    /// starts, ahead of the `CALL ON` handlers the failing clause before it
    /// queued, and marks it so that its own opening does not echo it again
    /// ([`Interp::take_catch_echo`]).
    pub(crate) fn echo_clause_early(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        index: usize,
    ) {
        let Some(instruction) = code.body.instructions.get(index) else {
            return;
        };
        if self.tracing_clause(false, false)
            && let Some((line, text)) = self.clause_site(source, instruction)
        {
            let indent = self.printed_indent(code, index);
            self.trace_stepped_clause(false, false, line, indent, &text);
            self.activity.catch_echoed = Some((self.activation().id, index));
        }
    }

    /// The `CALL ON` handlers a clause that failed queued, run where the
    /// FINALLY clause at `finally` starts in its place: the clause is traced
    /// first, and the handlers run after it (`r[instr.finally.trace]`). What
    /// the clause was echoed with is held aside while they run, as for a
    /// CATCH clause, and is dropped when one of them fails, which leaves the
    /// clause unopened. A halt request stays queued, as
    /// [`Interp::take_caught_condition`] leaves it.
    pub(crate) fn deliver_failed_clause_traps_at_finally(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        finally: Option<usize>,
    ) -> Result<Option<HandlerExit>, Failure> {
        let opens = finally.is_some() && self.owes_pending_handler();
        let held = match finally {
            Some(index) if opens => {
                self.echo_clause_early(code, source, index);
                Some(self.activity.catch_echoed.take())
            }
            _ => None,
        };
        let delivered = self.deliver_pending(false);
        if delivered.is_ok()
            && let Some(echoed) = held
        {
            self.activity.catch_echoed = echoed;
        }
        delivered
    }

    /// A transfer leaves the remaining calls at their activation and fragment
    /// until the first executable clause at the destination.
    pub(crate) fn defer_pending_calls(&mut self) {
        let here = self.activation().id;
        let depth = self.activity.fragment_depth;
        for pending in &mut self.activity.pending_traps {
            if !pending.request && pending.activation == here && pending.fragment_depth == depth {
                pending.boundary = crate::TrapBoundary::AfterTransfer;
            }
        }
    }

    /// Delivers the calls owed at this boundary in condition priority order.
    /// An EXIT from a handler ends the activation and discards its remaining calls.
    pub(crate) fn deliver_pending_traps(&mut self) -> Result<Option<HandlerExit>, Failure> {
        self.deliver_pending(true)
    }

    /// [`Interp::deliver_pending_traps`], leaving a halt request queued where
    /// `requests` is false.
    fn deliver_pending(&mut self, requests: bool) -> Result<Option<HandlerExit>, Failure> {
        // Snapshotted rather than re-read, so that anything a handler queues
        // lands beyond the prefix this boundary is answering for.
        let mut owed = self.activity.pending_traps.len();
        while owed > 0 {
            // Only the activation whose trap table matched delivers, and only
            // once it is running again -- `PendingTrap::activation`'s own doc
            // comment has the three transcripts this identity check answers,
            // including the two a stack depth got wrong.
            let here = self.activation().id;
            // Both keys, and they answer different questions: the identity says
            // which activation's trap table matched, the depth says which
            // `INTERPRET` fragment's queue the condition is sitting in. A
            // fragment is an activation of its own in the reference model and
            // is not one here, so the second is what the first cannot see.
            let depth = self.activity.fragment_depth;
            let owes = |pending: &crate::PendingTrap| {
                pending.activation == here
                    && pending.fragment_depth == depth
                    && (requests || !pending.request)
            };
            // A halt asked for while the clause ran waits for the handlers
            // the clause owes, whichever was queued first
            // (`r[conc.halt.pending.handlers]`).
            let queue = &self.activity.pending_traps;
            // A polled interrupt occupies its original place at the boundary.
            // Condition priority orders the calls ahead of it.
            let polled = queue
                .iter()
                .take(owed)
                .position(|pending| owes(pending) && pending.request && pending.polled);
            let Some(at) = queue
                .iter()
                .take(polled.unwrap_or(owed))
                .enumerate()
                .filter(|(_, pending)| owes(pending) && !pending.request)
                .min_by_key(|(_, pending)| match pending.condition.as_ref() {
                    b"HALT" => 0,
                    b"FAILURE" => 1,
                    b"ERROR" => 2,
                    b"NOTREADY" => 3,
                    _ => 4,
                })
                .map(|(at, _)| at)
                .or(polled)
                .or_else(|| queue.iter().take(owed).position(owes))
            else {
                return Ok(None);
            };
            let pending = self
                .activity
                .pending_traps
                .remove(at)
                .expect("position answered an index inside the queue");
            owed -= 1;
            if let Some(failure) = pending.trace_failure {
                return Err(failure);
            }
            if pending.request {
                self.raise_requested_halt(
                    pending.description,
                    pending.object == Some(ObjRef::NIL),
                )?;
                continue;
            }
            let delivery = self.deliver_one_pending_trap(pending).inspect_err(|_| {
                self.defer_pending_calls();
            })?;
            if let Some(exit) = delivery {
                self.activity.pending_traps.retain(|pending| {
                    pending.request || pending.activation != here || pending.fragment_depth != depth
                });
                return Ok(Some(exit));
            }
        }
        Ok(None)
    }

    /// One queued condition's handler, run at the boundary that owes it, and
    /// run again for each condition held while it ran.
    fn deliver_one_pending_trap(
        &mut self,
        pending: PendingTrap,
    ) -> Result<Option<HandlerExit>, Failure> {
        let (exit, held) = self.run_pending_handler(pending)?;
        if exit.is_some() || held.is_empty() {
            return Ok(exit);
        }
        self.redeliver_held(held)
    }

    /// rexxref (`condtra.xml`, CALL ON): on the handler's `RETURN` the trap
    /// is no longer delayed and the handler is called again at once for
    /// each condition `held` for it, in the order raised.
    #[cold]
    #[inline(never)]
    fn redeliver_held(&mut self, held: Vec<PendingTrap>) -> Result<Option<HandlerExit>, Failure> {
        let frame = self.roots.activity_mut().push_frame();
        let mut queue = std::collections::VecDeque::from(held);
        let mut delivered = Ok(None);
        while let Some(pending) = queue.pop_front() {
            // The conditions waiting are reachable from this queue alone.
            self.roots.activity_mut().pop_frame(frame);
            for object in std::iter::once(&pending)
                .chain(&queue)
                .filter_map(|pending| pending.object)
            {
                self.roots.activity_mut().push_temp(object);
            }
            match self.run_pending_handler(pending) {
                Ok((None, held)) => {
                    for pending in held.into_iter().rev() {
                        queue.push_front(pending);
                    }
                }
                ended => {
                    delivered = ended.map(|(exit, _)| exit);
                    break;
                }
            }
        }
        self.roots.activity_mut().pop_frame(frame);
        delivered
    }

    /// [`Interp::deliver_one_pending_trap`]'s one handler run, answering with
    /// the conditions held for its trap while it ran.
    fn run_pending_handler(
        &mut self,
        pending: PendingTrap,
    ) -> Result<(Option<HandlerExit>, Vec<PendingTrap>), Failure> {
        let Some(trap) = self.trap_for(&pending.condition) else {
            return Ok((None, Vec::new()));
        };
        if trap.delayed {
            self.hold_delayed(pending);
            return Ok((None, Vec::new()));
        }
        if !trap.call {
            // A `SIGNAL ON` trap never gets here: `exec_raise` throws for
            // that half instead, so the transfer happens where the raise is
            // rather than one clause later. Declining rather than asserting
            // keeps a future raiser that forgets the distinction from
            // silently running a `SIGNAL` handler as a call.
            return Ok((None, Vec::new()));
        }
        // No `SIGL` here: a handler that is a label sets it when the call
        // enters it, and one that is a `::ROUTINE` or a builtin leaves it.
        if let Some(rc) = &pending.rc {
            // The condition object has the object the `RAISE` named, which the
            // variable has too.
            let entry = pending
                .object
                .and_then(|object| self.condition_entry_held(object, b"RC"));
            let value = match entry {
                Some(entry) => entry,
                None => self.text(rc),
            };
            self.assign_by_name(b"RC", value);
        }
        // A `CALL ON` handler is running a condition too, and `RAISE
        // PROPAGATE` inside one asks for it -- measured, `raise propagate`
        // in a `CALL ON USER FOO` handler ends the program silently at rc 0,
        // where the same clause with no handler running at all is 98.918.
        // Recording nothing here would give the second answer for the first
        // program. No sites travel with it: nothing failed, so nothing was
        // cleared.
        let mut raised = Raised::condition(condition_name(&pending.condition));
        raised.rc = pending.rc.clone();
        // For the report of a THROW PROPAGATE in the handler that nothing
        // takes (`r[instr.throw.untrapped]`).
        raised.description = pending.description.clone();
        // **Saved and restored, not cleared**: clearing is right only when
        // nothing was active before -- and one clause can queue a `CALL ON`
        // condition *and* raise a `SIGNAL ON`-trapped one, so a `SIGNAL`
        // handler can be running when a `CALL` handler is delivered inside it.
        // So `zq = sub() + 1/0` under both traps, with the `SIGNAL` handler
        // ending in `raise propagate`, is the original 42.3 at rc 214; clearing
        // to `None` would give 98.918 at rc 158, and never clearing at all
        // would give silence at rc 0. Restoring is right in all three shapes,
        // the "nothing was active, restore `None`" one included. Set here for
        // the handler's activation to inherit, and put back once it returns.
        let enclosing = self
            .activation_mut()
            .cold_mut()
            .active_condition
            .replace(Rc::new(ActiveCondition {
                raised,
                site: None,
                sites: crate::error::FailureSites::default(),
                replied: false,
            }));
        let key: Box<[u8]> = pending.condition.clone();
        // The entry the trap was found under, `ANY` where the condition has
        // none: the trap instruction's own condition is what is delayed.
        let delayed: Box<[u8]> = match self
            .trap_frame()
            .is_some_and(|frame| frame.traps.get(&key).is_some())
        {
            true => key.clone(),
            false => b"ANY".as_slice().into(),
        };
        // **Delayed, not removed** (`Trap::delayed`). The two are the same
        // to every lookup that decides whether to trap, and different to
        // `CONDITION('S')` alone, which reports `DELAY` here and `OFF` for a
        // trap that is absent. Nothing else moves: an earlier version of
        // this comment claimed the flag also protects a handler's own `CALL
        // OFF`, and that is false -- the handler's table is a copy, so its
        // `CALL OFF` never reached this one to be undone.
        let recorded = match self.activation_mut().traps.get_mut(&delayed) {
            Some(trap) => {
                trap.delayed = true;
                true
            }
            None => false,
        };
        if recorded {
            self.activation_mut().cold_mut().delayed = Some(crate::DelayedTrap {
                key: delayed.clone(),
                held: Vec::new(),
            });
        }
        // What `CONDITION()` answers inside the handler. Set on *this*
        // activation and restored afterwards, because the handler inherits
        // its copy at call time and the caller must be left as it was --
        // measured, `condition()` back in the caller after a `CALL ON`
        // handler returns is the null string.
        let enclosing_condition = self
            .activation_mut()
            .replace_condition(Some(TrappedCondition {
                name: key.clone(),
                call: true,
                description: pending.description.clone(),
                // Carried from the queue rather than built here. By delivery the
                // raising clause has finished and its routine may have returned,
                // so `POSITION` and `STACKFRAMES` no longer exist to be read --
                // measured, `POSITION` is 7 for a command inside a routine, not
                // the caller's own `call` line.
                object: pending.object,
            }));
        // The condition set aside is in this function alone while the handler
        // runs, and `CONDITION('O')` answers its object again afterwards.
        let frame = self.roots.activity_mut().push_frame();
        if let Some(object) = enclosing_condition.as_ref().and_then(|set| set.object) {
            self.roots.activity_mut().push_temp(object);
        }
        let queued_before = self.activity.pending_traps.len();
        let here = self.activation().id;
        // `CallType::Subroutine` because a `CALL ON` handler is a `CALL`, and
        // that reaches `PARSE SOURCE` when the trap's name resolves to a
        // `::ROUTINE` rather than to a label. A trapped `USER` condition whose
        // handler is a `::routine` running `parse source` answers `SUBROUTINE`,
        // where the same handler written as a label answers whatever the
        // trapping activation answers. A label handler has the trapping
        // activation's receiver, as an internal `CALL` has
        // (`entered_receiver`). The condition object is the handler's one
        // argument, whether it is a label, a builtin or an external routine.
        let arguments = pending.object.map(Some).into_iter().collect();
        let ended = pinned!(
            self,
            crate::pinning::PinKind::TrapHandler,
            self.run_trap_handler_call(&trap.label, arguments, here)
        );
        // A trap queued by the handler that just ran is not one the
        // interrupted clause owes, and `in_clause`'s tripwire has to be able
        // to tell the two apart -- see the field's own doc comment.
        for pending in self.activity.pending_traps.iter_mut().skip(queued_before) {
            pending.boundary = crate::TrapBoundary::Later;
        }
        self.activation_mut().replace_condition(enclosing_condition);
        self.roots.activity_mut().pop_frame(frame);
        // A returning or failing handler leaves its trap enabled. EXIT
        // discards the pending calls for the activation it ended.
        if !matches!(ended, Ok(Ended::Exited(_)))
            && let Some(trap) = self.activation_mut().traps.get_mut(&delayed)
        {
            trap.delayed = false;
        }
        let held = match recorded {
            true => self
                .activation_mut()
                .cold
                .as_deref_mut()
                .and_then(|cold| cold.delayed.take())
                .map(|delayed| delayed.held)
                .unwrap_or_default(),
            false => Vec::new(),
        };
        match ended {
            // The handler returned; execution resumes at the clause after
            // the one that finished.
            Ok(Ended::Returned(_)) => {
                self.activation_mut().cold_mut().active_condition = enclosing;
                let mut held = held;
                if recorded {
                    self.take_queued_for_delayed(queued_before, &delayed, &mut held);
                }
                Ok((None, held))
            }
            // The handler failed rather than returned.
            Err(failure) => {
                self.activation_mut().cold_mut().active_condition = enclosing;
                Err(failure)
            }
            // The calling activation drops its pending calls on this exit.
            Ok(exited @ Ended::Exited(_)) => Ok((HandlerExit::from_ended(exited), Vec::new())),
        }
    }

    /// Whether a delivery is already queued for the trap of `activation` that
    /// answers `condition`, which puts that trap in the delayed state. The
    /// trap for `ANY` is one trap, whichever condition it waits to answer
    /// (`r[cond.traps.delay]`).
    pub(crate) fn call_trap_delayed_at(
        &self,
        activation: crate::activation::ActivationId,
        condition: &[u8],
    ) -> bool {
        if self.activity.pending_traps.is_empty() {
            return false;
        }
        let activity = &self.activity;
        let frame = activity
            .running
            .iter()
            .chain(activity.suspended.iter().rev())
            .find(|frame| frame.id == activation);
        let Some(trap) = frame.and_then(|frame| trap_in_force(frame, condition)) else {
            return false;
        };
        activity.pending_traps.iter().any(|pending| {
            !pending.request
                && pending.activation == activation
                && frame
                    .and_then(|frame| trap_in_force(frame, &pending.condition))
                    .is_some_and(|queued| queued.name == trap.name)
        })
    }

    /// Runs the `CALL ON` handler of the running activation for `failure`, a
    /// condition that has unwound to it and that this ends, and the other
    /// handlers it owes. They are called from the clause the condition left,
    /// echoed at `indent`, that of the block it left.
    #[cold]
    pub(crate) fn run_unwound_call(
        &mut self,
        failure: &Failure,
        indent: usize,
    ) -> Result<Option<HandlerExit>, Failure> {
        let Failure::Raised(raised) = failure else {
            unreachable!("only a condition is offered to a trap")
        };
        let caller = self.activity.failure_site.clone();
        let object = self.call_trap_object_of_unwound(raised)?;
        self.activity.take_failure_state();
        self.activity.pending_traps.push_back(PendingTrap {
            condition: raised.condition.as_bytes().into(),
            rc: raised.rc.clone(),
            description: raised.description.clone(),
            object: Some(object),
            activation: self.activation().id,
            boundary: crate::TrapBoundary::Current,
            request: false,
            polled: false,
            wakes: false,
            wakes_socket: false,
            fragment_depth: self.activity.fragment_depth,
            trace_failure: None,
        });
        self.activity.clause_state.current_value_indent = indent;
        let delivered = self.deliver_pending(false);
        if delivered.is_err() && self.activity.failure_site.is_none() {
            self.activity.failure_site = caller.map(|site| site.at_indent(indent));
        }
        delivered
    }

    /// The trap the activation at `depth` has enabled, or `None` past the
    /// outermost level; [`Trap::caught`] where an active CATCH clause takes
    /// the condition with `code` first: one of that activation
    /// (`r[instr.catch.precedence]`), or, where the activation is an internal
    /// routine, one of its callers ahead of a trap it inherited
    /// (`r[instr.catch.covers]`).
    fn trap_at_depth(
        &self,
        depth: usize,
        condition: &[u8],
        code: crate::ir::drive::RaisedCode<'_>,
    ) -> Option<Trap> {
        let frame = self.frame_at(depth)?;
        if ignored_in_debug_pause(frame, condition) {
            // A `RAISE` in the line's own clauses raises for the stopped code,
            // past the line's CATCH clauses; a `RAISE ... RETURN` in an
            // `INTERPRET` or an internal routine of the line is the line's
            // to take
            // (`r[env.debugging.input.raise]`).
            let own = depth == 0 && self.running_pause_line(frame);
            return (!own && self.pause_line_catches(frame, condition, code)).then(Trap::caught);
        }
        // Where the frame is an internal routine, the CATCH clauses of its
        // callers come before a trap it inherited, as for a condition raised
        // in it (`r[instr.catch.covers]`).
        let held = trap_in_force(frame, condition);
        if self.catch_at(frame, condition, code) || self.callers_catch(frame, condition, code, held)
        {
            return Some(Trap::caught());
        }
        held.map(|held| held.trap.clone())
    }

    /// Resolves a `SIGNAL`/`SIGNAL VALUE` target against the running
    /// *activation's* own body -- not `code.body`, which differs inside an
    /// `INTERPRET` fragment (whose own `labels` is always empty, a label in
    /// interpreted text being 47.1). Mirrors `Interp::resolve_call`'s
    /// identical fix for `CALL` (`run.rs:2153-2154` in
    /// the tree this task started from) -- found there by running the
    /// composition rather than reading the code, and true of `SIGNAL` for
    /// the same reason: measured, `interpret "signal there"` reaches an
    /// enclosing `there:`, and `call sub` into `sub:` containing `signal
    /// caller_label` reaches a label back in the caller's own text, because
    /// an internal `CALL` target shares its caller's exact body -- not
    /// because `SIGNAL` reaches across an activation boundary on its own.
    pub(crate) fn signal_to_label(&mut self, name: &[u8]) -> Result<Flow, Failure> {
        let target = self.resolve_signal_target(name)?;
        self.finally_left_by("SIGNAL", false)?;
        // Set only once the target actually resolves -- an unresolved `SIGNAL` (16.1) ends the
        // program regardless.
        self.set_sigl(self.activity.clause_state.line());
        Ok(Flow::Signal(target))
    }

    /// `SIGNAL VALUE expr`, past the expression: its `>K>` echo, then the
    /// same search and transfer a written label takes.
    pub(crate) fn signal_to_value(&mut self, value: ObjRef) -> Result<Flow, Failure> {
        let text = self.to_text(value).to_vec();
        // `>K>` names the object and the search reads the conversion, which is
        // the order of the steps: the `>K>` trace first, then the string
        // request. For example, `signal value .K` with a class-side
        // `makeString` returning `'NOSUCH'` reports 16.1 naming `NOSUCH`,
        // so 16.1 names the conversion where NUMERIC's own errors name
        // the object.
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            "VALUE",
            &text,
        );
        let converted = self.required_string_value(value)?;
        if converted == value {
            return self.signal_to_label(&text);
        }
        let text = self.to_text(converted).to_vec();
        self.signal_to_label(&text)
    }

    fn resolve_signal_target(&self, name: &[u8]) -> Result<usize, Failure> {
        let program = Rc::clone(&self.activation().program);
        let selector = self.activation().body;
        let Some(activation_body) = body_of(&program, selector) else {
            return Err(Loud::missing_body().into());
        };
        match activation_body.labels.get(name) {
            Some(target) => Ok(*target),
            None => Err(Raised::label_not_found(name).into()),
        }
    }
}

/// Where [`Interp::raise_sender`] offers a raised condition.
struct Sender {
    /// The level the raise leaves from: the running one, or the first that
    /// is not an internal call.
    top: usize,
    /// The level whose traps are asked.
    depth: usize,
    /// Whether that level is the running one, which an `INTERPRET` fragment
    /// with a `RETURN` tail offers it to.
    in_fragment: bool,
    returns: bool,
    /// Whether `top` has replied, which an `INTERPRET` fragment's sender
    /// inherits: a value it returns is then 98.936 unless a
    /// `SIGNAL ON` trap takes the condition first.
    reply_issued: bool,
    /// The identity of the level at `depth`, unless that level is beyond a
    /// `top` that has replied or beyond a `CallRoutine` call's base.
    activation: Option<crate::activation::ActivationId>,
    /// Whether the level at `depth` is the activation a `CallRoutine` or
    /// `CallProgram` call was made from: the code it runs has no Rexx
    /// caller, and the native code that made the call keeps the condition.
    api: bool,
}

impl Sender {
    /// How a `SIGNAL ON` trap at the sender is reached.
    fn search(&self) -> Search {
        match (self.in_fragment, self.top) {
            (true, _) => Search::Here,
            (false, 0) => Search::Caller,
            (false, _) => Search::AboveTop,
        }
    }
}

/// Whether `condition`, raised while its `CALL ON` trap is delayed, is
/// ignored rather than held (rexxref `condtra.xml`, CALL ON and NOTREADY;
/// `iostrms.xml`, the DELAY state).
fn ignored_while_delayed(condition: &[u8]) -> bool {
    matches!(condition, b"ERROR" | b"FAILURE" | b"NOTREADY")
}

/// A `RAISE`'s condition name as `Raised::condition` carries it.
fn condition_name(name: &[u8]) -> Cow<'static, str> {
    Cow::Owned(String::from_utf8_lossy(name).into_owned())
}

/// A trap in the table of an activation, under `name`: the condition it is for,
/// or `ANY`.
#[derive(Copy, Clone)]
pub(crate) struct TrapInForce<'a> {
    name: &'a [u8],
    pub(crate) trap: &'a Trap,
}

impl TrapInForce<'_> {
    /// Whether `trap` is this one, set by the same instruction execution.
    pub(crate) fn is(&self, trap: &Trap) -> bool {
        Rc::ptr_eq(&self.trap.label, &trap.label) && self.trap.call == trap.call
    }

    /// Whether `caller` has it too, so that the internal routine it called
    /// inherited it.
    pub(crate) fn inherited_from(&self, caller: &crate::activation::Activation) -> bool {
        caller
            .traps
            .get(self.name)
            .is_some_and(|trap| self.is(trap))
    }
}

/// The trap of `frame` that answers `condition`. A `CALL ON ANY` trap does not
/// take what only `SIGNAL` can trap, whoever raises it (`call_on_any_takes`).
pub(crate) fn trap_in_force<'a>(
    frame: &'a crate::activation::Activation,
    condition: &'a [u8],
) -> Option<TrapInForce<'a>> {
    let named = |name| {
        let trap = frame.traps.get(name)?;
        Some(TrapInForce { name, trap })
    };
    named(condition).or_else(|| {
        named(b"ANY".as_slice()).filter(|any| !any.trap.call || call_on_any_takes(condition))
    })
}

/// Whether a `CALL ON ANY` trap takes `condition` .
fn call_on_any_takes(condition: &[u8]) -> bool {
    !matches!(
        condition,
        b"SYNTAX" | b"NOVALUE" | b"LOSTDIGITS" | b"NOMETHOD" | b"NOSTRING"
    )
}

/// While a line typed at a debug pause runs, every
/// condition but `SYNTAX` goes untrapped.
fn ignored_in_debug_pause(frame: &crate::activation::Activation, condition: &[u8]) -> bool {
    frame.flags.debug_pause() && condition != b"SYNTAX"
}

/// The CATCH clause that takes a condition, which starts before the `CALL ON`
/// handlers the failing clause queued run ([`Interp::take_caught_condition`]).
#[derive(Clone, Copy)]
pub(crate) struct CatchOpening<'a, 'c> {
    pub(crate) code: &'a Code<'c>,
    pub(crate) source: Option<&'a ProgramSource>,
    /// The CATCH instruction.
    pub(crate) index: usize,
}

//! FINALLY clauses at run time: what the guard of a block holds while its
//! FINALLY clause runs, how the clause is entered on every route out of the
//! block, and the run-time check that keeps control inside a running clause
//! (`r[instr.finally.runs]`, `r[instr.finally.dynamic]`).

use correxxt_core::ObjRef;
use correxxt_parse::ProgramSource;

use super::catch::{GuardFrame, GuardState};
use super::{Frame, FrameKind};
use crate::activation::{ActivationId, Entry, Trap};
use crate::error::{FailureSite, FailureSites};
use crate::plan::Package;
use crate::run::Flow;
use crate::{Code, Failure, Interp, Loud, Raised};

/// A FINALLY clause that is running, and what is to happen when it ends.
pub(crate) struct Finally {
    pub(super) pending: Pending,
    /// The line of the FINALLY clause, which 98.953 names.
    line: usize,
    /// Whether the clause runs for an `EXIT` or a condition that ends a
    /// method that has replied, before its split: a `CALL ON` handler that
    /// the `REPLY` clause's end ran exited or failed. The method then ends
    /// on the caller's side, and the split it owes is not made while the
    /// clause runs ([`Interp::ending_before_split`]).
    ends_replier: bool,
    /// The clause running when the block was left: the `EXIT` or `RETURN`,
    /// or the clause whose `CALL ON` handler exited. A flow or an exit the
    /// clause holds ends the level at that clause once the `END` releases
    /// it, so a stream table that fails to close then names it rather than
    /// the `END` (`r[env.security.stream.close]`).
    pub(super) clause: usize,
}

/// What a FINALLY clause holds while it runs (`r[instr.finally.resume]`).
pub(crate) enum Pending {
    /// The block's body or a CATCH clause ran into it: execution goes on
    /// past the block.
    Fallthrough,
    /// A transfer of control that left the block, completed once the clause
    /// ends: a `LEAVE`, `ITERATE`, `RETURN`, `EXIT` or `SIGNAL`, or the end of
    /// a loop. A `SIGNAL` is [`Pending::Signal`].
    Flow(Flow),
    /// A `SIGNAL` that left the block, with the `SIGL` it set, which a call
    /// in the clause may change and which is set again when the `SIGNAL`
    /// completes (`r[instr.finally.resume]`).
    Signal { target: usize, sigl: Option<ObjRef> },
    /// A condition that left the block, or an `EXIT` from a function call,
    /// raised again once the clause ends.
    Failure(Box<HeldFailure>),
}

impl Pending {
    /// Whether the `END` that releases what the clause holds ends the level
    /// as an `EXIT` or `RETURN` does: one the block ran, or one from a
    /// routine it called or a `CALL ON` handler it ran.
    pub(super) fn ends_level(&self) -> bool {
        match self {
            Pending::Flow(Flow::Exit(_) | Flow::Return(_)) => true,
            Pending::Failure(held) => matches!(held.failure, Failure::Exited(_)),
            _ => false,
        }
    }
}

/// A failure held while a FINALLY clause runs, with the state of the
/// activity that describes it: the clause runs as code that has raised
/// nothing, and the failure goes on afterwards with its report, its
/// traceback and its objects as they were.
pub(crate) struct HeldFailure {
    failure: Failure,
    state: FailureState,
    /// The line `SIGL` is set to where a trap takes the failure.
    line: usize,
    /// The failing clause and the indentation it is echoed at, which this
    /// level's `StackFrame` names where the failure goes on from the block
    /// (`r[instr.finally.frames]`).
    clause: usize,
    indent: usize,
    /// The clause the innermost `INTERPRET` fragment was running, as
    /// [`Activity::fragment_clause`] holds it.
    ///
    /// [`Activity::fragment_clause`]: crate::activity::Activity::fragment_clause
    fragment_clause: usize,
    /// The trap that took the failure before the clause ran, which takes it
    /// once the clause has run; lost with the failure where the clause
    /// replaces it.
    claim: Option<ClaimedTrap>,
    /// Calls queued before the SIGNAL that triggered this cleanup.
    calls: Vec<crate::PendingTrap>,
}

/// The activity's state that describes a failure on its way out: its
/// traceback and the objects its condition object is built from. Rexx code
/// that runs while the failure is held starts with it cleared, so that a
/// condition raised and taken there neither takes nor changes it, and gets
/// it back once that code ends.
pub(crate) struct FailureState {
    site: Option<FailureSite>,
    sites: FailureSites,
    frame: Option<ObjRef>,
    frames: Vec<ObjRef>,
    origin: Option<(Package, Option<usize>)>,
    propagated: crate::activity::Propagated,
    reraised: bool,
    propagate_absorb: usize,
    reraise_leaving: usize,
    /// `pending_additional`, `pending_result`, `pending_description`,
    /// `pending_rc`, `pending_entries`, `reraised_object` and
    /// `traceback_object`.
    objects: [Option<ObjRef>; 7],
}

impl FailureState {
    /// The objects the state holds, which live while it is held.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        out.extend(self.frame);
        out.extend(self.frames.iter().copied());
        out.extend(self.objects.iter().flatten().copied());
    }
}

impl crate::activity::Activity {
    /// The state describing the failure on its way out, leaving it cleared.
    pub(crate) fn take_failure_state(&mut self) -> FailureState {
        FailureState {
            site: self.failure_site.take(),
            sites: std::mem::take(&mut self.failure_sites),
            frame: self.failure_frame.take(),
            frames: std::mem::take(&mut self.failure_frames),
            origin: self.failure_origin.take(),
            propagated: std::mem::take(&mut self.failure_propagated),
            reraised: std::mem::take(&mut self.failure_reraised),
            propagate_absorb: std::mem::take(&mut self.propagate_absorb),
            reraise_leaving: std::mem::take(&mut self.reraise_leaving),
            objects: [
                self.pending_additional.take(),
                self.pending_result.take(),
                self.pending_description.take(),
                self.pending_rc.take(),
                self.pending_entries.take(),
                self.reraised_object.take(),
                self.traceback_object.take(),
            ],
        }
    }

    /// Puts back the state [`Activity::take_failure_state`] took.
    ///
    /// [`Activity::take_failure_state`]: crate::activity::Activity::take_failure_state
    pub(crate) fn restore_failure_state(&mut self, state: FailureState) {
        let FailureState {
            site,
            sites,
            frame,
            frames,
            origin,
            propagated,
            reraised,
            propagate_absorb,
            reraise_leaving,
            objects:
                [
                    additional,
                    result,
                    description,
                    rc,
                    entries,
                    reraised_object,
                    traceback,
                ],
        } = state;
        self.failure_site = site;
        self.failure_sites = sites;
        self.failure_frame = frame;
        self.failure_frames = frames;
        self.failure_origin = origin;
        self.failure_propagated = propagated;
        self.failure_reraised = reraised;
        self.propagate_absorb = propagate_absorb;
        self.reraise_leaving = reraise_leaving;
        self.pending_additional = additional;
        self.pending_result = result;
        self.pending_description = description;
        self.pending_rc = rc;
        self.pending_entries = entries;
        self.reraised_object = reraised_object;
        self.traceback_object = traceback;
    }
}

/// A trap of an activation that a failure on its way out of a block with a
/// FINALLY clause took before the clause ran. It is off while the clauses
/// run, and takes the failure once they have (`r[instr.finally.replace]`):
/// the clause's [`HeldFailure`] holds it, and
/// `Activity::finally_claim` between the clause's end and the trap
/// or the next FINALLY clause the failure reaches.
pub(crate) struct ClaimedTrap {
    name: Box<[u8]>,
    activation: ActivationId,
    pub(crate) trap: Trap,
}

/// What [`Interp::settle_guard`] does with a `Flow` leaving a guard.
pub(super) enum GuardLeft {
    /// The flow goes on outward.
    Flow(Flow),
    /// The block's FINALLY clause runs first, from this op.
    At(u32),
}

impl Frame {
    /// The objects a FINALLY clause running under this frame holds, which
    /// live while the clause runs Rexx code.
    pub(crate) fn held_objects(&self, out: &mut Vec<ObjRef>) {
        let FrameKind::Guard(GuardFrame {
            state: GuardState::Finally(finally),
            ..
        }) = &self.kind
        else {
            return;
        };
        match &finally.pending {
            Pending::Fallthrough => {}
            Pending::Flow(Flow::Return(value) | Flow::Exit(value)) => out.extend(*value),
            Pending::Flow(_) => {}
            Pending::Signal { sigl, .. } => out.extend(*sigl),
            Pending::Failure(held) => {
                // An `EXIT`'s value that a function call answers: the root
                // its activation ended with is taken by the next one that
                // ends with a value, which a call in the clause may be.
                if let Failure::Exited(Some(value)) = held.failure {
                    out.push(value);
                }
                out.extend(held.calls.iter().filter_map(|call| call.object));
                held.state.object_roots(out);
            }
        }
    }
}

impl Interp {
    /// `failure`, held with the activity's state that describes it, which is
    /// cleared for the FINALLY clause, and with the trap that took it.
    pub(super) fn hold_failure(
        &mut self,
        failure: Failure,
        claim: Option<ClaimedTrap>,
    ) -> Box<HeldFailure> {
        let here = self.activation().id;
        let activity = &mut self.activity;
        let depth = activity.fragment_depth;
        let mut calls = Vec::new();
        if claim.as_ref().is_some_and(|claim| !claim.trap.call) {
            for _ in 0..activity.pending_traps.len() {
                let call = activity.pending_traps.pop_front().unwrap();
                if call.activation == here
                    && call.fragment_depth == depth
                    && !call.request
                    && call.trace_failure.is_none()
                {
                    calls.push(call);
                } else {
                    activity.pending_traps.push_back(call);
                }
            }
        }
        Box::new(HeldFailure {
            calls,
            failure,
            state: activity.take_failure_state(),
            line: activity.clause_state.line(),
            clause: activity.clause_state.clause_index(),
            indent: activity.clause_state.current_value_indent,
            fragment_clause: activity.fragment_clause,
            claim,
        })
    }

    /// The failure `held` holds, with the activity's state as it was when
    /// it was held.
    pub(super) fn restore_failure(&mut self, held: Box<HeldFailure>) -> Failure {
        let HeldFailure {
            failure,
            state,
            line,
            clause,
            indent,
            fragment_clause,
            claim,
            calls,
        } = *held;
        let activity = &mut self.activity;
        for mut call in calls.into_iter().rev() {
            call.boundary = crate::TrapBoundary::AfterTransfer;
            activity.pending_traps.push_front(call);
        }
        activity.restore_failure_state(state);
        activity.clause_state.relocate(line);
        activity.clause_state.current_clause_index = clause;
        activity.clause_state.current_value_indent = indent;
        activity.fragment_clause = fragment_clause;
        if let Some(claim) = claim {
            activity.finally_claim = Some(Box::new(claim));
        }
        failure
    }

    /// Starts the FINALLY clause of the guard on top of the frame stack,
    /// holding `pending`, and answers the op it starts at.
    pub(super) fn open_finally(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        pending: Pending,
    ) -> Result<u32, Failure> {
        let Some(Frame {
            kind: FrameKind::Guard(guard),
            ..
        }) = self.activity.frames.last()
        else {
            return Err(Loud::op_not_driven("a FINALLY clause with no guard").into());
        };
        let Some(index) = guard.info.finally else {
            return Err(Loud::op_not_driven("a FINALLY clause its block lacks").into());
        };
        let entry = guard.info.finally_entry;
        let end = guard.info.end;
        let line = code
            .body
            .instructions
            .get(index)
            .and_then(|instruction| self.clause_line_at(code, index, instruction, source))
            .unwrap_or(0);
        let ends_replier = matches!(pending, Pending::Failure(_) | Pending::Flow(Flow::Exit(_)))
            && self.split_owed();
        let clause = self.activity.clause_state.current_clause_index;
        let Some(frame) = self.activity.frames.last_mut() else {
            unreachable!("the guard was observed on top just above")
        };
        // The clause's own instructions are its range from now on, so that a
        // transfer inside it stays inside it.
        frame.start = index + 1;
        frame.end = end;
        if let FrameKind::Guard(guard) = &mut frame.kind {
            guard.state = GuardState::Finally(Finally {
                pending,
                line,
                ends_replier,
                clause,
            });
        }
        Ok(entry)
    }

    /// Whether the running activation is ending before the split its
    /// `REPLY` owes, in a FINALLY clause that an `EXIT` or a condition from
    /// a `CALL ON` handler the `REPLY` clause's end ran opened. Its clauses
    /// run where the caller waits, and the method ends there, its stream
    /// table closed as for a method with no `REPLY`
    /// (`r[env.security.stream.close.reply]`).
    #[cold]
    #[inline(never)]
    pub(crate) fn ending_before_split(&self) -> bool {
        let Some(running) = self.running_activation() else {
            return false;
        };
        self.activity.frames.iter().any(|frame| {
            matches!(
                &frame.kind,
                FrameKind::Guard(GuardFrame {
                    activation,
                    state: GuardState::Finally(Finally { ends_replier: true, .. }),
                    ..
                }) if *activation == running.id
            )
        })
    }

    /// The FINALLY clause of the block `block`, reached by running into it
    /// from the block's body or a CATCH clause; reached from a route out of
    /// the block, it is already running.
    pub(crate) fn enter_finally(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        block: Option<usize>,
    ) -> Result<(), Failure> {
        let here = self.activation().id;
        match self.activity.frames.last() {
            Some(Frame {
                kind: FrameKind::Guard(guard),
                ..
            }) if guard.activation == here && Some(guard.info.owner) == block => {
                if guard.finally_owed() {
                    self.open_finally(code, source, Pending::Fallthrough)?;
                }
                Ok(())
            }
            _ => Err(Loud::op_not_driven("a FINALLY clause with no guard").into()),
        }
    }

    /// [`Interp::settle`]'s answer for a guard a `Flow` escapes: the guard
    /// is closed and the flow goes on, or its FINALLY clause runs first,
    /// holding the flow (`r[instr.finally.runs]`). A flow that leaves a
    /// FINALLY clause that is running ends it, and what it held is lost.
    pub(super) fn settle_guard(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
        guard: GuardFrame,
        start: usize,
        end: usize,
        flow: Flow,
    ) -> Result<GuardLeft, Failure> {
        if !guard.finally_owed() {
            if let GuardState::Finally(_) = &guard.state {
                return Ok(GuardLeft::Flow(flow));
            }
            return self
                .leave_guard(code, source, &guard, flow)
                .map(GuardLeft::Flow);
        }
        let flow = self.leave_guard(code, source, &guard, flow);
        // The guard stays open, so that its FINALLY clause runs on the way
        // out, also for the error a CATCH clause's `LEAVE` raises.
        self.activity.frames.push(Frame {
            op_end: u32::MAX,
            start,
            end,
            kind: FrameKind::Guard(guard),
        });
        let pending = match flow? {
            Flow::Signal(target) => Pending::Signal {
                target,
                sigl: self.sigl_value(),
            },
            flow => Pending::Flow(flow),
        };
        self.open_finally(code, source, pending).map(GuardLeft::At)
    }

    /// 98.953 where `keyword` would leave a FINALLY clause that is running:
    /// a FINALLY clause of the running activation or, where `chain`, of the
    /// callers an internal routine returns into as far as the first that is
    /// not one (`r[instr.finally.dynamic]`). Translation finds every such
    /// instruction written in the clause, so only one run by INTERPRET, read
    /// at an interactive pause or in an internal routine the clause calls
    /// reaches this.
    pub(crate) fn finally_left_by(&self, keyword: &str, chain: bool) -> Result<(), Failure> {
        if !self.guards_open() {
            return Ok(());
        }
        let mut levels = Vec::new();
        for level in self.frames() {
            levels.push(level.id);
            if !chain || level.entry != Entry::InternalCall {
                break;
            }
        }
        let running = self
            .activity
            .frames
            .iter()
            .rev()
            .find_map(|frame| match &frame.kind {
                FrameKind::Guard(GuardFrame {
                    activation,
                    state: GuardState::Finally(finally),
                    ..
                }) if levels.contains(activation) => Some(finally.line),
                _ => None,
            });
        match running {
            Some(line) => Err(Raised::syntax(
                98,
                953,
                vec![keyword.as_bytes().to_vec(), line.to_string().into_bytes()],
            )
            .into()),
            None => Ok(()),
        }
    }

    /// [`Interp::finally_left_by`] for an internal routine running off the
    /// end of its code, which is an `EXIT`, reported at the routine's last
    /// clause.
    pub(crate) fn finally_left_at_end(
        &mut self,
        code: &Code<'_>,
        source: Option<&ProgramSource>,
    ) -> Result<(), Failure> {
        if self.activation().entry != Entry::InternalCall {
            return Ok(());
        }
        let left = self.finally_left_by("EXIT", true);
        if left.is_err()
            && let Some(last) = code.body.instructions.len().checked_sub(1)
            && let Some(instruction) = code.body.instructions.get(last)
        {
            self.record_failure_site(code, last, source, instruction);
        }
        left
    }

    /// Takes the running activation's `SIGNAL ON` trap that takes `failure`,
    /// if one does, before the FINALLY clauses the failure leaves run: the
    /// trap is off while they run (`r[instr.finally.replace]`). A condition
    /// a CATCH clause's `==` raises on the way is the error instead
    /// (`r[instr.catch.code.object]`).
    pub(super) fn claim_trap(
        &mut self,
        failure: &mut Failure,
    ) -> Result<Option<ClaimedTrap>, Failure> {
        let Failure::Raised(raised) = failure else {
            return Ok(None);
        };
        let code = super::RaisedCode::of(raised);
        let trap = self.resolve_catch(code, &[], |interp| {
            interp.signal_or_catch_for(raised.condition.as_bytes(), code)
        })?;
        let Some(trap) = trap else {
            return Ok(None);
        };
        if trap.call || trap.catch {
            return Ok(None);
        }
        let condition = raised.condition.as_bytes();
        let activation = self.activation().id;
        let traps = &mut self.activation_mut().traps;
        let name: Box<[u8]> = match traps.get(condition) {
            Some(_) => condition.into(),
            None => b"ANY".as_slice().into(),
        };
        traps.remove(&name);
        raised.delivery.marks.set_claimed(true);
        Ok(Some(ClaimedTrap {
            activation,
            name,
            trap,
        }))
    }

    /// The trap that took `failure`, a failure of the running activation a
    /// FINALLY clause held, on its way to the next clause or to the trap.
    pub(super) fn claim_in_flight(&mut self, failure: &Failure) -> Option<ClaimedTrap> {
        match failure {
            Failure::Raised(raised) => self.claim_in_flight_of(raised),
            _ => None,
        }
    }

    fn claim_in_flight_of(&mut self, raised: &Raised) -> Option<ClaimedTrap> {
        if !raised.delivery.marks.claimed() {
            return None;
        }
        let here = self.activation().id;
        let claim = self
            .activity
            .finally_claim
            .take_if(|claim| claim.activation == here)?;
        Some(*claim)
    }

    /// The trap `raised` took on its way out of the running activation's
    /// FINALLY clauses, which takes it now that they have run, whatever
    /// traps the clauses set (`r[instr.finally.replace]`).
    pub(crate) fn release_claimed_trap(&mut self, raised: &mut Raised) -> Option<ClaimedTrap> {
        let claim = self.claim_in_flight_of(raised);
        raised.delivery.marks.set_claimed(false);
        claim
    }

    /// Whether a `CALL ON` trap of the running activation takes `failure`,
    /// which its FINALLY clause held, now that the clause has run
    /// (`r[instr.catch.precedence.callers]`). A `SYNTAX` condition or a thrown
    /// one is not for a `CALL ON` trap.
    pub(super) fn call_trap_takes(&mut self, failure: &Failure) -> Result<bool, Failure> {
        let Failure::Raised(raised) = failure else {
            return Ok(false);
        };
        let condition = raised.condition.as_bytes();
        if raised.travels()
            || raised.delivery.marks.claimed()
            || !matches!(raised.delivery.search, crate::error::Search::Here)
            || !self.trap_for(condition).is_some_and(|trap| trap.call)
        {
            return Ok(false);
        }
        let code = super::RaisedCode::of(raised);
        let trap = self.resolve_catch(code, &[], |interp| {
            interp.trap_or_catch_for(condition, code)
        })?;
        Ok(trap.is_some_and(|trap| trap.call))
    }

    /// Puts `claim` back in its activation's trap table, for a failure that
    /// goes on without the condition it took.
    pub(crate) fn unclaim_trap(&mut self, claim: ClaimedTrap) {
        if claim.activation != self.activation().id {
            return;
        }
        let ClaimedTrap { name, trap, .. } = claim;
        self.activation_mut().traps.insert(name, trap);
    }
}

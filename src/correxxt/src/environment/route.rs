//! Output routing: where `SAY` sends and where a finished trace line is
//! delivered, through `.local`'s `OUTPUT` and `TRACEOUTPUT` entries.

use super::{Body, EnvScope, Failure, Interp, ObjRef, env_seam, hash};
use correxxt_cast::CastFrom;

/// Where a `TraceObject` went.
enum Delivered {
    /// To the `.TRACEOUTPUT` destination, by `LINEOUT`.
    Sent,
    /// Nowhere, under `.TraceObject~option` `P`.
    KeptBack,
    /// To standard error, as the line.
    ToStandardError,
    /// To standard error, as the object's string.
    ToStandardErrorAs(Vec<u8>),
}

/// Whether a failed rendering of a trace line is a condition of the program's, which refuses the
/// line: any condition but an exhausted control stack, which is the interpreter's own, as a refusal
/// of this crate's is.
fn refused_rendering(failure: &Failure) -> bool {
    match failure {
        Failure::Raised(raised) => !(raised.condition == "SYNTAX" && raised.number == 11),
        _ => false,
    }
}

impl Interp {
    /// What `.local` holds for one of the route names, or `None` when it holds
    /// nothing.
    ///
    /// **Not [`Interp::dot_variable`]**, which is what a `.NAME` in a program
    /// resolves through: on a miss that answers the name *as text*, and `SAY`
    /// sent to the string `".OUTPUT"` would be a wrong answer. The routes need
    /// the plain question -- is there an entry -- which is what
    /// `directory_lookup` answers, and it is reused rather than reopened so the
    /// seam still has one read chokepoint. An owed entry answers `None`.
    ///
    /// `.local` only: stream resolution and the say output both
    /// read `.local` and never `.environment`.
    pub(crate) fn local_route(&mut self, name: &[u8]) -> Result<Option<ObjRef>, Failure> {
        match self.directory_lookup(&[EnvScope::Local], name, &env_seam::Access::Direct)? {
            hash::DirectoryEntry::Found(found) => Ok(Some(found)),
            hash::DirectoryEntry::Owed | hash::DirectoryEntry::Absent => Ok(None),
        }
    }

    /// Records that a route's far end may have moved, so the next `SAY`
    /// decides afresh.
    pub(crate) fn bump_route_generation(&mut self) {
        self.route_generation = self.route_generation.wrapping_add(1);
    }

    /// Where `SAY` sends, or `None` to write straight to the buffer.
    ///
    /// **The decision is cached, not either half of it**: deciding afresh is a
    /// probe of `.local` and a walk of the monitors' destination queues, 764
    /// instructions a line between them, and caching one half would leave most
    /// of that standing.
    pub(crate) fn output_route(&mut self) -> Result<Option<ObjRef>, Failure> {
        if let Some((generation, cached)) = self.output_route
            && generation == self.route_generation
        {
            // A writer this crate forgot to count would otherwise be a wrong
            // answer no corpus program could see, because none of them
            // redirect `.OUTPUT`.
            #[cfg(debug_assertions)]
            {
                let fresh = unshared!(self, self.output_route_uncached())?;
                assert_eq!(
                    cached, fresh,
                    "the cached SAY route is stale, so some writer does not bump \
                     Interp::route_generation"
                );
            }
            return Ok(cached);
        }
        let fresh = self.output_route_uncached()?;
        self.output_route = Some((self.route_generation, fresh));
        Ok(fresh)
    }

    /// [`Interp::output_route`] with no cache in front of it.
    fn output_route_uncached(&mut self) -> Result<Option<ObjRef>, Failure> {
        match self.local_route(b"OUTPUT")? {
            Some(route)
                if route != ObjRef::NIL && !self.route_ends_at(route, self.bootstrap_stdout) =>
            {
                Ok(Some(route))
            }
            _ => Ok(None),
        }
    }

    /// Whether `route` still ends at `terminal`, following each monitor's
    /// destination queue head (`Monitor`'s `UNKNOWN` forwards to
    /// `destination~peek`).
    ///
    /// A route that ends at the stream the bundle minted writes the same bytes
    /// whether it is delivered or written straight to the buffer, and the
    /// direct write is the one that runs no Rexx. That matters twice over.
    /// Delivering re-enters the interpreter mid-clause, which perturbs the
    /// argument stack, `PROCEDURE` permission and a `SELECT`'s own search.
    /// And it is not cheap: delivering every `SAY` costs 16,360 instructions a line.
    pub(crate) fn route_ends_at(&mut self, route: ObjRef, terminal: Option<ObjRef>) -> bool {
        let Some(terminal) = terminal else {
            return false;
        };
        let Some(monitor_class) = self.rexx_package_class(b"MONITOR") else {
            return false;
        };
        let Some(array_class) = self.classes().lookup("Array") else {
            return false;
        };
        let mut at = route;
        // The chain the mint builds is `TRACEOUTPUT` over `ERROR` over
        // `STDERR`, and a program may leave it shorter or longer; the bound
        // is what keeps a cycle from spinning here.
        for _ in 0..8 {
            if at == terminal {
                return true;
            }
            let Some(queue) = self.pool_entry(at, monitor_class, b"DESTINATION") else {
                return false;
            };
            let store = match self.array_slots(queue) {
                Some(_) => queue,
                None => match self.pool_entry(queue, array_class, b"ITEMS") {
                    Some(store) => store,
                    None => return false,
                },
            };
            let Some(Some(head)) = self.array_slots(store).and_then(<[_]>::first).copied() else {
                return false;
            };
            at = head;
        }
        false
    }

    /// What `name` holds in `owner`'s pool for `scope`, or `None`.
    fn pool_entry(&self, owner: ObjRef, scope: ObjRef, name: &[u8]) -> Option<ObjRef> {
        match self.heap.get(owner).map(|object| &object.body) {
            Some(Body::Instance { pools, .. }) => pools.get(scope, name),
            _ => None,
        }
    }

    /// One finished trace line, delivered to `.TRACEOUTPUT` as a `TraceObject`.
    ///
    /// `start` is where the line begins in the buffer: a `.STDERR` `CHAROUT`
    /// leaves an unterminated fragment there, so the line cannot be found by
    /// scanning back for a newline. A route that cannot take the line leaves it
    /// on stdout.
    ///
    /// Code that shows no source traces nothing through here
    /// ([`Interp::untraceable_code`]).
    // Inlined into `loop_advance`, it cost sayloop +0.31% against +0.14%.
    #[inline(never)]
    pub(crate) fn route_trace_line(&mut self, start: usize) {
        if self.untraceable_code() {
            self.trace.truncate(start);
            return;
        }
        self.route_trace_line_as(start, false);
    }

    /// [`Interp::route_trace_line`] for a `>I>` (`entry`) or `<I<` line, whose
    /// `TraceObject` names the caller's frame for `>I>`. Standard error is
    /// handed over after it, and where it has no room the other activities run
    /// until it has. Not gated on the source: these are written for a
    /// restored program too. Answers whether the destination refused the
    /// line.
    pub(crate) fn route_trace_line_as(&mut self, start: usize, entry: bool) -> bool {
        let refused = self.deliver_trace_line_as(start, entry);
        self.moving_output(start, Interp::hand_over_stderr);
        if let Err(failure) = self.take_output_failure() {
            self.keep_trace_wait_failure(failure);
        }
        refused
    }

    /// Queues what the wait of a trace line for room ended in, such as the HALT that a pinned wait
    /// raises past a `CALL ON HALT` trap, for the end of the traced clause. With no activation
    /// running, as for an error report, a condition has no clause to be raised in, and any other
    /// failure ends the activity.
    #[cold]
    #[inline(never)]
    fn keep_trace_wait_failure(&mut self, failure: Failure) {
        let refusal = !matches!(failure, Failure::Raised(_));
        if self.running_activation().is_some() {
            self.push_trace_failure(failure);
        } else if refusal {
            self.trace_refusal.get_or_insert(failure);
        }
    }

    /// Trace output: every line becomes a `TraceObject`, which is sent to
    /// `.TRACEOUTPUT`, writes to standard error where that is the error
    /// stream, or keeps back under `.TraceObject~option` `P`. Without the
    /// class the line goes to standard error as it is.
    fn deliver_trace_line_as(&mut self, start: usize, entry: bool) -> bool {
        let variable = self.traced_variable.take();
        if self.activity.routing_trace || self.activity.delivering {
            self.trace.truncate(start);
            return false;
        }
        if self.trace_failure_queued() {
            self.trace.truncate(start);
            return false;
        }
        let Some(class) = self.rexx_package_class(b"TRACEOBJECT") else {
            return false;
        };
        // Only the line end the formatter appended: a traced clause
        // ending in `'0a'x` is delivered with it. A line kept on standard
        // error gets the system's line end back (`env.objects.line-end.windows`).
        let mut line = self.trace.split_off(start);
        let ended = line.last() == Some(&b'\n');
        if ended {
            line.pop();
        }
        self.activity.routing_trace = true;
        self.activity.delivery = Some(Box::default());
        // **The nested-send protocol, not a bare send**, and around the whole
        // delivery because `NEW`, each `PUT` and the `LINEOUT` all run Rexx
        // clauses. A clause boundary clears the shared argument stack, so
        // delivering on the caller's own stack wipes the arguments an
        // enclosing call has already pushed: `zz = length('abcd')`
        // under `trace i` refuses with `call_op_off_its_node`, where a call
        // with no arguments is untouched.
        // The permission a traced clause holds for `PROCEDURE` is the
        // activity's, and the clauses the delivery runs would spend it, so
        // that `p: procedure` under `trace i` with a Rexx destination raised
        // 17.1.
        let permitted = (
            self.activity.procedure_permitted(),
            self.activity.region_procedure_permitted(),
        );
        // A failure the delivery leaves no trace of must not leave its levels
        // either: they would join the report the line may be part of.
        let temps = self.roots.activity_mut().push_frame();
        let outer = self.copy_failure_levels();
        let (values, mark) = self.take_value_buffer();
        let mut rendering_refused = false;
        // A delivery to standard error or standard output runs only the
        // library's own code, written in Rexx, and a failure there leaves the
        // line on that stream, so a halt taken there would be lost: a halt asked
        // for meanwhile is the traced clause's (`r[conc.halt.deviation.294]`).
        // One asked for while a destination of the program's runs is that
        // destination's (`r[instr.trace.delivery.owner]`).
        let owner = self
            .running_activation()
            .map(|running| (running.id, self.activity.fragment_depth))
            .filter(|_| self.routes_to_standard_error() || self.routes_to_standard_output());
        let delivered = match owner {
            Some(owner) => self.halts_owned_by(owner, |interp| {
                pinned!(
                    interp,
                    crate::pinning::PinKind::TraceWrapper,
                    interp.deliver_trace_line(
                        class,
                        &line,
                        entry,
                        variable,
                        &mut rendering_refused
                    )
                )
            }),
            None => pinned!(
                self,
                crate::pinning::PinKind::TraceWrapper,
                self.deliver_trace_line(class, &line, entry, variable, &mut rendering_refused)
            ),
        };
        self.give_value_buffer(values, mark);
        self.activity.permit_procedure(permitted.0);
        self.activity.permit_region_procedure(permitted.1);
        self.activity.routing_trace = false;
        self.activity.delivery = None;
        // A line whose rendering the program refused is refused whatever the destination; any other
        // failure of a delivery to standard error leaves the line there. An exhausted stack in a
        // delivery to standard output can only come of the rendering, which is the interpreter's
        // own there too, and leaves the line on standard output.
        let to_standard_error =
            delivered.is_err() && !rendering_refused && self.routes_to_standard_error();
        let to_standard_output = !to_standard_error
            && delivered.as_ref().is_err_and(|failure| {
                matches!(failure, Failure::Raised(_)) && !refused_rendering(failure)
            })
            && self.routes_to_standard_output();
        let queued = delivered.is_err()
            && !to_standard_error
            && !to_standard_output
            && self.running_activation().is_some();
        if !queued {
            self.restore_failure_levels(outer);
            self.roots.activity_mut().pop_frame(temps);
        }
        match delivered {
            Ok(Delivered::Sent | Delivered::KeptBack) => {}
            Ok(Delivered::ToStandardError) => {
                self.trace.extend_from_slice(&line);
                if ended {
                    self.trace.extend_from_slice(crate::version::LINE_END);
                }
            }
            Ok(Delivered::ToStandardErrorAs(shown)) => {
                self.trace.extend_from_slice(&shown);
                if ended {
                    self.trace.extend_from_slice(crate::version::LINE_END);
                }
            }
            // A failure before the line reached a destination of the
            // program's own, such as making the `TraceObject` with the stack
            // exhausted, leaves the line to the error stream.
            Err(_) if to_standard_error => {
                self.trace.extend_from_slice(&line);
                if ended {
                    self.trace.extend_from_slice(crate::version::LINE_END);
                }
            }
            Err(_) if to_standard_output => self.write_out_line(&line),
            Err(failure) => {
                self.queue_trace_failure(failure, &line);
                return true;
            }
        }
        false
    }

    /// Whether `.TRACEOUTPUT` writes to standard error, or is not there.
    fn routes_to_standard_error(&mut self) -> bool {
        match self.local_route(b"TRACEOUTPUT") {
            Ok(Some(route)) if route != ObjRef::NIL => {
                self.route_ends_at(route, self.bootstrap_stderr)
            }
            _ => true,
        }
    }

    /// Whether `.TRACEOUTPUT` writes to standard output.
    fn routes_to_standard_output(&mut self) -> bool {
        match self.local_route(b"TRACEOUTPUT") {
            Ok(Some(route)) if route != ObjRef::NIL => {
                self.route_ends_at(route, self.bootstrap_stdout)
            }
            _ => false,
        }
    }

    /// Whether a trace line's failed delivery is waiting to be raised in the
    /// running activation, which traces nothing more until it is.
    pub(crate) fn trace_failure_queued(&self) -> bool {
        let Some(running) = self.running_activation() else {
            return false;
        };
        let here = running.id;
        self.activity
            .pending_traps
            .iter()
            .any(|pending| pending.trace_failure.is_some() && pending.activation == here)
    }

    /// The failure [`Interp::queue_trace_failure`] queued for the running
    /// activation, taken off the queue.
    #[cold]
    #[inline(never)]
    pub(crate) fn take_trace_failure(&mut self) -> Option<Failure> {
        let here = self.running_activation()?.id;
        let at =
            self.activity.pending_traps.iter().position(|pending| {
                pending.trace_failure.is_some() && pending.activation == here
            })?;
        self.activity
            .pending_traps
            .remove(at)
            .and_then(|pending| pending.trace_failure)
    }

    /// Raises now the refusal of a trace line this activation just wrote, so
    /// that the clause stops where the refused line stands, once a
    /// destination's `LINEOUT` raises.
    #[inline]
    pub(crate) fn raise_refused_trace(&mut self) -> Result<(), Failure> {
        if !self.activity.pending_traps.is_empty()
            && let Some(failure) = self.take_trace_failure()
        {
            return Err(failure);
        }
        Ok(())
    }

    /// The failed `LINEOUT` of a trace delivery: a condition the destination
    /// raised leaves the line on stdout, and the failure is raised in the traced activation at its
    /// clause's end; a refusal of this crate's writes no line. With no activation running the
    /// line is all there is.
    /// A refusal is never dropped: an activation that ends before a clause end
    /// raises it passes it to its caller ([`Interp::carry_trace_refusals`]).
    #[cold]
    #[inline(never)]
    fn queue_trace_failure(&mut self, failure: Failure, line: &[u8]) {
        let refusal = !matches!(failure, Failure::Raised(_));
        if self.running_activation().is_none() {
            self.write_out_line(line);
            if refusal {
                self.trace_refusal.get_or_insert(failure);
            }
            return;
        }
        if !refusal {
            self.write_out_line(line);
        }
        self.push_trace_failure(failure);
    }

    /// Queues `failure` for the running activation, whose clause raises it as it ends.
    fn push_trace_failure(&mut self, failure: Failure) {
        let Some(activation) = self.running_activation().map(|running| running.id) else {
            return;
        };
        if !matches!(failure, Failure::Raised(_)) {
            // So that its end runs `Interp::end_cold`, which carries the
            // refusal on.
            self.activation_mut().cold_mut();
        }
        self.activity.pending_traps.push_back(crate::PendingTrap {
            condition: b"SYNTAX".as_slice().into(),
            rc: None,
            description: None,
            object: None,
            activation,
            boundary: crate::TrapBoundary::Later,
            request: false,
            polled: false,
            wakes: false,
            signals: Vec::new(),
            fragment_depth: self.activity.fragment_depth,
            trace_failure: Some(failure),
        });
    }

    /// Moves each refusal [`Interp::queue_trace_failure`] queued for the
    /// activation now ending onto its caller, which raises it at its own
    /// clause's end, or with no caller onto the activity, which ends with it
    /// ([`Interp::trace_refusal`]).
    #[cold]
    #[inline(never)]
    pub(crate) fn carry_trace_refusals(&mut self) {
        let Some(ending) = self.running_activation().map(|activation| activation.id) else {
            return;
        };
        let caller = self
            .activity
            .suspended
            .last()
            .map(|activation| activation.id);
        let depth = self.activity.fragment_depth;
        let mut index = 0;
        while index < self.activity.pending_traps.len() {
            let pending = &mut self.activity.pending_traps[index];
            let refused = pending.activation == ending
                && pending
                    .trace_failure
                    .as_ref()
                    .is_some_and(|failure| !matches!(failure, Failure::Raised(_)));
            if !refused {
                index += 1;
                continue;
            }
            if let Some(caller) = caller {
                pending.activation = caller;
                pending.fragment_depth = depth;
                index += 1;
                continue;
            }
            let failure = self
                .activity
                .pending_traps
                .remove(index)
                .and_then(|pending| pending.trace_failure);
            if let Some(failure) = failure {
                self.trace_refusal.get_or_insert(failure);
            }
        }
    }

    /// Each line of an error report, delivered the way a trace line is: one
    /// `LINEOUT` per line -- three for an uncaught `1/0` -- and not one for the
    /// report.
    pub(crate) fn write_trace_report(&mut self, report: &[u8]) {
        self.forget_broken_off();
        let body = report.strip_suffix(b"\n").unwrap_or(report);
        for line in body.split(|&byte| byte == b'\n') {
            self.write_trace_report_line(line);
            if self.report_broken_off() {
                break;
            }
        }
    }

    /// Whether a halting signal broke off the last write to standard error. The rest of a report,
    /// or of the `<I<` lines of a HALT that no trap takes, is then not written: each line would
    /// wait for room again.
    pub(crate) fn report_broken_off(&self) -> bool {
        #[cfg(unix)]
        return self.sink_errors[1] == Some(libc::EINTR);
        #[cfg(not(unix))]
        return false;
    }

    /// Has [`Interp::report_broken_off`] answer for the writes from here on alone, also where a
    /// destination of the program's takes them and none reaches standard error.
    fn forget_broken_off(&mut self) {
        if self.report_broken_off() {
            self.sink_errors[1] = None;
        }
    }

    /// [`Interp::write_trace_report`] over the report's own lines, each
    /// delivered whole, with any line end it holds. `raised` is what they
    /// report: where that is a signal's HALT, they do not wait for room, so
    /// that a program that Ctrl-C ends does end though nobody reads it.
    ///
    /// **The levels the failure left are cleared first.** The lines are
    /// already rendered and hold all they report, and nothing reads the levels
    /// after the report, so delivering a line has no levels left to copy.
    ///
    /// Once the destination refuses a line, the rest of the report goes to
    /// stdout without it (r[env.objects.error.report]).
    pub(crate) fn write_trace_report_lines(&mut self, lines: &[Vec<u8>], raised: &crate::Raised) {
        self.clear_failure_levels();
        if raised.is_untrapped_halt() && self.activity.halted_by_signal {
            crate::standard_streams::without_waiting(|| self.write_report_lines(lines));
        } else {
            self.write_report_lines(lines);
        }
    }

    fn write_report_lines(&mut self, lines: &[Vec<u8>]) {
        self.forget_broken_off();
        let mut direct = false;
        for line in lines {
            if direct {
                self.write_out_line(line);
            } else {
                direct = self.write_trace_report_line(line);
                if self.report_broken_off() {
                    break;
                }
            }
        }
    }

    fn write_trace_report_line(&mut self, line: &[u8]) -> bool {
        if self.untraceable_code() {
            return false;
        }
        let start = self.trace.len();
        self.trace.extend_from_slice(line);
        self.trace.push(b'\n');
        self.route_trace_line_as(start, false)
    }

    /// The `TraceObject` carrying `line` and where it was traced, then its
    /// delivery.
    fn deliver_trace_line(
        &mut self,
        class: ObjRef,
        line: &[u8],
        entry: bool,
        variable: Option<crate::trace::TracedVariable>,
        rendering_refused: &mut bool,
    ) -> Result<Delivered, Failure> {
        let waiting = self.activity.waiting_traced.take();
        let thread = self.activity_number();
        let invocation = self.invocation_of(0).unwrap_or(0);
        let levels = crate::dispatch::context::live_levels(self);
        let frame = match levels.first() {
            Some(&level) => Some(self.frame_record(level)?),
            None => None,
        };
        let caller = match (entry, levels.get(1)) {
            (false, _) => None,
            (true, Some(&level)) => Some(CallerFrame::Of(self.frame_record(level)?)),
            (true, None) => Some(CallerFrame::Spawner),
        };
        let method = match (levels.first(), self.frame_at(0)) {
            (Some(crate::dispatch::context::LiveLevel::Activation(0)), Some(activation))
                if activation.entry == crate::activation::Entry::Method =>
            {
                activation.method_identity.as_ref().map(|identity| {
                    (
                        crate::guards::GuardKey {
                            object: identity.receiver,
                            scope: identity.scope,
                        },
                        activation.flags.guarded(),
                        activation.flags.reserved(),
                    )
                })
            }
            _ => None,
        };

        // **A call tail of the delivery's own**, so that a primitive method
        // the delivery sends parks its tail above every tail the traced code
        // parked: a `<I<` is delivered after its call tail is popped, at the
        // depth where the sender's primitive `NEW` waits.
        self.activity.call_tails.push(crate::run::CallTail::method(
            crate::CallContext::default(),
            self.save_clause_state(),
            0,
            None,
        ));
        let delivered = (|| -> Result<Delivered, Failure> {
            let caller_ref = self.caller();
            let Some(object) = self.send_message(class, b"NEW", None, &[], caller_ref)? else {
                return Err(Failure::Raised(Box::new(crate::error::Raised::syntax(
                    97,
                    1,
                    vec![b"TraceObject".to_vec()],
                ))));
            };
            self.roots.activity_mut().push_temp(object);
            let traced = Traced {
                thread,
                invocation,
                frame,
                caller,
                method,
                waiting,
                variable,
            };
            self.fill_trace_object(object, line, &traced)?;
            let caller_ref = self.caller();
            let notify = self
                .send_message(class, b"NOTIFY", None, &[], caller_ref)?
                .unwrap_or(ObjRef::NIL);
            if notify != ObjRef::NIL {
                let caller_ref = self.caller();
                self.send_message(notify, b"APPEND", None, &[Some(object)], caller_ref)?;
            }
            // The I/O exit's first pass.
            if self.exits.is_some() && self.trace_exit(line)? {
                return Ok(Delivered::KeptBack);
            }
            // The option the object was made under.
            let index = self.text(b"OPTION");
            self.roots.activity_mut().push_temp(index);
            let caller_ref = self.caller();
            let option = self
                .send_message(object, b"[]", None, &[Some(index)], caller_ref)?
                .unwrap_or(ObjRef::NIL);
            let letter = if option == ObjRef::NIL {
                b'N'
            } else {
                self.to_text(option).first().copied().unwrap_or(b'N')
            };
            if letter == b'P' {
                return Ok(Delivered::KeptBack);
            }
            if self.routes_to_standard_error() {
                // Even option N can have a custom MAKESTRING formatter. A condition the rendering
                // raises refuses the line, as a destination's does, unless it is the interpreter's
                // own (`r[class.traceobject.setmakestring.fails]`).
                let caller_ref = self.caller();
                let shown = self
                    .send_message(object, b"MAKESTRING", None, &[], caller_ref)
                    .inspect_err(|failure| *rendering_refused = refused_rendering(failure))?
                    .unwrap_or(ObjRef::NIL);
                let shown = self.to_text(shown).to_vec();
                return Ok(Delivered::ToStandardErrorAs(shown));
            }
            let Some(route) = self.local_route(b"TRACEOUTPUT")? else {
                return Ok(Delivered::ToStandardError);
            };
            let floor =
                Some(self.activity.suspended.len() + usize::from(self.activity.running.is_some()));
            if let Some(delivery) = self.activity.delivery.as_deref_mut() {
                delivery.floor = floor;
            }
            self.deliver_on_own_activity(route, object)
        })();
        self.activity.call_tails.pop();
        delivered
    }

    /// `route~lineout(object)`, sent on an activity of its own that runs as
    /// part of the running one (`r[instr.trace.delivery.owner]`), and waited
    /// for here. The delivery runs before any other activity that is ready,
    /// so no other line comes between. With no Rust frame of the running
    /// activity below it, the destination can wait for another activity and
    /// give up its slices like any other code (`r[instr.trace.delivery.others]`).
    /// Its failure comes back as it was raised, with the levels it unwound.
    fn deliver_on_own_activity(
        &mut self,
        route: ObjRef,
        object: ObjRef,
    ) -> Result<Delivered, Failure> {
        let Some(class) = self.rexx_package_class(b"MESSAGE") else {
            return Err(crate::Loud::environment_symbol(b".MESSAGE").into());
        };
        let name = self.text(crate::dispatch::LINEOUT);
        self.roots.activity_mut().push_temp(name);
        let form = self.text(b"I");
        self.roots.activity_mut().push_temp(form);
        let caller_ref = self.caller();
        let message = self
            .send_message(
                class,
                b"NEW",
                None,
                &[Some(route), Some(name), Some(form), Some(object)],
                caller_ref,
            )?
            .unwrap_or(ObjRef::NIL);
        self.roots.activity_mut().push_temp(message);
        let me = self.running_activity();
        let delivery = crate::dispatch::start_trace_delivery(self, message)?;
        self.activities.delivery_owners.insert(delivery, me);
        self.activities.handoff = Some(delivery);
        let caller_ref = self.caller();
        let waited = self.send_message(message, b"WAIT", None, &[], caller_ref);
        self.activities.delivery_owners.remove(&delivery);
        if self.activities.handoff == Some(delivery) {
            self.activities.handoff = None;
        }
        // The delivery's clauses spent the countdown: a pending reserve of
        // the traced method is served at its next clause.
        self.clause_countdown = 1;
        waited?;
        if let Some(failure) = self.activity.delivery_failure.take() {
            return Err(failure);
        }
        Ok(Delivered::Sent)
    }

    /// Puts the entries of `line` into `object`, its new `TraceObject`
    /// (`class.traceobject.entries`). `ISWAITING` is there where [`Traced::waiting`] says so.
    fn fill_trace_object(
        &mut self,
        object: ObjRef,
        line: &[u8],
        traced: &Traced,
    ) -> Result<(), Failure> {
        // An override of PUT runs between the entries.
        if let Some(value) = traced.variable.as_ref().and_then(|variable| variable.value) {
            self.roots.activity_mut().push_temp(value);
        }
        let interpreter = self.counted(1);
        self.trace_object_put(object, b"INTERPRETER", interpreter)?;
        let invocation = self.counted(usize::cast_from(traced.invocation));
        self.trace_object_put(object, b"INVOCATION", invocation)?;
        let thread = self.counted(usize::cast_from(traced.thread));
        self.trace_object_put(object, b"THREAD", thread)?;
        let text = self.text(line);
        self.trace_object_put(object, b"TRACELINE", text)?;
        let frame = match traced.frame {
            Some(frame) => self.frame_table(Some(frame))?,
            None => ObjRef::NIL,
        };
        self.trace_object_put(object, b"STACKFRAME", frame)?;
        if let Some(caller) = &traced.caller {
            let frame = match caller {
                CallerFrame::Of(frame) => self.frame_table(Some(*frame))?,
                CallerFrame::Spawner => self.spawner_table()?,
            };
            self.trace_object_put(object, b"CALLERSTACKFRAME", frame)?;
        }
        if let Some((key, guarded, reserved)) = traced.method {
            let pool = self.activities.guards.pool_number(key);
            let pool = self.counted(usize::cast_from(pool));
            self.trace_object_put(object, b"ATTRIBUTEPOOL", pool)?;
            let locks = self.counted(usize::cast_from(self.guard_count(key)));
            self.trace_object_put(object, b"SCOPELOCKCOUNT", locks)?;
            self.trace_object_put(object, b"HASSCOPELOCK", crate::eval::logical(reserved))?;
            self.trace_object_put(object, b"ISGUARDED", crate::eval::logical(guarded))?;
            self.trace_object_put(object, b"RECEIVER", key.object)?;
        }
        if let Some(waiting) = traced.waiting {
            self.trace_object_put(object, b"ISWAITING", crate::eval::logical(waiting))?;
        }
        if let Some(variable) = &traced.variable {
            let table = self.variable_table(variable)?;
            self.trace_object_put(object, b"VARIABLE", table)?;
        }
        Ok(())
    }

    /// A new `StringTable` that describes the level of `frame`, a `StackFrame` and its executable,
    /// with the entries of `STACKFRAME` (`class.traceobject.entries`). It is empty for `None`.
    fn frame_table(&mut self, frame: Option<(ObjRef, ObjRef)>) -> Result<ObjRef, Failure> {
        let table = crate::dispatch::hash::new_string_table(self)?;
        self.roots.activity_mut().push_temp(table);
        if let Some((frame, executable)) = frame {
            for name in [
                b"ARGUMENTS".as_slice(),
                b"INVOCATION",
                b"LINE",
                b"NAME",
                b"TRACELINE",
                b"TYPE",
            ] {
                self.frame_entry_into(table, frame, name)?;
            }
            self.frame_entry_into(table, frame, b"TARGET")?;
            crate::dispatch::hash::directory_put(self, table, b"EXECUTABLE", executable)?;
        }
        Ok(table)
    }

    /// A new `StringTable` that describes the variable that a line shows, with the entries of
    /// `VARIABLE` (`class.traceobject.entries`).
    fn variable_table(
        &mut self,
        variable: &crate::trace::TracedVariable,
    ) -> Result<ObjRef, Failure> {
        let table = crate::dispatch::hash::new_string_table(self)?;
        self.roots.activity_mut().push_temp(table);
        let name = match &variable.name {
            Some(name) => self.text(name),
            None => ObjRef::NIL,
        };
        self.roots.activity_mut().push_temp(name);
        crate::dispatch::hash::directory_put(self, table, b"NAME", name)?;
        let value = variable.value.unwrap_or(ObjRef::NIL);
        crate::dispatch::hash::directory_put(self, table, b"VALUE", value)?;
        let assignment = crate::eval::logical(variable.assignment);
        crate::dispatch::hash::directory_put(self, table, b"ASSIGNMENT", assignment)?;
        Ok(table)
    }

    /// `PUT` of `value` under `name` on the `TraceObject` being built. A
    /// `StringTable` takes the put through the message; `t[i] = v` sends `t~"[]="(v, i)`, so the value
    /// leads.
    fn trace_object_put(
        &mut self,
        object: ObjRef,
        name: &[u8],
        value: ObjRef,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        let index = self.text(name);
        self.roots.activity_mut().push_temp(index);
        let caller = self.caller();
        self.send_message(object, b"PUT", None, &[Some(value), Some(index)], caller)?;
        Ok(())
    }

    /// The `StackFrame` of `level` and its executable (`.nil` where this
    /// crate has no object for it), rooted as temporaries.
    pub(crate) fn frame_record(
        &mut self,
        level: crate::dispatch::context::LiveLevel,
    ) -> Result<(ObjRef, ObjRef), Failure> {
        let frame = crate::dispatch::context::build_live_frame(self, level)?;
        self.roots.activity_mut().push_temp(frame);
        let executable = match level {
            crate::dispatch::context::LiveLevel::Activation(depth) => {
                crate::dispatch::context::executable_at(self, depth).unwrap_or(ObjRef::NIL)
            }
            _ => crate::dispatch::context::executable_of(self, frame).unwrap_or(ObjRef::NIL),
        };
        self.roots.activity_mut().push_temp(executable);
        Ok((frame, executable))
    }

    /// What `frame` answers to `name`, put in `table` under `name`.
    fn frame_entry_into(
        &mut self,
        table: ObjRef,
        frame: ObjRef,
        name: &[u8],
    ) -> Result<(), Failure> {
        let caller = self.caller();
        let value = self
            .send_message(frame, name, None, &[], caller)?
            .unwrap_or(ObjRef::NIL);
        self.roots.activity_mut().push_temp(value);
        crate::dispatch::hash::directory_put(self, table, name, value)
    }

    /// The table of the frame that started this activity, with the spawner's
    /// number as its `THREAD`, built once; `.nil` for main.
    fn spawner_table(&mut self) -> Result<ObjRef, Failure> {
        match self.activity.spawner {
            None => Ok(ObjRef::NIL),
            Some(crate::activity::Spawner::Table(table)) => Ok(table),
            Some(crate::activity::Spawner::Frame { thread, frame }) => {
                let table = self.frame_table(frame)?;
                let thread = self.counted(usize::cast_from(thread));
                self.roots.activity_mut().push_temp(thread);
                crate::dispatch::hash::directory_put(self, table, b"THREAD", thread)?;
                self.activity.spawner = Some(crate::activity::Spawner::Table(table));
                Ok(table)
            }
        }
    }

    /// What a spawned activity records of the running one for its
    /// `CALLERSTACKFRAME`: its number and the frame of the innermost level.
    pub(crate) fn spawner_of_running(&mut self) -> Result<crate::activity::Spawner, Failure> {
        let thread = self.activity_number();
        // The method that starts the activity can be listed itself.
        let level = crate::dispatch::context::live_levels(self)
            .into_iter()
            .find(|level| !matches!(level, crate::dispatch::context::LiveLevel::Method(_)));
        let frame = match level {
            Some(level) => Some(self.frame_record(level)?),
            None => None,
        };
        Ok(crate::activity::Spawner::Frame { thread, frame })
    }
}

/// What a line of trace says about the code it comes from, for its `TraceObject`.
struct Traced {
    /// The number of the activity (`class.rexxcontext.numbers`).
    thread: u32,
    /// The number of the invocation.
    invocation: u32,
    /// The `StackFrame` of the traced code and its executable, as
    /// [`Interp::frame_record`] answers them. `None` where no code runs.
    frame: Option<(ObjRef, ObjRef)>,
    /// Where the code that called the traced one is, for a `>I>` line.
    caller: Option<CallerFrame>,
    /// The object and the scope of a traced method, whether the method is guarded, and whether it
    /// has the scope for itself.
    method: Option<(crate::guards::GuardKey, bool, bool)>,
    /// Whether the method waits for its scope, where the line is one that says so.
    waiting: Option<bool>,
    /// The variable that a `>V>` or `>=>` line shows.
    variable: Option<crate::trace::TracedVariable>,
}

/// Where a `>I>` line's `CALLERSTACKFRAME` comes from.
enum CallerFrame {
    /// The level below the traced one.
    Of((ObjRef, ObjRef)),
    /// None below it: the frame that started this activity.
    Spawner,
}

#[cfg(test)]
mod tests;

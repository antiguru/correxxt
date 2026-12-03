//! One Rexx clause: which line it is, and what has to happen when it ends.

use std::time::{Duration, Instant};

use crate::run::Flow;
use crate::{Ended, Failure, Interp, ObjRef};

/// A wall-clock bound on a whole run, honoured at the clause boundary and
/// unset by default.
pub(crate) struct Deadline {
    /// When the run must stop.
    at: Instant,
    /// Whether the clock has already been found past [`Deadline::at`].
    expired: bool,
}

impl Deadline {
    /// Clauses between two visits to [`Interp::countdown_reached`], with or
    /// without a deadline.
    pub(crate) const CLAUSES_PER_CHECK: u32 = 1024;

    /// A bound `limit` from now.
    #[expect(clippy::disallowed_methods, reason = "the run's deadline")]
    pub(crate) fn starting_now(limit: Duration) -> Deadline {
        Deadline {
            at: Instant::now() + limit,
            expired: false,
        }
    }
}

/// Proof that the clause about to be opened has had the deadline counted
/// against it.
pub(crate) struct DeadlineCounted(());

/// Every piece of state `Op::Clause`'s region sets fresh, unconditionally, on
/// **every** instruction it steps -- and so every field a caller pushing a
/// nested activation (`Interp::invoke_call`, `run/call.rs`) must save before the
/// callee runs and restore after it returns, because the callee's own
/// `Op::Clause`'s region calls overwrite these exactly as the caller's own
/// next clause would.
pub(crate) struct ClauseState {
    /// The indent (`static_indent`, spaces already doubled) an intermediate
    /// value line traces at right now -- the one piece of state `eval`'s own
    /// single insertion point needs that `eval`'s signature does not otherwise
    /// carry, a persistent field every value or variable trace call reads,
    /// never threaded as a parameter through evaluation. Set once per traced
    /// clause, at whichever call site already computed that clause's own indent
    /// for the `*-*` echo or a `>K>` line -- `run.rs`'s own doc comments name
    /// each site.
    pub(crate) current_value_indent: usize,
    /// Whether the clause now running had instruction tracing in force **when
    /// it began**, which is the only thing an assignment's `>>>` echo is
    /// allowed to consult.
    pub(crate) instructions_traced_at_entry: bool,
    /// Instance SetTrace enabled result tracing while this clause was open.
    /// A CALL already in progress does not gain a result echo.
    pub(crate) instance_trace_started: bool,
    /// The line the clause currently being stepped starts at -- **`SIGL`'s** own value, one
    /// control transfer away from being read, and the exact analogue of
    /// `current_value_indent` just above: `Interp::invoke_call` (`CALL`, and
    /// `NodeKind::Call`'s expression form through `eval_call`, `eval.rs`) and `SIGNAL`'s
    /// own two `step` arms all need "which line is this transfer's own", and `eval_call`
    /// reaches `invoke_call` from arbitrarily deep inside an expression tree with no
    /// `source`/ `instruction` of its own to compute it from -- threading either through
    /// `eval`/`eval_node`'s entire recursive call graph is exactly the "every arm in
    /// `eval.rs`" retrofit `current_value_indent`'s own doc comment already declined for
    /// the identical reason. Set unconditionally by `Op::Clause`'s region, via
    /// `clause_line`, which honours `clause_line_override` the same way `clause_site` does
    /// -- so a `SIGNAL`/`CALL` fired from inside an `INTERPRET` fragment reads the
    /// *enclosing* `INTERPRET` clause's own line, as an interpret-created activation
    /// delegates a `SIGNAL` to its parent rather than setting `SIGL` itself, so what ends
    /// up in `SIGL` is the parent's own currently-executing instruction -- the `INTERPRET`
    /// clause -- and this field reproduces that observable answer (`run_fragment` runs
    /// inside the creating activation, not a nested one of its own).
    current_clause_line: usize,
    /// The index, in the running activation's own body, of the clause being
    /// stepped -- the one piece `StackFrame~traceLine` needs that the two
    /// fields above do not carry, since a clause's *text* is its
    /// instruction's `clause_span` and nothing else records which
    /// instruction is running (`Activation::pc` stands on the enclosing
    /// construct, per [`crate::activation::ClauseSnapshot`]).
    pub(crate) current_clause_index: usize,
}

impl ClauseState {
    /// The current clause's line -- `SIGL`'s own value.
    pub(crate) fn line(&self) -> usize {
        self.current_clause_line
    }

    /// The clause index [`ClauseState::current_clause_index`] holds.
    pub(crate) fn clause_index(&self) -> usize {
        self.current_clause_index
    }

    /// Moves the running clause to `line`, for a condition the clause raises
    /// at another clause's line (`r[instr.select.handlers.nomatch]`).
    pub(crate) fn relocate(&mut self, line: usize) {
        self.current_clause_line = line;
    }

    /// The zero state `Interp::new` starts from.
    pub(crate) fn new() -> ClauseState {
        ClauseState {
            current_value_indent: 0,
            current_clause_line: 0,
            current_clause_index: 0,
            // `false` is the state an interpreter with nothing running is in,
            // matching `Activity::trace_cache`'s own `TraceMode::OFF`.
            instructions_traced_at_entry: false,
            instance_trace_started: false,
        }
    }
}

/// A `ClauseState` taken out of an `Interp` so it can be put back -- and
/// nothing else.
pub(crate) struct SavedClauseState(ClauseState);

impl SavedClauseState {
    /// The state itself, for an activity that starts from it.
    pub(crate) fn into_state(self) -> ClauseState {
        self.0
    }

    /// The saved intermediate-value indent, which `Interp::invoke_call`
    /// reads to compute the callee's own base indent (that clause's printed
    /// indent plus two, D2r).
    pub(crate) fn value_indent(&self) -> usize {
        self.0.current_value_indent
    }
}

/// What a clause resolved to, for the one thing a boundary needs from it:
/// a value that has to stay rooted while a `CALL ON` handler runs.
pub(crate) trait ClauseValue {
    /// The value to root across a delivered handler, if any.
    fn rooted(&self) -> Option<ObjRef>;
}

impl ClauseValue for Flow {
    /// `flow` may carry an `ObjRef` whose one-clause temps frame is already
    /// popped, and the handler is a nested activation that allocates, so the
    /// value is rooted across it. Measured with a negative control: without
    /// the `push_temp` in `in_clause` a `Flow::Return` and a `Flow::Exit`
    /// program each panic on `a live value` under collect-on-every-
    /// allocation.
    fn rooted(&self) -> Option<ObjRef> {
        match self {
            Flow::Return(Some(value)) | Flow::Exit(Some(value)) => Some(*value),
            _ => None,
        }
    }
}

impl ClauseValue for () {
    /// A loop header, a `WHILE`/`UNTIL` re-test and a `SELECT CASE`
    /// expression all produce no `Flow` at all, so there is nothing whose
    /// only root was this clause's frame.
    fn rooted(&self) -> Option<ObjRef> {
        None
    }
}

impl ClauseValue for bool {
    /// An `IF`'s or a `WHEN`'s condition: the answer is a Rexx logical
    /// value, already consumed into a `bool` by `condition_value`, so no
    /// `ObjRef` escapes this clause.
    fn rooted(&self) -> Option<ObjRef> {
        None
    }
}

/// A clause boundary that is open: [`Interp::enter_clause`] makes one and
/// [`Interp::leave_clause`] spends it.
#[must_use]
pub(crate) struct ClauseEntry(());

/// How [`Interp::in_clause`] finished.
pub(crate) enum ClauseOutcome<T> {
    /// The clause ran, successfully or not, and here is what it produced.
    Ran(Result<T, Failure>),
    /// A `CALL ON` handler ran at this clause's boundary and ended the whole
    /// program.
    Ended(HandlerExit),
}

/// A delivered `CALL ON` handler ended the program with `EXIT`.
pub(crate) struct HandlerExit(Option<ObjRef>);

impl HandlerExit {
    /// The value the handler exited with.
    pub(crate) fn value(self) -> Option<ObjRef> {
        self.0
    }

    /// The only constructor, and it is the invariant rather than a wrapper
    /// around it: an `Ended::Returned` answers `None`, because a handler that
    /// *returned* resumes the interrupted clause and has not ended anything.
    /// A caller that routes the wrong variant here therefore gets "carry on",
    /// which is the correct behaviour, rather than a `RETURN` silently
    /// rendered as an `EXIT` -- the shape re-review 3's NEW-6 named.
    pub(crate) fn from_ended(ended: Ended) -> Option<HandlerExit> {
        match ended {
            Ended::Exited(value) => Some(HandlerExit(value)),
            Ended::Returned(_) => None,
        }
    }
}

impl Interp {
    /// Runs one Rexx clause: `line` is the clause's own line, `body` is the
    /// whole of the clause.
    #[inline(always)]
    pub(crate) fn in_clause<T: ClauseValue>(
        &mut self,
        line: usize,
        body: impl FnOnce(&mut Self) -> Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        let counted = self.count_clause_against_deadline(false)?;
        self.in_counted_clause(line, counted, body)
    }

    /// [`Interp::in_clause`] for a clause already `counted`.
    #[inline(always)]
    pub(crate) fn in_counted_clause<T: ClauseValue>(
        &mut self,
        line: usize,
        counted: DeadlineCounted,
        body: impl FnOnce(&mut Self) -> Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        let entry = self.enter_clause(line, counted);
        let ran = body(self);
        self.leave_clause(entry, ran)
    }

    /// Opens the clause at `line`: everything [`Interp::in_clause`] does before
    /// the clause's own work runs.
    #[inline(always)]
    pub(crate) fn enter_clause(&mut self, line: usize, counted: DeadlineCounted) -> ClauseEntry {
        let DeadlineCounted(()) = counted;
        // **The argument stack is empty at every clause boundary**, and this
        // is what keeps that true when a clause is abandoned part-way through
        // pushing a call's run: a trapped `NOVALUE` on a second argument
        // leaves the first standing, and nothing later would take it. Every
        // ordinary call removes its own run, so this stores a length that is
        // already zero. Measured: 200,000 abandoned pushes grew the process
        // by 3.3 MB without it.
        self.activity.value_buffer.clear();
        self.activity.clause_state.instance_trace_started = false;
        // **Tripwire.** A condition queued by
        // this activation's clause at line L that is still waiting when a
        // clause at a *different* line begins means some construct resolved
        // an instruction inside its own `step` without ending its header
        // clause first. The handler would then report `SIGL` for the wrong clause.
        // Keyed as `deliver_pending_traps` keys a delivery: a condition queued
        // in an enclosing fragment's queue waits for that fragment's boundary.
        debug_assert!(
            self.activity.clause_state.current_clause_line == line
                || !self.activity.pending_traps.iter().any(|pending| {
                    !pending.queued_during_delivery
                        && pending.activation == self.activation().id
                        && pending.fragment_depth == self.activity.fragment_depth
                }),
            "a clause at line {} began while a condition queued by this activation's clause at \
             line {} was still waiting: some construct ran an instruction inside its own step \
             without ending its header clause first",
            line,
            self.activity.clause_state.current_clause_line
        );
        self.activity.clause_state.current_clause_line = line;
        ClauseEntry(())
    }

    /// Makes the clause compiled code opened the running one, as
    /// [`Interp::enter_stepped_clause`] would have for a tabled clause with
    /// nothing pending: its instruction, line and indent, and the trace
    /// setting it began under.
    #[cfg(feature = "jit")]
    pub(crate) fn enter_compiled_clause(&mut self, index: usize, line: usize, indent: usize) {
        let all = self.trace_mode().all;
        let state = &mut self.activity.clause_state;
        state.current_clause_index = index;
        state.current_clause_line = line;
        state.current_value_indent = indent;
        state.instructions_traced_at_entry = all;
        state.instance_trace_started = false;
    }

    /// The entry for a clause whose boundary compiled code opened itself
    /// (`crate::ir::drive::jit_host`), which makes exactly the writes this
    /// function makes, and opens only while the value buffer is empty
    /// (`Driven::steady`). The buffer may hold the clause's own arguments by
    /// the time the clause is adopted: compiled code pushes them itself.
    #[cfg(feature = "jit")]
    pub(crate) fn adopt_clause_entry(&self) -> ClauseEntry {
        ClauseEntry(())
    }

    /// Counts one clause against this run's deadline, and answers the proof
    /// [`Interp::enter_clause`] needs. Only a clause a root driver can leave
    /// `yields` its activity's slice.
    #[inline(always)]
    pub(crate) fn count_clause_against_deadline(
        &mut self,
        yields: bool,
    ) -> Result<DeadlineCounted, Failure> {
        self.clause_countdown -= 1;
        if self.clause_countdown == 0 {
            self.countdown_reached(yields)?;
        }
        Ok(DeadlineCounted(()))
    }

    /// Hands back the count `counted` stands for, for a clause that another
    /// op counts as it opens it.
    #[inline(always)]
    pub(crate) fn uncount_clause(&mut self, counted: DeadlineCounted) {
        let DeadlineCounted(()) = counted;
        self.clause_countdown += 1;
    }

    /// Reads the clock and either ends the run or reloads the countdown and
    /// serves the requests pending.
    #[cold]
    #[inline(never)]
    #[expect(clippy::disallowed_methods, reason = "the run's deadline")]
    fn countdown_reached(&mut self, yields: bool) -> Result<(), Failure> {
        #[cfg(test)]
        COUNTDOWN_VISITS.with(|visits| visits.set(visits.get() + 1));
        if let Some(deadline) = &mut self.deadline
            && (deadline.expired || Instant::now() >= deadline.at)
        {
            // Reloaded to 1, so the very next clause lands here again and
            // fails too. A run that has outlived its bound does not get to
            // resume because a caller swallowed one failure.
            deadline.expired = true;
            self.clause_countdown = 1;
            return Err(Failure::Deadline);
        }
        self.clause_countdown = Deadline::CLAUSES_PER_CHECK;
        self.serve_requests(yields)
    }

    /// Stops the timer's slices while this thread idles, and has the next
    /// clause decide again whether they are wanted.
    ///
    /// A visit of the clause countdown arms the slices while work is in
    /// flight off the baton, so that an activity its end readies gets its
    /// turn; only a switch with nothing in flight disarmed them. An idle
    /// interpreter runs no activity a slice could end, yet stayed armed for
    /// as long as anything was in flight, and the timer thread woke every
    /// slice (24 ms) to set a request nobody read: with a hundred activities
    /// parked in socket waits, about 42 wakes a second of an otherwise idle
    /// process (#591). Fewer showed none only because their clauses did not
    /// add up to a countdown visit while a wait was in flight.
    fn disarm_while_idle(&mut self) {
        self.timer.disarm();
        self.clause_countdown = 1;
    }

    /// Blocks this thread until `due` or a post to the inbox, whose
    /// completions it files, or fails where the run's deadline comes first.
    #[expect(clippy::disallowed_methods, reason = "the run's deadline")]
    pub(crate) fn idle_until(&mut self, due: Instant) -> Result<(), Failure> {
        if self.sim.is_some() {
            return self.sim_idle_until(due);
        }
        self.disarm_while_idle();
        self.hand_over_output();
        if let Some(deadline) = &self.deadline
            && (deadline.expired || deadline.at <= due)
        {
            let at = deadline.at;
            // A post ends the idle early; a wake with nothing posted may be
            // one left from an earlier idle, so the clock decides.
            while !self.deadline_expired() && Instant::now() < at {
                let posted = self.timer.idle_until(at);
                if !posted.is_empty() {
                    self.file_completions(posted, crate::scheduler::DrainAt::Stopped);
                    return Ok(());
                }
            }
            return Err(self.expire_deadline());
        }
        let posted = self.timer.idle_until(due);
        self.file_completions(posted, crate::scheduler::DrainAt::Stopped);
        Ok(())
    }

    /// Blocks this thread until something is posted to the inbox, whose
    /// completions it files, or fails where the run's deadline comes first.
    pub(crate) fn idle_for_posts(&mut self) -> Result<(), Failure> {
        if self.sim.is_some() {
            if self.sim_native_pool() {
                if self.deadline_passed() {
                    return Err(self.expire_deadline());
                }
                if self.sim_deliver_native(None) {
                    return self.sim_breached();
                }
            }
            return Err(self.sim_unpostable_wait());
        }
        if let Some(deadline) = &self.deadline {
            return self.idle_until(deadline.at);
        }
        self.disarm_while_idle();
        self.hand_over_output();
        let posted = self.timer.idle();
        self.file_completions(posted, crate::scheduler::DrainAt::Stopped);
        Ok(())
    }

    /// Whether the run's deadline, which is real time in every mode, has
    /// passed.
    #[expect(clippy::disallowed_methods, reason = "the run's deadline")]
    pub(crate) fn deadline_passed(&self) -> bool {
        self.deadline
            .as_ref()
            .is_some_and(|deadline| deadline.expired || Instant::now() >= deadline.at)
    }

    /// Marks the run's deadline passed, so every later clause fails too.
    pub(crate) fn expire_deadline(&mut self) -> Failure {
        if let Some(deadline) = &mut self.deadline {
            deadline.expired = true;
        }
        self.clause_countdown = 1;
        Failure::Deadline
    }

    /// Whether this run was cut short by its deadline.
    pub(crate) fn deadline_expired(&self) -> bool {
        self.deadline
            .as_ref()
            .is_some_and(|deadline| deadline.expired)
    }

    /// Closes the clause `entry` opened, around `ran` -- everything
    /// [`Interp::in_clause`] does once the clause's own work has run.
    #[inline(always)]
    pub(crate) fn leave_clause<T: ClauseValue>(
        &mut self,
        entry: ClauseEntry,
        ran: Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        let ClauseEntry(()) = entry;
        self.clause_boundary(ran)
    }

    /// The boundary [`Interp::leave_clause`] runs, for a clause whose entry
    /// is held by a region that closes without one: a loop's header test,
    /// whose region closes as its `DO` instruction's does.
    #[inline(always)]
    pub(crate) fn clause_boundary<T: ClauseValue>(
        &mut self,
        ran: Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        let Ok(value) = &ran else {
            // A clause that is unwinding never reached a boundary, so it
            // delivers nothing.
            return Ok(ClauseOutcome::Ran(ran));
        };
        // The halt and trace exits, ahead of the conditions the boundary
        // delivers; their failure is the clause's.
        if self.clause_exits {
            if let Some(value) = value.rooted() {
                self.roots.activity_mut().push_temp(value);
            }
            if let Err(failure) = self.run_clause_exits() {
                return Ok(ClauseOutcome::Ran(Err(failure)));
            }
            // The heap passed its limit at the last collection
            // (r[env.invocation.heap-limit.raise]): raised as a halt is, at the
            // end of the clause of a user program that was running.
            if self.heap_over_limit && self.running_user_program() {
                self.heap_limit_raised();
                return Err(crate::error::Raised::system_resources().into());
            }
        }
        if self.activity.pending_traps.is_empty() {
            return Ok(ClauseOutcome::Ran(ran));
        }
        if let Some(value) = value.rooted() {
            self.roots.activity_mut().push_temp(value);
        }
        match self.deliver_pending_traps()? {
            Some(exit) => Ok(ClauseOutcome::Ended(exit)),
            None => Ok(ClauseOutcome::Ran(ran)),
        }
    }

    /// Closes the clause `entry` opened **without running its boundary**.
    #[inline(always)]
    pub(crate) fn leave_clause_without_boundary<T: ClauseValue>(
        &self,
        entry: ClauseEntry,
        ran: Result<T, Failure>,
    ) -> Result<ClauseOutcome<T>, Failure> {
        let ClauseEntry(()) = entry;
        Ok(ClauseOutcome::Ran(ran))
    }

    /// Spends `entry` with **no boundary and no value at all**, for a clause
    /// that produced neither a `Flow` nor a failure at a moment when
    /// `pending_traps` is empty.
    #[inline(always)]
    pub(crate) fn spend_clause_entry(&self, entry: ClauseEntry) {
        debug_assert!(
            self.activity.pending_traps.is_empty(),
            "a clause boundary was skipped while a condition was queued for it"
        );
        let ClauseEntry(()) = entry;
    }

    /// Makes the clause on `line` the running one for an activation with no
    /// stepped clause of its own, a `::CONSTANT` expression's, before
    /// [`Interp::restore_clause_state`] puts the caller's back.
    pub(crate) fn enter_directive_clause(&mut self, line: usize) {
        self.activity.clause_state = ClauseState {
            current_value_indent: 0,
            current_clause_line: line,
            // Names no instruction: the level's frame echoes the directive.
            current_clause_index: usize::MAX,
            instructions_traced_at_entry: self.trace_mode().all,
            instance_trace_started: false,
        };
    }

    /// Takes a copy of the clause state for `Interp::invoke_call` to put
    /// back after the callee has run.
    pub(crate) fn save_clause_state(&self) -> SavedClauseState {
        SavedClauseState(ClauseState {
            current_value_indent: self.activity.clause_state.current_value_indent,
            current_clause_line: self.activity.clause_state.current_clause_line,
            current_clause_index: self.activity.clause_state.current_clause_index,
            instructions_traced_at_entry: self.activity.clause_state.instructions_traced_at_entry,
            instance_trace_started: self.activity.clause_state.instance_trace_started,
        })
    }

    /// Puts back what [`Interp::save_clause_state`] took.
    pub(crate) fn restore_clause_state(&mut self, saved: SavedClauseState) {
        self.activity.clause_state = saved.0;
    }

    /// An instance SetTrace request can be delivered while a native CALL is
    /// waiting. Its new mode must not echo that already-open CALL's result.
    pub(crate) fn set_instance_activity_trace(&mut self, on: bool) {
        let had_results = self.trace_mode().results;
        self.set_external_trace(on);
        if on && !had_results && self.trace_mode().results {
            self.activity.clause_state.instance_trace_started = true;
        }
    }
}

// Test-only instrumentation: how many times the clause countdown has run out
// on this thread, which is how many clauses were counted, in steps of
// `Deadline::CLAUSES_PER_CHECK`.
#[cfg(test)]
thread_local! {
    static COUNTDOWN_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn countdown_visits() -> usize {
    COUNTDOWN_VISITS.with(std::cell::Cell::get)
}

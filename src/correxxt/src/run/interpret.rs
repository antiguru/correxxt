//! `INTERPRET` fragments, `DROP`, and the interactive debug pause.

use super::{
    BodyEngine, Code, Entry, Failure, Flow, Fragment, Instruction, InstructionKind, Interp, Loud,
    NameShape, ProgramSource, Rc, TraceEntry, VariableRef, raised_iterate_no_loop,
    raised_iterate_no_match, raised_leave_no_loop, raised_leave_no_match, shape_of,
    split_indirect_words, validate_indirect_word,
};

/// An `INTERPRET` fragment ready to run ([`Interp::prepare_fragment`]).
struct PreparedFragment {
    fragment: Rc<Fragment>,
    plan: crate::plan::Plan,
    chunk: crate::ir::Chunk,
}

#[cfg(test)]
thread_local! {
    /// For a test: whether the next read of a pause's line first asks every activity to halt,
    /// as a signal does, so that the halt is served while the read's `LINEIN` runs.
    pub(crate) static HALT_BEFORE_DEBUG_READ: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

impl Interp {
    /// Parses `text` as an `INTERPRET` fragment and compiles it. Not inlined,
    /// and its answer is boxed, so that what the parse and the compile need is
    /// off the stack before the fragment runs: a nested `INTERPRET` keeps a
    /// frame of [`Interp::run_fragment`] for each level.
    #[inline(never)]
    fn prepare_fragment(&mut self, text: Vec<u8>) -> Result<Box<PreparedFragment>, Failure> {
        // Read with the features of the package the running code belongs to,
        // and nothing of the string's own (`docs/design/experimental.md`).
        let features = self.activation().program.features;
        let source =
            correxxt_parse::ProgramSource::interpret(text, self.activity.clause_state.line())
                .with_features(features);
        let fragment: Rc<Fragment> = match correxxt_parse::fragment_from(source) {
            Ok(fragment) => Rc::new(fragment),
            Err(rejected) => return Err(self.raise_parse_failure(&rejected, None)),
        };

        // An owned `Fragment` would do here, since nothing but this loop reads
        // it. It is an `Rc` because an `INTERPRET` inside a fragment makes this
        // function reentrant and each level anchors its own.
        if let Some(level) = self.activity.fragments.last_mut() {
            level.fragment = Some(Rc::clone(&fragment));
        }
        let plan = self.fragment_plan(&fragment);
        let chunk = match self.compile_chunk(
            &fragment.body,
            &fragment.symbols,
            &plan,
            self.chunk_trace(),
        ) {
            Ok(chunk) => chunk,
            // A fragment past a width of its compiled form raises 5 at the
            // `INTERPRET`, where the running body's trap sees it as it sees a
            // syntax error in the string.
            Err(crate::ir::Refused::Body(_)) => {
                self.seal_site_level();
                return Err(crate::error::Raised::system_resources().into());
            }
            Err(crate::ir::Refused::Operand) => {
                self.seal_site_level();
                return Err(Loud::chunk_refused().into());
            }
        };
        // An `INTERPRET`ed string's loops stay driven: each execution compiles
        // a chunk of its own, so a compiled loop would be compiled again every
        // time, and no fragment is expected to be fast.
        #[cfg(feature = "jit")]
        chunk.jit.refuse_all();
        Ok(Box::new(PreparedFragment {
            fragment,
            plan,
            chunk,
        }))
    }

    /// Parses `text` as an `INTERPRET` fragment and runs it **inside the
    /// current activation**.
    /// ```text
    ///      2 *-*   leave outer
    ///      2 *-*   interpret "leave outer"
    /// ```
    pub(super) fn run_fragment(&mut self, text: Vec<u8>) -> Result<Flow, Failure> {
        let prepared = self.prepare_fragment(text)?;
        self.serve_halt_outside_fragment();
        let PreparedFragment {
            fragment,
            plan,
            chunk,
        } = &*prepared;
        let code = Code {
            body: &fragment.body,
            symbols: &fragment.symbols,
            // **A fragment carries its own plan, with every slot translated
            // into the enclosing frame** (`Interp::fragment_plan`). It needs
            // one because a fragment compiles, and a chunk's `Op::Load`
            // and `Op::Store` carry plan slots.
            plan: Some(plan),
        };
        // The literals this chunk interns are interned after this count.
        let interned_from = self.heap.immortal_count();
        // Truncated on the way out, so a temp this chunk leaks does not outlive it.
        let temps = self.roots.activity_mut().push_frame();
        let arena = self.roots.activity().frames();
        let registers = arena.reserve(chunk.registers);
        // `exit` inside `INTERPRET` ends the program, not the fragment, so
        // it has to propagate rather than stop here -- `run_bounded`'s own
        // catch-all does exactly that for anything it does not own, `Exit`
        // included, with nothing fragment-specific to add.
        let mut ran = self.run_bounded(
            &code,
            0,
            code.body.instructions.len(),
            Some(&fragment.source),
            BodyEngine::Chunk { chunk, registers },
        );
        // Released on both paths, exactly as `Interp::drive` does: a frame left
        // behind would keep its registers rooted for the rest of the run.
        arena.release(registers);
        self.roots.activity_mut().pop_frame(temps);
        self.release_fragment_literals(chunk, interned_from);
        if matches!(ran, Err(_) | Ok(Flow::Leave(..) | Flow::Iterate(..)))
            || !self.uninit_ready.is_empty()
        {
            self.settle_fragment_end(&mut ran, fragment);
        }
        ran
    }

    /// Lets go of the values that a fragment's chunk interned. Out of line, so
    /// that a nested `INTERPRET` keeps nothing of it on the stack.
    #[inline(never)]
    fn release_fragment_literals(&mut self, chunk: &crate::ir::Chunk, interned_from: usize) {
        self.heap.release_immortal(interned_from, |handle| {
            chunk.interned_values().any(|value| value == handle)
        });
        if !self.pinned_copies.is_empty() || self.site_hold_count != 0 {
            self.unpin_chunk_copies(chunk);
        }
    }

    /// Runs the `UNINIT`s a fragment that ended leaves ready, or makes `ran`
    /// the failure that ends it: its own, or 28 for a `LEAVE` or an `ITERATE`
    /// that found no loop in it. Out of line and in place, so that a nested
    /// `INTERPRET` keeps nothing of it on the stack.
    ///
    /// The exhausted search, at the fragment's own boundary rather than the
    /// program's: the `LEAVE`/`ITERATE` search does not cross an `INTERPRET`
    /// ([`Interp::run_fragment`] has the transcripts). Byte-identical in shape
    /// to `run_activation`'s own four arms, with the same four constructors,
    /// same `record_leave_failure` call -- because it is the same event
    /// happening at a different boundary.
    #[cold]
    #[inline(never)]
    fn settle_fragment_end(&mut self, ran: &mut Result<Flow, Failure>, fragment: &Fragment) {
        let left = match ran {
            Err(_) => None,
            Ok(Flow::Leave(name, origin)) => {
                self.record_leave_failure(origin);
                Some(match name {
                    None => raised_leave_no_loop(),
                    Some(id) => raised_leave_no_match(fragment.symbols.name(*id).as_bytes()),
                })
            }
            Ok(Flow::Iterate(name, origin)) => {
                self.record_leave_failure(origin);
                Some(match name {
                    None => raised_iterate_no_loop(),
                    Some(id) => raised_iterate_no_match(fragment.symbols.name(*id).as_bytes()),
                })
            }
            Ok(flow) => {
                if !self.uninit_ready.is_empty()
                    && let Err(failure) = self.drain_leaving_fragment(flow)
                {
                    *ran = Err(failure);
                }
                return;
            }
        };
        if let Some(raised) = left {
            *ran = Err(raised.into());
        }
        if let Err(failure) = ran {
            self.capture_fragment_frame(failure);
            self.seal_site_level();
        }
    }

    /// Serves a halt posted while the text was translated: it belongs to the
    /// `INTERPRET` clause, so it is queued at the depth outside the text,
    /// whose own clauses don't take it (`r[conc.halt.signal.work]`).
    /// Out of line, so that a nested `INTERPRET` keeps nothing of it on the stack.
    #[inline(never)]
    fn serve_halt_outside_fragment(&mut self) {
        self.activity.fragment_depth -= 1;
        self.serve_posted_halt();
        self.activity.fragment_depth += 1;
    }

    /// Where an `EXIT` in the text of an `INTERPRET` ends the running routine
    /// or method, a halt that the `INTERPRET` clause owes passes to the clause
    /// that called it, and is lost where the program or a message's activity
    /// ends (`r[conc.halt.signal.work]`). The `EXIT` ends the internal calls on
    /// the way too.
    #[cold]
    #[inline(never)]
    pub(super) fn pass_halt_out_of_exit(&mut self) {
        let here = self.activation().id;
        let Some(at) = self
            .activity
            .pending_traps
            .iter()
            .position(|pending| pending.request && pending.activation == here)
        else {
            return;
        };
        let mut fragments = self.activity.fragments.iter().rev().peekable();
        let mut depth = self.activity.fragment_depth;
        let mut callers = self.activity.suspended.iter().rev();
        let mut ending = self.activation();
        let caller = loop {
            while fragments
                .next_if(|level| level.owner == ending.id)
                .is_some()
            {
                depth -= 1;
            }
            let caller = callers.next();
            match caller {
                Some(caller) if ending.entry == Entry::InternalCall => ending = caller,
                _ => break caller.map(|caller| caller.id),
            }
        };
        match caller {
            Some(caller) => {
                let halt = &mut self.activity.pending_traps[at];
                halt.activation = caller;
                halt.fragment_depth = depth;
            }
            None => {
                self.activity.pending_traps.remove(at);
            }
        }
    }

    /// An `INTERPRET` activation leaves through the `RETURNED` block that runs
    /// the `UNINIT`s a collection readied, a
    /// `SIGNAL` out of it too.
    #[cold]
    #[inline(never)]
    fn drain_leaving_fragment(&mut self, flow: &Flow) -> Result<(), Failure> {
        let value = match flow {
            Flow::Next | Flow::Signal(_) => None,
            Flow::Return(value) | Flow::Exit(value) => *value,
            _ => return Ok(()),
        };
        self.run_uninits_at_return(value)
    }

    /// Drops one `DROP` target: a plain variable, a whole stem, one tail, or
    /// the `(v)` indirect form.
    /// ```text
    /// a=1; b=2; v='a b'      ; drop (v); say a; say b   ->  A / B  (both dropped)
    /// x=1;      v=' x '      ; drop (v); say x           ->  X      (trimmed)
    /// v='9'                  ; drop (v)                  ->  Error 31.2
    /// v='.x'                 ; drop (v)                  ->  Error 31.3
    /// w=1;      v='(w)'      ; drop (v)                  ->  Error 20.928
    /// a=1;      v='a'        ; drop (v); say a           ->  A      (agrees with the old reading)
    /// ```
    pub(super) fn drop_variable(
        &mut self,
        code: &Code<'_>,
        variable: &VariableRef,
    ) -> Result<(), Failure> {
        match variable {
            VariableRef::Direct(id) => {
                let name = code.symbols.name(*id);
                if shape_of(name.as_bytes()) == NameShape::Compound {
                    let (stem_name, stem_at) = code.stem(*id);
                    let key = self.tail_key(code, *id)?;
                    self.stem_drop_tail_at(stem_name, stem_at, &key);
                } else {
                    self.drop_by_name(name.as_bytes());
                }
            }
            VariableRef::Indirect(id) => {
                let value = self.read_list_selector(code, *id)?;
                let value = self.required_string_value(value)?;
                let text = self.to_text(value).into_owned();
                let mut names = Vec::new();
                for word in split_indirect_words(&text) {
                    names.push(validate_indirect_word(word)?);
                }
                for name in &names {
                    self.drop_list_name(name)?;
                }
            }
        }
        self.serve_posted_halt();
        Ok(())
    }

    /// Drops one validated name of a `DROP (list)`. A compound name has the
    /// variables of its tail replaced by their values as DROP reaches it, so
    /// a name earlier in the list that changed one counts.
    fn drop_list_name(&mut self, name: &[u8]) -> Result<(), Failure> {
        if shape_of(name) == NameShape::Compound {
            let (stem_name, key) = self.split_compound(name)?;
            self.stem_drop_tail(&stem_name, &key);
        } else {
            self.drop_by_name(name);
        }
        Ok(())
    }

    /// Drops the variable, whole stem, or one verbatim-keyed tail `name`'s
    /// own spelling names, dispatched by `shape_of`.
    pub(super) fn drop_by_name(&mut self, name: &[u8]) {
        match shape_of(name) {
            NameShape::Simple => {
                let slot = self.slot_of(name);
                let frame = self.activation().frame;
                self.clear_variable(frame, slot);
            }
            NameShape::Stem => self.stem_drop(name),
            NameShape::Compound => {
                let dot = name
                    .iter()
                    .position(|&b| b == b'.')
                    .expect("NameShape::Compound guarantees at least one period");
                let (stem_name, key) = name.split_at(dot + 1);
                self.stem_drop_tail(stem_name, key);
            }
        }
    }

    /// The pause owed once `clause` has done its own work under a setting
    /// that is interactive, `flow` being what it answered if it answered one.
    /// Answers whether the clause is to run again, which is what `=` asks for.
    /// A failure the pause raises is recorded against `clause`.
    ///
    /// The decision is per instruction class, against flags the trace setting
    /// derives from the letter: an instruction pauses under `A`, `R` and `I`
    /// and a label wherever labels trace. A command pauses from
    /// [`Interp::debug_pause_after_command`] instead. A negative skip count
    /// suppresses the echo and not the pauses it counts, so the flags come from
    /// the setting it saved. An `IF`, a `SELECT` or a block `DO` that answers a
    /// `Flow` ran its whole construct; a repeating `DO` that answers one ended
    /// before any pass, and pauses after its header. A flow that leaves the
    /// instruction for good owes no pause, and a `LEAVE` or an `ITERATE` pauses
    /// once the loop it reaches has taken it, so one that reaches none raises
    /// first.
    #[cold]
    #[inline(never)]
    pub(crate) fn debug_pause_after_clause(
        &mut self,
        code: &Code<'_>,
        index: usize,
        clause: &Instruction,
        source: Option<&ProgramSource>,
        flow: Option<&Flow>,
    ) -> Result<Pause, Failure> {
        let kind = &clause.kind;
        // A CATCH clause paused as it took its condition, before the
        // handlers ran.
        if matches!(kind, InstructionKind::Catch(_))
            && let Some(pause) = self.take_catch_pause(index)
        {
            return Ok(pause);
        }
        if let Some(flow) = flow
            && (matches!(
                flow,
                Flow::Exit(_)
                    | Flow::Return(_)
                    | Flow::Signal(_)
                    | Flow::Leave(..)
                    | Flow::Iterate(..)
            ) || matches!(
                kind,
                InstructionKind::If { .. } | InstructionKind::Select { .. }
            ) || matches!(
                kind,
                InstructionKind::Do(body) | InstructionKind::Loop(body)
                    if matches!(body.kind, correxxt_parse::LoopKind::Simple)
            ))
        {
            return Ok(Pause::Go);
        }
        let mode = self.pausing_mode();
        let pausing = match kind {
            InstructionKind::Label { .. } => mode.labels,
            InstructionKind::Command { .. } => false,
            InstructionKind::Address(address) if address.command.is_some() => false,
            _ => mode.all && pauses_after(kind),
        };
        if !pausing {
            return Ok(Pause::Go);
        }
        self.debug_pause_now()
            .inspect_err(|_| self.record_failure_site(code, index, source, clause))
    }

    /// The pause an instruction takes from
    /// inside its own work: `INTERPRET`'s before its fragment, and `LEAVE`'s
    /// and `ITERATE`'s once their loop has taken them. Answers whether the
    /// instruction is to run again.
    pub(crate) fn debug_pause_instruction(&mut self) -> Result<Pause, Failure> {
        let mode = self.pausing_mode();
        if !(mode.debug && mode.all) {
            return Ok(Pause::Go);
        }
        self.debug_pause_now()
    }

    /// The pause taken once a command it traced
    /// has settled `RC` and raised its condition. Answers whether the command
    /// is to run again.
    pub(crate) fn debug_pause_after_command(
        &mut self,
        status: crate::command::ReturnStatus,
    ) -> Result<Pause, Failure> {
        let mode = self.pausing_mode();
        let traced = mode.all
            || mode.commands
            || match status {
                crate::command::ReturnStatus::Error => mode.errors,
                crate::command::ReturnStatus::Failure => mode.failures,
                crate::command::ReturnStatus::Normal => false,
            };
        if !(mode.debug && traced) {
            return Ok(Pause::Go);
        }
        self.debug_pause_now()
    }

    /// The setting whose flags decide which clauses pause.
    pub(crate) fn pausing_mode(&self) -> crate::trace::TraceMode {
        match self.activation().debug.saved {
            Some(saved) => saved,
            None => self.trace_mode(),
        }
    }

    /// Stops the running code for the lines of the user (`env.debugging.*`), if it is to stop here at
    /// all, and answers how it goes on: with the next clause, with the same one again, or where a line
    /// has sent it.
    pub(crate) fn debug_pause_now(&mut self) -> Result<Pause, Failure> {
        if self.activity.reading_debug_input || self.silenced() {
            return Ok(Pause::Go);
        }
        // Code without its source has nothing to stop at, but its clauses count as stops left out.
        if self.take_debug_bypass() || self.leave_out_stop() || self.untraceable_code() {
            return Ok(Pause::Go);
        }
        let first = !std::mem::replace(&mut self.activation_mut().debug.prompt_issued, true);
        if first {
            // `env.debugging.notice`
            let start = self.trace.len();
            self.trace
                .extend_from_slice(&crate::error::Raised::debug_prompt_line());
            self.trace.push(b'\n');
            self.route_trace_line(start);
        }
        loop {
            self.activity.reading_debug_input = true;
            // A halt asked for while the line is read is the paused clause's:
            // taken in the `LINEIN` that the read sends, which is written in
            // Rexx, it would escape the program's trap
            // (`r[conc.halt.deviation.294]`).
            let owner = (self.activation().id, self.activity.fragment_depth);
            let line = self.halts_owned_by(owner, |interp| interp.debug_input_line());
            self.activity.reading_debug_input = false;
            let line = line?;
            if line.is_empty() {
                return Ok(Pause::Go);
            }
            if line == b"=" {
                return Ok(Pause::Again);
            }
            if let Some(flow) = self.run_debug_fragment(line)? {
                return Ok(Pause::Transfer(flow));
            }
            // `env.debugging.input.trace`
            if self.take_debug_bypass() || !self.trace_mode().debug {
                return Ok(Pause::Go);
            }
        }
    }

    /// Whether a line typed at a stop has used TRACE, which this forgets.
    fn take_debug_bypass(&mut self) -> bool {
        std::mem::take(&mut self.activation_mut().debug.bypass)
    }

    /// Whether the stop that is about to begin is one of those that `TRACE n` or `TRACE -n` leaves
    /// out (`env.debugging.input.number`), which this counts. After the last one of `TRACE -n` the
    /// clauses are shown again.
    fn leave_out_stop(&mut self) -> bool {
        let debug = &mut self.activation_mut().debug;
        if debug.skip <= 0 {
            return false;
        }
        debug.skip -= 1;
        if debug.skip == 0
            && let Some(saved) = debug.saved.take()
        {
            self.set_trace_mode(saved);
        }
        true
    }

    /// The debug input line: `LINEIN` sent to
    /// `.local~DEBUGINPUT`, an absent entry or a `.nil` answer read as the
    /// null string. A condition the send raises is the pause's failure.
    fn debug_input_line(&mut self) -> Result<Vec<u8>, Failure> {
        // The I/O exit's first pass.
        if self.exits.is_some()
            && let Some(line) = self.debug_read_exit()?
        {
            return Ok(line);
        }
        let Some(route) = self.local_route(b"DEBUGINPUT")? else {
            return Ok(Vec::new());
        };
        let caller = self.caller();
        #[cfg(test)]
        if HALT_BEFORE_DEBUG_READ.replace(false) {
            self.timer.inbox().post_halt();
        }
        let answer = pinned!(
            self,
            crate::pinning::PinKind::TraceWrapper,
            self.send_message(route, crate::dispatch::LINEIN, None, &[], caller)
        )?;
        self.input_answer_text(answer)
    }

    /// One line typed at a pause, run as an `INTERPRET` fragment that traces
    /// nothing. A SYNTAX condition inside it is reported under the two
    /// `+++` error lines and swallowed, and the pause goes on:
    /// `zz = 1/0` at a pause reports 42.3 and the next line still
    /// runs.
    fn run_debug_fragment(&mut self, text: Vec<u8>) -> Result<Option<Flow>, Failure> {
        let saved_pause = self.replace_debug_pause(true);
        // The paused clause's line and indent, which a condition it queued
        // reads at its boundary after the pause.
        let saved_clause = self.save_clause_state();
        self.activity.fragment_depth += 1;
        let (line, indent) = (
            self.activity.clause_state.line(),
            self.activity.clause_state.current_value_indent,
        );
        self.enter_fragment_level(line, indent);
        if let Some(level) = self.activity.fragments.last_mut() {
            level.pause = true;
        }
        let nested = self.activity.clause_line_override().is_some();
        let saved_entry = self.enter_fragment(nested);
        // The clauses of the line answer to the paused clause's line, as the
        // clauses of an `INTERPRET` do: a `CALL` of a label in the line sets
        // `SIGL` to it.
        let saved_override = self.activity.replace_clause_line_override(Some(line));
        let outcome = pinned!(
            self,
            crate::pinning::PinKind::Interpret,
            self.run_fragment(text)
        );
        self.activity.replace_clause_line_override(saved_override);
        let depth = self.activity.fragment_depth;
        self.activity
            .pending_traps
            .retain(|pending| pending.fragment_depth != depth);
        self.activity.fragment_depth -= 1;
        self.leave_fragment_level();
        self.leave_fragment(saved_entry);
        self.replace_debug_pause(saved_pause);
        self.restore_clause_state(saved_clause);
        match outcome {
            // An `EXIT`, `RETURN` or `SIGNAL` the line ran leaves the paused
            // clause as it would from the program.
            Ok(flow @ (Flow::Exit(_) | Flow::Return(_) | Flow::Signal(_))) => Ok(Some(flow)),
            Ok(_) => Ok(None),
            // A `RAISE` in the line of a condition other than SYNTAX that the
            // line does not take itself acts where the program is stopped,
            // as the paused clause would raise it. The report of an untrapped
            // `HALT` or `NOMETHOD` is raised in the program, routine or
            // method that holds the `RAISE`: still on its way there from an
            // internal routine or `INTERPRET` text that is stopped, it leaves
            // that code. Raised at the paused clause, it is raised there when
            // it leaves a block through a FINALLY clause and no CATCH clause
            // of the blocks open there takes it; any other report is an error
            // of the line, as a thrown condition is
            // (`r[env.debugging.input.raise]`).
            // Raised at the paused clause, the FINALLY clauses run with the
            // code's traps on, and a trap takes it only after them.
            Err(Failure::Raised(mut raised))
                if !raised.delivery.marks.thrown()
                    && (raised.condition != "SYNTAX"
                        || (raised.delivery.marks.uncaught_report()
                            && raised.delivery.search == crate::error::Search::Top
                            && (self.activation().entry
                                == crate::activation::Entry::InternalCall
                                || self.fragments_within(0) > 0
                                || self
                                    .pause_error_meets_finally(self.activation(), &raised)))) =>
            {
                if raised.condition == "SYNTAX"
                    && self.activation().entry != crate::activation::Entry::InternalCall
                    && self.fragments_within(0) == 0
                {
                    raised.delivery.marks.set_stopped_clause();
                }
                Err(Failure::Raised(raised))
            }
            Err(Failure::Raised(raised)) => 'failed: {
                // The line is done with the condition: a send of the line that
                // it ended is settled (`r[class.message.send.settled.pause]`),
                // and a notifier's error is reported in its place.
                let raised = match self.notify_slot_failure(&raised) {
                    Some(Failure::Raised(replaced)) => replaced,
                    Some(other) => break 'failed Err(other),
                    None => raised,
                };
                self.report_debug_error(&raised);
                self.clear_failure_levels();
                Ok(None)
            }
            Err(other) => Err(other),
        }
    }

    /// The failed sends of an `INTERPRET` text that its condition ended,
    /// settled as the condition leaves the text, before anything around the
    /// `INTERPRET` runs (`r[class.message.send.settled]`). A notifier's
    /// failure is answered in place of the text's outcome.
    pub(super) fn settle_text_sends(
        &mut self,
        outcome: Result<Flow, Failure>,
    ) -> Result<Flow, Failure> {
        match outcome {
            Err(Failure::Raised(raised)) => match self.notify_slot_failure(&raised) {
                Some(replaced) => Err(replaced),
                None => Err(Failure::Raised(raised)),
            },
            other => other,
        }
    }

    /// The two lines a failing pause line prints: the major and the sub, each
    /// behind the debug prefix (101.4).
    pub(super) fn report_debug_error(&mut self, raised: &crate::error::Raised) {
        for line in raised.debug_error_lines() {
            let start = self.trace.len();
            self.trace.extend_from_slice(&line);
            self.trace.push(b'\n');
            self.route_trace_line(start);
        }
    }

    /// Records a fragment entered from the running activation's clause at
    /// `line` and `indent`.
    pub(super) fn enter_fragment_level(&mut self, line: usize, indent: usize) {
        let owner = self.activation().id;
        self.activity.fragments.push(crate::FragmentLevel {
            owner,
            fragment: None,
            line,
            indent,
            outer_clause: self.activity.fragment_clause,
            invocation: None,
            frames_base: self.activity.frames.len(),
            pause: false,
        });
    }

    /// Forgets the innermost fragment, whose enclosing one's clause is
    /// current again.
    pub(super) fn leave_fragment_level(&mut self) {
        if let Some(level) = self.activity.fragments.pop() {
            self.activity.fragment_clause = level.outer_clause;
        }
    }

    /// Gives a fragment its own `>I>` count, and answers with the enclosing
    /// state for [`Interp::leave_fragment`] to put back.
    pub(super) fn enter_fragment(&mut self, nested: bool) -> TraceEntry {
        let enclosing = self.activation().trace_entry();
        let entry = if enclosing.may_announce() && !nested {
            TraceEntry::Pending
        } else {
            TraceEntry::Spent
        };
        self.activation_mut().set_trace_entry(entry);
        enclosing
    }

    /// Puts the enclosing state back after a fragment, **except** that a
    /// fragment which announced leaves the activation `Done`.
    pub(super) fn leave_fragment(&mut self, enclosing: TraceEntry) {
        if self.activation().trace_entry() != TraceEntry::Done {
            self.activation_mut().set_trace_entry(enclosing);
        }
    }
}

/// How a debug pause ended.
pub(crate) enum Pause {
    /// The program goes on with its next clause.
    Go,
    /// `=`: the paused clause runs again.
    Again,
    /// A line typed at the pause ran `EXIT`, `RETURN` or `SIGNAL`: the paused
    /// clause is left with this flow.
    Transfer(Flow),
}

/// Whether a debug pause follows an instruction of `kind` once its own work is
/// done, as instructions end in a pause, or a block header's in a conditional
/// one. `INTERPRET` pauses before its fragment instead. `CALL ON` and `CALL
/// OFF` do not pause, nor does FINALLY (`r[instr.finally.trace]`). `REPLY` pauses once the activation is marked as having
/// replied and before the caller goes on, so its banner comes there and the
/// continuation, which shares the activation's debug state, does not print it
/// again.
pub(crate) fn pauses_after(kind: &InstructionKind) -> bool {
    !matches!(
        kind,
        InstructionKind::Then
            | InstructionKind::Else { .. }
            | InstructionKind::Otherwise
            | InstructionKind::Finally { .. }
            | InstructionKind::End { .. }
            | InstructionKind::Return { .. }
            | InstructionKind::Exit { .. }
            | InstructionKind::Signal(_)
            | InstructionKind::Raise(_)
            | InstructionKind::Guard(_)
            | InstructionKind::Interpret { .. }
    ) && !matches!(kind, InstructionKind::Call(call) if matches!(**call, correxxt_parse::Call::Trap(_)))
}

#[cfg(test)]
mod tests;

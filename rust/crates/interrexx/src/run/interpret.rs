//! `INTERPRET` fragments, `DROP`, and the interactive debug pause.

use super::{
    BodyEngine, Code, Failure, Flow, Fragment, Instruction, InstructionKind, Interp, Loud,
    NameShape, ProgramSource, Rc, TraceEntry, VariableRef, raised_iterate_no_loop,
    raised_iterate_no_match, raised_leave_no_loop, raised_leave_no_match, shape_of,
    split_indirect_words, validate_indirect_word,
};

impl Interp {
    /// Parses `text` as an `INTERPRET` fragment and runs it **inside the
    /// current activation**.
    /// ```text
    ///      2 *-*   leave outer
    ///      2 *-*   interpret "leave outer"
    /// ```
    pub(super) fn run_fragment(&mut self, text: Vec<u8>) -> Result<Flow, Failure> {
        // Read with the features of the package the running code belongs to,
        // and nothing of the string's own (`docs/design/experimental.md`).
        let features = self.activation().program.features;
        let source =
            interrexx_parse::ProgramSource::interpret(text, self.activity.clause_state.line())
                .with_features(features);
        let fragment: Rc<Fragment> = match interrexx_parse::fragment_from(source) {
            Ok(fragment) => Rc::new(fragment),
            Err(rejected) => return Err(self.raise_parse_failure(&rejected, None)),
        };

        // An owned `Fragment` would do here, since nothing but this loop reads
        // it. It is an `Rc` because an `INTERPRET` inside a fragment makes this
        // function reentrant and each level anchors its own.
        if let Some(level) = self.activity.fragments.last_mut() {
            level.fragment = Some(Rc::clone(&fragment));
        }
        let fragment_plan = self.fragment_plan(&fragment);
        let code = Code {
            body: &fragment.body,
            symbols: &fragment.symbols,
            // **A fragment carries its own plan, with every slot translated
            // into the enclosing frame** (`Interp::fragment_plan`). It used to
            // carry none, so its clause indents and compound splits were
            // computed the way they were before either table existed; it needs
            // one now because a fragment compiles, and a chunk's `Op::Load`
            // and `Op::Store` carry plan slots.
            plan: Some(&fragment_plan),
        };

        // `exit` inside `INTERPRET` ends the program, not the fragment, so
        // it has to propagate rather than stop here -- `run_bounded`'s own
        // catch-all does exactly that for anything it does not own, `Exit`
        // included, with nothing fragment-specific to add.
        let chunk = match self.compile_chunk(
            &fragment.body,
            &fragment.symbols,
            &fragment_plan,
            self.chunk_trace(),
        ) {
            Ok(chunk) => chunk,
            Err(_) => {
                self.seal_site_level();
                return Err(Loud::chunk_refused().into());
            }
        };
        // An `INTERPRET`ed string's loops stay driven: each execution compiles
        // a chunk of its own, so a compiled loop would be compiled again every
        // time, and no fragment is expected to be fast.
        #[cfg(feature = "jit")]
        chunk.jit.refuse_all();
        // The literals this chunk interns are interned after this count.
        let interned_from = self.heap.immortal_count();
        // Truncated on the way out, so a temp this chunk leaks does not outlive it.
        let temps = self.roots.activity_mut().push_frame();
        let arena = self.roots.activity().frames();
        let registers = arena.reserve(chunk.registers);
        let ran = self.run_bounded(
            &code,
            0,
            code.body.instructions.len(),
            Some(&fragment.source),
            BodyEngine::Chunk {
                chunk: &chunk,
                registers,
            },
        );
        // Released on both paths, exactly as `Interp::drive` does: a frame left
        // behind would keep its registers rooted for the rest of the run.
        arena.release(registers);
        self.roots.activity_mut().pop_frame(temps);
        self.heap.release_immortal(interned_from, |handle| {
            chunk.interned_values().any(|value| value == handle)
        });
        if !self.pinned_copies.is_empty() || self.site_hold_count != 0 {
            self.unpin_chunk_copies(&chunk);
        }
        let flow = match ran {
            Ok(flow) => flow,
            Err(failure) => {
                self.capture_fragment_frame(&failure);
                self.seal_site_level();
                return Err(failure);
            }
        };

        // The exhausted search, at the fragment's own boundary rather than the
        // program's: the `LEAVE`/`ITERATE` search does not cross an `INTERPRET`
        // (this function's own doc comment has the six transcripts).
        // Byte-identical in shape to `run_activation`'s own four arms,
        // deliberately -- same four constructors, same `record_leave_failure`
        // call -- because it is the same event happening at a different
        // boundary.
        match flow {
            Flow::Leave(name, origin) => {
                self.record_leave_failure(&origin);
                let failure = match name {
                    None => raised_leave_no_loop(),
                    Some(id) => raised_leave_no_match(fragment.symbols.name(id).as_bytes()),
                }
                .into();
                self.capture_fragment_frame(&failure);
                self.seal_site_level();
                Err(failure)
            }
            Flow::Iterate(name, origin) => {
                self.record_leave_failure(&origin);
                let failure = match name {
                    None => raised_iterate_no_loop(),
                    Some(id) => raised_iterate_no_match(fragment.symbols.name(id).as_bytes()),
                }
                .into();
                self.capture_fragment_frame(&failure);
                self.seal_site_level();
                Err(failure)
            }
            other => {
                if !self.uninit_ready.is_empty() {
                    self.drain_leaving_fragment(&other)?;
                }
                Ok(other)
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
                    if matches!(body.kind, interrexx_parse::LoopKind::Simple)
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
    fn pausing_mode(&self) -> crate::trace::TraceMode {
        match self.activation().debug.saved {
            Some(saved) => saved,
            None => self.trace_mode(),
        }
    }

    /// Answers whether the
    /// clause is to run again.
    ///
    /// The prompt is printed once per activation, and a line that is neither
    /// empty nor `=` runs as an `INTERPRET` fragment; the pause ends when the
    /// fragment ended debug or changed a setting from inside it.
    pub(crate) fn debug_pause_now(&mut self) -> Result<Pause, Failure> {
        if self.activity.reading_debug_input || self.silenced() {
            return Ok(Pause::Go);
        }
        if self.activation().debug.bypass {
            self.activation_mut().debug.bypass = false;
            return Ok(Pause::Go);
        }
        let skip = self.activation().debug.skip;
        if skip > 0 {
            let left = skip - 1;
            self.activation_mut().debug.skip = left;
            if left == 0
                && let Some(saved) = self.activation_mut().debug.saved.take()
            {
                self.set_trace_mode(saved);
            }
            return Ok(Pause::Go);
        }
        if self.untraceable_code() {
            return Ok(Pause::Go);
        }
        if !self.activation().debug.prompt_issued {
            self.activation_mut().debug.prompt_issued = true;
            let line = crate::error::Raised::debug_prompt_line();
            let start = self.trace.len();
            self.trace.extend_from_slice(&line);
            self.trace.push(b'\n');
            self.route_trace_line(start);
        }
        loop {
            self.activity.reading_debug_input = true;
            let line = self.debug_input_line();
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
            if self.activation().debug.bypass {
                self.activation_mut().debug.bypass = false;
                return Ok(Pause::Go);
            }
            if !self.trace_mode().debug {
                return Ok(Pause::Go);
            }
        }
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
        let answer = pinned!(
            self,
            crate::pinning::PinKind::TraceWrapper,
            self.send_message(route, crate::dispatch::LINEIN, None, &[], caller)
        )?;
        self.input_answer_text(answer)
    }

    /// One line typed at a pause, run as an `INTERPRET` fragment that traces
    /// nothing. A SYNTAX condition inside it is reported under the two
    /// `+++` error lines and swallowed, and the pause goes on --
    /// measured, `zz = 1/0` at a pause reports 42.3 and the next line still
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
        let nested = self.activity.clause_line_override.is_some();
        let saved_entry = self.enter_fragment(nested);
        // The clauses of the line answer to the paused clause's line, as the
        // clauses of an `INTERPRET` do: a `CALL` of a label in the line sets
        // `SIGL` to it.
        let saved_override = self.activity.clause_line_override.replace(line);
        // The paused code's failed sends that still wait are not the line's:
        // the line settles only the sends it made, and leaves those to the
        // paused code (`r[class.message.send.settled.pause]`).
        let outer = self.set_aside_failed_sends();
        let outcome = pinned!(
            self,
            crate::pinning::PinKind::Interpret,
            self.run_fragment(text)
        );
        self.activity.clause_line_override = saved_override;
        let depth = self.activity.fragment_depth;
        self.activity
            .pending_traps
            .retain(|pending| pending.fragment_depth != depth);
        self.activity.fragment_depth -= 1;
        self.leave_fragment_level();
        self.leave_fragment(saved_entry);
        self.replace_debug_pause(saved_pause);
        self.restore_clause_state(saved_clause);
        let ended = match outcome {
            // An `EXIT`, `RETURN` or `SIGNAL` the line ran leaves the paused
            // clause as it would from the program.
            Ok(flow @ (Flow::Exit(_) | Flow::Return(_) | Flow::Signal(_))) => Ok(Some(flow)),
            Ok(_) => Ok(None),
            // A `RAISE` in the line of a condition other than SYNTAX that the
            // line does not take itself, and the report of an untrapped
            // `HALT` or `NOMETHOD` it made, act where the program is stopped,
            // as the paused clause would raise them. A thrown condition is
            // an error of the line (`r[env.debugging.input.raise]`).
            Err(Failure::Raised(raised))
                if !raised.delivery.marks.thrown()
                    && (raised.condition != "SYNTAX"
                        || raised.delivery.marks.uncaught_report()) =>
            {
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
        };
        self.restore_failed_sends(outer);
        ended
    }

    /// The running code's failed sends, taken off the activity's list while
    /// an `INTERPRET` text or a pause line, which is code of its own for
    /// settling a failed send, runs: the text settles only the sends it makes
    /// (`r[class.message.send.settled]`, `r[class.message.send.settled.pause]`).
    pub(super) fn set_aside_failed_sends(&mut self) -> OuterSends {
        let frame = self.roots.activity_mut().push_frame();
        let waiting = std::mem::take(&mut self.activity.failed_sends);
        for &message in &waiting {
            self.roots.activity_mut().push_temp(message);
        }
        let unsettled = waiting
            .iter()
            .copied()
            .filter(|message| self.unsettled_sends.contains_key(message))
            .collect();
        OuterSends {
            frame,
            waiting,
            unsettled,
        }
    }

    /// Puts back the sends [`Interp::set_aside_failed_sends`] took, as the
    /// text ends: one the text settled by sending it again is gone, and a
    /// send the text left listed is the running code's from then on.
    pub(super) fn restore_failed_sends(&mut self, outer: OuterSends) {
        let OuterSends {
            frame,
            waiting,
            unsettled,
        } = outer;
        let text_sends = std::mem::replace(&mut self.activity.failed_sends, waiting);
        #[cfg(test)]
        let paused = self.activity.failed_sends.clone();
        let unsettled_sends = &self.unsettled_sends;
        self.activity.failed_sends.retain(|message| {
            !text_sends.contains(message)
                && (!unsettled.contains(message) || unsettled_sends.contains_key(message))
        });
        #[cfg(test)]
        let text = text_sends.clone();
        self.activity.failed_sends.extend(text_sends);
        #[cfg(test)]
        crate::condition::send_lists_observer::pause_line_merged(
            &text,
            &paused,
            &self.activity.failed_sends,
        );
        self.roots.activity_mut().pop_frame(frame);
    }

    /// The failed sends of an `INTERPRET` text settled as the text ends:
    /// those its condition ended, after the text's own FINALLY clauses ran
    /// and before anything around the `INTERPRET` runs, and those whose
    /// condition another replaced, however the text ends
    /// (`r[class.message.send.settled]`). A notifier's failure is answered in
    /// place of the text's outcome.
    pub(super) fn settle_text_sends(
        &mut self,
        outcome: Result<Flow, Failure>,
    ) -> Result<Flow, Failure> {
        match outcome {
            Err(Failure::Raised(raised)) => match self.notify_slot_failure(&raised) {
                Some(replaced) => Err(replaced),
                None => Err(Failure::Raised(raised)),
            },
            Ok(flow) => self.settle_replaced_at_end().map(|()| flow),
            other => other,
        }
    }

    /// The two lines a failing pause line prints: the major and the sub, each
    /// behind the debug prefix (101.4).
    fn report_debug_error(&mut self, raised: &crate::error::Raised) {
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
        let enclosing = self.activation().trace_entry;
        let entry = if enclosing.may_announce() && !nested {
            TraceEntry::Pending
        } else {
            TraceEntry::Spent
        };
        self.activation_mut().trace_entry = entry;
        enclosing
    }

    /// Puts the enclosing state back after a fragment, **except** that a
    /// fragment which announced leaves the activation `Done`.
    pub(super) fn leave_fragment(&mut self, enclosing: TraceEntry) {
        if self.activation().trace_entry != TraceEntry::Done {
            self.activation_mut().trace_entry = enclosing;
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
    ) && !matches!(kind, InstructionKind::Call(call) if matches!(**call, interrexx_parse::Call::Trap(_)))
}

/// The failed sends [`Interp::set_aside_failed_sends`] took off the
/// activity's list, held until [`Interp::restore_failed_sends`] puts them
/// back.
pub(super) struct OuterSends {
    /// The root frame that keeps them alive meanwhile.
    frame: interrexx_core::FrameId,
    /// The list as the text started.
    waiting: Vec<interrexx_core::ObjRef>,
    /// Those of them not yet settled then.
    unsettled: Vec<interrexx_core::ObjRef>,
}

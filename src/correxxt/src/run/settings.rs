//! `ADDRESS`, `NUMERIC` and `TRACE`, and the `>I>`/`<I<` invocation lines.

use super::{
    Announced, Code, DirectiveKind, Failure, Form, Instruction, Interp, Loud, NumericSetting,
    ObjRef, Raised, Trace, TraceEntry, is_whole_number, raised_from_settings,
    raised_invalid_trace_letter, raised_naming_the_operand, raised_numeric_trace_interactive_only,
};

/// The longest `ADDRESS` environment name accepted, beyond which the
/// instruction raises 29.1.
const MAX_ADDRESS_NAME_LENGTH: usize = 250;

impl Interp {
    /// How many further pauses to skip, from a numeric `TRACE`
    /// typed at one. A negative count also suppresses the echo -- measured,
    /// `trace 2` traces the two clauses it skips the pause for and
    /// `trace -2` traces neither.
    fn set_debug_skip(&mut self, count: i64) -> Result<(), Failure> {
        if !self.debug_pause() {
            return Err(raised_numeric_trace_interactive_only().into());
        }
        self.activation_mut().debug.skip = count.abs();
        if count < 0 {
            // **Through `set_trace_mode`, which keeps the cache
            // `Interp::trace_mode` reads.** Writing the activation's field
            // directly left the cache holding the un-suppressed setting, and
            // only the accessor's own `debug_assert` would have said so.
            let current = self.trace_mode();
            self.activation_mut().debug.saved = Some(current);
            self.set_trace_mode(crate::trace::TraceMode {
                debug: true,
                letter: current.letter,
                ..crate::trace::TraceMode::OFF
            });
        }
        // The setting changed from inside the pause, so the pause ends
        // without reading another line.
        self.end_debug_stop();
        Ok(())
    }

    /// Ends the stop a line typed at a pause runs in, once the line is done,
    /// as `r[env.debugging.input.trace]` has any `TRACE` the line runs do,
    /// whatever setting it leaves. Does nothing outside a pause.
    pub(crate) fn end_debug_stop(&mut self) {
        if self.debug_pause() {
            self.activation_mut().debug.bypass = true;
        }
    }

    /// One parsed `TRACE` setting, merged with the setting in force.
    fn apply_trace_request(&mut self, request: &crate::trace::TraceRequest) {
        let merged = crate::trace::applied(self.trace_mode(), request);
        self.set_trace_mode(merged);
        self.end_debug_stop();
    }

    /// Whether a `TRACE` instruction leaves the setting alone, and calls
    /// neither the setting change nor the `>I>` it makes.
    ///
    /// **A `TRACE` instruction is ignored while interactive debug is on**,
    /// and traced like any other clause: measured, a program that reaches
    /// `trace ?` and then `trace off` under `?R` still answers `?R` from
    /// `TRACE()` and keeps tracing. The builtin has no such guard, which is
    /// why it lives here rather than in `set_trace_mode`.
    ///
    /// **"In debug" means debug is on and no pause is running**, so the same
    /// instruction the program cannot use is what a line typed at the
    /// pause uses to end debug -- measured, `trace off` at a prompt ends
    /// the session and the pause with it.
    fn ignores_trace_instruction(&self) -> bool {
        self.trace_mode().debug && !self.debug_pause()
    }

    /// `TRACE`, every form but `TRACE VALUE`.
    pub(super) fn exec_trace(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        setting: &Trace,
    ) -> Result<(), Failure> {
        match setting {
            Trace::Default => {
                // The normal setting, which is silent here and is *not*
                // `TRACE OFF` -- measured, `trace r` then bare `trace` then
                // `trace()` gives `N`, where `trace off` gives `O`.
                if self.ignores_trace_instruction() {
                    return Ok(());
                }
                self.set_trace_mode(crate::trace::TraceMode::NORMAL);
                self.end_debug_stop();
            }
            Trace::Setting(bytes) => {
                if self.ignores_trace_instruction() {
                    return Ok(());
                }
                let request = crate::trace::parse_trace_request(bytes)
                    .expect("correxxt-parse's check_trace_setting already validated this byte");
                self.apply_trace_request(&request);
            }
            // Valid only from
            // a pause, and 24.901 anywhere else -- measured, `trace 0` in a
            // program raises it exactly like `trace 5`.
            Trace::Skip(count) => {
                self.set_debug_skip(*count)?;
            }
            // `TRACE VALUE expr` runs from its value (`Op::ExecValue`,
            // `exec_trace_value`).
            Trace::Value(_) => return Err(Loud::instruction(&instruction.kind).into()),
        }
        self.announce_entry_after_trace(code);
        Ok(())
    }

    /// `TRACE VALUE`'s work from the value its expression's ops left
    /// (`Op::ExecValue`): classified exactly like a literal `TRACE` setting
    /// -- measured, `trace value 5` raises 24.901 like `trace 5`, and `trace
    /// value 'R'` behaves exactly like `trace r`. A whole number is a skip
    /// count checked *before* trying it as a letter, matching
    /// `correxxt-parse`'s own `trace` parser's order (`instruction.rs`'s
    /// `whole_number` attempt precedes its `check_trace_setting` fallback).
    pub(crate) fn exec_trace_value(
        &mut self,
        code: &Code<'_>,
        value: ObjRef,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        // `>K>   "VALUE" => text`, naming the object before the
        // required-string conversion below, like `SIGNAL VALUE`.
        let shown = self.to_text(value).to_vec();
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            "VALUE",
            &shown,
        );
        // The string request, and 24.1 names the conversion: `trace value .K`
        // with a class-side `makeString` returning `'ZZ'` reports `found
        // "Z"`.
        let value = self.required_string_value(value)?;
        let text = self.to_text(value).to_vec();
        if is_whole_number(&text) {
            let count = String::from_utf8_lossy(&text)
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            self.set_debug_skip(count)?;
            return Ok(());
        }
        // Ignored before it is read as a setting, so an invalid one
        // raises nothing there.
        if self.ignores_trace_instruction() {
            return Ok(());
        }
        let request =
            crate::trace::parse_trace_request(&text).map_err(raised_invalid_trace_letter)?;
        self.apply_trace_request(&request);
        self.announce_entry_after_trace(code);
        Ok(())
    }

    /// The entry is announced right after the new flags are installed, which
    /// is the route every `>I>` takes. `Trace::Skip` never gets here -- it
    /// returns before -- and sets no flags and calls nothing.
    fn announce_entry_after_trace(&mut self, code: &Code<'_>) {
        self.allow_entry_after_exposes(code);
        // A `>I>` the destination refused owes no `<I<` on this route, where
        // it does on the `TRACE` function's and the package's, as on ooRexx.
        if self.announce_entry() {
            self.activation_mut().trace_entry = TraceEntry::Spent;
        }
    }

    /// [`Interp::announce_entry_after_trace`] for the `TRACE()` function,
    /// which changed the setting from the running activation's own body: it
    /// announces where the instruction would, in the same clause.
    pub(crate) fn announce_entry_after_trace_function(&mut self) {
        self.allow_entry_after_own_exposes();
        self.announce_entry();
    }

    /// The `>I>` of [`Interp::announce_entry_after_trace`], once the entry
    /// state says whether it may still come. Answers whether the destination
    /// refused the line.
    fn announce_entry(&mut self) -> bool {
        // The line's `STACKFRAME` is the body's first clause, as on the
        // package route, whichever clause the `TRACE` is.
        let trace_clause = self.save_clause_state();
        let entered = self.enter_first_clause();
        let refused = self.trace_invocation_entry();
        if entered {
            self.restore_clause_state(trace_clause);
        }
        refused
    }

    /// The entry announcement stays allowed past an `EXPOSE`, so a `TRACE` that
    /// only `EXPOSE`s precede in the body may still announce `>I>`. Nothing but
    /// those `EXPOSE`s can have run before it: any other way to reach it passes
    /// a label, a `DO` or another instruction first.
    fn allow_entry_after_exposes(&mut self, code: &Code<'_>) {
        if self.activation().trace_entry != TraceEntry::Spent
            || self.activity.clause_line_override.is_some()
        {
            return;
        }
        let index = self.activity.clause_state.clause_index();
        let exposes_only = code.body.instructions.get(..index).is_some_and(|before| {
            !before.is_empty()
                && before.iter().all(|clause| {
                    matches!(clause.kind, correxxt_parse::InstructionKind::Expose { .. })
                })
        });
        if exposes_only {
            self.activation_mut().trace_entry = TraceEntry::Allowed;
        }
    }

    /// [`Interp::allow_entry_after_exposes`] over the running activation's own
    /// body, for a clause that does not hand its code on: the `TRACE()`
    /// function's and `INTERPRET`'s. Inside a fragment the allowance does not
    /// apply, as the guard there says, and a level that runs no body has no
    /// `EXPOSE` before it.
    pub(super) fn allow_entry_after_own_exposes(&mut self) {
        let activation = self.activation();
        if activation
            .cold
            .as_deref()
            .is_some_and(|cold| cold.directive_clause.is_some())
        {
            return;
        }
        let program = std::rc::Rc::clone(&activation.program);
        let Some(body) = crate::activation::body_of(&program, activation.body) else {
            return;
        };
        let code = Code {
            body,
            symbols: &program.symbols,
            plan: None,
        };
        self.allow_entry_after_exposes(&code);
    }

    /// `>I>` while the activation can still announce its entry and its
    /// setting traces labels, including a queued external announcement.
    /// Answers whether the destination refused the line.
    pub(crate) fn trace_invocation_entry(&mut self) -> bool {
        let entry = self.activation().trace_entry;
        if !entry.may_announce() && entry != TraceEntry::External {
            return false;
        }
        let Some(subject) = self.invocation_subject() else {
            return false;
        };
        if !self.traced_mode().labels {
            return false;
        }
        self.activation_mut().trace_entry = TraceEntry::Done;
        self.activation_mut().debug.source_traced = true;
        if self.entry_traced_before_retry() {
            return false;
        }
        let package = self
            .program_display_name(self.activation().program_id)
            .to_vec();
        self.trace_invocation(">I>", &subject, &package)
    }

    /// `>I>` for a body whose package's `::OPTIONS TRACE` put a
    /// label-tracing setting in force before its first clause.
    pub(crate) fn trace_package_invocation_entry(&mut self) {
        if !self.traced_mode().labels || self.activation().trace_entry != TraceEntry::Pending {
            return;
        }
        let Some(subject) = self.invocation_subject() else {
            return;
        };
        self.activation_mut().trace_entry = TraceEntry::Done;
        self.activation_mut().debug.source_traced = true;
        if self.entry_traced_before_retry() {
            return;
        }
        let package = self
            .program_display_name(self.activation().program_id)
            .to_vec();
        // The line's `STACKFRAME` is the entered body's, stopped on its first
        // clause, which no clause of its own has made the running one yet.
        let caller_clause = self.save_clause_state();
        let entered = self.enter_first_clause();
        self.trace_invocation(">I>", &subject, &package);
        if entered {
            self.restore_clause_state(caller_clause);
        }
    }

    /// Makes the running activation's first clause the one its frame reports,
    /// at the margin every announced body starts its clauses at, and answers
    /// whether it did. An empty body's frame reports line 1 and no clause.
    /// A `::CONSTANT` expression's level, which is stopped on its directive,
    /// is left as it stands.
    fn enter_first_clause(&mut self) -> bool {
        if self.runs_empty_body() {
            // The index names no instruction, so the frame has no clause.
            self.enter_directive_clause(1);
            return true;
        }
        let activation = self.activation();
        if activation
            .cold
            .as_deref()
            .is_some_and(|cold| cold.directive_clause.is_some())
        {
            return false;
        }
        let Some(body) = crate::activation::body_of(&activation.program, activation.body) else {
            return false;
        };
        let Some(instruction) = body.instructions.first() else {
            return false;
        };
        let line = activation
            .plan
            .line_at(instruction, &activation.program.source, 0);
        self.enter_directive_clause(line);
        self.activity.clause_state.current_clause_index = 0;
        true
    }

    /// Whether the running activation is a body with no clause, a method's or
    /// a package prologue's. A `::CONSTANT` expression's level, which is
    /// stopped on its directive, is not one.
    fn runs_empty_body(&self) -> bool {
        let activation = self.activation();
        if activation
            .cold
            .as_deref()
            .is_some_and(|cold| cold.directive_clause.is_some())
        {
            return false;
        }
        crate::activation::body_of(&activation.program, activation.body)
            .is_some_and(|body| body.instructions.is_empty())
    }

    /// The indent the `<I<` frame of a body that returned, exited or ran off
    /// its end shows its clause at: [`Interp::ending_clause_indent`], with
    /// the level's own indent for a body that ran off its end.
    fn ending_indent(&self) -> usize {
        let activation = self.activation();
        let level = self.activity.activation_indent;
        let ran_off = activation
            .cold
            .as_deref()
            .is_some_and(|cold| cold.ran_off)
            .then_some(level);
        let Some(body) = crate::activation::body_of(&activation.program, activation.body) else {
            return level;
        };
        let index = self.activity.clause_state.current_clause_index;
        if index >= body.instructions.len() {
            return level;
        }
        let code = Code {
            body,
            symbols: &activation.program.symbols,
            plan: Some(&activation.plan),
        };
        self.ending_clause_indent(&code, index, ran_off)
    }

    /// `<I<` on every way a traced routine activation can end, after any
    /// external entry still due. The value from `ending` stays rooted while
    /// the lines are delivered. `returned` is whether the body returned,
    /// exited or ran off its end, rather than failed.
    pub(crate) fn trace_invocation_exit(
        &mut self,
        ending: impl FnOnce() -> Option<ObjRef>,
        returned: bool,
    ) {
        let entry = self.activation().trace_entry;
        if !matches!(entry, TraceEntry::Done | TraceEntry::External) {
            return;
        }
        if self.activation().entry == crate::activation::Entry::Method {
            self.guard_off_at_end();
        }
        let Some(subject) = self.invocation_subject() else {
            return;
        };
        if !self.traced_mode().labels {
            return;
        }
        let package = self
            .program_display_name(self.activation().program_id)
            .to_vec();
        let parked = self
            .roots
            .activity_mut()
            .park(ending().into_iter().collect());
        // An empty body ran no clause of its own, so both of its lines' frames
        // report line 1 and no clause rather than the caller's clause.
        let caller_clause = self.runs_empty_body().then(|| {
            let saved = self.save_clause_state();
            self.enter_directive_clause(1);
            saved
        });
        if entry == TraceEntry::External {
            self.trace_invocation_entry();
        }
        // A body that returned, exited or ran off its end shows its clause at
        // the indent of [`Interp::ending_indent`]. A failure leaves the clause
        // at the indent it failed at, a `RETURN` in an `INTERPRET` fragment,
        // or a `RAISE`'s `EXIT` that left a fragment or an internal call, at
        // the `INTERPRET` or calling clause's, and a `REPLY`, whose body has
        // not ended, at the `REPLY`'s own.
        let in_fragment = self
            .activation()
            .cold
            .as_deref()
            .is_some_and(|cold| cold.ended_in_fragment);
        let replying = self.activation().replied.is_some();
        let clause_indent = (returned && !in_fragment && !replying).then(|| {
            let indent = self.ending_indent();
            std::mem::replace(&mut self.activity.clause_state.current_value_indent, indent)
        });
        self.trace_invocation("<I<", &subject, &package);
        if let Some(indent) = clause_indent {
            self.activity.clause_state.current_value_indent = indent;
        }
        if let Some(saved) = caller_clause {
            self.restore_clause_state(saved);
        }
        self.roots.activity_mut().release(parked);
    }

    /// What the running activation announces itself as, or `None` when it
    /// announces nothing at all -- which is the method-or-routine half of
    /// the gate, expressed as the lookup that would supply the substitutions.
    pub(crate) fn invocation_subject(&self) -> Option<Announced> {
        if let Some(identity) = &self.activation().method_identity {
            return Some(Announced::Method {
                name: identity.name.to_vec(),
                scope: self.class_id_text(identity.scope).as_bytes().to_vec(),
            });
        }
        // A program an embedding or the `rexx` command started announces
        // nothing, whether as a command (`CallProgram`, `RXCOMMAND`) or as a
        // subroutine or function (`RXSUBROUTINE`, `RXFUNCTION`).
        if self.activation().call_type == crate::activation::CallType::Command
            || self.activation().flags.embedding_start()
        {
            return None;
        }
        // A program called as a routine is announced under its package name, and
        // so is a prologue, which runs as an external call.
        if self.activation().entry == crate::activation::Entry::TopLevel
            && matches!(
                self.activation().call_type,
                crate::activation::CallType::Subroutine
                    | crate::activation::CallType::Function
                    | crate::activation::CallType::Requires
            )
        {
            let path = self.program_display_name(self.activation().program_id);
            return Some(Announced::Routine {
                name: path.to_vec(),
            });
        }
        let index = self.activation().body?;
        match &self.activation().program.directives.get(index)?.kind {
            DirectiveKind::Routine(routine) => Some(Announced::Routine {
                name: routine.name.to_vec(),
            }),
            // A method's code with no method identity is a `Method` object
            // run as a routine, which is announced as a routine under the
            // method's own name, the name of its package as well
            // (`r[class.routine.call.method]`).
            DirectiveKind::Method(_) => Some(Announced::Routine {
                name: self
                    .program_display_name(self.activation().program_id)
                    .to_vec(),
            }),
            _ => None,
        }
    }

    /// `ADDRESS`'s environment-naming forms that evaluate nothing: the
    /// constant `ADDRESS env` and the bare toggle. The caller has already
    /// turned the command form away, and `ADDRESS VALUE` runs from its value
    /// ([`Interp::exec_address_value`]).
    /// ```text
    /// address envC                    ->  ENVC
    /// address 'LiTeRaL'               ->  LiTeRaL
    /// ```
    pub(super) fn exec_address(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        address: &correxxt_parse::Address,
    ) -> Result<(), Failure> {
        // `environment` before `dynamic`, because the environment is tested
        // ahead of the `ADDRESS VALUE` arm. The parser never fills both, so the
        // order decides nothing today.
        match (&address.environment, &address.dynamic) {
            (None, None) => {
                self.activation_mut().address.toggle();
                return Ok(());
            }
            (Some(environment), _) => {
                if environment.len() > MAX_ADDRESS_NAME_LENGTH {
                    return Err(Raised::environment_name_too_long(
                        MAX_ADDRESS_NAME_LENGTH,
                        environment,
                    )
                    .into());
                }
                self.activation_mut().address.set_bytes(environment);
                self.store_io_config(code, environment, address);
            }
            // `ADDRESS VALUE expr` runs from its value (`Op::ExecValue`).
            (None, Some(_)) => return Err(Loud::instruction(&instruction.kind).into()),
        }
        Ok(())
    }

    /// `ADDRESS VALUE expr`'s work from the value its expression's ops left
    /// (`Op::ExecValue`). The value is the name verbatim:
    /// ```text
    /// nm = 'mIxEd'; address value nm  ->  mIxEd
    /// nm = 'mIxEd'; address (nm)      ->  mIxEd
    /// ```
    pub(crate) fn exec_address_value(
        &mut self,
        code: &Code<'_>,
        address: &correxxt_parse::Address,
        value: ObjRef,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        // The string request comes before the `>>>`,
        // so the trace
        // names the conversion: measured, `trace r` over
        // `address (.K)` with a class-side `makeString` returning
        // `'CMD'` prints `>>>   "CMD"` and `ADDRESS()` answers `CMD`.
        let value = self.required_string_value(value)?;
        // Built in the lent buffer: the rendering exists only to be
        // traced and then copied into the `Rc`, so an owned `Vec` of
        // its own would be an allocation and a free per `ADDRESS
        // VALUE` clause.
        let mut text = self.take_result_buffer();
        text.extend_from_slice(&self.to_text(value));
        self.trace_result(self.activity.clause_state.current_value_indent, &text);
        // A refused `>>>` line stops the clause before the environment
        // changes: measured, `ADDRESS()` still answers the old one.
        if let Err(failure) = self.raise_refused_trace() {
            self.give_result_buffer(text);
            return Err(failure);
        }
        if text.len() > MAX_ADDRESS_NAME_LENGTH {
            let raised = Raised::environment_name_too_long(MAX_ADDRESS_NAME_LENGTH, &text);
            self.give_result_buffer(text);
            return Err(raised.into());
        }
        self.activation_mut().address.set_bytes(&text);
        self.store_io_config(code, &text, address);
        self.give_result_buffer(text);
        Ok(())
    }

    /// `NUMERIC` once its expression, if it has one, has answered `value`:
    /// everything the instruction does past the evaluation, which comes
    /// first in every form. [`crate::ir::Op::ExecValue`] runs this behind the
    /// expression's native ops.
    pub(crate) fn exec_numeric_value(
        &mut self,
        setting: &NumericSetting,
        value: Option<ObjRef>,
    ) -> Result<(), Failure> {
        match setting {
            NumericSetting::Digits => {
                match self.numeric_operand(value, "DIGITS")? {
                    Some((operand, text)) => {
                        let parsed = String::from_utf8_lossy(&text);
                        let outcome = self.activation_mut().settings.set_digits_str(&parsed);
                        self.give_result_buffer(text);
                        if let Err(error) = outcome {
                            let named = self.to_text(operand).to_vec();
                            return Err(raised_naming_the_operand(error, &named).into());
                        }
                    }
                    // The reset stores the default and makes the operand
                    // form's FUZZ check against it, which is the arm the
                    // interpreter runs: it can fail, and the value it names
                    // is the default rather than the setting in force.
                    None => {
                        let default = self.package_default_numeric().digits();
                        self.activation_mut()
                            .settings
                            .reset_digits(default)
                            .map_err(raised_from_settings)?;
                    }
                }
            }
            NumericSetting::Fuzz => match self.numeric_operand(value, "FUZZ")? {
                Some((operand, text)) => {
                    let parsed = String::from_utf8_lossy(&text);
                    let outcome = self.activation_mut().settings.set_fuzz_str(&parsed);
                    self.give_result_buffer(text);
                    if let Err(error) = outcome {
                        let named = self.to_text(operand).to_vec();
                        return Err(raised_naming_the_operand(error, &named).into());
                    }
                }
                None => {
                    let default = self.package_default_numeric().fuzz();
                    self.activation_mut()
                        .settings
                        .reset_fuzz(default)
                        .map_err(raised_from_settings)?;
                }
            },
            // **`FormDefault` and `FormScientific` part company once
            // `::OPTIONS FORM ENGINEERING` moves the package default**:
            // measured, a bare `numeric form` in such a file answers
            // `ENGINEERING` where `numeric form scientific` answers
            // `SCIENTIFIC`.
            NumericSetting::FormDefault => {
                let default = self.package_default_numeric().form();
                self.activation_mut().settings.set_form(default);
            }
            NumericSetting::FormScientific => {
                self.activation_mut().settings.set_form(Form::Scientific);
            }
            NumericSetting::FormEngineering => {
                self.activation_mut().settings.set_form(Form::Engineering);
            }
            NumericSetting::FormValue => {
                // The parser only ever produces this with an expression: an
                // explicit `VALUE` with none is 35.917 at parse time
                // (`instruction.rs::numeric`), and the implicit spelling
                // (`NUMERIC FORM (expr)`) only takes this branch once a token
                // is already known to be there. Loud rather than a panic, on
                // this crate's own rule against aborting on a shape the
                // grammar rules out but the type does not.
                let Some(value) = value else {
                    return Err(Loud::numeric_form_without_expression().into());
                };
                // `set_form_str`'s own doc comment: the runtime `VALUE` path
                // does no uppercasing, no trimming and no abbreviation, unlike
                // the keyword spellings above -- measured, `numeric form
                // value 'engineering'` is 25.11, not accepted
                // case-insensitively.
                self.roots.activity_mut().push_temp(value);
                let text = self.to_text(value).to_vec();
                // `>K>   "FORM" => "engineering"` (F2, branch review): fires
                // before `set_form_str`'s own validation, same as `DIGITS`/
                // `FUZZ` below and `setup_controlled`'s own `TO`/`BY`/`FOR`
                // -- measured, `numeric form value 'engineering'` under
                // `trace r` traces `>K>` and *then* raises 25.11, not the
                // reverse. Untranslated, matching the error report's own
                // `found "engineering"` substitution, which is also
                // unmodified case -- `set_form_str`'s own no-uppercasing
                // rule for this one path, unlike the two keyword spellings
                // above.
                self.trace_numeric_operand("FORM", &text)?;
                // The required-string protocol between the `>K>` and the
                // validation, which is where the string request sits.
                let converted = self.required_string_value(value)?;
                let parsed = String::from_utf8_lossy(&self.to_text(converted)).into_owned();
                if let Err(error) = self.activation_mut().settings.set_form_str(&parsed) {
                    return Err(raised_naming_the_operand(error, &text).into());
                }
            }
        }
        Ok(())
    }

    /// The operand `value` of `NUMERIC DIGITS`/`FUZZ` with its `>K>` line
    /// and its string request, or `None` when the instruction has none.
    fn numeric_operand(
        &mut self,
        value: Option<ObjRef>,
        keyword: &str,
    ) -> Result<Option<(ObjRef, Vec<u8>)>, Failure> {
        let Some(value) = value else {
            return Ok(None);
        };
        self.roots.activity_mut().push_temp(value);
        let mut text = self.take_result_buffer();
        text.extend_from_slice(&self.to_text(value));
        if let Err(failure) = self.trace_numeric_operand(keyword, &text) {
            self.give_result_buffer(text);
            return Err(failure);
        }
        // **The required-string protocol runs after the `>K>` and its answer
        // replaces the bytes**, which is the string request. The trace above
        // names the object and the parse below reads the conversion: `numeric
        // digits .K` with a class-side `makeString` returning `12` traces `>K>
        // "DIGITS" => "The K class"` and then answers `12` to `DIGITS()`.
        let converted = self.required_string_value(value)?;
        if converted != value {
            text.clear();
            text.extend_from_slice(&self.to_text(converted));
        }
        Ok(Some((value, text)))
    }

    /// Traces the operand before its string conversion or any setting change.
    fn trace_numeric_operand(&mut self, keyword: &str, text: &[u8]) -> Result<(), Failure> {
        self.trace_keyword(
            self.activity.clause_state.current_value_indent,
            keyword,
            text,
        );
        if !self.activity.pending_traps.is_empty()
            && let Some(failure) = self.take_trace_failure()
        {
            return Err(failure);
        }
        Ok(())
    }
}

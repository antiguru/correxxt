use super::*;

impl Interp {
    /// Classifies only fall-through and a literal that the IR would intern
    /// without allocating. The send memo's epoch and method rows guard the
    /// body this answer was read from.
    pub(super) fn leaf_return(&self, installed: crate::InstalledMethodBody) -> Option<LeafReturn> {
        let program = self.programs.get(installed.program)?;
        let body = body_of(program, Some(installed.directive))?;
        match body.instructions.as_slice() {
            [] => Some(LeafReturn::Empty),
            [instruction] => {
                let correxxt_parse::InstructionKind::Return {
                    expression: Some(expression),
                } = instruction.kind
                else {
                    return None;
                };
                let correxxt_parse::ExprView::Literal(bytes) = body.expr(expression).kind() else {
                    return None;
                };
                crate::value::canonical_small_int(bytes)
                    .and_then(ObjRef::small_int)
                    .or_else(|| ObjRef::inline_text(bytes))
                    .map(LeafReturn::Literal)
            }
            _ => None,
        }
    }

    /// Whether this leaf's activation could be observed. The guard table
    /// stays dormant until a second activity can observe a method's lock.
    /// A return clause can be skipped only if counting it serves no request.
    #[inline]
    fn leaf_is_quiet(&self, program: ProgramId, leaf: LeafReturn) -> bool {
        !self.activities.guards.is_live()
            && self.switch.is_none()
            && !self.trace_switchable
            && !self.clause_exits
            && self.activity.leaf_method_is_quiet()
            && self.uninit_ready.is_empty()
            && matches!(
                self.trace_mode(),
                crate::trace::TraceMode::NORMAL | crate::trace::TraceMode::OFF
            )
            && self.options_of(program).is_none()
            && (matches!(leaf, LeafReturn::Empty) || self.clause_countdown > 1)
    }

    /// `SYNTAX 98.907` where an instance method of the library's `TimeSpan`
    /// or `DateTime` is entered in a scope other than the class's own, as one
    /// borrowed by `define`, `setMethod`, `enhanced` or `run` can be, on an
    /// instance of the class or on any other object
    /// (r[class.timespan.deviation.206], r[class.datetime.deviation.206]):
    /// the method's variables are those of the class's scope, which no other
    /// scope's pool holds. The check sends the receiver nothing, and the
    /// error is the sender's: no activation of the method has begun.
    fn check_library_receiver(
        &mut self,
        installed: crate::InstalledMethodBody,
        kind: &correxxt_parse::DirectiveKind,
        resolution: Resolution,
    ) -> Result<(), Failure> {
        let Some(checked) = self
            .checked_methods
            .iter()
            .find(|checked| {
                checked.program == installed.program && checked.range.contains(&installed.directive)
            })
            .cloned()
        else {
            return Ok(());
        };
        if matches!(kind, correxxt_parse::DirectiveKind::Method(method) if method.class_method) {
            return Ok(());
        }
        // The scope is all that is checked: a send whose scope is the class's
        // own reaches only an instance of the class, since a scope outside
        // the receiver's classes is refused before any method runs
        // (`SYNTAX 93.957`, for a message to the superclass, `FORWARD CLASS`
        // and a `Message` with a scope alike).
        if self.rexx_package_class(checked.class) == Some(resolution.scope) {
            return Ok(());
        }
        Err(Raised::receiver_kind(checked.kind).into())
    }

    /// Pushes one `::METHOD` body's activation and the [`CallTail`] its
    /// sender's level state goes into, up to the point the body would run.
    ///
    /// [`CallTail`]: crate::run::CallTail
    #[expect(
        clippy::too_many_arguments,
        reason = "the send's own parts, and the receiver's behaviour where the send has it"
    )]
    pub(super) fn begin_method(
        &mut self,
        _cleared: Cleared,
        installed: crate::InstalledMethodBody,
        resolution: Resolution,
        super_scope: SuperScope,
        receiver: ObjRef,
        name: &[u8],
        args: &[Option<ObjRef>],
        leaf: Option<LeafReturn>,
    ) -> Result<Started<Option<ObjRef>>, Failure> {
        let Some(program) = self.programs.get(installed.program).map(Rc::clone) else {
            return Err(Loud::missing_body().into());
        };
        // Every read is `get`, not an index: an `InstalledMethodBody`
        // always names a real directive with a body, but this crate's rule for an internal
        // inconsistency is a loud refusal rather than a panic, and
        // `body_of`'s own `?` already follows it.
        let Some(directive) = program.directives.get(installed.directive) else {
            return Err(Loud::missing_body().into());
        };
        let Some(body) = body_of(&program, Some(installed.directive)) else {
            return Err(Loud::missing_body().into());
        };
        let guarded = self.sends_guarded(
            resolution.method,
            crate::guards::directive_guarded(&directive.kind),
        );
        // A method entered is an activation as a call's callee is, so it
        // takes the same check (`Interp::begin_call`).
        let probe = 0u8;
        if self.nesting_depth() >= MAX_ACTIVATION_DEPTH || self.stack_exhausted(&raw const probe) {
            return Err(Raised::insufficient_stack().into());
        }
        self.check_library_receiver(installed, &directive.kind, resolution)?;
        // A memoized send got here after ordinary receiver and security dispatch.
        // If the manager ran, keep the normal method entry even if it allowed
        // the send. Otherwise a quiet leaf can answer through the same
        // delivery path as other synchronous sends.
        if let Some(leaf) = leaf
            && matches!(super_scope, SuperScope::Known(_))
            && self.leaf_is_quiet(installed.program, leaf)
        {
            self.next_activation_id();
            self.shared_key_for = None;
            let value = match leaf {
                LeafReturn::Empty => None,
                LeafReturn::Literal(value) => {
                    self.count_clause_against_deadline(false)?;
                    Some(value)
                }
            };
            #[cfg(test)]
            tests::count_inlined_method();
            return Ok(Started::Ran(value));
        }
        let plan = self.plan_for(
            BodyKey {
                program: installed.program,
                directive: Some(installed.directive),
            },
            body,
            &program.symbols,
            &program.source,
        );
        let frame = self.roots.push_slots(plan.len());
        let (self_slot, super_slot) = (plan.self_slot, plan.super_slot);
        let reserve_at_once =
            guarded && !plan.traces_entry_early && !self.activities.guards.is_live();
        let callee_id = self.next_activation_id();
        let super_scope = match super_scope {
            SuperScope::In(behaviour) => self.super_scope_in(behaviour, resolution.scope),
            SuperScope::Known(super_scope) => super_scope,
            SuperScope::OfReceiver => self.super_scope_for(receiver, resolution),
        };
        // **The calling convention, entered before anything reads it.** The
        // receiver goes in here and is read back out below, so the identity
        // the activation carries, the `SELF` the body reads and the caller a
        // send inside the body resolves as all name one field rather than
        // each taking its own copy of this function's argument.
        let arguments = self.shared_arguments(args);
        let name = self.activity.invocation_name(name);
        let saved_context = std::mem::replace(
            &mut self.activity.call_context,
            crate::CallContext {
                name: Rc::clone(&name),
                arguments,
                receiver: Some(receiver),
            },
        );
        // **Shadows the parameter**, which is what makes the routing a
        // property of scope rather than of a comment: past this line the name
        // `receiver` is the convention's own field, so the bindings below
        // cannot read the argument even by accident.
        let receiver = self
            .activity
            .call_context
            .receiver
            .expect("the calling convention replaced directly above carries the receiver");
        // The package the `::METHOD` was declared in, exactly as a
        // `::ROUTINE` starts from its own. `running_activation` rather than
        // `activation` because a send made outside any activation has no
        // caller for `::OPTIONS NUMERIC INHERIT` to read.
        let start = self.package_start(
            installed.program,
            self.running_activation().map(|caller| &caller.settings),
        );
        let identity = MethodIdentity {
            name,
            scope: resolution.scope,
            receiver,
        };
        let mut callee = match self.spare_activation() {
            Some(mut spare) => {
                spare.reset_method(
                    callee_id,
                    program,
                    installed.program,
                    installed.directive,
                    plan,
                    frame,
                    identity,
                );
                spare
            }
            None => Box::new(Activation::method(
                callee_id,
                program,
                installed.program,
                installed.directive,
                plan,
                frame,
                identity,
            )),
        };
        // Dictionary mutation must not replace the Method this invocation
        // entered. Existing registered objects use the activation's GC root.
        if let Some(executable) = self.executable_objects.get(resolution.method).copied() {
            callee.cold_mut().executable = Some(executable);
        }
        if let Some(start) = start {
            start.apply(&mut callee);
        }
        // With one activity the lock is the activation's flag alone, taken
        // here unless a package-traced `>I>` has to come first.
        let reserve_at_once = reserve_at_once && !callee.trace_mode.labels;
        callee.flags = crate::activation::ActivationFlags::method(guarded, reserve_at_once);
        self.push_boxed_activation(callee);
        self.trace_package_invocation_entry();
        if guarded && !reserve_at_once {
            self.reserve_for_method(crate::guards::GuardKey {
                object: receiver,
                scope: resolution.scope,
            });
        }

        // `SELF` and `SUPER`, the two locals set on a method activation before
        // its first instruction. Measured in a class method of `::class K`:
        // `say self` is `The K class` and `say super` is `The Class class`.
        let self_slot = match self_slot {
            Some(slot) => slot,
            None => self.slot_of(b"SELF"),
        };
        self.set_variable(frame, self_slot, receiver);
        let super_slot = match super_slot {
            Some(slot) => slot,
            None => self.slot_of(b"SUPER"),
        };
        // `.nil` for the topmost scope, which is what `superScope` answers
        // there.
        self.set_variable(frame, super_slot, super_scope.unwrap_or(ObjRef::NIL));

        // The same level state `Interp::begin_call` saves and restores, set
        // to the same values its `::ROUTINE` arm uses -- that function's own
        // comment enumerates the pieces and carries the measurement for
        // each. A method's clause echoes are at indent 0 whatever the sending
        // clause's own indent was: measured, a send from inside two nested
        // `DO` blocks echoes the method's clauses at 0.
        let saved_clause_state = self.save_clause_state();
        let saved_base = std::mem::replace(&mut self.activity.activation_indent, 0);
        let saved_line = std::mem::take(&mut self.activity.clause_line_override);
        self.activity.call_tails.push(crate::run::CallTail::method(
            saved_context,
            saved_clause_state,
            saved_base,
            saved_line,
        ));
        Ok(Started::Entered)
    }
}

#[cfg(test)]
mod tests;

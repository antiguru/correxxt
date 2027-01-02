use super::*;
use crate::builtin::LocalResult;
use correxxt_parse::NodeKind;

impl Interp {
    /// A started send can finish on the waiting host's thread only if we
    /// already have its complete answer. Resolve at selection, under the
    /// baton. An override or a notification added since START must still
    /// get the ordinary worker dispatch, as must any possible callback.
    pub(crate) fn started_return(
        &mut self,
        send: &crate::scheduler::StartedSend,
        message: ObjRef,
    ) -> Option<(LocalResult, u32)> {
        if self.security_armed
            || send.scope.is_some()
            || !matches!(self.heap.get(message)?.body, Body::Native(_))
            || self.native_entry(message, MESSAGE_PARTIES).is_some()
        {
            return None;
        }
        let receiver = send.receiver;
        let name = &send.name;
        let behaviour = self.receiver_behaviour(receiver).ok()?;
        if self.own_lookup(receiver, name, None).is_some() {
            return None;
        }
        let resolution = self.lookup_behaviour(behaviour, name, None)?;
        if self
            .access_scope_of(resolution.method)
            .is_some_and(|scope| !matches!(scope.access, Access::Default | Access::Public))
        {
            return None;
        }
        let Invocable::Rexx(installed) = self.invocable(resolution, name).ok()? else {
            return None;
        };
        let program = self.programs.get(installed.program)?;
        let directive = program.directives.get(installed.directive)?;
        if self.sends_guarded(
            resolution.method,
            crate::guards::directive_guarded(&directive.kind),
        ) || self.options_of(installed.program).is_some()
            || self
                .check_library_scope(
                    installed.program,
                    installed.directive,
                    resolution.scope,
                    receiver,
                )
                .ok()?
                .is_some()
        {
            return None;
        }
        let (value, clauses) = match self.leaf_return(installed) {
            Some(LeafReturn::Constant(value)) => (LocalResult::Immediate(value), 1),
            Some(LeafReturn::Empty) => return None,
            None => self.started_branch(installed, &send.args)?,
        };
        // Collection could queue UNINIT callbacks at the end of this turn.
        // The switch does not allocate on the Rexx heap. Keep the original
        // send for a worker if its result would collect or overshoot the
        // byte allowance. This depends on the heap at selection, even for
        // a result the plan cached.
        if self.clause_countdown <= clauses
            || matches!(&value, LocalResult::Text(bytes) if !self.local_text_fits(bytes.len()))
        {
            return None;
        }
        // With no manager armed this cannot run user code. Keep the same
        // clearance requirement as every other method entry.
        let (_cleared, _) = self
            .clear_send(
                receiver,
                name,
                &send.args,
                resolution.method,
                SuperScope::In(behaviour),
            )
            .ok()?
            .ok()?;
        Some((value, clauses))
    }

    /// Validate the whole chunk before eliding an activation. Even an
    /// untaken arm may prevent the method from compiling. On any refusal
    /// the worker enters the original method and reports its own error.
    fn started_branch(
        &mut self,
        installed: crate::InstalledMethodBody,
        args: &[Option<ObjRef>],
    ) -> Option<(LocalResult, u32)> {
        use crate::trace::ChunkTrace;
        let key = BodyKey {
            program: installed.program,
            directive: Some(installed.directive),
        };
        let program = Rc::clone(self.programs.get(key.program)?);
        let body = body_of(&program, key.directive)?;
        let plan = self.plan_for(key, body, &program.symbols, &program.source);
        let chunk = self
            .chunk_for(key, ChunkTrace::OFF, body, &program.symbols, &plan)
            .ok()?;
        let (answer, clauses) = plan
            .local_return(body, &program.symbols, &chunk)?
            .select(args)?;
        Some((answer.value(self, args)?, clauses))
    }

    /// Classifies only fall-through and a constant that the IR would answer
    /// without allocating: a literal, a constant symbol, whose value is its
    /// name whatever `NUMERIC` says, and `.true`, `.false` and `.nil`. The
    /// send memo's epoch and method rows guard the body this answer was read
    /// from.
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
                let bytes = match *body.exprs.node(expression).kind() {
                    NodeKind::Literal(bytes) => body.exprs.bytes(bytes),
                    NodeKind::Constant(symbol) => program.symbols.name(symbol).as_bytes(),
                    NodeKind::DotVariable(symbol) => {
                        return crate::eval::constant_environment_symbol(
                            program.symbols.name(symbol),
                        )
                        .map(LeafReturn::Constant);
                    }
                    _ => return None,
                };
                crate::value::canonical_small_int(bytes)
                    .and_then(ObjRef::small_int)
                    .or_else(|| ObjRef::inline_text(bytes))
                    .map(LeafReturn::Constant)
            }
            _ => None,
        }
    }

    /// Whether this leaf's activation could be observed. The guard table
    /// stays dormant until a second activity can observe a method's lock.
    /// A return clause can be skipped only if counting it serves no request.
    #[inline]
    pub(super) fn leaf_is_quiet(&self, program: ProgramId, leaf: LeafReturn) -> bool {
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
        // A library method borrowed onto an object of its own class runs in
        // the class's scope, its `SUPER` behind the class as for a method the
        // object inherits (r[class.object.library-scope]).
        let (resolution, super_scope) = match self.check_library_scope(
            installed.program,
            installed.directive,
            resolution.scope,
            receiver,
        )? {
            Some(scope) => (
                Resolution {
                    scope,
                    ..resolution
                },
                SuperScope::OfReceiver,
            ),
            None => (resolution, super_scope),
        };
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
                LeafReturn::Constant(value) => {
                    self.count_clause_against_deadline(false)?;
                    Some(value)
                }
            };
            #[cfg(test)]
            tests::count_inlined_method();
            return Ok(Started::Ran(value));
        }
        let key = BodyKey {
            program: installed.program,
            directive: Some(installed.directive),
        };
        // A plan is only ever built for a body, so one on file answers for it.
        let plan = match self.plans.get(&key) {
            Some(plan) => Rc::clone(plan),
            None => {
                let Some(body) = body_of(&program, key.directive) else {
                    return Err(Loud::missing_body().into());
                };
                self.plan_for(key, body, &program.symbols, &program.source)
            }
        };
        #[cfg(feature = "adaptive")]
        // Operator dispatch resolves the behaviour without a send-site memo.
        // A checked security callback or a borrowed library scope loses it.
        if (matches!(super_scope, SuperScope::Known(_))
            || (matches!(super_scope, SuperScope::In(_))
                && self
                    .access_scope_of(resolution.method)
                    .is_none_or(|access| {
                        matches!(access.access, Access::Default | Access::Public)
                    })))
            && let Some(hot) = plan.adaptive.enter(self, key, &plan, args)
            && let Some(value) = self.run_adaptive(hot, receiver, resolution.scope, args)
        {
            return Ok(Started::Ran(Some(value)));
        }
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
        let arguments = self.entry_arguments(args);
        let name = plan.invocation_name(name);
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
        let traces_entry = callee.trace_mode.labels;
        let reserve_at_once = reserve_at_once && !traces_entry;
        callee.flags = crate::activation::ActivationFlags::method(guarded, reserve_at_once);
        self.push_boxed_activation(callee);
        // A package-traced `>I>` comes before the method's first clause, which
        // records the arguments its `STACKFRAME` reads: record them for it.
        if traces_entry {
            self.record_call_convention();
            self.trace_package_invocation_entry();
        }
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
        // `.nil` for the topmost scope, which has no scope above it.
        self.set_variable(frame, super_slot, super_scope.unwrap_or(ObjRef::NIL));

        // The same level state `Interp::begin_call` saves and restores, set
        // to the same values its `::ROUTINE` arm uses -- that function's own
        // comment enumerates the pieces and carries the measurement for
        // each. A method's clause echoes are at indent 0 whatever the sending
        // clause's own indent was: measured, a send from inside two nested
        // `DO` blocks echoes the method's clauses at 0.
        let saved_clause_state = self.save_clause_state();
        let saved_base = std::mem::replace(&mut self.activity.activation_indent, 0);
        let saved_line = self.activity.replace_clause_line_override(None);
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
#[cfg(test)]
pub(crate) use tests::count_reused_arguments;

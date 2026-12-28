use crate::ir::UseArgOp;
use crate::plan::UseLocalPlan;
use correxxt_cast::CastFrom;

use super::*;

impl Interp {
    /// `USE LOCAL`.
    /// ```text
    /// as the program's own first instruction    98.993, rc 158
    /// as a ::ROUTINE's own first instruction    98.993, rc 158
    /// anywhere else                             99.910, rc 157
    /// ```
    pub(super) fn exec_use_local(
        &mut self,
        code: &Code<'_>,
        variables: &[VariableRef],
        first_instruction: bool,
    ) -> Result<(), Failure> {
        // 98.993 is "this is not a method invocation" and 99.910 is "it is
        // one, but this is not its first instruction", so what decides
        // between them is the entry kind rather than whether there was a
        // call. For example, `use local` first in a `::ROUTINE` is 98.993 at
        // rc 158, the same answer the top-level shape gets.
        let method_invocation = match self.activation().entry {
            Entry::TopLevel | Entry::InternalCall | Entry::Routine => false,
            Entry::Method => true,
        };
        if first_instruction && method_invocation {
            self.use_local(code, variables)
        } else if first_instruction {
            Err(Raised::use_local_outside_method().into())
        } else {
            Err(Raised::use_local_not_first().into())
        }
    }

    /// `USE LOCAL` as a method's first instruction: the listed names and
    /// `SELF`, `SUPER`, `RC`, `SIGL` and `RESULT` stay local, and every other name binds to the
    /// receiver's pool for the method's scope, a name first met later
    /// included ([`Interp::slot_of`]).
    fn use_local(&mut self, code: &Code<'_>, variables: &[VariableRef]) -> Result<(), Failure> {
        let Some(identity) = self.activation().method_identity.as_ref() else {
            return Err(Raised::use_local_outside_method().into());
        };
        let (scope, receiver) = (identity.scope, identity.receiver);
        let owner = self.pool_owner(receiver)?;
        let plan = self.use_local_plan(code, variables);
        for (slot, name) in &plan.bound {
            self.expose_slot(
                *slot,
                InstanceVar {
                    owner,
                    scope,
                    name: Rc::clone(name),
                },
            );
        }
        let auto = AutoExpose {
            owner,
            scope,
            local: Rc::clone(&plan.local),
        };
        // A name the plan does not hold has a slot past all of the plan's, so
        // binding these after `plan.bound` keeps every binding in slot order.
        // Collecting none allocates nothing.
        let mut names: Vec<(usize, Box<[u8]>)> = (self.activation().extra.iter())
            .map(|(name, slot)| (*slot, name.clone()))
            .collect();
        names.sort_unstable_by_key(|(slot, _)| *slot);
        for (slot, name) in names {
            self.auto_expose_slot(&auto, slot, name);
        }
        self.activation_mut().cold_mut().auto_expose = Some(auto);
        Ok(())
    }

    /// What `variables`, the names a `USE LOCAL` lists, make of the running
    /// body's plan: worked out at the body's first call and shared after it,
    /// because the plan's names are the same on every call.
    fn use_local_plan(&self, code: &Code<'_>, variables: &[VariableRef]) -> Rc<UseLocalPlan> {
        let listed = || {
            variables.iter().map(|variable| {
                let (VariableRef::Direct(id) | VariableRef::Indirect(id)) = variable;
                code.symbols.name(*id).as_bytes()
            })
        };
        let plan = &self.activation().plan;
        if let Some(cached) = plan.use_local.get()
            && cached.listed.iter().map(|name| &name[..]).eq(listed())
        {
            return Rc::clone(cached);
        }
        let local: Rc<[Box<[u8]>]> = [b"SELF".as_slice(), b"SUPER", b"RC", b"SIGL", b"RESULT"]
            .into_iter()
            .chain(listed())
            .map(Into::into)
            .collect();
        let mut bound: Vec<(usize, Rc<[u8]>)> = plan
            .names
            .iter()
            .filter(|(name, _)| shape_of(name) != NameShape::Compound && !local.contains(*name))
            .map(|(name, slot)| (*slot, Rc::from(&name[..])))
            .collect();
        bound.sort_unstable_by_key(|(slot, _)| *slot);
        let built = Rc::new(UseLocalPlan {
            listed: listed().map(Into::into).collect(),
            local,
            bound: bound.into(),
        });
        // Kept for the first instruction to ask. Another one sharing the
        // plan, such as one an `INTERPRET` runs, is answered fresh each time.
        let _ = plan.use_local.set(Rc::clone(&built));
        built
    }

    /// Binds `slot`, named `name`, to `auto`'s pool unless the name is one
    /// `USE LOCAL` keeps local or a compound, which reaches the pool through
    /// its stem.
    pub(crate) fn auto_expose_slot(&mut self, auto: &AutoExpose, slot: usize, name: Box<[u8]>) {
        if shape_of(&name) == NameShape::Compound || auto.local.contains(&name) {
            return;
        }
        self.expose_slot(
            slot,
            InstanceVar {
                owner: auto.owner,
                scope: auto.scope,
                name: name.into(),
            },
        );
    }

    #[inline(always)]
    fn check_use_argument_count(
        &self,
        allow_optionals: bool,
        targets: &[Option<UseTarget>],
        in_method: bool,
    ) -> Result<(), Failure> {
        let supplied = self.activity.call_context.arguments.len();
        // The minimum is the position of the last target that must be
        // supplied -- one with no default of its own. A later target
        // carrying a default does not raise it, which is what makes `use
        // strict arg p, q = 'dflt'` legal with one argument.
        let minimum = targets
            .iter()
            .rposition(|target| {
                target
                    .as_ref()
                    .is_none_or(|target| target.default.is_none())
            })
            .map_or(0, |index| index + 1);
        if supplied < minimum {
            return Err(if in_method {
                Raised::not_enough_method_arguments(minimum).into()
            } else {
                let name = Rc::clone(&self.activity.call_context.name);
                Raised::not_enough_arguments(&name, minimum).into()
            });
        }
        if !allow_optionals && supplied > targets.len() {
            return Err(if in_method {
                Raised::too_many_method_arguments(targets.len()).into()
            } else {
                let name = Rc::clone(&self.activity.call_context.name);
                Raised::too_many_arguments(&name, targets.len()).into()
            });
        }
        Ok(())
    }

    /// Past the end and an omitted argument in the list both mean absence.
    #[inline(always)]
    fn use_argument_at(&self, index: usize) -> Option<ObjRef> {
        self.activity
            .call_context
            .arguments
            .get(index)
            .copied()
            .flatten()
    }

    /// Bind the supplied value, or leave the next ops to compute and bind the
    /// default. Answer the number of ops to skip when a default was unused.
    #[inline(never)]
    pub(crate) fn use_arg_op(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        registers: RegFrame<'_>,
        op: UseArgOp,
    ) -> Result<usize, Failure> {
        let InstructionKind::Use(use_) = &clause.kind else {
            return Err(Loud::instruction(&clause.kind).into());
        };
        let Use::Arg {
            strict,
            allow_optionals,
            targets,
        } = &**use_
        else {
            return Err(Loud::instruction(&clause.kind).into());
        };
        let in_method = self.activation().entry == Entry::Method;
        let (slot, argument, skip) = match op {
            UseArgOp::CheckCount => {
                self.check_use_argument_count(*allow_optionals, targets, in_method)?;
                return Ok(0);
            }
            UseArgOp::Bind { slot, skip } => {
                let argument = self.use_argument_at(usize::from(slot));
                if skip != 0 && argument.is_none() {
                    return Ok(0);
                }
                (slot, argument, skip)
            }
            UseArgOp::BindDefault { slot, src } => (slot, Some(registers.get(src)), 0),
            UseArgOp::Hold { slot, held, skip } => {
                return self
                    .hold_use_target(registers, targets, slot, held, skip, *strict, in_method);
            }
        };
        let index = usize::from(slot);
        let Some(Some(target)) = targets.get(index) else {
            return Err(Loud::instruction(&clause.kind).into());
        };
        // A target with a default never reaches its binder with no value: its
        // `Bind` skips the default's ops and their `BindDefault`, so its
        // `skip` is not 0 and an absent argument returned above, and a
        // `BindDefault` always carries a value. Anything else is an op stream
        // the compiler does not emit.
        if argument.is_none() && target.default.is_some() {
            return Err(Loud::instruction(&clause.kind).into());
        }
        self.bind_use_target(code, index, target, argument, *strict, in_method)?;
        Ok(usize::cast_from(skip))
    }

    /// [`UseArgOp::Hold`]: a message or bracket term target's argument,
    /// which it assigns as a `PARSE` target does, its parts evaluated after
    /// the value's `>>>` line, by the ops after this one. Answers how many
    /// ops to skip: its default's where the argument is there. It has no
    /// `drop`, so an omitted argument without a default leaves it alone and
    /// skips its parts and its assignment, which evaluates none of it.
    #[expect(
        clippy::too_many_arguments,
        reason = "the clause's frame and targets, the op's own fields, and how the clause binds"
    )]
    #[cold]
    #[inline(never)]
    fn hold_use_target(
        &mut self,
        registers: RegFrame<'_>,
        targets: &[Option<UseTarget>],
        slot: u16,
        held: u16,
        skip: u32,
        strict: bool,
        in_method: bool,
    ) -> Result<usize, Failure> {
        let Some(Some(target)) = targets.get(usize::from(slot)) else {
            return Err(Loud::op_not_driven("Hold").into());
        };
        let defaulted = target.default.is_some();
        match self.use_argument_at(usize::from(slot)) {
            Some(value) => {
                registers.set(held, value);
                self.trace_held_argument(value)?;
                Ok(if defaulted { usize::cast_from(skip) } else { 0 })
            }
            None if defaulted => Ok(0),
            None if strict => {
                let position = usize::from(slot) + 1;
                Err(if in_method {
                    Raised::missing_method_argument(position).into()
                } else {
                    let call = Rc::clone(&self.activity.call_context.name);
                    Raised::missing_argument(&call, position).into()
                })
            }
            None => Ok(usize::cast_from(skip)),
        }
    }

    /// The `>>>` line of a message or bracket term target's value.
    fn trace_held_argument(&mut self, value: ObjRef) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        if let Some(rendered) = self.result_text(value)? {
            self.trace_result(indent, &rendered);
        }
        Ok(())
    }

    /// Binds one `USE ARG` target to one argument, or to its default, or to
    /// nothing.
    fn bind_use_target(
        &mut self,
        code: &Code<'_>,
        index: usize,
        target: &UseTarget,
        argument: Option<ObjRef>,
        strict: bool,
        in_method: bool,
    ) -> Result<(), Failure> {
        let position = index + 1;
        if target.alias {
            let Some(argument) = argument else {
                return Err(Raised::variable_reference_omitted(position).into());
            };
            let Some(bound) = self.as_variable_reference(argument) else {
                let found = self.to_text(argument).to_vec();
                return Err(Raised::not_a_variable_reference(position, &found).into());
            };
            let reference = bound.name.clone();
            let slot = bound.home.clone();
            let name = self.use_target_name(code, target)?;
            // **The kinds must match, and the check is before the
            // uninitialised one.** Measured: a target that is both
            // kind-mismatched and already assigned reports the kind error,
            // not 98.995. Compound is not a third kind to handle -- `>p.1`
            // and `>q.1` are both rejected by `correxxt-parse` (20.930/20.931),
            // so each side is a simple variable or a stem and nothing else.
            let target_is_stem = shape_of(&name) == NameShape::Stem;
            let reference_is_stem = shape_of(&reference) == NameShape::Stem;
            if target_is_stem != reference_is_stem {
                // Both substitute the *caller's* name, unlike 98.995 just
                // below, which names the target. Measured with a variable
                // whose value differs from its name, so the two cannot be
                // confused: `p = 'value-not-name'` passed as `>p` reports
                // `found "P"`.
                return Err(if target_is_stem {
                    Raised::not_a_stem_variable_reference(position, &reference).into()
                } else {
                    Raised::not_a_simple_variable_reference(position, &reference).into()
                });
            }
            let index = self.slot_of(&name);
            let frame = self.activation().frame;
            // The target must be **currently unset**. `RootSet::slot`
            // resolves through any alias already in force, which is what the
            // repeat case needs: after one `use arg >q`, `Q` reads the
            // caller's variable, so it "has a value" and the second attempt
            // is refused.
            if !self.target_is_uninitialised(&name, frame, index) {
                return Err(Raised::variable_reference_not_uninitialised(&name).into());
            }
            match slot {
                VarRefHome::Cell(cell) => self.roots.activity_mut().alias_slot(frame, index, cell),
                // The same binding `EXPOSE` makes, on this activation's own
                // slot: the target names the caller's object variable rather
                // than any frame storage, so there is nothing to alias to.
                VarRefHome::Instance { owner, scope } => {
                    let var = InstanceVar {
                        owner,
                        scope,
                        name: reference.clone().into(),
                    };
                    self.expose_slot(index, var);
                }
            }
            // `>R>`, the alias's own line and the **only** trace line this
            // branch emits: no `>>>` and no `>=>`, because nothing was
            // evaluated and nothing was assigned (the alias is traced and the
            // clause returns before any result trace for this case). Caller's
            // name first, target's second -- see
            // `trace_alias`.
            self.trace_alias(
                self.activity.clause_state.current_value_indent,
                &reference,
                &name,
            );
            return Ok(());
        }

        // Present: bind the value. Absent: drop the target -- measured, an
        // absent target does not keep whatever it held before. A target with
        // a default is never absent here (`Interp::use_arg_op` says why).
        let value = argument;
        // A message or bracket term's default, which its ops evaluated into
        // the register its setter's op reads: its `>>>` line, ahead of
        // the parts' ops (`Interp::hold_use_target`).
        if matches!(
            *code.body.exprs.node(target.target).kind(),
            NodeKind::Message { .. }
        ) {
            if let Some(value) = value {
                self.trace_held_argument(value)?;
            }
            return Ok(());
        }
        // A simple variable the plan bound a slot to is assigned through the
        // slot, which is the one `assign_by_name` finds by the name's shape
        // and hash.
        if let NodeKind::Variable(id) = *code.body.exprs.node(target.target).kind()
            && let Some(slot) = code.slot_for(id)
            && let Some(value) = value
        {
            return self.use_into_slot(code, id, slot, value);
        }
        let mut name = self.use_target_name(code, target)?;
        // A compound target's tail takes the values its variables have now,
        // so an earlier target of this `USE` that set one counts.
        // Its trace lines name it as an assignment's do: `>C>` with the
        // source spelling and the resolved name, then `>=>` with the
        // spelling (`r[instr.use.trace.compound]`).
        let compound = match *code.body.exprs.node(target.target).kind() {
            NodeKind::Compound(id) => {
                let (stem_name, stem_at) = code.stem(id);
                let key = self.tail_key(code, id)?;
                let resolved = [stem_name, key.as_slice()].concat();
                let spelling = std::mem::replace(&mut name, resolved);
                Some((stem_name, stem_at, key, spelling))
            }
            _ => None,
        };
        match value {
            Some(value) => {
                // `>>>` then `>=>`, in that order and both at this `USE`
                // clause's own indent -- the argument's result trace comes
                // immediately before the assignment, whose own
                // assignment trace is the second line (the default-value arm
                // below does the identical pair). Measured
                // under `trace r`: `use arg a, b` on a two-argument call
                // traces `>>>     "1"` and `>>>     "2"` and no `>=>`, which
                // is the gating -- `>>>` is `results`, `>=>` is
                // `intermediates`, so the pair is not one line's worth of
                // conditional.
                let indent = self.activity.clause_state.current_value_indent;
                // Render each result and assignment line at its emission point.
                let rendered = self.result_text(value)?;
                if let Some(rendered) = &rendered {
                    self.trace_result(indent, rendered);
                }
                // Immediate values cannot be collected during assignment.
                if matches!(value.decode(), Decoded::Heap { .. }) {
                    self.roots.activity_mut().push_temp(value);
                }
                let shown = match &compound {
                    Some((stem_name, stem_at, key, spelling)) => {
                        self.stem_set_at(stem_name, *stem_at, key, value);
                        self.serve_posted_halt();
                        if self.tracing_intermediates() {
                            self.trace_compound_name(indent, spelling, &name);
                        }
                        spelling
                    }
                    None => {
                        self.assign_by_name(&name, value);
                        &name
                    }
                };
                if let Some(rendered) = self.intermediate_text(value)? {
                    self.trace_assignment(indent, shown, &rendered, value);
                }
                self.serve_halt_after_freeing(compound, name);
                Ok(())
            }
            // `USE STRICT ARG` refuses an omitted position that has no default
            // of its own, where `USE ARG` drops the target. The position is the
            // target's, not the last one supplied: `call r, 2` into `use strict
            // arg a, b` reports `argument 1`.
            None if strict => Err(if in_method {
                Raised::missing_method_argument(position).into()
            } else {
                let call = Rc::clone(&self.activity.call_context.name);
                Raised::missing_argument(&call, position).into()
            }),
            None => {
                match &compound {
                    Some((stem_name, stem_at, key, _)) => {
                        self.stem_drop_tail_at(stem_name, *stem_at, key);
                        self.serve_posted_halt();
                    }
                    None => self.drop_by_name(&name),
                }
                self.serve_halt_after_freeing(compound, name);
                Ok(())
            }
        }
    }

    /// Frees a compound target's key and the names built from it, then
    /// serves a signal's halt posted meanwhile. A long key takes as long to
    /// free as it took to build, so the halt is taken at the end of this
    /// `USE` clause and not at the next clause's first check
    /// (`r[conc.halt.signal.work]`).
    fn serve_halt_after_freeing<T>(&mut self, compound: Option<T>, name: Vec<u8>) {
        if compound.is_some() {
            drop((compound, name));
            self.serve_posted_halt();
        }
    }

    /// [`Interp::bind_use_target`]'s present-value arm for a simple
    /// variable at plan slot `slot`: the same two trace lines, then the
    /// assignment.
    fn use_into_slot(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        slot: usize,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let rendered = self.result_text(value)?;
        if let Some(rendered) = &rendered {
            self.trace_result(indent, rendered);
        }
        if matches!(value.decode(), Decoded::Heap { .. }) {
            self.roots.activity_mut().push_temp(value);
        }
        let frame = self.activation().frame;
        self.set_variable(frame, slot, value);
        if let Some(rendered) = self.intermediate_text(value)? {
            let name = code.symbols.name(id).as_bytes();
            self.trace_assignment(indent, name, &rendered, value);
        }
        Ok(())
    }

    /// Whether a `USE ARG >name` target is in the uninitialised state it
    /// requires: a local variable, so never one an `EXPOSE` or `USE LOCAL`
    /// bound to the object's pool, and for a stem one named as the variable
    /// that owns the slot's storage.
    fn target_is_uninitialised(&self, name: &[u8], frame: SlotFrame, index: usize) -> bool {
        if self.exposure(frame, index).is_some() {
            return false;
        }
        match self.variable(frame, index) {
            None => true,
            Some(value) => {
                let own = self.cell_owner_name(frame, index).unwrap_or(name);
                shape_of(name) == NameShape::Stem && self.is_uninitialised_stem(value, own)
            }
        }
    }

    /// One `USE ARG` target's variable name.
    fn use_target_name(&self, code: &Code<'_>, target: &UseTarget) -> Result<Vec<u8>, Failure> {
        match *code.body.exprs.node(target.target).kind() {
            NodeKind::Variable(id) | NodeKind::Stem(id) | NodeKind::Compound(id) => {
                Ok(code.symbols.name(id).as_bytes().to_vec())
            }
            ref other => Err(Loud::expression(other).into()),
        }
    }
}

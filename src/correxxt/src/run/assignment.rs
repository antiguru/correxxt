use super::*;
use correxxt_core::RegFrame;
use correxxt_parse::ExprId;

impl Interp {
    /// Everything one assignment does once its value has been evaluated:
    /// `>>>`, then the write and the lines the write itself produces.
    #[inline]
    pub(crate) fn assign_evaluated(
        &mut self,
        code: &Code<'_>,
        target: ExprId,
        value: ObjRef,
        at: Option<usize>,
        shared_key: bool,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        // `>>>` fires before the assignment itself
        // (evaluate, trace, *then* assign), which matters only in that the traced value can never be
        // affected by the write it precedes.
        // Reads `current_value_indent` rather than recomputing
        // `static_indent(index)` independently -- the clause unit already
        // computed exactly this value for this same instruction right before the clause
        // ran, and a second computation of the identical quantity is how the
        // two drift, which is exactly what happened here before this fix: this
        // site's own copy never learned about the offset when the field was
        // added.
        let indent = self.activity.clause_state.current_value_indent;
        let target = code.body.expr(target);
        // The entry gate excludes a result line when evaluation enabled tracing.
        if self.activity.clause_state.instructions_traced_at_entry
            && let Some(rendered) = self.result_text(value)?
        {
            self.trace_result_before_effect(indent, &rendered)?;
        }
        if shared_key && let NodeKind::Compound(id) = *code.body.exprs.node(target.id()).kind() {
            return self.assign_compound(code, id, value, indent, true);
        }
        self.assign_expr_target(code, target, value, indent, at)
    }

    /// Writes `value` through the compound target `id`, and traces the
    /// write. `shared_key` says that the value expression read this same
    /// compound with [`crate::eval::SymbolRead::CompoundShared`], whose key
    /// is used here where that read still holds it.
    fn assign_compound(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        value: ObjRef,
        indent: usize,
        shared_key: bool,
    ) -> Result<(), Failure> {
        // **Borrowed, not copied.** `Code::stem` and `SymbolTable::name`
        // both answer with the lifetime of the `Code`, which is the program
        // rather than this `Interp`, so neither needs an owned copy to
        // survive the `&mut self` calls below. The `Variable` arm of
        // `assign_expr_target` has always passed its name borrowed; this arm
        // copied both, and measured with `heaptrack` on
        // `samples/rexxcps.rex` that cost two allocations per compound
        // write.
        let tag = code.symbols.name(id).as_bytes();
        let (stem_name, stem_at) = code.stem(id);
        let mut key = self.take_key_buffer();
        // The read's key is the key this write would build: the read held
        // it only where no activation ran after it began, and the value
        // expression between it and here calls nothing.
        let mut held = None;
        if shared_key && self.shared_key_for.take() == Some(id) {
            std::mem::swap(&mut key, &mut self.shared_key);
            held = self.shared_tail.take();
        } else {
            match self.tail_key_or_long(code, id, &mut key) {
                Ok(None) => {}
                Ok(Some(tail)) => {
                    // A very long tail that holds a value is written where the
                    // lookup finds it, its key never built.
                    if !self.trace_mode().intermediates
                        && self.set_long_tail(stem_name, stem_at, tail, value)
                    {
                        self.give_key_buffer(key);
                        return Ok(());
                    }
                    self.write_text(tail, &mut key);
                }
                Err(failure) => {
                    self.give_key_buffer(key);
                    return Err(failure);
                }
            }
        }
        // The tail the read found, written by its ordinal where it is still
        // that tail, and by its key otherwise.
        if !held.is_some_and(|held| self.stem_set_held(stem_name, stem_at, held, &key, value)) {
            self.stem_set_at(stem_name, stem_at, &key, value);
        }
        // **The resolved name is built only when a line will print it.**
        // `trace_compound_name` returns at once unless intermediates are on,
        // so joining the stem to the tail key ahead of that check allocated a
        // name to discard. This is the rule the value rendering below
        // follows -- `trace.rs`'s own doc comment gives the reasoning for the
        // value half, and the name half is the same argument.
        if self.tracing_intermediates() {
            let mut resolved = stem_name.to_vec();
            resolved.extend_from_slice(&key);
            self.trace_compound_name(indent, tag, &resolved);
        }
        if let Some(rendered) = self.intermediate_text(value)? {
            self.trace_assignment(indent, tag, &rendered, value);
        }
        self.give_key_buffer(key);
        Ok(())
    }

    /// Writes `value` into the slot a plain-variable target is already bound
    /// to, and traces the write. `rendered` is the assigned value's own text
    /// where a `>=>` line will print it, and `None` where none will.
    ///
    /// Panics in a debug build when `id` does not name a simple variable: the
    /// slot written here is the whole name's, which a stem or a compound tail
    /// does not have.
    #[inline]
    pub(crate) fn assign_bound_variable(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        slot: usize,
        value: ObjRef,
        rendered: Option<&[u8]>,
        indent: usize,
    ) {
        self.store_bound_variable(code, id, slot, value);
        // The name is reached only where a line will print it, which is what
        // the general path below pays on every call.
        if let Some(rendered) = rendered {
            self.trace_assignment(indent, code.symbols.name(id).as_bytes(), rendered, value);
        }
    }

    /// [`Interp::assign_bound_variable`] where no line will print the write,
    /// inlined into its caller.
    #[inline(always)]
    pub(crate) fn store_bound_variable(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        slot: usize,
        value: ObjRef,
    ) {
        debug_assert!(
            matches!(
                shape_of(code.symbols.name(id).as_bytes()),
                NameShape::Simple
            ),
            "a bound slot was written for {}, which is not a simple variable",
            code.symbols.name(id),
        );
        let frame = self.activation().frame;
        self.set_variable(frame, slot, value);
    }

    /// Writes `value` through one assignment target that is a name -- a
    /// simple variable, a stem or a compound -- and traces the write. A
    /// message term is a target of `PARSE` and `USE ARG` only, which assign
    /// it through [`Interp::assign_target`].
    pub(crate) fn assign_expr_target(
        &mut self,
        code: &Code<'_>,
        target: ExprRef<'_>,
        value: ObjRef,
        indent: usize,
        at: Option<usize>,
    ) -> Result<(), Failure> {
        match *target.exprs().node(target.id()).kind() {
            NodeKind::Variable(id) => {
                self.assign_name_target(code, NameShape::Simple, id, value, indent, at)
            }
            NodeKind::Stem(id) => {
                self.assign_name_target(code, NameShape::Stem, id, value, indent, at)
            }
            NodeKind::Compound(id) => {
                self.assign_name_target(code, NameShape::Compound, id, value, indent, at)
            }
            ref other => Err(Loud::expression(other).into()),
        }
    }

    /// [`crate::ir::Op::AssignTarget`]: writes the value in register `value`
    /// through the message-term target at `node` of a `PARSE` or `USE ARG`,
    /// and traces the write. The term's parts -- the receiver, the scope and
    /// each argument, in that order -- are in the `count` registers from
    /// `parts`, where the ops before this one evaluated them when the target
    /// is assigned (`r[parse.templates.targets]`, `r[instr.use.message]`),
    /// each argument traced as a result; an omitted argument's register is
    /// not read.
    pub(crate) fn assign_target(
        &mut self,
        code: &Code<'_>,
        registers: RegFrame<'_>,
        node: ExprId,
        value: u16,
        parts: u16,
        count: u16,
    ) -> Result<(), Failure> {
        let exprs = &code.body.exprs;
        let kind = exprs.node(node).kind();
        let NodeKind::Message {
            name,
            scoped,
            children,
            ..
        } = kind
        else {
            return Err(Loud::expression(kind).into());
        };
        // The receiver, then the scope where scoped, then the arguments.
        let args = &exprs.edges(*children)[1 + usize::from(*scoped)..];
        // The op's own `count` bounds every read: the registers past it are
        // not the ones the chunk's validation checked.
        let part = |at: usize| match u16::try_from(at) {
            Ok(at) if at < count => Ok(registers.get(parts + at)),
            _ => Err(Failure::from(Loud::expression(kind))),
        };
        let receiver = part(0)?;
        let scope = match scoped {
            true => Some(part(1)?),
            false => None,
        };
        let first = 1 + usize::from(scope.is_some());
        let mut values = vec![Some(registers.get(value))];
        for (at, &arg) in args.iter().enumerate() {
            values.push(match exprs.is_omitted(arg) {
                false => Some(part(first + at)?),
                true => None,
            });
        }
        let indent = self.activity.clause_state.current_value_indent;
        self.assign_message_target(receiver, name, scope, &values, indent)
    }

    /// [`crate::ir::Op::TargetArgument`]: the `>>>` line a message-term
    /// target's argument owes once its ops have evaluated it, for `value`,
    /// or the empty line an omitted one owes.
    #[cold]
    #[inline(never)]
    pub(crate) fn trace_target_argument(&mut self, value: Option<ObjRef>) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        match value {
            Some(value) => {
                if let Some(shown) = self.result_text(value)? {
                    self.trace_result(indent, &shown);
                }
            }
            None => self.trace_result(indent, b""),
        }
        Ok(())
    }

    /// Sends `name=` to `receiver`, scoped to `scope`, with `values`: the
    /// assigned value ahead of the target's own arguments. A Rexx setter
    /// runs on this Rust stack, so the send is pinned.
    pub(crate) fn assign_message_target(
        &mut self,
        receiver: ObjRef,
        name: &[u8],
        scope: Option<ObjRef>,
        values: &[Option<ObjRef>],
        indent: usize,
    ) -> Result<(), Failure> {
        let mut setter = name.to_vec();
        setter.push(b'=');
        self.validate_scope_override(receiver, scope)?;
        let caller = self.caller();
        let answer = pinned!(
            self,
            crate::pinning::PinKind::TargetSend,
            self.send_message(receiver, &setter, scope, values, caller)
        )?;
        match answer {
            Some(answer) => self.trace_target_answer(&setter, answer, indent),
            None => Ok(()),
        }
    }

    /// The line that a message-term target owes for what its setter
    /// `setter` answered.
    #[inline]
    pub(crate) fn trace_target_answer(
        &mut self,
        setter: &[u8],
        answer: ObjRef,
        indent: usize,
    ) -> Result<(), Failure> {
        if let Some(shown) = self.intermediate_text(answer)? {
            self.trace_assignment(indent, setter, &shown, answer);
        }
        Ok(())
    }

    /// Writes `value` through the variable `id` names, of the given shape,
    /// and traces the write.
    pub(crate) fn assign_name_target(
        &mut self,
        code: &Code<'_>,
        shape: NameShape,
        id: SymbolId,
        value: ObjRef,
        indent: usize,
        at: Option<usize>,
    ) -> Result<(), Failure> {
        match shape {
            NameShape::Simple => {
                let name = code.symbols.name(id).as_bytes();
                let slot = match at {
                    Some(slot) => slot,
                    None => self.slot_of(name),
                };
                let frame = self.activation().frame;
                self.set_variable(frame, slot, value);
                if let Some(rendered) = self.intermediate_text(value)? {
                    self.trace_assignment(indent, name, &rendered, value);
                }
            }
            // `stem. = expr`: replace-and-rebind, through the
            // library `stem_assign` already builds -- this arm is the
            // dispatch, not new stem logic.
            NameShape::Stem => {
                // The tripwire `crate::ir::drive`'s `Op::Store` arm carries
                // for the compiled side, here where **both** engines pass:
                // a slot handed to this arm was resolved against the symbol's
                // own id and is silently shadowed below, so a caller that
                // started supplying one would write through the entry's slot
                // and never learn that its own was ignored.
                debug_assert!(
                    at.is_none(),
                    "a stem write was handed a slot, and the slot it writes comes from the entry"
                );
                let name = code.symbols.name(id).as_bytes();
                let at = code.compound(id).and_then(|entry| entry.stem_at);
                self.stem_assign_at(name, at, value);
                if let Some(rendered) = self.intermediate_text(value)? {
                    self.trace_assignment(indent, name, &rendered, value);
                }
            }
            // `a.b = expr`: resolve the tail key the same way reading
            // `a.b` would (`read_symbol`'s `Compound` read), then
            // mutate that one tail in place through `stem_set`.
            NameShape::Compound => {
                // `read_symbol`'s own compound tripwire, on the writing
                // side. A compound-shaped name **can** reach
                // `Plan::by_symbol`: `Plan::bind` puts every name it binds
                // whole there, and `note_loop` and `note_parse` both call it
                // with spellings that may be compound-shaped. So a caller
                // reaching for a slot by this symbol's id can find one, and it
                // is not the slot this arm writes.
                debug_assert!(
                    at.is_none(),
                    "a compound write was handed a slot, and the slot it writes is the stem's"
                );
                self.assign_compound(code, id, value, indent, false)?;
            }
        }
        Ok(())
    }
}

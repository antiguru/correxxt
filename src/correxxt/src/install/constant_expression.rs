use super::*;
use correxxt_parse::{ExprId, Exprs};

/// A `::CONSTANT` expression ready to run: its arena, wrapped in a code body
/// of no clauses so ops read its nodes as any code's, and its value chunk.
pub(crate) struct ConstantChunk {
    body: CodeBody,
    pub(crate) chunk: crate::ir::Chunk,
}

/// A `::CONSTANT` level that [`Interp::open_constant_level`] pushed and
/// [`Interp::close_constant_level`] pops: what the close puts back.
pub(super) struct ConstantLevel {
    frame: SlotFrame,
    installing: Option<SlotFrame>,
    saved_clause: SavedClauseState,
    saved_context: CallContext,
    /// The condition the wait for the level's guard raised, which the first
    /// expression run on the level answers in place of its value.
    refused: Option<Failure>,
    /// The directive the level was opened for, and the scope of the method
    /// object made for it, which each later directive run on the level gets
    /// one of its own of (`r[dir.constant.deviation.69]`); `None` when the
    /// level runs a method object it was given.
    made_for: Option<(usize, ObjRef)>,
}

impl Interp {
    /// Runs the `::CONSTANT` expression of `program`'s directive `directive` as
    /// a method of its own, on a level of its own
    /// ([`Interp::open_constant_level`]).
    pub(super) fn eval_constant_expression(
        &mut self,
        id: ProgramId,
        program: &Rc<LoadedProgram>,
        run: ConstantRun<'_>,
        directive: usize,
        expression: (&Exprs, ExprId),
        level: Option<usize>,
    ) -> Result<ObjRef, Failure> {
        let mut opened = self.open_constant_level(id, program, run, directive, level)?;
        let result = self.run_on_constant_level(id, program, &mut opened, directive, expression);
        self.close_constant_level(opened, result.as_ref().ok().copied());
        result
    }

    /// Pushes the level that runs `::CONSTANT` expressions: a guarded `METHOD`
    /// level named `run`'s name with `run`'s receiver and scope, stopped on the
    /// clause of directive `directive`, whose executable is a `Method` of its
    /// own and which the package's `::OPTIONS TRACE` traces as a method. While
    /// a package installs, below it is the level installing the package,
    /// stopped on directive `level`, the `::CLASS` installed last.
    ///
    /// All the expressions of one class share the level while the package
    /// installs (`r[dir.constant.expression.shared]`): one guard reservation,
    /// one `>I>` and `<I<` pair and one variable pool, though each runs a
    /// method object of its own.
    pub(super) fn open_constant_level(
        &mut self,
        id: ProgramId,
        program: &Rc<LoadedProgram>,
        run: ConstantRun<'_>,
        directive: usize,
        level: Option<usize>,
    ) -> Result<ConstantLevel, Failure> {
        let ConstantRun {
            name,
            receiver,
            scope: class,
            executable,
            arguments,
        } = run;
        // The guard `Interp::begin_method` takes before it pushes a method's
        // level: a constant's method that sends itself the message that runs
        // it again (through `.Class~define`) is an unbounded recursion, and it
        // raises 11.1 at the activation limit or when the stack runs short, as
        // a recursive method does.
        let probe = 0u8;
        if self.nesting_depth() >= crate::run::MAX_ACTIVATION_DEPTH
            || self.stack_exhausted(&raw const probe)
        {
            return Err(Raised::insufficient_stack().into());
        }
        // Taken before the frame is pushed, as every activation's is.
        let caller = self.activity.install_caller.clone().flatten();
        let start = self.package_start(id, caller.as_ref());
        let made_for = executable.is_none().then_some((directive, class));
        let executable = match executable {
            Some(executable) => executable,
            None => self.constant_executable(id, directive, class)?,
        };
        let line = directive_clause(program, &program.directives[directive]).0;
        let saved_clause = self.save_clause_state();
        let installing = self.activity.install_call.map(|call_type| {
            let frame = self.roots.push_slots(0);
            let level_id = self.next_activation_id();
            let mut installing = Activation::new(
                level_id,
                Rc::clone(program),
                id,
                Rc::new(Plan::default()),
                frame,
            );
            installing.call_type = call_type;
            installing.body = None;
            installing.cold_mut().directive_clause = level;
            self.push_activation(installing);
            self.record_call_convention();
            let line = level.map_or(0, |class| {
                directive_clause(program, &program.directives[class]).0
            });
            self.enter_directive_clause(line);
            frame
        });
        let frame = self.roots.push_slots(0);
        let activation_id = self.next_activation_id();
        let name: Rc<[u8]> = Rc::from(name);
        let mut activation = Activation::method(
            activation_id,
            Rc::clone(program),
            id,
            directive,
            Rc::new(Plan::default()),
            frame,
            MethodIdentity {
                name: Rc::clone(&name),
                scope: class,
                receiver,
            },
        );
        // It starts from the package's `::OPTIONS` settings, and under
        // `NUMERIC INHERIT` from the installing activation's. Measured:
        // `::constant k (1+b)` under `::OPTIONS NOVALUE SYNTAX` is 98.986,
        // `(1/3)` under `::OPTIONS DIGITS 5` is `0.33333`, and under
        // `NUMERIC INHERIT` in a file a `DIGITS 4` package requires, `0.3333`.
        if let Some(start) = start {
            start.apply(&mut activation);
        }
        // No body: the expression is all it runs, so a call in it finds no
        // label of its own.
        activation.body = None;
        activation.cold_mut().executable = Some(executable);
        activation.cold_mut().directive_clause = Some(directive);
        let saved_context = std::mem::replace(
            &mut self.activity.call_context,
            CallContext {
                name,
                arguments: Rc::from(arguments),
                receiver: Some(receiver),
            },
        );
        self.push_activation(activation);
        // Stopped on the directive's clause before the `>I>` line, whose
        // `STACKFRAME` reports it.
        self.enter_directive_clause(line);
        // Guarded, as the method object reports, and waited for here: the
        // level runs no clause where a queued wait would be served.
        self.trace_package_invocation_entry();
        self.reserve_for_method(crate::guards::GuardKey {
            object: receiver,
            scope: class,
        });
        let reserved = self.serve_guard_wait(false);
        self.record_call_convention();
        let self_slot = self.slot_of(b"SELF");
        self.set_variable(frame, self_slot, receiver);
        let super_slot = self.slot_of(b"SUPER");
        // The receiver's behaviour's super scope, as `Interp::begin_method`
        // writes it, `.nil` for the topmost scope.
        let super_scope = self.super_scope_of(receiver, class);
        self.set_variable(frame, super_slot, super_scope.unwrap_or(ObjRef::NIL));
        Ok(ConstantLevel {
            frame,
            installing,
            saved_clause,
            saved_context,
            refused: reserved.err(),
            made_for,
        })
    }

    /// Runs the expression of `program`'s `::CONSTANT` directive `directive`
    /// on `opened`, the level on top, stopped on the directive's clause, which
    /// it echoes, and answers its value, which it traces.
    ///
    /// The expression runs from its value chunk (`r[dir.constant.expression]`),
    /// compiled on its first run under the level's trace setting and kept
    /// ([`Interp::constant_chunk`]).
    pub(super) fn run_on_constant_level(
        &mut self,
        id: ProgramId,
        program: &Rc<LoadedProgram>,
        opened: &mut ConstantLevel,
        directive: usize,
        (exprs, root): (&Exprs, ExprId),
    ) -> Result<ObjRef, Failure> {
        if let Some(failure) = opened.refused.take() {
            return Err(failure);
        }
        if let Some((first, class)) = opened.made_for
            && first != directive
        {
            let executable = self.constant_executable(id, directive, class)?;
            self.activation_mut().cold_mut().executable = Some(executable);
        }
        let (line, text) = self.directive_text(id, program, &program.directives[directive]);
        self.activation_mut().cold_mut().directive_clause = Some(directive);
        self.enter_directive_clause(line);
        // Each expression is a clause of the level's: a `TRACE()` in the first
        // may announce the level's `>I>`, one in a later expression may not,
        // as on ooRexx.
        let activation = self.activation_mut();
        if !activation.is_settled() {
            activation.settle();
        }
        self.trace_clause(line, 0, &text);
        let constant = self.constant_chunk(id, directive, exprs, root)?;
        // No plan: every read is unresolved and goes by name through
        // `slot_of`, which is where `SELF` and `SUPER` stand in this level's
        // frame of no static slots.
        let code = Code {
            body: &constant.body,
            symbols: &program.symbols,
            plan: None,
        };
        // The body holds no instruction 0: a value chunk's ops are an
        // expression's and its answer, and none of them reads a clause.
        let value = self.run_kept_value_chunk(&code, &constant.chunk, 0, None)?;
        if let Some(rendered) = self.result_text(value)? {
            self.trace_result(0, &rendered);
        }
        // The clause ends here, so a halt asked for while it ran, also by a signal that nothing has
        // served yet, is its HALT (`r[dir.constant.expression.halt]`): the level runs no later
        // clause to take it.
        self.serve_signal_now();
        self.take_requested_halt()?;
        Ok(value)
    }

    /// Pops `opened` and what [`Interp::open_constant_level`] pushed below it,
    /// after its `<I<` line, which `value`, the last expression's, decides:
    /// `None` where that expression failed.
    pub(super) fn close_constant_level(&mut self, opened: ConstantLevel, value: Option<ObjRef>) {
        let ConstantLevel {
            frame,
            installing,
            saved_clause,
            saved_context,
            refused: _,
            made_for: _,
        } = opened;
        self.trace_invocation_exit(|| value, value.is_some());
        self.guard_off_at_end();
        self.activity.call_context = saved_context;
        self.pop_activation();
        self.roots.activity_mut().pop_slots(frame);
        if let Some(level_frame) = installing {
            self.pop_activation();
            self.roots.activity_mut().pop_slots(level_frame);
        }
        self.restore_clause_state(saved_clause);
    }

    /// The code and value chunk of `program`'s `::CONSTANT` directive
    /// `directive`, whose expression is `exprs`' slot `root`: from the cache,
    /// or compiled and cached.
    ///
    /// Compiled against [`Plan::default()`], so every read resolves by name,
    /// as the level's frame of no static slots needs, and **unsettled**
    /// (`compile_value`'s `settled = false`): a call in the expression, a
    /// `TRACE()` among them, can change the level's setting part way through,
    /// and an echo op not in the stream cannot be gated back on. A width
    /// past the compiled form raises 5 here, on the constant's own level.
    fn constant_chunk(
        &mut self,
        id: ProgramId,
        directive: usize,
        exprs: &Exprs,
        root: ExprId,
    ) -> Result<Rc<ConstantChunk>, Failure> {
        // The chunk is compiled unsettled, so its ops do not depend on the trace setting.
        let key = plan::BodyKey {
            program: id,
            directive: Some(directive),
        };
        if let Some(constant) = self.constant_chunks.get(&key) {
            return Ok(Rc::clone(constant));
        }
        let trace = self.chunk_trace();
        let chunk = match crate::ir::compile_value(exprs, root, &Plan::default(), trace, false) {
            Ok(chunk) => chunk,
            Err(crate::ir::Refused::Body(_)) => return Err(Raised::system_resources().into()),
            Err(crate::ir::Refused::Operand) => return Err(Loud::chunk_refused().into()),
        };
        let constant = Rc::new(ConstantChunk {
            body: CodeBody {
                exprs: exprs.clone(),
                ..CodeBody::default()
            },
            chunk,
        });
        self.constant_chunks.insert(key, Rc::clone(&constant));
        Ok(constant)
    }
}

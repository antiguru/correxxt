//! The operators: arithmetic, concatenation, comparison and logic, over
//! values the compiled ops hand them, and the reads and trace lines those ops
//! share.

use crate::error::Raised;
use crate::value::{
    PieceSlot, QuickOperand, Referent, TEXT_SCRATCH, canonical_small_int, exact_small_int,
    within_digits,
};
use crate::{Code, Failure, Interp, Loud, StackSpan};
use correxxt_core::{
    Body, Bytes, Decoded, INLINE_BYTES, INLINE_TEXT, NotNumeric, ObjRef, SHARED_MIN,
};
use correxxt_num::{ArithError, CompareOp, DivOp, Number, Scaled};
use correxxt_parse::{CallTarget, ExprId, ExprRef, Exprs, NodeKind, Operator, PrefixOp, SymbolId};

/// Which of the three bare-symbol reads an expression is, carried where the
/// `NodeKind` itself is not.
pub(crate) const LOGICAL_TRUE: ObjRef = ObjRef::inline_byte(b'1');
/// See [`LOGICAL_TRUE`].
pub(crate) const LOGICAL_FALSE: ObjRef = ObjRef::inline_byte(b'0');

/// The value a comparison or logical operator answers with.
pub(crate) const fn logical(holds: bool) -> ObjRef {
    if holds { LOGICAL_TRUE } else { LOGICAL_FALSE }
}

/// The value of the environment symbol `name` where the name alone decides it.
///
/// **The parser's own names never reach resolution and every other one
/// does.** The parser reads three names itself: `.NIL`,
/// `.TRUE` and `.FALSE`. They are parse-time constants. With
/// `::class True` in the file, `say .TRUE` still prints `1` where `say
/// value('.TRUE')` prints `The TRUE class`, because only the second goes
/// through variable resolution.
#[inline]
pub(crate) fn constant_environment_symbol(name: &str) -> Option<ObjRef> {
    match name {
        ".NIL" => Some(ObjRef::NIL),
        // `.true`/`.false` need no representation of their own (D15):
        // they are the shared one-byte strings "1" and "0", the
        // `LOGICAL_TRUE`/`LOGICAL_FALSE` constants every built-in boolean
        // answers as well.
        ".TRUE" => Some(LOGICAL_TRUE),
        ".FALSE" => Some(LOGICAL_FALSE),
        _ => None,
    }
}

/// What an arithmetic operator's left operand turned out to be.
enum ArithOperand {
    Number(Number),
    Send(ObjRef),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SymbolRead {
    /// `NodeKind::Variable`: one slot, and the derived name when it is unset.
    Simple,
    /// `NodeKind::Stem`: one slot too, but a miss allocates a real
    /// `Body::Stem` there rather than deriving a name (`Interp::read_stem`).
    Stem,
    /// `NodeKind::Compound`: a stem slot and a tail key resolved at the read
    /// site, neither of which is the symbol's own slot -- which is why a
    /// compound is the kind a compiled read has no slot for.
    Compound,
    /// A [`SymbolRead::Compound`] in the value of an assignment to the same
    /// compound, whose write uses the key this read resolves rather than
    /// resolving it again (`share_tail_key` in `ir/compile.rs` says
    /// where). The read holds its key in `Interp::shared_key` for that
    /// write.
    CompoundShared,
    /// `NodeKind::DotVariable`: an environment symbol, which traces `>E>`.
    Environment,
}

impl Interp {
    /// Enters one call or send level: counts it in `activity.depth` for
    /// [`StackSpan`], and raises 11.1 when the thread's stack has too little
    /// left for the level to run. The caller leaves the level by decrementing
    /// `activity.depth` once the callee has answered. The count itself is not
    /// limited here: a level whose callee runs Rexx code (a body, or a
    /// `::CONSTANT` expression) pushes an activation, and the activation limit
    /// (`MAX_ACTIVATION_DEPTH`) is checked before that push, so it bounds
    /// those levels; the stack check bounds the rest.
    #[inline(always)]
    pub(crate) fn enter_call_level<T>(&mut self, anchor: *const T) -> Result<(), Failure> {
        let here = anchor.addr();

        self.activity.depth += 1;
        if self.activity.depth == 1 {
            self.activity.stack_entry = here;
        }
        if self.activity.depth > self.activity.max_depth {
            self.activity.max_depth = self.activity.depth;
            self.activity.stack_first = self.activity.stack_entry;
            self.activity.stack_deepest = here;
        }

        // Checked after the bookkeeping above, so a run that runs out of stack
        // still gets an accurate `StackSpan`: the deepest level reached is this
        // one, not the one before it.
        if self.stack_exhausted(anchor) {
            self.activity.depth -= 1;
            return Err(Raised::insufficient_stack().into());
        }
        Ok(())
    }

    /// `>L>`/`>V>`/`>E>`/`>C>`/`>O>`/`>P>`/`>F>`, dispatched on `expr.kind`
    /// (`>A>` is not here: an argument's line belongs to the *call site*
    /// that evaluated it, not to the argument expression's own node --
    /// `Op::PushArg` owns it) -- the line a trace op emits for the node it
    /// names, with `value` already computed. A no-op immediately when
    /// `!self.tracing_intermediates()`
    /// (`TRACE I` only; `TRACE R` never reaches any of these, measured),
    /// so the match below only ever runs its own `to_text` cost under `I`.
    #[inline]
    pub(crate) fn trace_intermediate(
        &mut self,
        code: &Code<'_>,
        expr: ExprRef<'_>,
        value: ObjRef,
    ) -> Result<(), Failure> {
        if !self.tracing_intermediates() {
            return Ok(());
        }
        self.trace_intermediate_event(code, expr, value)
    }

    /// [`Interp::trace_intermediate`]'s body, entered only under `TRACE I`.
    /// `value` is rooted while its line is written, because a delivery to
    /// `.TraceOutput` runs Rexx clauses that can collect.
    #[inline(never)]
    fn trace_intermediate_event(
        &mut self,
        code: &Code<'_>,
        expr: ExprRef<'_>,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(value);
        let traced = self.trace_intermediate_line(code, expr, value);
        self.roots.activity_mut().pop_frame(frame);
        traced
    }

    fn trace_intermediate_line(
        &mut self,
        code: &Code<'_>,
        expr: ExprRef<'_>,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        match *expr.exprs().node(expr.id()).kind() {
            // `Constant`'s own shape is reasoned from `Literal`'s measured
            // one, not independently probed (this crate's own report says
            // so) -- both are `>L>` with no tag.
            // `echo_literal` rather than an open-coded render plus
            // `trace_literal`, because the compiled stream's own
            // `Op::TraceLiteral` emits the identical line from a register and
            // the two must not be able to disagree about it.
            NodeKind::Literal(_) | NodeKind::Constant(_) => self.echo_literal(value),
            // The three bare-symbol reads, all through the one function
            // `crate::ir::Op::TraceRead` enters from a register -- for the
            // reason `echo_literal` above is one function: a compiled read
            // emits nothing of its own, so the line has to come from an op,
            // and the two emissions must not be able to disagree.
            // `echo_symbol_read`'s own doc comment has what a compound owes
            // that this does not emit.
            NodeKind::Variable(id) | NodeKind::Stem(id) | NodeKind::Compound(id) => {
                self.echo_symbol_read(code, id, value)?;
            }
            // `.NIL`/`.TRUE`/`.FALSE` -- `>E>`. The other `DotVariable` names all fail loudly
            // before reaching here (`environment_symbol`), so this is
            // exhaustive over what can arrive.
            NodeKind::DotVariable(id) => self.echo_environment_symbol(code, id, value)?,
            // `>P>`, not `>O>` -- a prefix operator's line is its own, which
            // is why this is not the arm below with a different operator type.
            // `echo_prefix_op` rather than an open-coded render plus
            // `trace_prefix_op`, because the compiled stream's own
            // `crate::ir::Op::TracePrefix` emits the identical line from a
            // register and the two must not be able to disagree -- the reason
            // `echo_literal` above is one function.
            NodeKind::Prefix { op, .. } => self.echo_prefix_op(op, value),
            // Every binary operator, arithmetic, comparison, logical and
            // concatenation alike, traces as `>O>` -- one `match` arm is shared
            // by every family. `echo_operator` rather than an open-coded render
            // plus `trace_operator`, because the compiled stream's own
            // `crate::ir::Op::TraceOperator` emits the identical line from a
            // register and the two must not be able to disagree -- the reason
            // `echo_literal` above is one function.
            NodeKind::Binary { op, .. } => self.echo_operator(op, value),
            // `>name`/`<name` traces as an **operator**, not as the read of the
            // variable it names: `>O> ">" => "PQ"`, the referenced variable's
            // own *name* as the operator's value (the reference operator never
            // reads the variable's value at all, so there is no `>V>` line to
            // go with it). At both spellings and in both positions -- `say
            // >pq`, `say <pq`, `call sub >pq` and `call sub <pq` -- all trace
            // `>O> ">" => "PQ"`, the `<` form included: the literal `">"` is
            // passed regardless of which byte was written.
            NodeKind::VariableReference { symbol, .. } => {
                // The reference's own name: an alias
                // made by `USE ARG >x` names the variable it refers to.
                let name = match self.as_variable_reference(value) {
                    Some(reference) => reference.name.to_vec(),
                    None => code.symbols.name(symbol).as_bytes().to_vec(),
                };
                self.trace_operator(indent, b">", &name);
            }
            // `>F>`, the **function form only** -- `trace_function`'s own
            // doc comment has the measured pair that separates it from
            // `CALL`. The tag is the name as the call site spells it: a
            // symbol target arrives already upcased and a literal one
            // verbatim (`correxxt-parse`'s own `CallTarget`), which is the same
            // pair of spellings `Op::CallArgs` resolves against.
            NodeKind::Call { target, .. } => {
                let name = match target {
                    CallTarget::Symbol(id) => code.symbols.name(id).as_bytes().to_vec(),
                    CallTarget::Literal(bytes) => expr.exprs().bytes(bytes).to_vec(),
                };
                let text = self.traced_string_value_text(value)?;
                self.trace_function(indent, &name, &text);
            }
            // `>F>` too, tagged with the routine name **alone** -- measured,
            // `trace i` over `say w:wroutine()` traces
            // `>F>   WROUTINE => "wroutine ran"`, with no qualifier on the
            // tag, which is why this shares the arm above's emitter rather
            // than `>N>`'s.
            NodeKind::QualifiedCall { name, .. } => {
                let name = code.symbols.name(name).as_bytes().to_vec();
                let text = self.traced_string_value_text(value)?;
                self.trace_function(indent, &name, &text);
            }
            // `>N>`, tagged `namespace:class`:
            // the tag is the two symbols joined by a colon.
            NodeKind::ClassResolver { namespace, name } => {
                let mut tag = code.symbols.name(namespace).as_bytes().to_vec();
                tag.push(b':');
                tag.extend_from_slice(code.symbols.name(name).as_bytes());
                let text = self.traced_string_value_text(value)?;
                self.trace_namespace(indent, &tag, &text);
            }
            // **`>M>` is not here**, and that is the one value prefix this
            // hook does not own: the message-assignment form is an
            // instruction that never evaluates its term as an expression, so
            // a hook arm would print the line for one of the two forms only.
            // The send ops emit it instead (`Interp::trace_sent`), at the same
            // point in the sequence this hook would have.
            NodeKind::Message { .. } => {}
            // A comma list (`NodeKind::Logical`) has no value line of its
            // own -- each element is an expression of its own, whose `>>>`
            // line `Op::ListDecide` or `Op::ConditionJump` traces. No other
            // node kind has a value line.
            _ => {}
        }
        Ok(())
    }

    /// One bare symbol's read, for a `Variable`, `Stem` or `Compound` node,
    /// entered from `crate::ir::Op::Load`, from a template operand the engine
    /// reads itself and from a `(name)` selector of a variable list. `chunk` is
    /// the load's own, which holds the memo an environment read's `at` names;
    /// the other two have none.
    pub(crate) fn read_symbol(
        &mut self,
        code: &Code<'_>,
        chunk: Option<&crate::ir::Chunk>,
        read: SymbolRead,
        id: SymbolId,
        at: Option<usize>,
    ) -> Result<ObjRef, Failure> {
        match read {
            SymbolRead::Simple => {
                let (value, novalue) = self.read_at(code, id, at);
                self.novalue_check(novalue, value)?;
                Ok(value)
            }
            SymbolRead::Stem => Ok(self.read_stem_at(code.symbols.name(id).as_bytes(), at)),
            // `id` names the *whole* compound (its interned spelling is the
            // full dotted text); the split decomposes it into the stem's own
            // name and the tail pieces `tail_key` (`stem.rs`) resolves into
            // the one key `stem_get` looks up.
            SymbolRead::Compound | SymbolRead::CompoundShared => {
                debug_assert!(
                    at.is_none(),
                    "a compound read was handed a slot, and the slot it reads is the stem's"
                );
                let (stem_name, stem_at) = code.stem(id);
                // Borrowed and handed back, rather than a fresh key per read
                // -- see `Interp::key_buffer`. The `?` below is why the return
                // is placed before it: an early exit there would lose the
                // buffer, which is safe but forfeits the reuse.
                // A shared read holds its key only where no activation was
                // pushed from here to the end of the read: a tail's string
                // request or a NOVALUE hook runs code, and that code could
                // assign a tail variable. Set here, the push clears it.
                let shared = read == SymbolRead::CompoundShared;
                if shared {
                    self.shared_key_for = Some(id);
                }
                let mut key = self.take_key_buffer();
                match self.tail_key_or_long(code, id, &mut key) {
                    Ok(None) => {}
                    Ok(Some(tail)) => {
                        // A very long tail is looked up where it lies. The
                        // write after a shared read finds it as fast again, so
                        // nothing is held for it.
                        if !self.tracing_intermediates()
                            && let Some((value, _)) = self.find_long_tail(stem_name, stem_at, tail)
                        {
                            self.give_key_buffer(key);
                            self.shared_key_for = None;
                            return Ok(value);
                        }
                        self.write_text(tail, &mut key);
                    }
                    Err(failure) => {
                        self.give_key_buffer(key);
                        self.shared_key_for = None;
                        return Err(failure);
                    }
                }
                // `>C>`, here rather than in `echo_symbol_read_line`, so that
                // the tail is resolved once per reference -- that function's
                // own doc comment has the reason. It is written once the read
                // is known not to raise: a read that raises `NOVALUE`, or
                // 98.986 under `::OPTIONS NOVALUE SYNTAX`, writes none
                // (`r[instr.trace.compound.raised]`).
                let printed = self.tracing_intermediates().then(|| {
                    let mut printed = stem_name.to_vec();
                    printed.extend_from_slice(&key);
                    printed
                });
                let (value, novalue, held) = self.stem_get_holding(stem_name, stem_at, &key);
                // Held only untraced, so that a traced write resolves and
                // prints its own name the way it always has.
                if shared {
                    if self.shared_key_for == Some(id) && !self.tracing_intermediates() {
                        self.shared_key.clear();
                        self.shared_key.extend_from_slice(&key);
                        self.shared_tail = held;
                    } else {
                        self.shared_key_for = None;
                    }
                }
                self.give_key_buffer(key);
                if let Err(failure) = self.novalue_check(novalue, value) {
                    self.shared_key_for = None;
                    return Err(failure);
                }
                if let Some(printed) = printed {
                    let tag = code.symbols.name(id).as_bytes().to_vec();
                    let indent = self.activity.clause_state.current_value_indent;
                    self.trace_compound_name(indent, &tag, &printed);
                }
                Ok(value)
            }
            SymbolRead::Environment => match chunk {
                Some(chunk) => self.load_environment(code, chunk, id, at),
                None => self.environment_symbol(code, id),
            },
        }
    }

    /// An environment symbol's value.
    fn environment_symbol(&mut self, code: &Code<'_>, id: SymbolId) -> Result<ObjRef, Failure> {
        let name = code.symbols.name(id);
        match constant_environment_symbol(name) {
            Some(value) => Ok(value),
            None => self.dot_variable(name.as_bytes()),
        }
    }

    /// [`Interp::environment_symbol`] for a compiled read, whose class
    /// answer the memo at `chunk`'s site `at` keeps: see
    /// [`Interp::dot_variable_memoized`]. Out of line, so the op loop pays
    /// one call for it as it did for [`Interp::read_symbol`].
    #[inline(never)]
    pub(crate) fn load_environment(
        &mut self,
        code: &Code<'_>,
        chunk: &crate::ir::Chunk,
        id: SymbolId,
        at: Option<usize>,
    ) -> Result<ObjRef, Failure> {
        let Some(memo) = at.and_then(|site| chunk.environment_site(site)) else {
            return self.environment_symbol(code, id);
        };
        let name = code.symbols.name(id);
        match constant_environment_symbol(name) {
            Some(value) => Ok(value),
            None => self.dot_variable_memoized(name.as_bytes(), memo),
        }
    }

    /// The `>E>` line one environment symbol's read owes.
    pub(crate) fn echo_environment_symbol(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        value: ObjRef,
    ) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let tag = code.symbols.name(id).as_bytes().to_vec();
        let text = self.traced_string_value_text(value)?;
        self.trace_dotvar(indent, &tag, &text);
        Ok(())
    }

    /// The `>V>` line one bare-symbol read owes, or `>E>` for an environment
    /// symbol.
    #[inline(always)]
    pub(crate) fn echo_symbol_read(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        value: ObjRef,
    ) -> Result<(), Failure> {
        if !self.tracing_intermediates() {
            return Ok(());
        }
        self.echo_symbol_read_line(code, id, value)
    }

    /// The name-building and the lines, out of line behind
    /// [`Interp::echo_symbol_read`]'s gate. An environment symbol, whose
    /// spelling starts with its period, echoes `>E>` instead.
    #[inline(never)]
    fn echo_symbol_read_line(
        &mut self,
        code: &Code<'_>,
        id: SymbolId,
        value: ObjRef,
    ) -> Result<(), Failure> {
        if code.symbols.name(id).starts_with('.') {
            return self.echo_environment_symbol(code, id, value);
        }
        let indent = self.activity.clause_state.current_value_indent;
        let tag = code.symbols.name(id).as_bytes().to_vec();
        let text = self.traced_string_value_text(value)?;
        self.trace_variable(indent, &tag, &text, value);
        Ok(())
    }

    /// The class `namespace:name` names, from the running program's
    /// namespaces, for [`crate::ir::Op::ClassAt`].
    pub(crate) fn resolve_class_at(
        &mut self,
        code: &Code<'_>,
        namespace: SymbolId,
        name: SymbolId,
    ) -> Result<ObjRef, Failure> {
        let namespace = code.symbols.name(namespace).as_bytes().to_vec();
        let name = code.symbols.name(name).as_bytes().to_vec();
        let package = self.running_program().ok_or_else(Loud::missing_body)?;
        self.namespace_class(package, &namespace, &name)
    }

    /// `op value` for the prefix operators `+`, `-` and `\`.
    pub(crate) fn apply_prefix(&mut self, op: PrefixOp, value: ObjRef) -> Result<ObjRef, Failure> {
        // **An integer operand within DIGITS stays on the tagged integers**,
        // as `0 + a` does through [`Interp::arith_small_int`]: `+a` is `0 + a`
        // and `-a` is `0 - a`, the operand needs no rounding so there is no
        // lost-digits check to make, and the answer is the one the general
        // path below renders. `\` of a truth value is as settled. Anything else
        // -- a value spelled with blanks, a sign, an exponent or more digits
        // than DIGITS -- falls through.
        if let Some(result) = quick_prefix(op, value, self.numeric_settings().digits()) {
            return Ok(result);
        }
        let result = self.apply_prefix_body(op, value);
        // Blamed on any failure, the same reason `Interp::arith_general`
        // gives: measured, `s. = 'abc'; say \s.` is 34.901 with the frame,
        // even though `\` never converts its operand to a number at all --
        // the frame belongs to the forwarded activation, not to which of
        // its checks raised.
        if result.is_err() {
            self.blame_forwarded_operator(op.spelling().as_bytes(), value);
        }
        self.serve_posted_halt();
        result
    }

    /// [`Interp::apply_prefix`]'s own computation, wrapped by it for the
    /// reason [`Interp::arith_general_body`] is.
    fn apply_prefix_body(&mut self, op: PrefixOp, value: ObjRef) -> Result<ObjRef, Failure> {
        let result = match op {
            PrefixOp::Plus | PrefixOp::Minus => {
                let number = match self.arith_left_operand(op.spelling(), value)? {
                    ArithOperand::Number(number) => number,
                    ArithOperand::Send(target) => {
                        return self.send_operator(op.spelling(), target, &[]);
                    }
                };
                self.lostdigits_check(&number, value)?;
                let digits = self.numeric_settings().digits();
                let form = self.numeric_settings().form();
                let result = if op == PrefixOp::Plus {
                    Number::zero().add(&number, digits)
                } else {
                    Number::zero().sub(&number, digits)
                }
                .map_err(Raised::from)?;
                self.number(result, saturate_digits(digits), form)
            }
            PrefixOp::Not => {
                // `\.array` is 97.1, the same message send the dyadic operators
                // make, and it is asked ahead of the truth test for the reason
                // [`Interp::logical_values_body`] states.
                if let Some(target) = self.operator_message_receiver(value) {
                    return self.send_operator(op.spelling(), target, &[]);
                }
                if let Some(kind) = self.operator_operand_gap(value) {
                    return Err(Loud::operator_operand(op.spelling(), kind).into());
                }
                let holds = self.operand_truth(value, Raised::not_logical)?;
                logical(!holds)
            }
        };
        Ok(result)
    }

    /// `left op right` on the small-integer path, or `None` when the general
    /// path must run instead. Inlined into the driver's arithmetic arm, which
    /// is what keeps that arm's common case free of a call.
    #[inline(always)]
    pub(crate) fn arith_small_int(
        &self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Option<ObjRef> {
        let digits = self.numeric_settings().digits();
        // **The tagged pair is tested first and on its own**, exactly as it
        // was before the spelled operand was admitted. Reading a spelled one
        // costs a scan of its bytes, and a clause whose operands are both
        // already tagged must not pay for a widening it cannot use.
        match (left_value.decode(), right_value.decode()) {
            (Decoded::SmallInt(left_int), Decoded::SmallInt(right_int)) => {
                small_int_arith(op, left_int, right_int, digits)
            }
            _ => spelled_int_arith(op, left_value, right_value, digits),
        }
    }

    /// `left op right` through `correxxt-num`, the path every operand shape
    /// reaches and the one [`Interp::arith_small_int`] falls through to.
    pub(crate) fn arith_general(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        let result = self.arith_general_body(op, left_value, right_value);
        // **Blamed on any failure past this point, not only the left operand's
        // own conversion.** The forwarded native method runs to completion or
        // fails; whichever of its own steps raises -- the base's conversion,
        // the argument's, or the arithmetic itself -- is still inside that one
        // activation, each of them past `arith_left_operand`'s own return. So
        // `s. = 1; say s. / 0` is 42.3 with the frame, `s. = 1; say s. **
        // 999999999999` is 26.8 with the frame (the base converts fine; the
        // *exponent* fails), and `s. = 1; say s. + .array` is 41.1 with the
        // frame even though it is the *right* operand's own conversion that
        // fails. The receiver test is `blame_forwarded_operator`'s own, so this
        // site gates on failure alone and hands it every failing path here,
        // leaving a non-stem receiver for that predicate to discard.
        if result.is_err() {
            self.blame_forwarded_operator(op.spelling().as_bytes(), left_value);
        }
        result
    }

    /// [`Interp::arith_general`]'s own computation, wrapped by it so every
    /// failing path -- not only [`Interp::arith_left_operand`]'s -- is
    /// blamed once, in the one place that already knows the receiver.
    fn arith_general_body(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        let digits = self.numeric_settings().digits();
        let form = self.numeric_settings().form();

        // **An addition, subtraction, multiplication, `%` or `//` of two
        // short numbers on their scaled mantissas**, where `Scaled` answers
        // exactly what the `Number` operation would. Neither operand can be
        // an operator receiver or fail to convert (a plain string or number
        // is all `scaled_operand` reads). One that `+`, `-` or `*` accepts is
        // no longer than DIGITS, so LOSTDIGITS has nothing to say; `%` and
        // `//` accept one digit more and are not taken while LOSTDIGITS is
        // trapped. The answer is made into a value exactly as the general
        // path makes its own.
        if !matches!(op, Operator::Divide | Operator::Power)
            && let Some(answer) = self.scaled_arith(op, left_value, right_value, digits)
        {
            return Ok(match crate::value::scaled_handle(answer, digits) {
                Some(handle) => handle,
                None => self.number(answer.to_number(), saturate_digits(digits), form),
            });
        }

        let left_number = match self.arith_left_operand(op.spelling(), left_value)? {
            ArithOperand::Number(number) => number,
            ArithOperand::Send(target) => {
                return self.send_operator(op.spelling(), target, &[Some(right_value)]);
            }
        };

        // The argument of the operator method the receiver answers, converted
        // after the receiver itself is accepted -- `apply_binary`'s own doc has
        // the details, and the arithmetic reports the **original argument**
        // rather than the conversion when the converted string is not numeric:
        // `'2' + .K` with a class-side `makeString` returning `'xx'` is 41.1
        // with `The K class` as its item.
        let converted = self.number_string_value(right_value)?;

        let result = if op == Operator::Power {
            let exponent = match self.to_number(converted) {
                Ok(number) => number,
                Err(NotNumeric) => {
                    return Err(
                        self.rendered_failure(right_value, Raised::power_exponent_not_whole)
                    );
                }
            };
            // The base alone: measured, `1.23456789 ** 1` at DIGITS 3 is
            // 98.972 on the base and `2 ** 1234` is 26.8 on the *exponent*'s
            // own whole-number conversion, which runs first and never
            // reaches LOSTDIGITS.
            self.lostdigits_check(&left_number, left_value)?;
            match left_number.pow(&exponent, digits) {
                // The exponent as the program wrote it, not the number
                // parsed from it.
                Err(ArithError::PowerExponentNotWhole { .. }) => {
                    return Err(
                        self.rendered_failure(right_value, Raised::power_exponent_not_whole)
                    );
                }
                // Both operands as the program wrote them, not the numbers
                // parsed from them.
                Err(ArithError::PowerOverflow { .. }) => {
                    let base = self.error_name_text(left_value)?;
                    let exponent = self.error_name_text(right_value)?;
                    return Err(Raised::power_overflow(&base, &exponent).into());
                }
                other => other,
            }
        } else {
            let right_number = match self.to_number(converted) {
                Ok(number) => number,
                Err(NotNumeric) => {
                    return Err(self.rendered_failure(right_value, Raised::nonnumeric));
                }
            };
            // Left first: `987654321 + 123456789` at DIGITS 3 names 987654321.
            // The right operand is named by its string value.
            self.lostdigits_check2(&left_number, left_value, &right_number, converted)?;
            match op {
                Operator::Plus => left_number.add(&right_number, digits),
                Operator::Subtract => left_number.sub(&right_number, digits),
                Operator::Multiply => left_number.mul(&right_number, digits),
                Operator::Divide => left_number.div(&right_number, digits, DivOp::Divide),
                Operator::IntDiv => left_number.div(&right_number, digits, DivOp::IntegerDivide),
                Operator::Remainder => left_number.div(&right_number, digits, DivOp::Remainder),
                _ => unreachable!("only the seven arithmetic operators are dispatched here"),
            }
        }
        .map_err(Raised::from)?;

        let answer = self.number(result, saturate_digits(digits), form);
        // A long operand takes as long to free as it took to read, so a halt
        // posted meanwhile is served once it is freed and not at the next
        // clause's first check (`r[conc.halt.signal.work]`).
        drop(left_number);
        self.serve_posted_halt();
        Ok(answer)
    }

    /// [`Interp::arith_general_body`]'s `+`, `-`, `*`, `%` or `//` on two short
    /// numbers, as [`Scaled`] answers it, or `None` where it is not that
    /// exact short case.
    #[inline(never)]
    fn scaled_arith(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
        digits: u64,
    ) -> Option<Scaled> {
        let left = self.scaled_operand(left_value)?;
        let right = self.scaled_operand(right_value)?;
        match op {
            Operator::Plus => left.add(right, digits),
            Operator::Subtract => left.add(right.negated(), digits),
            Operator::Multiply => left.mul(right, digits),
            _ if self.lostdigits_armed => None,
            _ => left.div_integer(right, digits, op == Operator::Remainder),
        }
    }

    /// Converts an arithmetic operand to a `Number`, or 41.1 with the
    /// operand's own rendered text as the substitution -- measured, `say
    /// 'abc' + 1` carries `abc`, the operand as it renders, not upcased or
    /// otherwise transformed.
    pub(crate) fn arith_operand(&mut self, value: ObjRef) -> Result<Number, Failure> {
        match self.to_number(value) {
            Ok(number) => Ok(number),
            Err(NotNumeric) => Err(self.rendered_failure(value, Raised::nonnumeric)),
        }
    }

    /// [`Interp::arith_operand`] for the operand the operator is *sent to*.
    fn arith_left_operand(&mut self, op: &str, value: ObjRef) -> Result<ArithOperand, Failure> {
        match self.operand_number(value) {
            Ok(number) => Ok(ArithOperand::Number(number)),
            Err(NotNumeric) => {
                if let Some(target) = self.operator_message_receiver(value) {
                    return Ok(ArithOperand::Send(target));
                }
                if let Some(kind) = self.operator_operand_gap(value) {
                    return Err(Loud::operator_operand(op, kind).into());
                }
                Err(self.rendered_failure(value, Raised::nonnumeric))
            }
        }
    }

    /// Renders the operator-forwarded native-method frame for `op` when
    /// `value` is a stem or a variable reference whose forward reaches a
    /// method that actually runs -- a no-op otherwise.
    pub(crate) fn blame_forwarded_operator(&mut self, op: &[u8], value: ObjRef) {
        if !self.is_forwarding_receiver(value) {
            return;
        }
        let scope = self.string_class();
        let scope_id = self.classes().id_string(scope).to_vec();
        self.blame_native_method(op, &scope_id, value, &[]);
    }

    /// Whether `value` is a stem or a variable reference whose forwarded
    /// operator would actually reach a native method to run: true for an
    /// unset stem (its own name is a `String`), an unset referenced variable
    /// (its name), and one whose value is itself `String`/`Number`-valued;
    /// false for `.nil` and for anything [`Interp::operator_operand_gap`]
    /// already named.
    fn is_forwarding_receiver(&self, value: ObjRef) -> bool {
        let Decoded::Heap { .. } = value.decode() else {
            return false;
        };
        match self.heap.get(value).map(|object| &object.body) {
            Some(Body::Stem { default: None, .. }) => true,
            Some(Body::Stem {
                default: Some(default),
                ..
            }) => self.stem_default_is_string_or_number(*default),
            Some(Body::VarRef(_)) => self.is_forwarding_reference(value),
            _ => false,
        }
    }

    /// [`Interp::is_forwarding_receiver`] of the reference `value`: measured,
    /// `t = >s; say t + 0` with `s = 'abc'` is 41.1 under a built-in method line
    /// for + with scope String, as `s~'+'(0)` is.
    #[cold]
    #[inline(never)]
    fn is_forwarding_reference(&self, value: ObjRef) -> bool {
        match self.chain_end(value) {
            Referent::Value(referenced) => self.stem_default_is_string_or_number(referenced),
            Referent::Unset(_) => true,
            Referent::Cycle => false,
        }
    }

    /// Whether `value` is `String`/`Number`-valued, chasing a nested stem's own
    /// default the way [`Interp::to_number`] and
    /// [`Interp::operator_operand_gap`] both do. `.nil` and a class object
    /// answer no arithmetic operator, so a forward landing on either never
    /// reaches a method to raise from.
    fn stem_default_is_string_or_number(&self, value: ObjRef) -> bool {
        match value.decode() {
            Decoded::Nil => false,
            Decoded::SmallInt(_) | Decoded::Text(_) => true,
            Decoded::Heap { .. } => match self.heap.get(value).map(|object| &object.body) {
                Some(Body::Class { .. }) => false,
                Some(Body::Text { .. }) | Some(Body::Num { .. }) => true,
                Some(Body::Stem { default: None, .. }) => true,
                Some(Body::Stem {
                    default: Some(default),
                    ..
                }) => self.stem_default_is_string_or_number(*default),
                _ => false,
            },
        }
    }

    /// A concatenation whose left operand is a reference or a stem whose
    /// value is an object: its own concatenation method joins its string
    /// value, the referenced value's or the default's `request('STRING')`
    /// (rexxref fundclasses.xml, the Object concatenation methods;
    /// utilityclasses.xml, VariableReference `request`; collclasses.xml, Stem
    /// `request`), rather than the operator being sent on to that value.
    #[cold]
    #[inline(never)]
    fn concat_reference(
        &mut self,
        op: Operator,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        let left = self.required_string_value(left)?;
        let right = self.required_string_value(right)?;
        let separator = (op == Operator::Blank).then_some(b' ');
        self.concat_values(left, right, separator)
    }

    /// The shared body of `||`/`Abuttal` (no separator) and `Blank` (one
    /// space).
    fn concat_values(
        &mut self,
        left_value: ObjRef,
        right_value: ObjRef,
        separator: Option<u8>,
    ) -> Result<ObjRef, Failure> {
        // **Nearly every operand is a string or a whole number**, whose bytes
        // `plain_bytes` reaches with one look, and the join is written
        // straight into the handle or into the new string's body. Any other
        // value is rendered first.
        let (mut left_slot, mut right_slot) = (PieceSlot::new(), PieceSlot::new());
        if let (Some(left), Some(right)) = (
            self.plain_bytes(left_value, &mut left_slot),
            self.plain_bytes(right_value, &mut right_slot),
        ) {
            let total = left.len() + usize::from(separator.is_some()) + right.len();
            let joined = if total <= INLINE_TEXT {
                let mut buffer = [0u8; INLINE_TEXT];
                buffer[..left.len()].copy_from_slice(left);
                let mut at = left.len();
                if let Some(byte) = separator {
                    buffer[at] = byte;
                    at += 1;
                }
                buffer[at..total].copy_from_slice(right);
                ObjRef::inline_text(&buffer[..total]).expect("a join no longer than the handle")
            } else if left.len() >= SHARED_MIN
                && let Some(left) = self.long_text(left_value)
            {
                let appended = left.appended(separator, right);
                self.appended_text(appended)?
            } else {
                // Handed to `text_bytes` as `Bytes::joined` built it, which
                // is that function's own condition for a body built in its
                // slot rather than copied there.
                let Some(bytes) = Bytes::joined(left, separator, right) else {
                    return Err(Raised::system_resources().into());
                };
                let joined = self.text_bytes(bytes);
                self.charge_text(total);
                self.serve_posted_halt();
                joined
            };
            self.fresh_concat = joined;
            return Ok(joined);
        }
        // Any other operand is rendered, and both operands' bytes are read
        // through shared borrows, which can be live at once.
        let left_rendered = self.render(left_value);
        let right_rendered = self.render(right_value);
        let left_bytes = left_rendered.text(self);
        let right_bytes = right_rendered.text(self);
        // **A join that fits the object's own inline bytes is built on the
        // stack and never touches the lent buffer at all.** `text_built` ends
        // such a join by copying it into the value and handing the buffer
        // straight back, so everything the `Vec` did for it -- the take, the
        // reservation, the length bookkeeping, the return -- was setup for a
        // container the result does not end up in. The bound is the one
        // `text_built` branches on, so this arm and its own are the same
        // arm -- what differs is that the buffer is never taken.
        let total = left_bytes.len() + usize::from(separator.is_some()) + right_bytes.len();
        if let Some(left) = self.long_text(left_value) {
            let appended = left.appended(separator, right_bytes);
            let joined = self.appended_text(appended)?;
            self.fresh_concat = joined;
            return Ok(joined);
        }
        if total <= INLINE_BYTES {
            let mut buffer = [0u8; INLINE_BYTES];
            let (head, rest) = buffer.split_at_mut(left_bytes.len());
            head.copy_from_slice(left_bytes);
            let rest = match separator {
                Some(byte) => {
                    let (slot, rest) = rest.split_at_mut(1);
                    slot[0] = byte;
                    rest
                }
                None => rest,
            };
            rest[..right_bytes.len()].copy_from_slice(right_bytes);
            let joined = self.text(&buffer[..total]);
            self.fresh_concat = joined;
            return Ok(joined);
        }
        // **Built in the lent buffer and finished with `text_built`**, which
        // is what makes the one remaining allocation conditional rather than
        // certain. Only a result too long to live inline reaches here, and it
        // keeps the buffer, which is the same trade `text_built` always makes.
        let mut bytes = self.take_result_buffer();
        if bytes.try_reserve(total).is_err() {
            return Err(Raised::system_resources().into());
        }
        bytes.extend_from_slice(left_bytes);
        if let Some(byte) = separator {
            bytes.push(byte);
        }
        bytes.extend_from_slice(right_bytes);
        let joined = self.text_built(bytes);
        self.fresh_concat = joined;
        self.serve_posted_halt();
        Ok(joined)
    }

    /// The bytes of `value` where it is a string of [`SHARED_MIN`] bytes or
    /// more, which a concatenation extends by [`Bytes::appended`], so that
    /// `s = s || x` does not copy `s` each time.
    #[inline]
    fn long_text(&self, value: ObjRef) -> Option<&Bytes> {
        match self.heap.get(value).map(|object| &object.body) {
            Some(Body::Text { bytes, .. }) if bytes.len() >= SHARED_MIN => Some(bytes),
            _ => None,
        }
    }

    /// The value of what [`Bytes::appended`] answered, charged for the storage
    /// it added.
    #[inline(never)]
    fn appended_text(&mut self, appended: Option<(Bytes, usize)>) -> Result<ObjRef, Failure> {
        let Some((bytes, held)) = appended else {
            return Err(Raised::system_resources().into());
        };
        // The allocation may collect, which counts the storage of every live
        // string. Storage that `left` shares is counted there already, and a
        // buffer of the new string's own is not yet.
        let shared = held < bytes.len();
        if shared {
            self.charge_text_storage(held);
        }
        let joined = self.text_bytes(bytes);
        if !shared {
            self.charge_text_storage(held);
        }
        self.serve_posted_halt();
        Ok(joined)
    }

    /// `left op right` for a concatenation op whose left operand is the
    /// string the previous concatenation of the same chain built: `right` is
    /// appended to `left` itself, which is answered. The caller has checked
    /// that `left` is [`Interp::fresh_concat`], which is what makes it a
    /// string nothing else holds -- so the append is the concatenation's own
    /// answer, and the copy of `left` it saves is invisible. Anything other
    /// than a plain text body takes [`Interp::apply_binary`] instead.
    pub(crate) fn concat_onto(
        &mut self,
        op: Operator,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        debug_assert!(
            is_concatenation(op),
            "concat_onto is for the concatenation operators"
        );
        debug_assert_eq!(
            left, self.fresh_concat,
            "concat_onto on a string not just built"
        );
        if !matches!(
            self.heap
                .get(left)
                .map(|object| (&object.body, object.behaviour)),
            Some((Body::Text { .. }, correxxt_core::BehaviourId::STRING))
        ) {
            return self.apply_binary(op, left, right);
        }
        // `apply_binary`'s own sequence for a string receiver: the right
        // operand through the required-string protocol, then the join.
        let right = self.required_string_value(right)?;
        // An operand whose bytes live in its handle is appended from a local
        // copy; one in the heap goes through the lent buffer, because its
        // bytes cannot be borrowed while the string they join is written.
        let mut slot = PieceSlot::new();
        let mut held = [0u8; 1 + TEXT_SCRATCH];
        let mut piece = None;
        let joined: &[u8] = if let Some(right) = slot.handle_bytes(right) {
            let start = usize::from(op != Operator::Blank);
            held[0] = b' ';
            held[1..=right.len()].copy_from_slice(right);
            &held[start..=right.len()]
        } else {
            let mut buffer = self.take_result_buffer();
            if op == Operator::Blank {
                buffer.push(b' ');
            }
            let mut heap_slot = PieceSlot::new();
            match self.plain_bytes(right, &mut heap_slot) {
                Some(bytes) => buffer.extend_from_slice(bytes),
                None => {
                    let rendered = self.render(right);
                    buffer.extend_from_slice(rendered.text(self));
                }
            }
            piece.insert(buffer)
        };
        let Some(object) = self.heap.get_mut(left) else {
            unreachable!("a register roots the string a chain is building");
        };
        let Body::Text { bytes, num } = &mut object.body else {
            unreachable!("checked to be a text body above");
        };
        let grown = bytes.try_extend_from_slice(joined);
        *num = None;
        self.heap.written(left);
        if let Some(buffer) = piece {
            self.give_result_buffer(buffer);
            if grown.is_some() {
                self.serve_posted_halt();
            }
        }
        let Some((held, released)) = grown else {
            return Err(Raised::system_resources().into());
        };
        self.charge_growth(held);
        self.heap.release_body_bytes(released);
        // Set again: evaluating the right operand may have built strings of
        // its own.
        self.fresh_concat = left;
        Ok(left)
    }

    /// The comparison operators (numeric-or-string `= \= <> >< > < >= <= \> \<`, and strict
    /// `== \== >> << >>= <<= \>> \<<`), all through `correxxt-num`'s
    /// `compare_numbers` and `compare_strings` -- **no comparison rule is
    /// written here**, per the plan's own instruction and this crate's
    /// standing rule against a second copy of logic `correxxt-num` already owns
    /// (the same rule `compare.rs`'s own module doc states for its entry
    /// points). Those two are `compare_decoded`'s own arms, called directly
    /// because this function has already decided which arm applies: each
    /// arm's own doc comment says so, and says what a caller buys by
    /// choosing.
    fn compare_values(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        let result = self.compare_values_body(op, left_value, right_value);
        // Blamed on any failure, the same reason `Interp::arith_general`
        // gives -- and comparison does have one, corrected from this task's
        // own earlier premise: `compare_numbers` converts both operands to
        // a `Number` and can overflow when both are numeric, exactly as an
        // arithmetic operator's operands can. Measured: `numeric digits 1;
        // s. = '9.9E999999999'; say s. > 1` is rc 214 with the frame; the
        // same overflow with `1 > s.` (the receiver `1`, not a stem) is the
        // identical rc 214 with no frame, because `is_forwarding_receiver`
        // answers `false` for the plain-number receiver regardless of which
        // operand overflowed. Strict `==`/`>>` and the non-numeric fallback
        // (`compare_strings`) never reach `compare_numbers` at all, so they
        // stay rc 0 and frameless, unaffected by this wrapping.
        if result.is_err() {
            self.blame_forwarded_operator(op.spelling().as_bytes(), left_value);
        }
        result
    }

    /// [`Interp::compare_values`]'s own computation, wrapped by it for the
    /// reason [`Interp::arith_general_body`] is.
    fn compare_values_body(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        // Every `&mut` read this comparison needs happens first -- the two
        // parses, and the two settings -- so that the byte reads below can be
        // shared borrows taken together. `to_number` hands back an owned
        // `Number`, so nothing here outlives its own statement, and the
        // operand copies the old order forced are gone.
        let digits = self.numeric_settings().digits();
        let fuzz = self.numeric_settings().fuzz();
        // **Two tagged small integers answer this comparison themselves**,
        // where the general path renders both operands to text first --
        // measured with `heaptrack` on `samples/rexxcps.rex`, that rendering
        // was the largest single allocation width in the interpreter, at
        // 4,220,217 allocations of nineteen bytes on a 400,000-clause run
        // (`SMALL_INT_MAX` has nineteen digits, which is what pre-sizes them).
        if fuzz == 0
            && let Some(holds) = small_int_compare(op, left_value, right_value, digits)
        {
            return Ok(logical(holds));
        }
        let strict = is_strict_compare(op);
        // **Operands in their handles, compared without a `Number` built**:
        // two numbers that align within DIGITS compare exactly on their
        // scaled mantissas, and two texts at least one of which is not a
        // number take the string rule on the bytes the handles hold. Neither
        // has an operator gap to report, and an operand that aligns within
        // DIGITS loses no digits, so nothing below would raise.
        if !strict && fuzz == 0 {
            match (
                self.quick_operand(left_value),
                self.quick_operand(right_value),
            ) {
                (QuickOperand::Scaled(left, _), QuickOperand::Scaled(right, _)) => {
                    if let Some(holds) = left.compare(right, digits, compare_op(op)) {
                        return Ok(logical(holds));
                    }
                }
                (
                    QuickOperand::NotNumber(left) | QuickOperand::Scaled(_, Some(left)),
                    QuickOperand::NotNumber(right),
                )
                | (QuickOperand::NotNumber(left), QuickOperand::Scaled(_, Some(right))) => {
                    return Ok(logical(correxxt_num::compare_strings(
                        &left,
                        &right,
                        compare_op(op),
                    )));
                }
                _ => {}
            }
        }
        // **The `Result` is kept rather than turned into an `Option`.** A
        // `Number` is forty bytes and `Result::ok` moves one, so the two calls
        // here moved eighty bytes for nothing: every read below is `is_ok`,
        // `is_err` or a borrow out of the `Ok` arm, and none of them needs an
        // `Option`. Measured on `samples/rexxcps.rex`, -0.531% of its retired
        // instructions and -0.60% of its cycles over six alternating runs --
        // the first pair of runs read -5%, which was the cold start and not
        // this.
        let left_number = if strict {
            Err(NotNumeric)
        } else {
            self.to_number(left_value)
        };
        // **Behind the fast path above, because a comparison of renderings
        // never fails and so offers nothing to ride.** Comparing an object
        // against the very text it renders as answers `0` and not `1`; see
        // `Loud::operator_operand`.
        debug_assert!(
            left_number.is_err()
                || unshared!(self, self.operator_operand_gap(left_value)).is_none(),
            "a left operand that parsed as a number reported an operator gap"
        );
        if left_number.is_err()
            && let Some(kind) = self.operator_operand_gap(left_value)
        {
            return Err(Loud::operator_operand(op.spelling(), kind).into());
        }
        let right_number = if strict {
            Err(NotNumeric)
        } else {
            self.to_number(right_value)
        };

        // **Both operands parsed means the bytes have no reader**, so they are
        // not produced. `compare_decoded`'s own `(Some, Some)` arm is
        // `compare_numbers` and nothing else, and it is handed the same two
        // values this would have passed it -- so this is where the rendering
        // happens rather than what the comparison answers. What it skips is
        // `render` plus `text` on both sides, whose result reaches only the
        // string fallback below.
        if let (Ok(left), Ok(right)) = (&left_number, &right_number) {
            // The **numeric** arm only: `1.23456789 = 'abc'` at DIGITS 3 is rc
            // 0, because a comparison that falls through to the string rule
            // converts no operand at all. A strict operator never reaches here
            // either.
            self.lostdigits_check_compare(left, left_value, right, right_value, fuzz)?;
            let holds = correxxt_num::compare_numbers(left, right, digits, fuzz, compare_op(op))
                .map_err(Raised::from)?;
            // Freed before the halt is served, as in `arith_general_body`.
            drop((left_number, right_number));
            self.serve_posted_halt();
            return Ok(logical(holds));
        }
        // Either operand failed to parse, or the operator is strict and neither
        // was parsed at all. Both routes compare the operands' own text, which
        // is what these two renderings are for.
        let left_rendered = self.render(left_value);
        let right_rendered = self.render(right_value);
        let left_bytes = left_rendered.text(self);
        let right_bytes = right_rendered.text(self);
        // The claim the line below rests on, checked rather than argued: an
        // operand `to_number` refused is one whose own rendering does not
        // parse either, so the arm `compare_decoded` would have reached after
        // reparsing is the arm taken here. A strict operator is exempt because
        // it consults no `Number` at all.
        debug_assert!(
            strict || left_number.is_ok() || Number::parse_bytes(left_bytes).is_none(),
            "a left operand to_number refused parses from its own rendering"
        );
        debug_assert!(
            strict || right_number.is_ok() || Number::parse_bytes(right_bytes).is_none(),
            "a right operand to_number refused parses from its own rendering"
        );
        let holds = correxxt_num::compare_strings(left_bytes, right_bytes, compare_op(op));
        self.serve_posted_halt();
        Ok(logical(holds))
    }

    /// `&`/`|`/`&&`. **Both operands are always evaluated and checked,
    /// never short-circuited**, and the left is checked before the right
    /// when both are bad -- measured: `say (0 & 'x')` and `say (1 | 'x')`
    /// both raise 34.901 on `"x"` even though the result is already
    /// decided by the first operand alone, and `say ('y' & 'x')` (both
    /// bad) reports `"y"`, the left operand's own text, not `"x"`. The
    /// opposite rule from `NodeKind::Logical`'s comma list, below, which
    /// does short-circuit -- both are implemented exactly as measured rather
    /// than made to agree with each other. The evaluation half of that rule
    /// belongs to whoever calls this: the check half is here, and it checks
    /// the operand it was handed second even when the first already decided
    /// the answer.
    fn logical_values(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        let result = self.logical_values_body(op, left_value, right_value);
        // Blamed on any failure, the same reason `Interp::arith_general`
        // gives: measured, `s. = 1; say s. & 'x'` is 34.901 with the frame
        // even though it is the *right* operand's own text that fails the
        // logical check.
        if result.is_err() {
            self.blame_forwarded_operator(op.spelling().as_bytes(), left_value);
        }
        result
    }

    /// [`Interp::logical_values`]'s own computation, wrapped by it for the
    /// reason [`Interp::arith_general_body`] is.
    fn logical_values_body(
        &mut self,
        op: Operator,
        left_value: ObjRef,
        right_value: ObjRef,
    ) -> Result<ObjRef, Failure> {
        // **Ahead of the truth test, not behind it.** `&`/`|`/`&&` are sent to
        // the left operand as a message -- `.array & 1` is 97.1 where this
        // crate's own 34.901 quotes the object's rendering -- so an operand
        // this names refuses however it renders, and a rendering that is itself
        // `0` or `1` is not an answer: `o & 1` for an instance named `'1'` is
        // `97.1`, naming the object `1` and the message `&`.
        if let Some(kind) = self.operator_operand_gap(left_value) {
            return Err(Loud::operator_operand(op.spelling(), kind).into());
        }
        // The left operand is the receiver, read as a truth value; the right
        // is the argument, whose string the receiver requires.
        let left_bool = self.operand_truth(left_value, Raised::not_logical)?;
        let right_bool = self.truth(right_value, Raised::not_logical)?;

        let holds = combine(op, left_bool, right_bool).ok_or_else(|| Loud::binary_operator(op))?;

        let result = logical(holds);
        Ok(result)
    }

    /// The object an operator is **sent to as a message**, or `None` for an
    /// operand the operator converts itself.
    pub(crate) fn operator_message_receiver(&self, value: ObjRef) -> Option<ObjRef> {
        // **`.nil` is an operator receiver.** It answers `==`, `\\==`, `=`,
        // `<>` and `><` by identity and understands no other operator, so an
        // ordering or arithmetic operator against it is 97.1 -- measured,
        // `.nil < 'x'` and `.nil + 1` both raise it, with `The NIL object` as
        // the receiver item. Reaching that through the send is
        // what `Object`'s own operator methods do; converting `.nil` to its
        // string value instead makes it equal to the text `The NIL object`
        // and orderable against anything.
        if value == ObjRef::NIL {
            return Some(value);
        }
        // A small integer and an inline string leave on this line, which is
        // what keeps this off the cost of a comparison between two numbers.
        let Decoded::Heap { .. } = value.decode() else {
            return None;
        };
        match &self.heap.get(value)?.body {
            // **A class object is an operator receiver on the same terms `.nil`
            // is.** `Class` declares `=`, `==`, `\\=`, `\\==`, `<>` and `><`
            // and no other operator, so the six are `Object`'s identity test
            // and every other operator is a name the behaviour does not hold:
            // `.array = .array` is `1` and `.array = 'The Array class'` is `0`;
            // `.array > .array` and `.array + 1` both raise 97.1 with
            // `The Array class` as the receiver item.
            Body::Class { .. } => Some(value),
            Body::Instance { .. } => Some(value),
            // Neither `Array` nor a class this crate builds as a native body
            // declares an operator but `Object`'s and `Pointer`'s, so the
            // send answers by identity or 97.1.
            Body::Array { .. } | Body::Native(_) => Some(value),
            Body::Stem {
                default: Some(default),
                ..
            } => self.operator_message_receiver(*default),
            Body::VarRef(_) => self.reference_message_receiver(value),
            _ => None,
        }
    }

    /// [`Interp::operator_operand_gap`] of the reference `value`: the gap of
    /// the value its chain ends at. An unset variable reads as its own name, a
    /// string, and a cyclic reference is refused where it is converted.
    #[cold]
    #[inline(never)]
    fn reference_operand_gap(&self, value: ObjRef) -> Option<&'static str> {
        match self.chain_end(value) {
            Referent::Value(referenced) => self.operator_operand_gap(referenced),
            Referent::Unset(_) | Referent::Cycle => None,
        }
    }

    /// [`Interp::operator_message_receiver`] of the reference `value`: the
    /// receiver of the value its chain ends at, none for an unset variable,
    /// and for a cyclic reference the reference, which `apply_binary`
    /// refuses.
    #[cold]
    #[inline(never)]
    fn reference_message_receiver(&self, value: ObjRef) -> Option<ObjRef> {
        match self.chain_end(value) {
            Referent::Value(referenced) => self.operator_message_receiver(referenced),
            Referent::Unset(_) => None,
            Referent::Cycle => Some(value),
        }
    }

    /// Sends an operator to its left operand as a message, for a receiver
    /// [`Interp::operator_message_receiver`] named.
    fn send_operator(
        &mut self,
        spelling: &str,
        receiver: ObjRef,
        args: &[Option<ObjRef>],
    ) -> Result<ObjRef, Failure> {
        let caller = self.caller();
        let name = spelling.as_bytes();
        match pinned!(
            self,
            crate::pinning::PinKind::Operator,
            self.send_message(receiver, name, None, args, caller)
        )? {
            Some(result) => Ok(result),
            None => Err(Raised::no_result(name).into()),
        }
    }

    /// The noun for an operand no operator here can take, or `None` for one
    /// every operator can.
    pub(crate) fn operator_operand_gap(&self, value: ObjRef) -> Option<&'static str> {
        // A small integer, an inline string and `.nil` all leave on this
        // line: only a heap-tagged handle can be either shape.
        let Decoded::Heap { .. } = value.decode() else {
            return None;
        };
        match &self.heap.get(value)?.body {
            Body::Class { .. } => Some("a class object"),
            Body::Native(_) => Some("one of the interpreter's own objects"),
            // An array *does* have a string value -- `Array~makeString` joins
            // its items -- so concatenation, which never asks here, is
            // unaffected. An operator that does ask never gets that string
            // value: `.Array` defines no arithmetic or logical method, so `a =
            // (1,); say a + 1` is 97.1; and where a comparison finds one it is
            // `Object`'s own identity test, so `say (a = 1)` is `0` at rc 0
            // rather than a comparison of `1` against `1`.
            Body::Array { .. } => Some("an array"),
            // The operator is sent as a message here too, and it is the send
            // that fails: `o + 1` on an instance is `97.1`, naming the object `a K` and
            // the message `+`, and the same after `o~objectName =
            // '123'` -- the rendering being numeric does not make it a
            // conversion.
            Body::Instance { .. } => Some("an instance of a user class"),
            // **The redirect every conversion here takes, taken here too.** A
            // stem with a default answers *as* that default -- `to_text` and
            // `to_number` both chase it -- so a check that stopped at the stem
            // handle would let `a. = .array; say (a. == 'The Array class')`
            // answer 1 where 0 is right, which is this gap's original shape
            // reached through one assignment. A compound read (`a.zz`) yields
            // the class handle itself and needs no redirect, which is what says
            // the hole was the indirection rather than the operator arm.
            Body::Stem {
                default: Some(default),
                ..
            } => self.operator_operand_gap(*default),
            // The redirect one arm up, for the same reason: every operator
            // reaches the referenced value through `UNKNOWN`, so it is that
            // value the message is sent to. For example, `zz = .array~new(2);
            // say (>zz) + 1` is `97.1` naming the array and the message `+`
            // -- the array's own answer, substituting the array
            // rather than the reference.
            Body::VarRef(_) => self.reference_operand_gap(value),
            _ => None,
        }
    }

    /// `left op right` for every binary operator whose two operands are just
    /// values by the time it runs -- concatenation, comparison and logical.
    /// [`Interp::apply_binary`] for an operator site `text` says compares
    /// as strings ([`compares_as_text`]): two plain strings compare by the
    /// string rule at once, and anything else takes the general path.
    #[inline(always)]
    pub(crate) fn apply_binary_op(
        &mut self,
        op: Operator,
        text: bool,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        if text {
            return self.apply_text_compare(op, left, right);
        }
        // Two small integers or two truth values are neither receivers nor
        // `.nil`, stems or anything else that `apply_binary` tells apart, so
        // every op that lands here asks for them first: a loop's condition, a
        // `SAY`, a `RETURN` or an argument alike.
        let quick = if is_logical(op) {
            quick_logic(op, left, right)
        } else if compares_small_ints(op) && self.numeric_settings().fuzz() == 0 {
            small_int_compare(op, left, right, self.numeric_settings().digits()).map(logical)
        } else {
            None
        };
        if let Some(value) = quick {
            return Ok(value);
        }
        self.apply_binary(op, left, right)
    }

    /// [`Interp::apply_binary_op`]'s string-comparing site, out of line so
    /// that the driver's frame carries none of it.
    #[inline(never)]
    fn apply_text_compare(
        &mut self,
        op: Operator,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        match self.compare_plain_strings(op, left, right) {
            Some(holds) => {
                self.serve_posted_halt();
                Ok(logical(holds))
            }
            None => self.apply_binary(op, left, right),
        }
    }

    /// `left op right` by the string rule, where both are strings or numbers
    /// in their own right -- a small integer, an inline string or a heap
    /// string or number -- and `None` for any other operand, which
    /// [`Interp::apply_binary`] has to judge. For a comparison operator with
    /// an operand that is not a number this is the answer `apply_binary`
    /// gives: neither operand is an operator receiver or converts through
    /// the required-string protocol, the numeric attempt fails on the
    /// non-number, and the fallback compares the two renderings. Nothing
    /// here can raise, which is why no blame is needed.
    fn compare_plain_strings(&mut self, op: Operator, left: ObjRef, right: ObjRef) -> Option<bool> {
        if !self.plain_string(left) || !self.plain_string(right) {
            return None;
        }
        // **Against the null string, equality needs no ordering**: by the
        // string rule the other side is equal when it is all blanks, and
        // strictly when it is empty, so only its own bytes are read.
        // The handle every null string is made as, so one comparison of the
        // bits finds it; a null string with any other handle takes the
        // general route below, which answers the same.
        let null_handle = ObjRef::inline_text(b"");
        let null = |value: ObjRef| Some(value) == null_handle;
        let other = if null(right) {
            Some(left)
        } else if null(left) {
            Some(right)
        } else {
            None
        };
        if let Some(other) = other {
            let other = self.render(other);
            if let Some(holds) = correxxt_num::compare_with_null(other.text(self), compare_op(op)) {
                return Some(holds);
            }
        }
        let left = self.render(left);
        let right = self.render(right);
        Some(correxxt_num::compare_strings(
            left.text(self),
            right.text(self),
            compare_op(op),
        ))
    }

    /// Whether `value` is a string or number in its own right, which is its
    /// own string value and no operator's receiver.
    #[inline]
    pub(crate) fn plain_string(&self, value: ObjRef) -> bool {
        match value.decode() {
            Decoded::SmallInt(_) | Decoded::Text(_) => true,
            Decoded::Heap { .. } => matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Text { .. } | Body::Num { .. })
            ),
            _ => false,
        }
    }

    pub(crate) fn apply_binary(
        &mut self,
        op: Operator,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        // **`reqstr`'s dyadic-operator context is the operand on the *right*.** The section names
        // "Rexx dyadic operators when the receiving object (the object to the left of the operator)
        // is a string", and the receiver's own method is what converts its argument -- string
        // concatenation, comparison and logical operators all start by asking the right operand for
        // its string. The left operand is the receiver and is not converted at all: measured,
        // `.array + 1` is 97.1 where `1 + .array` is 41.1, and `eval.rs`'s `object_operand_tests`
        // is that half.
        if let Some(target) = self.operator_message_receiver(left) {
            if is_concatenation(op)
                && (self.as_variable_reference(left).is_some() || self.is_stem_object(left))
            {
                return self.concat_reference(op, left, right);
            }
            let answer = self.send_operator(op.spelling(), target, &[Some(right)]);
            // Whatever the method answered may be held anywhere, including a
            // string it built itself, so no chain may append to it.
            self.fresh_concat = ObjRef::NIL;
            return answer;
        }
        // **A string or number compared with `.nil` answers without reading it.** String
        // equality returns false for `.nil` before it looks at any bytes, and every other
        // comparison operator of a string or number answers `.false`
        // for it, except `\=`, `<>`, `><` and `\==`, which answer `.true`. So `'The NIL
        // object' == .nil` is `0`, `'a' < .nil` is `0` with no NOSTRING, and `'a' ||
        // .nil`, which is not a comparison, reads the string value.
        if is_comparison(op) {
            if right == ObjRef::NIL {
                return Ok(logical(is_inequality(op)));
            }
            if !is_strict_compare(op) && self.heap.is_live_stem(right) {
                return self.compare_with_stem(op, left, right);
            }
            let right = self.comparison_string_value(right)?;
            return self.compare_values(op, left, right);
        }
        // A stem on the left is converted as the required string it is, so it
        // offers NOSTRING as it does on the right (r[cond.nostring.stem]).
        if is_concatenation(op) && self.is_acyclic_stem(left) {
            return self.concat_reference(op, left, right);
        }
        let right = self.required_string_value(right)?;
        match op {
            Operator::Concatenate | Operator::Abuttal => self.concat_values(left, right, None),
            Operator::Blank => self.concat_values(left, right, Some(b' ')),
            Operator::And | Operator::Or | Operator::Xor => self.logical_values(op, left, right),
            op => Err(Loud::binary_operator(op).into()),
        }
    }

    /// A comparison that is not strict, with a stem on the right. A number on
    /// the left compares with a stem whose default is a number as numbers, and
    /// the stem offers no NOSTRING (r[expr.comparison.stem.number]); anything
    /// else compares as [`Interp::comparison_string_value`] reads the stem.
    #[cold]
    #[inline(never)]
    fn compare_with_stem(
        &mut self,
        op: Operator,
        left: ObjRef,
        right: ObjRef,
    ) -> Result<ObjRef, Failure> {
        if self.to_number(left).is_ok() {
            let read = self.number_string_value(right)?;
            if self.to_number(read).is_ok() {
                return self.compare_values(op, left, read);
            }
        }
        let right = self.comparison_string_value(right)?;
        self.compare_values(op, left, right)
    }

    /// Roots and traces one comma-list element before its truth test.
    #[inline]
    pub(crate) fn logical_list_item(
        &mut self,
        value: ObjRef,
        indent: usize,
    ) -> Result<bool, Failure> {
        self.roots.activity_mut().push_temp(value);
        let text = self.to_text(value).to_vec();
        self.trace_result(indent, &text);
        self.truth(value, Raised::logical_list_element)
    }

    pub(crate) fn stack_span(&self) -> StackSpan {
        StackSpan {
            max_depth: self.activity.max_depth,
            bytes: self
                .activity
                .stack_first
                .saturating_sub(self.activity.stack_deepest),
        }
    }
}

/// Narrows `Settings::digits()` (`u64`) to `Body::Num`'s `created_digits`
/// (`u32`) by saturating rather than rejecting or panicking.
#[inline(never)]
fn spelled_int_arith(
    op: Operator,
    left_value: ObjRef,
    right_value: ObjRef,
    digits: u64,
) -> Option<ObjRef> {
    let left_int = small_int_operand(left_value)?;
    let right_int = small_int_operand(right_value)?;
    small_int_arith(op, left_int, right_int, digits)
}

/// The integer an operand already is, whether it carries the tag or spells
/// one.
fn small_int_operand(value: ObjRef) -> Option<i64> {
    match value.decode() {
        Decoded::SmallInt(int) => Some(int),
        Decoded::Text(inline) => canonical_small_int(&inline),
        _ => None,
    }
}

/// [`small_int_arith`] of two tagged operands, or `None` for any other pair.
pub(crate) fn tagged_int_arith(
    op: Operator,
    left: ObjRef,
    right: ObjRef,
    digits: u64,
) -> Option<ObjRef> {
    match (left.decode(), right.decode()) {
        (Decoded::SmallInt(left), Decoded::SmallInt(right)) => {
            small_int_arith(op, left, right, digits)
        }
        _ => None,
    }
}

fn small_int_arith(op: Operator, left: i64, right: i64, digits: u64) -> Option<ObjRef> {
    if !within_digits(left, digits) || !within_digits(right, digits) {
        return None;
    }
    let value = match op {
        Operator::Plus => left.checked_add(right),
        Operator::Subtract => left.checked_sub(right),
        Operator::Multiply => left.checked_mul(right),
        Operator::IntDiv => left.checked_div(right),
        Operator::Remainder => left.checked_rem(right),
        Operator::Divide if left.checked_rem(right) == Some(0) => left.checked_div(right),
        Operator::Power => small_int_power(left, right),
        _ => None,
    }?;
    exact_small_int(value, digits)
}

/// `base ** exponent` in `i64`, or `None` when [`small_int_arith`] must
/// decline.
fn small_int_power(base: i64, exponent: i64) -> Option<i64> {
    base.checked_pow(u32::try_from(exponent).ok()?)
}

pub(crate) fn saturate_digits(digits: u64) -> u32 {
    u32::try_from(digits).unwrap_or(u32::MAX)
}

/// A logical value is *exactly* the one-byte string `0` or `1` -- text, not
/// numeric, no coercion (measured, `' 1 '`,
/// `'01'`, `'1.0'` and `''` are each not logical, error 34).
fn logical_value(text: &[u8]) -> Option<bool> {
    match text {
        b"0" => Some(false),
        b"1" => Some(true),
        _ => None,
    }
}

/// [`Interp::truth`]'s answer for the handles a logical value arrives in
/// without a conversion: the constants a comparison answers with, and the
/// small integers `0` and `1`. `None` for every other value, which only the
/// full judgment may decide.
#[inline(always)]
pub(crate) fn truth_without_conversion(value: ObjRef) -> Option<bool> {
    if value == LOGICAL_TRUE {
        return Some(true);
    }
    if value == LOGICAL_FALSE {
        return Some(false);
    }
    match value.decode() {
        Decoded::SmallInt(1) => Some(true),
        Decoded::SmallInt(0) => Some(false),
        _ => None,
    }
}

/// `left op right` of two truth values, or `None` where `op` isn't one of the
/// operators that [`is_logical`] names.
#[inline]
fn combine(op: Operator, left: bool, right: bool) -> Option<bool> {
    match op {
        Operator::And => Some(left && right),
        Operator::Or => Some(left || right),
        Operator::Xor => Some(left != right),
        _ => None,
    }
}

/// `left op right` for a logical operator and two operands that
/// [`truth_without_conversion`] answers for.
#[inline]
pub(crate) fn quick_logic(op: Operator, left: ObjRef, right: ObjRef) -> Option<ObjRef> {
    let (left, right) = (
        truth_without_conversion(left)?,
        truth_without_conversion(right)?,
    );
    combine(op, left, right).map(logical)
}

/// `op value` for an integer operand within DIGITS, or for `\` one that
/// [`truth_without_conversion`] answers for.
#[inline]
pub(crate) fn quick_prefix(op: PrefixOp, value: ObjRef, digits: u64) -> Option<ObjRef> {
    let dyadic = match op {
        PrefixOp::Plus => Operator::Plus,
        PrefixOp::Minus => Operator::Subtract,
        PrefixOp::Not => return truth_without_conversion(value).map(|holds| logical(!holds)),
    };
    small_int_arith(dyadic, 0, small_int_operand(value)?, digits)
}

impl Interp {
    /// Whether `value` is logically true: the one judgment every keyword,
    /// operator and method that takes a logical value makes. The value's
    /// string by the required-string protocol (a user object is sent
    /// `STRING`, an array joins its items) must be exactly `0` or `1`;
    /// anything else is `raise`'s Error 34, which is the one thing a caller
    /// chooses.
    #[inline]
    pub(crate) fn truth(
        &mut self,
        value: ObjRef,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        match truth_without_conversion(value) {
            Some(holds) => Ok(holds),
            None => self.truth_of_string_value(value, raise, true),
        }
    }

    /// [`Interp::truth`] of an operator's receiver, where a stem is read
    /// through its default without a NOSTRING of its own
    /// (r[cond.nostring.stem.number]).
    pub(crate) fn operand_truth(
        &mut self,
        value: ObjRef,
        raise: fn(&[u8]) -> Raised,
    ) -> Result<bool, Failure> {
        match truth_without_conversion(value) {
            Some(holds) => Ok(holds),
            None => self.truth_of_string_value(value, raise, false),
        }
    }

    #[inline(never)]
    fn truth_of_string_value(
        &mut self,
        value: ObjRef,
        raise: fn(&[u8]) -> Raised,
        required: bool,
    ) -> Result<bool, Failure> {
        let frame = self.roots.activity_mut().push_frame();
        self.roots.activity_mut().push_temp(value);
        let string = match required {
            true => self.required_string_value(value)?,
            false => self.number_string_value(value)?,
        };
        let text = self.to_text(string);
        let holds = match logical_value(&text) {
            Some(holds) => holds,
            None => {
                let text = text.into_owned();
                return Err(raise(&text).into());
            }
        };
        self.roots.activity_mut().pop_frame(frame);
        Ok(holds)
    }
}

/// `Operator` -> `correxxt-num`'s `CompareOp`, for the `Operator` variants
/// `apply_binary` dispatches to `compare_values`. **Several operators share one
/// `CompareOp`**: `\=`/`<>`/`><` (`BackslashEqual`/`LessThanGreaterThan`/
/// `GreaterThanLessThan`) all mean `NotEqual` (`compare.rs`'s own doc comment:
/// the interpreter's operator table repeats one method pointer for them), and
/// `\>`/`\<` with their strict siblings `\>>`/`\<<` invert their positive
/// counterpart's sense rather than getting a `CompareOp` of their own: `\>`
/// ("not greater than") is `LessEqual`, `\<` is `GreaterEqual`, `\>>` is
/// `StrictLessEqual` and `\<<` is `StrictGreaterEqual`. `\==` is **not** among
/// them -- it has `StrictNotEqual` to itself -- and `\=` is one of the
/// operators sharing `NotEqual` above. Not derived from the names alone:
/// `\>>`/`\<<` are strict-family byte comparisons, where "greater"/"less" do
/// not carry the numeric intuition their spelling suggests.
fn compare_op(op: Operator) -> CompareOp {
    use Operator::*;
    match op {
        Equal => CompareOp::Equal,
        BackslashEqual | LessThanGreaterThan | GreaterThanLessThan => CompareOp::NotEqual,
        GreaterThan => CompareOp::Greater,
        LessThan => CompareOp::Less,
        GreaterThanEqual => CompareOp::GreaterEqual,
        LessThanEqual => CompareOp::LessEqual,
        BackslashGreaterThan => CompareOp::LessEqual,
        BackslashLessThan => CompareOp::GreaterEqual,
        StrictEqual => CompareOp::StrictEqual,
        StrictBackslashEqual => CompareOp::StrictNotEqual,
        StrictGreaterThan => CompareOp::StrictGreater,
        StrictLessThan => CompareOp::StrictLess,
        StrictGreaterThanEqual => CompareOp::StrictGreaterEqual,
        StrictLessThanEqual => CompareOp::StrictLessEqual,
        StrictBackslashGreaterThan => CompareOp::StrictLessEqual,
        StrictBackslashLessThan => CompareOp::StrictGreaterEqual,
        other => unreachable!(
            "apply_binary only dispatches the comparison operators here, got {other:?}"
        ),
    }
}

/// Whether `op` is one of the arithmetic operators, which
/// [`Interp::arith_general`] computes.
pub(crate) fn is_arithmetic(op: Operator) -> bool {
    use Operator::*;
    matches!(
        op,
        Plus | Subtract | Multiply | Divide | IntDiv | Remainder | Power
    )
}

/// Whether `op` is one of the operators [`Interp::concat_values`] joins bytes
/// for: `||`, the abuttal the parser synthesises between two adjacent terms,
/// and the blank between two terms with whitespace in it.
pub(crate) fn is_concatenation(op: Operator) -> bool {
    use Operator::*;
    matches!(op, Concatenate | Abuttal | Blank)
}

/// Whether `op` is one of the operators [`Interp::compare_values`] compares
/// under, the numeric-or-string family and the strict one.
fn is_comparison(op: Operator) -> bool {
    use Operator::*;
    matches!(
        op,
        Equal
            | BackslashEqual
            | GreaterThan
            | BackslashGreaterThan
            | LessThan
            | BackslashLessThan
            | GreaterThanEqual
            | LessThanEqual
            | StrictEqual
            | StrictBackslashEqual
            | StrictGreaterThan
            | StrictBackslashGreaterThan
            | StrictLessThan
            | StrictBackslashLessThan
            | StrictGreaterThanEqual
            | StrictLessThanEqual
            | LessThanGreaterThan
            | GreaterThanLessThan
    )
}

/// Whether the binary node `binary` compares as strings whatever its other
/// operand is: its operator is a comparison and one of its two children is a
/// literal that is not a number, so the numeric rule, which needs both, never
/// applies -- and a strict operator never applies it at all. Decided from the
/// syntax alone. False for any node that is not a binary one.
pub(crate) fn compares_as_text(exprs: &Exprs, binary: ExprId) -> bool {
    let NodeKind::Binary { op, left, right } = *exprs.node(binary).kind() else {
        return false;
    };
    is_comparison(op)
        && [left, right]
            .iter()
            .any(|side| match exprs.node(*side).kind() {
                NodeKind::Literal(bytes) => never_a_number(exprs.bytes(*bytes)),
                _ => false,
            })
}

/// Whether `bytes` cannot be a number however `NUMERIC` is set: it is blank or
/// empty, or holds a byte no number is spelled with. Conservative: `'ok'` and
/// `'1x'` are caught, while `'e'` and `'--'`, which are not numbers either,
/// are left to the full rule.
pub(crate) fn never_a_number(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| matches!(byte, b' ' | b'\t'))
        || bytes.iter().any(|byte| {
            !(byte.is_ascii_digit()
                || matches!(byte, b'.' | b'+' | b'-' | b'e' | b'E' | b' ' | b'\t'))
        })
}

/// The comparisons that answer `1` when their right operand is `.nil`.
fn is_inequality(op: Operator) -> bool {
    use Operator::*;
    matches!(
        op,
        BackslashEqual | StrictBackslashEqual | LessThanGreaterThan | GreaterThanLessThan
    )
}

/// Whether `op` is one of the operators [`Interp::logical_values`] computes.
pub(crate) fn is_logical(op: Operator) -> bool {
    use Operator::*;
    matches!(op, And | Or | Xor)
}

/// Whether `op` has an op of its own in `crate::ir::compile`: every dyadic
/// operator the parser builds. A dyadic `\` is not one, and
/// `correxxt_parse::Exprs::check` refuses a node holding it.
pub(crate) fn is_native_binary(op: Operator) -> bool {
    is_arithmetic(op) || is_concatenation(op) || is_comparison(op) || is_logical(op)
}

/// The bytes a call target names, and whether an internal label may answer it.
pub(crate) fn call_target_name<'a>(code: &Code<'a>, target: CallTarget) -> (&'a [u8], bool) {
    match target {
        CallTarget::Symbol(id) => (code.symbols.name(id).as_bytes(), true),
        CallTarget::Literal(bytes) => (code.body.exprs.bytes(bytes), false),
    }
}

/// Whether [`small_int_compare`] answers for `op` at all.
pub(crate) fn compares_small_ints(op: Operator) -> bool {
    is_comparison(op)
        && (!is_strict_compare(op)
            || matches!(
                compare_op(op),
                CompareOp::StrictEqual | CompareOp::StrictNotEqual
            ))
}

/// Whether two tagged small integers settle `op` between them, and how.
pub(crate) fn small_int_compare(
    op: Operator,
    left: ObjRef,
    right: ObjRef,
    digits: u64,
) -> Option<bool> {
    let (Decoded::SmallInt(left), Decoded::SmallInt(right)) = (left.decode(), right.decode())
    else {
        return None;
    };
    if !within_digits(left, digits) || !within_digits(right, digits) {
        return None;
    }
    Some(match compare_op(op) {
        CompareOp::Equal | CompareOp::StrictEqual => left == right,
        CompareOp::NotEqual | CompareOp::StrictNotEqual => left != right,
        CompareOp::Greater => left > right,
        CompareOp::Less => left < right,
        CompareOp::GreaterEqual => left >= right,
        CompareOp::LessEqual => left <= right,
        CompareOp::StrictGreater
        | CompareOp::StrictLess
        | CompareOp::StrictGreaterEqual
        | CompareOp::StrictLessEqual => return None,
    })
}

/// Whether `op` is one of the eight strict comparison operators -- decided
/// directly off `Operator` rather than off `CompareOp`, because
/// `CompareOp::is_strict` is private to `correxxt-num` (`compare.rs`) and this
/// crate has no other need for a public one: strictness is only ever asked
/// here, to decide whether calling `to_number` is worth it at all before
/// `compare_decoded` is reached (a strict comparison never looks at a
/// `Number`, so parsing one first would be pure waste).
fn is_strict_compare(op: Operator) -> bool {
    use Operator::*;
    matches!(
        op,
        StrictEqual
            | StrictBackslashEqual
            | StrictGreaterThan
            | StrictLessThan
            | StrictGreaterThanEqual
            | StrictLessThanEqual
            | StrictBackslashGreaterThan
            | StrictBackslashLessThan
    )
}

#[cfg(test)]
mod tests;

/// **An operator whose left operand is an object this crate can build
/// and send no message to.**
#[cfg(test)]
mod object_operand_tests;

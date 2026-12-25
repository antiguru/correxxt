//! Each clause's static nesting indent, and the printed indent built on it.

use super::{
    Code, Instruction, InstructionKind, Interp, block_body_end, close_indent_clause, first_handler,
};
use crate::activation::body_of;
use correxxt_parse::Handlers;

impl Interp {
    /// `target`'s own **absolute printed indent**: its lexical
    /// `static_indent`, plus the activation base it is running under, plus
    /// any escape elevation currently in force.
    pub(crate) fn printed_indent(&self, code: &Code<'_>, target: usize) -> usize {
        // The table when this body has one, and the walk when it does not --
        // an `INTERPRET` fragment is the case with none, and its instruction
        // list is short enough that the walk is what it always was.
        let base = match code.plan {
            Some(plan) => plan.indent_of(&code.body.instructions, target),
            None => static_indent(&code.body.instructions, target),
        };
        base.saturating_sub(self.landed_indent(code)) + self.activity.activation_indent
    }

    /// The part of a clause's static indent that belongs to blocks this
    /// activation's run never opened: the static indent of the clause it
    /// landed on, when a `SIGNAL` or a `CALL` started it inside a block
    /// (`r[instr.trace.indent.landing]`), and zero otherwise. The run goes on
    /// in that clause's own block until an `END` or a handler clause that
    /// closes it raises (`r[instr.signal.ends]`), so every clause it reaches
    /// before then has at least that indent.
    #[inline]
    pub(crate) fn landed_indent(&self, code: &Code<'_>) -> usize {
        match self.activation().landed_at() {
            Some(landed) => self.indent_landed_at(code, landed),
            None => 0,
        }
    }

    /// [`Interp::landed_indent`] for an activation that landed on `landed`.
    /// Behind a call: every clause asks as it opens whether there was a
    /// landing, and almost none has one.
    #[cold]
    #[inline(never)]
    pub(super) fn indent_landed_at(&self, code: &Code<'_>, landed: usize) -> usize {
        let activation = self.activation();
        if body_of(&activation.program, activation.body)
            .is_some_and(|body| std::ptr::eq(body, code.body))
        {
            activation.plan.indents.get(landed).copied().unwrap_or(0)
        } else {
            0
        }
    }

    /// The printed indent of the clause at `index` that ended this
    /// activation, as a failed stream close's traceback line and the `<I<`
    /// frame show it. A body that ran off its end has left every block, so it
    /// is `ran_off`'s indent there. Otherwise the `EXIT` or `RETURN`, or the
    /// clause that ran one in a callee or an `INTERPRET`, has left the blocks
    /// holding it, and it is the indent of [`close_indent_clause`]'s clause
    /// (`r[env.security.stream.close]`).
    pub(crate) fn ending_clause_indent(
        &self,
        code: &Code<'_>,
        index: usize,
        ran_off: Option<usize>,
    ) -> usize {
        match ran_off {
            Some(indent) => indent,
            None => self.printed_indent(code, close_indent_clause(code, index)),
        }
    }
}

/// How many spaces of nesting depth each clause sits at: **computed fresh
/// from the flat instruction list every time, never carried on a running
/// `Interp` counter.**
fn fill_indents(
    instructions: &[Instruction],
    start: usize,
    end: usize,
    base: usize,
    out: &mut [usize],
) {
    let len = instructions.len();
    let mut pc = start;
    while pc < end {
        out[pc] = base;
        match &instructions[pc].kind {
            InstructionKind::If { false_target, .. } => {
                let false_target = false_target.unwrap_or(len);
                let then_start = pc + 1;
                fill_indents(
                    instructions,
                    then_start,
                    false_target.min(len),
                    base + 4,
                    out,
                );
                if then_start < len {
                    out[then_start] = base + 2;
                }
                match instructions.get(false_target).map(|i| &i.kind) {
                    Some(InstructionKind::Else { then_exit }) => {
                        let else_end = then_exit.unwrap_or(len);
                        fill_indents(
                            instructions,
                            false_target + 1,
                            else_end.min(len),
                            base + 4,
                            out,
                        );
                        out[false_target] = base + 2;
                        pc = else_end;
                    }
                    _ => pc = false_target,
                }
                continue;
            }
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                let body_start = pc + 1;
                let end_index = body.end.expect(
                    "an unclosed DO/LOOP is error 14.1/14.5, so a body that parsed has this set",
                );
                let body_end = block_body_end(body, end_index);
                fill_indents(instructions, body_start, body_end.min(len), base + 2, out);
                if let Some(handlers) = body.handlers.as_deref() {
                    fill_handler_indents(instructions, handlers, end_index, base, out);
                }
                // `END`'s own position: `indent_in_range` skips past it
                // (`pc = end_index + 1`) and so answers for it from the
                // enclosing level, which is what aligns an `END` with its
                // `DO`.
                if end_index < len {
                    out[end_index] = base;
                }
                pc = end_index + 1;
                continue;
            }
            InstructionKind::Select {
                whens,
                otherwise,
                end: select_end,
                ..
            } => {
                let select_end = select_end.unwrap_or(len);
                let handlers = match &instructions[pc].kind {
                    InstructionKind::Select { handlers, .. } => handlers.as_deref(),
                    _ => None,
                };
                let first_handler_at = handlers.and_then(first_handler);
                let branches_end = first_handler_at.unwrap_or(select_end);
                // The arm's own fallback: a position inside a `SELECT` that
                // matches none of the shapes below keeps the enclosing level
                // rather than asserting anything about how it got there. It
                // goes only where no WHEN, OTHERWISE or handler covers, so a
                // nest of SELECTs writes each position once and not once per
                // enclosing SELECT.
                let mut covered: Vec<(usize, usize)> = whens
                    .iter()
                    .filter_map(|&when_index| match &instructions[when_index].kind {
                        InstructionKind::When { false_target, .. }
                        | InstructionKind::WhenCase { false_target, .. } => {
                            Some((when_index, false_target.unwrap_or(len)))
                        }
                        _ => None,
                    })
                    .chain(otherwise.map(|at| (at, branches_end)))
                    .chain(first_handler_at.map(|at| (at, select_end)))
                    .collect();
                covered.sort_unstable();
                let mut gap = pc + 1;
                for (from, to) in covered.into_iter().chain([(select_end, select_end)]) {
                    for slot in out.iter_mut().take(from.min(select_end).min(len)).skip(gap) {
                        *slot = base;
                    }
                    gap = gap.max(to);
                }
                if let Some(otherwise_index) = otherwise {
                    fill_indents(
                        instructions,
                        otherwise_index + 1,
                        branches_end.min(len),
                        base + 4,
                        out,
                    );
                    out[*otherwise_index] = base + 2;
                }
                if let Some(handlers) = handlers {
                    fill_handler_indents(instructions, handlers, select_end, base, out);
                }
                for &when_index in whens.iter().rev() {
                    let (body_start, body_end) = match &instructions[when_index].kind {
                        InstructionKind::When { false_target, .. }
                        | InstructionKind::WhenCase { false_target, .. } => {
                            (when_index + 1, false_target.unwrap_or(len))
                        }
                        _ => continue,
                    };
                    fill_indents(instructions, body_start, body_end.min(len), base + 6, out);
                    if body_start < len {
                        out[body_start] = base + 4;
                    }
                    out[when_index] = base + 2;
                }
                pc = select_end;
                continue;
            }
            _ => {}
        }
        pc += 1;
    }
}

/// The CATCH and FINALLY clauses of a block at `base`, its own level, and
/// their instructions two deeper (`r[instr.catch.trace]`).
fn fill_handler_indents(
    instructions: &[Instruction],
    handlers: &Handlers,
    end: usize,
    base: usize,
    out: &mut [usize],
) {
    let len = instructions.len();
    let clauses: Vec<usize> = handlers
        .catches
        .iter()
        .copied()
        .chain(handlers.finally)
        .collect();
    for (at, &clause) in clauses.iter().enumerate() {
        let clause_end = clauses.get(at + 1).copied().unwrap_or(end);
        if clause < len {
            out[clause] = base;
        }
        fill_indents(instructions, clause + 1, clause_end.min(len), base + 2, out);
    }
}

/// The indent of `target` relative to the block whose CATCH and FINALLY
/// clauses `handlers` are and whose `END` is `end`, where `target` is one of
/// those clauses or inside one.
fn handler_indent(
    instructions: &[Instruction],
    handlers: &Handlers,
    end: usize,
    target: usize,
) -> Option<usize> {
    let clauses: Vec<usize> = handlers
        .catches
        .iter()
        .copied()
        .chain(handlers.finally)
        .collect();
    for (at, &clause) in clauses.iter().enumerate() {
        let clause_end = clauses.get(at + 1).copied().unwrap_or(end);
        if target == clause {
            return Some(0);
        }
        if target > clause && target < clause_end {
            return Some(2 + indent_in_range(instructions, clause + 1, clause_end, target));
        }
    }
    None
}

/// Every position's static clause indent, in one walk.
pub(crate) fn all_indents(instructions: &[Instruction]) -> Box<[usize]> {
    let mut out = vec![0usize; instructions.len()];
    fill_indents(instructions, 0, instructions.len(), 0, &mut out);
    out.into_boxed_slice()
}

pub(crate) fn static_indent(instructions: &[Instruction], target: usize) -> usize {
    indent_in_range(instructions, 0, instructions.len(), target)
}

/// `static_indent`'s own recursive worker, over one `[start, end)` range --
/// the same range shape `run_bounded` itself runs, so this function's
/// dispatch on `If`/`Select`/`Do`/`Loop` mirrors `step`'s own arms for them,
/// reading the identical fields, just never evaluating anything.
fn indent_in_range(instructions: &[Instruction], start: usize, end: usize, target: usize) -> usize {
    let len = instructions.len();
    let mut pc = start;
    while pc < end {
        if pc == target {
            // `target` is this range's own instruction at this position --
            // a plain clause, or a block-opener's own clause (a `DO`'s
            // control-setup expressions, a `SELECT`'s own `CASE` scrutinee),
            // with nothing further to add beyond whatever the caller already
            // contributed before recursing in here.
            return 0;
        }
        match &instructions[pc].kind {
            InstructionKind::If { false_target, .. } => {
                let false_target = false_target.unwrap_or(len);
                let then_start = pc + 1;
                // `then_start` is the `Then` marker's *own* index, not its
                // body's first instruction -- the marker is indented, traced,
                // then indented again, so a marker clause sits at exactly two
                // spaces, half of what its own body gets (four). Before this
                // check existed, `target == then_start` fell into the body
                // branch below and got the wrong answer (4, not 2) because that
                // branch's own recursive call happens to return 0 for the very
                // first position of its range -- silently, since nothing before
                // this task ever asked for a `Then`'s own indent (a marker
                // clause carries no expression, so it can never be a
                // `FailureSite`, only ever a `TRACE` echo).
                if target == then_start {
                    return 2;
                }
                if target > then_start && target < false_target {
                    return 4 + indent_in_range(instructions, then_start, false_target, target);
                }
                match instructions.get(false_target).map(|i| &i.kind) {
                    Some(InstructionKind::Else { then_exit }) => {
                        let else_end = then_exit.unwrap_or(len);
                        // Same shape as `Then`, and the same measurement
                        // (`ELSE` does the same indent, trace, indent
                        // sequence). Before this check, `target ==
                        // false_target` fell all the way through this whole arm
                        // (the body check below is strict `>`) to `pc =
                        // else_end; continue`, which advances `pc` *past*
                        // `target` in the enclosing walk -- the `Else` marker's
                        // own index was never revisited by anything, silently
                        // returning whatever the *enclosing* level happened to
                        // be (0 too shallow) rather than erroring.
                        if target == false_target {
                            return 2;
                        }
                        if target > false_target && target < else_end {
                            return 4 + indent_in_range(
                                instructions,
                                false_target + 1,
                                else_end,
                                target,
                            );
                        }
                        pc = else_end;
                    }
                    _ => pc = false_target,
                }
                continue;
            }
            InstructionKind::Do(body) | InstructionKind::Loop(body) => {
                let body_start = pc + 1;
                let end_index = body.end.expect(
                    "an unclosed DO/LOOP is error 14.1/14.5, so a body that parsed has this set",
                );
                let body_end = block_body_end(body, end_index);
                if target > pc && target < body_end {
                    return 2 + indent_in_range(instructions, body_start, body_end, target);
                }
                if target > pc
                    && target < end_index
                    && let Some(handlers) = body.handlers.as_deref()
                    && let Some(indent) = handler_indent(instructions, handlers, end_index, target)
                {
                    return indent;
                }
                pc = end_index + 1;
                continue;
            }
            InstructionKind::Select {
                whens,
                otherwise,
                end: select_end,
                ..
            } => {
                let select_end = select_end.unwrap_or(len);
                let handlers = match &instructions[pc].kind {
                    InstructionKind::Select { handlers, .. } => handlers.as_deref(),
                    _ => None,
                };
                if target > pc
                    && target < select_end
                    && let Some(handlers) = handlers
                    && let Some(indent) = handler_indent(instructions, handlers, select_end, target)
                {
                    return indent;
                }
                let branches_end = handlers.and_then(first_handler).unwrap_or(select_end);
                if target > pc && target < select_end {
                    // Inside this SELECT's own scan-through-dispatch range:
                    // two spaces on their own (measured: a WHEN's own
                    // condition, `target == when_index` below, sits at
                    // exactly this level), plus whichever branch's own
                    // extra applies.
                    for &when_index in whens {
                        if when_index == target {
                            return 2;
                        }
                        let (body_start, body_end) = match &instructions[when_index].kind {
                            InstructionKind::When { false_target, .. }
                            | InstructionKind::WhenCase { false_target, .. } => {
                                (when_index + 1, false_target.unwrap_or(len))
                            }
                            // This asserted unreachability too, on a claim
                            // that turned out to be no better-founded than
                            // the `OTHERWISE` one three lines of history
                            // below: "`whens` holds only `When`/`WhenCase`"
                            // is `correxxt-parse`'s own invariant, not this
                            // function's. If a reader ever sees this, `whens` names an index
                            // whose own kind is not what built it -- a
                            // `correxxt-parse` defect, not a formatting one, and
                            // nothing this function can correct. Skipping
                            // the entry (matching the outer fallback's own
                            // "nothing further to add" answer once the loop
                            // and the `OTHERWISE` check both come up empty)
                            // keeps the diagnostic path alive instead of
                            // trading a wrong indent for a dead process.
                            _ => continue,
                        };
                        // `body_start` is the WHEN's own `Then` marker, sharing
                        // `InstructionKind::Then` with `IF` -- exactly like
                        // `IF`'s own: the marker sits at half its body's indent
                        // (four, not six). Before this check, `target ==
                        // body_start` matched the `>=` below and returned six,
                        // the body's own value -- again invisible before
                        // `TRACE`, since a `Then` marker never raises.
                        if target == body_start {
                            return 4;
                        }
                        if target > body_start && target < body_end {
                            return 6 + indent_in_range(instructions, body_start, body_end, target);
                        }
                    }
                    if let Some(otherwise_index) = otherwise {
                        // `OTHERWISE` traces its own clause once (no double indent: it
                        // traces, then indents, rather than indenting, tracing and
                        // indenting) at the SELECT's own scan level, the same two spaces a
                        // `WHEN`'s condition gets, and only its body gets the further two.
                        // Before this check, `target == *otherwise_index` matched neither
                        // this arm's `>` check nor anything in the `whens` loop, and fell
                        // all the way to the `unreachable!` below -- **a live panic**, not
                        // merely a wrong number, confirmed by directly calling
                        // `static_indent` on `select\nwhen 1 = 0 then nop\notherwise\nsay
                        // 'y'\nend`'s own `otherwise_index` before this fix existed.
                        if target == *otherwise_index {
                            return 2;
                        }
                        if target > *otherwise_index && target < branches_end {
                            return 4 + indent_in_range(
                                instructions,
                                otherwise_index + 1,
                                branches_end,
                                target,
                            );
                        }
                    }
                    // `target` is in range but matches none of the above.
                    // After the two equality cases just added, every
                    // reachable position inside a resolved SELECT is
                    // provably one of: a WHEN's own index, a WHEN's own
                    // `Then` marker, one WHEN's own body, `OTHERWISE`'s own
                    // marker, or `OTHERWISE`'s own body -- so a body that
                    // parsed should never reach here. It reached here once
                    // already, though (the `OTHERWISE`-marker case, before
                    // its equality check existed), and this exact arm is
                    // where that panic actually happened -- `unreachable!`
                    // asserted a claim about the code's own shape, and the
                    // claim was false for a case nothing had exercised yet.
                    // This crate's rule for the diagnostic path (`error.rs`'s
                    // message-catalogue miss renders a visible marker
                    // instead of aborting; `clause_site`'s own fallback, in
                    // `run.rs`, cites the identical reasoning) is that a
                    // formatting gap must never become a crash, and
                    // `static_indent` feeds both the error
                    // report and `TRACE` now -- so this returns the
                    // enclosing level (0 relative, "nothing further to add")
                    // rather than asserting unreachability a second time.
                    // If a reader ever sees indentation that looks too
                    // shallow by exactly the amount a `SELECT` construct
                    // should have contributed, this is where to look: it
                    // means some future `SELECT`-shaped clause position is
                    // not one of the five cases enumerated above.
                    return 0;
                }
                pc = select_end;
                continue;
            }
            _ => {}
        }
        pc += 1;
    }
    0
}

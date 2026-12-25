//! Runs of plain clauses: consecutive clauses that only read simple variables
//! and constants, do small-integer arithmetic and assign simple variables, or
//! do nothing at all (`NOP`).
//!
//! A clause's opening and boundary look for work that such a clause can
//! neither find nor cause while [`Interp::steady`] holds. So a run asks once,
//! for all its clauses, and keeps what the openings would write (the
//! countdown and the running clause) to itself until it ends. Nothing reads
//! either in between, as the ops here call nothing, allocate nothing and
//! raise nothing.
//!
//! A run ends in front of the first clause it can't finish: one with another
//! op, an unset variable, an arithmetic result that isn't a small integer, or
//! the clause at which the countdown is due, which is where a halt, a trace
//! setting from outside, another activity's turn and the deadline are served.
//! The driver then runs that clause from its start. The run's ops up to there
//! left nothing but dead registers behind, which that clause's opening clears.

use std::cell::Cell;

use correxxt_cast::CastFrom;
use correxxt_core::{ObjRef, VarSlot};

use super::*;
use crate::ir::ClauseOpening;

/// Whether the clause at an instruction can be part of a run, which
/// [`plain_clauses`] says as a chunk is made and a run takes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plain {
    /// It can't, or a run has met a value there that it leaves to the driver.
    No,
    /// It can, once a run has reached it.
    Joins,
    /// A run starts there. Entering one costs about what it saves on a
    /// clause, so this needs a clause after it that joins.
    Starts,
}

/// Each instruction's [`Plain`], from the ops of its clause.
pub(crate) fn plain_clauses(ops: &[Op], openings: &[ClauseOpening]) -> Box<[Cell<Plain>]> {
    let plain = vec![Cell::new(Plain::No); openings.len()].into_boxed_slice();
    // The last clause that joins, and the op after it.
    let mut before: Option<(&Cell<Plain>, usize)> = None;
    let mut at = 0;
    while let Some(op) = ops.get(at) {
        let (Op::Clause { index, end } | Op::CallingClause { index, end }) = op else {
            at += 1;
            continue;
        };
        let (index, end) = (usize::cast_from(*index), usize::cast_from(*end));
        if matches!(op, Op::Clause { .. })
            && openings.get(index).is_some_and(|opening| opening.tabled)
            && ops
                .get(at + 1..end)
                .is_some_and(|region| region.iter().all(takes))
        {
            plain[index].set(Plain::Joins);
            if let Some((clause, after)) = before
                && after == at
            {
                clause.set(Plain::Starts);
            }
            before = Some((&plain[index], end));
        }
        at = end.max(at + 1);
    }
    plain
}

/// Whether a run does `op` itself.
fn takes(op: &Op) -> bool {
    match op {
        Op::Const { .. } | Op::LoadConstant { .. } | Op::Arith { .. } => true,
        // A body that may switch `TRACE` on has these behind its values. They
        // print nothing while no intermediates are traced.
        Op::TraceLiteral { .. } | Op::TraceRead { .. } | Op::TraceOperator { .. } => true,
        Op::Load { read, at, .. } => matches!(read, SymbolRead::Simple) && at.resolved().is_some(),
        Op::Store { at, .. } => at.resolved().is_some(),
        _ => false,
    }
}

impl Interp {
    /// Whether every condition under which `Interp::open_clause` and
    /// `Interp::enter_stepped_clause` would do more than write the countdown
    /// and the clause state is absent, and no write they make to anything
    /// else would change it.
    #[inline]
    pub(super) fn steady(&self, chunk: &Chunk, source: Option<&ProgramSource>) -> bool {
        let activity = &self.activity;
        let activation = self.activation();
        let sink = self.chunk_trace();
        source.is_some()
            && chunk.trace().clause_echoes() == sink.clause_echoes()
            && !sink.debugging()
            && activity.pending_traps.is_empty()
            && !self.clause_exits
            && activity.opening().is_ordinary()
            && activity.value_buffer.is_empty()
            && activation.clock.moment().is_none()
            && !activation.trace_entry().steps()
    }

    /// Makes the tabled clause at `index` the running one, as its opening
    /// would have while [`Interp::steady`] held.
    #[inline]
    pub(super) fn enter_steady_clause(&mut self, code: &Code<'_>, chunk: &Chunk, index: usize) {
        let position = chunk.opening_at(index).position;
        let indent = usize::cast_from(position.indent).saturating_sub(self.landed_indent(code))
            + self.activity.activation_indent;
        debug_assert_eq!(
            indent,
            self.printed_indent(code, index),
            "the chunk's indent table disagrees with the plan's for instruction {index}"
        );
        self.enter_compiled_clause(index, usize::cast_from(position.line), indent);
    }

    /// Runs the plain clauses from the one at op `start` on, and answers the
    /// op the driver goes on at, which is `start` where none of them ran.
    /// `stream` is what the driver runs now.
    #[inline(never)]
    pub(super) fn plain_run(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        stream: &[Op],
        start: u32,
    ) -> u32 {
        #[cfg(test)]
        if !plain_runs_on() {
            return start;
        }
        // An `EXPOSE` sends some slots elsewhere.
        if !self.steady(chunk, source) || self.activation().exposed.is_some() {
            return start;
        }
        // Where values are traced, the clause is echoed too, by an op of its
        // own in a chunk compiled for that setting.
        debug_assert!(!self.trace_mode().results && !self.tracing_intermediates());
        let digits = self.numeric_settings().digits();
        let mut countdown = self.clause_countdown;
        let frame = self.activation().frame;
        let Some(slots) = self.roots.top_window(frame) else {
            return start;
        };
        let mut pc = start;
        let mut last = None;
        let mut ran = 0_usize;
        // The clause the run ends at because it isn't one of them, or no
        // longer is.
        let mut turned_away = false;
        while countdown > 1
            && let Some(&Op::Clause { index, end }) = stream.get(usize::cast_from(pc))
        {
            let index = usize::cast_from(index);
            if chunk.plain_at(index) == Plain::No {
                turned_away = true;
                break;
            }
            let Some(ops) = stream.get(usize::cast_from(pc) + 1..usize::cast_from(end)) else {
                break;
            };
            match run_plain_ops(code, chunk, registers, slots, digits, ops) {
                Ran::Whole => {}
                Ran::NotYet => break,
                Ran::Refused => {
                    #[cfg(test)]
                    count_plain_refusal();
                    chunk.set_plain(index, Plain::No);
                    turned_away = true;
                    break;
                }
            }
            #[cfg(test)]
            {
                count_clause_op_entry();
                count_plain_clause();
            }
            countdown -= 1;
            ran += 1;
            last = Some(index);
            pc = end;
        }
        if let Some(last) = last {
            if ran == 1 && turned_away {
                chunk.set_plain(last, Plain::Joins);
            }
            self.clause_countdown = countdown;
            self.enter_steady_clause(code, chunk, last);
        }
        pc
    }
}

/// What came of a plain clause's ops.
enum Ran {
    Whole,
    /// Nothing but registers written: a constant isn't built yet, which the
    /// driver does as it runs the clause.
    NotYet,
    /// Nothing but registers written: a value that needs the driver.
    Refused,
}

/// Runs the ops of one plain clause, whose only store is its last op.
#[inline(always)]
fn run_plain_ops(
    code: &Code<'_>,
    chunk: &Chunk,
    registers: RegFrame<'_>,
    slots: &mut [VarSlot],
    digits: u64,
    ops: &[Op],
) -> Ran {
    for op in ops {
        match op {
            Op::Load {
                symbol, at, dst, ..
            } => {
                debug_assert!(chunk.holds_register(*dst));
                debug_assert_eq!(code.slot_for(*symbol), at.resolved());
                let Some(value) = at
                    .resolved()
                    .and_then(|slot| slots.get(slot))
                    .and_then(|slot| slot.get())
                else {
                    return Ran::Refused;
                };
                registers.set(*dst, value);
            }
            Op::Const { dst, konst } => {
                debug_assert!(chunk.holds_register(*dst));
                let value = chunk.interned_konst(*konst);
                if value == ObjRef::NIL {
                    return Ran::NotYet;
                }
                registers.set(*dst, value);
            }
            Op::LoadConstant { symbol, dst } => {
                debug_assert!(chunk.holds_register(*dst));
                let value = chunk.interned_symbol(*symbol);
                if value == ObjRef::NIL {
                    return Ran::NotYet;
                }
                registers.set(*dst, value);
            }
            Op::Arith {
                op, lhs, rhs, dst, ..
            } => {
                debug_assert!(chunk.holds_register(*lhs) && chunk.holds_register(*rhs));
                debug_assert!(chunk.holds_register(*dst));
                let (left, right) = (registers.get(*lhs), registers.get(*rhs));
                let Some(value) = crate::eval::tagged_int_arith(*op, left, right, digits) else {
                    return Ran::Refused;
                };
                registers.set(*dst, value);
            }
            Op::Store { at, src, .. } => {
                debug_assert!(chunk.holds_register(*src));
                let Some(slot) = at.resolved().and_then(|slot| slots.get_mut(slot)) else {
                    return Ran::Refused;
                };
                *slot = VarSlot::of(Some(registers.get(*src)));
            }
            Op::TraceLiteral { .. } | Op::TraceRead { .. } | Op::TraceOperator { .. } => {}
            _ => return Ran::Refused,
        }
    }
    Ran::Whole
}

#[cfg(test)]
thread_local! {
    static PLAIN_RUNS_ON: Cell<bool> = const { Cell::new(true) };
    static PLAIN_CLAUSES: Cell<usize> = const { Cell::new(0) };
    static PLAIN_REFUSALS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
fn plain_runs_on() -> bool {
    PLAIN_RUNS_ON.with(Cell::get)
}

#[cfg(test)]
fn count_plain_clause() {
    if counting() {
        PLAIN_CLAUSES.with(|clauses| clauses.set(clauses.get() + 1));
    }
}

#[cfg(test)]
fn count_plain_refusal() {
    if counting() {
        PLAIN_REFUSALS.with(|refusals| refusals.set(refusals.get() + 1));
    }
}

#[cfg(test)]
mod tests;

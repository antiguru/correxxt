//! Runs of plain clauses: consecutive clauses that only read simple variables
//! and constants, do small-integer arithmetic and assign simple variables, or
//! do nothing at all (`NOP`, and the `DO` and the `END` of a block without a
//! label), and the `IF` and `WHEN` clauses that compare small integers.
//! Logical operators join the comparisons. A run follows such a condition to
//! the clause that the driver would go on at.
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

#[cfg(test)]
use std::cell::Cell;

use correxxt_cast::CastFrom;
use correxxt_core::{ObjRef, VarSlot};
use correxxt_parse::{InstructionKind, LoopKind, Operator};

use super::*;
use crate::ir::ClauseOpening;

/// Whether the clause at an instruction can be part of a run, which
/// [`plain_clauses`] says as a chunk is made and a run takes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plain {
    /// It can't, or a run has met a value there that it leaves to the driver.
    No,
    /// Starts a run. The next plain clause overwrites both the literal
    /// and the slot, so a run that finishes both can skip the first write.
    Overwritten,
    /// It can, once a run has reached it.
    Joins,
    /// A run starts there. Entering one costs about what it saves on a
    /// clause, so this needs a clause after it that joins.
    Starts,
}

/// Each instruction's [`Plain`], from the ops of its clause.
pub(crate) fn plain_clauses(
    ops: &[Op],
    openings: &[ClauseOpening],
    body: Option<&[Instruction]>,
) -> Box<[Plain]> {
    let mut plain = vec![Plain::No; openings.len()].into_boxed_slice();
    // The last clause that joins, where it starts and the op after it.
    let mut before: Option<(usize, usize, usize)> = None;
    let mut at = 0;
    while let Some(op) = ops.get(at) {
        let (Op::Clause { index, end } | Op::CallingClause { index, end }) = op else {
            at += 1;
            continue;
        };
        let (index, end) = (usize::cast_from(*index), usize::cast_from(*end));
        if matches!(op, Op::Clause { .. })
            && openings.get(index).is_some_and(|opening| opening.tabled)
            && ops.get(at + 1..end).is_some_and(|region| {
                region.iter().all(|op| takes(op) || edges_a_block(op, body))
                    && !region
                        .iter()
                        .rev()
                        .skip(1)
                        .any(|op| matches!(op, Op::Store { .. } | Op::ConditionJump { .. }))
            })
        {
            plain[index] = Plain::Joins;
            if let Some((clause, start, after)) = before
                && after == at
            {
                plain[clause] =
                    if crate::ir::overwrite::pair(&ops[start + 1..at], &ops[at + 1..end]) {
                        Plain::Overwritten
                    } else {
                        Plain::Starts
                    };
            }
            before = Some((index, at, end));
        }
        at = end.max(at + 1);
    }
    plain
}

/// Whether a run does `op` itself.
fn takes(op: &Op) -> bool {
    match op {
        Op::Const { .. } | Op::LoadConstant { .. } | Op::Arith { .. } | Op::Prefix { .. } => true,
        // A body that may switch `TRACE` on has these behind its values. They
        // print nothing while no intermediates are traced.
        Op::TraceLiteral { .. }
        | Op::TraceRead { .. }
        | Op::TraceOperator { .. }
        | Op::TracePrefix { .. } => true,
        Op::Load { read, at, .. } => matches!(read, SymbolRead::Simple) && at.resolved().is_some(),
        Op::Store { at, .. } => at.resolved().is_some(),
        Op::Binary { op, .. } => {
            crate::eval::compares_small_ints(*op) || crate::eval::is_logical(*op)
        }
        Op::ConditionJump { keyword, .. } => {
            matches!(keyword, ConditionKeyword::If | ConditionKeyword::When)
        }
        _ => false,
    }
}

/// Whether `op` is the `DO` or the `END` of a block that neither repeats nor
/// has a label, a `CATCH` or a `FINALLY`, among `body`'s instructions. Such a
/// clause does nothing of its own while no `SIGNAL` or `CALL` has landed
/// inside a block ([`Activation::landed_at`](crate::Activation::landed_at)).
fn edges_a_block(op: &Op, body: Option<&[Instruction]>) -> bool {
    let kind = |index: usize| Some(&body?.get(index)?.kind);
    let block = match op {
        Op::LoopRun { index } => kind(usize::cast_from(*index)),
        Op::Exec { index } => match kind(usize::cast_from(*index)) {
            Some(InstructionKind::End {
                block: Some(block), ..
            }) => kind(*block),
            _ => None,
        },
        _ => None,
    };
    matches!(
        block,
        Some(InstructionKind::Do(block) | InstructionKind::Loop(block))
            if matches!(block.kind, LoopKind::Simple)
                && block.label.is_none()
                && block.handlers.is_none()
    )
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
        #[cfg(feature = "ir-view")]
        if self.stepping() {
            return false;
        }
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
        let exact = self.numeric_settings().fuzz() == 0;
        let frame = self.activation().frame;
        // Whether the `END` of a block can find it closed
        // ([`Interp::closed_block_raises`]).
        let landed = self.activation().landed_at().is_some();
        let Some(slots) = self.roots.top_window(frame) else {
            return start;
        };
        let mut countdown = self.clause_countdown;
        // The ops from the one the run is at, and those from the opening of
        // its last clause and of the clause before that, by how many they are.
        let mut rest = stream.get(usize::cast_from(start)..).unwrap_or(&[]);
        let mut last = NO_CLAUSE;
        let mut before = NO_CLAUSE;
        #[cfg(test)]
        let mut ran = 0_usize;
        // The op between two clauses or the opening of one, and then the ops of
        // the clause. One `match` for both takes fewer instructions but up to a
        // quarter more time: measure a change to the loops' shape.
        let end = 'clauses: loop {
            let [op, after @ ..] = rest else {
                break RunEnd::Between;
            };
            match op {
                Op::Clause { index, .. } => {
                    if countdown <= 1 {
                        break RunEnd::Between;
                    }
                    match chunk.plain_at(usize::cast_from(*index)) {
                        Plain::No => break RunEnd::TurnedAway,
                        Plain::Joins | Plain::Starts => {}
                        Plain::Overwritten => {
                            // A poll between the two clauses could observe the
                            // first write. In that case run it normally.
                            if countdown > 2
                                && let Some(tail) = overwrite(chunk, registers, slots, rest)
                            {
                                #[cfg(test)]
                                {
                                    ran += 2;
                                    if counting() {
                                        OVERWRITES.set(OVERWRITES.get() + 1);
                                    }
                                }
                                countdown -= 2;
                                // The second opening, literal and store.
                                last = tail.len() + 3;
                                rest = tail;
                                continue;
                            }
                        }
                    }
                    #[cfg(test)]
                    {
                        ran += 1;
                    }
                    countdown -= 1;
                    before = last;
                    last = rest.len();
                    rest = after;
                }
                // The end of a branch is a clause boundary, and counted as
                // one, which has nothing to do here
                // ([`Interp::end_promoted_branch`]).
                Op::EndBranch => {
                    if countdown <= 1 {
                        break RunEnd::Between;
                    }
                    countdown -= 1;
                    rest = after;
                    continue;
                }
                Op::Jump { target } => {
                    let Some(there) = stream.get(usize::cast_from(*target)..) else {
                        break RunEnd::Between;
                    };
                    rest = there;
                    continue;
                }
                _ => break RunEnd::Between,
            }
            loop {
                let [op, after @ ..] = rest else {
                    break 'clauses RunEnd::Between;
                };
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
                            break 'clauses RunEnd::Refused;
                        };
                        registers.set(*dst, value);
                    }
                    Op::Const { dst, konst } => {
                        debug_assert!(chunk.holds_register(*dst));
                        let value = chunk.interned_konst(*konst);
                        if value == ObjRef::NIL {
                            break 'clauses RunEnd::NotYet;
                        }
                        registers.set(*dst, value);
                    }
                    Op::LoadConstant { symbol, dst } => {
                        debug_assert!(chunk.holds_register(*dst));
                        let value = chunk.interned_symbol(*symbol);
                        if value == ObjRef::NIL {
                            break 'clauses RunEnd::NotYet;
                        }
                        registers.set(*dst, value);
                    }
                    Op::Arith {
                        op, lhs, rhs, dst, ..
                    } => {
                        debug_assert!(chunk.holds_register(*lhs) && chunk.holds_register(*rhs));
                        debug_assert!(chunk.holds_register(*dst));
                        let (left, right) = (registers.get(*lhs), registers.get(*rhs));
                        let Some(value) = crate::eval::tagged_int_arith(*op, left, right, digits)
                        else {
                            break 'clauses RunEnd::Refused;
                        };
                        registers.set(*dst, value);
                    }
                    Op::Prefix { .. }
                    | Op::Binary {
                        op: Operator::And | Operator::Or | Operator::Xor,
                        ..
                    } => {
                        if !apply_quickly(op, chunk, registers, digits) {
                            break 'clauses RunEnd::Refused;
                        }
                    }
                    Op::Binary {
                        op, lhs, rhs, dst, ..
                    } => {
                        debug_assert!(chunk.holds_register(*lhs) && chunk.holds_register(*rhs));
                        debug_assert!(chunk.holds_register(*dst));
                        let (left, right) = (registers.get(*lhs), registers.get(*rhs));
                        if !exact {
                            break 'clauses RunEnd::Refused;
                        }
                        let Some(holds) = crate::eval::small_int_compare(*op, left, right, digits)
                        else {
                            break 'clauses RunEnd::Refused;
                        };
                        registers.set(*dst, crate::eval::logical(holds));
                    }
                    // A store and a jump are the last ops of their clause.
                    Op::Store { at, src, .. } => {
                        debug_assert!(chunk.holds_register(*src));
                        let Some(slot) = at.resolved().and_then(|slot| slots.get_mut(slot)) else {
                            break 'clauses RunEnd::Refused;
                        };
                        *slot = VarSlot::of(Some(registers.get(*src)));
                        rest = after;
                        continue 'clauses;
                    }
                    Op::ConditionJump { reg, target, .. } => {
                        debug_assert!(chunk.holds_register(*reg));
                        let next = match crate::eval::truth_without_conversion(registers.get(*reg))
                        {
                            Some(true) => Some(after),
                            Some(false) => stream.get(usize::cast_from(*target)..),
                            None => None,
                        };
                        let Some(next) = next else {
                            break 'clauses RunEnd::Refused;
                        };
                        rest = next;
                        continue 'clauses;
                    }
                    Op::TraceLiteral { .. }
                    | Op::TraceRead { .. }
                    | Op::TraceOperator { .. }
                    | Op::TracePrefix { .. } => {}
                    // A block's `DO` is counted twice, as the driver counts
                    // the clause and the block's opening
                    // ([`Interp::flat_block_start`]).
                    Op::LoopRun { .. } => {
                        if countdown <= 1 || landed {
                            break 'clauses RunEnd::NotYet;
                        }
                        countdown -= 1;
                        rest = after;
                        continue 'clauses;
                    }
                    Op::Exec { .. } => {
                        if landed {
                            break 'clauses RunEnd::NotYet;
                        }
                        rest = after;
                        continue 'clauses;
                    }
                    // No op, or no more, in the clause.
                    _ => continue 'clauses,
                }
                rest = after;
            }
        };
        let index_at = |left: usize| match stream.get(stream.len() - left) {
            Some(Op::Clause { index, .. }) => usize::cast_from(*index),
            _ => unreachable!("a run keeps the openings of its clauses"),
        };
        let mut left = rest.len();
        let turned_away = match end {
            RunEnd::Between => false,
            RunEnd::TurnedAway => true,
            RunEnd::NotYet | RunEnd::Refused => {
                let refused = matches!(end, RunEnd::Refused);
                if refused {
                    #[cfg(test)]
                    count_plain_refusal();
                    chunk.set_plain(index_at(last), Plain::No);
                }
                #[cfg(test)]
                {
                    ran -= 1;
                }
                left = last;
                last = before;
                countdown += 1;
                refused
            }
        };
        #[cfg(test)]
        for _ in 0..ran {
            count_clause_op_entry();
            count_plain_clause();
        }
        if last == NO_CLAUSE {
            return start;
        }
        let index = index_at(last);
        // The run's one clause is its first, as it only goes forward.
        if turned_away && stream.len() - last == usize::cast_from(start) {
            chunk.set_plain(index, Plain::Joins);
        }
        self.clause_countdown = countdown;
        self.enter_steady_clause(code, chunk, index);
        u32::try_from(stream.len() - left).expect("an op's place, which fits")
    }
}

/// Both plain clauses have the shape proved by `overwrite::pair`. The
/// caller has a steady, unaliased slot window and budget for both clauses.
/// Decline if this driver range ends before the second store, either literal
/// still needs materialization, or the frame lacks the slot.
fn overwrite<'a>(
    chunk: &Chunk,
    registers: RegFrame<'_>,
    slots: &mut [VarSlot],
    rest: &'a [Op],
) -> Option<&'a [Op]> {
    let [
        _,
        first,
        _,
        Op::Clause { index, .. },
        second,
        Op::Store { at, src, .. },
        tail @ ..,
    ] = rest
    else {
        return None;
    };
    if chunk.plain_at(usize::cast_from(*index)) == Plain::No {
        return None;
    }
    let value = crate::ir::overwrite::warmed(chunk, first, second)?;
    let slot = slots.get_mut(at.resolved()?)?;
    registers.set(*src, value);
    *slot = VarSlot::of(Some(value));
    Some(tail)
}

/// Does `op`, a prefix or a logical operator, and answers `false`, with nothing
/// written, for operands that a run leaves to the driver.
// Out of line, as a run's loop with these in it takes 3% more instructions for
// clauses that have none of them, and an `IF` takes 8% more time.
#[inline(never)]
fn apply_quickly(op: &Op, chunk: &Chunk, registers: RegFrame<'_>, digits: u64) -> bool {
    let (value, dst) = match op {
        Op::Prefix { op, src, dst } => {
            debug_assert!(chunk.holds_register(*src));
            let value = crate::eval::quick_prefix(*op, registers.get(*src), digits);
            (value, *dst)
        }
        Op::Binary {
            op, lhs, rhs, dst, ..
        } => {
            debug_assert!(chunk.holds_register(*lhs) && chunk.holds_register(*rhs));
            let (left, right) = (registers.get(*lhs), registers.get(*rhs));
            (crate::eval::quick_logic(*op, left, right), *dst)
        }
        _ => return false,
    };
    debug_assert!(chunk.holds_register(dst));
    let Some(value) = value else { return false };
    registers.set(dst, value);
    true
}

/// In place of how many ops there are from a clause on, where there is no
/// clause: a clause has an op.
const NO_CLAUSE: usize = 0;

/// Why a run ended.
enum RunEnd {
    /// At a clause that is due, or an op between clauses that it leaves to
    /// the driver.
    Between,
    /// At a clause that isn't one of a run's, or no longer is.
    TurnedAway,
    /// In a clause, with nothing but registers written: a constant isn't
    /// built yet, which the driver does as it runs the clause, or the clause
    /// opens or ends a block that needs the driver this time.
    NotYet,
    /// In a clause, with nothing but registers written: a value that needs
    /// the driver.
    Refused,
}

#[cfg(test)]
thread_local! {
    static PLAIN_RUNS_ON: Cell<bool> = const { Cell::new(true) };
    static PLAIN_CLAUSES: Cell<usize> = const { Cell::new(0) };
    static PLAIN_REFUSALS: Cell<usize> = const { Cell::new(0) };
    static OVERWRITES: Cell<usize> = const { Cell::new(0) };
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

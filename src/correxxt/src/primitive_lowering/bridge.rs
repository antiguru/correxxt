//! Experimental executor for one pure arithmetic body clause. The host
//! driver already opened the canonical clause before calling this code.
//! Neither loop state, a source PC nor a resume projection is executable here.

use correxxt_core::{Decoded, VarSlot};

use super::*;
use crate::{Interp, eval::SymbolRead, ir::Op as Canonical, value};

#[derive(Clone, Copy)]
struct Slice {
    op: Op,
}

pub(crate) struct Bridge {
    slices: Box<[Option<Slice>]>,
    count: bool,
}

impl Bridge {
    pub(crate) fn build(
        body: &CodeBody,
        symbols: &SymbolTable,
        plan: &Plan,
        ops: &[Canonical],
        op_of: &[u32],
        consts: &[Box<[u8]>],
    ) -> Option<Box<Self>> {
        let mode = std::env::var_os("CORREXXT_PRIMITIVE_BRIDGE")?;
        if mode != "1" && mode != "count" {
            return None;
        }
        let mut slices = Vec::new();
        for (index, instruction) in body.instructions.iter().enumerate() {
            let (InstructionKind::Do(header) | InstructionKind::Loop(header)) = &instruction.kind
            else {
                continue;
            };
            let Ok(kernel) = recognise(body, symbols, index, header) else {
                continue;
            };
            let Ok(lowered) = lower(body, index, &kernel, plan) else {
                continue;
            };
            let Ok(verified) = lowered.program.verify() else {
                continue;
            };
            for site in &lowered.arithmetic {
                let Some(slice) = Slice::decode(verified, site, &lowered.locals) else {
                    continue;
                };
                if !slice.agrees_with_canonical(ops, op_of, site.instruction, consts, symbols) {
                    continue;
                }
                if slices.len() <= site.instruction {
                    slices.resize(site.instruction + 1, None);
                }
                slices[site.instruction] = Some(slice);
            }
        }
        (!slices.is_empty()).then(|| {
            Box::new(Self {
                slices: slices.into_boxed_slice(),
                count: mode == "count",
            })
        })
    }

    /// On refusal, don't mutate canonical storage or run user code. The
    /// driver still has the original entry and can run the unopened *ops*
    /// of this already-open clause. A prior clause is never replayed.
    #[inline]
    pub(crate) fn try_clause(&self, interp: &mut Interp, index: usize) -> bool {
        let Some(Some(slice)) = self.slices.get(index) else {
            return false;
        };
        let committed = slice.try_run(interp);
        if self.count {
            let arm = if committed { "commit" } else { "decline" };
            eprintln!("primitive-bridge: {arm} instruction={index}");
        }
        committed
    }
}

fn read(arg: Arg, slots: &[VarSlot]) -> Option<i64> {
    let value = match arg {
        Arg::I64(value) => value,
        Arg::Slot(Slot(slot)) => match slots.get(slot)?.get()?.decode() {
            Decoded::SmallInt(value) => value,
            Decoded::Text(ref text) => value::canonical_small_int(text)?,
            _ => return None,
        },
        Arg::Bool(_) => return None,
    };
    (-BOUND..=BOUND).contains(&value).then_some(value)
}

impl Slice {
    /// Extract only the checked compute/commit pair from the verified
    /// graph. Private temps are not assigned canonical slots. The input
    /// slots and the Move destination have exact stock frame addresses
    /// from the lowering's projection, not from a second AST walk.
    fn decode(
        verified: crate::vm_ir::Verified<'_>,
        site: &ArithmeticSite,
        locals: &BTreeMap<SymbolId, (Slot, u32)>,
    ) -> Option<Self> {
        let program = verified.program();
        let compute = program.blocks.get(site.compute.0)?;
        let commit = program.blocks.get(site.commit.0)?;
        let checkpoint = program.sites.get(commit.checkpoint?.0)?;
        if usize::try_from(checkpoint.instruction).ok()? != site.instruction {
            return None;
        }
        let [
            Op::Move {
                dst: target,
                src: Arg::Slot(value),
            },
        ] = commit.ops.as_slice()
        else {
            return None;
        };
        let native = |slot: Slot| -> Option<Slot> {
            locals.values().find_map(|&(typed, canonical)| {
                if typed == slot {
                    usize::try_from(canonical).ok().map(Slot)
                } else {
                    None
                }
            })
        };
        let map = |arg| match arg {
            Arg::Slot(slot) => native(slot).map(Arg::Slot),
            Arg::I64(_) => Some(arg),
            Arg::Bool(_) => None,
        };
        let dst = native(*target)?;
        let op = match *compute.ops.first()? {
            Op::Add {
                dst: result,
                lhs,
                rhs,
            } if result == *value => Op::Add {
                dst,
                lhs: map(lhs)?,
                rhs: map(rhs)?,
            },
            Op::Sub {
                dst: result,
                lhs,
                rhs,
            } if result == *value => Op::Sub {
                dst,
                lhs: map(lhs)?,
                rhs: map(rhs)?,
            },
            Op::Mul {
                dst: result,
                lhs,
                rhs,
            } if result == *value => Op::Mul {
                dst,
                lhs: map(lhs)?,
                rhs: map(rhs)?,
            },
            _ => return None,
        };
        Some(Self { op })
    }

    /// An AST may still qualify after the canonical compiler refused its
    /// clause (e.g. a width limit). Never bypass its raising region; require
    /// two matching operand loads, including their literal payloads, the
    /// matching arithmetic op and the resolved Store.
    fn agrees_with_canonical(
        self,
        ops: &[Canonical],
        op_of: &[u32],
        index: usize,
        consts: &[Box<[u8]>],
        symbols: &SymbolTable,
    ) -> bool {
        let (op, dst, a, b) = match self.op {
            Op::Add { dst, lhs, rhs } => (Operator::Plus, dst, lhs, rhs),
            Op::Sub { dst, lhs, rhs } => (Operator::Subtract, dst, lhs, rhs),
            Op::Mul { dst, lhs, rhs } => (Operator::Multiply, dst, lhs, rhs),
            _ => return false,
        };
        let Some(start) = op_of.get(index).and_then(|&at| usize::try_from(at).ok()) else {
            return false;
        };
        let Some(&Canonical::Clause { index: owner, end }) = ops.get(start) else {
            return false;
        };
        let Some(region) = usize::try_from(end)
            .ok()
            .and_then(|end| ops.get(start + 1..end))
        else {
            return false;
        };
        let mut body = region.iter().filter(|op| {
            !matches!(
                op,
                Canonical::TraceClause { .. }
                    | Canonical::TraceRead { .. }
                    | Canonical::TraceLiteral { .. }
                    | Canonical::TraceOperator { .. }
            )
        });
        let input = |op: &Canonical, expected: Arg| match (op, expected) {
            (
                Canonical::Load {
                    dst,
                    at,
                    read: SymbolRead::Simple,
                    ..
                },
                Arg::Slot(Slot(slot)),
            ) if at.resolved() == Some(slot) => Some(*dst),
            (Canonical::Const { dst, konst }, Arg::I64(expected)) => {
                let bytes = consts.get(usize::try_from(*konst).ok()?)?;
                // Only the integer's own byte rendering matches: a numeric
                // coercion of e.g. '03' must not pass this exact check.
                (value::canonical_small_int(bytes) == Some(expected)).then_some(*dst)
            }
            (Canonical::LoadConstant { dst, symbol }, Arg::I64(expected))
                if symbol.index() < symbols.len() =>
            {
                let bytes = symbols.name(*symbol).as_bytes();
                (value::canonical_small_int(bytes) == Some(expected)).then_some(*dst)
            }
            _ => None,
        };
        let (Some(left), Some(right)) = (
            body.next().and_then(|op| input(op, a)),
            body.next().and_then(|op| input(op, b)),
        ) else {
            return false;
        };
        let Some(&Canonical::Arith {
            op: actual,
            lhs,
            rhs,
            dst: result,
            ..
        }) = body.next()
        else {
            return false;
        };
        if actual != op || lhs != left || rhs != right {
            return false;
        }
        matches!(body.next(),
            Some(Canonical::Store { index, at, src, shared: false })
                if *index == owner && at.resolved() == Some(dst.0) && *src == result)
            && body.next().is_none()
    }

    #[inline(never)]
    fn try_run(self, interp: &mut Interp) -> bool {
        let mode = interp.trace_mode();
        let activation = interp.activation();
        if mode.all
            || mode.results
            || mode.intermediates
            || mode.debug
            || interp.clause_exits
            || !interp.activity.pending_traps.is_empty()
            || interp.activity.fragment_depth != 0
            || interp.activity.region_procedure_permitted
            || interp.trace_switchable
            || activation.exposed.is_some()
            || activation.settings.digits() != 9
        {
            return false;
        }
        // The host has completed the deadline check and clause open. Use
        // ONLY the top frame's unaliased window and reacquire it every time,
        // never carrying references (or typed values) across a host boundary.
        let frame = activation.frame;
        let Some(slots) = interp.roots.top_window(frame) else {
            return false;
        };
        let Some((Slot(dst), result)) = self.op.checked_i64(|arg| read(arg, slots)) else {
            return false;
        };
        let Some(value) = value::exact_small_int(result, 9) else {
            return false;
        };
        let Some(slot) = slots.get_mut(dst) else {
            return false;
        };

        // Every input and result was inline, so the omitted dead scratch
        // registers cannot remove a GC root. This write is the only effect
        // of the ordinary (unaliased, resolved, untraced) assignment.
        *slot = VarSlot::of(Some(value));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::PlanSlot;

    #[test]
    fn changed_const_payloads_are_not_the_verified_operands() {
        let mut symbols = SymbolTable::default();
        let twenty = symbols.intern("20");
        let thirty = symbols.intern("30");
        let consts: [Box<[u8]>; 3] = [
            Box::from(&b"3"[..]),
            Box::from(&b"4"[..]),
            Box::from(&b"03"[..]),
        ];
        let slice = Slice {
            op: Op::Sub {
                dst: Slot(0),
                lhs: Arg::I64(20),
                rhs: Arg::I64(3),
            },
        };
        let mut ops = [
            Canonical::Clause { index: 0, end: 5 },
            Canonical::LoadConstant {
                symbol: twenty,
                dst: 1,
            },
            Canonical::Const { konst: 0, dst: 2 },
            Canonical::Arith {
                op: Operator::Subtract,
                hint: 0,
                lhs: 1,
                rhs: 2,
                dst: 3,
            },
            Canonical::Store {
                index: 0,
                at: PlanSlot::of(0),
                src: 3,
                shared: false,
            },
        ];
        let agrees =
            |ops: &[Canonical]| slice.agrees_with_canonical(ops, &[0], 0, &consts, &symbols);
        assert!(agrees(&ops), "the two matching literal forms must qualify");
        ops[1] = Canonical::LoadConstant {
            symbol: thirty,
            dst: 1,
        };
        let changed_symbol = agrees(&ops);
        ops[1] = Canonical::LoadConstant {
            symbol: twenty,
            dst: 1,
        };
        ops[2] = Canonical::Const { konst: 1, dst: 2 };
        let changed_quoted = agrees(&ops);
        ops[2] = Canonical::Const { konst: 2, dst: 2 };
        let noncanonical_quoted = agrees(&ops);
        assert_eq!(
            (changed_symbol, changed_quoted, noncanonical_quoted),
            (false, false, false),
            "different payloads must decline even with the same op kind and register"
        );
    }
}

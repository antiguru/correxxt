//! Diagnostic lowering of a deliberately small Rexx loop subset.
//!
//! The typed graph records the projected integer locals. It is NOT bound to
//! an Interp frame, and its checkpoints do not rebuild activation or loop
//! state. Do not install it as a runtime execution tier.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::vm_ir::{
    Arg, Block, BlockId, Op, Predicate, Program, ResumeLocal, Site, SiteId, Slot, SlotDecl,
    SlotKind, Terminator, Ty,
};
use correxxt_parse::{
    CodeBody, ExprRef, ExprView, InstructionKind, Loop, LoopKind, Operator, ProgramSource,
    SymbolId, SymbolTable,
};

use crate::plan::Plan;

#[cfg(feature = "primitive-bridge")]
pub(crate) mod bridge;

const BOUND: i64 = 999_999_999;

#[derive(Clone, Copy)]
enum Operand {
    Integer(i64),
    Local(SymbolId),
}

#[derive(Clone, Copy)]
enum Expr {
    Value(Operand),
    Binary(Operator, Operand, Operand),
}

struct Assignment {
    instruction: usize,
    target: SymbolId,
    expr: Expr,
}

struct Kernel {
    control: SymbolId,
    initial: i64,
    bound: i64,
    step: i64,
    assignments: Vec<Assignment>,
    end: usize,
}

fn literal(expr: ExprRef<'_>, symbols: &SymbolTable) -> Option<i64> {
    let bytes = match expr.kind() {
        ExprView::Constant(symbol) => symbols.name(symbol).as_bytes(),
        ExprView::Literal(bytes) => bytes,
        _ => return None,
    };
    if bytes.is_empty()
        || bytes.len() > 9
        || !bytes.iter().all(u8::is_ascii_digit)
        || bytes.len() > 1 && bytes.first() == Some(&b'0')
    {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn is_simple(name: &str) -> bool {
    !name.contains('.')
}

fn operand(expr: ExprRef<'_>, symbols: &SymbolTable) -> Option<Operand> {
    match expr.kind() {
        ExprView::Variable(symbol) if is_simple(symbols.name(symbol)) => {
            Some(Operand::Local(symbol))
        }
        _ => literal(expr, symbols).map(Operand::Integer),
    }
}

fn recognise(
    body: &CodeBody,
    symbols: &SymbolTable,
    index: usize,
    header: &Loop,
) -> Result<Kernel, &'static str> {
    if header.counter.is_some() || header.conditional.is_some() || header.handlers.is_some() {
        return Err("COUNTER, WHILE/UNTIL or handlers require baseline execution");
    }
    let LoopKind::Controlled(ctrl) = &header.kind else {
        return Err("not a controlled DO/LOOP");
    };
    // The parser already fills the implicit label with the control's name.
    // An explicitly identical label has the same representation and cannot
    // be observed in the supported body, which cannot LEAVE or ITERATE.
    if header.label.is_some_and(|label| label != ctrl.control) {
        return Err("a distinct LABEL requires baseline execution");
    }
    if !is_simple(symbols.name(ctrl.control)) {
        return Err("control variable is not a simple local");
    }
    if ctrl.for_count.is_some() {
        return Err("FOR budget is not lowered");
    }
    let initial = literal(body.expr(ctrl.initial), symbols)
        .ok_or("initial control is not a canonical nonnegative decimal literal")?;
    let bound = ctrl
        .to
        .and_then(|id| literal(body.expr(id), symbols))
        .ok_or("TO is required and must be a canonical nonnegative decimal literal")?;
    let step = match ctrl.by {
        Some(id) => literal(body.expr(id), symbols)
            .filter(|&value| value > 0)
            .ok_or("BY must be a positive canonical decimal literal")?,
        None => 1,
    };
    // The control variable remains visible on exit. Stock increments it
    // before testing TO, even when that increment exits the loop.
    if bound + step > BOUND {
        return Err("possible final control value does not fit nine digits");
    }
    let end = header.end.ok_or("no matching END")?;
    if !matches!(
        body.instructions.get(end).map(|instruction| &instruction.kind),
        Some(InstructionKind::End { closes: Some(closes), .. }) if closes.block == index
    ) {
        return Err("END does not close this header");
    }
    let mut assignments = Vec::new();
    for instruction in index + 1..end {
        let InstructionKind::Assignment { target, value } = body.instructions[instruction].kind
        else {
            return Err("loop body is not straight-line simple local assignments");
        };
        let ExprView::Variable(target) = body.expr(target).kind() else {
            return Err("assignment target is not a simple local");
        };
        if !is_simple(symbols.name(target)) || target == ctrl.control {
            return Err("body writes the control variable or a nonlocal target");
        }
        let value = body.expr(value);
        let expr = match value.kind() {
            ExprView::Binary { op, left, right }
                if matches!(op, Operator::Plus | Operator::Subtract | Operator::Multiply) =>
            {
                let a = operand(left, symbols).ok_or("left operand needs baseline evaluation")?;
                let b = operand(right, symbols).ok_or("right operand needs baseline evaluation")?;
                Expr::Binary(op, a, b)
            }
            _ => {
                Expr::Value(operand(value, symbols).ok_or("expression needs baseline evaluation")?)
            }
        };
        assignments.push(Assignment {
            instruction,
            target,
            expr,
        });
    }
    if assignments.is_empty() {
        return Err("empty kernel");
    }
    Ok(Kernel {
        control: ctrl.control,
        initial,
        bound,
        step,
        assignments,
        end,
    })
}

fn operand_locals(operand: Operand, locals: &mut BTreeSet<SymbolId>) {
    if let Operand::Local(symbol) = operand {
        locals.insert(symbol);
    }
}

impl Kernel {
    fn locals(&self) -> BTreeSet<SymbolId> {
        let mut locals = BTreeSet::from([self.control]);
        for stmt in &self.assignments {
            locals.insert(stmt.target);
            match stmt.expr {
                Expr::Value(a) => operand_locals(a, &mut locals),
                Expr::Binary(_, a, b) => {
                    operand_locals(a, &mut locals);
                    operand_locals(b, &mut locals);
                }
            }
        }
        locals
    }
}

#[cfg(feature = "primitive-bridge")]
struct ArithmeticSite {
    instruction: usize,
    compute: BlockId,
    commit: BlockId,
}

struct Lowered {
    program: Program,
    locals: BTreeMap<SymbolId, (Slot, u32)>,
    host_reentry: Option<BlockId>,
    #[cfg(feature = "primitive-bridge")]
    arithmetic: Vec<ArithmeticSite>,
}

impl Lowered {
    fn slot(&mut self, ty: Ty, kind: SlotKind) -> Slot {
        let slot = Slot(self.program.slots.len());
        self.program.slots.push(SlotDecl { ty, kind });
        slot
    }

    fn block(&mut self, checkpoint: Option<SiteId>, ops: Vec<Op>, end: Terminator) -> BlockId {
        let block = BlockId(self.program.blocks.len());
        self.program.blocks.push(Block {
            checkpoint,
            ops,
            end,
        });
        block
    }

    fn site(
        &mut self,
        plan: &Plan,
        instruction: usize,
        exclude: Option<SymbolId>,
    ) -> Result<SiteId, &'static str> {
        let &line = plan
            .lines
            .get(instruction)
            .ok_or("no canonical source line")?;
        let resume_locals = self
            .locals
            .iter()
            .filter(|&(&symbol, _)| Some(symbol) != exclude)
            .map(|(_, &(slot, local))| ResumeLocal { local, slot })
            .collect();
        let site = SiteId(self.program.sites.len());
        self.program.sites.push(Site {
            instruction: u32::try_from(instruction).map_err(|_| "wide instruction index")?,
            line: u32::try_from(line).map_err(|_| "wide source line")?,
            resume_locals,
        });
        Ok(site)
    }

    fn arg(&self, operand: Operand) -> Arg {
        match operand {
            Operand::Integer(value) => Arg::I64(value),
            Operand::Local(id) => Arg::Slot(self.locals[&id].0),
        }
    }

    /// A check of the stock nine-digit number envelope. If it declines, the
    /// projected local slots have not been updated by the pending operation.
    fn guarded(&mut self, arg: Arg, site: SiteId, ops: Vec<Op>, success: BlockId) -> BlockId {
        let ok = self.slot(Ty::Bool, SlotKind::Temp);
        let recover = self.block(None, vec![], Terminator::Resume { site });
        let upper = self.block(
            None,
            vec![Op::Compare {
                dst: ok,
                pred: Predicate::Le,
                lhs: arg,
                rhs: Arg::I64(BOUND),
            }],
            Terminator::Branch {
                test: Arg::Slot(ok),
                yes: success,
                no: recover,
            },
        );
        let mut ops = ops;
        ops.push(Op::Compare {
            dst: ok,
            pred: Predicate::Ge,
            lhs: arg,
            rhs: Arg::I64(-BOUND),
        });
        self.block(
            None,
            ops,
            Terminator::Branch {
                test: Arg::Slot(ok),
                yes: upper,
                no: recover,
            },
        )
    }
}

fn lower(
    body: &CodeBody,
    index: usize,
    kernel: &Kernel,
    plan: &Plan,
) -> Result<Lowered, &'static str> {
    let mut ir = Lowered {
        locals: BTreeMap::new(),
        host_reentry: None,
        #[cfg(feature = "primitive-bridge")]
        arithmetic: Vec::new(),
        program: Program {
            slots: vec![],
            inputs: vec![],
            sites: vec![],
            blocks: vec![],
            entry: BlockId(0),
        },
    };
    // Treat all touched locals (even one first assigned by the body) as
    // initialized integer live-ins. This is restrictive but never invents
    // a value for an unset variable or claims source-level liveness proof.
    for symbol in kernel.locals() {
        let native = plan
            .slot_for_symbol(symbol)
            .and_then(|slot| u32::try_from(slot).ok())
            .ok_or("local has no canonical plan slot")?;
        let slot = ir.slot(Ty::I64, SlotKind::Local);
        ir.locals.insert(symbol, (slot, native));
        if symbol != kernel.control {
            ir.program.inputs.push(slot);
        }
    }
    let control = ir.locals[&kernel.control].0;
    let init = ir.site(plan, index, Some(kernel.control))?;
    let sites = kernel
        .assignments
        .iter()
        .map(|stmt| ir.site(plan, stmt.instruction, None))
        .collect::<Result<Vec<_>, _>>()?;
    let latch = ir.site(plan, kernel.end, None)?;
    let exit = if kernel.end + 1 < body.instructions.len() {
        let site = ir.site(plan, kernel.end + 1, None)?;
        let block = ir.block(None, vec![], Terminator::Resume { site });
        ir.host_reentry = Some(block);
        block
    } else {
        ir.block(None, vec![], Terminator::Halt)
    };
    // Reserve the loop test so the latch can name it directly.
    let test = ir.block(None, vec![], Terminator::Halt);
    let mut next = ir.block(
        Some(latch),
        vec![Op::Add {
            dst: control,
            lhs: Arg::Slot(control),
            rhs: Arg::I64(kernel.step),
        }],
        Terminator::Jump(test),
    );

    for (stmt, site) in kernel.assignments.iter().zip(sites).rev() {
        let target = ir.locals[&stmt.target].0;
        next = match stmt.expr {
            Expr::Value(a) => {
                let src = ir.arg(a);
                ir.block(
                    Some(site),
                    vec![Op::Move { dst: target, src }],
                    Terminator::Jump(next),
                )
            }
            Expr::Binary(op, a, b) => {
                let lhs = ir.arg(a);
                let rhs = ir.arg(b);
                let dst = ir.slot(Ty::I64, SlotKind::Temp);
                let op = match op {
                    Operator::Plus => Op::Add { dst, lhs, rhs },
                    Operator::Subtract => Op::Sub { dst, lhs, rhs },
                    Operator::Multiply => Op::Mul { dst, lhs, rhs },
                    _ => return Err("unsupported arithmetic"),
                };
                let result = Arg::Slot(dst);
                let commit = ir.block(
                    Some(site),
                    vec![Op::Move {
                        dst: target,
                        src: result,
                    }],
                    Terminator::Jump(next),
                );
                // Every source operand is guaranteed to fit nine digits;
                // their products fit i64. Rounding, not i64 overflow, is the
                // refusal here, and the output hasn't reached the local yet.
                // Compute only no-fault private temps before the checkpoint.
                // A future host integration would have to discard/revalidate
                // them if an actual poll invalidated any operand assumption.
                let compute = ir.guarded(result, site, vec![op], commit);
                #[cfg(feature = "primitive-bridge")]
                ir.arithmetic.push(ArithmeticSite {
                    instruction: stmt.instruction,
                    compute,
                    commit,
                });
                compute
            }
        };
    }

    let within = ir.slot(Ty::Bool, SlotKind::Temp);
    ir.program.blocks[test.0] = Block {
        checkpoint: None,
        ops: vec![Op::Compare {
            dst: within,
            pred: Predicate::Le,
            lhs: Arg::Slot(control),
            rhs: Arg::I64(kernel.bound),
        }],
        end: Terminator::Branch {
            test: Arg::Slot(within),
            yes: next,
            no: exit,
        },
    };
    let mut entry = ir.block(
        Some(init),
        vec![Op::Move {
            dst: control,
            src: Arg::I64(kernel.initial),
        }],
        Terminator::Jump(test),
    );
    let inputs = ir.program.inputs.clone();
    for slot in inputs.into_iter().rev() {
        entry = ir.guarded(Arg::Slot(slot), init, vec![], entry);
    }
    ir.program.entry = entry;
    Ok(ir)
}

pub(crate) fn dump(
    out: &mut String,
    body: &CodeBody,
    symbols: &SymbolTable,
    source: &ProgramSource,
    plan: &Plan,
) -> Result<(), String> {
    for (index, instruction) in body.instructions.iter().enumerate() {
        let (InstructionKind::Do(header) | InstructionKind::Loop(header)) = &instruction.kind
        else {
            continue;
        };
        let line = source.line_of(instruction.clause_span.start);
        let _ = write!(out, "loop instruction={index} line={line}: ");
        let kernel = match recognise(body, symbols, index, header) {
            Ok(kernel) => kernel,
            Err(reason) => {
                let _ = writeln!(out, "rejected: {reason}");
                continue;
            }
        };
        let ir = match lower(body, index, &kernel, plan) {
            Ok(ir) => ir,
            Err(reason) => {
                let _ = writeln!(out, "rejected: {reason}");
                continue;
            }
        };
        ir.program.verify().map_err(|error| {
            format!("invalid primitive graph for instruction {index}, line {line}: {error:?}")
        })?;
        let _ = writeln!(out, "verified diagnostic graph");
        let _ = writeln!(
            out,
            "  host assumptions (not proved): NUMERIC DIGITS=9; no live tracing, hooks, traps \
             or activity switch; set integer input locals without aliases or exposure; exact \
             frame/location/roots and stock loop continuation not installed"
        );
        let _ = writeln!(
            out,
            "  source instruction/line map is metadata, not a poll schedule; resume blocks \
             charge no observe event. Runtime polls may invalidate speculative operands; a \
             host tier must revalidate or discard pre-checkpoint work before committing"
        );
        let _ = writeln!(
            out,
            "  control={} initial={} upper={} step={}",
            symbols.name(kernel.control),
            kernel.initial,
            kernel.bound,
            kernel.step
        );
        for (symbol, (slot, native)) in ir.locals {
            let _ = writeln!(
                out,
                "  local {} -> {:?}, canonical slot={native}",
                symbols.name(symbol),
                slot
            );
        }
        let _ = writeln!(
            out,
            "  entry={:?}, inputs={:?}",
            ir.program.entry, ir.program.inputs
        );
        for (id, site) in ir.program.sites.iter().enumerate() {
            let _ = writeln!(
                out,
                "  site {id}: instruction={} line={} projected={:?}",
                site.instruction, site.line, site.resume_locals
            );
        }
        if let Some(block) = ir.host_reentry {
            let _ = writeln!(
                out,
                "  normal host re-entry at {:?}: stock owns the next clause's checkpoint",
                block
            );
        }
        for (id, block) in ir.program.blocks.iter().enumerate() {
            let _ = writeln!(out, "  block {id}: checkpoint={:?}", block.checkpoint);
            for op in &block.ops {
                let _ = writeln!(out, "    {op:?}");
            }
            let _ = writeln!(out, "    {:?}", block.end);
        }
    }
    Ok(())
}

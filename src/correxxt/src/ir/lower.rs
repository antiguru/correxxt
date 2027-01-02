//! Short methods that can be evaluated without publishing a frame.
//! Keep the original chunk for its send sites. The only references a step
//! embeds are immediate constants, so it adds no heap roots.

use std::rc::Rc;

use correxxt_core::ObjRef;
use correxxt_parse::{
    CodeBody, InstructionKind, NodeKind, Operator, PrefixOp, SymbolId, SymbolTable, Use, UseTarget,
    VariableRef,
};

use super::effects::Effect;
use super::{Chunk, ConditionKeyword, Op, SendForm, UseArgOp};
use crate::eval::{self, SymbolRead};
use crate::run::{NameShape, ReturnKeyword, shape_of};
use crate::trace::ChunkTrace;
use crate::value::PieceSlot;

pub(crate) const REGISTERS: usize = 8;
pub(crate) const MAX_ARGS: usize = 4;

pub(crate) struct Recipe {
    /// Every position must be present, even for a non-strict signature.
    pub(crate) arity: usize,
    pub(crate) clauses: u32,
    pub(crate) chunk: Rc<Chunk>,
    pub(crate) ops: Box<[Step]>,
    pub(crate) result: usize,
}

/// Each expression writes each destination once. An argument pushed before
/// another argument's nested send keeps the value its register held then.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
    Class {
        dst: u8,
        site: u32,
    },
    Not {
        dst: u8,
        src: u8,
    },
    /// The true path ends in Answer or Decline. The false path skips it.
    Branch {
        src: u8,
        otherwise: u8,
    },
    Answer {
        src: u8,
    },
    Decline,
    Receiver {
        dst: u8,
    },
    Arg {
        dst: u8,
        index: u8,
    },
    Field {
        dst: u8,
        name: SymbolId,
    },
    Literal {
        dst: u8,
        value: ObjRef,
    },
    Binary {
        dst: u8,
        op: Operator,
        lhs: u8,
        rhs: u8,
    },
    Send {
        dst: u8,
        site: u32,
        recv: u8,
        args: [u8; MAX_ARGS],
        argc: u8,
    },
}

/// Lower a settled chunk of the given method. The expression comes entirely
/// from the register stream. EXPOSE and USE ARG index their binding metadata
/// in the original instruction, just as they do in the driver.
pub(crate) fn lower(body: &CodeBody, symbols: &SymbolTable, chunk: Rc<Chunk>) -> Option<Recipe> {
    if !chunk.settled() || chunk.trace() != ChunkTrace::OFF {
        return None;
    }
    let clauses = body.instructions.len();
    if !(1..=6).contains(&clauses) {
        return None;
    }
    let mut bindings = Bindings::default();
    for at in 0..clauses {
        let ops = clause(&chunk, at, chunk.op_at(at)?)?;
        let (steps, result, common) = if at + 1 == clauses {
            let (steps, result) = bindings.answer(ops, &chunk, symbols)?;
            (steps, result, clauses)
        } else if let [
            expression @ ..,
            Op::ConditionJump {
                index,
                reg,
                keyword: ConditionKeyword::If,
                target,
            },
        ] = ops
        {
            // Accept exactly IF expression THEN RETURN a followed by RETURN b.
            // The false edge skips EndBranch. The true return cannot fall through.
            if clauses != at + 4
                || usize::try_from(*index).ok()? != at
                || !matches!(body.instructions[at + 1].kind, InstructionKind::Then)
                || !clause(&chunk, at + 1, chunk.op_at(at + 1)?)?.is_empty()
                || !matches!(
                    chunk.ops_in(chunk.op_at(at + 3)?, *target)?,
                    [Op::EndBranch]
                )
            {
                return None;
            }
            let (mut prefix, src) = bindings.expression(expression, *reg, &chunk, symbols)?;
            // Require a read of every exposed variable before the split so an
            // absent field cannot be hidden by the choice of return arm.
            bindings.check_fields(&prefix)?;
            let yes = bindings.answer(
                clause(&chunk, at + 2, chunk.op_at(at + 2)?)?,
                &chunk,
                symbols,
            );
            let no = bindings.answer(clause(&chunk, at + 3, *target)?, &chunk, symbols);
            if yes.is_none() && no.is_none() {
                return None;
            }
            let otherwise =
                u8::try_from(prefix.len() + 2 + yes.as_ref().map_or(0, |a| a.0.len())).ok()?;
            prefix.push(Step::Branch { src, otherwise });
            if let Some((ops, src)) = yes {
                prefix.extend(ops);
                prefix.push(Step::Answer { src });
            } else {
                prefix.push(Step::Decline);
            }
            let result = if let Some((ops, src)) = no {
                prefix.extend(ops);
                src
            } else {
                prefix.push(Step::Decline);
                0
            };
            // Count IF and the selected RETURN. Only the true edge enters THEN.
            (prefix, result, at + 2)
        } else {
            bindings.bind(body, symbols, at, ops)?;
            continue;
        };
        bindings.check_fields(&steps)?;
        return Some(Recipe {
            arity: bindings.args.len(),
            clauses: u32::try_from(common).ok()?,
            chunk,
            result: usize::from(result),
            ops: steps.into_boxed_slice(),
        });
    }
    None
}

fn clause(chunk: &Chunk, at: usize, start: u32) -> Option<&[Op]> {
    let stop = chunk.op_at(at + 1)?;
    let (header, ops) = chunk.ops_in(start, stop)?.split_first()?;
    let (Op::Clause { index, end } | Op::CallingClause { index, end }) = *header else {
        return None;
    };
    (usize::try_from(index).ok()? == at && end == stop).then_some(ops)
}

#[derive(Default)]
struct Bindings {
    fields: Vec<SymbolId>,
    args: Vec<SymbolId>,
}

impl Bindings {
    fn check_fields(&self, ops: &[Step]) -> Option<()> {
        self.fields
            .iter()
            .all(|field| {
                ops.iter()
                    .any(|op| matches!(op, Step::Field { name, .. } if name == field))
            })
            .then_some(())
    }

    fn answer(&self, ops: &[Op], chunk: &Chunk, symbols: &SymbolTable) -> Option<(Vec<Step>, u8)> {
        let [
            expression @ ..,
            Op::Return {
                src: Some(src),
                keyword: ReturnKeyword::Return,
                ..
            },
        ] = ops
        else {
            return None;
        };
        self.expression(expression, *src, chunk, symbols)
    }

    fn expression(
        &self,
        ops: &[Op],
        src: u16,
        chunk: &Chunk,
        symbols: &SymbolTable,
    ) -> Option<(Vec<Step>, u8)> {
        let mut values = Values::default();
        for op in ops {
            values.emit(op, chunk, symbols, self)?;
        }
        let result = values.read(src)?;
        if !values.pending.is_empty() {
            return None;
        }
        if let Some(value) = folded(ops, &values.ops, result) {
            values.ops.clear();
            values.ops.push(Step::Literal { dst: 0, value });
            return Some((values.ops, 0));
        }
        Some((values.ops, result))
    }

    fn bind(
        &mut self,
        body: &CodeBody,
        symbols: &SymbolTable,
        at: usize,
        ops: &[Op],
    ) -> Option<()> {
        let simple = |id| {
            let name = symbols.name(id);
            shape_of(name.as_bytes()) == NameShape::Simple
                && !matches!(name, "SELF" | "SUPER" | "SIGL" | "RC" | "RESULT")
        };
        match (&body.instructions.get(at)?.kind, ops) {
            (InstructionKind::Expose { variables }, [Op::Expose { .. }]) if at == 0 => {
                if variables.is_empty() || variables.len() > REGISTERS {
                    return None;
                }
                for variable in variables {
                    let VariableRef::Direct(name) = *variable else {
                        return None;
                    };
                    if !simple(name) || self.fields.contains(&name) {
                        return None;
                    }
                    self.fields.push(name);
                }
            }
            (InstructionKind::Use(using), _) if self.args.is_empty() => {
                let Use::Arg {
                    strict, targets, ..
                } = using.as_ref()
                else {
                    return None;
                };
                let binds = match (strict, ops) {
                    (true, [Op::UseArg(UseArgOp::CheckCount), rest @ ..]) => rest,
                    (false, rest) => rest,
                    _ => return None,
                };
                if !(1..=MAX_ARGS).contains(&targets.len()) || binds.len() != targets.len() {
                    return None;
                }
                for (bind, target) in binds.iter().zip(targets) {
                    let Op::UseArg(UseArgOp::Bind { slot, skip: 0 }) = *bind else {
                        return None;
                    };
                    let Some(UseTarget {
                        target,
                        alias: false,
                        default: None,
                    }) = target
                    else {
                        return None;
                    };
                    let NodeKind::Variable(name) = *body.exprs.node(*target).kind() else {
                        return None;
                    };
                    // Binding an exposed target writes the receiver's pool.
                    if usize::from(slot) != self.args.len()
                        || !simple(name)
                        || self.fields.contains(&name)
                        || self.args.contains(&name)
                    {
                        return None;
                    }
                    self.args.push(name);
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(Default)]
struct Values {
    registers: [Option<u8>; REGISTERS],
    pending: Vec<u8>,
    ops: Vec<Step>,
}

impl Values {
    fn read(&self, reg: u16) -> Option<u8> {
        *self.registers.get(usize::from(reg))?
    }

    fn emit(
        &mut self,
        op: &Op,
        chunk: &Chunk,
        symbols: &SymbolTable,
        names: &Bindings,
    ) -> Option<()> {
        if let Op::PushArg { src } = *op {
            self.pending.push(self.read(src)?);
            return Some(());
        }
        if self.ops.len() >= REGISTERS {
            return None;
        }
        let dst = u8::try_from(self.ops.len()).ok()?;
        let literal = |bytes: &[u8]| {
            let value = crate::value::canonical_small_int(bytes)
                .and_then(ObjRef::small_int)
                .or_else(|| ObjRef::inline_text(bytes))?;
            Some(Step::Literal { dst, value })
        };
        let (reg, step) = match *op {
            Op::Const { dst: reg, konst } => (reg, literal(chunk.konst(konst)?)?),
            Op::LoadConstant { dst: reg, symbol } => {
                (reg, literal(symbols.name(symbol).as_bytes())?)
            }
            Op::Load {
                dst: reg,
                symbol,
                read: SymbolRead::Environment,
                at,
            } => {
                let step = match eval::constant_environment_symbol(symbols.name(symbol)) {
                    Some(value) => Step::Literal { dst, value },
                    None => Step::Class {
                        dst,
                        site: u32::try_from(at.resolved()?).ok()?,
                    },
                };
                (reg, step)
            }
            Op::Prefix {
                op: PrefixOp::Not,
                src,
                dst: reg,
            } => (
                reg,
                Step::Not {
                    dst,
                    src: self.read(src)?,
                },
            ),
            Op::Load {
                dst: reg,
                symbol,
                read: SymbolRead::Simple,
                ..
            } => {
                let step = if symbols.name(symbol) == "SELF" {
                    Step::Receiver { dst }
                } else if names.fields.contains(&symbol) {
                    Step::Field { dst, name: symbol }
                } else {
                    let arg = names.args.iter().position(|&id| symbol == id)?;
                    Step::Arg {
                        dst,
                        index: u8::try_from(arg).ok()?,
                    }
                };
                (reg, step)
            }
            Op::Arith {
                dst: reg,
                op,
                lhs,
                rhs,
                ..
            }
            | Op::Binary {
                dst: reg,
                op,
                lhs,
                rhs,
                ..
            } if !eval::is_concatenation(op) => {
                let lhs = self.read(lhs)?;
                let rhs = self.read(rhs)?;
                (reg, Step::Binary { dst, op, lhs, rhs })
            }
            Op::Send {
                dst: reg,
                site,
                recv,
                argc,
                form: SendForm::Value,
            } => {
                chunk.send_name(site)?;
                let recv = self.read(recv)?;
                let mut args = [0; MAX_ARGS];
                let start = self.pending.len().checked_sub(usize::from(argc))?;
                args.get_mut(..usize::from(argc))?
                    .copy_from_slice(&self.pending[start..]);
                self.pending.truncate(start);
                let argc = u8::try_from(argc).ok()?;
                (
                    reg,
                    Step::Send {
                        dst,
                        site,
                        recv,
                        args,
                        argc,
                    },
                )
            }
            _ => return None,
        };
        *self.registers.get_mut(usize::from(reg))? = Some(dst);
        self.ops.push(step);
        Some(())
    }
}

/// Collapse an entire expression only when every original op is accounted
/// for. In particular, PushArg has no step of its own and a Load can lower
/// to a literal. A successful fold needs neither heap objects nor NUMERIC
/// settings (r[expr.comparison.strict], r[expr.logical.value]).
fn folded(ops: &[Op], steps: &[Step], result: u8) -> Option<ObjRef> {
    if steps.len() < 2 || steps.len() != ops.len() {
        return None;
    }
    let mut constants = [None; REGISTERS];
    for (op, step) in ops.iter().zip(steps) {
        let (dst, value) = match (op.effect(), *step) {
            (Effect::Literal, Step::Literal { dst, value }) => (dst, value),
            (Effect::Operator, Step::Not { dst, src }) => {
                let operand = constants[usize::from(src)]?;
                (
                    dst,
                    eval::logical(!eval::truth_without_conversion(operand)?),
                )
            }
            (Effect::Operator, Step::Binary { dst, op, lhs, rhs }) => {
                let left = constants[usize::from(lhs)]?;
                let right = constants[usize::from(rhs)]?;
                let value = if eval::is_strict_compare(op) {
                    eval::logical(correxxt_num::compare_strings(
                        PieceSlot::new().handle_bytes(left)?,
                        PieceSlot::new().handle_bytes(right)?,
                        eval::compare_op(op),
                    ))
                } else {
                    eval::quick_logic(op, left, right)?
                };
                (dst, value)
            }
            _ => return None,
        };
        constants[usize::from(dst)] = Some(value);
    }
    constants[usize::from(result)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{BodyKind, Plan};
    use correxxt_parse::{DirectiveKind, parse_program};

    fn method(source: &str) -> Option<Recipe> {
        let source = format!("::class sample\n::method combine\n{source}\n");
        let program = parse_program(source.into_bytes()).expect("test method parses");
        let body = program
            .directives
            .iter()
            .find_map(|d| match &d.kind {
                DirectiveKind::Method(method) => method.body.as_deref(),
                _ => None,
            })
            .expect("method body");
        let plan = Plan::build(
            body,
            &program.symbols,
            Some(&program.source),
            BodyKind::Method,
        );
        let chunk = crate::ir::compile(body, &program.symbols, &plan, ChunkTrace::OFF)
            .expect("test method compiles");
        lower(body, &program.symbols, Rc::new(chunk))
    }

    #[test]
    fn folding_a_condition_keeps_its_clause_and_both_landings() {
        let recipe = method(r"if \('01' == 1) & 1 then return 'a' == 'a '; return 5")
            .expect("literal condition and arms");
        assert_eq!(recipe.clauses, 2);
        assert_eq!(recipe.result, 0);
        let [
            Step::Literal {
                dst: 0,
                value: test,
            },
            Step::Branch {
                src: 0,
                otherwise: 4,
            },
            Step::Literal {
                dst: 0,
                value: answer,
            },
            Step::Answer { src: 0 },
            Step::Literal { dst: 0, .. },
        ] = &*recipe.ops
        else {
            panic!("unexpected steps: {:?}", recipe.ops)
        };
        assert_eq!(*test, eval::LOGICAL_TRUE);
        assert_eq!(*answer, eval::LOGICAL_FALSE);
    }

    #[test]
    fn a_fold_must_preserve_errors_and_numeric_settings() {
        let invalid = method(r"return \'01'").expect("the logical guard can decline");
        assert!(matches!(invalid.ops.last(), Some(Step::Not { .. })));
        let sum = method("return 9 + 1").expect("arithmetic stays guarded");
        assert!(matches!(sum.ops.last(), Some(Step::Binary { .. })));
        let variable = method("use arg a; return a == 1").expect("guard the operand");
        assert!(matches!(variable.ops.last(), Some(Step::Binary { .. })));
    }

    #[test]
    fn literal_steps_cannot_hide_observable_operations_in_the_stream() {
        let steps = [
            Step::Literal {
                dst: 0,
                value: eval::LOGICAL_TRUE,
            },
            Step::Not { dst: 1, src: 0 },
        ];
        let negate = || Op::Prefix {
            op: PrefixOp::Not,
            src: 0,
            dst: 0,
        };
        let blocked = |op| folded(&[op, negate()], &steps, 1);
        assert!(blocked(Op::TraceLiteral { src: 0 }).is_none());
        assert!(blocked(Op::Expose { index: 0 }).is_none());
        assert!(
            blocked(Op::Store {
                index: 0,
                at: super::super::PlanSlot::of(0),
                src: 0,
                shared: false,
            })
            .is_none()
        );
        assert!(blocked(Op::Exec { index: 0 }).is_none());
        assert!(
            folded(
                &[
                    Op::Const { dst: 0, konst: 0 },
                    Op::PushArg { src: 0 },
                    negate(),
                ],
                &steps,
                1
            )
            .is_none()
        );
    }

    #[test]
    fn the_outer_send_keeps_its_first_argument_across_the_inner_send() {
        let recipe =
            method("expose helper; use strict arg a,b; return self~pair(a,helper~scale(b+1))")
                .expect("two ordinary sends");
        assert_eq!(recipe.arity, 2);
        assert_eq!(recipe.clauses, 3);
        assert_eq!(recipe.result, 7);
        let [
            Step::Receiver { dst: 0 },
            Step::Arg { dst: 1, index: 0 },
            Step::Field { dst: 2, .. },
            Step::Arg { dst: 3, index: 1 },
            Step::Literal { dst: 4, value },
            Step::Binary {
                dst: 5,
                op: Operator::Plus,
                lhs: 3,
                rhs: 4,
            },
            Step::Send {
                dst: 6,
                site: inner,
                recv: 2,
                args: [5, ..],
                argc: 1,
            },
            Step::Send {
                dst: 7,
                site: outer,
                recv: 0,
                args: [1, 6, ..],
                argc: 2,
            },
        ] = &*recipe.ops
        else {
            panic!("unexpected steps: {:?}", recipe.ops)
        };
        assert_eq!(Some(*value), ObjRef::small_int(1));
        assert_eq!(recipe.chunk.send_name(*inner), Some(&b"SCALE"[..]));
        assert_eq!(recipe.chunk.send_name(*outer), Some(&b"PAIR"[..]));
    }

    #[test]
    fn binding_an_exposed_target_would_mutate_the_receiver() {
        assert!(method("expose width; use arg width; return width").is_none());
        let recipe = method("expose width; use arg other; return width == other")
            .expect("only reads the field");
        assert!(matches!(
            recipe.ops.last(),
            Some(Step::Binary {
                op: Operator::StrictEqual,
                ..
            })
        ));
    }

    #[test]
    fn condition_arms_have_separate_register_maps_and_one_real_landing() {
        let recipe = method("use arg flag, n; if flag then return n + 1; return n - 1")
            .expect("both arms lower");
        assert_eq!(recipe.clauses, 3);
        assert!(matches!(
            &*recipe.ops,
            [
                Step::Arg { index: 0, .. },
                Step::Branch {
                    src: 0,
                    otherwise: 6
                },
                Step::Arg { index: 1, dst: 0 },
                Step::Literal { .. },
                Step::Binary {
                    op: Operator::Plus,
                    ..
                },
                Step::Answer { src: 2 },
                Step::Arg { index: 1, dst: 0 },
                Step::Literal { .. },
                Step::Binary {
                    op: Operator::Subtract,
                    ..
                }
            ]
        ));
        assert_eq!(recipe.result, 2);
        assert!(method("use arg a,b; if a,b then return 1; return 0").is_none());
        assert!(method("expose x; use arg a; if a then return x; return 0").is_none());
    }

    #[test]
    fn a_scoped_send_can_only_run_on_ordinary_entry() {
        let recipe = method("use arg f; if f then return 1; return self~other:super(f)")
            .expect("true arm can run");
        assert!(matches!(recipe.ops.last(), Some(Step::Decline)));
        let recipe = method("use arg f; if f then return self~other:super(f); return 2")
            .expect("false arm can run");
        assert!(matches!(recipe.ops[2], Step::Decline));
    }

    #[test]
    fn missing_arguments_are_not_values() {
        assert!(method("return self~pair(,1)").is_none());
    }

    #[test]
    fn an_alias_can_require_a_runtime_check_even_if_it_goes_unread() {
        assert!(method("use arg >alias, value; return value").is_none());
    }
}

//! Paths a started method can finish without a worker. A missing answer
//! always means ordinary dispatch from the beginning. No prefix of the
//! method has executed, even if the selected branch calls native code.
use super::{Chunk, ConditionKeyword, Op, ReturnKeyword, SymbolRead, UseArgOp};
use crate::builtin::{self, Affinity, LocalResult, Unary};
use crate::run::{NameShape, shape_of};
use crate::trace::ChunkTrace;
use correxxt_core::{Decoded, ObjRef};
use correxxt_parse::{CodeBody, InstructionKind, NodeKind, SymbolId, SymbolTable, Use, UseTarget};

/// Bound call depth independently of the byte budget. A series of LENGTHs
/// or calls on an empty string can do work without scanning any bytes.
const MAX_CALLS: usize = 8;

/// In evaluation order, with the unused suffix empty. A plan can copy
/// this alongside an argument index without allocating on each send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Calls([Option<Unary>; MAX_CALLS]);

impl Calls {
    fn apply(self, bytes: &[u8]) -> Option<LocalResult> {
        let first = self.0[0]?;
        if self.0[1].is_none() {
            return first.answer(bytes);
        }
        let mut budget = builtin::WorkBudget::default();
        let mut value = first.answer_in(bytes, &mut budget)?;
        let mut slot = crate::value::PieceSlot::new();
        for op in &self.0[1..] {
            let Some(op) = op else { break };
            let input = match &value {
                LocalResult::Text(bytes) => bytes.as_slice(),
                LocalResult::Immediate(handle) => slot.handle_bytes(*handle)?,
            };
            value = op.answer_in(input, &mut budget)?;
        }
        Some(value)
    }
}

/// Store the argument position in the plan. The argument itself may be a
/// different kind of object on the next send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Fixed(LocalResult),
    Apply(Calls, usize),
}

impl Answer {
    pub(crate) fn value(
        self,
        interp: &mut crate::Interp,
        args: &[Option<ObjRef>],
    ) -> Option<LocalResult> {
        match self {
            Self::Fixed(value) => Some(value),
            Self::Apply(calls, slot) => {
                let arg = args[slot]?;
                // No required-string conversion and no rendering an uncached
                // number. Either would need the real method activation.
                if !interp.plain_string(arg) {
                    return None;
                }
                if matches!(arg.decode(), Decoded::Heap { .. }) {
                    return calls.apply(interp.try_text(arg)?);
                }
                calls.apply(interp.render(arg).text(interp))
            }
        }
    }
}

/// A short sequence of tests on arguments, each with a return on its
/// true edge. Literal results are cached as immediates or owned bytes.
#[derive(Debug)]
pub(crate) struct ReturnPlan {
    arity: usize,
    branches: Box<[(usize, Option<Answer>)]>,
    otherwise: Option<Answer>,
}

impl ReturnPlan {
    /// Check the compiled control flow, including the false landing. Only
    /// inspect the bindings the IR indexes back into the source body for.
    pub(crate) fn build(body: &CodeBody, symbols: &SymbolTable, chunk: &Chunk) -> Option<Self> {
        if chunk.trace() != ChunkTrace::OFF {
            return None;
        }
        if body.instructions.len() == 1 {
            return Some(Self {
                arity: 0,
                branches: Box::default(),
                otherwise: Some(answer(body, chunk, symbols, &[], 0, chunk.op_at(0)?)?),
            });
        }
        let binding = body.instructions.first()?;
        let InstructionKind::Use(using) = &binding.kind else {
            return None;
        };
        let Use::Arg {
            targets, strict, ..
        } = using.as_ref()
        else {
            return None;
        };
        if !(1..=4).contains(&targets.len()) {
            return None;
        }
        let binds = match (strict, clause(chunk, 0, chunk.op_at(0)?)?) {
            (true, [Op::UseArg(UseArgOp::CheckCount), rest @ ..]) => rest,
            (false, rest) => rest,
            _ => return None,
        };
        if targets.len() != binds.len() {
            return None;
        }
        let mut names = Vec::with_capacity(targets.len());
        for (target, op) in targets.iter().zip(binds) {
            let Op::UseArg(UseArgOp::Bind { slot, skip: 0 }) = *op else {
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
            let NodeKind::Variable(id) = *body.exprs.node(*target).kind() else {
                return None;
            };
            let name = symbols.name(id);
            if usize::from(slot) != names.len()
                || names.contains(&id)
                || shape_of(name.as_bytes()) != NameShape::Simple
                || matches!(name, "SELF" | "SUPER" | "SIGL" | "RC" | "RESULT")
            {
                return None;
            }
            names.push(id);
        }
        // Bound the work between request polls as well as the plan size.
        let mut branches = Vec::new();
        let mut at = 1;
        let mut start = chunk.op_at(at)?;
        while at + 1 < body.instructions.len() {
            let [
                Op::Load {
                    dst,
                    symbol,
                    read: SymbolRead::Simple,
                    ..
                },
                echoes @ ..,
                Op::ConditionJump {
                    index,
                    reg,
                    keyword: ConditionKeyword::If,
                    target,
                },
            ] = clause(chunk, at, start)?
            else {
                return None;
            };
            if branches.len() == 4
                || usize::try_from(*index).ok()? != at
                || dst != reg
                || !matches!(echoes, [] | [Op::TraceRead { .. }])
                || !matches!(body.instructions.get(at + 1)?.kind, InstructionKind::Then)
                || !clause(chunk, at + 1, chunk.op_at(at + 1)?)?.is_empty()
                || !matches!(
                    chunk.ops_in(chunk.op_at(at + 3)?, *target)?,
                    [Op::EndBranch]
                )
            {
                return None;
            }
            let test = names.iter().position(|id| id == symbol)?;
            let yes = answer(body, chunk, symbols, &names, at + 2, chunk.op_at(at + 2)?);
            branches.push((test, yes));
            at += 3;
            start = *target;
        }
        let otherwise = answer(body, chunk, symbols, &names, at, start);
        if otherwise.is_none() && branches.iter().all(|(_, value)| value.is_none()) {
            return None;
        }
        Some(Self {
            arity: names.len(),
            branches: branches.into_boxed_slice(),
            otherwise,
        })
    }

    pub(crate) fn select(&self, args: &[Option<ObjRef>]) -> Option<(Answer, u32)> {
        if args.len() != self.arity || args.iter().any(Option::is_none) {
            return None;
        }
        // USE ARG and the selected RETURN, plus each IF and any THEN.
        let mut clauses = if self.arity == 0 { 1 } else { 2 };
        for (test, yes) in &self.branches {
            clauses += 1;
            if crate::eval::truth_without_conversion(args[*test]?)? {
                return Some((yes.clone()?, clauses + 1));
            }
        }
        Some((self.otherwise.clone()?, clauses))
    }
}

/// A switchable chunk keeps trace echoes even when tracing is off. The
/// scheduler checks for requests and a sufficient clause budget on each
/// selection, so no boundary can enable those echoes during this return.
fn clause(chunk: &Chunk, at: usize, start: u32) -> Option<&[Op]> {
    let stop = chunk.op_at(at + 1)?;
    let [
        Op::Clause { index, end } | Op::CallingClause { index, end },
        ops @ ..,
    ] = chunk.ops_in(start, stop)?
    else {
        return None;
    };
    if usize::try_from(*index).ok()? != at || *end != stop {
        return None;
    }
    Some(match ops {
        [Op::TraceClause { .. }, rest @ ..] => rest,
        _ => ops,
    })
}

/// Follow one load through unqualified unary calls into RETURN. Every
/// argument must come directly from the preceding result, and every site
/// must resolve to a fixed builtin even if its input is a literal.
fn unary_calls<'a>(
    body: &CodeBody,
    symbols: &SymbolTable,
    chunk: &'a Chunk,
    at: usize,
    start: u32,
) -> Option<(Calls, &'a Op)> {
    let [
        load,
        ops @ ..,
        Op::Return {
            src: Some(result),
            keyword: ReturnKeyword::Return,
            ..
        },
    ] = clause(chunk, at, start)?
    else {
        return None;
    };
    let mut register = match load {
        Op::Const { dst, .. }
        | Op::LoadConstant { dst, .. }
        | Op::Load {
            dst,
            read: SymbolRead::Simple,
            ..
        } => dst,
        _ => return None,
    };
    let (echoes, mut rest) = match ops {
        [Op::TraceLiteral { .. } | Op::TraceRead { .. }, rest @ ..] => (true, rest),
        _ => (false, ops),
    };
    let code = crate::Code {
        body,
        symbols,
        plan: None,
    };
    let mut calls = Calls([None; MAX_CALLS]);
    for entry in &mut calls.0 {
        let (src, call, tail) = match (echoes, rest) {
            (false, [Op::PushArg { src }, call, tail @ ..])
            | (
                true,
                [
                    Op::PushArg { src },
                    Op::TraceArgument { .. },
                    call,
                    Op::TraceFunction { .. },
                    tail @ ..,
                ],
            ) => (src, call, tail),
            _ => return None,
        };
        if register != src {
            return None;
        }
        let Op::CallArgs {
            node, argc: 1, dst, ..
        } = call
        else {
            return None;
        };
        let NodeKind::Call { target, .. } = *body.exprs.node(*node).kind() else {
            return None;
        };
        let (name, search_labels) = crate::eval::call_target_name(&code, target);
        if search_labels && body.labels.contains_key(name) {
            return None;
        }
        let Affinity::Unary(op) = builtin::affinity(builtin::resolve(name)?) else {
            return None;
        };
        *entry = Some(op);
        if tail.is_empty() {
            return (dst == result).then_some((calls, load));
        }
        register = dst;
        rest = tail;
    }
    None
}

fn literal<'a>(load: &Op, chunk: &'a Chunk, symbols: &'a SymbolTable) -> Option<&'a [u8]> {
    match *load {
        Op::Const { konst, .. } => chunk.konst(konst),
        Op::LoadConstant { symbol, .. } => Some(symbols.name(symbol).as_bytes()),
        _ => None,
    }
}

fn answer(
    body: &CodeBody,
    chunk: &Chunk,
    symbols: &SymbolTable,
    names: &[SymbolId],
    at: usize,
    start: u32,
) -> Option<Answer> {
    if let Some((calls, load)) = unary_calls(body, symbols, chunk, at, start) {
        if let Op::Load { symbol, .. } = load {
            return Some(Answer::Apply(
                calls,
                names.iter().position(|id| id == symbol)?,
            ));
        }
        return calls
            .apply(literal(load, chunk, symbols)?)
            .map(Answer::Fixed);
    }
    if names.is_empty() {
        return None;
    }
    let [
        load,
        echoes @ ..,
        Op::Return {
            src: Some(src),
            keyword: ReturnKeyword::Return,
            ..
        },
    ] = clause(chunk, at, start)?
    else {
        return None;
    };
    if !matches!(load, Op::Const { dst, .. } | Op::LoadConstant { dst, .. } if dst == src) {
        return None;
    }
    let bytes = literal(load, chunk, symbols)?;
    if !matches!(echoes, [] | [Op::TraceLiteral { .. }]) {
        return None;
    }
    crate::value::canonical_small_int(bytes)
        .and_then(ObjRef::small_int)
        .or_else(|| ObjRef::inline_text(bytes))
        .map(LocalResult::Immediate)
        .map(Answer::Fixed)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{BodyKind, Plan};

    fn build(source: &str, switchable: bool) -> Option<ReturnPlan> {
        let program =
            correxxt_parse::parse_program(format!("::method m unguarded\n{source}\n").into_bytes())
                .expect("method parses");
        let body = crate::activation::body_of(&program, Some(0))?;
        let plan = Plan::build(
            body,
            &program.symbols,
            Some(&program.source),
            BodyKind::Method,
        );
        let compile = if switchable {
            crate::ir::compile_unsettled
        } else {
            crate::ir::compile
        };
        let chunk =
            compile(body, &program.symbols, &plan, ChunkTrace::OFF).expect("method compiles");
        ReturnPlan::build(body, &program.symbols, &chunk)
    }

    #[test]
    fn fixed_unary_calls_respect_the_target_and_argument_shape() {
        for switchable in [false, true] {
            for source in ["return length('a b')", "return 'LENGTH'(123)"] {
                let plan = build(source, switchable).expect("fixed builtin");
                assert_eq!(
                    plan.select(&[]),
                    Some((
                        Answer::Fixed(LocalResult::Immediate(ObjRef::small_int(3).expect("small"))),
                        1
                    ))
                );
            }
            for source in [
                "return time()",
                "return 'length'('abc')",
                "return length(worker())",
                "return upper('a', 2)",
                "return abs(1)",
                "return length('abc') + 1",
                "return reverse(copies('x', 10))",
            ] {
                assert!(build(source, switchable).is_none(), "{source}");
            }
        }
    }

    /// Exercise both sides of every local operation. The inner result is
    /// also valid as a binary or hexadecimal argument for the outer call.
    #[test]
    fn all_local_pairs_agree_with_ordinary_dispatch() {
        let mut interp = crate::Interp::new();
        let unary: Vec<_> = correxxt_inventory::builtins::NAMES
            .iter()
            .filter_map(|&name| {
                let target = builtin::resolve(name.as_bytes())?;
                let Affinity::Unary(op) = builtin::affinity(target) else {
                    return None;
                };
                Some((name, target, op))
            })
            .collect();
        for &(inner, first, op) in &unary {
            let input = match op {
                Unary::C2x => b"\x11".as_slice(),
                Unary::X2c => b"31",
                _ => b"1",
            };
            let arg = ObjRef::inline_text(input);
            let intermediate = builtin::run(&mut interp, inner.as_bytes(), first, &[arg])
                .expect("valid inner call");
            for &(outer, second, _) in &unary {
                let source = format!("use arg x; return {outer}({inner}(x))");
                let expected =
                    builtin::run(&mut interp, outer.as_bytes(), second, &[Some(intermediate)])
                        .expect("valid outer call");
                for switchable in [false, true] {
                    let plan = build(&source, switchable).unwrap_or_else(|| panic!("{source}"));
                    let (answer, _) = plan.select(&[arg]).expect("selected");
                    let result = answer.value(&mut interp, &[arg]).expect("local");
                    let actual = result.finish(&mut interp);
                    let expected = interp.render(expected);
                    assert_eq!(
                        interp.render(actual).text(&interp),
                        expected.text(&interp),
                        "{source}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_same_plan_rechecks_each_argument_before_answering() {
        let mut interp = crate::Interp::new();
        let yes = ObjRef::small_int(1);
        let no = ObjRef::small_int(0);
        let long = interp.text(&[b'a'; 4097]);
        for switchable in [false, true] {
            let plan = build(
                "use strict arg a,b; if a then return upper(b); return length(b)",
                switchable,
            )
            .expect("two builtin arms");
            let check = |interp: &mut crate::Interp, args: &[Option<ObjRef>]| {
                let (answer, clauses) = plan.select(args)?;
                Some((answer.value(interp, args)?.finish(interp), clauses))
            };
            assert_eq!(check(&mut interp, &[yes, Some(long)]), None);
            assert_eq!(
                check(&mut interp, &[no, Some(long)]),
                Some((ObjRef::small_int(4097).expect("small"), 3))
            );
            assert_eq!(
                check(&mut interp, &[yes, ObjRef::inline_text(b"xY")]),
                Some((ObjRef::inline_text(b"XY").expect("inline"), 4))
            );
            assert_eq!(check(&mut interp, &[no, None]), None);
            assert_eq!(check(&mut interp, &[no, Some(ObjRef::NIL)]), None);
            for source in [
                "use arg a; return length(b)",
                "use arg a; return length(a~string)",
                "use arg a; return length(a,1)",
                "use arg a; return length(a || a)",
                "use arg a; return worker(a)",
            ] {
                assert!(build(source, switchable).is_none(), "{source}");
            }
        }
    }

    #[test]
    fn chained_returns_use_each_result_as_the_next_argument() {
        let mut interp = crate::Interp::new();
        for switchable in [false, true] {
            let literal = build("return reverse(length('abcdefghijkl'))", switchable)
                .expect("numeric intermediate");
            assert_eq!(
                literal.select(&[]),
                Some((
                    Answer::Fixed(LocalResult::Immediate(
                        ObjRef::inline_text(b"21").expect("small"),
                    )),
                    1
                ))
            );
            let plan = build("use arg x; return upper(strip(x2c(x)))", switchable)
                .expect("plain argument");
            let mut run = |bytes: &[u8]| {
                let args = [Some(interp.text(bytes))];
                let (answer, _) = plan.select(&args)?;
                answer.value(&mut interp, &args)
            };
            assert_eq!(run(b"20GG20"), None);
            assert_eq!(
                run(b"2061622020"),
                Some(LocalResult::Immediate(
                    ObjRef::inline_text(b"AB").expect("small")
                ))
            );
            assert_eq!(
                run(b"2020"),
                Some(LocalResult::Immediate(
                    ObjRef::inline_text(b"").expect("empty")
                ))
            );
            assert_eq!(run(b"21Q0"), None);
            for source in [
                "use arg x; return upper(worker(x))",
                "use arg x; return worker(upper(x))",
                "use arg x; return upper(lower(x,2))",
                "use arg x; return upper(strip(x) || x)",
                "use arg x; return upper('strip'(x))",
                "use arg x; return upper(strip(y))",
                "return length(x2c('QQ'))",
            ] {
                assert!(build(source, switchable).is_none(), "{source}");
            }
        }
    }

    #[test]
    fn each_send_shares_one_budget_across_all_calls() {
        let mut interp = crate::Interp::new();
        let bytes = vec![b'a'; builtin::WORK_LIMIT / 2 + 1];
        let full = [Some(interp.text(&bytes))];
        let half = [Some(interp.text(&bytes[..bytes.len() - 1]))];
        for switchable in [false, true] {
            let single = build("use arg x; return upper(x)", switchable).expect("one call");
            let chain = build("use arg x; return upper(upper(x))", switchable).expect("two calls");
            let mut run = |plan: &ReturnPlan, args: &[Option<ObjRef>]| {
                let (answer, _) = plan.select(args)?;
                answer.value(&mut interp, args)
            };
            assert!(run(&single, &full).is_some());
            assert_eq!(run(&chain, &full), None);
            assert!(run(&chain, &half).is_some());
        }
    }

    #[test]
    fn call_depth_is_bounded_even_for_empty_strings() {
        let source = |n| format!("return {}''{}", "upper(".repeat(n), ")".repeat(n));
        for switchable in [false, true] {
            assert!(build(&source(MAX_CALLS), switchable).is_some());
            assert!(build(&source(MAX_CALLS + 1), switchable).is_none());
        }
    }

    #[test]
    fn only_the_taken_path_decides_affinity_and_clause_count() {
        let yes = ObjRef::small_int(1);
        let no = ObjRef::small_int(0);
        for switchable in [false, true] {
            let plan = build(
                "use strict arg a,b; if b then return worker(b); if a then return 8; return 9",
                switchable,
            )
            .expect("two tests");
            assert_eq!(plan.select(&[yes, yes]), None);
            assert_eq!(
                plan.select(&[yes, no]),
                Some((
                    Answer::Fixed(LocalResult::Immediate(
                        ObjRef::small_int(8).expect("immediate")
                    )),
                    5
                ))
            );
            assert_eq!(
                plan.select(&[Some(crate::eval::logical(false)), no]),
                Some((
                    Answer::Fixed(LocalResult::Immediate(
                        ObjRef::small_int(9).expect("immediate")
                    )),
                    4
                ))
            );
            assert_eq!(plan.select(&[no, None]), None);
            assert_eq!(plan.select(&[no]), None);
            assert_eq!(plan.select(&[no, ObjRef::small_int(2)]), None);
            let plan = build(
                "use arg a; if a then return 'yes'; return worker(a)",
                switchable,
            )
            .expect("one test");
            assert_eq!(
                plan.select(&[Some(crate::eval::logical(true))]),
                Some((
                    Answer::Fixed(LocalResult::Immediate(
                        ObjRef::inline_text(b"yes").expect("immediate")
                    )),
                    4
                ))
            );
            assert_eq!(plan.select(&[no]), None);
        }
    }

    #[test]
    fn bindings_and_tests_that_can_run_code_stay_on_workers() {
        for method in [
            "use arg >a; if a then return 1; return 0",
            "use arg a = 1; if a then return 1; return 0",
            "use arg a,a; if a then return 1; return 0",
            "use arg a; if worker(a) then return 1; return 0",
            "use arg a; if a then return worker(1); return worker(0)",
            "use arg a; if a then do; say a; end; return 0",
        ] {
            assert!(build(method, false).is_none(), "{method}");
        }
    }
}

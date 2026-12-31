//! **The corpus-wide net over what `compile` emitted, as an invariant rather
//! than a transcript.**

use correxxt_cast::CastFrom;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use correxxt_parse::{
    Call, CodeBody, DirectiveKind, ExprId, ExprRef, Exprs, InstructionKind, NodeKind, Operator,
    parse_program,
};

use super::golden::render;
use super::{Chunk, ConditionKeyword, Op};
use crate::plan::{BodyKind, Plan};
use crate::trace::{ChunkTrace, TraceMode};

/// The op a promoted clause's value expression must end in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Root {
    Const,
    LoadConstant,
    Load,
    Arith,
    Binary,
    Prefix,
    Call,
    Send,
    List,
    Reference,
    ClassAt,
}

impl Root {
    /// The `Root` an emitted op is, or `None` for an op that is not one an
    /// expression's own value can end in.
    fn of(op: &Op) -> Option<Root> {
        match op {
            Op::Const { .. } => Some(Root::Const),
            Op::LoadConstant { .. } => Some(Root::LoadConstant),
            Op::Load { .. } => Some(Root::Load),
            Op::Arith { .. } => Some(Root::Arith),
            Op::Binary { .. } => Some(Root::Binary),
            Op::Prefix { .. } => Some(Root::Prefix),
            Op::CallArgs { .. } => Some(Root::Call),
            Op::Send { .. } | Op::SendWith { .. } => Some(Root::Send),
            Op::List { .. } => Some(Root::List),
            Op::Reference { .. } => Some(Root::Reference),
            Op::ClassAt { .. } => Some(Root::ClassAt),
            Op::CallNamed { .. }
            | Op::CallTarget { .. }
            | Op::CallDynamic { .. }
            | Op::PushArg { .. }
            | Op::TraceArgument { .. }
            | Op::TargetArgument { .. }
            | Op::AssignTarget { .. }
            | Op::TraceKeyword { .. }
            | Op::LoopHeaderValue { .. }
            | Op::LoopRun { .. }
            | Op::LoopNext { .. }
            | Op::LoopTest { .. }
            | Op::LoopTested { .. }
            | Op::SelectCase { .. }
            | Op::ExecValue { .. }
            | Op::ExecWith { .. }
            | Op::CommandOpen { .. }
            | Op::Redirect { .. }
            | Op::ReplyCheck { .. }
            | Op::RaisePart { .. }
            | Op::ForwardPart { .. }
            | Op::SendScope { .. }
            | Op::Signal { .. }
            | Op::UseArg(..)
            | Op::ParseBegin { .. }
            | Op::ParseStore { .. }
            | Op::ParseRun { .. }
            | Op::Clause { .. }
            | Op::CallingClause { .. }
            | Op::TraceClause { .. }
            | Op::CaseTest { .. }
            | Op::Answer { .. }
            | Op::ListDecide { .. }
            | Op::GuardTest { .. }
            | Op::TraceLiteral { .. }
            | Op::TraceRead { .. }
            | Op::TraceOperator { .. }
            | Op::TracePrefix { .. }
            | Op::Store { .. }
            | Op::Say { .. }
            | Op::Return { .. }
            | Op::Queue { .. }
            | Op::Expose { .. }
            | Op::Exec { .. }
            | Op::Exhausted { .. }
            | Op::Escape { .. }
            | Op::TraceFunction { .. }
            | Op::EndBranch
            | Op::EndWhen
            | Op::EnterWhen { .. }
            | Op::EnterOtherwise { .. }
            | Op::GuardEnter { .. }
            | Op::Jump { .. }
            | Op::JumpUnless { .. }
            | Op::ConditionJump { .. } => None,
        }
    }
}

/// Which construct of the minimum promotion set an instruction is, or `None`
/// for one outside it.
fn promoted_as(kind: &InstructionKind, index: usize, listed: &[usize]) -> Option<&'static str> {
    match kind {
        InstructionKind::Do(_) => Some("DO"),
        InstructionKind::Loop(_) => Some("LOOP"),
        InstructionKind::If { .. } => Some("IF"),
        InstructionKind::Select { .. } => Some("SELECT"),
        InstructionKind::When { .. } if listed.contains(&index) => Some("WHEN"),
        InstructionKind::WhenCase { .. } if listed.contains(&index) => Some("WHEN CASE"),
        InstructionKind::Assignment { .. } => Some("assignment"),
        InstructionKind::Say { .. } => Some("SAY"),
        InstructionKind::Return { .. } => Some("RETURN"),
        InstructionKind::Exit { .. } => Some("EXIT"),
        InstructionKind::Push { .. } => Some("PUSH"),
        InstructionKind::Queue { .. } => Some("QUEUE"),
        InstructionKind::Call(call) if matches!(&**call, Call::Named { .. }) => Some("CALL name"),
        InstructionKind::Message { .. } => Some("message send"),
        InstructionKind::Leave { .. } => Some("LEAVE"),
        InstructionKind::Iterate { .. } => Some("ITERATE"),
        InstructionKind::Nop => Some("NOP"),
        InstructionKind::Then => Some("THEN"),
        InstructionKind::Label { .. } => Some("label"),
        InstructionKind::Signal(_) => Some("SIGNAL"),
        InstructionKind::Parse(_) => Some("PARSE"),
        InstructionKind::Arg(_) => Some("ARG"),
        InstructionKind::Pull(_) => Some("PULL"),
        InstructionKind::Numeric {
            expression: Some(_),
            ..
        } => Some("NUMERIC"),
        InstructionKind::Trace(correxxt_parse::Trace::Value(_)) => Some("TRACE VALUE"),
        InstructionKind::Address(address)
            if address.command.is_none()
                && address.environment.is_none()
                && address.dynamic.is_some() =>
        {
            Some("ADDRESS VALUE")
        }
        InstructionKind::Options { .. } => Some("OPTIONS"),
        InstructionKind::Interpret { .. } => Some("INTERPRET"),
        InstructionKind::Command {
            expression: Some(_),
        } => Some("command"),
        InstructionKind::Guard(guard) if guard.condition.is_some() => Some("GUARD WHEN"),
        InstructionKind::Reply { .. } => Some("REPLY"),
        InstructionKind::Raise(_) => Some("RAISE"),
        InstructionKind::Throw(_) => Some("THROW"),
        _ => None,
    }
}

/// The op the expression [`check_body`] hands this must end in. A comma list
/// is a whole condition, which ends in no value op; its callers take it apart.
fn root_of(expr: ExprRef<'_>) -> Root {
    match *expr.exprs().node(expr.id()).kind() {
        NodeKind::Call { .. } | NodeKind::QualifiedCall { .. } => Root::Call,
        NodeKind::Literal(_) => Root::Const,
        NodeKind::Constant(_) => Root::LoadConstant,
        NodeKind::Variable(_)
        | NodeKind::Stem(_)
        | NodeKind::Compound(_)
        | NodeKind::DotVariable(_) => Root::Load,
        NodeKind::Message { .. } => Root::Send,
        NodeKind::List(_) => Root::List,
        NodeKind::VariableReference { .. } => Root::Reference,
        NodeKind::ClassResolver { .. } => Root::ClassAt,
        NodeKind::Binary { op, .. } => {
            if arithmetic(op) {
                Root::Arith
            } else {
                assert!(other_family(op), "{op:?} is no dyadic operator");
                Root::Binary
            }
        }
        NodeKind::Prefix { .. } => Root::Prefix,
        NodeKind::Logical(_) => {
            panic!("a comma list is a condition, not a value")
        }
        NodeKind::Omitted => panic!("an omitted argument is no value"),
    }
}

/// The arithmetic operators, which `Interp::arith_general` computes, as this
/// file's own statement of the set.
fn arithmetic(op: Operator) -> bool {
    matches!(
        op,
        Operator::Plus
            | Operator::Subtract
            | Operator::Multiply
            | Operator::Divide
            | Operator::IntDiv
            | Operator::Remainder
            | Operator::Power
    )
}

/// The operators `Interp::apply_binary` computes -- concatenation, comparison
/// and logical -- as this file's own statement of that set, spelled out for
/// the reason [`arithmetic`] is.
fn other_family(op: Operator) -> bool {
    matches!(
        op,
        Operator::Concatenate
            | Operator::Abuttal
            | Operator::Blank
            | Operator::Equal
            | Operator::BackslashEqual
            | Operator::GreaterThan
            | Operator::BackslashGreaterThan
            | Operator::LessThan
            | Operator::BackslashLessThan
            | Operator::GreaterThanEqual
            | Operator::LessThanEqual
            | Operator::StrictEqual
            | Operator::StrictBackslashEqual
            | Operator::StrictGreaterThan
            | Operator::StrictBackslashGreaterThan
            | Operator::StrictLessThan
            | Operator::StrictBackslashLessThan
            | Operator::StrictGreaterThanEqual
            | Operator::StrictLessThanEqual
            | Operator::LessThanGreaterThan
            | Operator::GreaterThanLessThan
            | Operator::And
            | Operator::Or
            | Operator::Xor
    )
}

/// Whether the slot rooted at `root` holds a function call, a message send or
/// a comma list anywhere, which the side table of loop conditions cannot run.
fn outside_side_table(exprs: &Exprs, root: ExprId) -> bool {
    exprs.range(root).iter().any(|node| {
        matches!(
            node.kind(),
            NodeKind::Call { .. }
                | NodeKind::QualifiedCall { .. }
                | NodeKind::Message { .. }
                | NodeKind::Logical(_)
        )
    })
}

fn at_u32(index: usize) -> u32 {
    u32::try_from(index).expect("a corpus body is not four billion instructions")
}

/// The compiled region of each promoted clause, keyed by instruction index:
/// the ops strictly inside `Op::Clause`'s own `(here, end)`.
fn regions(chunk: &Chunk) -> BTreeMap<u32, &[Op]> {
    let mut out = BTreeMap::new();
    for (at, op) in chunk.ops.iter().enumerate() {
        if let Op::Clause { index, end } | Op::CallingClause { index, end } = op {
            let previous = out.insert(*index, &chunk.ops[at + 1..usize::cast_from(*end)]);
            assert!(
                previous.is_none(),
                "instruction {index} opened two Clause regions"
            );
        }
    }
    out
}

/// The instruction indices every `SELECT` in `body` collected as its own
/// `WHEN`s.
fn listed_whens(body: &CodeBody) -> Vec<usize> {
    let mut out = Vec::new();
    for instruction in &body.instructions {
        if let InstructionKind::Select { whens, .. } = &instruction.kind {
            out.extend(whens.iter().copied());
        }
    }
    out
}

/// Every construct and every expression root this sweep saw fire, so that a
/// row the corpus never reaches is a loud gap rather than a silently
/// satisfied assertion.
#[derive(Default)]
struct Seen {
    constructs: BTreeMap<&'static str, usize>,
    roots: BTreeMap<Root, usize>,
    /// How many `Op::ConditionJump` ops the sweep saw, keyed by the keyword each
    /// is tagged with. Keyed rather than counted in one number, because a
    /// corpus holding a native `IF` condition and no native `WHEN` one would
    /// leave the `WHEN` row below vacuous while the total still looked
    /// healthy.
    native_conditions: BTreeMap<&'static str, usize>,
    /// How many `DO`/`LOOP` header slots with an expression the sweep
    /// checked.
    native_header_values: usize,
    /// How many `WHILE`/`UNTIL` conditions compiled to a test region in the
    /// stream, and how many to [`crate::ir::ChunkCode::conditions`].
    loop_tests: usize,
    side_conditions: usize,
    /// How many plain value-only conditions their clause's echoes moved out
    /// of the side table into a test region.
    echoing_loop_tests: usize,
    /// How many `GUARD ... WHEN` conditions compiled to the clause's own
    /// ops, plain and comma lists.
    guard_tests: usize,
    guard_list_tests: usize,
    /// How many `REPLY`s with an expression compiled to `Op::ExecWith`, and
    /// how many bare ones stayed `Op::Exec`.
    reply_values: usize,
    bare_replies: usize,
    /// How many `RAISE`s with an expression compiled to their parts and
    /// `Op::ExecWith`, how many with none stayed `Op::Exec`, and how many of
    /// each part the first kind compiled.
    raise_values: usize,
    bare_raises: usize,
    raise_parts: BTreeMap<&'static str, usize>,
}

/// Checks one body's compiled stream against what its instructions call for,
/// and records what fired.
fn check_body(
    body: &CodeBody,
    symbols: &correxxt_parse::SymbolTable,
    source: &correxxt_parse::ProgramSource,
    where_: &str,
    seen: &mut Seen,
) {
    let plan = Plan::build(body, symbols, Some(source), BodyKind::Plain);
    let chunk = match super::compile(body, symbols, &plan, ChunkTrace::of(TraceMode::NORMAL)) {
        Ok(chunk) => chunk,
        // `compile` refuses a body past a width of its compiled form, which
        // no corpus body reaches, or one whose ops name an unallocated
        // register. Loud rather than skipped, because a refusal here would
        // make every assertion below vacuous for that body.
        Err(error) => panic!("{where_}: compile refused this body: {error:?}"),
    };
    let regions = regions(&chunk);
    let listed = listed_whens(body);

    for (index, instruction) in body.instructions.iter().enumerate() {
        let Some(construct) = promoted_as(&instruction.kind, index, &listed) else {
            continue;
        };
        let at = u32::try_from(index).expect("a corpus body is not four billion instructions");
        *seen.constructs.entry(construct).or_default() += 1;

        // **The `Op::Exec` check that stood here is gone with the op.** It
        // asserted that a construct in the minimum promotion set had not
        // fallen back; nothing can fall back now, so the question is
        // unaskable. What it was really protecting is the line below: the
        // instruction opened a region of its own.
        let region = regions.get(&at).unwrap_or_else(|| {
            panic!(
                "{where_}: instruction {index} ({construct}) opened no Clause region\n{}",
                render(&chunk)
            )
        });

        // Whether this clause carries a compiled condition, and for which
        // keyword, so that a corpus holding no `IF` or `WHEN` condition of a
        // kind is a loud gap rather than a row that passes on nothing.
        for op in region.iter() {
            if let Op::ConditionJump { keyword, .. } = op {
                *seen
                    .native_conditions
                    .entry(match keyword {
                        ConditionKeyword::If => "IF",
                        ConditionKeyword::When => "WHEN",
                        ConditionKeyword::ListItem | ConditionKeyword::ListLast => "comma list",
                    })
                    .or_default() += 1;
            }
        }

        // **A `DO`/`LOOP` header is a list of expressions rather than one**, so
        // its expectation is per slot. Each `Op::LoopHeaderValue` ends one
        // slot's group, and a group starts where the one before it ended, or at
        // the region's own start for the first. The last `Root` in a group is
        // what that slot's expression must end in: neither `Op::TraceKeyword`
        // nor `Op::LoopHeaderValue` is a `Root`, so the scan back inside a
        // group finds the expression's own op and nothing else.
        if let InstructionKind::Do(loop_) | InstructionKind::Loop(loop_) = &instruction.kind {
            let mut slot = 0u32;
            let mut group = 0;
            for (op_at, op) in region.iter().enumerate() {
                let Op::LoopHeaderValue { role, .. } = op else {
                    continue;
                };
                // A `COUNTER`'s slot has no expression and loads its reset
                // value as a constant.
                let expected = if *role == crate::run::HeaderRole::Counter {
                    Root::Const
                } else {
                    let expr = crate::run::loop_header_slot(body, loop_, slot)
                        .expect("a header slot other than the counter's has an expression");
                    root_of(expr)
                };
                let actual = region[group..op_at].iter().filter_map(Root::of).next_back();
                assert_eq!(
                    actual,
                    Some(expected),
                    "{where_}: instruction {index} ({construct}) has a header slot {slot} \
                     calling for {expected:?} and a compiled group ending in {actual:?}\n{}",
                    render(&chunk)
                );
                *seen.roots.entry(expected).or_default() += 1;
                if *role != crate::run::HeaderRole::Counter {
                    seen.native_header_values += 1;
                }
                group = op_at + 1;
                slot += 1;
            }
            // **The `WHILE`/`UNTIL` condition**: one that only reads values is
            // in the side table, unless its clause echoes values; every other
            // one (a call, a send, a comma list, or an echoing clause's) is a
            // test region in the stream ending in its own `LoopTested`. A
            // comma list's items are each judged by an `Op::ListDecide`; an
            // echoing clause's value-only test carries its echo ops.
            if let Some(conditional) = &loop_.conditional {
                let condition = body.expr(conditional.condition);
                let test = chunk.loop_test_at(index);
                let side = chunk.condition_at(index);
                let list = matches!(body.exprs.node(condition.id()).kind(), NodeKind::Logical(_));
                if !list && !outside_side_table(&body.exprs, condition.id()) && side.is_some() {
                    assert!(
                        test.is_none(),
                        "{where_}: instruction {index} ({construct}) has its condition both in \
                         the side table and in a test region\n{}",
                        render(&chunk)
                    );
                    seen.side_conditions += 1;
                } else {
                    let test = test.unwrap_or_else(|| {
                        panic!(
                            "{where_}: instruction {index} ({construct}) has a condition in \
                             neither the side table nor a test region\n{}",
                            render(&chunk)
                        )
                    });
                    assert!(side.is_none());
                    let ops = &chunk.ops[usize::cast_from(test.test)..usize::cast_from(test.body)];
                    assert!(
                        matches!(ops.first(), Some(Op::LoopTest { index: at, .. }) if *at == at_u32(index))
                            && matches!(ops.last(), Some(Op::LoopTested { index: at, list: l, .. })
                                if *at == at_u32(index) && *l == list),
                        "{where_}: instruction {index} ({construct}) has a test region that is \
                         not its own LoopTest .. LoopTested\n{}",
                        render(&chunk)
                    );
                    let decides = ops
                        .iter()
                        .filter(|op| matches!(op, Op::ListDecide { .. }))
                        .count();
                    if let NodeKind::Logical(items) = *body.exprs.node(condition.id()).kind() {
                        let items = body.exprs.items(items).flatten().count();
                        assert_eq!(
                            decides,
                            items,
                            "{where_}: instruction {index} ({construct}) has a condition list of \
                             {items} items and {decides} decisions\n{}",
                            render(&chunk)
                        );
                    } else {
                        let expected = root_of(condition);
                        let actual = ops.iter().filter_map(Root::of).next_back();
                        assert!(
                            decides == 0 && actual == Some(expected),
                            "{where_}: instruction {index} ({construct}) has a condition calling \
                             for {expected:?} and a test region ending in {actual:?}\n{}",
                            render(&chunk)
                        );
                        if !outside_side_table(&body.exprs, condition.id()) {
                            assert!(
                                ops.iter().any(|op| matches!(
                                    op,
                                    Op::TraceLiteral { .. } | Op::TraceRead { .. }
                                )),
                                "{where_}: instruction {index} ({construct}) has a value-only \
                                 condition outside the side table in a clause that echoes \
                                 nothing\n{}",
                                render(&chunk)
                            );
                            seen.echoing_loop_tests += 1;
                        }
                        seen.loop_tests += 1;
                    }
                }
            }
            continue;
        }

        // **A `GUARD ... WHEN` condition** is in the clause's own ops, behind
        // the `GUARD`'s `Op::Exec`, and the region ends in its
        // `Op::GuardTest`, which goes back to that `Op::Exec`: a plain
        // condition's value op last before it, a comma list's items each
        // judged by an `Op::ListDecide`. Nothing of it is in the side table.
        if let InstructionKind::Guard(guard) = &instruction.kind
            && let Some(condition) = guard.condition.map(|c| body.expr(c))
        {
            let ops: Vec<&Op> = region
                .iter()
                .filter(|op| !matches!(op, Op::TraceClause { .. }))
                .collect();
            let exec = chunk.ops.iter().position(|op| std::ptr::eq(op, ops[0]));
            assert!(
                chunk.condition_at(index).is_none()
                    && matches!(ops.first(), Some(Op::Exec { index }) if *index == at)
                    && matches!(
                        ops.last(),
                        Some(Op::GuardTest { index, exec: back, .. })
                            if *index == at && Some(usize::cast_from(*back)) == exec
                    ),
                "{where_}: instruction {index} ({construct}) is not its Exec, its WHEN's ops, \
                 then a GuardTest back to the Exec\n{}",
                render(&chunk)
            );
            let decides = ops
                .iter()
                .filter(|op| matches!(op, Op::ListDecide { .. }))
                .count();
            match *body.exprs.node(condition.id()).kind() {
                NodeKind::Logical(items) => {
                    let items = body.exprs.items(items).flatten().count();
                    assert!(
                        decides == items
                            && matches!(ops.last(), Some(Op::GuardTest { list: true, .. })),
                        "{where_}: instruction {index} ({construct}) has a WHEN list of {items} \
                         items and {decides} decisions\n{}",
                        render(&chunk)
                    );
                    seen.guard_list_tests += 1;
                }
                _ => {
                    let expected = root_of(condition);
                    let actual = ops.iter().copied().filter_map(Root::of).next_back();
                    assert!(
                        decides == 0
                            && actual == Some(expected)
                            && matches!(ops.last(), Some(Op::GuardTest { list: false, .. })),
                        "{where_}: instruction {index} ({construct}) has a WHEN calling for \
                         {expected:?} and ops ending in {actual:?}\n{}",
                        render(&chunk)
                    );
                    *seen.roots.entry(expected).or_default() += 1;
                    seen.guard_tests += 1;
                }
            }
        }

        // **A `REPLY` with an expression** opens its region with
        // `Op::ReplyCheck`, so that its refusal outside a method comes before
        // the expression's ops, and ends it with `Op::ExecWith`; a bare one is
        // the one `Op::Exec`.
        if let InstructionKind::Reply { expression } = &instruction.kind {
            let ops: Vec<&Op> = region
                .iter()
                .filter(|op| !matches!(op, Op::TraceClause { .. }))
                .collect();
            if expression.is_some() {
                assert!(
                    matches!(ops.first(), Some(Op::ReplyCheck { index }) if *index == at)
                        && matches!(ops.last(), Some(Op::ExecWith { index, .. }) if *index == at)
                        && !ops.iter().any(|op| matches!(op, Op::Exec { .. })),
                    "{where_}: instruction {index} ({construct}) is not ReplyCheck, its \
                     expression's ops, then ExecWith\n{}",
                    render(&chunk)
                );
                seen.reply_values += 1;
            } else {
                assert!(
                    matches!(ops[..], [Op::Exec { index }] if *index == at),
                    "{where_}: instruction {index} ({construct}) is a bare REPLY compiled to \
                     something other than its one Exec\n{}",
                    render(&chunk)
                );
                seen.bare_replies += 1;
            }
        }

        // **A `RAISE` or `THROW` with an expression** is, for each expression
        // in the order `r[instr.raise.order]` gives, its ops into the register
        // its part's layout names and the `Op::RaisePart` behind them, and then
        // `Op::ExecWith` from the first of those registers; nothing else, and
        // no `Op::Exec`. One with none is the one `Op::Exec`.
        if let InstructionKind::Raise(raise) | InstructionKind::Throw(raise) = &instruction.kind {
            let ops: Vec<&Op> = region
                .iter()
                .filter(|op| !matches!(op, Op::TraceClause { .. }))
                .collect();
            match crate::run::RaiseLayout::of(raise).expect("no corpus RAISE is that wide") {
                Some(layout) => {
                    let Some(Op::ExecWith {
                        index: last,
                        src: base,
                    }) = ops.last()
                    else {
                        panic!(
                            "{where_}: instruction {index} ({construct}) does not end in \
                             ExecWith\n{}",
                            render(&chunk)
                        );
                    };
                    assert_eq!(*last, at);
                    let base = *base;
                    let slot = |offset: Option<u16>| base + offset.expect("the part is present");
                    let mut expected: Vec<(crate::run::RaisePart, u16, Option<ExprRef<'_>>)> =
                        Vec::new();
                    use crate::run::RaisePart;
                    if let Some(expr) = raise.rc.as_ref().map(|e| body.expr(*e)) {
                        expected.push((RaisePart::Code, slot(layout.code), Some(expr)));
                    }
                    if let Some(expr) = raise.description.as_ref().map(|e| body.expr(*e)) {
                        expected.push((
                            RaisePart::Description,
                            slot(layout.description),
                            Some(expr),
                        ));
                    }
                    if let Some(expr) = raise.additional.as_ref().map(|e| body.expr(*e)) {
                        expected.push((RaisePart::Additional, slot(layout.additional), Some(expr)));
                    }
                    // An item has a part of its own, its trace lines, only
                    // in a clause that echoes values, and then every item
                    // has one. Without it the items' ops are the `Array`
                    // part's group.
                    let echoed = ops.iter().any(|op| {
                        matches!(
                            op,
                            Op::RaisePart {
                                part: RaisePart::Item,
                                ..
                            }
                        )
                    });
                    if let Some(items) = &raise.array {
                        let array = slot(layout.array);
                        for (k, item) in (1..).zip(items) {
                            if echoed {
                                let src = match item {
                                    Some(_) => array + k,
                                    None => Op::ARG_OMITTED,
                                };
                                expected.push((
                                    RaisePart::Item,
                                    src,
                                    item.as_ref().map(|e| body.expr(*e)),
                                ));
                            }
                        }
                        expected.push((RaisePart::Array, array, None));
                    }
                    if let Some(expr) = raise
                        .result
                        .as_ref()
                        .and_then(|r| r.value.as_ref())
                        .map(|e| body.expr(*e))
                    {
                        expected.push((RaisePart::Result, slot(layout.result), Some(expr)));
                    }
                    let mut group = 0;
                    let mut parts = expected.iter();
                    for (op_at, op) in ops[..ops.len() - 1].iter().enumerate() {
                        assert!(
                            !matches!(op, Op::Exec { .. } | Op::ExecWith { .. }),
                            "{where_}: instruction {index} ({construct}) holds a second \
                             Exec or ExecWith\n{}",
                            render(&chunk)
                        );
                        let Op::RaisePart {
                            index: owner,
                            part,
                            src,
                        } = op
                        else {
                            continue;
                        };
                        let Some((want, want_src, expr)) = parts.next() else {
                            panic!(
                                "{where_}: instruction {index} ({construct}) has a {part:?} \
                                 past its last part\n{}",
                                render(&chunk)
                            );
                        };
                        assert!(
                            *owner == at && part == want && src == want_src,
                            "{where_}: instruction {index} ({construct}) has {part:?} src={src} \
                             where {want:?} src={want_src} was due\n{}",
                            render(&chunk)
                        );
                        match expr {
                            None if *part == RaisePart::Item => {
                                assert!(
                                    op_at == group,
                                    "{where_}: instruction {index} ({construct}) has ops for an \
                                     omitted item\n{}",
                                    render(&chunk)
                                );
                            }
                            None if echoed => {
                                assert!(
                                    op_at == group,
                                    "{where_}: instruction {index} ({construct}) has ops between \
                                     its last item and its Array part\n{}",
                                    render(&chunk)
                                );
                            }
                            Some(expr) => {
                                let root = root_of(*expr);
                                let actual = ops[group..op_at]
                                    .iter()
                                    .copied()
                                    .filter_map(Root::of)
                                    .next_back();
                                assert_eq!(
                                    actual,
                                    Some(root),
                                    "{where_}: instruction {index} ({construct}) has a {part:?} \
                                     calling for {root:?} and a group ending in {actual:?}\n{}",
                                    render(&chunk)
                                );
                                *seen.roots.entry(root).or_default() += 1;
                            }
                            // The items: one value per written item, in order.
                            None => {
                                let written = raise
                                    .array
                                    .iter()
                                    .flatten()
                                    .filter(|item| item.is_some())
                                    .count();
                                assert!(
                                    ops[group..op_at]
                                        .iter()
                                        .all(|op| !matches!(op, Op::RaisePart { .. }))
                                        && written <= op_at - group,
                                    "{where_}: instruction {index} ({construct}) has an ARRAY \
                                     whose items did not compile ahead of its part\n{}",
                                    render(&chunk)
                                );
                            }
                        }
                        *seen
                            .raise_parts
                            .entry(match part {
                                RaisePart::Code => "Code",
                                RaisePart::Description => "Description",
                                RaisePart::Additional => "Additional",
                                RaisePart::Item => "Item",
                                RaisePart::Array => "Array",
                                RaisePart::Result => "Result",
                            })
                            .or_default() += 1;
                        group = op_at + 1;
                    }
                    assert!(
                        parts.next().is_none(),
                        "{where_}: instruction {index} ({construct}) is missing a part\n{}",
                        render(&chunk)
                    );
                    seen.raise_values += 1;
                }
                None => {
                    assert!(
                        matches!(ops[..], [Op::Exec { index }] if *index == at),
                        "{where_}: instruction {index} ({construct}) is a RAISE with no \
                         expression compiled to something other than its one Exec\n{}",
                        render(&chunk)
                    );
                    seen.bare_raises += 1;
                }
            }
            continue;
        }

        // The expression a promoted clause's region must end in, for the
        // constructs whose expression `compile` offers to `compile_slot` as a
        // whole slot.
        let expected = match &instruction.kind {
            InstructionKind::Assignment { value, .. } => Some(root_of(body.expr(*value))),
            // A `SAY`, a `RETURN`, an `EXIT`, a `PUSH` and a `QUEUE` are one
            // row: each offers its whole expression to `compile_slot` and each
            // bare form holds none, so `None` here is a clause whose region
            // ends in no `Root` at all.
            InstructionKind::Say { expression }
            | InstructionKind::Return { expression }
            | InstructionKind::Exit { expression }
            | InstructionKind::Push { expression }
            | InstructionKind::Queue { expression } => {
                expression.as_ref().map(|e| root_of(body.expr(*e)))
            }
            InstructionKind::If { condition, .. } => Some(condition_root(body.expr(*condition))),
            // An instruction `Op::ExecValue` runs from its expression's value.
            InstructionKind::Numeric {
                expression: Some(expression),
                ..
            }
            | InstructionKind::Trace(correxxt_parse::Trace::Value(expression)) => {
                Some(root_of(body.expr(*expression)))
            }
            InstructionKind::Address(address)
                if address.command.is_none() && address.environment.is_none() =>
            {
                address.dynamic.as_ref().map(|e| root_of(body.expr(*e)))
            }
            InstructionKind::Options { expression } | InstructionKind::Interpret { expression } => {
                Some(root_of(body.expr(*expression)))
            }
            InstructionKind::Command { expression } | InstructionKind::Reply { expression } => {
                expression.as_ref().map(|e| root_of(body.expr(*e)))
            }
            // A `SELECT CASE`'s expression, filed by `Op::SelectCase` behind
            // it, and a plain `SELECT`'s region, which ends in no `Root`.
            InstructionKind::Select { case, .. } => case.as_ref().map(|e| root_of(body.expr(*e))),
            InstructionKind::When { condition, .. } => Some(condition_root(body.expr(*condition))),
            // A `WHEN CASE`'s values are slots one after the other, each
            // tested by the `Op::CaseTest` behind it, so the region's last
            // root is its last value's.
            InstructionKind::WhenCase { values, .. } => {
                values.last().map(|value| root_of(body.expr(*value)))
            }
            // A message instruction ends in its send, whichever form it was
            // written in.
            InstructionKind::Message { .. } => Some(Root::Send),
            _ => continue,
        };
        let actual = region.iter().filter_map(Root::of).next_back();
        assert_eq!(
            actual,
            expected,
            "{where_}: instruction {index} ({construct}) has an expression calling for \
             {expected:?} and a compiled clause ending in {actual:?}\n{}",
            render(&chunk)
        );
        if let Some(root) = expected {
            *seen.roots.entry(root).or_default() += 1;
        }
    }
}

/// The op a condition's last value ends in: its last item's, for a comma
/// list.
fn condition_root(condition: ExprRef<'_>) -> Root {
    let exprs = condition.exprs();
    if let NodeKind::Logical(items) = *exprs.node(condition.id()).kind()
        && let Some(last) = exprs.items(items).flatten().last()
    {
        return root_of(exprs.get(last));
    }
    root_of(condition)
}

/// Every body of `program`: the main one and each directive's.
fn bodies(program: &correxxt_parse::Program) -> Vec<(&CodeBody, String)> {
    let mut out = vec![(&program.main, "main".to_string())];
    for directive in &program.directives {
        let (body, what) = match &directive.kind {
            DirectiveKind::Method(method) => (method.body.as_ref(), "::METHOD"),
            DirectiveKind::Attribute(attribute) => (attribute.body.as_ref(), "::ATTRIBUTE"),
            DirectiveKind::Routine(routine) => (routine.body.as_ref(), "::ROUTINE"),
            DirectiveKind::Annotate(_)
            | DirectiveKind::Class(_)
            | DirectiveKind::Constant(_)
            | DirectiveKind::Options(_)
            | DirectiveKind::Requires(_)
            | DirectiveKind::Resource(_) => (None, ""),
        };
        if let Some(body) = body {
            out.push((body, what.to_string()));
        }
    }
    out
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// Every corpus program `differential.txt` names, each once, sorted.
fn corpus_programs() -> Vec<String> {
    let path = corpus_dir().join("differential.txt");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let mut names: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect();
    names.sort();
    names.dedup();
    assert!(
        !names.is_empty(),
        "{} names no program -- this sweep would run on nothing",
        path.display()
    );
    names
}

/// The translation errors that the directives declared so far decide.
const DECLARATION_ERRORS: &[(u16, u16)] = &[
    (33, 1),
    (99, 901),
    (99, 902),
    (99, 903),
    (99, 906),
    (99, 931),
    (99, 932),
    (99, 942),
    (99, 945),
];

/// **Every instruction of every corpus body that the minimum promotion set
/// covers compiles to that construct's own ops**, and every promoted value
/// expression ends in the op its shape calls for.
#[test]
fn every_corpus_body_compiles_the_minimum_promotion_set_to_its_own_ops() {
    let dir = corpus_dir();
    let programs = corpus_programs();
    let mut seen = Seen::default();
    let mut bodies_checked = 0usize;

    for name in &programs {
        let path = dir.join(name);
        let text =
            fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        // Loud rather than skipped, except for a program whose subject is a
        // translation error its declarations decide, which the oracle refuses
        // as well and which has no body to run.
        let program = match parse_program(text) {
            Ok(program) => program,
            Err(e) if DECLARATION_ERRORS.contains(&(e.code(), e.sub())) => continue,
            Err(e) => panic!("{name}: a corpus program does not parse: {e:?}"),
        };
        for (body, what) in bodies(&program) {
            check_body(
                body,
                &program.symbols,
                &program.source,
                &format!("{name} {what}"),
                &mut seen,
            );
            bodies_checked += 1;
        }
    }

    // The population is not empty and the bodies are not empty, because every
    // assertion above is inside two loops and an empty one of either passes
    // without checking anything.
    assert!(
        programs.len() > 1,
        "differential.txt named {} programs",
        programs.len()
    );
    assert!(bodies_checked >= programs.len());

    // **The anti-vacuity control.** Every construct of the minimum promotion
    // set, and every expression root a promoted clause can end in, is reached
    // by this population at least once -- so a row of `promoted_as` or of
    // `root_of` that nothing exercises is red here rather than a check that
    // happens to hold over an empty set.
    for construct in [
        "IF",
        "SELECT",
        "WHEN",
        "WHEN CASE",
        "assignment",
        "SAY",
        "RETURN",
        "EXIT",
        "PUSH",
        "QUEUE",
        "CALL name",
        "message send",
        "LEAVE",
        "ITERATE",
        "NOP",
        "THEN",
        "label",
        "NUMERIC",
        "TRACE VALUE",
        "ADDRESS VALUE",
        "OPTIONS",
        "INTERPRET",
        "command",
        "GUARD WHEN",
        "REPLY",
        "RAISE",
        "THROW",
    ] {
        assert!(
            seen.constructs.contains_key(construct),
            "no corpus body contains a promoted {construct}, so this sweep says nothing about it"
        );
    }
    assert!(
        seen.constructs.contains_key("DO") || seen.constructs.contains_key("LOOP"),
        "no corpus body contains a promoted DO or LOOP"
    );
    for keyword in ["IF", "WHEN"] {
        assert!(
            seen.native_conditions.contains_key(keyword),
            "no corpus {keyword} compiled its condition to native ops, so the {keyword} rows \
             above hold only because every condition declined"
        );
    }
    assert!(
        seen.loop_tests > 0 && seen.side_conditions > 0,
        "no corpus loop condition compiled to a test region ({}) or to the side table ({}), so \
         the condition rows above hold only over an empty set",
        seen.loop_tests,
        seen.side_conditions
    );
    // No corpus loop has a comma-list condition, so that row is left to the
    // drive tests; an echoing clause's value-only one is in the corpus.
    assert!(
        seen.echoing_loop_tests > 0,
        "no corpus loop condition compiled to an echoing clause's value-only test region, so \
         that row above holds only over an empty set"
    );
    assert!(
        seen.guard_tests > 0,
        "no corpus GUARD WHEN with a plain condition was seen, so the GUARD row above holds \
         only over an empty set"
    );
    assert!(
        seen.reply_values > 0 && seen.bare_replies > 0,
        "no corpus REPLY with an expression ({}) or bare REPLY ({}) was seen, so the REPLY rows \
         above hold only over an empty set",
        seen.reply_values,
        seen.bare_replies
    );
    assert!(
        seen.raise_values > 0 && seen.bare_raises > 0,
        "no corpus RAISE with an expression ({}) or with none ({}) was seen, so the RAISE rows \
         above hold only over an empty set",
        seen.raise_values,
        seen.bare_raises
    );
    for part in ["Code", "Description", "Additional", "Array", "Result"] {
        assert!(
            seen.raise_parts.contains_key(part),
            "no corpus RAISE compiled a {part} part, so the RAISE row says nothing about it: {:?}",
            seen.raise_parts
        );
    }
    assert!(
        seen.native_header_values > 0,
        "no corpus DO/LOOP header slot compiled to native ops, so the header rows above hold \
         only because every header expression declined"
    );
    for root in [
        Root::Call,
        Root::Send,
        Root::List,
        Root::Reference,
        Root::Const,
        Root::LoadConstant,
        Root::Load,
        Root::Arith,
        Root::Binary,
        Root::Prefix,
    ] {
        assert!(
            seen.roots.contains_key(&root),
            "no promoted corpus clause has a {root:?} expression, so this sweep says nothing \
             about that shape"
        );
    }
}

/// **A block with a FINALLY compiles to the same one region per clause as any
/// other body**, for DO, a LOOP left by LEAVE, SELECT CASE and a SELECT with
/// OTHERWISE.
#[test]
fn a_block_with_a_finally_keeps_one_region_per_clause() {
    let text = b"do\n  nop\nfinally\n  nop\nend\n\
        loop i = 1 to 2\n  leave\nfinally\n  nop\nend\n\
        select case 1\n  when 1 then nop\nfinally\n  nop\nend\n\
        select\n  when 1 then nop\n  otherwise nop\nfinally\n  nop\nend\n";
    let program = parse_program(text.to_vec()).expect("the FINALLY blocks parse");
    let mut seen = Seen::default();
    for (body, what) in bodies(&program) {
        check_body(
            body,
            &program.symbols,
            &program.source,
            &format!("finally blocks {what}"),
            &mut seen,
        );
    }
}

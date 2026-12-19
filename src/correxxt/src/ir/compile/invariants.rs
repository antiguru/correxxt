//! The op-stream invariants `compile` asserts over every chunk it builds.

use super::super::{Op, ValueRegion};
use correxxt_cast::CastFrom;
use correxxt_parse::{CodeBody, Exprs};

/// **Every [`Op::TraceClause`] is the first op of a [`Op::Clause`] region**,
/// which is both halves of that op's own contract at once.
pub(super) fn assert_trace_ops_open_a_clause_region(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        if !matches!(op, Op::TraceClause { .. }) {
            continue;
        }
        let opens_here = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| matches!(before, Op::Clause { end, .. } | Op::CallingClause { end, .. } if usize::cast_from(*end) > at));
        assert!(
            opens_here,
            "the trace op at {at} is not the first op of a Clause region, so it echoes against \
             another clause's indent or after a value line it has to precede"
        );
    }
}

/// **Every [`Op::TraceLiteral`] sits immediately behind the [`Op::Const`] or
/// [`Op::LoadConstant`] whose own register it reads**, which is both halves of
/// that op's contract at once.
pub(super) fn assert_literal_echoes_follow_their_load(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TraceLiteral { src } = op else {
            continue;
        };
        let loads_it = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| {
                matches!(
                    before,
                    Op::Const { dst, .. } | Op::LoadConstant { dst, .. } if dst == src
                )
            });
        assert!(
            loads_it,
            "the literal echo at {at} does not follow the load of the register it reads, so it \
             echoes a value that op did not put there"
        );
    }
}

/// **Every [`Op::TraceRead`] sits immediately behind the [`Op::Load`] it
/// echoes**, reading that op's register and repeating its symbol and its read
/// kind -- all three halves of that op's contract at once.
pub(super) fn assert_read_echoes_follow_their_load(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TraceRead { symbol, read, src } = op else {
            continue;
        };
        let loads_it = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| {
                matches!(
                    before,
                    Op::Load {
                        symbol: loaded,
                        read: kind,
                        dst,
                        ..
                    } if loaded == symbol && kind == read && dst == src
                )
            });
        assert!(
            loads_it,
            "the read echo at {at} does not follow the load of the symbol and register it \
             names, so it echoes a value or a name that op did not put there"
        );
    }
}

/// **Every [`Op::TraceOperator`] sits immediately behind the [`Op::Arith`] or
/// [`Op::Binary`] it echoes**, reading that op's destination register and
/// repeating its operator.
pub(super) fn assert_operator_echoes_follow_their_op(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TraceOperator { op: echoed, src } = op else {
            continue;
        };
        let computes_it = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| {
                matches!(
                    before,
                    Op::Arith { op: applied, dst, .. } | Op::Binary { op: applied, dst, .. }
                        if applied == echoed && dst == src
                )
            });
        assert!(
            computes_it,
            "the operator echo at {at} does not follow the operation whose operator and register \
             it names, so it echoes a value or a sign that op did not put there"
        );
    }
}

/// **Every [`Op::TracePrefix`] sits immediately behind the [`Op::Prefix`] it
/// echoes**, reading that op's destination register and repeating its operator.
pub(super) fn assert_prefix_echoes_follow_their_op(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TracePrefix { op: echoed, src } = op else {
            continue;
        };
        let computes_it = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| {
                matches!(
                    before,
                    Op::Prefix { op: applied, dst, .. } if applied == echoed && dst == src
                )
            });
        assert!(
            computes_it,
            "the prefix echo at {at} does not follow the operation whose operator and register \
             it names, so it echoes a value or a sign that op did not put there"
        );
    }
}

/// **Every [`Op::TraceFunction`] sits immediately behind the [`Op::CallArgs`],
/// [`Op::Reference`] or [`Op::ClassAt`] it echoes**, reading that op's
/// destination register and naming its node.
pub(super) fn assert_call_echoes_follow_their_op(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TraceFunction { node: echoed, src } = op else {
            continue;
        };
        let runs_it = at
            .checked_sub(1)
            .and_then(|before| ops.get(before))
            .is_some_and(|before| match before {
                Op::CallArgs { node, dst, .. }
                | Op::Reference { node, dst }
                | Op::ClassAt { node, dst } => node == echoed && dst == src,
                _ => false,
            });
        assert!(
            runs_it,
            "the function echo at {at} does not follow the call whose node and register it \
             names, so it echoes a value that call did not produce or reads a node that call \
             did not run"
        );
    }
}

/// **Every node an op inside a region names lies in an expression slot of
/// that region's clause**, which is what makes the node the op reads the one
/// the clause evaluates. A slot's subtree is the contiguous id range from its
/// first node to its root.
pub(super) fn assert_node_ops_lie_in_their_clause(body: &CodeBody, ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let (Op::Clause { index, end }
        | Op::CallingClause { index, end }
        | Op::LoopTest { index, end }) = op
        else {
            continue;
        };
        let mut slots = Vec::new();
        if let Some(clause) = body.instructions.get(usize::cast_from(*index)) {
            clause.kind.for_each_root(&mut |root| {
                slots.push(body.exprs.node(root).first().index()..=root.index());
            });
        }
        slots.sort_by_key(|slot| *slot.start());
        for (inside, op) in ops[at + 1..usize::cast_from(*end).min(ops.len())]
            .iter()
            .enumerate()
        {
            let (Op::CallArgs { node, .. }
            | Op::TraceFunction { node, .. }
            | Op::Reference { node, .. }
            | Op::ClassAt { node, .. }) = op
            else {
                continue;
            };
            let node = node.index();
            let lies_in_a_slot = slots
                .partition_point(|slot| *slot.start() <= node)
                .checked_sub(1)
                .is_some_and(|slot| slots[slot].contains(&node));
            assert!(
                lies_in_a_slot,
                "the op at {} names node {node}, which lies in no expression of clause {index}, \
                 so the driver would read a node the clause does not evaluate",
                at + 1 + inside
            );
        }
    }
}

/// **Every [`Op::TraceKeyword`] is immediately followed by the
/// [`Op::LoopHeaderValue`] that files the value it echoes**, reading that op's
/// register and naming that op's role.
pub(super) fn assert_keyword_echoes_precede_their_value(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let Op::TraceKeyword { role: echoed, src } = op else {
            continue;
        };
        let files_it = ops.get(at + 1).is_some_and(|next| {
            matches!(
                next,
                Op::LoopHeaderValue { role, src: filed } if role == echoed && filed == src
            )
        });
        assert!(
            files_it,
            "the keyword echo at {at} is not in front of the header value it names, so it echoes \
             a value or a keyword that op does not file"
        );
    }
}

/// Every [`Op::Exec`] region holds nothing but its own [`Op::Clause`], the
/// optional [`Op::TraceClause`] between them, and the `Exec` itself, save a
/// `GUARD ... WHEN`'s: its condition's ops follow the `Exec`, and the region
/// ends in the [`Op::GuardTest`] that goes back to it.
pub(super) fn assert_exec_regions_hold_nothing_else(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let (Op::Clause { end, .. } | Op::CallingClause { end, .. }) = op else {
            continue;
        };
        let inside = &ops[at + 1..usize::cast_from(*end).min(ops.len())];
        let Some(exec) = inside.iter().position(|op| matches!(op, Op::Exec { .. })) else {
            continue;
        };
        let tested = match inside.last() {
            Some(Op::GuardTest { exec: back, .. }) => usize::cast_from(*back) == at + 1 + exec,
            _ => false,
        };
        for (offset, op) in inside.iter().enumerate() {
            let fits = if offset <= exec {
                matches!(op, Op::Exec { .. } | Op::TraceClause { .. })
            } else {
                tested && !matches!(op, Op::Exec { .. } | Op::TraceClause { .. })
            };
            assert!(
                fits,
                "op {} sits in the Exec region of clause {at}, which may hold nothing but its \
                 echo and the Exec itself, or a GUARD's WHEN ending in its test",
                at + 1 + offset
            );
        }
    }
}

/// **Every index-bearing op inside a [`Op::Clause`] region names that region's
/// own clause.**
pub(super) fn assert_region_ops_name_their_clause(ops: &[Op]) {
    for (at, op) in ops.iter().enumerate() {
        let (Op::Clause { index, end }
        | Op::CallingClause { index, end }
        | Op::LoopTest { index, end }) = op
        else {
            continue;
        };
        for (inside, op) in ops[at + 1..usize::cast_from(*end).min(ops.len())]
            .iter()
            .enumerate()
        {
            let named = match op {
                Op::TraceClause { index }
                | Op::Store { index, .. }
                | Op::Say { index, .. }
                | Op::Return { index, .. }
                | Op::Queue { index, .. }
                | Op::CaseTest { index, .. }
                | Op::CallNamed { index, .. }
                | Op::CallTarget { index, .. }
                | Op::CallDynamic { index, .. }
                | Op::Expose { index }
                | Op::Exec { index }
                | Op::Exhausted { index }
                | Op::Escape { index }
                | Op::ConditionJump { index, .. }
                | Op::LoopRun { index }
                | Op::LoopNext { index }
                | Op::LoopTested { index, .. }
                | Op::SelectCase { index, .. }
                | Op::ExecValue { index, .. }
                | Op::ExecWith { index, .. }
                | Op::CommandOpen { index, .. }
                | Op::Redirect { index, .. }
                | Op::ReplyCheck { index }
                | Op::RaisePart { index, .. }
                | Op::ForwardPart { index, .. }
                | Op::Signal { index, .. }
                | Op::ParseBegin { index, .. }
                | Op::ParseRun { index, .. }
                | Op::GuardTest { index, .. } => Some(*index),
                Op::TraceKeyword { .. }
                | Op::LoopHeaderValue { .. }
                | Op::Clause { .. }
                | Op::CallingClause { .. }
                | Op::LoopTest { .. }
                | Op::Send { .. }
                | Op::SendWith { .. }
                | Op::SendScope { .. }
                | Op::Reference { .. }
                | Op::ClassAt { .. }
                | Op::TraceFunction { .. }
                | Op::List { .. }
                | Op::EndBranch
                | Op::EndWhen
                | Op::EnterWhen { .. }
                | Op::EnterOtherwise { .. }
                | Op::GuardEnter { .. }
                | Op::Const { .. }
                | Op::LoadConstant { .. }
                | Op::TraceLiteral { .. }
                | Op::Load { .. }
                | Op::TraceRead { .. }
                | Op::Arith { .. }
                | Op::Binary { .. }
                | Op::TraceOperator { .. }
                | Op::Prefix { .. }
                | Op::TracePrefix { .. }
                | Op::Jump { .. }
                | Op::PushArg { .. }
                | Op::TraceArgument { .. }
                | Op::TargetArgument { .. }
                | Op::AssignTarget { .. }
                | Op::CallArgs { .. }
                | Op::UseArg(..)
                | Op::ParseStore { .. }
                | Op::Answer { .. }
                | Op::ListTest { .. }
                | Op::ListDecide { .. }
                | Op::JumpUnless { .. } => None,
            };
            assert!(
                named.is_none_or(|named| named == *index),
                "the op at {} names instruction {} inside the region of clause {index}, so the \
                 driver would hand it the wrong instruction",
                at + 1 + inside,
                named.unwrap_or_default()
            );
            // The two ops that move inside a clause land inside it: a
            // `GUARD`'s test back on the `GUARD`'s own `Op::Exec` before it, a
            // comma-list item's decision on an op after it.
            let here = at + 1 + inside;
            match *op {
                Op::GuardTest { index, exec, .. } => {
                    let exec = usize::cast_from(exec);
                    assert!(
                        exec > at
                            && exec < here
                            && matches!(ops[exec], Op::Exec { index: of } if of == index),
                        "the GUARD test at {here} goes back to {exec}, which is not its GUARD's \
                         Exec inside the clause region at {at}"
                    );
                }
                Op::ListDecide { skip, .. } => assert!(
                    here + usize::cast_from(skip) < usize::cast_from(*end),
                    "the list item's decision at {here} skips past the end of its clause \
                     region at {at}"
                ),
                _ => {}
            }
        }
    }
}

/// **A value region is entered only by `Interp::run_value`.** The regions
/// tile the ops past the body's end (`body_end`, where the driver's range
/// over the body stops), so no fall-through reaches one; no op of the body
/// jumps or bounds a clause region past `body_end`; and [`Op::Answer`] and
/// [`Op::ListTest`] stand only in a region, a region ending in an `Answer`
/// or a last `ListTest` and holding nothing but an expression slot's ops
/// otherwise. Every node a region's op names lies in the slot rooted at the
/// region's root.
pub(super) fn assert_value_regions_stand_apart(
    exprs: &Exprs,
    ops: &[Op],
    body_end: u32,
    regions: &[ValueRegion],
) {
    let body_end = usize::cast_from(body_end);
    for (at, op) in ops[..body_end].iter().enumerate() {
        let past = match *op {
            Op::Jump { target }
            | Op::JumpUnless { target, .. }
            | Op::ConditionJump { target, .. } => target,
            Op::Clause { end, .. } | Op::CallingClause { end, .. } | Op::LoopTest { end, .. } => {
                end
            }
            Op::Answer { .. } | Op::ListTest { .. } => {
                panic!("the op at {at} ends a value region inside the body")
            }
            _ => continue,
        };
        assert!(
            usize::cast_from(past) <= body_end,
            "the op at {at} leads past the body's end into its value regions"
        );
    }
    let mut ranges: Vec<_> = regions
        .iter()
        .map(|region| {
            (
                usize::cast_from(region.start),
                usize::cast_from(region.end),
                region.root,
            )
        })
        .collect();
    ranges.sort_unstable_by_key(|&(start, ..)| start);
    let mut next = body_end;
    for (start, end, root) in ranges {
        assert!(
            start == next && start < end,
            "the value region at {start}..{end} does not follow the one before it"
        );
        next = end;
        let slot = exprs.node(root).first().index()..=root.index();
        let region = &ops[start..end];
        for (offset, op) in region.iter().enumerate() {
            let last = offset + 1 == region.len();
            let fits = match *op {
                Op::Answer { .. } | Op::ListTest { last: true, .. } => last,
                Op::ListTest { last: false, .. } => !last,
                Op::CallArgs { node, .. }
                | Op::TraceFunction { node, .. }
                | Op::Reference { node, .. }
                | Op::ClassAt { node, .. } => !last && slot.contains(&node.index()),
                Op::Const { .. }
                | Op::LoadConstant { .. }
                | Op::TraceLiteral { .. }
                | Op::Load { .. }
                | Op::TraceRead { .. }
                | Op::Arith { .. }
                | Op::Binary { .. }
                | Op::TraceOperator { .. }
                | Op::Prefix { .. }
                | Op::TracePrefix { .. }
                | Op::PushArg { .. }
                | Op::TraceArgument { .. }
                | Op::Send { .. }
                | Op::SendWith { .. }
                | Op::SendScope { .. }
                | Op::List { .. } => !last,
                _ => false,
            };
            assert!(
                fits,
                "the op at {} does not belong where it stands in the value region at {start}..{end}",
                start + offset
            );
        }
    }
    assert_eq!(
        next,
        ops.len(),
        "ops past the body's end lie in no value region"
    );
}

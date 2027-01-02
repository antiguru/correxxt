//! A store that can be skipped while two successive clauses run without
//! interruption. Keep both operations in the shared stream for tracing,
//! polling and entry at the second clause.

use super::{Chunk, Op};
use correxxt_core::ObjRef;

/// The regions exclude their opening ops. Demand exact shapes so no load,
/// callback, arithmetic failure or trace can observe the first value. Both
/// the simple variable and the temporary must be overwritten.
pub(super) fn pair(first: &[Op], second: &[Op]) -> bool {
    fn assignment(region: &[Op]) -> Option<(usize, u16)> {
        let [
            Op::Const { dst, .. } | Op::LoadConstant { dst, .. },
            Op::Store {
                at,
                src,
                shared: false,
                ..
            },
        ] = region
        else {
            return None;
        };
        (dst == src).then_some((at.resolved()?, *dst))
    }
    assignment(first).is_some_and(|target| assignment(second) == Some(target))
}

/// Even a literal can need the driver on first use. Both must already be
/// rooted before a run can pass the first write.
pub(super) fn warmed(chunk: &Chunk, first: &Op, second: &Op) -> Option<ObjRef> {
    let read = |op: &Op| match *op {
        Op::Const { konst, .. } => chunk.interned_konst(konst),
        Op::LoadConstant { symbol, .. } => chunk.interned_symbol(symbol),
        _ => ObjRef::NIL,
    };
    let value = read(second);
    (value != ObjRef::NIL && read(first) != ObjRef::NIL).then_some(value)
}

//! An op stream whose every register operand is inside the chunk's register
//! count, checked once when the chunk is built. The only way to a `Chunk`'s
//! ops is through this type.

use super::{Op, Refused, UseArgOp};

pub(crate) struct ValidOps(Vec<Op>);

impl ValidOps {
    pub(super) fn cache_bytes(&self) -> usize {
        self.0.capacity() * size_of::<Op>()
    }

    /// Accepts `ops` only if every register it names is below `registers`,
    /// and answers [`Refused::Operand`] otherwise: the compiler emitted an
    /// operand it never allocated.
    pub(crate) fn new(ops: Vec<Op>, registers: u16) -> Result<ValidOps, Refused> {
        let inside = |reg: u16| reg < registers;
        let arg = |reg: u16| reg == Op::ARG_OMITTED || reg < registers;
        let optional = |reg: Option<u16>| reg.is_none_or(inside);
        for op in &ops {
            let ok = match *op {
                Op::TraceKeyword { src, .. }
                | Op::LoopHeaderValue { src, .. }
                | Op::TraceFunction { src, .. }
                | Op::TraceLiteral { src }
                | Op::TraceRead { src, .. }
                | Op::TraceOperator { src, .. }
                | Op::TracePrefix { src, .. }
                | Op::Store { src, .. }
                | Op::Answer { src }
                | Op::ListDecide { src, .. }
                | Op::GuardTest { src, .. } => inside(src),
                Op::PushArg { src }
                | Op::TraceArgument { src }
                | Op::TargetArgument { src }
                | Op::Redirect { src, .. } => arg(src),
                Op::AssignTarget {
                    value,
                    parts,
                    count,
                    ..
                } => {
                    inside(value)
                        && (count == 0 || parts.checked_add(count - 1).is_some_and(inside))
                }
                Op::CallArgs { dst, .. }
                | Op::Const { dst, .. }
                | Op::LoadConstant { dst, .. }
                | Op::Load { dst, .. } => inside(dst),
                Op::CaseTest { case, src, dst, .. } => inside(case) && inside(src) && inside(dst),
                Op::Arith { lhs, rhs, dst, .. } | Op::Binary { lhs, rhs, dst, .. } => {
                    inside(lhs) && inside(rhs) && inside(dst)
                }
                Op::Prefix { src, dst, .. } => inside(src) && inside(dst),
                Op::Send { recv, dst, .. } => inside(recv) && inside(dst),
                Op::SendWith {
                    recv, dst, scope, ..
                } => inside(recv) && inside(dst) && (scope == Op::NO_SCOPE || inside(scope)),
                Op::SendScope { recv, scope } => inside(recv) && inside(scope),
                Op::Reference { dst, .. } | Op::ClassAt { dst, .. } => inside(dst),
                Op::List { dst, .. } => inside(dst),
                Op::Say { src, .. }
                | Op::Signal { src, .. }
                | Op::Return { src, .. }
                | Op::Queue { src, .. } => optional(src),
                Op::JumpUnless { reg, .. } | Op::ConditionJump { reg, .. } => inside(reg),
                Op::LoopTested { src, .. }
                | Op::SelectCase { src, .. }
                | Op::ExecValue { src, .. }
                | Op::ExecWith { src, .. }
                | Op::CommandOpen { src, .. }
                | Op::CallTarget { src, .. }
                | Op::CallDynamic { src, .. }
                | Op::UseArg(UseArgOp::BindDefault { src, .. })
                | Op::UseArg(UseArgOp::Hold { held: src, .. }) => inside(src),
                // An item's register, or an omitted position.
                Op::RaisePart {
                    part: crate::run::RaisePart::Item,
                    src,
                    ..
                } => arg(src),
                Op::RaisePart {
                    part:
                        crate::run::RaisePart::Description
                        | crate::run::RaisePart::Additional
                        | crate::run::RaisePart::Array
                        | crate::run::RaisePart::Result,
                    src,
                    ..
                } => inside(src),
                Op::RaisePart { src, .. } => src.checked_add(1).is_some_and(inside),
                Op::ForwardPart {
                    part: crate::run::ForwardPart::Method,
                    ..
                } => true,
                Op::ForwardPart { src, .. } => inside(src),
                Op::ParseBegin { src, base, .. } => {
                    arg(src)
                        && (base == Op::ARG_OMITTED
                            || base
                                .checked_add(crate::parse_template::WALK_REGISTERS - 1)
                                .is_some_and(inside))
                }
                Op::ParseStore { scratch, .. } => inside(scratch),
                // A run that resumes after a message-term target reads the
                // rest of a stopping walk's registers.
                Op::ParseRun { base, operand, .. } => {
                    let kept = if operand == Op::ARG_OMITTED {
                        crate::parse_template::STOPPING_WALK_REGISTERS
                    } else {
                        crate::parse_template::WALK_REGISTERS
                    };
                    arg(operand) && base.checked_add(kept - 1).is_some_and(inside)
                }
                Op::Clause { .. }
                | Op::CallingClause { .. }
                | Op::LoopRun { .. }
                | Op::LoopNext { .. }
                | Op::LoopTest { .. }
                | Op::TraceClause { .. }
                | Op::EndBranch
                | Op::EndWhen
                | Op::EnterWhen { .. }
                | Op::EnterOtherwise { .. }
                | Op::GuardEnter { .. }
                | Op::CallNamed { .. }
                | Op::Expose { .. }
                | Op::Exec { .. }
                | Op::Exhausted { .. }
                | Op::ReplyCheck { .. }
                | Op::UseArg(UseArgOp::CheckCount | UseArgOp::Bind { .. })
                | Op::Escape { .. }
                | Op::Jump { .. } => true,
            };
            if !ok {
                return Err(Refused::Operand);
            }
        }
        Ok(ValidOps(ops))
    }
}

impl std::ops::Deref for ValidOps {
    type Target = [Op];

    fn deref(&self) -> &[Op] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{Op, ValidOps};

    #[test]
    fn a_register_at_the_count_is_refused_and_one_below_it_is_accepted() {
        let op = |dst| Op::Const { dst, konst: 0 };
        assert!(ValidOps::new(vec![op(2)], 3).is_ok());
        assert!(ValidOps::new(vec![op(3)], 3).is_err());
        assert!(
            ValidOps::new(
                vec![Op::PushArg {
                    src: Op::ARG_OMITTED
                }],
                0
            )
            .is_ok()
        );
        assert!(ValidOps::new(vec![Op::PushArg { src: 0 }], 0).is_err());
    }
}

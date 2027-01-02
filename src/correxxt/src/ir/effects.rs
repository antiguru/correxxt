//! What a rewrite of the canonical stream must prove away. Each class
//! names a reason to stop, even if a particular execution is quiet.
//!
//! A slot number alone cannot establish that a store is dead. EXPOSE and
//! aliases can share the slot, VALUE and INTERPRET can read a name absent
//! from the stream, and native code can inspect the variable pool. Even a
//! private local must be recoverable at a condition, trace or side exit.

use super::Op;

/// The principal obligation, with conservative defaults for overlapping
/// effects. Unless narrowed by the operand and context, assume a helper
/// can allocate, raise a condition, call Rexx or native code, suspend,
/// observe and change variables, and invalidate dispatch assumptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Effect {
    /// The bytes are fixed. Materialization may still allocate.
    Literal,
    /// May dispatch. Immediate operands can prove a primitive case.
    Operator,
    /// Even a simple read can run a NOVALUE hook.
    Read,
    /// Includes writes through compound targets.
    Write,
    /// Can expose storage or create a reference to it.
    Alias,
    /// A pending argument must stay live through calls and exits.
    Argument,
    Trace,
    /// Includes polls, handler state and clause accounting.
    Control,
    Call,
    /// No narrower contract. Must retain the operation in order.
    Opaque,
}

impl Op {
    pub(super) fn effect(&self) -> Effect {
        match self {
            Op::Const { .. } | Op::LoadConstant { .. } => Effect::Literal,
            Op::Prefix { .. } | Op::Binary { .. } | Op::Arith { .. } => Effect::Operator,
            Op::Load { .. } | Op::ClassAt { .. } => Effect::Read,
            Op::Store { .. } | Op::ParseStore { .. } => Effect::Write,
            Op::Expose { .. } | Op::Reference { .. } | Op::UseArg(_) => Effect::Alias,
            Op::PushArg { .. } => Effect::Argument,
            Op::TraceKeyword { .. }
            | Op::TraceClause { .. }
            | Op::TraceArgument { .. }
            | Op::TargetArgument { .. }
            | Op::TraceFunction { .. }
            | Op::TraceLiteral { .. }
            | Op::TraceRead { .. }
            | Op::TraceOperator { .. }
            | Op::TracePrefix { .. } => Effect::Trace,
            Op::CallArgs { .. }
            | Op::CallNamed { .. }
            | Op::CallDynamic { .. }
            | Op::Send { .. }
            | Op::SendWith { .. }
            | Op::AssignTarget { .. } => Effect::Call,
            Op::Clause { .. }
            | Op::CallingClause { .. }
            | Op::LoopRun { .. }
            | Op::LoopNext { .. }
            | Op::LoopTest { .. }
            | Op::LoopTested { .. }
            | Op::SelectCase { .. }
            | Op::Answer { .. }
            | Op::ListDecide { .. }
            | Op::GuardTest { .. }
            | Op::EndBranch
            | Op::EndWhen
            | Op::EnterWhen { .. }
            | Op::EnterOtherwise { .. }
            | Op::GuardEnter { .. }
            | Op::Signal { .. }
            | Op::Return { .. }
            | Op::Exhausted { .. }
            | Op::Escape { .. }
            | Op::Jump { .. }
            | Op::JumpUnless { .. }
            | Op::ConditionJump { .. } => Effect::Control,
            Op::LoopHeaderValue { .. }
            | Op::ExecValue { .. }
            | Op::ExecWith { .. }
            | Op::CommandOpen { .. }
            | Op::Redirect { .. }
            | Op::ReplyCheck { .. }
            | Op::ForwardPart { .. }
            | Op::RaisePart { .. }
            | Op::CaseTest { .. }
            | Op::Say { .. }
            | Op::ParseBegin { .. }
            | Op::ParseRun { .. }
            | Op::Queue { .. }
            | Op::CallTarget { .. }
            | Op::Exec { .. }
            | Op::SendScope { .. }
            | Op::List { .. } => Effect::Opaque,
        }
    }
}

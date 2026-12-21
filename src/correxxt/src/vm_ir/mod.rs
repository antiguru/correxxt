//! Experimental typed integer IR. It has no executor and is not part of the
//! interpreter's ordinary dispatch. Lowering may decline anything not expressible
//! here instead of losing its effects.
//!
//! Clause checkpoints occur at block entry and are observable. Ordinary typed
//! operations do not invoke Rexx or access its heap. A metadata-only resume
//! block names the first not-yet-executed canonical instruction without
//! opening that clause. The verifier checks its local projection structurally,
//! not whether it is a complete host state map or whether predecessor effects
//! permit that resume. Verification grants no right to transfer a host PC,
//! move an observable boundary, or translate checked arithmetic failure into a
//! Rexx condition.

use std::collections::VecDeque;

/// Index into the program's slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(pub usize);

/// Index into the program's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockId(pub usize);

/// Index into the program's sites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteId(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    I64,
    Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    /// A write is visible in the canonical state; do not replay its clause.
    Local,
    /// Private to this IR and not captured by a resume map.
    Temp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotDecl {
    pub ty: Ty,
    pub kind: SlotKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResumeLocal {
    /// The canonical local's index, supplied by the lowering.
    pub local: u32,
    /// A visible value definitely initialized at the checkpoint or bailout entry.
    pub slot: Slot,
}

/// Source and resume metadata for a canonical instruction. A block may use
/// this as provenance for a checkpoint or a diagnostic bailout. Only a
/// checkpoint opens an observable clause. The instruction index is
/// body-relative; the lowering supplies the canonical provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub instruction: u32,
    /// One-based source line.
    pub line: u32,
    /// The initialized visible locals provided to a diagnostic resume.
    pub resume_locals: Vec<ResumeLocal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arg {
    Slot(Slot),
    I64(i64),
    Bool(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Predicate {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Closed scalar operations. Arithmetic denotes an exact signed integer
/// operation; it may leave this slice on overflow, not wrap nor raise a Rexx
/// condition here. There is no execution or implicit host fallback in this
/// crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Move {
        dst: Slot,
        src: Arg,
    },
    Add {
        dst: Slot,
        lhs: Arg,
        rhs: Arg,
    },
    Sub {
        dst: Slot,
        lhs: Arg,
        rhs: Arg,
    },
    Mul {
        dst: Slot,
        lhs: Arg,
        rhs: Arg,
    },
    Compare {
        dst: Slot,
        pred: Predicate,
        lhs: Arg,
        rhs: Arg,
    },
}

impl Op {
    /// Evaluate only an integer arithmetic leaf under a caller's exact
    /// operand domain. This is not a graph executor or host-continuation
    /// transfer; the caller still decides whether and how to commit.
    #[cfg(feature = "primitive-bridge")]
    pub(crate) fn checked_i64(
        self,
        mut read: impl FnMut(Arg) -> Option<i64>,
    ) -> Option<(Slot, i64)> {
        let (dst, value) = match self {
            Self::Add { dst, lhs, rhs } => (dst, read(lhs)?.checked_add(read(rhs)?)?),
            Self::Sub { dst, lhs, rhs } => (dst, read(lhs)?.checked_sub(read(rhs)?)?),
            Self::Mul { dst, lhs, rhs } => (dst, read(lhs)?.checked_mul(read(rhs)?)?),
            _ => return None,
        };
        Some((dst, value))
    }

    fn destination(self) -> Slot {
        match self {
            Self::Move { dst, .. }
            | Self::Add { dst, .. }
            | Self::Sub { dst, .. }
            | Self::Mul { dst, .. }
            | Self::Compare { dst, .. } => dst,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terminator {
    Jump(BlockId),
    Branch {
        test: Arg,
        yes: BlockId,
        no: BlockId,
    },
    Halt,
    /// Diagnostic only. Names an unexecuted canonical clause, without
    /// opening it. The terminal block contains no ops or checkpoint. The
    /// lowering must ensure predecessor effects permit this resume.
    Resume {
        site: SiteId,
    },
}

impl Terminator {
    fn successors(self) -> [Option<BlockId>; 2] {
        match self {
            Self::Jump(target) => [Some(target), None],
            Self::Branch { yes, no, .. } => [Some(yes), Some(no)],
            Self::Halt | Self::Resume { .. } => [None, None],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub checkpoint: Option<SiteId>,
    pub ops: Vec<Op>,
    pub end: Terminator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub slots: Vec<SlotDecl>,
    /// The slots initialized by the caller on the first entry only.
    pub inputs: Vec<Slot>,
    pub sites: Vec<Site>,
    pub blocks: Vec<Block>,
    pub entry: BlockId,
}

/// A checked view. The borrow means this result cannot survive a mutation of
/// the program. Structural verification is not host-semantic verification.
#[derive(Clone, Copy, Debug)]
pub struct Verified<'a>(&'a Program);

impl<'a> Verified<'a> {
    pub fn program(self) -> &'a Program {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    MissingEntry(BlockId),
    MissingTarget {
        from: BlockId,
        target: BlockId,
    },
    UnreachableBlock(BlockId),
    MissingSlot(Slot),
    DuplicateInput(Slot),
    WrongType {
        block: BlockId,
        expected: Ty,
        got: Ty,
    },
    Uninitialized {
        block: BlockId,
        slot: Slot,
    },
    ZeroSourceLine(SiteId),
    DuplicateSourceInstruction {
        first: SiteId,
        duplicate: SiteId,
    },
    UnknownCheckpoint {
        block: BlockId,
        site: SiteId,
    },
    ResumeTemporary {
        site: SiteId,
        slot: Slot,
    },
    DuplicateResumeLocal {
        site: SiteId,
        local: u32,
    },
    DuplicateResumeSlot {
        site: SiteId,
        slot: Slot,
    },
    UnknownResumeSite {
        block: BlockId,
        site: SiteId,
    },
    ResumeWithCheckpoint(BlockId),
    ResumeWithOps(BlockId),
}

impl Program {
    /// Check the entire CFG and all reachable paths, including the initial
    /// entry as a predecessor even if it also has a back edge. This treats
    /// both outcomes of a branch as possible, even for constant predicates.
    pub fn verify(&self) -> Result<Verified<'_>, VerifyError> {
        if self.entry.0 >= self.blocks.len() {
            return Err(VerifyError::MissingEntry(self.entry));
        }
        let mut initial = vec![false; self.slots.len()];
        for &input in &self.inputs {
            self.slot(input)?;
            if std::mem::replace(&mut initial[input.0], true) {
                return Err(VerifyError::DuplicateInput(input));
            }
        }
        self.verify_sites()?;
        for (n, block) in self.blocks.iter().enumerate() {
            let id = BlockId(n);
            for to in block.end.successors().into_iter().flatten() {
                if to.0 >= self.blocks.len() {
                    return Err(VerifyError::MissingTarget {
                        from: id,
                        target: to,
                    });
                }
            }
            if let Some(site) = block.checkpoint
                && site.0 >= self.sites.len()
            {
                return Err(VerifyError::UnknownCheckpoint { block: id, site });
            }
            if let Terminator::Resume { site } = block.end {
                if site.0 >= self.sites.len() {
                    return Err(VerifyError::UnknownResumeSite { block: id, site });
                }
                if block.checkpoint.is_some() {
                    return Err(VerifyError::ResumeWithCheckpoint(id));
                }
                if !block.ops.is_empty() {
                    return Err(VerifyError::ResumeWithOps(id));
                }
            }
            for op in &block.ops {
                self.slot(op.destination())?;
            }
        }

        let incoming = self.intersect_initialized(initial);
        for (n, block) in self.blocks.iter().enumerate() {
            let id = BlockId(n);
            let Some(mut initialized) = incoming[n].clone() else {
                return Err(VerifyError::UnreachableBlock(id));
            };
            let site = match block.end {
                Terminator::Resume { site } => Some(site),
                _ => block.checkpoint,
            };
            if let Some(site) = site {
                for local in &self.sites[site.0].resume_locals {
                    Self::initialized(&initialized, id, local.slot)?;
                }
            }
            for &op in &block.ops {
                self.verify_op(id, &initialized, op)?;
                initialized[op.destination().0] = true;
            }
            if let Terminator::Branch { test, .. } = block.end {
                self.expect_arg(id, &initialized, test, Ty::Bool)?;
            }
        }
        Ok(Verified(self))
    }

    fn verify_sites(&self) -> Result<(), VerifyError> {
        for (i, site) in self.sites.iter().enumerate() {
            let id = SiteId(i);
            if site.line == 0 {
                return Err(VerifyError::ZeroSourceLine(id));
            }
            if let Some(first) = self.sites[..i]
                .iter()
                .position(|other| other.instruction == site.instruction)
            {
                return Err(VerifyError::DuplicateSourceInstruction {
                    first: SiteId(first),
                    duplicate: id,
                });
            }
            for (index, local) in site.resume_locals.iter().enumerate() {
                if self.slot(local.slot)?.kind != SlotKind::Local {
                    return Err(VerifyError::ResumeTemporary {
                        site: id,
                        slot: local.slot,
                    });
                }
                if site.resume_locals[..index]
                    .iter()
                    .any(|other| other.local == local.local)
                {
                    return Err(VerifyError::DuplicateResumeLocal {
                        site: id,
                        local: local.local,
                    });
                }
                if site.resume_locals[..index]
                    .iter()
                    .any(|other| other.slot == local.slot)
                {
                    return Err(VerifyError::DuplicateResumeSlot {
                        site: id,
                        slot: local.slot,
                    });
                }
            }
        }
        Ok(())
    }

    /// Meet by intersection over every predecessor. Establish the fixed
    /// point before checking uses: a late-arriving predecessor can remove a
    /// bit previously contributed by the first path. An as-yet-unseen block
    /// has no incoming state, not an all-uninitialized state.
    fn intersect_initialized(&self, initial: Vec<bool>) -> Vec<Option<Vec<bool>>> {
        let mut incoming = vec![None; self.blocks.len()];
        incoming[self.entry.0] = Some(initial);
        let mut work = VecDeque::from([self.entry]);
        while let Some(id) = work.pop_front() {
            let Some(mut out) = incoming[id.0].clone() else {
                continue;
            };
            for op in &self.blocks[id.0].ops {
                out[op.destination().0] = true;
            }
            for target in self.blocks[id.0].end.successors().into_iter().flatten() {
                if let Some(old) = &mut incoming[target.0] {
                    let mut changed = false;
                    for (bit, transmitted) in old.iter_mut().zip(&out) {
                        if *bit && !transmitted {
                            *bit = false;
                            changed = true;
                        }
                    }
                    if changed {
                        work.push_back(target);
                    }
                } else {
                    incoming[target.0] = Some(out.clone());
                    work.push_back(target);
                }
            }
        }
        incoming
    }

    fn verify_op(&self, block: BlockId, initialized: &[bool], op: Op) -> Result<(), VerifyError> {
        let dst = self.slot(op.destination())?.ty;
        match op {
            Op::Move { src, .. } => self.expect_arg(block, initialized, src, dst),
            Op::Add { lhs, rhs, .. } | Op::Sub { lhs, rhs, .. } | Op::Mul { lhs, rhs, .. } => {
                Self::expect_type(block, Ty::I64, dst)?;
                self.expect_arg(block, initialized, lhs, Ty::I64)?;
                self.expect_arg(block, initialized, rhs, Ty::I64)
            }
            Op::Compare { lhs, rhs, .. } => {
                Self::expect_type(block, Ty::Bool, dst)?;
                self.expect_arg(block, initialized, lhs, Ty::I64)?;
                self.expect_arg(block, initialized, rhs, Ty::I64)
            }
        }
    }

    fn expect_arg(
        &self,
        block: BlockId,
        initialized: &[bool],
        arg: Arg,
        expected: Ty,
    ) -> Result<(), VerifyError> {
        let got = match arg {
            Arg::I64(_) => Ty::I64,
            Arg::Bool(_) => Ty::Bool,
            Arg::Slot(s) => {
                let decl = self.slot(s)?;
                Self::initialized(initialized, block, s)?;
                decl.ty
            }
        };
        Self::expect_type(block, expected, got)
    }

    fn expect_type(block: BlockId, expected: Ty, got: Ty) -> Result<(), VerifyError> {
        if expected == got {
            Ok(())
        } else {
            Err(VerifyError::WrongType {
                block,
                expected,
                got,
            })
        }
    }

    fn initialized(initialized: &[bool], block: BlockId, slot: Slot) -> Result<(), VerifyError> {
        if initialized[slot.0] {
            Ok(())
        } else {
            Err(VerifyError::Uninitialized { block, slot })
        }
    }

    fn slot(&self, slot: Slot) -> Result<SlotDecl, VerifyError> {
        self.slots
            .get(slot.0)
            .copied()
            .ok_or(VerifyError::MissingSlot(slot))
    }
}

#[cfg(test)]
mod tests;

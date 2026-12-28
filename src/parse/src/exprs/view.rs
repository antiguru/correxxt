//! A borrowed view of one expression node of an arena.
//!
//! Every method reads one node: a child is answered as another view, never
//! visited, so the view itself never walks.

use std::ops::Range;

use crate::symbols::SymbolId;

use super::{ExprId, Exprs, NodeKind};

/// One expression node, borrowed.
#[derive(Copy, Clone)]
pub struct ExprRef<'a> {
    exprs: &'a Exprs,
    id: ExprId,
}

impl<'a> ExprRef<'a> {
    /// The node's id in its arena.
    pub fn id(self) -> ExprId {
        self.id
    }

    /// The arena the node lives in.
    pub fn exprs(self) -> &'a Exprs {
        self.exprs
    }

    /// The byte range in the retained source, which contains every present
    /// child's span.
    pub fn span(self) -> Range<usize> {
        self.exprs.node(self.id).span()
    }

    /// The symbol of a simple variable, `None` for any other node.
    #[inline]
    pub fn variable(self) -> Option<SymbolId> {
        match self.exprs.node(self.id).kind() {
            NodeKind::Variable(id) => Some(*id),
            _ => None,
        }
    }
}

impl std::fmt::Debug for ExprRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExprRef")
            .field("span", &self.span())
            .finish()
    }
}

impl Exprs {
    /// The view of the node `id`.
    pub fn get(&self, id: ExprId) -> ExprRef<'_> {
        ExprRef { exprs: self, id }
    }

    /// The views of the subtree rooted at `root`, children before their
    /// parent, ending with `root`: the arena's `range` as views, without its
    /// `Omitted` nodes, which are read through their list and never viewed.
    pub fn subtree(&self, root: ExprId) -> impl Iterator<Item = ExprRef<'_>> {
        (self.node(root).first.index()..=root.index())
            .map(ExprId::after)
            .filter(|id| !matches!(self.node(*id).kind, NodeKind::Omitted))
            .map(|id| self.get(id))
    }
}

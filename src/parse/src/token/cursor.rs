//! The context every `parse_*` function is handed, and the cursor over one
//! clause's tokens.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use crate::exprs::{ExprId, Exprs, NodeKind};
use crate::scanner::ResourceBody;
use crate::selector::SelectorTable;
use crate::{ProgramSource, RequiredLanguageLevel};

use super::{Keywords, SymbolId, SymbolTable, Tag, Token};

/// Everything a `parse_*` function needs that is not the clause it is
/// parsing.
pub(crate) struct ParseCtx<'a> {
    /// Read by the instruction parser for `SourceKind`, which decides whether
    /// a label is error 47.1. The expression grammar needs only the tokens.
    pub(crate) source: &'a ProgramSource,
    pub(crate) tokens: &'a [Token],
    /// Read-only by the time parsing starts: `scan` has already interned every
    /// symbol in the program. It compares a clause's
    /// first symbol against the pre-interned keyword ids and recovers a
    /// label's spelling when `Program::labels` is built.
    pub(crate) symbols: &'a SymbolTable,
    /// The message names this parse has interned, which is what
    /// `NodeKind::Message` holds one of.
    pub(crate) selectors: &'a RefCell<SelectorTable>,
    /// The arena of the code body being parsed, which the body takes when it
    /// is finished. Every borrow of it lasts one statement, so no parse path
    /// holds one across a call that takes another.
    pub(crate) exprs: &'a RefCell<Exprs>,
    /// Every reserved *spelling* this parser recognises, pre-interned by `scan`
    /// before it reads any source, so their ids are fixed and every keyword
    /// test is an integer comparison. Keywords are NOT reserved words, so this
    /// is only ever consulted positionally.
    pub(crate) keywords: &'a Keywords,
    /// The `::RESOURCE` bodies `scan` copied out, keyed by the index of the
    /// `::` token that opened each directive.
    pub(crate) resources: &'a [ResourceBody],
    /// Collected only when translating an image.
    pub(crate) required_level: Option<&'a RequiredLanguage>,
}

impl ParseCtx<'_> {
    /// Pushes a node over the children pushed just before it (see
    /// [`Exprs::push`]).
    pub(crate) fn push(&self, kind: NodeKind, extent: Range<usize>) -> ExprId {
        self.exprs.borrow_mut().push(kind, extent)
    }

    /// Takes the arena built so far, leaving an empty one for the next body.
    pub(crate) fn take_exprs(&self) -> Exprs {
        std::mem::take(&mut *self.exprs.borrow_mut())
    }

    /// A call of a symbol name with `count` arguments, up to the last one
    /// given: it uses the built-in unless the body has a label of that name,
    /// which is only known once the body is read.
    pub(crate) fn note_symbol_call(&self, id: SymbolId, count: usize) {
        if let Some(required_level) = self.required_level
            && let Some(builtin) = builtin_level(self.symbols.name(id).as_bytes(), count)
        {
            required_level.pending.borrow_mut().push(builtin);
        }
    }

    /// The routine a `CALL ON` trap names: called with no arguments when the
    /// condition is raised, it uses the built-in unless the body has a label of
    /// that name, as a symbol call does.
    pub(crate) fn note_trap_call(&self, name: &[u8]) {
        if let Some(required_level) = self.required_level
            && let Some(builtin) = builtin_level(name, 0)
        {
            required_level.pending.borrow_mut().push(builtin);
        }
    }

    /// A call of a literal name, which skips internal labels.
    pub(crate) fn note_literal_call(&self, name: &[u8], count: usize) {
        if let Some(required_level) = self.required_level
            && let Some((_, level)) = builtin_level(name, count)
        {
            required_level.raise(level);
        }
    }

    /// A clause of a form that `level` introduced.
    pub(crate) fn note_level(&self, level: RequiredLanguageLevel) {
        if let Some(required_level) = self.required_level {
            required_level.raise(level);
        }
    }
}

/// The built-in that a call of `name` with `count` arguments reaches when it
/// raises the required level, and the level it raises it to
/// (r[env.invocation.rexxc.required-level]).
fn builtin_level(name: &[u8], count: usize) -> Option<(&'static [u8], RequiredLanguageLevel)> {
    match name {
        b"GC" => Some((b"GC", RequiredLanguageLevel::V6_06)),
        b"BEEP" => Some((b"BEEP", RequiredLanguageLevel::V6_07)),
        b"DIRECTORY" => Some((b"DIRECTORY", RequiredLanguageLevel::V6_07)),
        b"FILESPEC" => Some((b"FILESPEC", RequiredLanguageLevel::V6_07)),
        b"ERRORTEXT" if count > 1 => Some((b"ERRORTEXT", RequiredLanguageLevel::V6_07)),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct RequiredLanguage {
    pub(crate) level: Cell<RequiredLanguageLevel>,
    /// The symbol calls of the body being read that raise the level unless
    /// the body has a label of their name.
    pending: RefCell<Vec<(&'static [u8], RequiredLanguageLevel)>>,
}

impl RequiredLanguage {
    pub(crate) fn raise(&self, level: RequiredLanguageLevel) {
        self.level.set(self.level.get().max(level));
    }

    /// The label may appear after the call, so resolve it after parsing the body.
    pub(crate) fn finish_body(&self, has_label: impl Fn(&[u8]) -> bool) {
        for (name, level) in self.pending.take() {
            if !has_label(name) {
                self.raise(level);
            }
        }
    }
}

/// A position inside one clause's token range, not inside the whole vector,
/// so an expression parser cannot walk off the end of its clause.
pub(crate) struct TokenCursor {
    /// Index range into `ParseCtx::tokens` that this cursor may visit.
    range: Range<usize>,
    /// Next index to yield; always inside `range` or equal to `range.end`.
    pos: usize,
}

impl TokenCursor {
    /// The instruction parser builds one of these per clause, from
    /// `Clause::tokens`; the expression grammar is handed one already built.
    pub(crate) fn new(range: Range<usize>) -> Self {
        Self {
            pos: range.start,
            range,
        }
    }

    /// Index of the next token, or None at the end of the range.
    pub(crate) fn peek(&self) -> Option<usize> {
        (self.pos < self.range.end).then_some(self.pos)
    }

    /// Yield the next token index and step past it. Deliberately not called
    /// `next`: `clippy::should_implement_trait` fires on an inherent `next`
    /// with this signature, and the workspace runs clippy with `-D warnings`.
    pub(crate) fn advance(&mut self) -> Option<usize> {
        let i = self.peek()?;
        self.pos += 1;
        Some(i)
    }

    /// A next-real read without consuming: index of the next token that is not a
    /// blank.
    pub(crate) fn peek_real(&self, tokens: &[Token]) -> Option<usize> {
        let mut i = self.peek()?;
        while i < self.range.end && tokens[i].kind.tag() == Tag::Blank {
            i += 1;
        }
        (i < self.range.end).then_some(i)
    }

    /// The next token that is not a blank, consumed.
    pub(crate) fn advance_real(&mut self, tokens: &[Token]) -> Option<usize> {
        let i = self.peek_real(tokens)?;
        self.pos = i + 1;
        Some(i)
    }

    pub(crate) fn position(&self) -> usize {
        self.pos
    }

    /// Index of the first token this cursor may visit, whatever it has already
    /// yielded.
    pub(crate) fn start(&self) -> usize {
        self.range.start
    }

    /// One past the last token index this cursor may visit.
    pub(crate) fn end(&self) -> usize {
        self.range.end
    }
}

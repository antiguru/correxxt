//! A token: what it is and where it stands.

use std::ops::Range;

use correxxt_cast::CastFrom;

use crate::operator::Operator;
use crate::symbols::SymbolId;

/// What a token is.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum TokenKind {
    /// A symbol or a number. [`Token::symbol`] has its spelling.
    Symbol(SymbolKind),
    /// A string, a hexadecimal or a binary string. [`Tokens::value`] has its value.
    ///
    /// [`Tokens::value`]: crate::Tokens::value
    String,
    /// An operator of lex.operators.set. It is never [`Operator::Blank`] or
    /// [`Operator::Abuttal`], which are no tokens: [`Token::blank_before`] tells of
    /// the blank.
    Operator(Operator),
    /// An assignment operator of lex.clauses.assignment.op, by the operator before
    /// its `=`: `+=` is `Assignment(Operator::Plus)`. The `=` of a plain assignment
    /// is `Operator(Operator::Equal)`.
    Assignment(Operator),
    /// `(`
    LeftParenthesis,
    /// `)`
    RightParenthesis,
    /// `[`
    LeftBracket,
    /// `]`
    RightBracket,
    /// `,` where it does not continue a line.
    Comma,
    /// `:`
    Colon,
    /// `::`
    DoubleColon,
    /// `~`
    Tilde,
    /// `~~`
    DoubleTilde,
}

/// The role of a symbol, by its characters alone (lex.symbols.kinds).
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum SymbolKind {
    /// Starts with a digit, is a period alone, or is a number that starts with a
    /// period, also one that breaks off after its `E`, as `.5E` does.
    Constant,
    /// Any other symbol that starts with a period.
    Environment,
    /// Names a variable and holds no period.
    Simple,
    /// Names a variable, and its only period is its last character.
    Stem,
    /// Names a variable and holds a period elsewhere.
    Compound,
}

/// One token of a text, 16 bytes wide.
///
/// It holds no text: the value of a string comes from the [`Tokens`] that the token
/// is in, and the spelling of a symbol from the [`SymbolTable`] that they were read
/// with.
///
/// [`Tokens`]: crate::Tokens
/// [`SymbolTable`]: crate::SymbolTable
#[derive(Copy, Clone, Debug)]
pub struct Token {
    start: u32,
    end: u32,
    /// The index of the [`SymbolId`] of a symbol. Any other token has
    /// [`NOT_A_SYMBOL`] here, and a string whose value isn't in the text has the
    /// number of the value too.
    detail: u32,
    kind: TokenKind,
    before: Before,
}

/// The bit of `Token::detail` that no symbol has.
const NOT_A_SYMBOL: u32 = 1 << 31;

/// The `detail` of a token that has none.
const NO_DETAIL: u32 = u32::MAX;

/// What stands between a token and the one before it in its clause.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Before {
    /// Nothing, or comments alone.
    Nothing,
    /// The blank of lex.operators.blank.
    Blank,
    /// Blanks that have no effect, or no token.
    Apart,
}

impl Token {
    /// A token without a detail: anything but a symbol and a string whose value isn't
    /// in the text.
    pub(crate) fn new(kind: TokenKind, start: u32, end: u32, before: Before) -> Self {
        Token {
            start,
            end,
            detail: NO_DETAIL,
            kind,
            before,
        }
    }

    /// A symbol.
    pub(crate) fn of_symbol(
        kind: SymbolKind,
        id: SymbolId,
        start: u32,
        end: u32,
        before: Before,
    ) -> Self {
        let detail = u32::try_from(id.index())
            .ok()
            .filter(|index| index & NOT_A_SYMBOL == 0)
            .expect("fewer than 2^31 symbols");
        Token {
            detail,
            ..Token::new(TokenKind::Symbol(kind), start, end, before)
        }
    }

    /// A string whose value is number `value` of the values that aren't in the text.
    pub(crate) fn of_value(value: usize, start: u32, end: u32, before: Before) -> Self {
        let detail = u32::try_from(value)
            .ok()
            .filter(|value| *value < NO_DETAIL & !NOT_A_SYMBOL)
            .expect("fewer than 2^31 values");
        Token {
            detail: detail | NOT_A_SYMBOL,
            ..Token::new(TokenKind::String, start, end, before)
        }
    }

    /// For a string whose value isn't in the text, the number of the value.
    pub(crate) fn value_number(&self) -> Option<usize> {
        (self.kind == TokenKind::String && self.detail != NO_DETAIL)
            .then(|| usize::cast_from(self.detail & !NOT_A_SYMBOL))
    }

    /// What stands before the token.
    pub(crate) fn before(&self) -> Before {
        self.before
    }

    /// What the token is.
    pub fn kind(&self) -> TokenKind {
        self.kind
    }

    /// The bytes of the text that the token takes: the quote marks and the suffix of a
    /// string included, and for an operator whose characters are apart also what
    /// stands between them.
    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    /// The first byte of the token.
    pub fn start(&self) -> usize {
        usize::cast_from(self.start)
    }

    /// The byte after the last one of the token.
    pub fn end(&self) -> usize {
        usize::cast_from(self.end)
    }

    /// The spelling of a symbol, and `None` for any other token.
    pub fn symbol(&self) -> Option<SymbolId> {
        if self.detail & NOT_A_SYMBOL == 0 {
            SymbolId::from_index(usize::cast_from(self.detail))
        } else {
            None
        }
    }

    /// Whether the token is the symbol `id`. This compares two numbers, whatever the
    /// token is, so it is the way to look for a keyword.
    pub fn is_symbol(&self, id: SymbolId) -> bool {
        usize::cast_from(self.detail) == id.index()
    }

    /// Whether the token can be the name of a label: a symbol or a string.
    pub fn is_name(&self) -> bool {
        matches!(self.kind, TokenKind::Symbol(_) | TokenKind::String)
    }

    /// Whether the blank of lex.operators.blank stands before the token: a blank or a
    /// continuation between a symbol, a string, a `)` or a `]` and a symbol, a string,
    /// a `(` or a `[`. A blank anywhere else has no effect and doesn't count.
    ///
    /// The first token of a clause has none, but one that became the first by
    /// [`Reader::end_clause`](crate::Reader::end_clause) keeps its answer.
    pub fn blank_before(&self) -> bool {
        self.before == Before::Blank
    }

    /// Whether the token touches the one before it: nothing or only comments stand
    /// between them (lex.operators.adjacent). This holds for tokens of any kind, so
    /// the `(` in `f(` and in `=(` both touch.
    ///
    /// The first token of a clause touches none, but one that became the first by
    /// [`Reader::end_clause`](crate::Reader::end_clause) keeps its answer.
    pub fn touches_previous(&self) -> bool {
        self.before == Before::Nothing
    }
}

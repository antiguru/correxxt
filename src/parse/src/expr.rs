//! The expression grammar: hand-written recursive descent, per D10.

use std::ops::Range;

use interrexx_inventory::errors::{
    E11_1, E19_909, E20_917, E20_923, E20_930, E31_2, E31_3, E35_1, E35_901, E35_934, E36_901,
    E36_902, E37_1, E37_2, E37_901, Msg,
};

use crate::ast::PrefixOp;
use crate::exprs::{CallTarget, ExprId, NodeKind};
use crate::token::{
    Operator, ParseCtx, ParseError, SymbolClass, SymbolId, Tag, Token, TokenCursor, TokenKind,
};

/// How many levels of nested expression the parser descends before raising
/// `11.1` (`r[expr.index.nesting]`) instead of recursing one level deeper.
/// The native stack of the thread the interpreter parses on must hold this
/// many levels: `tests/deep.rs` recurses to this depth on that thread, so a
/// change that makes a level costlier shows there as an abort.
pub const MAX_EXPR_DEPTH: u32 = 50_000;

/// Dyadic operator precedence, from the precedence table.
fn precedence(op: Operator) -> u8 {
    match op {
        Operator::Backslash => 8,
        Operator::Power => 7,
        Operator::Multiply | Operator::Divide | Operator::IntDiv | Operator::Remainder => 6,
        Operator::Plus | Operator::Subtract => 5,
        Operator::Abuttal | Operator::Concatenate | Operator::Blank => 4,
        Operator::Equal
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
        | Operator::GreaterThanLessThan => 3,
        Operator::And => 2,
        Operator::Or | Operator::Xor => 1,
    }
}

/// Which tokens end the expression being parsed.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct Terminators(u32);

// Tasks 3.6 and 3.7 pick a set per instruction. Only `EOC`, `RIGHT` and
// `SQRIGHT` have a caller inside the grammar itself.
impl Terminators {
    /// End of clause. Carried for completeness and never read: the terminator
    /// test is true for an end of clause and for a comma whatever the flags
    /// say.
    pub(crate) const EOC: Terminators = Terminators(0x0000_0001);
    pub(crate) const RIGHT: Terminators = Terminators(0x0000_0002);
    pub(crate) const SQRIGHT: Terminators = Terminators(0x0000_0004);
    pub(super) const TO: Terminators = Terminators(0x0000_0008);
    const BY: Terminators = Terminators(0x0000_0010);
    const FOR: Terminators = Terminators(0x0000_0020);
    /// Picks up both `WHILE` and `UNTIL`.
    const WHILE: Terminators = Terminators(0x0000_0040);
    const WITH: Terminators = Terminators(0x0000_0100);
    const THEN: Terminators = Terminators(0x0000_0200);
    /// Gates every keyword check. Without it a symbol never terminates,
    /// however it is spelled.
    pub(super) const KEYWORD: Terminators = Terminators(0x1000_0000);

    /// A `DO`/`LOOP` control expression.
    pub(crate) const CONTROL: Terminators =
        Terminators(Self::KEYWORD.0 | Self::TO.0 | Self::BY.0 | Self::FOR.0 | Self::WHILE.0);
    /// A `WHILE`/`UNTIL` conditional.
    pub(crate) const COND: Terminators = Terminators(Self::KEYWORD.0 | Self::WHILE.0);
    /// A `DO ... OVER` collection expression. `OVER` itself is not a terminator.
    pub(crate) const OVER: Terminators = Terminators(Self::KEYWORD.0 | Self::FOR.0 | Self::WHILE.0);
    /// An `IF` or `WHEN` condition.
    pub(crate) const IF: Terminators = Terminators(Self::KEYWORD.0 | Self::THEN.0);
    /// `PARSE VALUE`'s source expression, which stops at `WITH`.
    pub(crate) const PARSE_WITH: Terminators = Terminators(Self::KEYWORD.0 | Self::WITH.0);

    fn has(self, flag: Terminators) -> bool {
        self.0 & flag.0 != 0
    }

    /// The union of two sets. Every real set is a named constant, so this
    /// exists only for the test that builds one no real set is.
    #[cfg(test)]
    pub(super) const fn with(self, flag: Terminators) -> Terminators {
        Terminators(self.0 | flag.0)
    }
}

// Positions in the `SUB_KEYWORDS` table, which `KeywordSet::index_of` returns.
// An entry's position is its meaning, so these are indices and not spellings.
// `tests::sub_keyword_indices_still_name_the_right_spellings` pins each one.
const SUBKEY_BY: usize = 5;
const SUBKEY_FOR: usize = 17;
const SUBKEY_THEN: usize = 41;
const SUBKEY_TO: usize = 42;
const SUBKEY_UNTIL: usize = 44;
const SUBKEY_WHILE: usize = 48;
const SUBKEY_WITH: usize = 49;

/// Parses one required expression, stopping at `term`.
pub(crate) fn parse_expr(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
    term: Terminators,
    missing: Msg<0>,
) -> Result<ExprId, ParseError> {
    let mut parser = Parser::new(ctx, cursor);
    match parser.expression(term)? {
        Some(expr) => Ok(expr),
        None => Err(parser.missing_expression(missing)),
    }
}

/// Parses an expression that may be absent, stopping at `term`.
pub(crate) fn parse_expression(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
    term: Terminators,
) -> Result<Option<ExprId>, ParseError> {
    Parser::new(ctx, cursor).expression(term)
}

/// Parses a conditional, where a comma-separated list is a logical AND.
pub(crate) fn parse_logical(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
    term: Terminators,
    missing: Msg<0>,
) -> Result<ExprId, ParseError> {
    Parser::new(ctx, cursor).logical(term, missing)
}

/// Parses a `WHEN`'s clause inside `SELECT CASE`: one or more values to compare
/// against the `SELECT`'s own expression.
pub(crate) fn parse_case_when_list(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
    term: Terminators,
) -> Result<Vec<ExprId>, ParseError> {
    Parser::new(ctx, cursor).comma_list(term, E35_934)
}

/// Parses an instruction's own argument list up to `closer`, which is
/// consumed. An omitted position is `None` and pushes no node, because an
/// instruction slot is no node's child.
pub(crate) fn parse_arg_list(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
    closer: Option<Tag>,
) -> Result<Vec<Option<ExprId>>, ParseError> {
    Parser::new(ctx, cursor).arg_list(closer, false)
}

/// Parses the expression inside a `(`, whose `(` is already consumed, and
/// consumes the `)`.
pub(crate) fn parse_paren_expression(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
) -> Result<Option<ExprId>, ParseError> {
    let mut parser = Parser::new(ctx, cursor);
    let opener = parser.cursor.position() - 1;
    let inner = parser.subexpression(Terminators::RIGHT)?;
    if parser.peek_tag() != Some(Tag::RightParen) {
        return Err(parser.unmatched(opener, false));
    }
    parser.advance();
    Ok(inner)
}

/// Parses the restricted expression form that `RAISE`, `FORWARD`, `USE ARG`
/// defaults and `ADDRESS ... WITH` accept.
pub(crate) fn parse_constant_expression(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
) -> Result<Option<ExprId>, ParseError> {
    let mut parser = Parser::new(ctx, cursor);
    parser.skip_blanks();
    let Some(token) = parser.peek() else {
        return Ok(None);
    };
    let at = parser.cursor.position();
    let span = token.span.clone();
    match &token.kind {
        TokenKind::Literal { value } => {
            parser.advance();
            Ok(Some(parser.literal(value, span)))
        }
        // A symbol that is not a variable, a stem or a compound, so a number, a
        // lone period, or a dot symbol.
        TokenKind::Symbol { id, class }
            if !matches!(
                class,
                SymbolClass::Variable | SymbolClass::Stem | SymbolClass::Compound
            ) =>
        {
            let kind = symbol_kind(*id, *class);
            parser.advance();
            Ok(Some(ctx.push(kind, span)))
        }
        TokenKind::LeftParen => {
            parser.advance();
            // A comma list is allowed in here, which is why this is
            // a full subexpression and not a single one.
            let inner = parser.full_subexpression(Terminators::RIGHT)?;
            if parser.peek_tag() != Some(Tag::RightParen) {
                return Err(parser.unmatched(at, false));
            }
            parser.advance();
            Ok(inner)
        }
        _ => Err(parser.invalid_at(Some(token))),
    }
}

/// Parses a term that is a message send, or reports that the clause does not
/// start with one.
pub(crate) fn parse_message_term(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
) -> Result<Option<ExprId>, ParseError> {
    Parser::new(ctx, cursor).message_term()
}

/// Parses a `PARSE` or `USE ARG` assignment target: a message term, or a
/// variable.
pub(crate) fn parse_variable_or_message_term(
    ctx: &ParseCtx,
    cursor: &mut TokenCursor,
) -> Result<Option<ExprId>, ParseError> {
    // The message-term attempt runs on a cursor of its own, because it may
    // consume tokens and come back empty and the fallback below has to see the
    // first token again. A term that comes back empty has rewound the arena
    // itself, so the fallback pushes onto what was there before.
    let mut trial = TokenCursor::new(cursor.start()..cursor.end());
    while trial.position() < cursor.position() {
        trial.advance();
    }
    if let Some(term) = Parser::new(ctx, &mut trial).message_term()? {
        *cursor = trial;
        // Converting the message into an assignment message belongs to whoever
        // executes it: the name it would append `=` to is
        // `NodeKind::Message`'s `name`, and the instruction node already records
        // that this term is an assignment target.
        return Ok(Some(term));
    }
    let mut parser = Parser::new(ctx, cursor);
    parser.skip_blanks();
    let Some(token) = parser.peek() else {
        return Ok(None);
    };
    let span = token.span.clone();
    let TokenKind::Symbol { id, class } = &token.kind else {
        return Ok(None);
    };
    let (id, class) = (*id, *class);
    need_variable(ctx, id, class, parser.clause_byte)?;
    parser.advance();
    Ok(Some(ctx.push(symbol_kind(id, class), span)))
}

/// Raises the error a non-variable symbol gets where a variable was required.
pub(crate) fn need_variable(
    ctx: &ParseCtx,
    id: SymbolId,
    class: SymbolClass,
    byte: usize,
) -> Result<(), ParseError> {
    if matches!(
        class,
        SymbolClass::Variable | SymbolClass::Stem | SymbolClass::Compound
    ) {
        return Ok(());
    }
    Err(not_a_variable(ctx, id, byte))
}

/// 31.3 for a symbol starting with `.`, 31.2 for any other, naming it.
#[cold]
#[inline(never)]
fn not_a_variable(ctx: &ParseCtx, id: SymbolId, byte: usize) -> ParseError {
    let name = ctx.symbols.name(id);
    let msg = if name.starts_with('.') { E31_3 } else { E31_2 };
    ParseError::raise(msg, byte, [name.as_bytes().to_vec()])
}

/// One expression parse in progress.
struct Parser<'a, 'c> {
    ctx: &'a ParseCtx<'a>,
    cursor: &'c mut TokenCursor,
    /// The byte offset every error is reported against.
    clause_byte: usize,
    /// How many levels of nested expression are currently open: a grouping
    /// `(...)` through `subterm`'s `TokenKind::LeftParen` arm, plus an
    /// argument list through `arg_list`, counted together against
    /// `MAX_EXPR_DEPTH` before descending one level further, so either raises
    /// `11.1` instead of exhausting the native stack.
    expr_depth: u32,
}

impl<'a, 'c> Parser<'a, 'c> {
    fn new(ctx: &'a ParseCtx<'a>, cursor: &'c mut TokenCursor) -> Self {
        let clause_byte = ctx
            .tokens
            .get(cursor.start())
            .map_or(0, |token| token.span.start);
        Parser {
            ctx,
            cursor,
            clause_byte,
            expr_depth: 0,
        }
    }

    #[cold]
    #[inline(never)]
    fn raise<const N: usize>(&self, msg: Msg<N>, inserts: [Vec<u8>; N]) -> ParseError {
        ParseError::raise(msg, self.clause_byte, inserts)
    }

    /// The error the caller names for an expression that is absent.
    #[cold]
    #[inline(never)]
    fn missing_expression(&self, msg: Msg<0>) -> ParseError {
        self.raise(msg, [])
    }

    /// 35.1 at `token`, `None` being the end of the clause.
    #[cold]
    #[inline(never)]
    fn invalid_at(&self, token: Option<&Token>) -> ParseError {
        self.raise(E35_1, [display_value(self.ctx, token)])
    }

    /// `msg` naming `op`, the operator left without its term.
    #[cold]
    #[inline(never)]
    fn operator_without_term(&self, msg: Msg<1>, op: Operator) -> ParseError {
        self.raise(msg, [op.spelling().as_bytes().to_vec()])
    }

    /// 20.930 naming `token`, `None` being the end of the clause.
    #[cold]
    #[inline(never)]
    fn not_a_reference(&self, token: Option<&Token>) -> ParseError {
        self.raise(E20_930, [display_value(self.ctx, token)])
    }

    /// Error 36's two sub-numbers, for the token at index `opener` with no
    /// matching closer: the inserts are its 1-based offset in its line, then
    /// the line.
    #[cold]
    #[inline(never)]
    fn unmatched(&self, opener: usize, bracket: bool) -> ParseError {
        let opener = &self.ctx.tokens[opener];
        debug_assert!(matches!(
            opener.kind,
            TokenKind::LeftParen | TokenKind::LeftBracket
        ));
        let source = self.ctx.source;
        let line = source.line_of(opener.span.start);
        let line_start = source.line_span(line).map_or(0, |span| span.start);
        let inserts = [
            (opener.span.start - line_start + 1)
                .to_string()
                .into_bytes(),
            source.message_line(line).to_string().into_bytes(),
        ];
        self.raise(if bracket { E36_902 } else { E36_901 }, inserts)
    }

    /// The next token, or `None` at the end of the clause.
    fn peek(&self) -> Option<&'a Token> {
        self.cursor.peek().map(|i| &self.ctx.tokens[i])
    }

    fn peek_tag(&self) -> Option<Tag> {
        self.peek().map(|token| token.kind.tag())
    }

    fn advance(&mut self) -> Option<&'a Token> {
        self.cursor.advance().map(|i| &self.ctx.tokens[i])
    }

    /// Steps past any blank operator, which is what a next-real read followed by
    /// a step back leaves behind.
    fn skip_blanks(&mut self) {
        while self.peek_tag() == Some(Tag::Blank) {
            self.cursor.advance();
        }
    }

    /// The next token that is not a blank, without consuming anything.
    fn peek_real(&self) -> Option<&'a Token> {
        let mut i = self.cursor.peek()?;
        while i < self.ctx.tokens.len() && self.ctx.tokens[i].kind.tag() == Tag::Blank {
            i += 1;
        }
        // The blank run cannot reach past the clause, because the scanner never
        // emits a blank before a clause terminator, so this index is still
        // inside the cursor's range.
        self.ctx.tokens.get(i)
    }

    /// `None` is an end of clause, which always terminates.
    fn is_terminator(&self, token: Option<&Token>, term: Terminators) -> bool {
        let Some(token) = token else { return true };
        match &token.kind {
            TokenKind::Eoc | TokenKind::Comma => true,
            TokenKind::RightParen => term.has(Terminators::RIGHT),
            TokenKind::RightBracket => term.has(Terminators::SQRIGHT),
            // Only a simple variable can be a keyword terminator, so `TO.`
            // and `1` never stop an expression however the flags are set.
            TokenKind::Symbol {
                id,
                class: SymbolClass::Variable,
            } if term.has(Terminators::KEYWORD) => {
                match self.ctx.keywords.sub_keywords.index_of(*id) {
                    Some(SUBKEY_TO) => term.has(Terminators::TO),
                    Some(SUBKEY_BY) => term.has(Terminators::BY),
                    Some(SUBKEY_FOR) => term.has(Terminators::FOR),
                    Some(SUBKEY_WHILE | SUBKEY_UNTIL) => term.has(Terminators::WHILE),
                    Some(SUBKEY_WITH) => term.has(Terminators::WITH),
                    Some(SUBKEY_THEN) => term.has(Terminators::THEN),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// The byte extent of tokens `from` up to the cursor's current position.
    fn extent(&self, from: usize) -> Range<usize> {
        let to = self.cursor.position();
        let start = self
            .ctx
            .tokens
            .get(from)
            .map_or(self.clause_byte, |token| token.span.start);
        let end = if to > from {
            self.ctx.tokens[to - 1].span.end
        } else {
            start
        };
        start..end
    }

    /// An `Omitted` node, with the empty span at the end of the token before
    /// the cursor: the omission follows that token, and the token at the
    /// cursor may be past the clause, where nothing has been read yet.
    fn omitted(&self) -> ExprId {
        let position = self.cursor.position();
        let at = if position > self.cursor.start() {
            self.ctx.tokens[position - 1].span.end
        } else {
            self.extent(position).start
        };
        self.ctx.push(NodeKind::Omitted, at..at)
    }

    /// A `Literal` leaf holding `value`.
    fn literal(&self, value: &[u8], span: Range<usize>) -> ExprId {
        let bytes = self.ctx.exprs.borrow_mut().push_bytes(value);
        self.ctx.push(NodeKind::Literal(bytes), span)
    }

    /// Skip to the first real token, then parse a full subexpression, where
    /// commas build a list.
    fn expression(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        self.skip_blanks();
        self.full_subexpression(term)
    }

    /// One or more comma-separated subexpressions, which become an
    /// array-building list when there is more than one.
    fn full_subexpression(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        let from = self.cursor.position();
        let mut parts: Vec<ExprId> = Vec::new();
        loop {
            let part = self.subexpression(term)?;
            let comma = self.peek_tag() == Some(Tag::Comma);
            match part {
                Some(part) => parts.push(part),
                // An omitted item is a node only inside a list, so it is
                // pushed once a comma shows there is one.
                None if comma || !parts.is_empty() => parts.push(self.omitted()),
                // A single subexpression that is absent: no list, no node.
                None => return Ok(None),
            }
            if comma {
                self.advance();
            } else {
                break;
            }
        }
        if let [part] = parts[..] {
            // A single subexpression is itself.
            return Ok(Some(part));
        }
        // Trailing omitted elements are kept here, unlike in an argument list:
        // measured, `(1,)~size` is 2 and `(1,,)~size` is 3, where `f(1,)`
        // passes one argument. The full-subexpression parse returns the total
        // where the argument-list parse returns the real count.
        let mut extent = self.extent(from);
        // A leading omitted item sits at the end of the token before the
        // first comma, so the list starts there for the item to lie inside it.
        extent.start = extent
            .start
            .min(self.ctx.exprs.borrow().node(parts[0]).span().start);
        let items = self.ctx.exprs.borrow_mut().push_edges(&parts);
        Ok(Some(self.ctx.push(NodeKind::List(items), extent)))
    }

    fn logical(&mut self, term: Terminators, missing: Msg<0>) -> Result<ExprId, ParseError> {
        let from = {
            self.skip_blanks();
            self.cursor.position()
        };
        let parts = self.comma_list(term, missing)?;
        if let [part] = parts[..] {
            return Ok(part);
        }
        let extent = self.extent(from);
        let items = self.ctx.exprs.borrow_mut().push_edges(&parts);
        Ok(self.ctx.push(NodeKind::Logical(items), extent))
    }

    /// The comma-separated loop that the logical list and the `SELECT CASE`
    /// `WHEN` list share.
    fn comma_list(
        &mut self,
        term: Terminators,
        missing: Msg<0>,
    ) -> Result<Vec<ExprId>, ParseError> {
        self.skip_blanks();
        let mut parts: Vec<ExprId> = Vec::new();
        loop {
            let Some(part) = self.subexpression(term)? else {
                return Err(self.missing_expression(missing));
            };
            parts.push(part);
            if self.peek_tag() == Some(Tag::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(parts)
    }

    /// A term, then dyadic operators by precedence. A comma always terminates.
    fn subexpression(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        let Some(left) = self.message_subterm(term)? else {
            return Ok(None);
        };
        self.binary_rest(left, 1, term).map(Some)
    }

    /// The precedence loop. `left` is the last node pushed, and so is every
    /// node this answers.
    fn binary_rest(
        &mut self,
        mut left: ExprId,
        min_prec: u8,
        term: Terminators,
    ) -> Result<ExprId, ParseError> {
        loop {
            let Some(token) = self.peek() else {
                return Ok(left);
            };
            if self.is_terminator(Some(token), term) {
                return Ok(left);
            }
            let op = match &token.kind {
                // A term where an operator was expected is an abuttal. A
                // zero-length operator token is synthesised and the term pushed
                // back, so nothing is consumed here either.
                TokenKind::Symbol { .. } | TokenKind::Literal { .. } | TokenKind::LeftParen => {
                    Operator::Abuttal
                }
                TokenKind::Blank => {
                    // A blank next to a terminator is not an operator, which is
                    // what stops `do i = 1 to 3 while x` concatenating `3` with
                    // `WHILE`. The blank is consumed even then, because the
                    // next-real read moved past it, so the blanks are skipped
                    // rather than left for the caller.
                    if self.is_terminator(self.peek_real(), term) {
                        self.skip_blanks();
                        return Ok(left);
                    }
                    Operator::Blank
                }
                // `\` is prefix-only. This is why `a \(1 = 2)` is 35.1 rather
                // than a concatenation.
                TokenKind::Operator(Operator::Backslash) => {
                    return Err(self.invalid_at(Some(token)));
                }
                TokenKind::Operator(op) => *op,
                // The TILDE, DTILDE and SQLEFT cases, which reattach the
                // message to the term already parsed. Reached whenever the left
                // term did not come back through `message_subterm`'s own
                // cascade loop, which is what a prefix `>` or `<` does:
                // `variable_reference_term` returns straight to the caller, so
                // the `~` in `>a~b` arrives here. So `r = >a~b` and `r = >a[1]`
                // both translate.
                TokenKind::Tilde | TokenKind::DTilde | TokenKind::LeftBracket => {
                    left = self.cascade(left, term)?;
                    continue;
                }
                TokenKind::RightParen => return Err(self.raise(E37_2, [])),
                TokenKind::RightBracket => return Err(self.raise(E37_901, [])),
                // `+=` and friends are assignments, not operators.
                _ => return Err(self.invalid_at(Some(token))),
            };
            let prec = precedence(op);
            if prec < min_prec {
                return Ok(left);
            }
            if op != Operator::Abuttal {
                self.advance();
            }
            let Some(right) = self.message_subterm(term)? else {
                return Err(self.operator_without_term(E35_1, op));
            };
            let right = self.binary_rest(right, prec + 1, term)?;
            left = push_binary(self.ctx, op, left, right);
        }
    }

    /// Prefix operators, then a subterm with every message send that follows it.
    fn message_subterm(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        // Every prefix operator of a run is read here, so the length of the run
        // costs no native stack.
        let mut run: Vec<(PrefixOp, std::ops::Range<usize>, Operator)> = Vec::new();
        let operand = loop {
            let Some(token) = self.peek() else {
                break None;
            };
            if self.is_terminator(Some(token), term) {
                break None;
            }
            if let TokenKind::Operator(op) = token.kind {
                let op_span = token.span.clone();
                let from = self.cursor.position();
                let prefix = match op {
                    Operator::Plus => PrefixOp::Plus,
                    Operator::Subtract => PrefixOp::Minus,
                    Operator::Backslash => PrefixOp::Not,
                    // A prefix `>` or `<` is not an operator: it takes a
                    // reference to a variable. Its message cascade is left to
                    // the caller's terminators
                    // (`r[expr.terms.message.reference]`).
                    Operator::LessThan | Operator::GreaterThan => {
                        self.advance();
                        break Some(self.variable_reference_term(from)?);
                    }
                    _ => return Err(self.invalid_at(Some(token))),
                };
                self.advance();
                run.push((prefix, op_span, op));
                continue;
            }
            let Some(atom) = self.subterm(term)? else {
                break None;
            };
            // A message cascade is part of the same expression term, and its
            // message names are parsed with the end-of-clause terminator rather
            // than the caller's set.
            break Some(self.cascade(atom, Terminators::EOC)?);
        };
        let Some(mut operand) = operand else {
            // The innermost operator is the one left without a term.
            return match run.last() {
                Some(&(_, _, op)) => Err(self.operator_without_term(E35_901, op)),
                None => Ok(None),
            };
        };
        // The last operator read is innermost, so the prefixes are built from
        // the end of the run. Wrapping the whole subterm rather than an atom is
        // what puts prefix operators above `**`: `-2 ** 2` is `(-2) ** 2`,
        // which is 4. A chain works, though `--` is a line comment so `- -2`
        // needs the blank.
        while let Some((op, span, _)) = run.pop() {
            operand = self.ctx.push(NodeKind::Prefix { op, operand }, span);
        }
        Ok(Some(operand))
    }

    /// Applies every `~`, `~~` and `[` that follows a term.
    fn cascade(&mut self, mut target: ExprId, term: Terminators) -> Result<ExprId, ParseError> {
        loop {
            match self.peek_tag() {
                Some(Tag::LeftBracket) => {
                    let from = self.cursor.position();
                    self.advance();
                    target = self.collection_message(target, from)?;
                }
                Some(tag @ (Tag::Tilde | Tag::DTilde)) => {
                    let from = self.cursor.position();
                    self.advance();
                    target = self.message(target, tag == Tag::DTilde, from, term)?;
                }
                _ => return Ok(target),
            }
        }
    }

    /// `target[args]`, which is the `[]` message. `target` is the last node
    /// pushed.
    fn collection_message(&mut self, target: ExprId, from: usize) -> Result<ExprId, ParseError> {
        let mut children = vec![target];
        children.extend(self.call_args(Some(Tag::RightBracket))?);
        let extent = self.extent(from);
        // Interned like a written name, where a pool of pre-made names would be
        // a second pool this crate does not have, and one pool that holds the
        // spelling however it was written is the same answer for a reader that
        // compares selectors.
        let name = self.ctx.selectors.borrow_mut().intern(b"[]");
        let children = self.ctx.exprs.borrow_mut().push_edges(&children);
        Ok(self.ctx.push(
            NodeKind::Message {
                name,
                cascade: false,
                scoped: false,
                children,
            },
            extent,
        ))
    }

    /// The message name, an optional `:superclass` override, and an optional
    /// argument list. `target` is the last node pushed.
    fn message(
        &mut self,
        target: ExprId,
        cascade: bool,
        from: usize,
        term: Terminators,
    ) -> Result<ExprId, ParseError> {
        // No blank is ever skipped here, and the next-token read does not skip
        // one either. A blank is only a token when the next real character
        // starts a symbol, a literal, `(` or `[`, and the previous token was a
        // symbol, a literal, `)` or `]`, so a `~` can have a blank on neither
        // side. So `"abc" ~ length` is 3.
        let name = match self.peek() {
            Some(token) if !self.is_terminator(Some(token), term) => match &token.kind {
                // Already upcased by the scanner.
                TokenKind::Symbol { id, .. } => self.ctx.symbols.name(*id).as_bytes().to_vec(),
                // A literal name is upcased too, per byte and so ASCII only:
                // `"abc"~'length'`, `"abc"~'LENGTH'` and `"abc"~"lEnGtH"` all
                // give 3.
                TokenKind::Literal { value } => {
                    value.iter().map(|b| b.to_ascii_uppercase()).collect()
                }
                // `a~[3]` is 19.909: a bracket is not a message name.
                _ => return Err(self.raise(E19_909, [])),
            },
            _ => return Err(self.raise(E19_909, [])),
        };
        // Interned upcased, which is where it is interned.
        let name = self.ctx.selectors.borrow_mut().intern(&name);
        self.advance();

        // The receiver, then the scope, then the arguments: the order they
        // are evaluated in.
        let mut children = vec![target];
        let scoped = self.peek_tag() == Some(Tag::Colon);
        if scoped {
            self.advance();
            children.push(self.super_class_term(term)?);
        }

        // Only a parenthesis directly abutted to the name is an argument
        // list. `a~m (1)` is a blank concatenation of `a~m` and `(1)`,
        // because the blank before `(` is a token.
        if self.peek_tag() == Some(Tag::LeftParen) {
            self.advance();
            children.extend(self.call_args(Some(Tag::RightParen))?);
        }

        let extent = self.extent(from);
        let children = self.ctx.exprs.borrow_mut().push_edges(&children);
        Ok(self.ctx.push(
            NodeKind::Message {
                name,
                cascade,
                scoped,
                children,
            },
            extent,
        ))
    }

    /// The `:superclass` override's term, which must pass
    /// A simple variable, a stem, a compound variable or a dot symbol.
    fn super_class_term(&mut self, term: Terminators) -> Result<ExprId, ParseError> {
        let Some(token) = self.peek() else {
            return Err(self.raise(E20_917, []));
        };
        if self.is_terminator(Some(token), term) {
            return Err(self.raise(E20_917, []));
        }
        let span = token.span.clone();
        // The variable-or-dot test reads only the subclass, so a literal token
        // cannot pass it whatever it holds, and this match on `Symbol` is the
        // same gate.
        let TokenKind::Symbol { id, class } = &token.kind else {
            return Err(self.raise(E20_917, []));
        };
        if !matches!(
            class,
            SymbolClass::Variable
                | SymbolClass::Stem
                | SymbolClass::Compound
                | SymbolClass::DotSymbol
        ) {
            return Err(self.raise(E20_917, []));
        }
        let kind = symbol_kind(*id, *class);
        self.advance();
        Ok(self.ctx.push(kind, span))
    }

    /// A prefix `>` or `<` on a simple variable or a stem: a leaf, because the
    /// variable is named and never evaluated.
    fn variable_reference_term(&mut self, from: usize) -> Result<ExprId, ParseError> {
        self.skip_blanks();
        let Some(token) = self.peek() else {
            return Err(self.not_a_reference(None));
        };
        let kind = match &token.kind {
            TokenKind::Symbol {
                id,
                class: SymbolClass::Variable,
            } => NodeKind::VariableReference {
                symbol: *id,
                stem: false,
            },
            TokenKind::Symbol {
                id,
                class: SymbolClass::Stem,
            } => NodeKind::VariableReference {
                symbol: *id,
                stem: true,
            },
            _ => return Err(self.not_a_reference(Some(token))),
        };
        self.advance();
        let extent = self.extent(from);
        Ok(self.ctx.push(kind, extent))
    }

    /// The arguments of a call or message up to `closer`, which is consumed:
    /// each a child, an omitted one an `Omitted` node, with the trailing
    /// omitted ones dropped.
    fn call_args(&mut self, closer: Option<Tag>) -> Result<Vec<ExprId>, ParseError> {
        let args = self.arg_list(closer, true)?;
        Ok(args.into_iter().flatten().collect())
    }

    /// Comma-separated arguments up to `closer`, which is consumed. With
    /// `nodes` an omitted position pushes an `Omitted` node, so every
    /// position answered is `Some`; without, it is `None` and pushes nothing.
    fn arg_list(
        &mut self,
        closer: Option<Tag>,
        nodes: bool,
    ) -> Result<Vec<Option<ExprId>>, ParseError> {
        // An argument list re-enters expression parsing, so
        // `f(f(f(...)))` and `a[a[a[...]]]` recurse once per nesting level
        // exactly as grouping parentheses do, through different code and off
        // the same stack. Counted against the same budget for the reason
        // `MAX_EXPR_DEPTH`'s doc gives.
        if self.expr_depth >= MAX_EXPR_DEPTH {
            return Err(self.raise(E11_1, []));
        }
        self.expr_depth += 1;
        let args = self.arg_list_inner(closer, nodes);
        // Decremented before the `?` in the caller's chain, so an error path
        // unwinds the count as faithfully as a success path. `arg_list` has
        // several early returns inside, which is why the body is a separate
        // function rather than this being a bracketed block.
        self.expr_depth -= 1;
        args
    }

    fn arg_list_inner(
        &mut self,
        closer: Option<Tag>,
        nodes: bool,
    ) -> Result<Vec<Option<ExprId>>, ParseError> {
        let bracket = closer == Some(Tag::RightBracket);
        // The `(` or `[` the caller consumed.
        let opener = self.cursor.position().wrapping_sub(1);
        let term = match closer {
            Some(Tag::RightBracket) => Terminators::SQRIGHT,
            Some(_) => Terminators::RIGHT,
            None => Terminators::EOC,
        };
        // Skips the blank a `CALL` keyword leaves before its first argument.
        self.skip_blanks();
        let mut args: Vec<Option<ExprId>> = Vec::new();
        let mut real = 0;
        // The arena as it stood after the last present argument, so that the
        // trailing `Omitted` nodes, the last pushed and no node's children
        // yet, are dropped by a rewind.
        let mut present = self.ctx.exprs.borrow().mark();
        loop {
            match self.subexpression(term)? {
                Some(arg) => {
                    args.push(Some(arg));
                    real = args.len();
                    present = self.ctx.exprs.borrow().mark();
                }
                None if nodes => args.push(Some(self.omitted())),
                None => args.push(None),
            }
            if self.peek_tag() == Some(Tag::Comma) {
                self.advance();
                continue;
            }
            break;
        }
        if let Some(closer) = closer {
            if self.peek_tag() != Some(closer) {
                return Err(self.unmatched(opener, bracket));
            }
            self.advance();
        }
        args.truncate(real);
        // Only expression lists (`nodes`) push `Omitted` nodes, so only they
        // rely on this rewind; for the others it truncates nothing.
        self.ctx.exprs.borrow_mut().rewind(present);
        Ok(args)
    }

    /// A subterm with at least one `~`, `~~` or `[` applied to it. A subterm
    /// that took none is rewound out of the arena.
    fn message_term(&mut self) -> Result<Option<ExprId>, ParseError> {
        let Some(token) = self.peek() else {
            return Ok(None);
        };
        if self.is_terminator(Some(token), Terminators::EOC) {
            return Ok(None);
        }
        // A fast path that exists to avoid allocating a variable slot for every
        // keyword instruction name in every code block. It is reproduced
        // because it also decides the answer: a simple variable followed by
        // neither a message operator nor a `(` is rejected here rather than
        // parsed and thrown away.
        if matches!(
            &token.kind,
            TokenKind::Symbol {
                class: SymbolClass::Variable,
                ..
            }
        ) {
            let next = self.ctx.tokens.get(self.cursor.position() + 1);
            let follows = next.map(|token| token.kind.tag());
            if !matches!(
                follows,
                Some(Tag::Tilde | Tag::DTilde | Tag::LeftBracket | Tag::LeftParen)
            ) {
                return Ok(None);
            }
        }
        // Taken before the subterm, which adopts no node pushed before it.
        let mark = self.ctx.exprs.borrow().mark();
        let Some(start) = self.subterm(Terminators::EOC)? else {
            return Ok(None);
        };
        // Only a term that actually took a message is one. `f(1)` parses as a
        // call here and then comes back `None`, which is why a bare `f(1)`
        // clause is a command.
        let mut applied = false;
        let mut target = start;
        loop {
            let from = self.cursor.position();
            match self.peek_tag() {
                Some(Tag::LeftBracket) => {
                    self.advance();
                    target = self.collection_message(target, from)?;
                }
                Some(tag @ (Tag::Tilde | Tag::DTilde)) => {
                    self.advance();
                    target = self.message(target, tag == Tag::DTilde, from, Terminators::EOC)?;
                }
                _ => break,
            }
            applied = true;
        }
        if !applied {
            self.ctx.exprs.borrow_mut().rewind(mark);
            return Ok(None);
        }
        Ok(Some(target))
    }

    /// The atoms.
    fn subterm(&mut self, term: Terminators) -> Result<Option<ExprId>, ParseError> {
        let Some(token) = self.peek() else {
            return Ok(None);
        };
        if self.is_terminator(Some(token), term) {
            return Ok(None);
        }
        let from = self.cursor.position();
        let span = token.span.clone();
        match &token.kind {
            TokenKind::LeftParen => {
                self.advance();
                // One more level would recurse past MAX_EXPR_DEPTH, so raise
                // 11.1 (r[expr.index.nesting]) rather than descending into
                // `full_subexpression` at all.
                if self.expr_depth >= MAX_EXPR_DEPTH {
                    return Err(self.raise(E11_1, []));
                }
                self.expr_depth += 1;
                // The enclosing terminators are dropped, because the brackets
                // disambiguate, and a comma list is allowed again in here.
                let inner = self.full_subexpression(Terminators::RIGHT);
                self.expr_depth -= 1;
                let Some(inner) = inner? else {
                    // `()` is 35.1.
                    return Err(self.invalid_at(Some(token)));
                };
                if self.peek_tag() != Some(Tag::RightParen) {
                    return Err(self.unmatched(from, false));
                }
                self.advance();
                // The parenthesised expression is returned unchanged, so
                // there is no node for the parentheses and the span still
                // covers only what built the node.
                Ok(Some(inner))
            }
            TokenKind::Symbol { id, class } => {
                let (id, class) = (*id, *class);
                self.advance();
                match self.peek_tag() {
                    Some(Tag::LeftParen) => {
                        self.advance();
                        let args = self.call_args(Some(Tag::RightParen))?;
                        self.ctx.note_symbol_call(id, args.len());
                        let extent = self.extent(from);
                        let args = self.ctx.exprs.borrow_mut().push_edges(&args);
                        Ok(Some(self.ctx.push(
                            NodeKind::Call {
                                target: CallTarget::Symbol(id),
                                args,
                            },
                            extent,
                        )))
                    }
                    Some(Tag::Colon) => {
                        self.advance();
                        self.qualified_symbol(id, from).map(Some)
                    }
                    _ => Ok(Some(self.ctx.push(symbol_kind(id, class), span))),
                }
            }
            TokenKind::Literal { value } => {
                self.advance();
                if self.peek_tag() == Some(Tag::LeftParen) {
                    self.advance();
                    let args = self.call_args(Some(Tag::RightParen))?;
                    self.ctx.note_literal_call(value, args.len());
                    let extent = self.extent(from);
                    let (args, name) = {
                        let mut exprs = self.ctx.exprs.borrow_mut();
                        (exprs.push_edges(&args), exprs.push_bytes(value))
                    };
                    return Ok(Some(self.ctx.push(
                        NodeKind::Call {
                            target: CallTarget::Literal(name),
                            args,
                        },
                        extent,
                    )));
                }
                Ok(Some(self.literal(value, span)))
            }
            TokenKind::Operator(op) => match op {
                // Not this function's business: `message_subterm` handles a
                // prefix operator, so report nothing found rather than an
                // error. Unreachable from there.
                Operator::Plus | Operator::Subtract | Operator::Backslash => Ok(None),
                Operator::LessThan | Operator::GreaterThan => {
                    self.advance();
                    self.variable_reference_term(from).map(Some)
                }
                _ => Err(self.invalid_at(Some(token))),
            },
            TokenKind::RightParen => Err(self.raise(E37_2, [])),
            TokenKind::RightBracket => Err(self.raise(E37_901, [])),
            // 37.1, which cannot be reached: a comma always terminates, so
            // the terminator check above caught it.
            TokenKind::Comma => Err(self.raise(E37_1, [])),
            // A blank, a colon, a `::` or a `[` where a term was expected.
            // `a [1]` is 35.1 for exactly this reason.
            _ => Err(self.invalid_at(Some(token))),
        }
    }

    /// `ns:name`, either a qualified call or a class lookup.
    fn qualified_symbol(&mut self, namespace: SymbolId, from: usize) -> Result<ExprId, ParseError> {
        let Some(token) = self.peek() else {
            return Err(self.raise(E20_923, []));
        };
        let TokenKind::Symbol { id: name, .. } = token.kind else {
            return Err(self.raise(E20_923, []));
        };
        self.advance();
        // Only an immediately following parenthesis makes this a call.
        if self.peek_tag() == Some(Tag::LeftParen) {
            self.advance();
            let args = self.call_args(Some(Tag::RightParen))?;
            let extent = self.extent(from);
            let args = self.ctx.exprs.borrow_mut().push_edges(&args);
            return Ok(self.ctx.push(
                NodeKind::QualifiedCall {
                    namespace,
                    name,
                    args,
                },
                extent,
            ));
        }
        let extent = self.extent(from);
        Ok(self
            .ctx
            .push(NodeKind::ClassResolver { namespace, name }, extent))
    }
}

/// What an error insert shows for `token`, `None` being the end of the clause.
pub(crate) fn display_value(ctx: &ParseCtx, token: Option<&Token>) -> Vec<u8> {
    let Some(token) = token else {
        return b";".to_vec();
    };
    let text: &[u8] = match &token.kind {
        TokenKind::Symbol { id, .. } => ctx.symbols.name(*id).as_bytes(),
        TokenKind::Literal { value } => value,
        TokenKind::Operator(op) => op.spelling().as_bytes(),
        TokenKind::Assignment(op) => return format!("{}=", op.spelling()).into_bytes(),
        TokenKind::Blank => b" ",
        TokenKind::Eoc => b";",
        TokenKind::Comma => b",",
        TokenKind::LeftParen => b"(",
        TokenKind::RightParen => b")",
        TokenKind::LeftBracket => b"[",
        TokenKind::RightBracket => b"]",
        TokenKind::Colon => b":",
        TokenKind::Tilde => b"~",
        TokenKind::DTilde => b"~~",
        TokenKind::DColon => b"::",
        TokenKind::Null | TokenKind::Prefix | TokenKind::Point | TokenKind::Continue => b"",
    };
    text.to_vec()
}

/// The leaf node a symbol token stands for, from its scanned class.
pub(crate) fn symbol_kind(id: SymbolId, class: SymbolClass) -> NodeKind {
    match class {
        SymbolClass::Dummy | SymbolClass::Constant => NodeKind::Constant(id),
        SymbolClass::Variable => NodeKind::Variable(id),
        SymbolClass::Stem => NodeKind::Stem(id),
        SymbolClass::Compound => NodeKind::Compound(id),
        SymbolClass::DotSymbol => NodeKind::DotVariable(id),
    }
}

/// Pushes `left op right` over its operands, which are the two subtrees
/// pushed last, `right`'s after `left`'s. The node spans from its left
/// operand to its right.
pub(crate) fn push_binary(ctx: &ParseCtx, op: Operator, left: ExprId, right: ExprId) -> ExprId {
    let extent = {
        let exprs = ctx.exprs.borrow();
        exprs.node(left).span().start..exprs.node(right).span().end
    };
    ctx.push(NodeKind::Binary { op, left, right }, extent)
}

#[cfg(test)]
mod differential;
#[cfg(test)]
mod tests;

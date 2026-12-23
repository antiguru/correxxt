//! Reads expressions from tokens and builds their tree.

mod reading;

use correxxt_inventory::errors::{self, Msg};

use crate::error::ParseError;
use crate::exprs::{CallTarget, EdgeRange, ExprId, Exprs, NodeKind};
use crate::level::RequiredLevel;
use crate::operator::Operator;
use crate::reader::Reader;
use crate::selector::{Selector, SelectorTable};
use crate::symbols::{SymbolId, SymbolTable};
use crate::token::{SymbolKind, Token, TokenKind};
use reading::{Extent, Reading, Stacks, Term};

/// How deep parentheses, arguments and subscripts may be nested in one expression,
/// counted together (expr.index.nesting).
pub const MAX_EXPR_DEPTH: usize = 50_000;

/// Reads the expressions of a program, one at a time, and builds their trees. One parser
/// serves a whole program, so that every use of a message name has the same
/// [`Selector`].
///
/// The trees of one body of code share one [`Exprs`], which the parser holds until
/// [`end_body`](Self::end_body) gives it away.
///
/// # What the methods have in common
///
/// Each method that takes a [`Reader`] reads one thing from the token where the reader
/// stands, within the clause that the reader is in.
///
/// * With `Ok` the reader stands before the first token that doesn't belong to what was
///   read. That is the end of the clause, the keyword that ended an expression, or
///   whatever follows a term. The caller looks at that token itself.
/// * `Ok(None)` stands for something that is missing, or that is something else. Then
///   nothing of it is in the tree.
/// * With `Err` nothing of it is in the tree either, and the reader stands somewhere in
///   the clause. The error stands at the start of the clause, and the caller adds the
///   part of the text that the report shows ([`ParseError::echoing`]).
///
/// `until` holds the keywords that end an expression, such as `&[keywords::THEN]`. They
/// do so only where a term or an operator could start, outside of parentheses, brackets
/// and arguments (lex.clauses.implied). With an empty list only the end of the clause
/// ends it.
///
/// An [`ExprId`] is good for the [`Exprs`] of the body in which it was read. Every one
/// that a method answers has to become part of an instruction or of another expression,
/// as [`Exprs::check`] asks.
pub struct ExprParser<'s> {
    symbols: &'s mut SymbolTable,
    selectors: SelectorTable,
    exprs: Exprs,
    required: Option<RequiredLevel>,
    /// Empty between two expressions but for its memory.
    stacks: Stacks,
}

impl<'s> ExprParser<'s> {
    /// A parser for a text whose symbols are in `symbols`: the table that the text was
    /// scanned with.
    pub fn new(symbols: &'s mut SymbolTable) -> Self {
        ExprParser {
            symbols,
            selectors: SelectorTable::new(),
            exprs: Exprs::default(),
            required: None,
            stacks: Stacks::default(),
        }
    }

    /// This parser, which now also collects the level of the language that the program
    /// needs.
    #[must_use]
    pub fn requiring_level(mut self) -> Self {
        self.required = Some(RequiredLevel::default());
        self
    }

    /// The symbols of the text.
    pub fn symbols(&self) -> &SymbolTable {
        self.symbols
    }

    /// The symbols of the text, to add to them.
    pub fn symbols_mut(&mut self) -> &mut SymbolTable {
        self.symbols
    }

    /// The expressions of the body that is being read.
    pub fn exprs(&self) -> &Exprs {
        &self.exprs
    }

    /// The expressions of the body that is being read, to add nodes that no text spells
    /// out.
    pub(crate) fn exprs_mut(&mut self) -> &mut Exprs {
        &mut self.exprs
    }

    /// The selector of the message `name`, which is taken as it is.
    #[allow(dead_code, reason = "for the code that reads instructions")]
    pub(crate) fn selector(&mut self, name: &[u8]) -> Selector {
        self.selectors.intern(name)
    }

    /// Ends a body of code and gives its expressions away. The next expression is the
    /// first one of another body.
    ///
    /// `has_label` tells whether the body has a label of a name, given in the characters
    /// that the label has. It is asked only when the level of the language is collected,
    /// and only about names that matter for it, so it need not be fast.
    pub fn end_body(&mut self, has_label: impl Fn(&[u8]) -> bool) -> Exprs {
        if let Some(required) = &mut self.required {
            required.end_body(has_label);
        }
        std::mem::take(&mut self.exprs)
    }

    /// What was collected of the level that the program needs, and `None` unless
    /// [`requiring_level`](Self::requiring_level) asked for it. The calls in expressions
    /// are noted already. The caller notes everything else that counts, the calls of CALL
    /// and CALL ON among them.
    pub fn required_level(&mut self) -> Option<&mut RequiredLevel> {
        self.required.as_mut()
    }

    /// Reads an expression up to the end of the clause or up to one of `until`. A comma
    /// makes an array of it (expr.terms.array.bare). `None` when the expression is
    /// missing.
    pub fn expression(
        &mut self,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
    ) -> Result<Option<ExprId>, ParseError> {
        self.all_or_nothing(|parser| {
            let first = parser.item(reader, until)?;
            if !is_comma_next(reader) {
                return Ok(first);
            }
            let omitted = |parser: &mut Self, reader: &Reader<'_>| {
                let at = reader
                    .peek()
                    .map_or(reader.clause().range().end, Token::start);
                Ok(parser.exprs.push(NodeKind::Omitted, at..at))
            };
            let first = match first {
                Some(first) => first,
                None => omitted(parser, reader)?,
            };
            let items = parser.items_after(first, reader, until, omitted)?;
            Ok(Some(parser.list(&items, NodeKind::List)))
        })
    }

    /// Reads the condition of IF, WHEN, WHILE, UNTIL or GUARD up to the end of the clause
    /// or up to one of `until`. Several expressions with commas between them are one
    /// [`Logical`](crate::NodeKind::Logical) node (instr.if.list).
    ///
    /// # Errors
    ///
    /// `missing` with `values`, the values that its message shows, when the condition or
    /// one of its items is missing.
    pub fn condition<const N: usize>(
        &mut self,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
        missing: Msg<N>,
        values: [&str; N],
    ) -> Result<ExprId, ParseError> {
        let missing = |_: &mut Self, reader: &Reader<'_>| {
            let values = values.map(|value| value.as_bytes().to_vec());
            Err(error(reader, missing, values))
        };
        self.all_or_nothing(|parser| {
            let first = match parser.item(reader, until)? {
                Some(first) => first,
                None => missing(parser, reader)?,
            };
            if !is_comma_next(reader) {
                return Ok(first);
            }
            let items = parser.items_after(first, reader, until, missing)?;
            Ok(parser.list(&items, NodeKind::Logical))
        })
    }

    /// Reads the values of a WHEN in a SELECT CASE (instr.select.case), at least one, up
    /// to the end of the clause or up to one of `until`.
    ///
    /// # Errors
    ///
    /// 35.934 when a value is missing.
    pub fn values(
        &mut self,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
    ) -> Result<Vec<ExprId>, ParseError> {
        let missing = |_: &mut Self, reader: &Reader<'_>| Err(error(reader, errors::E35_934, []));
        self.all_or_nothing(|parser| {
            let first = match parser.item(reader, until)? {
                Some(first) => first,
                None => missing(parser, reader)?,
            };
            parser.items_after(first, reader, until, missing)
        })
    }

    /// Reads arguments up to the end of the clause, as CALL has them. An omitted one is
    /// `None`, and those omitted at the end are not in the list. So its length is the
    /// number of arguments that [`RequiredLevel`] asks for.
    pub fn arguments(
        &mut self,
        reader: &mut Reader<'_>,
    ) -> Result<Vec<Option<ExprId>>, ParseError> {
        self.all_or_nothing(|parser| {
            let first = parser.item(reader, &[])?;
            let mut arguments = parser.items_after(first, reader, &[], |_, _| Ok(None))?;
            drop_omitted_end(&mut arguments);
            Ok(arguments)
        })
    }

    /// Reads a list of arguments in parentheses, with the parentheses, as ARRAY has them in
    /// RAISE and FORWARD. The reader stands before the `(`. The list is like that of
    /// [`arguments`](Self::arguments): an omitted item is `None`, those omitted at the end
    /// are not in it, and `()` is an empty list. The parentheses count for the depth.
    ///
    /// # Errors
    ///
    /// 36.901 when the `)` is missing, and 37.901 when a `]` stands in its place.
    ///
    /// # Panics
    ///
    /// When the next token is no `(`.
    pub fn parenthesized_arguments(
        &mut self,
        reader: &mut Reader<'_>,
    ) -> Result<Vec<Option<ExprId>>, ParseError> {
        let at = pass_parenthesis(reader);
        self.all_or_nothing(|parser| {
            let mut arguments = Vec::new();
            loop {
                let argument = parser.read(reader, &[], Extent::Item { at })?;
                arguments.push(argument.map(|argument| argument.node));
                // The comma, or the `)`.
                let end = reader.next_token().map(Token::kind);
                if end != Some(TokenKind::Comma) {
                    break;
                }
            }
            drop_omitted_end(&mut arguments);
            Ok(arguments)
        })
    }

    /// Reads one expression in parentheses, with the parentheses. The reader stands before
    /// the `(`. `None` when there is nothing between them.
    ///
    /// # Errors
    ///
    /// 36.901 for a comma that stands between these parentheses and in no others.
    ///
    /// # Panics
    ///
    /// When the next token is no `(`.
    pub fn parenthesized(&mut self, reader: &mut Reader<'_>) -> Result<Option<ExprId>, ParseError> {
        self.in_parentheses(reader, false)
    }

    /// Reads a constant expression: a string, a constant symbol, an environment symbol or
    /// an expression in parentheses, where a comma makes an array. `None` at the end of
    /// the clause and for empty parentheses.
    ///
    /// # Errors
    ///
    /// 35.1 when another token comes.
    pub fn constant_expression(
        &mut self,
        reader: &mut Reader<'_>,
    ) -> Result<Option<ExprId>, ParseError> {
        let Some(&token) = reader.peek() else {
            return Ok(None);
        };
        match token.kind() {
            TokenKind::LeftParenthesis => return self.in_parentheses(reader, true),
            TokenKind::String => {
                let value = reader.value(&token).expect("a string has a value");
                let value = self.exprs.push_bytes(value);
                reader.next_token();
                let node = self.exprs.push(NodeKind::Literal(value), token.range());
                return Ok(Some(node));
            }
            TokenKind::Symbol(SymbolKind::Constant | SymbolKind::Environment) => {
                reader.next_token();
                return Ok(Some(self.symbol(&token)));
            }
            _ => {}
        }
        let found = self.shown(reader, Some(&token));
        Err(error(reader, errors::E35_1, [found]))
    }

    /// Reads a term with at least one message or subscript after it
    /// (instr.message.clause). `None` when there is none here. Then the reader stands
    /// where it stood before, and the caller reads the clause in another way.
    ///
    /// An error in a term is raised also when no message follows the term. Only a symbol
    /// that is followed by no `~`, `~~`, `[` or `(` is known to be none without looking
    /// further, and by no `:` where the symbol is no simple one.
    pub fn message(&mut self, reader: &mut Reader<'_>) -> Result<Option<ExprId>, ParseError> {
        if !may_be_message(reader) {
            return Ok(None);
        }
        let start = reader.position();
        let before = (self.exprs.mark(), self.required);
        let term = self.all_or_nothing(|parser| parser.read(reader, &[], Extent::Term))?;
        match term {
            Some(term) if term.is_message => Ok(Some(term.node)),
            _ => {
                self.exprs.rewind(before.0);
                self.required = before.1;
                reader.go_to(start);
                Ok(None)
            }
        }
    }

    /// Reads a target of USE ARG or PARSE: a [`message`](Self::message) term or a variable
    /// of any kind. `None` when neither is here. Then the reader stands where it stood
    /// before.
    ///
    /// # Errors
    ///
    /// Those of [`check_variable`](Self::check_variable) for a symbol that is no variable.
    pub fn target(&mut self, reader: &mut Reader<'_>) -> Result<Option<ExprId>, ParseError> {
        if let Some(message) = self.message(reader)? {
            return Ok(Some(message));
        }
        let Some(token) = reader.peek().filter(|token| token.symbol().is_some()) else {
            return Ok(None);
        };
        self.check_variable(reader, token)?;
        reader.next_token();
        Ok(Some(self.symbol(token)))
    }

    /// Checks that `token`, a symbol of the clause that `reader` is in, names a variable:
    /// a simple one, a stem or a compound one.
    ///
    /// # Errors
    ///
    /// 31.3 when the symbol starts with a period, and 31.2 otherwise.
    ///
    /// # Panics
    ///
    /// When `token` is no symbol.
    pub fn check_variable(&self, reader: &Reader<'_>, token: &Token) -> Result<(), ParseError> {
        let TokenKind::Symbol(kind) = token.kind() else {
            panic!("a symbol is checked");
        };
        if matches!(
            kind,
            SymbolKind::Simple | SymbolKind::Stem | SymbolKind::Compound
        ) {
            return Ok(());
        }
        // lex.symbols.constant, lex.symbols.environment
        let name = self.shown(reader, Some(token));
        let message = match name.first() {
            Some(b'.') => errors::E31_3,
            _ => errors::E31_2,
        };
        Err(error(reader, message, [name]))
    }

    /// The value that a message shows for `token`, or for the end of the clause when it is
    /// `None`: the name of a symbol in upper case, the value of a string, any other token
    /// as [`Operator::spelling`] and the program write it, and `;` for the end.
    pub fn shown(&self, reader: &Reader<'_>, token: Option<&Token>) -> Vec<u8> {
        let Some(token) = token else {
            return b";".into();
        };
        let text: &str = match token.kind() {
            TokenKind::Symbol(_) => {
                let id = token.symbol().expect("a symbol has an id");
                self.symbols.name(id)
            }
            TokenKind::String => {
                return reader.value(token).expect("a string has a value").into();
            }
            TokenKind::Operator(op) => op.spelling(),
            TokenKind::Assignment(op) => return format!("{}=", op.spelling()).into(),
            TokenKind::LeftParenthesis => "(",
            TokenKind::RightParenthesis => ")",
            TokenKind::LeftBracket => "[",
            TokenKind::RightBracket => "]",
            TokenKind::Comma => ",",
            TokenKind::Colon => ":",
            TokenKind::DoubleColon => "::",
            TokenKind::Tilde => "~",
            TokenKind::DoubleTilde => "~~",
        };
        text.into()
    }

    /// Adds a node for `token`, a symbol of any kind.
    ///
    /// # Panics
    ///
    /// When `token` is no symbol.
    pub fn symbol(&mut self, token: &Token) -> ExprId {
        let (TokenKind::Symbol(kind), Some(id)) = (token.kind(), token.symbol()) else {
            panic!("a node for a symbol");
        };
        let kind = match kind {
            SymbolKind::Constant => NodeKind::Constant(id),
            SymbolKind::Environment => NodeKind::DotVariable(id),
            SymbolKind::Simple => NodeKind::Variable(id),
            SymbolKind::Stem => NodeKind::Stem(id),
            SymbolKind::Compound => NodeKind::Compound(id),
        };
        self.exprs.push(kind, token.range())
    }

    /// Adds the operator `op` on two expressions. They must be the last two that were
    /// added, first `left` and then `right`, and in no other expression yet. For `x += 1`
    /// the caller adds the node of `x` before it reads the expression.
    pub fn binary(&mut self, op: Operator, left: ExprId, right: ExprId) -> ExprId {
        let range = self.exprs.node(right).span();
        self.exprs.push(NodeKind::Binary { op, left, right }, range)
    }

    /// Runs `read`. When it fails, this takes back what it added to the tree and noted for
    /// the level of the language.
    fn all_or_nothing<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, ParseError>,
    ) -> Result<T, ParseError> {
        let mark = self.exprs.mark();
        let required = self.required;
        let result = read(self);
        if result.is_err() {
            self.exprs.rewind(mark);
            self.required = required;
        }
        result
    }

    fn read(
        &mut self,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
        extent: Extent,
    ) -> Result<Option<Term>, ParseError> {
        Reading {
            parser: self,
            reader,
            until,
            extent,
        }
        .run()
    }

    /// Reads one expression, up to a comma, one of `until` or the end of the clause.
    fn item(
        &mut self,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
    ) -> Result<Option<ExprId>, ParseError> {
        let read = self.read(reader, until, Extent::Expression)?;
        Ok(read.map(|read| read.node))
    }

    /// Reads the expressions that follow `first`, each after a comma, and answers them all.
    /// `omitted` says what stands for a missing one.
    fn items_after<T: From<ExprId>>(
        &mut self,
        first: T,
        reader: &mut Reader<'_>,
        until: &[SymbolId],
        omitted: impl Fn(&mut Self, &Reader<'_>) -> Result<T, ParseError>,
    ) -> Result<Vec<T>, ParseError> {
        let mut items = vec![first];
        while is_comma_next(reader) {
            reader.next_token();
            items.push(match self.item(reader, until)? {
                Some(item) => item.into(),
                None => omitted(self, reader)?,
            });
        }
        Ok(items)
    }

    /// Adds the node of `kind` for a list without parentheses.
    fn list(&mut self, items: &[ExprId], kind: impl Fn(EdgeRange) -> NodeKind) -> ExprId {
        let ends = [items[0], items[items.len() - 1]].map(|item| self.exprs.node(item).span());
        let edges = self.exprs.push_edges(items);
        self.exprs.push(kind(edges), ends[0].start..ends[1].end)
    }

    /// Reads an expression with the parentheses around it. `list` tells whether a comma may
    /// make an array of it.
    fn in_parentheses(
        &mut self,
        reader: &mut Reader<'_>,
        list: bool,
    ) -> Result<Option<ExprId>, ParseError> {
        let at = pass_parenthesis(reader);
        let extent = Extent::Parentheses { list, at };
        let read = self.all_or_nothing(|parser| parser.read(reader, &[], extent))?;
        Ok(read.map(|read| read.node))
    }

    /// Notes a call for the level of the language, if that is collected.
    fn note_call(&mut self, target: CallTarget, arguments: usize) {
        let Some(required) = &mut self.required else {
            return;
        };
        match target {
            CallTarget::Symbol(id) => {
                required.call_by_symbol(self.symbols.name(id).as_bytes(), arguments);
            }
            CallTarget::Literal(name) => {
                required.call_by_string(self.exprs.bytes(name), arguments);
            }
        }
    }
}

/// The error `message` in the clause that `reader` is in.
fn error<const N: usize>(reader: &Reader<'_>, message: Msg<N>, values: [Vec<u8>; N]) -> ParseError {
    ParseError::raise(message, reader.clause().range().start, values)
}

/// Whether a term with a message may come next, as far as the next two tokens show it.
fn may_be_message(reader: &Reader<'_>) -> bool {
    let (Some(first), second) = (reader.peek(), reader.peek_nth(1)) else {
        return false;
    };
    let is_followed = second.is_some_and(|next| match next.kind() {
        TokenKind::Tilde | TokenKind::DoubleTilde => true,
        TokenKind::LeftBracket | TokenKind::LeftParenthesis => next.touches_previous(),
        _ => false,
    });
    match first.kind() {
        TokenKind::Comma => false,
        // A prefix operator starts no term.
        TokenKind::Operator(Operator::Plus | Operator::Subtract | Operator::Backslash) => false,
        // A simple symbol is taken as the variable that it is, and before a colon any other
        // one may be a namespace.
        TokenKind::Symbol(SymbolKind::Simple) => is_followed,
        TokenKind::Symbol(_) => {
            is_followed || second.is_some_and(|next| next.kind() == TokenKind::Colon)
        }
        _ => true,
    }
}

fn is_comma_next(reader: &Reader<'_>) -> bool {
    reader
        .peek()
        .is_some_and(|next| next.kind() == TokenKind::Comma)
}

/// Passes the `(` that comes next and answers where it starts.
fn pass_parenthesis(reader: &mut Reader<'_>) -> usize {
    let next = reader
        .next_token()
        .filter(|next| next.kind() == TokenKind::LeftParenthesis);
    next.expect("the reader stands before a parenthesis")
        .start()
}

/// Drops the arguments that are omitted at the end (expr.terms.call).
fn drop_omitted_end(arguments: &mut Vec<Option<ExprId>>) {
    let given = arguments.iter().rposition(Option::is_some);
    arguments.truncate(given.map_or(0, |last| last + 1));
}

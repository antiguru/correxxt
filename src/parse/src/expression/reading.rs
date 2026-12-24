//! Reads one expression, or one term with its messages.
//!
//! This is operator precedence parsing with explicit stacks: one of the operators that
//! wait for their right operand, one of the brackets that are open, and one of the items
//! read so far in them. Nothing recurses, so the nesting of the text costs no stack.
//!
//! An operator is applied as soon as its right operand is known and the operator after it
//! doesn't bind tighter (expr.index.order). That adds the nodes in the order in which
//! they are evaluated, which is the order that [`Exprs`](crate::Exprs) asks for.

use std::ops::Range;

use correxxt_inventory::errors::{self, Msg};

use super::{ExprParser, MAX_EXPR_DEPTH};
use crate::ast::PrefixOp;
use crate::error::ParseError;
use crate::exprs::{CallTarget, ExprId, Mark, NodeKind};
use crate::operator::Operator;
use crate::reader::Reader;
use crate::selector::Selector;
use crate::symbols::SymbolId;
use crate::token::{SymbolKind, Token, TokenKind};

/// How much to read.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Extent {
    /// An expression, up to a comma, a keyword or the end of the clause.
    Expression,
    /// A term with the messages to it.
    Term,
    /// An expression in parentheses, which may be missing, up to the `)` and with it. The
    /// `(` is passed already and starts at `at`. `list` tells whether commas may make an
    /// array of it.
    Parentheses { list: bool, at: usize },
    /// One item of a list in parentheses, up to the comma or the `)` after it. The `(` of
    /// the list is passed already and starts at `at`.
    Item { at: usize },
}

/// A term that is complete, but for the messages that may follow.
#[derive(Copy, Clone)]
pub(super) struct Term {
    pub(super) node: ExprId,
    /// Whether it ends with a message or a subscript, outside of parentheses.
    pub(super) is_message: bool,
    /// Whether it is a variable reference, or messages to one, outside of parentheses
    /// (expr.terms.message.reference).
    to_reference: bool,
}

impl Term {
    /// A term to which no message was sent.
    fn plain(node: ExprId) -> Self {
        Term {
            node,
            is_message: false,
            to_reference: false,
        }
    }
}

/// What was read last, which decides what may come next.
enum State {
    /// The start, an operator, an open bracket or a comma. A term comes next, or an item
    /// is missing.
    Operand,
    /// A term. A message, an operator or the end of the item comes next.
    Term(Term),
    /// All that was asked for. `None` when it is missing.
    Done(Option<Term>),
}

/// An operator without its right operand.
#[derive(Copy, Clone)]
enum Pending {
    Prefix { op: PrefixOp, start: usize },
    Infix { op: Operator, left: ExprId },
}

/// How tight an infix operator binds: of two, the tighter one has the greater number
/// (expr.index.precedence). Messages and prefix operators bind tighter than any.
fn tightness(op: Operator) -> u8 {
    match op {
        Operator::Power => 7,
        Operator::Multiply | Operator::Divide | Operator::IntDiv | Operator::Remainder => 6,
        Operator::Plus | Operator::Subtract => 5,
        Operator::Blank | Operator::Abuttal | Operator::Concatenate => 4,
        Operator::Equal
        | Operator::BackslashEqual
        | Operator::GreaterThan
        | Operator::LessThan
        | Operator::GreaterThanEqual
        | Operator::LessThanEqual
        | Operator::LessThanGreaterThan
        | Operator::GreaterThanLessThan
        | Operator::BackslashGreaterThan
        | Operator::BackslashLessThan
        | Operator::StrictEqual
        | Operator::StrictBackslashEqual
        | Operator::StrictGreaterThan
        | Operator::StrictLessThan
        | Operator::StrictGreaterThanEqual
        | Operator::StrictLessThanEqual
        | Operator::StrictBackslashGreaterThan
        | Operator::StrictBackslashLessThan => 3,
        Operator::And => 2,
        Operator::Or | Operator::Xor => 1,
        Operator::Backslash => unreachable!("`\\` is a prefix operator only"),
    }
}

/// What an open `(` or `[` belongs to.
enum Bracket {
    /// An expression or an array term.
    Group,
    /// The parentheses of [`Extent::Parentheses`].
    Whole { list: bool },
    /// The list that [`Extent::Item`] is in.
    Outer,
    /// The arguments of a function call.
    Call(CallTarget),
    /// The arguments of a call with a namespace.
    QualifiedCall { namespace: SymbolId, name: SymbolId },
    /// The arguments of a message. The receiver and the class after the name are its first
    /// items.
    Message {
        name: Selector,
        cascade: bool,
        scoped: bool,
        to_reference: bool,
    },
    /// A subscript. The receiver is its first item.
    Subscript { to_reference: bool },
}

impl Bracket {
    /// The token that closes it.
    fn closer(&self) -> TokenKind {
        match self {
            Bracket::Subscript { .. } => TokenKind::RightBracket,
            _ => TokenKind::RightParenthesis,
        }
    }

    /// Whether it holds an expression or an array term, and no arguments.
    fn is_group(&self) -> bool {
        matches!(self, Bracket::Group | Bracket::Whole { .. })
    }
}

/// An open `(` or `[`.
struct Open {
    bracket: Bracket,
    /// The first byte of the node that the bracket ends.
    start: usize,
    /// The first byte of the bracket itself.
    at: usize,
    /// How many operators waited when it was opened.
    operators: usize,
    /// Where its items start.
    items: usize,
    /// Where the items end without those omitted since the last one given, and how far
    /// the tree reached there.
    given: (usize, Mark),
}

/// What is read but isn't complete. The parser keeps it to use its memory again.
#[derive(Default)]
pub(super) struct Stacks {
    operators: Vec<Pending>,
    open: Vec<Open>,
    items: Vec<ExprId>,
}

impl Stacks {
    fn clear(&mut self) {
        self.operators.clear();
        self.open.clear();
        self.items.clear();
    }
}

/// The reading of one expression.
pub(super) struct Reading<'p, 's, 'r, 't> {
    pub(super) parser: &'p mut ExprParser<'s>,
    pub(super) reader: &'r mut Reader<'t>,
    /// The keywords that end the expression.
    pub(super) until: &'p [SymbolId],
    pub(super) extent: Extent,
}

impl Reading<'_, '_, '_, '_> {
    /// Reads what [`Extent`] says. `None` when it is missing.
    pub(super) fn run(mut self) -> Result<Option<Term>, ParseError> {
        self.parser.stacks.clear();
        let mut state = match self.extent {
            Extent::Expression | Extent::Term => State::Operand,
            Extent::Parentheses { list, at } => self.open(Bracket::Whole { list }, at, at, &[])?,
            Extent::Item { at } => self.open(Bracket::Outer, at, at, &[])?,
        };
        loop {
            state = match state {
                State::Operand => self.operand()?,
                State::Term(term) => self.after_term(term)?,
                State::Done(read) => return Ok(read),
            };
        }
    }

    /// Reads the start of a term, or a prefix operator before it (expr.terms.kinds).
    fn operand(&mut self) -> Result<State, ParseError> {
        let Some(&token) = self.reader.peek() else {
            return self.missing_operand(None);
        };
        match token.kind() {
            TokenKind::Symbol(_) if self.is_end(&token) => self.missing_operand(Some(&token)),
            TokenKind::Symbol(_) => self.symbol(),
            TokenKind::String => self.string(),
            TokenKind::LeftParenthesis => {
                self.pass();
                self.open(Bracket::Group, token.start(), token.start(), &[])
            }
            TokenKind::Operator(Operator::Plus) => Ok(self.prefix(PrefixOp::Plus)),
            TokenKind::Operator(Operator::Subtract) => Ok(self.prefix(PrefixOp::Minus)),
            TokenKind::Operator(Operator::Backslash) => Ok(self.prefix(PrefixOp::Not)),
            TokenKind::Operator(Operator::GreaterThan | Operator::LessThan) => self.reference(),
            TokenKind::RightParenthesis | TokenKind::RightBracket | TokenKind::Comma => {
                self.missing_operand(Some(&token))
            }
            TokenKind::Operator(_)
            | TokenKind::Assignment(_)
            | TokenKind::LeftBracket
            | TokenKind::Colon
            | TokenKind::DoubleColon
            | TokenKind::Tilde
            | TokenKind::DoubleTilde => Err(self.invalid(&token)),
        }
    }

    /// Decides what follows a term: a message to it, an operator or the end of the item.
    fn after_term(&mut self, term: Term) -> Result<State, ParseError> {
        let Some(&token) = self.reader.peek() else {
            return self.end_item(term, None);
        };
        match token.kind() {
            TokenKind::Tilde | TokenKind::DoubleTilde => return self.message(term),
            TokenKind::LeftBracket if token.touches_previous() => return self.subscript(term),
            _ => {}
        }
        if self.extent == Extent::Term && self.parser.stacks.open.is_empty() {
            return Ok(State::Done(Some(term)));
        }
        match token.kind() {
            TokenKind::Comma | TokenKind::RightParenthesis | TokenKind::RightBracket => {
                self.end_item(term, Some(&token))
            }
            TokenKind::Symbol(_) if self.is_end(&token) => self.end_item(term, Some(&token)),
            // expr.concatenation.blank, expr.concatenation.abuttal
            TokenKind::Symbol(_) | TokenKind::String | TokenKind::LeftParenthesis => {
                let op = if token.blank_before() {
                    Operator::Blank
                } else {
                    Operator::Abuttal
                };
                Ok(self.infix(op, term))
            }
            TokenKind::Operator(op) if op != Operator::Backslash => {
                self.pass();
                Ok(self.infix(op, term))
            }
            TokenKind::Operator(_)
            | TokenKind::Assignment(_)
            | TokenKind::LeftBracket
            | TokenKind::Colon
            | TokenKind::DoubleColon
            | TokenKind::Tilde
            | TokenKind::DoubleTilde => Err(self.invalid(&token)),
        }
    }

    // Terms.

    /// Reads a term that starts with a symbol: the symbol, a call, or a class or a call
    /// with a namespace.
    fn symbol(&mut self) -> Result<State, ParseError> {
        let token = self.pass();
        let id = token.symbol().expect("a symbol has an id");
        if self.next_is(TokenKind::Colon) {
            self.pass();
            let name = self.reader.next_token().copied();
            let Some((name, name_token)) = name.and_then(|name| Some((name.symbol()?, name)))
            else {
                return Err(self.error(errors::E20_923, []));
            };
            if let Some(at) = self.pass_arguments() {
                let call = Bracket::QualifiedCall {
                    namespace: id,
                    name,
                };
                return self.open(call, token.start(), at, &[]);
            }
            let class = NodeKind::ClassResolver {
                namespace: id,
                name,
            };
            return Ok(self.leaf(class, token.start()..name_token.end()));
        }
        if let Some(at) = self.pass_arguments() {
            let call = Bracket::Call(CallTarget::Symbol(id));
            return self.open(call, token.start(), at, &[]);
        }
        Ok(State::Term(Term::plain(self.parser.symbol(&token))))
    }

    /// Reads a term that starts with a string: the string, or a call (expr.terms.string,
    /// lex.literals.function).
    fn string(&mut self) -> Result<State, ParseError> {
        let token = self.pass();
        let value = self.reader.value(&token).expect("a string has a value");
        let value = self.parser.exprs.push_bytes(value);
        if let Some(at) = self.pass_arguments() {
            let call = Bracket::Call(CallTarget::Literal(value));
            return self.open(call, token.start(), at, &[]);
        }
        Ok(self.leaf(NodeKind::Literal(value), token.range()))
    }

    /// Reads a variable reference term, `>` or `<` with a variable after it
    /// (expr.terms.kinds).
    fn reference(&mut self) -> Result<State, ParseError> {
        let operator = self.pass();
        let token = self.reader.peek().copied();
        let stem = match token.as_ref().map(Token::kind) {
            Some(TokenKind::Symbol(SymbolKind::Simple)) => false,
            Some(TokenKind::Symbol(SymbolKind::Stem)) => true,
            _ => {
                let found = self.parser.shown(self.reader, token.as_ref());
                return Err(self.error(errors::E20_930, [found]));
            }
        };
        let token = self.pass();
        let symbol = token.symbol().expect("a symbol has an id");
        let node = self.parser.exprs.push(
            NodeKind::VariableReference { symbol, stem },
            operator.start()..token.end(),
        );
        Ok(State::Term(Term {
            to_reference: true,
            ..Term::plain(node)
        }))
    }

    /// Reads `~` or `~~` after `receiver`, with the name of the message and the class after
    /// it (expr.terms.message), and opens the arguments.
    fn message(&mut self, receiver: Term) -> Result<State, ParseError> {
        let tilde = self.pass();
        // In the messages to a reference a keyword ends the expression before it is a
        // name (expr.terms.message.reference).
        let to_reference = receiver.to_reference;
        let name = self.reader.next_token().copied();
        let name = name.filter(|name| name.is_name() && !(to_reference && self.is_end(name)));
        let Some(name) = name else {
            return Err(self.error(errors::E19_909, []));
        };
        let selector = self.selector(&name);
        let receiver = self.receiver(receiver);
        let mut end = name.end();
        let mut scope = None;
        if self.next_is(TokenKind::Colon) {
            self.pass();
            let class = self.reader.next_token().copied();
            let class = class.filter(|class| {
                matches!(class.kind(), TokenKind::Symbol(kind) if kind != SymbolKind::Constant)
                    && !(to_reference && self.is_end(class))
            });
            let Some(class) = class else {
                return Err(self.error(errors::E20_917, []));
            };
            end = class.end();
            scope = Some(self.parser.symbol(&class));
        }
        let cascade = tilde.kind() == TokenKind::DoubleTilde;
        let children: &[ExprId] = match scope {
            Some(scope) => &[receiver, scope],
            None => &[receiver],
        };
        if let Some(at) = self.pass_arguments() {
            let message = Bracket::Message {
                name: selector,
                cascade,
                scoped: scope.is_some(),
                to_reference,
            };
            return self.open(message, tilde.start(), at, children);
        }
        let children = self.parser.exprs.push_edges(children);
        let node = self.parser.exprs.push(
            NodeKind::Message {
                name: selector,
                cascade,
                scoped: scope.is_some(),
                children,
            },
            tilde.start()..end,
        );
        Ok(State::Term(Term {
            node,
            is_message: true,
            to_reference,
        }))
    }

    /// Opens a subscript of `receiver`, which is the message `[]`
    /// (expr.messages.subscript).
    fn subscript(&mut self, receiver: Term) -> Result<State, ParseError> {
        let at = self.pass().start();
        let to_reference = receiver.to_reference;
        let receiver = self.receiver(receiver);
        self.open(Bracket::Subscript { to_reference }, at, at, &[receiver])
    }

    /// The node that a message to `term` goes to. A message to a reference goes to what
    /// the prefix operators before the reference make of it
    /// (expr.terms.message.reference).
    fn receiver(&mut self, term: Term) -> ExprId {
        let mut node = term.node;
        if term.to_reference {
            while let Some(Pending::Prefix { op, start }) = self.waiting() {
                node = self.apply_prefix(op, start, node);
            }
        }
        node
    }

    /// The selector for the name that `token` spells, a symbol or a string. The letters
    /// of a string become upper case (expr.messages.name).
    fn selector(&mut self, token: &Token) -> Selector {
        let parser = &mut *self.parser;
        if let Some(id) = token.symbol() {
            return parser.selectors.intern(parser.symbols.name(id).as_bytes());
        }
        let name = self.reader.value(token).expect("a string has a value");
        parser.selectors.intern(&name.to_ascii_uppercase())
    }

    /// Adds a node without children for a term with the range `range`.
    fn leaf(&mut self, kind: NodeKind, range: Range<usize>) -> State {
        State::Term(Term::plain(self.parser.exprs.push(kind, range)))
    }

    // Operators.

    /// Passes a prefix operator, which then waits for its operand (expr.index.prefix).
    fn prefix(&mut self, op: PrefixOp) -> State {
        let start = self.pass().start();
        let operators = &mut self.parser.stacks.operators;
        operators.push(Pending::Prefix { op, start });
        State::Operand
    }

    /// Takes `term` as the last part of the left operand of `op`, which then waits for the
    /// right one. The operators before it that bind at least as tight are applied first
    /// (expr.index.assoc).
    fn infix(&mut self, op: Operator, term: Term) -> State {
        let left = self.apply(term.node, tightness(op));
        let operators = &mut self.parser.stacks.operators;
        operators.push(Pending::Infix { op, left });
        State::Operand
    }

    /// Applies the operators that wait for the operand `node` and bind at least as tight as
    /// `least`, and answers the node of the last one.
    fn apply(&mut self, node: ExprId, least: u8) -> ExprId {
        let mut node = node;
        while let Some(pending) = self.waiting() {
            node = match pending {
                Pending::Prefix { op, start } => self.apply_prefix(op, start, node),
                Pending::Infix { op, left } if tightness(op) >= least => {
                    self.parser.stacks.operators.pop();
                    self.parser.binary(op, left, node)
                }
                Pending::Infix { .. } => break,
            };
        }
        node
    }

    /// Applies the prefix operator that waits last, `op` at `start`.
    fn apply_prefix(&mut self, op: PrefixOp, start: usize, operand: ExprId) -> ExprId {
        self.parser.stacks.operators.pop();
        let prefix = NodeKind::Prefix { op, operand };
        self.parser.exprs.push(prefix, start..start + 1)
    }

    /// The operator that waits last in the innermost bracket.
    fn waiting(&self) -> Option<Pending> {
        let stacks = &self.parser.stacks;
        let outside = stacks.open.last().map_or(0, |open| open.operators);
        stacks.operators[outside..].last().copied()
    }

    // Items and brackets.

    /// Opens `bracket`, whose `(` or `[` starts at `at` and is passed already. The node that
    /// it ends starts at `start` and has `children` before its items.
    fn open(
        &mut self,
        bracket: Bracket,
        start: usize,
        at: usize,
        children: &[ExprId],
    ) -> Result<State, ParseError> {
        let mark = self.parser.exprs.mark();
        let stacks = &mut self.parser.stacks;
        if stacks.open.len() == MAX_EXPR_DEPTH {
            return Err(self.error(errors::E11_1, []));
        }
        let items = stacks.items.len();
        stacks.items.extend_from_slice(children);
        stacks.open.push(Open {
            bracket,
            start,
            at,
            operators: stacks.operators.len(),
            items,
            given: (stacks.items.len(), mark),
        });
        Ok(State::Operand)
    }

    /// Ends an item where a term should start and `next` stands instead: a token that
    /// can't be in the item, or the end of the clause.
    fn missing_operand(&mut self, next: Option<&Token>) -> Result<State, ParseError> {
        self.check_closer(next)?;
        // expr.arithmetic.missing, expr.logical.prefix
        match self.waiting() {
            Some(Pending::Prefix { op, .. }) => {
                return Err(self.error(errors::E35_901, [op.spelling().into()]));
            }
            Some(Pending::Infix { op, .. }) => {
                return Err(self.error(errors::E35_1, [op.spelling().into()]));
            }
            None => {}
        }
        let stacks = &self.parser.stacks;
        let is_comma = next.is_some_and(|next| next.kind() == TokenKind::Comma);
        match stacks.open.last() {
            None => Ok(State::Done(None)),
            // expr.terms.paren
            Some(open)
                if matches!(open.bracket, Bracket::Group)
                    && stacks.items.len() == open.items
                    && !is_comma =>
            {
                Err(self.error(errors::E35_1, [b"(".into()]))
            }
            Some(_) => self.next_item(None, next),
        }
    }

    /// Ends the item whose last term is `term`. The token `next` can't be in it, or the
    /// clause ends.
    fn end_item(&mut self, term: Term, next: Option<&Token>) -> Result<State, ParseError> {
        self.check_closer(next)?;
        let node = self.apply(term.node, 0);
        if self.parser.stacks.open.is_empty() {
            return Ok(State::Done(Some(Term { node, ..term })));
        }
        self.next_item(Some(node), next)
    }

    /// Checks that `next` closes the innermost bracket if it is a `)` or a `]`.
    fn check_closer(&self, next: Option<&Token>) -> Result<(), ParseError> {
        let Some(next) = next.map(Token::kind) else {
            return Ok(());
        };
        let message = match next {
            TokenKind::RightParenthesis => errors::E37_2,
            TokenKind::RightBracket => errors::E37_901,
            _ => return Ok(()),
        };
        match self.parser.stacks.open.last() {
            Some(open) if open.bracket.closer() == next => Ok(()),
            _ => Err(self.error(message, [])),
        }
    }

    /// Goes on after `item` in the innermost bracket: to the item after a comma, or out of
    /// the bracket. `None` stands for an omitted item.
    fn next_item(
        &mut self,
        item: Option<ExprId>,
        next: Option<&Token>,
    ) -> Result<State, ParseError> {
        let open = self.parser.stacks.open.last().expect("an open bracket");
        let next = next.map(Token::kind);
        let is_closer = next == Some(open.bracket.closer());
        let is_comma = next == Some(TokenKind::Comma);
        match open.bracket {
            Bracket::Outer if is_comma || is_closer => {
                return Ok(State::Done(item.map(Term::plain)));
            }
            Bracket::Whole { list: false } if is_comma => return Err(self.unclosed(open)),
            _ => {}
        }
        if is_closer {
            Ok(self.close(item))
        } else if is_comma {
            self.pass_comma(item);
            Ok(State::Operand)
        } else {
            Err(self.unclosed(open))
        }
    }

    /// Passes the comma after `item`, which it adds to the items of the innermost bracket.
    fn pass_comma(&mut self, item: Option<ExprId>) {
        let at = self.pass().start();
        let parser = &mut *self.parser;
        match item {
            Some(item) => {
                parser.stacks.items.push(item);
                let open = parser.stacks.open.last_mut().expect("an open bracket");
                open.given = (parser.stacks.items.len(), parser.exprs.mark());
            }
            None => {
                let omitted = parser.exprs.push(NodeKind::Omitted, at..at);
                parser.stacks.items.push(omitted);
            }
        }
    }

    /// Passes the `)` or `]` that closes the innermost bracket after the item `last`, and
    /// adds the node that it ends.
    fn close(&mut self, last: Option<ExprId>) -> State {
        let closer = self.pass();
        let parser = &mut *self.parser;
        let open = parser.stacks.open.pop().expect("an open bracket");
        let items = &mut parser.stacks.items;
        let is_whole = matches!(open.bracket, Bracket::Whole { .. });
        let term = if open.bracket.is_group() && items.len() == open.items {
            // Without a comma the parentheses leave no node (expr.index.parens).
            last.map(Term::plain)
        } else {
            match last {
                Some(last) => items.push(last),
                // An array keeps the items that are omitted at its end.
                None if open.bracket.is_group() => {
                    let at = closer.start();
                    items.push(parser.exprs.push(NodeKind::Omitted, at..at));
                }
                // Arguments don't.
                None => {
                    let (given, mark) = open.given;
                    items.truncate(given);
                    parser.exprs.rewind(mark);
                }
            }
            Some(self.end_list(open, closer.end()))
        };
        if is_whole {
            State::Done(term)
        } else {
            State::Term(term.expect("empty parentheses are an error"))
        }
    }

    /// Adds the node for the list of items of `open`, which ends at the byte `end`.
    fn end_list(&mut self, open: Open, end: usize) -> Term {
        let parser = &mut *self.parser;
        let items = &parser.stacks.items[open.items..];
        let count = items.len();
        let items = parser.exprs.push_edges(items);
        parser.stacks.items.truncate(open.items);
        let mut is_message = false;
        let mut to_reference = false;
        let kind = match open.bracket {
            Bracket::Group | Bracket::Whole { .. } | Bracket::Outer => NodeKind::List(items),
            Bracket::Call(target) => {
                parser.note_call(target, count);
                NodeKind::Call {
                    target,
                    args: items,
                }
            }
            Bracket::QualifiedCall { namespace, name } => NodeKind::QualifiedCall {
                namespace,
                name,
                args: items,
            },
            Bracket::Message {
                name,
                cascade,
                scoped,
                to_reference: to,
            } => {
                (is_message, to_reference) = (true, to);
                NodeKind::Message {
                    name,
                    cascade,
                    scoped,
                    children: items,
                }
            }
            Bracket::Subscript { to_reference: to } => {
                (is_message, to_reference) = (true, to);
                NodeKind::Message {
                    name: parser.selectors.intern(b"[]"),
                    cascade: false,
                    scoped: false,
                    children: items,
                }
            }
        };
        Term {
            node: parser.exprs.push(kind, open.start..end),
            is_message,
            to_reference,
        }
    }

    // Tokens.

    /// Whether `token`, a symbol where a term or an operator may start, is a keyword that
    /// ends the expression. In brackets none does.
    fn is_end(&self, token: &Token) -> bool {
        self.parser.stacks.open.is_empty() && self.until.iter().any(|&word| token.is_symbol(word))
    }

    /// Passes the next token.
    fn pass(&mut self) -> Token {
        *self.reader.next_token().expect("a token comes next")
    }

    /// Whether the next token is of `kind`.
    fn next_is(&self, kind: TokenKind) -> bool {
        self.reader.peek().is_some_and(|next| next.kind() == kind)
    }

    /// Passes the `(` of a list of arguments and answers where it starts, if the name before
    /// it has one: the `(` touches the name (lex.operators.adjacent).
    fn pass_arguments(&mut self) -> Option<usize> {
        let next = self.reader.peek()?;
        if next.kind() != TokenKind::LeftParenthesis || !next.touches_previous() {
            return None;
        }
        self.reader.next_token();
        Some(next.start())
    }

    // Errors.

    fn error<const N: usize>(&self, message: Msg<N>, values: [Vec<u8>; N]) -> ParseError {
        super::error(self.reader, message, values)
    }

    /// The error for a token that can't stand where it is.
    #[cold]
    fn invalid(&self, token: &Token) -> ParseError {
        self.error(errors::E35_1, [self.parser.shown(self.reader, Some(token))])
    }

    /// The error for a bracket that is still open where that can't be.
    #[cold]
    fn unclosed(&self, open: &Open) -> ParseError {
        let source = self.reader.tokens().source();
        let line = source.line_of(open.at);
        let span = source.line_span(line).expect("a token is in a line");
        let message = match open.bracket.closer() {
            TokenKind::RightBracket => errors::E36_902,
            _ => errors::E36_901,
        };
        self.error(
            message,
            [open.at - span.start + 1, source.message_line(line)]
                .map(|number| number.to_string().into_bytes()),
        )
    }
}

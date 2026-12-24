//! Going through clauses and tokens from front to back.

use correxxt_cast::CastFrom;

use crate::error::ParseError;
use crate::token::Token;
use crate::tokens::{Clause, Entry, Tokens, label_length, narrow};

/// Goes through the clauses of a text, and through the tokens of the clause that it is
/// in, from front to back. This is what the parser reads from.
///
/// It is small and changes nothing in the [`Tokens`], so a clone is the way to look
/// ahead into the clauses that follow, or to come back to a place in an earlier one.
#[derive(Clone, Debug)]
pub struct Reader<'t> {
    tokens: &'t Tokens<'t>,
    /// The number of the next clause to take from `tokens`.
    next: usize,
    /// The clause that the reader is in.
    clause: Entry,
    /// What [`Reader::end_clause`] or a label left of the clause, which may be no
    /// token. Its `start` has no meaning.
    rest: Option<Entry>,
    /// The index of the next token.
    at: usize,
}

/// A place between the tokens of a clause, from [`Reader::position`]. Of two, the one
/// further on is the greater.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Position(usize);

impl<'t> Reader<'t> {
    pub(crate) fn new(tokens: &'t Tokens<'t>) -> Self {
        Reader {
            tokens,
            next: 0,
            clause: Entry {
                start: 0,
                end: 0,
                first: 0,
                last: 0,
            },
            rest: None,
            at: 0,
        }
    }

    /// The tokens that this reads.
    pub fn tokens(&self) -> &'t Tokens<'t> {
        self.tokens
    }

    /// Goes to the start of the next clause, whatever is left of this one, and answers
    /// it. `Ok(None)` stands for the end of the text, and an error for the fault of the
    /// text: the next clause is the one that holds it. Both leave the reader in no
    /// clause, and a further call gives the same answer.
    ///
    /// After [`end_clause`](Self::end_clause) the next clause is the rest of the one
    /// that it ended. Labels at the start of the rest are clauses of their own, and a
    /// rest without tokens is none.
    pub fn next_clause(&mut self) -> Result<Option<Clause<'t>>, ParseError> {
        let rest = self.rest.take().filter(|rest| rest.first < rest.last);
        let whole = match rest {
            Some(rest) => rest,
            None => match self.tokens.clauses.get(self.next) {
                Some(entry) => {
                    self.next += 1;
                    *entry
                }
                None => {
                    self.clause.first = self.clause.last;
                    self.clause.start = self.clause.end;
                    self.at = usize::cast_from(self.clause.last);
                    return match self.tokens.fault() {
                        Some(fault) => Err(fault.clone()),
                        None => Ok(None),
                    };
                }
            },
        };
        self.at = usize::cast_from(whole.first);
        let tokens = &self.tokens.tokens()[self.at..usize::cast_from(whole.last)];
        self.clause = whole;
        self.clause.start = narrow(tokens[0].start());
        let label = label_length(tokens);
        if label > 0 && label < tokens.len() {
            self.cut(self.at + label, narrow(tokens[label - 1].end()));
        }
        Ok(Some(self.clause()))
    }

    /// The clause that the reader is in, whole, wherever in it the reader stands.
    /// Before the first clause and after the last one it is empty.
    pub fn clause(&self) -> Clause<'t> {
        Clause {
            tokens: self.tokens,
            entry: self.clause,
        }
    }

    /// The next token of the clause, or `None` at its end. The reader stays where it
    /// is.
    pub fn peek(&self) -> Option<&'t Token> {
        self.peek_nth(0)
    }

    /// The token of the clause that comes `count` tokens after the next one, so that 0
    /// is the next one. The reader stays where it is.
    pub fn peek_nth(&self, count: usize) -> Option<&'t Token> {
        self.unread().get(count)
    }

    /// The tokens of the clause that come next, up to its end.
    pub fn unread(&self) -> &'t [Token] {
        &self.tokens.tokens()[self.at..usize::cast_from(self.clause.last)]
    }

    /// The next token of the clause, which the reader passes, or `None` at its end.
    pub fn next_token(&mut self) -> Option<&'t Token> {
        let token = self.peek()?;
        self.at += 1;
        Some(token)
    }

    /// The value of `token` when it is a string, as [`Tokens::value`] has it.
    pub fn value(&self, token: &Token) -> Option<&'t [u8]> {
        self.tokens.value(token)
    }

    /// The place where the reader stands: before the next token.
    pub fn position(&self) -> Position {
        Position(self.at)
    }

    /// Goes to `position`, a place in the clause that the reader is in, to read on
    /// from there. It may lie before or after the place where the reader stands.
    ///
    /// # Panics
    ///
    /// When `position` lies outside the clause.
    pub fn go_to(&mut self, position: Position) {
        self.check(position);
        self.at = position.0;
    }

    /// Ends the clause at `position`, a place in it, so that the tokens after it are
    /// the next clause (lex.clauses.implied). The text of the clause then ends at the
    /// byte `end`. The rest keeps the end that the clause had. To end the clause before
    /// a token, take the position before reading it, and to end it after a token, the
    /// one after reading it.
    ///
    /// The reader stays where it is, or goes back to `position` when it stands after
    /// it. A clause that was ended may be ended again, further to the front.
    ///
    /// # Panics
    ///
    /// When `position` lies outside the clause.
    pub fn end_clause(&mut self, position: Position, end: usize) {
        self.check(position);
        self.cut(position.0, narrow(end));
        self.at = self.at.min(position.0);
    }

    /// Ends the clause before the token `at` and at the byte `end`, and keeps what
    /// comes after it.
    fn cut(&mut self, at: usize, end: u32) {
        let whole = self.rest.unwrap_or(self.clause);
        let at = narrow(at);
        self.rest = Some(Entry { first: at, ..whole });
        self.clause.last = at;
        self.clause.end = end;
    }

    fn check(&self, position: Position) {
        let clause = usize::cast_from(self.clause.first)..=usize::cast_from(self.clause.last);
        assert!(
            clause.contains(&position.0),
            "a position in the clause that the reader is in"
        );
    }
}

//! Which part of the text the report of an error shows (instr.trace.text.error).
//!
//! All of this is worked out from the place of a clause when there is an error, so that
//! reading a text without one costs nothing for it.

use std::ops::Range;

use correxxt_cast::CastFrom;

use crate::reader::Reader;
use crate::scan::{After, after_token};
use crate::token::{Token, TokenKind};
use crate::tokens::{Tokens, label_length};

/// The part of the text that the report of an error shows, for an error in the clause that
/// `reader` is in (instr.trace.text.error): the clause up to its semicolon or the end of the
/// line that ends it, and a label with what follows it up to there.
///
/// This is for clauses that [`read_body`](crate::read_body) doesn't read: a directive, and
/// a clause where no code may stand. The errors of `read_body` have their part already.
pub fn shown_clause(reader: &Reader<'_>) -> Range<usize> {
    shown_at(reader.tokens(), reader.clause().range().start)
}

/// The part of the text that the report of an error in the clause at `at` shows. The clause
/// may be a part of a longer one: then all of that is shown, from the IF, ELSE, OTHERWISE or
/// FINALLY at its start.
pub(super) fn shown_at(tokens: &Tokens<'_>, at: usize) -> Range<usize> {
    match whole_clause(tokens, at) {
        Some(clause) => usize::cast_from(tokens.clauses[clause].start)..end(tokens, clause),
        None => at..at,
    }
}

/// The part that the report shows for an error that is about the clause at `at` alone. It
/// starts there also when the clause is a part of a longer one.
pub(super) fn shown_alone(tokens: &Tokens<'_>, at: usize) -> Range<usize> {
    at..shown_at(tokens, at).end
}

/// The first token of the stretch of text that holds the clause at `at`: from the last
/// semicolon or line end that ended a clause, with the labels there.
pub(super) fn first_in_stretch<'t>(tokens: &'t Tokens<'_>, at: usize) -> Option<&'t Token> {
    let mut clause = whole_clause(tokens, at)?;
    while let Some(label) = label_before(tokens, clause) {
        clause = label;
    }
    tokens
        .tokens()
        .get(usize::cast_from(tokens.clauses[clause].first))
}

/// Where the label starts that stands right before the clause at `at`, with no semicolon or
/// line end between them.
pub(super) fn label_in_front(tokens: &Tokens<'_>, at: usize) -> Option<usize> {
    let clause = whole_clause(tokens, at)?;
    if usize::cast_from(tokens.clauses[clause].start) != at {
        return None;
    }
    let label = label_before(tokens, clause)?;
    Some(usize::cast_from(tokens.clauses[label].start))
}

/// The number of the clause, as the scanner found it, that holds the byte `at`.
fn whole_clause(tokens: &Tokens<'_>, at: usize) -> Option<usize> {
    tokens
        .clauses
        .partition_point(|clause| usize::cast_from(clause.start) <= at)
        .checked_sub(1)
}

/// The end of a clause. That of a label is where the clause ends that the label stands
/// before, or where one would end if there was more of it.
fn end(tokens: &Tokens<'_>, clause: usize) -> usize {
    let mut clause = clause;
    loop {
        let end = usize::cast_from(tokens.clauses[clause].end);
        if !is_label(tokens, clause) {
            return end;
        }
        match after_token(tokens.source(), end) {
            After::Semicolon(at) => return at + 1,
            After::End(end) => return end,
            After::Token(_) if clause + 1 < tokens.clauses.len() => clause += 1,
            After::Token(at) => return at,
        }
    }
}

/// The number of the label that stands before a clause, with nothing between that ends one.
fn label_before(tokens: &Tokens<'_>, clause: usize) -> Option<usize> {
    let label = clause
        .checked_sub(1)
        .filter(|&label| is_label(tokens, label))?;
    let end = usize::cast_from(tokens.clauses[label].end);
    let start = usize::cast_from(tokens.clauses[clause].start);
    (after_token(tokens.source(), end) == After::Token(start)).then_some(label)
}

fn is_label(tokens: &Tokens<'_>, clause: usize) -> bool {
    let entry = tokens.clauses[clause];
    let of_clause = usize::cast_from(entry.first)..usize::cast_from(entry.last);
    label_length(&tokens.tokens()[of_clause]) == 2
}

/// Whether `::` follows the label at `at`, with no semicolon or line end between them. Then
/// it starts no directive (dir.index.directive).
pub(super) fn has_double_colon_after(tokens: &Tokens<'_>, at: usize) -> bool {
    let all = tokens.tokens();
    let place = all.partition_point(|token| token.start() < at);
    let Some([_, colon, next, ..]) = all.get(place..) else {
        return false;
    };
    next.kind() == TokenKind::DoubleColon
        && after_token(tokens.source(), colon.end()) == After::Token(next.start())
}

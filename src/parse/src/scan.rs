//! Turns a text into tokens and clauses.

use correxxt_cast::CastFrom;
use correxxt_inventory::errors::{self, Msg};

use crate::character::{Class, can_be_extended, class, extended, is_blank, is_symbol_character};
use crate::error::ParseError;
use crate::literal::{Radix, decode};
use crate::source::{ProgramSource, SourceKind, SourceParts};
use crate::symbols::SymbolTable;
use crate::token::{Before, SymbolKind, Token, TokenKind};
use crate::tokens::{Entry, Resource, Tokens, label_length, narrow};

/// The most characters that a symbol may have (lex.symbols.length).
const LONGEST_SYMBOL: usize = 250;

/// The most bytes that a text may have, so that every place in it fits a token.
const LONGEST_TEXT: u32 = u32::MAX;

/// See [`Tokens::scan`].
pub(crate) fn scan<'s>(source: &'s ProgramSource, symbols: &mut SymbolTable) -> Tokens<'s> {
    scan_up_to(LONGEST_TEXT, source, symbols)
}

/// [`scan`] for texts of at most `longest` bytes. A longer one is not read at all.
fn scan_up_to<'s>(
    longest: u32,
    source: &'s ProgramSource,
    symbols: &mut SymbolTable,
) -> Tokens<'s> {
    let SourceParts { text, lines, .. } = source.parts();
    if text.len() > usize::cast_from(longest) {
        let mut out = Tokens::empty(source);
        out.fault = Some(ParseError::raise(errors::E5_0, 0, []));
        return out;
    }
    let mut scanner = Scanner {
        text,
        lines,
        source,
        symbols,
        out: Tokens::empty(source),
        place: Place {
            at: 0,
            line: 0,
            end: 0,
        },
        clause: 0,
        run: Run::default(),
    };
    if let Err(fault) = scanner.program() {
        let run = scanner.run;
        scanner.out.clauses.truncate(run.clauses);
        scanner.out.tokens.truncate(run.tokens);
        scanner.out.fault = Some(fault);
    }
    scanner.out
}

/// What comes in a clause after one of its tokens.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum After {
    /// Another token, which starts at this byte.
    Token(usize),
    /// The semicolon at this byte, which ends the clause.
    Semicolon(usize),
    /// Nothing. The clause ends with its line, before this byte.
    End(usize),
}

/// What comes in the clause after the token that ends at `at`, a place in a text that was
/// read already. A label counts as part of the clause that it stands before.
pub(crate) fn after_token(source: &ProgramSource, at: usize) -> After {
    let SourceParts { text, lines, .. } = source.parts();
    let line = source.line_of(at) - 1;
    let end = lines.get(line).map_or(at, |&(_, end)| end);
    let mut scanner = Scanner {
        text,
        lines,
        source,
        symbols: &mut SymbolTable::default(),
        out: Tokens::empty(source),
        place: Place { at, line, end },
        clause: 0,
        run: Run::default(),
    };
    if scanner.gap().is_err() {
        // Only a comment without an end, after the last token that was read.
        return After::End(text.len());
    }
    let place = scanner.place;
    match scanner.peek() {
        None => After::End(place.end),
        Some(b';') => After::Semicolon(place.at),
        Some(_) => After::Token(place.at),
    }
}

/// Reads a text from front to back.
///
/// It goes line by line through the lines that the source has, and never looks at what
/// stands between them. So a line ends where the source says, and any byte in a line
/// is only itself: nothing here depends on the kind of the source but the first line.
struct Scanner<'s, 't> {
    text: &'s [u8],
    lines: &'s [(usize, usize)],
    source: &'s ProgramSource,
    symbols: &'t mut SymbolTable,
    out: Tokens<'s>,
    place: Place,
    /// The index of the first token of the clause that is read.
    clause: usize,
    run: Run,
}

/// A place in the text.
#[derive(Copy, Clone)]
struct Place {
    /// The next byte, or `end`.
    at: usize,
    /// The index of the line, or the number of lines when all are read.
    line: usize,
    /// The end of the line.
    end: usize,
}

/// A clause with the labels before it, from the end of the clause before. A fault takes
/// all of it.
#[derive(Copy, Clone, Default)]
struct Run {
    /// Where the text of the run starts.
    from: usize,
    /// Where its first token starts, once there is one.
    first_token: Option<usize>,
    /// How many clauses there were before it.
    clauses: usize,
    /// How many tokens there were before it.
    tokens: usize,
}

/// Whether blanks stand before a token. A continuation counts as one.
type Blank = bool;

impl<'s> Scanner<'s, '_> {
    /// Reads all of the text.
    fn program(&mut self) -> Result<(), ParseError> {
        self.go_to_line(0);
        // lex.comments.shebang
        if self.source.kind() != SourceKind::Interpret && self.rest().starts_with(b"#!") {
            self.go_to_line(1);
        }
        while self.place.line < self.lines.len() {
            self.run = Run {
                from: self.place.at,
                first_token: None,
                clauses: self.out.clauses.len(),
                tokens: self.out.tokens.len(),
            };
            self.clause = self.out.tokens.len();
            self.clause()?;
            if let Some(delimiter) = self.resource_delimiter() {
                self.resource_data(&delimiter);
            } else if self.rest().is_empty() {
                self.go_to_line(self.place.line + 1);
            }
        }
        Ok(())
    }

    /// Reads a clause with the labels before it, up to the end of its line or to its
    /// semicolon, which it passes (lex.clauses.end).
    fn clause(&mut self) -> Result<(), ParseError> {
        let mut blank = self.gap()?;
        loop {
            let Some(byte) = self.peek() else {
                self.end_clause(self.place.end);
                return Ok(());
            };
            blank = match class(byte) {
                Class::Semicolon => {
                    self.place.at += 1;
                    self.end_clause(self.place.at);
                    return Ok(());
                }
                Class::Symbol => {
                    self.symbol(blank)?;
                    self.gap()?
                }
                Class::Quote => {
                    self.string(byte, blank)?;
                    self.gap()?
                }
                Class::Token(kind) => self.special(kind, blank)?,
                // No blank is left after a gap.
                Class::Foreign | Class::Blank => return Err(self.foreign_character()),
            };
        }
    }

    /// Adds the tokens since the last clause as a clause that ends at `end`, unless
    /// there are none (lex.clauses.null).
    fn end_clause(&mut self, end: usize) {
        if let Some(first) = self.out.tokens.get(self.clause) {
            self.out.clauses.push(Entry {
                start: narrow(first.start()),
                end: narrow(end),
                first: narrow(self.clause),
                last: narrow(self.out.tokens.len()),
            });
        }
    }

    // Places.

    /// What is left of the line.
    fn rest(&self) -> &'s [u8] {
        &self.text[self.place.at..self.place.end]
    }

    /// The next byte of the line.
    fn peek(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    /// Goes to the start of the line with the index `line`. Where there is none, all is
    /// read, and the place stays at the end of the last line.
    fn go_to_line(&mut self, line: usize) {
        self.place.line = line;
        if let Some(&(start, end)) = self.lines.get(line) {
            self.place.at = start;
            self.place.end = end;
        }
    }

    fn is_last_line(&self) -> bool {
        self.place.line + 1 >= self.lines.len()
    }

    // What stands between tokens.

    /// Skips blanks, comments and continuations up to the next token or to the end of
    /// the clause.
    fn gap(&mut self) -> Result<Blank, ParseError> {
        let mut blank = self.blanks_and_comments()?;
        while let Some(b',' | b'-') = self.peek() {
            // lex.clauses.continuation
            let character = self.place;
            self.place.at += 1;
            self.blanks_and_comments()?;
            if self.peek().is_some() {
                self.place = character;
                break;
            }
            // After the last line this stays at its end, so the clause ends there.
            self.go_to_line(self.place.line + 1);
            self.blanks_and_comments()?;
            blank = true;
        }
        Ok(blank)
    }

    /// Skips blanks and comments. Only a block comment goes on into another line.
    fn blanks_and_comments(&mut self) -> Result<Blank, ParseError> {
        let mut blank = false;
        loop {
            match self.rest() {
                [byte, ..] if is_blank(*byte) => {
                    self.place.at += 1;
                    blank = true;
                }
                // lex.comments.line
                [b'-', b'-', ..] => self.place.at = self.place.end,
                [b'/', b'*', ..] => self.block_comment()?,
                _ => return Ok(blank),
            }
        }
    }

    /// Skips the block comment that starts here (lex.comments.block,
    /// lex.comments.nest).
    fn block_comment(&mut self) -> Result<(), ParseError> {
        let first_line = self.place.line + 1;
        let mut open = 0_usize;
        loop {
            match self.rest() {
                [b'/', b'*', ..] => {
                    self.place.at += 2;
                    open += 1;
                }
                [b'*', b'/', ..] => {
                    self.place.at += 2;
                    open -= 1;
                    if open == 0 {
                        return Ok(());
                    }
                }
                [_, ..] => self.place.at += 1,
                [] if self.is_last_line() => {
                    // lex.comments.unmatched
                    let line = self.source.message_line(first_line).to_string();
                    return Err(self.fault(errors::E6_1, [line.into_bytes()]));
                }
                [] => self.go_to_line(self.place.line + 1),
            }
        }
    }

    // Tokens.

    /// Adds `token`, which ends where the scanner stands or before.
    fn push(&mut self, token: Token) {
        self.run.first_token.get_or_insert(token.start());
        self.out.tokens.push(token);
    }

    /// What stands before the token `kind` that comes next, when `blank` tells of the
    /// blanks there (lex.operators.blank, lex.operators.adjacent).
    fn before(&self, kind: TokenKind, blank: Blank) -> Before {
        let Some(previous) = self.out.tokens[self.clause..].last() else {
            return Before::Apart;
        };
        let ends_term = matches!(
            previous.kind(),
            TokenKind::Symbol(_)
                | TokenKind::String
                | TokenKind::RightParenthesis
                | TokenKind::RightBracket
        );
        let starts_term = matches!(
            kind,
            TokenKind::Symbol(_)
                | TokenKind::String
                | TokenKind::LeftParenthesis
                | TokenKind::LeftBracket
        );
        match blank {
            false => Before::Nothing,
            true if ends_term && starts_term => Before::Blank,
            true => Before::Apart,
        }
    }

    /// Reads an operator or a special character, which starts as `kind`, and the gap
    /// after it. Its characters may have gaps between them (lex.operators.gap), so the
    /// gap has to be read to find where the token ends.
    fn special(&mut self, mut kind: TokenKind, blank: Blank) -> Result<Blank, ParseError> {
        let start = self.place.at;
        self.place.at += 1;
        let (end, blank_after) = loop {
            let end = self.place.at;
            // For a fault in the gap, only a token that is complete stands before it.
            if self.run.first_token.is_none() && !can_be_extended(kind) {
                self.run.first_token = Some(start);
            }
            let blank_after = self.gap()?;
            match self.peek().and_then(|byte| extended(kind, byte)) {
                Some(longer) => kind = longer,
                None => break (end, blank_after),
            }
            self.place.at += 1;
        };
        let before = self.before(kind, blank);
        self.push(Token::new(kind, narrow(start), narrow(end), before));
        if kind == TokenKind::Colon {
            self.label(end);
        }
        Ok(blank_after)
    }

    /// Makes a label of the clause when the colon that ends at `end`, the last token,
    /// is the second one after a name (lex.clauses.label).
    fn label(&mut self, end: usize) {
        let tokens = &self.out.tokens[self.clause..];
        if tokens.len() == label_length(tokens) {
            self.end_clause(end);
            self.clause = self.out.tokens.len();
        }
    }

    /// Reads a symbol or a number.
    fn symbol(&mut self, blank: Blank) -> Result<(), ParseError> {
        let start = self.place.at;
        let rest = self.rest();
        let mut length = symbol_characters(rest);
        let mut kind = symbol_kind(&rest[..length]);
        if let Some(exponent) = signed_exponent(rest, length) {
            length += exponent;
            kind = SymbolKind::Constant;
        }
        let spelling = &rest[..length];
        self.place.at += length;
        if length > LONGEST_SYMBOL {
            return Err(self.fault(errors::E30_1, [spelling.to_ascii_uppercase()]));
        }
        let spelling = std::str::from_utf8(spelling).expect("the characters of a symbol are ASCII");
        let id = self.symbols.intern(spelling);
        let before = self.before(TokenKind::Symbol(kind), blank);
        self.push(Token::of_symbol(
            kind,
            id,
            narrow(start),
            narrow(self.place.at),
            before,
        ));
        Ok(())
    }

    /// Reads a string that starts with `quote`, with its suffix.
    fn string(&mut self, quote: u8, blank: Blank) -> Result<(), ParseError> {
        let start = self.place.at;
        let rest = self.rest();
        let Some((length, doubled)) = quoted(&rest[1..], quote) else {
            // lex.literals.unmatched
            self.place.at = self.place.end;
            return Err(match quote {
                b'\'' => self.fault(errors::E6_2, []),
                _ => self.fault(errors::E6_3, []),
            });
        };
        let (quoted, after) = (&rest[1..1 + length], &rest[length + 2..]);
        self.place.at += length + 2;
        let radix = suffix(after);
        self.place.at += usize::from(radix.is_some());

        let value = match radix {
            Some(radix) => {
                Some(decode(radix, quoted).map_err(|error| error.echoing(self.shown()))?)
            }
            None if doubled => Some(undoubled(quoted, quote)),
            None => None,
        };
        let start = narrow(start);
        let end = narrow(self.place.at);
        let before = self.before(TokenKind::String, blank);
        let token = match value {
            Some(value) => Token::of_value(self.out.values.add(&value), start, end, before),
            None => Token::new(TokenKind::String, start, end, before),
        };
        self.push(token);
        Ok(())
    }

    // Faults.

    /// The part of the text that a fault found here shows: from the first token of the
    /// run, or from its start where it has none.
    fn shown(&self) -> std::ops::Range<usize> {
        self.run.first_token.unwrap_or(self.run.from)..self.place.at
    }

    fn fault<const N: usize>(&self, message: Msg<N>, inserts: [Vec<u8>; N]) -> ParseError {
        let shown = self.shown();
        ParseError::raise(message, shown.start, inserts).echoing(shown)
    }

    /// The fault of the byte that comes next, which is outside the character set
    /// (lex.characters.set). It names a whole character where the bytes are UTF-8.
    fn foreign_character(&mut self) -> ParseError {
        let rest = self.rest();
        let length = (1..=4)
            .find(|&length| {
                rest.get(..length)
                    .is_some_and(|bytes| std::str::from_utf8(bytes).is_ok())
            })
            .unwrap_or(1);
        let character = &rest[..length];
        self.place.at += length;
        let codes: String = character.iter().map(|byte| format!("{byte:02X}")).collect();
        let shown = match character {
            [0] => Vec::new(),
            _ => character.to_vec(),
        };
        self.fault(errors::E13_1, [shown, codes.into_bytes()])
    }

    // Resources.

    /// The end delimiter of the clause just read when it is a correct `::RESOURCE`
    /// clause (dir.resource.create, dir.resource.delimiter).
    fn resource_delimiter(&self) -> Option<Vec<u8>> {
        let is = |token: &Token, keyword: &str| {
            token
                .symbol()
                .is_some_and(|id| self.symbols.name(id) == keyword)
        };
        let [colons, resource, name, end @ ..] = &self.out.tokens[self.clause..] else {
            return None;
        };
        if colons.kind() != TokenKind::DoubleColon || !is(resource, "RESOURCE") || !name.is_name() {
            return None;
        }
        match end {
            [] => Some(b"::END".to_vec()),
            [end, delimiter] if is(end, "END") => match delimiter.symbol() {
                Some(id) => Some(self.symbols.name(id).as_bytes().to_vec()),
                None => self.out.value(delimiter).map(<[u8]>::to_vec),
            },
            _ => None,
        }
    }

    /// Skips the lines after the `::RESOURCE` clause just read, up to and including the
    /// one that starts with `delimiter`, and keeps them as the data of the resource.
    /// Where no line does, nothing more is read, and so nothing ever is after such a
    /// clause in an INTERPRET text, which has one line.
    fn resource_data(&mut self, delimiter: &[u8]) {
        // This drops what a semicolon after the clause leaves of the line.
        let first = self.place.line + 1;
        let lines = self.lines.get(first..).unwrap_or_default();
        let length = lines
            .iter()
            .position(|&(start, end)| self.text[start..end].starts_with(delimiter));
        match length {
            Some(length) => {
                self.out.resources.push(Resource {
                    first: narrow(self.clause),
                    lines: first + 1..first + 1 + length,
                });
                self.go_to_line(first + length + 1);
            }
            None => self.go_to_line(self.lines.len()),
        }
    }
}

/// How many of the first bytes of `text` are symbol characters.
fn symbol_characters(text: &[u8]) -> usize {
    text.iter()
        .position(|&byte| !is_symbol_character(byte))
        .unwrap_or(text.len())
}

/// How many of the first bytes of `text` are digits.
fn digits(text: &[u8]) -> usize {
    text.iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(text.len())
}

/// Whether `text` is digits with at most one period, the part of a number before its
/// exponent (lex.symbols.number).
fn is_mantissa(text: &[u8]) -> bool {
    let whole = digits(text);
    match &text[whole..] {
        [] => whole > 0,
        [b'.', fraction @ ..] => digits(fraction) == fraction.len() && whole + fraction.len() > 0,
        _ => false,
    }
}

/// How many bytes after the first `length` of `text`, a run of symbol characters,
/// belong to it as the sign and the digits of its exponent (lex.symbols.number).
fn signed_exponent(text: &[u8], length: usize) -> Option<usize> {
    let [mantissa @ .., b'e' | b'E'] = &text[..length] else {
        return None;
    };
    let [b'+' | b'-', after @ ..] = &text[length..] else {
        return None;
    };
    let exponent = symbol_characters(after);
    let is_number = exponent > 0 && digits(&after[..exponent]) == exponent && is_mantissa(mantissa);
    is_number.then_some(1 + exponent)
}

/// The kind of the symbol `spelling`, which has no signed exponent.
fn symbol_kind(spelling: &[u8]) -> SymbolKind {
    match spelling {
        [b'0'..=b'9', ..] | [b'.'] => SymbolKind::Constant,
        // lex.symbols.environment. An exponent without digits, as in `.5E`, still makes
        // the symbol a constant one, though it is no number.
        [b'.', ..] => {
            let is_constant = match spelling.iter().position(|byte| matches!(byte, b'e' | b'E')) {
                Some(at) => {
                    let exponent = &spelling[at + 1..];
                    digits(exponent) == exponent.len() && is_mantissa(&spelling[..at])
                }
                None => is_mantissa(spelling),
            };
            match is_constant {
                true => SymbolKind::Constant,
                false => SymbolKind::Environment,
            }
        }
        // lex.symbols.variable
        _ => match spelling.iter().position(|&byte| byte == b'.') {
            None => SymbolKind::Simple,
            Some(period) if period + 1 == spelling.len() => SymbolKind::Stem,
            Some(_) => SymbolKind::Compound,
        },
    }
}

/// How many bytes of `text`, which follows an opening `quote`, stand before the closing
/// one, and whether a doubled quote mark is among them (lex.literals.string). `None`
/// where no quote mark closes the string.
fn quoted(text: &[u8], quote: u8) -> Option<(usize, bool)> {
    let mut length = 0;
    let mut doubled = false;
    loop {
        length += text[length..].iter().position(|&byte| byte == quote)?;
        if text.get(length + 1) != Some(&quote) {
            return Some((length, doubled));
        }
        length += 2;
        doubled = true;
    }
}

/// `quoted`, what stands between two marks `quote`, with one mark for every two.
fn undoubled(quoted: &[u8], quote: u8) -> Vec<u8> {
    let mut value = Vec::with_capacity(quoted.len());
    let mut after_quote = false;
    for &byte in quoted {
        after_quote = byte == quote && !after_quote;
        if !after_quote {
            value.push(byte);
        }
    }
    value
}

/// The radix that the start of `text`, which follows a closing quote mark, gives the
/// string (lex.literals.suffix).
fn suffix(text: &[u8]) -> Option<Radix> {
    match text {
        [_, next, ..] if is_symbol_character(*next) => None,
        [suffix, ..] => Radix::of_suffix(*suffix),
        [] => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_is_too_long_is_a_fault_in_line_1() {
        for kind in [SourceKind::Program, SourceKind::Interpret] {
            let source = ProgramSource::new(b"a;b;#".to_vec(), kind);
            let mut symbols = SymbolTable::default();

            let tokens = scan_up_to(4, &source, &mut symbols);
            let fault = tokens.fault().expect("a fault");
            assert_eq!((fault.code(), fault.sub()), (5, 0));
            assert!(fault.inserts().is_empty());
            assert_eq!(source.line_of(fault.clause().start), 1);
            assert_eq!(tokens.clauses().len(), 0);
            assert!(tokens.reader().next_clause().is_err());
            assert!(symbols.is_empty());

            let tokens = scan_up_to(5, &source, &mut symbols);
            assert_eq!(tokens.fault().map(ParseError::code), Some(13));
            assert_eq!(tokens.clauses().len(), 2);
        }
    }

    #[test]
    fn every_place_in_the_longest_text_fits_a_token() {
        assert_eq!(narrow(usize::cast_from(LONGEST_TEXT)), u32::MAX);
    }
}

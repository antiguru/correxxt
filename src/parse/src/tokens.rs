//! The tokens and clauses of a text.

use std::ops::Range;

use correxxt_cast::CastFrom;

use crate::error::ParseError;
use crate::reader::Reader;
use crate::source::ProgramSource;
use crate::symbols::SymbolTable;
use crate::token::{Token, TokenKind};

/// The tokens and clauses of a text, up to the clause that holds its first fault.
///
/// The parser goes through them with a [`Reader`]. A caller that only looks at them
/// takes [`tokens`](Self::tokens) or [`clauses`](Self::clauses).
pub struct Tokens<'s> {
    source: &'s ProgramSource,
    pub(crate) tokens: Vec<Token>,
    pub(crate) clauses: Vec<Entry>,
    /// The resources whose data ends, in the order of their clauses.
    pub(crate) resources: Vec<Resource>,
    pub(crate) values: Values,
    pub(crate) fault: Option<ParseError>,
}

/// Where a clause stands, in the text and among the tokens.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) start: u32,
    pub(crate) end: u32,
    /// The index of its first token.
    pub(crate) first: u32,
    /// The index after that of its last token.
    pub(crate) last: u32,
}

/// The data of a `::RESOURCE` clause.
#[derive(Clone, Debug)]
pub(crate) struct Resource {
    /// The index of the first token of the clause.
    pub(crate) first: u32,
    /// The numbers of the lines, from 1.
    pub(crate) lines: Range<usize>,
}

/// The values of the strings that the text doesn't hold as they are.
#[derive(Default, Debug)]
pub(crate) struct Values {
    /// The values, one after the other.
    bytes: Vec<u8>,
    /// Where each of them ends.
    ends: Vec<usize>,
}

impl Values {
    /// Adds `value` and answers its number.
    pub(crate) fn add(&mut self, value: &[u8]) -> usize {
        self.bytes.extend_from_slice(value);
        self.ends.push(self.bytes.len());
        self.ends.len() - 1
    }

    fn get(&self, number: usize) -> &[u8] {
        let start = number.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.bytes[start..self.ends[number]]
    }
}

/// How many of `tokens`, the tokens of a clause, are its label and the colon after it
/// (lex.clauses.label): 2, or 0 where it starts with no label.
pub(crate) fn label_length(tokens: &[Token]) -> usize {
    match tokens {
        [name, colon, ..] if colon.kind() == TokenKind::Colon && name.is_name() => 2,
        _ => 0,
    }
}

/// `at`, a place in a text that [`Tokens::scan`] took or among its tokens.
pub(crate) fn narrow(at: usize) -> u32 {
    u32::try_from(at).expect("a text of less than 4 GiB")
}

impl<'s> Tokens<'s> {
    /// Reads the text of `source`, all of it or up to its first fault, and adds its
    /// symbols to `symbols`. The ids that `symbols` already gave out stay as they are.
    ///
    /// A text of 4 GiB or more is not read. Its fault is error 5, in line 1.
    ///
    /// # Panics
    ///
    /// When `symbols` comes to hold 2^31 symbols.
    pub fn scan(source: &'s ProgramSource, symbols: &mut SymbolTable) -> Self {
        crate::scan::scan(source, symbols)
    }

    /// Nothing read yet.
    pub(crate) fn empty(source: &'s ProgramSource) -> Self {
        Tokens {
            source,
            tokens: Vec::new(),
            clauses: Vec::new(),
            resources: Vec::new(),
            values: Values::default(),
            fault: None,
        }
    }

    /// The source that was read.
    pub fn source(&self) -> &'s ProgramSource {
        self.source
    }

    /// Every token, in the order of the text. Those of the clause that holds the fault
    /// are not there.
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// Every clause, labels included, in the order of the text. The clause that holds
    /// the fault is not there, and null clauses are not either.
    pub fn clauses(&self) -> impl ExactSizeIterator<Item = Clause<'_>> + Clone {
        self.clauses.iter().map(|&entry| Clause {
            tokens: self,
            entry,
        })
    }

    /// The first fault of the text, which stands after every clause of
    /// [`clauses`](Self::clauses).
    pub fn fault(&self) -> Option<&ParseError> {
        self.fault.as_ref()
    }

    /// The value of `token`, one of these tokens, when it is a string, and `None` for
    /// any other token.
    pub fn value(&self, token: &Token) -> Option<&[u8]> {
        if token.kind() != TokenKind::String {
            return None;
        }
        Some(match token.value_number() {
            Some(number) => self.values.get(number),
            // The text holds the value between the quote marks.
            None => self
                .source
                .span_bytes(token.start() + 1..token.end() - 1)
                .expect("a token of this text"),
        })
    }

    /// A reader that stands before the first clause.
    pub fn reader(&self) -> Reader<'_> {
        Reader::new(self)
    }

    /// Lets `change` replace strings that a symbol follows as a suffix, as an
    /// experimental feature does with `"1F3B7"U`. This is for the time before the
    /// parser starts.
    ///
    /// `change` is called for every string whose next token in the clause is a symbol
    /// that [touches](Token::touches_previous) it, in the order of the text, with the
    /// string, its value and the symbol. It answers
    ///
    /// * `Ok(None)` to leave both as they are,
    /// * `Ok(Some(value))` to put one string with that value in place of both. Its
    ///   range runs from the start of the string to the end of the symbol.
    /// * `Err(error)` for a fault. The clause that holds it and all after it are
    ///   dropped, and `error` becomes [the fault](Self::fault) of the text. Unless it
    ///   has a range already, it shows the clause up to the end of the symbol.
    ///
    /// A comment between the two doesn't keep them from touching. Where it should,
    /// `change` compares the end of the string with the start of the symbol.
    ///
    /// A new string before a colon at the start of a clause makes a label, as any
    /// string does. The data of a `::RESOURCE` clause was found before the change, by
    /// the clause as it is written. One that is correct only after the change has no
    /// [`data_lines`](Clause::data_lines), like one whose data doesn't end.
    pub fn replace_suffixed(
        &mut self,
        mut change: impl FnMut(&Token, &[u8], &Token) -> Result<Option<Vec<u8>>, ParseError>,
    ) {
        let tokens = std::mem::take(&mut self.tokens);
        let clauses = std::mem::take(&mut self.clauses);
        let resources = std::mem::take(&mut self.resources);
        let mut resources = resources.into_iter().peekable();
        for entry in clauses {
            let first = self.tokens.len();
            let mut rest = &tokens[usize::cast_from(entry.first)..usize::cast_from(entry.last)];
            while let [token, after @ ..] = rest {
                rest = after;
                let mut token = *token;
                if token.kind() == TokenKind::String
                    && let [suffix, after @ ..] = rest
                    && matches!(suffix.kind(), TokenKind::Symbol(_))
                    && suffix.touches_previous()
                {
                    let value = self.value(&token).expect("a string has a value");
                    match change(&token, value, suffix) {
                        Ok(None) => {}
                        Ok(Some(value)) => {
                            let number = self.values.add(&value);
                            token = Token::of_value(
                                number,
                                narrow(token.start()),
                                narrow(suffix.end()),
                                token.before(),
                            );
                            rest = after;
                        }
                        Err(error) => {
                            self.tokens.truncate(first);
                            let shown = usize::cast_from(entry.start)..suffix.end();
                            self.fault = Some(error.echoing(shown));
                            return;
                        }
                    }
                }
                self.tokens.push(token);
            }
            if let Some(resource) = resources.next_if(|resource| resource.first == entry.first) {
                self.resources.push(Resource {
                    first: narrow(first),
                    lines: resource.lines,
                });
            }
            self.push_clauses(first, entry.end);
        }
    }

    /// Adds the clause of the tokens from `first` on, whose text ends at `end`, with the
    /// labels before it as clauses of their own.
    fn push_clauses(&mut self, first: usize, end: u32) {
        let mut first = first;
        while first < self.tokens.len() {
            let tokens = &self.tokens[first..];
            let (length, end) = match label_length(tokens) {
                0 => (tokens.len(), end),
                length => (length, narrow(tokens[length - 1].end())),
            };
            self.clauses.push(Entry {
                start: narrow(tokens[0].start()),
                end,
                first: narrow(first),
                last: narrow(first + length),
            });
            first += length;
        }
    }
}

impl std::fmt::Debug for Tokens<'_> {
    /// Reports the shape rather than the tokens.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("source", self.source)
            .field("tokens", &self.tokens.len())
            .field("clauses", &self.clauses.len())
            .field("fault", &self.fault)
            .finish()
    }
}

/// One clause: a label with its colon, or any other clause without the labels before
/// it.
#[derive(Copy, Clone)]
pub struct Clause<'t> {
    pub(crate) tokens: &'t Tokens<'t>,
    pub(crate) entry: Entry,
}

impl<'t> Clause<'t> {
    /// The bytes of the text that the clause takes, from the first byte of its first
    /// token. A label ends after its colon. Any other clause ends after its semicolon
    /// or at the end of the last line that it is on, or where
    /// [`Reader::end_clause`](crate::Reader::end_clause) ended it.
    pub fn range(&self) -> Range<usize> {
        usize::cast_from(self.entry.start)..usize::cast_from(self.entry.end)
    }

    /// The tokens of the clause. A label has two, its name and the colon.
    pub fn tokens(&self) -> &'t [Token] {
        &self.tokens.tokens[usize::cast_from(self.entry.first)..usize::cast_from(self.entry.last)]
    }

    /// For a label, the token of its name, a symbol or a string.
    pub fn label(&self) -> Option<&'t Token> {
        match self.tokens() {
            tokens @ [name, _] if label_length(tokens) == 2 => Some(name),
            _ => None,
        }
    }

    /// For a correct `::RESOURCE` clause, the lines of its data, as numbers for
    /// [`ProgramSource::line`]. The range is empty where there is no data. `None` for
    /// any other clause, and also where the data doesn't end, which
    /// dir.resource.delimiter makes an error.
    pub fn data_lines(&self) -> Option<Range<usize>> {
        let resources = &self.tokens.resources;
        resources
            .binary_search_by_key(&self.entry.first, |resource| resource.first)
            .ok()
            .map(|at| resources[at].lines.clone())
    }
}

impl std::fmt::Debug for Clause<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clause")
            .field("range", &self.range())
            .field("tokens", &self.tokens())
            .finish()
    }
}

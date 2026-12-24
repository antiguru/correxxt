//! The `PARSE` template engine: a byte string and a template in, assignments
//! out.
//! ```text
//! parse value 'abcdefghij' with p 5 q -2 r  ->  [abcd][efghij][cdefghij]
//! parse value 'abcdefghij' with p 5 q <2 r  ->  [abcd][cd]    [cdefghij]
//! ```

mod literal;
mod trigger;
mod walk;

pub(crate) use literal::literal_writes;
pub(crate) use walk::{HELD, STOPPING_WALK_REGISTERS, WALK_REGISTERS};

use crate::error::{Failure, Raised};
use crate::trace::TraceMode;
use crate::version::{PLATFORM, VERSION};
use crate::{Code, Interp, Loud};
use correxxt_core::{Bytes, Decoded, InlineText, ObjRef};
use correxxt_parse::{ExprView, Parse, ParseSource, ParseTrigger, TriggerPlace};

/// The two bytes `PARSE` treats as whitespace when carving a section into
/// words: blank and tab, and nothing else.
fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// `bytes` under `PARSE UPPER`'s or `PARSE LOWER`'s fold, in place: the
/// ASCII letters alone change case, every other byte stays. The fold runs a
/// word of eight bytes at a time, since a parse string folded at
/// `ParseBegin` is folded again at each `ParseRun` after it.
fn fold(parse: &Parse, bytes: &mut [u8]) {
    const ONES: u64 = u64::from_ne_bytes([1; 8]);
    const HIGH: u64 = u64::from_ne_bytes([0x80; 8]);
    let (first, last) = match (parse.upper, parse.lower) {
        (true, _) => (b'a', b'z'),
        (false, true) => (b'A', b'Z'),
        (false, false) => return,
    };
    // A byte's low seven bits plus `0x80 - first` reach its high bit where
    // they are at least `first`, plus `0x7f - last` where they are past
    // `last`, and neither sum carries into the next byte. A letter has
    // the first and not the second, and its own high bit clear; its case
    // is the bit `0x20`, two below the high bit.
    let at_least_first = ONES * u64::from(0x80 - first);
    let past_last = ONES * u64::from(0x7f - last);
    let (words, rest) = bytes.as_chunks_mut::<8>();
    for chunk in words {
        let word = u64::from_ne_bytes(*chunk);
        let low = word & !HIGH;
        let letters = (low + at_least_first) & !(low + past_last) & !word & HIGH;
        *chunk = (word ^ (letters >> 2)).to_ne_bytes();
    }
    if parse.upper {
        rest.make_ascii_uppercase();
    } else {
        rest.make_ascii_lowercase();
    }
}

/// Whether `PARSE UPPER`'s or `PARSE LOWER`'s fold leaves `bytes` as they
/// are.
fn unfolded(parse: &Parse, bytes: &[u8]) -> bool {
    if parse.upper {
        !bytes.iter().any(u8::is_ascii_lowercase)
    } else {
        !bytes.iter().any(u8::is_ascii_uppercase)
    }
}

/// Where one `PARSE` clause's templates get their strings.
enum ParseStrings {
    /// A single-string source. The slot empties on the first take, so a
    /// template past the first parses the null string -- which is the rule
    /// [`Interp::next_template`] wants and gets here for free.
    One(Option<(SourceText, Option<ObjRef>)>),
    /// `PARSE ARG`: the index of the argument the next template reads.
    Arg(usize),
}

/// Where one template's parse string lives while its triggers walk it.
enum SourceText {
    /// Bytes this walk owns, from [`Interp::parse_buffers`].
    Owned(Vec<u8>),
    /// Bytes carried in the handle, which is a `Copy` value this enum holds,
    /// so nothing in the arena reaches them.
    Inline(InlineText),
    /// A rooted `Body::Text`, read where it already is rather than copied,
    /// with the length it had when the walk started.
    ///
    /// **The slice is derived at each use and never held across a call that
    /// can allocate**: an allocation can grow the arena's slot vector and move
    /// the object's inline bytes with it. The borrow of `Interp` that
    /// [`SourceText::bytes`] hands back is what enforces that, since a `&mut
    /// self` call ends it. The length is the one thing kept rather than
    /// re-derived, and [`SourceText::bytes`] asserts it against the object.
    Text { value: ObjRef, length: usize },
}

impl SourceText {
    /// The parse string's bytes, wherever they live.
    ///
    /// # Panics
    ///
    /// When [`SourceText::Text`] no longer names a live `Body::Text`, which is
    /// a parse source that lost its root rather than anything a program can
    /// write. `Interp::source_text` is the one constructor of that arm and it
    /// roots what it borrows from.
    fn bytes<'a>(&'a self, interp: &'a Interp) -> &'a [u8] {
        match self {
            SourceText::Owned(buffer) => buffer,
            SourceText::Inline(inline) => inline,
            SourceText::Text { value, length } => match interp.heap.body_text(*value) {
                Some(bytes) => {
                    debug_assert_eq!(bytes.len(), *length, "the parse source changed length");
                    bytes
                }
                None => unreachable!("the parse source was collected mid-template"),
            },
        }
    }

    /// How long the parse string is, without reaching the arena for it.
    fn len(&self) -> usize {
        match self {
            SourceText::Owned(buffer) => buffer.len(),
            SourceText::Inline(inline) => inline.len(),
            SourceText::Text { length, .. } => *length,
        }
    }

    /// The pool buffer this source took, for a caller handing it back.
    fn into_buffer(self) -> Option<Vec<u8>> {
        match self {
            SourceText::Owned(buffer) => Some(buffer),
            SourceText::Inline(_) | SourceText::Text { .. } => None,
        }
    }
}

/// The positions a template's triggers move over its parse string.
pub(crate) struct Cursor {
    length: usize,
    /// The start of the section this trigger's targets are carved from.
    start: usize,
    /// One past its end.
    end: usize,
    /// Where the last match began. Every *relative* trigger measures from
    /// here.
    pattern_start: usize,
    /// One past where the last match ended -- the same position for a numeric
    /// trigger, `needle.len()` further on for a string one. Where the next
    /// *section* and the next string search begin.
    pattern_end: usize,
    /// How far into `start..end` the word carving has got.
    subcurrent: usize,
    /// The number a rendered parse string was made from, which a piece
    /// covering the whole string assigns; see `Interp::rendered_source`.
    origin: Option<ObjRef>,
}

impl Cursor {
    /// A fresh cursor over a parse string of `length` bytes, every position at
    /// the origin.
    pub(crate) fn new(length: usize) -> Cursor {
        Cursor {
            length,
            start: 0,
            end: 0,
            pattern_start: 0,
            pattern_end: 0,
            subcurrent: 0,
            origin: None,
        }
    }

    /// The implicit trailing trigger: the section runs from the end of the
    /// last match to the end of the string.
    fn move_to_end(&mut self) {
        self.start = self.pattern_end;
        self.pattern_end = self.length;
        self.pattern_start = self.length;
        self.end = self.length;
        self.subcurrent = self.start;
    }

    /// `+n`. Forward from the last match's start, **with the Rexx
    /// no-movement rule**: if the new position is not past the old one the
    /// section runs to the end of the string instead and the match position
    /// does not move. Measured: `p +0 q` gives both the whole string.
    fn forward(&mut self, offset: usize) {
        self.start = self.pattern_start;
        self.end = self.start.saturating_add(offset).min(self.length);
        if self.end <= self.start {
            self.end = self.length;
            self.pattern_start = self.start;
        } else {
            self.pattern_start = self.end;
        }
        self.pattern_end = self.pattern_start;
        self.subcurrent = self.start;
    }

    /// `>n`. The same movement as `+n` **without** the no-movement rule, so
    /// the section is an exact slice and an offset of zero gives the null
    /// string. Measured: `p >0 q` gives `p = ''`.
    fn forward_length(&mut self, offset: usize) {
        self.start = self.pattern_start;
        self.end = self.start.saturating_add(offset).min(self.length);
        self.pattern_start = self.end;
        self.pattern_end = self.pattern_start;
        self.subcurrent = self.start;
    }

    /// `=n`, and a bare numeric symbol. Column `n` is origin one, so a zero
    /// and a one are the same position -- measured, `p 0 q` and `p 1 q` both
    /// give the whole string twice.
    fn absolute(&mut self, column: usize) {
        let offset = column.saturating_sub(1);
        self.start = self.pattern_end;
        if offset <= self.start {
            self.end = self.length;
            self.pattern_start = offset;
        } else {
            self.end = offset.min(self.length);
            self.pattern_start = self.end;
        }
        self.pattern_end = self.pattern_start;
        self.subcurrent = self.start;
    }

    /// `-n`. The match position moves back, clamped at the origin, and the
    /// section runs from the *old* match position to the end of the string.
    /// So backward movement never assigns the null string -- measured, `p 5 q
    /// -99 r` gives `r` the whole string.
    fn backward(&mut self, offset: usize) {
        self.start = self.pattern_start;
        self.end = self.length;
        self.pattern_start = self.pattern_start.saturating_sub(offset);
        self.pattern_end = self.pattern_start;
        self.subcurrent = self.start;
    }

    /// `<n`. The `n` bytes *ending at* the match position, clamped at the
    /// origin. Not `-n` with a different sign: this is an exact slice and
    /// `p <0 q` gives `p = ''`. The match position stays where it was, so
    /// the next piece, and a search after it, begin there: `<n` is `-n`
    /// followed by `+n`.
    fn backward_length(&mut self, offset: usize) {
        self.start = self.pattern_start.saturating_sub(offset);
        self.end = self.pattern_start;
        self.pattern_end = self.pattern_start;
        self.subcurrent = self.start;
    }

    /// A literal or `(expr)` pattern. Searches from the end of the last
    /// match, so searches are non-overlapping.
    fn search(&mut self, string: &[u8], needle: &[u8]) {
        self.match_at(find(string, needle, self.pattern_end, false), needle.len());
    }

    /// [`search`](Self::search) under `PARSE CASELESS`.
    fn caseless_search(&mut self, string: &[u8], needle: &[u8]) {
        self.match_at(find(string, needle, self.pattern_end, true), needle.len());
    }

    /// The half of a string search that is not the comparison: where the two
    /// searches put the five positions once they know whether they matched.
    fn match_at(&mut self, found: Option<usize>, needle_length: usize) {
        self.start = self.pattern_end;
        match found {
            Some(at) => {
                self.end = at;
                self.pattern_start = at;
                self.pattern_end = at + needle_length;
            }
            None => {
                self.end = self.length;
                self.pattern_start = self.length;
                self.pattern_end = self.length;
            }
        }
        self.subcurrent = self.start;
    }

    /// The next blank-delimited word of the current section, as a range into
    /// `string`, or an empty range once the section is used up.
    fn next_word(&mut self, string: &[u8]) -> std::ops::Range<usize> {
        debug_assert_eq!(
            string.len(),
            self.length,
            "the parse string changed length under the cursor"
        );
        if self.subcurrent >= self.end {
            return 0..0;
        }
        // Scanned as slices, which carry their own bound, rather than by
        // indexing `string` at each position.
        let blanks = string[self.subcurrent..]
            .iter()
            .position(|&byte| !is_blank(byte))
            .unwrap_or(self.length - self.subcurrent);
        self.subcurrent += blanks;
        if self.subcurrent >= self.end {
            return 0..0;
        }
        let word_end = string[self.subcurrent..self.end]
            .iter()
            .position(|&byte| is_blank(byte));
        match word_end {
            // No blank before the section's end: the rest of the section is
            // the word.
            None => {
                let word = self.subcurrent..self.end;
                self.subcurrent = self.end;
                word
            }
            // The terminating blank is consumed as well, so the next scan
            // starts past it.
            Some(length) => {
                let at = self.subcurrent + length;
                let word = self.subcurrent..at;
                self.subcurrent = at + 1;
                word
            }
        }
    }

    /// Everything left in the current section, leading blanks included -- what
    /// the *last* target of a trigger gets. Measured: `p q r` on `'a  b  c'`
    /// gives `r = ' c'`, so only the final target keeps them.
    fn remainder(&mut self) -> std::ops::Range<usize> {
        if self.subcurrent >= self.end {
            return 0..0;
        }
        let rest = self.subcurrent..self.end;
        self.subcurrent = self.end;
        rest
    }
}

/// The first offset at or after `from` where `needle` occurs in `haystack`,
/// or `None`.
fn find(haystack: &[u8], needle: &[u8], from: usize, caseless: bool) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    // Searched as one slice from `from` rather than by indexing `haystack` at
    // each candidate offset: `windows` and `iter` both carry their own bound,
    // where `&haystack[at..at + needle.len()]` is a range check per position.
    let tail = &haystack[from..];
    if needle.len() > tail.len() {
        return None;
    }
    let at = match (needle, caseless) {
        // A one-byte pattern is the common case and the one a byte scan can
        // do without building a window per position -- `samples/rexxcps.rex`
        // searches for a single `b` on four of its inner loop's clauses.
        // `find_byte` is `builtin::string`'s own scan, a word at a time; its
        // doc has the argument for why the lowest flagged byte is the first
        // match, and the test that runs that argument rather than resting on
        // it.
        ([byte], false) => crate::builtin::string::find_byte(tail, *byte),
        ([byte], true) => {
            let folded = byte.to_ascii_lowercase();
            tail.iter()
                .position(|candidate| candidate.to_ascii_lowercase() == folded)
        }
        (_, false) => tail.windows(needle.len()).position(|w| w == needle),
        (_, true) => tail
            .windows(needle.len())
            .position(|w| w.eq_ignore_ascii_case(needle)),
    };
    at.map(|at| at + from)
}

/// How many source buffers [`Interp::parse_buffers`] parks between `PARSE`
/// instructions, and the widest one it will park.
const PARSE_BUFFERS_KEPT: usize = 8;
const PARSE_BUFFER_BYTES_KEPT: usize = 4096;

impl Interp {
    /// An empty buffer for a `PARSE` source string. See
    /// [`Interp::parse_buffers`].
    fn take_parse_buffer(&mut self) -> Vec<u8> {
        self.parse_buffers.pop().unwrap_or_default()
    }

    /// `value`'s text in a buffer from the pool.
    fn rendered_into_parse_buffer(&mut self, value: ObjRef) -> Vec<u8> {
        let mut buffer = self.take_parse_buffer();
        buffer.extend_from_slice(&self.to_text(value));
        buffer
    }

    /// `value`'s rendering for a trace line, in a buffer from the pool: its
    /// text, or for an object its string value.
    fn traced_into_parse_buffer(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        match value.decode() {
            Decoded::Heap { .. } => self.object_into_parse_buffer(value),
            _ => Ok(self.rendered_into_parse_buffer(value)),
        }
    }

    /// [`Interp::traced_into_parse_buffer`] of a heap value.
    #[cold]
    #[inline(never)]
    fn object_into_parse_buffer(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        let text = self.traced_string_value_text(value)?;
        let mut buffer = self.take_parse_buffer();
        buffer.extend_from_slice(&text);
        Ok(buffer)
    }

    /// Hands a source buffer back, if it is one worth keeping.
    fn give_parse_buffer(&mut self, mut buffer: Vec<u8>) {
        if buffer.capacity() == 0
            || buffer.capacity() > PARSE_BUFFER_BYTES_KEPT
            || self.parse_buffers.len() >= PARSE_BUFFERS_KEPT
        {
            return;
        }
        buffer.clear();
        self.parse_buffers.push(buffer);
    }

    /// Hands back whatever a spent source borrowed from the pool.
    fn give_source(&mut self, source: SourceText) {
        if let Some(buffer) = source.into_buffer() {
            self.give_parse_buffer(buffer);
        }
    }

    /// Hands back the string a template walk did not consume.
    fn give_parse_strings(&mut self, strings: ParseStrings) {
        match strings {
            ParseStrings::One(Some((source, _))) => self.give_source(source),
            ParseStrings::One(None) | ParseStrings::Arg(_) => {}
        }
    }

    /// `value` as a parse string: its own bytes where nothing can move them
    /// out from under the walk, and a copy in a pool buffer where they can.
    ///
    /// `Body::Text`'s bytes are written by the `alloc` that builds the object
    /// and otherwise only by `Interp::concat_onto`, which appends to a string
    /// that nothing but its own chain's register holds -- never one a `PARSE`
    /// has in hand. No other body in the value model holds bytes that are
    /// immutable for a whole clause -- a `MutableBuffer`'s contents are not.
    /// A folding `PARSE` copies a string the fold would change, because it
    /// rewrites the parse string in place.
    #[inline(always)]
    fn source_text(&mut self, value: ObjRef, parse: &Parse) -> (SourceText, Option<ObjRef>) {
        if !parse.upper && !parse.lower {
            match value.decode() {
                Decoded::Text(inline) => return (SourceText::Inline(inline), None),
                // A tagged integer's digits, rendered where the walk reads
                // them rather than through a pool buffer, beside the number a
                // whole-string piece assigns.
                Decoded::SmallInt(number) => {
                    if let Some(inline) = crate::value::small_int_inline_text(number) {
                        return (SourceText::Inline(inline), Some(value));
                    }
                }
                Decoded::Heap { .. } => {
                    if let Some(length) = self.heap.body_text(value).map(<[u8]>::len) {
                        // Rooted where the borrow is taken, since from here
                        // the walk reads the object rather than a copy of it.
                        // The temporary lives until this clause ends, which
                        // outlasts the walk.
                        self.roots.activity_mut().push_temp(value);
                        return (SourceText::Text { value, length }, None);
                    }
                }
                _ => {}
            }
            return self.rendered_source(value, None);
        }
        self.folded_source_text(value, parse)
    }

    /// [`Interp::source_text`] under `UPPER` or `LOWER`. A string the fold
    /// leaves as it is is read in place, which is ooRexx's answer as well:
    /// `parse upper var u b` over an already upper-case `u` leaves `b` and
    /// `u` one object.
    #[inline(never)]
    fn folded_source_text(&mut self, value: ObjRef, parse: &Parse) -> (SourceText, Option<ObjRef>) {
        match value.decode() {
            Decoded::Text(inline) if unfolded(parse, &inline) => {
                return (SourceText::Inline(inline), None);
            }
            // Digits and a sign, which no fold changes.
            Decoded::SmallInt(number) => {
                if let Some(inline) = crate::value::small_int_inline_text(number) {
                    return (SourceText::Inline(inline), Some(value));
                }
            }
            Decoded::Heap { .. } => {
                if let Some(bytes) = self.heap.body_text(value)
                    && unfolded(parse, bytes)
                {
                    let length = bytes.len();
                    // Rooted as `Interp::source_text` roots it.
                    self.roots.activity_mut().push_temp(value);
                    return (SourceText::Text { value, length }, None);
                }
            }
            _ => {}
        }
        self.rendered_source(value, Some(parse))
    }

    /// `value`'s rendering in a pool buffer, and for a number whose rendering
    /// `fold`, if any, leaves unchanged, the number itself: what a piece
    /// covering the whole string assigns, as the `Text` arm's object is, so
    /// how a value is held does not decide whether it keeps its identity.
    #[inline(never)]
    fn rendered_source(
        &mut self,
        value: ObjRef,
        fold: Option<&Parse>,
    ) -> (SourceText, Option<ObjRef>) {
        let buffer = self.rendered_into_parse_buffer(value);
        let number = match value.decode() {
            Decoded::SmallInt(_) => true,
            Decoded::Heap { .. } => matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(correxxt_core::Body::Num { .. })
            ),
            _ => false,
        };
        if number && fold.is_none_or(|parse| unfolded(parse, &buffer)) {
            // Rooted as `Interp::source_text` roots a borrowed string; a
            // tagged integer is in no arena and the root is harmless.
            self.roots.activity_mut().push_temp(value);
            return (SourceText::Owned(buffer), Some(value));
        }
        (SourceText::Owned(buffer), None)
    }

    /// One piece of the parse string in a buffer from the pool, for a caller
    /// that needs the bytes across a `&mut self` call.
    fn copied_piece(&mut self, source: &SourceText, piece: std::ops::Range<usize>) -> Vec<u8> {
        let mut buffer = self.take_parse_buffer();
        buffer.extend_from_slice(&source.bytes(self)[piece]);
        buffer
    }

    /// Carves one target's piece out of the parse string and builds its text
    /// value, **under a single borrow of the source**: the carving indexes the
    /// bytes and so does the value, so one derivation serves both.
    fn take_piece(
        &mut self,
        source: &SourceText,
        cursor: &mut Cursor,
        last: bool,
    ) -> (std::ops::Range<usize>, ObjRef) {
        let string = source.bytes(self);
        let piece = if last {
            cursor.remainder()
        } else {
            cursor.next_word(string)
        };
        // **A piece that is the whole parse string is the parse string**,
        // where that is an object: what ooRexx assigns too (`parse var a b`
        // leaves `b` and `a` one object in an `IdentityTable`), and no copy.
        // Ahead of the inline test, so a short number keeps its identity as
        // a long one does.
        if piece.start == 0 && piece.end == string.len() {
            if let SourceText::Text { value, .. } = *source {
                return (piece, value);
            }
            if let Some(value) = cursor.origin {
                return (piece, value);
            }
        }
        let bytes = &string[piece.start..piece.end];
        if let Some(inline) = ObjRef::inline_text(bytes) {
            return (piece, inline);
        }
        let value = self.text_bytes(Bytes::from_slice(bytes));
        self.charge_text(piece.len());
        (piece, value)
    }

    /// `PARSE ARG`'s string for the template at argument position `at`.
    fn argument_text(
        &mut self,
        at: usize,
        parse: &Parse,
    ) -> Result<(SourceText, Option<ObjRef>), Failure> {
        let argument = match self.activity.call_context.arguments.get(at) {
            Some(Some(argument)) => Some(*argument),
            Some(None) | None => None,
        };
        match argument {
            // `PARSE ARG` converts each argument through the same
            // initialisation the other sources reach, and traces no `>K>` of
            // its own to disagree with.
            Some(value) => {
                let value = self.required_string_value(value)?;
                Ok(self.source_text(value, parse))
            }
            None => Ok((SourceText::Owned(self.take_parse_buffer()), None)),
        }
    }

    /// One `PARSE` instruction: resolve the source, then walk the template.
    /// `evaluated` is the source already in hand: `PARSE VALUE`'s expression
    /// as the stream evaluated it, or a simple `PARSE VAR` name as the
    /// compiled walk read it before handing the clause over, so that neither
    /// is evaluated or read, nor a `NOVALUE` hook sent, a second time. The
    /// compiled walk takes every clause with a pattern operand it does not
    /// read in place or a message-term target, so this one has neither.
    pub(crate) fn exec_parse(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        evaluated: Option<ObjRef>,
    ) -> Result<(), Failure> {
        // **`PARSE VAR name w1 ... rest`, untraced, has a walk of its own**,
        // out of line so that it leaves this one's code as it was.
        if let ParseSource::Var(id) = parse.source
            && let [Some(trigger)] = parse.template.as_slice()
            && trigger.place == TriggerPlace::Rest
            && !(parse.upper || parse.lower)
        {
            let traced = self.traced_mode();
            if !(traced.results || traced.intermediates) {
                return self.parse_var_words(code, parse, id, trigger);
            }
        }
        self.exec_parse_general(code, parse, evaluated)
    }

    /// [`Interp::exec_parse`] for every shape [`Interp::parse_var_words`]
    /// does not take.
    #[inline(never)]
    fn exec_parse_general(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        evaluated: Option<ObjRef>,
    ) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let mut strings = self.parse_strings(code, parse, indent, evaluated)?;
        let (mut source, mut cursor) = self.next_template(&mut strings, parse, indent)?;

        for entry in &parse.template {
            let Some(trigger) = entry else {
                // The comma fence is a template boundary and not a trigger:
                // it advances to the next parse string, which for `PARSE ARG`
                // is the next argument and for every other source is the null
                // string.
                let (next_source, next_cursor) = self.next_template(&mut strings, parse, indent)?;
                cursor = next_cursor;
                let spent = std::mem::replace(&mut source, next_source);
                self.give_source(spent);
                continue;
            };
            self.apply_trigger(code, trigger, parse.caseless, &source, &mut cursor, indent)?;
            // A refused line of the pattern stops the clause before the
            // targets to its left are assigned.
            self.raise_refused_trace()?;
            let traced = self.traced_mode();
            if self
                .assign_targets(code, trigger, &source, &mut cursor, indent, 0, traced)?
                .is_some()
            {
                return Err(Loud::parse_part_not_walked().into());
            }
        }
        // Only on the way out through the bottom: a template that leaves
        // through `?` above drops its buffers instead, which is the same
        // trade every lender in this interpreter makes.
        self.give_source(source);
        self.give_parse_strings(strings);
        Ok(())
    }

    /// [`Interp::exec_parse`] for `PARSE VAR name t1 t2 ...` with nothing
    /// traced: one string, no fold, and a template of words alone. The steps
    /// the general walk takes for that shape, in the same order -- the read,
    /// the required-string protocol, the implicit end trigger, then each
    /// target's piece and assignment -- with none of the machinery for the
    /// shapes this one is not: several strings, a fold, a trigger to
    /// evaluate, a line to trace. A stem or compound name goes to the general
    /// walk, which has their reads.
    ///
    /// The carving repeats [`Interp::take_piece`]'s rather than calling it:
    /// a second caller stops that helper being inlined into the general walk,
    /// and `bench/programs/parse.rex` measured +4.6% instructions for it.
    #[inline(never)]
    fn parse_var_words(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        id: correxxt_parse::SymbolId,
        trigger: &ParseTrigger,
    ) -> Result<(), Failure> {
        let name = code.symbols.name(id).as_bytes();
        if !matches!(crate::run::shape_of(name), crate::run::NameShape::Simple) {
            return self.exec_parse_general(code, parse, None);
        }
        let indent = self.activity.clause_state.current_value_indent;
        let (value, novalue) = self.read(code, id);
        self.novalue_check(novalue, value)?;
        self.roots.activity_mut().push_temp(value);
        let converted = self.required_string_value(value)?;
        let (source, origin) = self.source_text(converted, parse);
        let mut cursor = Cursor::new(source.len());
        cursor.origin = origin;
        cursor.move_to_end();
        let last = trigger.targets.len().saturating_sub(1);
        for (index, target) in trigger.targets.iter().enumerate() {
            let string = source.bytes(self);
            let piece = if index == last {
                cursor.remainder()
            } else {
                cursor.next_word(string)
            };
            // A `.` consumes its field and assigns nothing.
            let Some(target) = target else { continue };
            let value = if piece.start == 0 && piece.end == string.len() {
                match source {
                    SourceText::Text { value, .. } => value,
                    _ => cursor
                        .origin
                        .unwrap_or_else(|| self.piece_value(&source, piece)),
                }
            } else {
                self.piece_value(&source, piece)
            };
            self.roots.activity_mut().push_temp(value);
            let bound = code
                .body
                .expr(*target)
                .variable()
                .and_then(|id| code.slot_for(id).map(|slot| (id, slot)));
            match bound {
                Some((id, slot)) => self.assign_bound_variable(code, id, slot, value, None, indent),
                None => {
                    self.assign_expr_target(code, code.body.expr(*target), value, indent, None)?
                }
            }
        }
        self.give_source(source);
        Ok(())
    }

    /// [`Interp::parse_var_words`]'s value for a piece that has no object to
    /// share: inline when it fits the handle, else a fresh text.
    fn piece_value(&mut self, source: &SourceText, piece: std::ops::Range<usize>) -> ObjRef {
        let bytes = &source.bytes(self)[piece.start..piece.end];
        if let Some(inline) = ObjRef::inline_text(bytes) {
            return inline;
        }
        let value = self.text_bytes(Bytes::from_slice(bytes));
        self.charge_text(piece.len());
        value
    }

    /// Steps to the next parse string, applying `UPPER`/`LOWER` and tracing
    /// the result.
    fn next_template(
        &mut self,
        strings: &mut ParseStrings,
        parse: &Parse,
        indent: usize,
    ) -> Result<(SourceText, Cursor), Failure> {
        let (mut source, origin) = match strings {
            // A template past the single string parses the null string, and
            // an empty `Vec` is that with nothing taken from the pool -- one
            // of zero capacity is what `give_parse_buffer` declines to park
            // anyway.
            ParseStrings::One(source) => source
                .take()
                .unwrap_or((SourceText::Owned(Vec::new()), None)),
            ParseStrings::Arg(index) => {
                let at = *index;
                *index += 1;
                self.argument_text(at, parse)?
            }
        };
        // A borrowed string is one the fold leaves unchanged;
        // `Interp::source_text` is where that is decided.
        if let SourceText::Owned(buffer) = &mut source {
            fold(parse, buffer);
        }
        let mut cursor = Cursor::new(source.len());
        cursor.origin = origin;
        if self.traced_mode().results {
            let whole = self.copied_piece(&source, 0..cursor.length);
            self.trace_result(indent, &whole);
            self.give_parse_buffer(whole);
            // A refused source line stops the clause before any target is
            // assigned.
            self.raise_refused_trace()?;
        }
        Ok((source, cursor))
    }

    /// The strings this `PARSE` will consume, in template order, and the
    /// source's own `>K>` line.
    fn parse_strings(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        indent: usize,
        evaluated: Option<ObjRef>,
    ) -> Result<ParseStrings, Failure> {
        // Which of the two the source produces is what decides whether the
        // required-string protocol runs at all: a source that builds its own
        // bytes never had an object to convert.
        enum Subject {
            Bytes(Vec<u8>),
            Value(ObjRef),
        }
        let (keyword, value) = match &parse.source {
            // `PARSE VALUE WITH template`, with no expression at all, is
            // legal and parses the null string.
            ParseSource::Value(None) => {
                self.trace_literal(indent, b"");
                ("VALUE", Subject::Bytes(Vec::new()))
            }
            // Held by the register the compiled stream evaluated it into, for
            // the whole clause. The stream evaluates every `PARSE VALUE`'s
            // expression before the clause reaches this engine.
            ParseSource::Value(Some(_)) => match evaluated {
                Some(value) => ("VALUE", Subject::Value(value)),
                None => return Err(Loud::op_not_driven("a PARSE VALUE with no value").into()),
            },
            // An ordinary variable read, with everything that implies: `>C>`
            // and `>V>` for a compound, and `NOVALUE` for an unset name --
            // measured, `signal on novalue` traps on `parse var zzunset t`.
            ParseSource::Var(id) => {
                let value = match evaluated {
                    // Rooted by the walk that read it.
                    Some(value) => value,
                    None => {
                        let value = self.read_parse_var(code, *id, indent)?;
                        self.roots.activity_mut().push_temp(value);
                        value
                    }
                };
                ("VAR", Subject::Value(value))
            }
            // No `>K>` line of any kind, and the one source with more than one
            // string (the `ARG` source, which is the only one that does not
            // trace a keyword result).
            ParseSource::Arg => return Ok(ParseStrings::Arg(0)),
            ParseSource::LineIn
            | ParseSource::Pull
            | ParseSource::Source
            | ParseSource::Version => {
                let (keyword, line) = self.source_line(&parse.source)?;
                (keyword, Subject::Bytes(line))
            }
        };
        let value = match value {
            Subject::Bytes(bytes) => {
                self.trace_parse_keyword(indent, keyword, &bytes)?;
                (SourceText::Owned(bytes), None)
            }
            // **`>K>` names the object and the template walks the conversion.**
            // `value` is traced and the same object is handed to the target,
            // which asks for its string. With `trace r` over `parse value .K
            // with a b` with a class-side `makeString` returning `'p q'`: `>K>
            // "VALUE" => "The K class"` and then `>>> "p q"`.
            Subject::Value(value) => {
                // The rendering exists for that line and for nothing else, so
                // it is taken under the line's own gate.
                if self.traced_mode().results {
                    let traced = self.traced_into_parse_buffer(value)?;
                    let result = self.trace_parse_keyword(indent, keyword, &traced);
                    self.give_parse_buffer(traced);
                    result?;
                }
                let converted = self.required_string_value(value)?;
                self.source_text(converted, parse)
            }
        };
        Ok(ParseStrings::One(Some(value)))
    }

    /// The parse string of a source read as a line or built by the
    /// interpreter, in a pool buffer, and the keyword its `>K>` line names;
    /// for any other source, the null string. The compiled walk and the
    /// template engine both take it from here.
    fn source_line(&mut self, source: &ParseSource) -> Result<(&'static str, Vec<u8>), Failure> {
        Ok(match source {
            // The second word is the *calling context* rather than the call
            // depth, and it is the running activation's rather than this
            // clause's: `crate::activation::CallType` carries the measured
            // table and is set where each activation is built.
            ParseSource::Source => {
                let mut source = self.take_parse_buffer();
                source.extend_from_slice(PLATFORM);
                source.push(b' ');
                source.extend_from_slice(self.activation().call_type.token());
                source.push(b' ');
                // The third word is the executable's own name, which is the
                // program's path for a program and the method's name for a
                // method compiled from source text: `parse source` inside a
                // `setMethod` body answers `LINUX METHOD MM`.
                let program = self.activation().program_id;
                source.extend_from_slice(self.program_display_name(program));
                ("SOURCE", source)
            }
            ParseSource::Version => {
                let mut version = self.take_parse_buffer();
                version.extend_from_slice(VERSION);
                ("VERSION", version)
            }
            // The two sources that read a line rather than evaluating a value.
            // The split between them is entirely in which reader is called --
            // `PULL` takes the queue's head when there is one, `LINEIN` never
            // consults the queue at all -- and `input.rs` owns that rule and
            // the measurements behind it.
            ParseSource::Pull => ("PULL", self.pull_line()?),
            ParseSource::LineIn => ("LINEIN", self.linein_line()?),
            ParseSource::Value(_) | ParseSource::Var(_) | ParseSource::Arg => ("", Vec::new()),
        })
    }

    /// Raises a refused VALUE line before converting the subject or assigning
    /// any of the template's targets.
    #[inline]
    fn trace_parse_keyword(
        &mut self,
        indent: usize,
        keyword: &str,
        value: &[u8],
    ) -> Result<(), Failure> {
        self.trace_keyword(indent, keyword, value);
        if !self.activity.pending_traps.is_empty()
            && keyword == "VALUE"
            && let Some(failure) = self.take_trace_failure()
        {
            return Err(failure);
        }
        Ok(())
    }

    /// `PARSE VAR`'s source: the variable read, in all three name shapes.
    fn read_parse_var(
        &mut self,
        code: &Code<'_>,
        id: correxxt_parse::SymbolId,
        indent: usize,
    ) -> Result<ObjRef, Failure> {
        // Borrowed: `SymbolTable::name` answers with the `Code`'s lifetime,
        // which is the program and not this `Interp`, so it survives the
        // `&mut self` calls below. The renderings beneath are taken only when
        // a line will print them -- `trace_variable` and
        // `trace_compound_name` both return at once unless intermediates are
        // on, and this function is on the `PARSE` path, which
        // `samples/rexxcps.rex` runs on every clause of its inner loop.
        let name = code.symbols.name(id).as_bytes();
        match crate::run::shape_of(name) {
            crate::run::NameShape::Simple => {
                let (value, novalue) = self.read(code, id);
                self.novalue_check(novalue, value)?;
                if self.tracing_intermediates() {
                    let text = self.to_text(value).to_vec();
                    self.trace_variable(indent, name, &text, value);
                }
                Ok(value)
            }
            // A bare stem read raises no `NOVALUE` (`Interp::read_stem`) and
            // announces no resolved name.
            crate::run::NameShape::Stem => {
                let value = self.read_stem(name);
                if self.tracing_intermediates() {
                    let text = self.to_text(value).to_vec();
                    self.trace_variable(indent, name, &text, value);
                }
                Ok(value)
            }
            crate::run::NameShape::Compound => {
                let (stem_name, stem_at) = code.stem(id);
                let mut key = self.take_key_buffer();
                if let Err(failure) = self.tail_key_into(code, id, &mut key) {
                    self.give_key_buffer(key);
                    return Err(failure);
                }
                if self.tracing_intermediates() {
                    let mut resolved = stem_name.to_vec();
                    resolved.extend_from_slice(&key);
                    self.trace_compound_name(indent, name, &resolved);
                }
                let (value, novalue) = self.stem_get_at(stem_name, stem_at, &key);
                self.give_key_buffer(key);
                self.novalue_check(novalue, value)?;
                if self.tracing_intermediates() {
                    let text = self.to_text(value).to_vec();
                    self.trace_variable(indent, name, &text, value);
                }
                Ok(value)
            }
        }
    }

    /// Carves the current section into this trigger's targets, from target
    /// `first` on: a blank delimited word each, and the whole remainder for
    /// the last one. Stops at a message-term target, whose parts the stream
    /// evaluates, and answers its index and its piece, which the stream
    /// assigns before the walk goes on from the target after it.
    ///
    /// `traced` is the setting taken for the whole trigger, after its
    /// pattern. A message-term target's parts and its setter run Rexx code,
    /// which can change the setting (`trace('r')` in an argument); the
    /// trigger's later targets keep the setting taken for it, and the change
    /// shows from the next trigger on.
    #[inline(always)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the trigger and the walk in hand, and where and how its targets are carved"
    )]
    fn assign_targets(
        &mut self,
        code: &Code<'_>,
        trigger: &ParseTrigger,
        source: &SourceText,
        cursor: &mut Cursor,
        indent: usize,
        first: usize,
        traced: TraceMode,
    ) -> Result<Option<(usize, ObjRef)>, Failure> {
        let last = trigger.targets.len().saturating_sub(1);
        let targets = trigger.targets.get(first..).unwrap_or(&[]);
        for (index, target) in (first..).zip(targets) {
            match target {
                Some(target) => {
                    // **The value is built inside this arm because the other
                    // arm has nothing to assign it to.** A `.` consumes its
                    // field and stores nowhere, so a value built ahead of the
                    // match is created, rooted and dropped unread.
                    let (piece, value) = self.take_piece(source, cursor, index == last);
                    self.roots.activity_mut().push_temp(value);
                    // **The slot the upfront pass already bound this target
                    // to.** No compiler resolves a `PARSE` target -- nothing
                    // promotes the instruction -- but `Plan::build` walks
                    // every instruction of the body and binds the names each
                    // one writes, `note_parse` included, so the answer exists
                    // here and used to be recomputed from the name on every
                    // firing. Measured on `samples/rexxcps.rex` before this
                    // changed: of the `slot_of` calls that program makes,
                    // 2,800,003 were `PARSE` targets and every one of them
                    // resolved to the slot `by_symbol` already held.
                    let target = code.body.expr(*target);
                    let bound = target
                        .variable()
                        .and_then(|id| code.slot_for(id).map(|slot| (id, slot)));
                    if bound.is_none() && matches!(target.kind(), ExprView::Message { .. }) {
                        return Ok(Some((index, value)));
                    }
                    // One copy of the piece for whichever of the two lines
                    // below will print it, taken only where one of them will
                    // -- the parse string itself may not be borrowed across
                    // the assignment, which is a `&mut self` call.
                    let shown = (traced.intermediates || traced.results)
                        .then(|| self.copied_piece(source, piece));
                    let rendered = if traced.intermediates {
                        shown.as_deref()
                    } else {
                        None
                    };
                    if let Some((id, slot)) = bound {
                        self.assign_bound_variable(code, id, slot, value, rendered, indent);
                    } else {
                        self.assign_expr_target(code, target, value, indent, None)?;
                    }
                    // The `TRACE R` half of the pair -- see this module's own
                    // `exec_parse` doc for why it is a choice of prefix and
                    // not a second, independent line.
                    if traced.results && !traced.intermediates {
                        let shown = shown
                            .as_deref()
                            .expect("a results line is one of the two the copy above is for");
                        self.trace_result(indent, shown);
                    }
                    if let Some(buffer) = shown {
                        self.give_parse_buffer(buffer);
                    }
                    // A refused line of this target, its `>=>` or its
                    // `>>>`, keeps this assignment and stops before the
                    // next target, as ooRexx does.
                    self.raise_refused_trace()?;
                }
                // The `.` placeholder consumes a field and assigns nothing,
                // and its own line is emitted **even when it consumed
                // nothing** -- measured, `parse value 'one two' with p . q`
                // traces `>.>   ""` between `>=> P` and `>=> Q`.
                None => {
                    let piece = if index == last {
                        cursor.remainder()
                    } else {
                        cursor.next_word(source.bytes(self))
                    };
                    if traced.intermediates {
                        let shown = self.copied_piece(source, piece);
                        self.trace_dummy(indent, &shown);
                        self.give_parse_buffer(shown);
                        self.raise_refused_trace()?;
                    }
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;

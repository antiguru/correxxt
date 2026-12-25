//! The word builtins: `DELWORD`, `SUBWORD`, `WORD`, `WORDINDEX`,
//! `WORDLENGTH`, `WORDPOS` and `WORDS`.
//! ```text
//! word/wordindex/wordlength at 1     aa   1  2
//! word/wordindex/wordlength at 3     cc   8  2
//! word/wordindex/wordlength at 4     ''   0  0        one past the last
//! word/wordindex/wordlength at 999999 ''  0  0
//! word/wordindex/wordlength at 0                      40.14, rc 216
//! word/wordindex/wordlength at -1                     40.14, rc 216
//! ```
//! ```rexx
//! numeric digits 12
//! n = words('a b c d e f g h i j')   -- created here, renders as 10
//! numeric digits 1
//! say n                              -- still 10: the pair is captured
//! say n + 0                          -- 1E+1: a new value, new pair
//! ```

use correxxt_cast::CastFrom;
use std::ops::Range;

use correxxt_core::ObjRef;

use super::{Args, arg, length_of, position_of, required_render, whole_number};
use crate::Interp;
use crate::error::Failure;

/// Whether `byte` separates words: blank or horizontal tab, and no other byte
/// -- see the module doc for the 256-byte measurement.
fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// A scan over the words of a byte string.
struct Words<'a> {
    text: &'a [u8],
    /// Where the next scan starts. A pointer and a remaining length would carry
    /// the same state; one index says the same thing, since the remaining
    /// length is always `text.len() - next`.
    next: usize,
    /// The word [`step`](Self::step) last found, as a byte range of `text`.
    word: Range<usize>,
}

impl<'a> Words<'a> {
    fn new(text: &'a [u8]) -> Self {
        Words {
            text,
            next: 0,
            word: 0..0,
        }
    }

    /// Advances to the next word, answering whether there was one.
    fn step(&mut self) -> bool {
        self.skip_blanks();
        if self.next == self.text.len() {
            return false;
        }
        let start = self.next;
        while self.next < self.text.len() && !is_blank(self.text[self.next]) {
            self.next += 1;
        }
        self.word = start..self.next;
        true
    }

    /// Steps `count` times, answering whether every step found a word.
    fn skip(&mut self, count: usize) -> bool {
        (0..count).all(|_| self.step())
    }

    /// Advances past the blanks between the current word and the next.
    fn skip_blanks(&mut self) {
        while self.next < self.text.len() && is_blank(self.text[self.next]) {
            self.next += 1;
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Words visited by the slice iterator, including skipped words.
    static WORD_SLICES_VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Every word of `text`, in order, scanning only as far as the consumer asks.
pub(crate) fn word_slice_iter(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut scan = Words::new(text);
    std::iter::from_fn(move || {
        scan.step().then(|| {
            #[cfg(test)]
            WORD_SLICES_VISITED.with(|count| count.set(count.get() + 1));
            &text[scan.word.clone()]
        })
    })
}

/// Every word of `text`, in order.
pub(crate) fn word_slices(text: &[u8]) -> Vec<&[u8]> {
    word_slice_iter(text).collect()
}

/// `WORDS`'s body: how many words `text` holds.
pub(crate) fn word_count(text: &[u8]) -> usize {
    let mut scan = Words::new(text);
    let mut count = 0usize;
    while scan.step() {
        count += 1;
    }
    count
}

/// `WORD`, `WORDINDEX` and `WORDLENGTH`'s body: where the `position`th
/// (1-based) word of `text` lies, or `None` past the last.
pub(crate) fn word_range(text: &[u8], position: usize) -> Option<Range<usize>> {
    if position == 0 {
        return Some(0..0);
    }
    let start = nth_word_start(text, position)?;
    Some(start..first_blank_from(text, start))
}

/// One in the lowest bit of every byte lane of a `u64`.
const LANES: u64 = u64::from_le_bytes([1; 8]);
/// The high bit of every byte lane.
const HIGH: u64 = LANES << 7;

/// Eight bytes of `text` from `at`, as a little-endian word, with the lanes
/// past the end of `text` read as blanks -- which neither start a word nor
/// end one early, since nothing follows them.
#[inline(always)]
fn chunk_at(text: &[u8], at: usize) -> u64 {
    match text.get(at..at + 8) {
        Some(eight) => u64::from_le_bytes(eight.try_into().expect("eight bytes")),
        None => {
            let mut padded = [b' '; 8];
            let rest = &text[at..];
            padded[..rest.len()].copy_from_slice(rest);
            u64::from_le_bytes(padded)
        }
    }
}

/// The high bit of each lane of `chunk` that holds `byte`, exactly: the
/// carry-free form, so no lane's answer leaks into the next.
#[inline(always)]
fn lanes_equal(chunk: u64, byte: u8) -> u64 {
    let x = chunk ^ (LANES * u64::from(byte));
    !(((x & !HIGH).wrapping_add(!HIGH)) | x | !HIGH)
}

/// The high bit of each lane of `chunk` that [`is_blank`] answers true for.
#[inline(always)]
fn blank_lanes(chunk: u64) -> u64 {
    lanes_equal(chunk, b' ') | lanes_equal(chunk, b'\t')
}

/// How many lanes have their high bit set in `lanes`, which has no other bit
/// set. A multiply rather than `count_ones`, which is a library loop on the
/// baseline target.
#[inline(always)]
fn count_lanes(lanes: u64) -> usize {
    usize::try_from((lanes >> 7).wrapping_mul(LANES) >> 56).expect("at most eight lanes")
}

#[cfg(test)]
thread_local! {
    /// Eight-byte chunks visited while seeking a word start.
    static WORD_START_CHUNKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where the `n`th (1-based, `n >= 1`) word of `text` starts, or `None`
/// when it has fewer words. Eight bytes at a time: a word starts at a
/// non-blank byte whose predecessor is blank, the byte before the text
/// counting as blank, so the starts in a chunk are its non-blank lanes
/// masked by its blank lanes shifted up one lane.
fn nth_word_start(text: &[u8], n: usize) -> Option<usize> {
    debug_assert!(n >= 1, "words are counted from 1");
    let mut remaining = n;
    // The high bit of the lowest lane: the byte before this chunk was blank.
    let mut blank_before = 0x80u64;
    let mut at = 0;
    while at < text.len() {
        #[cfg(test)]
        WORD_START_CHUNKS.with(|count| count.set(count.get() + 1));
        let blanks = blank_lanes(chunk_at(text, at));
        let starts = !blanks & HIGH & ((blanks << 8) | blank_before);
        let found = count_lanes(starts);
        if found >= remaining {
            let mut starts = starts;
            for _ in 1..remaining {
                starts &= starts - 1;
            }
            return Some(at + usize::cast_from(starts.trailing_zeros() / 8));
        }
        remaining -= found;
        blank_before = blanks >> 56;
        at += 8;
    }
    None
}

/// The offset of the first blank of `text` at or after `from`, or its length
/// when there is none.
fn first_blank_from(text: &[u8], from: usize) -> usize {
    let mut at = from;
    while at < text.len() {
        let blanks = blank_lanes(chunk_at(text, at));
        if blanks != 0 {
            return (at + usize::cast_from(blanks.trailing_zeros() / 8)).min(text.len());
        }
        at += 8;
    }
    text.len()
}

/// `SUBWORD`'s answer (`bif.subword.*`) as a range of `text`, for `count` words from the word
/// `position`, which is at least 1. Shared with the methods.
pub(crate) fn subword_range(text: &[u8], position: usize, count: Option<usize>) -> Range<usize> {
    let Some(start) = nth_word_start(text, position) else {
        return 0..0;
    };
    let selected = &text[start..];
    let length = match count {
        // bif.subword.length.zero
        Some(0) => return 0..0,
        Some(count) => word_range(selected, count).map(|last| last.end),
        None => None,
    };
    // The last word of `text` ends where only blanks follow.
    let length = length.or_else(|| {
        let last = selected.iter().rposition(|byte| !is_blank(*byte))?;
        Some(last + 1)
    });
    start..start + length.unwrap_or(0)
}

/// Takes `count` words from the word `position`, which is at least 1, out of `bytes`
/// (`bif.delword.*`). Shared with the methods.
pub(crate) fn delword_bytes(bytes: &mut Vec<u8>, position: usize, count: Option<usize>) {
    if let Some(span) = delword_span(bytes, position, count) {
        bytes.drain(span);
    }
}

/// The bytes [`delword_bytes`] removes, or `None` where it removes none.
pub(crate) fn delword_span(
    bytes: &[u8],
    position: usize,
    count: Option<usize>,
) -> Option<std::ops::Range<usize>> {
    let start = nth_word_start(bytes, position)?;
    let end = match count {
        // bif.delword.length.zero
        Some(0) => return None,
        Some(count) => {
            let mut scan = Words::new(&bytes[start..]);
            scan.skip(count);
            // The blanks after the last word go with it.
            scan.skip_blanks();
            start + scan.next
        }
        None => bytes.len(),
    };
    Some(start..end)
}

/// `WORDPOS`'s body: which word of `string`, counting from the `start`th
/// (1-based), begins a run matching `phrase`'s words, or 0.
pub(crate) fn wordpos_bytes(phrase: &[u8], string: &[u8], start: usize) -> usize {
    wordpos_with(phrase, string, start, <[u8]>::eq)
}

/// [`wordpos_bytes`] with ASCII case folded away.
pub(crate) fn caseless_wordpos_bytes(phrase: &[u8], string: &[u8], start: usize) -> usize {
    wordpos_with(phrase, string, start, crate::builtin::string::caseless_eq)
}

/// The word search both spellings run, `matches` the only difference. The
/// failure table records the longest proper prefix that is also a suffix of
/// each prefix of the phrase (Knuth–Morris–Pratt). A mismatch resumes at that
/// prefix, without restarting the input scan.
fn wordpos_with(
    phrase: &[u8],
    string: &[u8],
    start: usize,
    matches: impl Fn(&[u8], &[u8]) -> bool,
) -> usize {
    let needle = word_slices(phrase);
    if needle.is_empty() {
        return 0;
    }
    let mut haystack = word_slice_iter(string).enumerate().skip(start - 1);
    if needle.len() == 1 {
        return haystack
            .find(|(_, word)| matches(word, needle[0]))
            .map_or(0, |(at, _)| at + 1);
    }

    let mut prefix = Vec::with_capacity(needle.len());
    prefix.push(0);
    let mut matched = 0;
    for word in &needle[1..] {
        matched = advance_prefix(&needle, &prefix, matched, word, &matches);
        prefix.push(matched);
    }
    let mut matched = 0;
    for (at, word) in haystack {
        matched = advance_prefix(&needle, &prefix, matched, word, &matches);
        if matched == needle.len() {
            return at + 2 - matched;
        }
    }
    0
}

/// Extends a matched prefix by one word, falling back through shorter
/// matching suffixes until the word matches or no prefix remains. Each
/// fallback reduces `matched`; only one successful comparison per input
/// word can increase it. Both building the table and searching therefore
/// take linear numbers of word comparisons.
fn advance_prefix(
    needle: &[&[u8]],
    prefix: &[usize],
    mut matched: usize,
    word: &[u8],
    matches: &impl Fn(&[u8], &[u8]) -> bool,
) -> usize {
    loop {
        if matches(word, needle[matched]) {
            return matched + 1;
        }
        if matched == 0 {
            return 0;
        }
        matched = prefix[matched - 1];
    }
}

/// `WORDS(string)`: how many blank-delimited words the argument holds.
pub(crate) fn words(interp: &mut Interp, _name: &[u8], args: Args<'_>) -> Result<ObjRef, Failure> {
    let count = {
        let string = required_render(interp, args, 1);
        word_count(string.text(interp))
    };
    Ok(interp.counted(count))
}

/// The word-position argument at `position`, converted but **not yet
/// range-checked**.
fn converted_position(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    position: usize,
) -> Result<i64, Failure> {
    Ok(whole_number(interp, name, args, position)?
        .expect("check_arity admitted this required argument"))
}

/// `WORD(string, n)`: the `n`th word, or the null string if there is no such
/// word.
pub(crate) fn word(interp: &mut Interp, name: &[u8], args: Args<'_>) -> Result<ObjRef, Failure> {
    let position = position_of(name, 2, converted_position(interp, name, args, 2)?)?;
    let value = arg(args, 1).expect("check_arity admitted the string");
    let string = required_render(interp, args, 1);
    let bytes = string.text(interp);
    // **The same string asked about again is answered from its word table**
    // ([`WordIndex`]), which is built the second time running it is asked
    // about. Texts too large for that table retain the last word boundary.
    let (found, step) = match interp.word_index.lookup(value, position) {
        Some(found) => (found, None),
        None => {
            let found = interp.word_index.scan(value, bytes, position);
            let table = interp.word_index.wants(value).then(|| word_table(bytes));
            (found, Some(table))
        }
    };
    // A word short enough for the handle is answered from the one borrow of
    // the string; only a longer one reads it again past the buffer loan.
    let inline = ObjRef::inline_text(&bytes[found.clone()]);
    match step {
        Some(Some(table)) => {
            let text = matches!(
                interp.heap.get(value).map(|object| &object.body),
                Some(correxxt_core::Body::Text { .. })
            );
            interp.word_index.tabled(
                value,
                table.filter(|_| text),
                text.then(|| (position, found.clone())),
            );
        }
        Some(None) => interp.word_index.note(value, position, found.clone()),
        None => {}
    }
    if let Some(inline) = inline {
        return Ok(inline);
    }
    let mut out = interp.take_result_buffer();
    out.extend_from_slice(&string.text(interp)[found]);
    Ok(interp.text_built(out))
}

/// The most words [`WordIndex`] tables for one string; a string with more is
/// represented by a constant-size cursor instead.
const WORD_TABLE_LIMIT: usize = 4096;

/// Every word of `text` as a byte range, or `None` past
/// [`WORD_TABLE_LIMIT`] words.
fn word_table(text: &[u8]) -> Option<Vec<(u32, u32)>> {
    let mut scan = Words::new(text);
    let mut table = Vec::new();
    while scan.step() {
        if table.len() == WORD_TABLE_LIMIT {
            return None;
        }
        let (Ok(start), Ok(end)) = (u32::try_from(scan.word.start), u32::try_from(scan.word.end))
        else {
            return None;
        };
        table.push((start, end));
    }
    Some(table)
}

/// The word boundaries of one string `WORD` keeps being asked about:
/// `word(list, k)` over a list held in a variable, for each `k`, scans the
/// list from its start on every call without one.
///
/// **Keyed by the object**, which is a sound key only because a text body's
/// bytes never change once it is built -- `Interp::concat_onto` grows only a
/// string its chain's register alone holds, which no call can be passed --
/// and because the whole index is dropped at every collection, before any
/// slot it could name is handed out again. **Built on the second call in a
/// row about the same string**, so that a program asking once about each of
/// many strings never pays for a table it will not read.
#[derive(Debug)]
pub(crate) struct WordIndex {
    /// The string the last call asked about, or `NIL`.
    string: ObjRef,
    table: WordTable,
}

#[derive(Debug)]
enum WordTable {
    /// Not built yet: the string has been asked about once.
    Unbuilt,
    /// Every word of the string.
    Built(Vec<(u32, u32)>),
    /// An immutable text too large for the full table. Its last queried word,
    /// with an empty range meaning the position lies past the end.
    Cursor {
        position: usize,
        range: Range<usize>,
    },
    /// Never to be built: not a text body.
    Declined,
}

impl Default for WordIndex {
    fn default() -> Self {
        WordIndex {
            string: ObjRef::NIL,
            table: WordTable::Unbuilt,
        }
    }
}

impl WordIndex {
    /// The `position`th (1-based) word of `string` from its table, where it
    /// has one.
    fn lookup(&self, string: ObjRef, position: usize) -> Option<Range<usize>> {
        if string != self.string {
            return None;
        }
        let WordTable::Built(table) = &self.table else {
            return None;
        };
        Some(match position.checked_sub(1).and_then(|at| table.get(at)) {
            Some(&(start, end)) => usize::cast_from(start)..usize::cast_from(end),
            None => 0..0,
        })
    }

    /// Whether a table should be built for `string`: it is the string the
    /// call before asked about, and nothing has been decided for it yet.
    fn wants(&self, string: ObjRef) -> bool {
        string == self.string && string != ObjRef::NIL && matches!(self.table, WordTable::Unbuilt)
    }

    /// Scans a word when the full table cannot answer it. In increasing
    /// position order the cursor sees only the new suffix of the immutable
    /// string. A backward jump starts again at the beginning.
    fn scan(&self, string: ObjRef, bytes: &[u8], position: usize) -> Range<usize> {
        if string == self.string
            && let WordTable::Cursor {
                position: previous,
                range,
            } = &self.table
            && position >= *previous
        {
            if position == *previous || range.is_empty() {
                return range.clone();
            }
            let offset = range.end;
            return word_range(&bytes[offset..], position - previous)
                .map_or(0..0, |range| offset + range.start..offset + range.end);
        }
        word_range(bytes, position).unwrap_or(0..0)
    }

    /// The table built for `string`, or the cursor for an immutable text
    /// whose table exceeded the bound. A non-text object can cache neither.
    fn tabled(
        &mut self,
        string: ObjRef,
        table: Option<Vec<(u32, u32)>>,
        cursor: Option<(usize, Range<usize>)>,
    ) {
        self.string = string;
        self.table = match (table, cursor) {
            (Some(table), _) => WordTable::Built(table),
            (None, Some((position, range))) => WordTable::Cursor { position, range },
            (None, None) => WordTable::Declined,
        };
    }

    /// Notes a call about `string` that built nothing.
    fn note(&mut self, string: ObjRef, position: usize, range: Range<usize>) {
        if string != self.string {
            self.string = string;
            self.table = WordTable::Unbuilt;
        } else if matches!(self.table, WordTable::Cursor { .. }) {
            self.table = WordTable::Cursor { position, range };
        }
    }

    /// Forgets everything, at a collection.
    pub(crate) fn clear(&mut self) {
        *self = WordIndex::default();
    }
}

/// `WORDINDEX(string, n)`: the 1-based byte offset the `n`th word starts at,
/// or 0.
pub(crate) fn word_index(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let position = position_of(name, 2, converted_position(interp, name, args, 2)?)?;
    let string = required_render(interp, args, 1);

    let index = word_range(string.text(interp), position).map_or(0, |word| word.start + 1);
    Ok(interp.counted(index))
}

/// `WORDLENGTH(string, n)`: how many bytes the `n`th word is, or 0.
pub(crate) fn word_length(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let position = position_of(name, 2, converted_position(interp, name, args, 2)?)?;
    let string = required_render(interp, args, 1);

    let length = word_range(string.text(interp), position).map_or(0, |word| word.len());
    Ok(interp.counted(length))
}

/// `SUBWORD(string, n [,length])`: `length` words from the `n`th, as a slice
/// of the argument.
pub(crate) fn subword(interp: &mut Interp, name: &[u8], args: Args<'_>) -> Result<ObjRef, Failure> {
    let n = converted_position(interp, name, args, 2)?;
    let requested = whole_number(interp, name, args, 3)?;
    let position = position_of(name, 2, n)?;
    let count = requested
        .map(|value| length_of(name, 3, value))
        .transpose()?;

    let string = required_render(interp, args, 1);
    let string = string.text(interp);
    let found = subword_range(string, position, count);
    let out = super::string::unchanged(interp, &string[found])?;
    Ok(interp.text_built(out))
}

/// `DELWORD(string, n [,length])`: the argument with `length` words from the
/// `n`th removed.
pub(crate) fn delword(interp: &mut Interp, name: &[u8], args: Args<'_>) -> Result<ObjRef, Failure> {
    let string = required_render(interp, args, 1);
    let n = converted_position(interp, name, args, 2)?;
    let requested = whole_number(interp, name, args, 3)?;
    let position = position_of(name, 2, n)?;
    let count = requested
        .map(|value| length_of(name, 3, value))
        .transpose()?;

    let text = string.text(interp);
    let out = match delword_span(text, position, count) {
        // Nothing deleted is the argument itself, with no copy of it to make
        // room for.
        None => match super::string::whole_argument(interp, args, 1) {
            Some(whole) => return Ok(whole),
            None => super::string::unchanged(interp, text)?,
        },
        Some(span) => {
            let mut out = super::buffer(interp, text.len() - span.len())?;
            out.extend_from_slice(&text[..span.start]);
            out.extend_from_slice(&text[span.end..]);
            out
        }
    };
    Ok(interp.text_built(out))
}

/// `WORDPOS(phrase, string [,start])`: which word of `string` begins a run
/// matching `phrase`'s words, or 0.
pub(crate) fn word_pos(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let start = match whole_number(interp, name, args, 3)? {
        Some(value) => position_of(name, 3, value)?,
        None => 1,
    };

    let found = {
        let phrase = required_render(interp, args, 1);
        let string = required_render(interp, args, 2);
        wordpos_bytes(phrase.text(interp), string.text(interp), start)
    };
    Ok(interp.counted(found))
}

#[cfg(test)]
mod run_tests;

#[cfg(test)]
mod tests {
    use super::super::dispatch;

    /// Near matches at every candidate start must not multiply the number of
    /// comparisons by the length of the phrase.
    #[test]
    fn wordpos_repeated_prefix_has_linear_comparison_work() {
        for (n, m) in [(4096, 128), (8192, 256)] {
            let haystack = b"a ".repeat(n);
            let mut needle = b"a ".repeat(m - 1);
            needle.push(b'b');
            for caseless in [false, true] {
                if caseless {
                    needle.make_ascii_uppercase();
                }
                let compared = std::cell::Cell::new(0);
                let found = super::wordpos_with(&needle, &haystack, 1, |a, b| {
                    compared.set(compared.get() + 1);
                    if caseless {
                        a.eq_ignore_ascii_case(b)
                    } else {
                        a == b
                    }
                });
                assert_eq!(found, 0);
                assert!(
                    compared.get() <= 2 * (n + m),
                    "{} word comparisons for {n} input and {m} needle words",
                    compared.get()
                );
            }
        }
    }

    /// Exhaustively compare small overlapping word sequences with the direct
    /// candidate search, using nonuniform separators and non-ASCII bytes.
    #[test]
    fn wordpos_prefix_table_agrees_with_direct_search() {
        let tokens: [&[u8]; 5] = [b"a", b"A", b"b", b"ab", b"\x80\x00"];
        let mut texts = vec![Vec::new(), b"  \t ".to_vec()];
        let mut level = vec![Vec::new()];
        for _ in 0..4 {
            level = level
                .iter()
                .flat_map(|prefix| {
                    tokens.iter().map(move |token| {
                        let mut text = prefix.clone();
                        text.extend_from_slice(b" \t ");
                        text.extend_from_slice(token);
                        text
                    })
                })
                .collect();
            texts.extend(level.iter().cloned());
        }
        for phrase in &texts {
            let needle = super::word_slices(phrase);
            for subject in &texts {
                let haystack = super::word_slices(subject);
                for start in 1..=haystack.len() + 1 {
                    for caseless in [false, true] {
                        let matches = |a: &[u8], b: &[u8]| {
                            if caseless {
                                a.eq_ignore_ascii_case(b)
                            } else {
                                a == b
                            }
                        };
                        let expected = if needle.is_empty() {
                            0
                        } else {
                            haystack
                                .windows(needle.len())
                                .enumerate()
                                .skip(start - 1)
                                .find(|(_, candidate)| {
                                    candidate.iter().zip(&needle).all(|(a, b)| matches(a, b))
                                })
                                .map_or(0, |(at, _)| at + 1)
                        };
                        assert_eq!(
                            super::wordpos_with(phrase, subject, start, matches),
                            expected,
                            "{phrase:?} in {subject:?} from {start}, caseless={caseless}"
                        );
                    }
                }
            }
        }
    }

    /// Building the prefix table must also fall back through overlapping prefixes.
    #[test]
    fn wordpos_prefix_table_preserves_a_shorter_prefix_on_mismatch() {
        let subject = b"a a b a a a b a a a a";
        assert_eq!(super::wordpos_bytes(b"a a b a a a a", subject, 1), 5);
        assert_eq!(
            super::caseless_wordpos_bytes(b"A a B A a A a", subject, 1),
            5
        );
    }

    /// Exercise both public entry points: taking a bounded word prefix
    /// needs neither a traversal nor a temporary slice for every remaining
    /// word, even when the requested position is not 1 or count is zero.
    #[test]
    fn subwords_visits_only_the_requested_prefix() {
        for n in [4096, 8192] {
            let source = format!(
                "s = 'first second third ' || copies('rest ', {n})\n\
                 b = .mutablebuffer~new(s)\n\
                 say s~subWords(1, 1)~at(1)\n\
                 a = b~subWords(2, 2)\n\
                 say a~items a~at(1) a~at(2)\n\
                 say s~subWords(3, 0)~items b~subWords(3, 0)~items\n"
            );
            let (output, visited) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    let outcome = crate::execute_on(
                        b"/word-slices.rex",
                        source.into_bytes(),
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
                    assert!(outcome.stderr.is_empty());
                    (
                        outcome.stdout,
                        super::WORD_SLICES_VISITED.with(std::cell::Cell::get),
                    )
                })
                .expect("interpreter thread")
                .join()
                .expect("the run did not panic");
            assert_eq!(output, b"first\n2 second third\n0 0\n");
            assert_eq!(visited, 4, "word slices visited for {n} trailing words");
        }
    }

    /// The cursor is valid only for the same immutable text. It handles
    /// repeated, forward, backward and past-end queries, is forgotten by
    /// clear, and never stores offsets for a non-text argument.
    #[test]
    fn a_word_cursor_matches_a_fresh_scan_and_resets() {
        let text = b"\t a bc \x80\x00 ddddddddddd ".repeat(super::WORD_TABLE_LIMIT);
        let key = correxxt_core::ObjRef::small_int(7).expect("small");
        let other = correxxt_core::ObjRef::small_int(8).expect("small");
        let mut index = super::WordIndex::default();
        let table = super::word_table(&text);
        assert!(table.is_none());
        index.tabled(key, table, Some((1, super::word_range(&text, 1).unwrap())));
        for position in [2, 2, 5, 4097, 20_000, 20_001, 4099, 4098, 1] {
            let expected = super::word_range(&text, position).unwrap_or(0..0);
            let found = index.scan(key, &text, position);
            assert_eq!(found, expected, "at word {position}");
            index.note(key, position, found);
        }
        // Switching identity, including reuse after a collection, must
        // never keep the old word's offsets.
        assert_eq!(index.scan(other, b"new string", 2), 4..10);
        index.note(other, 2, 4..10);
        assert!(index.wants(other));
        index.tabled(key, None, Some((2, 3..6)));
        index.clear();
        assert_eq!(index.scan(key, b"new string", 2), 4..10);
        index.tabled(key, None, None);
        index.note(key, 2, 4..10);
        assert_eq!(index.scan(key, b"changed now", 2), 8..11);
    }

    /// Crossing the full-table limit must not turn a forward traversal
    /// quadratic; count the chunks the actual WORD builtin examines.
    #[test]
    fn word_cursor_bounds_sequential_large_text_work() {
        for n in [super::WORD_TABLE_LIMIT + 1, 2 * super::WORD_TABLE_LIMIT] {
            let source = format!(
                "s = copies('a ', {n})\n\
                 total = 0\n\
                 do i = 1 to {n}; total += word(s, i) == 'a'; end\n\
                 say total\n"
            );
            let (output, chunks) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    let outcome = crate::execute_on(
                        b"/word-cursor.rex",
                        source.into_bytes(),
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
                    assert!(outcome.stderr.is_empty());
                    (
                        outcome.stdout,
                        super::WORD_START_CHUNKS.with(std::cell::Cell::get),
                    )
                })
                .expect("interpreter thread")
                .join()
                .expect("the run did not panic");
            assert_eq!(output, format!("{n}\n").as_bytes());
            assert!(chunks <= 4 * n, "{chunks} chunks for {n} words");
        }
    }

    /// The table answers what the scan answers, at every position and past
    /// the last word, and a string with too many words gets none.
    #[test]
    fn a_word_table_answers_what_the_scan_does() {
        let text = b" ab\tc  def ghij ";
        let table = super::word_table(text).expect("few words");
        let mut index = super::WordIndex::default();
        let key = correxxt_core::ObjRef::small_int(7).expect("small");
        index.tabled(key, Some(table), None);
        for position in 1..8 {
            assert_eq!(
                index.lookup(key, position),
                Some(super::word_range(text, position).unwrap_or(0..0)),
                "word {position}"
            );
        }
        assert_eq!(index.lookup(correxxt_core::ObjRef::NIL, 1), None);
        let many: Vec<u8> = b"w ".repeat(super::WORD_TABLE_LIMIT + 1);
        assert!(super::word_table(&many).is_none());
        assert!(super::word_table(&many[..2 * super::WORD_TABLE_LIMIT]).is_some());
    }

    /// The chunked scan against the byte-at-a-time one, over strings that put
    /// word boundaries at every lane and across chunk edges.
    #[test]
    fn the_chunked_word_scan_agrees_with_the_byte_scan() {
        let pieces: [&[u8]; 6] = [b"a", b"bc", b"defghijkl", b" ", b"\t", b"  \t "];
        let mut texts: Vec<Vec<u8>> = vec![Vec::new()];
        for _ in 0..4 {
            let mut next = Vec::new();
            for text in &texts {
                for piece in pieces {
                    let mut grown = text.clone();
                    grown.extend_from_slice(piece);
                    next.push(grown);
                }
            }
            texts.extend(next);
            texts.sort();
            texts.dedup();
        }
        texts.push(b"x\x0b\xa0\x00 y \xff\xdf\x89".to_vec());
        for text in &texts {
            for position in 1..12 {
                let mut scan = super::Words::new(text);
                let expected = scan.skip(position).then(|| scan.word.clone());
                assert_eq!(
                    super::word_range(text, position),
                    expected,
                    "word {position} of {text:?}"
                );
            }
        }
    }
    use crate::error::Failure;
    use crate::{Interp, error::Raised};

    /// Runs `name` over `arguments`, each `None` standing for an omitted
    /// interior position, and answers the result's own bytes.
    fn call(name: &[u8], arguments: &[Option<&[u8]>]) -> Result<Vec<u8>, Failure> {
        let mut interp = Interp::new();
        let args: Vec<_> = arguments
            .iter()
            .map(|argument| argument.map(|bytes| interp.text(bytes)))
            .collect();
        let result = dispatch(&mut interp, name, &args).expect("a builtin name")?;
        Ok(interp.to_text(result).into_owned())
    }

    /// [`call`], for the cases whose answer is the bytes and nothing else.
    fn answer(name: &[u8], arguments: &[&[u8]]) -> Vec<u8> {
        let arguments: Vec<_> = arguments.iter().map(|bytes| Some(*bytes)).collect();
        call(name, &arguments).expect("this call succeeds")
    }

    /// The `(major, sub)` and substitutions of the condition `name` raises.
    fn raised(name: &[u8], arguments: &[Option<&[u8]>]) -> (u16, u16, Vec<Vec<u8>>) {
        let failure = call(name, arguments).expect_err("this call raises");
        let Failure::Raised(raised) = failure else {
            panic!("expected Raised, got {failure:?}");
        };
        (raised.number, raised.sub, raised.additional)
    }

    /// Blank and horizontal tab separate words; no other byte does.
    #[test]
    fn only_blank_and_tab_separate_words() {
        for byte in 0..=u8::MAX {
            let subject = [b'a', byte, b'b'];
            let separates = byte == b' ' || byte == b'\t';
            assert_eq!(
                answer(b"WORDS", &[&subject]),
                if separates { b"2" } else { b"1" },
                "byte {byte:#04x} is on the wrong side of the word boundary"
            );
        }
        // The three that make the rule narrower than any of its neighbours,
        // spelled out so a reader sees them without running the loop.
        assert_eq!(answer(b"WORDS", &[b"a\nb"]), b"1");
        assert_eq!(answer(b"WORDS", &[b"a\rb"]), b"1");
        assert_eq!(answer(b"WORDS", &[&[b'a', 0xa0, b'b']]), b"1");
    }

    /// Leading, trailing and repeated separators, and the strings with no
    /// words at all.
    #[test]
    fn separators_outside_the_words_do_not_make_words() {
        assert_eq!(answer(b"WORDS", &[b""]), b"0");
        assert_eq!(answer(b"WORDS", &[b"   "]), b"0");
        assert_eq!(answer(b"WORDS", &[b"\t\t\t\t"]), b"0");
        assert_eq!(answer(b"WORDS", &[b"  a b  "]), b"2");
        assert_eq!(answer(b"WORDS", &[b"a    b"]), b"2");
        assert_eq!(answer(b"WORDS", &[b"a\t \tb"]), b"2");
        assert_eq!(answer(b"WORDS", &[b"a b c d"]), b"4");
    }

    /// The positional trio at every boundary a position can sit on: the
    /// first word, an interior one, the last, one past the last, and far
    /// past it.
    #[test]
    fn the_positional_builtins_answer_the_oracles_own_bytes() {
        assert_eq!(answer(b"WORD", &[b"aa bb  cc", b"1"]), b"aa");
        assert_eq!(answer(b"WORD", &[b"aa bb  cc", b"2"]), b"bb");
        assert_eq!(answer(b"WORD", &[b"aa bb  cc", b"3"]), b"cc");
        assert_eq!(answer(b"WORD", &[b"aa bb  cc", b"4"]), b"");
        assert_eq!(answer(b"WORD", &[b"aa bb  cc", b"999999"]), b"");
        assert_eq!(answer(b"WORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"WORD", &[b"   ", b"1"]), b"");

        assert_eq!(answer(b"WORDINDEX", &[b"aa bb  cc", b"1"]), b"1");
        assert_eq!(answer(b"WORDINDEX", &[b"aa bb  cc", b"2"]), b"4");
        assert_eq!(answer(b"WORDINDEX", &[b"aa bb  cc", b"3"]), b"8");
        assert_eq!(answer(b"WORDINDEX", &[b"aa bb  cc", b"4"]), b"0");
        assert_eq!(answer(b"WORDINDEX", &[b"aa bb  cc", b"999999"]), b"0");
        assert_eq!(answer(b"WORDINDEX", &[b"", b"1"]), b"0");
        assert_eq!(answer(b"WORDINDEX", &[b"   ", b"1"]), b"0");

        assert_eq!(answer(b"WORDLENGTH", &[b"aa bb  cc", b"1"]), b"2");
        assert_eq!(answer(b"WORDLENGTH", &[b"aa bb  cc", b"3"]), b"2");
        assert_eq!(answer(b"WORDLENGTH", &[b"aa bb  cc", b"4"]), b"0");
        assert_eq!(answer(b"WORDLENGTH", &[b"", b"1"]), b"0");
        assert_eq!(answer(b"WORDLENGTH", &[b"   ", b"1"]), b"0");

        // Leading separators shift every offset, which is the half a string
        // starting at its first word cannot show.
        assert_eq!(answer(b"WORD", &[b"  aa\tbb  ", b"1"]), b"aa");
        assert_eq!(answer(b"WORD", &[b"  aa\tbb  ", b"2"]), b"bb");
        assert_eq!(answer(b"WORD", &[b"  aa\tbb  ", b"3"]), b"");
        assert_eq!(answer(b"WORDINDEX", &[b"  aa\tbb  ", b"1"]), b"3");
        assert_eq!(answer(b"WORDINDEX", &[b"  aa\tbb  ", b"2"]), b"6");
        assert_eq!(answer(b"WORDINDEX", &[b"  aa\tbb  ", b"3"]), b"0");
    }

    /// `SUBWORD` keeps the separators between the words it takes and drops
    /// the ones outside them.
    #[test]
    fn subword_answers_a_slice_of_its_argument() {
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"1"]), b"aa bb  cc");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"2"]), b"bb  cc");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"3"]), b"cc");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"4"]), b"");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"999"]), b"");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"2", b"1"]), b"bb");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"1", b"2"]), b"aa bb");
        assert_eq!(
            answer(b"SUBWORD", &[b"aa bb  cc", b"1", b"99"]),
            b"aa bb  cc"
        );
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"3", b"99"]), b"cc");
        // A count of zero, which a scan skipping `count - 1` words would
        // wrap past and answer the whole remainder for.
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"2", b"0"]), b"");
        assert_eq!(answer(b"SUBWORD", &[b"aa bb  cc", b"1", b"0"]), b"");

        assert_eq!(answer(b"SUBWORD", &[b"aa bb  ", b"1"]), b"aa bb");
        assert_eq!(answer(b"SUBWORD", &[b"  aa bb", b"1"]), b"aa bb");
        assert_eq!(
            answer(b"SUBWORD", &[b"aa\t\tbb cc", b"1", b"2"]),
            b"aa\t\tbb"
        );
        assert_eq!(answer(b"SUBWORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"SUBWORD", &[b"   ", b"1"]), b"");
        assert_eq!(
            call(b"SUBWORD", &[Some(b"aa bb  cc"), Some(b"2"), None])
                .expect("an omitted length is legal past the minimum"),
            b"bb  cc"
        );
    }

    /// `DELWORD` takes the separators after the last deleted word and leaves
    /// the ones before the first.
    #[test]
    fn delword_answers_the_oracles_own_bytes() {
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"1"]), b"");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"2"]), b"aa ");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"3"]), b"aa bb  ");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"4"]), b"aa bb  cc");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"2", b"1"]), b"aa cc");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"1", b"1"]), b"bb  cc");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"1", b"2"]), b"cc");
        assert_eq!(answer(b"DELWORD", &[b"aa bb  cc", b"2", b"99"]), b"aa ");
        // A count of zero is the argument unchanged, which the same wrapping
        // mistake would turn into a deletion to the end.
        assert_eq!(
            answer(b"DELWORD", &[b"aa bb  cc", b"2", b"0"]),
            b"aa bb  cc"
        );

        // The surviving separator is the argument's own byte, not a blank the
        // result was rebuilt with. A tab before the deleted word stays a tab; a
        // tab *after* it goes with the word. Asserted by the whitespace tests.
        assert_eq!(
            answer(b"DELWORD", &[b"hey\tis-this  you", b"2", b"1"]),
            b"hey\tyou"
        );
        assert_eq!(
            answer(b"DELWORD", &[b"hey  is-this\tyou", b"2", b"1"]),
            b"hey  you"
        );

        assert_eq!(answer(b"DELWORD", &[b"  aa bb", b"1", b"1"]), b"  bb");
        assert_eq!(answer(b"DELWORD", &[b"aa bb   ", b"2"]), b"aa ");
        assert_eq!(answer(b"DELWORD", &[b"aa bb   ", b"2", b"1"]), b"aa ");
        assert_eq!(answer(b"DELWORD", &[b"aa\tbb cc", b"2", b"1"]), b"aa\tcc");
        assert_eq!(answer(b"DELWORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"DELWORD", &[b"", b"999"]), b"");
        assert_eq!(answer(b"DELWORD", &[b"   ", b"1"]), b"   ");
        assert_eq!(
            call(b"DELWORD", &[Some(b"aa bb  cc"), Some(b"2"), None])
                .expect("an omitted length is legal past the minimum"),
            b"aa "
        );
    }

    /// `WORDPOS` matches word by word, so the separators on either side are
    /// not part of the comparison.
    #[test]
    fn wordpos_matches_words_and_not_their_separators() {
        let hay: &[u8] = b"now is the time for all good men";
        assert_eq!(answer(b"WORDPOS", &[b"the", hay]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"the time", hay]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"the   time", hay]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"the\ttime", hay]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"  the  ", hay]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"good men", hay]), b"7");
        assert_eq!(answer(b"WORDPOS", &[hay, hay]), b"1");
        // The refusals: a wrong case, a prefix of a word, a phrase running
        // past the end, and a phrase with no words at all.
        assert_eq!(answer(b"WORDPOS", &[b"The", hay]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"th", hay]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"good men xx", hay]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"", hay]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"   ", hay]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"a", b""]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"", b""]), b"0");
        // A phrase with more words than the string has: the shape the
        // candidate-count subtraction cannot be asked to compute.
        assert_eq!(answer(b"WORDPOS", &[b"a b c", b"x"]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"a b c", b""]), b"0");
        assert_eq!(answer(b"WORDPOS", &[hay, b"now is"]), b"0");

        // The start position, at each boundary it has.
        assert_eq!(answer(b"WORDPOS", &[b"the", hay, b"3"]), b"3");
        assert_eq!(answer(b"WORDPOS", &[b"the", hay, b"4"]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"the", hay, b"99"]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"men", hay, b"8"]), b"8");
        assert_eq!(answer(b"WORDPOS", &[b"men", hay, b"9"]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"good men", hay, b"7"]), b"7");
        assert_eq!(answer(b"WORDPOS", &[b"good men", hay, b"8"]), b"0");
        assert_eq!(answer(b"WORDPOS", &[b"aa", b"aa bb aa", b"1"]), b"1");
        assert_eq!(answer(b"WORDPOS", &[b"aa", b"aa bb aa", b"2"]), b"3");
        assert_eq!(
            call(b"WORDPOS", &[Some(b"the"), Some(hay), None]).expect("the start defaults to 1"),
            b"3"
        );
    }

    /// Bytes at or above `0x80`, control bytes and the null string, crossed
    /// with each position a word can be asked about.
    #[test]
    fn a_byte_string_alphabet_crosses_every_position() {
        let subject: &[u8] = b"a\xe9 \x00b\tc\nd";
        assert_eq!(answer(b"WORDS", &[subject]), b"3");
        assert_eq!(answer(b"WORD", &[subject, b"1"]), b"a\xe9");
        assert_eq!(answer(b"WORD", &[subject, b"2"]), b"\x00b");
        assert_eq!(answer(b"WORD", &[subject, b"3"]), b"c\nd");
        assert_eq!(answer(b"WORD", &[subject, b"4"]), b"");
        assert_eq!(answer(b"WORDINDEX", &[subject, b"2"]), b"4");
        assert_eq!(answer(b"WORDINDEX", &[subject, b"3"]), b"7");
        assert_eq!(answer(b"WORDLENGTH", &[subject, b"1"]), b"2");
        assert_eq!(answer(b"WORDLENGTH", &[subject, b"3"]), b"3");
        assert_eq!(answer(b"SUBWORD", &[subject, b"2"]), b"\x00b\tc\nd");
        assert_eq!(answer(b"SUBWORD", &[subject, b"2", b"1"]), b"\x00b");
        assert_eq!(answer(b"DELWORD", &[subject, b"2", b"1"]), b"a\xe9 c\nd");
        assert_eq!(answer(b"WORDPOS", &[b"\x00b", subject]), b"2");
        assert_eq!(answer(b"WORDPOS", &[b"c\nd", subject]), b"3");
        // A NUL inside a word: the case asserts that `asdf zxcv<NUL x5>ASDF
        // ZXCV` is three words whose second is 13 bytes long, and that deleting
        // from word 3 keeps the blank in front of it. So `words` is 3,
        // `wordlength` at 2 is 13.
        let nuls: &[u8] = b"asdf zxcv\x00\x00\x00\x00\x00ASDF ZXCV";
        assert_eq!(answer(b"WORDS", &[nuls]), b"3");
        assert_eq!(answer(b"WORDLENGTH", &[nuls, b"2"]), b"13");
        assert_eq!(
            answer(b"WORD", &[nuls, b"2"]),
            b"zxcv\x00\x00\x00\x00\x00ASDF"
        );
        assert_eq!(
            answer(b"DELWORD", &[nuls, b"3", b"2"]),
            b"asdf zxcv\x00\x00\x00\x00\x00ASDF "
        );

        // The null string as the subject, at every one of the seven.
        assert_eq!(answer(b"WORDS", &[b""]), b"0");
        assert_eq!(answer(b"WORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"WORDINDEX", &[b"", b"1"]), b"0");
        assert_eq!(answer(b"WORDLENGTH", &[b"", b"1"]), b"0");
        assert_eq!(answer(b"SUBWORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"DELWORD", &[b"", b"1"]), b"");
        assert_eq!(answer(b"WORDPOS", &[b"", b""]), b"0");
    }

    /// A position of zero or below is 40.14, and it is the same answer for
    /// every builtin that takes one, naming the builtin and the position.
    #[test]
    fn a_non_positive_position_is_the_operation_layers_own_error() {
        for name in [
            b"WORD".as_slice(),
            b"WORDINDEX",
            b"WORDLENGTH",
            b"SUBWORD",
            b"DELWORD",
        ] {
            assert_eq!(
                raised(name, &[Some(b"a b"), Some(b"0")]),
                (40, 14, vec![name.to_vec(), b"2".to_vec(), b"0".to_vec()]),
                "{} did not refuse position 0",
                String::from_utf8_lossy(name)
            );
            assert_eq!(
                raised(name, &[Some(b"a b"), Some(b"-1")]),
                (40, 14, vec![name.to_vec(), b"2".to_vec(), b"-1".to_vec()]),
                "{} did not refuse a negative position",
                String::from_utf8_lossy(name)
            );
            call(name, &[Some(b"a b"), Some(b"1")]).expect("position 1 is legal");
        }
        // `WORDPOS`'s start is the third argument and optional, and the same
        // refusal reaches it.
        assert_eq!(
            raised(b"WORDPOS", &[Some(b"a"), Some(b"a b"), Some(b"0")]),
            (
                40,
                14,
                vec![b"WORDPOS".to_vec(), b"3".to_vec(), b"0".to_vec()]
            )
        );
        assert_eq!(
            raised(b"WORDPOS", &[Some(b"a"), Some(b"a b"), Some(b"-1")]),
            (
                40,
                14,
                vec![b"WORDPOS".to_vec(), b"3".to_vec(), b"-1".to_vec()]
            )
        );
        // A position argument the string is far too short for is not an
        // error at all, which is what separates 40.14 from "out of range".
        assert_eq!(answer(b"WORD", &[b"a b", b"999999999999999999"]), b"");
        assert_eq!(
            answer(b"WORDPOS", &[b"a", b"a b", b"999999999999999999"]),
            b"0"
        );
    }

    /// A negative count is 40.13, the non-negative member of the argument
    /// family rather than the positive one.
    #[test]
    fn a_negative_count_is_an_invalid_length() {
        assert_eq!(
            raised(b"SUBWORD", &[Some(b"a b"), Some(b"1"), Some(b"-1")]),
            (
                40,
                13,
                vec![b"SUBWORD".to_vec(), b"3".to_vec(), b"-1".to_vec()]
            )
        );
        assert_eq!(
            raised(b"DELWORD", &[Some(b"a b"), Some(b"1"), Some(b"-1")]),
            (
                40,
                13,
                vec![b"DELWORD".to_vec(), b"3".to_vec(), b"-1".to_vec()]
            )
        );
        // Zero is the adjacent legal value, and it is not the same answer as
        // omitting the argument.
        assert_eq!(answer(b"SUBWORD", &[b"a b", b"1", b"0"]), b"");
        assert_eq!(answer(b"SUBWORD", &[b"a b", b"1"]), b"a b");
        assert_eq!(answer(b"DELWORD", &[b"a b", b"1", b"0"]), b"a b");
        assert_eq!(answer(b"DELWORD", &[b"a b", b"1"]), b"");
    }

    /// An omitted count reaches every remaining word, however many there
    /// are.
    #[test]
    fn an_omitted_count_reaches_every_remaining_word() {
        let ten: &[u8] = b"a b c d e f g h i j";
        assert_eq!(answer(b"SUBWORD", &[ten, b"1"]), ten);
        assert_eq!(answer(b"SUBWORD", &[ten, b"2"]), b"b c d e f g h i j");
        assert_eq!(answer(b"SUBWORD", &[ten, b"9"]), b"i j");
        assert_eq!(answer(b"DELWORD", &[ten, b"1"]), b"");
        assert_eq!(answer(b"DELWORD", &[ten, b"2"]), b"a ");
        assert_eq!(answer(b"DELWORD", &[ten, b"9"]), b"a b c d e f g h ");
        // And the explicit spelling of that default, which is the largest the
        // conversion admits.
        assert_eq!(answer(b"SUBWORD", &[ten, b"1", b"999999999999999999"]), ten);
        assert_eq!(answer(b"DELWORD", &[ten, b"1", b"999999999999999999"]), b"");
    }

    /// The zero-count shortcut does not run before the position check.
    #[test]
    fn the_position_is_range_checked_before_the_count_is_honoured() {
        assert_eq!(
            raised(b"SUBWORD", &[Some(b"SUBWORD"), Some(b"0"), Some(b"0")]),
            (
                40,
                14,
                vec![b"SUBWORD".to_vec(), b"2".to_vec(), b"0".to_vec()]
            )
        );
        assert_eq!(
            raised(b"DELWORD", &[Some(b"delWord"), Some(b"0"), Some(b"0")]),
            (
                40,
                14,
                vec![b"DELWORD".to_vec(), b"2".to_vec(), b"0".to_vec()]
            )
        );
        // The adjacent successes: with the position made legal, the zero
        // count is honoured rather than raising anything.
        assert_eq!(answer(b"SUBWORD", &[b"SUBWORD", b"1", b"0"]), b"");
        assert_eq!(answer(b"DELWORD", &[b"delWord", b"1", b"0"]), b"delWord");
    }

    /// A bad argument *kind* is 40.12, naming the routine and the call's own
    /// argument position -- including `WORDPOS`, whose numeric argument is
    /// third because its phrase comes first.
    #[test]
    fn a_bad_argument_kind_names_the_routine_and_the_call_position() {
        for name in [
            b"WORD".as_slice(),
            b"WORDINDEX",
            b"WORDLENGTH",
            b"SUBWORD",
            b"DELWORD",
        ] {
            assert_eq!(
                raised(name, &[Some(b"a b"), Some(b"x")]),
                (40, 12, vec![name.to_vec(), b"2".to_vec(), b"x".to_vec()]),
                "{} named the wrong argument",
                String::from_utf8_lossy(name)
            );
        }
        assert_eq!(
            raised(b"WORDPOS", &[Some(b"a"), Some(b"a b"), Some(b"q")]),
            (
                40,
                12,
                vec![b"WORDPOS".to_vec(), b"3".to_vec(), b"q".to_vec()]
            )
        );
        assert_eq!(
            raised(b"SUBWORD", &[Some(b"a b"), Some(b"1"), Some(b"q")]),
            (
                40,
                12,
                vec![b"SUBWORD".to_vec(), b"3".to_vec(), b"q".to_vec()]
            )
        );
        assert_eq!(
            raised(b"DELWORD", &[Some(b"a b"), Some(b"1"), Some(b"q")]),
            (
                40,
                12,
                vec![b"DELWORD".to_vec(), b"3".to_vec(), b"q".to_vec()]
            )
        );
        // The null string is not a whole number, and a value needing more
        // than the argument precision is not one either.
        assert_eq!(
            raised(b"WORD", &[Some(b"a b"), Some(b"")]),
            (40, 12, vec![b"WORD".to_vec(), b"2".to_vec(), Vec::new()])
        );
        assert_eq!(
            raised(
                b"SUBWORD",
                &[Some(b"a b"), Some(b"1"), Some(b"1000000000000000000")]
            ),
            (
                40,
                12,
                vec![
                    b"SUBWORD".to_vec(),
                    b"3".to_vec(),
                    b"1000000000000000000".to_vec()
                ]
            )
        );
        // The generous spellings the conversion accepts, so the refusals
        // above are pinned to the value and not to its formatting.
        assert_eq!(answer(b"WORD", &[b"a b c", b" 2 "]), b"b");
        assert_eq!(answer(b"WORD", &[b"a b c", b"+2"]), b"b");
        assert_eq!(answer(b"WORD", &[b"a b c", b"007"]), b"");
        assert_eq!(answer(b"WORD", &[b"a b c", b"1e1"]), b"");
    }

    /// A substitution carries the argument's own bytes, and the report applies
    /// the display rule to them.
    #[test]
    fn a_substitution_carries_bytes_and_the_report_makes_them_displayable() {
        assert_eq!(
            raised(b"WORD", &[Some(b"a b"), Some(&[0x01, b'q'])]),
            (
                40,
                12,
                vec![b"WORD".to_vec(), b"2".to_vec(), vec![0x01, b'q']]
            )
        );
        assert_eq!(
            raised(b"WORD", &[Some(b"a b"), Some(&[0xe9])]),
            (40, 12, vec![b"WORD".to_vec(), b"2".to_vec(), vec![0xe9]])
        );

        let site = crate::error::ClauseSite {
            sites: &[],
            path: b"/p.rex",
        };
        let control = Raised::argument_not_whole(b"WORD", 2, &[0x01, b'q']);
        assert!(
            control.report(&site).windows(4).any(|w| w == *b"\"?q\""),
            "a control byte must reach the report as a question mark"
        );
        let high = Raised::argument_not_whole(b"WORD", 2, &[0xe9]);
        assert!(
            high.report(&site)
                .windows(3)
                .any(|w| w == [b'"', 0xe9, b'"']),
            "a byte at or above 0x80 must reach the report unchanged"
        );
    }

    /// A form check and a range check each raise their own code when they
    /// are the only fault of the call; which of several faults is raised is
    /// unspecified (`r[conv.error.precedence]`).
    #[test]
    fn a_form_check_and_a_range_check_each_raise_their_own_code() {
        assert_eq!(
            raised(b"SUBWORD", &[Some(b"a b"), Some(b"1"), Some(b"q")]),
            (
                40,
                12,
                vec![b"SUBWORD".to_vec(), b"3".to_vec(), b"q".to_vec()]
            )
        );
        assert_eq!(
            raised(b"SUBWORD", &[Some(b"a b"), Some(b"0"), Some(b"1")]),
            (
                40,
                14,
                vec![b"SUBWORD".to_vec(), b"2".to_vec(), b"0".to_vec()]
            )
        );
        assert_eq!(
            raised(b"DELWORD", &[Some(b"a b"), Some(b"1"), Some(b"q")]),
            (
                40,
                12,
                vec![b"DELWORD".to_vec(), b"3".to_vec(), b"q".to_vec()]
            )
        );
        assert_eq!(
            raised(b"DELWORD", &[Some(b"a b"), Some(b"0"), Some(b"1")]),
            (
                40,
                14,
                vec![b"DELWORD".to_vec(), b"2".to_vec(), b"0".to_vec()]
            )
        );
    }

    /// The arity rows, at both ends and at the interior omission each one
    /// admits.
    #[test]
    fn the_arity_rows_are_the_oracles_own() {
        for (name, min, max) in [
            (b"DELWORD".as_slice(), 2usize, 3usize),
            (b"SUBWORD", 2, 3),
            (b"WORD", 2, 2),
            (b"WORDINDEX", 2, 2),
            (b"WORDLENGTH", 2, 2),
            (b"WORDPOS", 2, 3),
            (b"WORDS", 1, 1),
        ] {
            let short: Vec<Option<&[u8]>> = vec![Some(b"a b"); min - 1];
            assert_eq!(
                raised(name, &short),
                (40, 3, vec![name.to_vec(), min.to_string().into_bytes()]),
                "{} did not name its minimum",
                String::from_utf8_lossy(name)
            );
            let long: Vec<Option<&[u8]>> = vec![Some(b"1"); max + 1];
            assert_eq!(
                raised(name, &long),
                (40, 4, vec![name.to_vec(), max.to_string().into_bytes()]),
                "{} did not name its maximum",
                String::from_utf8_lossy(name)
            );
        }
        // An omission interior to the required positions is 40.5, and every
        // shape in this family that can reach it does.
        assert_eq!(
            raised(b"WORD", &[None, Some(b"1")]),
            (40, 5, vec![b"WORD".to_vec(), b"1".to_vec()])
        );
        for name in [b"DELWORD".as_slice(), b"SUBWORD", b"WORDPOS"] {
            assert_eq!(
                raised(name, &[Some(b"a b"), None, Some(b"1")]),
                (40, 5, vec![name.to_vec(), b"2".to_vec()]),
                "{} did not name its missing second argument",
                String::from_utf8_lossy(name)
            );
        }
    }

    /// A count or an offset is created as text, so `NUMERIC DIGITS` cannot
    /// reach it.
    #[test]
    fn a_counting_builtin_answers_text_that_no_digits_setting_reshapes() {
        assert_eq!(answer(b"WORDS", &[b"a b c d e f g h i j"]), b"10");
        assert_eq!(
            answer(b"WORDINDEX", &[b"a b c d e f g h i j", b"10"]),
            b"19"
        );
        assert_eq!(answer(b"WORDLENGTH", &[b"aaaaaaaaaa bb", b"1"]), b"10");
        assert_eq!(answer(b"WORDPOS", &[b"j", b"a b c d e f g h i j"]), b"10");
    }
}

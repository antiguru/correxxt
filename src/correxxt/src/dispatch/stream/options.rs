//! The words of the options of OPEN, SEEK and QUERY POSITION. Whatever a command doesn't take is
//! [`wrong_option`], and nothing here looks at a stream.

use std::str::FromStr;

use crate::error::Raised;

/// 93.0, the error of an option that a command doesn't take.
fn wrong_option() -> Raised {
    Raised::syntax(93, 0, Vec::new())
}

/// The words of `text`, which whitespace separates (`conv.string.whitespace`,
/// `bif.stream.deviation.168`).
fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|byte| matches!(byte, b' ' | b'\t'))
        .filter(|word| !word.is_empty())
}

/// A word that a command knows: the word in full, the number of its letters that a shortening has to
/// keep, and what it stands for.
type Known<T> = (&'static [u8], usize, T);

/// What `word` stands for, in any case and shortened as far as `known` allows.
fn meaning<T: Copy>(known: &[Known<T>], word: &[u8]) -> Option<T> {
    known
        .iter()
        .find(|(full, least, _)| {
            word.len() >= *least
                && full
                    .get(..word.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(word))
        })
        .map(|&(_, _, meaning)| meaning)
}

/// The number that `word` writes with digits alone, if it fits into a `T`.
fn digits<T: FromStr>(word: &[u8]) -> Option<T> {
    if !word.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(word).ok()?.parse().ok()
}

/// Notes `value` as the choice that `slot` stands for, which a command takes once.
fn choose<T>(slot: &mut Option<T>, value: T) -> Result<(), Raised> {
    match slot.replace(value) {
        None => Ok(()),
        Some(_) => Err(wrong_option()),
    }
}

/// What OPEN opens a stream for (`bif.stream.open.mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    Read,
    Write,
    Both,
}

/// What OPEN does with the data that the file has (`bif.stream.open.mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Existing {
    Append,
    Replace,
}

/// The length of a record of a stream opened BINARY (`bif.stream.open.binary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Records {
    /// BINARY alone leaves the length to the file.
    AsTheFile,
    /// RECLENGTH gave it, 1 or more.
    Of(u64),
}

#[derive(Clone, Copy)]
enum OpenWord {
    For(Access),
    With(Existing),
    /// One of the three words about sharing, whose choice does nothing.
    Share,
    NoBuffer,
    Binary,
    RecLength,
}

const OPEN_WORDS: &[Known<OpenWord>] = &[
    (b"READ", 3, OpenWord::For(Access::Read)),
    (b"WRITE", 1, OpenWord::For(Access::Write)),
    (b"BOTH", 2, OpenWord::For(Access::Both)),
    (b"APPEND", 2, OpenWord::With(Existing::Append)),
    (b"REPLACE", 3, OpenWord::With(Existing::Replace)),
    (b"SHARED", 6, OpenWord::Share),
    (b"SHAREREAD", 6, OpenWord::Share),
    (b"SHAREWRITE", 6, OpenWord::Share),
    (b"NOBUFFER", 3, OpenWord::NoBuffer),
    (b"BINARY", 2, OpenWord::Binary),
    (b"RECLENGTH", 3, OpenWord::RecLength),
];

/// The options of an OPEN.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OpenOptions {
    pub access: Access,
    pub existing: Option<Existing>,
    pub shared: bool,
    pub nobuffer: bool,
    /// `None` for a stream of text.
    pub records: Option<Records>,
}

impl OpenOptions {
    /// Reads the options and refuses those that don't go together (`bif.stream.open.result`,
    /// `bif.stream.open.mode`, `bif.stream.open.binary`).
    pub fn parse(text: &[u8]) -> Result<OpenOptions, Raised> {
        let (mut access, mut existing, mut records) = (None, None, None);
        let (mut share, mut nobuffer) = (None, None);
        let mut words = words(text);
        while let Some(word) = words.next() {
            match meaning(OPEN_WORDS, word).ok_or_else(wrong_option)? {
                OpenWord::For(what) => choose(&mut access, what)?,
                OpenWord::With(what) => choose(&mut existing, what)?,
                OpenWord::Share => choose(&mut share, ())?,
                OpenWord::NoBuffer => choose(&mut nobuffer, ())?,
                OpenWord::Binary => choose(&mut records, Records::AsTheFile)?,
                OpenWord::RecLength => {
                    let length = words.next().and_then(digits).filter(|length| *length > 0);
                    match (records, length) {
                        (Some(Records::AsTheFile), Some(length)) => {
                            records = Some(Records::Of(length));
                        }
                        _ => return Err(wrong_option()),
                    }
                }
            }
        }
        let access = access.unwrap_or(Access::Both);
        let nothing_to_measure =
            existing == Some(Existing::Replace) && records == Some(Records::AsTheFile);
        if (access == Access::Read && existing.is_some()) || nothing_to_measure {
            return Err(wrong_option());
        }
        Ok(OpenOptions {
            access,
            existing,
            shared: share.is_some(),
            nobuffer: nobuffer.is_some(),
            records,
        })
    }

    /// The options of an OPEN of a `HANDLE:n` stream, whose descriptor is open as it is
    /// (`bif.stream.handle`).
    pub fn parse_for_handle(text: &[u8]) -> Result<OpenOptions, Raised> {
        let options = OpenOptions::parse(text)?;
        if options.existing.is_some() || options.shared {
            return Err(wrong_option());
        }
        Ok(options)
    }
}

/// Whether NOBUFFER is among the words of `text`, the one option that a standard stream looks for.
pub(super) fn names_nobuffer(text: &[u8]) -> bool {
    words(text).any(|word| matches!(meaning(OPEN_WORDS, word), Some(OpenWord::NoBuffer)))
}

/// One of the two positions of a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Read,
    Write,
}

/// What a position counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Char,
    Line,
}

#[derive(Clone, Copy)]
enum PositionWord {
    Of(Side),
    In(Unit),
}

const POSITION_WORDS: &[Known<PositionWord>] = &[
    (b"READ", 1, PositionWord::Of(Side::Read)),
    (b"WRITE", 1, PositionWord::Of(Side::Write)),
    (b"CHAR", 1, PositionWord::In(Unit::Char)),
    (b"LINE", 1, PositionWord::In(Unit::Line)),
];

/// Where the offset of a SEEK counts from (`bif.stream.seek`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// `=`, or no prefix.
    Start,
    /// `<`.
    End,
    /// `+`.
    Forward,
    /// `-`.
    Back,
}

impl Origin {
    fn of_prefix(byte: u8) -> Option<Origin> {
        match byte {
            b'=' => Some(Origin::Start),
            b'<' => Some(Origin::End),
            b'+' => Some(Origin::Forward),
            b'-' => Some(Origin::Back),
            _ => None,
        }
    }
}

/// The words of a SEEK: a prefix is one by itself, and ends the word before it.
fn seek_words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    words(text).flat_map(|word| {
        let mut rest = word;
        std::iter::from_fn(move || {
            let is_prefix = |byte: &u8| Origin::of_prefix(*byte).is_some();
            let length = match rest.iter().position(is_prefix) {
                Some(0) => 1,
                Some(at) => at,
                None => rest.len(),
            };
            let (word, after) = rest.split_at(length);
            rest = after;
            (!word.is_empty()).then_some(word)
        })
    })
}

/// The offset and the options of a SEEK or POSITION.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SeekOptions {
    pub origin: Origin,
    /// `None` where there is none, which is an error of its own for the caller to raise.
    pub offset: Option<i64>,
    /// `None` where the command names no position.
    pub side: Option<Side>,
    pub unit: Unit,
}

impl SeekOptions {
    /// Those of a write that names where it starts, as a character or a line. The offset isn't in
    /// them.
    pub const fn to_write(unit: Unit) -> SeekOptions {
        SeekOptions {
            origin: Origin::Start,
            offset: None,
            side: Some(Side::Write),
            unit,
        }
    }

    /// Reads them in any order (`bif.stream.seek`).
    pub fn parse(text: &[u8]) -> Result<SeekOptions, Raised> {
        let (mut origin, mut offset, mut side, mut unit) = (None, None, None, None);
        for word in seek_words(text) {
            if let Some(from) = Origin::of_prefix(word[0]) {
                choose(&mut origin, from)?;
            } else if word[0].is_ascii_digit() {
                choose(&mut offset, digits(word).ok_or_else(wrong_option)?)?;
            } else {
                match meaning(POSITION_WORDS, word).ok_or_else(wrong_option)? {
                    PositionWord::Of(named) => choose(&mut side, named)?,
                    PositionWord::In(named) => choose(&mut unit, named)?,
                }
            }
        }
        Ok(SeekOptions {
            origin: origin.unwrap_or(Origin::Start),
            offset,
            side,
            unit: unit.unwrap_or(Unit::Char),
        })
    }
}

/// What a QUERY POSITION asks for (`bif.stream.query.position`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PositionQuery {
    /// SYS: the offset that the host has for the file.
    Host,
    /// A position of the stream's own, `None` where the query names neither.
    Own(Option<Side>, Unit),
}

const HOST_WORD: &[Known<()>] = &[(b"SYS", 1, ())];

impl PositionQuery {
    pub fn parse(text: &[u8]) -> Result<PositionQuery, Raised> {
        let (mut host, mut side, mut unit) = (None, None, None);
        for word in words(text) {
            match meaning(POSITION_WORDS, word) {
                Some(PositionWord::Of(named)) => choose(&mut side, named)?,
                Some(PositionWord::In(named)) => choose(&mut unit, named)?,
                None => choose(
                    &mut host,
                    meaning(HOST_WORD, word).ok_or_else(wrong_option)?,
                )?,
            }
        }
        match (host, side, unit) {
            (None, _, _) => Ok(PositionQuery::Own(side, unit.unwrap_or(Unit::Char))),
            (Some(()), None, None) => Ok(PositionQuery::Host),
            _ => Err(wrong_option()),
        }
    }
}

#[cfg(test)]
mod tests;

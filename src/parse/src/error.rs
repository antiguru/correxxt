//! An error found while a program is read.

use std::ops::Range;

use correxxt_cast::CastFrom;
use correxxt_inventory::errors::Msg;

/// An error with its code, its subcode, the values its message shows and the
/// part of the source that a report of it shows. One word wide, so that a
/// `Result` that holds it stays narrow.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseError(Box<Fields>);

#[derive(Clone, PartialEq, Eq, Debug)]
struct Fields {
    code: u16,
    sub: u16,
    start: usize,
    /// Zero until [`ParseError::echoing`] sets it.
    end: u32,
    inserts: Vec<Vec<u8>>,
}

impl ParseError {
    /// The error `msg` in the clause that starts at `byte`, with the values that its
    /// message shows, in order.
    #[cold]
    #[inline(never)]
    pub fn raise<const N: usize>(msg: Msg<N>, byte: usize, inserts: [Vec<u8>; N]) -> Self {
        let (code, sub) = msg.code();
        ParseError(Box::new(Fields {
            code,
            sub,
            start: byte,
            end: 0,
            inserts: Vec::from(inserts),
        }))
    }

    /// The error code, such as 13 for 13.1.
    pub fn code(&self) -> u16 {
        self.0.code
    }

    /// The subcode, such as 1 for 13.1, or 0 where the error has none.
    pub fn sub(&self) -> u16 {
        self.0.sub
    }

    /// The values that the message shows, in order.
    pub fn inserts(&self) -> &[Vec<u8>] {
        &self.0.inserts
    }

    /// The part of the source that a report of the error shows. Its first byte
    /// decides the line that the error is reported on.
    pub fn clause(&self) -> Range<usize> {
        self.0.start..usize::cast_from(self.0.end).max(self.0.start)
    }

    /// This error with `clause` as the part of the source that its report shows,
    /// unless it has one already.
    pub fn echoing(mut self, clause: Range<usize>) -> Self {
        if self.0.end == 0 {
            self.0.start = clause.start;
            self.0.end = u32::try_from(clause.end).unwrap_or(u32::MAX);
        }
        self
    }

    /// The interpreter's secondary message for this error, its `&1`, `&2`, ...
    /// replaced by [`ParseError::inserts`] as bytes.
    ///
    /// # Panics
    ///
    /// If the catalogue has no row for this error's (major, sub) pair.
    pub fn message(&self) -> Vec<u8> {
        let text = correxxt_inventory::errors::lookup(self.code(), self.sub())
            .unwrap_or_else(|| {
                panic!(
                    "no interpreter message for error {}.{}",
                    self.code(),
                    self.sub()
                )
            })
            .text;
        substitute(text, self.inserts())
    }

    /// The 1-based physical line this error is reported on. An error about what comes after
    /// the last clause has an empty clause at the end of the text, and is on the line after
    /// the last one (instr.trace.text.error.open).
    pub fn line(&self, source: &crate::source::ProgramSource) -> usize {
        let clause = self.clause();
        if clause.is_empty() && clause.start == source.parts().text.len() {
            return source.line_count() + 1;
        }
        source.line_of(clause.start)
    }
}

impl std::fmt::Display for ParseError {
    /// The text of the message, lossily decoded, after its code: `8.2: <text>`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}.{}: {}",
            self.code(),
            self.sub(),
            String::from_utf8_lossy(&self.message())
        )
    }
}

impl std::error::Error for ParseError {}

/// `text` with each `&k` replaced by `values[k - 1]`, and a `&k` with no value
/// left as it is.
fn substitute(text: &str, values: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes().peekable();
    while let Some(byte) = bytes.next() {
        let value = match (byte, bytes.peek()) {
            (b'&', Some(digit @ b'1'..=b'9')) => values.get(usize::from(digit - b'1')),
            _ => None,
        };
        match value {
            Some(value) => {
                bytes.next();
                out.extend_from_slice(value);
            }
            None => out.push(byte),
        }
    }
    out
}

#[cfg(test)]
mod tests;

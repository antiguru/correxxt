//! Where a template is in its parse string: the piece that the triggers have marked off, and how
//! far its targets have taken it.
//!
//! A trigger comes first, with [`Cursor::go`] or [`Cursor::find`]. Then the targets before it take
//! their words, with [`Cursor::word`] and, for the last one, [`Cursor::rest`]. A place in the string
//! is an offset from 0.

use std::ops::Range;

use correxxt_core::ObjRef;

use super::search;

/// A move to the place of a trigger that is no string. A number is what the template has, or
/// `usize::MAX` for a greater one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The end of the string, for the targets after the last trigger.
    Rest,
    /// `n` and `=n` (`parse.patterns.absolute`).
    At(usize),
    /// `+n` (`parse.patterns.relative`).
    Forward(usize),
    /// `-n` (`parse.patterns.relative`).
    Backward(usize),
    /// `>n` (`parse.patterns.length.after`).
    LengthForward(usize),
    /// `<n` (`parse.patterns.length.before`).
    LengthBackward(usize),
}

/// See the module.
///
/// The triggers leave a break in the string (`parse.patterns`), with a start and an end. The two
/// differ only for a string that was found, whose characters belong to no piece. Every offset is at
/// most `length`, and each start is at most its end.
pub(super) struct Cursor {
    /// The value that a piece which is the whole string assigns, where the string was made from one.
    /// Whoever makes the cursor sets it.
    pub(super) origin: Option<ObjRef>,
    length: usize,
    /// Where the last break starts, from which the relative positions count.
    break_start: usize,
    /// Where the last break ends, at which the next piece begins.
    break_end: usize,
    /// What the targets of the piece have left of it.
    piece_start: usize,
    piece_end: usize,
}

impl Cursor {
    /// A cursor at the start of a parse string of `length` bytes.
    #[inline]
    pub(super) fn new(length: usize) -> Cursor {
        Cursor {
            origin: None,
            length,
            break_start: 0,
            break_end: 0,
            piece_start: 0,
            piece_end: 0,
        }
    }

    /// Moves to the place that `step` says, which ends the piece.
    #[inline]
    pub(super) fn go(&mut self, step: Step) {
        let start = self.break_start;
        match step {
            Step::Rest => self.piece_to_point(self.break_end, self.length),
            // Column 1 is offset 0, and so is column 0.
            Step::At(column) => {
                let point = column.saturating_sub(1).min(self.length);
                self.piece_to_point(self.break_end, point);
            }
            Step::Forward(count) => self.piece_to_point(start, self.after(start, count)),
            Step::Backward(count) => self.piece_to_point(start, start.saturating_sub(count)),
            // The piece ends at the point even where that leaves it empty.
            Step::LengthForward(count) => {
                let point = self.after(start, count);
                self.set_piece(start, point);
                self.set_break(point, point);
            }
            // The point goes back and returns, so the break stays where the last one started.
            Step::LengthBackward(count) => {
                self.set_piece(start.saturating_sub(count), start);
                self.set_break(start, start);
            }
        }
    }

    /// Moves to the next place where `pattern` occurs in `string`, the parse string
    /// (`parse.patterns.string`), with ASCII letters alike in both cases where `caseless`.
    #[inline]
    pub(super) fn find(&mut self, string: &[u8], pattern: &[u8], caseless: bool) {
        let begin = self.break_end;
        let text = string.get(begin..).unwrap_or_default();
        match search::find(text, pattern, caseless) {
            Some(offset) => {
                let found = begin + offset;
                self.set_piece(begin, found);
                self.set_break(found, found + pattern.len());
            }
            // `parse.patterns.string.missing`
            None => {
                self.set_piece(begin, self.length);
                self.set_break(self.length, self.length);
            }
        }
    }

    /// The next word of the piece (`parse.templates.words`), for a target that isn't the last one:
    /// where it is in `string`, the parse string. An empty range where no word is left.
    #[inline]
    pub(super) fn word(&mut self, string: &[u8]) -> Range<usize> {
        let text = string.get(..self.piece_end).unwrap_or_default();
        let is_blank = |at: usize| text.get(at).is_some_and(|byte| is_whitespace(*byte));
        let is_part = |at: usize| text.get(at).is_some_and(|byte| !is_whitespace(*byte));
        let mut start = self.piece_start;
        while is_blank(start) {
            start += 1;
        }
        let mut end = start;
        while is_part(end) {
            end += 1;
        }
        // One whitespace character after the word goes with it.
        self.piece_start = (end + 1).min(self.piece_end);
        start..end
    }

    /// All that is left of the piece (`parse.templates.last`), for its last target.
    #[inline]
    pub(super) fn rest(&mut self) -> Range<usize> {
        let start = std::mem::replace(&mut self.piece_start, self.piece_end);
        start..self.piece_end
    }

    /// What a later [`Cursor::restore_between`] needs to go on with the next trigger.
    #[inline]
    pub(super) fn between(&self) -> [usize; 2] {
        [self.break_start, self.break_end]
    }

    /// Makes a new cursor over the same string stand where the one stood that answered `held` to
    /// [`Cursor::between`].
    #[inline]
    pub(super) fn restore_between(&mut self, held: [usize; 2]) {
        let [start, end] = held;
        self.set_break(start, end);
    }

    /// What [`Cursor::restore_within`] needs besides, to go on with the targets that are left of a
    /// piece: where that is, and a number that says nothing.
    #[inline]
    pub(super) fn within(&self) -> [usize; 3] {
        [self.piece_start, self.piece_end, 0]
    }

    /// Goes on in the piece of the cursor that answered `held` to [`Cursor::within`].
    #[inline]
    pub(super) fn restore_within(&mut self, held: [usize; 3]) {
        let [start, end, _] = held;
        self.set_piece(start, end);
    }

    /// The point `count` characters after `start`, or the end of the string.
    #[inline]
    fn after(&self, start: usize, count: usize) -> usize {
        start.saturating_add(count).min(self.length)
    }

    /// Breaks the string at `point`, and gives the targets before it the piece from `begin` to
    /// there, or to the end of the string where the point isn't after `begin`
    /// (`parse.patterns.backward`).
    #[inline]
    fn piece_to_point(&mut self, begin: usize, point: usize) {
        let end = if point > begin { point } else { self.length };
        self.set_piece(begin, end);
        self.set_break(point, point);
    }

    #[inline]
    fn set_piece(&mut self, start: usize, end: usize) {
        self.piece_start = start;
        self.piece_end = end;
    }

    #[inline]
    fn set_break(&mut self, start: usize, end: usize) {
        self.break_start = start;
        self.break_end = end;
    }
}

/// `conv.string.whitespace`
#[inline]
fn is_whitespace(byte: u8) -> bool {
    // Most bytes are neither, and one comparison tells.
    byte <= b' ' && (byte == b' ' || byte == b'\t')
}

#[cfg(test)]
mod tests;

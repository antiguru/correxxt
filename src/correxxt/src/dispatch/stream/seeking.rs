//! Where a SEEK leads, and the positions that it sets.

use correxxt_core::{OpenFile, OpenMode, StreamStatus};

use super::opening::mode_for;
use super::options::{Access, Origin, SeekOptions, Side, Unit};
use super::{refused_position, settle, within_append_extent};
use crate::lines::{
    as_position, line_count, line_of, offset_of, read_from, record_start, seek_line,
};

/// A stream as a SEEK finds it.
pub(super) struct Seekable<'a> {
    pub open: &'a mut OpenFile,
    pub mode: OpenMode,
    pub append_extent: u64,
    /// The mode that the SEEK found, before it opened a stream that was closed: that of its last
    /// OPEN, or none.
    pub found: OpenMode,
}

/// The positions that a SEEK sets, one or both.
#[derive(Clone, Copy)]
struct Sides {
    read: bool,
    write: bool,
}

impl Seekable<'_> {
    /// Sets the positions that `options` name to the place `offset` leads to, and answers the new
    /// position, or the line of it. Where that fails nothing moves, and the error is the state
    /// that the stream is left in (`bif.stream.seek`, `bif.stream.seek.line`). The file has all that
    /// was written to the stream before, or the SEEK fails (`bif.stream.write.failed.read`).
    pub fn seek(&mut self, options: SeekOptions, offset: i64) -> Result<i64, StreamStatus> {
        settle(self.open)?;
        let sides = self.sides(options.side)?;
        let from = if sides.read {
            self.open.read_position
        } else {
            self.open.write_position
        };
        let (answer, at) = match options.unit {
            Unit::Char => {
                let past_the_last = || Ok(as_position(self.open.size()).checked_add(1));
                let at = reckon(options.origin, offset, from, past_the_last)?;
                (at, at)
            }
            Unit::Line => self.line(options.origin, offset, from)?,
        };
        if sides.write && within_append_extent(self.append_extent, at) {
            return Err(StreamStatus::NotReady);
        }
        if let Some(number) = refused_position(self.open, at) {
            return Err(StreamStatus::Error(number));
        }
        if sides.read {
            self.open.read_position = at;
        }
        if sides.write {
            self.open.write_position = at;
        }
        Ok(answer)
    }

    /// The positions to set. A command that names none sets every one that the stream was last
    /// opened with, also where it has been closed since, and both where nothing had opened it. The
    /// write position of a stream for reading only can't be set (`bif.stream.deviation.59`).
    fn sides(&self, named: Option<Side>) -> Result<Sides, StreamStatus> {
        match named {
            Some(Side::Read) => Ok(Sides {
                read: true,
                write: false,
            }),
            Some(Side::Write) if self.mode.read_only => Err(StreamStatus::NotReady),
            Some(Side::Write) => Ok(Sides {
                read: false,
                write: true,
            }),
            None => Ok(Sides {
                read: !self.found.write_only,
                write: !self.found.read_only,
            }),
        }
    }

    /// The line that `offset` leads to from the line of the position `from`, and the position of
    /// its start. Past the last line, both are those of the end of the data. A stream of text that
    /// is open for writing only has no lines to go to (`bif.stream.deviation.55`).
    fn line(&mut self, origin: Origin, offset: i64, from: i64) -> Result<(i64, i64), StreamStatus> {
        let record_length = if self.mode.record_based {
            self.mode.record_length
        } else {
            0
        };
        if self.mode.write_only && record_length == 0 {
            return Err(StreamStatus::NotReady);
        }
        let current = match origin {
            Origin::Forward | Origin::Back => {
                line_of(self.open, from, record_length).map_err(unreadable)?
            }
            Origin::Start | Origin::End => 1,
        };
        let line = reckon(origin, offset, current, || {
            let count = line_count(self.open, record_length).map_err(unreadable)?;
            Ok(Some(as_position(count)))
        })?;
        if record_length > 0 {
            return Ok((line, start_of_line(self.open, line, record_length)?));
        }
        // The walk takes a read that fails for the end of the data. So a file that can't be read at
        // all is found before it, and a read that failed on the way by a count of the lines.
        read_from(self.open.flushed_to_seek(), 1, 1).map_err(unreadable)?;
        let (reached, at) = seek_line(self.open, line);
        let reached = as_position(reached);
        if reached < line {
            line_count(self.open, 0).map_err(unreadable)?;
        }
        Ok((reached, at))
    }
}

/// [`Seekable::seek`] for a program's own stream on standard output that is a file. Its write
/// position is the descriptor's offset, which all of the program's output shares, so what is
/// written next lands there, whoever writes it. Where the write position isn't set, the offset
/// stays as it was. `found` says which positions a command that names none sets.
pub(super) fn seek_standard_output(
    open: &mut OpenFile,
    found: OpenMode,
    options: SeekOptions,
    offset: i64,
) -> Result<i64, StreamStatus> {
    use std::io::{Seek, SeekFrom};
    let before = open.flushed().stream_position().map_err(unreadable)?;
    // Others write to the file too, so nothing counted before holds.
    open.set_line_mark(None);
    open.set_walk_mark(None);
    open.drop_line_total();
    let mut output = Seekable {
        open: &mut *open,
        mode: mode_for(Access::Both),
        append_extent: 0,
        found,
    };
    let moved = output.seek(options, offset);
    if moved.is_ok() && options.side != Some(Side::Read) {
        let next = offset_of(open.write_position).saturating_sub(1);
        open.move_standard_output(next).map_err(unreadable)?;
    } else {
        let back = open.flushed().seek(SeekFrom::Start(before));
        back.map_err(unreadable)?;
    }
    moved
}

/// The position where `line` starts: by its number in records of `record_length`, and in text, for
/// 0, the end of the data where there is no such line. A record that starts where 63 bits don't
/// hold it is no place (`bif.stream.deviation.275`).
pub(super) fn start_of_line(
    open: &mut OpenFile,
    line: i64,
    record_length: u64,
) -> Result<i64, StreamStatus> {
    if record_length == 0 {
        return Ok(seek_line(open, line).1);
    }
    record_start(line, record_length).ok_or(StreamStatus::NotReady)
}

/// The place `offset` leads to: from the first, from `current`, or back from what `end` answers.
/// One below 1, or one that 63 bits don't hold, is none (`bif.stream.deviation.59`).
fn reckon(
    origin: Origin,
    offset: i64,
    current: i64,
    end: impl FnOnce() -> Result<Option<i64>, StreamStatus>,
) -> Result<i64, StreamStatus> {
    let place = match origin {
        Origin::Start => Some(offset),
        Origin::End => end()?.and_then(|end| end.checked_sub(offset)),
        Origin::Forward => current.checked_add(offset),
        Origin::Back => current.checked_sub(offset),
    };
    place
        .filter(|place| *place >= 1)
        .ok_or(StreamStatus::NotReady)
}

/// The state of a stream whose lines can't be counted.
fn unreadable(error: std::io::Error) -> StreamStatus {
    StreamStatus::Error(error.raw_os_error().unwrap_or(0))
}

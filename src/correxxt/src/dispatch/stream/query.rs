//! Stream metadata and logical or descriptor position queries.

use super::options::{PositionQuery, Side, Unit};
use super::*;
use crate::builtin::rexxutil::timezone::program_zone;
use crate::lines::line_ends_between;
use correxxt_cast::CastFrom;

/// `query_exists`: the qualified name when it names a file, and the null string
/// otherwise -- a directory answers nothing, because the check is for a regular
/// file (`class.stream.query`).
pub(in crate::dispatch) fn query_exists(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let state = require(interp, receiver)?;
    // A `HANDLE:` stream names a descriptor, not a file: nothing exists by
    // its name, open or not (`r[bif.stream.handle]`).
    if state.handle.is_some() || state.descriptor {
        return Ok(Some(interp.text(b"")));
    }
    if state.standard.is_some() && state.status != StreamStatus::Unknown {
        let answer = state.name.clone();
        return Ok(Some(interp.text_built(answer)));
    }
    if let Some(open) = state
        .open
        .as_ref()
        .filter(|_| state.status != StreamStatus::Unknown)
    {
        let answer = if is_device(open.file()) {
            state.name.clone()
        } else {
            state.qualified.to_vec()
        };
        return Ok(Some(interp.text_built(answer)));
    }
    // Closing an owned standard alias retains its descriptor and qualification
    // for reopening, but EXISTS must still check the ordinary named file.
    let retained_standard_name = state.standard.is_some() && state.open.is_some();
    let path = qualified_path(interp, receiver)?;
    let exists = std::fs::metadata(&path).is_ok_and(|meta| meta.is_file());
    let answer = if exists {
        if retained_standard_name {
            require(interp, receiver)?.qualified.to_vec()
        } else {
            path.into_os_string().into_encoded_bytes()
        }
    } else {
        Vec::new()
    };
    Ok(Some(interp.text_built(answer)))
}

/// Whether this stream uses the embedding's owned regular-file stdout descriptor.
pub(super) fn owned_standard_output(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    Ok(
        require(interp, receiver)?.standard == Some(StandardStream::Out)
            && interp.output_is_a_file(),
    )
}

/// Which of standard output and error `receiver` writes to, where that is the embedding's own and a
/// file, so that it has a write position: the offset of the descriptor, which all that is written
/// there shares.
pub(super) fn written_file(
    interp: &Interp,
    receiver: ObjRef,
) -> Result<Option<StandardStream>, Failure> {
    let which = require(interp, receiver)?.standard;
    Ok(which.filter(|which| match which {
        StandardStream::In => false,
        StandardStream::Out => interp.output_is_a_file(),
        StandardStream::Err => interp.error_is_a_file(),
    }))
}

pub(in crate::dispatch) fn query_size(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let unopened = unopened_standard(interp, receiver)?;
    if !unopened && let Some(which) = standard_of(interp, receiver)? {
        let file = standard_file(interp, receiver, which)?;
        let size = file.map_or(0, |meta| meta.len());
        return Ok(Some(interp.text_built(size.to_string().into_bytes())));
    }
    // A closed stream on standard output keeps its file, but answers for its name.
    if let Some(open) = require_mut(interp, receiver)?.open.as_mut()
        && !unopened
    {
        let size = open
            .flushed()
            .metadata()
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map_or(0, |meta| meta.len());
        return Ok(Some(interp.text_built(size.to_string().into_bytes())));
    }
    let path = qualified_path(interp, receiver)?;
    match std::fs::metadata(&path) {
        Ok(meta) => {
            let size = if meta.is_file() { meta.len() } else { 0 };
            Ok(Some(interp.text_built(size.to_string().into_bytes())))
        }
        Err(_) => Ok(Some(interp.text(b""))),
    }
}

/// The file behind standard input, output or error, with what `receiver`, an open stream on it, and
/// the rest of the program have written in it. `None` for one that is no regular file, as a pipe or
/// an embedding's own stream in memory.
fn standard_file(
    interp: &mut Interp,
    receiver: ObjRef,
    which: StandardStream,
) -> Result<Option<std::fs::Metadata>, Failure> {
    if owned_stdout_alias(interp, receiver)?
        && let Some(open) = require_mut(interp, receiver)?.open.as_mut()
    {
        open.flushed();
    }
    let metadata = match which {
        StandardStream::In => interp
            .input_file()
            .and_then(|open| open.file().metadata().ok()),
        StandardStream::Out | StandardStream::Err => {
            if !interp
                .sinks
                .as_ref()
                .is_some_and(|sinks| sinks.own_descriptors)
            {
                return Ok(None);
            }
            hand_over_written(interp, which);
            written_descriptor(which)
                .and_then(|file| file.metadata())
                .ok()
        }
    };
    Ok(metadata.filter(std::fs::Metadata::is_file))
}

/// `query_time`: the modification time as `ctime` renders it, which the Rexx
/// half re-parses into both the `DATETIME` and `TIMESTAMP` answers -- so the
/// shape here is fixed by that parse (`. month day time year`) and not by
/// taste.
pub(in crate::dispatch) fn query_time(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let metadata = match standard_of(interp, receiver)? {
        Some(which) if !unopened_standard(interp, receiver)? => {
            let Some(file) = standard_file(interp, receiver, which)? else {
                return Ok(Some(interp.text(b"")));
            };
            Some(Ok(file))
        }
        // An open `HANDLE:n` stream has the times of its descriptor.
        _ => {
            let state = require(interp, receiver)?;
            match (&state.open, state.descriptor) {
                (Some(open), true) => Some(open.file().metadata()),
                _ => None,
            }
        }
    };
    let metadata = match metadata {
        Some(metadata) => metadata,
        None => std::fs::metadata(qualified_path(interp, receiver)?),
    };
    // A device is no file, so the time of its name is not told.
    let modified = metadata
        .ok()
        .filter(|meta| meta.is_file() || meta.is_dir())
        .and_then(|meta| meta.modified().ok());
    let Some(modified) = modified else {
        return Ok(Some(interp.text(b"")));
    };
    let seconds = match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => i128::from(since.as_secs()),
        Err(before) => {
            let gap = before.duration();
            // A fractional time before the epoch belongs to the preceding second.
            -i128::from(gap.as_secs()) - i128::from(gap.subsec_nanos() != 0)
        }
    };
    let at = i64::try_from(seconds).ok().and_then(|seconds| {
        let zone = program_zone(interp);
        let offset = i64::from(zone.at(seconds)?.ut_offset());
        crate::builtin::civil::from_seconds(seconds.checked_add(offset)?)
    });
    let Some(at) = at else {
        return Ok(Some(interp.text(b"")));
    };
    let rendered = at.ctime();
    Ok(Some(interp.text_built(rendered.into_bytes())))
}

/// `query_streamtype`: `UNKNOWN` until something opens the stream, which is
/// what tells a persistent stream from a transient one. A standard stream
/// answers from its descriptor instead, which it has without being opened.
pub(in crate::dispatch) fn query_streamtype(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if unopened_standard(interp, receiver)? {
        return Ok(Some(interp.text(b"UNKNOWN")));
    }
    if let Some(which) = standard_of(interp, receiver)? {
        let answer: &[u8] = if standard_is_transient(interp, which) {
            b"TRANSIENT"
        } else {
            b"PERSISTENT"
        };
        return Ok(Some(interp.text(answer)));
    }
    let answer: &[u8] = match require(interp, receiver)?.open.as_ref() {
        None => b"UNKNOWN",
        Some(open) if open.transient => b"TRANSIENT",
        Some(_) => b"PERSISTENT",
    };
    Ok(Some(interp.text(answer)))
}

/// `query_handle`: the descriptor a standard stream stands for, the
/// descriptor of an open stream, and the null string for an unopened one.
/// The standard three answer `0`, `1` and `2` whatever the
/// descriptors are redirected to.
pub(in crate::dispatch) fn query_handle(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    #[cfg(unix)]
    use std::os::fd::AsRawFd;
    if unopened_standard(interp, receiver)? {
        return Ok(Some(interp.text(b"")));
    }
    let answer: &[u8] = match standard_of(interp, receiver)? {
        Some(StandardStream::In) => b"0",
        Some(StandardStream::Out) => b"1",
        Some(StandardStream::Err) => b"2",
        None => {
            // The program can make a stream on the number, which then sees where the descriptor is.
            if let Some(open) = require_mut(interp, receiver)?.open.as_mut() {
                open.share_offset();
            }
            #[cfg(unix)]
            let handle = require(interp, receiver)?
                .open
                .as_ref()
                .map(|open| open.file().as_raw_fd().to_string().into_bytes());
            #[cfg(windows)]
            let handle = {
                use std::os::windows::io::AsRawHandle;
                require(interp, receiver)?.open.as_ref().map(|open| {
                    (open.file().as_raw_handle().addr())
                        .to_string()
                        .into_bytes()
                })
            };
            return Ok(Some(interp.text_built(handle.unwrap_or_default())));
        }
    };
    Ok(Some(interp.text(answer)))
}

/// `correxxt_stream_mid_line(stream)`: whether the read position of `stream`
/// lies inside a line and not at its start, as `1` or `0`. A supplier made
/// there starts with the rest of that line (r[class.stream.deviation.140]),
/// and one made at the end of a last line that has no line end is made inside
/// that line, so it has nothing left to read (r[class.stream.supplier]). An
/// unopened stream, and a transient one, answer `0`: neither has a position to
/// be inside a line.
pub(in crate::dispatch) fn supplier_mid_line(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let stream = args.first().copied().flatten().unwrap_or(ObjRef::NIL);
    let mode = require(interp, stream)?.mode;
    let record_length = if mode.record_based {
        mode.record_length
    } else {
        0
    };
    let open = match standard_input_file(interp, stream)? {
        true => interp.input_file(),
        false => require_mut(interp, stream)?.open.as_mut(),
    };
    let mut inside = false;
    if let Some(open) = open.filter(|open| !open.transient) {
        let position = open.read_position;
        if let Ok(line) = line_of(open, position, record_length) {
            inside = start_of_line(open, line, record_length) != Ok(position);
        }
    }
    Ok(Some(interp.text(if inside { b"1" } else { b"0" })))
}

/// Where the program's standard output or error stands, for a stream that has no file of its own
/// there: the offset of the descriptor, counted from 0, with `sys`, and otherwise the position of the
/// next character, counted from 1. `None` where the host can't say.
fn standard_output_position(interp: &mut Interp, which: StandardStream, sys: bool) -> Option<u64> {
    if sys {
        hand_over_written(interp, which);
    }
    let (at, held) = match which {
        StandardStream::Err => (crate::output_lines::error_offset()?, interp.trace.len()),
        _ => (crate::output_lines::output_offset()?, interp.out.len()),
    };
    if sys {
        return Some(at);
    }
    // What is held goes to the end of a file that is appended to, wherever the offset is.
    let at = match held {
        0 => at,
        _ => crate::output_lines::end_to_append(which).unwrap_or(at),
    };
    Some(at.saturating_add(u64::cast_from(held)).saturating_add(1))
}

/// `query('position' options)` and its command (`bif.stream.query.position`).
pub(in crate::dispatch) fn query_position(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let text = match args.first().copied().flatten() {
        Some(value) => write_text(interp, value)?,
        None => Vec::new(),
    };
    let query = PositionQuery::parse(&text)?;
    if unopened_standard(interp, receiver)? {
        return Ok(Some(interp.text(b"")));
    }
    let shares_offset = owned_stdout_alias(interp, receiver)?;
    if let Some(which) = written_file(interp, receiver)? {
        if !shares_offset {
            return match output_position(interp, which, query) {
                Ok(at) => {
                    let answer = at.map_or(Vec::new(), |at| at.to_string().into_bytes());
                    Ok(Some(interp.text_built(answer)))
                }
                Err(error) => uncounted(interp, receiver, &error),
            };
        }
        interp.hand_over_stdout();
        if let Some(error) = ensure_owned_stdout_file(interp, receiver)? {
            return open_failed(interp, receiver, &error);
        }
    }
    let input = standard_input_file(interp, receiver)?;
    let state = require_mut(interp, receiver)?;
    let mode = state.mode;
    let open = if input {
        interp.input_file()
    } else {
        state.open.as_mut()
    };
    let Some(open) = open else {
        return Ok(Some(interp.text(b"")));
    };
    let record_length = if mode.record_based {
        mode.record_length
    } else {
        0
    };
    let mut told = None;
    let at = match query {
        _ if open.transient => 1,
        PositionQuery::Host => as_position(open.offset()),
        PositionQuery::Own(side, unit) => {
            let position = match side {
                Some(Side::Read) => open.read_position,
                Some(Side::Write) => open.write_position,
                None if mode.write_only => open.write_position,
                None => open.read_position,
            };
            match unit {
                Unit::Char => position,
                // A stream for reading only has no write position, and so no line of it
                // (`bif.stream.deviation.57`).
                Unit::Line if position == 0 => 0,
                Unit::Line => {
                    let line = if shares_offset {
                        line_of_unwritten_output(open, position)
                    } else {
                        // Only the write position can be behind characters that are held.
                        let settled = match position == open.write_position {
                            true => open.flush(),
                            false => Ok(()),
                        };
                        settled.and_then(|()| line_of(open, position, record_length))
                    };
                    let line = match line {
                        Ok(line) => line,
                        Err(error) => return uncounted(interp, receiver, &error),
                    };
                    if shares_offset && side == Some(Side::Write) {
                        told = Some(LineOuts {
                            count: line - 1,
                            end: position,
                            told: true,
                        });
                    }
                    line
                }
            }
        }
    };
    // The program knows the line of this position now, so a LINEOUT for a later one goes there.
    if let Some(lines) = told {
        let state = require_mut(interp, receiver)?;
        if lines.end >= state.line_outs().end {
            state.set_line_outs(lines);
        }
    }
    Ok(Some(interp.text_built(at.to_string().into_bytes())))
}

/// The line that `position` of standard output's file is in: one more than the line ends before it
/// (`bif.stream.query.position`). All of the program's output shares the offset of `file`, so the
/// count leaves it as it was.
pub(super) fn line_of_output(file: &mut std::fs::File, position: i64) -> std::io::Result<i64> {
    use std::io::{Seek, SeekFrom};
    // Standard output is mostly open for writing only, which its file needn't be.
    if let Ok(mut reader) = opening::reopen_for_reading(file) {
        return Ok(1 + line_ends_between(&mut reader, 1, position)?);
    }
    let offset = file.stream_position()?;
    let line_ends = line_ends_between(file, 1, position);
    file.seek(SeekFrom::Start(offset))?;
    Ok(1 + line_ends?)
}

/// [`line_of_output`] for a program's own stream, whose last writes may not be in the file yet. They
/// stay out of it, so that the query changes nothing about where any output goes.
fn line_of_unwritten_output(
    open: &mut correxxt_core::OpenFile,
    position: i64,
) -> std::io::Result<i64> {
    let (file, held_at, held) = open.with_held();
    if held.is_empty() {
        return line_of_output(file, position);
    }
    let line = line_of_output(file, position.min(as_position(held_at) + 1))?;
    let before = usize::try_from(
        offset_of(position)
            .saturating_sub(1)
            .saturating_sub(held_at),
    );
    let before = before.map_or(held.len(), |before| before.min(held.len()));
    let line_ends = held[..before].iter().filter(|byte| **byte == b'\n').count();
    Ok(line + memory_count(line_ends))
}

/// What `query` asks of standard output or error on a file, for a stream that has no file of its own
/// there. Nothing is read from it, so its read position stays 1.
fn output_position(
    interp: &mut Interp,
    which: StandardStream,
    query: PositionQuery,
) -> std::io::Result<Option<i64>> {
    let at = match query {
        PositionQuery::Host => standard_output_position(interp, which, true),
        PositionQuery::Own(Some(Side::Write), Unit::Char) => {
            standard_output_position(interp, which, false)
        }
        PositionQuery::Own(Some(Side::Write), Unit::Line) => {
            hand_over_written(interp, which);
            let Some(at) = standard_output_position(interp, which, false) else {
                return Ok(None);
            };
            return line_of_output(&mut written_descriptor(which)?, as_position(at)).map(Some);
        }
        PositionQuery::Own(Some(Side::Read) | None, _) => Some(1),
    };
    Ok(at.map(as_position))
}

/// The answer of a query whose count of lines failed: the error, which is the stream's then, with
/// NOTREADY raised.
fn uncounted(
    interp: &mut Interp,
    receiver: ObjRef,
    error: &std::io::Error,
) -> Result<Option<ObjRef>, Failure> {
    let number = error.raw_os_error().unwrap_or(0);
    let mut answer = b"ERROR:".to_vec();
    append_stream_errno(&mut answer, number);
    notready(interp, receiver, StreamStatus::Error(number), answer)
}

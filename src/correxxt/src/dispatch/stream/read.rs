use super::*;
use correxxt_cast::CastFrom;

use crate::lines::read_into;

/// Up to `len` bytes: from `position` (1-based) of a persistent stream, or
/// the next ones of a transient stream, which has no position and waits
/// until `len` arrive or its input ends (rexxref funct.xml:1329-1335). A
/// byte [`transient_has_data`] took comes first, and a read of any length
/// clears what an interrupted wait of it left.
pub(super) fn read_at(
    open: &mut correxxt_core::OpenFile,
    position: u64,
    len: usize,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    if !open.transient {
        return read_from(open.flushed(), position, len);
    }
    let mut out = open.take_unread(len);
    let kept = out.len();
    let mut len = len - kept;
    if len > 0 {
        if let correxxt_core::Lookahead::Byte(byte) = open.lookahead {
            out.push(byte);
            len -= 1;
        }
        open.lookahead = correxxt_core::Lookahead::Nothing;
    }
    let mut chunk = [0; CHUNK];
    let file = open.flushed();
    while len > 0 {
        let wanted = len.min(chunk.len());
        let read = match file.read(&mut chunk[..wanted]) {
            Ok(read) => read,
            // A signal that ends the wait leaves the bytes kept for the next
            // read kept for the one after; what this read took from the input
            // is lost, as in ooRexx (`r[bif.charin.transient]`).
            Err(error) => {
                out.truncate(kept);
                open.keep_unread(out);
                return Err(error);
            }
        };
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read]);
        len -= read;
    }
    Ok(out)
}

/// Whether data waits on a transient stream (rexxref iostrms.xml:189-193). A
/// byte taken to learn it is kept in `lookahead`, which the next read returns
/// first (`r[bif.chars.transient]`).
///
/// A terminal answers at once: from the byte count `FIONREAD` reports, where
/// the host trusts it (`host::bytes_waiting`). Where it does not, a `poll`
/// that finds nothing readable is 0, and otherwise one byte is read, and a
/// read at the end of input finds none and is 0. A state that cannot be
/// learned answers 1. Standard input does not come here: it is answered by
/// `Interp::input_remaining`.
///
/// Any other transient stream, such as a pipe or FIFO, waits until a byte
/// arrives or its input ends. A signal that interrupts the wait ends it with
/// 0, as it ends a read with an error, and every later call answers 0 without
/// waiting until the next read.
#[cfg(unix)]
pub(super) fn transient_has_data(open: &mut correxxt_core::OpenFile) -> bool {
    use correxxt_core::Lookahead;
    if open.has_unread() {
        return true;
    }
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::io::Read;
    use std::os::fd::AsFd as _;
    match open.lookahead {
        Lookahead::Byte(_) => return true,
        Lookahead::Interrupted => return false,
        Lookahead::Nothing => {}
    }
    let waits = !std::io::IsTerminal::is_terminal(open.file());
    // A trusted count answers without reading: a probe read would use up a
    // terminal's end of file, which the next read must still see.
    if let Some(waiting) = crate::host::bytes_waiting(open.file().as_fd())
        && (waiting > 0 || !waits)
    {
        return waiting > 0;
    }
    let mut byte = [0u8];
    if waits {
        return match open.flushed().read(&mut byte) {
            Ok(0) => false,
            Ok(_) => {
                open.lookahead = Lookahead::Byte(byte[0]);
                true
            }
            Err(error) => {
                if error.kind() == std::io::ErrorKind::Interrupted {
                    open.lookahead = Lookahead::Interrupted;
                }
                false
            }
        };
    }
    let zero = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut polled = [PollFd::new(open.file(), PollFlags::IN)];
    match poll(&mut polled, Some(&zero)) {
        Ok(_) if !polled[0].revents().contains(PollFlags::IN) => return false,
        Ok(_) => {}
        Err(_) => return true,
    }
    match open.flushed().read(&mut byte) {
        Ok(0) => false,
        Ok(_) => {
            open.lookahead = Lookahead::Byte(byte[0]);
            true
        }
        Err(_) => true,
    }
}

/// One line from `position`, and the position after it. The line drops its
/// terminating `\n` and the `\r` immediately before that -- a bare `\r` is
/// data (`SysFile::gets`) -- and a final unterminated line is still a line.
/// `None` at the end of the file. A transient stream is read a byte at a
/// time, so nothing after the line end is taken from it.
pub(super) fn read_line_from(
    open: &mut correxxt_core::OpenFile,
    position: u64,
) -> std::io::Result<Option<(Vec<u8>, i64)>> {
    if open.transient {
        read_line_chunks::<0>(open, position)
    } else {
        read_line_chunks::<CHUNK>(open, position)
    }
}

/// A zero-sized scratch leaves transient streams on the one-byte path.
/// Persistent streams fill their scratch in place; nothing is retained past
/// this call, since another handle can change the bytes before the next read.
fn read_line_chunks<const SCRATCH: usize>(
    open: &mut correxxt_core::OpenFile,
    position: u64,
) -> std::io::Result<Option<(Vec<u8>, i64)>> {
    let mut line = Vec::new();
    let mut at = position;
    let mut scratch = [0; SCRATCH];
    loop {
        let transient;
        let chunk = if SCRATCH == 0 {
            // A signal that ends the wait keeps the part of the line read so
            // far for the next read (`r[bif.linein.transient]`).
            transient = match read_at(open, at, 1) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                    open.keep_unread(line);
                    return Err(error);
                }
                read => read?,
            };
            transient.as_slice()
        } else {
            let count = read_into(open.flushed(), at, &mut scratch)?;
            &scratch[..count]
        };
        if chunk.is_empty() {
            return Ok(if line.is_empty() {
                None
            } else {
                Some((line, as_position(at)))
            });
        }
        match chunk.iter().position(|byte| *byte == b'\n') {
            Some(end) => {
                line.extend_from_slice(&chunk[..end]);
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(Some((line, as_position(at + u64::cast_from(end) + 1))));
            }
            None => {
                line.extend_from_slice(chunk);
                at += u64::cast_from(chunk.len());
            }
        }
    }
}

/// Whether data waits on a transient stream, from the count the host
/// reports, without waiting: `r[bif.chars.transient]` specifies the wait of
/// a pipe for a Unix-like system only.
#[cfg(windows)]
pub(super) fn transient_has_data(open: &correxxt_core::OpenFile) -> bool {
    open.has_unread()
        || matches!(open.lookahead, correxxt_core::Lookahead::Byte(_))
        || crate::host::bytes_waiting(open.file()).is_none_or(|bytes| bytes > 0)
}

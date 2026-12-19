use super::*;
use correxxt_cast::CastFrom;

/// Up to `len` bytes: from `position` (1-based) of a persistent stream, or
/// the next ones of a transient stream, which has no position and waits
/// until `len` arrive or its input ends (rexxref funct.xml:1329-1335). A
/// byte [`transient_has_data`] took comes first.
pub(super) fn read_at(
    open: &mut correxxt_core::OpenFile,
    position: u64,
    len: usize,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    if !open.transient {
        return read_from(open.flushed(), position, len);
    }
    let mut out = Vec::new();
    let mut len = len;
    if len > 0
        && let Some(byte) = open.pending.take()
    {
        out.push(byte);
        len -= 1;
    }
    let mut chunk = [0; CHUNK];
    let file = open.flushed();
    while len > 0 {
        let wanted = len.min(chunk.len());
        let read = file.read(&mut chunk[..wanted])?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read]);
        len -= read;
    }
    Ok(out)
}

/// Whether data waits on a transient stream, found without reading it: the
/// byte count `FIONREAD` reports for a pipe, FIFO or terminal (rexxref
/// iostrms.xml:189-193) where it is above 0. A device that refuses
/// `FIONREAD`, or whose count the host does not trust
/// (`host::bytes_waiting`), is asked by a `poll`: one that finds nothing
/// readable is 0, and otherwise
/// one byte is read and kept for the next read, which returns it first; a
/// read at the end of input finds none, and is 0. A state that cannot be
/// learned answers 1.
#[cfg(unix)]
pub(super) fn transient_has_data(open: &mut correxxt_core::OpenFile) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::io::Read;
    use std::os::fd::AsFd as _;
    if open.pending.is_some() {
        return true;
    }
    // A trusted count answers without reading: a probe read would use up a
    // terminal's end of file, which the next read must still see.
    if let Some(waiting) = crate::host::bytes_waiting(open.file().as_fd()) {
        return waiting > 0;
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
    let mut byte = [0u8];
    match open.flushed().read(&mut byte) {
        Ok(0) => false,
        Ok(_) => {
            open.pending = Some(byte[0]);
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
    use std::io::{Seek, SeekFrom};
    let mut line = Vec::new();
    let mut at = position;
    let mut scratch = [0; SCRATCH];
    loop {
        let transient;
        let chunk = if SCRATCH == 0 {
            transient = read_at(open, at, 1)?;
            transient.as_slice()
        } else {
            let file = open.flushed();
            file.seek(SeekFrom::Start(at.saturating_sub(1)))?;
            let count = fill_text_chunk(file, &mut scratch)?;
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
                line.extend_from_slice(&chunk);
                at += u64::cast_from(chunk.len());
            }
        }
    }
}

/// The persistent text reader needs the count even on a short final chunk.
/// Fill the same bounded window as read_to_end did before looking for a line
/// end, retrying interrupted reads and treating only a zero read as EOF.
fn fill_text_chunk(reader: &mut impl std::io::Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    use std::io::ErrorKind;
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

#[cfg(windows)]
pub(super) fn transient_has_data(open: &correxxt_core::OpenFile) -> bool {
    open.pending.is_some() || crate::host::bytes_waiting(open.file()).is_none_or(|bytes| bytes > 0)
}

#[cfg(test)]
mod tests {
    use std::io::{self, ErrorKind, Read};

    use super::fill_text_chunk;

    /// A real EOF (not a positive short read or EINTR) ends a partial window.
    #[test]
    fn a_text_chunk_fills_across_short_reads_and_interrupts() {
        struct Scripted(usize);

        impl Read for Scripted {
            fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    1 | 3 => Err(ErrorKind::Interrupted.into()),
                    2 => {
                        dst[..2].copy_from_slice(b"ab");
                        Ok(2)
                    }
                    4 => {
                        dst[0] = b'c';
                        Ok(1)
                    }
                    5 => Ok(0),
                    _ => panic!("read after EOF"),
                }
            }
        }

        let mut reader = Scripted(0);
        let mut chunk = [b'!'; 5];
        assert_eq!(fill_text_chunk(&mut reader, &mut chunk).unwrap(), 3);
        assert_eq!(&chunk, b"abc!!");
        assert_eq!(reader.0, 5);
    }
}

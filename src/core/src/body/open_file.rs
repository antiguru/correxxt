use correxxt_cast::CastFrom;

/// How many written bytes a buffered stream holds before it writes them: the
/// default buffer size.
pub const STREAM_BUFFER: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteBuffering {
    None,
    Positioned,
}

/// Who uses the descriptor's own offset, and whether the descriptor stands
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Offset {
    /// Someone else can see it, so each read moves it.
    Shared,
    /// Only this stream uses it.
    Own,
    /// Only this stream uses it, and it is `held_at`: a read at a position has
    /// left the descriptor elsewhere. No writes are held.
    Owed,
}

/// What a look for data on a transient stream leaves for the next read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookahead {
    Nothing,
    /// A byte taken to learn that data waits, which the next read returns
    /// first. A stream that waits for data, or a device that cannot say how
    /// much waits without being read, leaves one.
    Byte(u8),
    /// A wait for data was interrupted: the counts answer 0 without waiting
    /// until the next read.
    Interrupted,
}

/// The part of an open stream that few streams have ([`OpenFile::rare`]).
#[derive(Debug, Default)]
struct Rare {
    /// Bytes that a read took and did not answer, which the next read of a
    /// transient stream returns first, ahead of the byte in `lookahead`: the
    /// part of a line that a LINEIN had read when a signal ended its wait.
    /// [`OpenFile::keep_unread`] keeps them.
    unread: Vec<u8>,
}

/// The descriptor an open stream holds, with the logical positions one
/// descriptor serves. The character positions are 1-based "next byte", . A SEEK
/// that would move one below 1 fails, so a write position is 0 only on a stream
/// opened READ, which has none.
///
/// A stream is buffered unless it was opened `NOBUFFER` or is a terminal
/// (rexxref streamclasses.xml, `NOBUFFER`): its writes reach the file when
/// [`STREAM_BUFFER`] bytes have gathered, when the next write does not follow
/// on, and before anything reads, measures or positions the descriptor
/// through [`OpenFile::flushed`], so another stream or process sees them only
/// from then on. Bytes that the file does not take stay held, so a later flush
/// writes them or fails again (`r[bif.stream.write.failed]`). A drop writes
/// what is left, and tells nobody of a write that fails: a stream a program
/// closes goes through [`OpenFile::finish`] first.
#[derive(Debug)]
pub struct OpenFile {
    file: std::fs::File,
    /// Written bytes the file does not hold yet, which land at byte offset
    /// `held_at` (where the file stands, on a transient stream).
    held: Vec<u8>,
    held_at: u64,
    offset: Offset,
    buffering: WriteBuffering,
    pub read_position: i64,
    pub write_position: i64,
    /// What the last look for data on a transient stream left for the next
    /// read.
    pub lookahead: Lookahead,
    pub transient: bool,
    /// What few streams have, behind a thin pointer that keeps the stream's
    /// state at its size (the size assertion on `StreamState`).
    rare: Option<Box<Rare>>,
    /// A character position and the line it lies in, from the last line
    /// operation. Any write landing before the position drops it, so it is
    /// always what a count from the start would answer. It goes with the line
    /// count too ([`OpenFile::drop_line_total`]). [`OpenFile::NO_MARK`]
    /// in the position marks it as not held; the two numbers share the room
    /// that an `Option` of the pair would take with its tag.
    line_mark_at: i64,
    line_mark_line: i64,
    /// The stream's line count and the file's size when it was counted, which
    /// [`OpenFile::NO_TOTAL`] in the size marks as not counted. Any write drops
    /// it; a count that finds the file another size drops it too, which is how
    /// lines another stream or process wrote and flushed are counted. The two
    /// numbers share the room one `Option` of the count took.
    line_total: u64,
    line_total_size: u64,
    /// Debug builds only: digests of the bytes [`OpenFile::line_mark`] and
    /// [`OpenFile::line_total`] were counted over, so a check of either runs
    /// only while those bytes are unchanged. Another stream object or process
    /// writing the file may leave the line answers stale (the reference
    /// documentation says so); the checks then stand aside.
    pub line_mark_digest: Option<u64>,
    pub line_total_digest: Option<u64>,
}

impl OpenFile {
    const NO_TOTAL: u64 = u64::MAX;
    const NO_MARK: i64 = i64::MIN;

    /// The line mark: a character position and the line it lies in, if one
    /// is held.
    pub fn line_mark(&self) -> Option<(i64, i64)> {
        (self.line_mark_at != Self::NO_MARK).then_some((self.line_mark_at, self.line_mark_line))
    }

    /// Holds `mark` as the line mark, or drops it for `None`.
    pub fn set_line_mark(&mut self, mark: Option<(i64, i64)>) {
        (self.line_mark_at, self.line_mark_line) = mark.unwrap_or((Self::NO_MARK, 0));
    }

    /// The stream's line count, if one is held.
    pub fn line_total(&self) -> Option<u64> {
        (self.line_total_size != Self::NO_TOTAL).then_some(self.line_total)
    }

    /// The size the file had when the held line count was made.
    pub fn line_total_size(&self) -> Option<u64> {
        (self.line_total_size != Self::NO_TOTAL).then_some(self.line_total_size)
    }

    /// Holds `total` as the line count of the file at `size` bytes.
    pub fn set_line_total(&mut self, total: u64, size: u64) {
        self.line_total = total;
        self.line_total_size = size;
    }

    /// Drops the held line count, and with it the line mark: reads move the
    /// mark while a count is held, over lines that no walk looks at again, and
    /// only the size kept with the count shows that another writer has changed
    /// them. Where no count is held, the mark stays.
    pub fn drop_line_total(&mut self) {
        if self.line_total().is_some() {
            self.line_total_size = Self::NO_TOTAL;
            self.line_total_digest = None;
            self.set_line_mark(None);
            self.line_mark_digest = None;
        }
    }

    /// `file` opened, read from position 1 and written at `write_position`.
    pub fn new(
        file: std::fs::File,
        write_position: i64,
        transient: bool,
        buffered: bool,
    ) -> OpenFile {
        OpenFile {
            file,
            held: Vec::new(),
            held_at: 0,
            offset: Offset::Shared,
            buffering: if buffered {
                WriteBuffering::Positioned
            } else {
                WriteBuffering::None
            },
            read_position: 1,
            write_position,
            lookahead: Lookahead::Nothing,
            transient,
            rare: None,
            line_mark_at: Self::NO_MARK,
            line_mark_line: 0,
            line_total: 0,
            line_total_size: Self::NO_TOTAL,
            line_mark_digest: None,
            line_total_digest: None,
        }
    }

    /// The persistent stream as one whose descriptor's offset nobody else
    /// uses, so that [`OpenFile::read_window`] needn't move it.
    pub fn with_own_offset(mut self) -> OpenFile {
        self.offset = Offset::Own;
        self
    }

    /// An owned duplicate of a persistent standard output descriptor, with
    /// independent logical positions. It holds no writes: SAY and trace
    /// output write to the same descriptor.
    pub fn standard_output(file: std::fs::File) -> OpenFile {
        Self::new(file, 1, false, false)
    }

    /// Writes standard output at its shared descriptor offset and updates this
    /// stream's logical write position.
    pub fn write_standard_output(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        self.file.write_all(bytes)?;
        self.write_position = self.offset().cast_signed() + 1;
        Ok(())
    }

    /// Moves standard output to byte `offset`, where the next write lands,
    /// whichever stream on the descriptor makes it. Held writes are in the
    /// file before.
    pub fn move_standard_output(&mut self, offset: u64) -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom};
        self.flushed().seek(SeekFrom::Start(offset))?;
        self.held_at = offset;
        Ok(())
    }

    /// The descriptor as it stands, the writes still held, and the byte offset
    /// at which the stream expects them to land: for looking at both without
    /// writing any.
    pub fn with_held(&mut self) -> (&mut std::fs::File, u64, &[u8]) {
        (&mut self.file, self.held_at, &self.held)
    }

    /// The descriptor as it stands, without the writes still held: for its
    /// type, its number and its size where held writes cannot matter.
    pub fn file(&self) -> &std::fs::File {
        &self.file
    }

    /// The descriptor for someone who then uses its offset too: each later
    /// read moves it.
    pub fn share(&mut self) -> &std::fs::File {
        self.settle_offset();
        self.offset = Offset::Shared;
        &self.file
    }

    /// The descriptor once the held writes are in it, for anything that reads
    /// or positions it. It stands at [`OpenFile::offset`]. Where the held writes
    /// can't be written they stay held, for the next [`OpenFile::flush`] to
    /// report, and the file is as it stands.
    pub fn flushed(&mut self) -> &mut std::fs::File {
        self.written();
        self.settle_offset();
        &mut self.file
    }

    /// The descriptor once the held writes are in it, for its size and the
    /// rest of its metadata alone: its offset can be another than
    /// [`OpenFile::offset`]. Where the held writes can't be written they stay
    /// held, as [`OpenFile::flushed`] leaves them.
    pub fn written(&mut self) -> &std::fs::File {
        let _ = self.flush();
        &self.file
    }

    /// Fills `buffer` from byte `offset` of a persistent stream, and answers
    /// how many bytes the file had for it. The held writes are in the file
    /// before, unless they can't be written, as for [`OpenFile::flushed`]. A
    /// short read that holds the byte `until` ends the window.
    ///
    /// Where nobody else uses the descriptor's offset, this makes no seek:
    /// [`OpenFile::offset`] answers the end of what was read, and
    /// [`OpenFile::flushed`] moves the descriptor there.
    pub fn read_window(
        &mut self,
        offset: u64,
        buffer: &mut [u8],
        until: Option<u8>,
    ) -> std::io::Result<usize> {
        use std::io::{Seek, SeekFrom};
        self.written();
        // Writes that are still held need `held_at` for the place they land at.
        if self.offset == Offset::Shared || !self.held.is_empty() {
            self.file.seek(SeekFrom::Start(offset))?;
            return fill(&mut self.file, buffer, until);
        }
        let mut reader = ReaderAt {
            file: &self.file,
            offset,
        };
        let filled = fill(&mut reader, buffer, until);
        self.held_at = reader.offset;
        self.offset = Offset::Owed;
        filled
    }

    /// Moves the descriptor to where the reads at a position would have left
    /// it, had they moved it.
    fn settle_offset(&mut self) {
        use std::io::{Seek, SeekFrom};
        if self.offset == Offset::Owed {
            let _ = self.file.seek(SeekFrom::Start(self.held_at));
            self.offset = Offset::Own;
        }
    }

    /// The size the file has once the held writes are in it, without
    /// writing them.
    pub fn size(&self) -> u64 {
        let size = self.file.metadata().map_or(0, |meta| meta.len());
        match self.held.is_empty() || self.transient {
            true => size,
            false => size.max(self.held_at + u64::cast_from(self.held.len())),
        }
    }

    /// The descriptor's byte offset as the stream sees it: past the held
    /// writes, which have not moved the descriptor yet, or behind the last
    /// read that didn't move it.
    pub fn offset(&mut self) -> u64 {
        use std::io::Seek;
        if self.offset == Offset::Owed {
            return self.held_at;
        }
        match self.held.is_empty() || self.transient {
            true => self.file.stream_position().unwrap_or(0),
            false => self.held_at + u64::cast_from(self.held.len()),
        }
    }

    /// Writes the held bytes. Those that a write that fails has not written
    /// stay held.
    pub fn flush(&mut self) -> std::io::Result<()> {
        if self.held.is_empty() {
            return Ok(());
        }
        let mut held = std::mem::take(&mut self.held);
        let (written, result) = self.write_through(self.held_at, &held);
        self.held_at += u64::cast_from(written);
        if result.is_err() {
            held.drain(..written);
            self.held = held;
        }
        result
    }

    /// Writes the held bytes for the last time: those that can't be written
    /// are lost.
    pub fn finish(&mut self) -> std::io::Result<()> {
        let result = self.flush();
        self.held.clear();
        result
    }

    /// Writes `bytes` at byte offset `offset` (where the file stands, on a
    /// transient stream): held while they follow
    /// on from the held bytes and fit, written in buffer-sized pieces as the
    /// buffer fills, and written at once, after the held bytes, when they
    /// are more than a buffer holds. Where that fails none of `bytes` is held,
    /// so the program can write them again.
    pub fn write(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.settle_offset();
        if self.buffering == WriteBuffering::None {
            return self.write_through(offset, bytes).1;
        }
        let follows = self.transient || self.held_at + u64::cast_from(self.held.len()) == offset;
        if !follows || bytes.len() > STREAM_BUFFER {
            self.flush()?;
        }
        if bytes.len() > STREAM_BUFFER {
            return self.write_through(offset, bytes).1;
        }
        if self.held.is_empty() {
            self.held_at = offset;
        }
        let mut rest = bytes;
        while !rest.is_empty() {
            if self.held.len() == STREAM_BUFFER
                && let Err(error) = self.flush()
            {
                let added = bytes.len() - rest.len();
                self.held.truncate(self.held.len().saturating_sub(added));
                return Err(error);
            }
            let take = rest.len().min(STREAM_BUFFER - self.held.len());
            self.held.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        Ok(())
    }

    /// Writes `bytes` to the file, and answers how many of them it took.
    fn write_through(&mut self, offset: u64, bytes: &[u8]) -> (usize, std::io::Result<()>) {
        use std::io::{Error, ErrorKind, Seek, SeekFrom, Write};
        if !self.transient
            && let Err(error) = self.file.seek(SeekFrom::Start(offset))
        {
            return (0, Err(error));
        }
        let mut written = 0;
        while written < bytes.len() {
            match self.file.write(&bytes[written..]) {
                Ok(0) => return (written, Err(Error::from(ErrorKind::WriteZero))),
                Ok(count) => written += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return (written, Err(error)),
            }
        }
        (written, Ok(()))
    }
}

/// Reads a file from byte `offset` on, wherever its descriptor stands. On
/// Windows, unlike on Unix-like systems, that moves the descriptor.
struct ReaderAt<'f> {
    file: &'f std::fs::File,
    offset: u64,
}

impl std::io::Read for ReaderAt<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        let count = std::os::unix::fs::FileExt::read_at(self.file, buffer, self.offset)?;
        #[cfg(windows)]
        let count = std::os::windows::fs::FileExt::seek_read(self.file, buffer, self.offset)?;
        self.offset += u64::cast_from(count);
        Ok(count)
    }
}

/// Read into a bounded window, returning the bytes filled.
/// Retry interruptions and keep reading after a positive short read, unless it
/// holds the byte `until`.
fn fill(
    file: &mut impl std::io::Read,
    buffer: &mut [u8],
    until: Option<u8>,
) -> std::io::Result<usize> {
    use std::io::ErrorKind;
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => {
                let read = filled..filled + count;
                filled += count;
                if filled < buffer.len() && until.is_some_and(|end| buffer[read].contains(&end)) {
                    break;
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// Writes what is held, except while a panic unwinds: a crash loses held
/// writes.
impl Drop for OpenFile {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = self.flush();
        }
    }
}

impl OpenFile {
    /// Keeps `bytes` for the next read, ahead of any it already keeps and of a
    /// byte a look for data took, which comes after them.
    pub fn keep_unread(&mut self, mut bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let unread = &mut self.rare.get_or_insert_default().unread;
        bytes.append(unread);
        *unread = bytes;
    }

    /// Whether bytes are kept for the next read.
    pub fn has_unread(&self) -> bool {
        self.rare
            .as_ref()
            .is_some_and(|rare| !rare.unread.is_empty())
    }

    /// Up to `len` of the bytes kept for the next read, which they no longer
    /// wait for.
    pub fn take_unread(&mut self, len: usize) -> Vec<u8> {
        let Some(rare) = &mut self.rare else {
            return Vec::new();
        };
        rare.unread.drain(..len.min(rare.unread.len())).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, ErrorKind, Read};

    use super::fill;

    /// A read behind a write that failed leaves the held bytes where they are
    /// to land.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_window_keeps_the_place_of_writes_that_stay_held() {
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .open("/dev/full")
            .unwrap();
        let mut open = super::OpenFile::new(file, 1, false, true).with_own_offset();
        open.write(10, b"abc").unwrap();
        let mut window = [b'!'; 4];
        assert_eq!(open.read_window(2, &mut window, None).unwrap(), 4);
        assert_eq!(window, [0; 4]);
        assert_eq!(open.offset(), 13);
        let (_, held_at, held) = open.with_held();
        assert_eq!((held_at, held), (10, b"abc".as_slice()));
        assert!(open.flush().is_err());
        assert!(open.finish().is_err());
        assert!(open.flush().is_ok());
    }

    /// A real EOF (not a positive short read or EINTR) ends a partial window.
    #[test]
    fn a_window_fills_across_short_reads_and_interrupts() {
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

        let mut file = Scripted(0);
        let mut chunk = [b'!'; 5];
        assert_eq!(fill(&mut file, &mut chunk, None).unwrap(), 3);
        assert_eq!(&chunk, b"abc!!");
        assert_eq!(file.0, 5);
    }

    /// The reads go on after a short read without the wanted byte, and end
    /// with the one that holds it.
    #[test]
    fn a_window_ends_with_the_short_read_that_holds_the_wanted_byte() {
        struct Pieces<'p>(&'p [&'p [u8]], usize);

        impl Read for Pieces<'_> {
            fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
                let piece = self.0.get(self.1).copied().unwrap_or_default();
                self.1 += 1;
                dst[..piece.len()].copy_from_slice(piece);
                Ok(piece.len())
            }
        }

        for (until, filled, reads) in [(Some(b'\n'), 4, 2), (Some(b'!'), 5, 4), (None, 5, 4)] {
            let mut file = Pieces(&[b"ab", b"\nc", b"d"], 0);
            let mut chunk = [0; 8];
            assert_eq!(fill(&mut file, &mut chunk, until).unwrap(), filled);
            assert_eq!(&chunk[..filled], &b"ab\ncd"[..filled]);
            assert_eq!(file.1, reads, "{until:?}");
        }
    }
}

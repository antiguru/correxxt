use correxxt_cast::CastFrom;

/// How many written bytes a buffered stream holds before it writes them: the
/// default buffer size.
pub const STREAM_BUFFER: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteBuffering {
    None,
    Positioned,
    StandardFirstWrite,
    Standard,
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
    /// Bytes that a read took and did not answer wait for the next read, which
    /// returns them first: the part of a line that a LINEIN had read when a
    /// signal ended its wait. [`OpenFile::keep_unread`] holds them.
    Unread,
}

/// The bytes of the streams whose lookahead is [`Lookahead::Unread`], by
/// descriptor. They are kept outside the stream's state, which has no room
/// for them (the size assertion on `StreamState`), and are rare.
static UNREAD: std::sync::Mutex<Vec<(u64, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());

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
/// from then on. A drop writes what is left.
#[derive(Debug)]
pub struct OpenFile {
    file: std::fs::File,
    /// Written bytes the file does not hold yet, which land at byte offset
    /// `held_at` (where the file stands, on a transient stream or standard
    /// output). Standard output retains `held_at` as its buffered position.
    held: Vec<u8>,
    held_at: u64,
    buffering: WriteBuffering,
    pub read_position: i64,
    pub write_position: i64,
    /// What the last look for data on a transient stream left for the next
    /// read.
    pub lookahead: Lookahead,
    pub transient: bool,
    /// A character position and the line it lies in, from the last line
    /// operation. Any write landing before the position drops it, so it is
    /// always what a count from the start would answer.
    pub line_mark: Option<(i64, i64)>,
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

    /// Drops the held line count.
    pub fn drop_line_total(&mut self) {
        self.line_total_size = Self::NO_TOTAL;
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
            buffering: if buffered {
                WriteBuffering::Positioned
            } else {
                WriteBuffering::None
            },
            read_position: 1,
            write_position,
            lookahead: Lookahead::Nothing,
            transient,
            line_mark: None,
            line_total: 0,
            line_total_size: Self::NO_TOTAL,
            line_mark_digest: None,
            line_total_digest: None,
        }
    }

    /// An owned duplicate of a persistent standard output descriptor, with
    /// independent logical positions and a buffer written at the shared offset.
    pub fn standard_output(file: std::fs::File, buffered: bool) -> OpenFile {
        let mut open = Self::new(file, 1, false, false);
        open.reopen_standard_output(buffered);
        open
    }

    /// Reopens already flushed standard output with its retained positions.
    pub fn reopen_standard_output(&mut self, buffered: bool) {
        debug_assert!(self.held.is_empty());
        self.buffering = if buffered {
            WriteBuffering::StandardFirstWrite
        } else {
            WriteBuffering::None
        };
    }

    /// Writes standard output at its shared descriptor offset and updates this
    /// stream's logical write position, without seeking on subsequent flushes.
    pub fn write_standard_output(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        if self.buffering == WriteBuffering::None {
            self.file.write_all(bytes)?;
        } else {
            if self.buffering == WriteBuffering::StandardFirstWrite && !bytes.is_empty() {
                // SysFile switches its first buffered write from its cached
                // read position. Later flushes follow the shared descriptor.
                self.file.seek(SeekFrom::Start(self.held_at))?;
                self.buffering = WriteBuffering::Standard;
            }
            self.write(self.held_at + u64::cast_from(self.held.len()), bytes)?;
        }
        self.write_position = self.offset().cast_signed() + 1;
        Ok(())
    }

    /// The descriptor as it stands, without the writes still held: for its
    /// type, its number and its size where held writes cannot matter.
    pub fn file(&self) -> &std::fs::File {
        &self.file
    }

    /// The descriptor once the held writes are in it, for anything that reads,
    /// measures or positions it. A failed write is dropped here, as a flush
    /// from a read drops it.
    pub fn flushed(&mut self) -> &mut std::fs::File {
        let _ = self.flush();
        &mut self.file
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
    /// writes, which have not moved the descriptor yet.
    pub fn offset(&mut self) -> u64 {
        use std::io::Seek;
        if self.buffering == WriteBuffering::StandardFirstWrite {
            return self.held_at;
        }
        match self.held.is_empty() || self.transient {
            true => self.file.stream_position().unwrap_or(0),
            false => self.held_at + u64::cast_from(self.held.len()),
        }
    }

    /// Writes the held bytes.
    pub fn flush(&mut self) -> std::io::Result<()> {
        if self.held.is_empty() {
            return Ok(());
        }
        let held = std::mem::take(&mut self.held);
        self.write_through(self.held_at, &held)
    }

    /// Writes `bytes` at byte offset `offset` (where the file stands, on a
    /// transient stream), as `SysFile::write` does: held while they follow
    /// on from the held bytes and fit, written in buffer-sized pieces as the
    /// buffer fills, and written at once, after the held bytes, when they
    /// are more than a buffer holds.
    pub fn write(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        if self.buffering == WriteBuffering::None {
            return self.write_through(offset, bytes);
        }
        let follows = self.transient || self.held_at + u64::cast_from(self.held.len()) == offset;
        if !follows || bytes.len() > STREAM_BUFFER {
            self.flush()?;
        }
        if bytes.len() > STREAM_BUFFER {
            return self.write_through(offset, bytes);
        }
        if self.held.is_empty() {
            self.held_at = offset;
        }
        let mut rest = bytes;
        while !rest.is_empty() {
            if self.held.len() == STREAM_BUFFER {
                let at = self.held_at + u64::cast_from(STREAM_BUFFER);
                self.flush()?;
                self.held_at = at;
            }
            let take = rest.len().min(STREAM_BUFFER - self.held.len());
            self.held.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        Ok(())
    }

    fn write_through(&mut self, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        let standard = matches!(
            self.buffering,
            WriteBuffering::Standard | WriteBuffering::StandardFirstWrite
        );
        if !self.transient && !standard {
            self.file.seek(SeekFrom::Start(offset))?;
        }
        self.file.write_all(bytes)?;
        if standard {
            self.held_at += u64::cast_from(bytes.len());
        }
        Ok(())
    }
}

/// Writes what is held, except while a panic unwinds: a crash loses held
/// writes. Bytes kept unread are dropped with the stream.
impl Drop for OpenFile {
    fn drop(&mut self) {
        if self.lookahead == Lookahead::Unread {
            let key = self.unread_key();
            unread_table().retain(|(held, _)| *held != key);
        }
        if !std::thread::panicking() {
            let _ = self.flush();
        }
    }
}

/// The table of unread bytes, whatever a panic left it.
fn unread_table() -> std::sync::MutexGuard<'static, Vec<(u64, Vec<u8>)>> {
    UNREAD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl OpenFile {
    /// The descriptor that keys this stream's unread bytes.
    fn unread_key(&self) -> u64 {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd as _;
            u64::from(self.file.as_raw_fd().cast_unsigned())
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle as _;
            u64::cast_from(self.file.as_raw_handle().addr())
        }
    }

    /// Keeps `bytes` for the next read, ahead of any it already keeps.
    pub fn keep_unread(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let key = self.unread_key();
        let mut table = unread_table();
        if self.lookahead == Lookahead::Unread
            && let Some((_, held)) = table.iter_mut().find(|(owner, _)| *owner == key)
        {
            held.splice(0..0, bytes);
            return;
        }
        table.retain(|(owner, _)| *owner != key);
        table.push((key, bytes));
        self.lookahead = Lookahead::Unread;
    }

    /// Up to `len` of the bytes kept for the next read, which they no longer
    /// wait for.
    pub fn take_unread(&mut self, len: usize) -> Vec<u8> {
        if self.lookahead != Lookahead::Unread {
            return Vec::new();
        }
        let key = self.unread_key();
        let mut table = unread_table();
        let Some(at) = table.iter().position(|(owner, _)| *owner == key) else {
            self.lookahead = Lookahead::Nothing;
            return Vec::new();
        };
        let held = &mut table[at].1;
        let take = len.min(held.len());
        let taken: Vec<u8> = held.drain(..take).collect();
        if held.is_empty() {
            table.swap_remove(at);
            self.lookahead = Lookahead::Nothing;
        }
        taken
    }
}

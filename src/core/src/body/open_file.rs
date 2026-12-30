use correxxt_cast::CastFrom;

/// How many written bytes a buffered stream holds before it writes them: the
/// default buffer size.
pub const STREAM_BUFFER: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteBuffering {
    None,
    Positioned,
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

/// The part of an open stream that a stream has only once an operation needs
/// it ([`OpenFile::rare`]).
#[derive(Debug, Default)]
struct Rare {
    /// Bytes that a read took and did not answer, which the next read of a
    /// transient stream returns first, ahead of the byte in `lookahead`: the
    /// part of a line that a LINEIN had read when a signal ended its wait.
    /// [`OpenFile::keep_unread`] keeps them.
    unread: Vec<u8>,
    /// See [`OpenFile::walk_mark`].
    walk_mark: Option<(i64, i64)>,
    /// The byte offset where the descriptor belongs and has yet to be put
    /// ([`OpenFile::leave_at`]).
    pending_offset: Option<u64>,
    /// The write position at a fork, or after the last write since: a write from there lands
    /// where the descriptor stands, which the processes share ([`OpenFile::before_fork`]).
    follows: Option<i64>,
    /// See [`OpenFile::stop_writes_on`].
    stop: Option<WriteStop>,
}

/// Whether a write that the system breaks off, or ends short, is to stop there
/// ([`OpenFile::stop_writes_on`]), asked of the file it writes each time.
#[derive(Clone)]
pub struct WriteStop(pub std::sync::Arc<dyn Fn(&std::fs::File) -> bool + Send + Sync>);

impl std::fmt::Debug for WriteStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WriteStop")
    }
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
///
/// The descriptor's own offset is what `QUERY POSITION SYS` tells. A read
/// of a line ([`OpenFile::read_window`]) and the line operations leave it where
/// [`OpenFile::leave_at`] says, which moves it only once someone else can see it
/// ([`OpenFile::share`]) or uses the descriptor ([`OpenFile::flushed`]).
#[derive(Debug)]
pub struct OpenFile {
    file: std::fs::File,
    /// Written bytes the file does not hold yet, which land at byte offset
    /// `held_at` (where the file stands, on a transient stream).
    held: Vec<u8>,
    held_at: u64,
    /// Whether someone else can see the descriptor's own offset, so that the
    /// descriptor has to be where it belongs at any time ([`OpenFile::share`]).
    shares_offset: bool,
    buffering: WriteBuffering,
    pub read_position: i64,
    pub write_position: i64,
    /// What the last look for data on a transient stream left for the next
    /// read.
    pub lookahead: Lookahead,
    pub transient: bool,
    /// What not every stream has, behind a thin pointer that keeps the stream's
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

    /// The position where the last walk over the file's lines ended and the
    /// line it lies in, if nothing was written at or before it since. The next
    /// walk counts as one from here, whatever it reads, for the place where it
    /// leaves the descriptor. Unlike the line mark, no read of a stream moves it,
    /// though one of a redirected standard input does, and no line number that a
    /// program sees comes from it.
    pub fn walk_mark(&self) -> Option<(i64, i64)> {
        self.rare.as_ref().and_then(|rare| rare.walk_mark)
    }

    /// Holds `mark` as the walk mark, or drops it for `None`.
    pub fn set_walk_mark(&mut self, mark: Option<(i64, i64)>) {
        if mark.is_some() || self.walk_mark().is_some() {
            self.rare.get_or_insert_default().walk_mark = mark;
        }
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
            shares_offset: true,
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
    /// uses, so that [`OpenFile::leave_at`] needn't move it.
    pub fn with_own_offset(mut self) -> OpenFile {
        self.shares_offset = false;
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

    /// Has the file hold all that was written before the process forks, which would otherwise
    /// write it twice. What both processes write from now on follows on from each other's, as
    /// where they inherit standard output.
    pub fn before_fork(&mut self, writes: bool) {
        use std::io::{Seek, SeekFrom};
        let _ = self.flush();
        self.share();
        if writes && !self.transient {
            let at = u64::try_from(self.write_position.saturating_sub(1)).unwrap_or(0);
            let _ = self.file.seek(SeekFrom::Start(at));
            // So that a read leaves the place alone where the other's writes land.
            self.shares_offset = false;
            self.buffering = WriteBuffering::None;
            self.rare.get_or_insert_default().follows = Some(self.write_position);
        }
    }

    /// Where a write from `position` lands: where the descriptor stands, if nothing moved the
    /// position since the fork ([`OpenFile::before_fork`]).
    pub fn lands(&self, position: i64) -> i64 {
        use std::io::Seek;
        match self.rare.as_ref().and_then(|rare| rare.follows) {
            Some(follows) if follows == position => (&self.file)
                .stream_position()
                .map_or(position, |at| at.cast_signed() + 1),
            _ => position,
        }
    }

    /// Notes that a write left the write position at `position`.
    pub fn wrote_to(&mut self, position: i64) {
        self.write_position = position;
        if let Some(rare) = &mut self.rare
            && rare.follows.is_some()
        {
            rare.follows = Some(position);
        }
    }

    /// The descriptor for someone who then uses its offset too, as another
    /// descriptor that shares it or a program that knows its number can: from now
    /// on it is always where it belongs.
    pub fn share(&mut self) -> &std::fs::File {
        self.settle_offset();
        self.shares_offset = true;
        &self.file
    }

    /// The descriptor once the held writes are in it, for anything that reads
    /// or positions it. It is where the stream's last operation left it. Where
    /// the held writes can't be written they stay held, for the next
    /// [`OpenFile::flush`] to report, and the file is as it stands.
    pub fn flushed(&mut self) -> &mut std::fs::File {
        self.written();
        self.settle_offset();
        &mut self.file
    }

    /// [`OpenFile::flushed`] for a caller that seeks to an offset of its own
    /// before anything else, so that the descriptor need not be put where the
    /// last operation left it.
    pub fn flushed_to_seek(&mut self) -> &mut std::fs::File {
        self.written();
        self.take_pending_offset();
        &mut self.file
    }

    /// The descriptor once the held writes are in it, for its size and the
    /// rest of its metadata alone: it can stand elsewhere than at
    /// [`OpenFile::place`]. Where the held writes can't be written they stay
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
    /// The descriptor is left at the end of what was read. Where nobody else
    /// uses its offset, this makes no seek ([`OpenFile::leave_at`]).
    pub fn read_window(
        &mut self,
        offset: u64,
        buffer: &mut [u8],
        until: Option<u8>,
    ) -> std::io::Result<usize> {
        use std::io::{Seek, SeekFrom};
        self.written();
        if self.shares_offset {
            self.file.seek(SeekFrom::Start(offset))?;
            return fill(&mut self.file, buffer, until);
        }
        let mut reader = ReaderAt {
            file: &self.file,
            offset,
        };
        let filled = fill(&mut reader, buffer, until);
        let end = reader.offset;
        self.leave_at(end);
        filled
    }

    /// Leaves the descriptor at byte offset `offset`, once anything looks where
    /// it is, or at once where someone else uses its offset. So a loop that
    /// reads lines or counts them makes no system call for a place that nobody
    /// asks about.
    pub fn leave_at(&mut self, offset: u64) {
        self.rare.get_or_insert_default().pending_offset = Some(offset);
        if self.shares_offset {
            self.settle_offset();
        }
    }

    /// The byte offset where the stream's last operation left the descriptor,
    /// whether or not it has been put there. Writes that are still held don't
    /// count, unlike for [`OpenFile::offset`].
    pub fn place(&mut self) -> u64 {
        use std::io::Seek;
        let pending = self.rare.as_ref().and_then(|rare| rare.pending_offset);
        pending.unwrap_or_else(|| self.file.stream_position().unwrap_or(0))
    }

    /// Puts the descriptor where [`OpenFile::leave_at`] said, if it isn't there
    /// yet.
    fn settle_offset(&mut self) {
        use std::io::{Seek, SeekFrom};
        if let Some(offset) = self.take_pending_offset() {
            // Always taken: the offset is in the file, one where the descriptor
            // was, or the end of a read at a position that the system took.
            let _ = self.file.seek(SeekFrom::Start(offset));
        }
    }

    /// What [`OpenFile::leave_at`] said, if the descriptor isn't there yet. It is
    /// forgotten, as the caller moves the descriptor.
    fn take_pending_offset(&mut self) -> Option<u64> {
        self.rare.as_mut()?.pending_offset.take()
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
    /// writes, which have not moved the descriptor yet, or else at its
    /// [`OpenFile::place`].
    pub fn offset(&mut self) -> u64 {
        match self.held.is_empty() || self.transient {
            true => self.place(),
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

    /// Has a write that the system breaks off, or ends short, stop where `stop` answers true for
    /// the file, failing with [`std::io::ErrorKind::Interrupted`], where it would otherwise go on
    /// with the rest; `None` takes that back. A halt on another thread has `stop` answer true
    /// where the file takes nothing more, and then signals the thread that writes, so that a
    /// write that waits for room in a pipe ends.
    pub fn stop_writes_on(&mut self, stop: Option<WriteStop>) {
        if stop.is_some() || self.rare.is_some() {
            self.rare.get_or_insert_default().stop = stop;
        }
    }

    /// Whether a write is to stop ([`OpenFile::stop_writes_on`]).
    fn stopping(&self) -> bool {
        self.rare
            .as_ref()
            .and_then(|rare| rare.stop.as_ref())
            .is_some_and(|stop| (stop.0)(&self.file))
    }

    /// Writes `bytes` to the file, and answers how many of them it took.
    fn write_through(&mut self, offset: u64, bytes: &[u8]) -> (usize, std::io::Result<()>) {
        use std::io::{Error, ErrorKind, Seek, SeekFrom, Write};
        if !self.transient
            && let Err(error) = self.file.seek(SeekFrom::Start(offset))
        {
            return (0, Err(error));
        }
        self.take_pending_offset();
        let mut written = 0;
        while written < bytes.len() {
            match self.file.write(&bytes[written..]) {
                Ok(0) => return (written, Err(Error::from(ErrorKind::WriteZero))),
                Ok(count) => {
                    written += count;
                    // A write the system ended short goes on with the rest, unless it is to stop.
                    if written < bytes.len() && self.stopping() {
                        return (written, Err(Error::from(ErrorKind::Interrupted)));
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {
                    if self.stopping() {
                        return (written, Err(error));
                    }
                }
                Err(error) => return (written, Err(error)),
            }
        }
        (written, Ok(()))
    }
}

/// Reads a file from byte `offset` on, wherever its descriptor stands. On
/// Windows and WebAssembly, unlike on Unix-like systems, that moves the
/// descriptor.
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
        #[cfg(target_family = "wasm")]
        let count = {
            use std::io::Seek;
            let mut file = self.file;
            file.seek(std::io::SeekFrom::Start(self.offset))?;
            file.read(buffer)?
        };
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

    /// The place where a read left the descriptor and the one where held writes
    /// land are two: neither moves the other, whichever is asked for first.
    #[test]
    fn a_place_not_set_yet_and_held_writes_keep_apart() {
        use std::io::Seek;

        let path = std::env::temp_dir().join(format!("correxxt-place-held-{}", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut open = super::OpenFile::new(file, 1, false, true).with_own_offset();
        let mut window = [0; 4];
        assert_eq!(open.read_window(2, &mut window, None).unwrap(), 4);
        open.write(8, b"abc").unwrap();
        assert_eq!((open.offset(), open.place()), (11, 6));
        assert_eq!(open.share().stream_position().unwrap(), 6);
        assert_eq!((open.offset(), open.place()), (11, 6));
        assert_eq!(std::fs::read(&path).unwrap(), b"0123456789");
        open.flush().unwrap();
        assert_eq!((open.offset(), open.place()), (11, 11));
        assert_eq!(std::fs::read(&path).unwrap(), b"01234567abc");
        drop(open);
        std::fs::remove_file(path).unwrap();
    }

    /// Writes that the file doesn't take move the descriptor to where they
    /// were to land, and a read after that to its own end.
    #[test]
    fn a_read_behind_writes_that_stay_held_has_a_place_of_its_own() {
        let path =
            std::env::temp_dir().join(format!("correxxt-place-stays-{}", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut open = super::OpenFile::new(file, 1, false, true).with_own_offset();
        let mut window = [0; 4];
        assert_eq!(open.read_window(2, &mut window, None).unwrap(), 4);
        open.write(8, b"abc").unwrap();
        assert!(open.flush().is_err());
        assert_eq!((open.offset(), open.place()), (11, 8));
        assert_eq!(open.read_window(1, &mut window, None).unwrap(), 4);
        assert_eq!((open.offset(), open.place()), (11, 5));
        assert!(open.finish().is_err());
        assert_eq!((open.offset(), open.place()), (8, 8));
        drop(open);
        std::fs::remove_file(path).unwrap();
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

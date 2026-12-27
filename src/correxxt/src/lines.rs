//! Line positions of a text file: the line walkers and the line mark and
//! count on an [`correxxt_core::OpenFile`], shared by the stream class and the
//! file console. Also the incremental line search of live inputs.

/// How much of a file one read asks the system for.
use correxxt_cast::CastFrom;

pub(crate) const CHUNK: usize = 4096;

/// Full-file debug oracles are expensive even with a cached mark: re-running
/// them on every query makes a linear walk quadratic. Keep the checks on
/// small files, where exhaustive validation costs at most this much per query.
const DEBUG_CHECK_BYTES: u64 = 64 * 1024;

#[cfg(test)]
thread_local! {
    static FILE_READ_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How often [`size_of`] has asked for a file's size.
    static SIZE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What this thread has done so far: the bytes that [`read_from`] has read,
/// and how often [`size_of`] has asked for a size.
#[cfg(test)]
pub(crate) fn file_work() -> (usize, usize) {
    (
        FILE_READ_BYTES.with(std::cell::Cell::get),
        SIZE_READS.with(std::cell::Cell::get),
    )
}

/// A search for the first newline in an unread byte buffer. The prefix
/// before `next` contains no newline; appending bytes does not invalidate it.
/// The owner must call `consume` whenever it removes a prefix.
#[derive(Debug, Default)]
pub(crate) struct LineScan {
    next: usize,
    #[cfg(test)]
    pub(crate) scanned: usize,
}

impl LineScan {
    pub(crate) fn find(&mut self, unread: &[u8]) -> Option<usize> {
        let tail = &unread[self.next..];
        let found = tail.iter().position(|byte| *byte == b'\n');
        #[cfg(test)]
        {
            self.scanned += found.map_or(tail.len(), |at| at + 1);
        }
        self.next += found.unwrap_or(tail.len());
        found.map(|_| self.next)
    }

    pub(crate) fn consume(&mut self, count: usize) {
        self.next = self.next.saturating_sub(count);
    }
}

/// A validated positive argument as a character position. The validator
/// answers `u64` because it rejects zero and everything below it; the
/// positions it feeds are signed because a later seek can drive them
/// negative.
pub(crate) fn as_position(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// A count of things held in memory -- bytes read or written, or the lines
/// among them -- as a position offset. A count in memory is at most
/// `isize::MAX`, which an `i64` holds on every target.
pub(crate) fn memory_count(count: usize) -> i64 {
    i64::try_from(count).expect("a count in memory is at most isize::MAX")
}

/// A logical character position as a file offset. A position below 1 is not a
/// legal offset -- a `SEEK` can drive one negative and `lseek` fails there --
/// so it clamps, and the read or write then finds nothing.
pub(crate) fn offset_of(position: i64) -> u64 {
    u64::try_from(position).unwrap_or(0)
}

fn seek_to_position(file: &mut impl std::io::Seek, position: u64) -> std::io::Result<()> {
    file.seek(std::io::SeekFrom::Start(position.saturating_sub(1)))?;
    Ok(())
}

/// Bytes from `position` (1-based), stopping at the end of the file.
pub(crate) fn read_from(
    file: &mut std::fs::File,
    position: u64,
    len: usize,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    seek_to_position(file, position)?;
    // Grown as bytes arrive, so a count past the end allocates no more than
    // the file holds.
    let mut out = Vec::new();
    file.take(u64::try_from(len).unwrap_or(u64::MAX))
        .read_to_end(&mut out)?;
    #[cfg(test)]
    FILE_READ_BYTES.with(|bytes| bytes.set(bytes.get() + out.len()));
    Ok(out)
}

/// Read into a bounded window at a 1-based position, returning the bytes filled.
/// Retry interruptions and keep reading after a positive short read.
pub(crate) fn read_into(
    file: &mut (impl std::io::Read + std::io::Seek),
    position: u64,
    buffer: &mut [u8],
) -> std::io::Result<usize> {
    use std::io::ErrorKind;
    seek_to_position(file, position)?;
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// The lines from `position` to the end, counted as follows: an unterminated
/// final line counts.
pub(crate) fn count_lines_from(file: &mut std::fs::File, position: u64) -> std::io::Result<u64> {
    let mut count = 0;
    let mut at = position;
    let mut last = None;
    loop {
        // An empty read ends the count, whatever the sizes of the reads before
        // it: a full chunk can be the last one.
        let chunk = read_from(file, at, CHUNK)?;
        let Some(byte) = chunk.last() else {
            // A tail with no newline after the last one is a line of its own.
            return Ok(count + u64::from(last.is_some_and(|byte| byte != b'\n')));
        };
        last = Some(*byte);
        count += u64::cast_from(chunk.iter().filter(|byte| **byte == b'\n').count());
        at += u64::cast_from(chunk.len());
    }
}

/// The file's size, or 0 when it cannot be stat'd.
pub(crate) fn size_of(file: &std::fs::File) -> u64 {
    #[cfg(test)]
    SIZE_READS.with(|reads| reads.set(reads.get() + 1));
    file.metadata().map_or(0, |meta| meta.len())
}

/// The byte offset where a walk over the lines up to character `position`,
/// which is not past the end of the file, leaves the descriptor: at that
/// character. `None` for a walk that starts there and so reads nothing.
///
/// `QUERY POSITION SYS` tells this offset. The walk is the one from the walk
/// mark ([`correxxt_core::OpenFile::walk_mark`]) and not the one made, which
/// starts at the line mark: how many of the lines the stream has already seen
/// go by, and what a debug build checks, are not to show in the answer.
fn walk_end(open: &correxxt_core::OpenFile, position: i64) -> Option<u64> {
    let from = match open.walk_mark() {
        Some((mark, _)) if mark <= position => mark,
        _ => 1,
    };
    (from != position).then(|| offset_of(position) - 1)
}

/// The byte offset where a walk to the start of a line, at character `at`,
/// leaves the descriptor: behind the pieces of `CHUNK` bytes from `from` on that
/// it reads until one holds the line end before `at`. The last piece can be
/// short, as the file has `size` bytes.
fn chunks_end(from: i64, at: i64, size: u64) -> u64 {
    let start = offset_of(from) - 1;
    let chunk = u64::cast_from(CHUNK);
    let read = (offset_of(at) - 1 - start).div_ceil(chunk) * chunk;
    (start + read).min(size)
}

/// What `work` answers, with the descriptor left at byte offset `offset`, or
/// where it was for `None`, wherever `work` moves it. After a read that fails
/// the descriptor stays where that read was to start.
fn leaving_at<T>(
    open: &mut correxxt_core::OpenFile,
    offset: Option<u64>,
    work: impl FnOnce(&mut correxxt_core::OpenFile) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let offset = offset.unwrap_or_else(|| open.offset());
    let answer = work(open)?;
    open.leave_at(offset);
    Ok(answer)
}

/// The line of character `position` where both marks lie at it, so that its
/// walk neither reads nor moves anything. A debug build has none, as it checks
/// the line mark.
fn line_at_hand(open: &correxxt_core::OpenFile, position: i64) -> Option<i64> {
    if cfg!(debug_assertions) || walk_end(open, position).is_some() {
        return None;
    }
    open.line_mark()
        .and_then(|(mark, line)| (mark == position).then_some(line))
}

/// The lines a stream holds, for a `<n` line seek: an unterminated last line
/// counts, and on a record stream a partial last record does. Like every walk
/// here it writes the stream's held writes first, whether or not it reads,
/// so a debug build's checks move nothing a release build does not.
pub(crate) fn line_count(
    open: &mut correxxt_core::OpenFile,
    record_length: u64,
) -> std::io::Result<u64> {
    let _ = open.flush();
    let size = size_of(open.file());
    if record_length > 0 {
        let whole = size.checked_div(record_length).unwrap_or(0);
        return Ok(whole + u64::from(!size.is_multiple_of(record_length)));
    }
    drop_if_resized(open, size);
    let end = counting_end(open, size);
    leaving_at(open, end, |open| text_line_count(open, size))
}

/// The byte offset where the count of the lines leaves the descriptor: the end
/// of the file, which has `size` bytes, or `None` where the count is held.
fn counting_end(open: &correxxt_core::OpenFile, size: u64) -> Option<u64> {
    open.line_total().is_none().then_some(size)
}

/// Whether the line count was made at another size than `size`, which the file
/// has now: another stream or process may have written and flushed the file
/// since.
fn resized(open: &correxxt_core::OpenFile, size: u64) -> bool {
    open.line_total_size()
        .is_some_and(|counted| counted != size)
}

/// Drops the line count, and the marks with it, of a file that is
/// [`resized`]. Such a file is counted again from its start.
fn drop_if_resized(open: &mut correxxt_core::OpenFile, size: u64) {
    if resized(open, size) {
        open.drop_line_total();
        open.set_walk_mark(None);
    }
}

/// [`line_count`] of a text stream whose file has `size` bytes, held writes
/// included.
fn text_line_count(open: &mut correxxt_core::OpenFile, size: u64) -> std::io::Result<u64> {
    drop_if_resized(open, size);
    if let Some(total) = open.line_total() {
        if cfg!(debug_assertions) && total_intact(open) {
            assert_eq!(
                Some(total),
                count_lines_from(open.flushed_to_seek(), 1).ok(),
                "the cached line count"
            );
        }
        return Ok(total);
    }
    // A mark older than the count may lie over lines that have changed since.
    open.set_line_mark(None);
    open.line_mark_digest = None;
    let total = count_lines_from(open.flushed_to_seek(), 1)?;
    hold_total(open, total, size);
    Ok(total)
}

/// Holds `total` as the line count of the file, which has `size` bytes.
fn hold_total(open: &mut correxxt_core::OpenFile, total: u64, size: u64) {
    open.set_line_total(total, size);
    if cfg!(debug_assertions) {
        open.line_total_digest = digest_before(open.flushed_to_seek(), as_position(size) + 1);
    }
}

/// Makes the line count and a line mark at `position`, which is not past the
/// end of the file, in one read of the file from its start.
fn count_around(
    open: &mut correxxt_core::OpenFile,
    position: i64,
    size: u64,
) -> std::io::Result<()> {
    open.set_line_mark(None);
    open.line_mark_digest = None;
    let after = count_lines_from(open.flushed_to_seek(), offset_of(position))?;
    let before = u64::try_from(text_line_of(open, position, size)? - 1).unwrap_or(0);
    hold_total(open, before + after, size);
    Ok(())
}

/// Counts the lines again where the count that a stream holds was made at
/// another size than its file has now, which drops the line mark too. A walk
/// that starts at the mark needs this first: [`pass_line`] has moved the mark
/// over lines that nobody has looked at since. The stream has a count
/// afterwards, so that the next change of the size is noticed as well.
fn recount_if_resized(open: &mut correxxt_core::OpenFile, size: u64) -> std::io::Result<()> {
    if resized(open, size) {
        text_line_count(open, size)?;
    }
    Ok(())
}

/// Debug builds: a digest of the bytes before character `upto`.
pub(crate) fn digest_before(file: &mut std::fs::File, upto: i64) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let len = u64::try_from(upto - 1).ok()?;
    if len > DEBUG_CHECK_BYTES {
        return None;
    }
    let bytes = read_from(file, 1, usize::try_from(len).ok()?).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    Some(hasher.finish())
}

/// Debug builds: whether the bytes the line mark was counted over are as
/// they were.
pub(crate) fn mark_intact(open: &mut correxxt_core::OpenFile) -> bool {
    match (open.line_mark(), open.line_mark_digest) {
        (Some((mark, _)), Some(digest)) => {
            digest_before(open.flushed_to_seek(), mark) == Some(digest)
        }
        _ => false,
    }
}

/// Debug builds: whether the file the line count was counted over is as it
/// was.
pub(crate) fn total_intact(open: &mut correxxt_core::OpenFile) -> bool {
    if open.line_total_digest.is_none() {
        return false;
    }
    let size = size_of(open.file());
    let end = as_position(size) + 1;
    size <= DEBUG_CHECK_BYTES
        && digest_before(open.flushed_to_seek(), end) == open.line_total_digest
}

/// Sets the line mark. In a debug build its digest is kept only when the
/// line was counted from bytes known unchanged, so a mark built on a stale
/// one is never checked.
pub(crate) fn set_mark(
    open: &mut correxxt_core::OpenFile,
    position: i64,
    line: i64,
    trusted: bool,
) {
    open.set_line_mark(Some((position, line)));
    open.line_mark_digest = if cfg!(debug_assertions) && trusted {
        digest_before(open.flushed_to_seek(), position)
    } else {
        None
    };
}

/// Moves the line mark over a line that a read has just taken: from its first
/// character read, at `from`, to the position `next` after it. Then the next
/// count reads none of that line again. `ended` says whether a line end was
/// taken with it, which puts `next` on the line after; the end of an
/// unterminated last line lies in that line.
///
/// A mark anywhere else stays, and none is made. It also stays where no line
/// count is held: only the size kept with the count shows a later use of the
/// mark that another writer has changed the file since
/// ([`recount_if_resized`]), and a count from the old mark would have read the
/// line as it is then. For the same reason a moved mark goes when the count
/// does ([`correxxt_core::OpenFile::drop_line_total`]).
pub(crate) fn pass_line(open: &mut correxxt_core::OpenFile, from: i64, next: i64, ended: bool) {
    let (Some((mark, line)), Some(size)) = (open.line_mark(), open.line_total_size()) else {
        return;
    };
    if mark != from {
        return;
    }
    let line = line + i64::from(ended);
    // The checks of a debug build read the file, and the descriptor stays
    // where the read left it.
    let read_end = cfg!(debug_assertions).then(|| open.offset());
    let trusted = cfg!(debug_assertions) && size <= DEBUG_CHECK_BYTES && mark_intact(open);
    if trusted {
        assert_eq!(
            Some(line),
            line_ends_between(open.flushed_to_seek(), 1, next)
                .ok()
                .map(|line_ends| 1 + line_ends),
            "a line mark moved over a line"
        );
    }
    set_mark(open, next, line, trusted);
    if let Some(offset) = read_end {
        open.leave_at(offset);
    }
}

/// The lines of a text stream from `position` on, which is not past its end:
/// the stream's lines less those before the one `position` lies in. `size` is
/// the size of its file, held writes included, as the caller has just
/// measured it.
pub(crate) fn lines_after(
    open: &mut correxxt_core::OpenFile,
    position: i64,
    size: u64,
) -> std::io::Result<u64> {
    drop_if_resized(open, size);
    let less_before = |total: u64, line: i64| {
        let before = u64::try_from(line - 1).unwrap_or(0);
        total.saturating_sub(before)
    };
    if let (Some(total), Some(line)) = (open.line_total(), line_at_hand(open, position)) {
        return Ok(less_before(total, line));
    }
    // The count comes first and the walk to the position second.
    let end = walk_end(open, position).or_else(|| counting_end(open, size));
    let answer = leaving_at(open, end, |open| {
        if open.line_total().is_none() {
            count_around(open, position, size)?;
        }
        let total = text_line_count(open, size)?;
        let answer = less_before(total, text_line_of(open, position, size)?);
        if cfg!(debug_assertions) && total_intact(open) && mark_intact(open) {
            assert_eq!(
                Some(answer),
                count_lines_from(open.flushed_to_seek(), offset_of(position)).ok(),
                "the lines after a position, from the cached count"
            );
        }
        Ok(answer)
    })?;
    open.set_walk_mark(open.line_mark());
    Ok(answer)
}

/// The start of line `line` of a record stream, character `(line - 1) *
/// reclength + 1` whether or not the data reaches it (iostrms.xml:465-472), or
/// `None` where 63 bits do not hold that.
pub(crate) fn record_start(line: i64, record_length: u64) -> Option<i64> {
    (line - 1)
        .checked_mul(as_position(record_length))?
        .checked_add(1)
}

/// The start of line `target` and the line reached: past the last line end of
/// a text stream, the end of the stream on the line after the last line end.
/// Line ends are counted from the start every time (rexxref
/// iostrms.xml:476-490).
pub(crate) fn seek_line(open: &mut correxxt_core::OpenFile, target: i64) -> (u64, i64) {
    let _ = open.flush();
    if target <= 1 {
        return (1, 1);
    }
    let line = u64::try_from(target).unwrap_or(1);
    let counted = open.line_total().is_some();
    if counted {
        let size = size_of(open.file());
        // A count that fails has dropped the mark, and the walk from the start
        // then answers for a file that can't be read.
        let _ = recount_if_resized(open, size);
    }
    // Line ends are passed from the mark when it lies on an earlier line, and
    // none when it is the start of the line itself, where `pass_line` leaves
    // it for a LINEIN of each line in turn. As there, that needs a line count.
    let (from, from_line) = match open.line_mark() {
        Some((mark, mark_line))
            if mark_line < target
                || mark_line == target && counted && follows_line_end(open, mark) =>
        {
            (mark, u64::try_from(mark_line).unwrap_or(1))
        }
        _ => (1, 1),
    };
    let trusted = cfg!(debug_assertions)
        && size_of(open.file()) <= DEBUG_CHECK_BYTES
        && (from == 1 || mark_intact(open));
    let walked = seek_forward_lines(open.flushed_to_seek(), from, line - from_line);
    let read = walked.is_ok();
    let (moved, at) = walked.unwrap_or((0, from));
    let reached = from_line + moved;
    if trusted {
        assert_eq!(
            Some((reached - 1, at)),
            seek_forward_lines(open.flushed_to_seek(), 1, line - 1).ok(),
            "a line walk from the mark"
        );
    }
    set_mark(open, at, as_position(reached), trusted);
    let walk_from = match open.walk_mark() {
        Some((mark, mark_line)) if mark_line < target => mark,
        _ => 1,
    };
    // A walk from the walk mark itself has just left the descriptor right,
    // unless a debug build's checks have moved it since.
    if read && (walk_from != from || cfg!(debug_assertions)) {
        let size = open
            .line_total_size()
            .unwrap_or_else(|| size_of(open.file()));
        open.leave_at(if reached == line {
            chunks_end(walk_from, at, size)
        } else {
            size
        });
    }
    open.set_walk_mark(open.line_mark());
    (reached, at)
}

/// Whether the character before `position` is a line end.
fn follows_line_end(open: &mut correxxt_core::OpenFile, position: i64) -> bool {
    position > 1
        && read_from(open.flushed_to_seek(), offset_of(position - 1), 1)
            .is_ok_and(|before| before == b"\n")
}

/// Moves forward over up to `count` line ends from `position`, answering how
/// many it passed and the position after the last one, or the end of the file
/// when it ran out.
pub(crate) fn seek_forward_lines(
    file: &mut std::fs::File,
    position: i64,
    count: u64,
) -> std::io::Result<(u64, i64)> {
    let mut moved = 0;
    let mut at = position;
    while moved < count {
        let chunk = read_from(file, offset_of(at), CHUNK)?;
        if chunk.is_empty() {
            break;
        }
        for (index, byte) in chunk.iter().enumerate() {
            if *byte == b'\n' {
                moved += 1;
                if moved == count {
                    return Ok((moved, at + memory_count(index) + 1));
                }
            }
        }
        at += memory_count(chunk.len());
    }
    Ok((moved, at))
}

/// The line character `position` lies in: one more than the line ends before
/// it (rexxref iostrms.xml:476-483), or on a record stream the record holding
/// it.
pub(crate) fn line_of(
    open: &mut correxxt_core::OpenFile,
    position: i64,
    record_length: u64,
) -> std::io::Result<i64> {
    let _ = open.flush();
    if record_length > 0 {
        return Ok((position.max(1) - 1) / as_position(record_length) + 1);
    }
    let size = size_of(open.file());
    let position = within(position, size);
    if !resized(open, size)
        && let Some(line) = line_at_hand(open, position)
    {
        return Ok(line);
    }
    let end = walk_end(open, position);
    let line = leaving_at(open, end, |open| {
        recount_if_resized(open, size)?;
        text_line_of(open, position, size)
    })?;
    open.set_walk_mark(open.line_mark());
    Ok(line)
}

/// `position`, or the one behind the last character of a file of `size` bytes
/// where it is past that.
fn within(position: i64, size: u64) -> i64 {
    position.clamp(1, as_position(size) + 1)
}

/// [`line_of`] of a text stream whose file has `size` bytes, held writes
/// included. A position past its end counts as the end.
fn text_line_of(
    open: &mut correxxt_core::OpenFile,
    position: i64,
    size: u64,
) -> std::io::Result<i64> {
    let position = within(position, size);
    let (from, from_line) = match open.line_mark() {
        Some((mark, mark_line)) if mark <= position => (mark, mark_line),
        _ => (1, 1),
    };
    let trusted =
        cfg!(debug_assertions) && size <= DEBUG_CHECK_BYTES && (from == 1 || mark_intact(open));
    let line = from_line + line_ends_between(open.flushed_to_seek(), from, position)?;
    if trusted {
        assert_eq!(
            line,
            1 + line_ends_between(open.flushed_to_seek(), 1, position)?,
            "a line counted from the mark"
        );
    }
    set_mark(open, position, line, trusted);
    Ok(line)
}

/// The line ends at character positions `from` up to, not including, `to`.
pub(crate) fn line_ends_between(
    file: &mut std::fs::File,
    from: i64,
    to: i64,
) -> std::io::Result<i64> {
    let end = offset_of(to);
    let mut count = 0;
    let mut at = offset_of(from);
    while at < end {
        let want = usize::try_from((end - at).min(u64::cast_from(CHUNK))).unwrap_or(CHUNK);
        let chunk = read_from(file, at, want)?;
        if chunk.is_empty() {
            break;
        }
        count += memory_count(chunk.iter().filter(|byte| **byte == b'\n').count());
        at += u64::cast_from(chunk.len());
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use std::io::{self, ErrorKind, Read, Seek, SeekFrom};

    use super::read_into;

    /// A real EOF (not a positive short read or EINTR) ends a partial window.
    #[test]
    fn a_positioned_read_fills_across_short_reads_and_interrupts() {
        struct Scripted(usize);

        impl Seek for Scripted {
            fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
                assert_eq!(from, SeekFrom::Start(2));
                assert_eq!(self.0, 0);
                self.0 = 1;
                Ok(2)
            }
        }

        impl Read for Scripted {
            fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    2 | 4 => Err(ErrorKind::Interrupted.into()),
                    3 => {
                        dst[..2].copy_from_slice(b"ab");
                        Ok(2)
                    }
                    5 => {
                        dst[0] = b'c';
                        Ok(1)
                    }
                    6 => Ok(0),
                    _ => panic!("read after EOF"),
                }
            }
        }

        let mut file = Scripted(0);
        let mut chunk = [b'!'; 5];
        assert_eq!(read_into(&mut file, 3, &mut chunk).unwrap(), 3);
        assert_eq!(&chunk, b"abc!!");
        assert_eq!(file.0, 6);
    }

    /// The count is that of the bytes however they fall into chunks, for a last
    /// line with and without a line end, from any position.
    #[test]
    fn a_line_count_does_not_depend_on_the_chunks() {
        use super::{CHUNK, count_lines_from};

        let path =
            std::env::temp_dir().join(format!("correxxt-line-count-chunks-{}", std::process::id()));
        for size in [
            CHUNK - 1,
            CHUNK,
            CHUNK + 1,
            2 * CHUNK - 1,
            2 * CHUNK,
            2 * CHUNK + 1,
        ] {
            // Line ends at no place, inside a chunk, and around the last byte.
            for ends in [
                vec![],
                vec![2000],
                vec![size - 1],
                vec![2000, size - 2],
                vec![2000, size - 1],
            ] {
                let mut bytes = vec![b'x'; size];
                for &end in &ends {
                    bytes[end] = b'\n';
                }
                std::fs::write(&path, &bytes).unwrap();
                let mut file = std::fs::File::open(&path).unwrap();
                for from in [0, 1, 2001, size - CHUNK.min(size), size - 1, size] {
                    let expected = bytes[from..].split_inclusive(|byte| *byte == b'\n').count();
                    assert_eq!(
                        count_lines_from(&mut file, u64::try_from(from + 1).unwrap()).unwrap(),
                        u64::try_from(expected).unwrap(),
                        "{size} bytes with line ends at {ends:?}, from offset {from}"
                    );
                }
            }
        }
        std::fs::remove_file(path).unwrap();
    }

    /// Full-file debug verification may not repeat after every cached count
    /// or line position. The first count reads the file, and each subsequent
    /// query reads only the bytes between the old and new marks.
    #[test]
    fn debug_line_checks_do_not_rescan_large_files() {
        use super::{FILE_READ_BYTES, lines_after, size_of};

        let path =
            std::env::temp_dir().join(format!("correxxt-line-count-work-{}", std::process::id()));
        let rows = 65536;
        let contents = b"x\n".repeat(rows);
        std::fs::write(&path, &contents).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let size = size_of(&file);
        let mut open = correxxt_core::OpenFile::new(file, 1, false, false);
        FILE_READ_BYTES.with(|bytes| bytes.set(0));
        for row in 0..128 {
            let at = i64::try_from(row * 2 + 1).unwrap();
            assert_eq!(
                lines_after(&mut open, at, size).unwrap(),
                u64::try_from(rows - row).unwrap()
            );
        }
        let read = FILE_READ_BYTES.with(std::cell::Cell::get);
        assert!(
            read <= contents.len() + 256,
            "{read} bytes read from a {}-byte file",
            contents.len()
        );
        drop(open);
        std::fs::remove_file(path).unwrap();
    }

    /// A mark moved over a line keeps a digest that later checks trust, but
    /// only where the old mark had one: a mark over changed bytes does not
    /// vouch for the next one.
    #[cfg(debug_assertions)]
    #[test]
    fn a_moved_mark_is_as_trusted_as_the_old_one() {
        use super::{line_count, line_of, mark_intact, pass_line};

        let path =
            std::env::temp_dir().join(format!("correxxt-line-mark-moved-{}", std::process::id()));
        std::fs::write(&path, b"a\nb\nc").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut open = correxxt_core::OpenFile::new(file, 1, false, false);
        // No mark is made, and none moves before the lines are counted.
        assert_eq!(line_of(&mut open, 1, 0).unwrap(), 1);
        pass_line(&mut open, 1, 3, true);
        assert_eq!(open.line_mark(), Some((1, 1)));
        assert_eq!(line_count(&mut open, 0).unwrap(), 3);
        open.set_line_mark(None);
        pass_line(&mut open, 1, 3, true);
        assert_eq!(open.line_mark(), None);
        assert_eq!(line_of(&mut open, 1, 0).unwrap(), 1);
        pass_line(&mut open, 1, 3, true);
        assert_eq!(open.line_mark(), Some((3, 2)));
        assert!(mark_intact(&mut open));
        // The same size, with a line end less before the mark.
        std::fs::write(&path, b"axb\nc").unwrap();
        pass_line(&mut open, 3, 5, true);
        assert_eq!(open.line_mark(), Some((5, 3)));
        assert_eq!(open.line_mark_digest, None);
        drop(open);
        std::fs::remove_file(path).unwrap();
    }

    /// The full count of a small file finds a mark moved to the wrong line.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "a line mark moved over a line")]
    fn a_wrongly_moved_mark_is_found() {
        use super::{line_count, line_of, pass_line};

        let path =
            std::env::temp_dir().join(format!("correxxt-line-mark-wrong-{}", std::process::id()));
        std::fs::write(&path, b"a\nb\n").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut open = correxxt_core::OpenFile::new(file, 1, false, false);
        assert_eq!(line_count(&mut open, 0).unwrap(), 2);
        assert_eq!(line_of(&mut open, 1, 0).unwrap(), 1);
        std::fs::remove_file(path).unwrap();
        pass_line(&mut open, 1, 3, false);
    }

    /// The debug oracle still checks full digests for small files and leaves
    /// them unknown when another writer changes the bytes.
    #[cfg(debug_assertions)]
    #[test]
    fn small_file_line_digests_remain_checked() {
        use super::{line_count, line_of, mark_intact, total_intact};

        let path =
            std::env::temp_dir().join(format!("correxxt-line-count-digest-{}", std::process::id()));
        std::fs::write(&path, b"a\nb\n").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut open = correxxt_core::OpenFile::new(file, 1, false, false);
        assert_eq!(line_count(&mut open, 0).unwrap(), 2);
        assert_eq!(line_of(&mut open, 3, 0).unwrap(), 2);
        assert!(mark_intact(&mut open));
        assert!(total_intact(&mut open));
        std::fs::write(&path, b"xxyy").unwrap();
        assert!(!mark_intact(&mut open));
        assert!(!total_intact(&mut open));
        drop(open);
        std::fs::remove_file(path).unwrap();
    }
}

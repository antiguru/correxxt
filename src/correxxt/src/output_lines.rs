//! The lines of the program's own standard output, which a LINEOUT with a line goes by where the
//! output is a file that can't be read (`bif.index.stream.transient`).

use std::ops::Range;

use crate::Interp;
use correxxt_core::StandardStream;

/// The lines that SAY and LINEOUT have written to the program's own standard output, one after the
/// other. A stream that the program makes for standard output goes by lines of its own instead
/// ([`correxxt_core::LineOuts`]).
#[derive(Debug, Default)]
pub(crate) struct OutputLines {
    count: i64,
    /// Where the last of them ends in the output that hasn't been handed over, or 0 once it has.
    buffered: usize,
    /// Where it ends in the file, once it has been handed over and where the host can say.
    end: Option<u64>,
    /// Whether a CHAROUT has written there.
    characters: bool,
    /// Whether a SEEK has had the lines counted anew, so that the count doesn't begin at the start
    /// of the file.
    moved: bool,
    /// No line can be told from the count, until it begins at the start of the file again.
    unknown: bool,
    /// Which parts of the output that hasn't been handed over `HANDLE:1` streams have written, in
    /// order.
    by_handles: Vec<Range<usize>>,
}

/// What [`Interp::take_from_handles`] has taken out of the output.
#[derive(Debug, Default)]
pub(crate) struct TakenOutput {
    bytes: Vec<u8>,
    by_handles: Vec<Range<usize>>,
    /// Where the last line ends in it.
    line_end: Option<usize>,
}

impl OutputLines {
    /// Counts a line that ends at `end` in the output that hasn't been handed over.
    #[inline(always)]
    pub fn wrote(&mut self, end: usize) {
        self.count += 1;
        self.buffered = end;
    }

    /// Whether the end of the last line is still to be told by [`OutputLines::handed_over`].
    pub fn pending(&self) -> bool {
        self.buffered != 0
    }

    /// Notes where the last line ends once all output of `length` is in the file, which has brought
    /// it to `reached`.
    pub fn handed_over(&mut self, length: usize, reached: Option<u64>) {
        let after = length.checked_sub(self.buffered);
        self.end = after
            .and_then(|after| u64::try_from(after).ok())
            .and_then(|after| reached?.checked_sub(after));
        self.buffered = 0;
    }

    /// The offset in the file at which `line` is written: the end of the last line for the one
    /// after it or any later one. Any other is the start, from where the lines are counted anew.
    pub fn place(&mut self, line: i64) -> u64 {
        if self.follows(line)
            && let Some(end) = self.end
        {
            return end;
        }
        self.count = 0;
        self.buffered = 0;
        self.end = None;
        self.moved = false;
        self.unknown = false;
        0
    }

    /// Whether `line` is one after the last line, and not the start of the file.
    pub fn follows(&self, line: i64) -> bool {
        let any = self.pending() || self.end.is_some();
        any && !self.unknown && line > 1 && line > self.count
    }

    /// Notes that a CHAROUT has written.
    pub fn wrote_characters(&mut self) {
        self.characters = true;
    }

    /// Counts the lines anew from here, after a SEEK that names neither position. The end of the
    /// last one stays the place of the line after it, unless a CHAROUT has written: then no line is
    /// known.
    pub fn count_anew(&mut self) {
        self.count = 0;
        self.moved = true;
        self.unknown = self.characters;
    }

    /// Notes that a line has been found from the start of the file, as the next ones are again.
    pub fn found_from_the_start(&mut self) {
        self.moved = false;
    }

    /// After such a SEEK, the offset of the end of the last line and how many lines on from there
    /// `line` begins, where it is one after the last line.
    pub fn from_last_line(&self, line: i64) -> Option<(u64, u64)> {
        let end = self.end.filter(|_| self.moved && self.follows(line))?;
        Some((end, u64::try_from(line - self.count - 1).ok()?))
    }

    /// Notes that a `HANDLE:1` stream writes `part` of the output that hasn't been handed over.
    pub fn wrote_by_handle(&mut self, part: Range<usize>) {
        match self.by_handles.last_mut() {
            Some(last) if last.end == part.start => last.end = part.end,
            _ => self.by_handles.push(part),
        }
    }

    /// Forgets the parts of [`OutputLines::wrote_by_handle`], as nothing is left to hand over.
    pub fn nothing_held(&mut self) {
        self.by_handles.clear();
    }
}

/// The offset of the process's standard output, or `None` where the host can't say.
pub(crate) fn output_offset() -> Option<u64> {
    #[cfg(unix)]
    return offset_of(std::io::stdout());
    #[cfg(not(unix))]
    {
        use std::io::Seek as _;
        crate::host::standard_file(1).ok()?.stream_position().ok()
    }
}

/// [`output_offset`] for standard error.
pub(crate) fn error_offset() -> Option<u64> {
    #[cfg(unix)]
    return offset_of(std::io::stderr());
    #[cfg(not(unix))]
    {
        use std::io::Seek as _;
        crate::host::standard_file(2).ok()?.stream_position().ok()
    }
}

#[cfg(unix)]
fn offset_of(descriptor: impl std::os::fd::AsFd) -> Option<u64> {
    rustix::fs::seek(descriptor, rustix::fs::SeekFrom::Current(0)).ok()
}

/// The size of the file of `which`, standard output or error, where every write goes to its end.
/// `None` where writes go to the offset, or where the host can't say.
pub(crate) fn end_to_append(which: StandardStream) -> Option<u64> {
    #[cfg(unix)]
    {
        fn end_of(descriptor: impl std::os::fd::AsFd) -> Option<u64> {
            let flags = rustix::fs::fcntl_getfl(&descriptor).ok()?;
            let size = rustix::fs::fstat(&descriptor).ok()?.st_size;
            flags
                .contains(rustix::fs::OFlags::APPEND)
                .then_some(u64::try_from(size).ok()?)
        }
        match which {
            StandardStream::Err => end_of(std::io::stderr()),
            _ => end_of(std::io::stdout()),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = which;
        None
    }
}

/// Whether standard output is open for writing only, and not for appending. A host that can't say
/// counts as one where it is.
fn is_overwritten_unread() -> bool {
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        rustix::fs::fcntl_getfl(std::io::stdout()).map_or(true, |flags| {
            flags & (OFlags::WRONLY | OFlags::RDWR | OFlags::APPEND) == OFlags::WRONLY
        })
    }
    #[cfg(not(unix))]
    true
}

impl Interp {
    /// Takes the output that hasn't been handed over, from the first part on that a `HANDLE:1`
    /// stream has written. Another stream is about to move the offset, and would write over it: a
    /// stream goes by its own writes alone, and can't know of these. [`Interp::put_back`] writes it
    /// behind that stream's output.
    ///
    /// It takes nothing where the file can be read, as every stream finds its lines there and writes
    /// where it is told to, and nothing where all output goes to the end.
    ///
    /// `past_the_last_line` leaves what stands before the end of the last line, which the program's
    /// own output is about to follow.
    pub(crate) fn take_from_handles(&mut self, past_the_last_line: bool) -> TakenOutput {
        let lines = &mut self.output_lines;
        let from = if past_the_last_line {
            lines.buffered
        } else {
            0
        };
        let first = lines.by_handles.partition_point(|part| part.start < from);
        let Some(start) = lines.by_handles.get(first).map(|part| part.start) else {
            return TakenOutput::default();
        };
        if !is_overwritten_unread() {
            return TakenOutput::default();
        }
        let moved = |part: Range<usize>| part.start - start..part.end - start;
        let by_handles = lines.by_handles.split_off(first);
        let line_end = lines.buffered.checked_sub(start).filter(|end| *end > 0);
        if line_end.is_some() {
            lines.buffered = 0;
        }
        TakenOutput {
            bytes: self.out.split_off(start),
            by_handles: by_handles.into_iter().map(moved).collect(),
            line_end,
        }
    }

    /// Writes what [`Interp::take_from_handles`] took. `same_lines` says that the lines haven't been
    /// counted anew since, so that the last of them is the one that was.
    pub(crate) fn put_back(&mut self, taken: &TakenOutput, same_lines: bool) {
        if taken.bytes.is_empty() {
            return;
        }
        let start = self.out.len();
        for part in &taken.by_handles {
            self.output_lines
                .wrote_by_handle(start + part.start..start + part.end);
        }
        if let Some(end) = taken.line_end.filter(|_| same_lines) {
            self.output_lines.buffered = start + end;
        }
        self.write_out(&taken.bytes);
    }

    /// Whether other output has come after some of a `HANDLE:1` stream's, of what hasn't been handed
    /// over.
    pub(crate) fn handles_are_followed(&self) -> bool {
        let parts = &self.output_lines.by_handles;
        parts.len() > 1 || parts.last().is_some_and(|part| part.end < self.out.len())
    }

    /// [`Interp::write_out`] for a `HANDLE:1` stream.
    pub(crate) fn write_out_by_handle(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() && self.output_is_a_file() {
            let start = self.out.len();
            self.output_lines
                .wrote_by_handle(start..start + bytes.len());
        }
        self.write_out(bytes);
    }

    /// Whether standard output is this process's own, and a file.
    pub(crate) fn output_is_a_file(&self) -> bool {
        self.is_own_file(1)
    }

    /// Whether standard error is this process's own, and a file.
    pub(crate) fn error_is_a_file(&self) -> bool {
        self.is_own_file(2)
    }

    fn is_own_file(&self, descriptor: usize) -> bool {
        !self.standard_transient[descriptor]
            && self
                .sinks
                .as_ref()
                .is_some_and(|sinks| sinks.own_descriptors)
    }
}

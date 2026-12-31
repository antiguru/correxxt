//! `.input`: one line position, shared by every construct that reads a line.
//! ```text
//! 1=<line-A> 2=<line-B> 3=<line-C> 4=<line-D>
//! ```
//! ```text
//! 1=<qentry-one> 2=<line-A> 3=<qentry-two> 4=<line-B>
//! ```
//! ```text
//! " pad \n"          ->  " pad "   (5)   leading and trailing blanks kept
//! "\n"               ->  ""        (0)
//! "last-no-newline"  ->  the whole 15 bytes, at end of file
//! "crlf\r\n"         ->  "crlf"    (4)   the CR is not data
//! "a\rb\n"           ->  "a\rb"    (3)   a CR elsewhere IS data
//! "x\r\r\n"          ->  "x\r"     (2)   exactly one CR removed, not both
//! "y\r"              ->  "y\r"     (2)   at end of file, no pair to collapse
//! "a\x00b\n"         ->  "a\x00b"  (3)   NUL is data
//! ```

use correxxt_cast::CastFrom;
use std::io::{BufRead, Cursor, Read};

use correxxt_core::ObjRef;

use crate::invocation::ProgramInput;
use crate::lines::{
    LineScan, as_position, lines_after, memory_count, offset_of, read_from, size_of,
};
use crate::{Failure, Interp};

/// `.input`'s position: the one line cursor every input construct advances.
pub(crate) struct Input {
    source: Source,
    /// Whether a read has already found the end of the input. **What parts a
    /// live source from a drained one**, which is a distinction seekability
    /// alone does not make: `.stdin~chars` over a pipe answers `1` before
    /// anything is read and `0` once it is drained.
    exhausted: bool,
    /// Whether the line count has been asked for already. Measured on an
    /// unmeasurable input: `.stdin~lines` answers `1` the first time and `0`
    /// every time after, with no read in between, where `.stdin~chars` keeps
    /// answering `1`. `LINES('N')` is that first ask too.
    lines_asked: bool,
}

enum Source {
    /// Nothing to read, ever. Distinct from `Bytes` over an empty buffer only
    /// in costing no allocation; both answer `None` on the first read.
    Nothing,
    /// The process's standard input, read a chunk at a time off the baton,
    /// where a halt can abandon the wait ([`Interp::fill_stdin`]).
    Stdin(Stdin),
    /// The process's standard input when it is a regular file.
    File(FileConsole),
    Bytes(MemoryInput),
}

/// A fixed input buffer, with the number of newline bytes left cached on its
/// first exact line-count query. Its cursor only advances.
struct MemoryInput {
    cursor: Cursor<Vec<u8>>,
    terminators: Option<u64>,
    #[cfg(test)]
    scanned: usize,
}

impl MemoryInput {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            cursor: Cursor::new(bytes),
            terminators: None,
            #[cfg(test)]
            scanned: 0,
        }
    }

    fn lines_left(&mut self, count: bool) -> u64 {
        let at = usize::try_from(self.cursor.position()).unwrap_or(usize::MAX);
        let left = self.cursor.get_ref().get(at..).unwrap_or_default();
        if !count || left.is_empty() {
            return u64::from(!left.is_empty());
        }
        let terminators = *self.terminators.get_or_insert_with(|| {
            #[cfg(test)]
            {
                self.scanned += left.len();
            }
            u64::cast_from(left.iter().filter(|byte| **byte == b'\n').count())
        });
        // A final unterminated line counts until all its bytes are consumed.
        terminators + u64::from(left.last() != Some(&b'\n'))
    }

    fn read_line(&mut self, line: &mut Vec<u8>) -> std::io::Result<usize> {
        let read = self.cursor.read_until(b'\n', line)?;
        if let Some(terminators) = &mut self.terminators
            && read > 0
            && line.last() == Some(&b'\n')
        {
            *terminators -= 1;
        }
        Ok(read)
    }

    fn read_bytes(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let read = self.cursor.read(bytes)?;
        if let Some(terminators) = &mut self.terminators {
            *terminators -=
                u64::cast_from(bytes[..read].iter().filter(|byte| **byte == b'\n').count());
        }
        Ok(read)
    }

    fn remaining(&self) -> u64 {
        u64::cast_from(self.cursor.get_ref().len()).saturating_sub(self.cursor.position())
    }
}

/// What standard input has delivered and not been read yet.
#[derive(Default)]
struct Stdin {
    buffered: Vec<u8>,
    line_scan: LineScan,
    /// A chunk read found the end of the input, or failed.
    ended: bool,
    /// A chunk read is in flight, perhaps one a halt abandoned.
    reading: bool,
}

/// What a read of standard input waits for before it answers.
#[derive(Clone, Copy)]
enum Need {
    /// A whole line, for LINEIN and PULL.
    Line,
    /// This many bytes, for CHARIN: a count is answered whole, or with what
    /// came before the input ended (`r[bif.charin.transient]`).
    Bytes(usize),
}

/// How much one read of standard input asks for: `std`'s own buffer size,
/// which a read of at least that size bypasses.
const STDIN_CHUNK: usize = 8 * 1024;

/// Reads one chunk of standard input: empty at its end or on an error.
pub(crate) fn read_stdin_chunk() -> Vec<u8> {
    let mut chunk = vec![0u8; STDIN_CHUNK];
    let read = loop {
        match crate::standard_streams::read_input(&mut chunk) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            read => break read.unwrap_or(0),
        }
    };
    chunk.truncate(read);
    chunk
}

/// A standard input that is a regular file: a persistent stream with one read
/// position, which CHARIN's start and LINEIN's line move (rexxref
/// funct.xml:1314-1322 and :3080-3094), and whose counts are taken from that
/// position (iostrms.xml:155-165), with [`crate::lines`]'s walkers and line
/// cache on an [`correxxt_core::OpenFile`]. The descriptor's offset is the read
/// position whenever another process may read from it: it is put there before
/// a command starts and when the console is dropped, and taken from there
/// when a command has returned.
struct FileConsole {
    open: correxxt_core::OpenFile,
    /// Bytes read ahead, from character position `buffered_at`.
    buffered: Vec<u8>,
    buffered_at: u64,
    /// The size the line count was taken at; a changed size drops the count.
    counted_size: Option<u64>,
    /// The descriptor's offset where this console's own reads, walks and
    /// syncs last left it; any other offset was moved by a command.
    left_at: std::cell::Cell<Option<u64>>,
}

impl FileConsole {
    /// Standard input, when it is a regular file.
    #[cfg(unix)]
    fn open() -> Option<FileConsole> {
        use std::os::fd::AsFd;
        let stdin = std::io::stdin();
        FileConsole::over(std::fs::File::from(
            stdin.as_fd().try_clone_to_owned().ok()?,
        ))
    }

    #[cfg(not(unix))]
    fn open() -> Option<FileConsole> {
        let file = crate::host::standard_file(0).ok()?;
        // On Windows the metadata of a pipe say that it is a file.
        if crate::host::transient(&file) {
            return None;
        }
        Self::over(file)
    }

    /// `file` as a console, positioned at its descriptor's offset; `None`
    /// unless it is a regular file.
    fn over(mut file: std::fs::File) -> Option<FileConsole> {
        use std::io::Seek;
        if !file.metadata().ok()?.file_type().is_file() {
            return None;
        }
        let offset = file.stream_position().unwrap_or(0);
        // The process's children and `left_at` see the offset, so it stays a
        // shared one.
        let mut open = correxxt_core::OpenFile::new(file, 1, false, false);
        open.read_position = as_position(offset + 1);
        Some(FileConsole {
            open,
            buffered: Vec::new(),
            buffered_at: 0,
            counted_size: None,
            left_at: std::cell::Cell::new(Some(offset)),
        })
    }

    /// Records where the console's own use of the descriptor left its offset.
    fn note_offset(&self) {
        use std::io::Seek;
        self.left_at.set(self.open.file().stream_position().ok());
    }

    /// The read position, as `read_from` takes it.
    fn position(&self) -> u64 {
        offset_of(self.open.read_position)
    }

    /// Makes `buffered` hold the character at the read position, answering
    /// whether the file has one.
    fn fill(&mut self) -> bool {
        let at = self.position();
        let end = self.buffered_at + u64::cast_from(self.buffered.len());
        if at >= self.buffered_at && at < end {
            return true;
        }
        self.buffered = read_from(self.open.flushed(), at, STDIN_CHUNK).unwrap_or_default();
        self.buffered_at = at;
        self.note_offset();
        !self.buffered.is_empty()
    }

    /// The buffered bytes from the read position on, after [`FileConsole::fill`].
    fn ahead(&self) -> &[u8] {
        let from = usize::try_from(self.position().saturating_sub(self.buffered_at)).unwrap_or(0);
        self.buffered.get(from..).unwrap_or_default()
    }

    /// One line with its terminator, or nothing at the end of the file.
    fn read_line(&mut self) -> Vec<u8> {
        let mut line = Vec::new();
        while self.fill() {
            let ahead = self.ahead();
            let found = ahead.iter().position(|byte| *byte == b'\n');
            let take = found.map_or(ahead.len(), |at| at + 1);
            line.extend_from_slice(&ahead[..take]);
            self.advance(take, i64::from(found.is_some()));
            if found.is_some() {
                break;
            }
        }
        line
    }

    /// Moves the read position over `taken` characters holding `line_ends`
    /// line ends. A line mark at the old position moves with it, so a count
    /// after a loop of reads walks nothing, and so does the walk mark; the debug
    /// digest is dropped, as a mark moved without a walk cannot vouch for one.
    fn advance(&mut self, taken: usize, line_ends: i64) {
        let from = self.open.read_position;
        self.open.read_position += memory_count(taken);
        if let Some((mark, line)) = self.open.line_mark()
            && mark == from
        {
            self.open
                .set_line_mark(Some((self.open.read_position, line + line_ends)));
            self.open.line_mark_digest = None;
        }
        if let Some((mark, line)) = self.open.walk_mark()
            && mark == from
        {
            self.open
                .set_walk_mark(Some((self.open.read_position, line + line_ends)));
        }
    }

    /// Up to `wanted` bytes from the read position, short only at the end of
    /// the file.
    fn read_bytes(&mut self, wanted: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while out.len() < wanted && self.fill() {
            let ahead = self.ahead();
            let take = ahead.len().min(wanted - out.len());
            out.extend_from_slice(&ahead[..take]);
            let line_ends = ahead[..take].iter().filter(|byte| **byte == b'\n').count();
            self.advance(take, memory_count(line_ends));
        }
        out
    }

    /// CHARS: the characters from the read position to the end of the file.
    fn chars_left(&self) -> u64 {
        let left = as_position(size_of(self.open.file())) - (self.open.read_position - 1);
        u64::try_from(left).unwrap_or(0)
    }

    /// LINES Normal: whether any character remains.
    fn has_data(&mut self) -> bool {
        self.fill()
    }

    /// LINES Count: the lines from the read position on, a last line with no
    /// line end included, from the line cache. Nothing here writes the file,
    /// so the count is dropped when the file's size changes instead.
    fn lines_left(&mut self) -> u64 {
        let size = size_of(self.open.file());
        if self.open.read_position > as_position(size) {
            return 0;
        }
        match self.counted_size {
            Some(counted_at) if counted_at == size => {}
            _ => {
                self.open.drop_line_total();
                self.counted_size = Some(size);
            }
        }
        let position = self.open.read_position;
        let left = lines_after(&mut self.open, position, size).unwrap_or(0);
        self.note_offset();
        left
    }

    /// CHARIN's start: moves the read position to character `position`,
    /// counted from 1, answering `false` past the end of the file, where
    /// nothing moves.
    fn seek_char(&mut self, position: u64) -> bool {
        if position == 0 || position > size_of(self.open.file()) {
            return false;
        }
        self.open.read_position = as_position(position);
        true
    }

    /// LINEIN's line: moves the read position to the start of line `line`,
    /// or to the end of the file when it has fewer lines.
    fn seek_line(&mut self, line: u64) {
        let (_, at) = crate::lines::seek_line(&mut self.open, as_position(line));
        self.open.read_position = at;
        self.note_offset();
    }

    /// Puts the descriptor's offset at the read position where the console's
    /// own reads moved it, for whatever reads the descriptor next. Where they
    /// did not, the offset is where the last command left it, which is the
    /// read position already.
    fn sync_offset(&self) {
        use std::io::{Seek, SeekFrom};
        let want = self.position().saturating_sub(1);
        if self
            .open
            .file()
            .stream_position()
            .is_ok_and(|at| at != want)
        {
            let _ = self.open.file().seek(SeekFrom::Start(want));
        }
        self.note_offset();
    }

    /// Takes the read position from the descriptor's offset, where a command
    /// that read the descriptor left it. The line mark and the read-ahead go.
    /// An offset where the console itself left it means no command read, and
    /// nothing moves.
    fn adopt_offset(&mut self) {
        use std::io::Seek;
        let Ok(offset) = self.open.file().stream_position() else {
            return;
        };
        if self.left_at.get() == Some(offset) {
            return;
        }
        self.left_at.set(Some(offset));
        self.open.read_position = as_position(offset + 1);
        self.open.set_line_mark(None);
        self.open.set_walk_mark(None);
        self.open.line_mark_digest = None;
        self.buffered.clear();
    }
}

impl Drop for FileConsole {
    fn drop(&mut self) {
        self.sync_offset();
    }
}

impl Input {
    /// Whether this is the process's own standard input, whose reads hand
    /// the buffered output over first.
    fn is_live(&self) -> bool {
        matches!(self.source, Source::Stdin(_) | Source::File(_))
    }

    /// Whether standard input needs a chunk more before the next read can
    /// answer what `need` asks for.
    fn stdin_wants(&mut self, need: Need) -> bool {
        let Source::Stdin(stdin) = &mut self.source else {
            return false;
        };
        let ready = match need {
            Need::Line => stdin.line_scan.find(&stdin.buffered).is_some(),
            Need::Bytes(wanted) => stdin.buffered.len() >= wanted,
        };
        !ready && !stdin.ended
    }

    /// Starts a chunk read where none is in flight, answering whether one
    /// was started.
    fn start_stdin_read(&mut self) -> bool {
        match &mut self.source {
            Source::Stdin(stdin) if !stdin.reading => {
                stdin.reading = true;
                true
            }
            _ => false,
        }
    }

    /// In a forked process: no thread reads a chunk, and none comes where `lost`.
    #[cfg(unix)]
    pub(crate) fn forget_read(&mut self, lost: bool) {
        if let Source::Stdin(stdin) = &mut self.source
            && lost
        {
            stdin.reading = false;
        }
    }

    /// A halt abandoned a read: the counts answer `0` until the next read, as
    /// they do after an interrupted read.
    fn interrupted(&mut self) {
        self.exhausted = true;
    }

    /// A read of standard input follows, which decides the counts afresh.
    fn reading_stdin(&mut self) {
        if matches!(self.source, Source::Stdin(_)) {
            self.exhausted = false;
        }
    }

    /// Files a chunk standard input delivered: its end where empty.
    pub(crate) fn receive(&mut self, chunk: Vec<u8>) {
        if let Source::Stdin(stdin) = &mut self.source {
            stdin.reading = false;
            if chunk.is_empty() {
                stdin.ended = true;
            }
            stdin.buffered.extend(chunk);
        }
    }

    pub(crate) fn new(input: ProgramInput) -> Input {
        Input {
            source: match input {
                ProgramInput::Nothing => Source::Nothing,
                ProgramInput::Stdin => match FileConsole::open() {
                    Some(file) => Source::File(file),
                    None => Source::Stdin(Stdin::default()),
                },
                ProgramInput::Bytes(bytes) => Source::Bytes(MemoryInput::new(bytes)),
            },
            exhausted: false,
            lines_asked: false,
        }
    }

    /// The next line, or `None` once there is nothing left to read.
    fn read_line(&mut self) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        let read = match &mut self.source {
            Source::Nothing => {
                self.exhausted = true;
                return None;
            }
            Source::Stdin(stdin) => {
                let end = match stdin.line_scan.find(&stdin.buffered) {
                    Some(at) => at + 1,
                    None => stdin.buffered.len(),
                };
                line.extend(stdin.buffered.drain(..end));
                stdin.line_scan.consume(end);
                Ok(end)
            }
            Source::File(file) => {
                line = file.read_line();
                Ok(line.len())
            }
            Source::Bytes(memory) => memory.read_line(&mut line),
        };
        match read {
            // Zero bytes with no error is end of input; a read error answers
            // the same way, per this module's doc.
            Ok(0) | Err(_) => {
                self.exhausted = true;
                return None;
            }
            Ok(_) => {}
        }
        // The terminator is not part of the line, and a `\r` immediately
        // before it is not either -- but a `\r` anywhere else is data, and a
        // final line with no newline has no pair to collapse. All three are
        // measured in the module doc's table.
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        Some(line)
    }

    /// Up to `wanted` bytes of what is buffered or readable; standard input
    /// from a pipe has been filled to the count, or to its end, before this
    /// runs ([`Interp::fill_stdin`]). Empty once there is nothing left.
    ///
    /// The answer is sized by what there is, never by the count, so a count
    /// beyond what memory holds answers what has come.
    fn read_bytes(&mut self, wanted: usize) -> Vec<u8> {
        let (mut buffer, read) = match &mut self.source {
            Source::Nothing => {
                self.exhausted = true;
                return Vec::new();
            }
            Source::Stdin(stdin) => {
                let count = wanted.min(stdin.buffered.len());
                let taken: Vec<u8> = stdin.buffered.drain(..count).collect();
                stdin.line_scan.consume(count);
                (taken, Ok(count))
            }
            Source::File(file) => return file.read_bytes(wanted),
            Source::Bytes(memory) => {
                let left = usize::try_from(memory.remaining()).unwrap_or(usize::MAX);
                let mut buffer = vec![0u8; wanted.min(left)];
                let read = memory.read_bytes(&mut buffer);
                (buffer, read)
            }
        };
        let filled = match read {
            Ok(0) | Err(_) => {
                self.exhausted = true;
                0
            }
            Ok(count) => count,
        };
        buffer.truncate(filled);
        buffer
    }

    /// The lines left to read, counted the way [`Input::read_line`] would
    /// split them, when the source can be measured without consuming it.
    /// `None` when it cannot, matching [`Input::remaining`]. Without `count`
    /// a file console or fixed input answers 1 or 0 for whether anything is
    /// left, with no scan (rexxref funct.xml:3296-3306).
    fn remaining_lines(&mut self, count: bool) -> Option<u64> {
        if let Source::File(file) = &mut self.source {
            return Some(match count {
                true => file.lines_left(),
                false => u64::from(file.has_data()),
            });
        }
        if self.exhausted {
            return Some(0);
        }
        if let Source::Stdin(_) = &self.source {
            return self.stdin_waiting().map(u64::from);
        }
        let asked = std::mem::replace(&mut self.lines_asked, true);
        match &mut self.source {
            // No input answers `1` once and `0` after, which is where this
            // parts from [`Input::remaining`].
            Source::Nothing if asked => Some(0),
            Source::Nothing | Source::Stdin(_) | Source::File(_) => None,
            Source::Bytes(memory) => Some(memory.lines_left(count)),
        }
    }

    /// Whether data waits on a live standard input, found without blocking:
    /// what is buffered, else a `poll` with no wait, and when it reports the
    /// descriptor readable, a read that cannot block takes what is there into
    /// the buffer (rexxref iostrms.xml:189-193). `None` while a read is
    /// already in flight, when the state cannot be learned.
    ///
    /// WebAssembly's host cannot say whether data waits, so there the read may
    /// wait for the data or the end of the input. An answer of 1 at the end
    /// would send a loop over the input round once too often.
    fn stdin_waiting(&mut self) -> Option<bool> {
        #[cfg(unix)]
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let Source::Stdin(stdin) = &self.source else {
            return None;
        };
        if !stdin.buffered.is_empty() {
            return Some(true);
        }
        if stdin.ended {
            return Some(false);
        }
        if stdin.reading {
            return None;
        }
        #[cfg(unix)]
        {
            let zero = Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            let descriptor = std::io::stdin();
            let mut polled = [PollFd::new(&descriptor, PollFlags::IN)];
            match poll(&mut polled, Some(&zero)) {
                Ok(_) if polled[0].revents().is_empty() => return Some(false),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
        #[cfg(windows)]
        {
            let file = crate::host::standard_file(0).ok()?;
            if crate::host::bytes_waiting(&file)? == 0 {
                return Some(false);
            }
        }
        let chunk = read_stdin_chunk();
        self.receive(chunk);
        let Source::Stdin(stdin) = &self.source else {
            return None;
        };
        Some(!stdin.buffered.is_empty())
    }

    /// The bytes left to read, when that is knowable without consuming them,
    /// and `None` when it is not -- a live standard input is a stream, not a
    /// length. For example, `.stdin~chars` answers the true remaining count for
    /// a redirected regular file, `1` for a pipe nothing has drained, and `0`
    /// for either once a read has found the end, which is what `exhausted`
    /// carries.
    fn remaining(&mut self) -> Option<u64> {
        if let Source::File(file) = &self.source {
            return Some(file.chars_left());
        }
        if self.exhausted {
            return Some(0);
        }
        if let Source::Stdin(_) = &self.source {
            return self.stdin_waiting().map(u64::from);
        }
        match &self.source {
            // Live but empty, exactly like a `/dev/null` descriptor: `1` is
            // answered there until a read drains it and `0` after -- so an
            // unread `Nothing` is not yet a zero.
            Source::Nothing => None,
            Source::Stdin(_) | Source::File(_) => None,
            Source::Bytes(memory) => Some(memory.remaining()),
        }
    }
}

impl Interp {
    /// One line for `PULL` and `PARSE PULL`: the queue's head if the queue has
    /// one, and otherwise [`Interp::linein_line`].
    ///
    /// **The queue is asked first and the route is not asked at all when it
    /// answers** -- measured, a program with one line pushed reads it and the
    /// destination sees a single `LINEIN`, for the second read.
    pub(crate) fn pull_line(&mut self) -> Result<Vec<u8>, Failure> {
        // The queue exit's first pass: a handler that returned no line answers `.nil`,
        // read as its string.
        if self.exits.is_some()
            && let Some(line) = self.pull_exit()?
        {
            return Ok(match line {
                Some(line) => line,
                None => self.unsent_string_value_text(ObjRef::NIL),
            });
        }
        // Without the entry the queue is empty (r[env.objects.missing]).
        let Some(queue) = self.local_route(b"STDQUE")? else {
            return self.linein_line();
        };
        let caller = self.caller();
        let answer = pinned!(
            self,
            crate::pinning::PinKind::PullWrapper,
            self.send_message(queue, b"PULL", None, &[], caller)
        )?;
        match answer {
            Some(value) if value != ObjRef::NIL => self.input_answer_text(Some(value)),
            _ => self.linein_line(),
        }
    }

    /// One line for `PARSE LINEIN`: always the route, never the queue.
    ///
    /// **A message, not a descriptor read.** `LINEIN` is sent with no arguments
    /// to whatever `.local` holds under `INPUT`, so a program that redirects
    /// the destination answers the instruction. End of input raises `NOTREADY`
    /// for the same reason: the untouched route ends at `.STDIN`, whose own
    /// `LINEIN` raises it -- `PARSE LINEIN` and `PARSE PULL` on empty input are
    /// both rc 9 under a trap, and answer no empty line.
    ///
    /// A missing entry has nothing to read: the line is empty
    /// (r[env.objects.missing]). An entry that holds `.nil` is sent the
    /// message like any other (r[env.objects.missing.nil]).
    pub(crate) fn linein_line(&mut self) -> Result<Vec<u8>, Failure> {
        // The I/O exit's first pass.
        if self.exits.is_some()
            && let Some(line) = self.terminal_read_exit()?
        {
            return Ok(line);
        }
        let Some(route) = self.local_route(b"INPUT")? else {
            return Ok(Vec::new());
        };
        let caller = self.caller();
        let answer = pinned!(
            self,
            crate::pinning::PinKind::PullWrapper,
            self.send_message(route, crate::dispatch::LINEIN, None, &[], caller)
        )?;
        self.input_answer_text(answer)
    }

    /// Input instructions and debug reads use the required string conversion.
    /// A `LINEIN` with no result or a `.nil` result supplies an empty line.
    pub(crate) fn input_answer_text(&mut self, answer: Option<ObjRef>) -> Result<Vec<u8>, Failure> {
        let Some(value) = answer.filter(|value| *value != ObjRef::NIL) else {
            return Ok(Vec::new());
        };
        let value = self.required_string_value(value)?;
        Ok(self.to_text(value).into_owned())
    }

    /// The reader behind `.STDIN~LINEIN`, keeping end of input apart from an
    /// empty line: its caller raises `NOTREADY` on the first and not on the
    /// second.
    pub(crate) fn input_line(&mut self) -> Result<Option<Vec<u8>>, Failure> {
        self.hand_over_before_read();
        if !self.fill_stdin(Need::Line)? {
            return Ok(None);
        }
        Ok(self.input.read_line())
    }

    /// [`Interp::input_line`] for a read that parks instead of waiting: `None`
    /// where a chunk read of standard input is in flight and the line has not
    /// come, so that the read parks until it is posted (`park_stdin_read` in the stream
    /// builtins).
    pub(crate) fn input_line_unless_waiting(&mut self) -> Result<Option<Option<Vec<u8>>>, Failure> {
        self.hand_over_before_read();
        if !self.fill_stdin_or_start(Need::Line)? {
            return Ok(None);
        }
        Ok(Some(self.input.read_line()))
    }

    /// [`Interp::input_bytes`] for a read that parks instead of waiting, as
    /// [`Interp::input_line_unless_waiting`] is for a line.
    pub(crate) fn input_bytes_unless_waiting(
        &mut self,
        wanted: usize,
    ) -> Result<Option<Vec<u8>>, Failure> {
        self.hand_over_before_read();
        if !self.fill_stdin_or_start(Need::Bytes(wanted))? {
            return Ok(None);
        }
        Ok(Some(self.input.read_bytes(wanted)))
    }

    /// A halt ended a parked read of standard input: the counts answer `0`
    /// until the next read, as after a read the halt abandoned in
    /// [`Interp::fill_stdin`].
    pub(crate) fn input_interrupted(&mut self) {
        self.input.interrupted();
        self.release_input();
    }

    /// Whether `.input` is the process's own standard input.
    #[cfg(any(unix, windows))]
    pub(crate) fn input_is_process_stdin(&self) -> bool {
        self.input.is_live()
    }

    /// Up to `wanted` bytes of `.input`, for `.STDIN~CHARIN`: from a pipe it
    /// waits until all of them have come or the input has ended. `None` where
    /// a halt ended the wait, as an interrupted read: what had come of the
    /// count stays for the next read (`r[bif.charin.transient]`).
    pub(crate) fn input_bytes(&mut self, wanted: usize) -> Result<Option<Vec<u8>>, Failure> {
        self.hand_over_before_read();
        if !self.fill_stdin(Need::Bytes(wanted))? {
            return Ok(None);
        }
        Ok(Some(self.input.read_bytes(wanted)))
    }

    /// Reads standard input until it holds what `need` asks for, or has
    /// ended: each chunk off the baton, with this thread idle until it is
    /// posted or a signal's halt arrives. A halt abandons the wait, whose chunk
    /// is filed when it comes, and answers `false`: the read answers nothing,
    /// as an interrupted read does. Other posts wait for the next drain, held
    /// here so that an idle waits for a new post.
    fn fill_stdin(&mut self, need: Need) -> Result<bool, Failure> {
        let mut kept = std::collections::VecDeque::new();
        let filled = self.fill_stdin_keeping(need, &mut kept);
        self.timer.requeue(kept);
        if matches!(filled, Ok(true)) {
            self.input.reading_stdin();
        }
        filled
    }

    /// [`Interp::fill_stdin`] without the wait: `true` where standard input
    /// holds what `need` asks for or has ended, and `false` where a chunk read
    /// off the baton is in flight, started here or before, whose post wakes the
    /// activities that park for it ([`crate::scheduler::ParkReason::Input`]).
    fn fill_stdin_or_start(&mut self, need: Need) -> Result<bool, Failure> {
        if self.input_held_by_other() {
            return Ok(false);
        }
        while self.input.stdin_wants(need) {
            if !self.input.start_stdin_read() {
                self.hold_input();
                return Ok(false);
            }
            if !self.start_stdin_chunk()? {
                self.input.receive(read_stdin_chunk());
                continue;
            }
            self.hold_input();
            return Ok(false);
        }
        self.input.reading_stdin();
        self.release_input();
        Ok(true)
    }

    /// Starts the chunk read [`Input::start_stdin_read`] marked on a pool
    /// thread, which posts it: `false` where no thread is to be had, so that
    /// the caller reads it here.
    fn start_stdin_chunk(&mut self) -> Result<bool, Failure> {
        let worker = match self.pool.reserve() {
            Ok(Some(worker)) => worker,
            Ok(None) => return Ok(false),
            Err(failure) => {
                // Only this unstarted read's marker changes. Partial
                // input, EOF and descriptor ownership remain intact.
                if let Source::Stdin(stdin) = &mut self.input.source {
                    stdin.reading = false;
                }
                return Err(failure);
            }
        };
        let inbox = self.timer.inbox();
        let baton = crate::sync::Arc::clone(&self.baton);
        worker.run(Box::new(move || {
            crate::scheduler::posting_panics(&inbox, &baton, || {
                let chunk = crate::signal::unblocked(read_stdin_chunk);
                inbox.post(crate::scheduler::Posted::Input(chunk));
            });
        }));
        Ok(true)
    }

    fn fill_stdin_keeping(
        &mut self,
        need: Need,
        kept: &mut std::collections::VecDeque<crate::scheduler::Posted>,
    ) -> Result<bool, Failure> {
        while self.input.stdin_wants(need) {
            if self.input.start_stdin_read() && !self.start_stdin_chunk()? {
                self.input.receive(read_stdin_chunk());
                continue;
            }
            // A named halt that reaches another activity leaves this read waiting.
            let mut halted = false;
            let mut all = Vec::new();
            for post in self.timer.idle() {
                match post {
                    crate::scheduler::Posted::Input(chunk) => {
                        self.input.receive(chunk);
                        self.input_arrived();
                    }
                    crate::scheduler::Posted::Halt(arrived) => all.push(arrived),
                    crate::scheduler::Posted::HaltNamed(named) => {
                        halted |= self.halt_named(named);
                    }
                    other => kept.push_back(other),
                }
            }
            halted |= !all.is_empty();
            for arrived in all {
                self.halt_all_for(arrived);
            }
            if halted {
                self.input.interrupted();
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Hands the two output buffers to the embedding's [`crate::Sinks`],
    /// which is what puts a prompt in front of the reader before the read
    /// that waits for their answer.
    ///
    /// Does nothing for an embedding that installed none, and nothing for a
    /// source that cannot wait -- so no differential run's output moves.
    fn hand_over_before_read(&mut self) {
        if self.input.is_live() {
            self.hand_over_output();
        }
    }

    /// Hands the two output buffers to the embedding's [`crate::Sinks`], if
    /// it installed any: before a read, before this thread idles and before
    /// a command starts.
    pub(crate) fn hand_over_output(&mut self) {
        self.hand_over_stdout();
        self.hand_over_stderr();
    }

    /// [`Interp::hand_over_output`] for standard output alone. A refusal is
    /// kept in [`Interp::sink_errors`].
    pub(crate) fn hand_over_stdout(&mut self) {
        if self.sinks.is_none() || self.out.is_empty() {
            return;
        }
        // A write of the program waits for another of its writes that a thread of the pool still
        // makes, and anything else leaves its bytes for the next hand-over, so the stream's bytes
        // stay in order.
        #[cfg(unix)]
        if self.output_moved_lasts(0) && !self.wait_for_moved_output_here(0) {
            return;
        }
        // A write that a halt broke off failed that write alone: this one tries the descriptor
        // again.
        #[cfg(unix)]
        if self.sink_errors[0] == Some(libc::EINTR) {
            self.sink_errors[0] = None;
        }
        let Some(sinks) = &mut self.sinks else {
            return;
        };
        let written = (sinks.stdout)(&self.out);
        if self.output_lines.pending() {
            let reached = self
                .output_is_a_file()
                .then(crate::output_lines::output_offset)
                .flatten();
            self.output_lines.handed_over(self.out.len(), reached);
        }
        self.output_lines.nothing_held();
        #[cfg(unix)]
        let written = self.write_moved_rest(0, written);
        #[cfg(not(unix))]
        self.out.clear();
        if let Err(error) = written {
            let errno = error.raw_os_error().unwrap_or(0);
            self.sink_errors[0] = Some(errno);
            // A halting signal broke the write off (`r[instr.say.halt]`,
            // `r[bif.charout.std.halt]`): its halt is posted now, not when the timer gets to
            // it, so that the clause or the call that wrote takes it as it ends, and the HALT
            // of a CHAROUT comes ahead of its NOTREADY, as in ooRexx.
            #[cfg(unix)]
            if errno == libc::EINTR {
                crate::timer::serve_signal();
            }
        }
    }

    /// [`Interp::hand_over_output`] for standard error alone.
    pub(crate) fn hand_over_stderr(&mut self) {
        if self.sinks.is_none() || self.trace.is_empty() {
            return;
        }
        #[cfg(unix)]
        if self.output_moved_lasts(1) && !self.wait_for_moved_output_here(1) {
            return;
        }
        // A write that a halt broke off failed that write alone: this one tries the
        // descriptor again, as for standard output.
        #[cfg(unix)]
        if self.sink_errors[1] == Some(libc::EINTR) {
            self.sink_errors[1] = None;
        }
        // A write that begins before this activity has taken a HALT does not wait for room, whoever
        // asked for it: a clause can write several trace lines, and the halt ended the wait of one.
        // A signal that it has taken, or that another interpreter of the process takes, is none.
        let since = if crate::scheduler::owes_a_halt(&self.activity) {
            crate::standard_streams::halts().wrapping_sub(1)
        } else {
            self.halts_given
        };
        let Some(sinks) = &mut self.sinks else {
            return;
        };
        let written = crate::standard_streams::counting_from(since, || (sinks.stderr)(&self.trace));
        #[cfg(unix)]
        let written = self.write_moved_rest(1, written);
        #[cfg(not(unix))]
        self.trace.clear();
        if let Err(error) = written {
            let errno = error.raw_os_error().unwrap_or(0);
            self.sink_errors[1] = Some(errno);
            // A halting signal broke the write off: its halt is posted now, so that the
            // clause or the call that wrote takes it as it ends, as for standard output.
            #[cfg(unix)]
            if errno == libc::EINTR {
                crate::timer::serve_signal();
            }
        }
    }

    /// The end of a hand-over to `which` (0 standard output, 1 standard error) that `written` says
    /// how it ended: the buffer is emptied. Where the sink broke off a write that waited for room
    /// ([`crate::standard_streams::Moved`]), the program's write has a thread of the pool write the
    /// rest while the other activities run, so the buffer is emptied first, for the writes that
    /// the program makes meanwhile; any other writes the rest here.
    #[cfg(unix)]
    #[inline(always)]
    fn write_moved_rest(
        &mut self,
        which: usize,
        written: std::io::Result<()>,
    ) -> std::io::Result<()> {
        match &written {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                self.write_moved_buffer(which, written)
            }
            _ => {
                if which == 0 {
                    self.out.clear();
                } else {
                    self.trace.clear();
                }
                written
            }
        }
    }

    /// [`Interp::write_moved_rest`] for a hand-over that did not end.
    #[cfg(unix)]
    #[cold]
    #[inline(never)]
    fn write_moved_buffer(
        &mut self,
        which: usize,
        written: std::io::Result<()>,
    ) -> std::io::Result<()> {
        let may_move = self.output_may_move();
        let buffer = self.output_buffer(which);
        let Some(moved) = written
            .as_ref()
            .err()
            .and_then(crate::standard_streams::moved)
        else {
            buffer.clear();
            return written;
        };
        // The buffer itself goes to the thread that writes, since a copy of the rest would hold a
        // long line twice.
        let bytes = std::mem::take(buffer);
        if may_move {
            let written = self.write_moved_output(which, moved.begun, bytes, moved.written);
            // A halt of another activity's write that waited behind this one failed that write.
            if self.sink_errors[which] == Some(libc::EINTR) {
                self.sink_errors[which] = None;
            }
            written
        } else {
            crate::standard_streams::write_rest(which == 1, moved.begun, &bytes[moved.written..])
        }
    }

    /// What the interpreter holds for `which` (0 standard output, 1 standard error).
    #[cfg(unix)]
    fn output_buffer(&mut self, which: usize) -> &mut Vec<u8> {
        if which == 0 {
            &mut self.out
        } else {
            &mut self.trace
        }
    }

    /// Runs `write`: off Unix no write to the standard streams is moved.
    #[cfg(not(unix))]
    pub(crate) fn moving_output<R>(
        &mut self,
        _start: usize,
        write: impl FnOnce(&mut Interp) -> R,
    ) -> R {
        write(self)
    }

    /// Off Unix no wait of a moved write fails.
    #[cfg(not(unix))]
    #[expect(
        clippy::needless_pass_by_ref_mut,
        clippy::unused_self,
        clippy::unnecessary_wraps,
        reason = "the Unix version answers the failure it kept"
    )]
    pub(crate) fn take_output_failure(&mut self) -> Result<(), Failure> {
        Ok(())
    }

    /// Waits for the moved write to `which` to end where the program writes, which lets the others
    /// run: false where the wait did not end with it, or where nothing may wait here, so that the
    /// bytes stay in the buffer. The program's own bytes leave the buffer while it waits, so a halt
    /// that ends the wait drops them alone, and not what others left there.
    #[cfg(unix)]
    fn wait_for_moved_output_here(&mut self, which: usize) -> bool {
        if !self.output_may_move() {
            return false;
        }
        let start = self.output_writing_from();
        let buffer = self.output_buffer(which);
        // Whole where nothing stands before them, so that a long line is not held twice.
        let own = if start == 0 {
            std::mem::take(buffer)
        } else {
            buffer.split_off(start.min(buffer.len()))
        };
        if self.wait_for_moved_output(which) {
            let buffer = self.output_buffer(which);
            if buffer.is_empty() {
                *buffer = own;
            } else {
                buffer.extend_from_slice(&own);
            }
            return true;
        }
        // A halt ended the wait: the write it waited to make failed as one a halt breaks off.
        self.sink_errors[which] = Some(libc::EINTR);
        false
    }

    /// What `.STDIN~CHARS` answers: the bytes left, 1 or 0 for whether data
    /// waits on a live standard input, or `None` when that cannot be learned.
    pub(crate) fn input_remaining(&mut self) -> Option<u64> {
        self.input.remaining()
    }

    /// What `.STDIN~LINES` answers, as [`Interp::input_remaining`] for lines:
    /// their count where `count`, else 1 or 0 for whether any is left.
    pub(crate) fn input_remaining_lines(&mut self, count: bool) -> Option<u64> {
        self.input.remaining_lines(count)
    }

    /// Puts standard input's descriptor offset at `.STDIN`'s read position,
    /// for a child that inherits the descriptor.
    pub(crate) fn sync_input_offset(&self) {
        if let Source::File(file) = &self.input.source {
            file.sync_offset();
        }
    }

    /// Takes `.STDIN`'s read position from the descriptor's offset, after a
    /// child that inherited the descriptor has returned.
    pub(crate) fn adopt_input_offset(&mut self) {
        if let Source::File(file) = &mut self.input.source {
            file.adopt_offset();
        }
    }

    /// The file `.STDIN` reads, when standard input is a regular file.
    pub(crate) fn input_file(&mut self) -> Option<&mut correxxt_core::OpenFile> {
        match &mut self.input.source {
            Source::File(file) => Some(&mut file.open),
            _ => None,
        }
    }

    /// Moves `.STDIN`'s read position to character `position` for a CHARIN
    /// start: `Some(false)` past the end, where nothing moves, and `None`
    /// when standard input is not a regular file.
    pub(crate) fn input_seek_char(&mut self, position: u64) -> Option<bool> {
        match &mut self.input.source {
            Source::File(file) => Some(file.seek_char(position)),
            _ => None,
        }
    }

    /// Moves `.STDIN`'s read position to the start of `line` for a LINEIN
    /// line, or to the end of the file when it has fewer lines: `false` when
    /// standard input is not a regular file.
    pub(crate) fn input_seek_line(&mut self, line: u64) -> bool {
        match &mut self.input.source {
            Source::File(file) => {
                file.seek_line(line);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;

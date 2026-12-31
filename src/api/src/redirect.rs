//! What a redirecting command handler reads and writes through its
//! `RexxIORedirectorContext`: the command's input, each line read when the
//! handler asks for it, and the lines it writes, each handed to its target at
//! the write.

use std::cell::{Cell, OnceCell, RefCell};

/// One command's redirected streams, as a handler sees them.
///
/// Every address `Redirector::read_line` and `Redirector::read_buffer`
/// answer stays valid until this is dropped.
pub struct Redirector {
    /// Whether the command carried any `WITH` configuration: a handler is
    /// handed no I/O context otherwise, and every member answers nothing.
    requested: bool,
    input: Option<Input>,
    output: Option<RefCell<Sink>>,
    error: Option<RefCell<Sink>>,
    /// Output and error resolved to one target, so an error write lands in
    /// the output's lines, in the order the handler wrote them.
    shared: bool,
    /// Whether a write was [`Written::Trapped`] or a read [`Taken::Trapped`].
    trapped: Cell<bool>,
}

/// What became of a line that a handler wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// The target has it.
    Taken,
    /// The target takes its lines once the command has ended.
    Kept,
    /// The target raised a condition, which the host holds for the call.
    Raised,
    /// The target raised a condition that a trap of the code that sent the
    /// command takes, so the target gets nothing more of what the handler
    /// writes.
    Trapped,
}

/// What a handler's read of the input got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// A line, or the text of the rest of the lines.
    Text(Vec<u8>),
    /// Nothing: the input is at its end, or its source raised a condition,
    /// which the host holds for the call.
    Nothing,
    /// The source raised a condition that a trap of the code that sent the
    /// command takes, so the handler reads and writes nothing more.
    Trapped,
}

/// Reads the next line of the input, or where it is told so the rest of the
/// lines, each with the system's line end.
pub(crate) type Take<'a> = &'a mut dyn FnMut(bool) -> Taken;

/// Writes one line to the output, or to the error where it is told so.
type Give<'a> = &'a mut dyn FnMut(bool, &[u8]) -> Written;

/// What the handler has read of the input, NUL-terminated.
#[derive(Default)]
struct Input {
    lines: RefCell<Vec<Box<[u8]>>>,
    /// The buffer of the rest of the lines, made once and answered again after.
    buffer: OnceCell<Box<[u8]>>,
}

/// `text` with the NUL that a C string ends with.
fn terminated(mut text: Vec<u8>) -> Box<[u8]> {
    text.push(0);
    text.into_boxed_slice()
}

/// The lines of one output stream that the command's end writes to the target,
/// and the tail of a buffer that ended before its line did.
#[derive(Default)]
struct Sink {
    lines: Vec<Vec<u8>>,
    pending: Option<Vec<u8>>,
}

/// The line the pending tail `pending` is once it ends, which drops one
/// trailing `\r`.
fn ended(mut pending: Vec<u8>) -> Vec<u8> {
    if pending.ends_with(b"\r") {
        pending.pop();
    }
    pending
}

/// The lines that end in `data`, written after the tail `pending`, and the tail
/// that waits for the next buffer or the end: `\n` and `\r\n` end a line, a
/// `\r\n` split across two buffers included.
fn split_buffer(pending: Option<Vec<u8>>, mut data: &[u8]) -> (Vec<Vec<u8>>, Option<Vec<u8>>) {
    let mut lines = Vec::new();
    if data.is_empty() {
        return (lines, pending);
    }
    if let Some(mut pending) = pending {
        if pending.ends_with(b"\r") && data[0] == b'\n' {
            pending.pop();
            lines.push(pending);
            data = &data[1..];
        } else {
            match scan_line(data) {
                None => {
                    pending.extend_from_slice(data);
                    return (lines, Some(pending));
                }
                Some((end, next)) => {
                    pending.extend_from_slice(&data[..end]);
                    lines.push(pending);
                    data = &data[next..];
                }
            }
        }
    }
    while !data.is_empty() {
        match scan_line(data) {
            None => return (lines, Some(data.to_vec())),
            Some((end, next)) => {
                lines.push(data[..end].to_vec());
                data = &data[next..];
            }
        }
    }
    (lines, None)
}

/// Where the first line of `data` ends and the
/// next begins, or `None` where no line ends in it. A `\r` that is the last
/// byte decides nothing yet.
fn scan_line(data: &[u8]) -> Option<(usize, usize)> {
    for (at, byte) in data.iter().enumerate() {
        match byte {
            b'\r' if at + 1 == data.len() => return None,
            b'\r' if data[at + 1] == b'\n' => return Some((at, at + 2)),
            b'\n' => return Some((at, at + 1)),
            _ => {}
        }
    }
    None
}

impl Redirector {
    /// The context of a command issued with no `WITH` configuration.
    #[must_use]
    pub fn unrequested() -> Redirector {
        Redirector {
            requested: false,
            input: None,
            output: None,
            error: None,
            shared: false,
            trapped: Cell::new(false),
        }
    }

    /// The context of a command which redirects input, output and error as
    /// `input`, `output` and `error` say; `shared` where the last two resolved
    /// to one target.
    #[must_use]
    pub fn new(input: bool, output: bool, error: bool, shared: bool) -> Redirector {
        Redirector {
            requested: true,
            input: input.then(Input::default),
            output: output.then(RefCell::default),
            error: (error && !shared).then(RefCell::default),
            shared: output && error && shared,
            trapped: Cell::new(false),
        }
    }

    #[must_use]
    pub fn requested(&self) -> bool {
        self.requested
    }

    #[must_use]
    pub fn redirects_input(&self) -> bool {
        self.input.is_some()
    }

    #[must_use]
    pub fn redirects_output(&self) -> bool {
        self.output.is_some()
    }

    #[must_use]
    pub fn redirects_error(&self) -> bool {
        self.error.is_some() || self.shared
    }

    #[must_use]
    pub fn same_target(&self) -> bool {
        self.shared
    }

    /// What `take` reads, `None` for nothing or with no input.
    fn taken(&self, take: Take<'_>, rest: bool) -> Option<Box<[u8]>> {
        if self.trapped.get() {
            return None;
        }
        match take(rest) {
            Taken::Text(text) => Some(terminated(text)),
            Taken::Nothing => None,
            Taken::Trapped => {
                self.trapped.set(true);
                None
            }
        }
    }

    /// The next input line's NUL-terminated bytes and its length, or `None`
    /// past the last line or with no input.
    pub(crate) fn read_line(&self, take: Take<'_>) -> Option<(*const u8, usize)> {
        let input = self.input.as_ref()?;
        let line = self.taken(take, false)?;
        let answer = (line.as_ptr(), line.len() - 1);
        input.lines.borrow_mut().push(line);
        Some(answer)
    }

    /// Every input line not yet read, each with the system's line end, as one
    /// NUL-terminated buffer, the same one on every call; `None` with no
    /// input.
    pub(crate) fn read_buffer(&self, take: Take<'_>) -> Option<(*const u8, usize)> {
        let input = self.input.as_ref()?;
        let buffer = match input.buffer.get() {
            Some(buffer) => buffer,
            None => {
                let rest = self.taken(take, true)?;
                input.buffer.get_or_init(|| rest)
            }
        };
        Some((buffer.as_ptr(), buffer.len() - 1))
    }

    /// The sink an output (`error` false) or error write goes to, `None`
    /// where that stream is not redirected or takes nothing more.
    fn sink(&self, error: bool) -> Option<&RefCell<Sink>> {
        if self.trapped.get() {
            None
        } else if error && !self.shared {
            self.error.as_ref()
        } else {
            self.output.as_ref()
        }
    }

    /// `WriteOutput` and `WriteError`: `line` is one line, whatever it holds,
    /// and the pending tail is a line of its own before it. `give` as
    /// [`Redirector::give`]'s.
    pub(crate) fn write(&self, error: bool, line: &[u8], give: Give<'_>) {
        if let Some(sink) = self.sink(error) {
            let pending = sink.borrow().pending.clone();
            let mut lines: Vec<_> = pending.map(ended).into_iter().collect();
            lines.push(line.to_vec());
            self.give(sink, error, lines, None, give);
        }
    }

    /// `WriteOutputBuffer` and `WriteErrorBuffer`. `give` as
    /// [`Redirector::give`]'s.
    pub(crate) fn write_buffer(&self, error: bool, data: &[u8], give: Give<'_>) {
        if let Some(sink) = self.sink(error) {
            let (lines, tail) = split_buffer(sink.borrow().pending.clone(), data);
            self.give(sink, error, lines, tail, give);
        }
    }

    /// Hands `lines` to the target, one at a time, and leaves `tail` pending.
    ///
    /// A condition that the target raises ends the write: the lines behind it
    /// are dropped with the tail, and where the first line raised it, the tail
    /// that was pending before stays so. `sink` is not borrowed while `give`
    /// runs the target's code.
    fn give(
        &self,
        sink: &RefCell<Sink>,
        error: bool,
        lines: Vec<Vec<u8>>,
        tail: Option<Vec<u8>>,
        give: Give<'_>,
    ) {
        for line in lines {
            match give(error && !self.shared, &line) {
                Written::Taken => {}
                Written::Kept => sink.borrow_mut().lines.push(line),
                Written::Raised => return,
                Written::Trapped => {
                    self.trapped.set(true);
                    return;
                }
            }
            sink.borrow_mut().pending = None;
        }
        sink.borrow_mut().pending = tail;
    }

    /// The output lines and the error lines that no target has yet, each
    /// stream's pending tail a line of its own. Under
    /// [`Redirector::same_target`] every line is output.
    #[must_use]
    pub fn finish(self) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let lines = |sink: Option<RefCell<Sink>>| {
            sink.map_or_else(Vec::new, |sink| {
                let mut sink = sink.into_inner();
                sink.lines.extend(sink.pending.map(ended));
                sink.lines
            })
        };
        (lines(self.output), lines(self.error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The target of a redirection that takes its lines at the command's end.
    fn kept(_error: bool, _line: &[u8]) -> Written {
        Written::Kept
    }

    fn written(buffers: &[&[u8]]) -> Vec<Vec<u8>> {
        let redirector = Redirector::new(false, true, false, false);
        for buffer in buffers {
            redirector.write_buffer(false, buffer, &mut kept);
        }
        redirector.finish().0
    }

    /// The lines for the buffer shapes the `FUNCTION` group writes, a `\r\n`
    /// split across two buffers and a trailing `\r` among them.
    #[test]
    fn buffers_split_into_the_oracles_lines() {
        assert_eq!(written(&[b"Line1\r\n"]), [b"Line1".to_vec()]);
        assert_eq!(written(&[b"Line1", b"Line2"]), [b"Line1Line2".to_vec()]);
        assert_eq!(
            written(&[b"Line1\r", b"\nLine2"]),
            [b"Line1".to_vec(), b"Line2".to_vec()]
        );
        assert_eq!(written(&[b"Line3\rLine4"]), [b"Line3\rLine4".to_vec()]);
        assert_eq!(written(&[b"Line1\r", b"Line2"]), [b"Line1\rLine2".to_vec()]);
        assert_eq!(
            written(&[b"\r\nLine1\r\n\r\nLine2\r", b"\nLine3"]),
            [
                b"".to_vec(),
                b"Line1".to_vec(),
                b"".to_vec(),
                b"Line2".to_vec(),
                b"Line3".to_vec()
            ]
        );
        assert_eq!(
            written(&[b"Line1\r", b"\nLine2", b"x\r"]),
            [b"Line1".to_vec(), b"Line2x".to_vec()]
        );
        assert_eq!(written(&[b""]), Vec::<Vec<u8>>::new());
    }

    /// A single-line write ends the pending tail first; an error write under
    /// one target lands among the output lines.
    #[test]
    fn a_line_write_flushes_the_tail_and_one_target_interleaves() {
        let redirector = Redirector::new(false, true, true, true);
        redirector.write_buffer(true, b"a\r", &mut kept);
        redirector.write(true, b"b", &mut kept);
        redirector.write_buffer(false, b"c\nd", &mut kept);
        redirector.write(false, b"z\nw", &mut kept);
        let (output, error) = redirector.finish();
        assert_eq!(
            output,
            [
                b"a".to_vec(),
                b"b".to_vec(),
                b"c".to_vec(),
                b"d".to_vec(),
                b"z\nw".to_vec()
            ]
        );
        assert!(error.is_empty());
    }

    /// Lines then the buffer: the buffer holds only what was not read, and
    /// is the same allocation when asked again.
    #[test]
    fn the_input_buffer_holds_the_unread_lines_once() {
        let mut left = vec![b"l2\n".to_vec(), b"l1".to_vec()];
        let mut take = |_| left.pop().map_or(Taken::Nothing, Taken::Text);
        let redirector = Redirector::new(true, false, false, false);
        let (first, length) = redirector.read_line(&mut take).expect("a first line");
        assert_eq!(length, 2);
        let (buffer, length) = redirector.read_buffer(&mut take).expect("the rest");
        assert_eq!(length, 3);
        assert_ne!(first, buffer);
        assert!(redirector.read_line(&mut take).is_none());
        assert_eq!(redirector.read_buffer(&mut take), Some((buffer, 3)));
        assert!(Redirector::unrequested().read_buffer(&mut take).is_none());
    }

    /// A target gets each whole line at the write. Where it raises for the line that ends the
    /// pending tail, the tail stays and the rest of the buffer is dropped, and after a write that
    /// was trapped it gets nothing more, but the tails that were pending are lines still.
    #[test]
    fn lines_go_to_their_target_until_a_write_is_trapped() {
        let given = RefCell::new(Vec::new());
        let mut give = |error: bool, line: &[u8]| {
            given.borrow_mut().push((error, line.to_vec()));
            match line {
                b"bad" => Written::Raised,
                b"user" => Written::Trapped,
                b"late" => Written::Kept,
                _ => Written::Taken,
            }
        };
        let redirector = Redirector::new(false, true, true, false);
        redirector.write_buffer(false, b"a\nba", &mut give);
        redirector.write_buffer(false, b"d\nb\nc", &mut give);
        redirector.write_buffer(true, b"tail", &mut give);
        redirector.write(false, b"late", &mut give);
        redirector.write(false, b"user", &mut give);
        redirector.write(false, b"never", &mut give);
        redirector.write_buffer(true, b"never\nnever", &mut give);
        let line = |error, text: &[u8]| (error, text.to_vec());
        assert_eq!(
            given.into_inner(),
            [
                line(false, b"a"),
                line(false, b"bad"),
                line(false, b"ba"),
                line(false, b"late"),
                line(false, b"user"),
            ]
        );
        assert_eq!(
            redirector.finish(),
            (vec![b"late".to_vec()], vec![b"tail".to_vec()])
        );
    }
}

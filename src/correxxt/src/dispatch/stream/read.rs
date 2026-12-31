use super::*;
use correxxt_cast::CastFrom;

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
        return read_from(open.flushed_to_seek(), position, len);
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
    let mut waits = false;
    let mut beyond = Vec::new();
    while len > 0 {
        let mut taken = None;
        if would_wait(file, &mut taken) {
            waits = true;
            break;
        }
        if let Some(byte) = taken {
            out.push(byte);
            len -= 1;
            continue;
        }
        let wanted = len.min(chunk.len());
        let room = &mut chunk[..wanted];
        // A pipe that is opened by a machine's name fails a read that is shorter than the message,
        // and loses what it took, so the message is read whole.
        #[cfg(windows)]
        let mut message = Vec::new();
        #[cfg(windows)]
        let room = match crate::host::message_rest(file) {
            Some(rest) if rest > wanted => {
                message.resize(rest, 0);
                &mut message[..]
            }
            _ => room,
        };
        let read = match file.read(room) {
            Ok(read) => read,
            // A signal that ends the wait keeps what this read had taken for the next read, as
            // a LINEIN keeps the part of its line (`r[bif.charin.transient]`).
            Err(error) => {
                open.keep_unread(out);
                return Err(error);
            }
        };
        if read == 0 {
            break;
        }
        let taken = read.min(len);
        out.extend_from_slice(&room[..taken]);
        beyond.extend_from_slice(&room[taken..read]);
        len -= taken;
    }
    // What a message holds beyond this read waits for the next one.
    open.keep_unread(beyond);
    if waits {
        // Everything read so far waits for the read that runs once data has come, or for the
        // next read where a halt ends the wait.
        open.keep_unread(out);
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    Ok(out)
}

thread_local! {
    /// Whether a read of a transient stream that would wait parks instead ([`OffBaton`]).
    static OFF_BATON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The room that [`read_line_from`] reads persistent streams into, empty before the first
    /// read. What a read leaves there is no part of any later read.
    static WINDOW: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// What a read that parked waits on, until its caller takes it ([`take_wait`]).
    static WAITS_ON: std::cell::RefCell<Option<Waiting>> = const { std::cell::RefCell::new(None) };
    /// Whether a read of standard input parked, until its caller takes it ([`take_wait`]).
    static WAITS_FOR_STDIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a read that parked waits for ([`take_wait`]).
pub(super) enum Wait {
    /// Data, the end of input or an error on a pipe or FIFO.
    Descriptor(Waiting),
    /// The chunk of standard input that a pool thread reads ([`crate::scheduler::ParkReason::Input`]).
    Stdin,
}

/// While this lives, a read of a pipe or FIFO that would wait for data answers
/// [`std::io::ErrorKind::WouldBlock`] instead, leaving what it read for the next read, and
/// [`take_wait`] names the descriptor to wait on, so that the activity waits off the baton
/// (`bif.linein.transient`).
pub(super) struct OffBaton {
    before: bool,
}

/// The descriptor that a read which would have waited waits on instead, or on Windows the pipe,
/// and the descriptor that it is, where the read made one for the wait, which must stay open while
/// the wait polls it.
pub(super) struct Waiting {
    #[cfg(any(unix, windows))]
    pub source: crate::builtin::rxsock::DataSource,
    #[cfg(unix)]
    pub watch: Option<std::os::fd::OwnedFd>,
}

impl OffBaton {
    pub(super) fn enter() -> OffBaton {
        WAITS_ON.set(None);
        WAITS_FOR_STDIN.set(false);
        OffBaton {
            before: OFF_BATON.replace(true),
        }
    }
}

impl Drop for OffBaton {
    fn drop(&mut self) {
        OFF_BATON.set(self.before);
    }
}

/// What a read that answered [`std::io::ErrorKind::WouldBlock`], or parked for standard input,
/// waits for.
pub(super) fn take_wait() -> Option<Wait> {
    if WAITS_FOR_STDIN.take() {
        WAITS_ON.set(None);
        return Some(Wait::Stdin);
    }
    WAITS_ON.take().map(Wait::Descriptor)
}

/// Whether a read has parked since the [`OffBaton`] was entered.
pub(super) fn waits() -> bool {
    WAITS_ON.with_borrow(Option::is_some) || WAITS_FOR_STDIN.get()
}

/// Whether a read of standard input that would wait parks instead, as one of a pipe does
/// ([`OffBaton`]).
pub(super) fn parks() -> bool {
    OFF_BATON.get()
}

/// Records that a read of standard input parks until its chunk comes ([`take_wait`]).
pub(super) fn park_for_stdin() {
    WAITS_FOR_STDIN.set(true);
}

/// Whether a read of `file` now would wait, where an [`OffBaton`] lives: no data, no end of input
/// and no error is ready on it. A terminal is read as before, and so is a file whose readiness
/// cannot be learned. A byte that learning it took is put in `taken`, for the caller to read
/// first.
#[cfg(unix)]
#[cfg_attr(
    not(target_vendor = "apple"),
    expect(
        clippy::needless_pass_by_ref_mut,
        reason = "only Apple's systems take a byte to learn it"
    )
)]
fn would_wait(file: &std::fs::File, taken: &mut Option<u8>) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::os::fd::AsRawFd as _;
    if !OFF_BATON.get() || std::io::IsTerminal::is_terminal(file) {
        return false;
    }
    let zero = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut polled = [PollFd::new(file, PollFlags::IN)];
    let ready = match poll(&mut polled, Some(&zero)) {
        Ok(_) => !polled[0].revents().is_empty(),
        Err(_) => true,
    };
    if ready {
        return false;
    }
    // A FIFO is watched through a descriptor of its own on Apple's systems, whose `poll` of the
    // FIFO never reports that its writers have gone ([`crate::host::fifo_watch`]); the wait polls
    // that descriptor in the FIFO's place, and wakes there when data comes or its timer fires.
    // Neither reports the end of input itself, where a read that does not wait answers it, so
    // that read decides first.
    #[cfg(target_vendor = "apple")]
    let watch = if crate::host::is_fifo(std::os::fd::AsFd::as_fd(file)) {
        match crate::host::read_without_waiting(file) {
            crate::host::Unwaited::Byte(byte) => {
                *taken = Some(byte);
                return false;
            }
            crate::host::Unwaited::End => return false,
            crate::host::Unwaited::Nothing => {}
        }
        crate::host::fifo_watch(std::os::fd::AsFd::as_fd(file))
    } else {
        None
    };
    #[cfg(not(target_vendor = "apple"))]
    let watch: Option<std::os::fd::OwnedFd> = None;
    #[cfg(not(target_vendor = "apple"))]
    let _ = &taken;
    let source = watch
        .as_ref()
        .map_or_else(|| file.as_raw_fd(), std::os::fd::AsRawFd::as_raw_fd);
    WAITS_ON.set(Some(Waiting { source, watch }));
    true
}

/// [`would_wait`] for a pipe, the one transient stream of Windows whose state can be asked.
#[cfg(windows)]
fn would_wait(file: &std::fs::File, _taken: &mut Option<u8>) -> bool {
    if !OFF_BATON.get() || !crate::host::pipe_is_empty(file) {
        return false;
    }
    // The wait has a handle of its own, since the stream's file goes back to the stream.
    let Ok(source) = file.try_clone() else {
        return false;
    };
    WAITS_ON.set(Some(Waiting {
        source: std::sync::Arc::new(source),
    }));
    true
}

#[cfg(not(any(unix, windows)))]
fn would_wait(_file: &std::fs::File, _taken: &mut Option<u8>) -> bool {
    false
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
        let mut taken = None;
        if would_wait(open.flushed(), &mut taken) {
            return false;
        }
        if let Some(byte) = taken {
            open.lookahead = Lookahead::Byte(byte);
            return true;
        }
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

/// One line that a read has taken from a stream.
pub(super) struct LineRead {
    pub text: Vec<u8>,
    /// The position after the line and its line end.
    pub next: i64,
    /// Whether a line end was read; a last line can have none.
    pub ended: bool,
}

/// One line from `position`, and the position after it. The line drops its
/// terminating `\n` and the `\r` immediately before that -- a bare `\r` is
/// data -- and a final unterminated line is still a line.
/// `None` at the end of the file. A transient stream is read a byte at a
/// time, so nothing after the line end is taken from it.
pub(super) fn read_line_from(
    open: &mut correxxt_core::OpenFile,
    position: u64,
) -> std::io::Result<Option<LineRead>> {
    if open.transient {
        return read_line_chunks(open, position, &mut []);
    }
    WINDOW.with_borrow_mut(|window| {
        window.resize(CHUNK, 0);
        read_line_chunks(open, position, window)
    })
}

/// An empty scratch leaves transient streams on the one-byte path.
/// Persistent streams fill their scratch in place, or stop at a short read that
/// holds a line end; nothing read is used past this call, since another handle
/// can change the bytes before the next read.
fn read_line_chunks(
    open: &mut correxxt_core::OpenFile,
    position: u64,
    scratch: &mut [u8],
) -> std::io::Result<Option<LineRead>> {
    let mut line = Vec::new();
    let mut at = position;
    loop {
        let transient;
        let chunk = if scratch.is_empty() {
            // A signal that ends the wait keeps the part of the line read so
            // far for the next read (`r[bif.linein.transient]`).
            transient = match read_at(open, at, 1) {
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    open.keep_unread(line);
                    return Err(error);
                }
                read => read?,
            };
            transient.as_slice()
        } else {
            let count = open.read_window(at.saturating_sub(1), scratch, Some(b'\n'))?;
            &scratch[..count]
        };
        if chunk.is_empty() {
            return Ok(if line.is_empty() {
                None
            } else {
                Some(LineRead {
                    text: line,
                    next: as_position(at),
                    ended: false,
                })
            });
        }
        match chunk.iter().position(|byte| *byte == b'\n') {
            Some(end) => {
                line.extend_from_slice(&chunk[..end]);
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(Some(LineRead {
                    text: line,
                    next: as_position(at + u64::cast_from(end) + 1),
                    ended: true,
                }));
            }
            None => {
                line.extend_from_slice(chunk);
                at += u64::cast_from(chunk.len());
            }
        }
    }
}

/// Whether data waits on a transient stream. A pipe waits until a byte arrives or its input ends,
/// as on a Unix-like system (`r[bif.chars.transient]`), and one that a halt ended answers 0
/// until the next read. Anything else, such as a console, is asked as it stands.
#[cfg(windows)]
pub(super) fn transient_has_data(open: &mut correxxt_core::OpenFile) -> bool {
    use crate::host::PipeState;
    use correxxt_core::Lookahead;
    use std::io::Read as _;
    // `None` for a pipe that is empty and can still get data.
    let look = |file: &std::fs::File| match crate::host::pipe_state(file) {
        None => Some(true),
        Some(PipeState::Ended) => Some(false),
        Some(PipeState::Holds(bytes)) => (bytes > 0).then_some(true),
    };
    if open.has_unread() {
        return true;
    }
    match open.lookahead {
        Lookahead::Byte(_) => return true,
        Lookahead::Interrupted => return false,
        Lookahead::Nothing => {}
    }
    if let Some(waiting) = look(open.file()) {
        return waiting;
    }
    if would_wait(open.flushed(), &mut None) {
        return false;
    }
    // Data that has come since stays in the pipe: a byte cannot be taken from a message
    // ([`read_at`]).
    if let Some(waiting) = look(open.file()) {
        return waiting;
    }
    // The read waits here where it cannot park.
    let mut byte = [0u8];
    let read = open.flushed().read(&mut byte);
    if matches!(read, Ok(1)) {
        open.lookahead = Lookahead::Byte(byte[0]);
    }
    matches!(read, Ok(1))
}

/// Whether data waits on a transient stream, from the count the host
/// reports, without waiting.
#[cfg(not(any(unix, windows)))]
pub(super) fn transient_has_data(open: &correxxt_core::OpenFile) -> bool {
    open.has_unread()
        || matches!(open.lookahead, correxxt_core::Lookahead::Byte(_))
        || crate::host::bytes_waiting(open.file()).is_none_or(|bytes| bytes > 0)
}

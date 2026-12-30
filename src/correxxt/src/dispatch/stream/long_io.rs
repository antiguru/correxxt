//! Writes that run on a pool thread while the other activities run: a long write, and a write to
//! a pipe or FIFO that has no room for it yet.
//!
//! Such a write runs whole, as one call of [`correxxt_core::OpenFile::write`], on a thread of the
//! interpreter's pool, and the writing activity waits off the baton until it has ended
//! (`r[conc.activities.deviation.16]`). The stream's guard lock stays with the activity for the
//! wait, so that another activity's write, read or close of the same stream object waits until
//! the write has ended, and the bytes of one write stay together. A write is not cut into pieces:
//! an append that the system makes in one go, and a write to a pipe of no more than the pipe
//! writes at once, reach the file as they did.
//!
//! A halt ends a write to a pipe or FIFO that waits for room: the writing thread is signalled
//! until it has stopped, as a halted FIFO open's helper is, and the write fails as an interrupted
//! call does (`r[bif.charout.apart]`). A write to a file is not broken off: it ends on its own.

#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(unix, windows))]
use std::sync::{Arc, Mutex, PoisonError};

use correxxt_core::{ObjRef, OpenFile};

use super::{StreamStatus, notready, position_after, require_mut, write_open};
#[cfg(any(unix, windows))]
use crate::builtin::rxsock::{EndMark, park_external, park_external_native, take_external};
use crate::dispatch::NativeStarted;
use crate::{Failure, Interp};

/// The length from which a write runs on a pool thread, whatever the stream: the handing over
/// costs a few microseconds, which a write of this length takes many times over. A write to a
/// file of a few megabytes takes the most of a turn.
const LONG: usize = 1 << 20;

/// Whether a write of `len` bytes to `open` runs on a pool thread: a long one, and one to a pipe
/// or FIFO that reaches its descriptor while the descriptor has no room. A write of no more than
/// [`correxxt_core::STREAM_BUFFER`] bytes to a pipe with room for one is held or written at once,
/// as `poll` reports room for that many; a longer one may wait for the reader, however much room
/// there is.
#[inline(always)]
pub(super) fn runs_apart(open: &OpenFile, len: usize) -> bool {
    !cfg!(target_family = "wasm") && (len >= LONG || (open.transient && transient_apart(open, len)))
}

/// [`runs_apart`] for a pipe or FIFO.
#[cold]
#[inline(never)]
fn transient_apart(open: &OpenFile, len: usize) -> bool {
    len > correxxt_core::STREAM_BUFFER || !has_room(open)
}

/// Whether `open`'s descriptor takes a write now without waiting; a descriptor whose state cannot
/// be learned is taken to.
#[cfg(unix)]
fn has_room(open: &OpenFile) -> bool {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let zero = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut polled = [PollFd::new(open.file(), PollFlags::OUT)];
    match poll(&mut polled, Some(&zero)) {
        Ok(_) => !polled[0].revents().is_empty(),
        Err(_) => true,
    }
}

/// A pipe on Windows is written as before: no write to one runs apart for want of room.
#[cfg(not(unix))]
fn has_room(_open: &OpenFile) -> bool {
    true
}

/// What the pool thread hands back: the stream's open file and how its write ended.
type Done = (OpenFile, std::io::Result<()>);

/// What a write that runs apart holds while its activity waits.
#[cfg(any(unix, windows))]
struct Apart {
    done: Arc<Mutex<Option<Done>>>,
    mark: Arc<EndMark>,
    /// The stream's guard lock, held for the wait: the bits of its object and its scope, as a
    /// read's wait holds them.
    guard: Option<(u64, u64)>,
    at: i64,
    len: usize,
    /// The answer of a write that fails.
    failed: Vec<u8>,
    /// What a halt ends the write with, for a write to a pipe or FIFO.
    #[cfg(unix)]
    halting: Option<Halting>,
}

/// What a halt of a write to a pipe or FIFO needs: the flag that has the write stop, and the
/// thread that writes, to signal while it writes.
#[cfg(unix)]
pub(crate) struct Halting {
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) writer: Arc<Mutex<Option<crate::signal::Interrupter>>>,
    /// How often a halt has signalled the writer without the write's having ended; 0 where no
    /// halt is being served.
    pub(crate) tries: u32,
}

#[cfg(unix)]
impl Halting {
    /// A write that no halt has told to stop yet.
    pub(crate) fn new() -> Halting {
        Halting {
            stop: Arc::new(AtomicBool::new(false)),
            writer: Arc::new(Mutex::from(None)),
            tries: 0,
        }
    }
}

/// Writes `bytes` at `at` (1-based) with `open`, which the caller has taken off the stream
/// `receiver`, on a pool thread while the activity waits off the baton; then puts `open` back and
/// answers `0`, or `failed` with `NOTREADY` raised where the write failed. Where no pool thread
/// can be had, the write runs here.
pub(super) fn write(
    interp: &mut Interp,
    receiver: ObjRef,
    open: OpenFile,
    at: i64,
    bytes: Vec<u8>,
    failed: Vec<u8>,
) -> Result<NativeStarted, Failure> {
    #[cfg(any(unix, windows))]
    if let Ok(Some(worker)) = interp.pool.reserve() {
        return run_apart(interp, receiver, worker, open, at, bytes, failed);
    }
    let mut open = open;
    let result = write_open(&mut open, at, &bytes);
    let len = bytes.len();
    finish(interp, receiver, (open, result), at, len, failed).map(NativeStarted::Ran)
}

/// [`write()`] on `worker`.
#[cfg(any(unix, windows))]
fn run_apart(
    interp: &mut Interp,
    receiver: ObjRef,
    worker: crate::scheduler::Worker,
    open: OpenFile,
    at: i64,
    bytes: Vec<u8>,
    failed: Vec<u8>,
) -> Result<NativeStarted, Failure> {
    let done = Arc::new(Mutex::from(None));
    let mark = EndMark::unregistered();
    let len = bytes.len();
    let (posted, ended) = (Arc::clone(&done), Arc::clone(&mark));
    #[cfg(unix)]
    let halting = open.transient.then(Halting::new);
    #[cfg(unix)]
    let signalled = halting
        .as_ref()
        .map(|halting| (Arc::clone(&halting.stop), Arc::clone(&halting.writer)));
    worker.run(Box::new(move || {
        let mut open = open;
        #[cfg(unix)]
        if let Some((stop, writer)) = &signalled {
            *writer.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(crate::signal::Interrupter::here());
            let stop = Arc::clone(stop);
            open.stop_writes_on(Some(correxxt_core::WriteStop(Arc::new(move |file| {
                stop.load(Ordering::SeqCst) && !takes_soon(file)
            }))));
        }
        let result = write_open(&mut open, at, &bytes);
        // Once the writer is taken back under its lock no signal reaches this thread, which
        // goes on to the pool's next work; one sent before is taken before the lock is.
        #[cfg(unix)]
        if let Some((_, writer)) = &signalled {
            *writer.lock().unwrap_or_else(PoisonError::into_inner) = None;
            open.stop_writes_on(None);
        }
        *posted.lock().unwrap_or_else(PoisonError::into_inner) = Some((open, result));
        ended.end();
    }));
    // The stream's guard lock goes with a wait off the stack, and is released once the write has
    // answered. A pinned wait runs inside this call, whose end releases it as for any write.
    let guard = if interp.activity.pin_depth == 0 {
        (interp.activity.scoped_guard.take()).map(|key| (key.object.bits(), key.scope.bits()))
    } else {
        None
    };
    let apart = Apart {
        done,
        mark: Arc::clone(&mark),
        guard,
        at,
        len,
        failed,
        #[cfg(unix)]
        halting,
    };
    park_external_native(interp, mark, Box::new(apart), receiver, written)
}

/// [`write()`]'s continuation, once its activity has woken: the answer once the pool thread has
/// written, after which the stream's guard lock is released. A halt that wakes the activity first
/// is raised once the write has answered; on a pipe or FIFO it signals the writer, after each
/// pause off the baton, until the write has ended, so that a write that waits for room fails as
/// interrupted ([`signal_writer`]).
#[cfg(any(unix, windows))]
fn written(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((ended, held)) = take_external(interp) else {
        return Err(crate::Loud::scheduler_inconsistency("a write resumed with no wait").into());
    };
    let mut apart = apart(held)?;
    // Only a pipe's write on Unix is signalled when a halt comes.
    #[cfg(unix)]
    let mut halted = ended.halted;
    #[cfg(not(unix))]
    let _ = ended;
    // A continuation the root driver resumed records its next park; one a pinned wait resumed
    // waits here, in a loop, so that no wait nests in another.
    let pinned = !interp.activity.resuming;
    let done = loop {
        if let Some(done) = apart
            .done
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            break done;
        }
        #[cfg(unix)]
        let pause = (apart.halting.as_mut())
            .and_then(|halting| signal_writer(halting, halted))
            .map(|pause| interp.now() + pause);
        #[cfg(not(unix))]
        let pause = None;
        let mark = Arc::clone(&apart.mark);
        if !pinned {
            return park_external(interp, Vec::new(), pause, mark, apart, receiver, written);
        }
        let (again, held) = crate::builtin::rxsock::wait_external_pinned(
            interp,
            Vec::new(),
            pause,
            mark,
            apart,
            receiver,
        )?;
        #[cfg(unix)]
        {
            halted = again.halted;
        }
        #[cfg(not(unix))]
        let _ = again;
        apart = self::apart(held)?;
    };
    let guard = apart.guard;
    let answered = finish(interp, receiver, done, apart.at, apart.len, apart.failed);
    if let Some((object, scope)) = guard
        && let (Some(object), Some(scope)) = (
            super::handle_from_bits(object),
            super::handle_from_bits(scope),
        )
    {
        interp.release_guard(crate::guards::GuardKey { object, scope });
    }
    answered
}

/// Signals the thread that writes to a pipe or FIFO where a halt is being served, `halted` saying
/// that one has just come: the pause until the next signal, or `None` where no halt is served.
/// The signals go on until the write has ended: every [`super::FIFO_HALT_PAUSE`] at first, and
/// every [`SLOW_HALT_PAUSE`] once [`super::FIFO_HALT_TRIES`] have not ended it, as where the
/// process restarts the write after the signal or blocks it. The write stays told to stop, so
/// that it stops where the pipe then takes nothing for [`ROOM_AFTER_A_HALT`], also where a reader
/// drains the pipe for a while after the halt and then stops.
#[cfg(unix)]
pub(crate) fn signal_writer(halting: &mut Halting, halted: bool) -> Option<std::time::Duration> {
    if halted {
        halting.tries = halting.tries.max(1);
    }
    if halting.tries == 0 {
        return None;
    }
    // The flag first, so that a write the signal ends, or one that it finds just ended short,
    // stops; a signal that comes before the write has begun to wait is sent again.
    halting.stop.store(true, Ordering::SeqCst);
    if let Some(writer) = halting
        .writer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        writer.interrupt();
    }
    let pause = if halting.tries > super::FIFO_HALT_TRIES {
        SLOW_HALT_PAUSE
    } else {
        super::FIFO_HALT_PAUSE
    };
    halting.tries = halting.tries.saturating_add(1);
    Some(pause)
}

/// The pause between two signals to a halted write that [`super::FIFO_HALT_TRIES`] signals have
/// not ended.
#[cfg(unix)]
const SLOW_HALT_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// How long a halted write to a pipe or FIFO goes on waiting for room: a reader that reads makes
/// room within it, and one that reads nothing leaves the write to stop, as a halted write to the
/// standard output does. A pipe reports room only for `PIPE_BUF` bytes, on Linux once a whole page
/// of it is free, so a reader that takes 1 KiB every 50 ms makes room every 200 ms.
#[cfg(unix)]
const ROOM_AFTER_A_HALT: std::time::Duration = std::time::Duration::from_millis(500);

/// Whether `file` takes more within [`ROOM_AFTER_A_HALT`]: `poll` reports it ready for output, or
/// reports an error or a hang-up, which the write then answers. The halt's signals, which go on
/// while the write does, do not shorten the wait.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "a host thread's wait for room in a pipe after a halt, not a wait of the program"
)]
fn takes_soon(file: &std::fs::File) -> bool {
    use std::os::fd::AsFd as _;
    let deadline = std::time::Instant::now() + ROOM_AFTER_A_HALT;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Ok(timeout) = rustix::time::Timespec::try_from(left) else {
            return false;
        };
        let fd = file.as_fd();
        let mut ready = [rustix::event::PollFd::new(
            &fd,
            rustix::event::PollFlags::OUT,
        )];
        match rustix::event::poll(&mut ready, Some(&timeout)) {
            Ok(found) => return found > 0,
            Err(rustix::io::Errno::INTR) if !left.is_zero() => {}
            Err(_) => return false,
        }
    }
}

/// The state a write's wait held, back from the wait.
#[cfg(any(unix, windows))]
fn apart(held: Box<dyn std::any::Any + Send>) -> Result<Box<Apart>, Failure> {
    held.downcast::<Apart>().map_err(|_| {
        crate::Loud::scheduler_inconsistency("a write resumed with another wait's state").into()
    })
}

/// Puts the open file back on the stream and answers as a write at `at` of `len` bytes that
/// ended as `done` says.
fn finish(
    interp: &mut Interp,
    receiver: ObjRef,
    done: Done,
    at: i64,
    len: usize,
    failed: Vec<u8>,
) -> Result<Option<ObjRef>, Failure> {
    let (mut open, result) = done;
    if result.is_ok() {
        open.write_position = position_after(at, len);
    }
    let transient = open.transient;
    require_mut(interp, receiver)?.open = Some(open);
    match result {
        Ok(()) => Ok(Some(interp.text(b"0"))),
        Err(error) => {
            let errno = error.raw_os_error().unwrap_or(interrupted(&error));
            // The halt that broke the write off is the writing clause's HALT, raised ahead of its
            // NOTREADY as a halted write to the standard output's is: a `CALL ON HALT` handler
            // runs as that clause ends, and a `SIGNAL ON HALT` trap, or none, ends the clause now
            // (`r[bif.charout.apart]`).
            #[cfg(unix)]
            if transient && errno == libc::EINTR {
                interp.raise_write_halt()?;
            }
            #[cfg(not(unix))]
            let _ = transient;
            notready(interp, receiver, StreamStatus::Error(errno), failed)
        }
    }
}

/// The error number of `error` that has none: `EINTR` for a write that a halt stopped after the
/// system had ended it short, 0 otherwise.
fn interrupted(error: &std::io::Error) -> i32 {
    #[cfg(unix)]
    if error.kind() == std::io::ErrorKind::Interrupted {
        return libc::EINTR;
    }
    let _ = error;
    0
}

#[cfg(test)]
mod tests;

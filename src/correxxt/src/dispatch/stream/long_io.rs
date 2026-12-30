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
    worker.run(Box::new(move || {
        let mut open = open;
        let result = write_open(&mut open, at, &bytes);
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
    };
    park_external_native(interp, mark, Box::new(apart), receiver, written)
}

/// [`write()`]'s continuation, once its activity has woken: the answer once the pool thread has
/// written, after which the stream's guard lock is released. Nothing ends the write before that:
/// a halt that wakes the activity first is raised once the write has answered.
#[cfg(any(unix, windows))]
fn written(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((_, held)) = take_external(interp) else {
        return Err(crate::Loud::scheduler_inconsistency("a write resumed with no wait").into());
    };
    let mut apart = apart(held)?;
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
        let mark = Arc::clone(&apart.mark);
        if !pinned {
            return park_external(interp, Vec::new(), None, mark, apart, receiver, written);
        }
        let (_, held) = crate::builtin::rxsock::wait_external_pinned(
            interp,
            Vec::new(),
            None,
            mark,
            apart,
            receiver,
        )?;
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
    require_mut(interp, receiver)?.open = Some(open);
    match result {
        Ok(()) => Ok(Some(interp.text(b"0"))),
        Err(error) => {
            let errno = error.raw_os_error().unwrap_or(0);
            notready(interp, receiver, StreamStatus::Error(errno), failed)
        }
    }
}

#[cfg(test)]
mod tests;

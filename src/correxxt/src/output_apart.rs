//! Writes of the program to its own standard output and standard error that wait for room: once a
//! write has waited a slice, a thread of the interpreter's pool writes the rest while the writing
//! activity waits off the baton and the other activities run (`r[conc.activities.deviation.16]`),
//! as for a long write to a stream. Any halt of the writing activity ends such a write where the
//! stream then takes nothing for half a second: a halting signal, a message's `halt` and one that
//! native code asks for (`r[instr.say.halt]`, `r[bif.charout.std.halt]`).
//!
//! A SAY, a CHAROUT, LINEOUT or method of `.OUTPUT`, `.ERROR`, `STDOUT` or `STDERR`, a trace line
//! and an error report write in this way ([`Interp::moving_output`]). What the interpreter writes
//! before a command or before it idles still waits on the interpreter's thread, so that nothing it
//! leaves behind is written out of turn. While a moved write lasts, a later write of the program to
//! the same stream waits for it to end, so the bytes of each stream stay in the order the program
//! wrote them; a write that may not wait leaves its bytes in the buffer for the next one.

use std::sync::{Arc, Mutex, PoisonError};

use crate::builtin::apart::Halting;
use crate::builtin::rxsock::{EndMark, wait_external_pinned};
use crate::{Failure, Interp};

/// A write that a thread of the pool makes: how it ended, once it has, and the waits that end with
/// it.
pub(crate) struct Moved {
    state: Mutex<MovedState>,
}

#[derive(Default)]
struct MovedState {
    ended: bool,
    /// How the write ended, until the writing activity takes it.
    done: Option<std::io::Result<()>>,
    /// The waits of later writes to the same stream, ended with this one.
    followers: Vec<Arc<EndMark>>,
}

impl Moved {
    fn state(&self) -> std::sync::MutexGuard<'_, MovedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the write has ended.
    fn ended(&self) -> bool {
        self.state().ended
    }

    /// Records how the write ended and ends the waits that follow it.
    fn end(&self, result: std::io::Result<()>) {
        let followers = {
            let mut state = self.state();
            state.ended = true;
            state.done = Some(result);
            std::mem::take(&mut state.followers)
        };
        for follower in followers {
            follower.end();
        }
    }

    /// How the write ended, once, or `None` while it lasts.
    fn result(&self) -> Option<std::io::Result<()>> {
        // The wait that a test has fail comes also for a write that has ended before it.
        #[cfg(test)]
        if tests::FAIL_WAIT.get() {
            return None;
        }
        self.state().done.take()
    }

    /// Has `mark` end once the write has ended: false where it has already ended.
    fn follow(&self, mark: &Arc<EndMark>) -> bool {
        let mut state = self.state();
        if state.ended {
            return false;
        }
        state.followers.push(Arc::clone(mark));
        true
    }
}

/// The interpreter's moved writes, one for each of standard output and standard error at most.
#[derive(Default)]
pub(crate) struct Moves {
    /// Where in its stream's buffer the program's write that may be moved now begins, or `None`
    /// where no write may be moved ([`Interp::moving_output`]).
    writing: Option<usize>,
    lasting: [Option<Arc<Moved>>; 2],
    /// What the wait of a moved write ended in, such as the HALT that a `CALL ON HALT` trap raises
    /// in a wait, for the write's caller to answer ([`Interp::take_output_failure`]).
    failure: Option<Failure>,
}

impl Interp {
    /// Runs `write`, in which a write to the program's own standard output or standard error that
    /// waits for room is moved to a thread of the pool. The write's bytes begin at `start` in its
    /// stream's buffer. What its wait ended in is answered after.
    #[inline(always)]
    pub(crate) fn moving_output<R>(
        &mut self,
        start: usize,
        write: impl FnOnce(&mut Interp) -> R,
    ) -> R {
        let outer = self.output_moves.writing.replace(start);
        let answer = write(self);
        self.output_moves.writing = outer;
        answer
    }

    /// What the wait of a write that [`Interp::moving_output`] moved ended in, other than the
    /// write's own result.
    #[inline(always)]
    pub(crate) fn take_output_failure(&mut self) -> Result<(), Failure> {
        if self.output_moves.failure.is_none() {
            return Ok(());
        }
        self.take_kept_output_failure()
    }

    /// [`Interp::take_output_failure`] where it holds one.
    #[cold]
    #[inline(never)]
    fn take_kept_output_failure(&mut self) -> Result<(), Failure> {
        self.output_moves.failure.take().map_or(Ok(()), Err)
    }

    /// Whether a write to the stream `which` (0 standard output, 1 standard error) that the
    /// program makes now may be moved.
    pub(crate) fn output_may_move(&self) -> bool {
        self.output_moves.writing.is_some() && self.output_moves.failure.is_none()
    }

    /// Where the write that may be moved now begins in its stream's buffer.
    pub(crate) fn output_writing_from(&self) -> usize {
        self.output_moves.writing.unwrap_or(0)
    }

    /// Whether the program has written something that waits in its buffer behind a moved write.
    pub(crate) fn output_waits_behind_a_moved_write(&self) -> bool {
        (self.output_moved_lasts(0) && !self.out.is_empty())
            || (self.output_moved_lasts(1) && !self.trace.is_empty())
    }

    /// Leaves the moved writes that last to the parent, in a forked process: the threads that make
    /// them are the parent's.
    pub(crate) fn leave_moved_output(&mut self) {
        self.output_moves.lasting = Default::default();
    }

    /// Whether a moved write to `which` still lasts.
    #[inline(always)]
    pub(crate) fn output_moved_lasts(&self, which: usize) -> bool {
        self.output_moves.lasting[which]
            .as_ref()
            .is_some_and(|moved| !moved.ended())
    }

    /// Waits off the baton until `mark` ends, `deadline` passes or a halt comes, answering whether
    /// a halt ended the wait. The other activities run meanwhile, and what they write is not part
    /// of the [`Interp::moving_output`] that this activity waits in, so its permission does not
    /// hold for them.
    fn wait_while_others_run(
        &mut self,
        deadline: Option<std::time::Instant>,
        mark: Arc<EndMark>,
    ) -> Result<bool, Failure> {
        #[cfg(test)]
        if tests::FAIL_WAIT.take() {
            return Err(crate::Raised::insufficient_stack().into());
        }
        let writing = self.output_moves.writing.take();
        let waited = wait_external_pinned(
            self,
            Vec::new(),
            deadline,
            mark,
            Box::new(()),
            correxxt_core::ObjRef::NIL,
        );
        self.output_moves.writing = writing;
        waited.map(|(ended, _)| ended.halted)
    }

    /// Waits, while the other activities run, until no moved write to `which` lasts: true where it
    /// ended, false where a halt ended the wait, or its failure was kept for the caller.
    pub(crate) fn wait_for_moved_output(&mut self, which: usize) -> bool {
        loop {
            let Some(moved) = self.output_moves.lasting[which].clone() else {
                return true;
            };
            let mark = EndMark::unregistered();
            if !moved.follow(&mark) {
                return true;
            }
            match self.wait_while_others_run(None, mark) {
                Ok(true) => return false,
                Ok(false) => {}
                Err(failure) => {
                    self.output_moves.failure = Some(failure);
                    return false;
                }
            }
        }
    }

    /// Writes `bytes` from `written` on, the rest of a write to `which` that waited for room after
    /// it had begun with `begun` halting signals, on a thread of the pool while the activity waits
    /// off the baton. Each halt that wakes the activity signals that thread until the write has
    /// ended, as for a write to a pipe that waits for room, and the write then breaks off where the
    /// stream takes nothing for half a second. Where no thread can be had, the write goes on here.
    pub(crate) fn write_moved_output(
        &mut self,
        which: usize,
        begun: u32,
        bytes: Vec<u8>,
        written: usize,
    ) -> std::io::Result<()> {
        let error = which == 1;
        let Ok(Some(worker)) = self.pool.reserve() else {
            return crate::standard_streams::write_rest(error, begun, &bytes[written..]);
        };
        let moved = Arc::new(Moved {
            state: Mutex::default(),
        });
        let mark = EndMark::unregistered();
        let mut halting = Halting::default();
        let halted = halting.worker();
        let (write, ended) = (Arc::clone(&moved), Arc::clone(&mark));
        worker.run(Box::new(move || {
            halted.begin();
            let result =
                crate::standard_streams::write_moved(error, begun, &bytes[written..], &|| {
                    halted.told()
                });
            halted.end();
            write.end(result);
            ended.end();
        }));
        self.output_moves.lasting[which] = Some(Arc::clone(&moved));
        let mut halted = false;
        let result = loop {
            if let Some(result) = moved.result() {
                break result;
            }
            let pause = halting.signal(halted).map(|pause| self.now() + pause);
            match self.wait_while_others_run(pause, Arc::clone(&mark)) {
                Ok(woken) => halted = woken,
                Err(failure) => {
                    // The write ends before the failure is answered, so that nothing of it is
                    // written after the clause has gone on.
                    self.output_moves.failure = Some(failure);
                    break end_moved_write(&moved, &mut halting);
                }
            }
        };
        if (self.output_moves.lasting[which].as_ref()).is_some_and(|last| Arc::ptr_eq(last, &moved))
        {
            self.output_moves.lasting[which] = None;
        }
        result
    }
}

/// Signals the thread that writes `moved`, told to stop, until the write has ended, and answers
/// how it ended: within half a second of the stream's last taking anything.
#[expect(
    clippy::disallowed_methods,
    reason = "a wait for a moved write told to stop, which ends where the stream takes nothing"
)]
fn end_moved_write(moved: &Moved, halting: &mut Halting) -> std::io::Result<()> {
    loop {
        if let Some(result) = moved.result() {
            return result;
        }
        let pause = halting
            .signal(true)
            .unwrap_or(std::time::Duration::from_millis(10));
        std::thread::sleep(pause);
    }
}

#[cfg(test)]
mod tests;

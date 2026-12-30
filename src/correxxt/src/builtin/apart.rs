//! Routines whose work runs on a pool thread while the other activities run, such as a copy of a
//! long file.
//!
//! The work runs whole on a thread of the interpreter's pool, and the calling activity waits off
//! the baton until it has ended. A halt that comes during the work of `run` is raised once the
//! routine has answered; it ends the work of `run_until_halted`, which waits for another process or
//! for a key.

#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
#[cfg(unix)]
use std::sync::{Condvar, MutexGuard};

use correxxt_core::ObjRef;

use crate::builtin::rxsock::{EndMark, park_external, take_external};
use crate::{Failure, Interp};

/// What a routine that waits for its work holds: the work's end, and the answer made from it.
struct Apart {
    mark: Arc<EndMark>,
    answer: Box<dyn FnOnce(&mut Interp) -> Result<ObjRef, Failure> + Send>,
    /// What a halt ends the work with, where one does.
    #[cfg(unix)]
    halting: Option<Halting>,
}

/// How a halt ends work on another thread that waits in a call of the system: it tells the work
/// to stop, and signals the thread until it has. So does the end of an instance whose activity still
/// waits, as when another activity ends the program with an error that nothing traps: what the work
/// has changed outside the program, such as a terminal's settings, is put right before.
#[cfg(unix)]
pub(crate) struct Halting {
    worker: Arc<Halted>,
    /// The [`crate::forks::forks`] of the process whose thread works: a forked child has none.
    process: u32,
    /// How often a halt has signalled the thread without the work's having ended; 0 where no
    /// halt is being served.
    tries: u32,
}

/// The working thread's side of [`Halting`].
#[cfg(unix)]
#[derive(Default)]
pub(crate) struct Halted {
    stop: AtomicBool,
    work: Mutex<Work>,
    ended: Condvar,
}

/// How far the work is.
#[cfg(unix)]
#[derive(Default)]
enum Work {
    #[default]
    ToBegin,
    On(crate::signal::Interrupter),
    Ended,
}

#[cfg(unix)]
impl Halted {
    fn work(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the halt signal this thread, which begins the work.
    pub(crate) fn begin(&self) {
        *self.work() = Work::On(crate::signal::Interrupter::here());
    }

    /// Whether a halt has told the work to stop.
    pub(crate) fn told(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Says that the work has ended. No signal reaches this thread from then on, which goes on to
    /// the pool's next work: one sent before is taken before the lock is.
    pub(crate) fn end(&self) {
        *self.work() = Work::Ended;
        self.ended.notify_all();
    }

    /// Tells the work to stop and signals its thread.
    fn tell(&self) {
        // The flag first, so that a call the signal ends, or one that it finds just ended short,
        // stops; a signal that comes before the thread has begun to wait is sent again.
        self.stop.store(true, Ordering::SeqCst);
        if let Work::On(thread) = &*self.work() {
            thread.interrupt();
        }
    }
}

#[cfg(unix)]
impl Default for Halting {
    fn default() -> Halting {
        Halting {
            worker: Arc::default(),
            process: crate::forks::forks(),
            tries: 0,
        }
    }
}

#[cfg(unix)]
impl Halting {
    /// What the thread that works gets.
    pub(crate) fn worker(&self) -> Arc<Halted> {
        Arc::clone(&self.worker)
    }

    /// Signals the thread that works where a halt is being served, `halted` saying that one has
    /// just come: the pause until the next signal, or `None` where no halt is served. The signals
    /// go on until the work has ended: every [`PAUSE`] at first, and every [`SLOW_PAUSE`] once
    /// [`TRIES`] have not ended it, as where the process restarts the call after the signal or
    /// blocks it. The work stays told to stop, so that it stops where it waits next.
    pub(crate) fn signal(&mut self, halted: bool) -> Option<std::time::Duration> {
        if halted {
            self.tries = self.tries.max(1);
        }
        if self.tries == 0 {
            return None;
        }
        self.worker.tell();
        let pause = if self.tries > TRIES {
            SLOW_PAUSE
        } else {
            PAUSE
        };
        self.tries = self.tries.saturating_add(1);
        Some(pause)
    }
}

#[cfg(unix)]
impl Drop for Halting {
    fn drop(&mut self) {
        if self.process != crate::forks::forks() {
            return;
        }
        for _ in 0..TRIES {
            if matches!(*self.worker.work(), Work::Ended) {
                return;
            }
            self.worker.tell();
            let on = self.worker.work();
            let _ = self
                .worker
                .ended
                .wait_timeout_while(on, PAUSE, |work| !matches!(work, Work::Ended));
        }
    }
}

/// How often a halt signals a thread before it signals it less often: with [`PAUSE`], for about
/// half a second.
#[cfg(unix)]
pub(crate) const TRIES: u32 = 250;

/// The pause between two of a halt's first signals to a thread, which the activity spends off the
/// baton.
#[cfg(unix)]
pub(crate) const PAUSE: std::time::Duration = std::time::Duration::from_millis(2);

/// The pause between two signals once [`TRIES`] have not ended the work.
#[cfg(unix)]
pub(crate) const SLOW_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// Runs `work` on a pool thread, and answers what `answer` makes of its result once it has ended;
/// where no pool thread can be had, `work` runs here.
pub(crate) fn run<R: Send + 'static>(
    interp: &mut Interp,
    work: impl FnOnce() -> R + Send + 'static,
    answer: fn(&mut Interp, R) -> Result<ObjRef, Failure>,
) -> Result<ObjRef, Failure> {
    let Ok(Some(worker)) = interp.pool.reserve() else {
        return answer(interp, work());
    };
    park(
        interp,
        worker,
        work,
        answer,
        #[cfg(unix)]
        None,
    )
}

/// [`run`] for `work` that waits for something outside the program. A halt has the function that
/// `work` is given answer true from then on, and a call of the system in which `work` waits fail
/// as interrupted.
#[cfg(unix)]
pub(crate) fn run_until_halted<R: Send + 'static>(
    interp: &mut Interp,
    work: impl FnOnce(&mut dyn FnMut() -> bool) -> R + Send + 'static,
    answer: fn(&mut Interp, R) -> Result<ObjRef, Failure>,
) -> Result<ObjRef, Failure> {
    let Ok(Some(worker)) = interp.pool.reserve() else {
        let result = work(&mut || {
            interp.serve_signal_now();
            let halted = interp.halt_owes_a_wait();
            if halted {
                interp.halt_ended_a_wait();
            }
            halted
        });
        return answer(interp, result);
    };
    let halting = Halting::default();
    let halted = halting.worker();
    let work = move || {
        halted.begin();
        let result = work(&mut || halted.told());
        halted.end();
        result
    };
    park(interp, worker, work, answer, Some(halting))
}

/// Runs `work` on `worker` while the activity waits.
fn park<R: Send + 'static>(
    interp: &mut Interp,
    worker: crate::scheduler::Worker,
    work: impl FnOnce() -> R + Send + 'static,
    answer: fn(&mut Interp, R) -> Result<ObjRef, Failure>,
    #[cfg(unix)] halting: Option<Halting>,
) -> Result<ObjRef, Failure> {
    let done = Arc::new(Mutex::from(None));
    let mark = EndMark::unregistered();
    let (posted, marked) = (Arc::clone(&done), Arc::clone(&mark));
    worker.run(Box::new(move || {
        let result = work();
        *posted.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
        marked.end();
    }));
    let apart = Apart {
        mark: Arc::clone(&mark),
        answer: Box::new(move |interp| {
            let result = done.lock().unwrap_or_else(PoisonError::into_inner).take();
            match result {
                Some(result) => answer(interp, result),
                None => Err(crate::Loud::scheduler_inconsistency(
                    "a routine's work ended with no result",
                )
                .into()),
            }
        }),
        #[cfg(unix)]
        halting,
    };
    let receiver = ObjRef::NIL;
    let parked = park_external(
        interp,
        Vec::new(),
        None,
        mark,
        Box::new(apart),
        receiver,
        ended,
    )?;
    Ok(parked.unwrap_or(receiver))
}

/// [`park`]'s continuation: the answer once the work has ended, and the wait again before that, as
/// after a halt that woke the activity first, or between a halt's signals to the thread that works.
fn ended(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((woken, held)) = take_external(interp) else {
        return Err(crate::Loud::scheduler_inconsistency("a routine resumed with no wait").into());
    };
    let mut apart = apart(held)?;
    #[cfg(unix)]
    let mut halted = woken.halted;
    #[cfg(not(unix))]
    let _ = woken;
    // A continuation the root driver resumed records its next park; one a pinned wait resumed
    // waits here, in a loop, so that no wait nests in another.
    let pinned = !interp.activity.resuming;
    while !apart.mark.ended() {
        #[cfg(unix)]
        let pause = (apart.halting.as_mut())
            .and_then(|halting| halting.signal(halted))
            .map(|pause| interp.now() + pause);
        #[cfg(not(unix))]
        let pause = None;
        let mark = Arc::clone(&apart.mark);
        if !pinned {
            return park_external(interp, Vec::new(), pause, mark, apart, receiver, ended);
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
    }
    (apart.answer)(interp).map(Some)
}

/// What [`park`] left with the wait.
fn apart(held: Box<dyn std::any::Any + Send>) -> Result<Box<Apart>, Failure> {
    held.downcast::<Apart>().map_err(|_| {
        crate::Loud::scheduler_inconsistency("a routine resumed with another wait's state").into()
    })
}

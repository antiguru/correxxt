//! The threads that interpreters run on. One whose interpreter has ended waits a while for the next,
//! which then starts from the copy that the thread holds ([`crate::template`]).

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use crate::signal::Mask;

/// What runs on a thread, and the signals blocked where it was asked for.
struct Job {
    run: Box<dyn FnOnce() + Send>,
    mask: Mask,
}

/// How many threads wait at most.
const KEPT: usize = 4;

/// How long one waits.
const IDLE: Duration = Duration::from_secs(10);

/// A thread that waits for its next interpreter.
struct Waiting {
    /// Its process. A child that the host forked has the list, but none of the threads.
    process: u32,
    /// Its number, by which it takes itself off the list.
    number: u64,
    jobs: Sender<Job>,
}

struct Threads {
    waiting: Vec<Waiting>,
    next: u64,
}

static THREADS: Mutex<Threads> = Mutex::new(Threads {
    waiting: Vec::new(),
    next: 0,
});

/// The list, or `None` where another thread has it, so that nobody waits for it. A thread that had
/// it as the host forked is not in the child, where it is never given back: interpreters there run on
/// threads that do not wait.
fn threads() -> Option<MutexGuard<'static, Threads>> {
    match THREADS.try_lock() {
        Ok(threads) => Some(threads),
        Err(TryLockError::Poisoned(threads)) => Some(threads.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Runs `job` on a waiting thread, or on a new one with `stack` bytes of stack.
pub(crate) fn run(stack: usize, job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    // A unit test sets switches of its interpreter's thread, which must not reach the next one.
    let keeps = stack == crate::INTERPRETER_STACK_BYTES && !cfg!(test);
    run_on(stack, keeps, Box::new(job))
}

/// [`run`], where `keeps` says whether waiting threads are used, and the new one waits afterwards.
fn run_on(stack: usize, keeps: bool, run: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    let mut job = Job {
        run,
        mask: Mask::here(),
    };
    if keeps && let Some(mut threads) = threads() {
        if threads
            .waiting
            .iter()
            .any(|waiting| waiting.process != std::process::id())
        {
            // Not dropped: that takes a lock of the channel, which its thread may have had too.
            std::mem::forget(std::mem::take(&mut threads.waiting));
        }
        // The last to wait is the one whose memory is warm.
        while let Some(waiting) = threads.waiting.pop() {
            match waiting.jobs.send(job) {
                Ok(()) => return Ok(()),
                Err(refused) => job = refused.0,
            }
        }
    }
    std::thread::Builder::new()
        .name("rexx-interp".to_string())
        .stack_size(stack)
        .spawn(move || {
            (job.run)();
            if keeps {
                loop {
                    // Each signal is for the host's threads: one that it has blocked in all of
                    // them, to wait for it, would be delivered here instead.
                    Mask::every().set();
                    let Some(job) = next() else {
                        break;
                    };
                    // What the thread would have if it were new.
                    job.mask.set();
                    crate::libraries::adopt(Vec::new());
                    (job.run)();
                }
            }
        })
        .map(drop)
}

/// Waits for this thread's next job, or answers `None` where enough threads wait already or none
/// came in time.
fn next() -> Option<Job> {
    let (jobs, given) = channel();
    let number = {
        let mut threads = threads()?;
        if threads.waiting.len() >= KEPT {
            return None;
        }
        let number = threads.next;
        threads.next += 1;
        threads.waiting.push(Waiting {
            process: std::process::id(),
            number,
            jobs,
        });
        number
    };
    match given.recv_timeout(IDLE) {
        Ok(job) => Some(job),
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => {
            // This process is the one the thread is in, so whoever has the list gives it back.
            THREADS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .waiting
                .retain(|waiting| waiting.number != number);
            // A job sent before this thread was off the list is still its own.
            given.try_recv().ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by a test, since they share the list.
    static ALONE: Mutex<()> = Mutex::new(());

    /// Runs two jobs one after the other, and answers whether both ran.
    fn both_run() -> bool {
        (0..2).all(|_| {
            let (done, ran) = channel();
            run_on(
                1 << 20,
                true,
                Box::new(move || done.send(()).expect("the test waits")),
            )
            .expect("a thread starts");
            ran.recv_timeout(Duration::from_secs(5)).is_ok()
        })
    }

    /// A child forked while another thread of its parent had the list finds it taken for good, or
    /// finds the threads of its parent on it: jobs run on threads of its own.
    #[test]
    fn a_forked_child_runs_jobs_without_its_parents_threads() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = THREADS.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(both_run(), "waited for the list");
        let (jobs, given) = channel();
        list.waiting.push(Waiting {
            process: 0,
            number: u64::MAX,
            jobs,
        });
        drop(list);
        assert!(both_run(), "sent a job to a thread of the parent");
        assert_eq!(
            given.try_recv().map(|_| ()),
            Err(std::sync::mpsc::TryRecvError::Empty)
        );
    }

    /// A kept thread runs its next job as a new one would: with the lineage of none, and the
    /// signals blocked that the thread that asked for it blocks.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_kept_thread_starts_its_next_job_as_a_new_one_would() {
        type State = (std::thread::ThreadId, usize, String);
        fn state() -> State {
            let status = std::fs::read_to_string("/proc/thread-self/status").expect("a status");
            let blocked = status.lines().find(|line| line.starts_with("SigBlk"));
            (
                std::thread::current().id(),
                crate::libraries::lineage().len(),
                blocked.expect("a mask").to_string(),
            )
        }
        /// What `ask` answers as a job.
        fn found(ask: fn() -> State) -> State {
            let (say, said) = channel();
            run_on(
                1 << 20,
                true,
                Box::new(move || say.send(ask()).expect("the test waits")),
            )
            .expect("a thread starts");
            said.recv_timeout(Duration::from_secs(5)).expect("it ran")
        }

        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let (first, ..) = found(|| {
            crate::libraries::adopt(vec![std::thread::current().id()]);
            state()
        });
        while !threads().is_some_and(|list| !list.waiting.is_empty()) {
            std::thread::yield_now();
        }
        crate::signal::block();
        let (_, _, mine) = state();
        assert_eq!(found(state), (first, 1, mine));
    }
}

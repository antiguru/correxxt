//! The threads that process a TLS client's handshake messages off the baton,
//! where the system verifies the server's certificate and may wait on the
//! network to do it (`r[oosockets.index.trust.system]`).
//!
//! A job runs on one of at most [`WORKERS`] threads, which take jobs from one
//! queue, earliest first, and end when it is empty. Bounding the threads
//! bounds the address space verification takes, whatever number of
//! handshakes are given up while their certificate is verified: a job runs
//! to its end on its own, and a job whose handshake was given up before it
//! started is skipped by the job itself. Where no thread runs and none can be
//! started, the job is refused, and the handshake fails rather than verify on
//! the baton.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::forks::PerProcess;

/// The most threads at a time.
const WORKERS: usize = 8;

/// The stack of a thread, room for the system's verifier.
const WORKER_STACK_BYTES: usize = 1024 * 1024;

/// Work for a thread.
pub(super) type Job = Box<dyn FnOnce() + Send>;

/// A job no thread can run: none runs and none can be started.
#[derive(Debug)]
pub(super) struct NoWorker;

/// The queue and its threads.
pub(super) struct Pool {
    queue: VecDeque<Job>,
    /// The threads running.
    workers: usize,
    /// The threads running a job; the others are free.
    busy: usize,
}

impl Pool {
    pub(super) const fn new() -> Pool {
        Pool {
            queue: VecDeque::new(),
            workers: 0,
            busy: 0,
        }
    }
}

/// The process's pool.
static POOL: PerProcess<Mutex<Pool>> = PerProcess::new(|| Mutex::from(Pool::new()));

fn lock(pool: &Mutex<Pool>) -> MutexGuard<'_, Pool> {
    pool.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `job` on a thread of the process's pool.
pub(super) fn run(job: Job) -> Result<(), NoWorker> {
    submit(POOL.get(), job, start)
}

/// Starts a thread that does `work`.
fn start(work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    let thread = correxxt_forks::thread::Builder::new()
        .name("oosockets tls".into())
        .stack_size(WORKER_STACK_BYTES);
    crate::threads::start(thread, work).map(|_| ())
}

/// Queues `job` on `pool`, starting a thread with `spawn` where the free ones
/// are fewer than the queued jobs, this one included, and fewer than
/// [`WORKERS`] run. Where no thread runs and none can be started, the job is
/// refused.
pub(super) fn submit(
    pool: &'static Mutex<Pool>,
    job: Job,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> Result<(), NoWorker> {
    let mut guard = lock(pool);
    let free = guard.workers - guard.busy;
    if guard.workers < WORKERS && free <= guard.queue.len() {
        match spawn(Box::new(move || work(pool))) {
            Ok(()) => guard.workers += 1,
            Err(_) if guard.workers == 0 => return Err(NoWorker),
            // A thread that runs takes the job once it is free.
            Err(_) => {}
        }
    }
    guard.queue.push_back(job);
    Ok(())
}

/// A thread: runs the queued jobs, earliest first, and ends when the queue
/// is empty.
fn work(pool: &'static Mutex<Pool>) {
    let mut guard = lock(pool);
    loop {
        let Some(job) = guard.queue.pop_front() else {
            guard.workers -= 1;
            return;
        };
        guard.busy += 1;
        drop(guard);
        let mut running = Running { pool, ran: false };
        job();
        running.ran = true;
        guard = lock(pool);
        guard.busy -= 1;
    }
}

/// A job a thread runs. Dropped before it ran to its end, the job panicked:
/// the thread, which ends, no longer counts, so that the queue is not left to
/// threads that do not run.
struct Running {
    pool: &'static Mutex<Pool>,
    ran: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.ran {
            return;
        }
        let mut guard = lock(self.pool);
        guard.busy -= 1;
        guard.workers -= 1;
    }
}

#[cfg(test)]
mod tests;

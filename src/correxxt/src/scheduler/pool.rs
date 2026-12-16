//! An interpreter's pool of threads, which run native calls and blocking
//! operations while the baton's holder runs other activities.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{JoinHandle, ThreadId};

/// A pool thread's stack: the interpreter thread's, since a callback runs
/// Rexx code there, and the translator's and the collector's depth limits
/// are measured against that size.
pub(crate) const POOL_STACK_BYTES: usize = crate::INTERPRETER_STACK_BYTES;

/// The most threads an interpreter's pool keeps. A job that finds every
/// thread busy gets a thread beyond the bound, which ends once the pool is
/// back within it, so a blocking call never waits for a busy thread.
pub(crate) const POOL_BOUND: usize = 64;

/// What a pool thread runs.
pub(crate) type Job = Box<dyn FnOnce() + Send>;

/// Runs `job`, posting a panic it ends in to `inbox` for the baton's holder
/// to panic with, before the baton lent to this thread goes back: a lend
/// is not given back as a panic unwinds ([`crate::island::Lent`]), and the
/// lender drains the inbox before it runs a clause.
pub(crate) fn posting_panics(
    inbox: &crate::timer::Inbox<super::Posted>,
    baton: &crate::island::InterpBaton,
    job: impl FnOnce(),
) {
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
        #[cfg(test)]
        mark_unwinding(payload.as_ref());
        // Widens the window a lend given back while the panic unwinds would
        // open, for a test to see.
        #[cfg(test)]
        #[expect(
            clippy::disallowed_methods,
            reason = "widens the real pool thread panic window for the test"
        )]
        std::thread::sleep(std::time::Duration::from_millis(100));
        inbox.post(super::Posted::Panicked(payload));
        if baton.lent().is_some() {
            baton.give_back();
        }
    }
}

/// For a test: the file [`posting_panics`] appends `unwinding` to when it
/// catches a panic whose payload is [`MARKED_PANIC`], before it waits out the
/// widened window. A lend that holds while the panic unwinds keeps every
/// other activity from writing after that line.
#[cfg(test)]
pub(crate) static UNWIND_MARK: std::sync::Mutex<Option<std::path::PathBuf>> =
    std::sync::Mutex::new(None);

/// The payload [`UNWIND_MARK`] marks.
#[cfg(test)]
pub(crate) const MARKED_PANIC: &str = "a marked native panicked";

#[cfg(test)]
fn mark_unwinding(payload: &(dyn std::any::Any + Send)) {
    use std::io::Write;
    if payload.downcast_ref::<&str>() != Some(&MARKED_PANIC) {
        return;
    }
    let mark = UNWIND_MARK.lock().expect("unpoisoned");
    if let Some(path) = mark.as_ref() {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .expect("the test's file");
        writeln!(file, "unwinding").expect("a line written");
    }
}

pub(crate) struct Pool {
    shared: Arc<Shared>,
    stack: usize,
}

struct Shared {
    state: Mutex<State>,
    returned: Condvar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    SimInline,
    SimNative,
}

struct State {
    idle: Vec<Worker>,
    threads: Vec<(ThreadId, JoinHandle<()>)>,
    closed: bool,
    bound: usize,
    mode: Mode,
    /// Whether no thread is spawned beyond the bound.
    #[cfg(test)]
    fixed: bool,
    /// How many of the next reservations fail as a thread that cannot be
    /// spawned does ([`Pool::refuse`]).
    #[cfg(test)]
    refusals: usize,
    /// The counts of the thread that made the pool ([`COUNTS`]), which each
    /// spawn adds to whichever thread reserves it, the timer thread's late
    /// claims ([`crate::island::serve_late`]) among them.
    #[cfg(test)]
    counts: Arc<Counts>,
}

/// How many pool threads the pools a thread made have spawned, and how many
/// of those beyond their pool's bound.
#[cfg(test)]
#[derive(Default)]
struct Counts {
    spawned: std::sync::atomic::AtomicU64,
    beyond: std::sync::atomic::AtomicU64,
}

/// A pool thread, idle or reserved for one job.
pub(crate) struct Worker {
    thread: ThreadId,
    mailbox: Arc<Mailbox>,
}

struct Mailbox {
    mail: Mutex<Option<Mail>>,
    arrived: Condvar,
}

enum Mail {
    Run(Job),
    End,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Pool {
    /// An empty pool that keeps at most `bound` threads, each with `stack`
    /// bytes of stack.
    pub(crate) fn new(stack: usize, bound: usize) -> Pool {
        let pool = Pool {
            shared: Arc::new(Shared {
                returned: Condvar::new(),
                state: Mutex::new(State {
                    idle: Vec::new(),
                    threads: Vec::new(),
                    closed: false,
                    bound,
                    mode: Mode::Normal,
                    #[cfg(test)]
                    fixed: false,
                    #[cfg(test)]
                    refusals: 0,
                    #[cfg(test)]
                    counts: COUNTS.with(Arc::clone),
                }),
            }),
            stack,
        };
        #[cfg(test)]
        LAST_POOL.with_borrow_mut(|last| *last = Some(Arc::downgrade(&pool.shared)));
        pool
    }

    /// The stack each thread gets.
    pub(crate) fn stack(&self) -> usize {
        self.stack
    }

    /// In simulation, only opted-in native calls may reserve a worker.
    pub(crate) fn simulate(&self, native: bool) {
        lock(&self.shared.state).mode = if native {
            Mode::SimNative
        } else {
            Mode::SimInline
        };
    }

    /// How many threads the pool holds, idle or running a job.
    #[cfg(test)]
    pub(crate) fn threads(&self) -> usize {
        lock(&self.shared.state).threads.len()
    }

    /// Spawns no thread beyond the bound from now on, so a job that finds
    /// every thread busy gets none.
    #[cfg(test)]
    pub(crate) fn fix_at_bound(&self) {
        lock(&self.shared.state).fixed = true;
    }

    /// An idle thread, or a new one, for one job: beyond the bound where
    /// every thread is busy. `Ok(None)` selects configured inline execution.
    /// An OS thread creation failure is returned without running the job.
    pub(crate) fn reserve(&self) -> Result<Option<Worker>, crate::Failure> {
        self.reserve_for(false)
    }

    /// Reserves a native-call worker where simulation permits it.
    pub(crate) fn reserve_native(&self) -> Result<Option<Worker>, crate::Failure> {
        self.reserve_for(true)
    }

    /// Waits for a completed simulation worker to become idle or retire.
    /// Its answer can arrive before the pool has finished returning it.
    pub(crate) fn wait_for_return(&self, worker: ThreadId) {
        let state = lock(&self.shared.state);
        drop(
            self.shared
                .returned
                .wait_while(state, |state| {
                    !state.closed
                        && state.threads.iter().any(|(id, _)| *id == worker)
                        && !state.idle.iter().any(|idle| idle.thread == worker)
                })
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Has the next `reservations` reservations fail as where the system
    /// refuses a thread, whether or not one is idle.
    #[cfg(test)]
    pub(crate) fn refuse(&self, reservations: usize) {
        lock(&self.shared.state).refusals = reservations;
    }

    fn reserve_for(&self, native: bool) -> Result<Option<Worker>, crate::Failure> {
        let mut state = lock(&self.shared.state);
        if state.bound == 0
            || state.mode == Mode::SimInline
            || (state.mode == Mode::SimNative && !native)
        {
            return Ok(None);
        }
        #[cfg(test)]
        if state.refusals > 0 {
            state.refusals -= 1;
            return Err(spawn_failed());
        }
        if let Some(worker) = state.idle.pop() {
            return Ok(Some(worker));
        }
        // Every thread busy: a new one beyond the bound, since a command or
        // native call run inline instead holds the baton while it waits, and
        // what it waits for may be another activity's to do.
        #[cfg(test)]
        if state.fixed && state.threads.len() >= state.bound {
            return Ok(None);
        }
        let mailbox = Arc::new(Mailbox {
            mail: Mutex::new(None),
            arrived: Condvar::new(),
        });
        let spawned = std::thread::Builder::new()
            .name("rexx-pool".to_string())
            .stack_size(self.stack)
            .spawn({
                let (shared, mailbox) = (Arc::clone(&self.shared), Arc::clone(&mailbox));
                move || work(&shared, &mailbox)
            })
            .map_err(|_| spawn_failed())?;
        let thread = spawned.thread().id();
        #[cfg(test)]
        {
            use std::sync::atomic::Ordering::Relaxed;
            state.counts.spawned.fetch_add(1, Relaxed);
            if state.threads.len() >= state.bound {
                state.counts.beyond.fetch_add(1, Relaxed);
            }
        }
        state.threads.push((thread, spawned));
        Ok(Some(Worker { thread, mailbox }))
    }
}

impl Drop for Pool {
    /// Ends the idle threads and waits for them; a thread still running a
    /// job ends once it has run it.
    fn drop(&mut self) {
        let (idle, mut threads) = {
            let mut state = lock(&self.shared.state);
            state.closed = true;
            (
                std::mem::take(&mut state.idle),
                std::mem::take(&mut state.threads),
            )
        };
        for worker in idle {
            worker.send(Mail::End);
            if let Some(at) = threads.iter().position(|(id, _)| *id == worker.thread) {
                let (_, handle) = threads.swap_remove(at);
                let _ = handle.join();
            }
        }
    }
}

impl Worker {
    /// The thread's identity, which the baton is lent to.
    pub(crate) fn thread(&self) -> ThreadId {
        self.thread
    }

    /// Runs `job` on the thread.
    pub(crate) fn run(self, job: Job) {
        self.send(Mail::Run(job));
    }

    fn send(&self, mail: Mail) {
        *lock(&self.mailbox.mail) = Some(mail);
        self.mailbox.arrived.notify_one();
    }
}

#[cfg(test)]
thread_local! {
    /// What the pools this thread made have spawned, from whichever thread.
    static COUNTS: Arc<Counts> = Arc::default();
}

/// How many pool threads the pools this thread made have spawned.
#[cfg(test)]
pub(crate) fn threads_spawned() -> u64 {
    COUNTS.with(|counts| counts.spawned.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(test)]
thread_local! {
    /// The last pool this thread made, while it or one of its threads holds it.
    static LAST_POOL: std::cell::RefCell<Option<std::sync::Weak<Shared>>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether the last pool this thread made is still held, by its interpreter or by one of its
/// threads: `None` where this thread made none.
#[cfg(test)]
pub(crate) fn last_pool_held() -> Option<bool> {
    LAST_POOL.with_borrow(|last| last.as_ref().map(|pool| pool.strong_count() > 0))
}

/// How many of [`threads_spawned`]'s threads were spawned beyond their pool's bound.
#[cfg(test)]
pub(crate) fn threads_beyond_bound() -> u64 {
    COUNTS.with(|counts| counts.beyond.load(std::sync::atomic::Ordering::Relaxed))
}

/// A pool thread: runs each job it is sent, then waits idle for the next,
/// or ends where the pool holds more threads than its bound.
fn work(shared: &Arc<Shared>, mailbox: &Arc<Mailbox>) {
    crate::signal::block();
    loop {
        let mail = {
            let mut mail = lock(&mailbox.mail);
            loop {
                if let Some(arrived) = mail.take() {
                    break arrived;
                }
                mail = mailbox
                    .arrived
                    .wait(mail)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Mail::Run(job) = mail else {
            return;
        };
        job();
        let mut state = lock(&shared.state);
        if state.closed {
            return;
        }
        if state.threads.len() > state.bound {
            let me = std::thread::current().id();
            if let Some(at) = state.threads.iter().position(|(id, _)| *id == me) {
                // Dropping the handle detaches this thread, which ends here.
                state.threads.swap_remove(at);
            }
            if state.mode == Mode::SimNative {
                shared.returned.notify_all();
            }
            return;
        }
        state.idle.push(Worker {
            thread: std::thread::current().id(),
            mailbox: Arc::clone(mailbox),
        });
        if state.mode == Mode::SimNative {
            shared.returned.notify_all();
        }
    }
}

/// The system-service condition for an OS thread creation failure.
#[cold]
fn spawn_failed() -> crate::Failure {
    crate::Raised::syntax(48, 1, vec![b"ERROR CREATING THREAD".to_vec()]).into()
}

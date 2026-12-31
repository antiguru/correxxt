//! An interpreter's pool of threads, which run native calls and blocking
//! operations while the baton's holder runs other activities.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{JoinHandle, ThreadId};

use crate::sync::Watch;

/// A pool thread's stack: a third of the interpreter thread's, so that a
/// hundred blocked native calls fit in an address space of 8 GB (#2312). The
/// stack check measures what is left of each thread's own stack, so a callback
/// runs Rexx code less deep there than on the interpreter thread.
pub(crate) const POOL_STACK_BYTES: usize = 64 * 1024 * 1024;

/// The most threads an interpreter's pool keeps. A job that finds every
/// thread busy gets a thread beyond the bound, which ends once the pool is
/// back within it, so a blocking call never waits for a busy thread. With no
/// bound at all, as on WebAssembly, there is no thread and each job runs on the
/// baton.
pub(crate) const POOL_BOUND: usize = if cfg!(target_family = "wasm") { 0 } else { 64 };

/// The most strands that may be set aside where a wait inside a nested
/// construct begins one more for the other activities
/// ([`crate::Interp::start_strand`]): each keeps a thread, and that thread's
/// stack takes address space.
pub(crate) const STRAND_BOUND: usize = if cfg!(target_pointer_width = "64") {
    256
} else {
    4
};

/// [`STRAND_BOUND`], or fewer where the process may not use the address space
/// for that many stacks of `stack` bytes: their share stays at a quarter of
/// what it may use, so that the threads of native calls and the heap keep
/// room.
fn strand_bound(stack: usize) -> usize {
    #[cfg(target_os = "linux")]
    if let Some(limit) = rustix::process::getrlimit(rustix::process::Resource::As).current {
        let fit = usize::try_from(limit).unwrap_or(usize::MAX) / 4 / stack.max(1);
        return fit.min(STRAND_BOUND);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = stack;
    STRAND_BOUND
}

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
        #[cfg(unix)]
        crate::fork::end_after_panic();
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
/// first catches a panic whose payload is [`MARKED_PANIC`], before it waits out
/// the widened window. A lend that holds while the panic unwinds keeps every
/// other activity from writing after that line.
#[cfg(test)]
pub(crate) static UNWIND_MARK: correxxt_forks::Mutex<Option<std::path::PathBuf>> =
    correxxt_forks::Mutex::new(correxxt_forks::Order::Leaf, None);

/// The payload [`UNWIND_MARK`] marks.
#[cfg(test)]
pub(crate) const MARKED_PANIC: &str = "a marked native panicked";

#[cfg(test)]
fn mark_unwinding(payload: &(dyn std::any::Any + Send)) {
    use std::io::Write;
    if payload.downcast_ref::<&str>() != Some(&MARKED_PANIC) {
        return;
    }
    // A thread that serves a strand catches the panic again as it passes it on.
    let mark = UNWIND_MARK.lock().take();
    if let Some(path) = mark {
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
    /// [`strand_bound`] of the stack.
    strands: usize,
    /// [`ROOM_WAIT`], but for a test.
    room_wait: std::time::Duration,
}

/// How long a call's callback waits for another to return where as many are
/// under way as strands may be set aside ([`crate::Interp::holds_back`]).
const ROOM_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

struct Shared {
    state: Mutex<State>,
    returned: Condvar,
}

/// What runs on the pool, the least restricted first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mode {
    Normal,
    /// Simulation with native calls on the pool.
    SimNative,
    /// Simulation with every call inline.
    SimInline,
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
    /// Whether `mail` holds something, for a thread that watches for it
    /// without the lock ([`work`]).
    full: AtomicBool,
}

enum Mail {
    Run(Job),
    /// A strand of the baton ([`Worker::run_strand`]).
    Strand(Job),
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
                state: Mutex::from(State {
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
            strands: strand_bound(stack),
            room_wait: ROOM_WAIT,
        };
        #[cfg(test)]
        LAST_POOL.with_borrow_mut(|last| *last = Some(Arc::downgrade(&pool.shared)));
        pool
    }

    /// Keeps the pool's threads from returning to it over a fork.
    #[cfg(unix)]
    pub(crate) fn hold(&self) -> impl Drop + use<'_> {
        lock(&self.shared.state)
    }

    /// Makes the pool anew in a forked process, which has none of its threads.
    #[cfg(unix)]
    pub(crate) fn forget_threads(&mut self) {
        let bound = lock(&self.shared.state).bound;
        let mut forked = Pool::new(self.stack, bound);
        forked.strands = self.strands;
        forked.room_wait = self.room_wait;
        std::mem::forget(std::mem::replace(self, forked));
    }

    /// How many strands may be set aside where one more begins.
    pub(crate) fn strand_bound(&self) -> usize {
        self.strands
    }

    /// Has [`Pool::strand_bound`] answer `strands`.
    #[cfg(test)]
    pub(crate) fn bound_strands(&mut self, strands: usize) {
        self.strands = strands;
    }

    /// How long a callback is held back for want of room where none returns.
    pub(crate) fn room_wait(&self) -> std::time::Duration {
        self.room_wait
    }

    /// Has [`Pool::room_wait`] answer `wait`.
    #[cfg(test)]
    pub(crate) fn set_room_wait(&mut self, wait: std::time::Duration) {
        self.room_wait = wait;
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
        self.reserve_for(Mode::Normal)
    }

    /// Reserves a native-call worker where simulation permits it.
    pub(crate) fn reserve_native(&self) -> Result<Option<Worker>, crate::Failure> {
        self.reserve_for(Mode::SimNative)
    }

    /// Reserves a worker for a strand of the baton, which runs only while it
    /// holds the baton, so that simulation permits it too.
    pub(crate) fn reserve_strand(&self) -> Result<Option<Worker>, crate::Failure> {
        self.reserve_for(Mode::SimInline)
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

    /// Reserves a worker for work that the modes up to `most` permit.
    fn reserve_for(&self, most: Mode) -> Result<Option<Worker>, crate::Failure> {
        let mut state = lock(&self.shared.state);
        if state.bound == 0 || state.mode > most {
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
            mail: Mutex::from(None),
            arrived: Condvar::new(),
            full: AtomicBool::new(false),
        });
        let thread = correxxt_forks::thread::Builder::new()
            .name("rexx-pool".to_string())
            .stack_size(self.stack);
        let spawned = crate::threads::start(thread, {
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

    /// Runs `job`, a strand of the baton, on the thread, which then watches
    /// for its next job a while before it blocks: where two activities wait
    /// for each other, the next strand begins a few clauses later.
    pub(crate) fn run_strand(self, job: Job) {
        self.send(Mail::Strand(job));
    }

    fn send(&self, mail: Mail) {
        let mut slot = lock(&self.mailbox.mail);
        *slot = Some(mail);
        self.mailbox.full.store(true, Ordering::Relaxed);
        drop(slot);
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
    let mut strand = false;
    loop {
        if strand {
            Watch::new().until(|| mailbox.full.load(Ordering::Relaxed));
        }
        let mail = {
            let mut mail = lock(&mailbox.mail);
            loop {
                if let Some(arrived) = mail.take() {
                    mailbox.full.store(false, Ordering::Relaxed);
                    break arrived;
                }
                mail = mailbox
                    .arrived
                    .wait(mail)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let job;
        (job, strand) = match mail {
            Mail::Run(job) => (job, false),
            Mail::Strand(job) => (job, true),
            Mail::End => return,
        };
        job();
        let mut state = lock(&shared.state);
        if state.closed {
            return;
        }
        if state.threads.len() > state.bound {
            let me = crate::baton::this_thread();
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
            thread: crate::baton::this_thread(),
            mailbox: Arc::clone(mailbox),
        });
        if state.mode == Mode::SimNative {
            shared.returned.notify_all();
        }
    }
}

/// The system-service condition for an OS thread creation failure.
#[cold]
pub(crate) fn spawn_failed() -> crate::Failure {
    crate::Raised::syntax(48, 1, vec![b"ERROR CREATING THREAD".to_vec()]).into()
}

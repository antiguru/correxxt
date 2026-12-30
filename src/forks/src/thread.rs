//! The interpreter's threads, which start and end while no thread forks. A child has only the
//! thread that forked, so a lock that another thread held at the fork stays held in it, and who
//! takes it there waits for ever. `std` takes one of its own as a thread starts and ends, for the
//! names that it reports a stack overflow with. The C library's streams have locks that macOS
//! leaves held in a child: they are flushed under [`apart`].

use std::io;
use std::thread::{JoinHandle, Scope, ScopedJoinHandle};

#[cfg(unix)]
use std::cell::Cell;
#[cfg(unix)]
use std::sync::Condvar;

#[cfg(unix)]
use crate::{Mutex, MutexGuard, Order};

/// `std`'s `spawn`.
///
/// # Panics
///
/// Where the system starts no thread.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    Builder::new().spawn(work).expect("a thread starts")
}

/// `std`'s `Scope::spawn`.
pub fn spawn_scoped<'scope, T: Send + 'scope>(
    scope: &'scope Scope<'scope, '_>,
    work: impl FnOnce() -> T + Send + 'scope,
) -> ScopedJoinHandle<'scope, T> {
    scope.spawn(counted(work))
}

/// `std`'s `Builder`.
#[derive(Debug)]
#[must_use]
pub struct Builder(std::thread::Builder);

impl Builder {
    /// A thread with no name and the usual stack.
    pub fn new() -> Builder {
        Builder(std::thread::Builder::new())
    }

    /// Names it.
    pub fn name(self, name: String) -> Builder {
        Builder(self.0.name(name))
    }

    /// Gives it a stack of `bytes`.
    pub fn stack_size(self, bytes: usize) -> Builder {
        Builder(self.0.stack_size(bytes))
    }

    /// Starts it. The calling thread holds no lock of this crate's from [`Order::Threads`] on.
    ///
    /// [`Order::Threads`]: crate::Order::Threads
    ///
    /// # Errors
    ///
    /// Where the system starts no thread.
    pub fn spawn<T: Send + 'static>(
        self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> io::Result<JoinHandle<T>> {
        self.0.spawn(counted(work))
    }
}

impl Default for Builder {
    fn default() -> Builder {
        Builder::new()
    }
}

#[cfg(unix)]
struct Counts {
    /// How many threads are starting, ending or in [`apart`].
    moving: usize,
    /// How many threads wait in [`quiet`]. No thread begins one of these meanwhile.
    forking: usize,
}

#[cfg(unix)]
static COUNTS: Mutex<Counts> = Mutex::new(
    Order::Threads,
    Counts {
        moving: 0,
        forking: 0,
    },
)
.before_fork(quiet)
.in_child(|counts| {
    // The child has none of the other threads.
    counts.forking = 0;
    counts.moving = 0;
});

/// Says that one of [`COUNTS`] has come to 0.
#[cfg(unix)]
static NONE: Condvar = Condvar::new();

/// A thread that is starting, ending or in [`apart`], until this drops.
#[cfg(unix)]
struct Moving;

#[cfg(unix)]
impl Moving {
    /// Waits for the forks under way.
    fn new() -> Moving {
        let mut counts = COUNTS.lock().wait_while(&NONE, |counts| counts.forking > 0);
        counts.moving += 1;
        Moving
    }
}

#[cfg(unix)]
impl Drop for Moving {
    fn drop(&mut self) {
        let mut counts = COUNTS.lock();
        counts.moving -= 1;
        if counts.moving == 0 {
            NONE.notify_all();
        }
    }
}

#[cfg(unix)]
thread_local! {
    /// This thread's end. The system frees it after `std` has given back its lock.
    static END: Cell<Option<Moving>> = const { Cell::new(None) };
}

/// Begins this thread's end when it drops, also where the work panics.
#[cfg(unix)]
struct Ends;

#[cfg(unix)]
impl Drop for Ends {
    fn drop(&mut self) {
        END.set(Some(Moving::new()));
    }
}

/// `work` as the whole of a thread that starts next, whose start and end no fork comes into.
#[cfg(unix)]
fn counted<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let start = Moving::new();
    move || {
        drop(start);
        let _ends = Ends;
        work()
    }
}

/// `work` itself, where no process forks.
#[cfg(not(unix))]
fn counted<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    work
}

/// Runs `work`, which takes locks of the C library's, with no fork in it. A fork waits for it, so
/// `work` waits for no other thread, or not for long.
#[cfg(unix)]
pub fn apart<T>(work: impl FnOnce() -> T) -> T {
    let _moving = Moving::new();
    work()
}

/// Waits until no thread is starting or ending and none is in [`apart`], and lets none begin to
/// until the lock that it answers drops. The lock is one of the last for a fork: a thread that
/// joins an ending one may hold most of the others.
#[cfg(unix)]
fn quiet() -> MutexGuard<'static, Counts> {
    // A thread that forks in a destructor of its own end has `std`'s lock behind it.
    drop(END.try_with(Cell::take));
    let mut counts = COUNTS.lock();
    counts.forking += 1;
    // Each takes microseconds. An end that lasts is in a destructor of a native library's, which
    // may itself wait for a thread that can't end before this fork, and a flush may wait for the
    // process that reads what it writes.
    let mut counts = counts.wait_timeout_while(&NONE, PATIENCE, |counts| counts.moving > 0);
    counts.forking -= 1;
    if counts.forking == 0 {
        NONE.notify_all();
    }
    counts
}

/// How long a fork waits for the other threads.
#[cfg(unix)]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(all(test, unix))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[expect(
        clippy::disallowed_methods,
        reason = "a fork that didn't wait would be over"
    )]
    fn pause() {
        std::thread::sleep(Duration::from_millis(100));
    }

    /// A fork waits for a thread that starts, and for one that ends, until its last destructors.
    #[test]
    fn a_fork_waits_for_starting_and_ending_threads() {
        static OVER: AtomicBool = AtomicBool::new(false);
        /// Ends the thread late.
        struct Late(std::sync::mpsc::Sender<()>);
        impl Drop for Late {
            fn drop(&mut self) {
                self.0.send(()).expect("the test waits");
                pause();
                OVER.store(true, Ordering::Relaxed);
            }
        }
        // What a thread returns drops after its work, as `std` ends it.
        let (ending, ends) = channel();
        drop(std::thread::spawn(super::counted(move || Late(ending))));
        ends.recv().expect("the thread ends");
        drop(super::quiet());
        assert!(OVER.swap(false, Ordering::Relaxed));

        let work = super::counted(|| ());
        let starter = std::thread::spawn(move || {
            pause();
            OVER.store(true, Ordering::Relaxed);
            work();
        });
        drop(super::quiet());
        assert!(OVER.load(Ordering::Relaxed));
        starter.join().expect("the thread starts");
    }

    /// A fork waits for a thread in [`super::apart`].
    #[test]
    fn a_fork_waits_for_work_apart() {
        static OVER: AtomicBool = AtomicBool::new(false);
        let (begun, begins) = channel();
        let worker = std::thread::spawn(move || {
            super::apart(|| {
                begun.send(()).expect("the test waits");
                pause();
                OVER.store(true, Ordering::Relaxed);
            });
        });
        begins.recv().expect("the work begins");
        drop(crate::hold());
        assert!(OVER.load(Ordering::Relaxed));
        worker.join().expect("the work ends");
    }

    /// No thread ends during a fork, and a thread that waits to end holds up no other fork.
    #[test]
    fn no_thread_ends_during_a_fork() {
        let (ended, ends) = channel();
        let held = super::quiet();
        let ender = std::thread::spawn(move || {
            drop(super::Ends);
            ended.send(()).expect("the test waits");
        });
        assert!(ends.recv_timeout(Duration::from_millis(100)).is_err());
        drop(held);
        ends.recv_timeout(Duration::from_secs(20))
            .expect("the thread ends");
        ender.join().expect("the thread ends");
        drop(super::quiet());
    }

    /// A thread can fork in a destructor of its own end, and an end that doesn't come holds up no
    /// fork for good.
    #[test]
    fn a_fork_waits_for_no_end_for_good() {
        let (forked, forks) = channel();
        let ender = std::thread::spawn(move || {
            drop(super::Ends);
            drop(super::quiet());
            forked.send(())
        });
        forks
            .recv_timeout(super::PATIENCE / 2)
            .expect("the thread forks at once");
        let _ = ender.join().expect("the thread ends");

        let end = super::Moving::new();
        let (forked, forks) = channel();
        std::thread::spawn(move || {
            drop(super::quiet());
            forked.send(())
        });
        forks
            .recv_timeout(Duration::from_secs(20))
            .expect("the fork goes on");
        drop(end);
    }
}

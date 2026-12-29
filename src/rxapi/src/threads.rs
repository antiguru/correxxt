//! Keeps a fork away from what takes a lock that isn't the interpreter's to hold over it. A child
//! has only the thread that forked, so a lock that another thread held at the fork stays held in
//! it, and who takes it there waits for ever. `std` takes one as a thread starts and ends, for the
//! names that it reports a stack overflow with: every thread that the interpreter starts runs its
//! work under [`counted`]. The C library's streams have locks that macOS leaves held in a child:
//! they are flushed under [`apart`]. This crate is the lowest that starts a thread.

#[cfg(unix)]
use std::cell::Cell;
#[cfg(unix)]
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[cfg(unix)]
struct Counts {
    /// How many threads are starting, ending or in [`apart`].
    moving: usize,
    /// How many threads wait in [`hold`]. No thread begins one of these meanwhile.
    forking: usize,
}

#[cfg(unix)]
static COUNTS: Mutex<Counts> = Mutex::new(Counts {
    moving: 0,
    forking: 0,
});

/// Says that one of [`COUNTS`] has come to 0.
#[cfg(unix)]
static NONE: Condvar = Condvar::new();

#[cfg(unix)]
fn counts() -> MutexGuard<'static, Counts> {
    COUNTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A thread that is starting, ending or in [`apart`], until this drops.
#[cfg(unix)]
struct Moving;

#[cfg(unix)]
impl Moving {
    /// Waits for the forks under way.
    fn new() -> Moving {
        let mut counts = NONE
            .wait_while(counts(), |counts| counts.forking > 0)
            .unwrap_or_else(PoisonError::into_inner);
        counts.moving += 1;
        Moving
    }
}

#[cfg(unix)]
impl Drop for Moving {
    fn drop(&mut self) {
        let mut counts = counts();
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

/// `work` as the whole of a thread that starts next, whose start and end no fork comes into. Call
/// it for the thread's `spawn` alone, and hold no lock that a thread takes after [`hold`] to fork.
#[cfg(unix)]
pub fn counted<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let start = Moving::new();
    move || {
        drop(start);
        let _ends = Ends;
        work()
    }
}

/// `work` itself, where no process forks.
#[cfg(not(unix))]
pub fn counted<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    work
}

/// Runs `work`, which takes locks of the C library's, with no fork in it. A fork waits for it, so
/// `work` waits for no other thread, or not for long.
#[cfg(unix)]
pub fn apart<T>(work: impl FnOnce() -> T) -> T {
    let _moving = Moving::new();
    work()
}

/// Keeps the threads under [`counted`] from starting and ending, and others out of [`apart`], for
/// a fork.
#[cfg(unix)]
#[must_use]
pub struct Held(MutexGuard<'static, Counts>);

/// Waits until no thread under [`counted`] is starting or ending and none is in [`apart`], and
/// lets none begin to. A thread takes this after every other lock that it holds over the fork: one that joins an ending
/// thread may hold any of those.
#[cfg(unix)]
pub fn hold() -> Held {
    // A thread that forks in a destructor of its own end has `std`'s lock behind it.
    drop(END.try_with(Cell::take));
    let mut counts = counts();
    counts.forking += 1;
    // Each takes microseconds. An end that lasts is in a destructor of a native library's, which
    // may itself wait for a thread that can't end before this fork, and a flush may wait for the
    // process that reads what it writes.
    let (mut counts, _) = NONE
        .wait_timeout_while(counts, PATIENCE, |counts| counts.moving > 0)
        .unwrap_or_else(PoisonError::into_inner);
    counts.forking -= 1;
    if counts.forking == 0 {
        NONE.notify_all();
    }
    Held(counts)
}

/// How long a fork waits for the other threads.
#[cfg(unix)]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(unix)]
impl Held {
    /// Forgets the other threads, which the child doesn't have.
    pub fn in_child(&mut self) {
        self.0.forking = 0;
        self.0.moving = 0;
    }
}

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
        drop(super::hold());
        assert!(OVER.swap(false, Ordering::Relaxed));

        let work = super::counted(|| ());
        let starter = std::thread::spawn(move || {
            pause();
            OVER.store(true, Ordering::Relaxed);
            work();
        });
        drop(super::hold());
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
        drop(super::hold());
        assert!(OVER.load(Ordering::Relaxed));
        worker.join().expect("the work ends");
    }

    /// No thread ends during a fork, and a thread that waits to end holds up no other fork.
    #[test]
    fn no_thread_ends_during_a_fork() {
        let (ended, ends) = channel();
        let held = super::hold();
        let ender = std::thread::spawn(move || {
            drop(super::Ends);
            ended.send(()).expect("the test waits");
        });
        assert!(ends.recv_timeout(Duration::from_millis(100)).is_err());
        drop(held);
        ends.recv_timeout(Duration::from_secs(20))
            .expect("the thread ends");
        ender.join().expect("the thread ends");
        drop(super::hold());
    }

    /// A thread can fork in a destructor of its own end, and an end that doesn't come holds up no
    /// fork for good.
    #[test]
    fn a_fork_waits_for_no_end_for_good() {
        let (forked, forks) = channel();
        let ender = std::thread::spawn(move || {
            drop(super::Ends);
            drop(super::hold());
            forked.send(())
        });
        forks
            .recv_timeout(super::PATIENCE / 2)
            .expect("the thread forks at once");
        let _ = ender.join().expect("the thread ends");

        let end = super::Moving::new();
        let (forked, forks) = channel();
        std::thread::spawn(move || {
            drop(super::hold());
            forked.send(())
        });
        forks
            .recv_timeout(Duration::from_secs(20))
            .expect("the fork goes on");
        drop(end);
    }
}

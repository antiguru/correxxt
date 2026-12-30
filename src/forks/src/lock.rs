//! The locks held over a fork, and the order in which a thread takes them.

#[cfg(debug_assertions)]
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, PoisonError};
use std::time::Duration;

/// What a [`Mutex`] guards. A thread that holds one of these locks takes only later ones, as a
/// thread that forks does ([`hold`]), so that neither waits for the other.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Order {
    /// The entry points that the host registered.
    EntryPoints,
    /// The live instances.
    Instances,
    /// The instances that are starting.
    Starting,
    /// The `RexxStart` runs in flight.
    Runs,
    /// The threads that made a native call.
    NativeCallers,
    /// The native libraries loaded.
    Libraries,
    /// The parses kept for later calls.
    Parses,
    /// The copy of an instance that the next one starts from.
    Template,
    /// The interpreter's own program, while it is read.
    Program,
    /// The numbers of the interpreter's descriptors.
    Reserved,
    /// Whose turn it is to make a descriptor or to start a child process.
    Descriptors,
    /// The code body that is being decoded.
    Decoding,
    /// The native contexts of instances that have ended.
    Kept,
    /// The contexts that threads are attached to.
    Attachments,
    /// The libraries that registrations loaded.
    ClassicLibraries,
    /// The C library's `crypt`.
    Crypt,
    /// A value that is made once, where nothing above names it.
    Once,
    /// A lock under which a thread takes none of these but the two below.
    Leaf,
    /// The threads that start and end.
    Threads,
    /// The signal handlers installed. A thread that forks to start a command holds this lock
    /// alone.
    Signals,
}

/// Which of these locks this thread holds, as a check that it takes them in [`Order`]: a
/// deadlock with a thread that forks would be rare.
#[cfg(debug_assertions)]
mod taken {
    use super::{Cell, Order};

    thread_local! {
        /// A bit for each [`Order`].
        static TAKEN: Cell<u32> = const { Cell::new(0) };
    }

    /// A lock of this order that the thread holds, until this drops.
    pub(super) struct Taken(Order);

    impl Taken {
        #[track_caller]
        pub(super) fn new(order: Order) -> Taken {
            let taken = TAKEN.get();
            assert!(
                taken >> bit(order) == 0,
                "a thread takes the lock {order:?} while it holds that one or a later one"
            );
            TAKEN.set(taken | 1 << bit(order));
            Taken(order)
        }
    }

    impl Drop for Taken {
        fn drop(&mut self) {
            TAKEN.set(TAKEN.get() & !(1 << bit(self.0)));
        }
    }

    /// Forgets what the thread holds: one that forks takes every lock, and several of one order.
    #[cfg(unix)]
    pub(super) fn forget() {
        TAKEN.set(0);
    }

    #[expect(
        clippy::as_conversions,
        reason = "an enum becomes its number only through `as`"
    )]
    fn bit(order: Order) -> u8 {
        order as u8
    }
}

/// `std`'s `Mutex` for a `static`. A thread that forks holds it until the fork is over, so that
/// the child finds it free and what it guards whole. A panic doesn't poison it.
pub struct Mutex<T: 'static> {
    #[cfg_attr(
        not(any(unix, debug_assertions)),
        expect(dead_code, reason = "nothing forks, and nothing checks the order")
    )]
    order: Order,
    /// Whether a fork knows of this lock. One that was never taken needs no care.
    #[cfg(unix)]
    known: AtomicBool,
    /// Takes the lock for a fork, where it has to wait for more than the lock.
    #[cfg(unix)]
    before: Option<fn() -> MutexGuard<'static, T>>,
    /// Takes the threads that the child lacks out of the value.
    #[cfg(unix)]
    in_child: Option<fn(&mut T)>,
    value: std::sync::Mutex<T>,
}

impl<T: Send> Mutex<T> {
    /// A lock on `value`, for a `static`.
    #[expect(
        clippy::disallowed_methods,
        reason = "a fork holds this lock (`hold`), where one is possible"
    )]
    pub const fn new(order: Order, value: T) -> Mutex<T> {
        Mutex {
            order,
            #[cfg(unix)]
            known: AtomicBool::new(false),
            #[cfg(unix)]
            before: None,
            #[cfg(unix)]
            in_child: None,
            value: std::sync::Mutex::new(value),
        }
    }

    /// This lock, which a thread that forks takes by calling `take`.
    #[cfg_attr(not(unix), expect(unused, reason = "nothing forks"))]
    #[must_use]
    pub const fn before_fork(mut self, take: fn() -> MutexGuard<'static, T>) -> Mutex<T> {
        #[cfg(unix)]
        {
            self.before = Some(take);
        }
        self
    }

    /// This lock, whose value `change` changes in the child before the fork is over there.
    #[cfg_attr(not(unix), expect(unused, reason = "nothing forks"))]
    #[must_use]
    pub const fn in_child(mut self, change: fn(&mut T)) -> Mutex<T> {
        #[cfg(unix)]
        {
            self.in_child = Some(change);
        }
        self
    }

    /// Waits for the lock and takes it.
    #[inline]
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn lock(&'static self) -> MutexGuard<'static, T> {
        #[cfg(unix)]
        if !self.known.load(Ordering::Acquire) {
            self.make_known();
        }
        MutexGuard {
            #[cfg(debug_assertions)]
            _taken: taken::Taken::new(self.order),
            guard: self.value.lock().unwrap_or_else(PoisonError::into_inner),
        }
    }

    #[cfg(unix)]
    #[cold]
    fn make_known(&'static self) {
        let mut known = known();
        if !self.known.load(Ordering::Relaxed) {
            known.push(self);
            self.known.store(true, Ordering::Release);
        }
    }
}

/// Holds a [`Mutex`] until it drops.
#[must_use]
pub struct MutexGuard<'a, T> {
    #[cfg(debug_assertions)]
    _taken: taken::Taken,
    guard: std::sync::MutexGuard<'a, T>,
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

impl<'a, T> MutexGuard<'a, T> {
    /// Waits on `changed`, with the lock given up meanwhile.
    pub fn wait(self, changed: &Condvar) -> MutexGuard<'a, T> {
        MutexGuard {
            guard: (changed.wait(self.guard)).unwrap_or_else(PoisonError::into_inner),
            ..self
        }
    }

    /// Waits on `changed` for as long as `waits` holds for the value.
    pub fn wait_while(
        self,
        changed: &Condvar,
        waits: impl FnMut(&mut T) -> bool,
    ) -> MutexGuard<'a, T> {
        MutexGuard {
            guard: (changed.wait_while(self.guard, waits)).unwrap_or_else(PoisonError::into_inner),
            ..self
        }
    }

    /// [`MutexGuard::wait_while`] for no longer than `limit`.
    pub fn wait_timeout_while(
        self,
        changed: &Condvar,
        limit: Duration,
        waits: impl FnMut(&mut T) -> bool,
    ) -> MutexGuard<'a, T> {
        let (guard, _) = (changed.wait_timeout_while(self.guard, limit, waits))
            .unwrap_or_else(PoisonError::into_inner);
        MutexGuard { guard, ..self }
    }
}

/// A [`Mutex`] of any type.
#[cfg(unix)]
trait Lock: Sync {
    fn order(&self) -> Order;
    /// Takes it for a fork.
    fn hold(&'static self) -> Box<dyn Hold>;
}

#[cfg(unix)]
impl<T: Send> Lock for Mutex<T> {
    fn order(&self) -> Order {
        self.order
    }

    fn hold(&'static self) -> Box<dyn Hold> {
        Box::new(HeldLock {
            guard: self.before.map_or_else(|| self.lock(), |take| take()),
            in_child: self.in_child,
        })
    }
}

/// A [`Mutex`] of any type that a thread holds for a fork, until this drops.
#[cfg(unix)]
trait Hold {
    fn in_child(&mut self);
}

#[cfg(unix)]
struct HeldLock<T: 'static> {
    guard: MutexGuard<'static, T>,
    in_child: Option<fn(&mut T)>,
}

#[cfg(unix)]
impl<T> Hold for HeldLock<T> {
    fn in_child(&mut self) {
        if let Some(change) = self.in_child {
            change(&mut self.guard);
        }
    }
}

/// Every [`Mutex`] that a thread took before now.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "a thread that forks holds this lock too"
)]
fn known() -> std::sync::MutexGuard<'static, Vec<&'static dyn Lock>> {
    static KNOWN: std::sync::Mutex<Vec<&'static dyn Lock>> = std::sync::Mutex::new(Vec::new());
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`forks`].
#[cfg(unix)]
static FORKS: AtomicU32 = AtomicU32::new(0);

/// How many forks lie between this process and the one that loaded the interpreter, those for a
/// command left out. Not the process's id, which a later process of the line can get again.
#[cfg(unix)]
pub fn forks() -> u32 {
    FORKS.load(Ordering::Relaxed)
}

/// The locks that a thread holds for a fork, until this drops.
#[cfg(unix)]
#[must_use]
pub struct Held {
    locks: Vec<Box<dyn Hold>>,
    /// Keeps the other threads from taking a lock for the first time.
    _known: std::sync::MutexGuard<'static, Vec<&'static dyn Lock>>,
    counts: bool,
}

/// Takes every [`Mutex`] for a fork, waiting for the threads that hold one. The calling thread
/// holds none.
#[cfg(unix)]
pub fn hold() -> Held {
    // `std` makes these once, without a lock of this crate's: here, if they aren't made yet, so
    // that no other thread is making one at the fork.
    let _ = (std::io::stdin(), std::io::stdout());
    hold_from(Order::EntryPoints)
}

/// Takes only [`Order::Signals`], for a fork whose child starts a command and nothing else.
#[cfg(unix)]
pub fn hold_for_command() -> Held {
    hold_from(Order::Signals)
}

/// Takes the locks from `first` on.
#[cfg(unix)]
fn hold_from(first: Order) -> Held {
    loop {
        let mut locks = known().clone();
        let count = locks.len();
        locks.retain(|lock| lock.order() >= first);
        locks.sort_by_key(|lock| lock.order());
        let locks = (locks.into_iter())
            .map(|lock| {
                let held = lock.hold();
                #[cfg(debug_assertions)]
                taken::forget();
                held
            })
            .collect();
        // Last, since a thread that holds a lock may take another for the first time.
        let known = known();
        if known.len() == count {
            return Held {
                locks,
                _known: known,
                counts: first == Order::EntryPoints,
            };
        }
    }
}

#[cfg(unix)]
impl Held {
    /// Does what each lock's value needs in the child, and counts the fork.
    pub fn in_child(&mut self) {
        if self.counts {
            FORKS.fetch_add(1, Ordering::Relaxed);
        }
        for lock in &mut self.locks {
            lock.in_child();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Mutex, Order, hold, hold_for_command};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;
    use std::time::Duration;

    /// A fork waits for a thread that holds a lock, also for one that takes its next lock for the
    /// first time meanwhile. A fork for a command doesn't.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a fork that didn't wait would be over"
    )]
    fn a_fork_waits_for_the_threads_that_hold_a_lock() {
        static FIRST: Mutex<()> = Mutex::new(Order::Runs, ());
        static SECOND: Mutex<()> = Mutex::new(Order::Leaf, ());
        static OVER: AtomicBool = AtomicBool::new(false);
        let (taken, takes) = channel();
        let holder = std::thread::spawn(move || {
            let first = FIRST.lock();
            taken.send(()).expect("the test waits");
            std::thread::sleep(Duration::from_millis(100));
            let second = SECOND.lock();
            drop(first);
            std::thread::sleep(Duration::from_millis(100));
            OVER.store(true, Ordering::Relaxed);
            drop(second);
        });
        takes.recv().expect("the lock is taken");
        drop(hold_for_command());
        assert!(!OVER.load(Ordering::Relaxed));
        drop(hold());
        assert!(OVER.load(Ordering::Relaxed));
        holder.join().expect("the thread ends");
    }

    /// No thread takes a lock during a fork, be it for the first time.
    #[test]
    fn no_thread_takes_a_lock_during_a_fork() {
        static KNOWN: Mutex<()> = Mutex::new(Order::Runs, ());
        static NEW: Mutex<()> = Mutex::new(Order::Leaf, ());
        drop(KNOWN.lock());
        let held = hold();
        let (took, takes) = channel();
        for lock in [&KNOWN, &NEW] {
            let took = took.clone();
            std::thread::spawn(move || {
                drop(lock.lock());
                took.send(())
            });
        }
        assert!(takes.recv_timeout(Duration::from_millis(100)).is_err());
        drop(held);
        for _ in 0..2 {
            takes
                .recv_timeout(Duration::from_secs(20))
                .expect("the lock is free");
        }
    }

    /// Taking a lock after a later one is a mistake that debug builds find.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "a thread takes the lock Runs while")]
    fn a_thread_takes_the_locks_in_order() {
        static EARLY: Mutex<()> = Mutex::new(Order::Runs, ());
        static LATE: Mutex<()> = Mutex::new(Order::Leaf, ());
        let _late = LATE.lock();
        let _early = EARLY.lock();
    }
}

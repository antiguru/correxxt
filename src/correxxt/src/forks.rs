//! What lets a child that a host forks run programs while other threads of the host run some.
//!
//! The child has the memory of the whole process and only the thread that forked. So a lock that
//! another thread held stays held there, and a thread that serves the process is gone. What such
//! a thread serves is a [`PerProcess`], which the child makes anew. A lock on what the child
//! needs or can use of its parent's, such as the entry points the host registered, is held by the
//! thread that forks until the fork is over ([`hold`]). So is the lock under which
//! [`correxxt_api::once`] makes what a process makes once. A lock of `std`'s or
//! the C library's can't be held, so no thread of the interpreter's starts, ends or flushes C's
//! streams during a fork ([`correxxt_rxapi::threads`]).

#[cfg(unix)]
use correxxt_api::once::once;
#[cfg(unix)]
use std::sync::MutexGuard;
use std::sync::OnceLock;
#[cfg(unix)]
use std::sync::atomic::{AtomicU32, Ordering};

/// How many forks lie between this process and the one that loaded the interpreter. Not the
/// process's id, which a later process of the line can get again.
#[cfg(unix)]
static FORKS: AtomicU32 = AtomicU32::new(0);

/// [`FORKS`], 0 where nothing forks.
pub(crate) fn forks() -> u32 {
    #[cfg(unix)]
    return FORKS.load(Ordering::Relaxed);
    #[cfg(not(unix))]
    0
}

/// A value that each process makes for itself when it first asks for it.
pub(crate) struct PerProcess<T: 'static> {
    make: fn() -> T,
    value: OnceLock<T>,
    /// One more than the [`forks`] of the process whose `value` this is, 0 before one asked.
    #[cfg(unix)]
    owner: AtomicU32,
    /// The value of the processes forked from that one.
    #[cfg(unix)]
    forked: OnceLock<Box<PerProcess<T>>>,
}

impl<T> PerProcess<T> {
    pub(crate) const fn new(make: fn() -> T) -> PerProcess<T> {
        PerProcess {
            make,
            value: OnceLock::new(),
            #[cfg(unix)]
            owner: AtomicU32::new(0),
            #[cfg(unix)]
            forked: OnceLock::new(),
        }
    }

    /// This process's value.
    pub(crate) fn get(&'static self) -> &'static T {
        #[cfg(unix)]
        {
            crate::signal::watch_forks();
            self.of(forks())
        }
        #[cfg(not(unix))]
        self.value.get_or_init(self.make)
    }

    /// The value of the process that `forks` counts.
    #[cfg(unix)]
    fn of(&'static self, forks: u32) -> &'static T {
        let mine = forks + 1;
        let mut at = self;
        while let Err(owner) =
            (at.owner).compare_exchange(0, mine, Ordering::Relaxed, Ordering::Relaxed)
            && owner != mine
        {
            let next: &Box<_> = once(&at.forked, || Box::new(PerProcess::new(at.make)));
            at = next;
        }
        at.value.get_or_init(at.make)
    }
}

/// The locks held over a fork.
#[cfg(unix)]
pub(crate) struct Held {
    _entry_points: MutexGuard<'static, Vec<crate::capi::Registered>>,
    _embedding: crate::embedding::Held,
    round: MutexGuard<'static, crate::libraries::Round>,
    _parses: MutexGuard<'static, crate::loaded::Parses>,
    _template: MutexGuard<'static, crate::template::State>,
    _reserved: correxxt_rxapi::reserved::Held,
    inheritance: correxxt_rxapi::inheritance::Held,
    _decoding: MutexGuard<'static, ()>,
    _api: correxxt_api::ffi::Held,
    threads: correxxt_rxapi::threads::Held,
}

/// Locks what the child needs whole, waiting for other threads to be done with it. No thread
/// forks while it holds one of these locks, and a thread that holds one takes another only in
/// this order. What is made once without a lock of its own is made here if it isn't yet, so
/// that no other thread is making it at the fork.
#[cfg(unix)]
pub(crate) fn hold() -> Held {
    let _ = crate::loaded::library();
    let _ = correxxt_parse::keywords::table();
    let _ = (std::io::stdin(), std::io::stdout());
    Held {
        _entry_points: crate::capi::entry_points(),
        _embedding: crate::embedding::hold(),
        round: crate::libraries::round(),
        _parses: crate::loaded::parses(),
        _template: crate::template::state(),
        _reserved: correxxt_rxapi::reserved::hold(),
        inheritance: correxxt_rxapi::inheritance::hold(),
        _decoding: correxxt_parse::decoding(),
        _api: correxxt_api::ffi::hold(),
        threads: correxxt_rxapi::threads::hold(),
    }
}

#[cfg(unix)]
impl Held {
    /// Counts the fork, and has the child not wait for hooks that the parent's other threads run.
    pub(crate) fn in_child(&mut self) {
        FORKS.fetch_add(1, Ordering::Relaxed);
        self.round.leave_other_threads();
        self.inheritance.in_child();
        self.threads.in_child();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::PerProcess;

    /// Each process of a line of forks has a value of its own, also where the process before is
    /// still making its own.
    #[test]
    fn a_forked_process_makes_its_own_value() {
        static VALUE: PerProcess<std::sync::Mutex<u32>> =
            PerProcess::new(std::sync::Mutex::default);
        *VALUE.of(0).lock().expect("unpoisoned") = 1;
        let held = VALUE.of(0).lock().expect("unpoisoned");
        assert_eq!(*VALUE.of(1).lock().expect("unpoisoned"), 0);
        *VALUE.of(1).lock().expect("unpoisoned") = 2;
        assert_eq!(*VALUE.of(2).lock().expect("unpoisoned"), 0);
        assert_eq!(*VALUE.of(1).lock().expect("unpoisoned"), 2);
        assert_eq!(*held, 1);
    }
}

//! What each process of a line of forks has of its own. A thread that serves the process is gone in
//! a child that a host forks, so what it serves is a [`PerProcess`], which the child makes anew.
//! What the child needs or can use of its parent's is of a type of [`correxxt_forks`].

#[cfg(unix)]
use correxxt_forks::OnceLock as Forked;
use std::sync::OnceLock;
#[cfg(unix)]
use std::sync::atomic::{AtomicU32, Ordering};

/// Has a fork from now on take [`correxxt_forks`]'s locks. Each function that a host calls comes
/// here before it takes one.
pub(crate) fn watch() {
    #[cfg(unix)]
    crate::signal::watch_forks();
}

/// How many forks lie between this process and the one that loaded the interpreter, 0 where
/// nothing forks.
pub(crate) fn forks() -> u32 {
    #[cfg(unix)]
    return correxxt_forks::forks();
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
    forked: Forked<Box<PerProcess<T>>>,
}

impl<T> PerProcess<T> {
    #[expect(clippy::disallowed_methods, reason = "a child has a value of its own")]
    pub(crate) const fn new(make: fn() -> T) -> PerProcess<T> {
        PerProcess {
            make,
            value: OnceLock::new(),
            #[cfg(unix)]
            owner: AtomicU32::new(0),
            #[cfg(unix)]
            forked: Forked::new(),
        }
    }

    /// This process's value.
    pub(crate) fn get(&'static self) -> &'static T {
        watch();
        #[cfg(unix)]
        return self.of(forks());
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
            at = at.forked.get_or_init(|| Box::new(PerProcess::new(at.make)));
        }
        at.value.get_or_init(at.make)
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

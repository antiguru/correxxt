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

    /// Diagnosis only: whether a child's wake-ups through a static condition variable arrive.
    #[test]
    #[allow(unsafe_code, clippy::all, clippy::disallowed_methods, clippy::undocumented_unsafe_blocks, reason = "diagnosis")]
    fn diag_condvar() {
        use std::sync::Condvar;
        use std::time::Duration;
        static LOCK: correxxt_forks::Mutex<(u64, bool)> =
            correxxt_forks::Mutex::new(correxxt_forks::Order::Leaf, (0, false));
        static CHANGED: Condvar = Condvar::new();
        super::watch();
        let mut lines = String::new();
        for busy in [false, true] {
            *LOCK.lock() = (0, false);
            let mut threads = Vec::new();
            for at in 0..4_u64 {
                threads.push(std::thread::spawn(move || {
                    loop {
                        let mut state = if busy {
                            LOCK.lock().wait_while(&CHANGED, |state| !state.1 && state.0 % 4 != at)
                        } else {
                            LOCK.lock().wait_while(&CHANGED, |state| !state.1)
                        };
                        if state.1 {
                            return;
                        }
                        state.0 += 1;
                        drop(state);
                        CHANGED.notify_all();
                    }
                }));
            }
            std::thread::sleep(Duration::from_millis(100));
            for one in [false, true] {
                for timed in [false, true] {
                    let mut ends = std::collections::BTreeMap::new();
                    for _ in 0..300 {
                        let pid = unsafe { libc::fork() };
                        if pid == 0 {
                            unsafe { libc::alarm(10) };
                            let mut lost = 0;
                            for round in 0..20_u64 {
                                let target = 1_000_000_000 + round;
                                let waiter = std::thread::spawn(move || {
                                    let begun = std::time::Instant::now();
                                    if timed {
                                        drop(LOCK.lock().wait_timeout_while(
                                            &CHANGED,
                                            Duration::from_secs(2),
                                            |state| state.0 < target,
                                        ));
                                    } else {
                                        drop(LOCK.lock().wait_while(&CHANGED, |state| state.0 < target));
                                    }
                                    begun.elapsed() > Duration::from_secs(1)
                                });
                                std::thread::sleep(Duration::from_micros([0, 100, 1000, 3000][round as usize % 4]));
                                LOCK.lock().0 = target;
                                if one {
                                    CHANGED.notify_one();
                                } else {
                                    CHANGED.notify_all();
                                }
                                lost += i32::from(waiter.join().unwrap());
                            }
                            unsafe { libc::_exit(lost) };
                        }
                        let mut status = 0;
                        unsafe { libc::waitpid(pid, &raw mut status, 0) };
                        *ends.entry(status).or_insert(0) += 1;
                    }
                    lines += &format!("busy {busy} notify_one {one} timed {timed}: wait statuses {ends:?}\n");
                }
            }
            LOCK.lock().1 = true;
            CHANGED.notify_all();
            for thread in threads {
                thread.join().unwrap();
            }
        }
        panic!("{lines}");
    }
}

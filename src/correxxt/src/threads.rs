//! The threads that work beside the ones that run Rexx: the pool's, the timer's, and those that
//! wait for a command, a file or a socket.

use std::io;
use std::thread::{JoinHandle, Scope, ScopedJoinHandle};

use correxxt_forks::thread::Builder;

/// Starts `thread` for `work` with the halting signals blocked from its first instruction on.
///
/// # Errors
///
/// Where the system starts no thread.
pub(crate) fn start<T: Send + 'static>(
    thread: Builder,
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<JoinHandle<T>> {
    // A thread begins with its creator's mask. One that blocked the signals only once it ran could
    // take a signal that `SysKill` sends meanwhile, and `SysKill` would return before the handler
    // has run (`r[conc.halt.signal.call]`).
    crate::signal::blocked(|| thread.spawn(begin(work)))
}

/// [`start`] for a thread with no name and the usual stack.
///
/// # Panics
///
/// Where the system starts no thread.
pub(crate) fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    start(Builder::new(), work).expect("a thread starts")
}

/// [`spawn`] in `scope`.
pub(crate) fn spawn_scoped<'scope, T: Send + 'scope>(
    scope: &'scope Scope<'scope, '_>,
    work: impl FnOnce() -> T + Send + 'scope,
) -> ScopedJoinHandle<'scope, T> {
    crate::signal::blocked(|| correxxt_forks::thread::spawn_scoped(scope, begin(work)))
}

/// `work` on a thread that is to take no halting signal.
fn begin<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    || {
        #[cfg(all(test, target_os = "linux"))]
        assert!(tests::blocks_the_halting_signals());
        crate::signal::block();
        work()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    /// Whether this thread blocks SIGHUP, SIGINT and SIGTERM.
    pub(super) fn blocks_the_halting_signals() -> bool {
        const HALTING: u64 = 0x4003;
        let status = std::fs::read_to_string("/proc/thread-self/status").expect("this thread");
        let blocked = status
            .lines()
            .find_map(|line| line.strip_prefix("SigBlk:"))
            .map(|mask| u64::from_str_radix(mask.trim(), 16).expect("a hex mask"))
            .expect("a SigBlk line");
        blocked & HALTING == HALTING
    }

    /// A thread begins with the halting signals blocked, which [`super::begin`] checks before the
    /// thread does anything else, though its creator takes them.
    #[test]
    fn a_thread_takes_no_halting_signal_as_it_begins() {
        assert!(!blocks_the_halting_signals());
        let named = correxxt_forks::thread::Builder::new().name("named".into());
        let started = super::start(named, blocks_the_halting_signals).expect("a thread starts");
        assert!(started.join().expect("the check at its start holds"));
        assert!(
            super::spawn(blocks_the_halting_signals)
                .join()
                .expect("as above")
        );
        assert!(std::thread::scope(|scope| {
            super::spawn_scoped(scope, blocks_the_halting_signals)
                .join()
                .expect("as above")
        }));
        assert!(!blocks_the_halting_signals());
    }
}

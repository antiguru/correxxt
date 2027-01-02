//! The threads that work beside the ones that run Rexx: the pool's, the timer's, and those that
//! wait for a command, a file or a socket.

use std::io;
use std::thread::{JoinHandle, Scope, ScopedJoinHandle};

use correxxt_forks::thread::Builder;

/// Starts `thread` for `work` with the halting signals blocked from its first instruction on, or
/// on Apple's hosts from its first line of Rust on ([`creator_blocked`]).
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
    creator_blocked(|| thread.spawn(begin(work)))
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
    creator_blocked(|| correxxt_forks::thread::spawn_scoped(scope, begin(work)))
}

/// Runs `spawn` with the halting signals blocked in this thread, so that the thread it starts
/// begins with them blocked, except on Apple's hosts, where it runs `spawn` as it is.
pub(crate) fn creator_blocked<R>(spawn: impl FnOnce() -> R) -> R {
    // Apple's kernel gives a signal that every thread blocks to a thread that blocks it, where
    // it stays. In `rexx` that was the main thread, which never takes one, so a SIGINT sent while
    // the interpreter's thread started another was lost and the program ran on. There a new
    // thread blocks the signals at its first line instead, and can take one sent before that.
    #[cfg(target_vendor = "apple")]
    {
        spawn()
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        crate::signal::blocked(spawn)
    }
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

#[cfg(all(test, unix))]
mod halting_tests {
    use std::io::{Read as _, Write as _};

    /// **A halting signal sent while a thread starts another reaches its handler** in a process
    /// whose first thread blocks the signals, as `rexx`'s does. A forked child, whose one thread
    /// is its first, installs the handlers and blocks them there. A second thread takes them, and
    /// has a SIGINT sent to the child while [`super::creator_blocked`] runs on it. The child
    /// answers through a pipe whether a handler ran.
    #[test]
    fn a_signal_sent_while_a_thread_starts_another_is_taken() {
        if !crate::test_process::alone(
            "threads::halting_tests::a_signal_sent_while_a_thread_starts_another_is_taken",
        ) {
            return;
        }
        let (mut answer, mut report) = std::io::pipe().expect("a pipe");
        let child = crate::signal::fork();
        assert!(child >= 0, "the fork");
        if child == 0 {
            let taken = std::panic::catch_unwind(taken_while_starting).unwrap_or(false);
            let _ = report.write_all(if taken { b"taken" } else { b"lost" });
            std::process::exit(0);
        }
        drop(report);
        let mut answered = String::new();
        answer
            .read_to_string(&mut answered)
            .expect("the child's answer");
        assert_eq!(answered, "taken", "the SIGINT's handler never ran");
    }

    /// In the child: whether a handler ran for the SIGINT sent within [`super::creator_blocked`].
    fn taken_while_starting() -> bool {
        crate::install_signal_handlers();
        let before = crate::signal::halts();
        correxxt_forks::thread::Builder::new()
            .spawn(move || {
                crate::signal::receive();
                super::creator_blocked(|| {
                    let sent = std::process::Command::new("kill")
                        .args(["-INT", &std::process::id().to_string()])
                        .status()
                        .expect("kill runs");
                    assert!(sent.success());
                });
                // A handler runs as the mask lets the signal through, on this thread or another
                // that takes it; give another one a moment.
                for _ in 0..200 {
                    if crate::signal::halts() != before {
                        return true;
                    }
                    #[expect(clippy::disallowed_methods, reason = "a test waits for a handler")]
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                false
            })
            .expect("a thread starts")
            .join()
            .unwrap_or(false)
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

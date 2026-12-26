//! The signal handlers. A process entry point that starts Rexx for a user
//! installs them once: SIGINT and SIGTERM where the action is the default or
//! ignored, SIGHUP only where it is the default, never over a handler,
//! without `SA_RESTART`; SIGPIPE is ignored (`:146-148`). A handler sets
//! [`PENDING`] and writes one byte to the timer's wake socket, nothing else;
//! the timer thread serves it. These statics are the signal half of the
//! timer's wake source.

#![allow(unsafe_code)]

use std::os::fd::RawFd;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// The signals that halt every live interpreter, each with whether it is
/// installed over an ignored action too.
const HALTING: [(libc::c_int, bool); 3] = [
    (libc::SIGINT, true),
    (libc::SIGTERM, true),
    (libc::SIGHUP, false),
];

/// A signal arrived that the timer has not yet served.
static PENDING: AtomicBool = AtomicBool::new(false);

/// The nonblocking write end of the timer's wake socket, which lives as
/// long as the process.
static WAKE: AtomicI32 = AtomicI32::new(-1);

static INSTALL: Once = Once::new();

/// The calling thread's `pthread_t`, the `thread_id_t` the classic API names threads by.
pub(crate) fn current_thread() -> usize {
    // SAFETY: `pthread_self` has no preconditions.
    let thread = unsafe { libc::pthread_self() };
    // A `uintptr_t` on Apple's targets, an `unsigned long` elsewhere: as wide
    // as a pointer either way.
    #[cfg(target_vendor = "apple")]
    {
        thread
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        usize::try_from(thread).expect("a pthread_t is as wide as a pointer")
    }
}

/// `handler`'s address, as `sigaction` takes it.
#[expect(
    clippy::as_conversions,
    reason = "a function pointer becomes an address only through `as`"
)]
fn handler_address(handler: extern "C" fn(libc::c_int)) -> libc::sighandler_t {
    handler as libc::sighandler_t
}

/// Flushes the C library's output streams, so that what a C program embedding the interpreter
/// wrote through stdio before a program's output lands before it, also where standard output
/// is a file and stdio holds it back.
pub(crate) fn flush_c_streams() {
    // SAFETY: `fflush(NULL)` flushes every open output stream, each under its own lock.
    unsafe {
        libc::fflush(std::ptr::null_mut());
    }
}

/// Installs the handlers, once per process, with `wake` as the socket they
/// write to.
pub(crate) fn install(wake: RawFd) {
    INSTALL.call_once(|| {
        WAKE.store(wake, Ordering::Release);
        for (signal, over_ignored) in HALTING {
            install_where_unset(signal, over_ignored);
        }
        // SAFETY: `signal` with `SIG_IGN` installs no code of ours.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }
    });
}

/// Installs [`handler`] for `signal` where its action is the default, or
/// ignored where `over_ignored`.
fn install_where_unset(signal: libc::c_int, over_ignored: bool) {
    // SAFETY: both `sigaction` structs are zeroed plain data, which is a
    // valid value for every field, and each pointer passed is to a live
    // local or null. The handler installed is async-signal-safe (see its
    // own note).
    unsafe {
        let mut previous: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(signal, std::ptr::null(), &raw mut previous) != 0 {
            return;
        }
        let unset = previous.sa_sigaction == libc::SIG_DFL
            || over_ignored && previous.sa_sigaction == libc::SIG_IGN;
        if !unset {
            return;
        }
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler_address(handler);
        libc::sigfillset(&raw mut action.sa_mask);
        action.sa_flags = 0;
        libc::sigaction(signal, &raw const action, std::ptr::null_mut());
    }
}

extern "C" fn handler(_: libc::c_int) {
    PENDING.store(true, Ordering::Release);
    let wake = WAKE.load(Ordering::Acquire);
    // SAFETY: async-signal-safe: an atomic load and store, `write(2)` and
    // `errno`'s own location, which the handler saves and restores for the
    // code it interrupted. No allocation, no lock, no interpreter state.
    // `wake` is a nonblocking socket that is never closed, so the write
    // neither blocks nor reaches a reused descriptor; a full socket already
    // holds a wake.
    unsafe {
        let errno = errno_location();
        let saved = *errno;
        libc::write(wake, [0u8].as_ptr().cast(), 1);
        *errno = saved;
    }
}

/// This thread's `errno`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: `__errno_location` has no precondition.
    unsafe { libc::__errno_location() }
}

/// This thread's `errno`.
#[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: `__error` has no precondition.
    unsafe { libc::__error() }
}

/// This thread's `errno`.
#[cfg(any(target_os = "openbsd", target_os = "netbsd"))]
fn errno_location() -> *mut libc::c_int {
    // SAFETY: `__errno` has no precondition.
    unsafe { libc::__errno() }
}

/// The halting signals as a set.
fn halting() -> libc::sigset_t {
    // SAFETY: the set is initialised by `sigemptyset` before it is added to,
    // through a pointer to a live local.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut set);
        for (signal, _) in HALTING {
            libc::sigaddset(&raw mut set, signal);
        }
        set
    }
}

/// Changes this thread's mask by `how` with `set`, answering the mask before.
fn mask(how: libc::c_int, set: &libc::sigset_t) -> libc::sigset_t {
    // SAFETY: both pointers are to live values, and a zeroed `sigset_t` is a
    // valid place for the old mask.
    unsafe {
        let mut before: libc::sigset_t = std::mem::zeroed();
        libc::pthread_sigmask(how, set, &raw mut before);
        before
    }
}

/// Blocks the halting signals in this thread, so the kernel delivers them
/// only to a thread that takes them.
pub(crate) fn block() {
    mask(libc::SIG_BLOCK, &halting());
}

/// Unblocks the halting signals in this thread where the handlers are
/// installed: for the interpreter's own thread, which runs Rexx and drains
/// what a blocking wait posts, so a handler it takes has run before it
/// files that post.
pub(crate) fn receive() {
    if INSTALL.is_completed() {
        mask(libc::SIG_UNBLOCK, &halting());
    }
}

/// Runs `wait` with the halting signals unblocked in this thread where the
/// handlers are installed, and the thread's mask restored after: a signal
/// then interrupts the wait, and its handler has run before the wait
/// returns.
///
/// The kernel hands a signal sent to the process to one thread that takes
/// it, which may be another interpreter's: a terminal's Ctrl-C can end the
/// wait's child before that thread has run the handler, and this
/// interpreter would then find no signal arrived and run on past the
/// clause. Blocking and unblocking once more before the restore has the
/// kernel deliver a signal still pending for the process here, so its
/// handler has run before the wait returns.
pub(crate) fn unblocked<R>(wait: impl FnOnce() -> R) -> R {
    struct Restore(libc::sigset_t);
    impl Drop for Restore {
        fn drop(&mut self) {
            let halting = halting();
            mask(libc::SIG_BLOCK, &halting);
            mask(libc::SIG_UNBLOCK, &halting);
            mask(libc::SIG_SETMASK, &self.0);
        }
    }
    if !INSTALL.is_completed() {
        return wait();
    }
    let _restore = Restore(mask(libc::SIG_UNBLOCK, &halting()));
    wait()
}

/// Runs `start` with the halting signals blocked in this thread and the
/// thread's mask restored after, so a thread `start` spawns, such as the API
/// connection's reader, never takes them.
pub(crate) fn blocked<R>(start: impl FnOnce() -> R) -> R {
    struct Restore(libc::sigset_t);
    impl Drop for Restore {
        fn drop(&mut self) {
            mask(libc::SIG_SETMASK, &self.0);
        }
    }
    let _restore = Restore(mask(libc::SIG_BLOCK, &halting()));
    start()
}

/// The signal that interrupts the thread running a native call under
/// simulation: its handler does nothing, so a system
/// call it interrupts returns `EINTR`, and it halts nothing.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn interrupting() -> libc::c_int {
    libc::SIGRTMIN() + 3
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn interrupting() -> libc::c_int {
    libc::SIGURG
}

static INTERRUPT_INSTALL: Once = Once::new();

extern "C" fn interrupted(_: libc::c_int) {}

/// A thread [`Interrupter::interrupt`] signals with [`interrupting`].
pub(crate) struct Interrupter(libc::pthread_t);

// SAFETY: a `pthread_t` is a handle, valid on any thread while the thread it
// names lives; an `Interrupter`'s user signals only while that thread waits
// for it.
unsafe impl Send for Interrupter {}

impl Interrupter {
    /// This thread, with the do-nothing handler installed once per process
    /// where the signal's action is the default.
    pub(crate) fn here() -> Interrupter {
        INTERRUPT_INSTALL.call_once(|| {
            // SAFETY: as `install_where_unset`; the handler does nothing.
            unsafe {
                let mut previous: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(interrupting(), std::ptr::null(), &raw mut previous) != 0
                    || previous.sa_sigaction != libc::SIG_DFL
                {
                    return;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = handler_address(interrupted);
                libc::sigfillset(&raw mut action.sa_mask);
                action.sa_flags = 0;
                libc::sigaction(interrupting(), &raw const action, std::ptr::null_mut());
            }
        });
        // SAFETY: `pthread_self` has no precondition.
        Interrupter(unsafe { libc::pthread_self() })
    }

    /// Signals the thread, ending a system call it is blocked in.
    pub(crate) fn interrupt(&self) {
        // SAFETY: the thread is alive (see the `Send` impl).
        unsafe {
            libc::pthread_kill(self.0, interrupting());
        }
    }
}

/// `signal(number, SIG_IGN)` where `ignore`, else `signal(number, SIG_DFL)`,
/// for `rxunixsys`'s `SysSignal`: the `errno` of a refusal. It replaces any
/// action, the halting signals' handlers included, so a SIGINT after
/// `SysSignal(2, 'I')` is ignored and after `SysSignal(2, 'D')` ends the
/// process.
pub(crate) fn set_disposition(number: i32, ignore: bool) -> Result<(), i32> {
    let action = if ignore { libc::SIG_IGN } else { libc::SIG_DFL };
    // SAFETY: `SIG_IGN` and `SIG_DFL` install no code; `signal` checks the
    // number itself.
    let previous = unsafe { libc::signal(number, action) };
    if previous == libc::SIG_ERR {
        return Err(last_errno());
    }
    Ok(())
}

/// `kill(pid, number)` with the raw signal number, the real-time signals
/// included, for `rxunixsys`'s `SysKill`: the `errno` of a refusal.
pub(crate) fn send(pid: i32, number: i32) -> Result<(), i32> {
    // SAFETY: `kill` takes plain integers and has no precondition.
    if unsafe { libc::kill(pid, number) } != 0 {
        return Err(last_errno());
    }
    Ok(())
}

/// The `errno` the call before left.
fn last_errno() -> i32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(libc::EINVAL)
}

/// Whether a signal arrived since the last call.
pub(crate) fn take_pending() -> bool {
    PENDING
        .compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "these tests time real signals")]
mod tests {
    use correxxt_inventory::errors::expand;
    /// Running a program installs no handler: only a process entry point
    /// does, so this test binary keeps its dispositions.
    #[test]
    fn running_a_program_installs_no_handler() {
        let outcome = crate::run_program(
            "/no/such/dir/t.rex",
            b"say 'ran'".to_vec(),
            crate::Invocation::none(),
        );
        assert_eq!(outcome.stdout, b"ran\n");
        assert!(!super::INSTALL.is_completed());
    }

    /// Set in the process a test runs its case in alone.
    const ALONE: &str = "REXX_SIGNAL_CASE_ALONE";

    /// Whether this is the process the test `name` runs its case in: a halt
    /// reaches every live interpreter in the process. Elsewhere it runs that
    /// process and asserts it passed.
    fn alone(name: &str) -> bool {
        if std::env::var_os(ALONE).is_some() {
            return true;
        }
        let output = std::process::Command::new(std::env::current_exe().expect("this binary"))
            .args(["--exact", name, "--test-threads=1"])
            .env(ALONE, "1")
            .output()
            .expect("the case's process");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
        false
    }

    /// A signal whose handler ran as a command's child ended halts that
    /// command's clause, before the timer thread posts it. The flag is set
    /// with no wake written, so the timer thread does not take it.
    #[test]
    fn a_signal_pending_at_a_commands_end_halts_it() {
        if !alone("signal::tests::a_signal_pending_at_a_commands_end_halts_it") {
            return;
        }
        // Off the baton, and redirected, which waits on it.
        for command in [
            "address system 'sleep 0.5'",
            "address system 'sleep 0.5' with output stem o.",
        ] {
            let raiser = std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(200));
                super::PENDING.store(true, super::Ordering::Release);
            });
            let outcome = crate::run_program(
                "/no/such/dir/t.rex",
                format!("say 'a'\n{command}\nsay 'b' rc\n").into_bytes(),
                crate::Invocation::none(),
            );
            raiser.join().expect("the raiser");
            assert_eq!(String::from_utf8_lossy(&outcome.stdout), "a\n", "{command}");
            assert_eq!(
                String::from_utf8_lossy(&outcome.stderr),
                expand(&format!(
                    "     2 *-* {command}\n\
                     Error 4 running /no/such/dir/t.rex line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n"
                ))
            );
        }
    }

    /// A halt readies a deadline-woken activity that a nested loop has set
    /// aside only once: without threads, main's timed wait in an `INTERPRET` is
    /// due while another activity's pinned wait above it runs a busy one, and a
    /// second entry would end main's later `SysSleep` at once. The halt queued in the `INTERPRET`
    /// runs main's handler at the `INTERPRET` clause's end
    /// (`r[instr.interpret.deviation.199]`), before the sleep.
    #[test]
    fn a_halt_readies_a_set_aside_activity_once() {
        if !alone("signal::tests::a_halt_readies_a_set_aside_activity_once") {
            return;
        }
        let raiser = std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(1));
            super::PENDING.store(true, super::Ordering::Release);
            crate::timer::serve_signal();
        });
        let outcome = crate::run_program_without_threads(
            "s = .EventSemaphore~new\nu = .EventSemaphore~new\ncall on halt name mh\n\
              b = .b~new; b~start('go', u)\nc = .c~new; c~start('go', u)\n\
              interpret '/*pinned*/ r = s~wait(0.3)'\ncall time 'R'\ncall SysSleep 1\n\
              say 'slept' (time('E') >= 1)\nexit\nmh: say 'mh'; return\n\
              ::class b\n::method go\n  use arg u\n  call on halt name bh\n\
              interpret '/*pinned*/ u~wait'\n  return\nbh: return\n\
              ::class c\n::method go\n  use arg u\n  call on halt name ch\n  call time 'R'\n\
              do forever; if time('E') >= 2 then leave; end\n  u~post\n  return\nch: return\n",
            crate::Invocation::none(),
            crate::INTERPRETER_STACK_BYTES,
        );
        raiser.join().expect("the raiser");
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), "mh\nslept 1\n");
        assert_eq!(String::from_utf8_lossy(&outcome.stderr), "");
    }
}

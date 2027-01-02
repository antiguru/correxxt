//! The signal handlers. A process entry point that starts Rexx for a user
//! installs them once and for good; a host's `RexxStart` or instance has them
//! installed from its first until its last ends, and the host's own actions
//! put back then (`r[native.threads.signals.deviation.298]`): SIGINT and
//! SIGTERM where the action is the default or ignored, SIGHUP only where it
//! is the default, never over a handler, without `SA_RESTART`; SIGPIPE is
//! ignored. A handler notes its signal in [`ARRIVED`] and writes one byte to
//! the timer's wake socket, nothing else; the timer thread serves it. These
//! statics are the signal half of the timer's wake source.

#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use correxxt_forks::{Mutex, OnceLock, Order};

/// The signals that halt every live interpreter, each with whether it is
/// installed over an ignored action too.
const HALTING: [(libc::c_int, bool); 3] = [
    (libc::SIGINT, true),
    (libc::SIGTERM, true),
    (libc::SIGHUP, false),
];

/// The signals that arrived and that the timer has not yet served, each the
/// bit of its place in [`HALTING`], and above those bits, from [`COUNTED`] on, how many halting
/// signals [`handler`] has taken. The count is never taken back, so a write can tell whether a
/// signal came after it began however soon the timer serves it
/// ([`crate::standard_streams::write_output_until_halted`]). Both stand in one word, so
/// [`take_pending`] answers the count of exactly the signals it takes.
static ARRIVED: AtomicU32 = AtomicU32::new(0);

/// The count's unit in [`ARRIVED`].
const COUNTED: u32 = 1 << HALTING.len();

/// The nonblocking write end of the timer's wake socket, which lives as
/// long as the process.
static WAKE: AtomicI32 = AtomicI32::new(-1);

/// Whether the handlers are installed.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Who has the handlers installed, and the actions they replaced.
struct Installation {
    /// The [`Installed`]s that live.
    users: usize,
    /// How often this process was forked off: an [`Installed`] of a process
    /// before is none of this one's.
    forks: u32,
    /// Whether a process entry point installed them for good.
    kept: bool,
    /// The action each of [`HALTING`] had, where ours replaced it.
    halting: [Option<libc::sigaction>; HALTING.len()],
    /// The action SIGPIPE had.
    pipe: Option<libc::sigaction>,
}

static INSTALLATION: Mutex<Installation> = Mutex::new(
    Order::Signals,
    Installation {
        users: 0,
        forks: 0,
        kept: false,
        halting: [None; HALTING.len()],
        pipe: None,
    },
)
.in_child(Installation::leave_to_host);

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
    correxxt_forks::thread::apart(|| {
        // SAFETY: `fflush(NULL)` flushes every open output stream, each under its own lock.
        unsafe {
            libc::fflush(std::ptr::null_mut());
        }
    });
}

/// The handlers installed for a program or an instance of a host's, until
/// this drops, with [`Installation::forks`] as it stood.
#[must_use]
pub(crate) struct Installed(u32);

/// Whether [`watch_forks`] has registered its functions.
static WATCHED: AtomicBool = AtomicBool::new(false);

/// Has each fork from now on run [`before_fork`], [`in_parent`] and
/// [`in_child`]. Each function that a host calls comes here before it takes a
/// lock that a child needs.
pub(crate) fn watch_forks() {
    if WATCHED.load(Ordering::Acquire) {
        return;
    }
    // Two threads may both register them, and so may a child whose parent's
    // thread was here at the fork: a fork then runs each function twice, and
    // the second time does nothing. A lock around this would stay held there.
    //
    // SAFETY: the three functions take no argument, live as long as the
    // library, and do only what a fork's handlers may (their own notes).
    // Where the registration fails, a child keeps the signal handlers and
    // what its parent's threads held.
    unsafe {
        libc::pthread_atfork(Some(before_fork), Some(in_parent), Some(in_child));
    }
    WATCHED.store(true, Ordering::Release);
}

/// Has the handlers write to `wake`, in a process forked from the one that installed them.
pub(crate) fn wake_through(wake: RawFd) {
    WAKE.store(wake, Ordering::Release);
}

/// Forks this process, whose child has this thread alone.
pub(crate) fn fork() -> libc::pid_t {
    // SAFETY: the child has only this thread. What another thread held or served is held over the
    // fork or made anew there ([`crate::forks`], [`crate::fork`]).
    unsafe { libc::fork() }
}

/// Installs the handlers where they are not, with `wake` as the socket they
/// write to.
pub(crate) fn install(wake: RawFd) -> Installed {
    watch_forks();
    let mut installation = INSTALLATION.lock();
    installation.users += 1;
    if !INSTALLED.load(Ordering::Acquire) {
        WAKE.store(wake, Ordering::Release);
        for (at, (signal, over_ignored)) in HALTING.into_iter().enumerate() {
            installation.halting[at] = install_where_unset(signal, over_ignored);
        }
        installation.pipe = replace(libc::SIGPIPE, &ignoring());
        INSTALLED.store(true, Ordering::Release);
    }
    Installed(installation.forks)
}

thread_local! {
    /// The locks that the thread that forks holds from before the fork until
    /// after it.
    static FORKING: RefCell<Option<correxxt_forks::Held>> = const { RefCell::new(None) };
    /// Whether [`block`] blocked the halting signals in this thread.
    static BLOCKED: Cell<bool> = const { Cell::new(false) };
}

/// Takes [`correxxt_forks`]'s locks for the fork. Nothing forks while it
/// holds one of them, so this waits only for other threads to be done with
/// them. Where the fork starts a command it takes the installation's alone,
/// since the child only runs the command.
extern "C" fn before_fork() {
    // Where this runs the functions are registered, which they can't be again
    // from within one.
    WATCHED.store(true, Ordering::Release);
    let _ = FORKING.try_with(|forking| {
        if let Ok(mut forking) = forking.try_borrow_mut()
            && forking.is_none()
        {
            *forking = Some(if correxxt_rxapi::inheritance::is_spawning() {
                correxxt_forks::hold_for_command()
            } else {
                correxxt_forks::hold()
            });
        }
    });
}

/// Unlocks them, in the process that forked.
extern "C" fn in_parent() {
    let _ = FORKING.try_with(|forking| {
        if let Ok(mut forking) = forking.try_borrow_mut() {
            *forking = None;
        }
    });
}

/// Changes what the locks guard for the child, such as by
/// [`Installation::leave_to_host`], and unlocks them there. Only the thread
/// that forked lives in the child. What this does is async-signal-safe,
/// `sigaction`, `pthread_sigmask`, atomics, and locks and a cell of this
/// thread's own, but for memory it frees, which the C library lets a forked
/// child do.
extern "C" fn in_child() {
    let _ = FORKING.try_with(|forking| {
        let Ok(mut forking) = forking.try_borrow_mut() else {
            return;
        };
        if let Some(held) = forking.as_mut() {
            held.in_child();
        }
        *forking = None;
    });
    if BLOCKED.try_with(Cell::get).unwrap_or(false) {
        mask(libc::SIG_UNBLOCK, &halting());
    }
}

impl Installation {
    /// Gives a host's forked child the host's own actions, since no timer
    /// thread serves a signal there and [`WAKE`] is the parent's
    /// (`r[native.threads.signals.deviation.298]`).
    fn leave_to_host(&mut self) {
        if self.kept {
            return;
        }
        INSTALLED.store(false, Ordering::Release);
        self.put_back();
        self.users = 0;
        self.forks = self.forks.wrapping_add(1);
        ARRIVED.fetch_and(!(COUNTED - 1), Ordering::AcqRel);
    }

    /// Puts back each action that is still ours.
    fn put_back(&mut self) {
        for (before, (signal, _)) in self.halting.iter_mut().zip(HALTING) {
            if let Some(before) = before.take()
                && ours(signal)
            {
                replace(signal, &before);
            }
        }
        if let Some(before) = self.pipe.take()
            && ours(libc::SIGPIPE)
        {
            replace(libc::SIGPIPE, &before);
        }
    }
}

impl Installed {
    /// Keeps the handlers for as long as the process lives.
    pub(crate) fn keep(self) {
        INSTALLATION.lock().kept = true;
    }
}

impl Drop for Installed {
    /// Puts back, with the last of them, each action that is still ours. A
    /// signal that no program took is then left to the action it has now.
    fn drop(&mut self) {
        let mut installation = INSTALLATION.lock();
        if installation.forks != self.0 {
            return;
        }
        installation.users -= 1;
        if installation.users != 0 || installation.kept {
            return;
        }
        INSTALLED.store(false, Ordering::Release);
        installation.put_back();
        drop(installation);
        drop(take_pending());
    }
}

/// The action that ignores a signal, told from a host's own by a flag that
/// changes nothing there.
fn ignoring() -> libc::sigaction {
    // SAFETY: a zeroed `sigaction` is plain data, valid for every field.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = libc::SIG_IGN;
    action.sa_flags = libc::SA_NODEFER;
    action
}

/// The action that runs [`handler`].
fn halting_action() -> libc::sigaction {
    // SAFETY: as in `ignoring`; the mask filled is a live local's.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = handler_address(handler);
    // SAFETY: as above.
    unsafe { libc::sigfillset(&raw mut action.sa_mask) };
    action
}

/// The action of `signal`, or `None` where it can't be told.
fn action_of(signal: libc::c_int) -> Option<libc::sigaction> {
    // SAFETY: the struct is zeroed plain data and the pointer to it live; a
    // null new action changes nothing.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        (libc::sigaction(signal, std::ptr::null(), &raw mut action) == 0).then_some(action)
    }
}

/// Gives `signal` the action `action`, answering the one it had.
fn replace(signal: libc::c_int, action: &libc::sigaction) -> Option<libc::sigaction> {
    // SAFETY: as in `action_of`; `action` ignores the signal, is one the
    // process had, or runs `handler`, which is async-signal-safe (see its own
    // note).
    unsafe {
        let mut previous: libc::sigaction = std::mem::zeroed();
        (libc::sigaction(signal, action, &raw mut previous) == 0).then_some(previous)
    }
}

/// Whether `signal` still has the action [`install`] gave it.
fn ours(signal: libc::c_int) -> bool {
    action_of(signal).is_some_and(|action| {
        if signal == libc::SIGPIPE {
            action.sa_sigaction == libc::SIG_IGN && action.sa_flags & libc::SA_NODEFER != 0
        } else {
            action.sa_sigaction == handler_address(handler)
        }
    })
}

/// Installs [`handler`] for `signal` where its action is the default, or
/// ignored where `over_ignored`, answering the action it replaced.
fn install_where_unset(signal: libc::c_int, over_ignored: bool) -> Option<libc::sigaction> {
    let previous = action_of(signal)?;
    let unset = previous.sa_sigaction == libc::SIG_DFL
        || over_ignored && previous.sa_sigaction == libc::SIG_IGN;
    if !unset {
        return None;
    }
    replace(signal, &halting_action())
}

extern "C" fn handler(signal: libc::c_int) {
    if let Some(at) = HALTING.iter().position(|(halting, _)| *halting == signal) {
        let mut arrived = ARRIVED.load(Ordering::Acquire);
        while let Err(now) = ARRIVED.compare_exchange_weak(
            arrived,
            arrived.wrapping_add(COUNTED) | 1 << at,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            arrived = now;
        }
    }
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
    BLOCKED.with(|blocked| blocked.set(true));
    mask(libc::SIG_BLOCK, &halting());
}

/// Unblocks the halting signals in this thread where the handlers are
/// installed: for the interpreter's own thread, which runs Rexx and drains
/// what a blocking wait posts, so a handler it takes has run before it
/// files that post.
pub(crate) fn receive() {
    if INSTALLED.load(Ordering::Acquire) {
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
    if !INSTALLED.load(Ordering::Acquire) {
        return wait();
    }
    let _restore = Restore(mask(libc::SIG_UNBLOCK, &halting()));
    wait()
}

/// Runs `start` with the halting signals blocked in this thread and the
/// thread's mask restored after, so a thread `start` spawns, such as the API
/// connection's reader, never takes them. Apple's hosts have none of it
/// ([`crate::threads::creator_blocked`]).
#[cfg(not(target_vendor = "apple"))]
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

/// How many halting signals [`handler`] has taken since the process began
/// ([`crate::standard_streams::write_output_until_halted`]).
pub(crate) fn halts() -> u32 {
    ARRIVED.load(Ordering::Acquire) / COUNTED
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

static INTERRUPT_INSTALL: OnceLock<()> = OnceLock::new();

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
        INTERRUPT_INSTALL.get_or_init(|| {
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

/// Signals that arrived together, until each interpreter has seen them. Where
/// none had a program to halt, the last to drop them leaves them to the action
/// each had before ours (`r[native.threads.signals.deviation.298]`).
pub(crate) struct Arrived {
    /// Their bits in [`ARRIVED`].
    signals: u32,
    /// [`halts`] with them counted.
    count: u32,
    taken: AtomicBool,
}

impl Arrived {
    /// A process signal another interpreter already took, for scheduler tests.
    #[cfg(test)]
    pub(crate) fn already_taken_for_test(count: u32) -> Self {
        Self {
            signals: 0,
            count,
            taken: AtomicBool::new(true),
        }
    }

    /// A program is asked to halt for them.
    pub(crate) fn taken(&self) {
        self.taken.store(true, Ordering::Release);
    }

    /// How many halting signals had come when these were taken from the handler, themselves
    /// included.
    pub(crate) fn count(&self) -> u32 {
        self.count
    }
}

impl Drop for Arrived {
    fn drop(&mut self) {
        if *self.taken.get_mut() {
            return;
        }
        for (at, (signal, _)) in HALTING.into_iter().enumerate() {
            if self.signals & (1 << at) != 0 {
                leave_to_the_host(at, signal);
            }
        }
    }
}

/// Has `signal`, at `at` in [`HALTING`], do what it would without our
/// handler, which ends the process where the action was the default. In a
/// process that keeps the handlers it does nothing.
fn leave_to_the_host(at: usize, signal: libc::c_int) {
    let installation = INSTALLATION.lock();
    if installation.kept {
        return;
    }
    if INSTALLED.load(Ordering::Acquire) {
        let Some(before) = &installation.halting[at] else {
            return;
        };
        if before.sa_sigaction != libc::SIG_DFL || !ours(signal) {
            return;
        }
        replace(signal, before);
    }
    drop(installation);
    let mut only = halting();
    // SAFETY: the set is a live local that `halting` initialised, and `raise`
    // takes a plain integer.
    unsafe {
        libc::sigemptyset(&raw mut only);
        libc::sigaddset(&raw mut only, signal);
        let before = mask(libc::SIG_UNBLOCK, &only);
        libc::raise(signal);
        mask(libc::SIG_SETMASK, &before);
    }
}

/// The signals that arrived since the last call, if any did.
pub(crate) fn take_pending() -> Option<Arrived> {
    let arrived = ARRIVED.fetch_and(!(COUNTED - 1), Ordering::AcqRel);
    let signals = arrived % COUNTED;
    (signals != 0).then(|| Arrived {
        signals,
        count: arrived / COUNTED,
        taken: AtomicBool::new(false),
    })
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
        assert!(!super::INSTALLED.load(super::Ordering::Acquire));
    }

    /// The fork that starts a command waits for no lock that another thread's fork holds.
    #[test]
    fn a_command_starts_with_a_forks_locks_held() {
        super::watch_forks();
        let held = crate::capi::entry_points();
        let (started, starts) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut command = std::process::Command::new("true");
            // With a `PATH` of its own `std` starts it by a fork.
            command.env("PATH", "/usr/bin:/bin");
            let child = correxxt_rxapi::inheritance::spawning(|| command.spawn());
            started.send(child.and_then(|mut child| child.wait()))
        });
        let ended = starts.recv_timeout(std::time::Duration::from_secs(20));
        drop(held);
        assert!(
            ended
                .expect("the command starts")
                .expect("it runs")
                .success()
        );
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
                super::ARRIVED.fetch_or(1, super::Ordering::Release);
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
            super::ARRIVED.fetch_or(1, super::Ordering::Release);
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

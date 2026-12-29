//! Which descriptors a child process inherits. On a host that cannot create a
//! descriptor close-on-exec in the same call, a child started by one thread
//! while another thread is between creating a descriptor and setting the flag
//! inherits it. Every descriptor of the process's own made that way is made
//! under [`creating`], and every child is started under [`spawning`], which
//! take the same lock. The lock lives in this crate, the lowest that both the
//! API client and the interpreter build on, so that both take the same one.

/// Serialises descriptor creation with the start of child processes, where
/// the host needs it. A thread that forks holds it too ([`hold`]): a `Mutex`,
/// since a child can unlock one that its parent's threads wait for, and not an
/// `RwLock`, which wakes the first of them.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
static INHERITANCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

thread_local! {
    /// Whether this thread is in [`spawning`].
    static SPAWNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The lock, held over a fork so that the child finds it free. Linux needs no lock.
#[must_use]
pub struct Held(
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[expect(dead_code, reason = "held until dropped")]
    std::sync::MutexGuard<'static, ()>,
);

/// Takes the lock. A thread in [`spawning`] has it already and doesn't come here.
pub fn hold() -> Held {
    Held(
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        INHERITANCE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// Whether this thread is starting a child process in [`spawning`]. `std` starts some with a
/// fork of its own, whose child only runs the command and so needs no lock of its parent's.
pub fn is_spawning() -> bool {
    SPAWNING.get()
}

/// Runs `create`, which makes descriptors and sets them close-on-exec, so that
/// no child [`spawning`] starts meanwhile inherits them. Linux creates them
/// close-on-exec in the one call.
pub fn creating<T>(create: impl FnOnce() -> T) -> T {
    let _held = hold();
    create()
}

/// Runs `spawn`, which starts a child process, while no descriptor of the
/// process's own is half made. Hold it for the start only, not while the child
/// runs.
pub fn spawning<T>(spawn: impl FnOnce() -> T) -> T {
    /// Ends the start, also where `spawn` panics.
    struct Started;
    impl Drop for Started {
        fn drop(&mut self) {
            SPAWNING.set(false);
        }
    }
    let _held = hold();
    SPAWNING.set(true);
    let _started = Started;
    spawn()
}

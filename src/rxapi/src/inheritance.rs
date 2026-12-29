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

#[cfg(not(any(target_os = "linux", target_os = "android")))]
thread_local! {
    /// Whether this thread holds [`INHERITANCE`] in [`alone`].
    static ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The lock, held over a fork so that the child finds it free.
#[must_use]
pub struct Held(
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[expect(dead_code, reason = "held until dropped")]
    Option<std::sync::MutexGuard<'static, ()>>,
);

/// Takes the lock, unless this thread has it already: `std` starts some
/// commands with a fork of its own, whose child only runs the command.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn hold() -> Held {
    Held((!ALONE.get()).then(lock))
}

/// Linux needs no lock.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn hold() -> Held {
    Held()
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn lock() -> std::sync::MutexGuard<'static, ()> {
    INHERITANCE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs `run` under the lock.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn alone<T>(run: impl FnOnce() -> T) -> T {
    /// Says that the lock is free again, also where `run` panics.
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            ALONE.set(false);
        }
    }
    let _lock = lock();
    ALONE.set(true);
    let _done = Done;
    run()
}

/// Runs `create`, which makes descriptors and sets them close-on-exec, so that
/// no child [`spawning`] starts meanwhile inherits them. Linux creates them
/// close-on-exec in the one call, and needs no lock.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn creating<T>(create: impl FnOnce() -> T) -> T {
    create()
}

/// Runs `create`, which makes descriptors and sets them close-on-exec, so that
/// no child [`spawning`] starts meanwhile inherits them.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn creating<T>(create: impl FnOnce() -> T) -> T {
    alone(create)
}

/// Runs `spawn`, which starts a child process, while no descriptor of the
/// process's own is half made. Hold it for the start only, not while the child
/// runs.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn spawning<T>(spawn: impl FnOnce() -> T) -> T {
    spawn()
}

/// Runs `spawn`, which starts a child process, while no descriptor of the
/// process's own is half made. Hold it for the start only, not while the child
/// runs.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn spawning<T>(spawn: impl FnOnce() -> T) -> T {
    alone(spawn)
}

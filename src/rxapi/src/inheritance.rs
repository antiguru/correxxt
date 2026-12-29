//! Which descriptors a child process inherits. On a host that cannot create a
//! descriptor close-on-exec in the same call, a child started by one thread
//! while another thread is between creating a descriptor and setting the flag
//! inherits it. Every descriptor of the process's own made that way is made
//! under [`creating`], and every child is started under [`spawning`], which
//! take turns. This crate is the lowest that both the API client and the
//! interpreter build on, so both share the turns.

/// Whether a thread is in [`creating`] or [`spawning`], where the host needs them one at a time.
/// No thread holds this lock while it is in one of them. A macOS process forks one thread at a
/// time, from its first fork handler to its last: a thread that forks in [`spawning`] waits for
/// another's handlers, which take this lock ([`hold`]) and so may not wait for that thread.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
static BUSY: std::sync::Mutex<bool> = std::sync::Mutex::new(false);

/// Tells the next thread in [`BUSY`]'s queue that its turn has come.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
static FREE: std::sync::Condvar = std::sync::Condvar::new();

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn busy() -> std::sync::MutexGuard<'static, bool> {
    BUSY.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The one thread in [`creating`] or [`spawning`], until this drops. Linux needs no turns.
struct Turn;

impl Turn {
    fn take() -> Turn {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let mut busy = busy();
            while *busy {
                busy = FREE
                    .wait(busy)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            *busy = true;
        }
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            *busy() = false;
            FREE.notify_one();
        }
    }
}

thread_local! {
    /// Whether this thread is in [`spawning`].
    static SPAWNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The lock on whose turn it is, held over a fork so that the child finds it free.
#[must_use]
pub struct Held(
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    std::sync::MutexGuard<'static, bool>,
);

/// Takes the lock on whose turn it is, and waits for no turn to end.
pub fn hold() -> Held {
    Held(
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        busy(),
    )
}

impl Held {
    /// Ends the turn of a thread that the child doesn't have. A descriptor that it was making
    /// stays open in the child, and may lack the flag.
    pub fn in_child(&mut self) {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            *self.0 = false;
        }
    }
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
    let _turn = Turn::take();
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
    let _turn = Turn::take();
    SPAWNING.set(true);
    let _started = Started;
    spawn()
}

#[cfg(test)]
mod tests {
    /// A fork's handlers wait for no thread that starts a child process or makes a descriptor.
    #[test]
    fn a_fork_waits_for_no_turn() {
        super::creating(|| {
            let (held, holds) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _held = super::hold();
                held.send(())
            });
            holds
                .recv_timeout(std::time::Duration::from_secs(20))
                .expect("the lock is free");
        });
    }
}

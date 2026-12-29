//! Which descriptors a child process inherits. On a host that cannot create a
//! descriptor close-on-exec in the same call, a child started by one thread
//! while another thread is between creating a descriptor and setting the flag
//! inherits it. Every descriptor of the process's own made that way is made
//! under [`creating`], and every child is started under [`spawning`], which
//! take turns. This crate is the lowest that both the API client and the
//! interpreter build on, so both share the turns.

/// Whose turn it is.
#[derive(Clone, Copy, PartialEq)]
enum State {
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    Free,
    /// A thread is in [`creating`].
    Creating,
    /// A thread is in [`spawning`].
    Spawning,
}

/// The state, where the host needs the threads in [`creating`] and [`spawning`] one at a time. No
/// thread holds this lock while it is in one of them. A macOS process forks one thread at a time,
/// from its first fork handler to its last: a thread that forks in [`spawning`] waits for
/// another's handlers, which take this lock ([`hold`]) and so may not wait for that thread.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
static STATE: std::sync::Mutex<State> = std::sync::Mutex::new(State::Free);

/// Tells the threads that wait for [`STATE`] that a turn is over.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
static OVER: std::sync::Condvar = std::sync::Condvar::new();

/// Locks [`STATE`] once `waits` no longer holds for it.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn state(waits: impl Fn(State) -> bool) -> std::sync::MutexGuard<'static, State> {
    let state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    OVER.wait_while(state, |state| waits(*state))
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The one thread in [`creating`] or [`spawning`], until this drops. Linux needs no turns.
struct Turn;

impl Turn {
    #[cfg_attr(
        any(target_os = "linux", target_os = "android"),
        expect(unused_variables, reason = "Linux needs no turns")
    )]
    fn take(next: State) -> Turn {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            *state(|state| state != State::Free) = next;
        }
        Turn
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            *state(|_| false) = State::Free;
            OVER.notify_all();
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
    std::sync::MutexGuard<'static, State>,
);

/// Takes the lock on whose turn it is once no thread is in [`creating`], so that the child has no
/// descriptor that lacks the flag. It doesn't wait for a thread in [`spawning`], which may itself
/// wait for this fork.
pub fn hold() -> Held {
    Held(
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        state(|state| state == State::Creating),
    )
}

impl Held {
    /// Ends the turn of a thread in [`spawning`], which the child doesn't have. The pipes that
    /// `std` was making there stay open in the child, and may lack the flag.
    pub fn in_child(&mut self) {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            *self.0 = State::Free;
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
    let _turn = Turn::take(State::Creating);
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
    let _turn = Turn::take(State::Spawning);
    SPAWNING.set(true);
    let _started = Started;
    spawn()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    /// A fork's handlers wait for no thread that starts a child process.
    #[test]
    fn a_fork_waits_for_no_start_of_a_child() {
        super::spawning(|| {
            let (held, holds) = channel();
            std::thread::spawn(move || {
                let _held = super::hold();
                held.send(())
            });
            holds
                .recv_timeout(Duration::from_secs(20))
                .expect("the lock is free");
        });
    }

    /// A fork waits for a thread that makes a descriptor, where it does so in two calls.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a fork that didn't wait would be over"
    )]
    fn a_fork_waits_for_a_descriptor_that_is_being_made() {
        use std::sync::atomic::{AtomicBool, Ordering};

        static MADE: AtomicBool = AtomicBool::new(false);
        let (begun, begins) = channel();
        let maker = std::thread::spawn(move || {
            super::creating(|| {
                begun.send(()).expect("the test waits");
                std::thread::sleep(Duration::from_millis(100));
                MADE.store(true, Ordering::Relaxed);
            });
        });
        begins.recv().expect("the descriptor is begun");
        drop(super::hold());
        assert!(MADE.load(Ordering::Relaxed));
        maker.join().expect("the descriptor is made");
    }
}

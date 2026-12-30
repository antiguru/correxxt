//! What a fork of the process leaves usable in the child.
//!
//! A host may fork while its other threads run programs. The child has the memory of the whole
//! process and only the thread that forked, so a lock that another thread held stays held there,
//! and a value that one was making is never finished. What is kept in a `static` is therefore of
//! a type of this crate, which `clippy.toml` sees to:
//!
//! * a [`Mutex`], which the thread that forks holds until the fork is over ([`hold`]);
//! * a [`OnceLock`], whose value is made under such a lock.
//!
//! A condition variable is `std`'s `Condvar` there too. In a child forked while threads waited on
//! one, or were waking each other through it, the child's own threads still get their wake-ups, as
//! repeated forks on Linux and on macOS showed.
//!
//! `std`'s own types serve everywhere else: what only the threads that the child lacks can reach
//! needs no care. Those locks are made with `Mutex::from` or `Default`, which a `static` can't
//! call.
//!
//! A lock of `std`'s or of the C library's can't be held. [`thread`] starts the interpreter's
//! threads so that no fork comes into where `std` takes one, and [`answer`] waits without a
//! semaphore that macOS keeps from the child.
//!
//! Where nothing forks, these only wrap `std`'s types.

pub mod answer;
mod lock;
mod once;
pub mod thread;

#[cfg(unix)]
pub use lock::{Held, forks, hold, hold_for_command};
pub use lock::{Mutex, MutexGuard, Order};
pub use once::OnceLock;

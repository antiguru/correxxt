//! Values that a process makes once.
//!
//! A child has only the thread that forked, so a `OnceLock` that another thread was filling at
//! the fork stays half filled there, and who asks for its value waits for ever. [`once`] fills
//! each under one lock, which a thread that forks holds until the fork is over ([`making`]).

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

/// The lock that every value of [`once`] is made under.
pub fn making() -> MutexGuard<'static, ()> {
    static MAKING: Mutex<()> = Mutex::new(());
    MAKING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The value in `cell`, which `make` makes where there is none yet. `make` must not ask for
/// another value made this way, nor fork.
#[inline]
pub fn once<T>(cell: &OnceLock<T>, make: impl FnOnce() -> T) -> &T {
    match cell.get() {
        Some(value) => value,
        None => first(cell, make),
    }
}

#[cold]
fn first<T>(cell: &OnceLock<T>, make: impl FnOnce() -> T) -> &T {
    let _making = making();
    cell.get_or_init(make)
}

//! One value that one thread waits for and another gives.
//!
//! `std`'s channels park the thread that waits. On macOS that uses a semaphore which the thread
//! keeps for its life and the kernel doesn't hand to a forked child: a child whose only thread
//! waited on one before the fork is ended when it does so again. So a thread that a host may fork
//! from waits here, on a condition variable of the one wait.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

enum State<T> {
    Awaited,
    Given(T),
    /// Its [`Giver`] is gone, or the value is taken.
    Over,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The side that gives the value.
pub struct Giver<T>(Arc<Shared<T>>);

/// The side that waits for it.
pub struct Awaited<T>(Arc<Shared<T>>);

/// The two sides of one value.
#[must_use]
pub fn answer<T>() -> (Giver<T>, Awaited<T>) {
    let shared = Arc::new(Shared {
        state: Mutex::from(State::Awaited),
        changed: Condvar::default(),
    });
    (Giver(Arc::clone(&shared)), Awaited(shared))
}

impl<T> Giver<T> {
    /// Gives the value, which ends the wait.
    pub fn give(self, value: T) {
        *self.0.lock() = State::Given(value);
    }
}

impl<T> Drop for Giver<T> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        if matches!(*state, State::Awaited) {
            *state = State::Over;
        }
        drop(state);
        self.0.changed.notify_all();
    }
}

impl<T> Awaited<T> {
    /// Whether [`Awaited::wait`] would return at once.
    #[must_use]
    pub fn ended(&self) -> bool {
        !matches!(*self.0.lock(), State::Awaited)
    }

    /// Waits for the value: `None` where its [`Giver`] dropped without one.
    #[must_use]
    pub fn wait(self) -> Option<T> {
        let mut state = self.0.lock();
        while matches!(*state, State::Awaited) {
            state = (self.0.changed)
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        match std::mem::replace(&mut *state, State::Over) {
            State::Given(value) => Some(value),
            State::Awaited | State::Over => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::answer;

    #[test]
    fn a_wait_ends_with_the_value_or_with_its_giver() {
        let (giver, awaited) = answer();
        let waiting = std::thread::spawn(|| awaited.wait());
        giver.give(5);
        assert_eq!(waiting.join().expect("the wait ends"), Some(5));

        let (giver, awaited) = answer::<u32>();
        assert!(!awaited.ended());
        let waiting = std::thread::spawn(|| awaited.wait());
        drop(giver);
        assert_eq!(waiting.join().expect("the wait ends"), None);

        let (giver, awaited) = answer::<u32>();
        drop(giver);
        assert!(awaited.ended());
    }
}

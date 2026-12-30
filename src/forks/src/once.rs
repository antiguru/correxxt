//! Values that a process makes once.

#[cfg(unix)]
use crate::Mutex;
use crate::Order;

/// `std`'s `OnceLock` for a `static`. One that another thread was filling at a fork would stay
/// half filled in the child, and who asks for its value there would wait for ever. So a value is
/// made under a [`Mutex`], which a thread that forks holds.
pub struct OnceLock<T: 'static> {
    value: std::sync::OnceLock<T>,
    #[cfg(unix)]
    making: Mutex<()>,
}

impl<T> OnceLock<T> {
    /// No value yet. Making it takes no other lock of this crate's but [`Order::Leaf`]'s and the
    /// later ones, and makes no other such value.
    #[must_use]
    pub const fn new() -> OnceLock<T> {
        OnceLock::ordered(Order::Once)
    }

    /// No value yet. Making it takes no lock of this crate's before `order`, or of it.
    #[expect(
        clippy::disallowed_methods,
        reason = "the value is made under a lock that a fork holds"
    )]
    #[cfg_attr(not(unix), expect(unused_variables, reason = "nothing forks"))]
    #[must_use]
    pub const fn ordered(order: Order) -> OnceLock<T> {
        OnceLock {
            value: std::sync::OnceLock::new(),
            #[cfg(unix)]
            making: Mutex::new(order, ()),
        }
    }

    /// The value, if it is made.
    #[inline]
    pub fn get(&self) -> Option<&T> {
        self.value.get()
    }

    /// The value, which `make` makes where there is none yet. `make` doesn't fork.
    #[inline]
    pub fn get_or_init(&'static self, make: impl FnOnce() -> T) -> &'static T {
        match self.value.get() {
            Some(value) => value,
            None => self.first(make),
        }
    }

    #[cold]
    fn first(&'static self, make: impl FnOnce() -> T) -> &'static T {
        #[cfg(unix)]
        let _making = self.making.lock();
        self.value.get_or_init(make)
    }

    /// Sets the value.
    ///
    /// # Errors
    ///
    /// `value`, where there is one already.
    pub fn set(&'static self, value: T) -> Result<(), T> {
        #[cfg(unix)]
        let _making = self.making.lock();
        self.value.set(value)
    }
}

impl<T> Default for OnceLock<T> {
    fn default() -> OnceLock<T> {
        OnceLock::new()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A fork waits until a value that another thread is making is whole.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a fork that didn't wait would be over"
    )]
    fn a_fork_waits_for_a_value_that_is_being_made() {
        static VALUE: OnceLock<()> = OnceLock::new();
        static MADE: AtomicBool = AtomicBool::new(false);
        let (begun, begins) = std::sync::mpsc::channel();
        let maker = std::thread::spawn(move || {
            VALUE.get_or_init(|| {
                begun.send(()).expect("the test waits");
                std::thread::sleep(std::time::Duration::from_millis(100));
                MADE.store(true, Ordering::Relaxed);
            });
        });
        begins.recv().expect("the value is begun");
        let held = crate::hold();
        assert!(MADE.load(Ordering::Relaxed));
        drop(held);
        maker.join().expect("the value is made");
    }
}

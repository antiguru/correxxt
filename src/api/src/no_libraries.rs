//! The part of `libloading` that this crate uses, for a host with no dynamic loader: every
//! search for a library finds none, so nothing holds one and the calls on one are never made.

use std::convert::Infallible;
use std::ffi::OsStr;
use std::marker::PhantomData;
use std::ops::Deref;

/// A loaded library, which this host never has.
pub enum Library {}

/// The address of a symbol in a loaded library, which this host never has.
pub struct Symbol<'lib, T> {
    never: Infallible,
    library: PhantomData<&'lib T>,
}

/// Why no library was loaded.
#[derive(Debug)]
pub struct NoLoader;

impl Library {
    /// Refuses every library. Safe, unlike `libloading`'s, since nothing is loaded.
    pub fn new<P: AsRef<OsStr>>(_path: P) -> Result<Library, NoLoader> {
        Err(NoLoader)
    }

    /// The symbol of a library that does not exist, so nothing calls this.
    pub fn get<T>(&self, _symbol: &[u8]) -> Result<Symbol<'_, T>, NoLoader> {
        match *self {}
    }
}

/// `libloading` unloads a library here.
impl Drop for Library {
    fn drop(&mut self) {
        match *self {}
    }
}

impl<T> Deref for Symbol<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        match self.never {}
    }
}

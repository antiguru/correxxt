//! Narrow, unpinned in-place construction of owned values.
//!
//! Initializers may not inspect or borrow uninitialized storage. On success
//! the entire value is initialized; on unwind, all initialized parts are
//! destroyed and the allocation remains owned as `MaybeUninit<T>`.
#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::mem;
use std::ptr;

/// A value or an initializer which consumes itself to initialize a slot.
///
/// # Safety
/// Implementations must initialize exactly one valid T on normal return.
/// On unwind they must drop every initialized part of T exactly once,
/// leaving the memory ready to deallocate without dropping T.
pub(crate) unsafe trait Init<T> {
    /// # Safety
    /// slot points to aligned, writable, uninitialized storage for T, with
    /// exclusive access for this call.
    unsafe fn init(self, slot: *mut T);
}

// SAFETY: writing an already valid value cannot unwind.
unsafe impl<T> Init<T> for T {
    unsafe fn init(self, slot: *mut T) {
        // SAFETY: the trait contract supplies writable, aligned storage.
        unsafe { slot.write(self) };
    }
}

struct With<T, F> {
    f: F,
    _type: PhantomData<fn(*mut T)>,
}

// SAFETY: With is constructible only through from_fn, which requires this
// exact invariant; no safe caller can supply an arbitrary raw initializer.
unsafe impl<T, R, F: FnOnce(*mut T, &mut bool) -> R> Init<T> for With<T, F> {
    unsafe fn init(self, slot: *mut T) {
        // The closure can finish all writes and then panic while dropping
        // its captures. Keep ownership of a completed T outside it until
        // the call, including those destructors, returns.
        struct Whole<T> {
            slot: *mut T,
            initialized: bool,
        }
        impl<T> Drop for Whole<T> {
            fn drop(&mut self) {
                if self.initialized {
                    // SAFETY: the from_fn contract sets the flag only once
                    // the entire value is valid and all field guards disarmed.
                    unsafe { ptr::drop_in_place(self.slot) };
                }
            }
        }
        let mut whole = Whole {
            slot,
            initialized: false,
        };
        (self.f)(slot, &mut whole.initialized);
        assert!(whole.initialized, "initializer returned without completing");
        whole.initialized = false;
    }
}

/// # Safety
/// f must initialize a valid T, then set completed to true, only after
/// disarming its partial guards. Until completed is true, f must clean
/// initialized parts up itself on unwind. After true, the outer Whole
/// guard owns T; f may not touch its contents or reset the flag.
pub(crate) unsafe fn from_fn<T, R, F: FnOnce(*mut T, &mut bool) -> R>(f: F) -> impl Init<T> {
    With {
        f,
        _type: PhantomData,
    }
}

/// A field that was fully initialized, but whose enclosing struct was not.
pub(crate) struct Field<T>(*mut T);

impl<T> Drop for Field<T> {
    fn drop(&mut self) {
        // SAFETY: field() creates a guard only after successful initialization.
        // The enclosing slot remains allocated until all guards drop.
        unsafe { ptr::drop_in_place(self.0) };
    }
}

/// # Safety
/// slot is aligned, uninitialized and uniquely writable for T; it stays
/// allocated until the resulting guard is dropped or forgotten.
pub(crate) unsafe fn field<T>(slot: *mut T, init: impl Init<T>) -> Field<T> {
    // SAFETY: same slot contract, and Init promises cleanup on unwind.
    unsafe { init.init(slot) };
    Field(slot)
}

/// # Safety
/// Same slot and guard contract as field(). A separate signature supplies
/// the exact expected field type to ordinary expressions such as Default.
pub(crate) unsafe fn field_value<T>(slot: *mut T, value: T) -> Field<T> {
    // SAFETY: the caller supplies the slot contract.
    unsafe { field(slot, value) }
}

/// An array constructor that never materializes the whole array on the stack.
pub(crate) fn array<T, I: Init<T>, const N: usize>(
    mut make: impl FnMut(usize) -> I,
) -> impl Init<[T; N]> {
    struct Prefix<T> {
        first: *mut T,
        count: usize,
    }
    impl<T> Drop for Prefix<T> {
        fn drop(&mut self) {
            // SAFETY: precisely the first count elements have initialized.
            unsafe { ptr::drop_in_place(ptr::slice_from_raw_parts_mut(self.first, self.count)) };
        }
    }
    // SAFETY: the closure initializes each element once. If make or init
    // panics, Prefix destroys the initialized prefix and Init cleans its
    // own partially initialized element.
    unsafe {
        from_fn(move |slot: *mut [T; N], completed| {
            let mut prefix = Prefix {
                first: slot.cast::<T>(),
                count: 0,
            };
            for i in 0..N {
                let init = make(i);
                // SAFETY: i is in bounds and hasn't been initialized.
                init.init(prefix.first.add(i));
                prefix.count += 1;
            }
            mem::forget(prefix);
            *completed = true;
        })
    }
}

/// Allocates first; the initializer owns only the field values and functions.
pub(crate) fn boxed<T>(init: impl Init<T>) -> Box<T> {
    let mut slot = Box::<T>::new_uninit();
    // SAFETY: slot is uniquely allocated and the initializer has the
    // Init<T> invariant. On unwind the box frees the raw storage only.
    unsafe {
        init.init(slot.as_mut_ptr());
        slot.assume_init()
    }
}

/// The unused literal is a compile-time completeness/duplicate/type-field
/// check; the unused reference closure rejects unaligned packed fields.
/// The field guard tuple uses Rust's own partial aggregate unwind cleanup.
/// The hygienic success token prevents a field expression from using an
/// early return to pretend the entire struct was initialized.
macro_rules! init {
    (@field [] $slot:expr, $value:expr) => {
        $crate::inplace::field_value($slot, $value)
    };
    (@field [inplace] $slot:expr, $value:expr) => {
        $crate::inplace::field($slot, $value)
    };
    (
        $ty:ident {
            $($(#[cfg($cfg:meta)])* $(@ $kind:ident)? $name:ident : $value:expr),* $(,)?
        }
    ) => {{
        let _complete = || {
            fn uncalled<T>() -> T { unreachable!("type check only") }
            $ty { $($(#[cfg($cfg)])* $name: uncalled(),)* }
        };
        let _aligned = |v: &$ty| {
            $($(#[cfg($cfg)])* let _ = &v.$name;)*
        };
        struct Completed;
        let initialize = move |slot: *mut $ty, completed: &mut bool| -> Completed {
            let fields = (
                $($(#[cfg($cfg)])* {
                    // Evaluate user expressions outside the unsafe block.
                    // The nested closure confines a user-written return to the
                    // expression, before any field write has happened.
                    #[allow(clippy::redundant_closure_call)]
                    let value = (|| $value)();
                    // SAFETY: aligned distinct fields in this unique struct slot.
                    #[allow(unsafe_code)]
                    let guard = unsafe {
                        $crate::inplace::init!(@field [$($kind)?] &raw mut (*slot).$name, value)
                    };
                    guard
                },)*
            );
            // All fields are initialized; the enclosing T now owns them.
            ::std::mem::forget(fields);
            *completed = true;
            Completed
        };
        // SAFETY: exhaustive literal checks field coverage and alignment
        // above. Field guards clean up on panic; Completed can only be
        // returned after all fields finish.
        #[allow(unsafe_code)]
        let init = unsafe { $crate::inplace::from_fn(initialize) };
        init
    }};
}

pub(crate) use init;

#[cfg(test)]
mod tests;

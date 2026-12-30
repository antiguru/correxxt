//! The bytes a heap object holds outside its slot, which the collector's
//! triggers and the heap limit count.

use correxxt_num::Number;

use crate::{ArraySlots, Bytes, SLOT_BYTES};

/// The bytes a value holds in allocations of its own, as the heap counts them.
///
/// The heap adds this figure when an object is made and takes it off when the
/// object is freed, so a change to it has to be recorded where it happens
/// ([`Heap::get_mut`](crate::Heap::get_mut)). Derive it: every field then says
/// that it counts, or why it doesn't. No impl here is for a shared pointer,
/// since what two objects share would count twice.
///
/// ```
/// use correxxt_core::HeldBytes;
///
/// #[derive(HeldBytes)]
/// struct Table {
///     #[held(count)]
///     slots: Vec<u32>,
///     #[held(plain)]
///     used: usize,
///     #[held(skip = "replaced unrecorded")]
///     name: Vec<u8>,
/// }
///
/// let table = Table { slots: Vec::with_capacity(8), used: 0, name: vec![0; 100] };
/// assert_eq!(table.held_bytes(), 32);
/// ```
///
/// A `plain` field is `Copy`, or its struct doesn't compile:
///
/// ```compile_fail,E0277
/// #[derive(correxxt_core::HeldBytes)]
/// struct Table {
///     #[held(plain)]
///     used: Vec<u8>,
/// }
/// ```
pub trait HeldBytes {
    fn held_bytes(&self) -> usize;
}

/// Counts what is inside the box and not the box: its size is fixed, as the
/// slot's own width is.
impl<T: HeldBytes> HeldBytes for Box<T> {
    #[inline]
    fn held_bytes(&self) -> usize {
        (**self).held_bytes()
    }
}

impl<T: HeldBytes> HeldBytes for Option<T> {
    #[inline]
    fn held_bytes(&self) -> usize {
        self.as_ref().map_or(0, T::held_bytes)
    }
}

/// `Copy` elements own nothing further, so the capacity is all there is.
impl<T: Copy> HeldBytes for Vec<T> {
    #[inline]
    fn held_bytes(&self) -> usize {
        self.capacity() * size_of::<T>()
    }
}

/// As for a `Vec`, whose capacity is the length here.
impl<T: Copy> HeldBytes for Box<[T]> {
    #[inline]
    fn held_bytes(&self) -> usize {
        size_of_val::<[T]>(self)
    }
}

/// A string's bytes where they don't fit inline.
impl HeldBytes for Bytes {
    #[inline]
    fn held_bytes(&self) -> usize {
        self.heap_len()
    }
}

/// The slots' capacity.
impl HeldBytes for ArraySlots {
    #[inline]
    fn held_bytes(&self) -> usize {
        self.capacity() * SLOT_BYTES
    }
}

/// The digits past the inline buffer.
impl HeldBytes for Number {
    #[inline]
    fn held_bytes(&self) -> usize {
        self.heap_bytes()
    }
}

/// The count a field keeps itself, for `#[held(with = kept)]`.
#[inline]
pub(crate) fn kept(count: &usize) -> usize {
    *count
}

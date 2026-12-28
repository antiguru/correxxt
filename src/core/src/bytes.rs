//! A [`Body::Text`](crate::Body::Text)'s bytes, held inline while they are few.

use std::cell::{Cell, UnsafeCell};
use std::fmt;
use std::mem::MaybeUninit;
use std::ops::Deref;
use std::ptr::NonNull;
use std::rc::Rc;

/// How many bytes fit without a heap allocation.
pub const INLINE_BYTES: usize = 54;

/// The shortest left operand whose concatenation shares its storage
/// ([`Bytes::appended`]). A shorter one is copied at each step.
pub const SHARED_MIN: usize = 512;

/// **This is the payload width the capacity above is chosen against**, and it
/// is asserted rather than described because a layout claim defended by a
/// sentence has rotted in this repository before. `Body`'s and `Slot`'s own
/// bounds are the two that matter to the arena; this one says which capacity
/// produced them.
const _: () = assert!(size_of::<Bytes>() <= 56);

/// A byte string, stored inline when it is at most [`INLINE_BYTES`] long.
/// Immutable but for [`Bytes::try_extend_from_slice`], whose doc says when that
/// is allowed. A string that [`Bytes::appended`] built may share its storage
/// with the string it extends; each sees its own bytes alone.
#[derive(Clone)]
pub struct Bytes(Repr);

/// What a debug build writes past `len`, so that a read which should never
/// happen produces something a test can recognise. `0xAB` is not a byte any
/// test source here produces.
#[cfg(debug_assertions)]
const POISON: u8 = 0xAB;

#[derive(Clone)]
enum Repr {
    Inline {
        len: u8,
        buf: [MaybeUninit<u8>; INLINE_BYTES],
    },
    Heap(Long),
}

/// Bytes in an allocation outside the body. Where they are and how many is
/// kept beside what owns them, so that a read does not ask which of the two
/// owners that is.
struct Long {
    start: NonNull<u8>,
    len: usize,
    owner: Owner,
}

/// What keeps a [`Long`]'s bytes.
enum Owner {
    /// The string alone.
    Own {
        bytes: Vec<u8>,
        /// Whether a concatenation built the string and none has extended it
        /// yet: the next to do so is taken for a string that grows step by
        /// step, and another after that for a second string with this start.
        grows: Cell<bool>,
    },
    /// A buffer that longer and shorter strings with the same start may share.
    Shared(Rc<Buffer>),
}

impl Long {
    fn own(bytes: Vec<u8>, grows: bool) -> Long {
        Long {
            start: NonNull::from(bytes.as_slice()).cast(),
            len: bytes.len(),
            owner: Owner::Own {
                bytes,
                grows: Cell::new(grows),
            },
        }
    }

    /// The first `len` bytes of `buffer`, which are written.
    fn shared(buffer: Rc<Buffer>, len: usize) -> Long {
        assert!(
            len <= buffer.used.get(),
            "a string past its buffer's written bytes"
        );
        Long {
            start: NonNull::from(&*buffer.bytes).cast(),
            len,
            owner: Owner::Shared(buffer),
        }
    }

    #[inline(always)]
    fn as_slice(&self) -> &[u8] {
        // SAFETY: `own` and `shared` are the only constructors, and a `Long`
        // is replaced whole wherever its `Vec` changes, so `start` is the
        // first byte of what `owner` keeps, which neither moves nor goes while
        // `owner` is there. A `Vec`'s `len` bytes are initialised. A buffer's
        // are too: `Buffer::push` writes the bytes in front of `used` before
        // it moves `used` past them, and `used` never shrinks. They are not
        // written while the slice lives, or ever again: `push` is the only
        // writer, and it writes from `used` on.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.len) }
    }
}

impl Clone for Long {
    fn clone(&self) -> Long {
        match &self.owner {
            Owner::Own { bytes, .. } => Long::own(bytes.clone(), false),
            Owner::Shared(buffer) => Long::shared(Rc::clone(buffer), self.len),
        }
    }
}

/// Storage that strings with a common start share. Bytes are only ever added
/// behind the ones in use, and never move, so a string that is the first
/// `len` bytes keeps its value while others grow past it.
///
/// A buffer is a quarter longer than the first string on it
/// ([`Bytes::appended`]), and every later one is longer, so no string keeps
/// more than a quarter of its own length alive beside its bytes.
struct Buffer {
    bytes: Box<[UnsafeCell<MaybeUninit<u8>>]>,
    /// How many bytes from the start are written. They are never written
    /// again.
    used: Cell<usize>,
    /// Whether a string that ends where the written bytes end has been copied
    /// to a longer buffer before. Another copy of it is a second string with
    /// the same start, not the next step of a string that grows.
    outgrown: Cell<bool>,
}

impl Buffer {
    /// An empty buffer of `capacity` bytes, or `None` where the allocator has
    /// no room for it.
    fn try_with_capacity(capacity: usize) -> Option<Buffer> {
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(capacity).ok()?;
        bytes.resize_with(capacity, || UnsafeCell::new(MaybeUninit::uninit()));
        Some(Buffer {
            bytes: bytes.into_boxed_slice(),
            used: Cell::new(0),
            outgrown: Cell::new(false),
        })
    }

    /// Whether a string of `len` bytes ends where the written bytes end, with
    /// room for `more` behind it.
    fn takes(&self, len: usize, more: usize) -> bool {
        len == self.used.get() && more <= self.bytes.len() - len
    }

    /// Writes `more` behind the bytes in use.
    fn push(&self, more: &[u8]) {
        let used = self.used.get();
        let room = &self.bytes[used..used + more.len()];
        // SAFETY: `room` is inside the allocation and its cells allow the
        // write. No reference covers these bytes: `Long::as_slice` answers
        // bytes in front of `used` only, and nothing else reads the cells.
        // `more` may lie in this buffer, but then in front of `used` too, so
        // the ranges do not overlap. The type is not `Sync`, so no other
        // thread writes.
        unsafe {
            std::ptr::copy_nonoverlapping(
                more.as_ptr(),
                UnsafeCell::raw_get(room.as_ptr()).cast::<u8>(),
                more.len(),
            );
        }
        self.used.set(used + more.len());
    }
}

impl Bytes {
    /// A copy of `source`, inline when it fits.
    pub fn from_slice(source: &[u8]) -> Bytes {
        if source.len() <= INLINE_BYTES {
            let mut buf = [MaybeUninit::<u8>::uninit(); INLINE_BYTES];
            for (slot, byte) in buf.iter_mut().zip(source) {
                slot.write(*byte);
            }
            // See the type's doc: this exists so the invariant has a test.
            #[cfg(debug_assertions)]
            for slot in &mut buf[source.len()..] {
                slot.write(POISON);
            }
            Bytes(Repr::Inline {
                len: u8::try_from(source.len()).expect("at most INLINE_BYTES"),
                buf,
            })
        } else {
            Bytes(Repr::Heap(Long::own(source.to_vec(), false)))
        }
    }

    /// `left`, then `separator` if there is one, then `right`, inline when the
    /// whole fits: a concatenation's result written straight into its body
    /// rather than joined somewhere else and copied in. `None` where the
    /// allocator has no room for a join too long to be inline.
    pub fn joined(left: &[u8], separator: Option<u8>, right: &[u8]) -> Option<Bytes> {
        let total = left.len() + usize::from(separator.is_some()) + right.len();
        if total > INLINE_BYTES {
            let mut joined = Vec::new();
            joined.try_reserve_exact(total).ok()?;
            joined.extend_from_slice(left);
            joined.extend(separator);
            joined.extend_from_slice(right);
            return Some(Bytes(Repr::Heap(Long::own(joined, true))));
        }
        let mut buf = [MaybeUninit::<u8>::uninit(); INLINE_BYTES];
        for (slot, byte) in buf.iter_mut().zip(left) {
            slot.write(*byte);
        }
        let mut at = left.len();
        if let Some(byte) = separator {
            buf[at].write(byte);
            at += 1;
        }
        for (slot, byte) in buf[at..].iter_mut().zip(right) {
            slot.write(*byte);
        }
        #[cfg(debug_assertions)]
        for slot in &mut buf[total..] {
            slot.write(POISON);
        }
        Some(Bytes(Repr::Inline {
            len: u8::try_from(total).expect("at most INLINE_BYTES"),
            buf,
        }))
    }

    /// These bytes, then `separator` if there is one, then `right`, and how
    /// many bytes of storage that takes beyond what is held already. `None`
    /// where the allocator has no room.
    ///
    /// The new string shares these bytes' storage where they end at its
    /// written end and it has room. Where it has none, or these bytes are
    /// themselves a concatenation's result, the new string gets a buffer with
    /// a quarter of its length behind it. So a string that grows step by step is
    /// not copied at each, and any other is as long as its bytes.
    pub fn appended(&self, separator: Option<u8>, right: &[u8]) -> Option<(Bytes, usize)> {
        let added = right.len().checked_add(usize::from(separator.is_some()))?;
        let total = self.len().checked_add(added)?;
        let grows = match &self.0 {
            Repr::Inline { .. } => false,
            Repr::Heap(long) => match &long.owner {
                Owner::Own { grows, .. } => grows.replace(false),
                Owner::Shared(buffer) => {
                    if buffer.takes(long.len, added) {
                        buffer.push(separator.as_slice());
                        buffer.push(right);
                        let longer = Long::shared(Rc::clone(buffer), total);
                        return Some((Bytes(Repr::Heap(longer)), added));
                    }
                    long.len == buffer.used.get() && !buffer.outgrown.replace(true)
                }
            },
        };
        let capacity = total.saturating_add(total / 4);
        if grows && let Some(buffer) = Buffer::try_with_capacity(capacity) {
            buffer.push(self);
            buffer.push(separator.as_slice());
            buffer.push(right);
            let longer = Long::shared(Rc::new(buffer), total);
            return Some((Bytes(Repr::Heap(longer)), total));
        }
        let joined = Bytes::joined(self, separator, right)?;
        let held = joined.heap_len();
        Some((joined, held))
    }

    /// [`from_slice`](Self::from_slice), for a caller that already owns the bytes.
    pub fn from_vec(source: Vec<u8>) -> Bytes {
        if source.len() <= INLINE_BYTES {
            Bytes::from_slice(&source)
        } else {
            Bytes(Repr::Heap(Long::own(source, false)))
        }
    }

    /// **The only reader of `Repr::Inline`'s buffer**, which is the other half
    /// of what makes the invariant local: every comparison, hash, `Debug` and
    /// deref a caller performs arrives here first.
    #[inline(always)]
    pub fn as_slice(&self) -> &[u8] {
        match &self.0 {
            Repr::Inline { len, buf } => {
                let len = usize::from(*len);
                // Not a redundant bound: it is what says the slice below stays
                // inside the array, stated where the `unsafe` can see it
                // rather than left to `len`'s type.
                debug_assert!(len <= INLINE_BYTES, "an inline length past the buffer");
                // SAFETY: `from_slice` and `joined` are the only constructors
                // of `Repr::Inline`, and each writes exactly `len` bytes before
                // setting `len`, so the first `len` elements of `buf` are
                // initialised. `len` is a `u8` and `INLINE_BYTES` is 54, and
                // the assertion above holds it inside the array on every debug
                // run of the suite. The only other writer is
                // `try_extend_from_slice`, which writes the bytes past `len`
                // before it lengthens `len` over them, and only while the sum
                // stays within `INLINE_BYTES`: `Repr` is private to this file and
                // neither field is written anywhere else.
                unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len) }
            }
            Repr::Heap(long) => long.as_slice(),
        }
    }

    /// How many bytes of a separate allocation go when these bytes are
    /// dropped: none when they are held inline, or while another string shares
    /// their storage.
    #[inline]
    pub fn heap_len(&self) -> usize {
        match &self.0 {
            Repr::Inline { .. } => 0,
            Repr::Heap(long) => match &long.owner {
                Owner::Own { bytes, .. } => bytes.len(),
                Owner::Shared(buffer) if Rc::strong_count(buffer) == 1 => buffer.used.get(),
                Owner::Shared(_) => 0,
            },
        }
    }

    /// The address and the written length of the storage these bytes share
    /// with other strings, where they are of the kind that may.
    pub fn shared_storage(&self) -> Option<(*const (), usize)> {
        match &self.0 {
            Repr::Heap(Long {
                owner: Owner::Shared(buffer),
                ..
            }) => Some((Rc::as_ptr(buffer).cast::<()>(), buffer.used.get())),
            Repr::Inline { .. } | Repr::Heap(_) => None,
        }
    }

    /// Appends `more`, moving the bytes out to a separate allocation once they
    /// no longer fit inline. **For a body nothing else can read yet** -- the
    /// one caller is a concatenation growing the string it has just built,
    /// which no variable, table or other register holds -- since everywhere
    /// else a string is a value and these bytes are its identity. Answers how
    /// many bytes of storage it holds that it did not before, and how many it
    /// has let go, or `None` with the bytes unchanged where the allocator has
    /// no room for the longer string.
    pub fn try_extend_from_slice(&mut self, more: &[u8]) -> Option<(usize, usize)> {
        let total = self.as_slice().len().checked_add(more.len())?;
        match &mut self.0 {
            Repr::Inline { len, buf } if total <= INLINE_BYTES => {
                let at = usize::from(*len);
                for (slot, byte) in buf[at..].iter_mut().zip(more) {
                    slot.write(*byte);
                }
                // The new length is set only after the bytes it covers are
                // written, which is `as_slice`'s invariant.
                *len = u8::try_from(total).expect("at most INLINE_BYTES");
                Some((0, 0))
            }
            Repr::Inline { .. } => {
                let mut grown = Vec::new();
                // Room for appends to come where there is some, and for this
                // one alone where there is not.
                if grown.try_reserve_exact(total.saturating_mul(2)).is_err() {
                    grown.try_reserve_exact(total).ok()?;
                }
                grown.extend_from_slice(self.as_slice());
                grown.extend_from_slice(more);
                self.0 = Repr::Heap(Long::own(grown, true));
                Some((total, 0))
            }
            Repr::Heap(long) => {
                if let Owner::Own { bytes, .. } = &mut long.owner {
                    // Taken out and put back whole, as the bytes may move.
                    let mut bytes = std::mem::take(bytes);
                    let room = bytes.try_reserve(more.len()).is_ok();
                    if room {
                        bytes.extend_from_slice(more);
                    }
                    *long = Long::own(bytes, true);
                    return room.then_some((more.len(), 0));
                }
                let before = self.heap_len();
                let (longer, held) = self.appended(None, more)?;
                let moved = held > more.len();
                *self = longer;
                Some((held, if moved { before } else { 0 }))
            }
        }
    }

    /// A clone, or `None` where the allocator has no room for a copy too
    /// long to be inline. One of shared storage shares it too.
    pub fn try_clone(&self) -> Option<Bytes> {
        if let Repr::Heap(Long {
            owner: Owner::Own { bytes, .. },
            ..
        }) = &self.0
        {
            let mut copy = Vec::new();
            copy.try_reserve_exact(bytes.len()).ok()?;
            copy.extend_from_slice(bytes);
            return Some(Bytes(Repr::Heap(Long::own(copy, false))));
        }
        Some(self.clone())
    }

    /// Whether these bytes are held inline rather than in a separate
    /// allocation.
    pub fn is_inline(&self) -> bool {
        matches!(self.0, Repr::Inline { .. })
    }
}

impl Deref for Bytes {
    type Target = [u8];

    #[inline(always)]
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

/// Shows the live bytes and never the padding behind them: the bytes past
/// `len` are not part of the value, and printing them would make two equal
/// values look different.
impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_slice(), f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Appending answers the bytes a copy of the whole would, on both sides
    /// of the inline capacity and across it.
    #[test]
    fn extending_answers_the_joined_bytes() {
        for first in [0, 1, 20, INLINE_BYTES - 1, INLINE_BYTES, INLINE_BYTES + 3] {
            for more in [0, 1, 7, INLINE_BYTES, 100] {
                let a: Vec<u8> = (0..first)
                    .map(|i| u8::try_from(i % 251).expect("below 251"))
                    .collect();
                let b: Vec<u8> = (0..more)
                    .map(|i| u8::try_from(i % 13).expect("below 13") + 100)
                    .collect();
                let mut grown = Bytes::from_slice(&a);
                grown.try_extend_from_slice(&b).expect("room");
                let joined = [a.as_slice(), b.as_slice()].concat();
                assert_eq!(grown.as_slice(), &joined[..], "{first} + {more}");
                assert_eq!(
                    grown.is_inline(),
                    joined.len() <= INLINE_BYTES,
                    "{first} + {more}"
                );
                assert_eq!(
                    grown.heap_len(),
                    if grown.is_inline() { 0 } else { joined.len() }
                );
            }
        }
    }

    /// A join answers the bytes of the concatenation and takes the arm its
    /// whole length asks for, with and without the separator, on both sides
    /// of the capacity and exactly at it.
    #[test]
    fn joining_answers_the_concatenation_on_the_arm_its_length_asks_for() {
        let lengths = [0, 1, 7, 26, INLINE_BYTES - 1, INLINE_BYTES, 60];
        for left in lengths {
            for right in lengths {
                for separator in [None, Some(b' ')] {
                    let a: Vec<u8> = (0..left)
                        .map(|i| u8::try_from(i % 251).expect("below 251"))
                        .collect();
                    let b: Vec<u8> = (0..right)
                        .map(|i| u8::try_from(i % 13).expect("below 13") + 100)
                        .collect();
                    let expected = [&a[..], separator.as_slice(), &b[..]].concat();
                    let joined = Bytes::joined(&a, separator, &b).expect("room for a short join");
                    let shape = format!("{left} {separator:?} {right}");
                    assert_eq!(joined.as_slice(), &expected[..], "{shape}");
                    assert_eq!(
                        joined.is_inline(),
                        expected.len() <= INLINE_BYTES,
                        "{shape}"
                    );
                    #[cfg(debug_assertions)]
                    if joined.is_inline() {
                        assert!(
                            !joined.as_slice().contains(&POISON),
                            "a read went past len at {shape}"
                        );
                    }
                }
            }
        }
    }

    /// The capacity is a boundary and both sides of it have to answer the
    /// same bytes, including the two lengths that bracket it exactly.
    #[test]
    fn both_arms_answer_the_bytes_they_were_given() {
        for len in 0..=(INLINE_BYTES + 8) {
            let source: Vec<u8> = (0..len)
                .map(|i| u8::try_from(i % 251).expect("below 251"))
                .collect();

            let from_slice = Bytes::from_slice(&source);
            assert_eq!(from_slice.as_slice(), &source[..], "from_slice at {len}");
            assert_eq!(&*from_slice, &source[..], "deref at {len}");
            assert_eq!(from_slice.len(), len, "len at {len}");

            let from_vec = Bytes::from_vec(source.clone());
            assert_eq!(from_vec.as_slice(), &source[..], "from_vec at {len}");

            let cloned = from_slice.clone();
            assert_eq!(cloned.as_slice(), &source[..], "clone at {len}");

            assert_eq!(
                from_slice.is_inline(),
                from_vec.is_inline(),
                "the two constructors disagree about the arm at {len}"
            );
        }
    }

    /// The capacity claim itself: `INLINE_BYTES` is inline and one more is
    /// not, through both constructors.
    #[test]
    fn the_capacity_is_where_the_constant_says_it_is() {
        let fits = vec![b'x'; INLINE_BYTES];
        let one_over = vec![b'x'; INLINE_BYTES + 1];

        assert!(Bytes::from_slice(&fits).is_inline());
        assert!(Bytes::from_vec(fits).is_inline());
        assert!(!Bytes::from_slice(&one_over).is_inline());
        assert!(!Bytes::from_vec(one_over).is_inline());

        assert!(Bytes::from_slice(b"").is_inline(), "the empty string");
    }

    /// The guarantee a fallibly-reserved buffer rests on, asserted on the
    /// allocation's own address because nothing else distinguishes the two:
    /// the bytes come out equal whether the buffer was taken or copied.
    #[test]
    fn a_buffer_past_the_capacity_is_taken_rather_than_copied() {
        let source = vec![b'y'; INLINE_BYTES + 1];
        let address = source.as_ptr();
        let bytes = Bytes::from_vec(source);
        assert_eq!(bytes.as_slice().as_ptr(), address);
    }

    /// A value that crosses the boundary by growth: the caller grows its own
    /// buffer, because a `Bytes` never does, and each length lands on the arm
    /// its length asks for.
    #[test]
    fn a_buffer_grown_across_the_capacity_changes_arm_where_it_should() {
        let mut source = Vec::new();
        for len in 0..=(INLINE_BYTES + 4) {
            let bytes = Bytes::from_slice(&source);
            assert_eq!(bytes.as_slice(), &source[..]);
            assert_eq!(
                bytes.is_inline(),
                len <= INLINE_BYTES,
                "wrong arm at length {len}"
            );
            source.push(b'a');
        }
    }

    /// **What [`POISON`] is for, and it is not extra mutation coverage.**
    /// Three mutations were applied and all three redden this file:
    /// `as_slice` answering `INLINE_BYTES` bytes, `as_slice` answering
    /// `len + 1`, and `from_slice` writing one byte too few. Every one of them
    /// is caught by the value assertions that were already here, so this test
    /// finds nothing they do not.
    #[cfg(debug_assertions)]
    #[test]
    fn the_bytes_past_len_are_never_part_of_the_value() {
        for len in 0..=INLINE_BYTES {
            let source: Vec<u8> = (0..len)
                .map(|i| u8::try_from(i % 97).expect("below 97"))
                .collect();
            assert!(
                !source.contains(&POISON),
                "the source itself carries the poison byte at {len}"
            );
            let bytes = Bytes::from_slice(&source);
            assert!(bytes.is_inline(), "not the arm under test at {len}");
            assert_eq!(bytes.as_slice(), &source[..], "bytes at {len}");
            assert!(
                !bytes.as_slice().contains(&POISON),
                "a read went past len at {len}: {:?}",
                bytes.as_slice()
            );
        }
    }

    /// Two constructors reaching the inline arm answer the same value, and
    /// the tails they leave behind are not allowed to make them differ.
    #[test]
    fn the_two_constructors_agree_whatever_is_behind_the_live_bytes() {
        for len in 0..=INLINE_BYTES {
            let source: Vec<u8> = (0..len)
                .map(|i| u8::try_from(i % 251).expect("below 251"))
                .collect();
            let a = Bytes::from_slice(&source);
            let b = Bytes::from_vec(source.clone());
            assert_eq!(a.as_slice(), b.as_slice(), "value at {len}");
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "Debug at {len}");
        }
    }

    fn pattern(len: usize, salt: usize) -> Vec<u8> {
        (0..len)
            .map(|i| u8::try_from((i * 7 + salt) % 251).expect("below 251"))
            .collect()
    }

    fn capacity(bytes: &Bytes) -> usize {
        match &bytes.0 {
            Repr::Heap(Long {
                owner: Owner::Shared(buffer),
                ..
            }) => buffer.bytes.len(),
            Repr::Inline { .. } | Repr::Heap(_) => 0,
        }
    }

    /// A string that grows step by step moves only when its buffer is full,
    /// and every string on the way keeps its own bytes.
    #[test]
    fn a_string_that_grows_shares_its_storage_with_what_it_was() {
        let mut expected = pattern(SHARED_MIN, 0);
        let mut steps = vec![Bytes::from_slice(&expected)];
        let mut moves = 0;
        for step in 0..if cfg!(miri) { 120 } else { 1000 } {
            let last = steps.last().expect("a first string");
            let piece = pattern(10, step);
            let (next, held) = last.appended(None, &piece).expect("room");
            expected.extend_from_slice(&piece);
            assert_eq!(next.as_slice(), &expected[..]);
            if held == piece.len() {
                assert_eq!(next.as_slice().as_ptr(), last.as_slice().as_ptr());
            } else {
                assert_eq!(held, expected.len(), "a new buffer holds the whole");
                moves += 1;
            }
            steps.push(next);
        }
        assert!(
            moves <= 15,
            "{moves} copies of a string that grew twentyfold"
        );
        for (step, bytes) in steps.iter().enumerate() {
            assert_eq!(bytes.as_slice(), &expected[..SHARED_MIN + 10 * step]);
        }
    }

    /// Two strings that extend the same one differ in the bytes behind it, in
    /// whichever order they are made, and only the first of them gets room
    /// for more.
    #[test]
    fn two_strings_from_one_start_do_not_see_each_other() {
        let start = Bytes::from_slice(&pattern(SHARED_MIN, 1));
        for _ in 0..2 {
            let (exact, held) = start.appended(None, b"-stem").expect("room");
            assert_eq!(held, exact.len());
            assert_eq!(capacity(&exact), 0, "a first step has a storage of its own");
        }
        let (stem, _) = start.appended(None, b"-stem").expect("room");
        let (roomy, held) = stem.appended(None, b"-one").expect("room");
        assert_eq!(held, roomy.len());
        assert_eq!(capacity(&roomy), roomy.len() + roomy.len() / 4);
        let (exact, held) = stem.appended(None, b"-two").expect("room");
        assert_eq!(held, exact.len());
        assert_eq!(capacity(&exact), 0);
        let (left, held) = roomy.appended(Some(b' '), b"left").expect("room");
        assert_eq!(held, 5, "the room behind the string is taken");
        let (right, held) = roomy.appended(Some(b' '), b"right").expect("room");
        assert_eq!(held, right.len(), "bytes behind the string are not its own");
        assert_eq!(capacity(&right), 0);
        assert!(roomy.ends_with(b"-stem-one"));
        assert!(exact.ends_with(b"-stem-two"));
        assert!(left.ends_with(b"-stem-one left"));
        assert!(right.ends_with(b"-stem-one right"));
    }

    /// The bytes appended may be the string's own.
    #[test]
    fn a_string_is_appended_to_itself() {
        let (text, _) = Bytes::from_slice(&pattern(SHARED_MIN, 2))
            .appended(None, b"x")
            .expect("room");
        let (text, _) = text.appended(None, b"y").expect("room");
        let part = text[..SHARED_MIN / 8].to_vec();
        let (longer, held) = text
            .appended(None, &text[..SHARED_MIN / 8])
            .expect("room behind it");
        assert_eq!(held, part.len(), "the case under test shares its storage");
        assert_eq!(longer.as_slice(), [&text[..], &part[..]].concat());
        let (doubled, _) = longer.appended(None, &longer).expect("room");
        assert_eq!(doubled.as_slice(), longer.repeat(2));
    }

    /// Strings made, extended, copied and dropped in a mixed order against a
    /// model that copies each: the bytes, the storage charged for them, and
    /// the bound on what a string keeps alive.
    #[test]
    fn shared_storage_answers_what_copies_would() {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % u64::try_from(below).expect("small")).expect("small")
        };
        let mut live: Vec<(Bytes, Vec<u8>)> = Vec::new();
        let mut held = 0;
        let rounds = if cfg!(miri) { 150 } else { 20_000 };
        for round in 0..rounds {
            if live.len() < 4 {
                let bytes = pattern(random(2 * SHARED_MIN), round);
                let made = Bytes::from_slice(&bytes);
                held += made.heap_len();
                live.push((made, bytes));
            }
            let at = random(live.len());
            let piece = pattern(random(60), round);
            match random(8) {
                0..=2 => {
                    let separator = (random(3) == 0).then_some(b' ');
                    let (longer, more) = live[at].0.appended(separator, &piece).expect("room");
                    let whole = [&live[at].1[..], separator.as_slice(), &piece[..]].concat();
                    held += more;
                    live.push((longer, whole));
                }
                3 | 4 => {
                    let (more, less) = live[at].0.try_extend_from_slice(&piece).expect("room");
                    held = held + more - less;
                    live[at].1.extend_from_slice(&piece);
                }
                5 => {
                    let copy = live[at].0.try_clone().expect("room");
                    if copy.shared_storage().is_none() {
                        held += copy.heap_len();
                    }
                    let bytes = live[at].1.clone();
                    live.push((copy, bytes));
                }
                _ => {
                    let (dropped, _) = live.swap_remove(at);
                    held -= dropped.heap_len();
                }
            }
            while live.len() > 24 {
                let (dropped, _) = live.swap_remove(random(live.len()));
                held -= dropped.heap_len();
            }
            let mut shared = std::collections::BTreeMap::new();
            let mut own = 0;
            for (bytes, expected) in &live {
                assert_eq!(bytes.as_slice(), &expected[..], "round {round}");
                assert!(
                    bytes.len() + bytes.len() / 4 >= capacity(bytes),
                    "a string of {} keeps {}",
                    bytes.len(),
                    capacity(bytes)
                );
                match bytes.shared_storage() {
                    Some((at, len)) => {
                        shared.insert(at, len);
                    }
                    None => own += bytes.heap_len(),
                }
            }
            assert_eq!(held, own + shared.values().sum::<usize>(), "round {round}");
        }
    }

    #[test]
    fn debug_shows_the_live_bytes_and_not_the_padding() {
        assert_eq!(format!("{:?}", Bytes::from_slice(b"ab")), "[97, 98]");
        assert_eq!(format!("{:?}", Bytes::from_slice(b"")), "[]");
    }
}

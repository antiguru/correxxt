//! A reference to a Rexx object.

use std::marker::PhantomData;

use correxxt_cast::{CastFrom, u8_truncate_u64, u32_truncate_u64, u64_from_u8, u64_from_u32};

const TAG_BITS: u32 = 2;
const TAG_MASK: u64 = 0b11;
const TAG_HEAP: u64 = 0b00;
const TAG_INT: u64 = 0b01;
const TAG_NIL: u64 = 0b10;
/// Short byte strings, stored in the handle itself.
const TAG_TEXT: u64 = 0b11;

/// How many bytes fit in a handle.
pub const INLINE_TEXT: usize = 7;

const TEXT_LEN_SHIFT: u32 = TAG_BITS;
const TEXT_LEN_MASK: u64 = 0b111;
/// Bytes start at a byte boundary so that decoding is one shift and one
/// `to_le_bytes`, rather than a shift per byte. The three bits between the
/// length and the first byte are unused and always zero.
const TEXT_DATA_SHIFT: u32 = 8;

const SLOT_SHIFT: u32 = TAG_BITS;
const SLOT_BITS: u32 = 32;
const SLOT_MASK: u64 = (1 << SLOT_BITS) - 1;
const GEN_SHIFT: u32 = SLOT_SHIFT + SLOT_BITS;
const GEN_BITS: u32 = 30;

/// The highest generation a slot can reach. A slot that would exceed this is
/// retired rather than reused, so a stale handle can never alias a live one.
pub const GENERATION_MAX: u32 = (1 << GEN_BITS) - 1;

/// Inclusive bounds of the inline integer range.
pub const SMALL_INT_MAX: i64 = (1 << 61) - 1;
pub const SMALL_INT_MIN: i64 = -(1 << 61);

/// Not [`Send`] or [`Sync`]: a handle is meaningless off the island that
/// allocated its slot, and only `correxxt`'s `Islanded` carries one to
/// another OS thread (design section 2.5).
///
/// ```compile_fail
/// fn require_send<T: Send>(_: T) {}
/// require_send(correxxt_core::ObjRef::NIL);
/// ```
///
/// ```compile_fail
/// fn require_sync<T: Sync>(_: T) {}
/// require_sync(correxxt_core::ObjRef::NIL);
/// ```
///
/// A type that actually is `Send` and `Sync` passes the same two checks, so
/// the failures above are `ObjRef`'s doing and not some unrelated mismatch:
///
/// ```
/// fn require_send<T: Send>(_: T) {}
/// fn require_sync<T: Sync>(_: T) {}
/// require_send(0u64);
/// require_sync(0u64);
/// ```
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
/// `repr(transparent)`, so a register holding one is the `u64` itself, which
/// is what code generated for a frame reads and writes.
#[repr(transparent)]
pub struct ObjRef(u64, PhantomData<Threadbound>);

#[cfg(not(sendable_refs))]
type Threadbound = *const ();
/// For the check of `correxxt`'s `template` module, which nothing runs.
#[cfg(sendable_refs)]
type Threadbound = ();

/// A byte string held in the handle, with no heap object behind it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct InlineText {
    len: u8,
    buf: [u8; INLINE_TEXT],
}

impl std::ops::Deref for InlineText {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.buf[..usize::from(self.len)]
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Decoded {
    Heap {
        slot: u32,
        generation: u32,
    },
    SmallInt(i64),
    /// Bytes carried in the handle. See [`InlineText`].
    Text(InlineText),
    Nil,
}

/// A handle-sized text value that names no heap object. The private bits
/// are produced by `ObjRef::inline_text`, so this is safe to share between
/// interpreters and convert back without checking for an instance-local slot.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[repr(transparent)]
pub struct CarriedText(u64);

impl CarriedText {
    pub fn new(bytes: &[u8]) -> Option<Self> {
        ObjRef::inline_text(bytes).map(|value| Self(value.bits()))
    }

    #[inline(always)]
    pub const fn bits(self) -> u64 {
        self.0
    }

    #[inline(always)]
    pub const fn object(self) -> ObjRef {
        ObjRef(self.0, PhantomData)
    }
}

impl ObjRef {
    pub const NIL: ObjRef = ObjRef(TAG_NIL, PhantomData);

    /// A handle equal to no handle a program can hold, for a list of handles
    /// that needs a marker: nil's tag with a payload. The field is private to
    /// this module, and each constructor here sets its own tag, nil's alone
    /// with no payload; the code generated for a frame builds handles only as
    /// small integers, nil and the two logicals, and otherwise copies handles
    /// it was given. Never handed to a program, so it is never decoded.
    pub(crate) const MARKER: ObjRef = ObjRef(TAG_NIL | (1 << TAG_BITS), PhantomData);

    /// The handle's own bits, for a caller that has to *index* by identity
    /// rather than compare two handles.
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// The heap reference `bits` are, if they carry the heap tag: what an
    /// extension's handle names once the table that minted it is gone. The
    /// slot may be free or reused; the heap's own lookup decides.
    pub fn heap_bits(bits: u64) -> Option<Self> {
        (bits & TAG_MASK == TAG_HEAP).then_some(ObjRef(bits, PhantomData))
    }

    /// The value `bits` carries, if they are exactly the bits of an integer,
    /// a short string or `.nil` held in the handle itself; `None` for a heap
    /// reference and for bits no constructor produces. Such a value names no
    /// heap object, so it is the same value wherever the bits come from.
    pub fn carried(bits: u64) -> Option<Self> {
        let candidate = ObjRef(bits, PhantomData);
        let canonical = match candidate.decode() {
            Decoded::Heap { .. } => return None,
            Decoded::SmallInt(value) => ObjRef::small_int(value)?,
            Decoded::Text(text) => ObjRef::inline_text(&text)?,
            Decoded::Nil => ObjRef::NIL,
        };
        (canonical == candidate).then_some(candidate)
    }

    pub const fn heap(slot: u32, generation: u32) -> Self {
        debug_assert!(generation <= GENERATION_MAX);
        ObjRef(
            (u64_from_u32(generation) << GEN_SHIFT) | (u64_from_u32(slot) << SLOT_SHIFT) | TAG_HEAP,
            PhantomData,
        )
    }

    pub const fn small_int(value: i64) -> Option<Self> {
        if value > SMALL_INT_MAX || value < SMALL_INT_MIN {
            return None;
        }
        Some(ObjRef(
            ((value.cast_unsigned() << TAG_BITS) & !TAG_MASK) | TAG_INT,
            PhantomData,
        ))
    }

    /// A handle carrying `bytes` itself, or `None` if there are too many.
    #[inline]
    pub fn inline_text(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > INLINE_TEXT {
            return None;
        }
        let data = pack_short(bytes);
        Some(ObjRef(
            (data << TEXT_DATA_SHIFT) | (u64::cast_from(bytes.len()) << TEXT_LEN_SHIFT) | TAG_TEXT,
            PhantomData,
        ))
    }

    /// The inline-text handle for a single byte, as a constant.
    pub const fn inline_byte(byte: u8) -> Self {
        ObjRef(
            (u64_from_u8(byte) << TEXT_DATA_SHIFT) | (1 << TEXT_LEN_SHIFT) | TAG_TEXT,
            PhantomData,
        )
    }

    /// **`always` rather than a hint**, and the difference was measured
    /// rather than assumed. Under this workspace's `lto = "fat"` and
    /// `codegen-units = 1`, a plain `#[inline]` left the out-of-line symbol
    /// in the binary and moved `instructions:u` on every benchmark program
    /// by 0.000%; the callers this matters in are large enough that LLVM's
    /// cost model declines them. With `always`, `bench/programs/emptyloop.
    /// rex` is -3.23% and `varlookup.rex` -1.43%, and `.text` does not grow.
    #[inline(always)]
    pub const fn decode(self) -> Decoded {
        match self.0 & TAG_MASK {
            TAG_HEAP => Decoded::Heap {
                slot: u32_truncate_u64((self.0 >> SLOT_SHIFT) & SLOT_MASK),
                generation: u32_truncate_u64(self.0 >> GEN_SHIFT),
            },
            TAG_INT => Decoded::SmallInt(self.0.cast_signed() >> TAG_BITS),
            TAG_TEXT => {
                let len = u8_truncate_u64((self.0 >> TEXT_LEN_SHIFT) & TEXT_LEN_MASK);
                let full = (self.0 >> TEXT_DATA_SHIFT).to_le_bytes();
                Decoded::Text(InlineText {
                    len,
                    buf: [
                        full[0], full[1], full[2], full[3], full[4], full[5], full[6],
                    ],
                })
            }
            _ => Decoded::Nil,
        }
    }
}

/// `bytes`, at most eight of them, as a little-endian `u64` with the bytes
/// past the end zero.
///
/// Two loads that may overlap, of the widest power of two the length holds,
/// rather than a copy per byte or a `memcpy` call: a short slice is what
/// every handle-sized string is built from.
#[inline(always)]
fn pack_short(bytes: &[u8]) -> u64 {
    let len = bytes.len();
    debug_assert!(len <= 8);
    if len >= 4 {
        let low = u64::from(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        let at = len - 4;
        let high = u64::from(u32::from_le_bytes([
            bytes[at],
            bytes[at + 1],
            bytes[at + 2],
            bytes[at + 3],
        ]));
        low | (high << (8 * at))
    } else if len >= 2 {
        let low = u64::from(u16::from_le_bytes([bytes[0], bytes[1]]));
        let at = len - 2;
        let high = u64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
        low | (high << (8 * at))
    } else if len == 1 {
        u64::from(bytes[0])
    } else {
        0
    }
}

#[cfg(test)]
mod inline_byte_tests {
    use super::*;

    /// The `const` route and the slice route must agree, or every caller that
    /// compares against a constant logical silently stops matching.
    #[test]
    fn a_single_byte_inlines_the_same_way_either_route() {
        for byte in 0u8..=255 {
            assert_eq!(
                Some(ObjRef::inline_byte(byte)),
                ObjRef::inline_text(&[byte]),
                "byte {byte} disagrees between the const and the slice route"
            );
        }
    }

    /// Every length a handle holds packs to the bytes in order with zeros
    /// past the end, which is what decoding reads back.
    #[test]
    fn short_slices_pack_byte_for_byte() {
        let source = [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        for len in 0..=8 {
            let mut expected = [0u8; 8];
            expected[..len].copy_from_slice(&source[..len]);
            assert_eq!(
                pack_short(&source[..len]),
                u64::from_le_bytes(expected),
                "length {len}"
            );
        }
        for len in 0..=INLINE_TEXT {
            let handle = ObjRef::inline_text(&source[..len]).expect("a handle-sized slice");
            let Decoded::Text(text) = handle.decode() else {
                panic!("an inline text handle decoded as something else");
            };
            assert_eq!(&*text, &source[..len]);
        }
    }
}

#[cfg(test)]
mod marker_tests {
    use super::*;

    /// The marker is nil's tag with a payload, which makes it unequal to nil,
    /// the one handle with that tag a program can hold.
    #[test]
    fn the_marker_is_not_nil() {
        assert_ne!(ObjRef::MARKER, ObjRef::NIL);
        assert_eq!(ObjRef::MARKER.bits() & TAG_MASK, TAG_NIL);
    }
}

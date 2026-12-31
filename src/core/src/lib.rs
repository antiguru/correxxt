//! The Rexx object model: handles, the arena heap, tracing, and behaviours.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

// The derive names this crate by its name, here as in the crates above.
extern crate self as correxxt_core;

mod behaviour;
mod body;
// **An `unsafe` exception.** The workspace lint is `deny` rather than `forbid` so that this
// line can exist at all -- the root `Cargo.toml` has why.
// `bytes.rs`'s own `Bytes` doc states the invariant, names the only writer and
// the only reader, and gives the measurement that bought it;
// `tests/unsafe_sites.rs` is what stops a second site appearing quietly.
#[allow(unsafe_code)]
mod bytes;
mod frame;
mod handle;
mod hash_seed;
mod hash_table;
mod heap;
mod held;
#[cfg(any(test, not(target_pointer_width = "64")))]
mod name_hash;
mod roots;
mod slots;
mod tails;

pub use correxxt_held::HeldBytes;

pub use behaviour::BehaviourTable;
pub use body::{
    AlignedBytes, BehaviourHandle, BehaviourId, Body, BufferBytes, BufferState, ExtensionFields,
    ExtensionState, LineOuts, Lookahead, MethodId, NativeObject, NativeState, NotNumeric, Object,
    ObjectMethod, ObjectMethods, OpenFile, OpenMode, PackageFields, PackageState, PoolEntry,
    PoolHint, SLOT_BYTES, STREAM_BUFFER, ScopePools, SomePackageFields, StandardStream,
    StreamState, StreamStatus, UNCOUNTED_RENDERING, VarRef, VarRefHome, WriteStop,
    pointer_to_string,
};
pub use bytes::{Bytes, INLINE_BYTES};
pub use frame::{FrameArena, FrameBlock, ParkedFrame, RegFrame};
pub use handle::{
    CarriedText, Decoded, GENERATION_MAX, INLINE_TEXT, InlineText, ObjRef, SMALL_INT_MAX,
    SMALL_INT_MIN,
};
pub use hash_seed::{HashSeed, KeyedHasher};
pub use hash_table::{HashEntry, HashTable, NO_ENTRY, SLOT_DELETED, SLOT_EMPTY};
#[cfg(feature = "sharing")]
pub use heap::SharingCount;
pub use heap::{CollectStats, Heap};
pub use held::HeldBytes;
pub use roots::{
    ActivityRoots, FrameAliases, FrameId, IdleRoots, Parked, RootSet, SlotFrame, SlotRef, VarSlot,
};
pub use slots::ArraySlots;
pub use tails::Tails;

/// The hasher behind [`NameMap`].
#[cfg(target_pointer_width = "64")]
pub type NameHasher = rustc_hash::FxBuildHasher;

/// The hasher behind [`NameMap`]: the 64-bit target's, so that a map of names
/// iterates in the same order on every target.
#[cfg(not(target_pointer_width = "64"))]
pub type NameHasher = name_hash::WideFxBuildHasher;

/// A map keyed by a name out of the program text.
pub type NameMap<K, V> = std::collections::HashMap<K, V, NameHasher>;

/// A map keyed by a name a program makes at run time, by `INTERPRET`, `VALUE`
/// or an `EXPOSE` of a compound variable, which hashes with the interpreter's
/// seed.
pub type KeyedNameMap<K, V> = std::collections::HashMap<K, V, KeyedHasher>;

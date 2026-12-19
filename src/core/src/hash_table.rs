//! The storage of a hash collection's store: [`HashTable`], the body of the
//! one object a `Table`, `Set`, `Bag`, `Relation` or `Directory` keeps its
//! entries in. The interpreter's hash module owns how a store is filled and
//! searched; this is the layout it works on, which the heap traces and
//! measures.

use crate::ObjRef;

/// A link that names no entry: the end of a chain, or a chain's oldest entry
/// that is also its newest.
pub const NO_ENTRY: u32 = u32::MAX;

/// A slot no chain has been filed in since the slots were built.
pub const SLOT_EMPTY: u32 = 0;

/// A slot whose chain lost its last entry.
pub const SLOT_DELETED: u32 = u32::MAX;

/// One entry position of a [`HashTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HashEntry {
    /// The entry's index, `None` for a position that holds no entry: one not
    /// used yet, or the hole a removal left.
    pub index: Option<ObjRef>,
    /// The entry's item. Read only where `index` is held.
    pub item: Option<ObjRef>,
    /// The entry's cached hash code, which a rebuild files it under again
    /// without sending anything. Read only where `index` is held.
    pub code: u64,
    /// The next entry of the entry's chain, [`NO_ENTRY`] for its newest.
    pub next: u32,
    /// At a chain's oldest entry, the chain's newest, or [`NO_ENTRY`] when
    /// that is the oldest itself; [`NO_ENTRY`] elsewhere.
    pub tail: u32,
}

impl HashEntry {
    /// A position holding no entry.
    pub const HOLE: HashEntry = HashEntry {
        index: None,
        item: None,
        code: 0,
        next: NO_ENTRY,
        tail: NO_ENTRY,
    };
}

/// A compact hash table: the entries in the order they were added, holes
/// included, and an open-addressed slot index that names the oldest entry
/// of each chain. Its capacities are fixed when it is built; a store that
/// outgrows them is rebuilt into a new table.
#[derive(Clone, Debug)]
pub struct HashTable {
    /// Every entry position, the first `used` of them taken.
    pub entries: Box<[HashEntry]>,
    /// [`SLOT_EMPTY`], [`SLOT_DELETED`], or the position of a chain's oldest
    /// entry plus one. A power of two long.
    pub slots: Box<[u32]>,
    /// Entry positions taken, holes included: where the next entry goes.
    pub used: usize,
    /// Entries held.
    pub live: usize,
}

impl HashTable {
    /// The bytes the table's two allocations hold.
    pub fn held_bytes(&self) -> usize {
        size_of_val::<[HashEntry]>(&self.entries) + size_of_val::<[u32]>(&self.slots)
    }

    /// Appends every object the table reaches: each held entry's index and
    /// item.
    pub fn trace(&self, out: &mut Vec<ObjRef>) {
        for entry in &self.entries[..self.used.min(self.entries.len())] {
            out.extend(entry.index);
            out.extend(entry.item);
        }
    }
}

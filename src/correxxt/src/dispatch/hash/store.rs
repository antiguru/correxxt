//! The hash store's layout, and the primitives that read and write it.
//!
//! A store is a compact table, the body of one object the receiver's pool
//! binds ([`HashTable`]). Its entries sit in one dense array in the order
//! they were added, and a sparse slot index, open-addressed, maps a hash to
//! the entries filed under it. A new entry goes at the end of the entries; a
//! removed one leaves a hole there. When the entries fill or holes dominate
//! them, the store is rebuilt into a fresh table that keeps the live entries
//! in their order and re-slots them from each entry's cached hash, so a
//! rebuild sends nothing. Iteration walks the entries, which is what makes
//! every enumeration answer insertion order.
//!
//! **The live entries of one code are one chain**, filed at one slot: the
//! slot names the oldest of them, each links to the next, oldest first, and
//! the oldest also names the newest, so an append joins its chain without
//! walking it. Duplicates of one index share a code, so however many a
//! `Relation` or `Bag` holds, a lookup reaches the oldest at the chain's head
//! and an append or a removal of the oldest passes over no other. Distinct
//! indexes whose hashes fold alike share a chain too, and a lookup compares
//! them by `==` in the chain's order. A slot whose chain has lost its last
//! entry is marked deleted.
//!
//! **Within one table, a position holds at most one entry in its life**:
//! entries are only appended, a hole is never filled again, and every
//! operation that would start over at position zero (a rebuild, `EMPTY`)
//! installs a fresh table. A caller that kept a position across a send can
//! therefore trust it while the table is the same and the position is live.

use correxxt_cast::{CastFrom, CastTruncate};
use correxxt_core::{
    HashEntry, HashTable, NO_ENTRY, PoolEntry, SLOT_DELETED, SLOT_EMPTY, SMALL_INT_MAX,
};

use super::*;

/// The pool entry each store is, bound in the receiver's own pool under the
/// `MapCollection` class as scope: the [`HashTable`] object, or, before the
/// contents' store is built, the capacity [`keep_capacity`] left for it.
pub(super) const HASH_STORE: &[u8] = b"HASHSTORE";

/// The pool entry one store occupies.
#[derive(Clone, Copy, Eq)]
pub(super) struct Half {
    pub(super) name: &'static [u8],
    /// Whether this is [`METHODS`] rather than [`CONTENTS`].
    methods: bool,
}

impl PartialEq for Half {
    /// Whether both are the same half. Every half is one of the constants
    /// below, so their flags tell them apart without comparing names.
    #[inline]
    fn eq(&self, other: &Half) -> bool {
        self.methods == other.methods
    }
}

/// The store every mapped collection has.
pub(super) const CONTENTS: Half = Half {
    name: HASH_STORE,
    methods: false,
};

pub(super) const METHOD_STORE: &[u8] = b"METHODSTORE";

/// The method table, which only a `Directory` ever installs.
pub(super) const METHODS: Half = Half {
    name: METHOD_STORE,
    methods: true,
};

/// The one method `setMethod` keeps out of the method table, because `UNKNOWN`
/// is not an entry -- it is what answers when there is none. Measured: with it
/// set, `items` is still 1 for a directory holding one ordinary entry and
/// `allIndexes` does not name it.
pub(super) const UNKNOWN_METHOD: &[u8] = b"METHODUNKNOWN";

/// The fewest slots a store has.
const MINIMUM_SLOTS: usize = 8;

/// The most slots a store is sized at. A position plus one, which a slot
/// holds, stays below [`SLOT_DELETED`].
const MAXIMUM_SLOTS: usize = 1 << 31;

/// The smallest used span worth rebuilding on removal.
const MINIMUM_COMPACT_SPAN: usize = 128;

/// A position of a table, as a link or a slot holds it. Positions are below
/// [`MAXIMUM_SLOTS`].
fn link(position: usize) -> u32 {
    u32::try_from(position).expect("below MAXIMUM_SLOTS")
}

/// A link [`link`] made, back as a position, `None` for [`NO_ENTRY`].
fn linked(value: u32) -> Option<usize> {
    (value != NO_ENTRY).then(|| usize::cast_from(value))
}

/// The entry capacity of a store of `slots` slots: two thirds, so that the
/// slots, which hold at most one mark per used entry position, never fill
/// and every probe ends at an empty one. Taken a third at a time, so that
/// [`MAXIMUM_SLOTS`] does not overflow a 32-bit `usize` on its way there.
fn capacity_of(slots: usize) -> usize {
    slots / 3 * 2 + slots % 3 * 2 / 3
}

/// The slot count of a store sized to hold `entries` entries.
fn slots_for(entries: usize) -> usize {
    let mut slots = MINIMUM_SLOTS;
    while capacity_of(slots) < entries && slots < MAXIMUM_SLOTS {
        slots *= 2;
    }
    slots
}

/// The capacity a store is built at when nothing asks for more, which
/// [`slots_for`] gives the fewest slots.
pub(super) const MINIMUM_ENTRIES: usize = 0;

/// The most entries a store of [`MINIMUM_SLOTS`] slots holds: a store asked
/// for no more than this is the default one.
pub(super) const DEFAULT_CAPACITY: usize = MINIMUM_SLOTS * 2 / 3;

/// The capacity a rebuild gives a store holding `live` entries in `used`
/// positions: room for as many appends again before the next rebuild, or,
/// when more of the positions are holes than entries, for three times as
/// many. The capacity is a multiple of `live` that only `used` chooses, so
/// the number of removals a store has seen does not grow it: a store that
/// churns through few live entries stays small however many it has removed.
fn regrown(live: usize, used: usize) -> usize {
    // A store whose removals keep pace with its appends would otherwise be
    // rebuilt after as many appends as it has entries, and a rebuild costs
    // far more than an append: the larger room spreads it over more appends.
    if used.saturating_sub(live) > live {
        live.saturating_mul(4)
    } else {
        live.saturating_mul(2)
    }
}

/// The form a hash takes in an entry's cache and in the probe sequence:
/// mixed, so that the low bits that pick the first slot depend on every bit
/// of the hash, and cut to what a SmallInt holds. Equal hashes give equal
/// codes, which is all a comparison of codes relies on.
pub(super) fn code_of(hash: u64) -> u64 {
    let mixed = hash.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    (mixed ^ (mixed >> 29)) & SMALL_INT_MAX.unsigned_abs()
}

/// The slots a code probes, in order: a perturbed sequence over a power of
/// two slots, which takes every bit of the code into account and, once the
/// perturbation has shifted out, visits every slot.
#[derive(Clone, Copy)]
pub(super) struct Sequence {
    mask: usize,
    at: usize,
    perturb: u64,
}

impl Sequence {
    pub(super) fn new(code: u64, slots: usize) -> Sequence {
        let mask = slots - 1;
        Sequence {
            mask,
            at: usize::cast_truncate(code) & mask,
            perturb: code,
        }
    }

    /// The slot this step of the sequence reads.
    pub(super) fn at(&self) -> usize {
        self.at
    }

    pub(super) fn advance(&mut self) {
        self.perturb >>= 5;
        self.at = self
            .at
            .wrapping_mul(5)
            .wrapping_add(1)
            .wrapping_add(usize::cast_truncate(self.perturb))
            & self.mask;
    }
}

/// What one slot holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mark {
    Empty,
    Deleted,
    Entry(usize),
}

/// The mark the slots hold at `slot`. A slot past the end reads as empty.
pub(super) fn mark_in(slots: &[u32], slot: usize) -> Mark {
    match slots.get(slot).copied() {
        None | Some(SLOT_EMPTY) => Mark::Empty,
        Some(SLOT_DELETED) => Mark::Deleted,
        Some(value) => Mark::Entry(usize::cast_from(value) - 1),
    }
}

/// A table's entries and their chains, read in their layout.
pub(super) trait Chains {
    /// The code cached for the entry at a position, `None` for a hole.
    fn code(&self, position: usize) -> Option<u64>;
    /// The entry after the one at `position` in its chain, `None` for the
    /// newest.
    fn next(&self, position: usize) -> Option<usize>;
    /// The newest entry of the chain whose oldest is at `head`.
    fn tail(&self, head: usize) -> usize;
    /// The index held at a position, `None` for a hole.
    fn index(&self, position: usize) -> Option<ObjRef>;
    /// The item held at a position, `None` for a hole.
    fn item(&self, position: usize) -> Option<ObjRef>;
    /// The positions of the chain whose oldest entry is at `head`, oldest
    /// first.
    fn chain(&self, head: usize) -> impl Iterator<Item = usize> + '_;
    /// Where the chain of `code` is: its slot and the position of its oldest
    /// entry. When the table holds no entry of that code, `Err` with the slot
    /// a new chain takes: the first deleted one the probe passed, or the
    /// empty one it ended at.
    fn chain_of(&self, code: u64) -> Result<(usize, usize), usize>;
}

impl Chains for HashTable {
    #[inline]
    fn code(&self, position: usize) -> Option<u64> {
        let entry = self.entries.get(position)?;
        entry.index.map(|_| entry.code)
    }

    #[inline]
    fn next(&self, position: usize) -> Option<usize> {
        linked(self.entries.get(position)?.next)
    }

    #[inline]
    fn tail(&self, head: usize) -> usize {
        self.entries
            .get(head)
            .and_then(|entry| linked(entry.tail))
            .unwrap_or(head)
    }

    #[inline]
    fn index(&self, position: usize) -> Option<ObjRef> {
        self.entries.get(position)?.index
    }

    #[inline]
    fn item(&self, position: usize) -> Option<ObjRef> {
        self.entries.get(position)?.item
    }

    fn chain(&self, head: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(head), move |&position| self.next(position))
    }

    #[inline]
    fn chain_of(&self, code: u64) -> Result<(usize, usize), usize> {
        let mut sequence = Sequence::new(code, self.slots.len());
        let mut free = None;
        loop {
            match mark_in(&self.slots, sequence.at()) {
                Mark::Empty => return Err(free.unwrap_or(sequence.at())),
                Mark::Deleted => {
                    free.get_or_insert(sequence.at());
                }
                Mark::Entry(head) => {
                    if self.code(head) == Some(code) {
                        return Ok((sequence.at(), head));
                    }
                }
            }
            sequence.advance();
        }
    }
}

/// Where a probe found the chain of a code: the slot that files it, or, when
/// there was none, the slot a new chain takes.
#[derive(Clone, Copy)]
pub(super) struct Place(usize);

impl Place {
    #[inline]
    pub(super) fn of(chain: Result<(usize, usize), usize>) -> Place {
        let (Ok((slot, _)) | Err(slot)) = chain;
        Place(slot)
    }

    #[inline]
    fn slot(self) -> usize {
        self.0
    }
}

/// A hash store, as read out of its receiver's pool: its table, and the
/// table's counts when it was read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Store {
    pub(super) table: ObjRef,
    /// Entry positions used, holes included: where the next entry goes.
    pub(super) used: usize,
    live: usize,
}

impl Store {
    /// The store `table` is, or `None` when it is not a table.
    #[inline]
    fn of(interp: &Interp, table: ObjRef) -> Option<Store> {
        match interp.heap.get(table).map(|object| &object.body) {
            Some(Body::Hash(held)) => Some(Store {
                table,
                used: held.used,
                live: held.live,
            }),
            _ => None,
        }
    }

    /// Entry positions the table has.
    pub(super) fn capacity(&self, interp: &Interp) -> Result<usize, Failure> {
        Ok(table_of(interp, self)?.entries.len())
    }

    /// Whether `other` is this same table, whatever its count: the same
    /// positions holding the same entries.
    pub(super) fn same_table(&self, other: &Store) -> bool {
        self.table == other.table
    }

    /// Whether an in-flight probe can continue at the same position. Removing
    /// another entry changes the count and links, but keeps the positions.
    pub(super) fn same_layout(&self, other: &Store) -> bool {
        self.same_table(other) && self.used == other.used
    }
}

/// The table `store` reads.
#[inline]
pub(super) fn table_of<'a>(interp: &'a Interp, store: &Store) -> Result<&'a HashTable, Failure> {
    match interp.heap.get(store.table).map(|object| &object.body) {
        Some(Body::Hash(table)) => Ok(table),
        _ => Err(crate::Raised::receiver_kind("MapCollection").into()),
    }
}

/// The table `store` reads, to be written: every write is counted, so that a
/// lookup can tell that a comparison it sent wrote a store.
#[inline]
fn table_mut<'a>(interp: &'a mut Interp, store: &Store) -> Result<&'a mut HashTable, Failure> {
    interp.store_writes = interp.store_writes.wrapping_add(1);
    match interp
        .heap
        .get_mut(store.table)
        .map(|object| &mut object.body)
    {
        Some(Body::Hash(table)) => Ok(table),
        _ => Err(crate::Raised::receiver_kind("MapCollection").into()),
    }
}

/// The index held at `position` of `store`, `None` for a hole.
#[inline]
pub(super) fn index_at(
    interp: &Interp,
    store: &Store,
    position: usize,
) -> Result<Option<ObjRef>, Failure> {
    Ok(table_of(interp, store)?.index(position))
}

/// The item held at `position` of `store`, `None` for a hole, for a read
/// that moves it rather than answering it ([`item_at`]).
#[inline]
pub(super) fn stored_item(
    interp: &Interp,
    store: &Store,
    position: usize,
) -> Result<Option<ObjRef>, Failure> {
    Ok(table_of(interp, store)?.item(position))
}

pub(super) fn pool_variable(
    interp: &Interp,
    owner: ObjRef,
    scope: ObjRef,
    name: &[u8],
) -> Option<ObjRef> {
    match interp.heap.get(owner).map(|object| &object.body) {
        Some(Body::Instance { pools, .. }) => pools.get(scope, name),
        _ => None,
    }
}

pub(super) fn counted(value: ObjRef) -> Option<usize> {
    match value.decode() {
        Decoded::SmallInt(value) => usize::try_from(value).ok(),
        _ => None,
    }
}

/// The name of each half, as the pool keeps it, made once.
pub(crate) struct PoolNames {
    contents: Rc<[u8]>,
    methods: Rc<[u8]>,
}

impl PoolNames {
    pub(crate) fn shared(&self) -> [&Rc<[u8]>; 2] {
        [&self.contents, &self.methods]
    }
}

impl Default for PoolNames {
    fn default() -> PoolNames {
        PoolNames {
            contents: Rc::from(CONTENTS.name),
            methods: Rc::from(METHODS.name),
        }
    }
}

/// `half`'s name as [`PoolNames`] keeps it.
fn pool_name(names: &PoolNames, half: Half) -> &Rc<[u8]> {
    if half == CONTENTS {
        &names.contents
    } else {
        &names.methods
    }
}

/// Builds an empty store sized for `capacity` entries, and binds it to
/// `receiver`.
pub(super) fn install_store(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    capacity: usize,
) -> Result<Store, Failure> {
    build(interp, receiver, half, &[], capacity)
}

/// The bytes the table of an empty store sized for `capacity` entries holds.
pub(super) fn store_bytes(capacity: usize) -> usize {
    let slot_count = slots_for(capacity);
    capacity_of(slot_count)
        .saturating_mul(size_of::<HashEntry>())
        .saturating_add(slot_count.saturating_mul(size_of::<u32>()))
}

/// Asks the host for the table of a store sized for `capacity` entries, and
/// gives it back unused: the 5.0 raised when it refuses it
/// (r[class.mapcollection.new.resources]). Nothing is written to it, so a
/// host that grants storage only as it is written commits none of it here.
pub(super) fn reserve_store(capacity: usize) -> Result<(), Failure> {
    Vec::<u8>::new()
        .try_reserve_exact(store_bytes(capacity))
        .map_err(|_| Failure::from(crate::Raised::system_resources()))
}

/// `len` copies of `value`, or the 5.0 raised when the allocator refuses
/// them (r[class.mapcollection.new.resources]). The heap limit is asked where
/// a size the program gives is taken ([`initialize_store`]), not here: the
/// interpreter's own stores grow past it only at a collection.
fn filled<T: Copy>(len: usize, value: T) -> Result<Box<[T]>, Failure> {
    let mut filled = Vec::new();
    filled
        .try_reserve_exact(len)
        .map_err(|_| Failure::from(crate::Raised::system_resources()))?;
    filled.resize(len, value);
    Ok(filled.into_boxed_slice())
}

/// Builds a store holding `entries` -- (index, item, code) in their order --
/// sized for at least `capacity`, and binds it to `receiver` in place of
/// whatever it had.
pub(super) fn build(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    entries: &[(ObjRef, Option<ObjRef>, u64)],
    capacity: usize,
) -> Result<Store, Failure> {
    let slot_count = slots_for(capacity.max(entries.len()));
    let mut table = HashTable {
        entries: filled(capacity_of(slot_count), HashEntry::HOLE)?,
        slots: filled(slot_count, SLOT_EMPTY)?,
        used: entries.len(),
        live: entries.len(),
    };
    for (position, &(index, item, code)) in entries.iter().enumerate() {
        table.entries[position] = HashEntry {
            index: Some(index),
            item,
            code,
            ..HashEntry::HOLE
        };
        match table.chain_of(code) {
            Ok((_, head)) => {
                let tail = table.tail(head);
                table.entries[tail].next = link(position);
                table.entries[head].tail = link(position);
            }
            Err(slot) => table.slots[slot] = link(position) + 1,
        }
    }
    let used = table.used;
    // Rooted as soon as it exists, as everything an allocation answers is.
    // The entries copied in stay reachable through the table still bound
    // until this one replaces it.
    let table = interp.alloc_charged(BehaviourId::OBJECT, Body::Hash(table));
    interp.roots.activity_mut().push_temp(table);
    let scope = hash_scope(interp);
    let name = Rc::clone(pool_name(&interp.hash_names, half));
    interp.set_pool_variables(receiver, scope, &[(&name, table)]);
    bump_store_generation(interp);
    Ok(Store {
        table,
        used,
        live: used,
    })
}

/// The receiver's store, or `None` when it has none yet. Builds nothing, which
/// [`store_in`] does.
pub(super) fn read_store(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
) -> Result<Option<Store>, Failure> {
    let parts = read_parts(interp, receiver);
    let found = if half == CONTENTS {
        parts.contents
    } else {
        parts.methods
    };
    Ok(found.store(interp))
}

/// One half's pool entry, as [`read_parts`] found it.
#[derive(Clone, Copy, Default)]
pub(super) struct Found {
    /// The table, or before the store is built the capacity
    /// [`keep_capacity`] left for it.
    held: Option<ObjRef>,
}

impl Found {
    /// The store this entry is, or `None` when there is none.
    #[inline]
    pub(super) fn store(self, interp: &Interp) -> Option<Store> {
        Store::of(interp, self.held?)
    }

    /// The capacity a store not built yet is to be built at, if one was
    /// kept.
    pub(super) fn kept_capacity(self) -> Option<usize> {
        self.held.and_then(counted)
    }

    /// Whether the half has a store or a capacity kept for one.
    pub(super) fn is_bound(self) -> bool {
        self.held.is_some()
    }
}

/// Both halves' entries and the unknown method, from one pass over the pool.
pub(super) struct Parts {
    pub(super) contents: Found,
    pub(super) methods: Found,
    pub(super) unknown: Option<ObjRef>,
}

pub(super) fn read_parts(interp: &mut Interp, receiver: ObjRef) -> Parts {
    let scope = hash_scope(interp);
    let mut parts = Parts {
        contents: Found::default(),
        methods: Found::default(),
        unknown: None,
    };
    let Some(Body::Instance { pools, .. }) = interp.heap.get(receiver).map(|object| &object.body)
    else {
        return parts;
    };
    let names = &interp.hash_names;
    for PoolEntry { name, value, .. } in pools.entries(scope) {
        let value = *value;
        // A half's name is bound as a copy of [`PoolNames`]' own, so it is
        // recognised by identity before any name is compared byte by byte.
        if Rc::ptr_eq(name, &names.contents) {
            parts.contents.held = Some(value);
            continue;
        }
        if Rc::ptr_eq(name, &names.methods) {
            parts.methods.held = Some(value);
            continue;
        }
        match name.as_ref() {
            HASH_STORE => parts.contents.held = Some(value),
            METHOD_STORE => parts.methods.held = Some(value),
            UNKNOWN_METHOD => parts.unknown = Some(value).filter(|held| *held != ObjRef::NIL),
            _ => {}
        }
    }
    parts
}

/// The contents' entry when it is the first the hash scope binds, where
/// [`install_store`] puts it in a store built before anything else is bound
/// in that scope: [`read_parts`]'s first step, without the rest of its pass.
#[inline]
pub(super) fn leading_contents(interp: &mut Interp, receiver: ObjRef) -> Option<Found> {
    let scope = hash_scope(interp);
    let Some(Body::Instance { pools, .. }) = interp.heap.get(receiver).map(|object| &object.body)
    else {
        return None;
    };
    shared_run(pools.leading::<1>(scope)?, &interp.hash_names.contents)
}

/// The contents' store, when its entry is all the hash scope binds: a
/// receiver with no method table and no unknown method, as [`read_parts`]
/// would find it, without that pass over the pool. `None` says only that this
/// check could not tell.
#[inline]
pub(super) fn contents_alone(interp: &mut Interp, receiver: ObjRef) -> Option<Store> {
    let scope = hash_scope(interp);
    let Some(Body::Instance { pools, .. }) = interp.heap.get(receiver).map(|object| &object.body)
    else {
        return None;
    };
    shared_run(pools.only::<1>(scope)?, &interp.hash_names.contents)?.store(interp)
}

/// A half's entry, when `entries` starts with that half's shared name. A pool
/// binds a name once, so what this finds is what the byte-by-byte reading
/// would.
#[inline]
fn shared_run(entries: &[PoolEntry], name: &Rc<[u8]>) -> Option<Found> {
    let [entry, ..] = entries else {
        return None;
    };
    Rc::ptr_eq(&entry.name, name).then_some(Found {
        held: Some(entry.value),
    })
}

/// The store `half` names, installing an empty one if it is not there yet.
pub(super) fn store_in(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
) -> Result<Store, Failure> {
    if half == CONTENTS {
        return store_of(interp, receiver);
    }
    match read_store(interp, receiver, half)? {
        Some(store) => Ok(store),
        None => install_store(interp, receiver, half, MINIMUM_ENTRIES),
    }
}

#[inline(always)]
pub(super) fn store_of(interp: &mut Interp, receiver: ObjRef) -> Result<Store, Failure> {
    if let Some(found) = leading_contents(interp, receiver)
        && let Some(store) = found.store(interp)
    {
        return Ok(store);
    }
    let parts = read_parts(interp, receiver);
    if let Some(store) = parts.contents.store(interp) {
        return Ok(store);
    }
    refuse_storeless(interp, receiver)?;
    refuse_unreached(interp, receiver, parts.contents)?;
    // The capacity [`initialize_store`] left pending, if it left one.
    let capacity = parts.contents.kept_capacity().unwrap_or(MINIMUM_ENTRIES);
    install_store(interp, receiver, CONTENTS, capacity)
}

/// The contents' store, or `None` for a receiver [`store_of`] would build an
/// empty one for: what a read that finds nothing in an empty store answers
/// the same without building it. Refuses as [`store_of`] does.
pub(super) fn store_if_built(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Option<Store>, Failure> {
    if let Some(found) = leading_contents(interp, receiver)
        && let Some(store) = found.store(interp)
    {
        return Ok(Some(store));
    }
    let parts = read_parts(interp, receiver);
    if let Some(store) = parts.contents.store(interp) {
        return Ok(Some(store));
    }
    refuse_storeless(interp, receiver)?;
    refuse_unreached(interp, receiver, parts.contents)?;
    if !parts.contents.is_bound() {
        keep_capacity(interp, receiver, MINIMUM_ENTRIES);
    }
    Ok(None)
}

/// Leaves `capacity` as the size [`store_of`] builds `receiver`'s store at,
/// for a receiver that has neither a store nor a size kept for one. Taking
/// the place of building the store, it is what makes a later `INIT` find the
/// size already decided, as it would find a store built.
pub(super) fn keep_capacity(interp: &mut Interp, receiver: ObjRef, capacity: usize) {
    let scope = hash_scope(interp);
    let capacity = interp.counted(capacity);
    let name = Rc::clone(&interp.hash_names.contents);
    interp.set_pool_variables(receiver, scope, &[(&name, capacity)]);
}

/// The refusal of a receiver whose `INIT` is running and has not reached the
/// collection class's own, which is what binds the contents
/// (r[class.collection.init.early]).
pub(super) fn refuse_unreached(
    interp: &mut Interp,
    receiver: ObjRef,
    contents: Found,
) -> Result<(), Failure> {
    if contents.is_bound() {
        return Ok(());
    }
    super::super::class_protocol::refuse_pending_init(interp, receiver)
}

/// [`store_of`]'s refusal of a receiver that has no store and is not given
/// one.
pub(super) fn refuse_storeless(interp: &mut Interp, receiver: ObjRef) -> Result<(), Failure> {
    // **A `Body::Native` receiver is not this store's**, and the check has to
    // be here because the two are one method. `IdentityTable`'s `At`, `Put` and
    // `[]` rows are those of `StringTable` too, and `StringTable`'s whole set goes
    // to `Directory`, so `Table`, `IdentityTable`, `StringTable` and `Directory`
    // share one method identity and one body -- which is why registering these
    // names for `Table` alone reached a `StringTable` during the bootstrap. `Directory`, `StringTable` and
    // `Properties` keep the entry map they already have until the task that
    // owns them.
    if matches!(
        interp.heap.get(receiver).map(|object| &object.body),
        Some(Body::Native(_))
    ) || !holds_hash_store(interp, receiver)
    {
        return Err(crate::Raised::receiver_kind("MapCollection").into());
    }
    Ok(())
}

/// Marks every [`StoreView`] taken before this call as stale.
pub(super) fn bump_store_generation(interp: &mut Interp) {
    interp.store_generation = interp.store_generation.wrapping_add(1);
}

/// The item at `slot`, for a read that answers it or compares it rather than
/// moving it.
///
/// Refuses an entry `.environment` or `.local` holds that this crate does not
/// build.
pub(super) fn item_at(
    interp: &mut Interp,
    store: &Store,
    slot: usize,
) -> Result<Option<ObjRef>, Failure> {
    let item = stored_item(interp, store, slot)?;
    if let Some(held) = item
        && interp.is_owed_entry(held)
    {
        let index = index_at(interp, store, slot)?;
        let name = index
            .map(|index| interp.to_text(index).into_owned())
            .unwrap_or_default();
        return Err(Loud::environment_entry(&name).into());
    }
    Ok(item)
}

/// Replaces the item of the live entry at `position`.
pub(super) fn set_item(
    interp: &mut Interp,
    store: &Store,
    position: usize,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    if let Some(entry) = table_mut(interp, store)?.entries.get_mut(position) {
        entry.item = item;
    }
    Ok(())
}

// ---- the store's own operations ----

/// Every live entry position of the receiver's contents, in insertion order.
pub(super) fn entries_of(interp: &mut Interp, receiver: ObjRef) -> Result<Vec<usize>, Failure> {
    let store = store_of(interp, receiver)?;
    entries(interp, &store)
}

#[cfg(test)]
thread_local! {
    /// Slots walked to make a live-position snapshot.
    pub(super) static ENTRY_SNAPSHOT_SLOTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// Every live entry position of a store the caller has already read, in
/// insertion order.
pub(super) fn entries(interp: &Interp, store: &Store) -> Result<Vec<usize>, Failure> {
    let table = table_of(interp, store)?;
    #[cfg(test)]
    ENTRY_SNAPSHOT_SLOTS.with(|count| count.set(count.get() + store.used));
    Ok(table
        .entries
        .iter()
        .take(store.used)
        .enumerate()
        .filter_map(|(position, entry)| entry.index.map(|_| position))
        .collect())
}

/// How many entries [`entries`] would answer, without collecting them.
pub(super) fn count_in(store: &Store) -> usize {
    store.live
}

/// Compacts the live entries of `store`, the receiver's, in their order, into
/// a fresh table of the requested capacity, and files them again from their
/// cached codes. Sends nothing.
fn rebuild(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    store: &Store,
    capacity: usize,
) -> Result<Store, Failure> {
    let table = table_of(interp, store)?;
    let live: Vec<_> = table
        .entries
        .iter()
        .take(store.used)
        .filter_map(|entry| entry.index.map(|index| (index, entry.item, entry.code)))
        .collect();
    debug_assert_eq!(live.len(), store.live);
    build(interp, receiver, half, &live, capacity)
}

/// Adds an entry after every other, without looking for an index the store
/// already holds -- the append half of `put`, and the whole of a multi-value
/// `put`. `code` is the index's [`code_of`]. A full store is rebuilt first.
///
/// `known` is the receiver's store as it is now, as a probe answered it, and
/// where that probe last found the chain of `code` ([`Probe::at`](super::probe::Probe::at)).
pub(super) fn append(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    index: ObjRef,
    item: Option<ObjRef>,
    code: u64,
    known: Option<(Store, Place)>,
) -> Result<(), Failure> {
    let (mut store, mut known) = match known {
        Some((store, place)) => {
            // `read_store`, not `store_in`: the check must not build a store.
            debug_assert!(
                read_store(interp, receiver, half).ok().flatten() == Some(store),
                "a known store is the receiver's current one"
            );
            (store, Some(place))
        }
        None => (store_in(interp, receiver, half)?, None),
    };
    if store.used >= store.capacity(interp)? {
        store = rebuild(
            interp,
            receiver,
            half,
            &store,
            regrown(store.live, store.used),
        )?;
        known = None;
    }
    let chain = chain_for_append(table_of(interp, &store)?, code, known);
    let position = store.used;
    let table = table_mut(interp, &store)?;
    table.entries[position] = HashEntry {
        index: Some(index),
        item,
        code,
        ..HashEntry::HOLE
    };
    match chain {
        Ok((head, tail)) => {
            table.entries[tail].next = link(position);
            table.entries[head].tail = link(position);
        }
        Err(slot) => table.slots[slot] = link(position) + 1,
    }
    table.used = position + 1;
    table.live = store.live + 1;
    bump_store_generation(interp);
    Ok(())
}

/// What [`append`] joins for `code`: the oldest and newest entry of its
/// chain, or the slot a new chain takes.
///
/// `known`'s slot is read again rather than trusted: the probe's
/// comparisons may have removed entries since it walked the slots, which
/// moves a chain's oldest entry or marks its slot deleted, though, without
/// an append, it neither fills a free slot nor starts a chain. So a free slot
/// there is where the new chain goes, and an entry of `code` there heads its
/// chain; only another code's entry sends the walk round again.
#[inline]
fn chain_for_append(
    table: &HashTable,
    code: u64,
    known: Option<Place>,
) -> Result<(usize, usize), usize> {
    let reread = match known.map(|place| (place, mark_in(&table.slots, place.slot()))) {
        Some((place, Mark::Empty | Mark::Deleted)) => return Err(place.slot()),
        Some((_, Mark::Entry(head))) if table.code(head) == Some(code) => Some(head),
        _ => None,
    };
    let chain = match reread {
        Some(head) => Ok(head),
        None => table.chain_of(code).map(|(_, head)| head),
    };
    chain.map(|head| (head, table.tail(head)))
}

/// How taking the entry at a position out relinks its chain.
enum Unlink {
    /// It was the oldest: its slot names the next one, which takes over the
    /// chain's tail, or is marked deleted when it was the only one.
    Head {
        slot: usize,
        next: Option<usize>,
        tail: usize,
    },
    /// It followed `previous`, which now links past it, and the chain's
    /// oldest, at `head`, names `previous` as its tail if it was the tail.
    After {
        head: usize,
        previous: usize,
        next: Option<usize>,
        was_tail: bool,
    },
}

#[cfg(test)]
thread_local! {
    /// Predecessor/chain positions visited while unlinking entries.
    pub(super) static REMOVE_CHAIN_VISITS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// Takes the entry at `position` out: a hole in the entries, and its chain
/// relinked past it. Answers the item it held.
pub(super) fn remove_entry(
    interp: &mut Interp,
    store: &mut Store,
    position: usize,
) -> Result<Option<ObjRef>, Failure> {
    let table = table_of(interp, store)?;
    let item = table.item(position);
    let unlink = table
        .code(position)
        .and_then(|code| table.chain_of(code).ok())
        .and_then(|(slot, head)| {
            let next = table.next(position);
            if head == position {
                return Some(Unlink::Head {
                    slot,
                    next,
                    tail: table.tail(head),
                });
            }
            let previous = table.chain(head).find(|&at| {
                #[cfg(test)]
                REMOVE_CHAIN_VISITS.with(|visits| visits.set(visits.get() + 1));
                table.next(at) == Some(position)
            })?;
            Some(Unlink::After {
                head,
                previous,
                next,
                was_tail: table.tail(head) == position,
            })
        });
    let table = table_mut(interp, store)?;
    match unlink {
        Some(Unlink::Head {
            slot,
            next: Some(next),
            tail,
        }) => {
            table.slots[slot] = link(next) + 1;
            // The next one heads the chain now, naming its tail unless it is
            // the tail itself.
            table.entries[next].tail = if tail == next { NO_ENTRY } else { link(tail) };
        }
        Some(Unlink::Head {
            slot, next: None, ..
        }) => table.slots[slot] = SLOT_DELETED,
        Some(Unlink::After {
            head,
            previous,
            next,
            was_tail,
        }) => {
            table.entries[previous].next = next.map_or(NO_ENTRY, link);
            if was_tail {
                table.entries[head].tail = if previous == head {
                    NO_ENTRY
                } else {
                    link(previous)
                };
            }
        }
        None => {}
    }
    if let Some(entry) = table.entries.get_mut(position) {
        *entry = HashEntry::HOLE;
    }
    store.live -= 1;
    table.live = store.live;
    bump_store_generation(interp);
    Ok(item)
}

/// Takes a set of positions from one code's chain in ascending (insertion)
/// order, relinking all survivors in a single walk. The positions were
/// selected before entering here by the lookup's comparisons. A callback
/// may have dropped some of them; a position is never reused in a table,
/// so skip positions that no longer hold anything.
///
/// No Rexx is sent during removal. Return the removed items and keep the
/// store's counts/generations as if each position had been taken alone.
pub(super) fn remove_chain_entries(
    interp: &mut Interp,
    store: &mut Store,
    positions: Vec<usize>,
) -> Result<Vec<ObjRef>, Failure> {
    let table = table_of(interp, store)?;
    let Some(code) = positions.iter().find_map(|&position| table.code(position)) else {
        return Ok(Vec::new());
    };
    let Ok((slot, head)) = table.chain_of(code) else {
        return Ok(Vec::new());
    };
    let table = table_mut(interp, store)?;
    let mut selected = positions.into_iter().peekable();
    let mut kept_head = None;
    let mut previous: Option<usize> = None;
    let mut at = Some(head);
    let mut removed = Vec::new();
    let mut count = 0;
    while let Some(position) = at {
        #[cfg(test)]
        REMOVE_CHAIN_VISITS.with(|visits| visits.set(visits.get() + 1));
        at = table.next(position);
        // Entries are appended in increasing position order, even within
        // a collision chain. Any selected positions passed over are holes.
        while selected.peek().is_some_and(|&wanted| wanted < position) {
            let wanted = selected.next().expect("selected position");
            debug_assert!(table.code(wanted).is_none());
        }
        if selected.peek() == Some(&position) {
            selected.next();
            removed.extend(table.item(position));
            table.entries[position] = HashEntry::HOLE;
            count += 1;
        } else {
            if let Some(previous) = previous {
                table.entries[previous].next = link(position);
            } else {
                kept_head = Some(position);
            }
            table.entries[position].tail = NO_ENTRY;
            previous = Some(position);
        }
    }
    match (kept_head, previous) {
        (Some(head), Some(tail)) => {
            table.slots[slot] = link(head) + 1;
            table.entries[tail].next = NO_ENTRY;
            if head != tail {
                table.entries[head].tail = link(tail);
            }
        }
        _ => table.slots[slot] = SLOT_DELETED,
    }
    store.live -= count;
    table.live = store.live;
    // No allocation through the interpreter or callback occurred during the
    // walk. Root the detached items before any subsequent compaction.
    for &item in &removed {
        interp.roots.activity_mut().push_temp(item);
    }
    // table_mut counted the first write; account for each remaining take.
    interp.store_writes = interp
        .store_writes
        .wrapping_add(u64::cast_from(count.saturating_sub(1)));
    for _ in 0..count {
        interp.bump_route_generation();
        bump_store_generation(interp);
    }
    Ok(removed)
}

/// Rebuild a sparse span after its caller has finished using positions in
/// this table. Shrink without removing the room for appends that amortizes
/// the next rebuild.
pub(super) fn compact_after_removal(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    store: &Store,
    removed: Option<ObjRef>,
) -> Result<(), Failure> {
    if store.used >= MINIMUM_COMPACT_SPAN && store.used - store.live > store.live {
        if let Some(item) = removed {
            interp.roots.activity_mut().push_temp(item);
        }
        rebuild(interp, receiver, half, store, store.live * 2)?;
    }
    Ok(())
}

/// Empties `half` in place, and then gives it a fresh table.
pub(super) fn clear(interp: &mut Interp, receiver: ObjRef, half: Half) -> Result<(), Failure> {
    let store = store_in(interp, receiver, half)?;
    // Active lookups retain this table through callbacks and growth. EMPTY
    // clears it in place, and then installs a fresh one, so that no position
    // of this table is ever filled a second time.
    let table = table_mut(interp, &store)?;
    table.entries.fill(HashEntry::HOLE);
    table.slots.fill(SLOT_EMPTY);
    table.live = 0;
    install_store(interp, receiver, half, MINIMUM_ENTRIES)?;
    Ok(())
}

/// Replaces the value under an index the table already holds, keeping its
/// place, and otherwise appends a new entry.
pub(super) fn insert(
    interp: &mut Interp,
    receiver: ObjRef,
    index: ObjRef,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    // A put replaces any method of the same name. Measured: `setMethod('M',
    // 'return 2')` then `d['M'] = 5` answers 5, and `unsetMethod('M')`
    // afterwards still answers 5. A receiver whose pool holds the contents
    // alone has no method to replace.
    if let Some(store) = contents_alone(interp, receiver) {
        return insert_into(interp, receiver, CONTENTS, store, index, item);
    }
    if method_store(interp, receiver)?.is_some() {
        take_in(interp, receiver, METHODS, index)?;
    }
    insert_in(interp, receiver, CONTENTS, index, item)
}

/// [`insert`] into either half of a `Directory`.
pub(super) fn insert_in(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    index: ObjRef,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    let store = store_in(interp, receiver, half)?;
    insert_into(interp, receiver, half, store, index, item)
}

/// [`insert_in`] into a store the caller has already read.
fn insert_into(
    interp: &mut Interp,
    receiver: ObjRef,
    half: Half,
    store: Store,
    index: ObjRef,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    // `.local['OUTPUT'] = x` moves a route's far end.
    interp.bump_route_generation();
    let (store, found) = probe_in(interp, receiver, half, store, index)?;
    let place = match found.at {
        Ok(position) => return set_item(interp, &store, position, item),
        Err(place) => place,
    };
    // The probe sent nothing after its last look at the store, so the store
    // it answered is the receiver's, the index is still absent and its chain
    // where the probe found it; the append sends nothing.
    append(
        interp,
        receiver,
        half,
        index,
        item,
        found.code,
        Some((store, place)),
    )
}

/// A multi-value `put`: another entry under `index`, after every other,
/// whatever the store already holds under it.
pub(super) fn insert_duplicate(
    interp: &mut Interp,
    receiver: ObjRef,
    index: ObjRef,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    let keys = keys_of(interp, receiver);
    let code = code_of(hash_of(interp, keys, index)?);
    append(interp, receiver, CONTENTS, index, item, code, None)
}

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests;

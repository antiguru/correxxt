//! An array's slots with the index of its last item and the number of its
//! items kept beside them.

use std::collections::TryReserveError;
use std::ops::Deref;

use crate::ObjRef;

/// An array's slots in index order, `None` for a slot that holds no object,
/// the 1-based index of the last occupied slot, 0 when none is
/// (an array's last item), and how many slots are occupied (its `items`).
/// Reads go through `Deref`. Every write goes through a method here, which
/// keeps the index and the count. The logical slots are `items[start..]`,
/// leaving room for front insertions without shifting the slots. The prefix
/// holds only `None`; cached indices are always relative to the logical slots.
/// Ordinary arrays need no prefix.
#[derive(Debug, Default)]
pub struct ArraySlots {
    items: Vec<Option<ObjRef>>,
    start: usize,
    last: usize,
    count: usize,
}

impl ArraySlots {
    /// Slots over `items`.
    pub fn new(items: Vec<Option<ObjRef>>) -> ArraySlots {
        let last = last_within(&items, items.len());
        let count = occupied(&items);
        ArraySlots {
            items,
            start: 0,
            last,
            count,
        }
    }

    /// `len` empty slots, or the allocator's refusal.
    pub fn empty(len: usize) -> Result<ArraySlots, TryReserveError> {
        let mut items = Vec::new();
        items.try_reserve_exact(len)?;
        items.resize(len, None);
        Ok(ArraySlots {
            items,
            start: 0,
            last: 0,
            count: 0,
        })
    }

    /// The 1-based index of the last occupied slot, or 0.
    #[inline]
    pub fn last_item(&self) -> usize {
        if cfg!(debug_assertions) && self.len() <= CHECKED_LEN {
            debug_assert_eq!(
                self.last,
                last_within(self, self.len()),
                "the cached last item disagrees with the slots"
            );
        }
        self.last
    }

    /// How many slots hold an object.
    ///
    /// A debug build checks the kept count against the slots, but only for
    /// arrays of at most 4,096 slots, so that the read stays cheap
    /// for large arrays there too and a test can time it in any build.
    #[inline]
    pub fn item_count(&self) -> usize {
        if cfg!(debug_assertions) && self.len() <= CHECKED_LEN {
            debug_assert_eq!(
                self.count,
                occupied(self),
                "the cached item count disagrees with the slots"
            );
        }
        self.count
    }

    /// Writes slot `at`.
    ///
    /// # Panics
    ///
    /// If `at` is past the end.
    #[inline]
    pub fn set(&mut self, at: usize, item: Option<ObjRef>) {
        let was = std::mem::replace(&mut self.items[self.start..][at], item).is_some();
        self.wrote(at, was, item.is_some());
    }

    /// Writes slot `at` if there is one, and answers whether there was.
    #[inline]
    pub fn set_within(&mut self, at: usize, item: Option<ObjRef>) -> bool {
        match self.items[self.start..].get_mut(at) {
            Some(slot) => {
                let was = std::mem::replace(slot, item).is_some();
                self.wrote(at, was, item.is_some());
                true
            }
            None => false,
        }
    }

    /// Writes every slot.
    pub fn fill(&mut self, item: Option<ObjRef>) {
        self.items[self.start..].fill(item);
        self.last = if item.is_some() { self.len() } else { 0 };
        self.count = self.last;
    }

    /// Writes slots `0..` from `items`, stopping at whichever ends first.
    pub fn overwrite(&mut self, items: impl IntoIterator<Item = ObjRef>) {
        let mut written = 0;
        for (slot, item) in self.items[self.start..].iter_mut().zip(items) {
            if slot.replace(item).is_none() {
                self.count += 1;
            }
            written += 1;
        }
        self.last = self.last.max(written);
    }

    /// Room for `additional` more slots, for a builder that knows how many it
    /// adds.
    pub fn reserve(&mut self, additional: usize) {
        self.items.reserve(additional);
    }

    /// Appends one slot.
    pub fn push(&mut self, item: Option<ObjRef>) {
        self.items.push(item);
        if item.is_some() {
            self.last = self.len();
            self.count += 1;
        }
    }

    /// Removes the final slot and answers what it held.
    pub fn pop(&mut self) -> Option<Option<ObjRef>> {
        // Only logical slots can be popped.
        if self.is_empty() {
            return None;
        }
        let popped = self.items.pop();
        if matches!(popped, Some(Some(_))) {
            self.count -= 1;
        }
        if self.last > self.len() {
            self.last = last_within(self, self.len());
        }
        self.compact_if_sparse();
        popped
    }

    /// Inserts a slot at `at`, shifting the later ones up.
    ///
    /// # Panics
    ///
    /// If `at` is past the end.
    pub fn insert(&mut self, at: usize, item: Option<ObjRef>) {
        #[cfg(test)]
        note_slots_moved(self.len() - at);
        self.items.insert(self.start + at, item);
        if item.is_some() {
            self.count += 1;
        }
        if at < self.last {
            self.last += 1;
        } else if item.is_some() {
            self.last = at + 1;
        }
    }

    /// Removes slot `at`, shifting the later ones down, and answers what it
    /// held.
    ///
    /// # Panics
    ///
    /// If `at` is past the end.
    pub fn remove(&mut self, at: usize) -> Option<ObjRef> {
        #[cfg(test)]
        note_slots_moved(self.len().saturating_sub(at + 1));
        let removed = self.items.remove(self.start + at);
        if removed.is_some() {
            self.count -= 1;
        }
        if at + 1 < self.last {
            self.last -= 1;
        } else if at + 1 == self.last {
            self.last = last_within(self, at);
        }
        self.compact_if_sparse();
        removed
    }

    /// Inserts a slot at the front, reserving room for more front insertions
    /// as necessary. Moving `len` slots buys at least `len / 2` new front
    /// slots, so the work is amortised constant per insertion.
    pub fn push_front(&mut self, item: Option<ObjRef>) -> Result<(), TryReserveError> {
        if self.start == 0 {
            let len = self.len();
            let spare = (len / 2).max(1);
            self.items.try_reserve(spare)?;
            self.items.resize(len + spare, None);
            self.items.copy_within(..len, spare);
            self.items[..spare].fill(None);
            #[cfg(test)]
            note_slots_moved(len);
            self.start = spare;
        }
        self.start -= 1;
        self.items[self.start] = item;
        if self.last != 0 || item.is_some() {
            self.last += 1;
        }
        if item.is_some() {
            self.count += 1;
        }
        Ok(())
    }

    /// Takes the front slot, leaving space that a later insertion can reuse.
    pub fn pop_front(&mut self) -> Option<Option<ObjRef>> {
        if self.is_empty() {
            return None;
        }
        let item = self.items[self.start].take();
        self.start += 1;
        self.last = self.last.saturating_sub(1);
        if item.is_some() {
            self.count -= 1;
        }
        self.compact_if_sparse();
        Some(item)
    }

    /// Reclaims a consumed prefix once there is more prefix than live array.
    /// Strict inequality matters: alternating front insertions and removals
    /// must not discard the room just made by `push_front`. A drain compacts
    /// at geometrically decreasing lengths, and sustained FIFO operations can
    /// reuse the same allocation rather than growing with the number dequeued.
    fn compact_if_sparse(&mut self) {
        if self.start == 0 {
            return;
        }
        if self.is_empty() {
            self.clear();
        } else if self.start > self.len() {
            self.compact();
        }
    }

    /// Moves the logical slots into the first part of the allocation.
    fn compact(&mut self) {
        if self.start != 0 {
            let len = self.len();
            self.items.copy_within(self.start.., 0);
            self.items.truncate(len);
            self.start = 0;
            #[cfg(test)]
            note_slots_moved(len);
        }
    }

    /// Grows or shrinks to `len` slots, the added ones empty.
    pub fn resize(&mut self, len: usize) {
        if let Some(dropped) = self.get(len..) {
            self.count -= occupied(dropped);
        }
        self.items.resize(self.start + len, None);
        if self.last > len {
            self.last = last_within(self, len);
        }
        self.compact_if_sparse();
    }

    /// Removes every slot.
    pub fn clear(&mut self) {
        self.items.clear();
        self.start = 0;
        self.last = 0;
        self.count = 0;
    }

    /// Replaces every slot with `items` and answers the old ones.
    pub fn replace(&mut self, items: Vec<Option<ObjRef>>) -> Vec<Option<ObjRef>> {
        std::mem::replace(self, ArraySlots::new(items)).into_vec()
    }

    /// `Vec::try_reserve_exact` over the slots.
    pub fn try_reserve_exact(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.items.try_reserve_exact(additional)
    }

    /// `Vec::try_reserve` over the slots: room for `additional` more, grown
    /// by the same amortised rule `resize` uses.
    pub fn try_reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        self.items.try_reserve(additional)
    }

    /// How many slots the allocation holds.
    pub fn capacity(&self) -> usize {
        self.items.capacity()
    }

    /// The slots themselves.
    pub fn into_vec(mut self) -> Vec<Option<ObjRef>> {
        self.compact();
        self.items
    }

    /// Moves the index and the count after slot `at` was written, `was` and
    /// `occupied` saying whether it held an object before and holds one now.
    #[inline]
    fn wrote(&mut self, at: usize, was: bool, occupied: bool) {
        match (was, occupied) {
            (false, true) => self.count += 1,
            (true, false) => self.count -= 1,
            _ => {}
        }
        if occupied {
            self.last = self.last.max(at + 1);
        } else if at + 1 == self.last {
            self.last = last_within(self, at);
        }
    }
}

impl Deref for ArraySlots {
    type Target = [Option<ObjRef>];

    #[inline]
    fn deref(&self) -> &[Option<ObjRef>] {
        &self.items[self.start..]
    }
}

impl Clone for ArraySlots {
    fn clone(&self) -> Self {
        Self {
            items: self.to_vec(),
            start: 0,
            last: self.last,
            count: self.count,
        }
    }
}

impl PartialEq for ArraySlots {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for ArraySlots {}

impl From<Vec<Option<ObjRef>>> for ArraySlots {
    fn from(items: Vec<Option<ObjRef>>) -> ArraySlots {
        ArraySlots::new(items)
    }
}

/// The most slots an array may have for a debug build to verify its kept
/// item count or last occupied slot on a read.
const CHECKED_LEN: usize = 4096;

/// How many of `items` hold an object.
fn occupied(items: &[Option<ObjRef>]) -> usize {
    items.iter().flatten().count()
}

/// The 1-based index of the last occupied slot among `items[..bound]`, or 0.
fn last_within(items: &[Option<ObjRef>], bound: usize) -> usize {
    items[..bound]
        .iter()
        .rposition(|slot| {
            #[cfg(test)]
            LAST_SCAN_VISITS.with(|visits| visits.set(visits.get() + 1));
            slot.is_some()
        })
        .map_or(0, |at| at + 1)
}

#[cfg(test)]
thread_local! {
    static LAST_SCAN_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SLOTS_MOVED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn note_slots_moved(count: usize) {
    SLOTS_MOVED.with(|moved| moved.set(moved.get() + count));
}

#[cfg(test)]
mod tests {
    use super::ArraySlots;
    use crate::ObjRef;

    fn some(n: i64) -> Option<ObjRef> {
        let item = ObjRef::small_int(n);
        assert!(item.is_some(), "{n} is a small integer");
        item
    }

    /// Every write method, each followed by the accessor, whose debug
    /// assertion compares the index with the slots.
    #[test]
    fn every_write_keeps_the_last_item() {
        let mut slots = ArraySlots::empty(3).expect("three slots");
        assert_eq!((slots.len(), slots.last_item()), (3, 0));
        slots = ArraySlots::new(vec![None, some(1), None, None]);
        assert_eq!(slots.last_item(), 2);
        slots.set(3, some(2));
        assert_eq!(slots.last_item(), 4);
        slots.set(3, None);
        assert_eq!(slots.last_item(), 2);
        assert!(slots.set_within(0, some(3)));
        assert!(!slots.set_within(9, some(3)));
        assert_eq!(slots.last_item(), 2);
        slots.set_within(1, None);
        assert_eq!(slots.last_item(), 1);
        slots.insert(0, None);
        assert_eq!(slots.last_item(), 2);
        slots.insert(4, some(4));
        assert_eq!(slots.last_item(), 5);
        assert_eq!(slots.remove(0), None);
        assert_eq!(slots.last_item(), 4);
        assert_eq!(slots.remove(3), some(4));
        assert_eq!(slots.last_item(), 1);
        slots.push(None);
        assert_eq!(slots.last_item(), 1);
        slots.push(some(5));
        assert_eq!(slots.last_item(), slots.len());
        assert_eq!(slots.pop(), Some(some(5)));
        assert_eq!(slots.last_item(), 1);
        slots.resize(10);
        assert_eq!(slots.last_item(), 1);
        slots.resize(0);
        assert_eq!(slots.last_item(), 0);
        slots.resize(3);
        slots.fill(some(6));
        assert_eq!(slots.last_item(), 3);
        slots.fill(None);
        assert_eq!(slots.last_item(), 0);
        slots.overwrite([some(7), some(8)].into_iter().flatten());
        assert_eq!(slots.last_item(), 2);
        assert_eq!(slots.replace(vec![some(9), None]).len(), 3);
        assert_eq!(slots.last_item(), 1);
        slots.clear();
        assert_eq!(slots.last_item(), 0);
    }

    /// Even a debug build does not verify the cached last position by
    /// scanning arbitrarily many trailing holes on each read.
    #[test]
    fn large_last_reads_do_not_scan() {
        let mut slots = ArraySlots::empty(100_000).expect("many slots");
        slots.set(7, some(1));
        slots.set(3, some(2));
        let before = super::LAST_SCAN_VISITS.with(std::cell::Cell::get);
        for _ in 0..16 {
            assert_eq!(slots.last_item(), 8);
        }
        assert_eq!(super::LAST_SCAN_VISITS.with(std::cell::Cell::get), before);
        slots.set(7, None);
        let before = super::LAST_SCAN_VISITS.with(std::cell::Cell::get);
        assert_eq!(slots.last_item(), 4);
        assert_eq!(super::LAST_SCAN_VISITS.with(std::cell::Cell::get), before);
    }

    /// Every write method, each followed by the count it leaves, which the
    /// accessor's debug assertion also compares with the slots. Rewriting an
    /// occupied slot, emptying an empty one and dropping occupied slots by
    /// shrinking are the cases a count kept by hand gets wrong.
    #[test]
    fn every_write_keeps_the_item_count() {
        let mut slots = ArraySlots::empty(3).expect("three slots");
        assert_eq!(slots.item_count(), 0);
        slots = ArraySlots::new(vec![None, some(1), None, some(2)]);
        assert_eq!(slots.item_count(), 2);
        slots.set(0, some(3));
        assert_eq!(slots.item_count(), 3);
        slots.set(0, some(4));
        assert_eq!(slots.item_count(), 3, "rewriting an occupied slot");
        slots.set(2, None);
        assert_eq!(slots.item_count(), 3, "emptying an empty slot");
        slots.set(0, None);
        assert_eq!(slots.item_count(), 2);
        assert!(slots.set_within(2, some(5)));
        assert!(!slots.set_within(9, some(5)));
        assert_eq!(slots.item_count(), 3);
        assert!(slots.set_within(2, None));
        assert_eq!(slots.item_count(), 2);
        slots.insert(0, some(6));
        slots.insert(0, None);
        assert_eq!(slots.item_count(), 3);
        assert_eq!(slots.remove(1), some(6));
        assert_eq!(slots.remove(0), None);
        assert_eq!(slots.item_count(), 2);
        slots.push(None);
        slots.push(some(7));
        assert_eq!(slots.item_count(), 3);
        assert_eq!(slots.pop(), Some(some(7)));
        assert_eq!(slots.pop(), Some(None));
        assert_eq!(slots.item_count(), 2);
        slots.resize(10);
        assert_eq!(slots.item_count(), 2);
        slots.resize(2);
        assert_eq!(slots.item_count(), 1, "shrinking drops an occupied slot");
        slots.fill(some(8));
        assert_eq!(slots.item_count(), 2);
        slots.fill(None);
        assert_eq!(slots.item_count(), 0);
        slots.resize(4);
        slots.set(1, some(9));
        slots.overwrite([some(10), some(11), some(12)].into_iter().flatten());
        assert_eq!(slots.item_count(), 3, "overwriting an occupied slot");
        assert_eq!(slots.replace(vec![some(13), None, some(14)]).len(), 4);
        assert_eq!(slots.item_count(), 2);
        let copied = slots.clone();
        assert_eq!(copied.item_count(), 2);
        slots.clear();
        assert_eq!(slots.item_count(), 0);
    }

    /// The physical prefix is not an item. Reads, writes and replacements
    /// still obey the ordinary contiguous array's indexing and counts when
    /// front operations have left room before the first slot.
    #[test]
    fn front_slack_preserves_array_operations() {
        let mut slots = ArraySlots::new(vec![some(1), None, some(3), some(4), None, None]);
        let mut model = slots.to_vec();
        // Keep live prefix slack at the start of the mixed sequence.
        assert_eq!(slots.pop_front(), Some(model.remove(0)));
        assert!(slots.start > 0);
        let mut seed = 1253usize;
        for step in 0..2000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let index = (seed >> 12) % (model.len() + 1);
            let item = if seed & 0x400 != 0 { some(11) } else { None };
            match (seed >> 24) % 13 {
                0 => {
                    slots.push_front(item).expect("room for front slot");
                    model.insert(0, item);
                }
                1 => {
                    let expected = (!model.is_empty()).then(|| model.remove(0));
                    assert_eq!(slots.pop_front(), expected);
                }
                2 => {
                    slots.push(item);
                    model.push(item);
                }
                3 => assert_eq!(slots.pop(), model.pop()),
                4 if index < model.len() => {
                    slots.set(index, item);
                    model[index] = item;
                }
                5 => {
                    assert_eq!(slots.set_within(index, item), index < model.len());
                    if let Some(slot) = model.get_mut(index) {
                        *slot = item;
                    }
                }
                6 => {
                    slots.insert(index, item);
                    model.insert(index, item);
                }
                7 if index < model.len() => assert_eq!(slots.remove(index), model.remove(index)),
                8 => {
                    let size = (seed >> 16) % 40;
                    slots.resize(size);
                    model.resize(size, None);
                }
                9 => {
                    slots.fill(item);
                    model.fill(item);
                }
                10 => {
                    let values = [some(7), some(8), some(9)];
                    slots.overwrite(values.into_iter().flatten());
                    for (slot, value) in model.iter_mut().zip(values) {
                        *slot = value;
                    }
                }
                11 => {
                    let replacement = vec![None, some(1), item, None];
                    assert_eq!(slots.replace(replacement.clone()), model);
                    model = replacement;
                }
                _ => {
                    slots.clear();
                    model.clear();
                }
            }
            assert_eq!(&*slots, &model, "slots at step {step}");
            assert_eq!(slots.item_count(), model.iter().flatten().count());
            assert_eq!(
                slots.last_item(),
                model.iter().rposition(Option::is_some).map_or(0, |i| i + 1)
            );
            assert_eq!(slots.clone().into_vec(), model);
            assert_eq!(slots, slots.clone());
            assert!(slots.items[..slots.start].iter().all(Option::is_none));
            assert!(slots.start <= slots.len());
        }
    }

    /// Count explicit moves rather than timing the allocator or the host.
    /// A contiguous splice of the entire tail on every operation moves
    /// n*(n-1)/2 slots during a fill or drain. Sustained FIFO traffic must
    /// also reuse the allocation rather than leaving an ever-growing prefix.
    #[test]
    fn queue_front_operations_move_only_linearly_many_slots() {
        use super::SLOTS_MOVED;
        for n in [1024, 2048, 4096] {
            let mut slots = ArraySlots::default();
            SLOTS_MOVED.with(|moved| moved.set(0));
            for _ in 0..n {
                slots.push_front(some(1)).expect("room");
            }
            let pushed = SLOTS_MOVED.with(std::cell::Cell::get);
            assert!(pushed <= 4 * n, "{n} pushes moved {pushed} slots");
            assert_eq!(slots.len(), n);
            SLOTS_MOVED.with(|moved| moved.set(0));
            for _ in 0..n {
                assert_eq!(slots.pop_front(), Some(some(1)));
            }
            let pulled = SLOTS_MOVED.with(std::cell::Cell::get);
            assert!(pulled <= 2 * n, "{n} pulls moved {pulled} slots");
            assert!(slots.is_empty());
            assert_eq!(slots.start, 0);

            slots.resize(n);
            slots.fill(some(2));
            SLOTS_MOVED.with(|moved| moved.set(0));
            for _ in 0..8 * n {
                assert_eq!(slots.pop_front(), Some(some(2)));
                slots.push(some(2));
            }
            let fifo = SLOTS_MOVED.with(std::cell::Cell::get);
            assert!(fifo <= 8 * n, "{} FIFO steps moved {fifo} slots", 8 * n);
            assert_eq!(slots.len(), n);
            assert!(slots.capacity() <= 4 * n);
            // Alternating front insertion and removal at stable length must
            // not compact away the slack every time, either.
            SLOTS_MOVED.with(|moved| moved.set(0));
            for _ in 0..n {
                slots.push_front(some(3)).expect("room");
                assert_eq!(slots.pop_front(), Some(some(3)));
            }
            let alternating = SLOTS_MOVED.with(std::cell::Cell::get);
            assert!(
                alternating <= 2 * n,
                "alternating front operations moved {alternating} slots"
            );
        }
    }
}

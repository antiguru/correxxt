//! The arena heap: a vector of slots addressed by generation-checked handles.

use crate::body::{BehaviourId, Body, Object};
use crate::roots::RootSet;
use crate::{Decoded, HeldBytes, ObjRef};
use correxxt_cast::CastFrom;
use std::rc::Rc;

/// Why a slot's index fits a `u32`: `alloc_with_uncollected`, the one place a
/// slot is pushed, refuses one whose index does not, so every index below
/// `slots.len()` does.
const SLOT_FITS: &str = "the heap admits only slot indices that fit a u32";

/// A slot carries its generation whether occupied or not, so that a handle
/// minted before a sweep cannot read the slot's next occupant.
#[derive(Clone)]
enum Slot {
    Free { generation: u32 },
    Live { object: Object, generation: u32 },
}

/// **The arena holds one of these per object**, so this is the number a
/// footprint claim is actually about -- `Body`'s own bound in `body.rs` is
/// the term that moves it. Measured at 96 across a change that took
/// `correxxt_num::Number` from 32 bytes to 40 without either width shifting.
const _: () = assert!(size_of::<Slot>() <= 96);

/// What a collection needs to know of a slot without reading it: most objects
/// are strings, and reading a slot is most of what one of them costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum Kind {
    /// Free, with the generation its next object gets.
    Free,
    /// Free since a sweep that left the slot as it was: it still holds the
    /// swept string, under that string's generation. [`Heap::next_free`] moves
    /// the generation on.
    Swept,
    /// Free, and never to be used again: its generations have run out.
    Retired,
    /// An object that owns no memory outside its slot and reaches nothing.
    Bare,
    /// An object that reaches nothing.
    Leaf,
    /// Any other object, or one that was written to since the last collection.
    Object,
}

impl Kind {
    #[inline]
    fn of(body: &Body) -> Kind {
        match body {
            Body::Text { bytes, num: None } if bytes.is_inline() => Kind::Bare,
            Body::Text { .. } | Body::Num { .. } => Kind::Leaf,
            _ => Kind::Object,
        }
    }
}

impl Slot {
    fn generation(&self) -> u32 {
        match self {
            Slot::Free { generation, .. } | Slot::Live { generation, .. } => *generation,
        }
    }
}

/// What one collection did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectStats {
    pub swept: usize,
    pub live: usize,
    /// Objects that were unreachable but define `UNINIT`. They have been kept
    /// alive so the finalizer does not observe a half-collected graph.
    pub pending_uninit: Vec<ObjRef>,
    /// The class objects this collection freed, as they were before their
    /// slots' generations moved on.
    pub freed_classes: Vec<ObjRef>,
    /// The root set's cells whose [`Body::Cell`] objects this collection
    /// freed, for [`RootSet::release_cells`].
    pub freed_cells: Vec<u32>,
    /// The [`Body::held_bytes`] of every object that survived.
    pub live_bytes: usize,
}

#[derive(Clone)]
pub struct Heap {
    slots: Vec<Slot>,
    /// Each slot's [`Kind`].
    kinds: Vec<Kind>,
    /// Where the search for the next free slot goes on.
    cursor: usize,
    /// How many slots from `cursor` on are free to use.
    free: usize,
    live: usize,
    marks: Vec<bool>,
    /// The slots this heap will never sweep, in allocation order.
    immortal: Vec<ObjRef>,
    /// Every handle [`Heap::set_uninit`] has flagged and no collection has
    /// since found gone or cleared.
    uninit: Vec<ObjRef>,
    /// How many times `collect` has run, ever. Exists for the
    /// collect-on-every-allocation mode: it has to *prove* it collected rather than merely claim to,
    /// and a caller that never sees this move above zero has not tested
    /// what it says it tested. Not reset by anything; a fresh count needs a
    /// fresh `Heap`.
    collections: u64,
    /// Body bytes charged by [`Heap::charge_body_bytes`] since the last
    /// collection.
    bytes_since: usize,
    /// The body bytes the last collection found live.
    live_bytes: usize,
    /// The body bytes every live object holds: the survivors' sum at the
    /// last collection, plus what was held and less what was released
    /// since. A debug build's collection checks it against the survivors.
    held_bytes: usize,
    /// The most body bytes held at once as of the last collection.
    peak_bytes: usize,
    /// The names `~objectName=` gave objects whose body has no field for
    /// one. Each collection drops the rows of objects it swept.
    names: crate::NameMap<ObjRef, Box<[u8]>>,
    #[cfg(feature = "sharing")]
    sharing: Sharing,
}

/// The sharing-fraction instrument: each slot's
/// object is tagged with the last activity that resolved it through
/// [`Heap::get`], [`Heap::get_mut`] or [`Heap::body_text`], or else made it.
#[cfg(feature = "sharing")]
#[derive(Default, Clone)]
struct Sharing {
    tags: Vec<std::cell::Cell<Tag>>,
    current: std::cell::Cell<u32>,
    /// While above zero, a resolution is not a touch.
    paused: std::cell::Cell<u32>,
    serials: u32,
    /// Whether objects made from here on are the program's.
    program: bool,
    /// Objects made, and of those touched by more than one activity, by
    /// whether the program made them.
    counts: std::cell::Cell<[SharingCount; 2]>,
}

/// One slot's tag.
#[cfg(feature = "sharing")]
#[derive(Copy, Clone)]
struct Tag {
    activity: u32,
    shared: bool,
    program: bool,
}

/// Objects made, and of those touched by more than one activity.
#[cfg(feature = "sharing")]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SharingCount {
    pub objects: u64,
    pub shared: u64,
}

/// The generation after `generation`, or `None` where it would overflow: such
/// a slot is retired, not reused, as wrapping would let a stale handle alias a
/// live object again, which is the whole reason the generation exists.
#[inline]
fn next_generation(generation: u32) -> Option<u32> {
    generation
        .checked_add(1)
        .filter(|&next| next <= crate::GENERATION_MAX)
}

/// What [`Heap::detached`] copies as it is, beside the bodies, which [`Body::detach`]'s module
/// checks.
#[cfg(sendable_refs)]
const _: fn(&Heap, &Object) = |heap, object| {
    fn sendable<T: Send>(_: &T) {}
    let Heap {
        // Each its generation, and its object below.
        slots: _,
        kinds,
        cursor,
        free,
        live,
        marks,
        immortal,
        uninit,
        collections,
        bytes_since,
        live_bytes,
        held_bytes,
        peak_bytes,
        names,
        #[cfg(feature = "sharing")]
        sharing,
    } = heap;
    sendable(kinds);
    sendable(cursor);
    sendable(free);
    sendable(live);
    sendable(marks);
    sendable(immortal);
    sendable(uninit);
    sendable(collections);
    sendable(bytes_since);
    sendable(live_bytes);
    sendable(held_bytes);
    sendable(peak_bytes);
    sendable(names);
    #[cfg(feature = "sharing")]
    sendable(sharing);
    let Object {
        behaviour,
        body: _,
        has_uninit,
        ready_for_uninit,
        watched,
        lent,
    } = object;
    sendable(behaviour);
    sendable(has_uninit);
    sendable(ready_for_uninit);
    sendable(watched);
    sendable(lent);
};

impl Heap {
    /// A copy that shares no `Rc` with this heap, or `None` where an object holds what a copy
    /// would share or what only one thread may use: an open stream, an address, or an
    /// extension's state.
    pub fn detached(&self) -> Option<Heap> {
        self.detached_for_instance(false, &[])
    }

    /// The empty-argument, completed bootstrap graph contains three special
    /// standard streams. They route through their own interpreter and own no
    /// descriptor; only the exact pristine states may be copied with it.
    pub fn detached_with_local_streams(&self) -> Option<Heap> {
        self.detached_for_instance(true, &[])
    }

    /// Detaches a heap for an interpreter that already owns `names`. The
    /// caller supplies only names local to the destination, never the
    /// template's. Reusing them preserves identity-based pool lookups.
    /// `local` admits the pristine streams of [`Self::detached_with_local_streams`].
    pub fn detached_for_instance(&self, local: bool, names: &[&Rc<[u8]>]) -> Option<Heap> {
        // Consecutive bootstrap objects often bind the same one or two
        // names. Keep two recent spellings for this copy only, without
        // building a dictionary or retaining names after detachment.
        let mut recent: [Option<Rc<[u8]>>; 2] = [None, None];
        let mut copy_name = |bytes: &[u8]| {
            for &name in names {
                if &**name == bytes {
                    return Rc::clone(name);
                }
            }
            for name in recent.iter().flatten() {
                if &**name == bytes {
                    return Rc::clone(name);
                }
            }
            let name = Rc::from(bytes);
            recent[1] = recent[0].take();
            recent[0] = Some(Rc::clone(&name));
            name
        };
        // Its other fields are checked above, in a build with `--cfg sendable_refs`.
        let mut copy = self.clone();
        let mut held_bytes = 0;
        for (source, slot) in self.slots.iter().zip(&mut copy.slots) {
            if let (Slot::Live { object: source, .. }, Slot::Live { object, .. }) = (source, slot) {
                if !object.body.detach(&source.body, local, &mut copy_name) {
                    return None;
                }
                // Cloning may shrink a body's reserved capacity. Count the
                // bytes held by the copy, not those held by the source.
                held_bytes += object.body.held_bytes();
            }
        }
        copy.held_bytes = held_bytes;
        Some(copy)
    }

    pub fn new() -> Self {
        Heap {
            slots: Vec::new(),
            kinds: Vec::new(),
            cursor: 0,
            free: 0,
            live: 0,
            marks: Vec::new(),
            immortal: Vec::new(),
            uninit: Vec::new(),
            collections: 0,
            bytes_since: 0,
            live_bytes: 0,
            held_bytes: 0,
            peak_bytes: 0,
            names: crate::NameMap::default(),
            #[cfg(feature = "sharing")]
            sharing: Sharing::default(),
        }
    }

    /// The name [`Heap::set_object_name`] gave `r`, if any.
    pub fn object_name(&self, r: ObjRef) -> Option<&[u8]> {
        if self.names.is_empty() {
            return None;
        }
        self.names.get(&r).map(|name| &name[..])
    }

    /// Names `r`, an object whose body has no field for a name.
    pub fn set_object_name(&mut self, r: ObjRef, name: &[u8]) {
        self.names.insert(r, name.into());
    }

    /// What each object takes in the arena, whatever its body holds outside
    /// it.
    pub const SLOT_BYTES: usize = size_of::<Slot>();

    pub fn slot_capacity(&self) -> usize {
        self.slots.len()
    }

    /// How many times `collect` has run against this heap. See the field's
    /// own doc comment.
    pub fn collections_performed(&self) -> u64 {
        self.collections
    }

    /// Records `bytes` of body allocated outside the slot toward the next
    /// collection, and answers the bytes charged since the last one. What a
    /// live object holds is recorded apart, by [`Heap::hold_body_bytes`].
    #[inline]
    pub fn charge_body_bytes(&mut self, bytes: usize) -> usize {
        self.bytes_since += bytes;
        self.bytes_since
    }

    /// Records `bytes` of body a live object holds outside its slot.
    #[inline]
    pub fn hold_body_bytes(&mut self, bytes: usize) {
        self.held_bytes += bytes;
    }

    /// Records that a live object no longer holds `bytes` of body outside
    /// its slot.
    #[inline]
    pub fn release_body_bytes(&mut self, bytes: usize) {
        debug_assert!(
            bytes <= self.held_bytes,
            "{bytes} body bytes released of {} held",
            self.held_bytes
        );
        self.held_bytes = self.held_bytes.saturating_sub(bytes);
    }

    /// Records that a live object's body went from holding `before` bytes
    /// outside its slot to holding `after`.
    #[inline]
    pub fn rehold_body_bytes(&mut self, before: usize, after: usize) {
        if after >= before {
            self.hold_body_bytes(after - before);
        } else {
            self.release_body_bytes(before - after);
        }
    }

    /// The most body bytes live objects can hold now: what the last
    /// collection found live plus everything charged since.
    pub fn body_bytes_bound(&self) -> usize {
        self.live_bytes.saturating_add(self.bytes_since)
    }

    /// The body bytes charged since the last collection.
    pub fn bytes_since(&self) -> usize {
        self.bytes_since
    }

    /// The most body bytes this heap has held at once: the bytes the last
    /// collection found live plus everything charged since, at its largest.
    /// An upper bound, since a body charged and dropped before a collection
    /// still counts.
    pub fn peak_body_bytes(&self) -> usize {
        self.peak_bytes.max(self.live_bytes + self.bytes_since)
    }

    /// Marks from the roots, then sweeps everything unmarked.
    pub fn collect(&mut self, roots: &RootSet) -> CollectStats {
        self.collect_with(roots, &mut |_, _| {})
    }

    /// [`Heap::collect`], with `class_refs` naming what a live class object
    /// keeps alive beyond its body: the class graph a caller keeps outside
    /// the heap, which holds a class's superclasses, mixins and metaclass by
    /// handle. It is called once for each marked [`Body::Class`] object, with
    /// that object's handle, and appends to the vector it is given.
    pub fn collect_with(
        &mut self,
        roots: &RootSet,
        class_refs: &mut dyn FnMut(ObjRef, &mut Vec<ObjRef>),
    ) -> CollectStats {
        self.collections += 1;
        self.marks.clear();
        // Resized every time: the heap grows between collections.
        self.marks.resize(self.slots.len(), false);

        // The caller's roots and this heap's own. See the `immortal` field for
        // why an interned constant is a root here rather than a slot range or
        // a flag.
        let mut work: Vec<ObjRef> = roots.iter().chain(self.immortal.iter().copied()).collect();
        let mut reached = Vec::new();
        // The marked weak references, gathered here rather than by a walk of
        // the arena afterwards. The mark loop visits each marked slot exactly
        // once -- that is what the `replace` below guarantees -- so this ends
        // up holding precisely the slots such a walk would have selected, at
        // the cost of one discriminant test per marked object instead of a
        // read of every slot in the table. Whether a *target* survived cannot
        // be decided here, so the decision waits for the loop to finish.
        let mut weak_marked: Vec<u32> = Vec::new();
        while let Some(r) = work.pop() {
            // An object that reaches nothing is marked without a look at its
            // slot.
            if let Decoded::Heap { slot, .. } = r.decode() {
                let slot = usize::cast_from(slot);
                if matches!(self.kinds.get(slot), Some(Kind::Bare | Kind::Leaf)) {
                    self.marks[slot] = true;
                    continue;
                }
            }
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            if std::mem::replace(&mut self.marks[slot], true) {
                continue; // already marked: this is what terminates cycles
            }
            let Slot::Live { object, .. } = &self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            self.kinds[slot] = Kind::of(&object.body);
            match &object.body {
                // A weak reference reaches nothing.
                Body::WeakRef(_) => weak_marked.push(u32::try_from(slot).expect(SLOT_FITS)),
                // A cell's value is in the root set, which `trace` cannot see.
                Body::Cell(cell, _) => work.extend(roots.cell_value(*cell)),
                body => {
                    reached.clear();
                    body.trace(&mut reached);
                    if let Body::Class { .. } = body {
                        class_refs(r, &mut reached);
                    }
                    work.extend(reached.iter().copied());
                }
            }
        }

        // Pass 1: clear weak references whose target did not survive.
        for slot in weak_marked {
            let slot = usize::cast_from(slot);
            let Slot::Live { object, .. } = &self.slots[slot] else {
                unreachable!("the mark loop only records live slots")
            };
            let Body::WeakRef(target) = object.body else {
                unreachable!("the mark loop only records weak references")
            };
            // "Dead" includes unresolvable: a target whose slot was already
            // freed, or whose generation has moved on, died in an earlier
            // cycle and its reference must still clear. A target carried in
            // the handle (an inline string or a small integer) is never
            // cleared, so a held one never clears.
            let target_alive = match target.decode() {
                Decoded::Heap { .. } => self.resolve(target).is_some_and(|t| self.marks[t]),
                _ => true,
            };
            if !target_alive {
                let Slot::Live { object, .. } = &mut self.slots[slot] else {
                    unreachable!()
                };
                object.body = Body::WeakRef(ObjRef::NIL);
            }
        }

        // Pass 2: resurrect unreachable objects that define UNINIT, marking
        // everything they reach so the finalizer never sees a half-collected
        // graph. They are reported, not swept; the caller clears the flag
        // once the finalizer has run, and the next collection takes them.
        let mut pending_uninit = Vec::new();
        let mut resurrect: Vec<ObjRef> = Vec::new();
        if !self.uninit.is_empty() {
            let mut registry = std::mem::take(&mut self.uninit);
            registry.retain(|&r| {
                let Some(slot) = self.resolve(r) else {
                    return false;
                };
                let Slot::Live { object, .. } = &self.slots[slot] else {
                    unreachable!("resolve rejects free slots")
                };
                if !object.has_uninit {
                    return false;
                }
                if !self.marks[slot] {
                    // Resurrected on every collection that finds it unreachable,
                    // because the flag is what keeps it alive; reported once,
                    // which is what the ready-for-uninit flag does.
                    if !object.ready_for_uninit {
                        pending_uninit.push(r);
                    }
                    resurrect.push(r);
                }
                true
            });
            self.uninit = registry;
        }
        for &r in &pending_uninit {
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            let Slot::Live { object, .. } = &mut self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            object.ready_for_uninit = true;
        }
        while let Some(r) = resurrect.pop() {
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            if std::mem::replace(&mut self.marks[slot], true) {
                continue;
            }
            let Slot::Live { object, .. } = &self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            reached.clear();
            object.body.trace(&mut reached);
            match object.body {
                Body::Cell(cell, _) => reached.extend(roots.cell_value(cell)),
                Body::Class { .. } => class_refs(r, &mut reached),
                _ => {}
            }
            resurrect.extend(reached.iter().copied());
        }

        let mut swept = 0;
        let mut freed_bytes = 0;
        let mut freed_classes = Vec::new();
        let mut freed_cells = Vec::new();
        debug_assert_eq!(self.marks.len(), self.slots.len(), "a slot has no mark");
        let mut live = self.live;
        let mut free = 0;
        for (slot, (kind, &marked)) in self.kinds.iter_mut().zip(&self.marks).enumerate() {
            if marked {
                continue;
            }
            match kind {
                Kind::Free | Kind::Swept => {
                    free += 1;
                    continue;
                }
                Kind::Retired => continue,
                // Nothing to drop, so the slot waits for its next object.
                Kind::Bare => {
                    *kind = Kind::Swept;
                    swept += 1;
                    live -= 1;
                    free += 1;
                    continue;
                }
                Kind::Leaf | Kind::Object => {}
            }
            let entry = &mut self.slots[slot];
            let Slot::Live { object, generation } = &*entry else {
                unreachable!("the slot's kind says it is live")
            };
            let generation = *generation;
            match &object.body {
                // Reported so the caller can drop the rows it keys by this
                // class. The handle is still the live one here; after the
                // assignment below its generation has moved on and it would
                // name nothing. `held_bytes` charges nothing for a Class
                // body, so this arm adds none to `freed_bytes`.
                Body::Class { .. } => {
                    debug_assert_eq!(
                        object.body.held_bytes(),
                        0,
                        "held_bytes charges bytes for a Class body"
                    );
                    freed_classes.push(ObjRef::heap(
                        u32::try_from(slot).expect(SLOT_FITS),
                        generation,
                    ));
                }
                Body::Cell(cell, _) => freed_cells.push(*cell),
                body => freed_bytes += body.held_bytes(),
            }
            swept += 1;
            live -= 1;
            *entry = Slot::Free {
                generation: match next_generation(generation) {
                    Some(next) => {
                        *kind = Kind::Free;
                        free += 1;
                        next
                    }
                    None => {
                        *kind = Kind::Retired;
                        generation
                    }
                },
            };
        }
        self.live = live;
        self.free = free;
        self.cursor = 0;
        self.release_body_bytes(freed_bytes);
        // The running figure less the freed bytes is the survivors' sum. A
        // charge site that missed `hold_body_bytes` or its release shows up
        // here.
        #[cfg(debug_assertions)]
        {
            let survivors: usize = self
                .live_objects()
                .map(|object| object.body.held_bytes())
                .sum();
            assert_eq!(
                survivors, self.held_bytes,
                "the survivors hold {survivors} body bytes, the running figure says {}",
                self.held_bytes
            );
        }
        if !self.names.is_empty() {
            self.prune_names();
        }
        self.peak_bytes = self.peak_body_bytes();
        self.live_bytes = self.held_bytes;
        self.bytes_since = 0;
        CollectStats {
            swept,
            live: self.live,
            pending_uninit,
            freed_classes,
            freed_cells,
            live_bytes: self.held_bytes,
        }
    }

    /// Drops the [`Heap::set_object_name`] rows of objects the sweep freed.
    #[cold]
    #[inline(never)]
    fn prune_names(&mut self) {
        let mut names = std::mem::take(&mut self.names);
        names.retain(|&r, _| self.resolve_checked(r).is_some());
        self.names = names;
    }

    /// Allocates `body` and holds the bytes it holds outside its slot.
    pub fn alloc(&mut self, body: Body) -> ObjRef {
        self.hold_body_bytes(body.held_bytes());
        self.alloc_with_uncollected(BehaviourId::OBJECT, body)
    }

    /// Allocates an object this heap will never sweep.
    pub fn mint_class(&mut self) -> ObjRef {
        self.alloc_immortal(BehaviourId::OBJECT, Body::Class { owned: Vec::new() })
    }

    /// Allocates an object this heap will never sweep, and holds the bytes
    /// its body holds outside its slot.
    pub fn alloc_immortal(&mut self, behaviour: BehaviourId, body: Body) -> ObjRef {
        self.hold_body_bytes(body.held_bytes());
        let handle = self.alloc_with_uncollected(behaviour, body);
        self.immortal.push(handle);
        handle
    }

    /// Records that `r`'s object defines `UNINIT`, so the collector
    /// resurrects and reports it rather than sweeping it. Answers whether the
    /// handle named a live object.
    pub fn set_uninit(&mut self, r: ObjRef) -> bool {
        let Some(slot) = self.resolve(r) else {
            return false;
        };
        let Slot::Live { object, .. } = &mut self.slots[slot] else {
            unreachable!("resolve rejects free slots")
        };
        if !object.has_uninit {
            object.has_uninit = true;
            self.uninit.push(r);
        }
        true
    }

    /// Every handle still flagged, oldest first, with the flag cleared and
    /// the registry emptied, for a caller running every pending finalizer.
    pub fn take_uninit_flagged(&mut self) -> Vec<ObjRef> {
        let registry = std::mem::take(&mut self.uninit);
        let mut flagged = Vec::new();
        for r in registry {
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            let Slot::Live { object, .. } = &mut self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            if object.has_uninit {
                object.has_uninit = false;
                object.ready_for_uninit = false;
                flagged.push(r);
            }
        }
        flagged
    }

    /// Undoes [`Heap::set_uninit`] for a batch, for the caller reporting that
    /// their finalizers have run. The next collection sweeps them like any
    /// other object.
    pub fn clear_uninit_all(&mut self, objects: &[ObjRef]) {
        for &r in objects {
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            let Slot::Live { object, .. } = &mut self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            object.has_uninit = false;
            object.ready_for_uninit = false;
        }
        let registry = std::mem::take(&mut self.uninit);
        self.uninit = registry
            .into_iter()
            .filter(|&r| {
                self.resolve(r).is_some_and(|slot| {
                    matches!(&self.slots[slot], Slot::Live { object, .. } if object.has_uninit)
                })
            })
            .collect();
    }

    /// How many objects this heap has interned as immortal.
    pub fn immortal_count(&self) -> usize {
        self.immortal.len()
    }

    /// Makes the objects among `values` that are interned as immortal ordinary
    /// ones again, which a collection sweeps once nothing reaches them. Looked
    /// for from the newest back, as what is released was mostly interned last.
    pub fn release_immortal(&mut self, mut values: Vec<ObjRef>) {
        values.retain(|value| matches!(value.decode(), Decoded::Heap { .. }));
        values.sort_unstable_by_key(|value| value.bits());
        values.dedup();
        let released = |handle: &ObjRef| {
            (values.binary_search_by_key(&handle.bits(), |value| value.bits())).is_ok()
        };
        let mut left = values.len();
        let mut from = self.immortal.len();
        while left > 0 && from > 0 {
            from -= 1;
            left -= usize::from(released(&self.immortal[from]));
        }
        let mut kept = from;
        for at in from..self.immortal.len() {
            let handle = self.immortal[at];
            if !released(&handle) {
                self.immortal[kept] = handle;
                kept += 1;
            }
        }
        self.immortal.truncate(kept);
    }

    /// Allocates without ever collecting, whatever else is enabled. The
    /// caller holds the bytes the body holds outside its slot
    /// ([`Heap::hold_body_bytes`]).
    #[inline]
    pub fn alloc_with_uncollected(&mut self, behaviour: BehaviourId, body: Body) -> ObjRef {
        self.live += 1;
        // **`Object` is built inside each arm rather than once above the
        // match**, so that the body lands in the slot it will live in instead
        // of being written to a stack temporary and copied. A slot is wide --
        // see this module's `size_of::<Slot>()` assertion -- and the copy is
        // its full width. Measured on the allocating benchmark axes.
        match self.next_free() {
            Some((slot, generation)) => {
                self.kinds[slot] = Kind::of(&body);
                // What is there owns nothing, so its drop glue has nothing to
                // find.
                std::mem::forget(std::mem::replace(
                    &mut self.slots[slot],
                    Slot::Live {
                        object: Object {
                            behaviour,
                            body,
                            has_uninit: false,
                            ready_for_uninit: false,
                            watched: false,
                            lent: false,
                        },
                        generation,
                    },
                ));
                let slot = u32::try_from(slot).expect(SLOT_FITS);
                #[cfg(feature = "sharing")]
                self.made(slot);
                ObjRef::heap(slot, generation)
            }
            None => {
                let slot = u32::try_from(self.slots.len()).expect("heap exceeds 2^32 slots");
                self.kinds.push(Kind::of(&body));
                self.slots.push(Slot::Live {
                    object: Object {
                        behaviour,
                        body,
                        has_uninit: false,
                        ready_for_uninit: false,
                        watched: false,
                        lent: false,
                    },
                    generation: 0,
                });
                #[cfg(feature = "sharing")]
                self.made(slot);
                ObjRef::heap(slot, 0)
            }
        }
    }

    /// Takes the next free slot and the generation its object gets, or `None`
    /// where every slot is in use.
    #[inline]
    fn next_free(&mut self) -> Option<(usize, u32)> {
        while self.free > 0 {
            // The slot after the last one taken is free as often as not.
            let mut slot = self.cursor;
            if self.kinds[slot] > Kind::Swept {
                slot += self.kinds[slot..]
                    .iter()
                    .position(|&kind| kind <= Kind::Swept)
                    .expect("`free` counts the free slots from here on");
            }
            self.cursor = slot + 1;
            self.free -= 1;
            let generation = self.slots[slot].generation();
            if self.kinds[slot] == Kind::Free {
                return Some((slot, generation));
            }
            if let Some(next) = next_generation(generation) {
                return Some((slot, next));
            }
            self.kinds[slot] = Kind::Retired;
            self.slots[slot] = Slot::Free { generation };
        }
        None
    }

    /// Resolves a handle, or `None` if it names no slot, a free slot, or a
    /// slot whose generation has moved on. A string swept with its slot left
    /// as it was still resolves until the slot is used again, so a handle that
    /// nothing kept alive goes through [`Heap::resolve_checked`].
    fn resolve(&self, r: ObjRef) -> Option<usize> {
        let Decoded::Heap { slot, generation } = r.decode() else {
            return None;
        };
        let slot = usize::cast_from(slot);
        let entry = self.slots.get(slot)?;
        let live = entry.generation() == generation && matches!(entry, Slot::Live { .. });
        debug_assert!(
            !live || self.kinds[slot] != Kind::Swept,
            "a string was read through a handle that did not keep it alive"
        );
        live.then_some(slot)
    }

    /// [`Heap::resolve`] for a handle whose object may have been collected.
    fn resolve_checked(&self, r: ObjRef) -> Option<usize> {
        let Decoded::Heap { slot, .. } = r.decode() else {
            return None;
        };
        if self.kinds.get(usize::cast_from(slot)) == Some(&Kind::Swept) {
            return None;
        }
        self.resolve(r)
    }

    /// Whether `r` names a live `Body::Stem`: one indexing and one match, and
    /// inlined, for a caller that asks it of every heap value it converts.
    /// The sharing instrument does not count it, as [`Heap::peek`].
    #[inline]
    pub fn is_live_stem(&self, r: ObjRef) -> bool {
        let Decoded::Heap { slot, generation } = r.decode() else {
            return false;
        };
        matches!(
            self.slots.get(usize::cast_from(slot)),
            Some(Slot::Live {
                object: Object {
                    body: Body::Stem { .. },
                    ..
                },
                generation: live,
            }) if *live == generation
        )
    }

    /// A live `Body::Text`'s bytes, and `None` for every other slot state and
    /// every other body -- one indexing and one match, where [`Heap::get`]
    /// followed by a body match is two of each. For a caller that reads the
    /// same handle many times over.
    pub fn body_text(&self, r: ObjRef) -> Option<&[u8]> {
        let Decoded::Heap { slot, generation } = r.decode() else {
            return None;
        };
        match self.slots.get(usize::cast_from(slot))? {
            Slot::Live {
                object:
                    Object {
                        body: Body::Text { bytes, .. },
                        ..
                    },
                generation: live,
            } if *live == generation => {
                #[cfg(feature = "sharing")]
                self.resolved(usize::cast_from(slot));
                Some(bytes.as_slice())
            }
            _ => None,
        }
    }

    /// The object `r` names, for a handle that something kept alive.
    /// [`Heap::peek`] answers whether one still names an object.
    pub fn get(&self, r: ObjRef) -> Option<&Object> {
        let slot = self.resolve(r)?;
        #[cfg(feature = "sharing")]
        self.resolved(slot);
        match &self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
        }
    }

    /// [`Heap::get`] for a walk of the interpreter's own tables rather than
    /// a program's resolution: the sharing instrument does not count it, and
    /// the object may have been collected.
    pub fn peek(&self, r: ObjRef) -> Option<&Object> {
        let slot = self.resolve_checked(r)?;
        match &self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
        }
    }

    /// [`Heap::get_mut`] for a walk of the interpreter's own tables, which
    /// the sharing instrument does not count, as [`Heap::peek`].
    pub fn peek_mut(&mut self, r: ObjRef) -> Option<&mut Object> {
        let slot = self.resolve(r)?;
        self.kinds[slot] = Kind::Object;
        match &mut self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
        }
    }

    /// The live object `r` names, for a caller that writes it. A caller that
    /// changes what the body holds outside its slot ([`Body::held_bytes`]),
    /// by growing, shrinking or replacing it, records the change with
    /// [`Heap::hold_body_bytes`], [`Heap::release_body_bytes`] or
    /// [`Heap::rehold_body_bytes`] before any step that can fail. The same
    /// holds for [`Heap::peek_mut`].
    pub fn get_mut(&mut self, r: ObjRef) -> Option<&mut Object> {
        let slot = self.resolve(r)?;
        self.kinds[slot] = Kind::Object;
        #[cfg(feature = "sharing")]
        self.resolved(slot);
        match &mut self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
        }
    }

    /// Takes note of what `r`'s body has become, once a caller of
    /// [`Heap::get_mut`] has written it, so that the next collection need not
    /// look. Leaving it out costs that look and nothing else.
    #[inline]
    pub fn written(&mut self, r: ObjRef) {
        if let Some(slot) = self.resolve(r)
            && let Slot::Live { object, .. } = &self.slots[slot]
        {
            self.kinds[slot] = Kind::of(&object.body);
        }
    }

    /// Whether `r` names a class object.
    pub fn is_class(&self, r: ObjRef) -> bool {
        matches!(
            self.get(r).map(|object| &object.body),
            Some(Body::Class { .. })
        )
    }

    /// Every live object, in slot order.
    pub fn live_objects(&self) -> impl Iterator<Item = &Object> {
        self.slots
            .iter()
            .zip(&self.kinds)
            .filter_map(|(slot, kind)| match slot {
                Slot::Live { object, .. } if *kind > Kind::Retired => Some(object),
                _ => None,
            })
    }

    /// Every live object, in slot order, to change.
    pub fn live_objects_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.slots
            .iter_mut()
            .zip(&self.kinds)
            .filter_map(|(slot, kind)| match slot {
                Slot::Live { object, .. } if *kind > Kind::Retired => Some(object),
                _ => None,
            })
    }

    pub fn live_count(&self) -> usize {
        self.live
    }

    /// Whether the next allocation would **grow** the arena rather than reuse
    /// a slot an earlier collection freed.
    pub fn will_grow(&self) -> bool {
        self.free == 0
    }

    /// A tag for a new activity, distinct from every earlier one and from
    /// the tag a new heap starts with.
    #[cfg(feature = "sharing")]
    pub fn sharing_tag(&mut self) -> u32 {
        self.sharing.serials += 1;
        self.sharing.serials
    }

    /// Resolves and makes objects as `tag` from here on.
    #[cfg(feature = "sharing")]
    pub fn share_as(&self, tag: u32) {
        self.sharing.current.set(tag);
    }

    /// Counts objects made from here on as the program's.
    #[cfg(feature = "sharing")]
    pub fn sharing_program_starts(&mut self) {
        self.sharing.program = true;
    }

    /// Stops counting resolutions as touches, for reads the program does not
    /// make, until a matching `sharing_pause(false)`; pauses nest.
    #[cfg(feature = "sharing")]
    pub fn sharing_pause(&self, paused: bool) {
        let depth = self.sharing.paused.get();
        self.sharing
            .paused
            .set(if paused { depth + 1 } else { depth - 1 });
    }

    /// The counts for objects made before [`Heap::sharing_program_starts`],
    /// and for those made after it.
    #[cfg(feature = "sharing")]
    pub fn sharing_counts(&self) -> [SharingCount; 2] {
        self.sharing.counts.get()
    }

    #[cfg(feature = "sharing")]
    fn made(&mut self, slot: u32) {
        let program = self.sharing.program;
        let tag = Tag {
            activity: self.sharing.current.get(),
            shared: false,
            program,
        };
        let slot = usize::cast_from(slot);
        if slot == self.sharing.tags.len() {
            self.sharing.tags.push(std::cell::Cell::new(tag));
        } else {
            self.sharing.tags[slot].set(tag);
        }
        let mut counts = self.sharing.counts.get();
        counts[usize::from(program)].objects += 1;
        self.sharing.counts.set(counts);
    }

    #[cfg(feature = "sharing")]
    fn resolved(&self, slot: usize) {
        let current = self.sharing.current.get();
        let cell = &self.sharing.tags[slot];
        let tag = cell.get();
        if tag.activity != current && self.sharing.paused.get() == 0 {
            if !tag.shared {
                let mut counts = self.sharing.counts.get();
                counts[usize::from(tag.program)].shared += 1;
                self.sharing.counts.set(counts);
            }
            cell.set(Tag {
                activity: current,
                shared: true,
                ..tag
            });
        }
    }
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod detached_tests {
    use std::rc::Rc;

    use super::*;
    use crate::{BehaviourHandle, NativeObject, NativeState, ScopePools};

    fn instance(pools: ScopePools, native: Option<NativeState>) -> Body {
        Body::Instance {
            class: ObjRef::NIL,
            behaviour: BehaviourHandle::new(0),
            name: None,
            pools,
            own: None,
            native: native.map(Box::new),
        }
    }

    #[test]
    fn a_detached_heap_reuses_names_only_within_the_copy() {
        let mut heap = Heap::new();
        let mut pools = ScopePools::new();
        for name in [b"A", b"B"] {
            pools.set(ObjRef::NIL, name, ObjRef::NIL);
        }
        let a = heap.alloc(instance(pools.clone(), None));
        let b = heap.alloc(instance(pools, None));
        let copy = heap.detached().unwrap();
        let other = heap.detached().unwrap();
        fn entries(heap: &Heap, key: ObjRef) -> &[crate::PoolEntry] {
            let Body::Instance { pools, .. } = &heap.get(key).unwrap().body else {
                panic!("missing instance");
            };
            pools.entries(ObjRef::NIL)
        }
        for i in 0..2 {
            let name = &entries(&copy, a)[i].name;
            assert!(Rc::ptr_eq(name, &entries(&copy, b)[i].name));
            assert!(!Rc::ptr_eq(name, &entries(&heap, a)[i].name));
            assert!(!Rc::ptr_eq(name, &entries(&other, a)[i].name));
        }
    }

    /// The two `Rc`s a heap object can hold are made anew, so that no thread counts another's.
    #[test]
    fn a_detached_heap_shares_no_rc() {
        let text: Rc<[u8]> = Rc::from(&b"a long string value"[..]);
        let mut pools = ScopePools::new();
        pools.set(ObjRef::NIL, b"NAME", ObjRef::NIL);
        let name = Rc::clone(&pools.entries(ObjRef::NIL)[0].name);
        let mut native = NativeObject::new(ObjRef::NIL, &b"native"[..]);
        native.set_shared_string_value(Rc::clone(&text));
        let mut heap = Heap::new();
        let holder = heap.alloc(instance(pools, None));
        let shown = heap.alloc(Body::Native(Box::new(native)));
        let before = (Rc::strong_count(&name), Rc::strong_count(&text));

        let copy = heap.detached().expect("nothing that stays on a thread");
        assert_eq!((Rc::strong_count(&name), Rc::strong_count(&text)), before);
        let Some(Body::Instance { pools, .. }) = copy.get(holder).map(|object| &object.body) else {
            panic!("the instance is gone");
        };
        assert_eq!(&*pools.entries(ObjRef::NIL)[0].name, b"NAME");
        let Some(Body::Native(native)) = copy.get(shown).map(|object| &object.body) else {
            panic!("the native object is gone");
        };
        assert_eq!(native.string_value(), &*text);
    }

    #[test]
    fn a_detached_hash_keeps_its_header_in_the_slot_and_owns_its_buffers() {
        use crate::{HashEntry, HashTable, SLOT_EMPTY};
        let mut heap = Heap::new();
        let table = HashTable {
            entries: vec![HashEntry::HOLE; 4].into_boxed_slice(),
            slots: vec![SLOT_EMPTY; 8].into_boxed_slice(),
            live: 0,
            used: 0,
        };
        let bytes = table.held_bytes();
        let store = heap.alloc(Body::Hash(table));
        let mut copy = heap.detached().unwrap();
        assert_eq!(copy.held_bytes, bytes);
        let Body::Hash(original) = &heap.get(store).unwrap().body else {
            panic!("missing hash store");
        };
        let Body::Hash(held) = &mut copy.get_mut(store).unwrap().body else {
            panic!("missing copied hash store");
        };
        assert_eq!(size_of_val(held), size_of::<HashTable>());
        held.entries[0].index = Some(ObjRef::NIL);
        held.slots[0] = 1;
        assert_eq!(original.entries[0], HashEntry::HOLE);
        assert_eq!(original.slots[0], SLOT_EMPTY);
    }

    #[test]
    fn detached_heaps_account_for_cloned_body_capacity() {
        let mut slots = Vec::with_capacity(64);
        slots.push(Some(ObjRef::NIL));
        let mut heap = Heap::new();
        let array = heap.alloc_immortal(BehaviourId::ARRAY, Body::array(slots));
        for mut copy in [
            heap.detached().unwrap(),
            heap.detached_with_local_streams().unwrap(),
        ] {
            assert_eq!(copy.held_bytes, copy.get(array).unwrap().body.held_bytes());
            copy.collect(&RootSet::new());
        }
    }

    #[test]
    fn a_heap_with_an_address_is_not_detached() {
        let mut heap = Heap::new();
        let address = NativeState::Pointer(std::ptr::null_mut());
        heap.alloc(instance(ScopePools::new(), Some(address)));
        assert!(heap.detached().is_none());
        assert!(heap.detached_with_local_streams().is_none());
    }

    fn ready_stdout() -> crate::StreamState {
        let mut stream = crate::StreamState::new(b"STDOUT".to_vec(), Box::from(&b"STDOUT"[..]));
        stream.local = true;
        stream.status = crate::StreamStatus::Ready;
        stream.standard = Some(crate::StandardStream::Out);
        stream
    }

    #[test]
    fn only_pristine_local_streams_are_detached_for_bootstrap() {
        use crate::{StandardStream, StreamStatus};
        fn state(heap: &Heap, reference: ObjRef) -> &crate::StreamState {
            let Body::Instance { native, .. } = &heap.get(reference).unwrap().body else {
                panic!("not an instance");
            };
            let Some(NativeState::Stream(stream)) = native.as_deref() else {
                panic!("not a stream");
            };
            stream
        }

        let canonical = ready_stdout();
        let cloned = canonical.clone();
        // Ordinary COPY must still be an unopened, nonlocal stream.
        assert!(!cloned.local);
        assert_eq!(cloned.status, StreamStatus::Unknown);

        let mut heap = Heap::new();
        let reference = heap.alloc(instance(
            ScopePools::new(),
            Some(NativeState::Stream(Box::new(canonical))),
        ));
        assert!(heap.detached().is_none());
        let mut copy = heap.detached_with_local_streams().unwrap();
        let held = state(&copy, reference);
        assert!(held.local);
        assert_eq!(held.status, StreamStatus::Ready);
        assert_eq!(held.standard, Some(StandardStream::Out));
        assert_eq!(held.name, b"STDOUT");
        assert!(held.open.is_none());
        let Body::Instance { native, .. } = &mut copy.get_mut(reference).unwrap().body else {
            panic!();
        };
        let Some(NativeState::Stream(stream)) = native.as_deref_mut() else {
            panic!();
        };
        stream.local = false;
        assert!(state(&heap, reference).local);
        assert!(copy.detached_with_local_streams().is_none());

        let changes: [fn(&mut crate::StreamState); 9] = [
            |s| s.handle = Some(StandardStream::Out),
            |s| s.descriptor = true,
            |s| s.status = StreamStatus::Unknown,
            |s| s.name = b"other".to_vec(),
            |s| s.qualified = Box::from(&b"other"[..]),
            |s| s.standard = None,
            |s| s.mode.read_only = true,
            |s| s.set_append_extent(23),
            |s| {
                let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
                s.open = Some(crate::OpenFile::new(file, 0, false, false));
            },
        ];
        for change in changes {
            let mut bad = ready_stdout();
            change(&mut bad);
            let mut heap = Heap::new();
            heap.alloc(instance(
                ScopePools::new(),
                Some(NativeState::Stream(Box::new(bad))),
            ));
            assert!(heap.detached_with_local_streams().is_none());
        }
    }
}

#[cfg(test)]
mod retire_tests {
    //! The retirement branch cannot be reached from the public API -- no test
    //! can allocate 2^30 times -- so it is exercised from inside the module,
    //! where the slot's generation can be forced directly.
    use super::*;
    use crate::bytes::Bytes;
    use crate::{Decoded, GENERATION_MAX, RootSet};

    #[test]
    fn a_slot_at_generation_max_is_retired_not_reused() {
        let mut heap = Heap::new();
        let roots = RootSet::new();
        let r = heap.alloc(Body::Text {
            bytes: Bytes::from_slice(b"old"),
            num: None,
        });
        let Decoded::Heap { slot, .. } = r.decode() else {
            panic!("heap handle")
        };
        if let Slot::Live { generation, .. } = &mut heap.slots[usize::cast_from(slot)] {
            *generation = GENERATION_MAX;
        }
        let stale = ObjRef::heap(slot, GENERATION_MAX);
        heap.collect(&roots);
        let next = heap.alloc(Body::Text {
            bytes: Bytes::from_slice(b"new"),
            num: None,
        });
        assert_eq!(
            heap.slot_capacity(),
            2,
            "the retired slot must not be reused"
        );
        assert!(heap.peek(stale).is_none(), "the stale handle still misses");
        assert!(heap.peek(next).is_some());
    }
}

#[cfg(test)]
mod body_text_tests {
    //! [`Heap::body_text`] is a shortcut through [`Heap::get`] and a body
    //! match, so every case is asserted against that pair rather than against
    //! a written-down expectation.
    use super::*;
    use crate::RootSet;
    use crate::bytes::Bytes;

    /// What the shortcut is a shortcut *for*, spelled out.
    fn the_long_way(heap: &Heap, r: ObjRef) -> Option<&[u8]> {
        match heap.get(r).map(|object| &object.body) {
            Some(Body::Text { bytes, .. }) => Some(bytes.as_slice()),
            _ => None,
        }
    }

    #[test]
    fn it_answers_what_get_and_a_body_match_answer() {
        let mut heap = Heap::new();
        let text = heap.alloc(Body::Text {
            bytes: Bytes::from_slice(b"a parse source"),
            num: None,
        });
        let other = heap.alloc(Body::WeakRef(ObjRef::NIL));
        for candidate in [text, other, ObjRef::NIL, ObjRef::inline_byte(b'x')] {
            assert_eq!(
                heap.body_text(candidate),
                the_long_way(&heap, candidate),
                "{candidate:?}"
            );
        }
        assert_eq!(heap.body_text(text), Some(&b"a parse source"[..]));
        assert_eq!(heap.body_text(other), None);

        // A swept slot **taken by a live `Body::Text` again**, which is the
        // state an unrooted parse source reaches and the one the shortcut has
        // to answer `None` for rather than the next occupant's bytes. Every
        // freed slot is refilled, because the free list hands them back in an
        // order this test does not get to choose.
        let capacity = heap.slot_capacity();
        heap.collect(&RootSet::new());
        let occupants: Vec<ObjRef> = (0..capacity)
            .map(|_| {
                heap.alloc(Body::Text {
                    bytes: Bytes::from_slice(b"the next occupant"),
                    num: None,
                })
            })
            .collect();
        assert_eq!(heap.slot_capacity(), capacity, "the slots were not reused");
        for occupant in occupants {
            assert_eq!(heap.body_text(occupant), Some(&b"the next occupant"[..]));
        }
        assert_eq!(heap.body_text(text), None, "a swept handle");
        assert_eq!(heap.body_text(text), the_long_way(&heap, text));
    }
}

#[cfg(test)]
mod body_bytes_tests {
    use super::*;
    use crate::RootSet;
    use crate::bytes::Bytes;

    fn text(heap: &mut Heap, len: usize) -> ObjRef {
        heap.charge_body_bytes(len);
        heap.alloc(Body::Text {
            bytes: Bytes::from_slice(&vec![b'x'; len]),
            num: None,
        })
    }

    /// The survivors' bytes include a resurrected `UNINIT` object's, and an
    /// inline body holds no bytes.
    #[test]
    fn a_collection_sums_the_survivors_body_bytes() {
        let mut heap = Heap::new();
        let mut roots = RootSet::new();
        let kept = text(&mut heap, 100);
        let _dead = text(&mut heap, 200);
        let finalized = text(&mut heap, 300);
        let inline = heap.alloc(Body::Text {
            bytes: Bytes::from_slice(b"short"),
            num: None,
        });
        roots.add_global("kept", kept);
        roots.add_global("inline", inline);
        assert!(heap.set_uninit(finalized));
        let stats = heap.collect(&roots);
        assert_eq!(stats.live_bytes, 400);
        assert_eq!(heap.peak_body_bytes(), 600);
        heap.charge_body_bytes(50);
        assert_eq!(heap.peak_body_bytes(), 600);
        heap.charge_body_bytes(500);
        assert_eq!(heap.peak_body_bytes(), 950);
    }
}

#[cfg(test)]
mod class_refs_tests {
    use super::*;
    use crate::RootSet;

    fn class(heap: &mut Heap) -> ObjRef {
        heap.alloc(Body::Class { owned: Vec::new() })
    }

    /// A class reached only through what `class_refs` names for a marked
    /// class survives, transitively, and goes once its holder does.
    #[test]
    fn a_class_named_only_by_a_live_class_survives_and_goes_with_it() {
        let mut heap = Heap::new();
        let mut roots = RootSet::new();
        let grand = class(&mut heap);
        let parent = class(&mut heap);
        let child = class(&mut heap);
        let stray = class(&mut heap);
        roots.add_global("child", child);
        let mut refs = |class: ObjRef, out: &mut Vec<ObjRef>| {
            if class == child {
                out.push(parent);
            } else if class == parent {
                out.push(grand);
            }
        };
        let stats = heap.collect_with(&roots, &mut refs);
        assert_eq!(stats.freed_classes, vec![stray]);
        for kept in [child, parent, grand] {
            assert!(heap.peek(kept).is_some());
        }

        // Without the holder, all three go.
        let roots = RootSet::new();
        let stats = heap.collect_with(&roots, &mut refs);
        assert_eq!(stats.freed_classes.len(), 3);
        // `collect` names nothing beyond the body, so a held class's parent
        // would go: what `collect_with` exists to prevent.
        let mut heap = Heap::new();
        let mut roots = RootSet::new();
        let parent = class(&mut heap);
        let child = class(&mut heap);
        roots.add_global("child", child);
        assert_eq!(heap.collect(&roots).freed_classes, vec![parent]);
    }
}

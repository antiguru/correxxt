//! The arena heap: a vector of slots addressed by generation-checked handles.

use crate::body::{BehaviourId, Body, Object};
use crate::roots::RootSet;
use crate::{Decoded, ObjRef};
use correxxt_cast::CastFrom;

/// Why a slot's index fits a `u32`: `alloc_with_uncollected`, the one place a
/// slot is pushed, refuses one whose index does not, so every index below
/// `slots.len()` does.
const SLOT_FITS: &str = "the heap admits only slot indices that fit a u32";

/// A slot carries its generation whether occupied or not, so that a handle
/// minted before a sweep cannot read the slot's next occupant.
enum Slot {
    Free { next: Option<u32>, generation: u32 },
    Live { object: Object, generation: u32 },
}

/// **The arena holds one of these per object**, so this is the number a
/// footprint claim is actually about -- `Body`'s own bound in `body.rs` is
/// the term that moves it. Measured at 96 across a change that took
/// `correxxt_num::Number` from 32 bytes to 40 without either width shifting.
const _: () = assert!(size_of::<Slot>() <= 96);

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

/// State carried between slices of the experimental marker.
#[derive(Default)]
struct Mark {
    work: Vec<ObjRef>,
    reached: Vec<ObjRef>,
    weak: Vec<u32>,
    // These bodies have edges stored outside the heap. Revisit the current
    // edges of the ones we have already scanned at the final safepoint.
    external: Vec<ObjRef>,
    // Keep writes out of the slice stack: repeatedly rewriting a wide
    // object must not keep putting its edges ahead of the original work.
    dirty: crate::NameMap<ObjRef, usize>,
    bytes: usize,
}

pub struct Heap {
    slots: Vec<Slot>,
    free_head: Option<u32>,
    live: usize,
    marks: Vec<bool>,
    incremental_mark: Option<Mark>,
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
    /// since. Only the debug build's check in [`Heap::collect`] uses its
    /// value: a release collection overwrites it unread.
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
#[derive(Default)]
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

impl Heap {
    pub fn new() -> Self {
        Heap {
            slots: Vec::new(),
            free_head: None,
            live: 0,
            marks: Vec::new(),
            incremental_mark: None,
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
        self.incremental_mark = None;
        self.reset_marks();
        let mut mark = Mark::default();
        self.seed_mark(roots, &mut mark);
        self.scan_mark::<false>(roots, class_refs, &mut mark, usize::MAX);
        self.sweep_mark(roots, class_refs, mark)
    }

    fn reset_marks(&mut self) {
        self.marks.clear();
        self.marks.resize(self.slots.len(), false);
    }

    fn seed_mark(&self, roots: &RootSet, mark: &mut Mark) {
        mark.work.extend(roots.iter());
        mark.work.extend(self.immortal.iter().copied());
    }

    /// Seed a new opt-in cycle. The caller is at a complete root safepoint.
    pub fn begin_incremental_mark(&mut self, roots: &RootSet) {
        debug_assert!(self.incremental_mark.is_none());
        self.reset_marks();
        let mut mark = Mark::default();
        self.seed_mark(roots, &mut mark);
        self.incremental_mark = Some(mark);
    }

    /// Advance an active cycle by at most `budget` worklist pops. A pop
    /// can still trace all the edges of a large body.
    pub fn incremental_mark_slice(
        &mut self,
        roots: &RootSet,
        class_refs: &mut dyn FnMut(ObjRef, &mut Vec<ObjRef>),
        budget: usize,
    ) -> bool {
        let mut mark = self.incremental_mark.take().expect("begin the cycle first");
        self.marks.resize(self.slots.len(), false);
        self.scan_mark::<true>(roots, class_refs, &mut mark, budget);
        let done = mark.work.is_empty();
        self.incremental_mark = Some(mark);
        done
    }

    /// Complete the closure against the current roots, then use the usual
    /// sweep. Weak reachability and UNINIT need an exact (not conservative)
    /// snapshot for this spike, so those cycles fall back to a fresh mark.
    pub fn finish_incremental_mark(
        &mut self,
        roots: &RootSet,
        class_refs: &mut dyn FnMut(ObjRef, &mut Vec<ObjRef>),
    ) -> CollectStats {
        let mut mark = self.incremental_mark.take().expect("begin the cycle first");
        if !self.uninit.is_empty() || !mark.weak.is_empty() {
            return self.collect_with(roots, class_refs);
        }
        self.marks.resize(self.slots.len(), false);
        self.seed_mark(roots, &mut mark);
        for (r, old_bytes) in std::mem::take(&mut mark.dirty) {
            let slot = self.resolve(r).expect("no slots reclaimed during marking");
            self.marks[slot] = false;
            mark.bytes -= old_bytes;
            mark.work.push(r);
        }
        for r in mark.external.drain(..) {
            match self.peek(r).map(|o| &o.body) {
                Some(Body::Cell(cell, _)) => mark.work.extend(roots.cell_value(*cell)),
                Some(Body::Class { .. }) => class_refs(r, &mut mark.work),
                _ => {}
            }
        }
        self.scan_mark::<true>(roots, class_refs, &mut mark, usize::MAX);
        if !mark.weak.is_empty() {
            return self.collect_with(roots, class_refs);
        }
        self.sweep_mark(roots, class_refs, mark)
    }

    pub fn incremental_mark_active(&self) -> bool {
        self.incremental_mark.is_some()
    }

    fn scan_mark<const INCREMENTAL: bool>(
        &mut self,
        roots: &RootSet,
        class_refs: &mut dyn FnMut(ObjRef, &mut Vec<ObjRef>),
        mark: &mut Mark,
        budget: usize,
    ) {
        for _ in 0..budget {
            let Some(r) = mark.work.pop() else {
                break;
            };
            let Some(slot) = self.resolve(r) else {
                continue;
            };
            if std::mem::replace(&mut self.marks[slot], true) {
                continue; // already marked: this is what terminates cycles
            }
            let Slot::Live { object, .. } = &self.slots[slot] else {
                unreachable!("resolve rejects free slots")
            };
            let held = match &object.body {
                // A string reaches nothing, so it skips the call to trace,
                // which costs more than reading the string's length.
                Body::Text { bytes, .. } => {
                    debug_assert_eq!(bytes.heap_len(), object.body.held_bytes());
                    bytes.heap_len()
                }
                // A weak reference reaches nothing and holds no bytes.
                Body::WeakRef(_) => {
                    mark.weak.push(u32::try_from(slot).expect(SLOT_FITS));
                    0
                }
                // A cell's value is in the root set, which `trace` cannot see.
                Body::Cell(cell, _) => {
                    if INCREMENTAL {
                        mark.external.push(r);
                    }
                    mark.work.extend(roots.cell_value(*cell));
                    0
                }
                body => {
                    mark.reached.clear();
                    body.trace(&mut mark.reached);
                    if let Body::Class { .. } = body {
                        if INCREMENTAL {
                            mark.external.push(r);
                        }
                        class_refs(r, &mut mark.reached);
                    }
                    mark.work.extend(mark.reached.iter().copied());
                    body.held_bytes()
                }
            };
            mark.bytes += held;
        }
    }

    fn sweep_mark(
        &mut self,
        roots: &RootSet,
        class_refs: &mut dyn FnMut(ObjRef, &mut Vec<ObjRef>),
        mark: Mark,
    ) -> CollectStats {
        self.collections += 1;
        let Mark {
            mut reached,
            weak: weak_marked,
            bytes: mut survivor_bytes,
            ..
        } = mark;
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
            // A resurrected body survives, so its bytes stay held.
            survivor_bytes += object.body.held_bytes();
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
        // The freed bodies' bytes, summed only to check the survivors' sum
        // against the running figure.
        #[cfg(debug_assertions)]
        let mut freed_bytes = 0;
        let mut freed_classes = Vec::new();
        let mut freed_cells = Vec::new();
        // Walked as one pass over the slots beside their marks, with the
        // free list's head and the live count in locals, so a slot costs no
        // bound check and no write back to `self` until the end.
        debug_assert_eq!(self.marks.len(), self.slots.len(), "a slot has no mark");
        let mut free_head = self.free_head;
        let mut live = self.live;
        for (slot, (entry, &marked)) in self.slots.iter_mut().zip(&self.marks).enumerate() {
            if marked {
                continue;
            }
            let Slot::Live { object, generation } = &*entry else {
                continue;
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
                _ => {
                    #[cfg(debug_assertions)]
                    {
                        freed_bytes += object.body.held_bytes();
                    }
                }
            }
            // **A string whose bytes are its own and which caches no number
            // owns nothing to free**, and most of what a sweep frees is such a
            // string: the intermediates of string work. Its slot is
            // overwritten without running `Body`'s drop glue, which would
            // only rediscover that, at a match over every variant per slot.
            let owns_nothing = matches!(
                &object.body,
                Body::Text { bytes, num: None } if bytes.is_inline()
            );
            swept += 1;
            live -= 1;
            // A slot whose generation would overflow is retired, not reused:
            // wrapping would let a stale handle alias a live object again,
            // which is the whole reason the generation exists.
            let free = match generation.checked_add(1) {
                Some(next) if next <= crate::GENERATION_MAX => {
                    let free = Slot::Free {
                        next: free_head,
                        generation: next,
                    };
                    free_head = Some(u32::try_from(slot).expect(SLOT_FITS));
                    free
                }
                _ => Slot::Free {
                    next: None,
                    generation,
                },
            };
            if owns_nothing {
                std::mem::forget(std::mem::replace(entry, free));
            } else {
                *entry = free;
            }
        }
        self.free_head = free_head;
        self.live = live;
        // The running figure less the freed bytes must equal the survivors'
        // sum. A charge site that missed `hold_body_bytes` or its release
        // shows up here.
        #[cfg(debug_assertions)]
        {
            self.release_body_bytes(freed_bytes);
            assert_eq!(
                survivor_bytes, self.held_bytes,
                "the survivors hold {survivor_bytes} body bytes, the running figure says {}",
                self.held_bytes
            );
        }
        if !self.names.is_empty() {
            self.prune_names();
        }
        self.held_bytes = survivor_bytes;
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
        let slots = &self.slots;
        self.names.retain(|r, _| {
            let Decoded::Heap { slot, generation } = r.decode() else {
                return false;
            };
            matches!(
                slots.get(usize::cast_from(slot)),
                Some(Slot::Live { generation: live, .. }) if *live == generation
            )
        });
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

    /// Makes each object `released` answers for among those interned since
    /// the [`Heap::immortal_count`] `from` an ordinary object again, which a
    /// collection sweeps once nothing reaches it.
    pub fn release_immortal(&mut self, from: usize, released: impl Fn(ObjRef) -> bool) {
        let from = from.min(self.immortal.len());
        let mut kept = from;
        for at in from..self.immortal.len() {
            let handle = self.immortal[at];
            if !released(handle) {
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
        match self.free_head {
            Some(slot) => {
                let Slot::Free { next, generation } = self.slots[usize::cast_from(slot)] else {
                    unreachable!("the free list only threads free slots")
                };
                self.free_head = next;
                self.slots[usize::cast_from(slot)] = Slot::Live {
                    object: Object {
                        behaviour,
                        body,
                        has_uninit: false,
                        ready_for_uninit: false,
                        watched: false,
                        lent: false,
                    },
                    generation,
                };
                #[cfg(feature = "sharing")]
                self.made(slot);
                ObjRef::heap(slot, generation)
            }
            None => {
                let slot = u32::try_from(self.slots.len()).expect("heap exceeds 2^32 slots");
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

    /// Resolves a handle, or `None` if it names no slot, a free slot, or a
    /// slot whose generation has moved on.
    fn resolve(&self, r: ObjRef) -> Option<usize> {
        let Decoded::Heap { slot, generation } = r.decode() else {
            return None;
        };
        let entry = self.slots.get(usize::cast_from(slot))?;
        (entry.generation() == generation && matches!(entry, Slot::Live { .. }))
            .then_some(usize::cast_from(slot))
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
    /// a program's resolution: the sharing instrument does not count it.
    pub fn peek(&self, r: ObjRef) -> Option<&Object> {
        let slot = self.resolve(r)?;
        match &self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
        }
    }

    /// A scanned object's outgoing edges and byte weight may both change.
    /// Record it once for the final rescan, before lending its mutable body.
    #[inline]
    fn dirty_mark(&mut self, r: ObjRef, slot: usize) {
        if let Some(mark) = &mut self.incremental_mark
            && self.marks.get(slot) == Some(&true)
        {
            mark.dirty.entry(r).or_insert_with(|| {
                let Slot::Live { object, .. } = &self.slots[slot] else {
                    unreachable!("resolve rejects free slots")
                };
                object.body.held_bytes()
            });
        }
    }

    /// [`Heap::get_mut`] for a walk of the interpreter's own tables, which
    /// the sharing instrument does not count, as [`Heap::peek`].
    pub fn peek_mut(&mut self, r: ObjRef) -> Option<&mut Object> {
        let slot = self.resolve(r)?;
        self.dirty_mark(r, slot);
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
        self.dirty_mark(r, slot);
        #[cfg(feature = "sharing")]
        self.resolved(slot);
        match &mut self.slots[slot] {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => unreachable!("resolve rejects free slots"),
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
        self.slots.iter().filter_map(|slot| match slot {
            Slot::Live { object, .. } => Some(object),
            Slot::Free { .. } => None,
        })
    }

    pub fn live_count(&self) -> usize {
        self.live
    }

    /// Whether the next allocation would **grow** the arena rather than reuse
    /// a slot an earlier collection freed.
    pub fn will_grow(&self) -> bool {
        self.free_head.is_none()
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
        assert!(heap.get(stale).is_none(), "the stale handle still misses");
        assert!(heap.get(next).is_some());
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

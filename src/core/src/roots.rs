use std::rc::Rc;

use crate::ObjRef;
use crate::frame::{FrameArena, FrameBlock};
use correxxt_cast::CastFrom;

/// One variable slot: a value, or unset.
///
/// With the `jit` feature its layout is fixed, because compiled code reads and
/// writes a slot in place (`correxxt`'s `jit::layout`): `repr(C)`, a word that
/// is `1` when the slot is set and the handle beside it. `ObjRef::NIL` is itself
/// a value (`x = .nil`), so unset cannot be a handle. Without the feature it is
/// the `Option` itself, which nothing outside this module reads in place.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[cfg(feature = "jit")]
#[repr(C)]
pub struct VarSlot {
    set: u64,
    value: ObjRef,
}

#[cfg(feature = "jit")]
impl VarSlot {
    pub const UNSET: VarSlot = VarSlot {
        set: 0,
        value: ObjRef::NIL,
    };

    #[inline(always)]
    pub fn of(value: Option<ObjRef>) -> VarSlot {
        match value {
            Some(value) => VarSlot { set: 1, value },
            None => VarSlot::UNSET,
        }
    }

    #[inline(always)]
    pub fn get(self) -> Option<ObjRef> {
        (self.set != 0).then_some(self.value)
    }

    /// Where `set` sits in a slot, for code that reads one in place.
    pub const SET_AT: usize = std::mem::offset_of!(VarSlot, set);
    /// Where `value` sits in a slot.
    pub const VALUE_AT: usize = std::mem::offset_of!(VarSlot, value);
}

/// See the `jit` form above.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[cfg(not(feature = "jit"))]
pub struct VarSlot(Option<ObjRef>);

#[cfg(not(feature = "jit"))]
impl VarSlot {
    pub const UNSET: VarSlot = VarSlot(None);

    #[inline(always)]
    pub fn of(value: Option<ObjRef>) -> VarSlot {
        VarSlot(value)
    }

    #[inline(always)]
    pub fn get(self) -> Option<ObjRef> {
        self.0
    }
}

/// A position in the temporary stack that a frame will unwind to.
#[derive(Copy, Clone, Debug)]
pub struct FrameId(usize);

/// A handle to one activation's segment of local-variable slots.
/// `push_slots`/`pop_slots` bracket its lifetime; `frame_slot`,
/// `set_frame_slot` and `grow_slots_of` address within it by an offset from
/// the segment's start, which only the segment's record holds.
///
/// `serial` is the activation's identity: [`RootSet::push_slots`] numbers
/// every segment it opens, across every activity, and the record keeps the
/// number, so a handle resolved against a record that is not its own
/// panics. `depth` is where that record sits in its activity's stack of
/// records.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SlotFrame {
    depth: usize,
    serial: u64,
}

/// One variable's storage, with any alias already followed: what
/// `PROCEDURE EXPOSE` and `USE ARG >name` bind a callee's slot *to*, and
/// what a `>name` reference names.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SlotRef(Target);

/// Where a [`SlotRef`] or an alias entry leads: an offset in one
/// activation's segment, or a cell.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Target {
    Slot { frame: SlotFrame, index: usize },
    Cell(CellRef),
}

/// One cell: the [`crate::Body::Cell`] object that keeps it, and the
/// incarnation of its storage that object owns.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct CellRef {
    object: ObjRef,
    index: u32,
    generation: u32,
}

/// The storage of one cell. `generation` moves on each time the cell's
/// object is collected, so a stale [`CellRef`] is refused rather than reading
/// whatever variable took the storage next.
#[derive(Copy, Clone, Debug)]
struct Cell {
    generation: u32,
    value: Option<ObjRef>,
}

impl SlotRef {
    /// The object that keeps this cell, for a variable a `>name` reference
    /// was taken to.
    pub fn cell(self) -> Option<ObjRef> {
        match self.0 {
            Target::Cell(cell) => Some(cell.object),
            Target::Slot { .. } => None,
        }
    }
}

/// One frame's alias entries, saved across a park by
/// [`ActivityRoots::take_frame_aliases`] and put back by
/// [`ActivityRoots::put_frame_aliases`].
pub struct FrameAliases(Vec<Option<Target>>);

/// Where one open frame's segment starts in `ActivityRoots::slots`, and whose
/// segment it is.
#[derive(Copy, Clone, Debug)]
struct Segment {
    start: usize,
    serial: u64,
}

/// Everything the collector starts from.
pub struct RootSet {
    /// By name; a name added again replaces its value.
    globals: crate::NameMap<String, ObjRef>,
    /// The value the last activation to end with one ended with, `.nil`
    /// before the first, which is no root: see [`RootSet::hold_ended_value`].
    ended_value: ObjRef,
    /// Storage for variables a `>name` reference has been taken to, outside
    /// every frame. A cell lives as long as its [`crate::Body::Cell`]
    /// object, which the collector reaches from what holds the cell.
    cells: Vec<Cell>,
    /// The indices of `cells` whose objects were collected.
    free_cells: Vec<u32>,
    /// The next [`SlotFrame::serial`].
    next_serial: u64,
    /// The running activity's roots.
    activity: ActivityRoots,
}

/// One activity's roots: its temporaries, register frames, slots and
/// parked values.
pub struct ActivityRoots {
    temps: Vec<ObjRef>,
    /// The driver's register frames.
    frames: Rc<FrameArena>,
    /// Local-variable slots for every open frame, one segment each, in push
    /// order: a frame's segment runs from its record's `start` to the next
    /// record's. `None` is an unassigned (or `DROP`ped) variable, not a
    /// missing one -- unlike `temps`, whose entries are always live values,
    /// a slot must be able to say "no value" without that colliding with
    /// `ObjRef::NIL`, which is itself a legal Rexx value (`x = .nil`).
    slots: Vec<VarSlot>,
    /// Parallel to a prefix of `slots`: `Some(target)` at position `p` means
    /// that slot is an **alias** for `target`, and every read and write
    /// addressed to it is served by `target` instead. `None`, or a position
    /// past the end, is a slot that is its own storage.
    aliases: Vec<Option<Target>>,
    /// One record per open frame, in push order, so a frame's `depth`
    /// indexes its own.
    segments: Vec<Segment>,
    /// The top record's `start`.
    top_start: usize,
    /// The top record's `serial` while no slot of the top frame is an alias,
    /// else `u64::MAX`, which no frame has: the one frame the fast accessors
    /// serve by `top_start` alone. An alias in a frame below does not take
    /// the top one off it.
    fast_serial: u64,
    /// The top record's `serial`, or `u64::MAX` with no frame open: the frame
    /// whose slots the accessors serve by `top_start` and a look at the one
    /// slot's alias entry, where the top frame holds an alias somewhere.
    top_serial: u64,
    /// How many entries of `aliases` are `Some`.
    alias_count: usize,
    /// Values an activation that is **not** on any stack still owns.
    parked: Vec<Option<Vec<ObjRef>>>,
    /// Indices of `parked` that are `None`, so a park after a release reuses
    /// an entry instead of extending the vector for the life of the process.
    parked_free: Vec<usize>,
}

/// A handle to one parked set of values, issued by [`ActivityRoots::park`] and spent
/// by [`ActivityRoots::release`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Parked(usize);

/// What a [`RootSet`] holds while no code runs.
#[derive(Clone)]
pub struct IdleRoots {
    globals: crate::NameMap<String, ObjRef>,
    ended_value: ObjRef,
    cells: Vec<Cell>,
    free_cells: Vec<u32>,
    next_serial: u64,
    temps: Vec<ObjRef>,
}

impl RootSet {
    /// Everything but the running activity's frames, which must be empty.
    pub fn idle(&self) -> IdleRoots {
        // Each field is named, so that a new one is decided on here.
        let RootSet {
            globals,
            ended_value,
            cells,
            free_cells,
            next_serial,
            activity,
        } = self;
        assert!(activity.iter().count() == activity.temps.len(), "code runs");
        IdleRoots {
            globals: globals.clone(),
            ended_value: *ended_value,
            cells: cells.clone(),
            free_cells: free_cells.clone(),
            next_serial: *next_serial,
            temps: activity.temps.clone(),
        }
    }

    /// Takes over `idle`.
    pub fn adopt(&mut self, idle: IdleRoots) {
        self.globals = idle.globals;
        self.ended_value = idle.ended_value;
        self.cells = idle.cells;
        self.free_cells = idle.free_cells;
        self.next_serial = idle.next_serial;
        self.activity.temps = idle.temps;
    }

    pub fn new() -> Self {
        RootSet {
            globals: crate::NameMap::default(),
            ended_value: ObjRef::NIL,
            cells: Vec::new(),
            free_cells: Vec::new(),
            next_serial: 0,
            activity: ActivityRoots::new(),
        }
    }

    pub fn add_global(&mut self, name: &str, value: ObjRef) {
        match self.globals.get_mut(name) {
            Some(held) => *held = value,
            None => {
                self.globals.insert(name.to_string(), value);
            }
        }
    }

    /// Holds `value`, replacing the value this held before: the root that
    /// carries an activation's `RETURN` or `EXIT` value past the frames that
    /// rooted it, written once per value-returning activation, so a slot of
    /// its own rather than a named global.
    #[inline]
    pub fn hold_ended_value(&mut self, value: ObjRef) {
        self.ended_value = value;
    }

    /// The name of every global root.
    pub fn global_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.globals.keys().map(String::as_str)
    }

    /// Drops the global root `name`, if there is one.
    pub fn remove_global(&mut self, name: &str) {
        self.globals.remove(name);
    }

    /// The running activity's roots.
    #[inline(always)]
    pub fn activity(&self) -> &ActivityRoots {
        &self.activity
    }

    /// The running activity's roots, mutably.
    #[inline(always)]
    pub fn activity_mut(&mut self) -> &mut ActivityRoots {
        &mut self.activity
    }

    /// Opens a new slot frame of `initial_len` unassigned slots in the
    /// running activity, for an activation entering with a plan of that many
    /// resolved names.
    pub fn push_slots(&mut self, initial_len: usize) -> SlotFrame {
        let serial = self.next_serial;
        self.next_serial += 1;
        self.activity.push_segment(initial_len, serial)
    }

    /// Reserves an empty cell for [`RootSet::promote`], and answers its
    /// index, which the [`crate::Body::Cell`] object that keeps it carries.
    pub fn new_cell(&mut self) -> u32 {
        match self.free_cells.pop() {
            Some(index) => index,
            None => {
                self.cells.push(Cell {
                    generation: 0,
                    value: None,
                });
                u32::try_from(self.cells.len() - 1).expect("fewer than 2^32 cells")
            }
        }
    }

    /// Moves slot `index` of `frame` into `cell`, a cell [`RootSet::new_cell`]
    /// reserved and `object` keeps, so that a reference to the variable
    /// survives the frame, and answers it.
    ///
    /// # Panics
    ///
    /// If the slot already resolves to a cell.
    pub fn promote(
        &mut self,
        frame: SlotFrame,
        index: usize,
        object: ObjRef,
        cell: u32,
    ) -> SlotRef {
        let Target::Slot { frame, index } = self.activity.resolve(frame, index) else {
            panic!("promote on a slot that already resolves to a cell");
        };
        let position = self.activity.position(frame, index);
        let storage = &mut self.cells[usize::cast_from(cell)];
        storage.value = std::mem::replace(&mut self.activity.slots[position], VarSlot::UNSET).get();
        let target = Target::Cell(CellRef {
            object,
            index: cell,
            generation: storage.generation,
        });
        self.activity.set_alias(position, target);
        SlotRef(target)
    }

    /// The value cell `cell` holds, for the collector, which marks it with
    /// the cell's object.
    pub fn cell_value(&self, cell: u32) -> Option<ObjRef> {
        self.cells[usize::cast_from(cell)].value
    }

    /// Empties the cells whose objects a collection freed, for reuse.
    pub fn release_cells(&mut self, freed: &[u32]) {
        for &cell in freed {
            let storage = &mut self.cells[usize::cast_from(cell)];
            storage.generation = storage.generation.wrapping_add(1);
            storage.value = None;
            self.free_cells.push(cell);
        }
    }

    /// Reads the storage `slot` names, `None` for an unassigned variable.
    pub fn slot_value(&self, slot: SlotRef) -> Option<ObjRef> {
        self.at(slot.0)
    }

    /// Writes the storage `slot` names.
    pub fn set_slot_value(&mut self, slot: SlotRef, value: ObjRef) {
        self.write(slot.0, Some(value));
    }

    /// Reads slot `index` within `frame`: `None` for an unassigned or
    /// `DROP`ped variable, which is a legal outcome and not an error.
    #[inline(always)]
    pub fn frame_slot(&self, frame: SlotFrame, index: usize) -> Option<ObjRef> {
        let activity = &self.activity;
        if frame.serial == activity.fast_serial {
            activity.debug_assert_top(frame);
            let position = activity.top_start + index;
            debug_assert!(
                activity.aliases.get(position).is_none_or(Option::is_none),
                "slot {position} redirects while the count says none does"
            );
            assert!(position < activity.slots.len());
            return activity.slots[position].get();
        }
        self.frame_slot_of(frame, index)
    }

    /// The slots of `frame` as one slice, when `frame` is the top frame and
    /// none of its slots is an alias: then slot `i` of `frame` is element
    /// `i`, which is what [`RootSet::frame_slot`] reads and
    /// [`RootSet::set_frame_slot`] writes.
    pub fn top_window(&mut self, frame: SlotFrame) -> Option<&mut [VarSlot]> {
        let activity = &mut self.activity;
        if frame.serial != activity.fast_serial {
            return None;
        }
        let end = activity.end_of(frame);
        activity.slots.get_mut(activity.top_start..end)
    }

    /// [`RootSet::frame_slot`] for a frame that need not be the top one.
    #[cold]
    #[inline(never)]
    pub fn frame_slot_of(&self, frame: SlotFrame, index: usize) -> Option<ObjRef> {
        let activity = &self.activity;
        let position = activity.top_start + index;
        if activity.unaliased_top(frame, position) {
            activity.debug_assert_top(frame);
            return activity.slots[position].get();
        }
        self.at(activity.resolve(frame, index))
    }

    /// Writes slot `index` within `frame`.
    #[inline(always)]
    pub fn set_frame_slot(&mut self, frame: SlotFrame, index: usize, value: ObjRef) {
        let activity = &mut self.activity;
        if frame.serial == activity.fast_serial {
            activity.debug_assert_top(frame);
            let position = activity.top_start + index;
            debug_assert!(
                activity.aliases.get(position).is_none_or(Option::is_none),
                "slot {position} redirects while the count says none does"
            );
            assert!(position < activity.slots.len());
            activity.slots[position] = VarSlot::of(Some(value));
            return;
        }
        self.set_frame_slot_of(frame, index, value);
    }

    /// [`RootSet::set_frame_slot`] for a frame that need not be the top one.
    #[cold]
    #[inline(never)]
    pub fn set_frame_slot_of(&mut self, frame: SlotFrame, index: usize, value: ObjRef) {
        let activity = &mut self.activity;
        let position = activity.top_start + index;
        if activity.unaliased_top(frame, position) {
            activity.debug_assert_top(frame);
            activity.slots[position] = VarSlot::of(Some(value));
            return;
        }
        let target = self.activity.resolve(frame, index);
        self.write(target, Some(value));
    }

    /// Returns slot `index` within `frame` to the unset state, which is what
    /// `DROP` on a simple variable does.
    /// ```text
    /// a = 5     ; drop a ; say a   ->  A                 (unset: derived name)
    /// x = .nil            ; say x  ->  The NIL object    (`.nil` is a value)
    /// y = .nil  ; drop y  ; say y  ->  Y                 (unset, not NIL)
    /// ```
    #[inline(always)]
    pub fn clear_frame_slot(&mut self, frame: SlotFrame, index: usize) {
        let activity = &mut self.activity;
        if frame.serial == activity.fast_serial {
            activity.debug_assert_top(frame);
            let position = activity.top_start + index;
            assert!(position < activity.slots.len());
            activity.slots[position] = VarSlot::UNSET;
            return;
        }
        self.clear_frame_slot_of(frame, index);
    }

    /// [`RootSet::clear_frame_slot`] for a frame that need not be the top
    /// one.
    #[cold]
    #[inline(never)]
    pub fn clear_frame_slot_of(&mut self, frame: SlotFrame, index: usize) {
        let activity = &mut self.activity;
        let position = activity.top_start + index;
        if activity.unaliased_top(frame, position) {
            activity.debug_assert_top(frame);
            activity.slots[position] = VarSlot::UNSET;
            return;
        }
        let target = self.activity.resolve(frame, index);
        self.write(target, None);
    }

    /// The storage `cell` names.
    ///
    /// # Panics
    ///
    /// If the cell's object was collected: whatever held `cell` was not
    /// traced.
    #[inline(always)]
    fn cell(&self, cell: CellRef) -> &Cell {
        let storage = &self.cells[usize::cast_from(cell.index)];
        assert_eq!(
            storage.generation, cell.generation,
            "a variable's cell {cell:?} was collected while something still held it"
        );
        storage
    }

    /// Reads the storage `target` names: a frame's slot, or a cell.
    #[inline(always)]
    fn at(&self, target: Target) -> Option<ObjRef> {
        match target {
            Target::Slot { frame, index } => {
                self.activity.slots[self.activity.position(frame, index)].get()
            }
            Target::Cell(cell) => self.cell(cell).value,
        }
    }

    /// [`RootSet::at`]'s write, to the same storage.
    #[inline(always)]
    fn write(&mut self, target: Target, value: Option<ObjRef>) {
        match target {
            Target::Slot { frame, index } => {
                let position = self.activity.position(frame, index);
                self.activity.slots[position] = VarSlot::of(value);
            }
            Target::Cell(cell) => {
                self.cell(cell);
                self.cells[usize::cast_from(cell.index)].value = value;
            }
        }
    }

    /// Yields globals, temps, every live register, every assigned slot and
    /// every cell an alias names, across every currently active frame -- a
    /// popped frame's slots are already gone, truncated out of `slots` by
    /// `pop_slots`, so nothing here needs to filter them out again by frame.
    pub fn iter(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.globals
            .values()
            .copied()
            .chain((self.ended_value != ObjRef::NIL).then_some(self.ended_value))
            .chain(self.activity.iter())
    }
}

impl ActivityRoots {
    pub fn new() -> Self {
        ActivityRoots {
            temps: Vec::new(),
            frames: Rc::new(FrameArena::new(FrameBlock::DEFAULT)),
            slots: Vec::new(),
            aliases: Vec::new(),
            segments: Vec::new(),
            top_start: 0,
            fast_serial: u64::MAX,
            top_serial: u64::MAX,
            alias_count: 0,
            parked: Vec::new(),
            parked_free: Vec::new(),
        }
    }

    /// Roots `values` until the handle is spent, independently of every stack
    /// in this type.
    pub fn park(&mut self, values: Vec<ObjRef>) -> Parked {
        match self.parked_free.pop() {
            Some(index) => {
                self.parked[index] = Some(values);
                Parked(index)
            }
            None => {
                self.parked.push(Some(values));
                Parked(self.parked.len() - 1)
            }
        }
    }

    /// Drops what `parked` was rooting.
    pub fn release(&mut self, parked: Parked) {
        assert!(
            self.parked[parked.0].take().is_some(),
            "release on a parked entry that was already released"
        );
        self.parked_free.push(parked.0);
    }

    /// Answers what `parked` was rooting, which it roots no longer.
    pub fn take_parked(&mut self, parked: Parked) -> Vec<ObjRef> {
        let values = self.parked[parked.0]
            .take()
            .expect("take_parked on a parked entry that was already released");
        self.parked_free.push(parked.0);
        values
    }

    /// How many parked entries are currently rooting anything.
    pub fn live_parked(&self) -> usize {
        self.parked.iter().flatten().count()
    }

    /// Marks the current top of the temporaries stack, to be handed back to
    /// `pop_frame`. Mutates nothing, so an unpopped `FrameId` costs nothing on
    /// its own.
    pub fn push_frame(&mut self) -> FrameId {
        FrameId(self.temps.len())
    }

    /// Discards every temporary pushed since `frame` was taken.
    ///
    /// Every clause ends here, most with nothing to discard. Those write no
    /// length: the next clause reads it, and would wait for the write.
    #[inline(always)]
    pub fn pop_frame(&mut self, frame: FrameId) {
        if self.temps.len() > frame.0 {
            self.temps.truncate(frame.0);
        }
    }

    pub fn push_temp(&mut self, value: ObjRef) {
        self.temps.push(value);
    }

    /// Pops the top temporary if it is `value` and sits at or above `floor`,
    /// a length [`ActivityRoots::temps_len`] answered.
    pub fn pop_temp_above(&mut self, floor: usize, value: ObjRef) -> bool {
        let popped = self.temps.len() > floor && self.temps.last() == Some(&value);
        if popped {
            self.temps.pop();
        }
        popped
    }

    /// Discards every temporary above `length`, a length
    /// [`ActivityRoots::temps_len`] answered.
    pub fn truncate_temps(&mut self, length: usize) {
        self.temps.truncate(length);
    }

    /// The register frame arena, whose frames are roots while reserved. A
    /// frame borrows the handle this answers, not `self`.
    pub fn frames(&self) -> Rc<FrameArena> {
        Rc::clone(&self.frames)
    }

    /// Replaces the register frame arena with an empty one of `size`.
    ///
    /// # Panics
    ///
    /// If the current arena has ever reserved a frame or is held elsewhere.
    pub fn set_frame_block(&mut self, size: FrameBlock) {
        assert!(
            self.frames.blocks() == 0 && Rc::strong_count(&self.frames) == 1,
            "the frame block size is set before the first frame"
        );
        self.frames = Rc::new(FrameArena::new(size));
    }

    /// The register frame arena, for another activity to adopt, where it has
    /// exactly one allocation (pool callers also bound its actual capacity),
    /// no frame reserved ([`FrameArena::is_idle`], which counts a
    /// parked frame and a frame of length 0) and no other handle, so that no
    /// `RegFrame` borrows it; this activity is left an empty arena of the
    /// same size.
    pub fn take_idle_frames(&mut self) -> Option<FrameArena> {
        let frames = &self.frames;
        if frames.blocks() != 1 || !frames.is_idle() || Rc::strong_count(frames) != 1 {
            return None;
        }
        let empty = Rc::new(FrameArena::new(frames.size()));
        Rc::into_inner(std::mem::replace(&mut self.frames, empty))
    }

    /// Replaces the register frame arena with `arena`, which
    /// [`ActivityRoots::take_idle_frames`] answered. Like
    /// [`ActivityRoots::set_frame_block`], it sets the block size, to
    /// `arena`'s.
    ///
    /// # Panics
    ///
    /// If the current arena has ever reserved a frame or is held elsewhere,
    /// or `arena` has a frame reserved or other than one block.
    pub fn adopt_frames(&mut self, arena: FrameArena) {
        assert!(
            self.frames.blocks() == 0 && Rc::strong_count(&self.frames) == 1,
            "an arena is adopted before the first frame"
        );
        assert!(arena.is_idle(), "an adopted arena has no frame reserved");
        assert_eq!(arena.blocks(), 1, "an adopted arena has one block");
        self.frames = Rc::new(arena);
    }

    /// How many temporaries are currently rooted.
    pub fn temps_len(&self) -> usize {
        self.temps.len()
    }

    /// How many temporaries the stack has room for: at least the most it has
    /// held at once, which a test reads after a run as its high-water mark.
    pub fn temps_capacity(&self) -> usize {
        self.temps.capacity()
    }

    /// Opens a segment of `initial_len` unassigned slots for the frame
    /// numbered `serial`.
    fn push_segment(&mut self, initial_len: usize, serial: u64) -> SlotFrame {
        let start = self.slots.len();
        self.slots.resize(start + initial_len, VarSlot::UNSET);
        let depth = self.segments.len();
        self.segments.push(Segment { start, serial });
        self.top_start = start;
        self.refresh_fast_serial();
        SlotFrame { depth, serial }
    }

    /// `frame`'s record.
    ///
    /// # Panics
    ///
    /// If `frame` is closed, or its depth now holds another frame's record.
    #[inline(always)]
    fn segment(&self, frame: SlotFrame) -> Segment {
        let segment = self.segments[frame.depth];
        assert_eq!(
            segment.serial, frame.serial,
            "slot frame {frame:?} resolved against another frame's record"
        );
        segment
    }

    /// Where `frame`'s segment ends.
    fn end_of(&self, frame: SlotFrame) -> usize {
        self.segments
            .get(frame.depth + 1)
            .map_or(self.slots.len(), |next| next.start)
    }

    /// The position in `slots` of slot `index` of `frame`.
    #[inline(always)]
    fn position(&self, frame: SlotFrame, index: usize) -> usize {
        let position = self.segment(frame).start + index;
        debug_assert!(
            position < self.end_of(frame),
            "slot {index} is past the end of {frame:?}"
        );
        position
    }

    #[inline(always)]
    fn debug_assert_top(&self, frame: SlotFrame) {
        debug_assert!(
            self.segments.len() == frame.depth + 1 && self.segment(frame).start == self.top_start,
            "the cached top record disagrees with {frame:?}'s"
        );
    }

    /// How many slot frames are currently open.
    pub fn live_frames(&self) -> usize {
        self.segments.len()
    }

    /// How many slots `frame` currently holds, its own growth included.
    pub fn frame_len(&self, frame: SlotFrame) -> usize {
        self.end_of(frame) - self.segment(frame).start
    }

    /// `frame`'s alias entries, as far as `aliases` reaches into its segment.
    fn aliases_of(&self, frame: SlotFrame) -> &[Option<Target>] {
        let end = self.end_of(frame).min(self.aliases.len());
        let start = self.segment(frame).start.min(end);
        &self.aliases[start..end]
    }

    /// How many of `frame`'s slots are aliases for storage somewhere else.
    pub fn frame_aliases(&self, frame: SlotFrame) -> usize {
        self.aliases_of(frame)
            .iter()
            .flatten()
            .filter(|target| matches!(target, Target::Slot { .. }))
            .count()
    }

    /// Closes `frame`, releasing its slots. Frames nest like any stack, so
    /// this must be the top one.
    pub fn pop_slots(&mut self, frame: SlotFrame) {
        assert_eq!(
            self.segments.len(),
            frame.depth + 1,
            "pop_slots on a frame that is not the top one"
        );
        let start = self.segment(frame).start;
        self.segments.pop();
        self.top_start = self.segments.last().map_or(0, |below| below.start);
        self.slots.truncate(start);
        if self.aliases.len() > start {
            let dropped = self.aliases[start..].iter().flatten().count();
            self.alias_count -= dropped;
            self.aliases.truncate(start);
        }
        self.refresh_fast_serial();
    }

    /// Moves `frame`, the top one, to the top of `to` with its serial kept,
    /// and answers its handle there.
    ///
    /// # Panics
    ///
    /// If `frame` is not the top one, or one of its slots aliases a slot.
    pub fn move_frame(&mut self, frame: SlotFrame, to: &mut ActivityRoots) -> SlotFrame {
        assert_eq!(
            self.segments.len(),
            frame.depth + 1,
            "move_frame on a frame that is not the top one"
        );
        assert_eq!(
            self.frame_aliases(frame),
            0,
            "a moved frame aliases a slot its old record addresses"
        );
        let start = self.segment(frame).start;
        let moved = to.push_segment(0, frame.serial);
        to.slots.extend_from_slice(&self.slots[start..]);
        let aliases = self.take_frame_aliases(frame);
        to.put_frame_aliases(moved, &aliases);
        self.pop_slots(frame);
        moved
    }

    /// The storage slot `index` of `frame` finally resolves to.
    pub fn slot_ref(&self, frame: SlotFrame, index: usize) -> SlotRef {
        SlotRef(self.resolve(frame, index))
    }

    /// Copies out `frame`'s alias entries, for a caller that is about to
    /// release the frame and re-push it later.
    pub fn take_frame_aliases(&self, frame: SlotFrame) -> FrameAliases {
        FrameAliases(self.aliases_of(frame).to_vec())
    }

    /// Puts back what [`ActivityRoots::take_frame_aliases`] copied out, into a
    /// frame pushed at the same length.
    pub fn put_frame_aliases(&mut self, frame: SlotFrame, saved: &FrameAliases) {
        for (index, entry) in saved.0.iter().enumerate() {
            if let Some(target) = *entry {
                let position = self.position(frame, index);
                self.set_alias(position, target);
            }
        }
    }

    /// Makes slot `index` of `frame` an alias for `target`: every later
    /// read and write addressed to it is served by `target`'s storage
    /// instead of its own.
    pub fn alias_slot(&mut self, frame: SlotFrame, index: usize, target: SlotRef) {
        let position = self.position(frame, index);
        self.set_alias(position, target.0);
    }

    fn set_alias(&mut self, position: usize, target: Target) {
        if self.aliases.len() <= position {
            self.aliases.resize(position + 1, None);
        }
        if self.aliases[position].replace(target).is_none() {
            self.alias_count += 1;
            self.refresh_fast_serial();
        }
    }

    /// Recomputes `fast_serial` and `top_serial` from the top record and the
    /// alias entries from its start on.
    fn refresh_fast_serial(&mut self) {
        self.top_serial = self.segments.last().map_or(u64::MAX, |top| top.serial);
        let top_aliases = self.alias_count != 0
            && self
                .aliases
                .get(self.top_start..)
                .is_some_and(|tail| tail.iter().any(Option::is_some));
        self.fast_serial = if top_aliases {
            u64::MAX
        } else {
            self.top_serial
        };
    }

    /// Whether slot `position` of the top frame is its own storage, for an
    /// accessor that has found `frame` is the top one but holds an alias.
    #[inline(always)]
    fn unaliased_top(&self, frame: SlotFrame, position: usize) -> bool {
        frame.serial == self.top_serial && self.aliases.get(position).is_none_or(Option::is_none)
    }

    /// `frame`'s slot `index`, following an alias if one is in force. The
    /// one place the redirect is applied, so that
    /// `frame_slot`/`set_frame_slot`/`clear_frame_slot` cannot come apart on
    /// it.
    fn resolve(&self, frame: SlotFrame, index: usize) -> Target {
        if self.alias_count == 0 {
            debug_assert!(
                self.aliases_of(frame).iter().all(Option::is_none),
                "{frame:?} redirects while the count says nothing does"
            );
            return Target::Slot { frame, index };
        }
        self.resolve_aliased(frame, index)
    }

    /// [`ActivityRoots::resolve`]'s slow half, for a caller that has already found
    /// an alias may be in force.
    #[inline(always)]
    fn resolve_aliased(&self, frame: SlotFrame, index: usize) -> Target {
        let mut at = Target::Slot { frame, index };
        while let Target::Slot { frame, index } = at {
            let position = self.position(frame, index);
            let Some(Some(target)) = self.aliases.get(position).copied() else {
                break;
            };
            debug_assert!(
                match target {
                    Target::Slot {
                        frame: to,
                        index: to_index,
                    } => (to.depth, to_index) < (frame.depth, index),
                    Target::Cell(_) => true,
                },
                "alias at {at:?} points at {target:?}, which does not descend"
            );
            at = target;
        }
        at
    }

    /// Grows `frame` by `n` slots, for names its plan never saw -- `DROP (v)`
    /// naming its target at run time, measured: `v = 'X'; x = 1; drop (v);
    /// say x` prints `X`, so a name resolving to no existing slot must be
    /// able to allocate one. Returns the first new slot's index within
    /// `frame`.
    ///
    /// `frame` need not be the top one: the frames above it keep their
    /// offsets and their records move.
    pub fn grow_slots_of(&mut self, frame: SlotFrame, n: usize) -> usize {
        let start = self.segment(frame).start;
        let end = self.end_of(frame);
        self.slots
            .splice(end..end, std::iter::repeat_n(VarSlot::UNSET, n));
        if self.aliases.len() > end {
            self.aliases.splice(end..end, std::iter::repeat_n(None, n));
        }
        for above in &mut self.segments[frame.depth + 1..] {
            above.start += n;
        }
        self.top_start = self.segments.last().map_or(0, |top| top.start);
        end - start
    }

    /// Yields this activity's temps, live registers, assigned slots, the
    /// cells its aliases name, and parked values.
    pub fn iter(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.temps
            .iter()
            .copied()
            .chain(self.frames.iter())
            .chain(self.slots.iter().filter_map(|s| s.get()))
            .chain(self.aliases.iter().filter_map(|alias| match alias {
                Some(Target::Cell(cell)) => Some(cell.object),
                _ => None,
            }))
            .chain(self.parked.iter().flatten().flatten().copied())
    }
}

impl Default for RootSet {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for ActivityRoots {
    fn default() -> Self {
        Self::new()
    }
}

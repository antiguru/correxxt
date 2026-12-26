//! Register frames carved from blocks that never move while their arena
//! lives. Each activity owns one arena (D-U4).
//!
//! Memory safety is local to this module, independently of IR validation
//! and the caller's release order:
//!
//! 1. Each block owns a nonzero zeroed allocation of its recorded capacity,
//!    freed only by the arena's Drop. Replaced blocks remain allocated too,
//!    because a copied RegFrame may still borrow their storage.
//! 2. reserve checks the entire frame fits before constructing its slice;
//!    unpark checks the current used length and the requested length. An
//!    empty slice may start one past the end of its block.
//! 3. RegFrame holds a borrowed slice of Cell; get/set use safe slice
//!    indexing, checking the bounds in all builds. Every ObjRef bit pattern
//!    is valid. as_ptr exposes a raw pointer, not a safe unchecked access.
//! 4. RegFrame's slice borrows the arena, so it cannot outlive the allocation.
//! 5. iter clamps each used length to the actual block capacity.
//!
//! LIFO is still a logical invariant, not a safety precondition. Incorrect
//! release or park order may lose roots, but cannot widen an allocation or
//! unchecked access. In particular, release's wrapping subtraction is
//! checked again on reserve/unpark, and no block is freed on replacement.

// The invariant above is the whole argument for this `unsafe`.
#![allow(unsafe_code)]

use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::cell::{Cell, RefCell, UnsafeCell};
use std::ptr::NonNull;

use correxxt_cast::CastTruncate;

use crate::ObjRef;

/// Initial block capacity in cells, validated when built. Later blocks may
/// grow; a frame larger than the initial capacity gets enough cells to fit.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FrameBlock(usize);

impl FrameBlock {
    /// The smallest accepted size.
    pub const MIN: usize = 1;
    /// The largest accepted size.
    pub const MAX: usize = 1 << 24;
    /// The initial capacity the interpreter uses unless an embedding picks another.
    pub const DEFAULT: FrameBlock = FrameBlock(1 << 9);

    /// An initial capacity of `cells`, or `None` outside `MIN..=MAX`.
    pub fn new(cells: usize) -> Option<FrameBlock> {
        (Self::MIN..=Self::MAX)
            .contains(&cells)
            .then_some(FrameBlock(cells))
    }

    pub fn cells(self) -> usize {
        self.0
    }
}

impl Default for FrameBlock {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One activation's register frame, usable while its arena is borrowed.
///
/// A frame cannot be held by a `'static` value, which every heap `Body` is:
///
/// ```compile_fail,E0597
/// use correxxt_core::{FrameArena, FrameBlock};
/// fn keep(_: Box<dyn std::any::Any>) {}
/// let arena = FrameArena::new(FrameBlock::DEFAULT);
/// keep(Box::new(arena.reserve(1)));
/// ```
///
/// nor sent to another thread:
///
/// ```compile_fail,E0277
/// use correxxt_core::{FrameArena, FrameBlock};
/// fn require_send<T: Send>(_: T) {}
/// let arena = FrameArena::new(FrameBlock::DEFAULT);
/// require_send(arena.reserve(1));
/// ```
///
/// while a register's value, an `ObjRef`, can be:
///
/// ```
/// use correxxt_core::{FrameArena, FrameBlock};
/// fn keep(_: Box<dyn std::any::Any>) {}
/// let arena = FrameArena::new(FrameBlock::DEFAULT);
/// let frame = arena.reserve(1);
/// keep(Box::new(frame.get(0)));
/// arena.release(frame);
/// ```
#[derive(Copy, Clone)]
pub struct RegFrame<'a> {
    cells: &'a [Cell<ObjRef>],
    /// Whether reserving this frame opened its block.
    opened: bool,
}

impl std::fmt::Debug for RegFrame<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegFrame")
            .field("base", &self.cells.as_ptr())
            .field("len", &self.cells.len())
            .field("opened", &self.opened)
            .finish()
    }
}

impl RegFrame<'_> {
    /// Reads register `index`.
    #[inline(always)]
    pub fn get(self, index: u16) -> ObjRef {
        self.cells
            .get(usize::from(index))
            .expect("register index outside frame")
            .get()
    }

    /// Writes register `index`.
    #[inline(always)]
    pub fn set(self, index: u16, value: ObjRef) {
        self.cells
            .get(usize::from(index))
            .expect("register index outside frame")
            .set(value);
    }

    /// Writes [`ObjRef::NIL`] to every register from `from` to the end.
    #[inline(always)]
    pub fn clear_from(self, from: u16) {
        for cell in self.cells.iter().skip(usize::from(from)) {
            cell.set(ObjRef::NIL);
        }
    }

    /// The address of register 0. Registers are consecutive `ObjRef`s, so
    /// register `i` is at `i` elements past it, for `i < len`; the address
    /// stays valid for as long as this frame's arena lives (property 1).
    /// It must not be dereferenced for an empty frame.
    pub fn as_ptr(self) -> *mut ObjRef {
        // Cell<T> is layout-compatible with UnsafeCell<T>. Derive the raw
        // pointer from the entire slice, not a reference to its first cell:
        // the JIT may access any register within the frame.
        UnsafeCell::raw_get(self.cells.as_ptr().cast())
    }

    /// How many registers this frame holds.
    pub fn len(self) -> u16 {
        // reserve and unpark construct the slice with a u16 length.
        u16::cast_truncate(self.cells.len())
    }

    pub fn is_empty(self) -> bool {
        self.cells.is_empty()
    }
}

/// A reserved frame held where a [`RegFrame`]'s borrow cannot be: the most
/// recently reserved live frame when [`FrameArena::park`] took it, and again
/// when [`FrameArena::unpark`] gives it back.
#[derive(Debug)]
pub struct ParkedFrame {
    len: u16,
    opened: bool,
}

#[derive(Clone, Copy)]
struct Block {
    base: NonNull<Cell<ObjRef>>,
    cells: usize,
}

impl Block {
    fn layout(cells: usize) -> Layout {
        Layout::array::<Cell<ObjRef>>(cells).expect("MAX keeps the layout in range")
    }

    fn allocate(cells: usize) -> Option<Self> {
        let layout = Self::layout(cells);
        // SAFETY: capacities are nonzero and bounded by FrameBlock::MAX.
        let base = NonNull::new(unsafe { alloc_zeroed(layout) }.cast())?;
        Some(Self { base, cells })
    }
}

/// The stack of live register frames, reserved and released in LIFO order.
///
/// A frame cannot outlive the arena it came from:
///
/// ```compile_fail,E0597
/// use correxxt_core::{FrameArena, FrameBlock};
/// let escaped = {
///     let arena = FrameArena::new(FrameBlock::DEFAULT);
///     arena.reserve(1)
/// };
/// escaped.get(0);
/// ```
///
/// while the same use inside the arena's scope compiles:
///
/// ```
/// use correxxt_core::{FrameArena, FrameBlock};
/// let arena = FrameArena::new(FrameBlock::DEFAULT);
/// let frame = arena.reserve(1);
/// assert_eq!(frame.get(0), correxxt_core::ObjRef::NIL);
/// arena.release(frame);
/// ```
pub struct FrameArena {
    size: FrameBlock,
    /// One reusable block per stack depth.
    blocks: RefCell<Vec<Block>>,
    /// Replaced blocks still borrowed by potentially copied frames.
    retired: RefCell<Vec<Block>>,
    /// The used length of each block below `current`, saved when it was left.
    tops: RefCell<Vec<usize>>,
    current: Cell<usize>,
    /// `blocks[current]`, dangling before the first block.
    block: Cell<Block>,
    /// The used length of `block`; usize::MAX while idle.
    top: Cell<usize>,
    /// Whether a frame is reserved: set when a frame opens the first block,
    /// cleared when that frame is released. A frame of length 0 at the start
    /// of the first block leaves `current` and `top` as no frame does, so
    /// only this tells the two apart.
    entered: Cell<bool>,
}

impl FrameArena {
    pub fn new(size: FrameBlock) -> Self {
        FrameArena {
            size,
            blocks: RefCell::new(Vec::new()),
            retired: RefCell::new(Vec::new()),
            tops: RefCell::new(Vec::new()),
            current: Cell::new(0),
            block: Cell::new(Block {
                base: NonNull::dangling(),
                cells: 0,
            }),
            top: Cell::new(usize::MAX),
            entered: Cell::new(false),
        }
    }

    pub fn size(&self) -> FrameBlock {
        self.size
    }

    /// Carves a frame of `len` registers, all [`ObjRef::NIL`].
    #[inline]
    pub fn reserve(&self, len: u16) -> RegFrame<'_> {
        let mut start = self.top.get();
        let length = usize::from(len);
        let opened = !self.entered.get()
            || start
                .checked_add(length)
                .is_none_or(|end| end > self.block.get().cells);
        if opened {
            start = self.open_block(length);
        }
        // SAFETY: the complete frame fits in an arena-owned live allocation
        // (properties 1-2). The slice's borrow cannot outlive the arena.
        let cells = unsafe {
            std::slice::from_raw_parts(self.block.get().base.as_ptr().add(start), length)
        };
        for cell in cells {
            cell.set(ObjRef::NIL);
        }
        self.top.set(start + length);
        RegFrame { cells, opened }
    }

    /// Moves to the next block, or to the first when no frame is reserved,
    /// allocating it the first time, and answers the offset the new frame
    /// starts at.
    #[cold]
    #[inline(never)]
    fn open_block(&self, len: usize) -> usize {
        let mut blocks = self.blocks.borrow_mut();
        if self.entered.replace(true) {
            self.tops.borrow_mut().push(self.top.get());
            self.current.set(self.current.get() + 1);
        }
        let depth = self.current.get();
        if blocks.get(depth).is_none_or(|block| block.cells < len) {
            // Grow later blocks geometrically up to the former 512 KiB payload
            // (or the embedding's larger initial capacity). A repeated call
            // across a boundary reuses its block.
            let growth_cap = self.size.0.max(1 << 16);
            let previous = depth
                .checked_sub(1)
                .map_or(self.size.0, |i| (blocks[i].cells * 2).min(growth_cap));
            let replaced = blocks
                .get(depth)
                .map_or(0, |b| (b.cells * 2).min(growth_cap));
            let cells = previous.max(replaced).max(len);
            let block =
                Block::allocate(cells).unwrap_or_else(|| handle_alloc_error(Block::layout(cells)));
            if depth == blocks.len() {
                blocks.push(block);
            } else {
                self.retired
                    .borrow_mut()
                    .push(std::mem::replace(&mut blocks[depth], block));
            }
        }
        self.block.set(blocks[depth]);
        self.top.set(0);
        0
    }

    /// Allocates the initial block if there is none. Returns false where
    /// the allocator refuses it. Larger frames may need another allocation.
    pub fn try_allocate_first(&self) -> bool {
        let mut blocks = self.blocks.borrow_mut();
        if !blocks.is_empty() {
            return true;
        }
        let Some(block) = Block::allocate(self.size.0) else {
            return false;
        };
        blocks.push(block);
        true
    }

    /// Releases `frame`, which must be the most recently reserved live one.
    #[inline]
    pub fn release(&self, frame: RegFrame<'_>) {
        let start = self.top.get().wrapping_sub(frame.cells.len());
        debug_assert!(
            self.entered.get()
                && self.top.get() >= frame.cells.len()
                && std::ptr::eq(
                    frame.cells.as_ptr(),
                    self.block.get().base.as_ptr().wrapping_add(start)
                ),
            "frame arena released out of order"
        );
        self.top.set(start);
        if frame.opened {
            self.close_block();
        }
    }

    /// Parks `frame`, which must be the most recently reserved live one; it
    /// stays reserved.
    #[inline]
    pub fn park(&self, frame: RegFrame<'_>) -> ParkedFrame {
        debug_assert!(
            std::ptr::eq(
                frame.cells.as_ptr().wrapping_add(frame.cells.len()),
                self.block.get().base.as_ptr().wrapping_add(self.top.get())
            ),
            "frame arena parked a frame that is not the most recent"
        );
        ParkedFrame {
            len: frame.len(),
            opened: frame.opened,
        }
    }

    /// The frame `parked` names, which must again be the most recently
    /// reserved live one.
    ///
    /// # Panics
    ///
    /// If the most recent frame cannot be `parked`'s, by length or offset.
    #[inline]
    pub fn unpark(&self, parked: ParkedFrame) -> RegFrame<'_> {
        let start = self.top.get().wrapping_sub(usize::from(parked.len));
        assert!(
            self.entered.get()
                && self.top.get() >= usize::from(parked.len)
                && self.top.get() <= self.block.get().cells,
            "frame arena unparked a frame that is not the most recent"
        );
        RegFrame {
            // SAFETY: the complete frame fits as checked above (property 2)
            // and its allocation lives at least as long as the arena.
            cells: unsafe {
                std::slice::from_raw_parts(
                    self.block.get().base.as_ptr().add(start),
                    usize::from(parked.len),
                )
            },
            opened: parked.opened,
        }
    }

    #[cold]
    #[inline(never)]
    fn close_block(&self) {
        // The first block's opener leaves that block current, and the next
        // frame opens it again.
        if let Some(top) = self.tops.borrow_mut().pop() {
            self.current.set(self.current.get() - 1);
            self.block.set(self.blocks.borrow()[self.current.get()]);
            self.top.set(top);
        } else {
            self.entered.set(false);
            self.top.set(usize::MAX);
        }
    }

    /// How many blocks remain allocated, including any replaced blocks.
    pub fn blocks(&self) -> usize {
        self.blocks.borrow().len() + self.retired.borrow().len()
    }

    /// Total allocated register cells, including inactive and replaced blocks.
    pub fn allocated_cells(&self) -> usize {
        self.blocks
            .borrow()
            .iter()
            .chain(self.retired.borrow().iter())
            .map(|block| block.cells)
            .fold(0, usize::saturating_add)
    }

    /// Whether no frame is reserved, of any length: the state a new arena is
    /// in, apart from the blocks it keeps.
    ///
    /// Such an arena can serve another activity as a new one would. Every
    /// cell still holds an `ObjRef` bit pattern (property 1, and a cell is
    /// only ever written an `ObjRef`), and `reserve` writes
    /// [`ObjRef::NIL`] to every register it hands out, so a value left in a
    /// cell is neither a root (`iter` walks only reserved frames) nor any
    /// register's starting value.
    pub fn is_idle(&self) -> bool {
        !self.entered.get()
    }

    /// Every register of every live frame.
    pub fn iter(&self) -> impl Iterator<Item = ObjRef> + '_ {
        let live = if !self.entered.get() {
            0
        } else {
            self.current.get() + 1
        };
        (0..live).flat_map(move |index| {
            let block = self.blocks.borrow()[index];
            let used = if index == self.current.get() {
                self.top.get()
            } else {
                self.tops.borrow()[index]
            }
            .min(block.cells);
            // SAFETY: `used <= block.cells` (property 5), the block's length,
            // and the block lives as long as `self` (property 1). The cells are
            // `Cell`s, so this shared slice cannot alias a `&mut`.
            let cells = unsafe { std::slice::from_raw_parts(block.base.as_ptr(), used) };
            cells.iter().map(Cell::get)
        })
    }
}

impl Drop for FrameArena {
    fn drop(&mut self) {
        for block in self
            .blocks
            .get_mut()
            .drain(..)
            .chain(self.retired.get_mut().drain(..))
        {
            // SAFETY: recorded layout matches allocation, and no RegFrame
            // borrowing self can still exist (property 4).
            unsafe { dealloc(block.base.as_ptr().cast(), Block::layout(block.cells)) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameArena, FrameBlock, ParkedFrame};
    use crate::ObjRef;

    fn offset(arena: &FrameArena, frame: super::RegFrame<'_>) -> usize {
        (frame.cells.as_ptr().addr() - arena.block.get().base.as_ptr().addr())
            / std::mem::size_of::<std::cell::Cell<ObjRef>>()
    }

    #[test]
    fn every_frame_starts_inside_its_blocks_admitted_range() {
        for cells in [1, 3, 64] {
            let arena = FrameArena::new(FrameBlock::new(cells).expect("in range"));
            let mut frames = Vec::new();
            for len in [0, 2, 5, 1, 2, 0, 7, 3].iter().cycle().take(40) {
                let frame = arena.reserve(*len);
                assert!(offset(&arena, frame) + usize::from(*len) <= arena.block.get().cells);
                frames.push(frame);
            }
            while let Some(frame) = frames.pop() {
                arena.release(frame);
            }
        }
    }

    #[test]
    fn a_frame_larger_than_the_block_holds_every_register() {
        let arena = FrameArena::new(FrameBlock::new(1).expect("in range"));
        let small = arena.reserve(1);
        let big = arena.reserve(u16::MAX);
        let value = ObjRef::small_int(7).expect("small");
        big.set(u16::MAX - 1, value);
        small.set(0, value);
        assert_eq!(big.get(u16::MAX - 1), value);
        assert_eq!(arena.iter().filter(|v| *v == value).count(), 2);
        assert_eq!(arena.blocks(), 2);
        assert_eq!(offset(&arena, big), 0);
        assert_eq!(arena.allocated_cells(), 1 + usize::from(u16::MAX));
        arena.release(big);
        arena.release(small);
        assert_eq!(arena.iter().count(), 0);
    }

    #[test]
    fn frames_spill_into_new_blocks_and_come_back() {
        let arena = FrameArena::new(FrameBlock::new(10).expect("in range"));
        let value = ObjRef::small_int(3).expect("small");
        let mut frames = Vec::new();
        for _ in 0..20 {
            let frame = arena.reserve(4);
            frame.set(3, value);
            frames.push(frame);
        }
        assert!(arena.blocks() > 2);
        assert_eq!(arena.iter().filter(|v| *v == value).count(), 20);
        while let Some(frame) = frames.pop() {
            assert_eq!(frame.get(3), value);
            arena.release(frame);
        }
        assert_eq!(arena.iter().count(), 0);
        let again = arena.reserve(2);
        assert_eq!(offset(&arena, again), 0);
        assert_eq!(again.get(1), ObjRef::NIL);
        arena.release(again);
    }

    #[test]
    fn empty_frames_nest_across_a_block_boundary() {
        let arena = FrameArena::new(FrameBlock::new(1).expect("in range"));
        let outer = arena.reserve(2);
        let opener = arena.reserve(0);
        let inner = arena.reserve(0);
        let held = arena.reserve(1);
        held.set(0, ObjRef::small_int(1).expect("small"));
        arena.release(held);
        arena.release(inner);
        arena.release(opener);
        outer.set(1, ObjRef::small_int(2).expect("small"));
        assert_eq!(arena.iter().count(), 2);
        arena.release(outer);
        assert_eq!(arena.iter().count(), 0);
    }

    #[test]
    fn a_parked_frame_comes_back_with_its_registers_across_a_block_boundary() {
        let arena = FrameArena::new(FrameBlock::new(3).expect("in range"));
        let value = ObjRef::small_int(9).expect("small");
        let outer = arena.reserve(4);
        outer.set(1, value);
        let parked = arena.park(outer);
        let spilled = arena.reserve(5);
        assert_eq!(arena.blocks(), 2);
        assert_eq!(arena.iter().filter(|v| *v == value).count(), 1);
        arena.release(spilled);
        let back = arena.unpark(parked);
        assert_eq!(back.get(1), value);
        assert_eq!(offset(&arena, back), 0);
        arena.release(back);
        assert_eq!(arena.iter().count(), 0);
    }

    #[test]
    fn an_arena_is_idle_only_with_no_frame_reserved_in_any_block() {
        let arena = FrameArena::new(FrameBlock::new(2).expect("in range"));
        assert!(arena.is_idle());
        let opener = arena.reserve(0);
        assert!(!arena.is_idle());
        arena.release(opener);
        assert!(arena.is_idle());
        arena.release(arena.reserve(1));
        let empty = arena.reserve(0);
        assert_eq!((arena.current.get(), arena.top.get()), (0, 0));
        assert!(!arena.is_idle());
        arena.release(empty);
        assert!(arena.is_idle());
        let outer = arena.reserve(2);
        assert!(!arena.is_idle());
        let spilled = arena.reserve(1);
        let inner = arena.reserve(1);
        assert_eq!(arena.blocks(), 2);
        arena.release(inner);
        arena.release(spilled);
        assert!(!arena.is_idle());
        arena.release(outer);
        assert!(arena.is_idle());
        let held = arena.reserve(3);
        let empty = arena.reserve(0);
        assert_eq!(arena.top.get(), 3);
        assert!(!arena.is_idle());
        arena.release(empty);
        arena.release(held);
        assert!(arena.is_idle());
    }

    #[test]
    #[should_panic(expected = "frame arena unparked a frame that is not the most recent")]
    fn unparking_under_a_shorter_top_is_refused() {
        let arena = FrameArena::new(FrameBlock::new(3).expect("in range"));
        let parked = arena.park(arena.reserve(2));
        let first = arena.unpark(parked);
        arena.release(first);
        let short = arena.reserve(1);
        let _ = arena.unpark(ParkedFrame {
            len: 2,
            opened: false,
        });
        arena.release(short);
    }

    #[test]
    fn ordinary_activity_allocates_only_the_initial_payload() {
        let arena = FrameArena::new(FrameBlock::DEFAULT);
        assert!(arena.try_allocate_first());
        assert_eq!(arena.allocated_cells(), 512);
        let frame = arena.reserve(4);
        assert_eq!(arena.allocated_cells(), 512);
        arena.release(frame);
    }

    #[test]
    fn crossing_a_boundary_reuses_a_sufficient_block() {
        let arena = FrameArena::new(FrameBlock::new(4).unwrap());
        let outer = arena.reserve(3);
        for _ in 0..100 {
            let inner = arena.reserve(2);
            assert_eq!(offset(&arena, inner), 0);
            arena.release(inner);
        }
        assert_eq!(arena.blocks(), 2);
        assert_eq!(arena.allocated_cells(), 12);
        arena.release(outer);
    }

    #[test]
    fn replacing_a_block_keeps_copied_frame_pointers_valid() {
        let arena = FrameArena::new(FrameBlock::new(2).unwrap());
        let old = arena.reserve(2);
        let value = ObjRef::small_int(7).unwrap();
        old.set(1, value);
        arena.release(old);
        let large = arena.reserve(7);
        assert_eq!(old.get(1), value);
        assert_eq!(large.get(1), ObjRef::NIL);
        assert_eq!(arena.allocated_cells(), 9);
        assert_eq!(arena.blocks(), 2);
        assert_eq!(arena.iter().count(), 7);
        arena.release(large);
        assert!(arena.is_idle());
    }

    #[test]
    fn raw_frame_pointer_and_safe_slice_see_the_same_registers() {
        let arena = FrameArena::new(FrameBlock::new(2).unwrap());
        let frame = arena.reserve(4);
        let value = ObjRef::small_int(7).unwrap();
        // SAFETY: the frame is live, register 3 is in range, and ObjRef
        // is the transparent value stored in each Cell (the JIT contract).
        unsafe { frame.as_ptr().add(3).write(value) };
        assert_eq!(frame.get(3), value);
        frame.set(0, value);
        frame.clear_from(4);
        frame.clear_from(u16::MAX);
        assert_eq!(frame.get(3), value);
        frame.clear_from(1);
        assert_eq!(frame.get(0), value);
        assert_eq!(frame.get(3), ObjRef::NIL);
        arena.release(frame);
    }

    #[test]
    #[should_panic(expected = "register index outside frame")]
    fn register_read_outside_frame_is_refused_in_all_builds() {
        let arena = FrameArena::new(FrameBlock::DEFAULT);
        arena.reserve(1).get(1);
    }

    #[test]
    #[should_panic(expected = "register index outside frame")]
    fn register_write_outside_frame_is_refused_in_all_builds() {
        let arena = FrameArena::new(FrameBlock::DEFAULT);
        arena.reserve(0).set(0, ObjRef::NIL);
    }

    #[test]
    fn a_block_size_outside_the_range_is_refused() {
        assert_eq!(FrameBlock::new(0), None);
        assert_eq!(FrameBlock::new(FrameBlock::MAX + 1), None);
        assert_eq!(
            FrameBlock::new(FrameBlock::MIN).map(FrameBlock::cells),
            Some(FrameBlock::MIN)
        );
        assert_eq!(
            FrameBlock::new(FrameBlock::MAX).map(FrameBlock::cells),
            Some(FrameBlock::MAX)
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "frame arena released out of order")]
    fn an_out_of_order_release_is_refused() {
        let arena = FrameArena::new(FrameBlock::DEFAULT);
        let first = arena.reserve(1);
        let _second = arena.reserve(1);
        arena.release(first);
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn a_double_release_leaves_the_walk_inside_its_blocks() {
        let arena = FrameArena::new(FrameBlock::new(4).expect("in range"));
        let frame = arena.reserve(2);
        arena.release(frame);
        arena.release(frame);
        let read = |arena: &FrameArena| arena.iter().filter(|v| *v != ObjRef::NIL).count();
        assert!(read(&arena) <= arena.allocated_cells());
        let opener = arena.reserve(1);
        assert!(read(&arena) <= arena.allocated_cells());
        arena.release(opener);
    }
}

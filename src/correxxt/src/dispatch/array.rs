//! Array slot and subscript arithmetic, and `Array`'s primitive methods.

use super::{
    BehaviourId, Body, Cleared, Decoded, Failure, INIT, Interp, ObjRef, Raised, class_receiver,
    collection, required_string_argument,
};
use correxxt_cast::CastFrom;

use super::{Arity, NativeMethod};
use correxxt_core::ArraySlots;

// `Array`'s sort family, chained into `ObjectModel::build`.
pub(super) mod sort;

// `Array`'s collection surface, chained into `ObjectModel::build` after its
// sort family.
pub(super) mod surface;

#[cfg(test)]
mod complexity_tests;

/// An array receiver's own slots, borrowed, or the refusal for a receiver that
/// is not one.
#[inline]
pub(super) fn array_slots(interp: &Interp, receiver: ObjRef) -> Result<&[Option<ObjRef>], Failure> {
    // An array itself, which is what nearly every caller holds, in one lookup
    // rather than [`collection_store`]'s check and then another.
    if let Some(slots) = interp.array_slots(receiver) {
        return Ok(slots);
    }
    stored_array_slots(interp, receiver)
}

/// [`array_slots`] for a receiver that is not an array itself.
#[cold]
#[inline(never)]
fn stored_array_slots(interp: &Interp, receiver: ObjRef) -> Result<&[Option<ObjRef>], Failure> {
    let receiver = collection_store(interp, receiver);
    interp
        .array_slots(receiver)
        .ok_or_else(|| crate::Raised::receiver_kind("Array").into())
}

/// How many of an array receiver's slots hold an object, kept beside the slots
/// rather than counted, or the refusal for a receiver that is not one.
pub(super) fn array_item_count(interp: &Interp, receiver: ObjRef) -> Result<usize, Failure> {
    let store = collection_store(interp, receiver);
    match interp.heap.get(store).map(|object| &object.body) {
        Some(Body::Array { slots, .. }) => Ok(slots.item_count()),
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// The array that actually holds `receiver`'s slots: the receiver itself when
/// it carries a `Body::Array`, and otherwise the store its own pool holds.
pub(super) fn collection_store(interp: &Interp, receiver: ObjRef) -> ObjRef {
    if interp.array_slots(receiver).is_some() {
        return receiver;
    }
    let Some(model) = interp.object_model.as_ref() else {
        return receiver;
    };
    let scope = model.held.array;
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Instance { pools, .. }) => pools.get(scope, b"ITEMS").unwrap_or(receiver),
        _ => receiver,
    }
}

impl Interp {
    /// The size of `value` when it is a single-dimensional array or an
    /// instance of an `Array` subclass, trailing empty slots included, and
    /// `None` for anything else, a `Queue` and a `CircularQueue`, which keep
    /// their items in an array of their own, included. Nothing is sent to
    /// `value`.
    pub(crate) fn single_dimensional_size(&mut self, value: ObjRef) -> Option<usize> {
        let plain_array = self.object_model().held.array;
        let is_array = self.array_body(value).is_some()
            || self
                .class_of_value(value)
                .is_some_and(|held| self.classes().is_a(held, plain_array));
        if !is_array {
            return None;
        }
        let (slots, dimensions) = self.array_body(collection_store(self, value))?;
        dimensions
            .is_none_or(|held| held.len() == 1)
            .then_some(slots.len())
    }

    /// The item of the array `value` at zero-based `offset` as it stands now,
    /// `None` for an empty slot or one past its end. Nothing is sent to
    /// `value`.
    pub(crate) fn single_dimensional_item(&self, value: ObjRef, offset: usize) -> Option<ObjRef> {
        let (slots, _) = self.array_body(collection_store(self, value))?;
        slots.get(offset).copied().flatten()
    }
}

/// [`array_slots`] as an owned copy, for a caller that renders the slots and
/// so needs `interp` back.
pub(super) fn array_slots_owned(
    interp: &Interp,
    receiver: ObjRef,
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let slots = array_slots(interp, receiver)?;
    #[cfg(test)]
    note_slots_copied(slots.len());
    Ok(slots.to_vec())
}

#[cfg(test)]
thread_local! {
    /// How many array slots collection primitives have copied on this thread.
    static SLOTS_COPIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Slot-by-slot visits in collection searches on this thread.
    static SLOTS_VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Reads of the cached last position through the collection helper.
    static CACHED_LAST_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Adds `count` to [`SLOTS_COPIED`].
#[cfg(test)]
pub(super) fn note_slots_copied(count: usize) {
    SLOTS_COPIED.with(|copied| copied.set(copied.get() + count));
}

/// [`SLOTS_COPIED`]'s count.
#[cfg(test)]
pub(crate) fn slots_copied() -> usize {
    SLOTS_COPIED.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(super) fn note_cached_last_read() {
    CACHED_LAST_READS.with(|reads| reads.set(reads.get() + 1));
}

/// The occupancy test used when searching array slots. Count the slots
/// inspected in tests, including holes rather than just occupied slots.
#[inline]
fn slot_is_occupied(slot: &Option<ObjRef>) -> bool {
    #[cfg(test)]
    SLOTS_VISITED.with(|visited| visited.set(visited.get() + 1));
    slot.is_some()
}

/// An array receiver's dimensions array as an owned copy, or the refusal
/// [`array_slots`] gives for a receiver that is not an array.
pub(super) fn array_dimensions(
    interp: &Interp,
    receiver: ObjRef,
) -> Result<Option<Vec<usize>>, Failure> {
    let receiver = collection_store(interp, receiver);
    match interp.array_body(receiver) {
        Some((_, dimensions)) => Ok(dimensions.map(<[usize]>::to_vec)),
        None => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// An array that can no longer take a shape from a subscript list.
fn array_is_fixed_dimension(interp: &Interp, receiver: ObjRef) -> Result<bool, Failure> {
    let receiver = collection_store(interp, receiver);
    match interp.array_body(receiver) {
        Some((slots, dimensions)) => Ok(dimensions.is_some() || !slots.is_empty()),
        None => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// The largest size an array may have. It is the same on every target: a size
/// at or below it that the target cannot address is refused as storage the
/// allocator cannot give ([`fixed_array_size`]), not as a size past this.
pub(super) const MAX_FIXED_ARRAY_SIZE: u64 = 100_000_000_000_000_000;

/// The product of `size` and `extent`, or 93.959 past one more than
/// [`MAX_FIXED_ARRAY_SIZE`]. Both are the language's numbers, not yet bounded
/// by what the target addresses, so that a product past the limit is told from
/// one the target cannot hold ([`fixed_array_size`]). Only products are
/// bounded: an extent past the limit beside an earlier extent of 0 makes an
/// array of no slots. A product of the sizes so far may pass the limit by one,
/// as on ooRexx, where `new(100000000000000001, 0)` makes an empty array; the
/// product of all of them is held to the limit itself ([`array_sizes`]).
fn grown_array_size(size: u64, extent: u64) -> Result<u64, Failure> {
    size.checked_mul(extent)
        .filter(|size| *size <= MAX_FIXED_ARRAY_SIZE + 1)
        .ok_or_else(|| Failure::from(Raised::array_too_big(MAX_FIXED_ARRAY_SIZE)))
}

/// An index of at least 1 as a slot position. On a 64-bit target it is the
/// index itself. On a narrower one, an index the target cannot address is held
/// at `isize::MAX` when it is within [`MAX_FIXED_ARRAY_SIZE`], past every
/// array's end and refused as storage by a growth, and is `usize::MAX` past
/// it, which no index within the limit there becomes and which
/// [`past_fixed_array_size`] reads as past the limit.
fn index_position(index: u64) -> usize {
    match usize::try_from(index) {
        Ok(index) if index <= isize::MAX.unsigned_abs() => index,
        _ if index > MAX_FIXED_ARRAY_SIZE => usize::MAX,
        _ => isize::MAX.unsigned_abs(),
    }
}

/// Whether a position [`index_position`] answered is past
/// [`MAX_FIXED_ARRAY_SIZE`].
fn past_fixed_array_size(position: usize) -> bool {
    u64::cast_from(position) > MAX_FIXED_ARRAY_SIZE || position == usize::MAX
}

/// A size [`grown_array_size`] answered, as a slot count, or the 5.0 that an
/// allocator refusing it raises where the target cannot address that many.
fn fixed_array_size(size: u64) -> Result<usize, Failure> {
    usize::try_from(size).map_err(|_| Failure::from(Raised::system_resources()))
}

/// `size` empty slots, or the 5.0 raised when the heap limit or the allocator
/// refuses -- [`Raised::system_resources`] carries why that refusal is asked of
/// the allocator rather than of a size limit.
fn empty_slots(interp: &Interp, size: usize) -> Result<Vec<Option<ObjRef>>, Failure> {
    interp.admit_bytes(size.saturating_mul(correxxt_core::SLOT_BYTES))?;
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(size)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    slots.resize(size, None);
    Ok(slots)
}

/// [`empty_slots`] as an array body's slots.
fn empty_array_slots(interp: &Interp, size: usize) -> Result<ArraySlots, Failure> {
    interp.admit_bytes(size.saturating_mul(correxxt_core::SLOT_BYTES))?;
    ArraySlots::empty(size).map_err(|_| Failure::from(Raised::system_resources()))
}

/// What an index is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IndexUse {
    /// `Array~at`: a subscript past the end answers `.nil`.
    Get,
    Put,
}

impl IndexUse {
    /// The argument list position the subscript list starts at, which every
    /// refusal a subscript raises counts from: `put`'s first argument is the
    /// value, so its list starts one later than `at`'s.
    pub(super) fn arg_position(self) -> usize {
        match self {
            IndexUse::Get => 1,
            IndexUse::Put => 2,
        }
    }
}

/// The slot that the index `args` names in the array `receiver` (`class.array.indexes`), counted
/// from 1. `None` for one that the array doesn't have, with [`IndexUse::Get`]. With
/// [`IndexUse::Put`] the array grows to hold it.
pub(super) fn array_position(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    index_use: IndexUse,
) -> Result<Option<usize>, Failure> {
    if let Some(position) = plain_position(interp, receiver, args) {
        return Ok(Some(position));
    }
    let first = index_use.arg_position();
    let list = match args {
        [Some(only)] => index_list(interp, *only, first)?,
        _ => None,
    };
    // Reading an index can run a method that takes the others out of the list.
    for index in list.iter().flatten().flatten() {
        interp.roots.activity_mut().push_temp(*index);
    }
    let indexes = list.as_deref().unwrap_or(args);
    let store = collection_store(interp, receiver);
    match index_use {
        IndexUse::Get => position_for_reading(interp, store, indexes, first),
        IndexUse::Put => position_for_writing(interp, store, indexes, first).map(Some),
    }
}

/// [`array_position`] for indexes that are small numbers and name a slot that the array has.
/// `None` leaves the call to the long way.
#[inline]
fn plain_position(interp: &Interp, receiver: ObjRef, indexes: &[Option<ObjRef>]) -> Option<usize> {
    let (slots, dimensions) = interp.array_body(receiver)?;
    if let ([Some(only)], None) = (indexes, dimensions) {
        return small_index(*only).filter(|index| *index <= slots.len());
    }
    let sizes = dimensions.filter(|sizes| sizes.len() > 1 && sizes.len() == indexes.len())?;
    let mut place = SlotPlace::default();
    for (index, size) in indexes.iter().zip(sizes) {
        let index = small_index((*index)?).filter(|index| index <= size)?;
        place.step(index, *size);
    }
    Some(place.position())
}

/// The place of a slot in the list of slots, in which the first index runs fastest
/// (`class.array.order`).
struct SlotPlace {
    before: usize,
    stride: usize,
}

impl Default for SlotPlace {
    fn default() -> SlotPlace {
        SlotPlace {
            before: 0,
            stride: 1,
        }
    }
}

impl SlotPlace {
    /// Takes in the next index, which is from 1 to the `size` of its dimension.
    #[inline]
    fn step(&mut self, index: usize, size: usize) {
        // The product of the sizes fits, unless a dimension after these has no size, and then no
        // index is in it.
        self.before = self
            .before
            .wrapping_add((index - 1).wrapping_mul(self.stride));
        self.stride = self.stride.wrapping_mul(size);
    }

    /// The position of the slot, from 1.
    #[inline]
    fn position(&self) -> usize {
        self.before + 1
    }
}

/// How many dimensions an array with this body has, or `None` where it takes them from the first
/// index that is put.
///
/// An array that `new` made from an empty list of sizes has an empty list of dimensions, and one
/// slot, the product of no sizes. It has 0 dimensions for good, so any index is one too many, and
/// an index list without items names the slot.
fn dimension_count(slots: &[Option<ObjRef>], dimensions: Option<&[usize]>) -> Option<usize> {
    match dimensions {
        Some(sizes) => Some(sizes.len()),
        None if slots.is_empty() => None,
        None => Some(1),
    }
}

/// [`dimension_count`] of the array `store`. Raises the error of `given` indexes where they are
/// too few or too many for it. `first` is the position of the first one.
fn checked_dimension_count(
    interp: &Interp,
    store: ObjRef,
    given: usize,
    first: usize,
) -> Result<Option<usize>, Failure> {
    let Some((slots, dimensions)) = interp.array_body(store) else {
        return Err(Raised::receiver_kind("Array").into());
    };
    let count = dimension_count(slots, dimensions);
    match (count, given) {
        (None | Some(1), 0) => Err(Raised::not_enough_method_arguments(first).into()),
        (Some(count), _) if given < count => Err(Raised::not_enough_subscripts(count).into()),
        (Some(count), _) if given > count => Err(Raised::too_many_subscripts(count).into()),
        _ => Ok(count),
    }
}

/// The only index of an array of one dimension, or of one that has none yet.
fn single_index(
    interp: &mut Interp,
    index: Option<ObjRef>,
    position: usize,
) -> Result<usize, Failure> {
    match index {
        Some(index) => positive_index(interp, index, position),
        None => Err(Raised::missing_method_argument(position).into()),
    }
}

/// [`array_position`] for [`IndexUse::Get`].
fn position_for_reading(
    interp: &mut Interp,
    store: ObjRef,
    indexes: &[Option<ObjRef>],
    first: usize,
) -> Result<Option<usize>, Failure> {
    let count = checked_dimension_count(interp, store, indexes.len(), first)?;
    if let [only] = indexes {
        let index = single_index(interp, *only, first)?;
        return Ok((index <= array_slots(interp, store)?.len()).then_some(index));
    }
    if count.is_none() {
        return Ok(None);
    }
    let sizes = array_dimensions(interp, store)?.unwrap_or_default();
    let mut place = SlotPlace::default();
    // The error of an omitted index names the position after it.
    for ((index, size), position) in indexes.iter().zip(sizes).zip(first + 1..) {
        let index = position_index(interp, *index, position)?;
        match usize::try_from(index) {
            Ok(index) if index <= size => place.step(index, size),
            // The indexes after it aren't checked.
            _ => return Ok(None),
        }
    }
    Ok(Some(place.position()))
}

/// [`array_position`] for [`IndexUse::Put`]. Every index is read before the array changes.
fn position_for_writing(
    interp: &mut Interp,
    store: ObjRef,
    indexes: &[Option<ObjRef>],
    first: usize,
) -> Result<usize, Failure> {
    let count = checked_dimension_count(interp, store, indexes.len(), first)?;
    if let [only] = indexes {
        let index = single_index(interp, *only, first)?;
        // Reading the index can run a method that gives the array its dimensions.
        checked_dimension_count(interp, store, 1, first)?;
        if past_fixed_array_size(index) {
            return Err(Raised::array_too_big(MAX_FIXED_ARRAY_SIZE).into());
        }
        if index > array_slots(interp, store)?.len() {
            array_resize(interp, store, index)?;
        }
        return Ok(index);
    }
    let mut wanted = Vec::with_capacity(indexes.len());
    // The error of an omitted index names the argument after it, but its place among the indexes
    // where the array has no dimensions yet.
    let first_position = if count.is_some() { first + 1 } else { 1 };
    for (index, position) in indexes.iter().zip(first_position..) {
        wanted.push(position_index(interp, *index, position)?);
    }
    checked_dimension_count(interp, store, indexes.len(), first)?;
    let old = array_dimensions(interp, store)?;
    let mut sizes = wanted.clone();
    for (size, old) in sizes.iter_mut().zip(old.iter().flatten()) {
        *size = u64::cast_from(*old).max(*size);
    }
    let (sizes, slot_count) = array_sizes(&sizes)?;
    if old.as_ref() != Some(&sizes) {
        array_reshape(interp, store, &sizes, slot_count, old.as_deref())?;
    }
    let mut place = SlotPlace::default();
    for (index, size) in wanted.into_iter().zip(sizes) {
        // An index is no larger than the size, which fits.
        place.step(fixed_array_size(index)?, size);
    }
    Ok(place.position())
}

/// The dimensions `sizes` and their product, for an array that can be made.
fn array_sizes(sizes: &[u64]) -> Result<(Vec<usize>, usize), Failure> {
    let slot_count = sizes
        .iter()
        .try_fold(1, |count, size| grown_array_size(count, *size))?;
    if slot_count > MAX_FIXED_ARRAY_SIZE {
        return Err(Raised::array_too_big(MAX_FIXED_ARRAY_SIZE).into());
    }
    let slot_count = fixed_array_size(slot_count)?;
    let sizes = sizes.iter().map(|size| fixed_array_size(*size));
    Ok((sizes.collect::<Result<_, _>>()?, slot_count))
}

/// A lone `Array` argument read as the subscript list it stands for, or `None`
/// for any other argument. The list is every slot of a single-dimensional
/// array, so a hole in it is 98.975 naming the hole, and an array of more
/// dimensions is 93.939 naming `position`.
pub(super) fn index_list(
    interp: &Interp,
    value: ObjRef,
    position: usize,
) -> Result<Option<Vec<Option<ObjRef>>>, Failure> {
    let Some((slots, dimensions)) = interp.array_body(value) else {
        return Ok(None);
    };
    if dimensions.is_some_and(|dimensions| dimensions.len() != 1) {
        return Err(Raised::index_list_not_single_dimensional(position).into());
    }
    if let Some(hole) = slots.iter().position(Option::is_none) {
        return Err(Raised::missing_array_element(hole + 1).into());
    }
    Ok(Some(slots.to_vec()))
}

/// A subscript converted at the argument precision rather than under the
/// activation's own `NUMERIC DIGITS`, or `None` for one that is not a whole
/// number of at least 1.
pub(super) fn whole_index(interp: &mut Interp, value: ObjRef) -> Result<Option<usize>, Failure> {
    if let Some(index) = small_index(value) {
        return Ok(Some(index));
    }
    Ok(whole_subscript(interp, value)?.map(index_position))
}

/// [`whole_index`]'s whole number as the language reads it, before the
/// target's bound: what a growth checks against [`MAX_FIXED_ARRAY_SIZE`].
fn whole_subscript(interp: &mut Interp, value: ObjRef) -> Result<Option<u64>, Failure> {
    if let Some(index) = small_index(value) {
        return Ok(Some(u64::cast_from(index)));
    }
    Ok(index_number(interp, value)?
        .and_then(|number| number.whole_value(correxxt_num::ARGUMENT_DIGITS))
        .filter(|whole| *whole > 0)
        .map(i64::unsigned_abs))
}

/// A tagged integer that already is the answer, being narrow enough that the
/// rounding rule would change nothing: the shortcut `builtin::whole_number`
/// takes against the same width.
#[inline(always)]
fn small_index(value: ObjRef) -> Option<usize> {
    if let Decoded::SmallInt(small) = value.decode()
        && let Some(whole) = correxxt_num::whole_i64(small, correxxt_num::ARGUMENT_DIGITS)
        && let Ok(index) = usize::try_from(whole)
        && index > 0
    {
        return Some(index);
    }
    None
}

/// An index's number: the value itself where it is one, else its requested
/// string's. A `STRING` answer with no string value reads as the default
/// string, which fails the index's check (r[class.index.string]).
fn index_number(
    interp: &mut Interp,
    value: ObjRef,
) -> Result<Option<correxxt_num::Number>, Failure> {
    match interp.to_number(value) {
        Ok(number) => Ok(Some(number)),
        Err(_) => interp.requested_argument_number(value),
    }
}

/// [`whole_index`]'s conversion admitting zero, for the one index in the
/// language that counts from it: a list handle is read under the same argument
/// precision, and a list's first handle is `0`.
pub(super) fn unsigned_index(interp: &mut Interp, value: ObjRef) -> Result<Option<usize>, Failure> {
    if let Decoded::SmallInt(small) = value.decode()
        && let Some(whole) = correxxt_num::whole_i64(small, correxxt_num::ARGUMENT_DIGITS)
    {
        return Ok(usize::try_from(whole).ok());
    }
    Ok(index_number(interp, value)?
        .and_then(|number| number.whole_value(correxxt_num::ARGUMENT_DIGITS))
        .and_then(|whole| usize::try_from(whole).ok()))
}

/// A comparison result as a number is read -- the conversion both sort
/// comparators make on what the Rexx method answered, at the default precision
/// rather than at the subscript precision. An answer that is not a string is
/// read as the string [the conversion rule](r:conv.string.object) makes of it
/// (`r[class.array.sort]`).
fn whole_comparison(interp: &mut Interp, value: ObjRef) -> Result<Option<i64>, Failure> {
    let digits = crate::DEFAULT_DIGITS;
    if let Decoded::SmallInt(small) = value.decode() {
        return Ok(correxxt_num::whole_i64(small, digits));
    }
    Ok(interp
        .requested_argument_number(value)?
        .and_then(|number| number.whole_value(digits)))
}

/// One subscript as a required positive whole number, `position` naming its
/// place in the method's own argument list.
pub(super) fn positive_index(
    interp: &mut Interp,
    value: ObjRef,
    position: usize,
) -> Result<usize, Failure> {
    if let Some(index) = small_index(value) {
        return Ok(index);
    }
    match whole_index(interp, value)? {
        Some(index) => Ok(index),
        None => {
            let found = interp.error_name_text(value)?;
            Err(Raised::method_argument_not_positive(position, &found).into())
        }
    }
}

/// One subscript of a multidimensional index as a position argument is read --
/// the same conversion [`positive_index`] makes, under a different pair of
/// errors.
fn position_index(
    interp: &mut Interp,
    subscript: Option<ObjRef>,
    position: usize,
) -> Result<u64, Failure> {
    let Some(value) = subscript else {
        return Err(Raised::missing_method_argument(position).into());
    };
    match whole_subscript(interp, value)? {
        Some(index) => Ok(index),
        None => {
            let found = interp.error_name_text(value)?;
            Err(Raised::invalid_position(&found).into())
        }
    }
}

/// Grow the receiver to `size` slots, the added ones empty.
fn array_resize(interp: &mut Interp, receiver: ObjRef, size: usize) -> Result<(), Failure> {
    let receiver = collection_store(interp, receiver);
    interp.admit_bytes(size.saturating_mul(correxxt_core::SLOT_BYTES))?;
    let grown = match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            let before = slots.capacity();
            if let Some(extra) = size.checked_sub(slots.len()) {
                slots
                    .try_reserve_exact(extra)
                    .map_err(|_| Failure::from(Raised::system_resources()))?;
            }
            slots.resize(size);
            slots.capacity().saturating_sub(before)
        }
        _ => return Err(crate::Raised::receiver_kind("Array").into()),
    };
    interp.charge_growth(grown * correxxt_core::SLOT_BYTES);
    Ok(())
}

/// Gives the receiver the dimensions `dimensions`, whose product is `size`, and moves each item to
/// the slot that its index has now. `old` holds the dimensions of the receiver until now, or `None`
/// for one without items.
fn array_reshape(
    interp: &mut Interp,
    receiver: ObjRef,
    dimensions: &[usize],
    size: usize,
    old: Option<&[usize]>,
) -> Result<(), Failure> {
    let slots = array_slots_owned(interp, receiver)?;
    debug_assert!(
        old.is_some() || slots.iter().all(Option::is_none),
        "a reshape with no source shape must have nothing to move"
    );
    let mut grown = empty_slots(interp, size)?;
    if let Some(old) = old {
        for (position, item) in slots.iter().enumerate() {
            if item.is_none() {
                continue;
            }
            let mut rest = position;
            let mut offset = 0;
            let mut multiplier = 1;
            for (extent, dimension) in old.iter().zip(dimensions) {
                offset += multiplier * (rest % extent);
                rest /= extent;
                multiplier *= dimension;
            }
            grown[offset] = *item;
        }
    }
    let (before, after) = match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array {
            slots,
            dimensions: held,
        }) => {
            let before = slots.capacity();
            slots.replace(grown);
            *held = Some(dimensions.into());
            (before, slots.capacity())
        }
        _ => return Err(crate::Raised::receiver_kind("Array").into()),
    };
    // The replacement can hold fewer slots than the extended original did.
    interp.charge_growth(after.saturating_sub(before) * correxxt_core::SLOT_BYTES);
    interp
        .heap
        .release_body_bytes(before.saturating_sub(after) * correxxt_core::SLOT_BYTES);
    Ok(())
}

/// `Array~at(index)` and `Array~[index]`: the item at `index`, or `.nil` for
/// an empty slot and for a subscript past the end.
pub(super) fn native_array_at(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    native_array_at_for(interp, cleared, receiver, args)
}

/// [`native_array_at`] against a named store, which is what `Queue`'s own row
/// needs: its slots live in an `Array` the instance holds rather than in the
/// receiver.
pub(super) fn native_array_at_for(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // The subscript first, so the slots are borrowed rather than copied: the
    // conversion needs `&mut interp` and the read does not, and reading one
    // slot must not cost a copy of the whole array.
    let Some(index) = array_position(interp, receiver, args, IndexUse::Get)? else {
        return Ok(Some(ObjRef::NIL));
    };
    Ok(Some(match array_slots(interp, receiver)?.get(index - 1) {
        Some(Some(item)) => *item,
        Some(None) | None => ObjRef::NIL,
    }))
}

/// `Array~put(value, index...)` and `Array~[index...] = value`: requires the
/// value, validates the rest as the subscript list for an update and answers
/// nothing.
pub(super) fn native_array_put(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if args.len() < 2 {
        return Err(Raised::not_enough_method_arguments(2).into());
    }
    let Some(value) = args[0] else {
        return Err(Raised::missing_method_argument(1).into());
    };
    // A scalar immediate needs neither subscript-list expansion nor Rexx
    // coercion. For an in-bounds write to a bare one-dimensional array the
    // same heap lookup can check the shape and locate the slot.
    if let [Some(index)] = &args[1..]
        && let Some(position) = small_index(*index)
        && let Some(Body::Array {
            slots,
            dimensions: None,
        }) = interp.heap.get_mut(receiver).map(|object| &mut object.body)
        && slots.set_within(position - 1, Some(value))
    {
        return Ok(None);
    }
    let position = array_position(interp, receiver, &args[1..], IndexUse::Put)?
        .expect("IndexUse::Put grows the array rather than answering out of bounds");
    let receiver = collection_store(interp, receiver);
    match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.set(position - 1, Some(value));
            Ok(None)
        }
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// `Array~dimension([n])` (`class.array.dimension`).
pub(super) fn native_array_dimension(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let wanted = match args.first().copied().flatten() {
        Some(argument) => Some(positive_index(interp, argument, 1)?),
        None => None,
    };
    let store = collection_store(interp, receiver);
    let Some((slots, dimensions)) = interp.array_body(store) else {
        return Err(Raised::receiver_kind("Array").into());
    };
    let count = dimension_count(slots, dimensions).unwrap_or(0);
    let answer = match (wanted, dimensions) {
        (None, _) => count,
        (Some(wanted), _) if wanted > count => 0,
        (Some(wanted), Some(sizes)) if count > 1 => sizes[wanted - 1],
        _ => slots.len(),
    };
    Ok(Some(interp.counted(answer)))
}

/// `.Array~new([size])` and `.Array~new(dimension...)` (`class.array.new`).
pub(super) fn native_array_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    let list = match args {
        [Some(only)] => size_list(interp, *only),
        _ => None,
    };
    // Reading a size can run a method that takes the others out of the list.
    for size in list.iter().flatten().flatten() {
        interp.roots.activity_mut().push_temp(*size);
    }
    // The product so far is checked as each size is read, so a product past
    // the limit is raised before a later size that is not a size.
    let mut sizes = Vec::new();
    let mut product = 1;
    for (size, position) in list.as_deref().unwrap_or(args).iter().zip(1..) {
        let size = array_size_argument(interp, *size, position)?;
        product = grown_array_size(product, size)?;
        sizes.push(size);
    }
    let (dimensions, slot_count) = match sizes[..] {
        [] if list.is_none() => (None, 0),
        [size] => {
            let (dimensions, slot_count) = array_sizes(&[size])?;
            // With the list the array keeps its dimension when it has no slots. One that got its
            // size as an argument of its own loses it with its last slot.
            let kept = size == 0 || list.is_some();
            (kept.then(|| dimensions.into()), slot_count)
        }
        _ => {
            let (dimensions, slot_count) = array_sizes(&sizes)?;
            (Some(dimensions.into()), slot_count)
        }
    };
    let slots = empty_array_slots(interp, slot_count)?;
    let object = array_of_class(interp, class, Body::Array { slots, dimensions })?;
    super::begin_init(interp, object, &[])
}

/// The sizes that the only argument of `new` holds where it is an array: as many of its first
/// slots as it has items. An instance of a subclass is no such list.
fn size_list(interp: &Interp, argument: ObjRef) -> Option<Vec<Option<ObjRef>>> {
    match interp.heap.get(argument).map(|object| &object.body) {
        Some(Body::Array { slots, .. }) => Some(slots[..slots.item_count()].to_vec()),
        _ => None,
    }
}

/// `body` as an object of `class`: a bare `Body::Array` for `.Array` itself,
/// and an instance carrying it as a store for any subclass.
fn array_of_class(interp: &mut Interp, class: ObjRef, body: Body) -> Result<ObjRef, Failure> {
    let store = interp.alloc_charged(BehaviourId::ARRAY, body);
    if class == interp.object_model().held.array {
        interp.roots.activity_mut().push_temp(store);
        return Ok(store);
    }
    collection::instance_over_store(interp, class, store)
}

/// `.Array~of(item, ...)`: the arguments as an array's slots, in order. Its
/// `INIT` send carries no arguments.
pub(super) fn native_array_of(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = class_receiver(interp, receiver)?;
    let body = Body::Array {
        slots: args.to_vec().into(),
        dimensions: args.is_empty().then(|| Box::from([0].as_slice())),
    };
    let object = array_of_class(interp, class, body)?;
    let caller = interp.caller();
    interp.send_message(object, INIT, None, &[], caller)?;
    Ok(Some(object))
}

/// The argument at `position` as a size: a whole number from zero, with the errors of
/// `class.array.new`. The product of the sizes is bounded, not each size ([`array_sizes`]).
fn array_size_argument(
    interp: &mut Interp,
    argument: Option<ObjRef>,
    position: usize,
) -> Result<u64, Failure> {
    let Some(value) = argument else {
        return Err(Raised::missing_method_argument(position).into());
    };
    let size = index_number(interp, value)?
        .and_then(|number| number.whole_value(correxxt_num::ARGUMENT_DIGITS))
        .and_then(|whole| u64::try_from(whole).ok());
    match size {
        Some(size) => Ok(size),
        None => {
            let found = interp.error_name_text(value)?;
            Err(Raised::argument_not_non_negative(position, &found).into())
        }
    }
}

/// `Array~size`: how many slots the array has, empty ones included.
pub(super) fn native_array_size(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let size = array_slots(interp, receiver)?.len();
    Ok(Some(interp.counted(size)))
}

/// `Array~items`: how many slots hold an object.
pub(super) fn native_array_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let items = array_item_count(interp, receiver)?;
    Ok(Some(interp.counted(items)))
}

/// `Array~makeString(format, separator)` and `Array~toString(format,
/// separator)`: the array's items as one string. `MakeString` and `ToString`
/// both name one function at the same arity, which is why one function answers
/// both rows.
pub(super) fn native_array_make_string(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // The option argument: its first character, upcased, with the whole
    // argument omitted meaning `L`.
    let form = match args.first().copied().flatten() {
        None => b'L',
        Some(argument) => {
            let argument = required_string_argument(interp, argument, 1)?;
            let text = interp.to_text(argument).to_vec();
            match text.first().copied().map(|byte| byte.to_ascii_uppercase()) {
                Some(byte @ (b'L' | b'C')) => byte,
                _ => return Err(Raised::method_option_not_recognised("CL", &text).into()),
            }
        }
    };
    let separator = args.get(1).copied().flatten();
    if form == b'C' && separator.is_some() {
        return Err(Raised::too_many_method_arguments(1).into());
    }
    let separator = match separator {
        None if form == b'L' => crate::version::LINE_END.to_vec(),
        None => Vec::new(),
        Some(argument) => {
            let argument = required_string_argument(interp, argument, 2)?;
            interp.to_text(argument).to_vec()
        }
    };
    let slots = array_slots_owned(interp, receiver)?;
    // The join itself is `Interp::array_string` and not a second loop here:
    // `makeString` with no arguments is what a string context asks an array
    // for, so the two must not be able to disagree about an empty slot or
    // about a nested array's rendering.
    let out = interp.array_string(&slots, &separator)?;
    Ok(Some(interp.text_built(out)))
}

#[cfg(test)]
mod index_tests;

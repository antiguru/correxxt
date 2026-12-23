//! The collection classes' primitive methods.

use super::{
    Arity, ArrayArgument, BehaviourId, Body, Cleared, Decoded, Failure, IndexUse, Interp,
    NativeMethod, ObjRef, Raised, array_argument_object, array_dimensions, array_position,
    array_slots, array_slots_owned, new_instance,
};
use super::{INIT, optional_length_argument, unsigned_index};
use super::{native_array_at_for, positive_index};
use correxxt_parse::Operator;

// `List`'s primitive methods, chained into `ObjectModel::build` ahead of
// `Queue`'s.
pub(super) mod list;
use super::array::surface::native_array_delete;
use list::{is_list, list_append};

// `Queue`'s primitive methods, chained into `ObjectModel::build` ahead of
// `Array`'s.
pub(super) mod queue;

// `Supplier`'s primitive methods, chained into `ObjectModel::build` after
// `Array`'s.
pub(super) mod supplier;
pub(super) use list::list_items;
pub(super) use supplier::new_supplier;

/// `read` over the receiver's store's slots, borrowed rather than copied.
pub(super) fn read_slots<R>(
    interp: &mut Interp,
    receiver: ObjRef,
    read: impl FnOnce(&[Option<ObjRef>]) -> R,
) -> Result<R, Failure> {
    let store = store_of(interp, receiver)?;
    Ok(read(array_slots(interp, store)?))
}

/// [`array_slots`] over the receiver's store rather than the receiver.
pub(super) fn slots_of(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Vec<Option<ObjRef>>, Failure> {
    let store = store_of(interp, receiver)?;
    array_slots_owned(interp, store)
}

/// [`array_dimensions`] over the receiver's store rather than the receiver.
pub(super) fn dimensions_of(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Option<Vec<usize>>, Failure> {
    let store = store_of(interp, receiver)?;
    array_dimensions(interp, store)
}

/// [`array_position`] over the receiver's store rather than the receiver,
/// with a `Queue`'s single index read by [`queue_index`].
pub(super) fn position_in(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    index_use: IndexUse,
) -> Result<Option<usize>, Failure> {
    let store = store_of(interp, receiver)?;
    // r[class.queue.at]: a queue's index methods take one argument, and a
    // second is 93.926 whatever the first is and however many items the
    // queue holds; the store's own dimension, unfixed while it is empty,
    // decides nothing.
    if args.len() > 1 && is_queue(interp, receiver) {
        return Err(Raised::too_many_subscripts(1).into());
    }
    if let [Some(only)] = args
        && interp.array_slots(*only).is_some()
    {
        let index = queue_index(interp, receiver, *only, index_use.arg_position())?;
        return array_position(interp, store, &[Some(index)], index_use);
    }
    array_position(interp, store, args, index_use)
}

/// The one index a method validates for `receiver`: `index` itself, except an
/// `Array` index on a `Queue`. A `Queue` does not spread that into subscripts
/// but reads it as the string request does, as its items' lines, so only a
/// single item holding a positive whole number converts, and anything else is
/// 93.907 naming the Array. `position` is the argument's place in the method's
/// argument list.
pub(super) fn queue_index(
    interp: &mut Interp,
    receiver: ObjRef,
    index: ObjRef,
    position: usize,
) -> Result<ObjRef, Failure> {
    if interp.array_slots(index).is_none() || !is_queue(interp, receiver) {
        return Ok(index);
    }
    let lines = interp.required_string_value(index)?;
    match super::array::whole_index(interp, lines)? {
        Some(whole) => Ok(interp.counted(whole)),
        None => {
            let found = interp.error_name_text(index)?;
            Err(Raised::method_argument_not_positive(position, &found).into())
        }
    }
}

/// The Array-shaped store's pool name, in the receiver's own pool under the
/// `Array` class as scope -- `Supplier`'s arrangement and for the same
/// reason: `ScopePools` is already walked by the collector.
pub(super) const QUEUE_ITEMS: &[u8] = b"ITEMS";

/// The scope the Array-shaped store is bound under.
pub(super) fn store_scope(interp: &mut Interp) -> ObjRef {
    // The `Array` class the object model resolved at bootstrap, which is what
    // a lookup of the name answers: the registry's names change only with a
    // class defined or collected, and `Array` is never collected.
    interp.object_model().held.array
}

// ---- the contents protocol ----

/// The array that actually holds `receiver`'s slots.
pub(super) fn store_of(interp: &mut Interp, receiver: ObjRef) -> Result<ObjRef, Failure> {
    if interp.array_slots(receiver).is_some() {
        return Ok(receiver);
    }
    let scope = store_scope(interp);
    if let Some(store) = pool_variable(interp, receiver, scope, QUEUE_ITEMS) {
        return Ok(store);
    }
    // **A subclass `INIT` that never forwards still has a store.** The contents
    // belong to the object allocated for the class, so they are there before
    // any `INIT` runs and a subclass that does not chain up cannot lose them: a
    // `Queue` subclass whose `INIT` only sets an exposed variable answers
    // `items 1` after `queue('a')`, and the same of a `CircularQueue` subclass
    // -- both of which this crate refused with `a value that is not an array`
    // when the store was `INIT`'s to make.
    if !holds_array_store(interp, receiver) {
        return Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into());
    }
    let store = interp.alloc_charged(BehaviourId::ARRAY, Body::array(Vec::new()));
    interp.roots.activity_mut().push_temp(store);
    interp.set_pool_variable(receiver, scope, QUEUE_ITEMS, store);
    Ok(store)
}

/// Whether `receiver` is an instance of a class this file gives an
/// Array-shaped store to, which is what [`store_of`] may build one for. Any
/// other receiver keeps the refusal.
fn holds_array_store(interp: &mut Interp, receiver: ObjRef) -> bool {
    let Some(class) = interp.class_of_value(receiver) else {
        return false;
    };
    for name in ["Array", "Queue", "CircularQueue"] {
        let Some(base) = interp.classes().lookup(name) else {
            continue;
        };
        if interp.classes().is_a(class, base) {
            return true;
        }
    }
    false
}

/// Every (index, item) pair an ordered receiver holds, in the store's own
/// order, holes skipped.
pub(super) fn ordered_pairs(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<Vec<(ObjRef, ObjRef)>, Failure> {
    let receiver = store_of(interp, receiver)?;
    let slots = array_slots_owned(interp, receiver)?;
    let dimensions = array_dimensions(interp, receiver)?;
    let mut pairs = Vec::new();
    for (offset, slot) in slots.iter().enumerate() {
        let Some(item) = *slot else { continue };
        let index = subscript_object(interp, offset, dimensions.as_deref());
        // **Rooted as it is built.** A multi-dimensional index is a freshly
        // allocated `Array` and the next iteration allocates again, so an
        // unrooted one is collected and the send that reads it reports the
        // object is no longer live. Measured: `collect_stress` caught exactly
        // that on `array_enumeration.rex`'s multi-dimensional half, and
        // nothing in the ordinary run saw it.
        interp.roots.activity_mut().push_temp(index);
        // **The item is rooted too, and for a different reason than the
        // index.** The index is a fresh allocation; the item is only
        // reachable through the collection, and the very next thing a caller
        // does with these pairs is send `==` or `compare`, which runs Rexx
        // that may empty the collection.
        interp.roots.activity_mut().push_temp(item);
        pairs.push((index, item));
    }
    Ok(pairs)
}

/// `ArrayClass`'s `lastItem`: the 1-based index of the outermost occupied
/// slot, or 0 for a collection holding nothing.
pub(super) fn last_item(interp: &mut Interp, receiver: ObjRef) -> Result<usize, Failure> {
    read_slots(interp, receiver, |slots| {
        slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1)
    })
}

/// The index object for the flat 0-based `offset` of an array shaped
/// `dimensions`: the 1-based position for a single dimension, and an `Array`
/// of coordinates for any other number, an empty one for none
/// (`r[class.array.new.no-sizes]`). The first coordinate moves fastest, as
/// [`array_position`] flattens it.
pub(super) fn subscript_object(
    interp: &mut Interp,
    offset: usize,
    dimensions: Option<&[usize]>,
) -> ObjRef {
    let Some(shape) = dimensions.filter(|shape| shape.len() != 1) else {
        return interp.counted(offset + 1);
    };
    let mut coordinates = vec![None; shape.len()];
    let mut rest = offset;
    for axis in 0..shape.len() {
        let extent = shape[axis].max(1);
        coordinates[axis] = Some(interp.counted(rest % extent + 1));
        rest /= extent;
    }
    interp.alloc_charged(BehaviourId::ARRAY, Body::array(coordinates))
}

/// An `Array` object over `items`.
pub(super) fn array_of(interp: &mut Interp, items: Vec<ObjRef>) -> ObjRef {
    array_of_slots(interp, items.into_iter().map(Some).collect())
}

/// An `Array` object over `slots`, holes and all -- what a `List` carrying an
/// entry that holds nothing answers for `allItems`.
fn array_of_slots(interp: &mut Interp, slots: Vec<Option<ObjRef>>) -> ObjRef {
    let array = interp.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
    interp.roots.activity_mut().push_temp(array);
    array
}

/// Whether the collection holds `wanted`, comparing it against `element`; a
/// non-logical `==` answer is 34.901. The object itself is held without a
/// `==` sent to it. A bare stem or variable reference used as `wanted` only
/// matches itself (`r[class.collection.identity]`).
pub(super) fn same_item(
    interp: &mut Interp,
    wanted: ObjRef,
    element: ObjRef,
) -> Result<bool, Failure> {
    if wanted == element {
        return Ok(true);
    }
    if matches!(wanted.decode(), Decoded::Heap { .. })
        && matches!(
            interp.heap.get(wanted).map(|object| &object.body),
            Some(Body::Stem { .. } | Body::VarRef(_))
        )
    {
        return Ok(false);
    }
    let answer = interp.apply_binary(Operator::StrictEqual, wanted, element)?;
    interp.truth(answer, Raised::not_logical)
}

/// The one item argument a collection method takes, which is required.
pub(super) fn item_argument(args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    args.first()
        .copied()
        .flatten()
        .ok_or_else(|| Raised::missing_method_argument(1).into())
}

/// What `name` holds in `owner`'s pool for `scope`, or `None`.
fn pool_variable(interp: &Interp, owner: ObjRef, scope: ObjRef, name: &[u8]) -> Option<ObjRef> {
    match interp.heap.get(owner).map(|object| &object.body) {
        Some(Body::Instance { pools, .. }) => pools.get(scope, name),
        _ => None,
    }
}

/// The 0-based offsets of `receiver`'s occupied slots.
pub(super) fn occupied(interp: &mut Interp, receiver: ObjRef) -> Result<Vec<usize>, Failure> {
    let receiver = store_of(interp, receiver)?;
    let offsets: Vec<usize> = array_slots(interp, receiver)?
        .iter()
        .enumerate()
        .filter_map(|(offset, slot)| slot.map(|_| offset))
        .collect();
    #[cfg(test)]
    super::array::note_slots_copied(offsets.len());
    Ok(offsets)
}

/// `append`'s body without the message send: writes `item` past the last
/// item, growing to fit, and answers the 1-based index it landed on.
pub(super) fn append_slot(
    interp: &mut Interp,
    receiver: ObjRef,
    item: ObjRef,
) -> Result<usize, Failure> {
    let store = store_of(interp, receiver)?;
    // `Array~append` puts at `lastItem + 1`, which the slots keep.
    let (at, length) = match interp.heap.get(store).map(|object| &object.body) {
        Some(Body::Array { slots, .. }) => (slots.last_item(), slots.len()),
        _ => return Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
    };
    append_to_array_body(interp, store, item, at, length)
}

/// Writes after the last item in an already resolved Array body.
pub(super) fn append_to_array_body(
    interp: &mut Interp,
    store: ObjRef,
    item: ObjRef,
    at: usize,
    length: usize,
) -> Result<usize, Failure> {
    if at >= length {
        array_grow_store(interp, store, at + 1)?;
    }
    write_slot(interp, store, at, Some(item))?;
    Ok(at + 1)
}

impl Interp {
    /// `Array~append` with no message send, as a native routine's
    /// `ArrayAppendString` reaches it: the 1-based index `item` landed on.
    pub(crate) fn array_append(&mut self, array: ObjRef, item: ObjRef) -> Result<usize, Failure> {
        append_slot(self, array, item)
    }
}

/// A `Queue`'s index bound: a position past its last item is 93.966, however
/// far past it is (`r[class.queue.put]`, `r[class.queue.deviation.121]`).
pub(super) fn queue_bound(
    interp: &mut Interp,
    receiver: ObjRef,
    position: usize,
) -> Result<(), Failure> {
    if is_queue(interp, receiver) && position > last_item(interp, receiver)? {
        return Err(Raised::incorrect_queue_index(position).into());
    }
    Ok(())
}

/// Whether `receiver` is a `Queue` or something deriving from one.
pub(super) fn is_queue(interp: &mut Interp, receiver: ObjRef) -> bool {
    let Some(class) = interp.class_of_value(receiver) else {
        return false;
    };
    let queue = interp.object_model().held.queue;
    interp.classes().is_a(class, queue)
}

/// Inserts `item` at 0-based `at`, or deletes the slot there when it is
/// `None`, shifting everything after it.
pub(super) fn array_splice(
    interp: &mut Interp,
    receiver: ObjRef,
    at: usize,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    interp.bump_route_generation();
    let receiver = store_of(interp, receiver)?;
    match item {
        Some(item) => array_splice_slot(interp, receiver, at, Some(item)),
        None => match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
            Some(Body::Array { slots, .. }) => {
                if at < slots.len() {
                    slots.remove(at);
                }
                Ok(())
            }
            _ => Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
        },
    }
}

/// An instance of `class` whose store is `store`, for a `~new` on a subclass
/// of `Array` and for a section of one.
pub(super) fn instance_over_store(
    interp: &mut Interp,
    class: ObjRef,
    store: ObjRef,
) -> Result<ObjRef, Failure> {
    interp.roots.activity_mut().push_temp(store);
    let object = new_instance(interp, class)?;
    interp.roots.activity_mut().push_temp(object);
    let scope = store_scope(interp);
    interp.set_pool_variable(object, scope, QUEUE_ITEMS, store);
    Ok(object)
}

/// Inserts a slot at 0-based `at`, which may be empty -- `insert` with its
/// item omitted opens a hole rather than refusing.
pub(super) fn array_splice_slot(
    interp: &mut Interp,
    receiver: ObjRef,
    at: usize,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    interp.bump_route_generation();
    let receiver = store_of(interp, receiver)?;
    let grown = match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            let at = at.min(slots.len());
            let before = slots.capacity();
            slots.insert(at, item);
            slots.capacity() - before
        }
        _ => return Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
    };
    interp.charge_growth(grown * correxxt_core::SLOT_BYTES);
    Ok(())
}

/// Writes one slot of the store without shifting anything.
fn write_slot(
    interp: &mut Interp,
    receiver: ObjRef,
    at: usize,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    // A monitor keeps its destination in a `Queue`, so an array write is one
    // of the ways `SAY`'s route moves.
    interp.bump_route_generation();
    match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.set_within(at, item);
            Ok(())
        }
        _ => Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
    }
}

/// Grows `receiver` to `length` empty slots, for an `insert` past the end.
pub(super) fn array_grow(
    interp: &mut Interp,
    receiver: ObjRef,
    length: usize,
) -> Result<(), Failure> {
    let store = store_of(interp, receiver)?;
    array_grow_store(interp, store, length)
}

fn array_grow_store(interp: &mut Interp, receiver: ObjRef, length: usize) -> Result<(), Failure> {
    interp.admit_bytes(length.saturating_mul(correxxt_core::SLOT_BYTES))?;
    let grown = match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            let before = slots.capacity();
            // A length the heap limit or the allocator refuses is 5.0, and
            // not an abort.
            if let Some(extra) = length.checked_sub(slots.len()) {
                slots
                    .try_reserve(extra)
                    .map_err(|_| Failure::from(Raised::system_resources()))?;
            }
            slots.resize(length);
            slots.capacity().saturating_sub(before)
        }
        _ => return Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
    };
    interp.charge_growth(grown * correxxt_core::SLOT_BYTES);
    Ok(())
}
/// `Queue~of(item, ...)` and `List~of(item, ...)`: a new collection of the
/// receiver's own class holding the arguments.
pub(super) fn native_collection_of(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let class = super::class_receiver(interp, receiver)?;
    let object = new_instance(interp, class)?;
    interp.roots.activity_mut().push_temp(object);
    let caller = interp.caller();
    interp.send_message(object, super::INIT, None, &[], caller)?;
    // After the `init`: a subclass sees it before the error.
    for (at, argument) in args.iter().enumerate() {
        if argument.is_none() {
            return Err(Raised::missing_method_argument(at + 1).into());
        }
    }
    let list = is_list(interp, object);
    for argument in args.iter().flatten() {
        if list {
            list_append(interp, object, Some(*argument))?;
        } else {
            append_slot(interp, object, *argument)?;
        }
    }
    Ok(Some(object))
}

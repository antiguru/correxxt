//! `Array`'s collection surface: the methods it shares with the other
//! collections (`allItems`, `hasItem`, `supplier`, ...) and its own (`first`,
//! `insert`, `section`, ...), over the Array-shaped store collection.rs keeps.

use correxxt_core::HeldBytes;

use super::collection::{
    append_slot, append_to_array_body, array_grow, array_of, array_splice, array_splice_slot,
    dimensions_of, is_queue, item_argument, last_item, new_supplier, ordered_pairs, position_in,
    queue_index, read_slots, same_item, slots_of, store_of, subscript_object,
};
use super::{
    Arity, BehaviourId, Body, Cleared, Failure, IndexUse, Interp, NativeMethod, ObjRef, Raised,
    array_slots,
};

// ---- Array's shared collection surface ----

/// `Array~allItems`: every item, holes skipped, in index order.
fn native_array_all_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let items = ordered_pairs(interp, receiver)?
        .into_iter()
        .map(|(_, item)| item)
        .collect();
    Ok(Some(array_of(interp, items)))
}

/// `Array~allIndexes`: the index of every item, in the same order.
fn native_array_all_indexes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let indexes = ordered_pairs(interp, receiver)?
        .into_iter()
        .map(|(index, _)| index)
        .collect();
    Ok(Some(array_of(interp, indexes)))
}

/// `Array~makeArray`: answers an array of the items and is therefore a
/// **virtual**.
fn native_array_make_array(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    native_array_all_items(interp, cleared, receiver, args)
}

/// `Array~isEmpty`: whether the array holds no item.
fn native_array_is_empty(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // The store as `Queue~items` finds it: made where a subclass's `init`
    // did not make it.
    let store = store_of(interp, receiver)?;
    let empty = super::array_item_count(interp, store)? == 0;
    Ok(Some(crate::eval::logical(empty)))
}

/// `Array~empty`: drops every item and keeps the array's shape.
fn native_array_empty(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let length = read_slots(interp, receiver, <[_]>::len)?;
    for offset in 0..length {
        clear_array_slot(interp, receiver, offset)?;
    }
    Ok(Some(receiver))
}

/// `Array~hasItem(item)`: whether any slot holds it.
fn native_array_has_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let wanted = item_argument(args)?;
    let search = |interp: &mut Interp| array_search(interp, receiver, wanted, false);
    // An item not of a base class may compare through a Rexx `==`, and a
    // string's `==` may run an item's Rexx `REQUEST`.
    if interp.is_base_class(wanted) {
        interp.deferred_level(receiver, b"HASITEM", args, search)
    } else {
        interp.primitive_level(receiver, b"HASITEM", args, search)
    }
}

/// `Array~index(item)`: the index of the first slot holding it, or `.nil`.
fn native_array_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let wanted = item_argument(args)?;
    array_search(interp, receiver, wanted, true)
}

/// Search without copying a slot or constructing an index while the next
/// comparison is known not to enter Rexx. At the first comparison that
/// could run user code, snapshot and root the pairs as before: equality or
/// REQUEST may change the array or drop the only references to later items.
fn array_search(
    interp: &mut Interp,
    receiver: ObjRef,
    wanted: ObjRef,
    want_index: bool,
) -> Result<Option<ObjRef>, Failure> {
    let store = store_of(interp, receiver)?;
    let plain_wanted = interp.plain_string(wanted);
    let mut offset = 0;
    let mut checked = 0;
    loop {
        let slots = array_slots(interp, store)?;
        let Some(found) = slots[offset..]
            .iter()
            .position(super::slot_is_occupied)
            .map(|relative| offset + relative)
        else {
            break;
        };
        let item = slots[found].expect("the search found an occupied slot");
        // same_item answers true for identical handles before sending
        // anything. With two plain strings or numbers, strict equality
        // compares their renderings without converting through REQUEST.
        // A plain wanted string alone is not proof: the right operand can
        // be an object that converts to a string by running Rexx.
        if wanted != item && !(plain_wanted && interp.plain_string(item)) {
            for (index, item) in ordered_pairs(interp, store)?.into_iter().skip(checked) {
                if same_item(interp, wanted, item)? {
                    return Ok(Some(if want_index {
                        index
                    } else {
                        crate::eval::logical(true)
                    }));
                }
            }
            break;
        }
        if same_item(interp, wanted, item)? {
            return Ok(Some(if want_index {
                let dimensions = dimensions_of(interp, store)?;
                subscript_object(interp, found, dimensions.as_deref())
            } else {
                crate::eval::logical(true)
            }));
        }
        offset = found + 1;
        checked += 1;
    }
    Ok(Some(if want_index {
        ObjRef::NIL
    } else {
        crate::eval::logical(false)
    }))
}

/// `Array~hasIndex(index...)`: whether that slot holds an item. It takes any
/// number of arguments because a multi-dimensional subscript arrives as
/// several.
fn native_array_has_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(position) = position_in(interp, receiver, args, IndexUse::Get)? else {
        return Ok(Some(crate::eval::logical(false)));
    };
    let held = matches!(
        read_slots(interp, receiver, |slots| slots.get(position - 1).copied())?,
        Some(Some(_))
    );
    Ok(Some(crate::eval::logical(held)))
}

/// `Array~remove(index...)`: takes the item out of that slot and answers it,
/// or `.nil`.
fn native_array_remove(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(position) = position_in(interp, receiver, args, IndexUse::Get)? else {
        return Ok(Some(ObjRef::NIL));
    };
    let held = match read_slots(interp, receiver, |slots| slots.get(position - 1).copied())? {
        Some(Some(item)) => item,
        Some(None) | None => return Ok(Some(ObjRef::NIL)),
    };
    clear_array_slot(interp, receiver, position - 1)?;
    Ok(Some(held))
}

/// `Array~removeItem(item)`: clears the first slot holding it and answers it,
/// or `.nil`. On a `Queue` the slot is deleted and the items after it close
/// up, because `removeItem` takes an item out as the receiver's
/// class does, and a `Queue` leaves no gap.
fn native_array_remove_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let wanted = item_argument(args)?;
    let store = store_of(interp, receiver)?;
    let plain_wanted = interp.plain_string(wanted);
    let mut offset = 0;
    let found = loop {
        let slots = array_slots(interp, store)?;
        let Some(found) = slots[offset..]
            .iter()
            .position(super::slot_is_occupied)
            .map(|relative| offset + relative)
        else {
            break None;
        };
        let item = slots[found].expect("the search found an occupied slot");
        // As array_search does, keep the fast path only for comparisons
        // which cannot send Rexx messages. Preserve the raw offsets of
        // the snapshot: a callback may rearrange the receiver.
        if wanted != item && !(plain_wanted && interp.plain_string(item)) {
            let slots = slots_of(interp, receiver)?;
            for item in slots[found..].iter().flatten() {
                interp.roots.activity_mut().push_temp(*item);
            }
            let mut matched = None;
            for (offset, &slot) in slots.iter().enumerate().skip(found) {
                if let Some(item) = slot
                    && same_item(interp, wanted, item)?
                {
                    matched = Some((offset, item));
                    break;
                }
            }
            break matched;
        }
        if same_item(interp, wanted, item)? {
            break Some((found, item));
        }
        offset = found + 1;
    };
    if let Some((offset, item)) = found {
        if is_queue(interp, receiver) {
            array_splice(interp, receiver, offset, None)?;
        } else {
            clear_array_slot(interp, receiver, offset)?;
        }
        return Ok(Some(item));
    }
    Ok(Some(ObjRef::NIL))
}

/// `Array~supplier`: a `Supplier` over this array's items and indexes.
fn native_array_supplier(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let pairs = ordered_pairs(interp, receiver)?;
    let items: Vec<ObjRef> = pairs.iter().map(|(_, item)| *item).collect();
    let indexes: Vec<ObjRef> = pairs.into_iter().map(|(index, _)| index).collect();
    let items = array_of(interp, items);
    interp.roots.activity_mut().push_temp(items);
    let indexes = array_of(interp, indexes);
    interp.roots.activity_mut().push_temp(indexes);
    new_supplier(interp, items, indexes).map(Some)
}

/// Empties one slot of an array receiver.
fn clear_array_slot(interp: &mut Interp, receiver: ObjRef, offset: usize) -> Result<(), Failure> {
    let receiver = store_of(interp, receiver)?;
    match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.set_within(offset, None);
            Ok(())
        }
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

// ---- Array's own surface ----

/// Refuses `append`, `insert`, `delete` and `section` with 93.954 on an array that has several
/// dimensions, or none for good (`r[class.array.new.no-sizes]`).
fn single_dimension_only(
    interp: &mut Interp,
    receiver: ObjRef,
    method: &str,
) -> Result<(), Failure> {
    let receiver = store_of(interp, receiver)?;
    if dimensions_of(interp, receiver)?.is_some_and(|shape| shape.len() != 1) {
        return Err(Raised::single_dimension_only(method).into());
    }
    Ok(())
}

/// `Array~first` and `Array~last`: the INDEX of the outermost occupied slot,
/// or `.nil`.
fn array_end(
    interp: &mut Interp,
    receiver: ObjRef,
    take_last: bool,
    want_item: bool,
) -> Result<Option<ObjRef>, Failure> {
    let receiver = store_of(interp, receiver)?;
    let found = if take_last {
        last_item(interp, receiver)?.checked_sub(1)
    } else if super::array_item_count(interp, receiver)? == 0 {
        None
    } else {
        read_slots(interp, receiver, |slots| {
            slots.iter().position(super::slot_is_occupied)
        })?
    };
    let Some(offset) = found else {
        return Ok(Some(ObjRef::NIL));
    };
    if want_item {
        return Ok(Some(match array_slots(interp, receiver)?[offset] {
            Some(item) => item,
            None => ObjRef::NIL,
        }));
    }
    let dimensions = dimensions_of(interp, receiver)?;
    Ok(Some(subscript_object(
        interp,
        offset,
        dimensions.as_deref(),
    )))
}

fn native_array_first(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_end(interp, receiver, false, false)
}

fn native_array_last(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_end(interp, receiver, true, false)
}

fn native_array_first_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_end(interp, receiver, false, true)
}

fn native_array_last_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_end(interp, receiver, true, true)
}

/// `Array~next(index...)` and `Array~previous(index...)`: the nearest occupied
/// index on that side, or `.nil`.
fn array_step(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    forward: bool,
) -> Result<Option<ObjRef>, Failure> {
    // The index is read for the receiver itself, so a `Queue` reads an
    // Array index by `queue_index` rather than spreading it.
    let index;
    let args = match args {
        [Some(only)] => {
            index = [Some(queue_index(interp, receiver, *only, 1)?)];
            &index[..]
        }
        _ => args,
    };
    let store = store_of(interp, receiver)?;
    // r[class.queue.next]: a queue's `next` and `previous` take one argument,
    // and a second is 93.926 however many items the queue holds.
    if args.len() > 1 && is_queue(interp, receiver) {
        return Err(Raised::too_many_subscripts(1).into());
    }
    let receiver = store;
    // **An index past the end still steps.** Measured:
    // `.Array~of('a','b')~previous(5)` answers `2`, where bailing out on the
    // out-of-range subscript answers `.nil`.
    let position = match position_in(interp, receiver, args, IndexUse::Get)? {
        Some(position) => position,
        None => {
            // An `Array` index stands for its items as subscripts.
            let single = match args {
                [Some(only)] => match super::index_list(interp, *only, 1)? {
                    Some(list) if list.len() == 1 => list[0],
                    Some(_) => None,
                    None => Some(*only),
                },
                _ => None,
            };
            match single {
                Some(only) => super::positive_index(interp, only, 1)?,
                // **A subscript list with a component past its dimension is
                // past the array** (Deviation 120): `next` answers `.nil` and
                // `previous` the last item in `allItems` order.
                None if forward => return Ok(Some(ObjRef::NIL)),
                None => usize::MAX,
            }
        }
    };
    // Positions are 1-based. A forward step starts at the slot just
    // after it, and a backward step ends just before it. Borrow only that
    // part of the store and stop at the first occupied slot.
    let slots = array_slots(interp, receiver)?;
    let found = if forward {
        let start = position.min(slots.len());
        slots[start..]
            .iter()
            .position(super::slot_is_occupied)
            .map(|offset| start + offset)
    } else {
        let end = position.saturating_sub(1).min(slots.len());
        slots[..end].iter().rposition(super::slot_is_occupied)
    };
    let Some(offset) = found else {
        return Ok(Some(ObjRef::NIL));
    };
    let dimensions = dimensions_of(interp, receiver)?;
    Ok(Some(subscript_object(
        interp,
        offset,
        dimensions.as_deref(),
    )))
}

fn native_array_next(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_step(interp, receiver, args, true)
}

fn native_array_previous(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    array_step(interp, receiver, args, false)
}

/// `Array~append(item)`: puts `item` past the last slot and answers its index.
fn native_array_append(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = item_argument(args)?;
    let at = if let Some(Body::Array { slots, dimensions }) =
        interp.heap.get(receiver).map(|object| &object.body)
    {
        if dimensions.as_ref().is_some_and(|shape| shape.len() != 1) {
            return Err(Raised::single_dimension_only("APPEND").into());
        }
        append_to_array_body(interp, receiver, item, slots.last_item(), slots.len())?
    } else {
        single_dimension_only(interp, receiver, "APPEND")?;
        append_slot(interp, receiver, item)?
    };
    Ok(Some(interp.counted(at)))
}

/// `Array~insert(item [, index])`: puts `item` **after** `index` and shifts
/// the rest along, answering the index it landed on.
fn native_array_insert(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    single_dimension_only(interp, receiver, "INSERT")?;
    // **The item is optional**, unlike `append`'s: `insert` requires no
    // argument for it. Measured, `.Array~of('x','y')~insert` answers `3` and
    // leaves size 3 with items 2 -- an empty slot.
    let item = args.first().copied().flatten();
    let at = match args.get(1).copied() {
        // `.nil` is the front, which is the one spelling that is not an index
        // at all.
        Some(Some(index)) if index == ObjRef::NIL => 0,
        Some(Some(index)) => {
            // An Array index holding more than one item is too many subscripts
            // for a queue's one dimension (`r[class.queue.insert]`): the items
            // are counted, not the slots up to the last one.
            let held = interp.array_slots(index).map_or(0, |slots| {
                slots.iter().filter(|slot| slot.is_some()).count()
            });
            if held > 1 && is_queue(interp, receiver) {
                return Err(Raised::too_many_subscripts(1).into());
            }
            let position = single_subscript(interp, receiver, index, 2)?
                .ok_or_else(|| Raised::too_many_subscripts(1))?;
            // A queue takes a new item only after one it holds
            // (`r[class.queue.insert]`), where an array also takes one after
            // an empty slot or past its last item. `insert` validates the
            // index for an update, which extends rather than refusing, so a
            // position past the queue's extent is 93.966 too and never `put`'s
            // 93.918.
            if is_queue(interp, receiver) && position > last_item(interp, receiver)? {
                return Err(Raised::incorrect_queue_index(position).into());
            }
            position
        }
        // Omitted: after the last OCCUPIED slot, not the end of the array.
        Some(None) | None => last_item(interp, receiver)?,
    };
    splice_absorbing_slack(interp, receiver, at, item)?;
    Ok(Some(interp.counted(at + 1)))
}

/// `Array~delete(index...)`: takes the slot out, closes the gap and answers
/// the item.
pub(in crate::dispatch) fn native_array_delete(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // A required-argument check on the index comes FIRST and is 93.903, where
    // the index-validating family is 93.901.
    let index = item_argument(args)?;
    single_dimension_only(interp, receiver, "DELETE")?;
    one_subscript_list(interp, receiver, index, 1)?;
    let Some(position) = position_in(interp, receiver, args, IndexUse::Get)? else {
        return Ok(Some(ObjRef::NIL));
    };
    let held = match read_slots(interp, receiver, |slots| slots.get(position - 1).copied())? {
        Some(slot) => slot,
        None => return Ok(Some(ObjRef::NIL)),
    };
    array_splice(interp, receiver, position - 1, None)?;
    Ok(Some(held.unwrap_or(ObjRef::NIL)))
}

/// `Array~fill(item)`: puts `item` in every slot and answers the receiver.
fn native_array_fill(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = item_argument(args)?;
    // Through the store like everything else -- reaching `receiver` directly
    // made this the one row that worked on an `Array` and refused on a
    // subclass of one.
    let store = store_of(interp, receiver)?;
    match interp.heap.get_mut(store).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.fill(Some(item));
            Ok(Some(receiver))
        }
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// Refuses an `Array` index of more than one subscript to `insert` and `delete` with 93.926,
/// also on an array with no dimension yet, which these methods take as single-dimensional
/// (`r[class.array.insert]`, `r[class.array.delete]`). A list with a hole is 98.975 first, as
/// [`super::index_list`] reads it; a queue reads its index by [`queue_index`] instead.
fn one_subscript_list(
    interp: &mut Interp,
    receiver: ObjRef,
    value: ObjRef,
    position: usize,
) -> Result<(), Failure> {
    if is_queue(interp, receiver) {
        return Ok(());
    }
    match super::index_list(interp, value, position)? {
        Some(spread) if spread.len() > 1 => Err(Raised::too_many_subscripts(1).into()),
        _ => Ok(()),
    }
}

/// The one subscript `insert` and `section` take, as a single-dimensional
/// receiver reads it: an `Array` argument stands for the subscripts it holds,
/// and exactly one of them is a position. Multiple subscripts on a
/// dimensionless array yield no position. `position` is the argument's
/// place in the method's argument list.
///
/// A queue reads an `Array` index by [`queue_index`] instead.
fn single_subscript(
    interp: &mut Interp,
    receiver: ObjRef,
    value: ObjRef,
    position: usize,
) -> Result<Option<usize>, Failure> {
    if interp.array_slots(value).is_none() {
        return super::positive_index(interp, value, position).map(Some);
    }
    if is_queue(interp, receiver) {
        let index = queue_index(interp, receiver, value, position)?;
        return super::positive_index(interp, index, position).map(Some);
    }
    let spread = super::index_list(interp, value, position)?.unwrap_or_default();
    match spread[..] {
        [] => Err(Raised::not_enough_method_arguments(position).into()),
        [Some(only)] => super::positive_index(interp, only, position).map(Some),
        [None] => Err(Raised::missing_array_element(1).into()),
        _ if super::array_is_fixed_dimension(interp, receiver)? => {
            Err(Raised::too_many_subscripts(1).into())
        }
        _ => Ok(None),
    }
}

/// `Array~section(start [, count])`: a new array over that run.
fn native_array_section(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // The dimension check comes FIRST here and the required argument second,
    // which is the opposite order from `delete`.
    single_dimension_only(interp, receiver, "SECTION")?;
    let start = item_argument(args)?;
    let start = single_subscript(interp, receiver, start, 1)?;
    // The count is an optional length argument, so one that is not a
    // non-negative whole number is 93.923. It reads an `Array` as the string
    // request does, as its items' lines, and a refusal names the Array.
    let count = match args.get(1).copied().flatten() {
        Some(count) if interp.array_slots(count).is_some() => {
            let lines = interp.required_string_value(count)?;
            match super::super::optional_length_argument(interp, &[Some(lines)], 0) {
                Ok(count) => count,
                Err(_) => {
                    let found = interp.error_name_text(count)?;
                    return Err(Raised::invalid_length(&found).into());
                }
            }
        }
        _ => super::super::optional_length_argument(interp, args, 1)?,
    };
    let Some(start) = start else {
        return Ok(Some(same_class_array(interp, receiver, Vec::new())?));
    };
    // Coercion can run Rexx code that changes the receiver's slots.
    let taken = read_slots(interp, receiver, |slots| {
        let offset = start.saturating_sub(1).min(slots.len());
        let available = slots.len() - offset;
        let count = count.map_or(available, |count| count.min(available));
        #[cfg(test)]
        super::note_slots_copied(count);
        slots[offset..offset + count].to_vec()
    })?;
    Ok(Some(same_class_array(interp, receiver, taken)?))
}

/// `Array~dimensions`: an `Array` of the extents.
fn native_array_dimensions(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // **A single-dimensional array answers its SIZE, not the extent it was
    // fixed at.** For one, `dimensions` is an array of its size,
    // and only an array of several dimensions, or of none for good, reports
    // the stored shape. Measured:
    // `.Array~new(0)~append('q')` then `~dimensions` is `1` -- and
    // `.Array~of()` the same -- where reading the fixed list answered the
    // stale `0`.
    let extents = match dimensions_of(interp, receiver)? {
        Some(shape) if shape.len() != 1 => shape,
        _ => vec![read_slots(interp, receiver, <[_]>::len)?],
    };
    let items = extents
        .into_iter()
        .map(|extent| interp.counted(extent))
        .collect();
    Ok(Some(array_of(interp, items)))
}

/// A new array of the receiver's own class over `slots`: the object its class's
/// `new` makes, with each item of `slots` put in the slot of its place.
fn same_class_array(
    interp: &mut Interp,
    receiver: ObjRef,
    slots: Vec<Option<ObjRef>>,
) -> Result<ObjRef, Failure> {
    if interp.array_slots(receiver).is_some() {
        let store = interp.alloc_charged(BehaviourId::ARRAY, Body::array(slots));
        interp.roots.activity_mut().push_temp(store);
        return Ok(store);
    }
    let class = interp
        .class_of_value(receiver)
        .ok_or_else(|| Failure::from(crate::Raised::receiver_kind("Array")))?;
    // The receiver's class is sent `new` with the size, as `new` for an
    // `Array` or a `Queue` makes the object and sends its `init`; the slots
    // then go into the object's store.
    let size = interp.counted(slots.len());
    let caller = interp.caller();
    let object = interp
        .send_message(class, b"NEW", None, &[Some(size)], caller)?
        .ok_or_else(|| Failure::from(Raised::no_result(b"NEW")))?;
    interp.roots.activity_mut().push_temp(object);
    let store = store_of(interp, object)?;
    let Some(body) = interp.heap.get_mut(store).map(|object| &mut object.body) else {
        return Err(crate::Raised::receiver_kind("Array").into());
    };
    if !matches!(body, Body::Array { .. }) {
        return Err(crate::Raised::receiver_kind("Array").into());
    }
    let before = body.held_bytes();
    // Each item goes into the slot of its place in what `new` made, which
    // keeps its shape, its size where that is larger and the items of the
    // places that `slots` leaves empty.
    if let Body::Array { slots: store, .. } = body {
        for (at, item) in slots.into_iter().enumerate() {
            if item.is_some() && !store.set_within(at, item) {
                store.resize(at + 1);
                store.set(at, item);
            }
        }
    }
    let after = body.held_bytes();
    interp.charge_growth(after.saturating_sub(before));
    interp.heap.release_body_bytes(before.saturating_sub(after));
    Ok(object)
}

/// [`array_splice_slot`], except that a trailing empty slot absorbs the shift
/// instead of the array growing.
fn splice_absorbing_slack(
    interp: &mut Interp,
    receiver: ObjRef,
    at: usize,
    item: Option<ObjRef>,
) -> Result<(), Failure> {
    // **Slack the array ALREADY had**, not slack the insert just created.
    // Measured: `.Array~new(4)~insert('j')` leaves size 4, where
    // `.Array~of('x','y')~insert` -- whose last slot is occupied -- leaves
    // size 3.
    let slack = read_slots(interp, receiver, |slots| slots.last() == Some(&None))?;
    // Growing to `at` is not slack the array already had.
    let length = read_slots(interp, receiver, <[_]>::len)?;
    if at > length {
        array_grow(interp, receiver, at)?;
    }
    array_splice_slot(interp, receiver, at, item)?;
    if !slack {
        return Ok(());
    }
    let store = store_of(interp, receiver)?;
    match interp.heap.get_mut(store).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            if slots.last() == Some(&None) {
                slots.pop();
            }
            Ok(())
        }
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// `Array`'s collection-surface methods, chained into `ObjectModel::build`
/// after its sort family.
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Array", "APPEND", Arity::Fixed(1), native_array_append),
    ("Array", "DELETE", Arity::Fixed(1), native_array_delete),
    (
        "Array",
        "DIMENSIONS",
        Arity::Fixed(0),
        native_array_dimensions,
    ),
    ("Array", "FILL", Arity::Fixed(1), native_array_fill),
    ("Array", "FIRST", Arity::Fixed(0), native_array_first),
    (
        "Array",
        "FIRSTITEM",
        Arity::Fixed(0),
        native_array_first_item,
    ),
    ("Array", "INSERT", Arity::Fixed(2), native_array_insert),
    ("Array", "LAST", Arity::Fixed(0), native_array_last),
    ("Array", "LASTITEM", Arity::Fixed(0), native_array_last_item),
    ("Array", "NEXT", Arity::Counted, native_array_next),
    ("Array", "PREVIOUS", Arity::Counted, native_array_previous),
    ("Array", "SECTION", Arity::Fixed(2), native_array_section),
    (
        "Array",
        "ALLINDEXES",
        Arity::Fixed(0),
        native_array_all_indexes,
    ),
    ("Array", "ALLITEMS", Arity::Fixed(0), native_array_all_items),
    ("Array", "EMPTY", Arity::Fixed(0), native_array_empty),
    ("Array", "HASINDEX", Arity::Counted, native_array_has_index),
    ("Array", "HASITEM", Arity::Fixed(1), native_array_has_item),
    ("Array", "INDEX", Arity::Fixed(1), native_array_index),
    ("Array", "ISEMPTY", Arity::Fixed(0), native_array_is_empty),
    (
        "Array",
        "MAKEARRAY",
        Arity::Fixed(0),
        native_array_make_array,
    ),
    ("Array", "REMOVE", Arity::Counted, native_array_remove),
    (
        "Array",
        "REMOVEITEM",
        Arity::Fixed(1),
        native_array_remove_item,
    ),
    ("Array", "SUPPLIER", Arity::Fixed(0), native_array_supplier),
];

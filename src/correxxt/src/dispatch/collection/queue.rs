//! `Queue`'s primitive methods, over the Array-shaped store its parent module
//! keeps.

use super::{
    Arity, Body, Cleared, Failure, IndexUse, Interp, NativeMethod, ObjRef, Raised, append_slot,
    array_position, array_slots, array_splice, array_splice_slot, is_queue, item_argument,
    native_array_delete, queue_bound, queue_index, store_of,
};

// ---- Queue ----

/// `Queue~init([size])`: validates the optional capacity the way every
/// collection's does, and gives the instance the array that holds its items.
fn native_queue_init(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    super::optional_length_argument(interp, args, 0)?;
    // A second `INIT` keeps the contents the instance already holds.
    store_of(interp, receiver)?;
    Ok(None)
}

/// `Queue~queue(item)`: adds at the **end**.
fn native_queue_queue(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = item_argument(args)?;
    // Past the last ITEM, as `append` is: a queue emptied after holding two
    // starts again at index 1, and `peek` reads that slot.
    append_slot(interp, receiver, item)?;
    Ok(None)
}

/// `Queue~push(item)`: adds at the **front**.
fn native_queue_push(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = item_argument(args)?;
    let store = store_of(interp, receiver)?;
    array_splice_slot(interp, store, 0, Some(item))?;
    Ok(None)
}

/// `Queue~peek`: the front item without removing it, or `.nil` for an empty
/// queue.
fn native_queue_peek(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = store_of(interp, receiver)?;
    Ok(Some(match array_slots(interp, store)?.first() {
        Some(Some(item)) => *item,
        Some(None) | None => ObjRef::NIL,
    }))
}

/// `Queue~pull`: takes the front item off and answers it, or `.nil`.
fn native_queue_pull(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = store_of(interp, receiver)?;
    let front = match array_slots(interp, store)?.first() {
        Some(Some(item)) => *item,
        Some(None) | None => return Ok(Some(ObjRef::NIL)),
    };
    array_splice(interp, store, 0, None)?;
    Ok(Some(front))
}

/// `Queue~delete(index)` and `Queue~remove(index)`, which are **one body**
/// where `Array` has two.
fn native_queue_delete(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    native_array_delete(interp, cleared, receiver, args)
}

/// `Queue~put(item, index)` and `Queue~[index] = item`: replaces rather than
/// growing.
fn native_queue_put(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let item = item_argument(args)?;
    let Some(index) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    let store = store_of(interp, receiver)?;
    let refuse = |interp: &mut Interp| {
        let written = match interp.error_name_text(index) {
            Ok(written) => written,
            Err(failure) => return failure,
        };
        Failure::from(Raised::incorrect_list_index(&written))
    };
    let subscript = queue_index(interp, receiver, index, 2)?;
    // An index past the last item is 93.966 before anything else can refuse,
    // and never the 93.918 an unheld index would answer.
    let position = super::positive_index(interp, subscript, 2)?;
    queue_bound(interp, receiver, position)?;
    let Some(position) = array_position(interp, store, &[Some(subscript)], IndexUse::Get)? else {
        return Err(refuse(interp));
    };
    match interp.heap.get_mut(store).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.set(position - 1, Some(item));
            Ok(None)
        }
        _ => Err(Raised::receiver_kind(&interp.receiver_kind_name("Array")).into()),
    }
}

/// `Queue~at(index)` and `Queue~[index]`: `Array`'s `at` over the store.
fn native_queue_at(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = store_of(interp, receiver)?;
    // r[class.queue.at]: a queue's `at` takes one argument, and a second is
    // 93.926 however many items the queue holds.
    if args.len() > 1 && is_queue(interp, receiver) {
        return Err(Raised::too_many_subscripts(1).into());
    }
    if let [Some(only)] = args {
        let index = queue_index(interp, receiver, *only, 1)?;
        return super::native_array_at_for(interp, cleared, store, &[Some(index)]);
    }
    super::native_array_at_for(interp, cleared, store, args)
}

/// `Queue~items`: how many slots of the store hold an object.
fn native_queue_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = store_of(interp, receiver)?;
    let items = crate::dispatch::array::array_item_count(interp, store)?;
    Ok(Some(interp.counted(items)))
}

/// `Queue~size`: a queue's size is its item count and not its slot count,
/// because `Size` is bound to `items` -- measured, a queue emptied after
/// holding two answers `size 0`.
fn native_queue_size(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    native_queue_items(interp, cleared, receiver, args)
}

/// `Queue`'s primitive methods, chained into `ObjectModel::build` beside
/// [`super::super::NATIVE_METHODS`].
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Queue", "AT", Arity::Counted, native_queue_at),
    ("Queue", "[]", Arity::Counted, native_queue_at),
    ("Queue", "ITEMS", Arity::Fixed(0), native_queue_items),
    ("Queue", "SIZE", Arity::Fixed(0), native_queue_size),
    ("Queue", "INIT", Arity::Fixed(1), native_queue_init),
    ("Queue", "QUEUE", Arity::Fixed(1), native_queue_queue),
    ("Queue", "PUSH", Arity::Fixed(1), native_queue_push),
    ("Queue", "PEEK", Arity::Fixed(0), native_queue_peek),
    ("Queue", "PULL", Arity::Fixed(0), native_queue_pull),
    ("Queue", "DELETE", Arity::Fixed(1), native_queue_delete),
    ("Queue", "REMOVE", Arity::Fixed(1), native_queue_delete),
    ("Queue", "PUT", Arity::Fixed(2), native_queue_put),
    ("Queue", "[]=", Arity::Fixed(2), native_queue_put),
];

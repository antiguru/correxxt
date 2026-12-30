//! `Array`'s sort family: `sort`, `sortWith` and their stable twins.

mod merge;
mod strings;

use super::collection::{item_argument, read_slots, store_of};
use super::{
    Arity, Body, Cleared, Failure, Interp, NativeMethod, ObjRef, Raised, array_resize, array_slots,
    whole_comparison,
};

// ---- the sort family ----

/// The receiver's first `items` slots, which are what the sort family sorts:
/// 98.975 at the first of them that is empty. Slots past them are left as they
/// are.
fn leading_items(interp: &mut Interp, receiver: ObjRef) -> Result<Vec<ObjRef>, Failure> {
    let receiver = store_of(interp, receiver)?;
    let slots = array_slots(interp, receiver)?;
    let count = slots.iter().flatten().count();
    let mut items = Vec::with_capacity(count);
    for (offset, slot) in slots.iter().take(count).enumerate() {
        match slot {
            Some(item) => items.push(*item),
            None => return Err(Raised::missing_array_element(offset + 1).into()),
        }
    }
    Ok(items)
}

/// How the sort family orders two items.
enum Order {
    /// The default: send `compareTo` to the first item.
    CompareTo,
    /// `sortWith`: send `compare(first, second)` to the comparator.
    With(ObjRef),
}

fn order_of(
    interp: &mut Interp,
    order: &Order,
    left: ObjRef,
    right: ObjRef,
) -> Result<i64, Failure> {
    let caller = interp.caller();
    let answer = match order {
        Order::CompareTo => {
            interp.send_message(left, b"COMPARETO", None, &[Some(right)], caller)?
        }
        Order::With(comparator) => interp.send_message(
            *comparator,
            b"COMPARE",
            None,
            &[Some(left), Some(right)],
            caller,
        )?,
    };
    let name: &[u8] = match order {
        Order::CompareTo => b"COMPARETO",
        Order::With(_) => b"COMPARE",
    };
    let Some(answer) = answer else {
        return Err(Raised::no_result(name).into());
    };
    // The answer is a number, so `'-1.0'` counts as -1.
    // An answer that is not a string is converted to one, which may run its
    // methods, so it is held meanwhile.
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(answer);
    let Some(value) = whole_comparison(interp, answer)? else {
        let found = interp.error_name_text(answer)?;
        return Err(match order {
            Order::CompareTo => Raised::compare_to_result_not_whole(&found).into(),
            Order::With(_) => Raised::compare_result_not_whole(&found).into(),
        });
    };
    interp.roots.activity_mut().pop_frame(frame);
    Ok(value)
}

/// `items` in the order that `order` gives (`class.array.sort`). The caller holds every item for
/// the time of the call.
fn sorted(interp: &mut Interp, order: &Order, items: Vec<ObjRef>) -> Result<Vec<ObjRef>, Failure> {
    if let Some(sorted) = strings::sorted(interp, order, &items) {
        return Ok(sorted);
    }
    // The later of two items is the one that is sent `compareTo`, or is the comparator's first
    // argument.
    merge::sort(items, |later, earlier| {
        Ok(order_of(interp, order, later, earlier)? < 0)
    })
}

/// Writes `items` back over the receiver's slots, which is what makes the
/// sort family sort **in place**: measured, `p = .Array~of('b','a')` then
/// `q = p~sort` leaves `p` reading `a,b` and `q` is that same array. A receiver
/// that a comparison has made shorter than `items` gets their length again.
fn write_back(interp: &mut Interp, receiver: ObjRef, items: Vec<ObjRef>) -> Result<(), Failure> {
    if read_slots(interp, receiver, |slots| slots.len())? < items.len() {
        array_resize(interp, receiver, items.len())?;
    }
    let receiver = store_of(interp, receiver)?;
    match interp.heap.get_mut(receiver).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            slots.overwrite(items);
            Ok(())
        }
        _ => Err(crate::Raised::receiver_kind("Array").into()),
    }
}

/// Sorts the receiver's leading items in place. `unsorted` is the most items
/// the method answers for without looking at its slots: none for `sort` and
/// one for `sortWith`.
fn sort_by(
    interp: &mut Interp,
    receiver: ObjRef,
    order: &Order,
    unsorted: usize,
) -> Result<Option<ObjRef>, Failure> {
    let before = read_slots(interp, receiver, |slots| slots.iter().flatten().count())?;
    if before <= unsorted {
        return Ok(Some(receiver));
    }
    let items = leading_items(interp, receiver)?;
    // The whole run is held across every `COMPARE`/`COMPARETO`, each of which
    // runs Rexx that may empty the receiver -- so the items are rooted for
    // the duration rather than living only in the `Vec`.
    for item in &items {
        interp.roots.activity_mut().push_temp(*item);
    }
    let sorted = pinned!(
        interp,
        crate::pinning::PinKind::SortComparator,
        sorted(interp, order, items)
    )?;
    // The items the receiver held when the sort began fill its first slots, also
    // where a comparison changed it since; what lies past them stays
    // (r[class.array.sort.changed]).
    write_back(interp, receiver, sorted)?;
    Ok(Some(receiver))
}

/// `Array~sort` and `Array~stableSort`, which share one body.
fn native_array_sort(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    interp.primitive_level(receiver, b"SORT", args, |interp| {
        sort_by(interp, receiver, &Order::CompareTo, 0)
    })
}

/// `Array~stableSort`, [`native_array_sort`] under its own name.
fn native_array_stable_sort(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    interp.primitive_level(receiver, b"STABLESORT", args, |interp| {
        sort_by(interp, receiver, &Order::CompareTo, 0)
    })
}

/// `Array~sortWith(comparator)` and `Array~stableSortWith(comparator)`, which
/// share one body.
fn native_array_sort_with(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let comparator = item_argument(args)?;
    sort_by(interp, receiver, &Order::With(comparator), 1)
}

/// `Array`'s sort methods, chained into `ObjectModel::build` ahead of the
/// rest of `Array`'s collection surface.
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Array", "SORT", Arity::Fixed(0), native_array_sort),
    (
        "Array",
        "STABLESORT",
        Arity::Fixed(0),
        native_array_stable_sort,
    ),
];

/// The sort methods whose comparator's `compare` runs under the method's own
/// stack frame.
pub(in crate::dispatch) const LEVELED_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Array", "SORTWITH", Arity::Fixed(1), native_array_sort_with),
    (
        "Array",
        "STABLESORTWITH",
        Arity::Fixed(1),
        native_array_sort_with,
    ),
];

//! `Supplier`'s primitive methods, and the constructor every collection's
//! `supplier` method builds one with.

use std::rc::Rc;

use super::super::array::collection_store;
use super::{
    Arity, ArrayArgument, Body, Cleared, Decoded, Failure, Interp, NativeMethod, ObjRef, Raised,
    array_argument_object, array_slots, is_queue, new_instance, pool_variable,
};

/// The `Supplier` state's three names, bound in the receiver's own pool under
/// the `Supplier` class as scope.
const SUPPLIER_ITEMS: &[u8] = b"ITEMS";

const SUPPLIER_INDEXES: &[u8] = b"INDEXES";

const SUPPLIER_POSITION: &[u8] = b"POSITION";

/// The state's three names as the pool keeps them, made once and bound as
/// copies, so a supplier's own entries are recognised by identity before any
/// name is compared byte by byte.
pub(crate) struct SupplierNames([Rc<[u8]>; 3]);

impl Default for SupplierNames {
    fn default() -> SupplierNames {
        SupplierNames([SUPPLIER_ITEMS, SUPPLIER_INDEXES, SUPPLIER_POSITION].map(Rc::from))
    }
}

/// The pair of arrays `allItems` or `allIndexes` collected, held by the
/// library's Rexx code through [`collected`]; `.nil` or absent before the
/// first call and after every `init` (r[class.supplier.init],
/// r[class.supplier.deviation.138]). A copy carries it, so the two answer the
/// same arrays (r[class.supplier.copy]).
const SUPPLIER_COLLECTED: &[u8] = b"COLLECTED";

// ---- Supplier ----

/// A `Supplier` over `items` and `indexes`, positioned at the first pair.
pub(in crate::dispatch) fn new_supplier(
    interp: &mut Interp,
    items: ObjRef,
    indexes: ObjRef,
) -> Result<ObjRef, Failure> {
    let class = interp.object_model().held.supplier;
    let object = new_instance(interp, class)?;
    interp.roots.activity_mut().push_temp(object);
    store_supplier(interp, object, items, indexes, 0);
    Ok(object)
}

fn store_supplier(
    interp: &mut Interp,
    receiver: ObjRef,
    items: ObjRef,
    indexes: ObjRef,
    position: usize,
) {
    let scope = interp.object_model().held.supplier;
    let position = interp.counted(position);
    let [items_name, indexes_name, position_name] = interp.supplier_names.0.clone();
    interp.set_pool_variables(
        receiver,
        scope,
        &[
            (&items_name, items),
            (&indexes_name, indexes),
            (&position_name, position),
        ],
    );
}

/// Moves the supplier to `position`, leaving its arrays bound as they are.
fn store_position(interp: &mut Interp, receiver: ObjRef, position: usize) {
    let scope = interp.object_model().held.supplier;
    let position = interp.counted(position);
    let name = Rc::clone(&interp.supplier_names.0[2]);
    interp.set_pool_variable_shared(receiver, scope, &name, position);
}

/// The state as [`store_supplier`] binds it: the first three entries of the
/// `Supplier` scope, holding the names [`SupplierNames`] made. `None` where
/// the pool holds them otherwise, which a by-name lookup still reads.
fn shared_state(interp: &Interp, receiver: ObjRef, scope: ObjRef) -> Option<[ObjRef; 3]> {
    let Some(Body::Instance { pools, .. }) = interp.heap.get(receiver).map(|object| &object.body)
    else {
        return None;
    };
    let [items, indexes, position] = pools.leading::<3>(scope)?;
    let [items_name, indexes_name, position_name] = &interp.supplier_names.0;
    (Rc::ptr_eq(&items.name, items_name)
        && Rc::ptr_eq(&indexes.name, indexes_name)
        && Rc::ptr_eq(&position.name, position_name))
    .then_some([items.value, indexes.value, position.value])
}

/// The supplier's two arrays and its 0-based position, or the refusal a
/// receiver that is not one gets.
fn supplier_state(
    interp: &mut Interp,
    receiver: ObjRef,
) -> Result<(ObjRef, ObjRef, usize), Failure> {
    let scope = interp.object_model().held.supplier;
    let found = match shared_state(interp, receiver, scope) {
        Some([items, indexes, position]) => (Some(items), Some(indexes), Some(position)),
        None => (
            pool_variable(interp, receiver, scope, SUPPLIER_ITEMS),
            pool_variable(interp, receiver, scope, SUPPLIER_INDEXES),
            pool_variable(interp, receiver, scope, SUPPLIER_POSITION),
        ),
    };
    let (Some(items), Some(indexes), Some(position)) = found else {
        // An instance of a subclass whose `init` never reached `Supplier`'s
        // has no state yet (r[class.supplier.deviation.135]); a receiver that
        // is no supplier at all is a borrowed method.
        let supplier = interp.class_of_value(receiver);
        if supplier.is_some_and(|class| interp.classes().is_a(class, scope)) {
            let shown = interp.error_name_text(receiver)?;
            return Err(crate::Raised::syntax(98, 901, vec![shown]).into());
        }
        return Err(crate::Raised::receiver_kind("Supplier").into());
    };
    let Decoded::SmallInt(position) = position.decode() else {
        unreachable!("the position this crate stored is a small integer")
    };
    Ok((
        items,
        indexes,
        usize::try_from(position).expect("a position this crate stored"),
    ))
}

/// The pairs `supplier` has left, index then item with an empty slot read as
/// `.nil`, leaving it at its end: `createMethodDictionary`'s walk, which
/// calls `SupplierClass`'s own `available`, `item`, `index` and `next` rather
/// than sending them.
pub(in crate::dispatch) fn drain_supplier(
    interp: &mut Interp,
    supplier: ObjRef,
) -> Result<Vec<(ObjRef, ObjRef)>, Failure> {
    let (items, indexes, position) = supplier_state(interp, supplier)?;
    let item_slots = array_slots(interp, items)?.to_vec();
    let index_slots = array_slots(interp, indexes)?;
    let pairs = (position..item_slots.len())
        .map(|at| {
            let index = index_slots.get(at).copied().flatten();
            let item = item_slots[at];
            (index.unwrap_or(ObjRef::NIL), item.unwrap_or(ObjRef::NIL))
        })
        .collect();
    store_supplier(interp, supplier, items, indexes, item_slots.len());
    Ok(pairs)
}

/// How many pairs the supplier still has, measured from the current position
/// against its ITEMS array.
fn supplier_remaining(interp: &mut Interp, receiver: ObjRef) -> Result<usize, Failure> {
    let (items, _, position) = supplier_state(interp, receiver)?;
    let items = array_slots(interp, items)?.len();
    Ok(items.saturating_sub(position))
}

/// `Supplier~available`: whether a pair is still there.
fn native_supplier_available(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let remaining = supplier_remaining(interp, receiver)?;
    Ok(Some(crate::eval::logical(remaining > 0)))
}

/// `Supplier~item` and `Supplier~index`: the current pair's halves.
fn supplier_half(
    interp: &mut Interp,
    receiver: ObjRef,
    take_items: bool,
) -> Result<Option<ObjRef>, Failure> {
    let (items, indexes, position) = supplier_state(interp, receiver)?;
    if array_slots(interp, items)?.len() <= position {
        return Err(Raised::no_more_supplier_items().into());
    }
    let side = if take_items { items } else { indexes };
    Ok(Some(match array_slots(interp, side)?.get(position) {
        Some(Some(value)) => *value,
        Some(None) | None => ObjRef::NIL,
    }))
}

fn native_supplier_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    supplier_half(interp, receiver, true)
}

fn native_supplier_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    supplier_half(interp, receiver, false)
}

/// `Supplier~next`: steps to the next pair, raising 93.937 past the end.
fn native_supplier_next(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (items, _, position) = supplier_state(interp, receiver)?;
    if array_slots(interp, items)?.len() <= position {
        return Err(Raised::no_more_supplier_items().into());
    }
    store_position(interp, receiver, position + 1);
    Ok(None)
}

/// One of `init`'s arguments as the array the supplier holds. An answer of
/// `request` with `ARRAY` that is an instance of an `Array` subclass is kept
/// as it is, which [`array_argument_object`] would refuse.
fn supplier_array(interp: &mut Interp, value: ObjRef) -> Result<ObjRef, Failure> {
    if interp.array_body(value).is_some() {
        return array_argument_object(interp, value, ArrayArgument::Positional);
    }
    if let Some(answer) = interp.request_array_value(value)? {
        interp.roots.activity_mut().push_temp(answer);
        let store = collection_store(interp, answer);
        // A `Queue` or `CircularQueue` keeps its items in an array store too,
        // and is refused all the same.
        if !is_queue(interp, answer)
            && let Some((_, dimensions)) = interp.array_body(store)
            && dimensions.is_none_or(|held| held.len() == 1)
        {
            return Ok(answer);
        }
    }
    let found = interp.error_name_text(value)?;
    Err(Raised::object_not_single_dimensional(&found).into())
}

/// `Supplier~init(items, indexes)`.
fn native_supplier_init(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let mut sides = Vec::with_capacity(2);
    for position in [1, 2] {
        let Some(value) = args.get(position - 1).copied().flatten() else {
            return Err(Raised::missing_method_argument(position).into());
        };
        // A `List` or a `Queue` is converted and the CONVERTED array is what
        // the supplier keeps -- measured, `.Supplier~new(.List~of('a'),
        // .List~of('h'))` answers `1 a h`. An argument that already is an
        // array is kept as it stands, object identity and all.
        sides.push(supplier_array(interp, value)?);
    }
    store_supplier(interp, receiver, sides[0], sides[1], 0);
    let scope = interp.object_model().held.supplier;
    interp.set_pool_variable(receiver, scope, SUPPLIER_COLLECTED, ObjRef::NIL);
    Ok(None)
}

/// `correxxt_supplier_collected([pair])`: the library's cache of what
/// `allItems` and `allIndexes` collected (r[class.supplier.allitems]). With
/// no argument it answers the pair stored last, or `.nil` when there is none;
/// with one it stores it, and `.nil` drops what was stored. It reads no other
/// state, so a `StreamSupplier`, whose entries are not in the arrays of this
/// file, keeps its pair the same way.
pub(in crate::dispatch) fn collected(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let scope = interp.object_model().held.supplier;
    match args.first().copied().flatten() {
        Some(pair) => {
            interp.set_pool_variable(receiver, scope, SUPPLIER_COLLECTED, pair);
            Ok(None)
        }
        None => Ok(Some(
            pool_variable(interp, receiver, scope, SUPPLIER_COLLECTED).unwrap_or(ObjRef::NIL),
        )),
    }
}

/// `correxxt_supplier_check`: nothing where the supplier is set up, and the
/// refusal of one that is not (r[class.supplier.deviation.135]). It sends
/// nothing.
pub(in crate::dispatch) fn check_set_up(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    supplier_state(interp, receiver)?;
    Ok(None)
}

/// `Supplier`'s primitive methods, chained into `ObjectModel::build` beside
/// [`super::super::NATIVE_METHODS`].
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    (
        "Supplier",
        "AVAILABLE",
        Arity::Fixed(0),
        native_supplier_available,
    ),
    ("Supplier", "INIT", Arity::Fixed(2), native_supplier_init),
    ("Supplier", "INDEX", Arity::Fixed(0), native_supplier_index),
    ("Supplier", "ITEM", Arity::Fixed(0), native_supplier_item),
    ("Supplier", "NEXT", Arity::Fixed(0), native_supplier_next),
];

#[cfg(test)]
mod tests;

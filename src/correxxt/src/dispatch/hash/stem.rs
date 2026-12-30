//! `Stem`'s primitive methods.

use correxxt_core::HeldBytes;

use super::{
    Arity, ArrayArgument, Body, Cleared, Failure, Interp, NativeMethod, ObjRef, Raised,
    array_argument, insert, new_instance, refusal_outside, required_string_argument,
};

// ---- `Stem` ----

/// The value a tail read answers.
fn stem_read(interp: &mut Interp, receiver: ObjRef, tail: &[u8]) -> ObjRef {
    let (held, default, name) = match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem {
            tails,
            default,
            name,
            exposed,
        }) => (
            match crate::stem::exposed_home(exposed, tail) {
                // The compound-variable lookup answers the exposed tail's real
                // variable, as the variable read does.
                Some(home) => Some(interp.tail_value(home, tail)),
                None => tails.get(tail),
            },
            *default,
            name.as_ref().to_vec(),
        ),
        _ => return ObjRef::NIL,
    };
    match held {
        Some(Some(value)) => value,
        Some(None) => {
            let mut derived = name;
            derived.extend_from_slice(tail);
            interp.text_built(derived)
        }
        None => default.unwrap_or_else(|| {
            let mut derived = name;
            derived.extend_from_slice(tail);
            interp.text_built(derived)
        }),
    }
}

fn native_stem_at(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"[]")?;
    // No index, or only omitted ones, names the stem's default, never the null
    // tail.
    if args.iter().all(Option::is_none) {
        return Ok(Some(stem_default(interp, receiver)));
    }
    let tail = stem_tail(interp, args)?;
    Ok(Some(stem_read(interp, receiver, &tail)))
}

/// What a read with no index answers: the default, or the stem's name when it
/// has none.
fn stem_default(interp: &mut Interp, receiver: ObjRef) -> ObjRef {
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem {
            default: Some(default),
            ..
        }) => *default,
        Some(Body::Stem { name, .. }) => {
            let name = name.as_ref().to_vec();
            interp.text_built(name)
        }
        _ => ObjRef::NIL,
    }
}

/// The value is argument one and the subscripts follow it, as `Array~put`'s
/// do.
fn native_stem_put(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"[]=")?;
    let value = super::collection::item_argument(args)?;
    // No tail: `value` becomes the default and every tail is cleared.
    if args.len() == 1 {
        if is_stem(interp, value) {
            return Err(Raised::syntax(98, 976, Vec::new()).into());
        }
        interp.detach_exposed_tails(receiver);
        if let Some(Body::Stem {
            default,
            tails,
            exposed,
            ..
        }) = interp.heap.get_mut(receiver).map(|held| &mut held.body)
        {
            *default = Some(value);
            let before = tails.held_bytes();
            tails.clear();
            *exposed = None;
            let after = tails.held_bytes();
            interp.heap.release_body_bytes(before - after);
        }
        return Ok(None);
    }
    let tail = stem_tail(interp, args.get(1..).unwrap_or_default())?;
    stem_write(interp, receiver, tail, Some(value));
    Ok(None)
}

/// The stem an `EXPOSE` made `tail` of `receiver` belong to, if one did.
fn exposed_tail(interp: &Interp, receiver: ObjRef, tail: &[u8]) -> Option<ObjRef> {
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { exposed, .. }) => crate::stem::exposed_home(exposed, tail),
        _ => None,
    }
}

/// Whether `receiver` is a stem, which is what every row below needs and what
/// the shared bodies must not be given.
fn is_stem(interp: &Interp, receiver: ObjRef) -> bool {
    matches!(
        interp.heap.get(receiver).map(|object| &object.body),
        Some(Body::Stem { .. })
    )
}

/// The scope-pool entry, under `Stem`'s scope, that holds a `Stem` subclass
/// instance's `Body::Stem`.
pub(in crate::dispatch) const STEM_STORE: &[u8] = b"STEM";

impl Interp {
    /// The `Body::Stem` a `Stem` subclass instance holds, or `None` for any
    /// other value.
    pub(crate) fn stem_subclass_store(&self, value: ObjRef) -> Option<ObjRef> {
        match &self.heap.get(value)?.body {
            Body::Instance { pools, .. } => self.stem_store_in(pools),
            _ => None,
        }
    }

    /// [`Interp::stem_subclass_store`] over an instance's pools: the one
    /// entry the `Stem` scope's pool holds, found by the scope alone, which
    /// keeps the test free of a name comparison on the string-value path.
    pub(crate) fn stem_store_in(&self, pools: &correxxt_core::ScopePools) -> Option<ObjRef> {
        let scope = self.object_model.as_ref()?.held.stem;
        pools.entries(scope).first().map(|entry| entry.value)
    }

    /// Drops `tail` where the stem holds it, and leaves a tail it never held
    /// absent.
    pub(crate) fn stem_drop_element(&mut self, stem: ObjRef, tail: &[u8]) {
        let held = exposed_tail(self, stem, tail).is_some()
            || matches!(
                self.heap.get(stem).map(|object| &object.body),
                Some(Body::Stem { tails, .. }) if tails.get(tail).is_some()
            );
        if held {
            stem_write(self, stem, tail.to_vec(), None);
        }
    }

    /// The pairs of `Stem~toDirectory`: every tail that holds a value, in the
    /// order the stem answers its tails.
    pub(crate) fn stem_live_tails(&self, stem: ObjRef) -> Vec<(Vec<u8>, ObjRef)> {
        stem_live(self, stem)
    }

    /// The stem's default, else its own name.
    pub(crate) fn stem_own_value(&mut self, stem: ObjRef) -> ObjRef {
        stem_value(self, stem)
    }
}

/// The `Body::Stem` a `Stem` method works on: the receiver itself, or the
/// store a subclass instance holds; anything else is refused.
fn stem_of(interp: &mut Interp, receiver: ObjRef, method: &[u8]) -> Result<ObjRef, Failure> {
    if is_stem(interp, receiver) {
        return Ok(receiver);
    }
    match interp.stem_subclass_store(receiver) {
        Some(store) => Ok(store),
        None => Err(stem_refusal(interp, receiver, method)),
    }
}

fn stem_refusal(interp: &mut Interp, receiver: ObjRef, method: &[u8]) -> Failure {
    refusal_outside(interp, receiver, method, &["Stem"], "Stem")
}

/// A held tail, rather than the value a read would derive from a default.
fn stem_held(interp: &Interp, receiver: ObjRef, tail: &[u8]) -> Option<ObjRef> {
    if let Some(home) = exposed_tail(interp, receiver, tail) {
        // Preserve the lookup of the exposed variable, including its default.
        return interp.tail_value(home, tail);
    }
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { tails, .. }) => tails.get(tail).flatten(),
        _ => None,
    }
}

#[cfg(test)]
thread_local! {
    /// Slots inspected when producing an ordered snapshot of the live tails.
    static STEM_SLOTS_SCANNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Every tail that holds something, which is what `items` counts and
/// `allIndexes` names, in assignment order (`r[class.stem.deviation.1]`).
fn stem_live(interp: &Interp, receiver: ObjRef) -> Vec<(Vec<u8>, ObjRef)> {
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { tails, .. }) if tails.live_count() != 0 => {
            #[cfg(test)]
            STEM_SLOTS_SCANNED.with(|scanned| scanned.set(scanned.get() + tails.slab_len()));
            tails
                .in_order()
                .into_iter()
                .filter_map(|(name, value)| Some((name.to_vec(), value?)))
                .collect()
        }
        _ => Vec::new(),
    }
}

fn native_stem_all_indexes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"ALLINDEXES")?;
    // **Rooted as they are built**, for `ordered_pairs`'s reason: each name is
    // a fresh allocation and the next one collects, so an unrooted earlier
    // name is swept before the array holds it. Measured -- without these,
    // `collect_stress` panics at `not_in_arena`'s "a live value".
    let mut names = Vec::new();
    for (name, _) in stem_live(interp, receiver) {
        let name = interp.text_built(name);
        interp.roots.activity_mut().push_temp(name);
        names.push(name);
    }
    Ok(Some(super::collection::array_of(interp, names)))
}

fn native_stem_all_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"ALLITEMS")?;
    let items: Vec<ObjRef> = stem_live(interp, receiver)
        .into_iter()
        .map(|(_, value)| value)
        .collect();
    // The items are the stem's own and are reachable through it, but the
    // array below allocates, so they are held for that.
    for item in &items {
        interp.roots.activity_mut().push_temp(*item);
    }
    Ok(Some(super::collection::array_of(interp, items)))
}

/// `makeArray` answers the INDEXES here as it does for every other mapped
/// collection -- measured, `A,C` for a stem holding `A` and `C`, not `1,3`.
/// The stem's own value, which is what a stem's forwarding methods send to.
fn stem_value(interp: &mut Interp, receiver: ObjRef) -> ObjRef {
    let (default, name) = match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { default, name, .. }) => (*default, name.as_ref().to_vec()),
        _ => return ObjRef::NIL,
    };
    default.unwrap_or_else(|| interp.text_built(name))
}

/// Sends `message` with `args` to the stem's value on its behalf, which is
/// what a stem's forwarding methods do ([`Interp::forwarded`]).
fn forward_to_value(
    interp: &mut Interp,
    receiver: ObjRef,
    message: &[u8],
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let value = stem_value(interp, receiver);
    interp.roots.activity_mut().push_temp(value);
    let caller = interp.caller();
    let probe = 0u8;
    interp.forwarded(&raw const probe, receiver, |interp| {
        interp.send_message_as_given(value, message, args, caller)
    })
}

/// `Stem~request(class)`: `'ARRAY'` answers the stem's own `makeArray` --
/// which for a `Stem` is its TAILS -- and every other class is forwarded to
/// the stem's value.
fn native_stem_request(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = stem_of(interp, receiver, b"REQUEST")?;
    let Some(wanted) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let wanted = required_string_argument(interp, wanted, 1)?;
    let upper = interp.to_text(wanted).to_ascii_uppercase();
    if upper == b"ARRAY" {
        if interp.is_base_class(receiver) {
            return native_stem_make_array(interp, cleared, receiver, &[]);
        }
        let caller = interp.caller();
        return interp.send_message(receiver, b"MAKEARRAY", None, &[], caller);
    }
    let forwarded = interp.text_built(upper);
    interp.roots.activity_mut().push_temp(forwarded);
    forward_to_value(interp, store, b"REQUEST", &[Some(forwarded)])
}

/// A fresh `Directory` holding one entry per tail that HAS a value, keyed by
/// the tail's name, added in assignment order (`r[class.stem.deviation.1]`).
fn native_stem_to_directory(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"TODIRECTORY")?;
    let class = interp.object_model().held.directory;
    let object = new_instance(interp, class)?;
    interp.roots.activity_mut().push_temp(object);
    for (name, value) in stem_live(interp, receiver) {
        let index = interp.text_built(name);
        interp.roots.activity_mut().push_temp(index);
        insert(interp, object, index, Some(value))?;
    }
    Ok(Some(object))
}

/// `Stem~unknown(message, arguments)`: forwards the message and its argument
/// array to the stem's value.
fn native_stem_unknown(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    stem_unknown(interp, receiver, args)
}

/// [`native_stem_unknown`]'s work, which runs without a send too.
pub(in crate::dispatch) fn stem_unknown(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"UNKNOWN")?;
    let Some(message) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let message = required_string_argument(interp, message, 1)?;
    let name = interp.to_text(message).to_vec();
    let Some(arguments) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    if name.iter().any(u8::is_ascii_lowercase) {
        let value = stem_value(interp, receiver);
        if let Some(refusal) = interp.unanswered_name_as_given(value, &name) {
            return Err(refusal);
        }
    }
    let forwarded = array_argument(interp, arguments, ArrayArgument::Positional)?;
    forward_to_value(interp, receiver, &name, &forwarded)
}

fn native_stem_make_array(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    native_stem_all_indexes(interp, cleared, receiver, args)
}

fn native_stem_supplier(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"SUPPLIER")?;
    let live = stem_live(interp, receiver);
    let items: Vec<ObjRef> = live.iter().map(|(_, value)| *value).collect();
    for item in &items {
        interp.roots.activity_mut().push_temp(*item);
    }
    // Rooted as they are built -- see [`native_stem_all_indexes`].
    let mut indexes = Vec::new();
    for (name, _) in live {
        let name = interp.text_built(name);
        interp.roots.activity_mut().push_temp(name);
        indexes.push(name);
    }
    let items = super::collection::array_of(interp, items);
    let indexes = super::collection::array_of(interp, indexes);
    super::collection::new_supplier(interp, items, indexes).map(Some)
}

/// Count the same locally held tails as the ordered snapshot, without making one.
fn stem_live_count(interp: &Interp, receiver: ObjRef) -> usize {
    match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { tails, .. }) => tails.live_count(),
        _ => 0,
    }
}

fn native_stem_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"ITEMS")?;
    let count = stem_live_count(interp, receiver);
    Ok(Some(interp.counted(count)))
}

fn native_stem_is_empty(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"ISEMPTY")?;
    let empty = stem_live_count(interp, receiver) == 0;
    Ok(Some(crate::eval::logical(empty)))
}

/// The tail a subscript list names: the arguments' string values joined with
/// `.`, **exactly as written**.
fn stem_tail(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<Vec<u8>, Failure> {
    let mut tail = Vec::new();
    for (at, argument) in args.iter().enumerate() {
        if at > 0 {
            tail.push(b'.');
        }
        if let Some(argument) = *argument {
            let value = interp.required_string_value(argument)?;
            interp.roots.activity_mut().push_temp(value);
            tail.extend_from_slice(&interp.to_text(value));
        }
    }
    Ok(tail)
}

fn native_stem_has_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"HASINDEX")?;
    // **No subscripts is true.** Measured, `obj~hasIndex()` on a stem holding
    // one tail answers `1` -- the stem itself is the index a bare `hasIndex`
    // asks about, and none of `Stem`'s rows treats a missing subscript as an
    // error the way the hash classes do.
    if args.is_empty() {
        return Ok(Some(crate::eval::logical(true)));
    }
    let tail = stem_tail(interp, args)?;
    let held = stem_held(interp, receiver, &tail).is_some();
    Ok(Some(crate::eval::logical(held)))
}

/// Whether any locally held tail has the given value, in assignment order.
/// A primitive prefix needs neither the names nor a snapshot. Before a
/// comparison may send Rexx (including REQUEST on the right), hold the
/// remaining values as the old ordered snapshot did; the callback may
/// overwrite or drop tails, including the only reference to a later value.
fn stem_has_item(interp: &mut Interp, receiver: ObjRef, wanted: ObjRef) -> Result<bool, Failure> {
    if stem_live_count(interp, receiver) == 0 {
        return Ok(false);
    }
    let length = match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Stem { tails, .. }) => tails.slab_len(),
        _ => 0,
    };
    let plain_wanted = interp.plain_string(wanted);
    let mut ordinal = 0;
    while ordinal < length {
        let value = match interp.heap.get(receiver).map(|object| &object.body) {
            Some(Body::Stem { tails, .. }) => tails.value_at(ordinal),
            _ => None,
        };
        #[cfg(test)]
        STEM_SLOTS_SCANNED.with(|scanned| scanned.set(scanned.get() + 1));
        let Some(item) = value else {
            ordinal += 1;
            continue;
        };
        if wanted != item && !(plain_wanted && interp.plain_string(item)) {
            let remaining: Vec<_> = match interp.heap.get(receiver).map(|object| &object.body) {
                Some(Body::Stem { tails, .. }) => {
                    #[cfg(test)]
                    STEM_SLOTS_SCANNED
                        .with(|scanned| scanned.set(scanned.get() + length - ordinal));
                    (ordinal..length)
                        .filter_map(|at| tails.value_at(at))
                        .collect()
                }
                _ => Vec::new(),
            };
            for &value in &remaining {
                interp.roots.activity_mut().push_temp(value);
            }
            for value in remaining {
                if super::collection::same_item(interp, wanted, value)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if super::collection::same_item(interp, wanted, item)? {
            return Ok(true);
        }
        ordinal += 1;
    }
    Ok(false)
}

fn native_stem_has_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"HASITEM")?;
    // Required, as every other class's: a missing item is 93.903 (`r[class.stem.hasitem]`).
    let wanted = super::collection::item_argument(args)?;
    Ok(Some(crate::eval::logical(stem_has_item(
        interp, receiver, wanted,
    )?)))
}

fn native_stem_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"INDEX")?;
    // Required: a missing item is 93.903 (`r[class.stem.hasitem]`).
    let wanted = super::collection::item_argument(args)?;
    for (name, value) in stem_live(interp, receiver) {
        if super::collection::same_item(interp, wanted, value)? {
            return Ok(Some(interp.text_built(name)));
        }
    }
    Ok(Some(ObjRef::NIL))
}

/// Writes one tail, `None` dropping it.
fn stem_write(interp: &mut Interp, receiver: ObjRef, tail: Vec<u8>, value: Option<ObjRef>) {
    let home = exposed_tail(interp, receiver, &tail).unwrap_or(receiver);
    interp.set_tail(home, &tail, value);
}

/// `remove(tail)`: drops the tail and answers what it held, or `.nil`.
fn native_stem_remove(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"REMOVE")?;
    // No subscripts names the stem's value: `Stem~remove` answers it and makes
    // the stem's name its value, which an unset tail of a stem that had a
    // value then reads as. `obj~remove('ZZ')` answers `.nil`.
    if args.is_empty() {
        let value = stem_value(interp, receiver);
        let name = match interp.heap.get(receiver).map(|object| &object.body) {
            Some(Body::Stem {
                name,
                default: Some(_),
                ..
            }) => name.to_vec(),
            _ => return Ok(Some(value)),
        };
        interp.roots.activity_mut().push_temp(value);
        let name = interp.text_built(name);
        interp.roots.activity_mut().push_temp(name);
        if let Some(Body::Stem { default, .. }) =
            interp.heap.get_mut(receiver).map(|held| &mut held.body)
        {
            *default = Some(name);
        }
        return Ok(Some(value));
    }
    let tail = stem_tail(interp, args)?;
    let held = stem_held(interp, receiver, &tail);
    if held.is_some() {
        stem_write(interp, receiver, tail, None);
    }
    Ok(Some(held.unwrap_or(ObjRef::NIL)))
}

fn native_stem_remove_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let receiver = stem_of(interp, receiver, b"REMOVEITEM")?;
    let wanted = super::collection::item_argument(args)?;
    for (name, value) in stem_live(interp, receiver) {
        if super::collection::same_item(interp, wanted, value)? {
            stem_write(interp, receiver, name, None);
            return Ok(Some(value));
        }
    }
    Ok(Some(ObjRef::NIL))
}

/// `empty`: drops every tail and **keeps the default** -- measured, `u. = 5`
/// with one tail set answers `items` 0 after `empty` and `u~at('K')` still
/// answers `5`.
fn native_stem_empty(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let store = stem_of(interp, receiver, b"EMPTY")?;
    // **Deleted, not dropped.** A tombstone reads as the tail's own derived
    // name; `empty` leaves the tails never-assigned, so they read as the stem's
    // default. So `u. = 5` with one tail set answers `items` 0 after `empty`
    // and `u~at('K')` still answers `5`, where writing tombstones answered
    // `U.K`.
    interp.detach_exposed_tails(store);
    let default = match interp.heap.get(store).map(|object| &object.body) {
        Some(Body::Stem { default, .. }) => *default,
        _ => None,
    };
    if let Some(Body::Stem { tails, exposed, .. }) =
        interp.heap.get_mut(store).map(|held| &mut held.body)
    {
        let before = tails.held_bytes();
        tails.clear();
        *exposed = None;
        let after = tails.held_bytes();
        interp.heap.release_body_bytes(before - after);
    }
    let _ = default;
    // Answers the receiver, as `Array~empty` and `List~empty` do -- measured,
    // `(obj~empty == obj)` is `1`.
    Ok(Some(receiver))
}

/// `Stem`'s primitive methods, chained into `ObjectModel::build` beside
/// [`super::NATIVE_METHODS`].
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    ("Stem", "AT", Arity::Counted, native_stem_at),
    ("Stem", "[]", Arity::Counted, native_stem_at),
    ("Stem", "PUT", Arity::Counted, native_stem_put),
    ("Stem", "[]=", Arity::Counted, native_stem_put),
    ("Stem", "ITEMS", Arity::Fixed(0), native_stem_items),
    (
        "Stem",
        "ALLINDEXES",
        Arity::Fixed(0),
        native_stem_all_indexes,
    ),
    ("Stem", "ALLITEMS", Arity::Fixed(0), native_stem_all_items),
    ("Stem", "MAKEARRAY", Arity::Fixed(0), native_stem_make_array),
    ("Stem", "SUPPLIER", Arity::Fixed(0), native_stem_supplier),
    ("Stem", "ISEMPTY", Arity::Fixed(0), native_stem_is_empty),
    ("Stem", "HASINDEX", Arity::Counted, native_stem_has_index),
    ("Stem", "HASITEM", Arity::Fixed(1), native_stem_has_item),
    ("Stem", "INDEX", Arity::Fixed(1), native_stem_index),
    ("Stem", "REMOVE", Arity::Counted, native_stem_remove),
    (
        "Stem",
        "REMOVEITEM",
        Arity::Fixed(1),
        native_stem_remove_item,
    ),
    ("Stem", "EMPTY", Arity::Fixed(0), native_stem_empty),
    ("Stem", "REQUEST", Arity::Fixed(1), native_stem_request),
    (
        "Stem",
        "TODIRECTORY",
        Arity::Fixed(0),
        native_stem_to_directory,
    ),
    ("Stem", "UNKNOWN", Arity::Fixed(2), native_stem_unknown),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn run_with_scan_count(source: String) -> (String, usize) {
        std::thread::Builder::new()
            .stack_size(crate::INTERPRETER_STACK_BYTES)
            .spawn(move || {
                let before = STEM_SLOTS_SCANNED.with(std::cell::Cell::get);
                let outcome = crate::execute_on(
                    b"/t.rex",
                    source.into_bytes(),
                    false,
                    crate::Invocation::none(),
                    Some(crate::INTERPRETER_STACK_BYTES),
                );
                assert_eq!(
                    outcome.exit_code,
                    0,
                    "{}",
                    String::from_utf8_lossy(&outcome.stderr)
                );
                (
                    String::from_utf8(outcome.stdout).expect("ASCII output"),
                    STEM_SLOTS_SCANNED.with(std::cell::Cell::get) - before,
                )
            })
            .expect("the interpreter thread")
            .join()
            .expect("the run did not panic")
    }

    #[test]
    fn stem_has_item_matching_prefix_does_not_snapshot_tails() {
        for n in [1024, 8192] {
            let (output, scanned) = run_with_scan_count(format!(
                r#"s = .stem~new('N.')
s['first'] = 'needle'
s['second'] = '2'
do i = 1 to {n}
  s[i] = 'rest'
end
say s~hasItem('needle') s~hasItem(2)
"#
            ));
            assert_eq!(output, "1 1\n");
            assert_eq!(scanned, 3);
        }
    }

    #[test]
    fn stem_has_item_keeps_callback_snapshot_and_roots() {
        let source = r#"s = .stem~new('S.')
s['first'] = 'prefix'
s['second'] = .converting~new(s)
s['last'] = 'needle' || copies('x', 40)
say s~hasItem('needle' || copies('x', 40)) s~items
exit
::class converting
::method init
  expose target
  use arg target
::method request
  expose target
  target~empty
  do 50; junk = copies('y', 64); end
  return 'miss'
"#;
        let outcome = std::thread::Builder::new()
            .stack_size(crate::INTERPRETER_STACK_BYTES)
            .spawn(move || {
                crate::execute_on(
                    b"/t.rex",
                    source.as_bytes().to_vec(),
                    true,
                    crate::Invocation::none(),
                    Some(crate::INTERPRETER_STACK_BYTES),
                )
            })
            .expect("interpreter thread")
            .join()
            .expect("the run did not panic");
        assert_eq!(
            outcome.exit_code,
            0,
            "{}",
            String::from_utf8_lossy(&outcome.stderr)
        );
        assert_eq!(outcome.stdout, b"1 0\n");
    }

    #[test]
    fn stem_empty_enumeration_does_not_walk_tombstones() {
        for n in [1024, 8192] {
            let (output, scanned) = run_with_scan_count(format!(
                r#"s = .stem~new('N.')
s[] = 'default'
do i = 1 to {n}
  s[i] = i
  ignored = s~remove(i)
end
say s~allIndexes~items s~allItems~items s~makeArray~items
say s~supplier~available s~toDirectory~items s~hasItem('default')
say (s~index('default') == .nil) (s~removeItem('default') == .nil)
say s[1] s['never']
"#
            ));
            assert_eq!(output, "0 0 0\n0 0 0\n1 1\nN.1 default\n");
            assert_eq!(scanned, 0);
        }
    }

    #[test]
    fn keyed_stem_methods_do_not_walk_the_stem() {
        for n in [1024, 8192] {
            let (output, scanned) = run_with_scan_count(format!(
                r#"s = .stem~new('N.')
s[] = 'dflt'
do i = 1 to {n}
  s[i] = i
end
s['a', 'b'] = .nil
s['dropped'] = 'held'
say s~remove('dropped')
say s~hasIndex('a.b') s~hasIndex('a', 'b') s~hasIndex('A', 'b')
say s~hasIndex('missing') s~hasIndex('dropped') s~hasIndex()
say (s~remove('missing') == .nil) (s~remove('dropped') == .nil)
say s~hasIndex({n}) s~remove({n}) s~hasIndex({n})
say (s~remove('a','b') == .nil) s~hasIndex('a.b')
say s~remove
"#
            ));
            assert_eq!(
                output,
                format!("held\n1 1 0\n0 0 1\n1 1\n1 {n} 0\n1 0\ndflt\n")
            );
            assert_eq!(scanned, 0, "enumerated {scanned} slots with {n} tails");
        }
    }

    #[test]
    fn keyed_stem_methods_follow_an_exposed_tail() {
        let (output, scanned) = run_with_scan_count(
            r#"s.1 = 'held'
call inner
say s.~hasIndex(1)
exit
inner: procedure expose s.1
say s.~hasIndex(1) s.~remove(1) s.~hasIndex(1)
return
"#
            .to_owned(),
        );
        assert_eq!(output, "1 held 0\n0\n");
        assert_eq!(scanned, 0);
    }

    #[test]
    fn stem_count_queries_do_not_walk_live_or_dropped_tails() {
        for n in [1024, 8192] {
            let (output, scanned) = run_with_scan_count(format!(
                r#"s = .stem~new('N.')
s[] = 'dflt'
do i = 1 to {n}
  s[i] = .nil
end
say s~items s~isEmpty
do i = 1 to {n}
  ignored = s~remove(i)
end
say s~items s~isEmpty
s[1] = .nil
s[1] = 'again'
say s~items s~isEmpty
s~empty
say s~items s~isEmpty s[1]
"#
            ));
            assert_eq!(output, format!("{n} 0\n0 1\n1 0\n0 1 dflt\n"));
            assert_eq!(scanned, 0, "enumerated {scanned} slots with {n} tails");
        }
    }

    #[test]
    fn stem_count_queries_do_not_count_exposure_placeholders() {
        let (output, scanned) = run_with_scan_count(
            r#"s.1 = 'held'
call inner
say s.~items s.~isEmpty
exit
inner: procedure expose s.1
s.2 = .nil
say s.~items s.~isEmpty s.~hasIndex(1)
drop s.2
say s.~items s.~isEmpty s.~hasIndex(1)
return
"#
            .to_owned(),
        );
        assert_eq!(output, "1 0 1\n0 1 1\n1 0\n");
        assert_eq!(scanned, 0);
    }
}

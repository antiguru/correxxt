//! `Relation`'s and `Bag`'s own primitive methods, over the store their parent
//! module keeps.

use std::collections::{HashMap, HashSet};

use super::{
    Arity, Chains, Cleared, Failure, Interp, Keys, NativeMethod, ObjRef, index_at, keys_of,
    native_hash_supplier, not_this_task, owns, pairs, same_index, store_of, stored_item, table_of,
};

/// Every live entry under `index`, oldest first, paired with the store it
/// belongs to.
///
/// One pass over the candidates the store held when the search began, each
/// compared at most once: a comparison that changes the receiver never starts
/// the search again, so the search ends whatever the comparisons do. Which
/// entries it answers after such a change is unspecified
/// (`r[class.relation.deviation.33]`).
fn slots_for(
    interp: &mut Interp,
    receiver: ObjRef,
    index: ObjRef,
) -> Result<(super::Store, Vec<usize>), Failure> {
    let keys = keys_of(interp, receiver);
    let code = super::code_of(super::hash_of(interp, keys, index)?);
    let store = store_of(interp, receiver)?;
    // Keep the saved table's identity live across replacement callbacks.
    interp.roots.activity_mut().push_temp(store.table);
    // The candidates and their indexes, read before any comparison sends:
    // the chain of the index's code, which lists each entry of that code
    // once, oldest first.
    let mut candidates = Vec::new();
    {
        let table = table_of(interp, &store)?;
        if let Ok((_, head)) = table.chain_of(code) {
            for position in table.chain(head) {
                if let Some(held) = table.index(position) {
                    candidates.push((position, held));
                }
            }
        }
    }
    for &(_, held) in &candidates {
        interp.roots.activity_mut().push_temp(held);
    }
    let mut found = Vec::with_capacity(candidates.len());
    for &(position, held) in &candidates {
        // An earlier comparison may have removed this candidate: one that no
        // longer holds its entry is skipped. A position is filled once, so a
        // live one still holds the entry collected.
        if index_at(interp, &store, position)? != Some(held) {
            continue;
        }
        if same_index(interp, &store, keys, position, index)?
            && index_at(interp, &store, position)? == Some(held)
        {
            found.push(position);
        }
    }
    Ok((store, found))
}

/// Candidates for an item search: a keyed lookup must first complete its
/// index comparisons, but an unindexed lookup can walk the saved table's
/// original used span without collecting a list of every live position.
enum ItemCandidates {
    Selected(std::vec::IntoIter<usize>),
    Span(std::ops::Range<usize>),
}

impl Iterator for ItemCandidates {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        match self {
            Self::Selected(selected) => selected.next(),
            Self::Span(span) => span.next(),
        }
    }
}

fn item_candidates(
    interp: &mut Interp,
    receiver: ObjRef,
    under: Option<ObjRef>,
) -> Result<(super::Store, ItemCandidates), Failure> {
    match under {
        Some(index) => {
            let (store, selected) = slots_for(interp, receiver, index)?;
            Ok((store, ItemCandidates::Selected(selected.into_iter())))
        }
        None => {
            let store = store_of(interp, receiver)?;
            // A position in a table is never filled a second time, and
            // appends start at the saved used count. The item loop already
            // skips holes, including those a callback may have left.
            Ok((store, ItemCandidates::Span(0..store.used)))
        }
    }
}

/// The oldest live entry under `index`, with the store it belongs to: the
/// search a `Bag` makes, whose item is its index, so one match is the answer.
///
/// The chain is walked from its oldest entry and stops at the first match,
/// each candidate compared at most once. A comparison that changes the
/// receiver's store, or removes the entry it compared, ends the search: its
/// own match stands while its entry is still where it was, and otherwise the
/// search answers none (`r[class.relation.deviation.33]`). A comparison that
/// writes only other stores does not end it.
fn first_slot_for(
    interp: &mut Interp,
    receiver: ObjRef,
    index: ObjRef,
) -> Result<(super::Store, Option<usize>), Failure> {
    let keys = keys_of(interp, receiver);
    let code = super::code_of(super::hash_of(interp, keys, index)?);
    let store = store_of(interp, receiver)?;
    // Keep the saved table's identity live across replacement callbacks.
    interp.roots.activity_mut().push_temp(store.table);
    let mut at = table_of(interp, &store)?
        .chain_of(code)
        .ok()
        .map(|(_, head)| head);
    while let Some(position) = at {
        let Some(held) = index_at(interp, &store, position)? else {
            at = table_of(interp, &store)?.next(position);
            continue;
        };
        let generation = interp.store_generation;
        let writes = interp.store_writes;
        let matches = same_index(interp, &store, keys, position, index)?;
        if generation != interp.store_generation || writes != interp.store_writes {
            // The comparison ran code that wrote a store, which may be another
            // collection's. The receiver's own store and the entry at hand
            // decide: unchanged, the walk goes on as if nothing was written.
            let current = store_of(interp, receiver)?;
            let held_still = index_at(interp, &current, position)? == Some(held);
            if !current.same_layout(&store) || !held_still {
                let stands = matches && current.same_table(&store) && held_still;
                return Ok((store, stands.then_some(position)));
            }
        }
        if matches {
            return Ok((store, Some(position)));
        }
        at = table_of(interp, &store)?.next(position);
    }
    Ok((store, None))
}

/// `Relation~allAt(index)`: every item under that index, oldest first.
fn native_relation_all_at(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"ALLAT"));
    }
    // **93.903 and not 88.901.** `Relation`'s own methods take their index
    // positionally where the other hash collections' take it as a named
    // argument: measured on a `.Relation~new`, `allAt()` and `removeAll()`
    // report 93.903 (argument 1) where `at()` and
    // `remove()` report 88.901, naming `index`.
    let index = super::collection::item_argument(args)?;
    let (store, slots) = slots_for(interp, receiver, index)?;
    let mut items = Vec::new();
    for slot in slots {
        items.push(stored_item(interp, &store, slot)?.unwrap_or(ObjRef::NIL));
    }
    Ok(Some(super::collection::array_of(interp, items)))
}

/// `Relation~allIndex(item)`: every index whose item matches.
fn native_relation_all_index(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"ALLINDEX"));
    }
    let wanted = super::collection::item_argument(args)?;
    let mut indexes = Vec::new();
    for (index, item) in pairs(interp, receiver)? {
        if super::collection::same_item(interp, wanted, item)? {
            indexes.push(index);
        }
    }
    Ok(Some(super::collection::array_of(interp, indexes)))
}

#[cfg(test)]
thread_local! {
    /// Candidate indexes visited by the equality-key deduplication.
    static UNIQUE_CANDIDATES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Each index once, in first-seen order.
fn native_relation_unique_indexes(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"UNIQUEINDEXES"));
    }
    let keys = keys_of(interp, receiver);
    // `pairs` roots the indexes before any callbacks. Keep the first
    // representative of each group in insertion order, with the hash buckets
    // used only to find possible matches. Store the hash read at insertion
    // into this set, as a subsequent callback may change an earlier index.
    let mut unique = Vec::new();
    let mut buckets: HashMap<u64, Vec<ObjRef>> = HashMap::new();
    let mut identities = HashSet::new();
    let mut strings = HashSet::new();
    for (index, _) in pairs(interp, receiver)? {
        let new = match keys {
            Keys::Identity => identities.insert(index),
            Keys::StringValue => strings.insert(interp.to_text(index).into_owned()),
            Keys::Equality => {
                let hash = super::hash_of(interp, keys, index)?;
                let bucket = buckets.entry(hash).or_default();
                let mut seen = false;
                for &held in bucket.iter() {
                    #[cfg(test)]
                    UNIQUE_CANDIDATES.with(|count| count.set(count.get() + 1));
                    if super::collection::same_item(interp, index, held)? {
                        seen = true;
                        break;
                    }
                }
                if !seen {
                    bucket.push(index);
                }
                !seen
            }
        };
        if new {
            unique.push(index);
        }
    }
    Ok(Some(super::collection::array_of(interp, unique)))
}

/// `Relation~items([index])`: the whole count, or the count under one index.
/// Measured, a relation holding `k -> v1`, `k -> v2` and `j -> w` answers
/// `items` 3, `items('k')` 2 and `items('z')` 0.
fn native_relation_items(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"ITEMS"));
    }
    let count = match args.first().copied().flatten() {
        Some(index) => slots_for(interp, receiver, index)?.1.len(),
        None => super::count_in_store(interp, receiver)?,
    };
    Ok(Some(interp.counted(count)))
}

/// `Relation~removeAll(index)`: takes every entry under that index out and
/// answers them as an array, oldest first -- an empty `Array` for an index the
/// relation does not hold.
fn native_relation_remove_all(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"REMOVEALL"));
    }
    // **93.903 and not 88.901.** `Relation`'s own methods take their index
    // positionally where the other hash collections' take it as a named
    // argument: measured on a `.Relation~new`, `allAt()` and `removeAll()`
    // report 93.903 (argument 1) where `at()` and
    // `remove()` report 88.901, naming `index`.
    let index = super::collection::item_argument(args)?;
    // One lookup, one `hashCode`. Taking an entry moves no other, so the
    // saved positions stay valid while nothing is sent between the takes.
    let (store, slots) = slots_for(interp, receiver, index)?;
    let removed = super::take_positions(interp, receiver, &store, slots)?;
    Ok(Some(super::collection::array_of(interp, removed)))
}

/// `Relation~supplier([index])`: a supplier over the whole relation, or over
/// one index's items.
fn native_relation_supplier(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"SUPPLIER"));
    }
    let Some(index) = args.first().copied().flatten() else {
        return native_hash_supplier(interp, cleared, receiver, &[]);
    };
    let (store, slots) = slots_for(interp, receiver, index)?;
    let mut items = Vec::with_capacity(slots.len());
    for slot in slots {
        items.push(stored_item(interp, &store, slot)?.unwrap_or(ObjRef::NIL));
    }
    let indexes = vec![index; items.len()];
    let items = super::collection::array_of(interp, items);
    let indexes = super::collection::array_of(interp, indexes);
    super::collection::new_supplier(interp, items, indexes).map(Some)
}

/// `Relation~hasItem(item [, index])`: whether the relation holds that item,
/// optionally under that index. Measured, `hasItem('v1','k')` is 1 and
/// `hasItem('v1','j')` is 0 for a relation holding `k -> v1`.
fn native_relation_has_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"HASITEM"));
    }
    let wanted = super::collection::item_argument(args)?;
    let bag = super::index_only(interp, receiver);
    let supplied_index = args.get(1).copied().flatten();
    // Bag's item is its index. Its optional argument is compared before
    // hashing, and the lookup then sends `==` only to the members of the
    // item's hash up to the first equal one. An index unequal to the item
    // answers 0 (r[class.bag.deviation.45]).
    if bag
        && let Some(index) = supplied_index
        && !super::collection::same_item(interp, wanted, index)?
    {
        return Ok(Some(crate::eval::logical(false)));
    }
    if bag {
        let found = first_slot_for(interp, receiver, wanted)?.1.is_some();
        return Ok(Some(crate::eval::logical(found)));
    }
    let (store, candidates) = item_candidates(interp, receiver, supplied_index)?;
    // The active lookup keeps its hash store through growth. This table is
    // actually read after callbacks, even if a rebuild detached it from the
    // receiver. EMPTY clears it in place.
    interp.roots.activity_mut().push_temp(store.table);
    // One pass over the candidates the search began with, each compared at
    // most once, as [`slots_for`] does.
    for position in candidates {
        // A callback may empty this location or replace its value.
        // Read the selected contents' current item only if it is live.
        if index_at(interp, &store, position)?.is_none() {
            continue;
        }
        if let Some(item) = stored_item(interp, &store, position)?
            && super::collection::same_item(interp, wanted, item)?
        {
            return Ok(Some(crate::eval::logical(true)));
        }
    }
    Ok(Some(crate::eval::logical(false)))
}

/// `Relation~removeItem(item [, index])`: takes out the first entry holding
/// that item, optionally under that index, and answers it.
fn native_relation_remove_item(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if !owns(interp, receiver) {
        return Err(not_this_task(interp, receiver, b"REMOVEITEM"));
    }
    let wanted = super::collection::item_argument(args)?;
    let bag = super::index_only(interp, receiver);
    let supplied_index = args.get(1).copied().flatten();
    // Bag's item is its index. Its optional argument is compared before
    // hashing, as hasItem does, and a mismatch removes nothing.
    if bag
        && let Some(index) = supplied_index
        && !super::collection::same_item(interp, wanted, index)?
    {
        return Ok(Some(ObjRef::NIL));
    }
    if bag {
        // A Bag's item is its index, so the first equal index is the match.
        let (store, found) = first_slot_for(interp, receiver, wanted)?;
        let removed = match found {
            Some(position) => super::take_at(interp, receiver, &store, position)?,
            None => None,
        };
        return Ok(Some(removed.unwrap_or(ObjRef::NIL)));
    }
    let (store, candidates) = item_candidates(interp, receiver, supplied_index)?;
    // Keep the saved table's identity live across replacement callbacks.
    interp.roots.activity_mut().push_temp(store.table);
    // One pass over the candidates the search began with, each compared at
    // most once, as [`slots_for`] does. A match that a callback has removed or
    // moved to a new table is skipped.
    for position in candidates {
        if index_at(interp, &store, position)?.is_none() {
            continue;
        }
        let Some(item) = stored_item(interp, &store, position)? else {
            continue;
        };
        if super::collection::same_item(interp, wanted, item)?
            && let Some(removed) = super::take_at(interp, receiver, &store, position)?
        {
            return Ok(Some(removed));
        }
    }
    Ok(Some(ObjRef::NIL))
}

/// `Relation`'s and `Bag`'s primitive methods, chained into
/// `ObjectModel::build` beside [`super::NATIVE_METHODS`].
pub(in crate::dispatch) const NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    // **`Relation` and `Bag` have identical native entry-point sets**, which is
    // why they are one task: `Bag`'s `AllAt`, `AllIndex`, `Items`, `RemoveAll`,
    // `Supplier` and `UniqueIndexes` are `Relation`'s bodies, and only
    // `HasItem` and `RemoveItem` are `Bag`'s own. A Bag's index is its item, so
    // HASITEM specializes the optional argument check and index-only comparison
    // in its shared body.
    ("Relation", "ALLAT", Arity::Fixed(1), native_relation_all_at),
    (
        "Relation",
        "ALLINDEX",
        Arity::Fixed(1),
        native_relation_all_index,
    ),
    (
        "Relation",
        "UNIQUEINDEXES",
        Arity::Fixed(0),
        native_relation_unique_indexes,
    ),
    ("Relation", "ITEMS", Arity::Fixed(1), native_relation_items),
    (
        "Relation",
        "REMOVEALL",
        Arity::Fixed(1),
        native_relation_remove_all,
    ),
    (
        "Relation",
        "SUPPLIER",
        Arity::Fixed(1),
        native_relation_supplier,
    ),
    (
        "Relation",
        "HASITEM",
        Arity::Fixed(2),
        native_relation_has_item,
    ),
    (
        "Relation",
        "REMOVEITEM",
        Arity::Fixed(2),
        native_relation_remove_item,
    ),
    ("Bag", "HASITEM", Arity::Fixed(2), native_relation_has_item),
    (
        "Bag",
        "REMOVEITEM",
        Arity::Fixed(2),
        native_relation_remove_item,
    ),
];

#[cfg(test)]
mod tests {
    use super::UNIQUE_CANDIDATES;

    #[test]
    fn unindexed_item_search_does_not_snapshot_all_positions() {
        fn run(n: usize) -> usize {
            let source = format!(
                r#"
r = .relation~new
t = .table~new
r~put('needle', 'first')
t~put('needle', 'first')
do i = 1 to {n}
  r~put('rest', i)
  t~put('rest', i)
end
say r~hasItem('needle') r~removeItem('needle') r~items
say t~removeItem('needle') t~items
"#
            );
            let (outcome, slots) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    let outcome = crate::execute_on(
                        b"/t.rex",
                        source.into_bytes(),
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    (
                        outcome,
                        super::super::ENTRY_SNAPSHOT_SLOTS.with(std::cell::Cell::get),
                    )
                })
                .expect("the interpreter thread")
                .join()
                .expect("the run did not panic");
            assert_eq!(
                outcome.exit_code,
                0,
                "{}",
                String::from_utf8_lossy(&outcome.stderr)
            );
            assert_eq!(
                outcome.stdout,
                format!("1 needle {n}\nneedle {n}\n").as_bytes()
            );
            slots
        }
        // Any incidental small snapshots at interpreter startup are shared
        // by the two programs. The old searches add 3 * (n + 1) visits.
        assert_eq!(run(128), run(8192));
    }

    #[test]
    fn unindexed_item_search_leaves_callback_appends_outside_saved_span() {
        let source = r#"
do class over .relation, .table
  t = class~new
  t~put('first', 1)
  t~put('second', 2)
  q = .wanted~new(t)
  say (t~removeItem(q) == .nil) q~calls t~items
end
r = .relation~new
r~put('first', 1)
r~put('second', 2)
q = .wanted~new(r)
say r~hasItem(q) q~calls r~items
exit
::class wanted
::attribute calls
::method init
  expose target calls
  use arg target
  calls = 0
::method '=='
  expose target calls
  use arg other
  calls += 1
  if calls = 1 then target~put('later', 3)
  return other == 'later'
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
            .expect("the interpreter thread")
            .join()
            .expect("the run did not panic");
        assert_eq!(
            outcome.exit_code,
            0,
            "{}",
            String::from_utf8_lossy(&outcome.stderr)
        );
        assert_eq!(outcome.stdout, b"1 2 3\n1 2 3\n0 2 3\n");
    }

    #[test]
    fn remove_all_unlinks_collision_chain_once() {
        for n in [128, 256, 512] {
            // Each key hashes to the same code; the oldest half of the
            // chain is not equal to the key whose entries are removed.
            let source = format!(
                r#"
r = .relation~new
keep = .key~new('keep')
gone = .key~new('gone')
do i = 1 to {n}
  r~put(i, keep)
end
do i = 1 to {n}
  r~put(i, gone)
end
r~put('tail', keep)
removed = r~removeAll(gone)
say removed~items removed~firstItem removed~lastItem
r~put('new', keep)
left = r~allAt(keep)
say left~items left~firstItem left~lastItem left[left~items-1]
say r~hasIndex(gone) r~items
exit
::class key
::attribute n
::method init
  expose n
  use arg n
::method hashCode
  return 'same-hash'
::method '=='
  expose n
  use arg other
  return n == other~n
"#
            );
            let (outcome, visits) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    let before = super::super::REMOVE_CHAIN_VISITS.with(std::cell::Cell::get);
                    let outcome = crate::execute_on(
                        b"/t.rex",
                        source.into_bytes(),
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    (
                        outcome,
                        super::super::REMOVE_CHAIN_VISITS.with(std::cell::Cell::get) - before,
                    )
                })
                .expect("the interpreter thread")
                .join()
                .expect("the run did not panic");
            assert_eq!(
                outcome.exit_code,
                0,
                "{}",
                String::from_utf8_lossy(&outcome.stderr)
            );
            assert_eq!(
                outcome.stdout,
                format!("{n} 1 {n}\n{} 1 new tail\n0 {}\n", n + 2, n + 2).as_bytes()
            );
            // Old repeated predecessor scans alone cost n*n.
            assert_eq!(visits, 2 * n + 1);
        }
    }

    #[test]
    fn unique_indexes_compare_only_candidates_of_the_same_hash() {
        let source = r"
r = .relation~new
do i = 1 to 1000
  k = .key~new(i)
  r~put(1, k)
  r~put(2, k)
end
indexes = r~uniqueIndexes
say indexes~items indexes~firstItem~n indexes~lastItem~n
exit
::class key
::attribute n
::method init
  expose n
  use arg n
::method hashCode
  expose n
  return d2c(n, 8)
::method '=='
  expose n
  use arg other
  return n == other~n
";
        let (outcome, candidates) = std::thread::Builder::new()
            .stack_size(crate::INTERPRETER_STACK_BYTES)
            .spawn(move || {
                let before = UNIQUE_CANDIDATES.with(std::cell::Cell::get);
                let outcome = crate::execute_on(
                    b"/t.rex",
                    source.as_bytes().to_vec(),
                    false,
                    crate::Invocation::none(),
                    Some(crate::INTERPRETER_STACK_BYTES),
                );
                (
                    outcome,
                    UNIQUE_CANDIDATES.with(std::cell::Cell::get) - before,
                )
            })
            .expect("the interpreter thread")
            .join()
            .expect("the run did not panic");
        assert_eq!(
            outcome.exit_code,
            0,
            "{}",
            String::from_utf8_lossy(&outcome.stderr)
        );
        assert_eq!(outcome.stdout, b"1000 1 1000\n");
        assert_eq!(candidates, 1000);
    }
}

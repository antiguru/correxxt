//! `Queue`'s primitive methods, over the Array-shaped store its parent module
//! keeps.

use super::{
    Arity, Body, Cleared, Failure, IndexUse, Interp, NativeMethod, ObjRef, Raised, append_slot,
    array_position, array_slots, is_queue, item_argument, native_array_delete, queue_bound,
    queue_index, store_of,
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
    interp.bump_route_generation();
    let grown = match interp.heap.get_mut(store).map(|object| &mut object.body) {
        Some(Body::Array { slots, .. }) => {
            let before = slots.capacity();
            slots
                .push_front(Some(item))
                .map_err(|_| Failure::from(Raised::system_resources()))?;
            slots.capacity() - before
        }
        _ => return Err(Raised::receiver_kind("Array").into()),
    };
    interp.charge_growth(grown * correxxt_core::SLOT_BYTES);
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
    let front = match interp.heap.get_mut(store).map(|object| &mut object.body) {
        // A hole at the front answers .nil without moving the other slots.
        Some(Body::Array { slots, .. }) if matches!(slots.first(), Some(Some(_))) => {
            slots.pop_front().flatten()
        }
        Some(Body::Array { .. }) => None,
        _ => return Err(Raised::receiver_kind("Array").into()),
    };
    if front.is_some() {
        interp.bump_route_generation();
    }
    Ok(Some(front.unwrap_or(ObjRef::NIL)))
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
        _ => Err(Raised::receiver_kind("Array").into()),
    }
}

#[cfg(test)]
thread_local! {
    /// Reads that go through store lookup and general subscript handling.
    static GENERAL_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `Queue~at(index)` and `Queue~[index]`, and the same of an `Array`, whose
/// methods a `Queue` inherits: `Array`'s `at` over the store.
fn native_queue_at(
    interp: &mut Interp,
    cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    // A bare array holds its own slots. A small integer needs no conversion,
    // so the lookup that checks the shape can also read the slot. Other
    // subscripts can run Rexx code that changes the array before the read.
    if let [Some(index)] = args
        && let Some(position) = super::super::array::small_index(*index)
        && let Some((slots, None)) = interp.array_body(receiver)
        && let Some(value) = slots.get(position - 1)
    {
        return Ok(Some(value.unwrap_or(ObjRef::NIL)));
    }
    #[cfg(test)]
    GENERAL_READS.with(|reads| reads.set(reads.get() + 1));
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

/// `Queue~items` and `Array~items`: how many slots of the store hold an object.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_array_reads_include_holes_and_leave_conversion_to_the_general_path() {
        let source = br#"
a = .array~new(3)
a[1] = 'first'
a[3] = .nil
say a[1] (a~at(2) == .nil) (a[3] == .nil) (a[4] == .nil)
say a[.subscript~new(a)]
g = .array~new(2, 2)
g[2, 1] = 'grid'
q = .queue~of('queue')
say g[2, 1] q[1]
::class subscript
::method init
  expose target
  use arg target
::method string
  expose target
  target[1] = 'changed'
  return '1'
"#;
        let (outcome, general) = crate::run_program_inspected(source.to_vec(), |_| {
            GENERAL_READS.with(std::cell::Cell::get)
        });
        assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
        assert!(outcome.stderr.is_empty());
        assert_eq!(outcome.stdout, b"first 1 1 1\nchanged\ngrid queue\n");
        // Only the out-of-bounds, object, multidimensional and queue reads.
        assert_eq!(general, Some(4));
    }

    /// The primitive must actually use the front room, not just leave it in
    /// the ArraySlots implementation unused. After removing a head while the
    /// allocation has many other items, the first slot advances by one; a
    /// push into the room just made restores its address.
    #[test]
    fn queue_front_sends_reuse_the_existing_allocation() {
        let mut interp = Interp::new();
        let class = interp.classes().lookup("Queue").expect("Queue is native");
        let caller = interp.caller();
        let queue = interp
            .send_message(class, b"NEW", None, &[], caller)
            .expect("Queue~new runs")
            .expect("Queue~new answers a queue");
        interp.roots.activity_mut().push_temp(queue);
        for i in 1..=32 {
            interp
                .send_message(
                    queue,
                    b"QUEUE",
                    None,
                    &[ObjRef::small_int(i)],
                    interp.caller(),
                )
                .expect("queue runs");
        }
        let store = store_of(&mut interp, queue).expect("queue has a store");
        let front = interp.array_slots(store).expect("array store").as_ptr();
        let pulled = interp
            .send_message(queue, b"PULL", None, &[], interp.caller())
            .expect("pull runs");
        assert_eq!(pulled, ObjRef::small_int(1));
        assert_eq!(
            interp.array_slots(store).expect("array store").as_ptr(),
            front.wrapping_add(1)
        );
        interp
            .send_message(
                queue,
                b"PUSH",
                None,
                &[ObjRef::small_int(99)],
                interp.caller(),
            )
            .expect("push runs");
        let slots = interp.array_slots(store).expect("array store");
        assert_eq!(slots.as_ptr(), front);
        assert_eq!(slots[0], ObjRef::small_int(99));
        assert_eq!(slots[1], ObjRef::small_int(2));
        assert_eq!(slots.len(), 32);
    }

    /// Indexing, insertion, deletion, copied queues, sections and suppliers
    /// must all use logical positions after the head of the storage moves.
    /// Heap objects stay live through these operations even under collection
    /// at every allocation. A CircularQueue subclass exercises bounded FIFO
    /// and LIFO traffic through the same primitives.
    #[test]
    fn queues_with_front_room_keep_their_contents_and_subclass_behaviour() {
        let source = r#"
q = .myq~new
DO i = 1 TO 12
  q~queue(.payload~new(i))
END
DO 4
  dropped = q~pull
END
DROP dropped
say q~peek~value q[2]~value q~items q~first q~last
q~push(.payload~new(40))
q~append(.payload~new(50))
q~put(.payload~new(60), 3)
q~insert(.payload~new(41), 1)
say q~remove(3)~value q~delete(2)~value
s = q~section(2, 3)
say s[1]~value s[2]~value s[3]~value
c = q~copy
say c~pull~value q~peek~value c~items q~items
s = q~supplier
total = 0
DO WHILE s~available
  total += s~item~value
  s~next
END
say total
q~empty
q~push(.nil)
say q~items (q~pull == .nil) q~items
c = .myc~new(3)
DO i = 1 TO 8
  evicted = c~queue(i)
END
say evicted c~allItems~makeString('L', ',')
say c~push(99) c~allItems~makeString('L', ',')
say c~pull c~append(10) c~allItems~makeString('L', ',')
::class myq subclass Queue
::class myc subclass CircularQueue
::class payload
::attribute value
::method init
  expose value
  use arg value
"#;
        let expected =
            b"5 6 8 1 8\n5 41\n60 7 8\n40 40 8 9\n207\n1 1 0\n5 6,7,8\n8 99,6,7\n99 3 6,7,10\n";
        let plain = crate::run_program(
            "/queue.rex",
            source.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        let stress = crate::run_program_collect_every_alloc(
            "/queue.rex",
            source.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        assert!(stress.collections > 0);
        for outcome in [plain, stress] {
            assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
            assert!(outcome.stderr.is_empty());
            assert_eq!(outcome.stdout, expected);
        }
    }
}

#[cfg(all(
    test,
    hegel_tests,
    target_os = "linux",
    target_pointer_width = "64",
    not(miri),
    not(loom)
))]
mod model;

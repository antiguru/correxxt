use correxxt_core::{BehaviourHandle, Body, Bytes, Heap, ObjRef, RootSet, ScopePools};

#[test]
fn an_object_with_uninit_is_reported_rather_than_swept_immediately() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    let obj = heap.alloc(Body::Instance {
        class: ObjRef::heap(1_000_000, 0),
        behaviour: BehaviourHandle::new(0),
        name: None,
        pools: ScopePools::new(),
        own: None,
        native: None,
    });
    assert!(heap.set_uninit(obj), "the handle names a live object");
    let stats = heap.collect(&roots);
    assert_eq!(stats.pending_uninit, vec![obj]);
    assert!(
        heap.peek(obj).is_some(),
        "it must survive until UNINIT has run"
    );
    assert!(heap.get(obj).unwrap().has_uninit(), "and still be flagged");

    // The resurrection is one-shot: once the finalizer has been reported, the
    // object is ordinary again and the next collection takes it. Without this
    // the object would be resurrected on every collection for the rest of the
    // run, which is a leak the first half of the test cannot see.
    heap.clear_uninit_all(&[obj]);
    let stats = heap.collect(&roots);
    assert_eq!(stats.pending_uninit, vec![]);
    assert!(heap.peek(obj).is_none(), "and it is swept this time");
}

#[test]
fn a_weak_reference_does_not_keep_its_target_alive() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let target = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"target"),
        num: None,
    });
    let weak = heap.alloc(Body::WeakRef(target));
    roots.add_global(".WEAK", weak);
    heap.collect(&roots);
    assert!(
        heap.peek(target).is_none(),
        "the target was only weakly held"
    );
}

#[test]
fn a_cleared_weak_reference_reads_as_nil() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let target = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"target"),
        num: None,
    });
    let weak = heap.alloc(Body::WeakRef(target));
    roots.add_global(".WEAK", weak);
    heap.collect(&roots);
    assert!(matches!(heap.get(weak).map(|o| &o.body), Some(Body::WeakRef(r)) if *r == ObjRef::NIL));
}

#[test]
fn a_weak_reference_to_a_handle_carried_value_is_not_cleared() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    for target in [
        ObjRef::inline_byte(b'x'),
        ObjRef::small_int(12346).expect("a small integer"),
    ] {
        let weak = heap.alloc(Body::WeakRef(target));
        roots.add_global(".WEAK", weak);
        heap.collect(&roots);
        assert!(
            matches!(heap.get(weak).map(|o| &o.body), Some(Body::WeakRef(r)) if *r == target),
            "{target:?}"
        );
    }
}

#[test]
fn a_weak_reference_to_an_uninit_pending_object_is_still_cleared() {
    // The oracle clears weak references BEFORE the uninit list is marked, so
    // resurrection for UNINIT must not retroactively rescue a weak reference.
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let target = heap.alloc(Body::Instance {
        class: ObjRef::heap(1_000_000, 0),
        behaviour: BehaviourHandle::new(0),
        name: None,
        pools: ScopePools::new(),
        own: None,
        native: None,
    });
    assert!(heap.set_uninit(target), "the handle names a live object");
    let weak = heap.alloc(Body::WeakRef(target));
    roots.add_global(".WEAK", weak);
    let stats = heap.collect(&roots);
    assert_eq!(
        stats.pending_uninit,
        vec![target],
        "it is still queued for UNINIT"
    );
    assert!(
        heap.peek(target).is_some(),
        "and still alive until UNINIT has run"
    );
    assert!(
        matches!(heap.get(weak).map(|o| &o.body), Some(Body::WeakRef(r)) if *r == ObjRef::NIL),
        "but the weak reference was cleared before resurrection, as in the oracle"
    );
}

/// Flagging an object that was flagged and cleared before the collection
/// reports it once, not once per flagging.
#[test]
fn an_object_flagged_twice_across_a_clear_is_reported_once() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    let obj = heap.alloc(Body::Instance {
        class: ObjRef::heap(1_000_000, 0),
        behaviour: BehaviourHandle::new(0),
        name: None,
        pools: ScopePools::new(),
        own: None,
        native: None,
    });
    assert!(heap.set_uninit(obj), "the handle names a live object");
    heap.clear_uninit_all(&[obj]);
    assert!(heap.set_uninit(obj), "and can be flagged again");
    let stats = heap.collect(&roots);
    assert_eq!(stats.pending_uninit, vec![obj]);
}

/// A flagged object that stays unreachable across several collections is
/// resurrected every time and reported once.
#[test]
fn a_still_unreachable_flagged_object_is_reported_once_and_resurrected_every_time() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    let obj = heap.alloc(Body::Instance {
        class: ObjRef::heap(1_000_000, 0),
        behaviour: BehaviourHandle::new(0),
        name: None,
        pools: ScopePools::new(),
        own: None,
        native: None,
    });
    assert!(heap.set_uninit(obj), "the handle names a live object");
    assert_eq!(heap.collect(&roots).pending_uninit, vec![obj]);
    assert_eq!(
        heap.collect(&roots).pending_uninit,
        vec![],
        "reported once, not once per collection"
    );
    assert!(heap.peek(obj).is_some(), "and still alive to be finalized");
}

/// `take_uninit_flagged` answers every flagged object and leaves none behind.
#[test]
fn taking_the_flagged_objects_clears_every_flag() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let mut objects = Vec::new();
    for index in 0..3 {
        let obj = heap.alloc(Body::Instance {
            class: ObjRef::heap(1_000_000, 0),
            behaviour: BehaviourHandle::new(0),
            name: None,
            pools: ScopePools::new(),
            own: None,
            native: None,
        });
        roots.add_global(&format!(".KEPT{index}"), obj);
        assert!(heap.set_uninit(obj));
        objects.push(obj);
    }
    assert_eq!(
        heap.collect(&roots).pending_uninit,
        vec![],
        "a rooted object is never unreachable, so no collection reports it"
    );
    assert_eq!(heap.take_uninit_flagged(), objects);
    assert_eq!(heap.take_uninit_flagged(), vec![]);
    for obj in objects {
        assert!(!heap.get(obj).expect("still rooted").has_uninit());
    }
}

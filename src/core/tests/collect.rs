use correxxt_core::{
    BehaviourId, Body, Bytes, Heap, ObjRef, Object, RootSet, SlotRef, VarRef, VarRefHome,
};

#[test]
fn unreachable_objects_are_swept() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"garbage"),
        num: None,
    });
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 1);
    assert_eq!(heap.live_count(), 0);
}

#[test]
fn objects_reachable_from_a_root_survive() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let kept = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"kept"),
        num: None,
    });
    roots.add_global(".KEPT", kept);
    heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"dropped"),
        num: None,
    });
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 1);
    assert_eq!(stats.live, 1);
    assert!(heap.get(kept).is_some());
}

#[test]
fn transitively_reachable_objects_survive() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let leaf = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"leaf"),
        num: None,
    });
    let holder = heap.alloc(Body::array(vec![Some(leaf)]));
    roots.add_global(".HOLDER", holder);
    heap.collect(&roots);
    assert!(heap.get(leaf).is_some());
}

#[test]
fn reference_cycles_are_collected() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    let a = heap.alloc(Body::array(vec![None]));
    let b = heap.alloc(Body::array(vec![Some(a)]));
    // Written in place: a replaced body would hold bytes the heap was never
    // told of.
    let Some(Object {
        body: Body::Array { slots, .. },
        ..
    }) = heap.get_mut(a)
    else {
        panic!("a exists")
    };
    slots.set(0, Some(b));
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 2, "a cycle with no root must not survive");
}

#[test]
fn swept_slots_are_reused_by_the_next_allocation() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"x"),
        num: None,
    });
    heap.collect(&roots);
    let reused = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"y"),
        num: None,
    });
    assert_eq!(
        heap.slot_capacity(),
        1,
        "the freed slot was reused, not appended"
    );
    assert!(heap.get(reused).is_some());
}

#[test]
fn a_handle_to_a_swept_object_does_not_alias_the_slots_next_occupant() {
    let mut heap = Heap::new();
    let roots = RootSet::new();
    let stale = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"x"),
        num: None,
    });
    heap.collect(&roots);
    let reused = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"y"),
        num: None,
    });
    assert_ne!(stale, reused, "reuse must bump the generation");
    assert!(
        heap.get(stale).is_none(),
        "the stale handle reads as a miss"
    );
    assert!(
        matches!(heap.get(reused).map(|o| &o.body), Some(Body::Text { bytes, .. }) if bytes.as_slice() == b"y")
    );
}

#[test]
fn a_stems_tails_and_default_are_traced() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let tail = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"kept"),
        num: None,
    });
    let default = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"dflt"),
        num: None,
    });
    let seed = correxxt_core::HashSeed::new(1, 2);
    let mut tails = correxxt_core::Tails::new();
    tails.set(seed, b"1", Some(tail));
    // A tombstone: present, and reaching nothing.
    tails.set(seed, b"2", None);
    let stem = heap.alloc_with_uncollected(
        BehaviourId::STEM,
        Body::Stem {
            name: b"A.".to_vec().into_boxed_slice(),
            default: Some(default),
            tails,
            exposed: None,
        },
    );
    roots.add_global("a.", stem);
    heap.collect(&roots);
    assert!(heap.get(tail).is_some(), "a live tail was swept");
    assert!(heap.get(default).is_some(), "the stem default was swept");
}

#[test]
fn slot_frames_keep_locals_alive_and_release_them_on_pop() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let frame = roots.push_slots(2);
    let v = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"local"),
        num: None,
    });
    roots.set_frame_slot(frame, 0, v);
    heap.collect(&roots);
    assert!(heap.get(v).is_some(), "a live local was swept");
    roots.activity_mut().pop_slots(frame);
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 1, "the local outlived its frame");
}

#[test]
fn a_slot_frame_grows_for_a_name_the_plan_never_saw() {
    let mut roots = RootSet::new();
    let frame = roots.push_slots(1);
    let index = roots.activity_mut().grow_slots_of(frame, 1);
    assert_eq!(index, 1);
}

/// A frame below the top one grows, and every value in both frames stays
/// where its frame's offsets say and stays a root.
#[test]
fn growing_a_frame_below_the_top_keeps_every_frames_values() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let outer = roots.push_slots(1);
    let inner = roots.push_slots(2);
    let text = |heap: &mut Heap, bytes: &[u8]| {
        heap.alloc(Body::Text {
            bytes: Bytes::from_slice(bytes),
            num: None,
        })
    };
    let (a, b, c, d) = (
        text(&mut heap, b"a"),
        text(&mut heap, b"b"),
        text(&mut heap, b"c"),
        text(&mut heap, b"d"),
    );
    roots.set_frame_slot_of(outer, 0, a);
    roots.set_frame_slot(inner, 0, b);
    roots.set_frame_slot(inner, 1, c);

    let grown = roots.activity_mut().grow_slots_of(outer, 1);
    assert_eq!(grown, 1);
    roots.set_frame_slot_of(outer, grown, d);

    assert_eq!(roots.frame_slot_of(outer, 0), Some(a));
    assert_eq!(roots.frame_slot_of(outer, grown), Some(d));
    assert_eq!(roots.frame_slot(inner, 0), Some(b));
    assert_eq!(roots.frame_slot(inner, 1), Some(c));
    assert_eq!(roots.activity().frame_len(outer), 2);
    assert_eq!(roots.activity().frame_len(inner), 2);
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 0, "a value in a grown frame was swept");

    roots.activity_mut().pop_slots(inner);
    assert_eq!(roots.frame_slot(outer, grown), Some(d));
    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 2, "the popped frame's values outlived it");
}

/// Activation frames nest like any stack's call and return do, so popping
/// the outer of two open frames while the inner one is live panics where
/// the mistake is made instead of truncating the inner frame's locals.
#[test]
#[should_panic(expected = "pop_slots on a frame that is not the top one")]
fn popping_a_frame_that_is_not_the_top_one_panics() {
    let mut roots = RootSet::new();
    let outer = roots.push_slots(1);
    let _inner = roots.push_slots(1);
    roots.activity_mut().pop_slots(outer);
}

/// A cleared slot reads as unset, and that is **distinguishable from a slot
/// holding `.nil`** -- which is why `ObjRef::NIL` cannot encode "unset" and
/// this operation has to exist at all.
/// ```text
/// a = 5     ; drop a ; say a   ->  A                 (unset: the derived name)
/// x = .nil            ; say x  ->  The NIL object    (`.nil` is a value)
/// y = .nil  ; drop y  ; say y  ->  Y                 (unset again, not NIL)
/// ```
#[test]
fn a_cleared_slot_is_unset_and_differs_from_one_holding_nil() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let frame = roots.push_slots(2);

    let five = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"5"),
        num: None,
    });
    roots.set_frame_slot(frame, 0, five);
    roots.set_frame_slot(frame, 1, ObjRef::NIL);

    assert_eq!(roots.frame_slot(frame, 0), Some(five));
    assert_eq!(
        roots.frame_slot(frame, 1),
        Some(ObjRef::NIL),
        "a variable assigned .nil holds a value"
    );

    roots.clear_frame_slot(frame, 0);
    roots.clear_frame_slot(frame, 1);

    assert_eq!(
        roots.frame_slot(frame, 0),
        None,
        "drop a leaves the slot unset"
    );
    assert_eq!(
        roots.frame_slot(frame, 1),
        None,
        "drop y on a .nil-holding variable leaves it unset, not holding NIL"
    );
}

/// Clearing a slot stops it being a root, so the value it held becomes
/// collectable.
#[test]
fn a_cleared_slot_stops_being_a_root() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let frame = roots.push_slots(1);

    let v = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"dropped"),
        num: None,
    });
    roots.set_frame_slot(frame, 0, v);

    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 0, "a slot still holding the value is a root");
    assert!(heap.get(v).is_some());

    roots.clear_frame_slot(frame, 0);

    let stats = heap.collect(&roots);
    assert_eq!(stats.swept, 1, "a cleared slot must stop rooting its value");
    assert!(
        heap.get(v).is_none(),
        "the dropped value should be gone, not merely unreachable through slot()"
    );
}

/// Growth never hands out a cleared slot's index, and that is a requirement
/// rather than an accident of `grow_slots_of` appending.
#[test]
fn growth_does_not_recycle_a_cleared_slot() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let frame = roots.push_slots(1);

    let v = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"a"),
        num: None,
    });
    roots.set_frame_slot(frame, 0, v);
    roots.clear_frame_slot(frame, 0);

    let grown = roots.activity_mut().grow_slots_of(frame, 1);
    assert_eq!(grown, 1, "growth appends rather than reusing the cleared 0");

    // The cleared slot is still addressable and still its own name's, so a
    // later assignment to that name lands where the plan says it should.
    roots.set_frame_slot(frame, 0, v);
    assert_eq!(roots.frame_slot(frame, 0), Some(v));
    assert_eq!(
        roots.frame_slot(frame, grown),
        None,
        "growth yields an unset slot"
    );
}

/// A frame slot holding `value`, promoted into a cell whose object a
/// `VarRef` names, the shape `>name` builds; the reference is a temporary.
fn referenced_cell(heap: &mut Heap, roots: &mut RootSet, value: ObjRef) -> (SlotRef, u32) {
    let frame = roots.push_slots(1);
    roots.set_frame_slot(frame, 0, value);
    let cell = roots.new_cell();
    let object = heap.alloc(Body::Cell(cell, b"V".as_slice().into()));
    let slot = roots.promote(frame, 0, object, cell);
    let reference = heap.alloc(Body::VarRef(Box::new(VarRef {
        name: b"V".to_vec().into_boxed_slice(),
        home: VarRefHome::Cell(slot),
    })));
    roots.activity_mut().push_temp(reference);
    roots.activity_mut().pop_slots(frame);
    (slot, cell)
}

/// A cell's value lives as long as the cell's object, which a reference
/// keeps, and the cell is released with the object once nothing holds it.
#[test]
fn a_cells_value_lives_as_long_as_its_object() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let value = heap.alloc(Body::Text {
        bytes: Bytes::from_slice(b"held"),
        num: None,
    });
    let temps = roots.activity_mut().push_frame();
    let (slot, cell) = referenced_cell(&mut heap, &mut roots, value);
    let stats = heap.collect(&roots);
    assert!(stats.freed_cells.is_empty());
    assert!(heap.get(value).is_some());
    assert_eq!(roots.slot_value(slot), Some(value));
    roots.activity_mut().pop_frame(temps);
    let stats = heap.collect(&roots);
    assert_eq!(stats.freed_cells, vec![cell]);
    assert!(heap.get(value).is_none());
    roots.release_cells(&stats.freed_cells);
    assert_eq!(roots.new_cell(), cell);
}

/// A holder the collector did not see is refused when it reads, rather than
/// reading the variable that took the cell next.
#[test]
#[should_panic(expected = "collected while something still held it")]
fn a_collected_cell_is_refused() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let temps = roots.activity_mut().push_frame();
    let (slot, _) = referenced_cell(&mut heap, &mut roots, ObjRef::NIL);
    roots.activity_mut().pop_frame(temps);
    let stats = heap.collect(&roots);
    roots.release_cells(&stats.freed_cells);
    roots.slot_value(slot);
}

fn spike_text(heap: &mut Heap, text: &[u8]) -> ObjRef {
    heap.alloc(Body::Text {
        bytes: Bytes::from_slice(text),
        num: None,
    })
}

#[test]
fn incremental_mark_rescans_mutated_bodies_and_current_roots() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let parent = heap.alloc(Body::array(vec![None]));
    let second_parent = heap.alloc(Body::array(vec![None]));
    roots.add_global(".PARENT", parent);
    roots.add_global(".SECOND", second_parent);
    heap.begin_incremental_mark(&roots);
    assert!(heap.incremental_mark_slice(&roots, &mut |_, _| {}, 2));
    let a = spike_text(&mut heap, b"only reachable through the changed parent");
    let b = spike_text(&mut heap, b"only reachable through the new root");
    let c = spike_text(&mut heap, b"not reachable at all");
    let d = spike_text(&mut heap, b"only reachable through the second parent");
    let Some(Body::Array { slots, .. }) = heap.get_mut(parent).map(|o| &mut o.body) else {
        panic!("parent is an array");
    };
    slots.set(0, Some(a));
    let Some(Body::Array { slots, .. }) = heap.peek_mut(second_parent).map(|o| &mut o.body) else {
        panic!("parent is an array");
    };
    slots.set(0, Some(d));
    roots.add_global(".LATE", b);
    let stats = heap.finish_incremental_mark(&roots, &mut |_, _| {});
    assert!(
        heap.get(a).is_some(),
        "the write barrier preserves the first new child"
    );
    assert!(heap.get(b).is_some(), "the final root pass sees new roots");
    assert!(heap.get(c).is_none(), "new garbage is not allocated black");
    assert!(
        heap.get(d).is_some(),
        "peek_mut also dirties scanned bodies"
    );
    assert_eq!(stats.live, 5);
}

#[test]
fn incremental_mark_refreshes_edges_outside_the_heap() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let class = heap.mint_class();
    roots.add_global(".TYPE", class);
    let (cell_slot, _) = referenced_cell(&mut heap, &mut roots, ObjRef::NIL);
    heap.begin_incremental_mark(&roots);
    assert!(heap.incremental_mark_slice(&roots, &mut |_, _| {}, 100));
    let cell_value = spike_text(&mut heap, b"only reached through a rewritten cell");
    let superclass = heap.alloc(Body::Class { owned: Vec::new() });
    roots.set_slot_value(cell_slot, cell_value);
    let stats = heap.finish_incremental_mark(&roots, &mut |source, out| {
        if source == class {
            out.push(superclass);
        }
    });
    assert!(heap.get(cell_value).is_some());
    assert!(heap.get(superclass).is_some());
    assert!(stats.freed_cells.is_empty());
    assert!(stats.freed_classes.is_empty());
}

#[test]
fn incremental_mark_weak_fallback_clears_a_target_that_lost_its_root() {
    for weak_is_initially_rooted in [true, false] {
        let mut heap = Heap::new();
        let mut roots = RootSet::new();
        let target = spike_text(&mut heap, b"temporary strong reference");
        let weak = heap.alloc(Body::WeakRef(target));
        if weak_is_initially_rooted {
            roots.add_global(".WEAK", weak);
        }
        let frame = roots.activity_mut().push_frame();
        roots.activity_mut().push_temp(target);
        heap.begin_incremental_mark(&roots);
        assert!(heap.incremental_mark_slice(&roots, &mut |_, _| {}, 100));
        roots.activity_mut().pop_frame(frame);
        if !weak_is_initially_rooted {
            roots.add_global(".WEAK", weak);
        }
        heap.finish_incremental_mark(&roots, &mut |_, _| {});
        assert!(matches!(
            heap.get(weak).map(|o| &o.body),
            Some(Body::WeakRef(ObjRef::NIL))
        ));
        assert!(heap.get(target).is_none());
    }
}

#[test]
fn incremental_mark_uninit_fallback_reports_an_object_that_lost_its_root() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let finalizable = heap.alloc(Body::array(vec![None]));
    assert!(heap.set_uninit(finalizable));
    let frame = roots.activity_mut().push_frame();
    roots.activity_mut().push_temp(finalizable);
    heap.begin_incremental_mark(&roots);
    assert!(heap.incremental_mark_slice(&roots, &mut |_, _| {}, 100));
    roots.activity_mut().pop_frame(frame);
    let stats = heap.finish_incremental_mark(&roots, &mut |_, _| {});
    assert_eq!(stats.pending_uninit, vec![finalizable]);
    assert!(heap.get(finalizable).is_some());
}

#[test]
fn rewriting_a_wide_scanned_body_does_not_starve_the_original_mark_frontier() {
    let mut heap = Heap::new();
    let mut roots = RootSet::new();
    let leaf = spike_text(&mut heap, b"initial child");
    let parent = heap.alloc(Body::array(vec![Some(leaf); 32]));
    roots.add_global(".HOT", parent);
    heap.begin_incremental_mark(&roots);
    assert!(!heap.incremental_mark_slice(&roots, &mut |_, _| {}, 2));
    let mut latest = leaf;
    let finished = (0..20).any(|_| {
        latest = spike_text(&mut heap, b"replacement child");
        let Some(Body::Array { slots, .. }) = heap.get_mut(parent).map(|o| &mut o.body) else {
            panic!("parent is an array");
        };
        slots.set(0, Some(latest));
        heap.incremental_mark_slice(&roots, &mut |_, _| {}, 2)
    });
    assert!(
        finished,
        "repeated writes must not reset the original frontier"
    );
    let stats = heap.finish_incremental_mark(&roots, &mut |_, _| {});
    assert!(heap.get(latest).is_some());
    assert_eq!(stats.live, 3);
}

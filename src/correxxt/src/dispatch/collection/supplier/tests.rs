use super::*;

/// What `name` sent to `receiver` with no arguments answers.
fn send(interp: &mut Interp, receiver: ObjRef, name: &[u8]) -> Option<ObjRef> {
    let caller = interp.caller();
    interp
        .send_message(receiver, name, None, &[], caller)
        .expect("the send runs")
}

/// `.array~of(items)~supplier`, held as a temporary.
fn supplier_over(interp: &mut Interp, items: &[&[u8]]) -> ObjRef {
    let args: Vec<Option<ObjRef>> = items.iter().map(|item| Some(interp.text(item))).collect();
    for arg in args.iter().flatten() {
        interp.roots.activity_mut().push_temp(*arg);
    }
    let array_class = interp.object_model().held.array;
    let caller = interp.caller();
    let array = interp
        .send_message(array_class, b"OF", None, &args, caller)
        .expect("OF runs")
        .expect("OF answers an array");
    interp.roots.activity_mut().push_temp(array);
    let supplier = send(interp, array, b"SUPPLIER").expect("SUPPLIER answers a supplier");
    interp.roots.activity_mut().push_temp(supplier);
    supplier
}

fn text_of(interp: &mut Interp, value: Option<ObjRef>) -> Vec<u8> {
    interp
        .to_text(value.expect("the send answers a value"))
        .to_vec()
}

/// A supplier binds its state under the names [`SupplierNames`] made, and
/// `next` moves its position without leaving them, so every read takes the
/// identity path.
#[test]
fn a_supplier_reads_its_state_by_identity_as_it_steps() {
    let mut interp = Interp::new();
    let supplier = supplier_over(&mut interp, &[b"a", b"b"]);
    let scope = interp.object_model().held.supplier;
    assert!(
        shared_state(&interp, supplier, scope).is_some(),
        "a new supplier's state"
    );
    send(&mut interp, supplier, b"NEXT");
    let [_, _, position] = shared_state(&interp, supplier, scope).expect("the state after NEXT");
    assert!(matches!(position.decode(), Decoded::SmallInt(1)));
    let item = send(&mut interp, supplier, b"ITEM");
    assert_eq!(text_of(&mut interp, item), b"b");
}

/// State bound under other copies of the same names is not recognised by
/// identity, and reads and steps the same through the names.
#[test]
fn a_supplier_whose_state_was_bound_by_name_reads_and_steps_the_same() {
    let mut interp = Interp::new();
    let made = supplier_over(&mut interp, &[b"a", b"b"]);
    let scope = interp.object_model().held.supplier;
    let (items, indexes, _) = supplier_state(&mut interp, made).expect("a supplier's state");
    let bare = new_instance(&mut interp, scope).expect("a Supplier instance");
    interp.roots.activity_mut().push_temp(bare);
    let start = interp.counted(0);
    for (name, value) in [
        (SUPPLIER_ITEMS, items),
        (SUPPLIER_INDEXES, indexes),
        (SUPPLIER_POSITION, start),
    ] {
        interp.set_pool_variable(bare, scope, name, value);
    }
    assert!(
        shared_state(&interp, bare, scope).is_none(),
        "names bound as fresh copies"
    );
    let item = send(&mut interp, bare, b"ITEM");
    assert_eq!(text_of(&mut interp, item), b"a");
    send(&mut interp, bare, b"NEXT");
    let item = send(&mut interp, bare, b"ITEM");
    assert_eq!(text_of(&mut interp, item), b"b");
    send(&mut interp, bare, b"NEXT");
    let available = send(&mut interp, bare, b"AVAILABLE");
    assert_eq!(text_of(&mut interp, available), b"0");
}

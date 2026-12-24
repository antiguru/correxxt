//! The order the termination sweep runs class objects in.

use correxxt_classes::{ClassKind, ClassRegistry};
use correxxt_core::ObjRef;

/// A fresh class identity, standing in for the arena allocation the
/// interpreter does. The registry only ever uses one as a key, so a
/// fabricated handle is as good as an allocated one here.
fn mint() -> ObjRef {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    ObjRef::heap(NEXT.fetch_add(1, Ordering::Relaxed), 0)
}

/// A registry holding `.Object` and `.Class`, and then one directive-style
/// class per name with a class-side `UNINIT`, declared in the order given.
fn declare(names: &[&str]) -> ClassRegistry {
    let mut registry = ClassRegistry::new();
    let class_id = mint();
    let object_id = registry.define_class(mint(), "Object", None, ClassKind::Regular, class_id);
    registry.define_reserved(
        class_id,
        "Class",
        Some(object_id),
        ClassKind::Regular,
        class_id,
    );
    registry.refresh_class_behaviour(class_id);
    registry.bootstrap_root_class_behaviour(object_id, class_id);

    for name in names {
        let id = registry.define_unregistered_class(
            mint(),
            name,
            Some(object_id),
            ClassKind::Regular,
            class_id,
        );
        registry.add_class_method(id, "UNINIT");
        registry.check_uninit(id);
    }
    registry
}

/// The sweep order as id strings.
fn sweep(registry: &mut ClassRegistry) -> Vec<String> {
    registry
        .take_uninit_classes_in_sweep_order()
        .into_iter()
        .map(|class| String::from_utf8_lossy(registry.id_string(class)).into_owned())
        .collect()
}

/// Four classes declared `C`, `B`, `A`, `D`, each with
/// `::METHOD uninit CLASS` saying its own id.
#[test]
fn the_sweep_contradicts_declaration_order() {
    let mut registry = declare(&["C", "B", "A", "D"]);
    assert_eq!(sweep(&mut registry), ["D", "A", "B", "C"]);
}

/// Twenty classes declared `A` through `T`.
#[test]
fn twenty_classes_still_run_in_bucket_order() {
    let names: Vec<String> = ('A'..='T').map(|c| c.to_string()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut registry = declare(&refs);
    assert_eq!(
        sweep(&mut registry),
        [
            "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "A", "R", "B",
            "S", "C", "T"
        ]
    );
}

/// Three ids that share a bucket, declared in two orders.
#[test]
fn a_shared_bucket_keeps_entry_order() {
    let mut forward = declare(&["AB", "ZZ", "K"]);
    assert_eq!(sweep(&mut forward), ["AB", "ZZ", "K"]);
    let mut reverse = declare(&["K", "ZZ", "AB"]);
    assert_eq!(sweep(&mut reverse), ["K", "ZZ", "AB"]);
}

/// A class with no class-side `UNINIT` is not in the sweep at all, and an
/// instance-side one does not put it there.
#[test]
fn an_instance_side_uninit_does_not_enter_the_sweep() {
    let mut registry = ClassRegistry::new();
    let class_id = mint();
    let object_id = registry.define_class(mint(), "Object", None, ClassKind::Regular, class_id);
    registry.define_reserved(
        class_id,
        "Class",
        Some(object_id),
        ClassKind::Regular,
        class_id,
    );
    registry.refresh_class_behaviour(class_id);
    registry.bootstrap_root_class_behaviour(object_id, class_id);

    let id = registry.define_unregistered_class(
        mint(),
        "K",
        Some(object_id),
        ClassKind::Regular,
        class_id,
    );
    registry.add_instance_method(id, "UNINIT");
    registry.check_uninit(id);
    assert!(registry.has_uninit(id), "its instances need UNINIT");
    assert!(sweep(&mut registry).is_empty(), "the class object does not");
}

/// The sweep takes its entries, so a second pass over the same registry
/// answers nothing.
#[test]
fn a_second_sweep_of_the_same_registry_is_empty() {
    let mut registry = declare(&["C", "B", "A", "D"]);
    assert_eq!(sweep(&mut registry), ["D", "A", "B", "C"]);
    assert!(sweep(&mut registry).is_empty());
}

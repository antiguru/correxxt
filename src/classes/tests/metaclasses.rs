//! `Class`, the metaclass of the built-in classes, and mixin classes under it.

use correxxt_classes::{ClassKind, ClassRegistry, InheritRefusal};
use correxxt_core::ObjRef;

/// A fresh class identity, standing in for the arena allocation the
/// interpreter does. The registry only ever uses one as a key, so a
/// fabricated handle is as good as an allocated one here.
fn mint() -> ObjRef {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    ObjRef::heap(NEXT.fetch_add(1, Ordering::Relaxed), 0)
}

/// A registry with `.Object` and `.Class` alone.
fn bootstrap_object_and_class() -> (ClassRegistry, ObjRef, ObjRef) {
    let mut r = ClassRegistry::new();
    let class_id = mint();
    let object_id = r.define_class(mint(), "Object", None, ClassKind::Regular, class_id);
    r.define_class(
        class_id,
        "Class",
        Some(object_id),
        ClassKind::Regular,
        class_id,
    );
    r.mark_metaclass(class_id);
    (r, object_id, class_id)
}

// ---------------------------------------------------------------------
// Self-reference: `.class` is an instance of itself.
// ---------------------------------------------------------------------

/// `.Class` is its own metaclass and its own class.
#[test]
fn class_is_an_instance_of_itself_by_identity() {
    let (r, _object, class) = bootstrap_object_and_class();
    assert_eq!(r.metaclass(class), class);
    assert_eq!(r.class_of(class), class);
}

/// The metaclass stands in the class-side order of a class (`class.methods.class-side`).
#[test]
fn the_class_side_order_has_the_metaclass() {
    let (mut r, object, class) = bootstrap_object_and_class();
    let widget = r.define_class(mint(), "Widget", Some(object), ClassKind::Regular, class);
    assert!(r.order(r.class_view(widget)).contains(&class));
}

// ---------------------------------------------------------------------
// R6: the `mixinclass class` row, and the negative control that shows why
// it is "reachable only through METACLASS".
// ---------------------------------------------------------------------

/// `mixinclass_class1.rex`: `Mixin mixinclass class`; `MySingleton subclass
/// object inherit Mixin`. Recorded: error `98.943`, naming the class, the mixin and the
/// base class -- an ordinary Object-hierarchy class can never `~inherit` a
/// `mixinclass class` mixin, because `.Class` is not behind it.
#[test]
fn an_ordinary_object_hierarchy_class_cannot_inherit_a_mixinclass_class_mixin() {
    let (mut r, object, class) = bootstrap_object_and_class();
    let mixin = r.define_class(mint(), "Mixin", Some(class), ClassKind::Mixin, class);
    r.add_class_method(mixin, "GREET");
    let ordinary = r.define_class(
        mint(),
        "MySingleton",
        Some(object),
        ClassKind::Regular,
        class,
    );

    // The refusal carries the base class the recorded message names, which
    // is `.Class` and not the mixin.
    assert_eq!(
        r.inherit(ordinary, mixin, None),
        Err(InheritRefusal::BaseClass(class)),
        "mixinclass_class1.rex recorded 98.943 naming base class \"The Class class\""
    );
    assert!(
        !r.class_has_method(ordinary, "GREET"),
        "the refused inherit donated nothing"
    );
}

/// `q3.rex`: `Mixin mixinclass class` with a class method `GREET`;
/// `MyMeta subclass Class` (no explicit `inherit` yet); then
/// `.MyMeta~inherit(.Mixin)`. Recorded: the `~inherit` call raises no
/// error, `MyMeta~hasmethod('GREET')= 1`, `MyMeta~greet= "hi from mixin"`,
/// and `MyMeta~superclasses` is `Class Mixin` (`.Class` first, from
/// `subclass`, then `.Mixin` appended by `inherit`). `.Class` is behind
/// `MyMeta`, as the mixin class asks.
#[test]
fn a_class_subclassing_class_itself_can_inherit_a_mixinclass_class_mixin() {
    let (mut r, _object, class) = bootstrap_object_and_class();
    let mixin = r.define_class(mint(), "Mixin", Some(class), ClassKind::Mixin, class);
    r.add_class_method(mixin, "GREET");
    let mymeta = r.define_class(mint(), "MyMeta", Some(class), ClassKind::Regular, class);

    r.inherit(mymeta, mixin, None).expect("a legal inherit");

    assert!(
        r.class_has_method(mymeta, "GREET"),
        "q3.rex recorded 'mymeta_hasmethod_greet= 1'"
    );
    assert_eq!(
        r.superclasses(mymeta),
        [class, mixin],
        "q3.rex recorded 'mymeta_superclasses= Class Mixin'"
    );
}

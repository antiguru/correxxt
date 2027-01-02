//! What messages find, in small class trees. The answers were recorded from ooRexx before the
//! code was written, each with a program of the name that the assertion gives.

use correxxt_classes::{ClassKind, ClassRegistry, InheritRefusal, MethodId, OwnEntry};
use correxxt_core::ObjRef;

/// Each test has tables of its own, so small numbers do as the identities of its classes.
fn id(n: u32) -> ObjRef {
    ObjRef::heap(n, 0)
}

/// Use the real named construction boundary. Names have no significance for
/// these method-resolution witnesses, but are unique within a test's registry.
fn add(
    registry: &mut ClassRegistry,
    class: ObjRef,
    superclass: Option<ObjRef>,
    kind: ClassKind,
    metaclass: ObjRef,
) {
    registry.define_unregistered_class(
        class,
        format!("Class{}", class.bits()),
        superclass,
        kind,
        metaclass,
    );
}

fn add_plain(registry: &mut ClassRegistry, class: ObjRef, made_by: ObjRef, object: ObjRef) {
    registry.define_plain_class(class, format!("Class{}", class.bits()), made_by, object);
}

/// `Combo subclass object inherit Mixin1 Mixin2`, where both mixins define `METHODA`:
/// `Mixin1`'s is found.
#[test]
fn first_listed_inherit_mixin_wins_a_name_conflict() {
    let object = id(1);
    let mixin1 = id(2);
    let mixin2 = id(3);
    let combo = id(4);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    g.define(mixin1, &[("METHODA", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, mixin2, Some(object), ClassKind::Mixin, object);
    g.define(mixin2, &[("METHODA", OwnEntry::Method(MethodId(2)))]);

    add(&mut g, combo, Some(object), ClassKind::Regular, object);
    g.inherit(combo, mixin1, None).expect("a legal inherit");
    g.inherit(combo, mixin2, None).expect("a legal inherit");

    assert_eq!(
        g.find(g.instance_view(combo), "METHODA"),
        Some((mixin1, MethodId(1))),
        "mixin_merge.rex recorded 'methoda= M1'"
    );
}

/// The same two mixins in the other order: `Mixin2`'s is found.
#[test]
fn reversing_the_inherit_list_reverses_the_winner() {
    let object = id(1);
    let mixin1 = id(2);
    let mixin2 = id(3);
    let combo = id(4);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    g.define(mixin1, &[("METHODA", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, mixin2, Some(object), ClassKind::Mixin, object);
    g.define(mixin2, &[("METHODA", OwnEntry::Method(MethodId(2)))]);

    add(&mut g, combo, Some(object), ClassKind::Regular, object);
    g.inherit(combo, mixin2, None).expect("a legal inherit");
    g.inherit(combo, mixin1, None).expect("a legal inherit");

    assert_eq!(
        g.find(g.instance_view(combo), "METHODA"),
        Some((mixin2, MethodId(2))),
        "mixin_merge2.rex recorded 'methoda= M2'"
    );
}

/// `Combo subclass Base inherit Mixin1`, where both define `METHODA`: `Base`'s is found.
#[test]
fn an_explicit_superclass_outranks_every_inherited_mixin() {
    let object = id(1);
    let base = id(2);
    let mixin1 = id(3);
    let combo = id(4);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, base, Some(object), ClassKind::Regular, object);
    g.define(base, &[("METHODA", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    g.define(mixin1, &[("METHODA", OwnEntry::Method(MethodId(2)))]);

    add(&mut g, combo, Some(base), ClassKind::Regular, object);
    g.inherit(combo, mixin1, None).expect("a legal inherit");

    assert_eq!(
        g.find(g.instance_view(combo), "METHODA"),
        Some((base, MethodId(1))),
        "mixin_vs_super.rex recorded 'methoda= BASE'"
    );
}

/// `MixinA` and `MixinB` both inherit `MixinBase` and define `METHODX` anew, and `Combo` inherits
/// both: it finds `MixinA`'s `METHODX` and `MixinBase`'s `METHODY`.
#[test]
fn a_diamond_still_prefers_the_first_listed_mixin_and_keeps_the_common_ancestors_own_method() {
    let object = id(1);
    let mixin_base = id(2);
    let mixin_a = id(3);
    let mixin_b = id(4);
    let combo = id(5);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);

    add(&mut g, mixin_base, Some(object), ClassKind::Mixin, object);
    g.define(mixin_base, &[("METHODX", OwnEntry::Method(MethodId(1)))]); // BASE_X
    g.define(mixin_base, &[("METHODY", OwnEntry::Method(MethodId(2)))]); // BASE_Y

    add(&mut g, mixin_a, Some(object), ClassKind::Mixin, object);
    g.inherit(mixin_a, mixin_base, None)
        .expect("a legal inherit");
    g.define(mixin_a, &[("METHODX", OwnEntry::Method(MethodId(3)))]); // A_X

    add(&mut g, mixin_b, Some(object), ClassKind::Mixin, object);
    g.inherit(mixin_b, mixin_base, None)
        .expect("a legal inherit");
    g.define(mixin_b, &[("METHODX", OwnEntry::Method(MethodId(4)))]); // B_X

    add(&mut g, combo, Some(object), ClassKind::Regular, object);
    g.inherit(combo, mixin_a, None).expect("a legal inherit");
    g.inherit(combo, mixin_b, None).expect("a legal inherit");

    let handle = g.instance_view(combo);
    assert_eq!(
        g.find(handle, "METHODX"),
        Some((mixin_a, MethodId(3))),
        "diamond.rex recorded 'methodx= A_X'"
    );
    assert_eq!(
        g.find(handle, "METHODY"),
        Some((mixin_base, MethodId(2))),
        "diamond.rex recorded 'methody= BASE_Y'"
    );
}

/// An instance made before a `define` finds the method (`class.methods.late`).
#[test]
fn define_reaches_an_instance_created_before_it() {
    let object = id(1);
    let widget = id(2);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, widget, Some(object), ClassKind::Regular, object);

    let old_handle = g.instance_view(widget); // "old = .Widget~new"
    g.define(widget, &[("FOO", OwnEntry::Method(MethodId(1)))]);
    let new_handle = g.instance_view(widget); // "new = .Widget~new"

    assert_eq!(
        old_handle, new_handle,
        "define replaced the class's behaviour"
    );
    assert!(g.find(old_handle, "FOO").is_some());
}

/// So does an instance of a subclass.
#[test]
fn define_on_a_superclass_reaches_existing_instances_of_both_classes() {
    let object = id(1);
    let base = id(2);
    let sub = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, base, Some(object), ClassKind::Regular, object);
    add(&mut g, sub, Some(base), ClassKind::Regular, object);

    let old_base = g.instance_view(base); // "oldBase = .Base~new"
    let old_sub = g.instance_view(sub); // "oldSub = .Sub~new"

    g.define(base, &[("QUUX", OwnEntry::Method(MethodId(1)))]);

    assert!(g.find(old_base, "QUUX").is_some());
    assert!(g.find(old_sub, "QUUX").is_some());
}

/// A class object follows every change to its metaclass's instance methods, a class made by
/// `new` too (`class.methods.late`).
#[test]
fn a_class_object_follows_its_metaclass() {
    let object = id(1);
    let meta = id(2);
    let declared = id(3);
    let made = id(4);
    let below = id(5);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, meta, Some(object), ClassKind::Regular, object);
    add(&mut g, declared, Some(object), ClassKind::Regular, meta);
    add(&mut g, below, Some(declared), ClassKind::Regular, object);
    add_plain(&mut g, made, meta, object);

    g.define(meta, &[("LATER", OwnEntry::Method(MethodId(1)))]);
    for class in [declared, made, below] {
        assert!(
            g.find(g.class_view(class), "LATER").is_some(),
            "{class:?} missed its metaclass's define"
        );
    }
    g.delete(meta, "LATER");
    for class in [declared, made, below] {
        assert!(
            !g.find(g.class_view(class), "LATER").is_some(),
            "{class:?} missed its metaclass's delete"
        );
    }
}

/// An instance made before an `inherit` finds the mixin's method.
#[test]
fn inherit_reaches_an_instance_created_before_it() {
    let object = id(1);
    let widget = id(2);
    let mixin1 = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, widget, Some(object), ClassKind::Regular, object);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    g.define(mixin1, &[("BAR", OwnEntry::Method(MethodId(1)))]);

    let old_handle = g.instance_view(widget); // "old = .Widget~new"
    g.inherit(widget, mixin1, None).expect("a legal inherit");

    assert!(
        g.find(old_handle, "BAR").is_some(),
        "inherit_visibility.rex recorded 'old hasmethod BAR= 1'"
    );
    assert_eq!(old_handle, g.instance_view(widget));
}

/// So does an instance of a subclass.
#[test]
fn inherit_on_a_superclass_reaches_an_existing_subclass_instance_too() {
    let object = id(1);
    let base = id(2);
    let sub = id(3);
    let mixin1 = id(4);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, base, Some(object), ClassKind::Regular, object);
    add(&mut g, sub, Some(base), ClassKind::Regular, object);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    g.define(mixin1, &[("BAZ", OwnEntry::Method(MethodId(1)))]);

    let old_base = g.instance_view(base);
    let old_sub = g.instance_view(sub);

    g.inherit(base, mixin1, None).expect("a legal inherit");

    assert!(
        g.find(old_base, "BAZ").is_some(),
        "inherit_subclass_visibility.rex recorded 'oldBase hasmethod BAZ= 1'"
    );
    assert!(
        g.find(old_sub, "BAZ").is_some(),
        "inherit_subclass_visibility.rex recorded 'oldSub hasmethod BAZ= 1'"
    );
}

/// A class method of a mixin class is a class method of the class that inherits it, and no
/// instance finds it.
#[test]
fn inherit_donates_a_mixins_class_side_methods_to_the_class_object_not_its_instances() {
    let object = id(1);
    let greeter_mixin = id(2);
    let my_class = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(
        &mut g,
        greeter_mixin,
        Some(object),
        ClassKind::Mixin,
        object,
    );

    g.define_class_method(greeter_mixin, "GREET", MethodId(1));

    add(&mut g, my_class, Some(object), ClassKind::Regular, object);
    g.inherit(my_class, greeter_mixin, None)
        .expect("a legal inherit");

    assert!(
        g.find(g.class_view(my_class), "GREET").is_some(),
        "mixinclass_object_class_method.rex recorded 'MyClass~hasmethod(GREET)= 1'"
    );
    assert_eq!(
        g.find(g.class_view(my_class), "GREET"),
        Some((greeter_mixin, MethodId(1))),
        "mixinclass_object_class_method.rex recorded 'MyClass~greet= CLASS-SIDE GREET'"
    );
    assert!(
        !g.find(g.instance_view(my_class), "GREET").is_some(),
        "mixinclass_object_class_method.rex recorded 'inst~hasmethod(GREET)= 0'"
    );
}

/// Copied methods are the class's own: its superclasses stay as they are, and `scope` answers
/// the class.
#[test]
fn inherit_instance_methods_donates_without_a_superclass_edge() {
    let object = id(1);
    let target = id(2);
    let donor = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, target, Some(object), ClassKind::Regular, object);
    add(&mut g, donor, Some(object), ClassKind::Regular, object);
    g.define(donor, &[("DONATED", OwnEntry::Method(MethodId(1)))]);

    let ancestors_before: Vec<ObjRef> = g.superclasses(target).to_vec();
    let before_handle = g.instance_view(target); // "before = .Target~new"
    assert!(
        !g.find(before_handle, "DONATED").is_some(),
        "inherit_instance_methods.rex recorded 'before hasmethod DONATED= 0'"
    );

    g.copy_methods(target, donor);

    let after_handle = g.instance_view(target); // "after = .Target~new"

    assert_eq!(
        g.superclasses(target),
        ancestors_before,
        "inherit_instance_methods.rex recorded 'Target~superClasses' unchanged"
    );
    assert_eq!(before_handle, after_handle);
    assert!(
        g.find(after_handle, "DONATED").is_some(),
        "inherit_instance_methods.rex recorded 'after hasmethod DONATED= 1'"
    );
    assert_eq!(g.find(after_handle, "DONATED"), Some((target, MethodId(1))));
}

/// `Set` and `Bag` have equal lists of superclasses and different methods, because each got
/// copies of its own.
#[test]
fn two_classes_with_identical_ancestors_can_still_answer_to_different_method_sets() {
    let object = id(1);
    let map_collection = id(2);
    let set_collection = id(3);
    let set_mixin = id(4);
    let bag_mixin = id(5);
    let set_like = id(6);
    let bag_like = id(7);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(
        &mut g,
        map_collection,
        Some(object),
        ClassKind::Mixin,
        object,
    );
    add(
        &mut g,
        set_collection,
        Some(object),
        ClassKind::Mixin,
        object,
    );

    add(&mut g, set_mixin, Some(object), ClassKind::Regular, object);
    g.define(set_mixin, &[("SETONLY", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, bag_mixin, Some(object), ClassKind::Regular, object);
    g.define(bag_mixin, &[("BAGONLY", OwnEntry::Method(MethodId(2)))]);

    add(&mut g, set_like, Some(object), ClassKind::Regular, object);
    add(&mut g, bag_like, Some(object), ClassKind::Regular, object);
    g.inherit(set_like, map_collection, None)
        .expect("a legal inherit");
    g.inherit(set_like, set_collection, None)
        .expect("a legal inherit");
    g.inherit(bag_like, map_collection, None)
        .expect("a legal inherit");
    g.inherit(bag_like, set_collection, None)
        .expect("a legal inherit");

    g.copy_methods(set_like, set_mixin);
    g.copy_methods(bag_like, bag_mixin);

    assert_eq!(
        g.superclasses(set_like),
        [object, map_collection, set_collection],
        "matches the measured .Set~superClasses shape: three entries, Object first"
    );
    assert_eq!(
        g.superclasses(set_like),
        g.superclasses(bag_like),
        "the lists are the same, as are .Set~superClasses and .Bag~superClasses"
    );

    let set_methods = g.method_names(g.instance_view(set_like));
    let bag_methods = g.method_names(g.instance_view(bag_like));
    assert!(set_methods.contains("SETONLY"));
    assert!(!set_methods.contains("BAGONLY"));
    assert!(bag_methods.contains("BAGONLY"));
    assert!(!bag_methods.contains("SETONLY"));
    assert_ne!(
        set_methods, bag_methods,
        "identical ancestors, disjoint method sets"
    );
}

/// 98.942 for a class that is no mixin class.
#[test]
fn inherit_refuses_a_non_mixin_class() {
    let object = id(1);
    let plain = id(2);
    let combo = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, plain, Some(object), ClassKind::Regular, object);
    add(&mut g, combo, Some(object), ClassKind::Regular, object);

    assert_eq!(
        g.inherit(combo, plain, None),
        Err(InheritRefusal::NotAMixin),
        "an ordinary class is not an INHERIT target"
    );
    assert_eq!(
        g.superclasses(combo),
        [object],
        "a refused inherit adds no superclass edge"
    );
}

/// 98.944 for a mixin class that is behind the class already.
#[test]
fn inherit_refuses_re_inheriting_the_same_mixin() {
    let object = id(1);
    let mixin1 = id(2);
    let combo = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, mixin1, Some(object), ClassKind::Mixin, object);
    add(&mut g, combo, Some(object), ClassKind::Regular, object);

    g.inherit(combo, mixin1, None)
        .expect("the first inherit is legal");
    assert_eq!(
        g.inherit(combo, mixin1, None),
        Err(InheritRefusal::Recursive),
        "the mixin is already an ancestor"
    );
    assert_eq!(
        g.superclasses(combo),
        [object, mixin1],
        "the refused second inherit added no duplicate edge"
    );
}

/// 98.944 for a mixin class that has the class behind it.
#[test]
fn inherit_refuses_a_cycle_through_a_mixins_own_mixinclass_target() {
    let a = id(1);
    let b = id(2);

    let mut g = ClassRegistry::new();
    add(&mut g, a, None, ClassKind::Regular, a);
    add(&mut g, b, Some(a), ClassKind::Mixin, a); // B mixinclass A

    // .A~inherit(.B) -- would cycle without the guard.
    assert_eq!(g.inherit(a, b, None), Err(InheritRefusal::Recursive));
    assert!(
        g.superclasses(a).is_empty(),
        "the root class gained no superclass from the refused inherit"
    );
}

/// Behind each class of a chain comes its superclass, and nothing behind the last.
#[test]
fn resolve_super_scope_answers_the_immediate_ancestor_in_a_linear_chain() {
    let object = id(1);
    let base = id(2);
    let sub = id(3);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, base, Some(object), ClassKind::Regular, object);
    add(&mut g, sub, Some(base), ClassKind::Regular, object);

    let handle = g.instance_view(sub);
    assert_eq!(
        g.find(handle, "NONEXISTENT"),
        None,
        "sanity: nobody defines this method"
    );
    assert_eq!(g.next_in_order(handle, sub), Some(base));
    assert_eq!(g.next_in_order(handle, base), Some(object));
    assert_eq!(
        g.next_in_order(handle, object),
        None,
        "the topmost scope has no superscope, matching the oracle's .nil"
    );
}

/// A search from `MixinB` finds its `METHODX`, where a search of the whole order finds that of
/// `MixinA`.
#[test]
fn a_scope_rooted_lookup_can_disagree_with_the_ordinary_lookup() {
    let object = id(1);
    let mixin_base = id(2);
    let mixin_a = id(3);
    let mixin_b = id(4);
    let combo = id(5);

    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    add(&mut g, mixin_base, Some(object), ClassKind::Mixin, object);
    g.define(mixin_base, &[("METHODX", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, mixin_a, Some(object), ClassKind::Mixin, object);
    g.inherit(mixin_a, mixin_base, None)
        .expect("a legal inherit");
    g.define(mixin_a, &[("METHODX", OwnEntry::Method(MethodId(2)))]);
    add(&mut g, mixin_b, Some(object), ClassKind::Mixin, object);
    g.inherit(mixin_b, mixin_base, None)
        .expect("a legal inherit");
    g.define(mixin_b, &[("METHODX", OwnEntry::Method(MethodId(3)))]);
    add(&mut g, combo, Some(object), ClassKind::Regular, object);
    g.inherit(combo, mixin_a, None).expect("a legal inherit");
    g.inherit(combo, mixin_b, None).expect("a legal inherit");

    let handle = g.instance_view(combo);
    assert_eq!(
        g.find(handle, "METHODX"),
        Some((mixin_a, MethodId(2))),
        "ordinary lookup: first-listed mixin wins, as in diamond.rex"
    );
    assert_eq!(
        g.find_from(handle, "METHODX", mixin_b),
        Some((mixin_b, MethodId(3))),
        "a lookup rooted at MixinB's own scope finds MixinB's own override, \
         not MixinA's -- unreachable from an ordinary lookup alone"
    );
}

/// The methods that a `define` replaced are answered once no class holds them: not an inherited
/// one, and not one that another class holds.
#[test]
fn the_unnamed_methods_are_the_replaced_ones_nothing_else_names() {
    let object = id(1);
    let class = id(2);
    let other = id(3);
    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    g.define(object, &[("BASE", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, class, Some(object), ClassKind::Regular, object);
    add(&mut g, other, Some(object), ClassKind::Regular, object);
    // An older method another class names, and a newer one.
    g.define(other, &[("SHARED", OwnEntry::Method(MethodId(5)))]);
    g.define(class, &[("SHARED", OwnEntry::Method(MethodId(5)))]);
    g.define(class, &[("M", OwnEntry::Method(MethodId(10)))]);
    g.define(class, &[("M", OwnEntry::Method(MethodId(11)))]);
    g.define(class, &[("M", OwnEntry::Method(MethodId(12)))]);
    g.define(class, &[("N", OwnEntry::Method(MethodId(13)))]);
    g.define(other, &[("LATER", OwnEntry::Method(MethodId(13)))]);
    g.define(class, &[("N", OwnEntry::Method(MethodId(14)))]);
    g.define(class, &[("SHARED", OwnEntry::Method(MethodId(15)))]);
    let unnamed = g.take_unnamed_methods();
    assert_eq!(unnamed, vec![(class, MethodId(10)), (class, MethodId(11))]);
    assert!(!g.has_dropped_methods());
    assert!(g.take_unnamed_methods().is_empty());
}

/// A `define` on a class changes the one name for each of its subclasses and leaves every other
/// name as it was.
#[test]
fn a_define_reaches_every_subclass_under_its_one_name() {
    let object = id(1);
    let base = id(2);
    let mid = id(3);
    let leaf = id(4);
    let mut g = ClassRegistry::new();
    add(&mut g, object, None, ClassKind::Regular, object);
    g.define(object, &[("X", OwnEntry::Method(MethodId(1)))]);
    add(&mut g, base, Some(object), ClassKind::Regular, object);
    add(&mut g, mid, Some(base), ClassKind::Regular, object);
    add(&mut g, leaf, Some(mid), ClassKind::Regular, object);
    g.define(mid, &[("Y", OwnEntry::Method(MethodId(2)))]);
    let before = g.instance_view(leaf);
    g.define(base, &[("X", OwnEntry::Method(MethodId(3)))]);
    let handle = g.instance_view(leaf);
    assert_eq!(handle, before, "a subclass keeps its handle");
    assert_eq!(g.find(handle, "X"), Some((base, MethodId(3))));
    assert_eq!(g.find(handle, "Y"), Some((mid, MethodId(2))));
    g.delete(base, "X");
    assert_eq!(g.find(handle, "X"), Some((object, MethodId(1))));
}

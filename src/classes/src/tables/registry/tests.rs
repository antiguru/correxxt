use super::*;

/// `Object`, `Class`, a mixin class `MX` with a class method `UNINIT`, and the
/// classes `names`, in this order. The first `late` of them have no method
/// `UNINIT`, the others have one of their own.
fn world(names: &[&[u8]], late: usize) -> (ClassRegistry, Vec<ObjRef>) {
    let mut registry = ClassRegistry::new();
    let mut next = 0;
    let mut mint = || {
        next += 1;
        ObjRef::heap(next, 0)
    };
    let (object, class) = (mint(), mint());
    registry.define_class(object, "Object", None, ClassKind::Regular, class);
    registry.define_class(class, "Class", Some(object), ClassKind::Regular, class);
    registry.mark_metaclass(class);
    let made = names.iter().enumerate().map(|(at, name)| {
        let id = mint();
        let kind = if *name == b"MX" {
            ClassKind::Mixin
        } else {
            ClassKind::Regular
        };
        registry.define_unregistered_class(id, name, Some(object), kind, class);
        if at >= late {
            let method = MethodId(u32::try_from(at).unwrap());
            registry.define_class_method(id, "UNINIT", method);
        }
        id
    });
    let made = made.collect();
    (registry, made)
}

/// The ids of the classes in the order in which they get the message.
fn at_the_end(registry: &mut ClassRegistry) -> Vec<Vec<u8>> {
    let owed = registry.take_owed_uninits();
    assert!(registry.take_owed_uninits().is_empty(), "each gets it once");
    let ids = owed.iter().map(|&class| registry.id_string(class).to_vec());
    ids.collect()
}

fn order_of(program: &str) -> String {
    let names: Vec<&[u8]> = program.split(' ').map(str::as_bytes).collect();
    let ids = at_the_end(&mut world(&names, 0).0);
    String::from_utf8(ids.join(&b' ')).unwrap()
}

#[test]
fn the_end_goes_through_the_classes_by_place() {
    for (program, order) in [
        ("C B A D", "D A B C"),
        ("K ZZ AB", "K ZZ AB"),
        ("AB ZZ K", "AB ZZ K"),
        (
            "A B C D E F G H I J K L M N O P Q R S T",
            "D E F G H I J K L M N O P Q A R B S C T",
        ),
    ] {
        assert_eq!(order_of(program), order, "{program}");
    }
}

/// A class can have a name that is no text. With bytes from 0 to 255 the name
/// `\x80\xff` would have the place of `K`, and come before it.
#[test]
fn an_id_can_have_bytes_from_80_to_ff() {
    let (mut registry, _) = world(&[b"B", b"\x80\xff", b"K", b"\xe4", b"D"], 0);
    let order: [&[u8]; 5] = [b"D", b"K", b"\xe4", b"\x80\xff", b"B"];
    assert_eq!(at_the_end(&mut registry), order);
}

#[test]
fn a_class_that_gets_the_method_late_comes_after_those_of_its_place() {
    let (mut registry, classes) = world(&[b"QQ", b"ZED", b"MX"], 1);
    registry.inherit(classes[0], classes[2], None).unwrap();
    assert_eq!(at_the_end(&mut registry), [&b"ZED"[..], b"QQ", b"MX"]);
}

#[test]
fn registry_copies_share_class_names_but_change_them_independently() {
    let (original, ids) = world(&[b"MiX\xff"], 1);
    let id = ids[0];
    let mut copy = original.clone();
    assert_eq!(copy.id_string(id), b"MiX\xff");
    assert_eq!(copy.default_name(id), b"The MiX\xff class");
    assert!(std::ptr::eq(copy.id_string(id), original.id_string(id)));
    assert!(std::ptr::eq(
        copy.default_name(id),
        original.default_name(id)
    ));

    copy.set_object_name(id, b"other");
    assert_eq!(copy.object_name(id), b"other");
    assert_eq!(original.object_name(id), b"The MiX\xff class");
    copy.expunge(&[id]);
    assert_eq!(original.id_string(id), b"MiX\xff");
}

/// Creation and removal own both the graph and the names, without making a
/// package's class globally reachable or leaving names for a collected class.
#[test]
fn named_classes_are_entered_and_expunged_as_one_registry() {
    let (mut registry, _) = world(&[], 0);
    let object = registry.lookup("Object").unwrap();
    let metaclass = registry.lookup("Class").unwrap();
    let (visible, system, package, replacement) = (
        ObjRef::heap(3, 0),
        ObjRef::heap(4, 0),
        ObjRef::heap(5, 0),
        ObjRef::heap(6, 0),
    );
    registry.define_class(
        visible,
        "Visible",
        Some(object),
        ClassKind::Regular,
        metaclass,
    );
    registry.define_system_class(
        system,
        "Hidden",
        Some(object),
        ClassKind::Regular,
        metaclass,
    );
    registry.define_unregistered_class(
        package,
        "visible",
        Some(object),
        ClassKind::Regular,
        metaclass,
    );
    assert_eq!(registry.lookup("visible"), Some(visible));
    assert_eq!(registry.lookup("hidden"), None);
    assert_eq!(registry.system_lookup("HiDdEn"), Some(system));
    assert_eq!(registry.id_string(package), b"visible");
    assert!(registry.superclasses(package).contains(&object));
    for class in [visible, system, package] {
        registry.set_object_name(class, b"custom");
    }
    registry.expunge(&[visible, system, package]);
    assert_eq!(registry.lookup("VISIBLE"), None);
    assert_eq!(registry.system_lookup("HIDDEN"), None);
    for class in [visible, system, package] {
        assert!(!registry.slots.contains_key(&class));
        assert!(!registry.default_names.contains_key(&class));
        assert_eq!(registry.set_name(class), None);
        assert!(!registry.subclasses(object).contains(&class));
    }
    registry.define_unregistered_class(
        replacement,
        "Again",
        Some(object),
        ClassKind::Regular,
        metaclass,
    );
    assert_eq!(registry.id_string(replacement), b"Again");
    assert_eq!(registry.object_name(replacement), b"The Again class");
    assert_eq!(registry.lookup("AGAIN"), None);
}

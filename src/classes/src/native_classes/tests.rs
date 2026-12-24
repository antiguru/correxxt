use super::*;

/// The registry with the lines `rows` behind `Object` and `Class`, with `/`
/// for the tabs.
fn made(rows: &[&str]) -> ClassRegistry {
    let rows = [
        &["class/Object/environment", "class/Class/environment"],
        rows,
    ]
    .concat();
    let text: &'static str = rows.join("\n").replace('/', "\t").leak();
    let rows = reading::read(text);
    let classes = rows.classes.into_iter().map(|class| Class {
        id: class.id,
        in_environment: class.in_environment,
        instance_methods: class.instance_methods.leak(),
        class_methods: class.class_methods.leak(),
    });
    let table = Table {
        methods: rows.methods,
        private: rows.private.leak(),
        protected: rows.protected.leak(),
        unguarded: rows.unguarded.leak(),
        classes: classes.collect::<Vec<_>>().leak(),
    };
    make(&table, &mut counting())
}

/// A mint that answers the objects 1, 2 and so on.
fn counting() -> impl FnMut() -> ObjRef {
    let mut next = 0;
    move || {
        next += 1;
        ObjRef::heap(next, 0)
    }
}

fn class(registry: &ClassRegistry, name: &str) -> ObjRef {
    registry.lookup(name).expect("a class of the table")
}

/// The build script writes what it reads.
#[test]
fn the_table_is_the_text() {
    let rows = reading::read(include_str!("../../data/builtin-classes.tsv"));
    assert_eq!(TABLE.methods, rows.methods);
    assert_eq!(TABLE.private, rows.private);
    assert_eq!(TABLE.protected, rows.protected);
    assert_eq!(TABLE.unguarded, rows.unguarded);
    assert_eq!(TABLE.classes.len(), rows.classes.len());
    for (class, rows) in TABLE.classes.iter().zip(&rows.classes) {
        assert_eq!(class.id, rows.id);
        assert_eq!(class.in_environment, rows.in_environment, "{}", rows.id);
        assert_eq!(class.instance_methods, rows.instance_methods, "{}", rows.id);
        assert_eq!(class.class_methods, rows.class_methods, "{}", rows.id);
    }
}

#[test]
fn what_every_class_is_like() {
    let registry = native_classes(&mut counting());
    let (object, metaclass) = (class(&registry, "Object"), class(&registry, "Class"));
    assert_eq!(registry.registered().count(), 28);
    let unnamed: Vec<_> = registry.system_registered().collect();
    let [("REXXINFO", info)] = unnamed[..] else {
        panic!("{unnamed:?}");
    };
    let ids: Vec<ObjRef> = registry.registered().map(|(_, id)| id).collect();
    for id in [&ids[..], &[info]].concat() {
        let superclasses: &[ObjRef] = if id == object { &[] } else { &[object] };
        assert_eq!(registry.superclasses(id), superclasses);
        assert_eq!(registry.metaclass(id), metaclass);
        assert_eq!(registry.class_of(id), metaclass);
        assert_eq!(registry.is_metaclass(id), id == metaclass);
        assert!(registry.is_library(id));
        assert!(!registry.is_mixin(id) && !registry.is_abstract(id));
    }
}

#[test]
fn the_classes_are_entered_in_the_order_of_the_table() {
    let registry = made(&[
        "class/B/environment",
        "class/A/unnamed",
        "class/C/environment",
    ]);
    let subclasses = registry.subclasses(class(&registry, "Object")).iter();
    let ids: Vec<&[u8]> = subclasses.map(|&id| registry.id_string(id)).collect();
    assert_eq!(ids, [b"Class".as_slice(), b"B", b"A", b"C"]);
    assert_eq!(registry.lookup("A"), None);
    assert!(registry.system_lookup("A").is_some());
}

/// `Object` is entered while its metaclass isn't there.
#[test]
fn object_finds_the_methods_of_its_metaclass() {
    let registry = native_classes(&mut counting());
    let found = registry.lookup_class_method(class(&registry, "Object"), "SUBCLASS");
    assert_eq!(found.map(|(scope, _)| scope), registry.lookup("Class"));
}

#[test]
fn a_method_in_common_is_one_method_with_a_scope_in_each_class() {
    let registry = made(&[
        "class/Before/environment",
        "method/M/instance/unguarded/Owner",
        "method/M/class/-/Owner",
        "class/Owner/environment",
        "method/M/class/-/-",
        "method/M/instance/unguarded/-",
        "class/After/environment",
        "method/M/class/-/Owner",
        "method/M/instance/unguarded/Owner",
    ]);
    let ids = ["Before", "Owner", "After"].map(|name| class(&registry, name));
    let (_, of_instances) = registry.lookup_instance_method(ids[1], "M").unwrap();
    let (_, of_class) = registry.lookup_class_method(ids[1], "M").unwrap();
    assert_ne!(of_instances, of_class);
    for id in ids {
        let found = registry.lookup_instance_method(id, "M");
        assert_eq!(found, Some((id, of_instances)));
        let found = registry.lookup_class_method(id, "M");
        assert_eq!(found, Some((id, of_class)));
    }
    assert_eq!(registry.unguarded_native_methods(), [of_instances]);
}

#[test]
fn what_is_special_is_recorded_for_the_method() {
    let registry = made(&[
        "class/C/environment",
        "method/PLAIN/instance/-/-",
        "method/OWN/instance/private/-",
        "method/ASKED/class/protected/-",
        "method/FREE/instance/unguarded/-",
    ]);
    let c = class(&registry, "C");
    let instance = |name| registry.lookup_instance_method(c, name).unwrap().1;
    assert_eq!(registry.private_native_methods(), [instance("OWN")]);
    assert_eq!(registry.unguarded_native_methods(), [instance("FREE")]);
    let (_, asked) = registry.lookup_class_method(c, "ASKED").unwrap();
    assert_eq!(registry.protected_native_methods(), [asked]);
}

#[test]
fn a_hidden_name_is_an_entry_that_stops_the_search() {
    let registry = native_classes(&mut counting());
    for name in ["Stem", "VariableReference"] {
        let id = class(&registry, name);
        assert_eq!(registry.own_entry(id, "=="), Some(OwnEntry::Hidden));
        assert!(!registry.has_method(id, "=="));
        assert!(registry.has_method(id, "||"));
    }
}

use super::*;

const NONE: Option<ObjRef> = None;

/// `Object`, `Class` and the classes that a test makes.
struct World {
    tables: ClassRegistry,
    object: ObjRef,
    class: ObjRef,
    next_class: u32,
    next_method: u32,
}

impl World {
    /// The two classes that every program has, with their methods.
    fn new() -> World {
        let (object, class) = (ObjRef::heap(1, 0), ObjRef::heap(2, 0));
        let mut world = World {
            tables: ClassRegistry::new(),
            object,
            class,
            next_class: 3,
            next_method: 0,
        };
        let tables = &mut world.tables;
        tables.add(object, None, ClassKind::Regular, class);
        tables.add(class, Some(object), ClassKind::Regular, class);
        tables.mark_metaclass(class);
        world.class_method(object, "NEW");
        world.method(object, "COPY");
        world.class_method(class, "NEW");
        world.method(class, "ID");
        world
    }

    fn mint(&mut self) -> ObjRef {
        self.next_class += 1;
        ObjRef::heap(self.next_class - 1, 0)
    }

    fn make(&mut self, superclass: ObjRef, kind: ClassKind, metaclass: ObjRef) -> ObjRef {
        let class = self.mint();
        self.tables.add(class, Some(superclass), kind, metaclass);
        class
    }

    fn sub(&mut self, superclass: ObjRef) -> ObjRef {
        let metaclass = self.tables.metaclass(superclass);
        self.make(superclass, ClassKind::Regular, metaclass)
    }

    fn mixin(&mut self, superclass: ObjRef) -> ObjRef {
        let metaclass = self.tables.metaclass(superclass);
        self.make(superclass, ClassKind::Mixin, metaclass)
    }

    fn plain(&mut self, made_by: ObjRef) -> ObjRef {
        let class = self.mint();
        self.tables.add_plain(class, made_by, self.object);
        class
    }

    fn mint_method(&mut self) -> MethodId {
        self.next_method += 1;
        MethodId(self.next_method - 1)
    }

    fn method(&mut self, class: ObjRef, name: &str) -> MethodId {
        let method = self.mint_method();
        self.tables
            .define(class, &[(name, OwnEntry::Method(method))]);
        method
    }

    fn class_method(&mut self, class: ObjRef, name: &str) -> MethodId {
        let method = self.mint_method();
        self.tables.define_class_method(class, name, method);
        method
    }

    fn order(&self, class: ObjRef) -> &[ObjRef] {
        self.tables.order(self.tables.instance_view(class))
    }

    fn class_order(&self, class: ObjRef) -> &[ObjRef] {
        self.tables.order(self.tables.class_view(class))
    }

    fn find(&self, class: ObjRef, name: &str) -> Option<(ObjRef, MethodId)> {
        self.tables.find(self.tables.instance_view(class), name)
    }

    fn find_class(&self, class: ObjRef, name: &str) -> Option<(ObjRef, MethodId)> {
        self.tables.find(self.tables.class_view(class), name)
    }
}

#[test]
fn the_order_of_a_class_keeps_the_last_place_of_each() {
    let mut w = World::new();
    let shared = w.mixin(w.object);
    let left = w.mixin(w.object);
    let right = w.mixin(w.object);
    w.tables.inherit(left, shared, NONE).unwrap();
    w.tables.inherit(right, shared, NONE).unwrap();
    let both = w.sub(w.object);
    w.tables.inherit(both, left, NONE).unwrap();
    w.tables.inherit(both, right, NONE).unwrap();
    assert_eq!(w.order(both), [both, left, right, shared, w.object]);

    // A mixin class based on a class behind the superclass goes in front of it.
    let base = w.sub(w.object);
    let mid = w.sub(base);
    let based = w.mixin(base);
    let leaf = w.sub(mid);
    w.tables.inherit(leaf, based, NONE).unwrap();
    assert_eq!(w.order(leaf), [leaf, mid, based, base, w.object]);
    let view = w.tables.instance_view(leaf);
    assert_eq!(w.tables.next_in_order(view, mid), Some(based));
    assert_eq!(w.tables.next_in_order(view, w.object), None);
    assert_eq!(w.tables.next_in_order(view, both), None);
}

#[test]
fn the_class_side_order_has_the_metaclass_after_the_class() {
    let mut w = World::new();
    let (object, class) = (w.object, w.class);
    let meta = w.sub(class);
    let meta2 = w.sub(class);
    let base = w.make(object, ClassKind::Regular, meta);
    let mix = w.mixin(object);
    let sub = w.sub(base);
    let sub2 = w.make(base, ClassKind::Regular, meta2);
    w.tables.inherit(sub, mix, NONE).unwrap();
    w.tables.inherit(sub2, mix, NONE).unwrap();
    assert_eq!(w.class_order(sub), [sub, base, meta, mix, class, object]);
    assert_eq!(
        w.class_order(sub2),
        [sub2, meta2, base, meta, mix, class, object]
    );
    assert_eq!(w.class_order(object), [class, object]);
    assert_eq!(w.class_order(class), [class, object]);
}

#[test]
fn a_metaclass_that_is_also_a_superclass_stands_for_what_its_last_place_says() {
    let mut w = World::new();
    let t = w.sub(w.class);
    let instance_who = w.method(t, "WHO");
    let instance_only = w.method(t, "INSTANCE");
    let who = w.class_method(t, "WHO");
    let below = w.make(t, ClassKind::Regular, t);
    assert_eq!(w.find_class(below, "WHO"), Some((t, who)));
    assert_eq!(w.find_class(below, "INSTANCE"), None);
    // As the metaclass of a mixin class it comes after the superclass.
    let mixin = w.make(w.object, ClassKind::Mixin, t);
    w.tables.inherit(below, mixin, NONE).unwrap();
    assert_eq!(w.class_order(below), [below, mixin, t, w.class, w.object]);
    assert_eq!(w.find_class(below, "WHO"), Some((t, instance_who)));
    assert_eq!(w.find_class(below, "INSTANCE"), Some((t, instance_only)));
}

// `GREETER` is behind the metaclass of the mixin class `X`, and the mixin class
// `Y` inherits it.
#[test]
fn the_instance_methods_behind_a_metaclass_stay_wherever_the_mixin_is_named() {
    let mut w = World::new();
    let (object, class) = (w.object, w.class);
    let greeter = w.mixin(class);
    let hi = w.method(greeter, "HI");
    let instance_who = w.method(greeter, "WHO");
    let who = w.class_method(greeter, "WHO");
    let class_hi = w.class_method(greeter, "CLASSHI");
    let meta = w.sub(class);
    w.tables.inherit(meta, greeter, NONE).unwrap();
    let x = w.make(object, ClassKind::Mixin, meta);
    let y = w.mixin(class);
    w.tables.inherit(y, greeter, NONE).unwrap();
    let both = |first, second, w: &mut World| {
        let below = w.sub(class);
        w.tables.inherit(below, first, NONE).unwrap();
        w.tables.inherit(below, second, NONE).unwrap();
        below
    };
    let xy = both(x, y, &mut w);
    assert_eq!(w.class_order(xy), [xy, x, meta, y, greeter, class, object]);
    assert_eq!(w.find_class(xy, "HI"), Some((greeter, hi)));
    assert_eq!(w.find_class(xy, "WHO"), Some((greeter, instance_who)));
    assert_eq!(w.find_class(xy, "CLASSHI"), Some((greeter, class_hi)));
    let yx = both(y, x, &mut w);
    assert_eq!(w.find_class(yx, "HI"), Some((greeter, hi)));
    assert_eq!(w.find_class(yx, "CLASSHI"), None);
    assert_eq!(w.find_class(y, "HI"), None);
    assert_eq!(w.find_class(y, "WHO"), Some((greeter, who)));
}

#[test]
fn new_of_class_is_for_metaclasses() {
    let mut w = World::new();
    let (object, class) = (w.object, w.class);
    let owner = |found: Option<(ObjRef, MethodId)>| found.unwrap().0;
    let k = w.sub(object);
    let meta = w.sub(class);
    let of_object = w.mixin(object);
    let of_class = w.mixin(class);
    let with_class = w.sub(class);
    w.tables.inherit(with_class, of_class, NONE).unwrap();
    let with_object = w.sub(class);
    w.tables.inherit(with_object, of_object, NONE).unwrap();
    assert_eq!(owner(w.find_class(k, "NEW")), object);
    assert_eq!(owner(w.find_class(object, "NEW")), object);
    assert_eq!(owner(w.find_class(class, "NEW")), class);
    assert_eq!(owner(w.find_class(meta, "NEW")), class);
    assert_eq!(owner(w.find_class(with_class, "NEW")), class);
    assert_eq!(owner(w.find_class(with_object, "NEW")), object);
    for any in [object, class, k, meta, with_class, with_object] {
        assert_eq!(owner(w.find_class(any, "ID")), class);
    }
}

#[test]
fn a_plain_class_answers_what_its_metaclass_gives() {
    let mut w = World::new();
    let (object, class) = (w.object, w.class);
    let meta = w.sub(class);
    let greet = w.method(meta, "GREET");
    let plain = w.plain(meta);
    assert!(w.tables.is_plain(plain));
    assert_eq!(w.class_order(plain), [meta, class, object]);
    assert_eq!(w.order(plain), [plain, object]);
    assert_eq!(w.find_class(plain, "NEW"), None);
    assert_eq!(w.find_class(plain, "GREET"), Some((meta, greet)));
    assert!(!w.tables.subclasses(object).contains(&plain));
    assert_eq!(w.tables.metaclass(plain), meta);
    assert_eq!(w.tables.class_of(plain), meta);
    assert!(!w.tables.is_metaclass(plain));

    let below = w.sub(plain);
    assert_eq!(w.find_class(below, "NEW").unwrap().0, object);
    assert_eq!(w.class_order(below), [below, meta, class, object]);
}

#[test]
fn placing_a_plain_class_makes_it_a_subclass() {
    let mut w = World::new();
    let meta = w.sub(w.class);
    let base = w.sub(w.object);
    let base_make = w.class_method(base, "MAKE");
    let mix = w.mixin(w.object);
    let plain = w.plain(meta);
    let own = w.method(plain, "OWN");
    w.tables.inherit(plain, mix, NONE).unwrap();
    let below = w.sub(plain);
    let views = (w.tables.instance_view(plain), w.tables.class_view(plain));
    assert_eq!(w.order(below), [below, plain, mix, w.object]);
    assert_eq!(w.find_class(below, "MAKE"), None);
    let stamp = w.tables.ancestry_stamp();

    w.tables.place(plain, base, meta);
    assert_ne!(w.tables.ancestry_stamp(), stamp);
    assert!(!w.tables.is_plain(plain));
    assert_eq!(
        views,
        (w.tables.instance_view(plain), w.tables.class_view(plain))
    );
    assert_eq!(w.tables.superclasses(plain), [base]);
    assert_eq!(w.tables.subclasses(base), [plain]);
    assert!(w.tables.subclasses(mix).is_empty());
    assert_eq!(w.order(below), [below, plain, base, w.object]);
    assert_eq!(w.find(below, "OWN"), Some((plain, own)));
    assert_eq!(w.find_class(below, "MAKE"), Some((base, base_make)));

    w.tables.make_mixin(plain);
    assert!(w.tables.is_mixin(plain));
    assert_eq!(w.tables.base_class(plain), base);
}

#[test]
fn a_mixin_class_keeps_the_base_class_of_what_it_was_made_from() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let first = w.mixin(base);
    let second = w.mixin(first);
    assert_eq!(w.tables.base_class(second), base);
    assert_eq!(w.tables.base_class(base), base);
    // Another class can be the first superclass by the time it becomes one.
    let of_object = w.mixin(w.object);
    let late = w.sub(base);
    w.tables.inherit(late, of_object, Some(base)).unwrap();
    assert_eq!(w.tables.superclasses(late), [of_object, base]);
    w.tables.make_mixin(late);
    assert_eq!(w.tables.base_class(late), base);
}

#[test]
fn a_class_below_a_metaclass_has_it_as_metaclass() {
    let mut w = World::new();
    let m = w.sub(w.class);
    let n = w.sub(w.class);
    let t = w.make(m, ClassKind::Regular, n);
    assert_eq!((w.tables.metaclass(t), w.tables.class_of(t)), (m, n));
    assert!(w.tables.is_metaclass(t));
    let u = w.sub(m);
    let class_of_u = (w.tables.metaclass(u), w.tables.class_of(u));
    assert_eq!(class_of_u, (m, w.class));
    let k = w.make(w.object, ClassKind::Regular, t);
    assert_eq!((w.tables.metaclass(k), w.tables.class_of(k)), (t, t));
    assert!(!w.tables.is_metaclass(k));
}

#[test]
fn inherit_and_uninherit_refuse_what_the_rules_name() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let k = w.sub(base);
    let other = w.sub(w.object);
    let m = w.mixin(base);
    let m2 = w.mixin(base);
    let below = w.mixin(k);
    let class_mixin = w.mixin(w.class);
    let epoch = w.tables.epoch();
    let stamp = w.tables.ancestry_stamp();
    let t = &mut w.tables;
    use InheritRefusal::*;
    assert_eq!(t.inherit(k, base, NONE), Err(NotAMixin));
    assert_eq!(t.inherit(k, k, NONE), Err(NotAMixin));
    assert_eq!(t.inherit(k, below, NONE), Err(Recursive));
    assert_eq!(t.inherit(below, below, NONE), Err(Recursive));
    assert_eq!(t.inherit(other, m, NONE), Err(BaseClass(base)));
    assert_eq!(t.inherit(k, class_mixin, NONE), Err(BaseClass(w.class)));
    assert_eq!(t.inherit(k, m, Some(m2)), Err(NotInherited(m2)));
    assert_eq!(t.inherit(k, below, Some(m2)), Err(Recursive));
    assert_eq!(t.uninherit(k, base), Err(NotAMixin));
    assert_eq!(t.uninherit(k, m), Err(NotInherited(m)));
    assert_eq!((t.epoch(), t.ancestry_stamp()), (epoch, stamp));

    t.inherit(k, m, Some(base)).unwrap();
    assert_eq!(t.inherit(k, m, NONE), Err(Recursive));
    assert_eq!(t.uninherit(k, m), Err(NotInherited(m)), "it is the first");
    t.inherit(k, m2, NONE).unwrap();
    assert_eq!(t.superclasses(k), [m, base, m2]);
    assert_eq!(t.subclasses(m2), [k]);
    assert_eq!(w.order(k), [k, m, m2, base, w.object]);
    w.tables.uninherit(k, m2).unwrap();
    assert_eq!(w.tables.superclasses(k), [m, base]);
    assert!(w.tables.subclasses(m2).is_empty());
    assert_eq!(w.order(k), [k, m, base, w.object]);

    // A plain class doesn't stand in its own class-side order.
    let plain = w.plain(w.class);
    let of_plain = w.mixin(plain);
    let refusal = w.tables.inherit(plain, of_plain, NONE);
    assert_eq!(refusal, Err(BaseClass(plain)));
}

#[test]
fn a_hidden_name_ends_the_search_but_not_one_from_a_class() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let sub = w.sub(base);
    let m = w.method(base, "M");
    let n = w.method(base, "N");
    w.tables
        .define(sub, &[("m", OwnEntry::Hidden), ("n", OwnEntry::Withdrawn)]);
    let view = w.tables.instance_view(sub);
    assert_eq!(w.tables.find(view, "M"), None);
    assert_eq!(w.tables.find(view, "N"), None);
    assert_eq!(w.tables.find_from(view, "M", sub), Some((base, m)));
    assert_eq!(w.tables.find_from(view, "N", base), Some((base, n)));
    assert_eq!(w.tables.find_from(view, "M", w.object), None);
    assert_eq!(w.tables.find_from(view, "M", w.class), None);
    assert_eq!(w.tables.own_entry(sub, "M"), Some(OwnEntry::Hidden));
    assert_eq!(w.tables.own_entry(sub, "n"), Some(OwnEntry::Withdrawn));
    assert_eq!(w.tables.own_entry(sub, "O"), None);
    assert!(w.tables.own_method_names(sub).is_empty());
    assert!(!w.tables.method_names(view).contains("M"));
    assert_eq!(
        w.tables
            .methods_of(view)
            .iter()
            .filter(|(name, _, _)| name == b"M")
            .count(),
        1,
        "the list has what the search doesn't find"
    );
    assert!(w.tables.delete(sub, "m"));
    assert!(!w.tables.delete(sub, "m"));
    assert_eq!(w.tables.find(view, "M"), Some((base, m)));
}

#[test]
fn a_class_method_can_be_hidden() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let make = w.class_method(base, "MAKE");
    let sub = w.sub(base);
    let below = w.sub(sub);
    w.tables.hide_class_method(sub, "make");
    assert_eq!(w.find_class(base, "MAKE"), Some((base, make)));
    assert_eq!(w.find_class(sub, "MAKE"), None);
    assert_eq!(w.find_class(below, "MAKE"), None);
    let view = w.tables.class_view(below);
    assert_eq!(w.tables.find_from(view, "MAKE", sub), Some((base, make)));
    assert!(w.tables.own_class_method_names(sub).is_empty());
}

#[test]
fn a_name_is_bytes_in_upper_case() {
    let mut w = World::new();
    let k = w.sub(w.object);
    let method = w.mint_method();
    let entry = OwnEntry::Method(method);
    w.tables.define(k, &[(&b"a\xe4\xff"[..], entry)]);
    let view = w.tables.instance_view(k);
    assert_eq!(w.tables.find(view, b"A\xe4\xff"), Some((k, method)));
    assert_eq!(w.tables.find(view, b"A\xc4\xff"), None);
    assert!(
        w.tables
            .methods_of(view)
            .contains(&(b"A\xe4\xff".to_vec(), k, method))
    );
    assert!(w.tables.own_method_names(k).contains("A\u{fffd}\u{fffd}"));
}

#[test]
fn methods_in_front_belong_to_no_class() {
    let mut w = World::new();
    let k = w.sub(w.object);
    let k_m = w.method(k, "M");
    w.method(k, "N");
    let made = w.sub(k);
    let (added, below) = (w.mint_method(), w.sub(made));
    let epoch = w.tables.epoch();
    w.tables
        .put_in_front(made, &[("m", Some(added)), ("n", None)]);
    assert_ne!(w.tables.epoch(), epoch);
    let view = w.tables.instance_view(made);
    assert_eq!(w.tables.find(view, "M"), Some((ObjRef::NIL, added)));
    assert_eq!(w.tables.find(view, "N"), None);
    assert_eq!(w.tables.find_from(view, "M", made), Some((k, k_m)));
    assert_eq!(w.tables.order(view), [made, k, w.object]);
    assert_eq!(w.find(below, "M"), Some((ObjRef::NIL, added)));
    assert_eq!(w.tables.own_entry(made, "M"), None);
    assert_eq!(w.tables.weight(made).0, 2);
}

#[test]
fn a_reduced_view_hides_its_names() {
    let mut w = World::new();
    let object = w.object;
    let view = w.tables.view_without(object, &["COPY"]);
    assert_eq!(w.tables.find(view, "COPY"), None);
    assert!(w.find(object, "COPY").is_some());
    let other = w.method(object, "OTHER");
    assert_eq!(w.tables.find(view, "OTHER"), Some((object, other)));
    assert_eq!(w.tables.order(view), [object]);
    assert!(!w.tables.method_names(view).contains("COPY"));
    assert_ne!(view, w.tables.instance_view(object));
}

#[test]
fn only_the_marked_view_is_direct() {
    let mut w = World::new();
    let k = w.sub(w.object);
    let below = w.sub(k);
    w.tables.mark_direct(k);
    let reduced = w.tables.view_without(k, &[]);
    assert!(w.tables.is_direct(w.tables.instance_view(k)));
    for view in [
        w.tables.class_view(k),
        w.tables.instance_view(below),
        reduced,
    ] {
        assert!(!w.tables.is_direct(view));
    }
}

#[test]
fn the_epoch_follows_what_a_search_finds() {
    let mut w = World::new();
    let k = w.sub(w.object);
    let (m, n) = (w.mint_method(), w.mint_method());
    let mut last = w.tables.epoch();
    let mut changed = |tables: &ClassRegistry| {
        let now = tables.epoch();
        std::mem::replace(&mut last, now) != now
    };
    let method = OwnEntry::Method;
    w.tables.define(k, &[("M", method(m))]);
    assert!(changed(&w.tables));
    w.tables.define(k, &[("M", method(m))]);
    assert!(!changed(&w.tables), "the same entry again");
    w.tables.define::<&str>(k, &[]);
    assert!(!changed(&w.tables), "no entry");
    w.tables.delete(k, "NOSUCH");
    assert!(!changed(&w.tables), "nothing to delete");
    w.tables.exchange(k, "M", m, n);
    assert!(changed(&w.tables));
    assert_eq!(w.find(k, "M"), Some((k, n)));
    w.tables.exchange(k, "M", m, n);
    assert!(!changed(&w.tables), "the entry isn't the old one");
    w.tables.delete(k, "M");
    assert!(changed(&w.tables));
    w.tables.define_class_method(k, "M", m);
    assert!(changed(&w.tables));
    let stamp = w.tables.ancestry_stamp();
    w.tables.mark_abstract(k);
    w.tables.mark_library(k);
    assert_eq!(w.tables.ancestry_stamp(), stamp);
    let below = w.sub(k);
    assert!(changed(&w.tables));
    assert_ne!(w.tables.ancestry_stamp(), stamp);
    let stamp = w.tables.ancestry_stamp();
    w.tables.remove(&[below]);
    assert!(changed(&w.tables));
    assert_ne!(w.tables.ancestry_stamp(), stamp);
    assert_ne!(ClassRegistry::new().epoch(), ClassRegistry::new().epoch());
}

#[test]
fn a_removed_class_leaves_nothing_behind() {
    let mut w = World::new();
    let mix = w.mixin(w.object);
    let k = w.sub(w.object);
    w.tables.inherit(k, mix, NONE).unwrap();
    let plain = w.plain(w.class);
    w.method(k, "ONLY");
    w.class_method(k, "ONLY2");
    let entry = Some(w.mint_method());
    w.tables.put_in_front(k, &[("ONLY3", entry)]);
    w.method(k, "ONLY");
    w.tables.mark_direct(k);
    assert_eq!(w.order(k).len(), 3);
    let (names, records) = (w.tables.names.get(b"ONLY"), w.tables.records.len());
    assert!(names.is_some() && w.tables.has_dropped_methods());

    w.tables.remove(&[k, plain, ObjRef::heap(9999, 0)]);
    assert!(!w.tables.subclasses(w.object).contains(&k));
    assert!(w.tables.subclasses(mix).is_empty());
    assert!(w.tables.all().all(|r| r.followers.len() <= 3));
    for name in [&b"ONLY"[..], b"ONLY2", b"ONLY3"] {
        assert_eq!(w.tables.names.get(name), None);
    }
    assert!(!w.tables.has_dropped_methods());
    let mut references = Vec::new();
    w.tables.references(k, &mut references);
    assert!(references.is_empty());

    // The same object is another class now, in a slot that was used before.
    w.tables.add(k, Some(mix), ClassKind::Regular, w.class);
    assert_eq!(w.tables.records.len(), records);
    assert_eq!(w.order(k), [k, mix, w.object]);
    assert!(!w.tables.is_direct(w.tables.instance_view(k)));
    assert_eq!(w.find(k, "ONLY"), None);
}

#[test]
fn a_class_refers_to_the_classes_that_it_names() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let meta = w.sub(w.class);
    let mix = w.mixin(base);
    let k = w.make(mix, ClassKind::Mixin, meta);
    let plain = w.plain(meta);
    w.tables.set_class_of(plain, w.class);
    assert_eq!(w.tables.class_of(plain), w.class);
    assert_eq!(w.tables.metaclass(plain), meta);
    let references = |class| {
        let mut found = Vec::new();
        w.tables.references(class, &mut found);
        found.into_iter().collect::<HashSet<ObjRef>>()
    };
    assert_eq!(references(k), HashSet::from([mix, meta, base]));
    assert_eq!(references(plain), HashSet::from([w.object, meta, w.class]));
}

#[test]
fn an_unlisted_class_still_follows_its_superclass() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let k = w.sub(base);
    let mix = w.mixin(w.object);
    assert_eq!(w.order(k).len(), 3);
    w.tables.unlist(k);
    assert!(w.tables.subclasses(base).is_empty());
    w.tables.inherit(base, mix, NONE).unwrap();
    assert_eq!(w.order(k), [k, base, mix, w.object]);
}

#[test]
fn copied_methods_belong_to_both_classes() {
    let mut w = World::new();
    let from = w.sub(w.object);
    let to = w.sub(w.object);
    let m = w.method(from, "M");
    w.tables.define(from, &[("N", OwnEntry::Hidden)]);
    w.method(to, "M");
    w.tables.copy_methods(to, from);
    assert_eq!(w.find(to, "M"), Some((to, m)));
    assert_eq!(w.tables.own_entry(to, "N"), Some(OwnEntry::Hidden));
    assert!(w.tables.is_held_by_another(m, to));
    assert!(w.tables.is_held_by_another(m, from));
    w.tables.delete(from, "M");
    assert!(!w.tables.is_held_by_another(m, to));
    assert!(w.tables.is_held_by_another(m, from));
    w.tables.delete(from, "N");
    assert_eq!(w.tables.own_entry(to, "N"), Some(OwnEntry::Hidden));
}

#[test]
fn a_dropped_method_is_told_once_no_table_has_it() {
    let mut w = World::new();
    let a = w.sub(w.object);
    let b = w.sub(w.object);
    let library = w.sub(w.object);
    let (a_one, b_one, kept) = (w.method(a, "ONE"), w.method(b, "ONE"), w.method(a, "TWO"));
    w.method(library, "ONE");
    w.tables.mark_library(library);
    assert!(!w.tables.has_dropped_methods());
    w.tables.delete(library, "ONE");
    assert!(!w.tables.has_dropped_methods(), "the library keeps its own");
    w.tables.delete(b, "ONE");
    w.tables.define(a, &[("ONE", OwnEntry::Hidden)]);
    w.tables.delete(a, "TWO");
    w.tables.drop_later(a, a_one);
    w.tables.define(b, &[("THREE", OwnEntry::Method(kept))]);
    assert!(w.tables.has_dropped_methods());
    assert_eq!(
        w.tables.take_unnamed_methods(),
        [(a, a_one), (b, b_one)],
        "one that another table has is not told"
    );
    assert!(!w.tables.has_dropped_methods());
    assert!(w.tables.take_unnamed_methods().is_empty());
    w.tables.drop_later(a, a_one);
    assert!(w.tables.has_dropped_methods());
    w.tables.forget_dropped_methods();
    assert!(!w.tables.has_dropped_methods());
}

#[test]
fn uninit_is_owed_once() {
    let mut w = World::new();
    let late = w.sub(w.object);
    let k = w.sub(w.object);
    let below = w.sub(k);
    assert!(!w.tables.answers_uninit(below) && !w.tables.owes_uninit(below));
    w.method(k, "UNINIT");
    assert!(w.tables.answers_uninit(below) && !w.tables.answers_uninit(late));
    assert!(!w.tables.owes_uninit(below), "that is for its instances");
    w.tables.define(below, &[("UNINIT", OwnEntry::Hidden)]);
    assert!(!w.tables.answers_uninit(below));

    w.class_method(k, "UNINIT");
    let meta = w.sub(w.class);
    w.method(meta, "UNINIT");
    let by_meta = w.make(w.object, ClassKind::Regular, meta);
    // A class in a slot that was used before still comes last.
    w.tables.remove(&[late]);
    let last = w.sub(k);
    let done = w.sub(k);
    w.tables.uninit_done(done);
    assert_eq!(w.tables.take_owed_by_turn(), [k, below, by_meta, last]);
    assert!(!w.tables.owes_uninit(k));
    assert!(w.tables.take_owed_by_turn().is_empty());
}

/// Classes that get the method by one change stand in the order of the class
/// itself, then its subclasses, the last one made first, each with its own
/// behind it.
#[test]
fn a_class_gives_uninit_to_its_subclasses_after_itself() {
    let mut w = World::new();
    let ab = w.sub(w.object);
    let (k, zz) = (w.sub(ab), w.sub(ab));
    let (as_, be) = (w.sub(k), w.sub(k));
    let (bv, ch) = (w.sub(zz), w.sub(zz));
    let mx = w.mixin(w.object);
    w.class_method(mx, "UNINIT");
    w.tables.inherit(ab, mx, NONE).unwrap();
    let after = w.sub(k);
    assert_eq!(
        w.tables.take_owed_by_turn(),
        [mx, ab, zz, ch, bv, k, be, as_, after]
    );

    // One that had the method before keeps its turn, and its subclasses too.
    let mut w = World::new();
    let mx = w.mixin(w.object);
    w.class_method(mx, "UNINIT");
    let ab = w.sub(w.object);
    let (k, zz) = (w.sub(ab), w.sub(ab));
    let (as_, be) = (w.sub(k), w.sub(k));
    w.tables.inherit(k, mx, NONE).unwrap();
    w.tables.inherit(ab, mx, NONE).unwrap();
    assert_eq!(w.tables.take_owed_by_turn(), [mx, k, be, as_, ab, zz]);
}

#[test]
fn a_class_that_gets_uninit_back_keeps_its_first_turn() {
    let mut w = World::new();
    let mx = w.mixin(w.object);
    w.class_method(mx, "UNINIT");
    let (k, ab, zz) = (w.sub(w.object), w.sub(w.object), w.sub(w.object));
    let below = w.sub(zz);
    for class in [k, zz, ab] {
        w.tables.inherit(class, mx, NONE).unwrap();
    }
    w.tables.uninherit(zz, mx).unwrap();
    w.tables.uninherit(k, mx).unwrap();
    assert!(!w.tables.owes_uninit(zz) && !w.tables.owes_uninit(below));
    w.tables.inherit(zz, mx, NONE).unwrap();
    // `k` has lost it for good.
    assert_eq!(w.tables.take_owed_by_turn(), [mx, zz, below, ab]);
}

/// Every way in which a class object comes to find the method gives a turn.
#[test]
fn every_way_to_get_uninit_gives_a_turn() {
    let mut w = World::new();
    let hide = [("UNINIT", OwnEntry::Hidden)];
    let meta = w.sub(w.class);
    let (by_meta, hidden) = (
        w.make(w.object, ClassKind::Regular, meta),
        w.make(w.object, ClassKind::Regular, meta),
    );
    let (own, behind_meta) = (w.sub(w.object), w.sub(w.class));
    let by_behind = w.make(w.object, ClassKind::Regular, behind_meta);
    let placed = w.plain(w.class);
    w.tables.hide_class_method(hidden, "UNINIT");
    // A method for its instances alone gives the class no turn.
    w.method(own, "UNINIT");

    w.method(meta, "UNINIT");
    let mix = w.mixin(w.class);
    w.method(mix, "UNINIT");
    w.tables.inherit(behind_meta, mix, NONE).unwrap();
    let plain = w.plain(meta);
    w.class_method(own, "UNINIT");
    w.tables.place(placed, own, w.class);
    w.tables.uninherit(behind_meta, mix).unwrap();
    w.tables.define(behind_meta, &hide);
    w.tables.inherit(behind_meta, mix, NONE).unwrap();
    assert!(!w.tables.owes_uninit(by_behind));
    w.tables.delete(behind_meta, "UNINIT");

    // The class loses the mixin class that hides the method of the next one.
    let (hiding, giving) = (w.mixin(w.object), w.mixin(w.object));
    w.tables.hide_class_method(hiding, "UNINIT");
    let uncovered = w.sub(w.object);
    w.tables.inherit(uncovered, hiding, NONE).unwrap();
    w.tables.inherit(uncovered, giving, NONE).unwrap();
    w.class_method(giving, "UNINIT");
    assert!(!w.tables.owes_uninit(uncovered));
    w.tables.uninherit(uncovered, hiding).unwrap();
    let front_meta = w.sub(w.class);
    let by_front = w.make(w.object, ClassKind::Regular, front_meta);
    let method = w.mint_method();
    w.tables
        .put_in_front(front_meta, &[("UNINIT", Some(method))]);
    let after = w.make(w.object, ClassKind::Regular, meta);
    assert_eq!(
        w.tables.take_owed_by_turn(),
        [
            by_meta, by_behind, plain, own, placed, giving, uncovered, by_front, after
        ]
    );
}

/// The orders worked out from the words of the rules, with nothing kept.
mod by_the_rules {
    use super::*;

    fn last_places(mut classes: Vec<ObjRef>) -> Vec<ObjRef> {
        let mut at = 0;
        while at < classes.len() {
            if classes[at + 1..].contains(&classes[at]) {
                classes.remove(at);
            } else {
                at += 1;
            }
        }
        classes
    }

    pub(super) fn order(t: &ClassRegistry, class: ObjRef) -> Vec<ObjRef> {
        let behind = t.superclasses(class).iter().flat_map(|&s| order(t, s));
        last_places([class].into_iter().chain(behind).collect())
    }

    pub(super) fn class_order(t: &ClassRegistry, class: ObjRef) -> Vec<ObjRef> {
        let metaclass = t.metaclass(class);
        if t.is_plain(class) {
            return order(t, metaclass);
        }
        let behind = t
            .superclasses(class)
            .iter()
            .flat_map(|&s| class_order(t, s));
        let front = [class].into_iter().chain(order(t, metaclass));
        last_places(front.chain(behind).collect())
    }

    /// The first table that has the name, for the instances of `class`.
    pub(super) fn find(t: &ClassRegistry, class: ObjRef, name: &str) -> Option<(ObjRef, MethodId)> {
        order(t, class)
            .into_iter()
            .find_map(|c| t.own_entry(c, name).map(|entry| (c, entry)))
            .and_then(|(c, entry)| match entry {
                OwnEntry::Method(method) => Some((c, method)),
                _ => None,
            })
    }
}

/// Changes classes at random and compares every view with the rules after each
/// change, so that an order that was kept too long shows.
#[test]
fn every_view_follows_every_change() {
    let mut seed: u32 = 20261223;
    let mut random = move |below: usize| {
        seed = seed.wrapping_mul(69069).wrapping_add(12345);
        usize::try_from(seed >> 16).unwrap() % below
    };
    let names = ["P", "Q", "UNINIT"];
    let mut done = [0_usize; 15];
    for _ in 0..100 {
        let mut w = World::new();
        let mut classes = vec![w.object, w.class];
        for step in 0..60 {
            let x = classes[random(classes.len())];
            let y = classes[random(classes.len())];
            let z = classes[random(classes.len())];
            let name = names[random(3)];
            let what = if step < 6 { 0 } else { random(15) };
            let changed = match what {
                0 | 1 => {
                    let kind = [ClassKind::Mixin, ClassKind::Regular][random(3) / 2];
                    let metaclass = if w.tables.is_metaclass(z) {
                        z
                    } else {
                        w.tables.metaclass(x)
                    };
                    classes.push(w.make(x, kind, metaclass));
                    true
                }
                2 if w.tables.is_metaclass(x) => {
                    classes.push(w.plain(x));
                    true
                }
                3 => {
                    let is_plain = |class: &&ObjRef| w.tables.is_plain(**class);
                    match classes.iter().rfind(is_plain) {
                        Some(&plain)
                            if !w.tables.is_metaclass(y)
                                && !by_the_rules::order(&w.tables, y).contains(&plain) =>
                        {
                            let metaclass = w.tables.metaclass(y);
                            w.tables.place(plain, y, metaclass);
                            true
                        }
                        _ => false,
                    }
                }
                4..=7 if classes.len() > 2 && x != w.object => {
                    let before = (random(2) == 0).then_some(z);
                    w.tables.inherit(x, y, before).is_ok()
                }
                8 => match w.tables.superclasses(x).last() {
                    Some(&last) => w.tables.uninherit(x, last).is_ok(),
                    None => false,
                },
                9 | 10 => {
                    w.method(x, name);
                    true
                }
                11 => {
                    w.tables.define(x, &[(name, OwnEntry::Hidden)]);
                    true
                }
                12 if w.tables.own_entry(x, name).is_some() => {
                    w.tables.delete(x, name);
                    true
                }
                13 => {
                    w.class_method(x, name);
                    true
                }
                14 => {
                    w.tables.hide_class_method(x, name);
                    true
                }
                _ => false,
            };
            if changed {
                done[what] += 1;
            }
            // Leave some orders unasked, so that the next change meets both.
            for &class in classes.iter().filter(|_| random(3) > 0) {
                assert_eq!(w.order(class), by_the_rules::order(&w.tables, class));
                assert_eq!(
                    w.class_order(class),
                    by_the_rules::class_order(&w.tables, class)
                );
                for name in names {
                    assert_eq!(
                        w.find(class, name),
                        by_the_rules::find(&w.tables, class, name)
                    );
                }
                assert!(
                    !w.tables.owes_uninit(class) || w.tables.get(class).uninit_turn.is_some(),
                    "a class that finds UNINIT has its turn since then"
                );
            }
        }
    }
    assert!(
        done.iter().all(|&n| n > 10),
        "every kind of change happens: {done:?}"
    );
}

#[test]
fn a_class_has_the_kind_of_what_it_was_made_from() {
    let mut w = World::new();
    let own = w.sub(w.object);
    let before = w.sub(own);
    w.tables.mark_own_kind(own);
    let mixin = w.mixin(own);
    let below = w.sub(mixin);
    assert!(w.tables.has_own_kind(below));
    assert!(!w.tables.has_own_kind(before));
    // A mixin class adds methods and does not change the kind.
    let of_object = w.mixin(w.object);
    w.tables.inherit(below, of_object, NONE).unwrap();
    assert!(w.tables.has_own_kind(below));
    assert!(!w.tables.has_own_kind(of_object));
}

#[test]
fn a_copy_detaches_only_the_class_whose_methods_change() {
    let World {
        tables,
        object,
        class,
        ..
    } = World::new();
    let mut copy = tables.clone();
    let shares = |other: &ClassRegistry, id| {
        let original = tables.get(id).tables(Stands::Both);
        let cloned = other.get(id).tables(Stands::Both);
        original
            .zip(cloned)
            .all(|((_, a), (_, b))| std::ptr::eq(a, b))
    };
    assert!(shares(&copy, object));
    assert!(shares(&copy, class));

    let Some(OwnEntry::Method(old)) = tables.own_entry(object, "COPY") else {
        panic!("Object owns COPY");
    };
    let replacement = MethodId(99);
    copy.exchange(object, "COPY", old, replacement);
    assert!(!shares(&copy, object));
    assert!(shares(&copy, class));
    assert_eq!(
        tables.own_entry(object, "COPY"),
        Some(OwnEntry::Method(old))
    );
    assert_eq!(
        copy.own_entry(object, "COPY"),
        Some(OwnEntry::Method(replacement))
    );

    assert!(copy.delete(object, "COPY"));
    copy.hide_class_method(class, "NEW");
    assert_eq!(copy.own_entry(object, "COPY"), None);
    assert!(tables.find(tables.class_view(class), b"NEW").is_some());
    assert!(copy.find(copy.class_view(class), b"NEW").is_none());
    assert!(tables.own_entry(object, "COPY").is_some());
}

#[test]
fn a_copy_keeps_search_places_until_its_own_ancestry_changes() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let leaf = w.sub(base);
    let mixin = w.mixin(w.object);
    let view = w.tables.instance_view(leaf);
    let class_view = w.tables.class_view(leaf);
    assert_eq!(w.tables.order(view), [leaf, base, w.object]);
    let original = w.tables.order(class_view);
    let mut copy = w.tables.clone();
    for handle in [view, class_view] {
        let places = &w.tables.order_of(handle).places;
        assert!(std::ptr::eq(&places[..], &copy.order_of(handle).places[..]));
        assert_eq!(copy.order(handle), w.tables.order(handle));
        assert!(!std::ptr::eq(copy.order(handle), w.tables.order(handle)));
    }
    copy.inherit(base, mixin, NONE).unwrap();
    assert_eq!(copy.order(view), [leaf, base, mixin, w.object]);
    assert!(copy.order(class_view).contains(&mixin));
    assert_eq!(w.tables.order(view), [leaf, base, w.object]);
    assert_eq!(w.tables.order(class_view), original);
    copy.uninherit(base, mixin).unwrap();
    assert_eq!(copy.order(class_view), original);
}

#[test]
fn a_copy_keeps_short_superclass_lists_in_the_class_record() {
    let mut w = World::new();
    let base = w.sub(w.object);
    let class = w.sub(base);
    let first = w.mixin(base);
    let second = w.mixin(base);
    w.tables.inherit(class, first, NONE).unwrap();

    let mut copy = w.tables.clone();
    assert!(!copy.get(base).superclasses.spilled());
    assert!(!copy.get(class).superclasses.spilled());

    copy.inherit(class, second, Some(first)).unwrap();
    assert_eq!(copy.superclasses(class), [base, second, first]);
    copy.uninherit(class, first).unwrap();
    assert_eq!(copy.superclasses(class), [base, second]);
    assert_eq!(w.tables.superclasses(class), [base, first]);
}

//! The names that directives declare.

use rustc_hash::{FxHashMap, FxHashSet};

/// The names that the directives so far declared, to compare a later one with them. All
/// are kept in upper case, because their case doesn't count (dir.index.names).
///
/// Every `add_` method answers whether the name is new.
pub(super) struct Names {
    /// Whether names are kept. Otherwise every name is new, and every one is found.
    is_checked: bool,
    classes: FxHashSet<Box<[u8]>>,
    routines: FxHashSet<Box<[u8]>>,
    resources: FxHashSet<Box<[u8]>>,
    /// The methods of the class that was declared last, or of no class before the first.
    methods: Methods,
    /// Its class methods.
    class_methods: Methods,
}

type Methods = FxHashMap<Box<[u8]>, Member>;

/// What declared a method.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Member {
    Method,
    /// `::ATTRIBUTE`, or `::METHOD` with ATTRIBUTE.
    Attribute,
    Constant,
}

impl Names {
    /// No names yet.
    pub(super) fn checked() -> Self {
        Names {
            is_checked: true,
            classes: FxHashSet::default(),
            routines: FxHashSet::default(),
            resources: FxHashSet::default(),
            methods: Methods::default(),
            class_methods: Methods::default(),
        }
    }

    /// A table that keeps no name.
    pub(super) fn unchecked() -> Self {
        Names {
            is_checked: false,
            ..Names::checked()
        }
    }

    /// Adds a class, whose methods are those that are added from here on.
    pub(super) fn add_class(&mut self, name: &[u8]) -> bool {
        // New tables, because clearing one takes as long as it once was large.
        self.methods = Methods::default();
        self.class_methods = Methods::default();
        !self.is_checked || self.classes.insert(upper(name))
    }

    pub(super) fn add_routine(&mut self, name: &[u8]) -> bool {
        !self.is_checked || self.routines.insert(upper(name))
    }

    pub(super) fn add_resource(&mut self, name: &[u8]) -> bool {
        !self.is_checked || self.resources.insert(upper(name))
    }

    /// Adds the method `name`, or a class method with `is_class`, that `member` declares.
    pub(super) fn add_method(&mut self, name: &[u8], is_class: bool, member: Member) -> bool {
        self.add_method_as(upper(name), is_class, member)
    }

    /// Adds the method that assigns to the attribute `name`, which is named `name=`.
    pub(super) fn add_setter(&mut self, name: &[u8], is_class: bool) -> bool {
        self.add_method_as(setter(name), is_class, Member::Attribute)
    }

    /// Adds a constant, which is a method and, with `has_class`, a class method too
    /// (dir.constant.create).
    pub(super) fn add_constant(&mut self, name: &[u8], has_class: bool) -> bool {
        self.add_method(name, false, Member::Constant)
            && (!has_class || self.add_method(name, true, Member::Constant))
    }

    fn add_method_as(&mut self, name: Box<[u8]>, is_class: bool, member: Member) -> bool {
        let methods = match is_class {
            true => &mut self.class_methods,
            false => &mut self.methods,
        };
        !self.is_checked || methods.insert(name, member).is_none()
    }

    // What `::ANNOTATE` finds, by a name in upper case (dir.annotate.kind).

    pub(super) fn has_class(&self, name: &[u8]) -> bool {
        !self.is_checked || self.classes.contains(name)
    }

    pub(super) fn has_routine(&self, name: &[u8]) -> bool {
        !self.is_checked || self.routines.contains(name)
    }

    /// Whether there is a method or a class method `name`, whatever declared it.
    pub(super) fn has_method(&self, name: &[u8]) -> bool {
        !self.is_checked || self.members(name).next().is_some()
    }

    pub(super) fn has_constant(&self, name: &[u8]) -> bool {
        !self.is_checked || self.is_declared_by(name, Member::Constant)
    }

    /// Whether there is an attribute `name`. One of its methods is enough, so an attribute
    /// with SET alone is found by its name, and each method is found by the name that it has.
    pub(super) fn has_attribute(&self, name: &[u8]) -> bool {
        let is_attribute = |name: &[u8]| self.is_declared_by(name, Member::Attribute);
        !self.is_checked || is_attribute(name) || is_attribute(&setter(name))
    }

    fn is_declared_by(&self, name: &[u8], member: Member) -> bool {
        self.members(name).any(|&found| found == member)
    }

    fn members(&self, name: &[u8]) -> impl Iterator<Item = &Member> {
        let methods = [&self.methods, &self.class_methods];
        methods
            .into_iter()
            .filter_map(move |methods| methods.get(name))
    }
}

fn upper(name: &[u8]) -> Box<[u8]> {
    name.to_ascii_uppercase().into()
}

/// The name of the method that assigns to the attribute `name`.
fn setter(name: &[u8]) -> Box<[u8]> {
    let mut setter = Vec::with_capacity(name.len() + 1);
    setter.extend(name.iter().map(u8::to_ascii_uppercase));
    setter.push(b'=');
    setter.into()
}

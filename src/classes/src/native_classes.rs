//! The classes that are there before any Rexx code runs.

#[cfg(test)]
mod reading;
#[cfg(test)]
mod tests;

use crate::registry::ClassRegistry;
use crate::tables::{ClassKind, OwnEntry};
use correxxt_core::{MethodId, ObjRef};

/// The built-in classes. A method is its place in the list of all of them,
/// and classes that have a method in common have the same one.
struct Table {
    /// How many methods there are.
    methods: usize,
    private: &'static [usize],
    protected: &'static [usize],
    unguarded: &'static [usize],
    /// In the order in which they are entered, `Object` first.
    classes: &'static [Class],
}

struct Class {
    id: &'static str,
    /// Whether a program finds the class as `.NAME`.
    in_environment: bool,
    /// The names with their methods, `None` for a name that is hidden.
    instance_methods: &'static [(&'static str, Option<usize>)],
    class_methods: &'static [(&'static str, usize)],
}

/// `data/builtin-classes.tsv`, as the build script writes it.
static TABLE: Table = include!(concat!(env!("OUT_DIR"), "/builtin_classes.rs"));

/// The classes of the table with their methods, each class with an identity from `mint`.
pub fn native_classes(mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
    make(&TABLE, mint)
}

fn make(table: &Table, mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
    let mut registry = ClassRegistry::new();
    let ids: Vec<ObjRef> = table.classes.iter().map(|_| mint()).collect();
    enter_classes(&mut registry, table.classes, &ids);

    let methods = make_methods(&mut registry, table);
    let metaclass = registry.metaclass(ids[0]);
    for (class, &id) in table.classes.iter().zip(&ids) {
        let entry = |method: Option<usize>| match method {
            Some(method) => OwnEntry::Method(methods[method]),
            // `class.methods.hidden`
            None => OwnEntry::Hidden,
        };
        let entries = class.instance_methods.iter();
        let entries: Vec<_> = entries.map(|&(name, own)| (name, entry(own))).collect();
        for &(_, method) in &entries {
            if let OwnEntry::Method(method) = method {
                registry.set_native_receiver(method, id);
            }
        }
        registry.define(id, &entries);
        for &(name, method) in class.class_methods {
            registry.set_native_receiver(methods[method], metaclass);
            registry.define_class_method(id, name, methods[method]);
        }
    }
    registry
}

/// Enters the classes, which have no methods yet. `Class` is the metaclass of
/// each, and `Object` the superclass of each but itself.
fn enter_classes(registry: &mut ClassRegistry, classes: &[Class], ids: &[ObjRef]) {
    let id_of = |id| {
        let at = classes.iter().position(|class| class.id == id);
        ids[at.unwrap_or_else(|| panic!("the table has no class {id}"))]
    };
    let (object, metaclass) = (id_of("Object"), id_of("Class"));
    for (class, &id) in classes.iter().zip(ids) {
        let define = match class.in_environment {
            true => ClassRegistry::define_class,
            false => ClassRegistry::define_system_class,
        };
        let superclass = (id != object).then_some(object);
        let kind = ClassKind::Regular;
        define(registry, id, class.id, superclass, kind, metaclass);
        // `class.methods.library`
        registry.mark_library(id);
        // `class.object.new.own-kind`
        if id != object {
            registry.mark_own_kind(id);
        }
    }
    registry.mark_metaclass(metaclass);
}

/// The methods of `table` in its order, with what is special about them recorded.
fn make_methods(registry: &mut ClassRegistry, table: &Table) -> Vec<MethodId> {
    let methods: Vec<MethodId> = (0..table.methods)
        .map(|_| registry.mint_method_id())
        .collect();
    for &method in table.private {
        registry.mark_private_native(methods[method]);
    }
    for &method in table.protected {
        registry.mark_protected_native(methods[method]);
    }
    for &method in table.unguarded {
        registry.mark_unguarded_native(methods[method]);
    }
    methods
}

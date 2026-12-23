//! The built-in classes with the methods written in Rust, from the table
//! `data/classes.tsv`. The classes of the library written in Rexx come later.

use crate::registry::ClassRegistry;
use crate::tables::{ClassKind, OwnEntry};
use correxxt_core::ObjRef;

include!(concat!(env!("OUT_DIR"), "/setup_classes.rs"));

/// A class of the table that isn't made.
pub struct Deferral {
    /// Its name in the table.
    pub setup_class: &'static str,
    pub reason: &'static str,
}

const DEFERRALS: &[Deferral] = &[
    Deferral {
        setup_class: "Integer",
        reason: "a whole number is an instance of String, not of a class of its own",
    },
    Deferral {
        setup_class: "NumberString",
        reason: "a number is an instance of String, not of a class of its own",
    },
];

/// The names of all classes of the table.
pub fn setup_class_names() -> &'static [&'static str] {
    SETUP_CLASSES
}

/// The classes of the table that [`native_classes`] doesn't make.
pub fn deferred_classes() -> &'static [Deferral] {
    DEFERRALS
}

fn definition_for(block_name: &str) -> &'static ClassDefinition {
    CLASS_DEFINITIONS
        .iter()
        .find(|d| d.name == block_name)
        .unwrap_or_else(|| panic!("no CLASS_DEFINITIONS block named {block_name:?}"))
}

/// Rows of `.Class` that are not built: no program can send them, and nothing here needs them.
const NOT_BUILT: &[&str] = &["DefineClassMethod", "InheritInstanceMethods"];

/// Gives `class` the methods of its rows in `data/classes.tsv`, in their
/// order: a later row replaces what an earlier one gave the same name.
fn fill(registry: &mut ClassRegistry, class: ObjRef, def: &ClassDefinition) {
    // The instance methods of a run of rows go in together.
    let mut run: Vec<(&[u8], OwnEntry)> = Vec::new();
    for op in def.ops {
        match *op {
            Op::AddClassMethod(name) => {
                registry.add_class_method(class, name);
            }
            Op::AddProtectedClassMethod(name) => {
                let method = registry.add_class_method(class, name);
                registry.mark_protected_native(method);
            }
            Op::AddInstanceMethod(name)
            | Op::AddUnguardedInstanceMethod(name)
            | Op::AddProtectedInstanceMethod(name)
            | Op::AddPrivateInstanceMethod(name) => {
                if def.name == "Class" && NOT_BUILT.contains(&name) {
                    continue;
                }
                let method = registry.mint_method_id();
                run.push((name.as_bytes(), OwnEntry::Method(method)));
                match op {
                    Op::AddProtectedInstanceMethod(_) => registry.mark_protected_native(method),
                    Op::AddUnguardedInstanceMethod(_) => registry.mark_unguarded_native(method),
                    Op::AddPrivateInstanceMethod(_) => registry.mark_private_native(method),
                    _ => {}
                }
            }
            Op::HideInstanceMethod(name) => run.push((name.as_bytes(), OwnEntry::Hidden)),
            Op::InheritInstanceMethods(source) => {
                registry.define(class, &std::mem::take(&mut run));
                let source = registry
                    .lookup(source)
                    .unwrap_or_else(|| panic!("the rows of {source} come first"));
                registry.copy_methods(class, source);
            }
            Op::RemoveInstanceMethod(name) => {
                registry.define(class, &std::mem::take(&mut run));
                registry.delete(class, name.as_bytes());
            }
        }
    }
    registry.define(class, &run);
}

/// The built-in classes with the methods written in Rust, each with an identity from `mint`: every
/// class of the table but the [`deferred_classes`].
pub fn native_classes(mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
    let mut registry = ClassRegistry::new();
    // `Object` and `Class` need each other: `Class` is the metaclass of both.
    let class = mint();
    let object = registry.define_class(mint(), "Object", None, ClassKind::Regular, class);
    registry.define_class(class, "Class", Some(object), ClassKind::Regular, class);
    registry.mark_metaclass(class);
    fill(&mut registry, object, definition_for("Object"));
    fill(&mut registry, class, definition_for("Class"));
    registry.mark_library(object);
    registry.mark_library(class);
    // The blocks stand in an order in which a class that others copy from comes first.
    for def in CLASS_DEFINITIONS {
        if ["Object", "Class"].contains(&def.name)
            || DEFERRALS.iter().any(|d| d.setup_class == def.name)
        {
            continue;
        }
        let define = if def.system_only {
            ClassRegistry::define_system_class
        } else {
            ClassRegistry::define_class
        };
        let id = mint();
        define(
            &mut registry,
            id,
            def.name,
            Some(object),
            ClassKind::Regular,
            class,
        );
        fill(&mut registry, id, def);
        registry.mark_library(id);
    }
    registry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The deferral table as a test over the derived list: every `SETUP_CLASSES` entry
    /// names a `CLASS_DEFINITIONS` block exactly once, every block is created, and
    /// every created class is *either* built by [`native_classes`] *or* named in
    /// [`DEFERRALS`] -- never both, never neither. A change to the bootstrap that adds,
    /// renames, or removes a class fails this test rather than silently landing outside
    /// both sets.
    #[test]
    fn every_created_class_has_a_block_and_is_either_built_or_deferred() {
        for &name in SETUP_CLASSES {
            let blocks = CLASS_DEFINITIONS.iter().filter(|d| d.name == name).count();
            assert_eq!(
                blocks, 1,
                "{name:?} must name exactly one CLASS_DEFINITIONS block, found {blocks}"
            );
            let creations = SETUP_CLASSES.iter().filter(|&&other| other == name).count();
            assert_eq!(creations, 1, "{name:?} is created {creations} times");

            let deferral_count = DEFERRALS.iter().filter(|d| d.setup_class == name).count();
            assert!(
                deferral_count <= 1,
                "{name:?} appears in DEFERRALS {deferral_count} times, want at most 1"
            );
        }
        // Every block is created, so no block is silently skipped by `build`.
        for def in CLASS_DEFINITIONS {
            assert!(
                SETUP_CLASSES.contains(&def.name),
                "CLASS_DEFINITIONS block {:?} is not in the creation list",
                def.name
            );
        }
        // Every DEFERRALS entry names a created class.
        for d in DEFERRALS {
            assert!(
                SETUP_CLASSES.contains(&d.setup_class),
                "deferral {:?} names a class the creation list does not have",
                d.setup_class
            );
            assert!(
                !d.reason.is_empty(),
                "{:?}'s deferral reason is empty",
                d.setup_class
            );
        }
        assert_eq!(
            CLASS_DEFINITIONS.len(),
            SETUP_CLASSES.len(),
            "the creation list and the blocks are one entry each"
        );
    }

    /// `native_classes()` actually builds exactly the created classes this
    /// module claims to build, **in the directory its closing form puts each
    /// in** -- not the deferred ones, and nothing extra.
    #[test]
    fn every_created_class_is_registered_in_the_directory_its_closing_form_names() {
        let mut next: u32 = 1;
        let registry = native_classes(&mut || {
            next += 1;
            ObjRef::heap(next, 0)
        });
        for &block_name in SETUP_CLASSES {
            let upper = block_name.to_ascii_uppercase();
            let environment = registry.lookup(&upper).is_some();
            let system = registry.system_lookup(&upper).is_some();
            let want = if DEFERRALS.iter().any(|d| d.setup_class == block_name) {
                (false, false)
            } else if definition_for(block_name).system_only {
                (false, true)
            } else {
                (true, false)
            };
            assert_eq!(
                (environment, system),
                want,
                "{block_name:?} is in the wrong directory: \
                 (environment, system) reads {:?}",
                (environment, system)
            );
        }
    }

    /// The three-state test above is only as good as `system_only` telling
    /// blocks apart, so this is the discriminator's own witness: a class
    /// closed by the special closing form and one closed by the ordinary
    /// form, read off the derived table.
    #[test]
    fn system_only_separates_the_two_closing_forms() {
        assert!(
            definition_for("RexxInfo").system_only,
            "the RexxInfo block is closed by the special closing form"
        );
        assert!(
            !definition_for("StackFrame").system_only,
            "the StackFrame block is closed by the ordinary closing form"
        );
    }
}

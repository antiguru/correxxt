//! Bootstraps the native class set built in the native bootstrap, before the
//! Rexx-written core class library ever runs.

use crate::class_graph::ClassKind;
use crate::registry::ClassRegistry;
use correxxt_core::{MethodId, ObjRef};

include!(concat!(env!("OUT_DIR"), "/setup_classes.rs"));

/// One checklist entry this module declines to build natively.
pub struct Deferral {
    /// The deferred class's block name, as in `SETUP_CLASSES`.
    pub setup_class: &'static str,
    /// What would have to exist for this task to build it instead.
    pub reason: &'static str,
}

/// The deferral table -- see the module doc comment for each reason in full.
const DEFERRALS: &[Deferral] = &[
    Deferral {
        setup_class: "Integer",
        reason: "the bootstrap creates the Integer class under the id string \"String\": an \
                 Integer value's ~class answers \"String\", not \"Integer\" (measured, \
                 12345~class~id). Needs a per-value class-identity override this registry \
                 does not build.",
    },
    Deferral {
        setup_class: "NumberString",
        reason: "the bootstrap creates the NumberString class under the id string \"String\", \
                 the same masquerade (measured, (1.5)~class~id answers \"String\"). Same \
                 missing mechanism as Integer.",
    },
];

/// The creation list, unfiltered -- `SETUP_CLASSES`, derived by `build.rs` from `data/classes.tsv`.
pub fn setup_class_names() -> &'static [&'static str] {
    SETUP_CLASSES
}

/// The deferral table.
pub fn deferred_classes() -> &'static [Deferral] {
    DEFERRALS
}

fn definition_for(block_name: &str) -> &'static ClassDefinition {
    CLASS_DEFINITIONS
        .iter()
        .find(|d| d.name == block_name)
        .unwrap_or_else(|| panic!("no CLASS_DEFINITIONS block named {block_name:?}"))
}

/// The removal of the setup-only methods: `.Class` specifically, applied at
/// image-save time to delete exactly the names below from `.Class`'s own
/// instance methods.
const REMOVED_BY_IMAGE_SAVE: &[&str] = &["DefineClassMethod", "InheritInstanceMethods"];

/// The names [`remove_setup_methods`] deletes, in the spelling a dictionary is keyed
/// by. They are written mixed-case and every lookup upcases, so a caller registering an
/// implementation for one needs this spelling and not `REMOVED_BY_IMAGE_SAVE`'s.
pub fn setup_method_names() -> Vec<String> {
    REMOVED_BY_IMAGE_SAVE
        .iter()
        .map(|name| name.to_ascii_uppercase())
        .collect()
}

fn replay(
    registry: &mut ClassRegistry,
    class: correxxt_core::ObjRef,
    def: &ClassDefinition,
    keep_setup_methods: bool,
) {
    // A run of instance-method rows is defined in turn by one call, which
    // builds the behaviour once for the run; a class-method row in the middle
    // writes only the class side and does not end it.
    let mut pending: Vec<(String, MethodId)> = Vec::new();
    for op in def.ops {
        match op {
            Op::AddClassMethod(name) => {
                registry.add_class_method(class, name);
            }
            Op::AddInstanceMethod(name)
            | Op::AddUnguardedInstanceMethod(name)
            | Op::AddProtectedInstanceMethod(name) => {
                if !keep_setup_methods
                    && def.name == "Class"
                    && REMOVED_BY_IMAGE_SAVE.contains(name)
                {
                    continue;
                }
                let method = registry.mint_method_id();
                pending.push(((*name).to_owned(), method));
                match op {
                    Op::AddProtectedInstanceMethod(_) => registry.mark_protected_native(method),
                    Op::AddUnguardedInstanceMethod(_) => registry.mark_unguarded_native(method),
                    _ => {}
                }
            }
            Op::AddProtectedClassMethod(name) => {
                let method = registry.add_class_method(class, name);
                registry.mark_protected_native(method);
            }
            Op::AddPrivateInstanceMethod(name) => {
                let method = registry.mint_method_id();
                pending.push(((*name).to_owned(), method));
                registry.mark_private_native(method);
            }
            Op::InheritInstanceMethods(source) => {
                registry.define_instance_methods_in_turn(class, &std::mem::take(&mut pending));
                let source_id = registry.lookup(source).unwrap_or_else(|| {
                    panic!("InheritInstanceMethods({source}) before {source} was built")
                });
                registry.donate_instance_methods(class, source_id);
            }
            Op::RemoveInstanceMethod(name) => {
                registry.define_instance_methods_in_turn(class, &std::mem::take(&mut pending));
                registry.delete_instance_method(class, name);
            }
            Op::HideInstanceMethod(name) => {
                registry.define_instance_methods_in_turn(class, &std::mem::take(&mut pending));
                registry.hide_instance_method(class, name);
            }
        }
    }
    registry.define_instance_methods_in_turn(class, &pending);
}

/// Build the native class registry: every created class not in
/// [`deferred_classes`], wired as the bootstrap wires it.
pub fn native_classes(mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
    build(false, mint)
}

/// [`native_classes`] with the two methods the setup-method removal deletes
/// still present -- the state the image build runs the Rexx-written core class
/// library in, before they are stripped.
pub fn native_classes_for_bootstrap(mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
    build(true, mint)
}

fn build(keep_setup_methods: bool, mint: &mut dyn FnMut() -> ObjRef) -> ClassRegistry {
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
    // `.Class` is where metaclass-ness starts, and nothing derives it from a
    // metaclass -- its superclass is `.Object`. It is seeded by hand in the
    // same dedicated bootstrap constructor; see
    // `ClassGraph::bootstrap_metaclass`. Which of the classes below inherits it
    // is `ClassGraph::define_class`'s decision, read off the superclass each is
    // given here.
    registry.bootstrap_metaclass(class_id);
    replay(
        &mut registry,
        object_id,
        definition_for("Object"),
        keep_setup_methods,
    );
    replay(
        &mut registry,
        class_id,
        definition_for("Class"),
        keep_setup_methods,
    );
    // `.Class`'s own class-behaviour self-merge (it is its own metaclass) ran
    // once already, inside `define_reserved`'s initial cascade, against its
    // *own* still-empty instance methods -- see
    // `ClassGraph::refresh_class_behaviour`'s doc comment for why this
    // second, explicit rebuild is the one bootstrap-only step every other
    // class does not need.
    registry.refresh_class_behaviour(class_id);
    // `.Object` bootstraps through a dedicated path that unconditionally merges
    // `.Class`'s instance methods into `.Object`'s own class-behaviour too
    // (`.object~hasmethod('SUBCLASS')` is `1`) -- see
    // `ClassGraph::bootstrap_root_class_behaviour`'s doc comment for why the
    // ordinary is-this-the-root cascade guard cannot produce that on its own.
    registry.bootstrap_root_class_behaviour(object_id, class_id);
    registry.set_rexx_defined(object_id);
    registry.set_rexx_defined(class_id);

    // `CLASS_DEFINITIONS` is in the bootstrap's own file order, which is a real
    // dependency order (a donor's class block precedes every recipient that inherits
    // instance methods from it) and *differs* from the creation order
    // (`TableClass` precedes `IdentityTable` there, but `IdentityTable`'s block
    // precedes `Table`'s -- `Table` donates from it). Replaying in creation order
    // instead would call `donate_instance_methods` against a donor not yet built.
    for def in CLASS_DEFINITIONS {
        if def.name == "Object" || def.name == "Class" {
            continue; // already bootstrapped above
        }
        if DEFERRALS.iter().any(|d| d.setup_class == def.name) {
            continue;
        }
        // `def.system_only` is which closing form the bootstrap used, and it decides
        // the directory alone: a system class is built, wired and `REXX_DEFINED`
        // exactly like every other entry here, and differs only in answering
        // `system_lookup` where the rest answer `lookup`.
        let id = if def.system_only {
            registry.define_system_class(
                mint(),
                def.name,
                Some(object_id),
                ClassKind::Regular,
                class_id,
            )
        } else {
            registry.define_class(
                mint(),
                def.name,
                Some(object_id),
                ClassKind::Regular,
                class_id,
            )
        };
        replay(&mut registry, id, def, keep_setup_methods);
        // image preparation sets `REXX_DEFINED` on every class it
        // reaches while the image is being prepared,
        // which is every class this function
        // builds. Set here, and beside the two bootstrapped above, rather
        // than by a sweep over the finished registry: the sweep's only
        // source of classes is a `HashMap`, and a loop whose order is the
        // map's is a loop that could come to matter.
        registry.set_rexx_defined(id);
    }

    registry
}

/// The setup-method removal: delete `REMOVED_BY_IMAGE_SAVE`'s names from `.Class`'s own instance
/// dictionary, and from every behaviour that merged them.
///
/// Every class behaviour from `.Object` down merged `.Class`'s instance behaviour, and so
/// holds the two names as `.Class` defined them. Rebuilding each of them would answer what
/// it holds now less those entries, so those entries are taken out of it instead, which
/// costs a few lookups where a rebuild re-merges some sixty names. A debug build checks
/// each behaviour against its rebuild.
pub fn remove_setup_methods(registry: &mut ClassRegistry) {
    let class = registry
        .lookup("Class")
        .expect("the registry always holds .Class");
    let object = registry
        .lookup("Object")
        .expect("the registry always holds .Object");
    let names = setup_method_names();
    for name in &names {
        registry.delete_instance_method(class, name);
    }
    // The walk passes through `.Class` too, whose class behaviour is its own instance
    // behaviour merged into itself, and through `.Object`, whose class behaviour also
    // holds the root merge [`build`] gives it.
    let mut pending = vec![object];
    let mut seen = Vec::new();
    while let Some(next) = pending.pop() {
        if seen.contains(&next) {
            continue;
        }
        seen.push(next);
        pending.extend_from_slice(registry.subclasses(next));
        registry.remove_from_class_behaviour(next, class, &names);
        debug_assert!(
            registry.class_behaviour_is_rebuilt(next, object, class),
            "the setup methods' removal leaves {next:?}'s class behaviour as a rebuild would"
        );
    }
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

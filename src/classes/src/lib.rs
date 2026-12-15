//! The ooRexx class/method-dictionary model.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

mod class_graph;
mod method_dict;
mod native_classes;
mod registry;

pub use class_graph::{ClassGraph, ClassKind, Epoch, InheritRefusal};
pub use correxxt_core::{BehaviourHandle, MethodId};
pub use method_dict::{MethodDict, MethodSlot};
pub use native_classes::{
    Deferral, deferred_classes, native_classes, native_classes_for_bootstrap, remove_setup_methods,
    setup_class_names, setup_method_names,
};
pub use registry::ClassRegistry;

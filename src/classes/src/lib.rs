//! Classes: how they stand to each other, their methods, and what a message finds.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

mod ending;
mod native_classes;
mod registry;
mod tables;

pub use correxxt_core::{BehaviourHandle, MethodId};
pub use ending::place_at_end;
pub use native_classes::{Deferral, deferred_classes, native_classes, setup_class_names};
pub use registry::ClassRegistry;
pub use tables::{ClassKind, ClassTables, Epoch, InheritRefusal, OwnEntry};

//! The C types and forwardable function signatures shared by both native libraries.
//!
//! Each declaration has one source, so the runtime and the forwarding library agree.
//! Object/context tables and the native runtime's refusal recorder stay in correxxt-api.

pub mod exports;
pub mod layout;

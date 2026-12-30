//! The C ABI boundary: inbound entry points and outbound library loading.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

pub mod answer;
pub mod callbacks;
pub mod constants;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod crypt;
pub mod exports;
pub mod ffi;
pub mod handles;
pub mod header;
pub mod invoke;
pub mod layout;
pub use correxxt_names as library_names;
pub mod load;
#[cfg(target_family = "wasm")]
mod no_libraries;
pub mod once;
pub mod redirect;
mod scan;
pub mod values;

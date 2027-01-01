//! The C ABI boundary: inbound entry points and outbound library loading.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

pub mod callbacks;
pub mod constants;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod crypt;
pub mod exports;
#[cfg(not(target_family = "wasm"))]
pub mod extension;
pub mod ffi;
pub mod handles;
pub mod header;
pub mod invoke;
pub mod layout;
pub use correxxt_names as library_names;
pub mod load;
pub mod method;
#[cfg(target_family = "wasm")]
mod no_libraries;
pub mod redirect;
pub mod routine;
mod scan;
pub mod values;

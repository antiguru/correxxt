//! The API service: external queues, the registries and the macrospace.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

pub mod client;
pub mod core;
#[cfg(not(target_family = "wasm"))]
pub mod daemon;
#[cfg(unix)]
mod descriptors;
#[cfg(unix)]
pub mod inheritance;
pub mod macro_file;
pub mod message;
#[cfg(any(unix, windows))]
mod module_path;
#[cfg(unix)]
pub mod reserved;
#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
mod set_id;
#[cfg(unix)]
mod signals;
pub mod threads;
pub mod transport;
pub mod utility;

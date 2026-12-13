//! The API service: external queues, the registries and the macrospace.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://docs.rs/correxxt) crate, which also maps the other
//! parts.

pub mod client;
pub mod core;
pub mod daemon;
#[cfg(unix)]
mod descriptors;
#[cfg(unix)]
pub mod inheritance;
pub mod macro_file;
pub mod message;
#[cfg(unix)]
pub mod reserved;
#[cfg(unix)]
mod signals;
pub mod transport;
pub mod utility;

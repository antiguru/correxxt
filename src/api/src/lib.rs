//! The C ABI boundary: inbound entry points and outbound library loading.

pub mod callbacks;
pub mod constants;
pub mod exports;
pub mod ffi;
pub mod handles;
pub mod header;
pub mod invoke;
pub mod layout;
pub use correxxt_names as library_names;
pub mod load;
pub mod redirect;
mod scan;
pub mod values;

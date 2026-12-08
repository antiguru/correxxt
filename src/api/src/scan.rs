#![allow(unsafe_code)]

//! The host C library's reading of a `POINTERSTRING` argument.
//!
//! Which spellings of an address `sscanf` reads with `%p` is the C library's
//! choice, and it is not the same on every host, nor in every version of one
//! library: glibc 2.39 reads `0x0x` alone as a null pointer where a later
//! glibc converts nothing. A reimplementation of one measured library was
//! tried first and is what this module replaces (#1183), because it is right
//! only on the host it was measured on. So the reading is the host's own call.
//!
//! The one `unsafe` call here is sound on these terms, all checkable in this
//! file: both strings it passes end in a NUL and outlive the call, the format
//! is a literal with exactly one conversion, `%p`, and the one argument after
//! it is the address of a `*mut c_void`, which is what `%p` stores through.

use std::ffi::{CString, c_void};

/// The format `sscanf` reads a `POINTERSTRING` argument with: the `0x` that
/// [`correxxt_core::pointer_to_string`] writes, then the host's pointer.
const FORMAT: &std::ffi::CStr = c"0x%p";

/// The address the host's `sscanf(text, "0x%p", &pointer)` reads from `text`,
/// or `None` where it converts nothing.
///
/// `text` is read up to its first NUL byte, as the C string it becomes would
/// be.
pub fn pointer_string(text: &[u8]) -> Option<usize> {
    let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    let text = CString::new(text).expect("the text was cut at its first NUL");
    let mut pointer: *mut c_void = std::ptr::null_mut();
    // SAFETY: `text` and `FORMAT` are NUL-terminated and live past the call,
    // and `FORMAT` has one conversion, `%p`, which stores a `void *` through
    // the one argument passed, the address of `pointer`.
    let converted = unsafe { libc::sscanf(text.as_ptr(), FORMAT.as_ptr(), &raw mut pointer) };
    (converted == 1).then(|| pointer.addr())
}

#[cfg(test)]
mod tests {
    use super::FORMAT;

    /// The `unsafe` call passes one argument, so the format must ask for
    /// exactly one conversion, and it must be the one that stores a pointer.
    #[test]
    fn the_format_has_one_conversion_and_it_is_a_pointer() {
        let format = FORMAT.to_bytes();
        let conversions: Vec<&[u8]> = format
            .split(|byte| *byte == b'%')
            .skip(1)
            .collect();
        assert_eq!(conversions, [&b"p"[..]], "{FORMAT:?}");
    }
}

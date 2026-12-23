//! `librexx.so.4`: the interpreter's C entry points and `librexxapi`'s beside them. This library
//! owns all of the API's state; `librexxapi.so.4` forwards to it.
//!
//! This crate is a part of correxxt. A program that runs Rexx starts at the
//! [`correxxt`](https://antiguru.github.io/correxxt/api/) crate, which also
//! maps the other parts.

mod exports;
mod rexxapi_exports;

//! The call a page's script makes on the module built for
//! `wasm32-unknown-unknown`, through `wasm-bindgen`: the script passes a
//! program's UTF-8 bytes to [`rexx_highlight`] and gets back a `Uint32Array`
//! of [`crate::encoded`] spans.

use wasm_bindgen::prelude::wasm_bindgen;

/// The spans of `text`, three `u32`s each, as [`crate::encoded`] writes them.
#[wasm_bindgen]
#[must_use]
pub fn rexx_highlight(text: &[u8]) -> Vec<u32> {
    crate::encoded(text)
}

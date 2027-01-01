//! A WASI reactor. Each instance owns its session, memory and handles.
#[cfg(target_family = "wasm")]
mod exports;

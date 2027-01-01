//! A WASI reactor. Each instance owns its session, memory and handles.
#[cfg(target_family = "wasm")]
mod callback;
#[cfg(target_family = "wasm")]
mod exports;

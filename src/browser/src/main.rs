//! The `rexx` command as a WebAssembly module, for a page that runs Rexx programs
//! (`docs/design/architecture.md`, WebAssembly). A host answers its WASI calls and gives it the
//! command's words.

#[cfg(target_family = "wasm")]
fn main() -> std::process::ExitCode {
    let arguments: Vec<Vec<u8>> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_encoded_bytes)
        .collect();
    std::process::ExitCode::from(correxxt::launcher::run_cli(&arguments))
}

/// Elsewhere the `rexx` command is the interpreter.
#[cfg(not(target_family = "wasm"))]
fn main() -> std::process::ExitCode {
    eprintln!("correxxt-browser is a WebAssembly module: build it with --target wasm32-wasip1");
    std::process::ExitCode::FAILURE
}

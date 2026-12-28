//! The `rexx` command as a WebAssembly module, for a page that runs Rexx programs
//! (`docs/design/architecture.md`, WebAssembly). A host answers its WASI calls and gives it the
//! command's words. With the name `rexx-ir` as the first of them it writes the IR of the program
//! that the second names, as JSON.

#[cfg(target_family = "wasm")]
fn main() -> std::process::ExitCode {
    let mut arguments = std::env::args_os();
    if arguments.next().is_some_and(|name| name == "rexx-ir") {
        return listing(arguments.next());
    }
    let arguments: Vec<Vec<u8>> = arguments
        .map(std::ffi::OsString::into_encoded_bytes)
        .collect();
    let status = correxxt::launcher::run_cli(&arguments);
    // The module's exit code is one byte, which keeps the status's low eight bits, as a Unix-like
    // system does (`env.invocation.status`).
    std::process::ExitCode::from(status.to_le_bytes()[0])
}

#[cfg(target_family = "wasm")]
fn listing(path: Option<std::ffi::OsString>) -> std::process::ExitCode {
    use std::io::Write as _;

    let listed = std::fs::read(path.unwrap_or_default())
        .map(correxxt::ir_listing)
        .and_then(|listing| std::io::stdout().write_all(&listing));
    match listed {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rexx-ir: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Elsewhere the `rexx` command is the interpreter.
#[cfg(not(target_family = "wasm"))]
fn main() -> std::process::ExitCode {
    eprintln!("correxxt-browser is a WebAssembly module: build it with --target wasm32-wasip1");
    std::process::ExitCode::FAILURE
}

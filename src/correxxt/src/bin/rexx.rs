//! `rexx`, the command-line interpreter.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut arguments = Vec::new();
    for argument in std::env::args_os().skip(1) {
        arguments.extend(argument.into_encoded_bytes());
        arguments.push(0);
    }
    let build = env!("CORREXXT_CLI_BUILD")
        .parse()
        .expect("the launcher build ID");
    match correxxt_api::load::run_cli(&arguments, build) {
        // Windows keeps all 32 bits of the status (`env.invocation.status`).
        #[cfg(windows)]
        Ok(status) => std::process::exit(status),
        // A Unix-like system keeps the low eight bits.
        #[cfg(unix)]
        Ok(status) => ExitCode::from(status.to_le_bytes()[0]),
        Err(error) => {
            eprintln!("rexx: {error}");
            ExitCode::FAILURE
        }
    }
}

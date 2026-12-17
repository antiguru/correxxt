//! `sinks-run`, a test helper: runs a Rexx program as an embedding that keeps
//! its own output sinks does. It is not part of the interpreter and nothing
//! outside the tests runs it.
//!
//! ```text
//! sinks-run FILE
//! ```
//!
//! The interpreter's output reaches this process's standard output and error
//! through [`correxxt::Sinks`] that do not say they write those descriptors
//! (`own_descriptors` false), so a command's child is given pipes, and what it
//! writes is read back and handed to the sinks with the interpreter's own.
//! Each line of standard output is handed over as it ends. The halting signals
//! halt the program, as under `rexx`. The answer is the program's exit code; a
//! malformed command line or an unreadable file answers 125.

use std::io::Write;
use std::process::ExitCode;

const USAGE_STATUS: u8 = 125;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(path), None) = (args.next(), args.next()) else {
        eprintln!("usage: sinks-run FILE");
        return ExitCode::from(USAGE_STATUS);
    };
    let text = match std::fs::read(&path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("sinks-run: {}: {error}", path.to_string_lossy());
            return ExitCode::from(USAGE_STATUS);
        }
    };
    correxxt::install_signal_handlers();
    let invocation = correxxt::Invocation::none().with_sinks(correxxt::Sinks {
        stdout: Box::new(|bytes| {
            let mut stdout = std::io::stdout();
            stdout.write_all(bytes).and_then(|()| stdout.flush())
        }),
        stderr: Box::new(|bytes| std::io::stderr().write_all(bytes)),
        stdout_terminal: false,
        unbuffered: true,
        own_descriptors: false,
    });
    let outcome = correxxt::run_program_named(path.as_encoded_bytes(), text, invocation);
    let _ = std::io::stdout().write_all(&outcome.stdout);
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().write_all(&outcome.stderr);
    ExitCode::from(u8::try_from(outcome.exit_code & 0xff).unwrap_or(USAGE_STATUS))
}

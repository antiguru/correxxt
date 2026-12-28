//! `rexxc`, the command that translates a program (`env.invocation.rexxc.*`).

use std::io::{self, Write};
use std::process::ExitCode;

use correxxt::launcher::{self, Compile, Refused, RexxcText};
use correxxt_cast::CastTruncate;

/// The status of a command that ends with the usage text (`env.invocation.rexxc.words`).
const USAGE: u8 = 255;
/// The status where the two names are the same (`env.invocation.rexxc.names`).
const SAME_NAMES: u8 = 254;

fn main() -> ExitCode {
    correxxt::install_signal_handlers();
    let words: Vec<Vec<u8>> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_encoded_bytes)
        .collect();
    ExitCode::from(run(&words))
}

/// Does what `words`, the words after `rexxc`, ask for, and answers the status of the command
/// (`env.invocation.rexxc.status`).
fn run(words: &[Vec<u8>]) -> u8 {
    let compile = match launcher::read_rexxc(words) {
        Ok(compile) => compile,
        Err(refused) => {
            if refused == Refused::Incorrect {
                write(io::stdout(), &launcher::rexxc_text(RexxcText::Incorrect));
            }
            write(io::stdout(), &launcher::rexxc_text(RexxcText::Usage));
            return USAGE;
        }
    };
    if !compile.silent {
        let mut banner = launcher::version_banner();
        banner.push(b'\n');
        write(io::stdout(), &banner);
    }
    if compile.output.as_ref() == Some(&compile.program) {
        write(io::stdout(), &launcher::rexxc_text(RexxcText::SameNames));
        return SAME_NAMES;
    }
    match translate(&compile) {
        Ok(()) => 0,
        Err((report, status)) => {
            write(io::stderr(), &report);
            u8::cast_truncate(status.cast_unsigned())
        }
    }
}

/// Translates the program and writes the output file, if there is to be one, or answers the report
/// and the status of what kept it from that (`env.invocation.rexxc.output`).
fn translate(compile: &Compile) -> Result<(), (Vec<u8>, i32)> {
    let (path, text) = launcher::load(&compile.program)?;
    let (outcome, image) = correxxt::translate_program_with_image(
        path.as_os_str().as_encoded_bytes(),
        text,
        compile.output.as_ref().map(|_| compile.encode),
    );
    if outcome.exit_code != 0 {
        return Err((outcome.stderr, outcome.exit_code));
    }
    let Some(output) = &compile.output else {
        return Ok(());
    };
    let image = image.expect("the image of a program that translates");
    launcher::write_compiled_file(output, &image).map_err(|_| launcher::output_unwritable(output))
}

/// Writes `bytes`, whose lines end with a line feed, to `stream` with the system's line ends, before
/// anything else is written. The command goes on when the stream refuses them.
fn write(mut stream: impl Write, bytes: &[u8]) {
    let _ = stream
        .write_all(&launcher::with_line_ends(bytes))
        .and_then(|()| stream.flush());
}

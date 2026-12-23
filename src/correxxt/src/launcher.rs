//! The `rexx` and `rexxc` command lines' library half: option scanning, the
//! program search, and the texts the launchers print themselves.

mod cli;

pub use cli::run_cli;

/// The Cargo build unit that produced the interpreter and its launcher.
#[doc(hidden)]
pub const CLI_BUILD_ID: [u8; 8] = *include_bytes!(concat!(env!("OUT_DIR"), "/cli-build"));

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;

use crate::error::{ClauseSite, Raised};
use crate::{Failure, Interp, Outcome, require, version};

/// What a command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// The usage text on standard error, status 255.
    Usage,
    /// The version banner on standard output, status 0.
    Version,
    /// A program to run.
    Run(Run),
}

/// A program and what the command line hands it.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// The program.
    pub program: Program,
    /// The words joined into the argument string.
    pub words: Vec<Vec<u8>>,
    /// `.SYSCARGS`' words.
    pub syscargs: Vec<Vec<u8>>,
    /// The index `.SYSCARGS` stores its first word at.
    pub syscargs_base: usize,
    /// The `::OPTIONS` directive and override count `-o` and `-od` give.
    pub default_options: Option<(Vec<u8>, i64)>,
    /// Whether `-u` asked for standard output a line at a time.
    pub unbuffered: bool,
}

/// Where a program's text comes from.
#[derive(Debug, PartialEq, Eq)]
pub enum Program {
    /// A name, searched for as [`resolve_program`] searches.
    File(Vec<u8>),
    /// `-e`'s text, run as `INSTORE`.
    Instore(Vec<u8>),
}

/// The usage text, written to standard error: a blank line, then one line
/// per form of the command (`r[env.invocation.forms]`).
pub const USAGE: &[u8] = b"\nUsage: rexx [-o[d] options] program [arguments]\n\
\x20      rexx -e program-text [arguments]\n\
\x20      rexx -v\n";

/// The status the usage text exits with: `main`'s `return -1`.
pub const USAGE_STATUS: u8 = 255;

/// The longest `::OPTIONS` string `-o` keeps: `overrideString`'s 512 bytes
/// less the terminator.
const OVERRIDE_LIMIT: usize = 511;

/// `main`'s scan of `args`, the words after the binary's own name.
pub fn parse(args: &[Vec<u8>]) -> Command {
    let argc = args.len() + 1;
    let mut argc_base = 2;
    let mut program = None;
    let mut real_argument = true;
    let mut words = Vec::new();
    let mut default_options = None;
    let mut unbuffered = false;
    let mut i = 1;
    while i < argc {
        let arg = &args[i - 1];
        if program.is_none() && arg.first() == Some(&b'-') {
            match arg.get(1) {
                Some(b'e' | b'E') => {
                    if argc != i + 1 {
                        program = Some(Program::Instore(args[i].clone()));
                        real_argument = false;
                    }
                }
                Some(b'o' | b'O') => {
                    if argc != i + 1 {
                        let count = match arg.get(2) {
                            Some(b'd' | b'D') => -1,
                            _ => 1,
                        };
                        argc_base += 2;
                        i += 1;
                        default_options = Some((options_directive(&args[i - 1..]), count));
                        real_argument = false;
                    }
                }
                Some(b'v' | b'V') => return Command::Version,
                // An option word as any other unknown one is, for `.SYSCARGS`.
                Some(b'u' | b'U') => {
                    unbuffered = true;
                    argc_base += 1;
                }
                _ => argc_base += 1,
            }
        } else {
            if program.is_none() {
                program = Some(Program::File(arg.clone()));
            } else if real_argument {
                words.push(arg.clone());
            }
            real_argument = true;
        }
        i += 1;
    }
    let Some(program) = program else {
        return Command::Usage;
    };
    let syscargs = args.get(argc_base - 1..).unwrap_or_default().to_vec();
    Command::Run(Run {
        program,
        words,
        syscargs,
        syscargs_base: argc_base - 1,
        default_options,
        unbuffered,
    })
}

/// The directive `-o`'s string `rest[0]` gives: the string itself when the
/// byte after its first non-blank is a colon, `::OPTIONS ` and the string
/// otherwise, cut to [`OVERRIDE_LIMIT`].
///
/// **The byte looked at can lie past the string.** The launcher reads it out of
/// `argv`'s memory, where an empty or all-blank string is followed by its
/// terminator and the next word: `-o '' ':x'` sends the empty string, which
/// raises 88.908.
fn options_directive(rest: &[Vec<u8>]) -> Vec<u8> {
    let text = &rest[0];
    let first = text
        .iter()
        .position(|byte| *byte != b' ')
        .unwrap_or(text.len());
    let looked_at = rest
        .iter()
        .flat_map(|word| word.iter().copied().chain([0]))
        .nth(first + 1);
    let mut directive = if looked_at == Some(b':') {
        text.clone()
    } else {
        [b"::OPTIONS ".as_slice(), text].concat()
    };
    directive.truncate(OVERRIDE_LIMIT);
    directive
}

/// The program `name` names: the name resolution for a program with no caller,
/// so the current directory, then `REXX_PATH`, then `PATH`, each with the
/// default extensions.
pub fn resolve_program(
    name: &OsStr,
    cwd: &Path,
    rexx_path: Option<&OsStr>,
    path: Option<&OsStr>,
) -> Option<PathBuf> {
    require::search(
        None,
        name.as_encoded_bytes(),
        rexx_path.map(OsStr::as_encoded_bytes),
        path.map(OsStr::as_encoded_bytes),
        cwd.as_os_str().as_encoded_bytes(),
        false,
    )
    .and_then(|found| crate::paths::os_str(&found).map(PathBuf::from))
}

/// The program `name` names and its text, or the report and status for one
/// that cannot be found or read.
pub fn load(name: &[u8]) -> Result<(PathBuf, Vec<u8>), (Vec<u8>, i32)> {
    let found = std::env::current_dir().ok().and_then(|cwd| {
        resolve_program(
            crate::paths::os_str(name)?,
            &cwd,
            std::env::var_os("REXX_PATH").as_deref(),
            std::env::var_os("PATH").as_deref(),
        )
    });
    let Some(found) = found else {
        return Err(program_not_found(name));
    };
    match std::fs::read(&found) {
        Ok(text) => Ok((found, text)),
        Err(_) => Err(program_unreadable(found.as_os_str().as_encoded_bytes())),
    }
}

/// Translates the program at `path` without running it, reporting a refusal
/// exactly as `rexx` would.
pub fn translate(path: &Path, text: Vec<u8>) -> Outcome {
    crate::translate_program(path.as_os_str().as_encoded_bytes(), text)
}

/// What a `rexxc` command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Compile {
    /// The program's name.
    pub input: Vec<u8>,
    /// The image's file name, `None` for a syntax check.
    pub output: Option<Vec<u8>>,
    /// `-s`: no banner.
    pub silent: bool,
    /// `-e`: the encoded image.
    pub encode: bool,
}

/// The status `rexxc` exits with after its usage text: `exit(-1)`.
pub const COMPILE_USAGE_STATUS: u8 = 255;

/// The status `rexxc` exits with when the output names the input: `exit(-2)`.
pub const COMPILE_SAME_FILE_STATUS: u8 = 254;

/// A `rexxc` message by its catalogue code, as `displayError` prints it to
/// standard output.
fn rexxc_message(sub: u16) -> Vec<u8> {
    let message = correxxt_inventory::errors::lookup(999, sub).expect("a catalogued rexxc message");
    format!("{}\n", message.text).into_bytes()
}

/// The compiler launcher's scan of `args`, the words after the binary's own
/// name: the command, or the usage text for standard output.
pub fn parse_compile(args: &[Vec<u8>]) -> Result<Compile, Vec<u8>> {
    let usage = |incorrect: bool| {
        let mut text = if incorrect {
            rexxc_message(12)
        } else {
            Vec::new()
        };
        text.extend(rexxc_message(14));
        text.extend(rexxc_message(15));
        text
    };
    let Some((input, rest)) = args.split_first() else {
        return Err(usage(false));
    };
    let (output, flags) = match rest.split_first() {
        Some((output, flags)) if output.first() != Some(&b'-') => (Some(output.clone()), flags),
        _ => (None, rest),
    };
    let mut compile = Compile {
        input: input.clone(),
        output,
        silent: false,
        encode: false,
    };
    for flag in flags {
        match (flag.first(), flag.get(1)) {
            (Some(b'-'), Some(b's' | b'S')) => compile.silent = true,
            (Some(b'-'), Some(b'e' | b'E')) => compile.encode = true,
            _ => return Err(usage(true)),
        }
    }
    Ok(compile)
}

/// `rexxc`'s refusal when the output and input names are the same bytes.
pub fn same_file_message() -> Vec<u8> {
    rexxc_message(13)
}

/// Writes the compiled image to the named file. A write that fails leaves an
/// existing file as it was and no file where there was none
/// (`r[env.invocation.rexxc.output]`), and never removes what the name already
/// stood for: a device or a pipe is written as it comes.
#[doc(hidden)]
pub fn write_compiled_file(name: &[u8], image: &[u8]) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write as _};

    let path = crate::paths::os_path(name);
    let create = |new: bool| {
        std::fs::OpenOptions::new()
            .write(true)
            .create(!new)
            .create_new(new)
            .open(path)
    };
    let (mut file, created) = match create(true) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            match std::fs::OpenOptions::new().write(true).open(path) {
                // A symbolic link to a file that is not there.
                Err(error) if error.kind() == ErrorKind::NotFound => (create(false)?, true),
                opened => (opened?, false),
            }
        }
        opened => (opened?, true),
    };
    if created {
        return file.write_all(image).inspect_err(|_| {
            // Windows cannot delete the file while this handle is open.
            drop(file);
            if let Ok(created) = std::fs::canonicalize(path) {
                let _ = std::fs::remove_file(created);
            }
        });
    }
    let found = file.metadata()?;
    if found.is_file() {
        // A file that may be written and not read has no copy to put back.
        let old = std::fs::read(path).ok();
        return replace_content(&mut file, found.len(), old.as_deref(), image);
    }
    file.write_all(image)
}

/// Replaces the content of the regular file `file`, `old_size` bytes of which
/// `old` is a copy, with `new`, or leaves it as it was when a write fails. The
/// file itself stays, with its mode, its owner and every name it has. What is
/// longer than the old content is written first, as that is what needs room;
/// only then is the old content written over.
fn replace_content(
    file: &mut std::fs::File,
    old_size: u64,
    old: Option<&[u8]>,
    new: &[u8],
) -> std::io::Result<()> {
    use std::io::{Seek as _, SeekFrom, Write as _};

    let over = usize::try_from(old_size).map_or(new.len(), |size| size.min(new.len()));
    let mut write = || {
        if over < new.len() {
            file.seek(SeekFrom::Start(old_size))?;
            file.write_all(&new[over..])?;
        }
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&new[..over])?;
        file.set_len(u64::cast_from(new.len()))
    };
    write().inspect_err(|_| {
        let _ = file.set_len(old_size);
        if let Some(old) = old {
            let _ = file
                .seek(SeekFrom::Start(0))
                .and_then(|_| file.write_all(&old[..over.min(old.len())]));
        }
    })
}

/// The report and status for an image that cannot be written to `name`:
/// 3.902, displayed with no position.
pub fn output_unwritable(name: &[u8]) -> (Vec<u8>, i32) {
    positionless(Raised::syntax(3, 902, vec![name.to_vec()]))
}

/// The text `rexx -v` writes, without the line end: the product, its version and
/// the ooRexx version it follows (and ` (nightly)` on a build with the experimental
/// features), the build date, the addressing mode and the licence.
pub fn version_banner() -> Vec<u8> {
    let date = std::str::from_utf8(version::BUILD_DATE).expect("an ASCII build date");
    let mut fields = date.split(' ');
    let (day, month, year) = match (fields.next(), fields.next(), fields.next()) {
        (Some(day), Some(month), Some(year)) => (day, month, year),
        _ => unreachable!("BUILD_DATE is day, month and year"),
    };
    let text = std::str::from_utf8(version::VERSION).expect("an ASCII version");
    let bits = text
        .split_once(")_")
        .and_then(|(_, rest)| rest.split_once("-bit"))
        .map_or("64", |(bits, _)| bits);
    // A build with the experimental features says so where the version is, so a report
    // names the channel it came from.
    let channel = if crate::NIGHTLY { " (nightly)" } else { "" };
    format!(
        "correxxt {} (Open Object Rexx {} compatible){channel}\n\
         Build date: {month} {day:>2} {year}\n\
         Addressing mode: {bits}\n\
         Licensed under MIT OR Apache-2.0.",
        env!("CARGO_PKG_VERSION"),
        String::from_utf8_lossy(version::VERSION_NUMBER)
    )
    .into_bytes()
}

/// The report and status for a program `name` the search did not find:
/// 3.901, displayed with no position.
pub fn program_not_found(name: &[u8]) -> (Vec<u8>, i32) {
    positionless(Raised::syntax(3, 901, vec![name.to_vec()]))
}

/// The report and status for a program found at `path` that cannot be read.
pub fn program_unreadable(path: &[u8]) -> (Vec<u8>, i32) {
    positionless(Raised::syntax(3, 1, vec![path.to_vec()]))
}

/// The report written for `raised` with no program position, and the status
/// `main` returns for it.
pub(crate) fn positionless(mut raised: Raised) -> (Vec<u8>, i32) {
    raised.delivery.positionless = true;
    let report = raised.report(&ClauseSite {
        path: b"",
        sites: &[],
    });
    (report, raised.exit_code())
}

/// The exit code of a run that `RexxStart` started, as `-e` and an embedding
/// program read it. A run that ended on its value reads it as a whole number
/// at the default nine digits, where a program run from a file reads it at
/// eighteen (`Interp::exit_code_for`): `1.00000000001` and `0.9999999999`
/// give 1 here and 0 from a file, as on ooRexx. Any other run keeps its code.
pub fn instore_code(outcome: &Outcome) -> i32 {
    let whole_at = |digits: usize| {
        outcome
            .result
            .as_deref()
            .and_then(correxxt_num::Number::parse_bytes)
            .and_then(|number| number.whole_value(digits))
            .and_then(|whole| i32::try_from(whole).ok())
            .unwrap_or(0)
    };
    // The code a value gives at eighteen digits is the run's own unless an
    // error, a refusal or a deadline replaced it.
    if outcome.error.is_none() && whole_at(correxxt_num::ARGUMENT_DIGITS) == outcome.exit_code {
        whole_at(crate::DEFAULT_DIGITS)
    } else {
        outcome.exit_code
    }
}

/// The status `RexxStart` hands `-e`'s caller: its `short` return code, so a
/// code outside that range is 0.
pub fn instore_status(exit_code: i32) -> i32 {
    i16::try_from(exit_code).map_or(0, i32::from)
}

impl Interp {
    /// `.Package~defaultOptions('D', directive)`, then `('C', count)`, sent
    /// from outside any activation.
    pub(crate) fn send_default_options(
        &mut self,
        directive: &[u8],
        count: i64,
    ) -> Result<(), Failure> {
        let Some(package) = self.system_symbol(b"PACKAGE") else {
            return Err(crate::Loud::environment_symbol(b".PACKAGE").into());
        };
        let define = self.text(b"D");
        self.roots.activity_mut().push_temp(define);
        let directive = self.text(directive);
        self.roots.activity_mut().push_temp(directive);
        let caller = self.caller();
        self.send_message(
            package,
            b"DEFAULTOPTIONS",
            None,
            &[Some(define), Some(directive)],
            caller,
        )
        .map_err(|failure| self.displayed_without_position(failure))?;
        let overrides = self.text(b"C");
        self.roots.activity_mut().push_temp(overrides);
        let count =
            ObjRef::small_int(count).unwrap_or_else(|| self.text(count.to_string().as_bytes()));
        self.roots.activity_mut().push_temp(count);
        self.send_message(
            package,
            b"DEFAULTOPTIONS",
            None,
            &[Some(overrides), Some(count)],
            caller,
        )?;
        Ok(())
    }

    /// `failure` as a condition no clause of a program raised is shown: with no
    /// position when no recorded site has a line.
    fn displayed_without_position(&self, failure: Failure) -> Failure {
        let mut sites = self
            .activity
            .failure_sites
            .inward()
            .chain(&self.activity.failure_site);
        match failure {
            Failure::Raised(mut raised) if !sites.any(|site| site.line().is_some()) => {
                raised.delivery.positionless = true;
                Failure::Raised(raised)
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use correxxt_inventory::errors::expand;

    fn words(args: &[&str]) -> Vec<Vec<u8>> {
        args.iter().map(|arg| arg.as_bytes().to_vec()).collect()
    }

    #[test]
    fn an_ignored_option_and_an_options_string_shift_syscargs() {
        let Command::Run(run) = parse(&words(&["-x", "-o", "digits 12", "p", "a", "b"])) else {
            panic!("a program to run");
        };
        assert_eq!(run.program, Program::File(b"p".to_vec()));
        assert_eq!(run.words, words(&["a", "b"]));
        assert_eq!(run.syscargs, words(&["a", "b"]));
        assert_eq!(run.syscargs_base, 4);
        assert_eq!(
            run.default_options,
            Some((b"::OPTIONS digits 12".to_vec(), 1))
        );
    }

    #[test]
    fn the_options_colon_is_the_byte_after_the_first_non_blank() {
        let directive = |rest: &[&str]| options_directive(&words(rest));
        assert_eq!(directive(&["::options x", "p"]), b"::options x");
        assert_eq!(directive(&["  ::options x", "p"]), b"  ::options x");
        assert_eq!(directive(&["x:options", "p"]), b"x:options");
        assert_eq!(directive(&[":options", "p"]), b"::OPTIONS :options");
        assert_eq!(directive(&["", ":x"]), b"");
        assert_eq!(directive(&["", "x"]), b"::OPTIONS ");
        assert_eq!(directive(&[""]), b"::OPTIONS ");
        assert_eq!(directive(&[&"d".repeat(600)]).len(), OVERRIDE_LIMIT);
    }

    #[test]
    fn instore_text_is_not_an_argument_and_a_trailing_option_is_usage() {
        let Command::Run(run) = parse(&words(&["-e", "say 1", "-e", "a"])) else {
            panic!("a program to run");
        };
        assert_eq!(run.program, Program::Instore(b"say 1".to_vec()));
        assert_eq!(run.words, words(&["-e", "a"]));
        for args in [&["-e"][..], &["-o"], &["-od"], &["-x"], &["-"], &[]] {
            assert_eq!(parse(&words(args)), Command::Usage, "{args:?}");
        }
        assert_eq!(parse(&words(&["-?", "-v"])), Command::Version);
        assert_eq!(parse(&words(&["-vx"])), Command::Version);
    }

    /// `-u` asks for unbuffered output and counts as an option word for
    /// `.SYSCARGS`, as an unknown one does; after the program name it is an
    /// argument.
    #[test]
    fn dash_u_is_unbuffered_and_an_option_word() {
        let run = |args: &[&str]| match parse(&words(args)) {
            Command::Run(run) => run,
            other => panic!("{other:?}"),
        };
        let unbuffered = run(&["-u", "p", "a"]);
        let unknown = run(&["-x", "p", "a"]);
        assert!(unbuffered.unbuffered);
        assert!(run(&["-U", "p"]).unbuffered);
        assert!(!unknown.unbuffered);
        assert_eq!(unbuffered.syscargs_base, unknown.syscargs_base);
        assert_eq!(unbuffered.syscargs, unknown.syscargs);
        let after = run(&["p", "-u"]);
        assert!(!after.unbuffered);
        assert_eq!(after.words, words(&["-u"]));
    }

    #[test]
    fn banner_names_the_nightly_channel() {
        let banner = String::from_utf8(version_banner()).expect("ASCII");
        let first = banner.lines().next().expect("a first line");
        assert_eq!(first.ends_with(" (nightly)"), crate::NIGHTLY, "{first}");
        assert_eq!(
            banner.matches("nightly").count(),
            usize::from(crate::NIGHTLY)
        );
    }

    #[test]
    fn the_banner_carries_the_parse_version_date() {
        let banner = String::from_utf8(version_banner()).expect("ASCII");
        let date = String::from_utf8_lossy(version::BUILD_DATE).into_owned();
        let mut parts = date.split(' ');
        let (day, month, year) = (
            parts.next().expect("a day"),
            parts.next().expect("a month"),
            parts.next().expect("a year"),
        );
        let channel = if crate::NIGHTLY { " (nightly)" } else { "" };
        assert_eq!(
            banner,
            format!(
                "correxxt {} (Open Object Rexx 5.3.0 compatible){channel}\n\
                 Build date: {month} {day:>2} {year}\n\
                 Addressing mode: {}\n\
                 Licensed under MIT OR Apache-2.0.",
                env!("CARGO_PKG_VERSION"),
                usize::BITS
            )
        );
    }

    #[test]
    fn rexxc_reads_an_output_then_flags_by_their_second_byte() {
        let compile = |args: &[&str]| parse_compile(&words(args));
        assert_eq!(
            compile(&["a", "b", "-Sx", "-e"]),
            Ok(Compile {
                input: b"a".to_vec(),
                output: Some(b"b".to_vec()),
                silent: true,
                encode: true,
            })
        );
        assert_eq!(
            compile(&["-x"]).map(|compile| compile.input),
            Ok(b"-x".to_vec())
        );
        assert_eq!(
            compile(&["a", "-s"]).map(|compile| compile.output),
            Ok(None)
        );
        let usage = expand("⟨999.14⟩\n⟨999.15⟩\n").into_bytes();
        assert_eq!(compile(&[]), Err(usage.clone()));
        for args in [
            &["a", "-x"][..],
            &["a", "-"],
            &["a", "b", "c"],
            &["a", "-s", "b"],
        ] {
            assert_eq!(
                compile(args),
                Err([expand("⟨999.12⟩\n").as_bytes(), &usage].concat()),
                "{args:?}"
            );
        }
    }

    #[test]
    fn an_instore_status_outside_a_short_is_zero() {
        assert_eq!(instore_status(-3), -3);
        assert_eq!(instore_status(70000), 0);
        assert_eq!(instore_status(32767), 32767);
    }
}

/// Identifies the Windows console devices and pipes used as standard streams.
#[cfg(windows)]
#[doc(hidden)]
pub fn transient_standard_streams() -> [bool; 3] {
    [0, 1, 2]
        .map(|fd| crate::host::standard_file(fd).is_ok_and(|file| crate::host::transient(&file)))
}

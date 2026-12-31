//! What the commands `rexx` and `rexxc` share: their words, the program
//! search, and the texts they write themselves.

mod cli;
mod words;

pub use cli::run_cli;
pub use words::{Command, Compile, Options, Program, Refused, Run, read, read_rexxc};

/// Says which build of the library the command belongs to.
#[doc(hidden)]
pub const CLI_BUILD_ID: [u8; 8] = *include_bytes!(concat!(env!("OUT_DIR"), "/cli-build"));

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::error::{ClauseSite, Raised};
use crate::{Failure, Interp, Outcome, require, version};
use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;
use correxxt_num::Number;

/// The usage text, written to standard error: a blank line, then one line
/// per form of the command (`r[env.invocation.forms]`).
pub const USAGE: &[u8] = b"\nUsage: rexx [-u] [-o[d] options] program [arguments]\n\
\x20      rexx [-u] -e program-text [arguments]\n\
\x20      rexx -v | -h\n";

/// The help text, written to standard output: the forms of the command, then
/// every option word and the environment variables the command reads
/// (`r[env.invocation.help]`).
pub const HELP: &[u8] = b"Usage: rexx [options] program [arguments]\n\
\x20      rexx [options] -e program-text [arguments]\n\
\x20      rexx -v\n\
\x20      rexx -h\n\
\n\
Options:\n\
\x20 -e text       Run text as the program. The words after it are its arguments.\n\
\x20 -o options    Read options as an ::OPTIONS directive for the program.\n\
\x20 -od options   The same, for every program the run translates.\n\
\x20 -u            Write standard output and standard error unbuffered.\n\
\x20 -v            Print the version banner.\n\
\x20 -h, --help    Print this help.\n\
\n\
The options end at the first word that does not begin with a minus sign. That\n\
word names the program, and every word after it is an argument.\n\
\n\
Environment:\n\
\x20 REXX_PATH        Directories, separated by colons, where a program and the\n\
\x20                  files of ::REQUIRES are looked for after the directory of\n\
\x20                  the calling file and the current directory, before PATH.\n\
\x20 REXX_UNBUFFERED  Any value but the empty string works as -u.\n\
\x20 REXX_HEAP_LIMIT  Bounds the memory that the program's objects hold, as in 64M.\n\
\x20 RXTRACE          ON, in any case, starts the program under TRACE ?R.\n\
\x20 REXX_API_DIR     The directory where the service that holds named queues,\n\
\x20                  registrations and the macrospace keeps its files. It must\n\
\x20                  belong to the user and give no access to anyone else.\n";

/// The program that `name` names, for one with no caller (`env.search.program`).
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

/// What kept a program from starting, or its translation from being written: an
/// error 3, displayed with no position.
pub(crate) struct NoStart {
    minor: u16,
    name: Vec<u8>,
}

impl NoStart {
    /// The search did not find the program `name`.
    fn not_found(name: &[u8]) -> NoStart {
        NoStart::new(901, name)
    }

    /// The program found at `path`, or the macro `path`, cannot be read.
    pub(crate) fn unreadable(path: &[u8]) -> NoStart {
        NoStart::new(1, path)
    }

    /// The output file `name` cannot be written.
    pub(crate) fn unwritable(name: &[u8]) -> NoStart {
        NoStart::new(902, name)
    }

    fn new(minor: u16, name: &[u8]) -> NoStart {
        NoStart {
            minor,
            name: name.to_vec(),
        }
    }

    /// The error, which its report shows with no position.
    pub(crate) fn raised(&self) -> Raised {
        let mut raised = Raised::syntax(3, self.minor, vec![self.name.clone()]);
        raised.delivery.positionless = true;
        raised
    }

    /// The report, and the status of the command that ends with it.
    fn report(&self) -> (Vec<u8>, i32) {
        positionless(self.raised())
    }
}

/// The program `name` names and its text, or the report and status for one
/// that cannot be found or read.
pub fn load(name: &[u8]) -> Result<(PathBuf, Vec<u8>), (Vec<u8>, i32)> {
    find(name).map_err(|refusal| refusal.report())
}

/// [`load`], where the caller reports what kept the program from starting.
pub(crate) fn find(name: &[u8]) -> Result<(PathBuf, Vec<u8>), NoStart> {
    let found = std::env::current_dir().ok().and_then(|cwd| {
        resolve_program(
            crate::paths::os_str(name)?,
            &cwd,
            std::env::var_os("REXX_PATH").as_deref(),
            std::env::var_os("PATH").as_deref(),
        )
    });
    let Some(found) = found else {
        return Err(NoStart::not_found(name));
    };
    match std::fs::read(&found) {
        Ok(text) => Ok((found, text)),
        Err(_) => Err(NoStart::unreadable(found.as_os_str().as_encoded_bytes())),
    }
}

/// Translates the program at `path` without running it, reporting a refusal
/// exactly as `rexx` would.
pub fn translate(path: &Path, text: Vec<u8>) -> Outcome {
    crate::translate_program(path.as_os_str().as_encoded_bytes(), text)
}

/// A text that `rexxc` writes to its standard output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RexxcText {
    /// The line that says that its words are incorrect.
    Incorrect,
    /// The line that says that the two names must differ.
    SameNames,
    /// The usage text.
    Usage,
}

/// The bytes of `text`, its line ends included.
pub fn rexxc_text(text: RexxcText) -> Vec<u8> {
    let codes: &[u16] = match text {
        RexxcText::Incorrect => &[12],
        RexxcText::SameNames => &[13],
        RexxcText::Usage => &[14, 15],
    };
    codes
        .iter()
        .flat_map(|code| {
            let message =
                correxxt_inventory::errors::lookup(999, *code).expect("a catalogued text");
            format!("{}\n", message.text).into_bytes()
        })
        .collect()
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
    NoStart::unwritable(name).report()
}

/// `text`, whose lines end with a line feed, with the system's line end in place of each
/// (`env.objects.line-end.windows`): the same text on a Unix-like system, and a carriage return
/// before each line feed on Windows.
pub fn with_line_ends(text: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if crate::version::LINE_END == b"\n" {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = Vec::with_capacity(text.len() + text.len() / 16);
    for &byte in text {
        if byte == b'\n' {
            out.extend_from_slice(crate::version::LINE_END);
        } else {
            out.push(byte);
        }
    }
    std::borrow::Cow::Owned(out)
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

/// The report written for `raised` with no program position, and the status
/// of the command that ends with it.
pub(crate) fn positionless(mut raised: Raised) -> (Vec<u8>, i32) {
    raised.delivery.positionless = true;
    let report = raised.report(&ClauseSite {
        path: b"",
        sites: &[],
    });
    (report, raised.exit_code())
}

/// The status of a command that an error with the major number `major` ended (`env.invocation.status`):
/// 256 minus the number, whose low eight bits a Unix-like system keeps, or on Windows, which keeps all
/// 32 bits of a status, the number negated.
pub(crate) fn error_status(major: i32) -> i32 {
    if cfg!(windows) { -major } else { 256 - major }
}

/// The value of a program that has no file (`env.invocation.status`): one that `-e` runs, or that a
/// host program starts through the classic interface. A run that an error, a refusal or a deadline
/// ended keeps its code, where that is a 16-bit integer.
pub fn short_code(outcome: &Outcome) -> i16 {
    let number = outcome.number.as_ref();
    // Another code than that of the program's own value is the code of what ended the run.
    if outcome.error.is_some() || outcome.exit_code != file_code(number) {
        return i16::try_from(outcome.exit_code).unwrap_or(0);
    }
    whole_code(number, crate::DEFAULT_DIGITS)
}

/// How many significant digits the value of a program in a file is rounded to before it is read
/// as a whole number (`instr.exit.code`).
const FILE_CODE_DIGITS: usize = 20;

/// The value of a program in a file that ends with `number`, or with what is no number
/// (`instr.exit.code`).
pub(crate) fn file_code(number: Option<&Number>) -> i32 {
    whole_code(number, FILE_CODE_DIGITS)
}

/// `number` rounded to `digits` digits, or 0 where that is no whole number that `T` holds.
fn whole_code<T: TryFrom<i64> + Default>(number: Option<&Number>, digits: usize) -> T {
    number
        .and_then(|number| number.whole_value(digits))
        .and_then(|whole| T::try_from(whole).ok())
        .unwrap_or_default()
}

impl Interp {
    /// Gives the packages of the run the options of `directive`, an `::OPTIONS` directive, before the
    /// program is translated (`env.invocation.optstring`), with `count` as `CountOverrides`
    /// (`class.package.defaultoptions`).
    pub(crate) fn set_default_options(
        &mut self,
        directive: &[u8],
        count: i64,
    ) -> Result<(), Failure> {
        let class = self
            .system_symbol(b"PACKAGE")
            .ok_or_else(|| crate::Loud::environment_symbol(b".PACKAGE"))?;
        let frame = self.roots.activity_mut().push_frame();
        let text = self.text(directive);
        self.roots.activity_mut().push_temp(text);
        let count = ObjRef::small_int(count).expect("1 or -1");
        // The count comes last: it holds for every package made after it, and the options make one.
        let result = [(b"D", text), (b"C", count)]
            .into_iter()
            .try_for_each(|(name, value)| {
                let name = self.text(name);
                self.roots.activity_mut().push_temp(name);
                self.send_message(
                    class,
                    b"DEFAULTOPTIONS",
                    None,
                    &[Some(name), Some(value)],
                    self.caller(),
                )
                .map(drop)
            });
        self.roots.activity_mut().pop_frame(frame);
        result.map_err(|failure| self.displayed_without_position(failure))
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
mod run_tests;

#[cfg(test)]
mod tests {
    use super::*;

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
}

/// Identifies the Windows console devices and pipes used as standard streams.
#[cfg(not(unix))]
#[doc(hidden)]
pub fn transient_standard_streams() -> [bool; 3] {
    [0, 1, 2]
        .map(|fd| crate::host::standard_file(fd).is_ok_and(|file| crate::host::transient(&file)))
}

//! Searching file contents and returning results in a stem or array.

use correxxt_cast::CastTruncate;
use correxxt_core::ObjRef;

use super::{
    answer, c_string, check_arity, marshalled, optional_text, required, required_c_string,
};
use crate::builtin::platform::qualify_name;
use crate::error::Raised;
use crate::paths::os_path;
use crate::{Failure, Interp};

/// Where `SysFileSearch` and `SysFileTree` put what they find.
#[derive(Clone, Copy)]
pub(super) enum Found {
    /// An `Array`, emptied first and appended to.
    Array(ObjRef),
    /// A stem, written from tail 1 with the count in tail 0 at the end. Tails
    /// past the count are left as they were.
    Stem(ObjRef),
}

impl Found {
    /// The argument at `position` as a place for results: an
    /// instance of `Array` itself, a stem, or a string naming a stem variable.
    /// 40.925 for anything else.
    pub(super) fn resolve(
        interp: &mut Interp,
        value: ObjRef,
        position: usize,
    ) -> Result<Found, Failure> {
        if interp.array_body(value).is_some() {
            let caller = interp.caller();
            interp.send_message(value, b"EMPTY", None, &[], caller)?;
            return Ok(Found::Array(value));
        }
        if interp.is_stem_object(value) {
            return Ok(Found::Stem(value));
        }
        // An error in the conversion to a string is no error of the call.
        if let Ok(Some(text)) = interp.string_conversion(value) {
            let name = interp.to_text(text).into_owned();
            if let Some(stem) = interp.context_stem_named(&name) {
                return Ok(Found::Stem(stem));
            }
        }
        Err(Raised::not_an_array_or_stem(position).into())
    }

    /// Adds `line` as the `count`th value.
    pub(super) fn add(
        self,
        interp: &mut Interp,
        count: usize,
        line: Vec<u8>,
    ) -> Result<(), Failure> {
        let value = interp.text_built(line);
        match self {
            Found::Array(array) => {
                interp.array_append(array, value)?;
            }
            Found::Stem(stem) => {
                interp.stem_object_write(stem, count.to_string().as_bytes(), value)
            }
        }
        Ok(())
    }

    /// Stores a stem's count into tail 0.
    pub(super) fn complete(self, interp: &mut Interp, count: usize) {
        if let Found::Stem(stem) = self {
            let count = answer(interp, i64::try_from(count).unwrap_or(i64::MAX));
            interp.stem_object_write(stem, b"0", count);
        }
    }
}

/// The lines of a file: each ends at a LF, which is dropped with one
/// CR before it, and a last line with no LF ends at the end of the file.
fn lines(contents: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = contents;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        match rest.iter().position(|byte| *byte == b'\n') {
            Some(end) => {
                let line = &rest[..end];
                rest = &rest[end + 1..];
                Some(line.strip_suffix(b"\r").unwrap_or(line))
            }
            None => Some(std::mem::take(&mut rest)),
        }
    })
}

/// Whether `needle` occurs in `line`, ASCII case folded when
/// `caseless`. An empty needle occurs nowhere.
fn contains(line: &[u8], needle: &[u8], caseless: bool) -> bool {
    if needle.is_empty() || needle.len() > line.len() {
        return false;
    }
    line.windows(needle.len()).any(|window| {
        if caseless {
            window.eq_ignore_ascii_case(needle)
        } else {
            window == needle
        }
    })
}

/// `SysFileSearch(needle, file, stem [, options])`: the lines of `file`
/// holding `needle`, into a stem or an array, each after its line number and
/// a blank under option `N`, matched without case unless option `C`. Answers
/// `0`, or `3` where the file is a directory or does not open, with nothing
/// found.
pub(crate) fn file_search(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 4)?;
    let needle = required(args, 1)?;
    let Some(needle) = interp.string_conversion(needle)? else {
        return Err(marshalled(Raised::argument_needs_a_string_value(1)));
    };
    let needle = interp.to_text(needle).into_owned();
    let file = required_c_string(interp, args, 2)?;
    let target = required(args, 3)?;
    let options = optional_text(interp, args, 4)?;

    let (mut numbered, mut caseless) = (false, true);
    if let Some(options) = &options {
        let options = c_string(options);
        for letter in options {
            match letter.to_ascii_uppercase() {
                b'N' => numbered = true,
                b'I' => caseless = true,
                b'C' => caseless = false,
                _ => {
                    return Err(Raised::routine_option_combination(
                        "SysFileSearch",
                        "options",
                        "C, I, or N",
                        options,
                    )
                    .into());
                }
            }
        }
    }

    let found = Found::resolve(interp, target, 3)?;
    let path = qualify_name(interp, &file);
    let path = os_path(&path);
    let contents = if path.is_dir() {
        None
    } else {
        std::fs::read(path).ok()
    };
    let Some(contents) = contents else {
        found.complete(interp, 0);
        return Ok(interp.text(b"3"));
    };
    let mut count = 0;
    for (index, line) in lines(&contents).enumerate() {
        if !contains(line, &needle, caseless) {
            continue;
        }
        let mut value = Vec::with_capacity(line.len() + 8);
        if numbered {
            value.extend_from_slice(format!("{} ", index + 1).as_bytes());
        }
        value.extend_from_slice(line);
        count += 1;
        found.add(interp, count, value)?;
    }
    found.complete(interp, count);
    Ok(interp.text(b"0"))
}

pub(crate) fn search_path(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 3)?;
    let variable = required_c_string(interp, args, 1)?;
    let file = required_c_string(interp, args, 2)?;
    let current_first = match optional_text(interp, args, 3)? {
        None => true,
        Some(text) => {
            let option = c_string(&text);
            match option.first().map(u8::to_ascii_uppercase) {
                Some(b'C') => true,
                Some(b'N') => false,
                _ => {
                    return Err(Raised::invalid_routine_option(
                        "SysSearchPath",
                        "option",
                        "'C' or 'N'",
                        option,
                    )
                    .into());
                }
            }
        }
    };
    let value = interp.env_get(&variable).unwrap_or_default();
    let found = search_path_for_file(interp, &file, value, current_first);
    Ok(interp.text_built(found))
}

/// The full name of the file that `SysSearchPath` answers for `file`: looked for in the current
/// directory first where `current_first`, and then in the directories of `path`, the value of the
/// variable. An empty name where there is none (`util.syssearchpath.*`).
#[cfg(not(windows))]
fn search_path_for_file(interp: &Interp, file: &[u8], path: &[u8], current_first: bool) -> Vec<u8> {
    // `util.syssearchpath.found`: the null string has no answer.
    if file.is_empty() {
        return Vec::new();
    }
    // `util.syssearchpath.name`: a full name is not searched for.
    if matches!(file[0], b'/' | b'~') {
        return decided_by(qualify_name(interp, file)).unwrap_or_default();
    }
    // `util.syssearchpath.deviation.281`: the current directory is one directory, whatever its name is.
    let current = current_first.then(|| interp.cwd_bytes().to_vec());
    // `util.syssearchpath.list`: an entry that names nothing has no full name and is no directory.
    let listed = path
        .split(|byte| *byte == b':')
        .map(|entry| qualify_name(interp, entry))
        .filter(|directory| !directory.is_empty());
    current
        .into_iter()
        .chain(listed)
        .find_map(|directory| {
            let joined = [directory.as_slice(), b"/", file].concat();
            decided_by(qualify_name(interp, &joined))
        })
        .unwrap_or_default()
}

/// What the entry with the full name `name` makes the answer, with links followed: `name` where it is a
/// regular file, and an empty name where it is anything else. `None` where the system can't look it up,
/// so that the search goes on (`util.syssearchpath.found`).
#[cfg(not(windows))]
fn decided_by(name: Vec<u8>) -> Option<Vec<u8>> {
    let entry = std::fs::metadata(os_path(&name)).ok()?;
    Some(if entry.is_file() { name } else { Vec::new() })
}

#[cfg(windows)]
fn search_path_for_file(interp: &Interp, file: &[u8], path: &[u8], current_first: bool) -> Vec<u8> {
    let file_path = os_path(file);
    if file.is_empty() || file.iter().any(|byte| matches!(byte, b'*' | b'?')) {
        return Vec::new();
    }
    if file_path.has_root()
        || matches!(
            file_path.components().next(),
            Some(std::path::Component::Prefix(_))
        )
    {
        let qualified = qualify_name(interp, file);
        return if os_path(&qualified).is_file() {
            qualified
        } else {
            Vec::new()
        };
    }

    let current = current_first.then(|| os_path(interp.cwd_bytes()).to_path_buf());
    let directories = std::env::split_paths(os_path(path).as_os_str());
    for directory in current.into_iter().chain(directories) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        let candidate = directory.join(file_path);
        let Some(candidate) = candidate.to_str() else {
            continue;
        };
        let qualified = qualify_name(interp, candidate.as_bytes());
        if os_path(&qualified).is_file() {
            return qualified;
        }
    }
    Vec::new()
}

/// `SysTempFileName(template [, filler])`.
pub(crate) fn temp_file_name(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let template = required_c_string(interp, args, 1)?;
    let filler = match optional_text(interp, args, 2)? {
        None => b'?',
        Some(text) => match c_string(&text) {
            [filler] => *filler,
            other => {
                return Err(Raised::routine_argument_not_a_character(
                    "SysTempFileName",
                    "filler",
                    other,
                )
                .into());
            }
        },
    };
    let name = unique_name(interp, &template, filler);
    Ok(interp.text_built(name))
}

/// A name that nothing has, made of `template` with a digit for each `filler`
/// (`util.systempfilename.*`), or an empty one where there is none. `template` ends before its first
/// NUL already.
fn unique_name(interp: &Interp, template: &[u8], filler: u8) -> Vec<u8> {
    let places: Vec<usize> = (0..template.len())
        .filter(|at| template[*at] == filler)
        .collect();
    if !(1..=MOST_FILLERS).contains(&places.len()) {
        return Vec::new();
    }
    // Digits in the name of a user decide which home directory the name is in.
    let user = if template[0] == b'~' && filler != b'~' {
        let end = template.iter().position(|byte| *byte == b'/');
        places.partition_point(|at| end.is_none_or(|end| *at < end))
    } else {
        0
    };
    let (user, rest) = places.split_at(user);
    let mut name = template.to_vec();
    if user.is_empty() {
        return free_name(interp, &mut name, rest).unwrap_or_default();
    }
    for digits in Digits::shuffled(user.len()).take(MOST_USERS) {
        digits.put(&mut name, user);
        if let Some(free) = free_name(interp, &mut name, rest) {
            return free;
        }
    }
    Vec::new()
}

/// The most fillers that a template has (`util.systempfilename.count`).
const MOST_FILLERS: usize = 9;

/// The most names of users that are looked up for one template. Each can be a question to a server.
const MOST_USERS: usize = 1_000;

/// The full name of `name` with digits at `places` that make it a free one. `None` when every such name is
/// taken or names nothing.
fn free_name(interp: &Interp, name: &mut [u8], places: &[usize]) -> Option<Vec<u8>> {
    // A digit changes nothing in how a name is cleaned up, so two full names show where the digits stay.
    // One before a `..` goes with its component.
    let [mut full, other] = (*b"01").map(|digit| {
        for at in places {
            name[*at] = digit;
        }
        qualify_name(interp, name)
    });
    if full.is_empty() || full.len() != other.len() {
        return None;
    }
    let places: Vec<usize> = (0..full.len())
        .filter(|at| full[*at] != other[*at])
        .collect();
    for digits in Digits::shuffled(places.len()) {
        digits.put(&mut full, &places);
        match is_taken(&full) {
            Some(false) => return Some(full),
            Some(true) => {}
            None => return None,
        }
    }
    None
}

/// Whether the system has something of this name (`util.systempfilename.free`), `None` when it can't say.
/// A name that it can't look up counts as free.
#[cfg(unix)]
fn is_taken(name: &[u8]) -> Option<bool> {
    Some(rustix::fs::stat(name).is_ok())
}

/// Whether the system has something of this name, a link included, `None` when it can't say.
#[cfg(not(unix))]
fn is_taken(name: &[u8]) -> Option<bool> {
    match std::fs::symlink_metadata(os_path(name)) {
        Ok(_) => Some(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

/// A choice of digits, as the number that they make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Digits(u64);

impl Digits {
    /// All choices of `count` digits, each once, from a random one on.
    ///
    /// The choices are numbers below a power of ten, and adding a step that shares no factor with ten
    /// reaches each of them before the first comes again.
    fn shuffled(count: usize) -> impl Iterator<Item = Digits> {
        let choices: u64 = std::iter::repeat_n(10, count).product();
        let first = super::random_name_seed() % choices;
        let rest = (1..choices).scan((first, 0), move |(last, step), _| {
            if *step == 0 {
                // Most calls need only the first choice, and no step.
                let random = super::random_name_seed();
                let ends = [1, 3, 7, 9];
                *step =
                    random % choices / 10 * 10 + ends[usize::from(u8::cast_truncate(random >> 62))];
            }
            *last = (*last + *step) % choices;
            Some(*last)
        });
        std::iter::once(first).chain(rest).map(Digits)
    }

    /// Writes the digits into `name` at `places`, the last of the number at the first place.
    fn put(self, name: &mut [u8], places: &[usize]) {
        let mut left = self.0;
        for at in places {
            name[*at] = b'0' + u8::cast_truncate(left % 10);
            left /= 10;
        }
    }
}

#[cfg(test)]
#[path = "search/tests.rs"]
mod tests;

//! Unix directory enumeration and output for `SysFileTree`.

use std::ffi::{CStr, CString};

use rustix::fs::{FileType, Stat};

use super::super::{
    files::{CivilTime, local_time, program_zone},
    os_path,
};
use super::TreeOptions;
use crate::Interp;
use crate::builtin::platform::{expand_tilde, qualify_name};

pub(super) fn find(
    interp: &Interp,
    spec: &[u8],
    options: TreeOptions,
    _target_mask: &[u8],
    _new_mask: &[u8],
) -> Vec<Vec<u8>> {
    let (spec, unresolved) = adjust_directory(interp, spec);
    let zone = program_zone(interp);
    let mut lines = Vec::new();
    // No entry's name holds a NUL, so a pattern with one matches none.
    if let Some((directory, pattern)) = full_path(interp, &spec, unresolved)
        && let Ok(pattern) = CString::new(pattern)
    {
        search(&directory, &pattern, options, &zone, &mut lines);
    }
    lines
}

/// Canonicalisation of a name starting with `~`: the
/// tilde resolved, and the result normalised where it is absolute. `None`
/// where the tilde does not resolve: an unknown user, or `HOME` unset.
fn canonicalize_tilde(interp: &Interp, name: &[u8]) -> Option<Vec<u8>> {
    let expanded = expand_tilde(interp, name)?;
    Some(if expanded.first() == Some(&b'/') {
        crate::paths::normalize_bytes(&expanded, b"/")
    } else {
        expanded
    })
}

/// `*` becomes `./*`, a spec ending in `/`,
/// `/.` or `/..` gains a wildcard, and a leading `~` is resolved. The flag is
/// set where a leading `~` did not resolve and the spec is kept as it is.
fn adjust_directory(interp: &Interp, spec: &[u8]) -> (Vec<u8>, bool) {
    let mut spec = spec.to_vec();
    if spec == b"*" {
        spec = b"./*".to_vec();
    } else if spec.ends_with(b"/") {
        spec.push(b'*');
    } else if spec.ends_with(b"/.") || spec.ends_with(b"/..") {
        spec.extend_from_slice(b"/*");
    }
    if spec.first() == Some(&b'~') {
        match canonicalize_tilde(interp, &spec) {
            Some(resolved) => spec = resolved,
            None => return (spec, true),
        }
    }
    (spec, false)
}

/// The directory to search, ending in `/`, and
/// the pattern for the names in it.
///
/// A spec with no `/` is searched for in the current directory, unqualified,
/// and `..` searches the directory named by the current one's name with `..`
/// appended. Measured, `SysFileTree('..', s.)` run from `/` lists `/../bin`.
/// The directory part of any other spec is qualified, and where that fails
/// the search is in `/`. A spec whose `~` did not resolve (`unresolved`) is
/// searched for in `/` when one component follows its first slash, and
/// `None`, no search, when more do.
fn full_path(interp: &Interp, spec: &[u8], unresolved: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let (mut directory, pattern) = match spec.iter().rposition(|byte| *byte == b'/') {
        None => {
            let mut directory = interp.cwd_bytes().to_vec();
            let pattern = match spec {
                b"." => b"*".to_vec(),
                b".." => {
                    directory.extend_from_slice(b"..");
                    b"*".to_vec()
                }
                _ => spec.to_vec(),
            };
            (directory, pattern)
        }
        Some(slash) if unresolved && spec[..slash].contains(&b'/') => return None,
        Some(slash) => {
            let pattern = if spec.ends_with(b"/") {
                b"*".to_vec()
            } else {
                spec[slash + 1..].to_vec()
            };
            (qualify_name(interp, &spec[..=slash]), pattern)
        }
    };
    if directory.last() != Some(&b'/') {
        directory.push(b'/');
    }
    Some((directory, pattern))
}

/// The entries of `directory` whose names
/// match `pattern`, then, under `S`, every subdirectory's the same way. A
/// directory that does not open contributes nothing.
fn search(
    directory: &[u8],
    pattern: &CStr,
    options: TreeOptions,
    zone: &tz::TimeZone,
    out: &mut Vec<Vec<u8>>,
) {
    for (name, stat) in entries(directory, |name| matches(pattern, name, options.caseless)) {
        let mut path = directory.to_vec();
        path.extend_from_slice(&name);
        if let Some(line) = entry_line(options, zone, path, &stat) {
            out.push(line);
        }
    }
    if options.recurse {
        for (name, stat) in entries(directory, |_| true) {
            if FileType::from_raw_mode(stat.st_mode) != FileType::Directory {
                continue;
            }
            let mut path = directory.to_vec();
            path.extend_from_slice(&name);
            path.push(b'/');
            search(&path, pattern, options, zone, out);
        }
    }
}

/// The names in `directory` other than `.` and `..` that `wanted` accepts, each
/// with what `stat` answers for it, following a symbolic link. Only those names
/// are stat'ed. Where `stat` fails (a dangling link, a chain of links past the
/// kernel's limit) it is `lstat`'s answer; the reference run reports whatever
/// its buffer last held (oracle defect, `corpus/oracle-crashes.txt` entry 40).
/// A name both fail on, removed since it was read, is left out.
fn entries(directory: &[u8], wanted: impl Fn(&[u8]) -> bool) -> Vec<(Vec<u8>, Stat)> {
    use std::os::unix::ffi::OsStrExt as _;
    let Ok(listing) = std::fs::read_dir(os_path(directory)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in listing.flatten() {
        let name = entry.file_name().as_bytes().to_vec();
        if !wanted(&name) {
            continue;
        }
        let mut path = directory.to_vec();
        path.extend_from_slice(&name);
        let stat =
            rustix::fs::stat(path.as_slice()).or_else(|_| rustix::fs::lstat(path.as_slice()));
        if let Ok(stat) = stat {
            out.push((name, stat));
        }
    }
    out
}

/// The reading for a time the calendar cannot hold.
const EPOCH: CivilTime = CivilTime {
    year: 1970,
    month0: 0,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

/// The line for one
/// entry, or `None` where `F` or `D` leaves its kind out. The qualified name
/// alone under `O`, otherwise the date, the size, the mode string and the
/// name, two blanks after each of the first three.
fn entry_line(
    options: TreeOptions,
    zone: &tz::TimeZone,
    path: Vec<u8>,
    stat: &Stat,
) -> Option<Vec<u8>> {
    let kind = FileType::from_raw_mode(stat.st_mode);
    let wanted = if kind == FileType::Directory {
        options.directories
    } else {
        options.files
    };
    if !wanted {
        return None;
    }
    if options.names_only {
        return Some(path);
    }
    let when = local_time(zone, stat.st_mtime).unwrap_or(EPOCH);
    let month = when.month0 + 1;
    let two_digit_year = (when.year - 1900 + 10_000) % 100;
    let mut out = if options.long_time {
        format!(
            "{:4}-{month:02}-{:02} {:02}:{:02}:{:02}  ",
            when.year, when.day, when.hour, when.minute, when.second
        )
    } else if options.editable_time {
        format!(
            "{two_digit_year:02}/{month:02}/{:02}/{:02}/{:02}  ",
            when.day, when.hour, when.minute
        )
    } else {
        let hour = if when.hour < 13 && when.hour != 0 {
            when.hour
        } else {
            (when.hour - 12).abs()
        };
        let meridiem = if when.hour < 12 { 'a' } else { 'p' };
        format!(
            "{month:2}/{:02}/{two_digit_year:02}  {hour:2}:{:02}{meridiem}  ",
            when.day, when.minute
        )
    };
    if options.long_size {
        out.push_str(&format!("{:20}  ", stat.st_size));
    } else {
        out.push_str(&format!("{:10}  ", stat.st_size.min(9_999_999_999)));
    }
    let mut out = out.into_bytes();
    out.extend_from_slice(&mode_string(kind, crate::host::mode_bits(stat.st_mode)));
    out.extend_from_slice(b"  ");
    out.extend_from_slice(&path);
    Some(out)
}

/// The ten-character mode string `ls -l` shows: the kind, then each class's
/// permissions with set-user-ID, set-group-ID and sticky folded into the
/// execute letters.
fn mode_string(kind: FileType, mode: u32) -> [u8; 10] {
    let letter = match kind {
        FileType::Symlink => b'l',
        FileType::BlockDevice => b'b',
        FileType::CharacterDevice => b'c',
        FileType::Directory => b'd',
        FileType::Fifo => b'p',
        FileType::Socket => b's',
        FileType::RegularFile | FileType::Unknown => b'-',
    };
    let bit = |mask: u32, set: u8| if mode & mask == 0 { b'-' } else { set };
    let execute = |special: u32, execute: u32, both: u8, special_only: u8| match (
        mode & special != 0,
        mode & execute != 0,
    ) {
        (true, true) => both,
        (true, false) => special_only,
        (false, true) => b'x',
        (false, false) => b'-',
    };
    [
        letter,
        bit(0o400, b'r'),
        bit(0o200, b'w'),
        execute(0o4000, 0o100, b's', b'S'),
        bit(0o040, b'r'),
        bit(0o020, b'w'),
        execute(0o2000, 0o010, b's', b'S'),
        bit(0o004, b'r'),
        bit(0o002, b'w'),
        execute(0o1000, 0o001, b't', b'T'),
    ]
}

/// Whether the system's `fnmatch` matches the directory entry `name` with
/// `pattern`, in either case under `caseless`. An entry's name holds no NUL
/// and no `/`.
fn matches(pattern: &CStr, name: &[u8], caseless: bool) -> bool {
    CString::new(name).is_ok_and(|name| crate::host::name_matches(pattern, &name, caseless))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

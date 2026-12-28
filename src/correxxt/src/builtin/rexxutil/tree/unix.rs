//! The search of `SysFileTree` on a Unix-like system.

use std::ffi::{CStr, CString};
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt as _;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat, statat};

use super::TreeOptions;
use crate::Interp;
use crate::builtin::platform::expand_tilde;
use crate::builtin::rexxutil::files::{CivilTime, Zone, local_time, program_zone};
use crate::paths::normalize_bytes;

/// The largest size that the narrow field shows (`util.sysfiletree.size`).
const LARGEST_SHOWN: u64 = 9_999_999_999;

/// The pattern for all entries of a directory.
const EVERY_ENTRY: &[u8] = b"*";

/// The matches of the pattern `spec`, each as the line or the name that `options` asks for
/// (`util.sysfiletree.*`). The two attribute masks have no effect here.
///
/// One directory is open at a time, and those still to be searched wait in a list, so neither the depth
/// nor the width of a tree uses up open files or the stack. The matches in a directory come in the order
/// that the system has them in, and after them those in each directory in it, in the same order.
pub(super) fn find(
    interp: &Interp,
    spec: &[u8],
    options: TreeOptions,
    _target_mask: &[u8],
    _new_mask: &[u8],
) -> Vec<Vec<u8>> {
    let Some((directory, pattern)) = place(interp, spec) else {
        return Vec::new();
    };
    let Ok(pattern) = CString::new(pattern) else {
        return Vec::new();
    };
    let search = Search {
        pattern: &pattern,
        options,
        zone: (!options.names_only).then(|| program_zone(interp)),
    };
    let mut matches = Vec::new();
    let mut waiting = vec![directory];
    while let Some(directory) = waiting.pop() {
        search.directory(&directory, &mut matches, &mut waiting);
    }
    matches
}

/// The full name of the directory that `spec` names and the pattern for its entries
/// (`util.sysfiletree.spec.dir`), or `None` where nothing can match.
fn place(interp: &Interp, spec: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if !spec.starts_with(b"~") {
        return divide(spec, interp.cwd_bytes());
    }
    match expand_tilde(interp, spec) {
        // The home directory is the null string, which names nothing (`util.index.home`).
        Some(name) if name.is_empty() => None,
        Some(name) => divide(&name, interp.cwd_bytes()),
        // No user has the name. After a slash only the last component counts, and `/` is where it is
        // looked for.
        None => match last_slash(spec) {
            Some(at) => match &spec[at + 1..] {
                b"" | b"." | b".." => Some((b"/".to_vec(), EVERY_ENTRY.to_vec())),
                pattern => Some((b"/".to_vec(), pattern.to_vec())),
            },
            None => divide(spec, interp.cwd_bytes()),
        },
    }
}

/// The directory and the pattern of the name `spec`, taken from the directory `current`.
fn divide(spec: &[u8], current: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (before, last) = spec.split_at(last_slash(spec).map_or(0, |at| at + 1));
    let (directory, pattern) = match last {
        // Only with something before it does this name a directory.
        b".." if before.is_empty() => return None,
        b"" | b"." | b".." => (spec, EVERY_ENTRY),
        _ if before.is_empty() => (b".".as_slice(), last),
        _ => (before, last),
    };
    let mut directory = normalize_bytes(directory, current);
    if directory.len() > 1 && directory.ends_with(b"/") {
        directory.pop();
    }
    Some((directory, pattern.to_vec()))
}

fn last_slash(name: &[u8]) -> Option<usize> {
    name.iter().rposition(|byte| *byte == b'/')
}

/// What one call does in each directory.
struct Search<'a> {
    pattern: &'a CStr,
    options: TreeOptions,
    /// The zone for the times, where lines are asked for.
    zone: Option<Zone>,
}

/// An entry of a directory, as reading the directory tells it.
struct Entry {
    name: CString,
    /// [`FileType::Unknown`] where the file system doesn't say.
    kind: FileType,
    matches: bool,
}

impl Search<'_> {
    /// Adds the matches in the directory `path` to `matches`, and to `waiting` the directories in it when
    /// they are to be searched too. What can't be read adds nothing (`util.sysfiletree.none`).
    ///
    /// The directory is opened by its full name: that is what ends a search through a link that leads
    /// back up, because the system refuses a name with too many links in it.
    fn directory(&self, path: &[u8], matches: &mut Vec<Vec<u8>>, waiting: &mut Vec<Vec<u8>>) {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let Ok(mut directory) = rustix::fs::open(path, flags, Mode::empty()).and_then(Dir::new)
        else {
            return;
        };
        // A file system that ignores case matches the pattern without case too, as ooRexx matches it
        // on macOS (`util.sysfiletree.spec`); each directory asks its own file system.
        let caseless = self.options.caseless
            || !crate::host::case_sensitive(std::path::Path::new(std::ffi::OsStr::from_bytes(
                path,
            )));
        let entries = self.entries(&mut directory, caseless);
        let listed = entries.iter().any(|entry| entry.matches);
        self.named(&mut directory, path, listed, matches);
        let others = waiting.len();
        for entry in entries {
            let mut is_directory = match entry.kind {
                FileType::Directory => Some(true),
                FileType::Symlink | FileType::Unknown => None,
                _ => Some(false),
            };
            let wanted = entry.matches && is_directory.is_none_or(|is| self.wants(is));
            if wanted || is_directory.is_none() {
                let Some(stat) = examine(&directory, &entry.name) else {
                    continue;
                };
                let is = FileType::from_raw_mode(stat.st_mode) == FileType::Directory;
                is_directory = Some(is);
                if entry.matches && self.wants(is) {
                    matches.push(self.shown(path, &entry.name, &stat));
                }
            }
            if self.options.recurse && is_directory == Some(true) {
                waiting.push(full_name(path, &entry.name));
            }
        }
        // The last one is searched next.
        waiting[others..].reverse();
    }

    /// The entry that the pattern names, where it has no wildcard and no entry that the directory lists
    /// matches it: on a file system that ignores case, the pattern names an entry in another case. It is
    /// shown with the name that the directory lists for it, as ooRexx shows it, or as the pattern spells
    /// it where the listing has no entry that is that file.
    fn named(&self, directory: &mut Dir, path: &[u8], listed: bool, matches: &mut Vec<Vec<u8>>) {
        let wildcard = |byte: &u8| matches!(byte, b'*' | b'?' | b'[');
        if listed || self.pattern.to_bytes().iter().any(wildcard) {
            return;
        }
        let Some(stat) = examine(directory, self.pattern) else {
            return;
        };
        if !self.wants(FileType::from_raw_mode(stat.st_mode) == FileType::Directory) {
            return;
        }
        directory.rewind();
        let mut stored = None;
        while let Some(Ok(read)) = directory.read() {
            let name = read.file_name();
            if read.ino() == stat.st_ino && !matches!(name.to_bytes(), b"." | b"..") {
                stored = Some(name.to_owned());
                break;
            }
        }
        let name = stored.as_deref().unwrap_or(self.pattern);
        matches.push(self.shown(path, name, &stat));
    }

    /// The entries of `directory` that match or may have to be searched, in the order that the system has
    /// them in. A name that the system gives twice, because the directory changes while it is read, is
    /// here twice.
    fn entries(&self, directory: &mut Dir, caseless: bool) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Vec::new();
        while let Some(Ok(read)) = directory.read() {
            let name = read.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            let matches = matches(self.pattern, name.to_bytes(), caseless);
            let kind = read.file_type();
            let searched = self.options.recurse
                && matches!(
                    kind,
                    FileType::Directory | FileType::Symlink | FileType::Unknown
                );
            if matches || searched {
                entries.push(Entry {
                    name: name.to_owned(),
                    kind,
                    matches,
                });
            }
        }
        entries
    }

    /// Whether the options ask for directories, or for the other entries (`util.sysfiletree.options`).
    fn wants(&self, directory: bool) -> bool {
        if directory {
            self.options.directories
        } else {
            self.options.files
        }
    }

    /// The entry `name` of the directory `path` as it is stored (`util.sysfiletree.line`).
    fn shown(&self, path: &[u8], name: &CStr, stat: &Stat) -> Vec<u8> {
        let name = full_name(path, name);
        let Some(zone) = &self.zone else {
            return name;
        };
        let mut line = Vec::with_capacity(LINE_START + name.len());
        self.write_line_start(&mut line, zone, stat)
            .expect("a vector takes all bytes");
        line.extend_from_slice(&name);
        line
    }

    /// Writes the fields before the name, each with the two blanks after it.
    fn write_line_start(
        &self,
        line: &mut Vec<u8>,
        zone: &Zone,
        stat: &Stat,
    ) -> std::io::Result<()> {
        let CivilTime {
            year,
            month0,
            day,
            hour,
            minute,
            second,
        } = local_time(zone, stat.st_mtime).unwrap_or(EPOCH);
        let month = month0 + 1;
        let short_year = year.rem_euclid(100);
        if self.options.long_time {
            write!(
                line,
                "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
            )?;
        } else if self.options.editable_time {
            write!(
                line,
                "{short_year:02}/{month:02}/{day:02}/{hour:02}/{minute:02}"
            )?;
        } else {
            let half = if hour < 12 { 'a' } else { 'p' };
            let hour = (hour + 11) % 12 + 1;
            write!(
                line,
                "{month:2}/{day:02}/{short_year:02}  {hour:2}:{minute:02}{half}"
            )?;
        }
        let size = u64::try_from(stat.st_size).unwrap_or(0);
        if self.options.long_size {
            write!(line, "  {size:20}  ")?;
        } else {
            write!(line, "  {:10}  ", size.min(LARGEST_SHOWN))?;
        }
        line.extend_from_slice(&attributes(crate::host::mode_bits(stat.st_mode)));
        line.extend_from_slice(b"  ");
        Ok(())
    }
}

/// More than the fields before the name take.
const LINE_START: usize = 64;

/// The time shown for one that the calendar can't hold.
const EPOCH: CivilTime = CivilTime {
    year: 1970,
    month0: 0,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

/// What the entry `name` of `directory` is, a link followed. One that leads nowhere is described by
/// itself, and an entry that can't be examined is `None` (`util.sysfiletree.deviation.154`).
fn examine(directory: &Dir, name: &CStr) -> Option<Stat> {
    let directory = directory.fd().ok()?;
    statat(directory, name, AtFlags::empty())
        .or_else(|_| statat(directory, name, AtFlags::SYMLINK_NOFOLLOW))
        .ok()
}

/// The full name of the entry `name` of the directory `path`.
fn full_name(path: &[u8], name: &CStr) -> Vec<u8> {
    let name = name.to_bytes();
    let mut full = Vec::with_capacity(path.len() + 1 + name.len());
    full.extend_from_slice(path);
    if !path.ends_with(b"/") {
        full.push(b'/');
    }
    full.extend_from_slice(name);
    full
}

/// The attribute string of a mode (`util.sysfiletree.attr`).
fn attributes(mode: u32) -> [u8; 10] {
    let kind = match mode & 0o170_000 {
        0o040_000 => b'd',
        0o120_000 => b'l',
        0o010_000 => b'p',
        0o020_000 => b'c',
        0o060_000 => b'b',
        0o140_000 => b's',
        _ => b'-',
    };
    let mut shown = *b"-rwxrwxrwx";
    shown[0] = kind;
    for (at, sign) in shown[1..].iter_mut().enumerate() {
        if mode & (0o400 >> at) == 0 {
            *sign = b'-';
        }
    }
    for (at, bit, with, without) in [
        (3, 0o4000, b's', b'S'),
        (6, 0o2000, b's', b'S'),
        (9, 0o1000, b't', b'T'),
    ] {
        if mode & bit != 0 {
            shown[at] = if shown[at] == b'x' { with } else { without };
        }
    }
    shown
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

#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;

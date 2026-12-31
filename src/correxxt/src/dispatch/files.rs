//! `.File`'s `LIBRARY REXX` entry points.
//!
//! The class itself is Rexx (`src/lib/rexx/file.rex`): it keeps `path`
//! and `qualifiedPath`, and every native method here but
//! `correxxt_file_string` is reached as `self~someImpl(qualifiedPath)`. So
//! each one is a function of that path alone, and none of them touches the
//! receiver.

use std::path::{Path, PathBuf};

use correxxt_core::{BehaviourId, Body, Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};

use super::{Cleared, Primitive};
use crate::builtin::datetime::{UNIX_BASE_TIME, zone_offset_micros};
use crate::builtin::rexxutil::timezone::{Zone, program_zone};
use crate::error::Raised;
use crate::paths::os_path;
use crate::{Failure, Interp};

/// What a timestamp getter answers for a file it cannot stat. The Rexx half
/// tests for this exact value and answers `.nil`, so it is a sentinel and not
/// a time.
const MISSING_TIMESTAMP: i64 = -999_999_999_999_999_999;

/// The qualified path an entry point was handed.
fn path_argument(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<PathBuf, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    Ok(os_path(&interp.to_text(value)).to_path_buf())
}

/// `1` or `0`, which is how every `.File` predicate answers.
fn flag(interp: &mut Interp, yes: bool) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(if yes { b"1" } else { b"0" })))
}

/// Whether the running user may reach `path` for `mode`.
///
/// **`stat` is not the question.** A file's mode bits do not say whether *this*
/// user may read it, so this asks `access(2)`, which answers for the caller's
/// own credentials -- measured at uid 1000, a mode-`000` file answers 0 for
/// both where its owner's bits alone would say nothing useful. As root every
/// one of these answers 1 instead, which is a property of the run and not of
/// the code.
fn reachable(path: &Path, write: bool) -> bool {
    #[cfg(unix)]
    {
        use rustix::fs::Access;
        let mode = if write {
            Access::WRITE_OK
        } else {
            Access::READ_OK
        };
        rustix::fs::access(path, mode).is_ok()
    }
    #[cfg(target_family = "wasm")]
    {
        std::fs::File::options()
            .read(!write)
            .write(write)
            .open(path)
            .is_ok()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_DATA, FILE_WRITE_DATA,
        };
        std::fs::OpenOptions::new()
            .access_mode(if write {
                FILE_WRITE_DATA
            } else {
                FILE_READ_DATA
            })
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .is_ok()
    }
}

/// `file_exists`: whether anything is there, following symlinks.
///
/// Measured, a dangling symlink answers `0` here and to every other predicate,
/// which is what `metadata` (rather than `symlink_metadata`) gives.
pub(super) fn exists(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let there = std::fs::metadata(&path).is_ok();
    flag(interp, there)
}

/// `file_isFile`: whether `path` names a regular file.
pub(super) fn is_file(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let yes = std::fs::metadata(&path).is_ok_and(|meta| meta.is_file());
    flag(interp, yes)
}

/// `file_isDirectory`: whether `path` names a directory.
pub(super) fn is_directory(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let yes = std::fs::metadata(&path).is_ok_and(|meta| meta.is_dir());
    flag(interp, yes)
}

/// `file_isHidden`: a name that exists and begins with a dot.
///
/// **The qualified path is what carries the dot.** The Rexx half hands this the
/// qualified spelling, so the test is for `/.` in it -- measured, `.hidden`
/// given as a bare relative name is hidden, and it has no separator of its own
/// to test.
pub(super) fn is_hidden(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let yes = std::fs::metadata(&path).is_ok()
        && path
            .as_os_str()
            .as_encoded_bytes()
            .windows(2)
            .any(|pair| pair == b"/.");
    flag(interp, yes)
}

/// `file_can_read`: whether the running user may read `path`.
pub(super) fn can_read(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let yes = reachable(&path, false);
    flag(interp, yes)
}

/// `file_can_write`: whether the running user may write `path`.
pub(super) fn can_write(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let yes = reachable(&path, true);
    flag(interp, yes)
}

/// `file_length`: the size `stat` reports, and `0` for anything it cannot
/// stat.
///
/// **A directory answers its own size, not `0`** -- measured, 40 and 60 for
/// two of them -- which is where this parts from `Stream`'s `query_size`, whose
/// own doc records that a directory answers `0` there. Reading permission is
/// not needed either: a mode-`000` file still answers 2.
pub(super) fn length(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
    Ok(Some(interp.text_built(size.to_string().into_bytes())))
}

/// `file_list`: the names directly inside `path`, or `.nil` when it is not a
/// directory.
///
/// **Raw `readdir` order, never sorted** (`class.file.list`): `.dot`,
/// `two.txt`, `one.txt`, `nested` for a directory whose `os.listdir` gives
/// exactly that. Dot files and subdirectories are in; `.` and `..` are not,
/// which `read_dir` already handles.
pub(super) fn list(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let Ok(entries) = std::fs::read_dir(&path) else {
        return Ok(Some(ObjRef::NIL));
    };
    let mut slots: Vec<Option<ObjRef>> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().into_encoded_bytes();
        let held = interp.text_built(name);
        // Rooted before the next allocation: the array below allocates, and
        // the names built so far are reachable from nothing until it exists.
        interp.roots.activity_mut().push_temp(held);
        slots.push(Some(held));
    }
    Ok(Some(
        interp.alloc_charged(BehaviourId::ARRAY, Body::array(slots)),
    ))
}

/// One file timestamp as the Rexx half wants it: microseconds of **local**
/// civil time since year 1, or [`MISSING_TIMESTAMP`].
fn stamp(interp: &mut Interp, path: &Path, accessed: bool) -> Result<Option<ObjRef>, Failure> {
    let read = std::fs::metadata(path).and_then(|meta| {
        if accessed {
            meta.accessed()
        } else {
            meta.modified()
        }
    });
    let answer = match read {
        Ok(time) => local_base_time(&program_zone(interp), time),
        Err(_) => MISSING_TIMESTAMP,
    };
    Ok(Some(interp.text_built(answer.to_string().into_bytes())))
}

/// A `SystemTime` as civil microseconds since year 1, local to `zone`.
///
/// **At the offset in force at that instant**, not the one in force now:
/// measured, a March stamp and a November stamp both encode `+3600` here, and
/// a summer reading of the same file would be an hour out if today's offset
/// were used.
fn local_base_time(zone: &Zone, time: std::time::SystemTime) -> i64 {
    let unix_micros = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_micros()).unwrap_or(i64::MAX),
    };
    let utc = UNIX_BASE_TIME + unix_micros;
    utc + zone_offset_micros(zone, utc)
}

/// The `SystemTime` a local civil basetime names -- [`local_base_time`]
/// inverted.
///
/// **One refinement, because the offset depends on the instant it is solving
/// for.** The first guess reads the zone at the local reading itself, which is
/// off by the offset; re-reading it at the resulting instant settles every
/// case except the hour a DST jump repeats, where either reading is a real
/// local time.
fn system_time_of(zone: &Zone, base_time: i64) -> std::time::SystemTime {
    let mut utc = base_time - zone_offset_micros(zone, base_time);
    utc = base_time - zone_offset_micros(zone, utc);
    let unix_micros = utc - UNIX_BASE_TIME;
    let magnitude = std::time::Duration::from_micros(unix_micros.unsigned_abs());
    if unix_micros >= 0 {
        std::time::UNIX_EPOCH + magnitude
    } else {
        std::time::UNIX_EPOCH - magnitude
    }
}

/// `file_get_last_modified`.
pub(super) fn get_last_modified(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    stamp(interp, &path, false)
}

/// `file_get_last_accessed`.
pub(super) fn get_last_accessed(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    stamp(interp, &path, true)
}

/// The basetime a timestamp setter was handed as its second argument.
fn base_time_argument(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<i64, Failure> {
    let Some(value) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    // The Rexx half hands over the string value of what `fullDate` answered;
    // what is not a whole number in the range of an `i64` raises 88.907
    // naming argument 2 (r[class.file.lastmodified-set]).
    let number = match value.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => Number::parse_bytes(&interp.to_text(value)).and_then(|n| n.int64_value(DIGITS64)),
    };
    number.ok_or_else(|| {
        let found = interp.to_text(value).into_owned();
        Raised::native_argument_outside_range(2, i64::MIN.into(), i64::MAX.into(), &found).into()
    })
}

/// Which of a file's two stamps a write is setting.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stamp {
    Modified,
    Accessed,
}

/// Sets one stamp and leaves the other alone, through `utimensat` with
/// `UTIME_OMIT`.
///
/// **The file is not opened.** A read-only file's stamp is still the owner's to
/// set, answering `1` (`class.file.lastmodified-set`), which an implementation
/// going through an open writable handle could not do.
#[cfg(unix)]
fn set_one_stamp(zone: &Zone, path: &Path, when: i64, which: Stamp) -> bool {
    let target = system_time_of(zone, when);
    let spec = match target.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => rustix::fs::Timespec {
            tv_sec: i64::try_from(since.as_secs()).expect("from microseconds in an i64"),
            tv_nsec: i64::from(since.subsec_nanos()),
        },
        // Before the epoch: one second earlier plus the remainder forward,
        // because `tv_nsec` is never negative.
        Err(before) => {
            let gap = before.duration();
            let (seconds, nanos) = match gap.subsec_nanos() {
                0 => (
                    -i64::try_from(gap.as_secs()).expect("from microseconds in an i64"),
                    0,
                ),
                nanos => (
                    -i64::try_from(gap.as_secs()).expect("from microseconds in an i64") - 1,
                    1_000_000_000 - i64::from(nanos),
                ),
            };
            rustix::fs::Timespec {
                tv_sec: seconds,
                tv_nsec: nanos,
            }
        }
    };
    let omit = rustix::fs::Timespec {
        tv_sec: 0,
        tv_nsec: rustix::fs::UTIME_OMIT,
    };
    let times = match which {
        Stamp::Modified => rustix::fs::Timestamps {
            last_access: omit,
            last_modification: spec,
        },
        Stamp::Accessed => rustix::fs::Timestamps {
            last_access: spec,
            last_modification: omit,
        },
    };
    rustix::fs::utimensat(rustix::fs::CWD, path, &times, rustix::fs::AtFlags::empty()).is_ok()
}

#[cfg(target_family = "wasm")]
fn set_one_stamp(zone: &Zone, path: &Path, when: i64, which: Stamp) -> bool {
    let times = std::fs::FileTimes::new();
    let times = match which {
        Stamp::Modified => times.set_modified(system_time_of(zone, when)),
        Stamp::Accessed => times.set_accessed(system_time_of(zone, when)),
    };
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_times(times))
        .is_ok()
}

#[cfg(windows)]
fn set_one_stamp(zone: &Zone, path: &Path, when: i64, which: Stamp) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
    };
    let times = std::fs::FileTimes::new();
    let times = match which {
        Stamp::Modified => times.set_modified(system_time_of(zone, when)),
        Stamp::Accessed => times.set_accessed(system_time_of(zone, when)),
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .and_then(|file| file.set_times(times))
        .is_ok()
}

/// `file_set_last_modified`: the modification stamp, leaving the access stamp
/// alone, and the access setter leaves the modification stamp alone
/// (`class.file.lastmodified-set`, `class.file.lastaccessed-set`), which is why
/// this is `set_file_mtime` and not `set_file_times`.
pub(super) fn set_last_modified(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let when = base_time_argument(interp, args)?;
    let done = set_one_stamp(&program_zone(interp), &path, when, Stamp::Modified);
    flag(interp, done)
}

/// `file_set_last_accessed`: the access stamp, leaving the modification stamp
/// alone.
pub(super) fn set_last_accessed(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let when = base_time_argument(interp, args)?;
    let done = set_one_stamp(&program_zone(interp), &path, when, Stamp::Accessed);
    flag(interp, done)
}

/// `file_make_dir`: the one directory, never its parents.
///
/// Measured: `0` when a parent is missing and `0` over a name that already
/// exists, which is what makes `makeDirs` recurse (r[class.file.makedir]).
pub(super) fn make_dir(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let made = std::fs::create_dir(&path).is_ok();
    flag(interp, made)
}

/// `file_delete_file`.
///
/// **The write check is on the file, not on its directory**, which is what file
/// deletion asks (`class.file.delete`) -- unlike `unlink(2)`, whose permission
/// lives on the parent. A symbolic link is exempt from the check and is removed
/// whatever it names, even when nothing is there.
pub(super) fn delete_file(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let is_link = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink());
    if !is_link && !reachable(&path, true) {
        return flag(interp, false);
    }
    let gone = std::fs::remove_file(&path).is_ok();
    flag(interp, gone)
}

/// `file_delete_directory`: the directory itself, never its contents --
/// measured, a non-empty one answers `0`. The Rexx half sends this when the
/// receiver's `isDirectory` answers true, which a subclass may do for a plain
/// file, and then anything that is not a directory is removed as a file is.
pub(super) fn delete_directory(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    let is_directory = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir());
    let gone = if is_directory {
        std::fs::remove_dir(&path).is_ok()
    } else {
        std::fs::remove_file(&path).is_ok()
    };
    flag(interp, gone)
}

/// `file_rename`: refuses a same-path rename and an existing target before it
/// asks the file system, because `rename(2)` would answer success for the first
/// and replace the second, where `~renameTo` answers `0` to both
/// (`class.file.renameto`). The one target left to the file system is a
/// directory taking the place of a directory, which `rename(2)` replaces when
/// it is empty and refuses otherwise, as it does a target inside the receiver.
/// Windows makes all of these decisions itself, and there a rename to the
/// receiver's own path succeeds (`class.file.renameto.windows`).
pub(super) fn rename(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let from = path_argument(interp, args)?;
    let Some(value) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    let to = os_path(&interp.to_text(value)).to_path_buf();
    #[cfg(windows)]
    let moved = crate::host::move_file(&from, &to).is_ok();
    #[cfg(not(windows))]
    let moved = {
        if from == to {
            return flag(interp, false);
        }
        if let Ok(target) = std::fs::symlink_metadata(&to) {
            let directory_onto_directory = target.is_dir()
                && std::fs::symlink_metadata(&from).is_ok_and(|source| source.is_dir());
            if !directory_onto_directory {
                return flag(interp, false);
            }
        }
        std::fs::rename(&from, &to).is_ok()
    };
    flag(interp, moved)
}

/// Rewrites `path`'s write bits, for `file_set_read_only` and
/// `file_set_writable`: the owner's write bit is set where `writable`, and all
/// three write bits are cleared otherwise; a symbolic link is followed
/// (`r[class.file.permissions.owner]`). Answers **nothing**:
/// measured, `say f~setReadOnly` is 91.999 and the side effect happens anyway.
fn write_bits(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    writable: bool,
) -> Result<Option<ObjRef>, Failure> {
    let path = path_argument(interp, args)?;
    #[cfg(unix)]
    unix_write_bits(&path, writable);
    #[cfg(not(unix))]
    if let Ok(meta) = std::fs::metadata(&path) {
        let mut permissions = meta.permissions();
        permissions.set_readonly(!writable);
        let _ = std::fs::set_permissions(&path, permissions);
    }
    let _ = interp;
    Ok(None)
}

/// `mode` with the owner's write bit set where `writable`, and its three write
/// bits cleared otherwise.
#[cfg(unix)]
fn with_write_bits(mode: rustix::fs::RawMode, writable: bool) -> rustix::fs::RawMode {
    // The owner's bit alone, so that no change gives anyone else write;
    // clearing takes all three, whatever the umask.
    if writable {
        mode | 0o200
    } else {
        mode & !0o222
    }
}

/// [`write_bits`] on Linux: the mode is read from, and written through, one
/// open file, so a symbolic link swapped between the two cannot have one
/// file's mode written to another
/// (`r[class.file.permissions.owner.deviation.311]`). An `O_PATH` open needs no
/// permission on the file, blocks on no FIFO and starts no device, and the
/// change goes through the name `/proc` gives its descriptor, since `fchmod`
/// refuses such a descriptor.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn unix_write_bits(path: &std::path::Path, writable: bool) {
    use rustix::fs::{Mode, OFlags};
    use std::os::fd::AsRawFd as _;
    let Ok(file) = rustix::fs::open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) else {
        return;
    };
    let Ok(stat) = rustix::fs::fstat(&file) else {
        return;
    };
    let mode = with_write_bits(stat.st_mode & 0o7777, writable);
    // correxxt does not run without `/proc`, neither as `rexx` nor in a host
    // of the C API, so the name is there to change the mode through.
    let _ = rustix::fs::chmod(
        format!("/proc/self/fd/{}", file.as_raw_fd()),
        Mode::from_raw_mode(mode),
    );
}

/// [`write_bits`] on other Unix-like systems: the mode is read from, and
/// written through, one open file, as on Linux. With no `O_PATH` the file is
/// opened for reading, or else for writing, without blocking and without
/// becoming a controlling terminal; a file or directory that the user may
/// neither read nor write cannot be opened, and keeps its mode. Only a regular
/// file, a directory or a FIFO is opened, since opening a device can act on
/// it, as a serial line's does; a device keeps its mode.
#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
fn unix_write_bits(path: &std::path::Path, writable: bool) {
    use rustix::fs::{FileType, Mode, OFlags};
    let openable = |mode| {
        matches!(
            FileType::from_raw_mode(mode),
            FileType::RegularFile | FileType::Directory | FileType::Fifo
        )
    };
    // A look before the open keeps a device that the path names from being
    // opened; the type is checked again on what was opened.
    match rustix::fs::stat(path) {
        Ok(stat) if openable(stat.st_mode) => {}
        _ => return,
    }
    let open = |access: OFlags| {
        rustix::fs::open(
            path,
            access | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
    };
    let Ok(file) = open(OFlags::RDONLY).or_else(|_| open(OFlags::WRONLY)) else {
        return;
    };
    let Ok(stat) = rustix::fs::fstat(&file) else {
        return;
    };
    if !openable(stat.st_mode) {
        return;
    }
    let mode = with_write_bits(stat.st_mode & 0o7777, writable);
    let _ = rustix::fs::fchmod(&file, Mode::from_raw_mode(mode));
}

/// `file_set_read_only`.
pub(super) fn set_read_only(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_bits(interp, args, false)
}

/// `file_set_writable`.
pub(super) fn set_writable(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    write_bits(interp, args, true)
}

/// `file_separator`: the file system's name separator.
pub(super) fn native_file_separator(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text_built(DIRECTORY_SEPARATOR.to_vec())))
}

/// `file_path_separator`: the separator between the entries of a search path.
pub(super) fn native_file_path_separator(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text_built(PATH_SEPARATOR.to_vec())))
}

/// `correxxt_file_line_end`: the line end that `writeLines` writes, that of the system and not a
/// replaced `.endOfLine` (`env.objects.line-end.windows`).
pub(super) fn line_end(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    Ok(Some(interp.text(crate::version::LINE_END)))
}

/// What separates the directories of a path on this system (`class.file.separators`).
pub(crate) const DIRECTORY_SEPARATOR: &[u8] = if cfg!(windows) { b"\\" } else { b"/" };

/// What separates the paths of a list of them on this system (`class.file.separators`).
pub(crate) const PATH_SEPARATOR: &[u8] = if cfg!(windows) { b";" } else { b":" };

/// `file_case_sensitive`: whether the file system that holds the root tells names apart by their
/// case (`class.file.iscasesensitive.class-side`).
pub(super) fn case_sensitive(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    flag(interp, root_case_sensitive())
}

/// Whether the file system that holds the root tells names apart by their case.
pub(crate) fn root_case_sensitive() -> bool {
    crate::host::case_sensitive(std::path::Path::new(if cfg!(windows) {
        "C:\\"
    } else {
        "/"
    }))
}

/// Whether the file system that holds `path`, or the deepest directory of it that exists, tells
/// names apart by their case (`class.file.iscasesensitive`).
fn path_case_sensitive(path: &[u8]) -> bool {
    if !crate::host::CASE_VARIES {
        return root_case_sensitive();
    }
    let mut held = Some(crate::paths::os_path(path));
    while let Some(here) = held {
        if here.as_os_str().is_empty() {
            break;
        }
        if std::fs::symlink_metadata(here).is_ok() {
            return crate::host::case_sensitive(here);
        }
        held = here.parent();
    }
    root_case_sensitive()
}

/// `this_file_case_sensitive`: the same question of the path argument 1 names, a `File`'s absolute
/// path.
pub(super) fn this_file_case_sensitive(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let path = match args.first().copied().flatten() {
        Some(value) => interp.to_text(value).into_owned(),
        None => Vec::new(),
    };
    flag(interp, path_case_sensitive(&path))
}

/// `file_list_roots`: the roots this platform has, each as a string the Rexx
/// half does **not** wrap -- measured, `listRoots[1]~class~id` is `String`
/// where `temporaryPath` answers a `File`.
pub(super) fn list_roots(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let mut roots = Vec::new();
    for name in root_names() {
        let root = interp.text_built(name);
        interp.roots.activity_mut().push_temp(root);
        roots.push(Some(root));
    }
    Ok(Some(
        interp.alloc_charged(BehaviourId::ARRAY, Body::array(roots)),
    ))
}

/// The roots of the file systems: `/` on a Unix-like system, and on Windows the root of each drive
/// that the system lists, as `C:\\` (`class.file.windows`).
fn root_names() -> Vec<Vec<u8>> {
    #[cfg(windows)]
    {
        crate::host::drive_letters()
            .into_iter()
            .map(|letter| vec![letter, b':', b'\\'])
            .collect()
    }
    #[cfg(not(windows))]
    vec![b"/".to_vec()]
}

/// `file_temporary_path`: a string the Rexx half wraps in a `File`.
///
/// Read from the interpreter's own environment rather than the process's, so a
/// `SETLOCAL`'d `TMPDIR` is what a program sees.
pub(super) fn temporary_path(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let named = interp
        .env_get(b"TMPDIR")
        .filter(|value| !value.is_empty())
        .map(<[u8]>::to_vec);
    Ok(Some(match named {
        Some(value) => interp.text_built(value),
        None => interp.text(b"/tmp"),
    }))
}

/// `file_search_path_impl`: the first directory of `pathList` holding `file`,
/// joined, or `.nil`.
///
/// `file` is read as a string argument, so an object answers by its
/// `makeString` and `.nil` is 88.909. A `file` that begins with a slash is the
/// absolute path of the file and is answered whatever the directories. A
/// relative directory is relative to the interpreter's current directory, and
/// the answer is absolute.
pub(super) fn search_path_impl(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(wanted) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let Some(wanted) = interp.blamed_string_conversion(wanted)? else {
        return Err(Raised::native_argument_needs_a_string_value(1).into());
    };
    let wanted = interp.to_text(wanted).into_owned();
    let Some(value) = args.get(1).copied().flatten() else {
        return Err(Raised::missing_method_argument(2).into());
    };
    let list = interp.to_text(value).into_owned();
    let is_file = |path: &[u8]| std::fs::metadata(os_path(path)).is_ok_and(|meta| meta.is_file());
    if wanted.first() == Some(&b'/') {
        return Ok(Some(if is_file(&wanted) {
            interp.text_built(wanted)
        } else {
            ObjRef::NIL
        }));
    }
    for directory in list
        .split(|byte| *byte == b':')
        .filter(|part| !part.is_empty())
    {
        let trimmed = directory.len()
            - directory
                .iter()
                .rev()
                .take_while(|byte| **byte == b'/')
                .count();
        let mut candidate = directory[..trimmed].to_vec();
        candidate.push(b'/');
        candidate.extend_from_slice(&wanted);
        if candidate.first() != Some(&b'/') {
            candidate = crate::builtin::platform::qualify_name(interp, &candidate);
        }
        if is_file(&candidate) {
            return Ok(Some(interp.text_built(candidate)));
        }
    }
    Ok(Some(ObjRef::NIL))
}

/// `file_qualify`: the absolute spelling of `path`, against the interpreter's
/// own current directory, by [`crate::builtin::platform::qualify_name`].
///
/// **Lexical** (`class.file.absolute`), but for the stored spelling that Windows gives each part
/// that exists (`class.file.windows`): `a/b/../c.txt` answers
/// `<cwd>/a/c.txt` although no such directory exists, so nothing here resolves
/// a symlink or asks the file system anything.
///
/// This is the entry point the rest of the class waits on: `init` qualifies
/// eagerly, so without it `.File~new` builds nothing at all.
pub(super) fn qualify(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    let path = interp.to_text(value).into_owned();
    let qualified = crate::builtin::platform::qualify_name(interp, &path);
    // The parts that name entries are spelled as stored, as ooRexx answers (`class.file.windows`).
    #[cfg(windows)]
    let qualified = crate::paths::with_stored_spelling(&qualified, crate::host::stored_name);
    Ok(Some(interp.text_built(qualified)))
}

/// `correxxt_file_string`: argument 1 as a plain string when it is a string,
/// and `.nil` when it is any other object. A number is a string, and an
/// instance of a subclass of `String` is read by its own characters
/// (r[class.index.string], r[class.file.deviation.109]). Nothing is sent to
/// the argument: the Rexx half sends `request` with `STRING` itself where a
/// rule reads an object as a string argument (r[class.file.string-args]), and
/// asks this again of the answer.
pub(super) fn string_or_nil(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    if let Some(bytes) = super::string::subclass_text(interp, value) {
        let bytes = bytes.to_vec();
        return Ok(Some(interp.text_built(bytes)));
    }
    let plain = matches!(
        interp.receiver_kind(value),
        Ok(Primitive::String | Primitive::SmallInt)
    );
    Ok(Some(if plain { value } else { ObjRef::NIL }))
}

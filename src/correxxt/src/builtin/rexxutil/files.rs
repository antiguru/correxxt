//! The `REXXUTIL` routines over files and search paths.

use correxxt_core::ObjRef;
use rustix::fs::{AtFlags, FileType, Timespec, Timestamps};
use rustix::io::Errno;

use super::{answer, c_string, check_arity, optional_text, path_argument, scan_triple};
use crate::builtin::civil;
use crate::error::Raised;
use crate::{Failure, Interp};

mod copies;

/// The type of whatever `path` names, following a symbolic link.
fn file_type(path: &[u8]) -> Option<FileType> {
    let stat = rustix::fs::stat(path).ok()?;
    Some(FileType::from_raw_mode(stat.st_mode))
}

/// A whole second, as `utime` sets it.
fn whole_second(seconds: i64) -> Timespec {
    Timespec {
        tv_sec: seconds,
        tv_nsec: 0,
    }
}

/// Copies the file `from` to `to` (`util.sysfilecopy.*`): 0, or the system's number of the error. Both
/// are full names, as [`path_argument`] answers them; an empty one names nothing. Where `halted` answers
/// true, a halt has ended the copy.
fn copy_file(from: &[u8], to: &[u8], halted: &mut dyn FnMut() -> bool) -> i32 {
    match copies::copy(from, to, halted) {
        Ok(()) => 0,
        Err(errno) => errno.raw_os_error(),
    }
}

/// `SysFileCopy(from, to)`.
pub(crate) fn file_copy(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let from = path_argument(interp, args, 1)?;
    let to = path_argument(interp, args, 2)?;
    if waits(&from) || waits(&to) {
        return crate::builtin::apart::run_until_halted(
            interp,
            move |halted| copy_file(&from, &to, halted),
            |interp, code| Ok(answer(interp, code.into())),
        );
    }
    let long = holds_a_megabyte(&from);
    apart_where(interp, long, move || copy_file(&from, &to, &mut || false))
}

/// Whether a copy from or to `path` can wait for another program or for a key: it is a named pipe or
/// a character device, such as a terminal.
fn waits(path: &[u8]) -> bool {
    matches!(
        file_type(path),
        Some(FileType::Fifo | FileType::CharacterDevice)
    )
}

/// Whether the file `path` holds a megabyte or more, for its copy or move to run on a pool thread,
/// so that the other activities run meanwhile (`r[util.sysfilecopy.apart]`).
fn holds_a_megabyte(path: &[u8]) -> bool {
    rustix::fs::stat(path).is_ok_and(|stat| stat.st_size >= 1 << 20)
}

/// The answer of `work`, a copy or move: run on a pool thread where `long`.
fn apart_where(
    interp: &mut Interp,
    long: bool,
    work: impl FnOnce() -> i32 + Send + 'static,
) -> Result<ObjRef, Failure> {
    if long {
        return crate::builtin::apart::run(interp, work, |interp, code| {
            Ok(answer(interp, code.into()))
        });
    }
    let code = work();
    Ok(answer(interp, code.into()))
}

/// `SysFileMove(from, to)`.
pub(crate) fn file_move(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let from = path_argument(interp, args, 1)?;
    let to = path_argument(interp, args, 2)?;
    let long = holds_a_megabyte(&from);
    apart_where(interp, long, move || move_file(&from, &to))
}

/// Gives the entry `from` the name `to` (`util.sysfilemove.*`): 0, or the system's number of the error.
fn move_file(from: &[u8], to: &[u8]) -> i32 {
    match copies::rename(from, to) {
        Ok(()) => 0,
        Err(Errno::XDEV) => move_across(from, to),
        Err(errno) => errno.raw_os_error(),
    }
}

/// The move of `from` to `to` where the system has answered that the two are on different file systems.
/// [`move_file`] has made its own checks by then. -1 when `to` is complete but `from` can't be removed.
fn move_across(from: &[u8], to: &[u8]) -> i32 {
    match copies::carry(from, to) {
        Ok(source) if copies::remove(from, &source).is_ok() => 0,
        Ok(_) => -1,
        Err(errno) => errno.raw_os_error(),
    }
}

/// `SysIsFileDirectory(name)`: whether it names a directory, a link to one
/// included.
pub(crate) fn is_file_directory(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let found = file_type(&path) == Some(FileType::Directory);
    Ok(answer(interp, i64::from(found)))
}

/// `SysIsFileLink(name)`: whether the name itself is a symbolic link. The
/// name is qualified first, which keeps a trailing `/`, so `lstat` reads the
/// directory a link names rather than the link (`r[util.sysisfilelink.answer]`).
pub(crate) fn is_file_link(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let found = rustix::fs::lstat(path.as_slice())
        .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Symlink);
    Ok(answer(interp, i64::from(found)))
}

/// A local time: the full year, the month from 0, and the rest as read.
#[derive(Clone, Copy)]
pub(crate) struct CivilTime {
    pub(crate) year: i64,
    pub(crate) month0: i64,
    pub(crate) day: i64,
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
}

pub(crate) use super::timezone::{Zone, program_zone};

/// The local time type `zone` has in force at `seconds` since the epoch.
fn zone_type(zone: &Zone, seconds: i64) -> Option<tz::LocalTimeType> {
    zone.at(seconds)
}

/// The local time in `zone` at `seconds` since the epoch.
pub(crate) fn local_time(zone: &Zone, seconds: i64) -> Option<CivilTime> {
    let offset = i64::from(zone_type(zone, seconds)?.ut_offset());
    let at = civil::from_seconds(seconds.checked_add(offset)?)?;
    Some(CivilTime {
        year: at.year,
        month0: at.month - 1,
        day: at.day,
        hour: at.hour,
        minute: at.minute,
        second: at.second,
    })
}

/// The seconds since the epoch of the local time `fields` in `zone`: fields past their range carry
/// into the next, and a reading the zone repeats is its earlier instant. A
/// reading the zone skips is taken at whichever of the two offsets around it
/// lands it in a local time type flagged daylight saving: the offset before the
/// skip in most zones, the one after it where the zone flags winter time as
/// daylight saving (`Europe/Dublin`). `-1` where the result is outside what the
/// calendar holds.
fn make_time(zone: &Zone, fields: CivilTime) -> i64 {
    let months = fields.year * 12 + fields.month0;
    let seconds =
        (fields.day - 1) * 86_400 + fields.hour * 3_600 + fields.minute * 60 + fields.second;
    let Some(local) = civil::seconds_after_month(months, seconds) else {
        return -1;
    };
    // The offsets a day either side: a reading a transition repeats or skips
    // lies between them.
    let offsets = [local - 86_400, local + 86_400]
        .map(|around| zone_type(zone, around).map(|found| i64::from(found.ut_offset())));
    let [Some(before), Some(after)] = offsets else {
        return -1;
    };
    let candidates = [local - before, local - after];
    let reads_back = |at: i64| {
        zone_type(zone, at).is_some_and(|found| i64::from(found.ut_offset()) == local - at)
    };
    if let Some(at) = candidates.into_iter().filter(|at| reads_back(*at)).min() {
        return at;
    }
    let daylight = |at: i64| zone_type(zone, at).is_some_and(|found| found.is_dst());
    match candidates.map(daylight) {
        [false, true] => candidates[1],
        _ => candidates[0],
    }
}

/// `SysGetFileDateTime(name [, selector])`: the local time of the last write,
/// or with a selector starting `A` the last access, as
/// `YYYY-MM-DD HH:MM:SS` with the year space-padded to four. `-1` where the
/// name does not resolve.
pub(crate) fn get_file_date_time(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let path = path_argument(interp, args, 1)?;
    let access = match optional_text(interp, args, 2)? {
        None => false,
        Some(text) => {
            let selector = c_string(&text);
            match selector.first().map(u8::to_ascii_uppercase) {
                Some(b'A') => true,
                Some(b'W') => false,
                _ => {
                    return Err(Raised::invalid_routine_option(
                        "SysGetFileDateTime",
                        "time selector",
                        "'A' or 'W'",
                        selector,
                    )
                    .into());
                }
            }
        }
    };
    let Ok(stat) = rustix::fs::stat(path.as_slice()) else {
        return Ok(answer(interp, -1));
    };
    let seconds = if access { stat.st_atime } else { stat.st_mtime };
    let Some(at) = local_time(&program_zone(interp), seconds) else {
        return Ok(answer(interp, -1));
    };
    let text = format!(
        "{:4}-{:02}-{:02} {:02}:{:02}:{:02}",
        at.year,
        at.month0 + 1,
        at.day,
        at.hour,
        at.minute,
        at.second
    );
    Ok(interp.text_built(text.into_bytes()))
}

/// `SysSetFileDateTime(name [, date] [, time])`: the last-write time set to
/// the local `date` (`YYYY-MM-DD`) and `time` (`HH:MM:SS`), either one
/// omitted keeping that half of the current value, both omitted meaning now.
/// The access time stays, to the second. `0`, or `-1` where the name does not
/// resolve, a given half does not scan, or the update fails.
pub(crate) fn set_file_date_time(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 3)?;
    let path = path_argument(interp, args, 1)?;
    let date = optional_text(interp, args, 2)?;
    let time = optional_text(interp, args, 3)?;
    let Ok(stat) = rustix::fs::stat(path.as_slice()) else {
        return Ok(answer(interp, -1));
    };
    let modified = if date.is_none() && time.is_none() {
        interp
            .wall_now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            })
    } else {
        let zone = program_zone(interp);
        let Some(mut fields) = local_time(&zone, stat.st_mtime) else {
            return Ok(answer(interp, -1));
        };
        if let Some(date) = date {
            let Some([year, month, day]) = scan_triple(c_string(&date), b'-', [4, 2, 2]) else {
                return Ok(answer(interp, -1));
            };
            (fields.year, fields.month0, fields.day) = (year, month - 1, day);
        }
        if let Some(time) = time {
            let Some([hour, minute, second]) = scan_triple(c_string(&time), b':', [2, 2, 2]) else {
                return Ok(answer(interp, -1));
            };
            (fields.hour, fields.minute, fields.second) = (hour, minute, second);
        }
        make_time(&zone, fields)
    };
    let times = Timestamps {
        last_access: whole_second(stat.st_atime),
        last_modification: whole_second(modified),
    };
    let set = rustix::fs::utimensat(rustix::fs::CWD, path.as_slice(), &times, AtFlags::empty());
    Ok(answer(interp, if set.is_ok() { 0 } else { -1 }))
}

#[cfg(test)]
mod tests;

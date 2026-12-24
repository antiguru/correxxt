//! The names that `SysGettzname1` and `SysGettzname2` answer.

use std::fs::OpenOptions;
use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;

use crate::paths::os_path;

/// The file with the zone of the system.
const LOCAL_ZONE: &[u8] = b"/etc/localtime";

/// Where the names of zones are files, unless `TZDIR` says otherwise.
const ZONES: &[u8] = b"/usr/share/zoneinfo";

/// More bytes than any file of a zone has. A longer file is none.
const LONGEST_FILE: u64 = 1 << 20;

/// The fewest characters of a name in a rule.
const SHORTEST_NAME: usize = 3;

/// The names of the time zone `tz`, a value of `TZ`, for standard time and for daylight saving time
/// (`rxunixsys.sysgettzname1.answer`, `rxunixsys.sysgettzname2.answer`). `tz` is `None` where `TZ` isn't
/// set, and `tzdir` is the value of `TZDIR`.
pub(super) fn names(tz: Option<&[u8]>, tzdir: Option<&[u8]>) -> (Vec<u8>, Vec<u8>) {
    let utc = || (b"UTC".to_vec(), b"UTC".to_vec());
    let Some(value) = tz else {
        return names_in_file(LOCAL_ZONE).unwrap_or_else(utc);
    };
    let value = value.strip_prefix(b":").unwrap_or(value);
    if value.is_empty() {
        return utc();
    }
    let file = if value.starts_with(b"/") {
        value.to_vec()
    } else {
        let directory = tzdir.filter(|tzdir| !tzdir.is_empty()).unwrap_or(ZONES);
        [directory, value].join(&b'/')
    };
    names_in_file(&file).unwrap_or_else(|| {
        let (standard, daylight) = names_in_rule(value);
        (standard.to_vec(), daylight.to_vec())
    })
}

/// The names in the zone file `name`: of the latest change to standard time and of the latest to daylight
/// saving time. `None` when it is no zone file.
fn names_in_file(name: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    // A fifo would wait for a writer, and what is no file might never end.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(os_path(name))
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LONGEST_FILE {
        return None;
    }
    let mut data = Vec::with_capacity(usize::try_from(metadata.len()).ok()? + 1);
    file.take(LONGEST_FILE).read_to_end(&mut data).ok()?;
    let zone = tz::TimeZone::from_tz_data(&data).ok()?;
    let zone = zone.as_ref();
    let kinds = zone.local_time_types();
    let latest = |daylight| {
        let mut changes = zone.transitions().iter().rev();
        changes
            .find_map(|change| {
                kinds
                    .get(change.local_time_type_index())
                    .filter(|kind| kind.is_dst() == daylight)
            })
            .map(|kind| kind.time_zone_designation().as_bytes().to_vec())
    };
    let standard = match latest(false) {
        Some(name) => name,
        None => kinds.first()?.time_zone_designation().as_bytes().to_vec(),
    };
    let daylight = latest(true).unwrap_or_else(|| standard.clone());
    Some((standard, daylight))
}

/// The names in a rule as POSIX has it. Where the value stops being one, a name that hasn't been read is
/// empty.
fn names_in_rule(rule: &[u8]) -> (&[u8], &[u8]) {
    let Some((standard, rest)) = read_name(rule) else {
        return (b"", b"");
    };
    let daylight = match skip_offset(rest) {
        Some(b"") => standard,
        Some(rest) => read_name(rest).map_or(b"".as_slice(), |(daylight, _)| daylight),
        None => b"",
    };
    (standard, daylight)
}

/// The name at the start of `rule` and what follows it: letters, or letters, digits and signs between `<`
/// and `>`.
fn read_name(rule: &[u8]) -> Option<(&[u8], &[u8])> {
    let (name, rest) = match rule.strip_prefix(b"<") {
        Some(quoted) => {
            let (name, rest) = split_while(quoted, |byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-')
            });
            (name, rest.strip_prefix(b">")?)
        }
        None => split_while(rule, |byte| byte.is_ascii_alphabetic()),
    };
    (name.len() >= SHORTEST_NAME).then_some((name, rest))
}

/// What follows the offset at the start of `rule`: a sign or none, then hours, and minutes and seconds
/// each after a colon.
fn skip_offset(rule: &[u8]) -> Option<&[u8]> {
    let mut rest = match rule {
        [b'+' | b'-', rest @ ..] => skip_number(rest)?,
        _ => skip_number(rule)?,
    };
    for _ in ["minutes", "seconds"] {
        if let Some(number) = rest.strip_prefix(b":") {
            rest = skip_number(number)?;
        }
    }
    Some(rest)
}

fn skip_number(text: &[u8]) -> Option<&[u8]> {
    let (number, rest) = split_while(text, |byte| byte.is_ascii_digit());
    (!number.is_empty()).then_some(rest)
}

fn split_while(text: &[u8], belongs: impl Fn(u8) -> bool) -> (&[u8], &[u8]) {
    let end = text
        .iter()
        .position(|byte| !belongs(*byte))
        .unwrap_or(text.len());
    text.split_at(end)
}

#[cfg(test)]
#[path = "tzname_tests.rs"]
mod tests;

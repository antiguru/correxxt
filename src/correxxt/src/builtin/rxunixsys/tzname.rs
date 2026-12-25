//! The names that `SysGettzname1` and `SysGettzname2` answer.

use crate::builtin::rexxutil::timezone::{Named, named, read_name, read_offset};

/// The names of the time zone `tz`, a value of `TZ`, for standard time and for daylight saving time
/// (`rxunixsys.sysgettzname1.answer`, `rxunixsys.sysgettzname2.answer`). `tz` is `None` where `TZ` isn't
/// set, and `tzdir` is the value of `TZDIR`.
pub(super) fn names(tz: Option<&[u8]>, tzdir: Option<&[u8]>) -> (Vec<u8>, Vec<u8>) {
    let utc = || (b"UTC".to_vec(), b"UTC".to_vec());
    match named(tz, tzdir) {
        Named::File(zone) => names_in_zone(&zone).unwrap_or_else(utc),
        Named::Rule(rule) => {
            let (standard, daylight) = names_in_rule(rule);
            (standard.to_vec(), daylight.to_vec())
        }
        Named::Utc | Named::Host(_) => utc(),
    }
}

/// The names in the file of a zone: of the latest change to standard time and of the latest to daylight
/// saving time. `None` when it names no kind of time.
fn names_in_zone(zone: &tz::TimeZone) -> Option<(Vec<u8>, Vec<u8>)> {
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
    let daylight = match read_offset(rest) {
        Some((_, b"")) => standard,
        Some((_, rest)) => read_name(rest).map_or(b"".as_slice(), |(daylight, _)| daylight),
        None => b"",
    };
    (standard, daylight)
}

#[cfg(test)]
#[path = "tzname_tests.rs"]
mod tests;

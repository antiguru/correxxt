//! The time zone that a value of `TZ` names, as DATE and TIME, the times of files and the names of
//! zones read it.

use std::ffi::OsString;
#[cfg(unix)]
use std::fs::OpenOptions;
#[cfg(unix)]
use std::io::Read as _;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use tz::timezone::{
    AlternateTime, Julian0WithLeap, Julian1WithoutLeap, LocalTimeType, MonthWeekDay, RuleDay,
    TimeZone, TransitionRule,
};

use crate::Interp;
use crate::builtin::datetime::{MICROSECONDS, within_jiff_years};
#[cfg(unix)]
use crate::paths::os_path;

/// The file with the zone of the system.
#[cfg(unix)]
const LOCAL_ZONE: &[u8] = b"/etc/localtime";

/// Where the names of zones are files, unless `TZDIR` says otherwise.
#[cfg(unix)]
const ZONES: [&[u8]; 3] = [b"/usr/share/zoneinfo", b"/share/zoneinfo", b"/etc/zoneinfo"];

/// More bytes than any file of a zone has. A longer file is none.
#[cfg(unix)]
const LONGEST_FILE: u64 = 1 << 20;

/// The fewest characters of a name in a rule.
const SHORTEST_NAME: usize = 3;

const HOUR: i32 = 3_600;
const MINUTE: i32 = 60;

/// The most hours in an offset. A larger number is read as this one.
const LONGEST_OFFSET: i32 = 24;

/// The most hours, either way, from midnight to a change to or from summer time.
const LONGEST_CHANGE: i32 = 167;

/// When summer time starts and ends where the value names one without saying when: what POSIX leaves to
/// the system, and Linux, macOS and Windows take from the United States.
const USUAL_CHANGES: [&[u8]; 2] = [b"M3.2.0", b"M11.1.0"];

/// What a value of `TZ` stands for.
pub(crate) enum Named<'a> {
    /// The zone in a file.
    File(TimeZone),
    /// No file, so this is a rule as POSIX has it, or nothing.
    Rule(&'a [u8]),
    /// UTC: the value is empty, or the system has no zone of its own.
    Utc,
    /// The zone Windows is set to.
    #[cfg_attr(unix, expect(dead_code, reason = "Unix keeps its zone in a file"))]
    Host(jiff::tz::TimeZone),
}

/// A time zone, as this module or jiff has read it.
pub(crate) enum Zone {
    Read(TimeZone),
    Host(jiff::tz::TimeZone),
}

impl Zone {
    /// The zone that the process itself runs in: its `TZ`, else the zone of the system.
    ///
    /// jiff keeps the zone it read for up to five minutes, so a change to the
    /// system's zone during a run shows within that time rather than at once. On
    /// Windows the zone Windows is set to is looked up by its IANA name in the
    /// database jiff bundles, a `TZ` holding an IANA name is honoured, and a
    /// Windows zone with no IANA name reads as UTC. The spec leaves the host's
    /// zone unspecified, so none of these is a Deviation. jiff refuses a summer
    /// time without the rule for its changes, among others, and what it refuses is
    /// read here.
    pub(crate) fn of_host() -> Zone {
        jiff::tz::TimeZone::try_system().map_or_else(
            |_| {
                let value = |name| std::env::var_os(name).map(OsString::into_encoded_bytes);
                zone(value("TZ").as_deref(), value("TZDIR").as_deref())
            },
            Zone::Host,
        )
    }

    /// How far local time is from UTC, and whether it is summer time, at `seconds` since the epoch.
    pub(crate) fn at(&self, seconds: i64) -> Option<LocalTimeType> {
        match self {
            Zone::Read(zone) => zone.find_local_time_type(seconds).ok().copied(),
            Zone::Host(zone) => {
                let at = within_jiff_years(seconds.checked_mul(MICROSECONDS)?)?;
                let info = zone.to_offset_info(jiff::Timestamp::from_microsecond(at).ok()?);
                LocalTimeType::new(info.offset().seconds(), info.dst().is_dst(), None).ok()
            }
        }
    }
}

/// What `tz`, a value of `TZ`, stands for: `None` where `TZ` isn't set, which is the zone of the system.
/// `tzdir` is the value of `TZDIR`.
pub(crate) fn named<'a>(tz: Option<&'a [u8]>, tzdir: Option<&[u8]>) -> Named<'a> {
    let Some(value) = tz else {
        return system();
    };
    let value = value.strip_prefix(b":").unwrap_or(value);
    if value.is_empty() {
        return Named::Utc;
    }
    in_files(value, tzdir).map_or(Named::Rule(value), Named::File)
}

#[cfg(unix)]
fn system() -> Named<'static> {
    read_file(LOCAL_ZONE).map_or(Named::Utc, Named::File)
}

#[cfg(not(unix))]
fn system() -> Named<'static> {
    jiff::tz::TimeZone::try_system().map_or(Named::Utc, Named::Host)
}

/// The zone in the file that `name` names.
#[cfg(unix)]
fn in_files(name: &[u8], tzdir: Option<&[u8]>) -> Option<TimeZone> {
    if name.starts_with(b"/") {
        return read_file(name);
    }
    let under = |directory: &[u8]| read_file(&[directory, name].join(&b'/'));
    match tzdir.filter(|tzdir| !tzdir.is_empty()) {
        Some(tzdir) => under(tzdir),
        None => ZONES.into_iter().find_map(under),
    }
}

#[cfg(not(unix))]
fn in_files(_name: &[u8], _tzdir: Option<&[u8]>) -> Option<TimeZone> {
    None
}

/// The zone in the file `name`, or `None` when it is no zone file.
#[cfg(unix)]
fn read_file(name: &[u8]) -> Option<TimeZone> {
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
    TimeZone::from_tz_data(&data).ok()
}

/// The zone that a value of `TZ` stands for. The arguments are those of [`named`].
fn zone(tz: Option<&[u8]>, tzdir: Option<&[u8]>) -> Zone {
    match named(tz, tzdir) {
        Named::File(zone) => Zone::Read(zone),
        Named::Rule(rule) => Zone::Read(zone_by_rule(rule).unwrap_or_else(TimeZone::utc)),
        Named::Utc => Zone::Read(TimeZone::utc()),
        Named::Host(zone) => Zone::Host(zone),
    }
}

/// The zone that the program's own `TZ` names, for local times: unset is the zone of the system, a name
/// is a file under the zoneinfo directories, anything else a POSIX rule, and what is none of these is
/// UTC. It is read on every call.
pub(crate) fn program_zone(interp: &Interp) -> Zone {
    zone(interp.env_get(b"TZ"), interp.env_get(b"TZDIR"))
}

/// The zone of `rule`: a name and how far it is behind UTC, and where the zone has summer time, its name,
/// how far it is behind UTC (else an hour less) and when it starts and ends (else [`USUAL_CHANGES`]).
/// What follows the last part is ignored, but a start or an end that can't be read leaves the zone
/// without summer time. `None` where `rule` doesn't start with a name
/// and an offset.
fn zone_by_rule(rule: &[u8]) -> Option<TimeZone> {
    let (_, rest) = read_name(rule)?;
    let (behind, rest) = read_offset(rest)?;
    let standard = LocalTimeType::new(-behind, false, None).ok()?;
    let summer = read_name(rest).and_then(|(_, rest)| {
        let (behind, rest) = read_offset(rest).unwrap_or((behind - HOUR, rest));
        let summer = LocalTimeType::new(-behind, true, None).ok()?;
        changes(standard, summer, rest)
    });
    let (kinds, rule) = match summer {
        Some(summer) => (
            vec![standard, *summer.dst()],
            TransitionRule::Alternate(summer),
        ),
        None => (vec![standard], TransitionRule::Fixed(standard)),
    };
    TimeZone::new(Vec::new(), kinds, Vec::new(), Some(rule)).ok()
}

/// The rule for the changes in `text`: a comma and the start of summer time, a comma and its end. One
/// that is missing is the usual one. `None` where one is there and can't be read.
fn changes(standard: LocalTimeType, summer: LocalTimeType, text: &[u8]) -> Option<AlternateTime> {
    let [usual_start, usual_end] = USUAL_CHANGES;
    let given = text.strip_prefix(b",").unwrap_or_default();
    let (start, start_time, rest) = match given {
        [] => read_change(usual_start)?,
        given => read_change(given)?,
    };
    let (end, end_time, _) = match rest {
        [] | [b','] => read_change(usual_end)?,
        rest => read_change(rest.strip_prefix(b",")?)?,
    };
    AlternateTime::new(standard, summer, start, start_time, end, end_time).ok()
}

/// A day and the seconds from its midnight to the change, two hours where none are given.
fn read_change(text: &[u8]) -> Option<(RuleDay, i32, &[u8])> {
    let (day, rest) = match text {
        [b'M', rest @ ..] => {
            let (month, rest) = read_number(rest)?;
            let (week, rest) = read_number(rest.strip_prefix(b".")?)?;
            let (day, rest) = read_number(rest.strip_prefix(b".")?)?;
            let part = |number| u8::try_from(number).ok();
            let day = MonthWeekDay::new(part(month)?, part(week)?, part(day)?).ok()?;
            (RuleDay::MonthWeekDay(day), rest)
        }
        [b'J', rest @ ..] => {
            let (day, rest) = read_number(rest)?;
            let day = Julian1WithoutLeap::new(u16::try_from(day).ok()?).ok()?;
            (RuleDay::Julian1WithoutLeap(day), rest)
        }
        _ => {
            let (day, rest) = read_number(text)?;
            let day = Julian0WithLeap::new(u16::try_from(day).ok()?).ok()?;
            (RuleDay::Julian0WithLeap(day), rest)
        }
    };
    match rest.strip_prefix(b"/") {
        Some(time) => {
            let (seconds, rest) = read_time(time, LONGEST_CHANGE)?;
            Some((day, seconds, rest))
        }
        None => Some((day, 2 * HOUR, rest)),
    }
}

/// The name at the start of `rule` and what follows it: letters, or letters, digits and signs between `<`
/// and `>`.
pub(crate) fn read_name(rule: &[u8]) -> Option<(&[u8], &[u8])> {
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

/// The offset at the start of `rule`, in seconds, and what follows it.
pub(crate) fn read_offset(rule: &[u8]) -> Option<(i32, &[u8])> {
    read_time(rule, LONGEST_OFFSET)
}

/// The seconds in a sign or none, then hours, and minutes and seconds each after a colon, and what
/// follows them. A number past its range is read as the last one in it: `hours`, 59 and 59.
fn read_time(text: &[u8], hours: i32) -> Option<(i32, &[u8])> {
    let (sign, text) = match text {
        [b'-', rest @ ..] => (-1, rest),
        [b'+', rest @ ..] => (1, rest),
        _ => (1, text),
    };
    let (number, mut rest) = read_number(text)?;
    let mut seconds = number.min(hours) * HOUR;
    for unit in [MINUTE, 1] {
        if let Some(text) = rest.strip_prefix(b":") {
            let (number, after) = read_number(text)?;
            seconds += number.min(59) * unit;
            rest = after;
        }
    }
    Some((sign * seconds, rest))
}

/// The digits at the start of `text` as a number, the largest `i32` where it is larger, and what follows
/// them.
fn read_number(text: &[u8]) -> Option<(i32, &[u8])> {
    let (digits, rest) = split_while(text, |byte| byte.is_ascii_digit());
    if digits.is_empty() {
        return None;
    }
    let number = digits.iter().fold(0_i32, |number, digit| {
        number
            .saturating_mul(10)
            .saturating_add(i32::from(digit - b'0'))
    });
    Some((number, rest))
}

fn split_while(text: &[u8], belongs: impl Fn(u8) -> bool) -> (&[u8], &[u8]) {
    let end = text
        .iter()
        .position(|byte| !belongs(*byte))
        .unwrap_or(text.len());
    text.split_at(end)
}

#[cfg(test)]
mod tests;

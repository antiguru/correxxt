//! `DATE` and `TIME`: the chapters on the two builtins, and `bif.index.dt.*`.

use correxxt_core::ObjRef;
use correxxt_num::Number;

use super::{Args, optional_string};
use crate::Interp;
use crate::activation::NO_CLOCK;
use crate::error::{Failure, Raised};

const SECONDS_IN_DAY: i64 = 86_400;
const MICROSECONDS: i64 = 1_000_000;
pub(crate) const MICROSECONDS_IN_DAY: i64 = SECONDS_IN_DAY * MICROSECONDS;

/// The days from 0001-01-01 to 9999-12-31, the last date there is.
const MAX_BASE_DATE: i64 = 3_652_058;
/// The microseconds from 0001-01-01T00:00:00 to 9999-12-31T23:59:59.999999.
const MAX_BASE_TIME: i64 = (MAX_BASE_DATE + 1) * MICROSECONDS_IN_DAY - 1;
/// The days from 0001-01-01 to 1970-01-01.
const UNIX_BASE_DATE: i64 = 719_162;
pub(crate) const UNIX_BASE_TIME: i64 = UNIX_BASE_DATE * MICROSECONDS_IN_DAY;

const MONTH_NAMES: [&[u8]; 12] = [
    b"January",
    b"February",
    b"March",
    b"April",
    b"May",
    b"June",
    b"July",
    b"August",
    b"September",
    b"October",
    b"November",
    b"December",
];

/// The day names, Monday first. 0001-01-01 was a Monday.
const DAY_NAMES: [&[u8]; 7] = [
    b"Monday",
    b"Tuesday",
    b"Wednesday",
    b"Thursday",
    b"Friday",
    b"Saturday",
    b"Sunday",
];

/// `n`, zero-padded to at least `width` digits; `n` is not negative.
fn push_decimal(out: &mut Vec<u8>, n: i64, width: usize) {
    let digits = n.to_string();
    for _ in digits.len()..width {
        out.push(b'0');
    }
    out.extend_from_slice(digits.as_bytes());
}

/// `text` as a whole-number argument: conv.whole.digits.
fn whole_number_of(text: &[u8]) -> Option<i64> {
    std::str::from_utf8(text)
        .ok()
        .and_then(Number::parse)?
        .whole_value(correxxt_num::ARGUMENT_DIGITS)
}

/// The wall clock right now, in microseconds since 0001-01-01T00:00:00 UTC.
fn real_clock_base_time(interp: &Interp) -> i64 {
    let since_epoch = interp
        .wall_now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    // A clock past `i64::MAX` microseconds is held there.
    UNIX_BASE_TIME.saturating_add(i64::try_from(since_epoch.as_micros()).unwrap_or(i64::MAX))
}

/// The clock reading of the clause that runs, in microseconds since
/// 0001-01-01T00:00:00 UTC: read once per clause (bif.index.dt.stamp) and
/// kept in the running activation, whose `clock_stale` says that the clause
/// has not read it yet. `interp.clock_zone` holds the last reading made and
/// the seconds that the program's zone is ahead of UTC at it.
fn now_base_time(interp: &mut Interp) -> i64 {
    let activation = interp.activation_mut();
    if !activation.clock_stale {
        return activation.cached_clock;
    }
    let micros = real_clock_base_time(interp);
    interp.clock_zone = (micros, program_zone_offset(interp, micros));
    let activation = interp.activation_mut();
    activation.cached_clock = micros;
    activation.clock_stale = false;
    micros
}

/// The host's zone: the process's `TZ`, else the system's (`/etc/localtime`
/// on Unix, the zone Windows is set to), as glibc's `localtime` reads it for
/// ooRexx. A `TZ` that names no zone reads as UTC, as glibc reads it.
///
/// jiff keeps the zone it read for up to five minutes, so a change to the
/// system's zone during a run shows within that time rather than at once. On
/// Windows the zone Windows is set to is looked up by its IANA name in the
/// database jiff bundles, a `TZ` holding an IANA name is honoured, and a
/// Windows zone with no IANA name reads as UTC. The spec leaves the host's
/// zone unspecified, so none of these is a Deviation.
fn host_zone() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::try_system().unwrap_or(jiff::tz::TimeZone::UTC)
}

/// Microseconds in 400 Gregorian years, after which the calendar, and so a
/// zone's rule for the years past its last transition, repeats.
const CYCLE_MICROS: i64 = 146_097 * MICROSECONDS_IN_DAY;
/// The instants an offset is read for: -262,143-01-01 to the end of
/// 262,142, the range chrono read when this offset came from it. Outside it
/// the offset is 0, as it was.
const OFFSET_FIRST: i64 = -8_334_601_228_800 * MICROSECONDS;
const OFFSET_LAST: i64 = 8_210_266_876_800 * MICROSECONDS - 1;

/// `unix_micros` moved whole 400-year cycles into the years jiff reads,
/// -9,999 to 9,999, where the zone answers as it does at `unix_micros`: past
/// the zone's last transition (or before its first) either way. `None`
/// outside [`OFFSET_FIRST`] to [`OFFSET_LAST`].
fn within_jiff_years(unix_micros: i64) -> Option<i64> {
    if !(OFFSET_FIRST..=OFFSET_LAST).contains(&unix_micros) {
        return None;
    }
    let low = jiff::Timestamp::MIN.as_microsecond() + CYCLE_MICROS / 400;
    let high = jiff::Timestamp::MAX.as_microsecond() - CYCLE_MICROS / 400;
    let mut at = unix_micros;
    if at > high {
        at -= (at - high).div_euclid(CYCLE_MICROS) * CYCLE_MICROS + CYCLE_MICROS;
    }
    if at < low {
        at += (low - at).div_euclid(CYCLE_MICROS) * CYCLE_MICROS + CYCLE_MICROS;
    }
    Some(at)
}

/// Microseconds the host's local zone is ahead of UTC at `utc_micros`,
/// which is [`UNIX_BASE_TIME`]-based like every other reading here.
///
/// `.File`'s timestamps read through this too: a file's stamp is encoded at
/// the offset in force **at that stamp**, not at the offset in force now.
pub(crate) fn local_offset_micros(utc_micros: i64) -> i64 {
    within_jiff_years(utc_micros - UNIX_BASE_TIME)
        .and_then(|at| jiff::Timestamp::from_microsecond(at).ok())
        .map_or(0, |at| {
            i64::from(host_zone().to_offset(at).seconds()) * MICROSECONDS
        })
}

/// Seconds the program's zone is ahead of UTC at `utc_micros`. The zone is
/// parsed again only when the program's `TZ` differs from the last parse.
fn program_zone_offset(interp: &mut Interp, utc_micros: i64) -> i32 {
    let fresh = match &interp.zone_cache {
        Some((held, _)) => held.as_deref() == interp.env_get(b"TZ"),
        None => false,
    };
    if !fresh {
        let zone = super::rexxutil::timezone::program_zone(interp);
        let held = interp.env_get(b"TZ").map(<[u8]>::to_vec);
        interp.zone_cache = Some((held, zone));
    }
    match &interp.zone_cache {
        Some((_, zone)) => zone_offset_seconds(zone, utc_micros),
        None => 0,
    }
}

fn zone_offset_seconds(zone: &tz::TimeZone, utc_micros: i64) -> i32 {
    let secs = (utc_micros - UNIX_BASE_TIME).div_euclid(MICROSECONDS);
    zone.find_local_time_type(secs)
        .map_or(0, |kind| kind.ut_offset())
}

/// The answer of `TIME('E')`, or of `TIME('R')` where `reset` is set:
/// bif.time.elapsed.start, .value, .reset, .clause and .scope.
fn elapsed_reading(interp: &mut Interp, reset: bool) -> Vec<u8> {
    todo!()
}

/// The `option` letters of `DATE`, as its 40.904 message lists them.
pub(crate) const DATE_OPTIONS1: &str = "BDEFILMNOSTUW";
/// The `informat` letters of `DATE`.
const DATE_OPTIONS2: &str = "BDEFINOSTU";
/// The `option` letters of `TIME`.
pub(crate) const TIME_OPTIONS1: &str = "CEFHLMNORST";
/// The `informat` letters of `TIME`.
const TIME_OPTIONS2: &str = "CFHLMNOST";

/// `DATE(option, string, informat, osep, isep)`.
pub(crate) fn date(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    todo!()
}

/// `TIME(option, string, informat)`.
pub(crate) fn time(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    todo!()
}

#[cfg(test)]
mod tests;

//! `DATE` and `TIME`: the chapters on the two builtins, and `bif.index.dt.*`.

use correxxt_cast::{CastFrom, CastTruncate};
use correxxt_core::ObjRef;
use correxxt_num::Number;

use super::civil::{civil_from_days, days_from_civil};
use super::{Args, arg, optional_string};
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

/// A date or a time as it is written, which takes at most [`LINE_BYTES`] bytes.
struct Line {
    bytes: [u8; LINE_BYTES],
    length: usize,
}

/// Room for the longest answers: `30 September 9999`, or eighteen digits and a sign.
const LINE_BYTES: usize = 32;

impl Line {
    fn new() -> Self {
        Line {
            bytes: [0; LINE_BYTES],
            length: 0,
        }
    }

    fn push(&mut self, text: &[u8]) {
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
    }

    /// `n`, zero-padded to at least `width` digits, with a sign where it is
    /// negative.
    fn push_number(&mut self, n: i64, width: usize) {
        if n < 0 {
            self.push(b"-");
        }
        let mut rest = n.unsigned_abs();
        let digits = usize::cast_from(rest.checked_ilog10().unwrap_or(0)) + 1;
        let end = self.length + digits.max(width);
        for slot in self.bytes[self.length..end].iter_mut().rev() {
            *slot = b'0' + u8::cast_truncate(rest % 10);
            rest /= 10;
        }
        self.length = end;
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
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
///
/// A `TIME('R')` of an earlier clause takes effect here: the reading it was made
/// at is the one that is about to be replaced (bif.time.elapsed.clause).
fn now_base_time(interp: &mut Interp) -> i64 {
    let activation = interp.activation_mut();
    if !activation.clock_stale {
        return activation.cached_clock;
    }
    let micros = real_clock_base_time(interp);
    interp.clock_zone = (micros, program_zone_offset(interp, micros));
    let activation = interp.activation_mut();
    if activation.flags.elapsed_reset() {
        activation.elapsed_anchor = activation.cached_clock;
        activation.flags.set_elapsed_reset(false);
    }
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

/// The clause's reading, and how many microseconds the program's zone is ahead of
/// UTC at it.
fn now_and_offset(interp: &mut Interp) -> (i64, i64) {
    let utc = now_base_time(interp);
    let (read, seconds) = interp.clock_zone;
    // A routine that the clause called has made a reading of its own since.
    let seconds = if read == utc {
        seconds
    } else {
        program_zone_offset(interp, utc)
    };
    (utc, i64::from(seconds) * MICROSECONDS)
}

/// `utc` in a zone `offset` ahead, held within the dates there are.
fn in_zone(utc: i64, offset: i64) -> i64 {
    utc.saturating_add(offset).clamp(0, MAX_BASE_TIME)
}

/// The clause's moment in the program's zone.
fn local_base_time(interp: &mut Interp) -> i64 {
    let (utc, offset) = now_and_offset(interp);
    in_zone(utc, offset)
}

/// The answer of `TIME('E')`, or of `TIME('R')` where `reset` is set:
/// bif.time.elapsed.start, .value, .reset, .clause and .scope.
fn elapsed_reading(interp: &mut Interp, reset: bool) -> Vec<u8> {
    let now = now_base_time(interp);
    let activation = interp.activation_mut();
    let anchor = activation.elapsed_anchor;
    if anchor == NO_CLOCK || now < anchor {
        // The clock starts, or starts anew because the system's was set back. The
        // reset that waits makes a later clause count from here as well, and tells
        // the calls after this one in the clause that they belong to the start.
        activation.elapsed_anchor = now;
        activation.flags.set_elapsed_reset(true);
        return b"0".to_vec();
    }
    let elapsed = now - anchor;
    if elapsed == 0 && activation.flags.elapsed_reset() {
        return b"0".to_vec();
    }
    if reset {
        activation.flags.set_elapsed_reset(true);
    }
    let mut line = Line::new();
    line.push_number(elapsed / MICROSECONDS, 1);
    line.push(b".");
    line.push_number(elapsed % MICROSECONDS, 6);
    line.as_bytes().to_vec()
}

/// The `option` letters of `DATE`, as its 40.904 message lists them.
pub(crate) const DATE_OPTIONS1: &str = "BDEFILMNOSTUW";
/// The `informat` letters of `DATE`.
const DATE_OPTIONS2: &str = "BDEFINOSTU";
/// The `option` letters of `TIME`.
pub(crate) const TIME_OPTIONS1: &str = "CEFHLMNORST";
/// The `informat` letters of `TIME`.
const TIME_OPTIONS2: &str = "CFHLMNOST";

/// The format letter that the argument at `position` names, N where it is omitted:
/// bif.index.dt.letter. `None` stands for a null string, which names nothing.
fn format_letter(interp: &mut Interp, args: Args<'_>, position: usize) -> Option<u8> {
    match arg(args, position) {
        None => Some(b'N'),
        Some(value) => interp.to_text(value).first().map(u8::to_ascii_uppercase),
    }
}

/// A part of a date that is written as text: bif.date.out.text.
#[derive(Clone, Copy)]
enum Part {
    /// The year in four digits.
    Year,
    /// The last two digits of the year.
    ShortYear,
    /// The month in two digits.
    Month,
    /// The first three letters of the month's name.
    MonthName,
    /// The day in two digits.
    Day,
    /// The day with no leading zero; one is read, though.
    PlainDay,
}

/// The parts of the text format that `letter` names, in their order, and the
/// separator between them; `None` for the letters that separators do not apply to.
fn text_format(letter: Option<u8>) -> Option<([Part; 3], Option<u8>)> {
    use Part::*;
    Some(match letter? {
        b'E' => ([Day, Month, ShortYear], Some(b'/')),
        b'I' => ([Year, Month, Day], Some(b'-')),
        b'N' => ([PlainDay, MonthName, Year], Some(b' ')),
        b'O' => ([ShortYear, Month, Day], Some(b'/')),
        b'S' => ([Year, Month, Day], None),
        b'U' => ([Month, Day, ShortYear], Some(b'/')),
        _ => return None,
    })
}

/// The separator argument at `position` for the format of an option or informat,
/// which is given by its position and its letter: `None` where it is omitted, and
/// `Some(None)` for a null string, which separates by nothing. bif.date.sep.char,
/// bif.date.sep.in.informat.
fn separator_for(
    interp: &mut Interp,
    name: &[u8],
    args: Args<'_>,
    position: usize,
    (format, letter): (usize, Option<u8>),
) -> Result<Option<Option<u8>>, Raised> {
    let Some(given) = optional_string(interp, args, position) else {
        return Ok(None);
    };
    if text_format(letter).is_none() {
        return Err(Raised::format_incompatible_separator(
            name,
            format,
            letter.as_slice(),
            position,
        ));
    }
    match given[..] {
        [] => Ok(Some(None)),
        [byte] if !byte.is_ascii_alphanumeric() => Ok(Some(Some(byte))),
        _ => Err(Raised::separator_not_a_char(name, position, &given)),
    }
}

/// Text read from its front, a field at a time.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    /// The next `count` bytes as a number, where they are all digits.
    fn digits(&mut self, count: usize) -> Option<i64> {
        let (field, rest) = self.0.split_at_checked(count)?;
        let mut value = 0;
        for byte in field {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(byte - b'0');
        }
        self.0 = rest;
        Some(value)
    }

    /// The next one or two digits as a number.
    fn short_number(&mut self) -> Option<i64> {
        self.digits(2).or_else(|| self.digits(1))
    }

    /// Passes over `text`, which must come next.
    fn literal(&mut self, text: &[u8]) -> Option<()> {
        self.0 = self.0.strip_prefix(text)?;
        Some(())
    }

    /// Nothing may follow.
    fn end(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

/// How many days `month` of `year` has: bif.date.calendar.
fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days from 0001-01-01 to a date.
fn base_date(year: i64, month: i64, day: i64) -> i64 {
    days_from_civil(year, month, day) + UNIX_BASE_DATE
}

/// The date that `text` spells in the given parts, as days from 0001-01-01:
/// bif.date.in.text, .century and .invalid.
fn read_text_date(
    interp: &mut Interp,
    text: &[u8],
    parts: [Part; 3],
    separator: Option<u8>,
) -> Option<i64> {
    let mut fields = Fields(text);
    let (mut year, mut month, mut day) = (0, 0, 0);
    let mut in_window = false;
    for (at, part) in parts.into_iter().enumerate() {
        if at > 0 {
            fields.literal(separator.as_slice())?;
        }
        match part {
            Part::Year => year = fields.digits(4)?,
            Part::ShortYear => {
                year = fields.digits(2)?;
                in_window = true;
            }
            Part::Month => month = fields.digits(2)?,
            Part::MonthName => {
                let spelled = fields.0.first_chunk::<3>()?;
                let at = MONTH_NAMES
                    .iter()
                    .position(|name| name.starts_with(spelled))?;
                month = i64::try_from(at).ok()? + 1;
                fields.literal(&MONTH_NAMES[at][..3])?;
            }
            Part::Day => day = fields.digits(2)?,
            Part::PlainDay => day = fields.short_number()?,
        }
    }
    fields.end()?;
    if in_window {
        // The hundred years from fifty before the current one.
        let first = current_year(interp) - 50;
        year = first + (year - first).rem_euclid(100);
    }
    let valid = (1..=9_999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day);
    valid.then(|| base_date(year, month, day))
}

/// The year of the clause's moment in the program's zone.
fn current_year(interp: &mut Interp) -> i64 {
    let days = local_base_time(interp) / MICROSECONDS_IN_DAY;
    civil_from_days(days - UNIX_BASE_DATE).0
}

/// The count that `text` holds, where it is one from `first` to `last`:
/// bif.date.in.number, bif.time.in.number.
fn count_within(text: &[u8], first: i64, last: i64) -> Option<i64> {
    whole_number_of(text).filter(|count| (first..=last).contains(count))
}

/// The instant that `text` holds as a count of microseconds (F) or of seconds (T),
/// in microseconds from 0001-01-01.
fn read_stamp(letter: u8, text: &[u8]) -> Option<i64> {
    if letter == b'F' {
        return count_within(text, 0, MAX_BASE_TIME);
    }
    let first = -UNIX_BASE_TIME / MICROSECONDS;
    let last = MAX_BASE_TIME / MICROSECONDS + first;
    count_within(text, first, last).map(|seconds| (seconds - first) * MICROSECONDS)
}

/// The seconds from 1970-01-01 to an instant, rounded down.
fn unix_seconds(base: i64) -> i64 {
    (base - UNIX_BASE_TIME).div_euclid(MICROSECONDS)
}

/// The date that `text` holds in the format `letter`, as days from 0001-01-01.
fn read_date(
    interp: &mut Interp,
    letter: u8,
    text: &[u8],
    given_separator: Option<Option<u8>>,
) -> Option<i64> {
    if let Some((parts, usual)) = text_format(Some(letter)) {
        return read_text_date(interp, text, parts, given_separator.unwrap_or(usual));
    }
    match letter {
        b'B' => count_within(text, 0, MAX_BASE_DATE),
        b'D' => {
            let day = count_within(text, 1, 366)?;
            let year = current_year(interp);
            let start = base_date(year, 1, 1);
            (day <= 337 + days_in_month(year, 2)).then(|| start + day - 1)
        }
        _ => read_stamp(letter, text).map(|base| base / MICROSECONDS_IN_DAY),
    }
}

/// The instant `base` as `DATE` writes it in the format `letter`, or `None` for a
/// letter that names none: bif.date.out.text, .names and .counts.
fn write_date(letter: Option<u8>, base: i64, given_separator: Option<Option<u8>>) -> Option<Line> {
    let days = base / MICROSECONDS_IN_DAY;
    let mut line = Line::new();
    let (year, month, day) = civil_from_days(days - UNIX_BASE_DATE);
    let month_name = MONTH_NAMES[usize::try_from(month - 1).expect("a month")];
    if let Some((parts, usual)) = text_format(letter) {
        let separator = given_separator.unwrap_or(usual);
        for (at, part) in parts.into_iter().enumerate() {
            if at > 0 {
                line.push(separator.as_slice());
            }
            match part {
                Part::Year => line.push_number(year, 4),
                Part::ShortYear => line.push_number(year % 100, 2),
                Part::Month => line.push_number(month, 2),
                Part::MonthName => line.push(&month_name[..3]),
                Part::Day => line.push_number(day, 2),
                Part::PlainDay => line.push_number(day, 1),
            }
        }
        return Some(line);
    }
    match letter? {
        b'B' => line.push_number(days, 1),
        b'D' => line.push_number(days - base_date(year, 1, 1) + 1, 1),
        b'F' => line.push_number(base, 1),
        b'L' => {
            line.push_number(day, 1);
            line.push(b" ");
            line.push(month_name);
            line.push(b" ");
            line.push_number(year, 4);
        }
        b'M' => line.push(month_name),
        b'T' => line.push_number(unix_seconds(base), 1),
        b'W' => line.push(DAY_NAMES[usize::try_from(days % 7).expect("a day of the week")]),
        _ => return None,
    }
    Some(line)
}

/// `DATE(option, string, informat, osep, isep)`.
pub(crate) fn date(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    const OPTION: usize = 1;
    const STRING: usize = 2;
    const INFORMAT: usize = 3;
    const OUTPUT_SEPARATOR: usize = 4;
    const INPUT_SEPARATOR: usize = 5;

    let string = optional_string(interp, args, STRING);
    if string.is_none() && (arg(args, INFORMAT).is_some() || arg(args, INPUT_SEPARATOR).is_some()) {
        return Err(Raised::missing_argument(name, STRING).into());
    }
    let option = format_letter(interp, args, OPTION);
    let output_separator = separator_for(interp, name, args, OUTPUT_SEPARATOR, (OPTION, option))?;

    let base = match string {
        None => {
            if !option.is_some_and(|letter| DATE_OPTIONS1.as_bytes().contains(&letter)) {
                return Err(Raised::argument_not_in_list(
                    name,
                    OPTION,
                    DATE_OPTIONS1,
                    option.as_slice(),
                )
                .into());
            }
            local_base_time(interp)
        }
        Some(string) => {
            let informat = format_letter(interp, args, INFORMAT);
            let Some(letter) = informat.filter(|letter| DATE_OPTIONS1.as_bytes().contains(letter))
            else {
                return Err(Raised::argument_not_in_list(
                    name,
                    INFORMAT,
                    DATE_OPTIONS2,
                    informat.as_slice(),
                )
                .into());
            };
            let input_separator =
                separator_for(interp, name, args, INPUT_SEPARATOR, (INFORMAT, informat))?;
            if !DATE_OPTIONS2.as_bytes().contains(&letter) {
                return Err(Raised::argument_not_in_list(
                    name,
                    INFORMAT,
                    DATE_OPTIONS2,
                    informat.as_slice(),
                )
                .into());
            }
            let Some(days) = read_date(interp, letter, &string, input_separator) else {
                return Err(if input_separator.is_some() {
                    Raised::format_incompatible_separator(name, STRING, &string, INPUT_SEPARATOR)
                } else {
                    Raised::date_format_invalid(name, &string, letter)
                }
                .into());
            };
            days * MICROSECONDS_IN_DAY
        }
    };
    match write_date(option, base, output_separator) {
        Some(line) => Ok(interp.text(line.as_bytes())),
        None => {
            Err(Raised::argument_not_in_list(name, OPTION, DATE_OPTIONS1, option.as_slice()).into())
        }
    }
}

/// `hours:minutes:seconds`, each of two digits: bif.time.in.text.
fn read_clock(fields: &mut Fields<'_>) -> Option<i64> {
    let hours = fields.digits(2).filter(|hours| *hours < 24)?;
    fields.literal(b":")?;
    let minutes = fields.digits(2).filter(|minutes| *minutes < 60)?;
    fields.literal(b":")?;
    let seconds = fields.digits(2).filter(|seconds| *seconds < 60)?;
    Some(((hours * 60 + minutes) * 60 + seconds) * MICROSECONDS)
}

/// The time that `text` holds in the format `letter`, any but O, in microseconds
/// from 0001-01-01: bif.time.in.text, .number and .truncate.
fn read_time(letter: u8, text: &[u8]) -> Option<i64> {
    let mut fields = Fields(text);
    let base = match letter {
        b'N' => read_clock(&mut fields)?,
        b'L' => {
            let whole = read_clock(&mut fields)?;
            fields.literal(b".")?;
            let given = fields.0.len();
            if !(1..=6).contains(&given) {
                return None;
            }
            let fraction = fields.digits(given)?;
            whole + (given..6).fold(fraction, |fraction, _| fraction * 10)
        }
        b'C' => {
            let hours = fields
                .short_number()
                .filter(|hours| (1..=12).contains(hours))?;
            fields.literal(b":")?;
            let minutes = fields.digits(2).filter(|minutes| *minutes < 60)?;
            // The hour written 12 is the first of its half of the day.
            let half = match fields.0 {
                b"am" => 0,
                b"pm" => 12,
                _ => return None,
            };
            return Some(((hours % 12 + half) * 60 + minutes) * 60 * MICROSECONDS);
        }
        b'H' => return count_within(text, 0, 23).map(|hours| hours * 3_600 * MICROSECONDS),
        b'M' => return count_within(text, 0, 1_439).map(|minutes| minutes * 60 * MICROSECONDS),
        b'S' => {
            return count_within(text, 0, SECONDS_IN_DAY - 1).map(|seconds| seconds * MICROSECONDS);
        }
        _ => return read_stamp(letter, text),
    };
    fields.end()?;
    Some(base)
}

/// The instant `base` as `TIME` writes it in the format `letter`, or `None` for a
/// letter that names none; E, O and R are answered elsewhere: bif.time.out.clock,
/// .counts and .stamp.
fn write_time(letter: Option<u8>, base: i64) -> Option<Line> {
    let micros = base % MICROSECONDS_IN_DAY;
    let seconds = micros / MICROSECONDS;
    let (hour, minute) = (seconds / 3_600, seconds / 60 % 60);
    let mut line = Line::new();
    match letter? {
        letter @ (b'N' | b'L') => {
            line.push_number(hour, 2);
            line.push(b":");
            line.push_number(minute, 2);
            line.push(b":");
            line.push_number(seconds % 60, 2);
            if letter == b'L' {
                line.push(b".");
                line.push_number(micros % MICROSECONDS, 6);
            }
        }
        b'C' => {
            line.push_number((hour + 11) % 12 + 1, 1);
            line.push(b":");
            line.push_number(minute, 2);
            line.push(if hour < 12 { b"am" } else { b"pm" });
        }
        b'H' => line.push_number(hour, 1),
        b'M' => line.push_number(seconds / 60, 1),
        b'S' => line.push_number(seconds, 1),
        b'F' => line.push_number(base, 1),
        b'T' => line.push_number(unix_seconds(base), 1),
        _ => return None,
    }
    Some(line)
}

/// `TIME(option, string, informat)`.
pub(crate) fn time(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    const OPTION: usize = 1;
    const STRING: usize = 2;
    const INFORMAT: usize = 3;

    let string = optional_string(interp, args, STRING);
    if string.is_none() && arg(args, INFORMAT).is_some() {
        return Err(Raised::missing_argument(name, STRING).into());
    }
    let option = format_letter(interp, args, OPTION);
    // The offset that the informat O gave, which the option O answers.
    let mut given_offset = None;
    let base = match string {
        None => match option {
            Some(letter @ (b'E' | b'R')) => {
                let elapsed = elapsed_reading(interp, letter == b'R');
                return Ok(interp.text(&elapsed));
            }
            Some(letter) if TIME_OPTIONS1.as_bytes().contains(&letter) => local_base_time(interp),
            _ => {
                return Err(Raised::argument_not_in_list(
                    name,
                    OPTION,
                    TIME_OPTIONS1,
                    option.as_slice(),
                )
                .into());
            }
        },
        Some(string) => {
            if let Some(letter @ (b'E' | b'R')) = option {
                return Err(Raised::invalid_conversion(name, letter).into());
            }
            let informat = format_letter(interp, args, INFORMAT);
            let Some(letter) = informat.filter(|letter| TIME_OPTIONS2.as_bytes().contains(letter))
            else {
                return Err(Raised::argument_not_in_list(
                    name,
                    INFORMAT,
                    TIME_OPTIONS2,
                    informat.as_slice(),
                )
                .into());
            };
            let read = if letter == b'O' {
                given_offset = whole_number_of(&string);
                // bif.time.in.offset: the current time in a zone that far from UTC.
                given_offset
                    .and_then(|offset| now_base_time(interp).checked_add(offset))
                    .filter(|base| (0..=MAX_BASE_TIME).contains(base))
            } else {
                read_time(letter, &string)
            };
            read.ok_or_else(|| Raised::date_format_invalid(name, &string, letter))?
        }
    };
    if option == Some(b'O') {
        let offset = given_offset.unwrap_or_else(|| now_and_offset(interp).1);
        let mut line = Line::new();
        line.push_number(offset, 1);
        return Ok(interp.text(line.as_bytes()));
    }
    match write_time(option, base) {
        Some(line) => Ok(interp.text(line.as_bytes())),
        None => {
            Err(Raised::argument_not_in_list(name, OPTION, TIME_OPTIONS1, option.as_slice()).into())
        }
    }
}

#[cfg(test)]
mod tests;

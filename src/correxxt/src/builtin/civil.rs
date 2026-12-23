//! Proleptic Gregorian calendar arithmetic in UTC, for the routines that
//! answer as C's `localtime`, `mktime` and `ctime` do once a zone's offset is
//! applied: `SysGetFileDateTime`, `SysSetFileDateTime`, `SysFileTree`,
//! `rxunixsys`'s stamps and a stream's `QUERY TIMESTAMP`.
//!
//! The years held are -262,143 to 262,142, the range chrono's calendar held
//! when these routines used it, so a stamp past year 9999 (a `tmpfs` file can
//! carry one) still reads, and one past that range reads as nothing, as
//! before.

/// The earliest year held.
const MIN_YEAR: i64 = -262_143;
/// The latest year held.
const MAX_YEAR: i64 = 262_142;
const SECONDS_IN_DAY: i64 = 86_400;
/// The largest number of seconds `make_time` adds to the first of a month:
/// `i64::MAX` milliseconds, the most chrono's `TimeDelta` held.
#[cfg(unix)]
const MAX_SECONDS_ADDED: i64 = i64::MAX / 1_000;

/// A UTC reading's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Civil {
    pub(crate) year: i64,
    /// From 1.
    pub(crate) month: i64,
    pub(crate) day: i64,
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
    /// From 0, Sunday.
    pub(crate) weekday: i64,
}

/// Days from 1970-01-01 to `year`-`month`-`day`, by Howard Hinnant's
/// `days_from_civil`. `month` is from 1 to 12.
pub(crate) const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day `days` after 1970-01-01, by Hinnant's
/// `civil_from_days`.
pub(crate) const fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// The first second of the earliest year held.
const FIRST_SECOND: i64 = days_from_civil(MIN_YEAR, 1, 1) * SECONDS_IN_DAY;
/// The last second of the latest year held.
const LAST_SECOND: i64 = days_from_civil(MAX_YEAR, 12, 31) * SECONDS_IN_DAY + SECONDS_IN_DAY - 1;

/// The UTC reading `seconds` after the epoch, `None` outside the years held.
pub(crate) fn from_seconds(seconds: i64) -> Option<Civil> {
    if !(FIRST_SECOND..=LAST_SECOND).contains(&seconds) {
        return None;
    }
    let days = seconds.div_euclid(SECONDS_IN_DAY);
    let time = seconds.rem_euclid(SECONDS_IN_DAY);
    let (year, month, day) = civil_from_days(days);
    Some(Civil {
        year,
        month,
        day,
        hour: time / 3_600,
        minute: time / 60 % 60,
        second: time % 60,
        // 1970-01-01 was a Thursday.
        weekday: (days + 4).rem_euclid(7),
    })
}

/// The seconds after the epoch of the first of the month `months` months
/// after January of year 0, plus `seconds`; `None` where the month or the
/// result is outside the years held, or `seconds` past what can be added.
/// `SysSetFileDateTime`'s `mktime`, which only Unix builds.
#[cfg(unix)]
pub(crate) fn seconds_after_month(months: i64, seconds: i64) -> Option<i64> {
    let year = months.div_euclid(12);
    if !(MIN_YEAR..=MAX_YEAR).contains(&year)
        || !(-MAX_SECONDS_ADDED..=MAX_SECONDS_ADDED).contains(&seconds)
    {
        return None;
    }
    let first = days_from_civil(year, months.rem_euclid(12) + 1, 1) * SECONDS_IN_DAY;
    let at = first.checked_add(seconds)?;
    (FIRST_SECOND..=LAST_SECOND).contains(&at).then_some(at)
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

impl Civil {
    /// As C's `ctime` writes it, without the newline: `Thu Jan  1 00:00:00
    /// 1970`. A year outside 0 to 9999 takes its sign, `+14645`.
    pub(crate) fn ctime(&self) -> String {
        let weekday = usize::try_from(self.weekday).map_or("", |at| WEEKDAYS[at]);
        let month = usize::try_from(self.month - 1).map_or("", |at| MONTHS[at]);
        let year = if (0..=9_999).contains(&self.year) {
            format!("{:04}", self.year)
        } else {
            format!("{:+05}", self.year)
        };
        format!(
            "{weekday} {month} {:>2} {:02}:{:02}:{:02} {year}",
            self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_and_its_neighbours() {
        let epoch = from_seconds(0).expect("held");
        assert_eq!(epoch.ctime(), "Thu Jan  1 00:00:00 1970");
        assert_eq!(
            from_seconds(-1).expect("held").ctime(),
            "Wed Dec 31 23:59:59 1969"
        );
        #[cfg(unix)]
        assert_eq!(seconds_after_month(1970 * 12, 0), Some(0));
    }

    #[test]
    fn a_leap_day_and_a_far_year() {
        let leap = from_seconds(951_782_400).expect("held");
        assert_eq!(
            (leap.year, leap.month, leap.day, leap.weekday),
            (2000, 2, 29, 2)
        );
        assert_eq!(
            from_seconds(400_000_000_000).expect("held").ctime(),
            "Mon Jun 30 15:06:40 +14645"
        );
        assert_eq!(
            from_seconds(-62_135_596_801).expect("held").ctime(),
            "Sun Dec 31 23:59:59 0000"
        );
    }

    #[test]
    fn the_years_held_end_where_they_did() {
        assert_eq!(from_seconds(FIRST_SECOND).map(|at| at.year), Some(MIN_YEAR));
        assert_eq!(from_seconds(FIRST_SECOND - 1), None);
        assert_eq!(from_seconds(LAST_SECOND).map(|at| at.year), Some(MAX_YEAR));
        assert_eq!(from_seconds(LAST_SECOND + 1), None);
        #[cfg(unix)]
        {
            assert_eq!(
                seconds_after_month(MAX_YEAR * 12 + 11, 31 * 86_400 - 1),
                Some(LAST_SECOND)
            );
            assert_eq!(seconds_after_month(MAX_YEAR * 12 + 11, 31 * 86_400), None);
            assert_eq!(seconds_after_month(0, MAX_SECONDS_ADDED + 1), None);
            assert_eq!(seconds_after_month((MAX_YEAR + 1) * 12, -1), None);
        }
    }

    /// Seconds before the first of a month land in the month before: the day
    /// before 1 March 1970 is 28 February.
    #[cfg(unix)]
    #[test]
    fn seconds_carry_across_months() {
        assert_eq!(
            seconds_after_month(1970 * 12 + 2, -86_400),
            Some(58 * 86_400)
        );
        let day = from_seconds(58 * 86_400).expect("held");
        assert_eq!((day.month, day.day), (2, 28));
    }
}

use super::{Zone, zone};

/// 1 January and 14 July 2026.
const WINTER: i64 = 1_767_225_600;
const SUMMER: i64 = 1_784_000_000;

/// The offset at `seconds`, as minutes, with an `s` in summer time.
fn shown(zone: &Zone, seconds: i64) -> String {
    let kind = zone.at(seconds).expect("a time in these years");
    let mark = if kind.is_dst() { "s" } else { "" };
    format!("{}{mark}", kind.ut_offset() / 60)
}

fn offsets(tz: &str) -> String {
    let zone = zone(Some(tz.as_bytes()), Some(b"/none/such"));
    format!("{} {}", shown(&zone, WINTER), shown(&zone, SUMMER))
}

#[test]
fn a_rule_gives_the_offsets_in_winter_and_in_summer() {
    for (rule, expected) in [
        ("EST5", "-300 -300"),
        (":EST5", "-300 -300"),
        ("<+0530>-5:30", "330 330"),
        ("CET-1CEST,M3.5.0,M10.5.0/3", "60 120s"),
        ("AEST-10AEDT,M10.1.0,M4.1.0/3", "660s 600"),
        ("IST-1GMT0,M10.5.0,M3.5.0/1", "0s 60"),
        ("EST5EDT,J60,J300", "-300 -240s"),
        ("EST5EDT,59,299", "-300 -240s"),
        // Changes before midnight and after the day's end.
        ("<-02>2<-01>,M3.5.0/-1,M10.5.0/0", "-120 -60s"),
        ("EST5EDT,M3.2.0/50,M11.1.0", "-300 -240s"),
        // Summer time without the days of its changes.
        ("CET-1CEST", "60 120s"),
        ("XYZ-3ABC", "180 240s"),
        ("ABC5DEF4", "-300 -240s"),
        ("ABC5DEF3:30", "-300 -210s"),
        ("ABC5DEF,", "-300 -240s"),
        ("ABC5DEFx", "-300 -240s"),
        // Its end alone is missing.
        ("ABC5DEF,M3.2.0", "-300 -240s"),
        ("ABC5DEF,M8.1.0,", "-300 -300"),
        // Numbers past their range.
        ("ABC25", "-1440 -1440"),
        ("ABC-99999999999999999999", "1440 1440"),
        ("ABC5:99", "-359 -359"),
        // Only what can be read counts.
        ("ABC5DE", "-300 -300"),
        ("ABC5x", "-300 -300"),
        ("ABC5DEF,M3.2.0,M11.1.0x", "-300 -240s"),
        // A day that can't be read leaves no summer time.
        ("EST5EDT,M13.1.0,M11.1.0", "-300 -300"),
        ("EST5EDT,M3.2.0,M13.1.0", "-300 -300"),
        ("EST5EDT,J400,J1", "-300 -300"),
        ("EST5EDT,x", "-300 -300"),
        ("EST5EDT,M3.2.0 M11.1.0", "-300 -300"),
        // No name or no offset.
        ("AB5", "0 0"),
        ("ABC", "0 0"),
        ("5", "0 0"),
        (" EST5", "0 0"),
        ("", "0 0"),
    ] {
        assert_eq!(offsets(rule), expected, "{rule}");
    }
}

/// A day that can't be read leaves no summer time in any part of the year, its first and its last
/// hours included.
// spec: bif.time.zone
#[test]
fn a_day_that_cannot_be_read_leaves_no_summer_time_all_year() {
    for rule in [
        "EST5EDT,M13.1.0,M11.1.0",
        "EST5EDT,M3.2.0,M13.1.0",
        "EST5EDT,x",
    ] {
        let zone = zone(Some(rule.as_bytes()), Some(b"/none/such"));
        for hours in 0..=365 * 24 {
            assert_eq!(
                shown(&zone, WINTER + hours * 3_600),
                "-300",
                "{rule}, {hours} hours into 2026"
            );
        }
    }
}

/// Without a rule for them, the changes are at two o'clock on the second Sunday in March and on the
/// first in November: in 2026 the 8th and the 1st.
#[test]
fn summer_time_without_a_rule_changes_in_march_and_november() {
    let zone = zone(Some(b"CET-1CEST"), None);
    for (change, before, after) in [(1_772_931_600, "60", "120s"), (1_793_491_200, "120s", "60")] {
        assert_eq!(shown(&zone, change - 1), before);
        assert_eq!(shown(&zone, change), after);
    }
}

/// A zone that jiff has read answers like one that is read here.
#[test]
fn the_zone_of_the_host_answers_offset_and_summer_time() {
    let read = |name| jiff::tz::TimeZone::posix(name).map(Zone::Host);
    let zone = read("CET-1CEST,M3.5.0,M10.5.0/3").expect("a rule jiff reads");
    assert_eq!(shown(&zone, WINTER), "60");
    assert_eq!(shown(&zone, SUMMER), "120s");
}

/// Windows has no `TZ` as a rule, and the zone it is set to is not in a file.
#[cfg(windows)]
#[test]
fn an_unset_tz_is_the_zone_windows_is_set_to() {
    assert!(matches!(zone(None, None), Zone::Host(_)));
}

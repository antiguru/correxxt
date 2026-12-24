use nix::sys::time::{TimeVal, TimeValLike as _};

use super::time_shown;

/// The hours have two columns and take more when they need them, and what is below a millisecond is cut.
#[test]
fn a_time_is_shown_in_hours_to_milliseconds() {
    for (microseconds, shown) in [
        (0, " 0:00:00:000"),
        (999, " 0:00:00:000"),
        (61_001_999, " 0:01:01:001"),
        (35_999_999_999, " 9:59:59:999"),
        (36_000_000_000, "10:00:00:000"),
        (4_500_000_000_000, "1250:00:00:000"),
    ] {
        assert_eq!(time_shown(TimeVal::microseconds(microseconds)), shown);
    }
}

use super::names;

fn shown(tz: &[u8]) -> String {
    let (standard, daylight) = names(Some(tz), Some(b"/none/such"));
    let text = |name| String::from_utf8(name).expect("ASCII in, ASCII out");
    format!("{}|{}", text(standard), text(daylight))
}

#[test]
fn a_rule_gives_the_names_up_to_where_it_ends() {
    for (rule, names) in [
        ("CET-1CEST,M3.5.0,M10.5.0/3", "CET|CEST"),
        ("<-03>3<-02>2", "-03|-02"),
        ("EST5", "EST|EST"),
        ("EST5:0:0", "EST|EST"),
        ("EST5:0:0:0", "EST|"),
        ("EST5:0:", "EST|"),
        ("EST+-5", "EST|"),
        ("EST99999999999999999999", "EST|EST"),
        ("EST5<EDT", "EST|"),
        ("EST5<ED>", "EST|"),
        ("ES5", "|"),
        (":EST5", "EST|EST"),
        ("::EST5", "|"),
        ("", "UTC|UTC"),
        (":", "UTC|UTC"),
    ] {
        assert_eq!(shown(rule.as_bytes()), names, "{rule}");
    }
}

/// A name in `TZ` that leads to something without an end, or to a directory, is no zone.
#[test]
fn only_a_file_is_read_as_a_zone() {
    for name in ["/dev/zero", "/dev", "/"] {
        assert_eq!(shown(name.as_bytes()), "|", "{name}");
    }
}

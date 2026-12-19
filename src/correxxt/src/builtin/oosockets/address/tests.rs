use super::{Address, ipv6_text, ipv6_text_rfc5952};

/// The cases [`texts_are_addresses_or_names`] reads.
const FORM_CASES: &str = "tests/oosockets_address_cases";

/// A text of a case's input line: what is between its quotes.
fn quoted(line: &str) -> &str {
    line.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| panic!("{line:?} is not between quotes"))
}

/// **A text is an address in the forms the system's parser takes, shown
/// as the system shows it, and every other text is a name**
/// (`r[oosockets.index.hosts]`).
#[test]
fn texts_are_addresses_or_names() {
    let mut cases = 0;
    datadriven::walk(FORM_CASES, |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "parse",
                "unknown directive {:?}",
                case.directive
            );
            let mut out = String::new();
            for line in case.input.lines() {
                match Address::parse(quoted(line).as_bytes()) {
                    Some(address) => out.push_str(&address.text()),
                    None => out.push_str("name"),
                }
                out.push('\n');
            }
            out
        });
    });
    assert!(cases > 0, "{FORM_CASES} ran no case");
}

/// **A shown address parses back to itself**, zone included.
#[test]
fn a_shown_address_parses_to_itself() {
    for text in [
        "10.1.0.2",
        "::1.2.3.4",
        "2001:db8::1:0:0:1",
        "fe80::1%999999",
        "::",
    ] {
        let address = Address::parse(text.as_bytes()).expect("an address");
        assert_eq!(
            Address::parse(address.text().as_bytes()),
            Some(address),
            "{text}"
        );
    }
}

/// **The longest run of zero groups is the one shortened**, the first of
/// equal runs, and a run of one group is not; an IPv4-mapped or -compatible
/// address ends in its IPv4 address.
#[test]
fn ipv6_text_shortens_the_longest_zero_run() {
    let cases = [
        ("1:0:0:2:0:0:0:3", "1:0:0:2::3"),
        ("1:0:0:2:0:0:3:4", "1::2:0:0:3:4"),
        ("1:0:2:3:4:5:6:7", "1:0:2:3:4:5:6:7"),
        ("0:0:0:0:0:0:0:0", "::"),
        ("::ffff:1.2.3.4", "::ffff:1.2.3.4"),
        ("::1.2.3.4", "::1.2.3.4"),
    ];
    for (given, shown) in cases {
        let address: std::net::Ipv6Addr = given.parse().expect("an IPv6 address");
        assert_eq!(ipv6_text(&address), shown, "{given}");
    }
}

/// **A link-local address may name its zone by interface, and is shown with
/// the interface's name** (`r[oosockets.index.hosts.zones]`).
#[cfg(target_os = "linux")]
#[test]
fn a_zone_names_its_interface() {
    let address = Address::parse(b"fe80::1%lo").expect("lo names an interface");
    assert_ne!(address.zone, 0);
    assert_eq!(address.text(), "fe80::1%lo");
    let by_number = format!("FE80::1%{}", address.zone);
    assert_eq!(Address::parse(by_number.as_bytes()), Some(address));
}

/// **RFC 5952's form ends in an IPv4 address only for an IPv4-mapped
/// address**; the IPv4-compatible range and every other address are in
/// hexadecimal (`r[oosockets.dns.record.data]`).
#[test]
fn ipv6_text_rfc5952_dots_only_the_mapped_range() {
    let cases = [
        ("::ffff:1.2.3.4", "::ffff:1.2.3.4"),
        ("::ffff:0:0", "::ffff:0.0.0.0"),
        ("::1.2.3.4", "::102:304"),
        ("::0.1.0.2", "::1:2"),
        ("::2", "::2"),
        ("::", "::"),
        ("::1", "::1"),
        ("1:0:0:2:0:0:0:3", "1:0:0:2::3"),
        ("2001:db8::ffff:1.2.3.4", "2001:db8::ffff:102:304"),
    ];
    for (given, shown) in cases {
        let address: std::net::Ipv6Addr = given.parse().expect("an IPv6 address");
        assert_eq!(ipv6_text_rfc5952(&address), shown, "{given}");
    }
}

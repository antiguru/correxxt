use std::net::{IpAddr, SocketAddr};

use super::{Settings, adapter_servers, resolv_conf, server_item, server_text, test_value};

/// The cases [`settings_as_written`] reads.
const SERVER_CASES: &str = "tests/oosockets_dns_cases/servers";

/// A text of a case's input line: what is between its quotes.
fn quoted(line: &str) -> &str {
    line.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| panic!("{line:?} is not between quotes"))
}

/// Settings as a case shows them.
fn shown(settings: &Settings) -> String {
    let servers: Vec<String> = settings.servers.iter().map(server_text).collect();
    format!(
        "servers {}; timeout {}; attempts {}\n",
        servers.join(", "),
        String::from_utf8_lossy(&settings.timeout.0),
        settings.attempts
    )
}

/// **The system's settings are those of `resolv.conf`, the tests' those of
/// their variable, and a server a program gives is an address and maybe a
/// port** (`r[oosockets.dns.servers.system]`, `r[oosockets.dns.servers.test]`,
/// `r[oosockets.dns.nameservers.set]`, `r[oosockets.dns.nameservers.get]`).
#[test]
fn settings_as_written() {
    let mut cases = 0;
    datadriven::walk(SERVER_CASES, |file| {
        file.run(|case| {
            cases += 1;
            match case.directive.as_str() {
                "resolv" => shown(&resolv_conf(case.input.as_bytes())),
                "variable" => {
                    let mut out = String::new();
                    for line in case.input.lines() {
                        match test_value(quoted(line).as_bytes()) {
                            Some(settings) => out.push_str(&shown(&settings)),
                            None => out.push_str("none\n"),
                        }
                    }
                    out
                }
                "item" => {
                    let mut out = String::new();
                    for line in case.input.lines() {
                        match server_item(quoted(line).as_bytes()) {
                            Some(server) => out.push_str(&server_text(&server)),
                            None => out.push_str("not a server"),
                        }
                        out.push('\n');
                    }
                    out
                }
                other => panic!("unknown directive {other:?}"),
            }
        });
    });
    assert!(cases > 0, "{SERVER_CASES} ran no case");
}

/// **An adapter's name servers are its listed addresses at port 53, but for
/// the site-local placeholders left out and the link-local ones that are
/// reached through the adapter's interface**
/// (`r[oosockets.dns.servers.system]`).
#[test]
fn an_adapters_servers_skip_site_local_and_scope_link_local() {
    let listed: Vec<IpAddr> = [
        "192.0.2.1",
        "fec0:0:0:ffff::1",
        "fec0:0:0:ffff::2",
        "feff::1",
        "fe7f::1",
        "fe80::1",
        "febf::2",
        "2001:db8::1",
    ]
    .iter()
    .map(|text| text.parse().expect("an address"))
    .collect();
    let kept: Vec<String> = adapter_servers(&listed, 7)
        .iter()
        .map(|server| match server {
            SocketAddr::V4(v4) => v4.to_string(),
            SocketAddr::V6(v6) => format!("{v6} scope {}", v6.scope_id()),
        })
        .collect();
    assert_eq!(
        kept,
        [
            "192.0.2.1:53",
            "[fe7f::1]:53 scope 0",
            "[fe80::1%7]:53 scope 7",
            "[febf::2%7]:53 scope 7",
            "[2001:db8::1]:53 scope 0",
        ]
    );
}

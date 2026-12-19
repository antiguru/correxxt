//! Which name servers `Network~lookup` asks, how long it waits for each and
//! how many rounds it makes (`r[oosockets.dns.servers]`): those a program
//! set, else those of the tests' variable, else the system's.

use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::time::Duration;

use super::super::address::Address;
use crate::Interp;

/// The port of a name server where none is said.
pub(crate) const DNS_PORT: u16 = 53;

/// The seconds and rounds without a setting of the system's.
const DEFAULT_TIMEOUT: u64 = 5;
const DEFAULT_ATTEMPTS: u32 = 2;

/// The bounds the system's resolver keeps its settings within.
const MOST_TIMEOUT: u64 = 30;
const MOST_ATTEMPTS: u32 = 5;

/// The variable of ooSockets' own tests: `timeout rounds address port
/// [address port]...`, the servers and settings that stand for the
/// system's.
const TEST_VARIABLE: &[u8] = b"OOSOCKETS_TEST_DNS";

/// A wait for each server: the seconds as written, and as a duration.
pub(crate) type Timeout = (Vec<u8>, Duration);

/// Servers and their settings, as the system or the tests' variable says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) servers: Vec<SocketAddr>,
    pub(crate) timeout: Timeout,
    pub(crate) attempts: u32,
}

/// The settings of `/etc/resolv.conf`'s `text` (`r[oosockets.dns.servers.system]`):
/// its `nameserver` lines in order, this machine where it has none; its
/// `timeout:` and `attempts:` options within the resolver's bounds, 5 and 2
/// where it has none. A `#` or `;` begins a comment; a line that is not
/// understood is passed over.
pub(crate) fn resolv_conf(text: &[u8]) -> Settings {
    let mut servers = Vec::new();
    let mut timeout = DEFAULT_TIMEOUT;
    let mut attempts = DEFAULT_ATTEMPTS;
    for line in text.split(|byte| *byte == b'\n') {
        let line = line
            .iter()
            .position(|byte| *byte == b'#' || *byte == b';')
            .map_or(line, |comment| &line[..comment]);
        let mut words = line
            .split(|byte| byte.is_ascii_whitespace())
            .filter(|word| !word.is_empty());
        match words.next() {
            Some(b"nameserver") => {
                if let Some(address) = words.next().and_then(server_address) {
                    servers.push(address.with_port(DNS_PORT));
                }
            }
            Some(b"options") => {
                for option in words {
                    if let Some(value) = option.strip_prefix(b"timeout:") {
                        if let Some(value) = small_number(value) {
                            timeout = value.clamp(1, MOST_TIMEOUT);
                        }
                    } else if let Some(value) = option.strip_prefix(b"attempts:")
                        && let Some(value) = small_number(value)
                    {
                        attempts = u32::try_from(value)
                            .unwrap_or(MOST_ATTEMPTS)
                            .clamp(1, MOST_ATTEMPTS);
                    }
                }
            }
            _ => {}
        }
    }
    if servers.is_empty() {
        servers.push(SocketAddr::from(([127, 0, 0, 1], DNS_PORT)));
    }
    Settings {
        servers,
        timeout: (
            timeout.to_string().into_bytes(),
            Duration::from_secs(timeout),
        ),
        attempts,
    }
}

/// A whole number of digits alone, as large as a `u64` holds.
fn small_number(text: &[u8]) -> Option<u64> {
    if text.is_empty() || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(text.iter().fold(0u64, |value, digit| {
        value
            .saturating_mul(10)
            .saturating_add(u64::from(digit - b'0'))
    }))
}

/// A name server's address: an IPv4 address in dotted decimal, or an IPv6
/// address, with a zone where it is link-local.
fn server_address(text: &[u8]) -> Option<Address> {
    let shown = std::str::from_utf8(text).ok()?;
    if let Ok(v4) = shown.parse::<std::net::Ipv4Addr>() {
        return Some(Address::from(IpAddr::V4(v4)));
    }
    if !shown.contains(':') {
        return None;
    }
    Address::parse(text)
}

/// The system's settings, read now (`r[oosockets.dns.servers.system]`).
#[cfg(unix)]
pub(crate) fn system() -> Settings {
    resolv_conf(&std::fs::read("/etc/resolv.conf").unwrap_or_default())
}

/// The system's settings, read now (`r[oosockets.dns.servers.system]`): the
/// servers of the interfaces that are up, in the order the system gives
/// them, this machine where none has any, and 5 seconds and 2 rounds.
#[cfg(windows)]
pub(crate) fn system() -> Settings {
    let mut settings = resolv_conf(b"");
    let servers: Vec<SocketAddr> = ipconfig::get_adapters()
        .unwrap_or_default()
        .iter()
        .filter(|adapter| adapter.oper_status() == ipconfig::OperStatus::IfOperStatusUp)
        .flat_map(|adapter| adapter_servers(adapter.dns_servers(), adapter.ipv6_if_index()))
        .collect();
    if !servers.is_empty() {
        settings.servers = servers;
    }
    settings
}

/// The name servers an adapter lists as sockets of port 53
/// (`r[oosockets.dns.servers.system]`), `if_index` the adapter's IPv6
/// interface index: a site-local address (`fec0::/10`) is left out, as
/// systems list placeholders there where an adapter has no IPv6 server, and
/// a link-local one (`fe80::/10`) is reached through that interface. Every
/// other address is as listed.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only Windows lists adapters")
)]
pub(crate) fn adapter_servers(addresses: &[IpAddr], if_index: u32) -> Vec<SocketAddr> {
    addresses
        .iter()
        .filter_map(|address| match address {
            IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfec0 => None,
            IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfe80 => Some(SocketAddr::V6(
                SocketAddrV6::new(*v6, DNS_PORT, 0, if_index),
            )),
            address => Some(SocketAddr::new(*address, DNS_PORT)),
        })
        .collect()
}

/// The settings the tests' variable says, where it is set and says them:
/// `timeout rounds` and at least one `address port`
/// (`r[oosockets.dns.servers.test]`).
pub(crate) fn test_settings(interp: &Interp) -> Option<Settings> {
    test_value(interp.env_get(TEST_VARIABLE)?)
}

/// The settings a value of the tests' variable says, where it says them.
pub(crate) fn test_value(value: &[u8]) -> Option<Settings> {
    let words: Vec<&[u8]> = value
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let [timeout, rounds, pairs @ ..] = words.as_slice() else {
        return None;
    };
    if pairs.is_empty() || !pairs.len().is_multiple_of(2) {
        return None;
    }
    let seconds: f64 = std::str::from_utf8(timeout).ok()?.parse().ok()?;
    let wait = Duration::try_from_secs_f64(seconds).ok()?;
    let attempts = u32::try_from(small_number(rounds)?).ok()?.max(1);
    let mut servers = Vec::new();
    for pair in pairs.chunks(2) {
        let address = server_address(pair[0])?;
        let port = u16::try_from(small_number(pair[1])?).ok()?;
        servers.push(address.with_port(port));
    }
    Some(Settings {
        servers,
        timeout: (timeout.to_vec(), wait),
        attempts,
    })
}

/// The settings that stand for the system's: the tests' where their
/// variable is set, else the system's.
pub(crate) fn standing(interp: &Interp) -> Settings {
    test_settings(interp).unwrap_or_else(system)
}

/// One item of `nameServers` as a program gives it
/// (`r[oosockets.dns.nameservers.set]`): an address, and after blanks a port
/// from 1 to 65535 written in digits; `None` where it is not.
pub(crate) fn server_item(text: &[u8]) -> Option<SocketAddr> {
    let words: Vec<&[u8]> = text
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
        .collect();
    let (address, port) = match words.as_slice() {
        [address] => (*address, DNS_PORT),
        [address, port] => {
            let port = u16::try_from(small_number(port)?).ok()?;
            if port == 0 {
                return None;
            }
            (*address, port)
        }
        _ => return None,
    };
    Some(server_address(address)?.with_port(port))
}

/// A name server as `nameServers` shows it: its address, and its port after
/// a blank where it is not 53 (`r[oosockets.dns.nameservers.get]`).
pub(crate) fn server_text(server: &SocketAddr) -> String {
    let address = Address::of_socket(server).text();
    if server.port() == DNS_PORT {
        address
    } else {
        format!("{address} {}", server.port())
    }
}

#[cfg(test)]
mod tests;

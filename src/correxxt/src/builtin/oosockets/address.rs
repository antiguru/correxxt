//! Hosts, addresses and ports as the package reads and shows them
//! (`r[oosockets.index.hosts]`, `r[oosockets.index.addresses.forms]`,
//! `r[oosockets.index.addresses.shown]`); ports, which the socket classes
//! take.
//!
//! An address is never looked up: [`Address::parse`] answers whether a host
//! is one. A host that is not an address is a name, which only the lookup
//! engine ([`super::lookup`]) resolves.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};

use correxxt_core::ObjRef;
use correxxt_num::Number;

use crate::error::Raised;
use crate::{Failure, Interp};

/// The precision a whole-number argument is read at, the language's default
/// `NUMERIC DIGITS`.
const WHOLE_DIGITS: usize = 9;

/// An IPv4 or IPv6 address, with the zone (an interface's index) of an IPv6
/// one where it has one. An IPv4-mapped IPv6 address is held as the IPv4
/// address it maps (`r[oosockets.index.addresses.mapped]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Address {
    pub(crate) ip: IpAddr,
    /// The IPv6 zone, 0 for none; always 0 for IPv4.
    pub(crate) zone: u32,
}

impl Address {
    /// The address `text` is, or `None` where it is not one, and so a name
    /// (`r[oosockets.index.addresses.forms]`): IPv4 in any form `inet_aton`
    /// reads, the whole text and nothing after it; IPv6 as `inet_pton` reads
    /// it, without brackets, with an optional `%zone`. A zone is an
    /// interface's index, or, for a link-local unicast or multicast address,
    /// its name.
    pub(crate) fn parse(text: &[u8]) -> Option<Address> {
        if let Some(v4) = inet_aton(text) {
            return Some(Address::from(IpAddr::V4(v4)));
        }
        let text = std::str::from_utf8(text).ok()?;
        let (address, zone) = match text.split_once('%') {
            Some((address, zone)) => (address, Some(zone)),
            None => (text, None),
        };
        let v6: Ipv6Addr = address.parse().ok()?;
        let zone = match zone {
            None => 0,
            Some(zone) => zone_index(&v6, zone)?,
        };
        let mut parsed = Address::from(IpAddr::V6(v6));
        if parsed.ip.is_ipv6() {
            parsed.zone = zone;
        }
        Some(parsed)
    }

    /// The address of `socket`, its port dropped.
    pub(crate) fn of_socket(socket: &SocketAddr) -> Address {
        match socket {
            SocketAddr::V4(v4) => Address::from(IpAddr::V4(*v4.ip())),
            SocketAddr::V6(v6) => {
                let mut address = Address::from(IpAddr::V6(*v6.ip()));
                if address.ip.is_ipv6() {
                    address.zone = v6.scope_id();
                }
                address
            }
        }
    }

    /// The socket address of this address and `port`.
    pub(crate) fn with_port(self, port: u16) -> SocketAddr {
        match self.ip {
            IpAddr::V4(v4) => SocketAddr::V4(SocketAddrV4::new(v4, port)),
            IpAddr::V6(v6) => SocketAddr::V6(SocketAddrV6::new(v6, port, 0, self.zone)),
        }
    }

    /// The address as the package shows it (`r[oosockets.index.addresses.shown]`):
    /// IPv4 in dotted decimal, IPv6 in its short form with lower-case digits,
    /// and a zone as its interface's name where the index names one, else as
    /// its number.
    pub(crate) fn text(self) -> String {
        match self.ip {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => {
                let mut shown = ipv6_text(&v6);
                if self.zone != 0 {
                    shown.push('%');
                    match zone_name(&v6, self.zone) {
                        Some(name) => shown.push_str(&name),
                        None => shown.push_str(&self.zone.to_string()),
                    }
                }
                shown
            }
        }
    }
}

impl From<IpAddr> for Address {
    /// An IPv4-mapped IPv6 address becomes the IPv4 address it maps.
    fn from(ip: IpAddr) -> Address {
        let ip = match ip {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            },
            v4 => v4,
        };
        Address { ip, zone: 0 }
    }
}

/// The IPv4 address `text` is in the forms `inet_aton` reads: one to four
/// parts separated by dots, each decimal, octal (a leading `0`) or
/// hexadecimal (`0x`), the last part filling the bytes the others leave. The
/// whole text must be the address: nothing may follow it.
pub(crate) fn inet_aton(text: &[u8]) -> Option<Ipv4Addr> {
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<u32> = Vec::with_capacity(4);
    for part in text.split(|byte| *byte == b'.') {
        if parts.len() == 4 {
            return None;
        }
        parts.push(aton_part(part)?);
    }
    let (last, leading) = parts.split_last()?;
    let mut value: u32 = 0;
    for (index, part) in leading.iter().enumerate() {
        if *part > 0xff {
            return None;
        }
        value |= part << (24 - 8 * u32::try_from(index).ok()?);
    }
    let room = 32 - 8 * u32::try_from(leading.len()).ok()?;
    if room < 32 && *last >= (1 << room) {
        return None;
    }
    Some(Ipv4Addr::from(value | last))
}

/// One part of an `inet_aton` address: its value, `None` where it is empty,
/// has a digit its base does not have, or does not fit 32 bits.
fn aton_part(part: &[u8]) -> Option<u32> {
    let (digits, radix) = match part {
        [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
        [b'0', rest @ ..] if !rest.is_empty() => (rest, 8),
        _ => (part, 10),
    };
    if digits.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(digits).ok()?;
    if !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(text, radix).ok()
}

/// An IPv6 address's short form, as `inet_ntop` writes it: the longest run
/// of two or more zero groups (the first of equal runs) as `::`, the groups
/// in lower-case hexadecimal without leading zeros, and the last 32 bits as
/// an IPv4 address where the first 96 bits are zero (but for `::` and `::1`)
/// or the address is IPv4-mapped.
pub(crate) fn ipv6_text(address: &Ipv6Addr) -> String {
    short_form(address, true)
}

/// An IPv6 address's short form as RFC 5952 writes it
/// (`r[oosockets.dns.record.data]`): as [`ipv6_text`], but the last 32 bits
/// are an IPv4 address only where the address is IPv4-mapped, and the
/// deprecated IPv4-compatible range (`::a.b.c.d`) is in hexadecimal.
pub(crate) fn ipv6_text_rfc5952(address: &Ipv6Addr) -> String {
    short_form(address, false)
}

/// The short form of `address`; `compatible_tail` says whether the
/// IPv4-compatible range ends in an IPv4 address too.
fn short_form(address: &Ipv6Addr, compatible_tail: bool) -> String {
    let groups = address.segments();
    let mut best: Option<(usize, usize)> = None;
    let mut run: Option<(usize, usize)> = None;
    for (index, group) in groups.iter().enumerate() {
        if *group == 0 {
            run = Some(match run {
                Some((start, length)) => (start, length + 1),
                None => (index, 1),
            });
            if let Some((start, length)) = run
                && length >= 2
                && best.is_none_or(|(_, longest)| length > longest)
            {
                best = Some((start, length));
            }
        } else {
            run = None;
        }
    }
    let tail_v4 = (compatible_tail && matches!(best, Some((0, 6))))
        || (matches!(best, Some((0, 5))) && groups[5] == 0xffff);
    let mut text = String::new();
    let mut index = 0;
    while index < 8 {
        if let Some((start, length)) = best
            && index == start
        {
            text.push_str("::");
            index += length;
            continue;
        }
        if tail_v4 && index == 6 {
            if !text.ends_with(':') {
                text.push(':');
            }
            let [a, b] = groups[6].to_be_bytes();
            let [c, d] = groups[7].to_be_bytes();
            text.push_str(&Ipv4Addr::new(a, b, c, d).to_string());
            break;
        }
        if !text.is_empty() && !text.ends_with(':') {
            text.push(':');
        }
        text.push_str(&format!("{:x}", groups[index]));
        index += 1;
    }
    text
}

/// Whether an interface's name may stand for the zone of `address`: a
/// link-local unicast address, or an interface- or link-local multicast one.
fn takes_zone_name(address: &Ipv6Addr) -> bool {
    let first = address.segments()[0];
    first & 0xffc0 == 0xfe80 || first & 0xff0f == 0xff01 || first & 0xff0f == 0xff02
}

/// The index a zone names for `address`: an interface's name, where the
/// address takes one and an interface has it, or a whole number that fits
/// 32 bits.
fn zone_index(address: &Ipv6Addr, zone: &str) -> Option<u32> {
    if takes_zone_name(address)
        && let Some(index) = interface_index(zone)
    {
        return Some(index);
    }
    if !zone
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    if !zone.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    zone.parse().ok()
}

/// The name a zone shows as: its interface's name, where `address` takes one
/// and the index names an interface.
fn zone_name(address: &Ipv6Addr, zone: u32) -> Option<String> {
    if !takes_zone_name(address) {
        return None;
    }
    interface_name(zone)
}

/// The index of the interface named `name`, `None` where there is none.
#[cfg(unix)]
pub(crate) fn interface_index(name: &str) -> Option<u32> {
    if name.is_empty() || name.contains('\0') {
        return None;
    }
    nix::net::if_::if_nametoindex(name)
        .ok()
        .filter(|index| *index != 0)
}

#[cfg(not(unix))]
pub(crate) fn interface_index(_name: &str) -> Option<u32> {
    None
}

/// The name of the interface with index `index`, `None` where there is none.
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
pub(crate) fn interface_name(index: u32) -> Option<String> {
    let interfaces = nix::net::if_::if_nameindex().ok()?;
    interfaces
        .iter()
        .find(|interface| interface.index() == index)
        .map(|interface| interface.name().to_string_lossy().into_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub(crate) fn interface_name(_index: u32) -> Option<String> {
    None
}

/// `host:port`, with brackets around an IPv6 address, as a connected
/// socket's `string` shows its peer.
pub(crate) fn endpoint(host: &[u8], port: u16) -> Vec<u8> {
    let mut text = Vec::with_capacity(host.len() + 8);
    let bracketed = host.contains(&b':');
    if bracketed {
        text.push(b'[');
    }
    text.extend_from_slice(host);
    if bracketed {
        text.push(b']');
    }
    text.push(b':');
    text.extend_from_slice(port.to_string().as_bytes());
    text
}

/// A port where a socket connects or sends: a number, or a service's name
/// that the lookup engine resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Port {
    Number(u16),
    Service(Vec<u8>),
}

/// The string value of an argument (`r[oosockets.index.arguments.string]`):
/// a string's own bytes, and for any other object the string its `STRING`
/// answers, as `.nil` answers `The NIL object`.
pub(crate) fn text_argument(interp: &mut Interp, value: ObjRef) -> Result<Vec<u8>, Failure> {
    interp.string_representation(value)
}

/// A host argument: its string value, 88.908 where that is empty.
pub(crate) fn host_argument(
    interp: &mut Interp,
    value: ObjRef,
    name: &str,
) -> Result<Vec<u8>, Failure> {
    let text = text_argument(interp, value)?;
    if text.is_empty() {
        return Err(Raised::syntax(88, 908, vec![name.as_bytes().to_vec()]).into());
    }
    Ok(text)
}

/// The whole number `text` is, `None` where it is not one at the default
/// precision.
pub(crate) fn whole(text: &[u8]) -> Option<i64> {
    Number::parse_bytes(text)?.whole_value(WHOLE_DIGITS)
}

/// 88.907 for port `text` out of 0 to 65535.
fn port_out_of_range(name: &str, text: &[u8]) -> Failure {
    Raised::syntax(
        88,
        907,
        vec![
            name.as_bytes().to_vec(),
            b"0".to_vec(),
            b"65535".to_vec(),
            text.to_vec(),
        ],
    )
    .into()
}

/// A port where a socket is made to listen or receive: a whole number from 0
/// to 65535 (88.903, 88.907); 0 asks the system for a free one.
pub(crate) fn listening_port(
    interp: &mut Interp,
    value: ObjRef,
    name: &str,
) -> Result<u16, Failure> {
    let text = text_argument(interp, value)?;
    let Some(number) = whole(&text) else {
        return Err(Raised::syntax(88, 903, vec![name.as_bytes().to_vec(), text]).into());
    };
    u16::try_from(number).map_err(|_| port_out_of_range(name, &text))
}

/// A port where a socket connects or sends: 88.908 where empty; a whole
/// number from 0 to 65535 (88.907 out of it); any other string a service's
/// name.
pub(crate) fn connecting_port(
    interp: &mut Interp,
    value: ObjRef,
    name: &str,
) -> Result<Port, Failure> {
    let text = text_argument(interp, value)?;
    if text.is_empty() {
        return Err(Raised::syntax(88, 908, vec![name.as_bytes().to_vec()]).into());
    }
    match whole(&text) {
        Some(number) => u16::try_from(number)
            .map(Port::Number)
            .map_err(|_| port_out_of_range(name, &text)),
        None => Ok(Port::Service(text)),
    }
}

#[cfg(test)]
mod tests;

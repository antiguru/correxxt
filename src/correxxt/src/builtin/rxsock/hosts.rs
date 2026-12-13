//! Host lookups for `SockGetHostByName` and `SockGetHostByAddr`
//! (`r[rxsock.sockets.host]`), through the system's resolver: `getaddrinfo`
//! and `getnameinfo` (`dns-lookup`), which consult every source the host's
//! name service configuration names. They give the official name and the
//! addresses in the resolver's order, and a lookup reports no other names of
//! the host, which `r[rxsock.sockets.host]` allows.

#[cfg(unix)]
use libc::{AI_CANONNAME, NI_NAMEREQD};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
#[cfg(windows)]
const AI_CANONNAME: i32 = windows_sys::Win32::Networking::WinSock::AI_CANONNAME.cast_signed();
#[cfg(windows)]
const NI_NAMEREQD: i32 = windows_sys::Win32::Networking::WinSock::NI_NAMEREQD.cast_signed();

use super::inet_aton;

/// What a lookup found.
pub(super) struct Host {
    pub(super) name: Vec<u8>,
    pub(super) addresses: Vec<Ipv4Addr>,
}

/// The `AF_INET` host `name`, `None` where the lookup finds nothing.
pub(super) fn by_name(name: &[u8]) -> Option<Host> {
    // glibc's `__nss_hostname_digits_dots`: a name of digits and dots, not
    // ending in a dot, is an address or nothing.
    if name.first().is_some_and(u8::is_ascii_digit)
        && name
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
        && name.last() != Some(&b'.')
    {
        return inet_aton(name).map(|address| Host {
            name: name.to_vec(),
            addresses: vec![address],
        });
    }
    // A name `inet_aton` reads that the digits-and-dots test let through
    // (`0x7f.1`) is a name to the resolver, which `getaddrinfo` would read as
    // an address instead.
    if name.is_empty() || inet_aton(name).is_some() {
        return None;
    }
    by_name_in_resolver(name)
}

fn by_name_in_resolver(name: &[u8]) -> Option<Host> {
    let name = std::str::from_utf8(name).ok()?;
    let hints = dns_lookup::AddrInfoHints {
        flags: AI_CANONNAME,
        address: dns_lookup::AddrFamily::Inet.into(),
        socktype: dns_lookup::SockType::Stream.into(),
        protocol: 0,
    };
    let answers = dns_lookup::getaddrinfo(Some(name), None, Some(hints)).ok()?;
    let mut canonical = None;
    let mut addresses = Vec::new();
    for info in answers.flatten() {
        if canonical.is_none() {
            canonical = info.canonname.clone();
        }
        if let SocketAddr::V4(v4) = info.sockaddr {
            addresses.push(*v4.ip());
        }
    }
    if addresses.is_empty() {
        return None;
    }
    Some(Host {
        name: canonical.unwrap_or_else(|| name.to_owned()).into_bytes(),
        addresses,
    })
}

/// The host whose `AF_INET` address is `address`, `None` where the lookup
/// finds nothing.
pub(super) fn by_addr(address: Ipv4Addr) -> Option<Host> {
    let socket = SocketAddr::V4(SocketAddrV4::new(address, 0));
    let (name, _) = dns_lookup::getnameinfo(&socket, NI_NAMEREQD).ok()?;
    if name.parse::<IpAddr>().is_ok() {
        return None;
    }
    Some(Host {
        name: name.into_bytes(),
        addresses: vec![address],
    })
}

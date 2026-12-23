//! Socket options (`spec/src/oosockets/options.md`): `option`, `options`
//! and the class method `options` of every socket class, and the attributes
//! that are options (`noDelay`, `keepAlive` and its three numbers, `linger`,
//! `receiveBufferSize`, `sendBufferSize`).
//!
//! The names are one table, the same for every class
//! (`r[oosockets.options.names]`). What a name is for a class is
//! [`role`]: the system's option, an attribute the package keeps, a value the
//! package answers itself, or a name that is not this kind of socket's. A
//! socket class gives the engine an [`OptionSocket`]: its class, its
//! descriptors (none once closed), what its failures name, its timeouts and
//! the option state it keeps ([`Kept`]). The datagram and DTLS classes add a
//! [`Class`] each, their rows in [`role`] and [`own`], and an
//! `OptionSocket` of their sockets.

use std::time::Duration;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;
use correxxt_num::Number;
use rustix::fd::OwnedFd;
use rustix::net::AddressFamily;

use super::address;
use super::error::{self, Layer, NetError, Subject};
use super::stream::{self, Answered, check_count};
use super::transport;
use crate::error::Raised;
use crate::{Failure, Interp};

/// A socket class, as far as its options go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// `TCPSocket` (and `TLSSocket`).
    Tcp,
    /// `TCPServerSocket` (and `TLSServerSocket`).
    TcpServer,
    /// `UnixSocket`.
    Unix,
    /// `UnixServerSocket`.
    UnixServer,
    /// `UDPSocket`.
    Udp,
    /// `MulticastSocket`.
    Multicast,
}

impl Class {
    fn id(self) -> &'static str {
        match self {
            Class::Tcp => "TCPSocket",
            Class::TcpServer => "TCPServerSocket",
            Class::Unix => "UnixSocket",
            Class::UnixServer => "UnixServerSocket",
            Class::Udp => "UDPSocket",
            Class::Multicast => "MulticastSocket",
        }
    }

    /// Whether its sockets are datagram sockets, which have no connection to
    /// keep alive or to linger on (`r[oosockets.options.datagram]`).
    fn datagram(self) -> bool {
        matches!(self, Class::Udp | Class::Multicast)
    }

    fn server(self) -> bool {
        matches!(self, Class::TcpServer | Class::UnixServer)
    }

    fn unix(self) -> bool {
        matches!(self, Class::Unix | Class::UnixServer)
    }

    /// The class of TCP of the same kind, which has what a Unix domain
    /// socket refuses.
    fn of_tcp(self) -> &'static str {
        if self.server() {
            "TCPServerSocket"
        } else {
            "TCPSocket"
        }
    }
}

/// The names of the options, the same on every system and for every class
/// (`r[oosockets.options.names]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Name {
    Ipv6Tclass,
    Ipv6UnicastHops,
    Ipv6V6only,
    IpTos,
    IpTtl,
    Broadcast,
    Debug,
    DontRoute,
    Error,
    KeepAlive,
    Linger,
    OobInline,
    RcvBuf,
    RcvLowat,
    RcvTimeo,
    ReuseAddr,
    ReusePort,
    SndBuf,
    SndLowat,
    SndTimeo,
    Type,
    UseLoopback,
    KeepCnt,
    KeepIdle,
    KeepIntvl,
    NoDelay,
}

/// Every name, with its text.
const NAMES: [(&str, Name); 26] = [
    ("IPV6_TCLASS", Name::Ipv6Tclass),
    ("IPV6_UNICAST_HOPS", Name::Ipv6UnicastHops),
    ("IPV6_V6ONLY", Name::Ipv6V6only),
    ("IP_TOS", Name::IpTos),
    ("IP_TTL", Name::IpTtl),
    ("SO_BROADCAST", Name::Broadcast),
    ("SO_DEBUG", Name::Debug),
    ("SO_DONTROUTE", Name::DontRoute),
    ("SO_ERROR", Name::Error),
    ("SO_KEEPALIVE", Name::KeepAlive),
    ("SO_LINGER", Name::Linger),
    ("SO_OOBINLINE", Name::OobInline),
    ("SO_RCVBUF", Name::RcvBuf),
    ("SO_RCVLOWAT", Name::RcvLowat),
    ("SO_RCVTIMEO", Name::RcvTimeo),
    ("SO_REUSEADDR", Name::ReuseAddr),
    ("SO_REUSEPORT", Name::ReusePort),
    ("SO_SNDBUF", Name::SndBuf),
    ("SO_SNDLOWAT", Name::SndLowat),
    ("SO_SNDTIMEO", Name::SndTimeo),
    ("SO_TYPE", Name::Type),
    ("SO_USELOOPBACK", Name::UseLoopback),
    ("TCP_KEEPCNT", Name::KeepCnt),
    ("TCP_KEEPIDLE", Name::KeepIdle),
    ("TCP_KEEPINTVL", Name::KeepIntvl),
    ("TCP_NODELAY", Name::NoDelay),
];

impl Name {
    fn text(self) -> &'static str {
        NAMES
            .iter()
            .find(|(_, name)| *name == self)
            .map_or("", |(text, _)| text)
    }

    /// The name `text` is, in any case.
    fn find(text: &[u8]) -> Option<Name> {
        NAMES
            .iter()
            .find(|(known, _)| text.eq_ignore_ascii_case(known.as_bytes()))
            .map(|(_, name)| *name)
    }

    /// The slot of a keep-alive number in [`Kept::keep`].
    fn keep_slot(self) -> Option<usize> {
        match self {
            Name::KeepIdle => Some(0),
            Name::KeepIntvl => Some(1),
            Name::KeepCnt => Some(2),
            _ => None,
        }
    }
}

/// The names of TCP and IP, which a Unix domain socket refuses
/// (`r[oosockets.options.unix]`).
const NOT_UNIX: [Name; 14] = [
    Name::NoDelay,
    Name::KeepIdle,
    Name::KeepIntvl,
    Name::KeepCnt,
    Name::KeepAlive,
    Name::OobInline,
    Name::IpTos,
    Name::IpTtl,
    Name::Ipv6Tclass,
    Name::Ipv6UnicastHops,
    Name::Ipv6V6only,
    Name::Broadcast,
    Name::DontRoute,
    Name::UseLoopback,
];

/// The names of connections that a datagram socket's `options` leaves out
/// (`r[oosockets.options.datagram]`).
const NOT_DATAGRAM: [Name; 7] = [
    Name::NoDelay,
    Name::KeepIdle,
    Name::KeepIntvl,
    Name::KeepCnt,
    Name::KeepAlive,
    Name::OobInline,
    Name::Linger,
];

/// Whether `options` of a socket of `class` lists `name`
/// (`r[oosockets.options.options]`).
fn listed(class: Class, name: Name) -> bool {
    role(class, name) != Role::Refused && !(class.datagram() && NOT_DATAGRAM.contains(&name))
}

/// What a name is for a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// Not this kind of socket's (88.938; `.nil` in the tables).
    Refused,
    /// The system's option of the socket.
    System,
    /// The system's option, read as an attribute once the socket is closed.
    Attribute,
    /// A value the package answers itself, closed or not.
    Own,
}

fn role(class: Class, name: Name) -> Role {
    if class.unix() && NOT_UNIX.contains(&name) {
        return Role::Refused;
    }
    match name {
        Name::ReuseAddr | Name::ReusePort | Name::Linger | Name::RcvTimeo | Name::SndTimeo => {
            Role::Own
        }
        Name::RcvBuf | Name::SndBuf => Role::Attribute,
        Name::Broadcast if class.datagram() => Role::Attribute,
        Name::KeepAlive | Name::NoDelay | Name::KeepIdle | Name::KeepIntvl | Name::KeepCnt
            if !class.server() && !class.datagram() =>
        {
            Role::Attribute
        }
        _ => Role::System,
    }
}

/// The option state a socket keeps itself: `linger` and the keep-alive
/// numbers as set (`r[oosockets.options.linger]`, `r[oosockets.options.keepalive]`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Kept {
    /// `linger`: its text as set, and the time; `None` while `.nil`.
    pub(crate) linger: Option<(Vec<u8>, Duration)>,
    /// `keepAliveIdle`, `keepAliveInterval`, `keepAliveCount` as set.
    keep: [Option<u32>; 3],
}

/// A socket, as the option engine sees it.
pub(crate) struct OptionSocket<'a> {
    pub(crate) class: Class,
    pub(crate) layer: Layer,
    /// The socket's descriptors, the first answering reads; none once
    /// closed.
    pub(crate) descriptors: Vec<&'a OwnedFd>,
    /// What its failures name: the hosts and the port.
    pub(crate) hosts: Vec<Vec<u8>>,
    pub(crate) port: Option<Vec<u8>>,
    /// The read (or accept) and write timeouts, in milliseconds (0: none).
    pub(crate) timeouts: [u64; 2],
    pub(crate) kept: &'a mut Kept,
}

/// An option's value: its text, or `.nil`.
pub(crate) type Value = Option<Vec<u8>>;

impl OptionSocket<'_> {
    fn closed(&self) -> bool {
        self.descriptors.is_empty()
    }

    /// The `SYNTAX` 48.3 (48.4) of `error`, its words after `prefix` where
    /// there is one.
    fn failure(&self, prefix: Option<Name>, error: NetError) -> Failure {
        let mut error = error;
        if let Some(name) = prefix {
            error.what = format!("{}: {}", name.text(), error.what);
        }
        error::raise(
            self.layer,
            &error,
            Subject {
                hosts: &self.hosts,
                port: self.port.as_deref(),
            },
        )
    }

    /// The failure of a use of the closed socket; the same words for a
    /// server, after the option's name (`r[oosockets.options.closed]`).
    fn closed_failure(&self, prefix: Option<Name>) -> Failure {
        self.failure(prefix, closed_error())
    }
}

/// A use of a socket that is closed (`r[oosockets.options.closed]`).
pub(crate) fn closed_error() -> NetError {
    NetError {
        what: "socket is closed".to_owned(),
        kind: error::Kind::Closed,
        ..NetError::os(transport::EBADF)
    }
}

/// Why the system did not take or give an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sys {
    /// The call failed with this `errno`.
    Os(i32),
    /// This system has no such option (`r[oosockets.options.absent]`).
    Absent,
}

fn sys_error(sys: Sys) -> NetError {
    match sys {
        Sys::Os(errno) => NetError::os(errno),
        Sys::Absent => NetError {
            what: "not supported on this system".to_owned(),
            ..NetError::os(enoprotoopt())
        },
    }
}

fn enoprotoopt() -> i32 {
    #[cfg(unix)]
    {
        libc::ENOPROTOOPT
    }
    #[cfg(windows)]
    {
        windows_sys::Win32::Networking::WinSock::WSAENOPROTOOPT
    }
}

fn einval() -> i32 {
    rustix::io::Errno::INVAL.raw_os_error()
}

// --- The system's options -----------------------------------------------------------

/// The number `rxsock` knows a socket-level option by, which its option calls
/// take on every system.
fn socket_level(name: Name) -> Option<i32> {
    Some(match name {
        Name::Debug => 1,
        Name::Type => 3,
        Name::Error => 4,
        Name::DontRoute => 5,
        Name::Broadcast => 6,
        Name::SndBuf => 7,
        Name::RcvBuf => 8,
        Name::KeepAlive => 9,
        Name::OobInline => 10,
        Name::RcvLowat => 18,
        Name::SndLowat => 19,
        Name::UseLoopback => 64,
        _ => return None,
    })
}

/// Whether `socket` is a socket of IPv6.
fn over_ipv6(socket: &OwnedFd) -> bool {
    rustix::net::getsockname(socket)
        .is_ok_and(|address| address.address_family() == AddressFamily::INET6)
}

/// The option of `socket`'s family that `name` stands for: the two names of
/// a pair are one option (`r[oosockets.options.family]`).
fn of_family(name: Name, socket: &OwnedFd) -> Name {
    let v6 = over_ipv6(socket);
    match name {
        Name::IpTos | Name::Ipv6Tclass => {
            if v6 {
                Name::Ipv6Tclass
            } else {
                Name::IpTos
            }
        }
        Name::IpTtl | Name::Ipv6UnicastHops => {
            if v6 {
                Name::Ipv6UnicastHops
            } else {
                Name::IpTtl
            }
        }
        other => other,
    }
}

fn os(error: rustix::io::Errno) -> Sys {
    Sys::Os(error.raw_os_error())
}

/// Whether this system has `SO_USELOOPBACK`: Linux has not (64 is another
/// option there), nor has Windows.
const HAS_USELOOPBACK: bool = !cfg!(any(target_os = "linux", target_os = "android", windows));

/// The system's value of `name` on `socket`, as the option shows it.
fn sys_read(name: Name, socket: &OwnedFd) -> Result<Vec<u8>, Sys> {
    let name = of_family(name, socket);
    if name == Name::UseLoopback && !HAS_USELOOPBACK {
        return Err(Sys::Absent);
    }
    if let Some(number) = socket_level(name) {
        let text = crate::builtin::rxsock_sys::get_option(transport::raw(socket), Some(number))
            .map_err(Sys::Os)?;
        if name == Name::Error {
            // The error's name, the same on every system, or 0.
            return Ok(match text.parse::<i32>() {
                Ok(0) | Err(_) => b"0".to_vec(),
                Ok(errno) => NetError::os(errno).name.into_bytes(),
            });
        }
        return Ok(text.into_bytes());
    }
    let number: u64 = match name {
        Name::NoDelay => u64::from(rustix::net::sockopt::tcp_nodelay(socket).map_err(os)?),
        Name::KeepIdle => keep_idle(socket)?,
        Name::KeepIntvl => keep_interval(socket)?,
        Name::KeepCnt => keep_count(socket)?,
        Name::IpTos => ip_tos(socket)?,
        Name::Ipv6Tclass => ipv6_tclass(socket)?,
        Name::IpTtl => u64::from(rustix::net::sockopt::ip_ttl(socket).map_err(os)?),
        Name::Ipv6UnicastHops => {
            u64::from(rustix::net::sockopt::ipv6_unicast_hops(socket).map_err(os)?)
        }
        Name::Ipv6V6only => u64::from(rustix::net::sockopt::ipv6_v6only(socket).map_err(os)?),
        _ => return Err(Sys::Absent),
    };
    Ok(number.to_string().into_bytes())
}

/// Sets the system's option `name` of `socket` to `value`.
fn sys_write(name: Name, socket: &OwnedFd, value: i64) -> Result<(), Sys> {
    let name = of_family(name, socket);
    if name == Name::UseLoopback && !HAS_USELOOPBACK {
        return Err(Sys::Absent);
    }
    let in_range = |value: i64| u32::try_from(value).map_err(|_| Sys::Os(einval()));
    if let Some(number) = socket_level(name) {
        // As C passes an `int`.
        let value = i32::try_from(value).map_err(|_| Sys::Os(einval()))?;
        return crate::builtin::rxsock_sys::set_option(
            transport::raw(socket),
            number,
            value,
            (0, 0),
        )
        .map_err(Sys::Os);
    }
    match name {
        Name::NoDelay => rustix::net::sockopt::set_tcp_nodelay(socket, value != 0).map_err(os),
        Name::KeepIdle => set_keep_idle(socket, in_range(value)?),
        Name::KeepIntvl => set_keep_interval(socket, in_range(value)?),
        Name::KeepCnt => set_keep_count(socket, in_range(value)?),
        Name::IpTos => set_ip_tos(socket, value),
        Name::Ipv6Tclass => set_ipv6_tclass(socket, in_range(value)?),
        Name::IpTtl if value == -1 => default_ttl(socket),
        Name::IpTtl => rustix::net::sockopt::set_ip_ttl(socket, in_range(value)?).map_err(os),
        Name::Ipv6UnicastHops => {
            // -1 is the system's default, which `None` asks for.
            let hops = match value {
                -1 => None,
                _ => Some(u8::try_from(value).map_err(|_| Sys::Os(einval()))?),
            };
            rustix::net::sockopt::set_ipv6_unicast_hops(socket, hops).map_err(os)
        }
        _ => Err(Sys::Absent),
    }
}

/// `IP_TTL` set to -1, as `IPV6_UNICAST_HOPS` of -1 asks of an IPv4 socket:
/// the system's default where the system takes -1 for it.
#[cfg(unix)]
fn default_ttl(socket: &OwnedFd) -> Result<(), Sys> {
    crate::builtin::rxsock_sys::set_int(transport::raw(socket), libc::IPPROTO_IP, libc::IP_TTL, -1)
        .map_err(Sys::Os)
}

#[cfg(windows)]
fn default_ttl(_socket: &OwnedFd) -> Result<(), Sys> {
    Err(Sys::Os(einval()))
}

#[cfg(not(any(target_os = "haiku", target_os = "nto", target_os = "openbsd")))]
fn keep_idle(socket: &OwnedFd) -> Result<u64, Sys> {
    Ok(rustix::net::sockopt::tcp_keepidle(socket)
        .map_err(os)?
        .as_secs())
}

#[cfg(any(target_os = "haiku", target_os = "nto", target_os = "openbsd"))]
fn keep_idle(_socket: &OwnedFd) -> Result<u64, Sys> {
    Err(Sys::Absent)
}

#[cfg(not(any(target_os = "haiku", target_os = "nto", target_os = "openbsd")))]
fn set_keep_idle(socket: &OwnedFd, seconds: u32) -> Result<(), Sys> {
    rustix::net::sockopt::set_tcp_keepidle(socket, Duration::from_secs(u64::from(seconds)))
        .map_err(os)
}

#[cfg(any(target_os = "haiku", target_os = "nto", target_os = "openbsd"))]
fn set_keep_idle(_socket: &OwnedFd, _seconds: u32) -> Result<(), Sys> {
    Err(Sys::Absent)
}

#[cfg(not(any(
    target_os = "haiku",
    target_os = "nto",
    target_os = "openbsd",
    target_os = "redox"
)))]
mod keep_numbers {
    use super::{Duration, OwnedFd, Sys, os};

    pub(super) fn keep_interval(socket: &OwnedFd) -> Result<u64, Sys> {
        Ok(rustix::net::sockopt::tcp_keepintvl(socket)
            .map_err(os)?
            .as_secs())
    }

    pub(super) fn set_keep_interval(socket: &OwnedFd, seconds: u32) -> Result<(), Sys> {
        rustix::net::sockopt::set_tcp_keepintvl(socket, Duration::from_secs(u64::from(seconds)))
            .map_err(os)
    }

    pub(super) fn keep_count(socket: &OwnedFd) -> Result<u64, Sys> {
        Ok(u64::from(
            rustix::net::sockopt::tcp_keepcnt(socket).map_err(os)?,
        ))
    }

    pub(super) fn set_keep_count(socket: &OwnedFd, count: u32) -> Result<(), Sys> {
        rustix::net::sockopt::set_tcp_keepcnt(socket, count).map_err(os)
    }
}

#[cfg(any(
    target_os = "haiku",
    target_os = "nto",
    target_os = "openbsd",
    target_os = "redox"
))]
mod keep_numbers {
    use super::{OwnedFd, Sys};

    pub(super) fn keep_interval(_socket: &OwnedFd) -> Result<u64, Sys> {
        Err(Sys::Absent)
    }

    pub(super) fn set_keep_interval(_socket: &OwnedFd, _seconds: u32) -> Result<(), Sys> {
        Err(Sys::Absent)
    }

    pub(super) fn keep_count(_socket: &OwnedFd) -> Result<u64, Sys> {
        Err(Sys::Absent)
    }

    pub(super) fn set_keep_count(_socket: &OwnedFd, _count: u32) -> Result<(), Sys> {
        Err(Sys::Absent)
    }
}

use keep_numbers::{keep_count, keep_interval, set_keep_count, set_keep_interval};

/// Where the system has `IP_TOS` by name.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
mod tos {
    use super::{OwnedFd, Sys, einval, os};

    pub(super) fn ip_tos(socket: &OwnedFd) -> Result<u64, Sys> {
        Ok(u64::from(rustix::net::sockopt::ip_tos(socket).map_err(os)?))
    }

    /// The type of service is one byte: a value past it is one the system
    /// does not take.
    pub(super) fn set_ip_tos(socket: &OwnedFd, value: i64) -> Result<(), Sys> {
        let value = u8::try_from(value).map_err(|_| Sys::Os(einval()))?;
        rustix::net::sockopt::set_ip_tos(socket, value).map_err(os)
    }
}

/// Windows has `IP_TOS` over IPv4, read back but without effect unless the
/// system is set up for it (`r[oosockets.options.absent]`).
#[cfg(windows)]
mod tos {
    use super::{OwnedFd, Sys, einval};

    fn sys(error: std::io::Error) -> Sys {
        Sys::Os(error.raw_os_error().unwrap_or_else(einval))
    }

    pub(super) fn ip_tos(socket: &OwnedFd) -> Result<u64, Sys> {
        Ok(u64::from(
            socket2::SockRef::from(socket).tos_v4().map_err(sys)?,
        ))
    }

    /// The type of service is one byte: a value past it is one the system
    /// does not take.
    pub(super) fn set_ip_tos(socket: &OwnedFd, value: i64) -> Result<(), Sys> {
        let value = u8::try_from(value).map_err(|_| Sys::Os(einval()))?;
        socket2::SockRef::from(socket)
            .set_tos_v4(u32::from(value))
            .map_err(sys)
    }
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
)))]
mod tos {
    use super::{OwnedFd, Sys};

    pub(super) fn ip_tos(_socket: &OwnedFd) -> Result<u64, Sys> {
        Err(Sys::Absent)
    }

    pub(super) fn set_ip_tos(_socket: &OwnedFd, _value: i64) -> Result<(), Sys> {
        Err(Sys::Absent)
    }
}

use tos::{ip_tos, set_ip_tos};

/// Where the system has `IPV6_TCLASS` by name; Windows has no traffic class
/// over IPv6 (`r[oosockets.options.absent]`).
#[cfg(not(any(
    windows,
    target_os = "solaris",
    target_os = "illumos",
    target_os = "espidf",
    target_os = "haiku",
    target_os = "horizon",
    target_os = "redox",
    target_os = "vita"
)))]
mod tclass {
    use super::{OwnedFd, Sys, os};

    pub(super) fn ipv6_tclass(socket: &OwnedFd) -> Result<u64, Sys> {
        Ok(u64::from(
            rustix::net::sockopt::ipv6_tclass(socket).map_err(os)?,
        ))
    }

    pub(super) fn set_ipv6_tclass(socket: &OwnedFd, value: u32) -> Result<(), Sys> {
        rustix::net::sockopt::set_ipv6_tclass(socket, value).map_err(os)
    }
}

#[cfg(any(
    windows,
    target_os = "solaris",
    target_os = "illumos",
    target_os = "espidf",
    target_os = "haiku",
    target_os = "horizon",
    target_os = "redox",
    target_os = "vita"
))]
mod tclass {
    use super::{OwnedFd, Sys};

    pub(super) fn ipv6_tclass(_socket: &OwnedFd) -> Result<u64, Sys> {
        Err(Sys::Absent)
    }

    pub(super) fn set_ipv6_tclass(_socket: &OwnedFd, _value: u32) -> Result<(), Sys> {
        Err(Sys::Absent)
    }
}

use tclass::{ipv6_tclass, set_ipv6_tclass};

// --- Values -----------------------------------------------------------------------

/// Milliseconds of `limit`, to the nearest (0: none).
pub(crate) fn millis(limit: Option<Duration>) -> u64 {
    limit.map_or(0, |limit| {
        u64::try_from(limit.as_micros().saturating_add(500) / 1000).unwrap_or(u64::MAX)
    })
}

/// The value the package answers itself for `name` of `socket`
/// (`r[oosockets.options.own]`).
fn own(socket: &OptionSocket<'_>, name: Name) -> Vec<u8> {
    match name {
        Name::ReuseAddr if socket.class.server() || socket.class == Class::Multicast => {
            b"1".to_vec()
        }
        Name::ReusePort if socket.class == Class::Multicast => b"1".to_vec(),
        Name::ReuseAddr | Name::ReusePort => b"0".to_vec(),
        Name::Linger => match (&socket.kept.linger, socket.class.server()) {
            (Some((text, _)), false) => {
                let mut shown = b"1 ".to_vec();
                shown.extend_from_slice(text);
                shown
            }
            _ => b"0 0".to_vec(),
        },
        Name::RcvTimeo => socket.timeouts[0].to_string().into_bytes(),
        Name::SndTimeo if !socket.class.server() => socket.timeouts[1].to_string().into_bytes(),
        _ => b"0".to_vec(),
    }
}

/// What an attribute's name reads once the socket is closed
/// (`r[oosockets.options.closed]`).
fn when_closed(socket: &OptionSocket<'_>, name: Name) -> Value {
    match name.keep_slot() {
        Some(slot) => socket.kept.keep[slot].map(|number| number.to_string().into_bytes()),
        None => Some(b"0".to_vec()),
    }
}

/// `option(name)` of `socket` (`r[oosockets.options.option]`).
fn read(socket: &OptionSocket<'_>, name: Name) -> Result<Value, Failure> {
    match role(socket.class, name) {
        Role::Refused => Err(refused(socket.class, name.text(), socket.class.of_tcp())),
        Role::Own => Ok(Some(own(socket, name))),
        Role::Attribute if socket.closed() => Ok(when_closed(socket, name)),
        Role::Attribute | Role::System => {
            let Some(first) = socket.descriptors.first() else {
                return Err(socket.closed_failure(Some(name)));
            };
            sys_read(name, first)
                .map(Some)
                .map_err(|sys| socket.failure(Some(name), sys_error(sys)))
        }
    }
}

/// 88.938: `what` is not this kind of socket's, and is a socket's of class
/// `instead` (`r[oosockets.options.unix]`).
fn refused(class: Class, what: &str, instead: &str) -> Failure {
    let with = format!("a {}", class.id());
    let instead = format!("a {instead}");
    Raised::syntax(
        88,
        938,
        vec![
            what.as_bytes().to_vec(),
            with.into_bytes(),
            instead.into_bytes(),
        ],
    )
    .into()
}

/// 88.936: `name` can only be read.
fn read_only(name: Name) -> Failure {
    Raised::syntax(88, 936, vec![name.text().as_bytes().to_vec()]).into()
}

/// 88.937: `name` is set by `through`.
fn set_through(what: &str, through: &str) -> Failure {
    Raised::syntax(
        88,
        937,
        vec![what.as_bytes().to_vec(), through.as_bytes().to_vec()],
    )
    .into()
}

/// A whole number argument (88.903).
fn whole_value(name: &str, text: &[u8]) -> Result<i64, Failure> {
    address::whole(text).ok_or_else(|| {
        Raised::syntax(88, 903, vec![name.as_bytes().to_vec(), text.to_vec()]).into()
    })
}

/// A positive whole number argument (88.905).
fn positive_value(name: &str, text: &[u8]) -> Result<i64, Failure> {
    match address::whole(text) {
        Some(number) if number > 0 => Ok(number),
        _ => Err(Raised::syntax(88, 905, vec![name.as_bytes().to_vec(), text.to_vec()]).into()),
    }
}

/// 88.927 for a value that is not exactly 0 or 1.
fn logical(name: &str, text: &[u8]) -> Result<bool, Failure> {
    match text {
        b"1" => Ok(true),
        b"0" => Ok(false),
        _ => Err(Raised::syntax(88, 927, vec![name.as_bytes().to_vec(), text.to_vec()]).into()),
    }
}

/// A number of seconds that is not negative, as a time; `None` for one
/// that is not such a number, and an endless time for one past any clock.
pub(crate) fn seconds_of(text: &[u8]) -> Option<Duration> {
    let number = Number::parse_bytes(text)?;
    if number.signum() < 0 {
        return None;
    }
    // The decimal form at full precision reads as a float; one past a
    // float's range is endless.
    let seconds: f64 = number
        .format(u64::try_from(correxxt_num::DIGITS64).unwrap_or(20))
        .parse()
        .unwrap_or(f64::INFINITY);
    Some(Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
}

/// `SO_LINGER`'s value: on or off, `1` or `0`, and the seconds, a number
/// that is not negative, fractions allowed as for `linger`
/// (`r[oosockets.options.linger]`). On with 0 seconds is `abort`'s.
fn linger_value(text: &[u8]) -> Result<Option<(Vec<u8>, Duration)>, Failure> {
    let words: Vec<&[u8]> = text
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    let parsed = match words.as_slice() {
        [on, seconds] => address::whole(on)
            .filter(|on| *on == 0 || *on == 1)
            .zip(seconds_of(seconds).map(|time| (seconds.to_vec(), time))),
        _ => None,
    };
    match parsed {
        Some((0, _)) => Ok(None),
        Some((_, (_, time))) if time.is_zero() => Err(set_through(
            "SO_LINGER on with 0 seconds",
            "the abort method",
        )),
        Some((_, seconds)) => Ok(Some(seconds)),
        None => {
            let mut found =
                b"must be 1 or 0 for on or off and a number of seconds; found ".to_vec();
            found.extend_from_slice(text);
            Err(Raised::syntax(88, 917, vec![b"value".to_vec(), found]).into())
        }
    }
}

/// The number a value of `name` is, as the option takes it, for a socket of
/// `class`.
fn number_value(class: Class, name: Name, text: &[u8]) -> Result<i64, Failure> {
    match name {
        // A server's and a datagram socket's buffer sizes take what the
        // attributes take (`r[oosockets.options.sizes]`).
        Name::RcvBuf if class.server() || class.datagram() => {
            positive_value("receiveBufferSize", text)
        }
        Name::SndBuf if class.server() || class.datagram() => {
            positive_value("sendBufferSize", text)
        }
        Name::KeepIdle | Name::KeepIntvl | Name::KeepCnt => positive_value("value", text),
        Name::Broadcast
        | Name::Debug
        | Name::DontRoute
        | Name::KeepAlive
        | Name::OobInline
        | Name::UseLoopback
        | Name::NoDelay => {
            let number = whole_value("value", text)?;
            if number == 0 || number == 1 {
                Ok(number)
            } else {
                Err(Raised::syntax(88, 927, vec![b"value".to_vec(), text.to_vec()]).into())
            }
        }
        Name::IpTos | Name::Ipv6Tclass => bounded_value(text, 0, 255),
        Name::IpTtl => bounded_value(text, 1, 255),
        Name::Ipv6UnicastHops => bounded_value(text, -1, 255),
        _ => whole_value("value", text),
    }
}

/// A whole number from `low` to `high` (88.907 outside them), by the name
/// the program gave, whichever family's option it then sets
/// (`r[oosockets.options.range]`).
fn bounded_value(text: &[u8], low: i64, high: i64) -> Result<i64, Failure> {
    let number = whole_value("value", text)?;
    if (low..=high).contains(&number) {
        return Ok(number);
    }
    let bounds = [low, high].map(|bound| bound.to_string().into_bytes());
    let [low, high] = bounds;
    Err(Raised::syntax(88, 907, vec![b"value".to_vec(), low, high, text.to_vec()]).into())
}

/// Sets the system's option `name` to `number` on every descriptor of
/// `socket` that has it: the first one's failure is the call's.
fn apply(socket: &OptionSocket<'_>, name: Name, number: i64) -> Result<(), Sys> {
    let mut descriptors = socket.descriptors.iter();
    let Some(first) = descriptors.next() else {
        return Err(Sys::Os(transport::EBADF));
    };
    sys_write(name, first, number)?;
    for other in descriptors {
        let _ = sys_write(name, other, number);
    }
    Ok(())
}

/// `option(name, value)` of `socket`: sets the option, and answers what it
/// is then (`r[oosockets.options.option]`).
fn write(socket: &mut OptionSocket<'_>, name: Name, text: &[u8]) -> Result<Value, Failure> {
    let class = socket.class;
    if role(class, name) == Role::Refused {
        return Err(refused(class, name.text(), class.of_tcp()));
    }
    match name {
        Name::Type | Name::Error | Name::ReuseAddr | Name::ReusePort | Name::Ipv6V6only => {
            return Err(read_only(name));
        }
        Name::RcvTimeo => {
            let through = if class.server() {
                "the acceptTimeout attribute"
            } else if class.datagram() {
                "the receiveTimeout attribute"
            } else {
                "the readTimeout attribute"
            };
            return Err(set_through(name.text(), through));
        }
        Name::SndTimeo if class.server() => return Err(read_only(name)),
        Name::SndTimeo => {
            let through = if class.datagram() {
                "the sendTimeout attribute"
            } else {
                "the writeTimeout attribute"
            };
            return Err(set_through(name.text(), through));
        }
        Name::Linger if class.server() || class.datagram() => {
            return Err(refused(class, name.text(), "TCPSocket"));
        }
        Name::Linger => {
            socket.kept.linger = linger_value(text)?;
            return read(socket, name);
        }
        _ => {}
    }
    let number = number_value(class, name, text)?;
    if socket.closed() {
        return Err(socket.closed_failure(Some(name)));
    }
    apply(socket, name, number).map_err(|sys| socket.failure(Some(name), sys_error(sys)))?;
    if let (Some(slot), false) = (name.keep_slot(), class.server()) {
        socket.kept.keep[slot] = u32::try_from(number).ok();
    }
    read(socket, name)
}

// --- The methods --------------------------------------------------------------------

fn arg(args: &[Option<ObjRef>], index: usize) -> Option<ObjRef> {
    args.get(index).copied().flatten()
}

/// The name argument of `receiver`'s `option` (88.909 without a string
/// value, 88.917 for one that is no option's name, naming the class whose
/// `options` lists the names).
fn name_argument(interp: &mut Interp, receiver: ObjRef, value: ObjRef) -> Result<Name, Failure> {
    if !crate::redirect::is_string(interp, value) {
        return Err(Raised::syntax(88, 909, vec![b"name".to_vec()]).into());
    }
    let text = address::text_argument(interp, value)?;
    if let Some(name) = Name::find(&text) {
        return Ok(name);
    }
    let class = package_class(interp, receiver);
    let mut found = format!("must be one of the names .{class}~options has; found ").into_bytes();
    found.extend_from_slice(&text);
    Err(Raised::syntax(88, 917, vec![b"name".to_vec(), found]).into())
}

/// The socket classes of the package, each before the classes it inherits
/// from.
const SOCKET_CLASSES: [(&[u8], &str); 8] = [
    (b"TLSSOCKET", "TLSSocket"),
    (b"UNIXSOCKET", "UnixSocket"),
    (b"TCPSOCKET", "TCPSocket"),
    (b"TLSSERVERSOCKET", "TLSServerSocket"),
    (b"UNIXSERVERSOCKET", "UnixServerSocket"),
    (b"TCPSERVERSOCKET", "TCPServerSocket"),
    (b"MULTICASTSOCKET", "MulticastSocket"),
    (b"UDPSOCKET", "UDPSocket"),
];

/// The nearest of the package's socket classes `receiver` is an instance
/// of (`r[oosockets.options.unknown]`).
fn package_class(interp: &mut Interp, receiver: ObjRef) -> &'static str {
    let Some(of) = interp.class_of_value(receiver) else {
        return "TCPSocket";
    };
    for (upper, id) in SOCKET_CLASSES {
        if let Some(class) = interp.find_class(upper, true)
            && interp.classes().is_a(of, class)
        {
            return id;
        }
    }
    "TCPSocket"
}

fn answer(interp: &mut Interp, value: Value) -> Answered {
    Ok(Some(match value {
        Some(text) => interp.text_built(text),
        None => ObjRef::NIL,
    }))
}

/// A new `StringTable` of every name and its value.
fn table(interp: &mut Interp, values: Vec<(Name, Value)>) -> Answered {
    let table = crate::dispatch::hash::new_string_table(interp)?;
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(table);
    for (name, value) in values {
        let item = match value {
            Some(text) => interp.text_built(text),
            None => ObjRef::NIL,
        };
        interp.roots.activity_mut().push_temp(item);
        if let Err(failure) =
            crate::dispatch::hash::directory_put(interp, table, name.text().as_bytes(), item)
        {
            interp.roots.activity_mut().pop_frame(frame);
            return Err(failure);
        }
    }
    interp.roots.activity_mut().pop_frame(frame);
    Ok(Some(table))
}

/// The values `options` shows of `socket`: what `option` reads, `.nil`
/// where it raises, and `SO_ERROR` always `.nil`
/// (`r[oosockets.options.options]`).
fn values(socket: &OptionSocket<'_>) -> Vec<(Name, Value)> {
    NAMES
        .iter()
        .map(|&(_, name)| name)
        .filter(|&name| listed(socket.class, name))
        .map(|name| {
            let value = match name {
                Name::Error => None,
                _ => read(socket, name).ok().flatten(),
            };
            (name, value)
        })
        .collect()
}

/// `option(name [, value])` of a socket whose engine view `with` gives.
pub(crate) fn option_method(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    with: impl FnOnce(
        &mut dyn FnMut(&mut OptionSocket<'_>) -> Result<Value, Failure>,
    ) -> Result<Value, Failure>,
) -> Answered {
    check_count(args, 1, 2)?;
    let name = name_argument(interp, receiver, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    let value = match arg(args, 1) {
        Some(value) => Some(address::text_argument(interp, value)?),
        None => None,
    };
    let found = with(&mut |socket| match &value {
        Some(text) => write(socket, name, text),
        None => read(socket, name),
    })?;
    answer(interp, found)
}

/// A visit that reads every option of one socket.
type OptionValues<'v> = dyn FnMut(&mut OptionSocket<'_>) -> Vec<(Name, Value)> + 'v;

/// `options` of a socket whose engine view `with` gives.
pub(crate) fn options_method(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    with: impl FnOnce(&mut OptionValues<'_>) -> Vec<(Name, Value)>,
) -> Answered {
    check_count(args, 0, 0)?;
    let found = with(&mut |socket| values(socket));
    table(interp, found)
}

// --- The class method ---------------------------------------------------------------

/// New sockets of `class`'s kind, in the order their options are asked
/// (`r[oosockets.options.class]`): for a client over IPv4 first, for a
/// server and a datagram socket over IPv6 first, made as a socket without an
/// address makes its own.
fn fresh_sockets(class: Class) -> Vec<OwnedFd> {
    if class.datagram() {
        return [AddressFamily::INET6, AddressFamily::INET]
            .into_iter()
            .filter_map(|family| {
                let socket = super::udp::datagram_socket(family).ok()?;
                if family == AddressFamily::INET6 {
                    let _ = rustix::net::sockopt::set_ipv6_v6only(&socket, false);
                }
                Some(socket)
            })
            .collect();
    }
    let families: &[AddressFamily] = match class {
        Class::Tcp => &[AddressFamily::INET, AddressFamily::INET6],
        Class::TcpServer | Class::Udp | Class::Multicast => {
            &[AddressFamily::INET6, AddressFamily::INET]
        }
        #[cfg(unix)]
        Class::Unix | Class::UnixServer => &[AddressFamily::UNIX],
        #[cfg(not(unix))]
        Class::Unix | Class::UnixServer => &[],
    };
    families
        .iter()
        .filter_map(|&family| {
            let socket = rustix::net::socket(family, rustix::net::SocketType::STREAM, None).ok()?;
            if family == AddressFamily::INET6 && class.server() {
                let _ = rustix::net::sockopt::set_ipv6_v6only(&socket, false);
            }
            Some(socket)
        })
        .collect()
}

/// `options` as a class method of `class` (`r[oosockets.options.class]`): the
/// values of a new socket of its kind, each from the first new socket that
/// answers.
fn class_options(interp: &mut Interp, args: &[Option<ObjRef>], class: Class) -> Answered {
    check_count(args, 0, 0)?;
    let sockets = fresh_sockets(class);
    let mut kept = Kept::default();
    let mut found: Vec<(Name, Value)> = NAMES
        .iter()
        .map(|&(_, name)| name)
        .filter(|&name| listed(class, name))
        .map(|name| (name, None))
        .collect();
    for socket in &sockets {
        let view = OptionSocket {
            class,
            layer: Layer::Socket,
            descriptors: vec![socket],
            hosts: Vec::new(),
            port: None,
            timeouts: [0, 0],
            kept: &mut kept,
        };
        for (name, value) in &mut found {
            if value.is_none() && *name != Name::Error {
                *value = read(&view, *name).ok().flatten();
            }
        }
    }
    drop(sockets);
    table(interp, found)
}

/// `TCPSocket~options`.
pub(crate) fn tcp_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::Tcp)
}

/// `TCPServerSocket~options`.
pub(crate) fn tcp_server_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::TcpServer)
}

/// `UnixSocket~options`.
pub(crate) fn unix_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::Unix)
}

/// `UnixServerSocket~options`.
pub(crate) fn unix_server_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::UnixServer)
}

// --- The stream sockets' methods and attributes -----------------------------------------

/// `option(name [, value])` of a `TCPSocket`.
pub(crate) fn stream_option(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let connection = stream::connection(interp, receiver);
    option_method(interp, receiver, args, |run| {
        let mut state = connection.borrow_mut();
        run(&mut state.option_socket())
    })
}

/// `options` of a `TCPSocket`.
pub(crate) fn stream_options(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let connection = stream::connection(interp, receiver);
    options_method(interp, args, |run| {
        let mut state = connection.borrow_mut();
        run(&mut state.option_socket())
    })
}

/// A logical attribute's value, `.nil` where it is not this kind of
/// socket's.
fn logical_answer(interp: &mut Interp, value: Option<bool>) -> Answered {
    Ok(Some(match value {
        Some(on) => stream::boolean(interp, on),
        None => ObjRef::NIL,
    }))
}

/// The system's on-or-off option `name` of an open stream socket, `false`
/// once closed or where the system does not answer.
fn stream_flag(interp: &Interp, receiver: ObjRef, name: Name) -> Option<bool> {
    let connection = stream::connection(interp, receiver);
    let mut state = connection.borrow_mut();
    let socket = state.option_socket();
    if role(socket.class, name) == Role::Refused {
        return None;
    }
    Some(
        socket
            .descriptors
            .first()
            .and_then(|first| sys_read(name, first).ok())
            .is_some_and(|text| text != b"0"),
    )
}

/// `noDelay` (`r[oosockets.options.nodelay]`).
pub(crate) fn no_delay(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let value = stream_flag(interp, receiver, Name::NoDelay);
    logical_answer(interp, value)
}

/// `noDelay=`: a failure raises `NOTREADY`, as a write's
/// (`r[oosockets.options.nodelay]`).
pub(crate) fn set_no_delay(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    let connection = stream::connection(interp, receiver);
    let outcome = {
        let mut state = connection.borrow_mut();
        let socket = state.option_socket();
        if role(socket.class, Name::NoDelay) == Role::Refused {
            return Err(refused(socket.class, "noDelay", socket.class.of_tcp()));
        }
        let on = logical("noDelay", &text)?;
        apply(&socket, Name::NoDelay, i64::from(on))
    };
    match outcome {
        Ok(()) => Ok(None),
        Err(sys) => {
            let status = match sys {
                Sys::Os(errno) if errno == transport::EBADF => stream::Status::Closed,
                Sys::Os(errno) => stream::Status::os(errno),
                Sys::Absent => stream::Status::os(enoprotoopt()),
            };
            let empty = interp.text(b"");
            stream::notready(interp, receiver, &connection, status, empty)?;
            Ok(None)
        }
    }
}

/// `keepAlive` (`r[oosockets.options.keepalive]`).
pub(crate) fn keep_alive(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let value = stream_flag(interp, receiver, Name::KeepAlive);
    logical_answer(interp, value)
}

/// Sets the system's option `name` of a stream socket for an attribute:
/// a failure is `SYNTAX` 48.3 (48.4) without the option's name
/// (`r[oosockets.options.attributes]`).
fn set_stream_attribute(
    interp: &Interp,
    receiver: ObjRef,
    attribute: &str,
    name: Name,
    number: impl FnOnce() -> Result<i64, Failure>,
) -> Result<(), Failure> {
    let connection = stream::connection(interp, receiver);
    let mut state = connection.borrow_mut();
    let socket = state.option_socket();
    if role(socket.class, name) == Role::Refused {
        return Err(refused(socket.class, attribute, socket.class.of_tcp()));
    }
    let number = number()?;
    if socket.closed() {
        return Err(socket.closed_failure(None));
    }
    apply(&socket, name, number).map_err(|sys| socket.failure(None, sys_error(sys)))?;
    if let Some(slot) = name.keep_slot() {
        socket.kept.keep[slot] = u32::try_from(number).ok();
    }
    Ok(())
}

/// `keepAlive=`.
pub(crate) fn set_keep_alive(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    set_stream_attribute(interp, receiver, "keepAlive", Name::KeepAlive, || {
        logical("keepAlive", &text).map(i64::from)
    })?;
    Ok(None)
}

/// A keep-alive number's attribute: what was set, `.nil` while it is the
/// system's own, and for a socket not of TCP.
fn keep_number(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    name: Name,
) -> Answered {
    check_count(args, 0, 0)?;
    let value = {
        let connection = stream::connection(interp, receiver);
        let mut state = connection.borrow_mut();
        let socket = state.option_socket();
        match (role(socket.class, name), name.keep_slot()) {
            (Role::Refused, _) | (_, None) => None,
            (_, Some(slot)) => socket.kept.keep[slot],
        }
    };
    answer(interp, value.map(|number| number.to_string().into_bytes()))
}

fn set_keep_number(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    attribute: &str,
    name: Name,
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    set_stream_attribute(interp, receiver, attribute, name, || {
        positive_value(attribute, &text)
    })?;
    Ok(None)
}

/// `keepAliveIdle`.
pub(crate) fn keep_alive_idle(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    keep_number(interp, receiver, args, Name::KeepIdle)
}

/// `keepAliveIdle=`.
pub(crate) fn set_keep_alive_idle(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_keep_number(interp, receiver, args, "keepAliveIdle", Name::KeepIdle)
}

/// `keepAliveInterval`.
pub(crate) fn keep_alive_interval(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    keep_number(interp, receiver, args, Name::KeepIntvl)
}

/// `keepAliveInterval=`.
pub(crate) fn set_keep_alive_interval(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_keep_number(interp, receiver, args, "keepAliveInterval", Name::KeepIntvl)
}

/// `keepAliveCount`.
pub(crate) fn keep_alive_count(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    keep_number(interp, receiver, args, Name::KeepCnt)
}

/// `keepAliveCount=`.
pub(crate) fn set_keep_alive_count(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_keep_number(interp, receiver, args, "keepAliveCount", Name::KeepCnt)
}

/// `linger` (`r[oosockets.options.linger]`).
pub(crate) fn linger(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = stream::connection(interp, receiver)
        .borrow_mut()
        .option_socket()
        .kept
        .linger
        .as_ref()
        .map(|(text, _)| text.clone());
    answer(interp, text)
}

/// `linger=`: `.nil`, or seconds more than 0; set on a closed socket too,
/// since no option of the system's is changed.
pub(crate) fn set_linger(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = arg(args, 0).unwrap_or(ObjRef::NIL);
    let setting = if value == ObjRef::NIL {
        None
    } else {
        let text = address::text_argument(interp, value)?;
        let positive = Number::parse_bytes(&text).is_some_and(|number| number.signum() > 0);
        if !positive {
            let mut found = b"must be .nil or a number of seconds more than 0; found ".to_vec();
            found.extend_from_slice(&text);
            return Err(Raised::syntax(88, 917, vec![b"linger".to_vec(), found]).into());
        }
        let limit = seconds_of(&text).unwrap_or(Duration::MAX);
        Some((text, limit))
    };
    stream::connection(interp, receiver)
        .borrow_mut()
        .option_socket()
        .kept
        .linger = setting;
    Ok(None)
}

/// A buffer size's attribute: the system's, 0 once closed
/// (`r[oosockets.options.buffers]`).
fn stream_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    name: Name,
) -> Answered {
    check_count(args, 0, 0)?;
    let value = {
        let connection = stream::connection(interp, receiver);
        let mut state = connection.borrow_mut();
        let socket = state.option_socket();
        read(&socket, name).ok().flatten()
    };
    answer(interp, Some(value.unwrap_or_else(|| b"0".to_vec())))
}

fn set_stream_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    attribute: &str,
    name: Name,
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    set_stream_attribute(interp, receiver, attribute, name, || {
        positive_value(attribute, &text)
    })?;
    Ok(None)
}

/// `receiveBufferSize`.
pub(crate) fn receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    stream_buffer(interp, receiver, args, Name::RcvBuf)
}

/// `receiveBufferSize=`.
pub(crate) fn set_receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_stream_buffer(interp, receiver, args, "receiveBufferSize", Name::RcvBuf)
}

/// `sendBufferSize`.
pub(crate) fn send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    stream_buffer(interp, receiver, args, Name::SndBuf)
}

/// `sendBufferSize=`.
pub(crate) fn set_send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_stream_buffer(interp, receiver, args, "sendBufferSize", Name::SndBuf)
}

// --- The server sockets' methods and attributes ------------------------------------------

/// `option(name [, value])` of a `TCPServerSocket`: set on every address the
/// server listens on, read from the first (`r[oosockets.options.server]`).
pub(crate) fn server_option(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let shared = super::server::server(interp, receiver);
    option_method(interp, receiver, args, |run| {
        let state = shared.borrow();
        let mut kept = Kept::default();
        run(&mut state.option_socket(&mut kept))
    })
}

/// `options` of a `TCPServerSocket`.
pub(crate) fn server_options(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let shared = super::server::server(interp, receiver);
    options_method(interp, args, |run| {
        let state = shared.borrow();
        let mut kept = Kept::default();
        run(&mut state.option_socket(&mut kept))
    })
}

fn server_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    name: Name,
) -> Answered {
    check_count(args, 0, 0)?;
    let value = {
        let shared = super::server::server(interp, receiver);
        let state = shared.borrow();
        let mut kept = Kept::default();
        let socket = state.option_socket(&mut kept);
        read(&socket, name).ok().flatten()
    };
    answer(interp, Some(value.unwrap_or_else(|| b"0".to_vec())))
}

/// Sets a buffer size of a server, for the connections it accepts from
/// then on (`r[oosockets.options.buffers]`).
fn set_server_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    attribute: &str,
    name: Name,
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    let number = positive_value(attribute, &text)?;
    let shared = super::server::server(interp, receiver);
    let state = shared.borrow();
    if state.is_closed() {
        return Err(state.closed_failure());
    }
    let mut kept = Kept::default();
    let socket = state.option_socket(&mut kept);
    apply(&socket, name, number).map_err(|sys| socket.failure(None, sys_error(sys)))?;
    Ok(None)
}

/// `TCPServerSocket~receiveBufferSize`.
pub(crate) fn server_receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    server_buffer(interp, receiver, args, Name::RcvBuf)
}

/// `TCPServerSocket~receiveBufferSize=`.
pub(crate) fn set_server_receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_server_buffer(interp, receiver, args, "receiveBufferSize", Name::RcvBuf)
}

/// `TCPServerSocket~sendBufferSize`.
pub(crate) fn server_send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    server_buffer(interp, receiver, args, Name::SndBuf)
}

/// `TCPServerSocket~sendBufferSize=`.
pub(crate) fn set_server_send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_server_buffer(interp, receiver, args, "sendBufferSize", Name::SndBuf)
}

// --- The datagram sockets' methods and attributes ----------------------------------------

/// `UDPSocket~options` (and `MulticastSocket~options` through its own).
pub(crate) fn udp_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::Udp)
}

/// `MulticastSocket~options`.
pub(crate) fn multicast_class_options(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    class_options(interp, args, Class::Multicast)
}

/// `option(name [, value])` of a `UDPSocket`: set on every socket of it,
/// read from the first (`r[oosockets.options.datagram]`).
pub(crate) fn udp_option(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let shared = super::udp::udp(interp, receiver);
    option_method(interp, receiver, args, |run| {
        let state = shared.borrow();
        let mut kept = Kept::default();
        run(&mut state.option_socket(&mut kept))
    })
}

/// `options` of a `UDPSocket`.
pub(crate) fn udp_options(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let shared = super::udp::udp(interp, receiver);
    options_method(interp, args, |run| {
        let state = shared.borrow();
        let mut kept = Kept::default();
        run(&mut state.option_socket(&mut kept))
    })
}

/// What an attribute of a `UDPSocket` that is an option reads: the system's
/// value, 0 once closed (`r[oosockets.options.buffers]`).
fn udp_attribute(interp: &Interp, receiver: ObjRef, name: Name) -> Vec<u8> {
    let shared = super::udp::udp(interp, receiver);
    let state = shared.borrow();
    let mut kept = Kept::default();
    let socket = state.option_socket(&mut kept);
    read(&socket, name)
        .ok()
        .flatten()
        .unwrap_or_else(|| b"0".to_vec())
}

/// Sets an attribute of a `UDPSocket` that is an option, on every socket of
/// it: a failure is `SYNTAX` 48.3 without the option's name.
fn set_udp_attribute(
    interp: &Interp,
    receiver: ObjRef,
    name: Name,
    number: i64,
) -> Result<(), Failure> {
    let shared = super::udp::udp(interp, receiver);
    let state = shared.borrow();
    if state.is_closed() {
        return Err(state.closed_failure());
    }
    let mut kept = Kept::default();
    let socket = state.option_socket(&mut kept);
    apply(&socket, name, number).map_err(|sys| socket.failure(None, sys_error(sys)))
}

/// `broadcast` (`r[oosockets.udpsocket.broadcast]`).
pub(crate) fn udp_broadcast(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let on = udp_attribute(interp, receiver, Name::Broadcast) != b"0";
    Ok(Some(stream::boolean(interp, on)))
}

/// `broadcast=`: `.true` or `.false` (88.927).
pub(crate) fn set_udp_broadcast(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    let on = logical("broadcast", &text)?;
    set_udp_attribute(interp, receiver, Name::Broadcast, i64::from(on))?;
    Ok(None)
}

fn udp_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    name: Name,
) -> Answered {
    check_count(args, 0, 0)?;
    let value = udp_attribute(interp, receiver, name);
    answer(interp, Some(value))
}

fn set_udp_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    attribute: &str,
    name: Name,
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, arg(args, 0).unwrap_or(ObjRef::NIL))?;
    let number = positive_value(attribute, &text)?;
    set_udp_attribute(interp, receiver, name, number)?;
    Ok(None)
}

/// `UDPSocket~receiveBufferSize`.
pub(crate) fn udp_receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    udp_buffer(interp, receiver, args, Name::RcvBuf)
}

/// `UDPSocket~receiveBufferSize=`.
pub(crate) fn set_udp_receive_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_udp_buffer(interp, receiver, args, "receiveBufferSize", Name::RcvBuf)
}

/// `UDPSocket~sendBufferSize`.
pub(crate) fn udp_send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    udp_buffer(interp, receiver, args, Name::SndBuf)
}

/// `UDPSocket~sendBufferSize=`.
pub(crate) fn set_udp_send_buffer_size(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    set_udp_buffer(interp, receiver, args, "sendBufferSize", Name::SndBuf)
}

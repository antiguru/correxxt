//! `MulticastSocket` (`spec/src/oosockets/multicastsocket.md`): a UDP socket
//! whose port other sockets may share, which joins groups, and which chooses
//! how far its datagrams to a group go, from which interface they leave, and
//! whether they come back to this machine.
//!
//! The socket is a [`super::udp::Udp`] with [`Settings`]. Its members are
//! told where each datagram was sent to, and a receive drops a datagram sent
//! to a group the socket has not joined: Linux gives an IPv4 socket the
//! datagrams of every group any socket of its port joined
//! (`r[oosockets.multicastsocket.joined]`).

use std::net::{IpAddr, Ipv4Addr};

use correxxt_core::ObjRef;
use rustix::fd::OwnedFd;

use super::address::{self, Address, Port};
use super::error::{Kind, NetError, Place};
use super::network::{lookup_limit, system_interfaces};
use super::stream::{Answered, boolean, check_count};
use super::udp::{self, Action, Resolving, SharedUdp};
use super::wait;
use crate::error::Raised;
use crate::{Failure, Interp};

/// A `MulticastSocket`'s settings and the groups it joined.
#[derive(Clone, Debug)]
pub(crate) struct Settings {
    time_to_live: u8,
    loopback: bool,
    /// `networkInterface` as set; empty for the system's choice.
    interface: Vec<u8>,
    /// The groups joined, once per join.
    groups: Vec<IpAddr>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            time_to_live: 1,
            loopback: true,
            interface: Vec::new(),
            groups: Vec::new(),
        }
    }
}

impl Settings {
    /// Whether the socket is a member of `group`.
    pub(crate) fn joined(&self, group: IpAddr) -> bool {
        self.groups.contains(&group)
    }
}

/// Lets other sockets share `socket`'s port
/// (`r[oosockets.multicastsocket.shared]`).
pub(crate) fn share_port(socket: &OwnedFd) -> Result<(), i32> {
    rustix::net::sockopt::set_socket_reuseaddr(socket, true).map_err(|e| e.raw_os_error())?;
    #[cfg(not(any(
        windows,
        target_os = "solaris",
        target_os = "illumos",
        target_os = "cygwin"
    )))]
    rustix::net::sockopt::set_socket_reuseport(socket, true).map_err(|e| e.raw_os_error())?;
    Ok(())
}

/// `MulticastSocket~new`'s `init([port] [, address])`
/// (`r[oosockets.multicastsocket.new]`).
pub(crate) fn init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    udp::init_with(interp, receiver, args, true)
}

// --- Interfaces -----------------------------------------------------------------------

/// An interface as the system's calls take it: its index (0 for the
/// system's choice) and an IPv4 address of it, where it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Interface {
    index: u32,
    v4: Option<Ipv4Addr>,
}

/// `ENXIO`, the name of an interface that is not this machine's.
fn no_such_interface(text: &[u8]) -> NetError {
    NetError {
        what: format!(
            "no such network interface: {}",
            String::from_utf8_lossy(text)
        ),
        name: "ENXIO".to_owned(),
        number: 0,
        text: String::new(),
        place: Place::Socket,
        kind: Kind::Other,
    }
}

/// The interface `text` names (`r[oosockets.multicastsocket.interface]`): the
/// null string for the system's choice, an address of it, its index, or its
/// name.
fn interface(text: &[u8]) -> Result<Interface, NetError> {
    if text.is_empty() {
        return Ok(Interface { index: 0, v4: None });
    }
    let listed = system_interfaces().unwrap_or_default();
    let first_v4 = |addresses: &[Address]| {
        addresses.iter().find_map(|address| match address.ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        })
    };
    if !text.is_empty() && text.iter().all(u8::is_ascii_digit) {
        let index = address::whole(text)
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| no_such_interface(text))?;
        // An index no interface has is the system's to refuse.
        let v4 = listed
            .iter()
            .find(|interface| interface.index == index)
            .and_then(|interface| first_v4(&interface.addresses));
        return Ok(Interface { index, v4 });
    }
    if let Some(given) = Address::parse(text) {
        let found = listed
            .iter()
            .find(|interface| interface.addresses.contains(&given))
            .ok_or_else(|| no_such_interface(text))?;
        let v4 = match given.ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => first_v4(&found.addresses),
        };
        return Ok(Interface {
            index: found.index,
            v4,
        });
    }
    let found = listed
        .iter()
        .find(|interface| interface.name.as_bytes() == text)
        .ok_or_else(|| no_such_interface(text))?;
    Ok(Interface {
        index: found.index,
        v4: first_v4(&found.addresses),
    })
}

// --- Groups -----------------------------------------------------------------------

/// Joins (or leaves) `group` on one socket, by `interface`.
fn change_membership(
    socket: &OwnedFd,
    group: IpAddr,
    interface: Interface,
    leave: bool,
) -> Result<(), i32> {
    let done = match group {
        // macOS takes no IPv4 membership on a socket of IPv6, which a socket
        // on every address is: it joins the group's mapped address there.
        #[cfg(target_vendor = "apple")]
        IpAddr::V4(group) if of_ipv6(socket) => {
            let mapped = group.to_ipv6_mapped();
            if leave {
                rustix::net::sockopt::set_ipv6_drop_membership(socket, &mapped, interface.index)
            } else {
                rustix::net::sockopt::set_ipv6_add_membership(socket, &mapped, interface.index)
            }
        }
        IpAddr::V4(group) => {
            let local = interface.v4.unwrap_or(Ipv4Addr::UNSPECIFIED);
            v4_membership(socket, &group, &local, interface.index, leave)
        }
        IpAddr::V6(group) => {
            if leave {
                rustix::net::sockopt::set_ipv6_drop_membership(socket, &group, interface.index)
            } else {
                rustix::net::sockopt::set_ipv6_add_membership(socket, &group, interface.index)
            }
        }
    };
    done.map_err(|e| e.raw_os_error())
}

/// Whether `socket` is a socket of IPv6.
#[cfg(target_vendor = "apple")]
fn of_ipv6(socket: &OwnedFd) -> bool {
    rustix::net::getsockname(socket)
        .ok()
        .and_then(|local| std::net::SocketAddr::try_from(local).ok())
        .is_some_and(|local| local.is_ipv6())
}

/// An IPv4 membership by the interface's index, where the system takes one.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd"
))]
fn v4_membership(
    socket: &OwnedFd,
    group: &Ipv4Addr,
    local: &Ipv4Addr,
    index: u32,
    leave: bool,
) -> rustix::io::Result<()> {
    use rustix::net::sockopt;
    match (index, leave) {
        (0, false) => sockopt::set_ip_add_membership(socket, group, local),
        (0, true) => sockopt::set_ip_drop_membership(socket, group, local),
        (index, false) => sockopt::set_ip_add_membership_with_ifindex(socket, group, local, index),
        (index, true) => sockopt::set_ip_drop_membership_with_ifindex(socket, group, local, index),
    }
}

/// An IPv4 membership by an address of the interface.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd"
)))]
fn v4_membership(
    socket: &OwnedFd,
    group: &Ipv4Addr,
    local: &Ipv4Addr,
    _index: u32,
    leave: bool,
) -> rustix::io::Result<()> {
    if leave {
        rustix::net::sockopt::set_ip_drop_membership(socket, group, local)
    } else {
        rustix::net::sockopt::set_ip_add_membership(socket, group, local)
    }
}

/// Joins or leaves `group` on every member of its family, or on none
/// (`r[oosockets.multicastsocket.joingroup]`).
pub(crate) fn membership(
    _interp: &mut Interp,
    shared: &SharedUdp,
    group_text: &[u8],
    group: Address,
    interface_text: &[u8],
    leave: bool,
) -> Result<(), Failure> {
    let hosts = [group_text.to_vec()];
    let mut state = shared.borrow_mut();
    if !group.ip.is_multicast() {
        let error = NetError {
            what: "not a multicast address".to_owned(),
            number: 0,
            text: String::new(),
            ..NetError::os(rustix::io::Errno::INVAL.raw_os_error())
        };
        return Err(state.failure(&error, &hosts));
    }
    let chosen = interface(interface_text).map_err(|error| state.failure(&error, &hosts))?;
    let sockets: Vec<usize> = (0..state.members().len())
        .filter(|&index| state.members()[index].takes(group.ip))
        .collect();
    if sockets.is_empty() {
        let error = NetError::os(rustix::io::Errno::AFNOSUPPORT.raw_os_error());
        return Err(state.failure(&error, &hosts));
    }
    let mut done = Vec::new();
    for index in sockets {
        let socket = &state.members()[index].socket;
        match change_membership(socket, group.ip, chosen, leave) {
            Ok(()) => done.push(index),
            Err(errno) => {
                // All of them or none: undo what was done.
                for undone in done {
                    let socket = &state.members()[undone].socket;
                    let _ = change_membership(socket, group.ip, chosen, !leave);
                }
                return Err(state.failure(&NetError::os(errno), &hosts));
            }
        }
    }
    if let Some(settings) = state.multicast.as_mut() {
        if leave {
            if let Some(at) = settings.groups.iter().position(|known| *known == group.ip) {
                settings.groups.remove(at);
            }
        } else {
            settings.groups.push(group.ip);
        }
    }
    Ok(())
}

fn group_call(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    leave: bool,
) -> Answered {
    check_count(args, 1, 2)?;
    let group = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "group")?;
    let interface = match args.get(1).copied().flatten() {
        None => Vec::new(),
        Some(value) => address::text_argument(interp, value)?,
    };
    let shared = udp::udp(interp, receiver);
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    let port_text = shared.borrow().port_text();
    let deadline = wait::deadline(interp, lookup_limit(interp, None));
    udp::resolve_step(
        interp,
        receiver,
        Resolving {
            host: group,
            port_text,
            port: Port::Number(0),
            address: None,
            action: Action::Join { interface, leave },
            deadline,
            waited: udp::Waited::default(),
        },
    )
}

/// `joinGroup(group [, interface])` (`r[oosockets.multicastsocket.joingroup]`).
pub(crate) fn join_group(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    group_call(interp, receiver, args, false)
}

/// `leaveGroup(group [, interface])` (`r[oosockets.multicastsocket.leavegroup]`).
pub(crate) fn leave_group(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    group_call(interp, receiver, args, true)
}

// --- The attributes ---------------------------------------------------------------

/// The settings of `receiver`, the defaults where it has none.
fn settings(interp: &Interp, receiver: ObjRef) -> Settings {
    udp::udp(interp, receiver)
        .borrow()
        .multicast
        .clone()
        .unwrap_or_default()
}

/// Sets an option on every member, by `set`, which answers whether the
/// member took it, `None` where it is not of the member's family: the
/// first failure where no member took it.
fn apply(
    shared: &SharedUdp,
    set: impl Fn(&udp::Member) -> Option<Result<(), i32>>,
) -> Result<(), Failure> {
    let state = shared.borrow();
    if state.is_closed() {
        return Err(state.closed_failure());
    }
    let mut first = None;
    let mut took = false;
    for member in state.members() {
        match set(member) {
            Some(Ok(())) => took = true,
            Some(Err(errno)) => {
                first.get_or_insert(errno);
            }
            None => {}
        }
    }
    match first {
        Some(errno) if !took => Err(state.failure(&NetError::os(errno), &[])),
        _ => Ok(()),
    }
}

/// `timeToLive` (`r[oosockets.multicastsocket.timetolive]`).
pub(crate) fn time_to_live(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let value = settings(interp, receiver).time_to_live;
    Ok(Some(interp.text(value.to_string().as_bytes())))
}

/// `timeToLive=`: a whole number from 0 to 255 (88.903, 88.907).
pub(crate) fn set_time_to_live(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, args[0].unwrap_or(ObjRef::NIL))?;
    let Some(number) = address::whole(&text) else {
        return Err(Raised::syntax(88, 903, vec![b"timeToLive".to_vec(), text]).into());
    };
    let Ok(hops) = u8::try_from(number) else {
        return Err(Raised::syntax(
            88,
            907,
            vec![b"timeToLive".to_vec(), b"0".to_vec(), b"255".to_vec(), text],
        )
        .into());
    };
    let shared = udp::udp(interp, receiver);
    apply(&shared, |member| {
        let on = |result: rustix::io::Result<()>| result.map_err(|e| e.raw_os_error());
        let v4 = member.takes_v4().then(|| {
            on(rustix::net::sockopt::set_ip_multicast_ttl(
                &member.socket,
                u32::from(hops),
            ))
        });
        let v6 = member.takes_v6().then(|| {
            on(rustix::net::sockopt::set_ipv6_multicast_hops(
                &member.socket,
                u32::from(hops),
            ))
        });
        either(v4, v6)
    })?;
    if let Some(settings) = shared.borrow_mut().multicast.as_mut() {
        settings.time_to_live = hops;
    }
    Ok(None)
}

/// One answer of two families' settings: a failure only where neither took
/// it.
fn either(v4: Option<Result<(), i32>>, v6: Option<Result<(), i32>>) -> Option<Result<(), i32>> {
    match (v4, v6) {
        (Some(Ok(())), _) | (_, Some(Ok(()))) => Some(Ok(())),
        (Some(Err(errno)), _) | (None, Some(Err(errno))) => Some(Err(errno)),
        (None, None) => None,
    }
}

/// `loopback` (`r[oosockets.multicastsocket.loopback]`).
pub(crate) fn loopback(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let on = settings(interp, receiver).loopback;
    Ok(Some(boolean(interp, on)))
}

/// `loopback=`: `.true` or `.false` (88.927).
pub(crate) fn set_loopback(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, args[0].unwrap_or(ObjRef::NIL))?;
    let on = match text.as_slice() {
        b"1" => true,
        b"0" => false,
        _ => return Err(Raised::syntax(88, 927, vec![b"loopback".to_vec(), text]).into()),
    };
    let shared = udp::udp(interp, receiver);
    apply(&shared, |member| {
        let on_ = |result: rustix::io::Result<()>| result.map_err(|e| e.raw_os_error());
        let v4 = member.takes_v4().then(|| {
            on_(rustix::net::sockopt::set_ip_multicast_loop(
                &member.socket,
                on,
            ))
        });
        let v6 = member.takes_v6().then(|| {
            on_(rustix::net::sockopt::set_ipv6_multicast_loop(
                &member.socket,
                on,
            ))
        });
        either(v4, v6)
    })?;
    if let Some(settings) = shared.borrow_mut().multicast.as_mut() {
        settings.loopback = on;
    }
    Ok(None)
}

/// `networkInterface` (`r[oosockets.multicastsocket.networkinterface]`).
pub(crate) fn network_interface(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = settings(interp, receiver).interface;
    Ok(Some(interp.text_built(text)))
}

/// `networkInterface=`: an interface, or the null string for the system's
/// choice.
pub(crate) fn set_network_interface(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let text = address::text_argument(interp, args[0].unwrap_or(ObjRef::NIL))?;
    let shared = udp::udp(interp, receiver);
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    let chosen = interface(&text).map_err(|error| shared.borrow().failure(&error, &[]))?;
    apply(&shared, |member| {
        let on = |result: rustix::io::Result<()>| result.map_err(|e| e.raw_os_error());
        let v4 = member
            .takes_v4()
            .then(|| on(v4_interface(&member.socket, chosen)));
        let v6 = member.takes_v6().then(|| {
            on(rustix::net::sockopt::set_ipv6_multicast_if(
                &member.socket,
                chosen.index,
            ))
        });
        either(v4, v6)
    })?;
    if let Some(settings) = shared.borrow_mut().multicast.as_mut() {
        settings.interface = text;
    }
    Ok(None)
}

/// Sets the interface IPv4 datagrams to a group leave from: by an IPv4
/// address of it, else by its index where the system takes one.
fn v4_interface(socket: &OwnedFd, chosen: Interface) -> rustix::io::Result<()> {
    match (chosen.v4, chosen.index) {
        (Some(v4), _) => rustix::net::sockopt::set_ip_multicast_if(socket, &v4),
        (None, 0) => rustix::net::sockopt::set_ip_multicast_if(socket, &Ipv4Addr::UNSPECIFIED),
        (None, index) => v4_interface_by_index(socket, index),
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd"
))]
fn v4_interface_by_index(socket: &OwnedFd, index: u32) -> rustix::io::Result<()> {
    rustix::net::sockopt::set_ip_multicast_if_with_ifindex(
        socket,
        &Ipv4Addr::UNSPECIFIED,
        &Ipv4Addr::UNSPECIFIED,
        index,
    )
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "openbsd"
)))]
fn v4_interface_by_index(_socket: &OwnedFd, _index: u32) -> rustix::io::Result<()> {
    Err(rustix::io::Errno::ADDRNOTAVAIL)
}

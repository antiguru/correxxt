//! Datagram sockets: `UDPSocket`, and the sockets of its subclass
//! `MulticastSocket` (`spec/src/oosockets/udpsocket.md`,
//! `multicastsocket.md`), with the `Datagram` objects a receive answers
//! (`datagram.md`).
//!
//! A UDP socket is one system socket, or, made with a name, one socket per
//! address of the name, all on one port: the [`Member`]s of a [`Udp`]. The
//! next datagram is the first that any member has, looking first at the
//! member after the one that gave the last datagram, so that a busy address
//! keeps no other waiting (`r[oosockets.udpsocket.receive.order]`). What
//! `peek`, `available`, `readable` and `select` look at is taken from the
//! system and kept, staged, so that the next receive answers that very
//! datagram, and a datagram staged so ends the waits of the other
//! activities on the socket, which look again
//! (`r[oosockets.udpsocket.peek.activities]`). A member on every address
//! asks the system where each of its datagrams was sent to; a datagram sent
//! to one of the last senders leaves from the machine's address that
//! sender's last datagram came to (`r[oosockets.udpsocket.send.from]`).
//!
//! The DTLS classes sit on this layer: a [`Udp`] they make with
//! [`Udp::on_every_address`] or [`Udp::on_addresses`], attached to no
//! object, carries their records ([`Udp::fetch_now`], [`Udp::take_staged`],
//! [`Udp::send_now`], [`Udp::receive_polls`], [`Udp::connect_to`],
//! [`Udp::close`]), and a DTLS server tells its clients apart by the sender of
//! each [`Received`].

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::rc::Rc;
use std::time::Instant;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::{Body, ExtensionFields, ExtensionState, HeldBytes, NativeState, ObjRef};
use rustix::event::PollFlags;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{AddressFamily, SocketType};

use super::address::{self, Address, Port};
use super::error::{self, Layer, NetError, Subject};
use super::lookup::{self, Answer, Question, Unanswered};
use super::multicast;
use super::network::lookup_limit;
use super::options::{self, OptionSocket};
use super::select::{self, Mode, Readiness, Selectable};
use super::server;
use super::stream::{Answered, boolean, check_count};
use super::transport::{self, WOULD_BLOCK};
use super::wait;
use crate::builtin::rxsock_sys::{self, PollRequest, SocketId};
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// The largest datagram: a receive takes any datagram whole into a buffer
/// of this size (`r[oosockets.udpsocket.receive.whole]`).
const LARGEST: usize = 65_536;

/// The least room a new socket's buffers have, where the system allows it
/// (`r[oosockets.udpsocket.buffers]`).
const LEAST_BUFFER: usize = 131_072;

/// How many senders a socket remembers the address their datagrams came to
/// (`r[oosockets.udpsocket.send.from]`).
const SENDERS_KEPT: usize = 1024;

/// One system socket of a UDP socket.
#[derive(Debug)]
pub(crate) struct Member {
    pub(crate) socket: OwnedFd,
    /// The address it was made on, `::` or `0.0.0.0` for every address.
    bound: Address,
    /// Whether the system tells where each of its datagrams was sent to.
    told: bool,
    /// Whether it was made with an address or a name that is not every
    /// address of its family: its datagrams then show `bound` as where they
    /// came to (`r[oosockets.datagram.localaddress]`), what the system tells
    /// serving to drop the groups not joined and to choose where an answer
    /// leaves from.
    given: bool,
    /// Whether it is on every address of IPv6 and of IPv4, as a socket made
    /// without an address is (`r[oosockets.udpsocket.new]`).
    dual: bool,
}

impl Member {
    /// Whether it takes datagrams to and from IPv4 addresses.
    pub(crate) fn takes_v4(&self) -> bool {
        match self.bound.ip {
            IpAddr::V4(_) => true,
            IpAddr::V6(_) => self.dual,
        }
    }

    /// Whether it takes datagrams to and from IPv6 addresses.
    pub(crate) fn takes_v6(&self) -> bool {
        self.bound.ip.is_ipv6()
    }

    pub(crate) fn takes(&self, ip: IpAddr) -> bool {
        if ip.is_ipv4() {
            self.takes_v4()
        } else {
            self.takes_v6()
        }
    }

    /// `to` as a destination of this member: an IPv4 address mapped for a
    /// socket of IPv6.
    fn destination(&self, to: SocketAddr) -> SocketAddr {
        match (to, self.bound.ip) {
            (SocketAddr::V4(v4), IpAddr::V6(_)) => {
                SocketAddr::V6(SocketAddrV6::new(v4.ip().to_ipv6_mapped(), v4.port(), 0, 0))
            }
            _ => to,
        }
    }

    /// The address the system says the socket is on.
    fn local(&self) -> Option<SocketAddr> {
        rustix::net::getsockname(&self.socket)
            .ok()
            .and_then(|address| SocketAddr::try_from(address).ok())
    }
}

/// A datagram taken from the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Received {
    pub(crate) data: Vec<u8>,
    /// The sender's address and port.
    pub(crate) from: (Address, u16),
    /// The address it was sent to (`r[oosockets.datagram.localaddress]`).
    pub(crate) to: Address,
    /// The member it came by.
    member: usize,
}

/// What a receive finds waiting: a datagram, or an error the system
/// reported for the socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Staged {
    Datagram(Received),
    Failed(i32),
}

/// The peer of a connected socket.
#[derive(Clone, Debug)]
pub(crate) struct Peer {
    /// The host as `connect` was given it.
    host: Vec<u8>,
    pub(crate) address: Address,
    pub(crate) port: u16,
    /// The member that is connected.
    member: usize,
}

/// The senders a socket remembers, with the member their last datagram came
/// by and the machine's address it came to, `None` where it came to a group
/// or a broadcast address or the system does not tell.
#[derive(Debug, Default)]
struct Senders {
    at: HashMap<(Address, u16), (usize, Option<Address>, u64)>,
    order: VecDeque<((Address, u16), u64)>,
    clock: u64,
}

impl Senders {
    fn note(&mut self, from: (Address, u16), member: usize, to: Option<Address>) {
        self.clock += 1;
        self.at.insert(from, (member, to, self.clock));
        self.order.push_back((from, self.clock));
        while self.at.len() > SENDERS_KEPT {
            let Some((key, stamp)) = self.order.pop_front() else {
                break;
            };
            if self.at.get(&key).is_some_and(|entry| entry.2 == stamp) {
                self.at.remove(&key);
            }
        }
        if self.order.len() > 4 * SENDERS_KEPT {
            let at = &self.at;
            self.order
                .retain(|(key, stamp)| at.get(key).is_some_and(|entry| entry.2 == *stamp));
        }
    }

    fn find(&self, to: &(Address, u16)) -> Option<(usize, Option<Address>)> {
        self.at.get(to).map(|&(member, local, _)| (member, local))
    }
}

/// A UDP socket's state.
#[derive(Debug)]
pub(crate) struct Udp {
    /// Empty once closed.
    members: Vec<Member>,
    port: u16,
    /// A `MulticastSocket`'s settings and groups.
    pub(crate) multicast: Option<multicast::Settings>,
    peer: Option<Peer>,
    receive_timeout: (Option<Vec<u8>>, wait::Limit),
    /// What `sendTimeout` was set to, as written, and as a limit.
    send_timeout: (Option<Vec<u8>>, wait::Limit),
    staged: Option<Staged>,
    /// The member a receive looks at first.
    next: usize,
    /// The receives (and peeks) under way.
    receives: usize,
    senders: Senders,
    /// Where datagrams are read into, made at the first read.
    buffer: Buffer,
}

/// A buffer for the largest datagram, which `Debug` shows by its size.
#[derive(Default)]
struct Buffer(Vec<u8>);

impl std::fmt::Debug for Buffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Buffer({} bytes)", self.0.len())
    }
}

pub(crate) type SharedUdp = Rc<RefCell<Udp>>;

#[derive(Clone, Debug, HeldBytes)]
struct Held(
    #[held(skip = "shared by the object's copies, and changed as it reads and writes")] SharedUdp,
);

impl ExtensionFields for Held {
    fn clone_fields(&self) -> Box<dyn ExtensionFields> {
        Box::new(self.clone())
    }
}

impl Udp {
    fn closed() -> Udp {
        Udp {
            members: Vec::new(),
            port: 0,
            multicast: None,
            peer: None,
            receive_timeout: (None, None),
            send_timeout: (None, None),
            staged: None,
            next: 0,
            receives: 0,
            senders: Senders::default(),
            buffer: Buffer::default(),
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.members.is_empty()
    }

    pub(crate) fn port_text(&self) -> Vec<u8> {
        self.port.to_string().into_bytes()
    }

    pub(crate) fn members(&self) -> &[Member] {
        &self.members
    }

    #[expect(dead_code, reason = "the DTLS classes use it")]
    pub(crate) fn peer(&self) -> Option<&Peer> {
        self.peer.as_ref()
    }

    /// The failure of a use of the closed socket
    /// (`r[oosockets.udpsocket.close]`).
    pub(crate) fn closed_failure(&self) -> Failure {
        let error = NetError {
            what: "the UDP socket is closed".to_owned(),
            number: 0,
            text: String::new(),
            kind: error::Kind::Closed,
            ..NetError::os(transport::EBADF)
        };
        self.failure(&error, &[])
    }

    /// The `SYNTAX` 48.3 of `error`, about `hosts` and the socket's port.
    pub(crate) fn failure(&self, error: &NetError, hosts: &[Vec<u8>]) -> Failure {
        let port = self.port_text();
        error::raise(
            Layer::Socket,
            error,
            Subject {
                hosts,
                port: Some(&port),
            },
        )
    }

    /// The members a receive looks at: the connected one alone while the
    /// socket is connected (`r[oosockets.udpsocket.connect.name]`).
    fn active(&self) -> Vec<usize> {
        match &self.peer {
            Some(peer) => vec![peer.member],
            None => (0..self.members.len()).collect(),
        }
    }

    /// The polls of a wait for a datagram (or, with `out`, for room to
    /// send) on the active members.
    pub(crate) fn receive_polls(&self, out: bool) -> Vec<PollRequest> {
        let events = if out { PollFlags::OUT } else { PollFlags::IN };
        self.active()
            .into_iter()
            .filter_map(|index| self.members.get(index))
            .map(|member| (transport::raw(&member.socket), events))
            .collect()
    }

    /// Whether a receive would return `received`: not a datagram sent to a
    /// group the socket has not joined (`r[oosockets.multicastsocket.joined]`),
    /// nor, while connected, one from anyone but the peer.
    fn wanted(&self, received: &Received) -> bool {
        if received.to.ip.is_multicast()
            && !self
                .multicast
                .as_ref()
                .is_some_and(|settings| settings.joined(received.to.ip))
        {
            return false;
        }
        match &self.peer {
            Some(peer) => {
                received.member == peer.member && received.from == (peer.address, peer.port)
            }
            None => true,
        }
    }

    /// What the next receive answers, taken from the system without waiting
    /// where nothing is staged yet; `None` where nothing has come. What it
    /// stages ends the waits on the socket in every activity, as it is no
    /// longer the system's to report (`r[oosockets.udpsocket.peek.activities]`).
    pub(crate) fn fetch_now(&mut self) -> Option<&Staged> {
        if self.staged.is_none() {
            self.staged = self.fetch_system();
            if self.staged.is_some() {
                self.wake_waits();
            }
        }
        self.staged.as_ref()
    }

    /// Takes what the next receive answers: what is staged, or else what the
    /// system has, without waiting.
    fn take_now(&mut self) -> Option<Staged> {
        self.staged.take().or_else(|| self.fetch_system())
    }

    /// Ends every parked wait on the socket's descriptors, in every
    /// activity, leaving them open: each looks at the socket again.
    fn wake_waits(&self) {
        for member in &self.members {
            crate::builtin::rxsock::end_waits_on(transport::raw(&member.socket), || ());
        }
    }

    fn fetch_system(&mut self) -> Option<Staged> {
        let active = self.active();
        if active.is_empty() {
            return None;
        }
        let start = active
            .iter()
            .position(|&index| index >= self.next)
            .unwrap_or(0);
        let mut buffer = std::mem::take(&mut self.buffer.0);
        buffer.resize(LARGEST, 0);
        let found = self.read_from(&active, start, &mut buffer);
        self.buffer.0 = buffer;
        found
    }

    /// The first datagram any of `active` has, looking first at
    /// `active[start]`, read through `buffer`.
    fn read_from(&mut self, active: &[usize], start: usize, buffer: &mut [u8]) -> Option<Staged> {
        for offset in 0..active.len() {
            let index = active[(start + offset) % active.len()];
            while let Some(member) = self.members.get(index) {
                match sys::receive(member, buffer) {
                    Ok(arrival) => {
                        let from = arrival.from;
                        let mut received = Received {
                            data: buffer.get(..arrival.length).unwrap_or_default().to_vec(),
                            from: (Address::of_socket(&from), from.port()),
                            to: arrival.to.map_or(member.bound, Address::from),
                            member: index,
                        };
                        if !self.wanted(&received) {
                            continue;
                        }
                        if member.given {
                            received.to = member.bound;
                        }
                        self.next = index + 1;
                        let own = arrival.own.map(Address::from);
                        self.senders.note(received.from, index, own);
                        return Some(Staged::Datagram(received));
                    }
                    Err(errno) if errno == WOULD_BLOCK => break,
                    Err(errno) if errno == rustix::io::Errno::INTR.raw_os_error() => {}
                    Err(errno) => return Some(Staged::Failed(errno)),
                }
            }
        }
        None
    }

    /// Takes what [`Udp::fetch_now`] staged.
    #[expect(dead_code, reason = "the DTLS classes use it")]
    pub(crate) fn take_staged(&mut self) -> Option<Staged> {
        self.staged.take()
    }

    /// The member that sends to `to`, and the address the datagram leaves
    /// from where the socket chooses it (`r[oosockets.udpsocket.send.from]`).
    fn sender_for(&self, to: (Address, u16)) -> Result<(usize, Option<Address>), i32> {
        if let Some((index, own)) = self.senders.find(&to)
            && let Some(member) = self.members.get(index)
        {
            return Ok((index, own.filter(|_| member.told)));
        }
        self.members
            .iter()
            .position(|member| member.takes(to.0.ip))
            .map(|index| (index, None))
            .ok_or_else(|| rustix::io::Errno::AFNOSUPPORT.raw_os_error())
    }

    /// Sends `data` without waiting: to the peer, or to `to`
    /// (`r[oosockets.udpsocket.send]`).
    pub(crate) fn send_now(&self, data: &[u8], to: Option<(Address, u16)>) -> Result<(), i32> {
        let Some(to) = to else {
            let Some(member) = self
                .peer
                .as_ref()
                .and_then(|peer| self.members.get(peer.member))
            else {
                return Err(transport::EBADF);
            };
            return rustix::net::send(&member.socket, data, rustix::net::SendFlags::empty())
                .map(drop)
                .map_err(|e| e.raw_os_error());
        };
        let (index, source) = self.sender_for(to)?;
        let Some(member) = self.members.get(index) else {
            return Err(transport::EBADF);
        };
        let destination = member.destination(to.0.with_port(to.1));
        if let Some(source) = source {
            match sys::send_from(member, data, destination, source.ip) {
                Ok(()) => return Ok(()),
                // An address the system will not send from: its own choice.
                Err(errno)
                    if errno == rustix::io::Errno::INVAL.raw_os_error()
                        || errno == rustix::io::Errno::ADDRNOTAVAIL.raw_os_error() => {}
                Err(errno) => return Err(errno),
            }
        }
        rustix::net::sendto(
            &member.socket,
            data,
            rustix::net::SendFlags::empty(),
            &destination,
        )
        .map(drop)
        .map_err(|e| e.raw_os_error())
    }

    /// Connects the member of `to`'s family to it
    /// (`r[oosockets.udpsocket.connect]`).
    pub(crate) fn connect_to(&mut self, host: Vec<u8>, to: (Address, u16)) -> Result<(), i32> {
        let index = self
            .members
            .iter()
            .position(|member| member.takes(to.0.ip))
            .ok_or_else(|| rustix::io::Errno::AFNOSUPPORT.raw_os_error())?;
        let member = &self.members[index];
        let destination = member.destination(to.0.with_port(to.1));
        // A connect the system refuses changes nothing: the old peer stays.
        rustix::net::connect(&member.socket, &destination).map_err(|e| e.raw_os_error())?;
        // The system lets a socket connect to its own address and port, so
        // that it hears itself: undone, as a refusal is.
        if member.local().is_some_and(|local| {
            local.ip() == destination.ip() && local.port() == destination.port()
        }) {
            self.disconnect_member(index);
            if self.peer.as_ref().is_some_and(|old| old.member == index) {
                self.peer = None;
            }
            return Err(rustix::io::Errno::CONNREFUSED.raw_os_error());
        }
        if let Some(old) = self.peer.take()
            && old.member != index
        {
            self.disconnect_member(old.member);
        }
        self.peer = Some(Peer {
            host,
            address: to.0,
            port: to.1,
            member: index,
        });
        // An error a peek left was the old peer's
        // (`r[oosockets.udpsocket.peek]`).
        match &self.staged {
            Some(Staged::Datagram(received)) if self.wanted(received) => {}
            Some(_) => self.staged = None,
            None => {}
        }
        Ok(())
    }

    /// Undoes the connection of member `index`, keeping its port (and its
    /// address, where the system keeps it).
    fn disconnect_member(&self, index: usize) {
        let Some(member) = self.members.get(index) else {
            return;
        };
        let _ = rustix::net::connect_unspec(&member.socket);
        // Linux gives back a port the system chose when the socket is
        // disconnected: the member takes it again.
        if member.local().map(|local| local.port()) != Some(self.port) {
            let address = member.bound.with_port(self.port);
            let _ = rustix::net::bind(&member.socket, &address);
        }
    }

    fn close_now(&mut self) {
        for member in self.members.drain(..) {
            transport::close(member.socket);
        }
        self.staged = None;
        self.peer = None;
    }

    /// The socket as the option engine sees it
    /// (`r[oosockets.options.datagram]`).
    pub(crate) fn option_socket<'a>(&'a self, kept: &'a mut options::Kept) -> OptionSocket<'a> {
        OptionSocket {
            class: if self.multicast.is_some() {
                options::Class::Multicast
            } else {
                options::Class::Udp
            },
            layer: Layer::Socket,
            descriptors: self.members.iter().map(|member| &member.socket).collect(),
            hosts: Vec::new(),
            port: Some(self.port_text()),
            timeouts: [
                options::millis(self.receive_timeout.1),
                options::millis(self.send_timeout.1),
            ],
            kept,
        }
    }
}

/// The calls that differ between systems: a receive that tells where the
/// datagram was sent to, and a send from a chosen address.
mod sys {
    use super::{IpAddr, Member, SocketAddr};

    /// A datagram read into a buffer.
    pub(super) struct Arrival {
        pub(super) length: usize,
        pub(super) from: SocketAddr,
        /// Where it was sent to, where the system tells.
        pub(super) to: Option<IpAddr>,
        /// The machine's own address it came to, which an answer leaves from
        /// (`r[oosockets.udpsocket.send.from]`): `None` where it was sent to a
        /// group or a broadcast address, or the system does not tell, as
        /// Apple's systems do not.
        pub(super) own: Option<IpAddr>,
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    use std::net::{Ipv4Addr, Ipv6Addr};

    /// Has the system tell `socket` where each datagram was sent to.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn tell(socket: &rustix::fd::OwnedFd, v6: bool) -> bool {
        use nix::sys::socket::{setsockopt, sockopt};
        let v4 = setsockopt(socket, sockopt::Ipv4PacketInfo, &true).is_ok();
        if v6 {
            setsockopt(socket, sockopt::Ipv6RecvPacketInfo, &true).is_ok()
        } else {
            v4
        }
    }

    /// Has the system tell `socket` where each datagram was sent to. An
    /// IPv4 datagram to a socket on `::` is told of as IPv6, at the IPv6
    /// address that maps the IPv4 one.
    #[cfg(target_vendor = "apple")]
    pub(super) fn tell(socket: &rustix::fd::OwnedFd, v6: bool) -> bool {
        use nix::sys::socket::{setsockopt, sockopt};
        if v6 {
            setsockopt(socket, sockopt::Ipv6RecvPacketInfo, &true).is_ok()
        } else {
            setsockopt(socket, sockopt::Ipv4RecvDstAddr, &true).is_ok()
        }
    }

    /// Other systems do not say where a datagram was sent to: the socket's
    /// own address stands for it (`r[oosockets.datagram.localaddress]`).
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    pub(super) fn tell(_socket: &rustix::fd::OwnedFd, _v6: bool) -> bool {
        false
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    fn errno_of(errno: nix::errno::Errno) -> i32 {
        std::io::Error::from(errno).raw_os_error().unwrap_or(0)
    }

    /// One datagram of `member` without waiting, into `buffer`.
    pub(super) fn receive(member: &Member, buffer: &mut [u8]) -> Result<Arrival, i32> {
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        if member.told {
            return receive_told(member, buffer);
        }
        let (length, _, from) =
            rustix::net::recvfrom(&member.socket, buffer, rustix::net::RecvFlags::empty())
                .map_err(|e| e.raw_os_error())?;
        let from = from
            .and_then(|from| SocketAddr::try_from(from).ok())
            .ok_or_else(|| rustix::io::Errno::AFNOSUPPORT.raw_os_error())?;
        Ok(Arrival {
            length,
            from,
            to: None,
            own: None,
        })
    }

    /// [`receive`] where the system tells where the datagram was sent to.
    /// Of an IPv4 datagram, Linux tells the address in its header and the
    /// machine's address an answer leaves from, which differ for one sent to
    /// a group or a broadcast address and are the same otherwise; Apple's
    /// systems tell the address in its header alone, and no answer leaves
    /// from a chosen address there (`r[oosockets.udpsocket.send.from]`).
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    fn receive_told(member: &Member, buffer: &mut [u8]) -> Result<Arrival, i32> {
        use nix::sys::socket::{
            ControlMessageOwned, MsgFlags, SockaddrStorage, cmsg_space, recvmsg,
        };
        use rustix::fd::AsRawFd as _;
        let mut space =
            vec![0u8; cmsg_space::<libc::in6_pktinfo>() + cmsg_space::<libc::in_pktinfo>()];
        let mut slices = [std::io::IoSliceMut::new(buffer)];
        let message = recvmsg::<SockaddrStorage>(
            member.socket.as_raw_fd(),
            &mut slices,
            Some(&mut space),
            MsgFlags::MSG_DONTWAIT,
        )
        .map_err(errno_of)?;
        let mut v6 = None;
        // The IPv4 address in the header, and where the system tells it, the
        // machine's address an answer leaves from.
        let mut v4: Option<(Ipv4Addr, Option<Ipv4Addr>)> = None;
        if let Ok(messages) = message.cmsgs() {
            for control in messages {
                match control {
                    ControlMessageOwned::Ipv6PacketInfo(info) => {
                        v6 = Some(Ipv6Addr::from(info.ipi6_addr.s6_addr));
                    }
                    #[cfg(any(target_os = "linux", target_os = "android"))]
                    ControlMessageOwned::Ipv4PacketInfo(info) => {
                        let header = Ipv4Addr::from(u32::from_be(info.ipi_addr.s_addr));
                        let local = Ipv4Addr::from(u32::from_be(info.ipi_spec_dst.s_addr));
                        v4 = Some((header, Some(local)));
                    }
                    #[cfg(target_vendor = "apple")]
                    ControlMessageOwned::Ipv4RecvDstAddr(header) => {
                        v4 = Some((Ipv4Addr::from(u32::from_be(header.s_addr)), None));
                    }
                    _ => {}
                }
            }
        }
        let to = v6
            .map(IpAddr::V6)
            .or_else(|| v4.map(|(header, _)| IpAddr::V4(header)));
        let own = match (v4, v6) {
            (Some((header, local)), _) => (local == Some(header)).then_some(IpAddr::V4(header)),
            // An IPv4 datagram the system told of only as IPv6 cannot be
            // told from one sent to a broadcast address.
            (None, Some(v6)) if cfg!(any(target_os = "linux", target_os = "android")) => {
                (!v6.is_multicast() && v6.to_ipv4_mapped().is_none()).then_some(IpAddr::V6(v6))
            }
            (None, _) => None,
        };
        let from = message
            .address
            .and_then(|storage| {
                if let Some(v4) = storage.as_sockaddr_in() {
                    Some(SocketAddr::V4(std::net::SocketAddrV4::from(*v4)))
                } else {
                    storage
                        .as_sockaddr_in6()
                        .map(|v6| SocketAddr::V6(std::net::SocketAddrV6::from(*v6)))
                }
            })
            .ok_or_else(|| rustix::io::Errno::AFNOSUPPORT.raw_os_error())?;
        Ok(Arrival {
            length: message.bytes,
            from,
            to,
            own,
        })
    }

    /// Sends `data` to `to` from address `source`, through `member`.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn send_from(
        member: &Member,
        data: &[u8],
        to: SocketAddr,
        source: IpAddr,
    ) -> Result<(), i32> {
        use nix::sys::socket::{ControlMessage, MsgFlags, SockaddrIn, SockaddrIn6, sendmsg};
        use rustix::fd::AsRawFd as _;
        let slices = [std::io::IoSlice::new(data)];
        let fd = member.socket.as_raw_fd();
        let sent = match to {
            SocketAddr::V6(v6) => {
                let source = match source {
                    IpAddr::V4(v4) => v4.to_ipv6_mapped(),
                    IpAddr::V6(v6) => v6,
                };
                let info = libc::in6_pktinfo {
                    ipi6_addr: libc::in6_addr {
                        s6_addr: source.octets(),
                    },
                    ipi6_ifindex: 0,
                };
                sendmsg(
                    fd,
                    &slices,
                    &[ControlMessage::Ipv6PacketInfo(&info)],
                    MsgFlags::MSG_DONTWAIT,
                    Some(&SockaddrIn6::from(v6)),
                )
            }
            SocketAddr::V4(v4) => {
                let IpAddr::V4(source) = source else {
                    return Err(rustix::io::Errno::AFNOSUPPORT.raw_os_error());
                };
                let info = libc::in_pktinfo {
                    ipi_ifindex: 0,
                    ipi_spec_dst: libc::in_addr {
                        s_addr: u32::from(source).to_be(),
                    },
                    ipi_addr: libc::in_addr { s_addr: 0 },
                };
                sendmsg(
                    fd,
                    &slices,
                    &[ControlMessage::Ipv4PacketInfo(&info)],
                    MsgFlags::MSG_DONTWAIT,
                    Some(&SockaddrIn::from(v4)),
                )
            }
        };
        sent.map(drop).map_err(errno_of)
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub(super) fn send_from(
        _member: &Member,
        _data: &[u8],
        _to: SocketAddr,
        _source: IpAddr,
    ) -> Result<(), i32> {
        Err(rustix::io::Errno::INVAL.raw_os_error())
    }
}

// --- The object --------------------------------------------------------------------

/// The native state of `object`, where it is a UDP socket's.
fn held(interp: &Interp, object: ObjRef) -> Option<Held> {
    match interp.heap.get(object).map(|object| &object.body) {
        Some(Body::Instance {
            native: Some(native),
            ..
        }) => match &**native {
            NativeState::Extension(state) => state.downcast_ref::<Held>().cloned(),
            _ => None,
        },
        _ => None,
    }
}

/// The UDP socket `receiver` is, or a closed one.
pub(crate) fn udp(interp: &Interp, receiver: ObjRef) -> SharedUdp {
    match held(interp, receiver) {
        Some(Held(shared)) => shared,
        None => Rc::new(RefCell::new(Udp::closed())),
    }
}

fn attach(interp: &mut Interp, receiver: ObjRef, state: Udp) -> Result<(), Failure> {
    let Some(Body::Instance { native, .. }) =
        interp.heap.get_mut(receiver).map(|object| &mut object.body)
    else {
        return Err(Raised::receiver_kind("UDPSocket").into());
    };
    if native
        .as_deref()
        .is_some_and(|held| !matches!(held, NativeState::Extension(_)))
    {
        return Err(Raised::receiver_kind("UDPSocket").into());
    }
    *native = Some(Box::new(NativeState::Extension(ExtensionState::new(
        Box::new(Held(Rc::new(RefCell::new(state)))),
    ))));
    Ok(())
}

// --- Making a socket -----------------------------------------------------------------

/// A new non-blocking UDP socket of `family`, its buffers at least
/// [`LEAST_BUFFER`] where the system allows it.
pub(crate) fn datagram_socket(family: AddressFamily) -> Result<OwnedFd, i32> {
    let socket =
        rustix::net::socket(family, SocketType::DGRAM, None).map_err(|e| e.raw_os_error())?;
    rustix::io::ioctl_fionbio(&socket, true).map_err(|e| e.raw_os_error())?;
    #[cfg(unix)]
    rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC).map_err(|e| e.raw_os_error())?;
    rxsock_sys::prepare_socket(socket.as_fd()).map_err(|e| e.raw_os_error())?;
    if rustix::net::sockopt::socket_recv_buffer_size(&socket).is_ok_and(|size| size < LEAST_BUFFER)
    {
        let _ = rustix::net::sockopt::set_socket_recv_buffer_size(&socket, LEAST_BUFFER);
    }
    if rustix::net::sockopt::socket_send_buffer_size(&socket).is_ok_and(|size| size < LEAST_BUFFER)
    {
        let _ = rustix::net::sockopt::set_socket_send_buffer_size(&socket, LEAST_BUFFER);
    }
    Ok(socket)
}

/// A socket on `address`; one on `::` takes IPv4 as well where `dual`, and a
/// `MulticastSocket`'s port may be shared (`r[oosockets.udpsocket.new]`,
/// `r[oosockets.multicastsocket.new]`).
fn bind_on(address: SocketAddr, shared: bool, dual: bool) -> Result<OwnedFd, i32> {
    let family = if address.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    };
    let socket = datagram_socket(family)?;
    if address.is_ipv6() {
        let dual = dual && address.ip().is_unspecified();
        rustix::net::sockopt::set_ipv6_v6only(&socket, !dual).map_err(|e| e.raw_os_error())?;
    }
    if shared {
        multicast::share_port(&socket)?;
    }
    rustix::net::bind(&socket, &address).map_err(|e| e.raw_os_error())?;
    Ok(socket)
}

/// The members of `sockets` made on `addresses`, which were `given` to the
/// socket rather than taken for every address of both families.
fn members_of(sockets: Vec<OwnedFd>, addresses: Vec<Address>, given: bool) -> Vec<Member> {
    sockets
        .into_iter()
        .zip(addresses)
        .map(|(socket, bound)| {
            let every = bound.ip.is_unspecified();
            let told = every && sys::tell(&socket, bound.ip.is_ipv6());
            Member {
                socket,
                bound,
                told,
                given: given && !every,
                dual: !given && bound.ip.is_ipv6(),
            }
        })
        .collect()
}

impl Udp {
    /// A socket of `members` on `port`, a `MulticastSocket`'s with
    /// `multicast`.
    fn of(members: Vec<Member>, port: u16, multicast: bool) -> Udp {
        let mut state = Udp::closed();
        state.members = members;
        state.port = port;
        state.multicast = multicast.then(multicast::Settings::default);
        state
    }

    /// A socket on every address, IPv6 and IPv4 where the machine has IPv6,
    /// on `port` (0 for one the system chooses), owned by its caller and
    /// attached to no object: the errno where it cannot be made
    /// (`r[oosockets.udpsocket.new]`).
    pub(crate) fn on_every_address(port: u16, multicast: bool) -> Result<Udp, i32> {
        let every = Address::from(IpAddr::V6(Ipv6Addr::UNSPECIFIED));
        let any4 = Address::from(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        let (socket, address) = match bind_on(every.with_port(port), multicast, true) {
            Ok(socket) => (socket, every),
            Err(errno) if errno == rustix::io::Errno::AFNOSUPPORT.raw_os_error() => {
                (bind_on(any4.with_port(port), multicast, true)?, any4)
            }
            Err(errno) => return Err(errno),
        };
        let chosen = server::port_of(&socket);
        let members = members_of(vec![socket], vec![address], false);
        Ok(Udp::of(members, chosen, multicast))
    }

    /// A socket on each of `addresses` (an address, or a name's), all on
    /// one port, `port` or one the system chooses that is free on all of
    /// them, owned by its caller and attached to no object
    /// (`r[oosockets.udpsocket.new]`).
    pub(crate) fn on_addresses(
        addresses: &[Address],
        port: u16,
        multicast: bool,
    ) -> Result<Udp, i32> {
        let (sockets, used, chosen) = server::on_every(addresses, port, |address| {
            bind_on(address, multicast, false)
        })?;
        let members = members_of(sockets, used, true);
        Ok(Udp::of(members, chosen, multicast))
    }

    /// The port the socket is on, 0 once closed.
    pub(crate) fn port(&self) -> u16 {
        if self.is_closed() { 0 } else { self.port }
    }

    /// The addresses the socket is on, as the system says; none once
    /// closed.
    pub(crate) fn local_addresses(&self) -> Vec<String> {
        self.members
            .iter()
            .map(|member| {
                member
                    .local()
                    .map_or(member.bound, |local| Address::of_socket(&local))
                    .text()
            })
            .collect()
    }

    /// Closes every system socket, ending the waits on them in every
    /// activity (`r[oosockets.udpsocket.close]`).
    pub(crate) fn close(&mut self) {
        self.close_now();
    }
}

/// What an `init` holds while a name is looked up.
#[derive(Debug)]
struct Making {
    name: Vec<u8>,
    port: u16,
    multicast: bool,
}

/// `UDPSocket~new`'s `init([port] [, address])`
/// (`r[oosockets.udpsocket.new]`), and `MulticastSocket`'s with `multicast`.
pub(crate) fn init_with(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    multicast: bool,
) -> Answered {
    check_count(args, 0, 2)?;
    let port = match args.first().copied().flatten() {
        None => 0,
        Some(value) => address::listening_port(interp, value, "port")?,
    };
    let host = match args.get(1).copied().flatten() {
        None => Vec::new(),
        Some(value) => address::text_argument(interp, value)?,
    };
    if host.is_empty() {
        return match Udp::on_every_address(port, multicast) {
            Ok(state) => {
                attach(interp, receiver, state)?;
                Ok(None)
            }
            Err(errno) => {
                let port_text = port.to_string().into_bytes();
                let subject = Subject {
                    hosts: &[],
                    port: Some(&port_text),
                };
                Err(error::raise(Layer::Socket, &NetError::os(errno), subject))
            }
        };
    }
    if let Some(address) = Address::parse(&host) {
        return bind_named(interp, receiver, &host, &[address], port, multicast);
    }
    let deadline = wait::deadline(interp, lookup_limit(interp, None));
    lookup::ask(
        interp,
        Question::Addresses(host.clone()),
        deadline,
        receiver,
        Box::new(Making {
            name: host,
            port,
            multicast,
        }),
        |interp, answer, receiver, held| {
            let Ok(making) = held.downcast::<Making>() else {
                return Err(Loud::scheduler_inconsistency(
                    "a UDP socket resumed with another wait",
                )
                .into());
            };
            let port_text = making.port.to_string().into_bytes();
            let hosts = [making.name.clone()];
            let subject = Subject {
                hosts: &hosts,
                port: Some(&port_text),
            };
            match answer {
                Ok(Answer::Addresses(found)) => bind_named(
                    interp,
                    receiver,
                    &making.name,
                    &found,
                    making.port,
                    making.multicast,
                ),
                Ok(_) => {
                    Err(Loud::scheduler_inconsistency("a lookup answered another question").into())
                }
                Err(Unanswered::Failed(failure)) => {
                    Err(error::raise(Layer::Socket, &failure, subject))
                }
                Err(Unanswered::TimedOut) => {
                    Err(error::raise(Layer::Socket, &NetError::timed_out(), subject))
                }
                Err(Unanswered::Halted) => Ok(None),
            }
        },
    )
}

/// Makes the socket on the addresses of `host` (an address, or a name's).
fn bind_named(
    interp: &mut Interp,
    receiver: ObjRef,
    host: &[u8],
    addresses: &[Address],
    port: u16,
    multicast: bool,
) -> Answered {
    match Udp::on_addresses(addresses, port, multicast) {
        Ok(state) => {
            attach(interp, receiver, state)?;
            Ok(None)
        }
        Err(errno) => {
            let port_text = port.to_string().into_bytes();
            let hosts = [host.to_vec()];
            let subject = Subject {
                hosts: &hosts,
                port: Some(&port_text),
            };
            Err(error::raise(Layer::Socket, &NetError::os(errno), subject))
        }
    }
}

/// `UDPSocket~new`'s `init`.
pub(crate) fn init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    init_with(interp, receiver, args, false)
}

// --- Hosts and ports ---------------------------------------------------------------

/// The address of a name's `found` addresses a socket of `members` sends to:
/// the first IPv4 one where it takes IPv4, else the first IPv6 one
/// (`r[oosockets.udpsocket.send.name]`).
fn chosen(members: &[Member], found: &[Address]) -> Option<Address> {
    let v4 = members.iter().any(Member::takes_v4);
    let v6 = members.iter().any(Member::takes_v6);
    found
        .iter()
        .find(|address| v4 && address.ip.is_ipv4())
        .or_else(|| found.iter().find(|address| v6 && address.ip.is_ipv6()))
        .or_else(|| found.first())
        .copied()
}

/// What a send, a connect or a join does once its host and port are known.
#[derive(Debug)]
pub(crate) enum Action {
    Send(Vec<u8>),
    Connect,
    Join { interface: Vec<u8>, leave: bool },
}

/// How long a send has waited for room, which `sendTimeout` limits
/// (`r[oosockets.udpsocket.sendtimeout]`).
#[derive(Debug, Default)]
pub(crate) struct Waited {
    /// When the send first found no room.
    since: Option<Instant>,
    /// A wait for room ended by its deadline.
    expired: bool,
}

/// What a send that found no room does next.
enum Room {
    /// Gives up: the time `sendTimeout` allows is over.
    Expired,
    /// Waits for room until the deadline, where there is one.
    Until(Option<Instant>),
}

impl Waited {
    /// What a send that finds no room does at `now`, given the `limit` of
    /// `sendTimeout`. The time counts from the first time the send found
    /// none, so that a wait that ends early does not start it over.
    fn room(&mut self, now: Instant, limit: wait::Limit) -> Room {
        let began = *self.since.get_or_insert(now);
        // No limit, or one no clock reaches, waits as long as it takes.
        let Some(deadline) = limit.and_then(|limit| began.checked_add(limit)) else {
            return Room::Until(None);
        };
        if self.expired || now >= deadline {
            Room::Expired
        } else {
            Room::Until(Some(deadline))
        }
    }
}

/// A send, a connect or a join while its host and port are looked up, and
/// a send while it waits for room.
#[derive(Debug)]
pub(crate) struct Resolving {
    pub(crate) host: Vec<u8>,
    pub(crate) port_text: Vec<u8>,
    pub(crate) port: Port,
    pub(crate) address: Option<Address>,
    pub(crate) action: Action,
    pub(crate) deadline: Option<Instant>,
    /// How long a send has waited for room.
    pub(crate) waited: Waited,
}

impl Resolving {
    fn subject_hosts(&self) -> Vec<Vec<u8>> {
        vec![self.host.clone()]
    }

    /// The failure of `error`: about the host and the port given, or, for a
    /// join, the group and the socket's port.
    fn fail(&self, shared: &SharedUdp, error: &NetError) -> Failure {
        match self.action {
            Action::Join { .. } => shared.borrow().failure(error, &self.subject_hosts()),
            _ => {
                let hosts = self.subject_hosts();
                error::raise(
                    Layer::Socket,
                    error,
                    Subject {
                        hosts: &hosts,
                        port: Some(&self.port_text),
                    },
                )
            }
        }
    }
}

/// Goes on with `resolving` for the socket `receiver`: looks up its port's
/// service and its host's name where they are not known yet, then does its
/// action.
pub(crate) fn resolve_step(
    interp: &mut Interp,
    receiver: ObjRef,
    resolving: Resolving,
) -> Answered {
    let shared = udp(interp, receiver);
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    if let Port::Service(name) = &resolving.port {
        let question = Question::Service {
            name: name.clone(),
            datagram: true,
        };
        let deadline = resolving.deadline;
        return lookup::ask(
            interp,
            question,
            deadline,
            receiver,
            Box::new(resolving),
            resolved,
        );
    }
    if resolving.address.is_none() {
        if let Some(address) = Address::parse(&resolving.host) {
            let mut resolving = resolving;
            resolving.address = Some(address);
            return resolve_step(interp, receiver, resolving);
        }
        let question = Question::Addresses(resolving.host.clone());
        let deadline = resolving.deadline;
        return lookup::ask(
            interp,
            question,
            deadline,
            receiver,
            Box::new(resolving),
            resolved,
        );
    }
    act(interp, receiver, &shared, resolving)
}

/// [`resolve_step`]'s lookups' continuation.
fn resolved(
    interp: &mut Interp,
    answer: Result<Answer, Unanswered>,
    receiver: ObjRef,
    held: Box<dyn std::any::Any + Send>,
) -> Answered {
    let Ok(resolving) = held.downcast::<Resolving>() else {
        return Err(Loud::scheduler_inconsistency("a UDP lookup resumed with another wait").into());
    };
    let mut resolving = *resolving;
    let shared = udp(interp, receiver);
    match answer {
        Ok(Answer::Port(number)) => resolving.port = Port::Number(number),
        Ok(Answer::Addresses(found)) => {
            let state = shared.borrow();
            let address = match resolving.action {
                Action::Join { .. } => found.first().copied(),
                _ => chosen(state.members(), &found),
            };
            drop(state);
            let Some(address) = address else {
                let error = NetError::lookup(unknown_host());
                return Err(resolving.fail(&shared, &error));
            };
            resolving.address = Some(address);
        }
        Ok(Answer::Name(_)) => {
            return Err(Loud::scheduler_inconsistency("a lookup answered another question").into());
        }
        Err(Unanswered::Failed(failure)) => return Err(resolving.fail(&shared, &failure)),
        Err(Unanswered::TimedOut) => {
            return Err(resolving.fail(&shared, &NetError::timed_out()));
        }
        Err(Unanswered::Halted) => return Ok(None),
    }
    resolve_step(interp, receiver, resolving)
}

/// The resolver's error for a name without an address.
fn unknown_host() -> i32 {
    #[cfg(unix)]
    {
        libc::EAI_NONAME
    }
    #[cfg(windows)]
    {
        windows_sys::Win32::Networking::WinSock::WSAHOST_NOT_FOUND
    }
}

/// Does `resolving`'s action, its host's address and its port known.
fn act(
    interp: &mut Interp,
    receiver: ObjRef,
    shared: &SharedUdp,
    resolving: Resolving,
) -> Answered {
    let Some(address) = resolving.address else {
        return Err(Loud::scheduler_inconsistency("a UDP call acted without its address").into());
    };
    let port = match resolving.port {
        Port::Number(number) => number,
        Port::Service(_) => 0,
    };
    match &resolving.action {
        Action::Send(data) => {
            let sent = shared.borrow().send_now(data, Some((address, port)));
            match sent {
                Ok(()) => Ok(None),
                Err(errno) if errno == WOULD_BLOCK => {
                    wait_for_room(interp, receiver, shared, resolving)
                }
                Err(errno) => Err(resolving.fail(shared, &NetError::os(errno))),
            }
        }
        Action::Connect => {
            let host = resolving.host.clone();
            let connected = shared.borrow_mut().connect_to(host, (address, port));
            connected.map_err(|errno| resolving.fail(shared, &NetError::os(errno)))?;
            Ok(None)
        }
        Action::Join { interface, leave } => {
            multicast::membership(interp, shared, &resolving.host, address, interface, *leave)?;
            Ok(None)
        }
    }
}

/// Waits until a member can take the datagram `resolving` sends, then sends
/// it.
fn wait_for_room(
    interp: &mut Interp,
    receiver: ObjRef,
    shared: &SharedUdp,
    mut resolving: Resolving,
) -> Answered {
    let limit = shared.borrow().send_timeout.1;
    let deadline = match resolving.waited.room(interp.now(), limit) {
        Room::Expired => return Err(resolving.fail(shared, &NetError::timed_out())),
        Room::Until(deadline) => deadline,
    };
    let polls: Vec<PollRequest> = shared
        .borrow()
        .members
        .iter()
        .map(|member| (transport::raw(&member.socket), PollFlags::OUT))
        .collect();
    let mark = crate::builtin::rxsock::mark_parked(&polls);
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark,
            kept: receiver,
        },
        Box::new(resolving),
        room_resume,
    )
}

fn room_resume(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(resolving) = held.downcast::<Resolving>() else {
        return Err(Loud::scheduler_inconsistency("a UDP send resumed with another wait").into());
    };
    if ended.halted {
        return Ok(None);
    }
    let mut resolving = *resolving;
    resolving.waited.expired = ended.timed_out;
    resolve_step(interp, receiver, resolving)
}

/// Sends what waits for room on a connected socket.
fn connected_room_resume(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(held) = held.downcast::<(Vec<u8>, Waited)>() else {
        return Err(Loud::scheduler_inconsistency("a UDP send resumed with another wait").into());
    };
    if ended.halted {
        return Ok(None);
    }
    let (data, mut waited) = *held;
    waited.expired = ended.timed_out;
    send_connected(interp, receiver, data, waited)
}

/// Sends `data` to the peer of the connected socket `receiver`.
fn send_connected(
    interp: &mut Interp,
    receiver: ObjRef,
    data: Vec<u8>,
    mut waited: Waited,
) -> Answered {
    let shared = udp(interp, receiver);
    let state = shared.borrow();
    if state.is_closed() {
        return Err(state.closed_failure());
    }
    let Some(peer) = state.peer.clone() else {
        // Disconnected while it waited: nowhere to send to.
        return Err(state.failure(
            &NetError::os(rustix::io::Errno::NOTCONN.raw_os_error()),
            &[],
        ));
    };
    match state.send_now(&data, None) {
        Ok(()) => Ok(None),
        Err(errno) if errno == WOULD_BLOCK => {
            let deadline = match waited.room(interp.now(), state.send_timeout.1) {
                Room::Expired => {
                    return Err(peer_failure(&peer, &NetError::timed_out()));
                }
                Room::Until(deadline) => deadline,
            };
            let polls = state.receive_polls(true);
            drop(state);
            let mark = crate::builtin::rxsock::mark_parked(&polls);
            wait::park(
                interp,
                wait::Wait {
                    polls,
                    deadline,
                    mark,
                    kept: receiver,
                },
                Box::new((data, waited)),
                connected_room_resume,
            )
        }
        Err(errno) => Err(peer_failure(&peer, &NetError::os(errno))),
    }
}

/// The failure of a call on a connected socket, about its peer.
fn peer_failure(peer: &Peer, error: &NetError) -> Failure {
    let hosts = [peer.host.clone()];
    let port = peer.port.to_string().into_bytes();
    error::raise(
        Layer::Socket,
        error,
        Subject {
            hosts: &hosts,
            port: Some(&port),
        },
    )
}

// --- send and connect --------------------------------------------------------------

/// `send(data [, host, port])` (`r[oosockets.udpsocket.send]`).
pub(crate) fn send(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let shared = udp(interp, receiver);
    let connected = shared.borrow().peer.clone();
    if let Some(peer) = connected {
        check_count(args, 1, 3)?;
        if args.iter().skip(1).any(Option::is_some) {
            let mut with = b"a UDPSocket connected to ".to_vec();
            with.extend_from_slice(&address::endpoint(
                peer.address.text().as_bytes(),
                peer.port,
            ));
            return Err(Raised::syntax(
                88,
                938,
                vec![b"A host and port".to_vec(), with, b"send(data)".to_vec()],
            )
            .into());
        }
        let data = address::text_argument(interp, args[0].unwrap_or(ObjRef::NIL))?;
        return send_connected(interp, receiver, data, Waited::default());
    }
    check_count(args, 3, 3)?;
    let data = address::text_argument(interp, args[0].unwrap_or(ObjRef::NIL))?;
    let host = address::host_argument(interp, args[1].unwrap_or(ObjRef::NIL), "host")?;
    let port_value = args[2].unwrap_or(ObjRef::NIL);
    let port = address::connecting_port(interp, port_value, "port")?;
    let port_text = address::text_argument(interp, port_value)?;
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    let deadline = wait::deadline(interp, lookup_limit(interp, None));
    resolve_step(
        interp,
        receiver,
        Resolving {
            host,
            port_text,
            port,
            address: None,
            action: Action::Send(data),
            deadline,
            waited: Waited::default(),
        },
    )
}

/// `connect(host, port)` (`r[oosockets.udpsocket.connect]`).
pub(crate) fn connect(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 2, 2)?;
    let host = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "host")?;
    let port_value = args[1].unwrap_or(ObjRef::NIL);
    let port = address::connecting_port(interp, port_value, "port")?;
    let port_text = address::text_argument(interp, port_value)?;
    let shared = udp(interp, receiver);
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    let deadline = wait::deadline(interp, lookup_limit(interp, None));
    resolve_step(
        interp,
        receiver,
        Resolving {
            host,
            port_text,
            port,
            address: None,
            action: Action::Connect,
            deadline,
            waited: Waited::default(),
        },
    )
}

/// Whether this system can undo a connection of a UDP socket: FreeBSD
/// cannot (`r[oosockets.udpsocket.disconnect.freebsd]`).
const DISCONNECTS: bool = !cfg!(target_os = "freebsd");

/// `disconnect` (`r[oosockets.udpsocket.disconnect]`).
pub(crate) fn disconnect(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let shared = udp(interp, receiver);
    let mut state = shared.borrow_mut();
    let Some(peer) = state.peer.clone() else {
        return Ok(None);
    };
    if !DISCONNECTS {
        let error = NetError {
            what: "disconnect is not supported on this system".to_owned(),
            ..NetError::os(rustix::io::Errno::OPNOTSUPP.raw_os_error())
        };
        return Err(peer_failure(&peer, &error));
    }
    state.peer = None;
    state.disconnect_member(peer.member);
    // An error a peek left was the peer's (`r[oosockets.udpsocket.peek]`).
    if let Some(Staged::Failed(_)) = state.staged {
        state.staged = None;
    }
    Ok(None)
}

/// `connected`.
pub(crate) fn connected(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let on = udp(interp, receiver).borrow().peer.is_some();
    Ok(Some(boolean(interp, on)))
}

/// `remoteAddress`: the peer's address, the null string where there is
/// none.
pub(crate) fn remote_address(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = udp(interp, receiver)
        .borrow()
        .peer
        .as_ref()
        .map(|peer| peer.address.text())
        .unwrap_or_default();
    Ok(Some(interp.text(text.as_bytes())))
}

/// `remotePort`: the peer's port, 0 where there is none.
pub(crate) fn remote_port(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let port = udp(interp, receiver)
        .borrow()
        .peer
        .as_ref()
        .map_or(0, |peer| peer.port);
    Ok(Some(interp.text(port.to_string().as_bytes())))
}

// --- receive and peek --------------------------------------------------------------

/// What a receive holds across its waits.
struct Receiving {
    deadline: Option<Instant>,
    peek: bool,
}

/// The socket and the `Datagram` class a receive keeps across its waits.
fn kept_parts(interp: &Interp, kept: ObjRef) -> Result<(ObjRef, ObjRef), Failure> {
    match interp.array_slots(kept) {
        Some([Some(receiver), Some(class)]) => Ok((*receiver, *class)),
        _ => Err(Loud::scheduler_inconsistency("a receive resumed without its socket").into()),
    }
}

fn receive_with(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    peek: bool,
) -> Answered {
    check_count(args, 0, 0)?;
    let shared = udp(interp, receiver);
    if shared.borrow().is_closed() {
        return Err(shared.borrow().closed_failure());
    }
    // The class of the datagrams is found now, while the method's package is
    // the running one, and kept across the waits.
    let Some(class) = interp.find_class(b"DATAGRAM", true) else {
        return Err(Loud::scheduler_inconsistency("oosockets.cls has no Datagram class").into());
    };
    let kept = interp.new_array(&[Some(receiver), Some(class)]);
    interp.roots.activity_mut().push_temp(kept);
    let limit = shared.borrow().receive_timeout.1;
    let deadline = wait::deadline(interp, limit);
    shared.borrow_mut().receives += 1;
    receive_step(interp, kept, &shared, Receiving { deadline, peek })
}

/// Ends a receive: it is no longer under way.
fn leave(shared: &SharedUdp) {
    let mut state = shared.borrow_mut();
    state.receives = state.receives.saturating_sub(1);
}

fn receive_step(
    interp: &mut Interp,
    kept: ObjRef,
    shared: &SharedUdp,
    receiving: Receiving,
) -> Answered {
    let found = {
        let mut state = shared.borrow_mut();
        if state.is_closed() {
            drop(state);
            leave(shared);
            return Err(shared.borrow().closed_failure());
        }
        // A peek leaves what it found, an error as well, for the next
        // receive (`r[oosockets.udpsocket.peek]`).
        if receiving.peek {
            state.fetch_now().cloned()
        } else {
            state.take_now()
        }
    };
    match found {
        Some(Staged::Datagram(received)) => {
            leave(shared);
            let (_, class) = kept_parts(interp, kept)?;
            return datagram_object(interp, class, &received).map(Some);
        }
        Some(Staged::Failed(errno)) => {
            leave(shared);
            let state = shared.borrow();
            let error = NetError::os(errno);
            return Err(match &state.peer {
                Some(peer) => peer_failure(peer, &error),
                None => state.failure(&error, &[]),
            });
        }
        None => {}
    }
    if receiving
        .deadline
        .is_some_and(|deadline| interp.now() >= deadline)
    {
        leave(shared);
        return Ok(Some(ObjRef::NIL));
    }
    let polls = shared.borrow().receive_polls(false);
    let mark = crate::builtin::rxsock::mark_parked(&polls);
    let deadline = receiving.deadline;
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark,
            kept,
        },
        Box::new(receiving),
        receive_resume,
    )
}

fn receive_resume(interp: &mut Interp, kept: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(receiving) = held.downcast::<Receiving>() else {
        return Err(Loud::scheduler_inconsistency("a receive resumed with another wait").into());
    };
    let (receiver, _) = kept_parts(interp, kept)?;
    let shared = udp(interp, receiver);
    if ended.halted {
        leave(&shared);
        return Ok(Some(ObjRef::NIL));
    }
    receive_step(interp, kept, &shared, *receiving)
}

/// A `Datagram` of `class` for `received`
/// (`r[oosockets.datagram.attributes]`).
fn datagram_object(
    interp: &mut Interp,
    class: ObjRef,
    received: &Received,
) -> Result<ObjRef, Failure> {
    let object = crate::dispatch::new_bare_instance(interp, class)?;
    let owner = interp.pool_owner(object)?;
    let data = interp.text_built(received.data.clone());
    interp.set_pool_variable(owner, class, b"DATA", data);
    let sender = interp.text(received.from.0.text().as_bytes());
    interp.set_pool_variable(owner, class, b"ADDRESS", sender);
    let port = interp.text(received.from.1.to_string().as_bytes());
    interp.set_pool_variable(owner, class, b"PORT", port);
    let to = interp.text(received.to.text().as_bytes());
    interp.set_pool_variable(owner, class, b"LOCALADDRESS", to);
    Ok(object)
}

/// `receive` (`r[oosockets.udpsocket.receive]`).
pub(crate) fn receive(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    receive_with(interp, receiver, args, false)
}

/// `peek` (`r[oosockets.udpsocket.peek]`).
pub(crate) fn peek(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    receive_with(interp, receiver, args, true)
}

/// `available`: the size of the datagram a receive would return now, 0
/// for none, once closed, and while a receive is under way
/// (`r[oosockets.udpsocket.available]`).
pub(crate) fn available(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let size = {
        let shared = udp(interp, receiver);
        let mut state = shared.borrow_mut();
        if state.is_closed() || state.receives > 0 {
            0
        } else {
            match state.fetch_now() {
                Some(Staged::Datagram(received)) => received.data.len(),
                _ => 0,
            }
        }
    };
    Ok(Some(interp.text(size.to_string().as_bytes())))
}

/// `readable([timeout] [, mode])`: `select` of this socket alone
/// (`r[oosockets.udpsocket.readable]`).
pub(crate) fn readable(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    let mode = select::mode_argument(interp, args.get(1).copied().flatten())?;
    select::readable(interp, receiver, args.first().copied().flatten(), mode)
}

/// A UDP socket as `select` and `readable` see it.
struct Watched(SharedUdp);

/// The UDP socket `object` is, for `select`.
pub(crate) fn selectable(interp: &Interp, object: ObjRef) -> Option<Box<dyn Selectable>> {
    let Held(shared) = held(interp, object)?;
    let member: Box<dyn Selectable> = Box::new(Watched(shared));
    Some(member)
}

impl Selectable for Watched {
    /// Ready when a datagram a receive would return waits, or an error the
    /// system reported, or once closed; a receive under way holds the socket
    /// (`r[oosockets.udpsocket.readable]`). Ready to write when a datagram
    /// can be sent without waiting.
    fn readiness(&self, mode: Mode) -> Readiness {
        let mut state = self.0.borrow_mut();
        if state.is_closed() {
            return Readiness::Ready;
        }
        if mode == Mode::Write {
            return Readiness::Waits {
                polls: state.receive_polls(true),
                decides: true,
            };
        }
        if state.receives > 0 {
            return Readiness::Later;
        }
        if state.fetch_now().is_some() {
            return Readiness::Ready;
        }
        Readiness::Waits {
            polls: state.receive_polls(false),
            decides: false,
        }
    }
}

// --- The other methods ---------------------------------------------------------------

/// `close` (`r[oosockets.udpsocket.close]`).
pub(crate) fn close(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    udp(interp, receiver).borrow_mut().close();
    Ok(Some(interp.text(b"READY:")))
}

/// `localAddress` (`r[oosockets.udpsocket.localaddress]`): while connected,
/// the address the peer is reached from.
pub(crate) fn local_address(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = {
        let shared = udp(interp, receiver);
        let state = shared.borrow();
        let index = state.peer.as_ref().map_or(0, |peer| peer.member);
        state
            .members
            .get(index)
            .map(|member| {
                member
                    .local()
                    .map_or(member.bound, |local| Address::of_socket(&local))
                    .text()
            })
            .unwrap_or_default()
    };
    Ok(Some(interp.text(text.as_bytes())))
}

/// `localAddresses`: a new `Array` at every call, empty once closed.
pub(crate) fn local_addresses(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let all = udp(interp, receiver).borrow().local_addresses();
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(all.len());
    for text in all {
        let item = interp.text(text.as_bytes());
        interp.roots.activity_mut().push_temp(item);
        slots.push(Some(item));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    Ok(Some(array))
}

/// The system's sockets of `receiver`, in the order of its addresses: none
/// once closed.
fn socket_ids(interp: &Interp, receiver: ObjRef) -> Vec<SocketId> {
    udp(interp, receiver)
        .borrow()
        .members
        .iter()
        .map(|member| transport::raw(&member.socket))
        .collect()
}

/// `handle` (`r[oosockets.index.handles]`).
pub(crate) fn handle(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let ids = socket_ids(interp, receiver);
    super::handle::first(interp, &ids)
}

/// `handles` (`r[oosockets.index.handles]`).
pub(crate) fn handles(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let ids = socket_ids(interp, receiver);
    super::handle::all(interp, &ids)
}

/// `localPort`: 0 once closed.
pub(crate) fn local_port(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let port = udp(interp, receiver).borrow().port();
    Ok(Some(interp.text(port.to_string().as_bytes())))
}

/// `string` (`r[oosockets.udpsocket.string]`).
pub(crate) fn string(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let shown = {
        let shared = udp(interp, receiver);
        let state = shared.borrow();
        let class = if state.multicast.is_some() {
            "MulticastSocket"
        } else {
            "UDPSocket"
        };
        format!("a {class} on port {}", state.port)
    };
    Ok(Some(interp.text(shown.as_bytes())))
}

/// `receiveTimeout`.
pub(crate) fn receive_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = udp(interp, receiver).borrow().receive_timeout.0.clone();
    Ok(Some(match text {
        Some(text) => interp.text_built(text),
        None => ObjRef::NIL,
    }))
}

/// `receiveTimeout=` (`r[oosockets.udpsocket.receivetimeout]`).
pub(crate) fn set_receive_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    let setting = if value == ObjRef::NIL {
        (None, None)
    } else {
        let limit = wait::seconds(interp, value, "receiveTimeout")?;
        (Some(address::text_argument(interp, value)?), limit)
    };
    udp(interp, receiver).borrow_mut().receive_timeout = setting;
    Ok(None)
}

/// `sendTimeout` (`r[oosockets.udpsocket.sendtimeout]`).
pub(crate) fn send_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = udp(interp, receiver).borrow().send_timeout.0.clone();
    Ok(Some(match text {
        Some(text) => interp.text_built(text),
        None => ObjRef::NIL,
    }))
}

/// `sendTimeout=` (`r[oosockets.udpsocket.sendtimeout]`).
pub(crate) fn set_send_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = args[0].unwrap_or(ObjRef::NIL);
    let setting = if value == ObjRef::NIL {
        (None, None)
    } else {
        let limit = wait::seconds(interp, value, "sendTimeout")?;
        (Some(address::text_argument(interp, value)?), limit)
    };
    udp(interp, receiver).borrow_mut().send_timeout = setting;
    Ok(None)
}

#[cfg(test)]
mod tests;

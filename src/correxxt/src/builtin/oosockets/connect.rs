//! Making a connection: `TCPSocket~new` and `UnixSocket~new`
//! (`r[oosockets.tcpsocket.new]`, `r[oosockets.unixsocket.new]`).
//!
//! A host's addresses are tried as RFC 8305 has them: an attempt that has
//! neither succeeded nor failed after [`ATTEMPT_DELAY`] lets the next one
//! start beside it, and one that fails lets the next start at once; the
//! first connection made is kept and the others dropped. The names of a
//! collection are looked up together, and their addresses join those still
//! to be tried in the collection's order as they come. With a local port only
//! one attempt is under way at a time. The whole of it, lookups included, is
//! one wait of the calling activity, which a halt ends.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use correxxt_core::ObjRef;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{AddressFamily, SocketType};

use super::address::{self, Address, Port};
use super::error::{self, Layer, NetError, Subject};
use super::lookup::{self, Answer, Begun, Outcome, Question, Ticket};
use super::network::lookup_limit;
use super::secured::Secured;
use super::stream::{self, Answered, Connection, Kind, check_count};
use super::tls;
use super::transport::{self, Plain, Transport};
use super::wait::{self, EndMark};
use crate::builtin::rxsock_sys::{self, PollRequest};
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// How long an attempt runs alone before the next address is tried beside
/// it (`r[oosockets.tcpsocket.new.attempts]`).
pub(crate) const ATTEMPT_DELAY: Duration = Duration::from_millis(250);

/// How far a failed attempt got: an error of a later rank is raised before
/// one of an earlier (`r[oosockets.tcpsocket.new.error]`).
fn rank(error: &NetError) -> u8 {
    match error.name.as_str() {
        "ECONNREFUSED" | "ECONNRESET" | "WSAECONNREFUSED" | "WSAECONNRESET" => 3,
        "ETIMEDOUT" | "WSAETIMEDOUT" => 2,
        _ => 1,
    }
}

/// One entry of the hosts: an address, or a name and what its lookup has
/// found.
enum Entry {
    Address(Address),
    Name {
        name: Vec<u8>,
        ticket: Option<Ticket>,
        found: Option<Result<Vec<Address>, NetError>>,
    },
}

impl Entry {
    fn new(text: &[u8]) -> Entry {
        match Address::parse(text) {
            Some(address) => Entry::Address(address),
            None => Entry::Name {
                name: text.to_vec(),
                ticket: None,
                found: None,
            },
        }
    }

    /// The entry's addresses, as far as they are known.
    fn addresses(&self) -> &[Address] {
        match self {
            Entry::Address(address) => std::slice::from_ref(address),
            Entry::Name {
                found: Some(Ok(found)),
                ..
            } => found,
            Entry::Name { .. } => &[],
        }
    }

    fn known(&self) -> bool {
        !matches!(self, Entry::Name { found: None, .. })
    }
}

/// A lookup the connection needs besides its hosts' addresses.
enum Side<T> {
    Known(T),
    Asking(Vec<u8>, Option<Ticket>),
}

/// An attempt under way.
struct Attempt {
    socket: OwnedFd,
    to: Address,
    started: Instant,
    /// A given-up address tried again: when its share of the time left
    /// ends, where another is still to be tried after it.
    share_end: Option<Instant>,
}

/// A connection being made.
struct Connecting {
    entries: Vec<Entry>,
    /// The host was one string: its addresses alternate between the
    /// families.
    single: bool,
    /// What failures name: the hosts as given, and the port as shown.
    hosts: Vec<Vec<u8>>,
    port_text: Vec<u8>,
    port: Side<u16>,
    local: Option<Side<Address>>,
    local_port: Option<u16>,
    /// When the whole connection gives up.
    deadline: Option<Instant>,
    /// When the lookups without a limit of the connection's give up.
    lookup_deadline: Option<Instant>,
    /// Per entry, how many of its addresses have been tried.
    tried: Vec<usize>,
    attempts: Vec<Attempt>,
    /// With a local port: the addresses given up for the next, to be tried
    /// again once every other has failed.
    given_up: VecDeque<Address>,
    retrying: bool,
    next_start: Option<Instant>,
    /// The failure of the attempt that got furthest.
    best: Option<NetError>,
    /// The shown host of the connection, where the host was one string.
    shown_host: Option<Vec<u8>>,
    /// Whether any attempt was made.
    attempted: bool,
    /// A `TLSSocket`'s client: the connection made speaks TLS.
    tls: Option<TlsClient>,
}

/// What a `TLSSocket` makes its session with.
struct TlsClient {
    client: tls::config::Client,
    /// The system verifies the server's certificate.
    off_baton: bool,
}

/// `TCPSocket~new`'s `init(host, port [, connectTimeout] [, localAddress]
/// [, localPort])`.
pub(crate) fn tcp_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 2, 5)?;
    let arg = |index: usize| args.get(index).copied().flatten();
    init(
        interp,
        receiver,
        [arg(0), arg(1), arg(2), arg(3), arg(4)],
        None,
    )
}

/// `TLSSocket~new`'s `init(host, port [, options] [, connectTimeout]
/// [, localAddress] [, localPort])` (`r[oosockets.tlssocket.new]`): the
/// options are checked before anything is looked up, and the handshake is
/// made within the connect timeout.
pub(crate) fn tls_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 2, 6)?;
    let arg = |index: usize| args.get(index).copied().flatten();
    let host = arg(0).unwrap_or(ObjRef::NIL);
    if !crate::redirect::is_string(interp, host)
        && interp.is_instance_of_rexx_class(host, b"COLLECTION")
    {
        // The certificate is verified by one name: a collection has none
        // (`r[oosockets.tlssocket.new]`).
        return Err(Raised::syntax(
            88,
            938,
            vec![
                b"a collection of hosts".to_vec(),
                b"TLSSocket~new".to_vec(),
                b"a TCPSocket and its startTLS with the name the certificate has".to_vec(),
            ],
        )
        .into());
    }
    let settings = stream::secure::client_settings(interp, arg(2))?;
    let (client, off_baton) = stream::secure::client_config(&settings)?;
    let tls = TlsClient { client, off_baton };
    init(
        interp,
        receiver,
        [arg(0), arg(1), arg(3), arg(4), arg(5)],
        Some(tls),
    )
}

/// Makes the connection of `TCPSocket~new` and `TLSSocket~new`, from the
/// host, port, connect timeout, local address and local port.
fn init(
    interp: &mut Interp,
    receiver: ObjRef,
    args: [Option<ObjRef>; 5],
    tls: Option<TlsClient>,
) -> Answered {
    let arg = |index: usize| args[index];
    let host = arg(0).unwrap_or(ObjRef::NIL);
    let (texts, single) = host_entries(interp, host)?;
    if tls.is_some() {
        for name in &texts {
            stream::secure::check_name(name)?;
        }
    }
    let port = address::connecting_port(interp, arg(1).unwrap_or(ObjRef::NIL), "port")?;
    let limit = wait::timeout_argument(interp, arg(2), "connectTimeout")?;
    let local = match arg(3) {
        None => None,
        Some(value) if value == ObjRef::NIL => None,
        Some(value) => Some(address::text_argument(interp, value)?).filter(|text| !text.is_empty()),
    };
    let local_port = match arg(4) {
        None => None,
        Some(value) if value == ObjRef::NIL => None,
        Some(value) => {
            Some(address::listening_port(interp, value, "localPort")?).filter(|port| *port != 0)
        }
    };
    let deadline = limit.and_then(|limit| wait::deadline(interp, limit));
    let lookup_deadline = match limit {
        Some(_) => deadline,
        None => wait::deadline(interp, lookup_limit(interp, None)),
    };
    let (port, port_text) = match port {
        Port::Number(number) => (Side::Known(number), number.to_string().into_bytes()),
        Port::Service(name) => (Side::Asking(name.clone(), None), name),
    };
    let entries: Vec<Entry> = texts.iter().map(|text| Entry::new(text)).collect();
    let connecting = Connecting {
        tried: vec![0; entries.len()],
        entries,
        single,
        shown_host: single.then(|| texts[0].clone()),
        hosts: texts,
        port_text,
        port,
        local: local.map(|text| match Address::parse(&text) {
            Some(address) => Side::Known(address),
            None => Side::Asking(text, None),
        }),
        local_port,
        deadline,
        lookup_deadline,
        attempts: Vec::new(),
        given_up: VecDeque::new(),
        retrying: false,
        next_start: None,
        best: None,
        attempted: false,
        tls,
    };
    let delay = lookup::test_delay(interp);
    step(interp, receiver, connecting, delay)
}

/// The hosts argument: one host, or the items of a collection, each a
/// string that is an address or a name (88.917 otherwise, and for an empty
/// collection).
fn host_entries(interp: &mut Interp, host: ObjRef) -> Result<(Vec<Vec<u8>>, bool), Failure> {
    if crate::redirect::is_string(interp, host)
        || !interp.is_instance_of_rexx_class(host, b"COLLECTION")
    {
        let text = address::host_argument(interp, host, "host")?;
        return Ok((vec![text], true));
    }
    let caller = interp.caller();
    let items = interp
        .send_message(host, b"ALLITEMS", None, &[], caller)?
        .unwrap_or(ObjRef::NIL);
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(items);
    let slots: Vec<ObjRef> = interp
        .array_slots(items)
        .map(|slots| slots.iter().flatten().copied().collect())
        .unwrap_or_default();
    let mut texts = Vec::with_capacity(slots.len());
    let mut failure = None;
    for (index, item) in slots.iter().enumerate() {
        let string = crate::redirect::is_string(interp, *item);
        let text = match interp.string_representation(*item) {
            Ok(text) => text,
            Err(error) => {
                failure = Some(error);
                break;
            }
        };
        if !string || text.is_empty() || text.iter().any(|byte| byte.is_ascii_whitespace()) {
            let mut found =
                format!("item {} must be an address or a name; found ", index + 1).into_bytes();
            found.extend_from_slice(&text);
            failure = Some(Raised::syntax(88, 917, vec![b"host".to_vec(), found]).into());
            break;
        }
        texts.push(text);
    }
    interp.roots.activity_mut().pop_frame(frame);
    if let Some(failure) = failure {
        return Err(failure);
    }
    if texts.is_empty() {
        return Err(Raised::syntax(
            88,
            917,
            vec![
                b"host".to_vec(),
                b"must not be an empty collection".to_vec(),
            ],
        )
        .into());
    }
    Ok((texts, false))
}

/// The family of `address`.
fn family(address: Address) -> AddressFamily {
    if address.ip.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    }
}

/// A new non-blocking stream socket of `family`.
pub(crate) fn stream_socket(family: AddressFamily) -> Result<OwnedFd, i32> {
    let socket =
        rustix::net::socket(family, SocketType::STREAM, None).map_err(|e| e.raw_os_error())?;
    rustix::io::ioctl_fionbio(&socket, true).map_err(|e| e.raw_os_error())?;
    #[cfg(unix)]
    rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC).map_err(|e| e.raw_os_error())?;
    rxsock_sys::prepare_socket(socket.as_fd()).map_err(|e| e.raw_os_error())?;
    Ok(socket)
}

/// `EINPROGRESS`, what a connection under way answers, and its Windows
/// spelling.
pub(crate) fn under_way(errno: i32) -> bool {
    #[cfg(unix)]
    {
        errno == rustix::io::Errno::INPROGRESS.raw_os_error() || errno == transport::WOULD_BLOCK
    }
    #[cfg(windows)]
    {
        errno == transport::WOULD_BLOCK
    }
}

impl Connecting {
    fn subject(&self) -> Subject<'_> {
        Subject {
            hosts: &self.hosts,
            port: Some(&self.port_text),
        }
    }

    fn fail(&self, error: &NetError) -> Failure {
        let layer = if self.tls.is_some() {
            Layer::Tls
        } else {
            Layer::Socket
        };
        error::raise(layer, error, self.subject())
    }

    /// Keeps `error` if it got further than the failures before it.
    fn failed(&mut self, error: NetError) {
        if self
            .best
            .as_ref()
            .is_none_or(|best| rank(&error) > rank(best))
        {
            self.best = Some(error);
        }
    }

    /// Whether every name has its answer.
    fn all_known(&self) -> bool {
        self.entries.iter().all(Entry::known)
    }

    /// The local address, once known: `None` where there is none to bind.
    fn local_address(&self) -> Option<Address> {
        match &self.local {
            Some(Side::Known(address)) => Some(*address),
            _ => None,
        }
    }

    /// Whether an address may be tried: it must be of the local address's
    /// family, where there is one.
    fn fits(&self, address: Address) -> bool {
        self.local_address()
            .is_none_or(|local| local.ip.is_ipv4() == address.ip.is_ipv4())
    }

    /// The next address to try, in the order the entries and their
    /// addresses have, marked as tried.
    fn next_candidate(&mut self) -> Option<Address> {
        if self.retrying {
            return self.given_up.pop_front();
        }
        for index in 0..self.entries.len() {
            loop {
                let addresses = order(self.entries[index].addresses(), self.single);
                let Some(address) = addresses.get(self.tried[index]).copied() else {
                    break;
                };
                self.tried[index] += 1;
                if self.fits(address) {
                    return Some(address);
                }
            }
        }
        None
    }

    /// Whether an address is left to try now or later.
    fn candidates_left(&self) -> bool {
        if self.retrying {
            return !self.given_up.is_empty();
        }
        self.entries.iter().enumerate().any(|(index, entry)| {
            let addresses = order(entry.addresses(), self.single);
            addresses[self.tried[index].min(addresses.len())..]
                .iter()
                .any(|address| self.fits(*address))
        })
    }

    /// Starts an attempt on `address`; a failure at once is kept.
    fn start(&mut self, interp: &Interp, address: Address, port: u16) {
        self.attempted = true;
        let now = interp.now();
        // Tried again, each address has an even share of the time left, the
        // last all of it.
        let share_end = match (self.retrying, self.deadline) {
            (true, Some(deadline)) if !self.given_up.is_empty() => {
                let shares = u32::try_from(self.given_up.len() + 1).unwrap_or(u32::MAX);
                Some(now + deadline.saturating_duration_since(now) / shares)
            }
            _ => None,
        };
        match open_attempt(address, port, self.local_address(), self.local_port) {
            Ok(socket) => self.attempts.push(Attempt {
                socket,
                to: address,
                started: now,
                share_end,
            }),
            Err(errno) => self.failed(NetError::os(errno)),
        }
    }

    fn drop_attempts(&mut self) {
        for attempt in self.attempts.drain(..) {
            transport::close(attempt.socket);
        }
    }
}

/// `addresses` in the order they are tried: as given, or, for one host's,
/// alternating between the families from the first one's on.
fn order(addresses: &[Address], single: bool) -> Vec<Address> {
    if !single {
        return addresses.to_vec();
    }
    let Some(first) = addresses.first() else {
        return Vec::new();
    };
    let (mut same, mut other): (VecDeque<Address>, VecDeque<Address>) = addresses
        .iter()
        .partition(|address| address.ip.is_ipv4() == first.ip.is_ipv4());
    let mut ordered = Vec::with_capacity(addresses.len());
    loop {
        match (same.pop_front(), other.pop_front()) {
            (None, None) => return ordered,
            (a, b) => {
                ordered.extend(a);
                ordered.extend(b);
            }
        }
    }
}

/// A socket connecting to `address` and `port`, from `local` and
/// `local_port` where given: under way or connected, or the error.
fn open_attempt(
    address: Address,
    port: u16,
    local: Option<Address>,
    local_port: Option<u16>,
) -> Result<OwnedFd, i32> {
    let socket = stream_socket(family(address))?;
    if local.is_some() || local_port.is_some() {
        #[cfg(unix)]
        if local_port.is_some() {
            rustix::net::sockopt::set_socket_reuseaddr(&socket, true)
                .map_err(|e| e.raw_os_error())?;
        }
        let from = local.map_or_else(
            || match address.ip {
                std::net::IpAddr::V4(_) => {
                    SocketAddr::from(([0, 0, 0, 0], local_port.unwrap_or(0)))
                }
                std::net::IpAddr::V6(_) => SocketAddr::from(([0u16; 8], local_port.unwrap_or(0))),
            },
            |local| local.with_port(local_port.unwrap_or(0)),
        );
        rustix::net::bind(&socket, &from).map_err(|e| e.raw_os_error())?;
    }
    let to = address.with_port(port);
    match rustix::net::connect(&socket, &to) {
        Ok(()) => Ok(socket),
        Err(error) if under_way(error.raw_os_error()) => Ok(socket),
        // macOS refuses at once, with `EINVAL`, a socket bound to the port
        // it connects to, where Linux connects it to itself: either way the
        // attempt is refused (`r[oosockets.tcpsocket.new.self]`).
        Err(rustix::io::Errno::INVAL) if bound_to(&socket, &to) => {
            Err(rustix::io::Errno::CONNREFUSED.raw_os_error())
        }
        Err(error) => Err(error.raw_os_error()),
    }
}

/// Whether `socket` is bound to the port of `to`, on its address or on
/// every address.
fn bound_to(socket: &OwnedFd, to: &SocketAddr) -> bool {
    rustix::net::getsockname(socket)
        .ok()
        .and_then(|local| SocketAddr::try_from(local).ok())
        .is_some_and(|local| {
            local.port() == to.port() && (local.ip() == to.ip() || local.ip().is_unspecified())
        })
}

/// How an attempt under way stands: connected, failed, or not yet.
fn attempt_state(attempt: &Attempt) -> Option<Result<(), i32>> {
    let polls = [(
        transport::raw(&attempt.socket),
        rxsock_sys::CONNECT_WAIT_EVENTS,
    )];
    let ready = rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None)
        .ok()
        .and_then(|(_, revents)| revents.first().copied())
        .is_some_and(|revents| {
            crate::builtin::rxsock::answers(rxsock_sys::CONNECT_WAIT_EVENTS, revents)
        });
    if !ready {
        return None;
    }
    match rustix::net::sockopt::socket_error(&attempt.socket) {
        Ok(Ok(())) => {}
        Ok(Err(error)) | Err(error) => return Some(Err(error.raw_os_error())),
    }
    let local = rustix::net::getsockname(&attempt.socket).ok();
    match rustix::net::getpeername(&attempt.socket) {
        // A connection to its own address and port is no connection: it is
        // refused (`r[oosockets.tcpsocket.new.self]`).
        Ok(Some(peer)) if Some(&peer) == local.as_ref() => {
            Some(Err(rustix::io::Errno::CONNREFUSED.raw_os_error()))
        }
        Ok(Some(_)) => Some(Ok(())),
        Ok(None) | Err(_) => Some(Err(rustix::io::Errno::NOTCONN.raw_os_error())),
    }
}

/// A lookup's ticket, or its outcome at once.
fn ask(question: Question, delay: Duration) -> Result<Ticket, Outcome> {
    match lookup::begin(question, delay) {
        Begun::Answered(outcome) => Err(outcome),
        Begun::UnderWay(ticket) => Ok(ticket),
    }
}

/// What `connecting` holds across a wait.
struct Held {
    connecting: Connecting,
    delay: Duration,
}

/// Goes on making the connection: lookups, attempts, and the wait for
/// them.
fn step(interp: &mut Interp, receiver: ObjRef, mut c: Connecting, delay: Duration) -> Answered {
    let now = interp.now();
    // The port's and the local address's lookups.
    if let Side::Asking(name, ticket) = &mut c.port {
        let outcome = match ticket {
            None => ask(
                Question::Service {
                    name: name.clone(),
                    datagram: false,
                },
                delay,
            )
            .map_or_else(Some, |begun| {
                *ticket = Some(begun);
                None
            }),
            Some(ticket) => ticket.outcome(),
        };
        match outcome {
            Some(Ok(Answer::Port(port))) => c.port = Side::Known(port),
            Some(Ok(_)) => {
                return Err(Loud::scheduler_inconsistency(
                    "a service lookup answered another question",
                )
                .into());
            }
            Some(Err(failure)) => {
                c.drop_attempts();
                return Err(c.fail(&failure));
            }
            // The service's lookup is limited as the hosts' are.
            None if c.lookup_deadline.is_some_and(|deadline| now >= deadline) => {
                c.drop_attempts();
                return Err(c.fail(&NetError::timed_out()));
            }
            None => {}
        }
    }
    if let Some(Side::Asking(name, ticket)) = &mut c.local {
        let outcome = match ticket {
            None => ask(Question::Addresses(name.clone()), delay).map_or_else(Some, |begun| {
                *ticket = Some(begun);
                None
            }),
            Some(ticket) => ticket.outcome(),
        };
        let found = match outcome {
            Some(Ok(Answer::Addresses(found))) => match found.first() {
                Some(first) => Ok(*first),
                None => Err(NetError::lookup(lookup_no_name())),
            },
            Some(Ok(_)) => {
                return Err(
                    Loud::scheduler_inconsistency("a lookup answered another question").into(),
                );
            }
            Some(Err(failure)) => Err(failure),
            None => {
                if c.lookup_deadline.is_some_and(|deadline| now >= deadline) {
                    Err(NetError::timed_out())
                } else {
                    return wait_more(interp, receiver, c, delay);
                }
            }
        };
        match found {
            Ok(address) => c.local = Some(Side::Known(address)),
            Err(mut failure) => {
                let mut what = b"local address ".to_vec();
                what.extend_from_slice(name);
                failure.what = format!("{}: {}", String::from_utf8_lossy(&what), failure.what);
                return Err(c.fail(&failure));
            }
        }
    }
    // The hosts' lookups.
    for entry in &mut c.entries {
        if let Entry::Name {
            name,
            ticket,
            found,
        } = entry
        {
            if found.is_some() {
                continue;
            }
            let outcome = match ticket {
                None => ask(Question::Addresses(name.clone()), delay).map_or_else(Some, |begun| {
                    *ticket = Some(begun);
                    None
                }),
                Some(ticket) => ticket.outcome(),
            };
            match outcome {
                Some(Ok(Answer::Addresses(addresses))) => *found = Some(Ok(addresses)),
                Some(Ok(_)) => {
                    return Err(Loud::scheduler_inconsistency(
                        "a lookup answered another question",
                    )
                    .into());
                }
                Some(Err(failure)) => *found = Some(Err(failure)),
                None => {
                    if c.lookup_deadline.is_some_and(|deadline| now >= deadline) {
                        *found = Some(Err(NetError::timed_out()));
                    }
                }
            }
        }
    }
    let Side::Known(port) = c.port else {
        return wait_more(interp, receiver, c, delay);
    };
    if matches!(c.local, Some(Side::Asking(..))) {
        return wait_more(interp, receiver, c, delay);
    }
    // The attempts under way: a connection made ends it all.
    let mut index = 0;
    while index < c.attempts.len() {
        match attempt_state(&c.attempts[index]) {
            None => index += 1,
            Some(Ok(())) => {
                let attempt = c.attempts.swap_remove(index);
                c.drop_attempts();
                return connected(interp, receiver, c, attempt, port);
            }
            Some(Err(errno)) => {
                let attempt = c.attempts.swap_remove(index);
                transport::close(attempt.socket);
                c.failed(NetError::os(errno));
                // The next address starts at once.
                c.next_start = None;
            }
        }
    }
    // A limit that has run out ends the connection, timed out, once an
    // attempt has had its look: one of 0 takes a connection made at once.
    if c.attempted && c.deadline.is_some_and(|deadline| now >= deadline) {
        c.drop_attempts();
        return Err(c.fail(&NetError::timed_out()));
    }
    // An address tried again whose share of the time is over makes way for
    // the next.
    if c.retrying
        && let Some(attempt) = c.attempts.first()
        && attempt.share_end.is_some_and(|end| now >= end)
    {
        let attempt = c.attempts.remove(0);
        transport::close(attempt.socket);
        c.failed(NetError::timed_out());
        c.next_start = None;
    }
    // With a local port, an attempt that has had its time is given up for
    // the next address, unless it is the last.
    if c.local_port.is_some()
        && !c.retrying
        && let Some(attempt) = c.attempts.first()
        && now >= attempt.started + ATTEMPT_DELAY
        && c.candidates_left()
    {
        let attempt = c.attempts.remove(0);
        c.given_up.push_back(attempt.to);
        transport::close(attempt.socket);
        c.next_start = None;
    }
    // New attempts: at once where none is under way or the last failed,
    // else once the last has had its time; with a local port, one at a time.
    loop {
        let due = c.attempts.is_empty() || c.next_start.is_none_or(|at| now >= at);
        if !due || (c.local_port.is_some() && !c.attempts.is_empty()) {
            break;
        }
        let Some(address) = c.next_candidate() else {
            break;
        };
        c.start(interp, address, port);
        c.next_start = Some(now + ATTEMPT_DELAY);
        if c.attempts.is_empty() {
            // It failed at once: the next one starts now.
            c.next_start = None;
        } else {
            break;
        }
    }
    if c.attempts.is_empty() && !c.candidates_left() && c.all_known() {
        if c.local_port.is_some() && !c.retrying && !c.given_up.is_empty() {
            c.retrying = true;
            return step(interp, receiver, c, delay);
        }
        return Err(final_failure(&c));
    }
    wait_more(interp, receiver, c, delay)
}

/// What no connection raises once nothing is left to try: the attempt that
/// got furthest, or, where no attempt was made, the first entry's lookup
/// failure (`r[oosockets.tcpsocket.new.error]`).
fn final_failure(c: &Connecting) -> Failure {
    if c.attempted
        && let Some(best) = &c.best
    {
        return c.fail(best);
    }
    let lookup_failure = c.entries.iter().find_map(|entry| match entry {
        Entry::Name {
            found: Some(Err(failure)),
            ..
        } => Some(failure.clone()),
        _ => None,
    });
    if let Some(failure) = lookup_failure
        && c.entries.iter().all(|entry| entry.addresses().is_empty())
    {
        return c.fail(&failure);
    }
    if let Some(best) = &c.best {
        return c.fail(best);
    }
    // Addresses, but none of the local address's family.
    c.fail(&NetError::os(eafnosupport()))
}

fn eafnosupport() -> i32 {
    rustix::io::Errno::AFNOSUPPORT.raw_os_error()
}

/// The resolver's "no such name", for a lookup that answered no address.
fn lookup_no_name() -> i32 {
    #[cfg(unix)]
    {
        libc::EAI_NONAME
    }
    #[cfg(windows)]
    {
        windows_sys::Win32::Networking::WinSock::WSAHOST_NOT_FOUND
    }
}

/// Parks until an attempt answers, a lookup is answered, the next attempt
/// is due or the time is up.
fn wait_more(interp: &mut Interp, receiver: ObjRef, c: Connecting, delay: Duration) -> Answered {
    let mark = EndMark::unregistered();
    let mut until = c.deadline;
    let mut soonest = |at: Option<Instant>| {
        if let Some(at) = at {
            until = Some(until.map_or(at, |until| until.min(at)));
        }
    };
    let mut asking = false;
    for entry in &c.entries {
        if let Entry::Name {
            ticket: Some(ticket),
            found: None,
            ..
        } = entry
        {
            ticket.watch(&mark);
            asking = true;
        }
    }
    for side in [
        Some(&c.port).map(|port| match port {
            Side::Asking(_, ticket) => ticket.as_ref(),
            Side::Known(_) => None,
        }),
        c.local.as_ref().map(|local| match local {
            Side::Asking(_, ticket) => ticket.as_ref(),
            Side::Known(_) => None,
        }),
    ]
    .into_iter()
    .flatten()
    .flatten()
    {
        side.watch(&mark);
        asking = true;
    }
    if asking {
        soonest(c.lookup_deadline);
    }
    if !c.attempts.is_empty() && c.candidates_left() {
        if c.local_port.is_some() {
            if c.retrying {
                soonest(c.attempts.first().and_then(|attempt| attempt.share_end));
            } else {
                soonest(
                    c.attempts
                        .first()
                        .map(|attempt| attempt.started + ATTEMPT_DELAY),
                );
            }
        } else {
            soonest(c.next_start);
        }
    }
    let polls: Vec<PollRequest> = c
        .attempts
        .iter()
        .map(|attempt| {
            (
                transport::raw(&attempt.socket),
                rxsock_sys::CONNECT_WAIT_EVENTS,
            )
        })
        .collect();
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline: until,
            mark,
            kept: receiver,
        },
        Box::new(Held {
            connecting: c,
            delay,
        }),
        resume,
    )
}

fn resume(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(held) = held.downcast::<Held>() else {
        return Err(Loud::scheduler_inconsistency("a connection resumed with another wait").into());
    };
    let Held {
        mut connecting,
        delay,
    } = *held;
    if ended.halted {
        connecting.drop_attempts();
        return Ok(None);
    }
    step(interp, receiver, connecting, delay)
}

/// The connection is made: it becomes the receiver's. A `TLSSocket`'s
/// handshake follows, within what is left of the connect timeout, its name
/// the host given (`r[oosockets.tlssocket.name]`).
fn connected(
    interp: &mut Interp,
    receiver: ObjRef,
    c: Connecting,
    attempt: Attempt,
    port: u16,
) -> Answered {
    let address_text = attempt.to.text().into_bytes();
    let host = c.shown_host.clone().unwrap_or(address_text);
    let shown = address::endpoint(&host, port);
    let Some(tls) = c.tls else {
        let connection = Connection::new(
            Transport::Plain(Plain::new(attempt.socket)),
            Kind::Tcp,
            shown,
        );
        stream::attach(interp, receiver, connection)?;
        return Ok(None);
    };
    let Some(name) = stream::secure::server_name(&host) else {
        transport::close(attempt.socket);
        return Err(stream::secure::not_a_name(Subject {
            hosts: &c.hosts,
            port: Some(&c.port_text),
        }));
    };
    let made = Secured::client(attempt.socket, tls.client, name, tls.off_baton);
    let Ok((secured, facts)) = made else {
        return Err(error::raise_tls(b"cannot start TLS".to_vec()));
    };
    let mut connection = Connection::new(Transport::Tls(Box::new(secured)), Kind::Tcp, shown);
    connection.tls = Some(facts);
    connection.layer = Layer::Tls;
    let shared = stream::attach(interp, receiver, connection)?;
    stream::secure::connect(interp, receiver, &shared, c.deadline)
}

// --- Unix domain sockets -----------------------------------------------------

/// The longest path a Unix domain socket's address holds, in bytes.
#[cfg(unix)]
pub(crate) const PATH_MAX: usize = if cfg!(any(target_os = "linux", target_os = "android")) {
    107
} else {
    103
};

/// The failure of a Unix domain socket's call on `path`, in the package's
/// words for it (`r[oosockets.unixsocket.new.errors]`).
#[cfg(unix)]
pub(crate) fn unix_error(errno: i32) -> NetError {
    let mut error = NetError::os(errno);
    let words = match rustix::io::Errno::from_raw_os_error(errno) {
        rustix::io::Errno::NOENT => Some("no such file".to_owned()),
        rustix::io::Errno::NAMETOOLONG => Some(format!(
            "path too long: at most {PATH_MAX} bytes on this system"
        )),
        rustix::io::Errno::EXIST => Some("file exists and is not a socket".to_owned()),
        _ => None,
    };
    if let Some(words) = words {
        error.what = words;
    }
    error
}

/// The address of `path`, or `ENAMETOOLONG`.
#[cfg(unix)]
pub(crate) fn unix_address(path: &[u8]) -> Result<rustix::net::SocketAddrUnix, i32> {
    if path.len() > PATH_MAX {
        return Err(rustix::io::Errno::NAMETOOLONG.raw_os_error());
    }
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path);
    rustix::net::SocketAddrUnix::new(path).map_err(|e| e.raw_os_error())
}

/// The file a Unix domain socket's `path` names: a relative path taken from
/// the current directory as `QUALIFY` takes it (`r[oosockets.unixsocket.server.new]`,
/// `r[bif.qualify.relative]`), or `ENOENT` where it names none.
#[cfg(unix)]
pub(crate) fn unix_file(interp: &Interp, path: &[u8]) -> Result<Vec<u8>, i32> {
    let file = crate::builtin::platform::qualify_name(interp, path);
    if file.is_empty() {
        return Err(rustix::io::Errno::NOENT.raw_os_error());
    }
    Ok(file)
}

/// `UnixSocket~new`'s `init(path [, connectTimeout])`.
#[cfg(unix)]
pub(crate) fn unix_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 2)?;
    let path = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "path")?;
    let limit = wait::timeout_argument(interp, args.get(1).copied().flatten(), "connectTimeout")?;
    let deadline = limit.and_then(|limit| wait::deadline(interp, limit));
    let hosts = [path.clone()];
    let subject = Subject {
        hosts: &hosts,
        port: None,
    };
    let fail = |errno: i32| error::raise(Layer::Socket, &unix_error(errno), subject);
    let socket = (|| {
        let address = unix_address(&unix_file(interp, &path)?)?;
        let socket = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None)
            .map_err(|e| e.raw_os_error())?;
        rustix::io::ioctl_fionbio(&socket, true).map_err(|e| e.raw_os_error())?;
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)
            .map_err(|e| e.raw_os_error())?;
        rxsock_sys::prepare_socket(socket.as_fd()).map_err(|e| e.raw_os_error())?;
        match rustix::net::connect(&socket, &address) {
            Ok(()) => Ok((socket, true)),
            // A server whose queue is full refuses at once. Linux says so
            // with EAGAIN; macOS answers ECONNREFUSED, as for a socket file
            // with no server (`r[oosockets.unixsocket.new.full]`).
            Err(rustix::io::Errno::AGAIN) => Err(-1),
            Err(error) if under_way(error.raw_os_error()) => Ok((socket, false)),
            Err(error) => Err(error.raw_os_error()),
        }
    })();
    match socket {
        Ok((socket, true)) => unix_connected(interp, receiver, path, socket),
        Ok((socket, false)) => unix_wait(
            interp,
            receiver,
            UnixConnecting {
                path,
                socket,
                deadline,
            },
        ),
        Err(-1) => {
            let mut error = NetError::os(rustix::io::Errno::CONNREFUSED.raw_os_error());
            error.what = "connection refused (the server's queue is full)".to_owned();
            Err(error::raise(Layer::Socket, &error, subject))
        }
        Err(errno) => Err(fail(errno)),
    }
}

#[cfg(unix)]
struct UnixConnecting {
    path: Vec<u8>,
    socket: OwnedFd,
    deadline: Option<Instant>,
}

#[cfg(unix)]
fn unix_wait(interp: &mut Interp, receiver: ObjRef, connecting: UnixConnecting) -> Answered {
    let polls = vec![(
        transport::raw(&connecting.socket),
        rxsock_sys::CONNECT_WAIT_EVENTS,
    )];
    let deadline = connecting.deadline;
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark: EndMark::unregistered(),
            kept: receiver,
        },
        Box::new(connecting),
        unix_resume,
    )
}

#[cfg(unix)]
fn unix_resume(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(connecting) = held.downcast::<UnixConnecting>() else {
        return Err(Loud::scheduler_inconsistency("a connection resumed with another wait").into());
    };
    let UnixConnecting {
        path,
        socket,
        deadline,
    } = *connecting;
    if ended.halted {
        transport::close(socket);
        return Ok(None);
    }
    let attempt = Attempt {
        socket,
        to: Address::from(std::net::IpAddr::from([0, 0, 0, 0])),
        started: interp.now(),
        share_end: None,
    };
    let hosts = [path.clone()];
    let subject = Subject {
        hosts: &hosts,
        port: None,
    };
    match unix_state(&attempt) {
        Some(Ok(())) => unix_connected(interp, receiver, path, attempt.socket),
        Some(Err(errno)) => {
            transport::close(attempt.socket);
            Err(error::raise(Layer::Socket, &unix_error(errno), subject))
        }
        None if deadline.is_some_and(|deadline| interp.now() >= deadline) => {
            transport::close(attempt.socket);
            Err(error::raise(Layer::Socket, &NetError::timed_out(), subject))
        }
        None => unix_wait(
            interp,
            receiver,
            UnixConnecting {
                path,
                socket: attempt.socket,
                deadline,
            },
        ),
    }
}

/// How a Unix domain connection under way stands.
#[cfg(unix)]
fn unix_state(attempt: &Attempt) -> Option<Result<(), i32>> {
    let polls = [(
        transport::raw(&attempt.socket),
        rxsock_sys::CONNECT_WAIT_EVENTS,
    )];
    let ready = rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None)
        .ok()
        .and_then(|(_, revents)| revents.first().copied())
        .is_some_and(|revents| {
            crate::builtin::rxsock::answers(rxsock_sys::CONNECT_WAIT_EVENTS, revents)
        });
    if !ready {
        return None;
    }
    match rustix::net::sockopt::socket_error(&attempt.socket) {
        Ok(Ok(())) => Some(Ok(())),
        Ok(Err(error)) | Err(error) => Some(Err(error.raw_os_error())),
    }
}

#[cfg(unix)]
fn unix_connected(
    interp: &mut Interp,
    receiver: ObjRef,
    path: Vec<u8>,
    socket: OwnedFd,
) -> Answered {
    let connection = Connection::new(
        Transport::Plain(Plain::new(socket)),
        Kind::Unix {
            path: path.clone(),
            client: true,
        },
        path,
    );
    stream::attach(interp, receiver, connection)?;
    Ok(None)
}

/// `UnixSocket~new` where the system has no Unix domain sockets: a failure
/// (`r[oosockets.unixsocket.new]`).
#[cfg(not(unix))]
pub(crate) fn unix_init(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 2)?;
    let path = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "path")?;
    let error = NetError {
        what: "Unix domain sockets are not supported on this system".to_owned(),
        name: String::new(),
        number: 0,
        text: String::new(),
        place: error::Place::Socket,
        kind: error::Kind::Other,
    };
    Err(error::raise(
        Layer::Socket,
        &error,
        Subject {
            hosts: &[path],
            port: None,
        },
    ))
}

//! Listening sockets: `TCPServerSocket` and `UnixServerSocket`
//! (`spec/src/oosockets/tcpserversocket.md`, `unixsocket.md`).
//!
//! A server listens on one socket or, made with a name, on one socket per
//! address of it, all on one port. `accept` takes the first connection any
//! of them has, one call at a time in the order they come; it waits as every
//! call does, parking its activity alone, and a close from another activity
//! ends the wait.

use std::cell::RefCell;
use std::net::SocketAddr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::{Body, ExtensionFields, ExtensionState, HeldBytes, NativeState, ObjRef};
use rustix::event::PollFlags;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::AddressFamily;

use super::address::{self, Address};
use super::connect;
use super::error::{self, Layer, NetError, Subject};
use super::lookup::{self, Answer, Question, Unanswered};
use super::network::lookup_limit;
use super::options::{self, OptionSocket};
use super::secured::Secured;
use super::select::{self, Mode, Readiness, Selectable};
use super::stream::{self, Answered, Connection, Gate, Kind, check_count};
use super::transport::{self, Plain, Transport, WOULD_BLOCK};
use super::wait::{self, EndMark};
use crate::builtin::rxsock_sys::{self, PollRequest, SocketId};
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// What a server listens on.
#[derive(Debug)]
pub(crate) enum Listening {
    Tcp,
    /// A Unix domain socket's path as given, the file it names, and the file
    /// the server made there, by its device and inode, which `close` removes
    /// while it is still there.
    #[cfg_attr(
        not(unix),
        expect(dead_code, reason = "Unix domain sockets are Unix's")
    )]
    Unix {
        path: Vec<u8>,
        file: Vec<u8>,
        made: (u64, u64),
    },
}

/// A listening socket's state.
#[derive(Debug)]
pub(crate) struct Server {
    /// One socket per address listened on; none once closed.
    sockets: Vec<OwnedFd>,
    addresses: Vec<Address>,
    port: u16,
    listening: Listening,
    shown: Vec<u8>,
    accept_timeout: (Option<Vec<u8>>, wait::Limit),
    accepts: Gate,
    /// A `TLSServerSocket`'s configuration: its connections speak TLS.
    tls: Option<Arc<rustls::ServerConfig>>,
}

pub(crate) type SharedServer = Rc<RefCell<Server>>;

#[derive(Clone, Debug, HeldBytes)]
struct Held(
    #[held(skip = "shared by the object's copies, and changed as it reads and writes")]
    SharedServer,
);

impl ExtensionFields for Held {
    fn clone_fields(&self) -> Box<dyn ExtensionFields> {
        Box::new(self.clone())
    }
}

impl Server {
    fn closed() -> Server {
        Server {
            sockets: Vec::new(),
            addresses: Vec::new(),
            port: 0,
            listening: Listening::Tcp,
            shown: Vec::new(),
            accept_timeout: (None, None),
            accepts: Gate::default(),
            tls: None,
        }
    }

    /// The code the server's failures raise: 48.4 for a `TLSServerSocket`
    /// (`r[oosockets.tlsserversocket.errors]`).
    fn layer(&self) -> Layer {
        if self.tls.is_some() {
            Layer::Tls
        } else {
            Layer::Socket
        }
    }

    fn subject_port(&self) -> Vec<u8> {
        self.port.to_string().into_bytes()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.sockets.is_empty()
    }

    /// What a failure of the server names: its port, or a Unix server's
    /// path.
    fn subject(&self) -> (Vec<Vec<u8>>, Option<Vec<u8>>) {
        match &self.listening {
            Listening::Unix { path, .. } => (vec![path.clone()], None),
            Listening::Tcp => (Vec::new(), Some(self.subject_port())),
        }
    }

    /// The server as the option engine sees it; it keeps no option state of
    /// its own, so `kept` is a scratch one.
    pub(crate) fn option_socket<'a>(&'a self, kept: &'a mut options::Kept) -> OptionSocket<'a> {
        let (hosts, port) = self.subject();
        let class = match self.listening {
            Listening::Tcp => options::Class::TcpServer,
            Listening::Unix { .. } => options::Class::UnixServer,
        };
        OptionSocket {
            class,
            layer: self.layer(),
            descriptors: self.sockets.iter().collect(),
            hosts,
            port,
            timeouts: [options::millis(self.accept_timeout.1), 0],
            kept,
        }
    }

    /// The failure of a call on a closed server.
    pub(crate) fn closed_failure(&self) -> Failure {
        let error = NetError {
            what: "the server socket is closed".to_owned(),
            number: 0,
            text: String::new(),
            kind: error::Kind::Closed,
            ..NetError::os(transport::EBADF)
        };
        let port = self.subject_port();
        let hosts: Vec<Vec<u8>> = match &self.listening {
            Listening::Unix { path, .. } => vec![path.clone()],
            Listening::Tcp => Vec::new(),
        };
        let subject = Subject {
            hosts: &hosts,
            port: matches!(self.listening, Listening::Tcp).then_some(port.as_slice()),
        };
        error::raise(self.layer(), &error, subject)
    }

    fn close_now(&mut self) {
        for socket in self.sockets.drain(..) {
            transport::close(socket);
        }
        self.accepts.close();
        #[cfg(unix)]
        if let Listening::Unix { file, made, .. } = &self.listening {
            remove_if_ours(file, *made);
        }
    }
}

/// A server that is not closed when its object goes, at the end of the
/// program as well, removes the file it made as `close` would
/// (`r[oosockets.unixsocket.server.end]`).
impl Drop for Server {
    fn drop(&mut self) {
        if !self.sockets.is_empty() {
            #[cfg(unix)]
            if let Listening::Unix { file, made, .. } = &self.listening {
                remove_if_ours(file, *made);
            }
        }
    }
}

/// The native state of `object`, where it is a server's.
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

/// The server `receiver` is, or a closed one.
pub(crate) fn server(interp: &Interp, receiver: ObjRef) -> SharedServer {
    match held(interp, receiver) {
        Some(Held(shared)) => shared,
        None => Rc::new(RefCell::new(Server::closed())),
    }
}

fn attach(interp: &mut Interp, receiver: ObjRef, server: Server) -> Result<(), Failure> {
    let Some(Body::Instance { native, .. }) =
        interp.heap.get_mut(receiver).map(|object| &mut object.body)
    else {
        return Err(Raised::receiver_kind("TCPServerSocket").into());
    };
    if native
        .as_deref()
        .is_some_and(|held| !matches!(held, NativeState::Extension(_)))
    {
        return Err(Raised::receiver_kind("TCPServerSocket").into());
    }
    *native = Some(Box::new(NativeState::Extension(ExtensionState::new(
        Box::new(Held(Rc::new(RefCell::new(server)))),
    ))));
    Ok(())
}

/// The backlog that asks for the system's own largest: every system takes a
/// larger one as its largest.
const SYSTEM_BACKLOG: i32 = i32::MAX;

/// A backlog argument: omitted or 0 for the system's own; a whole number
/// not negative (88.904).
fn backlog_argument(interp: &mut Interp, value: Option<ObjRef>) -> Result<i32, Failure> {
    let Some(value) = value else {
        return Ok(SYSTEM_BACKLOG);
    };
    let text = address::text_argument(interp, value)?;
    match address::whole(&text).and_then(|number| i32::try_from(number).ok()) {
        Some(0) => Ok(SYSTEM_BACKLOG),
        Some(backlog) if backlog > 0 => Ok(backlog),
        _ => Err(Raised::syntax(88, 904, vec![b"backlog".to_vec(), text]).into()),
    }
}

/// A listening socket on `address`, non-blocking: one on `::` takes IPv4
/// clients as well.
fn listen_on(address: SocketAddr, backlog: i32) -> Result<OwnedFd, i32> {
    let family = if address.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    };
    let socket = connect::stream_socket(family)?;
    #[cfg(unix)]
    rustix::net::sockopt::set_socket_reuseaddr(&socket, true).map_err(|e| e.raw_os_error())?;
    if address.is_ipv6() {
        let every = address.ip().is_unspecified();
        rustix::net::sockopt::set_ipv6_v6only(&socket, !every).map_err(|e| e.raw_os_error())?;
    }
    rustix::net::bind(&socket, &address).map_err(|e| e.raw_os_error())?;
    rustix::net::listen(&socket, backlog).map_err(|e| e.raw_os_error())?;
    Ok(socket)
}

/// The port `socket` is on.
pub(crate) fn port_of(socket: &OwnedFd) -> u16 {
    rustix::net::getsockname(socket)
        .ok()
        .and_then(|address| SocketAddr::try_from(address).ok())
        .map_or(0, |address| address.port())
}

/// A failure to listen (or bind) that leaves an address of a name out: one
/// not on this machine, or of a family it does not have.
fn left_out(errno: i32) -> bool {
    errno == rustix::io::Errno::ADDRNOTAVAIL.raw_os_error()
        || errno == rustix::io::Errno::AFNOSUPPORT.raw_os_error()
}

fn shown_tcp(port: u16, tls: bool) -> Vec<u8> {
    let class = if tls {
        "TLSServerSocket"
    } else {
        "TCPServerSocket"
    };
    format!("a {class} on port {port}").into_bytes()
}

/// How often a socket on a name with port 0 tries again for a port free on
/// every address of the name.
const PORT_TRIES: usize = 8;

/// Makes a socket with `make` on every one of `addresses`, on `port` (0: one
/// the system chooses, the same for all): the sockets, the addresses they are
/// on, and the port, or the first failure that is not an address left out.
pub(crate) fn on_every(
    addresses: &[Address],
    port: u16,
    make: impl Fn(SocketAddr) -> Result<OwnedFd, i32>,
) -> Result<(Vec<OwnedFd>, Vec<Address>, u16), i32> {
    let mut last = rustix::io::Errno::ADDRNOTAVAIL.raw_os_error();
    for _ in 0..PORT_TRIES {
        let mut sockets = Vec::new();
        let mut used = Vec::new();
        let mut chosen = port;
        let mut retry = false;
        for address in addresses {
            match make(address.with_port(chosen)) {
                Ok(socket) => {
                    if chosen == 0 {
                        chosen = port_of(&socket);
                    }
                    sockets.push(socket);
                    used.push(*address);
                }
                Err(errno) if left_out(errno) && addresses.len() > 1 => last = errno,
                Err(errno) => {
                    // A port the system chose for the first address may be
                    // taken on another: choose again.
                    retry = port == 0
                        && !sockets.is_empty()
                        && errno == rustix::io::Errno::ADDRINUSE.raw_os_error();
                    for socket in sockets.drain(..) {
                        transport::close(socket);
                    }
                    if !retry {
                        return Err(errno);
                    }
                    break;
                }
            }
        }
        if retry {
            continue;
        }
        if sockets.is_empty() {
            return Err(last);
        }
        return Ok((sockets, used, chosen));
    }
    Err(rustix::io::Errno::ADDRINUSE.raw_os_error())
}

/// What a server's `init` holds while a name is looked up.
#[derive(Debug)]
struct Making {
    name: Vec<u8>,
    port: u16,
    backlog: i32,
    tls: Option<Arc<rustls::ServerConfig>>,
}

/// `TCPServerSocket~new`'s `init(port [, address] [, backlog])`
/// (`r[oosockets.tcpserversocket.new]`).
pub(crate) fn tcp_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 3)?;
    let arg = |index: usize| args.get(index).copied().flatten();
    let port = address::listening_port(interp, arg(0).unwrap_or(ObjRef::NIL), "port")?;
    let host = match arg(1) {
        None => Vec::new(),
        Some(value) => address::text_argument(interp, value)?,
    };
    let backlog = backlog_argument(interp, arg(2))?;
    listen(interp, receiver, port, host, backlog, None)
}

/// `TLSServerSocket~new`'s `init(port, options [, address] [, backlog])`
/// (`r[oosockets.tlsserversocket.new]`): the options are checked before
/// anything listens.
pub(crate) fn tls_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 2, 4)?;
    let arg = |index: usize| args.get(index).copied().flatten();
    let port = address::listening_port(interp, arg(0).unwrap_or(ObjRef::NIL), "port")?;
    let config = super::stream::secure::server_config(interp, arg(1), "TLSServerSocket~new")?;
    let host = match arg(2) {
        None => Vec::new(),
        Some(value) => address::text_argument(interp, value)?,
    };
    let backlog = backlog_argument(interp, arg(3))?;
    listen(interp, receiver, port, host, backlog, Some(config))
}

/// Listens on `port` of `host` (every address where empty).
fn listen(
    interp: &mut Interp,
    receiver: ObjRef,
    port: u16,
    host: Vec<u8>,
    backlog: i32,
    tls: Option<Arc<rustls::ServerConfig>>,
) -> Answered {
    let layer = if tls.is_some() {
        Layer::Tls
    } else {
        Layer::Socket
    };
    if host.is_empty() {
        // Every address: IPv6 and IPv4 on one socket, or IPv4 alone.
        let every = Address::from(std::net::IpAddr::from([0u16; 8]));
        let any4 = Address::from(std::net::IpAddr::from([0u8; 4]));
        let listened = match listen_on(every.with_port(port), backlog) {
            Ok(socket) => Ok((socket, every)),
            Err(errno) if errno == rustix::io::Errno::AFNOSUPPORT.raw_os_error() => {
                listen_on(any4.with_port(port), backlog).map(|socket| (socket, any4))
            }
            Err(errno) => Err(errno),
        };
        return match listened {
            Ok((socket, address)) => {
                let chosen = port_of(&socket);
                made_tcp(interp, receiver, vec![socket], vec![address], chosen, tls)
            }
            Err(errno) => {
                let port_text = port.to_string().into_bytes();
                let subject = Subject {
                    hosts: &[],
                    port: Some(&port_text),
                };
                Err(error::raise(layer, &NetError::os(errno), subject))
            }
        };
    }
    if let Some(address) = Address::parse(&host) {
        return listen_named(interp, receiver, &host, &[address], port, backlog, tls);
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
            backlog,
            tls,
        }),
        |interp, answer, receiver, held| {
            let Ok(making) = held.downcast::<Making>() else {
                return Err(
                    Loud::scheduler_inconsistency("a server resumed with another wait").into(),
                );
            };
            let layer = if making.tls.is_some() {
                Layer::Tls
            } else {
                Layer::Socket
            };
            let port_text = making.port.to_string().into_bytes();
            let hosts = [making.name.clone()];
            let subject = Subject {
                hosts: &hosts,
                port: Some(&port_text),
            };
            match answer {
                Ok(Answer::Addresses(found)) => listen_named(
                    interp,
                    receiver,
                    &making.name,
                    &found,
                    making.port,
                    making.backlog,
                    making.tls.clone(),
                ),
                Ok(_) => {
                    Err(Loud::scheduler_inconsistency("a lookup answered another question").into())
                }
                Err(Unanswered::Failed(failure)) => Err(error::raise(layer, &failure, subject)),
                Err(Unanswered::TimedOut) => {
                    Err(error::raise(layer, &NetError::timed_out(), subject))
                }
                Err(Unanswered::Halted) => Ok(None),
            }
        },
    )
}

/// Listens on the addresses of `host` (an address, or a name's).
fn listen_named(
    interp: &mut Interp,
    receiver: ObjRef,
    host: &[u8],
    addresses: &[Address],
    port: u16,
    backlog: i32,
    tls: Option<Arc<rustls::ServerConfig>>,
) -> Answered {
    let layer = if tls.is_some() {
        Layer::Tls
    } else {
        Layer::Socket
    };
    match on_every(addresses, port, |address| listen_on(address, backlog)) {
        Ok((sockets, used, chosen)) => made_tcp(interp, receiver, sockets, used, chosen, tls),
        Err(errno) => {
            let port_text = port.to_string().into_bytes();
            let hosts = [host.to_vec()];
            let subject = Subject {
                hosts: &hosts,
                port: Some(&port_text),
            };
            Err(error::raise(layer, &NetError::os(errno), subject))
        }
    }
}

fn made_tcp(
    interp: &mut Interp,
    receiver: ObjRef,
    sockets: Vec<OwnedFd>,
    addresses: Vec<Address>,
    port: u16,
    tls: Option<Arc<rustls::ServerConfig>>,
) -> Answered {
    let server = Server {
        sockets,
        addresses,
        port,
        listening: Listening::Tcp,
        shown: shown_tcp(port, tls.is_some()),
        accept_timeout: (None, None),
        accepts: Gate::default(),
        tls,
    };
    attach(interp, receiver, server)?;
    Ok(None)
}

// --- accept ---------------------------------------------------------------------

/// What `accept` holds across its waits.
struct Accepting {
    deadline: Option<Instant>,
    queued: Option<Arc<EndMark>>,
}

/// `accept` (`r[oosockets.tcpserversocket.accept]`).
pub(crate) fn accept(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let shared = server(interp, receiver);
    if shared.borrow().sockets.is_empty() {
        return Err(shared.borrow().closed_failure());
    }
    // The class of the socket made is found now, while the method's package
    // is the running one, and kept with the server across the waits.
    let name: &[u8] = match (&shared.borrow().listening, shared.borrow().tls.is_some()) {
        (Listening::Tcp, true) => b"TLSSOCKET",
        (Listening::Tcp, false) => b"TCPSOCKET",
        (Listening::Unix { .. }, _) => b"UNIXSOCKET",
    };
    let Some(class) = interp.find_class(name, true) else {
        return Err(Loud::scheduler_inconsistency("oosockets.cls has no socket class").into());
    };
    let kept = interp.new_array(&[Some(receiver), Some(class)]);
    interp.roots.activity_mut().push_temp(kept);
    let limit = shared.borrow().accept_timeout.1;
    let deadline = wait::deadline(interp, limit);
    let queued = shared.borrow_mut().accepts.enter();
    let accepting = Accepting { deadline, queued };
    accept_step(interp, kept, &shared, accepting)
}

/// The server and the class of the socket an `accept` makes, kept across
/// its waits.
fn kept_parts(interp: &Interp, kept: ObjRef) -> Result<(ObjRef, ObjRef), Failure> {
    match interp.array_slots(kept) {
        Some([Some(receiver), Some(class)]) => Ok((*receiver, *class)),
        _ => Err(Loud::scheduler_inconsistency("an accept resumed without its server").into()),
    }
}

fn accept_step(
    interp: &mut Interp,
    kept: ObjRef,
    shared: &SharedServer,
    accepting: Accepting,
) -> Answered {
    if let Some(mark) = &accepting.queued {
        let mark = Arc::clone(mark);
        if accepting
            .deadline
            .is_some_and(|deadline| interp.now() >= deadline)
        {
            shared.borrow_mut().accepts.forget(&mark);
            return Ok(Some(ObjRef::NIL));
        }
        let deadline = accepting.deadline;
        return wait::park(
            interp,
            wait::Wait {
                polls: Vec::new(),
                deadline,
                mark,
                kept,
            },
            Box::new(accepting),
            accept_resume,
        );
    }
    {
        let taken = {
            let state = shared.borrow();
            if state.sockets.is_empty() {
                return Err(state.closed_failure());
            }
            let mut taken = None;
            for socket in &state.sockets {
                match rustix::net::accept(socket) {
                    Ok(accepted) => {
                        taken = Some(Ok(accepted));
                        break;
                    }
                    Err(error) if error.raw_os_error() == WOULD_BLOCK => {}
                    // A connection that went before it was taken.
                    Err(rustix::io::Errno::CONNABORTED) => {}
                    Err(error) => {
                        taken = Some(Err(error.raw_os_error()));
                        break;
                    }
                }
            }
            taken
        };
        match taken {
            Some(Ok(accepted)) => {
                shared.borrow_mut().accepts.leave();
                let (_, class) = kept_parts(interp, kept)?;
                return accepted_socket(interp, shared, class, accepted);
            }
            Some(Err(errno)) => {
                shared.borrow_mut().accepts.leave();
                let state = shared.borrow();
                let port = state.subject_port();
                let subject = Subject {
                    hosts: &[],
                    port: Some(&port),
                };
                return Err(error::raise(Layer::Socket, &NetError::os(errno), subject));
            }
            None => {}
        }
        if accepting
            .deadline
            .is_some_and(|deadline| interp.now() >= deadline)
        {
            shared.borrow_mut().accepts.leave();
            return Ok(Some(ObjRef::NIL));
        }
        let polls: Vec<PollRequest> = shared
            .borrow()
            .sockets
            .iter()
            .map(|socket| (transport::raw(socket), PollFlags::IN))
            .collect();
        let mark = crate::builtin::rxsock::mark_parked(&polls);
        let deadline = accepting.deadline;
        wait::park(
            interp,
            wait::Wait {
                polls,
                deadline,
                mark,
                kept,
            },
            Box::new(accepting),
            accept_resume,
        )
    }
}

fn accept_resume(interp: &mut Interp, kept: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let (receiver, _) = kept_parts(interp, kept)?;
    let Ok(accepting) = held.downcast::<Accepting>() else {
        return Err(Loud::scheduler_inconsistency("an accept resumed with another wait").into());
    };
    let mut accepting = *accepting;
    let shared = server(interp, receiver);
    let closed = shared.borrow().sockets.is_empty();
    if let Some(mark) = accepting.queued.take() {
        let handed = mark.ended();
        // A halt ends the wait at the call, a close that came with it as well
        // (`r[oosockets.index.timeouts.halt]`).
        if ended.halted {
            if !closed {
                let mut server = shared.borrow_mut();
                if handed {
                    server.accepts.leave();
                } else {
                    server.accepts.forget(&mark);
                }
            }
            return Ok(Some(ObjRef::NIL));
        }
        if closed {
            return Err(shared.borrow().closed_failure());
        }
        if !handed {
            // The time ran out before the call's turn came.
            shared.borrow_mut().accepts.forget(&mark);
            return Ok(Some(ObjRef::NIL));
        }
        return accept_step(interp, kept, &shared, accepting);
    }
    if ended.halted {
        if !closed {
            shared.borrow_mut().accepts.leave();
        }
        return Ok(Some(ObjRef::NIL));
    }
    if closed {
        return Err(shared.borrow().closed_failure());
    }
    accept_step(interp, kept, &shared, accepting)
}

/// The `TCPSocket` (or `UnixSocket`) of an accepted connection.
fn accepted_socket(
    interp: &mut Interp,
    shared: &SharedServer,
    class: ObjRef,
    socket: OwnedFd,
) -> Answered {
    let prepared = rustix::io::ioctl_fionbio(&socket, true)
        .and_then(|()| rxsock_sys::prepare_socket(socket.as_fd()));
    #[cfg(unix)]
    let prepared =
        prepared.and_then(|()| rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC));
    if let Err(error) = prepared {
        transport::close(socket);
        let port = shared.borrow().subject_port();
        let subject = Subject {
            hosts: &[],
            port: Some(&port),
        };
        return Err(error::raise(
            shared.borrow().layer(),
            &NetError::os(error.raw_os_error()),
            subject,
        ));
    }
    let (kind, shown): (Kind, Vec<u8>) = match &shared.borrow().listening {
        Listening::Tcp => {
            let peer = rustix::net::getpeername(&socket)
                .ok()
                .flatten()
                .and_then(|address| SocketAddr::try_from(address).ok());
            let shown = match peer {
                Some(peer) => {
                    address::endpoint(Address::of_socket(&peer).text().as_bytes(), peer.port())
                }
                None => Vec::new(),
            };
            (Kind::Tcp, shown)
        }
        Listening::Unix { path, .. } => (
            Kind::Unix {
                path: path.clone(),
                client: false,
            },
            path.clone(),
        ),
    };
    let object = crate::dispatch::new_bare_instance(interp, class)?;
    let tls = shared.borrow().tls.clone();
    let connection = match tls {
        // The handshake is made by the socket's first read, write or
        // question about it (`r[oosockets.tlsserversocket.accept]`).
        Some(config) => match Secured::server(socket, config, Vec::new()) {
            Ok((secured, facts)) => {
                let mut connection =
                    Connection::new(Transport::Tls(Box::new(secured)), kind, shown);
                connection.tls = Some(facts);
                connection.layer = Layer::Tls;
                connection
            }
            Err(_) => return Err(error::raise_tls(b"cannot start TLS".to_vec())),
        },
        None => Connection::new(Transport::Plain(Plain::new(socket)), kind, shown),
    };
    stream::attach(interp, object, connection)?;
    Ok(Some(object))
}

// --- The other methods ------------------------------------------------------------

/// `acceptTimeout`.
pub(crate) fn accept_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = server(interp, receiver).borrow().accept_timeout.0.clone();
    Ok(Some(match text {
        Some(text) => interp.text_built(text),
        None => ObjRef::NIL,
    }))
}

/// `acceptTimeout=`.
pub(crate) fn set_accept_timeout(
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
        let limit = wait::seconds(interp, value, "acceptTimeout")?;
        (Some(address::text_argument(interp, value)?), limit)
    };
    server(interp, receiver).borrow_mut().accept_timeout = setting;
    Ok(None)
}

/// `close` (`r[oosockets.tcpserversocket.close]`).
pub(crate) fn close(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    server(interp, receiver).borrow_mut().close_now();
    Ok(Some(interp.text(b"READY:")))
}

/// The addresses listened on, as shown; a Unix server's path.
fn shown_addresses(server: &Server) -> Vec<Vec<u8>> {
    if server.sockets.is_empty() {
        return Vec::new();
    }
    match &server.listening {
        Listening::Unix { path, .. } => vec![path.clone()],
        Listening::Tcp => server
            .addresses
            .iter()
            .map(|address| address.text().into_bytes())
            .collect(),
    }
}

/// `localAddress` (`r[oosockets.tcpserversocket.localaddress]`).
pub(crate) fn local_address(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let first = shown_addresses(&server(interp, receiver).borrow())
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(Some(interp.text_built(first)))
}

/// `localAddresses`: a new `Array` at every call, empty once closed.
pub(crate) fn local_addresses(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let all = shown_addresses(&server(interp, receiver).borrow());
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(all.len());
    for text in all {
        let item = interp.text_built(text);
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
    server(interp, receiver)
        .borrow()
        .sockets
        .iter()
        .map(transport::raw)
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

/// `localPort`: 0 once closed, and for a Unix server.
pub(crate) fn local_port(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let state = server(interp, receiver);
    let state = state.borrow();
    let port = if state.sockets.is_empty() || !matches!(state.listening, Listening::Tcp) {
        0
    } else {
        state.port
    };
    drop(state);
    Ok(Some(interp.text(port.to_string().as_bytes())))
}

/// `string`.
pub(crate) fn string(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let shown = server(interp, receiver).borrow().shown.clone();
    Ok(Some(interp.text_built(shown)))
}

/// `readable([timeout])`: whether a client waits for `accept`, `select` of
/// this server alone (`r[oosockets.tcpserversocket.readable]`).
pub(crate) fn readable(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    select::readable(
        interp,
        receiver,
        args.first().copied().flatten(),
        Mode::Read,
    )
}

/// A server as `select` and `readable` see it.
struct Member(SharedServer);

/// The server `object` is, for `select`.
pub(crate) fn selectable(interp: &Interp, object: ObjRef) -> Option<Box<dyn Selectable>> {
    let Held(shared) = held(interp, object)?;
    let member: Box<dyn Selectable> = Box::new(Member(shared));
    Some(member)
}

impl Selectable for Member {
    /// Ready when a client waits for `accept`, or once closed; an accept
    /// under way holds the server (`r[oosockets.network.select.others]`). A
    /// server takes no data: it is never ready to write until closed.
    fn readiness(&self, mode: Mode) -> Readiness {
        let state = self.0.borrow();
        if state.is_closed() {
            return Readiness::Ready;
        }
        if state.accepts.busy() || mode == Mode::Write {
            return Readiness::Later;
        }
        Readiness::Waits {
            polls: state
                .sockets
                .iter()
                .map(|socket| (transport::raw(socket), PollFlags::IN))
                .collect(),
            decides: true,
        }
    }
}

// --- Unix domain sockets -----------------------------------------------------------

/// The device and inode of the file at `path`, where there is one.
#[cfg(unix)]
fn file_id(path: &[u8]) -> Option<((u64, u64), bool)> {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
    let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path);
    let metadata = std::fs::symlink_metadata(path).ok()?;
    Some((
        (metadata.dev(), metadata.ino()),
        metadata.file_type().is_socket(),
    ))
}

/// Removes the file at `path` where it is still the one `made`.
#[cfg(unix)]
fn remove_if_ours(path: &[u8], made: (u64, u64)) {
    if file_id(path).is_some_and(|(id, _)| id == made) {
        let path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(path);
        let _ = std::fs::remove_file(path);
    }
}

/// `UnixServerSocket~new`'s `init(path [, replace] [, backlog])`
/// (`r[oosockets.unixsocket.server.new]`).
#[cfg(unix)]
pub(crate) fn unix_init(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 3)?;
    let path = address::host_argument(interp, args[0].unwrap_or(ObjRef::NIL), "path")?;
    let replace = match args.get(1).copied().flatten() {
        None => false,
        Some(value) => {
            let text = address::text_argument(interp, value)?;
            match text.as_slice() {
                b"1" => true,
                b"0" => false,
                _ => return Err(Raised::syntax(88, 927, vec![b"replace".to_vec(), text]).into()),
            }
        }
    };
    let backlog = backlog_argument(interp, args.get(2).copied().flatten())?;
    let hosts = [path.clone()];
    let subject = Subject {
        hosts: &hosts,
        port: None,
    };
    let fail = |errno: i32| error::raise(Layer::Socket, &connect::unix_error(errno), subject);
    let file = connect::unix_file(interp, &path).map_err(fail)?;
    let address = connect::unix_address(&file).map_err(fail)?;
    match file_id(&file) {
        Some((_, false)) => return Err(fail(rustix::io::Errno::EXIST.raw_os_error())),
        Some((_, true)) if !replace => {
            return Err(fail(rustix::io::Errno::ADDRINUSE.raw_os_error()));
        }
        Some((_, true)) => {
            let os_path = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(&file);
            let _ = std::fs::remove_file(os_path);
        }
        None => {}
    }
    let made = (|| {
        let socket =
            rustix::net::socket(AddressFamily::UNIX, rustix::net::SocketType::STREAM, None)
                .map_err(|e| e.raw_os_error())?;
        rustix::io::ioctl_fionbio(&socket, true).map_err(|e| e.raw_os_error())?;
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)
            .map_err(|e| e.raw_os_error())?;
        rustix::net::bind(&socket, &address).map_err(|e| e.raw_os_error())?;
        rustix::net::listen(&socket, backlog).map_err(|e| e.raw_os_error())?;
        Ok(socket)
    })();
    let socket = made.map_err(fail)?;
    let made = file_id(&file).map_or((0, 0), |(id, _)| id);
    let mut shown = b"a UnixServerSocket on ".to_vec();
    shown.extend_from_slice(&path);
    let server = Server {
        sockets: vec![socket],
        addresses: Vec::new(),
        port: 0,
        listening: Listening::Unix { path, file, made },
        shown,
        accept_timeout: (None, None),
        accepts: Gate::default(),
        tls: None,
    };
    attach(interp, receiver, server)?;
    Ok(None)
}

/// `path`: the path a Unix server listens on, as given.
pub(crate) fn path(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let path = match &server(interp, receiver).borrow().listening {
        Listening::Unix { path, .. } => path.clone(),
        Listening::Tcp => Vec::new(),
    };
    Ok(Some(interp.text_built(path)))
}

/// `UnixServerSocket~new` where the system has no Unix domain sockets
/// (`r[oosockets.unixsocket.server.new]`).
#[cfg(not(unix))]
pub(crate) fn unix_init(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    connect::unix_init(interp, receiver, scope, args)
}

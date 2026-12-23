//! The asking of the name servers for one `Network~lookup`
//! (`r[oosockets.dns.lookup.asking]`): each server in turn, in rounds, the
//! question over UDP with EDNS, again without EDNS where the server did not
//! understand it, and over TCP where the answer did not fit. Nothing here
//! waits: [`Asking::step`] does what can be done now and says what to wait
//! for, and the caller parks on it.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{AddressFamily, RecvFlags};

use super::super::error::{Kind, NetError, Place};
use super::super::{connect, transport, udp};
use super::wire::{self, Labels, Record, Reply};
use crate::builtin::rxsock_sys::{self, PollFlags, PollRequest};

/// The error of a connection that the server ended before its answer was
/// whole.
const CONNECTION_RESET: i32 = rustix::io::Errno::CONNRESET.raw_os_error();

/// The most an answer over UDP can be.
const LARGEST_DATAGRAM: usize = 65_535;

/// Why a lookup has no records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// About the name asked for: what a server answered, a timeout.
    Named(NetError),
    /// What the socket to a server met, about that server.
    At(NetError, SocketAddr),
}

/// What [`Asking::step`] comes to.
#[derive(Debug)]
pub(crate) enum Step {
    /// Wait for these, until then at the latest where there is a then, and
    /// step again.
    Wait {
        polls: Vec<PollRequest>,
        until: Option<Instant>,
    },
    Answered(Vec<Record>),
    Failed(Failed),
}

/// How an exchange with a server goes.
enum Way {
    Udp(OwnedFd),
    Tcp(OwnedFd, Stage),
}

/// Where a question over TCP is.
enum Stage {
    /// The question with its length before it, once connected.
    Connecting(Vec<u8>),
    /// The question with its length before it, and how much of it is sent.
    Sending(Vec<u8>, usize),
    /// What of the answer, its length before it, has come.
    Receiving(Vec<u8>),
}

/// One question to one server.
struct Exchange {
    server: usize,
    id: u16,
    edns: bool,
    /// When the server has been waited for long enough; `None` where that
    /// time is past what a clock holds, so that only the lookup's limit ends
    /// the wait.
    until: Option<Instant>,
    way: Way,
}

/// What an exchange comes to now.
enum Progress {
    Pending(Vec<PollRequest>),
    Message(Vec<u8>),
    /// Its socket failed with this error.
    Broken(i32),
    /// A TCP connection that the server ended before the whole answer.
    Cut,
}

/// One lookup under way: the question, the servers and settings, and where
/// the asking is.
pub(crate) struct Asking {
    labels: Labels,
    kind: u16,
    /// The question with EDNS and without, each with id 0.
    questions: [Vec<u8>; 2],
    servers: Vec<SocketAddr>,
    wait: Duration,
    attempts: u32,
    deadline: Option<Instant>,
    /// How many server turns have begun, rounds included.
    turns: usize,
    /// The servers that did not understand a question with EDNS.
    plain: Vec<bool>,
    last: Option<Failed>,
    exchange: Option<Exchange>,
}

/// A fresh question id.
fn fresh_id() -> u16 {
    use std::hash::BuildHasher as _;
    let random = std::hash::RandomState::new().hash_one(std::process::id());
    u16::try_from(random & 0xffff).unwrap_or(0)
}

/// What an answer code says, in the package's words, with its name
/// (`r[oosockets.dns.lookup.errors]`; the names of 6 to 11 are
/// `r[oosockets.dns.deviation.230]`).
pub(crate) fn code_error(code: u8) -> NetError {
    let named = |name: &str| name.to_owned();
    let (what, name) = match code {
        1 => (
            "the name server could not read the question".to_owned(),
            named("FORMERR"),
        ),
        2 => ("the name server failed".to_owned(), named("SERVFAIL")),
        3 => ("name not found".to_owned(), named("NXDOMAIN")),
        4 => (
            "the name server does not take such questions".to_owned(),
            named("NOTIMP"),
        ),
        5 => (
            "the name server refused the question".to_owned(),
            named("REFUSED"),
        ),
        _ => {
            let name = match code {
                6 => named("YXDOMAIN"),
                7 => named("YXRRSET"),
                8 => named("NXRRSET"),
                9 => named("NOTAUTH"),
                10 => named("NOTZONE"),
                11 => named("DSOTYPENI"),
                _ => format!("RCODE {code}"),
            };
            (format!("the name server answered with error {name}"), name)
        }
    };
    NetError {
        what,
        name,
        number: i64::from(code),
        text: String::new(),
        place: Place::Dns,
        kind: Kind::Name,
    }
}

/// An answer that cannot be read (`r[oosockets.dns.lookup.errors]`).
pub(crate) fn unreadable() -> NetError {
    NetError {
        what: "the name server's answer could not be read".to_owned(),
        name: "BADANSWER".to_owned(),
        number: 0,
        text: String::new(),
        place: Place::Dns,
        kind: Kind::Name,
    }
}

impl Asking {
    /// A lookup of `labels` of type `kind`, whose questions with id 0 are
    /// `questions` (with EDNS, without), of `servers`, each waited for
    /// `wait`, in `attempts` rounds, all of it until `deadline`.
    pub(crate) fn new(
        labels: Labels,
        kind: u16,
        questions: [Vec<u8>; 2],
        servers: Vec<SocketAddr>,
        wait: Duration,
        attempts: u32,
        deadline: Option<Instant>,
    ) -> Asking {
        let plain = vec![false; servers.len()];
        Asking {
            labels,
            kind,
            questions,
            servers,
            wait,
            attempts,
            deadline,
            turns: 0,
            plain,
            last: None,
            exchange: None,
        }
    }

    /// Does what can be done at `now` without waiting: the records, why
    /// there are none, or what to wait for before stepping again.
    pub(crate) fn step(&mut self, now: Instant) -> Step {
        loop {
            // A timeout is the package's own, its place SOCKET
            // (`r[oosockets.dns.deviation.231]`).
            if self.deadline.is_some_and(|deadline| now >= deadline) {
                self.exchange = None;
                return Step::Failed(Failed::Named(NetError::timed_out()));
            }
            let Some(mut exchange) = self.exchange.take() else {
                let Some(server) = self.next_server() else {
                    return Step::Failed(
                        self.last
                            .take()
                            .unwrap_or_else(|| Failed::Named(NetError::timed_out())),
                    );
                };
                let edns = !self.plain[server];
                match self.open_udp(server, edns, now) {
                    Ok(exchange) => self.exchange = Some(exchange),
                    Err(errno) => self.socket_failed(server, errno),
                }
                continue;
            };
            let server = exchange.server;
            match progress(&mut exchange) {
                Progress::Pending(polls) => {
                    if exchange.until.is_some_and(|until| now >= until) {
                        self.last = Some(Failed::Named(NetError::timed_out()));
                        continue;
                    }
                    let until = match (self.deadline, exchange.until) {
                        (Some(deadline), Some(until)) => Some(deadline.min(until)),
                        (deadline, until) => deadline.or(until),
                    };
                    self.exchange = Some(exchange);
                    return Step::Wait { polls, until };
                }
                Progress::Broken(errno) => self.socket_failed(server, errno),
                // No answer was read: the server ended the connection, which
                // is what its socket met (`r[oosockets.dns.lookup.errors]`).
                Progress::Cut => self.socket_failed(server, CONNECTION_RESET),
                Progress::Message(message) => {
                    let over_udp = matches!(exchange.way, Way::Udp(_));
                    match wire::read_reply(&message, exchange.id, &self.labels, self.kind, over_udp)
                    {
                        Reply::NotOurs if over_udp => self.exchange = Some(exchange),
                        // A TCP connection carries this question alone: what
                        // comes back on it that is not its answer is a bad one,
                        // and nothing else will come.
                        Reply::NotOurs => self.last = Some(Failed::Named(unreadable())),
                        Reply::Unreadable => self.last = Some(Failed::Named(unreadable())),
                        Reply::Truncated => match self.open_tcp(server, exchange.edns, now) {
                            Ok(tcp) => self.exchange = Some(tcp),
                            Err(errno) => self.socket_failed(server, errno),
                        },
                        Reply::Code(1) if exchange.edns && over_udp => {
                            self.plain[server] = true;
                            match self.open_udp(server, false, now) {
                                Ok(udp) => self.exchange = Some(udp),
                                Err(errno) => self.socket_failed(server, errno),
                            }
                        }
                        Reply::Code(3) => return Step::Failed(Failed::Named(code_error(3))),
                        Reply::Code(code) => self.last = Some(Failed::Named(code_error(code))),
                        Reply::Records(records) => return Step::Answered(records),
                    }
                }
            }
        }
    }

    /// The server of the next turn, servers in order in each round; `None`
    /// once every round is made.
    fn next_server(&mut self) -> Option<usize> {
        let rounds = usize::try_from(self.attempts).unwrap_or(usize::MAX);
        if self.servers.is_empty() || self.turns >= self.servers.len().saturating_mul(rounds) {
            return None;
        }
        let server = self.turns % self.servers.len();
        self.turns += 1;
        Some(server)
    }

    fn socket_failed(&mut self, server: usize, errno: i32) {
        self.last = Some(Failed::At(NetError::os(errno), self.servers[server]));
    }

    /// The question, with a fresh id, with EDNS or without.
    fn question(&self, edns: bool) -> (u16, Vec<u8>) {
        let id = fresh_id();
        let mut question = self.questions[usize::from(!edns)].clone();
        if let Some(head) = question.get_mut(..2) {
            head.copy_from_slice(&id.to_be_bytes());
        }
        (id, question)
    }

    /// Sends the question to `server` over UDP.
    fn open_udp(&self, server: usize, edns: bool, now: Instant) -> Result<Exchange, i32> {
        let address = self.servers[server];
        let socket = udp::datagram_socket(family(&address))?;
        rustix::net::connect(&socket, &address).map_err(|e| e.raw_os_error())?;
        let (id, question) = self.question(edns);
        rustix::net::send(&socket, &question, rustix::net::SendFlags::empty())
            .map_err(|e| e.raw_os_error())?;
        Ok(Exchange {
            server,
            id,
            edns,
            until: now.checked_add(self.wait),
            way: Way::Udp(socket),
        })
    }

    /// Begins a connection to `server` for the question over TCP.
    fn open_tcp(&self, server: usize, edns: bool, now: Instant) -> Result<Exchange, i32> {
        let address = self.servers[server];
        let socket = connect::stream_socket(family(&address))?;
        match rustix::net::connect(&socket, &address) {
            Ok(()) => {}
            Err(error) if connect::under_way(error.raw_os_error()) => {}
            Err(error) => return Err(error.raw_os_error()),
        }
        let (id, question) = self.question(edns);
        let mut framed = u16::try_from(question.len())
            .unwrap_or(u16::MAX)
            .to_be_bytes()
            .to_vec();
        framed.extend_from_slice(&question);
        Ok(Exchange {
            server,
            id,
            edns,
            until: now.checked_add(self.wait),
            way: Way::Tcp(socket, Stage::Connecting(framed)),
        })
    }
}

fn family(address: &SocketAddr) -> AddressFamily {
    if address.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    }
}

/// Whether `socket` is ready for `events` now.
fn ready(socket: &OwnedFd, events: PollFlags) -> bool {
    let polls = [(transport::raw(socket), events)];
    rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None)
        .ok()
        .and_then(|(_, revents)| revents.first().copied())
        .is_some_and(|revents| crate::builtin::rxsock::answers(events, revents))
}

/// Moves `exchange` on as far as it goes without waiting.
fn progress(exchange: &mut Exchange) -> Progress {
    match &mut exchange.way {
        Way::Udp(socket) => {
            let mut buffer = vec![0u8; LARGEST_DATAGRAM];
            match rustix::net::recv(&*socket, &mut buffer, RecvFlags::empty()) {
                Ok((count, _)) => {
                    buffer.truncate(count);
                    Progress::Message(buffer)
                }
                Err(error) if error.raw_os_error() == transport::WOULD_BLOCK => {
                    Progress::Pending(vec![(transport::raw(socket), PollFlags::IN)])
                }
                Err(error) => Progress::Broken(error.raw_os_error()),
            }
        }
        Way::Tcp(socket, stage) => loop {
            match stage {
                Stage::Connecting(framed) => {
                    if !ready(socket, rxsock_sys::CONNECT_WAIT_EVENTS) {
                        return Progress::Pending(vec![(
                            transport::raw(socket),
                            rxsock_sys::CONNECT_WAIT_EVENTS,
                        )]);
                    }
                    match rustix::net::sockopt::socket_error(&*socket) {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) | Err(error) => {
                            return Progress::Broken(error.raw_os_error());
                        }
                    }
                    let framed = std::mem::take(framed);
                    *stage = Stage::Sending(framed, 0);
                }
                Stage::Sending(framed, sent) => {
                    let flags = rxsock_sys::no_sigpipe_flags(socket.as_fd());
                    match rustix::net::send(&*socket, &framed[*sent..], flags) {
                        Ok(count) => {
                            *sent += count;
                            if *sent >= framed.len() {
                                *stage = Stage::Receiving(Vec::new());
                            }
                        }
                        Err(error) if error.raw_os_error() == transport::WOULD_BLOCK => {
                            return Progress::Pending(vec![(
                                transport::raw(socket),
                                PollFlags::OUT,
                            )]);
                        }
                        Err(error) => return Progress::Broken(error.raw_os_error()),
                    }
                }
                Stage::Receiving(got) => {
                    if let Some(length) = got
                        .get(..2)
                        .map(|head| usize::from(u16::from_be_bytes([head[0], head[1]])))
                        && got.len() >= 2 + length
                    {
                        return Progress::Message(got[2..2 + length].to_vec());
                    }
                    let mut buffer = vec![0u8; LARGEST_DATAGRAM];
                    match rustix::net::recv(&*socket, &mut buffer, RecvFlags::empty()) {
                        Ok((0, _)) => return Progress::Cut,
                        Ok((count, _)) => got.extend_from_slice(&buffer[..count]),
                        Err(error) if error.raw_os_error() == transport::WOULD_BLOCK => {
                            return Progress::Pending(vec![(
                                transport::raw(socket),
                                PollFlags::IN,
                            )]);
                        }
                        Err(error) => return Progress::Broken(error.raw_os_error()),
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests;

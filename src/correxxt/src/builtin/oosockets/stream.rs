//! A connected stream socket, `TCPSocket` and `UnixSocket`, as a Rexx
//! stream (`spec/src/oosockets/tcpsocket.md`).
//!
//! The object's native state is a [`Connection`], shared by every copy of
//! the object: the [`Transport`] the bytes go through, the bytes that have
//! come and not been read, the bytes `bufferOutput` keeps, and the stream's
//! state. Every method is unguarded: one activity reads while another writes
//! or closes. Reads are made one at a time, and so are writes, each in the
//! order they come (`r[oosockets.tcpsocket.activities.order]`): a [`Gate`]
//! queues the calls that find another under way.
//!
//! A call that has to wait parks its activity alone ([`wait::park`]) with a
//! [`Pending`] that says what it is doing, and goes on from there in
//! [`resume`] when its descriptor is ready, its time runs out, a close or a
//! shut input ends its wait, or a halt comes.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use correxxt_api::callbacks::Surface as _;
use correxxt_core::{Body, ExtensionFields, ExtensionState, HeldBytes, NativeState, ObjRef};

use super::address::{self, Address};
use super::error::{self, Layer, NetError, Place, Subject};
use super::options::{self, OptionSocket};
use super::secured::SharedFacts;
use super::select::{self, Mode, Readiness, Selectable};
use super::transport::{
    DISCARD_AT_MOST, ECONNRESET, EPIPE, Fault, READ_PIECE, Transport, WOULD_BLOCK,
};
use super::wait::{self, EndMark, Ended, Limit};
use crate::builtin::rxsock_sys::{PollRequest, SocketId};
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

pub(crate) mod secure;

pub(crate) type Answered = Result<Option<ObjRef>, Failure>;

/// The connection a `TCPSocket` object is, shared by its copies.
pub(crate) type Shared = Rc<RefCell<Connection>>;

/// What a socket is connected over, which its addresses and its `string`
/// show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// TCP: addresses and ports.
    Tcp,
    /// A Unix domain socket: the server's path. `client` is the end that
    /// connected to it, which has no path of its own.
    Unix { path: Vec<u8>, client: bool },
}

/// The state of the stream, as `description` shows it
/// (`r[oosockets.tcpsocket.description]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Ready,
    /// The peer's end of the stream has been read.
    Eof,
    /// A read or write timeout ran out.
    Timeout,
    /// A read or write on a socket this program closed.
    Closed,
    /// A failure: the error's name and words, and the failure itself.
    Error(String, Box<NetError>),
    /// Closed.
    Unknown,
}

impl Status {
    fn description(&self) -> String {
        match self {
            Status::Ready => "READY:".to_owned(),
            Status::Eof => "NOTREADY:EOF".to_owned(),
            Status::Timeout => "NOTREADY:TIMEOUT".to_owned(),
            Status::Closed => "NOTREADY:closed".to_owned(),
            Status::Error(error, _) => format!("ERROR:{error}"),
            Status::Unknown => "UNKNOWN:".to_owned(),
        }
    }

    /// The failure `fault` of a call, as a description shows it.
    pub(crate) fn fault(fault: &Fault) -> Status {
        match fault {
            Fault::Os(errno) => Status::os(*errno),
            Fault::Tls(failed) => Status::Error(failed.description(), Box::new(failed.net_error())),
        }
    }

    /// The failure of a call that set `errno`, as a description shows it.
    pub(crate) fn os(errno: i32) -> Status {
        let error = NetError::os(errno);
        Status::Error(format!("{} {}", error.name, error.what), Box::new(error))
    }

    /// The failure `failure` answers once a read or write has ended in this
    /// status (`r[oosockets.tcpsocket.failure]`); `None` for a status that
    /// is no failure.
    fn failure(&self) -> Option<NetError> {
        match self {
            Status::Ready | Status::Unknown => None,
            Status::Eof => Some(NetError {
                what: "end of the stream".to_owned(),
                name: "EOF".to_owned(),
                number: 0,
                text: String::new(),
                place: Place::Socket,
                kind: error::Kind::Closed,
            }),
            Status::Timeout => Some(NetError::timed_out()),
            // No call of the system failed: the program closed the socket.
            Status::Closed => Some(NetError {
                number: 0,
                text: String::new(),
                ..options::closed_error()
            }),
            Status::Error(_, error) => Some((**error).clone()),
        }
    }
}

/// How the transport's end of input stands, as far as reads have found it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum End {
    /// The peer closed its end.
    Eof,
    /// The connection failed.
    Failed(Fault),
}

/// A timeout attribute: the text it was set to, and the limit it is.
#[derive(Clone, Debug, Default)]
pub(crate) struct Timeout {
    /// `None` while it is `.nil`.
    text: Option<Vec<u8>>,
    limit: Limit,
}

impl Timeout {
    fn deadline(&self, interp: &Interp) -> Option<Instant> {
        wait::deadline(interp, self.limit)
    }

    /// The timeout in milliseconds, 0 for none.
    fn millis(&self) -> u64 {
        options::millis(self.limit)
    }
}

/// One at a time: the calls of one kind (reads, or writes) on a socket. A
/// call that finds one under way queues a mark and waits for it; the call
/// that leaves hands the gate to the first one still waiting by ending its
/// mark.
#[derive(Default)]
pub(crate) struct Gate {
    busy: bool,
    queue: VecDeque<Arc<EndMark>>,
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gate")
            .field("busy", &self.busy)
            .field("waiting", &self.queue.len())
            .finish()
    }
}

impl Gate {
    /// Whether a call holds the gate.
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    /// Takes the gate, or answers the mark to wait on for it.
    pub(crate) fn enter(&mut self) -> Option<Arc<EndMark>> {
        if !self.busy {
            self.busy = true;
            return None;
        }
        let mark = EndMark::unregistered();
        self.queue.push_back(Arc::clone(&mark));
        Some(mark)
    }

    /// Leaves the gate to the first call still waiting for it. A mark whose
    /// waiter is gone (only the queue holds it) is skipped.
    pub(crate) fn leave(&mut self) {
        while let Some(mark) = self.queue.pop_front() {
            if Arc::strong_count(&mark) > 1 {
                mark.end();
                return;
            }
        }
        self.busy = false;
    }

    /// Takes a waiter's mark out of the queue: it waits no longer.
    pub(crate) fn forget(&mut self, mark: &Arc<EndMark>) {
        self.queue.retain(|queued| !Arc::ptr_eq(queued, mark));
    }

    /// Ends every wait for the gate: the socket is closed.
    pub(crate) fn close(&mut self) {
        self.busy = false;
        for mark in self.queue.drain(..) {
            mark.end();
        }
    }
}

/// A connected stream socket's state.
#[derive(Debug)]
pub(crate) struct Connection {
    /// The bytes' way; `None` once closed.
    pub(crate) transport: Option<Transport>,
    pub(crate) kind: Kind,
    /// What `string` answers.
    pub(crate) shown: Vec<u8>,
    /// Bytes that have come and not been read: those from `start` on.
    input: Vec<u8>,
    start: usize,
    line_scan: crate::lines::LineScan,
    /// What the transport answered past the bytes in `input`.
    end: Option<End>,
    /// `shutdownInput` ended the input: every read is at the end.
    input_shut: bool,
    /// What `bufferOutput` keeps.
    kept: Vec<u8>,
    /// The buffer's size while writes are kept.
    buffer: Option<usize>,
    line_end: Vec<u8>,
    read_timeout: Timeout,
    write_timeout: Timeout,
    status: Status,
    reads: Gate,
    writes: Gate,
    /// The mark of a read that waits for its descriptor, which a shut input
    /// ends.
    reading: Option<Reading>,
    /// The marks of the `select` and `readable` calls waiting on the
    /// socket, which a shut input ends.
    readables: Vec<Reading>,
    /// A subclass holds the read gate through `enterRead`, as a read under
    /// way would, until `leaveRead`; a close does not end the hold.
    holding: bool,
    /// What the socket keeps of its options (`linger`, the keep-alive
    /// numbers).
    option_state: options::Kept,
    /// The unread bytes from the first on that a `peek` has answered, or
    /// that had come when it answered: those TLS may start after
    /// (`r[oosockets.tlssocket.starttls.before]`).
    peeked: usize,
    /// What TLS agreed on, once TLS has started on the connection
    /// (`r[oosockets.tlssocket.secure]`).
    pub(crate) tls: Option<SharedFacts>,
    /// The code the failures of the socket's options raise: 48.4 for a
    /// socket of a TLS class (`r[oosockets.tlssocket.errors]`).
    pub(crate) layer: Layer,
    /// Why the last read or write that raised `NOTREADY` could not go on
    /// (`r[oosockets.tcpsocket.failure]`).
    failure: Option<NetError>,
    /// The other end's certificates have been made `Certificate` objects,
    /// kept in the socket's pool.
    certificates_made: bool,
}

/// The mark of a read waiting for its descriptor.
pub(crate) struct Reading(Arc<EndMark>);

impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reading")
    }
}

/// The size `bufferOutput = .true` keeps.
const DEFAULT_BUFFER: usize = 65536;

/// The most `read` and `peek` answer by default.
const DEFAULT_MAX: usize = 65536;

impl Connection {
    /// A connection over `transport`, shown as `shown`.
    pub(crate) fn new(transport: Transport, kind: Kind, shown: Vec<u8>) -> Connection {
        Connection {
            transport: Some(transport),
            kind,
            shown,
            input: Vec::new(),
            start: 0,
            line_scan: Default::default(),
            end: None,
            input_shut: false,
            kept: Vec::new(),
            buffer: None,
            line_end: b"\r\n".to_vec(),
            read_timeout: Timeout::default(),
            write_timeout: Timeout::default(),
            status: Status::Ready,
            reads: Gate::default(),
            writes: Gate::default(),
            reading: None,
            readables: Vec::new(),
            holding: false,
            option_state: options::Kept::default(),
            peeked: 0,
            tls: None,
            layer: Layer::Socket,
            failure: None,
            certificates_made: false,
        }
    }

    /// A connection that is closed: what a `TCPSocket` whose `init` never
    /// made one is.
    fn closed() -> Connection {
        Connection {
            transport: None,
            status: Status::Unknown,
            ..Connection::new_unconnected()
        }
    }

    fn new_unconnected() -> Connection {
        Connection {
            transport: None,
            kind: Kind::Tcp,
            shown: Vec::new(),
            input: Vec::new(),
            start: 0,
            line_scan: Default::default(),
            end: None,
            input_shut: false,
            kept: Vec::new(),
            buffer: None,
            line_end: b"\r\n".to_vec(),
            read_timeout: Timeout::default(),
            write_timeout: Timeout::default(),
            status: Status::Ready,
            reads: Gate::default(),
            writes: Gate::default(),
            reading: None,
            readables: Vec::new(),
            holding: false,
            option_state: options::Kept::default(),
            peeked: 0,
            tls: None,
            layer: Layer::Socket,
            failure: None,
            certificates_made: false,
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.transport.is_none()
    }

    /// What a failure of the socket names: the host and port it was
    /// connected to as `string` shows them, or a Unix socket's path.
    fn subject(&self) -> (Vec<Vec<u8>>, Option<Vec<u8>>) {
        if let Kind::Unix { path, .. } = &self.kind {
            return (vec![path.clone()], None);
        }
        match self.shown.iter().rposition(|&byte| byte == b':') {
            Some(at) => {
                let host = &self.shown[..at];
                let host = host
                    .strip_prefix(b"[")
                    .and_then(|host| host.strip_suffix(b"]"))
                    .unwrap_or(host);
                (vec![host.to_vec()], Some(self.shown[at + 1..].to_vec()))
            }
            None => (vec![self.shown.clone()], None),
        }
    }

    /// The socket as the option engine sees it.
    pub(crate) fn option_socket(&mut self) -> OptionSocket<'_> {
        let (hosts, port) = self.subject();
        let class = match self.kind {
            Kind::Tcp => options::Class::Tcp,
            Kind::Unix { .. } => options::Class::Unix,
        };
        OptionSocket {
            class,
            layer: self.layer,
            descriptors: self
                .transport
                .as_ref()
                .map(|transport| vec![transport.socket()])
                .unwrap_or_default(),
            hosts,
            port,
            timeouts: [self.read_timeout.millis(), self.write_timeout.millis()],
            kept: &mut self.option_state,
        }
    }

    /// Sends what `bufferOutput` kept, as much as goes without waiting,
    /// where no write is under way (`r[oosockets.network.select.kept]`). What
    /// does not go, or fails, stays kept for the next read or write.
    fn send_kept_now(&mut self) {
        if self.kept.is_empty() || self.writes.busy {
            return;
        }
        let Some(transport) = self.transport.as_mut() else {
            return;
        };
        let mut sent = 0;
        while sent < self.kept.len() {
            match transport.send(&self.kept[sent..]) {
                Ok(0) | Err(_) => break,
                Ok(count) => sent += count,
            }
        }
        self.kept.drain(..sent);
    }

    fn unread(&self) -> &[u8] {
        &self.input[self.start..]
    }

    /// The newline offset relative to the unread bytes, if a line is ready.
    fn newline(&mut self) -> Option<usize> {
        self.line_scan.find(&self.input[self.start..])
    }

    /// Drops the first `count` unread bytes.
    fn consume(&mut self, count: usize) {
        self.line_scan.consume(count);
        self.peeked = self.peeked.saturating_sub(count);
        self.start += count;
        if self.start == self.input.len() {
            self.input.clear();
            self.start = 0;
        } else if self.start > READ_PIECE && self.start * 2 > self.input.len() {
            self.input.drain(..self.start);
            self.start = 0;
        }
    }

    /// Takes in what has come without waiting, at most `most` bytes more
    /// than are unread: whether anything was, or the end was found. What
    /// comes after a shut input is thrown away.
    fn fill_now(&mut self, most: usize) -> Os {
        let Some(transport) = self.transport.as_mut() else {
            return Os::Ended;
        };
        if self.end.is_some() {
            return Os::Ended;
        }
        let mut took = false;
        loop {
            if !self.input_shut && self.input.len() - self.start >= most {
                return Os::Took;
            }
            match transport.receive(&mut self.input, READ_PIECE) {
                Ok(0) => {
                    self.end = Some(End::Eof);
                    return Os::Ended;
                }
                Ok(_) => {
                    took = true;
                    if self.input_shut {
                        self.input.clear();
                        self.start = 0;
                        self.line_scan = Default::default();
                    }
                }
                Err(Fault::Os(WOULD_BLOCK)) => return if took { Os::Took } else { Os::Nothing },
                Err(fault) => {
                    self.end = Some(End::Failed(fault));
                    return Os::Ended;
                }
            }
        }
    }

    /// Throws away what has come, after a shut input.
    fn drain(&mut self) {
        if self.input_shut {
            self.fill_now(usize::MAX);
        }
    }

    /// The bytes the next read can take without waiting, not counting what
    /// the transport holds and has not handed over.
    fn arrived(&self) -> usize {
        let held = self
            .transport
            .as_ref()
            .map_or(0, |transport| transport.arrived());
        self.unread().len() + held
    }

    fn status_after_end(&self) -> Status {
        match &self.end {
            Some(End::Failed(fault)) => Status::fault(fault),
            _ => Status::Eof,
        }
    }

    /// Closes the connection: ends every wait on it, and drops what is kept.
    /// A close that is not an abort first takes in what has come.
    fn close_now(&mut self, abort: bool) {
        if !abort {
            self.take_in_before_close();
        }
        if let Some(transport) = self.transport.take() {
            if abort {
                transport.abort();
            } else {
                transport.close();
            }
        }
        self.end_waits();
    }

    /// Takes in what has come and the system still holds, without waiting
    /// and up to [`DISCARD_AT_MOST`] bytes, so that the closed socket reads
    /// it as `available` counted it (`r[oosockets.tcpsocket.close]`). The
    /// transport drops what has come past that when it closes. A shut input
    /// takes nothing in, as it keeps nothing. Neither does a socket with TLS:
    /// `available` counts no bytes that TLS holds undecrypted, and taking
    /// them in could go on with a handshake.
    fn take_in_before_close(&mut self) {
        if self.input_shut || self.transport.as_ref().is_some_and(Transport::is_tls) {
            return;
        }
        let most = self.unread().len().saturating_add(DISCARD_AT_MOST);
        self.fill_now(most);
    }

    /// Takes the transport off the connection, which is closed from then
    /// on, and ends every other wait on it, leaving the descriptor open for
    /// `close` to finish with (`r[oosockets.options.linger.wait]`).
    fn detach(&mut self) -> Option<Transport> {
        let transport = self.transport.take();
        if let Some(transport) = &transport {
            crate::builtin::rxsock::end_waits_on(transport.id(), || ());
        }
        self.end_waits();
        transport
    }

    /// Ends the waits of the calls on the connection, which finds it closed,
    /// and drops what is kept.
    fn end_waits(&mut self) {
        self.reads.close();
        self.writes.close();
        if let Some(Reading(reading)) = self.reading.take() {
            reading.end();
        }
        for Reading(readable) in self.readables.drain(..) {
            readable.end();
        }
        // What had come and was not read stays readable, as at the end of
        // the stream (`r[oosockets.tcpsocket.close]`).
        self.kept.clear();
    }

    /// Whether a read is under way: one that holds the read gate, or a hold
    /// through `enterRead`.
    fn read_under_way(&self) -> bool {
        self.reads.busy || self.holding
    }

    /// What `chars` and `available` count on a closed socket: the bytes
    /// that came before the close and are not read, none while a read is
    /// under way.
    fn unread_when_closed(&self) -> usize {
        if self.holding { 0 } else { self.unread().len() }
    }
}

/// How a try to take in bytes went.
enum Os {
    Took,
    Nothing,
    Ended,
}

/// The native state of a `TCPSocket` object.
#[derive(Clone, Debug, HeldBytes)]
struct Held(
    #[held(skip = "shared by the object's copies, and changed as it reads and writes")] Shared,
);

impl ExtensionFields for Held {
    fn clone_fields(&self) -> Box<dyn ExtensionFields> {
        Box::new(self.clone())
    }
}

/// The native state of `object`, where it is a stream socket's.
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

/// The connection `receiver` is, or a closed one where it has none.
pub(crate) fn connection(interp: &Interp, receiver: ObjRef) -> Shared {
    match held(interp, receiver) {
        Some(Held(shared)) => shared,
        None => Rc::new(RefCell::new(Connection::closed())),
    }
}

/// Makes `connection` the one `receiver` is.
pub(crate) fn attach(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: Connection,
) -> Result<Shared, Failure> {
    let shared = Rc::new(RefCell::new(connection));
    let Some(Body::Instance { native, .. }) =
        interp.heap.get_mut(receiver).map(|object| &mut object.body)
    else {
        return Err(Raised::receiver_kind("TCPSocket").into());
    };
    if native
        .as_deref()
        .is_some_and(|held| !matches!(held, NativeState::Extension(_)))
    {
        return Err(Raised::receiver_kind("TCPSocket").into());
    }
    *native = Some(Box::new(NativeState::Extension(ExtensionState::new(
        Box::new(Held(Rc::clone(&shared))),
    ))));
    Ok(shared)
}

// --- Arguments ---------------------------------------------------------------

/// 93.902 past `most` arguments, also for a method that takes none
/// (`r[oosockets.tcpsocket.noargs]`), 93.901 where fewer than
/// `least`, and 93.903 for a required one omitted.
pub(crate) fn check_count(
    args: &[Option<ObjRef>],
    least: usize,
    most: usize,
) -> Result<(), Failure> {
    if args.len() > most {
        return Err(Raised::too_many_method_arguments(most).into());
    }
    if args.len() < least {
        return Err(Raised::not_enough_method_arguments(least).into());
    }
    if let Some(position) = args.iter().take(least).position(Option::is_none) {
        return Err(Raised::missing_method_argument(position + 1).into());
    }
    Ok(())
}

fn arg(args: &[Option<ObjRef>], index: usize) -> Option<ObjRef> {
    args.get(index).copied().flatten()
}

/// The whole number an argument is, where it is one at the default
/// precision; its text either way.
fn whole_argument(interp: &mut Interp, value: ObjRef) -> Result<(Option<i64>, Vec<u8>), Failure> {
    let text = address::text_argument(interp, value)?;
    Ok((address::whole(&text), text))
}

/// A count of bytes that must be positive (93.907, `read`'s and `peek`'s
/// `max`), `default` where omitted.
fn positive_count(
    interp: &mut Interp,
    value: Option<ObjRef>,
    name: &str,
    default: usize,
) -> Result<usize, Failure> {
    let Some(value) = value else {
        return Ok(default);
    };
    let (number, text) = whole_argument(interp, value)?;
    match number.and_then(|number| usize::try_from(number).ok()) {
        Some(count) if count > 0 => Ok(count),
        _ => Err(Raised::syntax(93, 907, vec![name.as_bytes().to_vec(), text]).into()),
    }
}

/// `.true` or `.false`.
pub(crate) fn boolean(interp: &mut Interp, value: bool) -> ObjRef {
    interp.text(if value { b"1" } else { b"0" })
}

// --- Answers -------------------------------------------------------------------

/// Puts the stream in `status` and raises `NOTREADY` for it, answering
/// `answer` (`r[oosockets.tcpsocket.notready]`): the condition's description
/// is the socket's `string`, and its `ADDITIONAL` the socket.
pub(crate) fn notready(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    status: Status,
    answer: ObjRef,
) -> Answered {
    let name = {
        let mut connection = connection.borrow_mut();
        if let Some(failure) = status.failure() {
            connection.failure = Some(failure);
        }
        connection.status = status;
        connection.shown.clone()
    };
    interp.roots.activity_mut().push_temp(answer);
    interp.raise_notready(&name, receiver, answer)?;
    Ok(Some(answer))
}

fn ready(connection: &Shared) {
    connection.borrow_mut().status = Status::Ready;
}

// --- What a waiting call is doing ---------------------------------------------

/// What a read waits to be able to answer.
#[derive(Clone, Copy, Debug)]
enum Want {
    /// A whole line (`lineIn`).
    Line,
    /// So many bytes (`charIn`).
    Chars(usize),
    /// Any bytes, at most so many (`read`).
    Some(usize),
    /// As `Some`, leaving them unread (`peek`).
    Peek(usize),
}

/// What a write answers.
#[derive(Clone, Copy, Debug)]
enum Written {
    /// 0, or 1 with `NOTREADY` (`lineOut`, `say`).
    Line,
    /// 0, or the count of the call's own bytes not written (`charOut`).
    Chars,
    /// `READY:` or the failure's description (`flush`).
    Flush,
    /// 0, or 1 with `NOTREADY` once the output is shut (`shutdownOutput`).
    ShutdownOutput,
    /// `READY:` or the failure's description, and the socket closed
    /// (`close`).
    Close,
}

#[derive(Debug)]
enum Job {
    Read(Want),
    Write(Written),
}

/// A call that waits: what it does, until when, the gate mark it waits on
/// while it does not hold its gate, and what it is sending.
struct Pending {
    job: Job,
    deadline: Option<Instant>,
    queued: Option<Arc<EndMark>>,
    sending: Vec<u8>,
    sent: usize,
    /// The bytes of `sending` that are the call's own, after those kept
    /// before it.
    own: usize,
    /// A read that holds the write gate too, to send what was kept first.
    flushing: bool,
    /// The call has waited: a read that has sends no kept bytes
    /// (`r[oosockets.tcpsocket.bufferoutput]`).
    waited: bool,
    /// A write that ends the output has had the transport say so.
    ended: bool,
    /// The buffer's size before `bufferOutput = .false` began to send what was
    /// kept, which a halt puts back.
    buffered: Option<usize>,
}

impl Pending {
    fn new(job: Job, deadline: Option<Instant>) -> Pending {
        Pending {
            job,
            deadline,
            queued: None,
            sending: Vec::new(),
            sent: 0,
            own: 0,
            flushing: false,
            waited: false,
            ended: false,
            buffered: None,
        }
    }

    fn timed_out(&self, interp: &Interp) -> bool {
        self.deadline
            .is_some_and(|deadline| interp.now() >= deadline)
    }
}

/// Parks the call on `polls` (none: the mark alone) until `deadline`.
fn park(
    interp: &mut Interp,
    receiver: ObjRef,
    polls: Vec<PollRequest>,
    mark: Arc<EndMark>,
    pending: Pending,
) -> Answered {
    let mut pending = pending;
    pending.waited = true;
    let deadline = pending.deadline;
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark,
            kept: receiver,
        },
        Box::new(pending),
        resume,
    )
}

/// How long a call goes on without a wait before it lets a halt and the other
/// activities in (`r[oosockets.index.timeouts.halt.long]`).
const TURN: Duration = Duration::from_millis(20);

/// Whether the turn that `began` is over.
fn turn_over(interp: &Interp, began: Instant) -> bool {
    interp.now().saturating_duration_since(began) >= TURN
}

/// Parks the call on a wait that has ended already, so that a halt is seen and
/// the other activities run; the call then goes on. It is no wait for the
/// peer: neither the call's deadline nor `waited` has to do with it.
fn give_way(interp: &mut Interp, receiver: ObjRef, pending: Pending) -> Answered {
    let mark = EndMark::unregistered();
    mark.end();
    wait::park(
        interp,
        wait::Wait {
            polls: Vec::new(),
            deadline: None,
            mark,
            kept: receiver,
        },
        Box::new(pending),
        resume,
    )
}

/// The continuation of every wait of a stream socket's call.
fn resume(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(pending) = held.downcast::<Pending>() else {
        return Err(
            Loud::scheduler_inconsistency("a TCPSocket call resumed with another wait").into(),
        );
    };
    let connection = connection(interp, receiver);
    proceed(interp, receiver, &connection, *pending, Some(ended))
}

/// Goes on with `pending` after its wait `ended` (or at its start).
fn proceed(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
    ended: Option<Ended>,
) -> Answered {
    let halted = ended.is_some_and(|ended| ended.halted);
    // Waiting for the gate: it is this call's once its mark is ended, unless
    // the socket was closed, which ends every such wait.
    if let Some(mark) = pending.queued.take()
        && !connection.borrow().is_closed()
    {
        let handed = mark.ended();
        {
            let mut state = connection.borrow_mut();
            let gate = match pending.job {
                Job::Read(_) => &mut state.reads,
                Job::Write(_) => &mut state.writes,
            };
            match (handed, halted) {
                (true, true) => gate.leave(),
                (false, _) => gate.forget(&mark),
                (true, false) => {}
            }
        }
        if halted {
            rebuffer(&mut connection.borrow_mut(), &pending);
            return Ok(Some(ObjRef::NIL));
        }
        if !handed {
            // The call's time ran out before its turn came.
            return match pending.job {
                Job::Read(_) => {
                    let empty = interp.text(b"");
                    notready(interp, receiver, connection, Status::Timeout, empty)
                }
                Job::Write(written) => failed_write(
                    interp,
                    receiver,
                    connection,
                    &pending,
                    written,
                    Status::Timeout,
                ),
            };
        }
        return start_held(interp, receiver, connection, pending);
    }
    match pending.job {
        Job::Read(want) => read_step(interp, receiver, connection, pending, want, halted),
        Job::Write(written) => write_step(interp, receiver, connection, pending, written, halted),
    }
}

/// Waits for the call's gate, or takes it.
fn queue(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
) -> Answered {
    let mark = {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            None
        } else {
            match pending.job {
                Job::Read(_) => state.reads.enter(),
                Job::Write(_) => state.writes.enter(),
            }
        }
    };
    match mark {
        Some(mark) => {
            pending.queued = Some(Arc::clone(&mark));
            park(interp, receiver, Vec::new(), mark, pending)
        }
        None => start_held(interp, receiver, connection, pending),
    }
}

/// The call holds its gate: a write sends what was kept before its own
/// bytes.
fn start_held(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
) -> Answered {
    if let Job::Write(_) = pending.job {
        let mut sending = std::mem::take(&mut connection.borrow_mut().kept);
        sending.extend_from_slice(&pending.sending);
        pending.sending = sending;
        pending.sent = 0;
    }
    proceed(interp, receiver, connection, pending, None)
}

/// Keeps writes again where a halt ended the `bufferOutput = .false` that
/// stopped it.
fn rebuffer(connection: &mut Connection, pending: &Pending) {
    if pending.buffered.is_some() {
        connection.buffer = pending.buffered;
    }
}

/// Puts what `pending` has not sent back before what was kept since.
fn keep_unsent(connection: &mut Connection, pending: &mut Pending) {
    let rest = pending.sending.split_off(pending.sent);
    let later = std::mem::replace(&mut connection.kept, rest);
    connection.kept.extend_from_slice(&later);
}

/// Leaves the gate `pending` holds, and the write gate a read took to send
/// what was kept.
fn leave(connection: &Shared, pending: &mut Pending) {
    let mut connection = connection.borrow_mut();
    if connection.is_closed() {
        return;
    }
    match pending.job {
        Job::Read(_) => {
            connection.reads.leave();
            connection.reading = None;
            if std::mem::take(&mut pending.flushing) {
                keep_unsent(&mut connection, pending);
                connection.writes.leave();
            }
        }
        Job::Write(_) => connection.writes.leave(),
    }
}

// --- Reads ------------------------------------------------------------------------

/// What `want` takes from the unread bytes, where they hold it.
fn take(connection: &mut Connection, want: Want) -> Option<Vec<u8>> {
    if let Want::Peek(_) = want {
        // What has come is seen by the peek, all of it, whatever it answers.
        connection.peeked = connection.unread().len();
    }
    let (answer, used) = match want {
        Want::Line => {
            let at = connection.newline()?;
            let mut line = &connection.unread()[..at];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            (line.to_vec(), at + 1)
        }
        Want::Chars(count) => {
            let unread = connection.unread();
            if unread.len() < count {
                return None;
            }
            (unread[..count].to_vec(), count)
        }
        Want::Some(most) | Want::Peek(most) => {
            let unread = connection.unread();
            if unread.is_empty() {
                return None;
            }
            let count = unread.len().min(most);
            let used = if matches!(want, Want::Peek(_)) {
                0
            } else {
                count
            };
            (unread[..count].to_vec(), used)
        }
    };
    connection.consume(used);
    Some(answer)
}

/// What a read answers at the end of the input: a last line without its
/// end, or what has come of the bytes asked for (`NOTREADY` with them).
fn take_at_end(connection: &mut Connection, want: Want) -> (Vec<u8>, bool) {
    let unread = connection.unread().to_vec();
    match want {
        Want::Line if !unread.is_empty() => {
            let count = unread.len();
            connection.consume(count);
            (unread, false)
        }
        Want::Chars(_) => {
            let count = unread.len();
            connection.consume(count);
            (unread, true)
        }
        _ => (Vec::new(), true),
    }
}

/// Starts a read: one at a time, in turn.
fn begin_read(interp: &mut Interp, receiver: ObjRef, want: Want) -> Answered {
    let connection = connection(interp, receiver);
    if connection.borrow().is_closed() {
        // A closed socket reads what came before the close, then nothing,
        // with `NOTREADY:closed` (`r[oosockets.tcpsocket.close]`).
        let mut state = connection.borrow_mut();
        let (answer, raise) = if state.holding {
            // The bytes are the held read's until it ends, as `chars` counts
            // (`r[oosockets.tcpsocket.chars]`).
            (Vec::new(), true)
        } else {
            match take(&mut state, want) {
                Some(answer) => (answer, false),
                None => take_at_end(&mut state, want),
            }
        };
        drop(state);
        let answer = interp.text_built(answer);
        if raise {
            return notready(interp, receiver, &connection, Status::Closed, answer);
        }
        connection.borrow_mut().status = Status::Ready;
        return Ok(Some(answer));
    }
    let deadline = connection.borrow().read_timeout.deadline(interp);
    queue(
        interp,
        receiver,
        &connection,
        Pending::new(Job::Read(want), deadline),
    )
}

fn read_step(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
    want: Want,
    halted: bool,
) -> Answered {
    if halted {
        leave(connection, &mut pending);
        return Ok(Some(ObjRef::NIL));
    }
    let began = interp.now();
    loop {
        if turn_over(interp, began) {
            return give_way(interp, receiver, pending);
        }
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            // Closed while the read waited (`r[oosockets.tcpsocket.close.others]`,
            // `r[oosockets.tcpsocket.close.others.description]`).
            drop(state);
            let empty = interp.text(b"");
            return notready(interp, receiver, connection, Status::Closed, empty);
        }
        if state.input_shut {
            state.drain();
            drop(state);
            leave(connection, &mut pending);
            let empty = interp.text(b"");
            return notready(interp, receiver, connection, Status::Eof, empty);
        }
        if let Want::Some(most) | Want::Peek(most) = want {
            // What has come since is the read's too, as far as it goes
            // without waiting (`r[oosockets.tcpsocket.read]`).
            if !state.unread().is_empty() && state.unread().len() < most {
                state.fill_now(most);
            }
        }
        if let Some(answer) = take(&mut state, want) {
            state.status = Status::Ready;
            drop(state);
            leave(connection, &mut pending);
            return Ok(Some(interp.text_built(answer)));
        }
        if state.end.is_some() {
            let (answer, raise) = take_at_end(&mut state, want);
            let status = state.status_after_end();
            drop(state);
            leave(connection, &mut pending);
            let answer = interp.text_built(answer);
            if raise {
                return notready(interp, receiver, connection, status, answer);
            }
            ready(connection);
            return Ok(Some(answer));
        }
        // Enough for the read to be answered, or one byte more than it has; a
        // piece at a time, so that a long read's turn ends.
        let next = state.unread().len() + 1;
        let most = match want {
            Want::Chars(count) => count.min(next),
            _ => next,
        };
        match state.fill_now(most) {
            Os::Took | Os::Ended => continue,
            Os::Nothing => {}
        }
        drop(state);
        // Nothing to answer yet: what was kept goes out before the wait,
        // where no write is under way.
        // Decided once, before the read first waits: a read already waiting
        // leaves what is kept later to `flush`.
        if !pending.flushing && !pending.waited {
            let mut state = connection.borrow_mut();
            if !state.kept.is_empty() && !state.writes.busy {
                state.writes.busy = true;
                pending.flushing = true;
                pending.sending = std::mem::take(&mut state.kept);
                pending.sent = 0;
            }
        }
        if pending.flushing && pending.sent < pending.sending.len() {
            let sent = {
                let mut state = connection.borrow_mut();
                let Some(transport) = state.transport.as_mut() else {
                    continue;
                };
                transport.send(&pending.sending[pending.sent..])
            };
            match sent {
                Ok(count) => {
                    pending.sent += count;
                    if pending.sent < pending.sending.len() {
                        // Room for more may come with the read's wait.
                    } else {
                        let mut state = connection.borrow_mut();
                        state.writes.leave();
                        pending.flushing = false;
                        pending.sending.clear();
                        pending.sent = 0;
                        drop(state);
                        continue;
                    }
                }
                Err(Fault::Os(WOULD_BLOCK)) => {}
                Err(fault) => {
                    pending.sending.clear();
                    pending.sent = 0;
                    leave(connection, &mut pending);
                    let empty = interp.text(b"");
                    return notready(interp, receiver, connection, Status::fault(&fault), empty);
                }
            }
        }
        if pending.timed_out(interp) {
            leave(connection, &mut pending);
            let empty = interp.text(b"");
            return notready(interp, receiver, connection, Status::Timeout, empty);
        }
        let polls = {
            let state = connection.borrow();
            let Some(transport) = state.transport.as_ref() else {
                continue;
            };
            let mut interest = transport.read_interest();
            if pending.flushing && pending.sent < pending.sending.len() {
                interest |= transport.write_interest();
            }
            vec![(transport.id(), interest)]
        };
        let mark = crate::builtin::rxsock::mark_parked(&polls);
        connection.borrow_mut().reading = Some(Reading(Arc::clone(&mark)));
        return park(interp, receiver, polls, mark, pending);
    }
}

// --- Writes ----------------------------------------------------------------------

/// Starts a write of `bytes`; kept where the output is buffered and has
/// room.
fn begin_write(
    interp: &mut Interp,
    receiver: ObjRef,
    bytes: Vec<u8>,
    written: Written,
) -> Answered {
    let connection = connection(interp, receiver);
    {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            drop(state);
            return closed_write(interp, receiver, &connection, written, bytes.len());
        }
        state.drain();
        // Kept only while no write is under way or waiting, so that kept bytes
        // never go out before an earlier write's
        // (`r[oosockets.tcpsocket.activities.order]`).
        if let (Some(size), Written::Line | Written::Chars) = (state.buffer, written)
            && state.kept.len() + bytes.len() < size
            && !state.writes.busy
            && state.writes.queue.is_empty()
        {
            state.kept.extend_from_slice(&bytes);
            state.status = Status::Ready;
            drop(state);
            return Ok(Some(interp.text(b"0")));
        }
    }
    let deadline = connection.borrow().write_timeout.deadline(interp);
    let mut pending = Pending::new(Job::Write(written), deadline);
    pending.own = bytes.len();
    pending.sending = bytes;
    queue(interp, receiver, &connection, pending)
}

/// What a write answers on a closed socket.
fn closed_write(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    written: Written,
    own: usize,
) -> Answered {
    let answer = match written {
        Written::Line | Written::ShutdownOutput => interp.text(b"1"),
        Written::Chars => interp.text(own.to_string().as_bytes()),
        Written::Flush | Written::Close => interp.text(b"READY:"),
    };
    match written {
        Written::Flush | Written::Close => Ok(Some(answer)),
        _ => notready(interp, receiver, connection, Status::Closed, answer),
    }
}

/// The answer of a write that failed with `status`, having sent `sent` of
/// `sending`, whose last `own` bytes are the call's.
fn failed_write(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    pending: &Pending,
    written: Written,
    status: Status,
) -> Answered {
    let before = pending.sending.len() - pending.own;
    let own_sent = pending.sent.saturating_sub(before);
    let answer = match written {
        Written::Line | Written::ShutdownOutput => interp.text(b"1"),
        Written::Chars => interp.text((pending.own - own_sent).to_string().as_bytes()),
        Written::Flush | Written::Close => interp.text(status.description().as_bytes()),
    };
    if let Written::Close = written {
        connection.borrow_mut().close_now(false);
    }
    notready(interp, receiver, connection, status, answer)
}

fn write_step(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
    written: Written,
    halted: bool,
) -> Answered {
    if halted {
        let unsent = {
            let mut state = connection.borrow_mut();
            rebuffer(&mut state, &pending);
            if state.buffer.is_none() {
                // Without a buffer the call's own bytes are dropped.
                let before = pending.sending.len() - pending.own;
                pending.sending.truncate(before.max(pending.sent));
            }
            let unsent = !state.is_closed() && pending.sent < pending.sending.len();
            if unsent {
                keep_unsent(&mut state, &mut pending);
            }
            unsent
        };
        leave(connection, &mut pending);
        // A close that has not sent what was kept leaves the socket open, for
        // it to be sent (`r[oosockets.tcpsocket.bufferoutput.halt]`).
        if let Written::Close = written
            && !unsent
        {
            connection.borrow_mut().close_now(false);
            connection.borrow_mut().status = Status::Unknown;
        }
        return Ok(Some(ObjRef::NIL));
    }
    let began = interp.now();
    loop {
        if turn_over(interp, began) {
            return give_way(interp, receiver, pending);
        }
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            // Closed while the write waited: it fails as cut short, with the
            // count of its own bytes not written (`r[oosockets.tcpsocket.charout]`)
            // or the description (`r[oosockets.tcpsocket.close.others]`,
            // `r[oosockets.tcpsocket.close.others.description]`).
            drop(state);
            return failed_write(
                interp,
                receiver,
                connection,
                &pending,
                written,
                Status::Closed,
            );
        }
        state.drain();
        let Some(transport) = state.transport.as_mut() else {
            continue;
        };
        let moved = if pending.sent < pending.sending.len() {
            match transport.send(&pending.sending[pending.sent..]) {
                Ok(count) => {
                    pending.sent += count;
                    continue;
                }
                Err(fault) => fault,
            }
        } else {
            // Every byte is taken: what the transport holds of them goes too,
            // then TLS's goodbye where the output ends
            // (`r[oosockets.tlssocket.held]`).
            let ends = matches!(written, Written::Close | Written::ShutdownOutput);
            match transport.flush() {
                Ok(true) if ends && !pending.ended => {
                    transport.end_output();
                    pending.ended = true;
                    continue;
                }
                Ok(true) => {
                    drop(state);
                    return finish_write(interp, receiver, connection, pending, written);
                }
                Ok(false) => Fault::Os(WOULD_BLOCK),
                // A peer that has gone cannot take TLS's goodbye: where
                // nothing but the goodbye was left, the close ends as a plain
                // one would (`r[oosockets.tlssocket.close]`).
                Err(Fault::Os(errno))
                    if matches!(written, Written::Close)
                        && pending.ended
                        && transport.is_tls()
                        && (errno == EPIPE || errno == ECONNRESET) =>
                {
                    drop(state);
                    return finish_write(interp, receiver, connection, pending, written);
                }
                Err(fault) => fault,
            }
        };
        if moved != Fault::Os(WOULD_BLOCK) {
            drop(state);
            leave(connection, &mut pending);
            return failed_write(
                interp,
                receiver,
                connection,
                &pending,
                written,
                Status::fault(&moved),
            );
        }
        drop(state);
        if pending.timed_out(interp) {
            leave(connection, &mut pending);
            return failed_write(
                interp,
                receiver,
                connection,
                &pending,
                written,
                Status::Timeout,
            );
        }
        let polls = {
            let state = connection.borrow();
            let Some(transport) = state.transport.as_ref() else {
                continue;
            };
            let mut interest = transport.write_interest();
            if state.input_shut {
                interest |= transport.read_interest();
            }
            vec![(transport.id(), interest)]
        };
        let mark = crate::builtin::rxsock::mark_parked(&polls);
        return park(interp, receiver, polls, mark, pending);
    }
}

/// A write whose bytes have all gone: what it answers, after what it does
/// next (shut the output, close).
fn finish_write(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    mut pending: Pending,
    written: Written,
) -> Answered {
    leave(connection, &mut pending);
    match written {
        Written::Line | Written::Chars => {
            ready(connection);
            Ok(Some(interp.text(b"0")))
        }
        Written::Flush => {
            ready(connection);
            Ok(Some(interp.text(b"READY:")))
        }
        Written::ShutdownOutput => {
            let shut = connection
                .borrow_mut()
                .transport
                .as_mut()
                .map(Transport::shutdown_output);
            match shut {
                Some(Ok(())) => {
                    ready(connection);
                    Ok(Some(interp.text(b"0")))
                }
                Some(Err(fault)) => {
                    let one = interp.text(b"1");
                    notready(interp, receiver, connection, Status::fault(&fault), one)
                }
                None => closed_write(interp, receiver, connection, written, 0),
            }
        }
        Written::Close => close_lingering(interp, receiver, connection),
    }
}

// --- close with linger ----------------------------------------------------------------

/// Closes the connection; with `linger` set, after telling the peer that
/// nothing more comes and waiting for it to close its end
/// (`r[oosockets.options.linger.wait]`).
fn close_lingering(interp: &mut Interp, receiver: ObjRef, connection: &Shared) -> Answered {
    let mut state = connection.borrow_mut();
    let linger = state.option_state.linger.as_ref().map(|(_, time)| *time);
    state.status = Status::Unknown;
    let Some(time) = linger else {
        state.close_now(false);
        drop(state);
        return Ok(Some(interp.text(b"READY:")));
    };
    state.take_in_before_close();
    let Some(mut transport) = state.detach() else {
        drop(state);
        return Ok(Some(interp.text(b"READY:")));
    };
    drop(state);
    // A close that does not wait for a write under way says goodbye as far
    // as that goes without waiting.
    transport.end_output();
    let _ = transport.flush();
    if let Err(fault) = transport.shutdown_output() {
        transport.close();
        return linger_failed(interp, receiver, connection, &Status::fault(&fault));
    }
    let deadline = interp.now().checked_add(time);
    linger_step(
        interp,
        receiver,
        connection,
        Lingering {
            transport,
            deadline,
        },
    )
}

/// A `close` that waits for the peer's close: the transport it took off the
/// connection, and when it gives up.
struct Lingering {
    transport: Transport,
    deadline: Option<Instant>,
}

fn linger_step(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    lingering: Lingering,
) -> Answered {
    let mut lingering = lingering;
    // What the peer still sends is dropped.
    let mut dropped = Vec::new();
    loop {
        dropped.clear();
        match lingering.transport.receive(&mut dropped, READ_PIECE) {
            Ok(0) => {
                lingering.transport.close();
                return Ok(Some(interp.text(b"READY:")));
            }
            // The time is checked on every pass: a peer that keeps sending
            // does not hold the close past it.
            Ok(_)
                if lingering
                    .deadline
                    .is_some_and(|deadline| interp.now() >= deadline) =>
            {
                break;
            }
            Ok(_) => {}
            Err(Fault::Os(WOULD_BLOCK)) => break,
            // A peer that closes without reading TLS's goodbye answers it with
            // a reset, which is its close here (`r[oosockets.tlssocket.close]`).
            Err(Fault::Os(errno)) if errno == ECONNRESET && lingering.transport.is_tls() => {
                lingering.transport.close();
                return Ok(Some(interp.text(b"READY:")));
            }
            Err(fault) => {
                lingering.transport.close();
                return linger_failed(interp, receiver, connection, &Status::fault(&fault));
            }
        }
    }
    if lingering
        .deadline
        .is_some_and(|deadline| interp.now() >= deadline)
    {
        // Closed as without linger: the system goes on sending.
        lingering.transport.close();
        return linger_failed(interp, receiver, connection, &Status::Timeout);
    }
    let polls = vec![(
        lingering.transport.id(),
        lingering.transport.read_interest(),
    )];
    let deadline = lingering.deadline;
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark: EndMark::unregistered(),
            kept: receiver,
        },
        Box::new(lingering),
        resume_linger,
    )
}

fn resume_linger(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(lingering) = held.downcast::<Lingering>() else {
        return Err(Loud::scheduler_inconsistency("a close resumed with another wait").into());
    };
    if ended.halted {
        lingering.transport.close();
        return Ok(Some(ObjRef::NIL));
    }
    let connection = connection(interp, receiver);
    linger_step(interp, receiver, &connection, *lingering)
}

/// A `close` whose wait for the peer ended in `why`: the socket is closed,
/// and `NOTREADY` says why.
fn linger_failed(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    why: &Status,
) -> Answered {
    if let Some(failure) = why.failure() {
        connection.borrow_mut().failure = Some(failure);
    }
    let answer = interp.text(why.description().as_bytes());
    notready(interp, receiver, connection, Status::Unknown, answer)
}

// --- select ----------------------------------------------------------------------

/// A stream socket as `select` and `readable` see it.
struct Member(Shared);

/// The stream socket `object` is, for `select`.
pub(crate) fn selectable(interp: &Interp, object: ObjRef) -> Option<Box<dyn Selectable>> {
    let Held(shared) = held(interp, object)?;
    let member: Box<dyn Selectable> = Box::new(Member(shared));
    Some(member)
}

impl Selectable for Member {
    fn before_wait(&self) {
        self.0.borrow_mut().send_kept_now();
    }

    /// Ready to read: bytes that have come, a whole line for `Line`, or the
    /// end; ready to write: room for more. Closed is ready. A read or a write
    /// under way holds the socket (`r[oosockets.network.select.others]`).
    fn readiness(&self, mode: Mode) -> Readiness {
        let mut state = self.0.borrow_mut();
        if state.is_closed() {
            return Readiness::Ready;
        }
        state.drain();
        let Some(transport) = state.transport.as_ref() else {
            return Readiness::Ready;
        };
        let id = transport.id();
        let (read_interest, write_interest) =
            (transport.read_interest(), transport.write_interest());
        if mode == Mode::Write {
            if state.writes.busy {
                return Readiness::Later;
            }
            // Output the transport holds goes first: a write waits for it
            // (`r[oosockets.tlssocket.held]`).
            let held = state.transport.as_mut().is_some_and(|transport| {
                transport.holds_output() && !matches!(transport.flush(), Ok(true) | Err(_))
            });
            return Readiness::Waits {
                polls: vec![(id, write_interest)],
                decides: !held,
            };
        }
        if state.input_shut {
            return Readiness::Ready;
        }
        if state.read_under_way() {
            return Readiness::Later;
        }
        let answers = |state: &mut Connection| {
            state.end.is_some()
                || match mode {
                    Mode::Line => state.newline().is_some(),
                    _ => !state.unread().is_empty(),
                }
        };
        if answers(&mut state) {
            return Readiness::Ready;
        }
        let most = state.unread().len() + 1;
        state.fill_now(most);
        if answers(&mut state) {
            return Readiness::Ready;
        }
        Readiness::Waits {
            polls: vec![(id, read_interest)],
            decides: false,
        }
    }

    fn watch(&self, mark: &Arc<EndMark>) {
        let mut state = self.0.borrow_mut();
        if !state.is_closed() {
            state.readables.push(Reading(Arc::clone(mark)));
        }
    }

    fn unwatch(&self, mark: &Arc<EndMark>) {
        self.0
            .borrow_mut()
            .readables
            .retain(|Reading(waiting)| !Arc::ptr_eq(waiting, mark));
    }
}

// --- The methods ------------------------------------------------------------------

/// `lineIn([line] [, count])` (`r[oosockets.tcpsocket.linein]`).
pub(crate) fn line_in(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    if arg(args, 0).is_some() {
        return Err(Raised::transient_positioning().into());
    }
    if let Some(count) = arg(args, 1) {
        let (number, text) = whole_argument(interp, count)?;
        match number {
            Some(0) => {
                ready(&connection(interp, receiver));
                return Ok(Some(interp.text(b"")));
            }
            Some(1) => {}
            _ => {
                return Err(Raised::syntax(
                    93,
                    914,
                    vec![b"count".to_vec(), b"0, 1".to_vec(), text],
                )
                .into());
            }
        }
    }
    begin_read(interp, receiver, Want::Line)
}

/// `charIn([position] [, length])` (`r[oosockets.tcpsocket.charin]`).
pub(crate) fn char_in(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    if arg(args, 0).is_some() {
        return Err(Raised::transient_positioning().into());
    }
    let mut length = 1;
    if let Some(value) = arg(args, 1) {
        let (number, text) = whole_argument(interp, value)?;
        length = match number.and_then(|number| usize::try_from(number).ok()) {
            Some(length) => length,
            None => {
                return Err(Raised::syntax(93, 906, vec![b"length".to_vec(), text]).into());
            }
        };
    }
    if length == 0 {
        ready(&connection(interp, receiver));
        return Ok(Some(interp.text(b"")));
    }
    begin_read(interp, receiver, Want::Chars(length))
}

/// `read([max])` (`r[oosockets.tcpsocket.read]`).
pub(crate) fn read(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let most = positive_count(interp, arg(args, 0), "max", DEFAULT_MAX)?;
    begin_read(interp, receiver, Want::Some(most))
}

/// `peek([max])` (`r[oosockets.tcpsocket.peek]`).
pub(crate) fn peek(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let most = positive_count(interp, arg(args, 0), "max", DEFAULT_MAX)?;
    begin_read(interp, receiver, Want::Peek(most))
}

/// The string value of an optional data argument, the null string where
/// omitted.
fn data_argument(interp: &mut Interp, value: Option<ObjRef>) -> Result<Vec<u8>, Failure> {
    match value {
        Some(value) => address::text_argument(interp, value),
        None => Ok(Vec::new()),
    }
}

/// `lineOut([string])` (`r[oosockets.tcpsocket.lineout]`).
pub(crate) fn line_out(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let Some(value) = arg(args, 0) else {
        return Ok(Some(interp.text(b"0")));
    };
    let mut line = address::text_argument(interp, value)?;
    line.extend_from_slice(&connection(interp, receiver).borrow().line_end);
    begin_write(interp, receiver, line, Written::Line)
}

/// `say([string])`: a line, the line end alone without an argument
/// (`r[oosockets.tcpsocket.lineout]`).
pub(crate) fn say(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let mut line = data_argument(interp, arg(args, 0))?;
    line.extend_from_slice(&connection(interp, receiver).borrow().line_end);
    begin_write(interp, receiver, line, Written::Line)
}

/// `charOut([string] [, position])` (`r[oosockets.tcpsocket.charout]`).
pub(crate) fn char_out(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    if arg(args, 1).is_some() {
        return Err(Raised::transient_positioning().into());
    }
    let Some(value) = arg(args, 0) else {
        return Ok(Some(interp.text(b"0")));
    };
    let bytes = address::text_argument(interp, value)?;
    if bytes.is_empty() {
        return Ok(Some(interp.text(b"0")));
    }
    begin_write(interp, receiver, bytes, Written::Chars)
}

/// Starts sending what was kept, then `written`'s own step.
/// `buffered` is the buffer's size `bufferOutput = .false` found.
fn begin_flush(
    interp: &mut Interp,
    receiver: ObjRef,
    written: Written,
    buffered: Option<usize>,
) -> Answered {
    let connection = connection(interp, receiver);
    let (closed, busy) = {
        let state = connection.borrow();
        (state.is_closed(), state.writes.busy)
    };
    if closed {
        if let Written::Close = written {
            connection.borrow_mut().status = Status::Unknown;
        }
        return closed_write(interp, receiver, &connection, written, 0);
    }
    if busy && matches!(written, Written::Close) {
        // A write under way sends what was kept: close does not wait for it.
        return close_lingering(interp, receiver, &connection);
    }
    if matches!(written, Written::Flush) && !busy {
        let state = connection.borrow();
        // What the transport holds is waited for as what was kept is
        // (`r[oosockets.tlssocket.held]`).
        let held = state
            .transport
            .as_ref()
            .is_some_and(Transport::holds_output);
        if state.kept.is_empty() && !held {
            drop(state);
            return Ok(Some(interp.text(b"READY:")));
        }
    }
    let deadline = connection.borrow().write_timeout.deadline(interp);
    let mut pending = Pending::new(Job::Write(written), deadline);
    pending.buffered = buffered;
    queue(interp, receiver, &connection, pending)
}

/// `flush` (`r[oosockets.tcpsocket.flush]`).
pub(crate) fn flush(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::Flush, None)
}

/// `shutdownOutput` (`r[oosockets.tcpsocket.shutdownoutput]`).
pub(crate) fn shutdown_output(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::ShutdownOutput, None)
}

/// `close` (`r[oosockets.tcpsocket.close]`).
pub(crate) fn close(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::Close, None)
}

/// `abort` (`r[oosockets.tcpsocket.abort]`).
pub(crate) fn abort(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let connection = connection(interp, receiver);
    let mut state = connection.borrow_mut();
    state.close_now(true);
    state.status = Status::Unknown;
    drop(state);
    Ok(Some(interp.text(b"READY:")))
}

/// `shutdownInput` (`r[oosockets.tcpsocket.shutdowninput]`).
pub(crate) fn shutdown_input(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let connection = connection(interp, receiver);
    if connection.borrow().is_closed() {
        let one = interp.text(b"1");
        return notready(interp, receiver, &connection, Status::Closed, one);
    }
    let mut state = connection.borrow_mut();
    state.input_shut = true;
    state.input.clear();
    state.start = 0;
    state.line_scan = Default::default();
    if let Some(Reading(reading)) = state.reading.take() {
        reading.end();
    }
    // A shut input is ready to read: the waiting `readable` calls answer.
    for Reading(readable) in state.readables.drain(..) {
        readable.end();
    }
    state.drain();
    drop(state);
    Ok(Some(interp.text(b"0")))
}

/// `chars` (`r[oosockets.tcpsocket.chars]`).
pub(crate) fn chars(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let connection = connection(interp, receiver);
    let count = {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            state.unread_when_closed()
        } else if state.input_shut {
            state.drain();
            0
        } else if state.read_under_way() {
            // What came before the read began is counted; what comes now is
            // the read's.
            state.unread().len().max(1)
        } else {
            state.fill_now(1);
            match state.arrived() {
                0 if state.end.is_some() => 0,
                0 => 1,
                count => count,
            }
        }
    };
    Ok(Some(interp.text(count.to_string().as_bytes())))
}

/// `lines([option])` (`r[oosockets.tcpsocket.chars]`).
pub(crate) fn lines(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let connection = connection(interp, receiver);
    let more = {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            state.unread_when_closed() > 0
        } else if state.input_shut {
            state.drain();
            false
        } else if state.read_under_way() {
            true
        } else {
            state.fill_now(1);
            state.arrived() > 0 || state.end.is_none()
        }
    };
    Ok(Some(interp.text(if more { b"1" } else { b"0" })))
}

/// `available` (`r[oosockets.tcpsocket.available]`).
pub(crate) fn available(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let connection = connection(interp, receiver);
    let count = {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            state.unread_when_closed()
        } else if state.input_shut || state.read_under_way() {
            state.drain();
            0
        } else {
            state.fill_now(1);
            state.arrived()
        }
    };
    Ok(Some(interp.text(count.to_string().as_bytes())))
}

/// `enterRead`, a private method: holds the read gate as a read under way
/// does, waiting its turn behind the reads before it, until `leaveRead`. The
/// argument, who holds it, is not looked at
/// (`r[oosockets.tcpsocket.private]`).
pub(crate) fn enter_read(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let connection = connection(interp, receiver);
    let mut state = connection.borrow_mut();
    if state.is_closed() {
        return Ok(None);
    }
    match state.reads.enter() {
        None => {
            state.holding = true;
            Ok(None)
        }
        Some(mark) => {
            drop(state);
            let held = Arc::clone(&mark);
            wait::park(
                interp,
                wait::Wait {
                    polls: Vec::new(),
                    deadline: None,
                    mark,
                    kept: receiver,
                },
                Box::new(held),
                resume_enter_read,
            )
        }
    }
}

/// The read gate came to a waiting `enterRead` (its mark was set), or the
/// wait ended otherwise.
fn resume_enter_read(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(mark) = held.downcast::<Arc<EndMark>>() else {
        return Err(Loud::scheduler_inconsistency("an enterRead resumed with another wait").into());
    };
    let connection = connection(interp, receiver);
    let mut state = connection.borrow_mut();
    if state.is_closed() {
        return Ok(if ended.halted {
            Some(ObjRef::NIL)
        } else {
            None
        });
    }
    if !ended.marked {
        state.reads.forget(&mark);
        return Ok(Some(ObjRef::NIL));
    }
    if ended.halted {
        state.reads.leave();
        return Ok(Some(ObjRef::NIL));
    }
    state.holding = true;
    Ok(None)
}

/// `leaveRead`, a private method: ends the hold `enterRead` took
/// (`r[oosockets.tcpsocket.private]`).
pub(crate) fn leave_read(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 1)?;
    let connection = connection(interp, receiver);
    let mut state = connection.borrow_mut();
    if std::mem::take(&mut state.holding) && !state.is_closed() {
        state.reads.leave();
    }
    Ok(None)
}

/// `readable([timeout] [, mode])`: `select` of this socket alone
/// (`r[oosockets.tcpsocket.readable]`).
pub(crate) fn readable(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    let mode = select::mode_argument(interp, arg(args, 1))?;
    select::readable(interp, receiver, arg(args, 0), mode)
}

/// `description` (`r[oosockets.tcpsocket.description]`).
pub(crate) fn description(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = connection(interp, receiver).borrow().status.description();
    Ok(Some(interp.text(text.as_bytes())))
}

/// `failure`: why the last read or write that raised `NOTREADY` could not
/// go on, as the items of a `SYNTAX` condition's `ADDITIONAL`, or `.nil`
/// where none has (`r[oosockets.tcpsocket.failure]`).
pub(crate) fn failure(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let items = {
        let connection = connection(interp, receiver);
        let connection = connection.borrow();
        let Some(failure) = &connection.failure else {
            return Ok(Some(ObjRef::NIL));
        };
        let (hosts, port) = connection.subject();
        error::items(
            failure,
            Subject {
                hosts: &hosts,
                port: port.as_deref(),
            },
        )
    };
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(items.len());
    for item in items {
        let value = interp.text_built(item);
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    Ok(Some(array))
}

/// `state` (`r[oosockets.tcpsocket.description]`).
pub(crate) fn state(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let text = connection(interp, receiver).borrow().status.description();
    let word = text.split(':').next().unwrap_or_default().to_owned();
    Ok(Some(interp.text(word.as_bytes())))
}

/// `string` (`r[oosockets.tcpsocket.string]`).
pub(crate) fn string(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let shown = connection(interp, receiver).borrow().shown.clone();
    Ok(Some(interp.text_built(shown)))
}

/// The address and port of one end of the connection, `("", 0)` once
/// closed (`r[oosockets.tcpsocket.addresses]`).
fn end_of(connection: &Shared, remote: bool) -> (Vec<u8>, u16) {
    let state = connection.borrow();
    let Some(transport) = state.transport.as_ref() else {
        return (Vec::new(), 0);
    };
    if let Kind::Unix { path, client } = &state.kind {
        // The path is the server's: a client's peer, an accepted socket's
        // own end.
        return if remote == *client {
            (path.clone(), 0)
        } else {
            (Vec::new(), 0)
        };
    }
    let found = if remote {
        transport.peer()
    } else {
        transport.local()
    };
    match found.and_then(|address| std::net::SocketAddr::try_from(address).ok()) {
        Some(address) => (
            Address::of_socket(&address).text().into_bytes(),
            address.port(),
        ),
        None => (Vec::new(), 0),
    }
}

/// `localAddress`.
pub(crate) fn local_address(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let (address, _) = end_of(&connection(interp, receiver), false);
    Ok(Some(interp.text_built(address)))
}

/// The system's sockets of `receiver`: its connection's, none once closed.
fn socket_ids(interp: &Interp, receiver: ObjRef) -> Vec<SocketId> {
    connection(interp, receiver)
        .borrow()
        .transport
        .as_ref()
        .map(|transport| vec![super::transport::raw(transport.socket())])
        .unwrap_or_default()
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

/// `localPort`.
pub(crate) fn local_port(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let (_, port) = end_of(&connection(interp, receiver), false);
    Ok(Some(interp.text(port.to_string().as_bytes())))
}

/// `remoteAddress`.
pub(crate) fn remote_address(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let (address, _) = end_of(&connection(interp, receiver), true);
    Ok(Some(interp.text_built(address)))
}

/// `remotePort`.
pub(crate) fn remote_port(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let (_, port) = end_of(&connection(interp, receiver), true);
    Ok(Some(interp.text(port.to_string().as_bytes())))
}

/// `path`: the server's path of a Unix domain socket.
pub(crate) fn path(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let path = match &connection(interp, receiver).borrow().kind {
        Kind::Unix { path, .. } => path.clone(),
        Kind::Tcp => Vec::new(),
    };
    Ok(Some(interp.text_built(path)))
}

/// `lineEnd`.
pub(crate) fn line_end(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let end = connection(interp, receiver).borrow().line_end.clone();
    Ok(Some(interp.text_built(end)))
}

/// `lineEnd=`.
pub(crate) fn set_line_end(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let end = data_argument(interp, arg(args, 0))?;
    connection(interp, receiver).borrow_mut().line_end = end;
    Ok(None)
}

/// `bufferOutput`.
pub(crate) fn buffer_output(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let on = connection(interp, receiver).borrow().buffer.is_some();
    Ok(Some(boolean(interp, on)))
}

/// `bufferOutput=` (`r[oosockets.tcpsocket.bufferoutput]`): `.false` sends
/// what was kept and keeps nothing more.
pub(crate) fn set_buffer_output(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let value = arg(args, 0).unwrap_or(ObjRef::NIL);
    let (number, text) = whole_argument(interp, value)?;
    let size = match (text.as_slice(), number) {
        (b"1", _) => Some(DEFAULT_BUFFER),
        (b"0", _) => None,
        (_, Some(count)) if count > 0 => usize::try_from(count).ok(),
        _ => None,
    };
    // Any other value, `.nil` as well (`r[oosockets.tcpsocket.bufferoutput.nil]`).
    if size.is_none() && text.as_slice() != b"0" {
        let mut found =
            b"must be .true, .false or a positive whole number of bytes; found ".to_vec();
        found.extend_from_slice(&text);
        return Err(Raised::syntax(88, 917, vec![b"bufferOutput".to_vec(), found]).into());
    }
    let connection = connection(interp, receiver);
    let buffered = std::mem::replace(&mut connection.borrow_mut().buffer, size);
    if size.is_none() && !connection.borrow().kept.is_empty() {
        begin_flush(interp, receiver, Written::Flush, buffered)?;
    }
    Ok(None)
}

fn timeout_value(interp: &mut Interp, timeout: &Timeout) -> ObjRef {
    match &timeout.text {
        Some(text) => interp.text(text),
        None => ObjRef::NIL,
    }
}

/// A timeout attribute's new value: `.nil` or seconds, not negative.
fn timeout_setting(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    name: &str,
) -> Result<Timeout, Failure> {
    check_count(args, 1, 1)?;
    let value = arg(args, 0).unwrap_or(ObjRef::NIL);
    if value == ObjRef::NIL {
        return Ok(Timeout::default());
    }
    let limit = wait::seconds(interp, value, name)?;
    let text = address::text_argument(interp, value)?;
    Ok(Timeout {
        text: Some(text),
        limit,
    })
}

/// `readTimeout` (`r[oosockets.tcpsocket.readtimeout]`).
pub(crate) fn read_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let timeout = connection(interp, receiver).borrow().read_timeout.clone();
    Ok(Some(timeout_value(interp, &timeout)))
}

/// `readTimeout=`.
pub(crate) fn set_read_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let timeout = timeout_setting(interp, args, "readTimeout")?;
    connection(interp, receiver).borrow_mut().read_timeout = timeout;
    Ok(None)
}

/// `writeTimeout` (`r[oosockets.tcpsocket.writetimeout]`).
pub(crate) fn write_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let timeout = connection(interp, receiver).borrow().write_timeout.clone();
    Ok(Some(timeout_value(interp, &timeout)))
}

/// `writeTimeout=`.
pub(crate) fn set_write_timeout(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    let timeout = timeout_setting(interp, args, "writeTimeout")?;
    connection(interp, receiver).borrow_mut().write_timeout = timeout;
    Ok(None)
}

// --- What a socket without TLS answers -----------------------------------------------

#[cfg(test)]
mod tests;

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
use correxxt_core::{Body, ExtensionFields, ExtensionState, NativeState, ObjRef};
use rustix::event::PollFlags;

use super::address::{self, Address};
use super::error::NetError;
use super::transport::{READ_PIECE, Transport, WOULD_BLOCK};
use super::wait::{self, EndMark, Ended, Limit};
use crate::builtin::rxsock_sys::PollRequest;
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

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
    #[cfg_attr(
        not(unix),
        expect(dead_code, reason = "Unix domain sockets are Unix's")
    )]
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
    /// A write on a socket this program closed.
    Closed,
    /// A failure: the error's name and words.
    Error(String),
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
            Status::Error(error) => format!("ERROR:{error}"),
            Status::Unknown => "UNKNOWN:".to_owned(),
        }
    }

    /// The failure of a call that set `errno`, as a description shows it.
    fn os(errno: i32) -> Status {
        let error = NetError::os(errno);
        Status::Error(format!("{} {}", error.name, error.what))
    }
}

/// How the transport's end of input stands, as far as reads have found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The peer closed its end.
    Eof,
    /// The connection failed with this `errno`.
    Failed(i32),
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
    /// The marks of the `readable` calls waiting to read, which a shut input
    /// ends.
    readables: Vec<Reading>,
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
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.transport.is_none()
    }

    fn unread(&self) -> &[u8] {
        &self.input[self.start..]
    }

    /// Drops the first `count` unread bytes.
    fn consume(&mut self, count: usize) {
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
                    }
                }
                Err(WOULD_BLOCK) => return if took { Os::Took } else { Os::Nothing },
                Err(errno) => {
                    self.end = Some(End::Failed(errno));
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
        match self.end {
            Some(End::Failed(errno)) => Status::os(errno),
            _ => Status::Eof,
        }
    }

    /// Closes the connection: ends every wait on it, and drops what is kept.
    fn close_now(&mut self, abort: bool) {
        if let Some(transport) = self.transport.take() {
            if abort {
                transport.abort();
            } else {
                transport.close();
            }
        }
        self.reads.close();
        self.writes.close();
        if let Some(Reading(reading)) = self.reading.take() {
            reading.end();
        }
        for Reading(readable) in self.readables.drain(..) {
            readable.end();
        }
        self.kept.clear();
        self.input.clear();
        self.start = 0;
    }
}

/// How a try to take in bytes went.
enum Os {
    Took,
    Nothing,
    Ended,
}

/// The native state of a `TCPSocket` object.
#[derive(Clone, Debug)]
struct Held(Shared);

impl ExtensionFields for Held {
    fn clone_fields(&self) -> Box<dyn ExtensionFields> {
        Box::new(self.clone())
    }
}

/// The connection `receiver` is, or a closed one where it has none.
pub(crate) fn connection(interp: &Interp, receiver: ObjRef) -> Shared {
    let held = match interp.heap.get(receiver).map(|object| &object.body) {
        Some(Body::Instance {
            native: Some(native),
            ..
        }) => match &**native {
            NativeState::Extension(state) => state.downcast_ref::<Held>().cloned(),
            _ => None,
        },
        _ => None,
    };
    match held {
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
        return Err(Raised::receiver_kind(&interp.receiver_kind_name("TCPSocket")).into());
    };
    if native
        .as_deref()
        .is_some_and(|held| !matches!(held, NativeState::Extension(_)))
    {
        return Err(Raised::receiver_kind(&interp.receiver_kind_name("TCPSocket")).into());
    }
    *native = Some(Box::new(NativeState::Extension(ExtensionState::new(
        Box::new(Held(Rc::clone(&shared))),
    ))));
    Ok(shared)
}

// --- Arguments ---------------------------------------------------------------

/// 93.902 past `most` arguments, also for a method that takes none
/// (`r[oosockets.tcpsocket.deviation.223]`), 93.901 where fewer than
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
fn notready(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    status: Status,
    answer: ObjRef,
) -> Answered {
    let name = {
        let mut connection = connection.borrow_mut();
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

/// What `readable` asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Read,
    Line,
    Write,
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
                // What was not sent goes back before what was kept since.
                let rest = pending.sending.split_off(pending.sent);
                let later = std::mem::replace(&mut connection.kept, rest);
                connection.kept.extend_from_slice(&later);
                connection.writes.leave();
            }
        }
        Job::Write(_) => connection.writes.leave(),
    }
}

// --- Reads ------------------------------------------------------------------------

/// What `want` takes from the unread bytes, where they hold it.
fn take(connection: &mut Connection, want: Want) -> Option<Vec<u8>> {
    let unread = connection.unread();
    let (answer, used) = match want {
        Want::Line => {
            let at = unread.iter().position(|&byte| byte == b'\n')?;
            let mut line = &unread[..at];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            (line.to_vec(), at + 1)
        }
        Want::Chars(count) => {
            if unread.len() < count {
                return None;
            }
            (unread[..count].to_vec(), count)
        }
        Want::Some(most) | Want::Peek(most) => {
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
        let empty = interp.text(b"");
        return notready(interp, receiver, &connection, Status::Eof, empty);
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
    loop {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            // Closed while the read waited (`r[oosockets.tcpsocket.close.others]`,
            // `r[oosockets.tcpsocket.deviation.224]`).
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
        // Enough for the read to be answered, or one byte more than it has.
        let most = match want {
            Want::Chars(count) => count,
            _ => state.unread().len() + 1,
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
                Err(WOULD_BLOCK) => {}
                Err(errno) => {
                    pending.sending.clear();
                    pending.sent = 0;
                    leave(connection, &mut pending);
                    let empty = interp.text(b"");
                    return notready(interp, receiver, connection, Status::os(errno), empty);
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
        Written::ShutdownOutput => {
            let closed = Status::Error(format!(
                "{} socket is closed",
                NetError::os(super::transport::EBADF).name
            ));
            notready(interp, receiver, connection, closed, answer)
        }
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
        leave(connection, &mut pending);
        if let Written::Close = written {
            connection.borrow_mut().close_now(false);
            connection.borrow_mut().status = Status::Unknown;
        }
        return Ok(Some(ObjRef::NIL));
    }
    loop {
        let mut state = connection.borrow_mut();
        if state.is_closed() {
            drop(state);
            return closed_write(interp, receiver, connection, written, pending.own);
        }
        state.drain();
        if pending.sent >= pending.sending.len() {
            drop(state);
            return finish_write(interp, receiver, connection, pending, written);
        }
        let Some(transport) = state.transport.as_mut() else {
            continue;
        };
        match transport.send(&pending.sending[pending.sent..]) {
            Ok(count) => {
                pending.sent += count;
                continue;
            }
            Err(WOULD_BLOCK) => {}
            Err(errno) => {
                drop(state);
                leave(connection, &mut pending);
                return failed_write(
                    interp,
                    receiver,
                    connection,
                    &pending,
                    written,
                    Status::os(errno),
                );
            }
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
                Some(Err(errno)) => {
                    let one = interp.text(b"1");
                    notready(interp, receiver, connection, Status::os(errno), one)
                }
                None => closed_write(interp, receiver, connection, written, 0),
            }
        }
        Written::Close => {
            let mut state = connection.borrow_mut();
            state.close_now(false);
            state.status = Status::Unknown;
            drop(state);
            Ok(Some(interp.text(b"READY:")))
        }
    }
}

// --- readable --------------------------------------------------------------------

/// How often `readable` looks again while a read under way holds the
/// socket's input.
const READ_UNDER_WAY_RECHECK: Duration = Duration::from_millis(50);

/// Whether `mode` is ready now; `None` where only a wait can tell.
fn ready_now(state: &mut Connection, mode: Mode) -> Option<bool> {
    if state.is_closed() {
        return Some(true);
    }
    state.drain();
    match mode {
        Mode::Write => None,
        Mode::Read | Mode::Line => {
            if state.input_shut {
                return Some(true);
            }
            if state.reads.busy {
                return Some(false);
            }
            let answers = |state: &Connection| {
                state.end.is_some()
                    || match mode {
                        Mode::Line => state.unread().contains(&b'\n'),
                        _ => !state.unread().is_empty(),
                    }
            };
            if answers(state) {
                return Some(true);
            }
            state.fill_now(state.unread().len() + 1);
            answers(state).then_some(true)
        }
    }
}

/// A `readable` that waits: what it asks, and when the call's time runs
/// out.
struct Readable {
    mode: Mode,
    limit: Option<Instant>,
    /// The mark of its wait to read, which a shut input ends.
    mark: Option<Arc<EndMark>>,
}

/// `readable`'s answer now, or its wait.
fn readable_step(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    readable: Readable,
) -> Answered {
    let mode = readable.mode;
    let (now, polls, busy) = {
        let mut state = connection.borrow_mut();
        let now = ready_now(&mut state, mode);
        let polls = state.transport.as_ref().map(|transport| {
            let interest = match mode {
                Mode::Write => transport.write_interest(),
                Mode::Read | Mode::Line => transport.read_interest(),
            };
            vec![(transport.id(), interest)]
        });
        (now, polls, state.reads.busy)
    };
    if now == Some(true) {
        return Ok(Some(boolean(interp, true)));
    }
    let Some(polls) = polls else {
        return Ok(Some(boolean(interp, true)));
    };
    if mode == Mode::Write
        && let Ok((_, revents)) =
            crate::builtin::rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None)
        && revents
            .first()
            .is_some_and(|revents| crate::builtin::rxsock::answers(PollFlags::OUT, *revents))
    {
        return Ok(Some(boolean(interp, true)));
    }
    let at = interp.now();
    if readable.limit.is_some_and(|limit| at >= limit) {
        return Ok(Some(boolean(interp, false)));
    }
    // While a read is under way, what comes is that read's: look again
    // after a while, or once the call's time is up.
    let (polls, until, mark) = if busy && mode != Mode::Write {
        let recheck = at + READ_UNDER_WAY_RECHECK;
        let until = readable.limit.map_or(recheck, |limit| limit.min(recheck));
        (Vec::new(), Some(until), EndMark::unregistered())
    } else {
        let mark = crate::builtin::rxsock::mark_parked(&polls);
        (polls, readable.limit, mark)
    };
    let mut readable = readable;
    if mode != Mode::Write {
        connection
            .borrow_mut()
            .readables
            .push(Reading(Arc::clone(&mark)));
        readable.mark = Some(Arc::clone(&mark));
    }
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline: until,
            mark,
            kept: receiver,
        },
        Box::new(readable),
        resume_readable,
    )
}

fn resume_readable(interp: &mut Interp, receiver: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(readable) = held.downcast::<Readable>() else {
        return Err(Loud::scheduler_inconsistency("a readable resumed with another wait").into());
    };
    let mut readable = *readable;
    let connection = connection(interp, receiver);
    if let Some(mark) = readable.mark.take() {
        connection
            .borrow_mut()
            .readables
            .retain(|Reading(waiting)| !Arc::ptr_eq(waiting, &mark));
    }
    if ended.halted {
        return Ok(Some(ObjRef::NIL));
    }
    readable_step(interp, receiver, &connection, readable)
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
fn begin_flush(interp: &mut Interp, receiver: ObjRef, written: Written) -> Answered {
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
        let mut state = connection.borrow_mut();
        state.close_now(false);
        state.status = Status::Unknown;
        drop(state);
        return Ok(Some(interp.text(b"READY:")));
    }
    if matches!(written, Written::Flush) && connection.borrow().kept.is_empty() && !busy {
        return Ok(Some(interp.text(b"READY:")));
    }
    let deadline = connection.borrow().write_timeout.deadline(interp);
    queue(
        interp,
        receiver,
        &connection,
        Pending::new(Job::Write(written), deadline),
    )
}

/// `flush` (`r[oosockets.tcpsocket.flush]`).
pub(crate) fn flush(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::Flush)
}

/// `shutdownOutput` (`r[oosockets.tcpsocket.shutdownoutput]`).
pub(crate) fn shutdown_output(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::ShutdownOutput)
}

/// `close` (`r[oosockets.tcpsocket.close]`).
pub(crate) fn close(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    begin_flush(interp, receiver, Written::Close)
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
        if state.is_closed() || state.input_shut {
            state.drain();
            0
        } else if state.reads.busy {
            1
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
        if state.is_closed() || state.input_shut {
            state.drain();
            false
        } else if state.reads.busy {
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
        if state.is_closed() || state.input_shut || state.reads.busy {
            state.drain();
            0
        } else {
            state.fill_now(1);
            state.arrived()
        }
    };
    Ok(Some(interp.text(count.to_string().as_bytes())))
}

/// `readable([timeout] [, mode])` (`r[oosockets.tcpsocket.readable]`).
pub(crate) fn readable(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    let limit = wait::timeout_argument(interp, arg(args, 0), "timeout")?.unwrap_or(None);
    let mode = match arg(args, 1) {
        None => Mode::Read,
        Some(value) => {
            let text = address::text_argument(interp, value)?;
            match text.to_ascii_uppercase().as_slice() {
                b"R" => Mode::Read,
                b"L" => Mode::Line,
                b"W" => Mode::Write,
                _ => {
                    return Err(Raised::syntax(
                        88,
                        916,
                        vec![b"mode".to_vec(), b"\"R\", \"L\", \"W\"".to_vec(), text],
                    )
                    .into());
                }
            }
        }
    };
    let connection = connection(interp, receiver);
    let limit = wait::deadline(interp, limit);
    readable_step(
        interp,
        receiver,
        &connection,
        Readable {
            mode,
            limit,
            mark: None,
        },
    )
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
    // Any other value, `.nil` as well (`r[oosockets.tcpsocket.deviation.225]`).
    if size.is_none() && text.as_slice() != b"0" {
        let mut found =
            b"must be .true, .false or a positive whole number of bytes; found ".to_vec();
        found.extend_from_slice(&text);
        return Err(Raised::syntax(88, 917, vec![b"bufferOutput".to_vec(), found]).into());
    }
    let connection = connection(interp, receiver);
    connection.borrow_mut().buffer = size;
    if size.is_none() && !connection.borrow().kept.is_empty() {
        begin_flush(interp, receiver, Written::Flush)?;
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

/// `secure`: `.false` on a connection without TLS
/// (`r[oosockets.tcpsocket.plain]`).
pub(crate) fn secure(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    Ok(Some(boolean(interp, false)))
}

/// `protocol`, `cipher`, `applicationProtocol` and `serverName`: the null
/// string without TLS.
pub(crate) fn no_tls_text(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    Ok(Some(interp.text(b"")))
}

/// `peerCertificate`: `.nil` without TLS.
pub(crate) fn no_certificate(
    _interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    Ok(Some(ObjRef::NIL))
}

/// `peerCertificates` and `acceptedIssuers`: a new empty `Array` without
/// TLS.
pub(crate) fn no_certificates(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    Ok(Some(interp.new_array(&[])))
}

#[cfg(test)]
mod tests;

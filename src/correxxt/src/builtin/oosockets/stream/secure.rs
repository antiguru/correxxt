//! TLS on a stream socket: the handshake one call makes, `startTLS` and
//! `startTLSServer`, and the methods that answer what a handshake agreed on
//! (`spec/src/oosockets/tlssocket.md`, `tlsserversocket.md`).
//!
//! A call that makes the handshake holds both of the stream's gates while it
//! does, so that no read or write of another activity runs beside it, and
//! waits as reads do: parked on what the session waits for, until its
//! deadline, a halt, or a close from another activity. Where the system
//! verifies the server's certificate, the session is lent to a thread of a
//! bounded pool to process what came, and the call waits for the thread.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;
use rustix::event::PollFlags;
use rustls_pki_types::ServerName;

use super::{
    Answered, Connection, Reading, Shared, Status, arg, check_count, connection, notready,
};
use crate::builtin::oosockets::certificate;
use crate::builtin::oosockets::error::{self, Kind, Layer, NetError, Place, Subject};
use crate::builtin::oosockets::secured::{self, Secured, SharedFacts};
use crate::builtin::oosockets::tls::config::{self, Client};
use crate::builtin::oosockets::tls::settings::Settings;
use crate::builtin::oosockets::tls::x509;
use crate::builtin::oosockets::tlsoptions;
use crate::builtin::oosockets::transport::{Fault, Transport};
use crate::builtin::oosockets::wait::{self, EndMark, Ended};
use crate::builtin::rxsock_sys::PollRequest;
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// The pool variable that keeps the `Certificate` objects of the other
/// end's certificates, so that `peerCertificate` answers the same object
/// each time (`r[oosockets.tlssocket.peercertificate]`).
const CERTIFICATES: &[u8] = b"PEERCERTIFICATES";

mod workers;

// --- Options --------------------------------------------------------------------

/// 88.914 for options that are not a `TLSOptions`.
fn not_options() -> Failure {
    Raised::syntax(88, 914, vec![b"options".to_vec(), b"TLSOptions".to_vec()]).into()
}

/// The settings of a client's `options`: the defaults where it is omitted
/// or `.nil` (`r[oosockets.tlssocket.new]`).
pub(crate) fn client_settings(
    interp: &Interp,
    options: Option<ObjRef>,
) -> Result<Settings, Failure> {
    match options {
        None => Ok(Settings::default()),
        Some(value) if value == ObjRef::NIL => Ok(Settings::default()),
        Some(value) => tlsoptions::settings(interp, value).ok_or_else(not_options),
    }
}

/// A client's configuration of `settings`, and whether the system verifies
/// the server's certificate, which happens off the baton.
pub(crate) fn client_config(settings: &Settings) -> Result<(Client, bool), Failure> {
    let system = settings.trusted.is_empty();
    match config::client(settings) {
        Ok(client) => Ok((client, system)),
        // The words are the package's own (`r[oosockets.tlssocket.new]`).
        Err(_) if system => Err(error::raise_tls(
            b"cannot use the system's trusted certificates".to_vec(),
        )),
        Err(_) => Err(error::raise_tls(b"cannot make a TLS client".to_vec())),
    }
}

/// A server's configuration of `options`, which `who` makes: refused as
/// `TLSOptions` that cannot make a server are (`r[oosockets.tlsoptions.server]`).
pub(crate) fn server_config(
    interp: &Interp,
    options: Option<ObjRef>,
    who: &str,
) -> Result<Arc<rustls::ServerConfig>, Failure> {
    let settings = options
        .and_then(|value| tlsoptions::settings(interp, value))
        .ok_or_else(not_options)?;
    match config::server(&settings) {
        Ok(config) => Ok(config),
        Err(config::ServerError::Refused(refusal)) => Err(refusal.failure(who)),
        Err(config::ServerError::Tls(_)) => {
            Err(error::raise_tls(b"cannot make a TLS server".to_vec()))
        }
    }
}

/// The name a client asks for and verifies the certificate by: `name`
/// without a dot at its end, an address or a host name
/// (`r[oosockets.tlssocket.name]`).
pub(crate) fn server_name(name: &[u8]) -> Option<ServerName<'static>> {
    let name = name.strip_suffix(b".").unwrap_or(name);
    let text = std::str::from_utf8(name).ok()?;
    let bare = text
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
        .unwrap_or(text);
    if let Ok(address) = bare.parse::<std::net::IpAddr>() {
        return Some(ServerName::IpAddress(address.into()));
    }
    ServerName::try_from(text.to_owned()).ok()
}

/// Refuses a name that no certificate can be checked for, before anything is
/// done with it: 88.908 for the null string, 88.917 for one with a NUL
/// (`r[oosockets.tlssocket.name.refused]`).
pub(crate) fn check_name(name: &[u8]) -> Result<(), Failure> {
    if name.is_empty() {
        return Err(Raised::syntax(88, 908, vec![b"host".to_vec()]).into());
    }
    if name.contains(&0) {
        return Err(Raised::syntax(
            88,
            917,
            vec![b"host".to_vec(), b"must not contain a NUL".to_vec()],
        )
        .into());
    }
    Ok(())
}

/// The failure of a name that is no host name or address.
pub(crate) fn not_a_name(subject: Subject<'_>) -> Failure {
    let error = NetError {
        what: "not a host name or address".to_owned(),
        name: String::new(),
        number: 0,
        text: String::new(),
        place: Place::Tls,
        kind: Kind::Other,
    };
    error::raise(Layer::Tls, &error, subject)
}

// --- The handshake -----------------------------------------------------------------

/// What a method answers of what the handshake agreed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Info {
    Protocol,
    Cipher,
    ApplicationProtocol,
    ServerName,
    PeerCertificate,
    PeerCertificates,
    AcceptedIssuers,
}

/// What TLS starts with, once the call holds the gates.
enum Starting {
    Client {
        client: Client,
        /// `None` for a name that is no host name or address.
        name: Option<ServerName<'static>>,
        off_baton: bool,
    },
    Server(Arc<rustls::ServerConfig>),
}

/// Why a call makes the handshake.
enum Purpose {
    /// `TLSSocket~new`: its socket is closed where it fails.
    Connect,
    /// `startTLS`, `startTLSServer`: as `Connect`, and TLS is started first.
    Start(Option<Starting>),
    /// A method on an accepted socket that answers what the handshake agreed
    /// on: `NOTREADY` where it fails.
    Answer(Info),
}

/// The session of a handshake lent to a thread, and what its processing
/// answered, once it has.
type Lent = Arc<Mutex<Option<(rustls::Connection, Processed)>>>;

/// What processing a session's messages answered.
type Processed = Result<rustls::IoState, rustls::Error>;

/// A handshake one call makes.
struct Shake {
    purpose: Purpose,
    deadline: Option<Instant>,
    /// The mark the call waits on for a gate.
    queued: Option<Arc<EndMark>>,
    reads: bool,
    writes: bool,
    /// The session lent to a thread, and the mark the thread ends.
    lent: Option<(Lent, Arc<EndMark>)>,
    /// The host a failure names, where it is not the connection's: the
    /// name `startTLS` was given (`r[oosockets.tlssocket.starttls]`).
    host: Option<Vec<u8>>,
}

/// Why a handshake one call makes failed.
enum Why {
    Fault(Fault),
    Timeout,
    Closed,
    /// TLS cannot start on the connection, in these words; the socket is
    /// closed where `close` says.
    Refused(&'static str, bool),
    /// TLS cannot start on a socket whose input is shut: the socket refuses,
    /// and stays as it was (`r[oosockets.tlssocket.starttls]`).
    InputShut,
}

/// Makes the handshake of `connection` for `TLSSocket~new`, until
/// `deadline`.
pub(crate) fn connect(
    interp: &mut Interp,
    receiver: ObjRef,
    connection: &Shared,
    deadline: Option<Instant>,
) -> Answered {
    let shake = Shake::new(Purpose::Connect, deadline);
    step(interp, (receiver, ObjRef::NIL), connection, shake, None)
}

impl Shake {
    fn new(purpose: Purpose, deadline: Option<Instant>) -> Shake {
        Shake {
            purpose,
            deadline,
            queued: None,
            reads: false,
            writes: false,
            lent: None,
            host: None,
        }
    }
}

/// The receiver of the call that makes a handshake, and the scope of the
/// method that answers what it agreed on (`.nil` for the others).
type Caller = (ObjRef, ObjRef);

fn park(
    interp: &mut Interp,
    (receiver, scope): Caller,
    polls: Vec<PollRequest>,
    mark: Arc<EndMark>,
    shake: Shake,
) -> Answered {
    let deadline = shake.deadline;
    let kept = if scope == ObjRef::NIL {
        receiver
    } else {
        let kept = interp.new_array(&[Some(receiver), Some(scope)]);
        interp.roots.activity_mut().push_temp(kept);
        kept
    };
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline,
            mark,
            kept,
        },
        Box::new(shake),
        resume,
    )
}

fn resume(interp: &mut Interp, kept: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(shake) = held.downcast::<Shake>() else {
        return Err(
            Loud::scheduler_inconsistency("a TLS handshake resumed with another wait").into(),
        );
    };
    let caller = match interp.array_slots(kept) {
        Some([Some(receiver), Some(scope)]) => (*receiver, *scope),
        _ => (kept, ObjRef::NIL),
    };
    let connection = connection(interp, caller.0);
    step(interp, caller, &connection, *shake, Some(ended))
}

/// Goes on with the handshake after its wait `ended` (or at its start).
fn step(
    interp: &mut Interp,
    caller: Caller,
    connection: &Shared,
    mut shake: Shake,
    ended: Option<Ended>,
) -> Answered {
    let halted = ended.is_some_and(|ended| ended.halted);
    if let Some(mark) = shake.queued.take()
        && !connection.borrow().is_closed()
    {
        let handed = mark.ended();
        {
            let mut state = connection.borrow_mut();
            let gate = if shake.reads {
                &mut state.writes
            } else {
                &mut state.reads
            };
            if handed {
                if shake.reads {
                    shake.writes = true;
                } else {
                    shake.reads = true;
                }
            } else {
                gate.forget(&mark);
            }
        }
        if !handed && !halted {
            return failed(interp, caller, connection, shake, Why::Timeout);
        }
    }
    if halted {
        return halt(connection, shake);
    }
    loop {
        let mut state = connection.borrow_mut();
        state.reading = None;
        if state.is_closed() {
            drop(state);
            return failed(interp, caller, connection, shake, Why::Closed);
        }
        if !shake.reads {
            match state.reads.enter() {
                None => shake.reads = true,
                Some(mark) => {
                    shake.queued = Some(Arc::clone(&mark));
                    drop(state);
                    return park(interp, caller, Vec::new(), mark, shake);
                }
            }
        }
        if !shake.writes {
            match state.writes.enter() {
                None => shake.writes = true,
                Some(mark) => {
                    shake.queued = Some(Arc::clone(&mark));
                    drop(state);
                    return park(interp, caller, Vec::new(), mark, shake);
                }
            }
        }
        if let Purpose::Start(starting) = &mut shake.purpose
            && let Some(starting) = starting.take()
            && let Err(why) = start(&mut state, starting)
        {
            drop(state);
            return failed(interp, caller, connection, shake, why);
        }
        let id = state.transport.as_ref().map(Transport::id);
        let Some(secured) = state.transport.as_mut().and_then(Transport::secured) else {
            // A plain connection has no handshake to make.
            drop(state);
            return done(interp, caller, connection, shake);
        };
        if let Some((lent, mark)) = shake.lent.take() {
            // Read before the slot: a thread answers before it ends the mark.
            let thread_ended = mark.ended();
            let back = lent.lock().unwrap_or_else(PoisonError::into_inner).take();
            match back {
                Some((session, processed)) => {
                    if let Err(fault) = secured.give_back(session, processed) {
                        drop(state);
                        return failed(interp, caller, connection, shake, Why::Fault(fault));
                    }
                }
                // The thread ended without an answer: its job panicked.
                None if thread_ended => {
                    drop(state);
                    return failed(interp, caller, connection, shake, no_thread());
                }
                None => shake.lent = Some((lent, mark)),
            }
        }
        if shake.lent.is_none() {
            if let Some(failure) = secured.failure() {
                let fault = Fault::Tls(failure.clone());
                drop(state);
                return failed(interp, caller, connection, shake, Why::Fault(fault));
            }
            if !secured.handshaking() {
                drop(state);
                return done(interp, caller, connection, shake);
            }
            if secured.off_baton {
                match secured.lend() {
                    Err(fault) => {
                        drop(state);
                        return failed(interp, caller, connection, shake, Why::Fault(fault));
                    }
                    Ok(Some(session)) => match lend(session) {
                        Some(lent) => {
                            shake.lent = Some(lent);
                        }
                        // The system's verifier never runs on the baton:
                        // with no thread for it, the handshake fails.
                        None => {
                            drop(state);
                            return failed(interp, caller, connection, shake, no_thread());
                        }
                    },
                    Ok(None) => {}
                }
            } else {
                match secured.exchange() {
                    Err(fault) => {
                        drop(state);
                        return failed(interp, caller, connection, shake, Why::Fault(fault));
                    }
                    Ok(_) if !secured.handshaking() => continue,
                    Ok(_) => {}
                }
            }
        }
        if shake
            .deadline
            .is_some_and(|deadline| interp.now() >= deadline)
        {
            drop(state);
            return failed(interp, caller, connection, shake, Why::Timeout);
        }
        let (polls, mark) = match (&shake.lent, id) {
            // Woken by the thread, or by a close.
            (Some((_, mark)), _) => (Vec::new(), Arc::clone(mark)),
            (None, Some(id)) => {
                let polls = vec![(id, secured.read_interest() | PollFlags::IN)];
                let mark = crate::builtin::rxsock::mark_parked(&polls);
                (polls, mark)
            }
            (None, None) => (Vec::new(), EndMark::unregistered()),
        };
        state.reading = Some(Reading(Arc::clone(&mark)));
        drop(state);
        return park(interp, caller, polls, mark, shake);
    }
}

/// Starts TLS on `state`'s plain connection: refused where its input is
/// shut, where it already speaks TLS, and where bytes came that no `peek`
/// has seen (`r[oosockets.tlssocket.starttls.before]`).
fn start(state: &mut Connection, starting: Starting) -> Result<(), Why> {
    if state.input_shut {
        return Err(Why::InputShut);
    }
    if state.tls.is_some() {
        return Err(Why::Refused(
            "TLS has already started on this connection",
            false,
        ));
    }
    if let Starting::Client { name: None, .. } = starting {
        // A name that is no host name or address starts no handshake
        // (`r[oosockets.tlssocket.deviation.251]`).
        return Err(Why::Refused("not a host name or address", true));
    }
    let server = matches!(starting, Starting::Server(_));
    if !server {
        // A server says nothing before the client's first message: what has
        // come is not the server's TLS.
        state.fill_now(usize::MAX);
    }
    if state.unread().len() > state.peeked || state.end.is_some() && !state.unread().is_empty() {
        // Bytes in clear that came after the request to start TLS could be
        // read as if TLS had protected them: the connection is dropped.
        return Err(Why::Refused("data arrived before the TLS handshake", true));
    }
    if let Some(super::End::Failed(fault)) = &state.end {
        return Err(Why::Fault(fault.clone()));
    }
    let Some(Transport::Plain(_)) = state.transport.as_ref() else {
        return Err(Why::Closed);
    };
    let Some(transport) = state.transport.take() else {
        return Err(Why::Closed);
    };
    let socket = transport.into_socket();
    // What a peek saw is the client's first message: it goes to the session.
    let early = state.unread().to_vec();
    let count = early.len();
    state.consume(count);
    let made = match starting {
        Starting::Client {
            client,
            name: Some(name),
            off_baton,
        } => Secured::client(socket, client, name, off_baton),
        Starting::Client { name: None, .. } => return Err(Why::Closed),
        Starting::Server(config) => Secured::server(socket, config, early),
    };
    match made {
        Ok((secured, facts)) => {
            state.transport = Some(Transport::Tls(Box::new(secured)));
            state.tls = Some(facts);
            state.layer = Layer::Tls;
            Ok(())
        }
        Err(_) => Err(Why::Refused("cannot start TLS", true)),
    }
}

/// Lends `session` to a thread of the pool that processes what it has taken
/// in: the slot its answer comes in and the mark that thread ends, or `None`
/// where no thread can run it. A handshake given up before the thread takes
/// the session is not processed.
fn lend(session: rustls::Connection) -> Option<(Lent, Arc<EndMark>)> {
    let lent: Lent = Arc::new(Mutex::from(None));
    let mark = EndMark::unregistered();
    let (slot, ended) = (Arc::downgrade(&lent), Arc::clone(&mark));
    let job = Box::new(move || {
        // The wait ends however the job ends, a panic included.
        let _ending = Ending(ended);
        if slot.strong_count() == 0 {
            return;
        }
        let mut session = session;
        let processed = session.process_new_packets();
        #[cfg(test)]
        PROCESSED_OFF_BATON.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(slot) = slot.upgrade() {
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((session, processed));
        }
    });
    workers::run(job).ok().map(|()| (lent, mark))
}

/// How many times a thread of the pool processed a lent session's messages.
#[cfg(test)]
pub(crate) static PROCESSED_OFF_BATON: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Ends the wait for a lent session when dropped.
struct Ending(Arc<EndMark>);

impl Drop for Ending {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// The failure of a handshake whose server's certificate no thread can
/// verify (`r[oosockets.tlssocket.errors]`).
fn no_thread() -> Why {
    Why::Refused("no thread can verify the server's certificate", true)
}

/// Leaves the gates the handshake holds, and its wait's mark.
fn leave(connection: &Shared, shake: &Shake) {
    let mut state = connection.borrow_mut();
    if state.is_closed() {
        return;
    }
    state.reading = None;
    if shake.reads {
        state.reads.leave();
    }
    if shake.writes {
        state.writes.leave();
    }
}

/// A halt ended the handshake: a socket whose TLS was starting is closed.
fn halt(connection: &Shared, shake: Shake) -> Answered {
    leave(connection, &shake);
    match shake.purpose {
        Purpose::Connect => {
            close(connection);
            Ok(None)
        }
        Purpose::Start(_) => {
            close(connection);
            Ok(Some(ObjRef::NIL))
        }
        Purpose::Answer(..) => Ok(Some(ObjRef::NIL)),
    }
}

fn close(connection: &Shared) {
    let mut state = connection.borrow_mut();
    state.close_now(false);
    state.status = Status::Unknown;
}

/// The handshake is made.
fn done(
    interp: &mut Interp,
    (receiver, scope): Caller,
    connection: &Shared,
    shake: Shake,
) -> Answered {
    leave(connection, &shake);
    match shake.purpose {
        Purpose::Connect | Purpose::Start(_) => Ok(None),
        Purpose::Answer(info) => answer(interp, receiver, scope, connection, info),
    }
}

/// The handshake failed: `SYNTAX` 48.4 where TLS was to start, the socket
/// closed (`r[oosockets.tlssocket.errors]`), and `NOTREADY` where a method
/// asked what it agreed on (`r[oosockets.tlsserversocket.accept]`).
fn failed(
    interp: &mut Interp,
    (receiver, _): Caller,
    connection: &Shared,
    shake: Shake,
    why: Why,
) -> Answered {
    leave(connection, &shake);
    if let Purpose::Answer(info) = shake.purpose {
        let status = match &why {
            Why::Fault(fault) => Status::fault(fault),
            Why::Timeout => Status::Timeout,
            Why::Closed | Why::Refused(..) | Why::InputShut => Status::Closed,
        };
        let empty = empty_answer(interp, info);
        return notready(interp, receiver, connection, status, empty);
    }
    let error = match why {
        Why::Fault(Fault::Tls(failure)) => failure.net_error(),
        Why::Fault(Fault::Os(errno)) => NetError::os(errno),
        Why::Timeout => NetError::timed_out().in_tls(),
        Why::Closed => crate::builtin::oosockets::options::closed_error(),
        Why::Refused(words, true) => refused(words),
        Why::Refused(words, false) => {
            return Err(unclosed(connection, shake.host, &refused(words)));
        }
        Why::InputShut => {
            let error = NetError {
                place: Place::Socket,
                ..refused("the input has been shut down")
            };
            return Err(unclosed(connection, shake.host, &error));
        }
    };
    close(connection);
    let (mut hosts, port) = connection.borrow().subject();
    if let Some(host) = shake.host {
        hosts = vec![host];
    }
    let subject = Subject {
        hosts: &hosts,
        port: port.as_deref(),
    };
    Err(error::raise(Layer::Tls, &error, subject))
}

/// The `SYNTAX` condition of `error`, for a connection left open: the
/// subject names `host` where `startTLS` was given one.
fn unclosed(connection: &Shared, host: Option<Vec<u8>>, error: &NetError) -> Failure {
    let (mut hosts, port) = connection.borrow().subject();
    if let Some(host) = host {
        hosts = vec![host];
    }
    let subject = Subject {
        hosts: &hosts,
        port: port.as_deref(),
    };
    error::raise(Layer::Tls, error, subject)
}

/// A refusal of the package's own to start TLS.
fn refused(words: &str) -> NetError {
    NetError {
        what: words.to_owned(),
        name: String::new(),
        number: 0,
        text: String::new(),
        place: Place::Tls,
        kind: Kind::Other,
    }
}

// --- What the handshake agreed on -----------------------------------------------

/// What `info` answers where there is nothing to answer.
fn empty_answer(interp: &mut Interp, info: Info) -> ObjRef {
    match info {
        Info::PeerCertificate => ObjRef::NIL,
        Info::PeerCertificates | Info::AcceptedIssuers => interp.new_array(&[]),
        Info::Protocol | Info::Cipher | Info::ApplicationProtocol | Info::ServerName => {
            interp.text(b"")
        }
    }
}

/// What `info` answers of the connection's handshake: kept once the socket
/// is closed (`r[oosockets.tlssocket.after]`), empty for a connection
/// without TLS or whose handshake was not made.
fn answer(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    connection: &Shared,
    info: Info,
) -> Answered {
    let Some(facts) = connection.borrow().tls.clone() else {
        return Ok(Some(empty_answer(interp, info)));
    };
    let text = |interp: &mut Interp, bytes: Vec<u8>| Ok(Some(interp.text_built(bytes)));
    match info {
        Info::Protocol => {
            let value = secured::facts(&facts).protocol.clone().into_bytes();
            text(interp, value)
        }
        Info::Cipher => {
            let value = secured::facts(&facts).cipher.clone().into_bytes();
            text(interp, value)
        }
        Info::ApplicationProtocol => {
            let value = secured::facts(&facts).alpn.clone();
            text(interp, value)
        }
        Info::ServerName => {
            let value = secured::facts(&facts).sni.clone();
            text(interp, value)
        }
        Info::AcceptedIssuers => {
            let named = Arc::clone(&secured::facts(&facts).named);
            let names = named.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let frame = interp.roots.activity_mut().push_frame();
            let mut slots = Vec::with_capacity(names.len());
            for name in &names {
                let value = interp.text_built(x509::name_text(name).unwrap_or_default());
                interp.roots.activity_mut().push_temp(value);
                slots.push(Some(value));
            }
            let array = interp.new_array(&slots);
            interp.roots.activity_mut().pop_frame(frame);
            Ok(Some(array))
        }
        Info::PeerCertificate | Info::PeerCertificates => {
            let Some(made) = certificates(interp, receiver, scope, connection, &facts)? else {
                return Ok(Some(empty_answer(interp, info)));
            };
            let slots = interp.array_slots_of(made).unwrap_or_default();
            if info == Info::PeerCertificate {
                return Ok(Some(
                    slots.first().copied().flatten().unwrap_or(ObjRef::NIL),
                ));
            }
            // A new array each time, of the same objects.
            Ok(Some(interp.new_array(&slots)))
        }
    }
}

/// The `Certificate` objects of the other end's certificates, made once and
/// kept in the socket's pool for `scope`; `None` where it presented none.
fn certificates(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    connection: &Shared,
    facts: &SharedFacts,
) -> Result<Option<ObjRef>, Failure> {
    let owner = interp.pool_owner(receiver)?;
    if connection.borrow().certificates_made {
        return Ok(Some(interp.pool_value(owner, scope, CERTIFICATES)));
    }
    let chain = {
        let facts = secured::facts(facts);
        if !facts.done {
            return Ok(None);
        }
        facts.peer.clone()
    };
    if chain.is_empty() {
        return Ok(None);
    }
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(chain.len());
    for der in &chain {
        match certificate::make(interp, der) {
            Ok(Some(object)) => {
                interp.roots.activity_mut().push_temp(object);
                slots.push(Some(object));
            }
            Ok(None) => {}
            Err(failure) => {
                interp.roots.activity_mut().pop_frame(frame);
                return Err(failure);
            }
        }
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().push_temp(array);
    interp.set_pool_variable(owner, scope, CERTIFICATES, array);
    interp.roots.activity_mut().pop_frame(frame);
    connection.borrow_mut().certificates_made = true;
    Ok(Some(array))
}

// --- The methods ---------------------------------------------------------------

/// `secure`: whether TLS has started on the connection, kept once it is
/// closed (`r[oosockets.tlssocket.secure]`).
pub(crate) fn secure(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 0)?;
    let secure = connection(interp, receiver).borrow().tls.is_some();
    Ok(Some(super::boolean(interp, secure)))
}

/// A method that answers what the handshake agreed on. On an accepted
/// socket whose handshake is still to be made, it makes it first, within
/// the read timeout (`r[oosockets.tlsserversocket.accept]`).
fn info(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
    info: Info,
) -> Answered {
    check_count(args, 0, 0)?;
    let connection = connection(interp, receiver);
    let (handshaking, deadline) = {
        let mut state = connection.borrow_mut();
        let handshaking = state
            .transport
            .as_mut()
            .and_then(Transport::secured)
            .is_some_and(|secured| secured.handshaking());
        (handshaking, state.read_timeout.deadline(interp))
    };
    if !handshaking {
        return answer(interp, receiver, scope, &connection, info);
    }
    let shake = Shake::new(Purpose::Answer(info), deadline);
    step(interp, (receiver, scope), &connection, shake, None)
}

/// `protocol` (`r[oosockets.tlssocket.protocol]`).
pub(crate) fn protocol(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::Protocol)
}

/// `cipher` (`r[oosockets.tlssocket.protocol]`).
pub(crate) fn cipher(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::Cipher)
}

/// `applicationProtocol` (`r[oosockets.tlssocket.alpn]`).
pub(crate) fn application_protocol(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::ApplicationProtocol)
}

/// `serverName` (`r[oosockets.tlssocket.servername]`).
pub(crate) fn server_name_method(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::ServerName)
}

/// `peerCertificate` (`r[oosockets.tlssocket.peercertificate]`).
pub(crate) fn peer_certificate(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::PeerCertificate)
}

/// `peerCertificates` (`r[oosockets.tlssocket.peercertificate]`).
pub(crate) fn peer_certificates(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::PeerCertificates)
}

/// `acceptedIssuers` (`r[oosockets.tlssocket.acceptedissuers]`).
pub(crate) fn accepted_issuers(
    interp: &mut Interp,
    receiver: ObjRef,
    scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    info(interp, receiver, scope, args, Info::AcceptedIssuers)
}

/// `startTLS([serverName] [, options])`: TLS's client side on the
/// connection, the handshake made within the read timeout
/// (`r[oosockets.tlssocket.starttls]`).
pub(crate) fn start_tls(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 0, 2)?;
    let settings = client_settings(interp, arg(args, 1))?;
    let connection = connection(interp, receiver);
    let (hosts, _) = connection.borrow().subject();
    let asked = match arg(args, 0) {
        Some(value) if value != ObjRef::NIL => interp.string_representation(value)?,
        _ => hosts.first().cloned().unwrap_or_default(),
    };
    check_name(&asked)?;
    let name = server_name(&asked);
    let (client, off_baton) = client_config(&settings)?;
    let deadline = connection.borrow().read_timeout.deadline(interp);
    let starting = Starting::Client {
        client,
        name,
        off_baton,
    };
    let mut shake = Shake::new(Purpose::Start(Some(starting)), deadline);
    shake.host = Some(asked);
    step(interp, (receiver, ObjRef::NIL), &connection, shake, None)
}

/// `startTLSServer(options)`: TLS's server side on the connection, the
/// handshake made within the read timeout; options that cannot make a server
/// are refused before anything changes
/// (`r[oosockets.tlsserversocket.starttlsserver]`).
pub(crate) fn start_tls_server(
    interp: &mut Interp,
    receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 1)?;
    let config = server_config(interp, arg(args, 0), "TCPSocket~startTLSServer")?;
    let connection = connection(interp, receiver);
    let deadline = connection.borrow().read_timeout.deadline(interp);
    let shake = Shake::new(Purpose::Start(Some(Starting::Server(config))), deadline);
    step(interp, (receiver, ObjRef::NIL), &connection, shake, None)
}

//! A connection over TLS: a `rustls` session over a connected, non-blocking
//! stream socket, which a [`Transport`](super::transport::Transport) carries
//! the stream's bytes through (`spec/src/oosockets/tlssocket.md`).
//!
//! Nothing here waits. A call takes in what TLS bytes have come, gives the
//! session what it can, and writes out what the session has to send, as far
//! as each goes without waiting; the stream waits on what
//! [`Secured::read_interest`] and [`Secured::write_interest`] name.
//!
//! A handshake is made by the reads and writes of the stream as they come,
//! or by one call that holds both of the stream's gates while it makes it:
//! the call that starts TLS, and on an accepted socket a method that needs
//! what the handshake agrees on. A client that the system verifies has its
//! handshake made by such a call only, which lends the session to another
//! thread to process what came ([`Secured::lend`]), since the system's
//! verification may wait for the network. While the session is lent, reads
//! and writes find nothing to do.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use rustix::event::PollFlags;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{RecvFlags, Shutdown};

use super::tls::config::{self, NamedIssuers};
use super::tls::failure::Failed;
use super::transport::{ECONNRESET, Fault, WOULD_BLOCK};
use crate::builtin::rxsock_sys;

/// The most bytes of the session's own buffers, plaintext waiting to be
/// encrypted and records waiting to be written.
const BUFFER_LIMIT: usize = 64 * 1024;

/// The most bytes a server reads of a client's first messages for the name
/// it asks for.
const HELLO_LIMIT: usize = 16 * 1024;

/// What a handshake agreed on and the other end presented, kept once the
/// connection is closed (`r[oosockets.tlssocket.after]`).
#[derive(Debug, Default)]
pub(crate) struct Facts {
    /// This end is the server.
    pub(crate) server: bool,
    /// The handshake has been made.
    pub(crate) done: bool,
    pub(crate) protocol: String,
    pub(crate) cipher: String,
    pub(crate) alpn: Vec<u8>,
    /// The host name the client asked for, without a dot at its end, as the
    /// client wrote it: none for an address.
    pub(crate) sni: Vec<u8>,
    /// The other end's certificates, its own first, each its DER.
    pub(crate) peer: Vec<Vec<u8>>,
    /// The authorities a server named to this client.
    pub(crate) named: NamedIssuers,
}

/// The facts of a connection, which the stream keeps after its transport.
pub(crate) type SharedFacts = Arc<Mutex<Facts>>;

/// The facts, to read or change.
pub(crate) fn facts(shared: &SharedFacts) -> MutexGuard<'_, Facts> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A TLS session over a socket.
pub(crate) struct Secured {
    socket: OwnedFd,
    /// `None` while another thread processes the session's messages.
    session: Option<rustls::Connection>,
    /// TLS bytes that came before the session was made, given it first.
    early: Vec<u8>,
    /// The failure that ended the session.
    failed: Option<Failed>,
    /// The plaintext the session holds, ready to be read.
    plaintext: usize,
    /// The session has been given plaintext to send before its handshake was
    /// made.
    queued: bool,
    /// A server's record of the client's first bytes, for the name it asks
    /// for; `None` once read.
    hello: Option<Vec<u8>>,
    /// The other end's certificate, as a client's verification saw it.
    presented: config::Presented,
    facts: SharedFacts,
    /// The handshake's messages are processed off the baton.
    pub(crate) off_baton: bool,
}

impl std::fmt::Debug for Secured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secured")
            .field("socket", &self.socket)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

/// The socket as `rustls` reads and writes it.
struct Wire<'a>(&'a OwnedFd);

impl io::Read for Wire<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        rustix::net::recv(self.0, buffer, RecvFlags::empty())
            .map(|(count, _)| count)
            .map_err(|error| io::Error::from_raw_os_error(error.raw_os_error()))
    }
}

impl io::Write for Wire<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let flags = rxsock_sys::no_sigpipe_flags(self.0.as_fd());
        rustix::net::send(self.0, bytes, flags)
            .map_err(|error| io::Error::from_raw_os_error(error.raw_os_error()))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A reader that keeps a copy of what it reads.
struct Recording<'a, R> {
    inner: R,
    copy: &'a mut Vec<u8>,
}

impl<R: io::Read> io::Read for Recording<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.copy.extend_from_slice(&buffer[..count]);
        Ok(count)
    }
}

/// How a try to take in TLS bytes went.
enum In {
    Took,
    Nothing,
    Ended,
}

/// The `errno` of an I/O error of the socket.
fn errno(error: &io::Error) -> i32 {
    error
        .raw_os_error()
        .unwrap_or_else(|| rustix::io::Errno::IO.raw_os_error())
}

impl Secured {
    /// A client's session over `socket`, for `name`.
    pub(crate) fn client(
        socket: OwnedFd,
        client: config::Client,
        name: rustls_pki_types::ServerName<'static>,
        off_baton: bool,
    ) -> Result<(Secured, SharedFacts), rustls::Error> {
        let sni = match &name {
            rustls_pki_types::ServerName::DnsName(dns) => dns.as_ref().as_bytes().to_vec(),
            _ => Vec::new(),
        };
        let mut session = rustls::ClientConnection::new(client.config, name)?;
        session.set_buffer_limit(Some(BUFFER_LIMIT));
        let facts = Arc::new(Mutex::new(Facts {
            sni,
            named: client.named,
            ..Facts::default()
        }));
        Ok((
            Secured {
                socket,
                session: Some(rustls::Connection::Client(session)),
                early: Vec::new(),
                failed: None,
                plaintext: 0,
                queued: false,
                hello: None,
                presented: client.presented,
                facts: Arc::clone(&facts),
                off_baton,
            },
            facts,
        ))
    }

    /// A server's session over `socket`, which has taken in `early` already.
    pub(crate) fn server(
        socket: OwnedFd,
        config: Arc<rustls::ServerConfig>,
        early: Vec<u8>,
    ) -> Result<(Secured, SharedFacts), rustls::Error> {
        let mut session = rustls::ServerConnection::new(config)?;
        session.set_buffer_limit(Some(BUFFER_LIMIT));
        let facts = Arc::new(Mutex::new(Facts {
            server: true,
            ..Facts::default()
        }));
        let mut secured = Secured {
            socket,
            session: Some(rustls::Connection::Server(session)),
            early: Vec::new(),
            failed: None,
            plaintext: 0,
            queued: false,
            hello: Some(Vec::new()),
            presented: config::Presented::default(),
            facts: Arc::clone(&facts),
            off_baton: false,
        };
        if !early.is_empty() {
            if let Some(hello) = secured.hello.as_mut() {
                hello.extend_from_slice(&early);
            }
            secured.read_hello();
            secured.early = early;
        }
        Ok((secured, facts))
    }

    pub(crate) fn socket(&self) -> &OwnedFd {
        &self.socket
    }

    pub(crate) fn into_socket(self) -> OwnedFd {
        self.socket
    }

    /// Whether the handshake is still to be made.
    pub(crate) fn handshaking(&self) -> bool {
        self.session
            .as_ref()
            .is_none_or(|session| session.is_handshaking())
            && self.failed.is_none()
    }

    /// The failure that ended the session.
    pub(crate) fn failure(&self) -> Option<&Failed> {
        self.failed.as_ref()
    }

    /// Whether the stream's reads and writes leave the session alone: it is
    /// lent.
    fn left_alone(&self) -> bool {
        self.session.is_none()
    }

    /// Ends the session with the failure of `error`, and sends what the
    /// session has to tell the peer of it.
    fn fail(&mut self, error: &rustls::Error) -> Fault {
        let server = facts(&self.facts).server;
        let presented = self.presented.lock().ok().and_then(|seen| seen.clone());
        let failed = Failed::of(error, server, presented.as_deref());
        self.failed = Some(failed.clone());
        let _ = self.put_out();
        Fault::Tls(failed)
    }

    /// Ends the session: the other end closed the connection before the
    /// handshake was made.
    fn fail_ended(&mut self) -> Fault {
        let failed = Failed::ended_in_handshake();
        self.failed = Some(failed.clone());
        Fault::Tls(failed)
    }

    /// The fault of a read or a write of the connection that failed with
    /// `error`. A reset while the handshake is to be made is the other end's
    /// close (`r[oosockets.tlssocket.failures]`).
    fn os_fault(&mut self, error: &io::Error) -> Fault {
        let errno = errno(error);
        let handshaking = self
            .session
            .as_ref()
            .is_some_and(|session| session.is_handshaking());
        if errno == ECONNRESET && handshaking && self.failed.is_none() {
            return self.fail_ended();
        }
        Fault::Os(errno)
    }

    /// Writes out what the session has to send, without waiting: whether
    /// all of it went.
    pub(crate) fn put_out(&mut self) -> Result<bool, Fault> {
        let Some(session) = self.session.as_mut() else {
            return Ok(false);
        };
        while session.wants_write() {
            match session.write_tls(&mut Wire(&self.socket)) {
                Ok(0) => return Ok(false),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(error) => return Err(self.os_fault(&error)),
            }
        }
        Ok(true)
    }

    /// Takes in what TLS bytes have come, without waiting, and gives them to
    /// the session.
    fn take_in(&mut self) -> Result<In, Fault> {
        let Some(session) = self.session.as_mut() else {
            return Ok(In::Nothing);
        };
        let read = if self.early.is_empty() {
            match self.hello.as_mut() {
                Some(copy) => session.read_tls(&mut Recording {
                    inner: Wire(&self.socket),
                    copy,
                }),
                None => session.read_tls(&mut Wire(&self.socket)),
            }
        } else {
            let mut early: &[u8] = &self.early;
            let read = session.read_tls(&mut early);
            if let Ok(count) = read {
                self.early.drain(..count);
            }
            read
        };
        match read {
            Ok(0) => {
                let was_handshaking = session.is_handshaking();
                let _ = session.process_new_packets();
                if was_handshaking && self.failed.is_none() {
                    return Err(self.fail_ended());
                }
                Ok(In::Ended)
            }
            Ok(_) => {
                self.read_hello();
                self.process().map(|()| In::Took)
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(In::Nothing),
            // The session holds as much plaintext as it takes: it is read
            // first.
            Err(error) if error.kind() == io::ErrorKind::Other => Ok(In::Nothing),
            Err(error) => Err(self.os_fault(&error)),
        }
    }

    /// Has the session process what it has taken in.
    fn process(&mut self) -> Result<(), Fault> {
        let Some(session) = self.session.as_mut() else {
            return Ok(());
        };
        match session.process_new_packets() {
            Ok(state) => {
                self.plaintext = state.plaintext_bytes_to_read();
                self.note_done();
                Ok(())
            }
            Err(error) => Err(self.fail(&error)),
        }
    }

    /// Takes in and processes everything that has come, and writes out what
    /// the session answers, without waiting: whether anything came.
    pub(crate) fn exchange(&mut self) -> Result<bool, Fault> {
        if let Some(failed) = &self.failed {
            return Err(Fault::Tls(failed.clone()));
        }
        let mut took = false;
        loop {
            self.put_out()?;
            match self.take_in()? {
                In::Took => took = true,
                In::Nothing | In::Ended => break,
            }
        }
        self.put_out()?;
        Ok(took)
    }

    /// The facts of a session whose handshake has just been made.
    fn note_done(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let mut facts = facts(&self.facts);
        if facts.done || session.is_handshaking() {
            return;
        }
        facts.done = true;
        self.queued = false;
        facts.protocol = match session.protocol_version() {
            Some(rustls::ProtocolVersion::TLSv1_3) => "TLSv1.3".to_owned(),
            Some(rustls::ProtocolVersion::TLSv1_2) => "TLSv1.2".to_owned(),
            Some(other) => format!("{other:?}"),
            None => String::new(),
        };
        facts.cipher = session
            .negotiated_cipher_suite()
            .map(|suite| cipher_name(suite.suite()))
            .unwrap_or_default();
        facts.alpn = session
            .alpn_protocol()
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
        facts.peer = session
            .peer_certificates()
            .map(|chain| chain.iter().map(|der| der.as_ref().to_vec()).collect())
            .unwrap_or_default();
    }

    /// Reads the name a client asks for from its first bytes, once they hold
    /// it (`r[oosockets.tlssocket.servername]`).
    fn read_hello(&mut self) {
        let Some(hello) = self.hello.as_ref() else {
            return;
        };
        let found = match hello_name(hello) {
            Hello::More if hello.len() < HELLO_LIMIT => return,
            Hello::More => None,
            Hello::Done(found) => found,
        };
        self.hello = None;
        if let Some(name) = found {
            let name = name.strip_suffix(b".").unwrap_or(&name).to_vec();
            facts(&self.facts).sni = name;
        }
    }

    /// Takes the session away, for another thread to process what it has
    /// taken in: `None` where it has taken in nothing new, or is away.
    pub(crate) fn lend(&mut self) -> Result<Option<rustls::Connection>, Fault> {
        if let Some(failed) = &self.failed {
            return Err(Fault::Tls(failed.clone()));
        }
        self.put_out()?;
        let Some(session) = self.session.as_mut() else {
            return Ok(None);
        };
        let read = if self.early.is_empty() {
            session.read_tls(&mut Wire(&self.socket))
        } else {
            let mut early: &[u8] = &self.early;
            let read = session.read_tls(&mut early);
            if let Ok(count) = read {
                self.early.drain(..count);
            }
            read
        };
        match read {
            Ok(0) => {
                if self.failed.is_none() {
                    return Err(self.fail_ended());
                }
                Ok(None)
            }
            Ok(_) => Ok(self.session.take()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Other
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(self.os_fault(&error)),
        }
    }

    /// Takes back the session another thread processed, with what its
    /// processing answered.
    pub(crate) fn give_back(
        &mut self,
        session: rustls::Connection,
        processed: Result<rustls::IoState, rustls::Error>,
    ) -> Result<(), Fault> {
        self.session = Some(session);
        match processed {
            Ok(state) => {
                self.plaintext = state.plaintext_bytes_to_read();
                self.note_done();
                self.put_out().map(|_| ())
            }
            Err(error) => Err(self.fail(&error)),
        }
    }

    /// Appends to `into` the plaintext that has come, at most `most` bytes,
    /// without waiting: the count, 0 at the end of the stream, or the error.
    /// A peer that closes the connection without TLS's closing message
    /// ends the stream all the same (`r[oosockets.tlssocket.end]`).
    pub(crate) fn receive(&mut self, into: &mut Vec<u8>, most: usize) -> Result<usize, Fault> {
        loop {
            if let Some(failed) = &self.failed {
                return Err(Fault::Tls(failed.clone()));
            }
            if self.left_alone() {
                return Err(Fault::Os(WOULD_BLOCK));
            }
            let Some(session) = self.session.as_mut() else {
                return Err(Fault::Os(WOULD_BLOCK));
            };
            let start = into.len();
            into.resize(start + most, 0);
            let read = io::Read::read(&mut session.reader(), &mut into[start..]);
            match read {
                Ok(count) => {
                    into.truncate(start + count);
                    self.plaintext = self.plaintext.saturating_sub(count);
                    return Ok(count);
                }
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                    into.truncate(start);
                    return Ok(0);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => into.truncate(start),
                Err(error) => {
                    into.truncate(start);
                    return Err(Fault::Os(errno(&error)));
                }
            }
            self.put_out()?;
            match self.take_in()? {
                In::Took | In::Ended => {}
                In::Nothing => return Err(Fault::Os(WOULD_BLOCK)),
            }
        }
    }

    /// Gives the session what of `bytes` it takes without waiting, and writes
    /// out what it can: the count taken, or the error ([`WOULD_BLOCK`] where
    /// it takes nothing).
    pub(crate) fn send(&mut self, bytes: &[u8]) -> Result<usize, Fault> {
        if let Some(failed) = &self.failed {
            return Err(Fault::Tls(failed.clone()));
        }
        if self.left_alone() || self.session.is_none() {
            return Err(Fault::Os(WOULD_BLOCK));
        }
        if self.handshaking() {
            self.exchange()?;
        } else {
            self.put_out()?;
        }
        let handshaking = self.handshaking();
        let Some(session) = self.session.as_mut() else {
            return Err(Fault::Os(WOULD_BLOCK));
        };
        let taken = io::Write::write(&mut session.writer(), bytes)
            .map_err(|error| Fault::Os(errno(&error)))?;
        if taken > 0 && handshaking {
            self.queued = true;
        }
        self.put_out()?;
        if taken == 0 {
            return Err(Fault::Os(WOULD_BLOCK));
        }
        Ok(taken)
    }

    /// Whether the session holds output it has not written: records, or
    /// plaintext given it before its handshake was made.
    pub(crate) fn holds_output(&self) -> bool {
        self.failed.is_none()
            && match self.session.as_ref() {
                Some(session) => session.wants_write() || (self.queued && session.is_handshaking()),
                None => self.queued,
            }
    }

    /// Writes out what the session holds, making the handshake where it has
    /// plaintext to send after it, without waiting: whether nothing is held
    /// any more.
    pub(crate) fn flush(&mut self) -> Result<bool, Fault> {
        if let Some(failed) = &self.failed {
            return Err(Fault::Tls(failed.clone()));
        }
        if self.queued && self.handshaking() && !self.left_alone() {
            self.exchange()?;
        } else {
            self.put_out()?;
        }
        Ok(!self.holds_output())
    }

    /// The plaintext that has come and can be read without waiting.
    pub(crate) fn arrived(&self) -> usize {
        if self.left_alone() { 0 } else { self.plaintext }
    }

    /// What a read that finds nothing waits for: the socket's input, and its
    /// room for output where the session has records to write.
    pub(crate) fn read_interest(&self) -> PollFlags {
        if self.wants_write() {
            PollFlags::IN | PollFlags::OUT
        } else {
            PollFlags::IN
        }
    }

    /// What a write that finds no room waits for: room for output, or while
    /// the handshake is made, what the handshake waits for.
    pub(crate) fn write_interest(&self) -> PollFlags {
        if self.handshaking() {
            self.read_interest()
        } else {
            PollFlags::OUT
        }
    }

    fn wants_write(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.wants_write())
    }

    /// Has the session tell the peer that nothing more is written (TLS's
    /// `close_notify`), which [`Secured::flush`] writes out.
    pub(crate) fn end_output(&mut self) {
        if self.failed.is_none()
            && let Some(session) = self.session.as_mut()
        {
            session.send_close_notify();
        }
    }

    /// Shuts the socket's output, after the session's last records.
    pub(crate) fn shutdown_output(&self) -> Result<(), Fault> {
        rustix::net::shutdown(&self.socket, Shutdown::Write)
            .map_err(|error| Fault::Os(error.raw_os_error()))
    }

    /// Tells the peer the connection ends, as far as that goes without
    /// waiting, before the socket is closed (`r[oosockets.tcpsocket.close]`).
    pub(crate) fn say_goodbye(&mut self) {
        self.end_output();
        let _ = self.put_out();
    }
}

/// A cipher suite's name, as IANA registers it.
fn cipher_name(suite: rustls::CipherSuite) -> String {
    let name = format!("{suite:?}");
    match name.strip_prefix("TLS13_") {
        Some(rest) => format!("TLS_{rest}"),
        None => name,
    }
}

/// The name a client's first messages ask for, as far as they have come.
#[derive(Debug, PartialEq, Eq)]
enum Hello {
    /// More bytes are needed.
    More,
    /// The name, `None` where it asks for none or the bytes are no
    /// ClientHello.
    Done(Option<Vec<u8>>),
}

/// A big-endian number of `bytes`.
fn number(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |value, byte| (value << 8) | usize::from(*byte))
}

/// The name a ClientHello (RFC 8446 4.1.2) asks for with its
/// `server_name` extension (RFC 6066 3), from the records `bytes` begin
/// with.
fn hello_name(bytes: &[u8]) -> Hello {
    let mut handshake = Vec::new();
    let mut at = 0;
    while at + 5 <= bytes.len() {
        if bytes[at] != 22 {
            return Hello::Done(None);
        }
        let length = number(&bytes[at + 3..at + 5]);
        let end = (at + 5 + length).min(bytes.len());
        handshake.extend_from_slice(&bytes[at + 5..end]);
        at += 5 + length;
        if handshake.len() >= 4 {
            if handshake[0] != 1 {
                return Hello::Done(None);
            }
            let need = 4 + number(&handshake[1..4]);
            if handshake.len() >= need {
                return Hello::Done(hello_body_name(&handshake[4..need]));
            }
        }
    }
    Hello::More
}

/// The host name of a ClientHello's body.
fn hello_body_name(body: &[u8]) -> Option<Vec<u8>> {
    let mut reader = body;
    let skip = |count: usize, reader: &mut &[u8]| -> Option<()> {
        *reader = reader.get(count..)?;
        Some(())
    };
    let field = |size: usize, reader: &mut &[u8]| -> Option<Vec<u8>> {
        let length = number(reader.get(..size)?);
        let value = reader.get(size..size + length)?.to_vec();
        *reader = &reader[size + length..];
        Some(value)
    };
    // The version and the random.
    skip(34, &mut reader)?;
    field(1, &mut reader)?;
    field(2, &mut reader)?;
    field(1, &mut reader)?;
    let mut extensions: &[u8] = &field(2, &mut reader)?;
    while extensions.len() >= 4 {
        let kind = number(&extensions[..2]);
        let mut data: &[u8] = &field(2, &mut &extensions[2..])?;
        let length = data.len();
        extensions = &extensions[4 + length..];
        if kind != 0 {
            continue;
        }
        let mut list: &[u8] = &field(2, &mut data)?;
        while !list.is_empty() {
            let name_type = *list.first()?;
            list = &list[1..];
            let name = field(2, &mut list)?;
            if name_type == 0 {
                return Some(name);
            }
        }
        return None;
    }
    None
}

/// Closes the socket of a session, after its goodbye.
pub(crate) fn close(mut secured: Secured) {
    secured.say_goodbye();
    super::transport::close(secured.into_socket());
}

#[cfg(test)]
mod tests;

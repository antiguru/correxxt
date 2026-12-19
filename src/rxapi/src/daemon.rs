//! The service: per-client threads around one owner of `Core`.

use std::collections::HashMap;
#[cfg(unix)]
use std::fs::{self, File, OpenOptions};
#[cfg(unix)]
use std::io::Read;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::fd::AsFd;
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

#[cfg(unix)]
use rustix::fs::{FlockOperation, flock};

#[cfg(windows)]
use crate::transport::windows::{Listener, Pipe as ServiceStream};

use crate::core::{ClientId, Core, Outcome};
use crate::message::wire::{self, Command};
use crate::message::{Item, Reply, Request, Timestamp};
#[cfg(unix)]
use crate::transport::unix::{lock_path, peer_uid, socket_path};

/// A connection's socket, shared by its reader, its writer and the owner, so that a connection
/// holds one descriptor in the daemon however many threads use it.
#[cfg(unix)]
#[derive(Clone)]
struct ServiceStream(Arc<UnixStream>);

#[cfg(unix)]
impl std::ops::Deref for ServiceStream {
    type Target = UnixStream;

    fn deref(&self) -> &UnixStream {
        &self.0
    }
}

#[cfg(unix)]
impl Read for ServiceStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(bytes)
    }
}

#[cfg(unix)]
impl Write for ServiceStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}

/// How long a silent connector may hold a thread before its handshake.
#[cfg(unix)]
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

/// `Options::backlog` for a real service. One reply may exceed it, and the next waits.
pub const MAX_BACKLOG: usize = 64 << 20;

/// What a daemon run needs.
pub struct Options<'a> {
    pub dir: &'a Path,
    pub version: u32,
    /// The one user served.
    #[cfg(unix)]
    pub uid: u32,
    /// Reply bytes a connection may have waiting before the service stops reading it.
    pub backlog: usize,
    /// Take the lock, report, and stop instead of listening.
    pub dry_run: bool,
    /// How long a daemon nobody has connected to waits before exiting.
    pub idle_grace: Duration,
    /// Close every descriptor above standard error besides the lock file and the listener, once
    /// both are open: only for a daemon that is its own process and has no other thread yet.
    #[cfg(unix)]
    pub close_inherited: bool,
    /// Stop, as a client's stop request does, on `SIGTERM`, `SIGINT` or `SIGHUP`, whatever their
    /// mask and disposition were when the process started: only for a daemon that is its own
    /// process and has no other thread yet.
    #[cfg(unix)]
    pub stop_on_signal: bool,
    /// Receives each `rxapi: ...` line.
    pub report: &'a dyn Fn(&str),
}

/// How a daemon run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Stopped,
    /// Another daemon holds the lock.
    LockHeld,
    /// Something other than a socket is at the service path.
    PathOccupied,
}

fn timestamp(time: &jiff::civil::DateTime) -> Timestamp {
    // Each field is a calendar position, at most 365 (the day of the year from 0).
    let narrow = |value: i16| u16::try_from(value).expect("a calendar field is below 366");
    Timestamp {
        year: u16::try_from(i32::from(time.year()) - 1900).unwrap_or(0),
        month: narrow(i16::from(time.month()) - 1),
        day: narrow(i16::from(time.day())),
        weekday: narrow(i16::from(time.weekday().to_sunday_zero_offset())),
        yearday: narrow(time.day_of_year() - 1),
        hours: narrow(i16::from(time.hour())),
        minutes: narrow(i16::from(time.minute())),
        seconds: narrow(i16::from(time.second())),
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "an item's timestamp is real local time"
)]
fn now() -> Timestamp {
    // The process's `TZ`, else the system's zone, which is also what a `TZ`
    // that names no zone reads as.
    let zone = jiff::tz::TimeZone::try_system()
        .or_else(|_| jiff::tz::TimeZone::try_system_with_tz_env(None))
        .unwrap_or(jiff::tz::TimeZone::UTC);
    timestamp(&zone.to_datetime(jiff::Timestamp::now()))
}

/// A client thread's message to the owner.
enum Event {
    Connected {
        connection: u64,
        stream: ServiceStream,
        outgoing: Sender<Outgoing>,
        backlog: Arc<Backlog>,
    },
    Frame {
        connection: u64,
        call: u64,
        command: Command,
    },
    Closed {
        connection: u64,
    },
    Undelivered {
        source: Source,
        item: Item,
    },
    /// A stopping signal arrived.
    #[cfg(unix)]
    Signalled,
}

/// The queue a pull addressed.
#[derive(Clone)]
struct Source {
    session: u64,
    name: Option<Vec<u8>>,
}

impl Source {
    fn of(request: &Request) -> Option<Source> {
        match request {
            Request::PullQueue { session, name, .. } => Some(Source {
                session: *session,
                name: name.clone(),
            }),
            _ => None,
        }
    }
}

/// What a connection's writer sends.
enum Outgoing {
    Welcome,
    Reply {
        call: u64,
        reply: Reply,
        source: Option<Source>,
        weight: usize,
    },
}

/// Reply bytes on their way to one client.
#[derive(Default)]
struct Backlog {
    bytes: Mutex<usize>,
    drained: Condvar,
}

impl Backlog {
    fn bytes(&self) -> MutexGuard<'_, usize> {
        self.bytes
            .lock()
            .expect("the critical sections cannot panic")
    }

    fn add(&self, weight: usize) {
        *self.bytes() += weight;
    }

    fn remove(&self, weight: usize) {
        *self.bytes() -= weight;
        self.drained.notify_all();
    }

    fn wait_for_room(&self, limit: usize) {
        let bytes = self.bytes();
        let _room = self
            .drained
            .wait_while(bytes, |bytes| *bytes >= limit)
            .expect("the critical sections cannot panic");
    }
}

/// What `reply` adds to a backlog: its variable bytes, and a fixed charge so that small replies
/// count too.
fn weight(reply: &Reply) -> usize {
    const FIXED: usize = 64;
    FIXED
        + match reply {
            Reply::Pulled {
                item: Some(item), ..
            } => item.data.len(),
            Reply::MacroImage {
                image: Some(image), ..
            } => image.len(),
            Reply::Macros { macros, .. } => macros
                .iter()
                .map(|entry| entry.name.len() + entry.image.len())
                .sum(),
            _ => 0,
        }
}

#[cfg(unix)]
fn take_lock(path: &Path) -> io::Result<Option<File>> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    file.set_len(0)?;
    writeln!(file, "{}", std::process::id())?;
    Ok(Some(file))
}

/// Runs a daemon until it exits. The caller has prepared `options.dir`.
#[cfg(unix)]
pub fn serve(options: &Options<'_>) -> io::Result<Exit> {
    let report = options.report;
    let lock = lock_path(options.dir, options.version);
    report(&format!("rxapi: lockfile path is {}", lock.display()));
    let Some(lock_file) = take_lock(&lock)? else {
        report("rxapi: lockfile is locked by another rxapi instance; exiting");
        return Ok(Exit::LockHeld);
    };
    report("rxapi: lockfile lock acquired");

    let socket = socket_path(options.dir, options.version);
    report(&format!("rxapi: service path is {}", socket.display()));
    let occupant = match fs::symlink_metadata(&socket) {
        Ok(metadata) => Some(metadata.file_type()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if occupant.is_some_and(|kind| !kind.is_socket()) {
        report("rxapi: service is locked by another rxapi instance; exiting");
        return Ok(Exit::PathOccupied);
    }
    if !options.dry_run {
        if occupant.is_some() {
            fs::remove_file(&socket)?;
        }
        // Taken over before the socket exists: a client that finds the socket may signal the
        // daemon at once, and the signal must then wait for the daemon instead of being lost.
        let held = if options.stop_on_signal {
            Some(crate::signals::hold()?)
        } else {
            None
        };
        let listener = UnixListener::bind(&socket)?;
        if options.close_inherited {
            crate::descriptors::close_inherited(&[lock_file.as_fd(), listener.as_fd()]);
        }
        report("rxapi: service successfully started; listening");
        let (events, incoming) = mpsc::channel();
        // The signal thread reaches the acceptor's sender only while the acceptor holds it, so a
        // core that has lost the acceptor and every client still sees every sender gone.
        let events = Arc::new(events);
        if let Some(held) = held {
            // The stop goes to the core directly and not through the socket: whoever sent the
            // signal may already have removed the socket and the directory.
            let signalled = Arc::downgrade(&events);
            held.stop_on_signal(move || {
                if let Some(events) = signalled.upgrade() {
                    let _ = events.send(Event::Signalled);
                }
            })?;
        }

        let version = options.version;
        let (uid, backlog) = (options.uid, options.backlog);
        std::thread::Builder::new()
            .spawn(move || accept(listener, version, uid, backlog, events))?;
        let (connections, ended) = own_core(incoming, options.idle_grace);

        let _ = fs::remove_file(&socket);
        for stream in connections {
            close_stream(&stream);
        }
        ended?;
    }
    drop(lock_file);
    report("rxapi: service stopped and lockfile released; exiting");
    Ok(Exit::Stopped)
}

#[cfg(unix)]
fn accept(
    listener: UnixListener,
    version: u32,
    uid: u32,
    limit: usize,
    events: Arc<Sender<Event>>,
) {
    let mut next_connection = 0;
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if peer_uid(&stream).ok() != Some(uid) {
            continue;
        }
        let connection = next_connection;
        next_connection += 1;
        let events = Sender::clone(&events);
        let stream = ServiceStream(Arc::new(stream));
        spawn(move || read_client(stream, connection, version, limit, events));
    }
}

#[cfg(unix)]
fn close_stream(stream: &ServiceStream) {
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

#[cfg(windows)]
fn close_stream(stream: &ServiceStream) {
    stream.close();
}

/// Runs the per-account Windows service on a local named pipe.
#[cfg(windows)]
#[expect(
    clippy::disallowed_methods,
    reason = "the acceptor polls for a Windows pipe or shutdown"
)]
pub fn serve(options: &Options<'_>) -> io::Result<Exit> {
    let listener = match Listener::bind(options.dir, options.version) {
        Ok(listener) => listener,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return Ok(Exit::LockHeld);
        }
        Err(error) => return Err(error),
    };
    if options.dry_run {
        return Ok(Exit::Stopped);
    }
    let (events, incoming) = mpsc::channel();
    let (version, limit) = (options.version, options.backlog);
    let stopping = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let thread_stopping = Arc::clone(&stopping);
    let acceptor = std::thread::Builder::new().spawn(move || {
        use std::sync::atomic::Ordering;
        let mut connection = 0;
        while !thread_stopping.load(Ordering::Acquire) {
            match listener.accept() {
                Ok(stream) => {
                    let events = events.clone();
                    spawn(move || read_client(stream, connection, version, limit, events));
                    connection += 1;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    })?;
    let (connections, ended) = own_core(incoming, options.idle_grace);
    stopping.store(true, std::sync::atomic::Ordering::Release);
    let _ = acceptor.join();
    for stream in connections {
        close_stream(&stream);
    }
    ended?;
    Ok(Exit::Stopped)
}

/// Starts a connection's thread. At the thread limit that connection goes and the service stays.
fn spawn(body: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().spawn(body).is_ok()
}

/// Answers a connection's handshake, then feeds its frames to the owner until it ends.
fn read_client(
    mut stream: ServiceStream,
    connection: u64,
    version: u32,
    limit: usize,
    events: Sender<Event>,
) {
    if !accepted_hello(&mut stream, version) {
        return;
    }
    let (writer, owner_stream) = (stream.clone(), stream.clone());
    let (outgoing, to_write) = mpsc::channel();
    let backlog = Arc::new(Backlog::default());
    let writer_events = events.clone();
    let writer_backlog = Arc::clone(&backlog);
    if !spawn(move || write_client(writer, version, to_write, writer_backlog, writer_events)) {
        return;
    }
    let connected = Event::Connected {
        connection,
        stream: owner_stream,
        outgoing,
        backlog: Arc::clone(&backlog),
    };
    if events.send(connected).is_err() {
        return;
    }
    loop {
        backlog.wait_for_room(limit);
        let Ok(Some((call, body))) = wire::read_frame(&mut stream) else {
            break;
        };
        let Ok(command) = wire::decode_command(&body) else {
            break;
        };
        let frame = Event::Frame {
            connection,
            call,
            command,
        };
        if events.send(frame).is_err() {
            return;
        }
    }
    let _ = events.send(Event::Closed { connection });
}

/// Reads the `hello`, refusing anything but this `version`.
fn accepted_hello(stream: &mut ServiceStream, version: u32) -> bool {
    let mut hello = [0; wire::HELLO_LENGTH];
    #[cfg(unix)]
    let read = stream
        .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .and_then(|()| stream.read_exact(&mut hello))
        .and_then(|()| stream.set_read_timeout(None));
    #[cfg(windows)]
    let read = stream.hello(&mut hello);
    if read.is_err() {
        return false;
    }
    if wire::hello_version(&hello) == Some(version) {
        return true;
    }
    let _ = stream.write_all(&wire::welcome(false, version));
    false
}

/// Writes on its own thread, so a client that stops reading stalls only itself. After a failed
/// write every item still bound for this client goes back to the owner.
fn write_client(
    mut stream: ServiceStream,
    version: u32,
    to_write: Receiver<Outgoing>,
    backlog: Arc<Backlog>,
    events: Sender<Event>,
) {
    let mut open = true;
    for message in to_write {
        match message {
            Outgoing::Welcome => {
                open = open && stream.write_all(&wire::welcome(true, version)).is_ok();
            }
            Outgoing::Reply {
                call,
                reply,
                source,
                weight,
            } => {
                let frame = open.then(|| wire::frame(call, &wire::encode_reply(&reply)));
                open = frame.is_some_and(|frame| stream.write_all(&frame).is_ok());
                if let (
                    false,
                    Some(source),
                    Reply::Pulled {
                        item: Some(item), ..
                    },
                ) = (open, source, reply)
                {
                    let _ = events.send(Event::Undelivered { source, item });
                }
                backlog.remove(weight);
            }
        }
    }
}

struct Connection {
    stream: ServiceStream,
    outgoing: Sender<Outgoing>,
    backlog: Arc<Backlog>,
}

/// Owns the core until the daemon should exit, answering the streams still open and whether this
/// was a normal exit. Every sender gone means nothing can reach the core, which is a failure.
fn own_core(events: Receiver<Event>, idle_grace: Duration) -> (Vec<ServiceStream>, io::Result<()>) {
    let mut core = Core::new();
    let mut connections: HashMap<u64, Connection> = HashMap::new();
    let mut parked: HashMap<ClientId, Source> = HashMap::new();
    let mut served = false;
    let mut ended = Ok(());
    loop {
        let event = if served {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            events.recv_timeout(idle_grace)
        };
        let event = match event {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => {
                ended = Err(io::Error::other("the accept thread is gone"));
                break;
            }
        };
        match event {
            Event::Connected {
                connection,
                stream,
                outgoing,
                backlog,
            } => {
                served = true;
                let _ = outgoing.send(Outgoing::Welcome);
                let open = Connection {
                    stream,
                    outgoing,
                    backlog,
                };
                connections.insert(connection, open);
            }
            Event::Frame {
                command: Command::Stop,
                ..
            } => break,
            #[cfg(unix)]
            Event::Signalled => break,
            Event::Frame {
                connection,
                call,
                command: Command::Request(request),
            } => {
                let client = ClientId { connection, call };
                let source = Source::of(&request);
                match core.handle(client, stamped(request)) {
                    Outcome::Reply(reply) => send_reply(&connections, client, reply, source),
                    Outcome::Parked => {
                        parked.extend(source.map(|source| (client, source)));
                    }
                }
                send_ready(&mut core, &connections, &mut parked);
            }
            Event::Undelivered { source, item } => {
                core.undelivered(source.session, source.name, item);
                send_ready(&mut core, &connections, &mut parked);
            }
            Event::Closed { connection } => {
                core.client_closed(ClientId::connection(connection));
                parked.retain(|client, _| client.connection != connection);
                if let Some(closed) = connections.remove(&connection) {
                    close_stream(&closed.stream);
                }
            }
        }
        if served && connections.is_empty() && core.is_empty() {
            break;
        }
    }
    let streams = connections
        .into_values()
        .map(|connection| connection.stream)
        .collect();
    (streams, ended)
}

/// Items carry the daemon's local time, whatever the client sent.
fn stamped(mut request: Request) -> Request {
    if let Request::AddQueue { time, .. } = &mut request {
        *time = now();
    }
    request
}

fn send_ready(
    core: &mut Core,
    connections: &HashMap<u64, Connection>,
    parked: &mut HashMap<ClientId, Source>,
) {
    for (client, reply) in core.take_ready() {
        let source = parked.remove(&client);
        send_reply(connections, client, reply, source);
    }
}

fn send_reply(
    connections: &HashMap<u64, Connection>,
    client: ClientId,
    reply: Reply,
    source: Option<Source>,
) {
    if let Some(connection) = connections.get(&client.connection) {
        let weight = weight(&reply);
        connection.backlog.add(weight);
        let _ = connection.outgoing.send(Outgoing::Reply {
            call: client.call,
            reply,
            source,
            weight,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn losing_every_event_sender_is_a_failure() {
        let (events, incoming) = mpsc::channel();
        drop(events);
        let (_, ended) = own_core(incoming, Duration::from_secs(60));
        assert!(ended.is_err(), "before any client");

        #[cfg(unix)]
        {
            let (events, incoming) = mpsc::channel();
            let (stream, _peer) = UnixStream::pair().expect("a pair");
            let stream = ServiceStream(Arc::new(stream));
            let (outgoing, _to_write) = mpsc::channel();
            let connected = Event::Connected {
                connection: 0,
                stream,
                outgoing,
                backlog: Arc::default(),
            };
            events.send(connected).expect("the owner is listening");
            drop(events);
            let (streams, ended) = own_core(incoming, Duration::from_secs(60));
            assert!(ended.is_err(), "with a client connected");
            assert_eq!(streams.len(), 1, "its stream is handed back to be shut");
        }
    }

    #[test]
    fn an_expired_grace_is_a_normal_exit() {
        let (_events, incoming) = mpsc::channel();
        let (_, ended) = own_core(incoming, Duration::from_millis(1));
        assert!(ended.is_ok());
    }

    #[test]
    fn timestamps_count_as_struct_tm_does() {
        let monday = jiff::civil::date(2026, 11, 2).at(13, 14, 15, 0);
        assert_eq!(
            timestamp(&monday),
            Timestamp {
                year: 126,
                month: 10,
                day: 2,
                weekday: 1,
                yearday: 305,
                hours: 13,
                minutes: 14,
                seconds: 15,
            }
        );
    }

    #[test]
    fn only_an_add_is_stamped() {
        let add = Request::AddQueue {
            session: 0,
            name: None,
            data: Vec::new(),
            flag: 0,
            time: Timestamp::default(),
        };
        assert!(matches!(
            stamped(add),
            Request::AddQueue { time, .. } if time != Timestamp::default()
        ));
        assert_eq!(stamped(Request::ClearMacroSpace), Request::ClearMacroSpace);
    }
}

//! The Unix socket client, and the directory the service lives in.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::reserved::{Reserved, reserve};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::fs::{Access, access};
use rustix::net::{SendFlags, send};

use super::{CancelToken, Transport, TransportError, choose_service_dir, named_dir};
use crate::message::wire::{self, PROTOCOL_VERSION};
use crate::message::{Reply, Request};
use correxxt_api::answer::{Giver, answer};

/// How long a client keeps trying to reach a service it may have started.
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// How often a client still without a service tries starting one.
const RESPAWN_INTERVAL: Duration = Duration::from_millis(250);
/// How long a connected peer may take to answer the handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

/// The socket of `version` in `dir`.
pub fn socket_path(dir: &Path, version: u32) -> PathBuf {
    dir.join(format!("rxapi.{version}.sock"))
}

/// The lock file of `version` in `dir`.
pub fn lock_path(dir: &Path, version: u32) -> PathBuf {
    dir.join(format!("rxapi.{version}.lock"))
}

/// The service directory for this user: `REXX_API_DIR` where it is set and not empty, else
/// `$XDG_RUNTIME_DIR/correxxt`, else a directory of this user's under the temp directory, and
/// for a process that the system marks as started set-user-id or set-group-id but whose real and
/// effective ids are the same, `/tmp/correxxt-` and the user's number, whatever the environment
/// says. The
/// runtime directory is passed over where its socket path is one the platform cannot bind; a set
/// `REXX_API_DIR` never is, and [`Unix::connect_or_start`] refuses it where that path does not fit
/// ([`TransportError::TooLong`]), so a run told to use a directory never reaches another service.
pub fn service_dir() -> PathBuf {
    // A marked process takes nothing from its environment, which its caller chose.
    if rights() == Rights::Marked {
        return marked_dir(own_uid());
    }
    choose_dir(
        std::env::var_os("REXX_API_DIR"),
        std::env::var_os("XDG_RUNTIME_DIR"),
        &std::env::temp_dir(),
        rustix::process::getuid().as_raw(),
    )
}

/// Whether a socket in `dir` has a path the service can bind and a client can connect to. The
/// check is the one `UnixListener::bind` and `UnixStream::connect` make, which leaves room for
/// the terminating NUL in `sun_path`: a path that fills `sun_path` exactly is refused there, so
/// it is refused here.
///
/// The path measured is the one [`prepare_dir`] answers, with symbolic links resolved: on macOS
/// `/var`, under which the temp directory lies, is a link to `/private/var`, eight bytes longer.
fn socket_fits(dir: &Path) -> bool {
    let socket = socket_path(&resolved(dir), PROTOCOL_VERSION);
    std::os::unix::net::SocketAddr::from_pathname(&socket).is_ok()
}

/// `dir` absolute, as `fs::canonicalize` will answer it once the rest exists: each component
/// that exists with its links resolved, and a `..` after one that does not yet taken as its
/// parent, as creating the directories makes it.
fn resolved(dir: &Path) -> PathBuf {
    let absolute = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut path = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            // Every component so far is resolved or does not exist, so none is a link, and `..`
            // is its parent.
            std::path::Component::ParentDir => {
                path.pop();
            }
            other => {
                path.push(other);
                if let Ok(canonical) = fs::canonicalize(&path) {
                    path = canonical;
                }
            }
        }
    }
    path
}

/// The directory [`service_dir`] answers for these values of `REXX_API_DIR`,
/// `XDG_RUNTIME_DIR` and the temp directory, for user `uid`.
fn choose_dir(api: Option<OsString>, xdg: Option<OsString>, temp: &Path, uid: u32) -> PathBuf {
    choose_service_dir(api, || {
        named_dir(xdg)
            .map(|xdg| xdg.join("correxxt"))
            .filter(|dir| socket_fits(dir))
            .unwrap_or_else(|| temp.join(format!("correxxt-{uid}")))
    })
}

/// Creates `dir` if needed and insists it is a `0700` directory of this user, answering its
/// absolute path. A link is refused, also one to such a directory, and so is a directory that
/// another user made there first.
pub fn prepare_dir(dir: &Path) -> io::Result<PathBuf> {
    prepare_dir_of(dir, own_uid())
}

/// [`prepare_dir`] for user `uid`.
fn prepare_dir_of(dir: &Path, uid: u32) -> io::Result<PathBuf> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let metadata = fs::symlink_metadata(dir)?;
    let ours = metadata.uid() == uid;
    if !metadata.is_dir() || !ours || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not private to this user", dir.display()),
        ));
    }
    fs::canonicalize(dir)
}

fn own_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// The user whose process is at the other end of `stream`.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    Ok(rustix::net::sockopt::socket_peercred(stream)?.uid.as_raw())
}

/// The user whose process is at the other end of `stream`.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let (uid, _) = nix::unistd::getpeereid(stream).map_err(io::Error::from)?;
    Ok(uid.as_raw())
}

/// The flags of every client write: no `SIGPIPE` where a flag can say so.
#[cfg(any(target_os = "linux", target_os = "android"))]
const SEND_FLAGS: SendFlags = SendFlags::NOSIGNAL;

/// The flags of every client write; [`no_sigpipe`] keeps `SIGPIPE` away instead.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SEND_FLAGS: SendFlags = SendFlags::empty();

/// Makes writes to `stream` fail with `EPIPE` instead of raising `SIGPIPE`, where the socket and
/// not the write carries that choice.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the socket option can fail on other hosts"
)]
fn no_sigpipe(_stream: &UnixStream) -> io::Result<()> {
    Ok(())
}

/// Makes writes to `stream` fail with `EPIPE` instead of raising `SIGPIPE`, where the socket and
/// not the write carries that choice.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn no_sigpipe(stream: &UnixStream) -> io::Result<()> {
    Ok(rustix::net::sockopt::set_socket_nosigpipe(stream, true)?)
}

/// The first `rxapi` that can run among [`daemon_candidates`], and for a [`Rights::Marked`]
/// process the installation's alone. The answer is absolute because the daemon starts in `/`.
/// A candidate that is there but cannot run is passed over; the one found is started, and a
/// failure to start it is not answered with a later one.
fn find_daemon() -> Result<PathBuf, TransportError> {
    // A current directory that cannot be read, as after a host has dropped to a user that may
    // not enter it, leaves only the relative directories of `PATH` out.
    let here = std::env::current_dir().ok();
    // A marked process starts only the installation's `rxapi`: the running program's directory
    // and `PATH` are its caller's to choose.
    let marked = rights() == Rights::Marked;
    daemon_candidates(
        crate::module_path::own_file(),
        std::env::current_exe().ok().filter(|_| !marked),
        &std::env::var_os("PATH")
            .filter(|_| !marked)
            .unwrap_or_default(),
        here.as_deref(),
    )
    .into_iter()
    .find(|candidate| candidate.is_file() && access(candidate, Access::EXEC_OK).is_ok())
    .ok_or_else(|| TransportError::Unavailable("no rxapi executable found".to_owned()))
}

/// Where a client looks for `rxapi`, in order (`r[util.macrospace.service.deviation.309]`): `bin` beside
/// the directory of `module`, the file this code is loaded from, with the links in its path
/// resolved, as an installation lays out `lib` and `bin`; the directory of `program`, the running
/// program (Deviation 309); and each directory of `path`, a relative one taken from `here`, and
/// passed over where there is no `here`.
fn daemon_candidates(
    module: Option<PathBuf>,
    program: Option<PathBuf>,
    path: &std::ffi::OsStr,
    here: Option<&Path>,
) -> Vec<PathBuf> {
    // The directory is resolved and `..` is left to the file system, so that a module directory
    // at the root still has a `bin` beside it.
    let installed = module
        .and_then(|file| fs::canonicalize(file).ok())
        .and_then(|file| Some(file.parent()?.join("..").join("bin").join("rxapi")));
    let beside = program.and_then(|exe| Some(exe.parent()?.join("rxapi")));
    installed
        .into_iter()
        .chain(beside)
        .chain(std::env::split_paths(path).filter_map(|dir| {
            if dir.is_absolute() {
                Some(dir.join("rxapi"))
            } else {
                Some(here?.join(dir).join("rxapi"))
            }
        }))
        .collect()
}

/// How this process may use the service (`r[util.macrospace.service.raised.deviation.310]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rights {
    /// It runs with the rights of whoever started it, and uses the service its environment names.
    Plain,
    /// The system marks it as started set-user-id or set-group-id, but its real and effective ids
    /// are the same, as after a host that root started drops to another user, or after a
    /// set-user-id host sets its real ids to its effective ones: it uses [`marked_dir`] and the
    /// installation's `rxapi`, and nothing of its environment.
    Marked,
    /// It runs with rights that whoever started it lacks: its real and effective user or group
    /// differ, or Linux started it in secure mode, as it does for a program with file
    /// capabilities too. It uses no service.
    Raised,
}

fn rights() -> Rights {
    use rustix::process::{getegid, geteuid, getgid, getuid};
    if getuid() != geteuid() || getgid() != getegid() || started_secure() {
        Rights::Raised
    } else if marked() {
        Rights::Marked
    } else {
        Rights::Plain
    }
}

/// The service directory of a [`Rights::Marked`] process of user `uid`: a fixed one under `/tmp`,
/// which [`prepare_dir`] takes only as a directory that `uid` owns and no one else can use, and
/// not as a link.
fn marked_dir(uid: u32) -> PathBuf {
    PathBuf::from(format!("/tmp/correxxt-{uid}"))
}

/// Whether the kernel's auxiliary vector for this process sets `AT_SECURE`; `false` where it
/// cannot be read.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn started_secure() -> bool {
    std::fs::read("/proc/self/auxv").is_ok_and(|auxv| secure_in(&auxv))
}

/// Other systems have no secure mode that is read here: their real and effective ids decide.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn started_secure() -> bool {
    false
}

/// Whether Apple's system marks this process as started set-user-id or set-group-id, which it
/// does after a process that root started changes its ids too, and still does after the process
/// has set its real ids to its effective ones.
#[cfg(target_vendor = "apple")]
fn marked() -> bool {
    crate::set_id::started_raised()
}

/// Other systems have no such mark that is read here.
#[cfg(not(target_vendor = "apple"))]
fn marked() -> bool {
    false
}

/// Whether `auxv`, an auxiliary vector as `/proc/<pid>/auxv` lists it, pairs of native words up
/// to the pair of type 0, sets `AT_SECURE` (type 23) to anything but 0.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "android", test)),
    expect(dead_code, reason = "only Linux lists the vector in a file")
)]
fn secure_in(auxv: &[u8]) -> bool {
    const AT_SECURE: usize = 23;
    const WORD: usize = size_of::<usize>();
    let (pairs, _) = auxv.as_chunks::<{ 2 * WORD }>();
    let word = |bytes: &[u8]| bytes.try_into().map_or(0, usize::from_ne_bytes);
    pairs
        .iter()
        .map(|pair| (word(&pair[..WORD]), word(&pair[WORD..])))
        .take_while(|&(kind, _)| kind != 0)
        .any(|(kind, value)| kind == AT_SECURE && value != 0)
}

/// Set in the environment of an `rxapi` a client starts: that process starts the daemon as a
/// child of its own and exits at once, so the daemon is no child of the client, whose program
/// may wait for any child of its process (`SysWait`).
pub const DETACH_VARIABLE: &str = "REXX_API_DETACH";

fn start_daemon(daemon: &Path, dir: &Path) -> Result<(), TransportError> {
    let mut command = Command::new(daemon);
    // A marked process's environment is its caller's, so the service gets none of it.
    if rights() == Rights::Marked {
        command.env_clear();
    }
    command
        .env("REXX_API_DIR", dir)
        .env(DETACH_VARIABLE, "1")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Started under the lock and waited for outside it, so that a client
    // thread does not hold up descriptor creation while the service starts.
    let status = crate::inheritance::spawning(|| command.spawn())
        .and_then(|mut child| child.wait())
        .map_err(|error| unavailable(&error))?;
    if status.success() {
        Ok(())
    } else {
        Err(TransportError::Unavailable(format!(
            "rxapi could not start the service: {status}"
        )))
    }
}

/// In an `rxapi` a client started, starts the daemon from this executable with the arguments
/// given and without [`DETACH_VARIABLE`], answering whether it did; the caller exits at once.
pub fn detach() -> Option<io::Result<()>> {
    std::env::var_os(DETACH_VARIABLE)?;
    let spawned = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(std::env::args_os().skip(1))
            .env_remove(DETACH_VARIABLE)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });
    Some(spawned.map(drop))
}

fn unavailable(error: &io::Error) -> TransportError {
    TransportError::Unavailable(error.to_string())
}

/// Refuses `dir` where its socket path does not fit ([`TransportError::TooLong`]): checked before
/// anything is made in it, so a refused directory is neither created nor served.
pub fn check_fits(dir: &Path) -> Result<(), TransportError> {
    if socket_fits(dir) {
        Ok(())
    } else {
        Err(TransportError::TooLong {
            dir: dir.display().to_string(),
            socket: socket_path(&resolved(dir), PROTOCOL_VERSION)
                .display()
                .to_string(),
        })
    }
}

/// `dir` made private, as [`prepare_dir`] makes it, or why it is refused. A process with raised
/// rights is refused every directory (`r[util.macrospace.service.raised.deviation.310]`).
fn private(dir: &Path) -> Result<PathBuf, TransportError> {
    // The service directory, the service running in it and the program that starts one are all
    // the caller's to choose, so a client with rights the caller lacks would run the caller's
    // macros, exits and queues with those rights.
    if rights() == Rights::Raised {
        return Err(TransportError::Raised);
    }
    check_fits(dir)?;
    prepare_dir(dir).map_err(|error| {
        // A directory that is there and refused for its owner or mode, as against one that
        // could not be made.
        if error.kind() == io::ErrorKind::PermissionDenied && fs::symlink_metadata(dir).is_ok() {
            TransportError::NotPrivate {
                dir: dir.display().to_string(),
            }
        } else {
            unavailable(&error)
        }
    })
}

#[expect(clippy::disallowed_methods, reason = "a real start's real deadline")]
fn now() -> Instant {
    Instant::now()
}

#[expect(clippy::disallowed_methods, reason = "a real start's real backoff")]
fn pause() {
    std::thread::sleep(Duration::from_millis(5));
}

/// Writes all of `bytes` without raising `SIGPIPE` in the embedding process.
fn send_all(stream: &UnixStream, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match send(stream, bytes, SEND_FLAGS) {
            Ok(sent) => bytes = &bytes[sent..],
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Calls in flight, by call number.
#[derive(Default)]
struct Calls {
    next: u64,
    waiting: HashMap<u64, Giver<Reply>>,
    closed: bool,
}

type SharedCalls = Arc<Mutex<Calls>>;

fn lock_calls(calls: &Mutex<Calls>) -> MutexGuard<'_, Calls> {
    calls.lock().expect("the critical sections cannot panic")
}

/// Delivers replies until the connection ends, then fails every call in flight.
fn read_replies(stream: Reserved<UnixStream>, calls: SharedCalls) {
    while let Ok(Some((call, body))) = wire::read_frame(&mut &*stream) {
        let Ok(reply) = wire::decode_reply(&body) else {
            break;
        };
        if let Some(waiter) = lock_calls(&calls).waiting.remove(&call) {
            waiter.give(reply);
        }
    }
    let mut calls = lock_calls(&calls);
    calls.closed = true;
    calls.waiting.clear();
}

/// Why a connect attempt failed.
enum ConnectFailure {
    /// Nothing answered, or what did went away.
    Absent(io::Error),
    Refused {
        theirs: u32,
    },
    /// Another user's process answered.
    Foreign {
        uid: u32,
    },
}

impl ConnectFailure {
    fn into_error(self, version: u32) -> TransportError {
        match self {
            ConnectFailure::Absent(error) => unavailable(&error),
            ConnectFailure::Refused { theirs } => TransportError::Refused {
                ours: version,
                theirs,
            },
            ConnectFailure::Foreign { uid } => TransportError::Foreign { uid },
        }
    }
}

/// One connection to a daemon.
///
/// Concurrent calls share it, tagged by call number, so its one identity owns every registration
/// the process makes. When the connection fails it stays failed.
pub struct Unix {
    stream: Mutex<Reserved<UnixStream>>,
    calls: SharedCalls,
    reader: Option<JoinHandle<()>>,
}

impl Unix {
    /// Connects to the service in `dir`, starting it if nothing answers.
    pub fn connect_or_start(dir: &Path) -> Result<Unix, TransportError> {
        let dir = private(dir)?;
        match Unix::attempt(&dir, PROTOCOL_VERSION, own_uid()) {
            Err(ConnectFailure::Absent(_)) => {
                Unix::start_and_connect(&dir, &find_daemon()?, own_uid())
            }
            result => result.map_err(|failure| failure.into_error(PROTOCOL_VERSION)),
        }
    }

    /// As `connect_or_start`, with the executable to start.
    pub fn connect_or_start_with(dir: &Path, daemon: &Path) -> Result<Unix, TransportError> {
        Unix::start_and_connect(&private(dir)?, daemon, own_uid())
    }

    fn start_and_connect(dir: &Path, daemon: &Path, uid: u32) -> Result<Unix, TransportError> {
        let deadline = now() + START_TIMEOUT;
        let mut next_start = now();
        // A start that fails is retried until the deadline, as one whose service never answers
        // is (Resolution 9); the error then names the failed start where there was one.
        let mut failed_start = None;
        loop {
            let error = match Unix::attempt(dir, PROTOCOL_VERSION, uid) {
                Ok(connected) => return Ok(connected),
                Err(ConnectFailure::Absent(error)) => error,
                Err(failure) => return Err(failure.into_error(PROTOCOL_VERSION)),
            };
            let time = now();
            if time >= deadline {
                return Err(failed_start.unwrap_or_else(|| unavailable(&error)));
            }
            if time >= next_start {
                failed_start = start_daemon(daemon, dir).err();
                next_start = time + RESPAWN_INTERVAL;
            }
            pause();
        }
    }

    /// Connects to a running service speaking `version`, starting nothing.
    pub fn connect_version(dir: &Path, version: u32) -> Result<Unix, TransportError> {
        Unix::attempt(&private(dir)?, version, own_uid())
            .map_err(|failure| failure.into_error(version))
    }

    /// Connects to the service in the private `dir`, which must run as `uid`.
    fn attempt(dir: &Path, version: u32, uid: u32) -> Result<Unix, ConnectFailure> {
        // Made close-on-exec apart from the call where the host has no
        // `SOCK_CLOEXEC`, so as one turn.
        let stream = reserve(
            crate::inheritance::creating(|| UnixStream::connect(socket_path(dir, version)))
                .map_err(ConnectFailure::Absent)?,
        );
        no_sigpipe(&stream).map_err(ConnectFailure::Absent)?;
        let peer = peer_uid(&stream).map_err(ConnectFailure::Absent)?;
        if peer != uid {
            return Err(ConnectFailure::Foreign { uid: peer });
        }
        handshake(&stream, version)?;
        let reader_stream = reserve(stream.try_clone().map_err(ConnectFailure::Absent)?);
        let calls = SharedCalls::default();
        let reader = {
            let calls = Arc::clone(&calls);
            std::thread::Builder::new()
                .name("rexx-api".to_owned())
                .spawn(crate::threads::counted(move || {
                    read_replies(reader_stream, calls)
                }))
                .map_err(ConnectFailure::Absent)?
        };
        Ok(Unix {
            stream: Mutex::new(stream),
            calls,
            reader: Some(reader),
        })
    }

    /// Stops the service in `dir`, answering whether one was running. Returns once it closed
    /// this connection, by which time it has removed its socket.
    pub fn stop(dir: &Path) -> Result<bool, TransportError> {
        Unix::stop_version(dir, PROTOCOL_VERSION)
    }

    /// As `stop`, for the service speaking `version`.
    pub fn stop_version(dir: &Path, version: u32) -> Result<bool, TransportError> {
        Unix::stop_as(&private(dir)?, version, own_uid())
    }

    fn stop_as(dir: &Path, version: u32, uid: u32) -> Result<bool, TransportError> {
        let mut client = match Unix::attempt(dir, version, uid) {
            Ok(client) => client,
            Err(ConnectFailure::Absent(_)) => return Ok(false),
            Err(failure) => return Err(failure.into_error(version)),
        };
        client
            .send(0, &wire::encode_stop())
            .map_err(|error| unavailable(&error))?;
        if let Some(reader) = client.reader.take() {
            let _ = reader.join();
        }
        Ok(true)
    }

    fn send(&self, call: u64, body: &[u8]) -> io::Result<()> {
        let stream = self.stream.lock().expect("sends cannot panic");
        send_all(&stream, &wire::frame(call, body))
    }
}

fn handshake(stream: &UnixStream, version: u32) -> Result<(), ConnectFailure> {
    let absent = ConnectFailure::Absent;
    // The timeout is set before the `hello` goes out. A service of another version answers and
    // closes at once, and macOS then fails `setsockopt` on the closed socket with `EINVAL`, which
    // would turn a refusal into an absent service.
    stream
        .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .map_err(absent)?;
    send_all(stream, &wire::hello(version)).map_err(absent)?;
    let mut welcome = [0; wire::WELCOME_LENGTH];
    (&*stream).read_exact(&mut welcome).map_err(absent)?;
    match wire::read_welcome(&welcome) {
        // Only an accepting service keeps the connection open, so only here can the timeout still
        // be cleared.
        (true, _) => stream.set_read_timeout(None).map_err(absent),
        (false, theirs) => Err(ConnectFailure::Refused { theirs }),
    }
}

impl Transport for Unix {
    fn call_cancellable(
        &self,
        request: Request,
        token: &CancelToken,
    ) -> Result<Reply, TransportError> {
        let lost = || TransportError::Unavailable("the connection is closed".to_owned());
        let mut started = token.started();
        if started.cancelled {
            return Ok(Reply::Cancelled);
        }
        let (sender, receiver) = answer();
        let call = {
            let mut calls = lock_calls(&self.calls);
            if calls.closed {
                return Err(lost());
            }
            calls.next += 1;
            let call = calls.next;
            calls.waiting.insert(call, sender);
            call
        };
        started.call = Some(call);
        if self.send(call, &wire::encode_request(&request)).is_err() {
            lock_calls(&self.calls).waiting.remove(&call);
            return Err(lost());
        }
        drop(started);
        receiver.wait().ok_or_else(lost)
    }
}

impl Drop for Unix {
    fn drop(&mut self) {
        if let Ok(stream) = self.stream.get_mut() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(api: Option<&str>, xdg: Option<&str>) -> PathBuf {
        choose_dir(api.map(Into::into), xdg.map(Into::into), Path::new("/t"), 7)
    }

    /// The installation's `bin` comes first, found from the module's file with the links in its
    /// path resolved, then the program's directory, then `PATH`, whose relative directory is taken
    /// from the current one.
    #[test]
    // spec: util.macrospace.service.deviation.309
    fn rxapi_is_looked_for_in_the_installation_then_beside_the_program_then_on_path() {
        let root = std::env::temp_dir().join(format!("correxxt-candidates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("install/lib")).expect("a lib directory");
        fs::write(root.join("install/lib/librexx.so"), b"").expect("a library file");
        fs::create_dir_all(root.join("links")).expect("a directory for links");
        std::os::unix::fs::symlink(root.join("install/lib"), root.join("links/lib"))
            .expect("a linked directory");
        std::os::unix::fs::symlink(
            root.join("install/lib/librexx.so"),
            root.join("links/librexx.so"),
        )
        .expect("a linked library");
        let root = fs::canonicalize(&root).expect("the root resolved");
        let bin = root.join("install/lib/../bin/rxapi");
        for module in [
            "install/lib/librexx.so",
            "links/lib/librexx.so",
            "links/librexx.so",
        ] {
            assert_eq!(
                daemon_candidates(
                    Some(root.join(module)),
                    Some(PathBuf::from("/opt/app/host")),
                    std::ffi::OsStr::new("/usr/bin:tools"),
                    Some(Path::new("/work")),
                ),
                [
                    bin.clone(),
                    PathBuf::from("/opt/app/rxapi"),
                    PathBuf::from("/usr/bin/rxapi"),
                    PathBuf::from("/work/tools/rxapi"),
                ],
                "{module}"
            );
        }
        // A module the system does not name, or whose file is gone, leaves the other two.
        for module in [None, Some(root.join("install/lib/gone.so"))] {
            assert_eq!(
                daemon_candidates(
                    module,
                    Some(PathBuf::from("/opt/app/host")),
                    std::ffi::OsStr::new("/usr/bin"),
                    Some(Path::new("/work")),
                ),
                [
                    PathBuf::from("/opt/app/rxapi"),
                    PathBuf::from("/usr/bin/rxapi")
                ]
            );
        }
        // With no current directory to read, a relative directory of `PATH` is passed over.
        assert_eq!(
            daemon_candidates(None, None, std::ffi::OsStr::new("/usr/bin:tools"), None),
            [PathBuf::from("/usr/bin/rxapi")]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// **`AT_SECURE` is read from the auxiliary vector**: set where its value is not 0, and not
    /// where it is 0, is missing, or follows the pair that ends the vector.
    #[test]
    // spec: util.macrospace.service.raised.deviation.310
    fn the_secure_flag_is_read_from_the_auxiliary_vector() {
        let vector = |pairs: &[(usize, usize)]| -> Vec<u8> {
            pairs
                .iter()
                .flat_map(|&(kind, value)| [kind.to_ne_bytes(), value.to_ne_bytes()])
                .flatten()
                .collect()
        };
        assert!(secure_in(&vector(&[(6, 4096), (23, 1), (0, 0)])));
        assert!(!secure_in(&vector(&[(6, 4096), (23, 0), (0, 0)])));
        assert!(!secure_in(&vector(&[(6, 4096), (0, 0)])));
        assert!(!secure_in(&vector(&[(0, 0), (23, 1)])));
        assert!(!secure_in(&[]));
    }

    /// **This test process runs without raised rights**, so the run of the others looks
    /// everywhere.
    #[test]
    fn a_plain_process_has_no_raised_rights() {
        assert_eq!(rights(), Rights::Plain);
    }

    /// **A marked process's directory is a fixed one of its user's**, named by nothing in the
    /// environment.
    #[test]
    fn a_marked_process_has_a_fixed_directory() {
        assert_eq!(marked_dir(501), Path::new("/tmp/correxxt-501"));
    }

    #[test]
    fn the_directory_comes_from_the_override_then_xdg_then_temp() {
        assert_eq!(dir(Some("/a"), Some("/x")), Path::new("/a"));
        assert_eq!(dir(None, Some("/x")), Path::new("/x/correxxt"));
        assert_eq!(dir(None, None), Path::new("/t/correxxt-7"));
        assert_eq!(dir(Some(""), Some("")), Path::new("/t/correxxt-7"));
    }

    /// A runtime directory whose socket path cannot be bound is passed over for the temp
    /// directory's, but a set `REXX_API_DIR` is chosen whatever its length, for
    /// [`check_fits`] to refuse.
    #[test]
    fn only_the_runtime_directory_is_passed_over_for_its_length() {
        let long = format!("/{}", "d".repeat(120));
        let long_xdg = format!("/{}", "x".repeat(120));
        assert_eq!(dir(Some(&long), Some("/x")), PathBuf::from(&long));
        assert_eq!(dir(Some(&long), Some(&long_xdg)), PathBuf::from(&long));
        assert_eq!(dir(None, Some(&long_xdg)), PathBuf::from("/t/correxxt-7"));
        assert!(matches!(
            check_fits(Path::new(&long)),
            Err(TransportError::TooLong { dir, .. }) if dir == long
        ));
        let fits = format!("/{}", "d".repeat(80));
        assert_eq!(dir(Some(&fits), None), PathBuf::from(&fits));
        assert_eq!(check_fits(Path::new(&fits)), Ok(()));
    }

    /// A directory too long for its socket is refused before it is made: connecting, starting
    /// and stopping all answer [`TransportError::TooLong`] and leave nothing behind.
    #[test]
    fn a_directory_too_long_for_its_socket_is_refused_and_not_made() {
        let root = std::env::temp_dir().join(format!("rxapi-long-{}", std::process::id()));
        let long = root.join("d".repeat(120));
        let too_long = |result: Result<(), TransportError>| {
            matches!(result, Err(TransportError::TooLong { .. }))
        };
        assert!(too_long(Unix::connect_or_start(&long).map(drop)));
        assert!(too_long(
            Unix::connect_or_start_with(&long, Path::new("/nonexistent/rxapi")).map(drop)
        ));
        assert!(too_long(Unix::stop(&long).map(drop)));
        assert!(!root.exists(), "nothing is made for a refused directory");
    }

    /// A directory is taken exactly when its socket can be bound, on both sides of the
    /// platform's limit, including a path that fills `sun_path` with no room for the NUL.
    #[test]
    fn a_directory_is_taken_exactly_when_its_socket_binds() {
        // Under the temp directory with its links resolved, so the path bound is the path
        // measured: macOS's lies under `/var`, a link to `/private/var`.
        let temp = fs::canonicalize(std::env::temp_dir()).expect("the temp directory");
        let root = temp.join(format!("rxapi-fit-{}", std::process::id()));
        let (mut taken, mut passed) = (0, 0);
        for length in 96..=116 {
            let base = root.join(length.to_string());
            let socket_len = |dir: &Path| socket_path(dir, PROTOCOL_VERSION).as_os_str().len();
            let pad = length - socket_len(&base.join("p")) + 1;
            let dir = base.join("p".repeat(pad));
            assert_eq!(socket_len(&dir), length);
            fs::create_dir_all(&dir).expect("a directory");
            let binds =
                std::os::unix::net::UnixListener::bind(socket_path(&dir, PROTOCOL_VERSION)).is_ok();
            assert_eq!(socket_fits(&dir), binds, "a socket path of {length} bytes");
            if binds { taken += 1 } else { passed += 1 }
        }
        let _ = fs::remove_dir_all(&root);
        assert!(
            taken > 0 && passed > 0,
            "the lengths cross the limit: {taken} {passed}"
        );
    }

    /// A directory reached through a link is measured where the link leads, which is where
    /// [`prepare_dir`] puts the socket: a short link to a long directory does not fit, and a
    /// directory below it that does not exist yet is measured there too.
    #[test]
    fn a_directory_behind_a_link_is_measured_where_it_leads() {
        let root = std::env::temp_dir().join(format!("rxapi-link-{}", std::process::id()));
        let long = root.join("l".repeat(100));
        fs::create_dir_all(&long).expect("a long directory");
        let link = root.join("s");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&long, &link).expect("a link");
        let through = link.join("api");
        assert!(
            std::os::unix::net::SocketAddr::from_pathname(socket_path(&through, PROTOCOL_VERSION))
                .is_ok(),
            "the path through the link is short enough"
        );
        assert!(!socket_fits(&through), "the path it leads to is not");
        assert_eq!(
            resolved(&through),
            fs::canonicalize(&long).expect("the target").join("api")
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// A `..` after a directory that does not exist yet steps back to where creating the
    /// directories puts it, and a link after it is resolved: a path through a missing directory
    /// and back to a short link to a long directory does not fit either.
    #[test]
    fn a_parent_step_after_a_missing_directory_is_resolved() {
        let root = std::env::temp_dir().join(format!("rxapi-up-{}", std::process::id()));
        let long = root.join("l".repeat(100));
        fs::create_dir_all(&long).expect("a long directory");
        let link = root.join("s");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&long, &link).expect("a link");
        let through = root.join("missing").join("..").join("s").join("api");
        assert!(!socket_fits(&through), "the path it leads to does not fit");
        let target = fs::canonicalize(&long).expect("the target").join("api");
        assert_eq!(resolved(&through), target);
        assert_eq!(prepare_dir(&through).expect("the directory"), target);
        let _ = fs::remove_dir_all(&root);
    }

    /// A listener in a private directory, which `uid` here is never the owner of.
    fn foreign_listener(name: &str) -> (PathBuf, std::os::unix::net::UnixListener, u32) {
        let root = std::env::temp_dir().join(format!("rxapi-{name}-{}", std::process::id()));
        let dir = prepare_dir(&root.join("api")).expect("a private directory");
        let socket = socket_path(&dir, PROTOCOL_VERSION);
        let listener = std::os::unix::net::UnixListener::bind(socket).expect("a listener");
        listener.set_nonblocking(true).expect("non-blocking");
        (root, listener, own_uid() + 1)
    }

    fn assert_told_nothing(listener: &std::os::unix::net::UnixListener) {
        let (mut accepted, _) = listener.accept().expect("the attempt connected");
        accepted.set_nonblocking(true).expect("non-blocking");
        let mut byte = [0];
        match accepted.read(&mut byte) {
            Ok(0) => {}
            Ok(_) => panic!("the peer was sent bytes"),
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        }
    }

    #[test]
    fn a_service_of_another_user_is_an_error_not_an_absence() {
        let (root, listener, uid) = foreign_listener("foreign");
        let dir = root.join("api");
        let foreign = TransportError::Foreign { uid: own_uid() };

        assert_eq!(
            Unix::stop_as(&dir, PROTOCOL_VERSION, uid).err(),
            Some(foreign.clone())
        );
        assert_told_nothing(&listener);
        let starting = Unix::start_and_connect(&dir, Path::new("/nonexistent"), uid);
        assert_eq!(starting.err(), Some(foreign.clone()));
        assert_told_nothing(&listener);
        assert_eq!(foreign.status(), crate::message::code::NO_SERVICE);

        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn socket_names_carry_the_version() {
        assert_ne!(
            socket_path(Path::new("/d"), 1),
            socket_path(Path::new("/d"), 2)
        );
        assert_ne!(lock_path(Path::new("/d"), 1), lock_path(Path::new("/d"), 2));
    }

    #[test]
    fn a_directory_others_can_reach_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("rxapi-unit-{}", std::process::id()));
        let private = root.join("private");
        fs::create_dir_all(&root).expect("the temp directory");

        let prepared = prepare_dir(&private).expect("a new directory is private");
        assert_eq!(
            fs::metadata(&prepared).expect("metadata").mode() & 0o777,
            0o700
        );

        fs::set_permissions(&private, fs::Permissions::from_mode(0o755)).expect("chmod");
        let error = prepare_dir(&private).expect_err("a shared directory");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

        fs::remove_dir_all(&root).expect("cleanup");
    }

    /// **A directory made beforehand by another user, or put there as a link, is refused**, as
    /// a [`marked_dir`] under `/tmp` could be: a private directory of another user, a link to a
    /// private directory of this user's, and one that others can write to.
    #[test]
    fn a_directory_prepared_beforehand_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("rxapi-before-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let private = root.join("private");
        prepare_dir(&private).expect("a private directory");

        let foreign = prepare_dir_of(&private, own_uid() + 1).expect_err("another user's");
        assert_eq!(foreign.kind(), io::ErrorKind::PermissionDenied);

        let link = root.join("link");
        std::os::unix::fs::symlink(&private, &link).expect("a link");
        let linked = prepare_dir(&link).expect_err("a link");
        assert_eq!(linked.kind(), io::ErrorKind::PermissionDenied);

        let open = root.join("open");
        fs::create_dir(&open).expect("a directory");
        fs::set_permissions(&open, fs::Permissions::from_mode(0o733)).expect("chmod");
        let written = prepare_dir(&open).expect_err("one others can write to");
        assert_eq!(written.kind(), io::ErrorKind::PermissionDenied);

        fs::remove_dir_all(&root).expect("cleanup");
    }
}

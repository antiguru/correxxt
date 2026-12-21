//! A real daemon, each test in its own `REXX_API_DIR`.

use std::io::{ErrorKind, Read, Write};
#[cfg(target_os = "linux")]
use std::io::{PipeReader, PipeWriter};
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use correxxt_cast::CastFrom;
use correxxt_rxapi::daemon::{self, Exit, Options};
use correxxt_rxapi::message::code::*;
use correxxt_rxapi::message::wire::{self, PROTOCOL_VERSION};
use correxxt_rxapi::message::{FIFO, NO_WAIT, Registry, Reply, Request, Timestamp, WAIT};
use correxxt_rxapi::transport::unix::{Unix, lock_path, prepare_dir, socket_path};
use correxxt_rxapi::transport::{CancelToken, Transport, TransportError};
use nix::sys::signal::{SigSet, SigmaskHow, Signal, sigprocmask};
#[cfg(target_os = "linux")]
use rustix::fs::{OFlags, fcntl_setfl};
#[cfg(target_os = "linux")]
use rustix::io::{FdFlags, fcntl_setfd, ioctl_fionread};
#[cfg(target_os = "linux")]
use rustix::process::{Pid, Resource, Rlimit, getrlimit, prlimit};

const DAEMON: &str = env!("CARGO_BIN_EXE_rxapi");
const CHILD_DIR: &str = "RXAPI_TEST_CHILD_DIR";

/// A private service directory, whose daemon is stopped on drop.
struct ServiceDir {
    root: PathBuf,
    dir: PathBuf,
}

impl ServiceDir {
    fn new() -> ServiceDir {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "rxapi-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("the temp directory is writable");
        let dir = root.join("api");
        ServiceDir { root, dir }
    }

    fn connect(&self) -> Unix {
        Unix::connect_or_start_with(&self.dir, Path::new(DAEMON)).expect("a daemon")
    }

    fn pid(&self) -> u32 {
        std::fs::read_to_string(lock_path(&self.dir, PROTOCOL_VERSION))
            .expect("a lock file")
            .trim()
            .parse()
            .expect("the lock file holds the pid")
    }

    fn rxapi(&self, args: &[&str]) -> Output {
        Command::new(DAEMON)
            .args(args)
            .env("REXX_API_DIR", &self.dir)
            .output()
            .expect("rxapi runs")
    }
}

impl Drop for ServiceDir {
    fn drop(&mut self) {
        let _ = Unix::stop(&self.dir);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn open(client: &impl Transport, queue: &str) -> Reply {
    client
        .call(Request::OpenQueue {
            name: Some(queue.as_bytes().to_vec()),
        })
        .expect("a reply")
}

fn delete(client: &impl Transport, queue: &str) -> Reply {
    client
        .call(Request::DeleteQueue {
            name: Some(queue.as_bytes().to_vec()),
        })
        .expect("a reply")
}

fn add_request(queue: &str, data: &[u8]) -> Request {
    Request::AddQueue {
        session: 1,
        name: Some(queue.as_bytes().to_vec()),
        data: data.to_vec(),
        flag: FIFO,
        time: Timestamp::default(),
    }
}

fn pull_request(queue: &str) -> Request {
    Request::PullQueue {
        session: 1,
        name: Some(queue.as_bytes().to_vec()),
        wait: WAIT,
    }
}

fn pulled_data(reply: Reply) -> Vec<u8> {
    match reply {
        Reply::Pulled {
            status: OK,
            item: Some(item),
        } => item.data,
        other => panic!("no item: {other:?}"),
    }
}

fn pause() {
    #[expect(clippy::disallowed_methods, reason = "polling a real daemon")]
    std::thread::sleep(Duration::from_millis(5));
}

/// Polls `condition` until it holds, for the seconds a loaded host may need.
fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    for _ in 0..4000 {
        if condition() {
            return;
        }
        pause();
    }
    panic!("never happened: {what}");
}

/// A delete refused with `QUEUE_ACCESS` is the only sign of a parked pull, so a probe that arrives
/// first deletes the queue. This reopens it, and `blocking_pull` retries a pull that met the gap.
fn wait_until_parked(client: &impl Transport, queue: &str) {
    eventually("the pull is parked", || {
        let parked = delete(client, queue) == Reply::Status(QUEUE_ACCESS);
        if !parked {
            open(client, queue);
        }
        parked
    });
}

fn blocking_pull(client: &impl Transport, queue: &str) -> Result<Reply, TransportError> {
    cancellable_pull(client, queue, &CancelToken::default())
}

fn cancellable_pull(
    client: &impl Transport,
    queue: &str,
    token: &CancelToken,
) -> Result<Reply, TransportError> {
    loop {
        client.call(Request::OpenQueue {
            name: Some(queue.as_bytes().to_vec()),
        })?;
        let reply = client.call_cancellable(pull_request(queue), token)?;
        let gap = Reply::Pulled {
            status: QUEUE_NOT_REGISTERED,
            item: None,
        };
        if reply != gap {
            return Ok(reply);
        }
    }
}

#[cfg(target_os = "linux")]
fn is_running(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}/comm")).exists()
        && std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| !stat.contains(") Z "))
}

/// Whether `pid` runs and is not a zombie, as `ps` reports its state.
#[cfg(not(target_os = "linux"))]
fn is_running(pid: u32) -> bool {
    Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|out| {
            out.status.success() && !String::from_utf8_lossy(&out.stdout).trim().starts_with('Z')
        })
}

fn kill(pid: u32) {
    let status = Command::new("kill")
        .arg("-9")
        .arg(pid.to_string())
        .status()
        .expect("kill runs");
    assert!(status.success());
    eventually("the daemon is dead", || !is_running(pid));
}

fn stdout_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Runs the `#[ignore]`d test `name` of this binary as a separate client process.
fn spawn_child(name: &str, service: &ServiceDir) -> Child {
    Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", name, "--ignored", "--nocapture"])
        .env(CHILD_DIR, &service.dir)
        .stdout(Stdio::null())
        .spawn()
        .expect("the child starts")
}

/// A client that speaks the protocol by hand, so a test controls what it reads and when it closes.
fn raw_client(dir: &Path) -> UnixStream {
    let mut stream = UnixStream::connect(socket_path(dir, PROTOCOL_VERSION)).expect("the socket");
    stream
        .write_all(&wire::hello(PROTOCOL_VERSION))
        .expect("the hello");
    let mut welcome = [0; wire::WELCOME_LENGTH];
    stream.read_exact(&mut welcome).expect("the welcome");
    assert!(wire::read_welcome(&welcome).0);
    stream
}

fn send_raw(stream: &mut UnixStream, call: u64, request: &Request) {
    stream
        .write_all(&wire::frame(call, &wire::encode_request(request)))
        .expect("the frame");
}

fn read_raw(stream: &mut UnixStream) -> (u64, Reply) {
    let (call, body) = wire::read_frame(stream)
        .expect("a frame")
        .expect("an open connection");
    (call, wire::decode_reply(&body).expect("a reply"))
}

/// Parks a pull on `stream`: the owner handles one connection's frames in order, so the reply to
/// the frame after it proves it parked.
fn park_raw(stream: &mut UnixStream, queue: &str) {
    send_raw(stream, 1, &pull_request(queue));
    let probe = Request::QueueExists {
        name: Some(queue.as_bytes().to_vec()),
    };
    send_raw(stream, 2, &probe);
    assert_eq!(read_raw(stream), (2, Reply::Status(OK)));
}

fn take_now(client: &impl Transport, queue: &str) -> Option<Vec<u8>> {
    let pull = Request::PullQueue {
        session: 1,
        name: Some(queue.as_bytes().to_vec()),
        wait: NO_WAIT,
    };
    match client.call(pull).expect("a reply") {
        Reply::Pulled {
            status: OK,
            item: Some(item),
        } => Some(item.data),
        _ => None,
    }
}

/// Review Focus 1.
#[test]
fn racing_starters_end_with_one_daemon() {
    let service = Arc::new(ServiceDir::new());
    let barrier = Arc::new(Barrier::new(8));
    let starters: Vec<_> = (0..8)
        .map(|_| {
            let service = Arc::clone(&service);
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                service.connect()
            })
        })
        .collect();
    let clients: Vec<Unix> = starters
        .into_iter()
        .map(|starter| starter.join().expect("a starter"))
        .collect();

    let created = clients
        .iter()
        .filter(|client| {
            open(*client, "one")
                == Reply::QueueOpened {
                    status: OK,
                    duplicate: Some(false),
                }
        })
        .count();
    assert_eq!(created, 1, "every client reached the same state");
    assert!(is_running(service.pid()));
    assert_eq!(service.rxapi(&[]).status.code(), Some(13));
}

/// Review Focus 3.
#[test]
fn a_killed_daemon_gives_clean_errors_and_the_next_connect_restarts() {
    let service = ServiceDir::new();
    let client = Arc::new(service.connect());
    open(&*client, "q");
    let blocked = {
        let client = Arc::clone(&client);
        std::thread::spawn(move || blocking_pull(&*client, "q"))
    };
    wait_until_parked(&*client, "q");
    let pid = service.pid();

    kill(pid);

    let error = blocked
        .join()
        .expect("the blocked thread ends")
        .expect_err("the pull cannot succeed");
    assert_eq!(error.status(), NO_SERVICE);
    let error = client
        .call(Request::QueueExists { name: None })
        .expect_err("a connected client stays disconnected");
    assert_eq!(error.status(), NO_SERVICE);

    let fresh = service.connect();
    assert_ne!(service.pid(), pid);
    assert_eq!(
        open(&fresh, "q"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(false),
        },
        "a new daemon holds nothing"
    );
    assert_eq!(
        client
            .call(Request::QueueExists { name: None })
            .expect_err("the old connection stays closed")
            .status(),
        NO_SERVICE
    );
}

/// A daemon that is a child of this test, killed outright if the test ends without it having
/// stopped.
struct OwnDaemon(Child);

impl Drop for OwnDaemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Whether a `SIGTERM` sent to `pid` now waits for the daemon's handling: the signal is blocked in
/// the main thread, where Linux keeps it pending whatever its disposition. The daemon blocks it
/// there before it starts a thread, so every thread it starts holds it blocked too.
#[cfg(target_os = "linux")]
fn holds_sigterm(pid: u32) -> bool {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).expect("its status");
    let mask = |field: &str| {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix(field)?.strip_prefix(":\t"))
            .expect("the field");
        u64::from_str_radix(line, 16).expect("a hexadecimal mask")
    };
    let sigterm = 1_u64 << (libc::SIGTERM - 1);
    mask("SigBlk") & sigterm != 0
}

/// How a client that starts the daemon may leave it `SIGTERM`: blocked, or ignored. Both survive
/// an `exec`.
#[derive(Clone, Copy, Debug)]
enum Holding {
    Blocked,
    Ignored,
}

impl Holding {
    /// A command that runs the daemon, in this process's place, with the signal held this way.
    fn daemon(self, dir: &Path) -> Command {
        let mut command = match self {
            // No shell sets a signal mask, so this test binary sets it and runs the daemon.
            Holding::Blocked => {
                let mut command = Command::new(std::env::current_exe().expect("the test binary"));
                command.args([
                    "--exact",
                    "child_runs_the_daemon_with_sigterm_blocked",
                    "--ignored",
                    "--nocapture",
                ]);
                command.env(CHILD_DIR, dir);
                command
            }
            // An empty trap ignores the signal, and `exec` keeps it ignored.
            Holding::Ignored => {
                let mut command = Command::new("sh");
                command.args(["-c", r#"trap '' TERM; exec "$0""#, DAEMON]);
                command
            }
        };
        command
            .env("REXX_API_DIR", dir)
            .env("REXX_API_IDLE_MS", "600000")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        command
    }
}

#[test]
#[ignore = "the starter of tests that run the daemon with SIGTERM blocked"]
fn child_runs_the_daemon_with_sigterm_blocked() {
    std::env::var_os(CHILD_DIR).expect("run by a parent test");
    sigprocmask(
        SigmaskHow::SIG_BLOCK,
        Some(&SigSet::from(Signal::SIGTERM)),
        None,
    )
    .expect("the signal is blocked");
    let error = Command::new(DAEMON).exec();
    panic!("the daemon does not start: {error}");
}

/// Whether `pid` runs the daemon, and not whatever started it, as `ps` names its program.
fn runs_the_daemon(pid: u32) -> bool {
    Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|out| {
            out.status.success()
                && Path::new(String::from_utf8_lossy(&out.stdout).trim()).file_name()
                    == Path::new(DAEMON).file_name()
        })
}

/// Fills the pipe that `input` writes to, all but `room` bytes at the end of its last page, and
/// answers its capacity. Linux gives a pipe its room a page at a time, and adds a short write to
/// the last page only where the whole write fits there, so a write longer than `room` then waits
/// for a reader.
#[cfg(target_os = "linux")]
fn fill_leaving(output: &mut PipeReader, input: &mut PipeWriter, room: usize) -> usize {
    const PAGE: usize = 4096;
    let page = [b'.'; PAGE];
    fcntl_setfl(&*input, OFlags::NONBLOCK).expect("a non-blocking pipe");
    let mut capacity = 0;
    loop {
        match input.write(&page) {
            Ok(written) => capacity += written,
            Err(error) if error.kind() == ErrorKind::WouldBlock => break,
            Err(error) => panic!("the pipe refuses a write: {error}"),
        }
    }
    output
        .read_exact(&mut [0; PAGE])
        .expect("the first page is read");
    input
        .write_all(&page[..PAGE - room])
        .expect("a page of its own");
    fcntl_setfl(&*input, OFlags::empty()).expect("a blocking pipe");
    capacity
}

/// A daemon a client started can hold `SIGTERM` blocked or ignored, because both survive an
/// `exec`: the signal then stopped nothing. It stops the daemon cleanly, with its socket removed,
/// whichever of the two it was started with. On Linux the signal is sent once `/proc` shows the
/// daemon holding it, so the test does not depend on when the daemon takes it over; elsewhere it
/// relies on the daemon taking it over before it makes its socket, which
/// `sigterm_sent_as_the_socket_appears_stops_the_daemon` checks on Linux.
///
/// With the signal ignored, the daemon's reset of its disposition to the default is what keeps
/// it pending where an ignored signal is thrown away though blocked, as macOS does. Linux keeps
/// it pending, so there only the block is tested.
#[test]
fn sigterm_stops_a_daemon_that_started_with_it_blocked_or_ignored() {
    for how in [Holding::Blocked, Holding::Ignored] {
        let service = ServiceDir::new();
        let child = how
            .daemon(&service.dir)
            .stdout(Stdio::null())
            .spawn()
            .expect("the daemon starts");
        let pid = child.id();
        let mut daemon = OwnDaemon(child);
        let socket = socket_path(&service.dir, PROTOCOL_VERSION);
        eventually("the daemon listens", || socket.exists());
        assert!(
            runs_the_daemon(pid),
            "pid {pid} is not the daemon this test started"
        );
        #[cfg(target_os = "linux")]
        eventually(&format!("the daemon holds the signal ({how:?})"), || {
            holds_sigterm(pid)
        });

        let status = Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status()
            .expect("kill runs");
        assert!(status.success());

        let mut ended = None;
        eventually(&format!("the daemon stops ({how:?})"), || {
            ended = daemon.0.try_wait().expect("the daemon can be waited for");
            ended.is_some()
        });
        assert!(
            ended.is_some_and(|status| status.success()),
            "{how:?}: {ended:?}"
        );
        assert!(!socket.exists(), "{how:?}: the socket is removed");
    }
}

/// Whoever signals a daemon may remove its directory at once, as a cleanup that stops a daemon
/// and then deletes the directory does. The signal still stops it, without the directory or its
/// socket, and the directory stays gone. The daemon starts with the signal blocked, so that one
/// arriving between the socket's bind and the daemon taking the signal over waits for it instead
/// of ending the process outright.
#[test]
fn sigterm_stops_a_daemon_whose_directory_is_gone() {
    let service = ServiceDir::new();
    let child = Holding::Blocked
        .daemon(&service.dir)
        .stdout(Stdio::null())
        .spawn()
        .expect("the daemon starts");
    let pid = child.id();
    let mut daemon = OwnDaemon(child);
    let socket = socket_path(&service.dir, PROTOCOL_VERSION);
    eventually("the daemon listens", || socket.exists());
    std::fs::remove_dir_all(&service.dir).expect("the directory is removed");

    let status = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()
        .expect("kill runs");
    assert!(status.success());

    let mut ended = None;
    eventually("the daemon stops", || {
        ended = daemon.0.try_wait().expect("the daemon can be waited for");
        ended.is_some()
    });
    assert!(ended.is_some_and(|status| status.success()), "{ended:?}");
    assert!(!service.dir.exists(), "the directory is made again");
}

/// A client finds a daemon by its socket, and may signal it as soon as the socket exists. The
/// daemon takes the stopping signals over before it makes the socket, so that signal stops it,
/// though the daemon started with it ignored. The test holds the daemon just after its bind: the
/// daemon reports that it listens once it has bound, and its output is a pipe the test has left
/// room in for the earlier reports only.
#[cfg(target_os = "linux")]
#[test]
fn sigterm_sent_as_the_socket_appears_stops_the_daemon() {
    let service = ServiceDir::new();
    let dir = prepare_dir(&service.dir).expect("the directory");
    let before_bind = format!(
        "rxapi: lockfile path is {}\nrxapi: lockfile lock acquired\nrxapi: service path is {}\n",
        lock_path(&dir, PROTOCOL_VERSION).display(),
        socket_path(&dir, PROTOCOL_VERSION).display(),
    );
    let (mut output, mut input) = std::io::pipe().expect("a pipe");
    let capacity = fill_leaving(&mut output, &mut input, before_bind.len());
    let child = Command::new("env")
        .args(["--ignore-signal=TERM", DAEMON])
        .env("REXX_API_DIR", &service.dir)
        .env("REXX_API_IDLE_MS", "600000")
        .stdin(Stdio::null())
        .stdout(input)
        .stderr(Stdio::null())
        .spawn()
        .expect("env starts the daemon");
    let pid = child.id();
    let mut daemon = OwnDaemon(child);
    let socket = socket_path(&service.dir, PROTOCOL_VERSION);
    eventually("the daemon listens", || socket.exists());
    assert_eq!(
        ioctl_fionread(&output).expect("the bytes in the pipe"),
        u64::cast_from(capacity),
        "the daemon has reported only what comes before its bind"
    );

    let status = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()
        .expect("kill runs");
    assert!(status.success());
    let reports = std::thread::spawn(move || {
        let mut all = Vec::new();
        output.read_to_end(&mut all).expect("the reports");
        all
    });

    let mut ended = None;
    eventually("the daemon stops", || {
        ended = daemon.0.try_wait().expect("the daemon can be waited for");
        ended.is_some()
    });
    assert!(ended.is_some_and(|status| status.success()), "{ended:?}");
    assert!(!socket.exists(), "the socket is removed");
    let reports = String::from_utf8(reports.join().expect("the reader")).expect("text");
    assert!(
        reports.ends_with(&format!(
            "{before_bind}rxapi: service successfully started; listening\n\
             rxapi: service stopped and lockfile released; exiting\n"
        )),
        "{reports}"
    );
}

/// Review Focus 4.
#[test]
fn a_stale_socket_does_not_block_the_next_start() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let socket = socket_path(&service.dir, PROTOCOL_VERSION);
    let lock = lock_path(&service.dir, PROTOCOL_VERSION);
    drop(UnixListener::bind(&socket).expect("a socket nobody serves"));
    std::fs::write(&lock, "999999\n").expect("a stale lock file");
    assert!(socket.exists());

    let client = service.connect();

    assert_eq!(
        open(&client, "q"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(false),
        }
    );
    assert_ne!(service.pid(), 999999);
}

/// The adjacent refusal: what occupies the path is not a socket, so it is not ours to remove.
#[test]
fn a_file_at_the_service_path_is_refused_and_kept() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let socket = socket_path(&service.dir, PROTOCOL_VERSION);
    std::fs::write(&socket, "not a socket").expect("a plain file");

    let output = service.rxapi(&[]);

    assert_eq!(output.status.code(), Some(13));
    assert_eq!(
        stdout_lines(&output).last().map(String::as_str),
        Some("rxapi: service is locked by another rxapi instance; exiting")
    );
    assert_eq!(
        std::fs::read_to_string(&socket).expect("the file"),
        "not a socket"
    );
}

fn own_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

fn serve_version(dir: PathBuf, version: u32) -> std::thread::JoinHandle<Exit> {
    serve_backlog(dir, version, daemon::MAX_BACKLOG)
}

fn serve_backlog(dir: PathBuf, version: u32, backlog: usize) -> std::thread::JoinHandle<Exit> {
    std::thread::spawn(move || {
        daemon::serve(&Options {
            dir: &dir,
            version,
            uid: own_uid(),
            backlog,
            dry_run: false,
            idle_grace: Duration::from_secs(60),
            close_inherited: false,
            stop_on_signal: false,
            report: &|_| {},
        })
        .expect("the other version serves")
    })
}

fn connect_version(dir: &Path, version: u32) -> Unix {
    let mut connected = None;
    eventually("the other version listens", || {
        connected = Unix::connect_version(dir, version).ok();
        connected.is_some()
    });
    connected.expect("connected")
}

/// A directory anyone can write may hold anyone's socket, so nothing connects to it.
#[test]
fn a_shared_directory_is_refused_before_any_connect() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let listener =
        UnixListener::bind(socket_path(&service.dir, PROTOCOL_VERSION)).expect("a squatter");
    listener.set_nonblocking(true).expect("non-blocking");
    std::fs::set_permissions(&service.dir, std::fs::Permissions::from_mode(0o777)).expect("chmod");

    let refused = |result: Result<(), TransportError>| {
        let error = result.expect_err("a shared directory");
        assert_eq!(error.status(), NO_SERVICE);
        let connected = listener.accept().map(|_| ()).map_err(|error| error.kind());
        assert_eq!(connected, Err(ErrorKind::WouldBlock), "{error}");
    };
    refused(Unix::connect_or_start(&service.dir).map(drop));
    refused(Unix::connect_version(&service.dir, PROTOCOL_VERSION).map(drop));
    refused(Unix::stop(&service.dir).map(drop));

    let output = service.rxapi(&["--stop"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        listener.accept().map(|_| ()).map_err(|error| error.kind()),
        Err(ErrorKind::WouldBlock)
    );

    std::fs::set_permissions(&service.dir, std::fs::Permissions::from_mode(0o700)).expect("chmod");
}

/// A directory too long for its socket is refused by the daemon itself, started or stopped by
/// hand, as it is by a client: it fails, says why, and makes nothing.
#[test]
fn the_daemon_refuses_a_directory_too_long_for_its_socket() {
    let mut service = ServiceDir::new();
    service.dir = service.root.join("d".repeat(120));
    for args in [&[][..], &["--stop"][..]] {
        let output = service.rxapi(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.starts_with(&format!(
                "rxapi: the service directory {} is too long: its socket path ",
                service.dir.display()
            )),
            "{args:?}: {stderr}"
        );
        assert!(!service.dir.exists(), "{args:?} makes nothing");
    }
}

/// The daemon's half of the peer check, with this test standing in for the other user.
#[test]
fn a_connection_from_another_user_is_dropped() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let listening = Arc::new(AtomicBool::new(false));
    let dir = service.dir.clone();
    let flag = Arc::clone(&listening);
    std::thread::spawn(move || {
        let report = |line: &str| {
            if line.ends_with("listening") {
                flag.store(true, Ordering::SeqCst);
            }
        };
        daemon::serve(&Options {
            dir: &dir,
            version: PROTOCOL_VERSION,
            uid: own_uid() + 1,
            backlog: daemon::MAX_BACKLOG,
            dry_run: false,
            idle_grace: Duration::from_secs(60),
            close_inherited: false,
            stop_on_signal: false,
            report: &report,
        })
    });
    eventually("the daemon listens", || listening.load(Ordering::SeqCst));

    let refused = Unix::connect_version(&service.dir, PROTOCOL_VERSION);

    assert!(matches!(refused, Err(TransportError::Unavailable(_))));
}

#[cfg(target_os = "linux")]
fn limit_threads(pid: u32, limit: Rlimit) {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .expect("a positive pid");
    prlimit(Some(pid), Resource::Nproc, limit).expect("prlimit");
}

/// `RLIMIT_NPROC` counts the whole user, so a limit of 0 fails every `clone` in that daemon alone.
/// Setting another process's limit needs `prlimit`.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_out_of_threads_drops_that_connection_and_keeps_serving() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "held");
    let pid = service.pid();
    let inherited = getrlimit(Resource::Nproc);
    limit_threads(
        pid,
        Rlimit {
            current: Some(0),
            maximum: inherited.maximum,
        },
    );

    let refused = Unix::connect_version(&service.dir, PROTOCOL_VERSION);

    limit_threads(pid, inherited);
    assert!(matches!(refused, Err(TransportError::Unavailable(_))));
    let later = Unix::connect_version(&service.dir, PROTOCOL_VERSION).expect("still listening");
    assert_eq!(
        open(&later, "held"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(true),
        },
        "the state survived"
    );
    assert_eq!(service.pid(), pid);
    assert_eq!(
        open(&client, "held"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(true),
        },
    );
}

/// Replies to this client's requests pile up behind a socket it does not read. It can only fill
/// its own socket, everyone else is served, and nothing it asked for is dropped.
#[test]
fn a_client_that_stops_reading_stops_being_read() {
    const REQUESTS: u64 = 5000;
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let daemon = serve_backlog(service.dir.clone(), PROTOCOL_VERSION, 64 << 10);
    let held = connect_version(&service.dir, PROTOCOL_VERSION);
    let add = Request::AddMacro {
        name: b"m".to_vec(),
        image: vec![7; 16 << 10],
        position: 1,
    };
    assert_eq!(held.call(add).expect("a reply"), Reply::Status(OK));
    let mut stalled = raw_client(&service.dir);
    stalled
        .set_write_timeout(Some(Duration::from_secs(1)))
        .expect("a timeout");
    let resolve = wire::frame(
        0,
        &wire::encode_request(&Request::ResolveMacro {
            name: b"m".to_vec(),
        }),
    );

    let sent = (0..REQUESTS)
        .take_while(|_| stalled.write_all(&resolve).is_ok())
        .count();

    assert!(u64::cast_from(sent) < REQUESTS, "the service read them all");
    open(&held, "others are served");
    for _ in 0..sent {
        assert!(matches!(
            read_raw(&mut stalled).1,
            Reply::MacroImage { status: OK, .. }
        ));
    }

    drop(stalled);
    Unix::stop_version(&service.dir, PROTOCOL_VERSION).expect("the daemon stops");
    assert_eq!(daemon.join().expect("the daemon"), Exit::Stopped);
}

#[test]
#[ignore = "the client half of two tests, run with a chosen PATH"]
fn child_starts_the_daemon_from_path() {
    let dir = PathBuf::from(std::env::var_os(CHILD_DIR).expect("run by a parent test"));
    let client = Unix::connect_or_start(&dir).expect("a daemon found on PATH");
    assert_eq!(
        open(&client, "q"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(false),
        }
    );
}

/// Runs the client half in `service`'s root, with `path` as its `PATH`.
fn start_from_path(service: &ServiceDir, path: &str) -> bool {
    let bin = service.root.join("bin");
    std::fs::create_dir(&bin).expect("a directory");
    std::os::unix::fs::symlink(DAEMON, bin.join("rxapi")).expect("the link");
    Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "child_starts_the_daemon_from_path"])
        .args(["--ignored", "--nocapture"])
        .env(CHILD_DIR, &service.dir)
        .env("PATH", path)
        .current_dir(&service.root)
        .stdout(Stdio::null())
        .status()
        .expect("the child runs")
        .success()
}

/// The daemon starts in `/`, where a relative entry would mean something else.
#[test]
fn a_relative_path_entry_finds_the_daemon() {
    let service = ServiceDir::new();
    assert!(start_from_path(&service, "bin"));
}

#[test]
fn the_search_continues_past_an_rxapi_that_cannot_run() {
    let service = ServiceDir::new();
    let first = service.root.join("first");
    std::fs::create_dir(&first).expect("a directory");
    std::fs::write(first.join("rxapi"), "not a program").expect("a plain file");
    let bare = service.root.join("first/bare");
    std::fs::create_dir(&bare).expect("a directory");
    std::fs::create_dir(bare.join("rxapi")).expect("a directory of that name");

    assert!(start_from_path(&service, "first/bare:first:bin"));
}

/// A daemon a client started keeps none of the client's descriptors. Its descriptors are listed
/// from `/proc`.
#[cfg(target_os = "linux")]
#[test]
fn a_started_daemon_does_not_keep_inherited_descriptors() {
    let service = ServiceDir::new();
    let (inherited, _peer) = UnixStream::pair().expect("a pair");
    fcntl_setfd(&inherited, FdFlags::empty()).expect("inheritable");
    let label = std::fs::read_link(format!("/proc/self/fd/{}", inherited.as_raw_fd()))
        .expect("the descriptor's label");

    let _client = service.connect();

    let held: Vec<PathBuf> = std::fs::read_dir(format!("/proc/{}/fd", service.pid()))
        .expect("the daemon's descriptors")
        .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
        .collect();
    assert!(!held.contains(&label), "{held:?}");
}

/// The number of descriptors the daemon `service` runs has open, from `/proc`.
#[cfg(target_os = "linux")]
fn daemon_descriptors(service: &ServiceDir) -> usize {
    std::fs::read_dir(format!("/proc/{}/fd", service.pid()))
        .expect("the daemon's descriptors")
        .count()
}

/// A connection holds one descriptor in the daemon, from its welcome until the client goes.
#[cfg(target_os = "linux")]
#[test]
fn a_connection_is_one_descriptor_in_the_daemon() {
    let service = ServiceDir::new();
    let _client = service.connect();
    let before = daemon_descriptors(&service);

    let stream = raw_client(&service.dir);
    assert_eq!(daemon_descriptors(&service), before + 1);

    drop(stream);
    eventually("the daemon closes the connection", || {
        daemon_descriptors(&service) == before
    });
}

/// Review Focus 5.
#[test]
fn another_protocol_version_gets_its_own_socket_and_daemon() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let old_version = PROTOCOL_VERSION + 1;
    let old_daemon = serve_version(service.dir.clone(), old_version);
    let old_client = connect_version(&service.dir, old_version);
    open(&old_client, "q");

    let client = service.connect();

    assert_eq!(
        open(&client, "q"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(false),
        },
        "this version has its own daemon"
    );
    assert!(socket_path(&service.dir, old_version).exists());
    assert!(socket_path(&service.dir, PROTOCOL_VERSION).exists());
    assert_ne!(
        socket_path(&service.dir, old_version),
        socket_path(&service.dir, PROTOCOL_VERSION)
    );
    assert_eq!(
        open(&old_client, "q"),
        Reply::QueueOpened {
            status: OK,
            duplicate: Some(true),
        },
        "the old daemon keeps serving its clients"
    );

    drop(old_client);
    Unix::stop_version(&service.dir, old_version).expect("the old daemon stops");
    assert_eq!(old_daemon.join().expect("the old daemon"), Exit::Stopped);
}

/// A version mismatch reached by another route: here, a socket under the wrong name.
#[test]
fn a_daemon_of_another_version_on_our_socket_is_a_clean_refusal() {
    let service = ServiceDir::new();
    prepare_dir(&service.dir).expect("the directory");
    let other = PROTOCOL_VERSION + 1;
    let daemon = serve_version(service.dir.clone(), other);
    let held = connect_version(&service.dir, other);
    std::fs::rename(
        socket_path(&service.dir, other),
        socket_path(&service.dir, PROTOCOL_VERSION),
    )
    .expect("the rename");

    let error = Unix::connect_or_start_with(&service.dir, Path::new(DAEMON))
        .err()
        .expect("the versions differ");

    assert_eq!(
        error,
        TransportError::Refused {
            ours: PROTOCOL_VERSION,
            theirs: other,
        }
    );
    assert_eq!(error.status(), NO_SERVICE);

    std::fs::rename(
        socket_path(&service.dir, PROTOCOL_VERSION),
        socket_path(&service.dir, other),
    )
    .expect("the rename back");
    Unix::stop_version(&service.dir, other).expect("the daemon stops");
    assert_eq!(daemon.join().expect("the daemon"), Exit::Stopped);
    drop(held);
}

#[test]
#[ignore = "the client half of two tests, run through spawn_child"]
fn child_pulls_from_shared() {
    let dir = PathBuf::from(std::env::var_os(CHILD_DIR).expect("run by spawn_child"));
    let client = Unix::connect_or_start_with(&dir, Path::new(DAEMON)).expect("a daemon");
    let item = pulled_data(blocking_pull(&client, "shared").expect("a reply"));
    assert_eq!(item, b"from the parent");
}

#[test]
fn two_processes_add_and_block_on_one_queue() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "shared");
    let mut child = spawn_child("child_pulls_from_shared", &service);
    wait_until_parked(&client, "shared");

    assert_eq!(
        client
            .call(add_request("shared", b"from the parent"))
            .expect("a reply"),
        Reply::Status(OK)
    );

    assert!(child.wait().expect("the child").success());
    assert_eq!(delete(&client, "shared"), Reply::Status(OK));
}

/// Review Focus 2, across a real kill.
#[test]
fn a_killed_blocked_process_leaves_its_queue_deletable_and_the_daemon_alive() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "shared");
    let mut child = spawn_child("child_pulls_from_shared", &service);
    wait_until_parked(&client, "shared");
    let pid = service.pid();

    child.kill().expect("the kill");
    child.wait().expect("the child");

    eventually("the waiter is forgotten", || {
        delete(&client, "shared") != Reply::Status(QUEUE_ACCESS)
    });
    assert!(is_running(pid));
    assert_eq!(
        client
            .call(Request::QueueExists {
                name: Some(b"shared".to_vec())
            })
            .expect("the daemon answers"),
        Reply::Status(QUEUE_NOT_REGISTERED)
    );
}

#[test]
#[ignore = "the client half of a test, run through spawn_child"]
fn child_closes_waiters_under_adds() {
    let dir = PathBuf::from(std::env::var_os(CHILD_DIR).expect("run by spawn_child"));
    let client = Unix::connect_or_start_with(&dir, Path::new(DAEMON)).expect("a daemon");
    open(&client, "q");
    for round in 0..3000_u32 {
        let mut waiter = raw_client(&dir);
        park_raw(&mut waiter, "q");
        drop(waiter);

        let data = round.to_le_bytes();
        assert_eq!(
            client.call(add_request("q", &data)).expect("a reply"),
            Reply::Status(OK)
        );

        let mut item = None;
        eventually("the item is back", || {
            item = take_now(&client, "q");
            item.is_some()
        });
        assert_eq!(item.as_deref(), Some(&data[..]), "round {round}");
    }
}

/// The add can reach the owner before the closed waiter's `Closed` event, so the item is handed
/// to a connection that is already gone. The order is a race, hence the rounds. A separate process
/// because a sibling test's `fork` holds the waiter's descriptor open for an instant, and a write
/// to a peer that is not yet closed succeeds.
#[test]
fn an_item_handed_to_a_closed_waiter_stays_in_the_queue() {
    let service = ServiceDir::new();
    let mut child = spawn_child("child_closes_waiters_under_adds", &service);
    assert!(child.wait().expect("the child").success());
}

/// The `lineIn` wait a signal must end, on a connection other threads go on using.
#[test]
fn a_cancelled_pull_returns_and_leaves_the_connection_and_queue_usable() {
    let service = ServiceDir::new();
    let client = Arc::new(service.connect());
    open(&*client, "q");
    let token = CancelToken::default();
    let blocked = {
        let (client, token) = (Arc::clone(&client), token.clone());
        std::thread::spawn(move || cancellable_pull(&*client, "q", &token))
    };
    wait_until_parked(&*client, "q");

    client.cancel(&token).expect("the cancel is delivered");

    eventually("the pull returns", || blocked.is_finished());
    let reply = blocked.join().expect("the puller");
    assert_eq!(reply, Ok(Reply::Cancelled));
    assert_eq!(
        client.call(add_request("q", b"later")).expect("a reply"),
        Reply::Status(OK)
    );
    assert_eq!(take_now(&*client, "q").as_deref(), Some(&b"later"[..]));
    assert_eq!(delete(&*client, "q"), Reply::Status(OK));
}

#[test]
fn a_token_cancelled_first_stops_its_call_starting() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "q");
    let token = CancelToken::default();

    client.cancel(&token).expect("nothing to deliver");

    assert_eq!(
        client.call_cancellable(pull_request("q"), &token),
        Ok(Reply::Cancelled)
    );
    assert_eq!(delete(&client, "q"), Reply::Status(OK), "nothing parked");
}

#[test]
fn a_cancel_after_the_reply_is_harmless() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "q");
    client.call(add_request("q", b"a")).expect("a reply");
    let token = CancelToken::default();

    let reply = client.call_cancellable(pull_request("q"), &token);
    client.cancel(&token).expect("a no-op");

    assert_eq!(pulled_data(reply.expect("a reply")), b"a");
    assert_eq!(delete(&client, "q"), Reply::Status(OK));
}

#[test]
fn a_blocked_thread_does_not_delay_another_threads_calls() {
    let service = ServiceDir::new();
    let client = Arc::new(service.connect());
    open(&*client, "q");
    let blocked: Vec<_> = (0..2)
        .map(|_| {
            let client = Arc::clone(&client);
            std::thread::spawn(move || blocking_pull(&*client, "q"))
        })
        .collect();
    wait_until_parked(&*client, "q");

    for data in [&b"a"[..], b"b"] {
        assert_eq!(
            client.call(add_request("q", data)).expect("a reply"),
            Reply::Status(OK)
        );
    }

    let mut items: Vec<Vec<u8>> = blocked
        .into_iter()
        .map(|thread| pulled_data(thread.join().expect("a puller").expect("a reply")))
        .collect();
    items.sort();
    assert_eq!(items, [b"a", b"b"]);
}

#[test]
fn the_daemon_exits_when_nobody_is_connected_and_it_holds_nothing() {
    let service = ServiceDir::new();
    let socket = socket_path(&service.dir, PROTOCOL_VERSION);
    let client = service.connect();
    let pid = service.pid();
    open(&client, "q");
    drop(client);

    let client = service.connect();
    assert_eq!(service.pid(), pid, "a held queue keeps the daemon up");
    assert_eq!(delete(&client, "q"), Reply::Status(OK));
    assert!(is_running(pid), "a connected client keeps the daemon up");
    let other = service.connect();
    drop(client);
    assert_eq!(
        other
            .call(Request::QueueExists {
                name: Some(b"q".to_vec())
            })
            .expect("still served"),
        Reply::Status(QUEUE_NOT_REGISTERED)
    );

    drop(other);
    eventually("the daemon exits", || !is_running(pid));
    assert!(!socket.exists(), "the daemon removes its socket");
}

#[test]
fn a_registration_keeps_the_daemon_up_after_its_registrant_ends() {
    let service = ServiceDir::new();
    let register = Request::Register {
        registry: Registry::Function,
        name: b"F".to_vec(),
        library: b"lib".to_vec(),
        procedure: b"F".to_vec(),
        user_area: None,
        owner_only: false,
    };
    let client = service.connect();
    let pid = service.pid();
    assert_eq!(client.call(register).expect("a reply"), Reply::Status(OK));
    drop(client);

    let later = service.connect();

    assert_eq!(service.pid(), pid);
    let query = Request::QueryRegistration {
        registry: Registry::Function,
        name: b"f".to_vec(),
        library: Vec::new(),
    };
    assert!(matches!(
        later.call(query).expect("a reply"),
        Reply::Registration { status: OK, .. }
    ));
}

#[test]
fn a_daemon_nobody_connects_to_exits_after_its_grace() {
    let service = ServiceDir::new();
    let output = Command::new(DAEMON)
        .env("REXX_API_DIR", &service.dir)
        .env("REXX_API_IDLE_MS", "50")
        .output()
        .expect("rxapi runs");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout_lines(&output).last().map(String::as_str),
        Some("rxapi: service stopped and lockfile released; exiting")
    );
}

#[test]
fn large_items_and_the_daemons_timestamp_arrive() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "big");
    let data = vec![b'x'; 50_000_000];

    assert_eq!(
        client.call(add_request("big", &data)).expect("a reply"),
        Reply::Status(OK)
    );

    let Reply::Pulled {
        status: OK,
        item: Some(item),
    } = client.call(pull_request("big")).expect("a reply")
    else {
        panic!("no item");
    };
    assert_eq!(item.data, data);
    assert!(
        item.time.year >= 126,
        "stamped by the daemon: {:?}",
        item.time
    );
    assert!((1..=31).contains(&item.time.day));
}

#[test]
fn rxapi_prints_what_the_test_group_relies_on_when_the_lock_is_held() {
    let service = ServiceDir::new();
    let client = service.connect();

    let output = service.rxapi(&[]);

    assert_eq!(output.status.code(), Some(13));
    let lock = lock_path(&service.dir, PROTOCOL_VERSION);
    assert_eq!(
        stdout_lines(&output),
        [
            format!(
                "rxapi: lockfile path is {}",
                std::fs::canonicalize(&lock).expect("the lock").display()
            ),
            "rxapi: lockfile is locked by another rxapi instance; exiting".to_owned(),
        ]
    );
    drop(client);
}

#[test]
fn rxapi_dryrun_and_unknown_arguments_print_their_lines() {
    let service = ServiceDir::new();

    let output = service.rxapi(&["--dryrun", "extra"]);

    assert_eq!(output.status.code(), Some(0));
    let lines = stdout_lines(&output);
    assert_eq!(lines[0], "rxapi: dryrun");
    assert_eq!(lines[1], "rxapi: no args allowed");
    assert!(lines[2].starts_with("rxapi: lockfile path is "));
    assert_eq!(lines[3], "rxapi: lockfile lock acquired");
    assert!(lines[4].starts_with("rxapi: service path is "));
    assert_eq!(
        lines[5],
        "rxapi: service stopped and lockfile released; exiting"
    );
    assert_eq!(lines.len(), 6);
    assert!(!socket_path(&service.dir, PROTOCOL_VERSION).exists());
}

#[test]
fn rxapi_stop_stops_a_daemon_holding_state_and_clients_see_a_clean_error() {
    let service = ServiceDir::new();
    let client = service.connect();
    open(&client, "q");
    let pid = service.pid();

    let output = service.rxapi(&["--stop"]);

    assert_eq!(output.status.code(), Some(0));
    eventually("the daemon exits", || !is_running(pid));
    assert_eq!(
        client
            .call(Request::QueueExists { name: None })
            .expect_err("the daemon is gone")
            .status(),
        NO_SERVICE
    );
}

#[test]
fn rxapi_stop_with_nothing_running_is_quiet_success() {
    let service = ServiceDir::new();
    let output = service.rxapi(&["--stop"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(!lock_path(&service.dir, PROTOCOL_VERSION).exists());
}

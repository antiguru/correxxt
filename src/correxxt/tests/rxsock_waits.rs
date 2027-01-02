//! An `rxsock` call that would block waits off the baton: a pool thread
//! `poll`s its sockets, so the call answers as soon as they are ready, a
//! timed wait ends at its deadline, and an idle wait takes no CPU. Each
//! witness but one runs `rexx` in a subprocess and talks to it over loopback;
//! the one for two interpreter instances runs both in this process.
//!
//! Every test here depends on a wall-clock boundary, so they run in the
//! `wall-clock` group, one at a time.

#![expect(clippy::disallowed_methods, reason = "this harness times real runs")]

#[path = "support/bounded.rs"]
mod bounded;
mod watchdog;

use std::io::{Read, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use bounded::Owned;

/// How long a test waits for the next of a child's lines, and for the rest of its output.
const BOUND: Duration = Duration::from_secs(60);

/// A program listening on a loopback port it prints, once, on its own line.
const LISTEN: &str = "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
     a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
     call SockBind s, 'a.'\ncall SockListen s, 1\ncall SockGetSockName s, 'n.'\n\
     say n.port\n";

/// `source` started under `rexx` in a directory of its own, with its
/// standard output piped.
fn start(name: &str, source: &str) -> (Owned, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rxsock-waits-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join(format!("{name}.rex"));
    std::fs::write(&file, format!("{source}::requires 'rxsock' LIBRARY\n")).expect("the probe");
    let child = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("rexx starts");
    (Owned::new(child), dir)
}

/// A child's output, read on a thread of its own so that a wait for it can be bounded. A wait
/// that runs out fails the test with what was read so far; the child is then killed when its
/// [`Owned`] guard is dropped.
struct Out {
    lines: Receiver<std::io::Result<String>>,
    read: String,
}

impl Out {
    /// The output of `child`, which must have been started with a piped stdout.
    fn of(child: &mut Owned) -> Out {
        Out::new(child.child().stdout.take().expect("piped stdout"))
    }

    fn new(stream: impl Read + Send + 'static) -> Out {
        // The only line reader of a child's output in this file: the scan in
        // `this_file_reads_and_runs_only_through_the_bounded_helpers` holds the rest to it.
        use std::io::{BufRead as _, BufReader};
        let (sent, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            loop {
                let mut text = String::new();
                match reader.read_line(&mut text) {
                    Ok(0) => break,
                    Ok(_) => {
                        if sent.send(Ok(text)).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = sent.send(Err(error));
                        break;
                    }
                }
            }
        });
        Out {
            lines,
            read: String::new(),
        }
    }

    /// The next raw line, newline and all, or `None` at the end of the output, waiting at most
    /// `bound` for it.
    fn next_within(&mut self, bound: Duration, what: &str) -> Option<String> {
        match self.lines.recv_timeout(bound) {
            Ok(Ok(text)) => {
                self.read.push_str(&text);
                Some(text)
            }
            Ok(Err(error)) => panic!("reading {what}: {error}; read so far:\n{}", self.read),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => {
                panic!("no {what} within {bound:?}; read so far:\n{}", self.read)
            }
        }
    }

    /// The next line, without its newline, waiting at most `bound` for it. The output ending
    /// first fails the test.
    fn line_within(&mut self, bound: Duration) -> String {
        match self.next_within(bound, "line") {
            Some(text) => text.trim_end().to_string(),
            None => panic!(
                "the output ended before a line; read so far:\n{}",
                self.read
            ),
        }
    }

    /// The next line, without its newline.
    fn line(&mut self) -> String {
        self.line_within(BOUND)
    }

    /// The rest of the output, up to its end, which must come within [`BOUND`].
    fn rest(&mut self) -> String {
        self.rest_within(BOUND)
    }

    /// The rest of the output, up to its end, which must come within `bound` of the call, however
    /// many lines arrive before it.
    fn rest_within(&mut self, bound: Duration) -> String {
        let deadline = Instant::now() + bound;
        let mut rest = String::new();
        while let Some(text) =
            self.next_within(deadline.saturating_duration_since(Instant::now()), "end")
        {
            rest.push_str(&text);
        }
        rest
    }
}

/// Ends `child` and removes `dir`.
fn finish(child: Owned, dir: &PathBuf) {
    drop(child);
    let _ = std::fs::remove_dir_all(dir);
}

/// Waits until `within` after `sent` for `child` to end, and kills it if it has not, so that
/// reading the rest of `out`, its stdout, ends. Answers its status and how long after `sent` it
/// ended, or `None` where it was killed, and the rest of `out`.
fn ended_within(
    child: &mut Owned,
    out: &mut Out,
    sent: Instant,
    within: Duration,
) -> (Option<(ExitStatus, Duration)>, String) {
    let mut ended = None;
    while sent.elapsed() < within {
        if let Some(status) = child.child().try_wait().expect("the child's state") {
            ended = Some((status, sent.elapsed()));
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if ended.is_none() {
        let _ = child.child().kill();
        let _ = child.child().wait();
    }
    (ended, out.rest())
}

/// Context switches, voluntary and not, of every thread of process `pid`. Another process's
/// per-thread counts are read from `/proc`, which only Linux has.
#[cfg(target_os = "linux")]
fn switches(pid: u32) -> u64 {
    let tasks = format!("/proc/{pid}/task");
    std::fs::read_dir(&tasks)
        .expect("the process's threads")
        .flatten()
        .map(|task| {
            std::fs::read_to_string(task.path().join("status"))
                .unwrap_or_default()
                .lines()
                .filter(|line| line.contains("ctxt_switches:"))
                .filter_map(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
                .sum::<u64>()
        })
        .sum()
}

/// A `SockRecv` blocked on a connected socket answers within a millisecond
/// of the peer's send, not at the next of a series of polls: the median
/// round trip of an echo, each send made a few milliseconds after the last
/// reply, is under 1 ms.
#[test]
fn a_blocked_receive_answers_as_the_data_arrives() {
    let (mut child, dir) = start(
        "echo",
        &format!(
            "{LISTEN}c = SockAccept(s)\n\
             do forever\n  if SockRecv(c, 'd', 100) <= 0 then leave\n  call SockSend c, d\nend\n"
        ),
    );
    let mut out = Out::of(&mut child);
    let port: u16 = out.line().parse().expect("a port");
    let mut trips = echo_trips(port, BOUND);
    finish(child, &dir);
    trips.sort();
    let median = trips[trips.len() / 2];
    assert!(
        median < Duration::from_millis(1),
        "the median round trip was {median:?}: {trips:?}"
    );
}

/// The round trips of one byte each to the echo at `port`, each sent a few milliseconds after the
/// last reply came. A reply that does not come within `bound` fails the test.
fn echo_trips(port: u16, bound: Duration) -> Vec<Duration> {
    let mut peer = TcpStream::connect(("127.0.0.1", port)).expect("a connection");
    peer.set_nodelay(true).expect("no delay");
    peer.set_read_timeout(Some(bound)).expect("a read timeout");
    let mut trips = Vec::new();
    let mut reply = [0u8; 8];
    for _ in 0..41 {
        std::thread::sleep(Duration::from_millis(3));
        let sent = Instant::now();
        peer.write_all(b"x").expect("the send");
        peer.read_exact(&mut reply[..1]).expect("the echo");
        trips.push(sent.elapsed());
    }
    trips
}

/// An echo that never replies fails the round trips at the bound rather than hanging the test:
/// the listener here accepts and then holds the connection without writing; the check must
/// answer well within the twenty seconds it is given.
#[test]
fn an_echo_that_never_replies_fails_at_the_bound() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
    let port = listener.local_addr().expect("its address").port();
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let waited = std::panic::catch_unwind(|| echo_trips(port, Duration::from_secs(1)));
        let _ = sent.send(waited.is_err());
    });
    let (_held, _) = listener.accept().expect("the connection");
    let failed = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the wait for the echo ends at its bound");
    assert!(failed, "the round trips answered with no echo");
}

/// `SockSelect` with a timeout and nothing ready answers 0 once the timeout
/// has passed, and promptly after it; the stem keeps its count, as the
/// oracle's does.
#[test]
fn a_select_with_a_timeout_ends_at_the_timeout() {
    let (mut child, dir) = start(
        "select",
        &format!(
            "{LISTEN}do 5\n  r.0 = 1; r.1 = s\n  t = .datetime~new\n\
             n = SockSelect('r.', '', '', 0.2)\n\
             say n r.0 (.datetime~new - t)~microseconds\nend\n"
        ),
    );
    let mut out = Out::of(&mut child);
    let _port = out.line();
    for _ in 0..5 {
        let answer = out.line();
        let words: Vec<&str> = answer.split_whitespace().collect();
        assert_eq!(words[..2], ["0", "1"], "{answer}");
        let took: u64 = words[2].parse().expect("microseconds");
        assert!(
            (200_000..240_000).contains(&took),
            "a 0.2 s select took {took} us"
        );
    }
    out.rest();
    finish(child, &dir);
}

/// A program blocked in `SockRecv` uses no CPU while it waits: over half a
/// second, its threads are switched in a handful of times at most, where a
/// wait that polled every 5 ms would be woken a hundred times.
/// It counts the process's context switches, which only Linux's `/proc` gives per thread.
#[cfg(target_os = "linux")]
#[test]
fn a_blocked_receive_does_not_wake_while_idle() {
    let (mut child, dir) = start(
        "idle",
        &format!(
            "{LISTEN}c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             call SockConnect c, 'n.'\nsay 'ready'\nr = SockRecv(c, 'd', 10)\n"
        ),
    );
    let mut out = Out::of(&mut child);
    let _port = out.line();
    assert_eq!(out.line(), "ready");
    std::thread::sleep(Duration::from_millis(200));
    let before = switches(child.child().id());
    std::thread::sleep(Duration::from_millis(500));
    let woken = switches(child.child().id()) - before;
    finish(child, &dir);
    assert!(woken < 20, "the idle wait was switched in {woken} times");
}

/// A `SockSelect` whose exception set holds an unconnected socket, which
/// `poll` reports as hung up whatever it is asked, waits out its timeout
/// without spinning: a hang-up answers no wait for priority data, and the
/// wait must not wake on it again and again.
/// It counts the process's context switches, which only Linux's `/proc` gives per thread.
#[cfg(target_os = "linux")]
#[test]
fn a_hung_up_exception_entry_does_not_spin_a_select() {
    let (mut child, dir) = start(
        "hangup",
        "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nsay 'ready'\n\
         e.0 = 1; e.1 = s\nn = SockSelect('', '', 'e.', 1)\nsay 'select' n e.0\n",
    );
    let mut out = Out::of(&mut child);
    assert_eq!(out.line(), "ready");
    std::thread::sleep(Duration::from_millis(200));
    let before = switches(child.child().id());
    std::thread::sleep(Duration::from_millis(500));
    let woken = switches(child.child().id()) - before;
    assert_eq!(out.line(), "select 0 1");
    finish(child, &dir);
    assert!(woken < 100, "the select was switched in {woken} times");
}

/// The threads of process `pid`.
#[cfg(target_os = "linux")]
fn threads(pid: u32) -> usize {
    std::fs::read_dir(format!("/proc/{pid}/task"))
        .expect("the process's threads")
        .count()
}

/// `count` activities each blocked in `SockRecv` on a datagram socket of its
/// own, started once the program has printed `base` and reported by `ready`
/// once all are in their receive; run under a descriptor limit that has room
/// for them.
#[cfg(target_os = "linux")]
fn start_receivers(name: &str, count: usize) -> (Owned, PathBuf) {
    let source = "parse arg n\nsay 'base'\ncall SysSleep 0.3\n\
         do i = 1 to n\n  s = SockSocket('AF_INET', 'SOCK_DGRAM', 0)\n\
         a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
         if SockBind(s, 'a.') \\= 0 then do; say 'bind' i errno; exit 1; end\n\
         .receiver~new~start('receive', s)\nend\n\
         do until .receiver~waiting = n; call SysSleep 0.05; end\n\
         call SysSleep 0.3\nsay 'ready'\ncall SysSleep 60\n\
         ::class receiver\n::method waiting class attribute\n\
         ::method arrived class\n  expose waiting\n  if \\var('waiting') then waiting = 0\n  waiting += 1\n\
         ::method receive\n  use arg s\n  .receiver~arrived\n  r = SockRecv(s, 'd', 10)\n";
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rxsock-waits-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join(format!("{name}.rex"));
    std::fs::write(&file, format!("{source}::requires 'rxsock' LIBRARY\n")).expect("the probe");
    let child = Command::new("sh")
        .arg("-c")
        .arg("ulimit -n 8192 && exec \"$0\" \"$@\"")
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .arg(count.to_string())
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("rexx starts");
    (Owned::new(child), dir)
}

/// A thousand activities blocked in `SockRecv` at once are served by the
/// one reactor thread the `rxsock` library started when it was loaded, not
/// a thread each: the process has no more threads with them waiting than
/// it had before the first. Linux only: elsewhere there is no reactor yet,
/// and each wait takes a pool thread.
#[cfg(target_os = "linux")]
#[test]
fn a_thousand_blocked_receives_share_one_thread() {
    let (mut child, dir) = start_receivers("thousand", 1000);
    let mut out = Out::of(&mut child);
    assert_eq!(out.line(), "base");
    let base = threads(child.child().id());
    assert_eq!(out.line(), "ready");
    let waiting = threads(child.child().id());
    finish(child, &dir);
    assert!(
        waiting <= base + 1,
        "{base} threads before the receives and {waiting} with them waiting"
    );
}

/// Two activities waiting on one socket -- a `SockSelect` for it to be
/// readable and a `SockRecv` peeking at it -- are both served when data
/// arrives: the reactor keeps one registration per descriptor with both
/// waiters on it.
#[test]
fn two_waits_on_one_socket_both_end() {
    let (mut child, dir) = start(
        "shared",
        &format!(
            "{LISTEN}c = SockAccept(s)\n\
             .both~new~start('selects', c)\n.both~new~start('peeks', c)\n\
             call SysSleep 0.3\nsay 'waiting'\n\
             ::class both\n\
             ::method selects\n  use arg c\n  r.0 = 1; r.1 = c\n\
               say 'select' SockSelect('r.', '', '') r.0\n\
             ::method peeks\n  use arg c\n\
               say 'peek' SockRecv(c, 'd', 100, 'MSG_PEEK') d\n"
        ),
    );
    let mut out = Out::of(&mut child);
    let port: u16 = out.line().parse().expect("a port");
    let mut peer = TcpStream::connect(("127.0.0.1", port)).expect("a connection");
    assert_eq!(out.line(), "waiting");
    peer.write_all(b"hello").expect("the send");
    let mut ended = [out.line(), out.line()];
    ended.sort();
    drop(peer);
    finish(child, &dir);
    assert_eq!(ended, ["peek 5 hello", "select 1 1"]);
}

/// A socket closed while an activity waits on it, and its number taken by a
/// new socket another activity then receives on, does not wedge the
/// reactor: the receive answers when its datagram arrives, and the first
/// wait still ends by its timeout. The receive waits in a `SockSelect`
/// with a 3 s timeout first, so that a wedged reactor fails the test rather
/// than hanging it.
#[test]
fn a_reused_descriptor_number_is_waited_on_afresh() {
    let (mut child, dir) = start(
        "reuse",
        "a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
         old = SockSocket('AF_INET', 'SOCK_DGRAM', 0)\ncall SockBind old, 'a.'\n\
         .waits~new~start('selects', old)\ncall SysSleep 0.2\ncall SockClose old\n\
         new = SockSocket('AF_INET', 'SOCK_DGRAM', 0)\ncall SockBind new, 'a.'\n\
         call SockGetSockName new, 'n.'\nsay (new = old) n.port\n\
         .waits~new~start('receives', new)\n\
         ::class waits\n\
         ::method selects\n  use arg s\n  r.0 = 1; r.1 = s\n\
           say 'select' SockSelect('r.', '', '', 2)\n\
         ::method receives\n  use arg s\n  q.0 = 1; q.1 = s\n\
           if SockSelect('q.', '', '', 3) = 0 then say 'recv timed out'\n\
           else say 'recv' SockRecv(s, 'd', 100) d\n",
    );
    let mut out = Out::of(&mut child);
    let reused = out.line();
    let words: Vec<&str> = reused.split_whitespace().collect();
    assert_eq!(
        words[0], "1",
        "the new socket took the old one's number: {reused}"
    );
    let port: u16 = words[1].parse().expect("a port");
    std::thread::sleep(Duration::from_millis(100));
    let peer = std::net::UdpSocket::bind("127.0.0.1:0").expect("a socket");
    let sent = Instant::now();
    peer.send_to(b"datagram", ("127.0.0.1", port))
        .expect("the send");
    let mut lines = Vec::new();
    while lines.len() < 2 {
        let next = out.line();
        if next.starts_with("recv") {
            assert!(
                sent.elapsed() < Duration::from_millis(500),
                "the receive answered {:?} after its datagram",
                sent.elapsed()
            );
        }
        lines.push(next);
    }
    finish(child, &dir);
    assert!(lines.contains(&"recv 8 datagram".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|line| line.starts_with("select")),
        "{lines:?}"
    );
}

/// A wait that a close from another activity ends answers as for a closed socket, without
/// looking at the socket again: a new listening socket that took the closed one's number, with
/// a connection pending, keeps the connection, and is not reported ready. Each run is bounded,
/// so a wait that goes on fails the test rather than hanging it.
///
/// The connect case waits on a listening socket whose queue is full: its backlog is `0` and
/// earlier connections fill it, so Linux drops the connect's requests and the connect waits.
/// The full case first sends without blocking until the socket takes nothing, and again until
/// it still takes nothing a tenth of a second later, so a peer that goes on taking data after
/// the first refusal, as Apple's loopback can, cannot leave room for the blocking send that
/// waits. The fill runs before the waiter starts, so the close cannot land in the middle of it.
/// The select case's count is written with blanks, and comes back as the number the failed call
/// writes it as.
#[test]
fn a_closed_wait_does_not_act_on_a_reused_number() {
    let program = "parse arg kind\n\
         a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
         s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\ncall SockBind s, 'a.'\n\
         call SockListen s, 5 * (kind \\= 'connect')\ncall SockGetSockName s, 'a.'\n\
         target = s\n\
         if kind = 'connect' then do\n\
           do i = 1 to 3\n\
             f.i = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             call SockIoctl f.i, 'FIONBIO', 1\n    call SockConnect f.i, 'a.'\n\
             call SysSleep 0.05\n  end\n\
           target = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nend\n\
         else if kind \\= 'accept' & kind \\= 'select' then do\n\
           target = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
           call SockConnect target, 'a.'\n  k = SockAccept(s)\nend\n\
         if kind = 'full' then do\n\
           call SockIoctl target, 'FIONBIO', 1\n\
           do forever\n\
             do while SockSend(target, copies('x', 65536)) > 0; end\n\
             call SysSleep 0.1\n\
             if SockSend(target, 'x') <= 0 then leave\n\
           end\n\
           call SockIoctl target, 'FIONBIO', 0\nend\n\
         w = .waiter~new~start(kind, target, a.port)\ncall SysSleep 0.5\n\
         call SockClose target\n\
         n = SockSocket('AF_INET', 'SOCK_STREAM', 0)\nsay 'reused' (n = target)\n\
         b.family = 'AF_INET'; b.port = 0; b.addr = '127.0.0.1'\n\
         call SockBind n, 'b.'\ncall SockListen n, 5\ncall SockGetSockName n, 'b.'\n\
         p = SockSocket('AF_INET', 'SOCK_STREAM', 0)\ncall SockConnect p, 'b.'\n\
         say 'waiter' w~result\nsay 'pending' (SockAccept(n) > 0)\n\
         ::class waiter\n\
         ::method accept\n  use arg s\n  r = SockAccept(s)\n  return r errno\n\
         ::method select\n  use arg s\n  r.0 = ' 1 '; r.1 = s; z.0 = 0\n\
           n = SockSelect('r.', 'z.', 'z.')\n  return n errno '['r.0']'\n\
         ::method connect\n  use arg c, number\n\
           b.family = 'AF_INET'; b.port = number; b.addr = '127.0.0.1'\n\
           r = SockConnect(c, 'b.')\n  return r errno\n\
         ::method send\n  use arg c\n  r = SockSend(c, copies('x', 50000000))\n\
           return (r > 0) errno\n\
         ::method full\n  use arg c\n\
           r = SockSend(c, 'more')\n  return r errno\n\
         ::requires 'rxsock' LIBRARY\n";
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rxsock-waits-closed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    std::fs::write(dir.join("closed.rex"), program).expect("the probe");
    let mut cases = vec![
        ("accept", "waiter -1 9"),
        ("select", "waiter -1 9 [1]"),
        ("send", "waiter 1 0"),
        ("full", "waiter -1 9"),
    ];
    if cfg!(target_os = "linux") {
        cases.push(("connect", "waiter -1 9"));
    }
    for (kind, waiter) in cases {
        let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-k", "5", "20"])
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .args(["closed.rex", kind])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .expect("rexx runs");
        let output = bounded::ended_on_its_own(output, kind);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout,
            format!("reused 1\n{waiter}\npending 1\n"),
            "{kind}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A close in one interpreter instance ends another instance's wait on that socket, as one
/// from another activity of the same instance does: the two instances run in this process,
/// each on a thread of its own, and share its descriptors. The waiting instance hands the
/// listening socket's number over in a file, which it moves into place once written; the
/// other closes it a second later, and the waiting accept answers -1 with `EBADF`
/// (`r[rxsock.sockets.deviation.204]`). The accept also says whether it waited half a
/// second or more: one that started only after the close would answer the same at once, so
/// this keeps a late waiter from passing. Both runs are bounded, so either going on fails the
/// test, with what it printed, rather than hanging it.
#[test]
fn a_close_in_another_instance_ends_the_wait() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rxsock-waits-instances-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let written = dir.join("socket.tmp");
    let written = written.to_str().expect("a UTF-8 path");
    let file = dir.join("socket.txt");
    let file = file.to_str().expect("a UTF-8 path");
    let waiter = format!(
        "{LISTEN}call lineout '{written}', s\ncall lineout '{written}'\n\
         call SysFileMove '{written}', '{file}'\ncall time 'R'\n\
         r = SockAccept(s)\nsay r errno (time('E') >= 0.5)\n::requires 'rxsock' LIBRARY\n"
    );
    let closer = format!(
        "do while stream('{file}', 'c', 'query exists') == ''\n  call SysSleep 0.05\nend\n\
         s = linein('{file}')\ncall SysSleep 1\nsay SockClose(s)\n\
         ::requires 'rxsock' LIBRARY\n"
    );
    let waiting = start_in_process_within(
        "waiter.rex",
        waiter,
        watchdog::ROW_DEADLINE + Duration::from_secs(10),
    );
    let closed = run_in_process_within("closer.rex", closer, watchdog::ROW_DEADLINE);
    assert_eq!(String::from_utf8_lossy(&closed.stdout), "0\n");
    let waited = waiting.end();
    let waited = String::from_utf8_lossy(&waited.stdout);
    let port = waited.lines().next().unwrap_or_default();
    assert_eq!(waited, format!("{port}\n-1 9 1\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `source` run in this process under a deadline of `deadline`, the wait for it given half as
/// long again. A run stopped at either bound comes back as an outcome [`watchdog::unfinished`]
/// reads.
fn bounded_in_process(path: &str, source: String, deadline: Duration) -> correxxt::Outcome {
    watchdog::run_bounded_with(
        path,
        source.into_bytes(),
        correxxt::Invocation::none().with_deadline(deadline),
        deadline.mul_f64(1.5),
    )
}

/// `source` run in this process, failing the test, with what it printed, where it has not ended
/// within `deadline`; the wait for it is given half as long again.
fn run_in_process_within(path: &str, source: String, deadline: Duration) -> correxxt::Outcome {
    watchdog::finished(bounded_in_process(path, source, deadline), path)
}

/// An in-process run going on beside the test, as [`start_in_process_within`] started it.
struct InProcess {
    path: &'static str,
    outcome: Receiver<correxxt::Outcome>,
}

/// `source` started in this process on a thread of its own, under the bounds
/// [`run_in_process_within`] gives it; [`InProcess::end`] waits for it.
fn start_in_process_within(path: &'static str, source: String, deadline: Duration) -> InProcess {
    let (sent, outcome) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(bounded_in_process(path, source, deadline));
    });
    InProcess { path, outcome }
}

impl InProcess {
    /// The run's outcome, failing the test, with what it printed, where it has not ended within
    /// its deadline. The wait is bounded by the run's own: [`bounded_in_process`] answers once
    /// the wait it gives the run is over, or its thread fails.
    fn end(self) -> correxxt::Outcome {
        match self.outcome.recv() {
            Ok(outcome) => watchdog::finished(outcome, self.path),
            Err(_) => panic!(
                "the thread running {} failed; its own message is above this one",
                self.path
            ),
        }
    }
}

/// An in-process run that does not end within its deadline fails the test, with what it printed,
/// rather than hanging it. The program prints a line and then sleeps for half a minute; the
/// check must answer well within that.
#[test]
fn an_in_process_run_past_its_deadline_fails_with_its_output() {
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let waited = std::panic::catch_unwind(|| {
            run_in_process_within(
                "sleeper.rex",
                "say 'before the deadline'\ncall SysSleep 30\n".to_string(),
                Duration::from_secs(1),
            )
        });
        let failure = waited
            .err()
            .and_then(|payload| payload.downcast::<String>().ok());
        let _ = sent.send(failure);
    });
    let failure = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the run ends at its deadline")
        .expect("the run fails");
    assert!(
        failure.starts_with("sleeper.rex did not end on its own")
            && failure.contains("--- stdout\nbefore the deadline\n"),
        "{failure}"
    );
}

/// A run started beside the test that does not end within its deadline fails the wait for it,
/// with what it printed, rather than hanging it. The program prints a line and then sleeps for
/// half a minute; the check must answer well within that.
#[test]
fn a_run_started_beside_the_test_fails_past_its_deadline_with_its_output() {
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let running = start_in_process_within(
            "sleeper.rex",
            "say 'before the deadline'\ncall SysSleep 30\n".to_string(),
            Duration::from_secs(1),
        );
        let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| running.end()));
        let failure = waited
            .err()
            .and_then(|payload| payload.downcast::<String>().ok());
        let _ = sent.send(failure);
    });
    let failure = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the wait for the run ends at its deadline")
        .expect("the wait for the run fails");
    assert!(
        failure.starts_with("sleeper.rex did not end on its own")
            && failure.contains("--- stdout\nbefore the deadline\n"),
        "{failure}"
    );
}

/// Every read of a child's output and every in-process run in this file goes through one of the
/// bounded helpers, so a call site that went back to an unbounded read or run fails here: each
/// rule names a call and the only functions that may make it. A line reader comes from
/// `BufRead`, which is in scope only in [`Out::new`], so a raw `lines()` read of a child's output
/// elsewhere needs `BufRead` named there. Comments and the text of string and character literals
/// are not read, so a literal's line that starts with `fn ` does not open a function. A function
/// an allowance names
/// must still make that call, so that an allowance does not outlive its reason.
#[test]
fn this_file_reads_and_runs_only_through_the_bounded_helpers() {
    let rules: [(&str, &[&str]); 6] = [
        // In-process runs go through `bounded_in_process`, by way of the watchdog.
        (concat!("run_", "program"), &[]),
        // The one whole-file read is of `/proc`, not of a child.
        (concat!("read_to_", "string"), &["switches"]),
        (concat!("read_to_", "end"), &[]),
        (concat!("wait_with_", "output"), &[]),
        (concat!("Buf", "Read"), &["new"]),
        // That child runs under `bounded-run`, which kills it at its bound.
        (
            concat!(".out", "put()"),
            &["a_closed_wait_does_not_act_on_a_reused_number"],
        ),
    ];
    let violations = unbounded_calls(include_str!("rxsock_waits.rs"), &rules);
    assert!(
        violations.is_empty(),
        "calls outside the bounded helpers:\n{}",
        violations.join("\n")
    );
}

/// The lines of `source` that make a call a rule forbids in the function they are in, and the
/// allowances no line of their function uses. Only [`code_lines`] is read.
fn unbounded_calls(source: &str, rules: &[(&str, &[&str])]) -> Vec<String> {
    let codes = code_lines(source);
    let mut function = "";
    let mut violations = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (number, (line, code)) in source.lines().zip(&codes).enumerate() {
        let item = code.trim_start();
        if let Some(rest) = item.strip_prefix("fn ") {
            function = rest.split(['(', '<']).next().unwrap_or_default();
        }
        for &(call, allowed) in rules {
            if code.contains(call) {
                if allowed.contains(&function) {
                    used.insert((call, function));
                } else {
                    violations.push(format!("{}: `{call}` in {function}: {line}", number + 1));
                }
            }
        }
    }
    for &(call, allowed) in rules {
        for function in allowed {
            if !used.contains(&(call, *function)) {
                violations.push(format!(
                    "`{call}` is allowed in {function}, which does not make it"
                ));
            }
        }
    }
    violations
}

/// The lines of Rust `source`, each with its comments and the text inside its string and
/// character literals left out; a literal keeps its quotes. A string literal may carry a `b` or
/// `c` prefix, a raw one an `r`, `br` or `cr` prefix. A line inside a literal that runs over
/// several lines is left empty. A lifetime is code.
fn code_lines(source: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut chars = source.chars().peekable();
    let mut previous = ' ';
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    // A newline inside a comment or a literal still ends its line.
    let skip = |c: char, lines: &mut Vec<String>| {
        if c == '\n' {
            lines.push(String::new());
        }
    };
    while let Some(c) = chars.next() {
        let last = lines.last_mut().expect("one line at least");
        match c {
            '\n' => lines.push(String::new()),
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|&c| c != '\n').is_some() {},
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut depth = 1;
                while depth > 0
                    && let Some(c) = chars.next()
                {
                    match (c, chars.peek()) {
                        ('/', Some('*')) => {
                            chars.next();
                            depth += 1;
                        }
                        ('*', Some('/')) => {
                            chars.next();
                            depth -= 1;
                        }
                        _ => skip(c, &mut lines),
                    }
                }
            }
            '"' => {
                last.push('"');
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(escaped) = chars.next() {
                                skip(escaped, &mut lines);
                            }
                        }
                        _ => skip(c, &mut lines),
                    }
                }
                lines.last_mut().expect("one line at least").push('"');
            }
            // An `r` opens a raw string where it starts a word or follows a `b` or `c`: any other word
            // directly before a quote is a reserved prefix, which does not compile.
            'r' if (!in_word(previous) || matches!(previous, 'b' | 'c')) && {
                let mut ahead = chars.clone();
                while ahead.next_if_eq(&'#').is_some() {}
                ahead.peek() == Some(&'"')
            } =>
            {
                let mut hashes = 0;
                while chars.next_if_eq(&'#').is_some() {
                    hashes += 1;
                }
                chars.next();
                last.push_str("r\"");
                while let Some(c) = chars.next() {
                    if c == '"' {
                        let mut closing = 0;
                        while closing < hashes && chars.next_if_eq(&'#').is_some() {
                            closing += 1;
                        }
                        if closing == hashes {
                            break;
                        }
                    } else {
                        skip(c, &mut lines);
                    }
                }
                lines.last_mut().expect("one line at least").push('"');
            }
            '\'' => {
                let mut ahead = chars.clone();
                let literal = match ahead.next() {
                    Some('\\') => true,
                    Some(_) => ahead.next() == Some('\''),
                    None => false,
                };
                last.push('\'');
                if literal {
                    while let Some(c) = chars.next() {
                        match c {
                            '\'' => break,
                            '\\' => {
                                chars.next();
                            }
                            _ => {}
                        }
                    }
                    last.push('\'');
                }
            }
            _ => last.push(c),
        }
        previous = c;
    }
    lines
}

/// The scan finds a call a rule forbids, names an allowance that nothing uses, and reads neither
/// comments nor the text of literals: not a call there, nor a literal's line that starts with
/// `fn `, nor a quote in a character literal, nor a quote in a raw string of any prefix.
#[test]
fn the_scan_finds_a_forbidden_call() {
    let source = r###"fn reader<'a>() {
    let shown = "a string's line \
fn inside() { child.slurp(&mut w) }";
    let quote = '"'; let x = child.slurp(&mut v);
    /* slurp in a block comment */
}
fn other() {
    // slurp in a comment
    let raw = r"slurp"; let more = r##"slurp "# slurp"##;
    let bytes = br"\"; let more = br#"slurp " slurp"#;
    let text = cr"\"; let more = cr#"slurp " slurp"#;
    let plain = b"slurp \""; let text = c"slurp \""; let quote = b'"';
}
"###;
    assert_eq!(
        unbounded_calls(source, &[("slurp", &["absent"])]),
        [
            "4: `slurp` in reader:     let quote = '\"'; let x = child.slurp(&mut v);",
            "`slurp` is allowed in absent, which does not make it",
        ]
    );
}

/// A halt reaches every activity waiting on a socket: with a hundred
/// receives and a `SockSelect` with no timeout all waiting at once, SIGINT
/// ends the program within half a second.
#[test]
fn a_halt_ends_many_socket_waits_promptly() {
    let (mut child, dir) = start(
        "halt",
        "do 100\n  s = SockSocket('AF_INET', 'SOCK_DGRAM', 0)\n\
         a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
         call SockBind s, 'a.'\n  .halted~new~start('receive', s)\nend\n\
         r.0 = 1; r.1 = s\ncall SysSleep 0.3\nsay 'ready'\n\
         n = SockSelect('r.', '', '')\nsay 'after' n\n\
         ::class halted\n::method receive\n  use arg s\n  r = SockRecv(s, 'd', 10)\n",
    );
    let mut out = Out::of(&mut child);
    assert_eq!(out.line(), "ready");
    std::thread::sleep(Duration::from_millis(200));
    let sent = Instant::now();
    let signalled = Command::new("kill")
        .args(["-INT", &child.child().id().to_string()])
        .status()
        .expect("kill runs");
    assert!(signalled.success());
    let (ended, rest) = ended_within(&mut child, &mut out, sent, Duration::from_secs(5));
    finish(child, &dir);
    let (status, took) = ended.expect("the program ended after the halt");
    assert!(!status.success(), "a halted program fails: {status:?}");
    assert!(!rest.contains("after"), "the select answered: {rest}");
    assert!(took < Duration::from_millis(500), "the halt took {took:?}");
}

/// A blocking `SockConnect` to a port nobody listens on answers -1 with
/// `errno` ECONNREFUSED as the refusal arrives. The port is held as the local
/// end of a connection, so no other test can take it and every host refuses
/// a connection to it. Apple's host does not refuse one to a port that a
/// socket is only bound to: it drops it, and the connect ran out of time.
/// Apple's `poll` reports the refused socket as hung up alone, not writable,
/// and a second `connect` answers `EISCONN`: a wait for writability alone
/// never ended, and a connect that ended it would have answered success. The
/// first answer is the same on every host.
#[test]
fn a_refused_connect_answers_as_the_refusal_arrives() {
    let (mut child, dir) = start(
        "refused",
        "l = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
             if SockBind(l, 'a.') \\= 0 | SockListen(l, 1) \\= 0 then exit 1\n\
             if SockGetSockName(l, 'a.') \\= 0 then exit 1\n\
             s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             if SockConnect(s, 'a.') \\= 0 then exit 1\n\
             if SockGetSockName(s, 'n.') \\= 0 | n.port = 0 then exit 1\n\
             say n.port\n\
             c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             a.family = 'AF_INET'; a.port = n.port; a.addr = '127.0.0.1'\n\
             t = .datetime~new\n\
             say SockConnect(c, 'a.') errno\n\
             say (.datetime~new - t)~seconds < 5\n\
             say SockConnect(c, 'a.') errno\n\
             call SockClose c; call SockClose s; call SockClose l\n",
    );
    let mut out = Out::of(&mut child);
    let _port = out.line();
    let answer = out.line();
    let timely = out.line();
    let again = out.line();
    finish(child, &dir);
    assert_eq!(answer, "-1 ECONNREFUSED");
    assert_eq!(timely, "1");
    // What a second connect on a socket whose connect failed answers is the
    // host's (`docs/design/decisions.md`): Linux's goes back to unconnected,
    // Apple's stays connected in error.
    let host_answer = if cfg!(target_os = "macos") {
        "-1 EISCONN"
    } else {
        "-1 ECONNREFUSED"
    };
    assert_eq!(again, host_answer);
}

/// A child that a halt does not end is killed at the bound, so reading the rest of its output
/// ends rather than waiting for a child nothing ends. The child ignores SIGINT and holds its
/// stdout open for a minute; the check must answer well within that.
#[test]
fn a_child_the_halt_does_not_end_is_killed_at_the_bound() {
    let child = Command::new("sh")
        .args(["-c", "trap '' INT; echo ready; exec sleep 60"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sh starts");
    let mut child = Owned::new(child);
    let mut out = Out::of(&mut child);
    assert_eq!(out.line(), "ready");
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let signalled = Command::new("kill")
            .args(["-INT", &child.child().id().to_string()])
            .status()
            .expect("kill runs");
        assert!(signalled.success());
        let answer = ended_within(&mut child, &mut out, Instant::now(), Duration::from_secs(1));
        let _ = sent.send(answer);
    });
    let (ended, rest) = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the check answers once the bound has passed");
    assert!(ended.is_none(), "the child ended: {ended:?}");
    assert_eq!(rest, "");
}

/// A line a child never writes fails the test at the bound, showing what the child wrote before
/// it, and the child is killed as the failure unwinds. The child writes one line and then holds
/// its stdout open for a minute without writing; the check must answer well within that.
#[test]
fn a_line_that_never_comes_fails_at_the_bound() {
    let child = Command::new("sh")
        .args(["-c", "echo first; exec sleep 60"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sh starts");
    let mut child = Owned::new(child);
    let pid = rustix::process::Pid::from_child(child.child());
    let mut out = Out::of(&mut child);
    assert_eq!(out.line(), "first");
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _child = child;
            out.line_within(Duration::from_secs(1))
        }));
        let failure = waited
            .err()
            .and_then(|payload| payload.downcast::<String>().ok());
        let _ = sent.send(failure);
    });
    let failure = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the wait for the line ends at its bound")
        .expect("the wait for the line fails");
    assert!(
        failure.starts_with("no line within 1s; read so far:\nfirst\n"),
        "{failure}"
    );
    assert_eq!(
        rustix::process::test_kill_process(pid),
        Err(rustix::io::Errno::SRCH),
        "the child is still there"
    );
}

/// The rest of a child's output fails the test once its bound has passed, even while lines keep
/// coming, and shows what was read. The child writes a line every tenth of a second for a minute;
/// the check must answer well within that.
#[test]
fn the_rest_of_an_output_that_keeps_coming_fails_at_the_bound() {
    let child = Command::new("sh")
        .args([
            "-c",
            "i=0; while [ $i -lt 600 ]; do echo line; sleep 0.1; i=$((i+1)); done",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sh starts");
    let mut child = Owned::new(child);
    let mut out = Out::of(&mut child);
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _child = child;
            out.rest_within(Duration::from_secs(1))
        }));
        let failure = waited
            .err()
            .and_then(|payload| payload.downcast::<String>().ok());
        let _ = sent.send(failure);
    });
    let failure = answered
        .recv_timeout(Duration::from_secs(20))
        .expect("the wait for the rest ends at its bound")
        .expect("the wait for the rest fails");
    assert!(
        failure.starts_with("no end within ") && failure.contains("read so far:\nline\n"),
        "{failure}"
    );
}

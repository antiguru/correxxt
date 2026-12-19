//! The asking of name servers, against servers on this machine that answer
//! as each test says.

#![expect(
    clippy::disallowed_methods,
    reason = "the asking runs in real time against servers on threads, as a parked caller's does"
)]

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Asking, Failed, Step};
use crate::builtin::oosockets::dns::wire::{self, Value};
use crate::builtin::rxsock_sys;

/// How a question came: `udp` or `tcp`, `+edns` where it said EDNS.
type How = String;

/// What a server sends back to a question: the messages, in order.
type Answer = dyn Fn(&[u8], &str) -> Vec<Vec<u8>> + Send + Sync;

/// A name server on 127.0.0.1, UDP and TCP on one port, that answers as its
/// function says and keeps how it was asked.
struct Server {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<How>>>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

/// What a server writes on a TCP connection to a question: the bytes as
/// they go, length prefix and all.
type Bytes = dyn Fn(&[u8], &str) -> Vec<u8> + Send + Sync;

impl Server {
    /// A server whose answers go over TCP each after its length.
    fn new(answer: impl Fn(&[u8], &str) -> Vec<Vec<u8>> + Send + Sync + 'static) -> Server {
        let answer: Arc<Answer> = Arc::new(answer);
        let framed = Arc::clone(&answer);
        Server::start(
            answer,
            Arc::new(move |question, how| {
                let mut bytes = Vec::new();
                for message in framed(question, how) {
                    let length = u16::try_from(message.len()).expect("a short message");
                    bytes.extend_from_slice(&length.to_be_bytes());
                    bytes.extend_from_slice(&message);
                }
                bytes
            }),
        )
    }

    /// A server whose answers over UDP are `udp`'s and whose connections
    /// get exactly the bytes `tcp` says, then are closed.
    fn raw_tcp(
        udp: impl Fn(&[u8], &str) -> Vec<Vec<u8>> + Send + Sync + 'static,
        tcp: impl Fn(&[u8], &str) -> Vec<u8> + Send + Sync + 'static,
    ) -> Server {
        Server::start(Arc::new(udp), Arc::new(tcp))
    }

    fn start(answer: Arc<Answer>, over_tcp: Arc<Bytes>) -> Server {
        let (udp, tcp) = loop {
            let udp = UdpSocket::bind("127.0.0.1:0").expect("a UDP port");
            let address = udp.local_addr().expect("its address");
            if let Ok(tcp) = TcpListener::bind(address) {
                break (udp, tcp);
            }
        };
        let address = udp.local_addr().expect("its address");
        udp.set_read_timeout(Some(Duration::from_millis(20)))
            .expect("a read timeout");
        tcp.set_nonblocking(true).expect("non-blocking");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let udp_thread = {
            let (answer, asked, stop) =
                (Arc::clone(&answer), Arc::clone(&asked), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut buffer = [0u8; 65_535];
                while !stop.load(Ordering::SeqCst) {
                    let Ok((count, from)) = udp.recv_from(&mut buffer) else {
                        continue;
                    };
                    let question = &buffer[..count];
                    let how = how("udp", question);
                    asked.lock().expect("asked").push(how.clone());
                    for message in answer(question, &how) {
                        let _ = udp.send_to(&message, from);
                    }
                }
            })
        };
        let tcp_thread = {
            let (asked, stop) = (Arc::clone(&asked), Arc::clone(&stop));
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let Ok((mut stream, _)) = tcp.accept() else {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    };
                    stream.set_nonblocking(false).expect("blocking");
                    let mut length = [0u8; 2];
                    if stream.read_exact(&mut length).is_err() {
                        continue;
                    }
                    let mut question = vec![0u8; usize::from(u16::from_be_bytes(length))];
                    if stream.read_exact(&mut question).is_err() {
                        continue;
                    }
                    let how = how("tcp", &question);
                    asked.lock().expect("asked").push(how.clone());
                    let _ = stream.write_all(&over_tcp(&question, &how));
                }
            })
        };
        Server {
            address,
            asked,
            stop,
            threads: vec![udp_thread, tcp_thread],
        }
    }

    fn asked(&self) -> Vec<How> {
        self.asked.lock().expect("asked").clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// How `question` came over `way`: with `+edns` where it has an additional
/// record.
fn how(way: &str, question: &[u8]) -> How {
    if question.get(10..12).is_some_and(|count| count != [0, 0]) {
        format!("{way}+edns")
    } else {
        way.to_owned()
    }
}

/// The question section of `question`: its name, type and class.
fn question_section(question: &[u8]) -> &[u8] {
    let mut at = 12;
    while question[at] != 0 {
        at += usize::from(question[at]) + 1;
    }
    &question[12..at + 5]
}

/// An answer to `question` with answer code `code`, `truncated` or not, and
/// `records` (each a whole record, its name a pointer to the question's).
fn reply(question: &[u8], code: u8, truncated: bool, records: &[Vec<u8>]) -> Vec<u8> {
    let mut message = question[..2].to_vec();
    message.push(if truncated { 0x83 } else { 0x81 });
    message.push(0x80 | code);
    message.extend_from_slice(&[0, 1]);
    message.extend_from_slice(&u16::try_from(records.len()).expect("few").to_be_bytes());
    message.extend_from_slice(&[0, 0, 0, 0]);
    message.extend_from_slice(question_section(question));
    for record in records {
        message.extend_from_slice(record);
    }
    message
}

/// An A record of the question's name.
fn a_record(last: u8) -> Vec<u8> {
    vec![0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, last]
}

/// A lookup of example.test's A records of `servers`, each waited for
/// `wait`, in `rounds`, all of it within `limit` where there is one.
fn asking(servers: &[SocketAddr], wait: Duration, rounds: u32, limit: Option<Duration>) -> Asking {
    let labels = vec![b"example".to_vec(), b"test".to_vec()];
    let questions = [
        wire::question(0, &labels, 1, true),
        wire::question(0, &labels, 1, false),
    ];
    Asking::new(
        labels,
        1,
        questions,
        servers.to_vec(),
        wait,
        rounds,
        limit.map(|limit| Instant::now() + limit),
    )
}

/// What the asking comes to, its waits made as a parked caller's are.
fn outcome(mut asking: Asking) -> Result<Vec<wire::Record>, Failed> {
    loop {
        let now = Instant::now();
        match asking.step(now) {
            Step::Answered(records) => return Ok(records),
            Step::Failed(failed) => return Err(failed),
            Step::Wait { polls, until } => {
                let _ = rxsock_sys::poll(
                    polls.iter().copied(),
                    until.map(|until| until.saturating_duration_since(now)),
                    None,
                );
            }
        }
    }
}

/// The addresses of A records.
fn addresses(records: &[wire::Record]) -> Vec<String> {
    records
        .iter()
        .map(|record| match &record.value {
            Value::Address(address) => address.to_string(),
            other => panic!("not an address: {other:?}"),
        })
        .collect()
}

/// The error name of a failure about the name.
fn named(failed: &Failed) -> &str {
    match failed {
        Failed::Named(error) => &error.name,
        Failed::At(error, at) => panic!("a socket failure at {at}: {error:?}"),
    }
}

const SECOND: Duration = Duration::from_secs(1);

/// **A server that does not understand EDNS (FORMERR) is asked again
/// without it** (`r[oosockets.dns.lookup.asking]`).
#[test]
fn formerr_with_edns_is_asked_again_without_it() {
    let server = Server::new(|question, how| {
        let code = if how.ends_with("+edns") { 1 } else { 0 };
        vec![reply(question, code, false, &[a_record(1)])]
    });
    let records = outcome(asking(&[server.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1"]);
    assert_eq!(server.asked(), ["udp+edns", "udp"]);
}

/// **FORMERR to a question without EDNS is that server's error**, and the
/// next round asks it without EDNS again.
#[test]
fn formerr_without_edns_is_an_error() {
    let server = Server::new(|question, _| vec![reply(question, 1, false, &[])]);
    let failed = outcome(asking(&[server.address], SECOND, 2, None)).expect_err("a failure");
    assert_eq!(named(&failed), "FORMERR");
    assert_eq!(server.asked(), ["udp+edns", "udp", "udp"]);
}

/// **An answer that does not fit is asked for again over TCP**, which takes
/// it whole (`r[oosockets.dns.lookup.asking]`).
#[test]
fn a_truncated_answer_is_asked_over_tcp() {
    let server = Server::new(|question, how| {
        if how.starts_with("udp") {
            vec![reply(question, 0, true, &[])]
        } else {
            vec![reply(question, 0, true, &[a_record(1), a_record(2)])]
        }
    });
    let records = outcome(asking(&[server.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1", "192.0.2.2"]);
    assert_eq!(server.asked(), ["udp+edns", "tcp+edns"]);
}

/// **Over TCP, a message that is not the answer to the question is a bad
/// answer, and the next server is asked**: the connection carries the one
/// question, so nothing else is waited for on it.
#[test]
fn a_tcp_answer_with_another_id_leaves_for_the_next_server() {
    let first = Server::new(|question, how| {
        let mut answer = reply(question, 0, how.starts_with("udp"), &[a_record(9)]);
        if how.starts_with("tcp") {
            answer[1] ^= 1;
        }
        vec![answer]
    });
    let second = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(1)])]);
    let records =
        outcome(asking(&[first.address, second.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1"]);
    assert_eq!(first.asked(), ["udp+edns", "tcp+edns"]);
}

/// **A wait for each server longer than a clock holds is no limit**: the
/// answer is still taken.
#[test]
fn a_wait_past_the_clock_is_no_limit() {
    let server = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(1)])]);
    let records = outcome(asking(&[server.address], Duration::MAX, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1"]);
}

/// **A datagram with another id is dropped, and the answer after it is
/// taken.**
#[test]
fn another_id_is_dropped() {
    let server = Server::new(|question, _| {
        let mut other = reply(question, 0, false, &[a_record(9)]);
        other[1] ^= 1;
        vec![other, reply(question, 0, false, &[a_record(1)])]
    });
    let records = outcome(asking(&[server.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1"]);
}

/// **A name that does not exist ends the lookup**: no other server, no
/// other round (`r[oosockets.dns.lookup.errors]`).
#[test]
fn nxdomain_is_final() {
    let first = Server::new(|question, _| vec![reply(question, 3, false, &[])]);
    let second = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(1)])]);
    let failed =
        outcome(asking(&[first.address, second.address], SECOND, 2, None)).expect_err("a failure");
    assert_eq!(named(&failed), "NXDOMAIN");
    assert_eq!(first.asked().len(), 1);
    assert!(second.asked().is_empty());
}

/// **An answer that cannot be read is left for the next server**
/// (`r[oosockets.dns.lookup.errors]`).
#[test]
fn an_unreadable_answer_is_left_for_the_next_server() {
    let first = Server::new(|question, _| {
        let mut record = a_record(1);
        record[11] = 3;
        record.pop();
        vec![reply(question, 0, false, &[record])]
    });
    let second = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(2)])]);
    let records =
        outcome(asking(&[first.address, second.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.2"]);
    assert_eq!(first.asked().len(), 1);
}

/// **Each server is asked once a round, in order, and when none answers the
/// last one's error is raised** (`r[oosockets.dns.lookup.asking]`).
#[test]
fn every_server_fails_and_the_last_ones_error_is_raised() {
    let first = Server::new(|question, _| vec![reply(question, 2, false, &[])]);
    let second = Server::new(|question, _| vec![reply(question, 5, false, &[])]);
    let failed =
        outcome(asking(&[first.address, second.address], SECOND, 2, None)).expect_err("a failure");
    assert_eq!(named(&failed), "REFUSED");
    assert_eq!(first.asked().len(), 2);
    assert_eq!(second.asked().len(), 2);
}

/// **A server that does not answer is waited for as long as each is, and
/// left for the next one.**
#[test]
fn a_silent_server_is_left_after_its_wait() {
    let first = Server::new(|_, _| Vec::new());
    let second = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(1)])]);
    let began = Instant::now();
    let records = outcome(asking(
        &[first.address, second.address],
        Duration::from_millis(300),
        1,
        None,
    ))
    .expect("records");
    let took = began.elapsed();
    assert_eq!(addresses(&records), ["192.0.2.1"]);
    assert!(took >= Duration::from_millis(300), "took {took:?}");
    assert!(took < Duration::from_secs(3), "took {took:?}");
}

/// **The rounds are made, and a lookup that none answered times out.**
#[test]
fn the_rounds_of_a_silent_server_time_out() {
    let server = Server::new(|_, _| Vec::new());
    let failed = outcome(asking(
        &[server.address],
        Duration::from_millis(100),
        3,
        None,
    ))
    .expect_err("a failure");
    assert_eq!(named(&failed), "ETIMEDOUT");
    assert_eq!(server.asked().len(), 3);
}

/// **The lookup's limit ends it, whatever the servers' waits and rounds**
/// (`r[oosockets.dns.lookup.timeout]`).
#[test]
fn the_limit_ends_the_lookup() {
    let server = Server::new(|_, _| Vec::new());
    let began = Instant::now();
    let failed = outcome(asking(
        &[server.address],
        Duration::from_secs(5),
        2,
        Some(Duration::from_millis(300)),
    ))
    .expect_err("a failure");
    let took = began.elapsed();
    assert_eq!(named(&failed), "ETIMEDOUT");
    assert!(took >= Duration::from_millis(300), "took {took:?}");
    assert!(took < Duration::from_secs(3), "took {took:?}");
}

/// **A socket's own error is about the server**: a port nobody listens on
/// refuses the datagram, which Linux reports to the connected socket.
#[cfg(target_os = "linux")]
#[test]
fn a_refusing_server_is_a_socket_error_about_it() {
    let nobody = {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("a port");
        socket.local_addr().expect("its address")
    };
    let failed = outcome(asking(&[nobody], SECOND, 1, None)).expect_err("a failure");
    match failed {
        Failed::At(error, at) => {
            assert_eq!(at, nobody);
            assert_eq!(error.name, "ECONNREFUSED");
        }
        Failed::Named(error) => panic!("not a socket failure: {error:?}"),
    }
}

/// A server whose UDP answers do not fit, so that it is asked over TCP,
/// where it sends what `shape` makes of the framed answer to `a_record(1)`,
/// then closes.
fn truncating(shape: impl Fn(Vec<u8>) -> Vec<u8> + Send + Sync + 'static) -> Server {
    Server::raw_tcp(
        |question, _| vec![reply(question, 0, true, &[])],
        move |question, _| {
            let message = reply(question, 0, false, &[a_record(1)]);
            let length = u16::try_from(message.len()).expect("a short message");
            let mut framed = length.to_be_bytes().to_vec();
            framed.extend_from_slice(&message);
            shape(framed)
        },
    )
}

/// Asserts that `failed` is the socket's error of a connection the server
/// ended, about the server at `at`.
fn assert_connection_ended(failed: Failed, at: SocketAddr) {
    match failed {
        Failed::At(error, server) => {
            assert_eq!(server, at);
            assert_eq!(error.name, "ECONNRESET");
            assert_eq!(error.place, crate::builtin::oosockets::error::Place::Socket);
        }
        Failed::Named(error) => panic!("not a socket failure: {error:?}"),
    }
}

/// **A TCP connection that ends before the answer is whole is a socket
/// failure about the server**, whether it ends before any byte, inside the
/// length, or inside the answer (`r[oosockets.dns.lookup.errors]`).
#[test]
fn a_tcp_connection_ended_before_the_answer_is_a_socket_failure() {
    let cuts: [(&str, fn(Vec<u8>) -> Vec<u8>); 3] = [
        ("before any byte", |_| Vec::new()),
        ("inside the length", |framed| framed[..1].to_vec()),
        ("inside the answer", |framed| {
            framed[..framed.len() - 3].to_vec()
        }),
    ];
    for (when, shape) in cuts {
        let server = truncating(shape);
        let failed = outcome(asking(&[server.address], SECOND, 1, None)).expect_err(when);
        assert_connection_ended(failed, server.address);
        assert_eq!(server.asked(), ["udp+edns", "tcp+edns"], "{when}");
    }
}

/// **The next server is asked after a connection that ended**, as after any
/// failed one.
#[test]
fn a_tcp_connection_ended_leaves_for_the_next_server() {
    let first = truncating(|_| Vec::new());
    let second = Server::new(|question, _| vec![reply(question, 0, false, &[a_record(2)])]);
    let records =
        outcome(asking(&[first.address, second.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.2"]);
}

/// **A message of no bytes is an answer that cannot be read**, not a
/// connection that ended: the server sent it whole
/// (`r[oosockets.dns.lookup.errors]`).
#[test]
fn a_tcp_length_of_zero_is_an_answer_that_cannot_be_read() {
    let server = truncating(|_| vec![0, 0]);
    let failed = outcome(asking(&[server.address], SECOND, 1, None)).expect_err("a failure");
    assert_eq!(named(&failed), "BADANSWER");
}

/// **Bytes past the answer's declared length are ignored**
/// (`r[oosockets.dns.lookup.errors]`).
#[test]
fn bytes_past_the_declared_length_are_ignored() {
    let server = truncating(|mut framed| {
        framed.extend_from_slice(b"\x00\x05junk");
        framed
    });
    let records = outcome(asking(&[server.address], SECOND, 1, None)).expect("records");
    assert_eq!(addresses(&records), ["192.0.2.1"]);
}

/// The cases [`stream_programs`] reads.
const STREAM_CASES: &str = "tests/oosockets_stream_cases";

/// An outcome as the case files spell it: `rc>`, then a line per line of
/// standard output and of standard error.
fn rendered(outcome: &crate::Outcome) -> String {
    let mut rendered = format!("rc> {}\n", outcome.exit_code);
    for line in String::from_utf8_lossy(&outcome.stdout).lines() {
        rendered.push_str(&format!("out> {line}\n"));
    }
    for line in String::from_utf8_lossy(&outcome.stderr).lines() {
        rendered.push_str(&format!("err> {line}\n"));
    }
    rendered
}

/// **The stream sockets and their servers, run as programs**: what happens
/// between activities (a close, reads and accepts in turn), the connection
/// attempts, the timeouts, the options and `select` (spec:
/// oosockets.tcpsocket.close.others oosockets.tcpsocket.activities.order
/// oosockets.tcpsocket.new.attempts).
#[test]
fn stream_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let mut cases = 0;
    datadriven::walk(STREAM_CASES, |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "program",
                "unknown directive {:?}",
                case.directive
            );
            let outcome = crate::run_program(
                "/t.rex",
                case.input.clone().into_bytes(),
                crate::Invocation::none(),
            );
            rendered(&outcome)
        });
    });
    assert!(cases > 0, "{STREAM_CASES} ran no case");
}

/// **A halt ends a read and a write that go on without a wait**
/// (spec: oosockets.index.timeouts.halt.long). The peer is a thread of the
/// test, off the interpreter's baton, that sends or takes the bytes as fast as they go;
/// it stops after [`MOST`], so that a call the halt does not end runs to its
/// own end and answers `ended`. The program halts the message only once its
/// method has begun, which it tells through a queue: a halt that comes before the
/// started message runs is lost, in ooRexx too, and the message then ends as
/// `ended`.
#[test]
fn a_halt_ends_a_long_read_and_a_long_write() {
    use std::io::{Read as _, Write as _};

    const MOST: usize = 600_000_000;
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    for what in ["line", "read", "write"] {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a listener");
        let port = listener.local_addr().expect("its address").port();
        let peer = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("a connection");
            let mut piece = vec![b'x'; 1 << 20];
            let mut moved = 0;
            while moved < MOST {
                let count = if what == "write" {
                    socket.read(&mut piece)
                } else {
                    socket.write(&piece)
                };
                match count {
                    Ok(0) | Err(_) => break,
                    Ok(count) => moved += count,
                }
            }
        });
        let source = format!(
            "c = .TCPSocket~new(\"127.0.0.1\", {port})\n\
             data = \"\"\n\
             if \"{what}\" == \"write\" then data = copies(\"x\", {MOST})\n\
             q = .Queue~new\n\
             m = .Other~new~start(\"{what}\", c, data, q)\n\
             do while q~items = 0; call sysSleep 0.001; end\n\
             call sysSleep 0.01\n\
             m~halt\n\
             say m~result\n\
             c~abort\n\
             ::class Other\n\
             ::method line\n\
             \x20 use arg c, , q\n\
             \x20 signal on halt\n\
             \x20 q~queue(\"begun\")\n\
             \x20 line = c~lineIn\n\
             \x20 return \"ended\"\n\
             halt: return \"halted\"\n\
             ::method read\n\
             \x20 use arg c, , q\n\
             \x20 signal on halt\n\
             \x20 q~queue(\"begun\")\n\
             \x20 text = c~charIn(, {MOST})\n\
             \x20 return \"ended\"\n\
             halt: return \"halted\"\n\
             ::method write\n\
             \x20 use arg c, data, q\n\
             \x20 signal on halt\n\
             \x20 q~queue(\"begun\")\n\
             \x20 c~charOut(data)\n\
             \x20 return \"ended\"\n\
             halt: return \"halted\"\n\
             ::requires \"oosockets.cls\"\n"
        );
        let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
        assert_eq!(rendered(&outcome), "rc> 0\nout> halted\n", "{what}");
        peer.join().expect("the peer");
    }
}

/// On Linux, which reports a full queue apart from a socket file with no
/// server, a full Unix server's refusal says the queue is full (spec:
/// oosockets.unixsocket.new.full). The case files check only the code, as
/// macOS refuses both in the same way.
#[cfg(target_os = "linux")]
#[test]
fn a_full_unix_server_queue_is_named_on_linux() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let path = std::env::temp_dir().join(format!("correxxt-full-{}.sock", std::process::id()));
    let path = path.to_string_lossy();
    let source = format!(
        "p = \"{path}\"\n\
         srv = .UnixServerSocket~new(p, .false, 1)\n\
         made = .array~new\n\
         outcome = \"all connected\"\n\
         do i = 1 to 8\n\
         \x20 do\n\
         \x20   made~append(.UnixSocket~new(p, 5))\n\
         \x20 catch e = syntax\n\
         \x20   outcome = (e~additional[1] = \"connection refused (the server's queue is full) (\"p\")\")\n\
         \x20   leave\n\
         \x20 end\n\
         end\n\
         say outcome\n\
         do c over made; c~close; end\n\
         srv~close\n\
         ::requires \"oosockets.cls\"\n"
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    assert_eq!(rendered(&outcome), "rc> 0\nout> 1\n");
}

/// **TLS on stream sockets, run as programs**, with the files of
/// `tests/oosockets_tls/`: both ends of handshakes that succeed and fail,
/// `startTLS`, `startTLSServer` and what the handshake agreed on (spec:
/// oosockets.tlssocket.new oosockets.tlssocket.failures
/// oosockets.tlsserversocket.accept).
#[test]
fn tls_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let off_baton = &super::secure::PROCESSED_OFF_BATON;
    let before = off_baton.load(std::sync::atomic::Ordering::SeqCst);
    let mut cases = 0;
    datadriven::walk("tests/oosockets_tls_cases/sockets", |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "program",
                "unknown directive {:?}",
                case.directive
            );
            let outcome = crate::run_program(
                "/t.rex",
                case.input.clone().into_bytes(),
                crate::Invocation::none(),
            );
            rendered(&outcome)
        });
    });
    assert!(cases > 0, "tests/oosockets_tls_cases/sockets ran no case");
    // The cases whose system verifies the server's certificate process its
    // messages on a thread of the pool, not the interpreter's.
    assert!(
        off_baton.load(std::sync::atomic::Ordering::SeqCst) > before,
        "no case processed a handshake off the baton"
    );
}

/// **The Unix domain sockets, run as programs** (spec: oosockets.options.unix).
#[cfg(unix)]
#[test]
fn unix_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let mut cases = 0;
    datadriven::walk("tests/oosockets_unix_cases", |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "program",
                "unknown directive {:?}",
                case.directive
            );
            let outcome = crate::run_program(
                "/t.rex",
                case.input.clone().into_bytes(),
                crate::Invocation::none(),
            );
            rendered(&outcome)
        });
    });
    assert!(cases > 0, "tests/oosockets_unix_cases ran no case");
}

/// **What only Linux has: a connection's buffer size of 0 or -1 made a size
/// the system has** (spec: oosockets.options.sizes). Another system may
/// refuse it; the cross-platform cases see only that it reaches the system.
#[cfg(target_os = "linux")]
#[test]
fn stream_linux_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let mut cases = 0;
    datadriven::walk("tests/oosockets_stream_linux_cases", |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(
                case.directive, "program",
                "unknown directive {:?}",
                case.directive
            );
            let outcome = crate::run_program(
                "/t.rex",
                case.input.clone().into_bytes(),
                crate::Invocation::none(),
            );
            rendered(&outcome)
        });
    });
    assert!(cases > 0, "tests/oosockets_stream_linux_cases ran no case");
}

/// **A Unix server the program does not close removes its file when the
/// program ends** (spec: oosockets.unixsocket.server.end).
#[cfg(unix)]
#[test]
fn an_unclosed_unix_server_removes_its_file_at_the_end() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let path = std::env::temp_dir().join(format!("correxxt-unclosed-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let program = format!(
        "srv = .UnixServerSocket~new(\"{}\")\nsay sysFileExists(\"{}\")\n::requires \"oosockets.cls\"\n",
        path.display(),
        path.display()
    );
    let outcome = crate::run_program("/t.rex", program.into_bytes(), crate::Invocation::none());
    assert_eq!(rendered(&outcome), "rc> 0\nout> 1\n");
    assert!(!path.exists(), "{} is still there", path.display());
}

/// A peer sending a long line in pieces need not make each read attempt (or
/// line-readiness query) start the search over. Character reads and buffer
/// compaction preserve the marker, and a peek does not consume it.
#[test]
fn socket_long_line_search_scans_only_new_bytes() {
    use super::{Connection, READ_PIECE, Want, take, take_at_end};

    let mut socket = Connection::new_unconnected();
    let pieces = 128;
    let piece = READ_PIECE / 32;
    for _ in 0..pieces {
        socket.input.extend(std::iter::repeat_n(b'a', piece));
        assert_eq!(take(&mut socket, Want::Line), None);
        assert_eq!(socket.newline(), None);
    }

    // Consume most of the prefix, forcing compaction. It all lacked a LF.
    let drop_count = (pieces - 2) * piece;
    assert_eq!(
        take(&mut socket, Want::Chars(drop_count)).unwrap().len(),
        drop_count
    );
    assert_eq!(socket.start, 0);
    socket.input.extend_from_slice(b"\r");
    assert_eq!(take(&mut socket, Want::Line), None);
    socket.input.extend_from_slice(b"\nnext\nlast\r");
    assert_eq!(socket.newline(), Some(2 * piece + 1));
    assert_eq!(take(&mut socket, Want::Peek(1)), Some(b"a".to_vec()));
    let line = take(&mut socket, Want::Line).unwrap();
    assert_eq!(line.len(), 2 * piece);
    assert!(line.iter().all(|byte| *byte == b'a'));

    // The byte read crosses the cached LF, not just its scanned prefix.
    assert_eq!(socket.newline(), Some(4));
    assert_eq!(take(&mut socket, Want::Chars(5)), Some(b"next\n".to_vec()));
    assert_eq!(take(&mut socket, Want::Line), None);
    assert_eq!(
        take_at_end(&mut socket, Want::Line),
        (b"last\r".to_vec(), false)
    );
    assert_eq!(socket.newline(), None);
    assert!(
        socket.line_scan.scanned <= pieces * piece + 20,
        "{} bytes scanned",
        socket.line_scan.scanned
    );
}

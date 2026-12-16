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

/// Runs every case of `dir` as a program.
fn programs(dir: &str) {
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let mut cases = 0;
    datadriven::walk(dir, |file| {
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
    assert!(cases > 0, "{dir} ran no case");
}

/// **The datagram sockets, run as programs**: a socket on several
/// addresses, the options, and the interfaces of a `MulticastSocket`
/// (spec: oosockets.udpsocket.several oosockets.options.datagram). They need
/// `localhost` to resolve to both `::1` and `127.0.0.1`.
#[test]
fn udp_programs() {
    programs("tests/oosockets_udp_cases");
}

/// **What only Linux has: every 127.x.y.z address, and a loopback interface
/// that carries a group's datagrams** (spec: oosockets.udpsocket.send.from
/// oosockets.multicastsocket.joined). They need `127.0.0.2` to be local and
/// IPv4 multicast on `lo`, as on a stock Linux system.
#[cfg(target_os = "linux")]
#[test]
fn udp_linux_programs() {
    programs("tests/oosockets_udp_linux_cases");
}

/// **FreeBSD refuses `disconnect` and the socket stays connected**
/// (spec: oosockets.udpsocket.disconnect.freebsd).
#[cfg(target_os = "freebsd")]
#[test]
fn freebsd_refuses_disconnect() {
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let program = "u = .UDPSocket~new(0, \"127.0.0.1\")\nu~connect(\"127.0.0.1\", 9)\n\
        do\n  u~disconnect\ncatch c = syntax\n  say c~code c~additional[2]\nend\n\
        say u~connected\n::requires \"oosockets.cls\"\n";
    let outcome = crate::run_program(
        "/t.rex",
        program.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(rendered(&outcome), "rc> 0\nout> 48.3 EOPNOTSUPP\nout> 1\n");
}

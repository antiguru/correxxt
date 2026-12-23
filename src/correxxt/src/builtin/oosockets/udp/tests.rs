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
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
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

/// **The datagram sockets, run as programs**: the options, the interfaces
/// of a `MulticastSocket`, and the datagrams that several activities wait
/// for (spec: oosockets.options.datagram oosockets.udpsocket.peek.activities).
/// They need IPv4 alone.
#[test]
fn udp_programs() {
    programs("tests/oosockets_udp_cases");
}

/// What the IPv6 cases need that a host may lack: `::1` on the loopback
/// interface, and `localhost` resolving to both `::1` and `127.0.0.1`.
fn ipv6_missing() -> Option<String> {
    use std::net::ToSocketAddrs as _;
    if let Err(error) = std::net::UdpSocket::bind("[::1]:0") {
        return Some(format!("no UDP socket can be made on ::1 ({error})"));
    }
    let found: Vec<std::net::IpAddr> = match ("localhost", 0).to_socket_addrs() {
        Ok(found) => found.map(|address| address.ip()).collect(),
        Err(error) => return Some(format!("localhost does not resolve ({error})")),
    };
    let wanted = [
        std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
        std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
    ];
    wanted
        .iter()
        .find(|address| !found.contains(address))
        .map(|address| format!("localhost resolves to {found:?}, without {address}"))
}

/// **The datagram sockets on IPv6 and IPv4 at once, run as programs**: a
/// socket on several addresses, and one on every address (spec:
/// oosockets.udpsocket.several oosockets.udpsocket.localaddress). A host
/// without IPv6 on its loopback interface fails this test, saying so, rather
/// than passing it untried.
#[test]
fn udp_ipv6_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    if let Some(missing) = ipv6_missing() {
        panic!(
            "this host cannot run the IPv6 cases of tests/oosockets_udp_ipv6_cases: {missing}; \
             they need ::1 on the loopback interface and localhost resolving to ::1 and \
             127.0.0.1"
        );
    }
    programs("tests/oosockets_udp_ipv6_cases");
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

/// **A send that finds no room waits until `sendTimeout` is over, counted from
/// the first time it found none, and then gives up** (spec:
/// oosockets.udpsocket.sendtimeout).
#[test]
fn a_send_without_room_gives_up_when_its_limit_is_over() {
    use super::{Room, Waited};
    use std::time::{Duration, Instant};
    // Only differences between instants matter here, so any instant will do.
    #[expect(clippy::disallowed_methods, reason = "the test makes its own instants")]
    let start = Instant::now();
    let limit = Some(Duration::from_millis(500));
    let deadline = start + Duration::from_millis(500);

    // The first look finds no room: it waits until the limit is over.
    let mut waited = Waited::default();
    assert!(matches!(waited.room(start, limit), Room::Until(Some(at)) if at == deadline));
    // A wait that ends early, with no room still, does not start the time over.
    assert!(
        matches!(waited.room(start + Duration::from_millis(200), limit), Room::Until(Some(at)) if at == deadline)
    );
    // Once the limit is over, it gives up.
    assert!(matches!(waited.room(deadline, limit), Room::Expired));

    // A wait that ended by its deadline gives up, whatever the clock says.
    let mut waited = Waited::default();
    assert!(matches!(waited.room(start, limit), Room::Until(Some(_))));
    waited.expired = true;
    assert!(matches!(waited.room(start, limit), Room::Expired));

    // A limit of 0 gives up at the first look, without a wait.
    let mut waited = Waited::default();
    assert!(matches!(
        waited.room(start, Some(Duration::ZERO)),
        Room::Expired
    ));

    // No limit, or one no clock reaches, waits as long as it takes.
    let mut waited = Waited::default();
    assert!(matches!(waited.room(start, None), Room::Until(None)));
    assert!(matches!(
        waited.room(start, Some(Duration::MAX)),
        Room::Until(None)
    ));
}

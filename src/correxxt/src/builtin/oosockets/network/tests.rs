/// The cases [`network_programs`] reads.
const NETWORK_CASES: &str = "tests/oosockets_network_cases";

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

/// **The `Network` class's methods, run as programs**: a halt ending a
/// lookup's wait, a timeout of 0, the arguments, and the interfaces
/// (spec: oosockets.network.canonicalname oosockets.network.localaddresses).
#[test]
fn network_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let _turn = crate::builtin::oosockets::lookup::tests::turn();
    let mut cases = 0;
    datadriven::walk(NETWORK_CASES, |file| {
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
    assert!(cases > 0, "{NETWORK_CASES} ran no case");
}

/// **The loopback interfaces' addresses come last among the local
/// addresses, and those of interfaces that are down not at all.**
#[test]
fn local_addresses_put_loopback_last() {
    use super::{Interface, local_address_list};
    use crate::builtin::oosockets::address::Address;
    let at = |text: &str| Address::parse(text.as_bytes()).expect("an address");
    let interfaces = [
        Interface {
            name: "lo".to_owned(),
            up: true,
            loopback: true,
            addresses: vec![at("127.0.0.1")],
            ..Interface::default()
        },
        Interface {
            name: "down".to_owned(),
            addresses: vec![at("10.0.0.1")],
            ..Interface::default()
        },
        Interface {
            name: "eth".to_owned(),
            up: true,
            addresses: vec![at("10.0.0.2"), at("fe80::1%999999")],
            ..Interface::default()
        },
    ];
    let shown: Vec<String> = local_address_list(&interfaces)
        .iter()
        .map(|address| address.text())
        .collect();
    assert_eq!(shown, ["10.0.0.2", "fe80::1%999999", "127.0.0.1"]);
}

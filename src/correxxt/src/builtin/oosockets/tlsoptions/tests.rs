use correxxt_core::ExtensionFields as _;

/// The cases [`tls_programs`] reads.
const TLS_CASES: &str = "tests/oosockets_tls_cases/programs";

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

/// **`TLSOptions` and `Certificate`, run as programs**, with the files of
/// `tests/oosockets_tls/` (spec: oosockets.tlsoptions.new
/// oosockets.tlsoptions.trust oosockets.tlsoptions.trusted
/// oosockets.tlsoptions.certificate oosockets.tlsoptions.certificate.names
/// oosockets.tlsoptions.clientcertificate oosockets.tlsoptions.minversion
/// oosockets.tlsoptions.protocols oosockets.tlsoptions.pin
/// oosockets.tlsoptions.pins oosockets.tlsoptions.files.errors
/// oosockets.tlsoptions.copy oosockets.tlsoptions.opensslversion
/// oosockets.certificate.new oosockets.certificate.fields
/// oosockets.certificate.fingerprintof oosockets.certificate.string).
#[test]
fn tls_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let mut cases = 0;
    datadriven::walk(TLS_CASES, |file| {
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
    assert!(cases > 0, "{TLS_CASES} ran no case");
}

/// **A copy has all of the settings as its own**, as `copy` clones the
/// native state (spec: oosockets.tlsoptions.copy). The own certificates are
/// here, as no program can see them until a server is made with them.
#[test]
fn copy_has_its_own_lists() {
    let identity =
        super::files::identity(std::path::Path::new("tests/oosockets_tls/server.pem"), b"")
            .expect("the fixture is a certificate with its key");
    let mut original = super::Held::default();
    original.lists.pins.push([1; 32]);
    let cloned = original.clone_fields();
    let cloned: &dyn std::any::Any = &*cloned;
    let copy = cloned
        .downcast_ref::<super::Held>()
        .expect("a copy's state is a Held");
    original
        .lists
        .own
        .push(super::Own::new(identity.chain, identity.key, Vec::new()));
    original.lists.pins.push([0; 32]);
    assert_eq!(copy.settings().own.len(), 0);
    assert_eq!(copy.settings().pins, vec![[1; 32]]);
    let mut copy = copy.clone();
    copy.lists.pins.push([2; 32]);
    copy.protocols.push(b"h2".to_vec());
    copy.min_version = super::Version::V1_3;
    copy.max_version = super::Version::V1_2;
    copy.client_auth = super::ClientAuth::Require;
    let settings = original.settings();
    assert_eq!(settings.pins, vec![[1; 32], [0; 32]]);
    assert_eq!(settings.own.len(), 1);
    assert!(settings.protocols.is_empty());
    assert_eq!(settings.min_version, super::Version::V1_2);
    assert_eq!(settings.max_version, super::Version::V1_3);
    assert_eq!(settings.client_auth, super::ClientAuth::None);
}

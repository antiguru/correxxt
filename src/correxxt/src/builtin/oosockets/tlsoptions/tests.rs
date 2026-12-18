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

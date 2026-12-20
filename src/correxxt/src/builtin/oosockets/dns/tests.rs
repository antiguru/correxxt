/// The programs [`dns_programs`] runs.
const PROGRAM_CASES: &str = "tests/oosockets_dns_cases/programs";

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

/// **`Network~lookup` and its settings, run as programs**: the arguments,
/// the settings as set, the records a
/// lookup answers, and a halt ending its wait (spec: oosockets.dns.lookup
/// oosockets.dns.nameservers oosockets.dns.record).
#[test]
fn dns_programs() {
    if !crate::builtin::oosockets::on_this_channel() {
        return;
    }
    let mut cases = 0;
    datadriven::walk(PROGRAM_CASES, |file| {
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
    assert!(cases > 0, "{PROGRAM_CASES} ran no case");
}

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
/// attempts, and the timeouts (spec: oosockets.tcpsocket.close.others
/// oosockets.tcpsocket.activities.order oosockets.tcpsocket.new.attempts).
#[test]
fn stream_programs() {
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

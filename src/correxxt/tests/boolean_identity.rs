//! A boolean that a built-in answers is the handle of `.true` or `.false`
//! (#599, ruling D15), as the oracle's is. Identity at the Rexx level is
//! unspecified (`spec/src/deviations.md`, Deviation 4); the table is this
//! crate's own consistency check, recorded from the oracle.
//!
//! * `eval`: each input line is an expression; the output is one line per
//!   input: `true` where the value's `identityHash` is that of `.true`,
//!   `false` likewise for `.false`, `other` for anything else (a number, say),
//!   or `ERR code` for the SYNTAX condition it raises.
//! * `eval_regexp`: as `eval`, with the crate's own `rxregexp.cls` required
//!   (the oracle runs it too, over its `rxregexp` library).
//! * `program`: the input is the whole program; the case records rc, stdout
//!   and stderr.
//!
//! Every program runs as its own `rexx` process with an API service of its
//! own, under a time limit on either side: a run stopped there fails the case
//! with what it printed. Recording: `BOOLEAN_IDENTITY_RECORD=1 REWRITE=1` runs the cases on the
//! oracle (`REXX_ORACLE_ROOT`), each with an `XDG_RUNTIME_DIR` of its own; the
//! `rxapi` daemons it starts are left running and are the recorder's to stop.

mod support;

use std::path::{Path, PathBuf};
use std::process::Stdio;

use support::{bounded::Report, rexx_service};

const CASES: &str = "tests/boolean_identity";

fn scratch() -> PathBuf {
    rexx_service::scratch("boolean_identity")
}

/// The program an `eval` case runs.
fn eval_program(lines: &[&str], requires: Option<&str>) -> String {
    let mut program = String::new();
    for (index, line) in lines.iter().enumerate() {
        program.push_str(&format!(
            "signal on syntax name s{index}\nv = {line}\ncall show v\nsignal n{index}\n\
             s{index}: say 'ERR' condition('o')~code\nn{index}: nop\n"
        ));
    }
    program.push_str(
        "exit\nshow: procedure\n  use arg v\n  h = v~identityHash\n  \
         if h == .true~identityHash then say 'true'\n  \
         else if h == .false~identityHash then say 'false'\n  else say 'other'\n  return\n",
    );
    if let Some(package) = requires {
        program.push_str(&format!("::requires '{package}'\n"));
    }
    program
}

/// Runs `program` from a fresh directory, on the oracle where `oracle`.
fn run(name: usize, program: &str, oracle: bool) -> (i32, String, String) {
    let rexx = if oracle {
        rexx_service::oracle_rexx()
    } else {
        rexx_service::own_rexx().to_path_buf()
    };
    run_on(
        &scratch(),
        name,
        program,
        oracle,
        &rexx,
        rexx_service::CASE_BOUND,
    )
}

/// [`run`] under `root`, on `rexx`, which stands for the oracle where
/// `oracle`, under `bound` seconds.
fn run_on(
    root: &Path,
    name: usize,
    program: &str,
    oracle: bool,
    rexx: &Path,
    bound: &str,
) -> (i32, String, String) {
    let dir = root.join(format!("case{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a case directory");
    let path = dir.join("probe.rex");
    std::fs::write(&path, program).expect("the program");
    if program.contains("rxregexp.cls") {
        let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("packages/rxregexp.cls");
        std::fs::copy(package, dir.join("rxregexp.cls")).expect("the package");
    }
    let api = rexx_service::service(oracle);
    let report = Report::new();
    let mut command = rexx_service::with_service(
        rexx_service::bounded_within(rexx, &report, bound),
        oracle,
        api.dir(),
    );
    let output = command
        .arg("probe.rex")
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("rexx runs");
    drop(api);
    let output = report.ended_on_its_own(output, "probe.rex");
    let _ = std::fs::remove_dir_all(&dir);
    // The message text of an error report is not specified, so a recorded
    // answer holds the code and subcode of each report on stderr and not its
    // text.
    let channel = |bytes: &[u8]| {
        String::from_utf8_lossy(&support::error_text::cut_error_texts(bytes)).into_owned()
    };
    let raw = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    (
        output.status.code().unwrap_or(-1),
        raw(&output.stdout),
        channel(&output.stderr),
    )
}

#[test]
fn built_in_booleans_are_the_handles_the_oracle_answers() {
    let record = std::env::var_os("BOOLEAN_IDENTITY_RECORD").is_some();
    let mut cases = 0;
    datadriven::walk(CASES, |file| {
        file.run(|case| {
            cases += 1;
            let lines: Vec<&str> = case.input.lines().collect();
            match case.directive.as_str() {
                "eval" | "eval_regexp" => {
                    let requires = (case.directive == "eval_regexp").then_some("rxregexp.cls");
                    let (rc, stdout, stderr) = run(cases, &eval_program(&lines, requires), record);
                    assert_eq!(rc, 0, "{stderr}");
                    stdout
                }
                "program" => {
                    let (rc, stdout, stderr) =
                        run(cases, &format!("{}\n", case.input.trim_end()), record);
                    format!("rc {rc}\n[stdout]\n{stdout}[stderr]\n{stderr}")
                }
                other => panic!("unknown directive {other}"),
            }
        });
    });
    assert!(cases > 0, "no case ran");
    rexx_service::remove_scratch("boolean_identity");
}

/// A recording run that does not end within its bound fails the case, with
/// what it printed before it was stopped. A stub stands for the oracle: it
/// prints a line and then sleeps past the bound, where it would end by itself.
#[test]
#[should_panic(expected = "--- stdout\nbefore the bound\n")]
fn a_recording_run_past_its_bound_fails_with_its_output() {
    let root = rexx_service::scratch("boolean_identity_stub");
    let stub = root.join("rexx");
    std::fs::write(&stub, "#!/bin/sh\necho 'before the bound'\nexec sleep 5\n").expect("the stub");
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("the stub is executable");
    run_on(&root, 0, "say 1\n", true, &stub, "1");
}

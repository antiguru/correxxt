//! A `TraceObject~setMakeString` method that fails while it renders a trace
//! line or a line of an error report, run as a process of its own so that
//! standard output, standard error and the exit code can each be read.

#[path = "support/bounded.rs"]
mod bounded;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bounded::Owned;

/// How long a program gets to end.
const BOUND: Duration = Duration::from_secs(60);

/// A fresh directory for the test `name`, holding `p.rex` with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// The exit code, standard output and standard error of `p.rex` in `dir`.
fn run(dir: &Path) -> (Option<i32>, String, String) {
    let child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let output = child.output_within(BOUND, "rexx");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A renderer that refuses only the line of `x = 1`, with `destination` set
/// first where there is one.
fn refusing_one_line(destination: &str) -> String {
    format!(
        "{destination}\n\
         .traceobject~setMakeString('use arg o; if o~traceline~pos(\"x = 1\") > 0 then return 1/0; return \"R:\" o~traceline~strip')\n\
         signal on syntax\n\
         trace r\n\
         y = 2\n\
         x = 1\n\
         trace off\n\
         say 'not reached'\n\
         exit\n\
         syntax:\n\
         trace off\n\
         say 'trapped' condition('o')~code 'at' sigl\n"
    )
}

/// **The refused line ends alike for every destination**: written to
/// standard output, with the condition raised at the clause, which a trap
/// takes. The lines the method renders go to the destination. Before, the
/// error stream wrote the refused line in the default format, raised nothing,
/// and the program ran on.
// spec: class.traceobject.setmakestring.fails
#[test]
fn a_refused_rendering_is_raised_whatever_the_destination() {
    for (name, destination) in [
        ("default", ""),
        ("error", ".traceoutput~destination(.error)"),
        ("output", ".traceoutput~destination(.output)"),
    ] {
        let dir = fixture(
            &format!("renderer-refuses-{name}"),
            &refusing_one_line(destination),
        );
        let (code, stdout, stderr) = run(&dir);
        let before = "R: 5 *-* y = 2\nR: >>>   \"2\"\n";
        let refused = "     6 *-* x = 1\n";
        let handler = "R: 10 *-* syntax:\nR: 11 *-* trace off\n";
        let trapped = "trapped 42.3 at 6\n";
        assert_eq!(code, Some(0), "{name}: {stdout:?} {stderr:?}");
        if name == "output" {
            assert_eq!(
                stdout,
                format!("{before}{refused}{handler}{trapped}"),
                "{name}"
            );
        } else {
            assert_eq!(stdout, format!("{refused}{trapped}"), "{name}");
            assert_eq!(stderr, format!("{before}{handler}"), "{name}");
        }
    }
}

/// **A method that refuses every line, the error report's too, still leaves
/// the whole report, on standard output, and the run ends with the error's
/// code**, with nothing that loops.
// spec: class.traceobject.setmakestring.fails
#[test]
fn a_report_the_method_refuses_is_written_whole() {
    let dir = fixture(
        "renderer-refuses-report",
        ".traceobject~setMakeString('return 1/0')\n\
         say 'before'\n\
         trace r\n\
         x = 1\n\
         say 'not reached'\n",
    );
    let (code, stdout, stderr) = run(&dir);
    assert_eq!(code, Some(214), "{stdout:?} {stderr:?}");
    assert!(
        stdout.starts_with("before\n     4 *-* x = 1\n"),
        "{stdout:?}"
    );
    assert!(
        stdout.ends_with("Error 42.3:  Arithmetic overflow; divisor must not be zero.\n"),
        "{stdout:?}"
    );
    assert!(!stdout.contains("not reached"), "{stdout:?}");
}

/// **An exhausted control stack while a line is rendered is the
/// interpreter's own**: the line goes to its destination in the default
/// format and nothing is raised, for the default destination, `.error` and
/// `.output` alike. The method here renders by asking for the rendering
/// again, without end.
// spec: class.traceobject.setmakestring.fails
#[test]
fn an_exhausted_stack_while_rendering_raises_nothing() {
    for (name, destination, on_output) in [
        ("default", "", false),
        ("error", ".traceoutput~destination(.error)", false),
        ("output", ".traceoutput~destination(.output)", true),
    ] {
        let dir = fixture(
            &format!("renderer-exhausts-stack-{name}"),
            &format!(
                "{destination}\n\
                 .traceobject~setMakeString('use arg o; return o~makeString')\n\
                 say 'before'\n\
                 trace r\n\
                 x = 1\n\
                 trace off\n\
                 say 'after'\n"
            ),
        );
        let (code, stdout, stderr) = run(&dir);
        // A wrong run writes a report as deep as the stack: its start says enough.
        let start = |text: &str| text.chars().take(300).collect::<String>();
        assert_eq!(
            code,
            Some(0),
            "{name}: {:?} {:?}",
            start(&stdout),
            start(&stderr)
        );
        let (shown, other) = if on_output {
            (&stdout, &stderr)
        } else {
            (&stderr, &stdout)
        };
        assert!(
            shown.contains("     5 *-* x = 1\n"),
            "{name}: {:?}",
            start(shown)
        );
        assert!(
            stdout.starts_with("before\n"),
            "{name}: {:?}",
            start(&stdout)
        );
        assert!(stdout.ends_with("after\n"), "{name}: {:?}", start(&stdout));
        assert!(!other.contains("x = 1"), "{name}: {:?}", start(other));
    }
}

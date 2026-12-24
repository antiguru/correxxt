//! What the commands `rexx` and `rexxc` do in what order, and how often.

use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// A directory of its own for one test, removed at its end.
struct Place(PathBuf);

impl Place {
    fn new(test: &str) -> Place {
        let path = std::env::temp_dir().join(format!("command-line-{}-{test}", std::process::id()));
        fs::create_dir_all(&path).expect("a directory for the test");
        Place(path)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), text).expect("a file of the test");
    }

    fn command(&self, program: &str, words: &[&str]) -> Command {
        let mut command = Command::new(program);
        command
            .args(words)
            .current_dir(&self.0)
            .stdin(Stdio::null());
        command
    }

    fn rexx(&self, words: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_rexx"), words)
            .output()
            .expect("rexx starts")
    }

    fn rexxc(&self, words: &[&str]) -> Command {
        self.command(env!("CARGO_BIN_EXE_rexxc"), words)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// `env.invocation.optstring`: a file that the directive requires is loaded once, whatever
/// becomes of the program.
#[test]
fn the_options_are_read_once() {
    let place = Place::new("once");
    place.write("x.cls", "say 'prolog'\n");
    place.write("p.rex", "say 'main'\n");
    place.write("empty.rex", "");
    place.write("bad.rex", "say (\n");
    for (program, output, status, error) in [
        ("empty.rex", "prolog\n", 0, ""),
        ("p.rex", "prolog\nmain\n", 0, ""),
        ("bad.rex", "prolog\n", 221, "Error 35.1:"),
        ("nosuch", "prolog\n", 253, "Error 3.901:"),
    ] {
        let ran = place.rexx(&["-o", "::requires 'x.cls'", program]);
        assert_eq!(text(&ran.stdout), output, "{program}");
        assert!(text(&ran.stderr).contains(error), "{program}");
        assert_eq!(ran.status.code(), Some(status), "{program}");
    }
}

/// `env.invocation.optstring`: that file has the standard input and the words of the command also
/// where the program cannot run.
#[test]
fn a_file_that_the_options_require_reads_what_the_program_would() {
    let place = Place::new("reads");
    place.write("x.cls", "say '['linein()']' .syscargs~items\n");
    place.write("in", "one\n");
    place.write("p.rex", "nop\n");
    place.write("bad.rex", "say (\n");
    for program in ["p.rex", "bad.rex", "nosuch"] {
        let ran = place
            .command(
                env!("CARGO_BIN_EXE_rexx"),
                &["-o", "::requires 'x.cls'", program, "A", "B"],
            )
            .stdin(File::open(place.0.join("in")).expect("the input"))
            .output()
            .expect("rexx starts");
        assert_eq!(text(&ran.stdout), "[one] 2\n", "{program}");
    }
}

/// `env.invocation.optstring`: what the directive requires runs before the program and what that
/// requires, and an error in it ends the command.
#[test]
fn a_file_that_the_options_require_runs_first() {
    let place = Place::new("first");
    place.write("x.cls", "say 'prolog'\n");
    place.write("y.cls", "say 'prolog y'\n");
    place.write("ends.cls", "exit 5\n");
    place.write("fails.cls", "x = 1 / 0\n");
    place.write("same.rex", "say 'main'\n::requires 'x.cls'\n");
    place.write("other.rex", "say 'main'\n::requires 'y.cls'\n");
    place.write("p.rex", "say 'main' digits()\n");
    for (words, output, status) in [
        (&["::requires 'x.cls'", "same.rex"][..], "prolog\nmain\n", 0),
        (
            &["::requires 'x.cls'", "other.rex"],
            "prolog\nprolog y\nmain\n",
            0,
        ),
        (&["::requires 'ends.cls'", "p.rex"], "main 9\n", 0),
        (&["::requires 'fails.cls'", "p.rex"], "", 214),
        (&["::requires 'no.cls'", "p.rex"], "", 213),
        (
            &["::requires 'x.cls'", "-o", "digits 12", "p.rex"],
            "main 12\n",
            0,
        ),
        (&["::requires 'no.cls'", "-e", "say digits()"], "9\n", 0),
    ] {
        let ran = place.rexx(&[&["-o"], words].concat());
        assert_eq!(text(&ran.stdout), output, "{words:?}");
        assert_eq!(ran.status.code(), Some(status), "{words:?}");
    }
}

/// `env.invocation.optstring`: the string and the directives of the program are each checked
/// without the other.
#[test]
fn the_options_do_not_join_those_of_the_program() {
    let place = Place::new("apart");
    place.write("fuzz.rex", "say digits() fuzz()\n::options fuzz 12\n");
    place.write("digits.rex", "say digits() fuzz()\n::options digits 20\n");
    for (options, program) in [
        ("digits 20", "fuzz.rex"),
        ("::options digits 20 fuzz 15", "fuzz.rex"),
        ("fuzz 12", "digits.rex"),
    ] {
        let ran = place.rexx(&["-o", options, program]);
        let report = text(&ran.stderr);
        assert!(report.contains("Error 33.1:"), "{options}: {report}");
        assert_eq!(
            (ran.status.code(), text(&ran.stdout)),
            (Some(223), String::new())
        );
    }
}

/// `env.invocation.optstring`: options that are refused are all that is reported.
#[test]
fn refused_options_come_before_a_program_that_cannot_run() {
    let place = Place::new("refused");
    place.write("p.rex", "say 'main'\n");
    place.write("bad.rex", "say (\n");
    assert!(
        place
            .rexxc(&["p.rex", "damaged", "-s"])
            .status()
            .expect("rexxc starts")
            .success()
    );
    let mut image = fs::read(place.0.join("damaged")).expect("the image");
    image.push(b'x');
    place.write("damaged", image);
    for (program, error, status) in [
        ("damaged", "Error 3.903:", 253),
        ("bad.rex", "Error 35.1:", 221),
        ("nosuch", "Error 3.901:", 253),
    ] {
        let ran = place.rexx(&["-o", "digits 12", program]);
        assert!(text(&ran.stderr).contains(error), "{program}");
        assert_eq!(ran.status.code(), Some(status), "{program}");
        let ran = place.rexx(&["-o", "bogus", program]);
        let report = text(&ran.stderr);
        assert!(report.contains("Error 25.924:"), "{program}: {report}");
        assert!(!report.contains(error), "{program}: {report}");
        assert_eq!(ran.status.code(), Some(231), "{program}");
    }
}

/// `env.invocation.rexxc.banner`: the banner is written before the report, where both go to one
/// file.
#[test]
fn rexxc_writes_its_banner_before_a_report() {
    let place = Place::new("banner");
    let both = place.0.join("both");
    let file = File::create(&both).expect("a file for both streams");
    let status = place
        .rexxc(&["nosuch"])
        .stdout(file.try_clone().expect("the file again"))
        .stderr(file)
        .status()
        .expect("rexxc starts");
    assert_eq!(status.code(), Some(253));
    let both = text(&fs::read(both).expect("both streams"));
    let banner = both.find("Build date:").expect("a banner");
    assert!(
        banner < both.find("Error 3.901:").expect("a report"),
        "{both}"
    );
}

/// A stream that refuses the banner keeps `rexxc` from nothing.
#[cfg(target_os = "linux")]
#[test]
fn rexxc_goes_on_when_its_output_is_refused() {
    let place = Place::new("full");
    place.write("p.rex", "say 'main'\n");
    let full = || {
        let mut options = File::options();
        options.write(true).open("/dev/full").expect("/dev/full")
    };
    let status = place.rexxc(&["p.rex", "out"]).stdout(full()).status();
    assert_eq!(status.expect("rexxc starts").code(), Some(0));
    assert_eq!(text(&place.rexx(&["out"]).stdout), "main\n");
    let ran = place.rexxc(&["nosuch"]).stdout(full()).output();
    let ran = ran.expect("rexxc starts");
    assert_eq!(ran.status.code(), Some(253));
    assert!(text(&ran.stderr).contains("Error 3.901:"));
    let status = place
        .rexxc(&["p.rex"])
        .stdout(full())
        .stderr(full())
        .status();
    assert_eq!(status.expect("rexxc starts").code(), Some(0));
}

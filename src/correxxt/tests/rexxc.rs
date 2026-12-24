//! `rexxc` against the oracle's, and against `corpus/errors/parse-errors.tsv`.
//!
//! Each case of `tests/rexxc/cases` runs both binaries with the same words
//! from a directory of the same programs, and the three descriptors must
//! agree. The recorded block is the oracle's, normalised; the `-v` banner is
//! correxxt's own (Deviation 96), so the oracle's is mapped to it first. A case's input is
//! its words, one per line: `\xHH` is a byte. `out=NAME` reports the first
//! bytes of the file [`output_name`] spells after the run, the part of an
//! image both sides write alike, and removes it.

#[path = "support/api_socket.rs"]
mod api_socket;
#[path = "support/banner.rs"]
mod banner;
#[path = "support/error_text.rs"]
mod error_text;
#[path = "support/oracle_runtime.rs"]
mod oracle_runtime;

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rayon::prelude::*;

const CASE_DIR: &str = "tests/rexxc";

/// The oracle's address-space cap, in KiB.
const ORACLE_MEMORY_LIMIT_KIB: u64 = 1_048_576;

const ORACLE_ROOT: &str = env!("REXX_ORACLE_ROOT");

/// How much of an output file a case reports: the `#!` line and the binary
/// tag with two of its pad bytes, or the encoded tag.
const IMAGE_PREFIX: usize = 31;

/// The programs every case runs among.
fn lay_fixture(dir: &Path) {
    let file = |name: &[u8], text: &str| {
        let path = dir.join(PathBuf::from(OsString::from_vec(name.to_vec())));
        std::fs::write(path, text).expect("a fixture file");
    };
    file(b"ok.rex", "say 1\n");
    file(b"bad.rex", "say (\n");
    file(b"a b.rex", "say 1\n");
    file(b"c\xffd.rex", "say 2\n");
    file(b"e f.rex", "say (\n");
    file(
        b"lib.rex",
        "say 'prolog'\n::routine r external \"LIBRARY x\"\n",
    );
    file(b"cls.rex", "::class a subclass zzz\n");
    file(b"req.rex", "::requires 'nosuch.rex'\n");
    file(b"reqlib.rex", "say 'p'\n::requires 'nosuchlibzz' LIBRARY\n");
    file(
        b"reg.rex",
        "say 'p'\n::routine r external 'REGISTERED nosuchlibzz ent'\n",
    );
    file(
        b"rexxent.rex",
        "::method m external \"LIBRARY REXX nosuchentry\"\n",
    );
    file(b"ro.rxo", "old\n");
    file(b"same.rex", "say 1\n");
    file(b"old.rxo", "old\n");
    file(b"old2.rxo", "old\n");
    file(b"locked.rex", "say 1\n");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(dir.join("ro.rxo"), std::fs::Permissions::from_mode(0o444))
        .expect("the read-only output");
    std::fs::set_permissions(
        dir.join("locked.rex"),
        std::fs::Permissions::from_mode(0o000),
    )
    .expect("the unreadable program");
}

/// The output file a case's `out` argument names: one of the names
/// `datadriven` cannot carry in an argument, or the name itself.
fn output_name(name: &str) -> PathBuf {
    let bytes: &[u8] = match name {
        "blank_rxo" => b"o p.rxo",
        "ff_rxo" => b"q\xffr.rxo",
        other => other.as_bytes(),
    };
    PathBuf::from(OsString::from_vec(bytes.to_vec()))
}

/// `line` with each `\xHH` as its byte.
fn unescape(line: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut rest = line.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if let Some(hex) = rest.strip_prefix(b"\\x").filter(|hex| hex.len() >= 2) {
            let digits = std::str::from_utf8(&hex[..2]).expect("hex digits");
            bytes.push(u8::from_str_radix(digits, 16).expect("a hex byte"));
            rest = &hex[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    bytes
}

/// `bytes` with every byte outside printable ASCII as `\xHH`.
fn escaped(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &byte in bytes {
        if byte == b'\n' || (0x20..0x7f).contains(&byte) && byte != b'\\' {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("\\x{byte:02X}"));
        }
    }
    out
}

/// The three descriptors as the case file records them, with the fixture's
/// directory as `DIR` and the banner as [`banner::recorded`] shows it.
fn render(dir: &Path, stdout: &[u8], stderr: &[u8], status: Option<i32>, oracle: bool) -> String {
    let dir = escaped(dir.as_os_str().as_encoded_bytes());
    let mut rendered = match status {
        Some(code) => format!("rc> {code}\n"),
        None => "rc> none\n".to_string(),
    };
    for (tag, bytes) in [("out", stdout), ("err", stderr)] {
        // The message text of an error report is not specified, so a recorded
        // answer holds the code and subcode of each report on stderr and not
        // its text.
        let bytes = if tag == "err" {
            error_text::cut_error_texts(bytes)
        } else {
            bytes.to_vec()
        };
        let text = escaped(&bytes).replace(&dir, "DIR");
        for line in banner::recorded(text.lines(), oracle) {
            // The statuses 254 and 255 end a command that prints a message
            // or the usage text, whose wording is not specified
            // (`r[conv.error.text]`): each of their lines but the banner's
            // is recorded as `<message>`.
            let banner_line = [
                "correxxt ",
                "Build date: ",
                "Addressing mode: ",
                "Licensed under ",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix));
            let line = if matches!(status, Some(254 | 255)) && tag == "out" && !banner_line {
                "<message>".to_string()
            } else {
                line
            };
            rendered.push_str(&format!("{tag}> {line}\n"));
        }
    }
    rendered
}

/// A command running `program` from `dir` under `timeout`, the oracle's
/// under its address-space cap.
fn command(program: &Path, dir: &Path, oracle: bool) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command.args(["-k", "5", "20"]);
    if oracle {
        command
            .arg("sh")
            .arg("-c")
            .arg(format!(
                "ulimit -v {ORACLE_MEMORY_LIMIT_KIB} && exec \"$0\" \"$@\""
            ))
            .env("LD_LIBRARY_PATH", Path::new(ORACLE_ROOT).join("lib"))
            .env("XDG_RUNTIME_DIR", oracle_runtime::dir());
    }
    command
        .arg(program)
        .current_dir(dir)
        .env_remove("REXX_PATH")
        .stdin(Stdio::null());
    command
}

/// Runs `program` with the case's words from `dir`, and reports and removes
/// the output file the case names.
fn run(program: &Path, dir: &Path, case: &datadriven::TestCase, oracle: bool) -> String {
    let args: Vec<OsString> = case
        .input
        .lines()
        .map(|line| OsString::from_vec(unescape(line)))
        .collect();
    let output = command(program, dir, oracle)
        .args(&args)
        .output()
        .expect("the binary starts");
    let mut rendered = render(
        dir,
        &output.stdout,
        &output.stderr,
        output.status.code(),
        oracle,
    );
    for (key, values) in &case.args {
        assert_eq!(key, "out", "unknown argument {key}");
        let name = values.first().expect("a file name");
        let file = dir.join(output_name(name));
        match std::fs::read(&file) {
            Ok(bytes) => {
                let prefix = &bytes[..bytes.len().min(IMAGE_PREFIX)];
                rendered.push_str(&format!("file> {}\n", escaped(prefix).replace('\n', "\\n")));
                if name != "ro.rxo" {
                    std::fs::remove_file(&file).expect("the output is removed");
                }
            }
            Err(_) => rendered.push_str("file> absent\n"),
        }
    }
    rendered
}

/// A fresh directory below the target's temporary directory.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rexxc-{name}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("an old scratch directory");
    }
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    dir
}

/// A fresh fixture directory for one side.
fn fixture(side: &str) -> PathBuf {
    let dir = scratch(side);
    lay_fixture(&dir);
    dir
}

fn oracle_bin(name: &str) -> PathBuf {
    let binary = Path::new(ORACLE_ROOT).join("bin").join(name);
    assert!(
        binary.is_file(),
        "the oracle is missing at {}",
        binary.display()
    );
    binary
}

// The cases cover the rules of the section "Programs without source" of the
// invocation page that are about the command.
// spec: env.invocation.rexxc.words, env.invocation.rexxc.check
// spec: env.invocation.rexxc.banner, env.invocation.rexxc.names
// spec: env.invocation.rexxc.output, env.invocation.rexxc.translation
// spec: env.invocation.rexxc.status
#[test]
fn the_command_line_answers_as_the_oracles_does() {
    let oracle = oracle_bin("rexxc");
    let ours = Path::new(env!("CARGO_BIN_EXE_rexxc"));
    let (theirs_dir, ours_dir) = (fixture("oracle"), fixture("crate"));
    let mut cases = 0usize;
    let mut diverged = Vec::new();
    datadriven::walk(CASE_DIR, |file| {
        file.run(|case| {
            assert_eq!(
                case.directive, "run",
                "unknown directive {:?}",
                case.directive
            );
            cases += 1;
            let theirs = run(&oracle, &theirs_dir, case, true);
            let crate_side = run(ours, &ours_dir, case, false);
            if crate_side != theirs {
                diverged.push(format!(
                    "{}:\n--- oracle\n{theirs}--- crate\n{crate_side}",
                    case.input.replace('\n', " ")
                ));
            }
            theirs
        });
    });
    std::fs::remove_dir_all(&theirs_dir).expect("the oracle fixture is removed");
    std::fs::remove_dir_all(&ours_dir).expect("the crate fixture is removed");
    assert!(cases > 0, "{CASE_DIR} produced no cases");
    assert!(diverged.is_empty(), "{}", diverged.join("\n"));
}

/// One row of `parse-errors.tsv`.
struct Row {
    line: usize,
    class: String,
    expect: String,
    main_line: String,
    program: Vec<u8>,
}

/// A field with the file's escapes decoded: `\\`, `\t`, `\n`, `\r`, `\xNN`.
fn decode(field: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bytes = field.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(b'\\') => out.push(b'\\'),
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b'x') => {
                let digits: Vec<u8> = bytes.by_ref().take(2).collect();
                let digits = std::str::from_utf8(&digits).expect("hex digits");
                out.push(u8::from_str_radix(digits, 16).expect("a hex byte"));
            }
            other => panic!("unknown escape {other:?} in {field:?}"),
        }
    }
    out
}

fn rows() -> Vec<Row> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../corpus/errors/parse-errors.tsv"
    ))
    .expect("parse-errors.tsv");
    let mut rows = Vec::new();
    let mut header = true;
    for (index, line) in text.lines().enumerate() {
        if line.starts_with('#') {
            continue;
        }
        if header {
            header = false;
            continue;
        }
        let fields: Vec<&str> = line.splitn(4, '\t').collect();
        let [class, expect, main_line, program] = fields[..] else {
            panic!("line {}: four fields", index + 1);
        };
        rows.push(Row {
            line: index + 1,
            class: class.to_string(),
            expect: expect.to_string(),
            main_line: main_line.to_string(),
            program: decode(program),
        });
    }
    rows
}

/// Runs this crate's `rexxc FILE -s` on `program`, from a fresh directory
/// below `root`. A `REGISTERED` directive registers its function with the
/// API service of `root`'s run ([`api_socket::api_dir`]), which
/// [`stop_service`] ends.
fn compile(root: &Path, name: &str, program: &[u8]) -> std::process::Output {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("a row directory");
    std::fs::write(dir.join("p.rex"), program).expect("the program");
    command(Path::new(env!("CARGO_BIN_EXE_rexxc")), &dir, false)
        .args(["p.rex", "-s"])
        .env("REXX_API_DIR", api_socket::api_dir(root))
        .output()
        .expect("rexxc starts")
}

/// Stops the API service [`compile`] may have started for `root`'s run and
/// removes its directory.
fn stop_service(root: &Path) {
    api_socket::end_api_dir(root);
}

/// How this crate's `rexxc` answer for a row stands against the recorded one.
enum Answer {
    Agrees,
    /// A licensed Deviation: this crate's error number and the oracle's.
    Deviation(String, String),
    Disagrees(String),
}

/// The `major.sub` of the `Error major.sub:` line in `stderr`.
fn secondary_code(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr).lines().find_map(|line| {
        let code = line.strip_prefix("Error ")?.split_once(':')?.0;
        (code.contains('.')
            && code
                .bytes()
                .all(|byte| byte == b'.' || byte.is_ascii_digit()))
        .then(|| code.to_string())
    })
}

/// Whether this crate answering `ours` where the oracle answers `oracle` is
/// a licensed Deviation: 38, a `TO` or `BY` after a `DO OVER` or `DO WITH`
/// header's `FOR` count, and 39, a `THEN` followed by a colon
/// (pinned by `src/parse/tests/errors.rs`).
fn licensed(ours: &str, oracle: &str) -> bool {
    matches!(
        (ours, oracle),
        ("25.927", "49.2") | ("18.1" | "18.2", "35.1")
    )
}

/// What this crate's `rexxc` answers for `row`, against the recorded answer.
fn answer(root: &Path, row: &Row) -> Answer {
    let output = compile(root, &row.line.to_string(), &row.program);
    let status = output.status.code();
    let agrees = if row.expect == "ok" {
        status == Some(0) && output.stderr.is_empty()
    } else {
        let (major, _) = row.expect.split_once('.').expect("major.sub");
        let major: i32 = major.parse().expect("a major number");
        // The message text is not specified, so the two report lines are
        // compared by their code and subcode and the reported line.
        let secondary = format!("Error {}:", row.expect);
        let main = format!(" line {}:", row.main_line);
        let stderr = error_text::cut_error_texts(&output.stderr);
        status == Some(256 - major)
            && stderr
                .split(|&byte| byte == b'\n')
                .any(|line| line == secondary.as_bytes())
            && stderr
                .windows(main.len())
                .any(|window| window == main.as_bytes())
    };
    if agrees {
        return Answer::Agrees;
    }
    if let Some(ours) = secondary_code(&output.stderr)
        && licensed(&ours, &row.expect)
    {
        return Answer::Deviation(ours, row.expect.clone());
    }
    Answer::Disagrees(format!(
        "line {}: expected {} at {}, got rc {status:?}, stderr {:?}",
        row.line,
        row.expect,
        row.main_line,
        String::from_utf8_lossy(&output.stderr)
    ))
}

#[test]
fn rexxc_agrees_with_every_recorded_parse_error_row() {
    let rows = rows();
    // A DIGITS value past `usize::MAX` is refused on a narrower target
    // (`docs/design/architecture.md`, 32-bit targets), where the oracle's 64-bit build
    // accepts it.
    let narrow_only = |row: &&Row| {
        cfg!(target_pointer_width = "64") || row.program != b"::options digits 123456789012345678\n"
    };
    let checked: Vec<&Row> = rows.iter().filter(narrow_only).collect();
    assert!(
        checked.iter().any(|row| row.class == "install"
            && row
                .program
                .windows(10)
                .any(|w| w.eq_ignore_ascii_case(b"REGISTERED"))),
        "an install row naming REGISTERED is checked"
    );
    assert!(
        checked
            .iter()
            .any(|row| row.class == "install" && row.expect == "98.903"),
        "the library-binding rows are checked"
    );
    let root = scratch("tsv");
    let answers: Vec<(&Row, Answer)> = checked
        .par_iter()
        .map(|row| (*row, answer(&root, row)))
        .collect();
    stop_service(&root);
    std::fs::remove_dir_all(&root).expect("the row directories are removed");
    let mut deviations = Vec::new();
    let mut disagreements = Vec::new();
    for (row, answer) in answers {
        match answer {
            Answer::Agrees => {}
            Answer::Deviation(ours, oracle) => {
                deviations.push((
                    String::from_utf8_lossy(&row.program).into_owned(),
                    ours,
                    oracle,
                ));
            }
            Answer::Disagrees(text) => disagreements.push(text),
        }
    }
    deviations.sort();
    let deviation = |program: &str, ours: &str, oracle: &str| {
        (program.to_string(), ours.to_string(), oracle.to_string())
    };
    assert_eq!(
        deviations,
        [
            deviation("do i over x for 1 by 2\nend\n", "25.927", "49.2"),
            deviation("do i over x for 1 to 2\nend", "25.927", "49.2"),
            deviation("do with index i over x for 1 to 2\nend\n", "25.927", "49.2"),
            deviation("if 1 = 1\nthen: nop", "18.1", "35.1"),
            deviation("select\nwhen 1 = 1\nthen: nop\nend", "18.2", "35.1"),
        ],
        "the licensed deviations changed"
    );
    assert!(
        disagreements.is_empty(),
        "{} of {} rows disagree:\n{}",
        disagreements.len(),
        checked.len(),
        disagreements.join("\n")
    );
}

/// `REGISTERED` registers the routine's name, then raises 90.999 for its
/// entry point: this crate calls no classic function.
#[test]
fn registered_registers_then_fails_to_resolve() {
    let program = b"::routine r external \"REGISTERED x y\"\n";
    assert!(
        rows().iter().any(|row| row.program == program),
        "the witness is a recorded row"
    );
    let root = scratch("registered");
    let output = compile(&root, "witness", program);
    stop_service(&root);
    std::fs::remove_dir_all(&root).expect("the witness directory is removed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(166), "{stderr}");
    assert!(stderr.contains("Error 90.999:  "), "{stderr}");
}

#[test]
fn the_oracle_refuses_this_crates_images_as_another_versions() {
    let dir = scratch("oracle-reads");
    std::fs::write(dir.join("p.rex"), "say 'compiled'\n").expect("the program");
    for (image, flags) in [("b.rxo", &[][..]), ("e.rxo", &["-e"][..])] {
        let written = command(Path::new(env!("CARGO_BIN_EXE_rexxc")), &dir, false)
            .args(["p.rex", image, "-s"])
            .args(flags)
            .output()
            .expect("rexxc starts");
        assert_eq!(written.status.code(), Some(0), "{image}");
        let bytes = std::fs::read(dir.join(image)).expect("the image");
        assert!(bytes.starts_with(b"#!/usr/bin/env rexx\n/**/@REXX"));
        let ran = command(&oracle_bin("rexx"), &dir, true)
            .arg(image)
            .output()
            .expect("the oracle starts");
        assert_eq!(
            render(&dir, &ran.stdout, &ran.stderr, ran.status.code(), true),
            "rc> 253\nerr> Error 3:\nerr> Error 3.903:\n",
            "{image}"
        );
    }
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
}

// spec: env.invocation.rexxc.damaged
/// An image followed by more bytes runs as it does without them, in the
/// binary form, and one cut short is refused with 3.903 and status 253.
#[test]
fn bytes_after_an_image_do_not_stop_it_running() {
    let dir = scratch("image-with-trailing-bytes");
    std::fs::write(dir.join("p.rex"), "say 'ran'\nexit 3\n").expect("the program");
    let written = command(Path::new(env!("CARGO_BIN_EXE_rexxc")), &dir, false)
        .args(["p.rex", "b.rxo", "-s"])
        .output()
        .expect("rexxc starts");
    assert_eq!(written.status.code(), Some(0));
    let bytes = std::fs::read(dir.join("b.rxo")).expect("the image");
    let rexx = Path::new(env!("CARGO_BIN_EXE_rexx"));
    let mut longer = bytes.clone();
    longer.extend_from_slice(b"xx");
    let cut = &bytes[..bytes.len() - 1];
    for (image, expected) in [
        (&longer[..], "rc> 3\nout> ran\n"),
        (cut, "rc> 253\nerr> Error 3:\nerr> Error 3.903:\n"),
    ] {
        std::fs::write(dir.join("t.rxo"), image).expect("the changed image");
        let ran = command(rexx, &dir, false)
            .arg("t.rxo")
            .output()
            .expect("rexx starts");
        assert_eq!(
            render(&dir, &ran.stdout, &ran.stderr, ran.status.code(), false),
            expected
        );
    }
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
}

// spec: env.invocation.rexxc.damaged
/// An image with one byte of its source changed after `rexxc` wrote it is
/// refused with 3.903 and status 253 before any of its code runs, in the binary
/// and in the encoded form, where the unchanged image runs.
#[test]
fn a_changed_image_is_refused_before_it_runs() {
    let dir = scratch("changed-image");
    std::fs::write(dir.join("p.rex"), "say 'ran'\nexit 3\n").expect("the program");
    let rexx = Path::new(env!("CARGO_BIN_EXE_rexx"));
    for (image, flags) in [("b.rxo", &[][..]), ("e.rxo", &["-e"][..])] {
        let written = command(Path::new(env!("CARGO_BIN_EXE_rexxc")), &dir, false)
            .args(["p.rex", image, "-s"])
            .args(flags)
            .output()
            .expect("rexxc starts");
        assert_eq!(written.status.code(), Some(0), "{image}");
        let ran = command(rexx, &dir, false)
            .arg(image)
            .output()
            .expect("rexx starts");
        assert_eq!(
            render(&dir, &ran.stdout, &ran.stderr, ran.status.code(), false),
            "rc> 3\nout> ran\n",
            "{image} unchanged"
        );
        let bytes = std::fs::read(dir.join(image)).expect("the image");
        let changed = if flags.is_empty() {
            // `exit 3` becomes `exit 2`.
            let at = bytes
                .windows(6)
                .rposition(|window| window == b"exit 3")
                .expect("the source is in the image");
            let mut changed = bytes.clone();
            changed[at + 5] = b'2';
            changed
        } else {
            // A base64 digit halfway through the image, changed to another
            // digit, so the text still decodes whole.
            let mut changed = bytes.clone();
            let at = (changed.len() / 2..changed.len())
                .find(|&at| changed[at].is_ascii_alphanumeric())
                .expect("a base64 digit");
            changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
            changed
        };
        std::fs::write(dir.join(image), changed).expect("the changed image");
        let ran = command(rexx, &dir, false)
            .arg(image)
            .output()
            .expect("rexx starts");
        assert_eq!(
            render(&dir, &ran.stdout, &ran.stderr, ran.status.code(), false),
            "rc> 253\nerr> Error 3:\nerr> Error 3.903:\n",
            "{image} changed"
        );
    }
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
}

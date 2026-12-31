//! Compiled programs, restored by every route the oracle restores one.
//!
//! Each side's `rexxc` compiles `tests/compiled/programs` into that side's
//! own directory, and each side's `rexx` runs the cases of
//! `tests/compiled/cases` there. The three descriptors must agree, and the
//! recorded block is the oracle's. A case's input is its words, one per
//! line. Images this crate refuses are pinned against this crate alone:
//! Deviation 153. The oracle crashes on some changed header bytes and runs
//! an image with bytes after its end, so no test here hands it an image that
//! was extended or changed in its header.

#[path = "support/error_text.rs"]
mod error_text;
#[path = "support/oracle_runtime.rs"]
mod oracle_runtime;
#[path = "support/system_name.rs"]
mod system_name;

use correxxt_cast::CastFrom;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CASE_DIR: &str = "tests/compiled/cases";

/// The programs whose required language level the header records.
const LEVEL_DIR: &str = "tests/compiled/levels";

const PROGRAMS: &str = "tests/compiled/programs";

/// An image the oracle's `rexxc` wrote.
const ORACLE_IMAGE: &str = "tests/compiled/oracle.rxo";

/// The oracle's address-space cap, in KiB.
const ORACLE_MEMORY_LIMIT_KIB: u64 = 1_048_576;

const ORACLE_ROOT: &str = env!("REXX_ORACLE_ROOT");

/// What every image starts with, on either side.
const IMAGE_PREFIX: &[u8] = b"#!/usr/bin/env rexx\n/**/@REXX";

/// One side: its two binaries, and whether they are the oracle's.
struct Side {
    rexx: PathBuf,
    rexxc: PathBuf,
    oracle: bool,
    dir: PathBuf,
}

impl Side {
    fn oracle() -> Side {
        let bin = Path::new(ORACLE_ROOT).join("bin");
        assert!(
            bin.join("rexx").is_file(),
            "the oracle is missing at {}",
            bin.display()
        );
        Side {
            rexx: bin.join("rexx"),
            rexxc: bin.join("rexxc"),
            oracle: true,
            dir: fixture("oracle"),
        }
    }

    /// This crate's side, in a directory of its own named `name`.
    fn ours(name: &str) -> Side {
        Side {
            rexx: PathBuf::from(env!("CARGO_BIN_EXE_rexx")),
            rexxc: PathBuf::from(env!("CARGO_BIN_EXE_rexxc")),
            oracle: false,
            dir: fixture(name),
        }
    }

    /// A command running `program` from this side's directory under
    /// `timeout`, the oracle's under its address-space cap.
    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
        command.args(["-k", "5", "20"]);
        if self.oracle {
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
            .current_dir(&self.dir)
            .env_remove("REXX_PATH")
            .stdin(Stdio::null());
        command
    }

    /// Runs one case on this side, answering its descriptors as the case
    /// file records them.
    fn run(&self, case: &datadriven::TestCase) -> String {
        let words: Vec<&str> = case.input.lines().collect();
        let program = match case.directive.as_str() {
            "compile" | "rexxc" => &self.rexxc,
            "rexx" => &self.rexx,
            other => panic!("unknown directive {other:?}"),
        };
        let mut command = self.command(program);
        command.args(&words);
        for (key, values) in &case.args {
            assert_eq!(key, "stdin", "unknown argument {key}");
            let file = std::fs::File::open(self.dir.join(&values[0])).expect("the input file");
            command.stdin(file);
        }
        let output = command.output().expect("the binary starts");
        // The message text of an error report is not specified, so a recorded
        // answer holds the code and subcode of each report on stderr and not
        // its text.
        let rendered = render(
            &self.dir,
            &output.stdout,
            &error_text::cut_error_texts(&output.stderr),
            output.status.code(),
        );
        if case.directive == "compile" {
            assert_eq!(output.status.code(), Some(0), "{words:?}: {rendered}");
            let image = std::fs::read(self.dir.join(words[1])).expect("the image");
            assert!(
                image.starts_with(IMAGE_PREFIX),
                "{words:?} on {}",
                self.rexxc.display()
            );
        }
        rendered
    }
}

/// A fresh directory below the target's temporary directory, numbered so that
/// tests running at once never share one: every oracle side is `oracle`.
fn scratch(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("compiled-{name}-{}-{number}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("an old scratch directory");
    }
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    dir
}

/// A fresh directory holding the fixture's programs.
fn fixture(side: &str) -> PathBuf {
    let dir = scratch(side);
    copy_tree(Path::new(PROGRAMS), &dir);
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("the fixture directory") {
        let entry = entry.expect("a fixture entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("its type").is_dir() {
            std::fs::create_dir_all(&target).expect("a fixture directory");
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("a fixture file");
        }
    }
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

/// The text of every fixture program, to tell a clause that a trace line
/// shows from the line that says its program has no source.
fn fixture_text() -> &'static str {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    fn collect(dir: &Path, into: &mut String) {
        for entry in std::fs::read_dir(dir).expect("the fixture directory") {
            let entry = entry.expect("a fixture entry");
            if entry.file_type().expect("its type").is_dir() {
                collect(&entry.path(), into);
            } else if let Ok(text) = std::fs::read_to_string(entry.path()) {
                into.push_str(&text);
            }
        }
    }
    TEXT.get_or_init(|| {
        let mut text = String::new();
        collect(Path::new(PROGRAMS), &mut text);
        text
    })
}

/// `line` with the text of a trace line replaced by `<no source>`, when it is
/// a clause line (a line number, `*-*` and the text) whose text is no part of
/// a fixture program and has the form of a message that names the level: a
/// name in double quotes, and a period at the end. A restored program has no
/// source, so a clause line of its own shows a line that says no source is
/// available, whose wording is not specified
/// (`r[env.invocation.rexxc.source]`); the number and the blanks after `*-*`
/// are specified and stay, and so does the text of a clause that a string
/// supplies, such as one of an `INTERPRET`, and any other text.
fn without_clause_text(line: &str) -> String {
    let trimmed = line.trim_start_matches(' ');
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let Some(rest) = trimmed[digits..].strip_prefix(" *-*") else {
        return line.to_string();
    };
    if digits == 0 {
        return line.to_string();
    }
    let text = rest.trim_start_matches(' ');
    if fixture_text().contains(text.trim_end()) || !names_in_quotes(text) {
        return line.to_string();
    }
    let keep = line.len() - text.len();
    format!("{}<no source>", &line[..keep])
}

/// Whether `text` holds a non-empty string in double quotes, its quotes
/// paired, and ends with a period.
fn names_in_quotes(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with('.')
        && text.matches('"').count().is_multiple_of(2)
        && text
            .split('"')
            .skip(1)
            .step_by(2)
            .any(|name| !name.is_empty())
}

/// A clause line that says the level has no source is masked, whatever its
/// wording; a clause line of other text keeps its text, so a garbled clause
/// is still a difference.
#[test]
fn only_a_line_that_names_its_level_is_masked() {
    assert_eq!(
        without_clause_text("     2 *-* Some words \"DIR/x.rxo\", more words."),
        "     2 *-* <no source>"
    );
    assert_eq!(
        without_clause_text("     2 *-*   Other words \"pk\"."),
        "     2 *-*   <no source>"
    );
    for kept in [
        "     2 *-* garbled clause",
        "     2 *-* say \"x\"",
        "     2 *-* Words \"\".",
        "       *-* Words \"R\".",
    ] {
        assert_eq!(without_clause_text(kept), kept);
    }
}

/// The three descriptors as the case file records them, with the side's
/// directory as `DIR`.
fn render(dir: &Path, stdout: &[u8], stderr: &[u8], status: Option<i32>) -> String {
    let dir = escaped(dir.as_os_str().as_encoded_bytes());
    let mut rendered = match status {
        Some(code) => format!("rc> {code}\n"),
        None => "rc> none\n".to_string(),
    };
    for (tag, bytes) in [("out", stdout), ("err", stderr)] {
        let text = system_name::as_recorded(&escaped(bytes).replace(&dir, "DIR"));
        for line in text.lines() {
            rendered.push_str(&format!("{tag}> {}\n", without_clause_text(line)));
        }
    }
    rendered
}

// The cases of `compiled/cases/restore` run images by each route the
// invocation page's section "Programs without source" names.
// spec: env.invocation.rexxc.run, env.invocation.rexxc.source
// spec: env.invocation.rexxc.trace, env.invocation.rexxc.options
// spec: env.invocation.rexxc.routes
#[test]
fn each_route_runs_a_restored_program_as_the_oracles_does() {
    let (theirs, ours) = (Side::oracle(), Side::ours("crate"));
    let mut cases = 0usize;
    let mut diverged = Vec::new();
    datadriven::walk(CASE_DIR, |file| {
        file.run(|case| {
            cases += 1;
            let oracle = theirs.run(case);
            let crate_side = ours.run(case);
            if crate_side != oracle {
                diverged.push(format!(
                    "{} {}:\n--- oracle\n{oracle}--- crate\n{crate_side}",
                    case.directive,
                    case.input.replace('\n', " ")
                ));
            }
            oracle
        });
    });
    std::fs::remove_dir_all(&theirs.dir).expect("the oracle directory is removed");
    std::fs::remove_dir_all(&ours.dir).expect("the crate directory is removed");
    assert!(cases > 0, "{CASE_DIR} produced no cases");
    assert!(diverged.is_empty(), "{}", diverged.join("\n"));
}

/// The report this crate's `rexx` makes for `image` in `dir`, its message
/// texts cut.
fn ours_on(side: &Side, image: &str, bytes: &[u8]) -> String {
    std::fs::write(side.dir.join(image), bytes).expect("the image");
    let output = side
        .command(&side.rexx)
        .arg(image)
        .output()
        .expect("rexx starts");
    render(
        &side.dir,
        &output.stdout,
        &error_text::cut_error_texts(&output.stderr),
        output.status.code(),
    )
}

/// The report for an image refused with `sub`, 3.903 or 3.905, with its
/// message texts cut as [`report`] cuts them.
fn refused(_image: &str, sub: u16) -> String {
    format!("rc> 253\nerr> Error 3:\nerr> Error 3.{sub}:\n")
}

// spec: env.invocation.rexxc.foreign, env.invocation.rexxc.damaged
// spec: env.invocation.deviation.41
/// Review Focus 2: an image this crate does not write, or a damaged one,
/// never panics. Undecodable base64 is 3.905 and every other damage 3.903,
/// rc 253, each measured on the oracle where the oracle survives the image.
#[test]
fn a_foreign_or_damaged_image_is_refused() {
    let side = Side::ours("damaged");
    let oracle_image = std::fs::read(ORACLE_IMAGE).expect("the oracle's image");
    assert!(oracle_image.starts_with(IMAGE_PREFIX));
    assert_eq!(
        ours_on(&side, "oracle.rxo", &oracle_image),
        refused("oracle.rxo", 903)
    );

    let compile = |output: &str, flags: &[&str]| -> Vec<u8> {
        let written = side
            .command(&side.rexxc)
            .args(["fail.rex", output, "-s"])
            .args(flags)
            .output()
            .expect("rexxc starts");
        assert_eq!(written.status.code(), Some(0), "{output}");
        std::fs::read(side.dir.join(output)).expect("the image")
    };
    let binary = compile("b.rxo", &[]);
    let encoded = compile("e.rxo", &["-e"]);
    // The `#!` line, then the 48-byte header, then the digest, the name and
    // the source.
    let header = 20 + 48;
    let body = 20 + "/**/@REXX@\n".len();

    let mut damaged: Vec<(&str, Vec<u8>, u16)> = vec![
        ("header.rxo", binary[..header - 8].to_vec(), 903),
        ("source.rxo", binary[..binary.len() - 3].to_vec(), 903),
        // Line ends between quartets: a whole line cut away.
        ("line.rxo", encoded[..body + 73].to_vec(), 903),
        // Inside a line, on a quartet boundary.
        ("boundary.rxo", encoded[..body + 8].to_vec(), 903),
        // Inside a quartet: base64 that ends inside a group does not decode
        // whole.
        ("quartet.rxo", encoded[..body + 6].to_vec(), 905),
    ];
    let mut broken = encoded.clone();
    broken[body + 5] = b'!';
    damaged.push(("broken.rxo", broken, 905));
    // Deviation 41: the encoded tag over base64 of bytes without the binary
    // tag. The oracle runs whatever it decoded in place.
    let mut untagged = b"#!/usr/bin/env rexx\n/**/@REXX@\n".to_vec();
    untagged.extend_from_slice(b"c2F5ICdkZWNvZGVkJwo=\n");
    damaged.push(("untagged.rxo", untagged, 903));
    for (image, bytes, sub) in damaged {
        assert_eq!(
            ours_on(&side, image, &bytes),
            refused(image, sub),
            "{image}"
        );
    }
    std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
}

/// What `rexx` writes for the file `name` that holds `bytes`, run in `side`'s
/// directory with the argument `x`, its message texts cut.
fn report(side: &Side, name: &str, bytes: &[u8]) -> String {
    std::fs::write(side.dir.join(name), bytes).expect("the file");
    let output = side
        .command(&side.rexx)
        .args([name, "x"])
        .output()
        .expect("rexx starts");
    // Only the code of an error is compared, not its text
    // (`r[conv.error.text]`).
    render(
        &side.dir,
        &output.stdout,
        &error_text::cut_error_texts(&output.stderr),
        output.status.code(),
    )
}

/// The image `side`'s `rexxc` writes for `hello.rex`, with the flags.
fn hello(side: &Side, flags: &[&str]) -> Vec<u8> {
    let written = side
        .command(&side.rexxc)
        .args(["hello.rex", "hello.out", "-s"])
        .args(flags)
        .output()
        .expect("rexxc starts");
    assert_eq!(written.status.code(), Some(0), "{flags:?}");
    let bytes = std::fs::read(side.dir.join("hello.out")).expect("the image");
    std::fs::remove_file(side.dir.join("hello.out")).expect("the image is removed");
    bytes
}

/// The value of a base64 digit.
fn digit(byte: u8) -> u32 {
    u32::from(match byte {
        b'A'..=b'Z' => byte - b'A',
        b'a'..=b'z' => byte - b'a' + 26,
        b'0'..=b'9' => byte - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        other => panic!("{other} is no base64 digit"),
    })
}

/// The bytes of whole base64 quartets.
fn decode(text: &[u8]) -> Vec<u8> {
    text.chunks(4)
        .flat_map(|quartet| {
            let value = quartet
                .iter()
                .fold(0u32, |all, &byte| all << 6 | digit(byte));
            let [_, high, middle, low] = value.to_be_bytes();
            [high, middle, low]
        })
        .collect()
}

/// The base64 text of `bytes`, in lines of 72 characters.
fn encode(bytes: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = Vec::new();
    for group in bytes.chunks(3) {
        let value = group.iter().enumerate().fold(0u32, |all, (at, &byte)| {
            all | u32::from(byte) << (16 - 8 * at)
        });
        for at in 0..4 {
            text.push(if at <= group.len() {
                DIGITS[usize::cast_from(value >> (18 - 6 * at) & 63)]
            } else {
                b'='
            });
        }
    }
    let mut lines = Vec::new();
    for line in text.chunks(72) {
        lines.extend_from_slice(line);
        lines.push(b'\n');
    }
    lines
}

/// An image that both interpreters write the same way at its opening, and
/// its encoded form as lines of base64 text.
// spec: env.invocation.rexxc.image
#[test]
fn both_interpreters_write_an_image_with_the_same_opening() {
    for side in [Side::oracle(), Side::ours("opening")] {
        let binary = hello(&side, &[]);
        let opening = b"#!/usr/bin/env rexx\n/**/@REXX\0\0";
        assert!(binary.starts_with(opening), "{}", side.rexx.display());
        assert!(binary[31..].contains(&0), "{}", side.rexx.display());
        let encoded = hello(&side, &["-e"]);
        let tag = b"#!/usr/bin/env rexx\n/**/@REXX@\n";
        assert!(encoded.starts_with(tag), "{}", side.rexx.display());
        let text = &encoded[tag.len()..];
        assert_eq!(text.last(), Some(&b'\n'));
        let lines: Vec<&[u8]> = text[..text.len() - 1]
            .split(|&byte| byte == b'\n')
            .collect();
        let (last, whole) = lines.split_last().expect("lines");
        assert!(whole.iter().all(|line| line.len() == 72));
        assert!(!last.is_empty() && last.len() <= 72);
        let decoded = decode(&lines[0][..16]);
        assert!(
            decoded.starts_with(b"/**/@REXX\0\0"),
            "{}: {decoded:?}",
            side.rexx.display()
        );
        std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
    }
}

// spec: env.invocation.rexxc.required-level
#[test]
fn the_header_records_the_required_language_level() {
    check_required_language_level(Side::ours("required-level"));
}

#[test]
fn the_oracle_header_records_the_required_language_level() {
    check_required_language_level(Side::oracle());
}

fn check_required_language_level(side: Side) {
    datadriven::walk(LEVEL_DIR, |file| {
        file.run(|case| {
            assert_eq!(
                case.directive, "level",
                "unknown directive {:?}",
                case.directive
            );
            std::fs::write(side.dir.join("level.rex"), &case.input).expect("the source");
            let result = side
                .command(&side.rexxc)
                .args(["level.rex", "level.rxo", "-s"])
                .output()
                .expect("rexxc starts");
            assert!(result.status.success(), "{:?}: {result:?}", case.input);
            let image = std::fs::read(side.dir.join("level.rxo")).expect("the image");
            // The level the program needs, 24 bytes from the header's tag.
            format!(
                "{}\n",
                u32::from_le_bytes(image[44..48].try_into().unwrap())
            )
        });
    });
    std::fs::write(side.dir.join("level.rex"), "do; nop; finally; nop; end").expect("the source");
    let result = side
        .command(&side.rexxc)
        .args(["level.rex", "level.rxo", "-s", "-e"])
        .output()
        .expect("rexxc starts");
    assert!(result.status.success(), "{result:?}");
    let image = std::fs::read(side.dir.join("level.rxo")).expect("the image");
    let encoded = image
        .strip_prefix(b"#!/usr/bin/env rexx\n/**/@REXX@\n")
        .expect("the encoded image's opening");
    assert_eq!(
        u32::from_le_bytes(decode(&encoded[..72])[24..28].try_into().unwrap()),
        60700
    );
    std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
}

/// An image runs by its bytes alone: without its first line, with another
/// first line that starts `#!`, under any name; and the search adds no `.rxo`.
// spec: env.invocation.rexxc.run
#[test]
fn an_image_runs_by_its_opening_and_not_by_its_name() {
    for side in [Side::oracle(), Side::ours("byname")] {
        let ran = "rc> 4\nout> hello x\n";
        for flags in [&[][..], &["-e"][..]] {
            let image = hello(&side, flags);
            let rest = &image[image.iter().position(|&b| b == b'\n').expect("a line") + 1..];
            let other = [&b"#!x\n"[..], rest].concat();
            let variants = [
                ("a.rxo", image.clone()),
                ("plain", image.clone()),
                ("a.rex", image.clone()),
                ("no-line.rxo", rest.to_vec()),
                ("other-line.rxo", other),
            ];
            for (name, bytes) in variants {
                assert_eq!(report(&side, name, &bytes), ran, "{name} {flags:?}");
            }
        }
        let missing = report(&side, "solo2.rxo", &hello(&side, &[]));
        assert_eq!(missing, ran);
        // In an encoded image a carriage return and a line feed are
        // skipped between groups of four: a copy with CR LF line ends runs.
        let encoded = hello(&side, &["-e"]);
        let tag = b"#!/usr/bin/env rexx\n/**/@REXX@\n".len();
        let mut crlf = encoded[..tag].to_vec();
        for &byte in &encoded[tag..] {
            if byte == b'\n' {
                crlf.push(b'\r');
            }
            crlf.push(byte);
        }
        assert_eq!(report(&side, "crlf.rxo", &crlf), ran, "CR LF");
        // The line feed after the `@` stands alone: with a CR before it the
        // copy is source and stops at its `@`.
        let mut tagcr = encoded.clone();
        tagcr.insert(tag - 1, b'\r');
        assert_eq!(
            report(&side, "tagcr.rxo", &tagcr),
            "rc> 243\n\
             err>      2 *-* /**/@\n\
             err> Error 13 running DIR/tagcr.rxo line 2:\n\
             err> Error 13.1:\n",
            "CR before the tag's LF"
        );
        let output = side
            .command(&side.rexx)
            .arg("solo2")
            .output()
            .expect("rexx starts");
        assert_eq!(output.status.code(), Some(253));
        std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
    }
}

/// A file that begins like an image, with a changed letter of `REXX` or a
/// changed byte of the tag, is source and stops at its `@`.
// spec: env.invocation.rexxc.run
#[test]
fn an_opening_with_a_changed_byte_is_source() {
    let stop = "rc> 243\n\
                err>      2 *-* /**/@\n\
                err> Error 13 running DIR/t.rxo line 2:\n\
                err> Error 13.1:\n";
    // Four text files that begin like an image and hold none: both engines.
    let texts: [&[u8]; 4] = [
        b"#!/usr/bin/env rexx\n/**/@REXY say 1\n", // a letter of REXX
        b"#!/usr/bin/env rexx\n/**/@rexx say 1\n", // the letters in lower case
        b"#!/usr/bin/env rexx\n/**/@REXXa say 1\n", // the byte after REXX
        b"#!/usr/bin/env rexx\n/**/@REXX@x say 1\n", // the byte after the @
    ];
    for side in [Side::oracle(), Side::ours("changed")] {
        for text in texts {
            assert_eq!(report(&side, "t.rxo", text), stop, "{}", escaped(text));
        }
        std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
    }
    // Deviation 153: a changed byte inside an image is tried on this crate
    // alone, never on the oracle.
    let side = Side::ours("changed-image");
    for (flags, offsets) in [(&[][..], 25..=29), (&["-e"][..], 25..=30)] {
        let image = hello(&side, flags);
        for offset in offsets {
            let mut bytes = image.clone();
            bytes[offset] ^= 1;
            assert_eq!(report(&side, "t.rxo", &bytes), stop, "{offset} {flags:?}");
        }
    }
    std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
}

/// An image of either interpreter is refused by the other with 3.903, and a
/// line of an encoded image that is not base64 is refused with 3.905; the
/// images these two refusals run are unchanged ones or carry a changed byte
/// in the base64 text of an encoded one, not in a header.
// spec: env.invocation.rexxc.foreign, env.invocation.rexxc.damaged
#[test]
fn both_interpreters_refuse_a_foreign_image_and_an_undecodable_line() {
    let (theirs, ours) = (Side::oracle(), Side::ours("foreign"));
    let (their_image, our_image) = (hello(&theirs, &[]), hello(&ours, &[]));
    assert_eq!(
        report(&theirs, "x.rxo", &our_image),
        refused("x.rxo", 903),
        "the oracle on ours"
    );
    assert_eq!(
        report(&ours, "x.rxo", &their_image),
        refused("x.rxo", 903),
        "ours on the oracle's"
    );
    let body = b"#!/usr/bin/env rexx\n/**/@REXX@\n".len();
    for side in [&theirs, &ours] {
        let encoded = hello(side, &["-e"]);
        for (offset, byte) in [
            (body + 5, b'!'),
            (body + 5, b' '),
            (body + 5, b'\t'),
            (body + 5, b'\n'),
            (body + 5, b'\r'),
            (body + 73 + 9, b'!'),
        ] {
            // The oracle gets text that decodes to no image: keep these
            // bytes outside the base64 characters.
            debug_assert!(!byte.is_ascii_alphanumeric() && !b"+/=".contains(&byte));
            let mut bytes = encoded.clone();
            bytes[offset] = byte;
            assert_eq!(
                report(side, "x.rxo", &bytes),
                refused("x.rxo", 905),
                "{offset} {byte} on {}",
                side.rexx.display()
            );
        }
    }
    std::fs::remove_dir_all(&theirs.dir).expect("the oracle directory is removed");
    std::fs::remove_dir_all(&ours.dir).expect("the crate directory is removed");
}

// spec: env.invocation.rexxc.cut
/// An image that ends too early is refused with 3.903 by both interpreters:
/// the binary form cut after its opening, inside the header or the source,
/// and the encoded form cut between groups of four, at a line end or inside
/// a line.
#[test]
fn both_interpreters_refuse_an_image_that_ends_too_early() {
    for side in [Side::oracle(), Side::ours("cut")] {
        let binary = hello(&side, &[]);
        let encoded = hello(&side, &["-e"]);
        let first = binary.iter().position(|&b| b == b'\n').expect("a line") + 1;
        let body = first + "/**/@REXX@\n".len();
        let last_line = encoded[..encoded.len() - 1]
            .iter()
            .rposition(|&b| b == b'\n')
            .expect("more than one line")
            + 1;
        let mut cuts: Vec<(String, &[u8])> = [first + 10, first + 11, first + 40]
            .into_iter()
            .chain([binary.len() / 2, binary.len() - 1])
            .map(|length| (format!("cut{length}.rxo"), &binary[..length]))
            .collect();
        for length in [body + 16, body + 73, body + 73 + 8, last_line] {
            cuts.push((format!("ecut{length}.rxo"), &encoded[..length]));
        }
        for (name, bytes) in cuts {
            assert_eq!(
                report(&side, &name, bytes),
                refused(&name, 903),
                "{name} on {}",
                side.rexx.display()
            );
        }
        std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
    }
}

// spec: env.invocation.deviation.153, env.invocation.rexxc.damaged
/// Deviation 153: an image is checked as a whole. These run on this crate
/// alone: the oracle runs an image with bytes after its end and ignores
/// those bytes, and it ignores some changed header bytes and crashes on
/// others, so it is never handed one.
#[test]
fn an_image_that_is_extended_or_changed_in_its_header_is_refused() {
    let side = Side::ours("whole");
    let binary = hello(&side, &[]);
    let refusal = |name: &str, bytes: &[u8]| report(&side, name, bytes);
    assert_eq!(refusal("ok.rxo", &binary), "rc> 4\nout> hello x\n");
    // Bytes after the end, in the binary form and in the encoded one.
    let mut extended = binary.clone();
    extended.extend_from_slice(b"JUNK");
    assert_eq!(refusal("tail.rxo", &extended), refused("tail.rxo", 903));
    let first = binary.iter().position(|&b| b == b'\n').expect("a line") + 1;
    let mut encoded = binary[..first].to_vec();
    encoded.extend_from_slice(b"/**/@REXX@\n");
    // The binary image without its first line, extended, as base64 text.
    let mut inner = binary[first..].to_vec();
    inner.extend_from_slice(b"JUNK");
    encoded.extend_from_slice(&encode(&inner[..]));
    assert_eq!(refusal("etail.rxo", &encoded), refused("etail.rxo", 903));
    // The text of an unextended copy, built the same way, runs.
    let mut whole = binary[..first].to_vec();
    whole.extend_from_slice(b"/**/@REXX@\n");
    whole.extend_from_slice(&encode(&binary[first..]));
    assert_eq!(refusal("ewhole.rxo", &whole), "rc> 4\nout> hello x\n");
    // A changed byte of the second byte of 0 of the opening and of each
    // byte of the header after it.
    for offset in first + 10..first + 10 + 42 {
        let mut bytes = binary.clone();
        bytes[offset] ^= 1;
        assert_eq!(
            refusal("hdr.rxo", &bytes),
            refused("hdr.rxo", 903),
            "{offset}"
        );
    }
    // Base64 text that does not decode whole: 3.905. The first has
    // characters after the `=` that closes the text.
    let head = &whole[..first + 11];
    let mut padded = binary[first..].to_vec();
    while padded.len() % 3 != 2 {
        padded.push(b'J');
    }
    let after = [head, &encode(&padded), b"AAAA\n"].concat();
    let partial = [&whole[..], b"QQ\n"].concat();
    let mut inside = whole.clone();
    inside[first + 11 + 5] = b'=';
    for (name, bytes) in [
        ("afterpad.rxo", after),
        ("partial.rxo", partial),
        ("eqmid.rxo", inside),
    ] {
        assert_eq!(refusal(name, &bytes), refused(name, 905), "{name}");
    }
    std::fs::remove_dir_all(&side.dir).expect("the directory is removed");
}

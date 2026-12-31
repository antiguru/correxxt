//! The `rexx` command line against the oracle's: each case of
//! `tests/rexx_command/cases` runs both binaries with the same words from a
//! directory of the same programs, and the three descriptors must agree. The
//! recorded block is the oracle's, normalised; the `-v` banner is
//! correxxt's own (Deviation 96), so the oracle's is mapped to it first. The
//! lines of the usage text are recorded as `<usage>`, its wording being
//! unspecified.
//!
//! A case's input is its words, one per line: `\xHH` is a byte, and a line
//! `<empty>` is the empty word. `rexx_path=DIR` sets `REXX_PATH` to the
//! fixture's `DIR`, `path=DIR` puts it in front of `PATH`, `ldpath=DIR` puts it
//! in front of `LD_LIBRARY_PATH`, and `cwd=DIR` runs from it. `DIR` is a name [`directory`] spells. `env=NAME.VALUE`, which may
//! list several words, sets each environment variable `NAME` to `VALUE` for
//! both binaries and leaves the rest of the environment as it is, `RXTRACE`
//! apart, which every run starts without; a case file word holds only
//! letters, digits, `-`, `_` and `.`, so a `_` in `VALUE` stands for a blank,
//! and `env=NAME.` sets the empty value.

#[path = "support/banner.rs"]
mod banner;
#[path = "support/bounded.rs"]
mod bounded;
#[path = "support/error_text.rs"]
mod error_text;
#[path = "support/oracle_runtime.rs"]
mod oracle_runtime;
#[path = "support/system_name.rs"]
mod system_name;

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const CASE_DIR: &str = "tests/rexx_command";

/// The oracle's address-space cap, in KiB.
const ORACLE_MEMORY_LIMIT_KIB: u64 = 1_048_576;

const ORACLE_ROOT: &str = env!("REXX_ORACLE_ROOT");

/// The programs every case runs among.
fn lay_fixture(dir: &Path) {
    let file = |name: &[u8], text: &str| {
        let path = dir.join(PathBuf::from(OsString::from_vec(name.to_vec())));
        std::fs::write(path, text).expect("a fixture file");
    };
    for sub in ["sub", "rp", "pp", "dironly.rex", "rp/sub2"] {
        std::fs::create_dir_all(dir.join(sub)).expect("a fixture directory");
    }
    file(b"t.rex", "say 'hi from t'\n");
    // A native library under three directories, for the lookup of a library by name: the
    // current directory (`libcwd`), the loader path (`libldp`) and the program's own
    // directory (`libbeside`).
    let math = Path::new(ORACLE_ROOT).join("lib/librxmath.so");
    for (sub, name) in [
        ("libcwd", "libzqcwdlib1.so"),
        ("libldp", "libzqldplib1.so"),
        ("libbeside", "libzqbesidelib1.so"),
    ] {
        std::fs::create_dir_all(dir.join(sub)).expect("a fixture directory");
        std::fs::copy(&math, dir.join(sub).join(name)).expect("a library file");
    }
    file(
        b"loadlib.rex",
        "say .package~new('n', 'return 1')~loadLibrary(arg(1))\n",
    );
    file(
        b"libbeside/loadlib.rex",
        "say .package~new('n', 'return 1')~loadLibrary(arg(1))\n",
    );
    // The search rules: endings, case, places and the caller's directory.
    file(b"ord.rex", "say 'ord rex'\n");
    file(b"ord.REX", "say 'ord REX'\n");
    file(b"ordc.cls", "say 'cls was tried'\n");
    file(b"ordx.rex", "say 'ordx rex in the current directory'\n");
    file(b"rp/ordx.REX", "say 'ordx REX in REXX_PATH'\n");
    file(b"rp/ordy.rex", "say 'ordy in REXX_PATH'\n");
    file(b"pp/ordy.rex", "say 'ordy in PATH'\n");
    file(b"rp/sub2/inrp.rex", "say 'inrp'\n");
    file(b"ordn.rex", "say 'ordn rex'\n");
    file(b"ordn", "say 'ordn none'\n");
    file(b"ordm", "say 'ordm none in the current directory'\n");
    file(b"rp/ordm.rex", "say 'ordm rex in REXX_PATH'\n");
    file(b"lowonly.rex", "say 'lowonly'\n");
    file(b"sub/callsib.rex", "say sibonly()\n");
    file(b"sub/sibonly.rex", "return 'sibling in sub'\n");
    file(b"sub/t.rex", "say 'hi from sub/t'\n");
    file(b"rp/viarp.rex", "say 'hi from rp'\nparse source s; say s\n");
    file(b"pp/viapp.rex", "say 'hi from pp'\nparse source s; say s\n");
    file(b"UP.REX", "say 'upper UP.REX'\n");
    file(b"A3UPONLY.REX", "say 'upper A3UPONLY.REX'\n");
    file(b"noext", "say 'noext file'\nparse source s; say s\n");
    // The RXTRACE variable: the main program, a program called by name, and a
    // method each answer the setting they started with.
    file(
        b"rxtrace.rex",
        ".traceoutput~destination(.quiet~new)\nsay 'main' trace()\nsay 'external' rxtrace2()\nsay 'method' .t~new~m\nexit\n::class quiet\n::method lineout\n  return 0\n::class t\n::method m\n  return trace()\n",
    );
    file(b"rxtrace2.rex", "return trace()\n");
    // A program called by name under the variable is announced with `>I>` and `<I<`.
    file(b"rxtraceannounce.rex", "call rxtraceannounce2\n");
    file(b"rxtraceannounce2.rex", "say 'sub'\n");
    // A `::ROUTINE` is called by name, as a function, and as a routine object: each
    // starts with the setting the variable gives it.
    file(
        b"rxtraceroutine.rex",
        ".traceoutput~destination(.quiet~new)\nsay 'main' trace()\nsay 'function' rt()\ncall rt2\nsay 'object' .routine~new('o', 'return trace()')~call\nexit\n::class quiet\n::method lineout\n  return 0\n::routine rt\n  return trace()\n::routine rt2\n  say 'call' trace()\n",
    );
    // The `NAME` and `ARGUMENTS` of each `>I>` line's `STACKFRAME`: a program
    // called by its path under its own `::OPTIONS TRACE`, and under the
    // variable a `::ROUTINE` and a program called by name too.
    file(
        b"rxtracename.rex",
        "d = .collect~new\n.traceOutput~destination(d)\nparse source . . me\ncall (filespec('l', me)'rxtracename2.rex') 'patharg'\ncall namert 'routinearg'\ncall rxtracename3 'namearg'\n.traceOutput~destination(.stderr)\ndo line over d~seen\n  say line\nend\nexit\n::class collect\n::method init\n  expose seen\n  seen = .array~new\n::method seen\n  expose seen\n  return seen\n::method lineout\n  expose seen\n  use arg t\n  if t['TRACELINE']~pos('>I>') > 0 then do\n    f = t['STACKFRAME']\n    seen~append(f['NAME'] '['f['ARGUMENTS']~toString(, ',')']')\n  end\n  return 0\n::routine namert\n  nop\n",
    );
    file(b"rxtracename2.rex", "nop\n::options trace r\n");
    file(b"rxtracename3.rex", "nop\n");
    file(b"src.rex", "parse source s; say s\n");
    file(
        b"showargs.rex",
        "say 'arg()='arg() 'arg(1)=['arg(1)']'\n\
         s = .syscargs\n\
         say 'items='s~items 'size='s~size 'last='s~last\n\
         do i = 1 to s~size\n\
         \x20 if s~hasIndex(i) then say i'=['s[i]']'\n\
         \x20 else say i' empty'\n\
         end\n\
         say '['s~toString(, ', ')']'\n",
    );
    file(
        b"opts.rex",
        "say 'digits='digits() 'form='form()\nsay 'trace='trace()\n",
    );
    file(
        b"ownopts.rex",
        "say 'digits='digits()\n::options digits 5\n",
    );
    file(
        b"req.rex",
        "say 'main digits='digits()\ncall libr\n::requires 'lib.rex'\n",
    );
    file(
        b"lib.rex",
        "::routine libr public\nsay 'lib digits='digits()\n",
    );
    file(b"calllib.rex", "call libr\n");
    file(
        b"plib.rex",
        "say 'prolog ran'\n::routine pr public\nsay 'pr'\n",
    );
    // A stored `ADDRESS ... WITH` configuration is the caller's: an external
    // routine's command goes where its own environment sends it.
    file(
        b"extcfg.rex",
        "address system with output stream (g())\ncall extcfgcallee\n'echo from main'\n\
         say 'lines' lines('extcfg.tmp')\ncall stream 'extcfg.tmp', 'c', 'close'\nexit\n\
         g: say 'g ran'; return 'extcfg.tmp'\n",
    );
    file(
        b"extcfgcallee.rex",
        "'echo from callee'\nsay 'callee rc' rc\n",
    );
    file(b"err42.rex", "say 1/0\n");
    file(b"err35.rex", "say 'x' +\n");
    for (name, body) in [
        ("abc", "return 'abc'"),
        ("neg3", "return -3"),
        ("e300", "exit 300"),
        ("f15", "return 1.5"),
        ("big", "return 2147483648"),
        ("nbig", "return -2147483649"),
        ("null", "return ''"),
        ("none", "nop"),
        ("bare", "exit"),
        ("r255", "return 255"),
        ("r256", "return 256"),
        ("sp", "return ' 4 '"),
        ("e1", "return 1e1"),
        ("obj", "return .array~new"),
        ("33000", "exit 33000"),
        ("70000", "exit 70000"),
        ("near", "return 1.00000000001"),
    ] {
        file(format!("ret_{name}.rex").as_bytes(), &format!("{body}\n"));
    }
    let failing = "parse source s; say s\nsay 1/0\n";
    file(b"my prog.rex", failing);
    file(b"p\xff.rex", failing);
    file(b"q\xff", failing);
    file(
        b"local.rex",
        "say .local~items\nsay .local~allIndexes~sort~makeString('L', ', ')\n",
    );
    for sub in [&b"d\xc3\xa9"[..], b"d\xff", "d\u{20ac}".as_bytes()] {
        let dir_name = PathBuf::from(OsString::from_vec(sub.to_vec()));
        std::fs::create_dir_all(dir.join(&dir_name)).expect("a fixture directory");
        let inside = |name: &str| [sub, b"/", name.as_bytes()].concat();
        file(
            &inside("req.rex"),
            "say 'main'\ncall rqr\n::requires \"rq.rex\"\n",
        );
        file(
            &inside("rq.rex"),
            "::routine rqr public\nparse source s; say s\n",
        );
        file(&inside("ext.rex"), "say 'main'\ncall other\n");
        file(&inside("other.rex"), "parse source s; say s\n");
    }
    for sub in [&b"rp\xc3\xa9"[..], b"rp\xff"] {
        let dir_name = PathBuf::from(OsString::from_vec(sub.to_vec()));
        std::fs::create_dir_all(dir.join(&dir_name)).expect("a fixture directory");
        file(
            &[sub, b"/farcall.rex"].concat(),
            "say 'far'\nparse source s; say s\nsay 1/0\n",
        );
    }
    file(b"farmain.rex", "call farcall\n");
    file(b"sub/ps.rex", "parse source s; say s\nsay 1/0\n");
    std::os::unix::fs::symlink("sub/ps.rex", dir.join("link.rex")).expect("a link");
    std::os::unix::fs::symlink("sub", dir.join("lsub")).expect("a directory link");
    file(b"bytes.rex", "say c2x(arg(1))\nsay c2x(.syscargs[1])\n");
    file(b"locked.rex", "say 'read'\n");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(
        dir.join("locked.rex"),
        std::fs::Permissions::from_mode(0o000),
    )
    .expect("the unreadable program");
}

/// The fixture directory an argument names: one of the non-ASCII names
/// `datadriven` cannot carry in an argument, or the name itself.
fn directory(name: &str) -> PathBuf {
    let bytes: &[u8] = match name {
        "d_euro" => "d\u{20ac}".as_bytes(),
        "rp_e_acute" => b"rp\xc3\xa9",
        "rp_ff" => b"rp\xff",
        other => other.as_bytes(),
    };
    PathBuf::from(OsString::from_vec(bytes.to_vec()))
}

/// A case's words.
fn words(input: &str) -> Vec<OsString> {
    input
        .lines()
        .map(|line| {
            if line == "<empty>" {
                return OsString::new();
            }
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
            OsString::from_vec(bytes)
        })
        .collect()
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
    let stderr = usage_masked(stderr, status);
    for (tag, bytes) in [("out", stdout), ("err", &stderr[..])] {
        // The message text of an error report is not specified, so a recorded
        // answer holds the code and subcode of each report on stderr and not
        // its text.
        let bytes = if tag == "err" {
            error_text::cut_error_texts(bytes)
        } else {
            bytes.to_vec()
        };
        let text = system_name::as_recorded(&escaped(&bytes).replace(&dir, "DIR"));
        for line in banner::recorded(text.lines(), oracle) {
            rendered.push_str(&format!("{tag}> {line}\n"));
        }
    }
    rendered
}

/// `stderr` with the lines of a usage text masked: its layout, a blank line
/// and three lines with the status 255, is specified and its wording is not
/// (`r[env.invocation.forms]`). Any other output is returned as it is.
fn usage_masked(stderr: &[u8], status: Option<i32>) -> Vec<u8> {
    let lines: Vec<&[u8]> = stderr.split_inclusive(|&b| b == b'\n').collect();
    let usage = status == Some(255)
        && lines.len() == 4
        && lines[0] == b"\n"
        && lines[1..]
            .iter()
            .all(|line| line.len() > 1 && line.ends_with(b"\n"));
    if !usage {
        return stderr.to_vec();
    }
    b"\n<usage>\n<usage>\n<usage>\n".to_vec()
}

/// Runs `program` with `args` from `dir` under `timeout`.
fn run(
    program: &Path,
    args: &[OsString],
    dir: &Path,
    case: &datadriven::TestCase,
    oracle: bool,
) -> String {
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
        .args(args)
        .current_dir(dir)
        .env_remove("REXX_PATH")
        .env_remove("RXTRACE")
        .stdin(Stdio::null());
    for (key, values) in &case.args {
        if key == "env" {
            for word in values {
                let (name, value) = word.split_once('.').expect("env=NAME.VALUE");
                command.env(name, value.replace('_', " "));
            }
            continue;
        }
        let entry = dir.join(directory(values.first().expect("a directory")));
        match key.as_str() {
            "cwd" => command.current_dir(entry),
            "rexx_path" => command.env("REXX_PATH", entry),
            "ldpath" => {
                let mut path = entry.into_os_string();
                if oracle {
                    path.push(":");
                    path.push(Path::new(ORACLE_ROOT).join("lib"));
                }
                command.env("LD_LIBRARY_PATH", path)
            }
            "path" => {
                let mut path = entry.into_os_string();
                path.push(":");
                path.push(std::env::var_os("PATH").unwrap_or_default());
                command.env("PATH", path)
            }
            other => panic!("unknown argument {other}"),
        };
    }
    let output = command.output().expect("the binary starts");
    render(
        dir,
        &output.stdout,
        &output.stderr,
        output.status.code(),
        oracle,
    )
}

/// A fresh fixture directory for one side.
fn fixture(side: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rexx-command-{side}-{}", std::process::id()));
    if dir.exists() {
        remove(&dir);
    }
    std::fs::create_dir_all(&dir).expect("the fixture directory");
    lay_fixture(&dir);
    dir
}

/// Removes a fixture, the unreadable program's mode first.
fn remove(dir: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let _ = std::fs::set_permissions(
        dir.join("locked.rex"),
        std::fs::Permissions::from_mode(0o644),
    );
    std::fs::remove_dir_all(dir).expect("the fixture is removed");
}

// The cases cover the rules of the invocation page, each by the group of
// cases whose heading comment in `rexx_command/cases` names its rule.
// spec: env.invocation.forms, env.invocation.words, env.invocation.version
// spec: env.invocation.expression, env.invocation.optstring
// spec: env.invocation.program, env.invocation.notfound
// spec: env.invocation.arguments, env.invocation.syscargs
// spec: env.invocation.status
// spec: env.invocation.deviation.96
// spec: env.search.program, env.search.names, env.search.extension
// spec: env.search.case, env.search.places, env.search.caller
// spec: env.debugging.rxtrace
#[test]
fn the_command_line_answers_as_the_oracles_does() {
    let oracle = Path::new(ORACLE_ROOT).join("bin/rexx");
    assert!(
        oracle.is_file(),
        "the oracle is missing at {}",
        oracle.display()
    );
    let ours = Path::new(env!("CARGO_BIN_EXE_rexx"));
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
            let args = words(&case.input);
            let theirs = run(&oracle, &args, &theirs_dir, case, true);
            let crate_side = run(ours, &args, &ours_dir, case, false);
            if crate_side != theirs {
                diverged.push(format!(
                    "{}:\n--- oracle\n{theirs}--- crate\n{crate_side}",
                    case.input.replace('\n', " ")
                ));
            }
            theirs
        });
    });
    remove(&theirs_dir);
    remove(&ours_dir);
    assert!(cases > 0, "{CASE_DIR} produced no cases");
    assert!(diverged.is_empty(), "{}", diverged.join("\n"));
}

// Deviation 141: the oracle drops one leading blank of the argument string
// of a `-e` program, so the harness above cannot hold the case; this one
// runs correxxt alone and compares `-e` with a program file.
// spec: env.invocation.deviation.141
#[test]
fn a_dash_e_program_gets_its_argument_as_a_file_does() {
    let ours = Path::new(env!("CARGO_BIN_EXE_rexx"));
    let dir = fixture("dash-e");
    let text = "say '[' || arg(1) || ']' arg()";
    std::fs::write(dir.join("echo.rex"), format!("{text}\n")).expect("the program");
    let stdout = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-k", "5", "20"])
            .arg(ours)
            .args(args)
            .current_dir(&dir)
            .env_remove("REXX_PATH")
            .stdin(Stdio::null())
            .output()
            .expect("the binary starts");
        let output = bounded::ended_on_its_own(output, &format!("{args:?}"));
        String::from_utf8(output.stdout).expect("text")
    };
    for words in [
        &[" ", "x"][..],
        &["", "x"],
        &["  ", "x"],
        &["a", "", "b"],
        &[],
    ] {
        let mut file = vec!["echo.rex"];
        file.extend_from_slice(words);
        let mut string = vec!["-e", text];
        string.extend_from_slice(words);
        assert_eq!(stdout(&string), stdout(&file), "words {words:?}");
    }
    assert_eq!(stdout(&["-e", text, " ", "x"]), "[  x] 1\n");
    remove(&dir);
}

// Deviation 295: the oracle gives the usage text for a help word, so the
// harness above cannot hold the case; this one runs correxxt alone.
// spec: env.invocation.help, env.invocation.deviation.295
#[test]
fn a_help_word_without_a_program_writes_the_help_text() {
    let ours = Path::new(env!("CARGO_BIN_EXE_rexx"));
    let dir = fixture("help");
    let ended = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-k", "5", "20"])
            .arg(ours)
            .args(args)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .expect("the binary starts");
        let output = bounded::ended_on_its_own(output, &format!("{args:?}"));
        (
            output.status.code(),
            String::from_utf8(output.stdout).expect("text"),
            String::from_utf8(output.stderr).expect("text"),
        )
    };
    let (status, help, errors) = ended(&["-h"]);
    assert_eq!((status, errors.as_str()), (Some(0), ""));
    for named in [
        "-e",
        "-o",
        "-od",
        "-u",
        "-v",
        "--help",
        "REXX_PATH",
        "REXX_UNBUFFERED",
        "REXX_HEAP_LIMIT",
        "RXTRACE",
        "REXX_API_DIR",
    ] {
        assert!(help.contains(named), "the help names {named}:\n{help}");
    }
    for words in [&["-H"][..], &["--help"], &["-x", "-u", "-help"]] {
        assert_eq!(
            ended(words),
            (Some(0), help.clone(), String::new()),
            "{words:?}"
        );
    }
    // `-v` and a missing word say otherwise.
    let (status, banner, _) = ended(&["-h", "-v"]);
    assert_eq!(status, Some(0));
    assert!(banner.starts_with("correxxt "), "{banner}");
    for words in [&["-h", "-e"][..], &["--help", "-o"], &["--HELP"]] {
        let (status, out, usage) = ended(words);
        assert_eq!((status, out.as_str()), (Some(255), ""), "{words:?}");
        assert!(usage.contains("-u"), "the usage names -u: {usage}");
    }
    remove(&dir);
}

// spec: instr.say.deviation.40, env.invocation.unbuffered
/// Standard output and error sharing one pipe: buffered, the error line lands first and standard
/// output at the end; with `-u` or `REXX_UNBUFFERED` set to anything but the empty string, each
/// write lands as it is made, partial lines too, as ooRexx writes them. The order unbuffered was
/// measured on the oracle with the same program.
#[test]
fn unbuffered_output_lands_in_the_order_it_is_written() {
    let ours = Path::new(env!("CARGO_BIN_EXE_rexx"));
    let dir = fixture("unbuffered");
    std::fs::write(
        dir.join("u.rex"),
        "call charout , 'a'\ncall charout 'STDERR', 'b'\nsay 'c'\ncall lineout 'STDERR', 'd'\n",
    )
    .expect("the program");
    let merged = |args: &[&str], env: Option<&str>| {
        let mut command = Command::new("bash");
        command
            .arg("-c")
            .arg("exec \"$0\" \"$@\" 2>&1")
            .arg(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-k", "5", "20"])
            .arg(ours)
            .args(args)
            .current_dir(&dir)
            .env_remove("REXX_PATH")
            .env_remove(correxxt::UNBUFFERED_ENV)
            .stdin(Stdio::null());
        if let Some(value) = env {
            command.env(correxxt::UNBUFFERED_ENV, value);
        }
        let output = command.output().expect("the binary starts");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("text")
    };
    assert_eq!(merged(&["u.rex"], None), "bd\nac\n");
    assert_eq!(merged(&["u.rex"], Some("")), "bd\nac\n");
    assert_eq!(merged(&["-u", "u.rex"], None), "abc\nd\n");
    assert_eq!(merged(&["u.rex"], Some("1")), "abc\nd\n");
    remove(&dir);
}

// spec: bif.charout.deviation.40, bif.lineout.deviation.40, class.stream.deviation.40
/// CHAROUT, LINEOUT and the methods of `.OUTPUT` and `.STDOUT` write to the buffered standard
/// output that SAY writes to, with standard output and error sharing one pipe: buffered, the error
/// line lands first and standard output at the end; with `-u`, each write lands as it is made. A
/// stream that the program makes with `.stream~new('STDOUT')` writes at once either way.
#[test]
fn stream_writes_to_the_standard_output_are_buffered_as_say_is() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "rexx-command-stream-buffered-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("the fixture directory");
    std::fs::write(
        dir.join("b.rex"),
        "call charout , 'a'\ncall lineout , 'b'\n.output~charout('c')\n.stdout~lineout('d')\n\
         call lineout 'STDERR', 'e'\n.stream~new('STDOUT')~lineout('f')\n",
    )
    .expect("the program");
    let merged = |args: &[&str]| {
        let output = Command::new("sh")
            .arg("-c")
            .arg("exec \"$0\" \"$@\" 2>&1")
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .args(args)
            .current_dir(&dir)
            .env_remove("REXX_PATH")
            .env_remove(correxxt::UNBUFFERED_ENV)
            .stdin(Stdio::null())
            .output()
            .expect("the binary starts");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("text")
    };
    assert_eq!(merged(&["b.rex"]), "e\nab\ncd\nf\n");
    assert_eq!(merged(&["-u", "b.rex"]), "ab\ncd\ne\nf\n");
    std::fs::remove_dir_all(&dir).expect("the fixture is removed");
}

// spec: instr.say.deviation.40, env.invocation.unbuffered
/// A native routine's `printf` under `rexx`, with standard output a pipe: unbuffered, it lands
/// between the lines the program writes before and after the call, as the oracle writes it
/// with the same library, and before a standard error line written after it on the same pipe;
/// buffered, a line the routine wrote before the program's lands first.
#[test]
fn a_native_routines_c_output_keeps_its_place_under_rexx() {
    let ours = Path::new(env!("CARGO_BIN_EXE_rexx"));
    let dir = fixture("c-output");
    let api = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../include");
    let built = Command::new("c++")
        .args(["-shared", "-fPIC", "-Wall", "-Werror"])
        .arg(format!("-I{}", api.display()))
        .arg(format!("-I{}", api.join("platform/unix").display()))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rexx_command_lib/cprintlib.cpp"))
        .arg("-o")
        .arg(dir.join("libcprintlib.so"))
        .output()
        .expect("c++ runs");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let requires = "::requires 'cprintlib' LIBRARY\n";
    std::fs::write(
        dir.join("between.rex"),
        format!("say 'a'\ncall cprint\nsay 'b'\n{requires}"),
    )
    .expect("the program");
    std::fs::write(
        dir.join("first.rex"),
        format!("call cprint\nsay 'b'\n{requires}"),
    )
    .expect("the program");
    std::fs::write(
        dir.join("err.rex"),
        format!("call cprint\ncall lineout 'STDERR', 'e'\n{requires}"),
    )
    .expect("the program");
    // Standard error on the same pipe, so the order of the two streams shows.
    let stdout = |args: &[&str], env: Option<&str>| {
        let mut command = Command::new("bash");
        command
            .arg("-c")
            .arg("exec \"$0\" \"$@\" 2>&1")
            .arg(env!("CARGO_BIN_EXE_bounded-run"))
            .args(["-k", "5", "20"])
            .arg(ours)
            .args(args)
            .current_dir(&dir)
            .env("LD_LIBRARY_PATH", &dir)
            .env_remove("REXX_PATH")
            .env_remove(correxxt::UNBUFFERED_ENV)
            .stdin(Stdio::null());
        if let Some(value) = env {
            command.env(correxxt::UNBUFFERED_ENV, value);
        }
        let output = command.output().expect("the binary starts");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("text")
    };
    assert_eq!(stdout(&["-u", "between.rex"], None), "a\nc\nb\n");
    assert_eq!(stdout(&["between.rex"], Some("1")), "a\nc\nb\n");
    assert_eq!(stdout(&["first.rex"], None), "c\nb\n");
    assert_eq!(stdout(&["-u", "err.rex"], None), "c\ne\n");
    remove(&dir);
}

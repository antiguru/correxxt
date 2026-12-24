//! `.STDOUT` and `.STDERR` reopened or closed by a program: each case of
//! `tests/standard_stream_reopen/cases` runs `rexx` with standard output and
//! error pipes, and all three descriptors must be what the case records.
//!
//! **Not the oracle's answer.** `SAY` writes `.OUTPUT`, which is `.STDOUT`,
//! so a write through either keeps program order, and a stream stays open
//! until the program ends (rexxref iostrms.xml), which writes it. The oracle
//! buffers a `.STDOUT` reopened without `NOBUFFER`, `SAY` included, and drops
//! the buffer at the end.

use std::path::PathBuf;
use std::process::{Command, Stdio};

const CASE_DIR: &str = "tests/standard_stream_reopen";

fn render(label: &str, program: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "standard-stream-reopen-{label}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join("p.rex");
    std::fs::write(&file, program).expect("the probe");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("rexx runs");
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    let mut rendered = match output.status.code() {
        Some(code) => format!("rc> {code}\n"),
        None => "rc> none\n".to_string(),
    };
    for (tag, bytes) in [("out", &output.stdout), ("err", &output.stderr)] {
        for line in String::from_utf8_lossy(bytes).lines() {
            rendered.push_str(&format!("{tag}> {line}\n"));
        }
    }
    rendered
}

#[test]
fn a_reopened_standard_stream_keeps_its_writes_in_order() {
    let mut cases = 0usize;
    datadriven::walk(CASE_DIR, |file| {
        file.run(|case| {
            assert_eq!(
                case.directive, "run",
                "unknown directive {:?}",
                case.directive
            );
            cases += 1;
            render(&format!("case{cases}"), &case.input)
        });
    });
    assert!(cases > 0, "{CASE_DIR} produced no cases");
}

/// `SAY` after a reopen, past what two of the oracle's buffers hold: every
/// line arrives, the last one included.
// spec: bif.stream.deviation.276
#[test]
fn say_after_a_reopen_writes_every_line() {
    let program = "say 'a'\n.stdout~open('write')\n\
                   do i = 1 to 1000; say copies('y', 9); end\nsay 'end'\n";
    let rendered = render("say", program);
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), 1003, "{rendered}");
    assert_eq!(lines[..2], ["rc> 0", "out> a"]);
    assert!(lines[2..1002].iter().all(|line| *line == "out> yyyyyyyyy"));
    assert_eq!(lines[1002], "out> end");
}

/// Runs `program` with standard output on a file that is opened for writing only, and answers what
/// the file holds then.
fn written_to_a_file(label: &str, program: &str) -> String {
    let name = format!("standard-output-{label}-{}", std::process::id());
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join("p.rex");
    std::fs::write(&file, program).expect("the probe");
    let written = dir.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&written).expect("the output"))
        .status()
        .expect("rexx runs");
    let written = std::fs::read_to_string(&written).expect("the output");
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    assert!(status.success());
    written
}

/// The line of the write position on standard output is counted in the file that standard output
/// is, and the next write still lands after everything written before
/// (`r[bif.stream.query.position]`). Not on Windows, where that file can't be read and the query
/// answers the error, as the rule says of a read that fails.
#[cfg(unix)]
#[test]
fn a_line_asked_of_standard_output_on_a_file_loses_nothing() {
    let unbuffered = "s = .stream~new('STDOUT'); x = s~open('nobuffer')\n\
         x = s~charout('one'); line = s~query('position write line'); x = s~charout('two')\n\
         say line\n";
    assert_eq!(written_to_a_file("unbuffered", unbuffered), "onetwo1\n");
    let own = "s = .stream~new('stdout'); x = s~lineOut('one')\n\
         a = s~query('position write line') s~state; x = s~lineOut('two')\n\
         a = a s~query('position write line') s~query('position read line')\n\
         x = s~charOut('abc'); a = a s~query('position write line')\n\
         x = s~lineOut('d'); x = s~flush; say a\n";
    assert_eq!(
        written_to_a_file("own", own),
        "one\ntwo\nabcd\n2 READY 3 1 3\n"
    );
    let default = "a = stream('stdout', 'c', 'query position write line'); say 'one'\n\
         a = a stream('stdout', 'c', 'query position write line'); say 'two'; say a\n";
    assert_eq!(written_to_a_file("default", default), "one\ntwo\n1 2\n");
}

/// A SEEK of a program's own stream on standard output moves the place where all output of the
/// program goes next (`r[bif.stream.seek]`).
#[test]
fn a_seek_of_standard_output_on_a_file_moves_all_output() {
    let program = "s = .stream~new('stdout'); x = s~charOut('abcdef'); at = s~seek('2 write')\n\
         call charout , 'Y'; x = s~seek('<0 write'); call charout , at\n";
    assert_eq!(written_to_a_file("seek", program), "aYcdef2");
}

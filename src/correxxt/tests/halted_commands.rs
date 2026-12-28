//! A `halt` that a program sends ends the command that the halted activity
//! waits for, and what the command started. Each command here would hold the
//! program's output for a minute, so a test that reads the output to its end
//! sees any process of it that is left.

#![cfg(unix)]

#[path = "support/bounded.rs"]
mod bounded;

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use bounded::Owned;

/// How long a program gets, which is less than its command would take.
const BOUND: Duration = Duration::from_secs(30);

/// A shell with a child of its own and a command after it: a halt that ended
/// the shell alone would leave the `sleep`, and one that ended the `sleep`
/// alone would let `late` be written.
const COMMAND: &str = "sh -c \"sleep 60; echo late\"; echo late";

/// What `source` writes to its standard output, read to its end within
/// [`BOUND`], with [`COMMAND`] for `{command}`.
fn output(name: &str, source: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("halted-commands");
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let program = dir.join(format!("{name}.rex"));
    std::fs::write(&program, source.replace("{command}", COMMAND)).expect("the program written");
    let child = Owned::new(
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(&program)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let output = child.output_within(BOUND, "rexx");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The command's wait off the baton, plain and with its output redirected,
/// which is read until every process that can write it has ended.
// spec: conc.halt.pending.deviation.10
#[test]
fn a_halt_ends_the_command_it_interrupts() {
    for (name, with) in [("plain", ""), ("redirected", "with output stem o.")] {
        let written = output(
            name,
            &format!(
                "m = .w~new~start('work')\ncall syssleep 0.5\nsay m~halt\nsay m~result\n\
                 ::class w\n::method work\n  signal on halt\n\
                 \x20 address system '{{command}}' {with}\n  return 'not reached'\n\
                 halt: return 'rc' rc\n"
            ),
        );
        assert_eq!(written, "1\nrc -4\n", "{name}");
    }
}

/// A halt asked for in the clause that then issues the command ends that
/// command as it begins, and so in a comparator that a sort calls.
// spec: conc.halt.pending.deviation.10
#[test]
fn a_halt_ends_the_command_that_begins_before_it_is_taken() {
    let class = "::class w inherit comparator\n::attribute me\n::method work\n  signal on halt\n\
                 \x20 address system '{command}; :' self~me~halt\n  return 'not reached'\n\
                 halt: return 'rc' rc\n\
                 ::method sorts\n  x = .array~of(2, 1)~sortwith(self)\n  return self~saw\n\
                 ::attribute saw\n::method compare unguarded\n  signal on halt\n\
                 \x20 address system '{command}; :' self~me~halt\n  return 'not reached'\n\
                 halt: self~saw = 'rc' rc; return 1\n";
    for method in ["work", "sorts"] {
        let written = output(
            method,
            &format!(
                "w = .w~new\nm = .message~new(w, '{method}')\nw~me = m\nm~start\n\
                 say m~result\n{class}"
            ),
        );
        assert_eq!(written, "rc -4\n", "{method}");
    }
}

/// A command that a handler written in Rexx forwards.
// spec: conc.halt.pending.deviation.10
// spec: class.nativecommandhandler.command.halt
#[test]
fn a_halt_ends_a_forwarded_command() {
    let written = output(
        "forwarded",
        "h = .commandhandler~handler('system')\n\
         x = .commandhandler~register('system', .fwd~new(h))\n\
         m = .w~new~start('work')\ncall syssleep 0.5\nsay m~halt\nsay m~result\n\
         ::class w\n::method work\n  signal on halt\n  address system '{command}'\n\
         \x20 return 'not reached'\nhalt: return 'rc' rc\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command unguarded\n  expose below\n  use arg command, caller\n\
         \x20 return below~command(command, caller)\n",
    );
    assert_eq!(written, "1\nrc -4\n");
}

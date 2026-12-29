//! A halting signal ends a write to the standard output that waits for room in a pipe whose
//! reader reads nothing, as in ooRexx: SAY takes the HALT at the end of its clause, and CHAROUT
//! and LINEOUT fail as an interrupted write does, with NOTREADY and the state `ERROR:4` after the
//! HALT's own trap. Each test runs `rexx` with its standard output a pipe that it does not read,
//! waits until the program has begun to write, sends SIGINT, and reads the pipe only after the
//! halt. The expected answers are ooRexx r14436's for the same programs.

#![cfg(unix)]
#![expect(
    clippy::disallowed_methods,
    reason = "the signal is sent once a real write has had time to fill the pipe"
)]

#[path = "support/bounded.rs"]
mod bounded;
#[path = "support/host_process.rs"]
mod host_process;

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use bounded::Owned;

/// How long the program may take to begin writing, and to end after the signal.
const BOUND: Duration = Duration::from_secs(30);

/// A fresh directory for the test `name`, holding `p.rex` with `source`.
fn fixture(name: &str, source: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stdout-halt-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("p.rex"), source).expect("the program written");
    dir
}

/// What a run ended with: its exit code, its standard error, what it wrote to the file `log`,
/// and what its standard output held.
struct Ended {
    code: Option<i32>,
    stderr: String,
    log: String,
    stdout: String,
}

/// Runs `p.rex` in `dir` with its standard output a pipe that nobody reads, and sends SIGINT once
/// the file `begun` is there and the writes have had time to fill the pipe. Where `drain_after`
/// names a line, the pipe is read from the time `log` holds that line on; otherwise only once the
/// program has ended, which it must do within [`BOUND`] of the signal.
fn run(dir: &Path, drain_after: Option<&str>) -> Ended {
    let mut command = host_process::with_default_halting_signals();
    let mut owned = Owned::new(
        command
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let deadline = Instant::now() + BOUND;
    while !dir.join("begun").exists() {
        assert!(
            Instant::now() < deadline,
            "the program never began to write"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(500));
    let pid = rustix::process::Pid::from_raw(owned.child().id().try_into().expect("a pid"))
        .expect("a positive pid");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    let mut stdout = owned.child().stdout.take().expect("the pipe");
    let log = dir.join("log");
    // The pipe stays open until the program has ended, unless a reader takes it: a pipe closed
    // early would end the write with `EPIPE` instead.
    let (kept, drained) = match drain_after {
        None => (Some(stdout), None),
        Some(line) => {
            let line = line.to_string();
            let log = log.clone();
            let drained = std::thread::spawn(move || {
                let deadline = Instant::now() + BOUND;
                while !std::fs::read_to_string(&log).is_ok_and(|text| text.contains(&line)) {
                    assert!(Instant::now() < deadline, "the log never got {line:?}");
                    std::thread::sleep(Duration::from_millis(10));
                }
                let mut text = Vec::new();
                stdout.read_to_end(&mut text).expect("the pipe read");
                text
            });
            (None, Some(drained))
        }
    };
    let deadline = Instant::now() + BOUND;
    let status = loop {
        if let Some(status) = owned.child().try_wait().expect("the program waited for") {
            break status;
        }
        assert!(
            Instant::now() < deadline,
            "the program did not end after SIGINT"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut stderr = String::new();
    let _ = owned
        .child()
        .stderr
        .take()
        .expect("the error pipe")
        .read_to_string(&mut stderr);
    drop(kept);
    let stdout = drained.map_or_else(Vec::new, |drained| drained.join().expect("drained"));
    Ended {
        code: status.code(),
        stderr,
        log: std::fs::read_to_string(&log).unwrap_or_default(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
    }
}

/// **SIGINT ends a SAY that waits for room**: the program ends with `Error 4.1` raised at the
/// SAY, as in ooRexx.
// spec: instr.say.halt
#[test]
fn a_signal_ends_a_say_that_waits_for_room() {
    let dir = fixture(
        "say",
        "call lineout 'begun', 'x'; call lineout 'begun'\n\
         x = copies('x', 1000)\n\
         do forever\n\
         \x20 say x\n\
         end\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(252), "{}", ended.stderr);
    assert!(
        ended.stderr.contains("Error 4 running")
            && ended.stderr.contains("line 4:")
            && ended.stderr.contains("Error 4.1:"),
        "{}",
        ended.stderr
    );
}

/// **The HALT of a SAY that SIGINT ended is the program's to trap** (Deviation 316): a
/// `CALL ON HALT` handler runs, the loop stops, and the program ends once the reader reads what
/// the SAYs before the handler left. ooRexx ends it with `Error 4.1` from the SAY's monitor
/// instead.
// spec: instr.say.halt.deviation.316
#[test]
fn the_halt_of_a_say_is_trapped() {
    let dir = fixture(
        "say-trapped",
        "call on halt name h\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n\
         x = copies('x', 1000)\n\
         do until halted = 1\n\
         \x20 say x\n\
         end\n\
         call lineout 'log', 'stopped'\n\
         exit\n\
         h: call lineout 'log', 'halt'; halted = 1; return\n",
    );
    let ended = run(&dir, Some("stopped"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (ended.code, ended.log.as_str()),
        (Some(0), "halt\nstopped\n"),
        "{}",
        ended.stderr
    );
}

/// **SIGINT ends a SAY in a method that has replied** (Deviation 316): the SAY waits on an
/// activity of its own, which takes the HALT, while the program's main activity takes its own,
/// and the process ends. In ooRexx the SAY keeps waiting, and the process does not end.
// spec: instr.say.halt.deviation.316
#[test]
fn a_signal_ends_a_say_after_a_reply() {
    let dir = fixture(
        "say-replied",
        "signal on halt name hm\n\
         .o~new~run\n\
         do 300\n\
         \x20 call syssleep 0.1\n\
         end\n\
         call lineout 'log', 'main ended'\n\
         exit\n\
         hm: call lineout 'log', 'main halt'\n\
         exit\n\
         ::class o\n\
         ::method run\n\
         \x20 reply\n\
         \x20 signal on halt name h\n\
         \x20 call lineout 'begun', 'x'; call lineout 'begun'\n\
         \x20 x = copies('x', 1000)\n\
         \x20 do forever\n\
         \x20   say x\n\
         \x20 end\n\
         h: call lineout 'log', 'reply halt'\n\
         \x20 return\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    let mut lines: Vec<&str> = ended.log.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        (ended.code, lines),
        (Some(0), vec!["main halt", "reply halt"]),
        "{}",
        ended.stderr
    );
}

/// **SIGINT ends a CHAROUT or LINEOUT to the standard output that waits for room as a write that
/// fails**: the HALT's trap runs, then NOTREADY's, the write answers the count of characters not
/// written, or 1 for LINEOUT, and the stream's state is `ERROR:4`, as in ooRexx.
// spec: bif.charout.std.halt
#[test]
fn a_signal_ends_a_charout_or_lineout_that_waits_for_room() {
    for (name, write, answer) in [
        ("charout", "r = charout(, x)", "1000"),
        ("lineout", "r = lineout(, x)", "1"),
        ("method", "r = .output~lineout(x)", "1"),
        ("charout-method", "r = .output~charout(x)", "1000"),
    ] {
        let dir = fixture(
            name,
            &format!(
                "call on halt name h\n\
                 call on notready name n\n\
                 call lineout 'begun', 'x'; call lineout 'begun'\n\
                 x = copies('x', 1000)\n\
                 do until halted = 1\n\
                 \x20 {write}\n\
                 end\n\
                 call lineout 'log', 'answer' r 'state' stream('STDOUT', 'd')\n\
                 exit\n\
                 h: call lineout 'log', 'halt'; halted = 1; return\n\
                 n: call lineout 'log', 'notready' condition('D'); return\n"
            ),
        );
        let ended = run(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.log.as_str()),
            (
                Some(0),
                format!(
                    "halt\nnotready STDOUT\nanswer {answer} state ERROR:4 Interrupted system call\n"
                )
                .as_str()
            ),
            "{name}: {}",
            ended.stderr
        );
    }
}

/// **A write after a halted one writes again**: once the program has trapped the HALT, the
/// reader reads, and a SAY and a LINEOUT reach it.
// spec: instr.say.halt
#[test]
fn a_write_after_a_halted_one_writes_again() {
    let dir = fixture(
        "again",
        "call on halt name h\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n\
         x = copies('x', 1000)\n\
         do until halted = 1\n\
         \x20 call charout , x\n\
         end\n\
         call lineout 'log', 'trapped'; call lineout 'log'\n\
         say 'said after'\n\
         call lineout , 'written after'\n\
         exit\n\
         h: halted = 1; return\n",
    );
    let ended = run(&dir, Some("trapped"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert!(
        ended.stdout.ends_with("\nsaid after\nwritten after\n")
            || ended.stdout.ends_with("xsaid after\nwritten after\n"),
        "{:?}",
        &ended.stdout[ended.stdout.len().saturating_sub(60)..]
    );
}

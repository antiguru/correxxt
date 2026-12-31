//! A halting signal ends a write to the standard output that waits for room in a pipe whose
//! reader reads nothing, as in ooRexx: the HALT is the condition of the clause that wrote, and
//! CHAROUT and LINEOUT fail as an interrupted write does, with NOTREADY and the state `ERROR:4`
//! after the HALT's own trap. Each test runs `rexx` with its standard output a pipe that it does not read,
//! waits until the program has begun to write, sends SIGINT, and reads the pipe only after the
//! halt. The answers for CHAROUT and LINEOUT are those of ooRexx r14451 for the same programs.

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
/// `CALL ON HALT` handler runs as the SAY's clause ends, the loop stops before another SAY, and
/// the program ends without a reader. ooRexx ends it with `Error 4.1` from the SAY's monitor
/// instead.
// spec: instr.say.halt instr.say.halt.deviation.316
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
         h: call lineout 'log', 'halt at' sigl; halted = 1; return\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (ended.code, ended.log.as_str()),
        (Some(0), "halt at 5\nstopped\n"),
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
         h: call lineout 'rlog', 'reply halt'\n\
         \x20 return\n",
    );
    let ended = run(&dir, None);
    // The two activities run at once after the halt, so each writes a file of its own.
    let replied = std::fs::read_to_string(dir.join("rlog")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let mut lines: Vec<&str> = ended.log.lines().chain(replied.lines()).collect();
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
    for (name, write, answer) in WRITES {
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

/// The writes that SIGINT ends with a halt, each with what it answers then.
const WRITES: [(&str, &str, &str); 4] = [
    ("charout", "r = charout(, x)", "1000"),
    ("lineout", "r = lineout(, x)", "1"),
    ("method", "r = .output~lineout(x)", "1"),
    ("charout-method", "r = .output~charout(x)", "1000"),
];

/// **A `CALL ON HALT` handler runs as the clause whose write SIGINT ended ends**, as in ooRexx:
/// `SIGL` is that clause's line, the loop stops before another write, and the program ends
/// without a reader.
// spec: bif.charout.std.halt
#[test]
fn the_halt_of_a_write_is_its_clause_s() {
    for (name, write, answer) in WRITES {
        let dir = fixture(
            &format!("clause-{name}"),
            &format!(
                "call on halt name h\n\
                 call lineout 'begun', 'x'; call lineout 'begun'\n\
                 x = copies('x', 1000)\n\
                 do until halted = 1\n\
                 \x20 {write}\n\
                 end\n\
                 call lineout 'log', 'answer' r 'state' stream('STDOUT', 'd')\n\
                 exit\n\
                 h: call lineout 'log', 'halt at' sigl; halted = 1; return\n"
            ),
        );
        let ended = run(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.log.as_str()),
            (
                Some(0),
                format!("halt at 5\nanswer {answer} state ERROR:4 Interrupted system call\n")
                    .as_str()
            ),
            "{name}: {}",
            ended.stderr
        );
    }
}

/// **A `SIGNAL ON NOTREADY` takes the NOTREADY of a write that SIGINT ended, and the HALT comes
/// in the first clause it reaches**: with no HALT trap the program ends there with `Error 4.1`,
/// before the handler writes its line, as in ooRexx.
// spec: bif.charout.std.halt
#[test]
fn a_signal_on_notready_comes_before_the_halt() {
    for (name, write, _) in WRITES {
        let dir = fixture(
            &format!("signal-{name}"),
            &format!(
                "signal on notready name n\n\
                 call lineout 'begun', 'x'; call lineout 'begun'\n\
                 x = copies('x', 1000)\n\
                 do forever\n\
                 \x20 {write}\n\
                 end\n\
                 n: call lineout 'log', 'notready'\n\
                 exit\n"
            ),
        );
        let ended = run(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.log.as_str()),
            (Some(252), ""),
            "{name}: {}",
            ended.stderr
        );
        assert!(
            ended.stderr.contains("line 7:") && ended.stderr.contains("Error 4.1:"),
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

/// What a run that took halting signals ended with: its exit code, its standard error, and how
/// many signals it took to end it.
struct Signalled {
    code: Option<i32>,
    stderr: String,
    sent: usize,
}

/// The longest a run may wait after a signal before it is sent the next one.
const AFTER_SIGNAL: Duration = Duration::from_secs(5);

/// A pipe filled before the run starts, so that every byte written to it waits, whatever room a
/// pipe has on this system: its read end, which is kept open and never read, so that writes wait
/// for room instead of ending with `EPIPE`, and its write end.
fn full_pipe() -> (std::os::fd::OwnedFd, std::os::fd::OwnedFd) {
    let (read, write) = rustix::pipe::pipe().expect("a pipe");
    let flags = rustix::fs::fcntl_getfl(&write).expect("the pipe's flags");
    rustix::fs::fcntl_setfl(&write, flags | rustix::fs::OFlags::NONBLOCK).expect("nonblocking");
    while rustix::io::write(&write, &[0; 512]).is_ok() {}
    while rustix::io::write(&write, &[0; 1]).is_ok() {}
    rustix::fs::fcntl_setfl(&write, flags).expect("blocking again");
    (read, write)
}

/// Runs `p.rex` in `dir` with its standard output a [`full_pipe`], and sends it `signal` once the
/// file `begun` is there and has stood for half a second, and again each time the run has not
/// ended [`AFTER_SIGNAL`] after one, three times at most. The signal goes to the process whose
/// number `begun` holds, or to the run itself where it holds none. A run still going after the
/// third is killed, and `code` is then `None`. Where `merged`, standard error is the same pipe, and
/// `stderr` is empty.
fn signalled(dir: &Path, signal: rustix::process::Signal, merged: bool) -> Signalled {
    let mut command = host_process::with_default_halting_signals();
    if merged {
        command.args(["sh", "-c", "exec \"$0\" p.rex 2>&1"]);
    }
    let (kept, full) = full_pipe();
    let mut owned = Owned::new(
        command
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .args(if merged { None } else { Some("p.rex") })
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(full))
            .stderr(if merged {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .spawn()
            .expect("rexx starts"),
    );
    let deadline = Instant::now() + BOUND;
    while !dir.join("begun").exists() {
        assert!(
            Instant::now() < deadline,
            "the program never got to its signal"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(500));
    let named = std::fs::read_to_string(dir.join("begun")).expect("the file read");
    let pid = named
        .trim()
        .parse()
        .unwrap_or_else(|_| owned.child().id().try_into().expect("a pid"));
    let pid = rustix::process::Pid::from_raw(pid).expect("a positive pid");
    let mut sent = 0;
    let status = 'ended: loop {
        if sent == 3 {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            let _ = owned.child().kill();
            break owned.child().wait().expect("the program waited for");
        }
        rustix::process::kill_process(pid, signal).expect("the signal sent");
        sent += 1;
        let deadline = Instant::now() + AFTER_SIGNAL;
        while Instant::now() < deadline {
            if let Some(status) = owned.child().try_wait().expect("the program waited for") {
                break 'ended status;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let mut stderr = String::new();
    if let Some(mut pipe) = owned.child().stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    drop(kept);
    Signalled {
        code: status.code(),
        stderr,
        sent,
    }
}

/// The exit code of a run whose last write, after the program has ended, a signal broke off: that
/// of an untrapped HALT.
const LAST_WRITE_HALTED: i32 = 252;

/// What such a run reports after what the program wrote to standard error.
const HALT_REPORT: &str =
    "Error 4:  Program interrupted.\nError 4.1:  Program interrupted with HALT condition.\n";

/// A program that leaves 60,000 bytes of SAYs in the buffer (Deviation 40), writes `begun`, and
/// ends with `ending` on standard error and `exit 3`.
const LEFT_IN_THE_BUFFER: &str = "do 60\n\
     \x20 say copies('x', 1000)\n\
     end\n\
     call lineout 'begun', 'x'; call lineout 'begun'\n\
     call lineout 'STDERR', 'ending'\n\
     exit 3\n";

/// **A halting signal ends the last write, after the program has ended**: SIGINT, SIGTERM and
/// SIGHUP each end a run whose program has ended with its output still to be written to a pipe
/// whose reader reads nothing, with the code and report of an untrapped HALT in place of the
/// program's `exit 3`. The SAYs wait in the buffer until the end (Deviation 40), and the pipe is
/// full before the run starts.
// spec: instr.say.halt
#[test]
fn a_signal_ends_the_last_write() {
    for signal in [
        rustix::process::Signal::INT,
        rustix::process::Signal::TERM,
        rustix::process::Signal::HUP,
    ] {
        let dir = fixture(&format!("last-{signal:?}"), LEFT_IN_THE_BUFFER);
        let ended = signalled(&dir, signal, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.sent, ended.stderr.as_str()),
            (
                Some(LAST_WRITE_HALTED),
                1,
                format!("ending\n{HALT_REPORT}").as_str()
            ),
            "{signal:?}"
        );
    }
}

/// **The report of a broken-off last write does not wait**: with standard error the same full
/// pipe, the run still ends at the first SIGINT, with an untrapped HALT's code.
// spec: instr.say.halt
#[test]
fn the_report_of_a_halted_last_write_does_not_wait() {
    let dir = fixture(
        "last-merged",
        "do 60\n\
         \x20 say copies('x', 1000)\n\
         end\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n",
    );
    let ended = signalled(&dir, rustix::process::Signal::INT, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((ended.code, ended.sent), (Some(LAST_WRITE_HALTED), 1));
}

/// **A halting signal ends the last write after a HALT handler has run**: the program's
/// `CALL ON HALT` handler takes the first SIGINT and the program ends, and the second ends the
/// write of what the program left in the buffer, with an untrapped HALT's code in place of the
/// program's `exit 3`.
// spec: instr.say.halt
#[test]
fn a_signal_ends_the_last_write_after_a_halt_handler() {
    let dir = fixture(
        "last-handled",
        "call on halt name h\n\
         do 60\n\
         \x20 say copies('x', 1000)\n\
         end\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n\
         do until halted = 1\n\
         end\n\
         call lineout 'STDERR', 'ending'\n\
         exit 3\n\
         h: call lineout 'STDERR', 'halt'; halted = 1; return\n",
    );
    let ended = signalled(&dir, rustix::process::Signal::INT, false);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (ended.code, ended.sent, ended.stderr.as_str()),
        (
            Some(LAST_WRITE_HALTED),
            2,
            format!("halt\nending\n{HALT_REPORT}").as_str()
        ),
    );
}

/// **A halting signal ends the last write of a process that SysFork made**: the child's program
/// has ended with its output still to be written to a full pipe, and SIGINT, sent to the child
/// alone, ends it with the code and report of an untrapped HALT. The second program forks while
/// another activity's wait for a FIFO keeps its first thread, so that main runs on another one.
// spec: instr.say.halt util.sysfork.end
#[test]
fn a_signal_ends_the_last_write_of_a_forked_child() {
    let beside = "'mkfifo f'\n.worker~new~start('reads')\ncall SysSleep 0.3\n";
    let worker = "::class worker\n::method reads\ncall linein 'f'\n";
    for (name, before, after) in [("alone", "", ""), ("beside", beside, worker)] {
        let dir = fixture(
            &format!("last-forked-{name}"),
            &format!(
                "{before}\
                 if SysFork() > 0 then do\n\
                 \x20 ended = SysWait() / 256\n\
                 \x20 'echo >f'\n\
                 \x20 exit ended\n\
                 end\n\
                 do 60\n\
                 \x20 say copies('x', 1000)\n\
                 end\n\
                 call lineout 'begun', SysQueryProcess('PID'); call lineout 'begun'\n\
                 call lineout 'STDERR', 'ending'\n\
                 exit 3\n{after}"
            ),
        );
        let ended = signalled(&dir, rustix::process::Signal::INT, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.sent, ended.stderr.as_str()),
            (
                Some(LAST_WRITE_HALTED),
                1,
                format!("ending\n{HALT_REPORT}").as_str()
            ),
            "{name}"
        );
    }
}

/// **A last write that completes keeps the program's code**: a SIGINT that the program's
/// `CALL ON HALT` handler took before it ended leaves its `exit 3` standing once the reader reads
/// what the program left in the buffer.
// spec: instr.say.halt
#[test]
fn a_last_write_that_completes_keeps_the_programs_code() {
    let dir = fixture(
        "last-completes",
        "call on halt name h\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n\
         do until halted = 1\n\
         end\n\
         do 60\n\
         \x20 say copies('x', 1000)\n\
         end\n\
         call lineout 'log', 'stopped'; call lineout 'log'\n\
         exit 3\n\
         h: halted = 1; return\n",
    );
    let ended = run(&dir, Some("stopped"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (ended.code, ended.stdout.len(), ended.stderr.as_str()),
        (Some(3), 60 * 1001, "")
    );
}

/// **A write to standard output goes on after a halting signal while a slow reader makes
/// room, and its clause takes the HALT**: the reader takes 1 KiB every 40 ms, and Linux reports
/// room in a pipe once a whole page of it is free, so room comes about every 160 ms, longer than
/// a tenth of a second and well within the half second that a halted write waits for room. The
/// reader gets the whole line, and a `CALL ON HALT` handler runs as the writing clause ends, with
/// `SIGL` its line, as in ooRexx.
// spec: instr.say.halt bif.charout.std.halt
#[test]
fn a_write_goes_on_while_a_slow_reader_makes_room() {
    for (name, write, taken, answer) in [
        ("say", "say copies('x', 120000)", 120_001, ""),
        (
            "charout",
            "r = charout(, copies('x', 120000))",
            120_000,
            " 0",
        ),
    ] {
        let dir = fixture(
            &format!("slow-reader-{name}"),
            &format!(
                "call on halt name h\n\
                 call lineout 'begun', 'x'; call lineout 'begun'\n\
                 {write}\n\
                 call lineout 'log', 'after'{}\n\
                 exit\n\
                 h: call lineout 'log', 'halt at' sigl; return\n",
                if answer.is_empty() { "" } else { " r" }
            ),
        );
        let mut command = host_process::with_default_halting_signals();
        let mut owned = Owned::new(
            command
                .arg(env!("CARGO_BIN_EXE_rexx"))
                .arg("p.rex")
                .current_dir(&dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("rexx starts"),
        );
        let mut stdout = owned.child().stdout.take().expect("the pipe");
        let reader = std::thread::spawn(move || {
            let mut piece = [0; 1024];
            let mut taken = 0;
            loop {
                match stdout.read(&mut piece) {
                    Ok(0) => break taken,
                    Ok(count) => taken += count,
                    Err(error) => panic!("the read failed: {error}"),
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        });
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
        let status = owned.child().wait().expect("the program waited for");
        let got = reader.join().expect("the reader");
        let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (status.code(), got, log.as_str()),
            (
                Some(0),
                taken,
                format!("halt at 3\nafter{answer}\n").as_str()
            ),
            "{name}"
        );
    }
}

/// The writes to standard error that SIGINT ends with a halt, each with what it answers then.
const ERROR_WRITES: [(&str, &str, &str); 3] = [
    ("charout", "r = charout('STDERR', x)", "1000"),
    ("lineout", "r = lineout('STDERR', x)", "1"),
    ("method", "r = .error~charout(x)", "1000"),
];

/// **SIGINT ends a write to standard error that waits for room**, as it ends one to standard
/// output (Deviation 10): the writing clause takes the HALT, a `CALL ON HALT` handler runs as it
/// ends, ahead of the NOTREADY handler, and the write fails with the state `ERROR:4`. ooRexx goes
/// on waiting.
// spec: bif.charout.std.halt
#[test]
fn a_signal_ends_a_write_to_standard_error_that_waits_for_room() {
    for (name, write, answer) in ERROR_WRITES {
        let dir = fixture(
            &format!("error-{name}"),
            &format!(
                "call on halt name h; call on notready name n\n\
                 call lineout 'begun', 'x'; call lineout 'begun'\n\
                 x = copies('x', 1000)\n\
                 do until halted = 1\n\
                 \x20 {write}\n\
                 end\n\
                 call lineout 'log', 'answer' r 'state' stream('STDERR', 'd')\n\
                 exit 3\n\
                 h: call lineout 'log', 'halt at' sigl; halted = 1; return\n\
                 n: call lineout 'log', 'notready at' sigl; return\n"
            ),
        );
        let ended = run(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (ended.code, ended.log.as_str()),
            (
                Some(3),
                format!(
                    "halt at 5\nnotready at 5\nanswer {answer} state ERROR:4 Interrupted system \
                     call\n"
                )
                .as_str()
            ),
            "{name}"
        );
    }
}

/// **SIGINT ends a program whose trace lines wait for room in standard error**: the program ends
/// with `Error 4.1`, whose report nobody reads either, so the run ends without it.
// spec: bif.charout.std.halt
#[test]
fn a_signal_ends_a_program_whose_trace_waits_for_room() {
    let dir = fixture(
        "error-trace",
        "call lineout 'begun', 'x'; call lineout 'begun'\n\
         trace r\n\
         do i = 1 to 100000000; x = i; end\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(252));
}

/// **The report of an error that SIGINT raised does not keep the program waiting**: standard
/// error is full when the HALT ends the program, so its `Error 4.1` report is left out where
/// nobody reads it, and the run ends with the HALT's code.
// spec: bif.charout.std.halt
#[test]
fn the_report_of_a_halt_that_nobody_reads_does_not_wait() {
    let dir = fixture(
        "error-report",
        "call lineout 'begun', 'x'; call lineout 'begun'\n\
         call lineout 'STDERR', copies('y', 200000)\n\
         say 'not here'\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(252));
    assert!(!ended.stderr.contains("Error 4.1"), "{}", ended.stderr);
}

/// The writes of the activity that a message's `halt` ends, to standard output and to standard
/// error.
const WAITING_WRITES: [(&str, &str); 6] = [
    ("say", "say x"),
    ("charout", "call charout , x"),
    ("lineout", "call lineout , x"),
    ("output", ".output~lineout(x)"),
    ("stderr", "call charout 'STDERR', x"),
    ("error", ".error~charout(x)"),
];

/// **The other activities run while a write to a standard stream waits for room, and the
/// program's `halt` of the writing activity ends it** (Deviations 16 and 10): an activity writes
/// to a pipe that nobody reads, the main activity counts while it waits, then halts its message,
/// and the writing clause takes the HALT. The pipes are read only once the program has ended,
/// which it must do within [`BOUND`]. In ooRexx too the other threads run, and the write goes on
/// waiting.
// spec: conc.activities.deviation.16 instr.say.halt bif.charout.std.halt
#[test]
fn a_message_s_halt_ends_a_write_that_waits_while_the_others_run() {
    for (name, write) in WAITING_WRITES {
        let dir = fixture(
            &format!("message-halt-{name}"),
            &format!(
                "m = .message~new(.w~new, 'go')\n\
                 m~start\n\
                 do i = 1 to 10; call syssleep 0.05; end\n\
                 call lineout 'log', 'counted' i - 1\n\
                 m~halt\n\
                 call lineout 'log', 'result' m~result\n\
                 exit\n\
                 ::class w\n\
                 ::method go\n\
                 \x20 signal on halt name h\n\
                 \x20 x = copies('x', 1000)\n\
                 \x20 do i = 1 to 2000\n\
                 \x20   {write}\n\
                 \x20 end\n\
                 \x20 return 'ended'\n\
                 h: return 'halted' (i > 1)\n"
            ),
        );
        let mut owned = Owned::new(
            std::process::Command::new(env!("CARGO_BIN_EXE_rexx"))
                .arg("p.rex")
                .current_dir(&dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("rexx starts"),
        );
        // Both pipes stay open and unread until the program has ended.
        let (kept_out, kept_err) = (owned.child().stdout.take(), owned.child().stderr.take());
        let deadline = Instant::now() + BOUND;
        let status = loop {
            if let Some(status) = owned.child().try_wait().expect("the program waited for") {
                break status;
            }
            assert!(Instant::now() < deadline, "{name}: the program did not end");
            std::thread::sleep(Duration::from_millis(10));
        };
        drop((kept_out, kept_err));
        let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (status.code(), log.as_str()),
            (Some(0), "counted 10\nresult halted 1\n"),
            "{name}"
        );
    }
}

/// **The other activities run while a trace line or an error report waits for room**: the main
/// activity or one that it started writes it to a full pipe, and the other one counts and then
/// makes the file `begun`. The first SIGINT, sent only then, ends the program, whose trace or
/// report nobody reads. In ooRexx the other threads run too.
// spec: conc.activities.deviation.16 bif.charout.std.halt
#[test]
fn the_others_run_while_a_trace_line_or_a_report_waits() {
    let counts = "do i = 1 to 10; call syssleep 0.02; end\n\
                  call lineout 'begun', 'counted' i - 1; call lineout 'begun'\n";
    for (name, write) in [
        ("trace", "trace c; address system 'true'\n"),
        ("report", "x = 1 / 0\n"),
    ] {
        for (by, program) in [
            (
                "main",
                format!(
                    "call syssleep 0; w = .w~new\nw~go\n{write}::class w\n::method go\nreply\n{counts}"
                ),
            ),
            (
                "started",
                format!("w = .w~new\nw~go\n{counts}exit\n::class w\n::method go\nreply\n{write}"),
            ),
        ] {
            let dir = fixture(&format!("beside-{name}-{by}"), &program);
            let ended = signalled(&dir, rustix::process::Signal::INT, true);
            let begun = std::fs::read_to_string(dir.join("begun")).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(
                (begun.as_str(), ended.sent, ended.code.is_some()),
                ("counted 10\n", 1, true),
                "{name} {by}: {:?}",
                ended.code
            );
        }
    }
}

/// **A message's `halt` ends a trace line that waits for room**: the traced command's line waits,
/// the main activity halts the message, and the command's clause takes the HALT. The handler has
/// no command, so nothing else of it is traced.
// spec: bif.charout.std.halt conc.activities.deviation.16
#[test]
fn a_message_s_halt_ends_a_trace_line_that_waits() {
    let dir = fixture(
        "message-halt-trace",
        "m = .message~new(.w~new, 'go')\n\
         m~start\n\
         call syssleep 0.5\n\
         m~halt\n\
         call lineout 'log', 'result' m~result; call lineout 'log'\n\
         exit\n\
         ::class w\n\
         ::method go\n\
         \x20 signal on halt name h\n\
         \x20 trace c\n\
         \x20 address system 'true'\n\
         \x20 return 'ended'\n\
         h: return 'halted'\n",
    );
    let (kept, full) = full_pipe();
    let mut owned = Owned::new(
        std::process::Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(full))
            .spawn()
            .expect("rexx starts"),
    );
    let deadline = Instant::now() + BOUND;
    let status = loop {
        if let Some(status) = owned.child().try_wait().expect("the program waited for") {
            break status;
        }
        assert!(Instant::now() < deadline, "the program did not end");
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(kept);
    let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((status.code(), log.as_str()), (Some(0), "result halted\n"));
}

/// **What the interpreter writes before a command doesn't wait for another activity's write**: an
/// activity's SAY waits for room, and the main activity leaves a line in the buffer of standard
/// output and runs a command. The line stays in the buffer, the command runs, and the main
/// activity goes on to halt the message. The pipe is read only then, since the line that is left
/// is written as the program ends.
// spec: conc.activities.deviation.16
#[test]
fn a_command_runs_while_another_activity_s_say_waits() {
    let dir = fixture(
        "command-beside",
        "m = .message~new(.w~new, 'go')\n\
         m~start\n\
         call syssleep 0.5\n\
         say 'small'\n\
         address system 'echo ran > command'\n\
         m~halt\n\
         call lineout 'log', 'result' m~result; call lineout 'log'\n\
         call lineout 'done', ''; call lineout 'done'\n\
         exit\n\
         ::class w\n\
         ::method go\n\
         \x20 signal on halt name h\n\
         \x20 do i = 1 to 2000\n\
         \x20   say copies('x', 1000)\n\
         \x20 end\n\
         \x20 return 'ended'\n\
         h: return 'halted' (i > 1)\n",
    );
    let (code, log, written) = read_once_done(&dir);
    let command = std::fs::read_to_string(dir.join("command")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (code, log.as_str(), command.as_str()),
        (Some(0), "result halted 1\n", "ran\n")
    );
    assert!(written.ends_with("small\n"));
}

/// Runs the program in `dir`, whose standard output nobody reads until it has made the file `done`,
/// and answers its exit code, its log and what it wrote.
fn read_once_done(dir: &Path) -> (Option<i32>, String, String) {
    let mut owned = Owned::new(
        std::process::Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("rexx starts"),
    );
    let mut output = owned.child().stdout.take().expect("the piped output");
    let deadline = Instant::now() + BOUND;
    while !dir.join("done").exists() {
        assert!(Instant::now() < deadline, "the main activity did not go on");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut written = String::new();
    std::io::Read::read_to_string(&mut output, &mut written).expect("the output read");
    let status = owned.child().wait().expect("the program waited for");
    let log = std::fs::read_to_string(dir.join("log")).unwrap_or_default();
    (status.code(), log, written)
}

/// **A halt of a write that waits behind another fails its own write alone**: one activity's
/// CHAROUT, or SAY, waits for room, and the halt of a second activity's SAY behind it ends the
/// second. The first is then read whole, answers so, and leaves its stream ready.
// spec: bif.charout.std.halt
#[test]
fn the_halt_of_a_write_behind_another_leaves_the_other_s_answer() {
    for (name, write) in [
        ("charout", "r = charout(, copies('a', 200000))"),
        ("say", "say copies('a', 200000); r = 0"),
    ] {
        let dir = fixture(
            &format!("halt-behind-{name}"),
            &format!(
                "a = .message~new(.w~new, 'first')\n\
                 b = .message~new(.w~new, 'second')\n\
                 a~start\n\
                 call syssleep 0.3\n\
                 b~start\n\
                 call syssleep 0.3\n\
                 b~halt\n\
                 call lineout 'log', 'second' b~result; call lineout 'log'\n\
                 call lineout 'done', ''; call lineout 'done'\n\
                 call lineout 'log', 'first' a~result; call lineout 'log'\n\
                 exit\n\
                 ::class w\n\
                 ::method first\n\
                 \x20 signal on notready name n\n\
                 \x20 signal on halt name h\n\
                 \x20 {write}\n\
                 \x20 return r stream('STDOUT', 'd')\n\
                 n: return 'notready'\n\
                 h: return 'halted'\n\
                 ::method second\n\
                 \x20 signal on halt name h\n\
                 \x20 say copies('b', 200000)\n\
                 \x20 return 'ended'\n\
                 h: return 'halted'\n"
            ),
        );
        let (code, log, written) = read_once_done(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (code, log.as_str()),
            (Some(0), "second halted\nfirst 0 READY:\n"),
            "{name}"
        );
        assert_eq!(written.matches('a').count(), 200_000, "{name}");
        assert!(!written.contains('b'), "{name}");
    }
}

/// **A process forks while another activity's SAY waits for room**: what the program said before
/// the call is written once, behind that SAY and ahead of what the child says. The child of a
/// program that had said nothing lacks the thread that writes the SAY, and writes for itself,
/// which can come between two parts of the SAY.
// spec: conc.activities.deviation.16 util.sysfork.answer
#[test]
fn a_program_forks_while_another_activity_s_say_waits() {
    let said = format!("{}\n", "x".repeat(200_000));
    for (name, before) in [("behind", "say 'before'"), ("nothing", "nop")] {
        let dir = fixture(
            &format!("say-forks-{name}"),
            &format!(
                "says = .worker~new~start('says')\n\
                 call SysSleep 0.3\n\
                 {before}\n\
                 alarm = .Alarm~new(0.4, .message~new(.worker~new, 'reads'))\n\
                 if SysFork() = 0 then do\n\
                 \x20 say copies('c', 100000)\n\
                 \x20 exit 3\n\
                 end\n\
                 ended = SysWait() / 256\n\
                 call lineout 'log', ended says~result; call lineout 'log'\n\
                 ::class worker\n\
                 ::method says\n\
                 \x20 say copies('x', 200000)\n\
                 \x20 return 'said'\n\
                 ::method reads\n\
                 \x20 call lineout 'done', ''; call lineout 'done'\n"
            ),
        );
        let (code, log, written) = read_once_done(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((code, log.as_str()), (Some(0), "3 said\n"), "{name}");
        if name == "behind" {
            let child = "c".repeat(100_000);
            assert!(written == format!("{said}before\n{child}\n"), "{name}");
        } else {
            let (says, forked): (String, String) =
                written.chars().partition(|&letter| letter == 'x');
            assert_eq!((says.len(), forked.len()), (200_000, 100_002), "{name}");
        }
    }
}

/// **A halt that ends SysFork's wait for another activity's SAY makes no child**: the call answers
/// -1, the HALT is raised once, after it as after SysWait, and what the program said before is
/// written.
// spec: util.sysfork.answer
#[test]
fn a_signal_ends_a_fork_that_waits_for_another_activity_s_say() {
    let dir = fixture(
        "say-fork-halted",
        "call on halt name h\n\
         says = .worker~new~start('says')\n\
         call SysSleep 0.3\n\
         say 'before'\n\
         call lineout 'begun', 'x'; call lineout 'begun'\n\
         pid = SysFork()\n\
         call lineout 'log', pid\n\
         exit\n\
         h: call lineout 'log', 'halt at' sigl; return\n\
         ::class worker\n\
         ::method says\n\
         \x20 signal on halt name ended\n\
         \x20 say copies('x', 200000)\n\
         ended: return\n",
    );
    let ended = run(&dir, Some("halt"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (ended.code, ended.log.as_str()),
        (Some(0), "-1\nhalt at 7\n"),
        "{}",
        ended.stderr
    );
    assert_eq!(ended.stdout.matches("before").count(), 1);
}

/// **A halt of a SAY that waits for another activity's SAY drops its own line alone**: one
/// activity's SAY waits for room, the main activity leaves a line in the buffer of standard
/// output, and a second activity's long SAY waits for the first. The halt of the second leaves the
/// main activity's line, which is written as the program ends.
// spec: instr.say.halt
#[test]
fn the_halt_of_a_say_behind_another_keeps_the_other_activities_lines() {
    let dir = fixture(
        "halt-behind",
        "a = .message~new(.w~new, 'go', 'i', 'a', 1000, 2000)\n\
         b = .message~new(.w~new, 'go', 'i', 'b', 100000, 1)\n\
         a~start\n\
         call syssleep 0.5\n\
         say 'small'\n\
         b~start\n\
         call syssleep 0.2\n\
         b~halt\n\
         call lineout 'log', 'b' b~result\n\
         a~halt\n\
         call lineout 'log', 'a' a~result; call lineout 'log'\n\
         call lineout 'done', ''; call lineout 'done'\n\
         exit\n\
         ::class w\n\
         ::method go\n\
         \x20 use arg letter, length, times\n\
         \x20 signal on halt name h\n\
         \x20 do times\n\
         \x20   say copies(letter, length)\n\
         \x20 end\n\
         \x20 return 'ended'\n\
         h: return 'halted'\n",
    );
    let (code, log, written) = read_once_done(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((code, log.as_str()), (Some(0), "b halted\na halted\n"));
    assert!(written.ends_with("small\n"));
    assert!(!written.contains('b'));
}

/// A program that calls itself 2,000 deep and then runs `last`, so that a report of what ends it
/// there is longer than a pipe takes.
fn deep(first: &str, last: &str) -> String {
    format!(
        "{first}\n\
         call f 2000\n\
         exit 0\n\
         f: procedure; arg n\n\
         \x20 if n = 0 then do; {last}; end\n\
         \x20 call f n - 1\n\
         \x20 return\n\
         h: trapped = 1; return\n"
    )
}

/// **The long report of a halt that nobody reads does not wait line by line**: the first line that
/// waits for room ends the report.
// spec: bif.charout.std.halt
#[test]
fn the_long_report_of_a_halt_that_nobody_reads_does_not_wait() {
    let dir = fixture(
        "deep-halt-report",
        &deep(
            "",
            "call lineout 'begun', 'x'; call lineout 'begun'; do forever; call syssleep 1; end",
        ),
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(252));
    assert!(!ended.stderr.contains("Error 4.1"));
}

/// **An error report after a halt that the program took is written whole**, though standard error
/// is read only a second after the report has filled the pipe: the signal is over by then.
// spec: bif.charout.std.halt
#[test]
fn an_error_report_after_a_trapped_signal_is_whole() {
    let dir = fixture(
        "report-after-trap",
        &deep(
            "call on halt name h; trapped = 0\n\
             call lineout 'begun', 'x'; call lineout 'begun'\n\
             do until trapped; call syssleep 0.05; end\n\
             call lineout 'log', 'trapped'; call lineout 'log'",
            "x = 1 / 0",
        ),
    );
    let mut command = host_process::with_default_halting_signals();
    let mut owned = Owned::new(
        command
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .arg("p.rex")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("rexx starts"),
    );
    let pid = rustix::process::Pid::from_raw(owned.child().id().try_into().expect("a pid"))
        .expect("a positive pid");
    let there = |name: &str| {
        let deadline = Instant::now() + BOUND;
        while !dir.join(name).exists() {
            assert!(Instant::now() < deadline, "no file {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    there("begun");
    rustix::process::kill_process(pid, rustix::process::Signal::INT).expect("SIGINT sent");
    there("log");
    std::thread::sleep(Duration::from_millis(1500));
    let mut report = String::new();
    let mut stderr = owned.child().stderr.take().expect("the error pipe");
    stderr.read_to_string(&mut report).expect("the report read");
    let status = owned.child().wait().expect("the program waited for");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(status.code(), Some(214));
    assert_eq!(report.matches("call f n - 1").count(), 2000);
    assert!(report.contains("Error 42.3"));
}

/// **A halt that no trap takes ends the traced routines it leaves, though nobody reads the
/// trace**: their `<I<` lines do not wait for room, each in turn or at all.
// spec: bif.charout.std.halt
#[test]
fn a_signal_ends_traced_routines_that_nobody_reads() {
    let dir = fixture(
        "trace-routines",
        "call r 100\n\
         exit 0\n\
         ::routine r\n\
         \x20 use arg n\n\
         \x20 if n > 0 then call r n - 1\n\
         \x20 call lineout 'begun', 'x'; call lineout 'begun'\n\
         \x20 do forever; n = n + 1; end\n\
         ::options trace r\n",
    );
    let ended = run(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(ended.code, Some(252));
}

//! A signal halts running Rexx: each witness runs
//! `rexx` in a subprocess with SIGINT, SIGTERM and SIGHUP at their
//! defaults whatever this process inherited, waits for its
//! readiness line, signals that process by its PID, or its process group as
//! a terminal's Ctrl-C does, and asserts all three descriptors. The expected
//! bytes are the oracle's, measured under `timeout -s SIGNAL 1` or by the
//! same PID or group signal, 30 runs each, except where a test says
//! otherwise.
//!
//! Every test here depends on a wall-clock boundary: the signal
//! must land inside a sleep, and the halt within [`PROMPT`]. A mismatch is
//! run again once, and only a second mismatch fails; the Ctrl-C witnesses
//! run once, since the thread that takes a terminal's signal is the one
//! that waits on the command.

#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

#[path = "support/host_process.rs"]
mod host_process;
mod support;

use correxxt_inventory::errors::expand;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long the readiness line may take to appear.
const READY_WAIT: Duration = Duration::from_secs(30);

/// How long a program that writes nothing before it is signalled runs
/// first: what `timeout -s SIGNAL 1` gave the oracle.
const UNREADY_WAIT: Duration = Duration::from_secs(1);

/// How soon after the signal the process must end: well inside the
/// witnesses' five-second sleeps.
const PROMPT: Duration = Duration::from_secs(3);

/// [`PROMPT`] for a witness whose one clause takes about five seconds in the
/// build of `scripts/coverage.sh`: longer in that build.
fn prompt_after_a_long_clause() -> Duration {
    if std::env::var_os("LLVM_PROFILE_FILE").is_some() {
        PROMPT * 4
    } else {
        PROMPT
    }
}

/// How long a process is given to end before it is killed.
const END_WAIT: Duration = Duration::from_secs(20);

/// How `rexx` is started.
#[derive(Clone, Copy, PartialEq)]
enum Launch {
    Plain,
    /// Through `nohup`, which ignores SIGHUP.
    Nohup,
    /// With SIGINT ignored, as a non-interactive shell starts a background
    /// job.
    IgnoringInt,
    /// In a process group of its own, signalled as a group, with standard
    /// input a pipe held open and never written.
    Group,
    /// With standard input a pipe held open and never written.
    Reading,
    /// Under `sinks-run` in place of `rexx`: an embedding whose output sinks
    /// do not write the process's own descriptors, so a command's output is
    /// piped back to the interpreter.
    Sinks,
    /// With the worktree's `build/lib` on the library path, so that the
    /// program can load an external native library.
    Library,
    /// With standard input the terminal side of a pseudo-terminal, which is
    /// the program's controlling terminal, and which nothing types on.
    #[cfg(target_os = "linux")]
    Terminal,
}

/// What the harness does once the program is ready, in order.
#[derive(Clone, Copy)]
enum Step {
    /// Sends the signal, by PID or to the group as the launch says.
    Signal(&'static str),
    Pause(Duration),
    /// Writes to the program's standard input. A program that has ended by then takes nothing, and
    /// what it wrote shows whether it ended as it should.
    Write(&'static str),
    /// Kills the process, which then ends with no exit code.
    Kill,
}

#[derive(Debug, PartialEq)]
struct Ended {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// A pseudo-terminal: its controlling side and the terminal side.
#[cfg(target_os = "linux")]
fn pseudo_terminal() -> (std::os::fd::OwnedFd, std::os::fd::OwnedFd) {
    use rustix::fs::{Mode, OFlags};
    use rustix::pty::OpenptFlags;
    let controller =
        rustix::pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    rustix::pty::grantpt(&controller).expect("grantpt");
    rustix::pty::unlockpt(&controller).expect("unlockpt");
    let name = rustix::pty::ptsname(&controller, Vec::new()).expect("ptsname");
    let terminal = rustix::fs::open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY,
        Mode::empty(),
    )
    .expect("the terminal side");
    (controller, terminal)
}

/// Sends the signal named `name` (`INT`, `TERM`, `HUP`) to process `pid`, or to its process
/// group where `launch` started one: whether it was sent.
fn send(name: &str, launch: &Launch, pid: u32) -> bool {
    use rustix::process::{Pid, Signal, kill_process, kill_process_group};
    let signal = match name {
        "INT" => Signal::INT,
        "TERM" => Signal::TERM,
        "HUP" => Signal::HUP,
        other => panic!("no signal {other} among the halting ones"),
    };
    let pid = Pid::from_raw(i32::try_from(pid).expect("a pid")).expect("a positive pid");
    match launch {
        Launch::Group => kill_process_group(pid, signal),
        _ => kill_process(pid, signal),
    }
    .is_ok()
}

/// Runs `source` under `rexx` started as `launch`, takes `steps` once
/// `ready` is on its stdout, or after [`UNREADY_WAIT`] where `ready` is
/// empty, and answers how it ended and how long after the first signal.
fn run_steps(
    name: &str,
    source: &str,
    ready: &str,
    steps: &[Step],
    launch: Launch,
) -> (Ended, Duration) {
    let signal = first_signal(steps);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("signals-{name}-{signal}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join(format!("{name}.rex"));
    std::fs::write(&file, source).expect("the probe");
    let mut command = host_process::with_default_halting_signals();
    match launch {
        Launch::Nohup => {
            command.arg("nohup");
        }
        Launch::IgnoringInt => {
            command.args(["sh", "-c", "trap '' INT; exec \"$0\" \"$1\""]);
        }
        Launch::Group => {
            command.process_group(0);
        }
        Launch::Library => {
            let lib = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../build/lib")
                .canonicalize()
                .expect("checkout-local build/lib missing: run python3 scripts/test_preflight.py");
            command.env("LD_LIBRARY_PATH", lib);
        }
        #[cfg(target_os = "linux")]
        Launch::Terminal => {
            // `setsid -c` makes its standard input the controlling terminal.
            command.args(["setsid", "-c"]);
        }
        Launch::Plain | Launch::Reading | Launch::Sinks => {}
    }
    let reads = matches!(launch, Launch::Group | Launch::Reading);
    // The controlling side stays open until the run has ended.
    #[cfg(target_os = "linux")]
    let (_controller, terminal) = match launch {
        Launch::Terminal => {
            let (controller, terminal) = pseudo_terminal();
            (Some(controller), Some(terminal))
        }
        _ => (None, None),
    };
    let spawning = command
        .arg(match launch {
            Launch::Sinks => env!("CARGO_BIN_EXE_sinks-run"),
            _ => env!("CARGO_BIN_EXE_rexx"),
        })
        .arg(&file)
        .current_dir(&dir)
        .stdin(if reads { Stdio::piped() } else { Stdio::null() });
    #[cfg(target_os = "linux")]
    if let Some(terminal) = terminal {
        spawning.stdin(Stdio::from(terminal));
    }
    let mut child = spawning
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut buffer = [0u8; 256];
        while let Ok(read) = stdout.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let errors = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = stderr.read_to_end(&mut all);
        all
    });
    let began = Instant::now();
    let mut seen = Vec::new();
    if ready.is_empty() {
        std::thread::sleep(UNREADY_WAIT);
    }
    while !seen.ends_with(ready.as_bytes()) && began.elapsed() < READY_WAIT {
        if let Ok(bytes) = receiver.recv_timeout(Duration::from_millis(20)) {
            seen.extend(bytes);
        }
    }
    let mut signalled = None;
    let mut sent = true;
    for step in steps {
        match *step {
            Step::Signal(signal) => {
                signalled.get_or_insert_with(Instant::now);
                sent &= send(signal, &launch, child.id());
            }
            Step::Pause(pause) => std::thread::sleep(pause),
            Step::Write(text) => {
                use std::io::Write;
                let input = child.stdin.as_mut().expect("piped stdin");
                match input.write_all(text.as_bytes()) {
                    Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {}
                    written => written.expect("the write"),
                }
            }
            Step::Kill => {
                let _ = child.kill();
            }
        }
    }
    let signalled = signalled.unwrap_or_else(Instant::now);
    let mut status = None;
    while sent && signalled.elapsed() < END_WAIT {
        if let Ok(Some(ended)) = child.try_wait() {
            status = Some(ended);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let took = signalled.elapsed();
    if status.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    drop(child.stdin.take());
    assert!(sent, "a kill in {name} failed");
    reader.join().expect("the stdout reader");
    seen.extend(receiver.try_iter().flatten());
    let stderr = errors.join().expect("the stderr reader");
    let path = file.to_string_lossy().into_owned();
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    let ended = Ended {
        code: status.and_then(|status| status.code()),
        stdout: String::from_utf8_lossy(&seen).into_owned(),
        // A line number in the class library is unspecified
        // (`r[cond.information.library]`), so it is compared as a placeholder.
        stderr: String::from_utf8_lossy(&support::normalize_library_lines(
            String::from_utf8_lossy(&stderr)
                .replace(&path, "PROGRAM")
                .as_bytes(),
        ))
        .into_owned(),
    };
    (ended, took)
}

/// The first signal `steps` send.
fn first_signal(steps: &[Step]) -> &'static str {
    steps
        .iter()
        .find_map(|step| match step {
            Step::Signal(signal) => Some(*signal),
            _ => None,
        })
        .expect("a signal among the steps")
}

/// [`run_steps`] with one signal, asserting it ended as `expected` within [`PROMPT`],
/// with one rerun on a mismatch.
fn halts(
    name: &str,
    source: &str,
    ready: &str,
    signal: &'static str,
    launch: Launch,
    expected: &Ended,
) {
    halts_after(
        name,
        source,
        ready,
        &[Step::Signal(signal)],
        launch,
        expected,
    );
}

/// [`halts`] with `steps` in place of one signal.
fn halts_after(
    name: &str,
    source: &str,
    ready: &str,
    steps: &[Step],
    launch: Launch,
    expected: &Ended,
) {
    halts_within(PROMPT, name, source, ready, steps, launch, expected);
}

/// [`halts_after`] with `limit` in place of [`PROMPT`].
fn halts_within(
    limit: Duration,
    name: &str,
    source: &str,
    ready: &str,
    steps: &[Step],
    launch: Launch,
    expected: &Ended,
) {
    let signal = first_signal(steps);
    let mut last = None;
    for _ in 0..2 {
        let (ended, took) = run_steps(name, source, ready, steps, launch);
        if ended == *expected && took < limit {
            return;
        }
        eprintln!("{name} under SIG{signal}: a mismatch in {took:?}, run again: {ended:?}");
        last = Some((ended, took));
    }
    let (ended, took) = last.expect("a run");
    assert_eq!(ended, *expected, "{name} under SIG{signal}, twice");
    panic!("{name} under SIG{signal} took {took:?} to end, twice");
}

/// [`halts`] without the rerun.
fn halts_at_once(
    name: &str,
    source: &str,
    ready: &str,
    signal: &'static str,
    launch: Launch,
    expected: &Ended,
) {
    let (ended, took) = run_steps(name, source, ready, &[Step::Signal(signal)], launch);
    assert_eq!(ended, *expected, "{name} under SIG{signal}");
    assert!(
        took < PROMPT,
        "{name} under SIG{signal} took {took:?} to end"
    );
}

const SLEEP: &str = "say 'before'\nrc = SysSleep(5)\nsay 'after' rc\n";

fn sleep_halted() -> Ended {
    Ended {
        code: Some(252),
        stdout: "before\n".to_string(),
        stderr: expand(
            "     2 *-* rc = SysSleep(5)\n\
                 Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
        )
        .to_string(),
    }
}

#[test]
fn sigint_halts_a_sleep() {
    halts(
        "sleep",
        SLEEP,
        "before\n",
        "INT",
        Launch::Plain,
        &sleep_halted(),
    );
}

#[test]
fn sigterm_halts_a_sleep() {
    halts(
        "sleep",
        SLEEP,
        "before\n",
        "TERM",
        Launch::Plain,
        &sleep_halted(),
    );
}

#[test]
fn sighup_halts_a_sleep() {
    halts(
        "sleep",
        SLEEP,
        "before\n",
        "HUP",
        Launch::Plain,
        &sleep_halted(),
    );
}

/// The sleep a halt ends answers `nanosleep`'s EINTR, which `SIGNAL ON
/// HALT` sees assigned at the end of that clause.
#[test]
fn signal_on_halt_takes_a_signal() {
    halts(
        "signal_on",
        "signal on halt\nsay 'ready'\nrc = SysSleep(5)\nsay 'after' rc\nexit\n\
         halt: say 'halted' condition('D') sigl rc\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nhalted  3 4\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A `CALL ON HALT` handler runs at the boundary after the interrupted
/// clause's, as a condition queued during delivery does.
#[test]
fn call_on_halt_takes_a_signal() {
    halts(
        "call_on",
        "call on halt\nsay 'ready'\nrc = SysSleep(5)\nsay 'after' rc\nexit\n\
         halt: say 'halted' condition('D') sigl; return\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nafter 4\nhalted  4\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// After the instruction of an `ELSE`, on its line or the next, a `CALL ON HALT` handler runs
/// before the clause after the `IF`, as it does after the instruction of a `THEN`: the end of
/// each branch is a clause boundary. ooRexx answers the same (#1787).
#[test]
fn call_on_halt_takes_a_signal_at_the_end_of_an_else() {
    for (name, branch, line) in [
        ("else_line", "else rc = SysSleep(5)\n", 5),
        ("else_next_line", "else\n  rc = SysSleep(5)\n", 6),
    ] {
        halts(
            name,
            &format!(
                "call on halt\nx = 1\nsay 'ready'\nif x = 2 then nop\n{branch}say 'next'\n\
                 exit\nhalt: say 'halted' sigl; return\n"
            ),
            "ready\n",
            "INT",
            Launch::Plain,
            &Ended {
                code: Some(0),
                stdout: format!("ready\nhalted {line}\nnext\n"),
                stderr: String::new(),
            },
        );
    }
}

/// A CATCH naming HALT around the interrupted clause catches the halt at
/// the end of that clause (`r[instr.catch.precedence]`).
#[test]
fn catch_halt_takes_a_signal() {
    halts(
        "catch",
        "do\n  say 'ready'\n  rc = SysSleep(5)\n  say 'after' rc\n\
         catch halt\n  say 'caught' condition('C') condition('I') condition('D') sigl rc\n\
         end\nsay 'end'\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\ncaught HALT CATCH  3 4\nend\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// The halt reaches a trace destination's `LINEOUT` spinning inside a
/// delivery, whose `SIGNAL ON HALT` ends the spin. Measured, the oracle 10 of
/// 10 under `timeout -s TERM 1`.
#[test]
fn sigterm_reaches_a_spinning_trace_destination() {
    halts(
        "trace_destination",
        ".traceoutput~destination(.dst~new)\ntrace r\nx = 1\ntrace off\n\
         say 'after' .local~halted\n\
         ::class dst\n::method lineout\n\
         \x20 if .local~halted == 1 then return 0\n\
         \x20 signal on halt\n\
         \x20 do forever; end\n\
         halt:\n\
         \x20 .local~halted = 1\n\
         \x20 return 0\n",
        "",
        "TERM",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "after 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// This crate hands `ready` to stdout only once the loop ends, so the
/// signal goes after a second.
#[test]
fn sigint_halts_a_busy_loop() {
    halts(
        "busy",
        "say 'ready'\ndo forever\nend\n",
        "",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     3 *-*   end\n\
                     Error 4 running PROGRAM line 3:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The signal wakes the activity parked in `GUARD WHEN`, which takes the
/// halt too. The oracle halts main and leaves that activity parked, so it
/// never ends: killed after 3 s, 30 of 30 runs, with main's three lines on
/// stderr. Deviation 10.
#[test]
fn sigint_reaches_a_parked_guard_when() {
    halts(
        "guard",
        "o = .t~new\no~start('w')\ncall SysSleep 0.2\nsay 'main sleeping'\n\
         rc = SysSleep(5)\nsay 'main after' rc\nexit\n\
         ::class t\n::method w\n  expose flag\n  flag = 0\n  say 'w parks'\n\
         \x20 guard on when flag\n  say 'w resumed'\n",
        "main sleeping\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "w parks\nmain sleeping\n".to_string(),
            stderr: expand(
                "     5 *-* rc = SysSleep(5)\n\
                     Error 4 running PROGRAM line 5:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n\
                     \x20   13 *-* guard on when flag\n\
                     Error 4 running PROGRAM line 13:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// Under `nohup` SIGHUP is ignored, so the oracle installs no handler and
/// SIGINT kills it (status 130, 30 of 30 runs); this crate checks each
/// signal and halts. Deviation 10.
#[test]
fn under_nohup_sigint_still_halts() {
    halts(
        "nohup",
        SLEEP,
        "before\n",
        "INT",
        Launch::Nohup,
        &sleep_halted(),
    );
}

/// With main ended, an activity parked in `GUARD WHEN` and another asleep, the program waits for
/// the sleeper; the signal wakes both and the program ends. A program whose every remaining
/// activity waits for something nothing can bring about is refused instead (Deviation 20). The
/// oracle waits on: killed after 3 s, 30 of 30 runs. DEVIATIONS entry 10.
#[test]
fn sigint_ends_a_program_waiting_on_a_guard_when_and_a_sleep() {
    halts(
        "endguard",
        "o = .t~new\no~start('w')\no~start('s')\ncall SysSleep 0.2\nsay 'main done'\nexit\n\
         ::class t\n::method w\n  expose flag\n  flag = 0\n  guard on when flag\n\
         ::method s unguarded\n  call SysSleep 30\n",
        "main done\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "main done\n".to_string(),
            stderr: expand(
                "    11 *-* guard on when flag\n\
                     Error 4 running PROGRAM line 11:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n\
                     \x20   13 *-* call SysSleep 30\n\
                     Error 4 running PROGRAM line 13:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The halt a signal asks for ends a pinned wait that only an activity
/// suspended beneath it can end and that goes on, as an external native
/// library has loaded (Deviation 14): a wait for a package's prologue, for a
/// guard lock and for a message's result. The halt does not end such a wait
/// by itself, but elsewhere the activity beneath takes its own halt and so
/// ends what the wait waits for; beneath the wait it cannot run until the wait
/// has ended. Each wait is in the comparator of a sort while the activity
/// beneath sleeps in one, and main takes the halt in the clause that waits.
/// The class of the comparator that waits comes last. The activity lies
/// beneath once no thread is left for it ([`with_no_thread_left`]). The oracle
/// runs each activity on a thread of its own, so its waits end without a
/// signal: these bytes are this crate's.
const PINNED_WAITS: [(&str, &str); 3] = [
    (
        "call lineout 'fp.rex', 'signal on halt; call SysSleep 1; halt: return'\n\
         call lineout 'fp.rex'\nt = .loader~new~start('go')\ncall SysSleep 0.3\n\
         say 'main waits'\n.array~of(1, 2)~sortWith(.comparing~new)\n\
         ::requires 'orxmethod' LIBRARY\n\
         ::class loader\n::method go\n  return .Package~new('fp.rex')\n\
         ::class comparing\n::method compare\n\
         \x20 p = .Package~new('fp.rex')\n  say 'main got' p\n  return -1\n",
        "       *-* ⟨101.20¦NEW¦Package⟩\n\
         \x20   13 *-* p = .Package~new('fp.rex')\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    6 *-* .array~of(1, 2)~sortWith(.comparing~new)\n\
         Error 4 running PROGRAM line 13:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n",
    ),
    (
        "o = .holder~new\nt = o~start('hold')\ncall SysSleep 0.3\nsay 'main waits'\n\
         .array~of(1, 2)~sortWith(.comparing~new(o))\n::requires 'orxmethod' LIBRARY\n\
         ::class holder\n::method hold\n  .array~of(1, 2)~sortWith(.sleeping~new)\n\
         ::method get\n  return 'got'\n\
         ::class sleeping\n::method compare\n  call SysSleep 1\n  return -1\n\
         ::class comparing\n::method init\n  expose on\n  use arg on\n\
         ::method compare\n  expose on\n  x = on~get\n  say 'main got' x\n  return -1\n",
        "    14 *-* call SysSleep 1\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    9 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n\
         Error 4 running PROGRAM line 14:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n\
         \x20   22 *-* x = on~get\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    5 *-* .array~of(1, 2)~sortWith(.comparing~new(o))\n\
         Error 4 running PROGRAM line 22:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n",
    ),
    (
        "t = .sleeper~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
         .array~of(1, 2)~sortWith(.comparing~new(t))\n::requires 'orxmethod' LIBRARY\n\
         ::class sleeper\n::method go\n  .array~of(1, 2)~sortWith(.sleeping~new)\n\
         \x20 return 'slept'\n\
         ::class sleeping\n::method compare\n  call SysSleep 1\n  return -1\n\
         ::class comparing\n::method init\n  expose on\n  use arg on\n\
         ::method compare\n  expose on\n  x = on~result\n  say 'main got' x\n  return -1\n",
        "    12 *-* call SysSleep 1\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    8 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n\
         Error 4 running PROGRAM line 12:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n\
         \x20      *-* ⟨101.20¦RESULT¦Message⟩\n\
         \x20   20 *-* x = on~result\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    4 *-* .array~of(1, 2)~sortWith(.comparing~new(t))\n\
         Error 4 running PROGRAM line 20:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n",
    ),
];

/// How long after its readiness line main is left to begin its wait before
/// the signal: the halt is to find it in the wait, not in the clause before.
const SETTLE: Duration = Duration::from_millis(300);

/// `source` once 300 activities, more than get a thread (Deviation 14), wait
/// nested, on events nothing posts, so that what main then waits nested above
/// stays beneath that wait. Each line keeps its number, and a halt ends the
/// 300 with nothing on stderr.
fn with_no_thread_left(source: &str) -> String {
    format!(
        ".environment~waiting = 0; do 300; .occupier~new~start('go'); end; \
         do until .waiting = 300; call SysSleep 0.05; end; {source}\
         ::class occupier\n::method go\n  .environment~waiting = .waiting + 1\n\
         \x20 .array~of(1, 2)~sortWith(.occupying~new)\n\
         ::class occupying\n::method compare\n  signal on halt\n\
         \x20 .eventsemaphore~new~wait\n  halt: return -1\n"
    )
}

/// Each of [`PINNED_WAITS`] halted by `signal` once main waits.
fn halts_pinned_waits(signal: &'static str) {
    for (index, (source, stderr)) in PINNED_WAITS.iter().enumerate() {
        halts_after(
            &format!("pinned{index}"),
            &with_no_thread_left(source),
            "main waits\n",
            &[Step::Pause(SETTLE), Step::Signal(signal)],
            Launch::Library,
            &Ended {
                code: Some(252),
                stdout: "main waits\n".to_string(),
                stderr: expand(stderr).to_string(),
            },
        );
    }
}

// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_pinned_waits_only_a_buried_activity_can_end() {
    halts_pinned_waits("INT");
}

// spec: conc.locks.deviation.14
#[test]
fn sigterm_ends_pinned_waits_only_a_buried_activity_can_end() {
    halts_pinned_waits("TERM");
}

/// [`PINNED_WAITS`] while a thread is left for the activity beneath each: it
/// takes its own halt and so ends the wait, and main takes its halt in the
/// clause that waited, or the error the activity ended in where it waited for
/// its result. The oracle writes the same for these programs without the
/// `::requires`.
// spec: conc.activities.waiting, conc.halt.signal
#[test]
fn sigint_ends_nested_waits_as_the_activity_beneath_takes_its_halt() {
    let sleeper = "    12 *-* call SysSleep 1\n\
                   \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
                   \x20    8 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n";
    let expected = [
        "    13 *-* p = .Package~new('fp.rex')\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    6 *-* .array~of(1, 2)~sortWith(.comparing~new)\n\
         Error 4 running PROGRAM line 13:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n"
            .to_string(),
        "    14 *-* call SysSleep 1\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    9 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n\
         Error 4 running PROGRAM line 14:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n\
         \x20   11 *-* return 'got'\n\
         \x20   22 *-* x = on~get\n\
         \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
         \x20    5 *-* .array~of(1, 2)~sortWith(.comparing~new(o))\n\
         Error 4 running PROGRAM line 11:  ⟨4⟩\n\
         Error 4.1:  ⟨4.1¦HALT⟩\n"
            .to_string(),
        format!(
            "{sleeper}Error 4 running PROGRAM line 12:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n\
             {sleeper}Error 4 running PROGRAM line 20:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n"
        ),
    ];
    for (index, ((source, _), stderr)) in PINNED_WAITS.iter().zip(expected).enumerate() {
        halts_after(
            &format!("nested{index}"),
            source,
            "main waits\n",
            &[Step::Pause(SETTLE), Step::Signal("INT")],
            Launch::Library,
            &Ended {
                code: Some(252),
                stdout: "main waits\n".to_string(),
                stderr: expand(&stderr).to_string(),
            },
        );
    }
}

/// The prologue's wait of [`PINNED_WAITS`] signalled after its stall line,
/// which the halt leaves as it is.
// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_a_pinned_prologue_wait_after_its_stall_line() {
    let (source, stderr) = PINNED_WAITS[0];
    halts_after(
        "pinnedline",
        &with_no_thread_left(source),
        "main waits\n",
        &[Step::Pause(Duration::from_secs(6)), Step::Signal("INT")],
        Launch::Library,
        &Ended {
            code: Some(252),
            stdout: "main waits\n".to_string(),
            stderr: format!(
                "correxxt: a pinned wait has waited 5 s for a package's prologue while \
                 activity 301, which it keeps from running, makes no progress\n{}",
                expand(stderr)
            ),
        },
    );
}

/// A pinned wait that is not inverted, as the activity it waits on is not
/// beneath it, is not ended by the halt: main waits in a comparator for the
/// result of a started activity that waits, not pinned, for the result of a
/// message never sent. Neither wait is one a halt ends (Deviation 10), and as
/// an external native library has loaded neither is refused (Deviation 20),
/// so the program is still waiting, with nothing on stderr, when it is
/// killed two seconds after the signal.
// spec: conc.locks.deviation.14
#[test]
fn sigint_leaves_a_pinned_wait_that_is_not_inverted() {
    let steps = [
        Step::Pause(SETTLE),
        Step::Signal("INT"),
        Step::Pause(Duration::from_secs(2)),
        Step::Kill,
    ];
    let (ended, _) = run_steps(
        "pinnedon",
        "t = .waiter~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
         .array~of(1, 2)~sortWith(.comparing~new(t))\n::requires 'orxmethod' LIBRARY\n\
         ::class waiter\n::method go\n  return .message~new('abc', 'length')~result\n\
         ::class comparing\n::method init\n  expose on\n  use arg on\n\
         ::method compare\n  expose on\n  x = on~result\n  say 'main got' x\n  return -1\n",
        "main waits\n",
        &steps,
        Launch::Library,
    );
    assert_eq!(
        ended,
        Ended {
            code: None,
            stdout: "main waits\n".to_string(),
            stderr: String::new(),
        }
    );
}

/// [`PINNED_WAITS`] with a `CALL ON HALT` trap set in the comparator that
/// waits, on the line its wait is on, and its label after the comparator's
/// last clause, so that each line keeps its number.
fn under_call_on_halt(source: &str, wait: &str) -> String {
    let (before, after) = source
        .rsplit_once(wait)
        .expect("the comparator holds the wait");
    format!("{before}call on halt; {wait}{after}  halt: say 'halt trap ran'; return\n")
}

/// The halt ends a pinned wait under a `CALL ON HALT` trap as it does
/// untrapped (Deviation 14): the trap would run its call at the end of the
/// clause that waits, which comes only once the wait has ended, so the trap
/// never runs and the program ends with exit code 252. The waits are the
/// prologue's and the result's of [`PINNED_WAITS`], whose trap the comparator
/// sets, and a `GUARD ON` in a method that sets the trap itself: the guard
/// wait of [`PINNED_WAITS`] is made before its method's first clause, where no
/// trap is set.
// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_pinned_waits_under_call_on_halt() {
    let cases = [
        (
            under_call_on_halt(PINNED_WAITS[0].0, "p = .Package~new('fp.rex')"),
            PINNED_WAITS[0].1,
        ),
        (
            "o = .holder~new\nt = o~start('hold')\ncall SysSleep 0.3\nsay 'main waits'\n\
             .array~of(1, 2)~sortWith(.comparing~new(o))\n::requires 'orxmethod' LIBRARY\n\
             ::class holder\n::method hold\n  .array~of(1, 2)~sortWith(.sleeping~new)\n\
             ::method get unguarded\n  call on halt; guard on\n  return 'got'\n\
             \x20 halt: say 'halt trap ran'; return\n\
             ::class sleeping\n::method compare\n  call SysSleep 1\n  return -1\n\
             ::class comparing\n::method init\n  expose on\n  use arg on\n\
             ::method compare\n  expose on\n  x = on~get\n  say 'main got' x\n  return -1\n"
                .to_string(),
            "    16 *-* call SysSleep 1\n\
             \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
             \x20    9 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n\
             Error 4 running PROGRAM line 16:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n\
             \x20   11 *-* guard on\n\
             \x20   24 *-* x = on~get\n\
             \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
             \x20    5 *-* .array~of(1, 2)~sortWith(.comparing~new(o))\n\
             Error 4 running PROGRAM line 11:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n",
        ),
        (
            under_call_on_halt(PINNED_WAITS[2].0, "x = on~result"),
            PINNED_WAITS[2].1,
        ),
    ];
    for (index, (source, stderr)) in cases.iter().enumerate() {
        halts_after(
            &format!("pinnedcall{index}"),
            &with_no_thread_left(source),
            "main waits\n",
            &[Step::Pause(SETTLE), Step::Signal("INT")],
            Launch::Library,
            &Ended {
                code: Some(252),
                stdout: "main waits\n".to_string(),
                stderr: expand(stderr).to_string(),
            },
        );
    }
}

/// A program whose main waits, in the comparator `body` of a sort, for the
/// result `on` of a started activity that sleeps in one, and then exits 3.
fn result_wait(body: &str) -> String {
    format!(
        "t = .sleeper~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
         .array~of(1, 2)~sortWith(.comparing~new(t))\nexit 3\n\
         ::requires 'orxmethod' LIBRARY\n::class sleeper\n::method go\n\
         \x20 .array~of(1, 2)~sortWith(.sleeping~new)\n  return 'slept'\n\
         ::class sleeping\n::method compare\n  call SysSleep 1\n  return -1\n\
         ::class comparing\n::method init\n  expose on\n  use arg on\n\
         ::method compare\n  expose on\n  {body}\n"
    )
}

/// The clauses at which a halt ends the started activity of [`result_wait`].
const SLEEPER_AT: &str = "    13 *-* call SysSleep 1\n\
                          \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
                          \x20    9 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n";

/// What the started activity of [`result_wait`] writes as a halt ends it.
const SLEEPER_HALTED: &str = "    13 *-* call SysSleep 1\n\
                              \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n\
                              \x20    9 *-* .array~of(1, 2)~sortWith(.sleeping~new)\n\
                              Error 4 running PROGRAM line 13:  ⟨4⟩\n\
                              Error 4.1:  ⟨4.1¦HALT⟩\n";

/// The halt request that ends a pinned wait under a `CALL ON HALT` trap stays
/// queued, as it does where the activity beneath ends the wait: a `SIGNAL ON
/// SYNTAX` handler takes the error, and the trap's call runs at the end of the
/// handler's first clause. The oracle gives these bytes for the same program,
/// whose wait it does not pin.
// spec: conc.locks.deviation.14
#[test]
fn sigint_leaves_the_halt_queued_once_it_ends_a_pinned_wait_under_call_on_halt() {
    halts_after(
        "pinnedqueued",
        &with_no_thread_left(&result_wait(
            "call on halt; signal on syntax\n  x = on~result\n  say 'main got' x\n\
                 \x20 return -1\n  halt: say 'halt trap ran'; return\n\
                 \x20 syntax: say 'syntax' rc; return -1",
        )),
        "main waits\n",
        &[Step::Pause(SETTLE), Step::Signal("INT")],
        Launch::Library,
        &Ended {
            code: Some(3),
            stdout: "main waits\nsyntax 4\nhalt trap ran\n".to_string(),
            stderr: expand(SLEEPER_HALTED).to_string(),
        },
    );
}

/// The body of [`result_wait`]'s comparator under a `SIGNAL ON HALT` trap,
/// whose handler says that it ran.
const UNDER_SIGNAL_ON_HALT: &str = "signal on halt\n  x = on~result\n  say 'main got' x\n\
                                    \x20 return -1\n  halt: say 'halt signalled'; return -1";

/// A `SIGNAL ON HALT` trap takes the halt that ends a pinned wait in the
/// clause that waits (Deviation 14): the handler runs, and the activity
/// beneath takes its own HALT. Not pinned, the same wait ends first in the
/// error the activity beneath ends in
/// ([`sigint_ends_a_result_wait_before_signal_on_halt`]).
// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_a_pinned_wait_through_signal_on_halt() {
    halts_after(
        "pinnedsignal",
        &with_no_thread_left(&result_wait(UNDER_SIGNAL_ON_HALT)),
        "main waits\n",
        &[Step::Pause(SETTLE), Step::Signal("INT")],
        Launch::Library,
        &Ended {
            code: Some(3),
            stdout: "main waits\nhalt signalled\n".to_string(),
            stderr: expand(SLEEPER_HALTED).to_string(),
        },
    );
}

/// The wait of [`sigint_ends_a_pinned_wait_through_signal_on_halt`], not
/// pinned: the started activity takes its own HALT, and the error it ends in
/// is raised in main by `result` before main takes its HALT, so the handler
/// never runs and the program ends with exit code 252. The same holds for the
/// pinned wait while a thread is left for the activity beneath it. The oracle
/// gives these bytes for both programs.
// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_a_result_wait_before_signal_on_halt() {
    let nested = result_wait(UNDER_SIGNAL_ON_HALT);
    let sorts = ".array~of(1, 2)~sortWith(.comparing~new(t))";
    let unpinned = nested.replacen("t = ", "signal on halt; t = ", 1).replacen(
        sorts,
        "x = t~result; say 'main got' x; halt: say 'halt signalled'",
        1,
    );
    for (name, source, line) in [
        ("unpinnedsignal", &unpinned, 4),
        ("nestedsignal", &nested, 22),
    ] {
        halts_after(
            name,
            source,
            "main waits\n",
            &[Step::Pause(SETTLE), Step::Signal("INT")],
            Launch::Library,
            &Ended {
                code: Some(252),
                stdout: "main waits\n".to_string(),
                stderr: expand(&format!(
                    "{SLEEPER_HALTED}{SLEEPER_AT}Error 4 running PROGRAM line {line}:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n"
                ))
                .to_string(),
            },
        );
    }
}

/// The halt request a `CALL ON HALT` trap leaves queued once it ends a pinned
/// wait ends no later wait: a `SIGNAL ON SYNTAX` handler takes the error, and
/// its first clause waits again, pinned for the result of a second started
/// activity or in `SysSleep`, which a halt ends by itself. Neither wait is
/// ended before its time, as the elapsed time the handler says shows, and the
/// trap's call runs at the end of that clause, as it does where neither wait
/// is pinned. The oracle gives these bytes for the same programs, whose waits
/// it does not pin.
// spec: conc.locks.deviation.14
#[test]
fn sigint_leaves_a_later_wait_to_its_end_once_the_halt_ends_a_pinned_wait() {
    let cases = [
        (
            "y = .sleeper~new~start('go')~result",
            "second got slept rc 4 1",
        ),
        ("call SysSleep 1.5; y = result", "second got 0 rc 4 1"),
    ];
    for (index, (wait, said)) in cases.iter().enumerate() {
        halts_after(
            &format!("pinnedlater{index}"),
            &with_no_thread_left(&result_wait(&format!(
                "call on halt; signal on syntax; call time 'R'\n  x = on~result\n\
                 \x20 say 'main got' x\n  return -1\n  halt: say 'halt trap ran'; return\n\
                 \x20 syntax: {wait}; say 'second got' y 'rc' rc (time('E') >= 1); return -1"
            ))),
            "main waits\n",
            &[Step::Pause(SETTLE), Step::Signal("INT")],
            Launch::Library,
            &Ended {
                code: Some(3),
                stdout: format!("main waits\nhalt trap ran\n{said}\n"),
                stderr: expand(SLEEPER_HALTED).to_string(),
            },
        );
    }
}

/// The same wait for a result as the last of [`PINNED_WAITS`], not pinned,
/// under a `CALL ON HALT` trap: the started activity takes its own HALT, and
/// the error it ends in is raised in main by `result` before the trap's call
/// runs, so the program ends with exit code 252.
// spec: conc.locks.deviation.14
#[test]
fn sigint_ends_an_unpinned_result_wait_under_call_on_halt() {
    let block = "    12 *-* call SysSleep 1\n\
                 \x20   12 *-* interpret 'call SysSleep 1'\n";
    halts_after(
        "unpinnedcall",
        "call on halt\nt = .sleeper~new~start('go')\ncall SysSleep 0.3\n\
         say 'main waits'\nx = t~result\nsay 'main got' x\nexit\n\
         halt: say 'halt trap ran'; return\n\
         ::requires 'orxmethod' LIBRARY\n::class sleeper\n::method go\n\
         \x20 interpret 'call SysSleep 1'\n  return 'slept'\n",
        "main waits\n",
        &[Step::Pause(SETTLE), Step::Signal("INT")],
        Launch::Library,
        &Ended {
            code: Some(252),
            stdout: "main waits\n".to_string(),
            stderr: expand(&format!(
                "{block}Error 4 running PROGRAM line 12:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n\
                 {block}Error 4 running PROGRAM line 5:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n"
            ))
            .to_string(),
        },
    );
}

/// A signal ignored before the interpreter starts stays ignored: under
/// `nohup` SIGHUP does not end the sleep, on the oracle either (rc 0, 30 of
/// 30 runs).
#[test]
fn under_nohup_sighup_stays_ignored() {
    halts(
        "nohup_hup",
        "say 'before'\nrc = SysSleep(2)\nsay 'after' rc\n",
        "before\n",
        "HUP",
        Launch::Nohup,
        &Ended {
            code: Some(0),
            stdout: "before\nafter 0\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A non-interactive shell starts a background job with SIGINT ignored; the
/// handler is installed over that, as the oracle's is.
#[test]
fn sigint_ignored_at_start_still_halts() {
    halts(
        "ignored",
        SLEEP,
        "before\n",
        "INT",
        Launch::IgnoringInt,
        &sleep_halted(),
    );
}

/// The command's wait is abandoned and the halt raised at once, where the
/// oracle's `waitpid` returns `EINTR`; the child, signalled by PID alone,
/// runs on.
#[test]
fn sigint_ends_a_command_wait() {
    halts(
        "command",
        "say 'a'\naddress system 'sleep 5'\nsay 'rc' rc\n",
        "a\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "     2 *-* address system 'sleep 5'\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A signal that comes while `SysCrypt` makes a long hash asks for a HALT at
/// the end of the clause that calls it: the hash is finished first, and the
/// clause after it does not run. The hash alone takes longer than [`PROMPT`] on
/// a slow 32-bit host.
// spec: rxunixsys.syscrypt.answer
#[cfg(target_os = "linux")]
#[test]
fn sigint_during_a_long_hash_halts_at_the_end_of_its_clause() {
    halts_within(
        END_WAIT,
        "crypt",
        "signal on halt name stopped\nx = ''\nsay 'a'\n\
         x = SysCrypt('abc', '$6$rounds=4000000$salt$')\nsay 'b'\nexit\n\
         stopped: say 'stopped at' sigl length(x)\n::requires 'rxunixsys' library\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(200)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped at 4 109\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A signal that comes while a Sys function runs asks for a HALT at the end of
/// the clause that calls it, which ends the program where no trap takes it.
/// The search reads a pipe that a shell holds open past the signal. The sleep
/// before it writes out the readiness line.
// spec: conc.halt.signal.call
#[test]
fn sigint_during_a_long_sys_function_halts_at_the_end_of_its_clause() {
    halts_after(
        "search",
        "address system 'mkfifo pipe; (exec 3>pipe; sleep 1) > /dev/null 2>&1 &'\nsay 'a'; call SysSleep 0.01\n\
         call SysFileSearch 'text', 'pipe', 'found.'\nsay 'b'\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(300)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "     3 *-* call SysFileSearch 'text', 'pipe', 'found.'\n\
                 Error 4 running PROGRAM line 3:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// As [`sigint_during_a_long_sys_function_halts_at_the_end_of_its_clause`],
/// for a method of a library that correxxt runs in Rust. The clause calls it
/// many times, so that the signal comes during one of the calls.
// spec: conc.halt.signal.call
#[test]
fn sigint_during_a_long_library_method_halts_at_the_end_of_its_clause() {
    let matches = "r~match(t) ".repeat(16);
    halts_within(
        prompt_after_a_long_clause(),
        "match",
        &format!(
            "signal on halt name stopped\nr = .RegularExpression~new('(a|b)*c')\n\
             t = copies('ab', 1000000)\nsay 'a'; call SysSleep 0.01\nx = {matches}\nsay 'b'\nexit\n\
             stopped: say 'stopped at' sigl\n::requires 'rxregexp.cls'\n"
        ),
        "a\n",
        &[Step::Pause(Duration::from_millis(200)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped at 5\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// SIGINT during a loop over `clause`, which takes some milliseconds, after
/// the assignments of `setup`: the halt is taken at the clause it finds
/// running, and not at the call after it, which looks for one.
/// Only the halt ends the loop, however long the signal takes to come.
fn halts_a_long_clause(name: &str, setup: &str, clause: &str) {
    halts_after(
        name,
        &format!(
            "{setup}\nsay 'a'; call SysSleep 0.01\ndo forever\n  {clause}\n  \
             y = abs(1)\nend\n"
        ),
        "a\n",
        &[Step::Pause(Duration::from_millis(200)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(&format!(
                "     4 *-*   {clause}\n\
                 Error 4 running PROGRAM line 4:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            ))
            .to_string(),
        },
    );
}

/// A comparison of two long operands, as strings by the operator, as strings
/// since they are no numbers, and as numbers, and of a long one with a literal
/// that is no number.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_comparison_halts_at_the_end_of_its_clause() {
    let strings = "a = copies('a', 50000000); b = copies('a', 50000000)";
    halts_a_long_clause("strict", strings, "x = (a == b)");
    halts_a_long_clause("equal", strings, "x = (a = b)");
    let numbers = "numeric digits 10000000; a = copies('7', 10000000); b = copies('7', 10000000)";
    halts_a_long_clause("numbers", numbers, "x = (a = b)");
    halts_a_long_clause("literal", "a = copies(' ', 50000000)", "x = (a = '')");
}

/// A concatenation of two long strings, of a long one to the string that the
/// operator before it built, and of a long one to a number.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_concatenation_halts_at_the_end_of_its_clause() {
    let strings = "a = copies('a', 30000000); s = copies('s', 40); n = 12345.6789 + 1";
    halts_a_long_clause("join", strings, "x = a || a");
    halts_a_long_clause("onto", strings, "x = s || s || a");
    halts_a_long_clause("number", strings, "x = n || a");
}

/// A calculation with many digits.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_calculation_halts_at_the_end_of_its_clause() {
    let numbers = "numeric digits 10000000; a = copies('7', 10000000); b = copies('3', 10000000)";
    halts_a_long_clause("add", numbers, "x = a + b");
    halts_a_long_clause("minus", numbers, "x = -a");
}

/// A `PARSE` that searches a long string for a literal and for the value of a
/// variable, one that takes words from it, and one that folds it first.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_parse_halts_at_the_end_of_its_clause() {
    let letters = "a = copies('a', 50000000); p.1 = 'zq'";
    halts_a_long_clause("literal_search", letters, "parse var a x 'zq' y");
    halts_a_long_clause("variable", letters, "parse var a x (p.1) y");
    let blanks = "a = copies(' ', 10000000)'a'";
    halts_a_long_clause("words", blanks, "parse var a x y");
    halts_a_long_clause("folded", blanks, "parse upper var a x y");
}

/// A compound variable with a long tail, read, assigned and dropped.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_tail_halts_at_the_end_of_its_clause() {
    let tail = "c = copies('a', 30000000); s.c = 1";
    halts_a_long_clause("read", tail, "x = s.c");
    halts_a_long_clause("assign", tail, "s.c = 2");
    halts_a_long_clause("drop", tail, "drop s.c");
}

/// A compound variable with a long tail that an instruction takes over: set
/// and dropped by `USE ARG`, exposed by `PROCEDURE` and by a method.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_tail_halts_at_the_end_of_its_instruction() {
    let halts = |name: &str, call: &str, clause: &str, at: &str| {
        halts_after(
            name,
            &format!(
                "c = copies('a', 30000000); o = .k~new(c)\nsay 'a'; call SysSleep 0.01\n\
                 do forever\n  {call}\nend\nr:\n  {clause}\n  \
                 y = abs(1)\n  return\n::class k\n::method init\n  expose c\n  \
                 use arg c\n::method m\n  expose c s.c\n  y = abs(1)\n",
            ),
            "a\n",
            &[Step::Pause(Duration::from_millis(200)), Step::Signal("INT")],
            Launch::Plain,
            &Ended {
                code: Some(252),
                stdout: "a\n".to_string(),
                stderr: expand(&format!(
                    "{at}\n     4 *-*   {call}\n\
                     Error 4 running PROGRAM line {}:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
                    at.trim_start().split(' ').next().unwrap_or_default(),
                ))
                .to_string(),
            },
        );
    };
    let used = "     7 *-*     use arg s.c";
    halts("use_set", "call r 5", "use arg s.c", used);
    halts("use_drop", "call r", "use arg s.c", used);
    let procedure = "     7 *-*     procedure expose s.c";
    halts("exposed", "call r", "procedure expose s.c", procedure);
    halts("exposed_by_method", "o~m", "nop", "    15 *-* expose c s.c");
}

/// SIGINT while the program's `::CONSTANT` expressions are evaluated ends it at the directive's
/// line, before its first clause, so that no HALT trap of its own takes the HALT.
// spec: dir.constant.expression.halt
#[test]
fn sigint_during_a_constants_expression_ends_the_program() {
    halts(
        "constant",
        "signal on halt name h\nsay 'main'\nexit\nh: say 'trapped'\nexit\n::class c\n\
         ::constant a (.output~~say('ready')~class)\n::constant b (syssleep(5))\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     8 *-* ::constant b (syssleep(5))\n\
                 \x20    6 *-* ::class c\n\
                 Error 4 running PROGRAM line 8:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// SIGINT during a `::CONSTANT` expression whose last operation takes some milliseconds and looks
/// for no signal: the HALT is raised as that expression ends, not at the clause that made the package.
/// Only the halt ends the loop, however long the signal takes to come.
// spec: dir.constant.expression.halt
#[test]
fn sigint_during_a_long_constant_expression_halts_as_it_ends() {
    let source = "say 'a'; call SysSleep 0.01\ndo forever\n  \
                  p = .package~new('q', .array~of('::options digits 60000', '::class d', -\n    \
                  '::constant k (copies(7, 30000) * copies(7, 30000))'))\nend\n";
    let steps = [Step::Pause(Duration::from_millis(200)), Step::Signal("INT")];
    // A signal can come in the moment between two evaluations.
    let ended = (0..3).any(|_| {
        let (ended, _) = run_steps("long_constant", source, "a\n", &steps, Launch::Plain);
        eprintln!("{ended:?}");
        ended.code == Some(252) && ended.stderr.starts_with("     3 *-* ::constant k (")
    });
    assert!(ended, "the HALT was not the expression's, three times");
}

/// SIGINT while a clause frees the long strings or numbers it worked through,
/// after it looked for a halt for the last time in its work: the halt is
/// taken at the end of that clause, and not at the call after it, which looks
/// for one. A library preloaded into `rexx` sends the signal from the first
/// free of a block of 8 MiB or more and frees the block 0.3 seconds later, so
/// the halt is posted while the clause frees, whatever the host's speed.
// spec: conc.halt.signal.work
#[cfg(target_os = "linux")]
#[test]
fn sigint_while_a_clause_frees_its_long_data_halts_at_the_end_of_its_clause() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("signals-freeing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let library = dir.join("signal_on_free.so");
    let built = Command::new("cc")
        .args(["-shared", "-fPIC", "-O2"])
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/signals/signal_on_free.c"))
        .arg("-o")
        .arg(&library)
        .status()
        .expect("cc runs");
    assert!(built.success(), "the preloaded library builds");
    let run = |name: &str, source: &str| {
        let file = dir.join(format!("{name}.rex"));
        std::fs::write(&file, source).expect("the probe");
        // Set by `env` for `rexx` alone, so `env` itself loads no library
        // built for another word size.
        let output = host_process::with_default_halting_signals()
            .arg(format!("LD_PRELOAD={}", library.display()))
            .arg("REXX_TEST_SIGNAL_ON_FREE=8388608")
            .arg(env!("CARGO_BIN_EXE_rexx"))
            .arg(&file)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .expect("rexx runs");
        Ended {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr)
                .replace(&*file.to_string_lossy(), "PROGRAM"),
        }
    };
    let halted = |traceback: &str, line: &str| Ended {
        code: Some(252),
        stdout: String::new(),
        stderr: expand(&format!(
            "{traceback}Error 4 running PROGRAM line {line}:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n",
        ))
        .to_string(),
    };
    let long = "a = copies('7', 10000000); b = copies('3', 10000000)";
    // The sum is rounded to a thousand digits, so that the long operand is
    // the only long number its clause frees, after the sum is made.
    for (name, digits, clause) in [
        ("comparison", 10000000, "x = (a = b)"),
        ("addition", 1000, "x = a + 1"),
    ] {
        let source = format!(
            "numeric digits {digits}; {long}\ndo i = 1 to 3\n  {clause}\n  y = abs(1)\nend\n\
             say 'b'\n"
        );
        assert_eq!(
            run(name, &source),
            halted(&format!("     3 *-*   {clause}\n"), "3"),
            "{name}"
        );
    }
    let tails = |call: &str| {
        format!(
            "c = copies('a', 10000000); o = .k~new(c)\ndo i = 1 to 3\n  {call}\nend\n\
             say 'b'\nexit\nr:\n  use arg s.c\n  y = abs(1)\n  return\n::class k\n\
             ::method init\n  expose c\n  use arg c\n::method m\n  expose c s.c\n  y = abs(1)\n"
        )
    };
    let used = "     8 *-*     use arg s.c\n";
    for (name, call, traceback) in [
        ("use_set", "call r 5", used),
        ("use_drop", "call r", used),
        ("exposed_by_method", "o~m", "    16 *-* expose c s.c\n"),
    ] {
        let at = traceback.trim_start().split(' ').next().unwrap_or_default();
        assert_eq!(
            run(name, &tails(call)),
            halted(&format!("{traceback}     3 *-*   {call}\n"), at),
            "{name}"
        );
    }
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
}

/// The conversion of a long number that bounds a loop. The program first grows the number until
/// its conversion takes a fifth of a second, more than the signal's delay on any machine, or to
/// about 256 MB of zeros, and then makes it afresh, since a string keeps its number once
/// converted: a fixed length was converted before the signal came on a fast machine, and so were
/// 256 MB of blanks, which cost less each than zeros. A text of a gigabyte ends with Error 5 in a
/// 32-bit process.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_loop_header_halts_at_the_end_of_its_clause() {
    halts_after(
        "header",
        "n = 1000000\n\
         do forever\n\
         \x20 a = copies(0, n)'1'\n\
         \x20 call time 'R'\n\
         \x20 do j = 1 to a; leave; end\n\
         \x20 if time('E') > 0.2 | n > 100000000 then leave\n\
         \x20 n = n * 4\n\
         end\n\
         a = copies(0, n)'1'\n\
         say 'a'; call SysSleep 0.01\n\
         do j = 1 to a\n  say 'pass' j\nend\nsay 'b'\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(40)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "    11 *-* do j = 1 to a\n\
                 Error 4 running PROGRAM line 11:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The translation of a long text for `INTERPRET`: the whole text runs, its
/// clauses being more than run between two looks for a signal, and the halt
/// is taken when the `INTERPRET` ends.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_translation_halts_at_the_end_of_the_interpret() {
    halts_after(
        "translation",
        &long_translation("do 5000; nop; end; say 'more'"),
        "a\n",
        &[Step::Pause(Duration::from_millis(100)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\ntext\nmore\n".to_string(),
            stderr: expand(
                "     3 *-* interpret t\n\
                 Error 4 running PROGRAM line 3:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// As above, for a text that ends the program: no halt is taken.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_translation_is_lost_when_the_text_exits() {
    halts_after(
        "translation_exit",
        &long_translation("exit 3"),
        "a\n",
        &[Step::Pause(Duration::from_millis(100)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(3),
            stdout: "a\ntext\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As above, where the `EXIT` ends an internal call and the routine that made
/// it: the halt is taken at the clause that called the routine.
// spec: conc.halt.signal.work
#[test]
fn sigint_during_a_long_translation_passes_to_the_caller_of_a_routine_that_exits() {
    let program =
        long_translation("interpret 'exit 3'").replace("interpret t", "call q; q: interpret t");
    halts_after(
        "translation_routine",
        &format!("interpret 'call w'\nsay 'c' result\n::routine w\n{program}"),
        "a\n",
        &[Step::Pause(Duration::from_millis(100)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\ntext\n".to_string(),
            stderr: expand(
                "     1 *-* call w\n     1 *-* interpret 'call w'\n\
                 Error 4 running PROGRAM line 1:  ⟨4⟩\n\
                 Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A program whose `INTERPRET` takes some hundred milliseconds to translate a
/// text that says `text` and runs `clauses`.
fn long_translation(clauses: &str) -> String {
    format!(
        "t = \"say 'text'; {clauses}; if 0 then do;\" copies('nop;', 2000000) 'end'\n\
         say 'a'; call SysSleep 0.01\ninterpret t\nsay 'b'\n"
    )
}

/// A command that a handler written in Rexx forwards to the native SYSTEM
/// handler (`r[class.nativecommandhandler.command]`) waits for its child in
/// the method that forwards it; a signal during that wait ends it as it ends a command's issued
/// directly (`r[conc.halt.deviation.10]`), and the program's trap is taken at
/// the clause that issued the command
/// (`r[class.nativecommandhandler.command.halt]`). The pause puts the signal
/// inside the wait. The bytes are the oracle's.
#[test]
fn sigint_ends_a_forwarded_command_wait() {
    halts_after(
        "forwarded",
        "signal on halt name stopped\n\
         x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         say 'a'\naddress system 'sleep 5'\nsay 'b' rc\nexit\nstopped:\nsay 'stopped'\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As [`sigint_ends_a_forwarded_command_wait`], with another activity that runs
/// while the command does: it writes the signal's cue once it has woken, so the
/// signal comes within the wait, and it is halted too. The oracle's `stopped`
/// comes first, since its other activity sleeps on.
// spec: class.nativecommandhandler.command.wait
#[test]
fn sigint_ends_a_forwarded_command_wait_beside_another_activity() {
    halts_after(
        "forwardedbeside",
        "signal on halt name stopped\n\
         x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         m = .other~new~start('work')\n\
         address system 'sleep 5'\nsay 'b' rc\nexit\n\
         stopped:\ncall syssleep 0.5\nsay 'stopped'\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n\
         ::class other\n::method work\n  signal on halt\n\
         \x20 call syssleep 0.3\n  say 'a'\n  call syssleep 20\n  return\n\
         halt: say 'worker halted'\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(200)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nworker halted\nstopped\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt that ends the wait of a forwarded command is a halt of the code that
/// issued the command, which takes it as it takes one for a command it issues
/// directly: the handler sees no condition, and its traps for HALT and SYNTAX
/// take nothing; it goes on, and the program's `CALL ON HALT` trap runs after
/// the clause that follows the command. RC is the forward's `-4`. The pause
/// puts the signal inside the wait. The oracle prints the same apart from RC,
/// a number that changes from run to run there.
// spec: class.nativecommandhandler.command.halt
#[test]
fn sigint_during_a_forwarded_command_reaches_the_issuing_code() {
    halts_after(
        "forwardedtaken",
        "call on halt name halted\n\
         x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         say 'a'\naddress system 'sleep 5'\nsay 'rc' rc\nexit\nhalted: say 'halted' sigl\nreturn\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         signal on syntax name stopped\n  signal on halt name stopped\n\
         r = below~command(command, caller)\n  say 'the handler goes on'\n  return r\n\
         stopped:\n  say 'the handler took' condition('c')\n  return 'stopped'\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nthe handler goes on\nrc -4\nhalted 5\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A forwarded command's output, piped back to an embedding's own sinks, is
/// written as it arrives, and what the child writes after a halt ended the
/// wait is written still, to output and error, as a direct command's is
/// (`r[conc.halt.deviation.10]`). The program takes the HALT at the clause
/// that issued the command (`r[class.nativecommandhandler.command.halt]`). The
/// pause puts the signal inside the wait, and the handler's sleep outlasts the
/// child. These bytes are this crate's: the oracle runs no embedding.
#[test]
fn sigint_keeps_what_a_forwarded_command_writes_to_sinks() {
    halts_after(
        "forwardedsinks",
        "signal on halt name stopped\n\
         x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         say 'a'\naddress system 'echo first; sleep 1; echo late; echo later >&2'\nsay 'b' rc\nexit\n\
         stopped:\nsay 'stopped'\ncall syssleep 2\nsay 'end'\nexit\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Sinks,
        &Ended {
            code: Some(0),
            stdout: "a\nfirst\nstopped\nlate\nend\n".to_string(),
            stderr: "later\n".to_string(),
        },
    );
}

/// A halt ending the wait of a forwarded command whose output is redirected
/// leaves the target the lines the command wrote before, as it leaves a
/// direct one's (`r[conc.halt.deviation.12]`). The program takes the HALT at
/// the clause that issued the command, once the target has the lines. These
/// bytes are this crate's: the oracle raises 98.923 (DEVIATIONS entry 12).
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_forwarded_redirected_command_wrote() {
    halts_after(
        "forwardedredirect",
        "x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         signal on halt name stopped\ns.0 = 5; s.1 = 'old'\nsay 'a'\n\
         address system 'echo first; sleep 5; echo late' with output stem s.\n\
         say 'not halted'\nexit\nstopped: say 'b' rc s.0 s.1\nexit\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4 1 first\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As above, with no HALT trap in the program: the target keeps the lines the
/// command wrote before the halt, and then the HALT is raised at the clause
/// that sent the command, untrapped, so it is `4.1` there, which the program's
/// SYNTAX trap takes. The pause puts the signal inside the wait. These bytes
/// are this crate's, as above.
// spec: instr.address.with.ended
#[test]
fn sigint_keeps_what_a_forwarded_command_wrote_when_the_halt_is_untrapped() {
    halts_after(
        "forwardedraises",
        "x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         signal on syntax name stopped\n\
         s.0 = 5; s.1 = 'old'\nsay 'a'\n\
         address system 'echo first; sleep 5; echo late' with output stem s.\n\
         say 'b' rc\nexit\n\
         stopped:\nsay 'stopped' condition('o')~code s.0 s.1\nexit\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped 4.1 1 first\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt ends the wait of a forwarded command that writes more often than
/// the wait looks for a halt between pieces: each piece taken is a look. The
/// child writes until the pipe is closed, so a halt the wait missed leaves
/// the program running. The bytes are this crate's, as in the test above.
// spec: conc.halt.deviation.12
#[test]
fn sigint_ends_the_wait_of_a_forwarded_command_that_keeps_writing() {
    halts_after(
        "forwardedchatty",
        "x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         signal on halt name stopped\nsay 'a'\n\
         address system 'while :; do echo x; sleep 0.001; done' with output stem s.\n\
         say 'not halted'\nexit\nstopped: say 'b' rc (s.0 > 0) (s.1 == 'x')\nexit\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4 1 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A listening socket with nothing to accept, for the `rxsock` witnesses
/// below; `n.` is its address.
const LISTENING: &str = "s = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
     a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'\n\
     call SockBind s, 'a.'\ncall SockListen s, 1\ncall SockGetSockName s, 'n.'\n";

/// A halt ends an `rxsock` accept that is waiting for a connection, as the
/// oracle's: the wait, off the baton, is cancelled and the halt raised at
/// once.
#[test]
fn sigint_ends_a_socket_accept() {
    halts(
        "accept",
        &format!(
            "{LISTENING}say 'ready'\nc = SockAccept(s)\nsay 'after' c\n\
             ::requires 'rxsock' LIBRARY\n"
        ),
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     7 *-* c = SockAccept(s)\n\
                     Error 4 running PROGRAM line 7:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// As [`sigint_ends_a_socket_accept`], for a receive on a connected socket
/// no data arrives on.
#[test]
fn sigint_ends_a_socket_receive() {
    halts(
        "receive",
        &format!(
            "{LISTENING}c = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
             call SockConnect c, 'n.'\nsay 'ready'\nr = SockRecv(c, 'd', 10)\nsay 'after' r\n\
             ::requires 'rxsock' LIBRARY\n"
        ),
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     9 *-* r = SockRecv(c, 'd', 10)\n\
                     Error 4 running PROGRAM line 9:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// Ctrl-C at a terminal signals the process group: the child dies of it, and
/// the script halts rather than running its next command.
#[test]
fn ctrl_c_halts_a_script_running_commands() {
    halts_at_once(
        "group",
        "say 'a'\naddress system 'sleep 2'\nsay 'b' rc\naddress system 'sleep 2'\nsay 'c' rc\n",
        "a\n",
        "INT",
        Launch::Group,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "     2 *-* address system 'sleep 2'\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A command that is the program's last clause still takes the halt.
#[test]
fn sigint_halts_a_last_clause_command() {
    halts(
        "lastcommand",
        "say 'a'\naddress system 'sleep 5'\n",
        "a\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "     2 *-* address system 'sleep 5'\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// An abandoned command answers `RC` -4 and its clause ends; the oracle's
/// reads `waitpid`'s unset status, which varies from run to run, and runs
/// the same clauses. DEVIATIONS entry 10.
#[test]
fn call_on_halt_sees_an_abandoned_command() {
    halts(
        "commandtrap",
        "call on halt name h\nsay 'a'\naddress system 'sleep 5'\nsay 'b' rc\nexit\n\
         h: say 'halted' sigl; return\n",
        "a\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4\nhalted 4\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt pending when a `SIGNAL ON SYNTAX` trap takes the clause's error is
/// raised at the label's clause: untrapped it reports that clause, and a
/// `SIGNAL ON HALT` handler sees it as `SIGL`, with the SYNTAX trap's `RC`.
/// The oracle's bytes, measured.
#[test]
fn sigint_pending_at_a_syntax_trap_is_raised_at_the_label() {
    halts(
        "syntaxlabel",
        "signal on syntax name raised\nsay 'ready'\nx = SysSleep(5) + 'a'\nraised:\n\
         say 'trapped' condition('c')\nexit\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     4 *-* raised:\n\
                     Error 4 running PROGRAM line 4:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
    halts(
        "syntaxlabelhalt",
        "signal on halt\nsignal on syntax name raised\nsay 'ready'\nx = SysSleep(5) + 'a'\n\
         raised:\nsay 'trapped' condition('c')\nexit\nhalt: say 'HALT' rc sigl\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nHALT 41 5\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A long builtin in a short loop: the halt is served when the builtin
/// returns, not at the clause count's next check.
#[test]
fn sigint_halts_after_a_long_builtin() {
    halts_within(
        prompt_after_a_long_clause(),
        "builtin",
        "do i = 1 to 30\n  n = countstr('ab', copies('ab', 30000000))\nend\nsay 'done'\n",
        "",
        &[Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: String::new(),
            stderr: expand(
                "     2 *-*   n = countstr('ab', copies('ab', 30000000))\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The traceback of a halt that interrupted a read through the `.INPUT`
/// monitor.
fn monitor_halted(clause: &str) -> Ended {
    Ended {
        code: Some(252),
        stdout: "ready\n".to_string(),
        stderr: expand(&format!(
            "     N *-* <no source>\n\
             \x20    2 *-* {clause}\n\
             Error 4 running REXX line N:  ⟨4⟩\n\
             Error 4.1:  ⟨4.1¦HALT⟩\n"
        )),
    }
}

/// A halt while `SysGetKey` waits on a terminal ends the wait: the clause
/// answers the null string and takes the halt, and the terminal's settings
/// are those from before the call (`r[util.sysgetkey.halt]`).
// spec: util.sysgetkey.halt
#[cfg(target_os = "linux")]
#[test]
fn a_halt_ends_a_sysgetkey_on_a_terminal() {
    let source = "signal on halt name interrupted\n\
        before = settings()\n\
        say 'ready'\n\
        key = 'old'\n\
        key = SysGetKey('NOECHO')\n\
        say 'key' c2x(key)\n\
        exit\n\
        interrupted: say 'HALT' sigl '['key']' (settings() = before)\n\
        exit\n\
        settings: procedure\n\
        address system 'stty -a </dev/tty' with output stem s.\n\
        all = ''\n\
        do i = 1 to s.0; all = all s.i; end\n\
        return all\n";
    halts(
        "getkey",
        source,
        "ready\n",
        "INT",
        Launch::Terminal,
        &Ended {
            code: Some(0),
            stdout: "ready\nHALT 5 [] 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// While `SysGetKey` waits on a terminal in two activities, main runs. A
/// message's `halt` ends one of the waits and a signal the other, and the
/// terminal has its settings back once both have ended.
// spec: util.sysgetkey.terminal
// spec: util.sysgetkey.halt
#[cfg(target_os = "linux")]
#[test]
fn halts_end_two_sysgetkeys_on_a_terminal() {
    let source = "signal on halt\n\
        before = settings()\n\
        .local~begun = 0\n\
        k = .keys~new\n\
        a = k~start('wait')\n\
        b = k~start('wait')\n\
        do while .local~begun < 2; call SysSleep 0.01; end; call SysSleep 0.2\n\
        say 'waiting' (settings() \\= before) a~completed b~completed\n\
        a~halt\n\
        say 'first' a~result (settings() \\= before) b~completed\n\
        say 'ready'\n\
        r = b~result\n\
        say 'not halted'\n\
        exit\n\
        halt: say 'second' r (settings() = before)\n\
        exit\n\
        settings: procedure\n\
        address system 'stty -a </dev/tty' with output stem s.\n\
        all = ''\n\
        do i = 1 to s.0; all = all s.i; end\n\
        return all\n\
        ::class keys\n\
        ::method wait unguarded\n\
        \x20 signal on halt\n\
        \x20 .local~begun += 1\n\
        \x20 key = 'old'\n\
        \x20 key = SysGetKey('NOECHO')\n\
        \x20 return 'key'\n\
        halt: return '['key']'\n";
    halts(
        "getkeys",
        source,
        "ready\n",
        "INT",
        Launch::Terminal,
        &Ended {
            code: Some(0),
            stdout: "waiting 1 0 0\nfirst [] 1 0\nready\nsecond [] 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A program that a refusal ends while another of its activities waits in
/// `SysGetKey` gives the terminal its settings back.
// spec: util.sysgetkey.terminal
#[cfg(target_os = "linux")]
#[test]
fn a_program_that_ends_in_a_sysgetkey_restores_the_terminal() {
    let rexx = env!("CARGO_BIN_EXE_rexx");
    let source = format!(
        "before = settings()\n\
        call lineout 'refused.rex', \".k~new~start('wait'); do until .local~begun = 1; call SysSleep 0.01; end; call SysSleep 0.2\"\n\
        call lineout 'refused.rex', \"'a'~objectName = 'x'\"\n\
        call lineout 'refused.rex', '::class k; ::method wait; .local~begun = 1; return SysGetKey()'\n\
        call lineout 'refused.rex'\n\
        address system '{rexx} refused.rex 2>/dev/null'\n\
        say 'ended' rc (settings() = before)\n\
        say 'ready'\n\
        call SysSleep 9\n\
        exit\n\
        settings: procedure\n\
        address system 'stty -a </dev/tty' with output stem s.\n\
        all = ''\n\
        do i = 1 to s.0; all = all s.i; end\n\
        return all\n"
    );
    halts(
        "getkeyend",
        &source,
        "ready\n",
        "INT",
        Launch::Terminal,
        &Ended {
            code: Some(252),
            stdout: "ended 120 1\nready\n".to_string(),
            stderr: expand(
                "     9 *-* call SysSleep 9\n\
                     Error 4 running PROGRAM line 9:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A signal ends a `SysWait` and a `SysFileCopy` from and to a named pipe in
/// every activity, also in those that a message started, where the oracle ends
/// the main activity's alone (Deviation 10).
// spec: util.syswait.deviation.10
// spec: util.sysfilecopy.deviation.10
#[test]
fn sigint_ends_a_syswait_and_the_copies_of_pipes() {
    let source = "signal on halt\n\
        address system 'mkfifo f g; echo x > t'\n\
        .local~begun = 0\n\
        .w~new~start('command')\n\
        do until SysFileExists('there'); call SysSleep 0.01; end\n\
        waits = .w~new~start('waits')\n\
        from = .w~new~start('copies', 'f', 'u')\n\
        to = .w~new~start('copies', 't', 'g')\n\
        do while .local~begun < 3; call SysSleep 0.01; end; call SysSleep 0.2\n\
        say 'ready'\n\
        r = 'none'\n\
        r = SysWait()\n\
        say 'not halted'\n\
        exit\n\
        halt: say r '/' waits~result '/' from~result '/' to~result\n\
        exit\n\
        ::class w\n\
        ::method command\n\
        \x20 signal on halt\n\
        \x20 address system ': > there; exec sleep 4 >/dev/null 2>&1'\n\
        halt: return\n\
        ::method waits\n\
        \x20 signal on halt\n\
        \x20 .local~begun += 1\n\
        \x20 r = 'none'\n\
        \x20 r = SysWait()\n\
        halt: return r\n\
        ::method copies\n\
        \x20 use arg from, to\n\
        \x20 signal on halt\n\
        \x20 .local~begun += 1\n\
        \x20 r = 'none'\n\
        \x20 r = SysFileCopy(from, to)\n\
        halt: return r\n";
    halts(
        "syswait",
        source,
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\n-1 / -1 / 4 / 4\n".to_string(),
            stderr: String::new(),
        },
    );
}

#[test]
fn sigint_ends_a_parse_pull() {
    halts(
        "pull",
        "say 'ready'\nparse pull v\nsay 'v=['v']'\n",
        "ready\n",
        "INT",
        Launch::Reading,
        &monitor_halted("parse pull v"),
    );
}

#[test]
fn sigint_ends_a_linein() {
    halts(
        "linein",
        "say 'ready'\nv = linein()\nsay 'v=['v']'\n",
        "ready\n",
        "INT",
        Launch::Reading,
        &monitor_halted("v = linein()"),
    );
}

#[test]
fn sigint_ends_a_charin() {
    halts(
        "charin",
        "say 'ready'\nv = charin()\nsay 'v=['v']'\n",
        "ready\n",
        "INT",
        Launch::Reading,
        &monitor_halted("v = charin()"),
    );
}

/// A read straight from `.STDIN` runs in no monitor frame.
#[test]
fn sigint_ends_a_stdin_linein() {
    halts(
        "stdin",
        "say 'ready'\nv = .stdin~linein\nsay 'v=['v']'\n",
        "ready\n",
        "INT",
        Launch::Reading,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     2 *-* v = .stdin~linein\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The interrupted read answers the null string, the caller's `CALL ON
/// HALT` handler runs before the next clause, and the counts answer `0`.
#[test]
fn call_on_halt_sees_an_interrupted_read() {
    halts(
        "pulltrap",
        "call on halt name h\nsay 'ready'\nv = linein()\nsay 'v=['v']' chars() lines()\nexit\n\
         h: say 'halted' sigl; return\n",
        "ready\n",
        "INT",
        Launch::Reading,
        &Ended {
            code: Some(0),
            stdout: "ready\nhalted 3\nv=[] 0 0\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// The halt withdraws main's untimed `SysWaitEventSem`, which answers `0` as
/// the oracle's interrupted wait does, and main takes 4.1 there; the
/// started activity is woken from its sleep and takes its own.
#[test]
fn sigint_ends_a_semaphore_wait() {
    halts(
        "semaphore",
        "o = .w~new\no~start('w')\nsay 'ready'\nh = SysCreateEventSem()\n\
         rc = SysWaitEventSem(h)\nsay 'after' rc\nexit\n\
         ::class w\n::method w\n  call SysSleep 10\n  say 'w after'\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "ready\n".to_string(),
            stderr: expand(
                "     5 *-* rc = SysWaitEventSem(h)\n\
                     Error 4 running PROGRAM line 5:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n\
                     \x20   10 *-* call SysSleep 10\n\
                     Error 4 running PROGRAM line 10:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The halt ends main's wait for a line of the session queue, made at its root
/// or pinned inside a comparator, while a started activity sleeps; the activity
/// is woken from its sleep and takes its own.
#[test]
fn sigint_ends_a_queue_wait() {
    for (wait, traceback, line) in [
        ("x = .rexxqueue~new~lineIn", "", 4),
        (
            ".array~of(1, 2)~sortWith(.comparing~new)",
            "    13 *-* x = .rexxqueue~new~lineIn\n\
             \x20      *-* ⟨101.20¦SORTWITH¦Array⟩\n",
            13,
        ),
    ] {
        halts(
            "queue",
            &format!(
                "o = .w~new\no~start('w')\nsay 'ready'\n{wait}\nsay 'after'\nexit\n\
                 ::class w\n::method w\n  call SysSleep 10\n  say 'w after'\n\
                 ::class comparing\n::method compare\n  x = .rexxqueue~new~lineIn\n\
                 \x20 return -1\n"
            ),
            "ready\n",
            "INT",
            Launch::Plain,
            &Ended {
                code: Some(252),
                stdout: "ready\n".to_string(),
                stderr: expand(&format!(
                    "{traceback}     4 *-* {wait}\n\
                     Error 4 running PROGRAM line {line}:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n\
                     \x20    9 *-* call SysSleep 10\n\
                     Error 4 running PROGRAM line 9:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n"
                ))
                .to_string(),
            },
        );
    }
}

/// Ctrl-C at a redirected command kills the child, and the halt ends the
/// wait. The oracle's pipe read returns `EINTR` and it raises 98.923
/// "Interrupted system call" instead. DEVIATIONS entry 12.
// spec: conc.halt.deviation.12
#[test]
fn ctrl_c_halts_a_redirected_command() {
    halts_at_once(
        "redirected",
        "say 'a'\naddress system 'sleep 2' with output stem o.\nsay 'b' rc\n\
         address system 'sleep 2'\nsay 'c' rc\n",
        "",
        "INT",
        Launch::Group,
        &Ended {
            code: Some(252),
            stdout: "a\n".to_string(),
            stderr: expand(
                "     2 *-* address system 'sleep 2' with output stem o.\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A halt abandons a redirected command's wait as it does an unredirected
/// one's, `RC` -4, and the target keeps the lines the command had already
/// written. These bytes are this crate's: the oracle's pipe read returns
/// `EINTR` and it raises 98.923 (DEVIATIONS entries 10 and 12).
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_redirected_command_wrote() {
    halts_after(
        "redirectedtrap",
        "call on halt name h\ns.0 = 5; s.1 = 'old'\nsay 'a'\n\
         address system 'echo first; sleep 5; echo late' with output stem s.\n\
         say 'b' rc s.0 s.1\nexit\nh: say 'halted' sigl; return\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4 1 first\nhalted 5\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As above, with the error redirected too: each target keeps the lines
/// the command wrote to it before the halt. The bytes are this crate's, as
/// above.
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_redirected_command_wrote_to_both_stems() {
    halts_after(
        "redirectedboth",
        "signal on halt name stopped\ns.0 = 5; e.0 = 5; e.1 = 'old'\nsay 'a'\n\
         address system 'echo first; echo bad >&2; sleep 5; echo late; echo worse >&2' \
         with output stem s. error stem e.\n\
         exit\nstopped: say 'stopped' rc s.0 s.1 e.0 e.1\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped -4 1 first 1 bad\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt that comes after the command wrote to its error and before it
/// wrote any output leaves the error array that line and the output array
/// none. The bytes are this crate's, as above.
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_redirected_command_wrote_to_its_error_array() {
    halts_after(
        "redirectederrarray",
        "signal on halt name stopped\no = .array~new; e = .array~new\nsay 'a'\n\
         address system 'echo bad >&2; sleep 5; echo late; echo worse >&2' \
         with output using (o) error using (e)\n\
         exit\nstopped: say 'stopped' rc o~items e~items e[1]\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped -4 0 1 bad\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As above, with the error going to a stream: the file holds the line the
/// command wrote to its error before the halt. The bytes are this crate's,
/// as above.
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_redirected_command_wrote_to_its_error_stream() {
    halts_after(
        "redirectederrstream",
        "signal on halt name stopped\ncall SysFileDelete 'err.txt'\nsay 'a'\n\
         address system 'echo bad >&2; sleep 5; echo worse >&2' with error stream 'err.txt'\n\
         exit\nstopped: call stream 'err.txt', 'c', 'close'\n\
         say 'stopped' rc linein('err.txt') lines('err.txt')\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nstopped -4 bad 0\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As [`sigint_keeps_what_a_forwarded_redirected_command_wrote`], with the
/// error redirected too: each target keeps the lines the forwarded command
/// wrote to it before the halt. The bytes are this crate's, as above.
// spec: conc.halt.deviation.12
#[test]
fn sigint_keeps_what_a_forwarded_redirected_command_wrote_to_both_stems() {
    halts_after(
        "forwardedboth",
        "x = .commandhandler~register('system', .fwd~new(.commandhandler~handler('system')))\n\
         signal on halt name stopped\nsay 'a'\n\
         address system 'echo first; echo bad >&2; sleep 5; echo late; echo worse >&2' \
         with output stem s. error stem e.\n\
         say 'not halted'\nexit\nstopped: say 'b' rc s.0 s.1 e.0 e.1\nexit\n\
         ::class fwd inherit CommandHandler\n::method init\n  expose below\n  use arg below\n\
         ::method command\n  expose below\n  use arg command, caller\n\
         return below~command(command, caller)\n",
        "a\n",
        &[Step::Pause(Duration::from_millis(500)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4 1 first 1 bad\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt ending a wait whose target raised answers as Deviation 12
/// licenses: 4.1 at the clause, so the `SIGNAL ON HALT` handler runs and the
/// target's 42.3 is dropped. These bytes are this crate's; the oracle raises
/// 98.923.
// spec: conc.halt.deviation.12
#[test]
fn sigint_drops_a_condition_a_redirected_target_raised() {
    halts_after(
        "redirectedraise",
        "signal on halt\n\
         address system 'echo a; sleep 5; echo b' with output using (.Bad~new)\n\
         say 'after' rc\nexit\nhalt: say 'HALT handler rc' rc 'line' sigl; exit 0\n\
         ::class Bad subclass OutputStream\n::method lineout\n  use arg l\n\
           say 'O:'l\n  if l == 'a' then return 1 / 0\n  return 0\n",
        "O:a\n",
        &[Step::Pause(Duration::from_millis(300)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "O:a\nHALT handler rc -4 line 2\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt arriving while a target's method waits on a redirected command of
/// its own ends that wait alone: its 4.1 leaves the method as SYNTAX, the
/// outer command runs on and still offers its later line, and the condition
/// is raised at the outer clause once its child has ended. The oracle's own
/// shape, with 4.1 where it raises 98.923 (DEVIATIONS entry 12).
// spec: conc.halt.deviation.12
#[test]
fn sigint_at_a_nested_redirected_command_is_raised_at_the_outer_clause() {
    halts_after(
        "nestedredirect",
        "address system 'echo a; sleep 1.5; echo b' with output using (.Sl~new)\n\
         say 'after' rc\nexit\n\
         ::class Sl subclass OutputStream\n::method lineout\n  use arg l\n\
           if l == 'a' then address system 'sleep 3; echo n' with output stem q.\n\
           say 'O:'l 'inner rc' rc\n  return 0\n",
        "",
        &[Step::Pause(Duration::from_millis(600)), Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: "O:b inner rc RC\n".to_string(),
            stderr: expand("     7 *-*     address system 'sleep 3; echo n' with output stem q.\n\
                     \x20    1 *-* address system 'echo a; sleep 1.5; echo b' with output using (.Sl~new)\n\
                     Error 4 running PROGRAM line 1:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n")
                .to_string(),
        },
    );
}

/// The withdrawn wait answers `0` to a `CALL ON HALT` program, which runs
/// on; the started activity's own halt ends it.
#[test]
fn call_on_halt_sees_a_withdrawn_semaphore_wait() {
    halts(
        "semtrap",
        "call on halt name hh\nh = SysCreateEventSem()\no = .w~new\no~start('w')\n\
         say 'ready'\nr = SysWaitEventSem(h)\nsay 'after' r\nexit\n\
         hh: say 'halted' sigl; return\n\
         ::class w\n::method w\n  call SysSleep 3\n  say 'w after'\n",
        "ready\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nafter 0\nhalted 7\n".to_string(),
            stderr: expand(
                "    12 *-* call SysSleep 3\n\
                     Error 4 running PROGRAM line 12:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// The abandoned child's end, posted later, ends nothing: the next command
/// runs to its own end.
#[test]
fn an_abandoned_command_ends_no_later_one() {
    halts(
        "commandnext",
        "call on halt name h\nsay 'a'\naddress system 'sleep 1'\nsay 'b' rc\n\
         address system 'sleep 2; echo x'\nsay 'c' rc\nexit\n\
         h: say 'halted' sigl; return\n",
        "a\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nb -4\nhalted 4\nx\nc 0\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// Another activity's busy loop holds the baton past main's timed waits'
/// deadlines; the halt that ends main's loop leaves it ready once, so the
/// later sleep runs its whole second.
#[test]
fn a_halt_leaves_a_deadline_woken_wait_ready_once_for_a_sleep() {
    halts(
        "readyonce_sleep",
        "call on halt name h\ns = .eventsemaphore~new\no = .w~new\no~start('w')\nsay 'ready'\n\
         halted = 0\ndo until halted\n  r = s~wait(0.001)\nend\ncall time 'R'\ncall SysSleep 1\n\
         say 'slept' (time('E') >= 0.9)\nexit\nh: halted = 1; return\n\
         ::class w\n::method w\n  call on halt name wh\n  call time 'R'\n  do forever\n\
         \x20   if time('E') >= 2 then leave\n  end\n  return\nwh: return\n",
        "",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nslept 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// As [`a_halt_leaves_a_deadline_woken_wait_ready_once_for_a_sleep`], with
/// an untimed wait that only the busy activity's post ends.
#[test]
fn a_halt_leaves_a_deadline_woken_wait_ready_once_for_a_wait() {
    halts(
        "readyonce_wait",
        "call on halt name h\ns = .eventsemaphore~new\nt = .eventsemaphore~new\no = .w~new\n\
         o~start('w', t)\nsay 'ready'\nhalted = 0\ndo until halted\n  r = s~wait(0.001)\nend\n\
         call time 'R'\nr2 = t~wait\nsay 'waited' r2 (time('E') >= 0.5)\nexit\n\
         h: halted = 1; return\n\
         ::class w\n::method w\n  use arg t\n  call on halt name wh\n  call time 'R'\n\
         \x20 do forever\n    if time('E') >= 2 then leave\n  end\n  t~post\n  return\n\
         wh: return\n",
        "",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nwaited 1 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A long native method in a short loop: the halt is served when the method
/// returns.
#[test]
fn sigint_halts_after_a_long_method() {
    halts_within(
        prompt_after_a_long_clause(),
        "method",
        "do i = 1 to 30\n  n = 'ab'~copies(30000000)~countStr('ab')\nend\nsay 'done'\n",
        "",
        &[Step::Signal("INT")],
        Launch::Plain,
        &Ended {
            code: Some(252),
            stdout: String::new(),
            stderr: expand(
                "     2 *-*   n = 'ab'~copies(30000000)~countStr('ab')\n\
                     Error 4 running PROGRAM line 2:  ⟨4⟩\n\
                     Error 4.1:  ⟨4.1¦HALT⟩\n",
            )
            .to_string(),
        },
    );
}

/// A second signal while the `CALL ON HALT` handler runs is held and runs the
/// handler again once it returns (rexxref, `condtra.xml`, CALL ON), where the
/// oracle's delayed trap drops it.
#[test]
fn a_second_signal_in_a_call_on_halt_handler_runs_it_again() {
    halts_after(
        "secondbusy",
        "call on halt name h\nsay 'ready'\ncall SysSleep 1\nsay 'main after'\nexit\n\
         h:\n  if symbol('n') == 'VAR' then do; say 'h again' sigl; return; end\n  n = 1\n\
         \x20 say 'h in' sigl\n  call time 'R'\n  do forever\n    if time('E') >= 1.5 then leave\n\
         \x20 end\n  say 'h out'\n  return\n",
        "ready\n",
        &[
            Step::Pause(Duration::from_millis(300)),
            Step::Signal("INT"),
            Step::Pause(Duration::from_millis(700)),
            Step::Signal("INT"),
        ],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nmain after\nh in 4\nh out\nh again 4\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A `CALL ON ANY` handler holds its `ANY` trap while it runs, so a second
/// signal is held there too.
#[test]
fn a_second_signal_in_a_call_on_any_handler_runs_it_again() {
    halts_after(
        "secondany",
        "call on any name h\nsay 'ready'\ncall SysSleep 1\nsay 'main after'\nexit\n\
         h:\n  if symbol('n') == 'VAR' then do; say 'h again' sigl; return; end\n  n = 1\n\
         \x20 say 'h in' sigl\n  call time 'R'\n  do forever\n    if time('E') >= 1.5 then leave\n\
         \x20 end\n  say 'h out'\n  return\n",
        "ready\n",
        &[
            Step::Pause(Duration::from_millis(300)),
            Step::Signal("INT"),
            Step::Pause(Duration::from_millis(700)),
            Step::Signal("INT"),
        ],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nmain after\nh in 4\nh out\nh again 4\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// A halt during a read of standard input reaches a started activity, which
/// has run during the read, as on the oracle (`conc.activities.stdin`).
// spec: conc.activities.stdin
#[test]
fn a_halt_during_a_read_reaches_an_activity_that_runs_meanwhile() {
    halts_after(
        "readhalt",
        "call on halt name mh\no = .w~new; m = o~start('go')\nparse pull v\n\
         say 'main [' || v || ']'\nm~result\nsay 'end'\nexit\nmh: say 'mh'; return\n\
         ::class w\n::method go\n  call on halt name wh\n  address system 'exit 3'\n  say 'w' rc\n\
         \x20 call time 'R'\n  do forever; if time('E') >= 2 then leave; end\n  return\n\
         wh: say 'wh' rc; return\n",
        "",
        &[
            Step::Signal("INT"),
            Step::Pause(Duration::from_millis(1000)),
            Step::Write("hi\n"),
        ],
        Launch::Reading,
        &Ended {
            code: Some(0),
            stdout: "w 3\nwh 3\nmh\nmain []\nend\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// The second signal ends the handler's own sleep, which answers EINTR, and
/// its HALT, held, runs the handler again once it returns.
#[test]
fn a_second_signal_ends_a_handlers_sleep() {
    halts_after(
        "secondsleep",
        "call on halt name h\nsay 'ready'\ncall SysSleep 1\nsay 'main after'\nexit\n\
         h:\n  say 'h in' sigl\n  r = SysSleep(1.5)\n  say 'h out' r\n  return\n",
        "ready\n",
        &[
            Step::Pause(Duration::from_millis(300)),
            Step::Signal("INT"),
            Step::Pause(Duration::from_millis(700)),
            Step::Signal("INT"),
        ],
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "ready\nmain after\nh in 4\nh out 4\nh in 4\nh out 0\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// The abandoned child outlives the next command; its later end ends
/// nothing, and the next command answers its own RC at its own end. The
/// oracle's `first` RC is unset; this program does not print it.
#[test]
fn an_abandoned_command_ends_no_shorter_later_one() {
    halts(
        "commandtoken",
        "call on halt name h\nsay 'a'\naddress system 'sleep 3; exit 7'\nsay 'first'\n\
         call time 'R'\naddress system 'sleep 0.3'\nsay 'second' rc (time('E') < 1)\nexit\n\
         h: say 'halted' sigl; return\n",
        "a\n",
        "INT",
        Launch::Plain,
        &Ended {
            code: Some(0),
            stdout: "a\nfirst\nhalted 4\nsecond 0 1\n".to_string(),
            stderr: String::new(),
        },
    );
}

/// The chunk a halted read was waiting for is kept for the next read, and
/// the counts answer again once a read has. The oracle's second read answers
/// the null string: it loses `one` (DEVIATIONS entry 10); the rest is its.
#[test]
fn a_halted_read_loses_no_input() {
    halts_after(
        "readafter",
        "call on halt name h\nsay 'ready'\nparse pull v\nsay 'v=['v']'\nparse pull v\n\
         say 'v=['v']'\nv = linein()\nsay 'v=['v']'\nv = charin(,,3)\nsay 'v=['v']'\n\
         say lines() chars()\nv = linein()\nsay 'v=['v']'\nv = linein()\nsay 'v=['v']'\nexit\n\
         h: say 'halted' sigl; return\n",
        "ready\n",
        &[
            Step::Pause(Duration::from_millis(300)),
            Step::Signal("INT"),
            Step::Pause(Duration::from_millis(500)),
            Step::Write("one\ntwo\nthree\nfour\n"),
        ],
        Launch::Reading,
        &Ended {
            code: Some(0),
            stdout: "ready\nhalted 3\nv=[]\nv=[one]\nv=[two]\nv=[thr]\n1 1\nv=[ee]\nv=[four]\n"
                .to_string(),
            stderr: String::new(),
        },
    );
}

/// Process `pid`'s user and system time, in hundredths of a second.
fn cpu_ticks(pid: u32) -> u64 {
    host_process::cpu_centiseconds(pid).expect("the process's CPU time")
}

/// A read of standard input idles while another activity's command end
/// waits to be filed, rather than spinning: measured by the process's CPU
/// time over the wait. The command end is filed once the read ends, so the
/// program ends.
#[test]
fn a_stdin_read_waits_without_spinning() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("signals-spin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join("spin.rex");
    std::fs::write(
        &file,
        "o = .w~new\no~start('w')\ncall SysSleep 0.2\nparse pull v\nsay 'v=['v']'\nexit\n\
         ::class w\n::method w\n  address system 'sleep 1'\n",
    )
    .expect("the probe");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("rexx starts");
    std::thread::sleep(Duration::from_millis(1500));
    let before = cpu_ticks(child.id());
    std::thread::sleep(Duration::from_millis(1000));
    let after = cpu_ticks(child.id());
    {
        use std::io::Write;
        let mut input = child.stdin.take().expect("piped stdin");
        input.write_all(b"hi\n").expect("the write");
    }
    let written = Instant::now();
    while written.elapsed() < END_WAIT && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let ended = !matches!(child.try_wait(), Ok(None));
    if !ended {
        let _ = child.kill();
    }
    let output = child.wait_with_output().expect("rexx ends");
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    assert!(
        ended,
        "rexx still running {END_WAIT:?} after the read's input\n--- stdout\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "v=[hi]\n");
    // USER_HZ is 100: under a tenth of the second the read waited.
    assert!(
        after - before < 10,
        "{} ticks over a 1 s wait",
        after - before
    );
}

/// The other activities run while main waits on a read of standard input, as
/// on the oracle, which prints `w 1` to `w 8` before `main hi`.
// spec: conc.activities.stdin
#[test]
fn other_activities_run_while_main_reads() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("signals-readruns-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join("readruns.rex");
    std::fs::write(
        &file,
        "o = .w~new\no~start('go')\nparse pull v\nsay 'main' v\nexit\n\
         ::class w\n::method go\n  do i = 1 to 8\n    say 'w' i\n    call SysSleep 0.1\n  end\n",
    )
    .expect("the probe");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    std::thread::sleep(Duration::from_millis(1500));
    {
        use std::io::Write;
        let mut input = child.stdin.take().expect("piped stdin");
        input.write_all(b"hi\n").expect("the write");
    }
    let output = child.wait_with_output().expect("rexx ends");
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "w 1\nw 2\nw 3\nw 4\nw 5\nw 6\nw 7\nw 8\nmain hi\n"
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

/// Each thread's blocked halting signals, by thread name. Another process's per-thread signal
/// masks are read from `/proc`, which only Linux has.
#[cfg(target_os = "linux")]
fn halting_blocked(pid: u32) -> Vec<(String, bool)> {
    let mut threads = Vec::new();
    for task in std::fs::read_dir(format!("/proc/{pid}/task")).expect("the threads") {
        let task = task.expect("a thread").path();
        let (Ok(name), Ok(status)) = (
            std::fs::read_to_string(task.join("comm")),
            std::fs::read_to_string(task.join("status")),
        ) else {
            continue;
        };
        let blocked = status
            .lines()
            .find_map(|line| line.strip_prefix("SigBlk:"))
            .map(|mask| u64::from_str_radix(mask.trim(), 16).expect("a hex mask"))
            .expect("a SigBlk line");
        // SIGHUP, SIGINT and SIGTERM: signal n is bit n - 1.
        let halting = 0x4003;
        assert!(blocked & halting == 0 || blocked & halting == halting);
        threads.push((name.trim().to_string(), blocked & halting != 0));
    }
    threads.sort();
    threads
}

/// The halting signals reach only the interpreter's thread and a thread in a
/// command's wait or a read of standard input: measured on each
/// thread while a command runs, after it, and while a read waits. Per-thread signal masks are
/// read from `/proc`, which only Linux has.
#[cfg(target_os = "linux")]
#[test]
fn only_the_interpreter_and_its_waits_take_the_halting_signals() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("signals-masks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the probe directory");
    let file = dir.join("masks.rex");
    std::fs::write(
        &file,
        "address system 'sleep 2'\ncall SysSleep 2\nparse pull v\nsay v\n",
    )
    .expect("the probe");
    let mut child = Command::new("env")
        .arg("--default-signal=INT,TERM,HUP")
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rexx starts");
    let mut seen = Vec::new();
    for _ in 0..3 {
        std::thread::sleep(Duration::from_secs(1));
        let threads = halting_blocked(child.id());
        seen.push(threads);
        std::thread::sleep(Duration::from_secs(1));
    }
    {
        use std::io::Write;
        let mut input = child.stdin.take().expect("piped stdin");
        input.write_all(b"x\n").expect("the write");
    }
    let output = child.wait_with_output().expect("rexx ends");
    std::fs::remove_dir_all(&dir).expect("the probe directory is removed");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "x\n");
    let thread = |name: &str, blocked: bool| (name.to_string(), blocked);
    let run = thread("rexx", true);
    let timer = thread("rexx-timer", true);
    let interp = thread("rexx-interp", false);
    // The command's output and error are this process's own, so its wait
    // reads no pipe and is one thread.
    let waiting = thread("rexx-pool", false);
    let idle = thread("rexx-pool", true);
    // The API connection the command opened, which reads its replies.
    let api = thread("rexx-api", true);
    assert_eq!(
        seen,
        [
            vec![
                run.clone(),
                api.clone(),
                interp.clone(),
                waiting.clone(),
                timer.clone()
            ],
            vec![
                run.clone(),
                api.clone(),
                interp.clone(),
                idle,
                timer.clone()
            ],
            vec![run, api, interp, waiting, timer],
        ]
    );
}

/// A signal ends a `SysSleep` of an activity that `Message~halt` has already asked to halt:
/// the request that message queued, which ended the clause's first sleep and so ends no
/// second one, does not keep the signal's from ending it (`r[conc.halt.deviation.10]`).
/// Before, the second sleep went on for its five seconds.
// spec: conc.halt.deviation.10
#[test]
fn a_signal_ends_a_sleep_that_a_message_halt_left_waiting() {
    let source = "m = .w~new~start('run')\ncall SysSleep 0.3\nm~halt\nsay 'asked'\n\
                  signal on halt\ncall SysSleep 5\nhalt: m~wait\nsay 'ended' m~hasError\n\
                  ::class w\n::method run\n  rc = SysSleep(5) + SysSleep(5)\n";
    let (ended, took) = run_steps(
        "message_halt_then_signal",
        source,
        "asked\n",
        &[Step::Signal("INT")],
        Launch::Plain,
    );
    assert_eq!(
        (ended.code, ended.stdout.as_str()),
        (Some(0), "asked\nended 1\n"),
        "{ended:?}"
    );
    assert!(took < PROMPT, "the sleep took {took:?} to end");
}

/// A Ctrl-C while a program runs under `TRACE R` or `TRACE ?R` is trapped by the program's
/// `SIGNAL ON HALT`. Nearly all of the time goes to writing trace lines and reading the
/// pause's input, both done in code of the interpreter's own written in Rexx, and a halt asked
/// for there was lost, so that the program ran on. Three runs of each, since where the signal
/// lands depends on timing. The sleep after the ready line hands it to the test before the
/// loop starts. With the standard input a pipe that nothing has written yet, the
/// pause waits for its line, so that the signal always comes while it is read; the `TRACE OFF`
/// written after it lets the handler's pause go on.
// spec: conc.halt.deviation.294
#[test]
fn a_signal_under_trace_is_trapped_by_the_program() {
    let signal = [Step::Pause(Duration::from_millis(200)), Step::Signal("INT")];
    let reading = [
        Step::Pause(Duration::from_millis(200)),
        Step::Signal("INT"),
        Step::Pause(Duration::from_millis(300)),
        Step::Write("trace off\n"),
    ];
    for (setting, launch, steps, runs) in [
        ("r", Launch::Plain, &signal[..], 3),
        ("?r", Launch::Plain, &signal[..], 3),
        ("?r", Launch::Reading, &reading[..], 1),
    ] {
        for _ in 0..runs {
            let source = format!(
                "signal on halt\nsay 'go'\ncall syssleep 0.01\ntrace {setting}\n\
                 do i = 1 to 1e9; nop; end\n\
                 exit 0\nhalt: trace n; say 'trapped'\n"
            );
            let (ended, took) = run_steps("trace_halt", &source, "go\n", steps, launch);
            assert_eq!(
                (ended.code, ended.stdout.as_str()),
                (Some(0), "go\ntrapped\n"),
                "trace {setting}: {ended:?}"
            );
            assert!(took < PROMPT, "trace {setting}: the halt took {took:?}");
        }
    }
}

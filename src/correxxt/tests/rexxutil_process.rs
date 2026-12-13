//! `SysWait` and `SysQueryProcess('PGID')` in a process of their own.

use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

/// The address-space limit in KiB each run is under, which `bounded-run -v` sets.
const MEMORY_LIMIT_KIB: &str = "4194304";

/// `SysWait` from the main activity and from two activities started together.
const PROGRAM: &str = "a = .w~new~start('WAIT')\nb = .w~new~start('WAIT')\n\
     say SysWait()\nsay a~result\nsay b~result\n\
     ::class w\n::method wait\n  return SysWait()\n";

/// A command that runs `program` in a directory of its own named for `name`,
/// answering the directory too.
fn rexx(name: &str, program: &str) -> (Command, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("rexx-{name}-{}", std::process::id()));
    std::fs::create_dir(&dir).expect("a fresh fixture directory");
    std::fs::write(dir.join("p.rex"), program).expect("the program written");
    let mut command = Command::new(env!("CARGO_BIN_EXE_rexx"));
    command
        .arg(dir.join("p.rex"))
        .stdin(std::process::Stdio::null());
    (command, dir)
}

/// `SysWait` reaps any child of the process, so running it in a test binary
/// whose other tests start commands would take their children. With no child
/// it answers `-1`, where the oracle answers a status it never set
/// (`corpus/oracle-crashes.txt` entry 45), from the main activity and from
/// two started ones, normally and under the simulation mode.
#[test]
fn sys_wait_with_no_child_answers_minus_one() {
    let run = |mode: Option<&str>| {
        let (mut command, dir) = rexx("sys-wait", PROGRAM);
        if let Some(mode) = mode {
            command.env("REXX_SWITCH_MODE", mode);
        }
        let output = command.output().expect("rexx runs");
        let _ = std::fs::remove_dir_all(&dir);
        output
    };
    let runs = [
        None,
        Some("sim:1"),
        Some("sim:2,uniform:1"),
        Some("sim:3,pct:3,k=4"),
    ]
    .map(|mode| (mode, run(mode)));
    for (mode, output) in runs {
        assert!(
            output.status.success(),
            "{mode:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "-1\n-1\n-1\n",
            "{mode:?}"
        );
    }
}

/// `PGID` is the parent's process group, `getpgid(getppid())`: a child in a
/// group of its own answers this process's group and not its own.
#[test]
fn pgid_is_the_parents_group() {
    let (mut command, dir) = rexx(
        "sys-query-pgid",
        "say SysQueryProcess('PGID') SysQueryProcess('PID')\n",
    );
    let output = command.process_group(0).output().expect("rexx runs");
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&output.stdout);
    let (group, pid) = text.trim().split_once(' ').expect("two words");
    let ours = rustix::process::getpgrp().as_raw_nonzero().get();
    assert_eq!(group, ours.to_string(), "{text}");
    assert_ne!(group, pid, "{text}");
}

/// The command waiter and SysWait may each reap the command's child. Either
/// winner is valid. When SysWait wins, the command's wait answers ECHILD and
/// its return code is minus ECHILD with no FAILURE (Deviation 91).
#[test]
fn competing_child_waiters_accept_either_valid_winner() {
    // The child announces its start and waits until the main activity
    // releases it immediately before SysWait. Only the outer watchdog
    // imposes a deadline.
    // Normal command RC tracing is unrelated to wait ownership.
    let program = "a = .w~new~start('RUN')\n\
        do while SysFileExists('started') = 0 & a~completed = 0\n\
          call SysSleep 0.01\n\
        end\n\
        say 'ready' SysFileExists('started')\n\
        call charout 'release', 'go'\n\
        call charout 'release'\n\
        say 'wait' SysWait()\n\
        say 'cmd' a~result\n\
        ::class w\n\
        ::method run\n\
        trace off\n\
        call on failure name failed\n\
        ': >started || exit 6; while [ ! -f release ]; do sleep 0.01; done; exit 5'\n\
        return 'rc' rc\n\
        failed:\n\
        say 'failure' rc\n\
        return\n";
    let (_, dir) = rexx("sys-wait-race", program);
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", MEMORY_LIMIT_KIB, "-k", "2", "30"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(dir.join("p.rex"))
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("timeout runs rexx");
    let started = dir.join("started").exists();
    let released = dir.join("release").exists();
    std::fs::remove_dir_all(dir).expect("remove race fixture");
    let command_lost = format!("ready 1\nwait 1280\ncmd rc {}\n", -libc::ECHILD);
    assert!(
        output.status.success()
            && output.stderr.is_empty()
            && (output.stdout == command_lost.as_bytes()
                || output.stdout == b"ready 1\nwait -1\ncmd rc 5\n"),
        "waiter race: started={started} released={released} {output:?}"
    );
}

/// While `SIGCHLD` is ignored every command's process is reaped before the
/// command waits for it, so each command answers `-10` and raises ERROR
/// (Deviation 91). The oracle answers 0 with no condition for both commands.
// spec: env.commands.rc.deviation.91
#[test]
fn a_command_whose_process_was_reaped_answers_minus_echild_as_an_error() {
    // SysSignal takes the platform's number, which is 20 on macOS.
    let program = format!(
        "call on error name e\n\
        call SysSignal {}, 'I'\n\
        address system 'true'\n\
        say 'rc' rc\n\
        address system 'exit 3'\n\
        say 'rc' rc\n\
        exit\n\
        e: say 'error' rc; return\n\
        ::requires 'rxunixsys' library\n",
        libc::SIGCHLD
    );
    let (mut command, dir) = rexx("reaped-command", &program);
    let output = command.output().expect("rexx runs");
    let _ = std::fs::remove_dir_all(&dir);
    let minus = -libc::ECHILD;
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("error {minus}\nrc {minus}\nerror {minus}\nrc {minus}\n"),
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// Runs the owned-child fixture after the child is waitable without reaping.
fn waitable_child(mode: &str) -> std::process::Output {
    let (_, dir) = rexx(&format!("sys-wait-owned-{mode}"), "say SysWait()\n");
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", MEMORY_LIMIT_KIB, "-k", "2", "15", "python3"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rexxutil_process/owned_child.py"))
        .arg(mode)
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(dir.join("p.rex"))
        .output()
        .expect("isolated interpreter");
    std::fs::remove_dir_all(dir).expect("remove owned-child fixture");
    output
}

/// Exec keeps the child owned by the isolated interpreter process. SysWait
/// must return its raw status, without racing a command's separate waiter.
#[test]
fn sys_wait_returns_the_raw_status_of_an_owned_child() {
    let output = waitable_child("retained");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"1280\n");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn dropping_a_waitable_popen_consumes_its_child_before_exec() {
    let output = waitable_child("dropped");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"-1\n");
    assert!(output.stderr.is_empty(), "{output:?}");
}

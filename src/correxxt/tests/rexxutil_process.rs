//! `SysWait` and `SysQueryProcess('PGID')` in a process of their own.

mod support;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::process::Command;

use support::rexx_service;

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
/// it answers `-1`, from the main activity and from two started ones,
/// normally and under the simulation mode.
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

/// `PGID` is the process group of the program itself: a child that leads a
/// group of its own answers its own number, and not the group of the process
/// that started it.
#[test]
fn pgid_is_the_programs_own_group() {
    let (mut command, dir) = rexx(
        "sys-query-pgid",
        "say SysQueryProcess('PGID') SysQueryProcess('PID')\n",
    );
    let output = command.process_group(0).output().expect("rexx runs");
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&output.stdout);
    let (group, pid) = text.trim().split_once(' ').expect("two words");
    let ours = rustix::process::getpgrp().as_raw_nonzero().get();
    assert_eq!(group, pid, "{text}");
    assert_ne!(group, ours.to_string(), "{text}");
}

/// The command waiter and SysWait may each reap the command's child. Either
/// winner is valid. When SysWait wins, the command's wait answers ECHILD and
/// its return code is `-1` with no FAILURE (`r[env.commands.rc.reaped]`).
// spec: util.syswait.waiting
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
    let command_lost = b"ready 1\nwait 1280\ncmd rc -1\n";
    assert!(
        output.status.success()
            && output.stderr.is_empty()
            && (output.stdout == command_lost || output.stdout == b"ready 1\nwait -1\ncmd rc 5\n"),
        "waiter race: started={started} released={released} {output:?}"
    );
}

/// While `SIGCHLD` is ignored every command's process is reaped before the
/// command waits for it, so each command answers `-1` and raises ERROR.
// spec: env.commands.rc.reaped
#[test]
fn a_command_whose_process_was_reaped_answers_minus_one_as_an_error() {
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
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "error -1\nrc -1\nerror -1\nrc -1\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// Runs the owned-child fixture after the child is waitable without reaping.
fn waitable_child(mode: &str) -> std::process::Output {
    let (_, dir) = rexx(&format!("sys-wait-owned-{mode}"), "say SysWait()\n");
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-v", MEMORY_LIMIT_KIB, "-k", "2", "15"])
        .arg(env!("CARGO_BIN_EXE_owned-child"))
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
fn a_child_reaped_before_exec_leaves_sys_wait_none_to_wait_for() {
    let output = waitable_child("dropped");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"-1\n");
    assert!(output.stderr.is_empty(), "{output:?}");
}

/// A program that started the API daemon, here by creating a queue, still has
/// no child for `SysWait` to wait for: the daemon is detached, on both
/// interpreters, and `SysWait` answers `-1` at once. Each side runs with a
/// private service, so this run is the one that starts the daemon; for this
/// crate the daemon's lock file in the directory shows that it did.
// spec: util.syswait.no-child
#[test]
fn sys_wait_after_the_api_daemon_started_answers_minus_one() {
    let program = "q = rxqueue('create')\nsay (q <> '') SysWait()\ncall rxqueue 'delete', q\n";
    let (_, dir) = rexx("sys-wait-daemon", program);
    let oracle = rexx_service::oracle_rexx();
    let mut sides = vec![false];
    if oracle.is_file() {
        sides.push(true);
    }
    for on_oracle in sides {
        let service = rexx_service::service(on_oracle);
        let rexx = if on_oracle {
            oracle.as_path()
        } else {
            rexx_service::own_rexx()
        };
        let mut command =
            rexx_service::with_service(rexx_service::bounded(rexx), on_oracle, service.dir());
        let output = command
            .arg(dir.join("p.rex"))
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("rexx runs");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1 -1\n",
            "oracle {on_oracle}: {output:?}"
        );
        assert!(output.status.success(), "oracle {on_oracle}: {output:?}");
        if !on_oracle {
            let started = std::fs::read_dir(service.dir())
                .expect("the service directory")
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "lock"));
            assert!(
                started,
                "the run started no daemon in {}",
                service.dir().display()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a program wrote before `SysFork`, to standard output and to a stream it has open, is
/// written once, though both processes go on with the same buffers. The child runs commands and
/// timers of its own, and queues lines for its parent.
// spec: util.sysfork.answer util.sysfork.streams.deviation.318
#[test]
fn a_forked_child_shares_its_parents_streams_and_queue() {
    let program = "file = .stream~new('lines')\nopened = file~open('write replace')\n\
        file~lineout('before')\nsay 'before'\n\
        if SysFork() = 0 then do\n\
        file~lineout('child')\nfile~close\n\
        address system 'echo command'\n\
        alarm = .Alarm~new(0.05, .message~new(.child, 'rings'))\n\
        call SysSleep 0.2\n\
        queue 'line'\nexit 1\nend\n\
        ended = SysWait() / 256\n\
        file~lineout('parent')\nfile~close\n\
        say 'ended' ended queued()\nparse pull line\nsay line\n\
        do while lines('lines') > 0\nsay linein('lines')\nend\n\
        ::class child\n::method rings class\nsay 'alarm'\n";
    let (_, dir) = rexx("fork-shares", program);
    let service = rexx_service::service(false);
    let output = rexx_service::with_service(
        rexx_service::bounded(rexx_service::own_rexx()),
        false,
        service.dir(),
    )
    .arg(dir.join("p.rex"))
    .current_dir(&dir)
    .stdin(std::process::Stdio::null())
    .output()
    .expect("rexx runs");
    std::fs::remove_dir_all(&dir).expect("remove the fixture");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\ncommand\nalarm\nended 1 1\nline\nbefore\nchild\nparent\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// A process forks while the end of another activity's socket wait waits to be taken up: it is
/// the parent's alone. The end comes while SysFileSearch reads a FIFO, which lets no other activity
/// run.
// spec: util.sysfork.child.deviation.42
#[test]
fn a_forked_child_leaves_what_another_activity_waits_for_to_its_parent() {
    let program = "address system 'mkfifo f'\n\
        if SysFork() = 0 then do\ncall SysSleep 1.4\ncall lineout 'f', 'x'\nexit 1\nend\n\
        wait = .worker~new~start('selects')\n\
        call SysSleep 0.05\n\
        call SysFileSearch 'x', 'f', 'found.'\n\
        parse value found.0 SysFork() with found pid .\n\
        if pid = 0 then do\n\
        say 'child' .worker~new~start('selects')~result\nexit 2\nend\n\
        say 'parent' found (SysWait() + SysWait()) / 256 wait~result\n\
        ::requires 'rxsock' library\n\
        ::class worker\n::method selects\n\
        read.1 = SockSocket('AF_INET', 'SOCK_STREAM', 0)\n\
        read.0 = 1\ncall SockListen read.1, 1\n\
        return SockSelect('read.', , , 1)\n";
    let (mut command, dir) = rexx("fork-pending", program);
    let output = command.current_dir(&dir).output().expect("rexx runs");
    std::fs::remove_dir_all(&dir).expect("remove the fixture");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "child 0\nparent 1 3 0\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// A process forks while another activity copies a FIFO on a thread of the pool: the child, which
/// lacks that thread, ends with its status, and the parent's copy goes on.
// spec: util.sysfork.child.deviation.42
#[test]
fn a_forked_child_leaves_a_copy_that_waits_to_its_parent() {
    let program = "address system 'mkfifo f'\n\
        copy = .worker~new~start('copies')\n\
        call SysSleep 0.2\n\
        if SysFork() = 0 then exit 3\n\
        say SysWait() / 256 copy~completed\n\
        address system 'echo text > f'\n\
        say copy~result linein('t')\n\
        ::class worker\n::method copies\nreturn SysFileCopy('f', 't')\n";
    let (mut command, dir) = rexx("fork-copies", program);
    let output = command.current_dir(&dir).output().expect("rexx runs");
    std::fs::remove_dir_all(&dir).expect("remove the fixture");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3 0\n0 text\n",
        "{output:?}"
    );
    assert!(output.status.success(), "{output:?}");
}

/// A process forks while another activity reads standard input: the child, which lacks the thread
/// that reads, reads for itself. Either process gets the one line, and the other the end.
// spec: util.sysfork.child.deviation.42
#[test]
fn a_forked_child_reads_the_input_that_another_activity_waits_for() {
    let program = "reader = .worker~new~start('reads')\n\
        call SysSleep 0.1\n\
        if SysFork() = 0 then do\n\
        say 'forked'\n.output~flush\n\
        exit length(linein())\nend\n\
        say SysWait() / 256 + length(reader~result)\n\
        ::class worker\n::method reads\nreturn linein()\n";
    let (_, dir) = rexx("fork-reads", program);
    let mut child = rexx_service::bounded(rexx_service::own_rexx())
        .arg(dir.join("p.rex"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("rexx runs");
    let mut answers = BufReader::new(child.stdout.take().expect("its output"));
    let mut answer = String::new();
    answers.read_line(&mut answer).expect("the child has begun");
    let mut input = child.stdin.take().expect("its input");
    input.write_all(b"line\n").expect("a line for either");
    drop(input);
    answers.read_to_string(&mut answer).expect("both end");
    let status = child.wait().expect("rexx ends");
    std::fs::remove_dir_all(&dir).expect("remove the fixture");
    assert_eq!(answer, "forked\n4\n");
    assert!(status.success(), "{status}");
}

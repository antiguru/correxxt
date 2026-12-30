use std::os::fd::{AsFd as _, OwnedFd};
use std::time::Duration;

use rustix::termios::LocalModes;

use super::{Key, Terminal, key_text, read_key};

/// A pseudo-terminal: its controlling side and the terminal a program reads.
fn pseudo_terminal() -> (OwnedFd, OwnedFd) {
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

/// What the terminal echoed to its controlling side, waiting at most a
/// moment for it.
fn echoed(controller: &OwnedFd) -> Vec<u8> {
    use rustix::event::{PollFd, PollFlags, Timespec};
    let mut fds = [PollFd::new(controller, PollFlags::IN)];
    let wait = Timespec {
        tv_sec: 0,
        tv_nsec: 200_000_000,
    };
    if rustix::event::poll(&mut fds, Some(&wait)).unwrap_or(0) == 0 {
        return Vec::new();
    }
    let mut buffer = [0u8; 16];
    let read = rustix::io::read(controller, &mut buffer).unwrap_or(0);
    buffer[..read].to_vec()
}

/// What the waits for a key on one test's terminal share.
fn terminal_of_its_own() -> &'static Terminal {
    Box::leak(Box::new(Terminal::new(correxxt_forks::Order::Leaf, None)))
}

/// Reads a key from the terminal's side with `echo`, after `typed` was typed
/// with no line end, answering the key, the echo and the terminal's local
/// modes after the read. A read still waiting after five seconds fails the
/// test rather than hanging it.
fn key_typed(typed: &[u8], echo: bool) -> (Key, Vec<u8>, LocalModes, LocalModes) {
    let (controller, terminal) = pseudo_terminal();
    let before = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = terminal.try_clone().expect("a second handle");
    std::thread::spawn(move || {
        let key = read_key(
            terminal_of_its_own(),
            Some(reader.as_fd()),
            reader.as_fd(),
            echo,
            || false,
        );
        let _ = sender.send(key);
    });
    // Typed once the reader has left canonical mode, so the echo is the one
    // the reader asked for.
    let mut polls = 0;
    while rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes
        .contains(LocalModes::ICANON)
    {
        polls += 1;
        assert!(polls < 5000, "the mode never changed");
        if let Ok(key) = receiver.recv_timeout(Duration::from_millis(1)) {
            panic!("answered {key:?} before a key was typed");
        }
    }
    rustix::io::write(&controller, typed).expect("typed");
    let key = receiver.recv_timeout(Duration::from_secs(5));
    if key.is_err() {
        let _ = rustix::io::write(&controller, b"\n");
    }
    let key = key.expect("the read answers without a line end");
    let after = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    (key, echoed(&controller), before, after)
}

/// The local modes a program sets: all but `PENDIN`, which the kernel sets
/// itself where canonical input is to be retyped, as Apple's does once
/// canonical mode returns with input pending.
fn set_by_the_program(modes: LocalModes) -> LocalModes {
    modes - LocalModes::PENDIN
}

#[test]
fn a_key_is_read_without_a_line_end_and_echoed() {
    let (key, echo, before, after) = key_typed(b"k", true);
    assert_eq!(key, Key::Byte(b'k'));
    assert_eq!(echo, b"k");
    assert!(before.contains(LocalModes::ICANON | LocalModes::ECHO));
    assert_eq!(
        set_by_the_program(after),
        set_by_the_program(before),
        "the settings are restored"
    );
}

#[test]
fn noecho_reads_one_key_and_echoes_nothing() {
    let (key, echo, before, after) = key_typed(b"qr", false);
    assert_eq!(key, Key::Byte(b'q'));
    assert_eq!(echo, b"");
    assert_eq!(
        set_by_the_program(after),
        set_by_the_program(before),
        "the settings are restored"
    );
}

#[test]
fn a_key_is_its_c_string() {
    assert_eq!(key_text(Key::Byte(b'a')), b"a");
    assert_eq!(key_text(Key::Byte(0)), b"");
    assert_eq!(key_text(Key::Ended), b"\xFF");
    assert_eq!(key_text(Key::Halted), b"");
}

/// An input at its end, a pipe whose writer is gone: no key, and the
/// terminal's settings restored all the same.
#[test]
fn the_end_of_the_input_ends_the_wait_and_restores_the_settings() {
    let (_controller, terminal) = pseudo_terminal();
    let before = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(writer);
    assert_eq!(
        read_key(
            terminal_of_its_own(),
            Some(terminal.as_fd()),
            reader.as_fd(),
            false,
            || false
        ),
        Key::Ended
    );
    let after = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    assert_eq!(
        set_by_the_program(after),
        set_by_the_program(before),
        "the settings are restored"
    );
}

/// A halt that arrives while the wait has no key ends it, and the terminal's
/// settings are restored all the same. The wait is in its raw mode when the
/// halt is found, which the test reads from the terminal itself.
#[test]
fn a_halt_ends_the_wait_and_restores_the_settings() {
    let (_controller, terminal) = pseudo_terminal();
    let before = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    let mut asked = 0;
    let mut raw_while_waiting = false;
    let key = read_key(
        terminal_of_its_own(),
        Some(terminal.as_fd()),
        terminal.as_fd(),
        false,
        || {
            asked += 1;
            let modes = rustix::termios::tcgetattr(&terminal)
                .expect("terminal settings")
                .local_modes;
            raw_while_waiting |= !modes.contains(LocalModes::ICANON | LocalModes::ECHO);
            asked > 3
        },
    );
    assert_eq!(key, Key::Halted);
    assert!(raw_while_waiting, "the terminal was out of canonical mode");
    let after = rustix::termios::tcgetattr(&terminal)
        .expect("terminal settings")
        .local_modes;
    assert_eq!(
        set_by_the_program(after),
        set_by_the_program(before),
        "the settings are restored"
    );
}

/// **`SysCls` runs its shell in a working directory whose name is not
/// UTF-8**. `-1` is the answer
/// for no child at all. The adjacent success is the same call from a
/// directory whose name is UTF-8. Apple's file systems refuse such a name
/// (`EILSEQ`), so the case cannot arise there.
#[cfg(not(target_vendor = "apple"))]
#[test]
fn sys_cls_runs_in_a_directory_whose_name_is_not_utf8() {
    use std::os::unix::ffi::OsStrExt as _;
    let base = std::env::temp_dir().join(format!("rexx-cls-{}", std::process::id()));
    let plain = base.join("plain");
    let mut name = b"odd".to_vec();
    name.push(0xff);
    let odd = base.join(std::ffi::OsStr::from_bytes(&name));
    std::fs::create_dir_all(&plain).expect("a directory");
    std::fs::create_dir_all(&odd).expect("a directory");
    let mut source = b"'cd' '".to_vec();
    source.extend_from_slice(plain.as_os_str().as_bytes());
    source.extend_from_slice(b"'\nr = SysCls()\nsay 'plain' (r \\= -1)\n'cd' '");
    source.extend_from_slice(odd.as_os_str().as_bytes());
    source.extend_from_slice(b"'\nr = SysCls()\nsay 'odd' (r \\= -1)\n");
    let outcome = crate::run_program("/t.rex", source, crate::Invocation::none());
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(outcome.exit_code, 0);
    let stdout = String::from_utf8_lossy(&outcome.stdout).into_owned();
    let answers: Vec<&str> = ["plain ", "odd "]
        .iter()
        .filter_map(|label| {
            stdout
                .find(label)
                .map(|at| &stdout[at..at + label.len() + 1])
        })
        .collect();
    assert_eq!(answers, ["plain 1", "odd 1"], "{stdout:?}");
}

/// The niceness `proc(5)` reports (field 19 of `stat`) for the thread `task`
/// of this process.
#[cfg(target_os = "linux")]
fn task_nice(task: u32) -> i64 {
    let stat = std::fs::read(format!("/proc/self/task/{task}/stat")).expect("a task's stat");
    let after_name = stat.iter().rposition(|byte| *byte == b')').expect("a name");
    let text = std::str::from_utf8(&stat[after_name + 1..]).expect("text");
    text.split_whitespace()
        .nth(16)
        .and_then(|field| field.parse().ok())
        .expect("the nice field")
}

/// SysSetPriority changes every thread of the process, the process's first
/// thread (which `/proc/self` and `ps` report) and a thread that is already
/// running included, and a thread started afterwards starts with the change.
/// A raise to 19 is always allowed, so the test needs no privilege.
#[cfg(target_os = "linux")]
#[test]
fn set_process_nice_reaches_every_thread() {
    use std::sync::mpsc;
    let process = std::process::id();
    let (idle_tx, idle) = mpsc::channel::<()>();
    let (report, reported) = mpsc::channel();
    let sleeper = std::thread::spawn(move || {
        // `/proc/thread-self` links to `<process>/task/<thread>`.
        let link = std::fs::read_link("/proc/thread-self").expect("thread-self");
        let tid = link.file_name().and_then(|name| name.to_str());
        report
            .send(tid.and_then(|tid| tid.parse::<u32>().ok()))
            .expect("the report");
        let _ = idle.recv();
    });
    let sleeper_task = reported.recv().expect("a report").expect("a tid");
    super::set_process_nice(19).expect("a raise to 19");
    assert_eq!(task_nice(process), 19, "the first thread");
    assert_eq!(task_nice(sleeper_task), 19, "a running thread");
    let later = std::thread::spawn(|| rustix::process::getpriority_process(None));
    assert_eq!(later.join().expect("the thread").expect("priority"), 19);
    drop(idle_tx);
    sleeper.join().expect("the sleeper");
}

/// Where two waits on one terminal overlap, the first to end leaves it as the other needs it, and
/// the last gives it back its settings, not those that it found.
#[test]
fn the_last_of_two_waits_restores_the_settings() {
    let (_controller, tty) = pseudo_terminal();
    let modes = || {
        let settings = rustix::termios::tcgetattr(&tty).expect("terminal settings");
        set_by_the_program(settings.local_modes)
    };
    let terminal = terminal_of_its_own();
    let before = modes();
    assert!(super::prepare(terminal, tty.as_fd(), false));
    assert!(super::prepare(terminal, tty.as_fd(), false));
    super::restore(terminal, tty.as_fd());
    assert!(!modes().intersects(LocalModes::ICANON | LocalModes::ECHO));
    super::restore(terminal, tty.as_fd());
    assert_eq!(modes(), before);
    assert!(terminal.lock().is_none());
}

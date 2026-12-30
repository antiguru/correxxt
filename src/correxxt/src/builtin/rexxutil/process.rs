//! The `REXXUTIL` routines over the process and its terminal.

use std::os::fd::{AsFd, BorrowedFd, IntoRawFd as _};

use correxxt_core::ObjRef;
use correxxt_forks::{Mutex, Order};
use nix::sys::resource::{Usage, UsageWho, getrusage};
use nix::sys::time::{TimeVal, TimeValLike as _};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, Termios};

use super::{answer, c_string, check_arity, int_argument, optional_text, required};
use crate::command::HALT_POLL;
use crate::error::Raised;
use crate::{Failure, Interp};

/// `SysCls()`: runs `clear` and answers its raw wait status.
/// The child's output reaches this interpreter's own sinks.
pub(crate) fn cls(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    use std::os::unix::ffi::OsStrExt as _;
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    check_arity(args, 0)?;
    let mut command = std::process::Command::new("/bin/sh");
    command.arg0("sh").arg("-c").arg("clear").env_clear();
    for (name, value) in &interp.env {
        command.env(
            std::ffi::OsStr::from_bytes(name),
            std::ffi::OsStr::from_bytes(value),
        );
    }
    command.current_dir(std::ffi::OsStr::from_bytes(interp.cwd_bytes()));
    // `output` would give the child `/dev/null`.
    command.stdin(std::process::Stdio::inherit());
    // The output is collected as `output` collects it, but the child starts
    // apart from the wait, so `host::spawning` holds no lock while it runs.
    command.stdout(std::process::Stdio::piped());
    command.stderr(std::process::Stdio::piped());
    interp.sync_input_offset();
    let output =
        crate::host::spawning(|| command.spawn()).and_then(std::process::Child::wait_with_output);
    interp.adopt_input_offset();
    let status = match output {
        Ok(output) => {
            interp.write_out(&output.stdout);
            interp.write_err(&output.stderr);
            output.status.into_raw()
        }
        // -1 says that no child could be made.
        Err(_) => -1,
    };
    Ok(answer(interp, i64::from(status)))
}

/// `SysGetKey([echo])`: one byte read from standard input with the terminal
/// out of canonical mode, echoed unless `NOECHO`. The null string where
/// standard input is not a terminal.
pub(crate) fn get_key(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let echo = match optional_text(interp, args, 1)? {
        None => true,
        Some(text) => {
            let text = c_string(&text);
            if text.eq_ignore_ascii_case(b"NOECHO") {
                false
            } else if text.eq_ignore_ascii_case(b"ECHO") {
                true
            } else {
                return Err(Raised::invalid_routine_option(
                    "SysGetKey",
                    "echo",
                    "'ECHO' or 'NOECHO'",
                    text,
                )
                .into());
            }
        }
    };
    let stdin = std::io::stdin();
    if !interp.input_is_process_stdin() || !rustix::termios::isatty(stdin.as_fd()) {
        return Ok(interp.text_built(Vec::new()));
    }
    interp.hand_over_output();
    let tty = std::fs::File::open("/dev/tty").ok();
    crate::builtin::apart::run_until_halted(
        interp,
        move |halted| {
            let input = std::io::stdin();
            read_key(
                &TERMINAL,
                tty.as_ref().map(AsFd::as_fd),
                input.as_fd(),
                echo,
                halted,
            )
        },
        |interp, key| Ok(interp.text_built(key_text(key))),
    )
}

/// The settings that the terminal had before the first of the activities that wait for a key now
/// changed them, and how many wait.
type Terminal = Mutex<Option<(Termios, usize)>>;

/// The terminal of the process. A forked child has none of the waits.
static TERMINAL: Terminal = Mutex::new(Order::Leaf, None).in_child(|waits| *waits = None);

/// What a wait for a key ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    /// A byte was read.
    Byte(u8),
    /// The input ended or the read failed.
    Ended,
    /// A halt ended the wait before a byte came.
    Halted,
}

/// What `SysGetKey` answers for `key`: the byte as a C
/// string, so a NUL is the null string, and `EOF` truncated to `'FF'x`. A
/// wait that a halt ended answers the null string, as `SysSleep` answers
/// its own errno there.
fn key_text(key: Key) -> Vec<u8> {
    match key {
        Key::Byte(0) | Key::Halted => Vec::new(),
        Key::Byte(byte) => vec![byte],
        Key::Ended => vec![0xFF],
    }
}

/// Reads one byte from `input` with `tty`, where there is one, out of
/// canonical mode and with echo off unless `echo`, then restores `tty`'s
/// settings, whichever way the wait ends. Where several waits on `terminal`
/// overlap, the last to end restores them. The wait polls `input` for at most
/// [`HALT_POLL`] at a time and asks `halted` between polls, so a signal that
/// interrupts a poll, or a halt that `halted` finds, ends it with
/// [`Key::Halted`] and nothing read. `Ended` at end of input or on an error.
fn read_key(
    terminal: &'static Terminal,
    tty: Option<BorrowedFd<'_>>,
    input: BorrowedFd<'_>,
    echo: bool,
    mut halted: impl FnMut() -> bool,
) -> Key {
    let prepared = tty.filter(|tty| prepare(terminal, *tty, echo));
    let timeout = Timespec::try_from(HALT_POLL).expect("a short wait is a timespec");
    let key = loop {
        if halted() {
            break Key::Halted;
        }
        let mut polled = [PollFd::new(&input, PollFlags::IN)];
        match poll(&mut polled, Some(&timeout)) {
            Ok(0) | Err(Errno::INTR) => continue,
            Ok(_) => {}
            Err(_) => break Key::Ended,
        }
        let mut byte = [0u8; 1];
        match rustix::io::read(input, &mut byte) {
            Ok(1) => break Key::Byte(byte[0]),
            Err(Errno::INTR) => {}
            _ => break Key::Ended,
        }
    };
    if let Some(tty) = prepared {
        restore(terminal, tty);
    }
    key
}

/// Takes `tty` out of canonical mode for one more wait, with echo off unless `echo`:
/// false where `tty` has no settings to read, and nothing is changed.
fn prepare(terminal: &'static Terminal, tty: BorrowedFd<'_>, echo: bool) -> bool {
    let mut waits = terminal.lock();
    if waits.is_none() {
        *waits = rustix::termios::tcgetattr(tty).ok().map(|now| (now, 0));
    }
    let Some((original, count)) = &mut *waits else {
        return false;
    };
    *count += 1;
    let mut raw = original.clone();
    raw.local_modes.remove(LocalModes::ICANON);
    if !echo {
        raw.local_modes.remove(LocalModes::ECHO);
    }
    raw.special_codes[SpecialCodeIndex::VMIN] = 1;
    raw.special_codes[SpecialCodeIndex::VTIME] = 0;
    let _ = rustix::termios::tcsetattr(tty, OptionalActions::Now, &raw);
    true
}

/// Ends one of the waits that [`prepare`] began, and gives `tty` its settings back after the last.
fn restore(terminal: &'static Terminal, tty: BorrowedFd<'_>) {
    let mut waits = terminal.lock();
    let Some((original, count)) = &mut *waits else {
        return;
    };
    *count -= 1;
    if *count == 0 {
        let _ = rustix::termios::tcsetattr(tty, OptionalActions::Now, original);
        *waits = None;
    }
}

/// `SysQueryProcess([info])`: a fact about the process (`util.sysqueryprocess.*`). A number that the
/// system refuses is -1, and in place of a line there is one with the number of the error.
pub(crate) fn query_process(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let info = optional_text(interp, args, 1)?;
    let info = info.as_deref().map_or(b"PID".as_slice(), c_string);
    let is = |word: &[u8]| info.eq_ignore_ascii_case(word);
    let number = if is(b"PID") {
        i64::from(std::process::id())
    } else if is(b"PPID") {
        i64::from(nix::unistd::getppid().as_raw())
    } else if is(b"PGID") {
        i64::from(nix::unistd::getpgrp().as_raw())
    } else if is(b"PPRIO") {
        process_nice().map_or(-1, i64::from)
    } else if is(b"PTIME") {
        return Ok(usage_line(interp, times_line));
    } else if is(b"PMEM") {
        return Ok(usage_line(interp, |usage| {
            format!("Max_Memory_RSS: {}", kilobytes(usage.max_rss()))
        }));
    } else if is(b"PSWAPS") {
        return Ok(usage_line(interp, |usage| {
            format!("Memory_swaps: {}", usage.full_swaps())
        }));
    } else if is(b"PRCVDSIG") {
        return Ok(usage_line(interp, |usage| {
            format!("Received_signals: {}", usage.signals())
        }));
    } else {
        return Err(Raised::routine_failed(&name.to_ascii_uppercase()).into());
    };
    Ok(answer(interp, number))
}

/// The niceness of the process (`util.sysqueryprocess.pprio`). Linux keeps one for each thread, and the
/// number of the process stands for its first.
fn process_nice() -> Result<i32, Errno> {
    rustix::process::getpriority_process(Some(rustix::process::getpid()))
}

/// The line that `line` makes of what the process has used, the commands it has run left out.
fn usage_line(interp: &mut Interp, line: impl FnOnce(&Usage) -> String) -> ObjRef {
    let line = match getrusage(UsageWho::RUSAGE_SELF) {
        Ok(usage) => line(&usage),
        Err(error) => {
            let number = std::io::Error::from(error).raw_os_error().unwrap_or(0);
            format!("System error; errno = {number}")
        }
    };
    interp.text_built(line.into_bytes())
}

/// The answer to `PTIME` (`util.sysqueryprocess.ptime`).
fn times_line(usage: &Usage) -> String {
    let (kernel, user) = (usage.system_time(), usage.user_time());
    format!(
        "CPU_Time Summary: {}  Kernel: {}  User: {}",
        time_shown(kernel + user),
        time_shown(kernel),
        time_shown(user)
    )
}

/// A time cut to milliseconds, as `h:mm:ss:mmm` with a blank in front of a single digit for the hours.
fn time_shown(time: TimeVal) -> String {
    let milliseconds = time.num_milliseconds();
    let seconds = milliseconds / 1_000;
    format!(
        "{:2}:{:02}:{:02}:{:03}",
        seconds / 3_600,
        seconds / 60 % 60,
        seconds % 60,
        milliseconds % 1_000
    )
}

/// The memory that the system counts as `held`, in kilobytes: Apple's systems count in bytes.
fn kilobytes(held: libc::c_long) -> libc::c_long {
    if cfg!(target_vendor = "apple") {
        held / 1_024
    } else {
        held
    }
}

/// `SysSetPriority([class], priority)`: sets the niceness of the process to
/// `-priority`, answering `0` or the errno of the refusal, as
/// [`set_process_nice`] says. The class is checked as a whole number and
/// otherwise ignored.
pub(crate) fn set_priority(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    if let Some(class) = args.first().copied().flatten() {
        int_argument(interp, class, 1)?;
    }
    let value = required(args, 2)?;
    let priority = int_argument(interp, value, 2)?;
    let nice = i32::try_from(priority)
        .expect("int_argument answers an int")
        .wrapping_neg();
    let code = match set_process_nice(nice) {
        Ok(()) => 0,
        Err(errno) => errno.raw_os_error(),
    };
    Ok(answer(interp, i64::from(code)))
}

/// Sets the niceness of the whole process (Deviation 156), so that every
/// activity and every command started afterwards has `nice`.
///
/// Where the system keeps the niceness per process, one call does it.
#[cfg(not(target_os = "linux"))]
fn set_process_nice(nice: i32) -> Result<(), Errno> {
    rustix::process::setpriority_process(None, nice)
}

/// Sets the niceness of the whole process (Deviation 156), so that every
/// activity and every command started afterwards has `nice`.
///
/// Linux keeps the niceness per thread, and a program's activities do not run
/// on its first thread, so the call sets it on every thread. The calling
/// thread goes first: when the system refuses it, nothing else changes and
/// its errno is the answer. A thread that ends meanwhile is not a refusal. A
/// thread that another one starts while the list is read inherits the
/// niceness of its starter, which is either set already or not yet listed, so
/// the list is read again until a pass finds no thread it has not set. Another
/// thread that the system refuses, which has a lower niceness than the
/// caller's and may not be raised by it, is set no further and its errno is
/// the answer once the rest are done.
#[cfg(target_os = "linux")]
fn set_process_nice(nice: i32) -> Result<(), Errno> {
    use std::collections::HashSet;
    rustix::process::setpriority_process(None, nice)?;
    let mut done = HashSet::new();
    let mut refused = None;
    loop {
        let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
            // Without `/proc` only the calling thread can be reached.
            return Ok(());
        };
        let mut fresh = false;
        for entry in tasks.flatten() {
            let Some(thread) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<i32>().ok())
                .and_then(rustix::process::Pid::from_raw)
            else {
                continue;
            };
            if !done.insert(thread) {
                continue;
            }
            fresh = true;
            match rustix::process::setpriority_process(Some(thread), nice) {
                Ok(()) | Err(Errno::SRCH) => {}
                Err(errno) => refused = refused.or(Some(errno)),
            }
        }
        if !fresh {
            return refused.map_or(Ok(()), Err);
        }
    }
}

/// `SysFork()`: a copy of this process that goes on with the program, answering 0 there and the
/// copy's process id here, or -1 where the system makes none.
pub(crate) fn fork(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    // What the program wrote before comes before what the child writes, so it waits behind a write
    // of another activity that waits for room, as a SAY would. Where a halt ends that wait, no
    // child is made, which would take the HALT too, and the buffers keep what they hold, as none of
    // it is a write of this call.
    interp.moving_output(usize::MAX, Interp::hand_over_output);
    interp.take_output_failure()?;
    if interp.output_waits_behind_a_moved_write() {
        return Ok(answer(interp, NO_CHILD));
    }
    match interp.fork_program() {
        Ok(pid) => Ok(answer(interp, i64::from(pid))),
        Err(place) => Err(Raised::fork_refused(name, place).into()),
    }
}

/// What `SysWait` answers where `wait` finds no child or fails
/// (`r[util.syswait.no-child]`), and `SysFork` where it makes none.
const NO_CHILD: i64 = -1;

/// `SysWait()`: `wait` for any child of this process, answering its raw status,
/// or [`NO_CHILD`], which it also is where a halt ends the wait. Any child: another activity's command, or one of another
/// interpreter in the process, as `wait` reaps any.
pub(crate) fn wait(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    crate::builtin::apart::run_until_halted(
        interp,
        |halted| loop {
            match rustix::process::wait(rustix::process::WaitOptions::empty()) {
                Ok(Some((_, status))) => break i64::from(status.as_raw()),
                Err(Errno::INTR) if !halted() => {}
                Ok(None) | Err(_) => break NO_CHILD,
            }
        },
        |interp, status| Ok(answer(interp, status)),
    )
}

/// `SysCreatePipe([blocking])`: a pipe as `"read write"`, its descriptors
/// left open and inherited by every child, the read end non-blocking where
/// the argument starts with `N` or `n`. A first character other than `B`,
/// `b`, `N` or `n` is 40.920.
pub(crate) fn create_pipe(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let blocking = match optional_text(interp, args, 1)? {
        None => true,
        Some(text) => match c_string(&text).first() {
            Some(b'n' | b'N') => false,
            Some(b'b' | b'B') => true,
            _ => {
                return Err(Raised::invalid_routine_option(
                    "SysCreatePipe",
                    "blocking",
                    "'B' or 'N'",
                    c_string(&text),
                )
                .into());
            }
        },
    };
    let (reader, writer) = match std::io::pipe() {
        Ok(ends) => ends,
        Err(error) => return Ok(pipe_failed(interp, "Creating pipe", &error)),
    };
    let inherited = [reader.as_fd(), writer.as_fd()]
        .into_iter()
        .try_for_each(|end| rustix::io::fcntl_setfd(end, rustix::io::FdFlags::empty()));
    if let Err(errno) = inherited {
        return Ok(pipe_failed(interp, "Creating pipe", &errno.into()));
    }
    if !blocking {
        let flags = rustix::fs::fcntl_getfl(&reader).and_then(|flags| {
            rustix::fs::fcntl_setfl(&reader, flags | rustix::fs::OFlags::NONBLOCK)
        });
        if let Err(errno) = flags {
            return Ok(pipe_failed(interp, "Setting NONBLOCK flag", &errno.into()));
        }
    }
    let text = format!("{} {}", reader.into_raw_fd(), writer.into_raw_fd());
    Ok(interp.text_built(text.into_bytes()))
}

/// A message about `what` on standard error, and the null string.
fn pipe_failed(interp: &mut Interp, what: &str, error: &std::io::Error) -> ObjRef {
    let message = std::io::Error::from_raw_os_error(error.raw_os_error().unwrap_or(0)).to_string();
    let message = message
        .rsplit_once(" (os error")
        .map_or(message.as_str(), |(text, _)| text);
    interp.write_err_line(format!("*** ERROR: {what}: {message}").as_bytes());
    interp.text_built(Vec::new())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "process/query_tests.rs"]
mod query_tests;

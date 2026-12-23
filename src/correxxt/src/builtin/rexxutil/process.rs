//! The `REXXUTIL` routines over the process and its terminal.

use correxxt_cast::CastTruncate;
use std::os::fd::{AsFd, BorrowedFd, IntoRawFd as _};

use correxxt_core::ObjRef;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex};

use super::{answer, c_string, check_arity, int_argument, optional_text, required};
use crate::command::HALT_POLL;
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// `SysCls()`: `system("clear")`, answering its raw wait status.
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
    // `system`'s own argument vector, which names the shell in its messages.
    command.arg0("sh").arg("-c").arg("clear").env_clear();
    for (name, value) in &interp.env {
        command.env(
            std::ffi::OsStr::from_bytes(name),
            std::ffi::OsStr::from_bytes(value),
        );
    }
    command.current_dir(std::ffi::OsStr::from_bytes(interp.cwd_bytes()));
    // `output` would give the child `/dev/null`; `system` inherits it.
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
        // `system` answers -1 where no child could be made.
        Err(_) => -1,
    };
    Ok(answer(interp, i64::from(status)))
}

/// `SysGetKey([echo])`: one byte read from standard input with the terminal
/// out of canonical mode, echoed unless `NOECHO`. The null string where
/// standard input is not a terminal, as `getkey` answers there.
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
    // The wait is made here, on the baton, in short polls: a signal's halt
    // ends it as it ends the wait for a command (`r[util.sysgetkey.halt]`).
    let key = read_key(tty.as_ref().map(AsFd::as_fd), stdin.as_fd(), echo, || {
        interp.serve_signal_now();
        let halted = interp.halt_owes_a_wait();
        if halted {
            interp.halt_ended_a_wait();
        }
        halted
    });
    Ok(interp.text_built(key_text(key)))
}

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

/// What `getkey` stores of the `getchar` answer `key`: the byte as a C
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
/// settings, whichever way the wait ends. The wait polls `input` for at most
/// [`HALT_POLL`] at a time and asks `halted` between polls, so a signal that
/// interrupts a poll, or a halt that `halted` finds, ends it with
/// [`Key::Halted`] and nothing read. `Ended` at end of input or on an error.
fn read_key(
    tty: Option<BorrowedFd<'_>>,
    input: BorrowedFd<'_>,
    echo: bool,
    mut halted: impl FnMut() -> bool,
) -> Key {
    let original = tty.and_then(|tty| rustix::termios::tcgetattr(tty).ok());
    if let (Some(tty), Some(original)) = (tty, &original) {
        let mut raw = original.clone();
        raw.local_modes.remove(LocalModes::ICANON);
        if !echo {
            raw.local_modes.remove(LocalModes::ECHO);
        }
        raw.special_codes[SpecialCodeIndex::VMIN] = 1;
        raw.special_codes[SpecialCodeIndex::VTIME] = 0;
        let _ = rustix::termios::tcsetattr(tty, OptionalActions::Now, &raw);
    }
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
    if let (Some(tty), Some(original)) = (tty, &original) {
        let _ = rustix::termios::tcsetattr(tty, OptionalActions::Now, original);
    }
    key
}

/// `SysQueryProcess([selector])`: `PID` (the default), `PPID`, `PGID` (the
/// process group of this process, `getpgid(0)`), `PPRIO`, `PTIME`, `PMEM`,
/// `PSWAPS` or `PRCVDSIG`, without regard to case; 40.1 for any other.
pub(crate) fn query_process(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let selector = optional_text(interp, args, 1)?;
    let selector = selector.as_deref().map(c_string);
    let is = |wanted: &[u8]| selector.is_some_and(|text| text.eq_ignore_ascii_case(wanted));
    let pid_number =
        |pid: Option<rustix::process::Pid>| i64::from(rustix::process::Pid::as_raw(pid));
    if selector.is_none() || is(b"PID") {
        let pid = pid_number(Some(rustix::process::getpid()));
        return Ok(answer(interp, pid));
    }
    if is(b"PPID") {
        let pid = pid_number(rustix::process::getppid());
        return Ok(answer(interp, pid));
    }
    if is(b"PGID") {
        let group = rustix::process::getpgid(None).map_or(-1, |group| pid_number(Some(group)));
        return Ok(answer(interp, group));
    }
    if is(b"PPRIO") {
        let priority = rustix::process::getpriority_process(None).unwrap_or(-1);
        return Ok(answer(interp, i64::from(priority)));
    }
    let usage = match Usage::of_this_process() {
        Ok(usage) => usage,
        Err(errno) => {
            let text = format!("System error; errno = {}", errno.raw_os_error());
            return Ok(interp.text_built(text.into_bytes()));
        }
    };
    let text = if is(b"PTIME") {
        usage.cpu_summary()
    } else if is(b"PMEM") {
        format!("Max_Memory_RSS: {}", usage.max_rss)
    } else if is(b"PSWAPS") {
        "Memory_swaps: 0".to_owned()
    } else if is(b"PRCVDSIG") {
        "Received_signals: 0".to_owned()
    } else {
        return Err(Raised::routine_failed(&name.to_ascii_uppercase()).into());
    };
    Ok(interp.text_built(text.into_bytes()))
}

/// The `getrusage(RUSAGE_SELF)` fields `SysQueryProcess` reads, from
/// `/proc/self`. Linux keeps no `ru_nswap` or `ru_nsignals`, which are always
/// 0 (`getrusage(2)`), so they have no field here.
struct Usage {
    /// User and system CPU time as seconds and microseconds, at the
    /// resolution of a clock tick.
    user: (u64, u64),
    system: (u64, u64),
    /// The resident set's high-water mark in kilobytes: `VmHWM`.
    max_rss: u64,
}

impl Usage {
    /// The usage `getrusage` reports, where no `/proc` keeps it. Apple's
    /// `ru_maxrss` counts bytes, where Linux's counts kilobytes.
    #[cfg(not(target_os = "linux"))]
    fn of_this_process() -> Result<Usage, Errno> {
        use nix::sys::resource::{UsageWho, getrusage};
        let usage = getrusage(UsageWho::RUSAGE_SELF)
            .map_err(|error| Errno::from_raw_os_error(crate::builtin::errno_number(error)))?;
        let time = |value: nix::sys::time::TimeVal| {
            (
                u64::try_from(value.tv_sec()).unwrap_or(0),
                u64::try_from(value.tv_usec()).unwrap_or(0),
            )
        };
        let max_rss = u64::try_from(usage.max_rss()).unwrap_or(0);
        let max_rss = if cfg!(target_vendor = "apple") {
            max_rss / 1024
        } else {
            max_rss
        };
        Ok(Usage {
            user: time(usage.user_time()),
            system: time(usage.system_time()),
            max_rss,
        })
    }

    #[cfg(target_os = "linux")]
    fn of_this_process() -> Result<Usage, Errno> {
        let read = |path: &str| {
            std::fs::read(path).map_err(|error| {
                Errno::from_raw_os_error(error.raw_os_error().unwrap_or(Errno::IO.raw_os_error()))
            })
        };
        let stat = read("/proc/self/stat")?;
        // The fields after the parenthesised command name, which may itself
        // hold blanks: `state` first, then `utime` and `stime` (`proc(5)`
        // fields 14 and 15) at offsets 11 and 12.
        let after_name = stat
            .iter()
            .rposition(|byte| *byte == b')')
            .map_or(&stat[..], |at| &stat[at + 1..]);
        let fields: Vec<&[u8]> = after_name
            .split(|byte| *byte == b' ')
            .filter(|f| !f.is_empty())
            .collect();
        let ticks = |at: usize| -> Result<u64, Errno> {
            fields
                .get(at)
                .and_then(|field| std::str::from_utf8(field).ok()?.parse().ok())
                .ok_or(Errno::IO)
        };
        let hertz = rustix::param::clock_ticks_per_second().max(1);
        let time = |ticks: u64| (ticks / hertz, (ticks % hertz) * 1_000_000 / hertz);
        let user = time(ticks(11)?);
        let system = time(ticks(12)?);
        let status = read("/proc/self/status")?;
        let max_rss = status
            .split(|byte| *byte == b'\n')
            .find_map(|line| line.strip_prefix(b"VmHWM:"))
            .and_then(|rest| {
                std::str::from_utf8(rest)
                    .ok()?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
            .unwrap_or(0);
        Ok(Usage {
            user,
            system,
            max_rss,
        })
    }

    /// `PTIME`'s text: the total, kernel and user times, each as
    /// `%2d:%.2d:%.2d:%.3d` hours, minutes, seconds and milliseconds, the
    /// total's milliseconds the sum of the two truncated parts.
    fn cpu_summary(&self) -> String {
        // The work is in `unsigned int`.
        let narrow = |value: u64| u32::cast_truncate(value);
        let mut milliseconds = narrow(self.user.1 / 1000) + narrow(self.system.1 / 1000);
        let mut seconds = 0;
        if milliseconds >= 1000 {
            seconds = milliseconds / 1000;
            milliseconds %= 1000;
        }
        seconds += narrow(self.user.0);
        seconds += narrow(self.system.0);
        let kernel = clock(narrow(self.system.0), narrow(self.system.1 / 1000));
        let user = clock(narrow(self.user.0), narrow(self.user.1 / 1000));
        format!(
            "CPU_Time Summary: {}  Kernel: {}  User: {}",
            clock(seconds, milliseconds),
            kernel,
            user
        )
    }
}

/// `seconds` and `milliseconds` as `%2d:%.2d:%.2d:%.3d`.
fn clock(seconds: u32, milliseconds: u32) -> String {
    format!(
        "{:2}:{:02}:{:02}:{:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        milliseconds
    )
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

/// `SysFork()`: refuses, as [`Loud::fork_child`] says.
pub(crate) fn fork(
    _interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    Err(Loud::fork_child(name).into())
}

/// What `SysWait` answers where `wait` finds no child or fails: the reference
/// run answers a status it never set (oracle defect,
/// `corpus/oracle-crashes.txt` entry 45).
const NO_CHILD: i64 = -1;

/// `SysWait()`: `wait` for any child of this process, answering its raw status,
/// or [`NO_CHILD`]. Any child: another activity's command, or one of another
/// interpreter in the process, as `wait` reaps any.
pub(crate) fn wait(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    let status = match rustix::process::wait(rustix::process::WaitOptions::empty()) {
        Ok(Some((_, status))) => i64::from(status.as_raw()),
        Ok(None) | Err(_) => NO_CHILD,
    };
    Ok(answer(interp, status))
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

/// `perror` of `what` on standard error, and the null string.
fn pipe_failed(interp: &mut Interp, what: &str, error: &std::io::Error) -> ObjRef {
    let message = std::io::Error::from_raw_os_error(error.raw_os_error().unwrap_or(0)).to_string();
    let message = message
        .rsplit_once(" (os error")
        .map_or(message.as_str(), |(text, _)| text);
    interp.write_err(format!("*** ERROR: {what}: {message}\n").as_bytes());
    interp.text_built(Vec::new())
}

#[cfg(test)]
mod tests;

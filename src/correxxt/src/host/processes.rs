//! The interrupt that ends a command with what it started.

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, waitid};

/// How often a process is looked at until it has stopped, and how long apart:
/// 0.1 s in all. One that hasn't by then, as where the kernel holds it in a
/// call, is taken as it is.
const STOP_LOOKS: u32 = 500;
const STOP_LOOK: std::time::Duration = std::time::Duration::from_micros(200);

/// Interrupts the command whose process is `pid`, a child of this process, as
/// Ctrl-C at a terminal does: SIGINT goes to it and to every process that
/// descends from it. A shell starts a command given with `&` with SIGINT
/// ignored, so that one goes on.
pub(crate) fn interrupt_command(pid: Pid) {
    let Some(child) = Process::child(pid) else {
        return;
    };
    // Each process is stopped before its children are looked for. Running, it
    // could start one more that is missed, and once it has ended, what it
    // started is no longer its child.
    let mut tree = vec![child];
    let mut level = 0;
    while level < tree.len() {
        for process in &tree[level..] {
            process.send(Signal::STOP);
        }
        for process in &tree[level..] {
            process.await_stop();
        }
        let children = children_of(&tree[level..]);
        level = tree.len();
        tree.extend(children);
    }
    for process in &tree {
        process.send(Signal::INT);
    }
    // The last first, so that no parent finds a child stopped.
    for process in tree.iter().rev() {
        process.send(Signal::CONT);
    }
}

/// A process to interrupt.
struct Process {
    pid: Pid,
    /// Names the process even once it has ended and its id is another's.
    /// Without one, as always on macOS, the id alone names it: a process that
    /// is reaped, and its id given to another, within the microseconds between
    /// the look at it and the stop would have that other one interrupted.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    held: Option<std::os::fd::OwnedFd>,
}

impl Process {
    /// The child `pid` of this process, unless it has been reaped.
    fn child(pid: Pid) -> Option<Self> {
        let child = Self::hold(pid);
        // Any other process answers `ECHILD`.
        waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .ok()?;
        Some(child)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn hold(pid: Pid) -> Self {
        let held = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).ok();
        Self { pid, held }
    }

    #[cfg(target_vendor = "apple")]
    fn hold(pid: Pid) -> Self {
        Self { pid }
    }

    fn send(&self, signal: Signal) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Some(held) = &self.held {
            let _ = rustix::process::pidfd_send_signal(held, signal);
            return;
        }
        let _ = rustix::process::kill_process(self.pid, signal);
    }

    /// Waits until the stop just sent has taken effect.
    #[expect(
        clippy::disallowed_methods,
        reason = "the wait is for the host, which takes microseconds, not for the program's clock"
    )]
    fn await_stop(&self) {
        for _ in 0..STOP_LOOKS {
            if !self.runs() {
                return;
            }
            std::thread::sleep(STOP_LOOK);
        }
    }

    /// Whether it has neither stopped nor ended.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn runs(&self) -> bool {
        status(self.pid).is_some_and(|(state, _)| !matches!(state, 'T' | 't' | 'Z' | 'X'))
    }

    /// Whether it has neither stopped nor ended.
    #[cfg(target_vendor = "apple")]
    fn runs(&self) -> bool {
        super::sys::runs(self.pid.as_raw_pid())
    }
}

/// The children of `parents`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn children_of(parents: &[Process]) -> Vec<Process> {
    let is_child = |pid| {
        status(pid).is_some_and(|(_, parent)| {
            parent.is_some_and(|parent| parents.iter().any(|process| process.pid == parent))
        })
    };
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    entries
        .filter_map(|entry| Pid::from_raw(entry.file_name().to_str()?.parse().ok()?))
        .filter(|&pid| is_child(pid))
        .map(Process::hold)
        // The id is still a child's now that the process is held.
        .filter(|process| is_child(process.pid))
        .collect()
}

/// The children of `parents`.
#[cfg(target_vendor = "apple")]
fn children_of(parents: &[Process]) -> Vec<Process> {
    parents
        .iter()
        .flat_map(|parent| super::sys::children_of(parent.pid.as_raw_pid()))
        .filter_map(Pid::from_raw)
        .map(Process::hold)
        .collect()
}

/// The state of the process `pid` and its parent, the first two fields after
/// the name in `/proc/PID/stat`. The name is in parentheses and can hold one.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn status(pid: Pid) -> Option<(char, Option<Pid>)> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let name_end = stat.iter().rposition(|&byte| byte == b')')?;
    let fields = std::str::from_utf8(&stat[name_end + 1..]).ok()?;
    let mut fields = fields.split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    Some((state, Pid::from_raw(fields.next()?.parse().ok()?)))
}

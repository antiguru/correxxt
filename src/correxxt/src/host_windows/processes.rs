//! The end of a command with what it started.

use super::terminate;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Console::GetConsoleProcessList;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    GetProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, WaitForSingleObject,
};

/// How long a process gets to end once it is terminated.
const END_WAIT: u32 = 1000;

/// Ends the command whose process is `child`, a handle of this process's own,
/// and what descends from it on this process's console, which Ctrl-C there
/// would reach: not a program that `start` gave a console of its own, nor one
/// that runs without any, as the queue service of correxxt does. Where this
/// process has no console, all its descendants are ended. No process can send
/// another one alone a Ctrl-C, so each is terminated.
pub(crate) fn interrupt_command(child: &OwnedHandle) {
    let mut level: Vec<Process> = Process::child(child).into_iter().collect();
    while !level.is_empty() {
        for process in &level {
            terminate(&process.held);
        }
        // A process that has ended starts no more, and Windows keeps its id as
        // its children's parent.
        for process in &level {
            // SAFETY: the handle is live and allows the wait.
            unsafe { WaitForSingleObject(process.held.as_raw_handle(), END_WAIT) };
        }
        level = Processes::now().children_of(&level);
    }
}

/// A process to end. Its id is no other's while it is held.
struct Process {
    held: OwnedHandle,
    id: u32,
    /// When it was created, in ticks of 100 ns.
    created: u64,
}

impl Process {
    /// The child that `held`, a handle of this process's own, names.
    fn child(held: &OwnedHandle) -> Option<Self> {
        let held = held.try_clone().ok()?;
        // SAFETY: `held` is a live process handle.
        let id = unsafe { GetProcessId(held.as_raw_handle()) };
        let created = created(&held)?;
        Some(Self { held, id, created })
    }

    /// The process `id`, where this one may end it.
    fn open(id: u32) -> Option<Self> {
        let access = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // SAFETY: the call takes no pointer.
        let held = owned(unsafe { OpenProcess(access, 0, id) })?;
        let created = created(&held)?;
        Some(Self { held, id, created })
    }
}

/// The handle that a call answered, unless it failed.
fn owned(handle: HANDLE) -> Option<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: each caller passes the handle that its call has just opened,
    // which nothing else closes.
    Some(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// When the process was created.
fn created(process: &OwnedHandle) -> Option<u64> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the handle is live, and the pointers refer to distinct FILETIMEs.
    let answered = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    (answered != 0).then(|| ticks(created))
}

/// The processes that run, each by its id with its parent's, and those on
/// this process's console.
struct Processes {
    running: Vec<(u32, u32)>,
    /// The time once they were listed.
    listed: u64,
    /// `None` where this process has no console.
    console: Option<Vec<u32>>,
}

impl Processes {
    fn now() -> Self {
        let running = running().unwrap_or_default();
        let mut listed = FILETIME::default();
        // SAFETY: the pointer refers to a live FILETIME.
        unsafe { GetSystemTimePreciseAsFileTime(&mut listed) };
        Self {
            running,
            listed: ticks(listed),
            console: console(),
        }
    }

    /// The children of `parents` that are on this process's console, or all
    /// of them where it has none.
    fn children_of(&self, parents: &[Process]) -> Vec<Process> {
        let on_console = |id| (self.console.as_ref()).is_none_or(|console| console.contains(&id));
        self.running
            .iter()
            .filter(|&&(id, _)| on_console(id))
            .filter_map(|&(id, parent)| {
                let parent = parents.iter().find(|process| process.id == parent)?;
                let child = Process::open(id)?;
                // Windows keeps the id of a parent that has ended, which can
                // be another's by now: a child is no older than its parent. A
                // listed child's id can be another's by now too, which is
                // newer than the list.
                (parent.created..=self.listed)
                    .contains(&child.created)
                    .then_some(child)
            })
            .collect()
    }
}

fn running() -> Option<Vec<(u32, u32)>> {
    // SAFETY: the call takes no pointer.
    let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })?;
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>()).ok()?,
        ..Default::default()
    };
    let mut running = Vec::new();
    // SAFETY: the snapshot is live and `entry` is an entry of the size it says.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        running.push((entry.th32ProcessID, entry.th32ParentProcessID));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    Some(running)
}

fn console() -> Option<Vec<u32>> {
    let mut ids = vec![0u32; 64];
    loop {
        let room = u32::try_from(ids.len()).ok()?;
        // SAFETY: `ids` has room for `room` ids.
        let count = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), room) };
        let count = usize::try_from(count).ok().filter(|&count| count > 0)?;
        // The answer is the number of ids where there was no room for all.
        if count <= ids.len() {
            ids.truncate(count);
            return Some(ids);
        }
        ids = vec![0; count * 2];
    }
}

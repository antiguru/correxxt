//! Windows console interrupts and cancellation of a thread's blocking I/O.
#![allow(unsafe_code)]

use correxxt_cast::CastFrom;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler},
    IO::CancelSynchronousIo,
    Threading::{GetCurrentThreadId, OpenThread, THREAD_TERMINATE},
};

static WAKE: OnceLock<&'static crate::sync::Wake> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);

/// The [`Installed`]s that live, and one more once a process entry point keeps
/// the handler for good.
static USERS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn console_event(event: u32) -> i32 {
    // With no program or instance of the host's alive, the handler before this
    // one, the host's or the default, takes it.
    if !matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) || USERS.load(Ordering::Acquire) == 0 {
        return 0;
    }
    PENDING.store(true, Ordering::Release);
    if let Some(wake) = WAKE.get() {
        wake.notify();
    }
    1
}

/// The handler taking events for a program or an instance of a host's, until
/// this drops.
#[must_use]
pub(crate) struct Installed(());

pub(crate) fn install(wake: &'static crate::sync::Wake) -> Installed {
    USERS.fetch_add(1, Ordering::AcqRel);
    if WAKE.set(wake).is_ok() {
        // SAFETY: the process-lifetime callback uses a process-lifetime wake.
        unsafe { SetConsoleCtrlHandler(Some(console_event), 1) };
    }
    Installed(())
}

impl Installed {
    /// Keeps the handler for as long as the process lives.
    pub(crate) fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        USERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// An event that arrived. One that comes while an instance runs no program is
/// swallowed: the handler has answered it by then.
pub(crate) struct Arrived(());

impl Arrived {
    pub(crate) fn taken(&self) {}
}

pub(crate) fn take_pending() -> Option<Arrived> {
    PENDING.swap(false, Ordering::AcqRel).then_some(Arrived(()))
}

pub(crate) fn current_thread() -> usize {
    // SAFETY: no caller preconditions.
    unsafe { usize::cast_from(GetCurrentThreadId()) }
}

pub(crate) fn flush_c_streams() {
    // SAFETY: a null argument flushes all C output streams.
    unsafe { libc::fflush(std::ptr::null_mut()) };
}

// Windows console callbacks run on a separate thread, without POSIX signal masks.
pub(crate) fn block() {}
pub(crate) fn receive() {}

pub(crate) fn unblocked<R>(wait: impl FnOnce() -> R) -> R {
    wait()
}

pub(crate) struct Interrupter(Option<OwnedHandle>);

impl Interrupter {
    pub(crate) fn here() -> Self {
        // SAFETY: this thread is live; a non-null handle belongs to the caller.
        let handle = unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) };
        Self((!handle.is_null()).then(|| {
            // SAFETY: OpenThread returned a unique owned handle.
            unsafe { OwnedHandle::from_raw_handle(handle) }
        }))
    }

    pub(crate) fn interrupt(&self) {
        if let Some(handle) = &self.0 {
            // SAFETY: this owned handle grants cancellation access to the thread.
            unsafe { CancelSynchronousIo(handle.as_raw_handle()) };
        }
    }
}

/// Writes all of `bytes` to the process's standard output, after what its own buffer holds.
pub(crate) fn write_stdout_until_halted(bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut stdout = std::io::stdout();
    stdout.write_all(bytes).and_then(|()| stdout.flush())
}

/// Writes `bytes` to the process's standard error.
pub(crate) fn write_stderr_now(bytes: &[u8]) {
    use std::io::Write as _;
    let _ = std::io::stderr().write_all(bytes);
}

/// [`write_stdout_until_halted`] for the write after the program has ended.
pub(crate) fn write_last_stdout(bytes: &[u8]) -> std::io::Result<()> {
    write_stdout_until_halted(bytes)
}

//! The signal module of a host with no signals: nothing arrives, so nothing
//! is pending and nothing is blocked. A run is ended from outside.

pub(crate) fn install(_wake: &'static crate::sync::Wake) {}

pub(crate) fn take_pending() -> bool {
    false
}

/// The one thread's identity, the `thread_id_t` the classic API names threads by.
pub(crate) fn current_thread() -> usize {
    1
}

/// No C program embeds the interpreter here, so no C stream holds output.
pub(crate) fn flush_c_streams() {}

pub(crate) fn unblocked<R>(wait: impl FnOnce() -> R) -> R {
    wait()
}

pub(crate) fn block() {}
pub(crate) fn receive() {}

/// A thread whose system call a halt breaks off, of which there is none.
pub(crate) struct Interrupter;

impl Interrupter {
    pub(crate) fn here() -> Self {
        Interrupter
    }

    #[expect(
        clippy::unused_self,
        reason = "the other hosts signal the thread it names"
    )]
    pub(crate) fn interrupt(&self) {}
}

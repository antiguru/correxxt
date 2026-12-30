//! The signal module of a host with no signals: nothing arrives, so nothing
//! is pending and nothing is blocked. A run is ended from outside.

/// The handlers a program or an instance holds, of which there are none.
#[must_use]
pub(crate) struct Installed(());

pub(crate) fn install(_wake: &'static crate::sync::Wake) -> Installed {
    Installed(())
}

impl Installed {
    pub(crate) fn keep(self) {}
}

/// A signal that arrived, which none does.
pub(crate) enum Arrived {}

impl Arrived {
    pub(crate) fn taken(&self) {
        match *self {}
    }
}

pub(crate) fn take_pending() -> Option<Arrived> {
    None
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

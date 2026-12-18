//! The check every test makes on a run it started through `bounded-run`: a run stopped at its
//! bound fails the test, with what it printed in the message, however much of the expected
//! output it had printed before it was stopped. A run that prints its answer and then hangs
//! would otherwise pass on that answer.
//!
//! Also the guard a test keeps on a child it drives itself, which kills the child when the test
//! ends, by a panic too.

#![allow(dead_code)]

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Child, ExitStatus, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The statuses `bounded-run` answers when it stopped the command at its bound: 124 when the
/// command ended on the first signal, 137 when it took a SIGKILL. A command that ended on a
/// SIGKILL `bounded-run` did not send reads 137 too.
pub const CUT_OFF: [i32; 2] = [124, 137];

/// Whether `status` is one [`CUT_OFF`] names.
pub fn cut_off(status: ExitStatus) -> bool {
    status.code().is_some_and(|code| CUT_OFF.contains(&code))
}

/// Fails, naming `what` and showing the status, `stdout` and `stderr`, where `status` says
/// `bounded-run` stopped the run at its bound.
pub fn assert_ended_on_its_own(status: ExitStatus, what: &str, stdout: &[u8], stderr: &[u8]) {
    assert!(
        !cut_off(status),
        "{what} did not end on its own: {status}\n--- stdout\n{}\n--- stderr\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
}

/// [`assert_ended_on_its_own`] on a captured run, which it hands back.
pub fn ended_on_its_own(output: Output, what: &str) -> Output {
    assert_ended_on_its_own(output.status, what, &output.stdout, &output.stderr);
    output
}

/// The file `bounded-run -r` writes, which says whether it stopped the command at its bound,
/// for a run whose status cannot: one that may end on a SIGKILL of its own, which reads 137 as a
/// cut-off does. The file is removed on drop.
pub struct Report {
    path: PathBuf,
}

impl Report {
    /// A report file of this process's that no other [`Report`] names.
    pub fn new() -> Report {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "bounded-run-report-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&path);
        Report { path }
    }

    /// The options that have `bounded-run` write this report, to go before its duration.
    pub fn options(&self) -> [OsString; 2] {
        ["-r".into(), self.path.clone().into_os_string()]
    }

    /// [`ended_on_its_own`] on a run started with [`Report::options`], judged by what the report
    /// says rather than by the status: a run that ended by itself passes whatever its status. A
    /// report that is missing fails too, since then nothing says how the run ended.
    pub fn ended_on_its_own(&self, output: Output, what: &str) -> Output {
        let said = std::fs::read_to_string(&self.path).unwrap_or_default();
        assert!(
            said == "ended\n",
            "{what} did not end on its own: {}, bounded-run reports {said:?}\n--- stdout\n{}\n\
             --- stderr\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }
}

impl Drop for Report {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// A child a test drives itself, which is killed and reaped when the guard is dropped: a test
/// that panics while the child runs does not leave it running.
pub struct Owned {
    child: Option<Child>,
}

impl Owned {
    pub fn new(child: Child) -> Owned {
        Owned { child: Some(child) }
    }

    /// The child, while the guard holds it.
    pub fn child(&mut self) -> &mut Child {
        self.child.as_mut().expect("the guard holds its child")
    }

    /// The child's output once it has ended, waiting at most `bound` for that. A child still
    /// running then is killed, and the test fails, naming `what` and showing what it printed.
    pub fn output_within(mut self, bound: Duration, what: &str) -> Output {
        let child = self.child.take().expect("the guard holds its child");
        let pid = child.id();
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(child.wait_with_output());
        });
        let (output, stopped) = match received.recv_timeout(bound) {
            Ok(output) => (output, false),
            Err(_) => {
                // Not yet reaped, since the waiting thread holds it: the pid is still the child's.
                if let Some(pid) = i32::try_from(pid)
                    .ok()
                    .and_then(rustix::process::Pid::from_raw)
                {
                    let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
                }
                (received.recv().expect("the waiting thread answers"), true)
            }
        };
        let output = output.expect("the child is waited for");
        assert!(
            !stopped,
            "{what} did not end within {bound:?}\n--- stdout\n{}\n--- stderr\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

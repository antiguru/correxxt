//! `SysFork`: a copy of the process in which the program goes on, on the one thread the copy has.

use crate::Interp;
use crate::error::Failure;
use crate::scheduler::Posted;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether [`Interp::fork_program`] made this process.
static FORKED: AtomicBool = AtomicBool::new(false);

/// Ends a process that [`Interp::fork_program`] made, after a panic, with the status that the
/// panic gives a process with its first thread. No thread waits for the panic there, and the
/// process would end with 0 once its last thread has, or never.
pub(crate) fn end_after_panic() {
    if FORKED.load(Ordering::Relaxed) {
        std::process::exit(PANICKED);
    }
}

const PANICKED: i32 = 101;

/// Runs [`end_after_panic`] where a panic unwinds past it.
pub(crate) struct PanicStatus;

impl Drop for PanicStatus {
    fn drop(&mut self) {
        if std::thread::panicking() {
            end_after_panic();
        }
    }
}

impl Interp {
    /// Forks: 0 in the child, its process id in the parent, -1 where the system makes none.
    /// `Err` says where the program is, as the end of a sentence, when the child could not go on
    /// with it. Nothing has changed then.
    pub(crate) fn fork_program(&mut self) -> Result<i32, &'static str> {
        if self.forked_end.is_none() {
            return Err("in a program that a host runs");
        }
        if let Some(bar) = self.activities.fork_bar() {
            return Err(bar);
        }
        // Else both processes would write it.
        self.hand_over_output();
        crate::flush_c_streams();
        // The child's session queue is this program's. Where there is no service, each has its own.
        let _ = self.share_session_queue();
        for object in self.heap.live_objects_mut() {
            if let correxxt_core::Body::Instance {
                native: Some(state),
                ..
            } = &mut object.body
                && let Some(state) = state.stream_mut()
                && let Some(open) = &mut state.open
            {
                open.before_fork(!state.mode.read_only);
            }
        }
        let held = (
            self.pool.hold(),
            self.timer.inbox_ref().hold(),
            self.baton.hold(),
        );
        let pid = crate::signal::fork();
        drop(held);
        if pid == 0 {
            FORKED.store(true, Ordering::Relaxed);
            self.pool.forget_threads();
            self.timer.rejoin();
            self.activities.leave_others();
            self.leave_moved_output();
            // The rest came from the threads that are gone, or is for the parent.
            let mut posted = self.timer.drain();
            posted.retain(|posted| matches!(posted, Posted::Input(_)));
            self.input.forget_read(posted.is_empty());
            self.timer.requeue(posted);
        }
        Ok(pid)
    }

    /// Runs the rest of the program on this thread and ends the process, for the thread that
    /// forked it without the frames that would. Main has just stopped with `parked`.
    pub(crate) fn end_forked_program(&mut self, parked: Result<bool, Failure>) -> ! {
        // This is now the program's own thread.
        self.activities.strand.ends_program = false;
        self.activities.strand.unowned = false;
        if let Err(failure) = parked {
            if self.activity.root_end.is_some() {
                self.keep_late_failure(failure);
            } else {
                self.activities.end_wait_with(failure);
            }
        }
        let ended = self.await_root_end().map(crate::run::Ended::value);
        let ended = self.leave_main(ended, false);
        let ended = self.trace_refusal.take().map_or(ended, Err);
        let path = std::mem::take(&mut self.program_path);
        let outcome = crate::conclude(self, ended, &path);
        // As on the thread that ends the program of a process that no fork made.
        crate::signal::block();
        let end = self.forked_end.expect("the program could fork");
        std::process::exit(end(&outcome))
    }
}

#[cfg(test)]
mod tests {
    /// A process that SysFork made ends with the status of a panic, not with 0: on the program's
    /// first thread, and on another one, where main runs while a wait for a FIFO keeps the first.
    #[test]
    fn a_panic_gives_a_forked_process_its_status() {
        // SysWait takes any child of the process, a command of another test's too.
        if !crate::test_process::alone("fork::tests::a_panic_gives_a_forked_process_its_status") {
            return;
        }
        let beside = "address system 'mkfifo' f\n.worker~new~start('reads', f)\n\
             call SysSleep 0.3\n";
        for before in ["", beside] {
            let source = format!(
                "f = SysTempFileName('/tmp/fork????')\n{before}\
                 if SysFork() = 0 then exit\n\
                 say SysWait() / 256\n\
                 address system 'test -p' f '&& echo >' f\n\
                 call SysFileDelete f\n\
                 ::class worker\n::method reads\nuse arg f\ncall linein f\n"
            );
            let outcome = crate::run_program_named(
                b"p",
                source.into_bytes(),
                crate::Invocation::none().with_forked_end(|_| panic!("a child's end")),
            );
            assert_eq!(
                (
                    String::from_utf8_lossy(&outcome.stdout).as_ref(),
                    outcome.exit_code
                ),
                ("101\n", 0),
                "{before:?} {}",
                String::from_utf8_lossy(&outcome.stderr)
            );
        }
    }

    /// SysFork is refused where main runs above another activity's wait, as it does when no thread
    /// is left: that activity's frames would be the child's. Main goes on, and so does the wait.
    // spec: util.sysfork.deviation.42
    #[test]
    fn main_above_another_activitys_wait_cannot_fork() {
        // As above, for SysWait.
        if !crate::test_process::alone("fork::tests::main_above_another_activitys_wait_cannot_fork")
        {
            return;
        }
        let source = "sem = .EventSemaphore~new\n\
             sorts = .sorts~new~start('go', sem)\n\
             call SysSleep 0.1\n\
             signal on syntax\n\
             say 'forked' SysFork()\n\
             exit\n\
             syntax: say condition('o')~message\n\
             sem~post\n\
             say sorts~result SysWait()\n\
             ::class sorts\n::method go\nuse arg sem\n\
             .array~of(2, 1)~sortWith(.waits~new(sem))\nreturn 'sorted'\n\
             ::class waits subclass Comparator\n\
             ::method init\nexpose sem\nuse arg sem\n\
             ::method compare\nexpose sem\nsem~wait\nreturn 1\n";
        let outcome = crate::run_program_without_threads(
            source,
            crate::Invocation::none().with_forked_end(|outcome| outcome.exit_code),
            crate::INTERPRETER_STACK_BYTES,
        );
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            "Failure in system service: SysFork cannot make a child process while another activity \
             waits below it on the same thread.\nsorted -1\n",
            "{}",
            String::from_utf8_lossy(&outcome.stderr)
        );
    }
}

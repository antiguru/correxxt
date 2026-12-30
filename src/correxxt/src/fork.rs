//! `SysFork`: a copy of the process in which the program goes on, on the one thread the copy has.

use crate::Interp;
use crate::error::Failure;
use crate::scheduler::Posted;

impl Interp {
    /// Forks: 0 in the child, its process id in the parent, -1 where the system makes none.
    /// `None` where the child could not go on with the program.
    pub(crate) fn fork_program(&mut self) -> Option<i32> {
        if self.forked_end.is_none() || !self.activities.main_on_top() {
            return None;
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
            self.pool.forget_threads();
            self.timer.rejoin();
            self.activities.leave_others();
            // The rest came from the threads that are gone, or is for the parent.
            let mut posted = self.timer.drain();
            posted.retain(|posted| matches!(posted, Posted::Input(_)));
            self.input.forget_read(posted.is_empty());
            self.timer.requeue(posted);
        }
        Some(pid)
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

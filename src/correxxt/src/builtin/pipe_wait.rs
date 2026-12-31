//! A pool thread that waits for the data of a pipe on Windows, whose polls take sockets alone. It
//! waits in a read of no bytes, which returns once the pipe has data or its writers have gone and
//! takes nothing from it.

use std::io::Read as _;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::signal::Interrupter;

/// The thread's read, which another thread can end.
pub(super) struct Reader {
    state: Mutex<State>,
    returned: Condvar,
    began: Instant,
}

#[derive(Default)]
struct State {
    stopped: bool,
    /// The thread, while it is in its read or about to enter it.
    reading: Option<Interrupter>,
    returned: Option<Instant>,
}

/// How often [`Reader::stop`] breaks the read off before it leaves the thread to it, and how long
/// it waits for the read's return each time. A second time is needed only where the first came
/// just before the thread entered the read.
const STOP_TRIES: u32 = 500;
const STOP_PAUSE: Duration = Duration::from_millis(1);

impl Reader {
    pub(super) fn new() -> Reader {
        Reader {
            state: Mutex::default(),
            returned: Condvar::new(),
            began: crate::sync::now(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until `pipe` has data or no writer, or [`Self::stop`] is called. It can also return
    /// before that, as after a write of no bytes, so the caller looks at the pipe again.
    pub(super) fn wait_for_data(&self, mut pipe: &std::fs::File) {
        {
            let mut state = self.state();
            if state.stopped {
                return;
            }
            state.reading = Some(Interrupter::here());
        }
        // An error, as at the end of the input, is the next read's to report.
        let _ = pipe.read(&mut []);
        let mut state = self.state();
        state.reading = None;
        state.returned = Some(crate::sync::now());
        self.returned.notify_all();
    }

    /// Ends the wait and returns once the thread has left its read. Another operation on the pipe
    /// would wait for that read. The thread is interrupted under the lock that it takes after the
    /// read, so that nothing else it does is broken off.
    ///
    /// Where Windows breaks the read off at none of the tries, or gave no handle of the thread to
    /// break it off with, this returns all the same. The thread then stays in its read, and the
    /// pipe's next operation waits behind it, until the pipe has data or no writer.
    pub(super) fn stop(&self) {
        let mut state = self.state();
        state.stopped = true;
        for _ in 0..STOP_TRIES {
            let Some(thread) = &state.reading else {
                return;
            };
            thread.interrupt();
            state = (self.returned.wait_timeout(state, STOP_PAUSE))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Whether the read has returned, and less than `limit` after it began.
    pub(super) fn returned_within(&self, limit: Duration) -> bool {
        (self.state().returned).is_some_and(|returned| returned - self.began < limit)
    }
}

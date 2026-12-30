//! Reads and writes of this process's standard streams.
//!
//! `std` holds a lock for each stream while a thread reads or writes it, for as long as the
//! system call lasts. A child that the host forks meanwhile finds that lock held for ever, so
//! here each process has locks of its own ([`crate::forks`]). Each write reaches the descriptor
//! before it answers, so nothing is left in `std`'s buffer.

use std::io;

#[cfg(unix)]
mod own {
    use std::io;
    use std::os::fd::{AsFd, BorrowedFd};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use crate::forks::PerProcess;

    static INPUT: PerProcess<Mutex<()>> = PerProcess::new(Mutex::default);
    static OUTPUT: PerProcess<Mutex<()>> = PerProcess::new(Mutex::default);
    static ERROR: PerProcess<Mutex<()>> = PerProcess::new(Mutex::default);

    fn turn(stream: &'static PerProcess<Mutex<()>>) -> MutexGuard<'static, ()> {
        stream.get().lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn read(buffer: &mut [u8]) -> io::Result<usize> {
        let _turn = turn(&INPUT);
        match rustix::io::read(io::stdin().as_fd(), buffer) {
            Err(rustix::io::Errno::BADF) => Ok(0),
            read => Ok(read?),
        }
    }

    pub(super) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
        write_output_since(crate::signal::halts(), bytes)
    }

    pub(super) fn write_last_output(bytes: &[u8]) -> io::Result<()> {
        let begun = crate::signal::halts();
        crate::signal::unblocked(|| write_output_since(begun, bytes))
    }

    pub(super) fn write_error_until_halted(bytes: &[u8]) -> io::Result<()> {
        let begun = COUNTED_FROM
            .with(std::cell::Cell::get)
            .unwrap_or_else(crate::signal::halts);
        write_error_since(begun, bytes)
    }

    std::thread_local! {
        /// The count of halting signals that this thread's writes to standard error go by
        /// ([`super::counting_from`]).
        static COUNTED_FROM: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn counting_from<R>(since: u32, write: impl FnOnce() -> R) -> R {
        // An outer scope's count stays.
        let outer = COUNTED_FROM.with(|cell| {
            let outer = cell.get();
            cell.set(Some(outer.unwrap_or(since)));
            outer
        });
        let answer = write();
        COUNTED_FROM.with(|cell| cell.set(outer));
        answer
    }

    pub(super) fn error_has_room() -> bool {
        const NOW: rustix::time::Timespec = rustix::time::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        takes_within(io::stderr().as_fd(), &NOW)
    }

    pub(super) fn write_last_error(bytes: &[u8]) -> io::Result<()> {
        let begun = crate::signal::halts();
        crate::signal::unblocked(|| write_error_since(begun, bytes))
    }

    pub(super) fn write_error_now(bytes: &[u8]) {
        let _turn = turn(&ERROR);
        let stderr = io::stderr();
        let fd = stderr.as_fd();
        let mut rest = bytes;
        while !rest.is_empty() {
            if !takes_soon(fd) {
                return;
            }
            match rustix::io::write(fd, at_once(rest)) {
                Ok(0) | Err(_) => return,
                Ok(written) => rest = &rest[written..],
            }
        }
    }

    /// How long a write goes on waiting for room once a halting signal has come: a reader that
    /// reads makes room within it, and one that reads nothing leaves the write to break off. A
    /// pipe reports room only for `PIPE_BUF` bytes, on Linux once a whole page of it is free, so
    /// a reader that takes 1 KiB every 50 ms makes room every 200 ms.
    const ROOM_AFTER_A_HALT: rustix::time::Timespec = rustix::time::Timespec {
        tv_sec: 0,
        tv_nsec: 500_000_000,
    };

    /// Whether `fd` takes a write within [`ROOM_AFTER_A_HALT`]: `poll` reports it ready for
    /// output, or reports an error or a hang-up, which the write then answers. A signal during the
    /// wait answers no, as a second halt.
    fn takes_soon(fd: BorrowedFd<'_>) -> bool {
        takes_within(fd, &ROOM_AFTER_A_HALT)
    }

    fn takes_within(fd: BorrowedFd<'_>, wait: &rustix::time::Timespec) -> bool {
        let mut ready = [rustix::event::PollFd::new(
            &fd,
            rustix::event::PollFlags::OUT,
        )];
        matches!(rustix::event::poll(&mut ready, Some(wait)), Ok(1))
    }

    /// The start of `bytes` that a descriptor that [`takes_soon`] takes without waiting: a pipe
    /// reported ready for output has room for `PIPE_BUF` bytes, and a file does not wait.
    fn at_once(bytes: &[u8]) -> &[u8] {
        &bytes[..bytes.len().min(libc::PIPE_BUF)]
    }

    /// [`super::write_output_until_halted`], which stops once the count of halting signals is no
    /// longer `begun`.
    fn write_output_since(begun: u32, bytes: &[u8]) -> io::Result<()> {
        let _turn = turn(&OUTPUT);
        write_since(io::stdout().as_fd(), begun, bytes)
    }

    /// [`write_output_since`] for standard error.
    fn write_error_since(begun: u32, bytes: &[u8]) -> io::Result<()> {
        let _turn = turn(&ERROR);
        write_since(io::stderr().as_fd(), begun, bytes)
    }

    /// Writes all of `bytes` to `fd`, or breaks off where `fd` takes nothing in time once the
    /// count of halting signals is no longer `begun`. A closed `fd` takes everything.
    pub(super) fn write_since(fd: BorrowedFd<'_>, begun: u32, bytes: &[u8]) -> io::Result<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            // Once a signal has come, the write goes on only as long as the output makes room: a
            // signal taken before a write that waits leaves nothing to interrupt it.
            let part = if crate::signal::halts() == begun {
                rest
            } else if takes_soon(fd) {
                at_once(rest)
            } else {
                return Err(io::Error::from_raw_os_error(libc::EINTR));
            };
            let written = if crate::signal::halts() == begun {
                let _watched = watch::Watched::start(begun);
                rustix::io::write(fd, part)
            } else {
                rustix::io::write(fd, part)
            };
            match written {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => rest = &rest[written..],
                Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::BADF) => return Ok(()),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// The watch on a write to standard output or standard error that may wait for room. A halting
    /// signal that a thread other than the writer takes, as a host's own thread can, leaves the
    /// write waiting: so while such a write lasts, a thread of its own looks every `SLICE` at the
    /// count of halting signals and, once it is no longer the one the write began with, signals
    /// the writer, which breaks the write off as a signal it takes itself does.
    mod watch {
        use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
        use std::time::Duration;

        use crate::forks::PerProcess;
        use crate::signal::Interrupter;

        /// How often the watch looks at the count of halting signals while a write lasts.
        const SLICE: Duration = Duration::from_millis(10);

        /// How often the watch signals one write before it leaves the write to wait, as for a
        /// host whose own handler of the signal restarts the write: with [`SLICE`], half a second.
        const TRIES: u32 = 50;

        /// How many slices the watch goes on looking after a write has ended before it waits to be
        /// woken: a write that follows within them is watched without a wake, which would cost
        /// each write of a steady output a switch to the watch's thread.
        const LINGER: u32 = 10;

        /// A write under the watch: its thread, the count of halting signals it began with, and
        /// how often the watch has signalled it.
        struct Writer {
            mark: u64,
            thread: Interrupter,
            begun: u32,
            tries: u32,
        }

        #[derive(Default)]
        struct State {
            /// The writes that last, one for each standard stream at most.
            writers: Vec<Writer>,
            /// The mark of the next write.
            next: u64,
            /// Whether this process's watch thread has started.
            started: bool,
            /// Whether the watch waits to be woken, rather than looking each [`SLICE`].
            idle: bool,
            /// The slices the watch has looked with no write to watch.
            quiet: u32,
        }

        static WATCH: PerProcess<(Mutex<State>, Condvar)> = PerProcess::new(Default::default);

        fn state() -> MutexGuard<'static, State> {
            WATCH.get().0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// A write under the watch, which ends when this is dropped.
        pub(super) struct Watched(u64);

        impl Watched {
            /// Puts this thread's write, begun with `begun` halting signals, under the watch;
            /// `None` where the watch's thread cannot be started, and the write runs unwatched.
            pub(super) fn start(begun: u32) -> Option<Watched> {
                let mut state = state();
                if !state.started {
                    correxxt_forks::thread::Builder::new()
                        .name("correxxt output watch".into())
                        .spawn(watch)
                        .ok()?;
                    state.started = true;
                }
                let mark = state.next;
                state.next = state.next.wrapping_add(1);
                state.writers.push(Writer {
                    mark,
                    thread: Interrupter::here(),
                    begun,
                    tries: 0,
                });
                if state.idle {
                    WATCH.get().1.notify_one();
                }
                Some(Watched(mark))
            }
        }

        impl Drop for Watched {
            fn drop(&mut self) {
                state().writers.retain(|writer| writer.mark != self.0);
            }
        }

        /// The watch thread: signals the writer, while one is watched, once a halting signal has
        /// come since its write began, and again each [`SLICE`] until the write has ended or
        /// [`TRIES`] signals have not ended it, since a signal that comes just before the write
        /// begins does not break it off. The writer is signalled under the lock that its write's
        /// end takes, so no signal reaches it after.
        fn watch() {
            crate::signal::block();
            let (lock, wake) = WATCH.get();
            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                let held = &mut *state;
                let looks = if held.writers.is_empty() {
                    held.quiet += 1;
                    held.quiet < LINGER
                } else {
                    held.quiet = 0;
                    let halts = crate::signal::halts();
                    let mut looks = false;
                    for writer in held
                        .writers
                        .iter_mut()
                        .filter(|writer| writer.tries < TRIES)
                    {
                        looks = true;
                        if halts != writer.begun {
                            writer.thread.interrupt();
                            writer.tries += 1;
                        }
                    }
                    looks
                };
                held.idle = !looks;
                state = if looks {
                    wake.wait_timeout(state, SLICE)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                } else {
                    let mut woken = wake.wait(state).unwrap_or_else(PoisonError::into_inner);
                    woken.idle = false;
                    woken.quiet = 0;
                    woken
                };
            }
        }
    }
}

#[cfg(not(unix))]
mod own {
    use std::io::{self, Read, Write};

    pub(super) fn read(buffer: &mut [u8]) -> io::Result<usize> {
        io::stdin().lock().read(buffer)
    }

    pub(super) fn write_output(bytes: &[u8]) -> io::Result<()> {
        let mut stdout = io::stdout();
        stdout.write_all(bytes).and_then(|()| stdout.flush())
    }

    pub(super) fn write_error(bytes: &[u8]) -> io::Result<()> {
        io::stderr().write_all(bytes)
    }

    pub(super) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
        write_output(bytes)
    }

    pub(super) fn write_last_output(bytes: &[u8]) -> io::Result<()> {
        write_output(bytes)
    }

    pub(super) fn write_error_until_halted(bytes: &[u8]) -> io::Result<()> {
        write_error(bytes)
    }

    pub(super) fn write_last_error(bytes: &[u8]) -> io::Result<()> {
        write_error(bytes)
    }

    pub(super) fn counting_from<R>(_since: u32, write: impl FnOnce() -> R) -> R {
        write()
    }

    pub(super) fn write_error_now(bytes: &[u8]) {
        let _ = write_error(bytes);
    }
}

/// How many halting signals the process has taken; 0 off Unix.
pub(crate) fn halts() -> u32 {
    #[cfg(unix)]
    return crate::signal::halts();
    #[cfg(not(unix))]
    return 0;
}

/// Reads what standard input has into `buffer`, waiting for the first byte: 0 at its end.
pub(crate) fn read_input(buffer: &mut [u8]) -> io::Result<usize> {
    own::read(buffer)
}

/// Writes all of `bytes` to standard output, but fails with `EINTR` once a halting signal has come
/// since the write began and the output then takes nothing for half a second. Such a signal
/// breaks off a write that waits for room in a pipe whose reader reads nothing: on the
/// interpreter's thread, which takes the signal without `SA_RESTART`, or through the watch where
/// another thread takes it; a write to a file, or to a pipe whose reader reads, still completes
/// (`r[instr.say.halt]`, `r[bif.charout.std.halt]`). A closed descriptor takes everything. Off
/// Unix the write is whole.
pub(crate) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
    own::write_output_until_halted(bytes)
}

/// [`write_output_until_halted`] for the write that comes after the program has ended, on a thread
/// that blocks the halting signals. They are unblocked for the write where the handlers are
/// installed, so that one sent while it waits breaks it off, and so does one that came since the
/// threads that took them have ended, which the unblock delivers, once the write would wait. Off
/// Unix the write is whole.
pub(crate) fn write_last_output(bytes: &[u8]) -> io::Result<()> {
    own::write_last_output(bytes)
}

/// Writes `bytes` to standard error as far as it takes them, for what a run reports once a signal
/// has broken off its last write: standard error may be the same full pipe, so the write stops
/// where it takes nothing for half a second. Off Unix the write is whole, and its failure is
/// dropped.
pub(crate) fn write_error_now(bytes: &[u8]) {
    own::write_error_now(bytes)
}

/// [`write_output_until_halted`] for standard error: what CHAROUT and
/// LINEOUT to `STDERR`, `.ERROR`, trace lines and error reports write (`r[bif.charout.std.halt]`).
/// Off Unix the write is whole.
pub(crate) fn write_error_until_halted(bytes: &[u8]) -> io::Result<()> {
    own::write_error_until_halted(bytes)
}

/// Runs `write`, in which a write to standard error through [`write_error_until_halted`] is broken
/// off by a halting signal that came since `since`, a count of halting signals ([`halts`]), where
/// the stream takes nothing for half a second. With the count of the signals whose HALT the
/// program has been given, a write that begins before it has taken a later one's, such as the
/// trace line of the clause that takes it, does not wait for room. Within another such scope the
/// outer count holds. Off Unix this runs `write`.
pub(crate) fn counting_from<R>(since: u32, write: impl FnOnce() -> R) -> R {
    own::counting_from(since, write)
}

/// [`counting_from`] with a count that says that a halting signal has come: a write to standard
/// error breaks off where the stream takes nothing for half a second. For what a HALT that no trap
/// takes leaves to write as it ends the program's code.
pub(crate) fn without_waiting<R>(write: impl FnOnce() -> R) -> R {
    own::counting_from(halts().wrapping_sub(1), write)
}

/// Whether standard error takes a write now. Off Unix it always does.
pub(crate) fn error_has_room() -> bool {
    #[cfg(unix)]
    return own::error_has_room();
    #[cfg(not(unix))]
    true
}

/// [`write_last_output`] for standard error.
pub(crate) fn write_last_error(bytes: &[u8]) -> io::Result<()> {
    own::write_last_error(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::fd::AsFd as _;

    /// A `begun` that is not the count of halting signals: one has come since the write began.
    fn halted_since() -> u32 {
        crate::signal::halts().wrapping_sub(1)
    }

    /// Output that a file takes without waiting is all written after a halting signal.
    #[test]
    fn a_halt_leaves_a_write_to_a_file_whole() {
        let path = std::env::temp_dir().join(format!("cx-halt-file-{}", std::process::id()));
        let file = std::fs::File::create(&path).expect("the file");
        let bytes = vec![b'x'; 200_000];
        super::own::write_since(file.as_fd(), halted_since(), &bytes).expect("written");
        drop(file);
        let written = std::fs::read(&path).expect("read back");
        let _ = std::fs::remove_file(&path);
        assert_eq!(written, bytes);
    }

    /// Output that a pipe's reader takes is all written after a halting signal, though the pipe
    /// fills on the way.
    #[test]
    fn a_halt_leaves_a_write_to_a_read_pipe_whole() {
        use std::io::Read as _;
        let (read, write) = rustix::pipe::pipe().expect("a pipe");
        let reader = std::thread::spawn(move || {
            let mut all = Vec::new();
            std::fs::File::from(read)
                .read_to_end(&mut all)
                .expect("read");
            all
        });
        let bytes = vec![b'x'; 1_000_000];
        super::own::write_since(write.as_fd(), halted_since(), &bytes).expect("written");
        drop(write);
        assert_eq!(reader.join().expect("the reader").len(), bytes.len());
    }

    /// A write to a full pipe whose reader reads nothing breaks off after a halting signal that
    /// came before it, where no signal is left to interrupt it.
    #[test]
    fn a_halt_breaks_off_a_write_to_a_full_pipe() {
        let (_read, write) = rustix::pipe::pipe().expect("a pipe");
        let flags = rustix::fs::fcntl_getfl(&write).expect("the flags");
        rustix::fs::fcntl_setfl(&write, flags | rustix::fs::OFlags::NONBLOCK).expect("nonblocking");
        while rustix::io::write(&write, &[0; 4096]).is_ok() {}
        rustix::fs::fcntl_setfl(&write, flags).expect("blocking");
        let error = super::own::write_since(write.as_fd(), halted_since(), b"more")
            .expect_err("broken off");
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
    }
}

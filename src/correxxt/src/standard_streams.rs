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

    /// A descriptor to write to. One that is closed takes everything, as `std`'s do.
    struct Descriptor<'a>(BorrowedFd<'a>);

    impl io::Write for Descriptor<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            match rustix::io::write(self.0, bytes) {
                Err(rustix::io::Errno::BADF) => Ok(bytes.len()),
                written => Ok(written?),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    pub(super) fn read(buffer: &mut [u8]) -> io::Result<usize> {
        let _turn = turn(&INPUT);
        match rustix::io::read(io::stdin().as_fd(), buffer) {
            Err(rustix::io::Errno::BADF) => Ok(0),
            read => Ok(read?),
        }
    }

    pub(super) fn write_output(bytes: &[u8]) -> io::Result<()> {
        let _turn = turn(&OUTPUT);
        io::Write::write_all(&mut Descriptor(io::stdout().as_fd()), bytes)
    }

    pub(super) fn write_error(bytes: &[u8]) -> io::Result<()> {
        let _turn = turn(&ERROR);
        io::Write::write_all(&mut Descriptor(io::stderr().as_fd()), bytes)
    }

    pub(super) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
        write_output_since(crate::signal::halts(), bytes)
    }

    pub(super) fn write_last_output(bytes: &[u8]) -> io::Result<()> {
        let begun = crate::signal::halts();
        crate::signal::unblocked(|| write_output_since(begun, bytes))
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
    /// reads makes room within it, and one that reads nothing leaves the write to break off.
    const ROOM_AFTER_A_HALT: rustix::time::Timespec = rustix::time::Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };

    /// Whether `fd` takes a write within [`ROOM_AFTER_A_HALT`]: `poll` reports it ready for
    /// output, or reports an error or a hang-up, which the write then answers. A signal during the
    /// wait answers no, as a second halt.
    fn takes_soon(fd: BorrowedFd<'_>) -> bool {
        let mut ready = [rustix::event::PollFd::new(
            &fd,
            rustix::event::PollFlags::OUT,
        )];
        matches!(
            rustix::event::poll(&mut ready, Some(&ROOM_AFTER_A_HALT)),
            Ok(1)
        )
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
            match rustix::io::write(fd, part) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => rest = &rest[written..],
                Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::BADF) => return Ok(()),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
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

    pub(super) fn write_error_now(bytes: &[u8]) {
        let _ = write_error(bytes);
    }
}

/// Reads what standard input has into `buffer`, waiting for the first byte: 0 at its end.
pub(crate) fn read_input(buffer: &mut [u8]) -> io::Result<usize> {
    own::read(buffer)
}

/// Writes all of `bytes` to standard output.
pub(crate) fn write_output(bytes: &[u8]) -> io::Result<()> {
    own::write_output(bytes)
}

/// [`write_output`], but failing with `EINTR` once a halting signal has come since the write
/// began and the output then takes nothing for a tenth of a second. Such a signal breaks off a
/// write that waits for room in a pipe whose reader reads nothing, on the interpreter's thread,
/// which takes the signal without `SA_RESTART`; a write to a file, or to a pipe whose reader
/// reads, still completes (`r[instr.say.halt]`, `r[bif.charout.std.halt]`). Off Unix this is
/// [`write_output`].
pub(crate) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
    own::write_output_until_halted(bytes)
}

/// [`write_output_until_halted`] for the write that comes after the program has ended, on a thread
/// that blocks the halting signals. They are unblocked for the write where the handlers are
/// installed, so that one sent while it waits breaks it off, and so does one that came since the
/// threads that took them have ended, which the unblock delivers, once the write would wait. Off
/// Unix this is [`write_output`].
pub(crate) fn write_last_output(bytes: &[u8]) -> io::Result<()> {
    own::write_last_output(bytes)
}

/// Writes `bytes` to standard error as far as it takes them, for what a run reports once a signal
/// has broken off its last write: standard error may be the same full pipe, so the write stops
/// where it takes nothing for a tenth of a second. Off Unix this is [`write_error`], whose
/// failure it drops.
pub(crate) fn write_error_now(bytes: &[u8]) {
    own::write_error_now(bytes)
}

/// Writes all of `bytes` to standard error.
pub(crate) fn write_error(bytes: &[u8]) -> io::Result<()> {
    own::write_error(bytes)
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

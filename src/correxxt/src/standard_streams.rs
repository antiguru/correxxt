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
        let begun = crate::signal::halts();
        let _turn = turn(&OUTPUT);
        let mut rest = bytes;
        while !rest.is_empty() {
            if crate::signal::halts() != begun {
                return Err(io::Error::from_raw_os_error(libc::EINTR));
            }
            match rustix::io::write(io::stdout().as_fd(), rest) {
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
/// began, which breaks off a write that waits for room in a pipe whose reader reads nothing on
/// the interpreter's thread, which takes the signal without `SA_RESTART`. A write that the system
/// ended short stops too (`r[instr.say.halt]`, `r[bif.charout.std.halt]`). Off Unix this is
/// [`write_output`].
pub(crate) fn write_output_until_halted(bytes: &[u8]) -> io::Result<()> {
    own::write_output_until_halted(bytes)
}

/// Writes all of `bytes` to standard error.
pub(crate) fn write_error(bytes: &[u8]) -> io::Result<()> {
    own::write_error(bytes)
}

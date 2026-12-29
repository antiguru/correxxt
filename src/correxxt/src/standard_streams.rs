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
}

/// Reads what standard input has into `buffer`, waiting for the first byte: 0 at its end.
pub(crate) fn read_input(buffer: &mut [u8]) -> io::Result<usize> {
    own::read(buffer)
}

/// Writes all of `bytes` to standard output.
pub(crate) fn write_output(bytes: &[u8]) -> io::Result<()> {
    own::write_output(bytes)
}

/// Writes all of `bytes` to standard error.
pub(crate) fn write_error(bytes: &[u8]) -> io::Result<()> {
    own::write_error(bytes)
}

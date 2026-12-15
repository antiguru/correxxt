//! The byte transport of a connected stream socket: what a `TCPSocket`
//! reads from and writes to, and what its waits poll.
//!
//! Every read, write, peek, count and wait of the stream goes through a
//! [`Transport`], so that what carries the bytes can change under a
//! connection that stays the same object: a plain socket, or a session over
//! it that turns the bytes it carries into others. The stream keeps its own
//! buffers and asks the transport only for bytes that have come and room for
//! bytes to go.
//!
//! Descriptors are non-blocking: a call that would block answers
//! [`WOULD_BLOCK`], and the stream parks until the descriptor answers the
//! readiness [`Transport::read_interest`] or [`Transport::write_interest`]
//! names.

use rustix::event::PollFlags;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{RecvFlags, Shutdown, SocketAddrAny};

use crate::builtin::rxsock_sys::{self, Os, SocketId};

/// What a non-blocking call answers where it would have to wait.
pub(crate) const WOULD_BLOCK: i32 = rustix::io::Errno::WOULDBLOCK.raw_os_error();

/// `EBADF`: what a call on a transport that has been closed answers.
#[cfg(unix)]
pub(crate) const EBADF: i32 = rustix::io::Errno::BADF.raw_os_error();
#[cfg(windows)]
pub(crate) const EBADF: i32 = windows_sys::Win32::Networking::WinSock::WSAENOTSOCK;

/// The most a read takes from the transport at once.
pub(crate) const READ_PIECE: usize = 256 * 1024;

/// The bytes a connection is carried by.
#[derive(Debug)]
pub(crate) enum Transport {
    /// The socket's own bytes.
    Plain(Plain),
}

/// A connected, non-blocking stream socket.
#[derive(Debug)]
pub(crate) struct Plain {
    socket: OwnedFd,
}

/// The number of an `rustix` error.
fn os(error: rustix::io::Errno) -> i32 {
    error.raw_os_error()
}

impl Plain {
    /// A connected socket, already non-blocking.
    pub(crate) fn new(socket: OwnedFd) -> Plain {
        Plain { socket }
    }
}

impl Transport {
    /// The descriptor a wait on the connection polls.
    pub(crate) fn id(&self) -> SocketId {
        match self {
            Transport::Plain(plain) => raw(&plain.socket),
        }
    }

    /// The descriptor itself, for the options the socket has.
    pub(crate) fn socket(&self) -> &OwnedFd {
        match self {
            Transport::Plain(plain) => &plain.socket,
        }
    }

    /// Appends to `into` what has come, at most `most` bytes, without
    /// waiting: the count taken, 0 at the end of the stream, or the error
    /// ([`WOULD_BLOCK`] where nothing has come).
    pub(crate) fn receive(&mut self, into: &mut Vec<u8>, most: usize) -> Os<usize> {
        match self {
            Transport::Plain(plain) => {
                let start = into.len();
                into.resize(start + most, 0);
                let received =
                    rustix::net::recv(&plain.socket, &mut into[start..], RecvFlags::empty());
                match received {
                    Ok((count, _)) => {
                        into.truncate(start + count);
                        Ok(count)
                    }
                    Err(error) => {
                        into.truncate(start);
                        Err(os(error))
                    }
                }
            }
        }
    }

    /// Sends what of `bytes` there is room for without waiting: the count
    /// sent, or the error ([`WOULD_BLOCK`] where there is no room).
    pub(crate) fn send(&mut self, bytes: &[u8]) -> Os<usize> {
        match self {
            Transport::Plain(plain) => {
                let flags = rxsock_sys::no_sigpipe_flags(plain.socket.as_fd());
                rustix::net::send(&plain.socket, bytes, flags).map_err(os)
            }
        }
    }

    /// The bytes that have come and can be read without waiting, as far as
    /// the transport can tell without reading them.
    pub(crate) fn arrived(&self) -> usize {
        match self {
            Transport::Plain(plain) => rustix::io::ioctl_fionread(&plain.socket)
                .ok()
                .and_then(|count| usize::try_from(count).ok())
                .unwrap_or(0),
        }
    }

    /// What a read that finds nothing waits for.
    pub(crate) fn read_interest(&self) -> PollFlags {
        PollFlags::IN
    }

    /// What a write that finds no room waits for.
    pub(crate) fn write_interest(&self) -> PollFlags {
        PollFlags::OUT
    }

    /// Tells the peer that nothing more is written.
    pub(crate) fn shutdown_output(&mut self) -> Os<()> {
        match self {
            Transport::Plain(plain) => {
                rustix::net::shutdown(&plain.socket, Shutdown::Write).map_err(os)
            }
        }
    }

    /// This end's address.
    pub(crate) fn local(&self) -> Option<SocketAddrAny> {
        rustix::net::getsockname(self.socket()).ok()
    }

    /// The peer's address.
    pub(crate) fn peer(&self) -> Option<SocketAddrAny> {
        rustix::net::getpeername(self.socket()).ok().flatten()
    }

    /// Drops the connection with a reset: nothing still to be sent goes.
    pub(crate) fn abort(self) {
        let socket = self.into_socket();
        let _ = rustix::net::sockopt::set_socket_linger(&socket, Some(std::time::Duration::ZERO));
        close(socket);
    }

    /// Closes the connection.
    pub(crate) fn close(self) {
        close(self.into_socket());
    }

    fn into_socket(self) -> OwnedFd {
        match self {
            Transport::Plain(plain) => plain.socket,
        }
    }
}

/// The number of `socket`, as waits name it.
pub(crate) fn raw(socket: &OwnedFd) -> SocketId {
    #[cfg(unix)]
    {
        use rustix::fd::AsRawFd as _;
        socket.as_raw_fd()
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket as _;
        socket.as_raw_socket()
    }
}

/// Closes `socket` once every wait of the process on it has been told: a
/// close from one activity ends another's wait on the socket
/// (`r[oosockets.tcpsocket.close.others]`).
pub(crate) fn close(socket: OwnedFd) {
    let id = raw(&socket);
    crate::builtin::rxsock::end_waits_on(id, move || drop(socket));
}

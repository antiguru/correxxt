//! The byte transport of a connected stream socket: what a `TCPSocket`
//! reads from and writes to, and what its waits poll.
//!
//! Every read, write, peek, count and wait of the stream goes through a
//! [`Transport`], so that what carries the bytes can change under a
//! connection that stays the same object: a plain socket, or a TLS session
//! over it ([`Secured`]) that turns the bytes it carries into others. The
//! stream keeps its own buffers and asks the transport only for bytes that
//! have come and room for bytes to go. A transport may hold output of its
//! own that it has taken and not yet written ([`Transport::holds_output`]),
//! which a write, `flush` and `close` wait for.
//!
//! Descriptors are non-blocking: a call that would block answers
//! [`WOULD_BLOCK`], and the stream parks until the descriptor answers the
//! readiness [`Transport::read_interest`] or [`Transport::write_interest`]
//! names.

use rustix::event::PollFlags;
use rustix::fd::{AsFd as _, OwnedFd};
use rustix::net::{RecvFlags, Shutdown, SocketAddrAny};

use super::secured::Secured;
use super::tls::failure::Failed;
use crate::builtin::rxsock_sys::{self, SocketId};

/// What a non-blocking call answers where it would have to wait.
pub(crate) const WOULD_BLOCK: i32 = rustix::io::Errno::WOULDBLOCK.raw_os_error();

/// `EBADF`: what a call on a transport that has been closed answers.
#[cfg(unix)]
pub(crate) const EBADF: i32 = rustix::io::Errno::BADF.raw_os_error();
#[cfg(windows)]
pub(crate) const EBADF: i32 = windows_sys::Win32::Networking::WinSock::WSAENOTSOCK;

/// `ECONNRESET`: the peer reset the connection.
pub(crate) const ECONNRESET: i32 = rustix::io::Errno::CONNRESET.raw_os_error();

/// `EPIPE`: the connection cannot take more output. Windows reports it as
/// an aborted connection.
#[cfg(unix)]
pub(crate) const EPIPE: i32 = rustix::io::Errno::PIPE.raw_os_error();
#[cfg(windows)]
pub(crate) const EPIPE: i32 = windows_sys::Win32::Networking::WinSock::WSAECONNABORTED;

/// `EIO`: what an I/O error that carries no system code answers. Winsock has
/// no such code, so Windows answers `WSAEINVAL`, which the package names and
/// files under the kind `OTHER`, as `EIO` is on other systems.
#[cfg(unix)]
pub(crate) const EIO: i32 = rustix::io::Errno::IO.raw_os_error();
#[cfg(windows)]
pub(crate) const EIO: i32 = windows_sys::Win32::Networking::WinSock::WSAEINVAL;

/// The most a read takes from the transport at once.
pub(crate) const READ_PIECE: usize = 256 * 1024;

/// The most a write hands the transport at once, so that a write that never has to wait looks at
/// its turn between pieces (`r[oosockets.index.timeouts.halt.long]`). One send of a whole long
/// string can run far past the turn: over loopback the kernel delivers to a reader that frees
/// room while the same send goes on, and a send of 600 MB took 0.75 s.
pub(crate) const WRITE_PIECE: usize = 256 * 1024;

/// What a call on a transport failed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The system's error number, [`WOULD_BLOCK`] where the call would wait.
    Os(i32),
    /// TLS failed.
    Tls(Failed),
}

/// What a call on a transport answers.
pub(crate) type Moved<T> = Result<T, Fault>;

/// The bytes a connection is carried by.
#[derive(Debug)]
pub(crate) enum Transport {
    /// The socket's own bytes.
    Plain(Plain),
    /// A TLS session's.
    Tls(Box<Secured>),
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
        raw(self.socket())
    }

    /// The descriptor itself, for the options the socket has.
    pub(crate) fn socket(&self) -> &OwnedFd {
        match self {
            Transport::Plain(plain) => &plain.socket,
            Transport::Tls(secured) => secured.socket(),
        }
    }

    /// Whether the bytes go through a TLS session.
    pub(crate) fn is_tls(&self) -> bool {
        matches!(self, Transport::Tls(_))
    }

    /// The TLS session, where the connection has one.
    pub(crate) fn secured(&mut self) -> Option<&mut Secured> {
        match self {
            Transport::Plain(_) => None,
            Transport::Tls(secured) => Some(secured),
        }
    }

    /// Appends to `into` what has come, at most `most` bytes, without
    /// waiting: the count taken, 0 at the end of the stream, or the error
    /// ([`WOULD_BLOCK`] where nothing has come).
    pub(crate) fn receive(&mut self, into: &mut Vec<u8>, most: usize) -> Moved<usize> {
        match self {
            Transport::Tls(secured) => secured.receive(into, most),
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
                        Err(Fault::Os(os(error)))
                    }
                }
            }
        }
    }

    /// Sends what of `bytes` there is room for without waiting, at most
    /// [`WRITE_PIECE`]: the count sent, or the error ([`WOULD_BLOCK`] where
    /// there is no room).
    pub(crate) fn send(&mut self, bytes: &[u8]) -> Moved<usize> {
        let bytes = &bytes[..bytes.len().min(WRITE_PIECE)];
        match self {
            Transport::Plain(plain) => {
                let flags = rxsock_sys::no_sigpipe_flags(plain.socket.as_fd());
                rustix::net::send(&plain.socket, bytes, flags).map_err(|error| Fault::Os(os(error)))
            }
            Transport::Tls(secured) => secured.send(bytes),
        }
    }

    /// Whether the transport holds output it has taken and not yet written,
    /// which a write waits for before it is done.
    pub(crate) fn holds_output(&self) -> bool {
        match self {
            Transport::Plain(_) => false,
            Transport::Tls(secured) => secured.holds_output(),
        }
    }

    /// Writes out what the transport holds, without waiting: whether nothing
    /// is held any more.
    pub(crate) fn flush(&mut self) -> Moved<bool> {
        match self {
            Transport::Plain(_) => Ok(true),
            Transport::Tls(secured) => secured.flush(),
        }
    }

    /// Has the transport tell the peer that nothing more is written, as part
    /// of what it holds: TLS's `close_notify`. A plain socket says it with
    /// [`Transport::shutdown_output`] alone.
    pub(crate) fn end_output(&mut self) {
        if let Transport::Tls(secured) = self {
            secured.end_output();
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
            Transport::Tls(secured) => secured.arrived(),
        }
    }

    /// What a read that finds nothing waits for.
    pub(crate) fn read_interest(&self) -> PollFlags {
        match self {
            Transport::Plain(_) => PollFlags::IN,
            Transport::Tls(secured) => secured.read_interest(),
        }
    }

    /// What a write that finds no room waits for.
    pub(crate) fn write_interest(&self) -> PollFlags {
        match self {
            Transport::Plain(_) => PollFlags::OUT,
            Transport::Tls(secured) => secured.write_interest(),
        }
    }

    /// Tells the peer that nothing more is written.
    pub(crate) fn shutdown_output(&mut self) -> Moved<()> {
        match self {
            Transport::Plain(plain) => rustix::net::shutdown(&plain.socket, Shutdown::Write)
                .map_err(|error| Fault::Os(os(error))),
            Transport::Tls(secured) => secured.shutdown_output(),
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

    /// Drops the connection with a reset: nothing still to be sent goes, TLS's
    /// goodbye neither.
    pub(crate) fn abort(self) {
        let socket = self.into_socket();
        let _ = rustix::net::sockopt::set_socket_linger(&socket, Some(std::time::Duration::ZERO));
        close(socket);
    }

    /// Closes the connection, after TLS's goodbye as far as it goes without
    /// waiting, and drops what had come and was not read, so the peer sees
    /// the end of the stream and not a reset
    /// (`r[oosockets.tcpsocket.close.unread]`).
    pub(crate) fn close(self) {
        let socket = match self {
            Transport::Plain(plain) => plain.socket,
            Transport::Tls(mut secured) => {
                secured.say_goodbye();
                secured.into_socket()
            }
        };
        discard_unread(&socket);
        close(socket)
    }

    /// The socket, without a goodbye.
    pub(crate) fn into_socket(self) -> OwnedFd {
        match self {
            Transport::Plain(plain) => plain.socket,
            Transport::Tls(secured) => secured.into_socket(),
        }
    }
}

/// The most bytes [`discard_unread`] takes in.
pub(crate) const DISCARD_AT_MOST: usize = 1024 * 1024;

/// Takes in and drops what has come and was not read, without waiting. A
/// socket closed with bytes unread makes the system reset the connection,
/// where the peer is to see the close as the end of the stream
/// (`r[oosockets.index.errors.kind]`). What keeps coming after the bound is
/// left, as a peer that never stops sending is not waited for.
fn discard_unread(socket: &OwnedFd) {
    let mut piece = [0u8; 16 * 1024];
    let mut taken = 0;
    while taken < DISCARD_AT_MOST {
        match rustix::net::recv(socket, &mut piece, RecvFlags::empty()) {
            Ok((0, _)) | Err(_) => return,
            Ok((count, _)) => taken += count,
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

#[cfg(test)]
mod tests;

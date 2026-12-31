//! What differs from one host system to the next. Each concern is one
//! function with an implementation per host, chosen by `cfg`, so a port adds
//! an implementation beside the others and no caller changes. The raw calls
//! some hosts need, where no safe crate offers them, are in [`sys`].
//!
//! The hosts are Linux and Apple's systems. On Linux the `cfg` arms say
//! `linux` or `android`, and the other arm of a pair is Apple's; a new host
//! adds its own arm to each pair and its name to the check below.

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
compile_error!(
    "correxxt builds for Linux and Apple's systems only; a new host adds its implementations to \
     host.rs"
);

use std::ffi::CStr;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::process::Child;

use rustix::net::SendFlags;

mod processes;
mod sys;

pub(crate) use processes::interrupt_command;

/// The flags of a send on `socket` that keep it from raising `SIGPIPE`: on
/// Linux the send says so itself.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn no_sigpipe_flags(_socket: BorrowedFd<'_>) -> SendFlags {
    SendFlags::NOSIGNAL
}

/// The flags of a send on `socket` that keep it from raising `SIGPIPE`. No
/// send can say so here, so the socket is set to answer `EPIPE` before every
/// send, since it may be one the interpreter did not make and an embedding
/// program may have restored `SIGPIPE`. Apple's kernel refuses the option on
/// a socket whose connection has ended, with `EINVAL`; the send then goes
/// ahead, so that it answers the host's own failure. A socket the interpreter
/// made had the option set when it was made ([`prepare_socket`]), so only a
/// socket from elsewhere, already ended, in a process that does not ignore
/// `SIGPIPE`, can still raise it.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn no_sigpipe_flags(socket: BorrowedFd<'_>) -> SendFlags {
    let _ = rustix::net::sockopt::set_socket_nosigpipe(socket, true);
    SendFlags::empty()
}

/// Readies a socket the interpreter has just made or accepted: where no send
/// can keep it from raising `SIGPIPE`, it answers `EPIPE` instead for its
/// whole life.
#[cfg(any(target_os = "linux", target_os = "android"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the socket option can fail on other hosts"
)]
pub(crate) fn prepare_socket(_socket: BorrowedFd<'_>) -> rustix::io::Result<()> {
    Ok(())
}

/// Readies a socket the interpreter has just made or accepted: where no send
/// can keep it from raising `SIGPIPE`, it answers `EPIPE` instead for its
/// whole life.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn prepare_socket(socket: BorrowedFd<'_>) -> rustix::io::Result<()> {
    rustix::net::sockopt::set_socket_nosigpipe(socket, true)
}

/// A new socket of `family`, `kind` and `protocol`, made close-on-exec so that
/// no command the program runs inherits it (`r[rxsock.sockets.inherit]`).
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn socket(
    family: rustix::net::AddressFamily,
    kind: rustix::net::SocketType,
    protocol: Option<rustix::net::Protocol>,
) -> rustix::io::Result<rustix::fd::OwnedFd> {
    rustix::net::socket_with(family, kind, rustix::net::SocketFlags::CLOEXEC, protocol)
}

/// A new socket of `family`, `kind` and `protocol`, made close-on-exec so that
/// no command the program runs inherits it (`r[rxsock.sockets.inherit]`).
/// The host sets the flag in a call of its own, so under [`creating`].
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn socket(
    family: rustix::net::AddressFamily,
    kind: rustix::net::SocketType,
    protocol: Option<rustix::net::Protocol>,
) -> rustix::io::Result<rustix::fd::OwnedFd> {
    creating(|| {
        let socket = rustix::net::socket(family, kind, protocol)?;
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)?;
        Ok(socket)
    })
}

/// A connection accepted on `listener`, made close-on-exec as [`socket`] makes
/// a socket, and the peer's address.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn accept(
    listener: BorrowedFd<'_>,
) -> rustix::io::Result<(rustix::fd::OwnedFd, Option<rustix::net::SocketAddrAny>)> {
    rustix::net::acceptfrom_with(listener, rustix::net::SocketFlags::CLOEXEC)
}

/// A connection accepted on `listener`, made close-on-exec as [`socket`] makes
/// a socket, and the peer's address.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn accept(
    listener: BorrowedFd<'_>,
) -> rustix::io::Result<(rustix::fd::OwnedFd, Option<rustix::net::SocketAddrAny>)> {
    creating(|| {
        let (socket, address) = rustix::net::acceptfrom(listener)?;
        rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC)?;
        Ok((socket, address))
    })
}

/// Whether `socket` is listening for connections; `false` where that cannot be
/// read.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn is_listening(socket: BorrowedFd<'_>) -> bool {
    rustix::net::sockopt::socket_acceptconn(socket).unwrap_or(false)
}

/// Whether `socket` is listening for connections; `false` where that cannot be
/// read.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn is_listening(socket: BorrowedFd<'_>) -> bool {
    nix::sys::socket::getsockopt(&socket, nix::sys::socket::sockopt::AcceptConn).unwrap_or(false)
}

/// Whether `poll` reports a stream socket with no peer as hung up. Linux's
/// does; Apple's does not, and other hosts are not relied on to.
pub(crate) const POLL_HANGS_UP_UNCONNECTED: bool =
    cfg!(any(target_os = "linux", target_os = "android"));

/// What a wait for a connection under way asks `poll` for. Linux reports a
/// refused connection as writable and in error; Apple's reports it as hung up
/// alone, which `rxsock::answers` reads as an answer to a wait for
/// readability only. Asking for both ends the wait on either host.
pub(crate) const CONNECT_WAIT_EVENTS: rustix::event::PollFlags =
    if cfg!(any(target_os = "linux", target_os = "android")) {
        rustix::event::PollFlags::OUT
    } else {
        rustix::event::PollFlags::OUT.union(rustix::event::PollFlags::IN)
    };

/// Whether a socket `accept` answers takes the listening socket's
/// `O_NONBLOCK`. Linux's starts without it, whatever the listening socket's
/// mode; Apple's systems and the BSDs copy it.
pub(crate) const ACCEPT_INHERITS_NONBLOCK: bool =
    !cfg!(any(target_os = "linux", target_os = "android"));

/// The process's descriptor table as `select` sees it, taken once for a
/// call: `select` looks at an open descriptor always, and at a closed one
/// where it lies inside the table, which makes `select` answer `EBADF`. One
/// past the table, and a negative number, is never ready and no error.
pub(crate) struct SelectTable {
    /// The table's size, `FDSize` in `/proc/self/status`.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    size: i32,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
impl SelectTable {
    /// The table as it is now.
    pub(crate) fn now() -> SelectTable {
        let size = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix("FDSize:"))
                    .and_then(|size| size.trim().parse().ok())
            })
            .unwrap_or(i32::MAX);
        SelectTable { size }
    }

    /// Whether `select` looks at the descriptor numbered `fd`.
    pub(crate) fn reaches(&self, fd: i32) -> bool {
        (0..self.size).contains(&fd)
    }
}

/// Apple's kernel does not say how large its table has grown, so a closed
/// descriptor is put to `select` itself; one at or above `FD_SETSIZE`, which
/// that `select` refuses with `EINVAL`, is taken to be past the table.
#[cfg(target_vendor = "apple")]
impl SelectTable {
    /// The table as it is now.
    pub(crate) fn now() -> SelectTable {
        SelectTable {}
    }

    /// Whether `select` looks at the descriptor numbered `fd`.
    #[expect(
        clippy::unused_self,
        reason = "the table is read when it is asked, not when it is taken"
    )]
    pub(crate) fn reaches(&self, fd: i32) -> bool {
        // `select` first: a number closed when it asks and opened again before
        // the second question is then open, and reached, either way. Only a
        // close racing the call itself can differ from `select`, as it can in C.
        fd >= 0 && (sys::select_rejects(fd) || sys::is_open(fd))
    }
}

/// How many bytes a read of `file` finds at once, where the host counts them
/// in a way to trust; `None` where it does not, and the caller then asks a
/// `poll`.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn bytes_waiting(file: BorrowedFd<'_>) -> Option<u64> {
    rustix::io::ioctl_fionread(file).ok()
}

/// How many bytes a read of `file` finds at once, where the host counts them
/// in a way to trust; `None` where it does not, and the caller then asks a
/// `poll`. Apple's `FIONREAD` on a FIFO open for both reading and writing
/// counts 0 with bytes waiting, so a 0 there is not trusted.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn bytes_waiting(file: BorrowedFd<'_>) -> Option<u64> {
    let count = rustix::io::ioctl_fionread(file).ok()?;
    let fifo = || {
        rustix::fs::fstat(file).is_ok_and(|stat| {
            rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Fifo
        })
    };
    (count > 0 || !fifo()).then_some(count)
}

/// Starts a child process with `spawn`, while no descriptor of the process's
/// own is half made: one the child would inherit before it is set
/// close-on-exec (`correxxt_rxapi::inheritance`, whose lock the API client
/// takes as well).
pub(crate) use correxxt_rxapi::inheritance::spawning;

// Makes descriptors with `create`, which sets them close-on-exec, so that no
// child `spawning` starts meanwhile inherits them.
use correxxt_rxapi::inheritance::creating;

/// Whether [`case_sensitive`] depends on its path, so that finding the file system that holds a path
/// is worth a system call.
pub(crate) const CASE_VARIES: bool = cfg!(target_vendor = "apple");

/// Whether the file system that holds the existing file `path` tells names apart by their case
/// (`class.file.iscasesensitive`). Apple's systems ask the file system, and the file systems of the
/// other Unix-like systems do.
pub(crate) fn case_sensitive(path: &std::path::Path) -> bool {
    #[cfg(target_vendor = "apple")]
    return sys::case_sensitive(path).unwrap_or(true);
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = path;
        true
    }
}

/// Under a limit on the process's address space, caps the C library's malloc
/// arenas at two, unless `MALLOC_ARENA_MAX` sets them. glibc otherwise
/// reserves up to eight arenas of 64 MiB for each core as threads allocate, so
/// that under a limit of 8 GB a burst of blocked native calls found no room for
/// their threads' stacks; with two the burst runs as without a limit (#2312).
/// Only the `rexx` program does this: a program that embeds the interpreter
/// owns its allocator's settings.
pub(crate) fn fit_malloc_to_address_limit() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if rustix::process::getrlimit(rustix::process::Resource::As)
        .current
        .is_some()
        && std::env::var_os("MALLOC_ARENA_MAX").is_none()
    {
        let _ = sys::cap_malloc_arenas(2);
    }
}

/// A pipe of the interpreter's own, its two ends close-on-exec, as `(read,
/// write)`; no child process inherits either. Where there is no `pipe2`,
/// `std` sets the flag apart from the call, so the pipe is made while
/// [`spawning`] waits.
pub(crate) fn pipe() -> std::io::Result<(std::io::PipeReader, std::io::PipeWriter)> {
    creating(std::io::pipe)
}

/// A connected pair of Unix stream sockets of the interpreter's own, both
/// close-on-exec, made as [`pipe`] makes its pipe.
pub(crate) fn unix_stream_pair() -> std::io::Result<(
    std::os::unix::net::UnixStream,
    std::os::unix::net::UnixStream,
)> {
    creating(std::os::unix::net::UnixStream::pair)
}

/// `bits` as the host's `mode_t`, cut to its width as C's conversion cuts it.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn raw_mode(bits: u32) -> rustix::fs::RawMode {
    bits
}

/// `bits` as the host's `mode_t`, cut to its width as C's conversion cuts it.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn raw_mode(bits: u32) -> rustix::fs::RawMode {
    let [low, high, _, _] = bits.to_le_bytes();
    rustix::fs::RawMode::from_le_bytes([low, high])
}

/// A `mode_t`, as 32 bits whatever the host's width.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn mode_bits(raw: rustix::fs::RawMode) -> u32 {
    raw
}

/// A `mode_t`, as 32 bits whatever the host's width.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn mode_bits(raw: rustix::fs::RawMode) -> u32 {
    u32::from(raw)
}

/// `bits` as the mode argument of `access`, its bits kept as C's conversion
/// keeps them. Under Miri `rustix` takes them as the C library does.
#[cfg(all(any(target_os = "linux", target_os = "android"), not(miri)))]
pub(crate) fn access_mode(bits: u32) -> rustix::fs::Access {
    rustix::fs::Access::from_bits_retain(bits)
}

/// `bits` as the mode argument of `access`, its bits kept as C's conversion
/// keeps them.
#[cfg(any(not(any(target_os = "linux", target_os = "android")), miri))]
pub(crate) fn access_mode(bits: u32) -> rustix::fs::Access {
    rustix::fs::Access::from_bits_retain(i32::from_ne_bytes(bits.to_ne_bytes()))
}

/// Drops the process's supplementary groups.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn drop_supplementary_groups() -> nix::Result<()> {
    nix::unistd::setgroups(&[])
}

/// Whether a directory entry's `name` matches the wildcard `pattern`, as the
/// host's `fnmatch` decides it, in either case under `caseless`. A backslash
/// escapes nothing, and a leading period needs no period in the pattern.
pub(crate) fn name_matches(pattern: &CStr, name: &CStr, caseless: bool) -> bool {
    let case = if caseless { libc::FNM_CASEFOLD } else { 0 };
    sys::fnmatch(pattern, name, libc::FNM_NOESCAPE | case) == 0
}

/// Drops the process's supplementary groups. `nix` has no `setgroups` for
/// Apple's systems, so the call is [`sys`]'s.
#[cfg(target_vendor = "apple")]
pub(crate) fn drop_supplementary_groups() -> nix::Result<()> {
    sys::setgroups_none()
}

/// A descriptor that becomes readable once `child` has ended, and stays
/// readable; it reaps nothing. `None` where the host cannot say, and the
/// caller then waits for the child's pipes to close instead.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn exit_watch(child: &Child) -> Option<OwnedFd> {
    let pid = rustix::process::Pid::from_raw(i32::try_from(child.id()).ok()?)?;
    rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).ok()
}

/// A descriptor that becomes readable once `child` has ended, and stays
/// readable; it reaps nothing. A `kqueue` holding the child's exit event,
/// which stays pending since nothing collects it. A child that has already
/// ended cannot be registered, and is answered by a pipe that holds a byte;
/// so is one that the kernel registered while it was ending, which may never
/// post the event, and which `waitid` without reaping finds ended once the
/// registration is in place. Where `waitid` cannot say (a process that lets
/// its children be reaped unasked), the registration stands.
#[cfg(target_vendor = "apple")]
pub(crate) fn exit_watch(child: &Child) -> Option<OwnedFd> {
    use nix::errno::Errno;
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};
    let queue = creating(|| {
        let queue = Kqueue::new().ok()?;
        rustix::io::fcntl_setfd(&queue, rustix::io::FdFlags::CLOEXEC).ok()?;
        Some(queue)
    })?;
    let exit = KEvent::new(
        usize::try_from(child.id()).ok()?,
        EventFilter::EVFILT_PROC,
        EvFlags::EV_ADD,
        FilterFlag::NOTE_EXIT,
        0,
        0,
    );
    let ended = || {
        let pid = rustix::process::Pid::from_raw(i32::try_from(child.id()).ok()?)?;
        let options = rustix::process::WaitIdOptions::EXITED
            | rustix::process::WaitIdOptions::NOHANG
            | rustix::process::WaitIdOptions::NOWAIT;
        Some(
            rustix::process::waitid(rustix::process::WaitId::Pid(pid), options)
                .ok()?
                .is_some(),
        )
    };
    match queue.kevent(&[exit], &mut [], None) {
        Ok(_) if ended() != Some(true) => Some(queue.into()),
        Ok(_) | Err(Errno::ESRCH) => {
            let (read, write) = pipe().ok()?;
            rustix::io::write(&write, &[1]).ok()?;
            Some(read.into())
        }
        Err(_) => None,
    }
}

/// How often a wait for a FIFO on Apple's systems looks again whether its writers have gone.
#[cfg(target_vendor = "apple")]
const FIFO_LOOK_MILLISECONDS: isize = 100;

/// A descriptor that becomes readable once the FIFO `fifo` has data, or once
/// [`FIFO_LOOK_MILLISECONDS`] have passed, which a wait polls in its place: a `kqueue` holding the
/// FIFO's read event and a timer. Neither a `poll` of the FIFO nor its read event reports on
/// Apple's systems that the writers have gone, so the timer wakes the wait for a read that learns
/// it ([`read_without_waiting`]). The FIFO must stay open while the descriptor is in use: closing
/// it drops the event.
#[cfg(target_vendor = "apple")]
pub(crate) fn fifo_watch(fifo: std::os::fd::BorrowedFd<'_>) -> Option<OwnedFd> {
    use nix::sys::event::{EvFlags, EventFilter, FilterFlag, KEvent, Kqueue};
    use std::os::fd::AsRawFd as _;
    let queue = creating(|| {
        let queue = Kqueue::new().ok()?;
        rustix::io::fcntl_setfd(&queue, rustix::io::FdFlags::CLOEXEC).ok()?;
        Some(queue)
    })?;
    let read = KEvent::new(
        usize::try_from(fifo.as_raw_fd()).ok()?,
        EventFilter::EVFILT_READ,
        EvFlags::EV_ADD,
        FilterFlag::empty(),
        0,
        0,
    );
    // The read event never fires when the writers go, so a timer wakes the wait for the read
    // that learns it ([`read_without_waiting`]).
    let tick = KEvent::new(
        0,
        EventFilter::EVFILT_TIMER,
        EvFlags::EV_ADD,
        FilterFlag::empty(),
        FIFO_LOOK_MILLISECONDS,
        0,
    );
    queue.kevent(&[read, tick], &mut [], None).ok()?;
    Some(queue.into())
}

/// What [`read_without_waiting`] found.
#[cfg(target_vendor = "apple")]
pub(crate) enum Unwaited {
    /// A byte, now taken from the file.
    Byte(u8),
    /// The end of input, or an error, which the next read answers.
    End,
    /// Nothing yet: a read would wait.
    Nothing,
}

/// Reads one byte of `file` without waiting for it, setting the file's description
/// non-blocking for that read alone.
#[cfg(target_vendor = "apple")]
pub(crate) fn read_without_waiting(file: &std::fs::File) -> Unwaited {
    use rustix::fs::OFlags;
    let Ok(flags) = rustix::fs::fcntl_getfl(file) else {
        return Unwaited::End;
    };
    if rustix::fs::fcntl_setfl(file, flags | OFlags::NONBLOCK).is_err() {
        return Unwaited::End;
    }
    let mut byte = [0u8];
    let read = rustix::io::read(file, &mut byte);
    let _ = rustix::fs::fcntl_setfl(file, flags);
    match read {
        Ok(1) => Unwaited::Byte(byte[0]),
        Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => Unwaited::Nothing,
        Ok(_) | Err(_) => Unwaited::End,
    }
}

/// Whether `file` is a FIFO.
#[cfg(target_vendor = "apple")]
pub(crate) fn is_fifo(file: std::os::fd::BorrowedFd<'_>) -> bool {
    rustix::fs::fstat(file).is_ok_and(|stat| {
        rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Fifo
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;
    use std::os::fd::{AsFd as _, AsRawFd as _};

    use super::{SelectTable, bytes_waiting, name_matches, no_sigpipe_flags};

    /// A send on a socket the interpreter did not make is kept from raising
    /// `SIGPIPE` all the same: by the send's own flag on Linux, and by the
    /// option the send path sets on the socket elsewhere.
    #[test]
    fn a_send_on_any_socket_is_kept_from_raising_sigpipe() {
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().expect("a socket pair");
        let flags = no_sigpipe_flags(socket.as_fd());
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(flags, rustix::net::SendFlags::NOSIGNAL);
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            assert_eq!(flags, rustix::net::SendFlags::empty());
            assert_eq!(
                rustix::net::sockopt::socket_nosigpipe(&socket),
                Ok(true),
                "SO_NOSIGPIPE"
            );
        }
    }

    /// A child that has ended but is not reaped is watched by a descriptor
    /// that is readable at once, and the watch leaves it to be reaped.
    #[test]
    fn an_ended_child_is_watched_as_ended() {
        use rustix::process::{Pid, WaitId, WaitIdOptions};
        let mut child = std::process::Command::new("true")
            .spawn()
            .expect("true runs");
        let pid = Pid::from_raw(i32::try_from(child.id()).expect("a pid")).expect("a pid");
        let not_reaping = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        rustix::process::waitid(WaitId::Pid(pid), not_reaping).expect("the child ends");
        let watch = super::exit_watch(&child).expect("a watch");
        let mut fds = [rustix::event::PollFd::new(
            &watch,
            rustix::event::PollFlags::IN,
        )];
        let zero = rustix::event::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(rustix::event::poll(&mut fds, Some(&zero)), Ok(1));
        assert!(child.wait().expect("the child is reaped").success());
    }

    /// A descriptor just closed lies inside the table, which grew to hold it,
    /// so `select` looks at it (and answers `EBADF`); a negative one never.
    #[test]
    fn select_looks_at_a_descriptor_just_closed() {
        let (read, write) = rustix::pipe::pipe().expect("a pipe");
        let highest = read.as_raw_fd().max(write.as_raw_fd());
        let table = SelectTable::now();
        assert!(table.reaches(read.as_raw_fd()));
        drop((read, write));
        let table = SelectTable::now();
        assert!(table.reaches(highest), "closed descriptor {highest}");
        assert!(!table.reaches(-1));
    }

    /// A count of 0 is trusted where the host's count is, so a terminal's end
    /// of file is never read to learn there is no data: on Linux for every
    /// device, and on Apple's systems for all but a FIFO, which a pipe is
    /// there. A count above 0 is trusted everywhere.
    #[test]
    fn an_empty_count_is_trusted_but_for_an_apple_fifo() {
        let (read, write) = rustix::pipe::pipe().expect("a pipe");
        let empty_pipe = if cfg!(any(target_os = "linux", target_os = "android")) {
            Some(0)
        } else {
            None
        };
        assert_eq!(bytes_waiting(read.as_fd()), empty_pipe);
        rustix::io::write(&write, b"abc").expect("a write");
        assert_eq!(bytes_waiting(read.as_fd()), Some(3));

        let (socket, _peer) = std::os::unix::net::UnixStream::pair().expect("a socket pair");
        assert_eq!(bytes_waiting(socket.as_fd()), Some(0));
    }

    #[test]
    fn a_name_matches_as_fnmatch_decides() {
        let matches = |pattern: &CStr, name: &CStr| name_matches(pattern, name, false);
        assert!(matches(c"*.t?t", c"one.txt"));
        assert!(!matches(c"*.t?t", c"one.TXT"));
        assert!(name_matches(c"*.t?t", c"one.TXT", true));
        assert!(matches(c"*", c".hidden"));
        assert!(matches(c"\\*", c"\\x"));
        assert!(!matches(c"\\*", c"*"));
        // Each string ends at its NUL, whatever follows it in memory.
        let head = |bytes| CStr::from_bytes_until_nul(bytes).expect("a NUL");
        assert!(matches(head(b"on\0*\0"), head(b"on\0e\0")));
        assert!(!matches(head(b"on\0*\0"), c"one"));
    }

    /// Apple's `FIONREAD` on a FIFO open for reading and writing counts 0
    /// with bytes waiting, so an empty count there is not trusted.
    #[cfg(target_vendor = "apple")]
    #[test]
    fn a_fifo_count_of_zero_is_not_trusted_on_apple() {
        use std::hash::BuildHasher as _;
        let unique = std::hash::RandomState::new().hash_one(std::process::id());
        let path = std::env::temp_dir().join(format!("host-fifo-{unique:016x}"));
        // Neither `rustix` nor this crate's `nix` features make a FIFO on Apple's systems.
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "a FIFO");
        let fifo = rustix::fs::open(&path, rustix::fs::OFlags::RDWR, rustix::fs::Mode::empty())
            .expect("the FIFO, open both ways");
        let _ = std::fs::remove_file(&path);
        assert_eq!(bytes_waiting(fifo.as_fd()), None);
    }
}

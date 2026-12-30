//! The `rxsock` extension library, run in Rust: the IPv4 socket routines
//! `docs/design/extensions.md` describes.
//!
//! A socket is its descriptor number. Each call borrows the number for the call
//! ([`rxsock_sys::with_socket`]) and makes its OS calls through `rustix` or
//! `nix` on the borrow; the options neither names go through [`rxsock_sys`]'s
//! raw `getsockopt` and `setsockopt`. Most routines set `errno` and `h_errno` in
//! the caller's variables (`report`); the `errno` is also kept on the activity
//! for `SockSock_Errno`.
//!
//! `SockAccept`, `SockConnect`, `SockRecv`, `SockRecvFrom` and `SockSelect`
//! wait without holding up the other activities: a call that would block
//! parks its activity and hands its sockets and deadline to the process's
//! socket reactor ([`rxsock_wait`]), one thread serving every wait of every
//! interpreter, and the OS call is made once the reactor has posted that
//! the sockets are ready or the deadline has passed. A halt or the
//! interpreter's end cancels the registration, so the wait ends at once.
//! Where the platform has no reactor, a pool thread `poll`s the sockets
//! together with a cancel descriptor instead (`wait_off_baton`); where no
//! thread can be had either (the pool configured inline, or the simulation
//! mode), the activity parks on a short sleep whose re-test polls the
//! sockets (`wait_again`).

mod hosts;

use super::rxsock_wait;
use correxxt_cast::CastTruncate;

use rustix::fd::{AsFd as _, BorrowedFd, IntoRawFd as _, OwnedFd};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use correxxt_api::callbacks::Surface as _;
use correxxt_core::{Body, Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};
use rustix::net::{RecvFlags, SendFlags};

use super::native_args::{c_string, failed, int, number};
#[cfg(windows)]
use super::pipe_wait;
use super::rxmath::{check_arity, double_argument, required};
use super::rxsock_sys::{self, Os, PollFlags, PollRequest, SocketId, with_socket};
use crate::forks::PerProcess;
use crate::scheduler::ParkReason;
use crate::{Failure, Interp};

type Result<T> = std::result::Result<T, Failure>;

const EINTR: i32 = rustix::io::Errno::INTR.raw_os_error();
const EAGAIN: i32 = rustix::io::Errno::WOULDBLOCK.raw_os_error();
#[cfg(unix)]
const EBADF: i32 = rustix::io::Errno::BADF.raw_os_error();
#[cfg(windows)]
const EBADF: i32 = wsa::WSAENOTSOCK;
const ENOPROTOOPT: i32 = rustix::io::Errno::NOPROTOOPT.raw_os_error();
const EAFNOSUPPORT: i32 = rustix::io::Errno::AFNOSUPPORT.raw_os_error();
const EINPROGRESS: i32 = rustix::io::Errno::INPROGRESS.raw_os_error();

/// How often a waiting call polls its sockets.
const WAIT_POLL: Duration = Duration::from_millis(5);

/// How often a socket wait's pool thread looks again at an entry it left
/// out of its polls for reporting what does not answer its wait.
const MUTED_RECHECK: Duration = Duration::from_millis(50);

/// The `errno` values the variable names symbolically, by the host's number
/// for each name; any other is set in decimal.
#[cfg(unix)]
const ERRNO_NAMES: &[(i32, &str)] = &[
    (libc::EWOULDBLOCK, "EWOULDBLOCK"),
    (libc::EINPROGRESS, "EINPROGRESS"),
    (libc::EALREADY, "EALREADY"),
    (libc::ENOTSOCK, "ENOTSOCK"),
    (libc::EDESTADDRREQ, "EDESTADDRREQ"),
    (libc::EMSGSIZE, "EMSGSIZE"),
    (libc::EPROTOTYPE, "EPROTOTYPE"),
    (libc::ENOPROTOOPT, "ENOPROTOOPT"),
    (libc::EPROTONOSUPPORT, "EPROTONOSUPPORT"),
    (libc::ESOCKTNOSUPPORT, "ESOCKTNOSUPPORT"),
    (libc::EOPNOTSUPP, "EOPNOTSUPP"),
    (libc::EPFNOSUPPORT, "EPFNOSUPPORT"),
    (libc::EAFNOSUPPORT, "EAFNOSUPPORT"),
    (libc::EADDRINUSE, "EADDRINUSE"),
    (libc::EADDRNOTAVAIL, "EADDRNOTAVAIL"),
    (libc::ENETDOWN, "ENETDOWN"),
    (libc::ENETUNREACH, "ENETUNREACH"),
    (libc::ENETRESET, "ENETRESET"),
    (libc::ECONNABORTED, "ECONNABORTED"),
    (libc::ECONNRESET, "ECONNRESET"),
    (libc::ENOBUFS, "ENOBUFS"),
    (libc::EISCONN, "EISCONN"),
    (libc::ENOTCONN, "ENOTCONN"),
    (libc::ESHUTDOWN, "ESHUTDOWN"),
    (libc::ETOOMANYREFS, "ETOOMANYREFS"),
    (libc::ETIMEDOUT, "ETIMEDOUT"),
    (libc::ECONNREFUSED, "ECONNREFUSED"),
    (libc::ELOOP, "ELOOP"),
    (libc::ENAMETOOLONG, "ENAMETOOLONG"),
    (libc::EHOSTDOWN, "EHOSTDOWN"),
    (libc::EHOSTUNREACH, "EHOSTUNREACH"),
    (libc::ENOTEMPTY, "ENOTEMPTY"),
];

#[cfg(windows)]
use windows_sys::Win32::Networking::WinSock as wsa;
#[cfg(windows)]
const ERRNO_NAMES: &[(i32, &str)] = &[
    (wsa::WSAEWOULDBLOCK, "EWOULDBLOCK"),
    (wsa::WSAEINPROGRESS, "EINPROGRESS"),
    (wsa::WSAEALREADY, "EALREADY"),
    (wsa::WSAENOTSOCK, "ENOTSOCK"),
    (wsa::WSAEDESTADDRREQ, "EDESTADDRREQ"),
    (wsa::WSAEMSGSIZE, "EMSGSIZE"),
    (wsa::WSAEPROTOTYPE, "EPROTOTYPE"),
    (wsa::WSAENOPROTOOPT, "ENOPROTOOPT"),
    (wsa::WSAEPROTONOSUPPORT, "EPROTONOSUPPORT"),
    (wsa::WSAESOCKTNOSUPPORT, "ESOCKTNOSUPPORT"),
    (wsa::WSAEOPNOTSUPP, "EOPNOTSUPP"),
    (wsa::WSAEPFNOSUPPORT, "EPFNOSUPPORT"),
    (wsa::WSAEAFNOSUPPORT, "EAFNOSUPPORT"),
    (wsa::WSAEADDRINUSE, "EADDRINUSE"),
    (wsa::WSAEADDRNOTAVAIL, "EADDRNOTAVAIL"),
    (wsa::WSAENETDOWN, "ENETDOWN"),
    (wsa::WSAENETUNREACH, "ENETUNREACH"),
    (wsa::WSAENETRESET, "ENETRESET"),
    (wsa::WSAECONNABORTED, "ECONNABORTED"),
    (wsa::WSAECONNRESET, "ECONNRESET"),
    (wsa::WSAENOBUFS, "ENOBUFS"),
    (wsa::WSAEISCONN, "EISCONN"),
    (wsa::WSAENOTCONN, "ENOTCONN"),
    (wsa::WSAESHUTDOWN, "ESHUTDOWN"),
    (wsa::WSAETOOMANYREFS, "ETOOMANYREFS"),
    (wsa::WSAETIMEDOUT, "ETIMEDOUT"),
    (wsa::WSAECONNREFUSED, "ECONNREFUSED"),
    (wsa::WSAELOOP, "ELOOP"),
    (wsa::WSAENAMETOOLONG, "ENAMETOOLONG"),
    (wsa::WSAEHOSTDOWN, "EHOSTDOWN"),
    (wsa::WSAEHOSTUNREACH, "EHOSTUNREACH"),
    (wsa::WSAENOTEMPTY, "ENOTEMPTY"),
];

/// The text the `errno` variable gets for `errno`.
fn errno_text(errno: i32) -> Vec<u8> {
    match ERRNO_NAMES.iter().find(|(value, _)| *value == errno) {
        Some((_, name)) => name.as_bytes().to_vec(),
        None => errno.to_string().into_bytes(),
    }
}

fn os(error: rustix::io::Errno) -> i32 {
    error.raw_os_error()
}

/// Sets the caller's `errno` to `errno`'s text and `h_errno` to 0, and keeps
/// a failure's `errno` for `SockSock_Errno`; a success leaves that as it
/// was, as C's `errno` is left.
fn report(interp: &mut Interp, errno: i32) {
    if errno != 0 {
        interp.activity.rxsock_errno = errno;
    }
    let text = interp.text_built(errno_text(errno));
    interp.set_context_variable(b"ERRNO", text);
    let zero = number(interp, 0);
    interp.set_context_variable(b"H_ERRNO", zero);
}

/// A call's answer: its value with `errno` 0, or -1 with its `errno`.
fn answer(interp: &mut Interp, result: Os<i64>) -> ObjRef {
    let value = match result {
        Ok(value) => {
            report(interp, 0);
            value
        }
        Err(errno) => {
            report(interp, errno);
            -1
        }
    };
    number(interp, value)
}

/// [`answer`] for a call answering nothing on success: 0.
fn code(interp: &mut Interp, result: Os<()>) -> ObjRef {
    answer(interp, result.map(|()| 0))
}

/// Whether the socket blocks: its descriptor is not in non-blocking mode.
#[cfg(unix)]
fn blocks(fd: BorrowedFd<'_>) -> bool {
    rustix::fs::fcntl_getfl(fd).is_ok_and(|flags| !flags.contains(rustix::fs::OFlags::NONBLOCK))
}

#[cfg(windows)]
use rxsock_sys::blocks;

#[cfg(unix)]
fn socket_arg(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<SocketId> {
    int(interp, args, 1)
}

#[cfg(windows)]
fn socket_arg(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<SocketId> {
    let value = required(args, 1)?;
    let parsed = match value.decode() {
        Decoded::SmallInt(n) => {
            if n == -1 {
                Some(SocketId::MAX)
            } else {
                SocketId::try_from(n).ok()
            }
        }
        // As `native_args::int` reads one: an object with no `makeString`
        // by its `string`, offering NOSTRING (`r[rxunixsys.index.whole]`).
        _ => {
            let text = interp.required_string_value(value)?;
            parse_socket(&interp.to_text(text))
        }
    };
    parsed.ok_or_else(|| {
        let found = interp.native_found(value);
        crate::error::Raised::native_argument_outside_range(
            1,
            -1,
            i128::from(SocketId::MAX),
            &found,
        )
        .into()
    })
}

#[cfg(unix)]
fn parse_socket(bytes: &[u8]) -> Option<SocketId> {
    whole(bytes).and_then(|fd| SocketId::try_from(fd).ok())
}

#[cfg(windows)]
fn parse_socket(bytes: &[u8]) -> Option<SocketId> {
    let number = Number::parse_bytes(trimmed(bytes))?;
    if number.int64_value(DIGITS64) == Some(-1) {
        return Some(SocketId::MAX);
    }
    number.unsigned_int64_value(20)
}

fn answer_socket(interp: &mut Interp, result: Os<SocketId>) -> ObjRef {
    match result {
        Ok(socket) => {
            report(interp, 0);
            number(interp, socket)
        }
        Err(error) => answer(interp, Err(error)),
    }
}

/// The string value of a data argument, every byte of it.
fn data(interp: &mut Interp, args: &[Option<ObjRef>], position: usize) -> Result<Vec<u8>> {
    let value = required(args, position)?;
    let Some(text) = interp.blamed_string_conversion(value)? else {
        return Err(crate::error::Raised::native_argument_needs_a_string_value(position).into());
    };
    Ok(interp.to_text(text).into_owned())
}

/// An optional string argument, as [`c_string`] reads one.
fn optional_string(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<Vec<u8>>> {
    match args.get(position - 1).copied().flatten() {
        Some(_) => c_string(interp, args, position).map(Some),
        None => Ok(None),
    }
}

/// `text` with leading and trailing blanks removed.
fn trimmed(text: &[u8]) -> &[u8] {
    let start = text
        .iter()
        .position(|byte| *byte != b' ')
        .unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|byte| *byte != b' ')
        .map_or(start, |at| at + 1);
    &text[start..end]
}

/// C's `atoi`: leading white space, a sign and the decimal digits after it,
/// 0 where there are none; wrapped to 32 bits as C's `int` overflow is.
fn atoi(text: &[u8]) -> i32 {
    let mut rest = text;
    while let Some((first, tail)) = rest.split_first()
        && first.is_ascii_whitespace()
    {
        rest = tail;
    }
    let negative = rest.first() == Some(&b'-');
    if matches!(rest.first(), Some(b'+' | b'-')) {
        rest = &rest[1..];
    }
    let mut value: i64 = 0;
    for digit in rest.iter().take_while(|byte| byte.is_ascii_digit()) {
        value = value.wrapping_mul(10).wrapping_add(i64::from(digit - b'0'));
    }
    if negative {
        value = value.wrapping_neg();
    }
    // C's int wraps.
    i32::cast_truncate(value)
}

/// A whole number, as a stem's count or entries are read: `None` for any
/// other text.
fn whole(text: &[u8]) -> Option<i64> {
    Number::parse_bytes(text).and_then(|number| number.int64_value(DIGITS64))
}

// --- Stems ------------------------------------------------------------------

/// A stem argument: the stem, and the text every element name it reads or
/// writes starts with.
#[derive(Clone)]
struct Stem {
    object: ObjRef,
    prefix: Vec<u8>,
}

/// The stem `value` names: a stem object itself, or a string naming one of
/// the caller's stems, `name.tail` prefixing each element with `TAIL`.
/// `None` where the string names no stem.
fn stem_of(interp: &mut Interp, value: ObjRef, position: usize) -> Result<Option<Stem>> {
    if interp.is_stem_object(value) {
        return Ok(Some(Stem {
            object: value,
            prefix: Vec::new(),
        }));
    }
    let Some(text) = interp.blamed_string_conversion(value)? else {
        return Err(crate::error::Raised::native_argument_needs_a_string_value(position).into());
    };
    let mut name = interp.to_text(text).to_ascii_uppercase();
    if let Some(end) = name.iter().position(|byte| *byte == 0) {
        name.truncate(end);
    }
    let (stem_name, prefix) = match name.iter().position(|byte| *byte == b'.') {
        Some(dot) => (name[..=dot].to_vec(), name[dot + 1..].to_vec()),
        None => (name.clone(), Vec::new()),
    };
    if stem_name.is_empty() {
        return Ok(None);
    }
    Ok(interp
        .context_stem_named(&stem_name)
        .map(|object| Stem { object, prefix }))
}

/// A required stem argument.
fn stem_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<Stem>> {
    let value = required(args, position)?;
    stem_of(interp, value, position)
}

impl Stem {
    fn key(&self, element: &[u8]) -> Vec<u8> {
        let mut key = self.prefix.clone();
        key.extend_from_slice(element);
        key
    }

    /// An element's own value as text, `None` where it is unset.
    fn get(&self, interp: &mut Interp, element: &[u8]) -> Option<Vec<u8>> {
        let value = interp.stem_object_tail(self.object, &self.key(element))?;
        Some(interp.to_text(value).into_owned())
    }

    fn set(&self, interp: &mut Interp, element: &[u8], value: ObjRef) {
        interp.roots.activity_mut().push_temp(value);
        interp.stem_object_write(self.object, &self.key(element), value);
    }

    fn set_text(&self, interp: &mut Interp, element: &[u8], text: &[u8]) {
        let value = interp.text(text);
        self.set(interp, element, value);
    }

    fn set_number(&self, interp: &mut Interp, element: &[u8], value: impl Into<i128>) {
        let value = number(interp, value);
        self.set(interp, element, value);
    }
}

// --- Addresses --------------------------------------------------------------

/// An address stem's three elements, as the OS call takes them.
#[derive(Clone, Copy)]
struct Address {
    family: u16,
    port: u16,
    addr: Ipv4Addr,
}

impl Address {
    const ZERO: Address = Address {
        family: 0,
        port: 0,
        addr: Ipv4Addr::UNSPECIFIED,
    };

    fn v4(self) -> SocketAddrV4 {
        SocketAddrV4::new(self.addr, self.port)
    }
}

/// `inet_aton`: one to four dotted parts, each decimal, octal (`0`) or hex
/// (`0x`), the last filling the bytes the others leave; trailing white space
/// ends the address. `None` for anything else.
fn inet_aton(text: &[u8]) -> Option<Ipv4Addr> {
    let end = text
        .iter()
        .position(u8::is_ascii_whitespace)
        .unwrap_or(text.len());
    let text = &text[..end];
    let mut parts = Vec::new();
    for part in text.split(|byte| *byte == b'.') {
        if !part.first().is_some_and(u8::is_ascii_digit) {
            return None;
        }
        let (digits, radix) = match part {
            [b'0', b'x' | b'X', rest @ ..] => (rest, 16),
            [b'0', rest @ ..] if !rest.is_empty() => (rest, 8),
            _ => (part, 10),
        };
        let mut value: u64 = 0;
        for byte in digits {
            let digit = char::from(*byte).to_digit(radix)?;
            value = value
                .checked_mul(u64::from(radix))?
                .checked_add(u64::from(digit))?;
            if value > u64::from(u32::MAX) {
                return None;
            }
        }
        parts.push(value);
    }
    let (last, leading) = parts.split_last()?;
    if leading.len() > 3 || leading.iter().any(|part| *part > 0xff) {
        return None;
    }
    let room = 32 - 8 * leading.len();
    if room < 32 && *last >> room != 0 {
        return None;
    }
    let mut value = *last;
    for (index, part) in leading.iter().enumerate() {
        value |= part << (24 - 8 * index);
    }
    u32::try_from(value).ok().map(Ipv4Addr::from)
}

/// An `ADDR` value: `INADDR_ANY` caselessly, else `inet_addr`'s reading,
/// 255.255.255.255 where that fails.
fn parse_addr(text: &[u8]) -> Ipv4Addr {
    if text.eq_ignore_ascii_case(b"INADDR_ANY") {
        return Ipv4Addr::UNSPECIFIED;
    }
    inet_aton(text).unwrap_or(Ipv4Addr::BROADCAST)
}

/// The address a stem holds, all zero where any element is unset.
fn read_address(interp: &mut Interp, stem: &Stem) -> Address {
    let (Some(family), Some(port), Some(addr)) = (
        stem.get(interp, b"FAMILY"),
        stem.get(interp, b"PORT"),
        stem.get(interp, b"ADDR"),
    ) else {
        return Address::ZERO;
    };
    let family = trimmed(&family);
    // C's u_short.
    let family = if family.eq_ignore_ascii_case(b"AF_INET") {
        2
    } else {
        u16::cast_truncate(atoi(family).cast_unsigned())
    };
    // C's htons.
    let port = u16::cast_truncate(atoi(trimmed(&port)).cast_unsigned());
    Address {
        family,
        port,
        addr: parse_addr(trimmed(&addr)),
    }
}

/// Writes `address` to `stem`: the family as a number, the address dotted.
fn write_address(interp: &mut Interp, stem: &Stem, family: i64, address: SocketAddrV4) {
    stem.set_number(interp, b"FAMILY", family);
    stem.set_number(interp, b"PORT", i64::from(address.port()));
    stem.set_text(interp, b"ADDR", address.ip().to_string().as_bytes());
}

/// Writes a socket address an OS call answered: an IPv4 one as itself, any
/// other with its family and zeros.
fn write_socket_address(
    interp: &mut Interp,
    stem: &Stem,
    address: Option<rustix::net::SocketAddrAny>,
) {
    let unspecified = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0);
    match address {
        Some(any) => {
            let family = i64::from(any.address_family().as_raw());
            let v4 = SocketAddrV4::try_from(any).unwrap_or(unspecified);
            write_address(interp, stem, family, v4);
        }
        None => write_address(interp, stem, 0, unspecified),
    }
}

/// How an inet socket takes `address` for `bind`, `connect` or `sendto`.
enum Target {
    Inet(SocketAddrV4),
    /// `AF_UNSPEC`, which `connect` reads as a disconnect, `bind` accepts with
    /// the any address, and `sendto` reads as `AF_INET`.
    Unspec(SocketAddrV4),
    /// Any other family, which an inet socket refuses with `EAFNOSUPPORT`.
    Other,
}

fn target(address: Address) -> Target {
    match address.family {
        2 => Target::Inet(address.v4()),
        0 => Target::Unspec(address.v4()),
        _ => Target::Other,
    }
}

// --- Waiting ----------------------------------------------------------------

/// A call waiting for its sockets, on [`crate::activity::Activity::socket_wait`].
pub(crate) struct SocketWait {
    /// The descriptors and the readiness each waits for.
    polls: Vec<PollRequest>,
    /// When the wait ends whatever the sockets do.
    deadline: Option<Instant>,
    op: Pending,
    /// What waits for the sockets off the baton -- the reactor or a pool
    /// thread -- where something does.
    helper: Option<Helper>,
    /// Where a close of one of its sockets marks the wait, from any
    /// interpreter instance of the process, once it is parked, or where
    /// another thread ends an external wait ([`park_external`]).
    close: Option<Arc<EndMark>>,
}

impl SocketWait {
    /// Whether its mark was set: a close of one of its sockets, or the end
    /// of an external wait, ended it.
    fn closed(&self) -> bool {
        self.close.as_ref().is_some_and(|close| close.ended())
    }
}

/// What ends a parked wait from outside it: the sockets a close of which
/// ends it, the mark that it was ended, which the wait then ends on, and how
/// its helper is told to stop, where it has one. A close in one interpreter
/// instance ends the waits of every instance of the process, which share the
/// descriptors (`r[rxsock.sockets.deviation.204]`). A mark made by
/// [`EndMark::unregistered`] is found by no close; whoever holds it ends the
/// wait with [`EndMark::end`], from any thread.
pub(crate) struct EndMark {
    sockets: Box<[SocketId]>,
    closed: AtomicBool,
    stop: Mutex<Option<Arc<Stop>>>,
}

impl EndMark {
    /// A mark no close of a socket finds.
    pub(crate) fn unregistered() -> Arc<EndMark> {
        Arc::new(EndMark {
            sockets: Box::new([]),
            closed: AtomicBool::new(false),
            stop: Mutex::from(None),
        })
    }

    /// Whether the wait was ended by its mark.
    pub(crate) fn ended(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Ends the wait: sets the mark and tells its helper to stop, where it
    /// has one. A helper that starts later finds the mark set and stops at
    /// once, so an end before the wait is parked is not lost.
    pub(crate) fn end(&self) {
        self.closed.store(true, Ordering::Release);
        let stop = self
            .stop
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(stop) = stop.as_ref() {
            stop.cancel();
        }
    }
}

/// The parked socket waits of the process, each while its wait lives.
static PARKED: PerProcess<Mutex<Vec<Weak<EndMark>>>> = PerProcess::new(Mutex::default);

fn parked() -> MutexGuard<'static, Vec<Weak<EndMark>>> {
    PARKED
        .get()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Registers a parked wait on `polls` with the process, for a close of one
/// of them to find.
pub(crate) fn mark_parked(polls: &[PollRequest]) -> Arc<EndMark> {
    let mark = Arc::new(EndMark {
        sockets: polls.iter().map(|&(socket, _)| socket).collect(),
        closed: AtomicBool::new(false),
        stop: Mutex::from(None),
    });
    let mut parked = parked();
    parked.retain(|weak| weak.strong_count() > 0);
    parked.push(Arc::downgrade(&mark));
    mark
}

/// Marks every parked wait of the process that waits on `socket` as ended
/// by a close of it, tells its helper to stop, and runs `close`, the close
/// itself: a closed descriptor leaves the reactor's interest list without an
/// event. Each wakes when its wait's end is posted: a receive answers the end
/// of the stream. The registry stays locked until `close` has run, so a wait
/// that would park on `socket` after the scan parks only once the descriptor
/// is closed, and finds it so, rather than waiting on it for good.
pub(crate) fn end_waits_on<T>(socket: SocketId, close: impl FnOnce() -> T) -> T {
    let mut parked = parked();
    parked.retain(|weak| {
        let Some(mark) = weak.upgrade() else {
            return false;
        };
        if mark.sockets.contains(&socket) {
            mark.end();
        }
        true
    });
    close()
}

/// What waits for a socket wait off the baton: the token its end is posted
/// under, whether that end has been drained, and how it is told to stop,
/// which dropping the wait does.
struct Helper {
    token: u64,
    ended: bool,
    stop: Arc<Stop>,
}

/// How a [`Helper`] is told to stop.
enum Stop {
    /// A registration with the process's reactor.
    Reactor(rxsock_wait::Wait),
    /// A pool thread of its own, polling the canceller's descriptor.
    Thread(Arc<rxsock_wait::Canceller>),
    /// A pool thread of its own that waits in a read of a pipe.
    #[cfg(windows)]
    Pipe(Arc<pipe_wait::Reader>),
}

impl Stop {
    fn cancel(&self) {
        match self {
            Stop::Reactor(wait) => wait.cancel(),
            Stop::Thread(canceller) => canceller.signal(),
            #[cfg(windows)]
            Stop::Pipe(reader) => reader.stop(),
        }
    }
}

impl Helper {
    /// Whether another helper would end as soon as this one did, and the wait still go on, so that
    /// the rest of the wait polls: a read of no bytes returns at once from a pipe that is opened
    /// by the name of a machine, this one included, and from one whose mode is not to wait.
    fn idled(&self) -> bool {
        #[cfg(windows)]
        if let Stop::Pipe(reader) = &*self.stop {
            return reader.returned_within(WAIT_POLL);
        }
        false
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// What a waiting call does once its wait ends.
enum Pending {
    Accept {
        fd: SocketId,
        stem: Option<Vec<u8>>,
        /// The stem argument named no stem: the descriptor is lost.
        lost: bool,
        /// The connection the wait's re-test took, once it has.
        accepted: Option<Os<Accepted>>,
    },
    Connect {
        fd: SocketId,
        to: SocketAddrV4,
    },
    Recv {
        fd: SocketId,
        var: Vec<u8>,
        len: usize,
        flags: RecvFlags,
        from: Option<Vec<u8>>,
    },
    /// A send on a blocking socket that had no room for all of `bytes`:
    /// `sent` of them have gone, and `failed` is the error that ended the
    /// tries, where one has.
    Send {
        fd: SocketId,
        bytes: Vec<u8>,
        flags: SendFlags,
        target: Option<Target>,
        sent: usize,
        failed: Option<i32>,
    },
    Select {
        sets: [Option<Set>; 3],
    },
    /// A wait of another library's ([`park_external`]), whose continuation
    /// is its own: over once its mark is set, its deadline has passed, or
    /// any of its sockets answers. It holds what the continuation reads.
    External(Box<dyn std::any::Any + Send>),
    /// An external wait for the data of a pipe, or its end.
    #[cfg(windows)]
    Pipe(DataSource, Box<dyn std::any::Any + Send>),
}

impl Pending {
    /// Whether the wait is one that [`park_external`] or [`park_data`] began.
    fn is_external(&self) -> bool {
        #[cfg(windows)]
        if matches!(self, Pending::Pipe(..)) {
            return true;
        }
        matches!(self, Pending::External(_))
    }
}

/// What a read that waits for a stream's data watches: a descriptor, or on Windows a pipe, which
/// no poll there takes, by a handle of the wait's own.
#[cfg(unix)]
pub(crate) type DataSource = SocketId;
#[cfg(windows)]
pub(crate) type DataSource = Arc<std::fs::File>;

/// The readiness of `polls` now, each entry's received events; `None` where
/// any descriptor is invalid.
fn poll_now(polls: &[PollRequest]) -> Option<Vec<PollFlags>> {
    rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None)
        .map(|(_, readiness)| readiness)
        .ok()
}

/// Whether `revents` answers a wait for `events`, as `select` reads it:
/// hang-up and error count as readable and error as writable.
pub(crate) fn answers(events: PollFlags, revents: PollFlags) -> bool {
    let readable = PollFlags::IN | PollFlags::HUP | PollFlags::ERR;
    let writable = PollFlags::OUT | PollFlags::ERR;
    (events.contains(PollFlags::IN) && revents.intersects(readable))
        || (events.contains(PollFlags::OUT) && revents.intersects(writable))
        || (events.contains(PollFlags::PRI) && revents.contains(PollFlags::PRI))
        || revents.contains(PollFlags::NVAL)
}

/// Whether a wait for `polls` is over: any of them ready, or any invalid.
fn any_ready(polls: &[PollRequest]) -> bool {
    match poll_now(polls) {
        Some(revents) => polls
            .iter()
            .zip(revents)
            .any(|((_, events), revents)| answers(*events, revents)),
        None => true,
    }
}

/// Whether the running activity's socket wait is over: its deadline has
/// passed or its sockets are ready. A ready listening socket can lose its
/// connection to another accept, in this process or another, before this
/// one runs: the accept is tried here without blocking, and the wait goes on
/// where it finds nothing.
fn wait_over(interp: &mut Interp) -> bool {
    let now = interp.now();
    let Some(wait) = interp.activity.socket_wait.as_mut() else {
        return true;
    };
    // A closed socket's number can name another socket by now: the wait
    // ends without looking at it.
    if wait.closed() || wait.deadline.is_some_and(|deadline| now >= deadline) {
        return true;
    }
    #[cfg(windows)]
    if let Pending::Pipe(pipe, _) = &wait.op {
        return !crate::host::pipe_is_empty(pipe);
    }
    if !any_ready(&wait.polls) {
        return false;
    }
    match &mut wait.op {
        Pending::Accept { fd, accepted, .. } => match try_accept(*fd) {
            Err(EAGAIN) => false,
            result => {
                *accepted = Some(result);
                true
            }
        },
        // The room a send waited for takes what it can of the rest, and
        // the wait goes on until all is sent or a try fails. Once some has
        // gone, an error the socket holds ends the wait without a try, which
        // leaves the error for the next call. An error that arrives after
        // this check is taken by the try below, which still answers the count
        // sent, and the next send answers EPIPE, not the reset.
        #[cfg(unix)]
        Pending::Send { fd, sent, .. } if *sent > 0 && holds_error(*fd) => true,
        #[cfg(unix)]
        Pending::Send {
            fd,
            bytes,
            flags,
            target,
            sent,
            failed,
        } => match with_socket(*fd, |socket| {
            send_now(socket, &bytes[*sent..], *flags, target.as_ref())
        }) {
            Ok(count) => {
                *sent += usize::try_from(count).unwrap_or(0);
                *sent >= bytes.len()
            }
            Err(EAGAIN) => false,
            Err(errno) => {
                *failed = Some(errno);
                true
            }
        },
        _ => true,
    }
}

/// The running activity's socket wait, re-tested at its sleep's end: the
/// next poll's time while it goes on, `None` once its sockets are ready or
/// its deadline has passed.
pub(crate) fn wait_again(interp: &mut Interp) -> Option<Instant> {
    if wait_over(interp) {
        return None;
    }
    let now = interp.now();
    let deadline = interp.activity.socket_wait.as_ref()?.deadline;
    let next = now + WAIT_POLL;
    Some(deadline.map_or(next, |deadline| deadline.min(next)))
}

/// The running activity's socket wait, re-tested once the reactor or its
/// pool thread has posted its end: `None` once it is over, or the reason to
/// park again for, off the baton where that can be had and on a polling
/// sleep where not.
pub(crate) fn block_again(interp: &mut Interp) -> Option<ParkReason> {
    if wait_over(interp) {
        return None;
    }
    // The helper whose end woke the wait is over: where none starts in its
    // place, the wait polls, and is watched as one that does
    // ([`polls`]).
    let ended = (interp.activity.socket_wait.as_mut())
        .and_then(|wait| wait.helper.take_if(|helper| helper.ended));
    if !ended.is_some_and(|helper| helper.idled()) && start_helper(interp) {
        return Some(ParkReason::Socket);
    }
    wait_again(interp).map(|deadline| ParkReason::Sleep { deadline })
}

/// The token of `activity`'s socket wait's thread and whether its end has
/// been drained, where the wait has a thread.
pub(crate) fn helper_state(activity: &crate::activity::Activity) -> Option<(u64, bool)> {
    let helper = activity.socket_wait.as_ref()?.helper.as_ref()?;
    Some((helper.token, helper.ended))
}

/// Records that the thread posting under `token` has ended, where it is
/// `activity`'s socket wait's.
pub(crate) fn helper_ended(activity: &mut crate::activity::Activity, token: u64) {
    if let Some(helper) = activity
        .socket_wait
        .as_mut()
        .and_then(|wait| wait.helper.as_mut())
        .filter(|helper| helper.token == token)
    {
        helper.ended = true;
    }
}

/// Whether `activity`'s socket wait has no deadline, so that only its sockets, which another
/// process may make ready, end it.
pub(crate) fn waits_untimed(activity: &crate::activity::Activity) -> bool {
    (activity.socket_wait.as_ref()).is_some_and(|wait| wait.deadline.is_none())
}

/// Whether `activity` has a socket wait that nothing waits for off the
/// baton, so that it polls its sockets on a short sleep.
pub(crate) fn polls(activity: &crate::activity::Activity) -> bool {
    (activity.socket_wait.as_ref()).is_some_and(|wait| wait.helper.is_none())
}

/// Tells `activity`'s socket wait's thread, if it has one, to stop.
pub(crate) fn cancel_helper(activity: &crate::activity::Activity) {
    if let Some(helper) = activity
        .socket_wait
        .as_ref()
        .and_then(|wait| wait.helper.as_ref())
    {
        helper.stop.cancel();
    }
}

/// Drops what `activity`'s wait holds, as nothing takes the wait's end up any more
/// ([`Interp::drop_external_waits`]).
pub(crate) fn drop_external(activity: &mut crate::activity::Activity) {
    if let Some(wait) = &mut activity.socket_wait
        && wait.op.is_external()
    {
        wait.op = Pending::External(Box::new(()));
    }
}

/// Leaves what `activity`'s wait holds undropped for good, in a forked process that leaves the
/// activity: the process may not have its descriptors, as a `kqueue` is not inherited, and their
/// numbers may name others by the time of the drop.
#[cfg(unix)]
pub(crate) fn leave_external(activity: &mut crate::activity::Activity) {
    if let Some(wait) = &mut activity.socket_wait
        && let Pending::External(held) = &mut wait.op
    {
        std::mem::forget(std::mem::replace(held, Box::new(())));
    }
}

/// Starts waiting off the baton for the running activity's socket wait,
/// and answers whether that was done: with the process's reactor where it
/// has one, and on a pool thread of its own where not. Neither in the
/// simulation mode, whose clock no other thread may read, nor where the
/// pool runs work inline or no thread or descriptor can be had.
fn start_helper(interp: &mut Interp) -> bool {
    if interp.sim.is_some() {
        return false;
    }
    let Some(wait) = interp.activity.socket_wait.as_ref() else {
        return false;
    };
    let (polls, deadline) = (wait.polls.clone(), wait.deadline);
    #[cfg(test)]
    if interp.refuse_socket_helper {
        return false;
    }
    #[cfg(test)]
    let deadline = match interp.lapse_socket_helper.take() {
        Some(lapse) => {
            interp.refuse_socket_helper = !interp.replace_lapsed_socket_helper;
            let lapsed = interp.now() + lapse;
            Some(deadline.map_or(lapsed, |deadline| deadline.min(lapsed)))
        }
        None => deadline,
    };
    #[cfg(test)]
    let reactor = rxsock_wait::reactor_available() && !interp.refuse_socket_reactor;
    #[cfg(not(test))]
    let reactor = rxsock_wait::reactor_available();
    #[cfg(windows)]
    let pipe = match &wait.op {
        Pending::Pipe(pipe, _) => Some(Arc::clone(pipe)),
        _ => None,
    };
    let registered = if reactor {
        interp.register_socket_wait(&polls, deadline)
    } else {
        None
    };
    let stop = match registered {
        Some((token, registered)) => Some((token, Stop::Reactor(registered))),
        #[cfg(windows)]
        None if pipe.is_some() => pipe.and_then(|pipe| start_pipe_reader(interp, pipe)),
        None => start_thread(interp, polls, deadline),
    };
    let Some((token, stop)) = stop else {
        return false;
    };
    if let Some(wait) = interp.activity.socket_wait.as_mut() {
        let stop = Arc::new(stop);
        if let Some(close) = &wait.close {
            *close
                .stop
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&stop));
            // A close that came before the helper started finds it now.
            if close.closed.load(Ordering::Acquire) {
                stop.cancel();
            }
        }
        wait.helper = Some(Helper {
            token,
            ended: false,
            stop,
        });
    }
    true
}

/// A pool thread polling `polls` until `deadline`, where there is no
/// reactor: the token its end is posted under and how it is stopped.
fn start_thread(
    interp: &mut Interp,
    polls: Vec<PollRequest>,
    deadline: Option<Instant>,
) -> Option<(u64, Stop)> {
    let canceller = Arc::new(rxsock_wait::Canceller::new()?);
    let Ok(Some(worker)) = interp.pool.reserve() else {
        return None;
    };
    let polled = Arc::clone(&canceller);
    let token = interp.exit_for_socket_wait(
        worker,
        Box::new(move || wait_off_baton(&polls, deadline, &polled)),
    );
    Some((token, Stop::Thread(canceller)))
}

/// A pool thread that waits in a read of `pipe` for its data or its end: the token its return is
/// posted under and how it is stopped.
#[cfg(windows)]
fn start_pipe_reader(interp: &mut Interp, pipe: DataSource) -> Option<(u64, Stop)> {
    let Ok(Some(worker)) = interp.pool.reserve() else {
        return None;
    };
    let reader = Arc::new(pipe_wait::Reader::new());
    let reading = Arc::clone(&reader);
    let token = interp.exit_for_socket_wait(worker, Box::new(move || reading.wait_for_data(&pipe)));
    Some((token, Stop::Pipe(reader)))
}

/// A pool thread's wait for `polls`: until any is ready or invalid, until
/// `deadline`, or until `cancel` is written. A signal's interruption polls
/// again for what is left.
///
/// `poll` reports hang-up and error whatever was asked, and those answer no
/// wait for priority data alone, so an exception-set entry in that state
/// would end every poll at once without ending the wait. Such an entry is
/// left out of the polls that follow, and looked at again every
/// [`MUTED_RECHECK`], since its socket may yet be connected.
fn wait_off_baton(
    polls: &[PollRequest],
    deadline: Option<Instant>,
    cancel: &rxsock_wait::Canceller,
) {
    let mut muted = vec![false; polls.len()];
    loop {
        let now = crate::sync::now();
        if deadline.is_some_and(|deadline| now >= deadline) {
            return;
        }
        let any_muted = muted.contains(&true);
        let left = match (deadline, any_muted) {
            (Some(deadline), true) => Some((deadline - now).min(MUTED_RECHECK)),
            (Some(deadline), false) => Some(deadline - now),
            (None, true) => Some(MUTED_RECHECK),
            (None, false) => None,
        };
        let live: Vec<usize> = (0..polls.len()).filter(|&i| !muted[i]).collect();
        let requests = live.iter().map(|&i| polls[i]);
        let polled = rxsock_sys::poll(requests, left, Some(cancel.polled()));
        let (ready, revents) = match polled {
            Err(EINTR) => continue,
            Err(_) => return,
            Ok(answer) => answer,
        };
        if ready == 0 {
            // The deadline is tested above; a recheck's timeout unmutes.
            muted.fill(false);
            continue;
        }
        let Some((cancelled, entries)) = revents.split_last() else {
            return;
        };
        if !cancelled.is_empty() {
            return;
        }
        let mut answered = false;
        for (&i, revents) in live.iter().zip(entries) {
            if answers(polls[i].1, *revents) {
                answered = true;
            } else if !revents.is_empty() {
                muted[i] = true;
            }
        }
        if answered {
            return;
        }
    }
}

/// Parks the running call until `wait`'s sockets are ready or its deadline
/// passes, then answers what [`resume`] does; `stems` are the stems the
/// finishing call writes, kept rooted meanwhile.
fn park(interp: &mut Interp, mut wait: SocketWait, stems: &[Option<ObjRef>]) -> Result<ObjRef> {
    let receiver = interp.new_array(stems);
    wait.close = Some(mark_parked(&wait.polls));
    interp.activity.socket_wait = Some(Box::new(wait));
    let reason = if start_helper(interp) {
        ParkReason::Socket
    } else {
        let now = interp.now();
        let next = now + WAIT_POLL;
        let deadline = interp
            .activity
            .socket_wait
            .as_ref()
            .and_then(|wait| wait.deadline);
        ParkReason::Sleep {
            deadline: deadline.map_or(next, |deadline| deadline.min(next)),
        }
    };
    let parked = interp.park_rust_routine(reason, resume, receiver);
    if interp.activity.native_park.is_none() {
        interp.activity.socket_wait = None;
    }
    parked
}

/// How an external wait ([`park_external`]) ended, as its continuation finds
/// it with [`take_external`]. More than one can hold: a halt that comes after
/// the mark was set finds both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ended {
    /// A halt ended the wait; the `HALT` condition is raised after the
    /// call that parked returns.
    pub(crate) halted: bool,
    /// Its mark was set: a close of one of its sockets, or whoever holds an
    /// unregistered mark, ended it.
    pub(crate) marked: bool,
    /// Its deadline has passed.
    pub(crate) timed_out: bool,
}

/// Parks the running call, a routine or method of a library this crate runs
/// in Rust, until any of `polls` answers what it waits for, `deadline`
/// passes, `mark` is set ([`EndMark::end`], or a close of a socket for a mark
/// from [`mark_parked`]) or a halt comes; then the call answers what `resume`
/// answers for `receiver`, which stays rooted meanwhile. `polls` may be empty:
/// the wait is then for the mark, the deadline or a halt alone.
///
/// The wait runs off the baton as every `rxsock` wait does: on the process's
/// reactor, a pool thread of its own, or a polling sleep. `resume` calls
/// [`take_external`] first, which hands back `held`.
pub(crate) fn park_external(
    interp: &mut Interp,
    polls: Vec<PollRequest>,
    deadline: Option<Instant>,
    mark: Arc<EndMark>,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
    resume: crate::dispatch::NativeResume,
) -> Result<Option<ObjRef>> {
    let op = Pending::External(held);
    park_op(interp, polls, deadline, mark, op, receiver, resume)
}

/// [`park_external`] for `op`, an external wait.
fn park_op(
    interp: &mut Interp,
    polls: Vec<PollRequest>,
    deadline: Option<Instant>,
    mark: Arc<EndMark>,
    op: Pending,
    receiver: ObjRef,
    resume: crate::dispatch::NativeResume,
) -> Result<Option<ObjRef>> {
    let wait = SocketWait {
        polls,
        deadline,
        op,
        helper: None,
        close: Some(mark),
    };
    interp.activity.socket_wait = Some(Box::new(wait));
    let reason = if start_helper(interp) {
        ParkReason::Socket
    } else {
        let now = interp.now();
        let next = now + WAIT_POLL;
        ParkReason::Sleep {
            deadline: deadline.map_or(next, |deadline| deadline.min(next)),
        }
    };
    let parked = interp.park_rust_answer(reason, resume, receiver);
    if interp.activity.native_park.is_none() {
        interp.activity.socket_wait = None;
    }
    parked
}

/// [`park_external`] for a primitive method that answers
/// [`NativeStarted`](crate::dispatch::NativeStarted), with no descriptors and
/// no deadline: the wait is for `mark` or a halt alone. Where the activity is
/// pinned, the wait runs the other activities here and `resume` has run before
/// this returns.
pub(crate) fn park_external_native(
    interp: &mut Interp,
    mark: Arc<EndMark>,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
    resume: crate::dispatch::NativeResume,
) -> Result<crate::dispatch::NativeStarted> {
    let wait = SocketWait {
        polls: Vec::new(),
        deadline: None,
        op: Pending::External(held),
        helper: None,
        close: Some(mark),
    };
    interp.activity.socket_wait = Some(Box::new(wait));
    let reason = if start_helper(interp) {
        ParkReason::Socket
    } else {
        ParkReason::Sleep {
            deadline: interp.now() + WAIT_POLL,
        }
    };
    let parked = interp.park_native(reason, resume, receiver);
    if interp.activity.native_park.is_none() {
        interp.activity.socket_wait = None;
    }
    parked
}

/// [`park_external`] for a continuation a pinned wait resumed, which cannot
/// record a park of its own: the wait for `polls`, `mark`, a halt or `deadline` runs
/// the other activities here, and how it ended is answered with what it held.
/// A failure that ends the wait drops what it held.
pub(crate) fn wait_external_pinned(
    interp: &mut Interp,
    polls: Vec<PollRequest>,
    deadline: Option<Instant>,
    mark: Arc<EndMark>,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
) -> Result<(Ended, Box<dyn std::any::Any + Send>)> {
    let op = Pending::External(held);
    wait_op_pinned(interp, polls, deadline, mark, op, receiver)
}

/// [`wait_external_pinned`] for `op`, an external wait.
fn wait_op_pinned(
    interp: &mut Interp,
    polls: Vec<PollRequest>,
    deadline: Option<Instant>,
    mark: Arc<EndMark>,
    op: Pending,
    receiver: ObjRef,
) -> Result<(Ended, Box<dyn std::any::Any + Send>)> {
    let wait = SocketWait {
        polls,
        deadline,
        op,
        helper: None,
        close: Some(mark),
    };
    interp.activity.socket_wait = Some(Box::new(wait));
    let reason = if start_helper(interp) {
        ParkReason::Socket
    } else {
        let next = interp.now() + WAIT_POLL;
        ParkReason::Sleep {
            deadline: deadline.map_or(next, |deadline| deadline.min(next)),
        }
    };
    let frame = interp.roots.activity_mut().push_frame();
    interp.roots.activity_mut().push_temp(receiver);
    let failure = interp.pinned_wait_retested(reason);
    interp.roots.activity_mut().pop_frame(frame);
    if let Some(failure) = failure {
        interp.activity.socket_wait = None;
        return Err(failure);
    }
    take_external(interp).ok_or_else(|| {
        crate::Loud::scheduler_inconsistency("a pinned external wait ended with no wait").into()
    })
}

/// The running activity's external wait, taken off it by its continuation:
/// how it ended, and what [`park_external`] was given to hold. `None` where
/// the activity has no external wait, which no continuation of
/// [`park_external`] finds.
pub(crate) fn take_external(interp: &mut Interp) -> Option<(Ended, Box<dyn std::any::Any + Send>)> {
    interp.activity.asleep = None;
    let halted = std::mem::take(&mut interp.activity.woken_by_halt);
    let wait = interp.activity.socket_wait.take()?;
    let now = interp.now();
    let ended = Ended {
        halted,
        marked: wait.closed(),
        timed_out: wait.deadline.is_some_and(|deadline| now >= deadline),
    };
    match wait.op {
        Pending::External(held) => Some((ended, held)),
        #[cfg(windows)]
        Pending::Pipe(_, held) => Some((ended, held)),
        _ => None,
    }
}

/// The `index`th stem a parked call kept.
fn kept_stem(interp: &Interp, receiver: ObjRef, index: usize) -> Option<ObjRef> {
    match &interp.heap.get(receiver)?.body {
        Body::Array { slots, .. } => slots.get(index).copied().flatten(),
        _ => None,
    }
}

/// A waiting call's continuation: the OS call it waited to make, or, where a
/// halt ended the wait, -1 with `EINTR` (a send that sent some answers its
/// count).
fn resume(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>> {
    interp.activity.asleep = None;
    let halted = std::mem::take(&mut interp.activity.woken_by_halt);
    let Some(wait) = interp.activity.socket_wait.take() else {
        return Ok(Some(number(interp, -1)));
    };
    let stem = |interp: &Interp, index: usize, prefix: Option<Vec<u8>>| {
        prefix.and_then(|prefix| {
            kept_stem(interp, receiver, index).map(|object| Stem { object, prefix })
        })
    };
    // After a close from another activity, the calls that would look at the
    // socket again answer what they answer for a closed one, without doing
    // so: its number can name another socket by now.
    let closed = wait.closed();
    let answered = match wait.op {
        // A send a halt ends answers what it sent before it, as any send
        // ended after some has gone; the HALT is raised after the call.
        _ if halted => match &wait.op {
            Pending::Recv { var, .. } => {
                let empty = interp.text(b"");
                interp.set_context_variable(var, empty);
                answer(interp, Err(EINTR))
            }
            Pending::Send { sent, .. } => answer(interp, sent_in_all(*sent, Err(EINTR))),
            _ => answer(interp, Err(EINTR)),
        },
        Pending::Accept {
            fd,
            stem: prefix,
            lost,
            accepted,
        } => {
            // At the deadline, the one try answers `EAGAIN` where nothing came:
            // `SO_RCVTIMEO` 500 then `SockAccept` gives -1 with `errno` 11
            // after half a second.
            let accepted = match accepted {
                Some(accepted) => accepted,
                None if closed => Err(EBADF),
                None => try_accept(fd),
            };
            let target = stem(interp, 0, prefix);
            finish_accept(interp, accepted, target.as_ref(), lost)
        }
        Pending::Connect { fd, to } => {
            // Not writable is the deadline: `SO_SNDTIMEO` 500 then a
            // `SockConnect` that cannot complete gives -1 with `errno` 115
            // after half a second, and the connection goes on.
            let result = if closed {
                Err(EBADF)
            } else if any_ready(&[(fd, rxsock_sys::CONNECT_WAIT_EVENTS)]) {
                with_socket(fd, |socket| finish_connect(socket, to))
            } else {
                Err(EINPROGRESS)
            };
            code(interp, result)
        }
        // A close from another activity ends the wait as the end of the
        // stream: the socket class shuts the socket down before closing it.
        Pending::Recv { var, .. } if closed => {
            let empty = interp.text(b"");
            interp.set_context_variable(&var, empty);
            number(interp, 0)
        }
        Pending::Recv {
            fd,
            var,
            len,
            flags,
            from,
        } => {
            let target = stem(interp, 0, from);
            #[cfg(unix)]
            let flags = flags | RecvFlags::DONTWAIT;
            finish_recv(interp, fd, &var, len, flags, target.as_ref())
        }
        // At the deadline one more try takes what room there is, unless
        // some has gone and the socket holds an error, left for the next
        // call. As in `wait_over`, an error that arrives after that check is
        // taken by the try, and the next send answers EPIPE, not the reset.
        Pending::Send {
            fd,
            bytes,
            flags,
            target,
            sent,
            failed,
        } => {
            let result = match failed {
                Some(errno) => Err(errno),
                None if sent >= bytes.len() => Ok(0),
                None if closed => Err(EBADF),
                None if sent > 0 && holds_error(fd) => Ok(0),
                None => with_socket(fd, |socket| {
                    send_now(socket, &bytes[sent..], flags, target.as_ref())
                }),
            };
            answer(interp, sent_in_all(sent, result))
        }
        Pending::Select { sets } if closed => {
            renumber(interp, &sets);
            answer(interp, Err(EBADF))
        }
        // Never parked with this continuation; answered as a failed call.
        Pending::External(_) => answer(interp, Err(EINTR)),
        #[cfg(windows)]
        Pending::Pipe(..) => answer(interp, Err(EINTR)),
        Pending::Select { sets } => {
            let mut sets = sets;
            for (index, set) in sets.iter_mut().enumerate() {
                if let Some(set) = set {
                    set.stem.object = kept_stem(interp, receiver, index).unwrap_or(ObjRef::NIL);
                }
            }
            finish_select(interp, &sets)
        }
    };
    Ok(Some(answered))
}

// --- Loading and status -----------------------------------------------------

pub(crate) fn version(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    Ok(interp.text(crate::version::VERSION_NUMBER))
}

/// `SockLoadFuncs([x])`: the library is loaded already; `""`.
pub(crate) fn load_funcs(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 1)?;
    optional_string(interp, args, 1)?;
    Ok(interp.text(b""))
}

pub(crate) fn drop_funcs(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    Ok(interp.text(b""))
}

pub(crate) fn init(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    report(interp, 0);
    Ok(number(interp, 0))
}

/// `SockSock_Errno()`: the `errno` of this activity's last `rxsock` call.
pub(crate) fn sock_errno(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    let errno = interp.activity.rxsock_errno;
    Ok(number(interp, errno))
}

pub(crate) fn psock_errno(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 1)?;
    let text = optional_string(interp, args, 1)?.unwrap_or_default();
    let mut line = b"RxSOCK Error: ".to_vec();
    line.extend_from_slice(&text);
    line.push(b'\n');
    interp.write_err(&line);
    Ok(interp.text(b""))
}

// --- Sockets ----------------------------------------------------------------

/// `SockSocket(domain, type, protocol)`.
pub(crate) fn socket_new(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 3)?;
    let domain = c_string(interp, args, 1)?;
    let kind = c_string(interp, args, 2)?;
    let protocol = c_string(interp, args, 3)?;
    if !trimmed(&domain).eq_ignore_ascii_case(b"AF_INET") {
        return Err(failed(interp));
    }
    let kind = match trimmed(&kind).to_ascii_uppercase().as_slice() {
        b"SOCK_STREAM" => rustix::net::SocketType::STREAM,
        b"SOCK_DGRAM" => rustix::net::SocketType::DGRAM,
        b"SOCK_RAW" => rustix::net::SocketType::RAW,
        _ => return Err(failed(interp)),
    };
    let protocol = match trimmed(&protocol).to_ascii_uppercase().as_slice() {
        b"IPPROTO_UDP" => Some(rustix::net::ipproto::UDP),
        b"IPPROTO_TCP" => Some(rustix::net::ipproto::TCP),
        b"0" => None,
        _ => return Err(failed(interp)),
    };
    #[cfg(windows)]
    if let Err(error) = rxsock_sys::ensure_started() {
        return Ok(answer(interp, Err(error)));
    }
    #[cfg(unix)]
    let made = crate::host::socket(rustix::net::AddressFamily::INET, kind, protocol);
    #[cfg(windows)]
    let made = rustix::net::socket(rustix::net::AddressFamily::INET, kind, protocol);
    let made = made
        .and_then(|socket| {
            rxsock_sys::prepare_socket(socket.as_fd())?;
            let fd = socket.into_raw_fd();
            #[cfg(windows)]
            let fd = rxsock_sys::publish_socket(fd, false);
            Ok(fd)
        })
        .map_err(os);
    Ok(answer_socket(interp, made))
}

/// `SockClose(s)` and `SockSoClose(s)`.
pub(crate) fn close(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 1)?;
    let fd = socket_arg(interp, args)?;
    let closed = end_waits_on(fd, || rxsock_sys::close(fd));
    Ok(code(interp, closed))
}

pub(crate) fn shutdown(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let how = int(interp, args, 2)?;
    Ok(code(interp, rxsock_sys::shutdown(fd, how)))
}

pub(crate) fn listen(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let backlog = int(interp, args, 2)?;
    Ok(code(interp, rxsock_sys::listen(fd, backlog)))
}

pub(crate) fn bind(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let Some(stem) = stem_argument(interp, args, 2)? else {
        return Ok(number(interp, 0));
    };
    let address = read_address(interp, &stem);
    let result = match target(address) {
        Target::Inet(v4) => rxsock_sys::bind(fd, &v4),
        Target::Unspec(v4) if v4.ip().is_unspecified() => rxsock_sys::bind(fd, &v4),
        Target::Unspec(_) | Target::Other => {
            // Keep the descriptor error ahead of the address-family error.
            with_socket(fd, |_| Err(EAFNOSUPPORT))
        }
    };
    Ok(code(interp, result))
}

/// `SockConnect(s, addrstem)`. A blocking socket connects without blocking
/// and the call waits for the outcome.
pub(crate) fn connect(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let Some(stem) = stem_argument(interp, args, 2)? else {
        return Ok(number(interp, 0));
    };
    let address = read_address(interp, &stem);
    // Ok(Some(to)) for a connection under way, which the call waits for.
    let begun = with_socket(fd, |socket| {
        let v4 = match target(address) {
            Target::Inet(v4) => v4,
            Target::Unspec(_) => {
                return rustix::net::connect_unspec(socket)
                    .map(|()| None)
                    .map_err(os);
            }
            Target::Other => return Err(EAFNOSUPPORT),
        };
        if !blocks(socket) {
            return rustix::net::connect(socket, &v4).map(|()| None).map_err(os);
        }
        start_connect(socket, v4)
    });
    match begun {
        Ok(Some(to)) => {
            let wait = SocketWait {
                close: None,
                polls: vec![(fd, rxsock_sys::CONNECT_WAIT_EVENTS)],
                deadline: socket_deadline(interp, fd, rustix::net::sockopt::Timeout::Send),
                helper: None,
                op: Pending::Connect { fd, to },
            };
            park(interp, wait, &[])
        }
        result => Ok(code(interp, result.map(|_| ()))),
    }
}

#[cfg(unix)]
fn start_connect(socket: BorrowedFd<'_>, v4: SocketAddrV4) -> Os<Option<SocketAddrV4>> {
    let flags = rustix::fs::fcntl_getfl(socket).map_err(os)?;
    rustix::fs::fcntl_setfl(socket, flags | rustix::fs::OFlags::NONBLOCK).map_err(os)?;
    let connected = rustix::net::connect(socket, &v4).map_err(os);
    let _ = rustix::fs::fcntl_setfl(socket, flags);
    match connected {
        Err(EINPROGRESS) => Ok(Some(v4)),
        result => result.map(|()| None),
    }
}

#[cfg(windows)]
fn start_connect(socket: BorrowedFd<'_>, v4: SocketAddrV4) -> Os<Option<SocketAddrV4>> {
    let connected = try_without_blocking(socket, || rustix::net::connect(socket, &v4).map_err(os));
    match connected {
        Err(EAGAIN) => Ok(Some(v4)),
        result => result.map(|()| None),
    }
}

/// A connection's outcome once its socket is writable: a second `connect`,
/// without blocking, which answers `EISCONN` for one made and the error for
/// one refused, and which disconnects the failed socket as a blocking
/// connect does (its local address goes back to 0.0.0.0).
#[cfg(unix)]
fn finish_connect(socket: BorrowedFd<'_>, to: SocketAddrV4) -> Os<()> {
    let flags = rustix::fs::fcntl_getfl(socket).map_err(os)?;
    rustix::fs::fcntl_setfl(socket, flags | rustix::fs::OFlags::NONBLOCK).map_err(os)?;
    let connected = rustix::net::connect(socket, &to);
    let _ = rustix::fs::fcntl_setfl(socket, flags);
    match connected {
        // Apple's second `connect` answers `EISCONN` for a refused connection
        // too and leaves its error in `SO_ERROR`, where Linux's answers the
        // error. On Linux `EISCONN` is a connection made and `SO_ERROR` is 0.
        Ok(()) | Err(rustix::io::Errno::ISCONN) => rustix::net::sockopt::socket_error(socket)
            .map_err(os)?
            .map_err(os),
        Err(error) => Err(os(error)),
    }
}

#[cfg(windows)]
fn finish_connect(socket: BorrowedFd<'_>, _: SocketAddrV4) -> Os<()> {
    rustix::net::sockopt::socket_error(socket)
        .map_err(os)?
        .map_err(os)
}

/// `SockAccept(s [, addrstem])`.
pub(crate) fn accept(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let (stem, lost) = match args.get(1).copied().flatten() {
        Some(value) => match stem_of(interp, value, 2)? {
            Some(stem) => (Some(stem), false),
            None => (None, true),
        },
        None => (None, false),
    };
    let blocking = with_socket(fd, |socket| Ok(blocks(socket))).unwrap_or(false);
    // A blocking socket's accept is tried without blocking once it is
    // ready, and waits again where another accept took the connection.
    let accepted = match blocking && !any_ready(&[(fd, PollFlags::IN)]) {
        true => None,
        false => match try_accept(fd) {
            Err(EAGAIN) if blocking => None,
            result => Some(result),
        },
    };
    let Some(accepted) = accepted else {
        let wait = SocketWait {
            close: None,
            polls: vec![(fd, PollFlags::IN)],
            deadline: socket_deadline(interp, fd, rustix::net::sockopt::Timeout::Recv),
            helper: None,
            op: Pending::Accept {
                fd,
                stem: stem.as_ref().map(|stem| stem.prefix.clone()),
                lost,
                accepted: None,
            },
        };
        let kept = [stem.as_ref().map(|stem| stem.object)];
        return park(interp, wait, &kept);
    };
    Ok(finish_accept(interp, accepted, stem.as_ref(), lost))
}

/// An accepted connection and its peer's address.
struct Accepted {
    socket: OwnedFd,
    address: Option<rustix::net::SocketAddrAny>,
    #[cfg(windows)]
    nonblocking: bool,
}

impl Accepted {
    fn into_parts(self) -> (SocketId, Option<rustix::net::SocketAddrAny>) {
        let fd = self.socket.into_raw_fd();
        #[cfg(windows)]
        let fd = rxsock_sys::publish_socket(fd, self.nonblocking);
        (fd, self.address)
    }
}

/// `accept` on the socket numbered `fd` without blocking: a blocking socket
/// is made non-blocking for the call. The socket it answers has the mode the
/// host's `accept` gives it for the listening socket's own mode, which the
/// call's toggle does not change. A socket it cannot ready is closed and the
/// failure answered.
#[cfg(unix)]
fn try_accept(fd: SocketId) -> Os<Accepted> {
    with_socket(fd, |socket| {
        let flags = rustix::fs::fcntl_getfl(socket).map_err(os)?;
        let toggled = !flags.contains(rustix::fs::OFlags::NONBLOCK);
        if toggled {
            rustix::fs::fcntl_setfl(socket, flags | rustix::fs::OFlags::NONBLOCK).map_err(os)?;
        }
        let accepted = crate::host::accept(socket).map_err(os);
        if toggled {
            let _ = rustix::fs::fcntl_setfl(socket, flags);
        }
        let (new, address) = accepted?;
        // A host whose accepted socket takes the listening socket's mode
        // gave it the toggle's `O_NONBLOCK`, which the program never set.
        if toggled && crate::host::ACCEPT_INHERITS_NONBLOCK {
            blocking(&new).map_err(os)?;
        }
        rxsock_sys::prepare_socket(new.as_fd()).map_err(os)?;
        Ok(Accepted {
            socket: new,
            address,
        })
    })
}

#[cfg(windows)]
fn try_accept(fd: SocketId) -> Os<Accepted> {
    with_socket(fd, |socket| {
        let toggled = blocks(socket);
        if toggled {
            rustix::io::ioctl_fionbio(socket, true).map_err(os)?;
        }
        let accepted = rustix::net::acceptfrom(socket).map_err(os);
        if toggled {
            rustix::io::ioctl_fionbio(socket, false).map_err(os)?;
        }
        let (new, address) = accepted?;
        rxsock_sys::prepare_socket(new.as_fd()).map_err(os)?;
        rustix::io::ioctl_fionbio(new.as_fd(), !toggled).map_err(os)?;
        Ok(Accepted {
            socket: new,
            address,
            nonblocking: !toggled,
        })
    })
}

/// Makes `socket` blocking. A socket `accept` answers starts blocking on
/// Linux; Apple's systems and the BSDs give it the listening socket's
/// `O_NONBLOCK`, which [`try_accept`] sets for its call.
#[cfg(unix)]
fn blocking(socket: &OwnedFd) -> rustix::io::Result<()> {
    let flags = rustix::fs::fcntl_getfl(socket)?;
    if flags.contains(rustix::fs::OFlags::NONBLOCK) {
        rustix::fs::fcntl_setfl(socket, flags - rustix::fs::OFlags::NONBLOCK)?;
    }
    Ok(())
}

/// Whether a receive on `socket` can never be answered by data: a listening
/// socket, and where the host's poll does not report it hung up, a stream
/// socket with no peer.
fn unconnected_stream(socket: BorrowedFd<'_>) -> bool {
    rxsock_sys::is_listening(socket)
        || (!rxsock_sys::POLL_HANGS_UP_UNCONNECTED
            && rustix::net::sockopt::socket_type(socket) == Ok(rustix::net::SocketType::STREAM)
            && rustix::net::getpeername(socket) == Err(rustix::io::Errno::NOTCONN))
}

/// The deadline a socket's `SO_RCVTIMEO` (`Timeout::Recv`) or `SO_SNDTIMEO`
/// (`Timeout::Send`) sets for a wait starting now; `None` where it is 0.
fn socket_deadline(
    interp: &Interp,
    fd: SocketId,
    which: rustix::net::sockopt::Timeout,
) -> Option<Instant> {
    with_socket(fd, |socket| {
        rustix::net::sockopt::socket_timeout(socket, which).map_err(os)
    })
    .ok()
    .flatten()
    .map(|timeout| interp.now() + timeout)
}

/// An accept's answer: the new socket's number, or -1. With a stem it gets
/// the peer's address, even on failure. Where the stem argument named no
/// stem (`lost`), the connection's descriptor is lost and the call answers
/// 0 without setting `errno`.
fn finish_accept(
    interp: &mut Interp,
    accepted: Os<Accepted>,
    stem: Option<&Stem>,
    lost: bool,
) -> ObjRef {
    if lost {
        if let Ok(accepted) = accepted {
            let _ = accepted.into_parts();
        }
        return number(interp, 0);
    }
    let (result, peer) = match accepted {
        Ok(accepted) => {
            let (socket, peer) = accepted.into_parts();
            (Ok(socket), peer)
        }
        Err(errno) => (Err(errno), None),
    };
    if let Some(stem) = stem {
        write_socket_address(interp, stem, peer);
    }
    answer_socket(interp, result)
}

/// `SockGetSockName(s, stem)` and `SockGetPeerName(s, stem)`.
fn name_of(interp: &mut Interp, args: &[Option<ObjRef>], peer: bool) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let fd = socket_arg(interp, args)?;
    let Some(stem) = stem_argument(interp, args, 2)? else {
        return Ok(number(interp, 0));
    };
    let named = with_socket(fd, |socket| match peer {
        true => rustix::net::getpeername(socket).map_err(os),
        false => rustix::net::getsockname(socket).map(Some).map_err(os),
    });
    let (result, address) = match named {
        Ok(address) => (Ok(()), address),
        Err(errno) => (Err(errno), None),
    };
    write_socket_address(interp, &stem, address);
    Ok(code(interp, result))
}

pub(crate) fn get_sock_name(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    name_of(interp, args, false)
}

pub(crate) fn get_peer_name(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    name_of(interp, args, true)
}

// --- Hosts ------------------------------------------------------------------

/// Fills a host stem from `host`.
fn write_host(interp: &mut Interp, stem: &Stem, host: &hosts::Host) {
    stem.set_text(interp, b"NAME", &host.name);
    // A lookup reports no other names of the host, which
    // `r[rxsock.sockets.host]` allows.
    stem.set_number(interp, b"ALIAS.0", 0);
    stem.set_text(interp, b"ADDRTYPE", b"AF_INET");
    if let Some(first) = host.addresses.first() {
        stem.set_text(interp, b"ADDR", first.to_string().as_bytes());
    }
    let addresses = i64::try_from(host.addresses.len()).unwrap_or(i64::MAX);
    stem.set_number(interp, b"ADDR.0", addresses);
    for (index, address) in host.addresses.iter().enumerate() {
        stem.set_text(
            interp,
            format!("ADDR.{}", index + 1).as_bytes(),
            address.to_string().as_bytes(),
        );
    }
}

/// A lookup's answer: 1 with the stem filled, or 0.
fn host_answer(interp: &mut Interp, stem: &Stem, found: Os<Option<hosts::Host>>) -> ObjRef {
    let (found, errno) = match found {
        Ok(found) => (found, 0),
        Err(errno) => (None, errno),
    };
    // A lookup sets C's `errno` to 0 first: `SockSock_Errno()` is 0 after a
    // successful `SockGetHostByName` that followed a failing call.
    interp.activity.rxsock_errno = 0;
    report(interp, errno);
    match found {
        Some(host) => {
            write_host(interp, stem, &host);
            number(interp, 1)
        }
        None => number(interp, 0),
    }
}

pub(crate) fn get_host_by_name(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 2)?;
    let name = c_string(interp, args, 1)?;
    let Some(stem) = stem_argument(interp, args, 2)? else {
        return Ok(number(interp, 0));
    };
    let found = hosts::by_name(&name);
    Ok(host_answer(interp, &stem, Ok(found)))
}

pub(crate) fn get_host_by_addr(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 3)?;
    let addr = c_string(interp, args, 1)?;
    let Some(value) = args.get(1).copied().flatten() else {
        return Err(crate::error::Raised::missing_native_argument(2).into());
    };
    let domain = match args.get(2).copied().flatten() {
        Some(_) => int(interp, args, 3)?,
        None => 2,
    };
    let Some(stem) = stem_of(interp, value, 2)? else {
        return Ok(number(interp, 0));
    };
    let found = match domain {
        2 => Ok(hosts::by_addr(parse_addr(trimmed(&addr)))),
        _ => Err(EAFNOSUPPORT),
    };
    Ok(host_answer(interp, &stem, found))
}

/// `SockGetHostName()`: the node name, at most 255 bytes.
pub(crate) fn get_host_name(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    #[cfg(unix)]
    let name = {
        let info = rustix::system::uname();
        let name = info.nodename().to_bytes();
        name[..name.len().min(255)].to_vec()
    };
    #[cfg(windows)]
    let name = match rxsock_sys::hostname() {
        Ok(name) => name,
        Err(error) => {
            report(interp, error);
            return Ok(interp.text(b""));
        }
    };
    report(interp, 0);
    Ok(interp.text_built(name))
}

/// `SockGetHostId()`: the first interface address, in interface-list order,
/// whose text does not begin `127`; 40.1 where none qualifies, `0.0.0.0` where
/// the list cannot be read.
#[cfg(unix)]
pub(crate) fn get_host_id(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    let Ok(interfaces) = nix::ifaddrs::getifaddrs() else {
        return Ok(interp.text(b"0.0.0.0"));
    };
    let addresses: Vec<Ipv4Addr> = interfaces
        .filter_map(|interface| {
            interface
                .address
                .as_ref()
                .and_then(|address| address.as_sockaddr_in().map(|v4| v4.ip()))
        })
        .collect();
    match host_id(&addresses) {
        Some(text) => Ok(interp.text_built(text.into_bytes())),
        None => Err(failed(interp)),
    }
}

/// [`get_host_id`]'s choice among the interfaces' IPv4 `addresses`, in list
/// order: the first whose text does not begin `127`.
#[cfg(unix)]
fn host_id(addresses: &[Ipv4Addr]) -> Option<String> {
    // Every interface is examined, the last included
    // (`r[rxsock.sockets.deviation.217]`).
    addresses
        .iter()
        .map(Ipv4Addr::to_string)
        .find(|text| !text.starts_with("127"))
}

#[cfg(windows)]
pub(crate) fn get_host_id(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 0)?;
    let address = rxsock_sys::hostname()
        .ok()
        .and_then(|name| hosts::by_name(&name))
        .and_then(|host| host.addresses.into_iter().find(|addr| !addr.is_loopback()))
        .unwrap_or(Ipv4Addr::UNSPECIFIED);
    Ok(interp.text_built(address.to_string().into_bytes()))
}

// --- Data -------------------------------------------------------------------

/// The flags a flag word list names, caselessly, unknown words ignored.
fn flag_words(text: &[u8], known: &[(&str, u32)]) -> u32 {
    text.split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty())
        .filter_map(|word| {
            known
                .iter()
                .find(|(name, _)| word.eq_ignore_ascii_case(name.as_bytes()))
                .map(|(_, bit)| *bit)
        })
        .fold(0, |flags, bit| flags | bit)
}

fn send_flags(text: &[u8], oob: bool) -> SendFlags {
    let oob_bit = if oob { SendFlags::OOB.bits() } else { 0 };
    let bits = flag_words(
        text,
        &[
            ("MSG_OOB", oob_bit),
            ("MSG_DONTROUTE", SendFlags::DONTROUTE.bits()),
        ],
    );
    SendFlags::from_bits_retain(bits)
}

fn recv_flags(text: &[u8]) -> RecvFlags {
    let bits = flag_words(
        text,
        &[
            ("MSG_OOB", RecvFlags::OOB.bits()),
            ("MSG_PEEK", RecvFlags::PEEK.bits()),
        ],
    );
    RecvFlags::from_bits_retain(bits)
}

pub(crate) fn send(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 3)?;
    let fd = socket_arg(interp, args)?;
    let bytes = data(interp, args, 2)?;
    let flags = optional_string(interp, args, 3)?.unwrap_or_default();
    send_data(interp, fd, bytes, send_flags(&flags, true), None)
}

/// `SockSendTo(s, data, addrstem)` or `SockSendTo(s, data, flags, addrstem)`.
pub(crate) fn send_to(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 4)?;
    let fd = socket_arg(interp, args)?;
    let bytes = data(interp, args, 2)?;
    required(args, 3)?;
    let (flags, stem) = match args.get(3).copied().flatten() {
        Some(value) => {
            let flags = c_string(interp, args, 3)?;
            (flags, stem_of(interp, value, 4)?)
        }
        None => (Vec::new(), stem_argument(interp, args, 3)?),
    };
    let Some(stem) = stem else {
        return Ok(number(interp, 0));
    };
    let address = read_address(interp, &stem);
    send_data(
        interp,
        fd,
        bytes,
        send_flags(&flags, false),
        Some(target(address)),
    )
}

/// A send on a blocking socket blocks only the calling activity: what has
/// no room now waits off the baton for room, until all of `bytes` is sent,
/// a try fails, or `SO_SNDTIMEO` passes (on Windows, until there is room for
/// one more try). A non-blocking socket's send is one try.
fn send_data(
    interp: &mut Interp,
    fd: SocketId,
    bytes: Vec<u8>,
    flags: SendFlags,
    target: Option<Target>,
) -> Result<ObjRef> {
    let mut blocking = false;
    let tried = with_socket(fd, |socket| {
        blocking = blocks(socket);
        send_now(socket, &bytes, flags, target.as_ref())
    });
    let sent = match tried {
        Ok(count) => usize::try_from(count).unwrap_or(0),
        Err(EAGAIN) if blocking => 0,
        Err(_) => return Ok(answer(interp, tried)),
    };
    // Windows answers a first try that did not block, even one that sent
    // nothing (an empty string), and waits only where it would block,
    // answering the one try after the wait.
    let done = if cfg!(windows) {
        tried.is_ok()
    } else {
        sent >= bytes.len()
    };
    if !blocking || done {
        return Ok(answer(interp, tried));
    }
    park(
        interp,
        SocketWait {
            close: None,
            polls: vec![(fd, PollFlags::OUT)],
            deadline: socket_deadline(interp, fd, rustix::net::sockopt::Timeout::Send),
            helper: None,
            op: Pending::Send {
                fd,
                bytes,
                flags,
                target,
                sent,
                failed: None,
            },
        },
        &[],
    )
}

/// Whether the socket holds an error or a hang-up a send would meet.
fn holds_error(fd: SocketId) -> bool {
    poll_now(&[(fd, PollFlags::OUT)]).is_none_or(|revents| {
        revents
            .iter()
            .any(|r| r.intersects(PollFlags::ERR | PollFlags::HUP))
    })
}

/// A blocking send's answer once `sent` bytes have gone before its last
/// try's `result`: the count in all, or the error where none went.
fn sent_in_all(sent: usize, result: Os<i64>) -> Os<i64> {
    let before = i64::try_from(sent).unwrap_or(i64::MAX);
    match result {
        Ok(count) => Ok(before.saturating_add(count)),
        Err(_) if sent > 0 => Ok(before),
        Err(errno) => Err(errno),
    }
}

/// One send that does not wait.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn send_now(
    socket: BorrowedFd<'_>,
    bytes: &[u8],
    flags: SendFlags,
    target: Option<&Target>,
) -> Os<i64> {
    send_on_socket(socket, bytes, flags | SendFlags::DONTWAIT, target)
}

/// One send that does not wait. Apple's kernel takes `MSG_DONTWAIT` on a
/// send only for the wait on the send buffer's lock: a send on a blocking
/// socket whose buffer is full still sleeps until there is room, holding up
/// every activity, the reader of that room among them. So the descriptor is
/// made non-blocking around the one call instead, as [`start_connect`] does.
#[cfg(target_vendor = "apple")]
fn send_now(
    socket: BorrowedFd<'_>,
    bytes: &[u8],
    flags: SendFlags,
    target: Option<&Target>,
) -> Os<i64> {
    let mode = rustix::fs::fcntl_getfl(socket).map_err(os)?;
    if mode.contains(rustix::fs::OFlags::NONBLOCK) {
        return send_on_socket(socket, bytes, flags, target);
    }
    rustix::fs::fcntl_setfl(socket, mode | rustix::fs::OFlags::NONBLOCK).map_err(os)?;
    let sent = send_on_socket(socket, bytes, flags, target);
    let _ = rustix::fs::fcntl_setfl(socket, mode);
    sent
}

#[cfg(windows)]
fn send_now(
    socket: BorrowedFd<'_>,
    bytes: &[u8],
    flags: SendFlags,
    target: Option<&Target>,
) -> Os<i64> {
    try_without_blocking(socket, || send_on_socket(socket, bytes, flags, target))
}

/// Winsock has no per-call `MSG_DONTWAIT`. Keep the current mode when it is
/// already nonblocking and otherwise toggle it around the single I/O call.
#[cfg(windows)]
fn try_without_blocking<T>(socket: BorrowedFd<'_>, call: impl FnOnce() -> Os<T>) -> Os<T> {
    if !blocks(socket) {
        return call();
    }
    rustix::io::ioctl_fionbio(socket, true).map_err(os)?;
    let result = call();
    rustix::io::ioctl_fionbio(socket, false).map_err(os)?;
    result
}

fn send_on_socket(
    socket: BorrowedFd<'_>,
    bytes: &[u8],
    flags: SendFlags,
    target: Option<&Target>,
) -> Os<i64> {
    let flags = flags | rxsock_sys::no_sigpipe_flags(socket);
    let count = match target {
        None => rustix::net::send(socket, bytes, flags),
        Some(Target::Inet(v4) | Target::Unspec(v4)) => {
            rustix::net::sendto(socket, bytes, flags, v4)
        }
        Some(Target::Other)
            if rustix::net::sockopt::socket_type(socket) == Ok(rustix::net::SocketType::STREAM) =>
        {
            rustix::net::send(socket, bytes, flags)
        }
        Some(Target::Other) => return Err(EAFNOSUPPORT),
    };
    count
        .map(|count| i64::try_from(count).unwrap_or(i64::MAX))
        .map_err(os)
}

/// The most a receive reads in one call, whatever length it asks for.
const RECV_MOST: usize = 16 << 20;

/// `SockRecv(s, var, len [, flags])`.
pub(crate) fn recv(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 4)?;
    receive(interp, args, false)
}

/// `SockRecvFrom(s, var, len, addrstem)` or
/// `SockRecvFrom(s, var, len, flags, addrstem)`.
pub(crate) fn recv_from(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 5)?;
    receive(interp, args, true)
}

fn receive(interp: &mut Interp, args: &[Option<ObjRef>], from: bool) -> Result<ObjRef> {
    let fd = socket_arg(interp, args)?;
    let var = c_string(interp, args, 2)?;
    let len = int(interp, args, 3)?;
    let (flags, stem) = if from {
        required(args, 4)?;
        match args.get(4).copied().flatten() {
            Some(value) => {
                let flags = c_string(interp, args, 4)?;
                (flags, stem_of(interp, value, 5)?)
            }
            None => (Vec::new(), stem_argument(interp, args, 4)?),
        }
    } else {
        (optional_string(interp, args, 4)?.unwrap_or_default(), None)
    };
    let Ok(len) = usize::try_from(len) else {
        return Err(failed(interp));
    };
    if from && stem.is_none() {
        return Ok(number(interp, 0));
    }
    let flags = recv_flags(&flags);
    // A stream socket that is not connected, a listening one included, fails
    // at once with ENOTCONN (r[rxsock.sockets.stream]) instead of waiting for
    // data that can never come. Linux's poll reports a socket never connected
    // as hung up, which ends its wait at once; Apple's does not, so there it
    // is asked here.
    let waits = !flags.contains(RecvFlags::OOB)
        && with_socket(fd, |socket| {
            Ok(blocks(socket) && !unconnected_stream(socket))
        })
        .unwrap_or(false)
        && !any_ready(&[(fd, PollFlags::IN)]);
    if waits {
        let deadline = socket_deadline(interp, fd, rustix::net::sockopt::Timeout::Recv);
        let wait = SocketWait {
            close: None,
            polls: vec![(fd, PollFlags::IN)],
            deadline,
            helper: None,
            op: Pending::Recv {
                fd,
                var,
                len,
                flags,
                from: stem.as_ref().map(|stem| stem.prefix.clone()),
            },
        };
        let kept = [stem.as_ref().map(|stem| stem.object)];
        return park(interp, wait, &kept);
    }
    Ok(finish_recv(interp, fd, &var, len, flags, stem.as_ref()))
}

fn finish_recv(
    interp: &mut Interp,
    fd: SocketId,
    var: &[u8],
    len: usize,
    flags: RecvFlags,
    from: Option<&Stem>,
) -> ObjRef {
    let mut buffer = vec![0; len.min(RECV_MOST)];
    let received = with_socket(fd, |socket| {
        let receive = || match from {
            Some(_) => rustix::net::recvfrom(socket, &mut buffer[..], flags)
                .map(|(_, count, address)| (count, address))
                .map_err(os),
            None => rustix::net::recv(socket, &mut buffer[..], flags)
                .map(|(_, count)| (count, None))
                .map_err(os),
        };
        #[cfg(windows)]
        {
            try_without_blocking(socket, receive)
        }
        #[cfg(unix)]
        {
            let mut receive = receive;
            receive()
        }
    });
    let (result, address) = match received {
        Ok((count, address)) => {
            buffer.truncate(count.min(buffer.len()));
            (Ok(i64::try_from(count).unwrap_or(i64::MAX)), address)
        }
        Err(errno) => {
            buffer.clear();
            (Err(errno), None)
        }
    };
    let value = interp.text_built(buffer);
    interp.roots.activity_mut().push_temp(value);
    interp.set_context_variable(var, value);
    if let Some(stem) = from
        && result.is_ok()
    {
        write_socket_address(interp, stem, address);
    }
    answer(interp, result)
}

// --- Options and control ----------------------------------------------------

/// The option names and the numbers that identify them here, which are
/// Linux's; an option passed to the kernel by number takes the host's
/// (`raw_option`).
const OPTIONS: &[(&str, i32)] = &[
    ("SO_DEBUG", 1),
    ("SO_REUSEADDR", 2),
    ("SO_TYPE", 3),
    ("SO_ERROR", 4),
    ("SO_DONTROUTE", 5),
    ("SO_BROADCAST", 6),
    ("SO_SNDBUF", 7),
    ("SO_RCVBUF", 8),
    ("SO_KEEPALIVE", 9),
    ("SO_OOBINLINE", 10),
    ("SO_LINGER", 13),
    ("SO_RCVLOWAT", 18),
    ("SO_SNDLOWAT", 19),
    ("SO_RCVTIMEO", 20),
    ("SO_SNDTIMEO", 21),
    ("SO_USELOOPBACK", 64),
];

/// The option `name` names caselessly, `None` for an unknown one.
fn option_number(name: &[u8]) -> Option<i32> {
    OPTIONS
        .iter()
        .find(|(known, _)| name.eq_ignore_ascii_case(known.as_bytes()))
        .map(|(_, number)| *number)
}

/// Raises 40.1 unless `level` is `SOL_SOCKET`, caselessly.
fn check_level(interp: &Interp, level: &[u8]) -> Result<()> {
    match level.eq_ignore_ascii_case(b"SOL_SOCKET") {
        true => Ok(()),
        false => Err(failed(interp)),
    }
}

/// `SockGetSockOpt(s, level, option, var)`.
pub(crate) fn get_sock_opt(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 4)?;
    let fd = socket_arg(interp, args)?;
    let level = c_string(interp, args, 2)?;
    let option = c_string(interp, args, 3)?;
    let var = c_string(interp, args, 4)?;
    check_level(interp, &level)?;
    let option = option_number(&option);
    let read = rxsock_sys::get_option(fd, option);
    let (text, result) = match read {
        Ok(text) => (text, Ok(())),
        Err(errno) => {
            let text = match option {
                Some(3) => "UNKNOWN",
                Some(13) => "0 0",
                _ => "0",
            };
            (text.to_owned(), Err(errno))
        }
    };
    let value = interp.text_built(text.into_bytes());
    interp.roots.activity_mut().push_temp(value);
    interp.set_context_variable(&var, value);
    Ok(code(interp, result))
}

/// `SockSetSockOpt(s, level, option, value)`.
pub(crate) fn set_sock_opt(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 4)?;
    let fd = socket_arg(interp, args)?;
    let level = c_string(interp, args, 2)?;
    let option = c_string(interp, args, 3)?;
    let value = c_string(interp, args, 4)?;
    check_level(interp, &level)?;
    let option = match option_number(&option) {
        None => return Ok(answer(interp, Err(ENOPROTOOPT))),
        Some(3 | 4) => return Ok(number(interp, -1)),
        Some(option) => option,
    };
    let numeric = atoi(&value);
    let linger = if option == 13 {
        let mut words = value
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty());
        // Each is a 16-bit field.
        let mut half =
            || u16::cast_truncate(atoi(words.next().unwrap_or_default()).cast_unsigned());
        (half(), half())
    } else {
        (0, 0)
    };
    let result = rxsock_sys::set_option(fd, option, numeric, linger);
    Ok(code(interp, result))
}

/// `SockIoctl(s, cmd, arg)`.
pub(crate) fn ioctl(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 3)?;
    let fd = socket_arg(interp, args)?;
    let command = c_string(interp, args, 2)?;
    let value = required(args, 3)?;
    if command.eq_ignore_ascii_case(b"FIONBIO") {
        let on = match value.decode() {
            Decoded::SmallInt(number) => i32::try_from(number).ok(),
            _ => {
                let text = c_string(interp, args, 3)?;
                whole(&text).and_then(|number| i32::try_from(number).ok())
            }
        };
        let Some(on) = on else {
            return Err(failed(interp));
        };
        let result = rxsock_sys::set_nonblocking(fd, on != 0);
        return Ok(code(interp, result));
    }
    if command.eq_ignore_ascii_case(b"FIONREAD") {
        let var = c_string(interp, args, 3)?;
        let read = rxsock_sys::available_bytes(fd);
        let count = *read.as_ref().unwrap_or(&0);
        let count = number(interp, i128::from(count));
        interp.roots.activity_mut().push_temp(count);
        interp.set_context_variable(&var, count);
        return Ok(code(interp, read.map(|_| ())));
    }
    Ok(number(interp, -1))
}

// --- Select -----------------------------------------------------------------

/// One of `SockSelect`'s sets: its stem and the sockets it lists.
#[derive(Clone)]
struct Set {
    stem: Stem,
    sockets: Vec<SocketId>,
}

/// What a stem entry of `SockSelect` names: a socket, or the `errno` the call
/// answers -1 with where the entry cannot be one, `ENOTSOCK` for a missing
/// entry, one that is not a whole number and a negative one, and `EINVAL` for
/// one that a descriptor set cannot hold (`r[rxsock.sockets.select]`).
#[cfg(unix)]
fn select_entry(entry: Option<&[u8]>) -> std::result::Result<SocketId, i32> {
    match entry.and_then(parse_socket) {
        Some(fd) if fd < 0 => Err(libc::ENOTSOCK),
        Some(fd) if usize::try_from(fd).is_ok_and(|fd| fd >= libc::FD_SETSIZE) => Err(libc::EINVAL),
        Some(fd) => Ok(fd),
        None => Err(libc::ENOTSOCK),
    }
}

#[cfg(windows)]
fn select_entry(entry: Option<&[u8]>) -> std::result::Result<SocketId, i32> {
    entry.and_then(parse_socket).ok_or(wsa::WSAENOTSOCK)
}

/// A set's stem and its entries as [`select_entry`] reads them.
type Entries = (Stem, Vec<std::result::Result<SocketId, i32>>);

/// The set an argument names, `None` where it takes no part: omitted,
/// naming no stem, or with a count that is not a whole number.
fn set_of(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<Entries>> {
    let Some(value) = args.get(position - 1).copied().flatten() else {
        return Ok(None);
    };
    // For example, a name with a tail (`'q.x'`) takes no part, whatever `Q.0`
    // or `Q.X0` hold.
    let Some(stem) = stem_of(interp, value, position)?.filter(|stem| stem.prefix.is_empty()) else {
        return Ok(None);
    };
    let Some(count) = stem.get(interp, b"0").and_then(|count| whole(&count)) else {
        return Ok(None);
    };
    let entries = (1..=count.max(0))
        .map(|index| select_entry(stem.get(interp, index.to_string().as_bytes()).as_deref()))
        .collect();
    Ok(Some((stem, entries)))
}

/// The three sets of `entries`, or the `errno` of an entry that is no
/// socket: `ENOTSOCK` before any other, whichever set has it.
fn select_sets(entries: [Option<Entries>; 3]) -> std::result::Result<[Option<Set>; 3], i32> {
    let refusals = || {
        entries
            .iter()
            .flatten()
            .flat_map(|(_, entries)| entries)
            .filter_map(|entry| entry.err())
    };
    #[cfg(unix)]
    let not_a_socket = libc::ENOTSOCK;
    #[cfg(windows)]
    let not_a_socket = wsa::WSAENOTSOCK;
    if let Some(errno) = refusals()
        .find(|errno| *errno == not_a_socket)
        .or_else(|| refusals().next())
    {
        return Err(errno);
    }
    Ok(entries.map(|set| {
        set.map(|(stem, entries)| Set {
            stem,
            sockets: entries.into_iter().flatten().collect(),
        })
    }))
}

const SET_EVENTS: [PollFlags; 3] = [PollFlags::IN, PollFlags::OUT, PollFlags::PRI];

/// Whether `select` looks at each entry of `sets`, per set
/// ([`crate::host::SelectTable`]): an entry past the descriptor table is
/// never ready and no error, while a closed one inside it answers -1 with
/// `EBADF`. A negative entry never comes here ([`select_entry`]). Taken once per call, so the polls and the walk of
/// their answers agree on every entry.
#[cfg(unix)]
fn reached(sets: &[Option<Set>; 3]) -> [Vec<bool>; 3] {
    let table = crate::host::SelectTable::now();
    sets.each_ref().map(|set| {
        set.as_ref().map_or_else(Vec::new, |set| {
            set.sockets.iter().map(|fd| table.reaches(*fd)).collect()
        })
    })
}

#[cfg(windows)]
fn reached(sets: &[Option<Set>; 3]) -> [Vec<bool>; 3] {
    sets.each_ref().map(|set| {
        set.as_ref()
            .map_or_else(Vec::new, |set| vec![true; set.sockets.len()])
    })
}

/// The polls for the entries of `sets` that `reached` says `select` looks at.
fn select_polls(sets: &[Option<Set>; 3], reached: &[Vec<bool>; 3]) -> Vec<PollRequest> {
    sets.iter()
        .zip(SET_EVENTS)
        .zip(reached)
        .filter_map(|((set, events), reached)| set.as_ref().map(|set| (set, events, reached)))
        .flat_map(|(set, events, reached)| {
            set.sockets
                .iter()
                .zip(reached)
                .filter(|(_, reached)| **reached)
                .map(move |(fd, _)| (*fd, events))
        })
        .collect()
}

/// `SockSelect([reads], [writes], [excepts] [, timeout])`.
pub(crate) fn select(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef> {
    check_arity(args, 4)?;
    let timeout = match args.get(3).copied().flatten() {
        Some(_) => Some(double_argument(interp, args, 4)?),
        None => None,
    };
    let entries = [
        set_of(interp, args, 1)?,
        set_of(interp, args, 2)?,
        set_of(interp, args, 3)?,
    ];
    let sets = match select_sets(entries) {
        Ok(sets) => sets,
        Err(errno) => return Ok(answer(interp, Err(errno))),
    };
    let polls = select_polls(&sets, &reached(&sets));
    let ready = any_ready(&polls);
    if ready || timeout.is_some_and(|seconds| seconds <= 0.0) {
        return Ok(finish_select(interp, &sets));
    }
    let deadline = timeout.map(|seconds| {
        interp.now() + Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX / 4)
    });
    let kept: Vec<Option<ObjRef>> = sets
        .iter()
        .map(|set| set.as_ref().map(|set| set.stem.object))
        .collect();
    let wait = SocketWait {
        close: None,
        polls,
        deadline,
        helper: None,
        op: Pending::Select { sets },
    };
    park(interp, wait, &kept)
}

fn finish_select(interp: &mut Interp, sets: &[Option<Set>; 3]) -> ObjRef {
    let reached = reached(sets);
    let polls = select_polls(sets, &reached);
    let Some(revents) = poll_now(&polls) else {
        renumber(interp, sets);
        return answer(interp, Err(EBADF));
    };
    let mut revents = revents.into_iter();
    let mut count = 0;
    let mut kept: Vec<Option<Vec<SocketId>>> = Vec::new();
    for ((set, events), reached) in sets.iter().zip(SET_EVENTS).zip(&reached) {
        let Some(set) = set else {
            kept.push(None);
            continue;
        };
        let mut ready = Vec::new();
        let mut counted = Vec::new();
        for (fd, reached) in set.sockets.iter().copied().zip(reached) {
            if !reached {
                continue;
            }
            let revents = revents.next().unwrap_or_else(PollFlags::empty);
            if answers(events, revents) {
                ready.push(fd);
                if !counted.contains(&fd) {
                    counted.push(fd);
                }
            }
        }
        count += counted.len();
        kept.push(Some(ready));
    }
    if count == 0 {
        renumber(interp, sets);
    } else {
        for (set, ready) in sets.iter().zip(kept) {
            let (Some(set), Some(ready)) = (set, ready) else {
                continue;
            };
            let total = i64::try_from(ready.len()).unwrap_or(i64::MAX);
            set.stem.set_number(interp, b"0", total);
            for (index, fd) in ready.into_iter().enumerate() {
                set.stem
                    .set_number(interp, (index + 1).to_string().as_bytes(), i128::from(fd));
            }
        }
    }
    answer(interp, Ok(i64::try_from(count).unwrap_or(i64::MAX)))
}

/// Writes each stem of `sets` back with the sockets it listed, as numbers:
/// its tail `0` the count and its tails from `1` the entries, as a call that
/// answers `0`, or `-1` from the wait itself, leaves them
/// (`r[rxsock.sockets.select]`).
fn renumber(interp: &mut Interp, sets: &[Option<Set>; 3]) {
    for set in sets.iter().flatten() {
        let total = i64::try_from(set.sockets.len()).unwrap_or(i64::MAX);
        set.stem.set_number(interp, b"0", total);
        for (index, fd) in set.sockets.iter().enumerate() {
            set.stem
                .set_number(interp, (index + 1).to_string().as_bytes(), i128::from(*fd));
        }
    }
}

/// The descriptors that a wait for the data of `source` polls, and the wait, which holds `held`.
#[cfg(any(unix, windows))]
fn data_wait(
    source: DataSource,
    held: Box<dyn std::any::Any + Send>,
) -> (Vec<PollRequest>, Pending) {
    #[cfg(unix)]
    return (vec![(source, PollFlags::IN)], Pending::External(held));
    #[cfg(windows)]
    (Vec::new(), Pending::Pipe(source, held))
}

/// Parks the running primitive method (`crate::dispatch::native`), one that answers
/// [`crate::dispatch::NativeStarted`], until `source` is ready for reading, at its end of
/// input or in error, or a halt comes; then the method answers what `resume` answers for
/// `receiver`, which stays rooted meanwhile, as [`park_external`] says. A descriptor need not
/// be a socket: a pipe or a FIFO waits the same way. Where the activity is pinned, the wait runs
/// the other activities here and `resume` has run before this returns.
#[cfg(any(unix, windows))]
pub(crate) fn park_data_native(
    interp: &mut Interp,
    source: DataSource,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
    resume: crate::dispatch::NativeResume,
) -> Result<crate::dispatch::NativeStarted> {
    let (polls, op) = data_wait(source, held);
    let wait = SocketWait {
        polls,
        deadline: None,
        op,
        helper: None,
        close: Some(EndMark::unregistered()),
    };
    interp.activity.socket_wait = Some(Box::new(wait));
    let reason = if start_helper(interp) {
        ParkReason::Socket
    } else {
        ParkReason::Sleep {
            deadline: interp.now() + WAIT_POLL,
        }
    };
    let parked = interp.park_native(reason, resume, receiver);
    if interp.activity.native_park.is_none() {
        interp.activity.socket_wait = None;
    }
    parked
}

/// [`wait_external_pinned`] for the data of `source`.
#[cfg(any(unix, windows))]
pub(crate) fn wait_data_pinned(
    interp: &mut Interp,
    source: DataSource,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
) -> Result<(Ended, Box<dyn std::any::Any + Send>)> {
    let (polls, op) = data_wait(source, held);
    let mark = EndMark::unregistered();
    wait_op_pinned(interp, polls, None, mark, op, receiver)
}

/// [`park_data_native`] from a continuation, which answers as [`park_external`] does.
#[cfg(any(unix, windows))]
pub(crate) fn park_data(
    interp: &mut Interp,
    source: DataSource,
    held: Box<dyn std::any::Any + Send>,
    receiver: ObjRef,
    resume: crate::dispatch::NativeResume,
) -> Result<Option<ObjRef>> {
    let (polls, op) = data_wait(source, held);
    let mark = EndMark::unregistered();
    park_op(interp, polls, None, mark, op, receiver, resume)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::fd::AsRawFd as _;

    use std::net::Ipv4Addr;

    use rustix::event::{PollFd, PollFlags};

    use super::{EAGAIN, blocks, host_id, try_accept, with_socket};

    /// `SockGetHostId` answers the first address not beginning `127`, and
    /// examines every interface, so an address on the last one alone is found.
    // spec: rxsock.sockets.host rxsock.sockets.deviation.217
    #[test]
    fn the_host_id_skips_loopback_and_examines_the_last_interface() {
        let lo = Ipv4Addr::new(127, 0, 0, 1);
        let a = Ipv4Addr::new(10, 0, 0, 5);
        let b = Ipv4Addr::new(192, 168, 1, 2);
        assert_eq!(host_id(&[lo, a, b]).as_deref(), Some("10.0.0.5"));
        assert_eq!(host_id(&[a, b]).as_deref(), Some("10.0.0.5"));
        assert_eq!(host_id(&[lo, a]).as_deref(), Some("10.0.0.5"));
        assert_eq!(host_id(&[a]).as_deref(), Some("10.0.0.5"));
        assert_eq!(host_id(&[]), None);
        assert_eq!(host_id(&[lo]), None);
        assert_eq!(
            host_id(&[lo, Ipv4Addr::new(127, 9, 9, 9), a]).as_deref(),
            Some("10.0.0.5")
        );
    }

    /// A blocking listening socket whose connection another accept took is
    /// tried without blocking (PR 4 review M3): `EAGAIN` at once, the socket
    /// left blocking, and a later connection accepted.
    #[test]
    fn an_accept_that_finds_no_connection_does_not_block() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
        let fd = listener.as_raw_fd();
        assert_eq!(try_accept(fd).err(), Some(EAGAIN));
        assert_eq!(with_socket(fd, |socket| Ok(blocks(socket))), Ok(true));
        let _client = connected(&listener);
        assert!(try_accept(fd).is_ok());
    }

    /// A client connected to `listener`, once the connection is in its accept
    /// queue: it may reach the queue after `connect` returns.
    fn connected(listener: &std::net::TcpListener) -> std::net::TcpStream {
        let client = std::net::TcpStream::connect(listener.local_addr().expect("an address"))
            .expect("a connection");
        let mut ready = [PollFd::new(listener, PollFlags::IN)];
        let five_seconds = rustix::event::Timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        rustix::event::poll(&mut ready, Some(&five_seconds)).expect("a poll");
        client
    }

    /// A blocking listening socket's connection is accepted blocking on every
    /// host, the toggle that tried it without blocking undone. A non-blocking
    /// one's, the program's own choice, is accepted as the host's `accept`
    /// gives it: blocking on Linux, non-blocking where the mode is inherited.
    #[test]
    fn an_accepted_socket_has_the_mode_the_host_gives_it() {
        use std::os::fd::AsFd as _;
        for listener_blocks in [true, false] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
            listener
                .set_nonblocking(!listener_blocks)
                .expect("the listener's mode");
            let _client = connected(&listener);
            let accepted = try_accept(listener.as_raw_fd()).expect("the connection");
            let expected = listener_blocks || !crate::host::ACCEPT_INHERITS_NONBLOCK;
            assert_eq!(
                blocks(accepted.socket.as_fd()),
                expected,
                "listener blocking: {listener_blocks}"
            );
        }
    }
}

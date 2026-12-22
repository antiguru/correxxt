//! The conditions a failure of the network raises: `SYNTAX` 48.3 for the
//! plain classes and 48.4 for the TLS and DTLS ones, with the six items of
//! `ADDITIONAL` (`r[oosockets.index.errors.syntax]`,
//! `r[oosockets.index.errors.additional]`).

use crate::Failure;
use crate::error::Raised;

/// The code a failure is raised as (`r[oosockets.index.errors.codes]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    /// 48.3: every class but the TLS and DTLS ones.
    Socket,
    /// 48.4: every error of a TLS or DTLS class and of `startTLS`, also one
    /// of the socket underneath.
    Tls,
}

/// Where a failure happened, the fifth item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Socket,
    Tls,
    /// An answer of a name server to `Network~lookup`.
    Dns,
}

impl Place {
    fn word(self) -> &'static str {
        match self {
            Place::Socket => "SOCKET",
            Place::Tls => "TLS",
            Place::Dns => "DNS",
        }
    }
}

/// The kind of a failure, the sixth item (`r[oosockets.index.errors.kind]`):
/// the same on every system, whatever the system's own error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Timeout,
    Refused,
    Unreachable,
    Name,
    Closed,
    /// The other end's certificate does not verify, or no certificate came
    /// where one was required.
    Certificate,
    /// The other end's certificate is revoked.
    Revoked,
    Permission,
    Other,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Timeout => "TIMEOUT",
            Kind::Refused => "REFUSED",
            Kind::Unreachable => "UNREACHABLE",
            Kind::Name => "NAME",
            Kind::Closed => "CLOSED",
            Kind::Certificate => "CERTIFICATE",
            Kind::Revoked => "REVOKED",
            Kind::Permission => "PERMISSION",
            Kind::Other => "OTHER",
        }
    }
}

/// A failure, as the condition reports it: what failed, in words, and the
/// error's name, number and text as the system (or, for [`Place::Dns`], the
/// name server's answer code) has them. A failure the package finds itself,
/// such as a timeout, has the number 0 and no text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NetError {
    pub(crate) what: String,
    pub(crate) name: String,
    pub(crate) number: i64,
    pub(crate) text: String,
    pub(crate) place: Place,
    pub(crate) kind: Kind,
}

/// The lookup limit's error name: that of a failure that may be tried again.
#[cfg(unix)]
const EAI_AGAIN: i32 = libc::EAI_AGAIN;
#[cfg(windows)]
const EAI_AGAIN: i32 = windows_sys::Win32::Networking::WinSock::WSATRY_AGAIN;

impl NetError {
    /// An expired timeout (`r[oosockets.index.timeouts.expired]`).
    pub(crate) fn timed_out() -> NetError {
        NetError {
            what: "timed out".to_owned(),
            name: "ETIMEDOUT".to_owned(),
            number: 0,
            text: String::new(),
            place: Place::Socket,
            kind: Kind::Timeout,
        }
    }

    /// A lookup refused because `limit` are under way
    /// (`r[oosockets.index.lookups.limit]`): the resolver's error for a
    /// failure that may be tried again, in the package's own words.
    pub(crate) fn too_many_lookups(limit: usize) -> NetError {
        NetError {
            what: format!("too many lookups under way ({limit})"),
            ..NetError::lookup(EAI_AGAIN)
        }
    }

    /// The failure of a system call that set `errno`.
    pub(crate) fn os(errno: i32) -> NetError {
        let text = os_text(errno);
        let what =
            os_words(errno).map_or_else(|| with_reason("system failure", &text), str::to_owned);
        NetError {
            what,
            name: errno_name(errno).map_or_else(|| errno.to_string(), str::to_owned),
            number: i64::from(errno),
            text,
            place: Place::Socket,
            kind: kind_of_errno(errno),
        }
    }

    /// The failure of a resolver call (`getaddrinfo`, `getnameinfo`) that
    /// answered `code`.
    pub(crate) fn lookup(code: i32) -> NetError {
        let text = gai_text(code);
        let what =
            gai_words(code).map_or_else(|| with_reason("name lookup failed", &text), str::to_owned);
        NetError {
            what,
            name: gai_name(code).map_or_else(|| code.to_string(), str::to_owned),
            number: i64::from(code),
            text,
            place: Place::Socket,
            kind: Kind::Name,
        }
    }

    /// The same failure found by TLS: an expired timeout of a handshake
    /// (`r[oosockets.tlssocket.errors]`).
    pub(crate) fn in_tls(mut self) -> NetError {
        self.place = Place::Tls;
        self
    }
}

/// What a failure was about: the hosts, as given, and the port, as given,
/// where there is one. Shown in parentheses after what failed:
/// `(localhost)`, `(localhost, port 80)`, `(a, b, port 80)`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Subject<'a> {
    pub(crate) hosts: &'a [Vec<u8>],
    pub(crate) port: Option<&'a [u8]>,
}

impl Subject<'_> {
    fn text(&self) -> Vec<u8> {
        let mut parts: Vec<Vec<u8>> = self.hosts.to_vec();
        if let Some(port) = self.port {
            let mut shown = b"port ".to_vec();
            shown.extend_from_slice(port);
            parts.push(shown);
        }
        parts.join(&b", "[..])
    }
}

/// The `SYNTAX` condition `error` raises for `subject`: code 48.3 or 48.4 by
/// `layer`, its first item what failed and the subject, then the error's
/// name, number, text and place (`r[oosockets.index.errors.additional]`). A
/// failure of the socket underneath a TLS class keeps its place `SOCKET`
/// (`r[oosockets.tlssocket.errors]`).
pub(crate) fn raise(layer: Layer, error: &NetError, subject: Subject<'_>) -> Failure {
    let sub = match layer {
        Layer::Socket => 3,
        Layer::Tls => 4,
    };
    Raised::syntax(48, sub, items(error, subject)).into()
}

/// The six items of `ADDITIONAL` for `error` about `subject`
/// (`r[oosockets.index.errors.additional]`), which `TCPSocket~failure`
/// answers too (`r[oosockets.tcpsocket.failure]`).
pub(crate) fn items(error: &NetError, subject: Subject<'_>) -> Vec<Vec<u8>> {
    let mut first = error.what.as_bytes().to_vec();
    first.extend_from_slice(b" (");
    first.extend_from_slice(&subject.text());
    first.push(b')');
    vec![
        first,
        error.name.as_bytes().to_vec(),
        error.number.to_string().into_bytes(),
        error.text.as_bytes().to_vec(),
        error.place.word().as_bytes().to_vec(),
        error.kind.word().as_bytes().to_vec(),
    ]
}

/// The `SYNTAX` 48.4 of a failure of the package's own that is about no
/// host, such as a file `TLSOptions` cannot use: its first item `what`, no
/// error name, number or text, the place `TLS` and the kind `OTHER`
/// (`r[oosockets.tlsoptions.files.errors]`, `r[oosockets.index.errors.kind]`).
pub(crate) fn raise_tls(what: Vec<u8>) -> Failure {
    Raised::syntax(
        48,
        4,
        vec![
            what,
            Vec::new(),
            b"0".to_vec(),
            Vec::new(),
            Place::Tls.word().as_bytes().to_vec(),
            Kind::Other.word().as_bytes().to_vec(),
        ],
    )
    .into()
}

/// Fixed `words` for a failure that has none of its own, with the system's
/// `reason` after a colon where it gives one (`r[oosockets.index.errors.what]`).
fn with_reason(words: &str, reason: &str) -> String {
    if reason.is_empty() {
        words.to_owned()
    } else {
        format!("{words}: {reason}")
    }
}

/// The system's text for `errno`, without the `(os error N)` Rust appends.
fn os_text(errno: i32) -> String {
    let text = std::io::Error::from_raw_os_error(errno).to_string();
    let suffix = format!(" (os error {errno})");
    text.strip_suffix(&suffix).unwrap_or(&text).to_owned()
}

/// The resolver's text for `code` (`gai_strerror`).
fn gai_text(code: i32) -> String {
    let text = dns_lookup::LookupError::new(code).to_string();
    // `dns-lookup` puts its own words before the resolver's.
    match text.split_once(": ") {
        Some((_, resolver)) if cfg!(unix) => resolver.to_owned(),
        _ => text,
    }
}

/// The kind of the failure of a system call that set `errno`
/// (`r[oosockets.index.errors.kind]`).
#[cfg(unix)]
fn kind_of_errno(errno: i32) -> Kind {
    match errno {
        libc::ETIMEDOUT => Kind::Timeout,
        libc::ECONNREFUSED => Kind::Refused,
        libc::ENETUNREACH | libc::EHOSTUNREACH | libc::ENETDOWN | libc::EHOSTDOWN => {
            Kind::Unreachable
        }
        libc::EACCES | libc::EPERM => Kind::Permission,
        // The connection is gone, the peer's reset of it and a write to one
        // that cannot take output alike.
        libc::ECONNRESET | libc::EPIPE => Kind::Closed,
        _ => Kind::Other,
    }
}

#[cfg(windows)]
fn kind_of_errno(errno: i32) -> Kind {
    use windows_sys::Win32::Networking::WinSock as wsa;
    match errno {
        wsa::WSAETIMEDOUT => Kind::Timeout,
        wsa::WSAECONNREFUSED => Kind::Refused,
        wsa::WSAENETUNREACH | wsa::WSAEHOSTUNREACH | wsa::WSAENETDOWN => Kind::Unreachable,
        wsa::WSAEACCES => Kind::Permission,
        // As on other systems; Windows reports a write that cannot go as an
        // aborted connection.
        wsa::WSAECONNRESET | wsa::WSAECONNABORTED => Kind::Closed,
        _ => Kind::Other,
    }
}

/// The package's words for the common failures of system calls; others are
/// said in the system's text.
#[cfg(unix)]
fn os_words(errno: i32) -> Option<&'static str> {
    Some(match errno {
        libc::ECONNREFUSED => "connection refused",
        libc::ECONNRESET => "connection reset by peer",
        libc::ETIMEDOUT => "timed out",
        libc::EADDRINUSE => "address already in use",
        libc::EADDRNOTAVAIL => "address not available",
        libc::EHOSTUNREACH => "no route to host",
        libc::ENETUNREACH => "network unreachable",
        libc::EACCES | libc::EPERM => "permission denied",
        libc::EPIPE => "broken pipe",
        libc::EINVAL => "invalid argument",
        libc::ENOPROTOOPT => "option not supported",
        libc::EOPNOTSUPP => "operation not supported",
        libc::EMSGSIZE => "message too long",
        libc::EAFNOSUPPORT => "address family not supported",
        _ => return None,
    })
}

#[cfg(windows)]
fn os_words(errno: i32) -> Option<&'static str> {
    use windows_sys::Win32::Networking::WinSock as wsa;
    Some(match errno {
        wsa::WSAECONNREFUSED => "connection refused",
        wsa::WSAECONNRESET => "connection reset by peer",
        wsa::WSAETIMEDOUT => "timed out",
        wsa::WSAEADDRINUSE => "address already in use",
        wsa::WSAEADDRNOTAVAIL => "address not available",
        wsa::WSAEHOSTUNREACH => "no route to host",
        wsa::WSAENETUNREACH => "network unreachable",
        wsa::WSAEACCES => "permission denied",
        wsa::WSAEINVAL => "invalid argument",
        wsa::WSAENOPROTOOPT => "option not supported",
        wsa::WSAEOPNOTSUPP => "operation not supported",
        wsa::WSAEMSGSIZE => "message too long",
        wsa::WSAEAFNOSUPPORT => "address family not supported",
        _ => return None,
    })
}

/// The package's words for the resolver's failures a program meets; others
/// are said in the resolver's text.
#[cfg(unix)]
fn gai_words(code: i32) -> Option<&'static str> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if code == libc::EAI_NODATA {
        return Some("unknown host");
    }
    Some(match code {
        libc::EAI_NONAME => "unknown host",
        libc::EAI_SERVICE => "unknown port or service",
        libc::EAI_AGAIN => "name lookup failed temporarily",
        libc::EAI_FAIL => "name lookup failed",
        _ => return None,
    })
}

#[cfg(windows)]
fn gai_words(code: i32) -> Option<&'static str> {
    use windows_sys::Win32::Networking::WinSock as wsa;
    Some(match code {
        wsa::WSAHOST_NOT_FOUND | wsa::WSANO_DATA => "unknown host",
        wsa::WSATYPE_NOT_FOUND => "unknown port or service",
        wsa::WSATRY_AGAIN => "name lookup failed temporarily",
        wsa::WSANO_RECOVERY => "name lookup failed",
        _ => return None,
    })
}

/// The name of resolver error `code`.
#[cfg(unix)]
fn gai_name(code: i32) -> Option<&'static str> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if code == libc::EAI_NODATA {
        return Some("EAI_NODATA");
    }
    Some(match code {
        libc::EAI_AGAIN => "EAI_AGAIN",
        libc::EAI_BADFLAGS => "EAI_BADFLAGS",
        libc::EAI_FAIL => "EAI_FAIL",
        libc::EAI_FAMILY => "EAI_FAMILY",
        libc::EAI_MEMORY => "EAI_MEMORY",
        libc::EAI_NONAME => "EAI_NONAME",
        libc::EAI_SERVICE => "EAI_SERVICE",
        libc::EAI_SOCKTYPE => "EAI_SOCKTYPE",
        libc::EAI_SYSTEM => "EAI_SYSTEM",
        libc::EAI_OVERFLOW => "EAI_OVERFLOW",
        _ => return None,
    })
}

/// The name of resolver error `code`: Windows answers its socket errors.
#[cfg(windows)]
fn gai_name(code: i32) -> Option<&'static str> {
    use windows_sys::Win32::Networking::WinSock as wsa;
    Some(match code {
        wsa::WSAHOST_NOT_FOUND => "WSAHOST_NOT_FOUND",
        wsa::WSANO_DATA => "WSANO_DATA",
        wsa::WSATYPE_NOT_FOUND => "WSATYPE_NOT_FOUND",
        wsa::WSATRY_AGAIN => "WSATRY_AGAIN",
        wsa::WSANO_RECOVERY => "WSANO_RECOVERY",
        _ => return None,
    })
}

/// The name of `errno`, for the errors a socket's calls set.
#[cfg(unix)]
pub(crate) fn errno_name(errno: i32) -> Option<&'static str> {
    // On some systems `EWOULDBLOCK` and `EOPNOTSUPP` share a number with
    // `EAGAIN` and `ENOTSUP`: the first name listed for a number is taken.
    const NAMES: &[(i32, &str)] = &[
        (libc::EPERM, "EPERM"),
        (libc::ENOENT, "ENOENT"),
        (libc::EINTR, "EINTR"),
        (libc::EIO, "EIO"),
        (libc::EBADF, "EBADF"),
        (libc::EAGAIN, "EAGAIN"),
        (libc::ENOMEM, "ENOMEM"),
        (libc::EACCES, "EACCES"),
        (libc::EFAULT, "EFAULT"),
        (libc::EEXIST, "EEXIST"),
        (libc::ENOTDIR, "ENOTDIR"),
        (libc::EINVAL, "EINVAL"),
        (libc::ENFILE, "ENFILE"),
        (libc::EMFILE, "EMFILE"),
        (libc::EPIPE, "EPIPE"),
        (libc::ENAMETOOLONG, "ENAMETOOLONG"),
        (libc::ELOOP, "ELOOP"),
        (libc::EINPROGRESS, "EINPROGRESS"),
        (libc::EALREADY, "EALREADY"),
        (libc::ENOTSOCK, "ENOTSOCK"),
        (libc::EDESTADDRREQ, "EDESTADDRREQ"),
        (libc::EMSGSIZE, "EMSGSIZE"),
        (libc::EPROTOTYPE, "EPROTOTYPE"),
        (libc::ENOPROTOOPT, "ENOPROTOOPT"),
        (libc::EPROTONOSUPPORT, "EPROTONOSUPPORT"),
        (libc::EOPNOTSUPP, "EOPNOTSUPP"),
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
        (libc::ETIMEDOUT, "ETIMEDOUT"),
        (libc::ECONNREFUSED, "ECONNREFUSED"),
        (libc::EHOSTDOWN, "EHOSTDOWN"),
        (libc::EHOSTUNREACH, "EHOSTUNREACH"),
    ];
    NAMES
        .iter()
        .find(|(number, _)| *number == errno)
        .map(|(_, name)| *name)
}

/// The name of Windows socket error `errno`.
#[cfg(windows)]
pub(crate) fn errno_name(errno: i32) -> Option<&'static str> {
    use windows_sys::Win32::Networking::WinSock as wsa;
    const NAMES: &[(i32, &str)] = &[
        (wsa::WSAEINTR, "WSAEINTR"),
        (wsa::WSAEBADF, "WSAEBADF"),
        (wsa::WSAEACCES, "WSAEACCES"),
        (wsa::WSAEINVAL, "WSAEINVAL"),
        (wsa::WSAEMFILE, "WSAEMFILE"),
        (wsa::WSAEWOULDBLOCK, "WSAEWOULDBLOCK"),
        (wsa::WSAEINPROGRESS, "WSAEINPROGRESS"),
        (wsa::WSAEALREADY, "WSAEALREADY"),
        (wsa::WSAENOTSOCK, "WSAENOTSOCK"),
        (wsa::WSAEMSGSIZE, "WSAEMSGSIZE"),
        (wsa::WSAEAFNOSUPPORT, "WSAEAFNOSUPPORT"),
        (wsa::WSAEADDRINUSE, "WSAEADDRINUSE"),
        (wsa::WSAEADDRNOTAVAIL, "WSAEADDRNOTAVAIL"),
        (wsa::WSAENETDOWN, "WSAENETDOWN"),
        (wsa::WSAENETUNREACH, "WSAENETUNREACH"),
        (wsa::WSAECONNABORTED, "WSAECONNABORTED"),
        (wsa::WSAECONNRESET, "WSAECONNRESET"),
        (wsa::WSAENOBUFS, "WSAENOBUFS"),
        (wsa::WSAEISCONN, "WSAEISCONN"),
        (wsa::WSAENOTCONN, "WSAENOTCONN"),
        (wsa::WSAETIMEDOUT, "WSAETIMEDOUT"),
        (wsa::WSAECONNREFUSED, "WSAECONNREFUSED"),
        (wsa::WSAEHOSTUNREACH, "WSAEHOSTUNREACH"),
    ];
    NAMES
        .iter()
        .find(|(number, _)| *number == errno)
        .map(|(_, name)| *name)
}

//! The `oosockets` library, run in Rust: the natives of `oosockets.cls`
//! (`docs/design/extensions.md`, `r[oosockets.index.available]`).
//!
//! The package's documented methods are native methods of this library,
//! bound by `::METHOD ... EXTERNAL` directives, so nothing the package uses
//! privately is a method or class a program can see. The shared layer the
//! socket classes build on:
//!
//! - [`address`](oosockets::address): hosts, addresses, ports and service names, and how
//!   addresses are shown.
//! - [`error`](oosockets::error): the `SYNTAX` 48.3 and 48.4 conditions and their `ADDITIONAL`.
//! - [`wait`](oosockets::wait): waits that park only the calling activity, over the `rxsock`
//!   reactor, and the timeout arguments that limit them.
//! - [`lookup`](oosockets::lookup): the lookup engine every name goes through.
//! - [`network`](oosockets::network): the `Network` class's methods for names and interfaces.
//! - [`dns`](oosockets::dns): `Network~lookup`, which asks the name servers itself, and the
//!   `DNSRecord` objects it answers.
//!
//! The stream sockets:
//!
//! - [`transport`](oosockets::transport): the way a connection's bytes go, which TLS replaces in
//!   place.
//! - [`secured`](oosockets::secured): a connection's bytes through a TLS session.
//! - [`stream`]: `TCPSocket` and `UnixSocket` as streams.
//! - [`connect`](oosockets::connect): making a connection.
//! - [`server`](oosockets::server): `TCPServerSocket` and `UnixServerSocket`.
//! - [`options`](oosockets::options): the socket options of every class.
//! - [`select`](oosockets::select): waiting on several sockets at once.
//! - [`handle`](oosockets::handle): the system's sockets of an object, for `handle` and `handles`.
//!
//! The datagram sockets:
//!
//! - [`udp`](oosockets::udp): `UDPSocket`, and the `Datagram` objects a receive answers.
//! - [`multicast`](oosockets::multicast): `MulticastSocket`'s groups and settings.
//!
//! TLS:
//!
//! - [`tls`](oosockets::tls): certificates, keys and the settings the TLS and DTLS classes
//!   share, and their `rustls` configurations.
//! - [`tlsoptions`](oosockets::tlsoptions): the `TLSOptions` class.
//! - [`certificate`](oosockets::certificate): the `Certificate` class.

pub(crate) mod address;
pub(crate) mod certificate;
pub(crate) mod connect;
pub(crate) mod dns;
pub(crate) mod error;
pub(crate) mod handle;
pub(crate) mod lookup;
pub(crate) mod multicast;
pub(crate) mod network;
pub(crate) mod options;
pub(crate) mod secured;
pub(crate) mod select;
pub(crate) mod server;
pub(crate) mod stream;
pub(crate) mod tls;
pub(crate) mod tlsoptions;
pub(crate) mod transport;
pub(crate) mod udp;
pub(crate) mod wait;

/// The routine `oosockets_test_switches` (`r[oosockets.index.test-switches]`):
/// 0, which leaves out the package's tests that need a test switch.
pub(crate) fn test_switches(
    interp: &mut crate::Interp,
    args: &[Option<correxxt_core::ObjRef>],
) -> Result<correxxt_core::ObjRef, crate::Failure> {
    super::rxmath::check_arity(args, 0)?;
    Ok(super::native_args::number(interp, 0))
}

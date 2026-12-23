//! The extension libraries this crate runs in Rust: `rxmath`, `rxregexp`,
//! `rxsock`, `rxunixsys`, `hostemu`, `correxxt_packages`, the natives of the
//! shipped `checksum.cls`, `json.cls` and `yaml.cls`, and `oosockets`, those of
//! the shipped `oosockets.cls` (`docs/design/extensions.md`).
//!
//! A program sees each as a shared library: [`Interp::resolve_library`] answers a
//! library whose tables name the routines and methods with no address
//! ([`correxxt_api::load::names_only`]) before any `dlopen`, so `::REQUIRES ...
//! LIBRARY`, `RxFuncAdd`, `Package~loadLibrary`, `EXTERNAL` directives and
//! `loadExternalRoutine`/`loadExternalMethod` bind, merge and report it as any
//! library. Where one of its rows is called, its body here runs in place of a
//! native call.
//!
//! [`Interp::resolve_library`]: crate::Interp::resolve_library

use correxxt_core::ObjRef;

use crate::command::CommandOutcome;
use crate::{Failure, Interp};

/// A routine body: the interpreter and the call's arguments.
pub(crate) type RoutineBody = fn(&mut Interp, &[Option<ObjRef>]) -> Result<ObjRef, Failure>;

/// A method body: the interpreter, the receiver, the method's scope and the
/// arguments.
pub(crate) type MethodBody =
    fn(&mut Interp, ObjRef, ObjRef, &[Option<ObjRef>]) -> Result<Option<ObjRef>, Failure>;

/// The commands of an environment: the interpreter and the command.
pub(crate) type EnvironmentBody = fn(&mut Interp, &[u8]) -> Result<CommandOutcome, Failure>;

/// One library.
pub(crate) struct RustLibrary {
    /// The library name, matched byte for byte as a shared library's is.
    name: &'static str,
    routines: &'static [(&'static str, RoutineBody)],
    methods: &'static [(&'static str, MethodBody)],
    /// The command environment it adds, by its upper-cased name.
    environment: Option<(&'static [u8], EnvironmentBody)>,
    /// What loading the library prepares in the process, before any of its
    /// rows runs.
    opened: fn(),
    /// Whether this system lacks what the routine of this name needs, so that a
    /// load leaves the routine out.
    lacks: fn(&str) -> bool,
    /// Whether only a nightly build has it (`r[oosockets.index.nightly]`).
    nightly_only: bool,
}

impl RustLibrary {
    /// The library a load of this name answers.
    pub(crate) fn open(&self) -> correxxt_api::load::Library {
        let routines: Vec<&str> = self
            .routines
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !(self.lacks)(name))
            .collect();
        let methods: Vec<&str> = self.methods.iter().map(|(name, _)| *name).collect();
        (self.opened)();
        correxxt_api::load::names_only(self.name, &routines, &methods)
    }

    /// The command environment the library adds.
    pub(crate) fn environment(&self) -> Option<(&'static [u8], EnvironmentBody)> {
        self.environment
    }
}

/// Every library this crate runs in Rust.
static LIBRARIES: &[RustLibrary] = &[
    RustLibrary {
        name: "rxmath",
        environment: None,
        opened: || {},
        lacks: |_| false,
        nightly_only: false,
        routines: &[
            ("MathLoadFuncs", crate::builtin::rxmath::load_funcs),
            ("MathDropFuncs", crate::builtin::rxmath::drop_funcs),
            ("RxCalcPi", crate::builtin::rxmath::pi),
            ("RxCalcSqrt", crate::builtin::rxmath::sqrt),
            ("RxCalcExp", crate::builtin::rxmath::exp),
            ("RxCalcLog", crate::builtin::rxmath::log),
            ("RxCalcLog10", crate::builtin::rxmath::log10),
            ("RxCalcSinH", crate::builtin::rxmath::sinh),
            ("RxCalcCosH", crate::builtin::rxmath::cosh),
            ("RxCalcTanH", crate::builtin::rxmath::tanh),
            ("RxCalcPower", crate::builtin::rxmath::power),
            ("RxCalcSin", crate::builtin::rxmath::sin),
            ("RxCalcCos", crate::builtin::rxmath::cos),
            ("RxCalcTan", crate::builtin::rxmath::tan),
            ("RxCalcCotan", crate::builtin::rxmath::cotan),
            ("RxCalcArcSin", crate::builtin::rxmath::arc_sin),
            ("RxCalcArcCos", crate::builtin::rxmath::arc_cos),
            ("RxCalcArcTan", crate::builtin::rxmath::arc_tan),
        ],
        methods: &[],
    },
    RustLibrary {
        name: "rxregexp",
        environment: None,
        opened: || {},
        lacks: |_| false,
        nightly_only: false,
        routines: &[],
        methods: &[
            ("RegExp_Init", crate::dispatch::regexp_methods::init),
            ("RegExp_Uninit", crate::dispatch::regexp_methods::uninit),
            ("RegExp_Parse", crate::dispatch::regexp_methods::parse),
            (
                "RegExp_Match",
                crate::dispatch::regexp_methods::match_string,
            ),
            ("RegExp_Pos", crate::dispatch::regexp_methods::pos),
        ],
    },
    #[cfg(any(unix, windows))]
    RustLibrary {
        name: "rxsock",
        environment: None,
        opened: crate::builtin::rxsock_wait::prepare,
        lacks: |_| false,
        nightly_only: false,
        routines: &[
            ("SockDropFuncs", crate::builtin::rxsock::drop_funcs),
            (
                "SockGetHostByAddr",
                crate::builtin::rxsock::get_host_by_addr,
            ),
            (
                "SockGetHostByName",
                crate::builtin::rxsock::get_host_by_name,
            ),
            ("SockGetHostId", crate::builtin::rxsock::get_host_id),
            ("SockGetHostName", crate::builtin::rxsock::get_host_name),
            ("SockInit", crate::builtin::rxsock::init),
            ("SockSocket", crate::builtin::rxsock::socket_new),
            ("SockClose", crate::builtin::rxsock::close),
            ("SockSoClose", crate::builtin::rxsock::close),
            ("SockShutDown", crate::builtin::rxsock::shutdown),
            ("SockListen", crate::builtin::rxsock::listen),
            ("SockBind", crate::builtin::rxsock::bind),
            ("SockConnect", crate::builtin::rxsock::connect),
            ("SockAccept", crate::builtin::rxsock::accept),
            ("SockGetSockName", crate::builtin::rxsock::get_sock_name),
            ("SockGetPeerName", crate::builtin::rxsock::get_peer_name),
            ("SockSend", crate::builtin::rxsock::send),
            ("SockSendTo", crate::builtin::rxsock::send_to),
            ("SockRecv", crate::builtin::rxsock::recv),
            ("SockRecvFrom", crate::builtin::rxsock::recv_from),
            ("SockGetSockOpt", crate::builtin::rxsock::get_sock_opt),
            ("SockSetSockOpt", crate::builtin::rxsock::set_sock_opt),
            ("SockIoctl", crate::builtin::rxsock::ioctl),
            ("SockSelect", crate::builtin::rxsock::select),
            ("SockSock_Errno", crate::builtin::rxsock::sock_errno),
            ("SockPSock_Errno", crate::builtin::rxsock::psock_errno),
            ("SockVersion", crate::builtin::rxsock::version),
            ("SockLoadFuncs", crate::builtin::rxsock::load_funcs),
        ],
        methods: &[],
    },
    RustLibrary {
        name: "hostemu",
        environment: Some((b"HOSTEMU", crate::builtin::hostemu::run)),
        opened: || {},
        lacks: |_| false,
        nightly_only: false,
        routines: &[],
        methods: &[],
    },
    // The natives of shipped packages that ooRexx writes in Rexx, under a name
    // no library of a program has.
    RustLibrary {
        name: "correxxt_packages",
        environment: None,
        opened: || {},
        lacks: |_| false,
        nightly_only: false,
        routines: &[
            ("ChecksumCrc32", crate::builtin::checksum::crc32),
            ("JsonEvents", crate::builtin::json::events),
            ("YamlEvents", crate::builtin::yaml::events),
        ],
        methods: &[],
    },
    // The natives of the shipped `oosockets.cls` (`crate::builtin::oosockets`).
    #[cfg(any(unix, windows))]
    RustLibrary {
        name: "oosockets",
        environment: None,
        opened: crate::builtin::rxsock_wait::prepare,
        lacks: |_| false,
        nightly_only: true,
        routines: &[(
            "oosockets_test_switches",
            crate::builtin::oosockets::test_switches,
        )],
        methods: &[
            (
                "Network_canonicalName",
                crate::builtin::oosockets::network::canonical_name,
            ),
            (
                "Network_hostName",
                crate::builtin::oosockets::network::host_name,
            ),
            (
                "Network_interfaces",
                crate::builtin::oosockets::network::interfaces,
            ),
            (
                "Network_localAddresses",
                crate::builtin::oosockets::network::local_addresses,
            ),
            (
                "Network_localHostName",
                crate::builtin::oosockets::network::local_host_name,
            ),
            ("Network_lookup", crate::builtin::oosockets::dns::lookup),
            (
                "Network_lookupTimeout",
                crate::builtin::oosockets::network::lookup_timeout,
            ),
            (
                "Network_nameServers",
                crate::builtin::oosockets::dns::name_servers,
            ),
            (
                "Network_setNameServers",
                crate::builtin::oosockets::dns::set_name_servers,
            ),
            (
                "Network_nameServerTimeout",
                crate::builtin::oosockets::dns::name_server_timeout,
            ),
            (
                "Network_setNameServerTimeout",
                crate::builtin::oosockets::dns::set_name_server_timeout,
            ),
            (
                "Network_nameServerAttempts",
                crate::builtin::oosockets::dns::name_server_attempts,
            ),
            (
                "Network_setNameServerAttempts",
                crate::builtin::oosockets::dns::set_name_server_attempts,
            ),
            (
                "Network_setLookupTimeout",
                crate::builtin::oosockets::network::set_lookup_timeout,
            ),
            (
                "Network_resolve",
                crate::builtin::oosockets::network::resolve,
            ),
            (
                "TCPSocket_init",
                crate::builtin::oosockets::connect::tcp_init,
            ),
            (
                "TCPSocket_lineIn",
                crate::builtin::oosockets::stream::line_in,
            ),
            (
                "TCPSocket_charIn",
                crate::builtin::oosockets::stream::char_in,
            ),
            ("TCPSocket_read", crate::builtin::oosockets::stream::read),
            ("TCPSocket_peek", crate::builtin::oosockets::stream::peek),
            (
                "TCPSocket_lineOut",
                crate::builtin::oosockets::stream::line_out,
            ),
            ("TCPSocket_say", crate::builtin::oosockets::stream::say),
            (
                "TCPSocket_charOut",
                crate::builtin::oosockets::stream::char_out,
            ),
            ("TCPSocket_flush", crate::builtin::oosockets::stream::flush),
            ("TCPSocket_close", crate::builtin::oosockets::stream::close),
            ("TCPSocket_abort", crate::builtin::oosockets::stream::abort),
            (
                "TCPSocket_shutdownInput",
                crate::builtin::oosockets::stream::shutdown_input,
            ),
            (
                "TCPSocket_shutdownOutput",
                crate::builtin::oosockets::stream::shutdown_output,
            ),
            ("TCPSocket_chars", crate::builtin::oosockets::stream::chars),
            ("TCPSocket_lines", crate::builtin::oosockets::stream::lines),
            (
                "TCPSocket_available",
                crate::builtin::oosockets::stream::available,
            ),
            (
                "TCPSocket_readable",
                crate::builtin::oosockets::stream::readable,
            ),
            (
                "TCPSocket_description",
                crate::builtin::oosockets::stream::description,
            ),
            (
                "TCPSocket_failure",
                crate::builtin::oosockets::stream::failure,
            ),
            ("TCPSocket_state", crate::builtin::oosockets::stream::state),
            (
                "TCPSocket_string",
                crate::builtin::oosockets::stream::string,
            ),
            (
                "TCPSocket_localAddress",
                crate::builtin::oosockets::stream::local_address,
            ),
            (
                "TCPSocket_localPort",
                crate::builtin::oosockets::stream::local_port,
            ),
            (
                "TCPSocket_remoteAddress",
                crate::builtin::oosockets::stream::remote_address,
            ),
            (
                "TCPSocket_remotePort",
                crate::builtin::oosockets::stream::remote_port,
            ),
            (
                "TCPSocket_lineEnd",
                crate::builtin::oosockets::stream::line_end,
            ),
            (
                "TCPSocket_setLineEnd",
                crate::builtin::oosockets::stream::set_line_end,
            ),
            (
                "TCPSocket_bufferOutput",
                crate::builtin::oosockets::stream::buffer_output,
            ),
            (
                "TCPSocket_setBufferOutput",
                crate::builtin::oosockets::stream::set_buffer_output,
            ),
            (
                "TCPSocket_readTimeout",
                crate::builtin::oosockets::stream::read_timeout,
            ),
            (
                "TCPSocket_setReadTimeout",
                crate::builtin::oosockets::stream::set_read_timeout,
            ),
            (
                "TCPSocket_writeTimeout",
                crate::builtin::oosockets::stream::write_timeout,
            ),
            (
                "TCPSocket_setWriteTimeout",
                crate::builtin::oosockets::stream::set_write_timeout,
            ),
            (
                "TCPSocket_handle",
                crate::builtin::oosockets::stream::handle,
            ),
            (
                "TCPSocket_handles",
                crate::builtin::oosockets::stream::handles,
            ),
            (
                "TCPSocket_secure",
                crate::builtin::oosockets::stream::secure::secure,
            ),
            (
                "TCPSocket_protocol",
                crate::builtin::oosockets::stream::secure::protocol,
            ),
            (
                "TCPSocket_cipher",
                crate::builtin::oosockets::stream::secure::cipher,
            ),
            (
                "TCPSocket_applicationProtocol",
                crate::builtin::oosockets::stream::secure::application_protocol,
            ),
            (
                "TCPSocket_serverName",
                crate::builtin::oosockets::stream::secure::server_name_method,
            ),
            (
                "TCPSocket_peerCertificate",
                crate::builtin::oosockets::stream::secure::peer_certificate,
            ),
            (
                "TCPSocket_peerCertificates",
                crate::builtin::oosockets::stream::secure::peer_certificates,
            ),
            (
                "TCPSocket_acceptedIssuers",
                crate::builtin::oosockets::stream::secure::accepted_issuers,
            ),
            (
                "TCPSocket_startTLS",
                crate::builtin::oosockets::stream::secure::start_tls,
            ),
            (
                "TCPSocket_startTLSServer",
                crate::builtin::oosockets::stream::secure::start_tls_server,
            ),
            (
                "TLSSocket_init",
                crate::builtin::oosockets::connect::tls_init,
            ),
            (
                "TLSServerSocket_init",
                crate::builtin::oosockets::server::tls_init,
            ),
            (
                "TCPServerSocket_init",
                crate::builtin::oosockets::server::tcp_init,
            ),
            (
                "TCPServerSocket_accept",
                crate::builtin::oosockets::server::accept,
            ),
            (
                "TCPServerSocket_handle",
                crate::builtin::oosockets::server::handle,
            ),
            (
                "TCPServerSocket_handles",
                crate::builtin::oosockets::server::handles,
            ),
            (
                "TCPServerSocket_acceptTimeout",
                crate::builtin::oosockets::server::accept_timeout,
            ),
            (
                "TCPServerSocket_setAcceptTimeout",
                crate::builtin::oosockets::server::set_accept_timeout,
            ),
            (
                "TCPServerSocket_close",
                crate::builtin::oosockets::server::close,
            ),
            (
                "TCPServerSocket_localAddress",
                crate::builtin::oosockets::server::local_address,
            ),
            (
                "TCPServerSocket_localAddresses",
                crate::builtin::oosockets::server::local_addresses,
            ),
            (
                "TCPServerSocket_localPort",
                crate::builtin::oosockets::server::local_port,
            ),
            (
                "TCPServerSocket_string",
                crate::builtin::oosockets::server::string,
            ),
            (
                "TCPServerSocket_readable",
                crate::builtin::oosockets::server::readable,
            ),
            (
                "UnixSocket_init",
                crate::builtin::oosockets::connect::unix_init,
            ),
            ("UnixSocket_path", crate::builtin::oosockets::stream::path),
            (
                "UnixServerSocket_init",
                crate::builtin::oosockets::server::unix_init,
            ),
            (
                "UnixServerSocket_path",
                crate::builtin::oosockets::server::path,
            ),
            ("Network_select", crate::builtin::oosockets::select::select),
            (
                "TCPSocket_enterRead",
                crate::builtin::oosockets::stream::enter_read,
            ),
            (
                "TCPSocket_leaveRead",
                crate::builtin::oosockets::stream::leave_read,
            ),
            (
                "TCPSocket_option",
                crate::builtin::oosockets::options::stream_option,
            ),
            (
                "TCPSocket_options",
                crate::builtin::oosockets::options::stream_options,
            ),
            (
                "TCPSocket_classOptions",
                crate::builtin::oosockets::options::tcp_class_options,
            ),
            (
                "TCPSocket_noDelay",
                crate::builtin::oosockets::options::no_delay,
            ),
            (
                "TCPSocket_setNoDelay",
                crate::builtin::oosockets::options::set_no_delay,
            ),
            (
                "TCPSocket_keepAlive",
                crate::builtin::oosockets::options::keep_alive,
            ),
            (
                "TCPSocket_setKeepAlive",
                crate::builtin::oosockets::options::set_keep_alive,
            ),
            (
                "TCPSocket_keepAliveIdle",
                crate::builtin::oosockets::options::keep_alive_idle,
            ),
            (
                "TCPSocket_setKeepAliveIdle",
                crate::builtin::oosockets::options::set_keep_alive_idle,
            ),
            (
                "TCPSocket_keepAliveInterval",
                crate::builtin::oosockets::options::keep_alive_interval,
            ),
            (
                "TCPSocket_setKeepAliveInterval",
                crate::builtin::oosockets::options::set_keep_alive_interval,
            ),
            (
                "TCPSocket_keepAliveCount",
                crate::builtin::oosockets::options::keep_alive_count,
            ),
            (
                "TCPSocket_setKeepAliveCount",
                crate::builtin::oosockets::options::set_keep_alive_count,
            ),
            (
                "TCPSocket_linger",
                crate::builtin::oosockets::options::linger,
            ),
            (
                "TCPSocket_setLinger",
                crate::builtin::oosockets::options::set_linger,
            ),
            (
                "TCPSocket_receiveBufferSize",
                crate::builtin::oosockets::options::receive_buffer_size,
            ),
            (
                "TCPSocket_setReceiveBufferSize",
                crate::builtin::oosockets::options::set_receive_buffer_size,
            ),
            (
                "TCPSocket_sendBufferSize",
                crate::builtin::oosockets::options::send_buffer_size,
            ),
            (
                "TCPSocket_setSendBufferSize",
                crate::builtin::oosockets::options::set_send_buffer_size,
            ),
            (
                "TCPServerSocket_option",
                crate::builtin::oosockets::options::server_option,
            ),
            (
                "TCPServerSocket_options",
                crate::builtin::oosockets::options::server_options,
            ),
            (
                "TCPServerSocket_classOptions",
                crate::builtin::oosockets::options::tcp_server_class_options,
            ),
            (
                "TCPServerSocket_receiveBufferSize",
                crate::builtin::oosockets::options::server_receive_buffer_size,
            ),
            (
                "TCPServerSocket_setReceiveBufferSize",
                crate::builtin::oosockets::options::set_server_receive_buffer_size,
            ),
            (
                "TCPServerSocket_sendBufferSize",
                crate::builtin::oosockets::options::server_send_buffer_size,
            ),
            (
                "TCPServerSocket_setSendBufferSize",
                crate::builtin::oosockets::options::set_server_send_buffer_size,
            ),
            (
                "UnixSocket_classOptions",
                crate::builtin::oosockets::options::unix_class_options,
            ),
            (
                "UnixServerSocket_classOptions",
                crate::builtin::oosockets::options::unix_server_class_options,
            ),
            ("UDPSocket_init", crate::builtin::oosockets::udp::init),
            ("UDPSocket_send", crate::builtin::oosockets::udp::send),
            ("UDPSocket_receive", crate::builtin::oosockets::udp::receive),
            ("UDPSocket_peek", crate::builtin::oosockets::udp::peek),
            (
                "UDPSocket_available",
                crate::builtin::oosockets::udp::available,
            ),
            (
                "UDPSocket_readable",
                crate::builtin::oosockets::udp::readable,
            ),
            ("UDPSocket_connect", crate::builtin::oosockets::udp::connect),
            (
                "UDPSocket_connected",
                crate::builtin::oosockets::udp::connected,
            ),
            (
                "UDPSocket_disconnect",
                crate::builtin::oosockets::udp::disconnect,
            ),
            ("UDPSocket_close", crate::builtin::oosockets::udp::close),
            (
                "UDPSocket_localAddress",
                crate::builtin::oosockets::udp::local_address,
            ),
            (
                "UDPSocket_localAddresses",
                crate::builtin::oosockets::udp::local_addresses,
            ),
            (
                "UDPSocket_localPort",
                crate::builtin::oosockets::udp::local_port,
            ),
            (
                "UDPSocket_remoteAddress",
                crate::builtin::oosockets::udp::remote_address,
            ),
            (
                "UDPSocket_remotePort",
                crate::builtin::oosockets::udp::remote_port,
            ),
            ("UDPSocket_string", crate::builtin::oosockets::udp::string),
            (
                "UDPSocket_receiveTimeout",
                crate::builtin::oosockets::udp::receive_timeout,
            ),
            (
                "UDPSocket_setReceiveTimeout",
                crate::builtin::oosockets::udp::set_receive_timeout,
            ),
            (
                "UDPSocket_sendTimeout",
                crate::builtin::oosockets::udp::send_timeout,
            ),
            (
                "UDPSocket_setSendTimeout",
                crate::builtin::oosockets::udp::set_send_timeout,
            ),
            ("UDPSocket_handle", crate::builtin::oosockets::udp::handle),
            ("UDPSocket_handles", crate::builtin::oosockets::udp::handles),
            (
                "UDPSocket_broadcast",
                crate::builtin::oosockets::options::udp_broadcast,
            ),
            (
                "UDPSocket_setBroadcast",
                crate::builtin::oosockets::options::set_udp_broadcast,
            ),
            (
                "UDPSocket_receiveBufferSize",
                crate::builtin::oosockets::options::udp_receive_buffer_size,
            ),
            (
                "UDPSocket_setReceiveBufferSize",
                crate::builtin::oosockets::options::set_udp_receive_buffer_size,
            ),
            (
                "UDPSocket_sendBufferSize",
                crate::builtin::oosockets::options::udp_send_buffer_size,
            ),
            (
                "UDPSocket_setSendBufferSize",
                crate::builtin::oosockets::options::set_udp_send_buffer_size,
            ),
            (
                "UDPSocket_option",
                crate::builtin::oosockets::options::udp_option,
            ),
            (
                "UDPSocket_options",
                crate::builtin::oosockets::options::udp_options,
            ),
            (
                "UDPSocket_classOptions",
                crate::builtin::oosockets::options::udp_class_options,
            ),
            (
                "MulticastSocket_init",
                crate::builtin::oosockets::multicast::init,
            ),
            (
                "MulticastSocket_joinGroup",
                crate::builtin::oosockets::multicast::join_group,
            ),
            (
                "MulticastSocket_leaveGroup",
                crate::builtin::oosockets::multicast::leave_group,
            ),
            (
                "MulticastSocket_loopback",
                crate::builtin::oosockets::multicast::loopback,
            ),
            (
                "MulticastSocket_setLoopback",
                crate::builtin::oosockets::multicast::set_loopback,
            ),
            (
                "MulticastSocket_networkInterface",
                crate::builtin::oosockets::multicast::network_interface,
            ),
            (
                "MulticastSocket_setNetworkInterface",
                crate::builtin::oosockets::multicast::set_network_interface,
            ),
            (
                "MulticastSocket_timeToLive",
                crate::builtin::oosockets::multicast::time_to_live,
            ),
            (
                "MulticastSocket_setTimeToLive",
                crate::builtin::oosockets::multicast::set_time_to_live,
            ),
            (
                "MulticastSocket_classOptions",
                crate::builtin::oosockets::options::multicast_class_options,
            ),
            (
                "TLSOptions_init",
                crate::builtin::oosockets::tlsoptions::init,
            ),
            (
                "TLSOptions_trust",
                crate::builtin::oosockets::tlsoptions::trust,
            ),
            (
                "TLSOptions_trusted",
                crate::builtin::oosockets::tlsoptions::trusted,
            ),
            (
                "TLSOptions_identity",
                crate::builtin::oosockets::tlsoptions::identity,
            ),
            (
                "TLSOptions_certificate",
                crate::builtin::oosockets::tlsoptions::certificate,
            ),
            (
                "TLSOptions_clientCertificate",
                crate::builtin::oosockets::tlsoptions::client_certificate,
            ),
            (
                "TLSOptions_setClientCertificate",
                crate::builtin::oosockets::tlsoptions::set_client_certificate,
            ),
            (
                "TLSOptions_minVersion",
                crate::builtin::oosockets::tlsoptions::min_version,
            ),
            (
                "TLSOptions_setMinVersion",
                crate::builtin::oosockets::tlsoptions::set_min_version,
            ),
            (
                "TLSOptions_maxVersion",
                crate::builtin::oosockets::tlsoptions::max_version,
            ),
            (
                "TLSOptions_setMaxVersion",
                crate::builtin::oosockets::tlsoptions::set_max_version,
            ),
            (
                "TLSOptions_protocols",
                crate::builtin::oosockets::tlsoptions::protocols,
            ),
            (
                "TLSOptions_setProtocols",
                crate::builtin::oosockets::tlsoptions::set_protocols,
            ),
            ("TLSOptions_pin", crate::builtin::oosockets::tlsoptions::pin),
            (
                "TLSOptions_revocationList",
                crate::builtin::oosockets::tlsoptions::revocation_list,
            ),
            (
                "TLSOptions_pins",
                crate::builtin::oosockets::tlsoptions::pins,
            ),
            (
                "TLSOptions_string",
                crate::builtin::oosockets::tlsoptions::string,
            ),
            (
                "Certificate_init",
                crate::builtin::oosockets::certificate::init,
            ),
            (
                "Certificate_fingerprintOf",
                crate::builtin::oosockets::certificate::fingerprint_of,
            ),
            // A native only this crate's tests bind, for a wait that keeps
            // an object (`crate::builtin::oosockets::wait::tests`).
            #[cfg(test)]
            (
                "Test_keepAcrossWait",
                crate::builtin::oosockets::wait::tests::keep_across_wait,
            ),
        ],
    },
    // The upstream Windows build does not ship this Unix extension.
    #[cfg(unix)]
    RustLibrary {
        name: "rxunixsys",
        environment: None,
        opened: || {},
        lacks: crate::builtin::rxunixsys::lacks,
        nightly_only: false,
        // The table order.
        routines: &[
            ("SysSignal", crate::builtin::rxunixsys::signal),
            ("SysUname", crate::builtin::rxunixsys::uname),
            ("SysSetsid", crate::builtin::rxunixsys::setsid),
            ("SysGetsid", crate::builtin::rxunixsys::getsid),
            ("SysSetuid", crate::builtin::rxunixsys::setuid),
            ("SysGetuid", crate::builtin::rxunixsys::getuid),
            ("SysSeteuid", crate::builtin::rxunixsys::seteuid),
            ("SysGeteuid", crate::builtin::rxunixsys::geteuid),
            ("SysSetgid", crate::builtin::rxunixsys::setgid),
            ("SysGetgid", crate::builtin::rxunixsys::getgid),
            ("SysSetegid", crate::builtin::rxunixsys::setegid),
            ("SysGetegid", crate::builtin::rxunixsys::getegid),
            ("SysSetpgrp", crate::builtin::rxunixsys::setpgrp),
            ("SysGetpgrp", crate::builtin::rxunixsys::getpgrp),
            ("SysSetpgid", crate::builtin::rxunixsys::setpgid),
            ("SysGetpgid", crate::builtin::rxunixsys::getpgid),
            ("SysGetpid", crate::builtin::rxunixsys::getpid),
            ("SysGetppid", crate::builtin::rxunixsys::getppid),
            ("SysGettid", crate::builtin::rxunixsys::gettid),
            ("SysKill", crate::builtin::rxunixsys::kill),
            ("SysSymlink", crate::builtin::rxunixsys::symlink),
            ("SysLink", crate::builtin::rxunixsys::link),
            ("SysUnlink", crate::builtin::rxunixsys::unlink),
            ("SysChown", crate::builtin::rxunixsys::chown),
            ("SysLchown", crate::builtin::rxunixsys::lchown),
            ("SysChroot", crate::builtin::rxunixsys::chroot),
            ("SysUmask", crate::builtin::rxunixsys::umask),
            ("SysClose", crate::builtin::rxunixsys::close),
            ("SysGetpwnam", crate::builtin::rxunixsys::getpwnam),
            ("SysGetpwuid", crate::builtin::rxunixsys::getpwuid),
            ("SysGetgrnam", crate::builtin::rxunixsys::getgrnam),
            ("SysGetgrgid", crate::builtin::rxunixsys::getgrgid),
            ("SysStat", crate::builtin::rxunixsys::stat),
            ("SysAccess", crate::builtin::rxunixsys::access),
            ("SysEuidaccess", crate::builtin::rxunixsys::euidaccess),
            ("SysGetservbyname", crate::builtin::rxunixsys::getservbyname),
            ("SysGetservbyport", crate::builtin::rxunixsys::getservbyport),
            ("SysWordexp", crate::builtin::rxunixsys::wordexp),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("SysCrypt", crate::builtin::rxunixsys::crypt),
            ("SysSetxattr", crate::builtin::rxunixsys::setxattr),
            ("SysGetxattr", crate::builtin::rxunixsys::getxattr),
            ("SysListxattr", crate::builtin::rxunixsys::listxattr),
            ("SysRemovexattr", crate::builtin::rxunixsys::removexattr),
            ("SysGetsizeofptr", crate::builtin::rxunixsys::getsizeofptr),
            ("SysGethostname", crate::builtin::rxunixsys::gethostname),
            ("SysChmod", crate::builtin::rxunixsys::chmod),
            ("SysGeterrno", crate::builtin::rxunixsys::geterrno),
            ("SysGeterrnomsg", crate::builtin::rxunixsys::geterrnomsg),
            ("SysMkdirUnix", crate::builtin::rxunixsys::mkdir),
            ("SysRmdirUnix", crate::builtin::rxunixsys::rmdir),
            ("SysGetdirlist", crate::builtin::rxunixsys::getdirlist),
            ("SysGettzname1", crate::builtin::rxunixsys::gettzname1),
            ("SysGettzname2", crate::builtin::rxunixsys::gettzname2),
        ],
        methods: &[],
    },
];

/// The libraries this build has: a library only a nightly build has is
/// absent on the stable build, whose `nightly` is false.
fn libraries(nightly: bool) -> impl Iterator<Item = &'static RustLibrary> {
    LIBRARIES
        .iter()
        .filter(move |library| nightly || !library.nightly_only)
}

/// The library `name` names, or `None` for a name this crate leaves to the
/// shared-library search.
pub(crate) fn library(name: &[u8]) -> Option<&'static RustLibrary> {
    library_on(name, crate::NIGHTLY)
}

/// [`library`] on the channel `nightly` names, so a test can check the stable
/// build's answer on a nightly build.
fn library_on(name: &[u8], nightly: bool) -> Option<&'static RustLibrary> {
    libraries(nightly).find(|library| library.name.as_bytes() == name)
}

/// The body of a row of `library`, a library [`RustLibrary::open`] answered,
/// named `row`; `None` for any other library or row.
fn of<B: Copy>(
    library: &correxxt_api::load::Library,
    row: &[u8],
    table: fn(&RustLibrary) -> &'static [(&'static str, B)],
) -> Option<B> {
    // Unfiltered: a library only exists to answer here once `library` handed
    // out its table, and that lookup is the one place the channel decides
    // (spec: oosockets.index.nightly).
    let held = LIBRARIES
        .iter()
        .find(|candidate| library.name() == Some(candidate.name.as_bytes()))?;
    table(held)
        .iter()
        .find(|(name, _)| name.as_bytes() == row)
        .map(|(_, body)| *body)
}

/// The body of `library`'s routine row named `row`, where that row carries no
/// address and the library is one of these.
pub(crate) fn routine_body(
    library: &correxxt_api::load::Library,
    row: &[u8],
) -> Option<RoutineBody> {
    of(library, row, |held| held.routines)
}

/// The body of `library`'s method row named `row`, as [`routine_body`].
pub(crate) fn method_body(library: &correxxt_api::load::Library, row: &[u8]) -> Option<MethodBody> {
    of(library, row, |held| held.methods)
}

#[cfg(test)]
mod tests {
    use super::library_on;

    /// The `oosockets` library is there on the nightly channel only
    /// (spec: oosockets.index.nightly).
    #[test]
    fn oosockets_is_a_library_on_the_nightly_channel_only() {
        let on = |nightly| library_on(b"oosockets", nightly).map(|library| library.name);
        if cfg!(any(unix, windows)) {
            assert_eq!(on(true), Some("oosockets"));
        }
        assert_eq!(on(false), None);
    }

    /// The other libraries, the classic socket libraries among them, are there
    /// on both channels.
    #[test]
    fn the_other_libraries_are_there_on_both_channels() {
        let mut names = vec!["rxmath", "rxregexp", "hostemu", "correxxt_packages"];
        if cfg!(any(unix, windows)) {
            names.push("rxsock");
        }
        if cfg!(unix) {
            names.push("rxunixsys");
        }
        for name in names {
            for nightly in [false, true] {
                let found = library_on(name.as_bytes(), nightly).map(|library| library.name);
                assert_eq!(found, Some(name), "nightly: {nightly}");
            }
        }
    }
}

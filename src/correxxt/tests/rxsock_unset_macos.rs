//! A failed connection to an unset or default-valued address leaves the socket reusable.

#![cfg(target_os = "macos")]

use correxxt::{Invocation, run_program};

// spec: rxsock.sockets.deviation.258
#[test]
fn failed_connect_keeps_the_socket_reusable() {
    let source = r#"
a.family = 'AF_INET'; a.port = 0; a.addr = '127.0.0.1'
srv = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(srv, 'a.') SockListen(srv, 5) SockGetSockName(srv, 'n.')
b.family = 'AF_INET'; b.port = n.port
z. = ''
do stem over .array~of('b.', 'z.')
  c = SockSocket('AF_INET', 'SOCK_STREAM', 0)
  say SockConnect(c, stem)
  say SockGetSockName(c, 'local.') local.addr local.port
  say SockConnect(c, 'n.') SockGetPeerName(c, 'peer.') (peer.port = n.port)
  say SockClose(c)
end
s = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(s, 'b.') SockGetSockName(s, 'local.') local.addr (local.port > 0)
t = SockSocket('AF_INET', 'SOCK_STREAM', 0)
say SockBind(t, 'z.') SockGetSockName(t, 'local.') local.addr (local.port > 0)
u = SockSocket('AF_INET', 'SOCK_DGRAM', 0)
say SockSendTo(u, 'x', 'b.') SockSendTo(u, 'x', 'z.')
say SockClose(s) SockClose(t) SockClose(u) SockClose(srv)
::requires 'rxsock' library
"#;
    let outcome = run_program(
        "<rxsock-unset>",
        source.as_bytes().to_vec(),
        Invocation::none(),
    );
    assert_eq!(String::from_utf8_lossy(&outcome.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "0 0 0\n-1\n0 0.0.0.0 0\n0 0 1\n0\n-1\n0 0.0.0.0 0\n0 0 1\n0\n0 0 0.0.0.0 1\n0 0 0.0.0.0 1\n-1 -1\n0 0 0 0\n"
    );
}

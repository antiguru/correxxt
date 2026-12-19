use std::sync::Arc;

use rustls_pki_types::ServerName;

use super::*;
use crate::builtin::oosockets::tls::config;
use crate::builtin::oosockets::tls::settings::Settings;

/// The first bytes a client of `settings` sends for `host`.
fn client_hello(host: &str) -> Vec<u8> {
    let mut settings = Settings::default();
    // Anything trusted explicitly keeps the system's store out of the test.
    settings
        .trusted
        .push(rustls_pki_types::CertificateDer::from(vec![0x30, 0x00]));
    let client = config::client(&settings).expect("a client configuration");
    let name = ServerName::try_from(host.to_owned()).expect("a server name");
    let mut session =
        rustls::ClientConnection::new(Arc::clone(&client.config), name).expect("a client");
    let mut bytes = Vec::new();
    while session.wants_write() {
        session.write_tls(&mut bytes).expect("written to memory");
    }
    bytes
}

/// A server reads the name a client asks for as the client wrote it, in its
/// case, from the first record or from pieces of it
/// (`r[oosockets.tcpsocket.servername]`).
#[test]
fn the_name_a_client_hello_asks_for() {
    let hello = client_hello("OTHER.Example");
    assert_eq!(
        hello_name(&hello),
        Hello::Done(Some(b"OTHER.Example".to_vec()))
    );
    for cut in [0, 3, 5, 40, hello.len() - 1] {
        assert_eq!(hello_name(&hello[..cut]), Hello::More, "cut at {cut}");
    }
    // An address is no name: a client sends none.
    assert_eq!(hello_name(&client_hello("127.0.0.1")), Hello::Done(None));
    // Bytes in clear are no ClientHello.
    assert_eq!(hello_name(b"GET / HTTP/1.0\r\n"), Hello::Done(None));
}

/// Cipher suites are named as IANA registers them.
#[test]
fn cipher_names() {
    assert_eq!(
        cipher_name(rustls::CipherSuite::TLS13_AES_256_GCM_SHA384),
        "TLS_AES_256_GCM_SHA384"
    );
    assert_eq!(
        cipher_name(rustls::CipherSuite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384),
        "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384"
    );
}

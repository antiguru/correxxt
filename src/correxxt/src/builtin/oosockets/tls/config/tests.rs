//! The files `TLSOptions` reads and the configurations its settings make,
//! as cases of `tests/oosockets_tls_cases/config`: handshakes between a
//! client and a server in memory, with the certificates of
//! `tests/oosockets_tls/` (made by its `make.sh`).

use std::path::Path;

use rustls::{ClientConnection, Connection, ServerConnection};

use super::super::files::{self, FileError};
use super::super::settings::Own;
use super::*;

const CONFIG_CASES: &str = "tests/oosockets_tls_cases/config";
const FIXTURES: &str = "tests/oosockets_tls";

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(FIXTURES).join(name)
}

/// The password of a fixture: `test` for the keystores, but `empty.p12`.
fn password(name: &str) -> &'static [u8] {
    if name.ends_with(".p12") && name != "empty.p12" {
        b"test"
    } else {
        b""
    }
}

/// The subject's text of a certificate.
fn subject(der: &[u8]) -> String {
    let fields = x509::read(der).unwrap();
    String::from_utf8(x509::name_text(&fields.subject).unwrap()).unwrap()
}

/// What `identity` or `trusted` makes of a file, or the words of its error.
fn file_text(directive: &str, name: &str, password: &str) -> String {
    let path = fixture(name);
    let password = password.as_bytes();
    let result = match directive {
        "identity" => files::identity(&path, password).and_then(|identity| {
            check_identity(&identity.chain, &identity.key).map_err(|error| match error {
                Error::InconsistentKeys(_) => FileError::KeyMismatch,
                _ => FileError::KeyUnreadable(None),
            })?;
            let chain: Vec<String> = identity.chain.iter().map(|der| subject(der)).collect();
            let kind = match identity.key {
                rustls_pki_types::PrivateKeyDer::Pkcs1(_) => "PKCS#1",
                rustls_pki_types::PrivateKeyDer::Sec1(_) => "SEC1",
                rustls_pki_types::PrivateKeyDer::Pkcs8(_) => "PKCS#8",
                _ => "other",
            };
            Ok(format!("key {kind}, chain {}", chain.join(" | ")))
        }),
        "trusted" => files::trusted(&path, password).map(|certificates| {
            let subjects: Vec<String> = certificates.iter().map(|der| subject(der)).collect();
            format!("trusted {}", subjects.join(" | "))
        }),
        other => panic!("unknown directive {other:?}"),
    };
    match result {
        Ok(text) => text,
        Err(error) => format!("error: {}", error.words()),
    }
}

/// One end of a handshake, from words `key=value`.
#[derive(Default)]
struct End {
    settings: Settings,
    host: String,
    /// Whether the end takes TLS 1.2 only, which no setting makes.
    only_1_2: bool,
}

fn end(words: &str) -> End {
    let mut end = End {
        host: "localhost".to_string(),
        ..End::default()
    };
    for word in words.split_whitespace() {
        let (key, value) = word.split_once('=').unwrap_or((word, ""));
        let settings = &mut end.settings;
        match key {
            "trust" => settings
                .trusted
                .extend(files::trusted(&fixture(value), password(value)).unwrap()),
            "certificate" => {
                let identity = files::identity(&fixture(value), password(value)).unwrap();
                let names = x509::read(&identity.chain[0])
                    .unwrap()
                    .names
                    .iter()
                    .filter_map(|name| match name {
                        x509::AltName::Dns(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect();
                settings
                    .own
                    .push(Own::new(identity.chain, identity.key, names));
            }
            "names" => {
                let last = settings.own.pop().unwrap();
                let names = value
                    .split(',')
                    .map(|name| name.as_bytes().to_vec())
                    .collect();
                let key = Arc::try_unwrap(last.key).unwrap();
                settings.own.push(Own::new(last.chain, key, names));
            }
            "pin" => {
                let identity = files::trusted(&fixture(value), password(value)).unwrap();
                settings.pins.push(x509::sha256(&identity[0]));
            }
            "auth" => settings.client_auth = ClientAuth::from_word(value.as_bytes()).unwrap(),
            "min" => settings.min_version = MinVersion::from_word(value.as_bytes()).unwrap(),
            "alpn" => {
                settings.protocols = value
                    .split(',')
                    .map(|name| name.as_bytes().to_vec())
                    .collect()
            }
            "host" => end.host = value.to_string(),
            "only1.2" => end.only_1_2 = true,
            other => panic!("unknown setting {other:?}"),
        }
    }
    end
}

/// The words of an error one end found, as the socket classes will show
/// them.
fn error_text(error: &Error, server: bool) -> String {
    certificate_words(error, server)
        .map(str::to_string)
        .unwrap_or_else(|| format!("{error}"))
}

/// Moves what `from` has to send to `to`, and answers the error `to` finds
/// in it.
fn deliver(from: &mut Connection, to: &mut Connection) -> Result<bool, Error> {
    let mut moved = false;
    while from.wants_write() {
        let mut bytes = Vec::new();
        from.write_tls(&mut bytes).unwrap();
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            to.read_tls(&mut rest).unwrap();
            to.process_new_packets()?;
        }
        moved = true;
    }
    Ok(moved)
}

/// A handshake between a client and a server, and what came of it.
fn handshake(input: &str) -> String {
    let mut client_words = "";
    let mut server_words = "";
    for line in input.lines() {
        match line.split_once(' ').unwrap_or((line, "")) {
            ("client", words) => client_words = words,
            ("server", words) => server_words = words,
            _ => panic!("unknown line {line:?}"),
        }
    }
    let client_end = end(client_words);
    let server_end = end(server_words);
    let (client_config, named) = if client_end.only_1_2 {
        let verifier = ServerVerifier::new(Arc::new(client_end.settings.clone())).unwrap();
        let config = ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        (Arc::new(config), NamedIssuers::default())
    } else {
        match client(&client_end.settings) {
            Ok(client) => (client.config, client.named),
            Err(error) => return format!("client configuration: {error}\n"),
        }
    };
    let server_config = if server_end.only_1_2 {
        let settings = Arc::new(server_end.settings.clone());
        let identities = Arc::new(ServerIdentities {
            keys: certified(&settings).unwrap(),
            settings,
        });
        Arc::new(
            ServerConfig::builder_with_provider(provider())
                .with_protocol_versions(&[&rustls::version::TLS12])
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(identities),
        )
    } else {
        match server(&server_end.settings) {
            Ok(config) => config,
            Err(ServerError::Refused(refusal)) => return format!("refused: {refusal:?}\n"),
            Err(ServerError::Tls(error)) => return format!("server configuration: {error}\n"),
        }
    };
    let host = ServerName::try_from(client_end.host.clone()).unwrap();
    let mut client = Connection::from(ClientConnection::new(client_config, host).unwrap());
    let mut server = Connection::from(ServerConnection::new(server_config).unwrap());
    for _ in 0..16 {
        let sent = match deliver(&mut client, &mut server) {
            Ok(sent) => sent,
            Err(error) => return format!("server: {}\n", error_text(&error, true)),
        };
        let answered = match deliver(&mut server, &mut client) {
            Ok(answered) => answered,
            Err(error) => return format!("client: {}\n", error_text(&error, false)),
        };
        if !sent && !answered {
            break;
        }
    }
    assert!(!client.is_handshaking() && !server.is_handshaking());
    let (Connection::Client(client), Connection::Server(server)) = (&client, &server) else {
        unreachable!();
    };
    let mut text = format!("version: {:?}\n", client.protocol_version().unwrap());
    let presented = client.peer_certificates().unwrap();
    text += &format!("server's certificate: {}\n", subject(&presented[0]));
    match server.peer_certificates() {
        Some(chain) => text += &format!("client's certificate: {}\n", subject(&chain[0])),
        None => text += "client's certificate: none\n",
    }
    if let Some(protocol) = client.alpn_protocol() {
        text += &format!("protocol: {}\n", String::from_utf8_lossy(protocol));
    }
    for issuer in named.lock().unwrap().iter() {
        text += &format!(
            "named: {}\n",
            String::from_utf8(x509::name_text(issuer).unwrap()).unwrap()
        );
    }
    text
}

/// **The files `TLSOptions` reads, and handshakes with its settings**
/// (spec: oosockets.tlsoptions.files oosockets.tlsoptions.files.errors
/// oosockets.tlsoptions.trust oosockets.tlsoptions.certificate
/// oosockets.tlsoptions.certificate.sni oosockets.tlsoptions.certificate.client
/// oosockets.tlsoptions.clientcertificate oosockets.tlsoptions.minversion
/// oosockets.tlsoptions.protocols oosockets.tlsoptions.pin
/// oosockets.tlsoptions.server oosockets.index.trust
/// oosockets.index.trust.issuer).
#[test]
fn config_cases() {
    let mut cases = 0;
    datadriven::walk(CONFIG_CASES, |file| {
        file.run(|case| {
            cases += 1;
            match case.directive.as_str() {
                "identity" | "trusted" => {
                    let mut text = String::new();
                    for line in case.input.lines() {
                        let (name, password) = line.split_once(' ').unwrap_or((line, ""));
                        text +=
                            &format!("{line}: {}\n", file_text(&case.directive, name, password));
                    }
                    text
                }
                "handshake" => handshake(&case.input),
                other => panic!("unknown directive {other:?}"),
            }
        });
    });
    assert!(cases > 0, "{CONFIG_CASES} ran no case");
}

/// A certificate trusted itself is checked for the time, the host and the
/// purpose (`r[oosockets.index.trust.exact]`).
#[test]
fn trusted_itself_checks() {
    let der = files::trusted(&fixture("server.pem"), b"")
        .unwrap()
        .remove(0);
    let fields = x509::read(&der).unwrap();
    let inside = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
        u64::try_from(fields.not_before.unix_seconds() + 1).unwrap(),
    ));
    let host = ServerName::try_from("localhost").unwrap();
    assert!(check_trusted_itself(&der, Purpose::Server, Some(&host), inside).is_ok());
    let before = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
        u64::try_from(fields.not_before.unix_seconds() - 1).unwrap(),
    ));
    assert_eq!(
        check_trusted_itself(&der, Purpose::Server, Some(&host), before),
        Err(Error::InvalidCertificate(CertificateError::NotValidYet))
    );
    let after = UnixTime::since_unix_epoch(std::time::Duration::from_secs(
        u64::try_from(fields.not_after.unix_seconds() + 1).unwrap(),
    ));
    assert_eq!(
        check_trusted_itself(&der, Purpose::Server, Some(&host), after),
        Err(Error::InvalidCertificate(CertificateError::Expired))
    );
    let address = ServerName::try_from("127.0.0.1").unwrap();
    assert!(check_trusted_itself(&der, Purpose::Server, Some(&address), inside).is_ok());
    let other = ServerName::try_from("127.0.0.2").unwrap();
    assert_eq!(
        check_trusted_itself(&der, Purpose::Server, Some(&other), inside),
        Err(Error::InvalidCertificate(CertificateError::NotValidForName))
    );
    assert_eq!(
        check_trusted_itself(&der, Purpose::Client, None, inside),
        Err(Error::InvalidCertificate(CertificateError::InvalidPurpose))
    );
}

/// The moment of a certificate's validity in seconds since 1970, on both
/// sides of it and of a leap day.
#[test]
fn unix_seconds() {
    let moment = |year, month, day, hour, minute, second| x509::Moment {
        year,
        month,
        day,
        hour,
        minute,
        second,
    };
    assert_eq!(moment(1970, 1, 1, 0, 0, 0).unix_seconds(), 0);
    assert_eq!(moment(1969, 12, 31, 23, 59, 59).unix_seconds(), -1);
    assert_eq!(moment(2000, 3, 1, 0, 0, 0).unix_seconds(), 951_868_800);
    assert_eq!(
        moment(2024, 2, 29, 12, 30, 15).unix_seconds(),
        1_709_209_815
    );
    assert_eq!(moment(1, 1, 1, 0, 0, 0).unix_seconds(), -62_135_596_800);
}

/// A system whose store holds no certificate trusts none: a client that
/// trusts nothing explicitly is made, and a server's certificate is
/// `certificate is not trusted` (`r[oosockets.index.trust.system]`).
#[test]
fn an_empty_system_store_trusts_nothing() {
    let der = files::trusted(&fixture("server.pem"), b"")
        .unwrap()
        .remove(0);
    let empty = Err(Error::General(EMPTY_SYSTEM_STORE.to_string()));
    let verifier = ServerVerifier::with_system(Arc::new(Settings::default()), Some(empty))
        .expect("a client is made where the system trusts nothing");
    let host = ServerName::try_from("localhost").unwrap();
    let error = verifier
        .verify(&der, &[], &host, UnixTime::now())
        .expect_err("nothing is trusted");
    assert_eq!(
        certificate_words(&error, false),
        Some("certificate is not trusted")
    );
}

/// Any other failure to make the system's verifier is a failure of the client
/// to be made, not an untrusted certificate (`r[oosockets.index.trust.system]`).
#[test]
fn another_failure_of_the_system_verifier_fails_the_client() {
    let broken = Err(Error::General(
        "the system's store is unreadable".to_string(),
    ));
    let made = ServerVerifier::with_system(Arc::new(Settings::default()), Some(broken));
    assert!(matches!(made, Err(Error::General(why)) if why == "the system's store is unreadable"));
}

/// The system's verifier is kept once made, and a failure to make it is not:
/// the next handshake makes it again (`r[oosockets.tlssocket.new]`).
#[test]
fn a_failure_to_make_the_system_verifier_is_not_kept() {
    let slot = Mutex::new(None);
    let made = std::cell::Cell::new(0);
    let failing = || {
        made.set(made.get() + 1);
        Err(Error::General("the store cannot be read".to_string()))
    };
    assert!(system_verifier_by(&slot, failing).is_err());
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(files::trusted(&fixture("ca.pem"), b"").unwrap());
    let working = || {
        made.set(made.get() + 1);
        let verifier: Arc<dyn ServerCertVerifier> =
            WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
                .build()
                .map_err(|error| Error::General(error.to_string()))?;
        Ok(verifier)
    };
    let first = system_verifier_by(&slot, working).expect("made after a failure");
    let again =
        system_verifier_by(&slot, || panic!("the verifier is kept")).expect("the kept verifier");
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(made.get(), 2);
}

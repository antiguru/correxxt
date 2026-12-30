//! The `rustls` configurations of [`Settings`]: a client's and a server's,
//! with the verification both TLS and DTLS take (`r[oosockets.index.trust]`).
//!
//! A server's certificate is verified with the certificates trusted
//! explicitly, where there are any, and else by the system
//! (`rustls-platform-verifier`). A client's certificate is verified with the
//! certificates trusted explicitly only. A certificate trusted explicitly is also taken as it
//! is, without an authority above it: it is then checked only for being
//! valid now, for the host name and for the purpose
//! (`r[oosockets.index.trust.exact]`). A pin is checked after the
//! verification, which it does not replace.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{ResolvesClientCert, WebPkiServerVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ClientHello, ResolvesServerCert, WebPkiClientVerifier};
use rustls::sign::CertifiedKey;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, RootCertStore,
    ServerConfig, SignatureScheme, SupportedProtocolVersion,
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};

use super::settings::{ClientAuth, Settings, Version, name_matches};
use super::x509::{self, AltName};
use crate::Failure;
use crate::error::Raised;
use crate::forks::PerProcess;

/// The cryptography every configuration uses: `aws-lc-rs`'s.
pub(crate) fn provider() -> Arc<CryptoProvider> {
    static PROVIDER: OnceLock<Arc<CryptoProvider>> = OnceLock::new();
    Arc::clone(correxxt_api::once::once(&PROVIDER, || {
        Arc::new(rustls::crypto::aws_lc_rs::default_provider())
    }))
}

/// The versions of TLS from `oldest` to `newest`
/// (`r[oosockets.tlsoptions.maxversion]`). None where `oldest` is the newer,
/// which the settings never have.
fn versions(oldest: Version, newest: Version) -> &'static [&'static SupportedProtocolVersion] {
    static BOTH: [&SupportedProtocolVersion; 2] =
        [&rustls::version::TLS13, &rustls::version::TLS12];
    static ONLY_1_2: [&SupportedProtocolVersion; 1] = [&rustls::version::TLS12];
    static ONLY_1_3: [&SupportedProtocolVersion; 1] = [&rustls::version::TLS13];
    match (oldest, newest) {
        (Version::V1_2, Version::V1_3) => &BOTH,
        (Version::V1_2, Version::V1_2) => &ONLY_1_2,
        (Version::V1_3, Version::V1_3) => &ONLY_1_3,
        (Version::V1_3, Version::V1_2) => &[],
    }
}

// --- What a server's settings must have --------------------------------------

/// Settings that cannot make a server (`r[oosockets.tlsoptions.server]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No certificate of its own.
    NoCertificate,
    /// A pin, which only a client has.
    Pinned,
    /// It asks its clients for a certificate and trusts nothing explicitly.
    TrustsNothing(ClientAuth),
}

impl Refusal {
    /// The `SYNTAX` condition the refusal raises from `who`, the method
    /// that makes the server (`TLSServerSocket~new`).
    pub(crate) fn failure(self, who: &str) -> Failure {
        match self {
            Refusal::NoCertificate => Raised::syntax(
                88,
                917,
                vec![
                    b"options".to_vec(),
                    b"must have the server's certificate (TLSOptions~certificate)".to_vec(),
                ],
            ),
            Refusal::Pinned => Raised::syntax(
                88,
                938,
                vec![
                    b"TLSOptions~pin".to_vec(),
                    who.as_bytes().to_vec(),
                    b"TLSOptions~trust with the clients' certificates".to_vec(),
                ],
            ),
            Refusal::TrustsNothing(mode) => Raised::syntax(
                88,
                938,
                vec![
                    format!("TLSOptions~clientCertificate \"{}\"", mode.word()).into_bytes(),
                    b"the system's trusted certificates".to_vec(),
                    b"TLSOptions~trust with the clients' certificates or their CA".to_vec(),
                ],
            ),
        }
        .into()
    }
}

/// Checks that `settings` can make a server: a certificate of its own, no
/// pin, and certificates trusted explicitly where it asks its clients for
/// one, checked in that order.
pub(crate) fn check_server(settings: &Settings) -> Result<(), Refusal> {
    if settings.own.is_empty() {
        return Err(Refusal::NoCertificate);
    }
    if !settings.pins.is_empty() {
        return Err(Refusal::Pinned);
    }
    if settings.client_auth != ClientAuth::None && settings.trusted.is_empty() {
        return Err(Refusal::TrustsNothing(settings.client_auth));
    }
    Ok(())
}

// --- Words ---------------------------------------------------------------------

/// The failure of a pin: the verified certificate is none of those pinned.
#[derive(Debug)]
struct NotPinned;

impl std::fmt::Display for NotPinned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("certificate is not one of those pinned")
    }
}

impl std::error::Error for NotPinned {}

/// The words for a failed verification of the other end's certificate
/// (`r[oosockets.index.trust.words]`), which read the same on every system.
/// `server` says whether this end is the server, which verifies a client's.
/// `None` for an error that is not about the certificate.
pub(crate) fn certificate_words(error: &Error, server: bool) -> Option<&'static str> {
    Some(match error {
        Error::NoCertificatesPresented => "the client sent no certificate",
        // A revocation list the chain was checked against whose signature
        // its issuer's key does not verify
        // (`r[oosockets.tlsoptions.revocationlist.check]`).
        Error::InvalidCertRevocationList(_) => "revocation list is not valid",

        Error::InvalidCertificate(problem) => match problem {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                "certificate has expired"
            }
            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
                "certificate is not valid yet"
            }
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                "certificate does not match the host name"
            }
            CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. } => {
                if server {
                    "certificate is not for a TLS client"
                } else {
                    "certificate is not for a TLS server"
                }
            }
            CertificateError::Revoked => "certificate is revoked",
            CertificateError::Other(other) if other.0.is::<NotPinned>() => {
                "certificate is not one of those pinned"
            }
            _ => "certificate is not trusted",
        },
        _ => return None,
    })
}

// --- Verification ----------------------------------------------------------------

/// What a certificate is checked for, as its extended key usage names it.
#[derive(Clone, Copy, Debug)]
enum Purpose {
    Server,
    Client,
}

impl Purpose {
    /// The object identifier's content: `id-kp-serverAuth`, `id-kp-clientAuth`.
    fn oid(self) -> &'static [u8] {
        match self {
            Purpose::Server => &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01],
            Purpose::Client => &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x02],
        }
    }
}

/// The checks a certificate trusted explicitly passes in place of a chain:
/// valid at `now`, for `host` where a server's, and for `purpose` where it
/// names purposes.
fn check_trusted_itself(
    der: &[u8],
    purpose: Purpose,
    host: Option<&ServerName<'_>>,
    now: UnixTime,
) -> Result<(), Error> {
    let fields = x509::read(der).ok_or(Error::InvalidCertificate(CertificateError::BadEncoding))?;
    let now = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
    if now < fields.not_before.unix_seconds() {
        return Err(Error::InvalidCertificate(CertificateError::NotValidYet));
    }
    if now > fields.not_after.unix_seconds() {
        return Err(Error::InvalidCertificate(CertificateError::Expired));
    }
    if let Some(host) = host
        && !for_host(&fields.names, host)
    {
        return Err(Error::InvalidCertificate(CertificateError::NotValidForName));
    }
    if fields
        .purposes
        .as_ref()
        .is_some_and(|purposes| !purposes.iter().any(|oid| oid == purpose.oid()))
    {
        return Err(Error::InvalidCertificate(CertificateError::InvalidPurpose));
    }
    Ok(())
}

/// Whether the alternative names are for `host`: a DNS name for a name, an
/// IP address for an address.
fn for_host(names: &[AltName], host: &ServerName<'_>) -> bool {
    match host {
        ServerName::DnsName(dns) => names.iter().any(|name| match name {
            AltName::Dns(pattern) => name_matches(pattern, dns.as_ref().as_bytes()),
            _ => false,
        }),
        ServerName::IpAddress(address) => {
            let address = std::net::IpAddr::from(*address);
            names.contains(&AltName::Ip(address))
        }
        _ => false,
    }
}

/// The certificates trusted explicitly that may issue others, as anchors
/// of a chain (`r[oosockets.index.trust.issuer]`). The others count only
/// as the other end's certificate itself.
fn anchors(settings: &Settings) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(
        settings
            .trusted
            .iter()
            // Every certificate trusted is readable (`r[oosockets.tlsoptions.files]`).
            .filter(|der| x509::read(der).is_some_and(|fields| fields.may_issue()))
            .cloned(),
    );
    roots
}

/// The system's verifier, one for the process once it is made: making it
/// loads the system's trusted certificates (`r[oosockets.index.trust.system]`).
/// A failure to make it is not kept, so that a later handshake tries again
/// (`r[oosockets.tlssocket.new]`).
fn system_verifier() -> Result<Arc<dyn ServerCertVerifier>, Error> {
    static SYSTEM: PerProcess<Mutex<Option<Arc<dyn ServerCertVerifier>>>> =
        PerProcess::new(|| Mutex::new(None));
    system_verifier_by(SYSTEM.get(), || {
        rustls_platform_verifier::Verifier::new(provider()).map(|verifier| {
            let verifier: Arc<dyn ServerCertVerifier> = Arc::new(verifier);
            verifier
        })
    })
}

/// The system's verifier kept in `slot`, made by `make` where none is kept.
/// A verifier made is kept, a failure is not.
fn system_verifier_by(
    slot: &Mutex<Option<Arc<dyn ServerCertVerifier>>>,
    make: impl FnOnce() -> Result<Arc<dyn ServerCertVerifier>, Error>,
) -> Result<Arc<dyn ServerCertVerifier>, Error> {
    // The lock is held while the verifier is made, so that handshakes that
    // start together load the store once.
    let mut kept = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(verifier) = kept.as_ref() {
        return Ok(Arc::clone(verifier));
    }
    let verifier = make()?;
    *kept = Some(Arc::clone(&verifier));
    Ok(verifier)
}

/// The other end's certificate as a client's verification saw it, which a
/// failure of the verification is named by.
pub(crate) type Presented = Arc<Mutex<Option<Vec<u8>>>>;

/// The error the system's verifier makes where the system's store holds no
/// certificate it can use: the one failure of making it that is not an error
/// of the client.
const EMPTY_SYSTEM_STORE: &str = "No CA certificates were loaded from the system";

/// The verification of a server's certificate by a client.
#[derive(Debug)]
pub(crate) struct ServerVerifier {
    /// The chain's verification, by the certificates trusted or by the
    /// system. `None` where nothing can be an anchor: no certificate trusted
    /// explicitly may issue others, or the system's store holds none.
    chain: Option<Arc<dyn ServerCertVerifier>>,
    settings: Arc<Settings>,
    provider: Arc<CryptoProvider>,
    /// The last certificate verified.
    presented: Presented,
}

impl ServerVerifier {
    /// The verifier of `settings`.
    pub(crate) fn new(settings: Arc<Settings>) -> Result<ServerVerifier, Error> {
        let system = settings.trusted.is_empty().then(system_verifier);
        ServerVerifier::with_system(settings, system)
    }

    /// The verifier of `settings`, with `system`, the system's verifier as
    /// it was made, where `settings` trusts nothing explicitly.
    fn with_system(
        settings: Arc<Settings>,
        system: Option<Result<Arc<dyn ServerCertVerifier>, Error>>,
    ) -> Result<ServerVerifier, Error> {
        let provider = provider();
        let chain: Option<Arc<dyn ServerCertVerifier>> = if let Some(system) = system {
            // A system whose store holds no certificate trusts none: every
            // server's certificate is then not trusted
            // (`r[oosockets.index.trust.system]`). Any other failure to make
            // the verifier is the client's failure to be made.
            match system {
                Ok(verifier) => Some(verifier),
                Err(Error::General(why)) if why == EMPTY_SYSTEM_STORE => None,
                Err(error) => return Err(error),
            }
        } else {
            let roots = anchors(&settings);
            if roots.is_empty() {
                None
            } else {
                Some(
                    WebPkiServerVerifier::builder_with_provider(
                        Arc::new(roots),
                        Arc::clone(&provider),
                    )
                    .with_crls(settings.revocation_lists.clone())
                    .allow_unknown_revocation_status()
                    .build()
                    .map_err(|error| Error::General(error.to_string()))?,
                )
            }
        };
        Ok(ServerVerifier {
            chain,
            settings,
            provider,
            presented: Presented::default(),
        })
    }

    /// Verifies a server's certificate `end_entity`, with the certificates
    /// it sent after it, for `host` at `now`: the chain or the certificate
    /// trusted itself, then the pins.
    pub(crate) fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        host: &ServerName<'_>,
        now: UnixTime,
    ) -> Result<(), Error> {
        if let Ok(mut presented) = self.presented.lock() {
            *presented = Some(end_entity.as_ref().to_vec());
        }
        let chained = match &self.chain {
            Some(chain) => chain
                .verify_server_cert(end_entity, intermediates, host, &[], now)
                .map(|_| ()),
            None => Err(Error::InvalidCertificate(CertificateError::UnknownIssuer)),
        };
        if let Err(error) = chained {
            if !self.settings.trusts_exactly(end_entity) {
                return Err(error);
            }
            check_trusted_itself(end_entity, Purpose::Server, Some(host), now)?;
        }
        if !self.settings.pinned(end_entity) {
            return Err(Error::InvalidCertificate(CertificateError::Other(
                rustls::OtherError(Arc::new(NotPinned)),
            )));
        }
        Ok(())
    }
}

impl ServerCertVerifier for ServerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.verify(end_entity, intermediates, server_name, now)
            .map(|()| ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// The verification of a client's certificate by a server that asks for
/// one: with the certificates trusted explicitly, whose subjects it names
/// to its clients (`r[oosockets.tlsoptions.clientcertificate.issuers]`).
#[derive(Debug)]
pub(crate) struct ClientVerifier {
    chain: Option<Arc<dyn ClientCertVerifier>>,
    settings: Arc<Settings>,
    provider: Arc<CryptoProvider>,
    /// The subjects of the certificates trusted, in their order.
    subjects: Vec<DistinguishedName>,
}

impl ClientVerifier {
    /// The verifier of `settings`, whose `client_auth` asks.
    pub(crate) fn new(settings: Arc<Settings>) -> Result<ClientVerifier, Error> {
        let provider = provider();
        let roots = anchors(&settings);
        let chain = if roots.is_empty() {
            None
        } else {
            Some(
                WebPkiClientVerifier::builder_with_provider(Arc::new(roots), Arc::clone(&provider))
                    .allow_unauthenticated()
                    .with_crls(settings.revocation_lists.clone())
                    .allow_unknown_revocation_status()
                    .build()
                    .map_err(|error| Error::General(error.to_string()))?,
            )
        };
        let subjects = settings
            .trusted
            .iter()
            .filter_map(|der| x509::read(der))
            .map(|fields| DistinguishedName::from(fields.subject))
            .collect();
        Ok(ClientVerifier {
            chain,
            settings,
            provider,
            subjects,
        })
    }

    /// Verifies a client's certificate `end_entity`, with the certificates
    /// it sent after it, at `now`: the chain, or the certificate trusted
    /// itself.
    pub(crate) fn verify(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<(), Error> {
        let chained = match &self.chain {
            Some(chain) => chain
                .verify_client_cert(end_entity, intermediates, now)
                .map(|_| ()),
            None => Err(Error::InvalidCertificate(CertificateError::UnknownIssuer)),
        };
        match chained {
            Ok(()) => Ok(()),
            Err(_) if self.settings.trusts_exactly(end_entity) => {
                check_trusted_itself(end_entity, Purpose::Client, None, now)
            }
            Err(error) => Err(error),
        }
    }
}

impl ClientCertVerifier for ClientVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        self.settings.client_auth == ClientAuth::Require
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &self.subjects
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.verify(end_entity, intermediates, now)
            .map(|()| ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

// --- Own certificates -----------------------------------------------------------

/// The own certificates of `settings` with their signing keys, in order.
fn certified(settings: &Settings) -> Result<Vec<Arc<CertifiedKey>>, Error> {
    let provider = provider();
    settings
        .own
        .iter()
        .map(|own| {
            CertifiedKey::from_der(own.chain.clone(), own.key.clone_key(), &provider).map(Arc::new)
        })
        .collect()
}

/// Checks that `chain`'s first certificate and `key` belong together, as
/// [`certified`] will take them.
pub(crate) fn check_identity(
    chain: &[CertificateDer<'static>],
    key: &rustls_pki_types::PrivateKeyDer<'static>,
) -> Result<(), Error> {
    CertifiedKey::from_der(chain.to_vec(), key.clone_key(), &provider()).map(|_| ())
}

/// The authorities a server named to this client, each a `Name`'s DER,
/// as its certificate request had them. Empty until a server asks
/// (`r[oosockets.tlsoptions.clientcertificate.issuers]`).
pub(crate) type NamedIssuers = Arc<Mutex<Vec<Vec<u8>>>>;

/// A client's own certificates, presented to a server that asks.
#[derive(Debug)]
struct ClientIdentities {
    settings: Arc<Settings>,
    keys: Vec<Arc<CertifiedKey>>,
    named: NamedIssuers,
}

impl ResolvesClientCert for ClientIdentities {
    fn resolve(
        &self,
        root_hint_subjects: &[&[u8]],
        _sigschemes: &[SignatureScheme],
    ) -> Option<Arc<CertifiedKey>> {
        if let Ok(mut named) = self.named.lock() {
            *named = root_hint_subjects
                .iter()
                .map(|name| name.to_vec())
                .collect();
        }
        let index = self.settings.client_own(root_hint_subjects)?;
        self.keys.get(index).cloned()
    }

    fn has_certs(&self) -> bool {
        !self.keys.is_empty()
    }
}

/// A server's own certificates, the one presented chosen by the host name
/// the client asked for.
#[derive(Debug)]
struct ServerIdentities {
    settings: Arc<Settings>,
    keys: Vec<Arc<CertifiedKey>>,
}

impl ResolvesServerCert for ServerIdentities {
    fn resolve(&self, client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let host = client_hello.server_name().map(str::as_bytes);
        let index = self.settings.server_own(host)?;
        self.keys.get(index).cloned()
    }
}

// --- Configurations ------------------------------------------------------------

/// A client's configuration, and the authorities a server names to it.
#[derive(Debug)]
pub(crate) struct Client {
    pub(crate) config: Arc<ClientConfig>,
    pub(crate) named: NamedIssuers,
    pub(crate) presented: Presented,
}

/// The configuration of a client with `settings`
/// (`r[oosockets.tlsoptions.client]`).
pub(crate) fn client(settings: &Settings) -> Result<Client, Error> {
    let settings = Arc::new(settings.clone());
    let verifier = Arc::new(ServerVerifier::new(Arc::clone(&settings))?);
    let presented = Arc::clone(&verifier.presented);
    let named = NamedIssuers::default();
    let identities = Arc::new(ClientIdentities {
        keys: certified(&settings)?,
        settings: Arc::clone(&settings),
        named: Arc::clone(&named),
    });
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(versions(settings.min_version, settings.max_version))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_cert_resolver(identities);
    config.alpn_protocols = settings.protocols.clone();
    Ok(Client {
        config: Arc::new(config),
        named,
        presented,
    })
}

/// What keeps settings from making a server.
#[derive(Debug)]
pub(crate) enum ServerError {
    Refused(Refusal),
    Tls(
        #[cfg_attr(
            not(test),
            expect(
                dead_code,
                reason = "a server that cannot be made is said in the package's words"
            )
        )]
        Error,
    ),
}

/// The configuration of a server with `settings`
/// (`r[oosockets.tlsoptions.server]`).
pub(crate) fn server(settings: &Settings) -> Result<Arc<ServerConfig>, ServerError> {
    check_server(settings).map_err(ServerError::Refused)?;
    let settings = Arc::new(settings.clone());
    let identities = Arc::new(ServerIdentities {
        keys: certified(&settings).map_err(ServerError::Tls)?,
        settings: Arc::clone(&settings),
    });
    let builder = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(versions(settings.min_version, settings.max_version))
        .map_err(ServerError::Tls)?;
    let mut config = if settings.client_auth == ClientAuth::None {
        builder.with_no_client_auth().with_cert_resolver(identities)
    } else {
        let verifier =
            Arc::new(ClientVerifier::new(Arc::clone(&settings)).map_err(ServerError::Tls)?);
        builder
            .with_client_cert_verifier(verifier)
            .with_cert_resolver(identities)
    };
    config.alpn_protocols = settings.protocols.clone();
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests;

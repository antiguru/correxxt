//! The settings of a TLS or DTLS connection, as a `TLSOptions` object holds
//! them (`spec/src/oosockets/tlsoptions.md`): what is trusted, this end's own
//! certificates, whether a server asks its clients for one, the pins, the
//! application protocols and the versions taken.
//!
//! The model belongs to no TLS library: [`super::config`] turns it into a
//! `rustls` configuration, and the DTLS classes into their own.

use std::sync::Arc;

use rustls_pki_types::{CertificateDer, CertificateRevocationListDer, PrivateKeyDer};

use super::x509;

/// Whether a server asks its clients for a certificate
/// (`r[oosockets.tlsoptions.clientcertificate]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClientAuth {
    #[default]
    None,
    Request,
    Require,
}

impl ClientAuth {
    pub(crate) fn word(self) -> &'static str {
        match self {
            ClientAuth::None => "none",
            ClientAuth::Request => "request",
            ClientAuth::Require => "require",
        }
    }

    /// The setting a word names, in any case.
    pub(crate) fn from_word(word: &[u8]) -> Option<ClientAuth> {
        [ClientAuth::None, ClientAuth::Request, ClientAuth::Require]
            .into_iter()
            .find(|mode| mode.word().as_bytes().eq_ignore_ascii_case(word))
    }
}

/// A version of TLS, the oldest taken or the newest spoken
/// (`r[oosockets.tlsoptions.minversion]`, `r[oosockets.tlsoptions.maxversion]`).
/// The order is the versions' own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Version {
    V1_2,
    V1_3,
}

impl Version {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Version::V1_2 => "1.2",
            Version::V1_3 => "1.3",
        }
    }

    /// The version a word names: its number, `1.2` or `1.3`, alone or after
    /// `TLS` or `DTLS` and maybe a `v`, as `protocol` says it, these letters
    /// in any case (`r[oosockets.tlsoptions.versions]`).
    pub(crate) fn from_word(word: &[u8]) -> Option<Version> {
        let prefixed = |prefix: &[u8]| {
            word.get(..prefix.len())
                .filter(|head| head.eq_ignore_ascii_case(prefix))
                .map(|_| &word[prefix.len()..])
        };
        let number = match prefixed(b"DTLS").or_else(|| prefixed(b"TLS")) {
            Some(rest) => match rest.first() {
                Some(b'v' | b'V') => &rest[1..],
                _ => rest,
            },
            None => word,
        };
        [Version::V1_2, Version::V1_3]
            .into_iter()
            .find(|version| version.word().as_bytes() == number)
    }
}

/// A certificate this end presents, with its key and the host names a
/// server presents it for (`r[oosockets.tlsoptions.certificate]`).
#[derive(Clone, Debug)]
pub(crate) struct Own {
    /// The certificate, then the certificates that issued it.
    pub(crate) chain: Vec<CertificateDer<'static>>,
    pub(crate) key: Arc<PrivateKeyDer<'static>>,
    /// Each a DNS name, maybe with `*.` before it, in lower case and without
    /// a dot at its end.
    pub(crate) names: Vec<Vec<u8>>,
    /// The subjects and issuers of the chain's certificates, each a
    /// `Name`'s DER, which a server's list of authorities is matched against
    /// (`r[oosockets.tlsoptions.certificate.client]`).
    pub(crate) authorities: Vec<Vec<u8>>,
}

impl Own {
    pub(crate) fn new(
        chain: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
        names: Vec<Vec<u8>>,
    ) -> Own {
        let authorities = chain
            .iter()
            .filter_map(|der| x509::read(der))
            .flat_map(|fields| [fields.subject, fields.issuer])
            .collect();
        Own {
            chain,
            key: Arc::new(key),
            names: names.iter().map(|name| normal_name(name)).collect(),
            authorities,
        }
    }
}

/// A host name as names are compared: in lower case, without a dot at its
/// end.
pub(crate) fn normal_name(name: &[u8]) -> Vec<u8> {
    let name = name.strip_suffix(b".").unwrap_or(name);
    name.to_ascii_lowercase()
}

/// Whether the name `pattern` (a DNS name, maybe with `*.` before it) is for
/// the host `host`: the same name, or for `*.rest` one label before `rest`
/// (`r[oosockets.tlsoptions.certificate.names]`). Both are compared without
/// regard to case and without a dot at their end.
pub(crate) fn name_matches(pattern: &[u8], host: &[u8]) -> bool {
    let pattern = normal_name(pattern);
    let host = normal_name(host);
    match pattern.strip_prefix(b"*.") {
        Some(rest) => host
            .iter()
            .position(|byte| *byte == b'.')
            .is_some_and(|dot| dot > 0 && host[dot + 1..] == *rest),
        None => pattern == host,
    }
}

/// The settings of a `TLSOptions` object.
#[derive(Clone, Debug)]
pub(crate) struct Settings {
    /// The certificates trusted explicitly, empty where the system decides.
    pub(crate) trusted: Vec<CertificateDer<'static>>,
    /// This end's own certificates, in the order given.
    pub(crate) own: Vec<Own>,
    pub(crate) client_auth: ClientAuth,
    /// The SHA-256 fingerprints a client pins.
    pub(crate) pins: Vec<[u8; 32]>,
    /// The revocation lists the verifiers check against, each source's in
    /// the order given (`r[oosockets.tlsoptions.revocationlist]`).
    pub(crate) revocation_lists: Vec<CertificateRevocationListDer<'static>>,
    /// How many times a revocation list was given.
    pub(crate) revocation_sources: usize,
    /// The application protocols, the preferred first.
    pub(crate) protocols: Vec<Vec<u8>>,
    /// The oldest version taken and the newest spoken, the oldest never
    /// the newer of the two.
    pub(crate) min_version: Version,
    pub(crate) max_version: Version,
}

impl Default for Settings {
    /// The settings of `TLSOptions~new` (`r[oosockets.tlsoptions.new]`).
    fn default() -> Settings {
        Settings {
            trusted: Vec::new(),
            own: Vec::new(),
            client_auth: ClientAuth::default(),
            pins: Vec::new(),
            revocation_lists: Vec::new(),
            revocation_sources: 0,
            protocols: Vec::new(),
            min_version: Version::V1_2,
            max_version: Version::V1_3,
        }
    }
}

impl Settings {
    /// The index of the own certificate a server presents to a client that
    /// asked for `host` (SNI), or that asked for none
    /// (`r[oosockets.tlsoptions.certificate.sni]`): one with that exact name,
    /// else one with a wildcard for it, else the first.
    pub(crate) fn server_own(&self, host: Option<&[u8]>) -> Option<usize> {
        if let Some(host) = host {
            let host = normal_name(host);
            let exact = self.own.iter().position(|own| own.names.contains(&host));
            let wildcard = || {
                self.own.iter().position(|own| {
                    own.names
                        .iter()
                        .any(|name| name.starts_with(b"*.") && name_matches(name, &host))
                })
            };
            if let Some(index) = exact.or_else(wildcard) {
                return Some(index);
            }
        }
        (!self.own.is_empty()).then_some(0)
    }

    /// The index of the own certificate a client presents to a server that
    /// named `authorities` (`r[oosockets.tlsoptions.certificate.client]`):
    /// the first whose chain has one of them, else the first.
    pub(crate) fn client_own(&self, authorities: &[&[u8]]) -> Option<usize> {
        self.own
            .iter()
            .position(|own| {
                own.authorities
                    .iter()
                    .any(|name| authorities.contains(&name.as_slice()))
            })
            .or_else(|| (!self.own.is_empty()).then_some(0))
    }

    /// Whether `der` is one of the certificates trusted explicitly.
    pub(crate) fn trusts_exactly(&self, der: &[u8]) -> bool {
        self.trusted.iter().any(|trusted| trusted.as_ref() == der)
    }

    /// Whether the SHA-256 fingerprint of `der` is pinned. With no pin,
    /// every certificate is (`r[oosockets.tlsoptions.pin]`).
    pub(crate) fn pinned(&self, der: &[u8]) -> bool {
        self.pins.is_empty() || self.pins.contains(&x509::sha256(der))
    }
}

//! What a failure of TLS says: the words of the first item of `ADDITIONAL`
//! and of a socket's description, and the error's name and number
//! (`r[oosockets.tlssocket.failures]`).

use rustls::{AlertDescription, Error};

use super::config::certificate_words;
use super::x509;
use crate::builtin::oosockets::error::{Kind, NetError, Place};

/// A failure of TLS on a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failed {
    /// What failed, in the package's words.
    pub(crate) words: String,
    /// The error's name, and its number (0 where it has none).
    pub(crate) name: String,
    pub(crate) number: i64,
    /// The kind of the failure (`r[oosockets.index.errors.kind]`).
    kind: Kind,
    /// The words are said after `handshake failed:` in the first item of
    /// `ADDITIONAL`; those of a certificate and of an ended connection are
    /// said alone.
    prefixed: bool,
}

impl Failed {
    /// The failure `error` of a handshake, or of a connection whose handshake
    /// has ended; `server` says whether this end is the server. `presented`
    /// is the certificate the other end presented, where one was.
    pub(crate) fn of(error: &Error, server: bool, presented: Option<&[u8]>) -> Failed {
        if let Some(words) = certificate_words(error, server) {
            let (name, number) = certificate_name(words, presented);
            let kind = if words == "certificate is revoked" {
                Kind::Revoked
            } else {
                Kind::Certificate
            };
            return Failed {
                words: words.to_owned(),
                name: name.to_owned(),
                number,
                kind,
                prefixed: false,
            };
        }
        let words = match error {
            Error::NoApplicationProtocol
            | Error::AlertReceived(AlertDescription::NoApplicationProtocol) => {
                "no application protocol in common".to_owned()
            }
            Error::AlertReceived(alert) => format!("alert from the peer: {}", alert_words(*alert)),
            Error::InvalidMessage(_) => "the peer does not speak TLS".to_owned(),
            Error::InappropriateMessage { .. }
            | Error::InappropriateHandshakeMessage { .. }
            | Error::PeerMisbehaved(_)
            | Error::DecryptError
            | Error::PeerSentOversizedRecord => "the peer broke the protocol".to_owned(),
            Error::PeerIncompatible(_) => "no version or cipher in common".to_owned(),
            _ => "the protocol failed".to_owned(),
        };
        Failed {
            words,
            name: "TLS".to_owned(),
            number: 0,
            kind: Kind::Other,
            prefixed: true,
        }
    }

    /// The other end closed the connection before the handshake was made.
    pub(crate) fn ended_in_handshake() -> Failed {
        Failed {
            words: "the peer closed the connection during the handshake".to_owned(),
            name: "EOF".to_owned(),
            number: 0,
            kind: Kind::Closed,
            prefixed: false,
        }
    }

    /// What a socket's description says after `ERROR:`.
    pub(crate) fn description(&self) -> String {
        format!("TLS handshake failed: {}", self.words)
    }

    /// The failure as the `SYNTAX` condition reports it.
    pub(crate) fn net_error(&self) -> NetError {
        let what = if self.prefixed {
            format!("handshake failed: {}", self.words)
        } else {
            self.words.clone()
        };
        NetError {
            what,
            name: self.name.clone(),
            number: self.number,
            text: String::new(),
            place: Place::Tls,
            kind: self.kind,
        }
    }
}

/// The name and number a failed verification with `words` is known by, the
/// same on every system (`r[oosockets.tlssocket.failures.names]`). `presented`
/// is the other end's certificate, where it presented one.
fn certificate_name(words: &str, presented: Option<&[u8]>) -> (&'static str, i64) {
    match words {
        "certificate has expired" => ("X509_V_ERR_CERT_HAS_EXPIRED", 10),
        "certificate is not valid yet" => ("X509_V_ERR_CERT_NOT_YET_VALID", 9),
        "certificate does not match the host name" => ("X509_V_ERR_HOSTNAME_MISMATCH", 62),
        "certificate is not for a TLS client" | "certificate is not for a TLS server" => {
            ("X509_V_ERR_INVALID_PURPOSE", 26)
        }
        "certificate is revoked" => ("X509_V_ERR_CERT_REVOKED", 23),
        "certificate is not one of those pinned" => ("X509_V_ERR_APPLICATION_VERIFICATION", 50),
        "certificate is not trusted"
            if presented
                .and_then(x509::read)
                .is_some_and(|fields| fields.subject == fields.issuer) =>
        {
            ("X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT", 18)
        }
        "certificate is not trusted" => ("X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY", 20),
        _ => ("TLS", 0),
    }
}

/// An alert's name in words: `UnknownCA` is `unknown ca`.
fn alert_words(alert: AlertDescription) -> String {
    let name = format!("{alert:?}");
    let mut words = String::with_capacity(name.len() + 4);
    let mut previous_lower = false;
    for character in name.chars() {
        if character.is_ascii_uppercase() && previous_lower {
            words.push(' ');
        }
        previous_lower = character.is_ascii_lowercase();
        words.push(character.to_ascii_lowercase());
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind of each failure of a handshake (`r[oosockets.index.errors.kind]`).
    #[test]
    fn kinds_of_failures() {
        use rustls::CertificateError;
        let kind = |failed: Failed| failed.net_error().kind;
        let certificate = |problem| Failed::of(&Error::InvalidCertificate(problem), false, None);
        assert_eq!(
            kind(certificate(CertificateError::Expired)),
            Kind::Certificate
        );
        assert_eq!(
            kind(certificate(CertificateError::UnknownIssuer)),
            Kind::Certificate
        );
        assert_eq!(kind(certificate(CertificateError::Revoked)), Kind::Revoked);
        assert_eq!(
            kind(Failed::of(&Error::NoCertificatesPresented, true, None)),
            Kind::Certificate
        );
        assert_eq!(kind(Failed::ended_in_handshake()), Kind::Closed);
        assert_eq!(
            kind(Failed::of(
                &Error::AlertReceived(AlertDescription::BadCertificate),
                true,
                None
            )),
            Kind::Other
        );
        assert_eq!(
            kind(Failed::of(&Error::NoApplicationProtocol, false, None)),
            Kind::Other
        );
    }

    #[test]
    fn alert_names_in_words() {
        assert_eq!(alert_words(AlertDescription::UnknownCA), "unknown ca");
        assert_eq!(
            alert_words(AlertDescription::CertificateRequired),
            "certificate required"
        );
    }
}

//! What a failure of TLS says: the words of the first item of `ADDITIONAL`
//! and of a socket's description, and the error's name and number
//! (`r[oosockets.tlssocket.failures]`).

use rustls::{AlertDescription, Error, ProtocolVersion};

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
    /// is the certificate the other end presented, where one was, and
    /// `version` the version spoken, where it was agreed.
    pub(crate) fn of(
        error: &Error,
        server: bool,
        presented: Option<&[u8]>,
        version: Option<ProtocolVersion>,
    ) -> Failed {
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
        if let Error::AlertReceived(alert) = error
            && *alert != AlertDescription::NoApplicationProtocol
        {
            return Failed::alert(*alert, version);
        }
        let words = match error {
            Error::NoApplicationProtocol
            | Error::AlertReceived(AlertDescription::NoApplicationProtocol) => {
                "no application protocol in common".to_owned()
            }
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

    /// The other end's `alert` ended the connection
    /// (`r[oosockets.tlssocket.failures.alerts]`): its name after
    /// `TLS_ALERT_`, its number plus 1000, and the kind of what it says of
    /// this end's certificate. `certificate_required` is TLS 1.3's alert:
    /// where TLS 1.2 was spoken it stands for the `handshake_failure` that
    /// version answers a missing certificate with.
    fn alert(alert: AlertDescription, version: Option<ProtocolVersion>) -> Failed {
        let words = alert_words(alert);
        let kind = match alert {
            AlertDescription::CertificateRequired if version == Some(ProtocolVersion::TLSv1_2) => {
                Kind::Other
            }
            AlertDescription::CertificateRevoked => Kind::Revoked,
            AlertDescription::BadCertificate
            | AlertDescription::UnsupportedCertificate
            | AlertDescription::CertificateExpired
            | AlertDescription::CertificateUnknown
            | AlertDescription::UnknownCA
            | AlertDescription::CertificateRequired => Kind::Certificate,
            _ => Kind::Other,
        };
        Failed {
            name: format!("TLS_ALERT_{}", words.to_ascii_uppercase().replace(' ', "_")),
            number: 1000 + i64::from(u8::from(alert)),
            words: format!("alert from the peer: {words}"),
            kind,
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
        "the client sent no certificate" => ("TLS_NO_PEER_CERTIFICATE", 199),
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
    if let AlertDescription::Unknown(number) = alert {
        return format!("number {number}");
    }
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
        let certificate =
            |problem| Failed::of(&Error::InvalidCertificate(problem), false, None, None);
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
            kind(Failed::of(
                &Error::NoCertificatesPresented,
                true,
                None,
                None
            )),
            Kind::Certificate
        );
        assert_eq!(kind(Failed::ended_in_handshake()), Kind::Closed);
        let alert = |alert| Failed::of(&Error::AlertReceived(alert), true, None, None);
        assert_eq!(
            kind(alert(AlertDescription::BadCertificate)),
            Kind::Certificate
        );
        assert_eq!(
            kind(alert(AlertDescription::CertificateRevoked)),
            Kind::Revoked
        );
        assert_eq!(kind(alert(AlertDescription::HandshakeFailure)), Kind::Other);
        assert_eq!(
            kind(alert(AlertDescription::CertificateRequired)),
            Kind::Certificate
        );
        let required = |version| {
            Failed::of(
                &Error::AlertReceived(AlertDescription::CertificateRequired),
                false,
                None,
                Some(version),
            )
        };
        assert_eq!(kind(required(ProtocolVersion::TLSv1_2)), Kind::Other);
        assert_eq!(kind(required(ProtocolVersion::TLSv1_3)), Kind::Certificate);
        assert_eq!(
            kind(Failed::of(&Error::NoApplicationProtocol, false, None, None)),
            Kind::Other
        );
    }

    /// An alert's name and number (`r[oosockets.tlssocket.failures.alerts]`).
    #[test]
    fn alert_names_and_numbers() {
        let error = Failed::of(
            &Error::AlertReceived(AlertDescription::UnknownCA),
            false,
            None,
            None,
        )
        .net_error();
        assert_eq!(
            (error.name.as_str(), error.number, error.what.as_str()),
            (
                "TLS_ALERT_UNKNOWN_CA",
                1048,
                "handshake failed: alert from the peer: unknown ca"
            )
        );
        let error = Failed::of(
            &Error::AlertReceived(AlertDescription::Unknown(200)),
            false,
            None,
            None,
        )
        .net_error();
        assert_eq!(
            (error.name.as_str(), error.number),
            ("TLS_ALERT_NUMBER_200", 1200)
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

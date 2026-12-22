//! The files `TLSOptions~trust` and `TLSOptions~certificate` read
//! (`r[oosockets.tlsoptions.trust]`, `r[oosockets.tlsoptions.certificate]`):
//! PEM text, a certificate's DER, or a PKCS#12 keystore; and those of
//! `TLSOptions~revocationList` (`r[oosockets.tlsoptions.revocationlist]`):
//! PEM text or a revocation list's DER.

use std::path::Path;

use rustls_pki_types::{
    CertificateDer, CertificateRevocationListDer, PrivateKeyDer, PrivatePkcs1KeyDer,
    PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};

use super::pkcs12::{self, Unreadable};
use super::x509;

/// Why a file cannot be used, in the words that follow `cannot use FILE: `
/// (`r[oosockets.tlsoptions.files.errors]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FileError {
    /// The file could not be read: the system's error.
    Read(std::io::ErrorKind, String),
    NotCertificates,
    NoCertificate,
    NoKey,
    /// The key is there and cannot be read, with why where that is known.
    KeyUnreadable(Option<&'static str>),
    KeyMismatch,
    WrongPassword,
    /// The keystore cannot be read, and why.
    KeystoreUnreadable(&'static str),
    NoRevocationList,
    /// A revocation list of the file cannot be used, and why.
    RevocationListUnusable(&'static str),
}

impl FileError {
    pub(crate) fn words(&self) -> String {
        match self {
            FileError::Read(std::io::ErrorKind::NotFound, _) => "no such file or directory".into(),
            FileError::Read(std::io::ErrorKind::PermissionDenied, _) => "permission denied".into(),
            FileError::Read(_, text) => format!("cannot read the file: {text}"),
            FileError::NotCertificates => "not a certificate file (PEM, DER or PKCS#12)".into(),
            FileError::NoCertificate => "no certificate in the file".into(),
            FileError::NoKey => "no private key in the file".into(),
            FileError::KeyUnreadable(None) => "cannot read the private key".into(),
            FileError::KeyUnreadable(Some(why)) => format!("cannot read the private key: {why}"),
            FileError::KeyMismatch => "the private key is not the certificate's".into(),
            FileError::WrongPassword => "wrong password for the PKCS#12 file".into(),
            FileError::KeystoreUnreadable(why) => format!("cannot read the PKCS#12 file: {why}"),
            FileError::NoRevocationList => "no revocation list in the file".into(),
            FileError::RevocationListUnusable(why) => (*why).to_owned(),
        }
    }
}

/// A certificate with its private key, as a file holds them.
#[derive(Debug)]
pub(crate) struct Identity {
    /// The certificate first, then the others of the file that issued it,
    /// each by the next.
    pub(crate) chain: Vec<CertificateDer<'static>>,
    pub(crate) key: PrivateKeyDer<'static>,
}

/// The bytes of the file at `path`.
fn contents(path: &Path) -> Result<Vec<u8>, FileError> {
    if path.as_os_str().is_empty() {
        return Err(FileError::Read(std::io::ErrorKind::NotFound, String::new()));
    }
    std::fs::read(path).map_err(|error| {
        let text = error.to_string();
        let text = match text.split_once(" (os error") {
            Some((text, _)) => text.to_lowercase(),
            None => text.to_lowercase(),
        };
        FileError::Read(error.kind(), text)
    })
}

/// The forms a file can have.
enum Form {
    Pem(Vec<x509::Block>),
    Der,
    Keystore,
}

fn form(data: &[u8]) -> Result<Form, FileError> {
    let blocks = x509::pem_blocks(data);
    if !blocks.is_empty() {
        Ok(Form::Pem(blocks))
    } else if x509::read(data).is_some() {
        Ok(Form::Der)
    } else if pkcs12::looks_like(data) {
        Ok(Form::Keystore)
    } else {
        Err(FileError::NotCertificates)
    }
}

/// The certificates of PEM blocks, in their order, up to the first block of
/// a certificate that cannot be read.
fn pem_certificates(blocks: &[x509::Block]) -> Vec<CertificateDer<'static>> {
    let mut certificates = Vec::new();
    for block in blocks.iter().filter(|block| block.label == b"CERTIFICATE") {
        match &block.bytes {
            Some(der) if x509::read(der).is_some() => {
                certificates.push(CertificateDer::from(der.clone()));
            }
            _ => break,
        }
    }
    certificates
}

/// Why a file whose key derivations would take too long is not read.
const TOO_COSTLY: &str = "its key derivations take too many iterations";

/// The words for a keystore that cannot be read.
fn keystore_error(error: Unreadable) -> FileError {
    match error {
        Unreadable::WrongPassword => FileError::WrongPassword,
        Unreadable::NotDecrypted => FileError::KeystoreUnreadable("wrong password or damaged file"),
        Unreadable::Unsupported => FileError::KeystoreUnreadable("unsupported encryption"),
        Unreadable::TooCostly => FileError::KeystoreUnreadable(TOO_COSTLY),
        Unreadable::Malformed => FileError::KeystoreUnreadable("damaged file"),
    }
}

/// Refuses a keystore's `certificates` when one cannot be read: it is
/// damaged, and is not dropped or kept as nothing
/// (`r[oosockets.tlsoptions.files]`). Shared by `trust` and `certificate`.
fn all_readable(certificates: &[(Vec<u8>, Option<Vec<u8>>)]) -> Result<(), FileError> {
    if certificates
        .iter()
        .any(|(der, _)| x509::read(der).is_none())
    {
        return Err(FileError::KeystoreUnreadable("damaged file"));
    }
    Ok(())
}

/// The certificates of the file at `path`, to be trusted: every
/// certificate of PEM text, the one of a DER file, or every certificate of
/// a keystore, in their order.
pub(crate) fn trusted(
    path: &Path,
    password: &[u8],
) -> Result<Vec<CertificateDer<'static>>, FileError> {
    trusted_of(&contents(path)?, password)
}

/// [`trusted`] of a file's bytes, `data`.
pub(super) fn trusted_of(
    data: &[u8],
    password: &[u8],
) -> Result<Vec<CertificateDer<'static>>, FileError> {
    let certificates = match form(data)? {
        Form::Pem(blocks) => pem_certificates(&blocks),
        Form::Der => vec![CertificateDer::from(data.to_vec())],
        Form::Keystore => {
            let certificates = pkcs12::read(data, password)
                .map_err(keystore_error)?
                .certificates;
            all_readable(&certificates)?;
            certificates
                .into_iter()
                .map(|(der, _)| CertificateDer::from(der))
                .collect()
        }
    };
    if certificates.is_empty() {
        return Err(FileError::NoCertificate);
    }
    Ok(certificates)
}

/// The certificate and private key of the file at `path`: of PEM text, the
/// first certificate with the others after it, and the first private key.
/// Of a keystore, its first key with the certificate that has the key's
/// identifier, else the first.
pub(crate) fn identity(path: &Path, password: &[u8]) -> Result<Identity, FileError> {
    identity_of(&contents(path)?, password)
}

/// [`identity`] of a file's bytes, `data`.
pub(super) fn identity_of(data: &[u8], password: &[u8]) -> Result<Identity, FileError> {
    match form(data)? {
        Form::Pem(blocks) => {
            let chain = pem_certificates(&blocks);
            if chain.is_empty() {
                return Err(FileError::NoCertificate);
            }
            let key = pem_key(&blocks, password)?;
            Ok(Identity { chain, key })
        }
        Form::Der => Err(FileError::NoKey),
        Form::Keystore => {
            let contents = pkcs12::read(data, password).map_err(keystore_error)?;
            keystore_identity(contents)
        }
    }
}

/// The first private key of PEM blocks.
fn pem_key(blocks: &[x509::Block], password: &[u8]) -> Result<PrivateKeyDer<'static>, FileError> {
    let block = blocks
        .iter()
        .find(|block| block.label.ends_with(b"PRIVATE KEY"))
        .ok_or(FileError::NoKey)?;
    if block.headers {
        return Err(FileError::KeyUnreadable(Some(
            "an encryption with headers, which is not read; convert the key to PKCS#8",
        )));
    }
    let der = block.bytes.clone().ok_or(FileError::KeyUnreadable(None))?;
    Ok(match block.label.as_slice() {
        b"PRIVATE KEY" => PrivatePkcs8KeyDer::from(der).into(),
        b"RSA PRIVATE KEY" => PrivatePkcs1KeyDer::from(der).into(),
        b"EC PRIVATE KEY" => PrivateSec1KeyDer::from(der).into(),
        b"ENCRYPTED PRIVATE KEY" => {
            let key = pkcs12::decrypt_key(&der, password, &mut pkcs12::Budget::new()).map_err(
                |error| {
                    FileError::KeyUnreadable(Some(match error {
                        Unreadable::WrongPassword | Unreadable::NotDecrypted => "wrong password",
                        Unreadable::Unsupported => "unsupported encryption",
                        Unreadable::TooCostly => TOO_COSTLY,
                        Unreadable::Malformed => "damaged key",
                    }))
                },
            )?;
            PrivatePkcs8KeyDer::from(key).into()
        }
        _ => return Err(FileError::KeyUnreadable(Some("unknown kind of key"))),
    })
}

/// The identity of a keystore's contents.
fn keystore_identity(contents: pkcs12::Contents) -> Result<Identity, FileError> {
    let mut certificates = contents.certificates;
    if certificates.is_empty() {
        return Err(FileError::NoCertificate);
    }
    all_readable(&certificates)?;
    let (key, key_id) = contents.keys.into_iter().next().ok_or(FileError::NoKey)?;
    let first = key_id
        .as_ref()
        .and_then(|id| {
            certificates
                .iter()
                .position(|(_, other)| other.as_ref() == Some(id))
        })
        .unwrap_or(0);
    let (leaf, _) = certificates.remove(first);
    let mut chain = vec![leaf];
    // Each issuer after the certificate it issued, while the file has it.
    while let Some(issuer) = chain
        .last()
        .and_then(|last| x509::read(last))
        .filter(|fields| fields.issuer != fields.subject)
        .and_then(|fields| {
            certificates.iter().position(|(der, _)| {
                x509::read(der).is_some_and(|other| other.subject == fields.issuer)
            })
        })
    {
        let (der, _) = certificates.remove(issuer);
        chain.push(der);
    }
    Ok(Identity {
        chain: chain.into_iter().map(CertificateDer::from).collect(),
        key: PrivatePkcs8KeyDer::from(key).into(),
    })
}

#[cfg(test)]
mod tests;

/// The revocation lists of the file at `path`: every `X509 CRL` block of PEM
/// text, in their order, or the one list of a DER file. Each must be a
/// complete list that the verifiers can check against
/// (`r[oosockets.tlsoptions.revocationlist]`).
pub(crate) fn revocation_lists(
    path: &Path,
) -> Result<Vec<CertificateRevocationListDer<'static>>, FileError> {
    revocation_lists_of(&contents(path)?)
}

/// [`revocation_lists`] of a file's bytes, `data`.
fn revocation_lists_of(
    data: &[u8],
) -> Result<Vec<CertificateRevocationListDer<'static>>, FileError> {
    let blocks = x509::pem_blocks(data);
    let lists: Vec<Vec<u8>> = if blocks.is_empty() {
        vec![data.to_vec()]
    } else {
        let mut lists = Vec::new();
        for block in blocks.iter().filter(|block| block.label == b"X509 CRL") {
            match &block.bytes {
                Some(der) => lists.push(der.clone()),
                None => return Err(FileError::RevocationListUnusable(LIST_UNREADABLE)),
            }
        }
        lists
    };
    if lists.is_empty() {
        return Err(FileError::NoRevocationList);
    }
    for list in &lists {
        if let Err(error) = webpki::OwnedCertRevocationList::from_der(list) {
            return Err(match error {
                webpki::Error::UnsupportedDeltaCrl => {
                    FileError::RevocationListUnusable("a delta revocation list is not taken")
                }

                webpki::Error::UnsupportedIndirectCrl => {
                    FileError::RevocationListUnusable("an indirect revocation list is not taken")
                }
                // A DER file that is no list at all is not a revocation list
                // file.
                _ if blocks.is_empty() => FileError::NoRevocationList,
                _ => FileError::RevocationListUnusable(LIST_UNREADABLE),
            });
        }
    }
    Ok(lists
        .into_iter()
        .map(CertificateRevocationListDer::from)
        .collect())
}

/// Why a revocation list that is there cannot be used, where it cannot be
/// read at all.
const LIST_UNREADABLE: &str = "cannot read the revocation list";

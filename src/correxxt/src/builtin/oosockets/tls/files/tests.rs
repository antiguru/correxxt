//! The readers of certificate files on malformed input: every prefix of each
//! fixture of `tests/oosockets_tls/`, and each with one byte inverted, read
//! as a file and, for PEM text, each block's DER read on its own. A reader
//! answers or refuses, and never panics.

use std::panic::{AssertUnwindSafe, catch_unwind};

use rustls_pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
};

use super::super::{config, pkcs12, x509};
use super::*;

const FIXTURES: &str = "tests/oosockets_tls";

/// The fixture's password: the empty one for `empty.p12`, else `test`.
fn password(name: &str) -> &'static [u8] {
    if name == "empty.p12" { b"" } else { b"test" }
}

/// Every prefix of `input`, then `input` with each byte inverted.
fn variants(input: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let prefixes = (0..input.len()).map(|length| input[..length].to_vec());
    let inverted = (0..input.len()).map(|at| {
        let mut changed = input.to_vec();
        changed[at] ^= 0xFF;
        changed
    });
    prefixes.chain(inverted)
}

/// Reads `data` as `trust` and `certificate` read a file, and checks the key
/// of an identity against its certificate.
fn read_file(data: &[u8], password: &[u8]) {
    let _ = trusted_of(data, password);
    if let Ok(identity) = identity_of(data, password) {
        let _ = config::check_identity(&identity.chain, &identity.key);
    }
}

/// Reads the DER of a PEM block as its label says.
fn read_block(label: &[u8], der: &[u8], password: &[u8], chain: &[CertificateDer<'static>]) {
    let key: PrivateKeyDer<'static> = match label {
        b"CERTIFICATE" => {
            let _ = x509::read(der);
            let _ = trusted_of(der, password);
            return;
        }
        b"ENCRYPTED PRIVATE KEY" => {
            let _ = pkcs12::decrypt_key(der, password, &mut pkcs12::Budget::new());
            return;
        }
        b"PRIVATE KEY" => PrivatePkcs8KeyDer::from(der.to_vec()).into(),
        b"RSA PRIVATE KEY" => PrivatePkcs1KeyDer::from(der.to_vec()).into(),
        b"EC PRIVATE KEY" => PrivateSec1KeyDer::from(der.to_vec()).into(),
        _ => return,
    };
    if !chain.is_empty() {
        let _ = config::check_identity(chain, &key);
    }
}

/// **No reader panics on malformed input** (spec: oosockets.tlsoptions.files).
#[test]
fn malformed_input_never_panics() {
    let mut fixtures: Vec<_> = std::fs::read_dir(FIXTURES)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension != "sh"))
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty(), "{FIXTURES} holds no fixture");
    let mut panics = Vec::new();
    let mut reads = 0usize;
    for path in &fixtures {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let data = std::fs::read(path).unwrap();
        let password = password(&name);
        for (index, variant) in variants(&data).enumerate() {
            reads += 1;
            if catch_unwind(AssertUnwindSafe(|| read_file(&variant, password))).is_err() {
                panics.push(format!("{name}, file variant {index}"));
            }
        }
        let chain = pem_certificates(&x509::pem_blocks(&data));
        for block in x509::pem_blocks(&data) {
            let Some(der) = &block.bytes else { continue };
            for (index, variant) in variants(der).enumerate() {
                reads += 1;
                let read = || read_block(&block.label, &variant, password, &chain);
                if catch_unwind(AssertUnwindSafe(read)).is_err() {
                    panics.push(format!(
                        "{name}, {} block variant {index}",
                        String::from_utf8_lossy(&block.label)
                    ));
                }
            }
        }
    }
    assert!(reads > 0);
    assert!(panics.is_empty(), "panicked on: {panics:#?}");
}

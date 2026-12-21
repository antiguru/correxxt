//! Entry points for the fuzz targets in `fuzz/`: each reader of the TLS
//! layer on arbitrary bytes. A reader answers an error or `None` for input
//! it does not take, so these functions return nothing and a panic is the
//! finding.

use super::der::{self, Reader};
use super::{files, pkcs12, x509};

/// The most nested values [`der`] descends into, so that a target's own
/// recursion stays shallow however deep the input nests.
const MOST_DEPTH: usize = 32;

/// Reads every value of `bytes` with the DER reader, descending into each
/// constructed value, and decodes the content of every primitive one the way
/// the structures that use them do.
pub fn exercise_der(bytes: &[u8]) {
    walk(Reader::new(bytes), 0);
    // The reader's own entry points, on the bytes as one value.
    let _ = Reader::new(bytes).small_integer();
    let _ = Reader::new(bytes).sequence().and_then(|inner| inner.end());
    let _ = der::unsigned(bytes);
    let _ = der::oid_text(bytes);
}

fn walk(mut reader: Reader<'_>, depth: usize) {
    while let Ok(value) = reader.read_any() {
        assert!(value.whole.len() >= value.content.len());
        assert!(value.whole.ends_with(value.content));
        if value.tag & 0x20 != 0 {
            if depth < MOST_DEPTH {
                walk(value.inner(), depth + 1);
            }
        } else {
            let _ = der::unsigned(value.content);
            let _ = der::oid_text(value.content);
        }
    }
}

/// Reads `bytes` as a certificate's DER and as the name and certificate
/// forms around it.
pub fn exercise_x509(bytes: &[u8]) {
    if let Some(fields) = x509::read(bytes) {
        let _ = fields.may_issue();
        for name in &fields.names {
            let _ = name.text();
        }
        let _ = x509::name_text(&fields.issuer);
        let _ = x509::name_text(&fields.subject);
        let _ = x509::hex(&fields.serial);
    }
    let _ = x509::name_text(bytes);
    let _ = x509::certificate_der(bytes);
    let _ = x509::sha256(bytes);
}

/// Reads `bytes` as PEM text and as base64, and as the file `TLSOptions`
/// reads, as trust and as identity. Every PEM block that decodes encodes
/// back, through [`x509::pem`], to a block that decodes to the same bytes.
pub fn exercise_pem(bytes: &[u8]) {
    for block in x509::pem_blocks(bytes) {
        if let Some(der) = &block.bytes {
            // What a block decodes to encodes back to the same bytes.
            let again = x509::pem_blocks(&x509::pem(der));
            assert_eq!(again.len(), 1);
            assert_eq!(again[0].bytes.as_deref(), Some(der.as_slice()));
        }
    }
    let _ = x509::base64_decode(bytes);
    let _ = files::trusted_of(bytes, b"");
    let _ = files::identity_of(bytes, b"");
}

/// Reads `bytes` as a PKCS#12 file, as an encrypted key, or as the file
/// `TLSOptions` reads, as trust or as identity. The first byte selects which
/// of the four, modulo four; the bytes up to the next NUL are the password
/// the reader tries, the rest is the file.
///
/// An input pays for one read only: every read is bounded by 10,000,000
/// iterations of a hash (`r[oosockets.tlsoptions.deviation.249]`), so running
/// several on one input would let a run of the fuzz target's timeout trip
/// without a reader fault.
pub fn exercise_pkcs12(bytes: &[u8]) {
    let (selector, bytes) = bytes
        .split_first()
        .map_or((0, bytes), |(s, rest)| (*s, rest));
    let split = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let (password, file) = bytes.split_at(split);
    let file = file.get(1..).unwrap_or_default();
    let _ = pkcs12::looks_like(file);
    match selector % 4 {
        0 => {
            let _ = pkcs12::read(file, password);
        }
        1 => {
            let _ = pkcs12::decrypt_key(file, password, &mut pkcs12::Budget::new());
        }
        2 => {
            let _ = files::trusted_of(file, password);
        }
        _ => {
            let _ = files::identity_of(file, password);
        }
    }
}

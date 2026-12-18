//! PKCS#12 files (RFC 7292) and encrypted PKCS#8 keys (RFC 5958): what a
//! keystore holds, its certificates and private keys, decrypted with its
//! password.
//!
//! The integrity of a file is its MAC, a keyed hash whose key is derived from
//! the password (RFC 7292, appendix B), so a wrong password is told apart
//! from a damaged file. Its contents and keys are encrypted with PBES2
//! (RFC 8018): a key from PBKDF2 with HMAC-SHA-1 or SHA-2, and AES in CBC
//! mode. The older schemes of PKCS#12 itself (triple DES, RC2) are not
//! read.

use std::num::NonZeroU32;

use aws_lc_rs::iv::FixedLength;
use aws_lc_rs::{cipher, digest, hmac, pbkdf2};

use super::der::{Malformed, Reader, tag};

/// Why a file or key could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unreadable {
    /// The MAC does not match: the password is not the file's.
    WrongPassword,
    /// The decryption failed, where there is no MAC to tell why.
    NotDecrypted,
    /// An algorithm this reader does not have.
    Unsupported,
    /// The bytes are not the structure expected.
    Malformed,
}

impl From<Malformed> for Unreadable {
    fn from(_: Malformed) -> Unreadable {
        Unreadable::Malformed
    }
}

/// What a PKCS#12 file holds, in its order.
#[derive(Debug, Default)]
pub(crate) struct Contents {
    /// Each certificate's DER, and its `localKeyId` attribute where it has one.
    pub(crate) certificates: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    /// Each private key, PKCS#8 DER, and its `localKeyId` attribute.
    pub(crate) keys: Vec<(Vec<u8>, Option<Vec<u8>>)>,
}

/// Object identifiers, as the content of their DER.
mod oid {
    pub(crate) const DATA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x01];
    pub(crate) const ENCRYPTED_DATA: &[u8] =
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x06];
    pub(crate) const KEY_BAG: &[u8] = &[
        0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x0A, 0x01, 0x01,
    ];
    pub(crate) const SHROUDED_KEY_BAG: &[u8] = &[
        0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x0A, 0x01, 0x02,
    ];
    pub(crate) const CERT_BAG: &[u8] = &[
        0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x0A, 0x01, 0x03,
    ];
    pub(crate) const X509_CERTIFICATE: &[u8] =
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x16, 0x01];
    pub(crate) const LOCAL_KEY_ID: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x15];
    pub(crate) const PBES2: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0D];
    pub(crate) const PBKDF2: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0C];
    pub(crate) const HMAC_SHA1: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x07];
    pub(crate) const HMAC_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x09];
    pub(crate) const HMAC_SHA384: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x0A];
    pub(crate) const HMAC_SHA512: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x0B];
    pub(crate) const AES128_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x02];
    pub(crate) const AES192_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x16];
    pub(crate) const AES256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2A];
    pub(crate) const SHA1: &[u8] = &[0x2B, 0x0E, 0x03, 0x02, 0x1A];
    pub(crate) const SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
    pub(crate) const SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02];
    pub(crate) const SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03];
}

/// The most iterations of a key derivation taken: more is a file made to
/// stall its reader.
const MOST_ITERATIONS: u32 = 10_000_000;

/// Whether `data` has the shape of a PKCS#12 file: a SEQUENCE that begins
/// with the version 3.
pub(crate) fn looks_like(data: &[u8]) -> bool {
    let mut outer = Reader::new(data);
    let Ok(mut pfx) = outer.sequence() else {
        return false;
    };
    outer.is_empty() && pfx.small_integer() == Ok(3)
}

/// What the PKCS#12 file `data` holds, with `password`.
pub(crate) fn read(data: &[u8], password: &[u8]) -> Result<Contents, Unreadable> {
    let mut outer = Reader::new(data);
    let mut pfx = outer.sequence()?;
    outer.end()?;
    if pfx.small_integer()? != 3 {
        return Err(Unreadable::Malformed);
    }
    let auth_safe = content_info_data(&mut pfx.sequence()?)?;
    let mac = if pfx.is_empty() {
        None
    } else {
        Some(pfx.sequence()?)
    };
    pfx.end()?;
    let checked = match mac {
        Some(mut mac) => {
            check_mac(&mut mac, auth_safe, password)?;
            true
        }
        None => false,
    };
    let mut contents = Contents::default();
    let mut safes = Reader::new(auth_safe).sequence()?;
    while !safes.is_empty() {
        let mut info = safes.sequence()?;
        let kind = info.content(tag::OID)?;
        let mut wrapped = info.read(tag::explicit(0))?.inner();
        info.end()?;
        let bags = if kind == oid::DATA {
            let bags = wrapped.content(tag::OCTET_STRING)?.to_vec();
            wrapped.end()?;
            bags
        } else if kind == oid::ENCRYPTED_DATA {
            let mut encrypted = wrapped.sequence()?;
            wrapped.end()?;
            encrypted.small_integer()?;
            let mut content = encrypted.sequence()?;
            content.content(tag::OID)?;
            let algorithm = content.read(tag::SEQUENCE)?;
            let cipher_text = implicit_octets(&mut content)?;
            decrypt(algorithm.whole, &cipher_text, password)
                .map_err(|failed| unchecked(failed, checked))?
        } else {
            return Err(Unreadable::Unsupported);
        };
        read_bags(&bags, password, checked, &mut contents)?;
    }
    Ok(contents)
}

/// A decryption that failed after the MAC matched is a damaged file; one
/// without a MAC may be a wrong password.
fn unchecked(failed: Unreadable, checked: bool) -> Unreadable {
    match failed {
        Unreadable::NotDecrypted if checked => Unreadable::Malformed,
        other => other,
    }
}

/// The content of a ContentInfo of type data: its OCTET STRING's bytes.
fn content_info_data<'a>(info: &mut Reader<'a>) -> Result<&'a [u8], Unreadable> {
    if info.content(tag::OID)? != oid::DATA {
        return Err(Unreadable::Unsupported);
    }
    let mut wrapped = info.read(tag::explicit(0))?.inner();
    info.end()?;
    let content = wrapped.content(tag::OCTET_STRING)?;
    wrapped.end()?;
    Ok(content)
}

/// The `[0] IMPLICIT OCTET STRING` of an EncryptedContentInfo: one
/// primitive value, or the OCTET STRINGs of a constructed one joined.
fn implicit_octets(reader: &mut Reader<'_>) -> Result<Vec<u8>, Malformed> {
    if let Some(primitive) = reader.optional(tag::implicit(0))? {
        return Ok(primitive.content.to_vec());
    }
    let mut parts = reader.read(tag::explicit(0))?.inner();
    let mut joined = Vec::new();
    while !parts.is_empty() {
        joined.extend_from_slice(parts.content(tag::OCTET_STRING)?);
    }
    Ok(joined)
}

/// Reads the SafeBags of a SafeContents into `contents`.
fn read_bags(
    bags: &[u8],
    password: &[u8],
    checked: bool,
    contents: &mut Contents,
) -> Result<(), Unreadable> {
    let mut list = Reader::new(bags).sequence()?;
    while !list.is_empty() {
        let mut bag = list.sequence()?;
        let kind = bag.content(tag::OID)?;
        let mut value = bag.read(tag::explicit(0))?.inner();
        let key_id = match bag.optional(tag::SET)? {
            Some(attributes) => local_key_id(attributes.content)?,
            None => None,
        };
        bag.end()?;
        if kind == oid::CERT_BAG {
            let mut cert_bag = value.sequence()?;
            if cert_bag.content(tag::OID)? == oid::X509_CERTIFICATE {
                let mut inner = cert_bag.read(tag::explicit(0))?.inner();
                contents
                    .certificates
                    .push((inner.content(tag::OCTET_STRING)?.to_vec(), key_id));
            }
        } else if kind == oid::KEY_BAG {
            contents
                .keys
                .push((value.read(tag::SEQUENCE)?.whole.to_vec(), key_id));
        } else if kind == oid::SHROUDED_KEY_BAG {
            let key = decrypt_key(value.read(tag::SEQUENCE)?.whole, password)
                .map_err(|failed| unchecked(failed, checked))?;
            contents.keys.push((key, key_id));
        }
    }
    Ok(())
}

/// The `localKeyId` among a bag's attributes.
fn local_key_id(attributes: &[u8]) -> Result<Option<Vec<u8>>, Malformed> {
    let mut list = Reader::new(attributes);
    while !list.is_empty() {
        let mut attribute = list.sequence()?;
        if attribute.content(tag::OID)? == oid::LOCAL_KEY_ID {
            let mut values = attribute.read(tag::SET)?.inner();
            return Ok(Some(values.content(tag::OCTET_STRING)?.to_vec()));
        }
    }
    Ok(None)
}

/// The PKCS#8 DER of the EncryptedPrivateKeyInfo `der`, decrypted with
/// `password`.
pub(crate) fn decrypt_key(der: &[u8], password: &[u8]) -> Result<Vec<u8>, Unreadable> {
    let mut outer = Reader::new(der);
    let mut info = outer.sequence()?;
    outer.end()?;
    let algorithm = info.read(tag::SEQUENCE)?;
    let cipher_text = info.content(tag::OCTET_STRING)?;
    info.end()?;
    let key = decrypt(algorithm.whole, cipher_text, password)?;
    // A wrong password that happens to leave valid padding gives no key.
    let mut check = Reader::new(&key);
    check
        .sequence()
        .and_then(|_| check.end())
        .map_err(|_| Unreadable::NotDecrypted)?;
    Ok(key)
}

/// Decrypts `cipher_text` by the AlgorithmIdentifier `algorithm`, which must
/// be PBES2 with PBKDF2 and AES-CBC.
fn decrypt(algorithm: &[u8], cipher_text: &[u8], password: &[u8]) -> Result<Vec<u8>, Unreadable> {
    let mut outer = Reader::new(algorithm);
    let mut identifier = outer.sequence()?;
    outer.end()?;
    if identifier.content(tag::OID)? != oid::PBES2 {
        return Err(Unreadable::Unsupported);
    }
    let mut parameters = identifier.sequence()?;
    identifier.end()?;

    let mut derivation = parameters.sequence()?;
    if derivation.content(tag::OID)? != oid::PBKDF2 {
        return Err(Unreadable::Unsupported);
    }
    let mut pbkdf2_parameters = derivation.sequence()?;
    derivation.end()?;
    let salt = pbkdf2_parameters.content(tag::OCTET_STRING)?;
    let iterations = pbkdf2_parameters.small_integer()?;
    let key_length = match pbkdf2_parameters.peek_tag() {
        Some(tag::INTEGER) => Some(pbkdf2_parameters.small_integer()?),
        _ => None,
    };
    let prf = match pbkdf2_parameters.optional(tag::SEQUENCE)? {
        Some(prf) => {
            let mut prf = prf.inner();
            let id = prf.content(tag::OID)?;
            prf.optional(tag::NULL)?;
            prf.end()?;
            match id {
                oid::HMAC_SHA1 => pbkdf2::PBKDF2_HMAC_SHA1,
                oid::HMAC_SHA256 => pbkdf2::PBKDF2_HMAC_SHA256,
                oid::HMAC_SHA384 => pbkdf2::PBKDF2_HMAC_SHA384,
                oid::HMAC_SHA512 => pbkdf2::PBKDF2_HMAC_SHA512,
                _ => return Err(Unreadable::Unsupported),
            }
        }
        None => pbkdf2::PBKDF2_HMAC_SHA1,
    };
    pbkdf2_parameters.end()?;

    let mut scheme = parameters.sequence()?;
    parameters.end()?;
    let (aes, length) = match scheme.content(tag::OID)? {
        oid::AES128_CBC => (&cipher::AES_128, 16),
        oid::AES192_CBC => (&cipher::AES_192, 24),
        oid::AES256_CBC => (&cipher::AES_256, 32),
        _ => return Err(Unreadable::Unsupported),
    };
    let iv: [u8; 16] = scheme
        .content(tag::OCTET_STRING)?
        .try_into()
        .map_err(|_| Unreadable::Malformed)?;
    scheme.end()?;
    if key_length.is_some_and(|given| usize::try_from(given) != Ok(length)) {
        return Err(Unreadable::Malformed);
    }

    let iterations = NonZeroU32::new(iterations)
        .filter(|count| count.get() <= MOST_ITERATIONS)
        .ok_or(Unreadable::Unsupported)?;
    let mut key = vec![0u8; length];
    pbkdf2::derive(prf, iterations, salt, password, &mut key);
    let key = cipher::UnboundCipherKey::new(aes, &key).map_err(|_| Unreadable::Unsupported)?;
    let key =
        cipher::PaddedBlockDecryptingKey::cbc_pkcs7(key).map_err(|_| Unreadable::Unsupported)?;
    let mut in_out = cipher_text.to_vec();
    let plain = key
        .decrypt(
            &mut in_out,
            cipher::DecryptionContext::Iv128(FixedLength::from(iv)),
        )
        .map_err(|_| Unreadable::NotDecrypted)?;
    Ok(plain.to_vec())
}

/// Checks the MacData `mac` over `content`: tried with `password` as a
/// BMPString with its terminating zero, and, where that is empty, also
/// with no bytes at all, as files made without a password have it.
fn check_mac(mac: &mut Reader<'_>, content: &[u8], password: &[u8]) -> Result<(), Unreadable> {
    let mut digest_info = mac.sequence()?;
    let mut algorithm = digest_info.sequence()?;
    let id = algorithm.content(tag::OID)?;
    algorithm.optional(tag::NULL)?;
    algorithm.end()?;
    let expected = digest_info.content(tag::OCTET_STRING)?;
    digest_info.end()?;
    let salt = mac.content(tag::OCTET_STRING)?;
    let iterations = if mac.is_empty() {
        1
    } else {
        mac.small_integer()?
    };
    mac.end()?;
    if iterations == 0 || iterations > MOST_ITERATIONS {
        return Err(Unreadable::Unsupported);
    }
    let (hash, keyed, block) = match id {
        oid::SHA1 => (
            &digest::SHA1_FOR_LEGACY_USE_ONLY,
            hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            64,
        ),
        oid::SHA256 => (&digest::SHA256, hmac::HMAC_SHA256, 64),
        oid::SHA384 => (&digest::SHA384, hmac::HMAC_SHA384, 128),
        oid::SHA512 => (&digest::SHA512, hmac::HMAC_SHA512, 128),
        _ => return Err(Unreadable::Unsupported),
    };
    let mut tries = vec![bmp_password(password)];
    if password.is_empty() {
        tries.push(Vec::new());
    }
    for secret in tries {
        let key = pkcs12_kdf(hash, block, &secret, salt, 3, iterations, hash.output_len());
        let key = hmac::Key::new(keyed, &key);
        if hmac::verify(&key, content, expected).is_ok() {
            return Ok(());
        }
    }
    Err(Unreadable::WrongPassword)
}

/// A password as PKCS#12 derives keys from it: a BMPString, two bytes a
/// character, with a terminating zero character. Text that is UTF-8 is
/// taken as UTF-8, any other byte by byte.
fn bmp_password(password: &[u8]) -> Vec<u8> {
    let mut units: Vec<u16> = match std::str::from_utf8(password) {
        Ok(text) => text.encode_utf16().collect(),
        Err(_) => password.iter().map(|byte| u16::from(*byte)).collect(),
    };
    units.push(0);
    units.iter().flat_map(|unit| unit.to_be_bytes()).collect()
}

/// The key derivation of RFC 7292, appendix B.2: `length` bytes for the
/// purpose `id` (3 for a MAC key) from `password` and `salt`, by the hash
/// `hash` whose blocks are `block` bytes.
fn pkcs12_kdf(
    hash: &'static digest::Algorithm,
    block: usize,
    password: &[u8],
    salt: &[u8],
    id: u8,
    iterations: u32,
    length: usize,
) -> Vec<u8> {
    let repeat = |source: &[u8]| -> Vec<u8> {
        if source.is_empty() {
            return Vec::new();
        }
        let size = source.len().div_ceil(block) * block;
        source.iter().copied().cycle().take(size).collect()
    };
    let diversifier = vec![id; block];
    let mut input = repeat(salt);
    input.extend(repeat(password));
    let mut output = Vec::with_capacity(length);
    while output.len() < length {
        let mut context = digest::Context::new(hash);
        context.update(&diversifier);
        context.update(&input);
        let mut a = context.finish().as_ref().to_vec();
        for _ in 1..iterations {
            a = digest::digest(hash, &a).as_ref().to_vec();
        }
        output.extend_from_slice(&a);
        if output.len() >= length {
            break;
        }
        let b: Vec<u8> = a.iter().copied().cycle().take(block).collect();
        for chunk in input.chunks_mut(block) {
            // chunk = (chunk + b + 1) mod 2^(8 * block)
            let mut carry = 1u16;
            for (byte, add) in chunk.iter_mut().zip(&b).rev() {
                let sum = u16::from(*byte) + u16::from(*add) + carry;
                *byte = sum.to_be_bytes()[1];
                carry = sum >> 8;
            }
        }
    }
    output.truncate(length);
    output
}

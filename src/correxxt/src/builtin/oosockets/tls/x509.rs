//! What a certificate holds, read from its bytes by the package itself
//! (`r[oosockets.certificate.fields]`), and the PEM form certificates are
//! written in.
//!
//! The reading takes the structure RFC 5280 gives a certificate and the
//! fields a `Certificate` object shows; it checks no signature and no
//! extension but the subject's alternative names.

use std::net::{Ipv4Addr, Ipv6Addr};

use sha2::{Digest as _, Sha256};

use super::der::{self, Malformed, Reader, Tlv, tag};

/// A moment of a certificate's validity, in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Moment {
    pub(crate) year: u16,
    pub(crate) month: u8,
    pub(crate) day: u8,
    pub(crate) hour: u8,
    pub(crate) minute: u8,
    pub(crate) second: u8,
}

impl Moment {
    /// The ISO form `DateTime~fromIsoDate` takes.
    pub(crate) fn iso(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000000",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// The seconds since 1970-01-01T00:00:00 UTC, negative before it.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the verification of certificates uses it")
    )]
    pub(crate) fn unix_seconds(&self) -> i64 {
        let (year, month) = (i64::from(self.year), i64::from(self.month));
        // Days from the civil date, counting years from March.
        let shifted = if month <= 2 { year - 1 } else { year };
        let era = shifted.div_euclid(400);
        let of_era = shifted - era * 400;
        let month_from_march = (month + 9) % 12;
        let of_year = (153 * month_from_march + 2) / 5 + i64::from(self.day) - 1;
        let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
        let days = era * 146_097 + of_era_days - 719_468;
        days * 86_400
            + i64::from(self.hour) * 3_600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }
}

/// One of the subject's alternative names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AltName {
    Dns(Vec<u8>),
    Ip(std::net::IpAddr),
    Mail(Vec<u8>),
    Uri(Vec<u8>),
}

impl AltName {
    /// The name as `names` shows it (`r[oosockets.certificate.names]`).
    pub(crate) fn text(&self) -> Vec<u8> {
        match self {
            AltName::Dns(text) | AltName::Mail(text) | AltName::Uri(text) => text.clone(),
            AltName::Ip(address) => address.to_string().into_bytes(),
        }
    }
}

/// What a certificate holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fields {
    /// The serial number's bytes, without the zeros before the first that
    /// is not zero.
    pub(crate) serial: Vec<u8>,
    /// The issuer and the subject, each its whole DER encoding.
    pub(crate) issuer: Vec<u8>,
    pub(crate) subject: Vec<u8>,
    pub(crate) not_before: Moment,
    pub(crate) not_after: Moment,
    pub(crate) names: Vec<AltName>,
    /// The purposes of the extended key usage extension, each an object
    /// identifier's content; `None` where the certificate has none.
    pub(crate) purposes: Option<Vec<Vec<u8>>>,
}

/// The object identifiers of the extensions read.
const SUBJECT_ALT_NAME: &[u8] = &[0x55, 0x1D, 0x11];
const EXTENDED_KEY_USAGE: &[u8] = &[0x55, 0x1D, 0x25];

/// What the certificate whose DER is `der` holds; `None` where `der` is not
/// one certificate and nothing after it.
pub(crate) fn read(der: &[u8]) -> Option<Fields> {
    read_fields(der).ok()
}

fn read_fields(der: &[u8]) -> Result<Fields, Malformed> {
    let mut outer = Reader::new(der);
    let mut certificate = outer.sequence()?;
    outer.end()?;
    let mut tbs = certificate.sequence()?;
    certificate.sequence()?;
    certificate.read(tag::BIT_STRING)?;
    certificate.end()?;

    if let Some(version) = tbs.optional(tag::explicit(0))? {
        let mut version = version.inner();
        version.read(tag::INTEGER)?;
        version.end()?;
    }
    let serial = serial_bytes(tbs.content(tag::INTEGER)?);
    tbs.sequence()?;
    let issuer = tbs.read(tag::SEQUENCE)?;
    name_text(issuer.whole).ok_or(Malformed)?;
    let mut validity = tbs.sequence()?;
    let not_before = time(validity.read_any()?)?;
    let not_after = time(validity.read_any()?)?;
    validity.end()?;
    let subject = tbs.read(tag::SEQUENCE)?;
    name_text(subject.whole).ok_or(Malformed)?;
    tbs.sequence()?;
    tbs.optional(tag::implicit(1))?;
    tbs.optional(tag::implicit(2))?;
    let mut names = Vec::new();
    let mut purposes = None;
    if let Some(extensions) = tbs.optional(tag::explicit(3))? {
        let mut wrapper = extensions.inner();
        let mut list = wrapper.sequence()?;
        wrapper.end()?;
        while !list.is_empty() {
            let mut extension = list.sequence()?;
            let id = extension.content(tag::OID)?;
            extension.optional(tag::BOOLEAN)?;
            let value = extension.content(tag::OCTET_STRING)?;
            extension.end()?;
            if id == SUBJECT_ALT_NAME {
                names = alt_names(value)?;
            } else if id == EXTENDED_KEY_USAGE {
                // A malformed list of purposes allows none.
                purposes = Some(key_purposes(value).unwrap_or_default());
            }
        }
    }
    tbs.end()?;
    Ok(Fields {
        serial,
        issuer: issuer.whole.to_vec(),
        subject: subject.whole.to_vec(),
        not_before,
        not_after,
        names,
        purposes,
    })
}

/// An INTEGER's content without the zero bytes before its first other one;
/// one zero byte for zero itself.
fn serial_bytes(content: &[u8]) -> Vec<u8> {
    let start = content
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(content.len().saturating_sub(1));
    content[start..].to_vec()
}

/// A UTCTime (`YYMMDDHHMMSSZ`, years 50 to 99 in the 1900s) or a
/// GeneralizedTime (`YYYYMMDDHHMMSSZ`) that names a moment that exists.
fn time(value: Tlv<'_>) -> Result<Moment, Malformed> {
    let (year, rest) = match value.tag {
        tag::UTC_TIME if value.content.len() == 13 => {
            let short = digits(&value.content[..2])?;
            (
                if short >= 50 { 1900 } else { 2000 } + short,
                &value.content[2..],
            )
        }
        tag::GENERALIZED_TIME if value.content.len() == 15 => {
            (digits(&value.content[..4])?, &value.content[4..])
        }
        _ => return Err(Malformed),
    };
    if rest[10] != b'Z' {
        return Err(Malformed);
    }
    let part =
        |at: usize| digits(&rest[at..at + 2]).and_then(|n| u8::try_from(n).map_err(|_| Malformed));
    let moment = Moment {
        year,
        month: part(0)?,
        day: part(2)?,
        hour: part(4)?,
        minute: part(6)?,
        second: part(8)?,
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = match moment.month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(Malformed),
    };
    if year == 0
        || moment.day == 0
        || moment.day > month_days
        || moment.hour > 23
        || moment.minute > 59
        || moment.second > 59
    {
        return Err(Malformed);
    }
    Ok(moment)
}

/// The number a run of decimal digits is.
fn digits(text: &[u8]) -> Result<u16, Malformed> {
    text.iter().try_fold(0u16, |value, byte| {
        if byte.is_ascii_digit() {
            Ok(value * 10 + u16::from(byte - b'0'))
        } else {
            Err(Malformed)
        }
    })
}

/// The DNS names, IP addresses, mail addresses and URIs of a subject
/// alternative name extension's value, in their order; other kinds of
/// names, and addresses of neither four nor sixteen bytes, are left out.
fn alt_names(value: &[u8]) -> Result<Vec<AltName>, Malformed> {
    let mut outer = Reader::new(value);
    let mut list = outer.sequence()?;
    outer.end()?;
    let mut names = Vec::new();
    while !list.is_empty() {
        let name = list.read_any()?;
        match name.tag {
            0x81 => names.push(AltName::Mail(name.content.to_vec())),
            0x82 => names.push(AltName::Dns(name.content.to_vec())),
            0x86 => names.push(AltName::Uri(name.content.to_vec())),
            0x87 => {
                if let Ok(octets) = <[u8; 4]>::try_from(name.content) {
                    names.push(AltName::Ip(Ipv4Addr::from(octets).into()));
                } else if let Ok(octets) = <[u8; 16]>::try_from(name.content) {
                    names.push(AltName::Ip(Ipv6Addr::from(octets).into()));
                }
            }
            _ => {}
        }
    }
    Ok(names)
}

/// The purposes of an extended key usage extension's value.
fn key_purposes(value: &[u8]) -> Result<Vec<Vec<u8>>, Malformed> {
    let mut outer = Reader::new(value);
    let mut list = outer.sequence()?;
    outer.end()?;
    let mut purposes = Vec::new();
    while !list.is_empty() {
        purposes.push(list.content(tag::OID)?.to_vec());
    }
    Ok(purposes)
}

// --- Distinguished names -----------------------------------------------------

/// The short names of the attribute types (`r[oosockets.certificate.subject]`),
/// by the content of their object identifier.
const NAMED_TYPES: &[(&[u8], &str)] = &[
    (&[0x55, 0x04, 0x03], "CN"),
    (&[0x55, 0x04, 0x0A], "O"),
    (&[0x55, 0x04, 0x0B], "OU"),
    (&[0x55, 0x04, 0x07], "L"),
    (&[0x55, 0x04, 0x08], "ST"),
    (&[0x55, 0x04, 0x06], "C"),
    (
        &[0x09, 0x92, 0x26, 0x89, 0x93, 0xF2, 0x2C, 0x64, 0x01, 0x19],
        "DC",
    ),
    (
        &[0x09, 0x92, 0x26, 0x89, 0x93, 0xF2, 0x2C, 0x64, 0x01, 0x01],
        "UID",
    ),
    (&[0x55, 0x04, 0x09], "STREET"),
    (
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x01],
        "emailAddress",
    ),
    (&[0x55, 0x04, 0x05], "serialNumber"),
    (&[0x55, 0x04, 0x04], "SN"),
    (&[0x55, 0x04, 0x2A], "GN"),
    (&[0x55, 0x04, 0x0C], "title"),
    (&[0x55, 0x04, 0x2B], "initials"),
    (&[0x55, 0x04, 0x41], "pseudonym"),
    (&[0x55, 0x04, 0x11], "postalCode"),
    (&[0x55, 0x04, 0x0F], "businessCategory"),
    (&[0x55, 0x04, 0x61], "organizationIdentifier"),
    (
        &[
            0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x3C, 0x02, 0x01, 0x03,
        ],
        "jurisdictionC",
    ),
    (
        &[
            0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x3C, 0x02, 0x01, 0x02,
        ],
        "jurisdictionST",
    ),
    (
        &[
            0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x3C, 0x02, 0x01, 0x01,
        ],
        "jurisdictionL",
    ),
];

/// A distinguished name, the whole DER of a `Name`, in the form of RFC 4514
/// (`r[oosockets.certificate.subject]`): its parts from the last to the
/// first, separated by commas, the values of one part by plus signs in
/// their order. `None` where the bytes are not a `Name`.
pub(crate) fn name_text(der: &[u8]) -> Option<Vec<u8>> {
    let mut outer = Reader::new(der);
    let mut name = outer.sequence().ok()?;
    outer.end().ok()?;
    let mut parts: Vec<Vec<u8>> = Vec::new();
    while !name.is_empty() {
        let mut set = name.read(tag::SET).ok()?.inner();
        let mut values: Vec<Vec<u8>> = Vec::new();
        while !set.is_empty() {
            let mut pair = set.sequence().ok()?;
            let kind = pair.content(tag::OID).ok()?;
            let value = pair.read_any().ok()?;
            pair.end().ok()?;
            values.push(attribute_text(kind, value)?);
        }
        if !values.is_empty() {
            parts.push(values.join(&b'+'));
        }
    }
    parts.reverse();
    Some(parts.join(&b','))
}

/// One attribute as `type=value`: a named type with a string value as its
/// escaped text, any other as the dotted object identifier, or the value as
/// a number sign and the hexadecimal digits of its whole encoding.
fn attribute_text(kind: &[u8], value: Tlv<'_>) -> Option<Vec<u8>> {
    let named = NAMED_TYPES
        .iter()
        .find(|(id, _)| *id == kind)
        .map(|(_, short)| *short);
    let mut text = match named {
        Some(short) => short.as_bytes().to_vec(),
        None => der::oid_text(kind)?.into_bytes(),
    };
    text.push(b'=');
    match named.and(string_value(value)) {
        Some(decoded) => text.extend_from_slice(&escaped(&decoded)),
        None => {
            text.push(b'#');
            text.extend_from_slice(hex(value.whole).as_bytes());
        }
    }
    Some(text)
}

/// The text of a string value, in UTF-8; `None` for a value of another type.
/// A UTF8String and the strings of ASCII characters are their bytes as they
/// are, a TeletexString's bytes are taken as Latin-1, and each character of
/// a BMPString or a UniversalString is written in UTF-8's form (a last part
/// of a character too short is left out).
fn string_value(value: Tlv<'_>) -> Option<Vec<u8>> {
    let content = value.content;
    Some(match value.tag {
        tag::UTF8_STRING
        | tag::NUMERIC_STRING
        | tag::PRINTABLE_STRING
        | tag::IA5_STRING
        | tag::VISIBLE_STRING => content.to_vec(),
        tag::TELETEX_STRING => {
            let mut text = Vec::with_capacity(content.len());
            for byte in content {
                push_code_point(&mut text, u32::from(*byte));
            }
            text
        }
        tag::BMP_STRING => {
            let mut text = Vec::with_capacity(content.len());
            for pair in content.chunks_exact(2) {
                push_code_point(&mut text, u32::from(u16::from_be_bytes([pair[0], pair[1]])));
            }
            text
        }
        tag::UNIVERSAL_STRING => {
            let mut text = Vec::with_capacity(content.len());
            for quad in content.chunks_exact(4) {
                push_code_point(
                    &mut text,
                    u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]),
                );
            }
            text
        }
        _ => return None,
    })
}

/// Appends `code` in UTF-8's encoding scheme, also where it is no Unicode
/// scalar value (a surrogate, or above U+10FFFF to U+1FFFFF); a larger
/// number as U+FFFD.
fn push_code_point(text: &mut Vec<u8>, code: u32) {
    let byte = |lead: u8, shift: u32| lead | six_bits(code >> shift);
    match code {
        0..0x80 => text.push(u8::try_from(code).unwrap_or(0)),
        0x80..0x800 => text.extend_from_slice(&[byte(0xC0, 6), byte(0x80, 0)]),
        0x800..0x1_0000 => text.extend_from_slice(&[byte(0xE0, 12), byte(0x80, 6), byte(0x80, 0)]),
        0x1_0000..0x20_0000 => {
            text.extend_from_slice(&[byte(0xF0, 18), byte(0x80, 12), byte(0x80, 6), byte(0x80, 0)])
        }
        _ => text.extend_from_slice("\u{FFFD}".as_bytes()),
    }
}

/// The low six bits of `value`.
fn six_bits(value: u32) -> u8 {
    u8::try_from(value & 0x3F).unwrap_or(0)
}

/// A value's text with RFC 4514's escapes: a backslash before each of
/// `"+,;<>\`, before a number sign that begins the value and before a blank
/// that begins or ends it; a control character as a backslash and its two
/// hexadecimal digits.
fn escaped(value: &[u8]) -> Vec<u8> {
    let mut text = Vec::with_capacity(value.len());
    let last = value.len().saturating_sub(1);
    for (index, byte) in value.iter().enumerate() {
        match byte {
            0x00..=0x1F | 0x7F => {
                text.push(b'\\');
                text.extend_from_slice(format!("{byte:02X}").as_bytes());
            }
            b'"' | b'+' | b',' | b';' | b'<' | b'>' | b'\\' => {
                text.push(b'\\');
                text.push(*byte);
            }
            b'#' if index == 0 => text.extend_from_slice(b"\\#"),
            b' ' if index == 0 || index == last => text.extend_from_slice(b"\\ "),
            _ => text.push(*byte),
        }
    }
    text
}

// --- Fingerprints and PEM ----------------------------------------------------

/// Bytes in upper-case hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The SHA-256 hash of `bytes` (`r[oosockets.certificate.fingerprint]`).
pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

const BEGIN: &[u8] = b"-----BEGIN ";
const DASHES: &[u8] = b"-----";

/// One block of PEM text: its label and its bytes; `bytes` is `None` where
/// its base64 does not decode, or it has no end.
#[derive(Debug)]
pub(crate) struct Block {
    pub(crate) label: Vec<u8>,
    pub(crate) bytes: Option<Vec<u8>>,
    /// Whether the block has headers (`Proc-Type: ...`) before its base64.
    pub(crate) headers: bool,
}

/// The PEM blocks of `text`, in their order; what is not in a block is left
/// out. A block that has no end is the last.
pub(crate) fn pem_blocks(text: &[u8]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(at) = find(rest, BEGIN) {
        let after = &rest[at + BEGIN.len()..];
        let Some(label_end) = find(after, DASHES) else {
            break;
        };
        let label = after[..label_end].to_vec();
        let body = &after[label_end + DASHES.len()..];
        let mut end_line = b"-----END ".to_vec();
        end_line.extend_from_slice(&label);
        end_line.extend_from_slice(DASHES);
        let Some(end) = find(body, &end_line) else {
            blocks.push(Block {
                label,
                bytes: None,
                headers: false,
            });
            break;
        };
        let inside = &body[..end];
        let headers = inside.contains(&b':');
        blocks.push(Block {
            label,
            bytes: if headers { None } else { base64_decode(inside) },
            headers,
        });
        rest = &body[end + end_line.len()..];
    }
    blocks
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes base64 text stands for, blanks and line ends between its
/// characters ignored; `None` where it is not base64.
pub(crate) fn base64_decode(text: &[u8]) -> Option<Vec<u8>> {
    let mut sextets = Vec::with_capacity(text.len());
    let mut padding = 0;
    for byte in text {
        match byte {
            b' ' | b'\t' | b'\r' | b'\n' => {}
            b'=' => padding += 1,
            _ if padding > 0 => return None,
            _ => sextets.push(u8::try_from(ALPHABET.iter().position(|c| c == byte)?).ok()?),
        }
    }
    if padding > 2 || (sextets.len() + padding) % 4 != 0 || sextets.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(sextets.len() * 3 / 4);
    for chunk in sextets.chunks(4) {
        let mut value = 0u32;
        for (index, sextet) in chunk.iter().enumerate() {
            value |= u32::from(*sextet) << (18 - 6 * index);
        }
        let [_, a, b, c] = value.to_be_bytes();
        bytes.extend_from_slice(&[a, b, c][..chunk.len() - 1]);
    }
    Some(bytes)
}

/// `bytes` in base64, in lines of 64 characters.
fn base64_lines(bytes: &[u8]) -> Vec<u8> {
    let mut text = Vec::new();
    let mut line = 0;
    for chunk in bytes.chunks(3) {
        let mut value = 0u32;
        for (index, byte) in chunk.iter().enumerate() {
            value |= u32::from(*byte) << (16 - 8 * index);
        }
        for index in 0..4 {
            let character = if index <= chunk.len() {
                let sextet = (value >> (18 - 6 * index)) & 0x3F;
                ALPHABET[usize::try_from(sextet).unwrap_or(0)]
            } else {
                b'='
            };
            text.push(character);
            line += 1;
            if line == 64 {
                text.push(b'\n');
                line = 0;
            }
        }
    }
    if line > 0 {
        text.push(b'\n');
    }
    text
}

/// A certificate's DER as PEM text (`r[oosockets.certificate.pem]`).
pub(crate) fn pem(der: &[u8]) -> Vec<u8> {
    let mut text = b"-----BEGIN CERTIFICATE-----\n".to_vec();
    text.extend_from_slice(&base64_lines(der));
    text.extend_from_slice(b"-----END CERTIFICATE-----\n");
    text
}

/// The DER of the certificate `data` holds (`r[oosockets.certificate.new]`):
/// `data` itself where it is one, else the first certificate of PEM text.
pub(crate) fn certificate_der(data: &[u8]) -> Option<Vec<u8>> {
    if read(data).is_some() {
        return Some(data.to_vec());
    }
    let block = pem_blocks(data)
        .into_iter()
        .find(|block| block.label == b"CERTIFICATE")?;
    let der = block.bytes?;
    read(&der).map(|_| der)
}

#[cfg(test)]
mod tests;

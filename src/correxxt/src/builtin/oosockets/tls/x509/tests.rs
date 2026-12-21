//! The reading of certificates, names, times and PEM text, as cases of
//! `tests/oosockets_tls_cases/x509`.
//!
//! The cases describe the parts of a certificate in a small notation, and
//! [`build`] encodes them. A name is its parts separated by ` / ` (`{}` for
//! a part with no value), each part's values by ` + `, each value
//! `OID=TYPE:TEXT` or `OID=TYPE#HEX`, where `TYPE` is one of the string
//! types of [`string_tag`] or the tag of another type in hexadecimal.

use super::*;

const X509_CASES: &str = "tests/oosockets_tls_cases/x509";

/// A tag, length and content in DER.
fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let length = content.len();
    if length < 0x80 {
        out.push(u8::try_from(length).unwrap());
    } else {
        let bytes: Vec<u8> = length
            .to_be_bytes()
            .into_iter()
            .skip_while(|byte| *byte == 0)
            .collect();
        out.push(0x80 | u8::try_from(bytes.len()).unwrap());
        out.extend_from_slice(&bytes);
    }
    out.extend_from_slice(content);
    out
}

fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd hexadecimal {text:?}");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// The content of an object identifier written with dots.
fn oid(text: &str) -> Vec<u8> {
    let arcs: Vec<u64> = text.split('.').map(|arc| arc.parse().unwrap()).collect();
    let mut out = Vec::new();
    let mut push = |mut value: u64| {
        let mut groups = vec![u8::try_from(value & 0x7F).unwrap()];
        value >>= 7;
        while value > 0 {
            groups.push(0x80 | u8::try_from(value & 0x7F).unwrap());
            value >>= 7;
        }
        groups.reverse();
        out.extend_from_slice(&groups);
    };
    push(arcs[0] * 40 + arcs[1]);
    for arc in &arcs[2..] {
        push(*arc);
    }
    out
}

fn string_tag(name: &str) -> u8 {
    match name {
        "utf8" => tag::UTF8_STRING,
        "numeric" => tag::NUMERIC_STRING,
        "printable" => tag::PRINTABLE_STRING,
        "teletex" => tag::TELETEX_STRING,
        "ia5" => tag::IA5_STRING,
        "visible" => tag::VISIBLE_STRING,
        "bmp" => tag::BMP_STRING,
        "universal" => tag::UNIVERSAL_STRING,
        other => unhex(other)[0],
    }
}

/// The DER of a name in the notation of this module.
fn name(text: &str) -> Vec<u8> {
    let mut parts = Vec::new();
    for part in text.split(" / ").filter(|part| !part.is_empty()) {
        let mut values = Vec::new();
        if part != "{}" {
            for value in part.split(" + ") {
                let (id, rest) = value.split_once('=').unwrap();
                let (kind, content) = match rest.split_once(':') {
                    Some((kind, text)) => (kind, text.as_bytes().to_vec()),
                    None => {
                        let (kind, hex) = rest.split_once('#').unwrap();
                        (kind, unhex(hex))
                    }
                };
                let mut pair = tlv(tag::OID, &oid(id));
                pair.extend(tlv(string_tag(kind), &content));
                values.extend(tlv(tag::SEQUENCE, &pair));
            }
        }
        parts.extend(tlv(tag::SET, &values));
    }
    tlv(tag::SEQUENCE, &parts)
}

/// A time: `utc TEXT`, `generalized TEXT`, or `HEX` for any encoding.
fn time_der(text: &str) -> Vec<u8> {
    match text.split_once(' ') {
        Some(("utc", text)) => tlv(tag::UTC_TIME, text.as_bytes()),
        Some(("generalized", text)) => tlv(tag::GENERALIZED_TIME, text.as_bytes()),
        _ => unhex(text),
    }
}

/// The DER of a certificate from lines `key value`: `version HEX` for the
/// version's INTEGER (`none` to leave the field out, which is version 1),
/// `serial HEX`, `issuer NAME`, `subject NAME`, `notBefore TIME`, `notAfter
/// TIME`, `extension OID HEX` for an extension's value, `raw HEX` for bytes
/// after the extensions' list, `trailing HEX` for bytes after the
/// certificate. Parts not given take a default.
fn build(input: &str) -> Vec<u8> {
    let mut version = "02".to_string();
    let mut serial = "01".to_string();
    let mut issuer = "2.5.4.3=utf8:issuer".to_string();
    let mut subject = "2.5.4.3=utf8:subject".to_string();
    let mut not_before = "utc 260101000000Z".to_string();
    let mut not_after = "generalized 21260101000000Z".to_string();
    let mut extensions = Vec::new();
    let mut trailing = Vec::new();
    for line in input.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "version" => version = value.to_string(),
            "serial" => serial = value.to_string(),
            "issuer" => issuer = value.to_string(),
            "subject" => subject = value.to_string(),
            "notBefore" => not_before = value.to_string(),
            "notAfter" => not_after = value.to_string(),
            "extension" => {
                let (id, hex) = value.split_once(' ').unwrap();
                let mut extension = tlv(tag::OID, &oid(id));
                extension.extend(tlv(tag::OCTET_STRING, &unhex(hex)));
                extensions.extend(tlv(tag::SEQUENCE, &extension));
            }
            "trailing" => trailing = unhex(value),
            other => panic!("unknown part {other:?}"),
        }
    }
    let algorithm = tlv(tag::SEQUENCE, &tlv(tag::OID, &oid("1.2.840.113549.1.1.11")));
    let mut tbs = if version == "none" {
        Vec::new()
    } else {
        tlv(tag::explicit(0), &tlv(tag::INTEGER, &unhex(&version)))
    };
    tbs.extend(tlv(tag::INTEGER, &unhex(&serial)));
    tbs.extend(&algorithm);
    tbs.extend(name(&issuer));
    let mut validity = time_der(&not_before);
    validity.extend(time_der(&not_after));
    tbs.extend(tlv(tag::SEQUENCE, &validity));
    tbs.extend(name(&subject));
    let mut key = tlv(tag::SEQUENCE, &tlv(tag::OID, &oid("1.2.840.10045.2.1")));
    key.extend(tlv(tag::BIT_STRING, &[0, 4, 1, 2]));
    tbs.extend(tlv(tag::SEQUENCE, &key));
    if !extensions.is_empty() {
        tbs.extend(tlv(tag::explicit(3), &tlv(tag::SEQUENCE, &extensions)));
    }
    let mut certificate = tlv(tag::SEQUENCE, &tbs);
    certificate.extend(&algorithm);
    certificate.extend(tlv(tag::BIT_STRING, &[0, 1]));
    let mut der = tlv(tag::SEQUENCE, &certificate);
    der.extend(trailing);
    der
}

/// Bytes as text: printable ASCII as it is, any other byte escaped.
fn shown(bytes: &[u8]) -> String {
    bytes.escape_ascii().to_string()
}

/// What `read` makes of a certificate, a line per field.
fn fields_text(der: &[u8]) -> String {
    let Some(fields) = read(der) else {
        return "refused\n".to_string();
    };
    let mut text = format!("serial: {}\n", hex(&fields.serial));
    text += &format!("issuer: {}\n", shown(&name_text(&fields.issuer).unwrap()));
    text += &format!("subject: {}\n", shown(&name_text(&fields.subject).unwrap()));
    text += &format!("notBefore: {}\n", fields.not_before.iso());
    text += &format!("notAfter: {}\n", fields.not_after.iso());
    for name in &fields.names {
        text += &format!("name: {}\n", shown(&name.text()));
    }
    if let Some(purposes) = &fields.purposes {
        let purposes: Vec<String> = purposes
            .iter()
            .map(|purpose| der::oid_text(purpose).unwrap())
            .collect();
        text += &format!("purposes: {}\n", purposes.join(" "));
    }
    text
}

/// The test fixture's certificate authority, in DER.
fn fixture_der() -> Vec<u8> {
    std::fs::read("tests/oosockets_tls/ca.der").unwrap()
}

/// **Certificates, names, times and PEM text** (spec:
/// oosockets.certificate.fields oosockets.certificate.subject
/// oosockets.certificate.names oosockets.certificate.new
/// oosockets.certificate.pem oosockets.index.trust.issuer).
#[test]
fn x509_cases() {
    let mut cases = 0;
    datadriven::walk(X509_CASES, |file| {
        file.run(|case| {
            cases += 1;
            match case.directive.as_str() {
                "certificate" => fields_text(&build(&case.input)),
                "issues" => match read(&build(&case.input)) {
                    Some(fields) if fields.may_issue() => "may issue\n".to_string(),
                    Some(_) => "issues nothing\n".to_string(),
                    None => "refused\n".to_string(),
                },
                "name" => match name_text(&name(case.input.trim_end())) {
                    Some(text) if text.is_empty() => "the null string\n".to_string(),
                    Some(text) => format!("{}\n", shown(&text)),
                    None => "refused\n".to_string(),
                },
                "time" => match time(
                    Reader::new(&time_der(case.input.trim_end()))
                        .read_any()
                        .unwrap(),
                ) {
                    Ok(moment) => format!("{} {}\n", moment.iso(), moment.unix_seconds()),
                    Err(Malformed) => "refused\n".to_string(),
                },
                "pem" => {
                    let fixture = fixture_der();
                    let lines = String::from_utf8(base64_lines(&fixture)).unwrap();
                    let input = case
                        .input
                        .replace("{ca}", lines.trim_end())
                        .replace("{ca-one-line}", &lines.replace('\n', ""))
                        .replace("\\r", "\r");
                    match certificate_der(input.as_bytes()) {
                        Some(der) if der == fixture => "the certificate\n".to_string(),
                        Some(der) => format!("another certificate: {}\n", hex(&der)),
                        None => "refused\n".to_string(),
                    }
                }
                other => panic!("unknown directive {other:?}"),
            }
        });
    });
    assert!(cases > 0, "{X509_CASES} ran no case");
}

/// A certificate's PEM text is its DER in base64 in lines of 64, between the
/// lines of a `CERTIFICATE` block, and reads back as the same DER
/// (`r[oosockets.certificate.pem]`).
#[test]
fn pem_round_trip() {
    let der = fixture_der();
    let text = pem(&der);
    let file = std::fs::read("tests/oosockets_tls/ca.pem").unwrap();
    assert_eq!(text, file);
    assert_eq!(certificate_der(&text), Some(der.clone()));
    assert_eq!(certificate_der(&der), Some(der));
    for length in 0..7 {
        let bytes: Vec<u8> = (0..length).map(|byte| byte * 37).collect();
        assert_eq!(base64_decode(&base64_lines(&bytes)), Some(bytes));
    }
}

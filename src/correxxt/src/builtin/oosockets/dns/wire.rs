//! The DNS messages of `Network~lookup`: names as a program writes them and
//! as the wire carries them, the question, and the reading of an answer
//! (`r[oosockets.dns.lookup.name]`, `r[oosockets.dns.record.names]`,
//! `r[oosockets.dns.record.rdata]`). The messages are those of RFC 1035, with
//! RFC 6891's OPT record for EDNS. Every read checks its bound first: a
//! message, however it is made, is read or found unreadable, never a panic.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// A domain name: its labels, each of raw bytes, the root's last label left
/// out. No labels is the root.
pub(crate) type Labels = Vec<Vec<u8>>;

/// The types with a name (`r[oosockets.dns.lookup.type]`), by their numbers.
pub(crate) const NAMED: [(&str, u16); 8] = [
    ("A", 1),
    ("NS", 2),
    ("CNAME", 5),
    ("PTR", 12),
    ("MX", 15),
    ("TXT", 16),
    ("AAAA", 28),
    ("SRV", 33),
];

/// The type numbers that are not records to ask for: OPT, IXFR, AXFR, ANY.
pub(crate) const REFUSED: [u16; 4] = [41, 251, 252, 255];

/// `PTR`'s number.
pub(crate) const PTR: u16 = 12;

/// The OPT record's type, which carries EDNS.
const OPT: u16 = 41;

/// The class of the records asked for: IN.
const CLASS_IN: u16 = 1;

/// The flags of a question: recursion desired, all else clear.
const RECURSION_DESIRED: u16 = 0x0100;

/// The flags of a message that is an answer, and of one that did not fit.
const RESPONSE: u16 = 0x8000;
const TRUNCATED: u16 = 0x0200;

/// The flags' four opcode bits, which are 0 for a QUERY.
const OPCODE: u16 = 0x7800;

/// The two high bits of a label's length byte that make it a pointer to a
/// name earlier in the message.
const POINTER: u8 = 0xC0;

/// The longest label, and the longest name as the wire carries it.
const LONGEST_LABEL: usize = 63;
const LONGEST_NAME: usize = 255;

/// The payload an answer over UDP may have, said with EDNS: the size that
/// passes every path without fragments.
pub(crate) const EDNS_PAYLOAD: u16 = 1232;

/// The name of type `number`, where it has one.
pub(crate) fn type_name(number: u16) -> Option<&'static str> {
    NAMED
        .iter()
        .find(|(_, known)| *known == number)
        .map(|(name, _)| *name)
}

/// A name as a program writes it, or `None` where it is not one
/// (`r[oosockets.dns.lookup.name]`): labels between dots, a final dot
/// changing nothing, `.` alone the root. In a label `\DDD` is the byte of
/// that decimal value, `\` before any other character that character
/// (`\.` a dot, `\\` a backslash); every other byte is itself. An empty
/// label, a label past 63 bytes, a name past 255 on the wire, a `\` at the
/// end and a `\` with fewer than three digits
/// (`r[oosockets.dns.deviation.240]`) or a value past 255 are not names.
pub(crate) fn parse_name(text: &[u8]) -> Option<Labels> {
    if text == b"." {
        return Some(Vec::new());
    }
    let mut labels: Labels = Vec::new();
    let mut label: Vec<u8> = Vec::new();
    let mut ended_by_dot = false;
    let mut at = 0;
    while at < text.len() {
        ended_by_dot = false;
        match text[at] {
            b'\\' => {
                let next = *text.get(at + 1)?;
                if next.is_ascii_digit() {
                    let digits = text.get(at + 1..at + 4)?;
                    if !digits.iter().all(u8::is_ascii_digit) {
                        return None;
                    }
                    let value = digits
                        .iter()
                        .fold(0u32, |value, digit| value * 10 + u32::from(digit - b'0'));
                    label.push(u8::try_from(value).ok()?);
                    at += 4;
                } else {
                    label.push(next);
                    at += 2;
                }
            }
            b'.' => {
                if label.is_empty() {
                    return None;
                }
                labels.push(std::mem::take(&mut label));
                ended_by_dot = true;
                at += 1;
            }
            byte => {
                label.push(byte);
                at += 1;
            }
        }
    }
    if !ended_by_dot {
        if label.is_empty() {
            return None;
        }
        labels.push(label);
    }
    let wire: usize = labels.iter().map(|label| label.len() + 1).sum::<usize>() + 1;
    if labels.iter().any(|label| label.len() > LONGEST_LABEL) || wire > LONGEST_NAME {
        return None;
    }
    Some(labels)
}

/// An address given for `PTR` (`r[oosockets.dns.lookup.ptr]`): an IPv4
/// address in dotted decimal, or an IPv6 address with or without a zone.
/// The other forms of an IPv4 address are names.
pub(crate) fn ptr_address(text: &[u8]) -> Option<IpAddr> {
    let text = std::str::from_utf8(text).ok()?;
    if let Ok(v4) = text.parse::<Ipv4Addr>() {
        return Some(IpAddr::V4(v4));
    }
    let address = text.split_once('%').map_or(text, |(address, _)| address);
    address.parse::<Ipv6Addr>().ok().map(IpAddr::V6)
}

/// The reverse name of `address`: its bytes backwards under `in-addr.arpa`,
/// or its nibbles backwards under `ip6.arpa`.
pub(crate) fn reverse_name(address: IpAddr) -> Labels {
    let mut labels: Labels = Vec::new();
    match address {
        IpAddr::V4(v4) => {
            for byte in v4.octets().iter().rev() {
                labels.push(byte.to_string().into_bytes());
            }
            labels.push(b"in-addr".to_vec());
        }
        IpAddr::V6(v6) => {
            for byte in v6.octets().iter().rev() {
                for nibble in [byte & 0x0f, byte >> 4] {
                    labels.push(format!("{nibble:x}").into_bytes());
                }
            }
            labels.push(b"ip6".to_vec());
        }
    }
    labels.push(b"arpa".to_vec());
    labels
}

/// A name as a record writes it (`r[oosockets.dns.record.names]`): its labels
/// joined by dots, without the final dot, the root `.`; in a label a dot is
/// `\.`, a backslash `\\`, and a byte that is not visible ASCII `\DDD`. The
/// labels before a service's pair (`r[oosockets.dns.record.names.instance]`)
/// are text: in them only a byte that is not UTF-8, or is of a character
/// [`hidden`] holds, is `\DDD`.
pub(crate) fn name_text(labels: &[Vec<u8>]) -> Vec<u8> {
    if labels.is_empty() {
        return b".".to_vec();
    }
    let instance = instance_end(labels);
    let mut text = Vec::new();
    for (at, label) in labels.iter().enumerate() {
        if at > 0 {
            text.push(b'.');
        }
        if at < instance {
            instance_label_text(label, &mut text);
        } else {
            for &byte in label {
                label_byte_text(byte, &mut text);
            }
        }
    }
    text
}

/// A byte of a label as a name writes it: a dot and a backslash after a
/// backslash, visible ASCII as it is, any other byte as `\DDD`.
fn label_byte_text(byte: u8, text: &mut Vec<u8>) {
    match byte {
        b'.' | b'\\' => {
            text.push(b'\\');
            text.push(byte);
        }
        0x21..=0x7e => text.push(byte),
        _ => text.extend_from_slice(format!("\\{byte:03}").as_bytes()),
    }
}

/// The number of labels at the start of `labels` that come before the last
/// pair of a service and its protocol, `_service._tcp` or `_service._udp`
/// (RFC 6763), the protocol's label in any case and the service's longer than
/// its underscore; 0 where there is no such pair.
fn instance_end(labels: &[Vec<u8>]) -> usize {
    (1..labels.len().saturating_sub(1))
        .rev()
        .find(|&at| {
            let service = &labels[at];
            let protocol = &labels[at + 1];
            service.len() > 1
                && service[0] == b'_'
                && (protocol.eq_ignore_ascii_case(b"_tcp")
                    || protocol.eq_ignore_ascii_case(b"_udp"))
        })
        .unwrap_or(0)
}

/// A label of a service instance's name as text: its UTF-8 as it is, but a
/// dot and a backslash after a backslash, and as `\DDD` each byte that is not
/// part of UTF-8 or is part of a [`hidden`] character.
fn instance_label_text(label: &[u8], text: &mut Vec<u8>) {
    for chunk in label.utf8_chunks() {
        for character in chunk.valid().chars() {
            let mut bytes = [0; 4];
            let encoded = character.encode_utf8(&mut bytes).as_bytes();
            match character {
                '.' | '\\' => label_byte_text(encoded[0], text),
                _ if hidden(character) => {
                    for &byte in encoded {
                        text.extend_from_slice(format!("\\{byte:03}").as_bytes());
                    }
                }
                _ => text.extend_from_slice(encoded),
            }
        }
        for &byte in chunk.invalid() {
            text.extend_from_slice(format!("\\{byte:03}").as_bytes());
        }
    }
}

/// The characters a service instance's name writes as bytes, as they are not
/// seen and could disguise the name: those of Unicode's general categories
/// `Cc` (controls), `Cf` (formats), `Zl` and `Zp` (the line and paragraph
/// separators), and the rest of the blocks of invisible operators
/// (U+2060 to U+206F) and of tags (U+E0000 to U+E007F).
fn hidden(character: char) -> bool {
    const HIDDEN: [(u32, u32); 20] = [
        (0x0000, 0x001F),
        (0x007F, 0x009F),
        (0x00AD, 0x00AD),
        (0x0600, 0x0605),
        (0x061C, 0x061C),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x180E, 0x180E),
        (0x200B, 0x200F),
        (0x2028, 0x202E),
        (0x2060, 0x206F),
        (0xFEFF, 0xFEFF),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
    ];
    let point = u32::from(character);
    (0xE0000..=0xE007F).contains(&point)
        || HIDDEN
            .iter()
            .any(|&(first, last)| (first..=last).contains(&point))
}

/// A name in the wire's form, uncompressed: each label after its length, and
/// the root's empty label last.
fn name_bytes(labels: &[Vec<u8>], into: &mut Vec<u8>) {
    for label in labels {
        into.push(u8::try_from(label.len()).unwrap_or(u8::MAX));
        into.extend_from_slice(label);
    }
    into.push(0);
}

/// The question for `labels` and `kind`, of class IN, with recursion desired,
/// and with an OPT record saying the payload an answer may have where `edns`.
/// The labels are a name `parse_name` or `reverse_name` made.
pub(crate) fn question(id: u16, labels: &[Vec<u8>], kind: u16, edns: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    for field in [id, RECURSION_DESIRED, 1, 0, 0, u16::from(edns)] {
        bytes.extend_from_slice(&field.to_be_bytes());
    }
    name_bytes(labels, &mut bytes);
    bytes.extend_from_slice(&kind.to_be_bytes());
    bytes.extend_from_slice(&CLASS_IN.to_be_bytes());
    if edns {
        // The root's name, the type, the payload as the class, then the
        // extended code, version and flags, all 0, and no options.
        bytes.push(0);
        bytes.extend_from_slice(&OPT.to_be_bytes());
        bytes.extend_from_slice(&EDNS_PAYLOAD.to_be_bytes());
        bytes.extend_from_slice(&[0; 6]);
    }
    bytes
}

/// A message being read: all of it, for the names that point back into it,
/// and where the reading is.
struct Reader<'m> {
    message: &'m [u8],
    at: usize,
}

impl<'m> Reader<'m> {
    /// The next `count` bytes, or `None` past the end.
    fn bytes(&mut self, count: usize) -> Option<&'m [u8]> {
        let end = self.at.checked_add(count)?;
        let bytes = self.message.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn u8(&mut self) -> Option<u8> {
        self.bytes(1)?.first().copied()
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.bytes(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.bytes(4)?.try_into().ok()?))
    }

    /// The next name, its labels followed through the pointers of RFC 1035's
    /// compression; `None` where it runs past the message, is longer than a
    /// name may be, has a label type other than a length or a pointer, or has
    /// a pointer that does not point back. A pointer back to before itself can
    /// still repeat labels without end; the 255-byte bound ends such a name.
    fn name(&mut self) -> Option<Labels> {
        let mut labels = Labels::new();
        let mut wire = 1;
        let mut at = self.at;
        let mut after = None;
        loop {
            let length = *self.message.get(at)?;
            if length == 0 {
                at += 1;
                break;
            }
            match length & POINTER {
                0 => {
                    let start = at + 1;
                    let label = self.message.get(start..start + usize::from(length))?;
                    wire += label.len() + 1;
                    if wire > LONGEST_NAME {
                        return None;
                    }
                    labels.push(label.to_vec());
                    at = start + label.len();
                }
                POINTER => {
                    let low = *self.message.get(at + 1)?;
                    let target = usize::from(u16::from_be_bytes([length & !POINTER, low]));
                    if target >= at {
                        return None;
                    }
                    after.get_or_insert(at + 2);
                    at = target;
                }
                _ => return None,
            }
        }
        self.at = after.unwrap_or(at);
        Some(labels)
    }
}

/// A record's values of its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value {
    /// `A` or `AAAA`.
    Address(IpAddr),
    /// `CNAME`, `NS` or `PTR`.
    Host(Labels),
    Mx {
        preference: u16,
        host: Labels,
    },
    Srv {
        priority: u16,
        weight: u16,
        port: u16,
        target: Labels,
    },
    Txt(Vec<Vec<u8>>),
    /// A type without a name: its bytes alone.
    Other,
}

/// One record of the answer (`r[oosockets.dns.record]`): its name, type, time
/// to live, its bytes with every name in full, and its values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) owner: Labels,
    pub(crate) kind: u16,
    pub(crate) ttl: u32,
    pub(crate) rdata: Vec<u8>,
    pub(crate) value: Value,
}

/// What a message that came back says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    /// Not the answer to the question asked: another id, not an answer, or
    /// another question. It is dropped.
    NotOurs,
    /// The answer to it, which cannot be read.
    Unreadable,
    /// An answer over UDP that did not fit.
    Truncated,
    /// An answer code other than `NOERROR`.
    Code(u8),
    /// The records of the type asked for, in the order of the answer.
    Records(Vec<Record>),
}

/// Whether two names are the same name: labels compared without regard to
/// ASCII case.
fn same_name(one: &[Vec<u8>], other: &[Vec<u8>]) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| one.eq_ignore_ascii_case(other))
}

/// What `bytes`, a message that came back for the question `id`, `labels`
/// and `kind`, says. `truncatable` is false over TCP, whose answer is
/// whole whatever its header says.
pub(crate) fn read_reply(
    bytes: &[u8],
    id: u16,
    labels: &[Vec<u8>],
    kind: u16,
    truncatable: bool,
) -> Reply {
    let mut reader = Reader {
        message: bytes,
        at: 0,
    };
    let (Some(answer_id), Some(flags), Some(questions), Some(answers)) =
        (reader.u16(), reader.u16(), reader.u16(), reader.u16())
    else {
        return Reply::NotOurs;
    };
    // An answer to a question is a QUERY's; another opcode is a message
    // that is not ours.
    if answer_id != id || flags & RESPONSE == 0 || flags & OPCODE != 0 {
        return Reply::NotOurs;
    }
    // The authority and additional counts: their records are not read.
    if reader.bytes(4).is_none() {
        return Reply::NotOurs;
    }
    let [_, low] = flags.to_be_bytes();
    let code = low & 0x0f;
    match questions {
        0 if code != 0 => {}
        1 => match (reader.name(), reader.u16(), reader.u16()) {
            (Some(name), Some(asked), Some(class)) => {
                if !same_name(&name, labels) || asked != kind || class != CLASS_IN {
                    return Reply::NotOurs;
                }
            }
            _ => return Reply::Unreadable,
        },
        _ => return Reply::Unreadable,
    }
    if flags & TRUNCATED != 0 && truncatable {
        return Reply::Truncated;
    }
    if code != 0 {
        return Reply::Code(code);
    }
    let mut records = Vec::new();
    for _ in 0..answers {
        match read_record(&mut reader, kind) {
            Some(Some(record)) => records.push(record),
            Some(None) => {}
            None => return Reply::Unreadable,
        }
    }
    Reply::Records(records)
}

/// The next record of the answer: `Some(Some(_))` where it is of `kind` and
/// class IN, `Some(None)` where it is passed over, `None` where it cannot be
/// read, the data of a name-holding type that is not its layout's included.
fn read_record(reader: &mut Reader<'_>, kind: u16) -> Option<Option<Record>> {
    let owner = reader.name()?;
    let found = reader.u16()?;
    let class = reader.u16()?;
    let ttl = reader.u32()?;
    let length = usize::from(reader.u16()?);
    let start = reader.at;
    let raw = reader.bytes(length)?;
    if found != kind || class != CLASS_IN {
        return Some(None);
    }
    let (value, rdata) = if type_name(kind).is_some() {
        let value = value_of(reader.message, start, length, kind)?;
        let rdata = full_rdata(&value, raw.to_vec());
        (value, rdata)
    } else if let Some(layout) = name_layout(kind) {
        (Value::Other, expand(layout, reader.message, start, length)?)
    } else {
        (Value::Other, raw.to_vec())
    };
    Some(Some(Record {
        owner,
        kind,
        ttl,
        rdata,
        value,
    }))
}

/// The values of a record of a named type, whose data is the `length` bytes
/// of `message` at `start`; `None` where they are not that type's data, or
/// do not end where it does.
fn value_of(message: &[u8], start: usize, length: usize, kind: u16) -> Option<Value> {
    let end = start + length;
    let mut data = Reader { message, at: start };
    let value = match kind {
        1 => Value::Address(IpAddr::V4(Ipv4Addr::from(
            <[u8; 4]>::try_from(data.bytes(4)?).ok()?,
        ))),
        28 => Value::Address(IpAddr::V6(Ipv6Addr::from(
            <[u8; 16]>::try_from(data.bytes(16)?).ok()?,
        ))),
        2 | 5 | PTR => Value::Host(data.name()?),
        15 => Value::Mx {
            preference: data.u16()?,
            host: data.name()?,
        },
        33 => Value::Srv {
            priority: data.u16()?,
            weight: data.u16()?,
            port: data.u16()?,
            target: data.name()?,
        },
        16 => {
            let mut strings = Vec::new();
            while data.at < end {
                let size = usize::from(data.u8()?);
                strings.push(data.bytes(size)?.to_vec());
            }
            Value::Txt(strings)
        }
        _ => return None,
    };
    (data.at == end).then_some(value)
}

/// A part of the data of a type that holds names, up to its last name.
#[derive(Clone, Copy, Debug)]
enum Field {
    /// A name, which the server may have compressed.
    Name,
    /// That many bytes.
    Bytes(usize),
    /// A length byte and that many bytes.
    String,
}

/// The layout of the data of type `kind` up to its last name, where RFC 3597
/// section 4 names it as holding names a server may compress and it is none
/// of the eight types with values (`r[oosockets.dns.record.rdata]`); `None`
/// for any other type.
fn name_layout(kind: u16) -> Option<&'static [Field]> {
    use Field::{Bytes, Name, String};
    Some(match kind {
        // MD, MF, MB, MG and MR: a host or a mailbox; NXT: the next name,
        // before the bitmap of types.
        3 | 4 | 7..=9 | 30 => &[Name],
        // SOA: the primary server and the mailbox, before the numbers;
        // MINFO: the mailbox of the list and of its errors; RP: a mailbox
        // and the name of its TXT record.
        6 | 14 | 17 => &[Name, Name],
        // AFSDB and RT: a 16-bit number and a host.
        18 | 21 => &[Bytes(2), Name],
        // SIG: the fixed fields and the signer's name, before the signature.
        24 => &[Bytes(18), Name],
        // PX: the preference and two domains.
        26 => &[Bytes(2), Name, Name],
        // NAPTR: order and preference, the flags, service and expression,
        // and the replacement.
        35 => &[Bytes(4), String, String, String, Name],
        _ => return None,
    })
}

/// The `length` bytes of `message` at `start`, laid out as `layout` and then
/// any bytes, with each name in full; `None` where they end before the
/// layout does.
fn expand(layout: &[Field], message: &[u8], start: usize, length: usize) -> Option<Vec<u8>> {
    let end = start.checked_add(length)?;
    let mut data = Reader { message, at: start };
    let mut bytes = Vec::new();
    for field in layout {
        match *field {
            Field::Name => name_bytes(&data.name()?, &mut bytes),
            Field::Bytes(count) => bytes.extend_from_slice(data.bytes(count)?),
            Field::String => {
                let size = data.u8()?;
                bytes.push(size);
                bytes.extend_from_slice(data.bytes(usize::from(size))?);
            }
        }
    }
    bytes.extend_from_slice(data.bytes(end.checked_sub(data.at)?)?);
    Some(bytes)
}

/// A record's bytes as its own (`r[oosockets.dns.record.rdata]`): a name in
/// the data of a named type written out in full, the rest as they came.
fn full_rdata(value: &Value, raw: Vec<u8>) -> Vec<u8> {
    let mut bytes = Vec::new();
    match value {
        Value::Host(host) => name_bytes(host, &mut bytes),
        Value::Mx { preference, host } => {
            bytes.extend_from_slice(&preference.to_be_bytes());
            name_bytes(host, &mut bytes);
        }
        Value::Srv {
            priority,
            weight,
            port,
            target,
        } => {
            for field in [priority, weight, port] {
                bytes.extend_from_slice(&field.to_be_bytes());
            }
            name_bytes(target, &mut bytes);
        }
        Value::Address(_) | Value::Txt(_) | Value::Other => return raw,
    }
    bytes
}

/// A TXT record's strings as a zone file writes them: each in double quotes,
/// a double quote and a backslash in it after a backslash, separated by
/// blanks.
fn txt_text(strings: &[Vec<u8>]) -> Vec<u8> {
    let mut text = Vec::new();
    for (at, string) in strings.iter().enumerate() {
        if at > 0 {
            text.push(b' ');
        }
        text.push(b'"');
        for &byte in string {
            if byte == b'"' || byte == b'\\' {
                text.push(b'\\');
            }
            text.push(byte);
        }
        text.push(b'"');
    }
    text
}

/// RFC 3597's form of data of an unknown type: `\#`, the number of bytes,
/// and the bytes in upper-case hexadecimal.
fn generic_text(bytes: &[u8]) -> Vec<u8> {
    let mut text = format!("\\# {}", bytes.len()).into_bytes();
    if !bytes.is_empty() {
        text.push(b' ');
        for byte in bytes {
            text.extend_from_slice(format!("{byte:02X}").as_bytes());
        }
    }
    text
}

/// An address as a record shows it: IPv4 dotted, IPv6 as RFC 5952 writes
/// it, an IPv4-mapped one in mixed form (`r[oosockets.dns.deviation.232]`)
/// and every other one in hexadecimal.
pub(crate) fn address_text(address: IpAddr) -> String {
    match address {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => super::super::address::ipv6_text_rfc5952(&v6),
    }
}

impl Record {
    /// Its type as a record shows it (`r[oosockets.dns.record.type]`).
    pub(crate) fn type_text(&self) -> String {
        type_name(self.kind).map_or_else(|| format!("TYPE{}", self.kind), str::to_owned)
    }

    /// Its data as a zone file writes it (`r[oosockets.dns.record.data]`).
    pub(crate) fn data_text(&self) -> Vec<u8> {
        match &self.value {
            Value::Address(address) => address_text(*address).into_bytes(),
            Value::Host(host) => name_text(host),
            Value::Mx { preference, host } => {
                let mut text = format!("{preference} ").into_bytes();
                text.extend_from_slice(&name_text(host));
                text
            }
            Value::Srv {
                priority,
                weight,
                port,
                target,
            } => {
                let mut text = format!("{priority} {weight} {port} ").into_bytes();
                text.extend_from_slice(&name_text(target));
                text
            }
            Value::Txt(strings) => txt_text(strings),
            Value::Other => generic_text(&self.rdata),
        }
    }
}

#[cfg(test)]
mod tests;

//! A reader of DER, the encoding of certificates, keys and PKCS#12 files:
//! each value is a tag, a length and that many bytes of content.
//!
//! Only what those structures use is read: tags of one byte (a tag number
//! below 31) and definite lengths of at most four bytes in their shortest
//! form. Anything else is not DER this reader takes.

/// A tag of DER.
pub(crate) mod tag {
    pub(crate) const BOOLEAN: u8 = 0x01;
    pub(crate) const INTEGER: u8 = 0x02;
    pub(crate) const BIT_STRING: u8 = 0x03;
    pub(crate) const OCTET_STRING: u8 = 0x04;
    pub(crate) const NULL: u8 = 0x05;
    pub(crate) const OID: u8 = 0x06;
    pub(crate) const UTF8_STRING: u8 = 0x0C;
    pub(crate) const NUMERIC_STRING: u8 = 0x12;
    pub(crate) const PRINTABLE_STRING: u8 = 0x13;
    pub(crate) const TELETEX_STRING: u8 = 0x14;
    pub(crate) const IA5_STRING: u8 = 0x16;
    pub(crate) const UTC_TIME: u8 = 0x17;
    pub(crate) const GENERALIZED_TIME: u8 = 0x18;
    pub(crate) const VISIBLE_STRING: u8 = 0x1A;
    pub(crate) const UNIVERSAL_STRING: u8 = 0x1C;
    pub(crate) const BMP_STRING: u8 = 0x1E;
    pub(crate) const SEQUENCE: u8 = 0x30;
    pub(crate) const SET: u8 = 0x31;

    /// The context-specific constructed tag `[n]`.
    pub(crate) const fn explicit(number: u8) -> u8 {
        0xA0 | number
    }

    /// The context-specific primitive tag `[n]`.
    pub(crate) const fn implicit(number: u8) -> u8 {
        0x80 | number
    }
}

/// One value: its tag, its content, and the whole of its encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tlv<'a> {
    pub(crate) tag: u8,
    pub(crate) content: &'a [u8],
    pub(crate) whole: &'a [u8],
}

impl<'a> Tlv<'a> {
    /// A reader of the values inside this one.
    pub(crate) fn inner(&self) -> Reader<'a> {
        Reader::new(self.content)
    }
}

/// Bytes that are not the DER expected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// Reads one value after another from bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { rest: bytes }
    }

    /// Whether every byte has been read.
    pub(crate) fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// The tag of the next value, without reading it.
    pub(crate) fn peek_tag(&self) -> Option<u8> {
        self.rest.first().copied()
    }

    /// The next value, whatever its tag.
    pub(crate) fn read_any(&mut self) -> Result<Tlv<'a>, Malformed> {
        let (&tag, after_tag) = self.rest.split_first().ok_or(Malformed)?;
        if tag & 0x1F == 0x1F {
            return Err(Malformed);
        }
        let (&first, mut after_length) = after_tag.split_first().ok_or(Malformed)?;
        let length = if first < 0x80 {
            usize::from(first)
        } else {
            let count = usize::from(first & 0x7F);
            // 0x80 is the indefinite length, which DER has not. More than
            // four bytes of length is more than any input here holds.
            if count == 0 || count > 4 || after_length.len() < count {
                return Err(Malformed);
            }
            let (bytes, rest) = after_length.split_at(count);
            after_length = rest;
            if bytes[0] == 0 {
                return Err(Malformed);
            }
            let length = bytes
                .iter()
                .fold(0u64, |length, byte| (length << 8) | u64::from(*byte));
            if length < 0x80 {
                return Err(Malformed);
            }
            usize::try_from(length).map_err(|_| Malformed)?
        };
        if after_length.len() < length {
            return Err(Malformed);
        }
        let (content, rest) = after_length.split_at(length);
        let used = self.rest.len() - rest.len();
        let whole = &self.rest[..used];
        self.rest = rest;
        Ok(Tlv {
            tag,
            content,
            whole,
        })
    }

    /// The next value, which must have `tag`.
    pub(crate) fn read(&mut self, tag: u8) -> Result<Tlv<'a>, Malformed> {
        let value = self.read_any()?;
        if value.tag == tag {
            Ok(value)
        } else {
            Err(Malformed)
        }
    }

    /// The next value where it has `tag`, else nothing read.
    pub(crate) fn optional(&mut self, tag: u8) -> Result<Option<Tlv<'a>>, Malformed> {
        if self.peek_tag() == Some(tag) {
            self.read(tag).map(Some)
        } else {
            Ok(None)
        }
    }

    /// The content of the next value, which must have `tag`.
    pub(crate) fn content(&mut self, tag: u8) -> Result<&'a [u8], Malformed> {
        self.read(tag).map(|value| value.content)
    }

    /// A reader of the next value's content, which must be a SEQUENCE.
    pub(crate) fn sequence(&mut self) -> Result<Reader<'a>, Malformed> {
        self.read(tag::SEQUENCE).map(|value| value.inner())
    }

    /// Fails where anything is left.
    pub(crate) fn end(&self) -> Result<(), Malformed> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(Malformed)
        }
    }

    /// The next value, an INTEGER that is not negative and fits 32 bits.
    pub(crate) fn small_integer(&mut self) -> Result<u32, Malformed> {
        unsigned(self.content(tag::INTEGER)?)
    }
}

/// The value of an INTEGER's content that is not negative and fits 32 bits.
pub(crate) fn unsigned(content: &[u8]) -> Result<u32, Malformed> {
    let (&first, _) = content.split_first().ok_or(Malformed)?;
    if first & 0x80 != 0 {
        return Err(Malformed);
    }
    let digits = content
        .iter()
        .skip_while(|byte| **byte == 0)
        .collect::<Vec<_>>();
    if digits.len() > 4 {
        return Err(Malformed);
    }
    Ok(digits
        .iter()
        .fold(0u32, |value, byte| (value << 8) | u32::from(**byte)))
}

/// An object identifier in its dotted form, as `2.5.4.3`, or `None` where
/// the content is not one.
pub(crate) fn oid_text(content: &[u8]) -> Option<String> {
    let mut arcs: Vec<u128> = Vec::new();
    let mut value: u128 = 0;
    let mut started = false;
    for byte in content {
        if !started && *byte == 0x80 {
            // A leading 0x80 pads a sub-identifier, which DER forbids.
            return None;
        }
        started = true;
        value = value.checked_mul(128)? | u128::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            arcs.push(value);
            value = 0;
            started = false;
        }
    }
    if started || arcs.is_empty() {
        return None;
    }
    let first = arcs[0];
    let (x, y) = match first {
        0..40 => (0, first),
        40..80 => (1, first - 40),
        _ => (2, first - 80),
    };
    let mut text = format!("{x}.{y}");
    for arc in &arcs[1..] {
        text.push('.');
        text.push_str(&arc.to_string());
    }
    Some(text)
}

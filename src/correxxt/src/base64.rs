//! Base64 byte packing shared by String, compiled program images and PEM.
//! Each caller retains its own lexical policy and allocation/refusal boundary.

/// RFC 2045's alphabet, which is the one with `+` and `/` rather than the
/// URL-safe pair: measured, `'-w=='~decodeBase64` is 93.962 and `'+w=='` is
/// not.
pub(crate) const BASE64: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The value `byte` stands for in [`BASE64`], or `None` if it stands for
/// nothing. Padding is handled by the decoders, not by digit conversion.
pub(crate) fn base64_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// A complete standard-alphabet encoding, without line breaks.
pub(crate) fn encode_base64_bytes(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    encode_base64_into(source, &mut out);
    out
}

/// How long [`encode_base64_bytes`]' answer for `length` bytes is.
pub(crate) fn encoded_base64_length(length: usize) -> usize {
    length.div_ceil(3) * 4
}

/// [`encode_base64_bytes`] appended to `out`, for a caller that reserved
/// [`encoded_base64_length`] bytes there already.
pub(crate) fn encode_base64_into(source: &[u8], out: &mut Vec<u8>) {
    out.reserve(encoded_base64_length(source.len()));
    for group in source.chunks(3) {
        let held = [
            group[0],
            group.get(1).copied().unwrap_or(0),
            group.get(2).copied().unwrap_or(0),
        ];
        out.push(BASE64[usize::from(held[0] >> 2)]);
        out.push(BASE64[usize::from(((held[0] & 0x03) << 4) | (held[1] >> 4))]);
        out.push(match group.len() {
            1 => b'=',
            _ => BASE64[usize::from(((held[1] & 0x0f) << 2) | (held[2] >> 6))],
        });
        out.push(match group.len() {
            3 => BASE64[usize::from(held[2] & 0x3f)],
            _ => b'=',
        });
    }
}

/// `String~decodeBase64`. `None` is
/// 93.962, which is the method's only refusal.
#[cfg(test)]
pub(crate) fn decode_base64_bytes(source: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    decode_base64_into(source, &mut out)?;
    Some(out)
}

/// The most bytes [`decode_base64_into`] appends for `length` bytes.
pub(crate) fn decoded_base64_room(length: usize) -> usize {
    length / 4 * 3
}

/// Decode one complete group, appending one, two or three bytes. The result
/// says whether padding ended the payload. Image text requires zero unused bits.
#[inline]
fn quartet<const CANONICAL: bool>(group: &[u8; 4], out: &mut Vec<u8>) -> Option<bool> {
    let a = base64_digit(group[0])?;
    let b = base64_digit(group[1])?;
    let first = (a << 2) | (b >> 4);
    if group[2] == b'=' {
        if group[3] != b'=' || (CANONICAL && b & 15 != 0) {
            return None;
        }
        out.push(first);
        return Some(true);
    }
    let c = base64_digit(group[2])?;
    let second = (b << 4) | (c >> 2);
    if group[3] == b'=' {
        if CANONICAL && c & 3 != 0 {
            return None;
        }
        out.extend_from_slice(&[first, second]);
        return Some(true);
    }
    let d = base64_digit(group[3])?;
    out.extend_from_slice(&[first, second, (c << 6) | d]);
    Some(false)
}

/// A contiguous sequence of complete groups. Returns whether its last group
/// carries padding, which must be last in this sequence and in the payload.
fn contiguous<const CANONICAL: bool>(text: &[u8], out: &mut Vec<u8>) -> Option<bool> {
    let (groups, tail) = text.as_chunks::<4>();
    if !tail.is_empty() {
        return None;
    }
    let mut padded = false;
    for group in groups {
        if padded {
            return None;
        }
        padded = quartet::<CANONICAL>(group, out)?;
    }
    Some(padded)
}

/// `String~decodeBase64` appended to `out`, for a caller that reserved
/// [`decoded_base64_room`] bytes there already. `None` is 93.962, which is the
/// method's only refusal. The contiguous String loop stays separate from the
/// wrapped decoder: the per-quartet last-group test avoids the latter
/// carrying padding state through its hot loop.
pub(crate) fn decode_base64_into(source: &[u8], out: &mut Vec<u8>) -> Option<()> {
    if !source.len().is_multiple_of(4) {
        return None;
    }
    let quartets = source.len() / 4;
    out.reserve(decoded_base64_room(source.len()));
    for (index, group) in source.as_chunks::<4>().0.iter().enumerate() {
        let last = index + 1 == quartets;
        let mut accumulated: u32 = 0;
        let mut taken: usize = 0;
        for (position, &byte) in group.iter().enumerate() {
            let Some(value) = base64_digit(byte) else {
                if byte == b'=' && last && (position == 3 || (position == 2 && group[3] == b'=')) {
                    break;
                }
                return None;
            };
            accumulated = (accumulated << 6) | u32::from(value);
            taken += 1;
        }
        // Left-align what was taken into the low three bytes, so the digits
        // sit where they would had the quartet been full.
        accumulated <<= 6 * (4 - taken);
        let bytes = accumulated.to_be_bytes();
        let emitted = taken.saturating_sub(1);
        out.extend_from_slice(&bytes[1..1 + emitted]);
    }
    Some(())
}

/// Compiled images allow CR and LF only between groups (including after
/// padding). A noncanonical padded group is refused.
pub(crate) fn decode_image(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(decoded_base64_room(text.len()));
    let mut padded = false;
    for line in text.split(|byte| matches!(byte, b'\n' | b'\r')) {
        if line.is_empty() {
            continue;
        }
        if padded {
            return None;
        }
        padded = contiguous::<true>(line, &mut out)?;
    }
    Some(out)
}

/// PEM allows blanks, tabs and line ends anywhere, including inside a group.
/// Count the compact input first so a whitespace-heavy input doesn't leave a
/// large unused output allocation. No compacted copy of the input is needed.
pub(crate) fn decode_pem(text: &[u8]) -> Option<Vec<u8>> {
    let compact = || {
        text.iter()
            .copied()
            .filter(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    };
    let length = compact().count();
    if !length.is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(decoded_base64_room(length));
    let mut digits = compact();
    let mut padded = false;
    for _ in 0..length / 4 {
        if padded {
            return None;
        }
        let group = [
            digits.next()?,
            digits.next()?,
            digits.next()?,
            digits.next()?,
        ];
        padded = quartet::<false>(&group, &mut out)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_image_requires_zero_pad_bits() {
        for i in 0u8..64 {
            let digit = BASE64[usize::from(i)];
            let one = [b'A', digit, b'=', b'='];
            let two = [b'A', b'A', digit, b'='];
            for (encoded, decoded, canonical) in [
                (one, vec![i >> 4], i & 15 == 0),
                (two, vec![0, i >> 2], i & 3 == 0),
            ] {
                assert_eq!(decode_base64_bytes(&encoded).as_ref(), Some(&decoded));
                assert_eq!(decode_pem(&encoded).as_ref(), Some(&decoded));
                assert_eq!(decode_image(&encoded), canonical.then_some(decoded));
            }
        }
    }

    #[test]
    fn whitespace_is_a_policy_not_an_alphabet_digit() {
        for (encoded, bytes) in [(&b"QUJDREU="[..], &b"ABCDE"[..]), (b"QQ==", b"A")] {
            for at in 0..=encoded.len() {
                for whitespace in [b' ', b'\t', b'\r', b'\n'] {
                    let mut text = encoded.to_vec();
                    text.insert(at, whitespace);
                    assert_eq!(decode_base64_bytes(&text), None);
                    assert_eq!(decode_pem(&text).as_deref(), Some(bytes));
                    let image_ok = at.is_multiple_of(4) && matches!(whitespace, b'\r' | b'\n');
                    assert_eq!(decode_image(&text).as_deref(), image_ok.then_some(bytes));
                }
            }
        }
        assert_eq!(decode_pem(b" \t\r\n").unwrap().capacity(), 0);
        for text in [&b"QQ==AAAA"[..], b"Q=Q=", b"Q===", b"QQ=", b"AAA-", b"AA_A"] {
            assert_eq!(decode_base64_bytes(text), None);
            assert_eq!(decode_image(text), None);
            assert_eq!(decode_pem(text), None);
        }
        assert_eq!(decode_pem(b"QQ= \n="), Some(vec![b'A']));
        assert_eq!(decode_image(b"QQ=\n="), None);
        assert_eq!(decode_pem(b"QQ==\nQQ=="), None);
        assert_eq!(decode_image(b"QQ==\nQQ=="), None);
    }
}

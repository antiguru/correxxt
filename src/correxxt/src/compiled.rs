//! The compiled program image `rexxc` writes: a `#!` line and a metadata header
//! layout, with this build's own magic number and format version, then the
//! SHA-256 digest of what follows, then the name of the routine the image
//! holds, as a 4-byte little-endian length and its bytes, then the checked
//! source, whose length the header gives. An image whose name and source do not
//! give the digest is refused (r[env.invocation.rexxc.damaged]), so a damaged
//! image does not run; bytes after the source are not read.
//! The digest is not keyed: it catches damage, and an image edited on purpose
//! can carry a digest of its own. No compatibility is promised between
//! versions of this crate.

use correxxt_inventory::errors::{E3_903, E3_905};
use correxxt_parse::{ProgramSource, RequiredLanguageLevel, SourceKind};
use sha2::{Digest, Sha256};

use crate::builtin::convert::{base64_digit, encode_base64_bytes};
use crate::error::Raised;

/// The courtesy line every image starts with.
const SHEBANG: &[u8] = b"#!/usr/bin/env rexx\n";

/// The `fileTag` the binary form carries, compared as `strcmp` does: up to
/// and including its terminator.
const TAG: &[u8] = b"/**/@REXX\0";

/// What the encoded form carries in place of the header.
const ENCODED_TAG: &[u8] = b"/**/@REXX@\n";

/// The second line an array of lines holds when it is an encoded image (the
/// encoded-image marker).
const ENCODED_LINE: &[u8] = b"/**/@REXX@";

/// `ProgramMetaData`'s 64-bit size, up to `imageData`.
const HEADER_BYTES: usize = 48;

/// Where the source length sits in the header.
const LENGTH_AT: usize = 40;

/// Where the required language level sits in the header.
const REQUIRED_LEVEL_AT: usize = 24;

/// The reference implementation's differs, so its validation refuses every
/// image this crate writes with 3.903 rather than reading the source as its own
/// flattened heap.
const MAGIC: u16 = 0x7273;

/// This crate's image format.
const FORMAT_VERSION: u16 = 3;

/// The width of the digest after the header.
const DIGEST_BYTES: usize = 32;

/// The width of the routine name's length.
const NAME_LENGTH_BYTES: usize = 4;

/// The base64 line length.
const CHUNK: usize = 72;

/// What a program file's bytes turn out to hold.
#[derive(Debug, PartialEq, Eq)]
pub enum Restore {
    /// Program source: after an optional `#!` line, neither tag.
    Source,
    /// An image this build writes: the source it holds and the name it
    /// gives that source's routine.
    Compiled { source: Vec<u8>, name: Vec<u8> },
    /// A header this build does not write, or a damaged image: 3.903.
    Rejected,
    /// The encoded tag over text the base64 decoder refuses: 3.905.
    Undecodable,
}

/// The number a header records for `level`: its discriminant, the release
/// as ooRexx numbers it.
fn level_code(level: RequiredLanguageLevel) -> u32 {
    match level {
        RequiredLanguageLevel::V6_05 => 60500,
        RequiredLanguageLevel::V6_06 => 60600,
        RequiredLanguageLevel::V6_07 => 60700,
    }
}

/// The header this build writes, up to its source length field.
fn header_prefix(level: RequiredLanguageLevel) -> [u8; LENGTH_AT] {
    let mut header = [0u8; LENGTH_AT];
    header[..TAG.len()].copy_from_slice(TAG);
    header[16..18].copy_from_slice(&MAGIC.to_le_bytes());
    header[18..20].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    // `wordSize`, then `bigEndian` left 0.
    header[20..22].copy_from_slice(&64u16.to_le_bytes());
    header[REQUIRED_LEVEL_AT..REQUIRED_LEVEL_AT + 4]
        .copy_from_slice(&level_code(level).to_le_bytes());
    header
}

/// The image of `source`, whose routine is called `name`: a translated
/// program's routine is named for the file it was read from and keeps that name
/// in the image. Binary, or with `encode` the encoded tag and the base64 of the
/// image in lines of `CHUNK` digits. # Panics If `name` is longer than a
/// `u32` counts.
pub fn write_image(source: &[u8], name: &[u8], encode: bool) -> Vec<u8> {
    let required_level = correxxt_parse::with_parser_stack(|| {
        correxxt_parse::program_from_with_language_level(ProgramSource::new(
            source.to_vec(),
            SourceKind::Program,
        ))
        .ok()
        .map(|(_, level)| level)
    });
    let level = match required_level {
        Ok(Some(level)) => level,
        // Direct callers have always been able to package arbitrary bytes.
        _ => RequiredLanguageLevel::V6_06,
    };
    write_image_for_level(source, name, encode, level)
}

pub(crate) fn write_image_for_level(
    source: &[u8],
    name: &[u8],
    encode: bool,
    level: RequiredLanguageLevel,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(NAME_LENGTH_BYTES + name.len() + source.len());
    let name_length = u32::try_from(name.len()).expect("a program name fits a u32");
    body.extend_from_slice(&name_length.to_le_bytes());
    body.extend_from_slice(name);
    body.extend_from_slice(source);
    let mut image = Vec::with_capacity(HEADER_BYTES + DIGEST_BYTES + body.len());
    image.extend_from_slice(&header_prefix(level));
    let length = u64::try_from(source.len()).expect("a source length fits a u64");
    image.extend_from_slice(&length.to_le_bytes());
    image.extend_from_slice(&Sha256::digest(&body));
    image.extend_from_slice(&body);
    let mut out = SHEBANG.to_vec();
    if encode {
        out.extend_from_slice(ENCODED_TAG);
        for line in encode_base64_bytes(&image).chunks(CHUNK) {
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    } else {
        out.extend_from_slice(&image);
    }
    out
}

/// What `bytes` hold, decided as `.Routine~new` decides it.
pub fn restore(bytes: &[u8]) -> Restore {
    let mut rest = bytes;
    if rest.starts_with(b"#!") {
        let Some(end) = rest.iter().position(|&byte| byte == b'\n') else {
            return Restore::Source;
        };
        rest = &rest[end + 1..];
    }
    if rest.starts_with(TAG) {
        return image_source(rest);
    }
    if rest.len() > ENCODED_TAG.len() && rest.starts_with(ENCODED_TAG) {
        return match decode(&rest[ENCODED_TAG.len()..]) {
            Some(image) => image_source(&image),
            None => Restore::Undecodable,
        };
    }
    Restore::Source
}

/// The source `text`, a program buffer's bytes, holds: its own, or the source
/// of the image it is. A damaged or foreign image raises 3.903 and
/// undecodable base64 3.905, naming `name`.
pub(crate) fn program_source(text: Vec<u8>, name: &[u8]) -> Result<ProgramSource, Raised> {
    match restore(&text) {
        Restore::Source => Ok(ProgramSource::new(text, SourceKind::Program)),
        image => restored(image, name),
    }
}

/// The source an array of lines holds when its second line is the encoded
/// tag, joined with line feeds and restored, or `None` where the lines are
/// source.
pub(crate) fn lines_source(lines: &[&[u8]], name: &[u8]) -> Option<Result<ProgramSource, Raised>> {
    if !encoded_lines(lines) {
        return None;
    }
    joined_source(lines, name)
}

/// Whether the second of `lines` is the encoded tag, which is what makes an
/// array of lines be restored.
pub(crate) fn encoded_lines(lines: &[&[u8]]) -> bool {
    lines.get(1) == Some(&ENCODED_LINE)
}

#[cold]
#[inline(never)]
fn joined_source(lines: &[&[u8]], name: &[u8]) -> Option<Result<ProgramSource, Raised>> {
    match restore(&lines.join(&b'\n')) {
        Restore::Source => None,
        image => Some(restored(image, name)),
    }
}

/// What a buffer that is not source restores to.
#[cold]
#[inline(never)]
fn restored(image: Restore, name: &[u8]) -> Result<ProgramSource, Raised> {
    match image {
        Restore::Compiled { source, name } => Ok(ProgramSource::compiled(source, name.into())),
        Restore::Rejected => Err(Raised::raise(E3_903, [name.to_vec()])),
        Restore::Undecodable => Err(Raised::raise(E3_905, [name.to_vec()])),
        Restore::Source => unreachable!("both callers answer source themselves"),
    }
}

/// The name and source behind a header this build writes, whose digest holds
/// for the name and source the header's length covers.
fn image_source(image: &[u8]) -> Restore {
    let Some((header, rest)) = image.split_at_checked(HEADER_BYTES) else {
        return Restore::Rejected;
    };
    let (prefix, length) = header.split_at(LENGTH_AT);
    let length = u64::from_le_bytes(length.try_into().expect("an 8-byte length field"));
    // The old writer always stored 6.06, including for programs using only
    // 6.05 features. Every level's header has the same layout and integrity
    // checks.
    if [
        RequiredLanguageLevel::V6_05,
        RequiredLanguageLevel::V6_06,
        RequiredLanguageLevel::V6_07,
    ]
    .into_iter()
    .all(|level| prefix != header_prefix(level))
    {
        return Restore::Rejected;
    }
    let Some((digest, rest)) = rest.split_at_checked(DIGEST_BYTES) else {
        return Restore::Rejected;
    };
    let Some((name_length, after)) = rest.split_at_checked(NAME_LENGTH_BYTES) else {
        return Restore::Rejected;
    };
    let name_length = u32::from_le_bytes(name_length.try_into().expect("a 4-byte length field"));
    // The image ends where its name and source do, as its header says: what
    // follows is not read (r[env.invocation.rexxc.damaged]).
    let (Ok(name_length), Ok(length)) = (usize::try_from(name_length), usize::try_from(length))
    else {
        return Restore::Rejected;
    };
    let Some(end) = name_length
        .checked_add(length)
        .filter(|end| *end <= after.len())
    else {
        return Restore::Rejected;
    };
    let (name, source) = after[..end].split_at(name_length);
    if Sha256::digest(&rest[..NAME_LENGTH_BYTES + end]).as_slice() != digest {
        return Restore::Rejected;
    }
    Restore::Compiled {
        source: source.to_vec(),
        name: name.to_vec(),
    }
}

/// Line ends only between quartets, `=` only in a quartet's last two digits,
/// and anything after the padding a line end. `None` is its refusal.
fn decode(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut digit = 0;
    let mut held = 0u8;
    let mut index = 0;
    let mut padded = false;
    while index < text.len() {
        let byte = text[index];
        index += 1;
        let Some(value) = base64_digit(byte) else {
            // The bits a padded group leaves over are zero in the one
            // spelling `rexxc` writes, so a changed pad digit is refused
            // rather than decoding as the bytes it stood for.
            match (byte, digit) {
                (b'=', 2) => {
                    if text.get(index) != Some(&b'=') || held != 0 {
                        return None;
                    }
                    index += 1;
                    padded = true;
                    break;
                }
                (b'=', 3) if held == 0 => {
                    padded = true;
                    break;
                }
                (b'\n' | b'\r', 0) => continue,
                _ => return None,
            }
        };
        match digit {
            0 => held = value << 2,
            1 => {
                out.push(held | value >> 4);
                held = value << 4;
            }
            2 => {
                out.push(held | value >> 2);
                held = value << 6;
            }
            _ => out.push(held | value),
        }
        digit = (digit + 1) % 4;
    }
    // Text that ends inside a group of four, with no `=` closing it, does not
    // decode whole.
    if !padded && digit != 0 {
        return None;
    }
    text[index..]
        .iter()
        .all(|byte| matches!(byte, b'\n' | b'\r'))
        .then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use RequiredLanguageLevel::{V6_05, V6_06, V6_07};

    const SOURCE: &[u8] = b"say 'hello'\n::routine r\nreturn 1\n";

    const NAME: &[u8] = b"/d/p.rex";

    fn compiled(source: &[u8], name: &[u8]) -> Restore {
        Restore::Compiled {
            source: source.to_vec(),
            name: name.to_vec(),
        }
    }

    #[test]
    fn both_forms_round_trip() {
        for encode in [false, true] {
            // Every level restores; images made before the level was
            // inferred all stored 6.06.
            for level in [V6_05, V6_06, V6_07] {
                let image = write_image_for_level(SOURCE, NAME, encode, level);
                assert!(image.starts_with(b"#!/usr/bin/env rexx\n/**/@REXX"));
                assert_eq!(restore(&image), compiled(SOURCE, NAME));
            }
        }
        assert_eq!(
            restore(&write_image_for_level(b"", b"", true, V6_05)),
            compiled(b"", b"")
        );
    }

    #[test]
    fn the_binary_form_is_the_oracle_layout() {
        let image = write_image(SOURCE, NAME, false);
        let level_at = SHEBANG.len() + REQUIRED_LEVEL_AT;
        assert_eq!(&image[level_at..level_at + 4], &60500u32.to_le_bytes());
        let digest_at = SHEBANG.len() + HEADER_BYTES;
        let name_at = digest_at + DIGEST_BYTES + NAME_LENGTH_BYTES;
        assert_eq!(image.len(), name_at + NAME.len() + SOURCE.len());
        assert_eq!(
            &image[digest_at..digest_at + DIGEST_BYTES],
            Sha256::digest(&image[digest_at + DIGEST_BYTES..]).as_slice()
        );
        assert_eq!(&image[20..36], b"/**/@REXX\0\0\0\0\0\0\0");
        assert_ne!(u16::from_le_bytes([image[36], image[37]]), 11111);
        assert_eq!(&image[name_at - NAME_LENGTH_BYTES..name_at], &[8, 0, 0, 0]);
        assert_eq!(&image[name_at..name_at + NAME.len()], NAME);
        assert_eq!(&image[name_at + NAME.len()..], SOURCE);
    }

    #[test]
    fn the_encoded_form_has_full_lines_and_ends_in_a_line_end() {
        let image = write_image_for_level(&[b'x'; 500], NAME, true, V6_05);
        let body = &image[SHEBANG.len() + ENCODED_TAG.len()..];
        let lines: Vec<&[u8]> = body.split(|&byte| byte == b'\n').collect();
        assert_eq!(lines.last(), Some(&&b""[..]));
        let lines = &lines[..lines.len() - 1];
        assert!(
            lines[..lines.len() - 1]
                .iter()
                .all(|line| line.len() == CHUNK)
        );
        assert!(lines[lines.len() - 1].len() <= CHUNK);
    }

    #[test]
    fn a_foreign_or_damaged_header_is_rejected() {
        let image = write_image_for_level(SOURCE, NAME, false, V6_05);
        let mut oracle = image.clone();
        oracle[36..38].copy_from_slice(&11111u16.to_le_bytes());
        let mut version = image.clone();
        version[38] = version[38].wrapping_add(1);
        let mut language_level = image.clone();
        let level_at = SHEBANG.len() + REQUIRED_LEVEL_AT;
        language_level[level_at..level_at + 4].copy_from_slice(&60800u32.to_le_bytes());
        let mut past = image.clone();
        past[SHEBANG.len() + LENGTH_AT] += 1;
        let mut short = image.clone();
        short[SHEBANG.len() + LENGTH_AT] -= 1;
        let name_length = SHEBANG.len() + HEADER_BYTES + DIGEST_BYTES;
        let mut long_name = image.clone();
        long_name[name_length] += 1;
        let mut short_name = image.clone();
        short_name[name_length] -= 1;
        let mut huge_name = image.clone();
        huge_name[name_length + 3] = 0xff;
        for damaged in [
            oracle,
            version,
            language_level,
            past,
            short,
            long_name,
            short_name,
            huge_name,
        ] {
            assert_eq!(restore(&damaged), Restore::Rejected);
        }
        for cut in [
            SHEBANG.len() + 10,
            SHEBANG.len() + 30,
            SHEBANG.len() + HEADER_BYTES + 2,
            SHEBANG.len() + HEADER_BYTES + DIGEST_BYTES + 2,
            SHEBANG.len() + HEADER_BYTES + DIGEST_BYTES + NAME_LENGTH_BYTES + 3,
            image.len() - 1,
        ] {
            assert_eq!(restore(&image[..cut]), Restore::Rejected, "cut at {cut}");
        }
        let encoded = write_image_for_level(SOURCE, NAME, true, V6_05);
        let mut foreign = b"#!/usr/bin/env rexx\n/**/@REXX@\n".to_vec();
        foreign.extend_from_slice(b"QUJD\n");
        assert_eq!(restore(&foreign), Restore::Rejected);
        assert!(matches!(restore(&encoded), Restore::Compiled { .. }));
    }

    // spec: env.invocation.rexxc.damaged
    /// Any one byte changed after the header, in the digest, the name or the
    /// source, is refused, in either form.
    #[test]
    fn a_changed_byte_after_the_header_is_rejected() {
        let image = write_image_for_level(SOURCE, NAME, false, V6_05);
        for at in SHEBANG.len() + HEADER_BYTES..image.len() {
            for flip in [0x01, 0x80] {
                let mut changed = image.clone();
                changed[at] ^= flip;
                assert_eq!(
                    restore(&changed),
                    Restore::Rejected,
                    "byte {at} ^ {flip:#x}"
                );
            }
        }
        let mut decoded = image[SHEBANG.len()..].to_vec();
        let last = decoded.len() - 1;
        decoded[last] ^= 0x01;
        let mut encoded = SHEBANG.to_vec();
        encoded.extend_from_slice(ENCODED_TAG);
        for line in encode_base64_bytes(&decoded).chunks(CHUNK) {
            encoded.extend_from_slice(line);
            encoded.push(b'\n');
        }
        assert_eq!(restore(&encoded), Restore::Rejected);
    }

    // spec: env.invocation.rexxc.damaged
    /// Bytes after the end of an image are not read: the image restores to
    /// what it holds without them, in the binary form and, once decoded, in
    /// the encoded one.
    #[test]
    fn bytes_after_the_end_of_an_image_are_not_read() {
        let image = write_image_for_level(SOURCE, NAME, false, V6_05);
        let held = restore(&image);
        assert_eq!(held, compiled(SOURCE, NAME));
        for trailing in [&b"x"[..], b"\n", b"\0\0", &[b'z'; 100]] {
            let mut longer = image.clone();
            longer.extend_from_slice(trailing);
            assert_eq!(restore(&longer), held, "{trailing:?}");
            let mut decoded = image[SHEBANG.len()..].to_vec();
            decoded.extend_from_slice(trailing);
            let mut encoded = SHEBANG.to_vec();
            encoded.extend_from_slice(ENCODED_TAG);
            for line in encode_base64_bytes(&decoded).chunks(CHUNK) {
                encoded.extend_from_slice(line);
                encoded.push(b'\n');
            }
            assert_eq!(restore(&encoded), held, "encoded {trailing:?}");
        }
    }

    #[test]
    fn broken_base64_is_undecodable() {
        let encoded = write_image_for_level(SOURCE, NAME, true, V6_05);
        let at = SHEBANG.len() + ENCODED_TAG.len() + 5;
        let mut broken = encoded.clone();
        broken[at] = b'!';
        assert_eq!(restore(&broken), Restore::Undecodable);
        // Each of these is 3.905.
        assert_eq!(restore(b"/**/@REXX@\nsay 1\n"), Restore::Undecodable);
        assert_eq!(
            restore(b"#!/usr/bin/env rexx\n/**/@REXX@\n!!!!\n"),
            Restore::Undecodable
        );
        // A line end inside a quartet.
        let mut split = encoded.clone();
        split.insert(at, b'\n');
        assert_eq!(restore(&split), Restore::Undecodable);
    }

    // spec: env.invocation.rexxc.damaged
    /// Base64 text that does not decode whole: a final group of fewer than
    /// four digits with no `=` to close it, and a padded group whose leftover
    /// bits are not zero, which another digit would also have decoded to.
    #[test]
    fn base64_that_ends_inside_a_group_or_carries_pad_bits_is_refused() {
        assert_eq!(decode(b"QUJD"), Some(b"ABC".to_vec()));
        assert_eq!(decode(b"QUI="), Some(b"AB".to_vec()));
        assert_eq!(decode(b"QQ=="), Some(b"A".to_vec()));
        for text in [&b"QUJ"[..], b"Q", b"QUJDQ", b"QUJDQU", b"QR==", b"QUJ="] {
            assert_eq!(decode(text), None, "{}", String::from_utf8_lossy(text));
        }
        // An image whose closing padding is dropped, which decoded to the same
        // bytes before the final group was required to be whole.
        let mut source = SOURCE.to_vec();
        let encoded = loop {
            let encoded = write_image_for_level(&source, NAME, true, V6_05);
            if encoded.ends_with(b"=\n") {
                break encoded;
            }
            source.push(b' ');
        };
        let mut unpadded = encoded.clone();
        while matches!(unpadded.last(), Some(b'=' | b'\n')) {
            unpadded.pop();
        }
        assert_ne!(restore(&encoded), Restore::Undecodable);
        assert_eq!(restore(&unpadded), Restore::Undecodable);
    }

    #[test]
    fn source_that_merely_starts_like_a_tag_is_source() {
        // Both are parsed, 13.1 on the `@`.
        assert_eq!(restore(b"/**/@REXX say 1\n"), Restore::Source);
        assert_eq!(restore(b"#!/x\n/**/@REXX say 1\n"), Restore::Source);
        assert_eq!(restore(b"#!/usr/bin/env rexx"), Restore::Source);
        assert_eq!(restore(b"/**/@REXX"), Restore::Source);
        assert_eq!(restore(SOURCE), Restore::Source);
    }

    #[test]
    fn the_decoder_follows_the_oracle_rules() {
        assert_eq!(decode(b"QUJD\nREVG\r\n"), Some(b"ABCDEF".to_vec()));
        assert_eq!(decode(b"QQ==\n"), Some(b"A".to_vec()));
        assert_eq!(decode(b"QUI=\n\n"), Some(b"AB".to_vec()));
        assert_eq!(decode(b"QQ=x"), None);
        assert_eq!(decode(b"QQ==x"), None);
        assert_eq!(decode(b"Q==="), None);
        assert_eq!(decode(b"QU\nJD"), None);
        assert_eq!(decode(b""), Some(Vec::new()));
    }

    #[test]
    fn a_restored_source_is_not_traceable() {
        let source = program_source(write_image_for_level(SOURCE, NAME, false, V6_05), b"p")
            .expect("restored");
        assert!(!source.is_traceable());
        assert_eq!(source.image_name(), Some(NAME));
        assert_eq!(source.line(1), Some(&b"say 'hello'"[..]));
        let plain = program_source(SOURCE.to_vec(), b"p").expect("source");
        assert!(plain.is_traceable());
        assert_eq!(plain.image_name(), None);
        let refused = program_source(b"/**/@REXX@\n!!!!\n".to_vec(), b"p").err();
        assert_eq!(
            refused.map(|raised| (raised.number, raised.sub)),
            Some((3, 905))
        );
    }

    #[test]
    fn only_lines_whose_second_is_the_encoded_tag_are_restored() {
        let image = write_image_for_level(SOURCE, NAME, true, V6_05);
        let lines: Vec<&[u8]> = image.split(|&byte| byte == b'\n').collect();
        let restored = lines_source(&lines, b"p")
            .expect("an image")
            .expect("restored");
        assert!(!restored.is_traceable());
        assert!(lines_source(&[b"say 1".as_slice(), b"say 2"], b"p").is_none());
        // The tag as the second line of what is not an image: source.
        assert!(lines_source(&[b"say 1".as_slice(), ENCODED_LINE, b"QUJD"], b"p").is_none());
        let refused = lines_source(&[b"#!x".as_slice(), ENCODED_LINE, b"QUJD"], b"p")
            .expect("an image")
            .err();
        assert_eq!(
            refused.map(|raised| (raised.number, raised.sub)),
            Some((3, 903))
        );
    }
}

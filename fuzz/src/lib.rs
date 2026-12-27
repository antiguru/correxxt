//! Bounded, non-executing exercises of the program readers. The fuzz targets
//! and their fixed-seed smoke tests use the same functions.

mod bytes;
mod interpret;
mod number;
mod run;
mod template;

pub use interpret::exercise_interpret;
pub use number::exercise_number;
pub use template::exercise_template;

use correxxt::compiled::{Restore, restore, write_image};
use correxxt_parse::{
    ProgramSource, parse_program, program_from, program_from_image, program_image,
};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

/// Check the parser's own arena invariants as well as the absence of panics.
pub fn exercise_parser(data: &[u8]) {
    match parse_program(data.to_vec()) {
        Ok(program) => program
            .check()
            .expect("the parser builds a consistent arena"),
        Err(error) => assert_ne!(error.code(), 0, "a refusal has an error code"),
    }
}

const TEXT: &[u8] = include_bytes!("../seeds/parser/bodies.rex");

static PARSED: LazyLock<Vec<u8>> =
    LazyLock::new(|| program_image(&parse_program(TEXT.to_vec()).expect("the seed parses")));

// Each three-byte command changes a byte of an otherwise valid image. Offsets
// are relative to its current size, so even short fuzz inputs reach deep fields.
fn edited(seed: &[u8], commands: &[u8]) -> Vec<u8> {
    let mut image = seed.to_vec();
    for edit in commands.chunks_exact(3) {
        let at = usize::from(u16::from_le_bytes([edit[0], edit[1]])) % image.len();
        image[at] ^= edit[2];
    }
    image
}

/// The parsed-program image has a text fingerprint: raw fuzz inputs almost
/// always miss it. Also mutate a fresh valid image, including its body and
/// symbol/arena metadata, or cut a valid image at a selected boundary.
pub fn exercise_parsed_image(data: &[u8]) {
    let (mode, rest) = data.split_first().unwrap_or((&0, &[]));
    let image = match mode % 3 {
        0 => rest.to_vec(),
        1 => edited(&PARSED, rest),
        _ => {
            let cut = rest.first_chunk::<2>().copied().unwrap_or_default();
            let cut = usize::from(u16::from_le_bytes(cut)) % (PARSED.len() + 1);
            PARSED[..cut].to_vec()
        }
    };
    if let Some(program) = program_from_image(&image, TEXT) {
        program
            .check()
            .expect("the checked reader accepts only consistent arenas");
    }
}

const NAME: &[u8] = b"seed.rex";
static BINARY: LazyLock<Vec<u8>> = LazyLock::new(|| write_image(TEXT, NAME, false));
static ENCODED: LazyLock<Vec<u8>> = LazyLock::new(|| write_image(TEXT, NAME, true));

// The length fields and digest belong to rexxc's documented binary layout,
// not the parser's internal RXPARSED format. Repairing the body digest reaches
// the length checks even if the body was deliberately damaged.
const DIGEST_AT: usize = b"#!/usr/bin/env rexx\n".len() + 48;
const BODY_AT: usize = DIGEST_AT + 32;

fn repair_digest(image: &mut [u8]) {
    let digest = Sha256::digest(&image[BODY_AT..]);
    image[DIGEST_AT..BODY_AT].copy_from_slice(&digest);
}

fn compiled_input(data: &[u8]) -> Vec<u8> {
    let (mode, rest) = data.split_first().unwrap_or((&0, &[]));
    match mode % 7 {
        0 => rest.to_vec(),
        1 => [b"/**/@REXX\0".as_slice(), rest].concat(),
        2 => [b"/**/@REXX@\n".as_slice(), rest].concat(),
        3 => edited(&BINARY, rest),
        4 => edited(&ENCODED, rest),
        5 => {
            let mut image = edited(&BINARY, rest);
            repair_digest(&mut image);
            image
        }
        _ => {
            let cut = rest.first_chunk::<2>().copied().unwrap_or_default();
            let cut = usize::from(u16::from_le_bytes(cut)) % (BINARY.len() + 1);
            BINARY[..cut].to_vec()
        }
    }
}

/// Read rexxc's externally supplied binary or base64 image. A hostile image
/// can carry its own digest. If the decoder accepts it, parse as compiled
/// source just as the interpreter does, but do not execute any Rexx code.
pub fn exercise_compiled_image(data: &[u8]) {
    if let Restore::Compiled { source, name } = restore(&compiled_input(data)) {
        if let Ok(program) = program_from(ProgramSource::compiled(source, name.into())) {
            program
                .check()
                .expect("restored and parsed source has a consistent arena");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_seeds_reach_the_image_readers() {
        assert!(program_from_image(&PARSED, TEXT).is_some());
        // The raw and incomplete-image arms are not accepted.
        assert!(program_from_image(&[], TEXT).is_none());
        exercise_parsed_image(&[1]);
        let last = u16::try_from(PARSED.len() - 1).unwrap().to_le_bytes();
        assert_ne!(edited(&PARSED, &[last[0], last[1], 0xff]), *PARSED);
        exercise_parsed_image(&[1, last[0], last[1], 0xff]);
        exercise_parsed_image(&[2, 0, 0]);
        exercise_parser(TEXT);
        exercise_parser(b"if (");
        exercise_parser(b"\xff\0");
        for mode in 3..=5 {
            let image = compiled_input(&[mode]);
            assert_eq!(
                restore(&image),
                Restore::Compiled {
                    source: TEXT.to_vec(),
                    name: NAME.to_vec(),
                }
            );
            exercise_compiled_image(&[mode]);
        }
        // Malformed base64 reaches the decoder; a forged name length reaches
        // the body reader because the digest is regenerated.
        assert_eq!(restore(&compiled_input(b"\x02!")), Restore::Undecodable);
        let [low, high] = u16::try_from(BODY_AT + 3).unwrap().to_le_bytes();
        let image = compiled_input(&[5, low, high, 0xff]);
        assert_eq!(
            &image[DIGEST_AT..BODY_AT],
            Sha256::digest(&image[BODY_AT..]).as_slice()
        );
        assert_eq!(restore(&image), Restore::Rejected);
        exercise_compiled_image(&[5, low, high, 0xff]);
        assert_eq!(restore(&compiled_input(&[6, 0, 0])), Restore::Source);
        exercise_compiled_image(&[6, 0, 0]);
    }
}

//! The digits of hexadecimal and binary strings.

use correxxt_inventory::errors;

use crate::character::is_blank;
use crate::error::ParseError;

/// What the suffix of a string makes of it.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Radix {
    /// lex.literals.hex
    Hexadecimal,
    /// lex.literals.bin
    Binary,
}

impl Radix {
    /// The radix that `suffix` names, in either case.
    pub(crate) fn of_suffix(suffix: u8) -> Option<Self> {
        match suffix {
            b'x' | b'X' => Some(Radix::Hexadecimal),
            b'b' | b'B' => Some(Radix::Binary),
            _ => None,
        }
    }

    /// How many digits spell one character.
    fn digits_per_character(self) -> usize {
        match self {
            Radix::Hexadecimal => 2,
            Radix::Binary => 8,
        }
    }

    /// How many bits of a character one digit gives.
    fn digit_bits(self) -> u32 {
        match self {
            Radix::Hexadecimal => 4,
            Radix::Binary => 1,
        }
    }

    /// What the number of digits in every group after the first is a multiple of.
    fn group_size(self) -> usize {
        match self {
            Radix::Hexadecimal => 2,
            Radix::Binary => 4,
        }
    }

    /// The value of `byte` as a digit.
    fn digit(self, byte: u8) -> Option<u8> {
        match (self, byte) {
            (_, b'0' | b'1') => Some(byte - b'0'),
            (Radix::Hexadecimal, b'2'..=b'9') => Some(byte - b'0'),
            (Radix::Hexadecimal, b'a'..=b'f') => Some(byte - b'a' + 10),
            (Radix::Hexadecimal, b'A'..=b'F') => Some(byte - b'A' + 10),
            _ => None,
        }
    }
}

/// The value of a string of `radix` with `digits`, all that stands between the quote
/// marks as it is written (lex.literals.digit.quote). An error has no range yet.
///
/// The faults are looked for in the order of lex.literals.digit.order.
pub(crate) fn decode(radix: Radix, digits: &[u8]) -> Result<Vec<u8>, ParseError> {
    let starts_blank = digits.first().copied().is_some_and(is_blank);
    let ends_blank = digits.last().copied().is_some_and(is_blank);

    if ends_blank {
        return Err(outer_blank(radix, digits.len()));
    }
    // Before a blank at the start stands an empty group, and the one after the blank is
    // as free in its size as a first one. Blanks in a row have empty groups between them.
    let any_size = if starts_blank { 2 } else { 1 };
    let mut sized_groups = digits.split(|&byte| is_blank(byte)).skip(any_size);
    if sized_groups.any(|group| group.len() % radix.group_size() != 0) {
        let message = match radix {
            Radix::Hexadecimal => errors::E15_5,
            Radix::Binary => errors::E15_6,
        };
        return Err(ParseError::raise(message, 0, []));
    }
    if starts_blank {
        return Err(outer_blank(radix, 1));
    }
    let digits = || digits.iter().copied().filter(|&byte| !is_blank(byte));
    if let Some(wrong) = digits().find(|&byte| radix.digit(byte).is_none()) {
        let message = match radix {
            Radix::Hexadecimal => errors::E15_3,
            Radix::Binary => errors::E15_4,
        };
        return Err(ParseError::raise(message, 0, [vec![wrong]]));
    }

    let per_character = radix.digits_per_character();
    // The first character takes the digits that are over, as if zeros stood before them.
    let mut missing = match digits().count() % per_character {
        0 => per_character,
        part => part,
    };
    let mut value = Vec::new();
    let mut character = 0;
    for digit in digits().filter_map(|byte| radix.digit(byte)) {
        character = character << radix.digit_bits() | digit;
        missing -= 1;
        if missing == 0 {
            value.push(character);
            character = 0;
            missing = per_character;
        }
    }
    Ok(value)
}

/// The fault of a blank at the start or the end of a string of `radix`, which is
/// character number `position` of its digits, from 1 (lex.literals.hex.blank,
/// lex.literals.bin.blank).
fn outer_blank(radix: Radix, position: usize) -> ParseError {
    let message = match radix {
        Radix::Hexadecimal => errors::E15_1,
        Radix::Binary => errors::E15_2,
    };
    ParseError::raise(message, 0, [position.to_string().into_bytes()])
}

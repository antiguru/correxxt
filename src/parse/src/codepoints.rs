//! Codepoint strings such as `"1F3B7"U`, an experimental feature
//! (exp.unicode-literals.value).

use correxxt_inventory::errors;

use crate::character::is_blank;
use crate::error::ParseError;
use crate::symbols::SymbolTable;
use crate::tokens::Tokens;

/// The most digits that a codepoint may have (exp.unicode-literals.range).
const LONGEST_GROUP: usize = 6;

/// Makes one string of every string in `tokens` that a `U` follows as its suffix.
/// `symbols` is the table that the text was scanned with.
pub(crate) fn replace(tokens: &mut Tokens<'_>, symbols: &mut SymbolTable) {
    let u = symbols.intern("U");
    tokens.replace_suffixed(|string, text, after| {
        // A comment keeps the two apart (exp.unicode-literals.suffix).
        if after.is_symbol(u) && string.end() == after.start() {
            decode(text).map(Some)
        } else {
            Ok(None)
        }
    });
}

/// The value of a codepoint string with `text` between its quote marks. An error has no
/// range yet.
fn decode(text: &[u8]) -> Result<Vec<u8>, ParseError> {
    // exp.unicode-literals.blank
    let blank = match text {
        [first, ..] if is_blank(*first) => Some(1),
        [.., last] if is_blank(*last) => Some(text.len()),
        _ => None,
    };
    if let Some(position) = blank {
        let position = position.to_string().into_bytes();
        return Err(ParseError::raise(errors::E15_1, 0, [position]));
    }
    let is_digit = |byte: u8| byte.is_ascii_hexdigit() || is_blank(byte);
    if let Some(&wrong) = text.iter().find(|&&byte| !is_digit(byte)) {
        return Err(ParseError::raise(errors::E15_3, 0, [vec![wrong]]));
    }
    text.split(|&byte| is_blank(byte))
        .filter(|group| !group.is_empty())
        .map(|group| codepoint(group).ok_or_else(|| ParseError::raise(errors::E15_0, 0, [])))
        .collect::<Result<String, _>>()
        .map(String::into_bytes)
}

/// The character whose codepoint `digits` spell, hexadecimal digits all of them.
fn codepoint(digits: &[u8]) -> Option<char> {
    if digits.len() > LONGEST_GROUP {
        return None;
    }
    let digits = str::from_utf8(digits).ok()?;
    char::from_u32(u32::from_str_radix(digits, 16).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> (u16, u16, Vec<Vec<u8>>) {
        let error = decode(text.as_bytes()).expect_err(text);
        (error.code(), error.sub(), error.inserts().to_vec())
    }

    #[test]
    fn each_group_is_one_codepoint_in_utf_8() {
        for (text, value) in [
            ("", ""),
            ("41", "A"),
            ("000041", "A"),
            ("41 \t E4  1F3B7", "A\u{E4}\u{1F3B7}"),
            ("D7FF e000 10ffff", "\u{D7FF}\u{E000}\u{10FFFF}"),
        ] {
            assert_eq!(decode(text.as_bytes()), Ok(value.into()), "{text}");
        }
    }

    #[test]
    fn a_blank_at_an_edge_comes_before_a_wrong_digit() {
        assert_eq!(code(" 4G"), (15, 1, vec![b"1".to_vec()]));
        assert_eq!(code("4G\t"), (15, 1, vec![b"3".to_vec()]));
        assert_eq!(code("  "), (15, 1, vec![b"1".to_vec()]));
        assert_eq!(code("41 4G"), (15, 3, vec![b"G".to_vec()]));
        assert_eq!(code("+41"), (15, 3, vec![b"+".to_vec()]));
    }

    #[test]
    fn a_group_that_is_too_long_or_no_character_has_no_subcode() {
        for text in ["0000041", "110000", "D800", "DFFF", "41 110000"] {
            assert_eq!(code(text), (15, 0, vec![]), "{text}");
        }
    }
}

//! What each byte of a text starts outside strings and comments, and the tokens of
//! several characters.

use crate::operator::Operator;
use crate::token::TokenKind;

/// What a byte is outside strings and comments (lex.characters.set).
#[derive(Copy, Clone)]
pub(crate) enum Class {
    /// The blank and the tab (lex.characters.blank).
    Blank,
    /// The characters of lex.symbols.chars.
    Symbol,
    /// Either quote mark.
    Quote,
    /// The semicolon.
    Semicolon,
    /// A character that is a token, or the start of one of several characters.
    Token(TokenKind),
    /// A byte outside the character set.
    Foreign,
}

/// The class of `byte`.
pub(crate) fn class(byte: u8) -> Class {
    static CLASSES: [Class; 256] = {
        let mut classes = [Class::Foreign; 256];
        let mut byte = 0;
        while byte < 128 {
            classes[byte] = ascii_class(byte.to_le_bytes()[0]);
            byte += 1;
        }
        // The other bytes that stand for `\` (lex.characters.not).
        classes[0xAA] = Class::Token(TokenKind::Operator(Operator::Backslash));
        classes[0xAC] = Class::Token(TokenKind::Operator(Operator::Backslash));
        classes
    };
    CLASSES[usize::from(byte)]
}

const fn ascii_class(byte: u8) -> Class {
    let kind = match byte {
        b' ' | b'\t' => return Class::Blank,
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'!' | b'?' | b'_' => {
            return Class::Symbol;
        }
        b'\'' | b'"' => return Class::Quote,
        b';' => return Class::Semicolon,
        b'+' => TokenKind::Operator(Operator::Plus),
        b'-' => TokenKind::Operator(Operator::Subtract),
        b'*' => TokenKind::Operator(Operator::Multiply),
        b'/' => TokenKind::Operator(Operator::Divide),
        b'%' => TokenKind::Operator(Operator::IntDiv),
        b'=' => TokenKind::Operator(Operator::Equal),
        b'>' => TokenKind::Operator(Operator::GreaterThan),
        b'<' => TokenKind::Operator(Operator::LessThan),
        b'&' => TokenKind::Operator(Operator::And),
        b'|' => TokenKind::Operator(Operator::Or),
        b'\\' => TokenKind::Operator(Operator::Backslash),
        b'(' => TokenKind::LeftParenthesis,
        b')' => TokenKind::RightParenthesis,
        b'[' => TokenKind::LeftBracket,
        b']' => TokenKind::RightBracket,
        b',' => TokenKind::Comma,
        b':' => TokenKind::Colon,
        b'~' => TokenKind::Tilde,
        _ => return Class::Foreign,
    };
    Class::Token(kind)
}

/// Whether `byte` may stand in a symbol (lex.symbols.chars).
pub(crate) fn is_symbol_character(byte: u8) -> bool {
    matches!(class(byte), Class::Symbol)
}

/// Whether `byte` separates tokens, or the digits of a hexadecimal or a binary string.
pub(crate) fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// The token that `kind` and the character `byte` after it form together, if they form
/// one.
///
/// Whatever is left of a token of several characters without its last character is a
/// token too. So taking characters as long as this has an answer finds the longest
/// one, as lex.operators.longest asks.
pub(crate) fn extended(kind: TokenKind, byte: u8) -> Option<TokenKind> {
    use Operator::*;
    let operator = match (kind, byte) {
        (TokenKind::Colon, b':') => return Some(TokenKind::DoubleColon),
        (TokenKind::Tilde, b'~') => return Some(TokenKind::DoubleTilde),
        (TokenKind::Operator(operator), _) => operator,
        _ => return None,
    };
    let longer = match (operator, byte) {
        (Divide, b'/') => Remainder,
        (Multiply, b'*') => Power,
        (Or, b'|') => Concatenate,
        (And, b'&') => Xor,
        (Equal, b'=') => StrictEqual,
        (Backslash, b'=') => BackslashEqual,
        (Backslash, b'>') => BackslashGreaterThan,
        (Backslash, b'<') => BackslashLessThan,
        (BackslashEqual, b'=') => StrictBackslashEqual,
        (BackslashGreaterThan, b'>') => StrictBackslashGreaterThan,
        (BackslashLessThan, b'<') => StrictBackslashLessThan,
        (GreaterThan, b'=') => GreaterThanEqual,
        (GreaterThan, b'<') => GreaterThanLessThan,
        (GreaterThan, b'>') => StrictGreaterThan,
        (LessThan, b'=') => LessThanEqual,
        (LessThan, b'>') => LessThanGreaterThan,
        (LessThan, b'<') => StrictLessThan,
        (StrictGreaterThan, b'=') => StrictGreaterThanEqual,
        (StrictLessThan, b'=') => StrictLessThanEqual,
        // lex.clauses.assignment.op
        (
            Plus | Subtract | Multiply | Divide | IntDiv | Remainder | Power | Concatenate | And
            | Or | Xor,
            b'=',
        ) => return Some(TokenKind::Assignment(operator)),
        _ => return None,
    };
    Some(TokenKind::Operator(longer))
}

/// Whether any character forms a longer token with `kind`.
pub(crate) fn can_be_extended(kind: TokenKind) -> bool {
    b"/*|&=<>:~"
        .iter()
        .any(|&byte| extended(kind, byte).is_some())
}

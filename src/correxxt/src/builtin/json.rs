//! The native of the shipped `json.cls`: the reading of a JSON text, on the
//! `json-event-parser` crate, as `spec/src/packages/json.md` specifies it.
//!
//! The crate reads UTF-8 and answers characters; a Rexx string is bytes in no
//! declared encoding. So each byte of 80 to FF goes in as the character of
//! that number and comes back out as the byte. An escape `\uXXXX` whose
//! character is no single byte stays as it is written in the text
//! (`r[pkg.json.read.escapes]`): its backslash goes in escaped.

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;
use json_event_parser::{JsonEvent, LowLevelJsonParser, LowLevelJsonParserResult};

use super::rxmath::{check_arity, required};
use crate::{Failure, Interp};

/// `JsonEvents(text)`: the events of the text, one string each, in an array:
/// `[`, `]`, `{` and `}` for the start and end of an array and an object,
/// `t`, `f` and `n` for true, false and null, and `"`, `:` and `#` with the
/// characters of a string, a member's name and a number after them.
///
/// For a text that is no JSON, a string: the number of bytes before the fault,
/// a blank and what is wrong. The caller, `json.cls`, raises the error.
pub(crate) fn events(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let value = required(args, 1)?;
    let text = interp.string_value_text(value)?;
    match read(&text) {
        Ok(events) => {
            let frame = interp.roots.activity_mut().push_frame();
            let mut slots = Vec::with_capacity(events.len());
            for event in &events {
                let event = interp.text(event);
                interp.roots.activity_mut().push_temp(event);
                slots.push(Some(event));
            }
            let array = interp.new_array(&slots);
            interp.roots.activity_mut().pop_frame(frame);
            Ok(array)
        }
        Err(Fault { before, what }) => {
            let mut answer = format!("{before} ").into_bytes();
            answer.extend(what);
            Ok(interp.text(&answer))
        }
    }
}

/// Why a text is no JSON.
#[derive(Debug, PartialEq, Eq)]
struct Fault {
    /// How many bytes of the text come before the fault.
    before: usize,
    what: Vec<u8>,
}

/// The events of `text`, as [`events`] answers them.
fn read(text: &[u8]) -> Result<Vec<Vec<u8>>, Fault> {
    let input: String = pieces(text).map(|(_, piece)| piece).collect();
    // The text bounds the depth: an open array or object takes a byte of it.
    let mut parser = LowLevelJsonParser::new().with_max_stack_size(usize::MAX);
    let mut rest = input.as_bytes();
    let mut events = Vec::new();
    loop {
        let LowLevelJsonParserResult {
            event,
            consumed_bytes,
        } = parser.parse_next(rest, true);
        rest = &rest[consumed_bytes..];
        let event = match event {
            None => return Ok(events),
            Some(Ok(event)) => event,
            Some(Err(error)) => {
                let at = usize::try_from(error.location().start.offset).unwrap_or(usize::MAX);
                let before = original(text, at);
                return Err(Fault {
                    before,
                    what: bytes(&message(error.message(), text.get(before).copied())),
                });
            }
        };
        events.push(match event {
            JsonEvent::StartArray => b"[".to_vec(),
            JsonEvent::EndArray => b"]".to_vec(),
            JsonEvent::StartObject => b"{".to_vec(),
            JsonEvent::EndObject => b"}".to_vec(),
            JsonEvent::Boolean(true) => b"t".to_vec(),
            JsonEvent::Boolean(false) => b"f".to_vec(),
            JsonEvent::Null => b"n".to_vec(),
            JsonEvent::String(string) => marked(b'"', &string),
            JsonEvent::ObjectKey(name) => marked(b':', &name),
            JsonEvent::Number(number) => marked(b'#', &number),
        });
    }
}

/// `mark` and the bytes of `characters`.
fn marked(mark: u8, characters: &str) -> Vec<u8> {
    let mut event = Vec::with_capacity(characters.len() + 1);
    event.push(mark);
    event.extend(bytes(characters));
    event
}

/// The parser's `message` with its control characters, which the parser quotes
/// from the text, written in hexadecimal, so that it stays one line. The
/// message can name a byte of the text the parser was given, which has two
/// bytes for one of 80 to FF, so `found`, the byte at the fault, takes its
/// place.
fn message(message: &str, found: Option<u8>) -> String {
    if let (true, Some(found)) = (message.starts_with("Unexpected byte: "), found) {
        return format!("Unexpected byte: \\x{found:02X}");
    }
    message
        .chars()
        .map(|character| {
            if character.is_ascii_control() {
                format!("\\x{:02X}", u32::from(character))
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// The byte each character stands for. [`pieces`] lets no other character
/// through, but a message of the parser may have one.
fn bytes(characters: &str) -> Vec<u8> {
    characters
        .chars()
        .map(|character| u8::try_from(u32::from(character)).unwrap_or(b'?'))
        .collect()
}

/// What the parser is given for `text`, in pieces, each with the number of
/// bytes of `text` it stands for.
fn pieces(text: &[u8]) -> impl Iterator<Item = (usize, String)> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = &text[at..];
        let (taken, piece) = match rest {
            [] => return None,
            // The digits that follow are pieces of their own.
            [b'\\', b'u', digits @ ..] if keeps_its_escape(digits) => (2, r"\\u".to_owned()),
            [b'\\', escaped, ..] => (2, format!("\\{}", char::from(*escaped))),
            [byte, ..] => (1, char::from(*byte).to_string()),
        };
        at += taken;
        Some((taken, piece))
    })
}

/// Whether the four digits after a `\u` name a character that is no single
/// byte.
fn keeps_its_escape(digits: &[u8]) -> bool {
    digits.first_chunk::<4>().is_some_and(|digits| {
        digits.iter().all(u8::is_ascii_hexdigit) && !digits.starts_with(b"00")
    })
}

/// How many bytes of `text` come before offset `at` of the parser's input.
fn original(text: &[u8], at: usize) -> usize {
    let mut before = 0;
    let mut given = 0;
    for (taken, piece) in pieces(text) {
        given += piece.len();
        if given > at {
            break;
        }
        before += taken;
    }
    before
}

#[cfg(test)]
mod tests {
    use super::{Fault, read};

    fn events(text: &[u8]) -> Vec<Vec<u8>> {
        read(text).expect("a JSON text")
    }

    #[test]
    fn each_event_has_its_mark() {
        let text = br#" {"a": [1E5, true, false, null, "x"], "b": {}} "#;
        let expected: [&[u8]; 13] = [
            b"{", b":a", b"[", b"#1E5", b"t", b"f", b"n", b"\"x", b"]", b":b", b"{", b"}", b"}",
        ];
        assert_eq!(events(text), expected);
    }

    #[test]
    fn a_byte_past_ascii_and_a_nul_come_back_as_they_went_in() {
        assert_eq!(events(b"\"\xE9\xC3\xA9\xFF\""), [b"\"\xE9\xC3\xA9\xFF"]);
        assert_eq!(events(br#""\u0000\u00E9""#), [b"\"\0\xE9"]);
    }

    #[test]
    fn an_escape_of_no_single_byte_stays() {
        assert_eq!(
            events(br#""\u20ac\uD83D\n\\u20ac""#),
            [b"\"\\u20ac\\uD83D\n\\u20ac"]
        );
    }

    #[test]
    fn a_fault_is_placed_in_the_text_as_given() {
        for (text, at) in [
            (&br#"["\u20ac\u20ac", x]"#[..], 17),
            (b"[\"\xE9\xE9\", x]", 7),
            (b"[1", 2),
        ] {
            let Err(Fault { before, .. }) = read(text) else {
                panic!("{text:?} is no JSON");
            };
            assert_eq!(before, at, "{text:?}");
        }
    }

    #[test]
    fn a_message_is_one_line() {
        let Err(Fault { what, .. }) = read(b"\"a\nb\"") else {
            panic!("a line feed must be escaped");
        };
        assert!(!what.iter().any(u8::is_ascii_control), "{what:?}");
        assert!(what.windows(4).any(|part| part == br"\x0A"), "{what:?}");
    }

    #[test]
    fn a_message_names_the_byte_of_the_text() {
        for (text, byte) in [(&b"\xEF\xBB\xBF1"[..], br"\xEF"), (b"[1 \xE9]", br"\xE9")] {
            let Err(Fault { what, .. }) = read(text) else {
                panic!("{text:?} is no JSON");
            };
            assert!(what.ends_with(byte), "{what:?}");
        }
    }

    #[test]
    fn a_malformed_escape_is_a_fault() {
        for text in [&br#""\u20a""#[..], br#""\u20ag""#, br#""\x""#, br#""\"#] {
            assert!(read(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn depth_has_no_limit_of_its_own() {
        let mut text = vec![b'['; 100_000];
        text.extend(vec![b']'; 100_000]);
        assert_eq!(events(&text).len(), 200_000);
    }
}

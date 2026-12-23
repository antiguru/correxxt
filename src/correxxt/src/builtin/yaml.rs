//! The native of the shipped `yaml.cls`: the reading of a YAML text, on the
//! `yaml-rust2` crate, as `spec/src/packages/yaml.md` specifies it.
//!
//! The crate reads characters and a Rexx string is bytes. The bytes of a text
//! that is UTF-8 are read as its characters, and any other byte goes in as a
//! private character that the text doesn't have and comes back out as the byte.
//!
//! The crate's parser resolves an alias to a number and a tag to its URI, and
//! passes over the directives. `yaml.cls` answers all of them as the text has
//! them, so they are read from the tokens of the crate's scanner, which come in
//! the order of the parser's events. Of several `%TAG` directives of a document
//! the parser knows only the last, so whether a handle has one is checked here.

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;
use rustc_hash::FxHashSet;
use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::{Marker, ScanError, Scanner, TScalarStyle, Token, TokenType};

use super::rxmath::{check_arity, required};
use crate::{Failure, Interp};

/// The private characters that stand for bytes: the first is for byte 0, and the
/// byte of each of the 255 that follow is its distance. A text can have the same
/// characters itself, so each text gets a block that it doesn't use.
#[derive(Clone, Copy)]
struct Private(u32);

impl Private {
    /// For a text without a byte that needs one: no character stands for a byte.
    const NONE: Self = Private(0x11_0000);

    /// A block that `text` has no character of, neither written nor, where they are
    /// decoded, as an escape sequence. There is none where a text has one of each
    /// block.
    fn unused_in(text: &str, unescape: bool) -> Option<Self> {
        // The planes that Unicode leaves to private use, but for the last block,
        // whose last two characters are none.
        const PLANES: std::ops::Range<u32> = 0xF00..0x10FF;
        // The last block of the first plane is like that too.
        let mut used = FxHashSet::from_iter([0xFFF]);
        let mut mark = |character: u32| {
            if PLANES.contains(&(character >> 8)) {
                used.insert(character >> 8);
            }
        };
        text.chars()
            .for_each(|character| mark(u32::from(character)));
        // An escape sequence is one only in double quotes. Behind a fault of the
        // scanner nothing is read, so what is there doesn't count.
        if unescape && text.contains("\\U") {
            let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
            let input: Vec<char> = text.chars().collect();
            let lines = Lines::new(&input);
            for Token(_, token) in Scanner::new(blanks_for_tabs(input, &lines).into_iter()) {
                if let TokenType::Scalar(TScalarStyle::DoubleQuoted, decoded) = token {
                    decoded
                        .chars()
                        .for_each(|character| mark(u32::from(character)));
                }
            }
        }
        let block = PLANES.rev().find(|block| !used.contains(block));
        block.map(|block| Private(block << 8))
    }

    fn of(self, byte: u8) -> char {
        char::from_u32(self.0 + u32::from(byte)).expect("a private character")
    }

    /// The bytes of `characters`, with each private character as its byte.
    fn bytes(self, characters: &str) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(characters.len());
        for character in characters.chars() {
            let byte = u32::from(character)
                .checked_sub(self.0)
                .and_then(|distance| u8::try_from(distance).ok());
            match byte {
                Some(byte) => bytes.push(byte),
                None => bytes.extend(character.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        bytes
    }
}

/// `YamlEvents(text, all, unescape)`: the events of the first document of the
/// text, or of every document where `all` is `1`, one string each, in an array.
/// Where `unescape` is `0`, an escape sequence `\u` or `\U` stays as it is
/// written.
///
/// * `V` and a version, and `T`, a handle, a blank and a prefix, are the
///   directives of the document that comes next;
/// * `&` and a name, and `!` and the rest of a tag, are the anchor and the tag
///   of the node that comes next;
/// * `[` and `]`, and `{` and `}`, are the start and the end of a sequence and of
///   a mapping;
/// * `:` and text is a plain scalar, `=` and text a plain scalar that is a key
///   without a question mark, and `"` and text any other scalar;
/// * `*` and a number is an alias for the node with the anchor of that number,
///   counted from 1 over the text;
/// * `.` is the end of a document.
///
/// For a text that is no YAML, a string: the number of the line of the fault, a
/// blank and what is wrong. The caller, `yaml.cls`, raises the error.
pub(crate) fn events(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    check_arity(args, 3)?;
    let mut texts = Vec::with_capacity(3);
    for position in 1..=3 {
        let value = required(args, position)?;
        texts.push(interp.string_value_text(value)?);
    }
    match read(&texts[0], texts[1] == b"1", texts[2] == b"1") {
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
        Err(Fault { line, what }) => Ok(interp.text(format!("{line} {what}").as_bytes())),
    }
}

/// The crate's words for the two faults whose line [`Written::fault`] corrects.
const QUOTED_INDENTATION: &str = "invalid indentation in quoted scalar";
const BLOCK_INDENTATION: &str = "wrongly indented line in block scalar";

/// What the parser says is wrong with `input`.
fn first_error(input: &[char]) -> Option<String> {
    let mut parser = Parser::new(input.iter().copied());
    loop {
        match parser.next_token() {
            Ok((Event::StreamEnd, _)) => return None,
            Ok(_) => {}
            Err(error) => return Some(error.info().to_owned()),
        }
    }
}

/// Why a text is no YAML.
#[derive(Debug, PartialEq, Eq)]
struct Fault {
    /// The number of the line of the fault, from 1.
    line: usize,
    what: String,
}

/// Where each line of a text begins. The index in a [`Marker`] is too high after
/// a block scalar with a character that takes several bytes, its line and column
/// are right.
struct Lines(Vec<usize>);

impl Lines {
    fn new(input: &[char]) -> Self {
        let mut starts = vec![0];
        for (at, character) in input.iter().enumerate() {
            if *character == '\n' || (*character == '\r' && input.get(at + 1) != Some(&'\n')) {
                starts.push(at + 1);
            }
        }
        Lines(starts)
    }

    /// The index in the text of the character at `mark`.
    fn index(&self, mark: Marker) -> usize {
        // The scanner ends a text without a line end on a line of its own.
        match self.0.get(mark.line().saturating_sub(1)) {
            Some(start) => start + mark.col(),
            None => usize::MAX,
        }
    }
}

/// What the parser's events leave out, each in the order of the text.
#[derive(Default)]
struct Written {
    directives: Vec<Directive>,
    /// The name of each anchor.
    anchors: Vec<String>,
    tags: Vec<WrittenTag>,
    /// Where the handle of a tag has its second `!`.
    handles: Vec<usize>,
    /// Where each key begins, and whether it has a question mark.
    keys: Vec<(usize, bool)>,
    /// The line of each flow collection without an end.
    open: Vec<usize>,
}

struct WrittenTag {
    /// The tag from after its first `!`.
    text: String,
    /// The line it is on and, where it has a handle with a name, `!name!`.
    line: usize,
    handle: Option<String>,
}

/// The number of a document, and a directive of it as [`events`] answers it.
struct Directive {
    document: usize,
    line: usize,
    event: String,
}

impl Written {
    fn read(input: &[char], lines: &Lines) -> Self {
        let mut written = Written::default();
        let mut document = 0;
        // Whether a directive or node of document `document` came already.
        let mut begun = false;
        // A fault ends the tokens; the parser reports it.
        for Token(mark, token) in Scanner::new(input.iter().copied()) {
            match token {
                TokenType::VersionDirective(major, minor) => {
                    written.directives.push(Directive {
                        document,
                        line: mark.line(),
                        event: format!("V{major}.{minor}"),
                    });
                }
                TokenType::TagDirective(handle, prefix) => {
                    written.directives.push(Directive {
                        document,
                        line: mark.line(),
                        event: format!("T{handle} {prefix}"),
                    });
                }
                TokenType::DocumentStart => {
                    // A second `---` begins the next document, and a first
                    // one where a document without any came before.
                    if begun {
                        document += 1;
                    }
                    begun = true;
                }
                TokenType::DocumentEnd => {
                    if begun {
                        document += 1;
                    }
                    begun = false;
                }
                TokenType::Anchor(name) => written.anchors.push(name),
                TokenType::Tag(handle, _) => {
                    let named = handle.len() > 2 && handle.ends_with('!');
                    if named {
                        written
                            .handles
                            .push(lines.index(mark) + handle.chars().count() - 1);
                    }
                    written.tags.push(WrittenTag {
                        text: tag_text(input, lines.index(mark)),
                        line: mark.line(),
                        handle: named.then_some(handle),
                    });
                    begun = true;
                }
                TokenType::Key => {
                    let mark = lines.index(mark);
                    written.keys.push((mark, input.get(mark) == Some(&'?')));
                }
                TokenType::StreamStart(_) | TokenType::StreamEnd => {}
                TokenType::FlowSequenceStart | TokenType::FlowMappingStart => {
                    written.open.push(mark.line());
                    begun = true;
                }
                TokenType::FlowSequenceEnd | TokenType::FlowMappingEnd => {
                    written.open.pop();
                }
                _ => begun = true,
            }
        }
        written
    }

    /// The fault that `error` is, on the line that holds it. A flow collection
    /// without an end is one where it begins, though the parser finds it at the
    /// end of the text. The parser names the line where a quoted scalar begins
    /// for a line of it with too few blanks, and the line after them for blank
    /// lines with too many.
    fn fault(&self, error: &ScanError, input: &[char], lines: &Lines) -> Fault {
        let marked = error.marker().line().max(1);
        let line = match (error.info(), self.open.last()) {
            (_, Some(line)) if lines.index(*error.marker()) >= input.len() => *line,
            (QUOTED_INDENTATION, _) => {
                // A text cut before that line has another fault.
                let (mut good, mut bad) = (marked, lines.0.len());
                while bad - good > 1 {
                    let middle = good.midpoint(bad);
                    let end = lines.0.get(middle).map_or(input.len(), |start| *start);
                    if first_error(&input[..end]).as_deref() == Some(QUOTED_INDENTATION) {
                        bad = middle;
                    } else {
                        good = middle;
                    }
                }
                bad
            }
            (BLOCK_INDENTATION, _) => {
                let blanks = |line: usize| {
                    let line = &input[lines.0[line - 1]..];
                    line.iter()
                        .take_while(|character| **character == ' ')
                        .count()
                };
                let is_blank = |line: &usize| {
                    matches!(
                        input.get(lines.0[line - 1] + blanks(*line)),
                        Some('\n' | '\r')
                    )
                };
                (1..marked)
                    .rev()
                    .take_while(is_blank)
                    .filter(|line| blanks(*line) > blanks(marked))
                    .last()
                    .unwrap_or(marked)
            }
            _ => marked,
        };
        // The scanner puts the end of a text on a line after its last one.
        let ends_a_line = lines.0.last() == Some(&input.len());
        let count = lines.0.len() - usize::from(ends_a_line);
        Fault {
            line: line.min(count.max(1)),
            what: error.info().to_owned(),
        }
    }

    /// The events for the directives of `document`.
    fn directives_of(&self, document: usize) -> Result<Vec<&str>, Fault> {
        let mut events: Vec<&str> = Vec::new();
        // They are in the order of the documents.
        let first = self
            .directives
            .partition_point(|directive| directive.document < document);
        for directive in &self.directives[first..] {
            if directive.document != document {
                break;
            }
            let handle = directive.event.split(' ').next();
            if events.iter().any(|event| event.split(' ').next() == handle) {
                return Err(Fault {
                    line: directive.line,
                    what: "a document has two directives for one tag handle".to_owned(),
                });
            }
            events.push(&directive.event);
        }
        Ok(events)
    }

    /// Whether the key whose scalar is at `mark` has a question mark.
    fn has_question_mark(&self, mark: usize) -> bool {
        let next = self.keys.partition_point(|(key, _)| *key <= mark);
        next > 0 && self.keys[next - 1].1
    }
}

/// The tag at `mark` as it is written, without its first `!`.
fn tag_text(input: &[char], mark: usize) -> String {
    let rest = input.get(mark + 1..).unwrap_or_default();
    let verbatim = rest.first() == Some(&'<');
    let mut text = String::new();
    for character in rest {
        if verbatim && *character == '>' {
            text.push('>');
            break;
        }
        if character.is_whitespace()
            || (!verbatim && matches!(character, ',' | '[' | ']' | '{' | '}'))
        {
            break;
        }
        text.push(*character);
    }
    text
}

/// What encloses a node.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    Sequence,
    /// A mapping whose next node is a key.
    Key,
    /// A mapping whose next node is a value.
    Value,
}

/// `input` with a blank for each tab among those right behind the mark of a key
/// or a value. The scanner refuses some of these, as in `a:<tab>b`, where YAML
/// has them separate as a blank does. Only a block collection cannot begin
/// behind them, and there the scanner is right.
fn blanks_for_tabs(mut input: Vec<char>, lines: &Lines) -> Vec<char> {
    // Where each tab is, after where the mark in front of it can be.
    let mut tabs: Vec<(usize, usize)> = Vec::new();
    let mut mark = None;
    for (at, character) in input.iter().enumerate() {
        match character {
            ':' | '?' => mark = Some(at),
            '\t' => tabs.extend(mark.map(|mark| (mark, at))),
            ' ' => {}
            _ => mark = None,
        }
    }
    if tabs.is_empty() {
        return input;
    }
    // In a quoted scalar or a block they mean nothing, and the tokens are the
    // same with blanks in it. So they show which marks there are.
    for (_, at) in &tabs {
        input[*at] = ' ';
    }
    let mut marks = Vec::new();
    let mut last = None;
    for Token(mark, token) in Scanner::new(input.iter().copied()) {
        let begins_block = matches!(
            token,
            TokenType::BlockEntry | TokenType::BlockSequenceStart | TokenType::BlockMappingStart
        );
        if !begins_block {
            marks.extend(last);
        }
        last = matches!(token, TokenType::Key | TokenType::Value).then(|| lines.index(mark));
    }
    marks.extend(last);
    marks.sort_unstable();
    for (mark, at) in tabs {
        if marks.binary_search(&mark).is_err() {
            input[at] = '\t';
        }
    }
    input
}

/// The events of `text`, as [`events`] answers them.
fn read(text: &[u8], all: bool, unescape: bool) -> Result<Vec<Vec<u8>>, Fault> {
    let private = match std::str::from_utf8(text) {
        Ok(text) if unescape || !text.contains('\\') => Private::NONE,
        _ => Private::unused_in(&String::from_utf8_lossy(text), unescape).ok_or_else(|| Fault {
            line: 1,
            what: "the text has a character of every private block".to_owned(),
        })?,
    };
    let bytes = |characters: &str| private.bytes(characters);
    let input = characters(text, unescape, private);
    let lines = Lines::new(&input);
    let input = blanks_for_tabs(input, &lines);
    let written = Written::read(&input, &lines);
    // Without its second `!`, a tag is one of the text's own, which needs no
    // directive, and the events don't have the parser's tags.
    let mut parsed = input.clone();
    for at in &written.handles {
        parsed[*at] = '-';
    }
    let mut parser = Parser::new(parsed.into_iter());
    let mut events = Vec::new();
    let mut within: Vec<Within> = Vec::new();
    let mut document = 0;
    let mut last_line = 0;
    let mut directives = Vec::new();
    let mut tags = written.tags.iter();
    loop {
        let (event, mark) = parser
            .next_token()
            .map_err(|error| written.fault(&error, &input, &lines))?;
        if event != Event::DocumentEnd {
            last_line = mark.line();
        }
        let (anchor, tagged, body, opens) = match event {
            Event::Nothing | Event::StreamStart => continue,
            Event::StreamEnd => return Ok(events),
            Event::DocumentStart => {
                directives = written.directives_of(document)?;
                events.extend(directives.iter().map(|directive| bytes(directive)));
                continue;
            }
            Event::DocumentEnd => {
                events.push(b".".to_vec());
                document += 1;
                if !all {
                    // What follows on the line where the document ends belongs
                    // to no other one.
                    return match parser.next_token() {
                        Err(error) if error.marker().line() == last_line => {
                            Err(written.fault(&error, &input, &lines))
                        }
                        _ => Ok(events),
                    };
                }
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                within.pop();
                events.push(
                    if event == Event::SequenceEnd {
                        b"]"
                    } else {
                        b"}"
                    }
                    .to_vec(),
                );
                continue;
            }
            Event::Alias(id) => (0, false, format!("*{id}"), None),
            Event::SequenceStart(id, tag) => {
                (id, tag.is_some(), "[".to_owned(), Some(Within::Sequence))
            }
            Event::MappingStart(id, tag) => (id, tag.is_some(), "{".to_owned(), Some(Within::Key)),
            Event::Scalar(value, style, id, tag) => {
                let mark = match style {
                    TScalarStyle::Plain
                        if within.last() == Some(&Within::Key)
                            && !written.has_question_mark(lines.index(mark)) =>
                    {
                        '='
                    }
                    TScalarStyle::Plain => ':',
                    _ => '"',
                };
                (id, tag.is_some(), format!("{mark}{value}"), None)
            }
        };
        if let Some(name) = anchor.checked_sub(1).and_then(|at| written.anchors.get(at)) {
            events.push(bytes(&format!("&{name}")));
        }
        if tagged && let Some(tag) = tags.next() {
            if let Some(handle) = &tag.handle {
                let directive = format!("T{handle} ");
                if !directives.iter().any(|known| known.starts_with(&directive)) {
                    return Err(Fault {
                        line: tag.line,
                        what: format!("no %TAG directive declares the tag handle {handle}"),
                    });
                }
            }
            events.push(bytes(&format!("!{}", tag.text)));
        }
        events.push(bytes(&body));
        if let Some(enclosing) = within.last_mut() {
            *enclosing = match *enclosing {
                Within::Sequence => Within::Sequence,
                Within::Key => Within::Value,
                Within::Value => Within::Key,
            };
        }
        within.extend(opens);
    }
}

/// `text` as the parser is given it. A byte order mark in front of it is no
/// part of it.
fn characters(text: &[u8], unescape: bool, private: Private) -> Vec<char> {
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(text);
    let mut characters = Vec::with_capacity(text.len());
    for chunk in text.utf8_chunks() {
        characters.extend(chunk.valid().chars());
        characters.extend(chunk.invalid().iter().map(|byte| private.of(*byte)));
    }
    if !unescape {
        // Only in double quotes does a backslash mean anything, and where it
        // means nothing it comes back as it was all the same.
        let mut at = 0;
        while let Some(&[first, second]) = characters.get(at..at + 2) {
            if first == '\\' && matches!(second, 'u' | 'U') {
                characters[at] = private.of(b'\\');
            }
            at += if first == '\\' { 2 } else { 1 };
        }
    }
    characters
}

#[cfg(test)]
mod tests {
    use super::read;

    /// The events of every document of `text`, joined by blanks.
    fn events(text: &[u8]) -> String {
        let events = read(text, true, true).expect("a YAML text");
        let events: Vec<_> = events
            .iter()
            .map(|event| String::from_utf8_lossy(event).into_owned())
            .collect();
        events.join(" ")
    }

    #[test]
    fn a_document_is_its_nodes() {
        assert_eq!(
            events(b"a: [1, 'x', \"y\"]\n? 2\n: |\n  z\n"),
            "{ =a [ :1 \"x \"y ] :2 \"z\n } ."
        );
        assert_eq!(events(b""), "");
        assert_eq!(events(b"---\n---\nb\n"), ": . :b .");
    }

    /// Only a text with a byte that is no UTF-8 needs a private character for it.
    #[test]
    fn a_text_can_have_a_character_of_every_private_block() {
        let blocks = (0xF00..0x1100)
            .filter_map(|block| char::from_u32(block << 8))
            .collect::<String>();
        let text = format!("\"{blocks}\"");
        assert_eq!(events(text.as_bytes()), format!("\"{blocks} ."));
        let mut bytes = text.into_bytes();
        bytes.extend(b" # \xFF");
        let fault = read(&bytes, true, true).expect_err("no block is left");
        assert_eq!(fault.line, 1);
    }

    /// An escape sequence that is not decoded is no character.
    #[test]
    fn an_escape_sequence_uses_a_private_block_only_in_double_quotes() {
        let escapes = (0xF00..0x1100)
            .filter(|block| ![0xFFF, 0x10FF].contains(block))
            .map(|block| format!("\\U{:08X}", block << 8))
            .collect::<String>();
        for (text, scalar) in [
            (format!("1 #{escapes} "), "1".to_owned()),
            (format!("'{escapes}' #"), escapes.clone()),
            (format!("{escapes} #"), escapes.clone()),
        ] {
            let mut text = text.into_bytes();
            text.push(0xFF);
            let events = read(&text, true, true).expect("a YAML text");
            assert_eq!(events[0][1..], *scalar.as_bytes());
        }
        let text = format!("\"{escapes}\"");
        for end in [b"".as_slice(), b" #\xFF"] {
            let events = read(&[text.as_bytes(), end].concat(), true, false);
            assert_eq!(events.expect("a YAML text")[0][1..], *escapes.as_bytes());
        }
        let fault = read(&[text.as_bytes(), b" #\xFF"].concat(), true, true);
        assert_eq!(fault.expect_err("no block is left").line, 1);
    }

    #[test]
    fn a_fault_is_on_a_line_of_the_text() {
        for text in ["a: 1\n5", "a: 1\n5\n"] {
            let fault = read(text.as_bytes(), true, true).expect_err("no YAML");
            assert_eq!(fault.line, 2, "{text:?}");
        }
    }

    #[test]
    fn an_anchor_and_a_tag_come_before_their_node() {
        assert_eq!(
            events(b"- &a !t {k: &b v}\n- !!str &c x\n- *a\n- *b\n- &a 1\n- *a\n"),
            "[ &a !t { =k &b :v } &c !!str :x *1 *2 &a :1 *4 ] ."
        );
        assert_eq!(
            events(b"[!<tag:x,2:y> a, !e%21 b, ! c]"),
            "[ !<tag:x,2:y> :a !e%21 :b ! :c ] ."
        );
    }

    #[test]
    fn a_key_is_told_from_one_with_a_question_mark() {
        assert_eq!(
            events(b"?\n  # comment\n  !t 1\n: ?a\nb?: c ?\nd: {? 1 : 2, 3: 4}\n"),
            "{ !t :1 :?a =b? :c ? =d { :1 :2 =3 :4 } } ."
        );
    }

    #[test]
    fn a_long_character_in_a_block_moves_nothing() {
        assert_eq!(
            events("- |\r\n  \u{e9}\u{1f600}\r\n- !t x\n- ? a\n  : b\n  c: d\n".as_bytes()),
            "[ \"\u{e9}\u{1f600}\n !t :x { :a :b =c :d } ] ."
        );
    }

    #[test]
    fn a_directive_is_before_its_document() {
        assert_eq!(
            events(b"%YAML 1.2\n%TAG !e! tag:e:\n---\n!e!x a\n...\nb\n...\n%YAML 1.1\n---\nc\n"),
            "V1.2 T!e! tag:e: !e!x :a . :b . V1.1 :c ."
        );
        assert_eq!(
            events(b"a\n---\nb\n...\n%YAML 1.2\n---\nc"),
            ":a . :b . V1.2 :c ."
        );
        assert_eq!(events(b"---\n...\n%YAML 1.2\n---\nc"), ": . V1.2 :c .");
    }

    #[test]
    fn a_byte_that_is_no_utf_8_comes_back() {
        assert_eq!(
            read(b"- \"\xE9\xC3\xA9\"\n- \xFF", true, true).expect("a YAML text"),
            [&b"["[..], b"\"\xE9\xC3\xA9", b":\xFF", b"]", b"."]
        );
        assert_eq!(events(b"\xEF\xBB\xBFa"), ":a .");
    }

    /// A private character of the text's own is no byte, however many there are.
    #[test]
    fn a_private_character_stays_one() {
        let texts = ["\u{10F741}\u{10FE41}\u{F0041}", "\u{10FD41}\u{10FFFF}"];
        for text in texts {
            let mut bytes = text.as_bytes().to_vec();
            assert_eq!(events(&bytes), format!(":{text} ."));
            bytes.push(b'\xFF');
            let events = read(&bytes, true, true).expect("a YAML text");
            assert_eq!(events[0][1..], bytes);
        }
        let escape = read(b"\"\\U0010FE41\xFF\"", true, true).expect("a YAML text");
        assert_eq!(escape[0], b"\"\xF4\x8F\xB9\x81\xFF");
    }

    #[test]
    fn a_tab_ends_the_mark_of_a_key_or_a_value() {
        assert_eq!(
            events(b"a:\tb\nc:\t\t-1\nd: \"x:\ty\"\ne: |\n  x:\ty\nf: {g:\th}\n? \ti\n:\tj\n"),
            "{ =a :b =c :-1 =d \"x:\ty =e \"x:\ty\n =f { =g :h } :i :j } ."
        );
        // A block collection needs its indentation in blanks.
        for text in [
            "a:\t- b",
            "? a\n:\t- b",
            "? a\n:\tb: c",
            "?\ta: b",
            "? \t- a",
            "a:\tb: c",
        ] {
            assert!(read(text.as_bytes(), true, true).is_err(), "{text}");
        }
    }

    #[test]
    fn text_behind_a_document_is_a_fault() {
        for text in ["[a] b", "{a: 1} b", "a: 1\n--- [c\n] d"] {
            assert!(read(text.as_bytes(), true, true).is_err(), "{text}");
        }
        for text in ["[a] b", "{a: 1} b", "[a,\n b] c", "&x [a] b"] {
            assert!(read(text.as_bytes(), false, true).is_err(), "{text}");
        }
        for text in ["[a]", "[a] # b", "[a]\n# b", "[a]\n--- [", "[a]\n...\n]"] {
            let first = read(text.as_bytes(), false, true).expect("a YAML text");
            assert_eq!(first, [&b"["[..], b":a", b"]", b"."], "{text}");
        }
    }

    #[test]
    fn a_unicode_escape_can_stay() {
        let kept = read(br#"["\u00e9\x41", "\\u00e9", \u00e9]"#, true, false);
        let expected: [&[u8]; 6] = [b"[", br#""\u00e9A"#, br#""\u00e9"#, br":\u00e9", b"]", b"."];
        assert_eq!(kept.expect("a YAML text"), expected);
    }

    #[test]
    fn the_first_document_is_read_alone() {
        let first = read(b"a\n---\n[", false, true).expect("a YAML text");
        assert_eq!(first, [&b":a"[..], b"."]);
    }

    #[test]
    fn a_fault_has_its_line() {
        let fault = read(b"a: 1\nb: c: d\n", true, true).expect_err("no YAML");
        assert_eq!(fault.line, 2);
        for (text, line) in [
            (&b"a: 1\nb: [1,\n 2, [3]"[..], 2),
            (b"a: 1\nb: {c: 2,\n\n\n", 2),
            (b"a: 'b\n  c\n\n  d\ne\nf'\ng: 1", 5),
            (b"a: 1\nb: \"c\nd\"", 3),
            (b"a: |\n\n    \n   \n\n  b\nc: 1", 3),
        ] {
            let fault = read(text, true, true).expect_err("no YAML");
            assert_eq!(fault.line, line, "{}", String::from_utf8_lossy(text));
        }
    }

    #[test]
    fn a_document_can_have_several_tag_directives() {
        assert_eq!(
            events(b"%TAG !e! tag:e:\n%TAG !f! tag:f:\n---\n[!e!x a, !f!y b]\n"),
            "T!e! tag:e: T!f! tag:f: [ !e!x :a !f!y :b ] ."
        );
        let twice = read(b"%TAG !e! a\n%TAG !e! b\n---\nc\n", true, true);
        assert_eq!(twice.expect_err("no YAML").line, 2);
    }

    #[test]
    fn a_tag_handle_is_declared_for_one_document() {
        let text = b"%TAG !e! tag:e:\n---\n!e!x a\n...\n---\n- !e!x b\n";
        assert_eq!(read(text, true, true).expect_err("no YAML").line, 6);
        assert!(read(text, false, true).is_ok());
    }
}

//! The lines of a source and the text of a clause.

use std::borrow::Cow;

use correxxt_parse::{ProgramSource, SourceKind};

fn lines(text: &[u8], kind: SourceKind) -> Vec<Vec<u8>> {
    let source = ProgramSource::new(text.to_vec(), kind);
    (1..=source.line_count())
        .map(|n| source.line(n).expect("a line").to_vec())
        .collect()
}

fn program(text: &str) -> Vec<String> {
    lines(text.as_bytes(), SourceKind::Program)
        .into_iter()
        .map(|line| String::from_utf8(line).expect("text"))
        .collect()
}

#[test]
fn a_line_ends_at_a_line_feed_a_carriage_return_or_both() {
    assert_eq!(program("a\nb\n"), ["a", "b"]);
    assert_eq!(program("a\rb\r"), ["a", "b"]);
    assert_eq!(program("a\r\nb\r\n"), ["a", "b"]);
    assert_eq!(program("a\n\rb"), ["a", "", "b"]);
    assert_eq!(program("a\r\rb"), ["a", "", "b"]);
    assert_eq!(program("a\r\n\nb"), ["a", "", "b"]);
}

#[test]
fn the_last_line_need_not_end() {
    assert_eq!(program("a\nb"), ["a", "b"]);
    assert_eq!(program("a"), ["a"]);
}

#[test]
fn an_empty_program_has_no_lines_and_a_line_end_alone_has_one() {
    assert_eq!(program(""), [""; 0]);
    assert_eq!(program("\n"), [""]);
    assert_eq!(program("\n\n\n"), ["", "", ""]);
}

#[test]
fn the_end_of_file_byte_ends_a_program() {
    assert_eq!(program("a\nb\x1ac\nd"), ["a", "b"]);
    assert_eq!(program("a\n\x1ab"), ["a"]);
    assert_eq!(program("\x1aa"), [""; 0]);
}

#[test]
fn interpret_text_is_one_line_whatever_it_holds() {
    for text in ["", "a", "a\nb", "a\r\nb\x1ac"] {
        assert_eq!(
            lines(text.as_bytes(), SourceKind::Interpret),
            [text.as_bytes()]
        );
    }
}

#[test]
fn a_line_may_hold_any_byte() {
    assert_eq!(
        lines(b"\xff\xfe\x00\n\x80", SourceKind::Program),
        [&b"\xff\xfe\x00"[..], &b"\x80"[..]]
    );
}

#[test]
fn a_byte_belongs_to_the_line_that_its_line_end_ends() {
    let source = ProgramSource::new(b"ab\r\ncd\n".to_vec(), SourceKind::Program);
    let expected = [1, 1, 1, 1, 2, 2, 2, 2];
    for (byte, line) in expected.into_iter().enumerate() {
        assert_eq!(source.line_of(byte), line, "byte {byte}");
    }
    assert_eq!(source.line_span(2), Some(4..6));
}

#[test]
fn the_text_of_a_clause_leaves_out_the_line_ends_and_nothing_else() {
    let text = b"say 1, \r\n   2 /* a\n\n b */ ;x";
    let source = ProgramSource::new(text.to_vec(), SourceKind::Program);
    assert_eq!(
        source.join_span(0..27).as_deref(),
        Some(&b"say 1,    2 /* a b */ ;"[..])
    );
    assert_eq!(source.join_span(4..8).as_deref(), Some(&b"1, "[..]));
    assert_eq!(source.join_span(0..text.len() + 1), None);
}

#[test]
fn the_text_of_a_clause_is_borrowed_within_a_line() {
    let source = ProgramSource::new(b"a b\nc".to_vec(), SourceKind::Program);
    assert!(matches!(
        source.join_span(0..3),
        Some(Cow::Borrowed(b"a b"))
    ));
    assert!(matches!(source.join_span(2..2), Some(Cow::Borrowed(b""))));
    let empty = ProgramSource::new(Vec::new(), SourceKind::Program);
    assert!(matches!(empty.join_span(0..0), Some(Cow::Borrowed(b""))));
}

#[test]
fn interpret_text_keeps_its_line_feeds_in_a_clause() {
    let source = ProgramSource::interpret(b"'a\nb'".to_vec(), 7);
    assert_eq!(source.join_span(0..5).as_deref(), Some(&b"'a\nb'"[..]));
    assert_eq!(source.message_line(1), 7);
}

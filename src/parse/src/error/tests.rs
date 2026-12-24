//! `message`, `line`, and how the inserts reach the message.

use correxxt_inventory::errors::{
    E7_1, E8_2, E10_1, E13_1, E25_901, E36_901, E99_943, Msg, expand, lookup, substitute,
};

use crate::ParseError;
use crate::{ProgramSource, SourceKind};

/// The table's text of `message` with `inserts` filled in, as bytes (an
/// insert may hold bytes that are not UTF-8).
fn expected<const N: usize>(message: Msg<N>, inserts: [&[u8]; N]) -> Vec<u8> {
    let (major, sub) = message.code();
    substitute(
        lookup(major, sub)
            .expect("a message constant names a row")
            .text,
        &inserts,
    )
}

#[test]
fn a_sub_message_that_needs_no_substitution_is_the_message() {
    // `build/bin/rexxc` on a file holding `nop` then `else nop` prints, verbatim:
    //     2 *-* else nop
    //     Error 8 running <file> line 2:  <text of 8>
    //     Error 8.2:  <text of 8.2>
    assert_eq!(ParseError::raise(E8_2, 0, []).message(), expected(E8_2, []));
}

#[test]
fn a_second_sub_message_that_needs_no_substitution_is_also_the_message() {
    assert_eq!(
        ParseError::raise(E10_1, 0, []).message(),
        expected(E10_1, [])
    );
}

#[test]
fn a_token_insert_fills_the_sub_message() {
    // `rexxc` on `::class c junk` prints, verbatim:
    //     1 *-* ::class c junk
    //     Error 25 running <file> line 1:  <text of 25>
    //     Error 25.901:  <text of 25.901, naming JUNK>
    assert_eq!(
        ParseError::raise(E25_901, 0, [b"JUNK".to_vec()]).message(),
        expected(E25_901, [b"JUNK"])
    );
}

#[test]
fn a_line_insert_fills_the_sub_message() {
    // `rexxc` on `nop`, blank, `select`, blank, `end` prints, verbatim:
    //     3 *-* select
    //     Error 7 running <file> line 3:  <text of 7>
    //     Error 7.1:  <text of 7.1, naming line 3>
    assert_eq!(
        ParseError::raise(E7_1, 0, [b"3".to_vec()]).message(),
        expected(E7_1, [b"3"])
    );
}

#[test]
fn two_inserts_fill_in_order() {
    // `rexxc` on `r = (a` prints, verbatim:
    //     Error 36.901:  <text of 36.901, naming position 5 and line 1>
    assert_eq!(
        ParseError::raise(E36_901, 0, [b"5".to_vec(), b"1".to_vec()]).message(),
        expected(E36_901, [b"5", b"1"])
    );
}

#[test]
fn an_insert_is_not_substituted_again() {
    assert_eq!(
        ParseError::raise(E99_943, 0, [b"&2".to_vec(), b"&1".to_vec()]).message(),
        expected(E99_943, [b"&2", b"&1"])
    );
}

#[test]
fn an_insert_reaches_the_message_unconverted() {
    // The oracle's 13.1 for a `'80'x` source byte prints that byte raw.
    assert_eq!(
        ParseError::raise(E13_1, 0, [vec![0x80], b"80".to_vec()]).message(),
        expected(E13_1, [&[0x80], b"80"])
    );
}

#[test]
fn a_message_with_no_inserts_carries_none() {
    let error = ParseError::raise(E8_2, 4, []);
    assert!(error.inserts().is_empty());
    assert_eq!((error.code(), error.sub(), error.clause().start), (8, 2, 4));
}

#[test]
fn the_inserts_read_back_in_order() {
    let error = ParseError::raise(E36_901, 0, [b"5".to_vec(), b"1".to_vec()]);
    assert_eq!(error.inserts(), [b"5".to_vec(), b"1".to_vec()]);
    assert_eq!((error.code(), error.sub()), (36, 901));
}

#[test]
fn a_parse_error_is_one_word() {
    let word = std::mem::size_of::<usize>();
    assert_eq!(std::mem::size_of::<ParseError>(), word);
    assert_eq!(std::mem::size_of::<Result<(), ParseError>>(), word);
}

/// Three lines of five bytes each plus a terminator, so line 1 is bytes 0-4,
/// its `\n` is byte 5, line 2 is bytes 6-10 with its `\n` at 11, and line 3 is
/// bytes 12-16 with its `\n` at 17.
fn three_lines() -> ProgramSource {
    ProgramSource::new(b"say 1\nsay 2\nsay 3\n".to_vec(), SourceKind::Program)
}

/// An error reported against `byte`.
fn at(byte: usize) -> ParseError {
    ParseError::raise(E8_2, byte, [])
}

#[test]
fn the_reported_line_is_the_line_the_clause_byte_sits_on() {
    let source = three_lines();
    assert_eq!(at(0).line(&source), 1);
    assert_eq!(at(6).line(&source), 2);
    assert_eq!(at(12).line(&source), 3);
}

#[test]
fn a_byte_on_a_terminator_belongs_to_the_line_that_terminator_ends() {
    // The only assertion in this file that an off-by-one in either direction
    // cannot also satisfy: every byte in the test above sits well inside its
    // line, so `line_of(byte + 1)` answers all three of them correctly.
    let source = three_lines();
    assert_eq!(at(5).line(&source), 1);
    assert_eq!(at(11).line(&source), 2);
}

#[test]
fn a_block_left_open_after_nested_ifs_is_reported_after_the_last_line() {
    // instr.trace.text.error.open, on ooRexx: 4, 4, 6 and, where the last clause itself is
    // reported, 2.
    for (text, line) in [
        ("do\nif 1 then\nif 1 then nop\n", 4),
        ("do\nif 1 then\nif 1 then nop", 4),
        ("do\nif 1 then\nif 1 then nop\n\n\n", 6),
        ("do\nif 1 then nop\n", 2),
    ] {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        let rejected = crate::program_from(source).expect_err(text);
        assert_eq!(rejected.error.line(&rejected.source), line, "{text:?}");
    }
}

#[test]
fn a_byte_past_the_end_clamps_to_the_last_line() {
    // `line_of`'s contract, restated here because a diagnostic must never be the
    // thing that crashes.
    let source = three_lines();
    assert_eq!(at(17).line(&source), 3);
    assert_eq!(at(999).line(&source), 3);
}

#[test]
fn display_names_the_number_the_sub_number_and_the_message() {
    assert_eq!(
        ParseError::raise(E8_2, 0, []).to_string(),
        expand("8.2: ⟨8.2⟩")
    );
}

#[test]
fn display_does_not_zero_pad_a_three_digit_sub_number() {
    // `25.901` is how the interpreter prints it, even though the table stores the
    // sub as 901 and its own XML spells it 901 inside a `<Subcode>` that pads
    // two-digit ones to three.
    assert_eq!(
        ParseError::raise(E25_901, 0, [b"JUNK".to_vec()]).to_string(),
        expand("25.901: ⟨25.901¦JUNK⟩")
    );
}

#[test]
fn display_decodes_a_non_utf8_insert_lossily() {
    assert_eq!(
        ParseError::raise(E13_1, 0, [vec![0x80], b"80".to_vec()]).to_string(),
        expand("13.1: ⟨13.1¦\u{fffd}¦80⟩")
    );
}

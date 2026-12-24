//! What the cases don't show: sources given as lines, how tokens touch, reading with a
//! `Reader`, and changing the tokens.

mod dump;

use correxxt_inventory::errors;
use correxxt_parse::{
    Clause, ParseError, ProgramSource, Reader, SourceKind, SymbolTable, TokenKind, Tokens,
};
use dump::{dump, dump_source, dump_tokens};

fn program(text: &str) -> String {
    dump(text.as_bytes(), SourceKind::Program)
}

/// The answer for a source of `lines`.
fn given(lines: &[&str]) -> String {
    let lines: Vec<&[u8]> = lines.iter().map(|line| line.as_bytes()).collect();
    dump_source(&ProgramSource::from_lines(&lines))
}

/// The lines of an answer that aren't indented: the clauses, the labels and the error.
fn outline(answer: &str) -> Vec<&str> {
    answer
        .lines()
        .filter(|line| !line.starts_with(' '))
        .collect()
}

/// Calls `test` with what was read from the program `text`.
fn with_tokens(text: &str, test: impl FnOnce(&mut Tokens<'_>, &mut SymbolTable)) {
    let source = ProgramSource::new(text.as_bytes().to_vec(), SourceKind::Program);
    let mut symbols = SymbolTable::default();
    let mut tokens = Tokens::scan(&source, &mut symbols);
    test(&mut tokens, &mut symbols);
}

/// The bytes that `clause` takes in the text.
fn text<'t>(tokens: &Tokens<'t>, clause: Clause<'_>) -> &'t str {
    let bytes = tokens.source().span_bytes(clause.range());
    std::str::from_utf8(bytes.expect("a clause of the text")).expect("text")
}

/// The text of the next clause, or the code of the fault.
fn next<'t>(reader: &mut Reader<'t>) -> &'t str {
    match reader.next_clause() {
        Ok(Some(clause)) => text(reader.tokens(), clause),
        Ok(None) => "end",
        Err(_) => "fault",
    }
}

/// Passes `count` tokens.
fn pass(reader: &mut Reader<'_>, count: usize) {
    for _ in 0..count {
        reader.next_token().expect("a token");
    }
}

// Sources given as lines.

#[test]
fn a_given_line_ends_only_where_it_is_given() {
    assert_eq!(
        given(&["a", "b,", "c"]),
        "clause 0..1\n  symbol 0..1 A simple\n\
         clause 2..6\n  symbol 2..3 B simple\n  blank\n  symbol 5..6 C simple\n"
    );
    assert_eq!(given(&["a\nb"]), "error 13.1 0..2 0A 3041\n");
    assert_eq!(given(&["a\rb"]), "error 13.1 0..2 0D 3044\n");
    assert_eq!(given(&["a\x1Ab"]), "error 13.1 0..2 1A 3141\n");
    assert_eq!(given(&["a,\nb"]), "error 13.1 0..3 0A 3041\n");
    assert_eq!(
        given(&["'a\nb\x1A'"]),
        "clause 0..6\n  string 0..6 610A621A\n"
    );
    assert_eq!(given(&["'a", "b'"]), "error 6.2 0..2\n");
    assert_eq!(
        outline(&given(&["a -- b\nc", "d"])),
        ["clause 0..8", "clause 9..10"]
    );
}

#[test]
fn a_comment_goes_on_over_given_lines() {
    assert_eq!(
        outline(&given(&["a /* b", "\n\x1A", "c */ d"])),
        ["clause 0..16"]
    );
    // Neither mark can stand on two lines.
    assert_eq!(given(&["a /* b *", "/"]), "error 6.1 0..10 31\n");
    assert_eq!(
        outline(&given(&["a /", "* b"])),
        ["clause 0..3", "clause 4..7"]
    );
}

#[test]
fn only_the_first_line_of_a_program_may_start_with_a_number_sign() {
    assert_eq!(outline(&given(&["#!rexx 'x", "a"])), ["clause 10..11"]);
    assert_eq!(
        outline(&given(&["", "#!rexx"])),
        ["error 13.1 1..2 23 3233"]
    );
    assert_eq!(given(&["#!rexx"]), "");
    assert_eq!(given(&[]), "");
}

#[test]
fn an_open_comment_names_the_line_of_the_clause_that_runs_the_text() {
    let source = ProgramSource::interpret(b"a\t/* b".to_vec(), 12);
    assert_eq!(dump_source(&source), "error 6.1 0..6 3132\n");
}

// Faults.

#[test]
fn a_doubled_quote_mark_counts_twice_among_the_digits() {
    assert_eq!(program(r#""41"" "x"#), "error 15.1 0..8 35\n");
    assert_eq!(program(r#""41 41"" "x"#), "error 15.1 0..11 38\n");
    assert_eq!(program(r#"'1010"" 'b"#), "error 15.2 0..10 37\n");
    assert_eq!(program(r#""41 """x"#), "error 15.3 0..8 22\n");
    assert_eq!(program(r#""41 a"""x"#), "error 15.5 0..9\n");
    assert_eq!(program(r#""1010 10"""b"#), "error 15.4 0..12 22\n");
    assert_eq!(program(r#""1010 101"""b"#), "error 15.6 0..13\n");
}

#[test]
fn an_open_comment_shows_the_clause_from_its_first_complete_token() {
    assert_eq!(
        outline(&program("a;  , /* open")),
        ["clause 0..2", "error 6.1 2..13 31"]
    );
    assert_eq!(
        outline(&program("a;  - /* open")),
        ["clause 0..2", "error 6.1 2..13 31"]
    );
    // `>` could still become `>=`, and `>=` is complete.
    assert_eq!(
        outline(&program("a;  > /* open")),
        ["clause 0..2", "error 6.1 2..13 31"]
    );
    assert_eq!(
        outline(&program("a;  >= /* open")),
        ["clause 0..2", "error 6.1 4..14 31"]
    );
    assert_eq!(
        outline(&program("a;  ( /* open")),
        ["clause 0..2", "error 6.1 4..13 31"]
    );
    assert_eq!(
        outline(&program("a;  b /* open")),
        ["clause 0..2", "error 6.1 4..13 31"]
    );
}

#[test]
fn a_fault_takes_the_labels_of_its_clause_across_a_continuation() {
    assert_eq!(program("a:,\n#"), "error 13.1 0..5 23 3233\n");
    assert_eq!(program("a: /*\n*/ #"), "error 13.1 0..10 23 3233\n");
    assert_eq!(
        outline(&program("a:;b:\n#")),
        ["label 0..2 41", "label 3..5 42", "error 13.1 6..7 23 3233"]
    );
}

#[test]
fn a_fault_leaves_only_whole_clauses() {
    with_tokens("a = 1; b: c = 'x", |tokens, _| {
        assert_eq!(tokens.tokens().len(), 3);
        assert_eq!(tokens.clauses().len(), 1);
        assert!(tokens.fault().is_some());
    });
}

// Resources.

#[test]
fn a_name_before_a_resource_clause_makes_it_no_directive() {
    // The first two colons are one `::`, so there is not even a label.
    assert_eq!(
        program("a: ::resource x\none\n::END"),
        "clause 0..15\n  symbol 0..1 A simple\n  special 1..4 ::\n  special 4..5 :\n  \
         symbol 5..13 RESOURCE simple\n  blank\n  symbol 14..15 X simple\n\
         clause 16..19\n  symbol 16..19 ONE simple\n\
         clause 20..25\n  special 20..22 ::\n  symbol 22..25 END simple\n"
    );
    assert!(!program("a:,\n::resource x\none\n::END").contains("data"));
    // Here the label is a clause of its own.
    assert!(program("a:\n::resource x\none\n::END").contains("data 16..19"));
    assert!(program("a:;::resource x\none\n::END").contains("data 16..19"));
}

#[test]
fn given_lines_are_the_data_of_a_resource_as_they_are() {
    let answer = given(&["::resource x end 'e'", "a\nb", "", "\x1Ae", "end", "c"]);
    assert_eq!(
        answer.lines().filter(|line| line.contains("data")).count(),
        1
    );
    assert!(answer.contains("  data 21..24 25..25 26..28\n"));
    assert_eq!(outline(&answer), ["clause 0..20", "clause 33..34"]);
}

#[test]
fn what_follows_the_semicolon_of_a_resource_is_not_read() {
    let answer = program("::resource x; # 'open /*\none\n::END\nb");
    assert_eq!(outline(&answer), ["clause 0..13", "clause 35..36"]);
}

#[test]
fn data_that_does_not_end_is_told_from_no_data() {
    let lines = |text| {
        let mut lines = Vec::new();
        with_tokens(text, |tokens, _| {
            lines.extend(tokens.clauses().map(|clause| clause.data_lines()));
        });
        lines
    };
    assert_eq!(lines("::resource x\n::END\na"), [Some(2..2), None]);
    assert_eq!(lines("::resource x\na"), [None]);
    assert_eq!(lines("::resource x"), [None]);
    assert_eq!(
        lines("::resource x\na\n::END\n::resource y\nb\nc\n::END"),
        [Some(2..3), Some(5..7)]
    );
}

// Tokens.

#[test]
fn a_token_takes_sixteen_bytes() {
    assert_eq!(size_of::<correxxt_parse::Token>(), 16);
}

#[test]
fn tokens_touch_when_nothing_but_comments_stands_between_them() {
    with_tokens("a(/**/b) + c/*\n*/=-\nd ,,\n,e", |tokens, _| {
        let touch: Vec<_> = tokens
            .tokens()
            .iter()
            .map(|token| (token.touches_previous(), token.blank_before()))
            .collect();
        assert_eq!(
            touch,
            [
                (false, false), // a
                (true, false),  // (
                (true, false),  // b
                (true, false),  // )
                (false, false), // +
                (false, false), // c
                (true, false),  // =
                (false, false), // d, after a continuation
                (false, false), // ,
                (false, false), // , after a continuation
                (true, false),  // e
            ]
        );
    });
    with_tokens("a b;c:d", |tokens, _| {
        let touch = tokens.tokens().iter().map(|token| token.touches_previous());
        assert_eq!(
            touch.collect::<Vec<_>>(),
            [false, false, false, true, false]
        );
        assert!(tokens.tokens()[1].blank_before());
    });
}

#[test]
fn a_token_is_a_symbol_by_its_id() {
    with_tokens("Say 'say' SAY = (say.1)", |tokens, symbols| {
        let say = symbols.intern("say");
        let is_say = tokens.tokens().iter().map(|token| token.is_symbol(say));
        assert_eq!(
            is_say.collect::<Vec<_>>(),
            [true, false, true, false, false, false, false]
        );
        assert_eq!(tokens.tokens()[0].symbol(), Some(say));
        assert_eq!(tokens.tokens()[1].symbol(), None);
        assert_eq!(tokens.tokens()[3].symbol(), None);
    });
}

#[test]
fn ids_that_a_table_gave_out_stay() {
    let mut symbols = SymbolTable::default();
    let known = ["SAY", "IF"].map(|name| symbols.intern(name));
    let source = ProgramSource::new(b"new = 1; if say".to_vec(), SourceKind::Program);
    let tokens = Tokens::scan(&source, &mut symbols);
    let ids: Vec<_> = tokens.tokens().iter().map(|token| token.symbol()).collect();
    assert_eq!(ids[3..], [Some(known[1]), Some(known[0])]);
    assert_eq!(symbols.len(), 4);
}

#[test]
fn a_symbol_that_starts_like_a_number_may_be_an_environment_symbol() {
    let answer = program(".5e .5e5 .5.e5 .e5 5e");
    let kinds = answer.lines().filter(|line| line.contains("symbol"));
    let kinds: Vec<_> = kinds
        .filter_map(|line| line.split(' ').next_back())
        .collect();
    assert_eq!(
        kinds,
        [
            "constant",
            "constant",
            "environment",
            "environment",
            "constant"
        ]
    );
}

// Reading.

#[test]
fn a_reader_gives_the_fault_after_the_clauses_before_it() {
    with_tokens("a b; c; d #", |tokens, _| {
        let mut reader = tokens.reader();
        assert_eq!(reader.peek().map(|token| token.range()), None);
        assert_eq!(next(&mut reader), "a b;");
        // The rest of a clause may stay unread.
        assert_eq!(next(&mut reader), "c;");
        for _ in 0..2 {
            assert_eq!(next(&mut reader), "fault");
            assert!(reader.peek().is_none());
            assert!(reader.clause().tokens().is_empty());
            assert!(reader.clause().range().is_empty());
        }
    });
    with_tokens("a", |tokens, _| {
        let mut reader = tokens.reader();
        assert_eq!(next(&mut reader), "a");
        assert_eq!(next(&mut reader), "end");
        assert_eq!(next(&mut reader), "end");
        assert!(reader.peek().is_none());
    });
}

#[test]
fn a_reader_goes_back_to_a_position() {
    with_tokens("a = b + 'c''d'", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        pass(&mut reader, 2);
        let here = reader.position();
        assert_eq!(reader.peek().map(|token| token.start()), Some(4));
        assert_eq!(reader.peek_nth(1).map(|token| token.start()), Some(6));
        assert!(reader.peek_nth(3).is_none());
        pass(&mut reader, 3);
        assert!(reader.next_token().is_none());
        let end = reader.position();
        assert!(here < end);
        reader.go_to(here);
        assert_eq!(reader.unread().len(), 3);
        assert_eq!(reader.value(&reader.unread()[2]), Some(&b"c'd"[..]));
        assert_eq!(reader.value(&reader.unread()[0]), None);
        reader.go_to(end);
        assert!(reader.peek().is_none());
    });
}

#[test]
fn a_clause_ends_before_and_after_a_token() {
    with_tokens("if a then b: say 1; c", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        pass(&mut reader, 2);
        let then = reader.peek().expect("THEN");
        reader.end_clause(reader.position(), then.start());
        assert_eq!(text(tokens, reader.clause()), "if a ");
        assert!(reader.peek().is_none());

        assert_eq!(next(&mut reader), "then b: say 1;");
        let then = reader.next_token().expect("THEN");
        reader.end_clause(reader.position(), then.end());
        assert_eq!(text(tokens, reader.clause()), "then");

        assert_eq!(next(&mut reader), "b:");
        assert!(reader.clause().label().is_some());
        assert_eq!(reader.unread().len(), 2);
        assert_eq!(next(&mut reader), "say 1;");
        assert!(reader.clause().label().is_none());
        assert_eq!(next(&mut reader), "c");
        assert_eq!(next(&mut reader), "end");
    });
}

#[test]
fn a_rest_may_be_several_labels_or_nothing() {
    with_tokens("else x: 'y': (z)\nelse; a", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        let name = reader.next_token().expect("ELSE");
        reader.end_clause(reader.position(), name.end());
        assert_eq!(next(&mut reader), "x:");
        assert_eq!(next(&mut reader), "'y':");
        assert_eq!(next(&mut reader), "(z)");

        assert_eq!(next(&mut reader), "else;");
        pass(&mut reader, 1);
        reader.end_clause(reader.position(), name.end());
        assert_eq!(next(&mut reader), "a");
    });
}

#[test]
fn a_clause_may_be_ended_again_further_to_the_front() {
    with_tokens("a b c d ; e", |tokens, _| {
        for first in [3, 4] {
            let mut reader = tokens.reader();
            next(&mut reader);
            pass(&mut reader, 1);
            let after_a = reader.position();
            pass(&mut reader, first - 1);
            reader.end_clause(reader.position(), 5);
            assert_eq!(reader.clause().tokens().len(), first);
            reader.end_clause(after_a, 1);
            // The reader stood after the place where the clause now ends.
            assert_eq!(reader.position(), after_a);
            assert_eq!(text(tokens, reader.clause()), "a");
            assert_eq!(next(&mut reader), "b c d ;");
            assert_eq!(next(&mut reader), "e");
        }
    });
}

#[test]
fn ending_a_clause_further_on_leaves_the_reader_where_it_is() {
    with_tokens("a b c", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        let start = reader.position();
        pass(&mut reader, 2);
        let before_c = reader.position();
        reader.go_to(start);
        reader.end_clause(before_c, 4);
        assert_eq!(reader.unread().len(), 2);
    });
}

#[test]
fn a_clone_reads_on_by_itself() {
    with_tokens("a b c; d", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        pass(&mut reader, 1);
        reader.end_clause(reader.position(), 2);
        let mut ahead = reader.clone();
        assert_eq!(next(&mut ahead), "b c;");
        assert_eq!(next(&mut ahead), "d");
        assert_eq!(text(tokens, reader.clause()), "a ");
        assert_eq!(next(&mut reader), "b c;");
    });
}

#[test]
#[should_panic(expected = "a position in the clause")]
fn a_position_of_another_clause_is_refused() {
    with_tokens("a b; c d", |tokens, _| {
        let mut reader = tokens.reader();
        next(&mut reader);
        let first = reader.position();
        next(&mut reader);
        reader.go_to(first);
    });
}

#[test]
fn the_text_of_a_clause_is_what_trace_shows() {
    let source = ProgramSource::new(
        b"/* lead */ a  =  1 /* mid */ + 2 ; -- c\nb = 3 +,\n    4\nc = 5   /* tail */\n\
          c = 3 /* before */ ;\nf = 6 /* two\n  lines */ + 1\n"
            .to_vec(),
        SourceKind::Program,
    );
    let mut symbols = SymbolTable::default();
    let tokens = Tokens::scan(&source, &mut symbols);
    let shown: Vec<_> = tokens
        .clauses()
        .map(|clause| source.join_span(clause.range()).expect("a clause"))
        .collect();
    assert_eq!(
        shown,
        [
            &b"a  =  1 /* mid */ + 2 ;"[..],
            b"b = 3 +,    4",
            b"c = 5   /* tail */",
            b"c = 3 /* before */ ;",
            b"f = 6 /* two  lines */ + 1",
        ]
    );
}

#[test]
fn a_part_of_the_text_may_start_or_end_in_a_line_end() {
    let source = ProgramSource::new(b"ab\r\ncd\r\n\r\ne".to_vec(), SourceKind::Program);
    let join = |range| {
        source
            .join_span(range)
            .expect("a part of the text")
            .into_owned()
    };
    assert_eq!(join(3..5), b"c");
    assert_eq!(join(3..4), b"");
    assert_eq!(join(1..3), b"b");
    assert_eq!(join(1..11), b"bcde");
    let given = ProgramSource::from_lines(&[b"a\nb", b"", b"c"]);
    assert_eq!(given.join_span(0..6).as_deref(), Some(&b"a\nbc"[..]));
}

// Changing tokens.

/// Replaces every string that `u` follows by its value between `<` and `>`, and gives
/// 6.2 for one that is empty.
fn mark(tokens: &mut Tokens<'_>, symbols: &mut SymbolTable) {
    let suffix = symbols.intern("U");
    tokens.replace_suffixed(|string, value, symbol| {
        if !symbol.is_symbol(suffix) || string.end() != symbol.start() {
            Ok(None)
        } else if value.is_empty() {
            Err(ParseError::raise(errors::E6_2, 0, []))
        } else {
            Ok(Some([b"<", value, b">"].concat()))
        }
    });
}

fn marked(text: &str) -> String {
    let mut answer = String::new();
    with_tokens(text, |tokens, symbols| {
        mark(tokens, symbols);
        answer = dump_tokens(tokens, symbols);
    });
    answer
}

#[test]
fn a_string_and_its_suffix_become_one_string() {
    assert_eq!(
        marked("a 'b'u'c'U 'd'v 'e' u 'f'/**/u u; 'g''h'u"),
        "clause 0..33\n  symbol 0..1 A simple\n  blank\n  string 2..6 3C623E\n  \
         string 6..10 3C633E\n  blank\n  string 11..14 64\n  symbol 14..15 V simple\n  blank\n  \
         string 16..19 65\n  blank\n  symbol 20..21 U simple\n  blank\n  string 22..25 66\n  \
         symbol 29..30 U simple\n  blank\n  symbol 31..32 U simple\n\
         clause 34..41\n  string 34..41 3C6727683E\n"
    );
}

#[test]
fn a_change_sees_the_strings_that_a_symbol_touches() {
    with_tokens(
        "'a'v 'c' d 'e'/**/f 'g'(h) 'i'\nj 'k''l'm 'n'.x",
        |tokens, _| {
            let mut seen = Vec::new();
            tokens.replace_suffixed(|_, value, _| {
                seen.push(String::from_utf8_lossy(value).into_owned());
                Ok(None)
            });
            assert_eq!(tokens.fault(), None);
            assert_eq!(seen, ["a", "e", "k'l", "n"]);
        },
    );
}

#[test]
fn a_new_string_before_a_colon_is_a_label() {
    assert_eq!(
        outline(&marked("'a'u: 'b'u: c; 'd'u:")),
        [
            "label 0..5 3C613E",
            "label 6..11 3C623E",
            "clause 12..14",
            "label 15..20 3C643E"
        ]
    );
    assert_eq!(outline(&marked("'a'u:: b")), ["clause 0..8"]);
}

#[test]
fn resources_keep_their_data_when_tokens_before_them_go() {
    let answer = marked("a = 'b'u\n::resource x\none\n::END\n::resource 'y'\n::END\nc");
    assert_eq!(answer.matches("  data").count(), 2);
    assert!(answer.contains("X simple\n  data 22..25\nclause"));
    assert!(answer.contains("string 43..46 79\n  data\nclause"));
}

#[test]
fn a_resource_that_needs_the_change_has_no_data() {
    for text in [
        "::resource 'a'u\none\n::END",
        "::resource a end 'b'u\none\n<b>",
    ] {
        with_tokens(text, |tokens, symbols| {
            mark(tokens, symbols);
            let clause = tokens.clauses().next().expect("a clause");
            assert!(matches!(clause.tokens().len(), 3 | 5));
            assert_eq!(clause.data_lines(), None);
        });
    }
}

#[test]
fn a_fault_of_the_change_takes_the_place_of_a_later_one() {
    with_tokens("a; b = ''u c", |tokens, symbols| {
        mark(tokens, symbols);
        assert_eq!(tokens.tokens().len(), 1);
    });
    assert_eq!(
        outline(&marked("a; b = ''u c; 'd'u; #")),
        ["clause 0..2", "error 6.2 3..10"]
    );
    assert_eq!(
        outline(&marked("a; 'd'u; #")),
        ["clause 0..2", "clause 3..8", "error 13.1 8..10 23 3233"]
    );
}

// Any text.

#[test]
fn every_text_gives_tokens_in_order_that_cover_all_but_blanks_and_comments() {
    const PIECES: [&str; 40] = [
        "a", "Say", "x.", "a.b", "1", "1e+5", ".5", ".", "'s'", "\"t\"", "'41'x", "'1'b", "''''",
        "''", "+", "-", "*", "/", "|", "&", "=", ">", "<", "\\", "~", ":", "::", ",", ";", "(",
        ")", "[", "]", " ", "\t", "/* c */", "/*\n*/", "-- d", "\n", "\r\n",
    ];
    // A linear congruential generator, so that every run sees the same texts.
    let mut state = 1_u32;
    let mut random = |below: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        usize::try_from((state >> 16) % below).expect("a small number")
    };
    // How many texts have no fault. Two strings side by side may make one.
    let mut whole = 0;
    for _ in 0..20_000 {
        let text: String = (0..random(25)).map(|_| PIECES[random(40)]).collect();
        let source = ProgramSource::new(text.clone().into_bytes(), SourceKind::Program);
        let mut symbols = SymbolTable::default();
        let tokens = Tokens::scan(&source, &mut symbols);
        whole += u32::from(tokens.fault().is_none());

        let mut at = 0;
        let mut clause_end = 0;
        let mut count = 0;
        for clause in tokens.clauses() {
            let range = clause.range();
            assert!(
                range.start >= clause_end && range.end <= text.len(),
                "{text:?}"
            );
            assert_eq!(range.start, clause.tokens()[0].start(), "{text:?}");
            clause_end = range.end;
            count += clause.tokens().len();
            for token in clause.tokens() {
                assert!(
                    at <= token.start() && token.start() < token.end(),
                    "{text:?}"
                );
                assert!(token.end() <= range.end, "{text:?}");
                assert!(
                    only_separators(&text[at..token.start()]),
                    "{text:?} before {token:?}"
                );
                at = token.end();
            }
            if let [first, second, ..] = clause.tokens() {
                let is_label = first.is_name() && second.kind() == TokenKind::Colon;
                assert_eq!(clause.label().is_some(), is_label, "{text:?}");
            }
        }
        assert_eq!(count, tokens.tokens().len(), "{text:?}");
        if tokens.fault().is_some() {
            continue;
        }
        assert!(only_separators(&text[at..]), "{text:?} at the end");

        // A reader without further calls sees the same clauses.
        let mut reader = tokens.reader();
        for clause in tokens.clauses() {
            let read = reader.next_clause().expect("no fault").expect("a clause");
            assert_eq!(read.range(), clause.range(), "{text:?}");
            assert_eq!(read.tokens().len(), clause.tokens().len(), "{text:?}");
        }
        assert!(matches!(reader.next_clause(), Ok(None)), "{text:?}");
    }
    assert!(whole > 10_000, "{whole} texts without a fault");
}

/// Whether `text` holds nothing but blanks, line ends, comments, semicolons and
/// continuation characters.
fn only_separators(text: &str) -> bool {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        rest = if rest.starts_with("--") {
            &rest[rest.find(['\r', '\n']).unwrap_or(rest.len())..]
        } else if rest.starts_with("/*") {
            after_comment(rest)
        } else if " \t\r\n;,-".contains(first) {
            &rest[1..]
        } else {
            return false;
        };
    }
    true
}

/// What follows the comment that `text` starts with.
fn after_comment(text: &str) -> &str {
    let mut rest = &text[2..];
    while !rest.starts_with("*/") {
        rest = if rest.starts_with("/*") {
            after_comment(rest)
        } else {
            let first = rest.chars().next().expect("a comment ends");
            &rest[first.len_utf8()..]
        };
    }
    &rest[2..]
}

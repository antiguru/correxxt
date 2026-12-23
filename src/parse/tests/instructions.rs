//! What the cases don't show of the reading of instructions: the state after it, bodies
//! that follow each other, and texts that are long or deep.

use std::ops::Range;
use std::thread;

use correxxt_parse::{
    Bounds, CatchCode, CodeBody, ExprParser, InstructionKind, LanguageLevel, LoopKind, ParseError,
    ProgramSource, SourceKind, Tokens, TriggerPlace, keywords, read_body, shown_clause,
};

/// What `read` answers for the first body of `text`, with a check of its expressions.
fn with_body<T>(
    text: impl Into<Vec<u8>>,
    kind: SourceKind,
    read: impl FnOnce(&CodeBody) -> T,
) -> Result<T, ParseError> {
    let text = text.into();
    let length = text.len();
    let source = ProgramSource::new(text, kind);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let body = read_body(&mut tokens.reader(), &mut ExprParser::new(&mut symbols))?;
    let bounds = Bounds {
        text: length,
        symbols: symbols.len(),
    };
    assert_eq!(body.check(bounds), Ok(()));
    Ok(read(&body))
}

fn body(text: impl Into<Vec<u8>>) -> CodeBody {
    with_body(text, SourceKind::Program, CodeBody::clone).expect("no error")
}

/// The code, the subcode, the values and the shown part of the error that `text` has.
fn error_in(text: &str, kind: SourceKind) -> (u16, u16, Vec<String>, String) {
    let error = with_body(text, kind, |_| ()).expect_err("an error");
    let values = error
        .inserts()
        .iter()
        .map(|value| String::from_utf8_lossy(value).into_owned());
    let shown = text[error.clause()].to_owned();
    (error.code(), error.sub(), values.collect(), shown)
}

fn error(text: &str) -> (u16, u16, Vec<String>, String) {
    error_in(text, SourceKind::Program)
}

fn values<const N: usize>(values: [&str; N]) -> Vec<String> {
    values.map(str::to_owned).to_vec()
}

/// A stack that a recursion over blocks would overflow.
const SMALL_STACK: usize = 256 << 10;

/// Runs `test` on a small stack, so that nothing in it may recurse over what it reads.
fn on_small_stack(test: impl FnOnce() + Send + 'static) {
    thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(test)
        .expect("a thread")
        .join()
        .expect("no panic");
}

/// How many blocks, branches or clauses the long texts have. A reading that goes through all
/// of them for each one would not end in the time of a test.
const MANY: usize = 200_000;

// Where a body ends.

#[test]
fn the_reader_stands_before_the_directive_that_ends_a_body() {
    let text = "say 1\n::routine a\nsay 2; say 3\n::routine b\n::routine c\nl: nop";
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols);
    let mut found = Vec::new();
    loop {
        let body = read_body(&mut reader, &mut parser).expect("no error");
        found.push((body.instructions.len(), body.labels.len()));
        let Some(directive) = reader.next_clause().expect("no fault") else {
            break;
        };
        found.push((directive.range().start, 0));
    }
    let directives: Vec<_> = text.match_indices("::").map(|(at, _)| (at, 0)).collect();
    let [a, b, c] = directives[..] else {
        panic!("three directives");
    };
    assert_eq!(found, [(1, 0), a, (2, 0), b, (0, 0), c, (2, 1)]);
}

#[test]
fn a_body_starts_with_its_own_expressions_labels_and_variables() {
    let text = "expose v; x: guard on when v = 1\n::method b\nexpose w; guard on when w";
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols);
    let first = read_body(&mut reader, &mut parser).expect("no error");
    reader
        .next_clause()
        .expect("no fault")
        .expect("a directive");
    let second = read_body(&mut reader, &mut parser).expect("no error");
    assert_eq!(first.labels.len(), 1);
    assert!(second.labels.is_empty());
    assert_eq!(watched(&first), values(["V"]));
    assert_eq!(watched(&second), values(["W"]));
    assert_eq!(second.exprs.len(), 1);
}

#[test]
fn a_guard_sees_no_variable_that_another_body_exposed() {
    let text = "expose v\n::method b\nguard on when v";
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols);
    read_body(&mut reader, &mut parser).expect("no error");
    reader
        .next_clause()
        .expect("no fault")
        .expect("a directive");
    let error = read_body(&mut reader, &mut parser).expect_err("nothing to watch");
    assert_eq!((error.code(), error.sub()), (99, 913));
}

#[test]
fn a_text_without_an_instruction_has_an_empty_body() {
    for text in ["", "\n\n", ";;", "/* nothing */", "-- nothing"] {
        assert_eq!(body(text), CodeBody::default(), "{text:?}");
    }
}

#[test]
fn the_level_covers_every_body() {
    let level = |text: &str| {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        let mut symbols = keywords::symbols();
        let tokens = Tokens::scan(&source, &mut symbols);
        let mut reader = tokens.reader();
        let mut parser = ExprParser::new(&mut symbols).requiring_level();
        read_body(&mut reader, &mut parser).expect("no error");
        while reader.next_clause().expect("no fault").is_some() {
            read_body(&mut reader, &mut parser).expect("no error");
        }
        parser.required_level().expect("it was asked for").level()
    };
    let handler = "do; nop; catch syntax; end";
    assert_eq!(level("nop\n::routine a\nnop"), LanguageLevel::V6_05);
    assert_eq!(
        level(&format!("nop\n::routine a\n{handler}")),
        LanguageLevel::V6_07
    );
    assert_eq!(
        level(&format!("{handler}\n::routine a\nnop")),
        LanguageLevel::V6_07
    );
}

/// The variables that the last instruction, a GUARD, watches.
fn watched(body: &CodeBody) -> Vec<String> {
    let last = body.instructions.last().expect("an instruction");
    let InstructionKind::Guard(guard) = &last.kind else {
        panic!("no GUARD: {last:?}");
    };
    let names = guard.watched.iter();
    names
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

#[test]
fn a_guard_watches_each_variable_of_the_object_once() {
    let names = |text: &str| watched(&body(text));
    assert_eq!(
        names("expose a b. c; guard on when b.a.x.1 + a + b.2 + c + d"),
        values(["B.", "A", "C"])
    );
    assert_eq!(
        names("use local a s.; guard on when a + s.b + self + result + t.a"),
        values(["B", "T."])
    );
}

// What a report shows.

#[test]
fn shown_clause_goes_from_the_label_to_the_end() {
    let shown = |text: &str| -> Vec<String> {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        let mut symbols = keywords::symbols();
        let tokens = Tokens::scan(&source, &mut symbols);
        let mut reader = tokens.reader();
        let mut shown = Vec::new();
        while reader.next_clause().expect("no fault").is_some() {
            let part: Range<usize> = shown_clause(&reader);
            shown.push(text[part].to_owned());
        }
        shown
    };
    assert_eq!(shown("say 1; say 2\n"), ["say 1;", "say 2"]);
    assert_eq!(shown("a: say 1; b"), ["a: say 1;", "say 1;", "b"]);
    assert_eq!(shown("say 1,\n 2 -- end\nb"), ["say 1,\n 2 -- end", "b"]);
}

#[test]
fn a_semicolon_in_a_comment_ends_no_clause_of_a_report() {
    assert_eq!(
        error("if 1 /* ; */\nsay 2").3,
        "say 2",
        "the clause in place of the THEN"
    );
    let (code, sub, _, shown) = error("if a then nop /* x; */ then b");
    assert_eq!((code, sub), (21, 901));
    assert_eq!(shown, "if a then nop /* x; */ then b");
}

// Which parts belong together, where only a combination shows it.

#[test]
fn a_label_ends_an_if_for_an_else() {
    let (code, sub, found, _) = error("if a then nop\nx: else nop");
    assert_eq!((code, sub, found), (47, 3, values(["ELSE"])));
    assert_eq!(body("if a then nop\nx:\ny: nop").labels.len(), 2);
}

#[test]
fn a_named_leave_goes_no_further_than_its_finally() {
    let leave = |name: &str, inner: &str| {
        format!(
            "do label a; nop; finally; do label b; nop; finally; \
             do label {inner}; leave {name}; end; end; end"
        )
    };
    assert_eq!(body(leave("c", "c")).instructions.len(), 11);
    assert_eq!(body(leave("a", "a")).instructions.len(), 11);
    for name in ["a", "b", "other"] {
        let (code, sub, found, _) = error(&leave(name, "c"));
        assert_eq!((code, sub, &*found[0]), (99, 951, "LEAVE"), "{name}");
    }
}

#[test]
fn a_block_that_is_closed_can_not_be_left_from_a_finally() {
    let (code, sub, ..) = error("do; nop; finally; do label a; end; leave a; end");
    assert_eq!((code, sub), (99, 951));
    let (code, sub, ..) = error("do; nop; finally; do i = 1; end; iterate; end");
    assert_eq!((code, sub), (99, 951));
    // Outside of the FINALLY nothing is checked here.
    let text = "do; nop; finally; do label a; end; end; leave a; leave";
    assert_eq!(body(text).instructions.len(), 8);
}

#[test]
fn a_clause_that_only_looks_like_a_message_leaves_no_node_behind() {
    // Each is a command, and its term was read once to find that out.
    assert_eq!(
        body("a~b(1, 2) c").exprs.len(),
        body("say a~b(1, 2) c").exprs.len()
    );
    assert_eq!(
        body("a[1] + 2").exprs.len(),
        body("say a[1] + 2").exprs.len()
    );
}

#[test]
fn an_interpret_takes_no_label_and_shows_its_last_clause() {
    let (code, sub, found, _) = error_in("x: nop", SourceKind::Interpret);
    assert_eq!((code, sub, found), (47, 1, values(["X"])));
    let (code, sub, _, shown) = error_in("do; say 1", SourceKind::Interpret);
    assert_eq!((code, sub, &*shown), (14, 1, "say 1"));
    // In a program there is a line after the last one, which the report shows here.
    let text = "do; if a then if b then nop";
    let (code, sub, _, shown) = error_in(text, SourceKind::Interpret);
    assert_eq!((code, sub, &*shown), (14, 1, "nop"));
    let (code, sub, _, shown) = error(text);
    assert_eq!((code, sub, &*shown), (14, 1, ""));
}

#[test]
fn a_return_code_of_catch_is_a_number_or_a_string() {
    for condition in ["error", "failure"] {
        let catch = |code: &str| format!("do; catch {condition} {code}; end");
        for (code, found) in [
            (".1e", ".1E"),
            ("1e", "1E"),
            ("1.e", "1.E"),
            (".1e+", ".1E"),
            ("1x", "1X"),
        ] {
            let shown = format!("catch {condition} {code};");
            let expected = (35, 1, values([found]), shown);
            assert_eq!(error(&catch(code)), expected);
        }
        for (code, read) in [(".1e5", ".1E5"), ("1e+5", "1E+5"), ("'.1e'", ".1e")] {
            let body = body(catch(code));
            let InstructionKind::Catch(catch) = &body.instructions[1].kind else {
                panic!("no CATCH");
            };
            let read = CatchCode::Literal(read.as_bytes().into());
            assert_eq!(catch.conditions[0].code, Some(read), "{code}");
        }
    }
}

// Texts whose errors depend on what stands next to each other.

/// Checks the error of each text: its code, subcode, values, and the part that the report
/// shows. That part tells the line, too.
fn check_errors(rows: &[(&str, (u16, u16), &[&str], &str)]) {
    for &(text, (code, sub), found, shown) in rows {
        let found = found.iter().map(|&value| value.to_owned()).collect();
        let expected = (code, sub, found, shown.to_owned());
        assert_eq!(error(text), expected, "{text}");
        let part = with_body(text, SourceKind::Program, |_| ()).expect_err(text);
        assert_eq!(part.clause().start, text.rfind(shown).unwrap(), "{text}");
    }
}

#[test]
fn an_exponent_without_digits_is_a_position_in_a_template() {
    let body = body("parse arg a .5e");
    let InstructionKind::Parse(parse) = &body.instructions[0].kind else {
        panic!("no PARSE");
    };
    let [Some(part)] = &parse.template[..] else {
        panic!("one part");
    };
    assert_eq!(part.targets.len(), 1);
    assert!(matches!(part.place, TriggerPlace::At(_)));
}

#[test]
fn a_default_of_use_arg_is_one_term() {
    // instr.use.default
    for text in [
        "use arg a=.b~c",
        "use arg a=1 b",
        "use arg a=1 + 2",
        "use arg a='x' b",
        "use arg a=(1) b",
        "use strict arg a[1]=1 2",
    ] {
        check_errors(&[(text, (35, 930), &[], text)]);
    }
    check_errors(&[
        ("use arg a b", (46, 903), &["B"], "use arg a b"),
        ("use arg a = b c", (35, 1), &["B"], "use arg a = b c"),
        ("use arg a = b~c", (35, 1), &["B"], "use arg a = b~c"),
    ]);
}

#[test]
fn a_directive_comes_in_place_of_a_then() {
    // instr.if.syntax
    check_errors(&[
        ("if 1\n::routine x", (18, 1), &["1"], "::routine x"),
        ("if 1;\n\n::routine x", (18, 1), &["1"], "::routine x"),
        ("if 1; ::routine x", (18, 1), &["1"], "::routine x"),
        (
            "select\nwhen 1\n::routine x",
            (18, 2),
            &["2"],
            "::routine x",
        ),
        ("nop\nif 1\nsay 2", (18, 1), &["2"], "say 2"),
        ("nop\nif 1;", (18, 1), &["2"], "if 1;"),
        (
            "if 1 -\n::routine x",
            (35, 1),
            &["::"],
            "if 1 -\n::routine x",
        ),
    ]);
}

#[test]
fn a_directive_may_follow_a_keyword_that_ends_its_clause() {
    // dir.index.directive, lex.clauses.implied
    let select = "select; when 1 then nop; otherwise";
    for between in [" ", " -\n", " ,\n", " /* c */ ", ";", "\n", " -- c\n"] {
        let end = format!("{between}::routine x");
        check_errors(&[
            (&format!("if 1 then{end}"), (14, 3), &["1"], "then"),
            (
                &format!("select; when 1 then{end}"),
                (14, 3),
                &["1"],
                "then",
            ),
            (&format!("x: if 1 then{end}"), (14, 3), &["1"], "then"),
            (
                &format!("if 1 then nop; else{end}"),
                (14, 4),
                &["1"],
                "else",
            ),
            (&format!("{select}{end}"), (14, 901), &["1"], "otherwise"),
            (&format!("do; finally{end}"), (14, 1), &["1"], "finally"),
            (&format!("loop; finally{end}"), (14, 5), &["1"], "finally"),
            (&format!("select; finally{end}"), (14, 2), &["1"], "finally"),
        ]);
    }
    check_errors(&[
        ("x: ::routine x", (35, 1), &["::"], "x: ::routine x"),
        (
            "say 1 -\n::routine x",
            (35, 1),
            &["::"],
            "say 1 -\n::routine x",
        ),
        (
            "do; catch any ::routine x",
            (21, 904),
            &["::"],
            "catch any ::routine x",
        ),
    ]);
}

#[test]
fn a_keyword_that_ends_its_clause_is_shown_without_what_follows() {
    let select = "select; when 1 then nop; otherwise";
    for after in [";", " -", " /* c */", " -- c"] {
        check_errors(&[
            (&format!("{select}{after}"), (14, 901), &["1"], "otherwise"),
            (&format!("do; finally{after}"), (14, 1), &["1"], "finally"),
            (&format!("loop; finally{after}"), (14, 5), &["1"], "finally"),
            (
                &format!("select; finally{after}"),
                (14, 2),
                &["1"],
                "finally",
            ),
        ]);
    }
    // At the end of the program a THEN and an ELSE are shown with it, and so are others.
    check_errors(&[
        ("if 1 then;", (14, 3), &["1"], "if 1 then;"),
        (
            "if 1 then nop; else /* c */",
            (14, 4),
            &["1"],
            "else /* c */",
        ),
        ("do; catch any;", (14, 1), &["1"], "catch any;"),
        ("do; nop;", (14, 1), &["1"], "nop;"),
    ]);
}

#[test]
fn label_and_counter_before_an_equal_sign_are_no_options() {
    let equal: &[&str] = &["=="];
    for text in [
        "do label == 1",
        "loop label == 1",
        "do counter == 1",
        "do label x == 1",
        "do x == 1",
    ] {
        check_errors(&[(text, (35, 1), equal, text)]);
    }
    check_errors(&[("select label == 1", (20, 918), &[], "select label == 1")]);
    assert_eq!(body("do label = 1 to 2; end label").instructions.len(), 2);
}

#[test]
fn a_label_may_follow_an_if_in_a_when() {
    // lex.clauses.label
    let labels = |text: &str| {
        let body = body(text);
        let labels: Vec<_> = body.labels.into_values().collect();
        labels
    };
    for (text, at) in [
        ("select\nwhen 1 then if 1 then nop\nlab:\nend", &[6][..]),
        (
            "select\nwhen 1 then\nif 1 then nop\nlab:\nwhen 2 then nop\nend",
            &[6],
        ),
        (
            "select\nwhen 1 then if 1 then nop\nlab:\notherwise\nend",
            &[6],
        ),
        ("select case 1\nwhen 1 then if 1 then nop\nlab:\nend", &[6]),
        ("select\nwhen 1 then if 1 then nop\nl1:\nl2:\nend", &[6, 7]),
        ("select\nwhen 1 then if 1 then nop\nl1: l2:\nend", &[6, 7]),
        (
            "select\nwhen 1 then if 1 then if 2 then nop\nlab:\nend",
            &[8],
        ),
        (
            "select\nwhen 1 then if 1 then nop; else if 2 then nop\nlab:\nend",
            &[10],
        ),
        ("select\nwhen 1 then if 1 then do\nend\nlab:\nend", &[7]),
    ] {
        assert_eq!(labels(text), at, "{text}");
    }
    check_errors(&[
        (
            "select\nwhen 1 then if 1 then nop\nlab:\nelse nop\nend",
            (47, 3),
            &["ELSE"],
            "else nop",
        ),
        (
            "select\nwhen 1 then if 1 then nop\nlab:\nnop\nend",
            (7, 2),
            &["1"],
            "nop",
        ),
        (
            "select\nwhen 1 then if 1 then nop\nlab:",
            (14, 2),
            &["1"],
            "",
        ),
    ]);
    for text in [
        "select\nwhen 1 then nop\nlab:\nend",
        "select\nwhen 1 then do\nend\nlab:\nend",
        "select\nwhen 1 then if 1 then nop\nelse nop\nlab:\nend",
        "select\nlab:\nwhen 1 then nop\nend",
    ] {
        check_errors(&[(text, (47, 4), &["LAB"], "lab:")]);
    }
    let text = "select\nwhen 1 then lab: nop\nend";
    assert_eq!((error(text).0, error(text).1), (47, 4));
}

#[test]
fn control_goes_past_a_label_after_an_if_in_a_when() {
    let body = body("select\nwhen 1 then if a then nop\nlab:\nwhen 2 then nop\nend\nnop");
    // SELECT, WHEN, THEN, IF, THEN, NOP, the label, WHEN, THEN, NOP, END, NOP.
    assert_eq!(false_target(&body, 3), Some(6));
    let InstructionKind::When {
        false_target, exit, ..
    } = body.instructions[1].kind
    else {
        panic!("no WHEN");
    };
    assert_eq!((false_target, exit), (Some(7), Some(11)));
}

#[test]
fn a_symbol_before_a_colon_may_be_a_namespace() {
    // instr.call.qualified
    check_errors(&[
        ("call on :", (20, 922), &[";"], "call on :"),
        ("call off :", (20, 922), &[";"], "call off :"),
        ("call on ::", (20, 911), &[], "call on ::"),
        ("call on ,", (20, 911), &[], "call on ,"),
        ("call on", (20, 911), &[], "call on"),
        ("signal on :", (20, 911), &[], "signal on :"),
        ("signal off :", (20, 912), &[], "signal off :"),
    ]);
    for text in [
        "arg a. :",
        "pull a. :",
        "parse arg a. :",
        "parse var a b. :",
        "parse value 1 with a. :",
        "use arg a. :",
        "arg a.b :",
    ] {
        check_errors(&[(text, (20, 923), &[], text)]);
    }
    for (text, found) in [("arg a :", ":"), ("arg (a) :", ":"), ("arg a. ::", "::")] {
        check_errors(&[(text, (38, 1), &[found], text)]);
    }
}

// Long and deep texts.

#[test]
fn blocks_nest_as_deep_as_the_text_goes() {
    on_small_stack(|| {
        for open in ["do; ", "loop; ", "do i = 1; ", "select; when a then "] {
            let text = open.repeat(MANY) + "nop; " + &"end; ".repeat(MANY);
            let body = body(text);
            let last = body.instructions.len() - 1;
            assert_eq!(
                body.instructions[last].kind,
                InstructionKind::End {
                    name: None,
                    block: Some(0)
                }
            );
        }
    });
}

#[test]
fn branches_nest_as_deep_as_the_text_goes() {
    on_small_stack(|| {
        let ifs = body("if a then ".repeat(MANY) + "nop\nsay 1");
        assert_eq!(ifs.instructions.len(), 2 * MANY + 2);
        for at in [0, 2, 2 * MANY - 2] {
            assert_eq!(false_target(&ifs, at), Some(2 * MANY + 1), "{at}");
        }

        // Every ELSE belongs to the innermost IF that has none.
        let elses = body("if a then ".repeat(MANY) + "nop; " + &"else nop; ".repeat(MANY));
        assert_eq!(false_target(&elses, 2 * MANY - 2), Some(2 * MANY + 1));
        assert_eq!(false_target(&elses, 0), Some(4 * MANY - 1));
        assert_eq!(then_exit(&elses, 2 * MANY + 1), Some(2 * MANY + 3));
        assert_eq!(then_exit(&elses, 4 * MANY - 1), None);

        let chain = body("if a then nop; else ".repeat(MANY) + "nop; say 1");
        assert_eq!(chain.instructions.len(), 4 * MANY + 2);
        for at in [3, 7, 4 * MANY - 1] {
            assert_eq!(then_exit(&chain, at), Some(4 * MANY + 1), "{at}");
        }
    });
}

fn false_target(body: &CodeBody, at: usize) -> Option<usize> {
    match body.instructions[at].kind {
        InstructionKind::If { false_target, .. } => false_target,
        ref other => panic!("no IF: {other:?}"),
    }
}

fn then_exit(body: &CodeBody, at: usize) -> Option<usize> {
    match body.instructions[at].kind {
        InstructionKind::Else { then_exit } => then_exit,
        ref other => panic!("no ELSE: {other:?}"),
    }
}

#[test]
fn a_long_select_leaves_from_every_when() {
    let body = body(format!(
        "select; {} otherwise; end; nop",
        "when a then nop; ".repeat(MANY)
    ));
    let after = body.instructions.len() - 1;
    let InstructionKind::Select { whens, end, .. } = &body.instructions[0].kind else {
        panic!("a SELECT first");
    };
    assert_eq!((whens.len(), *end), (MANY, Some(after - 1)));
    for (number, &when) in whens.iter().enumerate() {
        let InstructionKind::When {
            false_target, exit, ..
        } = body.instructions[when].kind
        else {
            panic!("no WHEN at {when}");
        };
        assert_eq!(
            (when, false_target, exit),
            (3 * number + 1, Some(when + 3), Some(after))
        );
    }
}

#[test]
fn finallys_nest_as_deep_as_the_text_goes() {
    on_small_stack(|| {
        // Each LEAVE has a loop of its own, and must not look for it through all blocks.
        let open = "do label a; finally; do label b forever; leave b; end; ";
        let body = body(open.repeat(MANY) + &"end; ".repeat(MANY));
        assert_eq!(body.instructions.len(), 6 * MANY);

        let one_leave = "do label a; finally; ".repeat(MANY) + "leave a; " + &"end; ".repeat(MANY);
        let error = with_body(one_leave, SourceKind::Program, |_| ()).expect_err("it leaves");
        assert_eq!((error.code(), error.sub()), (99, 951));
    });
}

#[test]
fn many_labels_in_a_row_are_read_in_proportion() {
    let labels: String = (0..MANY).map(|number| format!("l{number}: ")).collect();
    let after_deep_ifs = "if a then ".repeat(MANY) + "nop\n" + &labels;
    assert_eq!(body(labels).labels.len(), MANY);
    assert_eq!(body(after_deep_ifs).labels.len(), MANY);
}

#[test]
fn long_lists_and_templates_are_read_in_proportion() {
    let names = "a (b) ".repeat(MANY);
    let InstructionKind::Drop { variables } = &body(format!("drop {names}")).instructions[0].kind
    else {
        panic!("no DROP");
    };
    assert_eq!(variables.len(), 2 * MANY);

    let template = "a . 'x' b, ".repeat(MANY);
    let body = body(format!("parse arg {template} c"));
    let InstructionKind::Parse(parse) = &body.instructions[0].kind else {
        panic!("no PARSE");
    };
    assert_eq!(parse.template.len(), 3 * MANY + 1);
    let targets = |part: usize| parse.template[part].as_ref().map(|part| part.targets.len());
    assert_eq!(
        [targets(0), targets(1), targets(2)],
        [Some(2), Some(1), None]
    );
}

#[test]
fn an_error_at_the_end_of_a_long_line_is_read_in_proportion() {
    // The report starts at the first IF, which is found from the last clause.
    let text = "if a then ".repeat(MANY);
    let length = text.len();
    let error = with_body(text, SourceKind::Program, |_| ()).expect_err("nothing after THEN");
    assert_eq!((error.code(), error.sub()), (14, 3));
    assert_eq!(error.clause(), 0..length);
}

#[test]
fn a_loop_over_a_message_term_names_its_variable() {
    let body = body("do i over a~b while c; end i");
    let InstructionKind::Do(header) = &body.instructions[0].kind else {
        panic!("no DO");
    };
    let LoopKind::Over { control, .. } = header.kind else {
        panic!("no OVER: {header:?}");
    };
    assert_eq!(header.label, Some(control));
    assert!(header.conditional.is_some());
}

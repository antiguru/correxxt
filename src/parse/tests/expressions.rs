//! What the cases don't show of the reading of expressions: the state after it, texts that
//! are long or deep, and the methods that no case names.

use std::thread;

use correxxt_inventory::errors;
use correxxt_parse::{
    Bounds, ExprId, ExprParser, Exprs, LanguageLevel, MAX_EXPR_DEPTH, NodeKind, ParseError,
    ProgramSource, Reader, SourceKind, SymbolTable, TokenKind, Tokens, keywords,
};

/// Lets `read` read the first clause of `text`, and answers what it does with the tree and
/// the symbols then.
fn with_clause<T>(
    text: impl Into<Vec<u8>>,
    read: impl FnOnce(&mut ExprParser<'_>, &mut Reader<'_>) -> T,
) -> (T, Exprs, SymbolTable) {
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    reader.next_clause().expect("no fault").expect("a clause");
    let mut parser = ExprParser::new(&mut symbols);
    let result = read(&mut parser, &mut reader);
    let exprs = parser.end_body(|_| false);
    (result, exprs, symbols)
}

/// The shape of the only expression in `text`, after checking the tree.
fn shape(text: &str) -> String {
    let (root, exprs, symbols) = with_clause(text, |parser, reader| {
        parser.expression(reader, &[]).expect("no error")
    });
    let root = root.expect("an expression");
    check(&exprs, text.len(), &symbols, [root]);
    exprs.shape(root, &symbols)
}

fn check(
    exprs: &Exprs,
    length: usize,
    symbols: &SymbolTable,
    roots: impl IntoIterator<Item = ExprId>,
) {
    let bounds = Bounds {
        text: length,
        symbols: symbols.len(),
    };
    assert_eq!(exprs.check(bounds, roots), Ok(()));
}

fn code(error: &ParseError) -> (u16, u16) {
    (error.code(), error.sub())
}

/// Reads `text` as one expression on a stack of `stack` bytes and answers how many nodes it
/// has, or the error.
fn read_on_stack(text: String, stack: usize) -> Result<usize, (u16, u16)> {
    let run = move || {
        let length = text.len();
        let (root, exprs, symbols) =
            with_clause(text, |parser, reader| parser.expression(reader, &[]));
        let root = root.map_err(|error| code(&error))?.expect("an expression");
        check(&exprs, length, &symbols, [root]);
        Ok(exprs.len())
    };
    thread::Builder::new()
        .stack_size(stack)
        .spawn(run)
        .expect("a thread")
        .join()
        .expect("no panic")
}

/// The stack that a program is read on.
const PROGRAM_STACK: usize = 512 << 20;
/// A stack that a recursion over a long expression would overflow.
const SMALL_STACK: usize = 256 << 10;

/// `count` times `open`, then `middle`, then `count` times `close`.
fn nested(open: &str, middle: &str, close: &str, count: usize) -> String {
    [&open.repeat(count), middle, &close.repeat(count)].concat()
}

#[test]
fn every_bracket_nests_up_to_the_limit_and_no_deeper() {
    // expr.index.nesting
    for (open, close, nodes) in [
        ("(", ")", 0),
        ("f(", ")", 1),
        ("a[", "]", 2),
        ("a~b(", ")", 2),
    ] {
        for stack in [PROGRAM_STACK, SMALL_STACK] {
            let deepest = nested(open, "1", close, MAX_EXPR_DEPTH);
            assert_eq!(
                read_on_stack(deepest, stack),
                Ok(1 + nodes * MAX_EXPR_DEPTH),
                "{open}"
            );
            let too_deep = nested(open, "1", close, MAX_EXPR_DEPTH + 1);
            assert_eq!(read_on_stack(too_deep, stack), Err((11, 1)), "{open}");
        }
    }
}

#[test]
fn different_brackets_count_together_and_closed_ones_do_not() {
    let half = MAX_EXPR_DEPTH / 2;
    let mixed = |more: &str, end: &str| {
        let inner = nested("f(", &format!("{more}1{end}"), ")", half);
        nested("(", &inner, ")", half)
    };
    assert!(read_on_stack(mixed("", ""), SMALL_STACK).is_ok());
    assert_eq!(read_on_stack(mixed("a[", "]"), SMALL_STACK), Err((11, 1)));
    let beside = "(1)".repeat(MAX_EXPR_DEPTH + 1);
    assert!(read_on_stack(beside, SMALL_STACK).is_ok());
}

#[test]
fn the_parentheses_that_a_caller_asks_for_count_for_the_depth() {
    type Read = fn(&mut ExprParser<'_>, &mut Reader<'_>) -> Result<(), ParseError>;
    let reads: [Read; 3] = [
        |parser, reader| parser.parenthesized(reader).map(drop),
        |parser, reader| parser.constant_expression(reader).map(drop),
        |parser, reader| parser.parenthesized_arguments(reader).map(drop),
    ];
    for read in reads {
        let (result, ..) = with_clause(nested("(", "1", ")", MAX_EXPR_DEPTH), read);
        assert_eq!(result, Ok(()));
        let (result, ..) = with_clause(nested("(", "1", ")", MAX_EXPR_DEPTH + 1), read);
        assert_eq!(result.map_err(|error| code(&error)), Err((11, 1)));
    }
}

#[test]
fn a_million_parts_side_by_side_are_not_nested() {
    let many = 1_000_000;
    for (start, part, end, nodes) in [
        // Operators that are applied one after the other, and those that wait.
        ("1", "+1", "", 2 * many + 1),
        ("a", " a", "", 2 * many + 1),
        ("1", "|1=1", "", 4 * many + 1),
        ("", "\\", "1", many + 1),
        ("", "- ", ">a~b", many + 2),
        ("a", "~b", "", many + 1),
        (">a", "~b(1)", "", 2 * many + 1),
        ("a", "[1]", "", 2 * many + 1),
        ("f(1", ",1", ")", many + 2),
        ("f(1", ",", ")", 2),
        ("f(", ",", "1)", many + 2),
        ("a~b(", ",", ")", 2),
        ("(", ",", ")", many + 2),
        ("1", ",1", "", many + 2),
    ] {
        let text = [start, &part.repeat(many), end].concat();
        assert_eq!(read_on_stack(text, SMALL_STACK), Ok(nodes), "{part}");
    }
}

#[test]
fn a_million_values_and_arguments_are_read() {
    let many = 1_000_000;
    let (values, ..) = with_clause(["1", &",1".repeat(many)].concat(), |parser, reader| {
        parser.values(reader, &[]).expect("no error")
    });
    assert_eq!(values.len(), many + 1);
    let (arguments, ..) = with_clause(["1", &",".repeat(many)].concat(), |parser, reader| {
        parser.arguments(reader).expect("no error")
    });
    assert_eq!(arguments.len(), 1);
}

#[test]
fn a_node_covers_what_it_was_read_from() {
    let text = "a + f(1, 2) || -b~c:d(3)[4], (5)";
    let (root, exprs, symbols) = with_clause(text, |parser, reader| {
        parser.expression(reader, &[]).expect("no error")
    });
    let root = root.expect("an expression");
    check(&exprs, text.len(), &symbols, [root]);
    let texts: Vec<&str> = exprs
        .subtree(root)
        .filter(|node| !matches!(exprs.node(node.id()).kind(), NodeKind::Constant(_)))
        .map(|node| &text[node.span()])
        .collect();
    assert_eq!(
        texts,
        [
            "a",
            "f(1, 2)",
            "a + f(1, 2)",
            "b",
            "d",
            "b~c:d(3)",
            "b~c:d(3)[4]",
            "-b~c:d(3)[4]",
            "a + f(1, 2) || -b~c:d(3)[4]",
            "a + f(1, 2) || -b~c:d(3)[4], (5",
        ]
    );
}

#[test]
fn prefix_operators_before_a_reference_apply_before_its_messages() {
    // expr.terms.message.reference
    assert_eq!(shape("- b~c"), r#"(u- (msg~ B "C"))"#);
    let reference = shape("1 + - + >a~b[2] * 3");
    let grouped = shape("1 + (- + (>a))~b[2] * 3");
    assert_eq!(reference, grouped);
    assert_ne!(shape("-(>a~b)"), shape("->a~b"));
}

#[test]
fn a_keyword_ends_an_expression_inside_the_messages_to_a_reference() {
    // expr.terms.message.reference
    let read = |text: &str| {
        let (result, ..) = with_clause(text, |parser, reader| {
            parser.expression(reader, &[keywords::TO]).map(drop)
        });
        result.map_err(|error| code(&error))
    };
    for text in [">a~to", ">a~b(1)~to", ">a[1]~~to", "1 + - >a~b~to"] {
        assert_eq!(read(text), Err((19, 909)), "{text}");
    }
    assert_eq!(read(">a~b:to"), Err((20, 917)));
    for text in [
        "a~to",
        "a~b:to",
        "(>a)~to",
        "(>a~to)",
        "f(>a~b:to)",
        ">a~'to'",
    ] {
        assert_eq!(read(text), Ok(()), "{text}");
    }
}

#[test]
fn a_message_that_is_not_there_leaves_no_trace() {
    // None of these is a term with a message outside of its parentheses.
    for text in [
        "f(gc(1), 2) + 1",
        "(a~b)",
        "'s'",
        "(1, 2) = 3",
        "a",
        "-a~b",
        ">x + 1",
    ] {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        let mut symbols = keywords::symbols();
        let tokens = Tokens::scan(&source, &mut symbols);
        let mut reader = tokens.reader();
        reader.next_clause().expect("no fault");
        let start = reader.position();
        let mut parser = ExprParser::new(&mut symbols).requiring_level();
        assert_eq!(parser.message(&mut reader), Ok(None), "{text}");
        assert!(reader.position() == start, "{text}");
        assert!(parser.exprs().is_empty(), "{text}");
        let level = parser.required_level().expect("collected").level();
        assert_eq!(level, LanguageLevel::V6_05, "{text}");
    }
}

#[test]
fn an_error_leaves_nothing_in_the_tree() {
    for text in ["1 + gc() + (2", "1, gc(), )", "'s'(1,,'t'~x(", "f(,,,]"] {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        let mut symbols = keywords::symbols();
        let tokens = Tokens::scan(&source, &mut symbols);
        let mut reader = tokens.reader();
        reader.next_clause().expect("no fault");
        let mut parser = ExprParser::new(&mut symbols).requiring_level();
        assert!(parser.expression(&mut reader, &[]).is_err(), "{text}");
        assert!(parser.exprs().is_empty(), "{text}");
        let level = parser.required_level().expect("collected").level();
        assert_eq!(level, LanguageLevel::V6_05, "{text}");
    }
}

#[test]
fn the_parser_goes_on_after_an_error() {
    let source = ProgramSource::new(b"1 + (2; 3 + 4".to_vec(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols);
    reader.next_clause().expect("no fault");
    assert!(parser.expression(&mut reader, &[]).is_err());
    reader.next_clause().expect("no fault");
    let root = parser.expression(&mut reader, &[]).expect("no error");
    let shape = parser.exprs().shape(root.expect("one"), parser.symbols());
    assert_eq!(shape, "(+ 3 4)");
}

/// The list in the parentheses at the start of `text`, `_` for an omitted item, and what
/// comes after it.
fn list_in_parentheses(text: &str) -> Result<(Vec<String>, String), (u16, u16)> {
    let ((items, rest), exprs, symbols) = with_clause(text, |parser, reader| {
        let items = parser.parenthesized_arguments(reader);
        let rest = reader.peek().map_or(text.len(), |token| token.start());
        (items, text[rest..].to_owned())
    });
    let items = items.map_err(|error| code(&error))?;
    check(
        &exprs,
        text.len(),
        &symbols,
        items.iter().flatten().copied(),
    );
    let items = items.into_iter().map(|item| match item {
        Some(item) => exprs.shape(item, &symbols),
        None => "_".to_owned(),
    });
    Ok((items.collect(), rest))
}

#[test]
fn arguments_in_parentheses_are_a_list_with_omitted_items() {
    let list = |text| {
        let (items, rest) = list_in_parentheses(text).expect("no error");
        (items.join("; "), rest)
    };
    assert_eq!(list("(1,,2)"), ("1; _; 2".into(), "".into()));
    assert_eq!(
        list("(a b, (1, 2)) x"),
        ([shape("a b"), shape("(1, 2)")].join("; "), "x".into())
    );
    assert_eq!(list("(,1,,)"), ("_; 1".into(), "".into()));
    assert_eq!(list("(,,) then"), ("".into(), "then".into()));
    assert_eq!(list("()()"), ("".into(), "()".into()));
}

#[test]
fn arguments_in_parentheses_have_the_errors_of_parentheses() {
    for (text, expected) in [
        ("(1, 2", (36, 901)),
        ("(", (36, 901)),
        ("(1 ]", (37, 901)),
        ("(]", (37, 901)),
        ("(1, 2 + )", (35, 1)),
        ("(-, 2)", (35, 901)),
        ("(1, ())", (35, 1)),
        ("(f(1)", (36, 901)),
    ] {
        let found = list_in_parentheses(text).err();
        assert_eq!(found, Some(expected), "{text}");
    }
}

#[test]
fn an_error_names_the_line_and_the_clause() {
    let text = "a = 1; say b,\n  || (c";
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    reader.next_clause().expect("no fault");
    reader.next_clause().expect("no fault");
    reader.next_token();
    let mut parser = ExprParser::new(&mut symbols);
    let error = parser.expression(&mut reader, &[]).expect_err("an error");
    assert_eq!(code(&error), (36, 901));
    assert_eq!(error.inserts(), [b"6".to_vec(), b"2".to_vec()]);
    assert_eq!(error.clause(), 7..7);
}

#[test]
fn an_error_in_an_interpret_text_names_the_line_of_the_interpret() {
    let source = ProgramSource::interpret(b"f(1".to_vec(), 12);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    reader.next_clause().expect("no fault");
    let mut parser = ExprParser::new(&mut symbols);
    let error = parser.expression(&mut reader, &[]).expect_err("an error");
    assert_eq!(error.inserts(), [b"2".to_vec(), b"12".to_vec()]);
}

#[test]
fn a_missing_condition_raises_the_error_of_the_caller_with_its_values() {
    for text in ["", "a, , b", "a, then"] {
        let (error, ..) = with_clause(format!("x {text}"), |parser, reader| {
            reader.next_token();
            let until = [keywords::THEN];
            parser
                .condition(reader, &until, errors::E35_935, ["WHILE", "DO"])
                .expect_err("an error")
        });
        assert_eq!(code(&error), (35, 935), "{text}");
        assert_eq!(error.inserts(), [b"WHILE".to_vec(), b"DO".to_vec()]);
    }
}

#[test]
fn an_operator_goes_on_a_symbol_and_an_expression() {
    // lex.clauses.assignment.op
    let text = "x += 1, 2";
    let (sum, exprs, symbols) = with_clause(text, |parser, reader| {
        let name = *reader.next_token().expect("a name");
        let Some(TokenKind::Assignment(op)) = reader.next_token().map(|token| token.kind()) else {
            panic!("an assignment operator");
        };
        let variable = parser.symbol(&name);
        let value = parser.expression(reader, &[]).expect("no error");
        parser.binary(op, variable, value.expect("an expression"))
    });
    check(&exprs, text.len(), &symbols, [sum]);
    assert_eq!(exprs.shape(sum, &symbols), shape("x + (1, 2)"));
    assert_eq!(exprs.node(sum).span(), 0..text.len());
}

#[test]
fn a_variable_of_any_kind_passes_the_check_and_no_other_symbol_does() {
    for (text, expected) in [
        ("a", None),
        ("a.", None),
        ("a.b.1", None),
        ("1a", Some(((31, 2), "1A"))),
        (".a", Some(((31, 3), ".A"))),
        (".5", Some(((31, 3), ".5"))),
        (".", Some(((31, 3), "."))),
    ] {
        let (result, ..) = with_clause(text, |parser, reader| {
            let token = reader.peek().expect("a token");
            parser.check_variable(reader, token)
        });
        let found = result.err();
        assert_eq!(found.as_ref().map(code), expected.map(|(code, _)| code));
        if let (Some(error), Some((_, name))) = (found, expected) {
            assert_eq!(error.inserts(), [name.as_bytes()]);
        }
    }
}

#[test]
fn a_message_shows_every_token_as_it_is_defined() {
    let text = "aB.c 'x''y' '41'x + ||= \\>> ( ) [ ] , : a :: ~ b ~~ .";
    let (shown, ..) = with_clause(text, |parser, reader| {
        let mut shown = Vec::new();
        while let Some(token) = reader.next_token() {
            shown.push(parser.shown(reader, Some(token)));
        }
        shown.push(parser.shown(reader, None));
        shown.join(&b' ')
    });
    assert_eq!(
        String::from_utf8_lossy(&shown),
        "AB.C x'y A + ||= \\>> ( ) [ ] , : A :: ~ B ~~ . ;"
    );
}

#[test]
fn one_message_name_has_one_selector_in_all_bodies_of_a_program() {
    let source = ProgramSource::new(b"a~len('x'); b~'Len'".to_vec(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols);
    let bodies: Vec<(Exprs, ExprId)> = (0..2)
        .map(|_| {
            reader.next_clause().expect("no fault");
            let root = parser.expression(&mut reader, &[]).expect("no error");
            (parser.end_body(|_| false), root.expect("an expression"))
        })
        .collect();
    let names: Vec<_> = bodies
        .iter()
        .map(|(exprs, root)| match exprs.node(*root).kind() {
            NodeKind::Message { name, .. } => name,
            _ => panic!("a message"),
        })
        .collect();
    assert_eq!(names[0].bytes(), b"LEN");
    assert!(correxxt_parse::Selector::same(names[0], names[1]));
}

#[test]
fn the_labels_of_a_body_decide_the_level_when_it_ends() {
    // env.invocation.rexxc.required-level
    let source = ProgramSource::new(b"gc() beep(); gc()".to_vec(), SourceKind::Program);
    let mut symbols = keywords::symbols();
    let tokens = Tokens::scan(&source, &mut symbols);
    let mut reader = tokens.reader();
    let mut parser = ExprParser::new(&mut symbols).requiring_level();
    let mut levels = Vec::new();
    for labels in [["GC", "BEEP"], ["BEEP", "X"]] {
        reader.next_clause().expect("no fault");
        parser.expression(&mut reader, &[]).expect("no error");
        parser.end_body(|name| labels.iter().any(|label| label.as_bytes() == name));
        levels.push(parser.required_level().expect("collected").level());
    }
    assert_eq!(levels, [LanguageLevel::V6_05, LanguageLevel::V6_06]);
}

/// Pieces of texts that come together in every order.
const PIECES: [&str; 40] = [
    "a", "b.", "c.d", "1", ".e", "'s'", "then", "to", "(", ")", "[", "]", ",", ":", "::", "~",
    "~~", "+", "-", "\\", "*", "**", "=", "<", ">", "||", "&", "|", "+=", " ", " ", " ", "f(",
    "a~b", "a[", "(a", ">x", "g()", "1)", "~c:d",
];

#[test]
fn any_text_gives_a_sound_tree_or_an_error() {
    // A linear congruential generator (Knuth, volume 2, section 3.2.1).
    let mut state: u64 = 1;
    let mut random = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).expect("31 bits") % below
    };
    let mut read = 0;
    for _ in 0..100_000 {
        let length = 1 + random(10);
        let mut text = "x ".to_owned();
        text.extend((0..length).map(|_| PIECES[random(PIECES.len())]));
        let until = [keywords::THEN];
        let method = random(8);
        let (roots, exprs, symbols) = with_clause(text.as_str(), |parser, reader| {
            reader.next_token();
            let one = |read: Option<ExprId>| read.into_iter().collect::<Vec<_>>();
            let is_parenthesis = reader
                .peek()
                .is_some_and(|next| next.kind() == TokenKind::LeftParenthesis);
            match method {
                0 => parser.expression(reader, &until).map(one),
                1 => parser
                    .condition(reader, &until, errors::E35_918, [])
                    .map(|root| vec![root]),
                2 => parser.values(reader, &until),
                3 => parser.constant_expression(reader).map(one),
                4 => parser.message(reader).map(one),
                5 => parser.target(reader).map(one),
                6 if is_parenthesis => parser.parenthesized(reader).map(one),
                7 if is_parenthesis => parser
                    .parenthesized_arguments(reader)
                    .map(|items| items.into_iter().flatten().collect()),
                _ => parser
                    .arguments(reader)
                    .map(|items| items.into_iter().flatten().collect()),
            }
        });
        let roots = roots.unwrap_or_default();
        read += usize::from(!roots.is_empty());
        check(&exprs, text.len(), &symbols, roots);
    }
    assert!(read > 5_000, "{read} texts were read");
}

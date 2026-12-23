//! Reading whole programs: what the cases in `cases/` don't show.

use correxxt_parse::{
    AnnotationTarget, AttributeStyle, ConstantValue, Directive, DirectiveKind, LanguageLevel,
    PARSER_STACK_BYTES, PackageOption, ParseError, Program, ProgramSource, SourceKind,
    parse_interpret, parse_known_program, parse_lines, parse_program, program_from,
    program_from_with_language_level, with_parser_stack,
};

fn read(text: &str) -> Program {
    parse_program(text.into()).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}

/// The code, the subcode and the values of an error.
type Shown = (u16, u16, Vec<String>);

fn shown(error: &ParseError) -> Shown {
    let values = error
        .inserts()
        .iter()
        .map(|value| String::from_utf8_lossy(value).into_owned());
    (error.code(), error.sub(), values.collect())
}

fn error(text: &str) -> Shown {
    shown(&parse_program(text.into()).expect_err(text))
}

fn expected(code: u16, sub: u16, values: &[&str]) -> Shown {
    let values = values.iter().map(|&value| value.to_owned());
    (code, sub, values.collect())
}

#[test]
fn a_program_is_read_in_a_time_that_its_length_explains() {
    // Each of these would take minutes if one directive cost time for all before it.
    const MANY: usize = 100_000;
    let mut text = String::from("::class first\n");
    for number in 0..MANY {
        text += &format!("::method m{number}; nop\n");
    }
    for number in 0..MANY {
        text += &format!("::class c{number}\n::constant k {number}\n");
    }
    for number in 0..MANY {
        text += &format!("::routine r{number} external 'library a'\n::annotate routine r0 a 1\n");
    }
    assert_eq!(read(&text).directives.len(), 1 + 5 * MANY);

    // The last one fails, and the ones before it that name a library are kept.
    text += "::frob";
    let source = ProgramSource::new(text.into(), SourceKind::Program);
    let rejected = program_from(source).expect_err("no such directive");
    assert_eq!(shown(&rejected.error), expected(99, 916, &[]));
    assert_eq!(rejected.binds.len(), MANY);
}

#[test]
fn a_directive_may_have_any_number_of_parts() {
    const MANY: usize = 100_000;
    let text = format!(
        "::class c inherit{}\n::annotate class c{}\n::options{}",
        " n:o".repeat(MANY),
        " a -1".repeat(MANY),
        " digits 5".repeat(MANY),
    );
    let program = read(&text);
    let [class, annotate, options] = &program.directives[..] else {
        panic!("three directives");
    };
    assert!(matches!(&class.kind, DirectiveKind::Class(class) if class.inherit.len() == MANY));
    assert!(matches!(
        &annotate.kind,
        DirectiveKind::Annotate(annotate) if annotate.annotations.len() == MANY
    ));
    assert!(matches!(&options.kind, DirectiveKind::Options(options) if options.len() == MANY));
}

#[test]
fn blocks_and_values_may_be_nested_deeply() {
    const DEEP: usize = 40_000;
    let text = format!(
        "::class c\n::constant k {}1{}\n::method m\n{}{}",
        "(".repeat(DEEP),
        ")".repeat(DEEP),
        "do\n".repeat(DEEP),
        "end\n".repeat(DEEP),
    );
    let directives = with_parser_stack(|| read(&text).directives.len());
    assert_eq!(directives.expect("a thread"), 3);
}

#[test]
fn work_runs_on_a_large_stack_and_may_borrow() {
    /// Uses more than a kilobyte of stack for each step.
    fn descend(steps: usize) -> u64 {
        let frame = std::hint::black_box([1_u8; 1024]);
        match steps {
            0 => 0,
            _ => u64::from(frame[steps % 1024]) + descend(steps - 1),
        }
    }
    let steps = PARSER_STACK_BYTES / 8 / 1024;
    let answer = with_parser_stack(|| descend(steps)).expect("a thread");
    assert_eq!(usize::try_from(answer), Ok(steps));
}

#[test]
fn a_panic_of_the_work_goes_on_with_its_value() {
    let panic = std::panic::catch_unwind(|| with_parser_stack(|| std::panic::panic_any(5_u8)));
    assert_eq!(panic.expect_err("a panic").downcast_ref(), Some(&5_u8));
}

#[test]
fn the_ways_to_read_a_text_agree() {
    let lines: [&[u8]; 3] = [b"say 1", b"::routine r", b"nop"];
    let program = parse_lines(&lines).expect("a program");
    assert_eq!(program.source.kind(), SourceKind::Lines);
    assert_eq!(program.main.instructions.len(), 1);
    assert_eq!(program.directives[0].clause_span, 6..17);
    // No byte in a line ends it.
    let lines: [&[u8]; 1] = [b"::routine r; nop\n::routine s"];
    assert_eq!(
        parse_lines(&lines)
            .map(|_| ())
            .map_err(|error| error.code()),
        Err(13)
    );

    let program = parse_known_program(b"::class c\n::class c".to_vec()).expect("a known program");
    assert_eq!(program.directives.len(), 2);

    let fragment = parse_interpret(b"nop; nop".to_vec()).expect("a text for INTERPRET");
    assert_eq!(fragment.source.kind(), SourceKind::Interpret);
    assert_eq!(fragment.body.instructions.len(), 2);
}

#[test]
fn directives_share_the_symbols_of_the_program() {
    let program = read("::requires a namespace deep\n::class c\n::constant k (deep)");
    let DirectiveKind::Requires(requires) = &program.directives[0].kind else {
        panic!("a REQUIRES");
    };
    let namespace = requires.namespace.expect("a namespace");
    assert_eq!(program.symbols.name(namespace), "DEEP");
    let DirectiveKind::Constant(constant) = &program.directives[2].kind else {
        panic!("a CONSTANT");
    };
    let ConstantValue::Expression { exprs, .. } = &constant.value else {
        panic!("an expression");
    };
    assert_eq!(exprs.len(), 1);
}

#[test]
fn an_option_counts_for_the_level_also_when_another_takes_it_back() {
    let level = |text: &str| {
        let source = ProgramSource::new(text.into(), SourceKind::Program);
        program_from_with_language_level(source).expect(text).1
    };
    assert_eq!(level("::options digits 5"), LanguageLevel::V6_05);
    assert_eq!(level("::options numeric noinherit"), LanguageLevel::V6_06);
    // dir.constant.expression.labels: the label is that of another body.
    assert_eq!(
        level("beep: nop\n::class c\n::constant k (beep(1, 1))"),
        LanguageLevel::V6_07
    );
}

#[test]
fn a_target_is_kept_and_shown_in_upper_case() {
    // dir.annotate.target
    let program = read("::routine 'Mixed'\n::annotate routine 'mixed' a 1");
    let DirectiveKind::Annotate(annotate) = &program.directives[1].kind else {
        panic!("an ANNOTATE");
    };
    assert_eq!(
        annotate.target,
        AnnotationTarget::Routine(b"MIXED".as_slice().into())
    );
    assert_eq!(
        error("::annotate Routine 'mixed'"),
        expected(99, 945, &["routine", "MIXED"])
    );
}

#[test]
fn an_attribute_is_found_by_the_names_of_its_methods() {
    // dir.annotate.kind
    let annotated = |option: &str, name: &str| {
        let text = format!("::attribute p{option}\n::annotate attribute {name} a 1");
        parse_program(text.into()).map_err(|error| shown(&error))
    };
    for (option, name) in [
        ("", "p"),
        ("", "'p='"),
        (" get", "p"),
        (" set", "p"),
        (" set", "'p='"),
    ] {
        assert!(annotated(option, name).is_ok(), "{option} {name}");
    }
    assert_eq!(
        annotated(" get", "'p='").expect_err("no method P="),
        expected(99, 945, &["attribute", "P="])
    );
    assert_eq!(
        error("::method 'p='\n::annotate attribute p a 1"),
        expected(99, 945, &["attribute", "P"])
    );
}

#[test]
fn what_is_no_name_of_a_class_is_shown() {
    // dir.class.options
    for (text, sub, found) in [
        ("::class c metaclass +", 906, "+"),
        ("::class c subclass", 907, ";"),
        ("::class c mixinclass (", 913, "("),
        ("::class c inherit a + b", 908, "+"),
        ("::class c inherit + b", 908, "+"),
        ("::class c inherit 'a':b", 908, ":"),
    ] {
        assert_eq!(error(text), expected(19, sub, &[found]), "{text}");
    }
}

#[test]
fn options_without_a_value_show_what_stands_there() {
    // dir.options.numeric, dir.options.trace, dir.attribute.delegate
    for (text, code, sub, found) in [
        ("::options digits", 19, 917, ";"),
        ("::options fuzz (", 19, 918, "("),
        ("::options trace", 19, 919, ";"),
        ("::options trace -1", 19, 919, "-"),
        ("::options form", 20, 925, ";"),
        ("::attribute a delegate", 20, 926, ";"),
        ("::attribute a external", 19, 905, ";"),
    ] {
        assert_eq!(error(text), expected(code, sub, &[found]), "{text}");
    }
}

#[test]
fn a_trace_setting_is_refused_by_its_letter() {
    // dir.options.trace
    assert_eq!(error("::options trace '?x'"), expected(24, 1, &["x"]));
    assert_eq!(error("::options trace '??xyz'"), expected(24, 1, &["x"]));
    assert_eq!(error("::options trace ' n'"), expected(24, 1, &[" "]));
}

#[test]
fn the_namespace_rexx_is_refused_before_what_follows_it() {
    // dir.requires.namespace
    assert_eq!(
        error("::requires a namespace rexx junk"),
        expected(99, 944, &[])
    );
    assert_eq!(
        error("::requires a namespace b junk"),
        expected(25, 904, &["JUNK"])
    );
}

#[test]
fn a_constant_of_no_class_is_named_in_upper_case() {
    // dir.constant.floating
    assert_eq!(
        error("::constant 'Mixed' (1)"),
        expected(99, 906, &["MIXED"])
    );
}

#[test]
fn a_sign_needs_a_number() {
    // dir.constant.value, dir.annotate.value
    for (value, found) in [("-", "-"), ("- 5a", "-5A"), ("+ .", "+."), ("+ x", "+")] {
        assert_eq!(
            error(&format!("::constant c {value};")),
            expected(19, 916, &[&value[..1]]),
        );
        assert_eq!(
            error(&format!("::annotate package a {value};")),
            expected(19, 923, &[found]),
        );
    }
}

#[test]
fn digits_and_fuzz_have_up_to_18_digits() {
    // dir.options.numeric, dir.options.fuzz
    let largest = "999999999999999999";
    let program = read(&format!("::options digits {largest}"));
    let digits = largest.parse().unwrap_or(usize::MAX);
    assert_eq!(
        program.directives[0].kind,
        DirectiveKind::Options(vec![PackageOption::Digits(digits)])
    );
    assert_eq!(
        error(&format!("::options digits {largest} fuzz {largest}")),
        expected(33, 1, &[largest, largest])
    );
    let larger = "1000000000000000000";
    assert_eq!(
        error(&format!("::options fuzz {larger}")),
        expected(26, 6, &[larger])
    );
}

#[test]
fn a_name_of_a_variable_has_up_to_250_characters() {
    // dir.attribute.name, lex.symbols.length
    let longest = "a".repeat(250);
    read(&format!("::attribute '{longest}'"));
    let longer = format!("{longest}a");
    assert_eq!(
        error(&format!("::attribute '{longer}'")),
        expected(99, 925, &[&longer])
    );
}

#[test]
fn an_attribute_has_a_body_when_a_label_follows() {
    // dir.attribute.getset
    let has_body = |text: &str| {
        let program = read(text);
        let [Directive { kind, .. }] = &program.directives[..] else {
            panic!("one directive");
        };
        let DirectiveKind::Attribute(attribute) = kind else {
            panic!("an ATTRIBUTE");
        };
        assert_eq!(attribute.style, AttributeStyle::Get);
        attribute.body.is_some()
    };
    assert!(has_body("::attribute a get\nlab:"));
    assert!(!has_body("::attribute a get; ; /* c */"));
}

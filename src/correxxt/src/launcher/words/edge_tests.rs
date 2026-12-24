//! Words that are no text, are cut, or stand where another one decides about them.

use super::*;

fn read_all(words: &[&[u8]]) -> Command {
    read(&words.iter().map(|word| word.to_vec()).collect::<Vec<_>>())
}

fn run(words: &[&[u8]]) -> Run {
    match read_all(words) {
        Command::Run(run) => run,
        other => panic!("{words:?}: {other:?}"),
    }
}

fn directive_of(words: &[&[u8]]) -> Vec<u8> {
    run(words).options.expect("a string of options").directive
}

/// `env.invocation.program`, `env.invocation.arguments`
#[test]
fn words_that_are_no_text_are_kept() {
    let run = run(&[b"-\xff", b"\xff\xfe", b"\xed\xa0\x80"]);
    assert_eq!(run.program, Program::File(b"\xff\xfe".to_vec()));
    assert_eq!(run.arguments, [b"\xed\xa0\x80"]);
    assert_eq!(run.first_index, 2);
}

/// `env.invocation.words`
#[test]
fn an_empty_word_is_a_program_name() {
    assert_eq!(run(&[b"", b"-v"]).program, Program::File(Vec::new()));
    assert_eq!(run(&[b"-e", b"", b"-v"]).program, Program::Text(Vec::new()));
}

/// `env.invocation.version`
#[test]
fn a_word_that_an_option_takes_is_no_option_word() {
    assert_eq!(run(&[b"-e", b"-v"]).program, Program::Text(b"-v".to_vec()));
    assert_eq!(directive_of(&[b"-o", b"-v", b"p"]), b"::OPTIONS -v");
    assert_eq!(read_all(&[b"-o", b"-v"]), Command::Usage);
    assert_eq!(read_all(&[b"-o", b"-e", b"-v"]), Command::Version);
}

/// `env.invocation.optstring`
#[test]
fn only_the_byte_after_the_o_makes_the_options_hold_for_every_program() {
    let every = |word: &[u8]| {
        run(&[word, b"x", b"p"])
            .options
            .expect("a string of options")
            .every_program
    };
    assert!(every(b"-OD"));
    assert!(every(b"-odx"));
    assert!(!every(b"-oxd"));
    // The last one decides, about the string and the letter.
    let last = run(&[b"-od", b"x", b"-o", b"y", b"p"]).options;
    assert_eq!(
        last,
        Some(Options {
            directive: b"::OPTIONS y".to_vec(),
            every_program: false,
        })
    );
}

/// `env.invocation.optstring`
#[test]
fn a_directive_is_cut_after_511_bytes() {
    let as_given = [b"  ::options ".as_slice(), &[b' '; 600]].concat();
    assert_eq!(directive_of(&[b"-o", &as_given, b"p"]), as_given[..511]);
    // 10 bytes stand before the string, so the cut is inside its last character.
    let split = [&[b' '; 500], "é".as_bytes()].concat();
    let directive = directive_of(&[b"-o", &split, b"p"]);
    assert_eq!(directive.len(), 511);
    assert_eq!(directive.last(), Some(&0xc3));
}

/// `env.invocation.optstring`
#[test]
fn the_byte_after_the_first_one_that_is_no_blank_decides() {
    for (string, directive) in [
        (&b":"[..], &b"::OPTIONS :"[..]),
        (b" a", b"::OPTIONS  a"),
        (b": :", b"::OPTIONS : :"),
        (b"ab:", b"::OPTIONS ab:"),
        (b"  ", b"::OPTIONS   "),
        // A tab is the first byte that is no blank.
        (b"\t:", b"\t:"),
        (b"\t::", b"\t::"),
        (b"\t\t::", b"::OPTIONS \t\t::"),
    ] {
        assert_eq!(directive_of(&[b"-o", string, b"p"]), directive);
    }
}

/// `env.invocation.optstring`
#[test]
fn an_empty_string_looks_at_the_word_after_it() {
    assert_eq!(directive_of(&[b"-o", b"", b":p"]), b"");
    assert_eq!(directive_of(&[b"-o", b" ", b":p"]), b"::OPTIONS  ");
    assert_eq!(directive_of(&[b"-o", b"", b"", b":p"]), b"::OPTIONS ");
    assert_eq!(directive_of(&[b"-o", b"", b"-x", b":p"]), b"::OPTIONS ");
}

/// `env.invocation.rexxc.words`
#[test]
fn rexxc_reads_an_empty_word_as_a_name_but_not_as_a_flag() {
    let compile =
        |words: &[&[u8]]| read_rexxc(&words.iter().map(|word| word.to_vec()).collect::<Vec<_>>());
    let names = compile(&[b"", b""]).expect("two names");
    assert_eq!(
        (names.program, names.output),
        (Vec::new(), Some(Vec::new()))
    );
    assert_eq!(compile(&[b"a", b"-s", b""]), Err(Refused::Incorrect));
    // Its second byte is that of a flag, and its first is not.
    assert_eq!(compile(&[b"a", b"b", b"/s"]), Err(Refused::Incorrect));
    assert_eq!(compile(&[b"a", b"b", b"-\xff"]), Err(Refused::Incorrect));
}

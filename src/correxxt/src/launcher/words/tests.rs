use super::*;

fn words(words: &[&str]) -> Vec<Vec<u8>> {
    words.iter().map(|word| word.as_bytes().to_vec()).collect()
}

fn run(list: &[&str]) -> Run {
    match read(&words(list)) {
        Command::Run(run) => run,
        other => panic!("{list:?}: {other:?}"),
    }
}

fn options(list: &[&str]) -> Options {
    run(list).options.expect("a string of options")
}

#[test]
fn option_words_move_the_arguments_in_syscargs() {
    let run = run(&["-x", "-o", "digits 12", "p", "a", "-v"]);
    assert_eq!(run.program, Program::File(b"p".to_vec()));
    assert_eq!(run.arguments, words(&["a", "-v"]));
    assert_eq!(run.first_index, 4);
    assert!(!run.unbuffered);
}

#[test]
fn a_string_of_options_is_a_directive() {
    assert_eq!(
        options(&["-o", "digits 12", "p"]),
        Options {
            directive: b"::OPTIONS digits 12".to_vec(),
            every_program: false,
        }
    );
    assert!(options(&["-od", "digits 12", "p"]).every_program);
    for as_it_is in ["::options x", "  ::options x", "x:options"] {
        assert_eq!(
            options(&["-o", as_it_is, "p"]).directive,
            as_it_is.as_bytes()
        );
    }
    assert_eq!(
        options(&["-o", ":options", "p"]).directive,
        b"::OPTIONS :options"
    );
    assert_eq!(options(&["-o", &"d".repeat(600), "p"]).directive.len(), 511);
}

#[test]
fn the_text_of_a_program_takes_every_word_after_it() {
    let run = run(&["-e", "say 1", "-e", "-v"]);
    assert_eq!(run.program, Program::Text(b"say 1".to_vec()));
    assert_eq!(run.arguments, words(&["-e", "-v"]));
}

#[test]
fn words_without_a_program() {
    for list in [
        &["-e"][..],
        &["-o"],
        &["-od"],
        &["-o", "digits 9"],
        &["-x"],
        &["-"],
        &["--"],
        &[],
    ] {
        assert_eq!(read(&words(list)), Command::Usage, "{list:?}");
    }
    for list in [
        &["-v"][..],
        &["-Version", "p"],
        &["-?", "-v"],
        &["-o", "x", "-v"],
    ] {
        assert_eq!(read(&words(list)), Command::Version, "{list:?}");
    }
}

#[test]
fn a_help_word_without_a_program_asks_for_help() {
    for list in [
        &["-h"][..],
        &["-H"],
        &["-help"],
        &["--help"],
        &["-x", "-u", "-h"],
    ] {
        assert_eq!(read(&words(list)), Command::Help, "{list:?}");
    }
    // A program named after one runs, as on ooRexx.
    let started = run(&["-h", "p", "--help"]);
    assert_eq!(started.program, Program::File(b"p".to_vec()));
    assert_eq!(started.arguments, words(&["--help"]));
    assert_eq!(started.first_index, 2);
    assert_eq!(
        run(&["--help", "-e", "say 1"]).program,
        Program::Text(b"say 1".to_vec())
    );
    for list in [&["-h", "-v"][..], &["-v", "--help"]] {
        assert_eq!(read(&words(list)), Command::Version, "{list:?}");
    }
    for list in [
        &["-h", "-e"][..],
        &["--help", "-o"],
        &["--HELP"],
        &["--helpme"],
    ] {
        assert_eq!(read(&words(list)), Command::Usage, "{list:?}");
    }
}

#[test]
fn unbuffered_is_an_option_word() {
    assert!(run(&["-u", "p"]).unbuffered);
    assert!(run(&["-U", "-e", "say 1"]).unbuffered);
    assert_eq!(run(&["-u", "p", "a"]).first_index, 2);
    assert!(!run(&["p", "-u"]).unbuffered);
}

#[test]
fn rexxc_takes_two_names_and_flags() {
    let compile = |list: &[&str]| read_rexxc(&words(list));
    assert_eq!(
        compile(&["a", "b", "-Sx", "-e"]),
        Ok(Compile {
            program: b"a".to_vec(),
            output: Some(b"b".to_vec()),
            silent: true,
            encode: true,
        })
    );
    assert_eq!(
        compile(&["-x"]).map(|compile| compile.program),
        Ok(b"-x".to_vec())
    );
    assert_eq!(
        compile(&["a", "-s"]).map(|compile| compile.output),
        Ok(None)
    );
    assert_eq!(compile(&[]), Err(Refused::NoWords));
    for list in [
        &["a", "-x"][..],
        &["a", "-"],
        &["a", "b", "c"],
        &["a", "-s", "b"],
        &["a", "", ""],
    ] {
        assert_eq!(compile(list), Err(Refused::Incorrect), "{list:?}");
    }
}

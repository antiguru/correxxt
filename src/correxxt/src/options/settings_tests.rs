//! What a program reads and changes with `Package~options`.

use super::{ESCALATABLE, OptionName, PackageOptions};
use crate::trace::{TraceMode, mode_from_setting};

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("option strings are ASCII")
}

/// Every name of up to three letters: those that `class.package.options.names` gives name an
/// option, in either case and with anything after them, and no other does.
#[test]
fn a_name_is_read_by_as_many_letters_as_tell_it_from_others() {
    let names = [
        ("A", OptionName::All),
        ("D", OptionName::Digits),
        ("E", OptionName::Condition(0)),
        ("FA", OptionName::Condition(1)),
        ("L", OptionName::Condition(2)),
        ("NOS", OptionName::Condition(3)),
        ("NOT", OptionName::Condition(4)),
        ("NOV", OptionName::Condition(5)),
        ("FO", OptionName::Form),
        ("FU", OptionName::Fuzz),
        ("I", OptionName::Initial),
        ("NU", OptionName::NumericInherit),
        ("P", OptionName::Prolog),
        ("R", OptionName::Reset),
        ("S", OptionName::SetOptions),
        ("T", OptionName::Trace),
        ("X", OptionName::Explicit),
    ];
    let letters = || b'A'..=b'Z';
    let given = (letters().map(|a| vec![a]))
        .chain(letters().flat_map(|a| letters().map(move |b| vec![a, b])))
        .chain(
            letters()
                .flat_map(|a| letters().flat_map(move |b| letters().map(move |c| vec![a, b, c]))),
        );
    for name in given {
        let expected = names
            .iter()
            .find(|(letters, _)| name.starts_with(letters.as_bytes()))
            .map(|(_, option)| *option);
        assert_eq!(OptionName::parse(&name), expected, "{name:?}");
        assert_eq!(OptionName::parse(&name.to_ascii_lowercase()), expected);
        let longer = [&name, b"?!".as_slice()].concat();
        assert_eq!(OptionName::parse(&longer), expected, "{longer:?}");
    }
    for name in [b"".as_slice(), b" D", b"5", b"N O", b"\xc6"] {
        assert_eq!(OptionName::parse(name), None, "{name:?}");
    }
}

#[test]
fn a_letter_sets_one_setting_and_no_other() {
    let start = PackageOptions::default();
    let trace = Some(TraceMode::NORMAL);
    let mut choices = vec![
        (OptionName::Form, b's', "SCIENTIFIC", b'e', "ENGINEERING"),
        (
            OptionName::NumericInherit,
            b'n',
            "NOINHERIT",
            b'i',
            "INHERIT",
        ),
        (OptionName::Prolog, b'p', "PROLOG", b'n', "NOPROLOG"),
    ];
    choices.extend((0..ESCALATABLE.len()).map(|index| {
        (
            OptionName::Condition(index),
            b'c',
            "CONDITION",
            b's',
            "SYNTAX",
        )
    }));
    for (which, first, initial, letter, changed) in choices {
        for (letter, first) in [
            (letter, first),
            (letter.to_ascii_uppercase(), first.to_ascii_uppercase()),
        ] {
            let mut options = start.clone();
            options.set_by_letter(which, letter).expect("a value");
            assert_eq!(text(options.value_of(which, trace)), changed);
            let words = |options: &PackageOptions| -> Vec<String> {
                text(options.to_options_string(trace))
                    .split(' ')
                    .map(String::from)
                    .collect()
            };
            let differing: Vec<_> = words(&start)
                .into_iter()
                .zip(words(&options))
                .filter(|(before, after)| before != after)
                .collect();
            assert_eq!(differing, [(initial.to_owned(), changed.to_owned())]);
            options.set_by_letter(which, first).expect("a value");
            assert_eq!(words(&options), words(&start));
        }
    }
}

/// The list of a refusal goes into a message, and the setting stays.
#[test]
fn a_refused_letter_names_the_values_and_changes_nothing() {
    for (which, list) in [
        (OptionName::All, "\"C[ondition] or S[yntax]\""),
        (OptionName::Condition(3), "\"C[ondition] or S[yntax]\""),
        (OptionName::Form, "\"E[ngineering] or S[cientific]\""),
        (OptionName::NumericInherit, "\"I[nherit] or N[oInherit]\""),
        (OptionName::Prolog, "\"N[oprolog] or P[rolog]\""),
    ] {
        for letter in *b"x 0\xe9" {
            let mut options = PackageOptions::default();
            let before = options.to_options_string(None);
            assert_eq!(options.set_by_letter(which, letter), Err(list));
            assert_eq!(options.to_options_string(None), before);
        }
    }
}

#[test]
fn all_conditions_are_written_and_set_together() {
    let mut options = PackageOptions::default();
    options
        .set_by_letter(OptionName::All, b'S')
        .expect("a value");
    options
        .set_by_letter(OptionName::Condition(2), b'C')
        .expect("a value");
    assert_eq!(
        text(options.value_of(OptionName::All, None)),
        "ERROR SYNTAX FAILURE SYNTAX LOSTDIGITS CONDITION NOSTRING SYNTAX NOTREADY SYNTAX \
         NOVALUE SYNTAX"
    );
    options
        .set_by_letter(OptionName::All, b'c')
        .expect("a value");
    assert_eq!(options.syntax, PackageOptions::default().syntax);
}

/// The setting of TRACE has its full name, without a question mark, and the interpreter's own
/// package has none.
#[test]
fn a_trace_setting_is_written_in_full() {
    let options = PackageOptions::default();
    for (setting, name) in [
        ("a", "ALL"),
        ("c", "COMMANDS"),
        ("e", "ERROR"),
        ("f", "FAILURE"),
        ("i", "INTERMEDIATES"),
        ("l", "LABELS"),
        ("n", "NORMAL"),
        ("o", "OFF"),
        ("r", "RESULTS"),
        ("?r", "RESULTS"),
        ("?", "NORMAL"),
    ] {
        let mode = mode_from_setting(setting.as_bytes()).expect("a setting");
        let answer = options.value_of(OptionName::Trace, Some(mode));
        assert_eq!(text(answer), name, "{setting}");
    }
    assert_eq!(text(options.value_of(OptionName::Trace, None)), "?n/a?");
    assert!(text(options.to_options_string(None)).ends_with(" PROLOG TRACE ?n/a?"));
}

/// `Package~options` puts the list of the values into the details of 93.914, spelled as the
/// setting has them.
#[test]
fn the_details_of_a_refused_value_list_the_values() {
    let source = b"\
package = .package~new('p', 'nop')
do name over 'form', 'prolog', 'numeric', 'all'
  call refused name
end
exit
refused: signal on syntax
  x = package~options(arg(1), 'x')
  return
syntax: say condition('o')~code condition('o')~additional[2]
  return
";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(
        text(outcome.stdout),
        "93.914 \"E[ngineering] or S[cientific]\"\n\
         93.914 \"N[oprolog] or P[rolog]\"\n\
         93.914 \"I[nherit] or N[oInherit]\"\n\
         93.914 \"C[ondition] or S[yntax]\"\n"
    );
}

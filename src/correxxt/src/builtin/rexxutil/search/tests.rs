use std::collections::HashSet;

use super::Digits;

fn printed(source: &str) -> String {
    let source = source.as_bytes().to_vec();
    let outcome = crate::run_program("/t.rex", source, crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

#[test]
fn every_choice_of_digits_comes_once() {
    for (count, choices) in [(0, 1), (1, 10), (2, 100), (5, 100_000)] {
        for _ in 0..20 {
            let all: Vec<Digits> = Digits::shuffled(count).collect();
            assert_eq!(all.len(), choices);
            assert!(
                all.iter()
                    .all(|digits| digits.0 < u64::try_from(choices).expect("a small number"))
            );
            assert_eq!(all.iter().collect::<HashSet<_>>().len(), choices);
        }
    }
}

#[test]
fn digits_go_to_their_places() {
    let mut name = *b"a??b?";
    Digits(120).put(&mut name, &[1, 2, 4]);
    assert_eq!(&name, b"a02b1");
}

/// The digits before a `..` don't matter for the name, so nine of them make one name and not a thousand
/// million to try.
#[test]
fn fillers_that_a_name_loses_are_not_tried() {
    let answer = printed(
        "say '['SysTempFileName('/tmp/?????????/..')']'\n\
         say SysTempFileName('/none-such/?????????/../a')\n",
    );
    assert_eq!(answer, "[]\n/none-such/a\n");
}

/// A digit in the name of a user: no user has any of these names, however many there are.
#[test]
fn a_filler_in_the_name_of_a_user_makes_no_name_without_the_user() {
    let answer = printed(
        "say '['SysTempFileName('~no-such-user?/a')']'\n\
         say '['SysTempFileName('~no-such-user?????????')']'\n",
    );
    assert_eq!(answer, "[]\n[]\n");
}

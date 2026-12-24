use crate::{Invocation, run_program};

/// What the program `source` prints.
fn output(source: &str) -> String {
    let outcome = run_program("/t.rex", source.as_bytes().to_vec(), Invocation::none());
    let errors = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{errors}");
    String::from_utf8(outcome.stdout).expect("ASCII output")
}

#[test]
fn a_number_is_the_reversed_member_of_the_sequence() {
    // The definition, with exact arithmetic instead of wrapping.
    let mut expected = String::new();
    for seed in [0u64, 7, 999_999_999_999_999_999] {
        let mut member = u128::from(u64::MAX - seed);
        for n in 1..=16 + 13 {
            member = (25_214_903_917 * member + 11) % (1 << 64);
            if n > 13 {
                let binary = format!("{member:064b}");
                let reversed: String = binary.chars().rev().collect();
                let number = u64::from_str_radix(&reversed, 2).expect("64 digits");
                expected += &format!("{}\n", i128::from(number % 1_000_000_000) - 5);
            }
        }
    }
    let source = "do seed over .array~of(0, 7, '999999999999999999')\n\
         say random(-5, 999999994, seed)\n\
         do 15; say random(-5, 999999994); end\n\
         end\n";
    assert_eq!(output(source), expected);
}

#[test]
fn a_refused_range_takes_its_number_and_a_refused_argument_does_not() {
    let source = "all = random(1, 99999, 3)\n\
         do 5; all = all random(1, 99999); end\n\
         call bad '2, 1, 3'; call ok 2\n\
         call bad '1, 1000000001'; call ok 4\n\
         call bad '1, 2, -1'; call bad \"'x'\"; call bad \"1, 'x'\"; call bad '1, 2, 3, 4'; call ok 5\n\
         exit\n\
         ok: say random(1, 99999) == word(all, arg(1)); return\n\
         bad: signal on syntax name caught; interpret 'x = random('arg(1)')'\n\
         say 'no error'; return\n\
         caught: return\n";
    assert_eq!(output(source), "1\n1\n1\n");
}

#[test]
fn sequences_without_a_seed_differ() {
    let source = "a = draw(); b = draw(); say a == b\n\
         ::routine draw\n\
         numbers = ''; do 8; numbers = numbers random(0, 999999999); end; return numbers\n";
    assert_eq!(output(source), "0\n");
}

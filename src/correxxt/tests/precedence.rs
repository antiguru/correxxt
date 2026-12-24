//! What the operators of an expression apply to, and in which order
//! (`r[expr.precedence]`): each row of `corpus/expr/precedence.tsv` is an
//! expression and its value or the number of its error on ooRexx.

use correxxt::{Invocation, run_program};

/// Prints a line for each row whose answer isn't the recorded one, then the number of rows.
const PROGRAM: &str = r#"
do row over .resources~rows
  parse var row expression '09'x kind '09'x want
  got = answer(expression)
  if got \== kind want then say expression': got' got', recorded' kind want
end
say .resources~rows~items
exit
answer: procedure
  parse arg expression
  signal on syntax
  a = 2; b = 3; c = 1; d = 4; s = 'xy'; t = '9'
  interpret 'value =' expression
  return 'OK' value
syntax:
  return 'ERR' rc
::resource rows
"#;

#[test]
fn every_recorded_expression_has_its_value() {
    let path = "../../corpus/expr/precedence.tsv";
    let table = std::fs::read_to_string(path).expect("the table is in the repository");
    let rows: Vec<&str> = table
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .collect();
    let source = format!("{PROGRAM}{}\n::END\n", rows.join("\n"));
    let outcome = run_program("/t.rex", source.into_bytes(), Invocation::none());
    let stdout = String::from_utf8_lossy(&outcome.stdout);
    assert!(!rows.is_empty());
    assert_eq!(stdout, format!("{}\n", rows.len()));
}

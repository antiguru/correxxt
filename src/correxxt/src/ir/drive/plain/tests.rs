//! That a run of plain clauses can't be told from the same clauses run one by
//! one: every program here runs both ways.

use std::cell::Cell;
use std::rc::Rc;

use super::{PLAIN_CLAUSES, PLAIN_REFUSALS, PLAIN_RUNS_ON};
use crate::scheduler::Posted;
use crate::{Activation, Interp, Invocation, Outcome, execute};

/// `f` with plain runs on or off.
fn with_runs<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let before = PLAIN_RUNS_ON.with(|runs| runs.replace(on));
    let answer = f();
    PLAIN_RUNS_ON.with(|runs| runs.set(before));
    answer
}

/// What `program` did, and how many of its clauses ran in plain runs.
fn outcome(program: &str, on: bool) -> (Outcome, usize) {
    with_runs(on, || {
        let before = PLAIN_CLAUSES.with(Cell::get);
        let outcome = execute(
            "/nonexistent/plain.rex",
            program.as_bytes().to_vec(),
            false,
            Invocation::none().with_deadline(std::time::Duration::from_secs(60)),
        );
        (outcome, PLAIN_CLAUSES.with(Cell::get) - before)
    })
}

/// Runs `program` both ways, which have to print the same and end the same,
/// and answers its standard output and how many clauses ran in plain runs.
#[track_caller]
fn same(program: &str) -> (String, usize) {
    let (runs, plain) = matching_outcomes(program);
    (String::from_utf8_lossy(&runs.stdout).into_owned(), plain)
}

#[track_caller]
fn matching_outcomes(program: &str) -> (Outcome, usize) {
    let (alone, none) = outcome(program, false);
    let (runs, plain) = outcome(program, true);
    assert_eq!(none, 0, "{program}");
    // Compare the bytes as well as providing readable diagnostics for Rexx
    // programs which print text.
    assert_eq!(runs.stdout, alone.stdout, "{program}");
    assert_eq!(runs.stderr, alone.stderr, "{program}");
    assert_eq!(runs.exit_code, alone.exit_code, "{program}");
    (runs, plain)
}

#[cfg(all(
    hegel_tests,
    target_os = "linux",
    target_pointer_width = "64",
    not(miri),
    not(loom)
))]
#[hegel::test(test_cases = 100)]
fn hegel_generated_plain_run_programs_match_the_driver(tc: hegel::TestCase) {
    use hegel::generators as gs;

    // All loops are finite. The first two passes warm the comparison with a
    // small integer. After pass two changes v, the third reaches that same
    // clause from a plain run with a value it cannot compare. The driver must
    // take the clause back from its opening and keep the observable tally q.
    // A mandatory generated branch and extra statements vary the clauses
    // around this hand-back without changing the loop's control variable.
    const GRAMMAR: &str = r#"
        start: setup head branch extra handback tail
        setup: "a = " digit "\nb = " digit "\nc = " digit "\nn = 0\nv = 1\nq = 0\n"
        head: "do i = 1 to " count "\n  a = a + 1\n  b = a\n  c = b\n"
        tail: "  say a b c n q y\nend\nsay 'done'\n"
        branch: "  if " condition " then n = n + 1\n  else n = n + 2\n"
        condition: relation | "(" relation ")" logical "(" relation ")"
        relation: atom comparison atom
        logical: " & " | " | " | " && "
        extra: statement | statement statement | statement statement statement
        statement: "  " variable " = " atom [" + " digit | " - " digit] "\n"
                 | branch
                 | "  nop\n"
        handback: "  x = a\n  y = x\n  if v = 1 then q = q + 1\n  else q = q + 2\n  if i = 2 then " change "\n"
        change: "v = '01'" | "v = 1.5" | "v = 'x'" | "drop v"
        atom: variable | digit | "+" digit | "-" digit
        variable: "a" | "b" | "c"
        comparison: " = " | " < " | " > " | " <= " | " >= "
        digit: "0" | "1" | "2" | "3" | "4" | "5"
        count: "4" | "5" | "6"
    "#;

    let program = tc.draw(gs::from_lark(GRAMMAR).max_size(768).max_depth(16));
    for (spelling, event) in [
        (" = ", "equality"),
        (" < ", "less than"),
        (" > ", "greater than"),
        (" <= ", "less or equal"),
        (" >= ", "greater or equal"),
    ] {
        if program.lines().any(|line| {
            if !line.ends_with(" then n = n + 1") {
                return false;
            }
            line.strip_prefix("  if ")
                .and_then(|line| line.split_once(" then "))
                .is_some_and(|(condition, _)| condition.contains(spelling))
        }) {
            tc.event(event);
        }
    }
    for (spelling, event) in [
        (" & ", "logical AND"),
        (" | ", "logical OR"),
        (" && ", "logical XOR"),
    ] {
        if program.contains(spelling) {
            tc.event(event);
        }
    }
    for (spelling, event) in [
        ("then v = '01'", "noncanonical integer"),
        ("then v = 1.5", "fraction"),
        ("then v = 'x'", "text"),
        ("then drop v", "unset variable"),
    ] {
        if program.contains(spelling) {
            tc.event(event);
        }
    }
    let before = PLAIN_REFUSALS.with(Cell::get);
    let (runs, plain) = matching_outcomes(&program);
    let refusals = PLAIN_REFUSALS.with(Cell::get) - before;
    assert!(refusals > 0, "no value refusal in:\n{program}");
    // Two runs of an invalid or prematurely terminated program are not
    // evidence. Check that every pass printed its state and that the whole
    // program ended normally.
    assert_eq!(runs.exit_code, 0, "{program}");
    assert!(runs.stderr.is_empty(), "{program}");
    assert!(runs.stdout.ends_with(b"done\n"), "{program}");
    let passes: usize = program
        .lines()
        .find_map(|line| line.strip_prefix("do i = 1 to "))
        .expect("literal loop bound")
        .parse()
        .expect("integer loop bound");
    assert_eq!(
        runs.stdout.iter().filter(|&&byte| byte == b'\n').count(),
        passes + 1,
        "{program}"
    );
    // Independently check the observable tally of the hand-back comparison.
    // Noncanonical '01' compares numerically equal; the other transitions
    // do not. The first two passes still see the small integer.
    let same_value = program.contains("then v = '01'");
    for (index, line) in std::str::from_utf8(&runs.stdout)
        .expect("the generated program prints numbers")
        .lines()
        .take(passes)
        .enumerate()
    {
        let pass = index + 1;
        let tally: usize = line
            .split_ascii_whitespace()
            .nth(4)
            .expect("the hand-back tally")
            .parse()
            .expect("integer hand-back tally");
        let expected = if same_value || pass <= 2 {
            pass
        } else {
            2 * pass - 2
        };
        assert_eq!(tally, expected, "pass {pass}: {program}");
    }
    assert!(plain >= 8, "only {plain} plain clauses:\n{program}");
}

#[test]
fn a_run_takes_the_clauses_that_only_read_compute_and_assign() {
    // Two passes, as the driver builds the constants.
    let (out, plain) = same(
        "do 2\n  a = 1\n  b = a + 2\n  nop\n  c = b * b - a\n  d = 'text'\n  e = d\nend\nsay a b c d e",
    );
    assert_eq!(out, "1 3 8 text text\n");
    // The loop's own header builds the 2, so the first pass leaves only the
    // clauses with the 1 and the text to the driver.
    assert_eq!(plain, 9, "the second pass's six clauses and three before");
}

/// A condition between small integers is part of a run, which goes on in the
/// branch it chooses and past the branch's end.
#[test]
fn a_run_follows_an_if_to_the_branch_it_chooses() {
    let (out, plain) = same(concat!(
        "n = 0; odd = 0; big = 0\n",
        "do i = 1 to 10\n",
        "  if i // 2 = 0 then n = n + 1\n",
        "  else odd = odd + i\n",
        "  if n >= 3 then if odd \\= 9 then big = big + 1\n",
        "  else big = big + 100\n",
        "  a = i\n",
        "  b = a\n",
        "end\n",
        "say n odd big a b\n",
    ));
    assert_eq!(out, "5 25 104 10 10\n");
    // Ten passes of an IF, a THEN or ELSE with its assignment, another IF and
    // the two assignments, and the first pass's until each constant is built.
    assert_eq!(plain, 76);
}

/// A `WHEN` whose condition doesn't hold leaves the run at the next one, and
/// what enters a branch is the driver's.
#[test]
fn a_run_goes_through_the_whens_that_do_not_hold() {
    let (out, plain) = same(concat!(
        "a = 0; b = 0; c = 0; d = 0\n",
        "do i = 1 to 12\n",
        "  m = i // 4\n",
        "  select\n",
        "    when m = 0 then a = a + 1\n",
        "    when m == 1 then b = b + 1\n",
        "    when m > 2 then do; c = c + 1; d = c; end\n",
        "    otherwise nop; nop\n",
        "  end\n",
        "end\n",
        "say a b c d m\n",
    ));
    assert_eq!(out, "3 3 3 3 0\n");
    assert_eq!(plain, 87);
}

/// The `DO` and the `END` of a block without a label are part of a run, so a
/// run goes into and past the block that an `IF` chooses. One with
/// a label or with CATCH or FINALLY clauses is the driver's.
#[test]
fn a_run_goes_through_a_block() {
    let program = |block: &str, end: &str| {
        format!(
            "a = 0; b = 0; c = 0\ndo i = 1 to 10\n  if i > 4 then do{block}\n    a = a + i\n    \
             do\n      b = a\n    end\n{end}  end\n  else do\n    c = c + i\n  end\nend\nsay a b c"
        )
    };
    let (out, plain) = same(&program("", ""));
    assert_eq!(out, "45 45 10\n");
    // Four passes of the IF, the ELSE, its DO, the assignment and the END, and
    // six of the IF, the THEN and its block with another inside, less the
    // clause that builds the 4.
    assert_eq!(plain, 4 * 5 + 6 * 8 - 1);
    for (block, end) in [
        (" label l", ""),
        ("", "  catch syntax\n    b = 1\n"),
        ("", "  finally\n    b = a\n"),
    ] {
        let (out, fewer) = same(&program(block, end));
        assert_eq!(out, "45 45 10\n", "{block}{end}");
        assert!(fewer < plain, "{block}{end}: {fewer}");
    }
    let (out, _) = same(
        "a = 0; b = 0\ndo 2\n  a = a + 1\n  do label l\n    b = a\n    leave l\n  end\nend\nsay a b",
    );
    assert_eq!(out, "2 2\n");
}

/// A `SIGNAL` or a `CALL` that lands inside a block leaves that block closed,
/// so its `END` raises, and the blocks after it are open again.
#[test]
fn the_end_of_a_block_that_a_landing_closed_raises() {
    for land in ["signal in", "call in"] {
        let (out, plain) = same(&format!(
            "signal on syntax\na = 1; b = a; c = b\ndo 3; a = 1; do; b = a; c = b; end; end\n\
             {land}\nsay 'not reached'\n\
             do\n  a = 2\n  if a = 1 then nop\n  in:\n  b = a\n  do; c = b; b = 5; end\n  c = b\nend\nsay 'nor here'\n\
             syntax: say sigl condition('o')~code a b c"
        ));
        assert_eq!(out, "13 10.1 1 5 5\n", "{land}");
        assert!(plain > 0);
    }
}

/// Operands that a run can't compare, `NUMERIC FUZZ`, and a condition that is
/// neither 0 nor 1 are the driver's.
#[test]
fn a_condition_that_needs_more_than_two_small_integers_is_the_drivers() {
    let (out, _) = same(concat!(
        "signal on syntax\n",
        "s = 'x'; h = 1.5; log = ''\n",
        "do i = 1 to 3\n",
        "  if s = 1 then log = log 'a'\n",
        "  if h > 1 then log = log 'b'\n",
        "  if s << 1 then log = log 'c'\n",
        "  if i << 2 then log = log 'd'\n",
        "  if i then log = log 'e'\n",
        "end\n",
        "syntax: say log condition('o')~code sigl\n",
    ));
    assert_eq!(out, " b d e b 34.1 8\n");
    // One clause under both settings in turn.
    let (out, plain) = same(concat!(
        "a = 123456789; b = 123456788; same = ''; other = ''\n",
        "do i = 1 to 4\n",
        "  fuzz = i // 2\n",
        "  numeric fuzz fuzz\n",
        "  if a = b then same = i\n",
        "  else other = i\n",
        "end\n",
        "say same other\n",
    ));
    assert_eq!(out, "3 4\n");
    assert_eq!(plain, 8);
}

/// Logical and prefix operators are part of a run, over comparisons, over the
/// integers 0 and 1, and over each other's answers.
#[test]
fn a_run_takes_logical_and_prefix_operators() {
    let (out, plain) = same(concat!(
        "numeric digits 5\n",
        "zero = 0; one = 1; list = ''\n",
        "do pass = 1 to 2\n",
        "  do i = 0 to 3\n",
        "    p = i // 2; q = i % 2\n",
        "    a = p & q; b = p | q; c = p && q\n",
        "    d = i > one & i < 3; e = \\p; f = \\(q = one)\n",
        "    g = -i; h = +i; j = i * -1 - -one; k = -(p | q)\n",
        "    if \\(p & q) | i = 3 && q then m = 'then'\n",
        "    else m = 'else'\n",
        "    n = pass\n",
        "    list = list a || b || c d || e || f g h j k m','\n",
        "  end\n",
        "end\n",
        "say list\n",
    ));
    let pass = " 000 011 0 0 1 0 then, 011 001 -1 1 0 -1 then, \
                011 110 -2 2 -1 -1 else, 110 000 -3 3 -2 -1 else,";
    assert_eq!(out, format!("{pass}{pass}\n"));
    // The second pass and the last two values of the first run whole: 15
    // clauses each, and the branch's end isn't one.
    assert!(plain >= 6 * 15, "{plain}");
}

/// An operand that a logical or prefix operator can't take from the run goes
/// to the driver, which converts it or raises the condition at its clause.
#[test]
fn an_operand_of_another_kind_is_the_drivers() {
    for (value, clause, answer) in [
        ("2", "x = v & 1", "34.901 6"),
        ("2", "x = 1 | v", "34.901 6"),
        ("'x'", "x = v && one", "34.901 6"),
        ("2", "x = \\v", "34.901 6"),
        ("'01'", "if \\v then x = 1", "34.901 6"),
        ("2", "if one > 0 & v then x = 1", "34.901 6"),
        ("'x'", "x = -v", "41.1 6"),
        ("'x'", "x = one + +v", "41.1 6"),
        ("1.5", "x = -v", "-1.5"),
        ("' 7 '", "x = +v", "7"),
        ("123456", "x = -v", "-1.2346E+5"),
        ("'1'", "x = \\v", "0"),
    ] {
        let (out, plain) = same(&format!(
            "signal on syntax\none = 1; numeric digits 5; v = 1\n\
             do i = 1 to 3\n  a = i\n  b = a\n  {clause}\n  c = b\n  d = c\n  \
             if i = 2 then v = {value}\nend\nsay x\nexit\n\
             syntax: say condition('o')~code sigl\n",
        ));
        assert_eq!(out, format!("{answer}\n"), "{clause} with {value}");
        assert!(plain > 0, "{clause} with {value}");
    }
}

#[test]
fn a_lone_plain_clause_is_left_to_the_driver() {
    let (_, plain) = same("y = 'a'\ndo 10\n  x = y\nend\nsay x");
    assert_eq!(plain, 0);
}

#[test]
fn a_run_ends_in_front_of_a_value_it_leaves_to_the_driver() {
    let (out, plain) = same(concat!(
        "numeric digits 5\n",
        "do i = 1 to 4\n",
        "  a = 99990 + i * 4\n", // 6 digits from the third pass on
        "  b = a\n",
        "  c = b / 3\n", // not an integer in most passes
        "  d = c\n",
        "  e = i\n",
        "  say a b c d e\n",
        "end",
    ));
    assert_eq!(
        out,
        "99994 99994 33331 33331 1\n99998 99998 33333 33333 2\n\
         1.0000E+5 1.0000E+5 33333 33333 3\n1.0001E+5 1.0001E+5 33337 33337 4\n"
    );
    assert!(plain > 0);
}

/// A clause that turned a run away is left to the driver from then on, and a
/// run that is down to one clause isn't entered again.
#[test]
fn a_clause_with_other_values_is_not_tried_again() {
    let refusals = || PLAIN_REFUSALS.with(Cell::get);
    let before = refusals();
    let (_, plain) = same("y = 1.5\ndo 10\n  w = y\n  x = y\n  z = y + 1\nend\nsay w x z");
    assert_eq!(refusals() - before, 1, "the first pass only builds the 1");
    assert_eq!(plain, 20, "the two other clauses of each pass");
    let before = refusals();
    let (_, plain) = same("y = 1.5\ndo 10\n  x = y\n  z = y + 1\nend\nsay x z");
    assert_eq!(refusals() - before, 1);
    assert_eq!(plain, 2, "`x = y`, until the clause after it was refused");
}

#[test]
fn an_unset_variable_raises_novalue_at_its_own_clause() {
    let (out, plain) = same(concat!(
        "signal on novalue\n",
        "a = 1\n",
        "do i = 1 to 3\n",
        "  b = a\n",
        "  c = b\n",
        "  if i = 2 then drop a\n",
        "end\n",
        "exit\n",
        "novalue:\n",
        "  o = condition('o')\n",
        "  say sigl b c i condition('d') o~position\n",
        "  say o~traceback~makeArray~toString\n",
    ));
    assert_eq!(out, "4 1 1 3 A 4\n     4 *-*   b = a\n");
    assert!(plain >= 2, "{plain}");
}

/// The clause after a run, whether a run joins it or not, is the one that
/// reports: in `SIGL`, a condition object, a traceback and `.line`.
#[test]
fn the_clause_after_a_run_reports_itself() {
    let (out, _) = same(concat!(
        "signal on syntax\n",
        "a = 1; b = a\n",
        "do 2\n",
        "  c = a\n",
        "  d = c\n",
        "  e = .line\n",
        "  f = d\n",
        "  g = f\n",
        "end\n",
        "say e\n",
        "do\n",
        "  h = a\n",
        "  i = h\n",
        "  j = i / 0\n",
        "end\n",
        "syntax:\n",
        "  o = condition('o')\n",
        "  say sigl o~position o~code\n",
        "  say o~traceback~makeArray~toString\n",
        "  call where\n",
        "  a = 2\n",
        "  b = a\n",
        "  call where\n",
        "  exit\n",
        "where:\n",
        "  say sigl .line\n",
        "  return\n",
    ));
    assert!(
        out.starts_with("6\n14 14 42.3\n    14 *-*   j = i / 0\n20 26\n23 26\n"),
        "{out}"
    );
}

/// `TRACE` switched on inside a body, at another level and by a debug pause
/// echoes the clauses that a run would take.
#[test]
fn a_traced_clause_is_echoed_where_a_run_would_take_it() {
    for setting in ["a", "r", "i", "n", "o", "?a", "?r"] {
        let (_, plain) = same(&format!(
            "a = 1\ndo i = 1 to 3\n  b = a\n  c = b\n  if i = 2 then trace {setting}\n  d = c\n  e = d\nend\nsay a b c d e"
        ));
        assert!(plain > 0, "{setting}");
        same(&format!(
            "trace {setting}\na = 1\ndo i = 1 to 3\n  b = a\n  c = b\nend\ntrace o\nd = c\ne = d\nsay a b c d e"
        ));
        same(&format!(
            "a = 1\ncall sub\nb = a\nc = b\nsay a b c\nexit\nsub: procedure\n  trace {setting}\n  d = 1\n  e = d\n  return"
        ));
    }
    let (_, traced) = same("trace r\na = 1\nb = a\nc = b\nsay a b c");
    assert_eq!(traced, 0);
    // A body that may be traced has an op for the line of each operator.
    let (out, plain) = same(concat!(
        "a = 1; b = 0\n",
        "do i = 1 to 5\n",
        "  c = -a\n",
        "  d = \\b & a\n",
        "  if i = 4 then trace i\n",
        "end\n",
        "say c d\n",
    ));
    assert_eq!(out, "-1 1\n");
    assert!(plain >= 8, "{plain}");
}

#[test]
fn an_exposed_or_aliased_variable_is_written_where_it_lives() {
    let (out, _) = same(concat!(
        "a = 1; b = 2\n",
        "do 2; call exposes; end\n",
        "do 2; call aliases >a, >b; end\n",
        "say a b\n",
        "o = .c~new\n",
        "do 2; o~m; end\n",
        "say o~v\n",
        "exit\n",
        "exposes: procedure expose a b\n",
        "  c = a + 1\n",
        "  a = c\n",
        "  b = c\n",
        "  return\n",
        "aliases: procedure\n",
        "  use arg >x, >y\n",
        "  z = x + y\n",
        "  x = z\n",
        "  y = x\n",
        "  return\n",
        "::class c\n",
        "::attribute v get\n",
        "::method init\n  expose v\n  v = 0\n",
        "::method m\n  expose v\n  t = v + 1\n  v = t\n  w = v\n",
    ));
    assert_eq!(out, "12 12\n2\n");
}

#[test]
fn a_condition_that_waits_for_the_boundary_is_taken_before_the_next_run() {
    let (out, plain) = same(concat!(
        "call on user u name h\n",
        "call on any name h\n",
        "a = 1; b = 0; log = ''\n",
        "do i = 1 to 3\n",
        "  a = i\n",
        "  c = a\n",
        "  if i > 1 then call raises\n",
        "  b = a\n",
        "  c = b\n",
        "end\n",
        "say log\n",
        "exit\n",
        "raises: procedure expose log\n  raise user u return\n",
        "h:\n",
        "  log = log sigl i b\n",
        "  return\n",
    ));
    assert_eq!(out, " 7 2 1 7 3 2\n");
    assert!(plain > 0);
}

/// `PROCEDURE` after a run is refused, as it is after any other clause.
#[test]
fn a_run_spends_the_first_instruction_permission() {
    same("call s\nexit\ns:\n  a = 1\n  b = a\n  procedure\n  return");
    same("call s\nexit\ns:\n  nop\n  nop\n  procedure\n  return");
    same("call s\nsay 'back'\nexit\ns: procedure\n  nop\n  nop\n  return");
}

#[test]
fn a_clause_after_a_run_has_a_clock_of_its_own() {
    let (out, _) = same(concat!(
        "t = time('L')\n",
        "u = 1; v = u\n",
        "do until time('L') \\== t; v = u; u = v; end\n",
        "say 'moved'",
    ));
    assert_eq!(out, "moved\n");
}

/// Another activity gets its turn among the clauses of a run, and sees the
/// last of them as the running one.
#[test]
fn another_activity_sees_the_clause_a_run_stopped_after() {
    let program = r#"
w = .w~new; w~start('watch', .context)
b = 1
do while \w~done
  a = b
  c = a
  d = c
  e = d
  f = e
  g = f
  h = g
  i = h
end
say w~lines
::class w
::attribute done unguarded
::attribute lines unguarded
::method init
  expose done lines
  done = 0
  lines = ''
::method watch unguarded
  expose done lines
  use arg context
  do 20
    call SysSleep 0.001
    lines = lines context~line
  end
  done = 1
"#;
    let (outcome, plain) = outcome(program, true);
    let lines = String::from_utf8_lossy(&outcome.stdout).into_owned();
    assert_eq!(outcome.exit_code, 0, "{lines}");
    assert_eq!(lines.split_whitespace().count(), 20, "{lines}");
    assert!(plain > 0);
    // Eight of a pass's ten clauses run in one run.
    assert!(
        lines
            .split_whitespace()
            .any(|line| (5..=12).contains(&line.parse::<u32>().expect("a line"))),
        "{lines}"
    );
}

/// A program of plain runs around every other kind of clause, which reports
/// where a halt or a trace setting from outside reached it.
const SERVED: &str = concat!(
    "call on halt name halted\n",
    "a = 1; b = a; c = b\n",
    "do i = 1 to 3\n",
    "  a = i\n",
    "  b = a + 1\n",
    "  c = b\n",
    "  if c > 2 then if c = 3 then nop; else b = b\n",
    "  else c = c\n",
    "  if c = 3 then do\n",
    "    d = c\n",
    "    e = d\n",
    "  end\n",
    "  nop\n",
    "  nop\n",
    "  call sub c\n",
    "  f = c\n",
    "  g = f\n",
    "end\n",
    "say a b c d e f g\n",
    "exit\n",
    "sub: procedure\n",
    "  x = 1\n",
    "  y = x\n",
    "  do\n    z = y\n    do; x = z; end\n  end\n",
    "  return\n",
    "halted:\n",
    "  trace r\n",
    "  say 'halted' sigl a b c i condition('o')~position\n",
    "  return\n",
);

/// [`SERVED`] with `post` waiting in the inbox and the countdown due at the
/// `due`th clause: what it printed, and the countdown it ended with.
fn served(on: bool, due: u32, post: fn(&Interp)) -> (String, u32, usize) {
    with_runs(on, || {
        let before = PLAIN_CLAUSES.with(Cell::get);
        let mut interp = Interp::new();
        let program = Rc::new(crate::loaded::LoadedProgram::from(
            correxxt_parse::parse_program(SERVED.as_bytes().to_vec()).expect("the program parses"),
        ));
        let program_id = interp.programs.insert(Rc::clone(&program));
        let key = crate::plan::BodyKey {
            program: program_id,
            directive: None,
        };
        let plan = interp.plan_for(key, &program.main, &program.symbols, &program.source);
        let frame = interp.roots.push_slots(plan.len());
        let id = interp.next_activation_id();
        interp.push_activation(Activation::new(id, program, program_id, plan, frame));
        post(&interp);
        interp.clause_countdown = due;
        interp.run_activation().expect("the program runs");
        (
            format!(
                "{}{}",
                String::from_utf8_lossy(&interp.out),
                String::from_utf8_lossy(&interp.trace)
            ),
            interp.clause_countdown,
            PLAIN_CLAUSES.with(Cell::get) - before,
        )
    })
}

/// Each clause of the program in turn, and some past its end, is the one at which the countdown is
/// due, where a halt, a trace setting from outside, the deadline and another
/// activity's turn are served.
#[test]
fn a_request_is_served_at_the_same_clause() {
    let posts: [(&str, fn(&Interp)); 3] = [
        ("nothing", |_| ()),
        ("halt", |interp| {
            interp.timer.inbox().post(Posted::Halt(None))
        }),
        ("trace", |interp| {
            interp.timer.inbox().post(Posted::TraceAll(true))
        }),
    ];
    for (what, post) in posts {
        let mut answers = std::collections::BTreeSet::new();
        for due in 1..=90 {
            let (alone, left_alone, none) = served(false, due, post);
            let (runs, left, plain) = served(true, due, post);
            assert_eq!(runs, alone, "{what} at clause {due}");
            assert_eq!(
                left, left_alone,
                "clauses counted with {what} at clause {due}"
            );
            assert_eq!(none, 0);
            assert!(plain > 0 || what == "trace", "{what} at clause {due}");
            answers.insert(runs);
        }
        // Posted without the flags that a clause's boundary looks at, so that
        // the countdown alone serves it, at a different clause each time.
        assert!(
            what == "nothing" || answers.len() > 30,
            "{what}: {}",
            answers.len()
        );
    }
}

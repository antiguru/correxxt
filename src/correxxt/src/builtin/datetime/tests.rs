//! `DATE` and `TIME`, each through a whole program that calls them.

use super::*;
use crate::{Invocation, run_program};
use correxxt_inventory::errors::expand;

/// Runs `source` as a whole program and hands back the stdout it
/// produced, having first insisted the run ended cleanly.
fn output(source: &[u8]) -> String {
    let outcome = run_program("/t.rex", source.to_vec(), Invocation::none());
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    String::from_utf8(outcome.stdout).expect("ASCII output")
}

fn failure(source: &[u8]) -> (i32, String) {
    let outcome = run_program("/t.rex", source.to_vec(), Invocation::none());
    (
        outcome.exit_code,
        String::from_utf8(outcome.stderr).expect("ASCII stderr"),
    )
}

/// [`failure`], without the ASCII assumption -- for the one test whose
/// own alphabet includes a byte `>= 0x80`, which `String::from_utf8`
/// would reject outright rather than mangle, so `failure`'s own
/// `.expect` cannot be reused for it.
fn failure_bytes(source: &[u8]) -> (i32, Vec<u8>) {
    let outcome = run_program("/t.rex", source.to_vec(), Invocation::none());
    (outcome.exit_code, outcome.stderr)
}

#[test]
fn two_clock_reads_in_one_clause_answer_identically_across_a_real_burn() {
    assert_eq!(
        output(
            b"parse value time('L') burn() time('L') with n1 . n2\nsay (n1 = n2)\nexit\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return j\n"
        ),
        "1\n"
    );
}

/// The adjacent success proving the burn above is real and the harness
/// can see it: the identical burn between two **separate** clauses'
/// clock reads does change the answer, because each clause gets its own
/// fresh reading.
#[test]
fn the_same_burn_between_two_clauses_changes_the_answer() {
    assert_eq!(
        output(
            b"n1 = time('L')\nzz = burn()\nn2 = time('L')\nsay (n1 = n2)\nexit\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return j\n"
        ),
        "0\n"
    );
}

#[test]
fn two_date_reads_in_one_clause_answer_identically() {
    assert_eq!(
        output(
            b"parse value date('T') burn() date('T') with n1 . n2\nsay (n1 = n2)\nexit\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return j\n"
        ),
        "1\n"
    );
}

/// Parses `stdout` -- one line of space-separated numbers, as every
/// elapsed-time test below produces -- into exactly `N` `f64`s.
fn parse_numbers<const N: usize>(stdout: &str) -> [f64; N] {
    let parsed: Vec<f64> = stdout
        .trim()
        .split(' ')
        .map(|word| word.parse().unwrap_or_else(|e| panic!("{word:?}: {e}")))
        .collect();
    parsed
        .try_into()
        .unwrap_or_else(|v: Vec<f64>| panic!("expected {N} numbers, got {v:?} from {stdout:?}"))
}

#[test]
fn time_r_resets_relative_to_the_last_reset_not_program_start() {
    let stdout = output(
        b"r1 = time('R')\ncall burn\ne1 = time('E')\ncall burn\nr2 = time('R')\ne2 = time('E')\nsay r1 e1 r2 e2\nexit\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return\n",
    );
    let [r1, e1, r2, e2] = parse_numbers(&stdout);
    assert_eq!(r1, 0.0);
    assert!(e1 > 0.0, "e1 = {e1}");
    assert!(r2 >= e1, "r2 = {r2}, e1 = {e1}");
    assert!(e2 < r2, "e2 = {e2}, r2 = {r2}");
}

#[test]
fn two_time_r_reads_in_one_clause_answer_identically() {
    let stdout = output(
        b"zz = time('E')\ncall burn\nparse value time('R') time('R') with r1 r2\nsay r1 r2\nexit\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return\n",
    );
    let [r1, r2] = parse_numbers(&stdout);
    assert_eq!(r1, r2);
}

#[test]
fn time_e_does_not_reset_the_clock() {
    let stdout = output(
        b"e1 = time('E')\ncall burn 400000\ne2 = time('E')\ncall burn 2000\ne3 = time('E')\nsay e1 e2 e3\nexit\nburn: procedure\n  use arg n\n  do i = 1 to n\n    j = i * i\n  end\n  return\n",
    );
    let [e1, e2, e3] = parse_numbers(&stdout);
    assert_eq!(e1, 0.0);
    assert!(e2 > 0.0, "e2 = {e2}");
    assert!(e3 > e2, "e2 = {e2}, e3 = {e3}");
}

/// A reset counts from its own clause, not from the next clause that reads the clock
/// for something else.
#[test]
fn a_reset_counts_from_its_clause_whatever_reads_the_clock_next() {
    let stdout = output(
        b"zz = time('E')\nr = time('R')\ncall syssleep 0.2\nn = time('N')\ne = time('E')\nsay r e e\n",
    );
    let [_, after, _]: [f64; 3] = parse_numbers(&stdout);
    assert!(after >= 0.19, "{stdout}");
}

#[test]
fn a_running_clock_answers_with_six_decimals() {
    let stdout = output(b"say time('E') time('E')\ncall syssleep 0.01\nsay time('R') time('E')\n");
    let (start, later) = stdout.split_once('\n').expect("two lines");
    assert_eq!(start, "0 0");
    let (first, second) = later.trim().split_once(' ').expect("two readings");
    assert_eq!(first, second);
    assert_eq!(
        first.split_once('.').map(|(_, decimals)| decimals.len()),
        Some(6)
    );
}

/// A zone that a called routine or method sets holds from the caller's next clause
/// on, though the callee has read the clock in it.
#[test]
fn a_zone_that_a_callee_sets_waits_for_the_next_clause() {
    for call in ["label()", "outside()", ".o~new~m"] {
        let source = format!(
            "numeric digits 20\ncall value 'TZ', 'UTC', 'ENVIRONMENT'\n\
             say time('O') {call} time('O') (date('F') == time('F'))\nsay time('O')\nexit\n\
             label:\n  call value 'TZ', 'UTC-2', 'ENVIRONMENT'\n  return time('O')\n\
             ::routine outside\n  call value 'TZ', 'UTC-2', 'ENVIRONMENT'\n  return time('O')\n\
             ::class o\n::method m\n  call value 'TZ', 'UTC-2', 'ENVIRONMENT'\n  return time('O')\n"
        );
        assert_eq!(
            output(source.as_bytes()),
            "0 7200000000 0 1\n7200000000\n",
            "{call}"
        );
    }
}

/// A callee's own `TIME('R')` resets its copy of the elapsed clock and
/// leaves the caller's running: oracle `0.001349 0.000003 0.001359`, the
/// caller's reading after the call at least the callee's reading before its
/// reset.
#[test]
fn a_callees_own_time_r_stays_in_the_callee() {
    let stdout = output(
        b"zz = time('E')\ncall burn\ncall sub\nsay n1 n3 time('E')\nexit\nsub:\n  n1 = time('E')\n  n2 = time('R')\n  n3 = time('E')\n  return\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return\n",
    );
    let [before_reset, after_reset, after]: [f64; 3] = parse_numbers(&stdout);
    assert!(after_reset < before_reset, "{stdout}");
    assert!(after >= before_reset, "{stdout}");
}

/// Every one of `DATE`'s thirteen output letters, converted from one
/// fixed input -- the oracle's own `DATE` test transcript,
/// unabridged.
#[test]
fn date_every_output_letter_from_a_fixed_standard_input() {
    for (probe, expected) in [
        (&b"date('B','20070922','S')"[..], "732940"),
        (b"date('D','20070922','S')", "265"),
        (b"date('E','20070922','S')", "22/09/07"),
        (b"date('E','20070922','S','')", "220907"),
        (b"date('E','20070922','S','-')", "22-09-07"),
        (b"date('L','20070922','S')", "22 September 2007"),
        (b"date('M','20070922','S')", "September"),
        (b"date('N','20070922','S')", "22 Sep 2007"),
        (b"date('N','20070922','S','')", "22Sep2007"),
        (b"date('N','20070922','S','-')", "22-Sep-2007"),
        (b"date('O','20070922','S')", "07/09/22"),
        (b"date('O','20070922','S','')", "070922"),
        (b"date('O','20070922','S','-')", "07-09-22"),
        (b"date('S','20070922','S')", "20070922"),
        (b"date('S','20070922','S','')", "20070922"),
        (b"date('S','20070922','S','-')", "2007-09-22"),
        (b"date('U','20070922','S')", "09/22/07"),
        (b"date('U','20070922','S','')", "092207"),
        (b"date('U','20070922','S','-')", "09-22-07"),
        (b"date('W','20070922','S')", "Saturday"),
        (b"date('I','20070922','S')", "2007-09-22"),
        (b"date('I','20070922','S','')", "20070922"),
        (b"date('I','20070922','S','/')", "2007/09/22"),
    ] {
        assert_eq!(
            output(&[b"say ".as_slice(), probe, b"\n".as_slice()].concat()),
            format!("{expected}\n"),
            "{}",
            String::from_utf8_lossy(probe)
        );
    }
}

/// F and T keep the time of day of a string read with either; T is rounded down,
/// before 1970 as well.
#[test]
fn date_keeps_the_time_of_day_between_its_counts() {
    for (probe, expected) in [
        (&b"date('F','86400000001','F')"[..], "86400000001"),
        (b"date('T','86399999999','F')", "-62135510401"),
        (b"date('T','62135596799999999','F')", "-1"),
        (b"date('F','-1','T')", "62135596799000000"),
        (b"date('T','1','T')", "1"),
        (b"date('B','-1','T')", "719161"),
        (b"date('S','86400000001','F')", "00010102"),
        (b"date('F','2 Jan 0001','N')", "86400000000"),
        (b"date('T','19691231','S')", "-86400"),
    ] {
        assert_eq!(
            output(&[b"say ".as_slice(), probe, b"\n".as_slice()].concat()).trim(),
            expected,
            "{}",
            String::from_utf8_lossy(probe)
        );
    }
}

#[test]
fn date_every_input_letter_round_trips_to_standard() {
    for (probe, expected) in [
        (&b"date('S','732940','B')"[..], "20070922"),
        (b"date('S','22/09/07','E')", "20070922"),
        (b"date('S','63326016000000000','F')", "20070922"),
        (b"date('S','2007-09-22','I')", "20070922"),
        (b"date('S','07/09/22','O')", "20070922"),
        (b"date('S','20070922','S')", "20070922"),
        (b"date('S','1190419200','T')", "20070922"),
        (b"date('S','09/22/07','U')", "20070922"),
        (b"date('B','1 Jan 0001')", "0"),
        (b"date('B','31 Dec 9999')", "3652058"),
    ] {
        assert_eq!(
            output(&[b"say ".as_slice(), probe, b"\n".as_slice()].concat()),
            format!("{expected}\n"),
            "{}",
            String::from_utf8_lossy(probe)
        );
    }
}

#[test]
fn date_reads_a_number_as_it_was_written_when_it_was_made() {
    assert_eq!(
        output(b"numeric digits 3\nzz = 732940 + 0\nsay zz\nnumeric digits 9\nsay date('S', zz, 'B')\n"),
        "7.33E+5\n20071121\n"
    );
}

#[test]
fn an_omitted_option2_with_an_osep_is_n() {
    let (code, stderr) = failure(b"say date('S','20070922',,'-')\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.19¦DATE¦20070922¦N⟩")),
        "{stderr}"
    );
}

/// `'D'` (day-of-year) is deterministic given a fixed *reference* year,
/// even though its own default reads "today"'s year: the round trip
/// D -> D holds identically whichever year "today" is, and `265` on a
/// day 265 that is neither the first nor the last day of any year
/// pins the conversion itself rather than depending on which year ran
/// it.
#[test]
fn dates_day_of_year_style_round_trips_regardless_of_the_current_year() {
    assert_eq!(output(b"say date('D','265','D')\n"), "265\n");
    assert_eq!(output(b"say date('D','1','D')\n"), "1\n");
}

/// Day-of-year 0 is 40.19 for every output style, as on the oracle since
/// r13250.
#[test]
fn date_day_of_year_zero_is_40_19() {
    for style in ["D", "B", "W", "F", "T", "M"] {
        let source = format!("say date('{style}','0','D')\n");
        let (code, stderr) = failure(source.as_bytes());
        assert_eq!(code, 216, "{source}");
        assert!(stderr.contains("Error 40.19:"), "{source}: {stderr}");
    }
}

/// A malformed or out-of-range conversion input is 40.19, never a wrong
/// answer -- measured against the oracle in every one of these shapes:
/// an empty input, a day-of-year past even a leap year's own 366, a
/// basedate one past the maximum, and a basetime that never parses as a
/// number at all. `367` rather than `366`: whether `366` itself is
/// valid depends on the real calendar year this test happens to run
/// in, which [`date_366_is_valid_only_in_a_leap_year`] checks
/// separately and correctly instead of assuming one answer here.
#[test]
fn date_conversion_errors_are_40_19() {
    for (source, value, expected_style) in [
        (&b"call date , '', 'f'\n"[..], "", "F"),
        (b"call date 'D', '367', 'D'\n", "367", "D"),
        (b"call date 'B', '3652059', 'B'\n", "3652059", "B"),
        (b"call date 'B', 'not a number', 'B'\n", "not a number", "B"),
    ] {
        let (code, stderr) = failure(source);
        assert_eq!(code, 216, "{stderr}");
        assert!(
            stderr.contains(&expand(&format!("⟨40.19¦DATE¦{value}¦{expected_style}⟩"))),
            "{stderr}"
        );
    }
}

/// `365` is always a valid day-of-year, leap or not -- paired with
/// [`date_366_is_valid_only_in_a_leap_year`], which is the one that
/// actually depends on which year "today" is.
#[test]
fn date_365_is_always_a_valid_day_of_year() {
    assert_eq!(output(b"say date('D','365','D')\n"), "365\n");
}

/// `366` is a valid day-of-year exactly when the real calendar year
/// this test happens to run in is a leap year -- computed here from the
/// wall clock rather than assumed, since `DATE('D')`'s own input style
/// is defined in terms of "today"'s year and this crate cannot pin a
/// fixed one. The leap-year rule is written out again independently
/// rather than taken from the builtin, because importing it
/// would only check that this test's expectation matches whatever this
/// crate happens to compute, not that the boundary is the calendar's
/// own.
#[test]
fn date_366_is_valid_only_in_a_leap_year() {
    let year: i64 = output(b"say date('S')\n")[..4]
        .parse()
        .expect("a 4-digit year");
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    if leap {
        assert_eq!(output(b"say date('D','366','D')\n"), "366\n");
    } else {
        let (code, stderr) = failure(b"say date('D','366','D')\n");
        assert_eq!(code, 216, "{stderr}");
        assert!(stderr.contains(&expand("⟨40.19¦DATE¦366¦D⟩")), "{stderr}");
    }
}

#[test]
fn the_option_letters_that_the_messages_list() {
    let (code, stderr) = failure(b"say date('J')\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.904¦DATE¦1¦BDEFILMNOSTUW¦J⟩")),
        "{stderr}"
    );
    let (code, stderr) = failure(b"say time('Z')\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.904¦TIME¦1¦CEFHLMNORST¦Z⟩")),
        "{stderr}"
    );
}

#[test]
fn every_date_output_letter_is_accepted() {
    for letter in DATE_OPTIONS1.bytes() {
        let probe = format!("call date '{}','20070922','S'\n", char::from(letter));
        let (code, stderr) = failure(probe.as_bytes());
        assert_eq!(code, 0, "letter {}: {stderr}", char::from(letter));
    }
}

/// Every one of the ten `DATE` **input** letters is accepted, each with
/// a fixed input built for its own format -- the sibling probe to
/// [`every_date_output_letter_is_accepted`], since a single shared
/// input string cannot exercise every input style at once.
#[test]
fn every_date_input_letter_is_accepted() {
    for (letter, indate) in [
        ('B', "0"),
        ('D', "1"),
        ('E', "01/01/07"),
        ('F', "0"),
        ('I', "2007-01-01"),
        ('N', "1 Jan 2007"),
        ('O', "07/01/01"),
        ('S', "20070101"),
        ('T', "0"),
        ('U', "01/01/07"),
    ] {
        let probe = format!("call date 'N', '{indate}', '{letter}'\n");
        let (code, stderr) = failure(probe.as_bytes());
        assert_eq!(code, 0, "letter {letter}: {stderr}");
    }
}

/// The empty option renders as `found ""`, not `found "?"` -- the
/// spelling `datatype`'s own 93.915 uses for the identical empty-first-
/// byte situation. The two error families disagree about which
/// placeholder an empty option gets, and this pins `DATE`/`TIME`'s own
/// answer rather than assuming datatype's.
#[test]
fn the_empty_option_renders_as_the_empty_string_not_a_placeholder() {
    let (code, stderr) = failure(b"say date('')\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.904¦DATE¦1¦BDEFILMNOSTUW¦⟩")),
        "{stderr}"
    );
    let (code, stderr) = failure(b"say time('')\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.904¦TIME¦1¦CEFHLMNORST¦⟩")),
        "{stderr}"
    );
}

/// Every combination of the kinds of arguments: omitted, null, wrong in each way there
/// is, and right. The two functions in the program state the order in which `DATE` and
/// `TIME` look for faults, with the positions that the messages name.
#[test]
fn every_combination_of_faults_reports_the_first_in_the_order() {
    let answers = output(
        b"options = .array~of('', \"''\", \"'X'\", \"'W'\", \"'S'\", \"'E'\")
strings = .array~of('', \"''\", \"'junk'\", \"'1 Jan 2000'\", \"'1-Jan-2000'\", \"'1Jan2000'\", -
  \"'5'\", \"'10:00:00'\")
informats = .array~of('', \"''\", \"'Q'\", \"'W'\", \"'D'\", \"'H'\", \"'N'\")
separators = .array~of('', \"''\", \"'-'\", \"'a'\", \"'ab'\")
count = 0
do option over options
  do string over strings
    do informat over informats
      call check 'TIME', option','string','informat, time_fault()
      do osep over separators
        do isep over separators
          call check 'DATE', option','string','informat','osep','isep, date_fault()
        end
      end
    end
  end
end
say count
exit

date_fault:
  select
    when option == \"''\" then return '40.904 1'
    when string == '', informat \\== '' | isep \\== '' then return '40.5 2'
    when informat == \"''\" then return '40.904 3'
    when osep \\== '', wordpos(option, \"'X' 'W'\") > 0 then return '40.44 1 4'
    when wordpos(osep, \"'a' 'ab'\") > 0 then return '40.43 4'
    when isep \\== '', wordpos(informat, \"'W' 'D'\") > 0 then return '40.44 3 5'
    when wordpos(isep, \"'a' 'ab'\") > 0 then return '40.43 5'
    when wordpos(informat, \"'Q' 'H'\") > 0 then return '40.904 3'
    when informat == \"'W'\" then return '40.904 3'
    when string == '' then nop
    when informat == \"'D'\" then if string \\== \"'5'\" then return '40.19'
    when isep == '' then if string \\== \"'1 Jan 2000'\" then return '40.19'
    otherwise
      between = strip(isep, , \"'\")
      if string \\== \"'1\"between\"Jan\"between\"2000'\" then return '40.44 2 5'
  end
  if option == \"'X'\" then return '40.904 1'
  return ''

time_fault:
  select
    when option == \"''\" then return '40.904 1'
    when string == '', informat \\== '' then return '40.5 2'
    when informat == \"''\" then return '40.904 3'
    when string \\== '', option == \"'E'\" then return '40.29'
    when wordpos(informat, \"'Q' 'W' 'D'\") > 0 then return '40.904 3'
    when string == '' then nop
    when informat == \"'H'\" then if string \\== \"'5'\" then return '40.19'
    otherwise if string \\== \"'10:00:00'\" then return '40.19'
  end
  if wordpos(option, \"'X' 'W'\") > 0 then return '40.904 1'
  return ''

check: procedure expose count
  parse arg name, list, fault
  count += 1
  given = ''
  signal on syntax
  interpret 'answer =' name'('list')'
  signal compare
syntax:
  given = condition('O')~code
  values = condition('O')~additional
  if wordpos(given, '40.19 40.29') == 0 then given = given values[2]
  if word(given, 1) == '40.44' then given = given values[4]
compare:
  if given \\== fault then say name'('list') gives \"'given'\", not \"'fault'\"'
  return
",
    );
    assert_eq!(answers, format!("{}\n", 6 * 8 * 7 * (1 + 5 * 5)));
}

/// What an input separator meets for each letter an informat can start with: a format
/// that takes none, a format that takes one, or no format.
#[test]
fn an_input_separator_is_checked_against_every_informat_letter() {
    for letter in b'A'..=b'Z' {
        let letter = char::from(letter);
        for separator in ["ab", "a", "-", ""] {
            let fault = match (letter, separator) {
                ('B' | 'D' | 'F' | 'L' | 'M' | 'T' | 'W', _) => format!("40.44¦DATE¦3¦{letter}¦5"),
                (_, "ab" | "a") => format!("40.43¦DATE¦5¦{separator}"),
                ('E' | 'I' | 'N' | 'O' | 'S' | 'U', _) => "40.44¦DATE¦2¦junk¦5".to_owned(),
                _ => format!("40.904¦DATE¦3¦BDEFINOSTU¦{letter}"),
            };
            let call = format!("say date('S','junk','{letter}',,'{separator}')\n");
            let (code, stderr) = failure(call.as_bytes());
            assert_eq!(code, 216, "{call}: {stderr}");
            assert!(
                stderr.contains(&expand(&format!("⟨{fault}⟩"))),
                "{call}: {stderr}"
            );
        }
    }
}

#[test]
fn faults_of_one_call_are_reported_in_their_order() {
    for (call, fault) in [
        ("date('',,'')", "40.904¦DATE¦1¦BDEFILMNOSTUW¦"),
        ("time('','x','q')", "40.904¦TIME¦1¦CEFHLMNORST¦"),
        ("time(,,'')", "40.5¦TIME¦2"),
        ("date('N',,'')", "40.5¦DATE¦2"),
        ("date('x',,'q')", "40.5¦DATE¦2"),
        ("date('N',,'S','')", "40.5¦DATE¦2"),
        ("date('x','y','')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("date('N','x','q')", "40.904¦DATE¦3¦BDEFINOSTU¦Q"),
        ("date(,'x','')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("time('x','y','')", "40.904¦TIME¦3¦CFHLMNOST¦"),
        ("time('N','x','q')", "40.904¦TIME¦3¦CFHLMNOST¦Q"),
        ("date('W','x','','-')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("time('E','x','')", "40.904¦TIME¦3¦CFHLMNOST¦"),
        ("time('R','x','')", "40.904¦TIME¦3¦CFHLMNOST¦"),
        ("date('S','x','','--')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("date('S','x','','-','--')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("date('x','x','','-')", "40.904¦DATE¦3¦BDEFINOSTU¦"),
        ("date('W','x','q','-')", "40.44¦DATE¦1¦W¦4"),
        ("date('W','x','N','-')", "40.44¦DATE¦1¦W¦4"),
        ("date('S','x','W','-','-')", "40.44¦DATE¦3¦W¦5"),
        ("date('S','x','q','--')", "40.43¦DATE¦4¦--"),
        ("date('W','junk','Q','-','ab')", "40.44¦DATE¦1¦W¦4"),
        ("date('W','junk','Q','ab','cd')", "40.44¦DATE¦1¦W¦4"),
        ("date('X','junk','N','-')", "40.44¦DATE¦1¦X¦4"),
        ("date('X','junk','N','ab')", "40.44¦DATE¦1¦X¦4"),
        ("date('W','20260101','S','')", "40.44¦DATE¦1¦W¦4"),
        ("date('W',,,'-')", "40.44¦DATE¦1¦W¦4"),
        ("date('X',,,'-')", "40.44¦DATE¦1¦X¦4"),
        ("date('S','junk','Q','--','ab')", "40.43¦DATE¦4¦--"),
        ("date('S',,,'ab')", "40.43¦DATE¦4¦ab"),
        ("date('S','junk','Q',,'ab')", "40.43¦DATE¦5¦ab"),
        ("date('X','junk','N',,'ab')", "40.43¦DATE¦5¦ab"),
        ("date('X','junk','Q',,'ab')", "40.43¦DATE¦5¦ab"),
        ("date('S','junk','N',,'a')", "40.43¦DATE¦5¦a"),
        ("date('S','junk','Q',,'-')", "40.904¦DATE¦3¦BDEFINOSTU¦Q"),
        ("date('S','junk','W',,'ab')", "40.44¦DATE¦3¦W¦5"),
        ("date('S','junk','D',,'a')", "40.44¦DATE¦3¦D¦5"),
        ("date('S','junk','W',,'-')", "40.44¦DATE¦3¦W¦5"),
        ("date('S','junk','D','','-')", "40.44¦DATE¦3¦D¦5"),
        ("date('S',,,,'ab')", "40.5¦DATE¦2"),
        ("date('',,,'ab')", "40.904¦DATE¦1¦BDEFILMNOSTUW¦"),
        ("time('E','x','q')", "40.29¦TIME¦E"),
        ("time('E','x')", "40.29¦TIME¦E"),
        ("time('E',,'')", "40.5¦TIME¦2"),
        ("date('x','y')", "40.19¦DATE¦y¦N"),
        ("date('x','')", "40.19¦DATE¦¦N"),
        ("date('S','x','N','')", "40.19¦DATE¦x¦N"),
        ("time('x','y')", "40.19¦TIME¦y¦N"),
        ("date('x')", "40.904¦DATE¦1¦BDEFILMNOSTUW¦X"),
        ("time('x')", "40.904¦TIME¦1¦CEFHLMNORST¦X"),
    ] {
        let (code, stderr) = failure(format!("say {call}\n").as_bytes());
        assert_eq!(code, 216, "{call}: {stderr}");
        assert!(
            stderr.contains(&expand(&format!("⟨{fault}⟩"))),
            "{call}: {stderr}"
        );
    }
}

#[test]
fn time_every_output_letter_from_a_fixed_normal_input() {
    for (probe, expected) in [
        (&b"time('N','12:34:56','N')"[..], "12:34:56"),
        (b"time('S','12:34:56','N')", "45296"),
        (b"time('H','12:34:56','N')", "12"),
        (b"time('M','12:34:56','N')", "754"),
        (b"time('C','12:34:56','N')", "12:34pm"),
        (b"time('C','00:05:00','N')", "12:05am"),
        (b"time('C','13:00:00','N')", "1:00pm"),
    ] {
        assert_eq!(
            output(&[b"say ".as_slice(), probe, b"\n".as_slice()].concat()),
            format!("{expected}\n"),
            "{}",
            String::from_utf8_lossy(probe)
        );
    }
    assert_eq!(
        output(b"say time('L','01:02:03.456789','L')\n"),
        "01:02:03.456789\n"
    );
}

/// `TIME`'s remaining input/output letters -- `F` and `T` -- each round
/// trip through the identical style on both sides: a basetime of
/// exactly one day's worth of microseconds, and a Unix time of `0`
/// (the epoch itself).
#[test]
fn time_f_and_t_round_trip_through_their_own_style() {
    assert_eq!(
        output(b"say time('F','86400000000','F')\n"),
        "86400000000\n"
    );
    assert_eq!(output(b"say time('T','0','T')\n"), "0\n");
}

#[test]
fn a_time_read_as_n_c_or_l_is_on_the_first_day() {
    assert_eq!(output(b"say time('F','12:34:56','N')\n"), "45296000000\n");
    assert_eq!(output(b"say time('F','1:23pm','C')\n"), "48180000000\n");
    assert_eq!(
        output(b"say time('F','01:02:03.456789','L')\n"),
        "3723456789\n"
    );
}

#[test]
fn a_time_read_as_h_s_or_m_is_on_the_first_day() {
    assert_eq!(output(b"say time('F','5','H')\n"), "18000000000\n");
    assert_eq!(output(b"say time('T','5','H')\n"), "-62135578800\n");
    assert_eq!(output(b"say time('F','30','S')\n"), "30000000\n");
    assert_eq!(output(b"say time('T','30','S')\n"), "-62135596770\n");
    assert_eq!(output(b"say time('F','90','M')\n"), "5400000000\n");
    assert_eq!(output(b"say time('T','90','M')\n"), "-62135591400\n");
}

/// `TIME('O')`'s own input style adjusts the current instant's time
/// zone offset rather than reading a bare number back -- measured, a
/// zero offset and a one-hour offset both round-trip to themselves.
#[test]
fn time_o_offset_round_trips() {
    assert_eq!(output(b"say time('O','0','O')\n"), "0\n");
    assert_eq!(output(b"say time('O','3600000000','O')\n"), "3600000000\n");
}

/// `time('Z')`/`date('C')` and `date('J')`: letters that exist in other
/// Rexx dialects or documentation but that this build's own error
/// insert excludes, each raised as an ordinary invalid option rather
/// than silently accepted.
#[test]
fn letters_from_other_dialects_are_rejected_here_too() {
    for (source, expected) in [
        (&b"say date('C')\n"[..], "BDEFILMNOSTUW"),
        (b"say date('J')\n", "BDEFILMNOSTUW"),
    ] {
        let (code, stderr) = failure(source);
        assert_eq!(code, 216, "{stderr}");
        assert!(stderr.contains(expected), "{stderr}");
    }
}

/// A malformed `intime` is 40.19, and `TIME` never supplies a fifth
/// argument to disagree with `DATE`'s own "argument 2"/"argument 3"
/// fixed text.
#[test]
fn time_conversion_errors_are_40_19() {
    let (code, stderr) = failure(b"call time , '99', 'h'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.19¦TIME¦99¦H⟩")), "{stderr}");
}

#[test]
fn time_r_or_e_with_an_intime_is_refused() {
    let (code, stderr) = failure(b"call time 'r', '12:00:00'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.29¦TIME¦R⟩")), "{stderr}");
    let (code, stderr) = failure(b"call time 'e', '12:00:00'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.29¦TIME¦E⟩")), "{stderr}");
}

/// `option2` present without `intime` is 40.5 naming argument 2, the
/// same sub-code `DATE`'s analogous check raises -- paired with the
/// adjacent success, `option2` present *with* `intime`.
#[test]
fn times_option2_requires_intime() {
    let (code, stderr) = failure(b"call time , , 'n'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.5¦TIME¦2⟩")), "{stderr}");
    assert_eq!(output(b"say time('S', '00:00:01', 'N')\n"), "1\n");
}

#[test]
fn an_option2_without_an_indate_is_a_missing_argument() {
    let (code, stderr) = failure(b"call date 'S', , 'S'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.5¦DATE¦2⟩")), "{stderr}");
    let normal = output(b"say date()\n");
    assert!(
        (11..=12).contains(&normal.len()),
        "expected an 11- or 12-byte normal date, got {normal:?}"
    );
    let standard = output(b"say date('S')\n");
    assert_eq!(
        standard.len(),
        9,
        "expected an 8-digit date, got {standard:?}"
    );
}

/// A separator argument that is not a single non-alphanumeric byte (nor
/// the null string) is 40.43, and a style incompatible with any output
/// separator at all is 40.44 -- the two ways `osep` can be rejected,
/// each measured against the oracle.
#[test]
fn separator_errors_are_40_43_and_40_44() {
    let (code, stderr) = failure(b"call date , , , 'a'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.43¦DATE¦4¦a⟩")), "{stderr}");
    let (code, stderr) = failure(b"call date 'b', , , ''\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.44¦DATE¦1¦B¦4⟩")), "{stderr}");
}

/// A `0x00` byte is a separator, and as an option letter or a format letter it
/// is invalid like any other character that is no letter (Deviation 165): a
/// NUL `option` with an `osep` is a format incompatible with the separator
/// (40.44), and a NUL `informat` with an `isep` reaches the letter check
/// (40.904). Both refusals report `found "?"`, the placeholder a raw `0x01`
/// gets, since the report line substitutes it.
#[test]
fn a_nul_byte_separates_and_is_an_invalid_letter() {
    assert_eq!(
        output(b"say c2x(date('S','20070922','S','00'x))\n"),
        "32303037003039003232\n"
    );
    let (code, stderr) = failure(b"call date '00'x,,,'-'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.44¦DATE¦1¦?¦4⟩")), "{stderr}");
    let (code, stderr) = failure(b"call date , '20070922', '00'x, , '-'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.904¦DATE¦3¦BDEFINOSTU¦?⟩")),
        "{stderr}"
    );
}

/// An input separator incompatible with the input style (`isep` with
/// `style2` in `BDFLMTW`) is 40.44 naming argument 3 and argument 5 --
/// the sibling check on the *input* side of the same pair `osep`'s own
/// test above exercises on the output side.
#[test]
fn an_input_separator_incompatible_with_the_input_style_is_40_44() {
    let (code, stderr) = failure(b"call date , '20070922', 'w', , '-'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.44¦DATE¦3¦W¦5⟩")), "{stderr}");
}

#[test]
fn an_invalid_date_with_an_input_separator_is_40_44() {
    let (code, stderr) = failure(b"call date , '1 May 2022', , , '-'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.44¦DATE¦2¦1 May 2022¦5⟩")),
        "{stderr}"
    );
    let (code, stderr) = failure(b"call date , '1 Zzz 2022'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(
        stderr.contains(&expand("⟨40.19¦DATE¦1 Zzz 2022¦N⟩")),
        "{stderr}"
    );
}

/// A high byte in an option argument round-trips into the error's
/// `found` field raw -- never through a lossy UTF-8 conversion. A control byte does **not** round-trip the same way: the
/// whole report line, this substitution included, passes through
/// `error.rs`'s own `displayable` before it is written, which turns
/// every byte below `0x20` (other than tab/newline/CR) into `?` --
/// measured directly against the oracle, `call date "01"x` reports
/// `found "?"`, not the raw byte.
#[test]
fn a_high_byte_round_trips_raw_and_a_control_byte_becomes_a_placeholder() {
    let (code, stderr) = failure_bytes(b"call date \"ff\"x\n");
    assert_eq!(code, 216, "{:?}", String::from_utf8_lossy(&stderr));
    assert!(
        stderr.windows(10).any(|w| w == b"found \"\xff\"."),
        "{:?}",
        String::from_utf8_lossy(&stderr)
    );
    let (code, stderr) = failure(b"call date \"01\"x\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains("found \"?\"."), "{stderr}");
}

/// A `DATE` result assigned to a variable survives every allocation a
/// later clause makes, under `run_program_collect_every_alloc` (the
/// gate's own collect-on-every-allocation mode, `lib.rs`).
#[test]
fn a_dates_result_survives_the_next_calls_allocations() {
    let outcome = crate::run_program_collect_every_alloc(
        "/t.rex",
        b"n1 = date('S','20070922','S')\nn2 = date('S','20070922','S')\nsay n1 n2\n".to_vec(),
        Invocation::none(),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.stdout, b"20070922 20070922\n");
}

/// An instant within jiff's years, a year in from either end, is read as it
/// is; one outside them moves whole 400-year cycles into them; one past the
/// years chrono held reads nothing, and its offset is 0.
#[test]
fn an_offset_is_read_within_jiff_s_years() {
    let low = jiff::Timestamp::MIN.as_microsecond();
    let high = jiff::Timestamp::MAX.as_microsecond();
    let year = CYCLE_MICROS / 400;
    let mut probes = vec![
        OFFSET_FIRST,
        OFFSET_LAST,
        0,
        low,
        low + year - 1,
        low + year,
        low + year + 1,
        high,
        high - year - 1,
        high - year,
        high - year + 1,
        low - 1,
        high + 1,
        low - CYCLE_MICROS,
        high + CYCLE_MICROS,
    ];
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let span = OFFSET_LAST.abs_diff(OFFSET_FIRST);
    for _ in 0..100_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        probes.push(
            OFFSET_FIRST
                .checked_add_unsigned(state % span)
                .expect("below the span"),
        );
    }
    for at in probes {
        let moved = within_jiff_years(at).expect("within the years held");
        assert!((low..=high).contains(&moved), "{at} moved to {moved}");
        assert_eq!(
            (moved - at).rem_euclid(CYCLE_MICROS),
            0,
            "{at} moved to {moved}"
        );
        if (low + year..=high - year).contains(&at) {
            assert_eq!(moved, at);
        }
    }
    assert_eq!(within_jiff_years(OFFSET_FIRST - 1), None);
    assert_eq!(within_jiff_years(OFFSET_LAST + 1), None);
    assert_eq!(local_offset_micros(UNIX_BASE_TIME + OFFSET_FIRST - 1), 0);
    assert_eq!(local_offset_micros(UNIX_BASE_TIME + OFFSET_LAST + 1), 0);
}

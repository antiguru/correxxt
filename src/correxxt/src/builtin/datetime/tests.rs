//! `DATE` and `TIME`, each through a whole program that calls them.

use super::*;
use crate::{Invocation, run_program};
use correxxt_inventory::errors::expand;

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

#[test]
fn a_callees_own_time_r_stays_in_the_callee() {
    let stdout = output(
        b"zz = time('E')\ncall burn\ncall sub\nsay n1 n3 time('E')\nexit\nsub:\n  n1 = time('E')\n  n2 = time('R')\n  n3 = time('E')\n  return\nburn: procedure\n  do i = 1 to 20000\n    j = i * i\n  end\n  return\n",
    );
    let [before_reset, after_reset, after]: [f64; 3] = parse_numbers(&stdout);
    assert!(after_reset < before_reset, "{stdout}");
    assert!(after >= before_reset, "{stdout}");
}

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

#[test]
fn dates_day_of_year_style_round_trips_regardless_of_the_current_year() {
    assert_eq!(output(b"say date('D','265','D')\n"), "265\n");
    assert_eq!(output(b"say date('D','1','D')\n"), "1\n");
}

#[test]
fn date_day_of_year_zero_is_40_19() {
    for style in ["D", "B", "W", "F", "T", "M"] {
        let source = format!("say date('{style}','0','D')\n");
        let (code, stderr) = failure(source.as_bytes());
        assert_eq!(code, 216, "{source}");
        assert!(stderr.contains("Error 40.19:"), "{source}: {stderr}");
    }
}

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

#[test]
fn date_365_is_always_a_valid_day_of_year() {
    assert_eq!(output(b"say date('D','365','D')\n"), "365\n");
}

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

#[test]
fn time_o_offset_round_trips() {
    assert_eq!(output(b"say time('O','0','O')\n"), "0\n");
    assert_eq!(output(b"say time('O','3600000000','O')\n"), "3600000000\n");
}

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

#[test]
fn separator_errors_are_40_43_and_40_44() {
    let (code, stderr) = failure(b"call date , , , 'a'\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.43¦DATE¦4¦a⟩")), "{stderr}");
    let (code, stderr) = failure(b"call date 'b', , , ''\n");
    assert_eq!(code, 216, "{stderr}");
    assert!(stderr.contains(&expand("⟨40.44¦DATE¦1¦B¦4⟩")), "{stderr}");
}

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

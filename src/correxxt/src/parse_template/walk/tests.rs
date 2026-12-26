//! The compiled template walk, run: each test names the part of the walk it
//! is the only witness of.

use crate::{Invocation, SimConfig, SwitchMode, run_program};

/// The path these programs are reported under; nothing reads it back.
const TEST_PATH: &str = "/nonexistent/parse-walk-test.rex";

/// What `text` prints, after checking it ended cleanly.
fn stdout_of(text: &str) -> String {
    let outcome = run_program(TEST_PATH, text.as_bytes().to_vec(), Invocation::none());
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    String::from_utf8(outcome.stdout).expect("the test programs print text")
}

/// **A source that is not its own string value is asked for it once**, by
/// the walk's opening, which then walks the answer.
#[test]
fn an_object_source_is_asked_for_its_string_value_once() {
    let printed = stdout_of(
        ".local~sent = 0\n\
         parse value .thing~new with p q\n\
         say p'|'q'|'.sent\n\
         ::class thing\n\
         ::method string\n\
         .local~sent = .local~sent + 1\n\
         return 'p q'\n",
    );
    assert_eq!(printed, "p|q|1\n");
}

/// A number held as an object renders before it parses.
#[test]
fn a_number_object_source_renders_before_it_parses() {
    let printed = stdout_of("x = 2**70\nparse var x p +3 q\nsay p'|'q\n");
    assert_eq!(printed, "1.1|8059162E+21\n");
}

/// **A whole-string piece of a rendered number is the number**, past a run
/// as at the opening.
#[test]
fn a_whole_rendered_number_piece_is_the_number_past_a_run() {
    let printed = stdout_of(
        "x = 2**70\n\
         t = .identityTable~new\n\
         t[x] = 'same'\n\
         parse value x with a =(one()) b\n\
         parse value x with c\n\
         say t[a] t[b] t[c]\n\
         exit\n\
         one: return 1\n",
    );
    assert_eq!(printed, "same same same\n");
}

/// `PARSE ARG` reads the next argument at each comma, and an absent one is
/// the null string.
#[test]
fn each_comma_of_parse_arg_steps_to_the_next_argument() {
    let printed = stdout_of(
        "call show 'a b', 'c d', , 'e'\n\
         exit\n\
         show:\n\
         parse arg p q, r, s, t, u\n\
         say p'|'q'|'r'|'s'|'t'|'u'|'\n\
         return\n",
    );
    assert_eq!(printed, "a|b|c d||e||\n");
}

/// An argument past a comma that is not its own string value is asked for
/// it at its comma, after the targets before it are assigned.
#[test]
fn a_later_object_argument_is_asked_at_its_comma() {
    let printed = stdout_of(
        ".local~p = 'unset'\n\
         call show 'a b', .thing~new\n\
         exit\n\
         show:\n\
         parse arg .local~p, q\n\
         say .local~p'|'q'|'.local~seen'|'\n\
         return\n\
         ::class thing\n\
         ::method string\n\
         .local~seen = .local~p\n\
         return 'from string'\n",
    );
    assert_eq!(printed, "a b|from string|a b|\n");
}

/// **An operand is evaluated after the targets before it are assigned**,
/// which is where the compiled stream puts its ops: between two steps.
#[test]
fn an_operand_reads_a_target_the_template_assigned_before_it() {
    let printed =
        stdout_of("parse value 'k:rest k more' with key ':' . (key) tail\nsay key'|'tail'|'\n");
    assert_eq!(printed, "k| more|\n");
}

/// The same for an operand the stream computes: its ops run between the run
/// that assigned `key` and the run that searches for it.
#[test]
fn a_computed_operand_reads_a_target_the_template_assigned_before_it() {
    let printed = stdout_of(
        "parse value 'k:rest kk more' with key ':' . (key || key) tail\nsay key'|'tail'|'\n",
    );
    assert_eq!(printed, "k| more|\n");
}

/// **An unset source's `NOVALUE` hook is sent once** when the walk reads the
/// variable, and its answer, a number object, is rendered rather than the
/// variable read again.
#[test]
fn a_var_source_sends_the_novalue_hook_once() {
    let printed = stdout_of(
        ".local~sent = 0\n\
         .local~novalue = .hook~new\n\
         parse var zzunset p ' ' q\n\
         say p'|'q'|'.local~sent\n\
         ::class hook\n\
         ::method novalue\n\
         .local~sent = .local~sent + 1\n\
         return 1/3\n",
    );
    assert_eq!(printed, "0.333333333||1\n");
}

/// An unset `PARSE VAR` source raises `NOVALUE` from the walk's own read.
#[test]
fn an_unset_var_source_raises_novalue() {
    let printed = stdout_of(
        "signal on novalue\nparse var unset a '-' b\nsay 'parsed'\nexit\nnovalue:\nsay condition('D')\n",
    );
    assert_eq!(printed, "UNSET\n");
}

/// A compound source is read with its tail resolved.
#[test]
fn a_compound_var_source_reads_its_resolved_tail() {
    let printed = stdout_of("i = 7\ns.7 = 'p q'\nparse var s.i f ' ' g\nsay f'|'g'|'\n");
    assert_eq!(printed, "p|q|\n");
}

/// **A compound source is read once, before any operand runs**: a target that
/// is the compound itself, and an operand after it that moves the tail and
/// changes the old compound, leave what is parsed as it was read.
#[test]
fn a_compound_source_is_read_once_past_a_run() {
    let printed = stdout_of(
        "i = 7\ns.7 = 'a-b c'\ns.8 = 'x-y z'\n\
         parse var s.i s.i (f()) bb ' ' cc\n\
         say s.7'|'bb'|'cc'|'i\n\
         exit\n\
         f: i = 8; s.7 = 'changed'; return '-'\n",
    );
    assert_eq!(printed, "changed|b|c|8\n");
}

/// **An unset compound source's `NOVALUE` hook is sent once**, by the walk's
/// read, with a computed operand after it.
#[test]
fn an_unset_compound_source_sends_the_novalue_hook_once() {
    let printed = stdout_of(
        ".local~sent = 0\n\
         .local~novalue = .hook~new\n\
         d = '.'\n\
         parse var zz.1 p (d) q\n\
         say p'|'q'|'.local~sent\n\
         ::class hook\n\
         ::method novalue\n\
         .local~sent = .local~sent + 1\n\
         return 'ab.cd'\n",
    );
    assert_eq!(printed, "ab|cd|1\n");
}

/// A stem source parses the stem's default value, with no `NOVALUE`.
#[test]
fn a_stem_source_parses_its_default_value() {
    let printed = stdout_of(
        "signal on novalue\nd = ' '\ns. = 'p q'\nparse var s. f (d) g\nsay f'|'g'|'\n\
         t. = 'r s'\ndrop t.\nparse var t. f (d) g\nsay f'|'g'|'\nexit\n\
         novalue: say 'novalue' condition('D')\n",
    );
    assert_eq!(printed, "p|q|\nT.||\n");
}

/// **The parse string stays rooted while a target overwrites its variable**:
/// with a collection at every allocation, the pieces built after `s` is
/// assigned would otherwise find their source collected.
#[test]
fn a_var_source_its_own_target_overwrites_stays_rooted() {
    let config = SimConfig::parse("sim:7,gc=1").expect("a sim spec");
    let outcome = run_program(
        TEST_PATH,
        b"do i = 1 to 3\n\
          s = copies('x', 30) 'yyyyyyyyyyyy zzzzzzzzzzzzzz' i\n\
          parse var s s ' ' t ' ' u ' ' v\n\
          end\n\
          say length(s) t u v\n"
            .to_vec(),
        Invocation::none().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(
        outcome
            .stdout
            .starts_with(b"30 yyyyyyyyyyyy zzzzzzzzzzzzzz 3\n"),
        "{}",
        String::from_utf8_lossy(&outcome.stdout)
    );
}

/// **A line is read once and filed as a string of its own** where the
/// template goes on past a computed operand: the run after the operand walks
/// the line the opening read, not the queue's next one, short or long.
#[test]
fn a_pulled_line_is_read_once_and_walked_on_past_a_run() {
    let printed = stdout_of(
        "queue 'a-b'\n\
         queue 'a longer line than seven-and more'\n\
         queue 'left'\n\
         parse pull x (f()) y\n\
         parse pull p (f()) q\n\
         say x'|'y'|'p'|'q'|'queued()\n\
         exit\n\
         f: return '-'\n",
    );
    assert_eq!(printed, "a|b|a longer line than seven|and more|1\n");
}

/// A filed line stays rooted while the operand after it runs: with a
/// collection at every allocation, the run would otherwise walk a collected
/// string.
#[test]
fn a_filed_line_stays_rooted_across_its_operand() {
    let config = SimConfig::parse("sim:7,gc=1").expect("a sim spec");
    let outcome = run_program(
        TEST_PATH,
        b"do i = 1 to 3\n\
          queue copies('x', 30)'-yyyyyyyyyyyy zzzzzzzzzzzzzz' i\n\
          parse pull s (f()) t ' ' u ' ' v\n\
          end\n\
          say length(s) t u v\n\
          exit\n\
          f: return copies('-', 1)\n"
            .to_vec(),
        Invocation::none().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(
        outcome
            .stdout
            .starts_with(b"30 yyyyyyyyyyyy zzzzzzzzzzzzzz 3\n"),
        "{}",
        String::from_utf8_lossy(&outcome.stdout)
    );
}

/// **A compound source stays rooted while a target overwrites it**: with a
/// collection at every allocation, the pieces built after `s.i` is assigned,
/// before the walk is filed for the operand, would otherwise find their source
/// collected.
#[test]
fn a_compound_source_its_own_target_overwrites_stays_rooted() {
    let config = SimConfig::parse("sim:7,gc=1").expect("a sim spec");
    let outcome = run_program(
        TEST_PATH,
        b"do i = 1 to 3\n\
          s.i = copies('x', 30) 'yyyyyyyyyyyy zzzzzzzzzzzzzz' i\n\
          parse var s.i s.i ' ' t ' ' u (f()) v\n\
          end\n\
          say length(s.3) t u v\n\
          exit\n\
          f: return copies(' ', 1)\n"
            .to_vec(),
        Invocation::none().with_switch_mode(SwitchMode::Sim(config)),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(
        outcome
            .stdout
            .starts_with(b"30 yyyyyyyyyyyy zzzzzzzzzzzzzz 3\n"),
        "{}",
        String::from_utf8_lossy(&outcome.stdout)
    );
}

/// **A traced clause is walked with the template engine's lines**: the
/// source's `>K>` and each string's folded `>>>`, at the opening and at a
/// comma, the operand's own lines and `>>>`, then each target's, and an
/// operand that turns the trace off leaves the lines after it out.
#[test]
fn a_traced_clause_is_walked_with_the_engines_lines() {
    let outcome = run_program(
        TEST_PATH,
        b"trace r\n\
          v = 'ab-cd ef'\n\
          parse upper var v a (f()) b, c (f()) d\n\
          call g 'k-l', 'm n'\n\
          exit\n\
          f: trace o; return '-'\n\
          g: trace i\n\
          arg x (f()) y, z\n\
          return\n"
            .to_vec(),
        Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stderr),
        "     2 *-* v = 'ab-cd ef'\n\
         \x20      >>>   \"ab-cd ef\"\n\
         \x20    3 *-* parse upper var v a (f()) b, c (f()) d\n\
         \x20      >K>   \"VAR\" => \"ab-cd ef\"\n\
         \x20      >>>   \"AB-CD EF\"\n\
         \x20    6 *-*   f:\n\
         \x20    6 *-*   trace o;\n\
         \x20      >>>   \"-\"\n\
         \x20      >>>   \"AB\"\n\
         \x20      >>>   \"CD EF\"\n\
         \x20      >>>   \"\"\n\
         \x20    6 *-*   f:\n\
         \x20    6 *-*   trace o;\n\
         \x20      >>>   \"-\"\n\
         \x20      >>>   \"\"\n\
         \x20      >>>   \"\"\n\
         \x20    4 *-* call g 'k-l', 'm n'\n\
         \x20    7 *-*   g:\n\
         \x20    7 *-*   trace i\n\
         \x20    8 *-*   arg x (f()) y, z\n\
         \x20      >>>     \"K-L\"\n\
         \x20    6 *-*     f:\n\
         \x20    6 *-*     trace o;\n\
         \x20      >F>     F => \"-\"\n\
         \x20      >>>     \"-\"\n\
         \x20      >=>     X <= \"K\"\n\
         \x20      >=>     Y <= \"L\"\n\
         \x20      >>>     \"M N\"\n\
         \x20      >=>     Z <= \"M N\"\n\
         \x20    9 *-*   return\n\
         \x20    5 *-* exit\n"
    );
}

/// `SOURCE` and `VERSION` build their strings in the opening, which walks
/// them on past a computed operand, and a comma past the line parses the
/// null string.
#[test]
fn source_and_version_walk_on_past_a_run() {
    let printed = stdout_of(
        "parse source s (sp()) .\n\
         parse version v (f()) w (sp()) ., c\n\
         say s'|'v'|'left(w, 6)'|'c'|'\n\
         exit\n\
         f: return '-'\n\
         sp: return ' '\n",
    );
    let system = String::from_utf8_lossy(crate::version::PLATFORM);
    assert_eq!(printed, format!("{system}|REXX|ooRexx||\n"));
}

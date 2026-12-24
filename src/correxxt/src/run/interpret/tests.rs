//! The stops of interactive trace, where a line leaves the clause that the code is stopped at.

use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What a program writes that turns interactive trace on with `trace ?a`, and stops after `body`,
/// where each stop reads the next of `lines`. The destination of the trace writes the notice as
/// `notice` and a clause after `>`, and leaves out all else.
fn stops(body: &str, lines: &[&str]) -> String {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| format!("'{}'", line.replace('\'', "''")))
        .collect();
    let source = format!(
        "\
.local~lines = .array~of({})
.debugInput~destination(.typed~new); .traceOutput~destination(.shown~new)
{body}
exit
::class typed
::method lineIn
  if .lines~isEmpty then do; say 'read nothing'; return ''; end
  line = .lines~delete(1); say 'read' line; return line
::class shown
::method lineOut
  line = arg(1)~makeString
  if line~word(1) = '+++', line~word(2)~left(1) \\= '\"' then say 'notice'
  if line~word(2) = '*-*' then say '>' line~subword(3)
  return 0
",
        lines.join(", ")
    );
    let plain = run_program("/t.rex", source.clone().into_bytes(), Invocation::none());
    let swept = run_program_collect_every_alloc("/t.rex", source.into_bytes(), Invocation::none());
    let stdout = String::from_utf8_lossy(&plain.stdout).into_owned();
    assert_eq!(String::from_utf8_lossy(&swept.stdout), stdout);
    assert_eq!(swept.exit_code, plain.exit_code);
    stdout
}

/// A line that uses TRACE and then leaves by SIGNAL has no other stop to end, so the stop at the
/// label is the one that doesn't happen.
#[test]
fn a_trace_before_a_signal_leaves_out_the_next_stop() {
    let body = "trace ?a; nop; say 'not reached'\nthere: say 'there'\nsay 'on'; trace off";
    assert_eq!(
        stops(body, &["trace ?a; signal there"]),
        "\
> nop;
notice
read trace ?a; signal there
> there:
> say 'there'
there
read nothing
> say 'on';
on
read nothing
> trace off
read nothing
> exit
"
    );
    assert_eq!(
        stops(body, &["signal there"]),
        "\
> nop;
notice
read signal there
> there:
read nothing
> say 'there'
there
read nothing
> say 'on';
on
read nothing
> trace off
read nothing
> exit
"
    );
}

/// A stop that such a line leaves out isn't one of those that `TRACE n` counts.
#[test]
fn a_stop_left_out_for_a_trace_is_not_counted() {
    let body = "trace ?a; nop; say 'not reached'\nthere: say 1\nsay 2\nsay 3\nsay 4";
    assert_eq!(
        stops(body, &["trace 2; signal there"]),
        "\
> nop;
notice
read trace 2; signal there
> there:
> say 1
1
> say 2
2
> say 3
3
read nothing
> say 4
4
read nothing
> exit
"
    );
    assert_eq!(
        stops(body, &["trace 2"]),
        "\
> nop;
notice
read trace 2
> say 'not reached'
not reached
> there:
> say 1
1
read nothing
> say 2
2
read nothing
> say 3
3
read nothing
> say 4
4
read nothing
> exit
"
    );
}

/// `TRACE -n` hides the clauses whose stops it leaves out, and then gives back the setting that it
/// found. The stop at the label, which the TRACE itself leaves out, is hidden too and not counted.
#[test]
fn a_negative_count_gives_the_setting_back() {
    let body = "trace ?a; nop; say 'not reached'\nthere: x = 1\nx = 2\nsay trace()\nsay trace()";
    assert_eq!(
        stops(body, &["trace -2; signal there", "trace ?i", ""]),
        "\
> nop;
notice
read trace -2; signal there
> say trace()
?A
read trace ?i
> say trace()
?I
read \n\
> exit
"
    );
}

/// `env.debugging.notice`: once for each time that interactive trace is turned on.
#[test]
fn the_notice_comes_again_after_the_trace_was_off() {
    let body = "\
trace ?a; nop; nop
call trace 'o'
trace ?a; nop; nop
call trace 'o'
do 2; call sub; end
exit
sub: trace ?a; nop; return";
    assert_eq!(
        stops(body, &["", "trace r"]),
        "\
> nop;
notice
read \n\
> nop
read trace r
> call trace 'o'
> nop;
notice
read nothing
> nop
read nothing
> call trace 'o'
> nop;
notice
read nothing
> return
> nop;
notice
read nothing
> return
"
    );
}

/// The object that is asked for a line stops at no clause of its own, and does stop again when it
/// failed to answer.
#[test]
fn a_failure_to_read_a_line_leaves_the_stops_as_they_were() {
    let source = "\
.debugInput~destination(.typed~new); .traceOutput~destination(.quiet~new)
.local~count = 0
signal on syntax
trace ?a
nop
say 'not reached'
syntax: say 'error' condition('o')~code .count
nop
exit
::class typed
::method lineIn
  trace ?a
  .local~count = .count + 1
  if .count = 1 then raise syntax 93.900 array('x')
  if .count = 2 then say 'asked again'
  return ''
::class quiet
::method lineOut; return 0
";
    let ran = run_program("/t.rex", source.as_bytes().to_vec(), Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout),
        "asked again\nerror 93.900 2\n"
    );
}

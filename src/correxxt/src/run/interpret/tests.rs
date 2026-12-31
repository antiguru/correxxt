//! The stops of interactive trace, where a line leaves the clause that the code is stopped at.

use crate::{Invocation, run_program, run_program_collect_every_alloc};

/// What a program writes that turns interactive trace on with `trace ?a`, and stops after `body`,
/// where each stop reads the next of `lines`. The destination of the trace writes the notice as
/// `notice` and a clause after `>`, and leaves out all else.
fn stops(body: &str, lines: &[&str]) -> String {
    output(program(body, lines))
}

/// The same for the program compiled, which runs without its source.
fn stops_compiled(body: &str, lines: &[&str]) -> String {
    let source = program(body, lines);
    output(crate::compiled::write_image(&source, b"/t.rex", false))
}

/// The program that [`stops`] runs.
fn program(body: &str, lines: &[&str]) -> Vec<u8> {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| format!("'{}'", line.replace('\'', "''")))
        .collect();
    format!(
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
    )
    .into_bytes()
}

/// What `program` writes, which is the same with a collection at every allocation.
fn output(program: Vec<u8>) -> String {
    let plain = run_program("/t.rex", program.clone(), Invocation::none());
    let swept = run_program_collect_every_alloc("/t.rex", program, Invocation::none());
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

/// The clauses of a compiled program show nothing and have no stop, but `TRACE n` counts those
/// that would have one: here `say 'a'`, the assignment and the INTERPRET.
#[test]
fn a_count_takes_in_the_clauses_without_their_source() {
    let body =
        "interpret 'trace ?a; say 1; say 2'; say 'a'; x = 3\ninterpret 'say x; say 4; say 5'";
    let start = "> say 1;\n1\nnotice\n";
    for (count, rest) in [
        (
            4,
            "> say 2\n2\na\n> say x;\n3\nread nothing\n> say 4;\n4\nread nothing\n> say 5\n5\nread nothing\n",
        ),
        (
            5,
            "> say 2\n2\na\n> say x;\n3\n> say 4;\n4\nread nothing\n> say 5\n5\nread nothing\n",
        ),
        (
            -4,
            "2\na\n> say x;\n3\nread nothing\n> say 4;\n4\nread nothing\n> say 5\n5\nread nothing\n",
        ),
        (
            -5,
            "2\na\n3\n> say 4;\n4\nread nothing\n> say 5\n5\nread nothing\n",
        ),
        (-7, "2\na\n3\n4\n5\n"),
    ] {
        let line = format!("trace {count}");
        assert_eq!(
            stops_compiled(body, &[&line]),
            format!("{start}read {line}\n{rest}")
        );
    }
}

/// The stop that a TRACE before a SIGNAL leaves out is the one that the clause at the label would
/// have, in a compiled program too. `TRACE n` counts from the clause after it.
#[test]
fn a_trace_before_a_signal_leaves_out_a_clause_without_its_source() {
    let body = "\
interpret 'trace ?a; nop; say 0'; say 'not reached'
there: say 1
interpret 'say 3; say 4'";
    for (line, rest) in [
        (
            "trace ?a; signal there",
            "1\n> say 3;\n3\nread nothing\n> say 4\n4\nread nothing\n",
        ),
        (
            "trace 3; signal there",
            "1\n> say 3;\n3\n> say 4\n4\nread nothing\n",
        ),
        ("trace -3; signal there", "1\n3\n> say 4\n4\nread nothing\n"),
        ("trace -4; signal there", "1\n3\n4\n"),
    ] {
        assert_eq!(
            stops_compiled(body, &[line]),
            format!("> nop;\nnotice\nread {line}\n{rest}")
        );
    }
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

/// A halt asked for while a pause reads its line, served in the library's `LINEIN` that the read
/// sends, is the paused clause's, so that the program's `SIGNAL ON HALT` traps it, here with the
/// input at its end. Taken in that `LINEIN`, it was an untrapped 4.1.
// spec: conc.halt.deviation.294
#[test]
fn a_halt_while_a_pause_reads_its_line_is_the_paused_clauses() {
    let source = b"signal on halt\ntrace ?r\nsay 'one'\nexit 0\nhalt: trace n; say 'trapped'\n";
    let outcome = crate::on_thread_of(crate::INTERPRETER_STACK_BYTES, move || {
        super::HALT_BEFORE_DEBUG_READ.set(true);
        crate::execute_kept(
            b"/t.rex",
            source.to_vec(),
            crate::Entry::Run,
            Invocation::none(),
            Some(crate::RunStack::Own(crate::INTERPRETER_STACK_BYTES)),
        )
    });
    let stdout = String::from_utf8_lossy(&outcome.stdout);
    assert_eq!(
        (stdout.lines().last(), outcome.exit_code),
        (Some("trapped"), 0),
        "{stdout}\n{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

use std::sync::{Arc, Mutex};

use crate::{Invocation, Outcome, Sinks};

std::thread_local! {
    /// Has the next wait for a moved write on this thread fail.
    pub(super) static FAIL_WAIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts an activity that makes garbage and counts for as long as `.local~spin` holds, beside the
/// code under test. Its code is a package of its own, which nothing traces.
const SPINNER: &str = "\
.local~spin = 1; .local~spun = 0
.routine~new('spin', .array~of('do while .local~spin', -
  '.local~spun = .local~spun + 1', -
  'garbage = .array~of(copies(''g'', 9), .local~spun)', 'end'))~start('CALL')
";

/// Runs `program` with every write to standard error moved: each ends at once, and the activity
/// that writes waits off the baton for it as for a write that waits for room. `stressed` collects
/// at every allocation. Answers the outcome, with all that was written to each stream in it.
fn run(program: &str, moving: bool, stressed: bool) -> Outcome {
    let source = format!("{SPINNER}{program}").into_bytes();
    run_as(source, moving, |source, invocation| {
        if stressed {
            crate::run_program_collect_every_alloc("p.rex", source, invocation)
        } else {
            crate::run_program_named(b"p.rex", source, invocation)
        }
    })
}

/// [`run`] of `source` alone, as `start` runs it. The wait of the trace line of a clause `x = 1`
/// fails.
fn run_as(
    source: Vec<u8>,
    moving: bool,
    start: impl FnOnce(Vec<u8>, Invocation) -> Outcome,
) -> Outcome {
    let written = Arc::new(Mutex::from([Vec::new(), Vec::new()]));
    let sink = |which: usize| {
        let written = Arc::clone(&written);
        move |bytes: &[u8]| {
            written.lock().expect("the written bytes")[which].extend_from_slice(bytes);
            if moving && which == 1 {
                FAIL_WAIT.set(bytes.ends_with(b"*-* x = 1\n"));
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    crate::standard_streams::Moved {
                        written: bytes.len(),
                        begun: crate::standard_streams::halts(),
                    },
                ));
            }
            Ok(())
        }
    };
    let invocation = Invocation::none().with_sinks(Sinks {
        stdout: Box::new(sink(0)),
        stderr: Box::new(sink(1)),
        stdout_terminal: false,
        unbuffered: false,
        own_descriptors: false,
    });
    let mut outcome = start(source, invocation);
    let mut written = written.lock().expect("the written bytes");
    for (which, left) in [&mut outcome.stdout, &mut outcome.stderr]
        .into_iter()
        .enumerate()
    {
        written[which].append(left);
        *left = std::mem::take(&mut written[which]);
    }
    outcome
}

/// Code whose trace lines are of every kind, in each place that writes one.
const TRACED: &str = "\
x = .body~new~run
trace n
.local~spin = 0
say x
say .local~spun
exit
::options trace i
::class body
::method run
  expose g
  a = 1 + 2; b.a = -a; c = b.a || 'x'; d. = 'stem' a
  parse value a 'q r' with x . y 2 z
  parse var x (a) w
  interpret 'e = a + 1; e = e || (e a)'
  if a > 1, \\(a = 9) then e = .nil; else nop
  select case a; when 2, 3 then e = .environment~class; otherwise nop; end
  do i = 1 to 2 by 1 for 2 while i < 3; e = i; end
  do i = 1 until i = 2; e = i; end
  do label l e over .array~of('v' || a, 'w' || a) for 2; f = e~upper; leave l; end
  do with index k item v over .stem~of(('k' || a, 'v' || a)); f = k v; end
  f = inner('n' || a, , 'o' || a)
  call inner 'm' || a, 'p' || a
  call alias >a, >b.
  f = outer('n' || a) || .traced~new~meth('m' || a)
  f = .traced~new~~\"ATTR=\"('s' || a)~attr
  f~length
  e = rexx:array~id
  f = .array~of('a' || a, .array~of('b' || a))~makestring('l', ',')
  f = max(a, 2, length('ab' || a)) || substr('abc' || a, 2)
  numeric digits length(a) + 10
  address value 'sy' || 'stem'
  'exit' (a - 28)
  drop f
  signal value 'NE' || 'XT'
  next:
  signal on syntax name caught
  f = 'x' || a + 1
  caught:
  guard off
  g = 1
  guard on when g = 1
  g = 'g' || a
  return a c g y w
inner: procedure; use strict arg p, q = ('d' || 1), r = ('e' || 2); return p || q || r
alias: procedure; use arg >p, >q.; p = p || 1; q.p = p; return
::routine outer
  use arg p
  return p || 'r'
::class traced
::attribute attr
::method meth
  use arg p
  forward continue message 'other' array (p || 'f')
  return p || 'y'
::method other
  use arg p
  return p || 'o'
";

/// **Other activities run and the collector collects while a trace line waits for room, in every
/// place that writes one, and each clause goes on with its values** (Deviation 16): code whose
/// trace lines are of every kind writes the same lines, and answers the same, whether or not each
/// line's write waits while another activity makes garbage, with a collection at every allocation.
// spec: conc.activities.deviation.16
#[test]
fn a_waiting_trace_line_keeps_its_clauses_values() {
    let plain = run(TRACED, false, false);
    let lines = String::from_utf8_lossy(&plain.stderr);
    assert_eq!(answered(&plain).0, "31 -3x g31  ", "{lines}");
    for kind in [
        "*-*", "+++", ">>>", ">.>", ">=>", ">A>", ">C>", ">E>", ">F>", ">I>", "<I<", ">K>", ">L>",
        ">M>", ">N>", ">O>", ">P>", ">R>", ">V>",
    ] {
        assert!(lines.contains(kind), "no {kind} line in\n{lines}");
    }
    let moved = run(TRACED, true, true);
    for (moved, plain) in String::from_utf8_lossy(&moved.stderr)
        .lines()
        .zip(lines.lines())
    {
        assert_eq!(moved, plain);
    }
    assert_eq!(moved.stderr.len(), plain.stderr.len());
    let (answer, spun) = answered(&moved);
    assert_eq!(answer, answered(&plain).0);
    // The other activity ran while the lines waited: at least once for each.
    assert!(spun >= lines.lines().count(), "{spun}");
}

/// What the program that `outcome` is of answers, and how often the other activity counted.
fn answered(outcome: &Outcome) -> (String, usize) {
    let output = String::from_utf8_lossy(&outcome.stdout);
    let mut lines = output.lines();
    let answer = lines.next().unwrap_or_default().to_owned();
    let spun = lines.next().and_then(|line| line.parse().ok());
    (answer, spun.unwrap_or_default())
}

/// **A failure that ends a trace line's wait is raised in the traced clause**, where the program's
/// trap takes it: here the wait of the line of `x = 1` fails.
// spec: conc.activities.deviation.16
#[test]
fn a_failed_wait_of_a_trace_line_is_its_clause_s() {
    let source = "signal on syntax name caught\ntrace r\nx = 1\ntrace n\nsay 'not raised'\nexit\n\
                  caught: trace n\nsay condition('o')~code sigl\n";
    let outcome = run_as(source.into(), true, |source, invocation| {
        crate::run_program_named(b"p.rex", source, invocation)
    });
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "11.1 3\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

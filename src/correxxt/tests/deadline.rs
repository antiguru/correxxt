//! The crate-side watchdog: a run that does not terminate ends as a bounded,
//! distinguishable outcome instead of running for ever.

#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

mod watchdog;

use std::time::{Duration, Instant};

use correxxt::{DEADLINE_EXIT, DEADLINE_REPORT, Invocation, Outcome, run_program};

/// A path for a program that was never on disk, matching what the other
/// in-process harnesses pass.
const PATH: &str = "<deadline test>";

/// A `REPLY` whose remainder forwards back into the method it is in.
const SELF_FORWARD: &[u8] =
    b"o = .K~new\no~m\nsay 'returned'\n::class K\n::method m\n  reply\n  forward message('M')\n";

/// Long enough that a machine under load cannot reach it by being slow, short
/// enough to keep this file's own runtime down. The corpus's slowest program
/// is two orders of magnitude below `watchdog::ROW_DEADLINE`, which is itself
/// far above this.
const SHORT: Duration = Duration::from_millis(500);

fn under_deadline(text: &[u8], limit: Duration) -> Outcome {
    run_program(PATH, text.to_vec(), Invocation::none().with_deadline(limit))
}

/// The witness: the self-forward ends at its deadline instead of running for
/// ever, on both engines, and says so.
#[test]
fn the_self_forward_ends_at_its_deadline_on_both_engines() {
    let started = Instant::now();
    let outcome = under_deadline(SELF_FORWARD, SHORT);
    let elapsed = started.elapsed();

    assert_eq!(
        outcome.exit_code,
        DEADLINE_EXIT,
        "stderr={:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.stderr, DEADLINE_REPORT);
    assert_eq!(outcome.stdout, b"returned\n");
    assert!(
        elapsed >= SHORT,
        "returned after {elapsed:?}, inside its own {SHORT:?} bound -- \
         something other than the deadline ended this run"
    );
    // Generous rather than tight: what is under test is "bounded at all".
    // The check is per `Deadline::CLAUSES_PER_CHECK` clauses, so the
    // overshoot is however long that many clauses take.
    assert!(
        elapsed < SHORT * 20,
        "took {elapsed:?} to come back from a {SHORT:?} bound"
    );
}

/// The neighbour that says which half of the program is doing the work: the
/// same shape with a *valued* `reply` terminates on its own, well inside a
/// deadline it therefore never reaches.
#[test]
fn a_valued_reply_ends_the_same_program() {
    let text = b"o = .K~new\no~m\nsay 'returned'\n::class K\n::method m\n  reply 1\n  forward message('M')\n";
    let outcome = under_deadline(text, SHORT);
    assert_ne!(
        outcome.exit_code,
        DEADLINE_EXIT,
        "a valued reply must not reach the deadline; stderr={:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        outcome.stdout,
        b"returned\n",
        "stderr={:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// A deadline that is never reached changes nothing, byte for byte.
#[test]
fn a_deadline_a_run_finishes_inside_changes_nothing() {
    let programs: &[&[u8]] = &[
        b"say 'a'\n",
        b"do i = 1 to 100; say i; end\n",
        b"say 1/0\n",
        b"o = .K~new\nsay o~m\n::class K\n::method m\n  reply 7\n  say 'rest'\n",
        b"signal on syntax name h\nsay 1/0\nh: say 'trapped' sigl\n",
    ];
    for text in programs {
        let bounded = under_deadline(text, Duration::from_secs(600));
        let plain = run_program(PATH, text.to_vec(), Invocation::none());
        assert_eq!(
            (bounded.exit_code, &bounded.stdout, &bounded.stderr),
            (plain.exit_code, &plain.stdout, &plain.stderr),
            "a deadline nothing reached moved the answer for {:?}",
            String::from_utf8_lossy(text)
        );
    }
}

/// The deadline is not a Rexx condition: no trap takes it, and the handler
/// that would have caught a real one never runs.
#[test]
fn no_trap_catches_the_deadline() {
    let programs: &[&[u8]] = &[
        b"signal on any name h\ndo forever; nop; end\nh: say 'trapped'\n",
        b"call on any name h\ndo forever; nop; end\nh: say 'trapped'\nreturn\n",
        b"signal on syntax name h\ndo forever; nop; end\nh: say 'trapped'\n",
    ];
    for text in programs {
        let outcome = under_deadline(text, SHORT);
        assert_eq!(
            outcome.exit_code,
            DEADLINE_EXIT,
            "{:?}",
            String::from_utf8_lossy(text)
        );
        assert_eq!(outcome.stdout, b"", "a handler ran");
        assert_eq!(outcome.stderr, DEADLINE_REPORT);
    }
}

/// The report names no error number and no condition, so nothing reading
/// stderr can classify it as a raised condition.
#[test]
fn the_report_is_not_a_condition() {
    let deadline = under_deadline(b"do forever; nop; end\n", SHORT);
    let raised = run_program(PATH, b"say 1/0\n".to_vec(), Invocation::none());

    let has_error_line = |bytes: &[u8]| {
        bytes
            .split(|byte| *byte == b'\n')
            .any(|line| line.starts_with(b"Error "))
    };
    assert!(has_error_line(&raised.stderr), "the control moved");
    assert!(!has_error_line(&deadline.stderr));
    assert!(!deadline.stderr.contains(&b'.'));
    assert_ne!(deadline.exit_code, raised.exit_code);
    // Outside the band a condition's `256 - major` occupies, which is what
    // stops a program expecting a condition from passing on a hang.
    assert!(!(157..=253).contains(&DEADLINE_EXIT));
}

/// A run that had already written to stderr is still read as one that did not
/// finish.
#[test]
fn a_run_that_traced_before_its_deadline_still_reads_as_unfinished() {
    let outcome = under_deadline(b"trace i\nnop\ntrace o\ndo forever; nop; end\n", SHORT);
    assert!(
        outcome.stderr.starts_with(b"     "),
        "the control moved: nothing was traced before the deadline, so this \
         says nothing about which end the report lands at; stderr={:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(outcome.stderr.ends_with(DEADLINE_REPORT));
    assert!(watchdog::did_not_finish(&outcome));
    assert_eq!(outcome.exit_code, DEADLINE_EXIT);
}

/// A deadline fires even where the failure is on a path that discards
/// failures on purpose.
#[test]
fn a_finalizer_that_outlives_the_deadline_is_still_reported() {
    let looping = b"o = .K~new\ndrop o\ncall gc 'Force'\nsay 'after'\n\
                    ::class K\n::method uninit\n  do forever; nop; end\n";
    let control = b"o = .K~new\ndrop o\ncall gc 'Force'\nsay 'after'\n\
                    ::class K\n::method uninit\n  return\n";
    let outcome = under_deadline(looping, SHORT);
    assert_eq!(
        outcome.exit_code,
        DEADLINE_EXIT,
        "a deadline reached inside UNINIT was discarded; stdout={:?} stderr={:?}",
        String::from_utf8_lossy(&outcome.stdout),
        String::from_utf8_lossy(&outcome.stderr)
    );
    let control = under_deadline(control, Duration::from_secs(600));
    assert_eq!(
        control.exit_code,
        0,
        "the control must reach its own finalizer cleanly; stderr={:?}",
        String::from_utf8_lossy(&control.stderr)
    );
}

/// Every shape of unbounded run this crate can be made to take, bounded.
#[test]
fn every_unbounded_shape_this_crate_can_take_is_bounded() {
    let shapes: &[(&str, &[u8])] = &[
        ("do forever", b"do forever\n  nop\nend\n"),
        ("do forever, empty body", b"do forever\nend\n"),
        ("do while", b"do while 1 = 1\n  nop\nend\n"),
        ("do until", b"do until 1 = 0\n  nop\nend\n"),
        ("do by, no to", b"do zi = 1 by 1\n  nop\nend\n"),
        (
            "nested do forever",
            b"do forever\n  do forever\n    nop\n  end\nend\n",
        ),
        (
            "do forever with IF",
            b"do forever\n  if 1 = 1 then nop\nend\n",
        ),
        (
            "do forever with SELECT",
            b"do forever\n  select\n    when 1 = 1 then nop\n    otherwise nop\n  end\nend\n",
        ),
        (
            "do forever calling a label",
            b"do forever\n  call sub\nend\nsub: return\n",
        ),
        (
            "do forever with INTERPRET",
            b"do forever\n  interpret 'nop'\nend\n",
        ),
        ("INTERPRET of a loop", b"interpret 'do forever; nop; end'\n"),
        ("SIGNAL to its own label", b"zl:\nsignal zl\n"),
        ("SIGNAL loop through a label", b"zl:\nnop\nsignal zl\n"),
        (
            "a loop inside a method",
            b"say .K~new~m\n::class K\n::method m\n  do forever\n    nop\n  end\n",
        ),
        (
            "a loop inside a routine",
            b"call zr\n::routine zr\n  do forever\n    nop\n  end\n",
        ),
        (
            "a loop inside a replied body",
            b"o = .K~new\no~m\n::class K\n::method m\n  reply 1\n  do forever\n    nop\n  end\n",
        ),
        ("the self-forward reply drain", SELF_FORWARD),
        // **The row that says where the check has to be.** This recursion
        // iterates no loop, transfers by no `SIGNAL` and resumes no reply, so
        // a deadline honoured at those cycles instead of at the clause
        // boundary never sees it. Unbounded only in time: the nesting ends in
        // 11.1 once the control stack is full. Measured with no deadline in
        // the optimized `test` profile, that is about 3.3 s on i686 and
        // about 4.6 s on x86_64, where the run peaks at about 3.4 GB
        // resident. Both are inside the 30 s watchdog and an 8 GB cap, so a
        // regression here fails the row with rc 245 rather than
        // `DEADLINE_EXIT`; on a host slower or tighter on memory it could
        // instead end at the watchdog or run out of memory.
        //
        // **Each level runs fifty `NOP`s** so that the deadline arrives far
        // short of that depth. With a bare `interpret zs` per level, an
        // optimized i686 build fills its stack about 0.55 s in, near enough
        // to `SHORT` that the stack won the race on CI and, before nesting
        // was bounded, aborted this binary (#1102). More `NOP`s per level
        // run out of a 32-bit heap first: on every target each level keeps
        // its fragment.
        (
            "INTERPRET recursion",
            b"zs = copies('nop; ', 50) 'interpret zs'\ninterpret zs\n",
        ),
    ];
    for (name, text) in shapes {
        let started = Instant::now();
        let outcome = watchdog::run_bounded_with(
            PATH,
            text.to_vec(),
            Invocation::none().with_deadline(SHORT),
            Duration::from_secs(30),
        );
        let elapsed = started.elapsed();
        assert_eq!(
            outcome.exit_code,
            DEADLINE_EXIT,
            "{name}: stdout={:?} stderr={:?}",
            String::from_utf8_lossy(&outcome.stdout),
            String::from_utf8_lossy(&outcome.stderr)
        );
        assert!(
            outcome.stderr.ends_with(DEADLINE_REPORT),
            "{name}: the outer bound answered, so the interpreter \
             does not see this shape: {:?}",
            String::from_utf8_lossy(&outcome.stderr)
        );
        assert!(elapsed < SHORT * 20, "{name}: took {elapsed:?}");
    }
}

/// Layer 2: a run layer 1 is not watching still comes back, and the answer
/// says which layer produced it.
#[test]
fn layer_two_returns_for_a_run_layer_one_is_not_watching() {
    let started = Instant::now();
    let outcome = watchdog::run_bounded_with(
        PATH,
        SELF_FORWARD.to_vec(),
        Invocation::none(),
        Duration::from_secs(2),
    );
    let elapsed = started.elapsed();

    assert!(watchdog::did_not_finish(&outcome));
    assert!(
        outcome.stderr.starts_with(b"rexx-watchdog: "),
        "layer 1 answered a run it was not given a deadline for: {:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, DEADLINE_EXIT);
    assert!(elapsed >= Duration::from_secs(2) && elapsed < Duration::from_secs(30));
}

/// Layer 2 gives up on a run layer 1 is not watching with what the run printed
/// before it did, on each channel, so the check that fails it shows where it
/// stopped. The run prints and then sleeps past the wait for it.
#[test]
fn layer_two_gives_up_with_what_the_run_printed() {
    let outcome = watchdog::run_bounded_with(
        PATH,
        b"say 'printed before'\ncall lineout 'STDERR', 'said before'\ncall SysSleep 5\n".to_vec(),
        Invocation::none(),
        Duration::from_secs(1),
    );
    let failure = watchdog::unfinished(&outcome, "the run").expect("layer 2 gave up on the run");
    assert!(
        outcome.stderr.starts_with(b"rexx-watchdog: ")
            && failure.contains("--- stdout\nprinted before\n")
            && failure.ends_with("said before\n"),
        "{failure}"
    );
}

/// The watchdog refuses an invocation that carries sinks of its own, which its
/// sinks would replace, before the run starts: the caller's sinks never see a
/// write.
#[test]
fn the_watchdog_refuses_an_invocation_with_sinks() {
    use std::sync::{Arc, Mutex};
    let written = Arc::new(Mutex::new(Vec::new()));
    let sink =
        |written: &Arc<Mutex<Vec<u8>>>| -> Box<dyn FnMut(&[u8]) -> std::io::Result<()> + Send> {
            let written = Arc::clone(written);
            Box::new(move |bytes| {
                written.lock().expect("unpoisoned").extend_from_slice(bytes);
                Ok(())
            })
        };
    let invocation = Invocation::none().with_sinks(correxxt::Sinks {
        stdout: sink(&written),
        stderr: sink(&written),
        stdout_terminal: false,
        unbuffered: true,
        own_descriptors: false,
    });
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        watchdog::run_bounded_with(
            PATH,
            b"say 'ran'\n".to_vec(),
            invocation,
            Duration::from_secs(30),
        )
    }))
    .expect_err("the watchdog ran an invocation that carries sinks");
    let message = refused
        .downcast_ref::<String>()
        .map(String::as_str)
        .unwrap_or_default();
    assert!(message.contains("carries sinks"), "{message}");
    assert!(written.lock().expect("unpoisoned").is_empty());
}

/// A sweep with the self-forward in it reddens that one row and completes.
#[test]
fn a_sweep_containing_the_self_forward_reddens_one_row_and_completes() {
    use rayon::prelude::*;

    let population: Vec<(&str, &[u8])> = vec![
        ("before", b"say 'before'\n"),
        ("hang", SELF_FORWARD),
        ("after", b"say 'after'\n"),
    ];
    let started = Instant::now();
    let rows: Vec<(&str, Outcome)> = population
        .par_iter()
        .map(|(name, text)| {
            (
                *name,
                watchdog::run_bounded_with(
                    PATH,
                    text.to_vec(),
                    Invocation::none().with_deadline(SHORT),
                    Duration::from_secs(30),
                ),
            )
        })
        .collect();
    let elapsed = started.elapsed();

    assert_eq!(rows.len(), 3);
    for (name, outcome) in &rows {
        match *name {
            "hang" => {
                assert_eq!(outcome.exit_code, DEADLINE_EXIT);
                assert_eq!(outcome.stderr, DEADLINE_REPORT);
            }
            other => {
                assert_eq!(outcome.exit_code, 0, "{other}");
                assert_eq!(outcome.stdout, format!("{other}\n").into_bytes(), "{other}");
            }
        }
    }
    assert!(
        elapsed < Duration::from_secs(30),
        "the sweep took {elapsed:?}: it did not complete at the deadline"
    );
}

/// A run stopped at its deadline after printing its answer, the shape `run_program` hands back.
fn stopped_after_its_answer() -> Outcome {
    Outcome::new(
        DEADLINE_EXIT,
        b"the answer\n".to_vec(),
        [&b"a complaint\n"[..], DEADLINE_REPORT].concat(),
    )
}

/// What `watchdog::finished` panics with on `outcome`, or `None` where it hands the run back.
fn finished_message(outcome: Outcome) -> Option<String> {
    std::panic::catch_unwind(|| watchdog::finished(outcome, "the probe"))
        .err()
        .map(|panic| {
            panic
                .downcast_ref::<String>()
                .cloned()
                .expect("a formatted message")
        })
}

/// `unfinished` reads a run stopped at its deadline as not finished, and its
/// message shows what the run printed; a run that ended by itself has none.
#[test]
fn an_unfinished_run_is_reported_with_what_it_printed() {
    let message = watchdog::unfinished(&stopped_after_its_answer(), "the probe")
        .expect("a run stopped at its deadline read as finished");
    assert!(
        message.starts_with("the probe did not end on its own")
            && message.contains("the answer")
            && message.contains("a complaint"),
        "{message}"
    );
    let ended = Outcome::new(0, b"the answer\n".to_vec(), Vec::new());
    assert_eq!(watchdog::unfinished(&ended, "the probe"), None);
}

/// `finished` fails a run stopped at its deadline, showing what it printed,
/// and hands back a run that ended by itself.
#[test]
fn a_run_stopped_at_its_deadline_fails_with_what_it_printed() {
    let message =
        finished_message(stopped_after_its_answer()).expect("a run stopped at its deadline passed");
    assert!(
        message.starts_with("the probe did not end on its own")
            && message.contains("the answer")
            && message.contains("a complaint"),
        "{message}"
    );
    assert_eq!(
        finished_message(Outcome::new(3, b"the answer\n".to_vec(), Vec::new())),
        None
    );
}

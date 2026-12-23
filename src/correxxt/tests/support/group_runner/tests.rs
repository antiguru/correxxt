use super::*;

/// A version line, as each side prints it.
const OURS: &str = "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 Nov 2026";

/// The build date is the only part of a version line masked: two dates mask
/// alike, and a change to any other word, the language level included, still
/// differs.
#[test]
fn only_the_build_date_of_a_version_line_is_masked() {
    let masked_text = |line: &str| String::from_utf8(masked(line.as_bytes())).unwrap();
    assert_eq!(
        masked_text(OURS),
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07"
    );
    assert_eq!(
        masked_text(&OURS.replace("14 Nov", "30 Jul")),
        masked_text(OURS)
    );
    for (from, to) in [
        ("Interpreter:", "Interpreter:x"),
        ("5.3.0", "5.3.1"),
        ("(MT)", "(ST)"),
        ("64-bit", "32-bit"),
        ("6.07", "6.06"),
        ("6.07", "6.07 extra"),
    ] {
        assert_ne!(
            masked_text(&OURS.replacen(from, to, 1)),
            masked_text(OURS),
            "{from} -> {to}"
        );
    }
}

#[test]
fn a_version_line_without_that_date_shape_is_kept_whole() {
    for line in [
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 2026-11-15",
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 Nov 2026 extra",
        "Interpreter:        REXX-ooRexx_5.3.0(MT)_64-bit 6.07 14 November 2026",
        "Interpreter: 2026",
    ] {
        assert_eq!(without_build_date(line), line);
    }
}

/// How long the first of two rows holds its turn in the turn tests.
const HOLD: std::time::Duration = std::time::Duration::from_millis(300);

/// How long a turn test may run before it fails. Each needs a few [`HOLD`]s.
const LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Turns of a test's own, which no other test's rows and none of the
/// process's [`TURNS`] take, so that only the test's own rows order it.
fn own_turns() -> &'static Turns {
    Box::leak(Box::new(Turns::new()))
}

/// Runs `body` on a thread of its own and answers what it answers, or fails
/// the test once it has run for [`LIMIT`]: a turn that a regression never
/// hands out would otherwise hold the test with no end.
fn within_limit<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    let (answer, answered) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        // The test may have stopped waiting.
        let _ = answer.send(body());
    });
    match answered.recv_timeout(LIMIT) {
        Ok(answer) => answer,
        // The body unwound before it answered: fail with its own panic.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::panic::resume_unwind(
            thread
                .join()
                .expect_err("a body that sent no answer unwound"),
        ),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("the turn test did not finish within {LIMIT:?}")
        }
    }
}

/// A row that takes its turn among `turns` and answers when its body began.
type Row = fn(&'static Turns, Box<dyn FnOnce() -> std::time::Instant>) -> std::time::Instant;

/// A row of [`rows_in_parallel`]'s pool.
fn pooled<T>(turns: &'static Turns, body: impl FnOnce() -> T) -> T {
    let _turn = turns.take(Kind::Pooled);
    body()
}

/// A row [`on_a_quiet_machine`].
fn quiet<T>(turns: &'static Turns, body: impl FnOnce() -> T) -> T {
    turns.quiet(body)
}

/// A row [`with_no_other_row_running`].
fn alone<T>(turns: &'static Turns, body: impl FnOnce() -> T) -> T {
    turns.alone(body)
}

/// The kind of turn this thread holds.
fn held() -> Option<Kind> {
    HELD.with(std::cell::Cell::get).map(|(kind, _)| kind)
}

/// Runs `first` on another thread with a body that holds its turn for
/// [`HOLD`], then `second` once `first` has its turn, and answers when
/// `first`'s body ended and when `second`'s began.
#[expect(
    clippy::disallowed_methods,
    reason = "the turns order real threads, so they are timed by the real clock"
)]
fn turn_order(first: Row, second: Row) -> (std::time::Instant, std::time::Instant) {
    let turns = own_turns();
    let (has_turn, first_has_turn) = std::sync::mpsc::channel();
    let held = std::thread::spawn(move || {
        first(
            turns,
            Box::new(move || {
                has_turn.send(()).expect("the test waits");
                std::thread::sleep(HOLD);
                std::time::Instant::now()
            }),
        )
    });
    first_has_turn.recv().expect("the first row takes its turn");
    let began = second(turns, Box::new(std::time::Instant::now));
    let ended = held.join().expect("the first row ends");
    (ended, began)
}

/// A lone row does not start beside a quiet row that is running, where a
/// second quiet row would.
#[test]
fn a_lone_row_waits_for_a_running_quiet_row() {
    let (ended, began) = within_limit(|| turn_order(quiet, alone));
    assert!(
        began >= ended,
        "the lone row began before the quiet row ended"
    );
}

/// A quiet row does not start beside a lone row that is running.
#[test]
fn a_quiet_row_waits_for_a_running_lone_row() {
    let (ended, began) = within_limit(|| turn_order(alone, quiet));
    assert!(
        began >= ended,
        "the quiet row began before the lone row ended"
    );
}

/// A pooled row does not start beside a lone row that is running.
#[test]
fn a_pooled_row_waits_for_a_running_lone_row() {
    let (ended, began) = within_limit(|| turn_order(alone, pooled));
    assert!(
        began >= ended,
        "the pooled row began before the lone row ended"
    );
}

/// With `running` holding its turn and a lone row waiting behind it, a row
/// of the same kind as `running`, which could start beside it, waits for
/// the lone row instead: answers when the lone row's body ended and when the
/// later row's began.
#[expect(
    clippy::disallowed_methods,
    reason = "the turns order real threads, so they are timed by the real clock"
)]
fn after_a_waiting_lone_row(running: Row) -> (std::time::Instant, std::time::Instant) {
    let turns = own_turns();
    let (has_turn, running_has_turn) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let first = std::thread::spawn(move || {
        running(
            turns,
            Box::new(move || {
                has_turn.send(()).expect("the test waits");
                released.recv().expect("the test releases the row");
                std::time::Instant::now()
            }),
        )
    });
    running_has_turn
        .recv()
        .expect("the running row takes its turn");
    let lone = std::thread::spawn(move || {
        alone(turns, || {
            std::thread::sleep(HOLD);
            std::time::Instant::now()
        })
    });
    while turns.rows().alone_waiting == 0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let later = std::thread::spawn(move || running(turns, Box::new(std::time::Instant::now)));
    // The later row has asked for its turn once it waits or has begun;
    // either way the release below cannot come before its ask is decided.
    std::thread::sleep(HOLD);
    release.send(()).expect("the running row waits");
    first.join().expect("the running row ends");
    let ended = lone.join().expect("the lone row ends");
    let began = later.join().expect("the later row ends");
    (ended, began)
}

/// A waiting lone row goes before a quiet row that asks after it, though the
/// quiet row could run beside the quiet row already running.
#[test]
fn a_waiting_lone_row_goes_before_a_later_quiet_row() {
    let (ended, began) = within_limit(|| after_a_waiting_lone_row(quiet));
    assert!(
        began >= ended,
        "the later quiet row went before the lone row"
    );
}

/// A waiting lone row goes before a pooled row that asks after it, though
/// the pooled row could run beside the pooled row already running.
#[test]
fn a_waiting_lone_row_goes_before_a_later_pooled_row() {
    let (ended, began) = within_limit(|| after_a_waiting_lone_row(pooled));
    assert!(
        began >= ended,
        "the later pooled row went before the lone row"
    );
}

/// A lone row asked for inside a quiet row gives that row's turn back while
/// it waits and runs, so it waits for the other quiet row only, and the
/// quiet row holds its turn again after.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the turns order real threads, so they are timed by the real clock"
)]
fn a_lone_row_inside_a_row_gives_the_rows_turn_back() {
    // A lone row that kept its row's turn would wait for itself until the
    // limit.
    let (began, ended, quiet_rows, held) = within_limit(|| {
        let turns = own_turns();
        let (has_turn, other_has_turn) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            quiet(turns, || {
                has_turn.send(()).expect("the test waits");
                std::thread::sleep(HOLD);
                std::time::Instant::now()
            })
        });
        other_has_turn.recv().expect("the other row takes its turn");
        let (began, quiet_rows, held) = quiet(turns, || {
            let began = alone(turns, std::time::Instant::now);
            (began, turns.rows().quiet, held())
        });
        let ended = other.join().expect("the other row ends");
        (began, ended, quiet_rows, held)
    });
    assert!(began >= ended, "the lone row began beside the other row");
    assert_eq!(quiet_rows, 1, "the row did not take its turn again");
    assert_eq!(held, Some(Kind::Quiet));
}

/// A lone row inside a row that unwinds still leaves the row holding its
/// turn, which the row then gives back once.
#[test]
fn a_lone_row_that_unwinds_inside_a_row_gives_the_turn_back_to_it() {
    let (inside, held, after) = within_limit(|| {
        let turns = own_turns();
        let (inside, held) = quiet(turns, || {
            let unwound = std::panic::catch_unwind(|| alone(turns, || panic!("unwinds")));
            assert!(unwound.is_err());
            (turns.rows().quiet, held())
        });
        (inside, held, turns.rows().quiet)
    });
    assert_eq!(inside, 1, "the row did not take its turn again");
    assert_eq!(held, Some(Kind::Quiet));
    assert_eq!(after, 0, "the row's turn was not given back once");
}

/// A thread whose row has ended holds no turn, so a lone row it asks for
/// later gives nothing back.
#[test]
fn a_row_that_ends_leaves_its_thread_holding_no_turn() {
    let held = within_limit(|| {
        quiet(own_turns(), || ());
        held()
    });
    assert_eq!(held, None);
}

/// A run of ours stopped at its deadline is a difference that keeps what it
/// printed, not a refusal: the deadline's report starts `correxxt: ` as a
/// refusal does, and a refusal is a row a test may list as expected.
#[test]
fn a_run_stopped_at_its_deadline_differs_with_its_output() {
    let printed = b"Tests ran:           1\nFailures:            0\n".to_vec();
    let theirs = Run {
        stdout: printed.clone(),
        stderr: Vec::new(),
        status: Some(0),
    };
    let ours = Run {
        stdout: printed.clone(),
        stderr: correxxt::DEADLINE_REPORT.to_vec(),
        status: None,
    };
    match compare(theirs, ours) {
        Outcome::Differ { ours, .. } => assert_eq!(ours.stdout, printed),
        other => panic!("read as {}", other.label()),
    }
}

/// A group copy `name` below the target's temporary directory whose driver
/// writes a file in `.File~temporaryPath` and prints that directory.
fn temporary_path_copy(name: &str) -> PathBuf {
    let run = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}-{}", std::process::id()))
        .join("run");
    if run.exists() {
        fs::remove_dir_all(&run).expect("the old copy");
    }
    fs::create_dir_all(&run).expect("the copy");
    fs::write(
        run.join("testOORexx.rex"),
        "p = .File~temporaryPath\n\
         f = .File~new('group-runner-probe', p)~absolutePath\n\
         call lineout f, 'x'\n\
         call lineout f\n\
         say p\n",
    )
    .expect("the driver");
    run
}

/// Each copy's run makes its temporary files in that copy, so runs of one
/// group at once do not share them.
#[test]
fn a_run_here_makes_its_temporary_files_in_its_own_copy() {
    let copies = ["temporary-path-a", "temporary-path-b"].map(temporary_path_copy);
    for run in &copies {
        let ran = run_crate(run, &[], SwitchMode::None);
        assert_eq!(
            ran.status,
            Some(0),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert!(
            run.join("tmp/group-runner-probe").is_file(),
            "the probe is not in {}: {}",
            run.display(),
            String::from_utf8_lossy(&ran.stdout)
        );
    }
    for run in &copies {
        fs::remove_dir_all(run.parent().expect("a parent")).expect("the copy");
    }
}

/// [`a_run_here_makes_its_temporary_files_in_its_own_copy`] for the
/// oracle's run. Gate-only, since it runs the oracle.
#[test]
fn an_oracle_run_makes_its_temporary_files_in_its_own_copy() {
    if !gate_mode() {
        eprintln!("*** SKIPPED without {GATE_ENV}");
        return;
    }
    let oracle = oracle::locate();
    let run = temporary_path_copy("temporary-path-oracle");
    let ran = run_oracle(&oracle, &run, &[]);
    assert_eq!(
        ran.status,
        Some(0),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    assert!(
        run.join("tmp/group-runner-probe").is_file(),
        "the probe is not in {}: {}",
        run.display(),
        String::from_utf8_lossy(&ran.stdout)
    );
    fs::remove_dir_all(run.parent().expect("a parent")).expect("the copy");
}

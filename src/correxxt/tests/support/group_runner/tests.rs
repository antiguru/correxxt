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

/// The turn tests share the process's [`ROWS`], so they run one at a time:
/// a lone row one test asks for would otherwise wait on another test's rows.
static TURN_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Holds [`TURN_TESTS`] for one turn test.
fn one_turn_test() -> std::sync::MutexGuard<'static, ()> {
    TURN_TESTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How long a turn test may run before it fails. Each needs a few [`HOLD`]s.
const LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Runs `body` on a thread of its own and answers what it answers, or fails
/// the test once it has run for [`LIMIT`]. A turn that a regression never
/// hands out would otherwise hold the test, and through [`TURN_TESTS`] every
/// turn test after it, with no end.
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

/// Runs `body` with the turn of a row of [`rows_in_parallel`]'s pool.
fn pooled<T>(body: impl FnOnce() -> T) -> T {
    let _turn = RowTurn::take(Kind::Pooled);
    body()
}

/// A row that takes its turn with `take` and answers when its body began.
type Row = fn(Box<dyn FnOnce() -> std::time::Instant>) -> std::time::Instant;

/// Runs `first` on another thread with a body that holds its turn for
/// [`HOLD`], then `second` once `first` has its turn, and answers when
/// `first`'s body ended and when `second`'s began.
#[expect(
    clippy::disallowed_methods,
    reason = "the turns order real threads, so they are timed by the real clock"
)]
fn turn_order(first: Row, second: Row) -> (std::time::Instant, std::time::Instant) {
    let (has_turn, first_has_turn) = std::sync::mpsc::channel();
    let held = std::thread::spawn(move || {
        first(Box::new(move || {
            has_turn.send(()).expect("the test waits");
            std::thread::sleep(HOLD);
            std::time::Instant::now()
        }))
    });
    first_has_turn.recv().expect("the first row takes its turn");
    let began = second(Box::new(std::time::Instant::now));
    let ended = held.join().expect("the first row ends");
    (ended, began)
}

/// A lone row does not start beside a quiet row that is running, where a
/// second quiet row would.
#[test]
fn a_lone_row_waits_for_a_running_quiet_row() {
    let _one = one_turn_test();
    let (ended, began) = within_limit(|| turn_order(on_a_quiet_machine, with_no_other_row_running));
    assert!(
        began >= ended,
        "the lone row began before the quiet row ended"
    );
}

/// A quiet row does not start beside a lone row that is running.
#[test]
fn a_quiet_row_waits_for_a_running_lone_row() {
    let _one = one_turn_test();
    let (ended, began) = within_limit(|| turn_order(with_no_other_row_running, on_a_quiet_machine));
    assert!(
        began >= ended,
        "the quiet row began before the lone row ended"
    );
}

/// A pooled row does not start beside a lone row that is running.
#[test]
fn a_pooled_row_waits_for_a_running_lone_row() {
    let _one = one_turn_test();
    let (ended, began) = within_limit(|| turn_order(with_no_other_row_running, pooled));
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
    let (has_turn, running_has_turn) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let first = std::thread::spawn(move || {
        running(Box::new(move || {
            has_turn.send(()).expect("the test waits");
            released.recv().expect("the test releases the row");
            std::time::Instant::now()
        }))
    });
    running_has_turn
        .recv()
        .expect("the running row takes its turn");
    let lone = std::thread::spawn(|| {
        with_no_other_row_running(|| {
            std::thread::sleep(HOLD);
            std::time::Instant::now()
        })
    });
    while ROWS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .alone_waiting
        == 0
    {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let later = std::thread::spawn(move || running(Box::new(std::time::Instant::now)));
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
    let _one = one_turn_test();
    let (ended, began) = within_limit(|| after_a_waiting_lone_row(on_a_quiet_machine));
    assert!(
        began >= ended,
        "the later quiet row went before the lone row"
    );
}

/// A waiting lone row goes before a pooled row that asks after it, though
/// the pooled row could run beside the pooled row already running.
#[test]
fn a_waiting_lone_row_goes_before_a_later_pooled_row() {
    let _one = one_turn_test();
    let (ended, began) = within_limit(|| after_a_waiting_lone_row(pooled));
    assert!(
        began >= ended,
        "the later pooled row went before the lone row"
    );
}

/// The quiet rows running, read under the lock.
fn quiet_rows() -> usize {
    ROWS.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .quiet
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
    let _one = one_turn_test();
    // A lone row that kept its row's turn would wait for itself until the
    // limit.
    let (began, ended, quiet, held) = within_limit(|| {
        let (has_turn, other_has_turn) = std::sync::mpsc::channel();
        let other = std::thread::spawn(move || {
            on_a_quiet_machine(|| {
                has_turn.send(()).expect("the test waits");
                std::thread::sleep(HOLD);
                std::time::Instant::now()
            })
        });
        other_has_turn.recv().expect("the other row takes its turn");
        let (began, quiet, held) = on_a_quiet_machine(|| {
            let began = with_no_other_row_running(std::time::Instant::now);
            (began, quiet_rows(), HELD.with(std::cell::Cell::get))
        });
        let ended = other.join().expect("the other row ends");
        (began, ended, quiet, held)
    });
    assert!(began >= ended, "the lone row began beside the other row");
    assert_eq!(quiet, 1, "the row did not take its turn again");
    assert_eq!(held, Some(Kind::Quiet));
}

/// A lone row inside a row that unwinds still leaves the row holding its
/// turn, which the row then gives back once.
#[test]
fn a_lone_row_that_unwinds_inside_a_row_gives_the_turn_back_to_it() {
    let _one = one_turn_test();
    let (quiet, held) = within_limit(|| {
        on_a_quiet_machine(|| {
            let unwound =
                std::panic::catch_unwind(|| with_no_other_row_running(|| panic!("unwinds")));
            assert!(unwound.is_err());
            (quiet_rows(), HELD.with(std::cell::Cell::get))
        })
    });
    assert_eq!(quiet, 1, "the row did not take its turn again");
    assert_eq!(held, Some(Kind::Quiet));
    assert_eq!(quiet_rows(), 0, "the row's turn was not given back once");
}

/// A thread whose row has ended holds no turn, so a lone row it asks for
/// later gives nothing back.
#[test]
fn a_row_that_ends_leaves_its_thread_holding_no_turn() {
    let _one = one_turn_test();
    let held = within_limit(|| {
        on_a_quiet_machine(|| ());
        HELD.with(std::cell::Cell::get)
    });
    assert_eq!(held, None);
}

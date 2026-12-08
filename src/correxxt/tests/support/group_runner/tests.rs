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
const HELD: std::time::Duration = std::time::Duration::from_millis(300);

/// The turn tests share the process's [`ROWS`], so they run one at a time:
/// a lone row one test asks for would otherwise wait on another test's rows.
static TURN_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Holds [`TURN_TESTS`] for one turn test.
fn one_turn_test() -> std::sync::MutexGuard<'static, ()> {
    TURN_TESTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs `body` with the turn of a row of [`rows_in_parallel`]'s pool.
fn pooled<T>(body: impl FnOnce() -> T) -> T {
    let _turn = RowTurn::take(Kind::Pooled);
    body()
}

/// A row that takes its turn with `take` and answers when its body began.
type Row = fn(Box<dyn FnOnce() -> std::time::Instant>) -> std::time::Instant;

/// Runs `first` on another thread with a body that holds its turn for
/// [`HELD`], then `second` once `first` has its turn, and answers when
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
            std::thread::sleep(HELD);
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
    let (ended, began) = turn_order(on_a_quiet_machine, with_no_other_row_running);
    assert!(
        began >= ended,
        "the lone row began before the quiet row ended"
    );
}

/// A quiet row does not start beside a lone row that is running.
#[test]
fn a_quiet_row_waits_for_a_running_lone_row() {
    let _one = one_turn_test();
    let (ended, began) = turn_order(with_no_other_row_running, on_a_quiet_machine);
    assert!(
        began >= ended,
        "the quiet row began before the lone row ended"
    );
}

/// A pooled row does not start beside a lone row that is running.
#[test]
fn a_pooled_row_waits_for_a_running_lone_row() {
    let _one = one_turn_test();
    let (ended, began) = turn_order(with_no_other_row_running, pooled);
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
            std::thread::sleep(HELD);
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
    std::thread::sleep(HELD);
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
    let (ended, began) = after_a_waiting_lone_row(on_a_quiet_machine);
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
    let (ended, began) = after_a_waiting_lone_row(pooled);
    assert!(
        began >= ended,
        "the later pooled row went before the lone row"
    );
}

/// A row's turn marks its thread as inside a row, and a lone row asked for
/// on a thread so marked is refused. The mark is set here by hand, with no
/// turn held, so that a lone row that is not refused starts at once rather
/// than waiting for a row that never ends.
#[test]
fn a_lone_row_inside_a_row_is_refused() {
    let _one = one_turn_test();
    let marked = on_a_quiet_machine(|| IN_A_ROW.with(std::cell::Cell::get));
    assert!(marked, "a quiet row's turn did not mark its thread");
    let refused = std::thread::spawn(|| {
        IN_A_ROW.with(|held| held.set(true));
        std::panic::catch_unwind(|| with_no_other_row_running(|| ())).is_err()
    })
    .join()
    .expect("the thread ends");
    assert!(refused, "a lone row inside a row was not refused");
}

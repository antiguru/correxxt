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

/// Runs `first` on another thread with `body` inside it, and `second` once
/// `first` has its turn, and answers when `first`'s body ended and when
/// `second`'s began.
#[expect(
    clippy::disallowed_methods,
    reason = "the turns order real threads, so they are timed by the real clock"
)]
fn turn_order(
    first: fn(Box<dyn FnOnce() -> std::time::Instant>) -> std::time::Instant,
    second: fn(Box<dyn FnOnce() -> std::time::Instant>) -> std::time::Instant,
) -> (std::time::Instant, std::time::Instant) {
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
    let (ended, began) = turn_order(on_a_quiet_machine, alone_on_the_machine);
    assert!(
        began >= ended,
        "the lone row began before the quiet row ended"
    );
}

/// A quiet row does not start beside a lone row that is running.
#[test]
fn a_quiet_row_waits_for_a_running_lone_row() {
    let (ended, began) = turn_order(alone_on_the_machine, on_a_quiet_machine);
    assert!(
        began >= ended,
        "the quiet row began before the lone row ended"
    );
}

/// A lone row asked for inside a row would wait for that row to end, so it
/// is refused there.
#[test]
fn a_lone_row_inside_a_row_is_refused() {
    let inside =
        on_a_quiet_machine(|| std::panic::catch_unwind(|| alone_on_the_machine(|| ())).is_err());
    assert!(inside, "a lone row inside a quiet row was not refused");
}

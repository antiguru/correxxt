use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::{Answer, Begun, LIMIT, Outcome, Question, Ticket, begin, table};
use crate::builtin::oosockets::wait::EndMark;

/// A name whose lookup blocks in the resolver until [`open_the_gate`].
const BLOCKED: &str = "oosockets-test-blocked";

/// A name whose lookup panics in the resolver.
const PANICKING: &str = "oosockets-test-panic";

/// Whether a blocked lookup may go on, and how many have entered the
/// resolver.
#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static GATE: Mutex<(bool, usize)> = Mutex::new((true, 0));
static GATE_MOVED: Condvar = Condvar::new();

fn gate() -> std::sync::MutexGuard<'static, (bool, usize)> {
    GATE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What the resolver answers for the names only tests ask: [`BLOCKED`] waits
/// for the gate, [`PANICKING`] panics; `None` for every other question.
pub(super) fn hook(question: &Question) -> Option<Outcome> {
    let Question::Addresses(name) = question else {
        return None;
    };
    if name.as_slice() == PANICKING.as_bytes() {
        panic!("a resolver call panicked, as this test asks");
    }
    if name.as_slice() != BLOCKED.as_bytes() {
        return None;
    }
    let mut state = gate();
    state.1 += 1;
    GATE_MOVED.notify_all();
    while !state.0 {
        state = GATE_MOVED
            .wait(state)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    Some(Ok(Answer::Addresses(Vec::new())))
}

/// Opens the gate when dropped, so a failing test leaves no lookup blocked.
struct Gate;

impl Gate {
    fn closed() -> Gate {
        *gate() = (false, 0);
        Gate
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        gate().0 = true;
        GATE_MOVED.notify_all();
    }
}

/// The lookups are the process's: the tests that look up take turns, so
/// that one's lookups under way do not count against another's limit. Each
/// waits for every lookup it began before its turn ends.
#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static TURN: Mutex<()> = Mutex::new(());

pub(crate) fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The outcome `ticket`'s lookup comes to, waited for through a mark as a
/// caller waits.
fn awaited(ticket: &Ticket) -> Outcome {
    awaited_within(ticket, 1000)
        .unwrap_or_else(|| panic!("the lookup was not answered within ten seconds"))
}

/// [`awaited`] for at most `ticks` hundredths of a second.
fn awaited_within(ticket: &Ticket, ticks: u32) -> Option<Outcome> {
    let mark = EndMark::unregistered();
    ticket.watch(&mark);
    for _ in 0..ticks {
        if mark.ended() {
            return Some(
                ticket
                    .outcome()
                    .expect("an ended mark's lookup is answered"),
            );
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a test waits in real time for a lookup thread"
        )]
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn under_way(begun: Begun) -> Ticket {
    match begun {
        Begun::UnderWay(ticket) => ticket,
        Begun::Answered(outcome) => panic!("answered at once: {outcome:?}"),
    }
}

fn addresses_of(name: &str) -> Question {
    Question::Addresses(name.as_bytes().to_vec())
}

/// **The same question asked while its lookup is under way joins that
/// lookup, and is answered again from it for a while after**
/// (spec: oosockets.index.lookups.join).
#[test]
fn the_same_question_joins_the_lookup() {
    let _turn = turn();
    let delay = Duration::from_millis(200);
    let first = under_way(begin(addresses_of("localhost"), delay));
    let second = under_way(begin(addresses_of("localhost"), delay));
    assert!(
        Arc::ptr_eq(&first.entry, &second.entry),
        "a second lookup began"
    );
    let Ok(Answer::Addresses(found)) = awaited(&first) else {
        panic!("localhost has addresses");
    };
    assert!(!found.is_empty());
    match begin(addresses_of("localhost"), delay) {
        Begun::Answered(again) => assert_eq!(again, Ok(Answer::Addresses(found))),
        Begun::UnderWay(_) => panic!("an answer just given was looked up again"),
    }
}

/// **A question asked under another delay is another question**, and so is
/// another kind of question about the same name.
#[test]
fn the_delay_and_the_kind_are_part_of_the_question() {
    let _turn = turn();
    let first = under_way(begin(addresses_of("localhost"), Duration::from_millis(301)));
    let other_delay = under_way(begin(addresses_of("localhost"), Duration::from_millis(302)));
    let other_kind = under_way(begin(
        Question::Canonical(b"localhost".to_vec()),
        Duration::from_millis(301),
    ));
    assert!(!Arc::ptr_eq(&first.entry, &other_delay.entry));
    assert!(!Arc::ptr_eq(&first.entry, &other_kind.entry));
    for ticket in [first, other_delay, other_kind] {
        awaited(&ticket).expect("localhost is known");
    }
}

/// **A failure is an answer too**, given again to the same question.
#[test]
fn a_failure_is_given_again() {
    let _turn = turn();
    let question = addresses_of("oosockets-unit-test.invalid");
    let first = under_way(begin(question.clone(), Duration::from_millis(1)));
    let failure = awaited(&first).expect_err("an .invalid name has no addresses");
    match begin(question, Duration::from_millis(1)) {
        Begun::Answered(again) => assert_eq!(again, Err(failure)),
        Begun::UnderWay(_) => panic!("a failure just given was looked up again"),
    }
}

/// **Beyond [`LIMIT`] lookups under way, a new one is refused at once**, and
/// once they are answered lookups begin again
/// (spec: oosockets.index.lookups.limit).
#[test]
fn lookups_beyond_the_limit_are_refused() {
    let _turn = turn();
    let delay = Duration::from_millis(700);
    let mut tickets = Vec::new();
    let mut refused = None;
    for i in 0..=LIMIT {
        match begin(addresses_of(&format!("limit-{i}.localhost")), delay) {
            Begun::UnderWay(ticket) => tickets.push(ticket),
            Begun::Answered(outcome) => {
                refused = Some((i, outcome));
                break;
            }
        }
    }
    let Some((at, Err(failure))) = refused else {
        panic!("{} lookups were under way at once", LIMIT + 1);
    };
    assert_eq!(at, LIMIT);
    assert_eq!(
        failure.what,
        format!("too many lookups under way ({LIMIT})")
    );
    assert_eq!(failure.name, "EAI_AGAIN");
    for ticket in &tickets {
        let _ = awaited(ticket);
    }
    let again = under_way(begin(addresses_of("after-the-limit.localhost"), delay));
    let _ = awaited(&again);
}

/// **A lookup does not wait behind another one's resolver call**: while one
/// lookup is blocked in the resolver, another question is answered
/// (spec: oosockets.index.lookups).
#[test]
fn a_blocked_lookup_holds_up_no_other() {
    let _turn = turn();
    let gate_closed = Gate::closed();
    let blocked = under_way(begin(addresses_of(BLOCKED), Duration::ZERO));
    let mut entered = gate();
    while entered.1 == 0 {
        entered = GATE_MOVED
            .wait_timeout(entered, Duration::from_secs(10))
            .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
    }
    drop(entered);
    let other = under_way(begin(
        Question::Name(
            "127.0.0.1"
                .parse::<std::net::IpAddr>()
                .expect("an address")
                .into(),
        ),
        Duration::from_millis(2),
    ));
    let answered = awaited_within(&other, 300);
    assert!(
        blocked.outcome().is_none(),
        "the blocked lookup was answered"
    );
    drop(gate_closed);
    awaited(&blocked).expect("the blocked lookup answers once the gate opens");
    answered
        .expect("a lookup waited behind a blocked one")
        .expect("127.0.0.1 has a name or is its own");
}

/// **A resolver call that panics answers its lookup with a failure**, and
/// the lookup and its thread no longer count.
#[test]
fn a_panicking_resolver_answers_with_a_failure() {
    let _turn = turn();
    let ticket = under_way(begin(addresses_of(PANICKING), Duration::ZERO));
    let failure = awaited(&ticket).expect_err("a panic is no answer");
    assert_eq!(failure.name, "EAI_FAIL");
    for _ in 0..1000 {
        let counts = table()
            .as_ref()
            .map(|table| (table.under_way, table.workers, table.busy));
        if counts == Some((0, 0, 0)) {
            return;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a test waits in real time for a lookup thread to end"
        )]
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!(
        "the panicked lookup still counts: {:?}",
        table().as_ref().map(|t| (t.under_way, t.workers, t.busy))
    );
}

/// **A failure with no words of its own has fixed words, the system's
/// reason after a colon** (spec: oosockets.index.errors.what).
#[cfg(target_os = "linux")]
#[test]
fn a_failure_without_words_of_its_own_has_fixed_words() {
    use crate::builtin::oosockets::error::NetError;

    let system = NetError::os(libc::EMFILE);
    assert_eq!(system.what, "system failure: Too many open files");
    assert_eq!(system.name, "EMFILE");
    let lookup = NetError::lookup(libc::EAI_MEMORY);
    assert_eq!(lookup.what, "name lookup failed: Memory allocation failure");
    assert_eq!(NetError::os(libc::ECONNREFUSED).what, "connection refused");
}

/// **The kind of a failure follows the error, not the system's name for
/// it** (spec: oosockets.index.errors.kind).
#[cfg(target_os = "linux")]
#[test]
fn the_kind_of_a_failure_follows_the_error() {
    use crate::builtin::oosockets::error::{Kind, NetError};

    assert_eq!(NetError::timed_out().kind, Kind::Timeout);
    assert_eq!(NetError::os(libc::ETIMEDOUT).kind, Kind::Timeout);
    assert_eq!(NetError::os(libc::ECONNREFUSED).kind, Kind::Refused);
    for errno in [
        libc::ENETUNREACH,
        libc::EHOSTUNREACH,
        libc::ENETDOWN,
        libc::EHOSTDOWN,
    ] {
        assert_eq!(NetError::os(errno).kind, Kind::Unreachable, "errno {errno}");
    }
    for errno in [libc::EACCES, libc::EPERM] {
        assert_eq!(NetError::os(errno).kind, Kind::Permission, "errno {errno}");
    }
    assert_eq!(NetError::os(libc::EADDRINUSE).kind, Kind::Other);
    assert_eq!(NetError::lookup(libc::EAI_NONAME).kind, Kind::Name);
    assert_eq!(NetError::lookup(libc::EAI_MEMORY).kind, Kind::Name);
    assert_eq!(NetError::too_many_lookups(64).kind, Kind::Name);
    assert_eq!(NetError::os(libc::ENETUNREACH).what, "network unreachable");
}

/// **A failure of the system during a lookup is reported by its errno**, not
/// as an unknown host.
#[cfg(unix)]
#[test]
fn a_system_failure_in_a_lookup_is_reported_by_its_errno() {
    let missing = std::fs::File::open("/nonexistent/oosockets-test");
    assert!(missing.is_err());
    let failure = super::lookup_error(dns_lookup::LookupError::new(libc::EAI_SYSTEM));
    assert_eq!(failure.name, "ENOENT");
    assert_eq!(failure.number, i64::from(libc::ENOENT));
}

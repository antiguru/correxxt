use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Answer, Begun, LIMIT, Outcome, Question, Ticket, begin};
use crate::builtin::oosockets::wait::EndMark;

/// The lookups are the process's: the tests that look up take turns, so
/// that one's lookups under way do not count against another's limit. Each
/// waits for every lookup it began before its turn ends.
static TURN: Mutex<()> = Mutex::new(());

pub(crate) fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The outcome `ticket`'s lookup comes to, waited for through a mark as a
/// caller waits.
fn awaited(ticket: &Ticket) -> Outcome {
    let mark = EndMark::unregistered();
    ticket.watch(&mark);
    for _ in 0..1000 {
        if mark.ended() {
            return ticket
                .outcome()
                .expect("an ended mark's lookup is answered");
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a test waits in real time for a lookup thread"
        )]
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the lookup was not answered within ten seconds");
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

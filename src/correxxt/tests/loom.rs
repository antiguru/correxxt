//! `loom` models of the baton, the inbox and the timer,
//! compiled from the interpreter's own sources against `loom`'s primitives;
//! the timer's wake source is `sync.rs`'s model of the self-pipe.
//! Empty unless built with `RUSTFLAGS="--cfg loom"`.

#![cfg(loom)]
// The sources hold more than the models drive.
#![allow(dead_code)]

#[path = "../src/baton.rs"]
mod baton;
#[path = "../src/sync.rs"]
mod sync;
#[path = "../src/timer.rs"]
mod timer;

/// What the timer's watches name of `island.rs`, which needs the whole
/// interpreter to build. No model has the timer serve a vacancy late
/// ([`timer::TimerHandle::watch`]); the models below claim one late through
/// the baton itself, as `island::serve_late` does.
mod island {
    pub(crate) type InterpBaton = crate::baton::Baton<u32>;

    pub(crate) fn serve_late(
        _baton: &InterpBaton,
        _number: u64,
        _rewatch: impl FnOnce() + Send + 'static,
    ) -> bool {
        unreachable!("no loom model has the timer serve a vacancy late")
    }
}

use std::time::Duration;

use loom::sync::Arc;
use loom::sync::atomic::{AtomicUsize, Ordering};
use loom::thread;

use baton::Baton;
use timer::{HALT_POSTED, INBOX, Inbox, Registration, SLICE};

/// Runs `body` as the baton's holder, failing if another thread is inside.
fn hold(baton: &Baton<u32>, inside: &AtomicUsize) {
    assert!(baton.held_here());
    assert_eq!(
        inside.fetch_add(1, Ordering::SeqCst),
        0,
        "two threads hold the baton"
    );
    inside.fetch_sub(1, Ordering::SeqCst);
}

/// The holder releases while a pool thread waits in `acquire`: the pool
/// thread takes the baton, never while the holder still has it.
#[test]
fn the_baton_passes_to_a_waiting_thread() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let pool = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                baton.acquire();
                hold(&baton, &inside);
                baton.release();
            })
        };
        hold(&baton, &inside);
        baton.release();
        assert!(!baton.held_here());
        pool.join().expect("the pool thread");
    });
}

/// Two pool threads wait: each release passes the baton to one of them.
#[test]
fn the_baton_passes_to_one_waiting_thread_at_a_time() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let pool: Vec<_> = (0..2)
            .map(|_| {
                let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
                thread::spawn(move || {
                    baton.acquire();
                    hold(&baton, &inside);
                    baton.release();
                })
            })
            .collect();
        baton.release();
        for thread in pool {
            thread.join().expect("a pool thread");
        }
    });
}

/// Completions posted while the holder drains and idles reach it once
/// each, in order, and leave `INBOX` clear once all are taken.
#[test]
fn completions_posted_while_the_holder_drains_arrive_once_in_order() {
    loom::model(|| {
        let inbox = Arc::new(Inbox::<u32>::new());
        let poster = {
            let inbox = Arc::clone(&inbox);
            thread::spawn(move || {
                inbox.post(1);
                inbox.post(2);
            })
        };
        let mut taken = Vec::new();
        while taken.len() < 2 {
            taken.extend(inbox.drain());
            if taken.len() < 2 {
                taken.extend(inbox.idle());
            }
        }
        poster.join().expect("the poster");
        assert_eq!(taken, [1, 2]);
        assert!(!inbox.requests().pending(INBOX));
    });
}

/// The timer's `SLICE` for an armed interpreter whose holder idles on a
/// deadline is pending when the holder wakes.
#[test]
fn the_timer_sets_slice_while_the_holder_idles() {
    loom::model(|| {
        let mut registration = Registration::new();
        registration.arm();
        assert!(registration.armed_in_registry());
        sync::advance(Duration::from_millis(25));
        let posted = registration.idle_until(sync::now());
        assert!(posted.is_empty());
        assert!(registration.requests().pending(SLICE));
        registration.disarm();
        assert!(!registration.armed_in_registry());
        drop(registration);
        timer::join_timer();
    });
}

/// A model with more than one registration, explored with at most five
/// preemptions: unbounded, each also explores the timer thread
/// its first registration starts, and does not finish in a gate's time.
fn registration_model(body: impl Fn() + Sync + Send + 'static) {
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(5);
    builder.check(body);
}

/// An idle whose deadline the timer finds due ends, whether the timer's
/// wake lands before or after the holder blocks; twice in a row, and with
/// the timer started anew after the registry emptied.
#[test]
fn an_idle_deadline_is_never_lost() {
    registration_model(|| {
        let registration = Registration::new();
        let posted = registration.idle_until(sync::now());
        assert!(posted.is_empty());
        let posted = registration.idle_until(sync::now());
        assert!(posted.is_empty());
        drop(registration);
        timer::join_timer();
        let registration = Registration::new();
        let posted = registration.idle_until(sync::now());
        assert!(posted.is_empty());
        drop(registration);
        timer::join_timer();
    });
}

/// One interpreter's registration leaves, so the timer thread may decide to
/// end, while another registers and idles: the idle still ends.
#[test]
fn a_sleeper_registers_as_the_timer_exits() {
    registration_model(|| {
        let first = Registration::new();
        assert!(first.idle_until(sync::now()).is_empty());
        let other = thread::spawn(|| {
            let second = Registration::new();
            assert!(second.idle_until(sync::now()).is_empty());
        });
        drop(first);
        other.join().expect("the other interpreter");
        timer::join_timer();
    });
}

/// A signal landing while the holder idles with no deadline, before or
/// after it blocks, posts one halt that ends the idle.
#[test]
fn a_signal_halts_an_idle_holder() {
    loom::model(|| {
        let registration = Registration::new();
        let handler = thread::spawn(timer::signal);
        let mut posted = Vec::new();
        while posted.is_empty() {
            posted.extend(registration.idle());
        }
        handler.join().expect("the handler");
        assert_eq!(posted, [HALT_POSTED]);
        drop(registration);
        timer::join_timer();
    });
}

/// One signal posts one halt to each live interpreter.
#[test]
fn a_signal_halts_every_live_interpreter() {
    registration_model(|| {
        let first = Registration::new();
        let second = Registration::new();
        let handler = thread::spawn(timer::signal);
        for registration in [&first, &second] {
            let mut posted = Vec::new();
            while posted.is_empty() {
                posted.extend(registration.idle());
            }
            assert_eq!(posted, [HALT_POSTED]);
        }
        handler.join().expect("the handler");
        drop(first);
        drop(second);
        timer::join_timer();
    });
}

/// A signal that arrives while no interpreter is registered halts none
/// registered after it.
#[test]
fn a_signal_between_interpreters_halts_nothing() {
    loom::model(|| {
        timer::signal();
        let registration = Registration::new();
        let inbox = registration.inbox();
        drop(registration);
        timer::join_timer();
        assert!(inbox.drain().is_empty());
    });
}

/// Touches interpreter state, failing if another thread is touching it.
fn touch(inside: &AtomicUsize) {
    assert_eq!(
        inside.fetch_add(1, Ordering::SeqCst),
        0,
        "two threads touch interpreter state"
    );
    inside.fetch_sub(1, Ordering::SeqCst);
}

/// A native call runs with the baton released while another thread takes
/// it; a callback the call makes takes the baton before touching
/// interpreter state and gives it back, and the call's thread posts its
/// completion and takes the baton back. No two threads touch that state at
/// once.
#[test]
fn a_callback_during_an_off_baton_call_takes_the_baton_first() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let registration = Registration::new();
        let inbox = registration.inbox();
        baton.acquire();
        let other = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                baton.acquire();
                touch(&inside);
                baton.release();
            })
        };
        baton.release();
        let took = baton.take_unless_held();
        touch(&inside);
        if took {
            baton.release();
        }
        inbox.post(1);
        baton.acquire();
        touch(&inside);
        baton.release();
        other.join().expect("the other thread");
        assert_eq!(Vec::from(registration.drain()), [1]);
        drop(registration);
        timer::join_timer();
    });
}

/// A loop with a native call in flight and nothing ready blocks on the
/// inbox with no deadline, and the completion the call's thread posts,
/// before or after the loop blocks, ends the wait.
#[test]
fn a_loop_with_a_call_in_flight_waits_for_its_completion() {
    loom::model(|| {
        let registration = Registration::new();
        let caller = {
            let inbox = registration.inbox();
            thread::spawn(move || inbox.post(7))
        };
        let in_flight = 1;
        let mut taken = Vec::from(registration.drain());
        while taken.len() < in_flight {
            taken.extend(registration.idle());
        }
        caller.join().expect("the call's thread");
        assert_eq!(taken, [7]);
        assert!(!registration.requests().pending(INBOX));
        drop(registration);
        timer::join_timer();
    });
}

/// The holder lends the baton to a pool thread and waits; the pool thread
/// touches interpreter state with what was lent and gives it back, and a
/// third thread taking the baton gets it only once the holder releases it.
/// No two threads touch that state at once.
#[test]
fn a_lent_baton_comes_back_before_its_lender_runs() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let pool = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                assert_eq!(baton.await_lend(), 5);
                assert!(baton.held_here());
                assert_eq!(baton.lent(), Some(5));
                touch(&inside);
                baton.give_back();
                assert!(!baton.held_here());
            })
        };
        let other = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                assert!(baton.take_unless_held());
                touch(&inside);
                baton.release();
            })
        };
        baton.lend(pool.thread().id(), 5);
        assert!(baton.held_here());
        assert_eq!(baton.lent(), None);
        touch(&inside);
        baton.release();
        pool.join().expect("the pool thread");
        other.join().expect("the other thread");
    });
}

/// The holder vacates the baton while a pool thread may already wait to
/// claim a vacancy; the pool thread claims it, touches interpreter state and
/// frees it, and the holder takes it back once it is free. The holder holds
/// nothing while it is vacated, and no two threads touch that state at once.
#[test]
fn a_waiting_thread_claims_a_vacancy_and_frees_it() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let (claimed, seen) = loom::sync::mpsc::channel();
        baton.acquire();
        let pool = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    baton::Awaited::Vacancy(3)
                ));
                assert!(baton.held_here());
                touch(&inside);
                claimed.send(()).expect("the holder waits for the claim");
                baton.free_vacancy();
                assert!(!baton.held_here());
            })
        };
        let depth = baton.vacate(3);
        assert!(!baton.held_here());
        seen.recv().expect("the pool thread claims");
        assert_eq!(baton.await_return(depth), baton::Returned::Back);
        assert!(baton.held_here());
        touch(&inside);
        baton.release();
        pool.join().expect("the pool thread");
    });
}

/// How the vacating thread comes back in [`vacancy_race`].
#[derive(Clone, Copy)]
enum Back {
    /// As a callback does: `take_vacancy`, which waits on a claimer.
    Callback,
    /// `reclaim_free`, which does not wait.
    Reclaim,
}

/// The holder vacates the baton and comes back by `back` while a pool thread
/// may claim the vacancy, touch interpreter state and then hand it to a
/// third thread (`hand`) or free it. Nothing orders the claim against the
/// holder's return. In every interleaving with at most three preemptions, no
/// two threads touch that state at once, the holder holds the baton again
/// once it has waited the vacancy out, and no thread is left waiting. The
/// bound is there because unbounded, four threads do not finish in a gate's
/// time.
fn vacancy_race(back: Back, hand: bool) {
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let server = hand.then(|| {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                if let baton::Awaited::Lent(lent) = baton.await_lend_or_vacancy(false, true) {
                    assert_eq!(lent, 3);
                    assert!(baton.held_here());
                    touch(&inside);
                    baton.give_back();
                }
            })
        });
        let to = server.as_ref().map(|server| server.thread().id());
        let claimer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 3);
                    assert!(baton.held_here());
                    touch(&inside);
                    match to {
                        Some(to) => baton.hand_vacancy(to),
                        None => baton.free_vacancy(),
                    }
                    assert!(!baton.held_here());
                }
                baton::Awaited::Closed => {}
                baton::Awaited::Lent(_) => panic!("nothing lent the baton"),
            })
        };
        let depth = baton.vacate(3);
        let held = match back {
            Back::Callback => {
                let took = baton.take_vacancy(depth);
                if took == baton::Took::Back {
                    assert!(baton.held_here());
                    touch(&inside);
                    baton.give_back_or_free();
                }
                false
            }
            Back::Reclaim => baton.reclaim_free(depth),
        };
        if !held {
            assert_eq!(baton.await_return(depth), baton::Returned::Back);
        }
        assert!(baton.held_here());
        touch(&inside);
        baton.close();
        baton.release();
        claimer.join().expect("the claiming thread");
        if let Some(server) = server {
            server.join().expect("the served thread");
        }
    });
}

/// The holder's callback takes the vacancy back, waiting out a claim, while a
/// pool thread claims it and frees it.
#[test]
fn a_callback_taking_a_vacancy_races_a_claim_that_frees_it() {
    vacancy_race(Back::Callback, false);
}

/// The holder's callback takes the vacancy back, waiting out a claim, while a
/// pool thread claims it and hands it to a third thread.
#[test]
fn a_callback_taking_a_vacancy_races_a_claim_that_hands_it_on() {
    vacancy_race(Back::Callback, true);
}

/// The holder reclaims the free vacancy while a pool thread claims it and
/// frees it.
#[test]
fn a_reclaim_of_a_free_vacancy_races_a_claim_that_frees_it() {
    vacancy_race(Back::Reclaim, false);
}

/// The holder reclaims the free vacancy while a pool thread claims it and
/// hands it to a third thread.
#[test]
fn a_reclaim_of_a_free_vacancy_races_a_claim_that_hands_it_on() {
    vacancy_race(Back::Reclaim, true);
}

/// A pool thread recalls the baton through the inbox while the holder idles
/// there; the holder lends it, and the pool thread's lend ends before the
/// holder touches interpreter state again.
#[test]
fn a_recall_posted_to_an_idle_holder_is_lent_the_baton() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let registration = Registration::new();
        baton.acquire();
        let pool = {
            let (baton, inside, inbox) = (
                Arc::clone(&baton),
                Arc::clone(&inside),
                registration.inbox(),
            );
            thread::spawn(move || {
                inbox.post(1);
                baton.await_lend();
                touch(&inside);
                baton.give_back();
            })
        };
        let mut posted = Vec::from(registration.drain());
        while posted.is_empty() {
            posted.extend(registration.idle());
        }
        assert_eq!(posted, [1]);
        baton.lend(pool.thread().id(), 0);
        touch(&inside);
        baton.release();
        pool.join().expect("the pool thread");
        drop(registration);
        timer::join_timer();
    });
}

/// The holder requeues what follows a recall before it lends the baton,
/// while another thread posts: what it requeued is drained again, ahead of
/// the later post.
#[test]
fn a_requeued_post_is_drained_again_ahead_of_later_posts() {
    loom::model(|| {
        let registration = Registration::new();
        registration.inbox().post(1);
        registration.inbox().post(2);
        let mut taken = registration.drain();
        assert_eq!(taken.pop_front(), Some(1));
        let poster = {
            let inbox = registration.inbox();
            thread::spawn(move || inbox.post(3))
        };
        registration.requeue(taken);
        poster.join().expect("the poster");
        assert!(registration.requests().pending(INBOX));
        assert_eq!(Vec::from(registration.drain()), [2, 3]);
        drop(registration);
        timer::join_timer();
    });
}

/// A pool thread that panics under a lend posts the panic before it gives
/// the baton back, so the lender's first drain after the lend finds it.
#[test]
fn a_panic_posted_under_a_lend_is_drained_when_the_lend_returns() {
    loom::model(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inbox = Arc::new(Inbox::<u32>::new());
        baton.acquire();
        let pool = {
            let (baton, inbox) = (Arc::clone(&baton), Arc::clone(&inbox));
            thread::spawn(move || {
                baton.await_lend();
                inbox.post(9);
                baton.give_back();
            })
        };
        baton.lend(pool.thread().id(), 0);
        assert!(inbox.requests().pending(INBOX));
        assert_eq!(Vec::from(inbox.drain()), [9]);
        baton.release();
        pool.join().expect("the pool thread");
    });
}

/// What became of the `on_free` a late claim left with a busy vacancy:
/// [`PENDING`] until the thread that frees the vacancy runs it ([`RAN`]) or
/// the vacancy drops it ([`DROPPED`]).
const PENDING: usize = 0;
const RAN: usize = 1;
const DROPPED: usize = 2;

/// The `on_free` of [`late_claim_race`]'s late claim, which records what
/// became of it.
struct Rewatch {
    fate: Arc<AtomicUsize>,
    ran: bool,
}

impl Rewatch {
    fn run(mut self) {
        self.fate.store(RAN, Ordering::SeqCst);
        self.ran = true;
    }
}

impl Drop for Rewatch {
    fn drop(&mut self) {
        if !self.ran {
            self.fate.store(DROPPED, Ordering::SeqCst);
        }
    }
}

/// Which outcomes of a late claim, claimed, busy and gone, some
/// interleaving of [`late_claim_race`] reached, so that a model that reaches
/// none of one fails rather than passing for want of it. Outside `loom`'s
/// view: it spans the interleavings.
type Seen = std::sync::Arc<[std::sync::atomic::AtomicBool; 3]>;

fn see(seen: &Seen, outcome: usize) {
    seen[outcome].store(true, std::sync::atomic::Ordering::Relaxed);
}

/// How a pool thread recalls the baton in [`late_claim_race`].
#[derive(Clone, Copy)]
enum Recall {
    /// No pool thread recalls it.
    None,
    /// A pool thread claims the vacancy and frees it.
    Frees,
    /// A pool thread claims the vacancy and hands it to a third thread.
    HandsOn,
}

/// A native call's thread vacates the baton and comes back by `back`, while
/// the timer thread claims the vacancy late, as `island::serve_late` does,
/// and `recall` may claim it first. Where the late claim finds the vacancy
/// busy, it waits for the vacancy's `on_free` to run or be dropped and
/// claims again, as the timer does once the rewatch it left runs. In every
/// interleaving with at most three preemptions, no two threads touch
/// interpreter state at once, no thread is left waiting, an `on_free` is
/// dropped only with a vacancy that is gone, and the native call's thread
/// holds the baton again once it has waited the vacancy out. Across the
/// interleavings, the late claim claims the vacancy, finds it busy and finds
/// it gone. The bound is as in [`vacancy_race`].
fn late_claim_race(back: Back, recall: Recall) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let server = matches!(recall, Recall::HandsOn).then(|| {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                if let baton::Awaited::Lent(lent) = baton.await_lend_or_vacancy(false, true) {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    baton.give_back();
                }
            })
        });
        let to = server.as_ref().map(|server| server.thread().id());
        let claimer = (!matches!(recall, Recall::None)).then(|| {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                if let baton::Awaited::Vacancy(lent) = baton.await_lend_or_vacancy(true, true) {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    match to {
                        Some(to) => baton.hand_vacancy(to),
                        None => baton.free_vacancy(),
                    }
                }
            })
        });
        let depth = baton.vacate(3);
        let number = depth;
        let timer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                loop {
                    let rewatch = Arc::new(AtomicUsize::new(PENDING));
                    let on_free = Rewatch {
                        fate: Arc::clone(&rewatch),
                        ran: false,
                    };
                    match baton.try_claim_vacancy(number, move || on_free.run()) {
                        baton::LateClaim::Claimed(lent) => {
                            see(&seen, 0);
                            assert_eq!(lent, 3);
                            assert!(baton.held_here());
                            touch(&inside);
                            // No pool thread could be started for it.
                            baton.free_vacancy();
                            return;
                        }
                        baton::LateClaim::Gone => {
                            see(&seen, 2);
                            return;
                        }
                        baton::LateClaim::Busy => {
                            see(&seen, 1);
                            while rewatch.load(Ordering::SeqCst) == PENDING {
                                thread::yield_now();
                            }
                            if rewatch.load(Ordering::SeqCst) == DROPPED {
                                assert!(matches!(
                                    baton.try_claim_vacancy(number, || ()),
                                    baton::LateClaim::Gone
                                ));
                                return;
                            }
                        }
                    }
                }
            })
        };
        let held = match back {
            Back::Callback => {
                if baton.take_vacancy(depth) == baton::Took::Back {
                    assert!(baton.held_here());
                    touch(&inside);
                    baton.give_back_or_free();
                }
                false
            }
            Back::Reclaim => baton.reclaim_free(depth),
        };
        if !held {
            assert_eq!(baton.await_return(depth), baton::Returned::Back);
        }
        assert!(baton.held_here());
        touch(&inside);
        baton.close();
        baton.release();
        timer.join().expect("the timer thread");
        if let Some(claimer) = claimer {
            claimer.join().expect("the claiming thread");
        }
        if let Some(server) = server {
            server.join().expect("the served thread");
        }
    });
    for (outcome, name) in ["claimed", "busy", "gone"].into_iter().enumerate() {
        assert!(
            seen[outcome].load(std::sync::atomic::Ordering::Relaxed),
            "no interleaving found the vacancy {name}"
        );
    }
}

/// The timer claims a vacancy late while its native call's callback takes
/// it back: the late claim finds it busy while the callback holds it, and
/// claims it again once the callback frees it.
#[test]
fn a_late_claim_races_a_callback_taking_the_vacancy() {
    late_claim_race(Back::Callback, Recall::None);
}

/// The timer claims a vacancy late while a recall claims it and frees it,
/// and the native call reclaims it once free.
#[test]
fn a_late_claim_races_a_recall_that_frees_the_vacancy() {
    late_claim_race(Back::Reclaim, Recall::Frees);
}

/// The timer claims a vacancy late while a recall claims it and hands it to
/// a third thread: the `on_free` the late claim left is dropped with the
/// vacancy once that thread gives it back.
#[test]
fn a_late_claim_races_a_recall_that_hands_the_vacancy_on() {
    late_claim_race(Back::Reclaim, Recall::HandsOn);
}

/// A thread lends the baton for a callback, by `lend_serving` where
/// `serving` or by `lend`, and the callback's thread vacates it for a native
/// call and comes back by `back`, while a pool thread may claim the vacancy
/// first. The claim asks for a lender serving below
/// (`Baton::lender_serving_below`): the lender where it lent by
/// `lend_serving`, which the claim hands the vacancy to and which serves it
/// in its wait and gives it back to the callback's thread; nobody where it
/// lent by `lend`, so the claim frees the vacancy. In every interleaving with
/// at most three preemptions, no two threads touch interpreter state at once,
/// no thread is left waiting, and the lender holds the baton again once the
/// callback has given it back. Across the interleavings where `serving`, the
/// lender serves the vacancy in some and not in others. The bound is as in
/// [`vacancy_race`].
fn lender_serving_race(back: Back, serving: bool) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let lender = thread::current().id();
        baton.acquire();
        let callback = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                assert_eq!(baton.await_lend(), 5);
                touch(&inside);
                let depth = baton.vacate(6);
                let held = match back {
                    Back::Callback => {
                        if baton.take_vacancy(depth) == baton::Took::Back {
                            assert!(baton.held_here());
                            touch(&inside);
                            baton.give_back_or_free();
                        }
                        false
                    }
                    Back::Reclaim => baton.reclaim_free(depth),
                };
                if !held {
                    assert_eq!(baton.await_return(depth), baton::Returned::Back);
                }
                assert!(baton.held_here());
                assert_eq!(baton.lent(), Some(5));
                touch(&inside);
                baton.give_back();
            })
        };
        let claimer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 6);
                    touch(&inside);
                    let below = baton.lender_serving_below();
                    if serving {
                        assert_eq!(below, Some(lender));
                        baton.hand_vacancy(lender);
                    } else {
                        assert_eq!(below, None);
                        baton.free_vacancy();
                    }
                    assert!(!baton.held_here());
                }
                baton::Awaited::Closed => {}
                baton::Awaited::Lent(_) => panic!("nothing lent the baton to the claimer"),
            })
        };
        let to = callback.thread().id();
        if serving {
            baton.lend_serving(to, 5, |lent| {
                assert_eq!(lent, 6);
                assert!(baton.held_here());
                touch(&inside);
                see(&seen, 0);
                baton.give_back();
            });
        } else {
            baton.lend(to, 5);
        }
        assert!(baton.held_here());
        touch(&inside);
        see(&seen, 1);
        baton.close();
        baton.release();
        callback.join().expect("the callback's thread");
        claimer.join().expect("the claiming thread");
    });
    assert!(
        !serving || seen[0].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the lender serve the vacancy"
    );
}

/// A lender serving below is handed the vacancy its callback's thread made
/// and serves it, while that thread's callback takes the vacancy back.
#[test]
fn a_lender_serving_below_races_a_callback_taking_the_vacancy() {
    lender_serving_race(Back::Callback, true);
}

/// A lender serving below is handed the vacancy its callback's thread made
/// and serves it, while that thread's call reclaims the vacancy.
#[test]
fn a_lender_serving_below_races_a_reclaim_of_the_vacancy() {
    lender_serving_race(Back::Reclaim, true);
}

/// A plain lend's lender is not handed the vacancy its callback's thread
/// made: the claim frees it, and the call reclaims it.
#[test]
fn a_plain_lender_is_not_handed_a_vacancy_made_above_its_lend() {
    lender_serving_race(Back::Reclaim, false);
}

/// A native call's thread vacates the baton and comes back by `back`, while
/// a pool thread may claim the vacancy and, finding no thread to serve it,
/// lend the baton to itself for its own callback (`Baton::lend_to_self`).
/// Giving that lend back runs what the lend left, which frees the vacancy.
/// The callback's take of the vacancy waits out the claimer, its lend to
/// itself included, so it always takes it. In every interleaving with at
/// most three preemptions, no two threads touch interpreter state at once,
/// no thread is left waiting, the give-back runs what the lend left with the
/// vacancy held, and the native call's thread holds the baton again once it
/// has waited the vacancy out. Across the interleavings, the pool thread
/// serves its callback in the vacancy in some. The bound is as in
/// [`vacancy_race`].
fn lend_to_self_race(back: Back) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let claimer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    let ended = Arc::new(AtomicUsize::new(0));
                    let (hook_baton, hook_inside, hook_ended) =
                        (Arc::clone(&baton), Arc::clone(&inside), Arc::clone(&ended));
                    baton.lend_to_self(4, move || {
                        assert!(hook_baton.held_here());
                        assert_eq!(hook_baton.lent(), Some(3));
                        touch(&hook_inside);
                        hook_ended.store(1, Ordering::SeqCst);
                        hook_baton.free_vacancy();
                    });
                    assert!(baton.held_here());
                    assert_eq!(baton.lent(), Some(4));
                    touch(&inside);
                    see(&seen, 0);
                    baton.give_back();
                    assert_eq!(ended.load(Ordering::SeqCst), 1);
                    assert!(!baton.held_here());
                }
                baton::Awaited::Closed => {}
                baton::Awaited::Lent(_) => panic!("nothing lent the baton to the claimer"),
            })
        };
        let depth = baton.vacate(3);
        let held = match back {
            Back::Callback => {
                assert_eq!(
                    baton.take_vacancy(depth),
                    baton::Took::Back,
                    "the callback did not wait out the claimer"
                );
                assert!(baton.held_here());
                touch(&inside);
                baton.give_back_or_free();
                false
            }
            Back::Reclaim => baton.reclaim_free(depth),
        };
        if !held {
            assert_eq!(baton.await_return(depth), baton::Returned::Back);
        }
        assert!(baton.held_here());
        touch(&inside);
        baton.close();
        baton.release();
        claimer.join().expect("the claiming thread");
    });
    assert!(
        seen[0].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the claimer serve itself"
    );
}

/// A claimer serves its own callback in the vacancy while the native call's
/// callback takes the vacancy back, which waits out the claimer's lend to
/// itself.
#[test]
fn a_claimer_serving_itself_races_a_callback_taking_the_vacancy() {
    lend_to_self_race(Back::Callback);
}

/// A claimer serves its own callback in the vacancy while the native call
/// reclaims the vacancy once the give-back has freed it.
#[test]
fn a_claimer_serving_itself_races_a_reclaim_of_the_vacancy() {
    lend_to_self_race(Back::Reclaim);
}

/// A native call's thread vacates the baton, calls back and then comes back
/// by `back`, while a pool thread may claim the vacancy, lend the baton to
/// itself for its own callback (`Baton::lend_to_self`) and vacate it again
/// above that lend, as the callback's own native call does. The native
/// call's callback claims that vacancy above where it finds it free
/// (`Took::Above`), lends the baton to itself there for its callback, and
/// frees it once the callback gives the baton back; otherwise it takes its
/// own vacancy back once the claimer has freed it. The pool thread's call
/// reclaims the vacancy above, waiting while the callback holds it. In every
/// interleaving with at most three preemptions, no two threads touch
/// interpreter state at once, no thread is left waiting, and the native
/// call's thread holds the baton again once it has waited its vacancy out.
/// Across the interleavings, the callback claims the vacancy above in some.
/// The bound is as in [`vacancy_race`].
fn claim_above_race(back: Back) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        baton.acquire();
        let claimer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    let hook_baton = Arc::clone(&baton);
                    baton.lend_to_self(4, move || hook_baton.free_vacancy());
                    touch(&inside);
                    let above = baton.vacate(5);
                    if !baton.reclaim_free(above) {
                        assert_eq!(baton.await_return(above), baton::Returned::Back);
                    }
                    assert!(baton.held_here());
                    assert_eq!(baton.lent(), Some(4));
                    touch(&inside);
                    baton.give_back();
                    assert!(!baton.held_here());
                }
                baton::Awaited::Closed => {}
                baton::Awaited::Lent(_) => panic!("nothing lent the baton to the claimer"),
            })
        };
        let depth = baton.vacate(3);
        match baton.take_vacancy(depth) {
            baton::Took::Back => {
                assert!(baton.held_here());
                touch(&inside);
                baton.give_back_or_free();
            }
            baton::Took::Above(lent) => {
                assert_eq!(lent, 5);
                assert!(baton.held_here());
                touch(&inside);
                let hook_baton = Arc::clone(&baton);
                baton.lend_to_self(6, move || hook_baton.free_vacancy());
                assert_eq!(baton.lent(), Some(6));
                touch(&inside);
                see(&seen, 0);
                baton.give_back();
                assert!(!baton.held_here());
            }
            baton::Took::Served => panic!("nothing serves the vacancy"),
            baton::Took::Recall => panic!("nothing hands the vacancy above on"),
        }
        let held = match back {
            Back::Callback => false,
            Back::Reclaim => baton.reclaim_free(depth),
        };
        if !held {
            assert_eq!(baton.await_return(depth), baton::Returned::Back);
        }
        assert!(baton.held_here());
        touch(&inside);
        baton.close();
        baton.release();
        claimer.join().expect("the claiming thread");
    });
    assert!(
        seen[0].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the callback claim the vacancy above"
    );
}

/// The native call's callback claims the vacancy above a claimer's lend to
/// itself, and the call then waits for its own vacancy's return.
#[test]
fn a_callback_claiming_above_a_claimer_races_its_return() {
    claim_above_race(Back::Callback);
}

/// The native call's callback claims the vacancy above a claimer's lend to
/// itself, and the call then reclaims its own vacancy where it is free.
#[test]
fn a_callback_claiming_above_a_claimer_races_a_reclaim() {
    claim_above_race(Back::Reclaim);
}

/// What [`late_server_race`]'s threads post.
const RECALL: u32 = 1;
const RETURNED: u32 = 2;

/// A native call's thread vacates the baton, calls back and then comes back
/// by `back`, while a pool thread may claim the vacancy, lend the baton to
/// itself for its own callback and vacate it again above that lend, as in
/// [`claim_above_race`]; a third thread may claim that vacancy late and hand
/// it to a server, which serves recalls until the vacancy's call returns.
/// Where the claimed vacancy waits in a strand set aside (`Took::Recall`),
/// the callback posts a recall and waits for a lend or for its vacancy
/// (`Baton::await_lend_or_back`), and withdraws the recall where it took the
/// vacancy back or claimed the one above first (#1795). In every
/// interleaving with at most three preemptions, no two threads touch
/// interpreter state at once, no thread is left waiting, the native call's
/// thread holds the baton again once it has waited its vacancy out, and no
/// recall is left posted. Across the interleavings, the callback posts a
/// recall in some, is lent the baton for it in some, and takes its vacancy
/// back and withdraws the recall in others, which takes three preemptions.
fn late_server_race(back: Back) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let inbox = Arc::new(Inbox::<u32>::new());
        let above = Arc::new(loom::sync::atomic::AtomicU64::new(0));
        let caller = thread::current().id();
        baton.acquire();
        let server = {
            let (baton, inside, inbox) =
                (Arc::clone(&baton), Arc::clone(&inside), Arc::clone(&inbox));
            thread::spawn(move || {
                let baton::Awaited::Lent(lent) = baton.await_lend_or_vacancy(false, true) else {
                    return;
                };
                assert_eq!(lent, 5);
                touch(&inside);
                loop {
                    let mut posted = inbox.idle();
                    while let Some(post) = posted.pop_front() {
                        inbox.requeue(std::mem::take(&mut posted));
                        if post == RETURNED {
                            baton.give_back();
                            return;
                        }
                        assert_eq!(post, RECALL);
                        baton.lend(caller, 7);
                        touch(&inside);
                    }
                }
            })
        };
        let late = {
            let (baton, above) = (Arc::clone(&baton), Arc::clone(&above));
            let to = server.thread().id();
            thread::spawn(move || {
                let number = loop {
                    match above.load(Ordering::Acquire) {
                        0 => thread::yield_now(),
                        number => break number,
                    }
                };
                if let baton::LateClaim::Claimed(lent) = baton.try_claim_vacancy(number, || {}) {
                    assert_eq!(lent, 5);
                    baton.hand_vacancy(to);
                }
            })
        };
        let claimer = {
            let (baton, inside, inbox, above) = (
                Arc::clone(&baton),
                Arc::clone(&inside),
                Arc::clone(&inbox),
                Arc::clone(&above),
            );
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    let hook_baton = Arc::clone(&baton);
                    baton.lend_to_self(4, move || hook_baton.free_vacancy());
                    let number = baton.vacate(5);
                    above.store(number, Ordering::Release);
                    if !baton.reclaim_free(number) {
                        inbox.post(RETURNED);
                        assert_eq!(baton.await_return(number), baton::Returned::Back);
                    }
                    assert_eq!(baton.lent(), Some(4));
                    touch(&inside);
                    baton.give_back();
                }
                baton::Awaited::Closed => above.store(u64::MAX, Ordering::Release),
                baton::Awaited::Lent(_) => panic!("nothing lent the baton to the claimer"),
            })
        };
        let depth = baton.vacate(3);
        let above_claimed = |lent: u32| {
            assert_eq!(lent, 5);
            touch(&inside);
            let hook_baton = Arc::clone(&baton);
            baton.lend_to_self(6, move || hook_baton.free_vacancy());
            touch(&inside);
            baton.give_back();
        };
        match baton.take_vacancy(depth) {
            baton::Took::Back => {
                touch(&inside);
                baton.give_back_or_free();
            }
            baton::Took::Above(lent) => above_claimed(lent),
            baton::Took::Recall => {
                see(&seen, 0);
                inbox.post(RECALL);
                match baton.await_lend_or_back(depth) {
                    baton::Recalled::Lent(lent) => {
                        see(&seen, 1);
                        assert_eq!(lent, 7);
                        touch(&inside);
                        baton.give_back();
                    }
                    baton::Recalled::Back => {
                        see(&seen, 2);
                        assert!(inbox.withdraw(|post| *post == RECALL));
                        touch(&inside);
                        baton.give_back_or_free();
                    }
                    baton::Recalled::Above(lent) => {
                        assert!(inbox.withdraw(|post| *post == RECALL));
                        above_claimed(lent);
                    }
                }
            }
            baton::Took::Served => panic!("nothing serves the vacancy"),
        }
        let held = match back {
            Back::Callback => false,
            Back::Reclaim => baton.reclaim_free(depth),
        };
        if !held {
            assert_eq!(baton.await_return(depth), baton::Returned::Back);
        }
        assert!(baton.held_here());
        touch(&inside);
        baton.close();
        baton.release();
        claimer.join().expect("the claiming thread");
        late.join().expect("the late claim's thread");
        server.join().expect("the server");
        assert!(
            !inbox.withdraw(|post| *post == RECALL),
            "a recall was left posted"
        );
    });
    assert!(
        seen[0].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the callback post a recall"
    );
    assert!(
        seen[1].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the server lend the baton for the recall"
    );
    assert!(
        seen[2].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the callback take its vacancy back after its recall"
    );
}

/// The native call's callback meets a claimer whose vacancy above a late
/// claim handed to a server, and the call then waits for its own vacancy's
/// return.
#[test]
fn a_callback_meeting_a_late_server_races_its_return() {
    late_server_race(Back::Callback);
}

/// The native call's callback meets a claimer whose vacancy above a late
/// claim handed to a server, and the call then reclaims its own vacancy
/// where it is free.
#[test]
fn a_callback_meeting_a_late_server_races_a_reclaim() {
    late_server_race(Back::Reclaim);
}

/// A native call's thread vacates the baton and comes back by `back`, while
/// a pool thread may claim the vacancy and hand it to a server. Once the call
/// has returned, the server hands the call's thread a turn
/// (`Baton::hand_turn`): that thread goes on with its own strand while the
/// vacancy stays the base of the server's, set aside, and then hands the
/// baton back to the server, which ends its strand and hands the baton to
/// the call's thread for good (`Baton::end_strand`). In every interleaving
/// with at most three preemptions, no two threads touch interpreter state at
/// once, no thread is left waiting, each holds the baton by what its strand
/// holds, and the call's thread holds the baton at the end with the vacancy
/// gone. Across the interleavings, the server hands a turn in some. The
/// bound is as in [`vacancy_race`].
fn turn_race(back: Back) {
    let seen = Seen::default();
    let seen_here = std::sync::Arc::clone(&seen);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let seen = std::sync::Arc::clone(&seen_here);
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let caller = thread::current().id();
        let (returned, seen_return) = loom::sync::mpsc::channel::<()>();
        baton.acquire();
        let server = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                if let baton::Awaited::Lent(lent) = baton.await_lend_or_vacancy(false, true) {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    seen_return.recv().expect("the call returns");
                    assert_eq!(baton.hand_turn(caller, 7), 8);
                    assert!(baton.held_here());
                    assert_eq!(baton.lent(), Some(3));
                    touch(&inside);
                    see(&seen, 0);
                    baton.end_strand(caller, 9);
                    assert!(!baton.held_here());
                }
            })
        };
        let to = server.thread().id();
        let claimer = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || match baton.await_lend_or_vacancy(true, true) {
                baton::Awaited::Vacancy(lent) => {
                    assert_eq!(lent, 3);
                    touch(&inside);
                    baton.hand_vacancy(to);
                    assert!(!baton.held_here());
                }
                baton::Awaited::Closed => {}
                baton::Awaited::Lent(_) => panic!("nothing lent the baton to the claimer"),
            })
        };
        let vacancy = baton.vacate(3);
        let held = match back {
            Back::Callback => {
                if baton.take_vacancy(vacancy) == baton::Took::Back {
                    assert!(baton.held_here());
                    touch(&inside);
                    baton.give_back_or_free();
                }
                false
            }
            Back::Reclaim => baton.reclaim_free(vacancy),
        };
        if !held {
            returned.send(()).expect("the server waits for the return");
            if baton.await_return(vacancy) == baton::Returned::Turn(7) {
                assert!(baton.held_here());
                assert_eq!(baton.lent(), None);
                assert!(baton.has_vacancy(vacancy));
                touch(&inside);
                assert_eq!(baton.hand_turn(to, 8), 9);
            }
        }
        assert!(baton.held_here());
        assert!(!baton.has_vacancy(vacancy));
        touch(&inside);
        baton.close();
        baton.release();
        claimer.join().expect("the claiming thread");
        server.join().expect("the serving thread");
    });
    assert!(
        seen[0].load(std::sync::atomic::Ordering::Relaxed),
        "no interleaving had the server hand a turn"
    );
}

/// A server hands the call's thread a turn while that thread's callback
/// took the vacancy back, or found it handed on.
#[test]
fn a_turn_races_a_callback_taking_the_vacancy() {
    turn_race(Back::Callback);
}

/// A server hands the call's thread a turn while that thread's call
/// reclaims the vacancy, or finds it handed on.
#[test]
fn a_turn_races_a_reclaim_of_the_vacancy() {
    turn_race(Back::Reclaim);
}

/// The holder begins a strand on another thread (`Baton::start_strand`),
/// which hands the baton back as the strand ends, while a third thread waits
/// to take it. In every interleaving with at most three preemptions no two
/// threads touch interpreter state at once, and each of the three is woken.
/// The bound is as in [`vacancy_race`].
#[test]
fn a_strand_begun_on_another_thread_hands_the_baton_back() {
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(|| {
        let baton = Arc::new(Baton::<u32>::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let me = thread::current().id();
        baton.acquire();
        let strand = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                assert_eq!(baton.await_lend(), 3);
                assert_eq!(baton.lent(), Some(3));
                touch(&inside);
                baton.end_strand(me, 4);
                assert!(!baton.held_here());
            })
        };
        let taker = {
            let (baton, inside) = (Arc::clone(&baton), Arc::clone(&inside));
            thread::spawn(move || {
                baton.acquire();
                touch(&inside);
                baton.release();
            })
        };
        assert_eq!(baton.start_strand(strand.thread().id(), 3), 4);
        assert!(baton.held_here());
        assert_eq!(baton.lent(), None);
        touch(&inside);
        baton.release();
        strand.join().expect("the strand's thread");
        taker.join().expect("the taking thread");
    });
}

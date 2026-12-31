//! The interpreter's state on another OS thread: a pool thread reaches it only through what the baton's
//! holder lends it, and only while it holds the baton.
//!
//! # Threads that take turns
//!
//! A thread that waits for the baton in the middle of a run keeps a
//! `&mut Interp` in each Rust frame of that run. Where the baton passes
//! strictly last in, first out, a thread that was lent the interpreter is done
//! with its borrow before the lender uses its own again. Where two threads
//! take turns ([`crate::baton::Baton::hand_turn`]), each goes on with borrows
//! that it made before the other wrote. For a type that is `Unpin` that is
//! undefined behaviour, as its `&mut` claims exclusive access for as long as
//! it is used.
//!
//! `Interp` holds a `PhantomPinned`, so it is not `Unpin`, and its `&mut`
//! claims no such thing: the compiler treats a type holding that marker as
//! wholly inside a `core::pin::UnsafePinned`, which is not stable yet. That
//! only one thread uses the interpreter at a time is what the baton keeps.
//! That no thread goes on after a wait with something it read or borrowed
//! before is what the borrow checker keeps: a wait takes `&mut Interp`, so
//! every borrow into the interpreter ends before it, and only the `&mut
//! Interp` of the frames outlive it.
//!
//! Two rules are left to the code that waits, as neither the marker nor the
//! borrow checker keeps them:
//!
//! * Besides `&mut Interp`, a frame keeps across a wait only pointers and
//!   borrows into memory that no other activity writes, such as its own
//!   activity's frame arena and slots, or a program's shared text. Memory
//!   behind an `Rc` or a raw pointer lies outside `Interp`, so the marker does
//!   not cover it.
//! * What a frame pushes on an interpreter-wide stack before a wait and pops
//!   after it, or saves and puts back, assumes that waits end last in, first
//!   out. Threads that take turns end them in another order, so such state
//!   belongs to the activity, or to the thread that waits.
//!
//! `tests::threads_taking_turns_keep_their_borrows` is a model of this that
//! the `miri` CI job runs under Stacked Borrows and Tree Borrows.

#![allow(unsafe_code)]

use std::ptr::NonNull;

use crate::Interp;
use crate::dispatch::library::OffBaton;
use crate::template::Template;

/// The baton every interpreter's state is reached under.
pub(crate) type InterpBaton = crate::baton::Baton<Island>;

/// A value of the interpreter's that moves to another OS thread.
pub(crate) struct Islanded<T>(T);

/// What an [`Islanded`] may carry: each payload is listed here, and its
/// argument in the `Send` grant below.
pub(crate) trait IslandPayload {}

impl IslandPayload for NonNull<Interp> {}

impl IslandPayload for (Box<OffBaton>, correxxt_api::ffi::ThreadContext) {}

impl IslandPayload for Box<Template> {}
impl IslandPayload for Box<Interp> {}

// SAFETY: D-U2. The island is reachable only through one root pointer and the
// baton, and a thread does no refcount operation and no interior access on an
// island value (derives a borrow, clones or drops an `Rc`, reads or writes a
// `Cell`) off the baton. A value made here is made on the baton, moves without
// being touched, and is taken out only by `Islanded::take`, which requires the
// baton; so no two threads ever touch it at once, which is the property its
// `Rc` and `Cell` interior needs. A call run where it is made keeps a
// `ThreadContext` clone across the release, made before the release and
// dropped after the reacquire; a pool thread's clone moves here and is dropped
// under a lend. `Sync` is not granted. Per payload: the root pointer
// `NonNull<Interp>` is dereferenced only by the thread that holds the baton,
// while the others wait for it: by `Lent::interp`, and by `HostRef`'s `Deref` and
// `DerefMut` (`src/api/src/ffi.rs`) for a callback, which receives it through
// `Island::host`. A native call's `(Box<OffBaton>, ThreadContext)` is taken
// out by `PooledCall::run` under a lend, and the context, an `Rc`, is dropped
// under the recall's lend. The box holds no `Rc` or `Cell` (its parts are
// `ObjRef` words, byte buffers, stub pointers and an `Arc`): it goes back on
// the activity's record under that lend, or, for a call abandoned while it
// ran, drops after the lend is given back. The `Box<Template>` is no part of an
// island: it is what every later interpreter of the process starts from, held
// in one static, and the baton it is made and taken under is that of whichever
// interpreter reads it. Two threads never touch it at once, as each does so
// under the static's lock, from the take until it is put back. Nor does a
// thread touch an `Rc` of it at any other time: it shares none with an
// interpreter. The `Rc`s of its heap and of its programs are made anew when it
// is made, and again in each interpreter made from it (`Heap::detached`,
// `Programs::detached`), and it has no others. A field added with one fails
// the build with `--cfg sendable_refs`, or is named where those two copy
// (`src/correxxt/src/template.rs`). An `ObjRef` in it is a number that names a
// slot of the heap beside it. A `Box<Interp>` is a
// whole interpreter whose run has ended ([`wind_down_elsewhere`]): it is taken out by the thread
// that holds the baton from then on, and what its `Rc`s share it shares with nothing outside it.
unsafe impl<T: IslandPayload> Send for Islanded<T> {}

impl<T> Islanded<T> {
    /// `value`, made by the baton's holder.
    pub(crate) fn new(value: T, baton: &InterpBaton) -> Islanded<T> {
        assert!(baton.held_here(), "an island value moved off the baton");
        Islanded(value)
    }

    /// The value, for the baton's holder.
    pub(crate) fn take(self, baton: &InterpBaton) -> T {
        assert!(baton.held_here(), "an island value taken off the baton");
        self.0
    }
}

/// The interpreter's root pointer, which the baton's holder lends with it.
pub(crate) type Island = Islanded<NonNull<Interp>>;

impl Clone for Island {
    fn clone(&self) -> Island {
        *self
    }
}

impl Copy for Island {}

impl Island {
    /// The root pointer of `interp`, which its holder lends while it waits.
    pub(crate) fn of(interp: &mut Interp) -> Island {
        Islanded(NonNull::from(interp))
    }

    /// A root pointer that reaches nothing, for a test whose baton no thread
    /// is lent.
    #[cfg(test)]
    pub(crate) fn dangling() -> Island {
        Islanded(NonNull::dangling())
    }

    /// The interpreter as the API reaches it.
    pub(crate) fn host(self) -> NonNull<dyn correxxt_api::values::Host> {
        self.0
    }
}

/// Ends `interp`, whose run has ended with calls still in flight, on a thread
/// of its own ([`Interp::wind_down`]), so that this one goes on. Where the
/// system gives no thread, it ends here.
pub(crate) fn wind_down_elsewhere(interp: Box<Interp>) {
    let baton = crate::sync::Arc::clone(&interp.baton);
    let next = crate::sync::Arc::clone(&baton);
    let (hand, handed) = std::sync::mpsc::channel::<Islanded<Box<Interp>>>();
    let spawned = correxxt_forks::thread::Builder::new()
        .name("rexx-interp".to_string())
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            crate::signal::receive();
            if let Ok(interp) = handed.recv() {
                next.acquire();
                interp.take(&next).wind_down();
            }
        });
    match spawned {
        Ok(_) => {
            let interp = Islanded::new(interp, &baton);
            baton.release();
            let _ = hand.send(interp);
        }
        Err(_) => interp.wind_down(),
    }
}

/// The baton lent to this thread, given back when this drops.
pub(crate) struct Lent<'b> {
    baton: &'b InterpBaton,
    island: Island,
}

impl<'b> Lent<'b> {
    /// Waits until the baton is lent to this thread.
    pub(crate) fn wait(baton: &'b InterpBaton) -> Lent<'b> {
        Lent {
            island: baton.await_lend(),
            baton,
        }
    }

    /// The interpreter, for as long as this lend.
    pub(crate) fn interp(&mut self) -> &mut Interp {
        // SAFETY: the pointer was derived from the `&mut Interp` of the thread
        // that lent the baton, made the vacancy this thread serves, or began
        // this thread's strand (`Baton::start_strand`). Only the baton's
        // holder touches the interpreter: every other thread waits for the
        // baton, and the borrows its frames keep are idle meanwhile, which
        // `Interp`'s `PhantomPinned` allows ("Threads that take turns" above).
        // The answer borrows `self` uniquely, so this thread makes no second
        // one beside it. It ends before this value's drop gives the baton
        // back; a thread whose strand hands the baton on inside the borrow
        // (`Baton::end_strand`) uses neither again, and forgets this value.
        unsafe { self.island.0.as_mut() }
    }
}

impl Drop for Lent<'_> {
    /// Gives the baton back, except as a panic unwinds: the pool thread's
    /// job posts the panic first, so the lender drains it before it runs a
    /// clause.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.baton.give_back();
        }
    }
}

/// Waits until the baton is lent to this thread, which has posted a recall
/// for it. Where the baton is vacated by a native call running off it
/// ([`crate::baton::Baton::vacate`]) and nobody serves that recall, this
/// thread claims the vacancy and hands it to a pool thread it starts to run
/// the interpreter until the call returns, which serves the recall. Where
/// the pool gives none, this thread serves its recall itself in the vacancy,
/// as a callback takes a free baton ([`Interp::serve_own_recall`]), and frees
/// the vacancy once its callback gives the baton back: the vacating thread's
/// call may be waiting for that callback. Only where its recall is not the
/// next to serve is the vacancy freed at once, for this thread to wait to be
/// served. `None` where `unless_closed` and the interpreter is gone first, so
/// nothing will lend the baton ([`Closing`]).
pub(crate) fn wait_served(baton: &InterpBaton, unless_closed: bool) -> Option<Lent<'_>> {
    let mut claim = true;
    loop {
        match baton.await_lend_or_vacancy(claim, unless_closed) {
            crate::baton::Awaited::Lent(island) => return Some(Lent { baton, island }),
            crate::baton::Awaited::Closed => return None,
            crate::baton::Awaited::Vacancy(island) => {
                // SAFETY: the vacating thread derived the pointer from its
                // own `&mut Interp` ([`Island::of`]) before it vacated, and
                // touches the interpreter again only once it has reclaimed
                // the vacancy, which waits while this thread holds it by its
                // claim. No other thread holds the baton meanwhile. The borrow
                // ends before the vacancy is handed on or freed below.
                // SAFETY: as above, the vacancy claim excludes every
                // other interpreter user. A lone root callback may take
                // the existing self-lend path without starting a worker.
                let mut root = island.0;
                if unsafe { root.as_mut() }.try_serve_own_root_recall() {
                    return Some(lend_in_claim(baton, island));
                }
                let started = unsafe { root.as_ref() }.start_vacancy_server();
                if let Some(server) = started {
                    baton.hand_vacancy(server);
                    continue;
                }
                // SAFETY: as above; this thread still holds the vacancy by its
                // claim, and the borrow ends before the lend below.
                let mut root = island.0;
                if unsafe { root.as_mut() }.serve_own_recall() {
                    return Some(lend_in_claim(baton, island));
                }
                baton.free_vacancy();
                claim = false;
            }
        }
    }
}

/// On a thread that holds a vacancy by its claim and has entered its own
/// recall in it ([`Interp::serve_own_recall`], [`Interp::enter_own_recall`]):
/// lends the baton to itself with what the vacancy was made with, until its
/// callback gives it back, which ends the recall
/// ([`Interp::leave_own_recall`]) and frees the vacancy.
fn lend_in_claim(baton: &InterpBaton, island: Island) -> Lent<'_> {
    baton.lend_to_self(island, move || {
        // The whole island moves here, not its pointer alone.
        let mut root = { island }.0;
        // SAFETY: run by `give_back` on this thread, which holds the vacancy
        // by its claim again, as in `wait_served`; the borrow ends before the
        // vacancy is freed.
        let baton = unsafe { root.as_mut() }.leave_own_recall();
        baton.free_vacancy();
    });
    Lent { baton, island }
}

/// On a vacated call's own thread, which calls back while a thread that
/// claimed the call's vacancy has lent the baton on from it, and has claimed
/// the free vacancy innermost above, vacated with `island`
/// ([`crate::baton::Took::Above`]): runs `recall`'s callback in that
/// vacancy, as a callback takes a free baton, rather than waiting for the
/// claimer's callback to end, which may be waiting at native level for this
/// one. The callback's end frees the vacancy again.
pub(crate) fn serve_above(
    baton: &InterpBaton,
    island: Island,
    recall: crate::scheduler::Recall,
) -> Lent<'_> {
    let mut root = island.0;
    // SAFETY: as in `wait_served`: the thread that made the vacancy derived
    // the pointer from its own borrow before it vacated, and touches the
    // interpreter again only once it has the vacancy back, which waits while
    // this thread holds it by its claim. This thread's own borrow, below its
    // call, stays idle until that thread and the claimer below it have given
    // their vacancies back, as it is while its vacancy is served. The borrow
    // ends before the lend.
    unsafe { root.as_mut() }.enter_own_recall(recall);
    lend_in_claim(baton, island)
}

/// On a vacated call's own thread, which posted a recall for a callback
/// ([`crate::baton::Took::Recall`]) and then took its vacancy back, or claimed
/// the free vacancy innermost above it, vacated with `island`, before any
/// holder served the recall: takes the recall back
/// ([`Interp::withdraw_recall`]).
pub(crate) fn withdraw_recall(island: Island) {
    let mut root = island.0;
    // SAFETY: this thread holds the baton, by its own vacancy taken back or
    // by its claim of the vacancy above, whose maker derived the pointer from
    // its own borrow before it vacated, as in `wait_served`; every other
    // thread's borrow is idle meanwhile. The borrow ends here.
    unsafe { root.as_mut() }.withdraw_recall(crate::baton::this_thread());
}

/// On a thread that lent the baton for a callback and was handed a vacancy
/// the callback's thread made above that lend, vacated with `island`
/// ([`crate::baton::Baton::lend_serving`]): serves it as a pool thread does
/// ([`Interp::serve_vacancy`]), on this thread's stack, `stack` its bounds
/// as before the lend, which hands the baton on as it ends.
pub(crate) fn serve_handed(
    baton: &InterpBaton,
    island: Island,
    stack: crate::scheduler::StackBounds,
) {
    let mut root = island.take(baton);
    // SAFETY: as in `Lent::interp`: this thread holds the baton by the vacancy
    // handed to it, and the borrows of the threads that wait, its own below
    // its lend among them, are idle meanwhile. Where `serve_vacancy` hands the
    // baton on inside the borrow (`Baton::end_strand`) it answers true, and
    // the borrow is not used again; where it answers false the borrow has
    // ended before the vacancy is given back.
    if !unsafe { root.as_mut() }.serve_vacancy(stack) {
        baton.give_back();
    }
}

/// On the timer thread, a slice after a native call vacated the baton as the
/// vacancy numbered `number`, where another activity was alive
/// then or has since been started by a callback of the call: where the
/// vacancy is still free, claims it and hands it to a pool thread it starts to
/// run the other activities until the call returns
/// (`r[native.threads.blocking]`). A call that returned meanwhile, or whose
/// vacancy a recall handed to a server, starts none. Where the vacancy is
/// still the call's but busy, as where its call took it back for a callback,
/// it keeps `rewatch` for the thread that frees it again to run, which leaves
/// the call blocked with the vacancy free. Answers whether the vacancy is to
/// be watched for another slice: no pool thread could be started for it.
pub(crate) fn serve_late(
    baton: &InterpBaton,
    number: u64,
    rewatch: impl FnOnce() + Send + 'static,
) -> bool {
    let island = match baton.try_claim_vacancy(number, rewatch) {
        crate::baton::LateClaim::Claimed(island) => island,
        crate::baton::LateClaim::Busy | crate::baton::LateClaim::Gone => return false,
    };
    // SAFETY: as in `wait_served`: the claim holds the baton, and the vacating
    // thread touches the interpreter again only once it has the vacancy back.
    let started = unsafe { island.0.as_ref() }.start_vacancy_server();
    match started {
        Some(server) => {
            baton.hand_vacancy(server);
            false
        }
        None => {
            baton.free_vacancy();
            true
        }
    }
}

/// Closes the baton it holds when it drops, as the interpreter holding it
/// does: a thread still waiting for a lend, a callback whose recall nothing
/// served, wakes and is refused.
pub(crate) struct Closing(pub(crate) crate::sync::Arc<InterpBaton>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.close();
    }
}

// The interpreter moves to another thread only as an `Islanded` payload, and a
// frame not at all (static_assertions' `assert_not_impl_any`).
trait AmbiguousIfSend<A> {
    fn some_item() {}
}
impl<T: ?Sized> AmbiguousIfSend<()> for T {}
impl<T: ?Sized + Send> AmbiguousIfSend<u8> for T {}
const _: fn() = || {
    let _ = <Interp as AmbiguousIfSend<_>>::some_item;
    let _ = <correxxt_core::RegFrame<'static> as AmbiguousIfSend<_>>::some_item;
};

// Nor is it `Unpin`, which the module's header says why.
trait AmbiguousIfUnpin<A> {
    fn some_item() {}
}
impl<T: ?Sized> AmbiguousIfUnpin<()> for T {}
impl<T: ?Sized + Unpin> AmbiguousIfUnpin<u8> for T {}
const _: fn() = || {
    let _ = <Interp as AmbiguousIfUnpin<_>>::some_item;
};

#[cfg(test)]
impl IslandPayload for i32 {}

#[cfg(test)]
mod tests {
    use std::ptr::NonNull;

    use super::{InterpBaton, Islanded};
    use crate::baton::{Awaited, Baton, Returned};

    /// What stands in for the interpreter, marked as it is.
    struct State {
        _taken_in_turns: std::marker::PhantomPinned,
        clauses: u32,
        lines: Vec<u32>,
    }

    #[derive(Clone, Copy)]
    struct Shared(NonNull<State>);

    // SAFETY: as for an `Islanded` root pointer: only the thread holding the
    // baton reaches the state through it.
    unsafe impl Send for Shared {}

    impl State {
        /// A step of the interpreter's: a borrow into the state that ends
        /// before the next wait.
        fn step(&mut self) {
            self.clauses += 1;
            let lines = &mut self.lines;
            lines.push(self.clauses);
        }

        /// `wait` run `depth` frames deep, each of which goes on with its own
        /// borrow afterwards.
        fn nested(&mut self, depth: u32, wait: &mut dyn FnMut(&mut State)) {
            self.step();
            if depth == 0 {
                wait(self);
            } else {
                self.nested(depth - 1, wait);
            }
            self.step();
        }
    }

    /// Two threads whose frames each hold a `&mut` to the state take turns:
    /// the one serving a vacancy hands the vacating thread a turn, is handed
    /// one back and ends its strand, and each goes on with the borrows its
    /// frames held. The assertions hold however the threads' borrows are
    /// treated; Miri reports undefined behaviour where [`State`] is `Unpin`.
    #[test]
    fn threads_taking_turns_keep_their_borrows() {
        let baton = Baton::<Shared>::new();
        let mut state = State {
            _taken_in_turns: std::marker::PhantomPinned,
            clauses: 0,
            lines: Vec::new(),
        };
        let vacating = std::thread::current().id();
        baton.acquire();
        std::thread::scope(|scope| {
            state.nested(2, &mut |state| {
                let number = baton.vacate(Shared(NonNull::from(&mut *state)));
                let (claimed, seen) = std::sync::mpsc::channel();
                let server = scope.spawn(|| {
                    let claimed = claimed;
                    let Awaited::Vacancy(Shared(mut root)) =
                        baton.await_lend_or_vacancy(true, false)
                    else {
                        unreachable!("nobody lends the baton");
                    };
                    baton.hand_vacancy(std::thread::current().id());
                    claimed.send(()).expect("the vacating thread waits");
                    // SAFETY: this thread holds the baton by the vacancy, and
                    // the vacating thread uses its borrows only while it is
                    // handed a turn.
                    let state = unsafe { root.as_mut() };
                    state.nested(2, &mut |state| {
                        let _ = baton.hand_turn(vacating, Shared(NonNull::from(&mut *state)));
                    });
                    baton.end_strand(vacating, Shared(NonNull::from(state)));
                });
                seen.recv().expect("the server claims the vacancy");
                assert!(matches!(baton.await_return(number), Returned::Turn(_)));
                state.nested(1, &mut |state| {
                    let _ =
                        baton.hand_turn(server.thread().id(), Shared(NonNull::from(&mut *state)));
                });
            });
        });
        baton.release();
        assert_eq!(state.clauses, 16);
        assert_eq!(state.lines, (1..=16).collect::<Vec<_>>());
    }

    /// An island value is made only by the baton's holder, in every build.
    #[test]
    #[should_panic(expected = "an island value moved off the baton")]
    fn an_island_value_is_made_only_on_the_baton() {
        let baton = InterpBaton::new();
        let _ = Islanded::new(1, &baton);
    }

    /// An island value is taken out only by the baton's holder, in every
    /// build.
    #[test]
    #[should_panic(expected = "an island value taken off the baton")]
    fn an_island_value_is_taken_only_on_the_baton() {
        let baton = InterpBaton::new();
        baton.acquire();
        let value = Islanded::new(1, &baton);
        std::thread::scope(|scope| {
            scope
                .spawn(|| value.take(&baton))
                .join()
                .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
        });
    }
}

//! The baton: the right to touch an interpreter's state, held by one thread
//! at a time. The thread that creates an
//! interpreter holds it. A holder may lend it, with a value `L`, to a named
//! thread and waits, touching nothing, until that thread gives it back; lends
//! nest, so the holders form a stack whose top alone runs.
//!
//! A holder may also vacate it, with a value `L`, for as long as it runs code
//! that touches nothing of the interpreter's: a lend to no thread yet, which
//! the vacating thread takes back directly where it is still free, and which
//! a thread that wants the baton meanwhile may claim and hand to a thread of
//! its choosing. The vacating thread then waits until that thread gives it
//! back, as a lender does.
//!
//! A vacancy handed to a thread begins a strand: a stack of lends of its own,
//! which the thread it was handed to and the threads it lends to run on, while
//! the lends below it wait as a strand set aside. The holder may hand the
//! baton to the thread that goes on with a strand set aside
//! ([`Baton::hand_turn`]), which sets its own strand aside until a thread
//! hands the baton back to it; so threads whose frames lie on different
//! strands take turns, in an order no stack fixes. Within a strand, lends
//! nest as above.

use std::sync::Arc;

use crate::sync::{AtomicU64, Condvar, Mutex, MutexGuard, Ordering, lock, thread, wait};

pub(crate) struct Baton<L: Copy> {
    state: Mutex<State<L>>,
    /// The key ([`me`]) of the thread holding it, or `0` while it is free, or
    /// held by a thread another thread handed it to (a lend, a give-back, a
    /// handed vacancy or a turn) that has not yet asked [`Baton::held_here`]
    /// since. A thread that takes it itself writes its own key. It is written
    /// under `state`'s lock at each change of holder, and never names a
    /// thread that does not hold it.
    held_by: AtomicU64,
    /// How many times a change of holder was announced, which each is once
    /// `state` is unlocked, for a thread that watches for its turn
    /// ([`Baton::watch_change`]).
    #[cfg(not(all(loom, test)))]
    changes: AtomicU64,
    /// How many times a callback took it.
    #[cfg(all(test, not(loom)))]
    takes: std::sync::atomic::AtomicU64,
    /// How many late claims found a vacancy busy ([`LateClaim::Busy`]).
    #[cfg(all(test, not(loom)))]
    busy: std::sync::atomic::AtomicU64,
}

struct State<L> {
    /// The thread holding it, or `None` while it is free.
    holder: Option<thread::ThreadId>,
    /// The lends in force of the strand in force, innermost last.
    lends: Vec<Lend<L>>,
    /// The strands set aside, each with the thread that goes on with it.
    parked: Vec<Parked<L>>,
    /// Nothing will lend it again ([`Baton::close`]).
    closed: bool,
    /// The threads in [`Baton::await_change`], each with what wakes it. The
    /// counts of these `Arc`s order nothing, so they are `std`'s in a `loom`
    /// model too, which would explore each of their changes.
    waiters: Vec<(thread::ThreadId, Arc<Condvar>)>,
    /// Condition variables no thread waits on, kept for the next.
    spare: Vec<Arc<Condvar>>,
    /// How many lends and vacancies were made, which numbers each.
    made: u64,
    /// What the last turn was handed with ([`Baton::hand_turn`],
    /// [`Baton::end_strand`]), until the thread it was handed to takes it.
    turn: Option<L>,
    /// The numbers of the vacancies on a strand, in force or set aside.
    vacancies: std::collections::BTreeSet<u64>,
    /// The lends their lenders are in [`Baton::lend`] for, each thread's
    /// innermost last.
    awaited: Vec<Awaiting>,
}

/// A lend whose lender is in [`Baton::lend`] for its end.
struct Awaiting {
    lender: thread::ThreadId,
    number: u64,
    /// Whether the lender serves a vacancy made above the lend
    /// ([`Baton::lend_serving`]) rather than waiting for the lend's end.
    serving: bool,
}

/// A strand set aside: its lends, innermost last, the thread the baton is
/// handed to to go on with it, and, for the strand below a vacancy handed on,
/// that vacancy's number: it is in force again once that vacancy's strand
/// ends.
struct Parked<L> {
    thread: thread::ThreadId,
    below: Option<u64>,
    lends: Vec<Lend<L>>,
}

struct Lend<L> {
    lender: thread::ThreadId,
    /// The thread it is lent to, `None` for a vacancy nobody holds.
    lendee: Option<thread::ThreadId>,
    lent: L,
    /// Whether it is a vacancy ([`Baton::vacate`]).
    vacancy: bool,
    /// Whether a thread holds the vacancy by its claim
    /// ([`Baton::await_lend_or_vacancy`]), until it hands it on or frees it.
    claimed: bool,
    /// Whether it is a vacancy handed on, which begins its strand
    /// ([`Baton::hand_vacancy`]).
    base: bool,
    /// Its number, which no other lend or vacancy of the baton has.
    number: u64,
    /// Whether the vacancy is to be watched once another activity starts
    /// ([`Baton::take_awaiting_others`]).
    awaits_others: bool,
    /// What a late claim that found the vacancy busy left to run once it is
    /// free again ([`Baton::try_claim_vacancy`]).
    on_free: Option<Box<dyn FnOnce() + Send>>,
    /// Whether its lender may be handed a vacancy made directly above it
    /// ([`Baton::lend_serving`]).
    serves_above: bool,
    /// What runs once a lend a thread made to itself is given back
    /// ([`Baton::lend_to_self`]).
    on_give_back: Option<Box<dyn FnOnce() + Send>>,
}

/// This thread's key, which no other thread of the process is given and
/// which is never `0`, and its id.
///
/// The value has no destructor, so the thread-local is never torn down and
/// stays readable while the thread's other thread-locals are dropped: a
/// baton method may run from their destructors, as where an interpreter a
/// thread-local owns is dropped as its thread exits.
fn me() -> (u64, thread::ThreadId) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    crate::sync::thread_local! {
        static ME: (u64, thread::ThreadId) = (
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            thread::current().id(),
        );
    }
    ME.with(|me| *me)
}

/// The calling thread's id, read as [`me`] reads it: also from the destructors
/// that run as the thread ends, once `std::thread::current` can no longer
/// answer, where the thread asked for it before.
pub(crate) fn this_thread() -> thread::ThreadId {
    me().1
}

impl<L> Lend<L> {
    /// A lend by `lender` to `lendee`, numbered `number`.
    fn new(
        lender: thread::ThreadId,
        lendee: Option<thread::ThreadId>,
        lent: L,
        number: u64,
    ) -> Lend<L> {
        Lend {
            lender,
            lendee,
            lent,
            vacancy: false,
            claimed: false,
            base: false,
            number,
            awaits_others: false,
            on_free: None,
            serves_above: false,
            on_give_back: None,
        }
    }

    /// Whether it is a vacancy nobody holds.
    fn free(&self) -> bool {
        self.vacancy && self.lendee.is_none()
    }

    /// Whether it is a vacancy handed to a thread that serves it
    /// ([`Baton::hand_vacancy`]), rather than claimed or taken back.
    fn served(&self) -> bool {
        self.vacancy && !self.claimed && self.lendee.is_some_and(|lendee| lendee != self.lender)
    }
}

impl<L> State<L> {
    /// What wakes the threads that a change of holder is for, and `also`
    /// ([`Baton::notify`]).
    fn woken(&self, also: Option<thread::ThreadId>) -> Vec<Arc<Condvar>> {
        (self.waiters.iter())
            .filter(|&&(thread, _)| {
                self.closed
                    || self.holder.is_none_or(|holder| holder == thread)
                    || also == Some(thread)
            })
            .map(|(_, wake)| Arc::clone(wake))
            .collect()
    }

    /// Notes whether the lender of the lend numbered `number` serves a
    /// vacancy made above it.
    fn set_serving(&mut self, number: u64, serving: bool) {
        for awaited in &mut self.awaited {
            if awaited.number == number {
                awaited.serving = serving;
            }
        }
    }

    /// The vacancy or lend numbered `number`, in the strand in force or one
    /// set aside, with whether it is in the strand in force.
    fn find(&self, number: u64) -> Option<(&Lend<L>, bool)> {
        fn found<L>(lends: &[Lend<L>], number: u64) -> Option<&Lend<L>> {
            lends.iter().find(|lend| lend.number == number)
        }
        found(&self.lends, number)
            .map(|lend| (lend, true))
            .or_else(|| {
                (self.parked.iter())
                    .find_map(|parked| found(&parked.lends, number))
                    .map(|lend| (lend, false))
            })
    }

    /// [`State::find`], mutably.
    fn find_mut(&mut self, number: u64) -> Option<&mut Lend<L>> {
        let State { lends, parked, .. } = self;
        lends
            .iter_mut()
            .chain(parked.iter_mut().flat_map(|parked| parked.lends.iter_mut()))
            .find(|lend| lend.number == number)
    }

    /// Takes out the strand set aside that `to` goes on with: the one it
    /// set aside last, which is the one of its innermost wait, since a
    /// thread's waits nest and each sets its strand aside after the waits
    /// around it did.
    ///
    /// # Panics
    ///
    /// If no strand set aside is `to`'s to go on with.
    fn take_parked(&mut self, to: thread::ThreadId) -> Vec<Lend<L>> {
        let at = (self.parked.iter())
            .rposition(|parked| parked.thread == to)
            .expect("the baton was handed to a thread with no strand set aside");
        self.parked.remove(at).lends
    }

    /// Sets the strand in force aside, for `thread` to go on with, and puts
    /// the one `to` goes on with in force ([`State::take_parked`]).
    fn switch_strand(&mut self, thread: thread::ThreadId, to: thread::ThreadId) {
        let resumed = self.take_parked(to);
        let set_aside = std::mem::replace(&mut self.lends, resumed);
        self.parked.push(Parked {
            thread,
            below: None,
            lends: set_aside,
        });
    }
}

/// What [`Baton::try_claim_vacancy`] found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LateClaim<L> {
    /// This thread claimed the vacancy, vacated with this, as
    /// [`Awaited::Vacancy`].
    Claimed(L),
    /// The vacancy is still on the stack but not free now.
    Busy,
    /// The vacancy was taken back, or handed to a thread that serves it.
    Gone,
}

/// What [`Baton::await_lend_or_vacancy`] found.
pub(crate) enum Awaited<L> {
    /// The baton is lent to this thread, with this.
    Lent(L),
    /// This thread claimed a free vacancy, vacated with this, and holds the
    /// baton until it hands it on ([`Baton::hand_vacancy`]) or frees it
    /// ([`Baton::free_vacancy`]).
    Vacancy(L),
    /// The baton is closed ([`Baton::close`]).
    Closed,
}

/// What [`Baton::take_vacancy`] found.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Took<L> {
    /// This thread took its vacancy back, as [`Baton::reclaim_free`] does.
    Back,
    /// A thread holds the baton otherwise: by the vacancy handed to it, or by
    /// a lend above it that the vacancy's server made.
    Served,
    /// While a thread holds this thread's vacancy by its claim and has lent
    /// the baton on from it, this thread claimed the free vacancy innermost
    /// above, vacated with this, as [`Awaited::Vacancy`].
    Above(L),
    /// The thread that holds this thread's vacancy by its claim has handed a
    /// vacancy made above it to a thread that serves it, so the vacancy waits
    /// in a strand set aside, and only the strand in force, which serves
    /// recalls, can lend the baton: this thread posts a recall and waits in
    /// [`Baton::await_lend_or_back`].
    Recall,
}

/// What [`Baton::await_lend_or_back`] found.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Recalled<L> {
    /// The baton is lent to this thread, with this.
    Lent(L),
    /// This thread took its vacancy back, as [`Took::Back`].
    Back,
    /// This thread claimed the free vacancy innermost above its claimed one,
    /// as [`Took::Above`].
    Above(L),
}

/// How the baton came back to a thread waiting in [`Baton::await_return`].
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Returned<L> {
    /// The vacancy is gone, and this thread holds the baton as before it
    /// vacated it.
    Back,
    /// The thread serving the vacancy handed this thread a turn with this
    /// ([`Baton::hand_turn`]): this thread holds the baton on its own strand,
    /// and the vacancy stays the base of the server's, set aside.
    Turn(L),
}

impl<L: Copy> Baton<L> {
    /// A free baton.
    pub(crate) fn new() -> Baton<L> {
        Baton {
            state: Mutex::from(State {
                holder: None,
                lends: Vec::new(),
                parked: Vec::new(),
                closed: false,
                waiters: Vec::new(),
                spare: Vec::new(),
                made: 0,
                turn: None,
                vacancies: std::collections::BTreeSet::new(),
                awaited: Vec::new(),
            }),
            held_by: AtomicU64::new(0),
            #[cfg(not(all(loom, test)))]
            changes: AtomicU64::new(0),
            #[cfg(all(test, not(loom)))]
            takes: std::sync::atomic::AtomicU64::new(0),
            #[cfg(all(test, not(loom)))]
            busy: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Keeps other threads from changing the baton over a fork.
    #[cfg(all(unix, not(all(loom, test))))]
    pub(crate) fn hold(&self) -> impl Drop + use<'_, L> {
        lock(&self.state)
    }

    /// Counts a callback's take.
    #[cfg(all(test, not(loom)))]
    pub(crate) fn count_take(&self) {
        self.takes
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// How many takes [`Baton::count_take`] counted.
    #[cfg(all(test, not(loom)))]
    pub(crate) fn takes(&self) -> u64 {
        self.takes.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How many late claims found a vacancy busy.
    #[cfg(all(test, not(loom)))]
    pub(crate) fn busy_claims(&self) -> u64 {
        self.busy.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Makes `holder` the thread holding the baton.
    fn set_holder(&self, state: &mut State<L>, holder: Option<thread::ThreadId>) {
        state.holder = holder;
        let (key, id) = me();
        let held_by = if holder == Some(id) { key } else { 0 };
        self.held_by.store(held_by, Ordering::Relaxed);
    }

    /// Waits until the baton is this thread's, or free, or closed, or a
    /// vacancy this thread made is handed on, giving up `state` meanwhile. It
    /// may answer without any of them.
    fn await_change<'a>(&self, mut state: MutexGuard<'a, State<L>>) -> MutexGuard<'a, State<L>> {
        let wake = state
            .spare
            .pop()
            .unwrap_or_else(|| Arc::new(Condvar::new()));
        state.waiters.push((me().1, Arc::clone(&wake)));
        let mut state = wait(&wake, state);
        state
            .waiters
            .retain(|(_, waiting)| !Arc::ptr_eq(waiting, &wake));
        state.spare.push(wake);
        state
    }

    /// Wakes the thread that `state` hands the baton to, where it waits, or
    /// every waiting thread where the baton is free or closed, once `state` is
    /// unlocked. A thread not among the waiters takes the lock after the
    /// change and reads it before it waits.
    fn notify(&self, state: MutexGuard<'_, State<L>>) {
        self.notify_and(state, None);
    }

    /// [`Baton::notify`], which also wakes `also` where it waits.
    fn notify_and(&self, state: MutexGuard<'_, State<L>>, also: Option<thread::ThreadId>) {
        let woken = state.woken(also);
        drop(state);
        #[cfg(not(all(loom, test)))]
        self.changes.fetch_add(1, Ordering::Relaxed);
        for wake in woken {
            wake.notify_one();
        }
    }

    /// [`Baton::await_change`], which first watches, without the lock and for
    /// as long as `watch` lasts, for a change of holder to be announced.
    ///
    /// Two activities that wait for each other hand the baton back within a
    /// few clauses, which take far less time than the system needs to block a
    /// thread and wake it.
    #[cfg(not(all(loom, test)))]
    fn watch_change<'a>(
        &'a self,
        state: MutexGuard<'a, State<L>>,
        watch: &mut crate::sync::Watch,
    ) -> MutexGuard<'a, State<L>> {
        if watch.over() {
            return self.await_change(state);
        }
        let seen = self.changes.load(Ordering::Relaxed);
        drop(state);
        watch.until(|| self.changes.load(Ordering::Relaxed) != seen);
        lock(&self.state)
    }

    /// A `loom` model has every order of the threads' steps without a watch.
    #[cfg(all(loom, test))]
    fn watch_change<'a>(
        &'a self,
        state: MutexGuard<'a, State<L>>,
        _: &mut crate::sync::Watch,
    ) -> MutexGuard<'a, State<L>> {
        self.await_change(state)
    }

    /// The next number for a lend or a vacancy.
    fn number(state: &mut State<L>) -> u64 {
        state.made += 1;
        state.made
    }

    /// Blocks until the baton is free, then holds it on this thread.
    ///
    /// # Panics
    ///
    /// If this thread holds it already.
    pub(crate) fn acquire(&self) {
        assert!(
            self.take_unless_held(),
            "a thread acquired a baton it holds"
        );
    }

    /// Frees the baton for the next thread waiting in [`Baton::acquire`].
    ///
    /// # Panics
    ///
    /// If this thread does not hold it, or holds it by a lend.
    pub(crate) fn release(&self) {
        let mut state = lock(&self.state);
        let me = me().1;
        assert_eq!(
            state.holder,
            Some(me),
            "a thread released a baton it does not hold"
        );
        assert!(
            state
                .lends
                .last()
                .is_none_or(|lend| lend.lendee != Some(me)),
            "a thread released a baton lent to it"
        );
        self.set_holder(&mut state, None);
        self.notify(state);
    }

    /// Whether this thread holds the baton.
    ///
    /// `held_by` names this thread only after this thread wrote it, holding
    /// the baton. Only the holder hands the baton on, and it writes `held_by`
    /// as it does; no other thread writes it meanwhile, as each other change
    /// of holder takes a free baton. So a read that finds this thread's key
    /// reads this thread's own last write, and the baton is held here.
    pub(crate) fn held_here(&self) -> bool {
        let (key, id) = me();
        if self.held_by.load(Ordering::Relaxed) == key {
            return true;
        }
        let state = lock(&self.state);
        let held = state.holder == Some(id);
        if held {
            self.held_by.store(key, Ordering::Relaxed);
        }
        held
    }

    /// Takes the baton unless this thread holds it, as a callback into the
    /// interpreter does, answering whether it took it.
    pub(crate) fn take_unless_held(&self) -> bool {
        let me = me().1;
        let mut state = lock(&self.state);
        if state.holder == Some(me) {
            return false;
        }
        // A free vacancy is the vacating thread's to take back, or a waiting
        // thread's to claim: a plain take waits until it is reclaimed.
        while state.holder.is_some() || state.lends.last().is_some_and(|lend| lend.vacancy) {
            state = self.await_change(state);
        }
        self.set_holder(&mut state, Some(me));
        true
    }

    /// Lends the baton this thread holds to `to` with `lent`, and blocks until
    /// `to` gives it back.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn lend(&self, to: thread::ThreadId, lent: L) {
        self.lend_and(to, lent, None);
    }

    /// [`Baton::lend`], where this thread may also be handed a vacancy that
    /// `to` makes while it holds the baton by this lend
    /// ([`Baton::lender_serving_below`]): this thread then runs `serve` with
    /// what the vacancy was made with, holding the baton by it, which ends
    /// the vacancy's strand ([`Baton::give_back`] or [`Baton::end_strand`])
    /// before it returns, and waits again.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn lend_serving(&self, to: thread::ThreadId, lent: L, mut serve: impl FnMut(L)) {
        self.lend_and(to, lent, Some(&mut serve));
    }

    fn lend_and(&self, to: thread::ThreadId, lent: L, mut serve: Option<&mut dyn FnMut(L)>) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread lent a baton it does not hold"
        );
        let number = Self::number(&mut state);
        let mut lend = Lend::new(me, Some(to), lent, number);
        lend.serves_above = serve.is_some();
        state.lends.push(lend);
        self.set_holder(&mut state, Some(to));
        // Not `notify`: the guard stays held to wait below.
        for wake in state.woken(None) {
            wake.notify_one();
        }
        state.awaited.push(Awaiting {
            lender: me,
            number,
            serving: false,
        });
        while state.find(number).is_some() || state.holder != Some(me) {
            if let Some(serve) = serve.as_mut()
                && state.holder == Some(me)
                && let Some(lent) = Self::handed_above(&state, number, me)
            {
                state.set_serving(number, true);
                drop(state);
                serve(lent);
                state = lock(&self.state);
                state.set_serving(number, false);
                continue;
            }
            state = self.await_change(state);
        }
        state.awaited.retain(|awaited| awaited.number != number);
    }

    /// Whether the strand set aside last for `thread` to go on with may be
    /// handed the baton: each lend on it that another thread made for a
    /// callback is the innermost its lender awaits, so that the lend's end
    /// finds the lender there. A lender that serves a vacancy above the lend
    /// does not wait for it, save `returning`, which goes back to do so as it
    /// hands the baton on.
    pub(crate) fn may_go_on(
        &self,
        thread: thread::ThreadId,
        returning: Option<thread::ThreadId>,
    ) -> bool {
        let state = lock(&self.state);
        let Some(strand) = (state.parked.iter())
            .rev()
            .find(|parked| parked.thread == thread)
        else {
            return false;
        };
        (strand.lends.iter())
            .filter(|lend| !lend.vacancy && lend.lender != thread)
            .all(|lend| {
                (state.awaited.iter())
                    .rev()
                    .find(|awaited| awaited.lender == lend.lender)
                    .is_some_and(|awaited| {
                        awaited.number == lend.number
                            && (!awaited.serving || Some(lend.lender) == returning)
                    })
            })
    }

    /// What the vacancy in force was made with, where it is the base of the
    /// strand in force, handed to `me`, and was made directly above the lend
    /// numbered `number`, which tops the strand set aside for the vacancy's
    /// maker to go on with: the vacancy [`Baton::lend_serving`] serves.
    fn handed_above(state: &State<L>, number: u64, me: thread::ThreadId) -> Option<L> {
        let [vacancy] = state.lends.as_slice() else {
            return None;
        };
        let below = (state.parked.iter()).find(|parked| parked.below == Some(vacancy.number))?;
        (vacancy.vacancy
            && vacancy.base
            && !vacancy.claimed
            && vacancy.lendee == Some(me)
            && below.lends.last().is_some_and(|lend| lend.number == number))
        .then_some(vacancy.lent)
    }

    /// The thread whose lend lies directly below the vacancy this thread
    /// holds by its claim, where that lend is to the thread that made the
    /// vacancy and its lender serves a vacancy made above it
    /// ([`Baton::lend_serving`]): the thread to hand the vacancy to, which
    /// waits for that lend's return meanwhile and so costs no thread.
    pub(crate) fn lender_serving_below(&self) -> Option<thread::ThreadId> {
        let me = me().1;
        let state = lock(&self.state);
        let [.., below, vacancy] = state.lends.as_slice() else {
            return None;
        };
        (state.holder == Some(me)
            && vacancy.vacancy
            && vacancy.claimed
            && vacancy.lendee == Some(me)
            && !below.vacancy
            && below.serves_above
            && below.lendee == Some(vacancy.lender))
        .then_some(below.lender)
    }

    /// Lends the baton this thread holds to this thread itself with `lent`,
    /// without waiting: the thread holds it by the lend until it gives it
    /// back ([`Baton::give_back`]), which then runs `on_give_back`, holding
    /// the baton as before, without the baton's lock.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn lend_to_self(&self, lent: L, on_give_back: impl FnOnce() + Send + 'static) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread lent a baton it does not hold"
        );
        let number = Self::number(&mut state);
        let mut lend = Lend::new(me, Some(me), lent, number);
        lend.on_give_back = Some(Box::new(on_give_back));
        state.lends.push(lend);
    }

    /// Blocks until the baton is lent to this thread, and answers what was
    /// lent with it.
    pub(crate) fn await_lend(&self) -> L {
        let me = me().1;
        let mut state = lock(&self.state);
        let mut watch = crate::sync::Watch::new();
        loop {
            if state.holder == Some(me)
                && let Some(lend) = state.lends.last()
                && lend.lendee == Some(me)
            {
                return lend.lent;
            }
            state = self.watch_change(state, &mut watch);
        }
    }

    /// Wakes every thread in [`Baton::await_lend_or_vacancy`] that waits
    /// unless it is closed, and every later one, with [`Awaited::Closed`]: the
    /// state the baton guards is gone, and no holder is left to lend it.
    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        self.notify(state);
    }

    /// What was lent with the baton, where this thread holds it by the
    /// innermost lend.
    pub(crate) fn lent(&self) -> Option<L> {
        let me = me().1;
        let state = lock(&self.state);
        match state.lends.last() {
            Some(lend) if state.holder == Some(me) && lend.lendee == Some(me) => Some(lend.lent),
            _ => None,
        }
    }

    /// Gives the baton lent to this thread back to its lender, and runs what
    /// a lend to itself left to run ([`Baton::lend_to_self`]). A vacancy
    /// handed to this thread that begins its strand ends the strand, and the
    /// one set aside for its maker is in force again, or where its maker has
    /// gone on, the one set aside last, whose thread is handed a turn.
    ///
    /// # Panics
    ///
    /// If the innermost lend is not to this thread.
    pub(crate) fn give_back(&self) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread gave back a baton it does not hold"
        );
        let lend = state
            .lends
            .pop()
            .expect("a thread gave back a baton nobody lent");
        if lend.vacancy {
            state.vacancies.remove(&lend.number);
        }
        assert_eq!(
            lend.lendee,
            Some(me),
            "a thread gave back another thread's lend"
        );
        if lend.base {
            debug_assert!(state.lends.is_empty(), "a strand ended with lends in force");
            let below = (state.parked.iter()).position(|parked| parked.below == Some(lend.number));
            // Once the maker of the vacancy has gone on, only a thread whose
            // job panicked gives the baton back so.
            let at = below
                .or_else(|| {
                    state
                        .parked
                        .iter()
                        .rposition(|parked| parked.below.is_none())
                })
                .expect("a strand is set aside while another is in force");
            let resumed = state.parked.remove(at);
            state.lends = resumed.lends;
            if below.is_none() {
                state.turn = Some(lend.lent);
                self.set_holder(&mut state, Some(resumed.thread));
                self.notify(state);
                return;
            }
        }
        self.set_holder(&mut state, Some(lend.lender));
        self.notify(state);
        if let Some(on_give_back) = lend.on_give_back {
            on_give_back();
        }
    }

    /// Hands the baton this thread holds to `to` with `lent`, which goes on
    /// with a strand set aside, and sets this thread's strand aside until a
    /// thread hands the baton back to it, which this blocks for; answers what
    /// that thread handed it with.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it, or no strand set aside is `to`'s to
    /// go on with.
    pub(crate) fn hand_turn(&self, to: thread::ThreadId, lent: L) -> L {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread handed a turn of a baton it does not hold"
        );
        state.switch_strand(me, to);
        state.turn = Some(lent);
        self.await_turn(state, to)
    }

    /// Hands the baton this thread holds to `to` with `lent`, which holds it
    /// as by a lend and runs on a strand of its own that begins here, and
    /// sets this thread's strand aside as [`Baton::hand_turn`] does.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn start_strand(&self, to: thread::ThreadId, lent: L) -> L {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread began a strand of a baton it does not hold"
        );
        let number = Self::number(&mut state);
        let mut base = Lend::new(me, Some(to), lent, number);
        base.vacancy = true;
        base.base = true;
        let lends = std::mem::replace(&mut state.lends, vec![base]);
        state.parked.push(Parked {
            thread: me,
            below: None,
            lends,
        });
        self.await_turn(state, to)
    }

    /// Hands the baton to `to`, this thread's strand set aside in `state`,
    /// and blocks until a thread hands it a turn: answers what that thread
    /// handed it with.
    fn await_turn(&self, mut state: MutexGuard<'_, State<L>>, to: thread::ThreadId) -> L {
        let me = me().1;
        self.set_holder(&mut state, Some(to));
        self.notify(state);
        let mut state = lock(&self.state);
        let mut watch = crate::sync::Watch::new();
        loop {
            if state.holder == Some(me)
                && let Some(lent) = state.turn.take()
            {
                return lent;
            }
            state = self.watch_change(state, &mut watch);
        }
    }

    /// Ends the strand in force, whose base is the vacancy handed to this
    /// thread and which holds nothing else, and hands the baton to `to` with
    /// `lent`, which goes on with a strand set aside, without waiting.
    ///
    /// # Panics
    ///
    /// If the strand in force is not that vacancy alone, or no strand set
    /// aside is `to`'s to go on with.
    pub(crate) fn end_strand(&self, to: thread::ThreadId, lent: L) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread ended a strand of a baton it does not hold"
        );
        let base = state
            .lends
            .pop()
            .filter(|lend| lend.base && lend.lendee == Some(me))
            .expect("a thread ended a strand it was not handed");
        state.vacancies.remove(&base.number);
        debug_assert!(state.lends.is_empty(), "a strand ended with lends in force");
        // The strand below the vacancy goes on as `to`'s strand set aside,
        // or is `to`'s.
        if let Some(below) =
            (state.parked.iter_mut()).find(|parked| parked.below == Some(base.number))
        {
            below.below = None;
        }
        state.lends = state.take_parked(to);
        state.turn = Some(lent);
        self.set_holder(&mut state, Some(to));
        self.notify(state);
    }

    /// Vacates the baton this thread holds, with `lent`, and answers the
    /// vacancy's number, which [`Baton::take_vacancy`],
    /// [`Baton::reclaim_free`], [`Baton::await_return`] and
    /// [`Baton::try_claim_vacancy`] name it by. Numbers are not reused, so a
    /// later vacancy is not taken for it.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn vacate(&self, lent: L) -> u64 {
        self.vacate_awaiting(lent, false)
    }

    /// [`Baton::vacate`], where, if `awaits_others`,
    /// [`Baton::take_awaiting_others`] answers it until it is taken back.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn vacate_awaiting(&self, lent: L, awaits_others: bool) -> u64 {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread vacated a baton it does not hold"
        );
        let number = Self::number(&mut state);
        let mut vacancy = Lend::new(me, None, lent, number);
        state.vacancies.insert(number);
        vacancy.vacancy = true;
        vacancy.awaits_others = awaits_others;
        state.lends.push(vacancy);
        self.set_holder(&mut state, None);
        self.notify(state);
        number
    }

    /// The number of each vacancy still on a strand that was made to await
    /// other activities ([`Baton::vacate_awaiting`]) and that no thread
    /// serves; each is answered once.
    pub(crate) fn take_awaiting_others(&self) -> Vec<u64> {
        let mut state = lock(&self.state);
        let State { lends, parked, .. } = &mut *state;
        let mut awaiting = Vec::new();
        for lend in lends
            .iter_mut()
            .chain(parked.iter_mut().flat_map(|parked| parked.lends.iter_mut()))
        {
            if lend.awaits_others && !lend.served() {
                lend.awaits_others = false;
                awaiting.push(lend.number);
            }
        }
        awaiting
    }

    /// Claims the vacancy numbered `number` where it is still free and
    /// innermost, without waiting, as [`Baton::await_lend_or_vacancy`]
    /// claims one. [`LateClaim::Busy`] where it is still on a strand but not
    /// free now, and not handed to a thread that serves it: its vacating
    /// thread took it back for a callback, a lend stands above it, its strand
    /// is set aside, or a recall's claim holds it, any of which may free it
    /// again. The vacancy then keeps `on_free`, in place of any it kept, and
    /// the thread that frees it next runs it ([`Baton::free_vacancy`]); one
    /// taken back for good or handed on drops it.
    pub(crate) fn try_claim_vacancy(
        &self,
        number: u64,
        on_free: impl FnOnce() + Send + 'static,
    ) -> LateClaim<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        let Some((lend, in_force)) = state.find(number) else {
            return LateClaim::Gone;
        };
        if lend.served() {
            return LateClaim::Gone;
        }
        let innermost = in_force && state.lends.last().is_some_and(|last| last.number == number);
        if state.holder.is_some() || !innermost || !lend.free() {
            if let Some(lend) = state.find_mut(number) {
                lend.on_free = Some(Box::new(on_free));
            }
            #[cfg(all(test, not(loom)))]
            self.busy.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return LateClaim::Busy;
        }
        let Some(lend) = state.lends.last_mut() else {
            unreachable!("the innermost vacancy was found above");
        };
        lend.lendee = Some(me);
        lend.claimed = true;
        let lent = lend.lent;
        self.set_holder(&mut state, Some(me));
        LateClaim::Claimed(lent)
    }

    /// Takes the vacancy numbered `number` back for this thread, which
    /// vacated it, where it is free and innermost, until
    /// [`Baton::give_back_or_free`]: [`Took::Back`]. While a thread holds the
    /// vacancy by its claim, it first blocks until that thread hands it on
    /// or frees it; where that thread has lent the baton on from it, as to
    /// itself for its own callback ([`Baton::lend_to_self`]), and a vacancy
    /// made above that lend is free and innermost meanwhile, this thread
    /// claims that one instead ([`Took::Above`]), as a callback takes a free
    /// baton: the thread that made it may be waiting at native level for
    /// this thread's callback. [`Took::Recall`] where the claimer has handed a
    /// vacancy made above that lend on, so its server's strand is in force and
    /// the claimed vacancy waits in a strand set aside. [`Took::Served`] where
    /// a thread holds the baton otherwise, by the vacancy handed to it or by a
    /// lend above it that the vacancy's server made.
    pub(crate) fn take_vacancy(&self, number: u64) -> Took<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if self.take_vacancy_locked(&mut state, number, me) {
                return Took::Back;
            }
            let Some((vacancy, in_force)) = state.find(number) else {
                return Took::Served;
            };
            if !vacancy.claimed {
                return Took::Served;
            }
            if !in_force {
                return Took::Recall;
            }
            if let Some(lent) = self.claim_above_locked(&mut state, me) {
                return Took::Above(lent);
            }
            // A claimer hands the vacancy on or frees it, at the latest once
            // the callback it serves in it has returned
            // ([`crate::island::wait_served`]), whatever this thread does.
            state = self.await_change(state);
        }
    }

    /// Waits, after [`Took::Recall`] and the recall it posted, until the baton
    /// is lent to this thread, or this thread can take its vacancy back or
    /// claim the free vacancy innermost above it, as [`Baton::take_vacancy`]
    /// does. A recall served before the vacancy came back is answered by the
    /// lend; the caller withdraws a recall that the other two leave posted.
    pub(crate) fn await_lend_or_back(&self, number: u64) -> Recalled<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if state.holder == Some(me)
                && let Some(lend) = state.lends.last()
                && lend.lendee == Some(me)
            {
                return Recalled::Lent(lend.lent);
            }
            if self.take_vacancy_locked(&mut state, number, me) {
                return Recalled::Back;
            }
            if state
                .find(number)
                .is_some_and(|(vacancy, in_force)| vacancy.claimed && in_force)
                && let Some(lent) = self.claim_above_locked(&mut state, me)
            {
                return Recalled::Above(lent);
            }
            state = self.await_change(state);
        }
    }

    /// Claims the free vacancy innermost above a claimed one in force, where
    /// the baton is free: a claimed vacancy is not free, so a free one
    /// innermost lies above it, made under a lend the claimer made from it.
    fn claim_above_locked(&self, state: &mut State<L>, me: thread::ThreadId) -> Option<L> {
        if state.holder.is_some() {
            return None;
        }
        let above = state.lends.last_mut().filter(|above| above.free())?;
        above.lendee = Some(me);
        above.claimed = true;
        let lent = above.lent;
        self.set_holder(state, Some(me));
        Some(lent)
    }

    fn take_vacancy_locked(&self, state: &mut State<L>, number: u64, me: thread::ThreadId) -> bool {
        if state.holder.is_some() {
            return false;
        }
        let Some(lend) = state.lends.last_mut() else {
            return false;
        };
        if lend.number != number || !lend.free() || lend.lender != me {
            return false;
        }
        lend.lendee = Some(me);
        self.set_holder(state, Some(me));
        true
    }

    /// Gives up what this thread holds by its innermost lend: a vacancy it
    /// vacated and took back is freed again, any other lend goes back to its
    /// lender.
    ///
    /// # Panics
    ///
    /// As [`Baton::give_back`].
    pub(crate) fn give_back_or_free(&self) {
        let me = me().1;
        let own = lock(&self.state)
            .lends
            .last()
            .is_some_and(|lend| lend.vacancy && lend.lender == me && lend.lendee == Some(me));
        if own {
            self.free_vacancy();
        } else {
            self.give_back();
        }
    }

    /// Frees the vacancy this thread holds by a claim or a take, for the
    /// next thread to take or claim, and then, without the baton's lock, runs
    /// what a late claim that found it busy left for it.
    ///
    /// # Panics
    ///
    /// If this thread holds no vacancy.
    pub(crate) fn free_vacancy(&self) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread freed a baton it does not hold"
        );
        let lend = state
            .lends
            .last_mut()
            .filter(|lend| lend.vacancy && lend.lendee == Some(me))
            .expect("a thread freed a vacancy it does not hold");
        lend.lendee = None;
        lend.claimed = false;
        let on_free = lend.on_free.take();
        self.set_holder(&mut state, None);
        self.notify(state);
        if let Some(on_free) = on_free {
            on_free();
        }
    }

    /// Hands the vacancy this thread claimed to `to`, which holds the baton
    /// by it as by a lend, and gives it back to the vacating thread. The
    /// vacancy begins a strand of its own, and the lends below it are set
    /// aside as the strand the vacating thread goes on with.
    ///
    /// # Panics
    ///
    /// If this thread holds no vacancy.
    pub(crate) fn hand_vacancy(&self, to: thread::ThreadId) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread handed a baton it does not hold"
        );
        let mut vacancy = state
            .lends
            .pop()
            .filter(|lend| lend.vacancy && lend.lendee == Some(me))
            .expect("a thread handed a vacancy it does not hold");
        vacancy.lendee = Some(to);
        vacancy.claimed = false;
        vacancy.base = true;
        let below = std::mem::replace(&mut state.lends, vec![vacancy]);
        let (lender, number) = (state.lends[0].lender, state.lends[0].number);
        state.parked.push(Parked {
            thread: lender,
            below: Some(number),
            lends: below,
        });
        self.set_holder(&mut state, Some(to));
        // The vacating thread may wait for the claim to end
        // ([`Baton::take_vacancy`]).
        self.notify_and(state, Some(lender));
    }

    /// Blocks until the baton is lent to this thread, or, where `claim`, a
    /// free vacancy is innermost, which this thread then claims, or, where
    /// `unless_closed`, the baton is closed ([`Baton::close`]) with neither,
    /// so that what this thread waits for will never come.
    pub(crate) fn await_lend_or_vacancy(&self, claim: bool, unless_closed: bool) -> Awaited<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if state.holder == Some(me)
                && let Some(lend) = state.lends.last()
                && lend.lendee == Some(me)
            {
                return Awaited::Lent(lend.lent);
            }
            if claim
                && state.holder.is_none()
                && let Some(lend) = state.lends.last_mut()
                && lend.free()
            {
                lend.lendee = Some(me);
                lend.claimed = true;
                let lent = lend.lent;
                self.set_holder(&mut state, Some(me));
                return Awaited::Vacancy(lent);
            }
            if unless_closed && state.closed {
                return Awaited::Closed;
            }
            state = self.await_change(state);
        }
    }

    /// Takes back the vacancy numbered `number`, which this thread vacated,
    /// where it is free: whether it did. This thread then holds the baton as
    /// before [`Baton::vacate`].
    pub(crate) fn reclaim_free(&self, number: u64) -> bool {
        let me = me().1;
        let mut state = lock(&self.state);
        self.reclaim_locked(&mut state, number, me)
    }

    /// Blocks until the vacancy numbered `number`, which this thread vacated,
    /// is given back by the thread it was handed to, or is free and taken
    /// back, or until the thread serving it hands this thread a turn
    /// ([`Returned::Turn`]), or ends its strand handing the baton to this
    /// thread ([`Baton::end_strand`]), which is [`Returned::Back`].
    pub(crate) fn await_return(&self, number: u64) -> Returned<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if state.holder == Some(me) {
                let lent = state.turn.take();
                return match (state.find(number), lent) {
                    (Some(_), Some(lent)) => Returned::Turn(lent),
                    _ => Returned::Back,
                };
            }
            if self.reclaim_locked(&mut state, number, me) {
                return Returned::Back;
            }
            state = self.await_change(state);
        }
    }

    fn reclaim_locked(&self, state: &mut State<L>, number: u64, me: thread::ThreadId) -> bool {
        let free = state.holder.is_none()
            && state
                .lends
                .last()
                .is_some_and(|lend| lend.number == number && lend.free() && lend.lender == me);
        if free {
            state.lends.pop();
            state.vacancies.remove(&number);
            self.set_holder(state, Some(me));
        }
        free
    }

    /// Whether the vacancy numbered `number` is still on a strand.
    #[cfg(test)]
    pub(crate) fn has_vacancy(&self, number: u64) -> bool {
        lock(&self.state).vacancies.contains(&number)
    }

    /// `keep` run with whether a vacancy numbered so is still on a strand,
    /// under one lock of the baton.
    pub(crate) fn with_vacancies<R>(&self, keep: impl FnOnce(&dyn Fn(u64) -> bool) -> R) -> R {
        let state = lock(&self.state);
        keep(&|number| state.vacancies.contains(&number))
    }

    /// What was lent with the baton, where this thread holds it by a lend
    /// above the vacancy numbered `number` on the strand in force.
    pub(crate) fn lent_above(&self, number: u64) -> Option<L> {
        let me = me().1;
        let state = lock(&self.state);
        let at = state.lends.iter().position(|lend| lend.number == number)?;
        match state.lends.last() {
            Some(lend)
                if state.lends.len() > at + 1
                    && state.holder == Some(me)
                    && lend.lendee == Some(me) =>
            {
                Some(lend.lent)
            }
            _ => None,
        }
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::{Awaited, Baton, LateClaim, Recalled, Returned, Took};

    /// A late claim takes only the vacancy it names: one taken back and made
    /// again is a new vacancy, which a claim naming the old
    /// one leaves alone, and a claim naming the new one takes it.
    #[test]
    fn a_late_claim_takes_only_the_vacancy_it_names() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let old = baton.vacate(1);
        assert!(baton.reclaim_free(old));
        let new = baton.vacate(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(baton.try_claim_vacancy(old, || ()), LateClaim::Gone);
                assert_eq!(baton.try_claim_vacancy(new, || ()), LateClaim::Claimed(2));
                baton.free_vacancy();
            });
        });
        assert!(baton.reclaim_free(new));
        baton.release();
    }

    /// A late claim finds the vacancy busy while its vacating thread has
    /// taken it back for a callback, leaves what it passed for the callback's
    /// end to run, and claims it once the callback has freed it again; once
    /// taken back for good it is gone.
    #[test]
    fn a_late_claim_finds_a_vacancy_taken_back_for_a_callback_busy() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let number = baton.vacate(1);
        assert_eq!(baton.take_vacancy(number), Took::Back);
        let (freed, ran) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let freed = freed.clone();
                let on_free = move || freed.send(()).expect("the test waits for the run");
                assert_eq!(baton.try_claim_vacancy(number, on_free), LateClaim::Busy);
            });
        });
        assert!(ran.try_recv().is_err(), "ran while the vacancy was busy");
        baton.give_back_or_free();
        assert!(ran.try_recv().is_ok(), "the callback's end did not run it");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(
                    baton.try_claim_vacancy(number, || ()),
                    LateClaim::Claimed(1)
                );
                baton.free_vacancy();
            });
        });
        assert!(baton.reclaim_free(number));
        std::thread::scope(|scope| {
            scope.spawn(|| assert_eq!(baton.try_claim_vacancy(number, || ()), LateClaim::Gone));
        });
        baton.release();
    }

    /// A thread that claimed the vacancy and lent the baton to itself, as one
    /// that finds no pool thread serves its own callback in it, holds the
    /// vacancy until it gives that lend back: the give-back runs what the
    /// lend left, with the baton held, and only once that has freed the
    /// vacancy does the vacating thread, taking it back meanwhile for a
    /// callback of its own, get it.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the lend is held while the vacating thread comes to wait it out"
    )]
    fn a_vacating_thread_waits_out_a_claimer_serving_itself() {
        let baton = std::sync::Arc::new(Baton::<u8>::new());
        let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (claimed, seen) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                let (hook_baton, hook_ended) =
                    (std::sync::Arc::clone(&baton), std::sync::Arc::clone(&ended));
                baton.lend_to_self(2, move || {
                    assert!(hook_baton.held_here());
                    assert_eq!(hook_baton.lent(), Some(1));
                    hook_ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    hook_baton.free_vacancy();
                });
                assert_eq!(baton.lent(), Some(2));
                claimed.send(()).expect("the test waits for the claim");
                std::thread::sleep(std::time::Duration::from_millis(50));
                baton.give_back();
                assert!(!baton.held_here());
            });
            seen.recv().expect("the claimer lends to itself");
            assert_eq!(baton.take_vacancy(vacancy), Took::Back);
            assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
            baton.give_back_or_free();
        });
        assert!(baton.reclaim_free(vacancy));
        baton.release();
    }

    /// Where a claimer serving itself has vacated the baton again above its
    /// lend to itself, as its callback's own native call does, the vacating
    /// thread's take claims that vacancy rather than waiting the claimer out,
    /// and the claimer's call takes it back once the take frees it.
    #[test]
    fn a_vacating_thread_claims_a_vacancy_above_a_claimer_serving_itself() {
        let baton = std::sync::Arc::new(Baton::<u8>::new());
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (vacated, seen) = std::sync::mpsc::channel();
        let (claimed, taken) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let baton = &baton;
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                let hook_baton = std::sync::Arc::clone(baton);
                baton.lend_to_self(2, move || hook_baton.free_vacancy());
                let above = baton.vacate(3);
                vacated.send(()).expect("the test waits for the vacancy");
                // Bounded, so that a take that waits the claimer out instead
                // fails below rather than hanging.
                let _ = taken.recv_timeout(std::time::Duration::from_secs(5));
                assert_eq!(baton.await_return(above), Returned::Back);
                assert_eq!(baton.lent(), Some(2));
                baton.give_back();
            });
            seen.recv().expect("the claimer vacates above its lend");
            assert_eq!(baton.take_vacancy(vacancy), Took::Above(3));
            assert!(baton.held_here());
            claimed.send(()).expect("the claimer waits for the take");
            baton.free_vacancy();
        });
        assert!(baton.reclaim_free(vacancy));
        baton.release();
    }

    /// Where the vacancy made above a claimer serving itself was handed on,
    /// so that the claimed vacancy's strand is set aside, the vacating
    /// thread's take does not claim that vacancy, though it is free and
    /// innermost on the strand in force: it is not above the claimed one.
    /// The take answers [`Took::Recall`], and the wait that follows, with no
    /// holder serving the recall, lasts until the strand set aside is in force
    /// again and the claimer's lend to itself frees the claimed vacancy.
    ///
    /// The claimer and the server are not scoped, so that a take that answers
    /// [`Took::Above`] fails the test rather than leaving it hanging on them.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the handed vacancy stays held while the vacating thread comes to wait"
    )]
    fn a_vacating_thread_does_not_claim_a_vacancy_on_another_strand() {
        let baton = std::sync::Arc::new(Baton::<u8>::new());
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (vacated, seen) = std::sync::mpsc::channel();
        let (resume, resumed) = std::sync::mpsc::channel::<()>();
        let (handed, held) = std::sync::mpsc::channel();
        let (taken, take_seen) = std::sync::mpsc::channel::<()>();
        let claimer = std::thread::spawn({
            let baton = std::sync::Arc::clone(&baton);
            move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                let hook_baton = std::sync::Arc::clone(&baton);
                baton.lend_to_self(2, move || hook_baton.free_vacancy());
                let above = baton.vacate(3);
                vacated.send(()).expect("the test hands the vacancy on");
                // Not waiting on the baton meanwhile, so as not to take the
                // vacancy back once its server frees it.
                resumed.recv().expect("the server gives the vacancy back");
                assert_eq!(baton.await_return(above), Returned::Back);
                assert_eq!(baton.lent(), Some(2));
                baton.give_back();
            }
        });
        seen.recv().expect("the claimer vacates above its lend");
        let server = std::thread::spawn({
            let baton = std::sync::Arc::clone(&baton);
            move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(false, false),
                    Awaited::Lent(3)
                ));
                handed.send(()).expect("the test takes meanwhile");
                // Freed only once the take has answered, so that it finds the
                // claimed vacancy out of force whatever the timing.
                take_seen.recv().expect("the test has taken");
                baton.free_vacancy();
                // Left free while the take, woken by the free, looks at it.
                std::thread::sleep(std::time::Duration::from_millis(50));
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(3)
                ));
                baton.give_back();
                resume.send(()).expect("the claimer waits for its strand");
            }
        });
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(3)
                ));
                baton.hand_vacancy(server.thread().id());
            });
        });
        held.recv().expect("the server holds the handed vacancy");
        assert_eq!(baton.take_vacancy(vacancy), Took::Recall);
        taken.send(()).expect("the server frees the handed vacancy");
        assert_eq!(baton.await_lend_or_back(vacancy), Recalled::Back);
        server.join().expect("the server ends");
        claimer.join().expect("the claimer ends");
        baton.give_back_or_free();
        assert!(baton.reclaim_free(vacancy));
        baton.release();
    }

    /// A vacancy made by a callback that a claimer serves in its claimed
    /// vacancy by lending the baton to itself is not handed back to that
    /// claimer ([`Baton::lender_serving_below`]): it waits for no lend, so it
    /// is left to a pool thread.
    #[test]
    fn a_vacancy_above_a_lend_to_self_has_no_lender_serving_below() {
        let owned = std::sync::Arc::new(Baton::<u8>::new());
        let baton = &owned;
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (nested, vacated) = std::sync::mpsc::channel();
        let (answered, answer) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                let hook_baton = std::sync::Arc::clone(baton);
                baton.lend_to_self(2, move || hook_baton.free_vacancy());
                let vacancy = baton.vacate(3);
                nested.send(()).expect("the test claims the nested vacancy");
                answer.recv().expect("the nested claim is freed");
                assert_eq!(baton.await_return(vacancy), Returned::Back);
                baton.give_back();
            });
            vacated.recv().expect("the claimer vacates above its lend");
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(3)
                ));
                let below = baton.lender_serving_below();
                baton.free_vacancy();
                answered.send(()).expect("the claimer waits");
                assert_eq!(below, None);
            });
        });
        assert_eq!(baton.await_return(vacancy), Returned::Back);
        assert!(baton.held_here());
        baton.release();
    }

    /// A thread claims the vacancy and frees it again, as one that finds no
    /// pool thread to hand it to does: the vacating thread, taking it back
    /// meanwhile, waits out the claim and then takes it.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the claim is held while the vacating thread comes to wait it out"
    )]
    fn a_vacating_thread_takes_back_a_vacancy_a_claim_freed() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (claimed, seen) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                claimed.send(()).expect("the test waits for the claim");
                std::thread::sleep(std::time::Duration::from_millis(50));
                baton.free_vacancy();
            });
            seen.recv().expect("the claimer claims");
            assert_eq!(
                baton.take_vacancy(vacancy),
                Took::Back,
                "the vacancy was not taken back"
            );
            assert!(baton.held_here());
            baton.give_back_or_free();
        });
        assert!(baton.reclaim_free(vacancy));
        baton.release();
    }

    /// A thread claims the vacancy and hands it to a third: the vacating
    /// thread does not take it back, and recalls it from that thread instead.
    #[test]
    fn a_vacating_thread_does_not_take_back_a_vacancy_handed_on() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let vacancy = baton.vacate(1);
        let (handed, seen) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                assert_eq!(baton.await_lend(), 1);
                handed.send(()).expect("the test waits for the hand");
            });
            let to = server.thread().id();
            let claimer = &baton;
            scope.spawn(move || {
                assert!(matches!(
                    claimer.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                claimer.hand_vacancy(to);
            });
            seen.recv().expect("the server is handed the vacancy");
            assert_eq!(
                baton.take_vacancy(vacancy),
                Took::Served,
                "a served vacancy was taken back"
            );
        });
    }

    /// A thread serving a vacancy hands the vacating thread a turn once its
    /// call has returned: the vacating thread goes on with its own strand,
    /// vacating and taking back on it, while the vacancy stays the base of
    /// the server's strand, set aside. Handed the baton back, the server
    /// holds it by the vacancy again, and ending its strand hands the baton
    /// to the vacating thread for good.
    #[test]
    fn a_turn_lets_a_vacating_thread_go_on_while_its_vacancy_is_served() {
        let owned = Baton::<u8>::new();
        let baton = &owned;
        baton.acquire();
        let main = std::thread::current().id();
        let vacancy = baton.vacate(1);
        let (returned, seen) = std::sync::mpsc::channel();
        let (handed, served) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let server = scope.spawn(move || {
                assert_eq!(baton.await_lend(), 1);
                handed.send(()).expect("the vacating thread waits");
                seen.recv().expect("the vacated call returns");
                assert_eq!(baton.hand_turn(main, 7), 8);
                assert!(baton.held_here());
                assert_eq!(baton.lent(), Some(1));
                baton.end_strand(main, 9);
                assert!(!baton.held_here());
            });
            let to = server.thread().id();
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                baton.hand_vacancy(to);
            });
            served.recv().expect("the vacancy is handed on");
            assert!(!baton.reclaim_free(vacancy));
            returned.send(()).expect("the server waits for the return");
            assert_eq!(baton.await_return(vacancy), Returned::Turn(7));
            assert!(baton.held_here());
            assert_eq!(baton.lent(), None);
            assert!(baton.has_vacancy(vacancy));
            let again = baton.vacate(2);
            assert!(baton.reclaim_free(again));
            assert_eq!(baton.hand_turn(to, 8), 9);
            assert!(baton.held_here());
            assert!(!baton.has_vacancy(vacancy));
        });
        baton.release();
    }

    /// A thread that gives the baton back by the vacancy it serves, once the
    /// vacating thread has gone on past its call and handed it a turn, hands
    /// that thread the baton: its strand is the one set aside last, though
    /// not below the vacancy any longer.
    #[test]
    fn a_served_vacancy_given_back_after_its_maker_went_on_hands_the_maker_the_baton() {
        let owned = Baton::<u8>::new();
        let baton = &owned;
        baton.acquire();
        let main = std::thread::current().id();
        let vacancy = baton.vacate(1);
        let (handed, served) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let server = scope.spawn(move || {
                assert_eq!(baton.await_lend(), 1);
                handed.send(()).expect("the vacating thread waits");
                assert_eq!(baton.hand_turn(main, 7), 8);
                baton.give_back();
                assert!(!baton.held_here());
            });
            let to = server.thread().id();
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                baton.hand_vacancy(to);
            });
            served.recv().expect("the vacancy is handed on");
            assert_eq!(baton.await_return(vacancy), Returned::Turn(7));
            assert_eq!(baton.hand_turn(to, 8), 1);
            assert!(baton.held_here());
            assert_eq!(baton.lent(), None);
            assert!(!baton.has_vacancy(vacancy));
        });
        baton.release();
    }

    /// A callback's thread vacates the baton above the lend it holds it by,
    /// and its lender serves the vacancy: the callback's strand may not go on
    /// meanwhile, as the lender would not be waiting where its lend ends,
    /// until the lender goes back to that wait as it hands the baton on.
    #[test]
    fn a_callbacks_strand_may_not_go_on_while_its_lender_serves_above_it() {
        let owned = Baton::<u8>::new();
        let baton = &owned;
        baton.acquire();
        let main = std::thread::current().id();
        let (vacated, open) = std::sync::mpsc::channel();
        let (claimed, held) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let callback = scope.spawn(move || {
                assert_eq!(baton.await_lend(), 1);
                let vacancy = baton.vacate(2);
                vacated.send(()).expect("the claimer waits");
                held.recv().expect("the vacancy is claimed");
                assert_eq!(baton.await_return(vacancy), Returned::Back);
                baton.give_back();
            });
            let callback = callback.thread().id();
            scope.spawn(move || {
                open.recv().expect("the callback vacates");
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(2)
                ));
                claimed.send(()).expect("the callback waits");
                assert_eq!(baton.lender_serving_below(), Some(main));
                baton.hand_vacancy(main);
            });
            let mut served = Vec::new();
            baton.lend_serving(callback, 1, |lent| {
                served.push((
                    lent,
                    baton.may_go_on(callback, None),
                    baton.may_go_on(callback, Some(main)),
                ));
                baton.give_back();
            });
            assert_eq!(served, [(2, false, true)]);
        });
        assert!(baton.held_here());
        baton.release();
    }

    /// A thread whose strand two handed vacancies set aside, one of its call
    /// and one of a callback of that call lent the baton above the first, goes
    /// on with the strand the vacancy given back set aside: the second's
    /// give-back has it hold the baton by the callback's lend again.
    #[test]
    fn a_vacancy_given_back_brings_back_the_strand_it_set_aside() {
        let owned = Baton::<u8>::new();
        let baton = &owned;
        baton.acquire();
        let main = std::thread::current().id();
        let vacancy = baton.vacate(1);
        let (nested, made) = std::sync::mpsc::channel();
        let (inner_handed, inner_served) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let server = scope.spawn(move || {
                assert_eq!(baton.await_lend(), 1);
                // The vacating thread's callback.
                baton.lend(main, 2);
                baton.give_back();
            });
            let to = server.thread().id();
            let inner_server = scope.spawn(move || {
                assert_eq!(baton.await_lend(), 3);
                inner_handed.send(()).expect("the callback waits");
                baton.give_back();
            });
            let inner = inner_server.thread().id();
            scope.spawn(move || {
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(1)
                ));
                baton.hand_vacancy(to);
                made.recv().expect("the callback vacates");
                assert!(matches!(
                    baton.await_lend_or_vacancy(true, false),
                    Awaited::Vacancy(3)
                ));
                baton.hand_vacancy(inner);
            });
            assert_eq!(baton.await_lend(), 2);
            let callback = baton.vacate(3);
            nested.send(()).expect("the claimer waits");
            inner_served.recv().expect("the inner vacancy is handed on");
            assert_eq!(baton.await_return(callback), Returned::Back);
            assert_eq!(baton.lent(), Some(2));
            baton.give_back();
            assert_eq!(baton.await_return(vacancy), Returned::Back);
        });
        assert!(baton.held_here());
        baton.release();
    }

    /// A thread that holds the baton releases it from a thread-local
    /// destructor, as where an interpreter a thread-local owns is dropped as
    /// its thread exits: the key `held_here` and `release` read is still
    /// there, and the baton is free afterwards.
    #[test]
    fn a_thread_releases_the_baton_as_it_exits() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        static RELEASED: AtomicBool = AtomicBool::new(false);
        struct OnExit(Option<Arc<Baton<u8>>>);
        impl Drop for OnExit {
            fn drop(&mut self) {
                if let Some(baton) = self.0.take() {
                    assert!(baton.held_here());
                    baton.release();
                    assert!(!baton.held_here());
                    RELEASED.store(true, Ordering::Relaxed);
                }
            }
        }
        std::thread_local! {
            static ON_EXIT: std::cell::RefCell<OnExit> =
                const { std::cell::RefCell::new(OnExit(None)) };
        }
        let baton = Arc::new(Baton::<u8>::new());
        let exiting = Arc::clone(&baton);
        std::thread::spawn(move || {
            ON_EXIT.with(|on_exit| on_exit.borrow_mut().0 = Some(Arc::clone(&exiting)));
            exiting.acquire();
        })
        .join()
        .expect("the exiting thread");
        assert!(
            RELEASED.load(Ordering::Relaxed),
            "the destructor did not run"
        );
        baton.acquire();
        assert!(baton.held_here());
        baton.release();
    }
}

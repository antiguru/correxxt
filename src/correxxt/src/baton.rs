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

use crate::sync::{AtomicU64, Condvar, Mutex, MutexGuard, Ordering, lock, thread, wait};

pub(crate) struct Baton<L: Copy> {
    state: Mutex<State<L>>,
    /// Notified at each change of holder, where a thread waits on it.
    changed: Condvar,
    /// The key ([`me`]) of the thread holding it, or `0` while it is free, or
    /// held by a thread another thread handed it to (a lend, a give-back or a
    /// handed vacancy) that has not yet asked [`Baton::held_here`] since. A
    /// thread that takes it itself writes its own key. It is written under `state`'s lock at each change of
    /// holder, and never names a thread that does not hold it.
    held_by: AtomicU64,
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
    /// The lends in force, innermost last.
    lends: Vec<Lend<L>>,
    /// Nothing will lend it again ([`Baton::close`]).
    closed: bool,
    /// How many threads wait on `changed`.
    waiting: usize,
    /// How many vacancies were made, which numbers each.
    vacated: u64,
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
    /// The vacancy's number ([`Baton::vacate_numbered`]), `0` for a lend.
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

impl<L> Lend<L> {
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

impl<L: Copy> Baton<L> {
    /// A free baton.
    pub(crate) fn new() -> Baton<L> {
        Baton {
            state: Mutex::new(State {
                holder: None,
                lends: Vec::new(),
                closed: false,
                waiting: 0,
                vacated: 0,
            }),
            changed: Condvar::new(),
            held_by: AtomicU64::new(0),
            #[cfg(all(test, not(loom)))]
            takes: std::sync::atomic::AtomicU64::new(0),
            #[cfg(all(test, not(loom)))]
            busy: std::sync::atomic::AtomicU64::new(0),
        }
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

    /// Waits on `changed` until a change of holder, giving up `state`
    /// meanwhile.
    fn await_change<'a>(&self, mut state: MutexGuard<'a, State<L>>) -> MutexGuard<'a, State<L>> {
        state.waiting += 1;
        let mut state = wait(&self.changed, state);
        state.waiting -= 1;
        state
    }

    /// Wakes every thread waiting on `changed`, once `state`, which a change
    /// was made under, is unlocked. A thread counted in `waiting` is between
    /// its count and its wake, and one not counted takes the lock after the
    /// change and reads it before it waits, so where none is counted the
    /// notify would wake nobody and is skipped.
    fn notify(&self, state: MutexGuard<'_, State<L>>) {
        let waiting = state.waiting > 0;
        drop(state);
        if waiting {
            self.changed.notify_all();
        }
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
    /// what the vacancy was made with, holding the baton by it, gives it back
    /// to `to` once `serve` returns, and waits again.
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
        let depth = state.lends.len();
        state.lends.push(Lend {
            lender: me,
            lendee: Some(to),
            lent,
            vacancy: false,
            claimed: false,
            number: 0,
            awaits_others: false,
            on_free: None,
            serves_above: serve.is_some(),
            on_give_back: None,
        });
        self.set_holder(&mut state, Some(to));
        // Not `notify`: the guard stays held to wait below.
        if state.waiting > 0 {
            self.changed.notify_all();
        }
        while state.lends.len() > depth || state.holder != Some(me) {
            if let Some(serve) = serve.as_mut()
                && state.holder == Some(me)
                && state.lends.len() == depth + 2
                && let Some(vacancy) = state.lends.last()
                && vacancy.vacancy
                && !vacancy.claimed
                && vacancy.lendee == Some(me)
            {
                let lent = vacancy.lent;
                drop(state);
                serve(lent);
                self.give_back();
                state = lock(&self.state);
                continue;
            }
            state = self.await_change(state);
        }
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
        state.lends.push(Lend {
            lender: me,
            lendee: Some(me),
            lent,
            vacancy: false,
            claimed: false,
            number: 0,
            awaits_others: false,
            on_free: None,
            serves_above: false,
            on_give_back: Some(Box::new(on_give_back)),
        });
    }

    /// Blocks until the baton is lent to this thread, and answers what was
    /// lent with it.
    pub(crate) fn await_lend(&self) -> L {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if state.holder == Some(me)
                && let Some(lend) = state.lends.last()
                && lend.lendee == Some(me)
            {
                return lend.lent;
            }
            state = self.await_change(state);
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
    /// a lend to itself left to run ([`Baton::lend_to_self`]).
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
        assert_eq!(
            lend.lendee,
            Some(me),
            "a thread gave back another thread's lend"
        );
        self.set_holder(&mut state, Some(lend.lender));
        self.notify(state);
        if let Some(on_give_back) = lend.on_give_back {
            on_give_back();
        }
    }

    /// Vacates the baton this thread holds, with `lent`, and answers the
    /// vacancy's depth, which
    /// [`Baton::take_vacancy`], [`Baton::reclaim_free`] and
    /// [`Baton::await_return`] name it by.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn vacate(&self, lent: L) -> usize {
        self.vacate_numbered(lent, false).0
    }

    /// [`Baton::vacate`], answering the vacancy's number besides its depth,
    /// which [`Baton::try_claim_vacancy`] names it by. Numbers are not
    /// reused, so a later vacancy at the same depth is not taken for it.
    /// Where `awaits_others`, [`Baton::take_awaiting_others`] answers it
    /// until it is taken back.
    ///
    /// # Panics
    ///
    /// If this thread does not hold it.
    pub(crate) fn vacate_numbered(&self, lent: L, awaits_others: bool) -> (usize, u64) {
        let me = me().1;
        let mut state = lock(&self.state);
        assert_eq!(
            state.holder,
            Some(me),
            "a thread vacated a baton it does not hold"
        );
        let depth = state.lends.len();
        state.vacated += 1;
        let number = state.vacated;
        state.lends.push(Lend {
            lender: me,
            lendee: None,
            lent,
            vacancy: true,
            claimed: false,
            number,
            awaits_others,
            on_free: None,
            serves_above: false,
            on_give_back: None,
        });
        self.set_holder(&mut state, None);
        self.notify(state);
        (depth, number)
    }

    /// The depth and number of each vacancy still on the stack that was made
    /// to await other activities ([`Baton::vacate_numbered`]) and that no
    /// thread serves, outermost first; each is answered once.
    pub(crate) fn take_awaiting_others(&self) -> Vec<(usize, u64)> {
        let mut state = lock(&self.state);
        let mut awaiting = Vec::new();
        for (depth, lend) in state.lends.iter_mut().enumerate() {
            if lend.awaits_others && !lend.served() {
                lend.awaits_others = false;
                awaiting.push((depth, lend.number));
            }
        }
        awaiting
    }

    /// Claims the vacancy at `depth` numbered `number` where it is still
    /// free and innermost, without waiting, as [`Baton::await_lend_or_vacancy`]
    /// claims one. [`LateClaim::Busy`] where it is still on the stack but not
    /// free now, and not handed to a thread that serves it: its vacating
    /// thread took it back for a callback, a lend stands above it, or a
    /// recall's claim holds it, any of which may free it again. The vacancy
    /// then keeps `on_free`, in place of any it kept, and the thread that
    /// frees it next runs it ([`Baton::free_vacancy`]); one taken back for
    /// good or handed on drops it.
    pub(crate) fn try_claim_vacancy(
        &self,
        depth: usize,
        number: u64,
        on_free: impl FnOnce() + Send + 'static,
    ) -> LateClaim<L> {
        let me = me().1;
        let mut state = lock(&self.state);
        let Some(lend) = state.lends.get(depth).filter(|lend| lend.number == number) else {
            return LateClaim::Gone;
        };
        if lend.served() {
            return LateClaim::Gone;
        }
        if state.holder.is_some() || state.lends.len() != depth + 1 || !lend.free() {
            state.lends[depth].on_free = Some(Box::new(on_free));
            #[cfg(all(test, not(loom)))]
            self.busy.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return LateClaim::Busy;
        }
        let lend = &mut state.lends[depth];
        lend.lendee = Some(me);
        lend.claimed = true;
        let lent = lend.lent;
        self.set_holder(&mut state, Some(me));
        LateClaim::Claimed(lent)
    }

    /// Takes the vacancy at `depth` back for this thread, which vacated it,
    /// where it is free and innermost, until [`Baton::give_back_or_free`]:
    /// whether it took it. While a thread holds the vacancy by its claim,
    /// also where that thread has lent the baton on from it, as to itself
    /// for its own callback ([`Baton::lend_to_self`]), it first blocks until
    /// that thread hands it on or frees it. It answers `false` where a thread
    /// holds the baton otherwise, by the vacancy handed to it or by a lend
    /// above it that the vacancy's server made.
    pub(crate) fn take_vacancy(&self, depth: usize) -> bool {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if self.take_vacancy_locked(&mut state, depth, me) {
                return true;
            }
            let claimed = state.lends.get(depth).is_some_and(|lend| lend.claimed);
            if !claimed {
                return false;
            }
            // A claimer hands the vacancy on or frees it, at the latest once
            // the callback it serves in it has returned
            // ([`crate::island::wait_served`]), whatever this thread does.
            state = self.await_change(state);
        }
    }

    fn take_vacancy_locked(
        &self,
        state: &mut State<L>,
        depth: usize,
        me: thread::ThreadId,
    ) -> bool {
        if state.holder.is_some() || state.lends.len() != depth + 1 {
            return false;
        }
        let Some(lend) = state.lends.last_mut() else {
            return false;
        };
        if !lend.free() || lend.lender != me {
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
    /// by it as by a lend, and gives it back to the vacating thread.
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
        let lend = state
            .lends
            .last_mut()
            .filter(|lend| lend.vacancy && lend.lendee == Some(me))
            .expect("a thread handed a vacancy it does not hold");
        lend.lendee = Some(to);
        lend.claimed = false;
        self.set_holder(&mut state, Some(to));
        self.notify(state);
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

    /// Takes back the vacancy at `depth`, which this thread vacated, where
    /// it is free: whether it did. This thread then holds the baton as
    /// before [`Baton::vacate`].
    pub(crate) fn reclaim_free(&self, depth: usize) -> bool {
        let me = me().1;
        let mut state = lock(&self.state);
        self.reclaim_locked(&mut state, depth, me)
    }

    /// Blocks until the vacancy at `depth`, which this thread vacated, is
    /// given back by the thread it was handed to, or is free and taken back.
    pub(crate) fn await_return(&self, depth: usize) {
        let me = me().1;
        let mut state = lock(&self.state);
        loop {
            if state.holder == Some(me) && state.lends.len() == depth {
                return;
            }
            if self.reclaim_locked(&mut state, depth, me) {
                return;
            }
            state = self.await_change(state);
        }
    }

    fn reclaim_locked(&self, state: &mut State<L>, depth: usize, me: thread::ThreadId) -> bool {
        let free = state.holder.is_none()
            && state.lends.len() == depth + 1
            && state
                .lends
                .last()
                .is_some_and(|lend| lend.free() && lend.lender == me);
        if free {
            state.lends.pop();
            self.set_holder(state, Some(me));
        }
        free
    }

    /// What was lent with the baton, where this thread holds it by a lend
    /// above the vacancy at `depth`.
    pub(crate) fn lent_above(&self, depth: usize) -> Option<L> {
        let me = me().1;
        let state = lock(&self.state);
        match state.lends.last() {
            Some(lend)
                if state.lends.len() > depth + 1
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
    use super::{Awaited, Baton, LateClaim};

    /// A late claim takes only the vacancy it names: one taken back and made
    /// again at the same depth is a new vacancy, which a claim naming the old
    /// one leaves alone, and a claim naming the new one takes it.
    #[test]
    fn a_late_claim_takes_only_the_vacancy_it_names() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let (depth, old) = baton.vacate_numbered(1, false);
        assert!(baton.reclaim_free(depth));
        let (again, new) = baton.vacate_numbered(2, false);
        assert_eq!(again, depth);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(baton.try_claim_vacancy(depth, old, || ()), LateClaim::Gone);
                assert_eq!(
                    baton.try_claim_vacancy(depth, new, || ()),
                    LateClaim::Claimed(2)
                );
                baton.free_vacancy();
            });
        });
        assert!(baton.reclaim_free(depth));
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
        let (depth, number) = baton.vacate_numbered(1, false);
        assert!(baton.take_vacancy(depth));
        let (freed, ran) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let freed = freed.clone();
                let on_free = move || freed.send(()).expect("the test waits for the run");
                assert_eq!(
                    baton.try_claim_vacancy(depth, number, on_free),
                    LateClaim::Busy
                );
            });
        });
        assert!(ran.try_recv().is_err(), "ran while the vacancy was busy");
        baton.give_back_or_free();
        assert!(ran.try_recv().is_ok(), "the callback's end did not run it");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(
                    baton.try_claim_vacancy(depth, number, || ()),
                    LateClaim::Claimed(1)
                );
                baton.free_vacancy();
            });
        });
        assert!(baton.reclaim_free(depth));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                assert_eq!(
                    baton.try_claim_vacancy(depth, number, || ()),
                    LateClaim::Gone
                )
            });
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
        let depth = baton.vacate(1);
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
            assert!(baton.take_vacancy(depth));
            assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
            baton.give_back_or_free();
        });
        assert!(baton.reclaim_free(depth));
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
        let depth = baton.vacate(1);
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
                let depth = baton.vacate(3);
                nested.send(()).expect("the test claims the nested vacancy");
                answer.recv().expect("the nested claim is freed");
                baton.await_return(depth);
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
        baton.await_return(depth);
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
        let depth = baton.vacate(1);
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
            assert!(baton.take_vacancy(depth), "the vacancy was not taken back");
            assert!(baton.held_here());
            baton.give_back_or_free();
        });
        assert!(baton.reclaim_free(depth));
        baton.release();
    }

    /// A thread claims the vacancy and hands it to a third: the vacating
    /// thread does not take it back, and recalls it from that thread instead.
    #[test]
    fn a_vacating_thread_does_not_take_back_a_vacancy_handed_on() {
        let baton = Baton::<u8>::new();
        baton.acquire();
        let depth = baton.vacate(1);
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
            assert!(
                !baton.take_vacancy(depth),
                "a served vacancy was taken back"
            );
        });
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

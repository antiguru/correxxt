//! The live-interpreter registry and the timer thread, the process's only
//! global state, and each interpreter's
//! inbox. Each interpreter registers its inbox; the timer sets `SLICE` in
//! every armed one each slice, wakes an idle one through its inbox when the
//! deadline it idles until is due, and posts a halt to every one when a
//! signal arrives. The timer thread runs while any interpreter is
//! registered.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[cfg(not(target_family = "wasm"))]
#[cfg(all(loom, test))]
use crate::sync::thread;
use crate::sync::{Arc, AtomicU32, Condvar, Mutex, MutexGuard, Ordering, Wake, lock, now, wait};
#[cfg(not(any(target_family = "wasm", all(loom, test))))]
use correxxt_forks::thread;

/// The running activity's slice is over.
pub(crate) const SLICE: u32 = 1;

/// Something was posted to the inbox and not yet taken.
pub(crate) const INBOX: u32 = 2;

/// A signal's halt was posted to the inbox, beside `INBOX`.
pub(crate) const HALT: u32 = 4;

/// The interpreter runs in the simulation mode, where a callback or an
/// attach from a thread running none of its native calls is refused.
pub(crate) const SIM: u32 = 8;

/// A callback from another thread was refused under `SIM`.
pub(crate) const FOREIGN: u32 = 16;

/// `RexxSetHalt` or `RexxSetTrace` posted to the inbox, beside `INBOX`: a native call that
/// finds it pending when it returns has the calling clause's boundary serve the post.
pub(crate) const BOUNDARY: u32 = 32;

/// An attach from a thread running none of the interpreter's native calls was refused under
/// `SIM`.
pub(crate) const ATTACH: u32 = 64;

pub(crate) const SLICE_LENGTH: Duration = Duration::from_millis(24);

/// What other threads post to an interpreter's inbox.
#[cfg(not(all(loom, test)))]
pub(crate) type Posted = crate::scheduler::Posted;

/// A model's stand-in for a completion.
#[cfg(all(loom, test))]
pub(crate) type Posted = u32;

/// Signals that arrived, as each interpreter's halt carries them.
#[cfg(not(all(loom, test)))]
type Arrived = Arc<crate::signal::Arrived>;

/// What the timer posts for signals that arrived.
#[cfg(not(all(loom, test)))]
fn halt(arrived: &Arrived) -> Posted {
    crate::scheduler::Posted::Halt(Some(Arc::clone(arrived)))
}

/// A model's stand-in for a signal's halt.
#[cfg(all(loom, test))]
pub(crate) const HALT_POSTED: Posted = u32::MAX;

#[cfg(all(loom, test))]
type Arrived = Arc<()>;

#[cfg(all(loom, test))]
fn halt(_: &Arrived) -> Posted {
    HALT_POSTED
}

/// An interpreter's request bits, which other threads set. No data is
/// published through a bit: what a post carries is under the inbox's lock.
pub(crate) struct Requests(AtomicU32);

impl Requests {
    pub(crate) fn set(&self, bits: u32) {
        self.0.fetch_or(bits, Ordering::Release);
    }

    pub(crate) fn pending(&self, bits: u32) -> bool {
        self.0.load(Ordering::Acquire) & bits != 0
    }

    pub(crate) fn clear(&self, bits: u32) {
        self.0.fetch_and(!bits, Ordering::AcqRel);
    }
}

/// An interpreter's inbox: its request word,
/// and a queue other threads post to and the baton holder takes from. The
/// holder idles here, and a post or the timer wakes it.
pub(crate) struct Inbox<T> {
    requests: Requests,
    queue: Mutex<Queue<T>>,
    /// Notified at each post and each timer wake.
    arrived: Condvar,
}

struct Queue<T> {
    posted: VecDeque<T>,
    /// The timer found the holder's idle deadline due.
    woken: bool,
    /// The interpreter has terminated ([`Inbox::close`]).
    closed: bool,
    /// The interpreter's termination has begun ([`Inbox::end`]).
    ending: bool,
}

impl<T> Inbox<T> {
    pub(crate) fn new() -> Inbox<T> {
        Inbox {
            requests: Requests(AtomicU32::new(0)),
            queue: Mutex::from(Queue {
                posted: VecDeque::new(),
                woken: false,
                closed: false,
                ending: false,
            }),
            arrived: Condvar::new(),
        }
    }

    pub(crate) fn requests(&self) -> &Requests {
        &self.requests
    }

    /// Keeps other threads out of the inbox over a fork.
    #[cfg(all(unix, not(all(loom, test))))]
    pub(crate) fn hold(&self) -> impl Drop + use<'_, T> {
        lock(&self.queue)
    }

    /// Queues `item` for the holder, and wakes it if it idles.
    pub(crate) fn post(&self, item: T) {
        let mut queue = lock(&self.queue);
        queue.posted.push_back(item);
        self.requests.set(INBOX);
        drop(queue);
        self.arrived.notify_one();
    }

    /// [`Inbox::post`], unless the inbox is closed. Answers whether it
    /// posted.
    pub(crate) fn post_unless_closed(&self, item: T) -> bool {
        let mut queue = lock(&self.queue);
        if queue.closed {
            return false;
        }
        queue.posted.push_back(item);
        self.requests.set(INBOX);
        drop(queue);
        self.arrived.notify_one();
        true
    }

    /// Closes the inbox to [`Inbox::post_unless_closed`]: the interpreter has
    /// terminated, and nothing serves a request that waits for it.
    pub(crate) fn close(&self) {
        lock(&self.queue).closed = true;
    }

    /// Whether [`Inbox::close`] closed the inbox.
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.queue).closed
    }

    /// Notes that the interpreter's termination has begun, from which a
    /// thread attaching or calling back is refused, while a request is
    /// still posted until [`Inbox::close`].
    pub(crate) fn end(&self) {
        lock(&self.queue).ending = true;
    }

    /// Whether [`Inbox::end`] or [`Inbox::close`] has been called.
    pub(crate) fn is_ending(&self) -> bool {
        let queue = lock(&self.queue);
        queue.ending || queue.closed
    }

    /// Puts `items`, taken by the holder and not yet served, back ahead of
    /// anything posted since.
    pub(crate) fn requeue(&self, items: VecDeque<T>) {
        if items.is_empty() {
            return;
        }
        let mut queue = lock(&self.queue);
        for item in items.into_iter().rev() {
            queue.posted.push_front(item);
        }
        self.requests.set(INBOX);
        drop(queue);
        self.arrived.notify_one();
    }

    /// Takes back the first item posted and not yet taken for which `posted`
    /// holds: whether there was one.
    pub(crate) fn withdraw(&self, posted: impl Fn(&T) -> bool) -> bool {
        let mut queue = lock(&self.queue);
        let Some(at) = queue.posted.iter().position(posted) else {
            return false;
        };
        queue.posted.remove(at);
        true
    }

    /// What was posted since the holder last took, in order; without
    /// locking while `INBOX` is clear.
    pub(crate) fn drain(&self) -> VecDeque<T> {
        if !self.requests.pending(INBOX) {
            return VecDeque::new();
        }
        Self::take(&mut lock(&self.queue), &self.requests)
    }

    /// Clears `INBOX` with the queue locked, so a post after it sets the bit
    /// again.
    fn take(queue: &mut Queue<T>, requests: &Requests) -> VecDeque<T> {
        requests.clear(INBOX);
        std::mem::take(&mut queue.posted)
    }

    /// Forgets a timer wake left from an earlier idle.
    fn expect_wake(&self) {
        lock(&self.queue).woken = false;
    }

    /// Called with the registry locked: never take the registry under `queue`.
    fn wake(&self) {
        lock(&self.queue).woken = true;
        self.arrived.notify_one();
    }

    /// Whether [`Inbox::idle`] would return at once.
    #[cfg(target_family = "wasm")]
    fn is_woken(&self) -> bool {
        let queue = lock(&self.queue);
        queue.woken || !queue.posted.is_empty()
    }

    /// Blocks the holder until the timer wakes it or something is posted,
    /// and answers what was posted.
    pub(crate) fn idle(&self) -> VecDeque<T> {
        let mut queue = lock(&self.queue);
        while !queue.woken && queue.posted.is_empty() {
            queue = wait(&self.arrived, queue);
        }
        queue.woken = false;
        Self::take(&mut queue, &self.requests)
    }
}

/// One live interpreter.
struct Live {
    id: u64,
    inbox: Arc<Inbox<Posted>>,
    /// When its current slice began, while it is armed.
    slice_began: Option<Instant>,
    /// The deadline it idles until, while it is idle.
    idle_until: Option<Instant>,
    /// The vacancies the timer thread serves once their instant is due
    /// ([`TimerHandle::watch`]).
    watches: Vec<(Instant, Watch)>,
    /// An idle embedding root needs a server to pass a host signal on even
    /// where no guest activity has started. It starts one only on a signal.
    signal_vacancy: Option<Watch>,
}

/// A native call's vacancy for the timer thread to have served once a slice
/// has passed: the baton it was vacated on, as the vacancy numbered `number`
/// ([`crate::baton::Baton::vacate_awaiting`]), and the
/// interpreter's entry, to watch it again from.
#[derive(Clone)]
pub(crate) struct Watch {
    handle: TimerHandle,
    baton: Arc<crate::island::InterpBaton>,
    number: u64,
}

impl Watch {
    /// Serves the vacancy where it is free, and has it watched again a
    /// slice from now where no pool thread could be started for it, or once
    /// it is free again where it is busy ([`crate::island::serve_late`]).
    fn run(self) {
        let rewatch = self.clone();
        let rewatch = move || rewatch.handle.arm(rewatch);
        if crate::island::serve_late(&self.baton, self.number, rewatch) {
            self.handle.arm(self);
        }
    }
}

/// An interpreter's entry in the timer, for another thread of its to name.
#[derive(Clone, Copy)]
pub(crate) struct TimerHandle {
    id: u64,
}

impl TimerHandle {
    /// Has the timer thread serve the vacancy numbered `number` of `baton`,
    /// once a slice from now is due, unless the interpreter is gone by then.
    pub(crate) fn watch(self, baton: Arc<crate::island::InterpBaton>, number: u64) {
        #[cfg(all(test, not(loom)))]
        WATCHED.with(|watched| watched.set(watched.get() + 1));
        self.arm(Watch {
            handle: self,
            baton,
            number,
        });
    }

    /// Registers the embedding root's vacancy for the first host signal.
    /// If the signal was posted before the vacancy was registered, arm it
    /// now. Both the post and registration are serialized by the timer lock.
    pub(crate) fn watch_signal(self, baton: Arc<crate::island::InterpBaton>, number: u64) {
        let mut live = live();
        let Some(entry) = live.entry(self.id) else {
            return;
        };
        let watch = Watch {
            handle: self,
            baton,
            number,
        };
        if entry.inbox.requests().pending(HALT) {
            file_watch(&mut entry.watches, now(), watch);
            drop(live);
            registry().wake.notify();
        } else {
            entry.signal_vacancy = Some(watch);
        }
    }

    /// Files `watch` to fall due a slice from now ([`file_watch`]).
    fn arm(self, watch: Watch) {
        let at = now() + SLICE_LENGTH;
        let mut live = live();
        let Some(entry) = live.entry(self.id) else {
            return;
        };
        file_watch(&mut entry.watches, at, watch);
        // An armed entry is ticked within a slice anyway.
        let armed = entry.slice_began.is_some();
        drop(live);
        if !armed {
            registry().wake.notify();
        }
    }
}

#[cfg(all(test, not(loom)))]
std::thread_local! {
    /// How many vacancies this thread has had the timer watch.
    static WATCHED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`WATCHED`]'s count.
#[cfg(all(test, not(loom)))]
pub(crate) fn vacancies_watched() -> u64 {
    WATCHED.with(std::cell::Cell::get)
}

#[cfg(all(test, not(loom)))]
std::thread_local! {
    /// How many late claims found a vacancy of the interpreters this thread
    /// ran busy ([`note_busy_claims`]).
    static BUSY: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Adds an interpreter's count of late claims that found a vacancy busy to
/// [`BUSY`], as it ends.
#[cfg(all(test, not(loom)))]
pub(crate) fn note_busy_claims(busy: u64) {
    BUSY.with(|counted| counted.set(counted.get() + busy));
}

/// [`BUSY`]'s count.
#[cfg(all(test, not(loom)))]
pub(crate) fn busy_claims() -> u64 {
    BUSY.with(std::cell::Cell::get)
}

/// Adds `watch`, due `at`, to `watches`, in place of one of the same vacancy.
/// The watches of the same baton's vacancies made before it that are taken
/// back are dropped: a call that vacates over and over, as a loop of requests
/// does, keeps one.
fn file_watch(watches: &mut Vec<(Instant, Watch)>, at: Instant, watch: Watch) {
    watch.baton.with_vacancies(|made| {
        watches.retain(|(_, kept)| {
            !Arc::ptr_eq(&kept.baton, &watch.baton)
                || kept.number > watch.number
                || (kept.number < watch.number && made(kept.number))
        });
    });
    watches.push((at, watch));
}

struct State {
    next_id: u64,
    live: Vec<Live>,
    timer_running: bool,
    /// Every timer thread started, for a model to join: a `loom` model ends
    /// only once every thread has, and the shipped timer thread is detached.
    #[cfg(all(loom, test))]
    timers: Vec<thread::JoinHandle<()>>,
}

impl State {
    fn entry(&mut self, id: u64) -> Option<&mut Live> {
        self.live.iter_mut().find(|entry| entry.id == id)
    }

    /// Starts the timer thread unless it runs.
    #[cfg(not(target_family = "wasm"))]
    fn start_timer(&mut self) {
        if self.timer_running {
            return;
        }
        let timer = thread::Builder::new().name("rexx-timer".to_string());
        #[cfg(all(loom, test))]
        let timer = timer.spawn(run_timer);
        #[cfg(not(all(loom, test)))]
        let timer = crate::threads::start(timer, run_timer);
        let timer = timer.expect("spawning the timer thread");
        self.timer_running = true;
        #[cfg(all(loom, test))]
        self.timers.push(timer);
        #[cfg(not(all(loom, test)))]
        drop(timer);
    }

    /// One round of the timer at `now`: moves each watch that has fallen due
    /// to `due`, for the timer thread to run outside the registry's lock,
    /// sets `SLICE` in each armed interpreter whose slice has run out, then
    /// wakes each idle one whose deadline is due, and answers the next
    /// instant any of them falls due.
    fn tick(&mut self, now: Instant, due: &mut Vec<Watch>) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        for entry in &mut self.live {
            let mut at = 0;
            while at < entry.watches.len() {
                if entry.watches[at].0 <= now {
                    due.push(entry.watches.swap_remove(at).1);
                } else {
                    let when = entry.watches[at].0;
                    next = Some(next.map_or(when, |next| next.min(when)));
                    at += 1;
                }
            }
            if let Some(began) = entry.slice_began {
                let mut slice_ends = began + SLICE_LENGTH;
                if slice_ends <= now {
                    entry.inbox.requests().set(SLICE);
                    entry.slice_began = Some(now);
                    slice_ends = now + SLICE_LENGTH;
                }
                next = Some(next.map_or(slice_ends, |next| next.min(slice_ends)));
            }
            if let Some(at) = entry.idle_until {
                if at <= now {
                    entry.idle_until = None;
                    entry.inbox.wake();
                } else {
                    next = Some(next.map_or(at, |next| next.min(at)));
                }
            }
        }
        next
    }
}

struct Registry {
    state: Mutex<State>,
    /// Woken when an entry is armed, idles or leaves, and by a signal.
    wake: Wake,
}

impl Registry {
    fn new() -> Registry {
        Registry {
            state: Mutex::from(State {
                next_id: first_id(),
                live: Vec::new(),
                timer_running: false,
                #[cfg(all(loom, test))]
                timers: Vec::new(),
            }),
            wake: Wake::new(),
        }
    }
}

/// The id before the first interpreter's: a forked child's are not those of the interpreters its
/// parent ran.
#[cfg(not(all(loom, test)))]
fn first_id() -> u64 {
    u64::from(crate::forks::forks()) << 32
}

/// The id before the first interpreter's.
#[cfg(all(loom, test))]
fn first_id() -> u64 {
    0
}

#[cfg(not(all(loom, test)))]
fn registry() -> &'static Registry {
    static REGISTRY: crate::forks::PerProcess<Registry> =
        crate::forks::PerProcess::new(Registry::new);
    REGISTRY.get()
}

/// One registry per model execution.
#[cfg(all(loom, test))]
fn registry() -> &'static Registry {
    loom::lazy_static! {
        static ref REGISTRY: Registry = Registry::new();
    }
    &REGISTRY
}

fn live() -> MutexGuard<'static, State> {
    lock(&registry().state)
}

/// An interpreter's entry in the registry, removed when it drops.
pub(crate) struct Registration {
    id: u64,
    inbox: Arc<Inbox<Posted>>,
    armed: bool,
}

impl Registration {
    /// Registers a new interpreter and starts the timer thread unless it
    /// runs. A signal that arrived while none was registered halts nothing.
    pub(crate) fn new() -> Registration {
        let inbox = Arc::new(Inbox::new());
        let mut live = live();
        if live.live.is_empty() {
            registry().wake.take_signal();
        }
        #[cfg(not(target_family = "wasm"))]
        live.start_timer();
        live.next_id += 1;
        let id = live.next_id;
        live.live.push(Live {
            id,
            inbox: Arc::clone(&inbox),
            slice_began: None,
            idle_until: None,
            watches: Vec::new(),
            signal_vacancy: None,
        });
        Registration {
            id,
            inbox,
            armed: false,
        }
    }

    pub(crate) fn requests(&self) -> &Requests {
        self.inbox.requests()
    }

    /// This entry, for another thread to name.
    pub(crate) fn handle(&self) -> TimerHandle {
        TimerHandle { id: self.id }
    }

    /// The inbox, borrowed: [`Registration::inbox`] without the count a clone costs.
    pub(crate) fn inbox_ref(&self) -> &Arc<Inbox<Posted>> {
        &self.inbox
    }

    /// The inbox, for a thread that posts to it.
    pub(crate) fn inbox(&self) -> Arc<Inbox<Posted>> {
        Arc::clone(&self.inbox)
    }

    /// Registers this interpreter in a process that the holder's thread was forked to.
    #[cfg(all(unix, not(all(loom, test))))]
    pub(crate) fn rejoin(&mut self) {
        let mut live = live();
        live.start_timer();
        live.next_id += 1;
        self.id = live.next_id;
        live.live.push(Live {
            id: self.id,
            inbox: Arc::clone(&self.inbox),
            slice_began: self.armed.then(now),
            idle_until: None,
            watches: Vec::new(),
            signal_vacancy: None,
        });
        drop(live);
        crate::signal::wake_through(registry().wake.writer());
        registry().wake.notify();
    }

    /// What was posted since the holder last took, in order.
    pub(crate) fn drain(&self) -> VecDeque<Posted> {
        self.inbox.drain()
    }

    /// [`Inbox::requeue`].
    pub(crate) fn requeue(&self, items: VecDeque<Posted>) {
        self.inbox.requeue(items);
    }

    /// Blocks this thread until something is posted, with no deadline for
    /// the timer to find due, and answers what was posted.
    pub(crate) fn idle(&self) -> VecDeque<Posted> {
        self.inbox.expect_wake();
        #[cfg(target_family = "wasm")]
        self.keep_time();
        self.inbox.idle()
    }

    /// Has the timer set `SLICE` each slice from now on.
    pub(crate) fn arm(&mut self) {
        if self.armed {
            // A visit of the clause countdown stands in for the timer thread.
            #[cfg(target_family = "wasm")]
            live().tick(now(), &mut Vec::new());
            return;
        }
        self.armed = true;
        if let Some(entry) = live().entry(self.id) {
            entry.slice_began = Some(now());
        }
        registry().wake.notify();
    }

    /// Whether the registry has this interpreter armed.
    #[cfg(test)]
    pub(crate) fn armed_in_registry(&self) -> bool {
        live()
            .entry(self.id)
            .is_some_and(|entry| entry.slice_began.is_some())
    }

    pub(crate) fn disarm(&mut self) {
        if !self.armed {
            return;
        }
        self.armed = false;
        if let Some(entry) = live().entry(self.id) {
            entry.slice_began = None;
        }
    }

    /// Blocks this thread until the timer finds `at` due or something is
    /// posted to the inbox, and answers what was posted.
    pub(crate) fn idle_until(&self, at: Instant) -> VecDeque<Posted> {
        self.inbox.expect_wake();
        if let Some(entry) = live().entry(self.id) {
            entry.idle_until = Some(at);
        }
        registry().wake.notify();
        #[cfg(target_family = "wasm")]
        self.keep_time();
        let posted = self.inbox.idle();
        if let Some(entry) = live().entry(self.id) {
            entry.idle_until = None;
        }
        posted
    }
}

#[cfg(target_family = "wasm")]
impl Registration {
    /// The timer thread's part of an idle, on the one thread there is: sleeps until each deadline
    /// in turn until the holder is woken.
    ///
    /// # Panics
    /// Where nothing is posted and no deadline remains, since no other thread can post.
    #[expect(clippy::disallowed_methods, reason = "the idle's own sleep")]
    fn keep_time(&self) {
        while !self.inbox.is_woken() {
            let now = now();
            match live().tick(now, &mut Vec::new()) {
                Some(at) => std::thread::sleep(at.saturating_duration_since(now)),
                None => assert!(self.inbox.is_woken(), "an idle that nothing can end"),
            }
        }
    }
}

/// Installs the signal handlers, writing to the timer's wake source.
#[cfg(not(all(loom, test)))]
pub(crate) fn install_signals() -> crate::signal::Installed {
    registry().wake.install_signals()
}

/// What a signal handler does to the wake source.
#[cfg(all(loom, test))]
pub(crate) fn signal() {
    registry().wake.signal();
}

/// Waits for every timer thread started to end.
#[cfg(all(loom, test))]
pub(crate) fn join_timer() {
    let timers = std::mem::take(&mut live().timers);
    for timer in timers {
        timer.join().expect("the timer thread");
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.inbox.close();
        live().live.retain(|entry| entry.id != self.id);
        registry().wake.notify();
    }
}

/// Posts a halt to every live interpreter if a signal arrived since the
/// last take.
fn post_signal_halts(wake: &Wake, live: &mut State) -> bool {
    let mut armed = false;
    if let Some(arrived) = wake.take_signal() {
        let arrived: Arrived = Arc::new(arrived);
        for entry in &mut live.live {
            entry.inbox.post(halt(&arrived));
            entry.inbox.requests().set(HALT);
            if let Some(watch) = entry.signal_vacancy.take() {
                file_watch(&mut entry.watches, now(), watch);
                armed = true;
            }
        }
    }
    armed
}

/// What the timer thread does for a signal, done now on this thread: a
/// signal that arrived with a blocking wait's end is served before the
/// wait's activity runs on.
#[cfg(not(all(loom, test)))]
pub(crate) fn serve_signal() {
    let registry = registry();
    if post_signal_halts(&registry.wake, &mut lock(&registry.state)) {
        registry.wake.notify();
    }
}

/// The timer thread: posts a halt to every interpreter if a signal arrived,
/// ticks, then sleeps until the next deadline, or with no deadline where
/// there is none, until a wake; it ends when none is registered.
#[cfg(not(target_family = "wasm"))]
fn run_timer() {
    let registry = registry();
    let mut due: Vec<Watch> = Vec::new();
    loop {
        // Outside the registry's lock: serving a vacancy starts a pool thread.
        for watch in due.drain(..) {
            watch.run();
        }
        let timeout = {
            let mut live = lock(&registry.state);
            if live.live.is_empty() {
                live.timer_running = false;
                return;
            }
            post_signal_halts(&registry.wake, &mut live);
            let now = now();
            let next = live.tick(now, &mut due);
            if !due.is_empty() {
                continue;
            }
            next.map(|at| at.saturating_duration_since(now))
        };
        registry.wake.wait(timeout);
    }
}

#[cfg(all(test, not(loom)))]
mod tests {
    use super::{Arc, TimerHandle, Watch, file_watch, now};

    /// A watch drops the older watches of vacancies taken back before its
    /// own was made, and one of its own vacancy, and keeps those of
    /// vacancies still made and those numbered after it.
    #[test]
    fn a_watch_drops_the_watches_of_vacancies_taken_back_before_it() {
        let baton = Arc::new(crate::island::InterpBaton::new());
        let watch = |number| Watch {
            handle: TimerHandle { id: 0 },
            baton: Arc::clone(&baton),
            number,
        };
        let at = now();
        let mut watches = Vec::new();
        let filed = |watches: &Vec<(_, Watch)>| {
            let mut filed: Vec<_> = watches.iter().map(|(_, w)| w.number).collect();
            filed.sort_unstable();
            filed
        };
        // The baton's island is never reached: nothing claims the vacancies.
        let island = |_: &crate::island::InterpBaton| crate::island::Island::dangling();
        baton.acquire();
        let outer = baton.vacate(island(&baton));
        // A callback takes the outer vacancy back and vacates again, twice.
        assert!(matches!(
            baton.take_vacancy(outer),
            crate::baton::Took::Back
        ));
        let first = baton.vacate(island(&baton));
        file_watch(&mut watches, at, watch(outer));
        file_watch(&mut watches, at, watch(first));
        assert!(baton.reclaim_free(first));
        let second = baton.vacate(island(&baton));
        file_watch(&mut watches, at, watch(second));
        assert_eq!(filed(&watches), [outer, second]);
        // The outer call's watch filed again: the inner one stays.
        file_watch(&mut watches, at, watch(outer));
        assert_eq!(filed(&watches), [outer, second]);
        assert!(baton.reclaim_free(second));
        baton.give_back_or_free();
        assert!(baton.reclaim_free(outer));
        let later = baton.vacate(island(&baton));
        file_watch(&mut watches, at, watch(later));
        assert_eq!(filed(&watches), [later]);
        assert!(baton.reclaim_free(later));
        // A vacancy taken back and given back, not freed, is gone too.
        let given = baton.vacate(island(&baton));
        file_watch(&mut watches, at, watch(given));
        assert_eq!(filed(&watches), [given]);
        assert!(matches!(
            baton.take_vacancy(given),
            crate::baton::Took::Back
        ));
        baton.give_back();
        assert!(!baton.has_vacancy(given));
        let last = baton.vacate(island(&baton));
        file_watch(&mut watches, at, watch(last));
        assert_eq!(filed(&watches), [last]);
        assert!(baton.reclaim_free(last));
        baton.release();
    }
}

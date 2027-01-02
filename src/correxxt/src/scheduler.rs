//! The scheduler seam and the activity table: the running activity sits inline
//! on `Interp`, every other one boxed here, and a switch swaps the two where a
//! driver has exited or, for a pinned wait, inside the Rust frames that pin the
//! outgoing activity. A pinned waiter that becomes ready while a loop nested
//! above its own runs waits for that loop to return, so a buried sleeper can
//! wake after a later deadline: a recorded divergence, counted as a late wake.

use correxxt_cast::CastFrom;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::time::Instant;

use correxxt_core::{ActivityRoots, FrameArena, FrameBlock, ObjRef};
use rustc_hash::FxHashMap;

use crate::activity::Activity;
use crate::dispatch::{Caller, Then};
use crate::error::{Failure, Raised};
use crate::ir::{DriveStart, Driven};
use crate::run::{Ended, Flow, Started};
use crate::timer::SLICE;
use crate::{Interp, Loud, PendingTrap, SwitchMode};

/// What an instruction run by [`crate::ir::Op::Exec`] answers the driver.
pub(crate) enum ExecOutcome {
    /// It ran, and this is its `Flow`.
    Done(Flow),
    /// The instruction parks the activity for this reason, and runs again
    /// once it wakes.
    Park(ParkReason),
    /// A `REPLY` with this value: the rest of its body goes to the new
    /// activity, made already, at the next clause boundary.
    Split(Option<ObjRef>, Box<Idle>),
    /// A `FORWARD` whose send the driver begins. Boxed so that the outcome
    /// every [`crate::ir::Op::Exec`] instruction answers keeps its size.
    Forward(Box<crate::run::ForwardSend>),
    /// A `GUARD`'s `WHEN` is to be tested: the condition's ops behind the
    /// instruction's op run next, in the same clause.
    Proceed,
    /// An `INTERPRET` whose text the driver runs next, as a level of its own.
    /// Boxed as `Forward`'s send is.
    Interpret(Box<crate::run::Text>),
}

// Every `Op::Exec` instruction (`CALL`, `NUMERIC`, `GUARD` and the rest)
// answers this, so a variant that widened it would cost all of them.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Result<ExecOutcome, Failure>>() == 40);

/// An activity's handle: its offset in the interpreter's activity table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ActivityId(pub(crate) u32);

impl ActivityId {
    /// The handle's offset in the activity table.
    pub(crate) fn index(self) -> usize {
        usize::cast_from(self.0)
    }
}

#[cfg(test)]
impl ActivityId {
    pub(crate) fn test(index: u32) -> ActivityId {
        ActivityId(index)
    }
}

/// A timer the natives behind `.Alarm` and `.Ticker` wait on, numbered per
/// interpreter from 1; its `EVENTSEMHANDLE` pointer holds the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TimerId(u32);

impl TimerId {
    pub(crate) fn from_address(address: usize) -> Option<TimerId> {
        u32::try_from(address).ok().map(TimerId)
    }

    pub(crate) fn address(self) -> usize {
        usize::cast_from(self.0)
    }
}

/// A timer's state: an event semaphore, posted until reset, and the activities
/// waiting on it.
#[derive(Default)]
struct Timer {
    posted: bool,
    /// Whether a post woke a waiter whose object was cancelled.
    cancelled: bool,
    /// Whether the timer ends with a wait on it, as an alarm's does.
    ends_with_wait: bool,
    /// The wait about to park: its receiver, scope and the end of its whole
    /// days.
    pending: Option<(ObjRef, ObjRef, Instant)>,
    waiters: Vec<TimerWaiter>,
}

/// One activity waiting on a timer.
struct TimerWaiter {
    activity: ActivityId,
    /// Its sleeper's park order.
    order: u64,
    /// The waiting call's receiver and method scope, whose `CANCELED` a post
    /// reads.
    receiver: ObjRef,
    scope: ObjRef,
    days_end: Instant,
}

/// What a timer post does to a sleeper, keyed by its unique park order.
/// For wakes the index retains park order irrespective of heap layout.
enum TimerPost {
    Move { end: Instant, ended: Instant },
    Wake { ready_index: usize },
}

#[cfg(test)]
thread_local! {
    /// Candidates visited in the sleeper heap by a timer post.
    static TIMER_POST_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Timer {
    fn post(
        &mut self,
        sleepers: &mut BinaryHeap<Reverse<(Instant, u64, ActivityId)>>,
        ready: &mut VecDeque<ActivityId>,
        cancelled: &[bool],
        now: Instant,
    ) {
        assert_eq!(
            self.waiters.len(),
            cancelled.len(),
            "a timer posted with a cancel flag per waiter"
        );
        let mut posts = FxHashMap::default();
        let mut woken = Vec::new();
        let mut waiting = Vec::new();
        for (waiter, &cancelled) in std::mem::take(&mut self.waiters).into_iter().zip(cancelled) {
            let end = waiter.days_end;
            let order = waiter.order;
            let post = if !cancelled && now < end {
                let begun = (end - now).as_nanos().div_ceil(TIMER_DAY.as_nanos());
                let left = u32::try_from(begun - 1).unwrap_or(u32::MAX);
                let ended = now + TIMER_DAY * left;
                waiting.push(TimerWaiter {
                    days_end: ended,
                    ..waiter
                });
                TimerPost::Move { end, ended }
            } else {
                self.cancelled |= cancelled;
                let ready_index = woken.len();
                woken.push(None);
                TimerPost::Wake { ready_index }
            };
            posts.insert(order, post);
        }
        self.posted = waiting.is_empty();
        self.waiters = waiting;
        // A timer with no waiter need not inspect unrelated sleepers at all.
        if posts.is_empty() {
            return;
        }
        // One heap walk matches the actions to the sleepers actually present.
        // Rebuild the heap after deadline edits; append ready activities in
        // the waiters' original order, not the heap's storage order.
        let mut slots = std::mem::take(sleepers).into_vec();
        slots.retain_mut(|Reverse((deadline, parked, activity))| {
            #[cfg(test)]
            TIMER_POST_VISITS.with(|visits| visits.set(visits.get() + 1));
            match posts.get(parked) {
                Some(TimerPost::Move { end, ended }) => {
                    *deadline = *ended + (*deadline - *end);
                    true
                }
                Some(TimerPost::Wake { ready_index }) => {
                    woken[*ready_index] = Some(*activity);
                    false
                }
                None => true,
            }
        });
        *sleepers = BinaryHeap::from(slots);
        ready.extend(woken.into_iter().flatten());
    }
}

/// A message object's identity among the activities waiting on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MessageId(u32);

/// Why an activity parks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParkReason {
    /// A guard lock, until a release makes this activity its owner.
    Guard(crate::guards::GuardKey),
    /// A `GUARD WHEN`, until a store or `DROP` of a variable it watches.
    GuardWhen,
    /// `~result`, until the message's send completes.
    MessageResult(MessageId),
    /// `~wait`, until the message's send completes.
    MessageWait(MessageId),
    /// A load of a package whose prologue another activity runs, until that
    /// prologue ends (`r[env.search.required]`).
    Prologue(crate::plan::ProgramId),
    /// A `lineIn` of a queue: of the session queue held in process, until a
    /// line is added to it or the queue moves to the service; of a queue the
    /// service holds (`service`), until the service's reply has been posted
    /// ([`Posted::QueueLined`]).
    QueueLine { service: bool },
    /// A read of standard input, until the chunk read in flight off the baton
    /// has been posted ([`Posted::Input`]) or a halt ends the wait
    /// (`r[bif.linein.stdin.halt]`).
    Input,
    /// `SysSleep`, until `deadline`.
    Sleep { deadline: Instant },
    /// A timer's wait, until `deadline` or a post to `cancel`.
    Timer { deadline: Instant, cancel: TimerId },
    /// A semaphore's wait, until a post or release hands it over or a timed
    /// wait's end.
    Semaphore(crate::semaphores::SemaphoreWait),
    #[cfg(target_family = "wasm")]
    Host,
    /// A native call prepared on the baton, until its completion is drained.
    Native,
    /// A blocking operation run off the baton, until it has ended.
    Block,
    /// An `rxsock` call's wait for its sockets, run off the baton by the
    /// socket reactor or a pool thread ([`crate::builtin::rxsock`]), until
    /// its end has been posted.
    #[cfg(any(unix, windows))]
    Socket,
}

impl ParkReason {
    /// What a wait for this reason waits for, as a refusal names it.
    fn waits_for(self) -> &'static str {
        match self {
            ParkReason::Guard(_) => "a guard",
            ParkReason::GuardWhen => "a guard's WHEN",
            ParkReason::MessageResult(_) | ParkReason::MessageWait(_) => "a message's completion",
            ParkReason::Prologue(_) => "a package's prologue",
            ParkReason::QueueLine { .. } => "a queue's line",
            ParkReason::Input => "standard input",
            ParkReason::Sleep { .. } => "a sleep's end",
            ParkReason::Timer { .. } => "a timer's end",
            ParkReason::Semaphore(_) => "a semaphore",
            #[cfg(target_family = "wasm")]
            ParkReason::Host => "a host function result",
            ParkReason::Native => "a native call's return",
            ParkReason::Block => "a command's end",
            #[cfg(any(unix, windows))]
            ParkReason::Socket => "a socket",
        }
    }

    /// Whether a wait for this reason waits on something outside the
    /// process, which may end it whatever the interpreter does: a line of a
    /// queue the service holds, a command's end or a socket. Such a wait is
    /// never refused as one nothing can end, and goes on inside a nested
    /// construct (`r[conc.locks.deviation.14]`).
    fn ended_from_outside(self) -> bool {
        matches!(
            self,
            ParkReason::QueueLine { service: true } | ParkReason::Input
        ) || self.runs_off_the_baton()
    }

    /// Whether a wait for this reason is itself an operation in flight
    /// ([`Activities::in_flight`]), whose end is posted: a command or a
    /// socket wait.
    fn runs_off_the_baton(self) -> bool {
        match self {
            ParkReason::Block => true,
            #[cfg(any(unix, windows))]
            ParkReason::Socket => true,
            _ => false,
        }
    }
}

/// What other threads post to an interpreter's inbox.
pub(crate) enum Posted {
    Completed(Completed),
    Recall(Recall),
    /// `activity`'s blocking operation, posted under `token`, has ended.
    Unblocked {
        activity: ActivityId,
        token: u64,
        ended: crate::command::Waited,
    },
    /// What `activity`'s redirected command, posted under `token`, wrote to
    /// its output target, which the parked clause writes, or with `error` to
    /// its error target, which the clause keeps until the wait ends.
    Captured {
        activity: ActivityId,
        token: u64,
        error: bool,
        bytes: Vec<u8>,
    },
    /// The service has replied to `activity`'s waiting pull of a queue, made
    /// under `token`: a line, a failure, or the end of a cancelled pull.
    QueueLined {
        activity: ActivityId,
        token: u64,
    },
    /// `activity`'s socket wait, started under `token`, has ended: its
    /// sockets are ready, its deadline has passed, or it was cancelled.
    #[cfg(any(unix, windows))]
    SocketWaited {
        activity: ActivityId,
        token: u64,
    },
    /// What a command's child off the baton wrote, to standard error where
    /// `error`, written to the interpreter's own as it arrives.
    Output {
        error: bool,
        bytes: Vec<u8>,
    },
    /// A pool thread's job panicked; the baton's holder panics with it.
    Panicked(Box<dyn std::any::Any + Send>),
    /// A signal arrived, or native code asked for it: every activity is halted
    /// ([`Interp::halt_all`]). It holds the signals, which know whether a
    /// program took them.
    Halt(Option<crate::sync::Arc<crate::signal::Arrived>>),
    /// `RexxSetHalt` named a thread: the activities it names are halted
    /// ([`Interp::halt_named`]).
    HaltNamed(Named),
    /// `RexxSetTrace` (`true`) or `RexxResetTrace` named a thread: the external trace of the
    /// activities it names ([`Interp::set_external_trace_named`]).
    TraceNamed(Named, bool),
    /// `SetTrace` of an instance: every activity's external trace, on or off
    /// ([`Interp::set_external_trace_all`]).
    TraceAll(bool),
    /// A chunk of standard input, empty at its end.
    Input(Vec<u8>),
    /// `activity`'s native call in the native frame `frame`, which ran with
    /// the baton vacated ([`Vacancy`]), has returned: the thread serving the
    /// vacancy stops and gives the baton back.
    Returned {
        activity: ActivityId,
        frame: u64,
    },
}

/// The activities a thread that native code names stands for (`r[native.threads.named]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Named {
    /// The thread called `RexxStart`: the main activity.
    Main,
    /// The activity's native code was running on the thread, innermost there, as it was named.
    Running { activity: ActivityId, thread: usize },
    /// None was running there: each activity whose native code has run on the thread.
    Ran { thread: usize },
}

/// A native call running with the baton vacated, from just before it
/// prepares until it has finished: its activity, and its native frame as
/// [`Interp::native_token`] names it. The calls nest, innermost last, as the
/// vacancies on the baton do.
pub(crate) struct Vacancy {
    pub(crate) activity: ActivityId,
    pub(crate) frame: u64,
    /// The thread that made the call, whose stack its frames are on.
    thread: std::thread::ThreadId,
    /// Whether a thread serves it ([`Interp::serve_vacancy`]), which counts
    /// it in flight.
    served: bool,
    /// Whether its call has returned ([`Posted::Returned`]).
    returned: bool,
    /// What the callback whose call it is did before it, where its activity is
    /// the innermost lend's callback: it waits during the call, so a callback
    /// that arrives then is served rather than held.
    progress: Option<Progress>,
}

impl crate::timer::Inbox<Posted> {
    /// Asks every activity of the interpreter to halt at its next clause
    /// (`r[native.threads.halt]`): `Halt` of an instance, from any thread. A native call that
    /// finds the request pending when it returns has the calling clause's boundary serve it.
    pub(crate) fn post_halt(&self) {
        self.post_halt_request(Posted::Halt(None));
    }

    /// Asks the activities `named` stands for to halt at their next clause
    /// (`r[native.threads.named]`), served as [`Self::post_halt`]'s request is.
    pub(crate) fn post_halt_named(&self, named: Named) {
        self.post_halt_request(Posted::HaltNamed(named));
    }

    fn post_halt_request(&self, request: Posted) {
        if self.post_unless_closed(request) {
            self.requests()
                .set(crate::timer::HALT | crate::timer::BOUNDARY);
        }
    }

    /// Asks the activities `named` stands for to turn their external trace on or off
    /// (`r[native.threads.named]`), served as [`Self::post_halt`]'s request is.
    pub(crate) fn post_trace_named(&self, named: Named, on: bool) {
        if self.post_unless_closed(Posted::TraceNamed(named, on)) {
            self.requests().set(crate::timer::BOUNDARY);
        }
    }

    /// Asks every activity of the interpreter to turn its external trace on or off
    /// (`r[native.threads.trace]`), served as [`Self::post_halt`]'s request is.
    pub(crate) fn post_trace_all(&self, on: bool) {
        if self.post_unless_closed(Posted::TraceAll(on)) {
            self.requests().set(crate::timer::BOUNDARY);
        }
    }
}

// Another thread posts it, so it holds no `ObjRef`.
const _: () = {
    const fn require_send<T: Send>() {}
    require_send::<Posted>();
};

/// A native call's completion, posted to the inbox by the thread that ran
/// the call, for the activity that made it.
pub(crate) struct Completed {
    pub(crate) activity: ActivityId,
    /// The call's native frame, as [`Interp::native_token`] names it: a call
    /// abandoned while it ran completes no later call of its activity.
    pub(crate) frame: u64,
    pub(crate) completion: correxxt_api::invoke::Completion,
}

/// A thread's request for the baton, for a callback or a native call's end.
pub(crate) struct Recall {
    pub(crate) by: Recaller,
    pub(crate) thread: std::thread::ThreadId,
    /// The stack that the callback may run on under the lend.
    pub(crate) stack: RecallStack,
    pub(crate) asks: Asks,
}

/// What a recall wants the baton for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Asks {
    /// To run Rexx code, or for what may wait.
    Run,
    /// For values only ([`correxxt_api::values::Need::Data`]).
    Data,
    /// To end the call, whose native code has returned: no Rexx code runs.
    End,
}

impl From<correxxt_api::values::Need> for Asks {
    fn from(need: correxxt_api::values::Need) -> Asks {
        match need {
            correxxt_api::values::Need::Data => Asks::Data,
            correxxt_api::values::Need::Run => Asks::Run,
        }
    }
}

/// The stack a recall identifies, with its reserve tied to that stack.
pub(crate) enum RecallStack {
    /// A pool thread, by the address of a local near the base of its stack.
    Pool(usize),
    /// A thread whose bounds have already been measured.
    Measured(StackBounds),
    /// No stack is known for Rexx code; only primitives may run.
    Unknown,
}

/// What serving a recall changed for its lend, which its end restores
/// ([`Interp::leave_recall`]).
pub(crate) struct RecallServed {
    /// The activity that ran before the lend.
    outgoing: ActivityId,
    /// The activity the lend runs, where it is not `outgoing`.
    activity: Option<ActivityId>,
    /// Whether the lend stopped an activity other than the one it runs
    /// ([`Activities::lends`](Strand::lends)).
    lent: bool,
    /// The temporaries' frame an attached activity's callback roots in.
    temps: Option<correxxt_core::FrameId>,
    /// How many calls counted as run below before the lend.
    counted: usize,
    /// Whether the lend is a callback through a thread context.
    callback: bool,
    /// What the recall asked for.
    asks: Asks,
    /// The stack bounds before the lend.
    stack: StackBounds,
}

/// Which activity runs while a recalled baton is lent.
pub(crate) enum Recaller {
    /// A pool thread running `activity`'s native call in the native frame
    /// `frame`, as [`Interp::native_token`] names it.
    Call { activity: ActivityId, frame: u64 },
    /// A thread running no native call of this interpreter's, calling back
    /// through the activity's thread context at this address.
    Context(usize),
}

/// A started activity's first step: the send `~start` asked for.
pub(crate) struct StartedSend {
    pub(crate) receiver: ObjRef,
    pub(crate) name: Vec<u8>,
    pub(crate) scope: Option<ObjRef>,
    pub(crate) args: Vec<Option<ObjRef>>,
    pub(crate) caller: Caller,
}

impl StartedSend {
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        out.push(self.receiver);
        out.extend(self.scope);
        out.extend(self.args.iter().flatten().copied());
        out.extend(self.caller.receiver());
    }
}

/// An activity that is not running.
pub(crate) struct Idle {
    pub(crate) activity: Activity,
    pub(crate) roots: ActivityRoots,
}

impl Idle {
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        self.activity.object_roots(out);
        out.extend(self.roots.iter());
    }
}

/// A new activity's first step.
pub(crate) enum First {
    /// The send `~start` asked for.
    Send(Box<StartedSend>),
    /// The rest of a replied method body, already on the activity's record.
    Reply,
}

/// Every activity but the running one, and what the scheduler knows of them.
pub(crate) struct Activities {
    /// The thread table every activity's context links. The first field, so
    /// that the interpreter reads as ended before the contexts drop.
    thread_table: correxxt_api::ffi::InterpreterTable,
    running: ActivityId,
    /// Indexed by [`ActivityId`]; `None` for the running activity and for a
    /// free handle.
    idle: Vec<Option<Box<Idle>>>,
    free: Vec<u32>,
    /// Woken and spawned activities, in arrival order.
    pub(crate) ready: VecDeque<ActivityId>,
    #[cfg(target_family = "wasm")]
    pub(crate) host: crate::session::asynchronous::Waits,
    /// Sleeping activities, earliest deadline first, then in the order they
    /// parked.
    sleepers: BinaryHeap<Reverse<(Instant, u64, ActivityId)>>,
    /// The order the next sleeper parks in.
    next_sleeper: u64,
    timers: FxHashMap<TimerId, Timer>,
    next_timer: u32,
    message_ids: FxHashMap<ObjRef, MessageId>,
    next_message: u32,
    senders: FxHashMap<ObjRef, ActivityId>,
    /// The parked activities waiting on each message, in the order they
    /// parked.
    waiters: FxHashMap<MessageId, Vec<ActivityId>>,
    /// The activity running the prologue of each package a load installed,
    /// for as long as that prologue runs.
    prologues: FxHashMap<crate::plan::ProgramId, ActivityId>,
    /// The parked activities waiting for each package's prologue to end, in
    /// the order they parked.
    prologue_waiters: FxHashMap<crate::plan::ProgramId, Vec<ActivityId>>,
    /// The parked activities waiting for a line of the session queue held in
    /// process, in the order they parked.
    queue_waiters: Vec<ActivityId>,
    /// The parked activities waiting for standard input's chunk in flight, in
    /// the order they parked.
    input_waiters: Vec<ActivityId>,
    /// The activity whose read of standard input waits for more of it: a read
    /// or count of standard input by any other activity waits until that read
    /// has answered, as on ooRexx, where the read holds the stream
    /// ([`Interp::input_held_by_other`]).
    input_owner: Option<ActivityId>,
    /// The parked activities waiting for a line of a queue the service holds,
    /// each with the token its reply is posted under. Not counted in flight:
    /// only another process may end such a wait, so a loop with nothing else
    /// to run idles for the post rather than refusing a wait, and a pinned
    /// wait it keeps going is still reported as stalled.
    service_waiters: Vec<(ActivityId, u64)>,
    /// Each activity delivering a trace line, by the activity that wrote the
    /// line, whose guards and mutexes it holds as its own
    /// (`r[instr.trace.delivery.owner]`).
    pub(crate) delivery_owners: FxHashMap<ActivityId, ActivityId>,
    /// A trace delivery just started, which the next pick runs before any
    /// other ready activity: the line is delivered before another runs.
    pub(crate) handoff: Option<ActivityId>,
    /// The thread contexts of ended activities that made a native call or
    /// ran a package hook, which an extension may have kept and which last
    /// until interpreter termination.
    retired: Vec<correxxt_api::ffi::ThreadContext>,
    /// The numbers of ended activities a new one takes first, oldest first: a
    /// pool of idle threads, whose threads keep their numbers, including none.
    pooled: VecDeque<Option<u32>>,
    /// Register frame arenas of ended activities, each with a block and no
    /// frame reserved, which a new activity adopts before it makes its own.
    /// An arena moves here only on the baton and only from an activity that
    /// has ended, so no two activities ever use one block at once.
    frame_arenas: Vec<FrameArena>,
    /// The last number assigned.
    last_number: u32,
    /// The next [`crate::NativeFrame`] number, wrapping: one counter for
    /// every activity, so a frame token names its call on one of them.
    next_native: u32,
    /// Failures kept by [`Interp::keep_late_failure`].
    late_failures: Vec<Failure>,
    /// The activities left for good as the process was forked.
    gone: rustc_hash::FxHashSet<ActivityId>,
    /// Native calls and blocking operations that have left their driver and
    /// whose completions have not been drained.
    in_flight: usize,
    /// The native frames of calls abandoned while they ran, by frame token
    /// ([`Interp::native_token`]), until their completions are drained.
    abandoned: Vec<(u64, Box<crate::NativeFrame>)>,
    /// An embedding instance's root call, by its activity and native frame,
    /// which waits until `Terminate`.
    root_call: Option<(ActivityId, u64)>,
    /// The lends that run an attached thread's callback.
    callbacks_lent: usize,
    /// The last token a blocking operation was posted under.
    next_block: u64,
    /// The tokens of blocking operations a halt abandoned, no longer in
    /// flight, until their ends are drained.
    abandoned_blocks: Vec<u64>,
    /// The guard locks, and what each parked activity waits on.
    pub(crate) guards: crate::guards::GuardTable,
    pub(crate) semaphores: crate::semaphores::Semaphores,
    /// The switches from one activity to another.
    switches: u64,
    /// Whether main's program has ended, so main waits for the others as an
    /// activity that has finished.
    main_finished: bool,
    /// Whether the program's end cannot make progress: nothing can wake
    /// another activity (Deviation 20), or no thread can run it.
    ended_stuck: bool,
    /// The attached activities filed ([`Interp::file_attached`]).
    attached: usize,
    /// The callbacks held while the innermost lend's callback runs, in the
    /// order they arrived, each with the guard lock it waits to be granted,
    /// and the attached activity queued for it, where it gave the baton back
    /// for one ([`Interp::retries_entry_guard`]).
    pub(crate) held: VecDeque<(Recall, Option<(crate::guards::GuardKey, ActivityId)>)>,
    /// The thread contexts whose callback gave the baton back to wait for a
    /// guard lock, each with that lock, until the callback's next recall.
    retrying: Vec<(usize, crate::guards::GuardKey)>,
    /// The scheduler's state on the strand of the baton in force.
    pub(crate) strand: Strand,
    /// The strands set aside, each to go on once its activity is ready
    /// ([`Interp::take_turn`]).
    parked: Vec<ParkedStrand>,
    /// How many strands were set aside, which numbers each.
    set_apart: u64,
    /// Once the run has ended and the interpreter only serves the calls still
    /// in flight ([`Interp::wind_down`]), the number of the last strand set
    /// aside before that. The interpreter has moved since, so the frames on
    /// those strands no longer reach it, and none of them may go on.
    left_behind: Option<u64>,
    /// How many lends for callbacks were made, on any strand.
    lends_made: u64,
    /// The running activity, while the loop that ran it until it came to
    /// rest picks the next one: its state is all in its record, so a callback
    /// served meanwhile need not stop it ([`Interp::enter_recall`]).
    parked_running: Option<ActivityId>,
    /// Whether what serves the held callbacks now leaves those of a call held,
    /// for a loop that stops no activity to serve them
    /// ([`Interp::file_completions`], [`Interp::run_others_from`]).
    leaves_callbacks: bool,
    /// Until when the callbacks held back for want of room stay so
    /// ([`Interp::holds_back`]), once one is.
    room_by: Option<Instant>,
    /// How many times a callback was held back for want of room and none had
    /// begun ([`Interp::await_room`]), for a test to see that it was.
    #[cfg(test)]
    held_back: u64,
    /// The thread whose held recalls of a callback of a blocked call are
    /// never served, so that it takes its vacancy back and withdraws them,
    /// for a test to see that it does ([`hold_call_recalls`]).
    #[cfg(test)]
    hold_call_recalls: Option<std::thread::ThreadId>,
    /// How many recalls a callback withdrew ([`Interp::withdraw_recall`]).
    #[cfg(test)]
    withdrawn: u64,
    /// The activities whose native call waits for a guard lock on its own
    /// thread, off the baton, each with what ends the wait as it drops
    /// ([`Interp::reserve_call_guard`]).
    call_waits: Vec<(ActivityId, correxxt_forks::answer::Giver<()>)>,
    /// The record of [`NOBODY`], while an activity runs.
    nobody: Option<Box<Idle>>,
    /// Whether the strand last put in force goes on because its activity
    /// was picked to run, rather than to pick again.
    resumed_woken: bool,
    /// The failure an activity's run on a strand no activity owns ended with,
    /// for the next loop of an activity that picks to answer.
    strand_failure: Option<Failure>,
}

/// The scheduler's state that lies on one strand of the baton
/// ([`crate::baton`]): what the Rust frames on the thread going on with it
/// hold, innermost last, and that thread's stack.
#[derive(Default)]
pub(crate) struct Strand {
    /// The activities whose loops of [`Interp::run_others`], or whose runs
    /// under a recall [`Interp::serve_recall`] serves, are on the Rust stack,
    /// outermost first, each with how its frames lie below the loops above.
    owners: Vec<(ActivityId, Below)>,
    /// Ready owners a loop could not run, each with the index in `owners` of
    /// the loop that set it aside; it goes back to the ready queue when that
    /// loop returns.
    set_aside: Vec<(ActivityId, usize)>,
    /// Those of the calls in flight whose run is below the running loop,
    /// under a callback, so that no loop above them can wait for their
    /// completions: each by its activity and native frame, once however
    /// many lends nest above it.
    runs_below: Vec<(ActivityId, u64)>,
    /// The level of the loop [`Interp::run_started_activities`] runs the
    /// other activities in at the program's end, while it does.
    end_level: Option<usize>,
    /// The native calls running with the baton vacated, innermost last.
    pub(crate) vacancies: Vec<Vacancy>,
    /// The lends of the baton to a callback ([`Interp::serve_recall`]),
    /// innermost last. Each lender runs again only once its lend has ended
    /// (Deviation 14).
    lends: Vec<Lend>,
    /// The recalls their own threads serve in a vacancy they claimed
    /// ([`Interp::serve_own_recall`]), innermost last, each with what its
    /// end restores and the guard lock it was granted.
    own_recalls: Vec<(
        Option<RecallServed>,
        Option<(crate::guards::GuardKey, ActivityId)>,
    )>,
    /// When the innermost callback wait that only an activity a lend stopped
    /// may end, or the innermost inverted wait that goes on, is reported on
    /// stderr, unless it has ended by then ([`Interp::report_stall`]).
    stall: Option<Stall>,
    /// The levels of the loops that pinned waits run, innermost last
    /// ([`Interp::pinned_wait`]).
    pinned_waits: Vec<usize>,
    /// Set by the loop of the innermost pinned wait where the waiting
    /// activity's halt request ends that wait ([`Interp::halt_ends_pinned_wait`]),
    /// and taken by the wait.
    halt_ended_wait: bool,
    /// The stack bounds measured for its thread, while it is set aside.
    stack: StackBounds,
    /// The vacated call whose vacancy it began with
    /// ([`Interp::serve_vacancy`]), by its activity and native frame.
    serves: Option<(ActivityId, u64)>,
    /// Whether [`Interp::run_unowned`] runs on it: the frames that end the
    /// program are then on another strand.
    #[cfg(unix)]
    pub(crate) unowned: bool,
    /// Whether the process was forked by the activity it runs, main, while it
    /// is `unowned`: it then ends the program
    /// ([`Interp::end_forked_program`]).
    #[cfg(unix)]
    pub(crate) ends_program: bool,
}

/// A strand set aside: its state, the thread that goes on with it, and the
/// activity whose pick to run puts it in force again, its frames lying on
/// that thread's stack.
struct ParkedStrand {
    /// Its number, which no other has.
    id: u64,
    strand: Strand,
    thread: std::thread::ThreadId,
    resume: ActivityId,
    /// Whether frames of `resume` lie on it; otherwise all its state is in
    /// its record, and only its loop is there, which goes on wherever it was
    /// run meanwhile.
    pinned: bool,
    /// For the strand of a vacated call that a thread serves, the call's
    /// native frame: its thread goes on only once the call has returned.
    returning: Option<u64>,
}

/// What a callback the baton is lent to does, which says what becomes of
/// another that arrives meanwhile.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// It runs between two of its clauses: the other is held.
    Runs,
    /// Its slice ended: the other gets a strand of its own, or stays held
    /// where there is none. Served on top it would stop this one where it may
    /// hold a guard lock the other needs.
    Yields,
    /// It waits: the other gets a strand of its own, or is served on top.
    Waits,
}

/// A lend of the baton to a callback: the activity it stopped, the one it
/// runs, and what that one does.
#[derive(Clone, Copy)]
struct Lend {
    lender: ActivityId,
    lendee: ActivityId,
    progress: Progress,
    /// How many lends of any strand were made before it.
    number: u64,
}

/// A callback's wait that only an activity a lend stopped may end, or a
/// pinned wait that is reported only once it is inverted, and when it is
/// reported.
#[derive(Clone, Copy)]
struct Stall {
    due: Instant,
    reason: ParkReason,
    /// The activity the callback's lend stopped, or `None` for a pinned wait
    /// that is reported only where it is inverted (Deviation 14), naming the
    /// activity below it that it keeps from running.
    lender: Option<ActivityId>,
    /// Whether it is a socket wait that polls its sockets on a short sleep
    /// ([`Interp::pinned_wait_retested`]), with no operation in flight.
    polled: bool,
}

/// How long a callback waits, for something only an activity a lend stopped
/// can give, or an inverted wait that is not refused goes on, before stderr
/// says so.
const STALL_REPORT: std::time::Duration = std::time::Duration::from_secs(5);

/// Milliseconds in a day: a timer's wait is whole days of this, then a
/// remainder.
pub(crate) const TIMER_DAY: std::time::Duration = std::time::Duration::from_secs(86_400);

/// Main's handle, which `Activities::new` gives the activity that runs the
/// program.
pub(crate) const MAIN: ActivityId = ActivityId(0);

/// What runs in place of an activity where a thread serving a vacancy picks
/// the next one ([`Interp::serve_vacancy`]): none of the frames on that
/// thread's stack is an activity's, so its loop outlives each activity it
/// runs. No table names it: its record, blank, is
/// [`Activities::nobody`] while an activity runs.
pub(crate) const NOBODY: ActivityId = ActivityId(u32::MAX);

/// The least room ([`StackBounds::host`]) that a program's main activity starts with
/// on a thread of the host's. Setting the library up takes most of it in a debug
/// build, and a release build needs less than half.
const MAIN_ROOM_LEAST: usize = 320 << 10;

/// Whether a thread of the host's, whose stack has `bytes` below `top` and is
/// used down to `here`, has room for a program's main activity.
pub(crate) fn host_stack_holds_a_run(top: usize, bytes: usize, here: usize) -> bool {
    StackBounds::host(top, bytes).room >= top.saturating_sub(here) + MAIN_ROOM_LEAST
}

/// The Rust stack kept free below the deepest point
/// [`Interp::stack_exhausted`] admits, for the work between two of its
/// checks and the raise of 11.1. A JavaScript engine keeps the module's calls
/// on a stack of its own, of about 1 MiB, which a recursion can fill three
/// times as fast as the one measured here, so WebAssembly admits 256 KiB.
const STACK_MARGIN: usize = if cfg!(target_family = "wasm") {
    crate::INTERPRETER_STACK_BYTES - 256 * 1024
} else {
    32 * 1024 * 1024
};

/// [`STACK_MARGIN`] for a pool thread, whose stack is a third of the interpreter
/// thread's. Half of it is there for the C code that a handler of 11.1 calls.
const POOL_STACK_MARGIN: usize = 2 * 1024 * 1024;

/// The measured bounds of one thread's stack. Its recovery ceiling is saved
/// with its current admission limit, including when a callback lends the
/// baton or a strand is set aside. Recovery never admits more than half
/// that stack's own reserve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StackBounds {
    base: usize,
    room: usize,
    recovery_room: usize,
}

impl StackBounds {
    /// The initial, unmeasured stack for runs without a stack limit.
    pub(crate) const UNBOUNDED: Self = Self {
        base: 0,
        room: usize::MAX,
        recovery_room: usize::MAX,
    };

    fn measured(base: usize, bytes: usize, reserve: usize) -> Self {
        let room = bytes.saturating_sub(reserve);
        Self {
            base,
            room,
            recovery_room: if room == 0 { 0 } else { room + reserve / 2 },
        }
    }

    /// An interpreter thread made with a known stack size.
    fn owned(base: usize, bytes: usize) -> Self {
        Self::measured(base, bytes, STACK_MARGIN)
    }

    /// A pool thread made with a known stack size.
    fn pooled(base: usize, bytes: usize) -> Self {
        Self::measured(base, bytes, POOL_STACK_MARGIN)
    }

    /// A thread of the host's, which keeps a quarter of its own stack free.
    pub(crate) fn host(top: usize, bytes: usize) -> Self {
        Self::measured(top, bytes, bytes / 4)
    }

    /// A callback without a known stack admits no Rexx code.
    fn unknown(base: usize) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn room(self) -> usize {
        self.room
    }

    /// Admit half the reserve at most, even if already widened by a caller.
    fn admit_recovery(&mut self) {
        if self.room != 0 {
            self.room = self.recovery_room;
        }
    }
}

/// The memory that must be free, past the new activity's first frames, for a
/// start to go ahead ([`room_to_run`]).
const START_HEADROOM: usize = 16 * 1024 * 1024;

/// Whether the allocator still has [`START_HEADROOM`] to give: asked by
/// allocating that much and freeing it at once, so that a start under an
/// address-space limit is refused while the activities already running, and
/// the condition it raises, still have room for what they allocate. The pages
/// are never touched, so on a system that maps them lazily the question costs
/// no memory.
fn room_to_run() -> bool {
    let mut headroom = Vec::<u8>::new();
    let room = headroom.try_reserve_exact(START_HEADROOM).is_ok();
    // Kept from the optimizer, which may otherwise drop an allocation nothing reads.
    std::hint::black_box(&headroom);
    room
}

/// An ended activity is pooled while the pool holds no more than this.
const MAX_POOLED: usize = 5;

/// The most frame arenas the pool holds. Each keeps one block of at most
/// [`FrameBlock::DEFAULT`]'s size, so the pool's memory is bounded whatever
/// block size an embedding picks.
const MAX_POOLED_ARENAS: usize = 4;

impl Activities {
    /// Pools the frame arena of the ended activity whose roots are `roots`,
    /// where it can serve another ([`ActivityRoots::take_idle_frames`]) and
    /// its block is no larger than [`FrameBlock::DEFAULT`].
    fn pool_frames(&mut self, roots: &mut ActivityRoots) {
        if self.frame_arenas.len() < MAX_POOLED_ARENAS
            && roots.frames().size().cells() <= FrameBlock::DEFAULT.cells()
            && roots.frames().allocated_cells() <= FrameBlock::DEFAULT.cells()
            && let Some(arena) = roots.take_idle_frames()
        {
            self.frame_arenas.push(arena);
        }
    }

    /// Drops the sender and waiter-identity records of messages `live` no
    /// longer answers for.
    pub(crate) fn prune_messages(&mut self, live: impl Fn(ObjRef) -> bool) {
        self.senders.retain(|message, _| live(*message));
        self.message_ids.retain(|message, _| live(*message));
    }

    /// Every message a sender or waiter-identity record is keyed by.
    #[cfg(test)]
    pub(crate) fn message_rows(&self) -> impl Iterator<Item = ObjRef> + '_ {
        self.senders.keys().chain(self.message_ids.keys()).copied()
    }

    /// The table of an interpreter whose activities' thread contexts link
    /// `thread_table`.
    pub(crate) fn new(thread_table: correxxt_api::ffi::InterpreterTable) -> Activities {
        Activities {
            running: MAIN,
            idle: vec![None],
            free: Vec::new(),
            ready: VecDeque::new(),
            #[cfg(target_family = "wasm")]
            host: Default::default(),
            sleepers: BinaryHeap::new(),
            next_sleeper: 0,
            timers: FxHashMap::default(),
            next_timer: 0,
            message_ids: FxHashMap::default(),
            next_message: 0,
            senders: FxHashMap::default(),
            waiters: FxHashMap::default(),
            prologues: FxHashMap::default(),
            prologue_waiters: FxHashMap::default(),
            queue_waiters: Vec::new(),
            input_waiters: Vec::new(),
            input_owner: None,
            service_waiters: Vec::new(),
            delivery_owners: FxHashMap::default(),
            handoff: None,
            retired: Vec::new(),
            thread_table,
            pooled: VecDeque::new(),
            frame_arenas: Vec::new(),
            last_number: 0,
            next_native: 0,
            late_failures: Vec::new(),
            gone: rustc_hash::FxHashSet::default(),
            in_flight: 0,
            abandoned: Vec::new(),
            root_call: None,
            callbacks_lent: 0,
            next_block: 0,
            abandoned_blocks: Vec::new(),
            guards: crate::guards::GuardTable::default(),
            semaphores: crate::semaphores::Semaphores::default(),
            switches: 0,
            main_finished: false,
            ended_stuck: false,
            attached: 0,
            held: VecDeque::new(),
            retrying: Vec::new(),
            strand: Strand::default(),
            parked: Vec::new(),
            set_apart: 0,
            left_behind: None,
            lends_made: 0,
            parked_running: None,
            leaves_callbacks: false,
            room_by: None,
            #[cfg(test)]
            held_back: 0,
            #[cfg(test)]
            hold_call_recalls: HOLD_CALL_RECALLS
                .with(std::cell::Cell::get)
                .then(|| std::thread::current().id()),
            #[cfg(test)]
            withdrawn: 0,
            call_waits: Vec::new(),
            nobody: None,
            resumed_woken: false,
            strand_failure: None,
        }
    }

    /// The switches from one activity to another so far.
    pub(crate) fn switches(&self) -> u64 {
        self.switches
    }

    /// The handles the table has made, free ones included.
    pub(crate) fn handles(&self) -> usize {
        self.idle.len()
    }

    /// The running activity's offset in the table.
    pub(crate) fn running_index(&self) -> usize {
        self.running.index()
    }

    /// Puts `activity` at the back of the ready queue unless it is ready
    /// already: a second entry would end the next park it makes.
    fn make_ready(&mut self, activity: ActivityId) {
        // Only the strand in force has any set aside ([`Activities::put_back`]).
        if !self.ready.contains(&activity)
            && !(self.strand.set_aside.iter()).any(|(set, _)| *set == activity)
        {
            self.ready.push_back(activity);
        }
    }

    /// Puts the activities that the loops from `level` of the strand in force
    /// set aside back at the front of the ready queue: whether there were any.
    fn put_back(&mut self, level: usize) -> bool {
        let Activities { strand, ready, .. } = self;
        let mine = (strand.set_aside.iter())
            .position(|&(_, by)| by >= level)
            .unwrap_or(strand.set_aside.len());
        let any = mine < strand.set_aside.len();
        for (activity, _) in strand.set_aside.drain(mine..).rev() {
            ready.push_front(activity);
        }
        any
    }

    /// Takes the record of `activity`, idle, out of the table.
    fn take_idle(&mut self, activity: ActivityId) -> Option<Box<Idle>> {
        if activity == NOBODY {
            return self.nobody.take();
        }
        self.idle[activity.index()].take()
    }

    /// Files `idle` as the record of `activity`, which is not running.
    fn file_idle(&mut self, activity: ActivityId, idle: Box<Idle>) {
        if activity == NOBODY {
            self.nobody = Some(idle);
        } else {
            self.idle[activity.index()] = Some(idle);
        }
    }

    /// Every activity that is not running, with its handle.
    pub(crate) fn idle_activities(&self) -> impl Iterator<Item = (ActivityId, &Activity)> {
        (0..)
            .zip(&self.idle)
            .filter_map(|(index, idle)| Some((ActivityId(index), &idle.as_ref()?.activity)))
    }

    /// Records on the strand in force a lend for a callback of `lendee`, which
    /// runs and stops `lender`.
    fn push_lend(&mut self, lender: ActivityId, lendee: ActivityId) {
        self.strand.lends.push(Lend {
            lender,
            lendee,
            progress: Progress::Runs,
            number: self.lends_made,
        });
        self.lends_made += 1;
    }

    /// How many lends for callbacks were made, on any strand.
    pub(crate) fn lends_made(&self) -> u64 {
        self.lends_made
    }

    /// Has the thread of `activity`'s native call wait on the answer, until
    /// [`Activities::end_call_wait`].
    pub(crate) fn begin_call_wait(
        &mut self,
        activity: ActivityId,
    ) -> correxxt_forks::answer::Awaited<()> {
        let (ends, waits) = correxxt_forks::answer::answer();
        self.call_waits.push((activity, ends));
        waits
    }

    /// Ends the wait of `activity`'s native call, answering whether it had
    /// one.
    pub(crate) fn end_call_wait(&mut self, activity: ActivityId) -> bool {
        let at = (self.call_waits.iter()).position(|(waiting, _)| *waiting == activity);
        at.is_some_and(|at| {
            self.call_waits.swap_remove(at);
            true
        })
    }

    /// The strand in force and those set aside.
    fn strands(&self) -> impl Iterator<Item = &Strand> {
        std::iter::once(&self.strand).chain(self.parked.iter().map(|parked| &parked.strand))
    }

    /// How many strands are set aside at a wait, rather than for a vacated
    /// call to return on.
    fn waits_set_aside(&self) -> usize {
        (self.parked.iter())
            .filter(|parked| parked.returning.is_none())
            .count()
    }

    /// Where the strand set aside is below a loop of which `activity`'s
    /// frames lie, so that it goes on only once that loop's wait has ended;
    /// `None` where they lie below none.
    fn buried_on(&self, activity: ActivityId) -> Option<usize> {
        (self.parked.iter()).rposition(|parked| {
            parked.resume != activity
                && (parked.strand.owners.iter())
                    .any(|&(owner, below)| owner == activity && below != Below::Free)
        })
    }

    /// The record of `activity`'s native call in the native frame `frame`
    /// that runs with the baton vacated, on whichever strand its thread's
    /// frames lie.
    fn vacancy(&self, activity: ActivityId, frame: u64) -> Option<&Vacancy> {
        self.strands()
            .flat_map(|strand| strand.vacancies.iter())
            .find(|vacancy| vacancy.activity == activity && vacancy.frame == frame)
    }

    /// [`Activities::vacancy`], mutably.
    fn vacancy_mut(&mut self, activity: ActivityId, frame: u64) -> Option<&mut Vacancy> {
        let Activities { strand, parked, .. } = self;
        std::iter::once(strand)
            .chain(parked.iter_mut().map(|parked| &mut parked.strand))
            .flat_map(|strand| strand.vacancies.iter_mut())
            .find(|vacancy| vacancy.activity == activity && vacancy.frame == frame)
    }

    /// The calls in flight whose run lies below a loop of any strand, under
    /// a callback ([`Strand::runs_below`]).
    fn runs_below(&self) -> usize {
        // The root call lies below the lends of every strand, and counts once.
        let calls: std::collections::BTreeSet<_> = (self.strands())
            .flat_map(|strand| &strand.runs_below)
            .collect();
        calls.len()
    }

    /// [`crate::activity::Activity::running_programs`] of every activity
    /// that is not running: the only holder of a method that unset its own
    /// entry and is parked in `GUARD WHEN` on a started activity.
    pub(crate) fn running_programs(&self, out: &mut Vec<crate::plan::ProgramId>) {
        for idle in self.idle.iter().flatten() {
            idle.activity.running_programs(out);
        }
    }

    /// [`crate::activity::Activity::for_each_activation_mut`] for every
    /// activity that is not running.
    pub(crate) fn for_each_activation_mut(
        &mut self,
        visit: &mut impl FnMut(&mut crate::activation::Activation),
    ) {
        for idle in self.idle.iter_mut().flatten() {
            idle.activity.for_each_activation_mut(visit);
        }
    }

    /// [`Activity::running_bodies`] for every activity that is not running.
    pub(crate) fn running_bodies(&self, out: &mut Vec<(crate::plan::ProgramId, Option<usize>)>) {
        for idle in self.idle.iter().flatten() {
            idle.activity.running_bodies(out);
        }
    }

    /// [`Activity::running_methods`] for every activity that is not running.
    pub(crate) fn running_methods(&self, out: &mut Vec<correxxt_classes::MethodId>) {
        for idle in self.idle.iter().flatten() {
            idle.activity.running_methods(out);
        }
    }

    /// Appends every `ObjRef` an activity that is not running holds.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        for failure in &self.late_failures {
            if let Failure::Exited(value) = failure {
                out.extend(*value);
            }
        }
        for idle in self.idle.iter().flatten() {
            idle.object_roots(out);
        }
        for (_, frame) in &self.abandoned {
            frame.object_roots(out);
        }
        for timer in self.timers.values() {
            out.extend(
                timer
                    .pending
                    .iter()
                    .flat_map(|(receiver, scope, _)| [*receiver, *scope]),
            );
            out.extend(
                timer
                    .waiters
                    .iter()
                    .flat_map(|waiter| [waiter.receiver, waiter.scope]),
            );
        }
        self.semaphores.object_roots(out);
    }

    /// The identity `message`'s waiters park under.
    pub(crate) fn message_id(&mut self, message: ObjRef) -> MessageId {
        let next = &mut self.next_message;
        *self.message_ids.entry(message).or_insert_with(|| {
            *next += 1;
            MessageId(*next)
        })
    }

    /// Whether a native call or a blocking operation is in flight.
    /// Holds the native frame of a call abandoned while it ran, named by the
    /// frame token `token`, until its completion is drained.
    pub(crate) fn keep_abandoned(&mut self, token: u64, frame: Box<crate::NativeFrame>) {
        self.abandoned.push((token, frame));
    }

    /// The native frame [`Activities::keep_abandoned`] holds for `token`.
    pub(crate) fn take_abandoned(&mut self, token: u64) -> Option<Box<crate::NativeFrame>> {
        let row = self.abandoned.iter().position(|(held, _)| *held == token)?;
        Some(self.abandoned.swap_remove(row).1)
    }

    /// What keeps a forked process from going on with the main activity alone, as the end of a
    /// sentence. `None` where main runs, with none of its frames above another's and none waiting
    /// on another thread.
    #[cfg(unix)]
    pub(crate) fn fork_bar(&self) -> Option<&'static str> {
        let strand = &self.strand;
        if self.running != MAIN {
            Some("in an activity other than the main one")
        } else if !strand.lends.is_empty()
            || !strand.vacancies.is_empty()
            || !strand.runs_below.is_empty()
            || !self.held.is_empty()
            || self.callbacks_lent != 0
        {
            Some("while native code calls the program")
        } else if !strand.owners.is_empty() {
            Some("while another activity waits below it on the same thread")
        } else {
            None
        }
    }

    /// Leaves every activity but the running one where it is for good, in a forked process: it
    /// keeps its objects and its locks, and nothing readies it.
    #[cfg(unix)]
    pub(crate) fn leave_others(&mut self) {
        // Frames on the threads that are gone. A native call or a request that another activity
        // waits for has main run on a thread of the pool meanwhile, and the frames that end the
        // program are among them.
        self.parked.clear();
        self.strand.serves = None;
        self.strand.ends_program = self.strand.unowned;
        self.ready.clear();
        self.sleepers.clear();
        self.timers.clear();
        self.waiters.clear();
        self.prologue_waiters.clear();
        self.queue_waiters.clear();
        self.input_waiters.clear();
        self.input_owner = None;
        self.service_waiters.clear();
        self.handoff = None;
        self.in_flight = 0;
        for at in 0..self.idle.len() {
            if let Some(idle) = &mut self.idle[at] {
                crate::builtin::rxsock::leave_external(&mut idle.activity);
                let activity = ActivityId(u32::try_from(at).expect("a handle"));
                self.guards.withdraw(activity);
                self.gone.insert(activity);
            }
        }
    }

    /// Whether an activity left for good as the process was forked holds a lock of `object`.
    pub(crate) fn left_in(&self, object: ObjRef) -> bool {
        !self.gone.is_empty()
            && (self.guards.holders(object)).any(|holder| self.gone.contains(&holder))
    }

    /// Ends the next wait with `failure`.
    #[cfg(unix)]
    pub(crate) fn end_wait_with(&mut self, failure: Failure) {
        self.strand_failure = Some(failure);
    }

    pub(crate) fn in_flight(&self) -> bool {
        self.in_flight > 0
    }

    /// Whether an attached activity is filed that its thread has not detached.
    pub(crate) fn any_attached(&self) -> bool {
        self.attached > 0
    }

    /// Whether no message is held or to be sent again, and no call is in flight but those a
    /// lend's callback runs above (`r[conc.locks.deviation.14]`).
    fn nothing_held_or_in_flight(&self) -> bool {
        self.nothing_held_or_in_flight_but(0)
    }

    /// [`Activities::nothing_held_or_in_flight`], with `besides` more calls
    /// or blocking operations in flight.
    fn nothing_held_or_in_flight_but(&self, besides: usize) -> bool {
        self.in_flight == self.runs_below() + besides
            && self.held.is_empty()
            && self.retrying.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn retired(&self) -> &[correxxt_api::ffi::ThreadContext] {
        &self.retired
    }
}

/// How an owner's frames lie below the loops above it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Below {
    /// Its state is all in its record: a loop above may run it.
    Free,
    /// It waits from Rust frames that stay live below the loops above.
    Buried,
    /// Buried in the middle of a run, which a recall served at one of its
    /// clause boundaries interrupted: it runs on once that recall's lend
    /// returns, parked on nothing.
    Interrupted,
}

/// Where a drain of the inbox finds the running activity.
#[derive(Clone, Copy)]
pub(crate) enum DrainAt {
    /// At a clause boundary in the middle of its run, which goes on once the
    /// drain returns.
    MidRun,
    /// Stopped: a loop's own activity, parked, or ready where it yields
    /// mid-run to a round of the others (a pinned yield, or the yield after a
    /// notifier's failure), its frames buried below that round; or one a loop
    /// ran that has parked, ended or come to its slice's end. A recall served
    /// here marks the activity it runs above as buried, which a loop above
    /// sets aside while it is ready.
    Stopped,
}

/// How a loop of [`Interp::run_others`] ended.
enum Waited {
    /// The activity it set aside is ready.
    Woken,
    /// Nothing it can run is ready; `inverted` where an activity is ready
    /// that only a loop below it can run, or a recall below it interrupted
    /// one.
    Blocked { inverted: bool },
}

/// How a run of the running activity stopped.
enum Stopped {
    /// Parked, or at the back of the ready queue with its slice over.
    Parked,
    Ended,
}

/// The deterministic switch mode in force, and the clauses counted under it.
pub(crate) struct Switch {
    mode: SwitchMode,
    clauses: u64,
}

/// A checked answer and its clause charge. Only the loop that selected
/// the send needs this, for the duration of one switch.
type HostReturn = (crate::builtin::LocalResult, u32);

/// What the driver asks of whatever runs the interpreter's activities.
pub(crate) trait Scheduler {
    /// Files `idle`, a record [`Interp::new_activity`] made, as ready.
    fn spawn(&mut self, idle: Box<Idle>) -> ActivityId;
    /// Runs the running activity, a started one, until it parks, which
    /// answers `true`, or ends.
    fn run_until_park(&mut self, local: Option<HostReturn>) -> Result<bool, Failure>;
    /// Registers the running activity as waiting for `reason`.
    fn park(&mut self, reason: ParkReason);
    /// Moves a parked activity to the back of the ready queue.
    fn unpark(&mut self, activity: ActivityId);
    /// Puts the running activity, whose slice is over, at the back of the
    /// ready queue.
    fn yield_at_slice(&mut self);
    /// Stops every activity's driver for a collection: with the one thread
    /// holding the baton running a driver, that is holding the baton.
    fn stop_the_world(&self);
    /// Runs the native call the running activity, parked for it, prepared,
    /// off the baton: on a pool thread, which this
    /// thread lends the baton to while it enters the call, or, where the pool
    /// is configured inline, here on the baton. Its completion is posted.
    /// A spawn failure wakes the original continuation without starting it.
    fn exit_for_native(&mut self);
    /// Runs `block`, a blocking operation of the running activity's that
    /// touches no island value, on a pool thread, which posts what it ended
    /// with under the token answered. The worker was reserved before the
    /// command child was started.
    fn exit_for_block(
        &mut self,
        block: crate::command::Block,
        worker: crate::command::ReservedWorker,
    ) -> u64;
    /// Posts `completion`, of `activity`'s native call in the native frame
    /// `frame`, to `inbox` for the baton's holder to drain; it touches
    /// nothing else.
    fn post_completion(
        inbox: &crate::timer::Inbox<crate::timer::Posted>,
        activity: ActivityId,
        frame: u64,
        completion: correxxt_api::invoke::Completion,
    ) where
        Self: Sized;
}

impl Scheduler for Interp {
    fn spawn(&mut self, idle: Box<Idle>) -> ActivityId {
        self.guards_go_live(None);
        // The spawner is numbered.
        self.activity_number();
        let table = &mut self.activities;
        let id = match table.free.pop() {
            Some(index) => ActivityId(index),
            None => {
                table.idle.push(None);
                ActivityId(u32::try_from(table.idle.len() - 1).expect("fewer than 2^32 activities"))
            }
        };
        table.idle[id.index()] = Some(idle);
        table.ready.push_back(id);
        if self.sim.is_some() {
            self.sim_spawned(id.index());
        }
        self.watch_vacancies_awaiting_others();
        id
    }

    fn run_until_park(&mut self, local: Option<HostReturn>) -> Result<bool, Failure> {
        let ended = match self.run_started(local) {
            Ok(Stopped::Parked) => {
                self.exit_if_awaited();
                return Ok(true);
            }
            Ok(Stopped::Ended) => self.run_ending_uninits(),
            Err(failure) => Err(failure),
        };
        self.release_ended_mutexes();
        ended.map(|()| false)
    }

    fn park(&mut self, reason: ParkReason) {
        let running = self.activities.running;
        let table = &mut self.activities;
        self.activity.woken_by_halt = false;
        self.activity.semaphore_wait = None;
        self.activity.parked_block = None;
        self.activity.parked_socket = None;
        match reason {
            ParkReason::Guard(_) => {}
            ParkReason::GuardWhen => self.activity.when_parked = true,
            ParkReason::MessageResult(id) | ParkReason::MessageWait(id) => {
                table.waiters.entry(id).or_default().push(running);
                table
                    .guards
                    .set_waiting(running, crate::guards::Waiting::Message(id));
            }
            ParkReason::Prologue(id) => {
                table.prologue_waiters.entry(id).or_default().push(running);
                table
                    .guards
                    .set_waiting(running, crate::guards::Waiting::Prologue(id));
            }
            ParkReason::QueueLine { service: false } => {
                self.activity.asleep = None;
                table.queue_waiters.push(running);
            }
            ParkReason::Input => {
                self.activity.asleep = None;
                table.input_waiters.push(running);
            }
            ParkReason::QueueLine { service: true } => {
                self.activity.asleep = None;
                match self.service_wait_state() {
                    // Its reply landed before the park: woken at once.
                    Some((_, true)) | None => self.unpark(running),
                    Some((token, false)) => {
                        self.activities.service_waiters.push((running, token));
                    }
                }
            }
            ParkReason::Sleep { deadline } => {
                table.next_sleeper += 1;
                table
                    .sleepers
                    .push(Reverse((deadline, table.next_sleeper, running)));
                self.activity.asleep = Some(table.next_sleeper);
            }
            ParkReason::Timer { deadline, cancel } => {
                table.next_sleeper += 1;
                let order = table.next_sleeper;
                table.sleepers.push(Reverse((deadline, order, running)));
                if let Some(timer) = table.timers.get_mut(&cancel)
                    && let Some((receiver, scope, days_end)) = timer.pending.take()
                {
                    timer.waiters.push(TimerWaiter {
                        activity: running,
                        order,
                        receiver,
                        scope,
                        days_end,
                    });
                }
            }
            #[cfg(target_family = "wasm")]
            ParkReason::Host => {}
            ParkReason::Native => {}
            ParkReason::Block => {
                self.activity.parked_block = self.activity.blocked.innermost_token()
            }
            #[cfg(any(unix, windows))]
            ParkReason::Socket => match crate::builtin::rxsock::helper_state(&self.activity) {
                // Its end was drained before the park: woken at once.
                Some((_, true)) | None => self.unpark(running),
                Some((token, false)) => self.activity.parked_socket = Some(token),
            },
            ParkReason::Semaphore(wait) => {
                let order = wait.deadline.map(|deadline| {
                    table.next_sleeper += 1;
                    let order = table.next_sleeper;
                    table.sleepers.push(Reverse((deadline, order, running)));
                    order
                });
                self.activity.semaphore_wait = Some(order);
                if !matches!(wait.kind, crate::semaphores::WaitKind::Poll(_)) {
                    table.semaphores.enqueue(
                        wait.key,
                        crate::semaphores::Waiter {
                            activity: running,
                            order,
                        },
                    );
                }
            }
        }
        self.wake_for_pending_halt();
    }

    fn unpark(&mut self, activity: ActivityId) {
        self.activities.guards.woken(activity);
        self.activities.make_ready(activity);
    }

    fn yield_at_slice(&mut self) {
        let running = self.activities.running;
        self.activities.ready.push_back(running);
    }

    fn stop_the_world(&self) {
        assert!(
            self.baton.held_here(),
            "a collection on a thread not holding the interpreter's baton"
        );
    }

    fn exit_for_native(&mut self) {
        if self.stress_collect {
            self.collect_now();
        }
        if self.activity.native_call.is_none() {
            return;
        }
        let simulated = self.sim_native_pool();
        let worker = match self.pool.reserve_native() {
            Ok(worker) => worker,
            Err(failure) => {
                self.activity
                    .native_call
                    .as_mut()
                    .expect("prepared call")
                    .spawn_failed(failure);
                self.unpark(self.activities.running);
                return;
            }
        };
        let park = self.activity.native_park.take();
        let Some(record) = self.activity.native_call.as_mut() else {
            self.activity.native_park = park;
            return;
        };
        let (mut call, frame, pending) = record.leave(park);
        #[cfg(test)]
        NATIVE_EXITS.with(|exits| exits.set(exits.get() + 1));
        self.activities.in_flight += 1;
        let thread = self.thread_context();
        let baton = crate::sync::Arc::clone(&self.baton);
        let inbox = self.timer.inbox();
        let activity = self.activities.running;
        if let Some(worker) = worker {
            let to = worker.thread();
            let pooled = crate::dispatch::library::PooledCall::new(
                call, thread, frame, pending, activity, &baton,
            );
            let lent = crate::sync::Arc::clone(&baton);
            let simulation = simulated.then(|| crate::sync::Arc::new(crate::timer::Inbox::new()));
            let posts = simulation.clone().unwrap_or(inbox);
            let bound = self.sim_block_bound();
            worker.run(Box::new(move || {
                pool::posting_panics(&posts, &lent, || pooled.run(&posts, bound));
            }));
            baton.lend(to, crate::island::Island::of(self));
            if let Some(inbox) = simulation {
                self.await_simulated_native(&inbox);
                self.pool.wait_for_return(to);
            }
            return;
        }
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        self.activities.strand.runs_below.push((activity, frame));
        let watch = self.sim_watch_native();
        let pending = call.run(frame, pending, self, &baton, &thread, |completion| {
            Self::post_completion(&inbox, activity, frame, completion);
        });
        if let Some(watch) = watch {
            self.sim_end_watch(watch);
        }
        self.activities.strand.runs_below.pop();
        pin_leave!(self);
        if let Some(record) = self.activity.native_call.as_mut() {
            self.activity.native_park = record.back(call, pending);
        }
    }

    fn exit_for_block(
        &mut self,
        block: crate::command::Block,
        worker: crate::command::ReservedWorker,
    ) -> u64 {
        self.activities.in_flight += 1;
        self.activities.next_block += 1;
        let token = self.activities.next_block;
        let inbox = self.timer.inbox();
        let baton = crate::sync::Arc::clone(&self.baton);
        let activity = self.activities.running;
        worker.run(Box::new(move || {
            pool::posting_panics(&inbox, &baton, || {
                let ended = crate::signal::unblocked(|| {
                    block.stream(&|piece, bytes| {
                        inbox.post(match piece {
                            crate::command::Piece::Out => Posted::Output {
                                error: false,
                                bytes,
                            },
                            crate::command::Piece::Err => Posted::Output { error: true, bytes },
                            crate::command::Piece::Captured => Posted::Captured {
                                activity,
                                token,
                                error: false,
                                bytes,
                            },
                            crate::command::Piece::CapturedError => Posted::Captured {
                                activity,
                                token,
                                error: true,
                                bytes,
                            },
                        });
                    })
                });
                inbox.post(Posted::Unblocked {
                    activity,
                    token,
                    ended,
                });
            });
        }));
        token
    }

    fn post_completion(
        inbox: &crate::timer::Inbox<crate::timer::Posted>,
        activity: ActivityId,
        frame: u64,
        completion: correxxt_api::invoke::Completion,
    ) {
        inbox.post(Posted::Completed(Completed {
            activity,
            frame,
            completion,
        }));
    }
}

/// The clauses an activation runs before it may give up the kernel.
const DELIVERY_YIELD_CLAUSES: u32 = 50;

/// The slices that fall due while a trace delivery holds a guard, with another
/// activity ready, before the delivery is refused as an inverted wait, or,
/// where waits are not refused as unending, reported on stderr. The bound lies
/// well past the slices a destination that is doing work takes.
const GUARDED_DELIVERY_SLICES: u32 = 250;

impl Interp {
    /// Registers a wait for `polls` until `deadline` with the process's
    /// socket reactor ([`crate::builtin::rxsock_wait`]) for the running
    /// activity, and answers the token its end is posted under
    /// ([`Posted::SocketWaited`]) and the registration; `None` where there
    /// is no reactor to take it. Counted in flight like a pool thread's
    /// wait, so [`Interp::wind_down`] waits for its end, which a
    /// cancellation posts too.
    #[cfg(any(unix, windows))]
    pub(crate) fn register_socket_wait(
        &mut self,
        polls: &[crate::builtin::rxsock_sys::PollRequest],
        deadline: Option<std::time::Instant>,
    ) -> Option<(u64, crate::builtin::rxsock_wait::Wait)> {
        let token = self.activities.next_block + 1;
        let inbox = self.timer.inbox();
        let activity = self.activities.running;
        let registered = crate::builtin::rxsock_wait::register(
            polls,
            deadline,
            Box::new(move || inbox.post(Posted::SocketWaited { activity, token })),
        )
        .ok()?;
        self.activities.next_block = token;
        self.activities.in_flight += 1;
        Some((token, registered))
    }

    /// Runs `wait` on `worker`, a pool thread, for the running activity,
    /// and answers the token its end is posted under
    /// ([`Posted::SocketWaited`]).
    #[cfg(any(unix, windows))]
    pub(crate) fn exit_for_socket_wait(
        &mut self,
        worker: Worker,
        wait: Box<dyn FnOnce() + Send>,
    ) -> u64 {
        self.activities.in_flight += 1;
        self.activities.next_block += 1;
        let token = self.activities.next_block;
        let inbox = self.timer.inbox();
        let baton = crate::sync::Arc::clone(&self.baton);
        let activity = self.activities.running;
        worker.run(Box::new(move || {
            pool::posting_panics(&inbox, &baton, || {
                wait();
                inbox.post(Posted::SocketWaited { activity, token });
            });
        }));
        token
    }

    /// A record for a new activity, with an arena of the running one's block
    /// size and no frame reserved, a pooled one where there is one, and the
    /// oldest pooled number.
    pub(crate) fn new_activity(&mut self) -> Box<Idle> {
        self.activity_record(true)
    }

    /// [`Interp::new_activity`] for a start, which raises `SYNTAX 48.1` where
    /// the initial register block or start headroom cannot be reserved, as a
    /// thread that cannot be created does (`r[class.message.start.memory]`).
    pub(crate) fn new_started_activity(&mut self) -> Result<Box<Idle>, Failure> {
        let idle = self.activity_record(true);
        if idle.roots.frames().try_allocate_first() && room_to_run() {
            return Ok(idle);
        }
        self.unused_activity(idle);
        Err(pool::spawn_failed())
    }

    /// Gives back the pooled number of an activity record made and never
    /// started, so that the next activity is numbered as if it had never
    /// been made.
    pub(crate) fn unused_activity(&mut self, idle: Box<Idle>) {
        if let Some(number) = idle.activity.number {
            self.activities.pooled.push_front(Some(number));
        }
    }

    /// A record for a new activity, as [`Interp::new_activity`] makes one but
    /// taking no pooled number: one that delivers a trace line
    /// (`r[instr.trace.delivery.thread]`).
    pub(crate) fn unnumbered_activity(&mut self) -> Box<Idle> {
        self.activity_record(false)
    }

    fn activity_record(&mut self, pooled: bool) -> Box<Idle> {
        let mut activity = Activity::new();
        if pooled {
            activity.number = self.activities.pooled.pop_front().flatten();
        }
        #[cfg(feature = "sharing")]
        {
            activity.sharing_tag = self.heap.sharing_tag();
        }
        let mut roots = ActivityRoots::new();
        let size = self.roots.activity().frames().size();
        // A pooled arena of another size is dropped, so none keeps a slot it
        // cannot serve from.
        match self.activities.frame_arenas.pop() {
            Some(arena) if arena.size() == size => roots.adopt_frames(arena),
            _ => roots.set_frame_block(size),
        }
        #[cfg(test)]
        if roots.frames().blocks() != 0 {
            ADOPTED_ARENAS.with(|adopted| adopted.set(adopted.get() + 1));
        }
        Box::new(Idle { activity, roots })
    }

    /// The running activity's thread context, made at its first native call
    /// or package hook. The main activity's first one is the interpreter's
    /// root context, which a thread running no native call of the
    /// interpreter attaches to (`r[native.threads.instance]`).
    pub(crate) fn thread_context(&mut self) -> correxxt_api::ffi::ThreadContext {
        let main = self.activities.running == MAIN;
        self.activity
            .thread
            .get_or_insert_with(|| {
                let thread =
                    correxxt_api::ffi::ThreadContext::linking(&self.activities.thread_table);
                if main {
                    thread.make_root();
                }
                thread
            })
            .clone()
    }

    /// The idle activity holding the activation whose `RexxContext` is
    /// `context`.
    pub(crate) fn idle_context_owner(&self, context: ObjRef) -> Option<ActivityId> {
        let holds = |idle: &Idle| {
            let activity = &idle.activity;
            activity
                .running
                .iter()
                .chain(&activity.suspended)
                .any(|activation| activation.context_object == Some(context))
        };
        let index = self
            .activities
            .idle
            .iter()
            .position(|idle| idle.as_deref().is_some_and(holds))?;
        Some(ActivityId(u32::try_from(index).expect("handles fit u32")))
    }

    /// Runs `read` with the idle activity `id` in the running one's place, as
    /// [`Interp::switch_to`] puts it there, and both back where they were
    /// after. `read` may allocate; it may not park, switch or run Rexx.
    pub(crate) fn with_idle_activity<R>(
        &mut self,
        id: ActivityId,
        read: impl FnOnce(&mut Interp) -> R,
    ) -> R {
        self.swap_idle(id);
        let frame = self.roots.activity_mut().push_frame();
        let before = self.idle_read_state();
        let answer = read(self);
        debug_assert!(
            self.idle_read_state() == before,
            "a read of an idle activity parked, switched or ran Rexx"
        );
        self.roots.activity_mut().pop_frame(frame);
        self.swap_idle(id);
        answer
    }

    /// What [`Interp::with_idle_activity`]'s `read` may not change: the
    /// running handle, the ready queue's length, the pin depth, the
    /// activation stack and the open driver constructs.
    fn idle_read_state(&self) -> (ActivityId, usize, u32, usize, Option<u64>, usize) {
        let activity = &self.activity;
        (
            self.activities.running,
            self.activities.ready.len(),
            activity.pin_depth,
            activity.suspended.len(),
            activity.running.as_ref().map(|running| running.id.0),
            activity.frames.len(),
        )
    }

    fn swap_idle(&mut self, id: ActivityId) {
        let Some(idle) = self.activities.idle[id.index()].as_deref_mut() else {
            unreachable!("an idle handle names an idle activity");
        };
        std::mem::swap(&mut self.activity, &mut idle.activity);
        std::mem::swap(self.roots.activity_mut(), &mut idle.roots);
    }

    /// A number for a new native frame.
    pub(crate) fn next_native_id(&mut self) -> u32 {
        let id = self.activities.next_native;
        self.activities.next_native = id.wrapping_add(1);
        id
    }

    /// The idle activity whose native call the frame token `frame`
    /// ([`Interp::native_token`]) names, and that call's row.
    pub(crate) fn idle_native_owner(&self, frame: u64) -> Option<(ActivityId, usize)> {
        let row = usize::try_from(frame >> 32).ok()?;
        let id = frame & u64::from(u32::MAX);
        let index = self.activities.idle.iter().position(|idle| {
            idle.as_deref().is_some_and(|idle| {
                idle.activity
                    .native_handles
                    .get(row)
                    .is_some_and(|native| u64::from(native.id) == id)
            })
        })?;
        Some((
            ActivityId(u32::try_from(index).expect("handles fit u32")),
            row,
        ))
    }

    /// Whether the running activity has the native frame the frame token
    /// `frame` names.
    pub(crate) fn runs_native_frame(&self, frame: u64) -> bool {
        let id = frame & u64::from(u32::MAX);
        usize::try_from(frame >> 32)
            .ok()
            .and_then(|row| self.activity.native_handles.get(row))
            .is_some_and(|native| u64::from(native.id) == id)
    }

    /// `read` of the activity whose native call the frame token `frame`
    /// names: the running one as it is, or an idle one as
    /// [`Interp::with_idle_activity`] puts it in place.
    pub(crate) fn with_native_owner<R>(
        &mut self,
        frame: u64,
        read: impl FnOnce(&mut Interp) -> Option<R>,
    ) -> Option<R> {
        if self.runs_native_frame(frame) {
            return read(self);
        }
        let (owner, _) = self.idle_native_owner(frame)?;
        self.with_idle_activity(owner, read)
    }

    /// Whether an activity waits in the ready queue.
    pub(crate) fn any_ready(&self) -> bool {
        !self.activities.ready.is_empty()
    }

    /// How many activity slots exist besides main's: none before the first
    /// spawn.
    pub(crate) fn activities_spawned(&self) -> usize {
        self.activities.idle.len() - 1
    }

    /// Moves the oldest pooled number to the pool's tail, as a spawned
    /// activity that ends at once does.
    pub(crate) fn rotate_pooled(&mut self) {
        let pooled = &mut self.activities.pooled;
        let number = pooled.pop_front().flatten();
        if pooled.len() <= MAX_POOLED {
            pooled.push_back(number);
        }
    }

    /// The running activity's number, which `.context~thread` answers: main is
    /// 1 and an activity is numbered when first asked, as threads are numbered.
    /// A delivering activity answers the number of the activity that wrote
    /// its line, and has none of its own (`r[instr.trace.delivery.thread]`).
    pub(crate) fn activity_number(&mut self) -> u32 {
        debug_assert!(self.activities.running != NOBODY, "nobody was numbered");
        if self.activity.delivering
            && let Some(owner) = self.activity.delivers_for
            && let Some(idle) = self.activities.idle[owner.index()].as_mut()
        {
            if let Some(number) = idle.activity.number {
                return number;
            }
            self.activities.last_number += 1;
            let number = self.activities.last_number;
            idle.activity.number = Some(number);
            return number;
        }
        if let Some(number) = self.activity.number {
            return number;
        }
        self.activities.last_number += 1;
        let number = self.activities.last_number;
        self.activity.number = Some(number);
        number
    }

    /// The running activity's handle.
    pub(crate) fn running_activity(&self) -> ActivityId {
        self.activities.running
    }

    /// The activity whose trace line the running one delivers. A delivering
    /// activity writes no trace lines of its own, so deliveries do not nest.
    pub(crate) fn delivery_owner(&self) -> Option<ActivityId> {
        if self.activities.delivery_owners.is_empty() {
            return None;
        }
        self.activities
            .delivery_owners
            .get(&self.activities.running)
            .copied()
    }

    /// Whether the waits chained from `owner`'s lead back to the running
    /// activity: each waiting activity waits on a guard lock's owner or on
    /// the activity running a message's send.
    pub(crate) fn deadlocks(&self, owner: ActivityId) -> bool {
        let me = self.activities.running;
        let mut at = owner;
        for _ in 0..self.activities.idle.len() {
            match self.waited_on(at) {
                Some(next) if next == me => return true,
                Some(next) => at = next,
                None => return false,
            }
        }
        false
    }

    /// Whether some activity waits for the result or the completion of a
    /// message whose send it runs itself and has not replied from: a wait
    /// nothing can end, whatever was loaded (Deviation 20).
    pub(crate) fn waits_on_its_own_message(&self) -> bool {
        // The send completes only when its method returns, and its method is
        // what waits, so no thread that attaches later can end the wait. A
        // send whose method has replied has its result already, and its
        // `result` and `wait` answer without a wait.
        (self.activities.guards.waiters()).any(|waiter| self.waits_on_a_message_it_runs(waiter))
    }

    /// Whether `at` waits for the result or the completion of a message
    /// whose send it runs itself and has not replied from.
    fn waits_on_a_message_it_runs(&self, at: ActivityId) -> bool {
        self.waited_on(at) == Some(at)
    }

    /// The activity `at` waits on, as [`Interp::waits_on`] names it.
    fn waited_on(&self, at: ActivityId) -> Option<ActivityId> {
        self.waits_on(self.activities.guards.waiting(at)?)
    }

    /// The activity a wait for `waiting` waits on: the owner of the guard
    /// lock, or the activity running the send of the message whose
    /// completion it waits for.
    fn waits_on(&self, waiting: crate::guards::Waiting) -> Option<ActivityId> {
        match waiting {
            crate::guards::Waiting::Guard(key) => self.activities.guards.owner(key),
            crate::guards::Waiting::Message(id) => self
                .activities
                .message_ids
                .iter()
                .find(|(_, waited)| **waited == id)
                .and_then(|(message, _)| self.message_runner(*message)),
            crate::guards::Waiting::Prologue(id) => self.activities.prologues.get(&id).copied(),
        }
    }

    /// The activity a lend to a callback stopped that a wait for `reason`
    /// waits on, through a chain of waits. It runs again only once that
    /// callback has ended (Deviation 14).
    fn lender_waited_on(&self, reason: ParkReason) -> Option<ActivityId> {
        let lends = &self.activities.strand.lends;
        if lends.is_empty() {
            return None;
        }
        let mut at = match reason {
            ParkReason::Guard(key) => self.waits_on(crate::guards::Waiting::Guard(key)),
            ParkReason::MessageResult(id) | ParkReason::MessageWait(id) => {
                self.waits_on(crate::guards::Waiting::Message(id))
            }
            ParkReason::Prologue(id) => self.waits_on(crate::guards::Waiting::Prologue(id)),
            _ => None,
        };
        for _ in 0..self.activities.idle.len() {
            let next = at?;
            if lends.iter().any(|lend| lend.lender == next) {
                return Some(next);
            }
            at = self.waited_on(next);
        }
        None
    }

    /// Whether the running activity's innermost native call, which calls back
    /// for the guard lock `key`, may wait for it on its own thread once that
    /// thread has given the baton back: every activity that gets the lock
    /// first, and each it waits for in turn, can run while the call lasts.
    /// One that a lend to an earlier callback stopped cannot, where the call
    /// is made under that callback, nor one whose frames lie below the call
    /// on its thread, nor any where a trace delivery keeps the kernel.
    pub(crate) fn native_call_may_wait(&self, key: crate::guards::GuardKey) -> bool {
        if self.delivery_keeps_the_kernel() {
            return false;
        }
        let me = self.activities.running;
        let frame = self.native_frame();
        // The lend this callback runs in ends as it gives the baton back.
        let outlasts = |lend: &&Lend| lend.lendee != me || lend.number < frame.lends;
        let mut stopped: Vec<ActivityId> = (self.activities.strands())
            .filter(|strand| {
                let token = self.native_token();
                (strand.vacancies.iter()).any(|call| call.activity == me && call.frame == token)
            })
            .flat_map(|strand| &strand.owners)
            .filter(|(owner, below)| *owner != me && *below != Below::Free)
            .map(|(owner, _)| *owner)
            .collect();
        stopped.push(me);
        while let Some(lender) = (self.activities.strands())
            .flat_map(|strand| &strand.lends)
            .filter(outlasts)
            .find(|lend| stopped.contains(&lend.lendee) && !stopped.contains(&lend.lender))
            .map(|lend| lend.lender)
        {
            stopped.push(lender);
        }
        let ahead = self.activities.guards.owner(key);
        !(ahead.into_iter())
            .chain(self.activities.guards.queued(key))
            .any(|ahead| {
                std::iter::successors(Some(ahead), |at| self.waited_on(*at))
                    .take(self.activities.idle.len())
                    .any(|at| stopped.contains(&at))
            })
    }

    /// Whether a wait for `reason` is refused at once: it waits on an activity
    /// a lend to a callback stopped, unless it waits for a guard lock and
    /// that activity is an attached activity's callback, a wait that goes on
    /// (Deviation 14).
    fn waits_on_a_lender(&self, reason: ParkReason) -> bool {
        self.lender_waited_on(reason).is_some_and(|lender| {
            !matches!(reason, ParkReason::Guard(_))
                || !self.record(lender).is_some_and(|record| record.attached)
        })
    }

    /// `activity`'s record, running or idle.
    fn record(&self, activity: ActivityId) -> Option<&Activity> {
        if activity == self.activities.running {
            return Some(&self.activity);
        }
        (self.activities.idle.get(activity.index()))
            .and_then(Option::as_ref)
            .map(|idle| &idle.activity)
    }

    /// Whether the guard lock `key` that a callback's top-level send waits
    /// for at its entry, before it has run anything, is held by an activity
    /// a lend to a callback stopped, and the callback's member sends again
    /// when asked. If so, the callback's thread is asked to give the baton
    /// back and send again, its attached activity keeps the place in `key`'s
    /// queue that the wait took when it began, at `place` for a wait that
    /// had queued, and its next recall is held until a release grants it the
    /// lock in that turn ([`Interp::queue_held_retry`]), as ooRexx has the
    /// send wait for the lock (`r[conc.locks.deviation.14]`).
    /// The caller then fails the send with [`Loud::retried_send`], which the
    /// send answers no one. `entered` says whether the running activation is
    /// the method whose entry waits, rather than one the wait comes in the
    /// middle of.
    pub(crate) fn retries_entry_guard(
        &mut self,
        key: crate::guards::GuardKey,
        entered: bool,
        place: Option<usize>,
    ) -> bool {
        // Nothing of the callback's message has run only where no activation
        // lies below the wait, and none is running but the one it enters: a
        // send made by a running activation comes after that activation's
        // earlier clauses, which a second send would run again.
        if !self.activity.attached
            || self.activity.native_handles.len() != 1
            || !self.activity.suspended.is_empty()
            || self.activity.running.is_some() != entered
            || self.lender_waited_on(ParkReason::Guard(key)).is_none()
        {
            return false;
        }
        let Some(thread) = &self.activity.thread else {
            return false;
        };
        if !thread.ask_retry() {
            return false;
        }
        let address = thread.address();
        self.activities.retrying.push((address, key));
        let me = self.running_activity();
        self.activities.guards.queue_retry(key, me, place);
        // The send runs again from its entry, which announces the method once
        // per message: this run leaves without `<I<`, and the next enters
        // without `>I>`.
        if entered && self.activation().trace_entry() == crate::activation::TraceEntry::Done {
            self.activation_mut()
                .set_trace_entry(crate::activation::TraceEntry::Spent);
            self.activity.retraced = Some(key);
        }
        true
    }

    /// Whether the running activation enters the method whose `>I>` its
    /// callback wrote before it gave the baton back to send again
    /// ([`Interp::retries_entry_guard`]). The record ends at the send's
    /// next announced entry, whichever method that is.
    pub(crate) fn entry_traced_before_retry(&mut self) -> bool {
        let Some(key) = self.activity.retraced.take() else {
            return false;
        };
        self.activity.suspended.is_empty()
            && (self.running_activation())
                .and_then(|running| running.method_identity.as_ref())
                .is_some_and(|identity| {
                    identity.receiver == key.object && identity.scope == key.scope
                })
    }

    /// Whether the running activity's send failed only to be sent again
    /// ([`Interp::retries_entry_guard`]).
    pub(crate) fn send_retried(&self) -> bool {
        let Some(thread) = &self.activity.thread else {
            return false;
        };
        let address = thread.address();
        (self.activities.retrying.iter()).any(|(context, _)| *context == address)
    }

    /// The activity running `message`'s send, started or sent, while it runs.
    pub(crate) fn message_runner(&self, message: ObjRef) -> Option<ActivityId> {
        let runs = |activity: &Activity| {
            matches!(activity.root_then, Some(Then::Started(started)) if started == message)
                || activity
                    .native_tails
                    .iter()
                    .any(|tail| tail.records(message))
                || activity
                    .native_park
                    .as_ref()
                    .is_some_and(|park| park.records(message))
        };
        if runs(&self.activity) {
            return Some(self.activities.running);
        }
        let index = self
            .activities
            .idle
            .iter()
            .position(|idle| idle.as_deref().is_some_and(|idle| runs(&idle.activity)))?;
        Some(ActivityId(u32::try_from(index).expect("handles fit u32")))
    }

    /// Posts `watcher`'s guard semaphore: its next `GUARD WHEN` wait ends at
    /// once, and one it is parked in ends now.
    pub(crate) fn post_guard(&mut self, watcher: ActivityId) {
        if watcher == self.activities.running {
            self.activity.guard_posted = true;
            return;
        }
        let Some(Some(idle)) = self.activities.idle.get_mut(watcher.index()) else {
            return;
        };
        idle.activity.guard_posted = true;
        if std::mem::take(&mut idle.activity.when_parked) {
            self.unpark(watcher);
        }
    }

    /// Wakes every activity waiting on `message`, whose send has completed.
    pub(crate) fn message_completed(&mut self, message: ObjRef) {
        let Some(id) = self.activities.message_ids.remove(&message) else {
            return;
        };
        let mark = self.activities.ready.len();
        for waiter in self.activities.waiters.remove(&id).unwrap_or_default() {
            self.unpark(waiter);
        }
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// Records the running activity as the one running `package`'s prologue.
    pub(crate) fn prologue_started(&mut self, package: crate::plan::ProgramId) {
        let running = self.activities.running;
        self.activities.prologues.insert(package, running);
    }

    /// Wakes every activity waiting for `package`'s prologue, which has ended,
    /// whether it returned or raised.
    pub(crate) fn prologue_ended(&mut self, package: crate::plan::ProgramId) {
        self.activities.prologues.remove(&package);
        let mark = self.activities.ready.len();
        for waiter in (self.activities.prologue_waiters.remove(&package)).unwrap_or_default() {
            self.unpark(waiter);
        }
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// The token a waiting pull of a queue in the service for the running
    /// activity posts its reply under, and the post itself, which its helper
    /// thread makes ([`Posted::QueueLined`]).
    pub(crate) fn queue_line_notice(&mut self) -> (u64, Box<dyn FnOnce() + Send>) {
        self.activities.next_block += 1;
        let token = self.activities.next_block;
        let inbox = self.timer.inbox();
        let activity = self.activities.running;
        let post = move || {
            inbox.post_unless_closed(Posted::QueueLined { activity, token });
        };
        (token, Box::new(post))
    }

    /// Whether another activity's read of standard input waits for more of it,
    /// so that the running activity's read or count waits behind it.
    pub(crate) fn input_held_by_other(&self) -> bool {
        self.activities
            .input_owner
            .is_some_and(|owner| owner != self.activities.running)
    }

    /// The running activity's read of standard input waits for more of it,
    /// where no other's does.
    pub(crate) fn hold_input(&mut self) {
        if self.activities.input_owner.is_none() {
            self.activities.input_owner = Some(self.activities.running);
        }
    }

    /// The running activity's read of standard input has answered, or a halt
    /// ended it: the reads that wait behind it go on
    /// ([`Interp::input_held_by_other`]).
    pub(crate) fn release_input(&mut self) {
        if self.activities.input_owner == Some(self.activities.running) {
            self.activities.input_owner = None;
            self.input_arrived();
        }
    }

    /// Wakes every activity waiting for standard input: the chunk in flight
    /// has been filed ([`ParkReason::Input`]).
    pub(crate) fn input_arrived(&mut self) {
        if self.activities.input_waiters.is_empty() {
            return;
        }
        let mark = self.activities.ready.len();
        for waiter in std::mem::take(&mut self.activities.input_waiters) {
            self.unpark(waiter);
        }
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// Wakes every activity waiting for a line of the session queue held in
    /// process: a line was added to it, or it moved to the service.
    pub(crate) fn queue_line_added(&mut self) {
        if self.activities.queue_waiters.is_empty() {
            return;
        }
        let mark = self.activities.ready.len();
        for waiter in std::mem::take(&mut self.activities.queue_waiters) {
            self.unpark(waiter);
        }
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// The activity other than the running one that runs `package`'s
    /// prologue now, which a load of `package` waits for.
    pub(crate) fn prologue_runner_elsewhere(
        &self,
        package: crate::plan::ProgramId,
    ) -> Option<ActivityId> {
        let runner = self.activities.prologues.get(&package).copied()?;
        (runner != self.activities.running).then_some(runner)
    }

    /// Puts the running activity's state into `next`'s record and runs
    /// `next`; the outgoing activity stays filed under its handle, or is
    /// retired where it has `ended`.
    fn switch_to(&mut self, next: ActivityId, ended: bool) {
        let table = &mut self.activities;
        let Some(mut idle) = table.take_idle(next) else {
            unreachable!("a ready handle names an idle activity");
        };
        std::mem::swap(&mut self.activity, &mut idle.activity);
        std::mem::swap(self.roots.activity_mut(), &mut idle.roots);
        // The key a compound read holds is the outgoing activity's, and the
        // incoming one may be in the middle of a clause of its own: one
        // waiting off the baton for a native call, which pushed nothing.
        self.shared_key_for = None;
        #[cfg(feature = "sharing")]
        self.heap.share_as(self.activity.sharing_tag);
        let outgoing = std::mem::replace(&mut table.running, next);
        table.switches += 1;
        // A request the incoming activity holds for its next clause boundary, which the
        // outgoing one may have left `clause_exits` without.
        if self.activity.trace_request.is_some() {
            self.clause_exits = true;
        }
        if ended {
            table.pool_frames(&mut idle.roots);
            table.retired.extend(idle.activity.thread.take());
            table.free.push(outgoing.0);
            // A delivering activity took no pooled number, so it gives none
            // back (`r[instr.trace.delivery.thread]`).
            if !idle.activity.delivering && table.pooled.len() <= MAX_POOLED {
                table.pooled.push_back(idle.activity.number);
            }
        } else {
            table.file_idle(outgoing, idle);
        }
        // A slice belongs to the activity it was set for.
        self.timer.requests().clear(SLICE);
        self.slice_deferred = false;
        if self.activities.ready.is_empty() && self.activities.in_flight == 0 {
            self.timer.disarm();
        }
        if self.stress_collect {
            self.collect_now();
        }
        if self.sim.is_some() {
            self.sim_check_switch();
        }
    }

    /// The scheduler's invariants, which the
    /// simulation mode checks at every switch: this thread holds the baton;
    /// each activity is running, ready, parked or finished, and one only; a
    /// ready activity holds no park reason and a parked one has a wake
    /// source; the guard queues agree with the waits recorded. One pass over
    /// the table's queues marks each handle, then each handle is checked.
    pub(crate) fn check_invariants(&self) -> Result<(), Loud> {
        let fail = |what| Err(Loud::scheduler_inconsistency(what));
        #[cfg(test)]
        let held = self.baton.held_here() && !BATON_ELSEWHERE.with(std::cell::Cell::get);
        #[cfg(not(test))]
        let held = self.baton.held_here();
        if !held {
            return fail("a switch on a thread not holding the baton");
        }
        let table = &self.activities;
        let running = table.running;
        let filed =
            |activity: ActivityId| matches!(table.idle.get(activity.index()), Some(Some(_)));
        if filed(running) {
            return fail("a running activity filed as idle");
        }
        if let Some(what) = table
            .guards
            .inconsistency(|activity| activity == running || filed(activity))
        {
            return fail(what);
        }
        let handles = table.idle.len();
        // A sleeper, a message's waiter or a guard's waiter; a `GUARD WHEN`
        // is the other park reason, kept on the activity's own record.
        let mut parked = vec![false; handles];
        let sleepers = table
            .sleepers
            .iter()
            .map(|Reverse((_, _, sleeper))| *sleeper);
        let waiters = (table.waiters.values().flatten().copied())
            .chain(table.prologue_waiters.values().flatten().copied())
            .chain(table.queue_waiters.iter().copied())
            .chain(table.input_waiters.iter().copied())
            .chain(table.service_waiters.iter().map(|&(waiter, _)| waiter));
        #[cfg(target_family = "wasm")]
        let waiters = waiters.chain(table.host.waiters());
        for activity in sleepers.chain(waiters).chain(table.guards.waiters()) {
            if let Some(mark) = parked.get_mut(activity.index()) {
                *mark = true;
            }
        }
        let when_parked = |activity: ActivityId| {
            matches!(
                table.idle.get(activity.index()),
                Some(Some(idle)) if idle.activity.when_parked
            )
        };
        let mut ready = vec![false; handles];
        let readied = (table.ready.iter().copied()).chain(
            (table.strands())
                .flat_map(|strand| strand.set_aside.iter().map(|(activity, _)| *activity)),
        );
        for activity in readied {
            if activity == running {
                return fail("an activity both running and ready");
            }
            if ready.get(activity.index()) == Some(&true) {
                return fail("an activity ready twice");
            }
            if !filed(activity) {
                return fail("a ready handle naming no idle activity");
            }
            if parked[activity.index()] || when_parked(activity) {
                return fail("a ready activity holding a park reason");
            }
            ready[activity.index()] = true;
        }
        let mut free = vec![false; handles];
        for &handle in &table.free {
            if let Some(mark) = free.get_mut(usize::cast_from(handle)) {
                *mark = true;
            }
        }
        for (index, slot) in table.idle.iter().enumerate() {
            let activity = ActivityId(u32::try_from(index).expect("handles fit u32"));
            match slot {
                _ if activity == running => {
                    if free[index] {
                        return fail("a running activity's handle free");
                    }
                }
                None if !free[index] => return fail("a handle neither free nor filed"),
                None => {}
                Some(_) if free[index] => return fail("a free handle naming an activity"),
                Some(idle) => {
                    let record = &idle.activity;
                    let finished =
                        record.root_end.is_some() || activity == MAIN && table.main_finished;
                    // A deadline, a post (a message's completion, a
                    // semaphore's post or release, a native call's or a
                    // command's end) or a guard (its release, a store a
                    // `GUARD WHEN` watches); a halt ends each of these.
                    // An attached activity idle between its callbacks is woken
                    // by the next callback its thread makes, and one whose native
                    // call runs with the baton vacated by that call's return.
                    let wakes = parked[index]
                        || record.when_parked
                        || table.semaphores.queues(activity)
                        || record.native_call.is_some()
                        || !record.blocked.is_empty()
                        || record.attached && record.running.is_none()
                        || (table.strands())
                            .flat_map(|strand| strand.vacancies.iter())
                            .any(|vacancy| vacancy.activity == activity);
                    if !ready[index] && !finished && !wakes {
                        return fail("a parked activity with no wake source");
                    }
                }
            }
        }
        let attached = (table.idle.iter().flatten())
            .filter(|idle| idle.activity.attached)
            .count()
            + usize::from(self.activity.attached);
        if attached != self.attached_count() {
            return fail("an attached activity not counted");
        }
        Ok(())
    }

    /// Runs other activities until the running one, parked, is woken. The
    /// failure, where nothing left to run can wake it or another activity
    /// failed with something that is not a condition, is the one its wait
    /// answers.
    pub(crate) fn wait_until_woken(&mut self) -> Option<Failure> {
        #[cfg(test)]
        if self.activity.native_call.is_some() && std::mem::take(&mut self.fail_native_wait) {
            self.cancel_wait();
            return Some(Raised::insufficient_stack().into());
        }
        let failure = match self.run_others(false) {
            Ok(Waited::Woken) => return None,
            Ok(Waited::Blocked { .. }) => Loud::unsatisfiable_wait().into(),
            Err(failure) => failure,
        };
        self.cancel_wait();
        Some(failure)
    }

    /// [`Interp::pinned_wait`] for `reason`, waited again for as long as its
    /// re-test ([`Interp::retest_wait`]) says. A socket wait with no deadline
    /// that polls its sockets on a short sleep, where neither the process's
    /// reactor nor a pool thread waits for them, is watched here as a socket
    /// wait, once for the whole wait rather than once for each sleep: it is
    /// reported as the others are (Deviation 14). Where it switches to
    /// polling partway, its re-test having found neither to wait for it, the
    /// watch counts from the wait's start, not from the switch, and a wait
    /// whose line was written before the switch is not watched again.
    pub(crate) fn pinned_wait_retested(&mut self, mut reason: ParkReason) -> Option<Failure> {
        let began = self.now();
        let mut polled = None;
        let mut reported = false;
        let failure = loop {
            if polled.is_none() && !reported {
                polled = self.watch_polled_socket_wait(reason, began);
            }
            let (failure, written) = self.pinned_wait_reported(reason, began, !reported);
            reported |= written;
            if let Some(failure) = failure {
                break Some(failure);
            }
            match self.retest_wait(reason) {
                Some(again) => reason = again,
                None => break None,
            }
        };
        // Where its line was written during the wait, the watch stays consumed.
        if let Some(previous) = polled {
            self.activities.strand.stall = previous;
        }
        failure
    }

    /// Starts watching the running activity's socket wait as
    /// [`Interp::watch_stall_since`] watches one for [`ParkReason::Socket`], where
    /// `reason` is the sleep on which it polls its sockets, answering the
    /// watch it replaced as that does. The wait began at `began`. A wait with
    /// a deadline is not watched.
    #[cfg_attr(
        target_family = "wasm",
        expect(clippy::needless_pass_by_ref_mut, reason = "this host has no sockets")
    )]
    fn watch_polled_socket_wait(
        &mut self,
        reason: ParkReason,
        began: Instant,
    ) -> Option<Option<Stall>> {
        #[cfg(any(unix, windows))]
        if matches!(reason, ParkReason::Sleep { .. })
            && crate::builtin::rxsock::polls(&self.activity)
        {
            return self.watch_stall_since(ParkReason::Socket, true, began);
        }
        let _ = (reason, began);
        None
    }

    /// A wait for `reason` with Rust frames between the scheduler and the
    /// running driver: the other activities run
    /// on this stack until the running one is woken. Where nothing can run,
    /// the refusal is an inverted wait if an activity is ready whose frames
    /// lie below a loop on the stack, and a wait nothing can end where no
    /// activity is ready at all. A wait [`Interp::waits_on_a_lender`] finds
    /// on an activity a callback stopped is refused as an inverted wait at
    /// once, and so is a guard wait whose lock a release grants such an
    /// activity later ([`Interp::stop_callbacks_behind`]), which leaves
    /// [`Activity::lock_to_lender`] set for the caller.
    pub(crate) fn pinned_wait(&mut self, reason: ParkReason) -> Option<Failure> {
        let now = self.now();
        self.pinned_wait_reported(reason, now, true).0
    }

    /// [`Interp::pinned_wait`] for part of a wait that began at `began`,
    /// watched ([`Interp::watch_stall_since`]) only where `watched`, answering as
    /// well whether the line of the watch it started was written during it.
    /// A wait re-tested after its reactor or pool thread ended and another
    /// took its place is one wait: its watch counts from the wait's start,
    /// and once its line was written it is not watched again. Its line
    /// consumed its watch, so a part not watched holds the slot empty, as the
    /// written watch left it: the watch the wait's first part replaced counts
    /// again only once the wait is over.
    fn pinned_wait_reported(
        &mut self,
        reason: ParkReason,
        began: Instant,
        watched: bool,
    ) -> (Option<Failure>, bool) {
        pinned_park!(self, reason);
        self.activity.lock_to_lender = false;
        self.activity.kept_place = None;
        self.park(reason);
        if self.sim_fails_wait() {
            pinned_unpark!(self);
            self.cancel_wait();
            return (Some(Raised::insufficient_stack().into()), false);
        }
        let mut reported = false;
        // Whatever else could still run, nothing it does lets that activity
        // run before this wait ends.
        let waited = if self.waits_on_a_lender(reason) {
            Ok(Waited::Blocked { inverted: true })
        } else {
            let progress = self.set_callback_progress(Progress::Waits);
            let replaced = if watched {
                self.watch_stall_since(reason, false, began)
            } else {
                Some(self.activities.strand.stall.take())
            };
            self.activities
                .strand
                .pinned_waits
                .push(self.activities.strand.owners.len());
            let waited = loop {
                let waited = self.run_others(true);
                if !std::mem::take(&mut self.activities.strand.halt_ended_wait) {
                    break waited;
                }
                if let Err(failure) = self.take_halt_ending_pinned_wait() {
                    break Err(failure);
                }
            };
            self.activities.strand.pinned_waits.pop();
            // A watch this wait left in place is the loop's own, and where its
            // line was written during the wait it stays consumed. Only that
            // line empties the slot: a wait nested in this one puts back the
            // watch it replaced.
            if let Some(previous) = replaced {
                reported = self.activities.strand.stall.is_none();
                self.activities.strand.stall = previous;
            }
            if let Some(progress) = progress {
                self.set_callback_progress(progress);
            }
            match waited {
                Ok(Waited::Woken) if self.activity.lock_to_lender => {
                    Ok(Waited::Blocked { inverted: true })
                }
                waited => waited,
            }
        };
        pinned_unpark!(self);
        let failure = match waited {
            Ok(Waited::Woken) => return (None, reported),
            Ok(Waited::Blocked { inverted: false }) => Loud::unsatisfiable_wait().into(),
            Ok(Waited::Blocked { inverted: true }) => {
                inverted_wait!(self, reason);
                Loud::inverted_wait(reason.waits_for()).into()
            }
            Err(failure) => failure,
        };
        self.cancel_wait();
        (Some(failure), reported)
    }

    /// Withdraws the running activity from every message's waiters, from the
    /// guard queues, from the sleepers, from the timers and from the
    /// semaphores.
    fn cancel_wait(&mut self) {
        let running = self.activities.running;
        #[cfg(test)]
        self.note_cancelled_wait();
        #[cfg(target_family = "wasm")]
        self.activities.host.cancel(running);
        self.activity.when_parked = false;
        #[cfg(windows)]
        {
            self.activity.windows_util_wait = None;
        }
        #[cfg(unix)]
        {
            self.activity.socket_wait = None;
        }
        self.activities.guards.withdraw(running);
        self.activity.kept_place = self.activities.guards.give_up_place(running);
        self.activity.guard_waits.retain(|wait| !wait.queued);
        self.activity.guarded_send = None;
        for waiters in self.activities.waiters.values_mut() {
            waiters.retain(|waiter| *waiter != running);
        }
        for waiters in self.activities.prologue_waiters.values_mut() {
            waiters.retain(|waiter| *waiter != running);
        }
        (self.activities.queue_waiters).retain(|waiter| *waiter != running);
        (self.activities.input_waiters).retain(|waiter| *waiter != running);
        (self.activities.service_waiters).retain(|&(waiter, _)| waiter != running);
        self.activities.semaphores.withdraw(running);
        self.activities.timers.retain(|_, timer| {
            let before = timer.waiters.len();
            timer.waiters.retain(|waiter| waiter.activity != running);
            !(timer.ends_with_wait && timer.waiters.len() < before)
        });
        self.activities
            .sleepers
            .retain(|Reverse((_, _, sleeper))| *sleeper != running);
    }

    /// Counts in [`CANCELLED_WAITS`] what [`Interp::cancel_wait`] finds to
    /// withdraw the running activity from.
    #[cfg(test)]
    fn note_cancelled_wait(&self) {
        let running = self.activities.running;
        let found = CancelledWaits {
            when_parks: u64::from(self.activity.when_parked),
            guard_waits: u64::from(self.activities.guards.queues(running)),
            sleeps: u64::from(
                (self.activities.sleepers.iter())
                    .any(|Reverse((_, _, sleeper))| *sleeper == running),
            ),
        };
        CANCELLED_WAITS.with(|cancelled| {
            let counts = cancelled.get();
            cancelled.set(CancelledWaits {
                when_parks: counts.when_parks + found.when_parks,
                guard_waits: counts.guard_waits + found.guard_waits,
                sleeps: counts.sleeps + found.sleeps,
            });
        });
    }

    /// Measures this interpreter's Rust stack from `base`, an address near
    /// the base of a thread stack of `bytes`.
    ///
    /// # Panics
    ///
    /// If `bytes` does not exceed the margin kept free below the deepest
    /// point.
    pub(crate) fn measure_stack(&mut self, base: usize, bytes: usize) {
        assert!(
            bytes > STACK_MARGIN,
            "a thread stack of {bytes} bytes leaves nothing beyond the {STACK_MARGIN}-byte margin"
        );
        self.stack = StackBounds::owned(base, bytes);
    }

    /// Measures this interpreter's Rust stack as a thread of the host's, whose
    /// stack has `bytes` below `top`: Rexx code has all but a quarter of it.
    pub(crate) fn measure_host_stack(&mut self, top: usize, bytes: usize) {
        self.stack = StackBounds::host(top, bytes);
    }

    /// Whether `here`, an address on this thread's stack, lies deeper than
    /// the stack may reach: past it a call, a nested scheduler loop or an
    /// expression level raises 11.1 rather than risk the thread's end.
    #[inline(always)]
    pub(crate) fn stack_exhausted<T>(&self, here: *const T) -> bool {
        self.stack.base.abs_diff(here.addr()) > self.stack.room
    }

    /// What `run` answers, run with half of this stack's reserve admitted by
    /// [`Interp::stack_exhausted`]: the work of raising a condition, 11.1
    /// itself among them, that sends messages to the interpreter's own
    /// objects. `run` runs no code of the program, whose recursion could
    /// reach here again and use the other half up: an `UNINIT` that a
    /// collection readies meanwhile stays ready until `run` is done. Within
    /// itself on the same stack it admits no more.
    pub(crate) fn within_stack_margin<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        /// Puts back what it changed also where `run` panics.
        struct Widened<'a> {
            interp: &'a mut Interp,
            stack: StackBounds,
            processing_uninits: bool,
        }
        impl Drop for Widened<'_> {
            fn drop(&mut self) {
                self.interp.stack = self.stack;
                self.interp.processing_uninits = self.processing_uninits;
            }
        }
        let stack = self.stack;
        let processing_uninits = std::mem::replace(&mut self.processing_uninits, true);
        self.stack.admit_recovery();
        let widened = Widened {
            interp: self,
            stack,
            processing_uninits,
        };
        run(widened.interp)
    }

    /// [`Interp::stack_exhausted`] for a primitive about to run, which runs
    /// all the same where the stack is not known: a thread lent the baton while
    /// it runs no native call of this interpreter's has no room for Rexx code,
    /// and its primitives still run unchecked there, as a dialog's callbacks
    /// on Windows do.
    #[inline(always)]
    pub(crate) fn primitive_stack_exhausted<T>(&self, here: *const T) -> bool {
        self.stack.room != 0 && self.stack_exhausted(here)
    }

    /// A new timer, not posted, which ends with a wait on it where
    /// `ends_with_wait`.
    pub(crate) fn create_timer(&mut self, ends_with_wait: bool) -> TimerId {
        let table = &mut self.activities;
        table.next_timer += 1;
        let id = TimerId(table.next_timer);
        let timer = Timer {
            ends_with_wait,
            ..Timer::default()
        };
        table.timers.insert(id, timer);
        id
    }

    /// Ends `id`, whose waits are over.
    pub(crate) fn remove_timer(&mut self, id: TimerId) {
        self.activities.timers.remove(&id);
    }

    /// Whether `id` is posted, or `None` for a timer that has ended.
    pub(crate) fn timer_posted(&self, id: TimerId) -> Option<bool> {
        self.activities.timers.get(&id).map(|timer| timer.posted)
    }

    /// Clears `id`'s post.
    pub(crate) fn reset_timer(&mut self, id: TimerId) {
        if let Some(timer) = self.activities.timers.get_mut(&id) {
            timer.posted = false;
        }
    }

    /// Records the wait on `id` about to park: the call's receiver and method
    /// scope, and when its whole days end.
    pub(crate) fn begin_timer_wait(
        &mut self,
        id: TimerId,
        receiver: ObjRef,
        scope: ObjRef,
        days_end: Instant,
    ) {
        if let Some(timer) = self.activities.timers.get_mut(&id) {
            timer.pending = Some((receiver, scope, days_end));
        }
    }

    /// Ends the running activity's wait on `id`: whether the timer is
    /// posted, and whether a post woke a cancelled waiter.
    pub(crate) fn end_timer_wait(&mut self, id: TimerId) -> (bool, bool) {
        let running = self.activities.running;
        let Some(timer) = self.activities.timers.get_mut(&id) else {
            return (false, false);
        };
        timer.waiters.retain(|waiter| waiter.activity != running);
        (timer.posted, timer.cancelled)
    }

    /// The receiver and scope of each wait on `id`, in park order.
    pub(crate) fn timer_waiters(&self, id: TimerId) -> Vec<(ObjRef, ObjRef)> {
        self.activities
            .timers
            .get(&id)
            .map_or_else(Vec::new, |timer| {
                timer
                    .waiters
                    .iter()
                    .map(|waiter| (waiter.receiver, waiter.scope))
                    .collect()
            })
    }

    /// Posts `id`, `cancelled` saying for each of [`Interp::timer_waiters`]
    /// whether its object's `CANCELED` is `.true`, and wakes every waiter. A
    /// waiter in its whole days whose object is not cancelled resets the post
    /// and has its current day end instead, as the day loop does.
    ///
    /// # Panics
    ///
    /// If `cancelled` does not hold one flag per waiter.
    pub(crate) fn post_timer(&mut self, id: TimerId, cancelled: &[bool]) {
        let now = self.now();
        let mark = self.activities.ready.len();
        self.post_timer_at(id, cancelled, now);
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// [`Interp::post_timer`] at `now`, before the order of the waiters it
    /// readies is settled.
    fn post_timer_at(&mut self, id: TimerId, cancelled: &[bool], now: Instant) {
        let table = &mut self.activities;
        let Some(timer) = table.timers.get_mut(&id) else {
            return;
        };
        timer.post(&mut table.sleepers, &mut table.ready, cancelled, now);
    }

    /// Readies `waiter`, parked on a semaphore, where it is still parked,
    /// answering whether it was: an untimed one, or a timed one still asleep.
    pub(crate) fn wake_semaphore_waiter(&mut self, waiter: crate::semaphores::Waiter) -> bool {
        if let Some(order) = waiter.order {
            let table = &mut self.activities;
            let mut sleepers = std::mem::take(&mut table.sleepers).into_vec();
            let before = sleepers.len();
            sleepers.retain(|Reverse((_, parked, _))| *parked != order);
            let asleep = sleepers.len() < before;
            table.sleepers = BinaryHeap::from(sleepers);
            if !asleep {
                return false;
            }
        }
        self.unpark(waiter.activity);
        true
    }

    /// The driver exit of the running activity, where its driver has just
    /// parked it for a native call.
    fn exit_if_awaited(&mut self) {
        if self
            .activity
            .native_call
            .as_ref()
            .is_some_and(|call| call.awaits_exit())
        {
            self.exit_for_native();
        }
    }

    /// Handles this worker's recalls at its launch point, independent of
    /// when the host runs it. Its answer alone is delivered later.
    fn await_simulated_native(&mut self, inbox: &crate::timer::Inbox<Posted>) {
        loop {
            for post in inbox.idle() {
                match post {
                    Posted::Recall(recall) => self.serve_recall(recall, DrainAt::Stopped, true),
                    Posted::Completed(completion) => {
                        self.sim_stage_native(completion);
                        return;
                    }
                    Posted::Panicked(payload) => std::panic::resume_unwind(payload),
                    _ => unreachable!("a simulated worker only recalls, completes or panics"),
                }
            }
        }
    }

    /// Drops what the activities that still wait as the run ends hold for their waits: work that
    /// a halt can end ends here, before the run has its outcome.
    #[cfg(any(unix, windows))]
    pub(crate) fn drop_external_waits(&mut self) {
        crate::builtin::rxsock::drop_external(&mut self.activity);
        for idle in self.activities.idle.iter_mut().flatten() {
            crate::builtin::rxsock::drop_external(&mut idle.activity);
        }
    }

    /// Serves what the calls still in flight post once the run has ended --
    /// a pool thread's recall to end its call, a completion, a command's
    /// end -- until none is in flight, then drops the interpreter.
    pub(crate) fn wind_down(mut self: Box<Self>) {
        // A socket wait's thread ends only when told to or when its sockets
        // are ready; nothing will take up its answer now.
        #[cfg(any(unix, windows))]
        crate::builtin::rxsock::cancel_helper(&self.activity);
        #[cfg(any(unix, windows))]
        for idle in self.activities.idle.iter().flatten() {
            crate::builtin::rxsock::cancel_helper(&idle.activity);
        }
        self.sim_deliver_native(Some(u64::MAX));
        self.activities.left_behind = Some(self.activities.set_apart);
        // A callback of a call still in flight that waits for the program
        // waits for nothing any more, so its wait is refused.
        self.external_native_code = false;
        // A call whose callback waits on a strand set aside does not end: the
        // wait was refused as the program ended, and nothing runs it again.
        while self.activities.in_flight > self.activities.runs_below() {
            let posted = self.timer.idle();
            self.file_completions(posted, DrainAt::Stopped);
        }
    }

    /// Files the completions posted since the last drain.
    pub(crate) fn drain_completions(&mut self, at: DrainAt) {
        let posted = self.timer.drain();
        self.file_completions(posted, at);
    }

    /// Hands each completion of `posted` to the parked activity that made its
    /// call and readies that activity, and lends the baton to each thread
    /// that recalls it. What follows a recall goes back to the inbox before
    /// the lend, where a loop the lendee nests can drain it. In the middle of
    /// the running activity's run, a call's callback is left held and that
    /// activity's slice ends, so that a loop serves the callback with the
    /// activity set down rather than stopped until the callback returns.
    pub(crate) fn file_completions(&mut self, posted: VecDeque<Posted>, at: DrainAt) {
        let leaves = matches!(at, DrainAt::MidRun) && self.yields_to_callbacks();
        let left = self.activities.leaves_callbacks;
        self.activities.leaves_callbacks |= leaves;
        let hold = self.holds_callbacks();
        self.file_posts(posted, at, hold);
        self.activities.leaves_callbacks = left;
        if leaves && self.holds_a_calls_callback() {
            self.timer.requests().set(SLICE);
        }
    }

    /// Whether the running activity's slice may end for a call's callback: not
    /// while it delivers a trace line, whose clauses other activities' lines
    /// must not come between, nor in the simulation, which picks where slices
    /// end.
    fn yields_to_callbacks(&self) -> bool {
        self.sim.is_none() && !self.activity.delivering && !self.activity.routing_trace
    }

    /// Whether `recall` is the callback of a call or of an attached thread. It
    /// may run beside every other activity (`r[native.threads.attach]`), where
    /// one through no context, which runs no Rexx code, leaves the running
    /// activity as it is.
    fn recalls_a_call(&self, recall: &Recall) -> bool {
        !matches!(recall.by, Recaller::Context(0))
    }

    /// Whether a call's callback is held that nothing but
    /// [`Activities::leaves_callbacks`] keeps from being served.
    fn holds_a_calls_callback(&self) -> bool {
        !self.activities.held.is_empty()
            && !self.holds_callbacks()
            && (self.activities.held.iter()).any(|(recall, waited)| {
                waited.is_none() && self.recalls_a_call(recall) && !self.holds_back(recall)
            })
    }

    /// Whether a callback is held that nothing but the running activity, a
    /// callback too, keeps from being served. That one may never wait or
    /// return before the held one has run, so it yields for it at the end of
    /// its slice ([`Interp::pinned_yield`]).
    fn running_callback_holds_another(&self) -> bool {
        !self.activities.held.is_empty()
            && self.yields_to_callbacks()
            && (self.activities.strand.lends.last()).is_some_and(|lend| {
                lend.progress == Progress::Runs && lend.lendee == self.activities.running
            })
            && (self.activities.held.iter()).any(|(recall, waited)| {
                waited.is_none() && self.recalls_a_call(recall) && !self.holds_back(recall)
            })
    }

    /// Whether `recall`, a call's callback, waits for one of the callbacks
    /// under way to return. They are half as many as strands may be set aside,
    /// or as many waits are set aside; were there no strand left for one that
    /// waits, it would keep the activity below it from going on. The other half
    /// is for what they start, and for a callback that takes its call's free
    /// vacancy back, which no loop serves.
    ///
    /// One that a callback under way is part of or waits for is not held back,
    /// nor is a call's end or a request for values, which wait for nothing and
    /// so give the baton straight back. Any other waits no longer
    /// than [`Pool::room_wait`] with none returning, since the ones under way may
    /// wait for what it does in a way that no wait records.
    fn holds_back(&self, recall: &Recall) -> bool {
        let bound = self.pool.strand_bound().div_ceil(2);
        let Recaller::Call { activity, .. } = recall.by else {
            return false;
        };
        let lends = || (self.activities.strands()).flat_map(|strand| &strand.lends);
        recall.asks == Asks::Run
            && bound > 0
            && self.sim.is_none()
            && self.activities.left_behind.is_none()
            && lends().count().max(self.activities.waits_set_aside()) >= bound
            && !lends().any(|lend| {
                std::iter::successors(Some(lend.lendee), |at| self.waited_on(*at))
                    .take(self.activities.idle.len())
                    .any(|at| at == activity)
            })
            && (self.activities.room_by).is_none_or(|by| self.now() < by)
    }

    /// Starts the wait that [`Interp::holds_back`] bounds, where a held
    /// callback is held back and none has begun.
    fn await_room(&mut self) {
        if self.activities.room_by.is_none()
            && (self.activities.held.iter())
                .any(|(recall, waited)| waited.is_none() && self.holds_back(recall))
        {
            self.activities.room_by = Some(self.now() + self.pool.room_wait());
            #[cfg(test)]
            {
                self.activities.held_back += 1;
            }
        }
    }

    /// Whether a callback that arrives now is held until the innermost
    /// lend's callback on each strand returns, waits or yields: that callback
    /// runs, so one served meanwhile would stop it between two of its clauses,
    /// holding what it holds (`r[conc.locks.deviation.14]`).
    fn holds_callbacks(&self) -> bool {
        (self.activities.strands())
            .any(|strand| (strand.lends.last()).is_some_and(|lend| lend.progress == Progress::Runs))
    }

    /// Notes what the innermost lend's callback does, where it is the running
    /// activity, answering what it did.
    fn set_callback_progress(&mut self, progress: Progress) -> Option<Progress> {
        let running = self.activities.running;
        let lend =
            (self.activities.strand.lends.last_mut()).filter(|lend| lend.lendee == running)?;
        Some(std::mem::replace(&mut lend.progress, progress))
    }

    /// Starts watching a pinned wait for `reason` of the running activity,
    /// where it is a callback, an attached activity's or the host's own held
    /// call, and only an activity its lend stopped may end it (#1460), or
    /// where waits are not refused as unending
    /// ([`Interp::refuses_unending_waits`]) and it may turn out to be an
    /// inverted wait. Answers `Some` with the watch it replaced, and `None`
    /// where it left the watch in place. Waits that end by themselves, a
    /// sleep's or a timed one's, are not watched, and a wait that is not a
    /// callback's leaves a callback's watch in place. The wait began at
    /// `began`; it is a socket wait that polls its sockets on a short sleep
    /// where `polled`.
    fn watch_stall_since(
        &mut self,
        reason: ParkReason,
        polled: bool,
        began: Instant,
    ) -> Option<Option<Stall>> {
        let previous = self.activities.strand.stall;
        let endless = match reason {
            ParkReason::Guard(_)
            | ParkReason::GuardWhen
            | ParkReason::MessageResult(_)
            | ParkReason::MessageWait(_)
            | ParkReason::Prologue(_)
            | ParkReason::QueueLine { .. }
            | ParkReason::Block => true,
            ParkReason::Semaphore(wait) => wait.deadline.is_none(),
            #[cfg(any(unix, windows))]
            ParkReason::Socket => crate::builtin::rxsock::waits_untimed(&self.activity),
            _ => false,
        };
        let goes_on = !self.refuses_unending_waits() || reason.ended_from_outside();
        let running = self.activities.running;
        // The innermost lend that runs it, unless that stopped no activity.
        let lend = (self.activities.strand.lends.iter().rev())
            .find(|lend| lend.lendee == running)
            .filter(|lend| lend.lender != NOBODY);
        // An instance's root call waits until `Terminate` whatever the lend
        // does, so the callback does not stop anything there that was making
        // progress, and a line naming it would point at nothing frozen.
        let root = self.root_call_in_flight().map(|(activity, _)| activity);
        // Any running activity a lend serves, attached or not: the host's own
        // held call, served on top of an attached thread's message that
        // waits, stops that message's activity just as an attached thread's
        // message would.
        if let (true, Some(lend)) = (endless, lend)
            && root != Some(lend.lender)
        {
            let lender = lend.lender;
            self.activities.strand.stall = Some(Stall {
                due: began + STALL_REPORT,
                reason,
                lender: Some(lender),
                polled,
            });
            Some(previous)
        } else if endless && goes_on && previous.is_none_or(|stall| stall.lender.is_none()) {
            // `conc.locks.deviation.14`
            self.activities.strand.stall = Some(Stall {
                due: began + STALL_REPORT,
                reason,
                lender: None,
                polled,
            });
            Some(previous)
        } else {
            None
        }
    }

    /// The watched wait that is due first of those that count: the loop's at
    /// `level`, and the innermost loop's of each strand set aside, whose
    /// thread waits for its turn. One counts that is a callback's wait, or a
    /// pinned wait that is inverted there, with nothing but a stopped activity
    /// left that could end it. A command or socket wait that is watched is
    /// itself in flight, and does not count as something else that could end
    /// it; a socket wait that polls has nothing in flight. Answers the strand
    /// it is on too, by its place in [`Activities::parked`], `None` for the one
    /// in force.
    fn counted_stall(&self, level: usize) -> Option<(Option<usize>, Stall)> {
        let table = &self.activities;
        let parked = (table.parked.iter().enumerate())
            .map(|(at, parked)| (Some(at), &parked.strand, parked.strand.owners.len()));
        std::iter::once((None, &table.strand, level))
            .chain(parked)
            .filter_map(|(at, strand, level)| {
                let stall = strand.stall?;
                let own = usize::from(!stall.polled && stall.reason.runs_off_the_baton());
                ((stall.lender.is_some() || self.stopped_below(at, level).is_some())
                    && self.only_stopped_activities_remain(own))
                .then_some((at, stall))
            })
            .min_by_key(|(_, stall)| stall.due)
    }

    /// The activity the loop at `level` of the strand set aside at `at`, or of
    /// the one in force where `None`, keeps from running where a wait in it is
    /// inverted: one a recall interrupted below the loop, the innermost, else
    /// one set aside whose frames lie below the loop.
    fn kept_below(&self, at: Option<usize>, level: usize) -> Option<ActivityId> {
        let table = &self.activities;
        let strand = at.map_or(&table.strand, |at| &table.parked[at].strand);
        (strand.owners[..level].iter().rev())
            .find(|&&(_, below)| below == Below::Interrupted)
            .map(|&(owner, _)| owner)
            .or_else(|| {
                (table.strand.set_aside.iter())
                    .map(|&(activity, _)| activity)
                    .find(|&activity| table.buried_on(activity) == at)
            })
    }

    /// [`Interp::kept_below`], but for an embedding instance's root activity:
    /// its call waits until `Terminate` whatever the loop does, as in
    /// [`Interp::watch_stall_since`], so a line naming it would point at
    /// nothing frozen.
    fn stopped_below(&self, at: Option<usize>, level: usize) -> Option<ActivityId> {
        let root = self.root_call_in_flight().map(|(activity, _)| activity);
        self.kept_below(at, level)
            .filter(|&activity| Some(activity) != root)
    }

    /// Writes one line on stderr for the watched wait that counts for the
    /// loop at `level` once it is due ([`Interp::counted_stall`]), naming what
    /// it waits for and the activity it stopped, and stops watching it. The
    /// wait goes on.
    fn report_stall(&mut self, level: usize) {
        let Some((at, stall)) = self.counted_stall(level) else {
            return;
        };
        if self.now() < stall.due {
            return;
        }
        let table = &self.activities;
        let (strand, level) = match at {
            Some(at) => (
                &table.parked[at].strand,
                table.parked[at].strand.owners.len(),
            ),
            None => (&table.strand, level),
        };
        let Some(lender) = stall.lender.or_else(|| self.stopped_below(at, level)) else {
            return;
        };
        let interrupted = (strand.owners[..level].iter())
            .any(|&(owner, below)| owner == lender && below == Below::Interrupted);
        let watching = match at {
            Some(at) => &mut self.activities.parked[at].strand,
            None => &mut self.activities.strand,
        };
        watching.stall = None;
        let stopped = if lender == MAIN {
            "the main program".to_owned()
        } else {
            format!("activity {}", lender.0)
        };
        // The time the wait has gone on, which is past the bound where
        // something else that could end it, such as a call in flight, did
        // not end it in time.
        let began = stall.due.checked_sub(STALL_REPORT).unwrap_or(stall.due);
        let waited = self.now().saturating_duration_since(began).as_secs();
        // A callback stops the activity its lend interrupted. A pinned wait
        // that is not a callback's keeps the activity set aside below it from
        // running.
        let line = if stall.lender.is_some() || interrupted {
            format!(
                "correxxt: a callback has waited {waited} s for {} while {stopped}, which it \
                 stopped, makes no progress",
                stall.reason.waits_for(),
            )
        } else {
            format!(
                "correxxt: a pinned wait has waited {waited} s for {} while {stopped}, which \
                 it keeps from running, makes no progress",
                stall.reason.waits_for(),
            )
        };
        self.write_err_line(line.as_bytes());
    }

    /// Whether nothing the loop could run or wait for remains: no activity
    /// ready, none asleep but one a lend stopped, no callback held or to be
    /// sent again, and no call in flight but those a lend's callback runs
    /// above and the `watched` operations of the watched wait. Only an
    /// activity a lend stopped, a callback that is yet to arrive or, for a
    /// watched operation, something outside the process can then end a wait.
    fn only_stopped_activities_remain(&self, watched: usize) -> bool {
        let table = &self.activities;
        // A stopped activity's sleep ends with nothing it can do: the
        // activity goes on only once the callback that stopped it has
        // finished. One asleep in the loop of a strand set aside goes on
        // there.
        let stopped = |sleeper: ActivityId| {
            (table.strands().flat_map(|strand| strand.owners.iter()))
                .any(|&(owner, below)| owner == sleeper && below != Below::Free)
                && self.strand_resumed_by(sleeper) != Some(true)
        };
        table.ready.is_empty()
            && (table.sleepers.iter()).all(|Reverse((_, _, sleeper))| stopped(*sleeper))
            && table.nothing_held_or_in_flight_but(watched)
    }

    /// Serves the held callbacks, the earliest first, each once nothing
    /// holds it any more: one waiting for a guard lock once a release has
    /// granted it the lock, in the turn its wait took in the lock's queue.
    /// `drain` is where the drain serving them finds the running
    /// activity.
    fn serve_held(&mut self, drain: DrainAt) {
        while let Some(at) = self.next_held() {
            let Some((recall, waited)) = self.activities.held.remove(at) else {
                break;
            };
            self.serve_recall(recall, drain, true);
            self.pass_unreserved_grant(waited);
        }
        self.await_room();
    }

    /// Where the earliest held callback that nothing holds any more is in
    /// [`Activities::held`], `None` where none is, a callback that runs
    /// holds them all, or those left are for a loop to serve
    /// ([`Activities::leaves_callbacks`]).
    fn next_held(&self) -> Option<usize> {
        if self.holds_callbacks() {
            return None;
        }
        let leaves = self.activities.leaves_callbacks;
        let yields = (self.activities.strand.lends.last())
            .is_some_and(|lend| lend.progress == Progress::Yields);
        (self.activities.held.iter()).position(|(recall, waited)| match *waited {
            Some((key, held)) => !yields && self.activities.guards.owner(key) == Some(held),
            #[cfg(test)]
            None if self.activities.hold_call_recalls == Some(recall.thread)
                && self.recalls_a_call(recall) =>
            {
                false
            }
            None => !(leaves && self.recalls_a_call(recall)) && !self.holds_back(recall),
        })
    }

    /// After a held callback's lend: a send that did not reserve the lock it
    /// was granted, as one refused once the interpreter has ended, passes it
    /// on.
    fn pass_unreserved_grant(&mut self, waited: Option<(crate::guards::GuardKey, ActivityId)>) {
        if let Some((key, held)) = waited
            && self.activities.guards.granted_unreserved(key, held)
            && let Some(next) = self.activities.guards.pass_unreserved(key)
        {
            self.grant_guard(key, next);
        }
    }

    /// On a thread that posted a recall and then claimed the innermost
    /// vacancy, for which the pool gave no thread to serve it
    /// ([`crate::island::wait_served`]): serves the recall on this thread,
    /// as a callback takes a free baton, rather than waiting for the
    /// vacating thread, whose call may wait for this thread's callback. It
    /// files what is posted, lends the baton to the held callbacks that come
    /// before this thread's own in the order a server serves them, and
    /// enters this thread's own as [`Interp::serve_recall`] does, with no
    /// lend: [`Interp::leave_own_recall`] ends it once its callback gives the
    /// baton back. Answers whether it did; not where this thread's callback
    /// is not the next to serve, as one held for a guard lock, so that this
    /// thread frees the vacancy and waits to be served.
    pub(crate) fn serve_own_recall(&mut self) -> bool {
        let me = std::thread::current().id();
        let posted = self.timer.drain();
        self.file_posts(posted, DrainAt::Stopped, true);
        while let Some(at) = self.next_held() {
            let Some((recall, waited)) = self.activities.held.remove(at) else {
                break;
            };
            if recall.thread == me {
                let served = self.enter_recall(recall, DrainAt::Stopped);
                self.activities.strand.own_recalls.push((served, waited));
                return true;
            }
            self.serve_recall(recall, DrainAt::Stopped, false);
            self.pass_unreserved_grant(waited);
        }
        false
    }

    /// A lone callback through the idle embedding root can be served by
    /// its claimant. Unlike the low-resource fallback, this never serves a
    /// different thread's callback before its own: that callback could wait
    /// for the claimant, which must then remain available to accept a lend.
    /// Neither an attached activity nor a nested native vacancy qualifies.
    /// If this host callback starts another activity, the existing vacancy
    /// watcher takes over when the claim is released.
    pub(crate) fn try_serve_own_root_recall(&mut self) -> bool {
        if !self.can_serve_own_root_recall()
            || !self.activities.held.is_empty()
            || !self.activities.retrying.is_empty()
            || self.sim.is_some()
        {
            return false;
        }
        // Preserve the worker's event order on refusal: it serves the
        // first eligible recall before filing posts that follow it. Only
        // a drain consisting of our own root recall can skip that worker.
        let posted = self.timer.drain();
        let root_context = |address| {
            self.activity
                .thread
                .as_ref()
                .is_some_and(|thread| thread.address() == address)
        };
        let own = posted.len() == 1
            && matches!(posted.front(), Some(Posted::Recall(recall))
                if recall.thread == std::thread::current().id()
                && matches!(recall.by, Recaller::Context(address) if root_context(address)));
        if !own {
            self.timer.requeue(posted);
            return false;
        }
        self.file_posts(posted, DrainAt::Stopped, true);
        if self.next_held() != Some(0) {
            return false;
        }
        let (recall, waited) = self
            .activities
            .held
            .pop_front()
            .expect("a lone root recall");
        let served = self.enter_recall(recall, DrainAt::Stopped);
        self.activities.strand.own_recalls.push((served, waited));
        true
    }

    fn can_serve_own_root_recall(&self) -> bool {
        self.activities.strand.vacancies.last().is_some_and(|v| {
            self.activities.root_call == Some((v.activity, v.frame))
                && self.activities.running == v.activity
                && !v.returned
        }) && !self.others_live()
    }

    /// On a vacated call's own thread, which holds by its claim a vacancy
    /// made above a lend from a claim of the call's vacancy
    /// ([`crate::island::serve_above`]): enters `recall`, its callback's, as
    /// [`Interp::serve_own_recall`] enters its own, without serving the held
    /// callbacks first, as a callback that takes its call's free vacancy back
    /// does not. [`Interp::leave_own_recall`] ends it.
    pub(crate) fn enter_own_recall(&mut self, recall: Recall) {
        let served = self.enter_recall(recall, DrainAt::Stopped);
        self.activities.strand.own_recalls.push((served, None));
    }

    /// Ends the innermost recall its own thread serves
    /// ([`Interp::serve_own_recall`]), once its callback has given the
    /// baton back, as [`Interp::serve_recall`] ends a lend. Answers the
    /// baton, whose vacancy the caller frees once this borrow has ended.
    pub(crate) fn leave_own_recall(&mut self) -> crate::sync::Arc<crate::island::InterpBaton> {
        let (served, waited) = (self.activities.strand.own_recalls.pop())
            .expect("a recall served on its own thread is ended once");
        self.leave_recall(served);
        self.pass_unreserved_grant(waited);
        crate::sync::Arc::clone(&self.baton)
    }

    /// Takes back the recall that `thread` posted for a callback of its call
    /// and nothing served, where that thread took its call's vacancy back or
    /// claimed the one above it meanwhile ([`crate::baton::Took::Recall`]):
    /// from the inbox, or from the callbacks held, where a drain in the middle
    /// of a run left it. Served later, it would lend the baton to a thread
    /// that holds it, or that waits for no lend.
    pub(crate) fn withdraw_recall(&mut self, thread: std::thread::ThreadId) {
        let ours = |recall: &Recall| {
            recall.thread == thread
                && matches!(recall.by, Recaller::Call { .. })
                && recall.asks != Asks::End
        };
        if self
            .timer
            .inbox()
            .withdraw(|posted| matches!(posted, Posted::Recall(recall) if ours(recall)))
        {
            #[cfg(test)]
            {
                self.activities.withdrawn += 1;
            }
            return;
        }
        if let Some(at) = (self.activities.held.iter())
            .position(|(recall, waited)| waited.is_none() && ours(recall))
        {
            self.activities.held.remove(at);
            #[cfg(test)]
            {
                self.activities.withdrawn += 1;
            }
        }
    }

    /// Holds `recall`, queued for the guard lock of `retrying` where its
    /// callback's send gave the baton back to be sent again.
    fn file_held(&mut self, recall: Recall, retrying: Option<(usize, crate::guards::GuardKey)>) {
        match retrying {
            Some((address, key)) => self.queue_held_retry(recall, address, key),
            None => self.activities.held.push_back((recall, None)),
        }
    }

    /// Files `recall`, the next recall of a callback whose send gave the
    /// baton back to be sent again once it is granted `key`
    /// ([`Interp::retries_entry_guard`]): its attached activity has kept its
    /// place in `key`'s queue, or been granted the lock from it, and the
    /// recall is held until the lock is granted.
    fn queue_held_retry(&mut self, recall: Recall, address: usize, key: crate::guards::GuardKey) {
        let waited = self.context_owner(address).map(|held| {
            self.activities.guards.queue_retry(key, held, None);
            (key, held)
        });
        self.activities.held.push_back((recall, waited));
    }

    /// Ends the guard waits for `key` of the callbacks whose lends stopped
    /// `granted`, which a release has just made its owner: `granted` runs
    /// only once those callbacks have ended, so their waits would never end.
    /// A wait ended so keeps its place in the lock's queue until it ends, and
    /// is sent again from that place or refused by its caller, as one that
    /// found the lock held so at its start is (Deviation 14). A lender that
    /// is an attached activity's callback leaves the waits as they are, as
    /// at their start.
    pub(crate) fn stop_callbacks_behind(
        &mut self,
        key: crate::guards::GuardKey,
        granted: ActivityId,
    ) {
        let behind = self.activities.strands().find_map(|strand| {
            let first = (strand.lends.iter()).position(|lend| lend.lender == granted)?;
            Some(&strand.lends[first..])
        });
        let Some(lends) = behind else {
            return;
        };
        if self.record(granted).is_some_and(|record| record.attached) {
            return;
        }
        let stopped: Vec<ActivityId> = (lends.iter())
            .map(|lend| lend.lendee)
            .filter(|lendee| {
                self.activities.guards.waiting(*lendee) == Some(crate::guards::Waiting::Guard(key))
            })
            .collect();
        for lendee in stopped {
            if self.activities.end_call_wait(lendee) {
                self.activities.guards.withdraw(lendee);
                continue;
            }
            self.activities.guards.keep_place(lendee);
            if let Some(record) = self.record_of(lendee) {
                record.lock_to_lender = true;
            }
            self.unpark(lendee);
        }
    }

    /// [`Interp::file_completions`], holding a recall where `hold`, an
    /// attached thread's callback or a pool thread's, and serving the held
    /// ones first where not.
    fn file_posts(&mut self, mut posted: VecDeque<Posted>, at: DrainAt, hold: bool) {
        if self.sim.is_some() {
            self.sim_screen_posts(&posted);
        }
        if !hold && !self.activities.held.is_empty() {
            self.timer.requeue(std::mem::take(&mut posted));
            self.serve_held(at);
            posted = self.timer.drain();
        }
        while let Some(next) = posted.pop_front() {
            match next {
                Posted::Completed(completion) => self.file_native_completion(completion),
                Posted::Recall(recall) => {
                    let context = match recall.by {
                        Recaller::Context(address) => Some(address),
                        Recaller::Call { .. } => None,
                    };
                    let retrying = (self.activities.retrying.iter())
                        .position(|(held, _)| Some(*held) == context)
                        .map(|at| self.activities.retrying.swap_remove(at));
                    // A pool thread's recall waits in the same hold as an
                    // attached thread's callback, so neither is served on top
                    // of a callback that runs, between two of its clauses.
                    self.file_held(recall, retrying);
                    if hold {
                        continue;
                    }
                    self.timer.requeue(std::mem::take(&mut posted));
                    self.serve_held(at);
                    posted = self.timer.drain();
                    if self.sim.is_some() {
                        self.sim_screen_posts(&posted);
                    }
                }
                Posted::Output {
                    error: false,
                    bytes,
                } => self.write_out(&bytes),
                Posted::Output { error: true, bytes } => self.write_err(&bytes),
                Posted::Captured {
                    activity,
                    token,
                    error,
                    bytes,
                } => {
                    // Recorded for the wait wherever it is; the activity is
                    // woken only where it is parked on that wait, since any
                    // other park it is in keeps its own wake, and only for
                    // output, which it writes as it arrives.
                    let woken = self.record_of(activity).is_some_and(|record| {
                        record.blocked.capture(token, error, bytes)
                            && !error
                            && record.parked_block == Some(token)
                    });
                    if woken {
                        self.unpark(activity);
                    }
                }
                #[cfg(any(unix, windows))]
                Posted::SocketWaited { activity, token } => {
                    self.activities.in_flight -= 1;
                    let woken = self.record_of(activity).is_some_and(|record| {
                        crate::builtin::rxsock::helper_ended(record, token);
                        let parked = record.parked_socket == Some(token);
                        if parked {
                            record.parked_socket = None;
                        }
                        parked
                    });
                    if woken {
                        self.unpark(activity);
                    }
                }
                Posted::QueueLined { activity, token } => {
                    let waiters = &mut self.activities.service_waiters;
                    if let Some(at) = waiters.iter().position(|&held| held == (activity, token)) {
                        waiters.swap_remove(at);
                        self.unpark(activity);
                    }
                }
                Posted::Panicked(payload) => std::panic::resume_unwind(payload),
                Posted::Halt(arrived) => {
                    self.timer.requests().clear(crate::timer::HALT);
                    self.halt_all_for(arrived);
                }
                Posted::HaltNamed(named) => {
                    self.timer.requests().clear(crate::timer::HALT);
                    self.halt_named(named);
                }
                Posted::TraceNamed(named, on) => self.set_external_trace_named(named, on),
                Posted::TraceAll(on) => self.set_external_trace_all(on),
                Posted::Input(chunk) => {
                    self.input.receive(chunk);
                    self.input_arrived();
                }
                Posted::Returned { activity, frame } => self.vacancy_returned(activity, frame),
                Posted::Unblocked {
                    activity,
                    token,
                    ended,
                } => {
                    self.serve_signal_now();
                    let abandoned = &mut self.activities.abandoned_blocks;
                    if let Some(at) = abandoned.iter().position(|held| *held == token) {
                        abandoned.swap_remove(at);
                        continue;
                    }
                    self.activities.in_flight -= 1;
                    let woken = self.record_of(activity).is_some_and(|record| {
                        record.blocked.end(token, ended) && record.parked_block == Some(token)
                    });
                    if woken {
                        self.unpark(activity);
                    }
                }
            }
        }
    }

    /// Records a call's completion and readies its activity, or drops the
    /// call's frame if its activity no longer waits for it.
    pub(crate) fn file_native_completion(&mut self, completed: Completed) {
        let Completed {
            activity,
            frame,
            completion,
        } = completed;
        self.activities.in_flight -= 1;
        if let Some(call) = self
            .record_of(activity)
            .and_then(|record| record.native_call.as_mut())
            .filter(|call| call.frame() == frame)
        {
            call.complete(completion);
            self.unpark(activity);
        } else {
            self.end_abandoned_call(frame);
        }
    }

    /// `activity`'s record, running or idle, or `None` for a handle no
    /// activity has.
    fn record_of(&mut self, activity: ActivityId) -> Option<&mut Activity> {
        if activity == self.activities.running {
            return Some(&mut self.activity);
        }
        self.activities
            .idle
            .get_mut(activity.index())
            .and_then(Option::as_mut)
            .map(|idle| &mut idle.activity)
    }

    /// Lends the baton to the thread `recall` names, with the activity it
    /// calls back for as the running one, its frames pinned, and the stack
    /// measured from that thread's: the callback or the call's end runs above
    /// the activity that ran last, whose frames stay below. A thread running
    /// no native call of this interpreter's gets no stack to run Rexx code
    /// on. `at` says whether the activity that ran last is in the middle of
    /// its run, and `measured` whether the stack the interpreter measures is
    /// this thread's own, as it is not on a thread that serves held callbacks
    /// in a vacancy it claimed ([`Interp::serve_own_recall`]).
    fn serve_recall(&mut self, recall: Recall, at: DrainAt, measured: bool) {
        let thread = recall.thread;
        let leaves = std::mem::take(&mut self.activities.leaves_callbacks);
        let parked = self.activities.parked_running;
        let served = self.enter_recall(recall, at);
        let baton = crate::sync::Arc::clone(&self.baton);
        let island = crate::island::Island::of(self);
        match served.as_ref().map(|served| served.stack) {
            Some(stack) if measured && stack.room != 0 => {
                // A vacancy the callback's thread makes above this lend may
                // be handed to this thread ([`Interp::start_vacancy_server`]),
                // which serves it on its own stack, measured as before the
                // lend. A thread with no stack to run Rexx code on serves
                // none, nor does one whose stack is not the one measured, nor
                // the lend of a refused callback.
                baton.lend_serving(thread, island, |island| {
                    crate::island::serve_handed(&baton, island, stack);
                });
            }
            _ => baton.lend(thread, island),
        }
        self.leave_recall(served);
        // The next callback served in the same drain finds the activity as
        // this one did.
        self.activities.parked_running = parked.filter(|parked| *parked == self.activities.running);
        self.activities.leaves_callbacks = leaves;
    }

    /// What [`Interp::serve_recall`] does before its lend: answers what its
    /// end restores ([`Interp::leave_recall`]), `None` for a callback refused
    /// because the interpreter has terminated, whose lend changes nothing.
    fn enter_recall(&mut self, recall: Recall, at: DrainAt) -> Option<RecallServed> {
        let Recall {
            by,
            thread: _,
            stack: recalled,
            asks,
        } = recall;
        // Once the interpreter has terminated, a callback is refused
        // (`r[native.threads.end]`): its thread is lent the baton only to
        // find that out and give it straight back.
        if matches!(by, Recaller::Context(address) if address != 0)
            && self.timer.inbox().is_ending()
        {
            return None;
        }
        // Only a callback that takes up room starts the wait for it again: a
        // program that keeps asking for values would else prolong it for ever.
        if asks == Asks::Run {
            self.activities.room_by = None;
        }
        let parked = self.activities.parked_running.take();
        // An embedding instance's root call counts as run below for every
        // lend, whoever calls back: only `Terminate` ends it, and its end
        // can satisfy no wait a callback's loop refuses, a wait on the
        // waiting activity's own message or an inverted one. A call a lend
        // further down counts already is not counted again, so nested lends
        // count each call once.
        let below: Vec<_> = [
            self.recalled_call_in_flight(&by),
            self.root_call_in_flight(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let callback = matches!(by, Recaller::Context(_));
        let named = match by {
            Recaller::Call { activity, frame } => self
                .activities
                .idle
                .get(activity.index())
                .and_then(Option::as_ref)
                .is_some_and(|idle| {
                    idle.activity
                        .native_call
                        .as_ref()
                        .is_some_and(|call| call.frame() == frame)
                        || self.activities.vacancy(activity, frame).is_some()
                })
                .then_some(activity),
            Recaller::Context(address) => self
                .context_owner(address)
                .or_else(|| self.file_attached(address)),
        };
        // A callback stops no activity whose state is all in its record: that
        // one can go on in a loop above.
        let of_call = named.is_some();
        if parked == Some(self.activities.running) && of_call && named != parked {
            self.switch_to_nobody(false);
        }
        let outgoing = self.activities.running;
        // A callback for no activity runs as the one that ran last, which
        // where nobody runs is taken to be main.
        let activity = named
            .or_else(|| (outgoing == NOBODY).then_some(MAIN))
            .filter(|activity| *activity != outgoing);
        // On a thread serving a vacancy with nothing left to run, the
        // activity that made the vacated call is the one stopped until the
        // callback has ended (`r[conc.locks.deviation.14]`),
        // unless the callback is a call's own and the strand set aside for
        // the vacated call can go on beside it.
        let stopped = if outgoing == NOBODY {
            (self.served_caller())
                .filter(|caller| !(of_call && self.goes_on_beside(*caller)))
                .unwrap_or(NOBODY)
        } else {
            outgoing
        };
        let lent = named.is_some_and(|activity| activity != stopped);
        if let Some(activity) = activity {
            self.swap_running(activity, outgoing);
        }
        if let Some(activity) = activity.filter(|_| lent) {
            let below = match at {
                DrainAt::MidRun => Below::Interrupted,
                DrainAt::Stopped => Below::Buried,
            };
            self.activities.strand.owners.push((stopped, below));
            self.activities.push_lend(stopped, activity);
        }
        // A host callback that starts code on an idle native base must not
        // inherit a process signal that arrived between its guest calls.
        // In particular a lone root recall can be selected before a later
        // OS signal post. File earlier signals before a guest activation.
        #[cfg(unix)]
        if matches!(by, Recaller::Context(address) if address != 0)
            && asks == Asks::Run
            && self.halts_given != crate::signal::halts()
            && self.nothing_below(0)
            && self
                .activity
                .native_handles
                .last()
                .is_some_and(|frame| frame.base)
        {
            self.serve_idle_signals();
        }
        // An attached activity runs nothing between its callbacks, so what a
        // callback rooted as a temporary is dropped once it gives the baton
        // back. The references it made are in the base frame's table.
        let temps = (self.activity.attached).then(|| self.roots.activity_mut().push_frame());
        pin_enter!(self, crate::pinning::PinKind::NativeApiCallback);
        let counted = self.activities.strand.runs_below.len();
        for call in below {
            if !self.activities.strand.runs_below.contains(&call) {
                self.activities.strand.runs_below.push(call);
            }
        }
        self.activities.callbacks_lent += usize::from(callback);
        let stack = self.stack;
        self.stack = match recalled {
            RecallStack::Pool(base) => StackBounds::pooled(base, self.pool.stack()),
            RecallStack::Measured(bounds) => bounds,
            RecallStack::Unknown => StackBounds::unknown(stack.base),
        };
        Some(RecallServed {
            outgoing,
            activity,
            lent,
            temps,
            counted,
            callback,
            asks,
            stack,
        })
    }

    /// The activity of the vacated call whose vacancy the strand in force
    /// began with, while its thread has not gone on.
    fn served_caller(&self) -> Option<ActivityId> {
        let (caller, frame) = self.activities.strand.serves?;
        (self.activities.parked.iter())
            .any(|parked| parked.resume == caller && parked.returning == Some(frame))
            .then_some(caller)
    }

    /// Whether the strand set aside for `activity` may be handed the baton
    /// while a callback runs on this one.
    fn goes_on_beside(&self, activity: ActivityId) -> bool {
        (self.parked_for(activity))
            .is_some_and(|at| self.strand_may_go_on(&self.activities.parked[at], None))
    }

    /// What [`Interp::serve_recall`] does once its lend is given back:
    /// restores what [`Interp::enter_recall`] changed.
    fn leave_recall(&mut self, served: Option<RecallServed>) {
        let Some(RecallServed {
            outgoing,
            activity,
            lent,
            temps,
            counted,
            callback,
            asks,
            stack,
        }) = served
        else {
            return;
        };
        if asks == Asks::Run {
            self.activities.room_by = None;
        }
        self.stack = stack;
        self.activities.strand.runs_below.truncate(counted);
        self.activities.callbacks_lent -= usize::from(callback);
        pin_leave!(self);
        if let Some(frame) = temps {
            self.roots.activity_mut().pop_frame(frame);
        }
        if lent {
            self.activities.strand.lends.pop();
            self.activities.strand.owners.pop();
        }
        if let Some(activity) = activity {
            self.swap_running(outgoing, activity);
        }
    }

    /// The call `by` recalls the baton for, by its activity and native
    /// frame, where it counts in flight ([`Activities::in_flight`]), so that
    /// a lend for its callback counts it as run below
    /// ([`Activities::runs_below`]): a pool thread's call, which counts from
    /// its exit, a vacated call while a thread serves its vacancy, or the
    /// call in flight of the activity whose thread context a thread calls
    /// back through, as the thread that created an embedding instance does
    /// for the root's call. An attached thread's callback recalls for no
    /// call.
    fn recalled_call_in_flight(&self, by: &Recaller) -> Option<(ActivityId, u64)> {
        // A lend that counted a call below which is not in flight would hide
        // an unrelated call in flight from the tests that compare the two,
        // and a wait that call may end would be refused.
        match *by {
            Recaller::Call { activity, frame } => {
                let record = if activity == self.activities.running {
                    Some(&self.activity)
                } else {
                    (self.activities.idle.get(activity.index()))
                        .and_then(Option::as_ref)
                        .map(|idle| &idle.activity)
                };
                let pooled = record.is_some_and(|record| {
                    (record.native_call.as_ref()).is_some_and(|call| call.frame() == frame)
                });
                (pooled
                    || (self.activities.vacancy(activity, frame))
                        .is_some_and(|vacancy| vacancy.served))
                .then_some((activity, frame))
            }
            // The callback runs as the activity whose call is out, so that
            // call's completion can resume nothing before the callback has
            // returned.
            Recaller::Context(address) => {
                let (activity, record) = match self.context_owner(address) {
                    Some(owner) => (
                        owner,
                        (self.activities.idle.get(owner.index()))
                            .and_then(Option::as_ref)
                            .map(|idle| &idle.activity),
                    ),
                    None => (
                        self.activities.running,
                        (self.activity.thread.as_ref())
                            .is_some_and(|thread| thread.address() == address)
                            .then_some(&self.activity),
                    ),
                };
                let call = record?.native_call.as_ref()?;
                call.left().then_some((activity, call.frame()))
            }
        }
    }

    /// The embedding instance's root call, by its activity and native frame,
    /// while it is in flight ([`Activities::in_flight`]).
    fn root_call_in_flight(&self) -> Option<(ActivityId, u64)> {
        let (activity, frame) = self.activities.root_call?;
        // An explicit root is never a pooled guest call. Only a
        // vacancy handed to a server counts toward in_flight.
        self.activities
            .vacancy(activity, frame)
            .is_some_and(|vacancy| vacancy.served && !vacancy.returned)
            .then_some((activity, frame))
    }

    /// Whether this native call is the embedding instance's root vacancy.
    pub(crate) fn is_embedding_root_call(&self, frame: u64) -> bool {
        self.activities.root_call == Some((self.activities.running, frame))
    }

    /// Notes that the running activity's native call, in its native frame
    /// `frame`, is the embedding instance's root call, which waits until
    /// `Terminate`.
    pub(crate) fn note_root_call(&mut self, frame: u64) {
        self.activities.root_call = Some((self.activities.running, frame));
    }

    /// Ends the embedding instance's root call where the running activity's
    /// native call in its native frame `frame` is that call, once its
    /// completion is drained or abandoned.
    pub(crate) fn end_root_call(&mut self, frame: u64) {
        if self.activities.root_call == Some((self.activities.running, frame)) {
            self.activities.root_call = None;
        }
    }

    /// Marks the running activity as a callback that runs, as a lend to it
    /// does, where `running`, and ends that where not.
    #[cfg(test)]
    pub(crate) fn pretend_callback_runs(&mut self, running: bool) {
        if running {
            let activity = self.activities.running;
            self.activities.push_lend(activity, activity);
        } else {
            self.activities.strand.lends.pop();
        }
    }

    /// The address of a context `AttachThread` would have built for a foreign
    /// thread, pending until a callback through it files it.
    #[cfg(test)]
    pub(crate) fn pending_attached_context(&self) -> Option<usize> {
        self.activities.thread_table.build_attached_context()
    }

    /// The attached activities filed and not yet ended.
    pub(crate) fn attached_count(&self) -> usize {
        self.activities.attached
    }

    /// The first callback through the context at `address` that `AttachThread`
    /// built for a thread with no activity of this interpreter
    /// (`r[native.threads.attach]`): files the attached activity whose context
    /// it is, idle until a callback through it runs it, with a base native
    /// frame for what those callbacks make, and answers its handle. `None`
    /// where `address` is no such context. As a spawn does, it makes guards
    /// live and numbers the running activity.
    fn file_attached(&mut self, address: usize) -> Option<ActivityId> {
        let thread = self.activities.thread_table.take_pending(address)?;
        self.guards_go_live(None);
        if self.activities.running != NOBODY {
            self.activity_number();
        }
        let mut idle = self.new_activity();
        idle.activity.thread = Some(thread);
        idle.activity.attached = true;
        let table = &mut self.activities;
        let id = match table.free.pop() {
            Some(index) => ActivityId(index),
            None => {
                table.idle.push(None);
                ActivityId(u32::try_from(table.idle.len() - 1).expect("handles fit u32"))
            }
        };
        table.idle[id.index()] = Some(idle);
        table.attached += 1;
        self.with_idle_activity(id, Interp::push_attached_frame);
        self.watch_vacancies_awaiting_others();
        Some(id)
    }

    /// The last `DetachThread` of the attached activity whose thread context
    /// is at `context`, idle: its base frame's references are released, and
    /// its handle and number are freed, and the answer is true. The context,
    /// which the thread holds the address of, is kept, as `AttachThread`
    /// built it, and this interpreter holds no clone of it afterwards.
    /// Anything else, an activity running or not attached, is left as it is.
    pub(crate) fn detach_activity(&mut self, context: usize) -> bool {
        let Some(id) = self.context_owner(context) else {
            return false;
        };
        let attached = self.activities.idle[id.index()]
            .as_ref()
            .is_some_and(|idle| idle.activity.attached);
        if !attached {
            return false;
        }
        self.with_idle_activity(id, Interp::pop_attached_frame);
        let table = &mut self.activities;
        let Some(mut idle) = table.idle[id.index()].take() else {
            unreachable!("an attached handle names an idle activity");
        };
        table.pool_frames(&mut idle.roots);
        table.ready.retain(|ready| *ready != id);
        table.free.push(id.0);
        if table.pooled.len() <= MAX_POOLED {
            table.pooled.push_back(idle.activity.number);
        }
        table.attached -= 1;
        true
    }

    /// Starts a pool thread that serves the innermost vacancy, which the
    /// calling thread has claimed from a native call running with the baton
    /// vacated: it is handed the vacancy, runs the other activities and
    /// serves the recalls posted meanwhile, until the call returns
    /// ([`Interp::serve_vacancy`]). Answers the thread, or `None` where the
    /// pool has none to give, so that the claimer serves its own recall in
    /// the vacancy ([`Interp::serve_own_recall`]) or frees it again. Where
    /// the call was made by a callback that a thread lent the baton for and
    /// waits on ([`Interp::serve_recall`]), and the pool has none to give or
    /// more callbacks than [`pool::Pool::strand_bound`] are under way, that
    /// thread serves it instead: what it runs lies above the activity it
    /// stopped, so the call goes on only once that has ended
    /// (`r[native.threads.blocking.deviation.235]`).
    pub(crate) fn start_vacancy_server(&self) -> Option<std::thread::ThreadId> {
        #[cfg(test)]
        if self
            .recall_posted
            .as_ref()
            .is_some_and(|path| path.exists())
        {
            return None;
        }
        let lends = (self.activities.strands()).map(|strand| strand.lends.len());
        if lends.sum::<usize>() > self.pool.strand_bound()
            && let Some(lender) = self.baton.lender_serving_below()
        {
            return Some(lender);
        }
        let Some(worker) = self.pool.reserve().ok().flatten() else {
            return self.baton.lender_serving_below();
        };
        let server = worker.thread();
        let baton = crate::sync::Arc::clone(&self.baton);
        let inbox = self.timer.inbox();
        worker.run(Box::new(move || {
            pool::posting_panics(&inbox, &baton, || {
                let probe = 0u8;
                let mut lent = crate::island::Lent::wait(&baton);
                let interp = lent.interp();
                let stack = StackBounds::pooled((&raw const probe).addr(), interp.pool.stack());
                if interp.serve_vacancy(stack) {
                    // The baton went on to another thread as the strand ended.
                    std::mem::forget(lent);
                }
            });
        }));
        Some(server)
    }

    /// On the thread the innermost vacancy was handed to, with its stack's
    /// bounds: runs the other activities on a strand of its own, with the
    /// vacating thread's set aside, and serves what is posted. The call counts
    /// in flight until it has returned, so a loop idles for its return rather
    /// than refusing a wait. A failure the other activities answer that is not
    /// a condition is kept for the program's end, and only posts are served
    /// after it.
    ///
    /// The strand ends, with no activity's frames on it, once an activity is
    /// picked whose frames lie on a strand set aside, such as the one whose
    /// call has returned, or, where none is ready, once a strand set aside has
    /// a loop that can wait for the next in its place. Either is handed the
    /// baton. Answers whether it ended so; not where no vacancy was recorded,
    /// which the caller gives back as it was handed. Either way the
    /// interpreter is not this thread's to touch afterwards.
    pub(crate) fn serve_vacancy(&mut self, stack: StackBounds) -> bool {
        let Some(vacancy) = self.activities.strand.vacancies.last() else {
            return false;
        };
        let caller = self.activities.running;
        debug_assert!(
            vacancy.activity == caller,
            "a vacancy served with another activity running than its call's"
        );
        let (frame, thread) = (vacancy.frame, vacancy.thread);
        self.begin_strand_above(caller, frame, thread);
        self.run_unowned(stack);
        true
    }

    /// Begins the strand of the thread that serves the innermost vacancy,
    /// which `caller`'s call in the native frame `frame` made on `thread`,
    /// whose strand is set aside. The caller is ready at once where the
    /// call's return has been filed already, as by a callback that ran in the
    /// vacancy before this thread was handed it.
    fn begin_strand_above(
        &mut self,
        caller: ActivityId,
        frame: u64,
        thread: std::thread::ThreadId,
    ) {
        self.switch_to_nobody(false);
        self.activities.put_back(0);
        let below = std::mem::take(&mut self.activities.strand);
        self.park_strand(below, thread, caller, Some(frame));
        self.activities.strand.serves = Some((caller, frame));
        let vacancy = (self.activities.vacancy_mut(caller, frame))
            .expect("the strand just set aside has the vacancy");
        vacancy.served = true;
        if vacancy.returned {
            self.activities.make_ready(caller);
        } else {
            self.activities.in_flight += 1;
        }
    }

    /// Has [`NOBODY`] running in place of the running activity, which has
    /// `ended` or not.
    fn switch_to_nobody(&mut self, ended: bool) {
        if self.activities.nobody.is_none() {
            self.activities.nobody = Some(self.activity_record(false));
        }
        self.switch_to(NOBODY, ended);
    }

    /// On a thread whose strand has just begun, with [`NOBODY`] running and
    /// its stack bounds: runs the ready activities and serves what is posted
    /// until its strand ends, as [`Interp::serve_vacancy`] says.
    fn run_unowned(&mut self, stack: StackBounds) {
        self.stack = stack;
        #[cfg(unix)]
        {
            self.activities.strand.unowned = true;
        }
        let mut failed = false;
        loop {
            if !failed {
                match self.pick_and_run() {
                    Ok(Some((next, ended))) => {
                        let at = self
                            .parked_for(next)
                            .expect("a strand goes on with the activity picked");
                        self.end_served(at, true, ended);
                        return;
                    }
                    Ok(None) => {}
                    Err(failure) => {
                        // The innermost loop that picks answers it, as where
                        // it ran the activity itself: at once, or once one
                        // can go on.
                        if self.activities.strand_failure.is_none() {
                            self.activities.strand_failure = Some(failure);
                        } else {
                            self.keep_late_failure(failure);
                        }
                        if let Some(at) = self.strand_that_picks() {
                            self.end_served(at, false, false);
                            return;
                        }
                        failed = true;
                        continue;
                    }
                }
            } else {
                // Only what is posted is served, and what it readies is
                // left to the strands set aside.
                let returned = (self.activities.ready.iter())
                    .position(|&ready| self.goes_on_after_this(ready));
                if let Some(at) = returned
                    && let Some(next) = self.activities.ready.remove(at)
                {
                    let at = self
                        .parked_for(next)
                        .expect("a strand goes on with the activity picked");
                    self.end_served(at, true, false);
                    return;
                }
            }
            if let Some(at) = self.strand_that_picks() {
                self.end_served(at, false, false);
                return;
            }
            let posted = self.timer.idle();
            self.file_completions(posted, DrainAt::Stopped);
        }
    }

    /// The loop of [`Interp::serve_vacancy`], which no activity owns: runs
    /// ready activities until it picks one whose frames lie on a strand set
    /// aside that may go on, which it answers, or none is ready and a strand
    /// set aside can wait for the next ([`Interp::strand_that_picks`]), or
    /// nothing can run. [`NOBODY`] runs on return, except where an activity is
    /// answered, with whether the one that runs, which its strand's thread
    /// switches from, has ended.
    fn pick_and_run(&mut self) -> Result<Option<(ActivityId, bool)>, Failure> {
        let mut ended = false;
        let answer = loop {
            let picked = match self.next_runnable(NOBODY, 0, ended) {
                Ok(picked) => picked,
                Err(failure) => break Err(failure),
            };
            let Some(ready) = picked else {
                break Ok(None);
            };
            if self.goes_on_after_this(ready) {
                break Ok(Some((ready, ended)));
            }
            if ready != self.activities.running {
                self.switch_to(ready, ended);
            }
            let parked = self.run_until_park(None);
            #[cfg(unix)]
            if self.activities.strand.ends_program {
                self.end_forked_program(parked);
            }
            ended = !matches!(parked, Ok(true));
            if let Err(failure) = parked {
                break Err(failure);
            }
            // Main's end is main's thread's to answer.
            if self.root_ended(MAIN) && self.goes_on_after_this(MAIN) {
                break Ok(Some((MAIN, ended)));
            }
        };
        if self.activities.running != NOBODY && !matches!(answer, Ok(Some(_))) {
            self.switch_to(NOBODY, ended);
        }
        self.activities.put_back(0);
        answer
    }

    /// Whether `activity`, picked in the loop of `me`, goes on once the baton
    /// is handed to the strand its frames lie on.
    fn goes_on_elsewhere(&self, me: ActivityId, activity: ActivityId) -> bool {
        if me == NOBODY {
            self.goes_on_after_this(activity)
        } else {
            self.resumes_a_strand(activity)
        }
    }

    /// [`Interp::resumes_a_strand`], for this thread's strand, which ends as
    /// it hands the baton on: this thread then goes back to wait for its lend
    /// below the vacancy it serves, where it serves one that a callback of
    /// its lend made ([`crate::island::serve_handed`]).
    fn goes_on_after_this(&self, activity: ActivityId) -> bool {
        self.strand_resumed_with(activity, Some(std::thread::current().id())) == Some(true)
            && !self.stopped_by_a_lend(activity)
    }

    /// Where the strand set aside last is whose loop picks again once it is
    /// handed the baton, and which may go on once this thread's has ended.
    fn strand_that_picks(&self) -> Option<usize> {
        let here = Some(std::thread::current().id());
        (self.activities.parked.iter())
            .rposition(|parked| parked.returning.is_none() && self.strand_may_go_on(parked, here))
    }

    /// Ends the strand [`Interp::run_unowned`] runs on, whose running
    /// activity, or [`NOBODY`], has `ended` or not, and hands the baton to
    /// the strand set aside at `at`, whose activity was picked to run where
    /// `woken`, and whose loop picks again otherwise.
    fn end_served(&mut self, at: usize, woken: bool, ended: bool) {
        let target = self.activities.parked.remove(at);
        if self.activities.running != target.resume {
            self.switch_to(target.resume, ended);
        }
        let served = std::mem::replace(&mut self.activities.strand, target.strand);
        debug_assert!(
            served.owners.is_empty()
                && served.set_aside.is_empty()
                && served.lends.is_empty()
                && served.vacancies.is_empty(),
            "a served strand ended with frames on it"
        );
        self.stack = self.activities.strand.stack;
        self.activities.resumed_woken = woken;
        let baton = crate::sync::Arc::clone(&self.baton);
        baton.end_strand(target.thread, crate::island::Island::of(self));
    }

    /// Whether a strand set aside goes on once `activity` is picked to run:
    /// its frames lie on that strand's thread, and the strand of a vacated
    /// call goes on only once the call has returned. An activity that a lend
    /// for a callback stopped goes on only once that lend has ended
    /// (`r[conc.locks.deviation.14]`).
    fn resumes_a_strand(&self, activity: ActivityId) -> bool {
        self.strand_resumed_by(activity) == Some(true) && !self.stopped_by_a_lend(activity)
    }

    /// Whether a lend for a callback stopped `activity`, on any strand: the
    /// callback's own native call may have another strand in force meanwhile.
    /// Of the lends `activity` takes part in, the last decides: a callback of
    /// its own that a later lend runs is not stopped by the earlier one.
    fn stopped_by_a_lend(&self, activity: ActivityId) -> bool {
        (self.activities.strands())
            .flat_map(|strand| &strand.lends)
            .filter(|lend| lend.lender == activity || lend.lendee == activity)
            .max_by_key(|lend| lend.number)
            .is_some_and(|lend| lend.lender == activity)
    }

    /// Where the strand set aside is that goes on once `activity` is picked:
    /// the one its frames lie on, or else the last whose loop waits for it.
    fn parked_for(&self, activity: ActivityId) -> Option<usize> {
        let parked = &self.activities.parked;
        (parked.iter())
            .rposition(|parked| parked.resume == activity && parked.pinned)
            .or_else(|| (parked.iter()).rposition(|parked| parked.resume == activity))
    }

    /// Whether the innermost frames of `activity` lie on a strand set aside,
    /// which goes on once it is picked. Where it waits in a loop of the strand
    /// in force from frames below that loop, they lie there: a strand set
    /// aside may hold older ones, as that of its native call does while a
    /// callback of the call waits.
    fn pinned_elsewhere(&self, activity: ActivityId) -> bool {
        let waits_here = (self.activities.strand.owners.iter())
            .any(|&(owner, below)| owner == activity && below == Below::Buried);
        !waits_here
            && self
                .parked_for(activity)
                .is_some_and(|at| self.activities.parked[at].pinned)
    }

    /// For the strand set aside that `activity` goes on with, whether it
    /// may go on now; `None` where there is none. Its call, where it is a
    /// vacated call's, has returned, and each thread that lent the baton for
    /// a callback on it waits for that lend directly
    /// ([`crate::baton::Baton::may_go_on`]).
    fn strand_resumed_by(&self, activity: ActivityId) -> Option<bool> {
        self.strand_resumed_with(activity, None)
    }

    /// [`Interp::strand_resumed_by`], with `returning` the thread that goes
    /// back to wait for its lend on that strand as it hands the baton on.
    fn strand_resumed_with(
        &self,
        activity: ActivityId,
        returning: Option<std::thread::ThreadId>,
    ) -> Option<bool> {
        let parked = &self.activities.parked[self.parked_for(activity)?];
        let returned = parked.returning.is_none_or(|frame| {
            (self.activities.vacancy(activity, frame)).is_none_or(|vacancy| vacancy.returned)
        });
        Some(returned && self.strand_may_go_on(parked, returning))
    }

    /// Whether the baton may be handed to the strand `parked`: its frames
    /// still reach this interpreter ([`Activities::left_behind`]), and its
    /// lends allow it ([`crate::baton::Baton::may_go_on`], which says what
    /// `returning` is).
    fn strand_may_go_on(
        &self,
        parked: &ParkedStrand,
        returning: Option<std::thread::ThreadId>,
    ) -> bool {
        (self.activities.left_behind).is_none_or(|last| parked.id > last)
            && self.baton.may_go_on(parked.thread, returning)
    }

    /// In the loop of `me`, whose running activity has `ended` or not, with
    /// `next` picked to run, whose frames lie on a strand set aside
    /// ([`Interp::resumes_a_strand`]): sets this thread's strand aside, to go
    /// on once `me` is picked, puts `next`'s in force and hands its thread a
    /// turn, and waits until a thread hands the baton back. Answers whether
    /// `me` was picked to run then; otherwise its loop picks again. Either
    /// way `me` is running. So does the loop of `next` pick again where it
    /// waits on a message it runs itself ([`Interp::stuck_strand`]).
    fn take_turn(
        &mut self,
        me: ActivityId,
        next: ActivityId,
        ended: bool,
    ) -> Result<bool, Failure> {
        let at = self
            .parked_for(next)
            .expect("a turn taken to an activity no strand goes on with");
        let target = self.activities.parked.remove(at);
        if self.activities.running != next {
            self.switch_to(next, ended);
        }
        // One of them may lie below a loop of the strand that goes on.
        self.activities.put_back(0);
        let here = std::mem::replace(&mut self.activities.strand, target.strand);
        let id = self.park_strand(here, std::thread::current().id(), me, None);
        self.stack = self.activities.strand.stack;
        self.activities.resumed_woken = !self.waits_on_a_message_it_runs(next);
        let baton = crate::sync::Arc::clone(&self.baton);
        let _ = baton.hand_turn(target.thread, crate::island::Island::of(self));
        self.turn_back(me, id)
    }

    /// In the loop of `me`, whose running activity has `ended` or not, on a
    /// wait with Rust frames below that loop or on the host, with another activity
    /// ready or a call's callback held: has a pool thread run it and the
    /// others on a strand of its own
    /// ([`Interp::run_unowned`]), with this thread's set aside, to go on once
    /// `me` is picked, so that no frames of theirs come to lie above `me`'s.
    /// Answers as [`Interp::take_turn`], or `None`, with nothing changed,
    /// where the pool gives no thread or [`pool::Pool::strand_bound`] waits
    /// are set aside and the thread is optional.
    fn start_strand(
        &mut self,
        me: ActivityId,
        ended: bool,
        required: bool,
    ) -> Result<Option<bool>, Failure> {
        // A started activity that may call out cannot run on the host
        // thread: a classic handler would see the caller's TLS. The
        // budget limits optional nested waits, not this required worker.
        if !required && self.activities.waits_set_aside() >= self.pool.strand_bound() {
            return Ok(None);
        }
        let Some(worker) = self.pool.reserve_strand().ok().flatten() else {
            return Ok(None);
        };
        let server = worker.thread();
        let baton = crate::sync::Arc::clone(&self.baton);
        let inbox = self.timer.inbox();
        worker.run_strand(Box::new(move || {
            pool::posting_panics(&inbox, &baton, || {
                let probe = 0u8;
                let mut lent = crate::island::Lent::wait(&baton);
                let interp = lent.interp();
                let stack = StackBounds::pooled((&raw const probe).addr(), interp.pool.stack());
                interp.run_unowned(stack);
                // The baton went on to another thread as the strand ended.
                std::mem::forget(lent);
            });
        }));
        self.switch_to_nobody(ended);
        self.activities.put_back(0);
        let here = std::mem::take(&mut self.activities.strand);
        let id = self.park_strand(here, std::thread::current().id(), me, None);
        let baton = crate::sync::Arc::clone(&self.baton);
        let _ = baton.start_strand(server, crate::island::Island::of(self));
        self.turn_back(me, id).map(Some)
    }

    /// Once the baton is back on this thread, which set the strand numbered
    /// `id` aside for `me`: whether `me` was picked to run; otherwise its loop
    /// picks again, or answers the failure the last strand ended with. Either
    /// way `me` is running.
    fn turn_back(&mut self, me: ActivityId, id: u64) -> Result<bool, Failure> {
        let woken = std::mem::take(&mut self.activities.resumed_woken);
        // A thread whose job panicked hands the baton on without the strand
        // it held it by ([`crate::baton::Baton::give_back`]). This one takes
        // its own and picks again, which drains the panic and goes on with it.
        if let Some(at) = (self.activities.parked.iter()).position(|parked| parked.id == id) {
            self.activities.strand = self.activities.parked.remove(at).strand;
            self.stack = self.activities.strand.stack;
            if self.activities.running != me {
                self.switch_to(me, false);
            }
            return Ok(false);
        }
        match self.activities.strand_failure.take() {
            Some(failure) => {
                self.activities.ready.retain(|ready| *ready != me);
                Err(failure)
            }
            None => Ok(woken),
        }
    }

    /// Sets `strand`, this thread's stack measured, aside for `thread` to go
    /// on with once `resume` is picked ([`ParkedStrand`]), and answers its
    /// number.
    fn park_strand(
        &mut self,
        mut strand: Strand,
        thread: std::thread::ThreadId,
        resume: ActivityId,
        returning: Option<u64>,
    ) -> u64 {
        debug_assert!(
            strand.set_aside.is_empty(),
            "a ready activity left where no loop picks"
        );
        strand.stack = self.stack;
        let pinned = returning.is_some()
            || (strand.owners.last())
                .is_none_or(|&(owner, below)| owner != resume || below != Below::Free);
        self.activities.set_apart += 1;
        let id = self.activities.set_apart;
        self.activities.parked.push(ParkedStrand {
            id,
            strand,
            thread,
            resume,
            pinned,
            returning,
        });
        id
    }

    /// The return of `activity`'s native call in the native frame `frame`,
    /// which ran with the baton vacated: the thread serving the vacancy
    /// stops. A return posted for a vacancy nobody served, or one already
    /// reclaimed, changes nothing.
    fn vacancy_returned(&mut self, activity: ActivityId, frame: u64) {
        let Some(vacancy) = self.activities.vacancy_mut(activity, frame) else {
            return;
        };
        vacancy.returned = true;
        if vacancy.served {
            self.activities.in_flight -= 1;
            self.activities.make_ready(activity);
        }
    }

    /// Records the native call of the running activity in the native frame
    /// `frame` as one about to run with the baton vacated.
    pub(crate) fn push_vacancy(&mut self, frame: u64) {
        #[cfg(test)]
        VACATES.with(|vacates| vacates.set(vacates.get() + 1));
        let activity = self.activities.running;
        let progress = self.set_callback_progress(Progress::Waits);
        self.activities.strand.vacancies.push(Vacancy {
            activity,
            frame,
            thread: std::thread::current().id(),
            served: false,
            returned: false,
            progress,
        });
    }

    /// Drops the record [`Interp::push_vacancy`] made, once the call has
    /// finished on the baton.
    pub(crate) fn pop_vacancy(&mut self, frame: u64) {
        let popped = self.activities.strand.vacancies.pop();
        debug_assert!(
            popped
                .as_ref()
                .is_some_and(|vacancy| vacancy.frame == frame),
            "a vacancy dropped out of order"
        );
        if let Some(progress) = popped.and_then(|vacancy| vacancy.progress) {
            self.set_callback_progress(progress);
        }
    }

    /// The idle activity whose thread context is at `address`.
    fn context_owner(&self, address: usize) -> Option<ActivityId> {
        let index = self.activities.idle.iter().position(|idle| {
            idle.as_ref()
                .and_then(|idle| idle.activity.thread.as_ref())
                .is_some_and(|thread| thread.address() == address)
        })?;
        Some(ActivityId(u32::try_from(index).expect("handles fit u32")))
    }

    /// Makes the idle `next` the running activity in place of `running`,
    /// whose record goes under its own handle, as [`Interp::switch_to`] does
    /// without a switch's other work.
    fn swap_running(&mut self, next: ActivityId, running: ActivityId) {
        let table = &mut self.activities;
        let Some(mut idle) = table.take_idle(next) else {
            unreachable!("a recalled handle names an idle activity");
        };
        std::mem::swap(&mut self.activity, &mut idle.activity);
        std::mem::swap(self.roots.activity_mut(), &mut idle.roots);
        // The key a compound read holds is the outgoing activity's, and the
        // incoming one may be in the middle of a clause of its own: one
        // waiting off the baton for a native call, which pushed nothing.
        self.shared_key_for = None;
        #[cfg(feature = "sharing")]
        self.heap.share_as(self.activity.sharing_tag);
        table.file_idle(running, idle);
        table.running = next;
        // As in `switch_to`.
        if self.activity.trace_request.is_some() {
            self.clause_exits = true;
        }
    }

    /// Has the timer watch each vacancy of a native call that began while no
    /// other activity was alive ([`Interp::vacated`]), now that one is: a
    /// callback of such a call that starts an activity the call then waits
    /// for does not leave the call stopping it. Costs nothing where no
    /// vacancy is on the stack.
    pub(crate) fn watch_vacancies_awaiting_others(&self) {
        if (self.activities.strands()).all(|strand| strand.vacancies.is_empty()) {
            return;
        }
        let timer = self.timer.handle();
        for number in self.baton.take_awaiting_others() {
            timer.watch(crate::sync::Arc::clone(&self.baton), number);
        }
    }

    /// Whether the running activity delivers another activity's trace line,
    /// pinned, while an activation of it holds a guard. Such a delivery does
    /// not give the kernel to another activity
    /// (`r[conc.locks.trace.deviation.14]`): one that ran meanwhile and traced
    /// into the same destination would wait for that guard on an activity
    /// buried below it. So its native calls and its requests of the API
    /// service do not have the vacated baton handed to a thread that runs the
    /// others once they have run a slice ([`Interp::vacated`]).
    pub(crate) fn delivery_keeps_the_kernel(&self) -> bool {
        self.activity.pin_depth > 0 && self.activity.delivering && self.delivering_holds_a_guard()
    }

    /// Whether an activity other than the running one is alive.
    pub(crate) fn others_live(&self) -> bool {
        let running = usize::from(self.activities.running != NOBODY);
        self.activities.idle.len() - running > self.activities.free.len()
    }

    /// Moves every sleeper whose deadline is due to the ready queue, in
    /// deadline order.
    fn wake_due_sleepers(&mut self) {
        let now = self.now();
        let table = &mut self.activities;
        while let Some(Reverse((deadline, _, sleeper))) = table.sleepers.peek().copied() {
            if deadline > now {
                break;
            }
            table.sleepers.pop();
            table.make_ready(sleeper);
        }
    }

    /// [`Interp::run_started_activities`] until it has nothing left to run or
    /// the run's deadline has passed, with each failure it answered on the
    /// way, in order.
    pub(crate) fn run_started_to_end(&mut self) -> Vec<(Failure, Vec<crate::FailureSite>)> {
        let mut failures = self.take_late_failures();
        while let Err(failure) = self.run_started_activities() {
            let last = matches!(failure, Failure::Deadline)
                || self.sim_is_stuck()
                || std::mem::take(&mut self.activities.ended_stuck);
            failures.push((failure, Vec::new()));
            if last {
                break;
            }
        }
        // An attached thread's message that ran beside this may have been
        // refused a wait.
        failures.extend(self.take_late_failures());
        failures
    }

    /// The `UNINIT`s a collection readied, run on an activity whose dispatch
    /// has ended or whose activation returns. The first refusal they meet is
    /// answered; the later ones are kept for the program's end, in order.
    pub(crate) fn run_ending_uninits(&mut self) -> Result<(), Failure> {
        let mut refused = self.run_ready_uninits().into_iter();
        let Some(first) = refused.next() else {
            return Ok(());
        };
        for loud in refused {
            self.keep_late_failure(loud.into());
        }
        Err(first.into())
    }

    /// The failures kept for the program's end, in order.
    pub(crate) fn take_late_failures(&mut self) -> Vec<(Failure, Vec<crate::FailureSite>)> {
        let undelivered = self.activities.strand_failure.take();
        let mut failures = std::mem::take(&mut self.activities.late_failures);
        failures.extend(undelivered);
        failures
            .into_iter()
            .map(|failure| (failure, Vec::new()))
            .collect()
    }

    /// A failure another activity answered main's root loop with after
    /// main's own end, kept for the program's end to report.
    pub(crate) fn keep_late_failure(&mut self, failure: Failure) {
        self.activities.late_failures.push(failure);
    }

    /// Runs every started activity to its end, for the end of the program.
    /// Where the activities that remain wait for something nothing left can
    /// bring about, the wait is refused as it is while the main program runs
    /// (`r[conc.halt.end.alive]`, Deviation 20), and the program ends without
    /// waiting for them (`r[conc.halt.deviation.21]`). Once waits are no
    /// longer refused as unending, the end waits for them instead.
    pub(crate) fn run_started_activities(&mut self) -> Result<(), Failure> {
        self.activities.main_finished = true;
        self.cancel_wait();
        self.activities.strand.end_level = Some(self.activities.strand.owners.len());
        let ended = self.run_to_end();
        self.activities.strand.end_level = None;
        ended
    }

    /// [`Interp::run_started_activities`]' loop. Where the activities that
    /// remain wait for something nothing left can bring about and waits are
    /// not refused as unending ([`Interp::refuses_unending_waits`]), it
    /// waits for a post and runs them again, unless one of them waits on its
    /// own message ([`Interp::waits_on_its_own_message`]), which is refused.
    fn run_to_end(&mut self) -> Result<(), Failure> {
        loop {
            self.run_others(false)?;
            let table = &self.activities;
            let me = table.running.index();
            // An attached activity idle between its callbacks does not hold
            // the end (`r[native.threads.end]`). One inside a callback does:
            // the callback's lend lasts until it returns, and while one lasts
            // `run_others` waits for a post rather than answer that nothing
            // can run, so an attached activity found here is between
            // callbacks.
            let others = (table.idle.iter().enumerate()).any(|(index, idle)| {
                index != me
                    && idle.as_ref().is_some_and(|idle| !idle.activity.attached)
                    && !(table.gone.iter()).any(|gone| gone.index() == index)
            });
            if !others {
                return Ok(());
            }
            // A held callback can run, so it keeps the end from refusing.
            if table.ready.is_empty()
                && table.sleepers.is_empty()
                && table.held.is_empty()
                && table.input_waiters.is_empty()
                && table.in_flight == table.runs_below()
            {
                if self.sim.is_some() {
                    return Err(self.sim_endless_wait());
                }
                if self.refuses_unending_waits() || self.waits_on_its_own_message() {
                    self.activities.ended_stuck = true;
                    return Err(Loud::unsatisfiable_wait().into());
                }
                // A thread an external native library started may attach
                // and end the wait, so the end waits for it as ooRexx does
                // (Deviation 20).
                self.idle_for_posts()?;
            }
        }
    }

    /// Runs ready activities with the running one set aside, until it is
    /// ready again, it has ended as main ends in another loop, or nothing can
    /// run. It is running again on return. The running activity is `buried`
    /// where it waits from Rust frames below this loop; a buried activity is
    /// not run by a loop above its own: it is set aside and goes back to the
    /// ready queue for its own loop when this one returns. An activity whose
    /// state is all in its record runs in any loop.
    fn run_others(&mut self, buried: bool) -> Result<Waited, Failure> {
        self.run_round(buried).map(|(waited, _)| waited)
    }

    /// [`Interp::run_others`], answering besides whether the loop set aside
    /// a buried activity that was ready.
    fn run_round(&mut self, buried: bool) -> Result<(Waited, bool), Failure> {
        let me = self.activities.running;
        let level = self.activities.strand.owners.len();
        let probe = 0u8;
        if self.stack_exhausted(&raw const probe) {
            self.activities.ready.retain(|ready| *ready != me);
            return Err(Raised::insufficient_stack().into());
        }
        let below = if buried { Below::Buried } else { Below::Free };
        self.activities.strand.owners.push((me, below));
        let waited = self.run_others_from(me, level, buried);
        let set_aside = self.activities.put_back(level);
        self.activities.strand.owners.pop();
        waited.map(|waited| (waited, set_aside))
    }

    /// Try only a fresh send on a host waiting for another activity.
    /// Switching and completing it must not run user code. No collection,
    /// trace, request poll or deadline check may intervene. The selected
    /// activity keeps its turn and its ordinary completion and wakeups.
    fn prepare_host_return(&mut self, ready: ActivityId) -> Option<HostReturn> {
        #[cfg(feature = "ir-view")]
        if self.stepping() {
            return None;
        }
        if self.activities.main_finished
            || self.clause_countdown <= 1
            || self.clause_exits
            || self.exits.is_some()
            || self.switch.is_some()
            || self.sim.is_some()
            || self.stress_collect
            || self.heap_limit.is_some()
            || self.processing_uninits
            || !self.uninit_ready.is_empty()
            || self.trace_refusal.is_some()
            || self.boundary_posts.is_some()
            || self
                .timer
                .requests()
                .pending(crate::timer::INBOX | crate::timer::HALT)
        {
            return None;
        }
        // Borrow the candidate independently of the dispatch tables. The
        // lookup cannot allocate on the Rexx heap or run the scheduler.
        let idle = self.activities.take_idle(ready)?;
        let a = &idle.activity;
        let value = match (&a.first, &a.root_then) {
            (Some(First::Send(send)), Some(Then::Started(message)))
                if !a.delivering
                    && !a.halted_by_signal
                    && !a.woken_by_halt
                    && a.trace_request.is_none()
                    && a.leaf_method_is_quiet() =>
            {
                self.started_return(send, *message)
            }
            _ => None,
        };
        self.activities.file_idle(ready, idle);
        value
    }

    /// [`Interp::run_others`]' loop, the one at `level` of the stack. An
    /// activity picked whose frames lie on a strand set aside is handed a
    /// turn ([`Interp::take_turn`]). A call's callback that comes while the
    /// loop is `buried` is served on another strand where one can start, since
    /// served here it would lie above `me` and stop it until it returned.
    fn run_others_from(
        &mut self,
        me: ActivityId,
        level: usize,
        buried: bool,
    ) -> Result<Waited, Failure> {
        // Whether the running activity, where it is not `me`, ended its slice
        // by ending.
        let mut ended = false;
        let mut leaves = buried;
        loop {
            // Main may have ended on another thread while this one waited for
            // its turn.
            if self.activities.running == me && self.root_ended(me) {
                return Ok(Waited::Woken);
            }
            self.activities.leaves_callbacks = std::mem::replace(&mut leaves, buried);
            let picked = self.next_runnable(me, level, ended);
            self.activities.leaves_callbacks = false;
            let woken = match picked {
                Ok(woken) => woken,
                Err(failure) => {
                    if self.activities.running != me {
                        self.activities.ready.retain(|ready| *ready != me);
                        self.switch_to(me, ended);
                    }
                    return Err(failure);
                }
            };
            let mut local = None;
            match woken {
                Some(NOBODY) => {
                    match self.start_strand(me, ended, false)? {
                        Some(true) => return Ok(Waited::Woken),
                        Some(false) => ended = false,
                        None => {
                            leaves = false;
                            // No strand is left for the held callbacks, so
                            // one that yields holds them again.
                            if let Some(lend) = (self.activities.strand.lends.last_mut())
                                .filter(|lend| lend.progress == Progress::Yields)
                            {
                                lend.progress = Progress::Runs;
                            }
                        }
                    }
                    continue;
                }
                Some(ready)
                    if (ready != me || self.pinned_elsewhere(me))
                        && self.resumes_a_strand(ready) =>
                {
                    if self.take_turn(me, ready, std::mem::take(&mut ended))? {
                        return Ok(Waited::Woken);
                    }
                    continue;
                }
                Some(ready) if ready != me && ready == self.activities.running => {
                    // The activity whose slice ended, with nothing else this
                    // loop can run, runs on. One a callback stopped runs again as
                    // that lend ends, and its frames may lie on another strand:
                    // the arm above has handed it a turn there.
                }
                Some(ready) if ready != me => {
                    // Main's thread stays the host's even after its last
                    // clause, while it waits for outstanding activities.
                    let host = self.main_stays && me == MAIN;
                    if buried || host {
                        local = self.prepare_host_return(ready);
                    }
                    if (buried || host) && local.is_none() {
                        // The strand runs the one picked here first.
                        self.activities.ready.push_front(ready);
                        self.activities.handoff = Some(ready);
                        match self.start_strand(me, ended, host)? {
                            Some(true) => return Ok(Waited::Woken),
                            Some(false) => {
                                ended = false;
                                continue;
                            }
                            None if host => {
                                // Leave the picked activity ready for a retry. A yield
                                // queued main too, which is already running here.
                                self.activities.handoff = None;
                                self.activities.ready.retain(|&id| id != me);
                                // A preceding local return may still own the
                                // running slot. Restore the waiting host first.
                                if self.activities.running != me {
                                    self.switch_to(me, ended);
                                }
                                if self.activities.main_finished {
                                    // No caller can retry the wait. Do not spin in
                                    // run_started_to_end or report a successful exit.
                                    self.activities.ended_stuck = true;
                                    return Err(Loud::no_worker_to_finish_activity().into());
                                }
                                return Err(pool::spawn_failed());
                            }
                            None => {
                                self.activities.ready.pop_front();
                                self.activities.handoff = None;
                            }
                        }
                    }
                    self.switch_to(ready, ended);
                }
                woken => {
                    if self.activities.running != me {
                        self.switch_to(me, ended);
                    }
                    return Ok(match woken {
                        Some(_) => Waited::Woken,
                        None => self.blocked(level),
                    });
                }
            }
            let parked = self.run_until_park(local);
            ended = !matches!(parked, Ok(true));
            if let Err(failure) = parked {
                self.activities.ready.retain(|ready| *ready != me);
                self.switch_to(me, ended);
                return Err(failure);
            }
            if self.root_ended(me) {
                self.switch_to(me, ended);
                return Ok(Waited::Woken);
            }
        }
    }

    /// The loop at `level` has nothing to run: inverted where some activity
    /// is ready whose frames lie below a loop on the stack, which only that
    /// loop can run, or where a recall below this loop interrupted an
    /// activity, which runs on only once that recall's lend returns, and the
    /// running activity does not wait on a message it runs itself.
    ///
    /// Both are a best guess at what the blocked wait is for: neither asks
    /// whether the activity below could end it. Any interrupted owner below
    /// makes the wait inverted, even one nothing could end, as any activity
    /// set aside does; telling the two apart would need to know which
    /// activity each wait's end depends on, which the loop does not track.
    /// The refusal and exit code are the same either way, only the text and
    /// the inverted-wait count differ.
    fn blocked(&self, level: usize) -> Waited {
        Waited::Blocked {
            inverted: self.inverted_at(self.activities.running, level),
        }
    }

    /// Whether the wait of `waiter`, made in the loop at `level` with nothing
    /// left there to run, is inverted, as [`Interp::blocked`] says.
    fn inverted_at(&self, waiter: ActivityId, level: usize) -> bool {
        let table = &self.activities;
        let interrupted = table.strand.owners[..level]
            .iter()
            .any(|&(_, below)| below == Below::Interrupted);
        // An activity set aside or interrupted cannot end a wait on a message
        // the waiting activity runs itself either, so that wait is not
        // inverted.
        (!table.strand.set_aside.is_empty() || interrupted)
            && !self.waits_on_a_message_it_runs(waiter)
    }

    /// Whether the halt request of `waiter` ends its pinned wait, whose loop is
    /// the one at `level` of the strand set aside at `at`, or of the one in
    /// force where `None`: the request has not ended a wait yet, as the wait
    /// is one a halt does not end by itself (a lock's, a result's or a
    /// prologue's end), and with nothing left to run the wait is inverted.
    /// The activity beneath, which would take its own halt and so end what
    /// the wait waits for, runs only once the wait has ended (Deviation 14).
    fn halt_ends_pinned_wait(&self, waiter: ActivityId, at: Option<usize>, level: usize) -> bool {
        let table = &self.activities;
        let strand = at.map_or(&table.strand, |at| &table.parked[at].strand);
        strand.pinned_waits.last() == Some(&level)
            && self.record(waiter).is_some_and(halt_owes_a_wait)
            && self.kept_below(at, level).is_some()
            && !self.waits_on_a_message_it_runs(waiter)
    }

    /// In the loop of `me`, with nothing left to run: where the strand set
    /// aside is whose innermost wait a halt request ends
    /// ([`Interp::halt_ends_pinned_wait`]) and which may go on now.
    fn halted_strand(&self, me: ActivityId) -> Option<usize> {
        (0..self.activities.parked.len()).rev().find(|&at| {
            let parked = &self.activities.parked[at];
            let level = parked.strand.owners.len().checked_sub(1);
            level.is_some_and(|level| self.halt_ends_pinned_wait(parked.resume, Some(at), level))
                && self.parked_for(parked.resume) == Some(at)
                && self.goes_on_elsewhere(me, parked.resume)
        })
    }

    /// In a loop with nothing left to run: the activity of a strand set aside
    /// that waits on a message it runs itself, and which may go on
    /// now. Nothing can end that wait, and its own loop is what refuses it
    /// (Deviation 20).
    fn stuck_strand(&self) -> Option<ActivityId> {
        (self.activities.parked.iter().rev())
            .map(|parked| parked.resume)
            .find(|&waiter| {
                self.waits_on_a_message_it_runs(waiter) && self.resumes_a_strand(waiter)
            })
    }

    /// Whether `activity` is main whose root driver ended in a loop other than
    /// its own.
    fn root_ended(&self, activity: ActivityId) -> bool {
        (self.record(activity)).is_some_and(|record| record.root_end.is_some())
    }

    /// Whether waits are refused where nothing left to run can end them
    /// (Deviation 20): while no external native library has loaded and no
    /// host outside the interpreter runs the program, and never again in the
    /// run once either holds, also after the library is dropped. Libraries
    /// built into the interpreter do not count.
    pub(crate) fn refuses_unending_waits(&self) -> bool {
        !self.external_native_code
    }

    /// Notes that an external native library has loaded, through
    /// `::REQUIRES ... LIBRARY`, an `EXTERNAL` directive, `RxFuncAdd`, a
    /// classic registration or a library a host registers: waits are no
    /// longer refused as unending.
    pub(crate) fn note_external_library(&mut self) {
        self.external_native_code = true;
    }

    /// Notes that a host outside the interpreter runs the program through
    /// the API, `RexxStart` or `RexxCreateInterpreter`: waits are not refused
    /// as unending.
    pub(crate) fn note_outside_host(&mut self) {
        self.external_native_code = true;
    }

    /// An explicit embedding instance is owned by the host's process;
    /// forked children create their own independent instance.
    pub(crate) fn note_embedding_process(&self) {
        self.activities.thread_table.bind_embedding_to_process();
    }

    /// Whether the loop at `level`, with nothing to run and nothing in
    /// flight, waits for a post rather than answering that it is blocked:
    /// where waits are not refused as unending
    /// ([`Interp::refuses_unending_waits`]), an inverted wait above an
    /// activity set aside or interrupted included, except for a wait on the
    /// waiting activity's own message
    /// ([`Interp::waits_on_its_own_message`]), the loop of the program's end
    /// and the simulation mode.
    fn waits_for_attaching_threads(&self, level: usize) -> bool {
        // A thread an external library started may attach later and end the
        // wait (Deviation 20). An inverted wait, one an activity set aside
        // makes or one an activity a recall interrupted below this loop
        // makes, as [`Interp::blocked`] counts them, follows the same switch
        // (Deviation 14): such a thread may end what it waits on too, and
        // the loop below runs once it has. Where it goes on, stderr says so
        // once it has waited a while ([`Interp::report_stall`]). The
        // program's end loop answers that it is blocked, and waits for posts
        // itself only while an activity waits ([`Interp::run_to_end`]). The
        // simulation mode refuses every attach, so nothing can post there. No
        // thread can end an activity's wait on its own message, so the loop
        // refuses it whatever was loaded.
        !self.refuses_unending_waits()
            && self.sim.is_none()
            && !self.waits_on_its_own_message()
            && self.activities.strand.end_level != Some(level)
    }

    /// The next ready activity the loop at `level` can run, or `me`; a buried
    /// activity is set aside. With none ready, this thread idles until the
    /// earliest sleeper is due; the run's deadline passing first fails it, as
    /// does a failure that a strand ended with ([`Activities::strand_failure`]).
    /// The running activity, where it is not `me`, came to rest as it `ended`,
    /// or else as it parked or its slice was over. Answers [`NOBODY`] where a
    /// call's callback is left for another strand to serve
    /// ([`Activities::leaves_callbacks`]).
    fn next_runnable(
        &mut self,
        me: ActivityId,
        level: usize,
        ended: bool,
    ) -> Result<Option<ActivityId>, Failure> {
        if me != NOBODY
            && let Some(failure) = self.activities.strand_failure.take()
        {
            return Err(failure);
        }
        let running = self.activities.running;
        // The frames of `me` lie below this loop where the loop is buried.
        let owners = &self.activities.strand.owners;
        let free = owners.get(level) == Some(&(me, Below::Free));
        self.activities.parked_running =
            ((running != me || free) && !ended && running != NOBODY).then_some(running);
        let picked = self.pick_runnable(me, level);
        self.activities.parked_running = None;
        picked
    }

    /// [`Interp::next_runnable`], once [`Activities::parked_running`] is set
    /// and no strand's failure waits to be answered.
    fn pick_runnable(
        &mut self,
        me: ActivityId,
        level: usize,
    ) -> Result<Option<ActivityId>, Failure> {
        if self.timer.requests().pending(crate::timer::INBOX)
            || (!self.activities.held.is_empty() && !self.holds_callbacks())
        {
            self.drain_completions(DrainAt::Stopped);
        }
        loop {
            if self.holds_a_calls_callback() {
                if self.activities.leaves_callbacks {
                    return Ok(Some(NOBODY));
                }
                // One held back until now.
                self.drain_completions(DrainAt::Stopped);
            }
            // Main may have ended in the loop of a callback served here, which
            // no post follows where an attached thread sent the message.
            if me != NOBODY && self.root_ended(me) {
                return Ok(Some(me));
            }
            if !self.activities.sleepers.is_empty() {
                self.wake_due_sleepers();
            }
            // One set aside for its strand that may go on now is handed a
            // turn first.
            let resumable = (self.activities.strand.set_aside.iter())
                .position(|&(activity, _)| self.goes_on_elsewhere(me, activity));
            if let Some(at) = resumable {
                return Ok(Some(self.activities.strand.set_aside.remove(at).0));
            }
            let handed = self.activities.handoff.take().and_then(|handoff| {
                let at = self
                    .activities
                    .ready
                    .iter()
                    .position(|&ready| ready == handoff)?;
                self.activities.ready.remove(at)
            });
            let next = if handed.is_some() {
                handed
            } else if self.sim.is_some() {
                self.sim_pick()
            } else {
                self.activities.ready.pop_front()
            };
            let Some(ready) = next else {
                // A loop below which no activity's frames lie leaves the
                // waiting to one whose activity waits, which decides how the
                // wait ends where nothing will come. While something is under
                // way it waits itself: handing on and back would cost two
                // switches of threads for each call that runs off the baton.
                if me == NOBODY
                    && self.strand_that_picks().is_some()
                    && (self.halted_strand(me).is_some()
                        || self.counted_stall(level).is_some()
                        || self.activities.sleepers.is_empty()
                            && self.activities.nothing_held_or_in_flight())
                {
                    return Ok(None);
                }
                if self.halt_ends_pinned_wait(me, None, level) {
                    self.activities.strand.halt_ended_wait = true;
                    return Ok(Some(me));
                }
                if let Some(at) = self.halted_strand(me) {
                    let halted = &mut self.activities.parked[at];
                    halted.strand.halt_ended_wait = true;
                    return Ok(Some(halted.resume));
                }
                let sleeper = (self.activities.sleepers.peek())
                    .map(|Reverse((due, _, _))| *due)
                    .into_iter()
                    .chain(self.activities.room_by)
                    .min();
                // No activity is ready. Wait for a host answer or the next
                // Rexx timer, whichever comes first.
                #[cfg(target_family = "wasm")]
                if self.activities.host.pending() {
                    self.poll_host(sleeper.map(|due| due.saturating_duration_since(self.now())));
                    continue;
                }
                // While an attached thread's callback runs, a later callback
                // may end a wait, so a loop with nothing else to run or wait
                // for idles for posts instead of refusing the wait
                // (`r[conc.locks.deviation.14]`).
                // No callback can end this loop's own wait on a message its
                // activity runs, so that wait is refused even inside a
                // callback, a host's call included (Deviation 20). A callback
                // whose send is to be sent again counts as held before its
                // recall arrives, as its place in a guard lock's queue may
                // be the turn the other waits wait for.
                // Nor is a wait refused while an activity waits for a line
                // of a queue in the service, which another process may add,
                // or for standard input, whose chunk a pool thread reads.
                if sleeper.is_none()
                    && self.activities.nothing_held_or_in_flight()
                    && (self.waits_on_a_message_it_runs(me)
                        || (self.activities.callbacks_lent == 0
                            && self.activities.service_waiters.is_empty()
                            && self.activities.input_waiters.is_empty()
                            && !self.waits_for_attaching_threads(level)))
                {
                    return Ok(None);
                }
                // A loop no activity owns has handed on above.
                if me != NOBODY
                    && sleeper.is_none()
                    && self.activities.nothing_held_or_in_flight()
                    && let Some(stuck) = self.stuck_strand()
                {
                    return Ok(Some(stuck));
                }
                // A watched wait is reported only once nothing else could
                // end it, so a sleeper, which may, keeps it unreported. A
                // sleeper a lend stopped may not, so it does not hold the
                // report back to its wake.
                let stall = self.counted_stall(level).map(|(_, stall)| stall.due);
                match (sleeper, stall) {
                    (Some(sleeper), Some(stall)) => self.idle_until(sleeper.min(stall))?,
                    (Some(due), None) | (None, Some(due)) => self.idle_until(due)?,
                    (None, None) => self.idle_for_posts()?,
                }
                self.report_stall(level);
                continue;
            };
            // An activity whose frames lie on a strand set aside runs only
            // on that strand's thread, once it may go on there. One whose
            // frames lie below a loop of any strand, this one's or one set
            // aside, runs only in its own loop.
            let buried = match self.strand_resumed_by(ready) {
                Some(_) => !self.goes_on_elsewhere(me, ready),
                None => (self.activities.strands()).any(|strand| {
                    (strand.owners.iter())
                        .any(|&(owner, below)| owner == ready && below != Below::Free)
                }),
            };
            if !buried || ready == me && !self.pinned_elsewhere(me) {
                return Ok(Some(ready));
            }
            #[cfg(feature = "pinning")]
            if let Some(Some(idle)) = self.activities.idle.get(ready.index()) {
                late_wake!(self, idle.activity);
            }
            self.activities.strand.set_aside.push((ready, level));
        }
    }

    /// The running activity, a started one, run until it parks or ends: its
    /// first step, or the rest of the work its wake left. Its outcome is
    /// recorded on its message; a failure that is not a condition is
    /// answered.
    fn run_started(&mut self, local: Option<HostReturn>) -> Result<Stopped, Failure> {
        if self.activities.running == MAIN {
            self.root_step(None);
            return Ok(Stopped::Parked);
        }
        let sent = match (self.activity.first.take(), local) {
            (Some(First::Send(_)), Some((value, clauses))) => {
                // As for a quiet leaf, account for the activation and its
                // clauses. switch_to already cleared the shared key.
                self.next_activation_id();
                debug_assert!(self.clause_countdown > clauses);
                self.clause_countdown -= clauses;
                Ok(Some(value.finish(self)))
            }
            (Some(First::Send(send)), None) => {
                let frame = self.roots.activity_mut().push_frame();
                let mut roots = Vec::new();
                send.object_roots(&mut roots);
                for object in roots {
                    self.roots.activity_mut().push_temp(object);
                }
                let StartedSend {
                    receiver,
                    name,
                    scope,
                    args,
                    caller,
                } = *send;
                let started = self.begin_send(receiver, &name, scope, &args, caller);
                self.roots.activity_mut().pop_frame(frame);
                match started {
                    Ok(Started::Ran(value)) => Ok(value),
                    Err(failure) => Err(failure),
                    Ok(Started::Entered) => match self.activity.native_park.as_ref() {
                        Some(park) => {
                            let reason = park.reason();
                            self.park(reason);
                            return Ok(Stopped::Parked);
                        }
                        None => match self.prepare_level() {
                            Ok(level) => {
                                let driven = self.drive_from(DriveStart::Level(level), true);
                                match self.started_driven(driven) {
                                    Some(sent) => sent,
                                    None => return Ok(Stopped::Parked),
                                }
                            }
                            Err(failure) => self.finish_send(Err(failure)),
                        },
                    },
                }
            }
            (_, Some(_)) => unreachable!("only a fresh send has a prepared answer"),
            (first, None) => 'resumed: {
                // A resumed activation announces itself again where it had
                // before the `REPLY`.
                if matches!(first, Some(First::Reply)) {
                    if !self.reserve_for_continuation() {
                        self.activity.first = first;
                        return Ok(Stopped::Parked);
                    }
                    let empty = self.activity.replied_level.is_none();
                    self.open_replied_level();
                    self.trace_invocation_entry();
                    if empty {
                        let Some(level) = self.empty_rest_level() else {
                            break 'resumed self.finish_empty_rest();
                        };
                        let driven =
                            level.and_then(|level| self.drive_from(DriveStart::Level(level), true));
                        match self.started_driven(driven) {
                            Some(sent) => break 'resumed sent,
                            None => return Ok(Stopped::Parked),
                        }
                    }
                } else if !self.activity.guard_waits.is_empty() {
                    self.take_granted_guard();
                }
                let driven = match self.activity.sliced.take() {
                    Some((floor, at)) => self.drive_from(DriveStart::Sliced { floor, at }, true),
                    None => {
                        if self.parked_again() {
                            return Ok(Stopped::Parked);
                        }
                        let sent = self.resume_parked(None);
                        if let Some(reason) = self.parked_by_resume(&sent) {
                            self.park(reason);
                            return Ok(Stopped::Parked);
                        }
                        let Some(floor) = self.activity.drive_floor.take() else {
                            break 'resumed sent;
                        };
                        self.drive_from(DriveStart::Woken { floor, sent }, true)
                    }
                };
                match self.started_driven(driven) {
                    Some(sent) => sent,
                    None => return Ok(Stopped::Parked),
                }
            }
        };
        let sent = match sent {
            Err(Failure::Exited(value)) => Ok(value),
            other => other,
        };
        let sent = if self.trace_refusal.is_some() {
            self.ended_with_trace_refusal(sent)
        } else {
            sent
        };
        // A delivery's failure goes back to the activity whose line it
        // delivered, with the levels it unwound, as if it ran there.
        let sent = match sent {
            Err(failure) if self.activity.delivering => match self.delivery_owner() {
                Some(owner) => {
                    let levels = self.take_failure_levels();
                    self.with_idle_activity(owner, |interp| {
                        interp.restore_failure_levels(levels);
                        interp.activity.delivery_failure = Some(failure);
                    });
                    Ok(None)
                }
                None => Err(failure),
            },
            sent => sent,
        };
        let untrapped = match &sent {
            Err(Failure::Raised(raised)) => Some(raised.clone()),
            _ => None,
        };
        let Some(then) = self.activity.root_then.take() else {
            unreachable!("a started activity records its outcome");
        };
        let started = match then {
            Then::Started(message) => Some(message),
            _ => None,
        };
        let recorded = self.apply_then(then, sent);
        let (failed, notified) = match (untrapped, recorded) {
            (Some(raised), _) => (raised, false),
            // A notification of the send's completion failed, which the
            // message is told of as the send's own failure. Its targets
            // have been sent `messageComplete` and are not sent it again
            // (Deviation 116).
            (None, Err(Failure::Raised(raised))) => {
                self.yield_after_notifier_failure()?;
                if let Some(message) = started {
                    self.activity.failed_sends.push(message);
                    self.message_outcomes.insert(message, Some(raised.clone()));
                }
                (raised, true)
            }
            (None, Err(failure)) => return Err(failure),
            (None, Ok(_)) => return Ok(Stopped::Ended),
        };
        self.end_failed_started(started, failed, notified)?;
        Ok(Stopped::Ended)
    }

    /// Reports and then settles `failed`, the failure a started activity ended
    /// with: the message `started` is told of it once the report has been
    /// written, and where a notifier then fails, that failure is reported in
    /// turn and the message keeps its own (`r[class.message.notify]`). A
    /// target is sent `messageComplete` once for the message (Deviation 116):
    /// where `notified` says the failure is that of a notifier, the targets
    /// are not sent it again.
    fn end_failed_started(
        &mut self,
        started: Option<ObjRef>,
        failed: Box<Raised>,
        notified: bool,
    ) -> Result<(), Failure> {
        // The report is written before the message has ended: its
        // `messageComplete` targets are sent it, and a waiter goes on, after
        // the report (`r[class.message.start.report]`).
        self.activity.reporting_for = started;
        self.report_started_failure(&failed);
        self.activity.reporting_for = None;
        self.settle_failed_sends(&failed)?;
        if let Some(message) = started.filter(|_| !notified) {
            let replaced = match self.notify_failed_send(message, false) {
                Ok(()) => None,
                Err(Failure::Raised(replaced)) => Some(replaced),
                Err(failure) => return Err(failure),
            };
            if let Some(replaced) = replaced {
                self.yield_after_notifier_failure()?;
                self.activity.reporting_for = Some(message);
                self.report_started_failure(&replaced);
                self.activity.reporting_for = None;
                self.settle_failed_sends(&replaced)?;
            }
        }
        // What the reports leave of the record, as a report at the end of
        // the program does.
        self.clear_failure_levels();
        Ok(())
    }

    /// What a root driver's run of the running started activity answers:
    /// its send's outcome, or `None` where it parked or its slice ended.
    fn started_driven(
        &mut self,
        driven: Result<Driven, Failure>,
    ) -> Option<Result<Option<ObjRef>, Failure>> {
        match driven {
            Ok(Driven::Parked(floor)) => {
                self.activity.drive_floor = Some(floor);
                None
            }
            Ok(Driven::Sliced { floor, at }) => {
                self.activity.sliced = Some((floor, at));
                if !self.parked_for_guard() {
                    self.yield_at_slice();
                }
                None
            }
            Ok(Driven::Ended(ended)) => Some(self.finish_send(Ok(ended))),
            Ok(Driven::Text(_)) => Some(Err(Loud::text_off_its_clause().into())),
            Err(failure) => Some(self.finish_send(Err(failure))),
        }
    }

    /// The refusal of a park that reached a caller other than its activity's
    /// root driver with no pinned frame counted, with the park dropped.
    #[cold]
    pub(crate) fn refuse_unrooted_park(&mut self) -> Failure {
        self.activity.native_park = None;
        Loud::scheduler_inconsistency("a wait outside every root driver and pinned frame").into()
    }

    /// The re-test a woken wait makes before it resumes: `Some` reason to
    /// park again for.
    pub(crate) fn retest_wait(&mut self, reason: ParkReason) -> Option<ParkReason> {
        match reason {
            ParkReason::Semaphore(wait) => self.retest_semaphore(wait).map(ParkReason::Semaphore),
            ParkReason::Sleep { .. } | ParkReason::QueueLine { .. }
                if !self.activity.woken_by_halt
                    && self.queue_wait_pending()
                    && !self.queue_wait_is_unending() =>
            {
                Some(self.queue_wait_reason())
            }
            #[cfg(windows)]
            ParkReason::Sleep { .. }
                if !self.activity.woken_by_halt
                    && crate::builtin::rexxutil::windows_interaction::waiting(self) =>
            {
                Some(crate::builtin::rexxutil::windows_interaction::next_poll(
                    self,
                ))
            }
            #[cfg(any(unix, windows))]
            ParkReason::Sleep { .. } if !self.activity.woken_by_halt => {
                crate::builtin::rxsock::wait_again(self)
                    .map(|deadline| ParkReason::Sleep { deadline })
            }
            #[cfg(any(unix, windows))]
            ParkReason::Socket if !self.activity.woken_by_halt => {
                crate::builtin::rxsock::block_again(self)
            }
            _ => None,
        }
    }

    /// Parks the running activity, woken from a park its root driver
    /// recorded, again where its re-test says so, answering whether it did.
    fn parked_again(&mut self) -> bool {
        let Some(reason) = self.activity.native_park.as_ref().map(|park| park.reason()) else {
            return false;
        };
        let Some(again) = self.retest_wait(reason) else {
            return false;
        };
        if let Some(park) = self.activity.native_park.as_mut() {
            park.set_reason(again);
        }
        self.park(again);
        true
    }

    /// The reason of the park the running activity's continuation recorded
    /// while it resumed, where it parked again rather than answering `sent`.
    fn parked_by_resume(&self, sent: &Result<Option<ObjRef>, Failure>) -> Option<ParkReason> {
        if sent.is_err() {
            return None;
        }
        self.activity.native_park.as_ref().map(|park| park.reason())
    }

    /// The running activity's park, resumed now that it has woken.
    fn resume_parked(&mut self, failure: Option<Failure>) -> Result<Option<ObjRef>, Failure> {
        let failure = failure.or_else(|| {
            self.activity
                .native_call
                .as_mut()
                .and_then(|call| call.take_spawn_failure())
        });
        let park = self.activity.native_park.take().or_else(|| {
            self.activity
                .native_call
                .as_mut()
                .and_then(|call| call.take_park())
        });
        match park {
            Some(park) => self.resume_native_park(*park, failure),
            None => {
                Err(Loud::scheduler_inconsistency("a woken activity with no wait recorded").into())
            }
        }
    }

    /// The traceback an untrapped condition writes on the started activity it
    /// ended, at once.
    fn report_started_failure(&mut self, raised: &crate::Raised) {
        let mut sites = self.activity.failure_sites.clone();
        sites.extend(self.activity.failure_site.clone());
        self.show_kept_traceback(&mut sites, raised);
        self.activity.traceback_object = None;
        let sites: Vec<_> = sites.into_iter().collect();
        let raised = &*raised.uncaught();
        let path = self.program_path.clone();
        let site = crate::ClauseSite {
            path: &path,
            sites: &sites,
        };
        // With no level that has a line, the report names no program or line
        // (as a condition with no `POSITION` is displayed), which
        // `report_lines` decides for every report.
        let report = raised.report_lines(&site);
        self.with_unwinding_aside(|interp| interp.write_trace_report_lines(&report, raised));
    }

    /// The running activity's main-program root, a park or slice in which
    /// runs the other activities until it is ready again. Its continuation
    /// is kept in its record, so a nested loop may run it too, and its end
    /// there is recorded for this loop to answer.
    pub(crate) fn run_activity_root(&mut self) -> Result<Ended, Failure> {
        let level = self.prepare_level()?;
        let driven = self.drive_from(DriveStart::Level(level), true);
        self.root_driven(driven);
        self.exit_if_awaited();
        self.await_root_end()
    }

    /// Runs main and the other activities until main's root driver has ended.
    pub(crate) fn await_root_end(&mut self) -> Result<Ended, Failure> {
        loop {
            if let Some(end) = self.activity.root_end.take() {
                return end;
            }
            let failure = self.wait_until_woken();
            match failure {
                // Main ended in a nested round, and this failure came after:
                // the program's end reports it, as it does once main has
                // ended here.
                Some(failure) if self.activity.root_end.is_some() => {
                    self.keep_late_failure(failure);
                }
                failure if self.activity.root_end.is_none() => {
                    self.root_step(failure);
                    self.exit_if_awaited();
                }
                _ => {}
            }
        }
    }

    /// Main's root driver run from its recorded continuation, with `failure`
    /// as the answer of the wait it ends.
    fn root_step(&mut self, failure: Option<Failure>) {
        let driven = match (self.activity.sliced.take(), failure) {
            (Some(_), Some(failure)) => Err(failure),
            (Some((floor, at)), None) => {
                if !self.activity.guard_waits.is_empty() {
                    self.take_granted_guard();
                }
                self.drive_from(DriveStart::Sliced { floor, at }, true)
            }
            (None, None) if self.parked_again() => return,
            (None, failure) => match self.activity.drive_floor.take() {
                Some(floor) => {
                    let sent = self.resume_parked(failure);
                    if let Some(reason) = self.parked_by_resume(&sent) {
                        self.activity.drive_floor = Some(floor);
                        self.park(reason);
                        return;
                    }
                    self.drive_from(DriveStart::Woken { floor, sent }, true)
                }
                None => Err(Loud::scheduler_inconsistency("a main with no continuation").into()),
            },
        };
        self.root_driven(driven);
    }

    /// Records where main's root driver stopped: its park, its slice, which
    /// puts it at the back of the ready queue, or its end.
    fn root_driven(&mut self, driven: Result<Driven, Failure>) {
        match driven {
            Ok(Driven::Parked(floor)) => self.activity.drive_floor = Some(floor),
            Ok(Driven::Sliced { floor, at }) => {
                self.activity.sliced = Some((floor, at));
                if !self.parked_for_guard() {
                    self.yield_at_slice();
                }
            }
            Ok(Driven::Ended(ended)) => self.activity.root_end = Some(Ok(ended)),
            Ok(Driven::Text(_)) => {
                self.activity.root_end = Some(Err(Loud::text_off_its_clause().into()));
            }
            Err(failure) => self.activity.root_end = Some(Err(failure)),
        }
    }

    /// The clause boundaries the switch mode has counted.
    pub(crate) fn switch_clauses(&self) -> u64 {
        self.switch.as_ref().map_or(0, |switch| switch.clauses)
    }

    /// Whether the running activation has replied and its split has yet to
    /// run.
    pub(crate) fn split_owed(&self) -> bool {
        self.running_activation()
            .and_then(|activation| activation.replied.as_ref())
            .is_some_and(|replied| replied.continuation.is_none())
    }

    /// Whether the split [`Interp::split_owed`] answers for is to run at
    /// this clause: not in a FINALLY clause the method runs on its way out
    /// before the split ([`Interp::ending_before_split`]).
    pub(crate) fn split_due(&self) -> bool {
        self.split_owed() && !self.ending_before_split()
    }

    /// Switches activities as `mode` says, and never on the timer's word.
    pub(crate) fn set_switch_mode(&mut self, mode: SwitchMode) {
        if let SwitchMode::Sim(config) = &mode {
            self.start_sim(config.clone());
        }
        self.switch = Some(Switch { mode, clauses: 0 });
        self.timer.disarm();
        self.clause_countdown = 1;
    }

    /// The requests a visit of the clause countdown serves, before the clause
    /// begins: the sleepers now due, the switch mode's count, the timer's
    /// arming, and `SLICE`. A slice ends where the clause `yields` and
    /// nothing pins the activity; anywhere else it is deferred to the next
    /// clause that does, and a second slice that finds
    /// the activity still pinned takes a pinned yield. A call's callback that
    /// is held ends the slice too.
    pub(crate) fn serve_requests(&mut self, yields: bool) -> Result<(), Failure> {
        // A continuously runnable activity must still let the event loop
        // settle promises on the Wasm thread.
        #[cfg(target_family = "wasm")]
        if self.host_turn_due() {
            self.poll_host(Some(std::time::Duration::ZERO));
            self.timer.requests().set(SLICE);
        }
        if !self.activity.guard_waits.is_empty() {
            self.serve_guard_wait(yields)?;
        }
        if self.activity.splits_owed > 0 {
            if yields && self.split_due() {
                return Err(Failure::Slice);
            }
            // A boundary closing a construct's branch, or a clause of a trap
            // handler the `REPLY` clause's end ran: the split waits for the
            // replier's next clause.
            self.clause_countdown = 1;
        }
        if self.stress_collect {
            self.collect_now();
        }
        // A call's callback left held ([`Interp::file_completions`]) ends the
        // slice at the first clause that may, or is served here where a trace
        // delivery has begun meanwhile.
        let mut due = self.holds_a_calls_callback();
        if self.timer.requests().pending(crate::timer::INBOX) || due && !self.yields_to_callbacks()
        {
            self.drain_completions(DrainAt::MidRun);
            due = self.holds_a_calls_callback();
        }
        let holds = self.running_callback_holds_another();
        if !self.activities.sleepers.is_empty() {
            self.wake_due_sleepers();
        }
        if let Some(switch) = &mut self.switch {
            self.clause_countdown = 1;
            switch.clauses += 1;
            let due = match &switch.mode {
                SwitchMode::EveryOpportunity => true,
                SwitchMode::AtClause(clause) => switch.clauses == *clause,
                SwitchMode::Sim(_) => {
                    let clauses = switch.clauses;
                    self.sim_clause(clauses)?
                }
            };
            if due {
                self.timer.requests().set(SLICE);
            }
        } else if self.activities.ready.is_empty() && self.activities.in_flight == 0 && !holds {
            self.timer.disarm();
        } else {
            self.timer.arm();
        }
        let fresh = self.timer.requests().pending(SLICE) || due;
        if !fresh && !self.slice_deferred {
            return Ok(());
        }
        if fresh {
            self.timer.requests().clear(SLICE);
        }
        if self.activities.ready.is_empty() && !due && !holds {
            self.slice_deferred = false;
            return Ok(());
        }
        // A delivering activity keeps the kernel for the clauses a short
        // destination runs, so no other activity's lines come between. Pinned
        // while it holds a guard, it does not yield either: an activity run on
        // top of it whose own delivery waits for that guard would wait on an
        // activity buried below it. Such a delivery that waits for another
        // activity spins, and after a bound of slices is refused as the
        // inverted wait it is (Deviation 14).
        if self.activity.delivering {
            self.activity.delivery_clauses = self.activity.delivery_clauses.saturating_add(1);
            let short = self.activity.delivery_clauses <= DELIVERY_YIELD_CLAUSES;
            let held = self.activity.pin_depth > 0 && self.delivering_holds_a_guard();
            if held && fresh {
                self.activity.guarded_slices = self.activity.guarded_slices.saturating_add(1);
                let refuses = self.refuses_unending_waits();
                if self.activity.guarded_slices > GUARDED_DELIVERY_SLICES && refuses {
                    self.slice_deferred = false;
                    inverted_wait!(self, ParkReason::GuardWhen);
                    return Err(Loud::inverted_wait("a guard").into());
                }
                if self.activity.guarded_slices == GUARDED_DELIVERY_SLICES + 1 {
                    self.write_err_line(
                        b"correxxt: a trace line's delivery holds a guard and has kept the \
                          activities ready to run from running for several seconds",
                    );
                }
            }
            if short || held {
                self.slice_deferred = true;
                self.clause_countdown = 1;
                return Ok(());
            }
        }
        if yields && self.activity.pin_depth == 0 {
            self.slice_deferred = false;
            self.activity.delivery_clauses = 0;
            return Err(Failure::Slice);
        }
        if self.slice_deferred && self.activity.routing_trace {
            self.count_delivery_clause();
        }
        // Inside a delivery the slice is taken at the first clause that may
        // yield, as the count is checked at each instruction.
        if (fresh || self.activity.routing_trace)
            && self.slice_deferred
            && self.activity.pin_depth > 0
            && self.delivery_may_yield()
        {
            self.slice_deferred = false;
            return self.pinned_yield();
        }
        // `conc.locks.deviation.14`
        let refuses = self.refuses_unending_waits();
        if fresh
            && self.slice_deferred
            && self.activity.routing_trace
            && self.activity.pin_depth > 0
            && self.delivery_holds_a_guard()
            && let Some(delivery) = self.activity.delivery.as_deref_mut()
        {
            delivery.guarded_slices = delivery.guarded_slices.saturating_add(1);
            if delivery.guarded_slices > GUARDED_DELIVERY_SLICES && refuses {
                self.slice_deferred = false;
                inverted_wait!(self, ParkReason::GuardWhen);
                return Err(Loud::inverted_wait("a guard").into());
            }
            if delivery.guarded_slices == GUARDED_DELIVERY_SLICES + 1 {
                self.write_err_line(
                    b"correxxt: a trace line's delivery holds a guard and has kept the \
                      activities ready to run from running for several seconds",
                );
            }
        }
        if fresh && !self.slice_deferred {
            if self.activity.routing_trace
                && let Some(delivery) = self.activity.delivery.as_deref_mut()
            {
                delivery.counts.clear();
            }
            self.slice_deferred = true;
            deferred_slice!(self);
        }
        self.clause_countdown = 1;
        Ok(())
    }

    /// The body of a REPLY rest with no clause, at its end, where the
    /// activation's stream table has a manager's replacement to close: the
    /// close runs there as a run-off end does, so a failure is reported at
    /// the `REPLY` and a trap the body set takes it
    /// (`r[env.security.stream.close.reply]`). `None` where there is none,
    /// and the rest ends where it starts.
    #[cold]
    #[inline(never)]
    fn empty_rest_level(&mut self) -> Option<Result<crate::ir::Level, Failure>> {
        let activation = self.activation();
        let table = activation.streams.as_deref()?;
        if !table.has_replacements() {
            return None;
        }
        let len = crate::activation::body_of(&activation.program, activation.body)?
            .instructions
            .len();
        self.activation_mut().pc = len;
        Some(self.running_level())
    }

    /// A REPLY rest with no clause, which ends where it starts.
    #[cold]
    #[inline(never)]
    fn finish_empty_rest(&mut self) -> Result<Option<ObjRef>, Failure> {
        self.finish_send(Ok(crate::run::Ended::Exited(None)))
    }

    /// The outcome of an activity that ends with
    /// [`Interp::trace_refusal`]: the refusal, which replaces `sent`.
    #[cold]
    #[inline(never)]
    fn ended_with_trace_refusal(
        &mut self,
        sent: Result<Option<ObjRef>, Failure>,
    ) -> Result<Option<ObjRef>, Failure> {
        drop(sent);
        Err(self
            .trace_refusal
            .take()
            .expect("the caller saw the refusal"))
    }

    /// Whether a pinned yield may be taken here, which outside a trace line's
    /// delivery it always may. Inside one it may not while the line's
    /// `TraceObject` is made, nor while an activation the destination runs
    /// holds its receiver's guard: another activity's delivery would wait for
    /// that guard under a pin of its own. Otherwise it may once the running
    /// activation has run more than [`DELIVERY_YIELD_CLAUSES`] clauses of its
    /// own since the slice fell due, its callees' not counted and not
    /// restarting its count. A yield happens only in an activation past its
    /// yield-instruction count, which each activation keeps, or at a native
    /// call, so a short destination's clauses never let another activity's
    /// lines in between.
    fn delivery_may_yield(&self) -> bool {
        let activity = &self.activity;
        if !activity.routing_trace {
            return true;
        }
        let Some(delivery) = self.activity.delivery.as_deref() else {
            return false;
        };
        if delivery.floor.is_none() {
            return false;
        }
        let holds_a_guard = self.delivery_holds_a_guard();
        let running = activity.running.as_deref().map(|activation| activation.id);
        !holds_a_guard
            && delivery.counts.last().is_some_and(|&(id, clauses)| {
                Some(id) == running && clauses > DELIVERY_YIELD_CLAUSES
            })
    }

    /// Whether an activation of the running activity holds a guard.
    fn delivering_holds_a_guard(&self) -> bool {
        let activity = &self.activity;
        activity
            .suspended
            .iter()
            .map(Box::as_ref)
            .chain(activity.running.as_deref())
            .any(|activation| activation.flags.reserved())
    }

    /// Whether an activation of the running delivery's destination holds a
    /// guard.
    fn delivery_holds_a_guard(&self) -> bool {
        let activity = &self.activity;
        let Some(floor) = self
            .activity
            .delivery
            .as_deref()
            .and_then(|delivery| delivery.floor)
        else {
            return false;
        };
        activity
            .suspended
            .iter()
            .map(Box::as_ref)
            .chain(activity.running.as_deref())
            .skip(floor)
            .any(|activation| activation.flags.reserved())
    }

    /// Counts a clause of the running activation toward
    /// [`Delivery::counts`](crate::activity::Delivery::counts). The counts above its own belong to
    /// callees that have returned, and are dropped.
    fn count_delivery_clause(&mut self) {
        let Some(running) = self.running_activation().map(|activation| activation.id) else {
            return;
        };
        let Some(delivery) = self.activity.delivery.as_deref_mut() else {
            return;
        };
        let counts = &mut delivery.counts;
        match counts.iter().rposition(|&(id, _)| id == running) {
            Some(at) => {
                counts.truncate(at + 1);
                counts[at].1 += 1;
            }
            None => counts.push((running, 1)),
        }
    }

    /// One round of the other ready activities, where a started activity ending
    /// holds no frame of its driver's: the activity a notifier failed in gives
    /// up the kernel lock while the failure unwinds, and an activity the
    /// completion woke runs then. Its end runs on below the round, so a loop
    /// above sets it aside. Each such yield nests, so one made with less than
    /// half the stack's room left is not made, keeping room for the code of the
    /// activities ending below it.
    fn yield_after_notifier_failure(&mut self) -> Result<(), Failure> {
        let probe = 0u8;
        if !self.any_ready()
            || self.stack.base.abs_diff((&raw const probe).addr()) > self.stack.room / 2
        {
            return Ok(());
        }
        self.yield_at_slice();
        self.run_round(true).map(|_| ())
    }

    /// A pinned activity's yield: one round of the other ready activities on
    /// its own stack, as a pinned wait runs them, each until it parks, ends or
    /// its own slice ends; those whose frames lie below are set aside, and a
    /// round that set one aside is counted as an inverted yield. A pinned
    /// busy-wait on a buried activity therefore spins where a completed one
    /// would not, a recorded divergence.
    fn pinned_yield(&mut self) -> Result<(), Failure> {
        pinned_yield!(self);
        self.activity.delivery_clauses = 0;
        self.yield_at_slice();
        let progress = self.set_callback_progress(Progress::Yields);
        let round = self.run_round(true);
        if let Some(progress) = progress {
            self.set_callback_progress(progress);
        }
        let (_, set_aside) = round?;
        if set_aside {
            inverted_yield!(self);
        }
        Ok(())
    }

    /// The halt a clause boundary delivers, at the end of the clause the
    /// request found running, in that clause's activation: a `CALL ON` trap
    /// queues it, a delayed one included, a `SIGNAL ON` trap takes it, and
    /// untrapped it is 4.1, and an active CATCH clause that names it
    /// catches it.
    pub(crate) fn raise_requested_halt(&mut self, request: PendingTrap) -> Result<(), Failure> {
        self.raise_halt(request, false)
    }

    /// [`Interp::raise_requested_halt`] at a clause boundary, or, where `in_clause`, inside the
    /// clause that is still running, whose own end then runs a `CALL ON HALT` handler.
    fn raise_halt(&mut self, request: PendingTrap, in_clause: bool) -> Result<(), Failure> {
        for arrived in &request.signals {
            arrived.taken();
        }
        self.activity.halted_by_signal = !request.signals.is_empty();
        let description = request.description;
        let description_is_nil = request.object == Some(ObjRef::NIL);
        let raised = Raised {
            description: description.clone(),
            ..Raised::condition(std::borrow::Cow::Borrowed("HALT"))
        };
        // A CATCH clause naming HALT or ANY takes it before a trap
        // (`r[instr.catch.precedence]`), as the guard it reaches decides.
        let target = self.trap_or_catch_for(b"HALT", crate::ir::drive::RaisedCode::None);
        // A trap or a CATCH clause taking the halt calls the halt exit's
        // clear; an untrapped halt does not.
        if self.exits.is_some() && target.is_some() {
            self.halt_clear_exit()?;
        }
        let description_object = description_is_nil.then_some(ObjRef::NIL);
        match target {
            Some(trap) if trap.call => {
                self.activity.pending_description = description_object;
                let object = self.build_condition_object(&raised, Some(true))?;
                // In a forwarding activation, such as the `.INPUT` monitor's
                // `UNKNOWN` a halted read ran in, the trap is the caller's,
                // whose clause is still running and takes it at its end:
                // measured, `parse pull` halted runs the handler before the
                // next clause.
                let running = self.activation().id;
                let owner = self.trap_frame().map_or(running, |frame| frame.id);
                self.activity.pending_traps.push_back(PendingTrap {
                    condition: b"HALT".as_slice().into(),
                    rc: None,
                    description,
                    object: Some(object),
                    activation: owner,
                    boundary: if owner == running && !in_clause {
                        crate::TrapBoundary::Later
                    } else {
                        crate::TrapBoundary::Current
                    },
                    request: false,
                    polled: false,
                    wakes: false,
                    signals: Vec::new(),
                    fragment_depth: self.activity.fragment_depth,
                    trace_failure: None,
                });
                Ok(())
            }
            Some(_) => {
                self.activity.pending_description = description_object;
                Err(raised.into())
            }
            None => Err(Raised::halt().into()),
        }
    }

    /// `Message~halt`: false for a message never started or sent, for one
    /// whose start was refused (`r[class.message.halt]`) and for an activity
    /// already asked; true where the request is queued for the running
    /// activation of the activity that started or sent it, where that activity
    /// has no Rexx frame to make it to, which drops it, and for a started
    /// message that has ended. An
    /// activity whose trace line is being delivered is halted in the delivery,
    /// which runs as part of it, as a signal's halt reaches it
    /// (`r[instr.trace.delivery.owner]`).
    pub(crate) fn halt_message(&mut self, message: ObjRef, description: Option<Vec<u8>>) -> bool {
        let runs = |activity: &Activity| {
            matches!(
                activity.root_then,
                Some(Then::Started(started)) if started == message
            ) || activity.reporting_for == Some(message)
        };
        let target = if !self.started_messages.contains(&message) {
            let Some(&sender) = self.activities.senders.get(&message) else {
                return false;
            };
            Some(sender)
        } else if runs(&self.activity) {
            Some(self.activities.running)
        } else {
            self.activities
                .idle
                .iter()
                .position(|idle| idle.as_ref().is_some_and(|idle| runs(&idle.activity)))
                .map(|index| ActivityId(u32::try_from(index).expect("handles fit u32")))
        };
        let Some(target) = target else {
            // No activity runs the message: it has ended, with an outcome or a
            // failure being settled, or its start was refused.
            return self.message_outcomes.contains_key(&message)
                || self.unsettled_sends.contains_key(&message);
        };
        let target = self.delivery_of(target);
        let record = if target == self.activities.running {
            Some(&mut self.activity)
        } else {
            match self.activities.idle.get_mut(target.index()) {
                Some(Some(idle)) => Some(&mut idle.activity),
                _ => None,
            }
        };
        let Some(record) = record else {
            return true;
        };
        let queued = request_halt(record, description, false, false);
        // It ends the waits a signal's halt ends, and the first one the
        // activity begins before it takes the HALT (`r[conc.halt.deviation.10]`,
        // `r[rxsock.sockets.deviation.293]`, `r[oosockets.index.timeouts.halt]`).
        if queued == Some(true) {
            self.halt_wait(target);
        }
        queued != Some(false)
    }

    /// The activity that delivers a trace line of `target`'s, which runs as part of it
    /// (`r[instr.trace.delivery.owner]`), or `target` where none does.
    fn delivery_of(&self, target: ActivityId) -> ActivityId {
        self.activities
            .delivery_owners
            .iter()
            .find(|(_, owner)| **owner == target)
            .map_or(target, |(delivery, _)| *delivery)
    }

    /// Records the running activity as `message`'s sender, which
    /// [`Interp::halt_message`] asks.
    pub(crate) fn record_message_sender(&mut self, message: ObjRef) {
        self.activities
            .senders
            .insert(message, self.activities.running);
    }

    /// A signal's halt: every activity with a Rexx frame is asked to raise
    /// `HALT` with no description, and one parked in `SysSleep`, a `GUARD
    /// WHEN`, a semaphore wait or a command's wait is woken to take it, in
    /// handle order.
    pub(crate) fn halt_all(&mut self) {
        self.halt_all_for(None);
    }

    /// [`Interp::halt_all`], with the signals `arrived` that it is for, which
    /// each request holds until its HALT is raised. While no program runs, as
    /// in an instance between a host's calls or before a program's first
    /// clause, the requests don't hold them.
    pub(crate) fn halt_all_for(
        &mut self,
        arrived: Option<crate::sync::Arc<crate::signal::Arrived>>,
    ) {
        let mark = self.activities.ready.len();
        #[cfg(unix)]
        if let Some(arrived) = &arrived {
            self.halts_given = arrived.count();
        }
        let arrived = arrived.filter(|_| self.runs_a_program());
        self.halt_each(arrived.as_ref());
        if self.sim.is_some() {
            self.sim_order_event(mark);
        }
    }

    /// A halt for the activities `named` stands for (`r[native.threads.named]`), each asked and
    /// woken as [`Interp::halt_all`] asks it. Answers whether the running one is among them.
    pub(crate) fn halt_named(&mut self, named: Named) -> bool {
        let mut reached = false;
        for activity in self.named_activities(named) {
            let activity = self.delivery_of(activity);
            reached |= activity == self.activities.running;
            if self
                .record_of(activity)
                .and_then(|record| request_halt(record, None, false, false))
                == Some(true)
            {
                self.halt_wait(activity);
            }
        }
        reached
    }

    /// The live activities `named` stands for, in handle order. An activity that ran on the
    /// thread as it was named and has ended since is not taken for one that got its handle.
    fn named_activities(&mut self, named: Named) -> Vec<ActivityId> {
        match named {
            Named::Main => vec![MAIN],
            Named::Running { activity, thread } => self
                .record_of(activity)
                .is_some_and(|record| record.native_threads.contains(&thread))
                .then_some(activity)
                .into_iter()
                .collect(),
            Named::Ran { thread } => (0..self.activities.idle.len())
                .map(|index| ActivityId(u32::try_from(index).expect("handles fit u32")))
                .filter(|activity| {
                    self.record_of(*activity)
                        .is_some_and(|record| record.native_threads.contains(&thread))
                })
                .collect(),
        }
    }

    /// Notes that native code of the running activity runs on the calling thread from here on, until
    /// the answer is dropped: what `RexxSetHalt` naming the thread finds
    /// ([`crate::embedding::OtherRun`]).
    pub(crate) fn enter_native(&mut self) -> crate::embedding::OtherRun {
        self.enter_native_of(self.activities.running)
    }

    /// [`Interp::enter_native`] for `activity`.
    pub(crate) fn enter_native_of(&mut self, activity: ActivityId) -> crate::embedding::OtherRun {
        let thread = crate::signal::current_thread();
        if let Some(record) = self.record_of(activity)
            && !record.native_threads.contains(&thread)
        {
            record.native_threads.push(thread);
        }
        crate::embedding::OtherRun::enter(self.timer.inbox_ref(), activity)
    }

    /// Whether an activity runs Rexx code other than the interpreter's own library.
    fn runs_a_program(&self) -> bool {
        self.activities
            .idle
            .iter()
            .flatten()
            .map(|idle| &idle.activity)
            .chain(std::iter::once(&self.activity))
            .flat_map(|activity| activity.running.iter().chain(&activity.suspended))
            .any(|frame| !self.library_programs.contains(&frame.program_id))
    }

    /// A halt for the running activity (`HaltThread`): its running Rexx frame
    /// is asked to halt.
    pub(crate) fn halt_running(&mut self) {
        self.request_running_activity_halt(false);
    }

    /// The halt the halt exit's test asks for at a clause boundary
    /// ([`PendingTrap::polled`]).
    pub(crate) fn halt_polled(&mut self) {
        self.request_running_activity_halt(true);
    }

    fn request_running_activity_halt(&mut self, polled: bool) {
        let running = self.activities.running;
        if request_halt(&mut self.activity, None, false, polled) == Some(true) {
            self.halt_wait(running);
        }
    }

    /// A halt with a description for the running activation, as a handler
    /// written in Rexx asks it with `caller~raise("HALT", rc)`: seen at the
    /// end of the clause, as a Ctrl-C is.
    pub(crate) fn request_running_halt(&mut self, description: Vec<u8>, description_is_nil: bool) {
        request_halt(
            &mut self.activity,
            Some(description),
            description_is_nil,
            false,
        );
    }

    /// [`Interp::halt_all`] before the order of the activities it readies is
    /// settled.
    fn halt_each(&mut self, arrived: Option<&crate::sync::Arc<crate::signal::Arrived>>) {
        let running = self.activities.running;
        // An activity whose trace line is being delivered is halted once, in
        // the delivery, which runs as part of it
        // (`r[instr.trace.delivery.owner]`).
        let delivering: Vec<ActivityId> =
            self.activities.delivery_owners.values().copied().collect();
        for index in 0..self.activities.idle.len() {
            let activity = ActivityId(u32::try_from(index).expect("handles fit u32"));
            if delivering.contains(&activity) {
                continue;
            }
            let record = if activity == running {
                &mut self.activity
            } else {
                match self.activities.idle.get_mut(index) {
                    Some(Some(idle)) => &mut idle.activity,
                    _ => continue,
                }
            };
            // A request already queued, as `Message~halt` queues one, is ended
            // a wait by the signal's all the same.
            if request_halt(record, None, false, false).is_some() {
                if let Some(arrived) = arrived
                    && let Some(pending) = record
                        .pending_traps
                        .iter_mut()
                        .find(|pending| pending.request)
                {
                    pending.signals.push(crate::sync::Arc::clone(arrived));
                }
                self.halt_wait(activity);
            }
        }
    }

    /// [`Interp::set_external_trace`] for every activity of the interpreter, as a halt
    /// reaches them (`r[native.threads.trace]`): the running one and each idle one, whose
    /// frames are reached by putting it in the running one's place, as a read of it is.
    /// From the first such request on, every body compiles without settling a clause's
    /// trace setting ([`Interp::make_trace_switchable`]).
    pub(crate) fn set_external_trace_all(&mut self, on: bool) {
        self.make_trace_switchable();
        self.set_instance_activity_trace(on);
        for index in 0..self.activities.idle.len() {
            if self.activities.idle[index].is_some() {
                let activity = ActivityId(u32::try_from(index).expect("handles fit u32"));
                self.with_idle_activity(activity, |interp| interp.set_instance_activity_trace(on));
            }
        }
    }

    /// [`Interp::set_external_trace_all`] for the activities `named` stands for
    /// (`r[native.threads.named]`).
    fn set_external_trace_named(&mut self, named: Named, on: bool) {
        self.make_trace_switchable();
        for activity in self.named_activities(named) {
            if activity == self.activities.running {
                self.set_instance_activity_trace(on);
            } else if self.activities.idle[activity.index()].is_some() {
                self.with_idle_activity(activity, |interp| interp.set_instance_activity_trace(on));
            }
        }
    }

    /// Ends the wait `activity` is in for the halt request just queued for
    /// it, if a halt ends that wait, and otherwise has the request end the
    /// first such wait the activity begins before it takes the HALT
    /// ([`Interp::wake_for_pending_halt`]).
    fn halt_wait(&mut self, activity: ActivityId) {
        if !self.wake_for_halt(activity)
            && let Some(record) = self.record_of(activity)
            && let Some(pending) = record
                .pending_traps
                .iter_mut()
                .find(|pending| pending.request)
        {
            pending.wakes = true;
        }
    }

    /// A park just made by the running activity, ended at once where a halt
    /// request queued for the running call before the park began has yet to
    /// end a wait and a halt ends this one: the request ends one wait,
    /// whether the activity was in it when the halt was asked for or begins
    /// it before taking the HALT (`r[native.threads.halt.deviation.10]`,
    /// `r[conc.halt.deviation.10]`). A request for a call that has since
    /// called another is taken in that call (`r[conc.halt.signal]`), and ends
    /// no wait of the one it called.
    fn wake_for_pending_halt(&mut self) {
        if !self.halt_owes_a_wait() {
            return;
        }
        let running = self.activities.running;
        if self.wake_for_halt(running) {
            self.halt_ended_a_wait();
        }
    }

    /// Whether a halt request queued for the running call has yet to end a
    /// wait, which the next wait a halt ends that the call begins does
    /// ([`Interp::wake_for_pending_halt`]).
    pub(crate) fn halt_owes_a_wait(&self) -> bool {
        halt_owes_a_wait(&self.activity)
    }

    /// Has a halt request queued for the running call end the next wait the
    /// call begins, whoever asked for it and whether or not it has ended one:
    /// for the waits any halt ends (`r[oosockets.index.timeouts.halt]`).
    pub(crate) fn halt_ends_next_wait(&mut self) {
        let here = self.activity.running.as_ref().map(|running| running.id);
        for pending in self.activity.pending_traps.iter_mut() {
            if pending.request && Some(pending.activation) == here {
                pending.wakes = true;
            }
        }
    }

    /// Records that the running activity's halt requests have ended their
    /// one wait.
    pub(crate) fn halt_ended_a_wait(&mut self) {
        for pending in self.activity.pending_traps.iter_mut() {
            pending.wakes = false;
        }
    }

    /// Ends `activity`'s park, if it is in one a halt ends: `true` where it
    /// did.
    fn wake_for_halt(&mut self, activity: ActivityId) -> bool {
        let table = &mut self.activities;
        let record = if activity == table.running {
            &mut self.activity
        } else {
            match table.idle.get_mut(activity.index()) {
                Some(Some(idle)) => &mut idle.activity,
                _ => return false,
            }
        };
        let queued =
            table.queue_waiters.len() + table.service_waiters.len() + table.input_waiters.len();
        table.queue_waiters.retain(|waiter| *waiter != activity);
        (table.service_waiters).retain(|&(waiter, _)| waiter != activity);
        // A wait for standard input ends on a halt that reaches it here, and the chunk in
        // flight is filed when it comes, for the next read (`r[bif.linein.stdin.halt]`).
        table.input_waiters.retain(|waiter| *waiter != activity);
        if table.queue_waiters.len() + table.service_waiters.len() + table.input_waiters.len()
            < queued
        {
            record.woken_by_halt = true;
            self.unpark(activity);
            return true;
        }
        if let Some(order) = record.asleep.take() {
            let before = table.sleepers.len();
            table
                .sleepers
                .retain(|Reverse((_, sleeper, _))| *sleeper != order);
            if table.sleepers.len() < before {
                record.woken_by_halt = true;
                table.make_ready(activity);
                return true;
            }
        } else if std::mem::take(&mut record.when_parked) {
            record.woken_by_halt = true;
            self.unpark(activity);
            return true;
        } else if let Some(token) = record.parked_block
            && let interrupts = record.halt_ends_command()
            && record.blocked.abandon(token, interrupts)
        {
            table.in_flight -= 1;
            table.abandoned_blocks.push(token);
            self.unpark(activity);
            return true;
        } else if record.parked_socket.is_some() {
            // Its thread is told to stop, and the activity wakes when that
            // thread posts its end.
            record.woken_by_halt = true;
            #[cfg(any(unix, windows))]
            crate::builtin::rxsock::cancel_helper(record);
            return true;
        } else if let Some(order) = record.semaphore_wait.take() {
            let before = table.sleepers.len();
            if let Some(order) = order {
                table
                    .sleepers
                    .retain(|Reverse((_, sleeper, _))| *sleeper != order);
            }
            if table.sleepers.len() < before || table.semaphores.withdraw(activity) {
                record.woken_by_halt = true;
                self.unpark(activity);
                return true;
            }
        }
        false
    }

    /// At an idle host callback boundary, file OS signals before guest code
    /// starts. Explicit host HALT requests and all other posts keep their
    /// order; a signal arriving later can still halt the new guest.
    #[cfg(unix)]
    #[cold]
    fn serve_idle_signals(&mut self) {
        crate::timer::serve_signal();
        let (signals, posted) = self
            .timer
            .drain()
            .into_iter()
            .partition::<std::collections::VecDeque<_>, _>(|post| {
                matches!(post, Posted::Halt(Some(_)))
            });
        self.timer.requeue(posted);
        for signal in signals {
            if let Posted::Halt(arrived) = signal {
                self.halt_all_for(arrived);
            }
        }
    }

    /// Serves a signal's halt posted while this thread ran outside the clause
    /// loop, in a blocking operation that has returned or in one that went
    /// through long data (`r[conc.halt.signal.work]`): the halt is queued
    /// for the end of the running clause. Everything else posted waits for
    /// the next drain.
    #[inline(always)]
    pub(crate) fn serve_posted_halt(&mut self) {
        if self.timer.requests().pending(crate::timer::HALT) {
            self.serve_halt_now();
        }
    }

    /// Serves a signal whose handler has run and whose halt the timer thread
    /// has not posted yet: a terminal's Ctrl-C ends a command's child and
    /// signals this process at once, and the halt belongs to the command's
    /// clause. So does a signal that comes just before a native call returns
    /// (`r[conc.halt.signal.call]`).
    pub(crate) fn serve_signal_now(&mut self) {
        crate::timer::serve_signal();
        self.serve_posted_halt();
    }

    /// Raises the halt of a halting signal that broke off a SAY's write to the standard output
    /// (`r[instr.say.halt]`) as the HALT condition of the SAY's clause: a `CALL ON HALT` handler
    /// runs as that clause ends, and a `SIGNAL ON HALT` trap, or none, ends the clause now.
    #[cfg(unix)]
    #[cold]
    #[inline(never)]
    pub(crate) fn raise_write_halt(&mut self) -> Result<(), Failure> {
        match self.take_stream_halt() {
            Some((_, request)) => self.raise_halt(request, true),
            None => Ok(()),
        }
    }

    /// Keeps a halt asked for while a stream's method ran, such as one that ended its wait or its
    /// write, for the code that traps conditions after a `SIGNAL ON NOTREADY` has left the clause
    /// (`r[bif.charout.std.halt]`, `r[bif.linein.transient]`): its next clause takes it.
    #[cold]
    #[inline(never)]
    pub(crate) fn keep_stream_halt(&mut self) {
        let running = self.activation().id;
        let owner = self.trap_frame().map_or(running, |frame| frame.id);
        if let Some((at, mut request)) = self.take_stream_halt() {
            // Queued for the monitor's forwarding activation, the halt would end with it unraised.
            request.activation = owner;
            self.activity.pending_traps.insert(at, request);
        }
    }

    /// Serves a halting signal that has arrived, and takes the running activity's halt request
    /// queued for the running activation or the code that traps its conditions, with its place
    /// in the queue.
    fn take_stream_halt(&mut self) -> Option<(usize, PendingTrap)> {
        self.serve_signal_now();
        let running = self.activation().id;
        // For a method of `.OUTPUT` or `.INPUT` the running activation is the monitor's
        // forwarding one, and the trap and the clause are its caller's.
        let owner = self.trap_frame().map_or(running, |frame| frame.id);
        let at = self.activity.pending_traps.iter().position(|pending| {
            pending.request && (pending.activation == running || pending.activation == owner)
        })?;
        let request = self
            .activity
            .pending_traps
            .remove(at)
            .expect("position answered an index inside the queue");
        Some((at, request))
    }

    #[cold]
    #[inline(never)]
    fn serve_halt_now(&mut self) {
        self.timer.requests().clear(crate::timer::HALT);
        let (halts, posted) = self
            .timer
            .drain()
            .into_iter()
            .partition::<std::collections::VecDeque<_>, _>(|post| {
                matches!(post, Posted::Halt(_) | Posted::HaltNamed(_))
            });
        self.timer.requeue(posted);
        for halt in halts {
            match halt {
                Posted::HaltNamed(named) => {
                    self.halt_named(named);
                }
                Posted::Halt(arrived) => self.halt_all_for(arrived),
                _ => unreachable!("a post that halts nothing was partitioned off"),
            }
        }
    }

    /// Takes the running activation's halt request and raises it, for a
    /// `GUARD WHEN` a halt woke: `true` where one was taken.
    pub(crate) fn take_requested_halt(&mut self) -> Result<bool, Failure> {
        let here = self.activation().id;
        let Some(at) = self
            .activity
            .pending_traps
            .iter()
            .position(|pending| pending.request && pending.activation == here)
        else {
            return Ok(false);
        };
        let pending = self
            .activity
            .pending_traps
            .remove(at)
            .expect("position answered an index inside the queue");
        self.raise_requested_halt(pending)?;
        Ok(true)
    }

    /// Takes the running activation's halt request where it ends a pinned
    /// wait, in the clause that waits (`r[conc.locks.deviation.14]`). A
    /// `CALL ON HALT` trap would queue its call for the end of that clause,
    /// which comes only once the wait has ended, so the trap is passed over
    /// and the HALT is raised as an untrapped one is, which ends the program
    /// unless a SYNTAX trap or CATCH clause takes it. The request stays
    /// queued for the end of a later clause, as it does where the wait ends
    /// in the error the activity beneath ends in.
    fn take_halt_ending_pinned_wait(&mut self) -> Result<(), Failure> {
        let call = self
            .trap_or_catch_for(b"HALT", crate::ir::drive::RaisedCode::None)
            .is_some_and(|trap| trap.call);
        if call {
            let mut signalled = false;
            for arrived in (self.activity.pending_traps.iter()).flat_map(|pending| &pending.signals)
            {
                arrived.taken();
                signalled = true;
            }
            self.activity.halted_by_signal = signalled;
            return Err(Raised::halt().into());
        }
        self.take_requested_halt().map(drop)
    }
}

/// Whether a halt request queued for `activity`'s running call has yet to end
/// a wait ([`Interp::halt_owes_a_wait`]).
fn halt_owes_a_wait(activity: &Activity) -> bool {
    let Some(here) = activity.running.as_ref().map(|running| running.id) else {
        return false;
    };
    activity
        .pending_traps
        .iter()
        .any(|pending| pending.request && pending.wakes && pending.activation == here)
}

/// Whether a halt request, by a signal, a message or native code, is queued for `activity`'s code,
/// which has yet to take the HALT.
pub(crate) fn owes_a_halt(activity: &Activity) -> bool {
    activity.pending_traps.iter().any(|pending| {
        pending.request
            && (activity.running.iter().chain(activity.suspended.iter()))
                .any(|frame| frame.id == pending.activation)
    })
}

/// Drops the halt requests of `activity` for activations that have ended,
/// as one ends by an error before the clause boundary that would have raised
/// the HALT.
pub(crate) fn drop_ended_halts(activity: &mut Activity) {
    let Activity {
        pending_traps,
        running,
        suspended,
        ..
    } = activity;
    pending_traps.retain(|pending| {
        !pending.request
            || (running.iter().chain(suspended.iter())).any(|frame| frame.id == pending.activation)
    });
}

/// Queues a halt request for `target`'s running activation, or for the code
/// that issued the command it hands to a handler ([`halt_target`]): `None`
/// where it has none, including an idle embedding root with no Rexx
/// activation; `Some(false)` where one is already queued, else `Some(true)`.
fn request_halt(
    target: &mut Activity,
    description: Option<Vec<u8>>,
    description_is_nil: bool,
    polled: bool,
) -> Option<bool> {
    let (activation, fragment_depth) = halt_target(target)?;
    drop_ended_halts(target);
    if target.pending_traps.iter().any(|pending| pending.request) {
        return Some(false);
    }
    target.pending_traps.push_back(PendingTrap {
        condition: b"HALT".as_slice().into(),
        rc: None,
        description,
        object: description_is_nil.then_some(ObjRef::NIL),
        activation,
        boundary: crate::TrapBoundary::Later,
        request: true,
        polled,
        wakes: false,
        signals: Vec::new(),
        fragment_depth,
        trace_failure: None,
    });
    Some(true)
}

/// The activation a halt asked of `activity` is queued for, with the
/// [`Activity::fragment_depth`] it is queued at: its running one, or the code
/// that issued a command while the command is handed to a handler
/// ([`Activity::halt_owner`]).
fn halt_target(activity: &Activity) -> Option<(crate::activation::ActivationId, usize)> {
    if let Some(owner) = activity.halt_owner {
        return Some(owner);
    }
    Some((activity.running.as_ref()?.id, activity.fragment_depth))
}

#[cfg(test)]
thread_local! {
    /// How many new activities on this thread started with an arena that
    /// has a block, which only a pooled one has.
    static ADOPTED_ARENAS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// How many driver exits for a native call this thread has made.
    static NATIVE_EXITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// How many abandoned calls' frames the last run on this thread still
    /// held at its end.
    static ABANDONED_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// What the cancelled waits on this thread withdrew their activities
    /// from.
    static CANCELLED_WAITS: std::cell::Cell<CancelledWaits> =
        const { std::cell::Cell::new(CancelledWaits { when_parks: 0, guard_waits: 0, sleeps: 0 }) };
}

/// How many cancelled waits found their activity in each wait
/// [`Interp::cancel_wait`] withdraws it from.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CancelledWaits {
    /// A `GUARD WHEN` park.
    pub(crate) when_parks: u64,
    /// A guard lock's queue.
    pub(crate) guard_waits: u64,
    /// The sleepers.
    pub(crate) sleeps: u64,
}

/// [`CANCELLED_WAITS`]'s counts.
#[cfg(test)]
pub(crate) fn cancelled_waits() -> CancelledWaits {
    CANCELLED_WAITS.with(std::cell::Cell::get)
}

/// [`ABANDONED_HELD`]'s count.
#[cfg(test)]
pub(crate) fn abandoned_held() -> usize {
    ABANDONED_HELD.with(std::cell::Cell::get)
}

/// Sets [`ABANDONED_HELD`] and [`HELD_BACK`] from `activities`.
#[cfg(test)]
pub(crate) fn note_abandoned_held(activities: &Activities) {
    ABANDONED_HELD.with(|held| held.set(activities.abandoned.len()));
    HELD_BACK.with(|held| held.set(activities.held_back));
    WITHDRAWN.with(|withdrawn| withdrawn.set(activities.withdrawn));
}

#[cfg(test)]
thread_local! {
    /// [`Activities::hold_call_recalls`] for the interpreters this thread makes.
    static HOLD_CALL_RECALLS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many recalls the last run on this thread had withdrawn
    /// ([`Activities::withdrawn`]).
    static WITHDRAWN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Has the interpreters this thread makes never serve a held recall of a
/// callback of a blocked call of this thread's ([`Activities::hold_call_recalls`]).
#[cfg(test)]
pub(crate) fn hold_call_recalls() {
    HOLD_CALL_RECALLS.with(|hold| hold.set(true));
}

/// [`WITHDRAWN`]'s count.
#[cfg(test)]
pub(crate) fn withdrawn() -> u64 {
    WITHDRAWN.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    /// How many times the last run on this thread held a callback back for
    /// want of room ([`Activities::held_back`]).
    static HELD_BACK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`HELD_BACK`]'s count.
#[cfg(test)]
pub(crate) fn held_back() -> u64 {
    HELD_BACK.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    /// How many native calls this thread's interpreters ran with the baton
    /// vacated.
    static VACATES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// [`VACATES`]'s count.
#[cfg(test)]
pub(crate) fn vacates() -> u64 {
    VACATES.with(std::cell::Cell::get)
}

/// [`ADOPTED_ARENAS`]'s count.
#[cfg(test)]
pub(crate) fn adopted_arenas() -> u64 {
    ADOPTED_ARENAS.with(std::cell::Cell::get)
}

/// [`NATIVE_EXITS`]'s count.
#[cfg(test)]
pub(crate) fn native_exits() -> u64 {
    NATIVE_EXITS.with(std::cell::Cell::get)
}

/// An outcome [`crate::Interp::exec_instruction`] answers in place of running
/// its instruction.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Scripted {
    /// `Park` for a sleep already due, without running the instruction.
    Park,
}

/// A state the next switch in the simulation mode breaks before it checks
/// the invariants, where the run has what it needs.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Corruption {
    /// The first ready activity queued again.
    ReadyTwice,
    /// The running activity queued.
    RunningReady,
    /// The first ready activity recorded as a message's waiter.
    ReadyParked,
    /// A sleeper taken off the sleepers, readied by nothing.
    NoWakeSource,
    /// A guard waiter's wait record dropped.
    GuardQueue,
    /// The baton read as held by another thread.
    Baton,
    /// A handle past the table's end queued as ready.
    BogusReady,
    /// A handle neither free nor naming an activity.
    UnfiledHandle,
    /// The first ready activity's handle also freed.
    FreeFiled,
    /// The running activity's handle freed.
    RunningFree,
    /// The first ready activity's record moved into the running slot.
    RunningFiled,
    /// A lock's owner set to a handle naming no activity.
    GuardOwnerDead,
    /// A lock's first waiter queued again.
    GuardWaiterTwice,
    /// A lock's first waiter taken off its queue, its wait record kept.
    GuardWaitUnqueued,
    /// The baton released for the check, and taken again after it.
    BatonReleased,
}

#[cfg(test)]
thread_local! {
    pub(crate) static CORRUPTION: std::cell::Cell<Option<Corruption>> =
        const { std::cell::Cell::new(None) };
    static BATON_ELSEWHERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BATON_RELEASED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
impl Interp {
    /// Applies the [`Corruption`] this thread asked for, once the run has a
    /// state it applies to.
    pub(crate) fn sim_corrupt(&mut self) {
        let Some(corruption) = CORRUPTION.with(std::cell::Cell::take) else {
            return;
        };
        let table = &mut self.activities;
        let running = table.running;
        let first = table.ready.front().copied();
        let applied = match (corruption, first) {
            (Corruption::ReadyTwice, Some(first)) => {
                table.ready.push_back(first);
                true
            }
            (Corruption::RunningReady, _) => {
                table.ready.push_back(running);
                true
            }
            (Corruption::ReadyParked, Some(first)) => {
                table
                    .waiters
                    .entry(MessageId(u32::MAX))
                    .or_default()
                    .push(first);
                true
            }
            (Corruption::NoWakeSource, _) => {
                let sleeper = table
                    .sleepers
                    .iter()
                    .map(|Reverse((_, _, sleeper))| *sleeper)
                    .find(|sleeper| *sleeper != running);
                if let Some(sleeper) = sleeper {
                    table
                        .sleepers
                        .retain(|Reverse((_, _, other))| *other != sleeper);
                }
                sleeper.is_some()
            }
            (Corruption::GuardQueue, _) => match table.guards.first_queued() {
                Some(waiter) => {
                    table.guards.woken(waiter);
                    true
                }
                None => false,
            },
            (Corruption::Baton, _) => {
                BATON_ELSEWHERE.with(|elsewhere| elsewhere.set(true));
                true
            }
            (Corruption::BogusReady, _) => {
                table.ready.push_back(ActivityId(9999));
                true
            }
            (Corruption::UnfiledHandle, _) => {
                table.idle.push(None);
                true
            }
            (Corruption::FreeFiled, Some(first)) => {
                table.free.push(first.0);
                true
            }
            (Corruption::RunningFree, _) => {
                table.free.push(running.0);
                true
            }
            (Corruption::RunningFiled, Some(first)) => {
                let moved = table.idle[first.index()].take();
                table.idle[running.index()] = moved;
                true
            }
            (Corruption::GuardOwnerDead, _) => table.guards.corrupt_owner(ActivityId(9999)),
            (Corruption::GuardWaiterTwice, _) => table.guards.corrupt_queue_twice(),
            (Corruption::GuardWaitUnqueued, _) => table.guards.corrupt_unqueue(),
            (Corruption::BatonReleased, _) => {
                self.baton.release();
                BATON_RELEASED.with(|released| released.set(true));
                true
            }
            (
                Corruption::ReadyTwice
                | Corruption::ReadyParked
                | Corruption::FreeFiled
                | Corruption::RunningFiled,
                None,
            ) => false,
        };
        if !applied {
            CORRUPTION.with(|asked| asked.set(Some(corruption)));
        }
    }

    /// Takes the baton back where [`Corruption::BatonReleased`] released it.
    pub(crate) fn sim_uncorrupt(&self) {
        if BATON_RELEASED.with(std::cell::Cell::take) {
            self.baton.acquire();
        }
    }
}

#[cfg(test)]
thread_local! {
    static SCRIPT: std::cell::RefCell<std::collections::VecDeque<Scripted>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

/// Queues `outcomes` for the next `Op::Exec` instructions this thread runs.
#[cfg(test)]
pub(crate) fn script(outcomes: &[Scripted]) {
    SCRIPT.with(|script| script.borrow_mut().extend(outcomes.iter().copied()));
}

/// The next queued outcome, outside the library bootstrap.
#[cfg(test)]
pub(crate) fn take_scripted() -> Option<Scripted> {
    if !crate::ir::drive::counting() {
        return None;
    }
    SCRIPT.with(|script| script.borrow_mut().pop_front())
}

mod pool;
pub(crate) use pool::{POOL_BOUND, POOL_STACK_BYTES, Pool, Worker, posting_panics};
#[cfg(test)]
pub(crate) use pool::{last_pool_held, threads_beyond_bound, threads_spawned};

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "these tests time real runs")]
mod tests;

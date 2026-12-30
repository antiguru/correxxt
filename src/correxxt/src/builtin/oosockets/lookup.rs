//! The lookup engine: every question the package asks the system's resolver
//! (`r[oosockets.index.lookups]`).
//!
//! A lookup runs off the baton, on one of at most [`WORKERS`] resolver
//! threads, and the caller parks until it is answered, its deadline passes or
//! a halt comes ([`ask`]). A lookup waits in a queue until its test delay has
//! passed and a resolver thread is free; it is under way from the moment it
//! is asked. Bounding the threads bounds the address space lookups take,
//! each thread having a stack and an allocator arena of its own. A lookup
//! that is given up is not stopped: it ends on its own. Lookups are shared by
//! the whole process:
//!
//! - **The join rule** (`r[oosockets.index.lookups.join]`): a question asked
//!   while a lookup of it is under way, or within [`REUSED_FOR`] of its
//!   answer, failure included, gets that lookup's answer. A question is what
//!   is asked ([`Question`]) and the test delay
//!   (`OOSOCKETS_TEST_LOOKUP_DELAY`, [`test_delay`]) it is asked under.
//! - **The limit** (`r[oosockets.index.lookups.limit]`): at most [`LIMIT`]
//!   lookups are under way, given up or not; one beyond them is refused at
//!   once.
//!
//! An address is never looked up: callers answer one with
//! [`super::address::Address::parse`] before asking.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;

use super::address::Address;
use super::error::NetError;
use super::wait::{self, EndMark, Ended};
use crate::forks::PerProcess;
use crate::{Failure, Interp};
use correxxt_core::ObjRef;

/// The most lookups under way at a time.
pub(crate) const LIMIT: usize = 64;

/// The most resolver threads at a time.
const WORKERS: usize = 16;

/// The stack of a resolver thread, room for the system's resolver.
const WORKER_STACK_BYTES: usize = 512 * 1024;

/// How long an answer is given again to the same question.
pub(crate) const REUSED_FOR: Duration = Duration::from_secs(1);

/// The environment variable whose milliseconds delay every lookup that asks
/// the system's resolver, for the package's own tests.
const DELAY_VARIABLE: &[u8] = b"OOSOCKETS_TEST_LOOKUP_DELAY";

/// What a lookup asks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Question {
    /// The addresses of a host name, IPv6 and IPv4, in the resolver's order.
    Addresses(Vec<u8>),
    /// The canonical name of a host name.
    Canonical(Vec<u8>),
    /// The name of an address, by a reverse lookup; the address itself where
    /// it has none.
    Name(Address),
    /// The port of a service's name, for a stream socket or, with
    /// `datagram`, a datagram one.
    Service { name: Vec<u8>, datagram: bool },
}

/// What a lookup answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Addresses(Vec<Address>),
    Name(Vec<u8>),
    Port(u16),
}

/// A lookup's answer, or the resolver's failure.
pub(crate) type Outcome = Result<Answer, NetError>;

/// A question and the delay it is asked under.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    question: Question,
    delay: Duration,
}

/// A lookup, under way or answered.
enum State {
    /// Its thread runs; the marks of the waits that wait for it.
    UnderWay(Vec<Weak<EndMark>>),
    Answered {
        outcome: Outcome,
        at: Instant,
    },
}

struct Entry {
    state: Mutex<State>,
}

impl Entry {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A lookup waiting for a resolver thread.
struct Job {
    /// When its test delay has passed.
    start_at: Instant,
    key: Key,
    entry: Arc<Entry>,
}

#[derive(Default)]
struct Table {
    entries: FxHashMap<Key, Arc<Entry>>,
    under_way: usize,
    queue: Vec<Job>,
    /// The resolver threads running.
    workers: usize,
    /// The resolver threads running a lookup; the others are free.
    busy: usize,
}

static TABLE: PerProcess<Mutex<Option<Table>>> = PerProcess::new(|| Mutex::new(None));

/// Tells the resolver threads the queue changed.
static QUEUED: PerProcess<Condvar> = PerProcess::new(Condvar::new);

fn table() -> MutexGuard<'static, Option<Table>> {
    TABLE
        .get()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A lookup the caller waits for, begun or joined by [`begin`].
pub(crate) struct Ticket {
    entry: Arc<Entry>,
}

impl Ticket {
    /// The lookup's outcome, once it has one.
    pub(crate) fn outcome(&self) -> Option<Outcome> {
        match &*self.entry.lock() {
            State::Answered { outcome, .. } => Some(outcome.clone()),
            State::UnderWay(_) => None,
        }
    }

    /// Has `mark` ended when the lookup is answered; at once where it is
    /// answered already. One mark may watch several tickets.
    pub(crate) fn watch(&self, mark: &Arc<EndMark>) {
        match &mut *self.entry.lock() {
            State::UnderWay(waiting) => waiting.push(Arc::downgrade(mark)),
            State::Answered { .. } => mark.end(),
        }
    }
}

/// What asking a question found.
pub(crate) enum Begun {
    /// An answer given within [`REUSED_FOR`], or the refusal of a lookup
    /// beyond [`LIMIT`].
    Answered(Outcome),
    /// A lookup under way, begun now or joined.
    UnderWay(Ticket),
}

/// The test delay of lookups begun now: the milliseconds of
/// `OOSOCKETS_TEST_LOOKUP_DELAY` in the interpreter's environment, where it
/// holds a whole number.
pub(crate) fn test_delay(interp: &Interp) -> Duration {
    interp
        .env_get(DELAY_VARIABLE)
        .and_then(|text| std::str::from_utf8(text).ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map_or(Duration::ZERO, Duration::from_millis)
}

/// Asks `question` under `delay`: an answer still given again, a lookup
/// under way to join, or a new lookup queued for a resolver thread; or the
/// refusal where [`LIMIT`] are under way. Where no resolver thread runs and
/// none can be started, that failure is the lookup's outcome.
pub(crate) fn begin(question: Question, delay: Duration) -> Begun {
    let now = crate::sync::now();
    let key = Key { question, delay };
    let mut guard = table();
    let table = guard.get_or_insert_with(Table::default);
    table.entries.retain(|_, entry| match &*entry.lock() {
        State::Answered { at, .. } => now.saturating_duration_since(*at) < REUSED_FOR,
        State::UnderWay(_) => true,
    });
    if let Some(entry) = table.entries.get(&key) {
        if let State::Answered { outcome, .. } = &*entry.lock() {
            return Begun::Answered(outcome.clone());
        }
        return Begun::UnderWay(Ticket {
            entry: Arc::clone(entry),
        });
    }
    if table.under_way >= LIMIT {
        return Begun::Answered(Err(NetError::too_many_lookups(LIMIT)));
    }
    let entry = Arc::new(Entry {
        state: Mutex::new(State::UnderWay(Vec::new())),
    });
    // A thread is started where the free ones are fewer than the queued
    // lookups, this one included, so that while fewer than `WORKERS` run a
    // lookup waits behind another one's resolver call only where the system
    // cannot start a thread. Then the lookup is queued for the threads that
    // run, or, where none runs, answered with the failure to start one.
    let free = table.workers - table.busy;
    if table.workers < WORKERS && free <= table.queue.len() {
        let started = std::thread::Builder::new()
            .name("oosockets lookup".into())
            .stack_size(WORKER_STACK_BYTES)
            .spawn(correxxt_rxapi::threads::counted(work));
        match started {
            Ok(_) => table.workers += 1,
            Err(error) if table.workers == 0 => {
                return Begun::Answered(Err(NetError::os(error.raw_os_error().unwrap_or(0))));
            }
            Err(_) => {}
        }
    }
    table.queue.push(Job {
        start_at: now + key.delay,
        key: key.clone(),
        entry: Arc::clone(&entry),
    });
    table.under_way += 1;
    table.entries.insert(key, Arc::clone(&entry));
    QUEUED.get().notify_all();
    Begun::UnderWay(Ticket { entry })
}

/// A resolver thread: runs the queued lookups whose delay has passed, the
/// earliest first, and ends when the queue is empty.
fn work() {
    let mut guard = table();
    loop {
        let Some(table) = guard.as_mut() else {
            return;
        };
        let now = crate::sync::now();
        let earliest = table
            .queue
            .iter()
            .enumerate()
            .min_by_key(|(_, job)| job.start_at)
            .map(|(at, job)| (at, job.start_at));
        match earliest {
            None => {
                table.workers -= 1;
                return;
            }
            Some((at, start_at)) if start_at <= now => {
                let job = table.queue.swap_remove(at);
                table.busy += 1;
                drop(guard);
                let mut running = Running {
                    entry: Some(Arc::clone(&job.entry)),
                };
                let outcome = resolve(&job.key.question);
                running.entry = None;
                finish(&job.entry, outcome);
                guard = self::table();
                if let Some(table) = guard.as_mut() {
                    table.busy -= 1;
                }
            }
            Some((_, start_at)) => {
                guard = QUEUED
                    .get()
                    .wait_timeout(guard, start_at - now)
                    .map_or_else(|poisoned| poisoned.into_inner().0, |(guard, _)| guard);
            }
        }
    }
}

/// A lookup a resolver thread runs. Dropped while it still holds its entry,
/// the resolver panicked: the lookup is answered with a failure and the
/// thread, which ends, no longer counts, so that no wait for it waits for
/// good.
struct Running {
    entry: Option<Arc<Entry>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let Some(entry) = self.entry.take() else {
            return;
        };
        finish(&entry, Err(NetError::lookup(eai_fail())));
        if let Some(table) = table().as_mut() {
            table.busy -= 1;
            table.workers -= 1;
        }
    }
}

/// Records `outcome` as the lookup's answer, ends the waits that wait for it,
/// and counts the lookup as no longer under way.
fn finish(entry: &Entry, outcome: Outcome) {
    let waiting = {
        let mut state = entry.lock();
        let previous = std::mem::replace(
            &mut *state,
            State::Answered {
                outcome,
                at: crate::sync::now(),
            },
        );
        match previous {
            State::UnderWay(waiting) => waiting,
            State::Answered { .. } => Vec::new(),
        }
    };
    for mark in waiting.iter().filter_map(Weak::upgrade) {
        mark.end();
    }
    if let Some(table) = table().as_mut() {
        table.under_way = table.under_way.saturating_sub(1);
    }
}

/// Asks the system's resolver.
fn resolve(question: &Question) -> Outcome {
    #[cfg(test)]
    if let Some(outcome) = tests::hook(question) {
        return outcome;
    }
    match question {
        Question::Addresses(name) => {
            let found = addresses(name, 0)?;
            Ok(Answer::Addresses(
                found.into_iter().map(|(address, _)| address).collect(),
            ))
        }
        Question::Canonical(name) => {
            let found = addresses(name, flag_canonname())?;
            let canonical = found
                .into_iter()
                .find_map(|(_, canonical)| canonical)
                .map_or_else(|| name.clone(), String::into_bytes);
            Ok(Answer::Name(canonical))
        }
        Question::Name(address) => reverse(*address),
        Question::Service { name, datagram } => service(name, *datagram),
    }
}

#[cfg(unix)]
fn flag_canonname() -> i32 {
    libc::AI_CANONNAME
}

#[cfg(windows)]
fn flag_canonname() -> i32 {
    windows_sys::Win32::Networking::WinSock::AI_CANONNAME.cast_signed()
}

#[cfg(unix)]
const EAI_NONAME: i32 = libc::EAI_NONAME;
#[cfg(windows)]
const EAI_NONAME: i32 = windows_sys::Win32::Networking::WinSock::WSAHOST_NOT_FOUND;

/// The failure a resolver call reports: a failure of the system, by its
/// `errno`, or the resolver's own code.
fn lookup_error(error: dns_lookup::LookupError) -> NetError {
    let code = error.error_num();
    let system = matches!(
        error.kind(),
        dns_lookup::LookupErrorKind::System | dns_lookup::LookupErrorKind::IO
    );
    let errno = std::io::Error::from(error).raw_os_error();
    match errno {
        Some(errno) if system => NetError::os(errno),
        _ => NetError::lookup(code),
    }
}

/// The addresses of `name`, each once, in the resolver's order, with the
/// canonical name an entry carries where `flags` asks for it.
fn addresses(name: &[u8], flags: i32) -> Result<Vec<(Address, Option<String>)>, NetError> {
    // A name that is not text, or holds a NUL, names no host.
    let Ok(text) = std::str::from_utf8(name) else {
        return Err(NetError::lookup(EAI_NONAME));
    };
    if text.contains('\0') {
        return Err(NetError::lookup(EAI_NONAME));
    }
    let hints = dns_lookup::AddrInfoHints {
        flags,
        address: 0,
        socktype: dns_lookup::SockType::Stream.into(),
        protocol: 0,
    };
    let answers = dns_lookup::getaddrinfo(Some(text), None, Some(hints)).map_err(lookup_error)?;
    let mut found: Vec<(Address, Option<String>)> = Vec::new();
    for info in answers {
        let info = info.map_err(|error| NetError::os(error.raw_os_error().unwrap_or(0)))?;
        let address = Address::of_socket(&info.sockaddr);
        match found.iter_mut().find(|(seen, _)| *seen == address) {
            Some((_, canonical)) if canonical.is_none() => *canonical = info.canonname,
            Some(_) => {}
            None => found.push((address, info.canonname)),
        }
    }
    if found.is_empty() {
        return Err(NetError::lookup(EAI_NONAME));
    }
    Ok(found)
}

/// The name of `address`, or its text where the resolver finds none.
fn reverse(address: Address) -> Outcome {
    #[cfg(unix)]
    let required = libc::NI_NAMEREQD;
    #[cfg(windows)]
    let required = windows_sys::Win32::Networking::WinSock::NI_NAMEREQD.cast_signed();
    match dns_lookup::getnameinfo(&address.with_port(0), required) {
        Ok((name, _)) if Address::parse(name.as_bytes()).is_none() => {
            Ok(Answer::Name(name.into_bytes()))
        }
        Ok(_) => Ok(Answer::Name(address.text().into_bytes())),
        Err(error) if error.error_num() == EAI_NONAME => {
            Ok(Answer::Name(address.text().into_bytes()))
        }
        Err(error) => Err(lookup_error(error)),
    }
}

/// The port of service `name`.
fn service(name: &[u8], datagram: bool) -> Outcome {
    let Ok(text) = std::str::from_utf8(name) else {
        return Err(NetError::lookup(eai_service()));
    };
    if text.contains('\0') {
        return Err(NetError::lookup(eai_service()));
    }
    let socktype = if datagram {
        dns_lookup::SockType::DGram
    } else {
        dns_lookup::SockType::Stream
    };
    let hints = dns_lookup::AddrInfoHints {
        flags: 0,
        address: 0,
        socktype: socktype.into(),
        protocol: 0,
    };
    let answers = dns_lookup::getaddrinfo(None, Some(text), Some(hints)).map_err(lookup_error)?;
    answers
        .flatten()
        .map(|info| Answer::Port(info.sockaddr.port()))
        .next()
        .ok_or_else(|| NetError::lookup(eai_service()))
}

#[cfg(unix)]
fn eai_fail() -> i32 {
    libc::EAI_FAIL
}

#[cfg(windows)]
fn eai_fail() -> i32 {
    windows_sys::Win32::Networking::WinSock::WSANO_RECOVERY
}

#[cfg(unix)]
fn eai_service() -> i32 {
    libc::EAI_SERVICE
}

#[cfg(windows)]
fn eai_service() -> i32 {
    windows_sys::Win32::Networking::WinSock::WSATYPE_NOT_FOUND
}

/// Why an asked question has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unanswered {
    /// The resolver failed, or the lookup was refused.
    Failed(NetError),
    /// The deadline passed first; the lookup goes on.
    TimedOut,
    /// A halt ended the wait; the lookup goes on.
    Halted,
}

/// What [`ask`]'s continuation is given: the answer, or why there is none,
/// the object the caller gave [`ask`] to keep, and what it gave it to hold.
pub(crate) type Then = fn(
    &mut Interp,
    Result<Answer, Unanswered>,
    ObjRef,
    Box<dyn std::any::Any + Send>,
) -> Result<Option<ObjRef>, Failure>;

/// What a parked [`ask`] holds across its wait.
struct Asking {
    ticket: Ticket,
    deadline: Option<Instant>,
    then: Then,
    held: Box<dyn std::any::Any + Send>,
}

/// Asks `question` for the running method of the `oosockets` library, with
/// `deadline` its limit, and answers what `then` answers once the question
/// is answered or cannot be. A question answered already, refused, or with a
/// deadline that has passed, does not park; otherwise the caller parks until
/// the lookup is answered, the deadline passes or a halt comes.
/// `kept` stays rooted across the wait and `held` holds no object (as
/// [`wait::park`] says); both are handed to `then`.
pub(crate) fn ask(
    interp: &mut Interp,
    question: Question,
    deadline: Option<Instant>,
    kept: ObjRef,
    held: Box<dyn std::any::Any + Send>,
    then: Then,
) -> Result<Option<ObjRef>, Failure> {
    let delay = test_delay(interp);
    let ticket = match begin(question, delay) {
        Begun::Answered(outcome) => {
            return then(interp, outcome.map_err(Unanswered::Failed), kept, held);
        }
        Begun::UnderWay(ticket) => ticket,
    };
    wait_for(
        interp,
        kept,
        Asking {
            ticket,
            deadline,
            then,
            held,
        },
    )
}

/// Parks for `asking`'s lookup, or answers at once where it is answered or
/// its deadline has passed.
fn wait_for(interp: &mut Interp, kept: ObjRef, asking: Asking) -> Result<Option<ObjRef>, Failure> {
    if let Some(outcome) = asking.ticket.outcome() {
        return (asking.then)(
            interp,
            outcome.map_err(Unanswered::Failed),
            kept,
            asking.held,
        );
    }
    if asking
        .deadline
        .is_some_and(|deadline| interp.now() >= deadline)
    {
        return (asking.then)(interp, Err(Unanswered::TimedOut), kept, asking.held);
    }
    let mark = EndMark::unregistered();
    asking.ticket.watch(&mark);
    let deadline = asking.deadline;
    wait::park(
        interp,
        wait::Wait {
            polls: Vec::new(),
            deadline,
            mark,
            kept,
        },
        Box::new(asking),
        resume,
    )
}

/// [`ask`]'s continuation once its wait has ended: a halt first, then the
/// answer, then the deadline; a wait that ended for none of them waits
/// again.
fn resume(interp: &mut Interp, kept: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let (ended, held) = wait::take(interp)?;
    let Ok(asking) = held.downcast::<Asking>() else {
        return Err(crate::Loud::scheduler_inconsistency(
            "an oosockets lookup resumed with another wait's state",
        )
        .into());
    };
    let Asking {
        ticket,
        deadline,
        then,
        held,
    } = *asking;
    let Ended {
        halted, timed_out, ..
    } = ended;
    if halted {
        return then(interp, Err(Unanswered::Halted), kept, held);
    }
    if let Some(outcome) = ticket.outcome() {
        return then(interp, outcome.map_err(Unanswered::Failed), kept, held);
    }
    if timed_out {
        return then(interp, Err(Unanswered::TimedOut), kept, held);
    }
    wait_for(
        interp,
        kept,
        Asking {
            ticket,
            deadline,
            then,
            held,
        },
    )
}

#[cfg(test)]
pub(crate) mod tests;

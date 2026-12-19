//! Waiting until one of several sockets is ready: `Network~select`, and the
//! sockets' `readable`, which is `select` of one socket
//! (`r[oosockets.network.select]`, `r[oosockets.tcpsocket.readable]`).
//!
//! Every socket class answers for its sockets through [`Selectable`]: whether
//! a socket is ready for a [`Mode`] now, and if not, what descriptors a wait
//! polls for it. A socket that a call in another activity holds (a read, an
//! accept, a receive or a write under way) is not ready, and is looked at
//! again after [`RECHECK`] rather than polled: what arrives for it is that
//! call's. One wait covers every socket; when it ends, every socket is asked
//! again, in the order given.
//!
//! A class joins by answering for its objects in [`selectable`]: a datagram
//! socket is ready when a datagram waits, a TLS stream when its session holds
//! plaintext (which [`super::transport::Transport`] already counts as read
//! input), a DTLS socket also once its connection has ended.

use std::sync::Arc;
use std::time::{Duration, Instant};

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;

use super::address;
use super::stream::{self, Answered, check_count};
use super::wait::{self, EndMark};
use crate::builtin::rxsock_sys::PollRequest;
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// What makes a socket ready (`r[oosockets.network.select.mode]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// It can be read (accepted, received) without waiting.
    Read,
    /// As `Read`, but a stream only with a whole line.
    Line,
    /// It takes more data without waiting.
    Write,
}

/// How a socket stands for a [`Mode`].
#[derive(Debug)]
pub(crate) enum Readiness {
    Ready,
    /// Not ready, and held by a call under way in another activity: looked
    /// at again after a while.
    Later,
    /// Not ready yet: a wait polls `polls` for it. Where `decides`, a poll
    /// that answers makes it ready; otherwise the socket is asked again once
    /// the wait ends.
    Waits {
        polls: Vec<PollRequest>,
        decides: bool,
    },
}

/// A socket `select` waits on.
pub(crate) trait Selectable {
    /// What the socket does once, before `select` first looks at it: a stream
    /// sends what `bufferOutput` kept, as much as goes without waiting.
    fn before_wait(&self) {}

    /// Whether the socket is ready for `mode` now.
    fn readiness(&self, mode: Mode) -> Readiness;

    /// Keeps the mark of a wait on the socket, for what ends the wait without
    /// a descriptor answering (a shut input).
    fn watch(&self, _mark: &Arc<EndMark>) {}

    /// Forgets the mark [`Selectable::watch`] kept.
    fn unwatch(&self, _mark: &Arc<EndMark>) {}
}

/// The socket `object` is, `None` for an object that is none.
pub(crate) fn selectable(interp: &Interp, object: ObjRef) -> Option<Box<dyn Selectable>> {
    stream::selectable(interp, object)
        .or_else(|| super::server::selectable(interp, object))
        .or_else(|| super::udp::selectable(interp, object))
}

/// How often a socket held by another activity's call is looked at again.
pub(crate) const RECHECK: Duration = Duration::from_millis(50);

/// A `mode` argument (88.916): a word of which the first letter counts.
pub(crate) fn mode_argument(interp: &mut Interp, value: Option<ObjRef>) -> Result<Mode, Failure> {
    let Some(value) = value else {
        return Ok(Mode::Read);
    };
    let text = address::text_argument(interp, value)?.to_ascii_uppercase();
    match text.first() {
        Some(b'R') => Ok(Mode::Read),
        Some(b'L') => Ok(Mode::Line),
        Some(b'W') => Ok(Mode::Write),
        _ => Err(Raised::syntax(
            88,
            916,
            vec![b"mode".to_vec(), b"\"R\", \"L\", \"W\"".to_vec(), text],
        )
        .into()),
    }
}

/// What a waiting `select` holds: the mode, when its time is up, the mark of
/// its wait, and whether it is a `readable`, which answers a logical.
struct Selecting {
    mode: Mode,
    deadline: Option<Instant>,
    mark: Option<Arc<EndMark>>,
    one: bool,
}

/// The sockets of the `Array` a wait keeps.
fn members(interp: &Interp, kept: ObjRef) -> Result<Vec<(ObjRef, Box<dyn Selectable>)>, Failure> {
    let objects: Vec<ObjRef> = interp
        .array_slots(kept)
        .map(|slots| slots.iter().flatten().copied().collect())
        .unwrap_or_default();
    objects
        .into_iter()
        .map(|object| {
            selectable(interp, object)
                .map(|member| (object, member))
                .ok_or_else(|| {
                    Loud::scheduler_inconsistency("a select kept what is no socket").into()
                })
        })
        .collect()
}

/// Starts a wait on the sockets in `kept`, an `Array` the caller has
/// rooted.
fn begin(interp: &mut Interp, kept: ObjRef, mode: Mode, limit: wait::Limit, one: bool) -> Answered {
    for (_, member) in members(interp, kept)? {
        member.before_wait();
    }
    let deadline = wait::deadline(interp, limit);
    step(
        interp,
        kept,
        Selecting {
            mode,
            deadline,
            mark: None,
            one,
        },
    )
}

/// The polls of a wait, one per descriptor with every event it waits for.
fn merged(polls: Vec<PollRequest>) -> Vec<PollRequest> {
    let mut merged: Vec<PollRequest> = Vec::with_capacity(polls.len());
    for (socket, events) in polls {
        match merged.iter_mut().find(|(known, _)| *known == socket) {
            Some((_, known)) => *known |= events,
            None => merged.push((socket, events)),
        }
    }
    merged
}

/// Whether any of `polls` answers now; `true` where one is not valid.
fn answering(polls: &[PollRequest]) -> bool {
    if polls.is_empty() {
        return false;
    }
    match crate::builtin::rxsock_sys::poll(polls.iter().copied(), Some(Duration::ZERO), None) {
        Ok((_, revents)) => polls
            .iter()
            .zip(revents)
            .any(|((_, events), revents)| crate::builtin::rxsock::answers(*events, revents)),
        Err(_) => true,
    }
}

/// The answer of a `select` with `ready` of its sockets ready.
fn answer(interp: &mut Interp, selecting: &Selecting, ready: &[ObjRef]) -> Answered {
    if selecting.one {
        return Ok(Some(stream::boolean(interp, !ready.is_empty())));
    }
    let slots: Vec<Option<ObjRef>> = ready.iter().map(|object| Some(*object)).collect();
    Ok(Some(interp.new_array(&slots)))
}

fn step(interp: &mut Interp, kept: ObjRef, selecting: Selecting) -> Answered {
    let members = members(interp, kept)?;
    let mut ready = Vec::new();
    let mut polls = Vec::new();
    let mut later = false;
    for (object, member) in &members {
        match member.readiness(selecting.mode) {
            Readiness::Ready => ready.push(*object),
            Readiness::Later => later = true,
            Readiness::Waits {
                polls: own,
                decides,
            } => {
                if decides && answering(&own) {
                    ready.push(*object);
                }
                polls.extend(own);
            }
        }
    }
    if !ready.is_empty() {
        return answer(interp, &selecting, &ready);
    }
    let now = interp.now();
    if selecting.deadline.is_some_and(|deadline| now >= deadline) {
        return answer(interp, &selecting, &[]);
    }
    let until = if later {
        let recheck = now + RECHECK;
        Some(
            selecting
                .deadline
                .map_or(recheck, |deadline| deadline.min(recheck)),
        )
    } else {
        selecting.deadline
    };
    let polls = merged(polls);
    let mark = crate::builtin::rxsock::mark_parked(&polls);
    for (_, member) in &members {
        member.watch(&mark);
    }
    let mut selecting = selecting;
    selecting.mark = Some(Arc::clone(&mark));
    wait::park(
        interp,
        wait::Wait {
            polls,
            deadline: until,
            mark,
            kept,
        },
        Box::new(selecting),
        resume,
    )
}

fn resume(interp: &mut Interp, kept: ObjRef) -> Answered {
    let (ended, held) = wait::take(interp)?;
    let Ok(selecting) = held.downcast::<Selecting>() else {
        return Err(Loud::scheduler_inconsistency("a select resumed with another wait").into());
    };
    let mut selecting = *selecting;
    if let Some(mark) = selecting.mark.take() {
        for (_, member) in members(interp, kept)? {
            member.unwatch(&mark);
        }
    }
    if ended.halted {
        return Ok(Some(ObjRef::NIL));
    }
    step(interp, kept, selecting)
}

/// `readable` of `receiver`: `select` of it alone, answering a logical.
pub(crate) fn readable(
    interp: &mut Interp,
    receiver: ObjRef,
    timeout: Option<ObjRef>,
    mode: Mode,
) -> Answered {
    let limit = wait::timeout_argument(interp, timeout, "timeout")?.unwrap_or(None);
    let kept = interp.new_array(&[Some(receiver)]);
    interp.roots.activity_mut().push_temp(kept);
    begin(interp, kept, mode, limit, true)
}

/// `Network~select(sockets [, timeout] [, mode])`
/// (`r[oosockets.network.select]`).
pub(crate) fn select(
    interp: &mut Interp,
    _receiver: ObjRef,
    _scope: ObjRef,
    args: &[Option<ObjRef>],
) -> Answered {
    check_count(args, 1, 3)?;
    let sockets = args.first().copied().flatten().unwrap_or(ObjRef::NIL);
    if crate::redirect::is_string(interp, sockets)
        || !interp.is_instance_of_rexx_class(sockets, b"COLLECTION")
    {
        let mut found = b"must be an array or another collection; found ".to_vec();
        found.extend_from_slice(&address::text_argument(interp, sockets)?);
        return Err(Raised::syntax(88, 917, vec![b"sockets".to_vec(), found]).into());
    }
    let caller = interp.caller();
    let items = interp
        .send_message(sockets, b"ALLITEMS", None, &[], caller)?
        .unwrap_or(ObjRef::NIL);
    interp.roots.activity_mut().push_temp(items);
    let slots: Vec<ObjRef> = interp
        .array_slots(items)
        .map(|slots| slots.iter().flatten().copied().collect())
        .unwrap_or_default();
    for (index, item) in slots.iter().enumerate() {
        if selectable(interp, *item).is_none() {
            let mut found = format!("item {} must be a socket; found ", index + 1).into_bytes();
            found.extend_from_slice(&address::text_argument(interp, *item)?);
            return Err(Raised::syntax(88, 917, vec![b"sockets".to_vec(), found]).into());
        }
    }
    let limit =
        wait::timeout_argument(interp, args.get(1).copied().flatten(), "timeout")?.unwrap_or(None);
    let mode = mode_argument(interp, args.get(2).copied().flatten())?;
    let listed: Vec<Option<ObjRef>> = slots.into_iter().map(Some).collect();
    let kept = interp.new_array(&listed);
    interp.roots.activity_mut().push_temp(kept);
    begin(interp, kept, mode, limit, false)
}

//! Waits that park only the calling activity, and the timeouts that limit
//! them (`r[oosockets.index.timeouts.limit]`,
//! `r[oosockets.index.timeouts.activities]`, `r[oosockets.index.timeouts.halt]`).
//!
//! A wait is the `rxsock` machinery's ([`crate::builtin::rxsock::park_external`]):
//! descriptors with what each is waited for (possibly none), a deadline, and
//! an [`EndMark`] that another thread or a close sets to end it. Its
//! continuation finds how it ended with [`take`]. A halt ends any wait; the
//! `HALT` condition is then raised at the clause that called the method, once
//! the continuation has answered.

use std::time::{Duration, Instant};

use correxxt_core::ObjRef;
use correxxt_num::Number;

use crate::Loud;
pub(crate) use crate::builtin::rxsock::{EndMark, Ended};
use crate::builtin::rxsock_sys::PollRequest;
use crate::error::Raised;
use crate::{Failure, Interp};

/// How long a wait may take: `None` as long as it takes.
pub(crate) type Limit = Option<Duration>;

/// A timeout argument (`r[oosockets.index.timeouts.argument]`): `None` where
/// it is omitted or `.nil`, which leaves the method's default; otherwise the
/// limit, a number of seconds, fractions allowed. A limit too long for any
/// clock to reach is no limit. Not a number is 88.917, a negative one 88.925.
pub(crate) fn timeout_argument(
    interp: &mut Interp,
    value: Option<ObjRef>,
    name: &str,
) -> Result<Option<Limit>, Failure> {
    match value {
        None => Ok(None),
        Some(value) if value == ObjRef::NIL => Ok(None),
        Some(value) => seconds(interp, value, name).map(Some),
    }
}

/// A number of seconds, at least 0 (88.917, 88.925), as a limit.
pub(crate) fn seconds(interp: &mut Interp, value: ObjRef, name: &str) -> Result<Limit, Failure> {
    let text = super::address::text_argument(interp, value)?;
    let Some(number) = Number::parse_bytes(&text) else {
        let mut found = b"must be .nil or a number of seconds; found \"".to_vec();
        found.extend_from_slice(&text);
        found.push(b'"');
        return Err(Raised::syntax(88, 917, vec![name.as_bytes().to_vec(), found]).into());
    };
    if number.signum() < 0 {
        return Err(Raised::syntax(88, 925, vec![name.as_bytes().to_vec(), text]).into());
    }
    // The decimal form at full precision reads as a float; one past a
    // float's range is infinite, as is no limit.
    let seconds: f64 = number
        .format(u64::try_from(correxxt_num::DIGITS64).unwrap_or(20))
        .parse()
        .unwrap_or(f64::INFINITY);
    Ok(Duration::try_from_secs_f64(seconds).ok())
}

/// When a wait that may take `limit` from now ends; `None` where it has no
/// limit, or one no clock reaches.
pub(crate) fn deadline(interp: &Interp, limit: Limit) -> Option<Instant> {
    interp.now().checked_add(limit?)
}

/// A wait: the descriptors and what each waits for (none is a wait for the
/// mark, the deadline or a halt alone), the deadline, the mark, and the
/// object kept rooted across it.
pub(crate) struct Wait {
    pub(crate) polls: Vec<PollRequest>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) mark: std::sync::Arc<EndMark>,
    /// The one object the wait keeps alive, `.nil` for none: the receiver,
    /// or an `Array` of the objects the continuation needs. It is `resume`'s
    /// receiver argument.
    pub(crate) kept: ObjRef,
}

/// Parks the running method of the `oosockets` library on `wait`; once it
/// ends, the method answers what `resume` answers, which calls [`take`] for
/// how it ended and for `held`. Where the method's frame is not the only
/// thing pinning the activity, the wait is pinned and `resume` runs before
/// this returns.
///
/// Nothing in `held` is rooted, and it can hold no `ObjRef`, which is not
/// `Send`. An object the continuation needs goes in `wait.kept`, which
/// `resume` is given back.
pub(crate) fn park(
    interp: &mut Interp,
    wait: Wait,
    held: Box<dyn std::any::Any + Send>,
    resume: crate::dispatch::NativeResume,
) -> Result<Option<ObjRef>, Failure> {
    // A halt asked for since the call's last wait ended, or before its first.
    interp.halt_ends_next_wait();
    crate::builtin::rxsock::park_external(
        interp,
        wait.polls,
        wait.deadline,
        wait.mark,
        held,
        wait.kept,
        resume,
    )
}

/// How the running activity's wait ended, and what it held, for the
/// continuation [`park`] was given.
pub(crate) fn take(interp: &mut Interp) -> Result<(Ended, Box<dyn std::any::Any + Send>), Failure> {
    crate::builtin::rxsock::take_external(interp)
        .ok_or_else(|| Loud::scheduler_inconsistency("an oosockets wait resumed with none").into())
}

#[cfg(test)]
pub(crate) mod tests;

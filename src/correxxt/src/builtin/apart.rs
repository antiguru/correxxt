//! Routines whose work runs on a pool thread while the other activities run, such as a copy of a
//! long file.
//!
//! The work runs whole on a thread of the interpreter's pool, and the calling activity waits off
//! the baton until it has ended. Nothing ends the work early: a halt that comes during it is
//! raised once the routine has answered.

use std::sync::{Arc, Mutex, PoisonError};

use correxxt_core::ObjRef;

use crate::builtin::rxsock::{EndMark, park_external, take_external};
use crate::{Failure, Interp};

/// What a routine that waits for its work holds: the work's end, and the answer made from it.
struct Apart {
    mark: Arc<EndMark>,
    answer: Box<dyn FnOnce(&mut Interp) -> Result<ObjRef, Failure> + Send>,
}

/// Runs `work` on a pool thread, and answers what `answer` makes of its result once it has ended;
/// where no pool thread can be had, `work` runs here.
pub(crate) fn run<R: Send + 'static>(
    interp: &mut Interp,
    work: impl FnOnce() -> R + Send + 'static,
    answer: fn(&mut Interp, R) -> Result<ObjRef, Failure>,
) -> Result<ObjRef, Failure> {
    let Ok(Some(worker)) = interp.pool.reserve() else {
        return answer(interp, work());
    };
    let done = Arc::new(Mutex::from(None));
    let mark = EndMark::unregistered();
    let (posted, marked) = (Arc::clone(&done), Arc::clone(&mark));
    worker.run(Box::new(move || {
        let result = work();
        *posted.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
        marked.end();
    }));
    let apart = Apart {
        mark: Arc::clone(&mark),
        answer: Box::new(move |interp| {
            let result = done.lock().unwrap_or_else(PoisonError::into_inner).take();
            match result {
                Some(result) => answer(interp, result),
                None => Err(crate::Loud::scheduler_inconsistency(
                    "a routine's work ended with no result",
                )
                .into()),
            }
        }),
    };
    let receiver = ObjRef::NIL;
    let parked = park_external(
        interp,
        Vec::new(),
        None,
        mark,
        Box::new(apart),
        receiver,
        ended,
    )?;
    Ok(parked.unwrap_or(receiver))
}

/// [`run`]'s continuation: the answer once the work has ended, and the wait again before that, as
/// after a halt that woke the activity first.
fn ended(interp: &mut Interp, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let Some((_, held)) = take_external(interp) else {
        return Err(crate::Loud::scheduler_inconsistency("a routine resumed with no wait").into());
    };
    let Ok(apart) = held.downcast::<Apart>() else {
        return Err(crate::Loud::scheduler_inconsistency(
            "a routine resumed with another wait's state",
        )
        .into());
    };
    if !apart.mark.ended() {
        let mark = Arc::clone(&apart.mark);
        return park_external(interp, Vec::new(), None, mark, apart, receiver, ended);
    }
    (apart.answer)(interp).map(Some)
}

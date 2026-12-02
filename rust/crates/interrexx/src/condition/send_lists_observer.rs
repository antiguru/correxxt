//! What the activity's failed-send lists hold where a send made again joins
//! or leaves them (`r[class.message.send.settled.again]`), recorded on the
//! thread that runs the code. These handles are not GC roots.

use crate::ObjRef;
use std::cell::RefCell;

/// The lists at the points a send made again changes them.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    /// Pause lines that sent again a failed send the paused code waits on.
    pub(crate) pause_resends: usize,
    /// Messages in both the pause line's list and the paused code's list
    /// once the two are merged again.
    pub(crate) pause_in_both: usize,
    /// Failed sends the code that made them dropped because another sent
    /// the message again.
    pub(crate) superseded: usize,
    /// Waiting entries left for those dropped sends.
    pub(crate) superseded_waiting: usize,
}

thread_local! {
    static LISTS: RefCell<Lists> = RefCell::new(Lists::default());
}

/// What this thread recorded since the last call.
pub(crate) fn take() -> Lists {
    LISTS.with(|lists| std::mem::take(&mut *lists.borrow_mut()))
}

/// A pause line, or the string of an INTERPRET instruction, has ended:
/// `line` is its list, `paused` the list of the code it runs in as it found
/// that list, and `merged` that code's list from then on.
pub(crate) fn pause_line_merged(line: &[ObjRef], paused: &[ObjRef], merged: &[ObjRef]) {
    let resent = line
        .iter()
        .filter(|message| paused.contains(message))
        .count();
    let kept = merged.len() - line.len();
    let in_both = line
        .iter()
        .filter(|message| merged[..kept].contains(message))
        .count();
    LISTS.with(|lists| {
        let mut lists = lists.borrow_mut();
        lists.pause_resends += usize::from(resent > 0);
        lists.pause_in_both += in_both;
    });
}

/// The code that made the failed sends `dropped` let them go, and
/// `waiting` is the activity's waiting list after it did.
pub(crate) fn superseded_dropped(dropped: &[ObjRef], waiting: &[crate::activity::WaitingSend]) {
    let left = waiting
        .iter()
        .filter(|waiting| dropped.contains(&waiting.message))
        .count();
    LISTS.with(|lists| {
        let mut lists = lists.borrow_mut();
        lists.superseded += dropped.len();
        lists.superseded_waiting += left;
    });
}

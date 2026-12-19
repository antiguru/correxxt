//! The answers of `handle` and `handles`, which every socket class has
//! (`r[oosockets.index.handles]`): the system's sockets of an object as
//! whole numbers.

use correxxt_api::callbacks::Surface as _;
use correxxt_core::ObjRef;

use super::stream::Answered;
use crate::Interp;
use crate::builtin::rxsock_sys::SocketId;

/// `handle`: the first of `ids`, or `.nil` where there is none, which is
/// what a closed socket has.
pub(crate) fn first(interp: &mut Interp, ids: &[SocketId]) -> Answered {
    Ok(Some(match ids.first() {
        Some(id) => interp.text(id.to_string().as_bytes()),
        None => ObjRef::NIL,
    }))
}

/// `handles`: a new `Array` of `ids` at every call, empty where there is
/// none.
pub(crate) fn all(interp: &mut Interp, ids: &[SocketId]) -> Answered {
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(ids.len());
    for id in ids {
        let item = interp.text(id.to_string().as_bytes());
        interp.roots.activity_mut().push_temp(item);
        slots.push(Some(item));
    }
    let array = interp.new_array(&slots);
    interp.roots.activity_mut().pop_frame(frame);
    Ok(Some(array))
}

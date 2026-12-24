//! The order of plain strings, compared in place of sending `compareTo` for each two of them.
//!
//! A plain string is an instance of `String` itself, without methods of its own. Nobody can change
//! the methods of `String` or of a comparator class of the interpreter, so no program can tell
//! whether the messages are sent.

use std::cmp::Ordering;

use correxxt_core::{Body, ObjRef};

use super::Order;
use crate::Interp;
use crate::redirect::is_string;

/// An order of strings by their bytes (`class.string.compareto`).
#[derive(Clone, Copy)]
struct ByteOrder {
    /// Letters compare as upper-case ones (`class.string.caselesscompareto`).
    caseless: bool,
    /// The greater string comes first.
    descending: bool,
}

/// The comparator classes whose `compare` sends its first argument nothing but `compareTo` or
/// `caselessCompareTo`, by which order that is.
const COMPARATORS: [(&[u8], ByteOrder); 4] = [
    (b"COMPARATOR", ByteOrder::new(false, false)),
    (b"CASELESSCOMPARATOR", ByteOrder::new(true, false)),
    (b"DESCENDINGCOMPARATOR", ByteOrder::new(false, true)),
    (b"CASELESSDESCENDINGCOMPARATOR", ByteOrder::new(true, true)),
];

impl ByteOrder {
    const fn new(caseless: bool, descending: bool) -> ByteOrder {
        ByteOrder {
            caseless,
            descending,
        }
    }

    /// The order that `order` gives plain strings, or `None` where it can be another than theirs:
    /// for a comparator of the program's, of a subclass, or with a method of its own.
    fn of(interp: &mut Interp, order: &Order) -> Option<ByteOrder> {
        let comparator = match order {
            Order::CompareTo => return Some(ByteOrder::new(false, false)),
            Order::With(comparator) => *comparator,
        };
        let Some(Body::Instance { own: None, .. }) =
            interp.heap.get(comparator).map(|object| &object.body)
        else {
            return None;
        };
        let class = interp.class_of_value(comparator)?;
        COMPARATORS
            .iter()
            .find(|(name, _)| interp.rexx_package_class(name) == Some(class))
            .map(|(_, order)| *order)
    }

    fn compare(self, left: &[u8], right: &[u8]) -> Ordering {
        let (left, right) = if self.descending {
            (right, left)
        } else {
            (left, right)
        };
        if self.caseless {
            let left = left.iter().map(u8::to_ascii_uppercase);
            left.cmp(right.iter().map(u8::to_ascii_uppercase))
        } else {
            left.cmp(right)
        }
    }
}

/// `items` in order, equal items in the order they had, or `None` where a method has to be sent:
/// an item isn't a plain string, or `order` isn't one of the interpreter's own.
pub(super) fn sorted(interp: &mut Interp, order: &Order, items: &[ObjRef]) -> Option<Vec<ObjRef>> {
    if !items.iter().all(|item| is_string(interp, *item)) {
        return None;
    }
    let order = ByteOrder::of(interp, order)?;
    // The bytes of a string that is an object are read where they are, so that a sort needs no
    // copy of long strings. A short one is in its reference, and a number may have no text yet:
    // the bytes of those go to a buffer.
    let mut buffer = Vec::new();
    let mut buffered = Vec::with_capacity(items.len());
    for item in items {
        let start = buffer.len();
        if own_bytes(interp, *item).is_none() {
            buffer.extend_from_slice(&interp.to_text(*item));
        }
        buffered.push(start..buffer.len());
    }
    let mut keyed: Vec<(&[u8], ObjRef)> = items
        .iter()
        .zip(buffered)
        .map(|(item, range)| {
            let bytes = own_bytes(interp, *item).unwrap_or(&buffer[range]);
            (bytes, *item)
        })
        .collect();
    keyed.sort_by(|(left, _), (right, _)| order.compare(left, right));
    Some(keyed.into_iter().map(|(_, item)| item).collect())
}

/// The bytes of a string that holds them in an object of its own.
fn own_bytes(interp: &Interp, string: ObjRef) -> Option<&[u8]> {
    match &interp.heap.get(string)?.body {
        Body::Text { bytes, .. } => Some(bytes),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

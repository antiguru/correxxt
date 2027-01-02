//! Pure operations for a method entered with its package's default numeric settings.
//! A refusal leaves conversions, operator dispatch and error reporting to the driver.

use crate::Interp;
use crate::eval;
use crate::value::{PieceSlot, canonical_small_int, within_digits};
use correxxt_core::{Decoded, ObjRef};
use correxxt_num::DEFAULT_DIGITS;
use correxxt_parse::Operator;

/// Only strings whose bytes are precisely the integer's rendering can change
/// representation here. Keep the original handles for strict text comparisons.
#[inline]
fn integer(value: ObjRef) -> Option<ObjRef> {
    match value.decode() {
        Decoded::SmallInt(_) => Some(value),
        Decoded::Text(text) => ObjRef::small_int(canonical_small_int(&text)?),
        Decoded::Heap { .. } | Decoded::Nil => None,
    }
}

#[inline]
pub(super) fn binary(interp: &Interp, op: Operator, left: ObjRef, right: ObjRef) -> Option<ObjRef> {
    if eval::is_arithmetic(op) {
        return eval::tagged_int_arith(op, integer(left)?, integer(right)?, DEFAULT_DIGITS);
    }
    if eval::is_logical(op) {
        return eval::quick_logic(op, left, right);
    }
    if eval::is_strict_compare(op) {
        let mut lhs = PieceSlot::new();
        let mut rhs = PieceSlot::new();
        return Some(eval::logical(correxxt_num::compare_strings(
            interp.plain_bytes(left, &mut lhs)?,
            interp.plain_bytes(right, &mut rhs)?,
            eval::compare_op(op),
        )));
    }
    if eval::compares_small_ints(op) {
        return eval::small_int_compare(op, integer(left)?, integer(right)?, DEFAULT_DIGITS)
            .map(eval::logical);
    }
    None
}

/// Only plain String receivers have the fixed String behaviour and no
/// dictionary of their own. Subclasses, even those with a string value,
/// must go through ordinary dispatch.
#[inline]
pub(super) fn send(
    interp: &Interp,
    name: &[u8],
    recv: ObjRef,
    args: &[Option<ObjRef>],
) -> Option<ObjRef> {
    match (name, args) {
        (b"ISA", [Some(class)]) => {
            // A package may shadow .String. Only prove the positive
            // case for the built-in class and a plain String receiver.
            (*class == interp.object_model.as_ref()?.held.string && interp.plain_string(recv))
                .then_some(eval::LOGICAL_TRUE)
        }
        (b"CONTAINS", [Some(needle)]) => {
            // Reuse the native search, including its empty-needle rule.
            // Any argument that could invoke a conversion must fall back.
            let mut text_slot = PieceSlot::new();
            let mut needle_slot = PieceSlot::new();
            let text = interp.plain_bytes(recv, &mut text_slot)?;
            let needle = interp.plain_bytes(*needle, &mut needle_slot)?;
            let found = crate::builtin::string::find_forward(text, needle, 0, text.len());
            Some(eval::logical(found > 0))
        }
        (b"LENGTH", []) => {
            let len = interp.plain_bytes(recv, &mut PieceSlot::new())?.len();
            ObjRef::small_int(i64::try_from(len).ok()?)
        }
        (b"SUBCHAR", [Some(index)]) => {
            let Decoded::SmallInt(pos) = integer(*index)?.decode() else {
                return None;
            };
            if !within_digits(pos, DEFAULT_DIGITS) {
                return None;
            }
            let offset = usize::try_from(pos).ok()?.checked_sub(1)?;
            let mut slot = PieceSlot::new();
            let bytes = interp.plain_bytes(recv, &mut slot)?;
            match bytes.get(offset) {
                Some(&byte) => Some(ObjRef::inline_byte(byte)),
                None => ObjRef::inline_text(b""),
            }
        }
        _ => None,
    }
}

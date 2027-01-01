//! Reads the arguments of the built-in methods.

use super::reqstr::{required_string_argument, required_string_named_argument};
use super::{Failure, Interp, ObjRef, Raised};
use crate::builtin::extent;

/// The digits a whole-number argument has at most, whatever `NUMERIC DIGITS` is
/// (r[conv.whole.digits]).
const WHOLE_DIGITS: usize = 18;

/// The argument at `index`, `None` where it is left out (r[conv.arg.omitted]).
fn supplied(args: &[Option<ObjRef>], index: usize) -> Option<ObjRef> {
    args.get(index).copied().flatten()
}

/// 93.903 for the argument at `index`, which a message counts from 1.
#[cold]
fn missing(index: usize) -> Failure {
    Raised::missing_method_argument(index + 1).into()
}

/// 88.901 for an argument that errors name.
#[cold]
fn missing_named(argument: &'static str) -> Failure {
    Raised::missing_named_argument(argument).into()
}

/// `raise` with what a message shows of `value`, or the condition that finding this out raised.
#[cold]
fn refuse(interp: &mut Interp, value: ObjRef, raise: impl Fn(&[u8]) -> Raised) -> Failure {
    match interp.error_name_text(value) {
        Ok(shown) => raise(&shown).into(),
        Err(failure) => failure,
    }
}

/// The whole number that `value` is, by way of its string value where it is another object
/// (r[conv.string.object]). `None` where it is none of up to 18 digits.
fn whole_number(interp: &mut Interp, value: ObjRef) -> Result<Option<i64>, Failure> {
    // Match the builtin path: a tagged integer already holds the whole
    // number. Values needing the rounding rule still take the full path.
    if let correxxt_core::Decoded::SmallInt(small) = value.decode()
        && let Some(whole) = correxxt_num::whole_i64(small, WHOLE_DIGITS)
    {
        return Ok(Some(whole));
    }
    #[cfg(test)]
    tests::count_whole_number_conversion();
    let number = match interp.to_number(value) {
        Ok(number) => Some(number),
        Err(_) => interp.requested_argument_number(value)?,
    };
    Ok(number.and_then(|number| number.whole_value(WHOLE_DIGITS)))
}

/// A whole number from `least`, which is 0 or more. `None` where it is left out, else the condition of
/// `raise`. One that an address can't hold is in range too, and counts as the largest length.
fn whole_argument_from(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    least: i64,
    raise: impl Fn(&[u8]) -> Raised,
) -> Result<Option<usize>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    match whole_number(interp, value)? {
        Some(whole) if whole >= least => Ok(Some(extent(whole))),
        _ => Err(refuse(interp, value, raise)),
    }
}

/// The characters of `text` in a buffer of `Interp::take_result_buffer`.
fn buffered(interp: &mut Interp, text: ObjRef) -> Vec<u8> {
    let mut buffer = interp.take_result_buffer();
    buffer.extend_from_slice(&interp.to_text(text));
    buffer
}

/// The one character of `text`, the string value of `value`, else the condition of `raise`
/// (r[conv.pad]).
fn pad_character(
    interp: &mut Interp,
    value: ObjRef,
    text: ObjRef,
    raise: impl Fn(&[u8]) -> Raised,
) -> Result<u8, Failure> {
    if let [pad] = *interp.to_text(text) {
        return Ok(pad);
    }
    Err(refuse(interp, value, raise))
}

/// The first character of `text` in upper case, if it is one of `valid` or `00`x. Else 93.915,
/// which shows `text` (r[conv.method.option]).
fn option_letter(interp: &mut Interp, text: ObjRef, valid: &str) -> Result<u8, Failure> {
    let text = interp.to_text(text);
    match text.first().map(u8::to_ascii_uppercase) {
        Some(letter) if letter == 0 || valid.as_bytes().contains(&letter) => Ok(letter),
        _ => Err(Raised::method_option_not_recognised(valid, &text).into()),
    }
}

/// A length: a whole number from 0. `None` where it is left out, else 93.923
/// (r[conv.length.check]).
pub(super) fn optional_length_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<usize>, Failure> {
    whole_argument_from(interp, args, index, 0, Raised::invalid_length)
}

/// A length that must be there, else 93.903.
pub(super) fn required_length_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<usize, Failure> {
    optional_length_argument(interp, args, index)?.ok_or_else(|| missing(index))
}

/// A position: a whole number from 1. `None` where it is left out, else 93.924
/// (r[conv.position.check]).
pub(super) fn optional_position_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<usize>, Failure> {
    whole_argument_from(interp, args, index, 1, Raised::invalid_position)
}

/// A position that must be there, else 93.903.
pub(super) fn required_position_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<usize, Failure> {
    optional_position_argument(interp, args, index)?.ok_or_else(|| missing(index))
}

/// The characters of a string that must be there: 93.903 where it is left out, 88.909 for a value
/// without a string value. They are in a buffer of `Interp::take_result_buffer`.
pub(super) fn string_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Vec<u8>, Failure> {
    let value = supplied(args, index).ok_or_else(|| missing(index))?;
    let text = required_string_argument(interp, value, index + 1)?;
    Ok(buffered(interp, text))
}

/// A pad character. `None` where it is left out, 88.909 for a value without a string value, 93.922
/// for a string that isn't one character.
pub(super) fn pad_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<u8>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    let text = required_string_argument(interp, value, index + 1)?;
    pad_character(interp, value, text, Raised::incorrect_pad).map(Some)
}

/// An option, by its first character, in upper case. `valid` has the letters that the method knows.
/// `None` where it is left out, 88.909 for a value without a string value, 93.915 for another letter
/// or the null string. The character `00`x counts as a letter that every method knows.
pub(super) fn option_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    valid: &str,
) -> Result<Option<u8>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    let text = required_string_argument(interp, value, index + 1)?;
    option_letter(interp, text, valid).map(Some)
}

/// The characters of a string, none where it is left out. 88.909 for a value without a string value.
pub(super) fn optional_string_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Vec<u8>, Failure> {
    Ok(optional_string_or_none_argument(interp, args, index)?.unwrap_or_default())
}

/// The same with `None` where it is left out, for a method that tells that from the null string
/// (r[conv.arg.empty]).
pub(super) fn optional_string_or_none_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<Vec<u8>>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    let text = required_string_argument(interp, value, index + 1)?;
    Ok(Some(interp.to_text(text).into_owned()))
}

/// A count: a whole number from 0. `None` where it is left out, else 93.906
/// (r[conv.length.check]).
pub(super) fn optional_non_negative_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<usize>, Failure> {
    whole_argument_from(interp, args, index, 0, |shown| {
        Raised::argument_not_non_negative(index + 1, shown)
    })
}

/// A string of a method whose errors name the argument: 88.901 where it is left out, 88.909 for a
/// value without a string value. In a buffer of `Interp::take_result_buffer`.
pub(super) fn named_string_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    argument: &'static str,
) -> Result<Vec<u8>, Failure> {
    let value = supplied(args, index).ok_or_else(|| missing_named(argument))?;
    let text = required_string_named_argument(interp, value, argument)?;
    Ok(buffered(interp, text))
}

/// A position of such a method that must be there: 88.901 where it is left out, else 88.912.
pub(super) fn named_position_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    argument: &'static str,
) -> Result<usize, Failure> {
    whole_argument_from(interp, args, index, 1, |shown| {
        Raised::named_argument_invalid_position(argument, shown)
    })?
    .ok_or_else(|| missing_named(argument))
}

/// A length of such a method. `None` where it is left out, else 88.911.
pub(super) fn optional_named_length_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    argument: &'static str,
) -> Result<Option<usize>, Failure> {
    whole_argument_from(interp, args, index, 0, |shown| {
        Raised::named_argument_invalid_length(argument, shown)
    })
}

/// A pad character of such a method. `None` where it is left out, 88.909 or 88.910.
pub(super) fn named_pad_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    argument: &'static str,
) -> Result<Option<u8>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    let text = required_string_named_argument(interp, value, argument)?;
    pad_character(interp, value, text, |shown| {
        Raised::named_argument_invalid_pad(argument, shown)
    })
    .map(Some)
}

/// An option of such a method that must be there, read as `option_method_argument` reads one: 88.901
/// where it is left out, 88.909 or 93.915.
pub(super) fn named_option_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    valid: &str,
    argument: &'static str,
) -> Result<u8, Failure> {
    let value = supplied(args, index).ok_or_else(|| missing_named(argument))?;
    let text = required_string_named_argument(interp, value, argument)?;
    option_letter(interp, text, valid)
}

/// A whole number of up to 18 digits, negative ones too, for a caller that checks the range itself.
/// `None` where it is left out. `raise` makes the condition from what the message shows of the value.
pub(super) fn whole_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    raise: impl Fn(&[u8]) -> Raised + Copy,
) -> Result<Option<i64>, Failure> {
    let Some(value) = supplied(args, index) else {
        return Ok(None);
    };
    match whole_number(interp, value)? {
        Some(whole) => Ok(Some(whole)),
        None => Err(refuse(interp, value, raise)),
    }
}

/// The condition that `raise` makes for the argument at `index`, or the one that finding the name of
/// the value raised. An argument that is left out shows as the null string.
pub(super) fn refuse_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
    raise: impl Fn(&[u8]) -> Raised,
) -> Failure {
    match supplied(args, index) {
        Some(value) => refuse(interp, value, raise),
        None => raise(b"").into(),
    }
}

#[cfg(test)]
mod tests;

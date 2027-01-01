//! The conversion builtins: `B2X`, `BITAND`, `BITOR`, `BITXOR`, `C2D`, `C2X`,
//! `D2C`, `D2X`, `X2B`, `X2C`, `X2D` and `XRANGE`.

use std::borrow::Cow;

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;

use super::{
    Args, arg, buffer, fresh_buffer, length_of, optional_string, pad_byte, required_render,
    whole_number,
};
use crate::Interp;
use crate::error::{Failure, Notation, Raised};

mod natural;

use natural::{Natural, Unit};

/// The two bytes that may separate the groups of a hexadecimal or binary
/// string: space and tab.
fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// The hexadecimal digits written, which are upper case.
const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// The value of one hexadecimal digit, in either case.
const fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// [`hex_value`] of every character, and [`NO_DIGIT`] where that is `None`. The conversions look at
/// each digit twice, and a look-up is the shortest way.
const HEX_VALUES: [u8; 256] = {
    let mut values = [NO_DIGIT; 256];
    let mut byte = 0u8;
    let mut at = 0;
    while at < values.len() {
        if let Some(value) = hex_value(byte) {
            values[at] = value;
        }
        byte = byte.wrapping_add(1);
        at += 1;
    }
    values
};

/// What [`HEX_VALUES`] holds for a character that is no hexadecimal digit, above every digit.
const NO_DIGIT: u8 = 0xff;

/// Why a text is no string of digits.
pub(super) enum DigitFault {
    /// A character that is neither a digit nor whitespace (`bif.index.conv.digits`).
    Character(u8),
    /// Whitespace at the start or the end, at this position (`bif.index.conv.groups.edge`).
    Edge(usize),
    /// A gap with digits after it that make no whole number of units (`bif.index.conv.groups`).
    Gap,
}

/// How many digits `string` has, where `is_digit` tells the digits and `unit` of them are a unit.
///
/// The digits after a gap make whole units exactly when as many digits stand before the gap as in
/// the whole string, but for a multiple of `unit`. So each gap has to agree with the first one,
/// and the end of the string with them.
pub(super) fn digit_count(
    string: &[u8],
    is_digit: impl Fn(u8) -> bool,
    unit: usize,
) -> Result<usize, DigitFault> {
    if string.first().is_some_and(|byte| is_blank(*byte)) {
        return Err(DigitFault::Edge(1));
    }
    let mut count = 0;
    let mut first_group = None;
    for byte in string {
        if is_digit(*byte) {
            count += 1;
        } else if !is_blank(*byte) {
            return Err(DigitFault::Character(*byte));
        } else if *first_group.get_or_insert(count % unit) != count % unit {
            return Err(DigitFault::Gap);
        }
    }
    match first_group {
        _ if string.last().is_some_and(|byte| is_blank(*byte)) => {
            Err(DigitFault::Edge(string.len()))
        }
        Some(first) if first != count % unit => Err(DigitFault::Gap),
        _ => Ok(count),
    }
}

/// How many digits the argument `string` of a conversion has in `notation`, or the error of a
/// string that isn't one of digits.
fn argument_digit_count(string: &[u8], notation: Notation) -> Result<usize, Raised> {
    let count = match notation {
        Notation::Hex => digit_count(string, |byte| HEX_VALUES[usize::from(byte)] < NO_DIGIT, 2),
        Notation::Binary => digit_count(string, |byte| matches!(byte, b'0' | b'1'), 4),
    };
    count.map_err(|fault| match fault {
        DigitFault::Character(byte) => Raised::invalid_digit(notation, byte),
        DigitFault::Edge(position) => Raised::misplaced_whitespace(notation, position),
        DigitFault::Gap => Raised::invalid_grouping(notation),
    })
}

/// The values of the digits of `string`, hexadecimal or binary, without its whitespace.
fn digit_values(string: &[u8]) -> impl DoubleEndedIterator<Item = u8> {
    let values = string.iter().map(|byte| HEX_VALUES[usize::from(*byte)]);
    values.filter(|value| *value < NO_DIGIT)
}

/// Appends to `out` the character that `write` gives for each `size` digits of `string`, counted
/// from the right. The digits are in the base `base`, there are `count` of them, and the ones on
/// the left that are fewer than `size` stand for the number they write.
fn push_groups(
    out: &mut Vec<u8>,
    string: &[u8],
    count: usize,
    size: usize,
    base: u8,
    write: impl Fn(u8) -> u8,
) {
    let mut left = count;
    let mut value = 0;
    for digit in digit_values(string) {
        value = value * base + digit;
        left -= 1;
        if left.is_multiple_of(size) {
            out.push(write(value));
            value = 0;
        }
    }
}

// ---- the bit builtins ----

/// The body `BITAND`, `BITOR` and `BITXOR` share.
fn bit_operation(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
    operation: fn(u8, u8) -> u8,
    default_pad: u8,
) -> Result<ObjRef, Failure> {
    // An omitted second string is the null string rather than a repeat of the
    // first: measured, `c2x(bitand('ffff'x))` is `FFFF` -- every byte reaches
    // the pad path and the default pad leaves it alone.
    let pad = pad_byte(interp, name, args, 3)?.unwrap_or(default_pad);
    let first = required_render(interp, args, 1);
    let second = arg(args, 2).map(|second| interp.render(second));
    let second = second
        .as_ref()
        .map_or(&b""[..], |second| second.text(interp));
    let out = bit_operation_over(interp, first.text(interp), second, pad, operation)?;
    Ok(interp.text_built(out))
}

/// One bit operation once both strings and the pad are in hand, shared with
/// `String~bitAnd`, `~bitOr` and `~bitXor`.
pub(crate) fn bit_operation_over(
    interp: &Interp,
    first: &[u8],
    second: &[u8],
    pad: u8,
    operation: fn(u8, u8) -> u8,
) -> Result<Vec<u8>, Failure> {
    let (long, short) = if first.len() <= second.len() {
        (second, first)
    } else {
        (first, second)
    };
    let mut out = buffer(interp, long.len())?;
    out.extend_from_slice(long);
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = match short.get(index) {
            Some(other) => operation(*byte, *other),
            None => operation(*byte, pad),
        };
    }
    Ok(out)
}

/// The default pad of each bit operation, which is its own identity byte.
pub(crate) const BITAND_PAD: u8 = 0xff;
/// See [`BITAND_PAD`].
pub(crate) const BITOR_PAD: u8 = 0x00;

/// `BITAND(string1 [,string2] [,pad])`, whose default pad is `'ff'x`.
pub(crate) fn bitand(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    bit_operation(interp, name, args, |a, b| a & b, BITAND_PAD)
}

/// `BITOR(string1 [,string2] [,pad])`, whose default pad is `'00'x`.
pub(crate) fn bitor(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    bit_operation(interp, name, args, |a, b| a | b, BITOR_PAD)
}

/// `BITXOR(string1 [,string2] [,pad])`, whose default pad is `'00'x`.
pub(crate) fn bitxor(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    bit_operation(interp, name, args, |a, b| a ^ b, BITOR_PAD)
}

// ---- the transliterating four ----

/// `C2X(string)`: each byte as two upper-case hexadecimal digits.
pub(crate) fn c2x(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let string = required_render(interp, args, 1);
    let out = c2x_bytes(interp, string.text(interp))?;
    Ok(interp.text_built(out))
}

/// `C2X`'s answer once its argument is read, shared with `String~c2x`.
pub(crate) fn c2x_bytes(interp: &Interp, string: &[u8]) -> Result<Vec<u8>, Failure> {
    // Saturating rather than checked: a length that doubles past `usize` can
    // only be refused, and `buffer` is what refuses it.
    let mut out = buffer(interp, string.len().saturating_mul(2))?;
    for byte in string {
        out.push(HEX_DIGITS[usize::from(byte >> 4)]);
        out.push(HEX_DIGITS[usize::from(byte & 0x0f)]);
    }
    Ok(out)
}

/// `X2C(string)`: hexadecimal digits packed into bytes.
pub(crate) fn x2c(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let string = required_render(interp, args, 1);
    let bytes = string.text(interp);
    if let Some(inline) = x2c_inline_pair(bytes) {
        return Ok(inline);
    }
    let packed = x2c_bytes(bytes)?;
    Ok(interp.text_built(packed))
}

/// The two-digit case used in percent decoding; invalid or grouped input follows
/// x2c_bytes, preserving its exact fault order and diagnostics.
pub(crate) fn x2c_inline_pair(string: &[u8]) -> Option<ObjRef> {
    let [high, low] = *string else {
        return None;
    };
    let high = hex_value(high)?;
    let low = hex_value(low)?;
    Some(ObjRef::inline_byte((high << 4) | low))
}

/// `X2C`'s answer for the string `string` (`bif.x2c.*`), shared with `String~x2c`.
pub(crate) fn x2c_bytes(string: &[u8]) -> Result<Vec<u8>, Failure> {
    let count = argument_digit_count(string, Notation::Hex)?;
    let mut out = fresh_buffer(count.div_ceil(2))?;
    push_groups(&mut out, string, count, 2, 16, |value| value);
    Ok(out)
}

/// `X2B(string)`: four `0`/`1` bytes per hexadecimal digit, with no padding.
pub(crate) fn x2b(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let string = required_render(interp, args, 1);
    let out = x2b_bytes(interp, string.text(interp))?;
    Ok(interp.text_built(out))
}

/// `X2B`'s answer for the string `string` (`bif.x2b.*`), shared with `String~x2b`.
pub(crate) fn x2b_bytes(interp: &Interp, string: &[u8]) -> Result<Vec<u8>, Failure> {
    let count = argument_digit_count(string, Notation::Hex)?;
    let mut out = buffer(interp, count.saturating_mul(4))?;
    for value in digit_values(string) {
        out.extend_from_slice(&[8, 4, 2, 1].map(|bit| b'0' + u8::from(value & bit != 0)));
    }
    Ok(out)
}

/// `B2X(string)`: one hexadecimal digit per four bits, with the first group
/// padded up to four.
pub(crate) fn b2x(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let string = required_render(interp, args, 1);
    let out = b2x_bytes(interp, string.text(interp))?;
    Ok(interp.text_built(out))
}
/// RFC 2045's alphabet, which is the one with `+` and `/` rather than the
/// URL-safe pair: measured, `'-w=='~decodeBase64` is 93.962 and `'+w=='` is
/// not.
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The value `byte` stands for in [`BASE64`], or `None` if it stands for
/// nothing. `=` is not a digit and answers `None` here; only
/// [`decode_base64_into`] knows where it is allowed.
pub(crate) fn base64_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `String~encodeBase64`.
pub(crate) fn encode_base64_bytes(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    encode_base64_into(source, &mut out);
    out
}

/// How long [`encode_base64_bytes`]' answer for `length` bytes is.
pub(crate) fn encoded_base64_length(length: usize) -> usize {
    length.div_ceil(3) * 4
}

/// [`encode_base64_bytes`] appended to `out`, for a caller that reserved
/// [`encoded_base64_length`] bytes there already.
pub(crate) fn encode_base64_into(source: &[u8], out: &mut Vec<u8>) {
    out.reserve(encoded_base64_length(source.len()));
    for group in source.chunks(3) {
        let held = [
            group[0],
            group.get(1).copied().unwrap_or(0),
            group.get(2).copied().unwrap_or(0),
        ];
        out.push(BASE64[usize::from(held[0] >> 2)]);
        out.push(BASE64[usize::from(((held[0] & 0x03) << 4) | (held[1] >> 4))]);
        out.push(match group.len() {
            1 => b'=',
            _ => BASE64[usize::from(((held[1] & 0x0f) << 2) | (held[2] >> 6))],
        });
        out.push(match group.len() {
            3 => BASE64[usize::from(held[2] & 0x3f)],
            _ => b'=',
        });
    }
}

/// `String~decodeBase64`. `None` is
/// 93.962, which is the method's only refusal.
#[cfg(test)]
pub(crate) fn decode_base64_bytes(source: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    decode_base64_into(source, &mut out)?;
    Some(out)
}

/// The most bytes [`decode_base64_into`] appends for `length` bytes.
pub(crate) fn decoded_base64_room(length: usize) -> usize {
    length / 4 * 3
}

/// `String~decodeBase64` appended to `out`, for a caller that reserved
/// [`decoded_base64_room`] bytes there already. `None` is 93.962, which is the
/// method's only refusal.
pub(crate) fn decode_base64_into(source: &[u8], out: &mut Vec<u8>) -> Option<()> {
    if !source.len().is_multiple_of(4) {
        return None;
    }
    let quartets = source.len() / 4;
    out.reserve(decoded_base64_room(source.len()));
    for (index, group) in source.as_chunks::<4>().0.iter().enumerate() {
        let last = index + 1 == quartets;
        let mut accumulated: u32 = 0;
        let mut taken: usize = 0;
        for (position, &byte) in group.iter().enumerate() {
            let Some(value) = base64_digit(byte) else {
                if byte == b'=' && last && (position == 3 || (position == 2 && group[3] == b'=')) {
                    break;
                }
                return None;
            };
            accumulated = (accumulated << 6) | u32::from(value);
            taken += 1;
        }
        // Left-align what was taken into the low three bytes, so the digits
        // sit where they would had the quartet been full.
        accumulated <<= 6 * (4 - taken);
        let bytes = accumulated.to_be_bytes();
        let emitted = taken.saturating_sub(1);
        out.extend_from_slice(&bytes[1..1 + emitted]);
    }
    Some(())
}

/// `B2X`'s answer for the string `string` (`bif.b2x.*`), shared with `String~b2x`.
pub(crate) fn b2x_bytes(interp: &Interp, string: &[u8]) -> Result<Vec<u8>, Failure> {
    let count = argument_digit_count(string, Notation::Binary)?;
    let mut out = buffer(interp, count.div_ceil(4))?;
    push_groups(&mut out, string, count, 4, 2, |value| {
        HEX_DIGITS[usize::from(value)]
    });
    Ok(out)
}

// ---- the numeric four ----

/// The `NUMERIC DIGITS` in force at the call.
fn current_digits(interp: &Interp) -> u64 {
    interp.numeric_settings().digits()
}

/// The body `C2D` and `X2D` share.
fn x2d_c2d(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
    character: bool,
) -> Result<ObjRef, Failure> {
    let requested = whole_number(interp, name, args, 2)?;
    // The length's range check runs before anything looks at the string,
    // which is the one ordering a program can see: `x2d('ZZ',-1)` is the
    // length's 40.13 where `x2d('ZZ',4)` is the invalid-character 93.933. The
    // method form gets that ordering by reading its own length before it
    // calls the core below.
    let requested = match requested {
        Some(value) => Some(length_of(name, 2, value)?),
        None => None,
    };
    let (text, digits) = {
        let string = required_render(interp, args, 1);
        x2d_c2d_text(interp, string.text(interp), requested, character)?
    };
    Ok(interp.integer_text_cow(text, digits))
}

/// `C2D`'s answer for `string` and the length `requested` when `character` is set, and `X2D`'s
/// otherwise, shared with the methods of `String`: its digits, with a minus sign before a negative
/// one, and the `NUMERIC DIGITS` in force.
pub(crate) fn x2d_c2d_text(
    interp: &Interp,
    string: &[u8],
    requested: Option<usize>,
    character: bool,
) -> Result<(Cow<'static, [u8]>, u64), Failure> {
    let digits = current_digits(interp);
    // bif.x2d.n.zero: the digits aren't even looked at.
    if requested == Some(0) {
        return Ok((Cow::Borrowed(b"0"), digits));
    }
    let wanted = requested.unwrap_or(usize::MAX);
    let (mut number, unit) = if character {
        let count = string.len().min(wanted);
        let units = string.iter().rev().take(wanted).copied();
        let unit = Unit::Character;
        (Natural::from_units(units, count, unit)?, unit)
    } else {
        let count = argument_digit_count(string, Notation::Hex)?.min(wanted);
        let units = digit_values(string).rev().take(wanted);
        let unit = Unit::Digit;
        (Natural::from_units(units, count, unit)?, unit)
    };
    // bif.index.conv.signed.read. A string with fewer units than the length has a 0 on its left.
    let negative = requested.is_some_and(|length| unit.is_high(number.unit(length - 1, unit)));
    let mut out = interp.take_result_buffer();
    if negative {
        number.complement();
        number.truncate(wanted, unit);
        out.push(b'-');
    }
    if !number.write_decimal(digits, &mut out)? {
        return Err(if character {
            Raised::c2d_result_too_large(digits).into()
        } else {
            Raised::x2d_result_too_large(digits).into()
        });
    }
    Ok((Cow::Owned(out), digits))
}

/// `C2D(string [,n])`: the argument's bytes read as a binary integer.
pub(crate) fn c2d(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    x2d_c2d(interp, name, args, true)
}

/// `X2D(string [,n])`: the argument's hexadecimal digits read as an integer.
pub(crate) fn x2d(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    x2d_c2d(interp, name, args, false)
}

/// The body `D2X` and `D2C` share.
fn d2x_d2c(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
    character: bool,
) -> Result<ObjRef, Failure> {
    let subject = arg(args, 1).expect("check_arity admitted this required argument");
    let numeric = interp.to_number(subject).is_ok();
    let text = interp.to_text(subject).into_owned();
    // **The length's type check runs here and its range check inside**, which
    // is the ordering `the_call_layer_is_checked_before_the_operation_layer`
    // pins: measured, `d2x('x','abc')` is the length's 40.12 while
    // `d2x('x',-1)` is the value's 93.928. The method form has neither half
    // out here -- for it the value beats the length outright.
    let raw = whole_number(interp, name, args, 2)?;
    d2x_d2c_over(interp, &text, numeric, character, move |_| match raw {
        Some(length) => Ok(Some(length_of(name, 2, length)?)),
        None => Ok(None),
    })
}

/// The number `text` as a sign, set for a minus, and a magnitude, where it is a whole number that
/// D2C and D2X take at `digits` digits (`bif.index.conv.decimal`). `text` is a number, or the
/// answer is `None`.
///
/// The rule leaves open a number with more digits than that and a fraction. Here the digits past
/// `digits` are rounded away, and the number is taken where that leaves a whole one and rounds
/// nothing up.
fn whole_number_written(text: &[u8], digits: u64) -> Result<Option<(bool, Natural)>, Failure> {
    let text = text.trim_ascii();
    let (negative, unsigned) = match text.split_first() {
        Some((b'-', rest)) => (true, rest.trim_ascii_start()),
        Some((b'+', rest)) => (false, rest.trim_ascii_start()),
        _ => (false, text),
    };
    let mut parts = unsigned.splitn(2, |byte| matches!(byte, b'E' | b'e'));
    let mantissa = parts.next().unwrap_or_default();
    let figures = || {
        mantissa
            .iter()
            .filter(|byte| byte.is_ascii_digit())
            .map(|byte| byte - b'0')
            .skip_while(|figure| *figure == 0)
    };
    let count = figures().count();
    if count == 0 {
        return Ok(Some((false, Natural::from_decimal(figures(), 0)?)));
    }
    let exponent = match parts.next() {
        Some(written) => str::from_utf8(written)
            .ok()
            .and_then(|text| text.parse().ok()),
        None => Some(0),
    };
    let decimals = mantissa
        .iter()
        .position(|byte| *byte == b'.')
        .map_or(0, |point| mantissa.len() - point - 1);
    // How many digits the number has before the point. Without one it is below 1.
    let whole = exponent
        .map(|exponent: i64| {
            i128::cast_from(count) - i128::cast_from(decimals) + i128::from(exponent)
        })
        .and_then(|whole| usize::try_from(whole).ok())
        .filter(|whole| (1..=digits).contains(&u64::cast_from(*whole)));
    let Some(whole) = whole else {
        return Ok(None);
    };
    let decimals_vanish = figures()
        .enumerate()
        .skip(whole)
        .map(|(before, figure)| (u64::cast_from(before), figure))
        .take_while(|(before, _)| *before <= digits)
        .all(|(before, figure)| figure == 0 || (before == digits && figure < 5));
    if !decimals_vanish {
        return Ok(None);
    }
    let written = figures().chain(std::iter::repeat(0));
    Ok(Some((negative, Natural::from_decimal(written, whole)?)))
}

/// `D2C`'s answer when `character` is set, and `D2X`'s otherwise, for the value that `text` writes,
/// shared with the methods of `String`. `numeric` says whether `text` is a number, and `length`
/// gives the length that the call asked for, or the error of one it can't be.
pub(crate) fn d2x_d2c_over(
    interp: &mut Interp,
    text: &[u8],
    numeric: bool,
    character: bool,
    length: impl FnOnce(&mut Interp) -> Result<Option<usize>, Failure>,
) -> Result<ObjRef, Failure> {
    let not_whole = || {
        Failure::from(if character {
            Raised::d2c_value_not_whole(text)
        } else {
            Raised::d2x_value_not_whole(text)
        })
    };
    if !numeric {
        return Err(not_whole());
    }
    let length = length(interp)?;
    let (negative, mut number) =
        whole_number_written(text, current_digits(interp))?.ok_or_else(not_whole)?;
    let unit = if character {
        Unit::Character
    } else {
        Unit::Digit
    };
    let length = match length {
        Some(length) => length,
        None if negative => return Err(Raised::length_required_for_negative().into()),
        None => number.unit_count(unit).max(1),
    };
    // bif.index.conv.signed.write: the units left of the ones that the number has room for are
    // its sign.
    let sign = if negative { unit.highest() } else { 0 };
    if negative {
        number.complement();
    }
    let written = |value: u8| {
        if character {
            value
        } else {
            HEX_DIGITS[usize::from(value)]
        }
    };
    let held = length.min(number.capacity(unit));
    let mut out = buffer(interp, length)?;
    out.resize(length - held, written(sign));
    out.extend(
        (0..held)
            .rev()
            .map(|after| written(number.unit(after, unit))),
    );
    Ok(interp.text_built(out))
}

/// `D2X(number [,n])`: a whole number as hexadecimal digits.
pub(crate) fn d2x(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    d2x_d2c(interp, name, args, false)
}

/// `D2C(number [,n])`: a whole number as bytes.
pub(crate) fn d2c(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    d2x_d2c(interp, name, args, true)
}

// ---- XRANGE ----

/// The twelve POSIX character classes `XRANGE` names, in the byte order they
/// are returned.
const CHARACTER_CLASSES: &[(&[u8], &[u8])] = &[
    (
        b"alnum",
        b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
    ),
    (
        b"alpha",
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
    ),
    (b"blank", b"\t "),
    (
        b"cntrl",
        &[
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b,
            0x1c, 0x1d, 0x1e, 0x1f, 0x7f,
        ],
    ),
    (b"digit", b"0123456789"),
    (
        b"graph",
        b"!\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~",
    ),
    (b"lower", b"abcdefghijklmnopqrstuvwxyz"),
    (
        b"print",
        b" !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~",
    ),
    (b"punct", b"!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~"),
    (b"space", b"\t\n\x0b\x0c\r "),
    (b"upper", b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
    (b"xdigit", b"0123456789ABCDEFabcdef"),
];

/// The table `name` selects, matched without regard to case.
fn character_class(name: &[u8]) -> Option<&'static [u8]> {
    CHARACTER_CLASSES
        .iter()
        .find(|(class, _)| class.eq_ignore_ascii_case(name))
        .map(|(_, table)| *table)
}

/// Every character, in the order of the codes.
const CHARACTERS: [u8; 256] = {
    let mut characters = [0; 256];
    let mut code = 0u8;
    let mut at = 0;
    while at < characters.len() {
        characters[at] = code;
        code = code.wrapping_add(1);
        at += 1;
    }
    characters
};

/// Appends `selection` to the answer `out`, or raises 5.0 where that gets too long.
fn push_selection(interp: &Interp, out: &mut Vec<u8>, selection: &[u8]) -> Result<(), Failure> {
    interp.admit_bytes(out.len().saturating_add(selection.len()))?;
    out.try_reserve(selection.len())
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    out.extend_from_slice(selection);
    Ok(())
}

/// Appends the characters from `start` to `end`, by way of the last code and the first where
/// `start` is the higher one (`bif.xrange.range`, `bif.xrange.wrap`).
fn push_range(interp: &Interp, out: &mut Vec<u8>, start: u8, end: u8) -> Result<(), Failure> {
    let (start, end) = (usize::from(start), usize::from(end));
    if start <= end {
        push_selection(interp, out, &CHARACTERS[start..=end])
    } else {
        push_selection(interp, out, &CHARACTERS[start..])?;
        push_selection(interp, out, &CHARACTERS[..=end])
    }
}

/// `XRANGE([start] [,end] ...)` (`bif.xrange.*`): ranges and character classes, one after the other.
pub(crate) fn xrange(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let mut out = interp.take_result_buffer();
    // bif.xrange.default
    if args.len() == 0 {
        push_range(interp, &mut out, 0x00, 0xff)?;
    }
    let mut position = 1;
    while position <= args.len() {
        let start = match optional_string(interp, args, position) {
            None => 0x00,
            Some(text) => match text[..] {
                [start] => start,
                _ => {
                    let class = character_class(&text).ok_or_else(|| {
                        Raised::argument_not_a_pad_or_class_name(name, position, &text)
                    })?;
                    push_selection(interp, &mut out, class)?;
                    position += 1;
                    continue;
                }
            },
        };
        let end = match optional_string(interp, args, position + 1) {
            None => 0xff,
            Some(text) => match text[..] {
                [end] => end,
                _ => return Err(Raised::argument_not_a_pad(name, position + 1, &text).into()),
            },
        };
        push_range(interp, &mut out, start, end)?;
        position += 2;
    }
    Ok(interp.text_built(out))
}

#[cfg(test)]
mod number_tests;

#[cfg(test)]
mod tests;

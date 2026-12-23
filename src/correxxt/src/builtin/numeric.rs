//! The numeric builtins: `ABS`, `FORMAT`, `MAX`, `MIN`, `RANDOM`, `SIGN` and
//! `TRUNC`.
//! ```text
//! max('a',1,3)   40.11    names MAX, argument 1 and the value a.
//! max(1,'a',3)   40.11    names MAX, argument 2 and the value a.
//! max(1,2,'a')   40.11    names MAX, argument 3 and the value a.
//! ```
//! ```rexx
//! numeric digits 5 ; x = max(123456789,1) ; numeric digits 12 ; say x
//!   -> 1.2346E+8, not 123456789
//! numeric form engineering ; x = max(1e10,1) ; numeric form scientific ; say x
//!   -> 10E+9, not 1E+10
//! numeric digits 3 ; x = format(1.23456,,4) ; numeric digits 9 ; say x
//!   -> 1.2300, which is text and could not have moved
//! ```

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;
use correxxt_num::{CompareOp, DivOp, Form, Number, compare_decoded};

use super::{Args, arg, fresh_buffer, required_string, whole_number};
use crate::Interp;
use crate::error::{Failure, Raised};

/// The `NUMERIC` settings this family reads, fetched once per call.
struct Numeric {
    digits: u64,
    fuzz: u64,
    form: Form,
}

fn current(interp: &Interp) -> Numeric {
    let settings = &interp.activation().settings;
    Numeric {
        digits: settings.digits(),
        fuzz: settings.fuzz(),
        form: settings.form(),
    }
}

/// Argument 1 as a number, or the builtin's own 40.11
/// (`r[conv.method.number]`). The
/// builtins round it without LOSTDIGITS, as ooTest's `base/keyword/LOSTDIGITS
/// TESTBIFS` reads rexxref.
fn target_number(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<Number, Failure> {
    let value = arg(args, 1).expect("check_arity admitted the required first argument");
    match interp.to_number(value) {
        Ok(number) => Ok(number),
        Err(_) => {
            let found = required_string(interp, args, 1);
            Err(Raised::argument_not_a_number(name, 1, &found).into())
        }
    }
}

/// The range half of an optional non-negative argument, after
/// [`super::whole_number`] has already done the type half: the builtin's own
/// 40.13 naming the argument's `position` in the call.
fn non_negative(name: &[u8], value: Option<i64>, position: usize) -> Result<Option<i64>, Failure> {
    match value {
        Some(value) if value < 0 => Err(Raised::argument_not_non_negative_call(
            name,
            position,
            value.to_string().as_bytes(),
        )
        .into()),
        other => Ok(other),
    }
}

/// A width the result is padded out to, as the `u32` `correxxt-num` takes, having
/// first asked the allocator for it. A width past `heap_limit` raises 5.0
/// (r[env.invocation.heap-limit.raise]).
fn padding_width(heap_limit: Option<usize>, value: i64) -> Result<u32, Failure> {
    let width = u32::try_from(value).map_err(|_| Failure::from(Raised::system_resources()))?;
    crate::admit_within(heap_limit, usize::cast_from(width))?;
    fresh_buffer(usize::cast_from(width))?;
    Ok(width)
}

// ---- ABS and SIGN ----

/// `ABS(number)`.
pub(crate) fn abs(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let value = target_number(interp, name, args)?;
    abs_of(interp, &value)
}

/// [`abs`]'s answer once its target is a `Number`, shared with `String~abs`
/// the way [`sign_of`] is shared with `String~sign`.
pub(crate) fn abs_of(interp: &mut Interp, value: &Number) -> Result<ObjRef, Failure> {
    let Numeric { digits, form, .. } = current(interp);
    let rounded = rounded_target(value.abs(), digits)?;
    Ok(interp.number(rounded, saturate(digits), form))
}

/// The value rounded to DIGITS, or the 42.901 that arithmetic raises when
/// the rounding carries its exponent past the limit.
fn rounded_target(value: Number, digits: u64) -> Result<Number, Failure> {
    value
        .into_round_checked(digits)
        .map_err(|error| Failure::from(Raised::from(error)))
}

/// The `NUMERIC DIGITS` in force, for a caller that needs it to ask a
/// question of a `Number` rather than to compute one.
pub(crate) fn digits_setting(interp: &Interp) -> u64 {
    current(interp).digits
}

/// `String~FLOOR`, `~CEILING` and `~ROUND`, which differ only in `take`.
pub(crate) fn integer_of(
    interp: &mut Interp,
    value: &Number,
    take: fn(&Number, u64) -> String,
) -> ObjRef {
    let Numeric { digits, .. } = current(interp);
    interp.integer_text(take(value, digits).into_bytes(), digits)
}

/// `String~MODULO`'s answer once its target and divisor are both in hand:
/// the `//` remainder, with the divisor added back when that came out
/// negative.
pub(crate) fn modulo_over(
    interp: &mut Interp,
    value: &Number,
    divisor: &Number,
) -> Result<ObjRef, Failure> {
    let Numeric { digits, form, .. } = current(interp);
    let remainder = value
        .div(divisor, digits, DivOp::Remainder)
        .map_err(Raised::from)?;
    let answer = if remainder.signum() < 0 {
        remainder.add(divisor, digits).map_err(Raised::from)?
    } else {
        remainder
    };
    Ok(interp.number(answer, saturate(digits), form))
}

/// `SIGN(number)`.
pub(crate) fn sign(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let value = target_number(interp, name, args)?;
    sign_of(interp, &value)
}

/// [`sign`]'s answer once its target is a `Number`, shared with `String~sign`
/// so the builtin and the method cannot come to disagree.
pub(crate) fn sign_of(interp: &mut Interp, value: &Number) -> Result<ObjRef, Failure> {
    let Numeric { digits, form, .. } = current(interp);
    let rounded = rounded_target(value.clone(), digits)?;
    let answer = Number::parse(&rounded.signum().to_string()).expect("-1, 0 and 1 are all numbers");
    Ok(interp.number(answer, saturate(digits), form))
}

// ---- TRUNC and FORMAT ----

/// `TRUNC(number, decimals)`.
/// ```text
/// trunc('AB.CD','V')   40.12   names TRUNC, argument 2 and the value V.
/// trunc('AB.CD',-1)    40.11   names TRUNC, argument 1 and the value AB.CD.
/// trunc(1.5,-1)        40.13   names TRUNC, argument 2 and the value -1.
/// ```
pub(crate) fn trunc(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let places = whole_number(interp, name, args, 2)?;
    let value = target_number(interp, name, args)?;
    trunc_of(interp, &value, non_negative(name, places, 2)?)
}

/// [`trunc`]'s answer once its target and its places are in hand, shared with
/// `String~trunc`.
pub(crate) fn trunc_of(
    interp: &mut Interp,
    value: &Number,
    places: Option<i64>,
) -> Result<ObjRef, Failure> {
    let Numeric { digits, .. } = current(interp);
    let value = rounded_target(value.clone(), digits)?;
    let places = padding_width(interp.heap_limit, places.unwrap_or(0))?;
    Ok(interp.integer_text(value.trunc(digits, places).into_bytes(), digits))
}

/// `FORMAT(number, before, after, expp, expt)`.
pub(crate) fn format(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let before = whole_number(interp, name, args, 2)?;
    let after = whole_number(interp, name, args, 3)?;
    let expp = whole_number(interp, name, args, 4)?;
    let expt = whole_number(interp, name, args, 5)?;
    // **A short number laid out plainly, without a `Number` built**: no
    // exponent arguments, a target whose digits fit a `Scaled`, and a
    // result that is plain and short. The target converted, the widths'
    // range checks are the next and last things that can fail.
    if expp.is_none()
        && expt.is_none()
        && let Some(scaled) = interp
            .scaled_operand(arg(args, 1).expect("check_arity admitted the required first argument"))
    {
        let before = non_negative(name, before, 2)?;
        let after = non_negative(name, after, 3)?;
        let mut out = [0u8; 48];
        let width = |value: Option<i64>| value.map(u32::try_from).transpose().ok();
        if let (Some(before), Some(after)) = (width(before), width(after))
            && let Some(written) =
                scaled.format_plain(current(interp).digits, before, after, &mut out)
        {
            return Ok(interp.text(&out[..written]));
        }
    }
    let value = target_number(interp, name, args)?;

    format_over(
        interp,
        &value,
        arg(args, 1).expect("check_arity admitted the required first argument"),
        non_negative(name, before, 2)?,
        non_negative(name, after, 3)?,
        non_negative(name, expp, 4)?,
        non_negative(name, expt, 5)?,
    )
}

/// [`format()`]'s answer once its target and its four widths are in hand, shared
/// with `String~format`. A width too narrow reports `given`, the string the
/// target was converted from, not the number as rounded or reframed.
pub(crate) fn format_over(
    interp: &mut Interp,
    value: &Number,
    given: ObjRef,
    before: Option<i64>,
    after: Option<i64>,
    expp: Option<i64>,
    expt: Option<i64>,
) -> Result<ObjRef, Failure> {
    let Numeric { digits, form, .. } = current(interp);
    let value = &rounded_target(value.clone(), digits)?;
    // `before` and `after` are always materialised -- the interpreter's
    // leading spaces and trailing decimal zeros are computed on every path
    // -- so both are reserved from the allocator before anything is built.
    let heap_limit = interp.heap_limit;
    let before = before
        .map(|width| padding_width(heap_limit, width))
        .transpose()?;
    let after = after
        .map(|width| padding_width(heap_limit, width))
        .transpose()?;

    // `expt` is a *threshold* and never occupies a byte, so a value past
    // `u32::MAX` saturates there rather than being refused: every exponent it
    // is compared against is bounded by `MAX_EXPONENT` (999,999,999), so
    // `u32::MAX` and nine quintillion decide every comparison identically.
    // Measured, `format(1,,,,999999999999999999)` is `1`.
    let expt = expt.map(|value| u32::try_from(value).unwrap_or(u32::MAX));

    // `expp` is the one width the interpreter does not always write: it pads an
    // exponent, and there is not always an exponent. So it is reserved only once
    // `correxxt-num` says the field will be written, which is the same line
    // `format` draws: at the identical width, `format(1,,,3000000000)` is `1` at
    // rc 0 while `format(1,,,3000000000,0)` is error 5 at
    // rc 251.
    let displayed = value
        .format_exponent(
            digits,
            form,
            after,
            expp.map(|width| u32::try_from(width).unwrap_or(u32::MAX)),
            expt,
        )
        .is_some();
    let expp = match expp {
        None => None,
        // Not a width at all: zero is the sentinel that suppresses
        // exponential form, and it has to survive to `correxxt-num`.
        Some(0) => Some(0),
        Some(width) if displayed => Some(padding_width(heap_limit, width)?),
        // A width that is never written changes nothing about the result, so
        // it is dropped rather than narrowed. `correxxt-num` reads `expp` only
        // through that zero test and through the exponential branch, and
        // `format_exponent` has just said the second is not taken.
        Some(_) => None,
    };

    match value.format_with(digits, form, before, after, expp, expt) {
        Ok(text) => Ok(interp.text_built(text.into_bytes())),
        Err(error) => {
            let given = interp.to_text(given).to_vec();
            Err(Raised::format_oversize(error, &given).into())
        }
    }
}

// ---- MAX and MIN ----

/// Which end of the range [`max_min`] is looking for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Extreme {
    Max,
    Min,
}

impl Extreme {
    /// The comparison that makes a candidate the new answer, which honours
    /// `FUZZ`.
    fn op(self) -> CompareOp {
        match self {
            Extreme::Max => CompareOp::Greater,
            Extreme::Min => CompareOp::Less,
        }
    }
}

/// `MAX(number, ...)`.
pub(crate) fn max(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    max_min(interp, name, args, Extreme::Max)
}

/// `MIN(number, ...)`.
pub(crate) fn min(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    max_min(interp, name, args, Extreme::Min)
}

/// The body both of them share.
fn max_min(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
    want: Extreme,
) -> Result<ObjRef, Failure> {
    let rest = args.values_from(2);
    let best = target_number(interp, name, args)?;
    let best_text = required_string(interp, args, 1);
    let objects: Vec<Option<ObjRef>> = (0..rest.len()).map(|i| args.object(i + 2)).collect();
    max_min_over(interp, name, &best, best_text, rest, &objects, want, false)
}

/// `MAX`'s and `MIN`'s answer, shared with `String~max` and `String~min`.
/// Every number is rounded to DIGITS, 42.901 where that takes it past the range,
/// and the comparisons honour FUZZ (bif.index.num.pick). The target never raises
/// LOSTDIGITS; an argument wider than DIGITS does, and so does each comparison
/// under FUZZ, unless every value is written as a whole number and the target
/// fits DIGITS (Deviation 44). An omitted argument is 40.5 for the function and
/// 93.903 for the message, numbered by its position in the call.
#[allow(
    clippy::too_many_arguments,
    reason = "the two callers differ in each of them"
)]
pub(crate) fn max_min_over(
    interp: &mut Interp,
    name: &'static [u8],
    target: &Number,
    target_text: Vec<u8>,
    rest: &[Option<ObjRef>],
    objects: &[Option<ObjRef>],
    want: Extreme,
    message: bool,
) -> Result<ObjRef, Failure> {
    let Numeric { digits, fuzz, form } = current(interp);
    let mut best = rounded_target(target.clone(), digits)?;
    let (converted, quiet) = extreme_arguments(interp, &target_text, rest, digits)?;
    let rest = converted.as_ref();
    let mut best_text = target_text;
    for (index, slot) in rest.iter().enumerate() {
        let Some(candidate) = slot else {
            return Err(if message {
                Raised::missing_method_argument(index + 1)
            } else {
                Raised::missing_argument(name, index + 2)
            }
            .into());
        };
        let candidate = interp.required_string_value(*candidate)?;
        interp.roots.activity_mut().push_temp(candidate);
        let found = interp.to_text(candidate).into_owned();
        let Some(number) = interp.to_number(candidate).ok() else {
            // The object rather than the conversion, which is every
            // argument message's rule -- `whole_number`'s own doc has the
            // measurement behind it.
            let named = match objects.get(index).copied().flatten() {
                Some(object) => interp.error_name_text(object)?,
                None => found,
            };
            return Err(if message {
                Raised::method_argument_not_a_number(index + 1, &named)
            } else {
                Raised::argument_not_a_number(name, index + 2, &named)
            }
            .into());
        };
        // The description is the number unrounded, rendered at DIGITS: `'
        // 4444444444 '` names `4444444444` and `44444444440E-1` names
        // `4.4444444440E+9`.
        if !quiet {
            interp.lostdigits_check_with(&number, |_| {
                number.render_unrounded(digits, form).into_bytes()
            })?;
        }
        let number = rounded_target(number, digits)?;
        if !quiet {
            interp.lostdigits_check_fuzz(
                &number,
                |_| number.render_unrounded(digits, form).into_bytes(),
                &best,
                |_| best.render_unrounded(digits, form).into_bytes(),
                fuzz,
            )?;
        }
        let takes_over = compare_decoded(
            &found,
            Some(&number),
            &best_text,
            Some(&best),
            digits,
            fuzz,
            want.op(),
        )
        .map_err(|error| Failure::from(Raised::from(error)))?;
        if takes_over {
            best = number;
            best_text = found;
        }
    }
    Ok(interp.number(best, saturate(digits), form))
}

/// The arguments and their whole-number quietness, retaining ordinary values in place.
fn extreme_arguments<'a>(
    interp: &mut Interp,
    target: &[u8],
    rest: &'a [Option<ObjRef>],
    digits: u64,
) -> Result<(std::borrow::Cow<'a, [Option<ObjRef>]>, bool), Failure> {
    let width =
        u32::try_from(digits.min(u64::cast_from(WRITTEN_WHOLE_DIGITS))).expect("at most eighteen");
    if !whole_written(target).is_some_and(|value| value.unsigned_abs() < 10u64.pow(width)) {
        return Ok((std::borrow::Cow::Borrowed(rest), false));
    }
    for slot in rest {
        let Some(value) = slot else {
            return Ok((std::borrow::Cow::Borrowed(rest), false));
        };
        if needs_string(interp, *value) {
            let converted = convert_extreme_arguments(interp, rest)?;
            let quiet = written_whole(interp, target, &converted, digits);
            return Ok((converted, quiet));
        }
        if whole_written(&interp.to_text(*value)).is_none() {
            return Ok((std::borrow::Cow::Borrowed(rest), false));
        }
    }
    Ok((std::borrow::Cow::Borrowed(rest), true))
}

/// Whether a value needs the required-string protocol before numeric parsing.
fn needs_string(interp: &Interp, value: ObjRef) -> bool {
    match value.decode() {
        correxxt_core::Decoded::SmallInt(_) | correxxt_core::Decoded::Text(_) => false,
        _ => !matches!(
            interp.heap.get(value).map(|object| &object.body),
            Some(correxxt_core::Body::Text { .. } | correxxt_core::Body::Num { .. })
        ),
    }
}

/// Converts the prefix needed to decide whole-number quietness, stopping when quietness is impossible.
#[cold]
fn convert_extreme_arguments<'a>(
    interp: &mut Interp,
    rest: &'a [Option<ObjRef>],
) -> Result<std::borrow::Cow<'a, [Option<ObjRef>]>, Failure> {
    let mut converted = std::borrow::Cow::Borrowed(rest);
    for (at, slot) in rest.iter().enumerate() {
        let Some(value) = slot else { break };
        let text = interp.required_string_value(*value)?;
        interp.roots.activity_mut().push_temp(text);
        if text != *value {
            converted.to_mut()[at] = Some(text);
        }
        if whole_written(&interp.to_text(text)).is_none() {
            break;
        }
    }
    Ok(converted)
}

/// The widest a whole number can be written and still count as one here.
const WRITTEN_WHOLE_DIGITS: usize = 18;

/// The value written as a whole number: an optional minus, then at most
/// [`WRITTEN_WHOLE_DIGITS`] digits with no leading zero.
fn whole_written(text: &[u8]) -> Option<i64> {
    let digits = text.strip_prefix(b"-").unwrap_or(text);
    if digits.is_empty() || digits.len() > WRITTEN_WHOLE_DIGITS {
        return None;
    }
    if !digits.iter().all(u8::is_ascii_digit) || (digits[0] == b'0' && digits.len() > 1) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// Whether `MAX`/`MIN` stay quiet on LOSTDIGITS (Deviation 44): the target is
/// written as a whole number that fits `digits`, and so is every argument.
fn written_whole(interp: &mut Interp, target: &[u8], rest: &[Option<ObjRef>], digits: u64) -> bool {
    let width =
        u32::try_from(digits.min(u64::cast_from(WRITTEN_WHOLE_DIGITS))).expect("at most eighteen");
    whole_written(target).is_some_and(|value| value.unsigned_abs() < 10u64.pow(width))
        && rest
            .iter()
            .all(|slot| slot.is_some_and(|arg| whole_written(&interp.to_text(arg)).is_some()))
}

// ---- RANDOM ----

const RANDOM_FACTOR: u64 = 25_214_903_917;
const RANDOM_ADDER: u64 = 11;

/// `DefaultRandomMin`/`DefaultRandomMax`/`MaxRandomRange`.
const DEFAULT_MIN: i64 = 0;
const DEFAULT_MAX: i64 = 999;
const MAX_RANGE: i64 = 999_999_999;

/// `RANDOMIZE`, wrapping because the multiplication is on `uint64_t`.
fn randomize(seed: u64) -> u64 {
    seed.wrapping_mul(RANDOM_FACTOR).wrapping_add(RANDOM_ADDER)
}

/// `RANDOM(minimum, maximum, seed)`.
pub(crate) fn random(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let minimum = whole_number(interp, name, args, 1)?;
    let maximum = whole_number(interp, name, args, 2)?;
    let seed = whole_number(interp, name, args, 3)?;

    // The seed is validated and *applied* before the range is looked at, which
    // is done first. A call that then fails its range check has still moved the
    // stream on.
    if let Some(seed) = seed
        && seed < 0
    {
        let found = seed.to_string();
        return Err(Raised::argument_not_non_negative_call(name, 3, found.as_bytes()).into());
    }
    let scrambled = next_seed(interp, seed);

    // `RANDOM`'s three arguments do not mean the same thing in every
    // combination, and the seed is what decides: with no maximum and no
    // seed, a lone argument is the *maximum*, but with a seed it is the
    // minimum. Measured, `random(0)` is always `0` while `random(1,,2)` --
    // the same lone argument with a seed behind it -- answered `313`, which
    // is above it.
    let (mut low, high) = match (minimum, maximum, seed) {
        (Some(low), None, None) => (DEFAULT_MIN, low),
        (Some(low), None, Some(_)) => (low, DEFAULT_MAX),
        (Some(low), Some(high), _) => (low, high),
        (None, Some(high), _) => (DEFAULT_MIN, high),
        (None, None, _) => (DEFAULT_MIN, DEFAULT_MAX),
    };

    // An argument the call omitted substitutes as the null string, because no
    // object is passed: `random(-1)` reports `argument 1 ("-1")` and `argument
    // 2 ("")`.
    let written = |value: Option<i64>| value.map_or(Vec::new(), |v| v.to_string().into_bytes());
    if high < low {
        return Err(Raised::random_bounds_reversed(&written(minimum), &written(maximum)).into());
    }
    if high - low > MAX_RANGE {
        return Err(Raised::random_range_too_wide(&written(minimum), &written(maximum)).into());
    }

    if low != high {
        let spread = u64::try_from(high - low + 1).expect("the range check bounded this");
        low += i64::try_from(reverse_bits(scrambled) % spread).expect("a value below the spread");
    }
    // **Text, not a number.** the minimum is answered as an integer object,
    // whose spelling is its own decimal digits and is never re-rendered under a
    // later `DIGITS` or `FORM`. So `numeric digits 3 ; say random(12345,12345)`
    // is `12345`, where a value carrying the D15 pair would render `1.23E+4` --
    // and `say random(12345,12345) + 0` at the same setting *is* `1.23E+4`,
    // because that is the addition's own result rather than this one.
    Ok(interp.text_built(low.to_string().into_bytes()))
}

/// Install a supplied seed, then advance the
/// stream once and answer the new state.
/// The state is the nearest top-level activation's, seeded on its first
/// unseeded draw from the activity's generator.
fn next_seed(interp: &mut Interp, seed: Option<i64>) -> u64 {
    let held = match seed {
        // "flipping all of the bits gives us a better spread", then thirteen
        // scrambles, then the unconditional fourteenth below.
        Some(seed) => {
            let mut state = !seed.cast_unsigned();
            for _ in 0..13 {
                state = randomize(state);
            }
            Some(state)
        }
        None => interp
            .top_level_activation_mut()
            .and_then(|activation| activation.cold.as_deref()?.random_seed),
    };
    let state = randomize(held.unwrap_or_else(|| activation_seed(interp)));
    if let Some(activation) = interp.top_level_activation_mut() {
        activation.cold_mut().random_seed = Some(state);
    }
    state
}

/// A new activation's seed, advancing the
/// activity's generator once. A splitmix64 step, so successive activations'
/// streams are not shifted copies of one another.
fn activation_seed(interp: &mut Interp) -> u64 {
    if interp.activity.random_source.is_none() {
        interp.activity.random_source = Some(initial_seed(interp));
    }
    let source = interp
        .activity
        .random_source
        .as_mut()
        .expect("the generator was seeded above");
    *source = source.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut mixed = *source;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

/// The generator's starting state: the random stream's draw in the
/// simulation mode, else the clock's nanoseconds and the process id.
fn initial_seed(interp: &mut Interp) -> u64 {
    if let Some(seed) = interp.sim_random_seed() {
        return seed;
    }
    let nanos = interp
        .wall_now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    u64::from(nanos) << 32 ^ u64::from(std::process::id())
}

/// The bit reversal done before taking the modulus: the seed's bits, most
/// significant first.
fn reverse_bits(seed: u64) -> u64 {
    let mut work = 0u64;
    let mut seed = seed;
    for _ in 0..u64::BITS {
        work = (work << 1) | (seed & 1);
        seed >>= 1;
    }
    work
}

/// The `DIGITS` in force, narrowed the way every other value-producing site
/// narrows it (`eval::saturate_digits`).
fn saturate(digits: u64) -> u32 {
    crate::eval::saturate_digits(digits)
}

#[cfg(test)]
mod tests;

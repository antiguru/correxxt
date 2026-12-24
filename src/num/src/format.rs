//! `NUMERIC FORM ENGINEERING`, and the `FORMAT`/`TRUNC` builtins.

use crate::{Digits, Form, Number, signed_count, signed_len};
use correxxt_cast::CastFrom;
use std::borrow::Cow;
use std::fmt::Write;

/// What `FORMAT` and `TRUNC` can fail with: a width that was too narrow, by
/// which argument gave it, or a result there is no room for. The first two are
/// error 93, and the number each reports is the operand as the caller was given
/// it, which only the caller has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormatError {
    /// `before` is too narrow for the integer part produced (which, in
    /// exponential form, means the mantissa's integer digits). Error 93.942.
    BeforeOversize { before: u32 },
    /// `expp` is too narrow to hold the exponent's digits. Error 93.941.
    ExponentOversize { width: u32 },
    /// The result is longer than a string can be, or its storage could not be
    /// had. Error 5, no substitution.
    SystemResources,
}

impl FormatError {
    pub fn code(self) -> u16 {
        self.sub_code().0
    }

    /// The `(major, sub)` pair of this failure.
    pub fn sub_code(self) -> (u16, u16) {
        match self {
            FormatError::BeforeOversize { .. } => (93, 942),
            FormatError::ExponentOversize { .. } => (93, 941),
            FormatError::SystemResources => (5, 0),
        }
    }

    /// The width that was too narrow, or `None` where the result had no room.
    pub fn width(self) -> Option<u32> {
        match self {
            FormatError::BeforeOversize { before: width }
            | FormatError::ExponentOversize { width } => Some(width),
            FormatError::SystemResources => None,
        }
    }

    /// The substitution values, `given` being the operand's string value as the
    /// caller received it.
    pub fn additional(self, given: &str) -> Vec<String> {
        match self.width() {
            Some(width) => vec![given.to_owned(), width.to_string()],
            None => Vec::new(),
        }
    }

    /// The message text, from the generated table.
    pub fn message(self, given: &str) -> String {
        let subs = self.additional(given);
        let refs: Vec<&str> = subs.iter().map(String::as_str).collect();
        let (code, sub) = self.sub_code();
        crate::error_text(code, sub, &refs)
    }
}

impl Number {
    /// Renders the number as `FORMAT` does with every option omitted, honouring
    /// `NUMERIC FORM`.
    pub fn format_form(&self, digits: u64, form: Form) -> String {
        self.format_with(digits, form, None, None, None, None)
            .expect("no `before`/`expp` supplied, and room for the digits of a number")
    }

    /// Writes into `out` what [`Number::format_form`] answers at `digits`,
    /// for a value with a fractional part that renders exactly and plainly
    /// in at most `out.len()` bytes; `None`, writing nothing, otherwise.
    ///
    /// Exact means no digit is rounded away (the value holds at most
    /// `digits` digits) and plain means no exponent, which is the same in
    /// either form. Under those conditions the rendering spells every
    /// stored digit and the negative exponent as the point's position, so
    /// parsing it back yields this number's digits and exponent unchanged.
    pub fn write_short_fraction(&self, digits: u64, out: &mut [u8]) -> Option<usize> {
        let count = self.digits.len();
        if self.exponent >= 0 || u64::cast_from(count) > digits {
            return None;
        }
        let places = usize::cast_from(self.exponent.unsigned_abs());
        let adjusted = i64::from(self.exponent) + signed_len(count) - 1;
        if adjusted < 0 && u64::cast_from(places) > digits.saturating_mul(2) {
            return None;
        }
        let whole = count.saturating_sub(places);
        let leading_zeros = places.saturating_sub(count);
        let length = usize::from(self.negative) + whole.max(1) + 1 + places;
        if length > out.len() {
            return None;
        }
        let mut at = 0;
        if self.negative {
            out[at] = b'-';
            at += 1;
        }
        if whole == 0 {
            out[at] = b'0';
            at += 1;
        }
        for &digit in &self.digits[..whole] {
            out[at] = b'0' + digit;
            at += 1;
        }
        out[at] = b'.';
        at += 1;
        for slot in &mut out[at..at + leading_zeros] {
            *slot = b'0';
        }
        at += leading_zeros;
        for &digit in &self.digits[whole..] {
            out[at] = b'0' + digit;
            at += 1;
        }
        debug_assert_eq!(at, length);
        Some(length)
    }

    /// `FORMAT(number, before, after, expp, expt)`: bif.format.
    pub fn format_with(
        &self,
        digits: u64,
        form: Form,
        before: Option<u32>,
        after: Option<u32>,
        expp: Option<u32>,
        expt: Option<u32>,
    ) -> Result<String, FormatError> {
        let rounded = self.round_to(digits);
        let expt = trigger(digits, expp, expt);
        let fits = |exponent: Option<i32>| match (exponent, expp) {
            (Some(exponent), Some(width))
                if decimal_width(exponent.unsigned_abs()) > usize::cast_from(width) =>
            {
                Err(FormatError::ExponentOversize { width })
            }
            _ => Ok(()),
        };
        if expp.is_some() {
            fits(initial_exponent(Shape::of(&rounded), form, expt))?;
        }
        let (exponent, mantissa) = resolve_exponential_state(&rounded, form, expt, after);
        fits(exponent)?;
        let layout = pad_to_before(plain_layout(Shape::of(&mantissa), after), before)?;
        let field = ExponentField::decide(exponent, expp);
        let mut out = room_for(layout.len().saturating_add(field.len()))?;
        emit_plain(&mut out, &mantissa, layout);
        field.push_to(&mut out);
        Ok(out)
    }

    /// The exponent a [`format_with`](Self::format_with) call with these same arguments would
    /// display, or `None` when the result is plain and no exponent field is
    /// written at all.
    pub fn format_exponent(
        &self,
        digits: u64,
        form: Form,
        after: Option<u32>,
        expp: Option<u32>,
        expt: Option<u32>,
    ) -> Option<i32> {
        let n1 = self.round_to(digits);
        resolve_exponential_state(&n1, form, trigger(digits, expp, expt), after).0
    }

    /// Implements `TRUNC(number, places)`. Truncates, does not round, and
    /// -- unlike `FORMAT` -- never produces exponential form: `TRUNC(1E10)`
    /// is the eleven-digit integer, not `1E+10`. A result without room is
    /// [`FormatError::SystemResources`].
    pub fn trunc(&self, digits: u64, places: u32) -> Result<String, FormatError> {
        let truncated = truncate_to_places(&self.round_to(digits), places);
        let layout = plain_layout(Shape::of(&truncated), Some(places));
        let mut out = room_for(layout.len())?;
        emit_plain(&mut out, &truncated, layout);
        Ok(out)
    }

    /// [`trunc`](Self::trunc) without decimals.
    pub(crate) fn trunc_whole(&self, digits: u64) -> String {
        render_plain(&truncate_to_places(&self.round_to(digits), 0), Some(0))
    }
}

/// An empty string with room for `len` characters.
fn room_for(len: usize) -> Result<String, FormatError> {
    let mut out = String::new();
    out.try_reserve_exact(len)
        .map_err(|_| FormatError::SystemResources)?;
    Ok(out)
}

/// The exponential trigger `format_with` compares against, with `expp`'s
/// suppression folded in. `None` means "never exponential".
fn trigger(digits: u64, expp: Option<u32>, expt: Option<u32>) -> Option<i64> {
    if expp == Some(0) {
        return None;
    }
    Some(
        expt.map(i64::from)
            .unwrap_or_else(|| i64::try_from(digits).unwrap_or(i64::MAX)),
    )
}

/// Chooses ENGINEERING's exponent for a value whose most significant digit
/// sits at `adjusted`: the largest multiple of 3 not exceeding it.
pub(crate) fn group(form: Form, adjusted: i32) -> i32 {
    match form {
        Form::Scientific => adjusted,
        Form::Engineering => adjusted.div_euclid(3) * 3,
    }
}

/// Rescales `n1` so its value reads as `mantissa * 10^exp`. Used both to turn
/// a number into the digits that sit before `E`, and -- inside
/// `resolve_exponential_shape` -- to redo that rescaling from scratch once
/// rounding has changed which `exp` is the right one, rather than patching a
/// stale mantissa.
fn reframe(n1: &Number, exp: i32) -> Number {
    Number {
        negative: n1.negative,
        digits: n1.digits.clone(),
        exponent: Shape::of(n1).reframed(exp).exponent,
    }
}

/// A number reduced to everything the exponential decision and the layout
/// read: how many digits it has, where the point sits relative to them, and
/// whether it has a sign.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Shape {
    len: usize,
    exponent: i32,
    negative: bool,
}

impl Shape {
    fn of(n: &Number) -> Self {
        Shape {
            len: n.digits.len(),
            exponent: n.exponent,
            negative: n.negative,
        }
    }

    /// The exponent of the most significant digit.
    fn adjusted(self) -> i32 {
        self.exponent + signed_count(self.len) - 1
    }

    /// The shape [`reframe`] produces: rescaling a value to read as
    /// `mantissa * 10^exp` moves the point and leaves the digits and the sign
    /// where they were.
    fn reframed(self, exp: i32) -> Self {
        Shape {
            exponent: self.exponent - exp,
            ..self
        }
    }
}

/// Whether a value of this shape renders exponentially before `after` has cut
/// anything, and at what exponent -- `None` for plain form.
fn initial_exponent(shape: Shape, form: Form, expt: Option<i64>) -> Option<i32> {
    let expt = expt?;
    let a = shape.adjusted();
    let triggered =
        i64::from(a) >= expt || (a < 0 && i64::from(shape.exponent).abs() > expt.saturating_mul(2));
    triggered.then(|| group(form, a))
}

/// Decides whether `n1` renders in exponential form and, if so, at what
/// exponent, then applies `after` to the resulting mantissa (or to `n1`
/// itself in plain form).
fn resolve_exponential_shape(
    n1: &Number,
    form: Form,
    expt: Option<i64>,
    after: Option<u32>,
) -> (Option<i32>, Shape) {
    let base = Shape::of(n1);
    let step = |eng_exp: Option<i32>| -> Shape {
        let at = eng_exp.unwrap_or(0);
        match after {
            None => base.reframed(at),
            Some(places) => Shape::of(&round_to_places(&reframe(n1, at), places)),
        }
    };

    let mut eng_exp = initial_exponent(base, form, expt);

    for _ in 0..8 {
        let rounded = step(eng_exp);
        let true_adjusted = eng_exp.unwrap_or(0) + rounded.adjusted();
        let new_eng_exp = match expt {
            Some(expt) if eng_exp.is_some() || i64::from(true_adjusted) >= expt => {
                Some(group(form, true_adjusted))
            }
            _ => None,
        };
        if new_eng_exp == eng_exp {
            return (eng_exp, rounded);
        }
        eng_exp = new_eng_exp;
    }
    (eng_exp, step(eng_exp))
}

/// The value [`resolve_exponential_shape`] decided on, materialised.
fn resolve_exponential_state<'a>(
    n1: &'a Number,
    form: Form,
    expt: Option<i64>,
    after: Option<u32>,
) -> (Option<i32>, Cow<'a, Number>) {
    let (eng_exp, shape) = resolve_exponential_shape(n1, form, expt, after);
    let framed = match eng_exp {
        Some(exp) => Cow::Owned(reframe(n1, exp)),
        None => Cow::Borrowed(n1),
    };
    let rounded = match after {
        Some(places) => Cow::Owned(round_to_places(&framed, places)),
        None => framed,
    };
    debug_assert_eq!(
        Shape::of(&rounded),
        shape,
        "the resolved value disagrees with the shape resolved for it"
    );
    (eng_exp, rounded)
}

/// Rounds (half up) `n` to exactly `places` digits after the decimal point.
fn round_to_places(n: &Number, places: u32) -> Number {
    let target_exponent_wide = -i64::from(places);
    if i64::from(n.exponent) >= target_exponent_wide {
        return n.clone();
    }

    let target_exponent =
        i32::try_from(target_exponent_wide).expect("between the exponent and zero");
    let drop = usize::cast_from((target_exponent - n.exponent).unsigned_abs());
    let len = n.digits.len();
    if drop > len {
        return Number {
            negative: false,
            digits: Digits::single(0),
            exponent: target_exponent,
        };
    }
    let keep = len - drop;
    let mut kept = Digits::from_slice(&n.digits[..keep]);
    if n.digits[keep] >= 5 {
        let mut i = keep;
        loop {
            if i == 0 {
                kept.insert_front(1);
                break;
            }
            i -= 1;
            if kept[i] == 9 {
                kept[i] = 0;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    if kept.is_empty() {
        return Number {
            negative: false,
            digits: Digits::single(0),
            exponent: target_exponent,
        };
    }
    Number::assemble(n.negative, kept, target_exponent)
}

/// Cuts `n` after `places` digits after the decimal point.
fn truncate_to_places(n: &Number, places: u32) -> Number {
    let target_exponent_wide = -i64::from(places);
    if i64::from(n.exponent) >= target_exponent_wide {
        return n.clone();
    }
    let target_exponent =
        i32::try_from(target_exponent_wide).expect("between the exponent and zero");
    let drop = usize::cast_from((target_exponent - n.exponent).unsigned_abs());
    let len = n.digits.len();
    if drop >= len {
        return Number {
            negative: false,
            digits: Digits::single(0),
            exponent: target_exponent,
        };
    }
    let keep = len - drop;
    Number::assemble(
        n.negative,
        Digits::from_slice(&n.digits[..keep]),
        target_exponent,
    )
}

/// A plain rendering of `n` on its own, with no `before` and no exponent
/// field: [`plain_layout`] decides it, [`emit_plain`] writes it.
fn render_plain(n: &Number, after: Option<u32>) -> String {
    let layout = plain_layout(Shape::of(n), after);
    let mut out = String::with_capacity(layout.len());
    emit_plain(&mut out, n, layout);
    debug_assert_eq!(
        out.len(),
        layout.len(),
        "the rendering disagrees with the layout it was emitted from"
    );
    out
}

/// `n` with every digit it has: plain, or with `exponent` after a mantissa that
/// it scales. An exponent of 0 is not written.
pub(crate) fn render_at(n: &Number, exponent: Option<i32>) -> String {
    let Some(exponent) = exponent else {
        return render_plain(n, None);
    };
    let mut out = render_plain(&reframe(n, exponent), None);
    ExponentField::decide(Some(exponent), None).push_to(&mut out);
    out
}

/// The exact byte counts a plain rendering is about to have, decided before
/// any of those bytes exist.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct PlainLayout {
    /// The spaces `before` asks for, ahead of the sign.
    pad: usize,
    /// The sign, written only for a negative value.
    sign: usize,
    /// Digits before the decimal point, including the lone `0` a value below
    /// one shows there.
    int_len: usize,
    /// The decimal part as (the value's own digits, the trailing zeros
    /// `after` adds beyond them). `None` is "no decimal part", which is not
    /// the same as `Some((0, 0))`: the first prints no `.` and the second
    /// would.
    dec: Option<(usize, usize)>,
    /// Where the decimal point falls inside the digit run. Meaningful only
    /// for a negative exponent -- a non-negative one puts the point past
    /// every digit, which is the arm that has no natural decimal part at all.
    point: i32,
}

impl PlainLayout {
    /// The `+ 1` is the point itself, and it is inside the `map_or` rather
    /// than added unconditionally: a value with no decimal part prints no
    /// point, and a count one byte over would be right by luck rather than by
    /// construction. A count that a `usize` can't hold stays at its end, where
    /// no string can have that length either.
    fn len(self) -> usize {
        let decimals = self
            .dec
            .map_or(0, |(natural, extra)| extra.saturating_add(natural + 1));
        (self.sign + self.int_len)
            .saturating_add(self.pad)
            .saturating_add(decimals)
    }
}

/// The number of decimal digits `value` is written with, without writing it.
fn decimal_width(value: u32) -> usize {
    usize::cast_from(value.checked_ilog10().unwrap_or(0)) + 1
}

/// Everything a rendering carries after its mantissa, decided once so that
/// the count reserving room for it and the code writing it read the same
/// decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ExponentField {
    /// Nothing follows -- plain form, or a displayed exponent of exactly zero
    /// with no explicit `expp` whose field would need reserving.
    Absent,
    /// A displayed exponent of exactly zero *with* an explicit `expp`: the
    /// field it would have taken is reserved as this many blanks rather than
    /// vanishing outright.
    Reserved(usize),
    /// `E`, a sign, `zeros` leading zeros, and then `exp`'s own digits.
    Present { exp: i32, zeros: usize },
}

impl ExponentField {
    fn decide(eng_exp: Option<i32>, expp: Option<u32>) -> Self {
        let Some(exp) = eng_exp else {
            return ExponentField::Absent;
        };
        if exp == 0 {
            return match expp {
                Some(width) => ExponentField::Reserved(usize::cast_from(width) + 2),
                None => ExponentField::Absent,
            };
        }
        let zeros = match expp {
            Some(width) => {
                usize::cast_from(width).saturating_sub(decimal_width(exp.unsigned_abs()))
            }
            None => 0,
        };
        ExponentField::Present { exp, zeros }
    }

    fn len(self) -> usize {
        match self {
            ExponentField::Absent => 0,
            ExponentField::Reserved(blanks) => blanks,
            ExponentField::Present { exp, zeros } => 2 + zeros + decimal_width(exp.unsigned_abs()),
        }
    }

    fn push_to(self, out: &mut String) {
        match self {
            ExponentField::Absent => {}
            ExponentField::Reserved(blanks) => push_repeated(out, ' ', blanks),
            ExponentField::Present { exp, zeros } => {
                out.push('E');
                out.push(if exp < 0 { '-' } else { '+' });
                push_repeated(out, '0', zeros);
                let _ = write!(out, "{}", exp.unsigned_abs());
            }
        }
    }
}

/// Decides [`PlainLayout`] for a value of this shape, before `before` has had
/// its say. **Infallible, and that is deliberate**: `before` is the only
/// argument that can raise, so keeping it out of here leaves a rendering that
/// supplies none -- which is what a number's ordinary display is -- with no
/// `Result` carrying a `Number` to construct and drop.
fn plain_layout(shape: Shape, after: Option<u32>) -> PlainLayout {
    let point = signed_count(shape.len) + shape.exponent;
    let int_len = if shape.exponent >= 0 {
        shape.len + usize::cast_from(shape.exponent.unsigned_abs())
    } else if point > 0 {
        usize::cast_from(point.unsigned_abs())
    } else {
        1
    };
    let natural_dec = if shape.exponent >= 0 {
        None
    } else if point > 0 {
        Some(shape.len - usize::cast_from(point.unsigned_abs()))
    } else {
        Some(usize::cast_from(point.unsigned_abs()) + shape.len)
    };
    let dec = match after {
        None => natural_dec.map(|natural| (natural, 0usize)),
        Some(0) => None,
        Some(places) => {
            let natural = natural_dec.unwrap_or(0);
            let extra = usize::cast_from(places).saturating_sub(natural);
            Some((natural, extra))
        }
    };
    PlainLayout {
        pad: 0,
        sign: usize::from(shape.negative),
        int_len,
        dec,
        point,
    }
}

/// Applies `before` to a layout: the leading spaces that widen the integer
/// part to it, or the raise for an integer part already wider.
fn pad_to_before(layout: PlainLayout, before: Option<u32>) -> Result<PlainLayout, FormatError> {
    let Some(before) = before else {
        return Ok(layout);
    };
    let needed = signed_len(layout.int_len);
    let available = i64::from(before) - signed_len(layout.sign);
    if available < needed {
        return Err(FormatError::BeforeOversize { before });
    }
    Ok(PlainLayout {
        pad: usize::try_from(available - needed).expect("at most a u32"),
        ..layout
    })
}

/// Writes the bytes [`plain_layout`] counted, and decides nothing of its own:
/// every branch here is keyed on the exponent and the `point` the layout
/// already carries.
fn emit_plain(out: &mut String, n: &Number, layout: PlainLayout) {
    let (dec, point) = (layout.dec, layout.point);
    push_repeated(out, ' ', layout.pad);
    if n.negative {
        out.push('-');
    }
    if n.exponent >= 0 {
        push_digits(out, n.digits.as_slice());
        push_repeated(out, '0', usize::cast_from(n.exponent.unsigned_abs()));
    } else if point > 0 {
        push_digits(
            out,
            &n.digits.as_slice()[..usize::cast_from(point.unsigned_abs())],
        );
    } else {
        out.push('0');
    }
    if let Some((_, extra)) = dec {
        out.push('.');
        if n.exponent < 0 {
            if point > 0 {
                push_digits(
                    out,
                    &n.digits.as_slice()[usize::cast_from(point.unsigned_abs())..],
                );
            } else {
                push_repeated(out, '0', usize::cast_from(point.unsigned_abs()));
                push_digits(out, n.digits.as_slice());
            }
        }
        push_repeated(out, '0', extra);
    }
}

/// Appends `digits` -- one decimal digit per byte, as [`Number`] stores them --
/// to `out` as characters.
fn push_digits(out: &mut String, digits: &[u8]) {
    out.extend(digits.iter().map(|d| char::from(b'0' + d)));
}

/// Appends `count` copies of `ch` to `out`.
fn push_repeated(out: &mut String, ch: char, count: usize) {
    for _ in 0..count {
        out.push(ch);
    }
}

#[cfg(test)]
mod tests {
    use super::{FormatError, PlainLayout, room_for};

    #[test]
    fn a_result_without_room_is_5_0() {
        for len in [usize::MAX, isize::MAX.unsigned_abs() + 1] {
            assert_eq!(room_for(len), Err(FormatError::SystemResources));
        }
        assert_eq!(FormatError::SystemResources.sub_code(), (5, 0));
        assert!(FormatError::SystemResources.additional("1").is_empty());
    }

    #[test]
    fn a_length_past_the_widest_number_stays_there() {
        let layout = |pad, dec| PlainLayout {
            pad,
            sign: 1,
            int_len: 2,
            dec,
            point: 0,
        };
        assert_eq!(layout(4, Some((3, 5))).len(), 16);
        assert_eq!(layout(4, None).len(), 7);
        assert_eq!(layout(usize::MAX - 2, None).len(), usize::MAX);
        assert_eq!(layout(4, Some((3, usize::MAX - 5))).len(), usize::MAX);
    }

    /// Each width is short enough for a string by itself.
    #[cfg(target_pointer_width = "32")]
    #[test]
    fn parts_that_are_too_long_together_are_5_0() {
        use crate::{Form, Number};

        let number = Number::parse("-1.5").expect("a number");
        let most = Some(i32::MAX.unsigned_abs() - 2);
        let small = Some(3);
        for (before, after) in [(most, small), (small, most), (most, most), (None, most)] {
            let answer = number.format_with(9, Form::Scientific, before, after, None, None);
            assert_eq!(
                answer,
                Err(FormatError::SystemResources),
                "{before:?} {after:?}"
            );
        }
        let answer = number.format_with(9, Form::Scientific, most, most, most, Some(0));
        assert_eq!(answer, Err(FormatError::SystemResources));
        assert_eq!(
            number.trunc(9, 2_147_483_645),
            Err(FormatError::SystemResources)
        );
    }
}

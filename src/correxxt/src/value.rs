//! The value model (D15): four functions every caller manipulates a value
//! through, and the two rules that are observable everywhere.

use crate::{Failure, Interp};
use correxxt_cast::{CastFrom, CastTruncate};
use correxxt_core::{
    BehaviourId, Body, BufferState, Bytes, Decoded, HeldBytes, INLINE_BYTES, InlineText,
    NotNumeric, ObjRef, SMALL_INT_MAX, SMALL_INT_MIN, VarRef, VarRefHome,
};
use correxxt_num::{Form, Number, Scaled};
use std::borrow::Cow;

#[cfg(test)]
thread_local! {
    /// Text body bytes charged on this interpreter thread, including text
    /// bodies that have since been collected.
    static CHARGED_TEXT_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What an operand is, as far as a comparison can tell without a [`Number`]
/// built: see [`Interp::quick_operand`].
pub(crate) enum QuickOperand {
    /// A number whose digits fit a [`Scaled`], with its bytes where the
    /// handle carries them.
    Scaled(Scaled, Option<InlineText>),
    /// Text carried in the handle that is not a number.
    NotNumber(InlineText),
    /// Anything else: the general path decides.
    Unknown,
}

/// Parses already answered for values whose bytes live in the handle.
pub(crate) struct TextNumbers {
    /// [`ObjRef::NIL`] marks an empty slot. No key stored here can equal it:
    /// every one carries the inline-text tag, which `.nil` does not.
    keys: [ObjRef; TEXT_NUMBERS],
    /// The parse, or `None` where `scaled` holds it and the [`Number`] is
    /// built from that only when one is asked for.
    parsed: [Option<Result<Number, NotNumeric>>; TEXT_NUMBERS],
    /// Each `Ok` parse as a [`Scaled`], where its digits fit one.
    scaled: [Option<Scaled>; TEXT_NUMBERS],
}

/// How many parses [`TextNumbers`] remembers. A power of two, so the slot is
/// a mask rather than a division. Measured on `rexxcps`, whose loop compares
/// a few dozen short values: at 32 one lookup in five missed and reparsed,
/// and 64 retires 1.3% fewer instructions; 128 adds less than 0.1% more.
const TEXT_NUMBERS: usize = 64;

impl TextNumbers {
    pub(crate) fn new() -> impl crate::inplace::Init<Self> {
        crate::inplace::init!(TextNumbers {
            @inplace keys: crate::inplace::array(|_| ObjRef::NIL),
            @inplace parsed: crate::inplace::array(|_| None),
            @inplace scaled: crate::inplace::array(|_| None),
        })
    }

    /// Which slot `value` maps to.
    fn slot(value: ObjRef) -> usize {
        let mut mixed = value.bits().wrapping_mul(0xff51_afd7_ed55_8ccd);
        mixed ^= mixed >> 33;
        mixed = mixed.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        usize::cast_truncate(mixed) & (TEXT_NUMBERS - 1)
    }
}

/// How wide [`Interp::text_scratch`] is.
pub(crate) const TEXT_SCRATCH: usize = 20;
const _: () = assert!(TEXT_SCRATCH >= correxxt_core::INLINE_TEXT);

/// `value`'s rendering at the digits and form it was made with, made into
/// `text` the first time and read from there after. A rendering longer than
/// [`correxxt_core::UNCOUNTED_RENDERING`] is counted toward the heap limit, so
/// one that may be is made first by [`Interp::render_long_number`], where the
/// body is free.
fn num_rendering<'a>(
    value: &Number,
    created_digits: u32,
    created_form: Form,
    text: &'a mut Option<Vec<u8>>,
) -> &'a [u8] {
    text.get_or_insert_with(|| {
        value
            .format_form(u64::from(created_digits), created_form)
            .into_bytes()
    })
}

/// Fills a string's `num` cache with the parse of its `bytes` where it holds
/// none, and answers the bytes the parse newly holds past the number's inline
/// buffer: what [`Body::held_bytes`] now reports beyond the text, which the
/// caller charges once the body is no longer borrowed.
#[inline]
fn keep_parse(bytes: &[u8], num: &mut Option<Result<Box<Number>, NotNumeric>>) -> usize {
    if num.is_some() {
        return 0;
    }
    let parsed = Number::parse_bytes(bytes).map(Box::new).ok_or(NotNumeric);
    let held = parsed.as_ref().map_or(0, |number| number.heap_bytes());
    *num = Some(parsed);
    held
}

/// A tagged integer's rendering as handle-held text, when it is short
/// enough to be one.
pub(crate) fn small_int_inline_text(value: i64) -> Option<InlineText> {
    let mut buffer = [0u8; TEXT_SCRATCH];
    let at = write_small_int(&mut buffer, value);
    match ObjRef::inline_text(&buffer[at..])?.decode() {
        Decoded::Text(text) => Some(text),
        _ => None,
    }
}

/// Every pair of decimal digits, `00` to `99`, in order.
const DIGIT_PAIRS: &[u8; 200] = b"\
    0001020304050607080910111213141516171819\
    2021222324252627282930313233343536373839\
    4041424344454647484950515253545556575859\
    6061626364656667686970717273747576777879\
    8081828384858687888990919293949596979899";

/// Writes `value`'s decimal spelling into the tail of `buffer`, answering the
/// index it starts at.
fn write_small_int(buffer: &mut [u8; TEXT_SCRATCH], value: i64) -> usize {
    let mut at = buffer.len();
    let mut magnitude = value.unsigned_abs();
    // Two digits a step, from a table of every pair: half the divisions of
    // one digit a step.
    while magnitude >= 100 {
        let pair = 2 * usize::try_from(magnitude % 100).expect("a pair of decimal digits");
        magnitude /= 100;
        at -= 2;
        buffer[at..at + 2].copy_from_slice(&DIGIT_PAIRS[pair..pair + 2]);
    }
    if magnitude >= 10 {
        let pair = 2 * usize::try_from(magnitude).expect("a pair of decimal digits");
        at -= 2;
        buffer[at..at + 2].copy_from_slice(&DIGIT_PAIRS[pair..pair + 2]);
    } else {
        at -= 1;
        buffer[at] = b'0' + u8::try_from(magnitude).expect("a decimal digit");
    }
    if value < 0 {
        at -= 1;
        buffer[at] = b'-';
    }
    at
}

impl Interp {
    /// Creates a text value: D15's "a value whose identity is its bytes".
    #[inline]
    pub(crate) fn text(&mut self, bytes: &[u8]) -> ObjRef {
        if let Some(inline) = ObjRef::inline_text(bytes) {
            return inline;
        }
        let value = self.text_bytes(Bytes::from_slice(bytes));
        self.charge_text(bytes.len());
        value
    }

    /// The bytes charged outside the slot, shared with local START admission.
    fn text_charge(len: usize) -> usize {
        if len > INLINE_BYTES { len } else { 0 }
    }

    /// A string needs just one slot. Its body is charged afterwards, so
    /// using exactly the allowance makes the following allocation collect.
    pub(crate) fn local_text_fits(&self, len: usize) -> bool {
        self.allocation_budget()
            .is_some_and(|remaining| Self::text_charge(len) <= remaining)
    }

    /// Charges a text body of `len` bytes if `Bytes` will not hold it inline.
    #[inline]
    pub(crate) fn charge_text(&mut self, len: usize) {
        let charge = Self::text_charge(len);
        if charge != 0 {
            #[cfg(test)]
            CHARGED_TEXT_BYTES.with(|count| count.set(count.get() + charge));
            self.charge_body_bytes(charge);
        }
    }

    /// A source literal's value, inlined as a tagged integer when the
    /// literal's own bytes are already exactly what that integer renders as,
    /// and a heap string otherwise.
    pub(crate) fn literal(&mut self, bytes: &[u8]) -> ObjRef {
        // Allocation is the thing being avoided, so the eligibility test may
        // not render a candidate to compare it -- rendering allocates the
        // string this exists to skip. The round trip is therefore stated as a
        // byte pattern and checked, rather than performed.
        if let Some(value) = canonical_small_int(bytes)
            && let Some(handle) = ObjRef::small_int(value)
        {
            return handle;
        }
        self.text(bytes)
    }

    /// [`literal`](Self::literal), for a caller that will keep the handle and read it for the
    /// rest of the run.
    pub(crate) fn interned_literal(&mut self, bytes: &[u8]) -> ObjRef {
        if let Some(value) = canonical_small_int(bytes)
            && let Some(handle) = ObjRef::small_int(value)
        {
            return handle;
        }
        if let Some(inline) = ObjRef::inline_text(bytes) {
            return inline;
        }
        self.alloc_immortal_with(
            BehaviourId::STRING,
            Body::Text {
                bytes: Bytes::from_slice(bytes),
                num: None,
            },
        )
    }

    /// A builtin's counted result -- a length, a position, an index or a
    /// count -- as the inline tagged integer rather than as a heap string of
    /// its own decimal digits.
    pub(crate) fn counted(&mut self, value: usize) -> ObjRef {
        if let Ok(value) = i64::try_from(value)
            && let Some(handle) = ObjRef::small_int(value)
        {
            return handle;
        }
        self.counted_text(value)
    }

    /// A count as a *text* value, for a caller that wants the digits rather
    /// than the tagged integer [`Interp::counted`] prefers.
    pub(crate) fn counted_text(&mut self, value: usize) -> ObjRef {
        match i64::try_from(value) {
            Ok(value) => {
                let mut digits = [0u8; TEXT_SCRATCH];
                let at = write_small_int(&mut digits, value);
                self.text(&digits[at..])
            }
            // Unreachable on a machine whose `usize` is 64 bits wide, and
            // written rather than asserted for `counted`'s own reason.
            Err(_) => self.text(value.to_string().as_bytes()),
        }
    }

    /// [`text`](Self::text), for a caller that already owns the bytes.
    pub(crate) fn take_result_buffer(&self) -> Vec<u8> {
        let mut buffer = self.result_buffer.take();
        buffer.clear();
        buffer
    }

    /// Hands the result buffer back for the next builtin.
    pub(crate) fn give_result_buffer(&self, buffer: Vec<u8>) {
        self.result_buffer.set(buffer);
    }

    /// A builtin's finished result, keeping the buffer it was built in when
    /// keeping it is free.
    pub(crate) fn integer_text(&mut self, bytes: Vec<u8>, digits: u64) -> ObjRef {
        if let Some(handle) = rendered_small_int(&bytes, digits) {
            self.give_result_buffer(bytes);
            return handle;
        }
        self.text_built(bytes)
    }

    /// [`Interp::integer_text`] for digits that may be a constant, which is
    /// answered without a buffer of its own.
    pub(crate) fn integer_text_cow(&mut self, bytes: Cow<'_, [u8]>, digits: u64) -> ObjRef {
        match bytes {
            Cow::Owned(bytes) => self.integer_text(bytes, digits),
            Cow::Borrowed(bytes) => match rendered_small_int(bytes, digits) {
                Some(handle) => handle,
                None => self.text(bytes),
            },
        }
    }

    pub(crate) fn text_built(&mut self, bytes: Vec<u8>) -> ObjRef {
        if bytes.len() <= INLINE_BYTES {
            let value = self.text(&bytes);
            self.give_result_buffer(bytes);
            return value;
        }
        self.text_owned(bytes)
    }

    pub(crate) fn text_owned(&mut self, bytes: Vec<u8>) -> ObjRef {
        // **The handle test in front of the `Bytes`**, for the reason
        // [`Interp::text`] gives: a value short enough to live in the handle
        // needs no storage, and `Bytes::from_vec` would copy it into a
        // 54-byte inline buffer that is then discarded. The median string
        // this interpreter builds is three bytes long.
        if let Some(inline) = ObjRef::inline_text(&bytes) {
            return inline;
        }
        let len = bytes.len();
        let value = self.text_bytes(Bytes::from_vec(bytes));
        self.charge_text(len);
        value
    }

    /// The one place a `Body::Text` is built, so the `num` cache's initial
    /// state is stated once. The caller charges a body too long for `Bytes`
    /// to hold inline ([`Interp::charge_text`]) after this returns, from the
    /// source's length, because a read of the built `Bytes` here, or a
    /// charge between building it and this call, measured as a copy of the
    /// body on `rexxcps` and `strings` rather than a build in its slot.
    #[inline]
    pub(crate) fn text_bytes(&mut self, bytes: Bytes) -> ObjRef {
        debug_assert!(
            ObjRef::inline_text(&bytes).is_none(),
            "a value that fits the handle built a Bytes on the way here"
        );
        self.alloc_with(BehaviourId::STRING, Body::Text { bytes, num: None })
    }

    /// Creates a number value, applying the `SmallInt` admissibility rule.
    #[inline(always)]
    pub(crate) fn number(
        &mut self,
        value: Number,
        created_digits: u32,
        created_form: Form,
    ) -> ObjRef {
        if let Some(small) = small_int_for(&value, created_digits) {
            return ObjRef::small_int(small)
                .expect("small_int_for already checked SMALL_INT_MIN/MAX");
        }
        // **A short fraction is its rendering**, carried in the handle: the
        // bytes are exactly what the object would render, and they parse back
        // to the same digits and exponent, so no operation can tell the two
        // apart -- the position a tagged integer is in. The digit count is
        // the test a wide result fails without leaving this function: the
        // point takes one of the handle's bytes.
        if value.digit_count() < correxxt_core::INLINE_TEXT
            && let Some(handle) = short_fraction(&value, created_digits, created_form)
        {
            return handle;
        }
        if value.heap_bytes() > 0 {
            return self.wide_number(value, created_digits, created_form);
        }
        self.alloc_with(
            BehaviourId::STRING,
            Body::Num {
                value,
                created_digits,
                created_form,
                text: None,
            },
        )
    }

    /// [`Interp::number`] for digits past the inline buffer, which are held
    /// as `Body::held_bytes` reports them, so that a run of wide results falls
    /// due for a collection as a run of long strings does. Out of the way of
    /// the narrow results that make up nearly all arithmetic.
    #[cold]
    #[inline(never)]
    fn wide_number(&mut self, value: Number, created_digits: u32, created_form: Form) -> ObjRef {
        let held = value.heap_bytes();
        let number = self.alloc_with(
            BehaviourId::STRING,
            Body::Num {
                value,
                created_digits,
                created_form,
                text: None,
            },
        );
        self.charge_body_bytes(held);
        number
    }

    /// Converts any value to text.
    pub(crate) fn write_text(&mut self, value: ObjRef, out: &mut Vec<u8>) {
        match value.decode() {
            Decoded::SmallInt(n) => {
                let mut buffer = [0u8; TEXT_SCRATCH];
                let at = write_small_int(&mut buffer, n);
                out.extend_from_slice(&buffer[at..]);
                return;
            }
            // Appended straight from the handle and the arena, the two arms of
            // `to_text` that answer a string's own bytes, without the scratch
            // copy and the second arena lookup that function makes for them.
            Decoded::Text(inline) => {
                out.extend_from_slice(&inline);
                return;
            }
            Decoded::Heap { .. } => {
                if let Some(Body::Text { bytes, .. }) = self.heap.get(value).map(|o| &o.body) {
                    out.extend_from_slice(bytes);
                    return;
                }
            }
            Decoded::Nil => {}
        }
        out.extend_from_slice(&self.to_text(value));
    }

    /// How many bytes [`to_text`](Self::to_text) would answer, for a caller that wants the
    /// count and not the bytes.
    pub(crate) fn text_len(&mut self, value: ObjRef) -> usize {
        let answer = self.text_len_inner(value);
        // The tripwire that makes the duplication above worth having: it runs
        // on **every** value the gate ever measures, including the arms a
        // unit test cannot easily construct, and it is compiled out of
        // release -- where calling `to_text` is exactly the cost this
        // function exists to avoid.
        debug_assert_eq!(
            answer,
            unshared!(self, self.to_text(value).len()),
            "text_len disagrees with to_text"
        );
        answer
    }

    /// [`text_len`](Self::text_len) itself, with the assertion lifted off it so that the
    /// recursive `Body::Stem` arm below does not re-run it at every hop.
    fn text_len_inner(&mut self, value: ObjRef) -> usize {
        match value.decode() {
            Decoded::Nil => return self.nil_name().len(),
            Decoded::SmallInt(n) => {
                let at = write_small_int(&mut self.text_scratch, n);
                return TEXT_SCRATCH - at;
            }
            Decoded::Text(inline) => return inline.len(),
            Decoded::Heap { .. } => {}
        }

        let redirect = {
            let Some(object) = self.heap.get(value) else {
                return self.not_in_arena(value).len();
            };
            if matches!(object.body, Body::Class { .. }) {
                return self.not_in_arena(value).len();
            }
            self.redirect_of(&object.body)
        };
        match redirect {
            Redirect::StemDefault(default) => return self.text_len_inner(default),
            Redirect::StemSubclass(store) => return self.stem_subclass_text_len(store),
            Redirect::VarRefValue(referenced) => {
                return self.unsent_string_value_text(referenced).len();
            }
            Redirect::VarRefUnset => return self.unset_reference_name(value).len(),
            // Built rather than measured off the object, because an array's
            // string value exists nowhere until something asks for it -- the
            // same position a tagged integer's digits are in, reached one
            // indirection later.
            Redirect::Array => return self.array_string_of(value).len(),
            // Derived the same way and for the same reason, through the same
            // function `to_text` renders it with.
            Redirect::InstanceDefault(class) => {
                return crate::environment::default_object_name(self.classes().id_string(class))
                    .len();
            }
            Redirect::EnhancedDefault(class) => {
                return enhanced_object_name(self.classes().id_string(class)).len();
            }
            Redirect::LongNumber => self.render_long_number(value),
            Redirect::None => {}
        }

        let object = self.heap.get_mut(value).expect("a live value");
        match &mut object.body {
            Body::Text { bytes, .. } => bytes.len(),
            // Renders and caches, through the same function `to_text` reads.
            // Answering the width from the number's shape instead, so that a
            // number measured and then discarded never renders, was measured
            // and declined -- see this function's doc comment.
            Body::Num {
                value: number,
                created_digits,
                created_form,
                text,
            } => num_rendering(number, *created_digits, *created_form, text).len(),
            Body::Stem { name, .. } => name.len(),
            Body::Native(native) => native.rendered().len(),
            // The contents, the arm `to_text` takes in the same position, and
            // bound once for the borrow reason recorded there.
            Body::Instance {
                native: Some(state),
                name,
                ..
            } => match (state.buffer(), state.pointer()) {
                (Some(buffer), _) => buffer.bytes.len(),
                (_, Some(address)) => correxxt_core::pointer_to_string(address).len(),
                _ if let Some(text) = state.text() => text.len(),
                _ => match name {
                    Some(bytes) => bytes.len(),
                    None => unreachable!("Redirect::InstanceDefault answers an unnamed instance"),
                },
            },
            // Reached only with a name set, the arm `to_text` takes in the
            // same position: the redirect above answers for an instance that
            // has none.
            Body::Instance { name, .. } => match name {
                Some(bytes) => bytes.len(),
                None => unreachable!("Redirect::InstanceDefault answers an unnamed instance"),
            },
            other => unreachable!(
                "the value model only creates Text, Num, Stem, Array, Native and Instance, \
                 got {other:?}"
            ),
        }
    }

    /// An array's items, each rendered as [`string_value_text`] renders it and
    /// joined by `separator` -- `Array~toString`, which `Array~makeString`
    /// forwards to with no arguments and which is therefore also what a string
    /// context asks an array for, at the platform line ending. A condition an
    /// item's rendering raises ends the join.
    ///
    /// [`string_value_text`]: Self::string_value_text
    pub(crate) fn array_string(
        &mut self,
        items: &[Option<ObjRef>],
        separator: &[u8],
    ) -> Result<Vec<u8>, Failure> {
        let mut out = Vec::new();
        let mut first = true;
        for item in items.iter().filter_map(|item| *item) {
            if !first {
                out.extend_from_slice(separator);
            }
            let bytes = self.string_value_text(item)?;
            out.extend_from_slice(&bytes);
            first = false;
        }
        Ok(out)
    }

    /// [`Interp::array_string`] with nothing sent, for a rendering that cannot
    /// raise.
    fn unsent_array_string(&mut self, items: &[Option<ObjRef>], separator: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut first = true;
        for item in items.iter().filter_map(|item| *item) {
            if !first {
                out.extend_from_slice(separator);
            }
            let bytes = self.unsent_string_value_text(item);
            out.extend_from_slice(&bytes);
            first = false;
        }
        out
    }

    /// The rendering of a value as an object rather than as text, which is what
    /// every `TRACE` value line prints, what an error message names an object
    /// by, and what an array's own items are joined out of. A stem renders as
    /// its default; an instance or class whose `OBJECTNAME` or `DEFAULTNAME` is
    /// a method of its own is sent it, as `OBJECTNAME` is sent, and a condition
    /// the send raises is the rendering's.
    #[inline(never)]
    pub(crate) fn string_value_text(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        // Called through a pointer the optimiser cannot see through: measured
        // by callgrind, a direct call costs `decloop` +0.13%.
        let object: fn(&mut Interp, ObjRef) -> Result<Option<Vec<u8>>, Failure> =
            std::hint::black_box(Interp::object_string_value_text);
        if let Some(text) = object(self, value)? {
            return Ok(text);
        }
        if matches!(
            self.heap.get(value).map(|object| &object.body),
            Some(Body::Array { .. })
        ) {
            return Ok(self.default_string_value_text(value));
        }
        // The text copied where the allocator has room for it, and a
        // system-resources failure where it has none
        // (`r[env.invocation.heap-limit.raise]`).
        let text = self.to_text(value);
        let mut copy = Vec::new();
        copy.try_reserve_exact(text.len())
            .map_err(|_| Failure::from(crate::error::Raised::system_resources()))?;
        copy.extend_from_slice(&text);
        Ok(copy)
    }

    /// [`Interp::string_value_text`] for a TRACE line, out of line of the
    /// traced path.
    #[cold]
    #[inline(never)]
    pub(crate) fn traced_string_value_text(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        self.string_value_text(value)
    }

    /// The name an error message gives `value`: its
    /// [`Interp::string_value_text`], or, where the `OBJECTNAME` or
    /// `DEFAULTNAME` method that rendering sends raises a condition, the
    /// default name its class gives it. The condition that method raised is
    /// not raised, and the levels it unwound leave no traceback line, so the
    /// error the message belongs to is raised with its own code and its own
    /// clause (`r[conv.string.answer.raised]`).
    #[cold]
    #[inline(never)]
    pub(crate) fn error_name_text(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        if !self.renders_by_send(value) {
            return self.string_value_text(value);
        }
        match self.string_value_text_aside(value)? {
            Some(text) => Ok(text),
            None => Ok(self.class_default_name_text(value)),
        }
    }

    /// Whether [`Interp::sent_string_value`] renders `value` by sending it
    /// `OBJECTNAME` or `DEFAULTNAME`.
    fn renders_by_send(&mut self, value: ObjRef) -> bool {
        let named = match self.heap.get(value).map(|object| &object.body) {
            Some(Body::Instance {
                native: None, name, ..
            }) => name.is_some(),
            Some(Body::Class { .. }) => self.classes().set_name(value).is_some(),
            _ => return false,
        };
        self.stem_subclass_store(value).is_none()
            && (self.answers_by_method(value, crate::dispatch::OBJECTNAME)
                || !named && self.answers_by_method(value, crate::dispatch::DEFAULTNAME))
    }

    /// `raise` with `value`'s [`Interp::error_name_text`] as its insert.
    #[cold]
    #[inline(never)]
    pub(crate) fn rendered_failure(
        &mut self,
        value: ObjRef,
        raise: fn(&[u8]) -> crate::error::Raised,
    ) -> Failure {
        match self.error_name_text(value) {
            Ok(text) => raise(&text).into(),
            Err(failure) => failure,
        }
    }

    /// What `value~string` answers, as text, for a stem's default: for a stem
    /// its own default's (rexxref intro.xml, Stems). An object whose `STRING`
    /// is not `Object`'s is sent it; anything else renders as
    /// [`Interp::string_value_text`].
    #[cold]
    #[inline(never)]
    pub(crate) fn string_representation(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        let (object, stem) = match self.heap.get(value).map(|object| &object.body) {
            Some(Body::Instance { .. }) => (true, false),
            Some(Body::Class { .. }) => (true, false),
            Some(Body::Stem { .. }) => (false, true),
            _ => (false, false),
        };
        if object && self.overrides_object_method(value, crate::dispatch::STRING) {
            // An answer with no string value counts as no answer
            // (`r[conv.string.answer]`).
            return match self.send_for_conversion(value, crate::dispatch::STRING)? {
                Some(answered) => match self.string_answer_conversion(answered)? {
                    Some(text) => Ok(text),
                    None => self.string_value_text(value),
                },
                None => self.string_value_text(value),
            };
        }
        let store = match (object, stem) {
            (_, true) => Some(value),
            (true, _) => self.stem_subclass_store(value),
            _ => None,
        };
        match store {
            Some(store) => self.stem_string_representation(store),
            None => self.string_value_text(value),
        }
    }

    /// The stem `store`'s `STRING`: the string representation of the value
    /// its chain of defaults and references ends at.
    #[cold]
    #[inline(never)]
    pub(crate) fn stem_string_representation(&mut self, store: ObjRef) -> Result<Vec<u8>, Failure> {
        match self.chain_end(store) {
            Referent::Value(end) if end != store => self.string_representation(end),
            _ => self.stem_string_value_text(store),
        }
    }

    /// [`Interp::string_value_text`] with nothing sent, for a rendering that
    /// cannot raise: a stem renders as its default, anything else as
    /// [`Interp::default_string_value_text`].
    pub(crate) fn unsent_string_value_text(&mut self, value: ObjRef) -> Vec<u8> {
        if matches!(
            self.heap.get(value).map(|object| &object.body),
            Some(Body::Stem {
                default: Some(_),
                ..
            })
        ) {
            return match self.chain_end(value) {
                Referent::Value(end) if end != value => self.unsent_string_value_text(end),
                Referent::Value(_) => self.default_string_value_text(value),
                Referent::Unset(last) => self.unset_name(last, value).to_vec(),
                Referent::Cycle => self.stem_name(value).unwrap_or_default().to_vec(),
            };
        }
        self.default_string_value_text(value)
    }

    /// [`Interp::string_value_text`] of a stem, an instance or a class, or
    /// `None` where the default rendering answers.
    #[cold]
    #[inline(never)]
    fn object_string_value_text(&mut self, value: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
        let Some(object) = self.heap.get(value) else {
            return Ok(None);
        };
        match &object.body {
            Body::Stem {
                default: Some(_), ..
            } => self.stem_string_value_text(value).map(Some),
            Body::Instance { .. } | Body::Class { .. } => self.sent_string_value(value),
            Body::VarRef(_) => match self.chain_end(value) {
                Referent::Value(referenced) => self.string_value_text(referenced).map(Some),
                Referent::Unset(_) | Referent::Cycle => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// [`Interp::string_value_text`] of the stem `store`: the rendering of
    /// the value its chain of defaults and references ends at.
    #[cold]
    #[inline(never)]
    pub(crate) fn stem_string_value_text(&mut self, store: ObjRef) -> Result<Vec<u8>, Failure> {
        Ok(match self.chain_end(store) {
            Referent::Value(end) if end != store => return self.string_value_text(end),
            Referent::Value(_) => self.default_string_value_text(store),
            Referent::Unset(last) => self.unset_name(last, store).to_vec(),
            Referent::Cycle => self.stem_name(store).unwrap_or_default().to_vec(),
        })
    }

    /// The rendering that is sent for: an instance or class's `OBJECTNAME`
    /// where that is a method of its own, else its `DEFAULTNAME` where it has
    /// no name set and that is; `None` where neither is sent. A `Stem` subclass
    /// instance renders as its stem. The answer renders as the primitive
    /// `OBJECTNAME` renders it.
    #[cold]
    #[inline(never)]
    fn sent_string_value(&mut self, value: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
        if let Some(store) = self.stem_subclass_store(value) {
            return self.stem_string_value_text(store).map(Some);
        }
        let named = match self.heap.get(value).map(|object| &object.body) {
            Some(Body::Instance {
                native: None, name, ..
            }) => name.is_some(),
            Some(Body::Class { .. }) => self.classes().set_name(value).is_some(),
            _ => return Ok(None),
        };
        // The primitive `OBJECTNAME` sends `DEFAULTNAME` under a level of its
        // own, which a `stackFrames` read in it lists.
        let leveled = if self.answers_by_method(value, crate::dispatch::OBJECTNAME) {
            false
        } else if !named && self.answers_by_method(value, crate::dispatch::DEFAULTNAME) {
            true
        } else {
            return Ok(None);
        };
        if leveled {
            let sent = self.primitive_level(value, crate::dispatch::OBJECTNAME, &[], |interp| {
                interp.send_for_conversion(value, crate::dispatch::DEFAULTNAME)
            });
            if sent.is_err() {
                self.blame_native_method(crate::dispatch::OBJECTNAME, "Object", value, &[]);
            }
            return Ok(sent?.map(|answer| self.default_string_value_text(answer)));
        }
        Ok(
            match self.send_for_conversion(value, crate::dispatch::OBJECTNAME)? {
                Some(answered) => Some(self.object_name_answer_text(value, answered)?),
                None => None,
            },
        )
    }

    /// What an `OBJECTNAME` method of `value`'s own answered, as text: the
    /// answer's text under the primitive string conversion, or the default
    /// name of `value`'s class where the answer has none (`r[conv.string.answer]`).
    pub(crate) fn object_name_answer_text(
        &mut self,
        value: ObjRef,
        answered: ObjRef,
    ) -> Result<Vec<u8>, Failure> {
        Ok(match self.primitive_answer_text(answered)? {
            Some(text) => text,
            None => self.class_default_name_text(value),
        })
    }

    /// The default name of `value` that its class alone decides: for an
    /// instance its class's id with an article in front, ignoring a name set
    /// on it, for a class object the class's own default name, and for
    /// anything else [`Interp::default_string_value_text`].
    fn class_default_name_text(&mut self, value: ObjRef) -> Vec<u8> {
        if self.heap.is_class(value) {
            return self.class_default_name(value).to_vec();
        }
        let Some(Body::Instance { class, own, .. }) = self.heap.get(value).map(|o| &o.body) else {
            return self.default_string_value_text(value);
        };
        let (class, enhanced) = (
            *class,
            own.as_ref().is_some_and(|own| own.is_enhanced_instance()),
        );
        let id = self.classes().id_string(class);
        match enhanced {
            true => enhanced_object_name(id),
            false => crate::environment::default_object_name(id),
        }
    }

    /// [`Interp::string_value_text`] with nothing sent: the rendering the
    /// primitive `OBJECTNAME`, `DEFAULTNAME` and `STRING` answer with.
    pub(crate) fn default_string_value_text(&mut self, value: ObjRef) -> Vec<u8> {
        if matches!(
            self.heap.get(value).map(|object| &object.body),
            Some(Body::Array { .. })
        ) {
            return match self.heap.object_name(value) {
                Some(name) => name.to_vec(),
                None => crate::dispatch::ARRAY_DEFAULT_NAME.to_vec(),
            };
        }
        self.to_text(value).to_vec()
    }

    /// An array's own slots, borrowed, or `None` for a value that is not an
    /// array.
    pub(crate) fn array_slots(&self, value: ObjRef) -> Option<&[Option<ObjRef>]> {
        match &self.heap.get(value)?.body {
            Body::Array { slots, .. } => Some(slots),
            _ => None,
        }
    }

    /// An array's slots and its dimensions array, or `None` for a value that
    /// is not an array.
    pub(crate) fn array_body(
        &self,
        value: ObjRef,
    ) -> Option<(&[Option<ObjRef>], Option<&[usize]>)> {
        match &self.heap.get(value)?.body {
            Body::Array { slots, dimensions } => Some((slots, dimensions.as_deref())),
            _ => None,
        }
    }

    /// A `MutableBuffer`'s state, borrowed, or `None` for a value that is not
    /// one.
    pub(crate) fn buffer(&self, value: ObjRef) -> Option<&BufferState> {
        match &self.heap.get(value)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => state.buffer(),
            _ => None,
        }
    }

    /// [`Interp::buffer`] for a caller that changes the contents. While the
    /// borrow is live nothing on `self` can allocate, so nothing can collect
    /// under it.
    pub(crate) fn buffer_mut(&mut self, value: ObjRef) -> Option<&mut BufferState> {
        match &mut self.heap.get_mut(value)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => state.buffer_mut(),
            _ => None,
        }
    }

    /// A `Stream`'s state, borrowed, or `None` for a value that is not one.
    pub(crate) fn stream(&self, value: ObjRef) -> Option<&correxxt_core::StreamState> {
        match &self.heap.get(value)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => state.stream(),
            _ => None,
        }
    }

    /// [`Interp::stream`] for a caller that opens, reads, writes or positions
    /// it.
    pub(crate) fn stream_mut(&mut self, value: ObjRef) -> Option<&mut correxxt_core::StreamState> {
        match &mut self.heap.get_mut(value)?.body {
            Body::Instance {
                native: Some(state),
                ..
            } => state.stream_mut(),
            _ => None,
        }
    }

    /// Whether a fixed dimension list makes this array multi-dimensional: a
    /// dimension list of any length other than one.
    pub(crate) fn is_multi_dimensional_array(&self, value: ObjRef) -> bool {
        matches!(
            self.array_body(value),
            Some((_, Some(dimensions))) if dimensions.len() != 1
        )
    }

    /// [`Interp::array_slots`] as an owned copy, for a caller that goes on to
    /// use `interp`.
    pub(crate) fn array_slots_of(&self, value: ObjRef) -> Option<Vec<Option<ObjRef>>> {
        Some(self.array_slots(value)?.to_vec())
    }

    /// [`Interp::unsent_array_string`] for an array named by its handle, whose
    /// items it looks up itself.
    fn array_string_of(&mut self, value: ObjRef) -> Vec<u8> {
        // Unreachable as `None`: every caller has just read `Redirect::Array`
        // off this handle's own body, or -- `heap_to_number`'s, which does not
        // go through `Redirect` at all -- has just matched `Body::Array`. An
        // array of no items renders empty, which is what that answers.
        let items = self.array_slots_of(value).unwrap_or_default();
        self.unsent_array_string(&items, crate::version::LINE_END)
    }

    #[allow(
        clippy::wrong_self_convention,
        reason = "the interface name is the value model's, and `&mut self` is load-bearing \
                   for the lazy cache fill, not a style slip"
    )]
    pub(crate) fn to_text(&mut self, value: ObjRef) -> Cow<'_, [u8]> {
        match value.decode() {
            Decoded::Nil => return Cow::Borrowed(self.nil_name()),
            // Rendered into the same scratch field the inline arm below uses,
            // for the same reason: `to_string` would allocate a `Vec` per
            // read, and a tagged integer is a value that exists precisely so
            // that it need not be stored anywhere.
            Decoded::SmallInt(n) => {
                let at = write_small_int(&mut self.text_scratch, n);
                return Cow::Borrowed(&self.text_scratch[at..]);
            }
            // Copied into a scratch field and borrowed back out, rather than
            // returned as an owned `Vec`, because a short string is the most
            // common value there is and an allocation here would give back
            // everything inlining them saves.
            Decoded::Text(inline) => {
                let len = inline.len();
                self.text_scratch[..len].copy_from_slice(&inline);
                return Cow::Borrowed(&self.text_scratch[..len]);
            }
            Decoded::Heap { .. } => {}
        }

        let redirect = {
            let Some(object) = self.heap.get(value) else {
                return Cow::Borrowed(self.not_in_arena(value));
            };
            // A class renders its own name rather than anything the value
            // model holds.
            if matches!(object.body, Body::Class { .. }) {
                return Cow::Borrowed(self.not_in_arena(value));
            }
            self.redirect_of(&object.body)
        };
        match redirect {
            // `Cow::Owned`: the borrow this recursive call returns is tied
            // to `self`, not to `value`'s own object, so the two Cows
            // cannot share one lifetime.
            Redirect::StemDefault(default) => {
                return Cow::Owned(self.to_text(default).into_owned());
            }
            Redirect::StemSubclass(store) => return Cow::Owned(self.stem_subclass_text(store)),
            // **`string_value_text` and not `to_text`**, which is the
            // difference between the referent's name and its string
            // *conversion*, and the difference is observable: The string
            // request looks `MAKESTRING` up in the receiver's own behaviour and
            // a reference's holds no such name, so the conversion falls through
            // to the name. Over a `zz` holding a two-item array, `say
            // 'p' >zz` is `p an Array` where `say 'p' zz` is `p one` and `two`,
            // and over an instance whose class defines `makeString`, `say 'p'
            // >k` is the default name where `say 'p' k` runs the method.
            Redirect::VarRefValue(referenced) => {
                return Cow::Owned(self.unsent_string_value_text(referenced));
            }
            // A variable holding nothing reads as its own derived name,
            // which for a simple or stem symbol is the reference's own
            // spelling -- measured, `o = >vr` over an unassigned `vr` prints
            // `VR`.
            Redirect::VarRefUnset => {
                return Cow::Owned(self.unset_reference_name(value).to_vec());
            }
            // An array's string value is built here and stored nowhere, so it
            // is `Cow::Owned` and `try_text` answers `None` for one.
            Redirect::Array => return Cow::Owned(self.array_string_of(value)),
            // Derived from the class id and stored nowhere, the position an
            // array's own string value is in.
            Redirect::InstanceDefault(class) => {
                let id = crate::environment::default_object_name(self.classes().id_string(class));
                return Cow::Owned(id);
            }
            Redirect::EnhancedDefault(class) => {
                let id = enhanced_object_name(self.classes().id_string(class));
                return Cow::Owned(id);
            }
            Redirect::LongNumber => self.render_long_number(value),
            Redirect::None => {}
        }

        let object = self.heap.get_mut(value).expect("a live value");
        match &mut object.body {
            Body::Text { bytes, .. } => Cow::Borrowed(bytes.as_slice()),
            Body::Num {
                value: number,
                created_digits,
                created_form,
                text,
            } => Cow::Borrowed(num_rendering(number, *created_digits, *created_form, text)),
            // Reached for a `Body::Stem` with `default: None` too (the
            // `stem_default` check above only short-circuits the `Some`
            // case), rendering the object's own name.
            Body::Stem { name, .. } => Cow::Borrowed(&**name),
            // The object's name, which for every native class but one is the
            // `~objectName` the object carries. `NativeObject`'s own
            // `string_value` field carries where the two part and why.
            Body::Native(native) => Cow::Borrowed(native.string_value()),
            // the contents, whether or not `~objectName=` has named the buffer.
            // **One borrow of the state, not two**: a guard that asked
            // `state.buffer().is_some()` and an arm that asked again holds two
            // shared borrows across a `match` whose scrutinee a later arm
            // moves, which does not compile. A stream's state is not its
            // string value, so it takes the named-instance answer below.
            Body::Instance {
                native: Some(state),
                name,
                ..
            } => match (state.buffer(), state.pointer()) {
                (Some(buffer), _) => Cow::Borrowed(&buffer.bytes[..]),
                // A pointer's string value, held nowhere, which is why
                // `try_text` answers `None` for one.
                (_, Some(address)) => Cow::Owned(correxxt_core::pointer_to_string(address)),
                // The string value of a `String` subclass instance.
                _ if let Some(text) = state.text() => Cow::Borrowed(text),
                _ => match name {
                    Some(bytes) => Cow::Borrowed(bytes),
                    None => unreachable!("Redirect::InstanceDefault answers an unnamed instance"),
                },
            },
            // Reached only with a name set: the redirect above answers for
            // an instance that has none.
            Body::Instance { name, .. } => match name {
                Some(bytes) => Cow::Borrowed(bytes),
                None => unreachable!("Redirect::InstanceDefault answers an unnamed instance"),
            },
            other => unreachable!(
                "the value model only creates Text, Num, Stem, Array, Native and Instance, \
                 got {other:?}"
            ),
        }
    }

    /// What `.nil` renders as: the name `~objectName=` gave it, or `The NIL
    /// object`.
    pub(crate) fn nil_name(&self) -> &[u8] {
        self.nil_name.as_deref().unwrap_or(b"The NIL object")
    }

    /// Gives `.nil` the name `name`, as `~objectName=` does.
    pub(crate) fn set_nil_name(&mut self, name: &[u8]) {
        self.nil_name = Some(name.into());
    }

    /// The name `~objectName=` gave an instance, or `None` for one that still
    /// answers its class's default -- and `None` for every other value kind.
    pub(crate) fn instance_name(&self, value: ObjRef) -> Option<Vec<u8>> {
        match &self.heap.get(value)?.body {
            Body::Instance { name, .. } => name.as_ref().map(|bytes| bytes.to_vec()),
            _ => None,
        }
    }

    /// The bytes of `value`, borrowed from the value itself, or `None` when
    /// this value has no bytes anywhere for a shared borrow to reach.
    pub(crate) fn try_text(&self, value: ObjRef) -> Option<&[u8]> {
        match value.decode() {
            Decoded::Nil => return Some(self.nil_name()),
            Decoded::SmallInt(_) => return None,
            // A third cause of `None`, and the same one as a small integer:
            // the bytes live in the handle, which is a `Copy` local here, so
            // there is nothing outliving this call to borrow from.
            Decoded::Text(_) => return None,
            Decoded::Heap { .. } => {}
        }

        // The class arm `to_text` takes, in the same place and for the same
        // reason.
        let Some(object) = self.heap.get(value) else {
            return Some(self.not_in_arena(value));
        };
        if matches!(object.body, Body::Class { .. }) {
            return Some(self.not_in_arena(value));
        }
        match &object.body {
            Body::Text { bytes, .. } => Some(bytes.as_slice()),
            Body::Num { text, .. } => text.as_deref(),
            Body::Stem {
                default: Some(default),
                ..
            } => self.try_text(*default),
            Body::Stem { name, .. } => Some(name),
            // The string value `to_text` answers, which only `StackFrame`
            // separates from the default name.
            Body::Native(native) => Some(native.string_value()),
            // Joined on demand by `to_text` and held nowhere, which is one of
            // the causes of `None` this function's doc names.
            Body::Array { .. } => None,
            // A buffer's contents, as `to_text` answers them.
            Body::Instance {
                native: Some(state),
                ..
            } => state
                .text()
                .or_else(|| state.buffer().map(|buffer| &buffer.bytes[..])),
            Body::Instance { pools, .. } if let Some(store) = self.stem_store_in(pools) => {
                self.stem_subclass_try_text(store)
            }
            // The same cause for an instance nothing has named: `to_text`
            // derives those bytes from the class id and stores them nowhere.
            Body::Instance { name, .. } => name.as_deref(),
            // The variable's own bytes, chased here for the stem default's
            // reason one arm up; an unset variable borrows the reference's
            // own name, which is what it renders as.
            Body::VarRef(_) => self.reference_try_text(value),
            other => unreachable!(
                "the value model only creates Text, Num, Stem, Array, Native and Instance, \
                 got {other:?}"
            ),
        }
    }

    /// Makes `value`'s bytes reachable by [`try_text`](Self::try_text), and carries the ones
    /// that can never be.
    pub(crate) fn render(&mut self, value: ObjRef) -> Rendered {
        // Both of these are checked before `try_text`, because their bytes are
        // neither borrowable nor worth an allocation: they are written into
        // the `Rendered` itself, which the caller already owns.
        match value.decode() {
            Decoded::Text(inline) => {
                return Rendered {
                    value,
                    carried: Carried::Inline(inline),
                };
            }
            // A tagged integer's bytes live nowhere until something asks for
            // them, so `to_text` would leave them in the interpreter's single
            // scratch slot -- a `Cow::Borrowed` that the next call overwrites,
            // which is exactly what a `Rendered` may not hold. Rendered here
            // instead, into storage this value owns.
            Decoded::SmallInt(value_int) => {
                let mut buffer = [0u8; TEXT_SCRATCH];
                let at = write_small_int(&mut buffer, value_int);
                return Rendered {
                    value,
                    carried: Carried::Scratch {
                        buffer,
                        at: u8::try_from(at).expect("within TEXT_SCRATCH"),
                    },
                };
            }
            _ => {}
        }
        if self.try_text(value).is_some() {
            return Rendered {
                value,
                carried: Carried::Borrowable,
            };
        }
        let carried = match self.to_text(value) {
            Cow::Borrowed(_) => Carried::Borrowable,
            Cow::Owned(bytes) => Carried::Owned(bytes),
        };
        Rendered { value, carried }
    }

    /// Converts any value to a `Number`, or `NotNumeric` if it can never be
    /// one.
    // `&mut self` for the same reason `to_text` gives: this lazily fills
    // `Body::Text`'s `num` cache in place, which `to_*` alone would not imply.
    #[allow(
        clippy::wrong_self_convention,
        reason = "the interface name is the value model's, and `&mut self` is load-bearing \
                   for the lazy cache fill, not a style slip"
    )]
    #[inline]
    pub(crate) fn to_number(&mut self, value: ObjRef) -> Result<Number, NotNumeric> {
        self.number_of(value, false)
    }

    /// The number value of an argument: a value that is not a string or a
    /// number is read through the required-string protocol first, so an
    /// object whose `STRING` answers a number, or an `Array` of one such
    /// line, converts. `None` where the text is not a number.
    #[cold]
    #[inline(never)]
    pub(crate) fn requested_number(&mut self, value: ObjRef) -> Result<Option<Number>, Failure> {
        if let Ok(number) = self.to_number(value) {
            return Ok(Some(number));
        }
        let plain = match value.decode() {
            Decoded::Heap { .. } if !self.heap.is_class(value) => matches!(
                self.heap.get(value).map(|object| &object.body),
                None | Some(Body::Text { .. } | Body::Num { .. })
            ),
            Decoded::Heap { .. } => false,
            _ => true,
        };
        if plain {
            return Ok(None);
        }
        let text = self.number_string_value(value)?;
        Ok(self.to_number(text).ok())
    }

    /// [`Interp::requested_number`] for a method argument that has a check of
    /// its own, with `.nil` read through the required-string protocol too:
    /// with a `NOSTRING` trap, `'abc'~left(.nil)` raises `NOSTRING`.
    #[cold]
    #[inline(never)]
    pub(crate) fn requested_argument_number(
        &mut self,
        value: ObjRef,
    ) -> Result<Option<Number>, Failure> {
        if let Ok(number) = self.to_number(value) {
            return Ok(Some(number));
        }
        let text = self.number_string_value(value)?;
        Ok(self.to_number(text).ok())
    }

    /// [`Interp::to_number`] for the receiver of an operator: a `String`
    /// subclass instance is `NotNumeric` here, because the operator is sent to
    /// it rather than computed.
    #[inline]
    pub(crate) fn operand_number(&mut self, value: ObjRef) -> Result<Number, NotNumeric> {
        self.number_of(value, true)
    }

    #[inline]
    fn number_of(&mut self, value: ObjRef, receiver: bool) -> Result<Number, NotNumeric> {
        match value.decode() {
            Decoded::Nil => Err(NotNumeric),
            Decoded::SmallInt(n) => Ok(Number::from_i64(n)),
            Decoded::Text(inline) => self.inline_text_to_number(value, &inline),
            Decoded::Heap { .. } => self.heap_to_number(value, receiver),
        }
    }

    /// [`to_number`](Self::to_number)'s arm for a value whose bytes are in its own handle,
    /// answered from [`TextNumbers`] when that table has been asked before.
    #[inline(never)]
    fn inline_text_to_number(
        &mut self,
        value: ObjRef,
        inline: &[u8],
    ) -> Result<Number, NotNumeric> {
        let slot = TextNumbers::slot(value);
        if self.text_numbers.keys[slot] == value
            && let Some(parsed) = &self.text_numbers.parsed[slot]
        {
            return parsed.clone();
        }
        self.text_number_built(slot, value, inline)
    }

    /// [`Interp::inline_text_to_number`] where the slot holds no `Number`
    /// for `value` yet: filled, and a plain decimal's `Number` built from
    /// its `Scaled` and kept. Stored before it is handed back, so the parse
    /// is moved into the table and only the answer is copied.
    #[inline(never)]
    fn text_number_built(
        &mut self,
        slot: usize,
        value: ObjRef,
        inline: &[u8],
    ) -> Result<Number, NotNumeric> {
        if self.text_numbers.keys[slot] != value {
            self.text_numbers_fill(slot, value, inline);
        }
        let scaled = self.text_numbers.scaled[slot];
        self.text_numbers.parsed[slot]
            .get_or_insert_with(|| {
                Ok(scaled
                    .expect("a filled slot holds its parse one way or the other")
                    .to_number())
            })
            .clone()
    }

    /// Parses `inline` into [`TextNumbers`]' `slot` for `value`.
    fn text_numbers_fill(&mut self, slot: usize, value: ObjRef, inline: &[u8]) {
        self.text_numbers.keys[slot] = value;
        // A plain decimal, the spelling nearly every one has, is read
        // straight into its `Scaled`, and a `Number` is built from that
        // only for a caller that asks for one.
        if let Some(scaled) = Scaled::parse_plain(inline) {
            self.text_numbers.scaled[slot] = Some(scaled);
            self.text_numbers.parsed[slot] = None;
            return;
        }
        let parsed = Number::parse_bytes(inline).ok_or(NotNumeric);
        self.text_numbers.scaled[slot] = parsed.as_ref().ok().and_then(Number::scaled);
        self.text_numbers.parsed[slot] = Some(parsed);
    }

    /// `value` as a comparison's operand where no [`Number`] needs building:
    /// a tagged integer, or text in the handle whose parse [`TextNumbers`]
    /// holds. The same answers `to_number` gives, read without a copy.
    #[inline]
    pub(crate) fn quick_operand(&mut self, value: ObjRef) -> QuickOperand {
        match value.decode() {
            Decoded::SmallInt(small) => match Scaled::from_i64(small) {
                Some(scaled) => QuickOperand::Scaled(scaled, None),
                None => QuickOperand::Unknown,
            },
            Decoded::Text(inline) => {
                let slot = TextNumbers::slot(value);
                if self.text_numbers.keys[slot] != value {
                    self.text_numbers_fill(slot, value, &inline);
                }
                match (
                    self.text_numbers.scaled[slot],
                    &self.text_numbers.parsed[slot],
                ) {
                    (Some(scaled), _) => QuickOperand::Scaled(scaled, Some(inline)),
                    (None, Some(Err(_))) => QuickOperand::NotNumber(inline),
                    (None, _) => QuickOperand::Unknown,
                }
            }
            Decoded::Heap { .. } | Decoded::Nil => QuickOperand::Unknown,
        }
    }

    /// `value` as an arithmetic operand's [`Scaled`], where it is a plain
    /// string or number whose digits fit one: what [`Interp::to_number`]
    /// answers, without a [`Number`] copied out. `None` for every other
    /// value, which the general path then reads.
    #[inline]
    pub(crate) fn scaled_operand(&mut self, value: ObjRef) -> Option<Scaled> {
        match self.quick_operand(value) {
            QuickOperand::Scaled(scaled, _) => Some(scaled),
            QuickOperand::NotNumber(_) => None,
            QuickOperand::Unknown => match value.decode() {
                Decoded::Heap { .. } => self.heap_scaled(value),
                _ => None,
            },
        }
    }

    /// [`Interp::scaled_operand`]'s arm for a value in the arena: a number
    /// object, or a string whose parse its `num` cache keeps (filled here
    /// as [`Interp::to_number`] fills it).
    #[inline(never)]
    fn heap_scaled(&mut self, value: ObjRef) -> Option<Scaled> {
        match &mut self.heap.get_mut(value)?.body {
            Body::Num { value, .. } => value.scaled(),
            Body::Text { bytes, num } => {
                let held = keep_parse(bytes.as_slice(), num);
                let scaled = num
                    .as_ref()
                    .and_then(|cached| cached.as_ref().ok()?.scaled());
                if held > 0 {
                    self.charge_body_bytes(held);
                }
                scaled
            }
            _ => None,
        }
    }

    /// [`to_number`](Self::to_number)'s arm for a value that lives in the arena.
    #[inline(never)]
    fn heap_to_number(&mut self, value: ObjRef, receiver: bool) -> Result<Number, NotNumeric> {
        // **One lookup, and the stem redirect leaves through it rather than
        // behind it.** The redirect needs its `&mut self` back before it can
        // recurse; copying the default handle out of the arm is what ends the
        // borrow, and it ends it as completely as a separate lookup would.
        // Deciding the redirect first instead costs every value that is *not*
        // a stem with a default -- which is nearly all of them, `Body::Num`
        // above all -- a second walk of the arena to be told so.
        if self.heap.is_class(value) {
            // A class object is not a number. The call is for the tripwire
            // it carries, not for the bytes.
            let _ = self.not_in_arena(value);
            return Err(NotNumeric);
        }
        let Some(object) = self.heap.get_mut(value) else {
            let _ = self.not_in_arena(value);
            return Err(NotNumeric);
        };
        match &mut object.body {
            Body::Num { value, .. } => Ok(value.clone()),
            // Mirrors `to_text`'s own stem redirect above.
            Body::Stem {
                default: Some(default),
                ..
            } => {
                let default = *default;
                self.number_of(default, receiver)
            }
            Body::Text { bytes, num } => {
                let held = keep_parse(bytes.as_slice(), num);
                let number = match num {
                    Some(Ok(number)) => Ok((**number).clone()),
                    Some(Err(marker)) => Err(*marker),
                    None => unreachable!("keep_parse fills the cache"),
                };
                if held > 0 {
                    self.charge_body_bytes(held);
                }
                number
            }
            // A variable reference's number value is the referenced value's,
            // which is why `>vr + 1` is `6` and not 41.1. Read before the
            // borrow is taken again, the way the stem redirect is.
            Body::VarRef(_) => self.reference_number(value, receiver),
            // A `Body::Stem` with `default: None`, the arm the redirect
            // above leaves behind: parses the object's own name, the
            // same fallback `to_text` renders. No cache field
            // exists on `Body::Stem` to hold the parse the way
            // `Body::Text`'s `num` does, so this reparses on every
            // call rather than memoising -- a stem's derived name
            // almost never parses as a number, so there is nothing
            // costly to memoise in the common case, and a cache
            // field added just for this would be new state on
            // `Body::Stem` no other rule needs.
            Body::Stem { name, .. } => Number::parse_bytes(name).ok_or(NotNumeric),
            // A directory's rendering is `a Directory`-shaped text
            // and never numeric, so this answers the marker rather
            // than parsing what `to_text` would produce.
            Body::Native(_) => Err(NotNumeric),
            // **The marker whatever they render as**, because an operator is
            // sent to its left operand as a message and neither answers one: `a
            // = (1,); say a + 1` and `o~objectName = '123'; say o + 1` both
            // raise 97.1 even though each renders as a number, and the
            // comparisons `say (a = 1)` and `say (o = 123)` are both `0` where
            // parsing that rendering gives `1`.
            // `Interp::operator_operand_gap` is what reports them, and it is
            // reached only where this answers `NotNumeric` -- the premise
            // `a_value_the_operator_gap_names_parses_as_no_number` holds. A
            // `String` subclass instance's bytes are read as a base string's
            // are.
            Body::Instance {
                native: Some(state),
                ..
            } if !receiver && let Some(text) = state.text() => {
                Number::parse_bytes(text).ok_or(NotNumeric)
            }
            Body::Array { .. } | Body::Instance { .. } => Err(NotNumeric),
            other => {
                unreachable!(
                    "the value model only creates Text, Num, Stem, Array, Native and Instance, \
                     got {other:?}"
                )
            }
        }
    }
}

/// The integer a literal's bytes spell, when those bytes are exactly that
/// integer's own rendering.
pub(crate) fn canonical_small_int(bytes: &[u8]) -> Option<i64> {
    let (negative, digits) = match bytes.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, bytes),
    };
    let (&first, rest) = digits.split_first()?;
    if !first.is_ascii_digit() {
        return None;
    }
    // `-0` is excluded by the same clause that excludes `05`: both render as
    // something other than their own source bytes.
    if first == b'0' && (!rest.is_empty() || negative) {
        return None;
    }
    let mut magnitude = i64::from(first - b'0');
    for &byte in rest {
        if !byte.is_ascii_digit() {
            return None;
        }
        magnitude = magnitude
            .checked_mul(10)?
            .checked_add(i64::from(byte - b'0'))?;
    }
    let value = if negative { -magnitude } else { magnitude };
    (SMALL_INT_MIN..=SMALL_INT_MAX)
        .contains(&value)
        .then_some(value)
}

/// Powers of ten, up to the widest one an `i64` can hold.
const POW10: [u64; 19] = [
    1,
    10,
    100,
    1_000,
    10_000,
    100_000,
    1_000_000,
    10_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
    100_000_000_000,
    1_000_000_000_000,
    10_000_000_000_000,
    100_000_000_000_000,
    1_000_000_000_000_000,
    10_000_000_000_000_000,
    100_000_000_000_000_000,
    1_000_000_000_000_000_000,
];

/// Whether `value` is written in at most `digits` significant digits, so
/// that rounding it to that precision is the identity.
pub(crate) fn within_digits(value: i64, digits: u64) -> bool {
    digits >= u64::cast_from(POW10.len())
        || value.unsigned_abs() < POW10[usize::try_from(digits).expect("below POW10.len()")]
}

/// The bound [`within_digits`] and [`ObjRef::small_int`] together put on a
/// small-integer result under `digits`: a value `v` with `|v| < bound` is one
/// [`exact_small_int`] answers a handle for. Conservative by one at the
/// handle's own lower end, which only sends that value the general way.
#[cfg(feature = "jit")]
pub(crate) fn small_int_bound(digits: u64) -> i64 {
    let handle = correxxt_core::SMALL_INT_MAX;
    match POW10.get(usize::try_from(digits).unwrap_or(usize::MAX)) {
        Some(&power) => i64::try_from(power).map_or(handle, |power| power.min(handle)),
        None => handle,
    }
}

/// An exact integer result as a `SmallInt`, when that handle is the same
/// value [`Interp::number`] would have produced for it -- and `None` when it
/// is not, so the caller runs the general path instead.
pub(crate) fn exact_small_int(value: i64, digits: u64) -> Option<ObjRef> {
    within_digits(value, digits)
        .then(|| ObjRef::small_int(value))
        .flatten()
}

/// [`exact_small_int`] asked of a rendering rather than a value: the tag when
/// `rendered` is exactly what it renders back, and `None` when the two would
/// differ.
fn rendered_small_int(rendered: &[u8], digits: u64) -> Option<ObjRef> {
    let value: i64 = str::from_utf8(rendered).ok()?.parse().ok()?;
    (value.to_string().as_bytes() == rendered)
        .then(|| exact_small_int(value, digits))
        .flatten()
}

/// Whether `value` qualifies for the inline `ObjRef::SmallInt` tag under
/// `created_digits`, and its payload if so (D15).
pub(crate) struct Rendered {
    value: ObjRef,
    carried: Carried,
}

/// What [`Interp::render`] had to take a copy of, if anything.
enum Carried {
    /// Nothing: the bytes are where they were and `try_text` reaches them.
    Borrowable,
    /// A rendering that existed nowhere before and does not fit the scratch
    /// arm below -- a stem resolving to a value whose own bytes are already a
    /// copy.
    Owned(Vec<u8>),
    /// Bytes that live in the handle. Copied here rather than allocated,
    /// which is what keeps an inline string free at a call site that needs
    /// several operands' bytes at once.
    Inline(InlineText),
    /// A tagged integer's digits, written into this `Rendered` itself. The
    /// same trade [`Carried::Inline`] makes: the caller already owns this, so
    /// a value that exists only as a tag costs no allocation to read.
    Scratch { buffer: [u8; TEXT_SCRATCH], at: u8 },
}

/// Where a chain of links ends ([`Interp::referent`] and
/// [`Interp::chain_end`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Referent {
    /// A value that is not a reference.
    Value(ObjRef),
    /// A variable holding nothing, read through the reference named (`None`
    /// for the first).
    Unset(Option<ObjRef>),
    /// A chain that leads back to one of its own links: a variable that
    /// refers to itself, directly or through other variables and stem
    /// defaults.
    Cycle,
}

/// One link of a chain ([`Interp::chain_from`]).
enum Link {
    /// A `>name` reference, with the value its variable holds.
    Reference(Option<ObjRef>),
    /// A stem's default, or the stem a `Stem` subclass instance holds.
    Default(ObjRef),
}

/// The messages the stems of one activity are forwarding to their values,
/// one inside the other ([`Interp::forwarded`]).
pub(crate) struct Forwarding {
    pub(crate) activity: crate::scheduler::ActivityId,
    /// How many are nested.
    pub(crate) depth: usize,
    /// The receiver and activation depth of the forward at the last power
    /// of two of `depth`.
    pub(crate) anchor: Option<(ObjRef, usize)>,
}

/// A chain of links walked to its end ([`Interp::chain_from`]).
struct Chain {
    /// Where the whole chain ends.
    end: Referent,
    /// Whether a reference lies on the chain.
    through_reference: bool,
}

/// What a value's text has to be read from somewhere other than the object
/// holding it.
#[derive(Copy, Clone)]
enum Redirect {
    /// A stem with a default answers *as* that default.
    StemDefault(ObjRef),
    /// A `>name` reference answers *as* the variable it names, whose value is
    /// read at the moment of the ask rather than captured: `o = >vr` then `vr =
    /// 'changed'` leaves `o~value` reading `changed`.
    VarRefValue(ObjRef),
    /// The same for a reference whose chain ends at a variable holding
    /// nothing, which reads as that variable's derived name, and for a cyclic
    /// one, which reads as its own ([`Interp::unset_reference_name`]).
    VarRefUnset,
    /// An array joins its items, which the arm reads back out of the object.
    Array,
    /// An instance nothing has named, which renders as its class's id with an
    /// article in front and stores those bytes nowhere.
    InstanceDefault(ObjRef),
    /// The same for an instance `Class~enhanced` built, which renders as
    /// `enhanced` and its class's id.
    EnhancedDefault(ObjRef),
    /// A `Stem` subclass instance answers as the `Body::Stem` it holds.
    StemSubclass(ObjRef),
    /// A number not yet rendered whose rendering may be longer than
    /// [`correxxt_core::UNCOUNTED_RENDERING`], made by
    /// [`Interp::render_long_number`] before the body is read.
    LongNumber,
    /// The object's own body holds the text.
    None,
}

/// The default name of an object `Class~enhanced` built, which takes no
/// article.
pub(crate) fn enhanced_object_name(id: &[u8]) -> Vec<u8> {
    [b"enhanced ", id].concat()
}

impl Interp {
    /// Which value `body` answers *as*, rather than out of its own storage.
    fn redirect_of(&self, body: &Body) -> Redirect {
        match body {
            Body::Stem {
                default: Some(default),
                ..
            } => Redirect::StemDefault(*default),
            Body::Array { .. } => Redirect::Array,
            // A buffer's own body holds the text; a stream's does not -- its
            // string value is the name a Rexx `expose`d variable keeps, so it
            // takes the ordinary instance arms below.
            Body::Instance {
                native: Some(state),
                ..
            } if state.renders_its_own_string_value() => Redirect::None,
            Body::Instance { .. } => self.instance_redirect(body),
            Body::VarRef(reference) => self.reference_redirect(reference),
            Body::Num {
                value, text: None, ..
            } if value.rendering_bound() > correxxt_core::UNCOUNTED_RENDERING => {
                Redirect::LongNumber
            }
            _ => Redirect::None,
        }
    }

    /// Renders `value`, a number with no rendering yet, into its body, and
    /// counts what the rendering holds toward the heap limit
    /// ([`Body::held_bytes`]), which [`num_rendering`] cannot where the body
    /// is borrowed for the answer.
    #[cold]
    #[inline(never)]
    fn render_long_number(&mut self, value: ObjRef) {
        let Some(object) = self.heap.get_mut(value) else {
            return;
        };
        let before = object.body.held_bytes();
        if let Body::Num {
            value: number,
            created_digits,
            created_form,
            text,
        } = &mut object.body
        {
            num_rendering(number, *created_digits, *created_form, text);
        }
        let after = object.body.held_bytes();
        self.rehold_charged(before, after);
    }

    // The two arms below are out of line so that `redirect_of` itself needs
    // no saved registers on the path every heap string takes.

    /// [`Interp::redirect_of`] for an instance that does not render its own
    /// state.
    #[inline(never)]
    fn instance_redirect(&self, body: &Body) -> Redirect {
        let Body::Instance {
            class,
            name,
            pools,
            own,
            ..
        } = body
        else {
            return Redirect::None;
        };
        // The string value of a `Stem` subclass instance.
        if let Some(store) = self.stem_store_in(pools) {
            return Redirect::StemSubclass(store);
        }
        match name {
            None if own.as_ref().is_some_and(|own| own.is_enhanced_instance()) => {
                Redirect::EnhancedDefault(*class)
            }
            None => Redirect::InstanceDefault(*class),
            Some(_) => Redirect::None,
        }
    }

    /// [`Interp::redirect_of`] for a `>name` reference: the value its whole
    /// chain ends at.
    #[inline(never)]
    fn reference_redirect(&self, reference: &VarRef) -> Redirect {
        match self.chain_from(self.referenced_value(reference)).end {
            Referent::Value(value) => Redirect::VarRefValue(value),
            Referent::Unset(_) | Referent::Cycle => Redirect::VarRefUnset,
        }
    }

    /// The value the variable a reference names currently holds, `None` for
    /// one holding nothing.
    pub(crate) fn referenced_value(&self, reference: &VarRef) -> Option<ObjRef> {
        match reference.home {
            VarRefHome::Cell(cell) => self.roots.slot_value(cell),
            VarRefHome::Instance { owner, scope } => {
                match self.heap.get(owner).map(|object| &object.body) {
                    Some(Body::Instance { pools, .. }) => pools.get(scope, &reference.name),
                    _ => None,
                }
            }
        }
    }

    /// The link `current` is, or `None` for a value that is none: a reference
    /// leads to the value its variable holds, a stem with a default to that
    /// default, and a `Stem` subclass instance to its stem.
    fn chain_link(&self, current: ObjRef) -> Option<Link> {
        let Decoded::Heap { .. } = current.decode() else {
            return None;
        };
        match &self.heap.get(current)?.body {
            Body::VarRef(reference) => Some(Link::Reference(self.referenced_value(reference))),
            Body::Stem {
                default: Some(default),
                ..
            } => Some(Link::Default(*default)),
            Body::Instance { pools, .. } => self.stem_store_in(pools).map(Link::Default),
            _ => None,
        }
    }

    /// The chain of links starting at `first`, the value a reference's
    /// variable holds (`None` for one holding nothing; an [`Referent::Unset`]
    /// then names no reference), walked to its end. A chain that leads back
    /// to one of its links ends in a cycle: it is stepped twice as fast as a
    /// second walk over it, and a chain that does not end meets itself.
    #[cold]
    #[inline(never)]
    fn chain_from(&self, first: Option<ObjRef>) -> Chain {
        let mut last = None;
        let mut through_reference = false;
        let mut slow = first;
        let mut fast = first;
        loop {
            for _ in 0..2 {
                let Some(current) = fast else {
                    return Chain {
                        end: Referent::Unset(last),
                        through_reference,
                    };
                };
                match self.chain_link(current) {
                    Some(Link::Reference(next)) => {
                        last = Some(current);
                        through_reference = true;
                        fast = next;
                    }
                    Some(Link::Default(next)) => fast = Some(next),
                    None => {
                        return Chain {
                            end: Referent::Value(current),
                            through_reference,
                        };
                    }
                }
            }
            slow = slow.and_then(|current| match self.chain_link(current) {
                Some(Link::Reference(next)) => next,
                Some(Link::Default(next)) => Some(next),
                None => None,
            });
            if slow.is_some() && slow == fast {
                return Chain {
                    end: Referent::Cycle,
                    through_reference,
                };
            }
        }
    }

    /// Where the chain of references starting at `value` ends: `value`
    /// itself when it is not a reference, the reference whose variable holds
    /// nothing, or [`Referent::Cycle`] where the references lead back to one
    /// of their own. What a reference forwards goes here; a stem reached this
    /// way answers for its own default.
    #[cold]
    #[inline(never)]
    pub(crate) fn referent(&self, value: ObjRef) -> Referent {
        let mut last = None;
        let mut slow = Some(value);
        let mut fast = Some(value);
        loop {
            for _ in 0..2 {
                let Some(current) = fast else {
                    return Referent::Unset(last);
                };
                let Some(reference) = self.as_variable_reference(current) else {
                    return Referent::Value(current);
                };
                last = Some(current);
                fast = self.referenced_value(reference);
            }
            slow = slow
                .and_then(|current| self.as_variable_reference(current))
                .and_then(|reference| self.referenced_value(reference));
            if slow.is_some() && slow == fast {
                return Referent::Cycle;
            }
        }
    }

    /// Where the whole chain of links starting at `value` ends, references
    /// and stem defaults alike.
    pub(crate) fn chain_end(&self, value: ObjRef) -> Referent {
        self.chain_from(Some(value)).end
    }

    /// Whether the whole chain of links starting at `value` leads back to
    /// one of its links.
    pub(crate) fn chain_is_cyclic(&self, value: ObjRef) -> bool {
        matches!(self.chain_end(value), Referent::Cycle)
    }

    /// Runs `forward`, a message the stem `receiver` forwards to its value.
    /// A value that leads back to the stem forwards without end, which is
    /// 11.1, the error unbounded recursion answers: the forwards nested in
    /// one another on the running activity are counted
    /// ([`Interp::forwardings`]), the one at each power of two is remembered
    /// by its receiver and activation depth, and a forward inside it that
    /// repeats that pair, with no activation of its own between, is the
    /// cycle come round. Nothing walks the chain, so a forward answered after
    /// one hop costs one hop. The stack is checked as an expression level
    /// checks it, for a chain that grows under the forwards.
    pub(crate) fn forwarded<T>(
        &mut self,
        anchor: *const T,
        receiver: ObjRef,
        forward: impl FnOnce(&mut Self) -> Result<Option<ObjRef>, Failure>,
    ) -> Result<Option<ObjRef>, Failure> {
        if self.stack_exhausted(anchor) {
            return Err(crate::error::Raised::insufficient_stack().into());
        }
        let activity = self.running_activity();
        let index = self
            .forwardings
            .iter()
            .position(|forwarding| forwarding.activity == activity)
            .unwrap_or_else(|| {
                self.forwardings.push(Forwarding {
                    activity,
                    depth: 0,
                    anchor: None,
                });
                self.forwardings.len() - 1
            });
        let depth = self.forwardings[index].depth + 1;
        let at = (receiver, self.activation_depth());
        let saved = self.forwardings[index].anchor;
        if !depth.is_power_of_two() && saved == Some(at) {
            if depth == 1 {
                self.forwardings.swap_remove(index);
            }
            return Err(crate::error::Raised::insufficient_stack().into());
        }
        if depth.is_power_of_two() {
            self.forwardings[index].anchor = Some(at);
        }
        self.forwardings[index].depth = depth;
        let result = forward(self);
        let index = self
            .forwardings
            .iter()
            .position(|forwarding| forwarding.activity == activity)
            .expect("a forwarding activity keeps its entry until its outermost forward ends");
        if depth == 1 {
            self.forwardings.swap_remove(index);
        } else {
            let forwarding = &mut self.forwardings[index];
            forwarding.depth = depth - 1;
            forwarding.anchor = saved;
        }
        result
    }

    /// The name an unset reference renders as: that of `last`, the reference
    /// whose variable holds nothing, or of `value` for a chain with none.
    fn unset_name(&self, last: Option<ObjRef>, value: ObjRef) -> &[u8] {
        self.as_variable_reference(last.unwrap_or(value))
            .map_or(&[][..], |reference| &reference.name)
    }

    /// [`Interp::number_of`] of the reference `value`: the number of the
    /// value its chain ends at.
    #[cold]
    #[inline(never)]
    fn reference_number(&mut self, value: ObjRef, receiver: bool) -> Result<Number, NotNumeric> {
        match self.chain_end(value) {
            Referent::Value(referenced) => self.number_of(referenced, receiver),
            // An unset variable reads as its own name, which parses as a
            // number only if the name spells one -- it cannot, since a symbol
            // beginning with a digit is a literal. A cycle has no value to
            // parse.
            Referent::Unset(_) | Referent::Cycle => Err(NotNumeric),
        }
    }

    /// The name the reference `value` renders as where its chain ends at no
    /// value: the variable holding nothing at the chain's end, or for a cycle
    /// `value`'s own.
    #[cold]
    #[inline(never)]
    fn unset_reference_name(&self, value: ObjRef) -> &[u8] {
        let reference = match self.chain_end(value) {
            Referent::Unset(Some(last)) => last,
            _ => value,
        };
        self.as_variable_reference(reference)
            .map_or(&[][..], |reference| &reference.name)
    }

    /// [`Interp::try_text`] of the reference `value`: the bytes of the value
    /// its chain ends at, where they are borrowable, or the name it renders as.
    #[cold]
    #[inline(never)]
    fn reference_try_text(&self, value: ObjRef) -> Option<&[u8]> {
        match self.chain_end(value) {
            Referent::Value(referenced) if self.array_slots(referenced).is_some() => None,
            Referent::Value(referenced) => self.try_text(referenced),
            Referent::Unset(_) | Referent::Cycle => Some(self.unset_reference_name(value)),
        }
    }

    /// [`Interp::try_text`] of a `Stem` subclass instance's stem `store`: the
    /// bytes of the value its chain ends at, the name of the unset reference
    /// it ends at, or the stem's own name where the chain leads back.
    #[cold]
    #[inline(never)]
    fn stem_subclass_try_text(&self, store: ObjRef) -> Option<&[u8]> {
        match self.chain_from(Some(store)).end {
            Referent::Value(end) => self.try_text(end),
            Referent::Unset(last) => Some(self.unset_name(last, store)),
            Referent::Cycle => self.stem_name(store),
        }
    }

    /// [`Interp::to_text`] of a `Stem` subclass instance's stem `store`, on
    /// the same terms: the chain's end rendered as a reference on the chain
    /// renders it, else as the stem renders its default.
    #[cold]
    #[inline(never)]
    fn stem_subclass_text(&mut self, store: ObjRef) -> Vec<u8> {
        let chain = self.chain_from(Some(store));
        match chain.end {
            Referent::Value(end) if chain.through_reference => self.unsent_string_value_text(end),
            Referent::Value(end) => self.to_text(end).into_owned(),
            Referent::Unset(last) => self.unset_name(last, store).to_vec(),
            Referent::Cycle => self.stem_name(store).unwrap_or_default().to_vec(),
        }
    }

    /// [`Interp::text_len`] of a `Stem` subclass instance's stem `store`, on
    /// the same terms.
    #[cold]
    #[inline(never)]
    fn stem_subclass_text_len(&mut self, store: ObjRef) -> usize {
        let chain = self.chain_from(Some(store));
        match chain.end {
            Referent::Value(end) if chain.through_reference => {
                self.unsent_string_value_text(end).len()
            }
            Referent::Value(end) => self.text_len_inner(end),
            Referent::Unset(last) => self.unset_name(last, store).len(),
            Referent::Cycle => self.stem_name(store).map_or(0, <[u8]>::len),
        }
    }

    /// A stem's own name, or `None` for a value that is not a stem.
    fn stem_name(&self, value: ObjRef) -> Option<&[u8]> {
        match &self.heap.get(value)?.body {
            Body::Stem { name, .. } => Some(name),
            _ => None,
        }
    }

    /// [`Interp::referenced_value`] for a reference named by its handle, with
    /// an unset variable's derived name materialised as a string.
    pub(crate) fn referenced_object(&mut self, value: ObjRef) -> Option<ObjRef> {
        let reference = self.as_variable_reference(value)?;
        match self.referenced_value(reference) {
            Some(referenced) => Some(referenced),
            None => {
                let name = reference.name.to_vec();
                Some(self.text_built(name))
            }
        }
    }

    /// The bytes `value`, a `>name` reference, renders as: the name of the referenced
    /// variable's value, a string's own bytes.
    pub(crate) fn as_variable_reference(&self, value: ObjRef) -> Option<&VarRef> {
        match &self.heap.get(value)?.body {
            Body::VarRef(reference) => Some(reference),
            _ => None,
        }
    }
}

impl Rendered {
    /// The bytes, where they were carried in the handle -- which is the
    /// whole string, and at most [`correxxt_core::INLINE_TEXT`] bytes.
    pub(crate) fn inline(&self) -> Option<&[u8]> {
        match &self.carried {
            Carried::Inline(inline) => Some(inline),
            _ => None,
        }
    }

    /// The bytes, borrowed from the interpreter's heap wherever
    /// [`Interp::render`] left them there.
    pub(crate) fn text<'a>(&'a self, interp: &'a Interp) -> &'a [u8] {
        match &self.carried {
            Carried::Owned(bytes) => bytes,
            Carried::Inline(inline) => inline,
            Carried::Scratch { buffer, at } => &buffer[usize::from(*at)..],
            Carried::Borrowable => interp
                .try_text(self.value)
                .expect("`render` carried no bytes, so it left them borrowable"),
        }
    }
}

/// Where [`Interp::plain_bytes`] puts an operand's bytes when they live in
/// the handle rather than in the heap.
pub(crate) struct PieceSlot {
    inline: Option<InlineText>,
    digits: [u8; TEXT_SCRATCH],
}

impl PieceSlot {
    #[inline]
    pub(crate) fn new() -> PieceSlot {
        PieceSlot {
            inline: None,
            digits: [0; TEXT_SCRATCH],
        }
    }

    /// The bytes of an inline string or a tagged integer, which live in the
    /// handle and so in this slot rather than anywhere in the heap, or `None`
    /// for any other value.
    #[inline]
    pub(crate) fn handle_bytes(&mut self, value: ObjRef) -> Option<&[u8]> {
        match value.decode() {
            Decoded::Text(inline) => Some(self.inline.insert(inline)),
            Decoded::SmallInt(int) => {
                let at = write_small_int(&mut self.digits, int);
                Some(&self.digits[at..])
            }
            Decoded::Heap { .. } | Decoded::Nil => None,
        }
    }
}

impl Interp {
    /// The bytes of a string or a tagged integer, which is what nearly every
    /// concatenation operand is, or `None` for any other value. These are the
    /// bytes [`Interp::render`] answers for the same value; it reaches a heap
    /// string's bytes once to decide they are borrowable and again when they
    /// are read, where this reaches them once.
    #[inline]
    pub(crate) fn plain_bytes<'a>(
        &'a self,
        value: ObjRef,
        slot: &'a mut PieceSlot,
    ) -> Option<&'a [u8]> {
        match value.decode() {
            Decoded::Heap { .. } => match self.heap.get(value).map(|object| &object.body) {
                Some(Body::Text { bytes, .. }) => Some(bytes),
                _ => None,
            },
            _ => slot.handle_bytes(value),
        }
    }
}

/// [`Interp::number`]'s inline handle for a value with a fractional part
/// whose rendering fits the handle, or `None`.
#[inline(never)]
fn short_fraction(value: &Number, created_digits: u32, created_form: Form) -> Option<ObjRef> {
    let mut short = [0u8; correxxt_core::INLINE_TEXT];
    let length = value.write_short_fraction(u64::from(created_digits), &mut short)?;
    debug_assert_eq!(
        &short[..length],
        value
            .format_form(u64::from(created_digits), created_form)
            .as_bytes()
    );
    ObjRef::inline_text(&short[..length])
}

/// The handle [`Interp::number`] makes of `value` at `digits` where that is a
/// tagged integer or a short fraction's inline rendering, built from the
/// scaled parts; `None` where it would be anything else.
pub(crate) fn scaled_handle(value: Scaled, digits: u64) -> Option<ObjRef> {
    let (mantissa, exponent) = value.parts();
    if exponent == 0 {
        // A value of at most DIGITS digits with no exponent renders as the
        // integer it is.
        return (digits >= u64::from(value.digit_count()))
            .then(|| ObjRef::small_int(mantissa))
            .flatten();
    }
    let mut short = [0u8; correxxt_core::INLINE_TEXT];
    let length = value.write_short_fraction(digits, &mut short)?;
    ObjRef::inline_text(&short[..length])
}

fn small_int_for(value: &Number, created_digits: u32) -> Option<i64> {
    let whole = value.rendered_integer(u64::from(created_digits))?;
    (SMALL_INT_MIN..=SMALL_INT_MAX)
        .contains(&whole)
        .then_some(whole)
}

#[cfg(test)]
mod tests;

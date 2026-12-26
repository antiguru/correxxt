//! The required-string protocol: `request("STRING")`, `makeString`, and the
//! fallbacks behind them.

use super::{Body, Decoded, Failure, Interp, ObjRef, Primitive, Raised};
use crate::value::Referent;
use rustc_hash::FxHashSet;

/// What the protocol's conversion limbs answered, before anything is built.
enum RequiredString {
    Object(ObjRef),
    Bytes(Vec<u8>),
}

/// The message `Object~request("STRING")` looks for, and the one limb of the
/// required-string protocol a program can write.
pub(crate) const MAKESTRING: &[u8] = b"MAKESTRING";

/// The message that asks an object for a value of a class.
const REQUEST: &[u8] = b"REQUEST";

/// What the default string value sends.
pub(crate) const OBJECTNAME: &[u8] = b"OBJECTNAME";

/// What the default object name sends for an object nothing has named and
/// whose class is not a base class.
pub(crate) const DEFAULTNAME: &[u8] = b"DEFAULTNAME";

/// The required-string protocol's last limb, past every conversion.
pub(crate) const STRING: &[u8] = b"STRING";

/// What a value's own string value is, before the protocol's fallbacks: the
/// value itself, the object a `makeString` answered, bytes no object holds, or
/// nothing.
enum StringConversion {
    /// The object that *is* the string value: the value itself, or a stem's
    /// own default value, or what a `makeString` answered.
    Object(ObjRef),
    /// The string value as bytes no object holds.
    Bytes(Vec<u8>),
    /// An array, whose string value is its items joined.
    Array(ObjRef),
    /// The receiver's behaviour has a `makeString` to send.
    MakeString,
    /// None of those, which is `.nil` from the string request's point of view.
    None,
}

impl Interp {
    /// The string read by a comparison. A bare stem supplies the rendering
    /// of its default through NOSTRING (r[expr.comparison.stem]).
    #[inline]
    pub(crate) fn comparison_string_value(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        if self.is_stem_object(value) {
            let readable = self.stem_string_value_text(value)?;
            return self.fallback_string_value(value, readable);
        }
        self.required_string_value(value)
    }

    /// Requests a string value, falling back to the receiver's readable
    /// string representation and offering NOSTRING when conversion fails.
    #[inline]
    pub(crate) fn required_string_value(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        // **A string and a small integer are their own string value**, and
        // that is the answer whether the latch is armed or clear:
        // `classify_string_conversion`'s first arm returns
        // `StringConversion::Object(value)` for both, before it touches
        // `self`, allocates, or looks at the heap. Answering here rather than
        // three calls deeper is what keeps an armed interpreter from paying
        // `required_string_dispatch` + `required_string_answer` +
        // `classify_string_conversion` for every operand of every comparison.
        if matches!(value.decode(), Decoded::SmallInt(_) | Decoded::Text(_)) {
            return Ok(value);
        }
        // A stem is the one value that takes another way here, and asking is
        // one inlined look at the value's slot.
        if self.heap.is_live_stem(value) {
            return self.required_string_of_stem(value);
        }
        self.required_string_protocol(value)
    }

    /// [`Interp::required_string_value`] of a stem, out of line so that the
    /// test above is all that its callers carry.
    ///
    /// **A stem offers NOSTRING wherever a string is required**
    /// (r[cond.nostring.stem]), with its string representation as the
    /// description and as the replacement. A stem whose chain of defaults
    /// loops keeps the protocol's conversion, which runs out of stack as any
    /// loop does.
    #[inline(never)]
    fn required_string_of_stem(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        if matches!(self.chain_end(value), Referent::Cycle) {
            return self.required_string_protocol(value);
        }
        let readable = self.stem_string_value_text(value)?;
        self.fallback_string_value(value, readable)
    }

    /// [`Interp::required_string_value`] of a value read as a number or a
    /// truth value, where a stem is read through its default and offers no
    /// NOSTRING of its own (r[cond.nostring.stem.number]).
    #[inline]
    pub(crate) fn number_string_value(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        if matches!(value.decode(), Decoded::SmallInt(_) | Decoded::Text(_)) {
            return Ok(value);
        }
        self.required_string_protocol(value)
    }

    /// The protocol's own conversion of a value that is not an inline string
    /// or number, and not a stem read as a string.
    #[inline]
    fn required_string_protocol(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        if self.reqstr_armed {
            // **A heap string or number is its own string value as much as an
            // inline one is** -- the same `classify_string_conversion` arm
            // answers `Object(value)` for `Body::Text` and `Body::Num`. It
            // costs the heap lookup that arm makes anyway, and it keeps the
            // `push_temp`, because unlike the two decodings above this value
            // does live in the arena and the caller's rooting of it is not
            // this function's to assume.
            if matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Text { .. } | Body::Num { .. })
            ) {
                self.roots.activity_mut().push_temp(value);
                return Ok(value);
            }
            return self.required_string_dispatch(value);
        }
        debug_assert!(
            unshared!(self, self.required_string_latch_holds(value)),
            "the required-string latch is off where the protocol would answer differently \
             or raise"
        );
        Ok(value)
    }

    /// Whether a `SIGNAL ON` trap or an active CATCH clause takes NOSTRING
    /// now, which turns a rendering into a raise (`r[instr.catch.trapped]`).
    fn nostring_trapped(&self) -> bool {
        self.trap_or_catch_for(b"NOSTRING", crate::ir::drive::RaisedCode::None)
            .is_some_and(|trap| !trap.call)
    }

    /// Whether the fast path is the right answer for `value` with the latch
    /// clear -- one test per limb the latch claims cannot fire.
    fn required_string_latch_holds(&mut self, value: ObjRef) -> bool {
        // Limb 3's route, and it is not about `value` at all: a trap that
        // could take NOSTRING while the latch is clear is wrong for every
        // rendered object, because `Interp::exec_condition_trap` is what arms
        // both and a clear latch here means it did not. The gate is the same
        // one `required_string_dispatch` applies, so this fires exactly where
        // that would have raised.
        if self.nostring_trapped() || self.condition_raises_syntax(b"NOSTRING") {
            return false;
        }
        // Limb 1's route: the conversion limbs, run in full, against the
        // rendering the fast path hands back instead.
        let expected = self.to_text(value).into_owned();
        let answered = match self.required_string_answer(value) {
            Ok(answered) => answered,
            Err(_) => return false,
        };
        let bytes = match answered {
            Some(RequiredString::Object(text)) => self.to_text(text).into_owned(),
            Some(RequiredString::Bytes(bytes)) => bytes,
            // The object's name, which is what the fast path's own rendering of
            // an object with no string value comes to.
            None => match self.string_value_text(value) {
                Ok(bytes) => bytes,
                Err(_) => return false,
            },
        };
        bytes == expected
    }

    /// **The answer is rooted here and not at the call sites.** A `makeString`
    /// can allocate and can collect, and both fallbacks below build a string
    /// of their own, so every value this returns is one the caller did not
    /// have a root for. Rooting once, on the arm that can produce a fresh
    /// object, is what keeps the gate above free of a temp push per rendered
    /// value.
    #[cold]
    #[inline(never)]
    fn required_string_dispatch(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        match self.required_string_answer(value) {
            Ok(Some(RequiredString::Object(text))) => {
                self.roots.activity_mut().push_temp(text);
                return Ok(text);
            }
            Ok(Some(RequiredString::Bytes(bytes))) => {
                let text = self.text_built(bytes);
                self.roots.activity_mut().push_temp(text);
                return Ok(text);
            }
            Ok(None) => {}
            Err(failure) => {
                self.blame_request(value);
                return Err(failure);
            }
        }
        let (value, readable) = self.readable_string(value)?;
        self.fallback_string_value(value, readable)
    }

    /// The string value of `value`, or its readable string representation
    /// where it has none, without offering NOSTRING.
    #[cold]
    pub(crate) fn unoffered_string_text(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        if self.is_acyclic_stem(value) {
            return self.stem_string_value_text(value);
        }
        match self.required_string_answer(value) {
            Ok(Some(RequiredString::Object(text))) => Ok(self.to_text(text).into_owned()),
            Ok(Some(RequiredString::Bytes(bytes))) => Ok(bytes),
            Ok(None) => Ok(self.readable_string(value)?.1),
            Err(failure) => {
                self.blame_request(value);
                Err(failure)
            }
        }
    }

    /// The readable string representation of `value`, which has no string
    /// value, after the object that it is of and that NOSTRING names.
    fn readable_string(&mut self, value: ObjRef) -> Result<(ObjRef, Vec<u8>), Failure> {
        // A reference whose referenced value has no string value stands for
        // that value from here on: it is the object causing NOSTRING, and the
        // object sent `STRING` (rexxref condtra.xml, NOSTRING's DESCRIPTION
        // and ADDITIONAL).
        let value = self.conversion_subject(value)?;
        self.roots.activity_mut().push_temp(value);
        // The message `STRING` is sent. An instance's or a class's `STRING` can be a
        // Rexx method, so it is sent; the shortcut below is what the send
        // answers wherever `STRING` resolves to `native_string`. For example,
        // with `::METHOD string` returning `from-string`, `say o`, `'x' o` and
        // `length(o)` all follow it, and with `::METHOD string CLASS` returning
        // `KS`, `say .k` prints `KS`.
        let readable = if matches!(
            self.receiver_kind(value),
            Ok(Primitive::Instance { .. } | Primitive::Class(_))
        ) {
            let caller = self.caller();
            match pinned!(
                self,
                crate::pinning::PinKind::Conversion,
                self.send_message(value, STRING, None, &[], caller)
            )? {
                // An answer with no string value counts as no answer, and the
                // default string value stands in for it
                // (`r[conv.string.answer]`).
                Some(answered) => match self.string_answer_conversion(answered)? {
                    Some(text) => text,
                    None => self.string_value_text(value)?,
                },
                None => self.string_value_text(value)?,
            }
        } else if self.is_stem_object(value) {
            self.stem_string_representation(value)?
        } else {
            self.string_value_text(value)?
        };
        Ok((value, readable))
    }

    /// Whether `value` is a stem whose chain of defaults and references ends
    /// rather than looping.
    #[inline]
    pub(crate) fn is_acyclic_stem(&self, value: ObjRef) -> bool {
        self.heap.is_live_stem(value) && !matches!(self.chain_end(value), Referent::Cycle)
    }

    /// Offers NOSTRING before returning the readable replacement.
    fn fallback_string_value(
        &mut self,
        value: ObjRef,
        readable: Vec<u8>,
    ) -> Result<ObjRef, Failure> {
        // Gated on the trap rather than raised unconditionally, the shape
        // `Interp::novalue_raised` describes: an untrapped NOSTRING resumes
        // with the readable rendering, so a raise nothing can take would
        // build a condition per rendered object and then throw it away. A
        // `CALL ON` trap is excluded because `CALL ON NOSTRING` is a parse
        // error and `CALL ON ANY` is measured not to catch a condition with
        // no resumption point.
        if self.nostring_trapped() {
            // The object is the condition's `ADDITIONAL`.
            self.activity.pending_additional = Some(value);
            return Err(Raised::nostring(&readable).into());
        }
        // `::OPTIONS NOSTRING SYNTAX`, and only where nothing trapped: the
        // trap wins, measured -- `signal on nostring` over `say .array` in
        // such a file runs the handler, and `signal on syntax` takes 98.973.
        if self.condition_raises_syntax(b"NOSTRING") {
            return Err(Raised::nostring_syntax(&readable).into());
        }
        let readable = self.text_built(readable);
        self.roots.activity_mut().push_temp(readable);
        Ok(readable)
    }

    /// What a user `STRING` method's answer reads as: its text under the
    /// primitive conversion; for a `Stem` subclass instance, its default
    /// value read the same way, or its name; for any other instance of a
    /// class defined in Rexx, other than a `Queue`, and for a class object,
    /// what its `REQUEST('STRING')` answers; else `None`, an answer with no
    /// string value (`r[conv.string.answer]`).
    ///
    /// The default values are followed in a loop rather than by recursion,
    /// so a chain of any length does not grow the native stack, and a chain
    /// that comes back to an instance it already passed is an answer with no
    /// string value (`r[conv.string.answer]`).
    pub(crate) fn string_answer_conversion(
        &mut self,
        mut answered: ObjRef,
    ) -> Result<Option<Vec<u8>>, Failure> {
        // Only a default value that is itself a `Stem` subclass instance
        // needs the set, so the common answer allocates none.
        let mut passed: Option<FxHashSet<ObjRef>> = None;
        loop {
            if let Some(text) = self.primitive_answer_text(answered)? {
                return Ok(Some(text));
            }
            let Some(store) = self.stem_subclass_store(answered) else {
                break;
            };
            let default = match self.heap.get(store).map(|object| &object.body) {
                Some(Body::Stem { default, .. }) => *default,
                _ => None,
            };
            let Some(default) = default else {
                return Ok(Some(self.to_text(store).into_owned()));
            };
            if !passed
                .get_or_insert_with(FxHashSet::default)
                .insert(answered)
            {
                return Ok(None);
            }
            answered = default;
        }
        // A `Stem`, a `VariableReference` or a `StackFrame` has no string
        // value here, whatever its `REQUEST` answers, and neither has a
        // `Queue` nor an instance of a subclass of it.
        let asked = match self.heap.get(answered).map(|object| &object.body) {
            Some(Body::Instance { .. }) => !super::collection::is_queue(self, answered),
            _ => self.heap.is_class(answered),
        };
        if !asked {
            return Ok(None);
        }
        Ok(match self.required_string_answer(answered)? {
            Some(RequiredString::Object(text)) => Some(self.to_text(text).into_owned()),
            Some(RequiredString::Bytes(bytes)) => Some(bytes),
            None => None,
        })
    }

    /// What a user method's answer reads as under the primitive string
    /// conversion. A string, a number or an instance of a `String` subclass is
    /// itself, an array (not a queue) is its items joined by a newline, and a
    /// buffer is its text. Any other object is `None`: it has no string value
    /// here, and nothing is sent to it.
    pub(crate) fn primitive_answer_text(
        &mut self,
        answered: ObjRef,
    ) -> Result<Option<Vec<u8>>, Failure> {
        let joined = match answered.decode() {
            Decoded::SmallInt(_) | Decoded::Text(_) => None,
            Decoded::Heap { .. } if !self.heap.is_class(answered) => {
                if self.is_string_valued(answered) || self.buffer(answered).is_some() {
                    None
                } else {
                    // An `Array` subclass instance's items live in a store
                    // its pool holds; a `Queue` has no string value.
                    let store = super::array::collection_store(self, answered);
                    if self.array_slots(store).is_none()
                        || super::collection::is_queue(self, answered)
                    {
                        return Ok(None);
                    }
                    Some(store)
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(match joined {
            Some(store) => self.string_conversion_array_text(store)?,
            None => self.to_text(answered).into_owned(),
        }))
    }

    /// Every supplied argument of one builtin call **except the positions
    /// `crate::builtin::raw_argument_positions` exempts for `name`**, in
    /// position order, through the required-string protocol -- `None` when the
    /// protocol cannot change any of them, so the caller passes its own list
    /// on.
    pub(crate) fn required_string_arguments(
        &mut self,
        name: &'static [u8],
        args: &[Option<ObjRef>],
    ) -> Result<Option<Vec<Option<ObjRef>>>, Failure> {
        if !self.reqstr_armed {
            return Ok(None);
        }
        // **Scanned before anything is built.** `None` means "the arguments
        // stand as they are", so a call whose every argument is already its
        // own string value can answer that instead of allocating a vector to
        // hold copies of what the caller already has. An armed interpreter
        // otherwise allocated one `Vec` per builtin call for the whole run,
        // and being armed is not rare: any instance of a Rexx class arms it.
        //
        // A heap string or number is its own string value too, which is
        // [`Interp::required_string_value`]'s answer for it; that answer roots
        // it, so it is rooted here as well. Only a position whose conversion
        // could answer another object makes the list worth copying, and only
        // then is the exemption table asked: an exempt position copied
        // unconverted is the list the caller had.
        let stands = args.iter().flatten().all(|&value| match value.decode() {
            Decoded::SmallInt(_) | Decoded::Text(_) => true,
            _ if matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Text { .. } | Body::Num { .. })
            ) =>
            {
                self.roots.activity_mut().push_temp(value);
                true
            }
            _ => false,
        });
        if stands {
            return Ok(None);
        }
        let raw = crate::builtin::raw_argument_positions(name);
        let mut converted = Vec::with_capacity(args.len());
        for (index, argument) in args.iter().enumerate() {
            let position = index + 1;
            converted.push(match argument {
                None => None,
                Some(value) if raw.contains(&position) => Some(*value),
                Some(value) if crate::builtin::reads_a_whole_number(name, position) => {
                    Some(self.number_string_value(*value)?)
                }
                Some(value) => Some(self.required_string_value(*value)?),
            });
        }
        Ok(Some(converted))
    }

    /// The protocol's conversion limbs, answered without building anything --
    /// [`Interp::string_conversion`]'s own body with the materialisation left
    /// to the caller.
    fn required_string_answer(&mut self, value: ObjRef) -> Result<Option<RequiredString>, Failure> {
        Ok(match self.classify_string_conversion(value) {
            StringConversion::Object(text) => Some(RequiredString::Object(text)),
            StringConversion::Bytes(bytes) => Some(RequiredString::Bytes(bytes)),
            StringConversion::Array(store) => Some(RequiredString::Bytes(
                self.string_conversion_array_text(store)?,
            )),
            StringConversion::None => None,
            StringConversion::MakeString => {
                // What `makeString` answered has to be a real string, and an
                // object that is not one converts here or counts as no answer
                // at all. With `say .K` and a class-side `makeString`, `return
                // 5` prints `5`, `return .Object~superClasses` prints the empty
                // line an empty array joins to, and `return .array` prints `The
                // K class` -- the third fell back.
                // A string or a number is itself; any other answer is read by
                // the primitive conversion, and one that has no string value
                // there, a `Stem` or a `VariableReference` included, is no
                // answer (`r[conv.string.answer]`).
                match self.send_make_string(value)? {
                    Some(answered) if self.is_plain_string(answered) => {
                        Some(RequiredString::Object(answered))
                    }
                    Some(answered) => self
                        .primitive_answer_text(answered)?
                        .map(RequiredString::Bytes),
                    None => None,
                }
            }
        })
    }

    /// Whether `value` is a string or a number, which is its own string value.
    pub(crate) fn is_plain_string(&self, value: ObjRef) -> bool {
        match value.decode() {
            Decoded::SmallInt(_) | Decoded::Text(_) => true,
            Decoded::Heap { .. } => matches!(
                self.heap.get(value).map(|object| &object.body),
                Some(Body::Text { .. } | Body::Num { .. })
            ),
            _ => false,
        }
    }

    /// The protocol's conversion limbs alone, with **no** `~string` fallback
    /// and **no** NOSTRING condition. `None` is `.nil`.
    pub(crate) fn string_conversion(&mut self, value: ObjRef) -> Result<Option<ObjRef>, Failure> {
        Ok(match self.required_string_answer(value)? {
            Some(RequiredString::Object(text)) => Some(text),
            Some(RequiredString::Bytes(bytes)) => Some(self.text_built(bytes)),
            None => {
                self.conversion_subject(value)?;
                None
            }
        })
    }

    /// [`Interp::string_conversion`] with the `REQUEST` traceback line on it,
    /// for a caller inside a native method's own activation -- see
    /// [`Interp::blame_request`] for why the two frames stack there.
    pub(crate) fn blamed_string_conversion(
        &mut self,
        value: ObjRef,
    ) -> Result<Option<ObjRef>, Failure> {
        let converted = self.string_conversion(value);
        if converted.is_err() {
            self.blame_request(value);
        }
        converted
    }

    /// Which limb of the protocol answers for `value`.
    fn classify_string_conversion(&mut self, value: ObjRef) -> StringConversion {
        let redirect = match value.decode() {
            Decoded::Nil => return self.make_string_or_none(value),
            // A string and a number are their own string value.
            Decoded::SmallInt(_) | Decoded::Text(_) => {
                return StringConversion::Object(value);
            }
            Decoded::Heap { .. } if self.heap.is_class(value) => {
                return self.make_string_or_none(value);
            }
            Decoded::Heap { .. } => match self.heap.get(value) {
                // A handle whose slot is gone, which `Interp::to_text` turns
                // into its own tripwire. Answering the value keeps that the
                // one report rather than adding a second.
                None => return StringConversion::Object(value),
                Some(object) => match &object.body {
                    Body::Text { .. } | Body::Num { .. } => {
                        return StringConversion::Object(value);
                    }
                    // A stem's string value forwards to the default value, and
                    // a stem holding none is its own derived name, which is
                    // what `to_text` renders for it.
                    Body::Stem { default: None, .. } => {
                        return StringConversion::Object(value);
                    }
                    Body::Stem {
                        default: Some(default),
                        ..
                    } => Some(*default),
                    // An array's string value, the items joined by a newline
                    // -- **not** its `string`, which is `an Array`.
                    Body::Array { .. } => None,
                    // **The referenced value's string value**: a string
                    // value is what `request('STRING')` answers (rexxref
                    // provide.xml, "Required String Values"), and a
                    // reference's `request` forwards to the referenced
                    // variable (utilityclasses.xml, VariableReference
                    // `request`). An unset variable is its own name.
                    Body::VarRef(_) => return self.reference_conversion(value),
                    Body::Instance { .. } => return self.instance_conversion(value),
                    _ => return self.make_string_or_none(value),
                },
            },
        };
        match redirect {
            Some(default) => self.classify_string_conversion(default),
            None => StringConversion::Array(value),
        }
    }

    /// [`Interp::classify_string_conversion`]'s array arm, split out so the
    /// borrow of the heap object above ends before the join runs.
    fn string_conversion_array_text(&mut self, value: ObjRef) -> Result<Vec<u8>, Failure> {
        let items = self.array_slots_of(value).unwrap_or_default();
        self.array_string(&items, crate::version::LINE_END)
    }

    /// [`Interp::classify_string_conversion`]'s instance arm, out of line so
    /// that the arms a string takes stay as small as they were: a `Stem`
    /// subclass instance answers as its stem, which is where `request`
    /// forwards, so as the value its stem's chain ends at; any other instance
    /// as [`Interp::make_string_or_none`] finds it. A chain that leads back
    /// has no string value here; [`Interp::conversion_subject`] refuses it.
    #[inline(never)]
    fn instance_conversion(&mut self, value: ObjRef) -> StringConversion {
        // An instance of a `String` subclass is read by its own characters,
        // and neither `request`, `makeString` nor `string` is sent to it
        // (Deviation 109).
        if let Some(Body::Instance {
            native: Some(state),
            ..
        }) = self.heap.get(value).map(|object| &object.body)
            && let correxxt_core::NativeState::Text(bytes) = &**state
        {
            return StringConversion::Bytes(bytes.to_vec());
        }
        match self.stem_subclass_store(value) {
            Some(store) => self.chain_conversion(store),
            None => self.make_string_or_none(value),
        }
    }

    /// [`Interp::classify_string_conversion`] of the value the chain of links
    /// starting at `value` ends at, or for a chain ending at an unset
    /// variable that variable's name. A chain that leads back has no string
    /// value here.
    fn chain_conversion(&mut self, value: ObjRef) -> StringConversion {
        match self.chain_end(value) {
            Referent::Value(end) => self.classify_string_conversion(end),
            Referent::Unset(last) => {
                let name = self
                    .as_variable_reference(last.unwrap_or(value))
                    .map(|reference| reference.name.to_vec())
                    .unwrap_or_default();
                StringConversion::Bytes(name)
            }
            Referent::Cycle => StringConversion::None,
        }
    }

    /// Whether the receiver's own behaviour answers `MAKESTRING`.
    fn make_string_or_none(&mut self, value: ObjRef) -> StringConversion {
        match self.lookup(value, MAKESTRING, None) {
            Some(_) => StringConversion::MakeString,
            None if self.has_request_override(value) => StringConversion::MakeString,
            None => StringConversion::None,
        }
    }

    /// Whether the receiver has a `request` method that is not the primitive
    /// one, which sends `makeString` itself: such a method is what a string
    /// value is asked of (r[conv.string.object]).
    fn has_request_override(&mut self, value: ObjRef) -> bool {
        let Some(resolution) = self.lookup(value, REQUEST, None) else {
            return false;
        };
        self.object_model().natives.get(resolution.method).is_none()
    }

    /// [`Interp::classify_string_conversion`] of a variable reference:
    /// [`Interp::chain_conversion`], the limb of the value its chain of
    /// references and stem defaults ends at. A cyclic reference has no string
    /// value here; [`Interp::conversion_subject`] refuses it.
    #[cold]
    #[inline(never)]
    fn reference_conversion(&mut self, value: ObjRef) -> StringConversion {
        self.chain_conversion(value)
    }

    /// The object a conversion of `value` falls back on: `value`, or for a
    /// variable reference the value its chain of references ends at. A chain
    /// that leads back to itself anywhere, through references or stem
    /// defaults, never ends at a value the conversion could use, and is 11.1,
    /// the error unbounded recursion answers.
    fn conversion_subject(&self, value: ObjRef) -> Result<ObjRef, Failure> {
        if self.chain_is_cyclic(value) {
            return Err(Raised::insufficient_stack().into());
        }
        match self.referent(value) {
            Referent::Value(referenced) => Ok(referenced),
            Referent::Unset(_) | Referent::Cycle => Ok(value),
        }
    }

    /// Sends `makeString` on the receiver's behalf.
    fn send_make_string(&mut self, receiver: ObjRef) -> Result<Option<ObjRef>, Failure> {
        if self.has_request_override(receiver) {
            // The receiver's own `request` is asked for the string value, as
            // the primitive `request` would send `makeString`.
            let wanted = self.text(STRING);
            self.roots.activity_mut().push_temp(wanted);
            let caller = self.caller();
            return pinned!(
                self,
                crate::pinning::PinKind::Conversion,
                self.send_message(receiver, REQUEST, None, &[Some(wanted)], caller)
            );
        }
        self.send_for_conversion(receiver, MAKESTRING)
    }

    /// Sends `name`, with no arguments, on the receiver's behalf.
    pub(crate) fn send_for_conversion(
        &mut self,
        receiver: ObjRef,
        name: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        // The sending side is the frame the conversion happens in, not the
        // conversion itself: the private check asks the top frame's receiver,
        // and the string request runs no frame of its own that could answer
        // that question differently.
        let caller = self.caller();
        pinned!(
            self,
            crate::pinning::PinKind::Conversion,
            self.send_message(receiver, name, None, &[], caller)
        )
    }

    /// The traceback line the `REQUEST` activation contributes when a
    /// `makeString` reached through the protocol fails.
    fn blame_request(&mut self, value: ObjRef) {
        let class = self.text(b"STRING");
        self.roots.activity_mut().push_temp(class);
        self.blame_native_method(b"REQUEST", "Object", value, &[Some(class)]);
    }
}

/// An argument of a method that the method needs as text, converted through the
/// required-string protocol, or 88.909 for a value that has no string value at
/// all.
/// ```text
/// 'abc'~hasMethod(5)                oracle `0` rc 0    a number has one
/// 'abc'~hasMethod(a.)               oracle `0` rc 0    an unset stem is its own name
/// 'abc'~hasMethod(.nil)             oracle 88.909 rc 168
/// 'abc'~hasMethod(.String)          oracle 88.909 rc 168
/// 'abc'~hasMethod(.environment)     oracle 88.909 rc 168
/// a. = .array; 'abc'~hasMethod(a.)  oracle 88.909 rc 168
/// a. = .nil;   'abc'~hasMethod(a.)  oracle 88.909 rc 168
/// ```
pub(super) fn required_string_argument(
    interp: &mut Interp,
    value: ObjRef,
    position: usize,
) -> Result<ObjRef, Failure> {
    // A string and a small integer are their own string value, which is
    // the conversion's first answer for them.
    if matches!(value.decode(), Decoded::SmallInt(_) | Decoded::Text(_)) {
        return Ok(value);
    }
    match interp.blamed_string_conversion(value)? {
        Some(text) => Ok(text),
        None => Err(Raised::argument_needs_a_string_value(position).into()),
    }
}

/// [`required_string_argument`] for an argument 88.909 names rather than
/// numbers.
pub(super) fn required_string_named_argument(
    interp: &mut Interp,
    value: ObjRef,
    argument: &'static str,
) -> Result<ObjRef, Failure> {
    // A string and a small integer are their own string value, which is
    // the conversion's first answer for them.
    if matches!(value.decode(), Decoded::SmallInt(_) | Decoded::Text(_)) {
        return Ok(value);
    }
    match interp.blamed_string_conversion(value)? {
        Some(text) => Ok(text),
        None => Err(Raised::named_argument_needs_a_string_value(argument).into()),
    }
}

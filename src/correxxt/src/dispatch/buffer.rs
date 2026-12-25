//! `MutableBuffer`'s primitive methods, and the argument and byte-search
//! helpers the other primitive methods share.

use super::method_arguments::{
    named_pad_argument, named_position_argument, named_string_argument, option_method_argument,
    optional_length_argument, optional_named_length_argument, optional_non_negative_argument,
    optional_position_argument, optional_string_method_argument, optional_string_or_none_argument,
    pad_method_argument, refuse_method_argument, required_length_argument,
    required_position_argument, string_method_argument, whole_method_argument,
};
use super::{
    Arity, BehaviourId, Body, BufferState, Cleared, Failure, INIT, Interp, NativeMethod, ObjRef,
    Object, Raised, class_receiver, new_instance, required_string_argument,
};

/// `MutableBuffer`'s instance methods. Chained into `ObjectModel::build`
/// beside [`super::NATIVE_METHODS`].
pub(super) static NATIVE_METHODS: &[(&str, &str, Arity, NativeMethod)] = &[
    // `MutableBuffer`'s rows, each at its declared count.
    (
        "MutableBuffer",
        "[]",
        Arity::Fixed(2),
        native_mutable_buffer_brackets,
    ),
    (
        "MutableBuffer",
        "[]=",
        Arity::Fixed(3),
        native_mutable_buffer_bracketsequal,
    ),
    (
        "MutableBuffer",
        "APPEND",
        Arity::Counted,
        native_mutable_buffer_append,
    ),
    (
        "MutableBuffer",
        "CASELESSCHANGESTR",
        Arity::Fixed(3),
        native_mutable_buffer_caselesschangestr,
    ),
    (
        "MutableBuffer",
        "CASELESSCONTAINS",
        Arity::Fixed(3),
        native_mutable_buffer_caselesscontains,
    ),
    (
        "MutableBuffer",
        "CASELESSCONTAINSWORD",
        Arity::Fixed(2),
        native_mutable_buffer_caselesscontainsword,
    ),
    (
        "MutableBuffer",
        "CASELESSCOUNTSTR",
        Arity::Fixed(1),
        native_mutable_buffer_caselesscountstr,
    ),
    (
        "MutableBuffer",
        "CASELESSENDSWITH",
        Arity::Fixed(1),
        native_mutable_buffer_caselessendswith,
    ),
    (
        "MutableBuffer",
        "CASELESSLASTPOS",
        Arity::Fixed(3),
        native_mutable_buffer_caselesslastpos,
    ),
    (
        "MutableBuffer",
        "CASELESSMATCH",
        Arity::Fixed(4),
        native_mutable_buffer_caselessmatch,
    ),
    (
        "MutableBuffer",
        "CASELESSMATCHCHAR",
        Arity::Fixed(2),
        native_mutable_buffer_caselessmatchchar,
    ),
    (
        "MutableBuffer",
        "CASELESSPOS",
        Arity::Fixed(3),
        native_mutable_buffer_caselesspos,
    ),
    (
        "MutableBuffer",
        "CASELESSSTARTSWITH",
        Arity::Fixed(1),
        native_mutable_buffer_caselessstartswith,
    ),
    (
        "MutableBuffer",
        "CASELESSWORDPOS",
        Arity::Fixed(2),
        native_mutable_buffer_caselesswordpos,
    ),
    (
        "MutableBuffer",
        "CHANGESTR",
        Arity::Fixed(3),
        native_mutable_buffer_changestr,
    ),
    (
        "MutableBuffer",
        "CONTAINS",
        Arity::Fixed(3),
        native_mutable_buffer_contains,
    ),
    (
        "MutableBuffer",
        "CONTAINSWORD",
        Arity::Fixed(2),
        native_mutable_buffer_containsword,
    ),
    (
        "MutableBuffer",
        "COUNTSTR",
        Arity::Fixed(1),
        native_mutable_buffer_countstr,
    ),
    (
        "MutableBuffer",
        "DELETE",
        Arity::Fixed(2),
        native_mutable_buffer_delete,
    ),
    (
        "MutableBuffer",
        "DELSTR",
        Arity::Fixed(2),
        native_mutable_buffer_delstr,
    ),
    (
        "MutableBuffer",
        "DELWORD",
        Arity::Fixed(2),
        native_mutable_buffer_delword,
    ),
    (
        "MutableBuffer",
        "ENDSWITH",
        Arity::Fixed(1),
        native_mutable_buffer_endswith,
    ),
    (
        "MutableBuffer",
        "GETBUFFERSIZE",
        Arity::Fixed(0),
        native_mutable_buffer_getbuffersize,
    ),
    (
        "MutableBuffer",
        "INSERT",
        Arity::Fixed(4),
        native_mutable_buffer_insert,
    ),
    (
        "MutableBuffer",
        "LASTPOS",
        Arity::Fixed(3),
        native_mutable_buffer_lastpos,
    ),
    (
        "MutableBuffer",
        "LENGTH",
        Arity::Fixed(0),
        native_mutable_buffer_length,
    ),
    (
        "MutableBuffer",
        "LOWER",
        Arity::Fixed(2),
        native_mutable_buffer_lower,
    ),
    (
        "MutableBuffer",
        "MAKEARRAY",
        Arity::Fixed(1),
        native_mutable_buffer_makearray,
    ),
    (
        "MutableBuffer",
        "MAKESTRING",
        Arity::Fixed(0),
        native_mutable_buffer_makestring,
    ),
    (
        "MutableBuffer",
        "MATCH",
        Arity::Fixed(4),
        native_mutable_buffer_match,
    ),
    (
        "MutableBuffer",
        "MATCHCHAR",
        Arity::Fixed(2),
        native_mutable_buffer_matchchar,
    ),
    (
        "MutableBuffer",
        "OVERLAY",
        Arity::Fixed(4),
        native_mutable_buffer_overlay,
    ),
    (
        "MutableBuffer",
        "POS",
        Arity::Fixed(3),
        native_mutable_buffer_pos,
    ),
    (
        "MutableBuffer",
        "REPLACEAT",
        Arity::Fixed(4),
        native_mutable_buffer_replaceat,
    ),
    (
        "MutableBuffer",
        "SETBUFFERSIZE",
        Arity::Fixed(1),
        native_mutable_buffer_setbuffersize,
    ),
    (
        "MutableBuffer",
        "SETTEXT",
        Arity::Fixed(1),
        native_mutable_buffer_settext,
    ),
    (
        "MutableBuffer",
        "SPACE",
        Arity::Fixed(2),
        native_mutable_buffer_space,
    ),
    (
        "MutableBuffer",
        "STARTSWITH",
        Arity::Fixed(1),
        native_mutable_buffer_startswith,
    ),
    (
        "MutableBuffer",
        "STRING",
        Arity::Fixed(0),
        native_mutable_buffer_string,
    ),
    (
        "MutableBuffer",
        "SUBCHAR",
        Arity::Fixed(1),
        native_mutable_buffer_subchar,
    ),
    (
        "MutableBuffer",
        "SUBSTR",
        Arity::Fixed(3),
        native_mutable_buffer_substr,
    ),
    (
        "MutableBuffer",
        "SUBWORD",
        Arity::Fixed(2),
        native_mutable_buffer_subword,
    ),
    (
        "MutableBuffer",
        "SUBWORDS",
        Arity::Fixed(2),
        native_mutable_buffer_subwords,
    ),
    (
        "MutableBuffer",
        "TRANSLATE",
        Arity::Fixed(5),
        native_mutable_buffer_translate,
    ),
    (
        "MutableBuffer",
        "UPPER",
        Arity::Fixed(2),
        native_mutable_buffer_upper,
    ),
    (
        "MutableBuffer",
        "VERIFY",
        Arity::Fixed(4),
        native_mutable_buffer_verify,
    ),
    (
        "MutableBuffer",
        "WORD",
        Arity::Fixed(1),
        native_mutable_buffer_word,
    ),
    (
        "MutableBuffer",
        "WORDINDEX",
        Arity::Fixed(1),
        native_mutable_buffer_wordindex,
    ),
    (
        "MutableBuffer",
        "WORDLENGTH",
        Arity::Fixed(1),
        native_mutable_buffer_wordlength,
    ),
    (
        "MutableBuffer",
        "WORDPOS",
        Arity::Fixed(2),
        native_mutable_buffer_wordpos,
    ),
    (
        "MutableBuffer",
        "WORDS",
        Arity::Fixed(0),
        native_mutable_buffer_words,
    ),
];

/// `MutableBuffer~new(string, size, ...)`: an instance carrying the string and
/// the capacities derived from the arguments: `default_size` is the second
/// argument or the default length, and the capacity is that or the
/// string's length, whichever is larger.
pub(super) fn native_mutable_buffer_new(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<super::NativeStarted, Failure> {
    let class = class_receiver(interp, receiver)?;
    // Rooted while the length argument is converted, which can run a method.
    let initial = match args.first().copied().flatten() {
        Some(text) => {
            let text = required_string_argument(interp, text, 1)?;
            interp.roots.activity_mut().push_temp(text);
            Some(text)
        }
        None => None,
    };
    let initial_len = initial.map_or(0, |text| interp.text_len(text));
    let default_size = optional_length_argument(interp, args, 1)?.unwrap_or(BUFFER_DEFAULT_LENGTH);
    let capacity = default_size.max(initial_len);
    interp.admit_bytes(capacity)?;
    // Reserved before the text is read, so that the text is copied once,
    // straight into the buffer.
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    if let Some(text) = initial {
        bytes.extend_from_slice(&interp.to_text(text));
    }
    let object = new_instance(interp, class)?;
    let Some(Object {
        body: Body::Instance { native, .. },
        ..
    }) = interp.heap.get_mut(object)
    else {
        unreachable!("new_instance allocates a Body::Instance")
    };
    *native = Some(Box::new(correxxt_core::NativeState::Buffer(BufferState {
        bytes: bytes.into(),
        capacity,
        default_size,
    })));
    interp.charge_growth(capacity);
    let kept = args.len().saturating_sub(2);
    let rest: Vec<Option<ObjRef>> = args.iter().take(kept).copied().collect();
    super::begin_init(interp, object, &rest)
}

const BUFFER_DEFAULT_LENGTH: usize = 256;

/// What a receiver with no buffer state is not.
const NOT_A_BUFFER: &str = "MutableBuffer";

/// The receiver's buffer state, or `SYNTAX 98.907` for a receiver
/// that carries none: every `MutableBuffer` has one, a subclass instance
/// whose `INIT` does not forward included.
fn buffer_state(interp: &Interp, receiver: ObjRef) -> Result<&BufferState, Failure> {
    interp
        .buffer(receiver)
        .ok_or_else(|| crate::Raised::receiver_kind(NOT_A_BUFFER).into())
}

/// [`buffer_state`] for a method that changes the contents.
fn buffer_state_mut(interp: &mut Interp, receiver: ObjRef) -> Result<&mut BufferState, Failure> {
    interp
        .buffer_mut(receiver)
        .ok_or_else(|| crate::Raised::receiver_kind(NOT_A_BUFFER).into())
}

fn native_mutable_buffer_length(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let length = buffer_state(interp, receiver)?.bytes.len();
    Ok(Some(interp.counted(length)))
}

fn native_mutable_buffer_getbuffersize(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let capacity = buffer_state(interp, receiver)?.capacity;
    Ok(Some(interp.counted(capacity)))
}

/// `MutableBuffer~string`: a fresh string of the contents.
fn native_mutable_buffer_string(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let state = buffer_state(interp, receiver)?;
    let mut out = interp.take_result_buffer();
    out.extend_from_slice(&state.bytes);
    Ok(Some(interp.text_built(out)))
}

/// `MutableBuffer~makeString`: a fresh string of the contents. One entry is
/// bound under both `String` and `makeString`.
fn native_mutable_buffer_makestring(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let state = buffer_state(interp, receiver)?;
    let mut out = interp.take_result_buffer();
    out.extend_from_slice(&state.bytes);
    Ok(Some(interp.text_built(out)))
}

fn native_mutable_buffer_endswith(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = named_string_argument(interp, args, 0, "match")?;
    let state = buffer_state(interp, receiver)?;
    let answer = ends_with(&state.bytes, &needle, <[u8]>::eq);
    interp.give_result_buffer(needle);
    Ok(Some(crate::eval::logical(answer)))
}

/// `ENDSWITH`'s region compare, folded, an empty `match` likewise `.false`.
fn native_mutable_buffer_caselessendswith(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = named_string_argument(interp, args, 0, "match")?;
    let state = buffer_state(interp, receiver)?;
    let answer = ends_with(&state.bytes, &needle, crate::builtin::string::caseless_eq);
    interp.give_result_buffer(needle);
    Ok(Some(crate::eval::logical(answer)))
}

/// Every argument a required string, appended in turn; answers the receiver.
fn native_mutable_buffer_append(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if args.is_empty() {
        return Err(Raised::missing_method_argument(1).into());
    }
    for (index, argument) in args.iter().enumerate() {
        let Some(argument) = *argument else {
            return Err(Raised::missing_method_argument(index + 1).into());
        };
        let argument = required_string_argument(interp, argument, index + 1)?;
        let mut piece = interp.take_result_buffer();
        {
            let text = interp.to_text(argument);
            piece
                .try_reserve(text.len())
                .map_err(|_| Failure::from(Raised::system_resources()))?;
            piece.extend_from_slice(&text);
        }
        let state = grow_buffer(interp, receiver, piece.len())?;
        state.bytes.extend_from_slice(&piece);
        interp.give_result_buffer(piece);
    }
    Ok(Some(receiver))
}

/// The position defaults to 1 and the length to the rest of the contents, and
/// a position past them deletes nothing; answers the receiver.
fn buffer_delete(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (begin, range) = delete_arguments(interp, args)?;
    let state = buffer_state_mut(interp, receiver)?;
    state
        .bytes
        .edit(|bytes| crate::builtin::string::delete_range(bytes, begin, range));
    Ok(Some(receiver))
}

/// `MutableBuffer~delStr`, [`buffer_delete`].
fn native_mutable_buffer_delstr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_delete(interp, receiver, args)
}

/// `MutableBuffer~delete`, [`buffer_delete`].
fn native_mutable_buffer_delete(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_delete(interp, receiver, args)
}

/// `MutableBuffer~setBufferSize`, whose rule [`BufferState::set_buffer_size`]
/// carries; answers the receiver.
fn native_mutable_buffer_setbuffersize(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let size = required_length_argument(interp, args, 0)?;
    let state = buffer_state_mut(interp, receiver)?;
    let before = state.capacity;
    let grown = state
        .set_buffer_size(size)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    let shrunk = before.saturating_sub(state.capacity);
    interp.charge_growth(grown);
    interp.heap.release_body_bytes(shrunk);
    Ok(Some(receiver))
}

/// `MutableBuffer~setText`: the contents become the argument's; answers the
/// receiver.
fn native_mutable_buffer_settext(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let new = string_method_argument(interp, args, 0)?;
    buffer_state_mut(interp, receiver)?.bytes.clear();
    let state = grow_buffer(interp, receiver, new.len())?;
    state.bytes.extend_from_slice(&new);
    interp.give_result_buffer(new);
    Ok(Some(receiver))
}

/// `substr`'s arguments: a 0-based start, an optional length, and a pad
/// defaulting to a blank.
pub(super) fn substr_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(usize, Option<usize>, u8), Failure> {
    let start = required_position_argument(interp, args, 0)? - 1;
    let length = optional_length_argument(interp, args, 1)?;
    let pad = pad_method_argument(interp, args, 2)?.unwrap_or(b' ');
    Ok((start, length, pad))
}

/// The optional length `C2D`, `D2C`, `D2X` and `X2D` take, as methods.
pub(super) fn conversion_length_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<Option<usize>, Failure> {
    optional_length_argument(interp, args, 0)
}

/// A count argument that is zero or a positive whole number, answered as the
/// `i64` the numeric cores take.
pub(super) fn count_method_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    index: usize,
) -> Result<Option<i64>, Failure> {
    let raise = move |found: &[u8]| Raised::argument_not_non_negative(index + 1, found);
    match whole_method_argument(interp, args, index, raise)? {
        Some(value) if value >= 0 => Ok(Some(value)),
        Some(_) => Err(refuse_method_argument(interp, args, index, raise)),
        None => Ok(None),
    }
}

/// `BITAND`/`BITOR`/`BITXOR`'s optional operand and optional pad.
pub(super) fn bit_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Option<u8>), Failure> {
    let other = optional_string_method_argument(interp, args, 0)?;
    let pad = pad_method_argument(interp, args, 1)?;
    Ok((other, pad))
}

/// `DATATYPE`'s option letter, or `None` when it is omitted. A supplied empty
/// option raises with an empty found value.
pub(super) fn datatype_option_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<Option<u8>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Ok(None);
    };
    let text = required_string_argument(interp, value, 1)?;
    let letter = interp
        .to_text(text)
        .first()
        .map(u8::to_ascii_uppercase)
        .ok_or_else(|| {
            Raised::method_option_not_recognised(crate::builtin::datatype::DATATYPE_OPTIONS, b"")
        })?;
    Ok(Some(letter))
}

/// `STRIP`'s option and character set.
pub(super) fn strip_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(u8, Option<Vec<u8>>), Failure> {
    let option = option_method_argument(interp, args, 0, "BLT")?.unwrap_or(b'B');
    let set = optional_string_or_none_argument(interp, args, 1)?;
    Ok((option, set))
}

/// The argument of `EQUALS` or `CASELESSEQUALS`, through the required-string
/// protocol, or `None` for `.nil`, which no string equals. A `STRING` answer
/// with no string value reads as `r[conv.string.answer]` says.
pub(super) fn equals_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<Option<Vec<u8>>, Failure> {
    let Some(value) = args.first().copied().flatten() else {
        return Err(Raised::missing_method_argument(1).into());
    };
    if value == ObjRef::NIL {
        return Ok(None);
    }
    let text = interp.comparison_string_value(value)?;
    Ok(Some(interp.to_text(text).into_owned()))
}

/// `COMPARETO`'s and `CASELESSCOMPARETO`'s three arguments.
pub(super) fn compare_to_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, usize, Option<usize>), Failure> {
    let other = string_method_argument(interp, args, 0)?;
    let start = optional_position_argument(interp, args, 1)?.unwrap_or(1);
    let length = optional_length_argument(interp, args, 2)?;
    Ok((other, start, length))
}

/// `ABBREV`'s candidate and its minimum length.
pub(super) fn abbrev_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Option<usize>), Failure> {
    let info = string_method_argument(interp, args, 0)?;
    let minimum = optional_length_argument(interp, args, 1)?;
    Ok((info, minimum))
}

/// `COMPARE`'s other string and its pad.
pub(super) fn compare_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, u8), Failure> {
    let other = string_method_argument(interp, args, 0)?;
    let pad = pad_method_argument(interp, args, 1)?.unwrap_or(b' ');
    Ok((other, pad))
}

/// A width and a pad: `CENTER`/`CENTRE`/`LEFT`/`RIGHT`'s two arguments as
/// methods.
pub(super) fn pad_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(usize, u8), Failure> {
    let width = required_length_argument(interp, args, 0)?;
    let pad = pad_method_argument(interp, args, 1)?.unwrap_or(b' ');
    Ok((width, pad))
}

/// `COPIES`'s count: a required non-negative whole number.
pub(super) fn copies_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<usize, Failure> {
    match optional_non_negative_argument(interp, args, 0)? {
        Some(count) => Ok(count),
        None => Err(Raised::missing_method_argument(1).into()),
    }
}

/// `verify`'s arguments: the reference set, the `M`/`N` option defaulting to
/// `N`, a 0-based start, and an optional range.
pub(super) fn verify_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, u8, usize, Option<usize>), Failure> {
    let reference = string_method_argument(interp, args, 0)?;
    let option = option_method_argument(interp, args, 1, "MN")?.unwrap_or(b'N');
    let start = optional_position_argument(interp, args, 2)?.unwrap_or(1) - 1;
    let range = optional_length_argument(interp, args, 3)?;
    Ok((reference, option, start, range))
}

/// `MutableBuffer~substr`, in the string method's padding form.
fn native_mutable_buffer_substr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let (start, length, pad) = substr_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let mut out = interp.take_result_buffer();
    crate::builtin::string::substr_bytes(heap_limit, &mut out, &state.bytes, start, length, pad)?;
    Ok(Some(interp.text_built(out)))
}

/// `MutableBuffer~[]`, in the string method's two-argument form: the length
/// defaults to one byte, is capped at the end of the contents, and nothing
/// pads: `.MutableBuffer~new('abcabc')[2]` is `b` and `[5, 10]` is `bc`.
fn native_mutable_buffer_brackets(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let start = required_position_argument(interp, args, 0)? - 1;
    let length = optional_length_argument(interp, args, 1)?.unwrap_or(1);
    let state = buffer_state(interp, receiver)?;
    let capped = length.min(state.bytes.len().saturating_sub(start));
    let mut out = interp.take_result_buffer();
    crate::builtin::string::substr_bytes(
        heap_limit,
        &mut out,
        &state.bytes,
        start,
        Some(capped),
        b' ',
    )?;
    Ok(Some(interp.text_built(out)))
}

/// The argument handling of `POS`: the needle, a 1-based start defaulting to
/// the first byte, and an optional range.
pub(super) fn forward_search_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, usize, Option<usize>), Failure> {
    let needle = string_method_argument(interp, args, 0)?;
    let start = optional_position_argument(interp, args, 1)?.unwrap_or(1);
    let range = optional_length_argument(interp, args, 2)?;
    Ok((needle, start, range))
}

/// [`forward_search_arguments`]' search: the 1-based position of `needle`, or
/// 0, with an omitted range reaching the end of `haystack`.
pub(super) fn forward_search(
    haystack: &[u8],
    needle: &[u8],
    start: usize,
    range: Option<usize>,
    scan: fn(&[u8], &[u8], usize, usize) -> usize,
) -> usize {
    let range = range.unwrap_or(haystack.len().saturating_sub(start) + 1);
    scan(haystack, needle, start - 1, range)
}

/// The argument handling of `LASTPOS`: the needle, and a start and range that
/// each default to the receiver's whole length rather than to a fixed number,
/// so both stay `None` here.
pub(super) fn backward_search_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Option<usize>, Option<usize>), Failure> {
    let needle = string_method_argument(interp, args, 0)?;
    let start = optional_position_argument(interp, args, 1)?;
    let range = optional_length_argument(interp, args, 2)?;
    Ok((needle, start, range))
}

/// [`backward_search_arguments`]' search, with both defaults taken from
/// `haystack`.
pub(super) fn backward_search(
    haystack: &[u8],
    needle: &[u8],
    start: Option<usize>,
    range: Option<usize>,
    scan: fn(&[u8], &[u8], usize, usize) -> usize,
) -> usize {
    let length = haystack.len();
    scan(
        haystack,
        needle,
        start.unwrap_or(length),
        range.unwrap_or(length),
    )
}

/// [`forward_search`] over a buffer's contents, for the `MutableBuffer` rows
/// that answer a position: `POS` and `CONTAINS` and their caseless twins.
fn buffer_pos(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    scan: fn(&[u8], &[u8], usize, usize) -> usize,
) -> Result<usize, Failure> {
    let (needle, start, range) = forward_search_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let found = forward_search(&state.bytes, &needle, start, range, scan);
    interp.give_result_buffer(needle);
    Ok(found)
}

fn native_mutable_buffer_pos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_pos(interp, receiver, args, crate::builtin::string::find_forward)?;
    Ok(Some(interp.counted(found)))
}

fn native_mutable_buffer_contains(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_pos(interp, receiver, args, crate::builtin::string::find_forward)?;
    Ok(Some(crate::eval::logical(found > 0)))
}

fn native_mutable_buffer_caselesspos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_pos(
        interp,
        receiver,
        args,
        crate::builtin::string::caseless_find_forward,
    )?;
    Ok(Some(interp.counted(found)))
}

fn native_mutable_buffer_caselesscontains(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_pos(
        interp,
        receiver,
        args,
        crate::builtin::string::caseless_find_forward,
    )?;
    Ok(Some(crate::eval::logical(found > 0)))
}

/// `MutableBuffer~lastPos`: the start and the range each default to the whole
/// length.
fn native_mutable_buffer_lastpos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (needle, start, range) = backward_search_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let found = backward_search(
        &state.bytes,
        &needle,
        start,
        range,
        crate::builtin::string::find_backward,
    );
    interp.give_result_buffer(needle);
    Ok(Some(interp.counted(found)))
}

/// `LASTPOS`'s scan and defaults, the compare folded.
fn native_mutable_buffer_caselesslastpos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (needle, start, range) = backward_search_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let found = backward_search(
        &state.bytes,
        &needle,
        start,
        range,
        crate::builtin::string::caseless_find_backward,
    );
    interp.give_result_buffer(needle);
    Ok(Some(interp.counted(found)))
}

fn native_mutable_buffer_countstr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = string_method_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let count = crate::builtin::string::count_occurrences(&state.bytes, &needle, usize::MAX);
    interp.give_result_buffer(needle);
    Ok(Some(interp.counted(count)))
}

fn native_mutable_buffer_caselesscountstr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = string_method_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let count =
        crate::builtin::string::caseless_count_occurrences(&state.bytes, &needle, usize::MAX);
    interp.give_result_buffer(needle);
    Ok(Some(interp.counted(count)))
}

/// `MutableBuffer~verify`: builds an integer on every path -- a start past the
/// end included, where the builtin answers text.
fn native_mutable_buffer_verify(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (reference, option, start, range) = verify_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let answer =
        crate::builtin::string::verify_bytes(&state.bytes, &reference, option, start, range);
    interp.give_result_buffer(reference);
    Ok(Some(interp.counted(answer)))
}

fn native_mutable_buffer_subword(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let count = optional_length_argument(interp, args, 1)?;
    let state = buffer_state(interp, receiver)?;
    let found = crate::builtin::word::subword_range(&state.bytes, position, count);
    let mut out = interp.take_result_buffer();
    out.extend_from_slice(&state.bytes[found]);
    Ok(Some(interp.text_built(out)))
}

/// A fresh `Array` holding one string per element of `pieces`.
pub(super) fn array_of_texts(interp: &mut Interp, pieces: Vec<Vec<u8>>) -> Result<ObjRef, Failure> {
    let frame = interp.roots.activity_mut().push_frame();
    let mut slots = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let value = interp.text_built(piece);
        interp.roots.activity_mut().push_temp(value);
        slots.push(Some(value));
    }
    let object = interp.alloc_charged(
        BehaviourId::ARRAY,
        Body::Array {
            dimensions: None,
            slots: slots.into(),
        },
    );
    interp.roots.activity_mut().pop_frame(frame);
    interp.roots.activity_mut().push_temp(object);
    let caller = interp.caller();
    interp.send_message(object, INIT, None, &[], caller)?;
    Ok(object)
}

/// `MutableBuffer~subWords`: an **`Array`** of the words from `position`, at
/// most `count` of them.
fn native_mutable_buffer_subwords(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = optional_position_argument(interp, args, 0)?.unwrap_or(1);
    let count = optional_length_argument(interp, args, 1)?.unwrap_or(usize::MAX);
    let state = buffer_state(interp, receiver)?;
    let words: Vec<Vec<u8>> = crate::builtin::word::word_slice_iter(&state.bytes)
        .skip(position - 1)
        .take(count)
        .map(<[u8]>::to_vec)
        .collect();
    Ok(Some(array_of_texts(interp, words)?))
}

/// `MutableBuffer~makeArray`: an `Array` of the contents split on line ends,
/// or on `separator` where one is given.
fn native_mutable_buffer_makearray(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let separator = optional_string_or_none_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let pieces = match &separator {
        Some(separator) => crate::builtin::string::split_slices(&state.bytes, separator),
        None => crate::builtin::string::line_slices(&state.bytes),
    };
    let pieces: Vec<Vec<u8>> = pieces.into_iter().map(<[u8]>::to_vec).collect();
    Ok(Some(array_of_texts(interp, pieces)?))
}

fn native_mutable_buffer_word(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let found = crate::builtin::word::word_range(&state.bytes, position).unwrap_or(0..0);
    let mut out = interp.take_result_buffer();
    out.extend_from_slice(&state.bytes[found]);
    Ok(Some(interp.text_built(out)))
}

fn native_mutable_buffer_wordindex(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let index =
        crate::builtin::word::word_range(&state.bytes, position).map_or(0, |word| word.start + 1);
    Ok(Some(interp.counted(index)))
}

fn native_mutable_buffer_wordlength(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let length =
        crate::builtin::word::word_range(&state.bytes, position).map_or(0, |word| word.len());
    Ok(Some(interp.counted(length)))
}

fn native_mutable_buffer_words(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let count = crate::builtin::word::word_count(&buffer_state(interp, receiver)?.bytes);
    Ok(Some(interp.counted(count)))
}

/// The argument handling of `WORDPOS`: the phrase, and a 1-based start
/// defaulting to the first word.
pub(super) fn wordpos_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, usize), Failure> {
    let phrase = string_method_argument(interp, args, 0)?;
    let start = optional_position_argument(interp, args, 1)?.unwrap_or(1);
    Ok((phrase, start))
}

/// [`wordpos_arguments`]' search over a buffer's contents, shared by `WORDPOS`
/// and `CONTAINSWORD` and their caseless twins.
fn buffer_wordpos(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    scan: fn(&[u8], &[u8], usize) -> usize,
) -> Result<usize, Failure> {
    let (phrase, start) = wordpos_arguments(interp, args)?;
    let state = buffer_state(interp, receiver)?;
    let found = scan(&phrase, &state.bytes, start);
    interp.give_result_buffer(phrase);
    Ok(found)
}

fn native_mutable_buffer_wordpos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_wordpos(interp, receiver, args, crate::builtin::word::wordpos_bytes)?;
    Ok(Some(interp.counted(found)))
}

fn native_mutable_buffer_containsword(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_wordpos(interp, receiver, args, crate::builtin::word::wordpos_bytes)?;
    Ok(Some(crate::eval::logical(found > 0)))
}

fn native_mutable_buffer_caselesswordpos(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_wordpos(
        interp,
        receiver,
        args,
        crate::builtin::word::caseless_wordpos_bytes,
    )?;
    Ok(Some(interp.counted(found)))
}

fn native_mutable_buffer_caselesscontainsword(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let found = buffer_wordpos(
        interp,
        receiver,
        args,
        crate::builtin::word::caseless_wordpos_bytes,
    )?;
    Ok(Some(crate::eval::logical(found > 0)))
}

/// `STARTSWITH` and its caseless twin over any bytes: an empty `match`
/// answers `.false` on both, which is why this is not `slice::starts_with`.
pub(super) fn starts_with(
    haystack: &[u8],
    needle: &[u8],
    matches: fn(&[u8], &[u8]) -> bool,
) -> bool {
    !needle.is_empty()
        && haystack
            .get(..needle.len())
            .is_some_and(|front| matches(front, needle))
}

/// [`starts_with`] from the other end.
pub(super) fn ends_with(haystack: &[u8], needle: &[u8], matches: fn(&[u8], &[u8]) -> bool) -> bool {
    !needle.is_empty()
        && haystack
            .len()
            .checked_sub(needle.len())
            .is_some_and(|at| matches(&haystack[at..], needle))
}

/// `ENDSWITH`'s twin, an empty `match` likewise `.false`.
fn native_mutable_buffer_startswith(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = named_string_argument(interp, args, 0, "match")?;
    let state = buffer_state(interp, receiver)?;
    let answer = starts_with(&state.bytes, &needle, <[u8]>::eq);
    interp.give_result_buffer(needle);
    Ok(Some(crate::eval::logical(answer)))
}

/// `STARTSWITH`'s region compare, folded, an empty `match` likewise `.false`.
fn native_mutable_buffer_caselessstartswith(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let needle = named_string_argument(interp, args, 0, "match")?;
    let state = buffer_state(interp, receiver)?;
    let answer = starts_with(&state.bytes, &needle, crate::builtin::string::caseless_eq);
    interp.give_result_buffer(needle);
    Ok(Some(crate::eval::logical(answer)))
}

/// A start past the contents is `.false` before `other` is looked at:
/// `.MutableBuffer~new('abcabc')~match(99, .nil)` is `.false`.
fn native_mutable_buffer_match(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let start = required_position_argument(interp, args, 0)?;
    if start > buffer_state(interp, receiver)?.bytes.len() {
        return Ok(Some(crate::eval::logical(false)));
    }
    let other = string_method_argument(interp, args, 1)?;
    let answer = match_region(interp, receiver, args, start, &other, <[u8]>::eq);
    interp.give_result_buffer(other);
    Ok(Some(crate::eval::logical(answer?)))
}

/// `MATCH`'s scan, the caseless comparison the only difference, and the same
/// order: `.MutableBuffer~new('aBcaBc')~caselessMatch(99, .nil)` is `.false`.
fn native_mutable_buffer_caselessmatch(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let start = required_position_argument(interp, args, 0)?;
    if start > buffer_state(interp, receiver)?.bytes.len() {
        return Ok(Some(crate::eval::logical(false)));
    }
    let other = string_method_argument(interp, args, 1)?;
    let answer = match_region(
        interp,
        receiver,
        args,
        start,
        &other,
        crate::builtin::string::caseless_eq,
    );
    interp.give_result_buffer(other);
    Ok(Some(crate::eval::logical(answer?)))
}

/// The rest of `match`'s arguments once `start` is inside the receiver: an
/// explicit offset past `other` is `.false` before the length is looked at, and a
/// length past `other` is `.false`: `~match(1, 'abc', 4, -1)` is `.false`. `None` is
/// those two answers; `Some` is the region of `other` to compare.
pub(super) fn match_region_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    other_len: usize,
) -> Result<Option<(usize, usize)>, Failure> {
    let offset = optional_position_argument(interp, args, 2)?;
    if offset.is_some_and(|offset| offset > other_len) {
        return Ok(None);
    }
    let offset = offset.unwrap_or(1);
    let length = optional_length_argument(interp, args, 3)?.unwrap_or(other_len + 1 - offset);
    if length == 0 || offset.saturating_add(length) - 1 > other_len {
        return Ok(None);
    }
    Ok(Some((offset, length)))
}

/// [`match_region_arguments`]' comparison, once the receiver's bytes are in
/// hand: the two regions are compared, and `matches` is what separates the two
/// spellings.
pub(super) fn match_region_over(
    haystack: &[u8],
    start: usize,
    other: &[u8],
    region: Option<(usize, usize)>,
    matches: fn(&[u8], &[u8]) -> bool,
) -> bool {
    let Some((offset, length)) = region else {
        return false;
    };
    haystack
        .get(start - 1..(start - 1).saturating_add(length))
        .is_some_and(|region| matches(region, &other[offset - 1..offset - 1 + length]))
}

/// [`match_region_arguments`] and [`match_region_over`] over a buffer's
/// contents.
fn match_region(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    start: usize,
    other: &[u8],
    matches: fn(&[u8], &[u8]) -> bool,
) -> Result<bool, Failure> {
    let region = match_region_arguments(interp, args, other.len())?;
    let state = buffer_state(interp, receiver)?;
    Ok(match_region_over(
        &state.bytes,
        start,
        other,
        region,
        matches,
    ))
}

/// A position past the contents is `.false` before the set is looked at:
/// `.MutableBuffer~new('abcabc')~matchChar(99, .nil)` is `.false`.
fn native_mutable_buffer_matchchar(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    if position > buffer_state(interp, receiver)?.bytes.len() {
        return Ok(Some(crate::eval::logical(false)));
    }
    let set = string_method_argument(interp, args, 1)?;
    let state = buffer_state(interp, receiver)?;
    let answer = state
        .bytes
        .get(position - 1)
        .is_some_and(|byte| set.contains(byte));
    interp.give_result_buffer(set);
    Ok(Some(crate::eval::logical(answer)))
}

/// `MATCHCHAR`'s scan with both sides folded, and the same order:
/// `.MutableBuffer~new('aBcaBc')~caselessMatchChar(99, .nil)` is `.false`.
fn native_mutable_buffer_caselessmatchchar(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    if position > buffer_state(interp, receiver)?.bytes.len() {
        return Ok(Some(crate::eval::logical(false)));
    }
    let set = string_method_argument(interp, args, 1)?;
    let state = buffer_state(interp, receiver)?;
    let answer = state.bytes.get(position - 1).is_some_and(|byte| {
        let byte = byte.to_ascii_uppercase();
        set.iter().any(|member| member.to_ascii_uppercase() == byte)
    });
    interp.give_result_buffer(set);
    Ok(Some(crate::eval::logical(answer)))
}

/// The one byte at the position, or the null string past the end.
fn native_mutable_buffer_subchar(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let state = buffer_state(interp, receiver)?;
    let mut out = interp.take_result_buffer();
    out.extend(state.bytes.get(position - 1));
    Ok(Some(interp.text_built(out)))
}

/// A mutator's rebuilt contents written back over the receiver's own, the
/// capacity already raised for them.
fn replace_buffer_contents(state: &mut BufferState, built: &[u8]) {
    state.bytes.clear();
    state.bytes.extend_from_slice(built);
}

/// The receiver's state with room for `added` more bytes
/// ([`BufferState::ensure_capacity`], whose refusal is 5.1), the growth charged
/// before the state is answered.
fn grow_buffer(
    interp: &mut Interp,
    receiver: ObjRef,
    added: usize,
) -> Result<&mut BufferState, Failure> {
    interp.admit_bytes(added)?;
    let state = buffer_state_mut(interp, receiver)?;
    let grown = state
        .ensure_capacity(added)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    // Charged here, not by the caller: a caller's later step can fail, and a
    // growth it never charged would leave the live figure short for the
    // buffer's life.
    interp.charge_growth(grown);
    buffer_state_mut(interp, receiver)
}

/// The receiver's state with room for `length` bytes in all
/// ([`BufferState::set_capacity`]), the growth charged as [`grow_buffer`]
/// charges it. `overlay`, `replaceAt`, `[]=` and the two `changeStr`s size by
/// this.
fn grow_buffer_to(
    interp: &mut Interp,
    receiver: ObjRef,
    length: usize,
) -> Result<&mut BufferState, Failure> {
    interp.admit_bytes(length)?;
    let state = buffer_state_mut(interp, receiver)?;
    let grown = state
        .set_capacity(length)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    interp.charge_growth(grown);
    buffer_state_mut(interp, receiver)
}

/// `changeStr`'s arguments: needle, replacement, and a count defaulting to
/// every occurrence.
pub(super) fn changestr_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Vec<u8>, usize), Failure> {
    let needle = string_method_argument(interp, args, 0)?;
    let replacement = string_method_argument(interp, args, 1)?;
    let limit = optional_non_negative_argument(interp, args, 2)?.unwrap_or(usize::MAX);
    Ok((needle, replacement, limit))
}

/// `space`'s arguments: the gap between words, defaulting to one, and a pad.
pub(super) fn space_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(usize, u8), Failure> {
    let gap = optional_length_argument(interp, args, 0)?.unwrap_or(1);
    let pad = pad_method_argument(interp, args, 1)?.unwrap_or(b' ');
    Ok((gap, pad))
}

/// The `(start, range)` a case shift takes, from `first` onwards.
pub(super) fn case_shift_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    first: usize,
) -> Result<(usize, Option<usize>), Failure> {
    let start = optional_position_argument(interp, args, first)?.unwrap_or(1) - 1;
    let range = optional_length_argument(interp, args, first + 1)?;
    Ok((start, range))
}

/// `translate`'s arguments: the output table, the input table, a pad, a
/// 0-based start and an optional range.
pub(super) fn translate_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, Vec<u8>, u8, usize, Option<usize>), Failure> {
    let out_table = optional_string_method_argument(interp, args, 0)?;
    let in_table = optional_string_method_argument(interp, args, 1)?;
    let pad = pad_method_argument(interp, args, 2)?.unwrap_or(b' ');
    let start = optional_position_argument(interp, args, 3)?.unwrap_or(1) - 1;
    let range = optional_length_argument(interp, args, 4)?;
    Ok((out_table, in_table, pad, start, range))
}

/// `insert`'s arguments: the string, a 0-based begin defaulting to the front,
/// an optional length and a pad.
pub(super) fn insert_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, usize, Option<usize>, u8), Failure> {
    let new = string_method_argument(interp, args, 0)?;
    let begin = optional_non_negative_argument(interp, args, 1)?.unwrap_or(0);
    let length = optional_length_argument(interp, args, 2)?;
    let pad = pad_method_argument(interp, args, 3)?.unwrap_or(b' ');
    Ok((new, begin, length, pad))
}

/// `overlay`'s arguments, which are [`insert_arguments`]' with a 1-based
/// position in place of the non-negative offset.
pub(super) fn overlay_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(Vec<u8>, usize, Option<usize>, u8), Failure> {
    let new = string_method_argument(interp, args, 0)?;
    let begin = optional_position_argument(interp, args, 1)?.unwrap_or(1) - 1;
    let length = optional_length_argument(interp, args, 2)?;
    let pad = pad_method_argument(interp, args, 3)?.unwrap_or(b' ');
    Ok((new, begin, length, pad))
}

/// `delStr`'s arguments: a 0-based begin defaulting to the front and an
/// optional range.
pub(super) fn delete_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(usize, Option<usize>), Failure> {
    let begin = optional_position_argument(interp, args, 0)?.unwrap_or(1) - 1;
    let range = optional_length_argument(interp, args, 1)?;
    Ok((begin, range))
}

/// `delWord`'s arguments: a required 1-based word position and an optional
/// count.
pub(super) fn delword_arguments(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
) -> Result<(usize, Option<usize>), Failure> {
    let position = required_position_argument(interp, args, 0)?;
    let count = optional_length_argument(interp, args, 1)?;
    Ok((position, count))
}

/// How much of the receiver `replaceAt` overwrites, and how long the answer
/// is: `(replaced, final_length)`. A length that a `usize` can't hold stays at
/// its end, where there is no room for it either.
pub(super) fn replace_at_plan(
    contents: usize,
    begin: usize,
    length: Option<usize>,
    new_len: usize,
) -> (usize, usize) {
    let mut replaced = length.unwrap_or(new_len);
    if begin > contents {
        replaced = 0;
    } else if begin.saturating_add(replaced) > contents {
        replaced = contents - begin;
    }
    let kept = if begin > contents { begin } else { contents };
    (replaced, (kept - replaced).saturating_add(new_len))
}

/// [`replace_at_plan`]'s assembly: the front padded out to `begin`, then
/// `new`, then whatever the replacement did not cover. An answer longer than
/// `heap_limit`, or than a string can be, raises 5.0.
pub(super) fn replace_at_bytes(
    heap_limit: Option<usize>,
    out: &mut Vec<u8>,
    bytes: &[u8],
    new: &[u8],
    begin: usize,
    replaced: usize,
    pad: u8,
) -> Result<(), Failure> {
    let resume = begin.saturating_add(replaced);
    let new = (new, new.len());
    crate::builtin::string::splice_bytes(heap_limit, out, (bytes, begin, resume), new, pad)?;
    Ok(())
}

/// The position is a 0-based count defaulting to 0, a position past the
/// contents pads the gap, and the length pads the insertion; answers the
/// receiver.
fn native_mutable_buffer_insert(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let (new, begin, length, pad) = insert_arguments(interp, args)?;
    let mut out = interp.take_result_buffer();
    let held = buffer_state_mut(interp, receiver)?.bytes.len();
    let insert_length = length.unwrap_or(new.len());
    let added = insert_length.saturating_add(begin.saturating_sub(held));
    let state = grow_buffer(interp, receiver, added)?;
    crate::builtin::string::insert_bytes(
        heap_limit,
        &mut out,
        &state.bytes,
        &new,
        begin,
        length,
        pad,
    )?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// The position is 1-based and defaults to 1, and the capacity is raised to
/// the position plus the overlay length rather than to the result's length;
/// answers the receiver.
fn native_mutable_buffer_overlay(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let (new, begin, length, pad) = overlay_arguments(interp, args)?;
    let mut out = interp.take_result_buffer();
    let overlay_length = length.unwrap_or(new.len());
    let needed = begin.saturating_add(overlay_length);
    let state = grow_buffer_to(interp, receiver, needed)?;
    crate::builtin::string::overlay_bytes(
        heap_limit,
        &mut out,
        &state.bytes,
        &new,
        begin,
        length,
        pad,
    )?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// The range from the 1-based position is excised and the replacement spliced
/// in whole, so the contents shift where the two lengths differ; answers the
/// receiver.
fn buffer_replace_at(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let new = named_string_argument(interp, args, 0, "new")?;
    let begin = named_position_argument(interp, args, 1, "position")? - 1;
    let length = optional_named_length_argument(interp, args, 2, "length")?;
    let pad = named_pad_argument(interp, args, 3, "pad")?.unwrap_or(b' ');
    let mut out = interp.take_result_buffer();
    let held = buffer_state_mut(interp, receiver)?.bytes.len();
    let (replaced, final_length) = replace_at_plan(held, begin, length, new.len());
    let state = grow_buffer_to(interp, receiver, final_length)?;
    replace_at_bytes(
        heap_limit,
        &mut out,
        &state.bytes,
        &new,
        begin,
        replaced,
        pad,
    )?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// `MutableBuffer~replaceAt`, [`buffer_replace_at`].
fn native_mutable_buffer_replaceat(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_replace_at(interp, receiver, args)
}

/// `MutableBuffer~'[]='`, [`buffer_replace_at`].
fn native_mutable_buffer_bracketsequal(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_replace_at(interp, receiver, args)
}

/// Answers the receiver, and raises the capacity only on the branch where the
/// replacement is longer than the needle.
fn native_mutable_buffer_changestr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (needle, replacement, limit) = changestr_arguments(interp, args)?;
    let mut out = interp.take_result_buffer();
    let mut state = buffer_state_mut(interp, receiver)?;
    if !needle.is_empty() && limit > 0 && replacement.len() > needle.len() {
        let matches = crate::builtin::string::count_occurrences(&state.bytes, &needle, limit);
        if matches > 0 {
            let growth = matches.saturating_mul(replacement.len() - needle.len());
            let result_length = state.bytes.len().saturating_add(growth);
            state = grow_buffer_to(interp, receiver, result_length)?;
        }
    }
    crate::builtin::string::changestr_bytes(&mut out, &state.bytes, &needle, &replacement, limit)?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// `CHANGESTR`'s three length branches with the search folded, and the same
/// capacity rule -- only the growing branch sets the capacity, with the
/// result's own length. For example, `.MutableBuffer~new('aBc',
/// 10)~caselessChangeStr('B', copies('q', 40))` reads `42 42`.
fn native_mutable_buffer_caselesschangestr(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (needle, replacement, limit) = changestr_arguments(interp, args)?;
    let mut out = interp.take_result_buffer();
    let mut state = buffer_state_mut(interp, receiver)?;
    if !needle.is_empty() && limit > 0 && replacement.len() > needle.len() {
        let matches =
            crate::builtin::string::caseless_count_occurrences(&state.bytes, &needle, limit);
        if matches > 0 {
            let growth = matches.saturating_mul(replacement.len() - needle.len());
            let result_length = state.bytes.len().saturating_add(growth);
            state = grow_buffer_to(interp, receiver, result_length)?;
        }
    }
    crate::builtin::string::caseless_changestr_bytes(
        &mut out,
        &state.bytes,
        &needle,
        &replacement,
        limit,
    )?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// `MutableBuffer~upper`, `~lower` and the no-table form of `~translate`: the
/// bytes within the range case-shifted in place, with `first` the argument
/// index the position is read from; answers the receiver.
fn buffer_case_shift(
    interp: &mut Interp,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
    first: usize,
    shift: fn(&u8) -> u8,
) -> Result<Option<ObjRef>, Failure> {
    let (start, range) = case_shift_arguments(interp, args, first)?;
    let state = buffer_state_mut(interp, receiver)?;
    crate::builtin::string::case_shift_bytes(&mut state.bytes, start, range, shift);
    Ok(Some(receiver))
}

/// `MutableBuffer~upper`, [`buffer_case_shift`].
fn native_mutable_buffer_upper(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_case_shift(interp, receiver, args, 0, u8::to_ascii_uppercase)
}

/// `MutableBuffer~lower`, [`buffer_case_shift`].
fn native_mutable_buffer_lower(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    buffer_case_shift(interp, receiver, args, 0, u8::to_ascii_lowercase)
}

/// Each byte within the range that the input table holds -- or every byte,
/// read as its own index, where that table is the null string -- becomes the
/// output table's byte at that index, or the pad past its end; answers the
/// receiver.
fn native_mutable_buffer_translate(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    if args.iter().take(3).all(Option::is_none) {
        return buffer_case_shift(interp, receiver, args, 3, u8::to_ascii_uppercase);
    }
    let (out_table, in_table, pad, start, range) = translate_arguments(interp, args)?;
    // A supplied input table is one even when it is empty, which matches no
    // byte; only an omitted one is the default table.
    let supplied = args.get(1).copied().flatten().is_some();
    let state = buffer_state_mut(interp, receiver)?;
    crate::builtin::string::translate_bytes(
        &mut state.bytes,
        &out_table,
        supplied.then_some(in_table.as_slice()),
        pad,
        start,
        range,
    );
    Ok(Some(receiver))
}

/// The words rejoined by the pad, and the capacity raised from the
/// single-blank form's length rather than from the original; answers the
/// receiver.
fn native_mutable_buffer_space(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let heap_limit = interp.heap_limit;
    let (gap, pad) = space_arguments(interp, args)?;
    let mut out = interp.take_result_buffer();
    let state = buffer_state_mut(interp, receiver)?;
    crate::builtin::string::space_bytes(heap_limit, &mut out, &state.bytes, gap, pad)?;
    let gaps = crate::builtin::word::word_count(&state.bytes).saturating_sub(1);
    let growth = gaps.saturating_mul(gap.saturating_sub(1));
    state.bytes.truncate(out.len() - growth);
    let state = grow_buffer(interp, receiver, growth)?;
    replace_buffer_contents(state, &out);
    interp.give_result_buffer(out);
    Ok(Some(receiver))
}

/// The words from the 1-based position, with the blanks after the last of
/// them, removed in place; answers the receiver.
fn native_mutable_buffer_delword(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Result<Option<ObjRef>, Failure> {
    let (position, count) = delword_arguments(interp, args)?;
    let state = buffer_state_mut(interp, receiver)?;
    state
        .bytes
        .edit(|bytes| crate::builtin::word::delword_bytes(bytes, position, count));
    Ok(Some(receiver))
}

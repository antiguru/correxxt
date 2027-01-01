//! The conversion table an extension's declared signature drives.
//!
//! The conversions run in both directions: Rexx to C for an argument, and C to
//! Rexx for a result.

use rustc_hash::FxHashMap;
use std::borrow::Cow;
use std::cell::{Cell, RefCell, RefMut};
use std::ffi::{c_char, c_int};

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;

use crate::callbacks::Surface;
use crate::handles::Table;
use crate::layout::{CSTRING, POINTER, RexxObjectPtr, ValueDescriptor, ValueUnion};

mod convert;
use convert::{
    arglist_to_native, array_to_native, class_to_native, cself_to_native, cstring_from_native,
    cstring_to_native, double_from_native, double_to_native, float_from_native, float_to_native,
    int_from_native, int_to_native, int8_from_native, int8_to_native, int16_from_native,
    int16_to_native, int32_from_native, int32_to_native, int64_from_native, int64_to_native,
    isize_from_native, logical_from_native, logical_to_native, mutable_buffer_to_native,
    name_to_native, nonnegative_whole_number_to_native, object_from_native, object_to_native,
    oself_to_native, pointer_from_native, pointer_string_from_native, pointer_string_to_native,
    pointer_to_native, positive_whole_number_to_native, scope_to_native, signed_word_to_native,
    stem_to_native, string_object_to_native, string_size_to_native, super_to_native,
    uint8_from_native, uint8_to_native, uint16_from_native, uint16_to_native, uint32_from_native,
    uint32_to_native, uint64_from_native, uint64_to_native, unsigned_word_to_native,
    usize_from_native, variable_reference_to_native, whole_number_to_native,
};

/// `REXX_ARGUMENT_TERMINATOR`.
pub const ARGUMENT_TERMINATOR: u16 = 0;

/// `REXX_OPTIONAL_ARGUMENT`.
pub const OPTIONAL_ARGUMENT: u16 = 0x8000;

/// `ARGUMENT_EXISTS`.
pub const ARGUMENT_EXISTS: u16 = 0x01;

/// `SPECIAL_ARGUMENT`.
pub const SPECIAL_ARGUMENT: u16 = 0x02;

/// `ARGUMENT_TYPE`: a signature word without its
/// optional bit.
pub const fn argument_type(declared: u16) -> u16 {
    declared & !OPTIONAL_ARGUMENT
}

/// `IS_OPTIONAL_ARGUMENT`.
pub const fn is_optional(declared: u16) -> bool {
    declared & OPTIONAL_ARGUMENT != 0
}

/// The `REXX_VALUE_*` codes.
///
/// A `REXX_VALUE_OPTIONAL_*` name in the header is one of these with
/// [`OPTIONAL_ARGUMENT`] set, not a code of its own, so the table is keyed on
/// these alone.
pub mod code {
    pub const ARGLIST: u16 = 2;
    pub const NAME: u16 = 3;
    pub const SCOPE: u16 = 4;
    pub const CSELF: u16 = 5;
    pub const OSELF: u16 = 6;
    pub const SUPER: u16 = 7;
    pub const REXX_OBJECT_PTR: u16 = 11;
    pub const INT: u16 = 12;
    pub const WHOLENUMBER_T: u16 = 13;
    pub const DOUBLE: u16 = 14;
    pub const CSTRING: u16 = 15;
    pub const POINTER: u16 = 16;
    pub const REXX_STRING_OBJECT: u16 = 17;
    pub const STRINGSIZE_T: u16 = 18;
    pub const FLOAT: u16 = 19;
    pub const INT8_T: u16 = 20;
    pub const INT16_T: u16 = 21;
    pub const INT32_T: u16 = 22;
    pub const INT64_T: u16 = 23;
    pub const UINT8_T: u16 = 24;
    pub const UINT16_T: u16 = 25;
    pub const UINT32_T: u16 = 26;
    pub const UINT64_T: u16 = 27;
    pub const INTPTR_T: u16 = 28;
    pub const UINTPTR_T: u16 = 29;
    pub const LOGICAL_T: u16 = 30;
    pub const REXX_ARRAY_OBJECT: u16 = 31;
    pub const REXX_STEM_OBJECT: u16 = 32;
    pub const SIZE_T: u16 = 33;
    pub const SSIZE_T: u16 = 34;
    pub const POINTERSTRING: u16 = 35;
    pub const REXX_CLASS_OBJECT: u16 = 36;
    pub const REXX_MUTABLE_BUFFER_OBJECT: u16 = 37;
    pub const POSITIVE_WHOLENUMBER_T: u16 = 38;
    pub const NONNEGATIVE_WHOLENUMBER_T: u16 = 39;
    pub const REXX_VARIABLE_REFERENCE_OBJECT: u16 = 40;
}

/// A conversion that could not be made.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Failure {
    /// A required argument was not supplied.
    MissingArgument { position: usize },
    /// The argument has no string value.
    NoStringValue { position: usize },
    /// The declared parameters cannot be honoured: a code the table does not
    /// know, or a special argument asked for outside a method.
    Signature,
    /// The declared return type cannot be converted back: a code the table does
    /// not know, one that is refused, or a `Value` that does not match it. It
    /// is raised once the extension has run.
    ResultSignature,
    /// The extension reached an interface member this crate has not written,
    /// named `Table.Member`; the member recorded itself and returned.
    UnfilledSlot { entry: &'static str },
    /// The argument has no value as a C `double`.
    InvalidDouble { position: usize, argument: ObjRef },
    /// The argument is not a whole number from one to [`MAX_WHOLENUMBER`].
    NotPositive { position: usize, argument: ObjRef },
    /// The argument is not a whole number from zero to [`MAX_WHOLENUMBER`].
    NotNonnegative { position: usize, argument: ObjRef },
    /// The argument is not a whole number from `min` to `max`.
    OutOfRange {
        position: usize,
        min: i128,
        max: i128,
        argument: ObjRef,
    },
    /// The argument's string value, `found`, is not exactly `0` or `1`.
    NotLogical { found: ObjRef },
    /// The argument has no single-dimensional array value.
    NotArray { argument: ObjRef },
    /// The argument is not an instance of the class `class` names.
    NotInstance { position: usize, class: Class },
    /// The argument's string value is not an address written after `0x`.
    NotPointerString { position: usize, argument: ObjRef },
    /// The argument is not a stem, nor in a call the name of one.
    NoStem { position: usize, argument: ObjRef },
    /// More arguments were supplied than the signature consumes.
    /// `expected` is the number it does consume.
    TooManyArguments { expected: usize },
    /// A `ROUTINE_CLASSIC_STYLE` routine, whose `RXSTRING` convention this
    /// boundary does not call.
    ClassicStyle,
    /// A handle the calling activation no longer holds (D5).
    StaleHandle,
    /// The interpreter raised a condition while serving the conversion, and
    /// holds it for the caller to raise in its place.
    Raised,
}

/// A condition the host raised while serving a conversion, which the host
/// holds rather than the boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Raised;

/// [`Host::reserve_guard`]'s answer.
pub enum GuardReserve {
    /// The call has the lock, or needs none.
    Ready,
    /// The wait for the lock was refused with a condition, which the host
    /// holds: the member does nothing more.
    Refused,
    /// Another activity holds the lock, and the call waits in its queue. The
    /// thread asks again once that wait has ended, having given the baton
    /// back meanwhile.
    Wait(correxxt_forks::answer::Awaited<()>),
}

impl From<Raised> for Failure {
    fn from(_: Raised) -> Failure {
        Failure::Raised
    }
}

impl Failure {
    /// The error raised, or `None` where the refusal is this implementation's
    /// gap rather than a condition a program can see.
    pub fn error_number(&self, method: bool) -> Option<u32> {
        match self {
            // For example, a required CSTRING left off
            // `RegularExpression~parse` answers "Error 88.901".
            Failure::MissingArgument { .. } => Some(88901),
            // Measured the same way, passing an instance of a class with no
            // string value: "Error 88.909".
            Failure::NoStringValue { .. } => Some(88909),
            // For example, `'abc'` answers "Error 88.921" and a precision of
            // `0` "Error 88.905".
            Failure::InvalidDouble { .. } => Some(88921),
            Failure::NotPositive { .. } => Some(88905),
            // Checked through `orxmethod` and `orxfunction`'s echo methods and
            // routines.
            Failure::NotNonnegative { .. } => Some(88904),
            Failure::OutOfRange { .. } => Some(88907),
            Failure::NotLogical { .. } => Some(34901),
            Failure::NotArray { .. } => Some(98913),
            Failure::NotInstance { .. } => Some(88914),
            Failure::NotPointerString { .. } => Some(88919),
            Failure::NoStem { .. } => Some(if method { 93969 } else { 40919 }),
            // Checked through a forged routine library: a routine declaring
            // `CSELF` answers "Error 40.918".
            Failure::Signature | Failure::ResultSignature => {
                Some(if method { 93968 } else { 40918 })
            }
            // For example, a third argument to `RegularExpression~new` answers
            // "Error 88.922".
            Failure::TooManyArguments { .. } => Some(88922),
            Failure::UnfilledSlot { .. }
            | Failure::StaleHandle
            | Failure::Raised
            | Failure::ClassicStyle => None,
        }
    }
}

/// The classes an argument row requires an instance of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Class,
    Pointer,
    MutableBuffer,
    VariableReference,
}

impl Class {
    /// The class's id, which is what 88.914 names.
    pub fn id(self) -> &'static str {
        match self {
            Class::Class => "Class",
            Class::Pointer => "Pointer",
            Class::MutableBuffer => "MutableBuffer",
            Class::VariableReference => "VariableReference",
        }
    }
}

/// The largest whole number.
pub const MAX_WHOLENUMBER: i64 = 999_999_999_999_999_999;

/// The precision a `double` or `float` result is rendered at whatever `NUMERIC
/// DIGITS` is in force: `TestDoubleArg('0.6666666666666666')` is `0.666666667`
/// under `NUMERIC DIGITS 5` and under `20`.
const RESULT_DIGITS: usize = 9;

impl std::fmt::Display for Failure {
    /// A refusal a program sees is stated by its error number, whose text is
    /// the message table's and is not repeated here. The others are this
    /// implementation's gaps and are described.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let code = |number: u32| format!("{}.{}", number / 1000, number % 1000);
        match (self.error_number(false), self.error_number(true)) {
            (Some(routine), Some(method)) if routine == method => {
                write!(f, "conversion refused with error {}", code(routine))
            }
            (Some(routine), Some(method)) => write!(
                f,
                "conversion refused with error {} ({} in a method)",
                code(routine),
                code(method)
            ),
            _ => match self {
                Failure::ClassicStyle => write!(f, "a call to a ROUTINE_CLASSIC_STYLE routine"),
                Failure::UnfilledSlot { entry } => write!(f, "{entry}"),
                Failure::StaleHandle => {
                    write!(f, "a handle naming no live object")
                }
                Failure::Raised => {
                    write!(f, "the interpreter raised a condition while converting")
                }
                _ => write!(f, "{self:?}"),
            },
        }
    }
}

/// One member of a `ValueDescriptor`'s union, chosen by the declared code.
///
/// There is one variant per [`Repr`], so a descriptor's live member can be
/// named without a second switch on the code.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    /// An optional argument nobody supplied.
    Omitted,
    Int(c_int),
    /// A pointer into the call's [`CStringPool`].
    CString(CSTRING),
    Pointer(POINTER),
    Object(RexxObjectPtr),
    Int8(i8),
    Int16(i16),
    Int32(i32),
    Int64(i64),
    Uint8(u8),
    Uint16(u16),
    Uint32(u32),
    Uint64(u64),
    Isize(isize),
    Usize(usize),
    Double(f64),
    Float(f32),
}

impl Value {
    /// The union with this value's member written over a zeroed word, which
    /// is how the result descriptor is filled,
    /// so every member reads initialised bytes.
    ///
    /// An omitted argument is the zero word itself: zero is written for the
    /// integer and pointer types and `0.0` for `double` and `float`, which are
    /// the same bytes.
    fn as_union(self) -> ValueUnion {
        let mut word = ValueUnion { value_int64_t: 0 };
        match self {
            Value::Omitted => {}
            Value::Int(v) => word.value_int = v,
            Value::CString(p) => word.value_CSTRING = p,
            Value::Pointer(p) => word.value_POINTER = p,
            Value::Object(h) => word.value_RexxObjectPtr = h,
            Value::Int8(v) => word.value_int8_t = v,
            Value::Int16(v) => word.value_int16_t = v,
            Value::Int32(v) => word.value_int32_t = v,
            Value::Int64(v) => word.value_int64_t = v,
            Value::Uint8(v) => word.value_uint8_t = v,
            Value::Uint16(v) => word.value_uint16_t = v,
            Value::Uint32(v) => word.value_uint32_t = v,
            Value::Uint64(v) => word.value_uint64_t = v,
            Value::Isize(v) => word.value_wholenumber_t = v,
            Value::Usize(v) => word.value_stringsize_t = v,
            Value::Double(v) => word.value_double = v,
            Value::Float(v) => word.value_float = v,
        }
        word
    }
}

/// A converted argument and the `flags` its descriptor carries.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Converted {
    pub value: Value,
    pub flags: u16,
}

/// The `ValueDescriptor` a converted argument fills in.
///
/// `declared` is the signature word the extension published. The optional bit
/// is stripped here, because what the descriptor carries is the type the
/// extension reads back.
pub fn descriptor(declared: u16, converted: Converted) -> ValueDescriptor {
    ValueDescriptor {
        value: converted.value.as_union(),
        r#type: argument_type(declared),
        flags: converted.flags,
    }
}

/// The terminated copies a call's `CSTRING` conversions point at.
///
/// A `CSTRING`'s lifetime is the call, and that could be achieved by rooting
/// the string object and pointing into it. That is not open here: a Rexx string
/// carries no terminator, and the arena moves nothing but reallocates the slot
/// vector, so no address inside the heap survives an allocation. The pool owns
/// its copies instead, so a collection cannot free them, and each one is a
/// separate boxed slice, so growing the pool does not move a pointer already
/// handed out. Dropping the pool is what ends the lifetime, and that is the end
/// of the call. Keys are opaque identity bits of handles: they are never
/// resolved or reconstructed as ObjRefs. The pool owns only byte copies,
/// not live interpreter references, so an independent root closer may
/// own and clear it.
#[derive(Default)]
pub struct CStringPool {
    /// Each terminated copy with its object key, if it has one.
    entries: Vec<(Option<u64>, Box<[u8]>)>,
    /// Positions of object-keyed copies in the dense reverse lookup list.
    /// The maps hash with no per-process seed: a seeded map reads its seed
    /// from a thread-local as it is made, and a pool is made for every native
    /// call, most of which intern nothing.
    keyed: FxHashMap<u64, usize>,
    /// The bytes an extension writes a buffer string's value into, by string.
    /// A vector's elements are addressed through its own pointer, so moving
    /// the vector as this list grows does not move them.
    writable: FxHashMap<u64, Vec<u8>>,
}

impl CStringPool {
    pub fn new() -> CStringPool {
        CStringPool::default()
    }

    /// A pointer to a terminated copy of `bytes`, valid until
    /// [`CStringPool::clear`] or the pool is dropped.
    ///
    /// Bytes are copied verbatim, so an embedded zero truncates the string an
    /// extension reads, which is what pointing into string data does too. Each
    /// call answers a fresh copy at its own address.
    pub fn intern(&mut self, bytes: &[u8]) -> CSTRING {
        self.push(None, bytes)
    }

    /// [`CStringPool::intern`] keyed on the object the bytes came from, so
    /// that asking twice answers one address.
    ///
    /// `StringData` hands out an interior pointer to a non-moving object, so
    /// the same address is answered for the same object however often it is
    /// asked. `object` is what makes that hold here; the bytes are read again
    /// only when the pool has no copy for it yet.
    pub fn intern_for(&mut self, object: ObjRef, bytes: &[u8]) -> CSTRING {
        let object = object.bits();
        if let Some(&index) = self.keyed.get(&object) {
            return self.entries[index].1.as_ptr().cast::<c_char>();
        }
        let index = self.entries.len();
        let pointer = self.push(Some(object), bytes);
        self.keyed.insert(object, index);
        pointer
    }

    fn push(&mut self, key: Option<u64>, bytes: &[u8]) -> CSTRING {
        let mut owned = Vec::with_capacity(bytes.len() + 1);
        owned.extend_from_slice(bytes);
        owned.push(0);
        let entry = owned.into_boxed_slice();
        let pointer = entry.as_ptr().cast::<c_char>();
        self.entries.push((key, entry));
        pointer
    }

    /// The bytes behind a pointer this pool minted, without the terminator,
    /// or `None` for a pointer it did not mint or has since dropped.
    pub fn bytes_at(&self, pointer: CSTRING) -> Option<&[u8]> {
        self.entries
            .iter()
            .find(|(_, entry)| entry.as_ptr().cast::<c_char>() == pointer)
            .map(|(_, entry)| &entry[..entry.len() - 1])
    }

    /// Drops every copy, which is what the end of a call does.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.keyed.clear();
        self.writable.clear();
    }

    /// Makes `length` zero bytes the extension writes `string`'s value into,
    /// in place of any `string` had.
    pub fn writable(&mut self, string: ObjRef, length: usize) -> Option<()> {
        let mut area = Vec::new();
        area.try_reserve_exact(length).ok()?;
        area.resize(length, 0);
        // A string with an area here already is gone and its object reused:
        // the insert replaces that area, so the lookups below answer the new
        // one, and it costs one probe however many areas the pool holds.
        self.writable.insert(string.bits(), area);
        Some(())
    }

    /// Drops the copies and the writable area made for `object`, whose
    /// reference the extension released: an address it read for the object
    /// is no longer valid, and a later object at the same reference gets
    /// areas of its own.
    pub fn forget(&mut self, object: ObjRef) {
        let object = object.bits();
        if let Some(index) = self.keyed.remove(&object) {
            // The box keeps its address when the last entry moves into this slot.
            self.entries.swap_remove(index);
            if let Some((Some(moved), _)) = self.entries.get(index) {
                self.keyed.insert(*moved, index);
            }
        }
        self.writable.remove(&object);
    }

    /// The length [`CStringPool::writable`] made `string`'s bytes at.
    pub fn writable_length(&self, string: ObjRef) -> Option<usize> {
        self.writable.get(&string.bits()).map(Vec::len)
    }

    /// The address of `string`'s writable bytes, valid until the pool is
    /// cleared.
    pub fn writable_address(&mut self, string: ObjRef) -> Option<POINTER> {
        self.writable
            .get_mut(&string.bits())
            .map(|bytes| bytes.as_mut_ptr().cast())
    }

    /// Every byte written for `string`, and `length` capped at how many were
    /// made, which becomes the area's length. The area stays where it is
    /// until the pool is cleared.
    pub fn written(&mut self, string: ObjRef, length: usize) -> Option<(Vec<u8>, usize)> {
        let bytes = self.writable.get_mut(&string.bits())?;
        let made = bytes.clone();
        bytes.truncate(length);
        Some((made, bytes.len()))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What the table needs from the interpreter beyond the objects themselves.
pub trait Host {
    /// Whether this is a method invocation rather than a call.
    fn is_method(&self) -> bool;

    /// `object` forced to a string object, or `None` if it has no string
    /// value. A
    /// non-primitive receiver is sent `REQUEST("STRING")` and answering
    /// `.nil` is the `None` here.
    ///
    /// # Errors
    /// [`Raised`] where that send raised a condition, which the host keeps.
    fn string_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised>;

    /// The bytes of a string object, or `None` if `object` is not one. The
    /// return is owned rather than borrowed for a string the handle itself
    /// carries, which has no heap object to borrow from.
    fn string_bytes(&self, object: ObjRef) -> Option<Cow<'_, [u8]>>;

    /// The `CSELF` object variable's pointer, `None` when the receiver has
    /// none. It takes the guard lock where the call has yet to take it, and
    /// unwraps the `.Pointer` the variable holds.
    ///
    /// # Errors
    /// [`Raised`] where the lock could not be taken, for the condition the
    /// host keeps.
    fn cself(&mut self) -> Result<Option<POINTER>, Raised>;

    /// Has the running method's call hold its guard lock: for a use of the
    /// object variable `variable`, where the method is guarded, the call has
    /// yet to take the lock and the name is one a variable can have; or, for
    /// `None`, in any case. `gives_back` says whether the calling thread
    /// gives the baton back before the call goes on, so that it can wait
    /// there for the lock ([`GuardReserve::Wait`]).
    fn reserve_guard(&mut self, variable: Option<&[u8]>, gives_back: bool) -> GuardReserve {
        let _ = (variable, gives_back);
        GuardReserve::Ready
    }

    /// The constant objects the interpreter patches into the thread table once
    /// they exist.
    fn constants(&mut self) -> Constants<ObjRef>;

    /// Binds `name` in the running method's own scope pool, or returns it to
    /// the uninitialised state for a `value` of `None`.
    ///
    /// `name` is the extension's own spelling: the interpreter upper-cases it
    /// and refuses one that is not a variable name, and both belong to the
    /// interpreter rather than to the boundary. The scope is the method's, not
    /// the receiver's class: a subclass method's `expose CSELF` reads an unset
    /// variable where the defining class's reads the pointer.
    fn set_object_variable(&mut self, name: &[u8], value: Option<ObjRef>);

    /// [`Host::set_object_variable`]'s scope and name rules, applied to
    /// dropping the variable.
    fn drop_object_variable(&mut self, name: &[u8]);

    /// A whole number, as `WholeNumberToObject` and `Int64ToObject` make one.
    fn whole_number(&mut self, value: i64) -> ObjRef;

    /// A `.Pointer` wrapping `value`.
    fn new_pointer(&mut self, value: POINTER) -> ObjRef;

    /// The `NUMERIC` settings of the Rexx activation that made the call,
    /// which the `DIGITS`, `FUZZ` and `FORM` members answer.
    fn numeric(&self) -> Numeric;

    /// `object`'s value as a C `double`, or `None` where it has none:
    /// The conversion is of the object's string value, which is a Rexx number or
    /// one of `nan`, `+infinity` and `-infinity` spelled exactly.
    ///
    /// # Errors
    /// [`Raised`] where the string conversion raised a condition.
    fn double_value(&mut self, object: ObjRef) -> Result<Option<f64>, Raised>;

    /// `object` as a whole number from `min` to `max`, or `None` where it is
    /// not one. A string is converted at the whole-number digits.
    ///
    /// # Errors
    /// [`Raised`] where the string conversion raised a condition.
    fn signed_integer(&mut self, object: ObjRef, min: i64, max: i64)
    -> Result<Option<i64>, Raised>;

    /// `object` as a whole number from zero to `max`, or `None` where it is
    /// not one.
    ///
    /// # Errors
    /// [`Raised`] where the string conversion raised a condition.
    fn unsigned_integer(&mut self, object: ObjRef, max: u64) -> Result<Option<u64>, Raised>;

    /// `object`'s truth value, or where it has none the object that was tested:
    /// the test is of the string the conversion answered, and reports that
    /// string.
    ///
    /// # Errors
    /// [`Raised`] where the string conversion raised a condition.
    fn logical(&mut self, object: ObjRef) -> Result<Result<bool, ObjRef>, Raised>;

    /// `object` as a single-dimensional array, or `None` where it has none:
    /// the request for an array, and then the dimension check.
    ///
    /// # Errors
    /// [`Raised`] where the conversion raised a condition.
    fn array_value(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised>;

    /// Whether `object` is a stem.
    fn is_stem(&self, object: ObjRef) -> bool;

    /// The stem the calling Rexx activation holds under the name `object`'s
    /// string value spells, a period added where it has none, or `None` where
    /// that is not a stem's name.
    ///
    /// # Errors
    /// [`Raised`] where the string conversion raised a condition.
    fn context_stem(&mut self, object: ObjRef) -> Result<Option<ObjRef>, Raised>;

    /// Whether `object` is an instance of `class` or of a subclass of it.
    fn is_instance_of(&mut self, object: ObjRef, class: Class) -> bool;

    /// The address `object` holds, or `None` where it is not a `.Pointer`.
    fn pointer_value(&self, object: ObjRef) -> Option<POINTER>;

    /// `object`'s own text, which sends nothing: a string's bytes, and
    /// the default name for an object whose class has no primitive one.
    fn string_value_text(&mut self, object: ObjRef) -> Vec<u8>;

    /// The running method's receiver.
    fn receiver(&mut self) -> ObjRef;

    /// The running method's scope.
    fn scope(&mut self) -> ObjRef;

    /// The scope above the running method's in its receiver, `.nil` above the
    /// topmost.
    fn super_scope(&mut self) -> ObjRef;

    /// The running call's arguments as an array, an omitted one an empty
    /// position, and the same array however often the call asks.
    fn arguments(&mut self) -> ObjRef;

    /// The name the running method was sent by, or the running routine was
    /// called by.
    fn message_name(&mut self) -> Vec<u8>;

    fn unsigned_number(&mut self, value: u64) -> ObjRef;

    /// A string object holding `bytes`.
    fn new_string(&mut self, bytes: &[u8]) -> ObjRef;

    /// The number `value` rounded to `precision` digits, which is
    /// A number string of `value` at `precision` digits.
    fn double_object(&mut self, value: f64, precision: usize) -> ObjRef;

    /// The local-reference table of the native activation this host is
    /// serving, which is where a handle handed to an extension is registered
    /// and where the collector reads it back from.
    ///
    /// The table lives behind the host rather than beside it so that a collection a callback triggers can see
    /// it, and so that an implementation holding the table inside itself
    /// needs no second mutable borrow of that same object: the activation
    /// both serves the context and owns the save list.
    fn locals(&mut self) -> &mut Table;

    /// The object `handle` names for the running native call: one of its
    /// local references, or for a host that keeps them, a global reference,
    /// which is the same handle for the same object.
    fn resolve(&mut self, handle: RexxObjectPtr) -> Option<ObjRef> {
        self.locals().resolve(handle)
    }

    /// Registers `object` as a local reference, which roots it until it is
    /// released or the call ends; a host may stop rooting it any other way.
    fn register_local(&mut self, object: ObjRef) -> RexxObjectPtr {
        self.locals().register(object)
    }

    /// `ReleaseLocalReference`: [`Table::release`], against the host's own
    /// view of which objects live.
    fn release_local(&mut self, handle: RexxObjectPtr) {
        self.locals().release(handle, |_| true);
    }

    /// Marks where the host's temporary roots stand, for
    /// [`Host::release_temporaries`]. A host that keeps none answers zero.
    fn mark_temporaries(&mut self) -> usize {
        0
    }

    /// Drops the temporary roots the host has taken since `mark`: what a
    /// callback answered is a local reference by then, and nothing else it
    /// made is rooted for the length of the native call
    /// (`r[native.calls.released]`).
    fn release_temporaries(&mut self, _mark: usize) {}

    /// What the callback tables reach beyond the conversions, or `None` for a
    /// host that serves only the conversions, whose callbacks then refuse.
    fn surface(&mut self) -> Option<&mut dyn Surface> {
        None
    }

    /// A terminated copy of `bytes`, `object`'s value, at one address that
    /// lasts as long as `object` does, or `None` for a host that keeps no such
    /// copies, whose calls then answer the call's pool.
    fn kept_c_string(&mut self, _object: ObjRef, _bytes: &[u8]) -> Option<CSTRING> {
        None
    }

    /// A terminated copy of a message or routine name at one address for the
    /// host's lifetime, or `None` as for [`Host::kept_c_string`].
    fn kept_name(&mut self, _name: &[u8]) -> Option<CSTRING> {
        None
    }

    /// Runs after a native call's arguments are converted and again after
    /// its stub returns, while the call's frame alone holds what it was
    /// handed and what it answered.
    fn between_halves(&mut self) {}

    /// Whether the running activity has the native frame `frame`, which a
    /// call its activity abandoned while it ran no longer has.
    fn runs_frame(&self, _frame: u64) -> bool {
        true
    }
}

/// The `NUMERIC` settings a call context reports.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Numeric {
    pub digits: usize,
    pub fuzz: usize,
    /// `NUMERIC FORM ENGINEERING`, the `true` `GetContextForm` answers.
    pub engineering: bool,
}

/// The objects the thread table carries as data rather than as functions,
/// over whatever names them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Constants<T> {
    pub nil: T,
    pub true_object: T,
    pub false_object: T,
    pub null_string: T,
}

/// What a callback asks the host for, which says whether it may wait while it
/// holds the baton.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    /// Values the host makes, converts or reads: no message of the program's
    /// own is sent and nothing is waited for.
    Data,
    /// Rexx code to be run, a package or library to be loaded, or a wait.
    Run,
}

/// The right to touch a host's state, which one thread holds at a time
pub trait Baton {
    /// Takes the baton unless this thread holds it, waiting for it if
    /// another thread does, and answers whether it took it.
    fn take_unless_held(&self) -> bool;

    /// [`Baton::take_unless_held`] for a callback that asks for `need`. A host
    /// that lets only so many callbacks run at a time may let one that needs
    /// [`Need::Data`] pass them.
    fn take_for_need(&self, need: Need) -> bool {
        let _ = need;
        self.take_unless_held()
    }

    /// Whether the last take was a request that the host served, and may have
    /// held back for its [`Need`], rather than one this thread met by itself.
    fn was_served(&self) -> bool {
        true
    }

    /// Gives up the baton this thread holds.
    fn release(&self);

    /// Whether this thread holds the baton.
    fn held_here(&self) -> bool;

    /// The host lent with the baton this thread holds, where it was lent one;
    /// valid while this thread holds the baton.
    fn host(&self) -> Option<std::ptr::NonNull<dyn Host>> {
        None
    }

    /// [`Baton::take_unless_held`] for a thread running no native call of
    /// the host's, with the activity whose thread context is at `context`
    /// running while this thread holds it. [`TakeFor::Refused`] where the
    /// host has ended, or ends while this thread waits: nothing is taken.
    fn take_for(&self, context: usize) -> TakeFor {
        let _ = context;
        if self.take_unless_held() {
            TakeFor::Taken
        } else {
            TakeFor::Held
        }
    }

    /// Whether the host has ended, so a request ([`Baton::post_halt`],
    /// [`Baton::post_trace`]) is not posted.
    fn ended(&self) -> bool {
        false
    }

    /// Whether the host's end has begun, so a callback from a thread running
    /// none of its native calls is refused and a thread attaches to nothing.
    /// It begins no later than [`Baton::ended`].
    fn ending(&self) -> bool {
        self.ended()
    }

    /// Whether the host refuses a callback from a thread running none of its
    /// native calls, which then does nothing and takes no baton.
    fn refuses_foreign(&self) -> bool {
        false
    }

    /// Whether the host refuses a thread running none of its native calls
    /// that attaches, which then attaches to nothing and takes no baton.
    fn refuses_attach(&self) -> bool {
        false
    }

    /// The last `DetachThread` of the attached activity whose thread context
    /// is at `context`: the host ends that activity, answering whether it
    /// did. A host that has ended, or files no such activity, ends nothing.
    fn detach_activity(&self, context: usize) -> bool {
        let _ = context;
        false
    }

    /// Asks every activity of the host to halt (`r[native.threads.halt]`),
    /// from any thread and without taking the baton: the request is served
    /// at the holder's next boundary. A host that cannot be asked does
    /// nothing.
    fn post_halt(&self) {}

    /// Asks every activity of the host to turn external tracing on or off,
    /// served as [`Baton::post_halt`] is.
    fn post_trace(&self, on: bool) {
        let _ = on;
    }
}

/// What [`Baton::take_for`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakeFor {
    /// This thread took the baton, and gives it up with [`Baton::release`].
    Taken,
    /// This thread held it already.
    Held,
    /// The host has ended: nothing was taken, and the callback does nothing.
    Refused,
}

pub use crate::ffi::HostRef;
pub use crate::scan::pointer_string;

/// What one native call's conversions read and write.
pub struct Conversion<'a> {
    pub host: HostRef<'a>,
    pub strings: &'a mut CStringPool,
}

/// [`Activation::conversion`]'s answer: the conversion state, and the baton
/// a guarded host took for it, given up once the state is.
pub struct Converting<'b, 'a> {
    conversion: RefMut<'b, Conversion<'a>>,
    _taken: Option<Taken<'a>>,
}

impl<'a> std::ops::Deref for Converting<'_, 'a> {
    type Target = Conversion<'a>;

    #[inline(always)]
    fn deref(&self) -> &Conversion<'a> {
        &self.conversion
    }
}

impl<'a> std::ops::DerefMut for Converting<'_, 'a> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Conversion<'a> {
        &mut self.conversion
    }
}

/// A baton a callback took, released when this drops.
struct Taken<'a>(&'a dyn Baton);

/// [`Activation::hold_baton`]'s answer: the baton it took, if any, given up
/// when this drops.
pub struct BatonHold<'a> {
    taken: Option<Taken<'a>>,
}

impl<'a> BatonHold<'a> {
    /// No baton taken.
    pub(crate) fn none() -> BatonHold<'a> {
        BatonHold { taken: None }
    }

    /// Whether it took the baton, and so gives it back.
    pub(crate) fn took(&self) -> bool {
        self.taken.is_some()
    }

    /// Whether it took the baton by a request that the host served
    /// ([`Baton::was_served`]).
    pub(crate) fn was_served(&self) -> bool {
        (self.taken.as_ref()).is_some_and(|taken| taken.0.was_served())
    }

    /// [`Baton::take_for`] `context`, given up when the answer drops, or
    /// `None` where the host refused it.
    pub(crate) fn take_for(baton: &'a dyn Baton, context: usize) -> Option<BatonHold<'a>> {
        match baton.take_for(context) {
            TakeFor::Taken => Some(BatonHold {
                taken: Some(Taken(baton)),
            }),
            TakeFor::Held => Some(BatonHold::none()),
            TakeFor::Refused => None,
        }
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl Conversion<'_> {
    /// `object`'s `bytes` as a `CSTRING`: the host's kept copy where it keeps
    /// one, else one address per object for the call.
    pub fn c_string_for(&mut self, object: ObjRef, bytes: &[u8]) -> CSTRING {
        match self.host.kept_c_string(object, bytes) {
            Some(kept) => kept,
            None => self.strings.intern_for(object, bytes),
        }
    }

    /// A message or routine name as a `CSTRING`, kept as by
    /// [`Host::kept_name`] or else for the call.
    pub fn c_string_name(&mut self, name: &[u8]) -> CSTRING {
        match self.host.kept_name(name) {
            Some(kept) => kept,
            None => self.strings.intern(name),
        }
    }
}

/// One native call's whole interpreter-facing state: what the conversions
/// read and write, and the condition an extension raised into it.
///
/// Held by shared reference so that the context an extension is given and the
/// protocol driving that call reach the same state without either holding a
/// unique borrow across the other. Every entry takes the cell for the length
/// of one operation, so an extension calling back while a conversion is in
/// flight is a panic and not a silent aliasing.
pub struct Activation<'a> {
    conversion: RefCell<Conversion<'a>>,
    /// The baton a guarded host is reached under, apart from the conversion
    /// state so that it is readable while that state is held.
    baton: Option<&'a dyn Baton>,
    conditions: ActivationConditions<'a>,
    frame: Cell<Option<u64>>,
    between_halves: Cell<bool>,
    /// Whether `RexxVariablePool` reaches the calling activation's variables
    /// through this call: a routine's, a classic function's or an exit's,
    /// never a method's (`RXSHV_NOAVL`).
    pool: Cell<bool>,
    /// The variables an `RXSHV_NEXTV` sequence has still to answer, taken
    /// at its first request and dropped once it answers `RXSHV_LVAR`.
    pool_cursor: RefCell<Option<std::collections::VecDeque<(Vec<u8>, Vec<u8>)>>>,
    /// Whether the string pool is the context's own, which outlives the
    /// activation's calls ([`Activation::keep_pool`]).
    pool_kept: Cell<bool>,
}

/// The recorded condition and the sticky invalid-thread condition. For a
/// native call these live in its Activation. The embedding root borrows
/// these cells instead: both conditions outlive the lexical API Room.
#[derive(Default)]
pub(crate) struct CallConditions {
    pending: Cell<Option<usize>>,
    sticky: Cell<Option<usize>>,
}

enum ActivationConditions<'a> {
    Local(CallConditions),
    Root(&'a CallConditions),
}

impl ActivationConditions<'_> {
    fn get(&self) -> &CallConditions {
        match self {
            Self::Local(conditions) => conditions,
            Self::Root(conditions) => conditions,
        }
    }
}

impl<'a> Activation<'a> {
    pub fn new(conversion: Conversion<'a>) -> Activation<'a> {
        Activation {
            baton: conversion.host.baton(),
            conversion: RefCell::new(conversion),
            conditions: ActivationConditions::Local(CallConditions::default()),
            frame: Cell::new(None),
            between_halves: Cell::new(false),
            pool: Cell::new(false),
            pool_cursor: RefCell::new(None),
            pool_kept: Cell::new(false),
        }
    }

    /// One member's lexical activation on a kept embedding native base.
    /// Its conditions and native frame belong to the base, not the member.
    pub(crate) fn new_root(
        conversion: Conversion<'a>,
        conditions: &'a CallConditions,
        frame: u64,
    ) -> Activation<'a> {
        let activation = Activation {
            conditions: ActivationConditions::Root(conditions),
            ..Activation::new(conversion)
        };
        activation.set_frame(frame);
        activation
    }

    /// Marks the string pool as one that outlives the calls through this
    /// activation, an attached activity's context pool, so that
    /// `ReleaseLocalReference` drops what it holds for the object. An
    /// ordinary native call's pool ends with the call, and what the
    /// extension read stays valid until then.
    pub fn keep_pool(&self) {
        self.pool_kept.set(true);
    }

    /// Whether [`Activation::keep_pool`] was called.
    pub fn pool_kept(&self) -> bool {
        self.pool_kept.get()
    }

    /// Lets `RexxVariablePool` reach the calling activation's variables
    /// through this call.
    pub fn open_variable_pool(&self) {
        self.pool.set(true);
    }

    /// Whether [`Activation::open_variable_pool`] was called.
    pub fn variable_pool_open(&self) -> bool {
        self.pool.get()
    }

    /// The next variable of an `RXSHV_NEXTV` sequence, `fill` taking the
    /// calling activation's variables at its first request; `None` ends the
    /// sequence, and the request after it starts a new one.
    pub(crate) fn next_pool_variable(
        &self,
        fill: impl FnOnce() -> Vec<(Vec<u8>, Vec<u8>)>,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let mut cursor = self.pool_cursor.borrow_mut();
        let pending = cursor.get_or_insert_with(|| fill().into());
        let next = pending.pop_front();
        if next.is_none() {
            *cursor = None;
        }
        next
    }

    /// Whether [`Host::between_halves`] runs for this call.
    pub fn set_between_halves(&self, on: bool) {
        self.between_halves.set(on);
    }

    /// [`Activation::set_between_halves`]'s flag, `false` until it is set.
    #[inline(always)]
    pub fn between_halves(&self) -> bool {
        self.between_halves.get()
    }

    /// Names the host's native frame this call runs in, which is what a
    /// member reached through this call's context from a call nested inside
    /// it addresses.
    pub fn set_frame(&self, frame: u64) {
        self.frame.set(Some(frame));
    }

    /// [`Activation::set_frame`]'s frame, or `None`.
    pub fn frame(&self) -> Option<u64> {
        self.frame.get()
    }

    /// The conversion state, for the length of one operation. Through a
    /// guarded host, this thread takes the baton for that length unless it
    /// holds it, before it borrows the state another thread may test.
    ///
    /// # Panics
    /// If the caller already holds it, which is an extension entering the
    /// interpreter while the interpreter is inside a conversion.
    #[inline(always)]
    pub fn conversion(&self) -> Converting<'_, 'a> {
        let taken = self
            .baton
            .and_then(|baton| baton.take_unless_held().then(|| Taken(baton)));
        let mut conversion = self.conversion.borrow_mut();
        if self.baton.is_some() {
            conversion.host.refresh();
        }
        Converting {
            conversion,
            _taken: taken,
        }
    }

    /// For a call that runs with the baton released, takes the baton unless
    /// this thread holds it, until the answer drops: what a callback does
    /// before it reads any state of the interpreter's. `need` is what the
    /// callback asks for.
    pub fn hold_baton(&self, need: Need) -> BatonHold<'a> {
        BatonHold {
            taken: match self.baton {
                Some(baton) if baton.take_for_need(need) => Some(Taken(baton)),
                _ => None,
            },
        }
    }

    /// Whether this thread may read the interpreter's state for this call:
    /// it holds the baton, or the call never released it.
    pub fn baton_held(&self) -> bool {
        self.baton.is_none_or(|baton| baton.held_here())
    }

    /// Whether this call still runs as its activity's: one that never
    /// released the baton does, and one that did while the host's running
    /// activity has its frame.
    pub fn live(&self) -> bool {
        self.baton.is_none()
            || self
                .frame()
                .is_none_or(|frame| self.conversion().host.runs_frame(frame))
    }

    /// Whether the conversion state is held, which is a call nested inside
    /// this one running through it.
    pub fn is_busy(&self) -> bool {
        self.conversion.try_borrow_mut().is_err()
    }

    /// `RaiseException0` records the condition and returns, leaving the
    /// extension to run on. A second raise overwrites the first.
    pub fn raise(&self, number: usize) {
        self.conditions.get().pending.set(Some(number));
    }

    /// The condition the call has to raise once it returns
    /// or `None`: a sticky one ahead of any
    /// other.
    pub fn pending(&self) -> Option<usize> {
        let conditions = self.conditions.get();
        conditions.sticky.get().or(conditions.pending.get())
    }

    /// Records `number` as a condition the call raises once it returns whatever it does in
    /// between: neither `ClearCondition` nor a later raise drops it. Queue item 2: the 98.983 a
    /// member reached from another thread leaves on a call whose own thread is in a callback
    /// (or that its activity abandoned) is not lost to the call's own later members.
    pub fn stick(&self, number: usize) {
        let conditions = self.conditions.get();
        if conditions.sticky.get().is_none() {
            conditions.sticky.set(Some(number));
        }
    }

    /// Forgets a recorded condition, which is what raising it does. A sticky one stays until
    /// [`Activation::clear_sticky`].
    pub fn clear_pending(&self) {
        self.conditions.get().pending.set(None);
    }

    /// Forgets a sticky condition too, once the call's end has raised it or a refusal ahead of
    /// it ends the call.
    pub fn clear_sticky(&self) {
        let conditions = self.conditions.get();
        conditions.sticky.set(None);
        conditions.pending.set(None);
    }

    /// `SetObjectVariable`: `value` is the handle the extension passed, and a
    /// handle this activation does not hold -- a null one included -- is the
    /// null reference that is stored (D5).
    pub fn set_object_variable(&self, name: &[u8], value: RexxObjectPtr) {
        let mut cx = self.conversion();
        let object = cx.host.resolve(value);
        cx.host.set_object_variable(name, object);
    }

    /// `DropObjectVariable`.
    pub fn drop_object_variable(&self, name: &[u8]) {
        let mut cx = self.conversion();
        cx.host.drop_object_variable(name);
    }

    /// `WholeNumberToObject`, registered as a local reference the way
    /// any returned object is.
    pub fn whole_number(&self, value: isize) -> RexxObjectPtr {
        let mut cx = self.conversion();
        let object = cx.host.whole_number(i64::cast_from(value));
        cx.host.register_local(object)
    }

    /// `DoubleToObjectWithPrecision`, registered as
    /// [`Activation::whole_number`]'s answer is.
    pub fn double_object(&self, value: f64, precision: usize) -> RexxObjectPtr {
        let mut cx = self.conversion();
        let object = cx.host.double_object(value, precision);
        cx.host.register_local(object)
    }

    /// `GetContextDigits`, `GetContextFuzz` and `GetContextForm`.
    pub fn numeric(&self) -> Numeric {
        self.conversion().host.numeric()
    }

    /// `NewPointer`, registered as [`Activation::whole_number`]'s answer is.
    pub fn new_pointer(&self, value: POINTER) -> RexxObjectPtr {
        let mut cx = self.conversion();
        let object = cx.host.new_pointer(value);
        cx.host.register_local(object)
    }

    /// `StringData`: one address per object, kept as by
    /// [`Conversion::c_string_for`], or a null pointer for a handle this activation does not hold or an object
    /// with no bytes, which is the `NULL` the stub answers on an exception.
    pub fn string_data(&self, handle: RexxObjectPtr) -> CSTRING {
        let mut cx = self.conversion();
        let Some(object) = cx.host.resolve(handle) else {
            return std::ptr::null();
        };
        let Some(bytes) = cx.host.string_bytes(object) else {
            return std::ptr::null();
        };
        let bytes = bytes.into_owned();
        cx.c_string_for(object, &bytes)
    }

    /// `StringLength`, or zero where [`Activation::string_data`] answers a
    /// null pointer.
    pub fn string_length(&self, handle: RexxObjectPtr) -> usize {
        let mut cx = self.conversion();
        let Some(object) = cx.host.resolve(handle) else {
            return 0;
        };
        cx.host.string_bytes(object).map_or(0, |bytes| bytes.len())
    }

    /// The thread table's data members, each registered as a local reference
    /// so that the handle names a rooted object. They are the interpreter's
    /// own constants, never a temporary a call pushed, so they skip
    /// [`Host::register_local`].
    pub fn constants(&self) -> Constants<RexxObjectPtr> {
        let mut cx = self.conversion();
        let objects = cx.host.constants();
        let [nil, true_object, false_object, null_string] = cx.host.locals().register_constants([
            objects.nil,
            objects.true_object,
            objects.false_object,
            objects.null_string,
        ]);
        Constants {
            nil,
            true_object,
            false_object,
            null_string,
        }
    }
}

/// Which member of a `ValueDescriptor`'s union a code's value occupies.
///
/// The header's own `ARGUMENT_TYPE_<name>` defines are what say
/// which member a code uses, and the test derives this mapping from them.
/// Reading a union is `unsafe` and lives past the boundary in `ffi.rs` (D-U1),
/// so this is how the table tells that side what to read without a second
/// switch on the code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repr {
    /// Any object-typed member, all of them `RexxObjectPtr`-shaped handles.
    Object,
    CString,
    /// `value_POINTER` and `value_POINTERSTRING`.
    Pointer,
    Int,
    Int8,
    Int16,
    Int32,
    Int64,
    Uint8,
    Uint16,
    Uint32,
    Uint64,
    /// `wholenumber_t`, `ssize_t` and `intptr_t`.
    Isize,
    /// `stringsize_t`, `size_t`, `uintptr_t` and `logical_t`.
    Usize,
    Double,
    Float,
}

/// Whether a row takes its value from the argument list or from the context.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// The row consumes one argument and its descriptor carries
    /// [`ARGUMENT_EXISTS`].
    Argument,
    /// The row consumes no argument and its descriptor carries
    /// [`SPECIAL_ARGUMENT`] as well.
    Special,
    /// [`Source::Special`] for the whole argument list, which a call may then
    /// supply more of than its other rows consume.
    Arguments,
}

/// What an optional argument nobody supplied writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Absent {
    Zero,
    Signature,
}

/// How a call's result word is read out of element zero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResultRead {
    /// The union member the row's [`Repr`] names.
    Member(Repr),
    /// The bytes the `CSTRING` member points at, copied before the call's
    /// state is used again, or nothing where it is null.
    Text,
}

/// What the stub left in element zero, read as [`ResultRead`] says.
#[derive(Clone, PartialEq, Debug)]
pub enum Written {
    Member(Value),
    Text(Option<Vec<u8>>),
}

type ToNative = fn(&mut Conversion<'_>, ObjRef, usize) -> Result<Value, Failure>;
type FromNative = fn(&mut Conversion<'_>, Value) -> Result<Option<ObjRef>, Failure>;

/// How a row's result comes back.
#[derive(Clone, Copy)]
enum Back {
    /// The refusal of a code that is not known, which reads nothing.
    Refused,
    Member(FromNative),
    Text(FromNative),
}

/// One `REXX_VALUE_*` code's conversion.
struct Row {
    code: u16,
    /// The header's spelling after `REXX_VALUE_`, which the coverage test
    /// names.
    name: &'static str,
    source: Source,
    absent: Absent,
    repr: Repr,
    to_native: ToNative,
    back: Back,
}

const fn argument(
    code: u16,
    name: &'static str,
    repr: Repr,
    to_native: ToNative,
    from_native: FromNative,
) -> Row {
    Row {
        code,
        name,
        source: Source::Argument,
        absent: Absent::Zero,
        repr,
        to_native,
        back: Back::Member(from_native),
    }
}

const fn special(
    code: u16,
    name: &'static str,
    source: Source,
    repr: Repr,
    to_native: ToNative,
) -> Row {
    Row {
        code,
        name,
        source,
        absent: Absent::Signature,
        repr,
        to_native,
        back: Back::Refused,
    }
}

static TABLE: &[Row] = &[
    special(
        code::ARGLIST,
        "ARGLIST",
        Source::Arguments,
        Repr::Object,
        arglist_to_native,
    ),
    special(
        code::NAME,
        "NAME",
        Source::Special,
        Repr::CString,
        name_to_native,
    ),
    special(
        code::SCOPE,
        "SCOPE",
        Source::Special,
        Repr::Object,
        scope_to_native,
    ),
    special(
        code::CSELF,
        "CSELF",
        Source::Special,
        Repr::Pointer,
        cself_to_native,
    ),
    special(
        code::OSELF,
        "OSELF",
        Source::Special,
        Repr::Object,
        oself_to_native,
    ),
    special(
        code::SUPER,
        "SUPER",
        Source::Special,
        Repr::Object,
        super_to_native,
    ),
    argument(
        code::REXX_OBJECT_PTR,
        "RexxObjectPtr",
        Repr::Object,
        object_to_native,
        object_from_native,
    ),
    argument(code::INT, "int", Repr::Int, int_to_native, int_from_native),
    argument(
        code::WHOLENUMBER_T,
        "wholenumber_t",
        Repr::Isize,
        whole_number_to_native,
        isize_from_native,
    ),
    argument(
        code::DOUBLE,
        "double",
        Repr::Double,
        double_to_native,
        double_from_native,
    ),
    Row {
        code: code::CSTRING,
        name: "CSTRING",
        source: Source::Argument,
        absent: Absent::Zero,
        repr: Repr::CString,
        to_native: cstring_to_native,
        back: Back::Text(cstring_from_native),
    },
    argument(
        code::POINTER,
        "POINTER",
        Repr::Pointer,
        pointer_to_native,
        pointer_from_native,
    ),
    argument(
        code::REXX_STRING_OBJECT,
        "RexxStringObject",
        Repr::Object,
        string_object_to_native,
        object_from_native,
    ),
    argument(
        code::STRINGSIZE_T,
        "stringsize_t",
        Repr::Usize,
        string_size_to_native,
        usize_from_native,
    ),
    argument(
        code::FLOAT,
        "float",
        Repr::Float,
        float_to_native,
        float_from_native,
    ),
    argument(
        code::INT8_T,
        "int8_t",
        Repr::Int8,
        int8_to_native,
        int8_from_native,
    ),
    argument(
        code::INT16_T,
        "int16_t",
        Repr::Int16,
        int16_to_native,
        int16_from_native,
    ),
    argument(
        code::INT32_T,
        "int32_t",
        Repr::Int32,
        int32_to_native,
        int32_from_native,
    ),
    argument(
        code::INT64_T,
        "int64_t",
        Repr::Int64,
        int64_to_native,
        int64_from_native,
    ),
    argument(
        code::UINT8_T,
        "uint8_t",
        Repr::Uint8,
        uint8_to_native,
        uint8_from_native,
    ),
    argument(
        code::UINT16_T,
        "uint16_t",
        Repr::Uint16,
        uint16_to_native,
        uint16_from_native,
    ),
    argument(
        code::UINT32_T,
        "uint32_t",
        Repr::Uint32,
        uint32_to_native,
        uint32_from_native,
    ),
    argument(
        code::UINT64_T,
        "uint64_t",
        Repr::Uint64,
        uint64_to_native,
        uint64_from_native,
    ),
    argument(
        code::INTPTR_T,
        "intptr_t",
        Repr::Isize,
        signed_word_to_native,
        isize_from_native,
    ),
    argument(
        code::UINTPTR_T,
        "uintptr_t",
        Repr::Usize,
        unsigned_word_to_native,
        usize_from_native,
    ),
    argument(
        code::LOGICAL_T,
        "logical_t",
        Repr::Usize,
        logical_to_native,
        logical_from_native,
    ),
    argument(
        code::REXX_ARRAY_OBJECT,
        "RexxArrayObject",
        Repr::Object,
        array_to_native,
        object_from_native,
    ),
    argument(
        code::REXX_STEM_OBJECT,
        "RexxStemObject",
        Repr::Object,
        stem_to_native,
        object_from_native,
    ),
    argument(
        code::SIZE_T,
        "size_t",
        Repr::Usize,
        unsigned_word_to_native,
        usize_from_native,
    ),
    argument(
        code::SSIZE_T,
        "ssize_t",
        Repr::Isize,
        signed_word_to_native,
        isize_from_native,
    ),
    argument(
        code::POINTERSTRING,
        "POINTERSTRING",
        Repr::Pointer,
        pointer_string_to_native,
        pointer_string_from_native,
    ),
    argument(
        code::REXX_CLASS_OBJECT,
        "RexxClassObject",
        Repr::Object,
        class_to_native,
        object_from_native,
    ),
    argument(
        code::REXX_MUTABLE_BUFFER_OBJECT,
        "RexxMutableBufferObject",
        Repr::Object,
        mutable_buffer_to_native,
        object_from_native,
    ),
    argument(
        code::POSITIVE_WHOLENUMBER_T,
        "positive_wholenumber_t",
        Repr::Isize,
        positive_whole_number_to_native,
        isize_from_native,
    ),
    argument(
        code::NONNEGATIVE_WHOLENUMBER_T,
        "nonnegative_wholenumber_t",
        Repr::Isize,
        nonnegative_whole_number_to_native,
        isize_from_native,
    ),
    // The header marks this one as never optional and it is left out of the
    // absent switch, so an omitted one is a signature error rather than a zero.
    Row {
        code: code::REXX_VARIABLE_REFERENCE_OBJECT,
        name: "RexxVariableReferenceObject",
        source: Source::Argument,
        absent: Absent::Signature,
        repr: Repr::Object,
        to_native: variable_reference_to_native,
        back: Back::Member(object_from_native),
    },
];

/// The union member `declared`'s value occupies, or `None` for a code the
/// table does not know.
pub fn repr(declared: u16) -> Option<Repr> {
    row(argument_type(declared)).map(|row| row.repr)
}

/// Every code the table has a row for, with the header's spelling of its
/// name.
pub fn rows() -> impl Iterator<Item = (u16, &'static str)> {
    TABLE.iter().map(|row| (row.code, row.name))
}

/// The row for `code`, or `None` for a code the header does not define.
fn row(code: u16) -> Option<&'static Row> {
    TABLE.iter().find(|row| row.code == code)
}

/// How a declared result word's value is read, or `None` for a word that is
/// refused without reading. The word is read as declared, optional bit
/// included, because the switch is on it unstripped.
pub fn result_read(declared: u16) -> Option<ResultRead> {
    let row = row(declared)?;
    match row.back {
        Back::Refused => None,
        Back::Member(_) => Some(ResultRead::Member(row.repr)),
        Back::Text(_) => Some(ResultRead::Text),
    }
}

/// Where the code in `declared` takes its value from, or `None` for a code
/// the table does not know.
pub fn source(declared: u16) -> Option<Source> {
    row(argument_type(declared)).map(|row| row.source)
}

/// Whether the code in `declared` takes its value from the argument list.
///
/// A code the table does not know does: the fallback for it consumes an
/// argument.
pub fn consumes_argument(declared: u16) -> bool {
    row(argument_type(declared)).is_none_or(|row| row.source == Source::Argument)
}

/// Whether the code in `declared` hands the extension the whole argument
/// list, which lifts the check for arguments the signature does not consume.
pub fn takes_argument_list(declared: u16) -> bool {
    row(argument_type(declared)).is_some_and(|row| row.source == Source::Arguments)
}

/// `argument` converted into the C value `declared` asks for.
///
/// `argument` is the Rexx object at this position, or `None` when the caller
/// supplied nothing there; a row that consumes no argument ignores it either
/// way. `position` is one-based, as the error inserts are.
pub fn to_native(
    cx: &mut Conversion<'_>,
    declared: u16,
    argument: Option<ObjRef>,
    position: usize,
) -> Result<Converted, Failure> {
    let row = row(argument_type(declared));
    // The absent cases are settled before the per-type conversion, a missing
    // required argument and an omitted optional one are both answered without
    // entering the type switch, and a code the table does not know is an
    // argument position like any other until then.
    let object = match row.map(|row| row.source) {
        Some(Source::Special | Source::Arguments) => ObjRef::NIL,
        Some(Source::Argument) | None => match argument {
            Some(object) => object,
            None if !is_optional(declared) => {
                return Err(Failure::MissingArgument { position });
            }
            None => {
                return match row.map(|row| row.absent) {
                    Some(Absent::Zero) => Ok(Converted {
                        value: Value::Omitted,
                        flags: 0,
                    }),
                    Some(Absent::Signature) | None => Err(Failure::Signature),
                };
            }
        },
    };
    let Some(row) = row else {
        return Err(Failure::Signature);
    };
    let flags = match row.source {
        Source::Special | Source::Arguments => ARGUMENT_EXISTS | SPECIAL_ARGUMENT,
        Source::Argument => ARGUMENT_EXISTS,
    };
    Ok(Converted {
        value: (row.to_native)(cx, object, position)?,
        flags,
    })
}

/// The Rexx object `value` describes under `declared`, or `None` where a null
/// reference is answered.
///
/// A `CSTRING` value is a pointer into `cx`'s pool, where the call put the
/// bytes [`Written::Text`] carried.
pub fn from_native(
    cx: &mut Conversion<'_>,
    declared: u16,
    value: Value,
) -> Result<Option<ObjRef>, Failure> {
    // A zero type is treated as an omitted value rather than a bad one, which
    // is what makes a partly filled argument list convertible. The word is not
    // stripped of its optional bit: the switch reads it as declared.
    if declared == ARGUMENT_TERMINATOR {
        return Ok(None);
    }
    let Some(row) = row(declared) else {
        return Err(Failure::ResultSignature);
    };
    match row.back {
        Back::Refused => Err(Failure::ResultSignature),
        Back::Member(convert) | Back::Text(convert) => convert(cx, value),
    }
}

//! The callbacks an extension makes through its context tables, over handles
//! and bytes rather than raw pointers.
//!
//! Each answers its failure value where the call cannot be served: a handle
//! this activation does not hold, a condition the interpreter raised while
//! serving it, or a host with no [`Surface`], which records the member as
//! refused.

use correxxt_cast::CastFrom;
use correxxt_core::ObjRef;

#[cfg(test)]
pub(crate) mod fake;

use crate::layout::{CSTRING, POINTER, RexxObjectPtr, refuse};
use crate::redirect::{Taken, Written};
use crate::values::{
    self, ARGUMENT_TERMINATOR, Activation, Conversion, Converting, Numeric, Source, Value,
    is_optional,
};

/// What the callback tables need from the interpreter beyond what the
/// conversions need.
pub trait Surface {
    /// Forgets the condition the running native call holds.
    fn clear_condition(&mut self);

    /// A single-dimensional array of `items`, an absent item an empty slot.
    fn new_array(&mut self, items: &[Option<ObjRef>]) -> ObjRef;

    /// Holds a `SYNTAX` condition numbered `number` (`major * 1000 + minor`)
    /// for the running native call, whose substitutions are the items of the
    /// array `substitutions`, replacing any it held.
    fn raise_exception(&mut self, number: usize, substitutions: Option<ObjRef>);

    /// Holds the condition `name` for the running native call, replacing any
    /// it held.
    fn raise_condition(
        &mut self,
        name: &[u8],
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
        result: Option<ObjRef>,
    );

    /// Whether the running native call holds a condition.
    fn has_condition(&mut self) -> bool;

    /// The condition object of the condition the running native call holds,
    /// or `None`.
    fn condition_object(&mut self) -> Option<ObjRef>;

    /// Writes the report of a held `SYNTAX`
    /// condition and answers its `RC`, or answers zero.
    fn display_condition(&mut self) -> isize;

    /// The entry `name` of the directory `directory`, or `None`.
    fn directory_entry(&mut self, directory: ObjRef, name: &[u8]) -> Option<ObjRef>;

    /// `object`'s string value as a string object, or
    /// `None` where the conversion raised a condition, which the host holds.
    fn request_string(&mut self, object: ObjRef) -> Option<ObjRef>;

    /// Whether `object`'s class is exactly the class `id` names.
    fn is_of_class(&mut self, object: ObjRef, id: &str) -> bool;

    /// Whether `object` is an instance of the class `id` names or of a subclass
    /// of it: what [`Surface::send_own`] asks of its receiver.
    fn is_instance(&mut self, object: ObjRef, id: &str) -> bool;

    /// Whether `object` is an instance of `String` that is not a number.
    fn is_string(&mut self, object: ObjRef) -> bool;

    /// A string of `length` zero bytes, which
    /// [`Surface::finish_string`] fills, or `None` where the heap limit or the
    /// system has no room for them.
    fn new_raw_string(&mut self, length: usize) -> Option<ObjRef>;

    /// Makes the first `length` of `made`, the bytes written to a string
    /// [`Surface::new_raw_string`] made, that string's value.
    fn finish_string(&mut self, string: ObjRef, made: &[u8], length: usize);

    /// A `Buffer` of `length` zero bytes, or `None` where they can't be
    /// allocated.
    fn new_buffer(&mut self, length: usize) -> Option<ObjRef>;

    /// The address of a `Buffer`'s bytes and their length, or `None` for an
    /// object that is not one.
    fn buffer_data(&mut self, buffer: ObjRef) -> Option<(POINTER, usize)>;

    /// `new MutableBuffer(length, length)`, empty, or `None` where its room
    /// can't be reserved.
    fn new_mutable_buffer(&mut self, capacity: usize) -> Option<ObjRef>;

    /// The address of a `MutableBuffer`'s bytes, writable up to the capacity
    /// answered, its length and its capacity, or `None` for an object that is
    /// not one.
    fn mutable_buffer(&mut self, buffer: ObjRef) -> Option<(POINTER, usize, usize)>;

    /// Sets a mutable buffer's data length, answering the length set.
    fn set_mutable_buffer_length(&mut self, buffer: ObjRef, length: usize) -> Option<usize>;

    /// Sets a mutable buffer's capacity, answering the address of the bytes,
    /// or `None`, with the buffer as it was, where the room can't be reserved.
    fn set_mutable_buffer_capacity(&mut self, buffer: ObjRef, capacity: usize) -> Option<POINTER>;

    /// The `.Pointer` or `Buffer` an object's `CSELF`
    /// variable holds, unwrapped. `scope` starts the search at that scope and
    /// walks its super scopes; `None` searches every pool, newest first.
    fn object_cself(&mut self, object: ObjRef, scope: Option<ObjRef>) -> Option<POINTER>;

    /// Sends `name` to `receiver`, answering what it answered, or `Err`
    /// where it raised a condition, which the host holds.
    /// `scope` starts the method search above that class, as a
    /// scope-qualified message does.
    #[allow(clippy::result_unit_err)]
    fn send(
        &mut self,
        receiver: ObjRef,
        name: &[u8],
        scope: Option<ObjRef>,
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, ()>;

    /// Writes `line` to the output target of the command that the running call
    /// handles, or to its error target where `error` says so.
    fn write_redirected(&mut self, error: bool, line: &[u8]) -> Written;

    /// Reads the next line of the input of the command that the running call
    /// handles, or where `rest` says so every line left, each with the system's
    /// line end.
    fn read_redirected(&mut self, rest: bool) -> Taken;

    /// [`Surface::send`] of the method that the built-in class `id`, or a
    /// subclass of it that the interpreter's own library defines, has for
    /// `name` in `receiver`'s class order, so that a method a class of the
    /// program or the object itself defines under that name does not run.
    /// `None` where `receiver` is not an instance of that class or of a
    /// subclass of it.
    fn send_own(
        &mut self,
        receiver: ObjRef,
        id: &str,
        name: &[u8],
        arguments: &[Option<ObjRef>],
    ) -> Option<Result<Option<ObjRef>, ()>>;

    /// `get` on a hashed collection this host stores itself, run without a
    /// message send, so a subclass's `AT` is not what answers, the collection's
    /// own `get` being called. `None` where `table` is not such a collection;
    /// `Err` where it raised a condition, which the host holds.
    fn store_get(&mut self, table: ObjRef, index: &[u8]) -> Option<Result<Option<ObjRef>, ()>>;

    /// [`Surface::store_get`]'s `put`, which adds on a multi-value
    /// collection and raises where there is no `item`.
    fn store_put(
        &mut self,
        table: ObjRef,
        index: &[u8],
        item: Option<ObjRef>,
    ) -> Option<Result<(), ()>>;

    /// [`Surface::store_get`]'s `remove`, answering what `get` would have.
    fn store_remove(&mut self, table: ObjRef, index: &[u8]) -> Option<Result<Option<ObjRef>, ()>>;

    /// The built-in class `id` names.
    fn class_object(&mut self, id: &str) -> Option<ObjRef>;

    /// The value of the calling activation's variable `name`, spelled as a
    /// program would spell it, or `None` where it has none or `name` is not
    /// a variable's name; a constant symbol is its own value.
    fn context_variable(&mut self, name: &[u8]) -> Option<ObjRef>;

    /// Assigns the calling activation's variable `name`.
    fn set_context_variable(&mut self, name: &[u8], value: ObjRef);

    /// Drops the calling activation's variable `name`.
    fn drop_context_variable(&mut self, name: &[u8]);

    /// A `Directory` of the calling activation's variables.
    fn context_variables(&mut self) -> Option<ObjRef>;

    /// Runs `serve` with the activation that made the native call in the
    /// host's frame `frame` as the one the context-variable members reach,
    /// and puts the running activation back however `serve` ends.
    fn in_caller(&mut self, frame: u64, serve: &mut dyn FnMut(&mut dyn Surface));

    /// The value of the running method's object variable `name`, or `None`.
    fn object_variable(&mut self, name: &[u8]) -> Option<ObjRef>;

    /// `SetGuardOn` or, where `on` is unset, `SetGuardOff`: the running
    /// method's guard lock reserved or released.
    fn set_guard(&mut self, on: bool);

    /// `SetGuardOnWhenUpdated` or, where `on` is unset,
    /// `SetGuardOffWhenUpdated`: a wait for a store to the running method's
    /// object variable `name`, holding the lock or not, then its value.
    fn guard_when_updated(&mut self, name: &[u8], on: bool) -> Option<ObjRef>;

    /// A `VariableReference` to the simple or stem variable `name`: the
    /// running method's object variable where `object` is set, the calling
    /// activation's otherwise.
    fn variable_reference(&mut self, name: &[u8], object: bool) -> Option<ObjRef>;

    /// The class `name`, upper-cased, names, or `None` where it names no
    /// class: resolved from the calling activation, or where `executable` is
    /// set from the running native call's own package, which for a routine a
    /// library registered is the system's search alone.
    fn find_class(&mut self, name: &[u8], executable: bool) -> Option<ObjRef>;

    /// `.environment`, or `.local` where `local` is set.
    fn environment(&mut self, local: bool) -> Option<ObjRef>;

    /// The `Method` or `Routine` object the running native call runs.
    fn executable(&mut self) -> Option<ObjRef>;

    /// The `NUMERIC` settings of the top frame of the other activity whose
    /// native call is in the host's frame `frame`, or `None` where no live call
    /// of another activity has that frame: the non-blocking members read the
    /// context's activity's top frame.
    fn kept_numeric(&mut self, frame: u64) -> Option<Numeric>;

    /// The `Method` or `Routine` object that top frame runs, as
    /// [`Surface::kept_numeric`] finds it.
    fn kept_executable(&mut self, frame: u64) -> Option<ObjRef>;

    /// The calling activation's `RexxContext`.
    fn caller_context(&mut self) -> Option<ObjRef>;

    /// An array's slots up to its size, or `None` for an object that is not
    /// an array.
    fn array_items(&mut self, array: ObjRef) -> Option<Vec<Option<ObjRef>>>;

    /// Loads a package from a file: the package the name
    /// resolves to globally, loaded and its prologue run once, or `None`
    /// where that raised a condition, which the host holds.
    fn load_package(&mut self, name: &[u8]) -> Option<ObjRef>;

    /// Loads a package from source text, one line per line end.
    fn load_package_source(&mut self, name: &[u8], lines: &[Vec<u8>]) -> Option<ObjRef>;

    /// What a native caller's buffer becomes: the `Method` or `Routine` it
    /// compiles or restores to, whose package has no parent, or the package a
    /// compiled image restores to; `None` for package source, which is handed
    /// to the parser as source lines; `Some(None)` where that raised a
    /// condition, which the host holds. A `Method` is never restored:
    /// lines whose second line is the encoded tag parse as source.
    fn compile_buffer(
        &mut self,
        kind: BufferKind,
        name: &[u8],
        data: &[u8],
        lines: &[Vec<u8>],
    ) -> Option<Option<ObjRef>>;

    /// Whether the library loaded.
    fn load_library(&mut self, name: &[u8]) -> bool;

    /// The program the name resolves to
    /// globally, run with `arguments`, answering its result.
    fn call_program(&mut self, name: &[u8], arguments: &[Option<ObjRef>]) -> Option<ObjRef>;

    /// `routine` run over the items of the
    /// array `arguments`, or over none, answering its result, or `None`
    /// where it raised a condition, which the host holds.
    fn call_routine(&mut self, routine: ObjRef, arguments: Option<ObjRef>) -> Option<ObjRef>;

    /// Adds a hold on `object` as a global reference, which
    /// [`crate::values::Host::resolve`] then answers from any native call until
    /// each hold has been released.
    fn global_reference(&mut self, object: ObjRef);

    /// Drops one hold of the global reference `handle` names; once the last
    /// is dropped it no longer holds its object, and the handle still resolves
    /// while the object lives. A handle that names no global reference is
    /// ignored.
    fn release_global_reference(&mut self, handle: RexxObjectPtr);

    /// Bytes the running method's
    /// receiver keeps until they are freed.
    fn allocate_object_memory(&mut self, size: usize) -> Option<POINTER>;

    /// Frees bytes an earlier allocation answered.
    fn free_object_memory(&mut self, pointer: POINTER);

    /// The same bytes where `size` is
    /// no larger, a copy in a larger allocation otherwise, and `None` for an
    /// address the receiver did not allocate.
    fn reallocate_object_memory(&mut self, pointer: POINTER, size: usize) -> Option<POINTER>;

    /// Holds the library under `name`
    /// unless one is held there already, answering whether it did.
    fn register_library(
        &mut self,
        name: &[u8],
        library: Result<Option<crate::load::Library>, crate::load::Refused>,
    ) -> bool;

    /// `handler` answers commands
    /// to the environment `name`, upper-cased, replacing the handler that
    /// name had.
    fn add_command_handler(&mut self, name: &[u8], handler: crate::load::CommandHandler);

    /// One `RexxVariablePool` request against the calling activation's
    /// variables (rexxpg, "Variable Pool Interface").
    fn variable_pool(&mut self, request: PoolRequest<'_>) -> PoolAnswer;

    /// Every variable of the calling activation as `RXSHV_NEXTV` answers it,
    /// name and string value: a stem's own value under its name where it has
    /// one, then each tail as a compound name.
    fn pool_variables(&mut self) -> Vec<(Vec<u8>, Vec<u8>)>;

    /// `RexxCallBack`: the calling activation's label `label` run as an
    /// internal function over `arguments` (`None` an omitted one).
    fn call_back(&mut self, label: &[u8], arguments: &[Option<Vec<u8>>]) -> CallBack;

    /// Moves the session queue to the API service where the interpreter still holds it in
    /// process, as it does before a command, so that a C API operation on it and the program
    /// see one queue.
    fn share_session_queue(&mut self);

    /// `HaltThread` and, `all`, `Halt`: the running activity, or every
    /// activity, asked to halt at its next clause.
    fn halt(&mut self, all: bool);

    /// `SetThreadTrace` and, `all`, `SetTrace`: external tracing of the
    /// running activity, or of every activity, turned on or off.
    fn set_trace(&mut self, all: bool, on: bool);

    /// `RaiseConditionObject` and, `thrown`, `ThrowObject`: the condition
    /// `condition` describes held for the call to raise, or throw, once it
    /// returns; `false` where it is no directory.
    fn raise_condition_object(&mut self, condition: ObjRef, thrown: bool) -> bool;

    /// `Throw`: the condition `name` names, with its RC, description and
    /// additional object, held thrown for the call, or the error its
    /// arguments are; `name` is `None` where the extension passed none.
    fn throw(
        &mut self,
        name: Option<&[u8]>,
        rc: Option<ObjRef>,
        description: Option<ObjRef>,
        additional: Option<ObjRef>,
    );

    /// `handler` answers commands
    /// to `name`, covering the handler in use under it.
    fn stack_command_handler(&mut self, name: &[u8], handler: crate::load::CommandHandler);
}

/// One `SHVBLOCK` request, its name as the block holds it.
#[derive(Clone, Copy, Debug)]
pub enum PoolRequest<'r> {
    /// `RXSHV_SET` or, `symbolic`, `RXSHV_SYSET`.
    Set {
        name: &'r [u8],
        symbolic: bool,
        value: &'r [u8],
    },
    /// `RXSHV_FETCH` or `RXSHV_SYFET`.
    Fetch { name: &'r [u8], symbolic: bool },
    /// `RXSHV_DROPV` or `RXSHV_SYDRO`.
    Drop { name: &'r [u8], symbolic: bool },
    /// `RXSHV_PRIV`.
    Private { name: &'r [u8] },
}

/// What one [`PoolRequest`] answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoolAnswer {
    /// Served: `new` where the variable had no value (`RXSHV_NEWV`), and the
    /// value a fetch answers.
    Served { new: bool, value: Option<Vec<u8>> },
    /// `RXSHV_BADN`.
    BadName,
}

/// What a [`Surface::call_back`] ended with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallBack {
    /// The label returned, with its result where it gave one.
    Returned(Option<Vec<u8>>),
    /// No such label (`RX_CB_BADN`).
    NoLabel,
    /// The call raised a condition or exited, which the host keeps for the
    /// external function's caller: the external function does not get
    /// control back.
    Ended,
}

/// `Error_Incorrect_method_positive`, which `ArrayAt`
/// and `ArrayPut` raise for an index of zero.
const INCORRECT_METHOD_POSITIVE: usize = 93_907;

/// `Error_Execution_uninitialized_object`, which a member raises for an object
/// of another class than the one that it works on.
const WRONG_OBJECT: usize = 98_901;

/// `Error_Incorrect_call_external`, which
/// `InvalidRoutine` raises.
const INCORRECT_CALL_EXTERNAL: usize = 40_001;

/// What `DecodeConditionInfo` writes into a `RexxCondition`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedCondition {
    pub code: isize,
    pub rc: isize,
    pub position: usize,
    pub name: RexxObjectPtr,
    pub message: RexxObjectPtr,
    pub errortext: RexxObjectPtr,
    pub program: RexxObjectPtr,
    pub description: RexxObjectPtr,
    pub additional: RexxObjectPtr,
}

/// The precision of a number string `DoubleToObject` builds, which is the
/// native activation's digits setting, the default nine: `DoubleToObject(1/3)`
/// is `0.333333333` under `NUMERIC DIGITS 20`.
const DOUBLE_DIGITS: usize = 9;

/// [`Activation::callback`]'s answer, which drops the host's temporary roots
/// taken since `mark` when it drops, before it gives up the baton.
struct Callback<'b, 'a> {
    cx: Converting<'b, 'a>,
    mark: usize,
}

impl<'a> std::ops::Deref for Callback<'_, 'a> {
    type Target = Conversion<'a>;

    fn deref(&self) -> &Conversion<'a> {
        &self.cx
    }
}

impl<'a> std::ops::DerefMut for Callback<'_, 'a> {
    fn deref_mut(&mut self) -> &mut Conversion<'a> {
        &mut self.cx
    }
}

impl Drop for Callback<'_, '_> {
    fn drop(&mut self) {
        let mark = self.mark;
        self.cx.host.release_temporaries(mark);
    }
}

impl<'a> Activation<'a> {
    /// Runs `serve` against the host's [`Surface`], or records `slot` as
    /// refused and answers `refused` where the host has none.
    fn with_surface<R>(
        &self,
        slot: &'static str,
        refused: R,
        serve: impl FnOnce(&mut Conversion<'_>) -> R,
    ) -> R {
        let mut cx = self.callback();
        if cx.host.surface().is_none() {
            refuse(slot);
            return refused;
        }
        serve(&mut cx)
    }

    /// The conversion state for one operation of a callback. The temporary
    /// roots the operation takes are dropped with it, so an object it answers
    /// that a collection could take is one it registered.
    fn callback<'b>(&'b self) -> Callback<'b, 'a> {
        let mut cx = self.conversion();
        let mark = cx.host.mark_temporaries();
        Callback { cx, mark }
    }

    /// The object `handle` names in this activation, or `None`.
    fn resolve(&self, handle: RexxObjectPtr) -> Option<ObjRef> {
        self.callback().host.resolve(handle)
    }

    /// Each handle resolved once, a null one as `None`, or the position of the
    /// first handle that is not null and that this call does not hold: the
    /// 93.911 that `RaiseCondition` and `Throw` report for it.
    fn resolve_arguments<const N: usize>(
        &self,
        handles: [(RexxObjectPtr, &'static [u8; 1]); N],
    ) -> Result<[Option<ObjRef>; N], &'static [u8; 1]> {
        let mut objects = [None; N];
        for (object, (handle, position)) in objects.iter_mut().zip(handles) {
            if handle.is_null() {
                continue;
            }
            *object = Some(self.resolve(handle).ok_or(position)?);
        }
        Ok(objects)
    }

    /// `object` registered as a local reference.
    fn register(&self, object: ObjRef) -> RexxObjectPtr {
        self.callback().host.register_local(object)
    }

    /// `Int64ToObject`, `IntptrToObject` and `Int32ToObject`: the whole number a
    /// value that fits a pointer becomes.
    pub fn signed_object(&self, value: i64) -> RexxObjectPtr {
        let mut cx = self.callback();
        let object = cx.host.whole_number(value);
        cx.host.register_local(object)
    }

    /// `UnsignedInt64ToObject`, `UintptrToObject`, `StringSizeToObject` and
    /// `UnsignedInt32ToObject`.
    pub fn unsigned_object(&self, value: u64) -> RexxObjectPtr {
        let mut cx = self.callback();
        let object = cx.host.unsigned_number(value);
        cx.host.register_local(object)
    }

    /// `handle`'s value as a whole number from `min` to `max`, which serves
    /// `ObjectToSignedInteger` and `ObjectToWholeNumber`, or `None`.
    pub fn signed_value(&self, handle: RexxObjectPtr, min: i64, max: i64) -> Option<i64> {
        let object = self.resolve(handle)?;
        let found = self.callback().host.signed_integer(object, min, max);
        found
            .ok()
            .flatten()
            .filter(|number| (min..=max).contains(number))
    }

    /// `handle`'s value as a whole number from zero to `max`, which serves
    /// `ObjectToUnsignedInteger` and `ObjectToStringSize`, or `None`.
    pub fn unsigned_value(&self, handle: RexxObjectPtr, max: u64) -> Option<u64> {
        let object = self.resolve(handle)?;
        let found = self.callback().host.unsigned_integer(object, max);
        found.ok().flatten().filter(|number| *number <= max)
    }

    /// `ObjectToLogical`: the logical value, or `None`.
    pub fn logical_value(&self, handle: RexxObjectPtr) -> Option<bool> {
        let object = self.resolve(handle)?;
        let found = self.callback().host.logical(object);
        found.ok()?.ok()
    }

    /// `ObjectToDouble`: the double value, or `None`.
    pub fn double_value(&self, handle: RexxObjectPtr) -> Option<f64> {
        let object = self.resolve(handle)?;
        let found = self.callback().host.double_value(object);
        found.ok().flatten()
    }

    /// `LogicalToObject`: `.true` for any value but zero.
    pub fn logical_object(&self, value: bool) -> RexxObjectPtr {
        let mut cx = self.callback();
        let constants = cx.host.constants();
        let object = if value {
            constants.true_object
        } else {
            constants.false_object
        };
        cx.host.register_local(object)
    }

    /// `DoubleToObject`.
    pub fn double_default_object(&self, value: f64) -> RexxObjectPtr {
        self.double_object(value, DOUBLE_DIGITS)
    }

    /// `NewString` and `NewStringFromAsciiz`.
    pub fn string_object(&self, bytes: &[u8]) -> RexxObjectPtr {
        let mut cx = self.callback();
        let object = cx.host.new_string(bytes);
        cx.host.register_local(object)
    }

    /// `ValueToObject`: the object of one descriptor an extension filled, whose
    /// `CSTRING` value, where it has one, is `text`, or null where the
    /// descriptor converts to nothing.
    pub fn value_to_object(
        &self,
        declared: u16,
        value: Value,
        text: Option<&[u8]>,
    ) -> RexxObjectPtr {
        let mut cx = self.callback();
        let value = match (value, text) {
            (Value::CString(_), Some(text)) => Value::CString(cx.strings.intern(text)),
            (value, _) => value,
        };
        match values::from_native(&mut cx, declared, value).ok().flatten() {
            Some(object) => cx.host.register_local(object),
            None => std::ptr::null_mut(),
        }
    }

    /// `ValuesToObject`: an array of each descriptor's object.
    pub fn values_to_object(&self, described: &[(u16, Value, Option<Vec<u8>>)]) -> RexxObjectPtr {
        // Each is registered as it is made, so that making the next cannot
        // collect it.
        let handles: Vec<RexxObjectPtr> = described
            .iter()
            .map(|(declared, value, text)| self.value_to_object(*declared, *value, text.as_deref()))
            .collect();
        let items: Vec<Option<ObjRef>> =
            handles.iter().map(|handle| self.resolve(*handle)).collect();
        self.with_surface(
            "RexxThreadInterface.ValuesToObject",
            std::ptr::null_mut(),
            |cx| {
                let surface = cx.host.surface().expect("checked by with_surface");
                let array = surface.new_array(&items);
                cx.host.register_local(array)
            },
        )
    }

    /// `RaiseException0`: a host that serves the callback tables holds the
    /// condition itself, and one that does not records it here.
    pub fn raise_syntax(&self, number: usize) {
        let mut cx = self.callback();
        match cx.host.surface() {
            Some(surface) => surface.raise_exception(number, None),
            None => {
                drop(cx);
                self.raise(number);
            }
        }
    }

    /// `RaiseException1` and `RaiseException2`: the substitutions as a new
    /// array, a handle this activation does not hold an empty slot.
    pub fn raise_with(&self, slot: &'static str, number: usize, substitutions: &[RexxObjectPtr]) {
        let items: Vec<Option<ObjRef>> = substitutions
            .iter()
            .map(|handle| self.resolve(*handle))
            .collect();
        self.with_surface(slot, (), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            let array = surface.new_array(&items);
            surface.raise_exception(number, Some(array));
        });
    }

    /// `RaiseException`: `substitutions` is the extension's own array.
    pub fn raise_with_array(&self, number: usize, substitutions: RexxObjectPtr) {
        let array = self.resolve(substitutions);
        self.with_surface("RexxThreadInterface.RaiseException", (), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            surface.raise_exception(number, array);
        });
    }

    /// `RaiseCondition`, with `name` in upper case.
    /// A null `description`, `additional` or `result` is an argument not
    /// given; a handle this call does not hold is 93.911 naming its argument,
    /// as `throw` reports one, and no condition is raised.
    pub fn raise_condition(
        &self,
        name: &[u8],
        description: RexxObjectPtr,
        additional: RexxObjectPtr,
        result: RexxObjectPtr,
    ) {
        let resolved =
            self.resolve_arguments([(description, b"2"), (additional, b"3"), (result, b"4")]);
        let name = name.to_ascii_uppercase();
        self.with_surface("RexxThreadInterface.RaiseCondition", (), |cx| {
            let [description, additional, result] = match resolved {
                Ok(objects) => objects,
                Err(position) => return unknown_handle(cx, position),
            };
            let surface = cx.host.surface().expect("checked by with_surface");
            surface.raise_condition(&name, description, additional, result);
        });
    }

    /// `Throw` through the table `slot` names: `name` as the extension passed
    /// it, `None` for a null pointer. A null `rc`, `description` or
    /// `additional` is an argument not given; a handle this call does not
    /// hold is 93.911 naming its argument, as `ThrowObject` reports one.
    pub fn throw(
        &self,
        slot: &'static str,
        name: Option<&[u8]>,
        rc: RexxObjectPtr,
        description: RexxObjectPtr,
        additional: RexxObjectPtr,
    ) {
        let resolved =
            self.resolve_arguments([(rc, b"2"), (description, b"3"), (additional, b"4")]);
        self.with_surface(slot, (), |cx| {
            let [rc, description, additional] = match resolved {
                Ok(objects) => objects,
                Err(position) => return unknown_handle(cx, position),
            };
            let surface = cx.host.surface().expect("checked by with_surface");
            surface.throw(name, rc, description, additional);
        });
    }

    /// `CheckCondition`.
    pub fn check_condition(&self) -> bool {
        if self.pending().is_some() {
            return true;
        }
        self.with_surface("RexxThreadInterface.CheckCondition", false, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .has_condition()
        })
    }

    /// `ClearCondition`.
    pub fn clear_condition(&self) {
        self.clear_pending();
        self.with_surface("RexxThreadInterface.ClearCondition", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .clear_condition();
        });
    }

    /// `GetConditionInfo`, null where no condition is held.
    pub fn condition_info(&self) -> RexxObjectPtr {
        self.with_surface(
            "RexxThreadInterface.GetConditionInfo",
            std::ptr::null_mut(),
            |cx| {
                let surface = cx.host.surface().expect("checked by with_surface");
                match surface.condition_object() {
                    Some(object) => cx.host.register_local(object),
                    None => std::ptr::null_mut(),
                }
            },
        )
    }

    /// `DisplayCondition`.
    pub fn display_condition(&self) -> isize {
        // `Error_Interpretation / 1000`, the stub's own answer where the
        // call fails.
        self.with_surface("RexxThreadInterface.DisplayCondition", 49, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .display_condition()
        })
    }

    /// `DecodeConditionInfo` over the directory `handle` names, or `None`
    /// for a handle this activation does not hold.
    pub fn decode_condition(&self, handle: RexxObjectPtr) -> Option<DecodedCondition> {
        let directory = self.resolve(handle)?;
        self.with_surface("RexxThreadInterface.DecodeConditionInfo", None, |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            let mut entry = |name: &[u8]| surface.directory_entry(directory, name);
            let name = entry(b"CONDITION");
            let code = entry(b"CODE");
            let rc = entry(b"RC");
            let position = entry(b"POSITION");
            let (message, errortext, program) =
                (entry(b"MESSAGE"), entry(b"ERRORTEXT"), entry(b"PROGRAM"));
            let (description, additional) = (entry(b"DESCRIPTION"), entry(b"ADDITIONAL"));
            // The structure's `description` is a String and its `additional`
            // an Array. A program can raise a condition with other objects
            // there, and those are left out.
            let description = description.filter(|&object| surface.is_string(object));
            let additional = additional.filter(|&object| surface.is_of_class(object, "Array"));
            let mut handle = |found: Option<ObjRef>| {
                found.map_or(std::ptr::null_mut(), |object| {
                    cx.host.register_local(object)
                })
            };
            let decoded = DecodedCondition {
                code: 0,
                rc: 0,
                position: 0,
                name: handle(name),
                message: handle(message),
                errortext: handle(errortext),
                program: handle(program),
                description: handle(description),
                additional: handle(additional),
            };
            let text = |found: Option<ObjRef>, cx: &mut Conversion<'_>| {
                Some(cx.host.string_value_text(found?))
            };
            let syntax = text(name, cx).is_some_and(|name| name == b"SYNTAX");
            // `CODE` is read for `SYNTAX` alone, whose `RC` names the major
            // error. The `RC` of `ERROR` and `FAILURE` is what a command
            // returned: any value, given where it is a whole number.
            let (code, rc) = match syntax {
                true => (
                    text(code, cx).map_or(0, |code| message_number(&code)),
                    text(rc, cx).map_or(0, |rc| message_number(&rc) / 1000),
                ),
                false => {
                    let rc = rc
                        .and_then(|rc| {
                            cx.host
                                .signed_integer(
                                    rc,
                                    -crate::values::MAX_WHOLENUMBER,
                                    crate::values::MAX_WHOLENUMBER,
                                )
                                .ok()
                                .flatten()
                        })
                        .and_then(|rc| isize::try_from(rc).ok())
                        .unwrap_or(0);
                    (0, rc)
                }
            };
            Some(DecodedCondition {
                code,
                rc,
                position: text(position, cx)
                    .and_then(|position| std::str::from_utf8(&position).ok()?.parse().ok())
                    .unwrap_or(0),
                ..decoded
            })
        })
    }

    /// Runs `serve` against the host's [`Surface`] and the object `handle`
    /// names, answering `refused` for a handle this activation does not
    /// hold, or recording `slot` as refused where the host has no surface.
    fn with_object<R>(
        &self,
        slot: &'static str,
        handle: RexxObjectPtr,
        refused: R,
        serve: impl FnOnce(&mut Conversion<'_>, ObjRef) -> R,
    ) -> R {
        let Some(object) = self.resolve(handle) else {
            return refused;
        };
        self.with_surface(slot, refused, |cx| serve(cx, object))
    }

    /// `ObjectToString`.
    pub fn object_to_string(&self, handle: RexxObjectPtr) -> RexxObjectPtr {
        self.with_object(
            "RexxThreadInterface.ObjectToString",
            handle,
            std::ptr::null_mut(),
            |cx, object| {
                let surface = cx.host.surface().expect("checked by with_surface");
                match surface.request_string(object) {
                    Some(string) => cx.host.register_local(string),
                    None => std::ptr::null_mut(),
                }
            },
        )
    }

    /// `ObjectToStringValue`: the string value's bytes, at one address per
    /// string kept as by [`Conversion::c_string_for`].
    pub fn object_to_string_value(&self, handle: RexxObjectPtr) -> CSTRING {
        self.with_object(
            "RexxThreadInterface.ObjectToStringValue",
            handle,
            std::ptr::null(),
            |cx, object| {
                let surface = cx.host.surface().expect("checked by with_surface");
                let Some(string) = surface.request_string(object) else {
                    return std::ptr::null();
                };
                cx.host.register_local(string);
                let bytes = cx.host.string_value_text(string);
                cx.c_string_for(string, &bytes)
            },
        )
    }

    /// A string object's bytes, or `None` for a handle this activation does
    /// not hold or an object that is not a string.
    pub fn string_bytes(&self, handle: RexxObjectPtr) -> Option<Vec<u8>> {
        let object = self.resolve(handle)?;
        let cx = self.callback();
        cx.host
            .string_bytes(object)
            .map(std::borrow::Cow::into_owned)
    }

    /// `StringUpper` and `StringLower`: the string itself where the case
    /// changes nothing.
    pub fn string_case(&self, handle: RexxObjectPtr, upper: bool) -> RexxObjectPtr {
        let Some(bytes) = self.string_bytes(handle) else {
            return std::ptr::null_mut();
        };
        let changed = if upper {
            bytes.to_ascii_uppercase()
        } else {
            bytes.to_ascii_lowercase()
        };
        if changed == bytes {
            return handle;
        }
        self.string_object(&changed)
    }

    /// `IsString`.
    pub fn is_string(&self, handle: RexxObjectPtr) -> bool {
        self.with_object(
            "RexxThreadInterface.IsString",
            handle,
            false,
            |cx, object| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .is_string(object)
            },
        )
    }

    /// Whether `handle` names an object that is not an instance of the
    /// built-in class `id`. A handle this activation does not hold names none.
    pub(crate) fn is_other_than(&self, handle: RexxObjectPtr, id: &'static str) -> bool {
        self.resolve(handle).is_some_and(|object| {
            let mut cx = self.callback();
            (cx.host.surface()).is_some_and(|surface| !surface.is_instance(object, id))
        })
    }

    /// Whether `ObjectToValue`'s particular conversion can send a method of
    /// the program's own. Descriptors refused without converting, and rows
    /// that only test or return handles, do not send.
    pub(crate) fn value_conversion_may_run(&self, handle: RexxObjectPtr, declared: u16) -> bool {
        use values::code;
        if is_optional(declared)
            || values::source(declared) != Some(Source::Argument)
            || matches!(
                declared,
                code::REXX_OBJECT_PTR
                    | code::POINTER
                    | code::REXX_CLASS_OBJECT
                    | code::REXX_MUTABLE_BUFFER_OBJECT
                    | code::REXX_VARIABLE_REFERENCE_OBJECT
            )
        {
            return false;
        }
        let mut cx = self.callback();
        let Some(object) = cx.host.resolve(handle) else {
            return false;
        };
        if declared == code::REXX_STEM_OBJECT && (cx.host.is_stem(object) || cx.host.is_method()) {
            return false;
        }
        let Some(surface) = cx.host.surface() else {
            return false;
        };
        match declared {
            // An Array request can send REQUEST or MAKEARRAY, even on a
            // String subclass.
            code::REXX_ARRAY_OBJECT => {
                !surface.is_of_class(object, "String") && !surface.is_of_class(object, "Array")
            }
            // Scalar and pointer-string conversions read a String
            // subclass's own characters.
            _ => !surface.is_instance(object, "String"),
        }
    }

    /// `IsDirectory`, `IsStringTable`, `IsArray`, `IsStem`, `IsBuffer`,
    /// `IsPointer`, `IsMutableBuffer` and `IsVariableReference`: whether the
    /// object is an instance of exactly the class `id` names.
    pub fn is_of_class(&self, slot: &'static str, handle: RexxObjectPtr, id: &str) -> bool {
        self.with_object(slot, handle, false, |cx, object| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .is_of_class(object, id)
        })
    }

    /// `NewBufferString`: a string object to be written through
    /// [`Activation::buffer_string_data`] and then finished.
    pub fn new_buffer_string(&self, length: usize) -> RexxObjectPtr {
        self.with_surface(
            "RexxThreadInterface.NewBufferString",
            std::ptr::null_mut(),
            |cx| {
                let surface = cx.host.surface().expect("checked by with_surface");
                // A length there is no room for answers null and raises Error 5 as the
                // call returns, which is what ooRexx does for one it can't allocate.
                let Some(string) = surface
                    .new_raw_string(length)
                    .filter(|&string| cx.strings.writable(string, length).is_some())
                else {
                    surface.raise_exception(5_000, None);
                    return std::ptr::null_mut();
                };
                cx.host.register_local(string)
            },
        )
    }

    /// `BufferStringLength`: the length the string was made at.
    pub fn buffer_string_length(&self, handle: RexxObjectPtr) -> usize {
        let Some(object) = self.resolve(handle) else {
            return 0;
        };
        let cx = self.callback();
        match cx.strings.writable_length(object) {
            Some(length) => length,
            None => cx.host.string_bytes(object).map_or(0, |bytes| bytes.len()),
        }
    }

    /// `BufferStringData`: the address the extension writes the string's
    /// bytes through, valid until the call ends.
    pub fn buffer_string_data(&self, handle: RexxObjectPtr) -> POINTER {
        let Some(object) = self.resolve(handle) else {
            return std::ptr::null_mut();
        };
        let mut cx = self.callback();
        cx.strings
            .writable_address(object)
            .unwrap_or(std::ptr::null_mut())
    }

    /// `FinishBufferString`: the first `length` bytes written become the
    /// string's value, and the answer is the same string.
    pub fn finish_buffer_string(&self, handle: RexxObjectPtr, length: usize) -> RexxObjectPtr {
        let Some(object) = self.resolve(handle) else {
            return std::ptr::null_mut();
        };
        self.with_surface(
            "RexxThreadInterface.FinishBufferString",
            std::ptr::null_mut(),
            |cx| {
                let Some((made, length)) = cx.strings.written(object, length) else {
                    return handle;
                };
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .finish_string(object, &made, length);
                handle
            },
        )
    }

    /// `NewBuffer`.
    pub fn new_buffer(&self, length: usize) -> RexxObjectPtr {
        self.with_surface(
            "RexxThreadInterface.NewBuffer",
            std::ptr::null_mut(),
            |cx| {
                // `NULLOBJECT` where the bytes can't be allocated: the call
                // fails and the program goes on.
                match cx
                    .host
                    .surface()
                    .expect("checked by with_surface")
                    .new_buffer(length)
                {
                    Some(buffer) => cx.host.register_local(buffer),
                    None => std::ptr::null_mut(),
                }
            },
        )
    }

    /// `BufferData` and `BufferLength`.
    pub fn buffer_data(
        &self,
        slot: &'static str,
        handle: RexxObjectPtr,
    ) -> Option<(POINTER, usize)> {
        self.with_object(slot, handle, None, |cx, object| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .buffer_data(object)
        })
    }

    /// `NewMutableBuffer`.
    pub fn new_mutable_buffer(&self, capacity: usize) -> RexxObjectPtr {
        self.with_surface(
            "RexxThreadInterface.NewMutableBuffer",
            std::ptr::null_mut(),
            |cx| {
                // `NULLOBJECT` where the room can't be reserved, so that no
                // extension writes past what it was given.
                match cx
                    .host
                    .surface()
                    .expect("checked by with_surface")
                    .new_mutable_buffer(capacity)
                {
                    Some(buffer) => cx.host.register_local(buffer),
                    None => std::ptr::null_mut(),
                }
            },
        )
    }

    /// `MutableBufferData`, `MutableBufferLength` and `MutableBufferCapacity`.
    pub fn mutable_buffer(
        &self,
        slot: &'static str,
        handle: RexxObjectPtr,
    ) -> Option<(POINTER, usize, usize)> {
        self.with_object(slot, handle, None, |cx, object| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .mutable_buffer(object)
        })
    }

    /// `SetMutableBufferLength`.
    pub fn set_mutable_buffer_length(&self, handle: RexxObjectPtr, length: usize) -> usize {
        self.with_object(
            "RexxThreadInterface.SetMutableBufferLength",
            handle,
            0,
            |cx, object| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .set_mutable_buffer_length(object, length)
                    .unwrap_or(0)
            },
        )
    }

    /// `SetMutableBufferCapacity`.
    pub fn set_mutable_buffer_capacity(&self, handle: RexxObjectPtr, capacity: usize) -> POINTER {
        self.with_object(
            "RexxThreadInterface.SetMutableBufferCapacity",
            handle,
            std::ptr::null_mut(),
            |cx, object| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .set_mutable_buffer_capacity(object, capacity)
                    .unwrap_or(std::ptr::null_mut())
            },
        )
    }

    /// `GetCSelf`: the running method's `CSELF`, null outside a method.
    pub fn cself(&self) -> POINTER {
        let mut cx = self.callback();
        if !cx.host.is_method() {
            return std::ptr::null_mut();
        }
        match cx.host.cself() {
            Ok(Some(address)) => address,
            // The lock's refusal is a condition the host holds.
            Ok(None) | Err(_) => std::ptr::null_mut(),
        }
    }

    /// `ObjectToCSelf` and `ObjectToCSelfScoped`.
    pub fn object_cself(&self, handle: RexxObjectPtr, scope: Option<RexxObjectPtr>) -> POINTER {
        let slot = if scope.is_some() {
            "RexxThreadInterface.ObjectToCSelfScoped"
        } else {
            "RexxThreadInterface.ObjectToCSelf"
        };
        let scope = match scope {
            Some(handle) => match self.resolve(handle) {
                Some(scope) => Some(scope),
                None => return std::ptr::null_mut(),
            },
            None => None,
        };
        self.with_object(slot, handle, std::ptr::null_mut(), |cx, object| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .object_cself(object, scope)
                .unwrap_or(std::ptr::null_mut())
        })
    }

    /// `PointerValue`: the address a `.Pointer` holds, null for anything
    /// else.
    pub fn pointer_value(&self, handle: RexxObjectPtr) -> POINTER {
        let Some(object) = self.resolve(handle) else {
            return std::ptr::null_mut();
        };
        self.callback()
            .host
            .pointer_value(object)
            .unwrap_or(std::ptr::null_mut())
    }

    /// Sends `name` to the object `receiver` names with `arguments`, the
    /// objects handles and strings name, answering the object it answered,
    /// or `None` where it answered nothing or raised.
    fn send_to(
        &self,
        slot: &'static str,
        receiver: Option<ObjRef>,
        name: &[u8],
        arguments: &[Argument<'_>],
    ) -> Option<ObjRef> {
        self.send_as(slot, receiver, None, name, arguments)
    }

    /// [`Activation::send_to`] of the method that the built-in class `id`
    /// defines for `name`, as [`Surface::send_own`] runs it. A `receiver` that
    /// is not an instance of that class gets no message: 98.901 is held
    /// (`r[native.calls.wrong-object]`).
    fn send_own(
        &self,
        slot: &'static str,
        receiver: Option<ObjRef>,
        id: &'static str,
        name: &[u8],
        arguments: &[Argument<'_>],
    ) -> Option<ObjRef> {
        self.send_as(slot, receiver, Some(id), name, arguments)
    }

    /// [`Activation::send_to`], or [`Activation::send_own`] where `own` names
    /// the class.
    fn send_as(
        &self,
        slot: &'static str,
        receiver: Option<ObjRef>,
        own: Option<&'static str>,
        name: &[u8],
        arguments: &[Argument<'_>],
    ) -> Option<ObjRef> {
        let receiver = receiver?;
        self.with_surface(slot, None, |cx| {
            // An argument made here is a temporary root for this send alone,
            // and no local reference: the extension has no handle to release.
            let mut objects = Vec::with_capacity(arguments.len());
            for argument in arguments {
                objects.push(match argument {
                    Argument::Handle(handle) => cx.host.resolve(*handle),
                    Argument::Text(bytes) => Some(cx.host.new_string(bytes)),
                    Argument::Number(number) => {
                        let value = i64::try_from(*number).unwrap_or(i64::MAX);
                        Some(cx.host.whole_number(value))
                    }
                });
            }
            let surface = cx.host.surface().expect("checked by with_surface");
            let answered = match own {
                None => surface.send(receiver, name, None, &objects),
                Some(id) => match surface.send_own(receiver, id, name, &objects) {
                    Some(answered) => answered,
                    None => {
                        raise_wrong_object(surface, receiver);
                        return None;
                    }
                },
            };
            let answer = answered.ok().flatten()?;
            cx.host.register_local(answer);
            Some(answer)
        })
    }

    /// [`Activation::send_to`] answering a handle, null for nothing.
    fn send_for_handle(
        &self,
        slot: &'static str,
        receiver: Option<ObjRef>,
        name: &[u8],
        arguments: &[Argument<'_>],
    ) -> RexxObjectPtr {
        self.handle_of(self.send_to(slot, receiver, name, arguments))
    }

    /// An answer as a handle, null for nothing.
    fn handle_of(&self, answer: Option<ObjRef>) -> RexxObjectPtr {
        match answer {
            Some(object) => self.register(object),
            None => std::ptr::null_mut(),
        }
    }

    /// An answer as a whole number, zero for nothing.
    fn count_of(&self, answer: Option<ObjRef>) -> usize {
        let Some(answer) = answer else {
            return 0;
        };
        let found = self.callback().host.unsigned_integer(answer, u64::MAX);
        found
            .ok()
            .flatten()
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0)
    }

    /// An answer as its truth value, false for nothing.
    fn truth_of(&self, answer: Option<ObjRef>) -> bool {
        let Some(answer) = answer else {
            return false;
        };
        let found = self.callback().host.logical(answer);
        matches!(found, Ok(Ok(true)))
    }

    /// The built-in class `id` names.
    fn class(&self, slot: &'static str, id: &str) -> Option<ObjRef> {
        self.with_surface(slot, None, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .class_object(id)
        })
    }

    /// The item a collection holds at `index`, or `None` where it holds none,
    /// which `get` answers as a null reference where the message answers
    /// `.nil`. The own `HASINDEX` and `AT` of the built-in class `own` answer,
    /// as [`Activation::send_own`] runs them.
    fn item_at(
        &self,
        slot: &'static str,
        collection: RexxObjectPtr,
        own: &'static str,
        index: Argument<'_>,
    ) -> RexxObjectPtr {
        let collection = self.resolve(collection);
        if !self.truth_of(self.send_own(slot, collection, own, b"HASINDEX", &[index])) {
            return std::ptr::null_mut();
        }
        self.handle_of(self.send_own(slot, collection, own, b"AT", &[index]))
    }

    /// Holds `Error_Incorrect_method_positive` for the argument at `position`.
    fn raise_not_positive(&self, slot: &'static str, position: usize) {
        let position = {
            let mut cx = self.callback();
            let object = cx.host.whole_number(i64::try_from(position).unwrap_or(0));
            cx.host.register_local(object)
        };
        self.raise_with(slot, INCORRECT_METHOD_POSITIVE, &[position]);
    }

    /// `ArrayAt`: the item, null beyond the array's size.
    pub fn array_at(&self, array: RexxObjectPtr, index: usize) -> RexxObjectPtr {
        const SLOT: &str = "RexxThreadInterface.ArrayAt";
        if index == 0 {
            self.raise_not_positive(SLOT, 1);
            return std::ptr::null_mut();
        }
        self.item_at(SLOT, array, "Array", Argument::Number(index))
    }

    /// `ArrayPut`: the array's own `PUT`, as `Activation::send_own` runs
    /// it.
    pub fn array_put(&self, array: RexxObjectPtr, item: RexxObjectPtr, index: usize) {
        const SLOT: &str = "RexxThreadInterface.ArrayPut";
        if index == 0 {
            self.raise_not_positive(SLOT, 2);
            return;
        }
        let array = self.resolve(array);
        self.send_own(
            SLOT,
            array,
            "Array",
            b"PUT",
            &[Argument::Handle(item), Argument::Number(index)],
        );
    }

    /// `ArrayAppend` and `ArrayAppendString`: the index the item landed at.
    pub fn array_append(
        &self,
        slot: &'static str,
        array: RexxObjectPtr,
        item: Argument<'_>,
    ) -> usize {
        let array = self.resolve(array);
        self.count_of(self.send_own(slot, array, "Array", b"APPEND", &[item]))
    }

    /// `ArraySize` and `ArrayItems`: what `SIZE` and `ITEMS` answer.
    pub fn array_count(&self, slot: &'static str, array: RexxObjectPtr, name: &[u8]) -> usize {
        let array = self.resolve(array);
        self.count_of(self.send_own(slot, array, "Array", name, &[]))
    }

    /// `ArrayDimension`: the number of dimensions, which is 1 for any
    /// single-dimensional array, empty too, where `DIMENSION` answers 0 for
    /// an empty one. Zero for anything that answers no dimension.
    pub fn array_dimension(&self, array: RexxObjectPtr) -> usize {
        let array = self.resolve(array);
        let Some(answer) = self.send_own(
            "RexxThreadInterface.ArrayDimension",
            array,
            "Array",
            b"DIMENSION",
            &[],
        ) else {
            return 0;
        };
        let found = self.callback().host.unsigned_integer(answer, u64::MAX);
        found
            .ok()
            .flatten()
            .and_then(|dimensions| usize::try_from(dimensions).ok())
            .map_or(0, |dimensions| dimensions.max(1))
    }

    /// `NewArray`: an array of that size and no items, or 93.959 for a size
    /// above the largest fixed array size.
    pub fn new_array_sized(&self, size: usize) -> RexxObjectPtr {
        const SLOT: &str = "RexxThreadInterface.NewArray";
        const MAX_FIXED_ARRAY_SIZE: u64 = 100_000_000_000_000_000;
        if u64::cast_from(size) > MAX_FIXED_ARRAY_SIZE {
            self.with_surface(SLOT, (), |cx| {
                let limit = cx
                    .host
                    .new_string(MAX_FIXED_ARRAY_SIZE.to_string().as_bytes());
                cx.host.register_local(limit);
                let surface = cx.host.surface().expect("checked by with_surface");
                let substitutions = surface.new_array(&[Some(limit)]);
                surface.raise_exception(93_959, Some(substitutions));
            });
            return std::ptr::null_mut();
        }
        if size == 0 {
            // `.array~new(0)` has one dimension; this Array has none yet
            // (`r[native.calls.new-array]`).
            return self.array_of(SLOT, &[]);
        }
        let class = self.class(SLOT, "Array");
        self.send_for_handle(SLOT, class, b"NEW", &[Argument::Number(size)])
    }

    /// `ArrayOfOne` to `ArrayOfFour`: a null handle an empty slot.
    pub fn array_of(&self, slot: &'static str, items: &[RexxObjectPtr]) -> RexxObjectPtr {
        let items: Vec<Option<ObjRef>> = items.iter().map(|item| self.resolve(*item)).collect();
        self.with_surface(slot, std::ptr::null_mut(), |cx| {
            let array = cx
                .host
                .surface()
                .expect("checked by with_surface")
                .new_array(&items);
            cx.host.register_local(array)
        })
    }

    /// `NewDirectory`, `NewStringTable` and `NewStem`'s nameless form: the
    /// class's `NEW` with `arguments`.
    pub fn new_instance_of(
        &self,
        slot: &'static str,
        id: &str,
        arguments: &[Argument<'_>],
    ) -> RexxObjectPtr {
        let class = self.class(slot, id);
        self.send_for_handle(slot, class, b"NEW", arguments)
    }

    /// `DirectoryPut` and `StringTablePut`: the collection's own `put`.
    pub fn table_put(
        &self,
        slot: &'static str,
        table: RexxObjectPtr,
        item: RexxObjectPtr,
        index: &[u8],
    ) {
        let Some(table) = self.resolve(table) else {
            return;
        };
        let item = self.resolve(item);
        self.with_surface(slot, (), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            if surface.store_put(table, index, item).is_none() {
                raise_wrong_object(surface, table);
            }
        });
    }

    /// `DirectoryAt` and `StringTableAt`: the collection's own `get`.
    pub fn table_at(
        &self,
        slot: &'static str,
        table: RexxObjectPtr,
        index: &[u8],
    ) -> RexxObjectPtr {
        self.store_answer(slot, table, |surface, collection| {
            surface.store_get(collection, index)
        })
    }

    /// `DirectoryRemove` and `StringTableRemove`: the collection's own
    /// `remove`.
    pub fn table_remove(
        &self,
        slot: &'static str,
        table: RexxObjectPtr,
        index: &[u8],
    ) -> RexxObjectPtr {
        self.store_answer(slot, table, |surface, collection| {
            surface.store_remove(collection, index)
        })
    }

    /// Runs a direct collection member, answering its object as a handle, null
    /// for none or a raised condition. An object that is no collection the host
    /// stores is 98.901, as [`Activation::send_own`] raises it.
    fn store_answer(
        &self,
        slot: &'static str,
        table: RexxObjectPtr,
        serve: impl FnOnce(&mut dyn Surface, ObjRef) -> Option<Result<Option<ObjRef>, ()>>,
    ) -> RexxObjectPtr {
        let Some(collection) = self.resolve(table) else {
            return std::ptr::null_mut();
        };
        self.with_surface(slot, std::ptr::null_mut(), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            let answered = serve(surface, collection);
            if answered.is_none() {
                raise_wrong_object(surface, collection);
            }
            match answered {
                Some(Ok(Some(object))) => cx.host.register_local(object),
                Some(Ok(None) | Err(())) | None => std::ptr::null_mut(),
            }
        })
    }

    /// `SupplierItem` and `SupplierIndex`.
    pub fn supplier_object(
        &self,
        slot: &'static str,
        supplier: RexxObjectPtr,
        name: &[u8],
    ) -> RexxObjectPtr {
        let supplier = self.resolve(supplier);
        self.handle_of(self.send_own(slot, supplier, "Supplier", name, &[]))
    }

    /// `SupplierAvailable`.
    pub fn supplier_available(&self, supplier: RexxObjectPtr) -> bool {
        let supplier = self.resolve(supplier);
        self.truth_of(self.send_own(
            "RexxThreadInterface.SupplierAvailable",
            supplier,
            "Supplier",
            b"AVAILABLE",
            &[],
        ))
    }

    /// `SupplierNext`.
    pub fn supplier_next(&self, supplier: RexxObjectPtr) {
        let supplier = self.resolve(supplier);
        self.send_own(
            "RexxThreadInterface.SupplierNext",
            supplier,
            "Supplier",
            b"NEXT",
            &[],
        );
    }

    /// `NewSupplier`.
    pub fn new_supplier(&self, values: RexxObjectPtr, names: RexxObjectPtr) -> RexxObjectPtr {
        const SLOT: &str = "RexxThreadInterface.NewSupplier";
        let class = self.class(SLOT, "Supplier");
        self.send_for_handle(
            SLOT,
            class,
            b"NEW",
            &[Argument::Handle(values), Argument::Handle(names)],
        )
    }

    /// `SetStemElement` and `SetStemArrayElement`: `tail` as written, which a
    /// compound variable's tail is not upper-cased from.
    pub fn stem_set(
        &self,
        slot: &'static str,
        stem: RexxObjectPtr,
        tail: Argument<'_>,
        value: RexxObjectPtr,
    ) {
        let stem = self.resolve(stem);
        self.send_own(slot, stem, "Stem", b"[]=", &[Argument::Handle(value), tail]);
    }

    /// `GetStemElement` and `GetStemArrayElement`: null for a tail the stem
    /// holds no value for.
    pub fn stem_get(
        &self,
        slot: &'static str,
        stem: RexxObjectPtr,
        tail: Argument<'_>,
    ) -> RexxObjectPtr {
        self.item_at(slot, stem, "Stem", tail)
    }

    /// `DropStemElement` and `DropStemArrayElement`.
    pub fn stem_drop(&self, slot: &'static str, stem: RexxObjectPtr, tail: Argument<'_>) {
        let stem = self.resolve(stem);
        self.send_own(slot, stem, "Stem", b"REMOVE", &[tail]);
    }

    /// `GetAllStemElements` and `GetStemValue`: `TODIRECTORY` and the value
    /// `[]` answers with no tail.
    pub fn stem_whole(
        &self,
        slot: &'static str,
        stem: RexxObjectPtr,
        name: &[u8],
    ) -> RexxObjectPtr {
        let stem = self.resolve(stem);
        self.handle_of(self.send_own(slot, stem, "Stem", name, &[]))
    }

    /// Runs `serve` against the host's surface, answering its object as a
    /// handle, null for none.
    fn surface_handle(
        &self,
        slot: &'static str,
        serve: impl FnOnce(&mut dyn Surface) -> Option<ObjRef>,
    ) -> RexxObjectPtr {
        self.with_surface(slot, std::ptr::null_mut(), |cx| {
            match serve(cx.host.surface().expect("checked by with_surface")) {
                Some(object) => cx.host.register_local(object),
                None => std::ptr::null_mut(),
            }
        })
    }

    /// `GetContextVariable`. `outer` is the host frame of the call whose
    /// context it came through, where that is not this call: a context kept
    /// from an enclosing call reaches that call's caller, as the blocking
    /// members use the context's own activation.
    pub fn context_variable(&self, outer: Option<u64>, name: &[u8]) -> RexxObjectPtr {
        self.surface_handle("CallContextInterface.GetContextVariable", |surface| {
            in_caller(surface, outer, |surface| surface.context_variable(name))
        })
    }

    /// `SetContextVariable`: a handle this activation does not hold assigns
    /// nothing. `outer` as [`Activation::context_variable`]'s.
    pub fn set_context_variable(&self, outer: Option<u64>, name: &[u8], value: RexxObjectPtr) {
        let Some(value) = self.resolve(value) else {
            return;
        };
        self.with_surface("CallContextInterface.SetContextVariable", (), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            in_caller(surface, outer, |surface| {
                surface.set_context_variable(name, value);
            });
        });
    }

    /// `DropContextVariable`. `outer` as [`Activation::context_variable`]'s.
    pub fn drop_context_variable(&self, outer: Option<u64>, name: &[u8]) {
        self.with_surface("CallContextInterface.DropContextVariable", (), |cx| {
            let surface = cx.host.surface().expect("checked by with_surface");
            in_caller(surface, outer, |surface| {
                surface.drop_context_variable(name)
            });
        });
    }

    /// `GetAllContextVariables`. `outer` as [`Activation::context_variable`]'s.
    pub fn context_variables(&self, outer: Option<u64>) -> RexxObjectPtr {
        self.surface_handle("CallContextInterface.GetAllContextVariables", |surface| {
            in_caller(surface, outer, |surface| surface.context_variables())
        })
    }

    /// One `RexxVariablePool` request against the calling activation.
    pub fn pool_request(&self, request: PoolRequest<'_>) -> PoolAnswer {
        self.with_surface(
            "RexxVariablePool",
            PoolAnswer::Served {
                new: true,
                value: None,
            },
            |cx| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .variable_pool(request)
            },
        )
    }

    /// The next variable of an `RXSHV_NEXTV` sequence, `None` at its end.
    pub fn pool_next(&self) -> Option<(Vec<u8>, Vec<u8>)> {
        self.next_pool_variable(|| {
            self.with_surface("RexxVariablePool", Vec::new(), |cx| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .pool_variables()
            })
        })
    }

    /// [`Surface::share_session_queue`].
    pub fn share_session_queue(&self) {
        self.with_surface("RexxAddQueue", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .share_session_queue();
        });
    }

    /// `RexxCallBack`.
    pub fn call_back(&self, label: &[u8], arguments: &[Option<Vec<u8>>]) -> CallBack {
        self.with_surface("RexxCallBack", CallBack::NoLabel, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .call_back(label, arguments)
        })
    }

    /// `GetObjectVariable`.
    pub fn object_variable(&self, name: &[u8]) -> RexxObjectPtr {
        self.surface_handle("MethodContextInterface.GetObjectVariable", |surface| {
            surface.object_variable(name)
        })
    }

    /// `SetGuardOn` and `SetGuardOff`.
    pub fn set_guard(&self, slot: &'static str, on: bool) {
        self.with_surface(slot, (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .set_guard(on);
        });
    }

    /// `SetGuardOnWhenUpdated` and `SetGuardOffWhenUpdated`.
    pub fn guard_when_updated(&self, slot: &'static str, name: &[u8], on: bool) -> RexxObjectPtr {
        self.surface_handle(slot, |surface| surface.guard_when_updated(name, on))
    }

    /// `GetObjectVariableReference` and `GetContextVariableReference`.
    pub fn variable_reference(
        &self,
        slot: &'static str,
        name: &[u8],
        object: bool,
    ) -> RexxObjectPtr {
        self.surface_handle(slot, |surface| surface.variable_reference(name, object))
    }

    /// `ResolveStemVariable`: a stem, or the stem the calling activation
    /// holds under the name the object's string value spells.
    pub fn resolve_stem(&self, handle: RexxObjectPtr) -> RexxObjectPtr {
        let Some(object) = self.resolve(handle) else {
            return std::ptr::null_mut();
        };
        let mut cx = self.callback();
        let stem = if cx.host.is_stem(object) {
            Some(object)
        } else {
            cx.host.context_stem(object).ok().flatten()
        };
        match stem {
            Some(stem) => cx.host.register_local(stem),
            None => std::ptr::null_mut(),
        }
    }

    /// `VariableReferenceName` and `VariableReferenceValue`: what the
    /// reference's own `NAME` and `VALUE` answer.
    pub fn reference_answer(
        &self,
        slot: &'static str,
        reference: RexxObjectPtr,
        name: &[u8],
    ) -> RexxObjectPtr {
        let reference = self.resolve(reference);
        self.handle_of(self.send_own(slot, reference, "VariableReference", name, &[]))
    }

    /// `SetVariableReferenceValue`.
    pub fn set_reference_value(&self, reference: RexxObjectPtr, value: RexxObjectPtr) {
        let reference = self.resolve(reference);
        self.send_own(
            "RexxThreadInterface.SetVariableReferenceValue",
            reference,
            "VariableReference",
            b"VALUE=",
            &[Argument::Handle(value)],
        );
    }

    /// `SendMessage` and its fixed-count forms: `name` upper-cased, and
    /// `arguments` the objects the extension passed, a null one omitted.
    pub fn send_message(
        &self,
        slot: &'static str,
        receiver: RexxObjectPtr,
        name: &[u8],
        scope: Option<RexxObjectPtr>,
        arguments: Vec<Option<ObjRef>>,
    ) -> RexxObjectPtr {
        let Some(receiver) = self.resolve(receiver) else {
            return std::ptr::null_mut();
        };
        let scope = match scope {
            Some(handle) => match self.resolve(handle) {
                Some(scope) => Some(scope),
                None => return std::ptr::null_mut(),
            },
            None => None,
        };
        let name = name.to_ascii_uppercase();
        self.surface_handle(slot, |surface| {
            surface
                .send(receiver, &name, scope, &arguments)
                .ok()
                .flatten()
        })
    }

    /// Writes `line` to the output target of the command that this call handles,
    /// or to its error target where `error` says so.
    pub(crate) fn write_redirected(&self, error: bool, line: &[u8]) -> Written {
        let mut cx = self.callback();
        match cx.host.surface() {
            Some(surface) => surface.write_redirected(error, line),
            None => Written::Kept,
        }
    }

    /// Reads the next line of the input of the command that this call handles,
    /// or where `rest` says so every line left.
    pub(crate) fn read_redirected(&self, rest: bool) -> Taken {
        let mut cx = self.callback();
        match cx.host.surface() {
            Some(surface) => surface.read_redirected(rest),
            None => Taken::Nothing,
        }
    }

    /// The items of the array `handle` names, an empty slot omitted, or
    /// `None` for a handle this activation does not hold or an object that
    /// is not an array.
    pub fn arguments_of(&self, handle: RexxObjectPtr) -> Option<Vec<Option<ObjRef>>> {
        let array = self.resolve(handle)?;
        self.with_surface("RexxThreadInterface.SendMessage", None, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .array_items(array)
        })
    }

    /// The objects `handles` name, a null or unheld one omitted.
    pub fn objects(&self, handles: &[RexxObjectPtr]) -> Vec<Option<ObjRef>> {
        handles.iter().map(|handle| self.resolve(*handle)).collect()
    }

    /// `ForwardMessage`: each null argument the running method's own -- its
    /// receiver, its message name and its arguments -- and `scope` the class
    /// the method search starts above.
    pub fn forward_message(
        &self,
        receiver: RexxObjectPtr,
        name: Option<&[u8]>,
        scope: RexxObjectPtr,
        arguments: RexxObjectPtr,
    ) -> RexxObjectPtr {
        let receiver = if receiver.is_null() {
            let mut cx = self.callback();
            cx.host.receiver()
        } else {
            match self.resolve(receiver) {
                Some(receiver) => receiver,
                None => return std::ptr::null_mut(),
            }
        };
        let name = match name {
            Some(name) => name.to_ascii_uppercase(),
            None => self.callback().host.message_name(),
        };
        let arguments = if arguments.is_null() {
            let array = {
                let mut cx = self.callback();
                let array = cx.host.arguments();
                cx.host.register_local(array)
            };
            self.arguments_of(array)
        } else {
            self.arguments_of(arguments)
        };
        let Some(arguments) = arguments else {
            return std::ptr::null_mut();
        };
        let scope = if scope.is_null() {
            None
        } else {
            match self.resolve(scope) {
                Some(scope) => Some(scope),
                None => return std::ptr::null_mut(),
            }
        };
        self.surface_handle("MethodContextInterface.ForwardMessage", |surface| {
            surface
                .send(receiver, &name, scope, &arguments)
                .ok()
                .flatten()
        })
    }

    /// `GetArguments`: the same array however often the call asks.
    pub fn arguments(&self) -> RexxObjectPtr {
        let mut cx = self.callback();
        let array = cx.host.arguments();
        cx.host.register_local(array)
    }

    /// `GetArgument`: null for an omitted or absent argument.
    pub fn argument(&self, index: usize) -> RexxObjectPtr {
        if index == 0 {
            return std::ptr::null_mut();
        }
        let array = self.arguments();
        self.item_at(
            "MethodContextInterface.GetArgument",
            array,
            "Array",
            Argument::Number(index),
        )
    }

    /// `GetMessageName` and `GetRoutineName`: the name, at an address kept as
    /// by [`Conversion::c_string_name`].
    pub fn message_name(&self) -> CSTRING {
        let mut cx = self.callback();
        let name = cx.host.message_name();
        cx.c_string_name(&name)
    }

    /// `GetSelf`, `GetScope` and `GetSuper`.
    pub fn method_object(&self, which: MethodObject) -> RexxObjectPtr {
        let mut cx = self.callback();
        let object = match which {
            MethodObject::Receiver => cx.host.receiver(),
            MethodObject::Scope => cx.host.scope(),
            MethodObject::Super => cx.host.super_scope(),
        };
        cx.host.register_local(object)
    }

    /// [`Surface::kept_numeric`] for `frame`, `None` without one.
    pub fn kept_numeric(&self, frame: Option<u64>) -> Option<Numeric> {
        let mut cx = self.callback();
        cx.host.surface()?.kept_numeric(frame?)
    }

    /// [`Surface::kept_executable`] for `frame`, registered, `None` without
    /// one.
    pub fn kept_executable(&self, frame: Option<u64>) -> Option<RexxObjectPtr> {
        let mut cx = self.callback();
        let object = cx.host.surface()?.kept_executable(frame?)?;
        Some(cx.host.register_local(object))
    }

    /// `GetMethod` and `GetRoutine`.
    pub fn executable(&self, slot: &'static str) -> RexxObjectPtr {
        self.surface_handle(slot, |surface| surface.executable())
    }

    /// `GetCallerContext`.
    pub fn caller_context(&self) -> RexxObjectPtr {
        self.surface_handle("CallContextInterface.GetCallerContext", |surface| {
            surface.caller_context()
        })
    }

    /// `GetLocalEnvironment` and `GetGlobalEnvironment`.
    pub fn environment(&self, slot: &'static str, local: bool) -> RexxObjectPtr {
        self.surface_handle(slot, |surface| surface.environment(local))
    }

    /// `FindClass`, `FindContextClass` and the class `IsOfType` asks about;
    /// `executable` as [`Surface::find_class`] takes it.
    pub fn find_class(&self, slot: &'static str, name: &[u8], executable: bool) -> RexxObjectPtr {
        let name = name.to_ascii_uppercase();
        self.surface_handle(slot, |surface| surface.find_class(&name, executable))
    }

    /// `FindPackageClass`: the package's `FINDCLASS`, null where it answers
    /// no class.
    pub fn find_package_class(&self, package: RexxObjectPtr, name: &[u8]) -> RexxObjectPtr {
        const SLOT: &str = "RexxThreadInterface.FindPackageClass";
        let package = self.resolve(package);
        let name = name.to_ascii_uppercase();
        let found = self.send_own(
            SLOT,
            package,
            "Package",
            b"FINDCLASS",
            &[Argument::Text(&name)],
        );
        let Some(found) = found else {
            return std::ptr::null_mut();
        };
        let is_class = self
            .callback()
            .host
            .is_instance_of(found, crate::values::Class::Class);
        if is_class {
            self.register(found)
        } else {
            std::ptr::null_mut()
        }
    }

    /// `IsInstanceOf`: the object's `ISINSTANCEOF` over the class.
    pub fn is_instance_of(&self, object: RexxObjectPtr, class: RexxObjectPtr) -> bool {
        let object = self.resolve(object);
        self.truth_of(self.send_own(
            "RexxThreadInterface.IsInstanceOf",
            object,
            "Object",
            b"ISINSTANCEOF",
            &[Argument::Handle(class)],
        ))
    }

    /// `IsOfType`: whether the object is an instance of the class `name`
    /// names in this context, false where it names none.
    pub fn is_of_type(&self, object: RexxObjectPtr, name: &[u8]) -> bool {
        let class = self.find_class("RexxThreadInterface.IsOfType", name, true);
        if class.is_null() {
            return false;
        }
        self.is_instance_of(object, class)
    }

    /// `HasMethod`.
    pub fn has_method(&self, object: RexxObjectPtr, name: &[u8]) -> bool {
        let object = self.resolve(object);
        let name = name.to_ascii_uppercase();
        self.truth_of(self.send_own(
            "RexxThreadInterface.HasMethod",
            object,
            "Object",
            b"HASMETHOD",
            &[Argument::Text(&name)],
        ))
    }

    /// `IsMethod` and `IsRoutine`: an instance of `Method` or `Routine`, a
    /// subclass's included.
    pub fn is_executable(&self, object: RexxObjectPtr, id: &str) -> bool {
        let Some(object) = self.resolve(object) else {
            return false;
        };
        let slot = if id == "Method" {
            "RexxThreadInterface.IsMethod"
        } else {
            "RexxThreadInterface.IsRoutine"
        };
        let class = self.class(slot, id);
        let Some(class) = class else {
            return false;
        };
        let class = self.register(class);
        let object = self.register(object);
        self.is_instance_of(object, class)
    }

    /// `InvalidRoutine`: `Error_Incorrect_call_external` naming the routine,
    /// raised once the call returns.
    pub fn invalid_routine(&self) {
        let name = self.callback().host.message_name();
        let name = self.string_object(&name);
        self.raise_with(
            "CallContextInterface.InvalidRoutine",
            INCORRECT_CALL_EXTERNAL,
            &[name],
        );
    }

    /// `LoadPackage`.
    pub fn load_package(&self, name: &[u8]) -> RexxObjectPtr {
        self.surface_handle("RexxThreadInterface.LoadPackage", |surface| {
            surface.load_package(name)
        })
    }

    /// `LoadPackageFromData`: the package a compiled image restores to, or
    /// `source` split into lines at each line end.
    pub fn load_package_from_data(&self, name: &[u8], source: &[u8]) -> RexxObjectPtr {
        let lines = source_lines(source);
        self.surface_handle(
            "RexxThreadInterface.LoadPackageFromData",
            |surface| match surface.compile_buffer(BufferKind::Package, name, source, &lines) {
                Some(restored) => restored,
                None => surface.load_package_source(name, &lines),
            },
        )
    }

    /// `LoadLibrary`.
    pub fn load_library(&self, name: &[u8]) -> bool {
        self.with_surface("RexxThreadInterface.LoadLibrary", false, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .load_library(name)
        })
    }

    /// `GetPackageRoutines` and its neighbours: what the package answers
    /// `name`, or `GetRoutinePackage` and `GetMethodPackage`: what the routine
    /// or method answers `PACKAGE`. `id` names the built-in class of the
    /// object, whose own method answers, as `Activation::send_own` runs it.
    pub fn package_answer(
        &self,
        slot: &'static str,
        package: RexxObjectPtr,
        id: &'static str,
        name: &[u8],
    ) -> RexxObjectPtr {
        let package = self.resolve(package);
        self.handle_of(self.send_own(slot, package, id, name, &[]))
    }

    /// `CallRoutine`: the routine run with the array's items, or with none
    /// for a null array.
    pub fn call_routine(&self, routine: RexxObjectPtr, arguments: RexxObjectPtr) -> RexxObjectPtr {
        const SLOT: &str = "RexxThreadInterface.CallRoutine";
        let Some(routine) = self.resolve(routine) else {
            return std::ptr::null_mut();
        };
        let arguments = match arguments.is_null() {
            true => None,
            false => match self.resolve(arguments) {
                Some(arguments) => Some(arguments),
                None => return std::ptr::null_mut(),
            },
        };
        self.surface_handle(SLOT, |surface| surface.call_routine(routine, arguments))
    }

    /// `CallProgram`.
    pub fn call_program(&self, name: &[u8], arguments: RexxObjectPtr) -> RexxObjectPtr {
        let arguments = if arguments.is_null() {
            Vec::new()
        } else {
            match self.arguments_of(arguments) {
                Some(arguments) => arguments,
                None => return std::ptr::null_mut(),
            }
        };
        self.surface_handle("RexxThreadInterface.CallProgram", |surface| {
            surface.call_program(name, &arguments)
        })
    }

    /// `NewMethod` and `NewRoutine`: the class's `NEW` over `source` split
    /// into lines at each line end, as the interpreter reads a buffer.
    pub fn new_executable(
        &self,
        slot: &'static str,
        id: &str,
        name: &[u8],
        source: &[u8],
    ) -> RexxObjectPtr {
        let lines = source_lines(source);
        let kind = match id {
            "Routine" => BufferKind::Routine,
            _ => BufferKind::Method,
        };
        let mut compiled = false;
        let handle = self.surface_handle(slot, |surface| {
            let answer = surface.compile_buffer(kind, name, source, &lines)?;
            compiled = true;
            answer
        });
        if compiled {
            return handle;
        }
        let handles: Vec<RexxObjectPtr> =
            lines.iter().map(|line| self.string_object(line)).collect();
        let array = self.array_of(slot, &handles);
        let class = self.class(slot, id);
        self.send_for_handle(
            slot,
            class,
            b"NEW",
            &[Argument::Text(name), Argument::Handle(array)],
        )
    }

    /// `RequestGlobalReference`, the same handle answered.
    pub fn global_reference(&self, slot: &'static str, handle: RexxObjectPtr) -> RexxObjectPtr {
        let Some(object) = self.resolve(handle) else {
            return std::ptr::null_mut();
        };
        self.with_surface(slot, std::ptr::null_mut(), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .global_reference(object);
            handle
        })
    }

    /// `ReleaseGlobalReference`: drops one hold; once each request is
    /// released the handle no longer holds its object, and answers until a
    /// collection takes it.
    pub fn release_global_reference(&self, handle: RexxObjectPtr) {
        self.with_surface("RexxThreadInterface.ReleaseGlobalReference", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .release_global_reference(handle);
        });
    }

    /// `ReleaseLocalReference`: the handle no longer roots its object, and
    /// answers until a collection takes it. Where the call's string pool
    /// outlives the call ([`Activation::keep_pool`]), the copies and the
    /// writable area made for the object are dropped with it.
    pub fn release_local_reference(&self, handle: RexxObjectPtr) {
        let mut cx = self.callback();
        // An attached thread's pool lasts until it detaches, so what its
        // released strings left there would otherwise pile up, and a later
        // object at the same reference would find them. An ordinary call's
        // pool ends with the call, and an address the extension read stays
        // valid until then.
        if self.pool_kept()
            && let Some(object) = cx.host.resolve(handle)
        {
            cx.strings.forget(object);
        }
        cx.host.release_local(handle);
    }

    /// `AllocateObjectMemory`.
    pub fn allocate_object_memory(&self, size: usize) -> POINTER {
        self.with_surface(
            "MethodContextInterface.AllocateObjectMemory",
            std::ptr::null_mut(),
            |cx| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .allocate_object_memory(size)
                    .unwrap_or(std::ptr::null_mut())
            },
        )
    }

    /// `FreeObjectMemory`.
    pub fn free_object_memory(&self, pointer: POINTER) {
        self.with_surface("MethodContextInterface.FreeObjectMemory", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .free_object_memory(pointer);
        });
    }

    /// `ReallocateObjectMemory`.
    pub fn reallocate_object_memory(&self, pointer: POINTER, size: usize) -> POINTER {
        self.with_surface(
            "MethodContextInterface.ReallocateObjectMemory",
            std::ptr::null_mut(),
            |cx| {
                cx.host
                    .surface()
                    .expect("checked by with_surface")
                    .reallocate_object_memory(pointer, size)
                    .unwrap_or(std::ptr::null_mut())
            },
        )
    }

    /// `RegisterLibrary`.
    pub fn register_library(
        &self,
        name: &[u8],
        library: Result<Option<crate::load::Library>, crate::load::Refused>,
    ) -> bool {
        self.with_surface("RexxThreadInterface.RegisterLibrary", false, |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .register_library(name, library)
        })
    }

    /// `AddCommandEnvironment`.
    pub fn add_command_environment(&self, name: &[u8], handler: crate::load::CommandHandler) {
        self.with_surface("RexxInstanceInterface.AddCommandEnvironment", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .add_command_handler(name, handler);
        });
    }

    /// `StackCommandEnvironment`.
    pub fn stack_command_environment(&self, name: &[u8], handler: crate::load::CommandHandler) {
        self.with_surface("RexxInstanceInterface.StackCommandEnvironment", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .stack_command_handler(name, handler);
        });
    }

    /// `HaltThread` and, `all`, `Halt`.
    pub fn halt(&self, all: bool) {
        self.with_surface("RexxThreadInterface.HaltThread", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .halt(all);
        });
    }

    /// `SetThreadTrace` and, `all`, `SetTrace`.
    pub fn set_trace(&self, all: bool, on: bool) {
        self.with_surface("RexxThreadInterface.SetThreadTrace", (), |cx| {
            cx.host
                .surface()
                .expect("checked by with_surface")
                .set_trace(all, on);
        });
    }

    /// `RaiseConditionObject` and, `thrown`, `ThrowObject`: a null or unknown
    /// handle is 93.911, one naming no directory 93.948, as the stub reports
    /// them.
    pub fn raise_condition_object(&self, handle: RexxObjectPtr, thrown: bool) {
        let slot = match thrown {
            true => "RexxThreadInterface.ThrowObject",
            false => "RexxThreadInterface.RaiseConditionObject",
        };
        let condition = self.resolve(handle);
        self.with_surface(slot, (), |cx| {
            let argument = substitutions;
            // `Error_Incorrect_method_null` and `Error_Incorrect_method_noclass`,
            // naming argument 1 (and the Directory class).
            let Some(condition) = condition else {
                let substitutions = argument(cx, &[b"1"]);
                let surface = cx.host.surface().expect("checked by with_surface");
                surface.raise_exception(93_911, Some(substitutions));
                return;
            };
            let surface = cx.host.surface().expect("checked by with_surface");
            if !surface.raise_condition_object(condition, thrown) {
                let substitutions = argument(cx, &[b"1", b"Directory"]);
                let surface = cx.host.surface().expect("checked by with_surface");
                surface.raise_exception(93_948, Some(substitutions));
            }
        });
    }

    /// `ObjectToValue`: `handle` converted as `declared` asks, or `None`
    /// where it does not convert, with any condition the conversion raised
    /// forgotten.
    pub fn object_to_value(&self, handle: RexxObjectPtr, declared: u16) -> Option<Value> {
        let object = self.resolve(handle)?;
        // The switch is on the word as the extension wrote it, so an optional
        // bit, a special row and an unknown code all fall through to its
        // default.
        if is_optional(declared)
            || declared == ARGUMENT_TERMINATOR
            || values::source(declared) != Some(Source::Argument)
        {
            return None;
        }
        self.with_surface(
            "RexxThreadInterface.ObjectToValue",
            None,
            |cx| match values::to_native(cx, declared, Some(object), 1) {
                Ok(converted) => Some(converted.value),
                Err(_) => {
                    cx.host
                        .surface()
                        .expect("checked by with_surface")
                        .clear_condition();
                    None
                }
            },
        )
    }
}

/// `major.minor` as `major * 1000 + minor`, zero where it is not one.
fn message_number(text: &[u8]) -> isize {
    let text = std::str::from_utf8(text).unwrap_or_default();
    let (major, minor) = text.split_once('.').unwrap_or((text, "0"));
    match (major.parse::<isize>(), minor.parse::<isize>()) {
        (Ok(major), Ok(minor)) if (1..100).contains(&major) && (0..1000).contains(&minor) => {
            major * 1000 + minor
        }
        _ => 0,
    }
}

/// One argument of a message a callback sends on the extension's behalf.
#[derive(Clone, Copy, Debug)]
pub enum Argument<'a> {
    /// An object the extension passed, a null handle an omitted argument.
    Handle(RexxObjectPtr),
    /// A string made from the extension's bytes.
    Text(&'a [u8]),
    /// A whole number.
    Number(usize),
}

/// Which of the running method's objects [`Activation::method_object`]
/// answers.
#[derive(Clone, Copy, Debug)]
pub enum MethodObject {
    Receiver,
    Scope,
    Super,
}

/// Which executable a native caller's buffer is compiled into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BufferKind {
    /// `NewMethod`.
    Method,
    /// `NewRoutine`.
    Routine,
    /// `LoadPackageFromData`.
    Package,
}

/// Program text as the lines the interpreter reads out of a buffer: split at
/// each line feed, a carriage return before one dropped, and no empty line
/// after a final line end.
fn source_lines(source: &[u8]) -> Vec<Vec<u8>> {
    let mut lines: Vec<Vec<u8>> = source
        .split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line).to_vec())
        .collect();
    if source.ends_with(b"\n") {
        lines.pop();
    }
    lines
}

/// Raises 98.901 for `object`, which is not of the class that the member called
/// works on.
fn raise_wrong_object(surface: &mut dyn Surface, object: ObjRef) {
    let substitutions = surface.new_array(&[Some(object)]);
    surface.raise_exception(WRONG_OBJECT, Some(substitutions));
}

/// Runs `serve` with the caller of the host frame `outer` as the activation
/// the context-variable members reach, or as it stands where `outer` is
/// `None` or already that activation.
fn in_caller<R>(
    surface: &mut dyn Surface,
    outer: Option<u64>,
    serve: impl FnOnce(&mut dyn Surface) -> R,
) -> R {
    let Some(frame) = outer else {
        return serve(surface);
    };
    let (mut serve, mut answer) = (Some(serve), None);
    surface.in_caller(frame, &mut |surface| {
        answer = serve.take().map(|serve| serve(surface));
    });
    answer.expect("in_caller runs its closure once")
}

/// Raises 93.911 naming the argument at `position`: a handle the call does
/// not hold.
fn unknown_handle(cx: &mut Conversion<'_>, position: &[u8]) {
    let substitutions = substitutions(cx, &[position]);
    let surface = cx.host.surface().expect("checked by with_surface");
    surface.raise_exception(93_911, Some(substitutions));
}

/// An array of `texts` as strings, the substitutions of an error a member
/// raises, each held by the running call while the array is made.
fn substitutions(cx: &mut Conversion<'_>, texts: &[&[u8]]) -> ObjRef {
    let items: Vec<Option<ObjRef>> = texts
        .iter()
        .map(|text| {
            let string = cx.host.new_string(text);
            cx.host.register_local(string);
            Some(string)
        })
        .collect();
    let surface = cx.host.surface().expect("checked by with_surface");
    surface.new_array(&items)
}

#![allow(unsafe_code)]

//! The inbound FFI boundary: caller-supplied pointers into validated handles.

use std::cell::Cell;
use std::ffi::CStr;
use std::marker::PhantomData;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::AtomicPtr;

use crate::layout::{
    CSTRING, CallContextInterface, ExitContextInterface, IORedirectorInterface,
    MethodContextInterface, Owned, POINTER, REXXPFN, RexxArrayObject, RexxBufferObject,
    RexxBufferStringObject, RexxCallContext_, RexxCondition, RexxDirectoryObject, RexxExitContext_,
    RexxIORedirectorContext_, RexxInstance_, RexxInstanceInterface, RexxMethodContext_,
    RexxMutableBufferObject, RexxObjectPtr, RexxPackageEntry, RexxPointerObject, RexxStringObject,
    RexxThreadContext_, RexxThreadInterface, ValueDescriptor, logical_t, stringsize_t,
    wholenumber_t,
};
use crate::redirect::Redirector;
use crate::values::{Activation, Baton, Converted, Host, MAX_WHOLENUMBER, Need, Repr, Value};
use correxxt_cast::CastFrom;
use correxxt_forks::{Mutex, OnceLock, Order};

/// The state that owns the context `context` addresses.
///
/// `context` must be the public struct at the head of an [`Owned`] we handed
/// out, which is how the owning activation is recovered.
///
/// # Safety
/// `context` is a pointer to a live `Owned<C, T>` cast to its `context`
/// field, derived from the whole wrapper rather than from that field, so that
/// its provenance covers `owner`. Nothing about the pointer witnesses that:
/// an extension holds it as an opaque address and can hand back any value at
/// all, so the guarantee is the interpreter's, which mints every context it
/// hands out ([`Contexts::method`], [`ThreadContext::new`]) and never hands out
/// one it did not build.
pub unsafe fn owner_of<C, T>(context: *mut C) -> *mut T {
    let owned = context.cast::<Owned<C, T>>();
    // SAFETY: the caller guarantees `owned` was derived from a live
    // `Owned<C, T>` as a whole, so its provenance covers the `owner` field,
    // and `context` is first by value, so the cast is the identity on the
    // address.
    unsafe { (*owned).owner }
}

/// The value `descriptor` carries, read as the union member `repr` names.
///
/// Safe code can build a descriptor whose written member is narrower than
/// the one `repr` names, which is why the read is `unsafe` to ask for:
///
/// ```compile_fail,E0133
/// # use correxxt_api::ffi::value_of;
/// # use correxxt_api::layout::{ValueDescriptor, ValueUnion};
/// # use correxxt_api::values::Repr;
/// let narrow = ValueDescriptor {
///     value: ValueUnion { value_float: 1.5 },
///     r#type: 0,
///     flags: 0,
/// };
/// let read = value_of(&narrow, Repr::Double);
/// ```
///
/// # Safety
/// Every byte of the member `repr` names is initialised: `descriptor`'s word
/// was written in full, as every union [`crate::values::descriptor`] builds is,
/// or that member itself was written.
pub unsafe fn value_of(descriptor: &ValueDescriptor, repr: Repr) -> Value {
    // SAFETY: the caller guarantees the member's bytes are initialised, and
    // every member is an integer, a float or a pointer, for which any
    // initialised bytes are a valid value.
    unsafe {
        match repr {
            Repr::Object => Value::Object(descriptor.value.value_RexxObjectPtr),
            Repr::CString => Value::CString(descriptor.value.value_CSTRING),
            Repr::Pointer => Value::Pointer(descriptor.value.value_POINTER),
            Repr::Int => Value::Int(descriptor.value.value_int),
            Repr::Int8 => Value::Int8(descriptor.value.value_int8_t),
            Repr::Int16 => Value::Int16(descriptor.value.value_int16_t),
            Repr::Int32 => Value::Int32(descriptor.value.value_int32_t),
            Repr::Int64 => Value::Int64(descriptor.value.value_int64_t),
            Repr::Uint8 => Value::Uint8(descriptor.value.value_uint8_t),
            Repr::Uint16 => Value::Uint16(descriptor.value.value_uint16_t),
            Repr::Uint32 => Value::Uint32(descriptor.value.value_uint32_t),
            Repr::Uint64 => Value::Uint64(descriptor.value.value_uint64_t),
            Repr::Isize => Value::Isize(descriptor.value.value_wholenumber_t),
            Repr::Usize => Value::Usize(descriptor.value.value_stringsize_t),
            Repr::Double => Value::Double(descriptor.value.value_double),
            Repr::Float => Value::Float(descriptor.value.value_float),
        }
    }
}

// SAFETY: a descriptor is one word and two integers, and no member owns or
// borrows anything. A pointer member is an address: reading through it is
// `unsafe` at its own site, and a handle names an object only through the
// locals of the call that minted it, so sending the word sends no access.
unsafe impl Send for ValueDescriptor {}

// SAFETY: as for `ValueDescriptor`: a `Value` is one member of that word.
unsafe impl Send for Value {}

/// How a native call's conversions reach the host: its address, from which
/// each access derives a fresh `&mut`, and for a call that runs with the
/// baton released the baton, which a
/// thread holds while it reaches the host.
pub struct HostRef<'a> {
    host: NonNull<dyn Host + 'a>,
    baton: Option<&'a dyn Baton>,
    /// The borrow `host` was taken from, held for `'a`.
    lent: PhantomData<&'a mut (dyn Host + 'a)>,
}

impl<'a> HostRef<'a> {
    /// The host, for a call that holds the baton throughout.
    pub fn lent(host: &'a mut (dyn Host + 'a)) -> HostRef<'a> {
        HostRef {
            host: NonNull::from(host),
            baton: None,
            lent: PhantomData,
        }
    }

    /// The host, for a call that runs with `baton` released.
    pub fn guarded(host: &'a mut (dyn Host + 'a), baton: &'a dyn Baton) -> HostRef<'a> {
        HostRef {
            host: NonNull::from(host),
            baton: Some(baton),
            lent: PhantomData,
        }
    }

    /// The host lent with `baton`, for a call whose thread holds the baton
    /// only by lends; each lend's host replaces the last
    /// (`HostRef::refresh`).
    ///
    /// # Panics
    /// If `baton` was lent no host.
    pub fn through(baton: &'a dyn Baton) -> HostRef<'a> {
        HostRef {
            host: baton.host().expect("a baton lent with a host"),
            baton: Some(baton),
            lent: PhantomData,
        }
    }

    /// The baton a guarded host is reached under.
    #[inline(always)]
    pub fn baton(&self) -> Option<&'a dyn Baton> {
        self.baton
    }

    /// Takes the host lent with the baton this thread now holds, where it was
    /// lent one: the address the lender derived from its own borrow.
    pub(crate) fn refresh(&mut self) {
        if let Some(host) = self.baton.and_then(Baton::host) {
            self.host = host;
        }
    }
}

impl<'a, H: Host + 'a> From<&'a mut H> for HostRef<'a> {
    fn from(host: &'a mut H) -> HostRef<'a> {
        HostRef::lent(host)
    }
}

impl<'a> From<&'a mut (dyn Host + 'a)> for HostRef<'a> {
    fn from(host: &'a mut (dyn Host + 'a)) -> HostRef<'a> {
        HostRef::lent(host)
    }
}

impl<'a> std::ops::Deref for HostRef<'a> {
    type Target = dyn Host + 'a;

    /// # Panics
    /// In a debug build, for a guarded host on a thread not holding its baton.
    #[inline(always)]
    fn deref(&self) -> &(dyn Host + 'a) {
        debug_assert!(
            self.baton.is_none_or(|baton| baton.held_here()),
            "a callback reached the host without the baton"
        );
        // SAFETY: `host` came from a `&'a mut` this value keeps borrowed for
        // `'a`, so nothing else reaches the host meanwhile, and the answer
        // borrows `self`, so no `&mut` from `deref_mut` is live beside it.
        unsafe { self.host.as_ref() }
    }
}

impl<'a> std::ops::DerefMut for HostRef<'a> {
    /// # Panics
    /// As `HostRef::deref`.
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut (dyn Host + 'a) {
        debug_assert!(
            self.baton.is_none_or(|baton| baton.held_here()),
            "a callback reached the host without the baton"
        );
        // SAFETY: as `deref`, and the answer borrows `self` uniquely, so no
        // two derived borrows are live at once.
        unsafe { self.host.as_mut() }
    }
}

/// The method-context table an extension is handed.
/// A plain initializer nothing patches, so it lives at one address for the
/// process; the members this crate has not written still refuse loudly.
/// A member trusts the context it is handed, so calling one is `unsafe`:
/// ```compile_fail,E0133
/// # use correxxt_api::ffi::METHOD_CONTEXT;
/// # use correxxt_api::layout::RexxMethodContext_;
/// let mut bare = RexxMethodContext_ {
///     threadContext: std::ptr::null_mut(),
///     functions: std::ptr::null_mut(),
///     arguments: std::ptr::null_mut(),
/// };
/// (METHOD_CONTEXT.SetObjectVariable)(&raw mut bare, c"X".as_ptr(), std::ptr::null_mut());
/// ```
pub static METHOD_CONTEXT: MethodContextInterface = {
    let mut table = MethodContextInterface::REFUSING;
    table.ThrowException0 = throw_exception0::<RexxMethodContext_>;
    table.ThrowException1 = throw_exception1::<RexxMethodContext_>;
    table.ThrowException2 = throw_exception2::<RexxMethodContext_>;
    table.ThrowException = throw_exception::<RexxMethodContext_>;
    table.ThrowCondition = throw_condition::<RexxMethodContext_>;
    table.Throw = throw::<RexxMethodContext_>;
    table.SetObjectVariable = set_object_variable;
    table.DropObjectVariable = drop_object_variable;
    table.GetCSelf = get_cself;
    table.GetObjectVariable = variables::get_object_variable;
    table.GetObjectVariableReference = variables::get_object_variable_reference;
    table.SetGuardOn = variables::set_guard_on;
    table.SetGuardOff = variables::set_guard_off;
    table.SetGuardOnWhenUpdated = variables::set_guard_on_when_updated;
    table.SetGuardOffWhenUpdated = variables::set_guard_off_when_updated;
    table.GetArguments = messages::method_arguments;
    table.GetArgument = messages::method_argument;
    table.GetMessageName = messages::message_name;
    table.GetMethod = messages::current_method;
    table.GetSelf = messages::get_self;
    table.GetSuper = messages::get_super;
    table.GetScope = messages::get_scope;
    table.ForwardMessage = messages::forward_message;
    table.FindContextClass = messages::method_find_context_class;
    table.AllocateObjectMemory = allocate_object_memory;
    table.FreeObjectMemory = free_object_memory;
    table.ReallocateObjectMemory = reallocate_object_memory;
    table
};

/// The call-context table a routine's stub is handed,
/// at one address for the process
/// as [`METHOD_CONTEXT`] is.
pub static CALL_CONTEXT: CallContextInterface = {
    let mut table = CallContextInterface::REFUSING;
    table.ThrowException0 = throw_exception0::<RexxCallContext_>;
    table.ThrowException1 = throw_exception1::<RexxCallContext_>;
    table.ThrowException2 = throw_exception2::<RexxCallContext_>;
    table.ThrowException = throw_exception::<RexxCallContext_>;
    table.ThrowCondition = throw_condition::<RexxCallContext_>;
    table.Throw = throw::<RexxCallContext_>;
    table.GetContextDigits = get_context_digits;
    table.GetContextFuzz = get_context_fuzz;
    table.GetContextForm = get_context_form;
    table.GetContextVariable = variables::get_context_variable::<RexxCallContext_>;
    table.SetContextVariable = variables::set_context_variable::<RexxCallContext_>;
    table.DropContextVariable = variables::drop_context_variable::<RexxCallContext_>;
    table.GetAllContextVariables = variables::get_all_context_variables::<RexxCallContext_>;
    table.ResolveStemVariable = variables::resolve_stem_variable;
    table.GetContextVariableReference =
        variables::get_context_variable_reference::<RexxCallContext_>;
    table.GetArguments = messages::call_arguments;
    table.GetArgument = messages::call_argument;
    table.GetRoutineName = messages::routine_name;
    table.GetRoutine = messages::current_routine;
    table.GetCallerContext = messages::caller_context::<RexxCallContext_>;
    table.FindContextClass = messages::call_find_context_class;
    table.InvalidRoutine = messages::invalid_routine;
    table
};

/// The exit-context table a command handler is handed,
/// at one address for the process
/// as [`METHOD_CONTEXT`] is. Its variable members reach the activation that
/// issued the command, as a call context's reach its caller.
pub static EXIT_CONTEXT: ExitContextInterface = {
    let mut table = ExitContextInterface::REFUSING;
    table.SetContextVariable = variables::set_context_variable::<RexxExitContext_>;
    table.GetContextVariable = variables::get_context_variable::<RexxExitContext_>;
    table.DropContextVariable = variables::drop_context_variable::<RexxExitContext_>;
    table.GetAllContextVariables = variables::get_all_context_variables::<RexxExitContext_>;
    table.GetCallerContext = messages::caller_context::<RexxExitContext_>;
    table.GetContextVariableReference =
        variables::get_context_variable_reference::<RexxExitContext_>;
    table.ThrowException0 = throw_exception0::<RexxExitContext_>;
    table.ThrowException1 = throw_exception1::<RexxExitContext_>;
    table.ThrowException2 = throw_exception2::<RexxExitContext_>;
    table.ThrowException = throw_exception::<RexxExitContext_>;
    table.ThrowCondition = throw_condition::<RexxExitContext_>;
    table.Throw = throw::<RexxExitContext_>;
    table
};

/// The I/O-redirector table a redirecting command handler is handed,
/// at one address for the
/// process as [`METHOD_CONTEXT`] is.
pub static IO_REDIRECTOR: IORedirectorInterface = {
    let mut table = IORedirectorInterface::REFUSING;
    table.ReadInput = redirector::read_input;
    table.ReadInputBuffer = redirector::read_input_buffer;
    table.WriteOutput = redirector::write_output;
    table.WriteError = redirector::write_error;
    table.WriteOutputBuffer = redirector::write_output_buffer;
    table.WriteErrorBuffer = redirector::write_error_buffer;
    table.IsInputRedirected = redirector::is_input_redirected;
    table.IsOutputRedirected = redirector::is_output_redirected;
    table.IsErrorRedirected = redirector::is_error_redirected;
    table.AreOutputAndErrorSameTarget = redirector::are_output_and_error_same_target;
    table.IsRedirectionRequested = redirector::is_redirection_requested;
    table
};

/// The instance table a thread context's `instance` addresses,
/// at one address for the
/// process as [`METHOD_CONTEXT`] is.
pub static INSTANCE: RexxInstanceInterface = {
    let mut table = RexxInstanceInterface::REFUSING;
    table.InterpreterVersion = interpreter_version;
    table.LanguageLevel = language_level;
    table.AttachThread = attach_thread;
    table.AddCommandEnvironment = add_command_environment;
    table.StackCommandEnvironment = stack_command_environment;
    table.Terminate = terminate;
    table.Halt = halt;
    table.SetTrace = set_trace;
    table
};

/// The thread table a [`ThreadTable`] starts from,
/// its data members null until
/// the first [`ThreadContext::enter`] writes them.
pub const THREAD: RexxThreadInterface = {
    let mut table = RexxThreadInterface::REFUSING;
    table.WholeNumberToObject = whole_number_to_object;
    table.StringData = string_data;
    table.StringLength = string_length;
    table.NewPointer = new_pointer;
    table.DoubleToObjectWithPrecision = double_to_object_with_precision;
    table.RaiseException0 = raise_exception0;
    table.UintptrToObject = uintptr_to_object;
    table.IntptrToObject = intptr_to_object;
    table.StringSizeToObject = string_size_to_object;
    table.Int64ToObject = int64_to_object;
    table.UnsignedInt64ToObject = unsigned_int64_to_object;
    table.Int32ToObject = int32_to_object;
    table.UnsignedInt32ToObject = unsigned_int32_to_object;
    table.ObjectToWholeNumber = object_to_whole_number;
    table.ObjectToStringSize = object_to_string_size;
    table.ObjectToInt64 = object_to_int64;
    table.ObjectToUnsignedInt64 = object_to_unsigned_int64;
    table.ObjectToInt32 = object_to_int32;
    table.ObjectToUnsignedInt32 = object_to_unsigned_int32;
    table.ObjectToUintptr = object_to_uintptr;
    table.ObjectToIntptr = object_to_intptr;
    table.ObjectToLogical = object_to_logical;
    table.LogicalToObject = logical_to_object;
    table.DoubleToObject = double_to_object;
    table.ObjectToDouble = object_to_double;
    table.NewString = new_string;
    table.NewStringFromAsciiz = new_string_from_asciiz;
    table.ValueToObject = value_to_object;
    table.ValuesToObject = values_to_object;
    table.ObjectToValue = object_to_value;
    table.RaiseException1 = raise_exception1;
    table.RaiseException2 = raise_exception2;
    table.RaiseException = raise_exception;
    table.RaiseCondition = raise_condition;
    table.CheckCondition = check_condition;
    table.ClearCondition = clear_condition;
    table.GetConditionInfo = get_condition_info;
    table.DisplayCondition = display_condition;
    table.DecodeConditionInfo = decode_condition_info;
    table.ObjectToString = object_to_string;
    table.ObjectToStringValue = object_to_string_value;
    table.StringGet = string_get;
    table.StringUpper = string_upper;
    table.StringLower = string_lower;
    table.IsString = is_string;
    table.NewBufferString = new_buffer_string;
    table.BufferStringLength = buffer_string_length;
    table.BufferStringData = buffer_string_data;
    table.FinishBufferString = finish_buffer_string;
    table.NewBuffer = new_buffer;
    table.BufferData = buffer_data;
    table.BufferLength = buffer_length;
    table.IsBuffer = is_buffer;
    table.PointerValue = pointer_value;
    table.IsPointer = is_pointer;
    table.NewMutableBuffer = new_mutable_buffer;
    table.MutableBufferData = mutable_buffer_data;
    table.MutableBufferLength = mutable_buffer_length;
    table.MutableBufferCapacity = mutable_buffer_capacity;
    table.SetMutableBufferLength = set_mutable_buffer_length;
    table.SetMutableBufferCapacity = set_mutable_buffer_capacity;
    table.IsMutableBuffer = is_mutable_buffer;
    table.ObjectToCSelf = object_to_cself;
    table.ObjectToCSelfScoped = object_to_cself_scoped;
    table.DirectoryPut = collections::directory_put;
    table.DirectoryAt = collections::directory_at;
    table.DirectoryRemove = collections::directory_remove;
    table.NewDirectory = collections::new_directory;
    table.IsDirectory = collections::is_directory;
    table.StringTablePut = collections::string_table_put;
    table.StringTableAt = collections::string_table_at;
    table.StringTableRemove = collections::string_table_remove;
    table.NewStringTable = collections::new_string_table;
    table.IsStringTable = collections::is_string_table;
    table.ArrayAt = collections::array_at;
    table.ArrayPut = collections::array_put;
    table.ArrayAppend = collections::array_append;
    table.ArrayAppendString = collections::array_append_string;
    table.ArraySize = collections::array_size;
    table.ArrayItems = collections::array_items;
    table.ArrayDimension = collections::array_dimension;
    table.NewArray = collections::new_array;
    table.ArrayOfOne = collections::array_of_one;
    table.ArrayOfTwo = collections::array_of_two;
    table.ArrayOfThree = collections::array_of_three;
    table.ArrayOfFour = collections::array_of_four;
    table.IsArray = collections::is_array;
    table.SupplierItem = collections::supplier_item;
    table.SupplierIndex = collections::supplier_index;
    table.SupplierAvailable = collections::supplier_available;
    table.SupplierNext = collections::supplier_next;
    table.NewSupplier = collections::new_supplier;
    table.NewStem = collections::new_stem;
    table.SetStemElement = collections::set_stem_element;
    table.GetStemElement = collections::get_stem_element;
    table.DropStemElement = collections::drop_stem_element;
    table.SetStemArrayElement = collections::set_stem_array_element;
    table.GetStemArrayElement = collections::get_stem_array_element;
    table.DropStemArrayElement = collections::drop_stem_array_element;
    table.GetAllStemElements = collections::get_all_stem_elements;
    table.GetStemValue = collections::get_stem_value;
    table.IsStem = collections::is_stem;
    table.VariableReferenceName = variables::variable_reference_name;
    table.VariableReferenceValue = variables::variable_reference_value;
    table.SetVariableReferenceValue = variables::set_variable_reference_value;
    table.IsVariableReference = variables::is_variable_reference;
    table.SendMessage = messages::send_message;
    table.SendMessage0 = messages::send_message0;
    table.SendMessage1 = messages::send_message1;
    table.SendMessage2 = messages::send_message2;
    table.SendMessageScoped = messages::send_message_scoped;
    table.GetLocalEnvironment = messages::get_local_environment;
    table.GetGlobalEnvironment = messages::get_global_environment;
    table.IsInstanceOf = messages::is_instance_of;
    table.IsOfType = messages::is_of_type;
    table.HasMethod = messages::has_method;
    table.FindClass = messages::find_class;
    table.FindPackageClass = messages::find_package_class;
    table.IsMethod = messages::is_method;
    table.IsRoutine = messages::is_routine;
    table.LoadPackage = packages::load_package;
    table.LoadPackageFromData = packages::load_package_from_data;
    table.LoadLibrary = packages::load_library;
    table.GetPackageRoutines = packages::package_routines;
    table.GetPackagePublicRoutines = packages::package_public_routines;
    table.GetPackageClasses = packages::package_classes;
    table.GetPackagePublicClasses = packages::package_public_classes;
    table.GetPackageMethods = packages::package_methods;
    table.GetRoutinePackage = packages::routine_package;
    table.GetMethodPackage = packages::method_package;
    table.CallRoutine = packages::call_routine;
    table.CallProgram = packages::call_program;
    table.NewMethod = packages::new_method;
    table.NewRoutine = packages::new_routine;
    table.RequestGlobalReference = request_global_reference;
    table.ReleaseGlobalReference = release_global_reference;
    table.ReleaseLocalReference = release_local_reference;
    table.RegisterLibrary = register_library;
    table.GetInterpreterInstance = get_interpreter_instance;
    table.DetachThread = detach_thread;
    table.HaltThread = halt_thread;
    table.SetThreadTrace = set_thread_trace;
    table.RaiseConditionObject = raise_condition_object;
    table.ThrowObject = throw_object;
    table
};

/// The method context a stub is handed: a pointer to the public struct at the
/// head of an `Owned` wrapper, derived from the whole wrapper, and borrowed
/// from that wrapper for as long as it is used.
pub struct MethodContext<'a> {
    pointer: *mut RexxMethodContext_,
    wrapper: PhantomData<&'a mut RexxMethodContext_>,
}

impl MethodContext<'_> {
    /// The address the stub is handed.
    pub(crate) fn as_ptr(&self) -> *mut RexxMethodContext_ {
        self.pointer
    }

    /// A context over a struct no `Contexts` built, for a test whose tables
    /// never recover an owner.
    #[cfg(test)]
    pub(crate) fn bare(context: &mut RexxMethodContext_) -> MethodContext<'_> {
        MethodContext {
            pointer: &raw mut *context,
            wrapper: PhantomData,
        }
    }
}

/// The call context a routine's stub is handed, shaped as [`MethodContext`].
pub struct CallContext<'a> {
    pointer: *mut RexxCallContext_,
    wrapper: PhantomData<&'a mut RexxCallContext_>,
}

impl CallContext<'_> {
    /// The address the stub is handed.
    pub(crate) fn as_ptr(&self) -> *mut RexxCallContext_ {
        self.pointer
    }

    /// A context over a struct no `Contexts` built, for a test whose tables
    /// never recover an owner.
    #[cfg(test)]
    pub(crate) fn bare(context: &mut RexxCallContext_) -> CallContext<'_> {
        CallContext {
            pointer: &raw mut *context,
            wrapper: PhantomData,
        }
    }
}

/// The exit context a command handler is handed, shaped as [`MethodContext`].
pub struct ExitContext<'a> {
    pointer: *mut RexxExitContext_,
    wrapper: PhantomData<&'a mut RexxExitContext_>,
}

impl ExitContext<'_> {
    /// The address the handler is handed.
    pub(crate) fn as_ptr(&self) -> *mut RexxExitContext_ {
        self.pointer
    }
}

/// What the I/O-redirector context of a command handler's call reaches.
pub(crate) struct Redirection<'a> {
    /// The command's streams.
    pub(crate) redirector: &'a Redirector,
    /// The exit context of the same call, through which a write reaches the
    /// call to hand its line to the target.
    pub(crate) exit: &'a ExitContext<'a>,
}

/// The I/O-redirector context a redirecting command handler is handed, over
/// the command's [`Redirector`], which it borrows for its lifetime.
pub struct RedirectorContext<'a> {
    owned: Owned<RexxIORedirectorContext_, Redirection<'a>>,
    redirection: PhantomData<&'a Redirection<'a>>,
}

impl<'a> RedirectorContext<'a> {
    /// The context over `redirection`.
    pub(crate) fn new(redirection: &'a Redirection<'a>) -> RedirectorContext<'a> {
        RedirectorContext {
            owned: Owned {
                context: RexxIORedirectorContext_ {
                    functions: std::ptr::from_ref(&IO_REDIRECTOR).cast_mut(),
                },
                owner: std::ptr::from_ref(redirection).cast_mut(),
            },
            redirection: PhantomData,
        }
    }

    /// The address the handler is handed, taken from the whole wrapper as
    /// [`Contexts::method`] takes its own.
    pub(crate) fn as_ptr(&mut self) -> *mut RexxIORedirectorContext_ {
        (&raw mut self.owned).cast::<RexxIORedirectorContext_>()
    }
}

/// The thread context an extension is handed, which it may keep for as long as
/// the interpreter runs: it belongs to the activity, and `RexxPackageLoader` is
/// handed it.
///
/// Its callbacks reach the innermost native call in flight, which is what
/// a thread context's callbacks do. A clone addresses the same
/// context; the allocation lives until the last clone is dropped, unless it
/// is kept ([`ThreadContext::keep`], `AttachThread`): a callback through a kept
/// one is refused once the interpreter has ended, whenever it comes.
#[derive(Clone)]
pub struct ThreadContext {
    home: Rc<Home>,
}

/// The independently owned admission state of one embedding native base.
/// Neither this token nor its pool contains an interpreter borrow or an Rc.
/// It remains safe even after the retained C context head leads nowhere.
pub struct EmbeddingRoot(std::sync::Arc<RootAdmission>);

impl EmbeddingRoot {
    /// Stops admission and waits for full callback Room teardown.
    pub fn close(&self) {
        self.0.close();
    }

    /// Releases the base's copies and conditions exactly once, after its
    /// native vacancy was reclaimed. No Room can borrow them any more.
    pub fn clear(&self) {
        self.0.clear();
    }
}

/// One thread table, which every [`ThreadContext`] built from it links: its
/// data members are one interpreter's constants. It carries the interpreter's
/// one instance, which every context linking the table links too
/// (`r[native.threads.instance]`). A clone addresses the same table; the
/// table's allocation lives until the last clone, or the last context linking
/// it, is dropped, and the instance's outlasts them (`Kept`). A thread other than the
/// interpreter's reaches the table through the instance while a clone lives
/// (`AttachThread`), so clones are shared between threads.
#[derive(Clone)]
pub struct ThreadTable {
    home: std::sync::Arc<TableHome>,
    /// The baton a callback from a thread running no native call of the
    /// interpreter's takes.
    requester: Option<Requester>,
}

/// A baton any thread may take.
pub type Requester = std::sync::Arc<dyn crate::values::Baton + Send + Sync>;

/// Owns a [`ThreadTable`]'s allocation, which extensions read through the
/// contexts linking it, and its instance, which outlasts it ([`Kept`]).
struct TableHome {
    table: NonNull<RexxThreadInterface>,
    instance: NonNull<InstanceHead>,
    /// The instance's owner, which the instance itself leads to only until the
    /// interpreter ends ([`end_head`]).
    owner: NonNull<InstanceOwner>,
}

// SAFETY: the table a `TableHome` owns is written only while its data members
// are still null. An interpreter's table gets its constants in
// `ThreadTable::requesting`, before the `TableHome` exists, so before any
// address of the table or its instance is handed out, and only a table no
// interpreter made (`ThreadTable::new`) gets them at its first
// `ThreadContext::enter`, on the thread that will hand its first context out.
// Afterwards it is only read, so threads share it as they share any value
// written before it was published. The instance it addresses is never freed,
// and its owner is only after the table. The owner is reached only through
// shared references to fields that synchronise themselves (an atomic, the
// mutexes of the pending and free lists, a `Weak` of a `Send + Sync` baton, and
// a `Weak` of this table, whose `Arc` this impl makes `Send + Sync`). Freeing the table on whichever thread
// drops the last clone is what a `Box` does on any thread.
unsafe impl Send for TableHome {}
// SAFETY: as for `Send`, nothing writes through a shared `TableHome`.
unsafe impl Sync for TableHome {}

/// What a host holds the address of as a thread context: the public struct
/// and where its state is. A kept context's is never freed, since a host may
/// call through the address at any time. Once the interpreter has ended and
/// gives the context up ([`Kept::leave_context`]), `owner` is null, which every
/// member refuses ([`innermost_of`]), and then the table is [`ENDED`].
type ContextHead = Owned<RexxThreadContext_, Innermost>;

/// What a host holds the address of as an interpreter's instance, never freed
/// either ([`ContextHead`]). `owner` is null once the interpreter has ended
/// ([`owner_of_instance`]).
type InstanceHead = Owned<RexxInstance_, InstanceOwner>;

/// The table of a context whose interpreter has ended. The interpreter's own
/// holds its constants, and goes with it.
const ENDED: &RexxThreadInterface = &THREAD;

/// Makes `head` lead nowhere, so that no call that begins from here on reaches
/// what `owner` addresses, which is freed later ([`Kept`]).
///
/// # Safety
/// `head` is a [`ContextHead`] or [`InstanceHead`] that is not freed.
unsafe fn end_head<C, T>(head: *mut Owned<C, T>) {
    // SAFETY: the caller's guarantee; the members read the field through an
    // atomic too ([`owner_in`]).
    unsafe { AtomicPtr::from_ptr(&raw mut (*head).owner) }
        .store(std::ptr::null_mut(), std::sync::atomic::Ordering::Release);
}

/// A live host-bound instance is not usable from its forked child.
#[cfg(unix)]
fn inherited_epoch(epoch: u32) -> bool {
    epoch != 0 && epoch != correxxt_forks::forks() + 1
}

/// What the instance members act through, reached from the instance pointer
/// on any thread ([`owner_of_instance`]).
struct InstanceOwner {
    /// A hosted instance's process generation plus one, or zero for a
    /// program whose native contexts may survive its own SysFork.
    #[cfg(unix)]
    epoch: std::sync::atomic::AtomicU32,
    /// The baton of the interpreter: a thread running no native call of the
    /// interpreter takes it, and `Halt` and `SetTrace` post their requests
    /// through it until it has ended ([`live_requester`]). The kept root
    /// context holds the requester, so while there is a root this upgrades,
    /// and the end is read from the requester. Once it no longer upgrades,
    /// the interpreter has ended.
    requester: Option<std::sync::Weak<dyn crate::values::Baton + Send + Sync>>,
    /// The address of the root activity's thread context
    /// ([`ThreadContext::make_root`]), null while there is none: the key an
    /// embedding knows its interpreter by, and the context a thread running no
    /// native call of the interpreter attaches to. The context it addresses
    /// is kept.
    root: AtomicPtr<RexxThreadContext_>,
    /// The table, while a clone of it lives: a thread attaching to the
    /// interpreter builds its context from it without the baton.
    table: std::sync::Weak<TableHome>,
    /// The contexts `AttachThread` built that no callback has filed as an
    /// attached activity yet ([`ThreadTable::take_pending`]).
    pending: std::sync::Mutex<Vec<Pending>>,
    /// The contexts of attached activities that have ended
    /// ([`detach_thread`]), which the next `AttachThread` takes before it
    /// builds one, so attaching and detaching over and over does not grow
    /// memory.
    free: std::sync::Mutex<Free>,
}

/// The ended attached activities' contexts of one interpreter.
#[derive(Default)]
struct Free {
    contexts: Vec<Pending>,
    /// Whether the interpreter has ended, so that no attach takes a context
    /// and one that comes free is left to [`Kept`].
    ended: bool,
}

/// What ended interpreters leave behind and is still to be freed: the state
/// of their kept contexts, and of the instances no context links any more. A
/// call on another thread may still run on either as the interpreter ends, so
/// each stays until [`Kept::MOST`] more of its kind were left behind, and a
/// context's at least until no thread is attached to it. A call that begins
/// later reaches neither, as their heads lead nowhere ([`ContextHead`],
/// [`InstanceHead`]), which stay for good.
struct Kept {
    contexts: std::collections::VecDeque<EndedContext>,
    instances: std::collections::VecDeque<EndedInstance>,
}

/// A context whose head leads nowhere, whose state only [`Kept`] frees.
struct EndedContext {
    context: Pending,
    /// Whether the head's table is [`ENDED`] too. A host's call reads that
    /// link with no atomic, so it changes only once no thread is attached to
    /// the context, whose call may come at any time.
    table_ended: bool,
}

impl EndedContext {
    /// Whether a thread is attached to the context.
    fn is_attached(&self) -> bool {
        attached_anywhere(context_of(self.context.0).addr())
    }

    /// Makes the head's table [`ENDED`] where no thread is attached.
    fn end_table(&mut self) {
        let context = context_of(self.context.0);
        if !self.table_ended && !self.is_attached() {
            self.table_ended = true;
            // SAFETY: a kept context's head is never freed. A thread that is
            // not attached and calls through it meanwhile finds one table or
            // the other.
            unsafe { AtomicPtr::from_ptr(&raw mut (*context).functions) }.store(
                std::ptr::from_ref(ENDED).cast_mut(),
                std::sync::atomic::Ordering::Release,
            );
        }
    }
}

/// The owner of an instance whose head leads nowhere, which only [`Kept`]
/// frees.
struct EndedInstance(NonNull<InstanceOwner>);

// SAFETY: as for `TableHome`, which held it.
unsafe impl Send for EndedInstance {}

static KEPT: Mutex<Kept> = Mutex::new(
    Order::Kept,
    Kept {
        contexts: std::collections::VecDeque::new(),
        instances: std::collections::VecDeque::new(),
    },
);

impl Kept {
    /// How many contexts' and how many instances' states are kept, besides
    /// the contexts a thread is attached to. An interpreter that ran native
    /// code leaves about 2 KiB.
    const MOST: usize = 256;

    /// Leaves `context`, a kept one that no [`Home`] holds and that is on no
    /// list of its instance's. No call reaches its state from here on.
    fn leave_context(context: Pending) {
        // SAFETY: a kept context's head is never freed.
        unsafe { end_head(context_of(context.0).cast::<ContextHead>()) };
        let mut left = EndedContext {
            context,
            table_ended: false,
        };
        left.end_table();
        let mut kept = KEPT.lock();
        kept.contexts.push_back(left);
        // One in and up to three out, so that contexts passed over while a
        // thread was attached to them go later.
        let mut freed = [None, None, None];
        for free in &mut freed {
            if kept.contexts.len() <= Kept::MOST {
                break;
            }
            *free = kept.contexts.pop_front();
            // One a thread was attached to until now stays as long again, as
            // a call may be reading the table as it changes.
            if let Some(mut left) = free.take_if(|left| !left.table_ended || left.is_attached()) {
                left.end_table();
                kept.contexts.push_back(left);
            }
        }
        // A context's drop may leave an instance.
        drop(kept);
        for EndedContext { context, .. } in freed.into_iter().flatten() {
            // SAFETY: the pointer came from `Box::into_raw` in
            // `Thread::allocate`. The caller gave it up and it left the list,
            // so nothing here holds it, no thread is attached to it, and no
            // call that began before the context was left still runs on it.
            drop(unsafe { Box::from_raw(context.0.as_ptr()) });
        }
    }

    /// Leaves `instance`, whose table is gone.
    fn leave_instance(instance: EndedInstance) {
        let mut kept = KEPT.lock();
        kept.instances.push_back(instance);
        if kept.instances.len() > Kept::MOST
            && let Some(EndedInstance(owner)) = kept.instances.pop_front()
        {
            // SAFETY: the pointer came from `Box::into_raw` in
            // `ThreadTable::with`. The table that held it is gone, so no
            // context's state does, its head leads nowhere, and as for a
            // context's no call still runs on it.
            drop(unsafe { Box::from_raw(owner.as_ptr()) });
        }
    }
}

/// A context `AttachThread` built, which the interpreter has not filed yet,
/// or one whose attached activity has ended, free for the next attach.
struct Pending(NonNull<Thread>);

// SAFETY: the allocation is kept, so the address stays valid for any thread
// that may still use it ([`Kept`]). A thread
// that detached holds the address of a context the free list may have handed
// to another attach, so exclusive access after reuse does not hold. What
// does hold is that such a stale caller reads only `attached`, which
// `build_attached` writes before the address is handed out and nothing
// writes after, before `reached` refuses it. The rest of the context (`call`,
// `strings`, `detaching`) is touched on the baton, as every thread reaches a
// context, or only by the thread attached to it. The
// list's mutex orders what the last thread wrote to the context before what
// the next thread that takes it reads.
unsafe impl Send for Pending {}

impl Drop for TableHome {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `Box::into_raw` in
        // `ThreadTable::new`, and only this `TableHome`, which is not
        // `Clone`, frees it.
        drop(unsafe { Box::from_raw(self.table.as_ptr()) });
        // SAFETY: the instance's head is never freed.
        unsafe { end_head(self.instance.as_ptr()) };
        Kept::leave_instance(EndedInstance(self.owner));
    }
}

/// An interpreter's own hold of its table. When it drops, the interpreter
/// has ended.
pub struct InterpreterTable(ThreadTable);

impl std::ops::Deref for InterpreterTable {
    type Target = ThreadTable;

    fn deref(&self) -> &ThreadTable {
        &self.0
    }
}

impl From<ThreadTable> for InterpreterTable {
    fn from(table: ThreadTable) -> Self {
        InterpreterTable(table)
    }
}

impl Drop for InterpreterTable {
    fn drop(&mut self) {
        // SAFETY: the instance's head is never freed.
        unsafe { end_head(self.home.instance.as_ptr()) };
        let owner = self.owner();
        let left = {
            let mut free = lock(&owner.free);
            free.ended = true;
            std::mem::take(&mut free.contexts)
        };
        // A context still pending is attached, or was built by a thread that
        // called nothing through it and ended.
        let pending = std::mem::take(&mut *lock(&owner.pending));
        for context in left.into_iter().chain(pending) {
            Kept::leave_context(context);
        }
    }
}

/// `mutex` locked, also after a panic of a thread that held it.
fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ThreadTable {
    /// A table whose data members are null until the first
    /// [`ThreadContext::enter`] of a context linking it.
    #[must_use]
    pub fn new() -> ThreadTable {
        ThreadTable::with(None)
    }

    /// A table whose contexts' callbacks from a thread running no native
    /// call take `requester`, and whose data members are `constants` from
    /// the start, before any address of it or of its instance is handed out.
    #[must_use]
    pub fn requesting(
        requester: Requester,
        constants: crate::values::Constants<RexxObjectPtr>,
    ) -> ThreadTable {
        let table = ThreadTable::with(Some(requester));
        // SAFETY: the table is the allocation just made, and nothing but
        // `table` addresses it yet, so no other thread reads it meanwhile.
        unsafe {
            let raw = table.pointer();
            (*raw).RexxNil = constants.nil;
            (*raw).RexxTrue = constants.true_object;
            (*raw).RexxFalse = constants.false_object;
            (*raw).RexxNullString = constants.null_string.cast();
        }
        table
    }

    fn with(requester: Option<Requester>) -> ThreadTable {
        let raw = Box::into_raw(Box::new(THREAD));
        let owner = Box::into_raw(Box::new(InstanceOwner {
            #[cfg(unix)]
            epoch: std::sync::atomic::AtomicU32::new(0),
            requester: requester.as_ref().map(std::sync::Arc::downgrade),
            root: AtomicPtr::new(std::ptr::null_mut()),
            table: std::sync::Weak::new(),
            pending: std::sync::Mutex::default(),
            free: std::sync::Mutex::default(),
        }));
        let head = Box::into_raw(Box::new(InstanceHead {
            context: RexxInstance_ {
                functions: std::ptr::from_ref(&INSTANCE).cast_mut(),
                applicationData: std::ptr::null_mut(),
            },
            owner,
        }));
        let home = std::sync::Arc::new(TableHome {
            table: NonNull::new(raw).expect("Box::into_raw answers a non-null pointer"),
            instance: NonNull::new(head).expect("Box::into_raw answers a non-null pointer"),
            owner: NonNull::new(owner).expect("Box::into_raw answers a non-null pointer"),
        });
        // SAFETY: `owner` is the allocation just made and only the head,
        // which nothing has been handed yet, addresses it.
        unsafe { (*owner).table = std::sync::Arc::downgrade(&home) };
        ThreadTable { home, requester }
    }

    /// Binds an explicit embedding instance to this process before any
    /// package loader or other native call can receive its context. A
    /// host-forked child creates its own embedding rather than entering it.
    pub fn bind_embedding_to_process(&self) {
        #[cfg(unix)]
        {
            let epoch = correxxt_forks::forks() + 1;
            let binding = &self.owner().epoch;
            let previous = binding.load(std::sync::atomic::Ordering::Relaxed);
            assert!(previous == 0 || previous == epoch);
            binding.store(epoch, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn pointer(&self) -> *mut RexxThreadInterface {
        self.home.table.as_ptr()
    }

    /// The owner of the interpreter's instance.
    fn owner(&self) -> &InstanceOwner {
        // SAFETY: the owner outlasts the table that `self` holds, and is only
        // read through shared references.
        unsafe { self.home.owner.as_ref() }
    }

    /// The interpreter's instance, which every context linking this table
    /// links, at an address of its own that stays valid.
    #[must_use]
    pub fn instance(&self) -> *mut RexxInstance_ {
        // The pointer keeps the whole head's provenance.
        self.home.instance.as_ptr().cast()
    }

    /// `Halt`, then `SetTrace` with `trace`, called through this table's
    /// instance, as an extension that kept the instance pointer calls them.
    #[doc(hidden)]
    pub fn halt_and_set_trace_through_instance(&self, trace: bool) {
        let instance = self.instance();
        // SAFETY: `instance` is this live table's, whose own table is the
        // static `INSTANCE`.
        unsafe {
            ((*(*instance).functions).Halt)(instance);
            ((*(*instance).functions).SetTrace)(instance, logical_t::from(trace));
        }
    }

    /// Whether `AttachThread` through this table's instance, called from a
    /// thread of its own that runs no native call, attached that thread; the
    /// thread detaches again where it did.
    #[doc(hidden)]
    #[must_use]
    pub fn attaches_from_another_thread(&self) -> bool {
        let instance = self.instance().expose_provenance();
        std::thread::spawn(move || {
            let instance = std::ptr::with_exposed_provenance_mut::<RexxInstance_>(instance);
            let mut context = std::ptr::null_mut();
            // SAFETY: `instance` is this table's, which outlives the thread
            // joined below, and so does a context `AttachThread` answers.
            unsafe {
                let attached = ((*(*instance).functions).AttachThread)(instance, &raw mut context);
                if attached != 0 {
                    ((*(*context).functions).DetachThread)(context);
                }
                attached != 0
            }
        })
        .join()
        .expect("the attaching thread did not panic")
    }

    /// The address of a context built as `AttachThread` builds one for a
    /// thread with no activity of this interpreter, on the pending list until
    /// a callback through it files it, or `None` where the table has no
    /// requester or the interpreter is gone. It attaches no thread, so the
    /// interpreter's side of an attach can be driven without a foreign one.
    #[must_use]
    pub fn build_attached_context(&self) -> Option<usize> {
        let requester = self.requester.clone()?;
        // SAFETY: the instance is this table's, which `with` made.
        unsafe { build_attached(self.instance(), requester) }
            .map(<*mut RexxThreadContext_>::expose_provenance)
    }

    /// The context at `address` that `AttachThread` built from this table
    /// and no callback has filed yet, taken off the pending list
    /// (`r[native.threads.attach]`), or `None` where `address` is no such
    /// context. The interpreter files it as an attached activity.
    #[must_use]
    pub fn take_pending(&self, address: usize) -> Option<ThreadContext> {
        let mut pending = self
            .owner()
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let at = pending
            .iter()
            .position(|Pending(raw)| context_of(*raw).addr() == address)?;
        let Pending(raw) = pending.swap_remove(at);
        Some(ThreadContext {
            home: Rc::new(Home(raw)),
        })
    }
}

/// The address of the public struct of the context `raw` holds.
fn context_of(raw: NonNull<Thread>) -> *mut RexxThreadContext_ {
    // SAFETY: every `Thread` this is called on is live, and the link is
    // written only by `Thread::allocate`.
    unsafe { (*raw.as_ptr()).innermost.context }
}

/// The context `AttachThread` builds for a thread with no activity of the
/// interpreter whose instance is `instance`, without the baton
/// (`r[native.threads.attach]`): an attached activity's context linking the
/// interpreter's table, on the instance's pending list until a callback
/// through it files it ([`ThreadTable::take_pending`]). A callback through it
/// from the thread attached to it, with no native call in flight on it, opens
/// an entry of its own for the length of the member it calls. The context is
/// kept ([`ThreadContext::keep`]). A context whose attached activity has
/// ended is taken off the instance's free list before a new one is built.
/// `None` where the interpreter's table is gone.
///
/// # Safety
/// As [`owner_of_instance`].
unsafe fn build_attached(
    instance: *mut RexxInstance_,
    requester: Requester,
) -> Option<*mut RexxThreadContext_> {
    // SAFETY: the caller's guarantee.
    let owner = unsafe { owner_of_instance(instance) }?;
    let reused = lock(&owner.free).contexts.pop();
    let raw = match reused {
        // Ended with nothing in flight, its strings released and no thread
        // attached, so it is as `allocate` and the writes below left it.
        Some(Pending(raw)) => raw,
        None => {
            let table = ThreadTable {
                home: owner.table.upgrade()?,
                requester: Some(requester),
            };
            let raw = Thread::allocate(&table);
            // Kept, as the thread holds the context's address until it
            // detaches, whenever that is.
            // SAFETY: `raw` is the allocation just made, and no other thread
            // has its address yet.
            unsafe {
                (*raw.as_ptr()).innermost.attached.set(true);
                (*raw.as_ptr())
                    .kept
                    .store(true, std::sync::atomic::Ordering::Release);
            }
            raw
        }
    };
    let context = context_of(raw);
    owner
        .pending
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(Pending(raw));
    Some(context)
}

/// Takes the context `raw` off its instance's pending list, answering whether
/// it was there. No callback filed it, so its `DetachThread` has nothing of
/// the interpreter's to end.
///
/// # Safety
/// `raw` is live.
unsafe fn drop_pending(raw: NonNull<Thread>) -> bool {
    // SAFETY: the caller's guarantee; the table is written only by
    // `Thread::allocate`.
    let owner = unsafe { &(*raw.as_ptr()).table }.owner();
    let mut pending = lock(&owner.pending);
    let Some(at) = pending.iter().position(|&Pending(at)| at == raw) else {
        return false;
    };
    pending.swap_remove(at);
    true
}

/// Puts the context `raw`, whose attached activity has ended, on its
/// instance's free list for the next `AttachThread` ([`build_attached`]), or
/// leaves it to [`Kept`] where the interpreter has ended.
///
/// # Safety
/// As [`drop_pending`], and the context is an attached activity's that no
/// [`Home`] and no list holds.
unsafe fn free_attached(raw: NonNull<Thread>) {
    // SAFETY: as in `drop_pending`.
    let owner = unsafe { &(*raw.as_ptr()).table }.owner();
    let mut free = lock(&owner.free);
    if free.ended {
        drop(free);
        Kept::leave_context(Pending(raw));
    } else {
        free.contexts.push(Pending(raw));
    }
}

impl Default for ThreadTable {
    fn default() -> ThreadTable {
        ThreadTable::new()
    }
}

/// Owns the allocation a [`ThreadContext`] hands out addresses into. Nothing
/// forms a reference to the whole of it, so an address an extension kept is
/// never invalidated by one.
struct Home(NonNull<Thread>);

impl Drop for Home {
    fn drop(&mut self) {
        let raw = self.0.as_ptr();
        // SAFETY: the allocation is live until this drop frees it; the flag
        // is read through its own field.
        if unsafe { (*raw).kept.load(std::sync::atomic::Ordering::Acquire) } {
            // SAFETY: as above; this `Home` was all that held the context.
            if unsafe { (*raw).innermost.attached.get() } {
                // SAFETY: as above.
                unsafe { free_attached(self.0) };
            } else {
                Kept::leave_context(Pending(self.0));
            }
            return;
        }
        // SAFETY: the pointer came from `Box::into_raw` in
        // `ThreadContext::new`, and only this `Home`, which is not `Clone`,
        // frees it.
        drop(unsafe { Box::from_raw(raw) });
    }
}

/// A thread context's state: the table it links and the native call its
/// callbacks reach. `innermost` links its head.
struct Thread {
    table: ThreadTable,
    innermost: Innermost,
    /// The state, and the table it links, outlast the [`Home`]
    /// ([`Kept`]): a thread other than the interpreter's holds the context
    /// and may call through it after the interpreter has ended
    /// (`DetachThread` after `Terminate`). Set by [`ThreadContext::keep`], which
    /// [`ThreadContext::make_root`] calls for the root a thread attaches to.
    kept: std::sync::atomic::AtomicBool,
}

impl Thread {
    /// A new allocation for a context with no native call in flight, linking
    /// `table`, which nothing frees but a [`Home`].
    fn allocate(table: &ThreadTable) -> NonNull<Thread> {
        let instance = table.instance();
        let head = Box::into_raw(Box::new(ContextHead {
            context: RexxThreadContext_ {
                instance,
                functions: table.pointer(),
            },
            owner: std::ptr::null_mut(),
        }));
        let raw = Box::into_raw(Box::new(Thread {
            table: table.clone(),
            innermost: Innermost {
                #[cfg(unix)]
                epoch: table
                    .owner()
                    .epoch
                    .load(std::sync::atomic::Ordering::Relaxed),
                call: Cell::new(std::ptr::null()),
                requester: table.requester.clone(),
                retired: Cell::new(false),
                attached: Cell::new(false),
                root_admission: std::sync::OnceLock::default(),
                detaching: Cell::new(false),
                retry: Cell::new(false),
                retryable: Cell::new(false),
                strings: std::cell::RefCell::new(crate::values::CStringPool::new()),
                instance,
                context: head.cast(),
                thread: std::ptr::null_mut(),
                reaching: Reaching::default(),
            },
            kept: std::sync::atomic::AtomicBool::new(false),
        }));
        // SAFETY: `raw` and `head` are the allocations just made and nothing
        // else addresses them yet.
        unsafe {
            (*head).owner = &raw mut (*raw).innermost;
            (*raw).innermost.thread = raw;
        }
        NonNull::new(raw).expect("Box::into_raw answers a non-null pointer")
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        let head = self.innermost.context.cast::<ContextHead>();
        if !*self.kept.get_mut() {
            // SAFETY: the pointer came from `Box::into_raw` in
            // `Thread::allocate`, and nobody uses the address of a context
            // that is not kept once its last [`Home`] is gone.
            drop(unsafe { Box::from_raw(head) });
        }
    }
}

/// What a callback through a thread context reaches: the native call in
/// flight on it and what the context links.
struct Innermost {
    #[cfg(unix)]
    epoch: u32,
    /// The innermost native call in flight on this context, null where none
    /// is.
    ///
    /// The lifetime is erased: the pointer is written only by
    /// [`ThreadContext::enter`] and [`Entered`]'s drop, on the baton, for the
    /// length of a borrow of the activation.
    call: Cell<*const Entered<'static>>,
    /// The table's requester.
    requester: Option<Requester>,
    /// Whether [`ThreadContext::retire`] retired the context.
    retired: Cell<bool>,
    /// Whether the context is an attached activity's
    /// ([`build_attached`]): a callback through it with no
    /// native call in flight opens an entry of its own. Written only before
    /// the context's address is handed out.
    attached: Cell<bool>,
    /// An embedding root with a permanent native base but no entered call.
    /// Installed once on the baton before publishing the root. The lifecycle
    /// owner retains a separate Arc, so closing needs no C context pointer.
    root_admission: std::sync::OnceLock<std::sync::Arc<RootAdmission>>,
    /// Whether the last `DetachThread` of the attached activity came while
    /// a callback of its thread through the context was in flight: the
    /// activity ends once that callback's member returns ([`Room`]). Only
    /// the thread attached to the context reads or writes it.
    detaching: Cell<bool>,
    /// Whether the interpreter asked the callback in flight on an attached
    /// activity's context to give the baton back and send again
    /// ([`ThreadContext::ask_retry`]). Set on the baton by the thread
    /// attached to the context; read and cleared by [`retrying`] on the
    /// context's own thread once its member's room has dropped. Reached only
    /// on a context that is [`attached`](Innermost::attached), and only from
    /// its own threads, which take turns ([`retries_here`]).
    retry: Cell<bool>,
    /// Whether the member in flight on the context runs its send through
    /// [`retrying`], which alone sends again, so that the interpreter may ask
    /// it to ([`ThreadContext::ask_retry`]). Written only on a context that
    /// is [`attached`](Innermost::attached), and only by its own threads,
    /// which take turns ([`retries_here`]).
    retryable: Cell<bool>,
    /// The C strings and buffer strings made by a callback opening its own
    /// entry on an attached context ([`open_attached`]), until detach. The
    /// opening Room holds the baton until its borrow drops. An explicit root
    /// instead uses its separately owned RootAdmission pool.
    strings: std::cell::RefCell<crate::values::CStringPool>,
    /// The instance the context links.
    instance: *mut RexxInstance_,
    /// The context itself.
    context: *mut RexxThreadContext_,
    /// The allocation holding this, which the free list holds an ended
    /// attached activity's context by ([`free_attached`]).
    thread: *mut Thread,
    /// The callbacks in flight that reach the context's innermost call from a
    /// thread other than the call's own, which the instance's root call waits
    /// for before it ends ([`RootAdmission::close`]).
    reaching: Reaching,
}

/// The native base's shared admission and owned string copies. Every Room
/// retains its reach count until it drops its pool borrow and the baton.
/// Closing the admission therefore waits for the mutex to be unused; no
/// live interpreter context pointer or borrowed conversion is needed.
struct RootAdmission {
    reaching: Reaching,
    copies: std::sync::Mutex<RootCopies>,
    frame: u64,
}

/// The permanent native base's conversion copies and sticky condition state.
/// A Room borrows disjoint fields while holding the baton and this mutex;
/// the borrowed cells obey the same baton serialization as a native call's.
#[derive(Default)]
struct RootCopies {
    strings: crate::values::CStringPool,
    conditions: crate::values::CallConditions,
}

impl RootAdmission {
    fn new(frame: u64) -> Self {
        Self {
            reaching: Reaching::default(),
            copies: std::sync::Mutex::default(),
            frame,
        }
    }

    fn close(&self) {
        drop(self.reaching.drain());
    }

    fn clear(&self) {
        self.reaching.close(|| {
            *lock(&self.copies) = RootCopies::default();
        });
    }
}

/// The count of the callbacks that reach a context's innermost call from a
/// thread other than its own, and whether the call has stopped taking more.
/// Such a callback may give the baton up while it runs, as one that runs Rexx
/// code does, and the call must not end under it then.
#[derive(Default)]
struct Reaching {
    state: std::sync::Mutex<ReachingState>,
    left: std::sync::Condvar,
}

#[derive(Default)]
struct ReachingState {
    callbacks: usize,
    closed: bool,
    cleaned: bool,
}

impl Reaching {
    /// One more callback in flight, or `None` once the call has stopped taking
    /// them.
    fn enter(&self) -> Option<Reach<'_>> {
        let mut state = self.lock();
        if state.closed {
            return None;
        }
        state.callbacks += 1;
        Some(Reach(self))
    }

    /// Whether [`Reaching::close`] has been called: the call takes no more
    /// callbacks, and may already have ended.
    fn closed(&self) -> bool {
        self.lock().closed
    }

    /// Takes no more callbacks, and answers once those in flight have ended
    /// and cleanup ran exactly once. Keep its mutex held across cleanup:
    /// no competing Terminate may return from close and reclaim the root
    /// before the first closer has finished clearing its callback pool.
    fn close(&self, cleanup: impl FnOnce()) {
        let mut state = self.drain();
        if !state.cleaned {
            cleanup();
            state.cleaned = true;
        }
    }

    /// Closes admission and waits for full reach, without freeing copies
    /// that live until the native base is reclaimed.
    fn drain(&self) -> std::sync::MutexGuard<'_, ReachingState> {
        let mut state = self.lock();
        state.closed = true;
        while state.callbacks > 0 {
            state = self
                .left
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ReachingState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A callback in flight that [`Reaching`] counts, until it drops.
pub(crate) struct Reach<'r>(&'r Reaching);

impl Drop for Reach<'_> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.callbacks -= 1;
        if state.callbacks == 0 {
            self.0.left.notify_all();
        }
    }
}

impl Innermost {
    fn reaching(&self) -> &Reaching {
        self.root_admission
            .get()
            .map_or(&self.reaching, |root| &root.reaching)
    }
}

thread_local! {
    /// The native call entered last on this OS thread and not yet returned,
    /// on any context: what a callback from this thread is made by. Per OS
    /// thread, as `layout.rs`'s `REFUSED` is, since a thread's calls nest on
    /// its own stack.
    static CALLING: Cell<*const Entered<'static>> = const { Cell::new(std::ptr::null()) };

    /// The thread contexts this OS thread is attached to by `AttachThread`,
    /// or by `RexxCreateInterpreter` on the thread that created the instance,
    /// each with its count of attaches not yet detached: a callback through
    /// one from this thread, which runs no native call of its activity,
    /// reaches that activity's innermost call as its own.
    ///
    /// Held by a pointer, which needs no destructor of its own, so that it
    /// can still be read in the destructors that run as the thread ends: a
    /// host that detaches in a `pthread_key_create` or `thread_local`
    /// destructor of its own calls `DetachThread` there. The list is freed
    /// whenever it is empty, through [`with_attached`], and as the thread
    /// ends, by [`free_late`], which detaches the thread from every context
    /// it is still attached to.
    static ATTACHED: Cell<*mut AttachedList> = const { Cell::new(std::ptr::null_mut()) };

    /// The rounds of POSIX key destructors [`free_late`] has passed over on
    /// this thread as it ends. A count needs no destructor, so it is read
    /// there.
    #[cfg(unix)]
    static LATE_ROUNDS: Cell<usize> = const { Cell::new(0) };

    /// Frees this thread's list of attachments as the thread ends. A
    /// destructor that runs after it finds no list, as for a thread attached
    /// to nothing.
    #[cfg(not(unix))]
    static LIST_OWNER: ListOwner = const { ListOwner };
}

/// The thread contexts a thread is attached to, each with how often.
type AttachedList = std::cell::RefCell<Vec<(Attachment, usize)>>;

/// Frees this thread's [`ATTACHED`] list, where it has one.
fn free_attached_list() {
    let held = ATTACHED.replace(std::ptr::null_mut());
    if !held.is_null() {
        // SAFETY: `held` came from `Box::into_raw` in [`with_attached`] on
        // this thread, and `ATTACHED` no longer names it. No borrow of it is
        // held: a borrow lasts only while a call of this thread runs, and a
        // thread's destructors run none of its calls while this one does.
        drop(unsafe { Box::from_raw(held) });
    }
}

/// The owner of a thread's [`ATTACHED`] list as the thread ends.
#[cfg(not(unix))]
struct ListOwner;

#[cfg(not(unix))]
impl Drop for ListOwner {
    fn drop(&mut self) {
        free_attached_list();
    }
}

/// The POSIX key whose destructor frees a thread's list of attachments, or
/// `None` where the system made none.
///
/// A host's own destructors run before the last round of key destructors:
/// those of its `thread_local` objects before any key's, and its keys' in the
/// first round, once each. [`free_late`] sets the key again for each round
/// but the one it frees in, so that the list is still there for them, as the thread's
/// state is in ooRexx.
#[cfg(unix)]
fn late_key() -> Option<libc::pthread_key_t> {
    static KEY: OnceLock<Option<libc::pthread_key_t>> = OnceLock::new();
    *KEY.get_or_init(|| {
        let mut key: libc::pthread_key_t = 0;
        // SAFETY: `key` is a place for the new key, and `free_late` is an
        // `extern "C"` function that takes the value the key held.
        let made = unsafe { libc::pthread_key_create(&raw mut key, Some(free_late)) };
        (made == 0).then_some(key)
    })
}

/// The rounds of key destructors that POSIX promises at the least, and that
/// glibc and macOS run (`PTHREAD_DESTRUCTOR_ITERATIONS`).
#[cfg(unix)]
const DESTRUCTOR_ROUNDS: usize = 4;

/// The round in which [`free_late`] frees the list, the last. On Apple's systems it is the one
/// before: the call makes the thread's `thread_local`s anew there, and the system frees them in
/// the next round.
#[cfg(unix)]
const FREEING_ROUND: usize = if cfg!(target_vendor = "apple") {
    DESTRUCTOR_ROUNDS - 1
} else {
    DESTRUCTOR_ROUNDS
};

/// The bits of a list's address that are always zero and that [`late_key`]'s value counts the
/// rounds passed over in.
#[cfg(unix)]
const ROUND_BITS: usize = align_of::<AttachedList>() - 1;

#[cfg(unix)]
const _: () = assert!(DESTRUCTOR_ROUNDS <= ROUND_BITS + 1);

/// Hands `list`, this thread's list of attachments, to [`free_late`] as the thread ends, after
/// `rounds` rounds of key destructors. A null `list` hands it nothing.
#[cfg(unix)]
fn arm_late_free(list: *mut AttachedList, rounds: usize) {
    if let Some(key) = late_key() {
        let value = list.map_addr(|address| address | rounds);
        // SAFETY: `key` was made by `pthread_key_create`; `value` is null or
        // names this thread's list, which only `free_attached_list` frees.
        unsafe { libc::pthread_setspecific(key, value.cast::<libc::c_void>()) };
    }
}

/// The destructor of [`late_key`]: it hands the list to each round of key
/// destructors up to [`FREEING_ROUND`], and frees it in that one.
/// Where the system runs fewer rounds, the list is left to the process.
///
/// The list and the count come with the key's value, since Apple's systems free a thread's
/// `thread_local`s in the first round: [`ATTACHED`] and [`LATE_ROUNDS`] then start anew.
#[cfg(unix)]
extern "C" fn free_late(mark: *mut libc::c_void) {
    let passed = mark.addr() & ROUND_BITS;
    let list = marked_list(mark);
    let round = LATE_ROUNDS.get().max(passed) + 1;
    LATE_ROUNDS.set(round);
    ATTACHED.set(list);
    if round < FREEING_ROUND {
        arm_late_free(list, round);
    } else {
        free_attached_list();
    }
}

/// The list that [`late_key`]'s value `mark` names, null for a null one.
#[cfg(unix)]
fn marked_list(mark: *mut libc::c_void) -> *mut AttachedList {
    (mark.cast::<AttachedList>()).map_addr(|address| address & !ROUND_BITS)
}

/// This thread's list of attachments, null where it has none. A host's destructor can ask for it
/// after an Apple system freed the thread's `thread_local`s and before [`free_late`] has set
/// [`ATTACHED`] again: the key's value names the list then.
fn held_list() -> *mut AttachedList {
    let held = ATTACHED.get();
    #[cfg(target_vendor = "apple")]
    if held.is_null()
        && let Some(key) = late_key()
    {
        // SAFETY: `key` was made by `pthread_key_create` and is never deleted.
        let held = marked_list(unsafe { libc::pthread_getspecific(key) });
        ATTACHED.set(held);
        return held;
    }
    held
}

/// `f` of this thread's list of attachments ([`ATTACHED`]), made where there
/// is none; the list is freed again where `f` leaves it empty.
fn with_attached<R>(f: impl FnOnce(&mut Vec<(Attachment, usize)>) -> R) -> R {
    let mut held = held_list();
    if held.is_null() {
        held = Box::into_raw(Box::new(std::cell::RefCell::new(Vec::new())));
        ATTACHED.set(held);
        // Registers what frees the list as the thread ends. Where the thread's
        // destructors are already running the list may be left to the process,
        // and the contexts in it stay kept.
        #[cfg(unix)]
        arm_late_free(held, 0);
        #[cfg(not(unix))]
        let _ = LIST_OWNER.try_with(|_| ());
    }
    // SAFETY: `held` came from `Box::into_raw` on this thread, and only this
    // thread's `ATTACHED` names it. It is freed below, only once the borrow
    // `f` had has ended and no other borrow of it is held.
    let list = unsafe { &*held };
    let answer = f(&mut list.borrow_mut());
    if list.try_borrow().is_ok_and(|attached| attached.is_empty()) {
        // `list` is not used after this.
        free_attached_list();
        #[cfg(unix)]
        arm_late_free(std::ptr::null_mut(), 0);
    }
    answer
}

/// `f` of this thread's list of attachments ([`ATTACHED`]), which is empty
/// where there is none.
fn attached_list<R>(f: impl FnOnce(&[(Attachment, usize)]) -> R) -> R {
    let held = held_list();
    if held.is_null() {
        return f(&[]);
    }
    // SAFETY: as in [`with_attached`]; the list is freed only there, and not
    // while this shared borrow is held.
    let list = unsafe { &*held };
    f(&list.borrow())
}

/// The thread contexts some thread of the process is attached to, each with
/// the count of [`Attachment`]s of it.
static ATTACHMENTS: Mutex<std::collections::BTreeMap<usize, usize>> =
    Mutex::new(Order::Attachments, std::collections::BTreeMap::new());

/// One thread's attachment to the thread context at this address, whose
/// state [`Kept`] frees only once there is none. A thread that ends drops its own.
struct Attachment(usize);

impl Attachment {
    fn new(context: usize) -> Attachment {
        *ATTACHMENTS.lock().entry(context).or_default() += 1;
        Attachment(context)
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        let mut attachments = ATTACHMENTS.lock();
        if let Some(count) = attachments.get_mut(&self.0) {
            *count -= 1;
            if *count == 0 {
                attachments.remove(&self.0);
            }
        }
    }
}

/// Whether any thread is attached to the thread context at `context`.
fn attached_anywhere(context: usize) -> bool {
    ATTACHMENTS.lock().contains_key(&context)
}

/// Whether this thread is attached to the thread context at `context`.
fn attached_here(context: usize) -> bool {
    attached_list(|attached| attached.iter().any(|(at, _)| at.0 == context))
}

/// Attaches this thread to the thread context at `context` once more.
fn attach_here(context: usize) {
    with_attached(
        |attached| match attached.iter_mut().find(|(at, _)| at.0 == context) {
            Some((_, count)) => *count += 1,
            None => attached.push((Attachment::new(context), 1)),
        },
    );
}

/// Whether this thread is foreign to the attached activity whose context is
/// `context`: it is neither attached to that context nor running a call of
/// the activity (`r[native.threads.attach.deviation.177]`). A thread context
/// no `AttachThread` answered has no thread of its own here, so no thread is
/// foreign to it.
///
/// # Safety
/// `context` is a thread context a [`ThreadContext`] handed out, some clone
/// of which is alive, or a kept one.
unsafe fn foreign_to_attached(context: *mut RexxThreadContext_) -> bool {
    // SAFETY: the caller guarantees `context`. The reference ends with the
    // function.
    let Some(cell) = (unsafe { innermost_of(context) }) else {
        // Its interpreter has ended, and no thread is attached to it.
        return true;
    };
    // Decided from `attached`, which is written only before the context's
    // address is handed out, and from this thread's own records, so the
    // answer asks nothing of the interpreter and waits for no baton.
    // SAFETY: as the caller guarantees.
    cell.attached.get() && !unsafe { own_here(context) }
}

/// What [`detach_counted`] left of this thread's attaches to a context.
enum Detached {
    /// The context was attached more than once and still is.
    Still,
    /// That was the last. Its attachment is the caller's to drop once it is
    /// done with the context.
    Last(Attachment),
}

/// Ends one attach of this thread to `context`, or answers `None` where it
/// was not attached.
fn detach_counted(context: usize) -> Option<Detached> {
    with_attached(|attached| {
        let at = attached.iter().position(|(at, _)| at.0 == context)?;
        attached[at].1 -= 1;
        Some(match attached[at].1 {
            0 => Detached::Last(attached.remove(at).0),
            _ => Detached::Still,
        })
    })
}

/// The stack of this thread, its highest address and its size, where the
/// thread is attached to some thread context; `None` otherwise or where the
/// platform does not say.
#[must_use]
pub fn attached_stack() -> Option<(usize, usize)> {
    if attached_list(<[_]>::is_empty) {
        return None;
    }
    host_stack()
}

/// The calling thread's stack, its highest address and its size; `None` where
/// the platform does not say. Read once per thread where the answer stays true.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn host_stack() -> Option<(usize, usize)> {
    // For the main thread the C library reads the process's whole memory map to answer, about
    // 0.2 ms, which every native call of a host would pay.

    /// How far below the main thread's stack the kernel places no mapping of
    /// its own, whatever the limit on the stack. A larger stack may lose room
    /// to a later mapping, so it is asked about each time.
    const KEPT_CLEAR: usize = 128 << 20;
    type Stack = (usize, usize);
    thread_local! {
        /// The limit on the main thread's stack when it was asked about, and
        /// the answer.
        static STACK: Cell<Option<(libc::rlim_t, Stack)>> = const { Cell::new(None) };
    }
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: the call writes the limit to the live local.
    if unsafe { libc::getrlimit(libc::RLIMIT_STACK, &raw mut limit) } != 0 {
        return current_stack();
    }
    // A program may change its limit, and the kernel then holds the stack to
    // the new one.
    if let Some((under, stack)) = STACK.get()
        && under == limit.rlim_cur
    {
        return Some(stack);
    }
    let stack = current_stack()?;
    if stack.1 <= KEPT_CLEAR {
        STACK.set(Some((limit.rlim_cur, stack)));
    }
    Some(stack)
}

/// The calling thread's stack, its highest address and its size; `None` where
/// the platform does not say.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn host_stack() -> Option<(usize, usize)> {
    current_stack()
}

/// The calling thread's stack, its highest address and its size.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn current_stack() -> Option<(usize, usize)> {
    // SAFETY: `pthread_getattr_np` fills the zeroed attribute object for the
    // calling thread, which `pthread_attr_getstack` reads and
    // `pthread_attr_destroy` releases; every pointer is to a live local.
    unsafe {
        let mut attributes: libc::pthread_attr_t = std::mem::zeroed();
        if libc::pthread_getattr_np(libc::pthread_self(), &raw mut attributes) != 0 {
            return None;
        }
        let mut low: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut size: libc::size_t = 0;
        let read = libc::pthread_attr_getstack(&raw const attributes, &raw mut low, &raw mut size);
        libc::pthread_attr_destroy(&raw mut attributes);
        (read == 0).then(|| (low.addr() + size, size))
    }
}

/// The calling thread's stack, its highest address and its size. Apple's
/// `pthread_get_stackaddr_np` answers the high end, where the stack starts.
#[cfg(target_vendor = "apple")]
fn current_stack() -> Option<(usize, usize)> {
    // SAFETY: both functions read the calling thread's own descriptor, which
    // `pthread_self` names and which lives as long as the thread does.
    let (high, size) = unsafe {
        let this = libc::pthread_self();
        (
            libc::pthread_get_stackaddr_np(this).addr(),
            libc::pthread_get_stacksize_np(this),
        )
    };
    (high != 0 && size != 0).then_some((high, size))
}

/// The calling thread's stack, its highest address and its size. The range
/// that Windows answers is the reserved one, which the stack grows into.
#[cfg(windows)]
fn current_stack() -> Option<(usize, usize)> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
    }
    let (mut low, mut high) = (0, 0);
    // SAFETY: the function writes the calling thread's own stack limits, each
    // the size of an address, to the two live locals.
    unsafe { GetCurrentThreadStackLimits(&raw mut low, &raw mut high) };
    (low < high).then(|| (high, high - low))
}

/// Hosts with no stack query: the caller goes without the bound.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    windows
)))]
fn current_stack() -> Option<(usize, usize)> {
    None
}

/// Attaches this thread to the thread context at `context`, as
/// `RexxCreateInterpreter` attaches the thread that created the instance.
pub fn attach_current_thread(context: usize) {
    attach_here(context);
}

/// Detaches this thread from `context` entirely, as a terminated instance's
/// creating thread is.
pub fn forget_attached(context: usize) {
    with_attached(|attached| attached.retain(|(at, _)| at.0 != context));
}

/// What an embedding serves for the instance members that act on a whole
/// instance rather than on a native call: its interpreter is reached by the
/// address of its instance ([`ThreadTable::instance`]), from any thread.
pub trait Embedder: Send + Sync {
    /// `Terminate`: ends the interpreter whose instance is at `instance`,
    /// answering once it has ended; `false` where `instance` is no
    /// embedding's or the interpreter cannot end now.
    fn terminate(&self, instance: usize) -> bool;
    /// `Halt`: asks every activity of the interpreter to halt; `false` where
    /// `instance` is no embedding's.
    fn halt(&self, instance: usize) -> bool;
    /// `SetTrace`: turns external tracing of every activity on or off;
    /// `false` where `instance` is no embedding's.
    fn set_trace(&self, instance: usize, on: bool) -> bool;
}

static EMBEDDER: OnceLock<&'static dyn Embedder> = OnceLock::new();

/// Installs the process's [`Embedder`], once.
pub fn set_embedder(embedder: &'static dyn Embedder) {
    EMBEDDER.get_or_init(|| embedder);
}

fn embedder() -> Option<&'static dyn Embedder> {
    EMBEDDER.get().copied()
}

/// A logical current call cannot be a host-bound call copied by fork.
/// Preserve the raw TLS link for lexical Entered teardown; new child
/// calls may nest there but cannot use an inherited host's interpreter.
fn current_calling() -> *const Entered<'static> {
    let at = CALLING.get();
    #[cfg(unix)]
    {
        // SAFETY: as calls_here; the thread's lexical entry is live.
        if unsafe { at.as_ref() }.is_some_and(|entry| inherited_epoch(entry.innermost.epoch)) {
            return std::ptr::null();
        }
    }
    at
}

/// The calls entered on this OS thread and not yet returned, innermost
/// first.
fn calls_here() -> impl Iterator<Item = &'static Entered<'static>> {
    let mut at = current_calling();
    std::iter::from_fn(move || {
        // SAFETY: an entry stays linked from `CALLING`, directly or through
        // a later entry's `outer`, only while the `enter` that made it runs
        // on this thread, which is below the caller on its stack.
        let entry = unsafe { at.as_ref() }?;
        #[cfg(unix)]
        if inherited_epoch(entry.innermost.epoch) {
            at = std::ptr::null();
            return None;
        }
        at = entry.outer;
        Some(entry)
    })
}

impl ThreadContext {
    /// A thread context with no native call in flight, linking a table of its
    /// own.
    #[must_use]
    pub fn new() -> ThreadContext {
        ThreadContext::linking(&ThreadTable::new())
    }

    /// A thread context with no native call in flight, linking `table`.
    #[must_use]
    pub fn linking(table: &ThreadTable) -> ThreadContext {
        ThreadContext {
            home: Rc::new(Home(Thread::allocate(table))),
        }
    }

    /// Keeps this context's allocation and the table it links once the last
    /// clone is dropped (`Kept`), as an embedding's root context is: the thread
    /// that created the instance, and any thread still attached when it
    /// terminates, call through them afterwards.
    pub fn keep(&self) {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is; the flag is atomic.
        unsafe {
            (*raw)
                .kept
                .store(true, std::sync::atomic::Ordering::Release)
        };
    }

    /// Retires this context when termination takes its thread, as termination
    /// runs on an instance created for it: a member called through it from a
    /// native call of another context on this thread, with none of its own in
    /// flight, then does nothing and answers its failure value (a routine
    /// answering through it in a termination `UNINIT` returns no object).
    pub fn retire(&self) {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is; the reference
        // covers only the cell, which is written on the baton, as the
        // innermost pointer beside it is.
        unsafe { (*raw).innermost.retired.set(true) };
    }

    /// Asks the callback in flight on this context, an attached activity's,
    /// to give the baton back once its send has failed, and to send again
    /// (`r[conc.locks.deviation.14]`), answering whether it will.
    /// It will only where the member in flight sends through `retrying`:
    /// any other member answers its failure, and nothing is asked of it.
    pub fn ask_retry(&self) -> bool {
        let raw = self.home.0.as_ptr();
        // SAFETY: as below.
        if !unsafe { (*raw).innermost.retryable.get() } {
            return false;
        }
        // SAFETY: the allocation is live while `self` is; the reference
        // covers only the cell. The interpreter asks only an attached
        // activity, whose context `build_attached` marked attached, and asks
        // it under the baton, on the context's own thread whose callback is in
        // flight, while its other own threads wait ([`retries_here`]).
        unsafe { (*raw).innermost.retry.set(true) };
        true
    }

    /// The address an extension is handed, as a number.
    #[must_use]
    pub fn address(&self) -> usize {
        self.pointer().expose_provenance()
    }

    /// The address an extension is handed.
    pub(crate) fn pointer(&self) -> *mut RexxThreadContext_ {
        context_of(self.home.0)
    }

    /// The address of the instance this context links, as an embedding
    /// hands it out: its interpreter's one instance.
    #[must_use]
    pub fn instance_address(&self) -> usize {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is; the link is written
        // only by `Thread::allocate`.
        unsafe { (*raw).innermost.instance.expose_provenance() }
    }

    /// Marks this kept embedding root as having a native base frame without
    /// an entered call. Its own attached thread opens a Room for each member.
    /// Called before its address is passed to the host.
    pub fn make_explicit_root(&self, frame: u64) -> EmbeddingRoot {
        self.keep();
        let root = std::sync::Arc::new(RootAdmission::new(frame));
        let raw = self.home.0.as_ptr();
        // SAFETY: self holds the live context. The admission is installed
        // exactly once before publishing the root and never mutated after.
        assert!(
            unsafe {
                (*raw)
                    .innermost
                    .root_admission
                    .set(std::sync::Arc::clone(&root))
            }
            .is_ok()
        );
        EmbeddingRoot(root)
    }

    /// Sets the `applicationData` the instance this context links carries
    /// (`APPLICATION_DATA`), before any extension is handed it: every
    /// context of the interpreter reads it, as they link one instance.
    pub fn set_application_data(&self, data: usize) {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is, and the instance it
        // links outlasts it; the field is plain data, written before the
        // instance is handed out, so nothing reads it meanwhile.
        unsafe {
            (*(*raw).innermost.instance).applicationData =
                std::ptr::with_exposed_provenance_mut(data);
        }
    }

    /// Makes this context its interpreter's root where none is yet: the
    /// context an embedding knows its interpreter by, and the one a thread
    /// running no native call of the interpreter attaches to. The root is
    /// kept ([`ThreadContext::keep`]), so a thread that read the root's
    /// address from the instance, on any thread, addresses live memory.
    pub fn make_root(&self) {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is; the table is written
        // only by `Thread::allocate`.
        let owner = unsafe { &(*raw).table }.owner();
        let made = owner.root.compare_exchange(
            std::ptr::null_mut(),
            self.pointer(),
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        );
        // Kept before `self` can drop: a context is dropped only on the
        // thread holding it, which is the one running this, so no thread
        // can free the root between its publication and this.
        if made.is_ok() {
            self.keep();
        }
    }

    /// `InterpreterVersion`, called through the instance this context links,
    /// as an extension that kept the instance pointer calls it.
    #[doc(hidden)]
    #[must_use]
    pub fn interpreter_version_through_instance(&self) -> usize {
        let thread = self.pointer();
        // SAFETY: `thread` addresses this live allocation, whose `instance`
        // link and that instance's table `new` filled; `InterpreterVersion`
        // reads nothing through the instance it is handed.
        unsafe {
            let instance = (*thread).instance;
            ((*(*instance).functions).InterpreterVersion)(instance)
        }
    }

    /// Runs `body` with `activation` as the innermost native call, and puts
    /// back the call that was innermost before, however `body` ends.
    ///
    /// The thread table's data members are written from `activation`'s
    /// constants on the first call and read on every later one.
    ///
    /// # Panics
    /// In a debug build, if `activation`'s constants are not the handles the
    /// first call wrote.
    pub fn enter<'h, R>(
        &self,
        activation: &Activation<'h>,
        body: impl FnOnce(&mut Contexts<'_, 'h>) -> R,
    ) -> R {
        let raw = self.home.0.as_ptr();
        let constants = activation.constants();
        // SAFETY: the allocation is live while `self` is, and so is the table
        // it links. The data members are written only while they are still
        // null. An interpreter's table has them from `requesting` on, so this
        // writes only a table no interpreter made (`ThreadTable::new`), whose
        // first entered call is before any extension has been handed a
        // context linking it, so nothing is reading them.
        unsafe {
            let table = (*raw).table.pointer();
            if (*table).RexxNil.is_null() {
                (*table).RexxNil = constants.nil;
                (*table).RexxTrue = constants.true_object;
                (*table).RexxFalse = constants.false_object;
                (*table).RexxNullString = constants.null_string.cast();
            }
        }
        debug_assert_eq!(self.constants(), constants, "a constant's handle moved");
        // SAFETY: as above; the reference covers only the cell.
        let innermost = unsafe { &(*raw).innermost };
        let entered = Entered::new(innermost, activation);
        entered.link();
        let mut contexts = Contexts {
            thread: self.pointer(),
            method: Owned {
                context: RexxMethodContext_ {
                    threadContext: std::ptr::null_mut(),
                    functions: std::ptr::null_mut(),
                    arguments: std::ptr::null_mut(),
                },
                owner: std::ptr::from_ref(activation).cast_mut(),
            },
            call: Owned {
                context: RexxCallContext_ {
                    threadContext: std::ptr::null_mut(),
                    functions: std::ptr::null_mut(),
                    arguments: std::ptr::null_mut(),
                },
                owner: std::ptr::from_ref(activation).cast_mut(),
            },
            exit: Owned {
                context: RexxExitContext_ {
                    threadContext: std::ptr::null_mut(),
                    functions: std::ptr::null_mut(),
                    arguments: std::ptr::null_mut(),
                },
                owner: std::ptr::from_ref(activation).cast_mut(),
            },
            activation: PhantomData,
        };
        body(&mut contexts)
    }

    /// The handles the thread table's data members carry, null before the
    /// first [`ThreadContext::enter`].
    #[must_use]
    pub fn constants(&self) -> crate::values::Constants<RexxObjectPtr> {
        let raw = self.home.0.as_ptr();
        // SAFETY: the allocation is live while `self` is, and so is the table
        // it links; a data member is written only before any extension could
        // read it.
        unsafe {
            let table = (*raw).table.pointer();
            crate::values::Constants {
                nil: (*table).RexxNil,
                true_object: (*table).RexxTrue,
                false_object: (*table).RexxFalse,
                null_string: (*table).RexxNullString.cast(),
            }
        }
    }
}

impl Default for ThreadContext {
    fn default() -> ThreadContext {
        ThreadContext::new()
    }
}

/// A native call in flight, from its [`ThreadContext::enter`] until it
/// returns, when its drop unlinks it.
struct Entered<'a> {
    /// Its context's innermost cell.
    innermost: &'a Innermost,
    activation: *const Activation<'static>,
    /// The call entered before it on this OS thread.
    outer: *const Entered<'static>,
    /// The call innermost on its context before it. A call of an activity
    /// abandoned while it runs ends after the next call of that activity was
    /// entered, so this is rewritten when a call below ends first.
    below: Cell<*const Entered<'static>>,
}

impl<'a> Entered<'a> {
    /// An entry of `activation`'s call on `innermost`'s context, not yet
    /// linked.
    fn new(innermost: &'a Innermost, activation: &Activation<'_>) -> Entered<'a> {
        Entered {
            innermost,
            activation: std::ptr::from_ref(activation).cast::<Activation<'static>>(),
            outer: CALLING.get(),
            below: Cell::new(innermost.call.get()),
        }
    }

    /// Makes this entry, at the address it keeps until its drop unlinks it,
    /// the innermost call of its context and of this OS thread.
    fn link(&self) {
        let at = std::ptr::from_ref(self).cast::<Entered<'static>>();
        self.innermost.call.set(at);
        CALLING.set(at);
    }
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        let me = std::ptr::from_ref(self).cast::<Entered<'static>>();
        debug_assert_eq!(CALLING.get(), me, "a thread's calls end in reverse order");
        CALLING.set(self.outer);
        let mut at = self.innermost.call.get();
        if at == me {
            self.innermost.call.set(self.below.get());
            return;
        }
        // SAFETY: the entries linked from the cell are calls in flight, each
        // linked until its own drop, which runs on the baton as this one
        // does.
        while let Some(entry) = unsafe { at.as_ref() } {
            if entry.below.get() == me {
                entry.below.set(self.below.get());
                return;
            }
            at = entry.below.get();
        }
    }
}

/// The method, call and exit contexts one native call hands an extension,
/// each linking the interpreter's [`ThreadContext`]. Built only by
/// [`ThreadContext::enter`], for the length of the call.
pub struct Contexts<'a, 'h> {
    thread: *mut RexxThreadContext_,
    method: Owned<RexxMethodContext_, Activation<'h>>,
    call: Owned<RexxCallContext_, Activation<'h>>,
    exit: Owned<RexxExitContext_, Activation<'h>>,
    /// Ties this wrapper to the activation its contexts address, so that no
    /// context it hands out can outlive the state behind it.
    activation: PhantomData<&'a Activation<'h>>,
}

impl Contexts<'_, '_> {
    /// The method context, linking the thread context.
    ///
    /// The links are written here rather than at construction because the
    /// context pointer is the address of a field of `self`, which moving
    /// `self` changes. It is taken from the whole wrapper, which is what lets
    /// [`owner_of`] read the `owner` beside the public struct.
    pub fn method(&mut self) -> MethodContext<'_> {
        self.method.context.threadContext = self.thread;
        self.method.context.functions = std::ptr::from_ref(&METHOD_CONTEXT).cast_mut();
        MethodContext {
            pointer: (&raw mut self.method).cast::<RexxMethodContext_>(),
            wrapper: PhantomData,
        }
    }

    /// The call context, linked as [`Contexts::method`] links the method
    /// context.
    pub fn call(&mut self) -> CallContext<'_> {
        self.call.context.threadContext = self.thread;
        self.call.context.functions = std::ptr::from_ref(&CALL_CONTEXT).cast_mut();
        CallContext {
            pointer: (&raw mut self.call).cast::<RexxCallContext_>(),
            wrapper: PhantomData,
        }
    }

    /// The exit context, linked as [`Contexts::method`] links the method
    /// context.
    pub fn exit(&mut self) -> ExitContext<'_> {
        self.exit.context.threadContext = self.thread;
        self.exit.context.functions = std::ptr::from_ref(&EXIT_CONTEXT).cast_mut();
        ExitContext {
            pointer: (&raw mut self.exit).cast::<RexxExitContext_>(),
            wrapper: PhantomData,
        }
    }

    /// The thread context a package loader or unloader is handed.
    pub(crate) fn thread(&self) -> *mut RexxThreadContext_ {
        self.thread
    }
}

/// A method, call or exit context, which links its thread context first.
trait CallLinked {
    /// The `ThrowException0`, `1` and `2` members' names in this context's
    /// table, as a refusal records them.
    const THROW: [&'static str; 3];

    /// The `Throw` member's name in this context's table, as a refusal
    /// records it.
    const THROW_SLOT: &'static str;

    /// The thread context `context` links.
    ///
    /// # Safety
    /// `context` is a live context of this type.
    unsafe fn thread_of(context: *mut Self) -> *mut RexxThreadContext_;
}

impl CallLinked for RexxMethodContext_ {
    const THROW: [&'static str; 3] = [
        "MethodContextInterface.ThrowException0",
        "MethodContextInterface.ThrowException1",
        "MethodContextInterface.ThrowException2",
    ];
    const THROW_SLOT: &'static str = "MethodContextInterface.Throw";

    unsafe fn thread_of(context: *mut Self) -> *mut RexxThreadContext_ {
        // SAFETY: the caller guarantees `context` is live.
        unsafe { (*context).threadContext }
    }
}

impl CallLinked for RexxCallContext_ {
    const THROW: [&'static str; 3] = [
        "CallContextInterface.ThrowException0",
        "CallContextInterface.ThrowException1",
        "CallContextInterface.ThrowException2",
    ];
    const THROW_SLOT: &'static str = "CallContextInterface.Throw";

    unsafe fn thread_of(context: *mut Self) -> *mut RexxThreadContext_ {
        // SAFETY: the caller guarantees `context` is live.
        unsafe { (*context).threadContext }
    }
}

impl CallLinked for RexxExitContext_ {
    const THROW: [&'static str; 3] = [
        "ExitContextInterface.ThrowException0",
        "ExitContextInterface.ThrowException1",
        "ExitContextInterface.ThrowException2",
    ];
    const THROW_SLOT: &'static str = "ExitContextInterface.Throw";

    unsafe fn thread_of(context: *mut Self) -> *mut RexxThreadContext_ {
        // SAFETY: the caller guarantees `context` is live.
        unsafe { (*context).threadContext }
    }
}

/// A call or exit context, whose variable members reach the calling
/// activation's variables.
trait ContextVariables: CallLinked {
    /// The `GetContextVariableReference` member's name in this context's
    /// table, as a refusal records it.
    const REFERENCE: &'static str;
}

impl ContextVariables for RexxCallContext_ {
    const REFERENCE: &'static str = "CallContextInterface.GetContextVariableReference";
}

impl ContextVariables for RexxExitContext_ {
    const REFERENCE: &'static str = "ExitContextInterface.GetContextVariableReference";
}

/// `Error_Execution_invalid_thread`: what is raised for a member reached
/// through a context another activity's call was handed.
const INVALID_THREAD: usize = 98983;

/// Why the call [`CALLING`] names never holds its conversion state when a
/// member arrives: extension code calls members, it runs only inside a
/// [`ThreadContext::enter`], and an entry made while a member of the calling
/// call runs is a newer calling call.
const CALLING_IDLE: &str = "a member arrived while the calling call's conversion state was held";

/// A callback's activation, reached with the baton held until this drops.
pub(crate) struct Reached<'a> {
    activation: &'a Activation<'a>,
    /// Its activity abandoned its call while it ran ([`Activation::live`]),
    /// so nothing of the host's may be read for it.
    abandoned: bool,
    held: crate::values::BatonHold<'a>,
    /// Where the call runs on another thread, the count that keeps it from
    /// ending while this callback is in flight: held for its drop alone.
    _reach: Option<Reach<'a>>,
}

impl<'a> Reached<'a> {
    fn new(activation: &'a Activation<'a>, held: crate::values::BatonHold<'a>) -> Reached<'a> {
        Reached {
            activation,
            abandoned: false,
            held,
            _reach: None,
        }
    }

    /// `self`, kept from ending by `reach`.
    fn reaching(self, reach: Reach<'a>) -> Reached<'a> {
        Reached {
            _reach: Some(reach),
            ..self
        }
    }

    /// `activation`, abandoned where it is not busy and not live.
    fn checked(activation: &'a Activation<'a>, held: crate::values::BatonHold<'a>) -> Reached<'a> {
        Reached {
            abandoned: !activation.is_busy() && !activation.live(),
            ..Reached::new(activation, held)
        }
    }
}

impl<'a> std::ops::Deref for Reached<'a> {
    type Target = Activation<'a>;

    fn deref(&self) -> &Activation<'a> {
        self.activation
    }
}

/// What a method or call context addresses.
enum Addressed<'a> {
    /// Its own activation, or, while a call nested inside that one holds its
    /// conversion state, the innermost activation of its activity, which is the
    /// one the non-blocking members answer for, with the host frame of the
    /// context's own call in the second case.
    Here(Reached<'a>, Option<u64>),
    /// A context whose activity's call does not run on this thread: the
    /// call to be given 98.983, and the host frame of the context's call.
    Elsewhere(Reached<'a>, Option<u64>),
    /// A context reached from a thread running no native call, whose callback
    /// the host refuses ([`crate::values::Baton::refuses_foreign`]), or a
    /// retired context with no call in flight reached from another context's
    /// call ([`ThreadContext::retire`]): the member does nothing.
    Refused,
}

/// What `context` addresses.
///
/// # Safety
/// `context` is a method or call context a [`Contexts`] handed out, whose
/// thread context link was written, and the call it was handed to has not
/// returned.
unsafe fn addressed<'a, C: CallLinked>(context: *mut C, need: Need) -> Addressed<'a> {
    // SAFETY: the caller guarantees `context` came from a live `Contexts`,
    // whose wrappers `ThreadContext::enter` built with `owner` pointing at the
    // `&'a Activation` it was given. That reference is shared, so forming
    // another one here aliases nothing: every write past it goes through the
    // activation's own cells.
    let own = unsafe { &*owner_of::<C, Activation<'a>>(context) };
    let calling = current_calling();
    // SAFETY: a non-null `CALLING` is a call in flight on this thread.
    let own_erased = std::ptr::from_ref(own).cast::<Activation<'static>>();
    if unsafe { calling.as_ref() }.is_some_and(|calling| calling.activation == own_erased) {
        let held = own.hold_baton(need);
        debug_assert!(!own.is_busy(), "{CALLING_IDLE}");
        let own = Reached::checked(own, held);
        return if own.abandoned {
            Addressed::Elsewhere(own, None)
        } else {
            Addressed::Here(own, None)
        };
    }
    // SAFETY: the caller guarantees the link to a live thread context.
    match unsafe { reached(C::thread_of(context), "nested call", need, None) } {
        Addressed::Here(reached, _) => Addressed::Here(reached, own.frame()),
        Addressed::Elsewhere(reached, _) => Addressed::Elsewhere(reached, own.frame()),
        Addressed::Refused => Addressed::Refused,
    }
}

/// The activation `context` addresses ([`addressed`]). Where its call runs
/// elsewhere, the call to be given 98.983 is given it and the member answers
/// nothing: `None`.
///
/// # Safety
/// As [`addressed`].
unsafe fn activation_of<'a, C: CallLinked>(context: *mut C) -> Option<Reached<'a>> {
    // SAFETY: as `addressed`.
    unsafe { activation_for(context, Need::Data) }
}

/// [`activation_of`] for a member that may run Rexx code or wait.
///
/// # Safety
/// As [`addressed`].
unsafe fn activation_to_run<'a, C: CallLinked>(context: *mut C) -> Option<Reached<'a>> {
    // SAFETY: as `addressed`.
    unsafe { activation_for(context, Need::Run) }
}

/// What [`activation_of`] and [`activation_to_run`] answer, for `need`.
///
/// # Safety
/// As [`addressed`].
unsafe fn activation_for<'a, C: CallLinked>(context: *mut C, need: Need) -> Option<Reached<'a>> {
    // SAFETY: as `addressed`.
    match unsafe { addressed(context, need) } {
        Addressed::Here(activation, _) => Some(activation),
        Addressed::Elsewhere(running, _) => {
            raise_invalid_thread(&running);
            None
        }
        Addressed::Refused => None,
    }
}

/// [`activation_of`] once the call holds its guard lock for a use of the
/// object variable `variable`, or, for `None`, in any case
/// ([`crate::values::Host::reserve_guard`]). A thread that is to wait for
/// the lock waits here with the baton given back, as native code that blocks
/// does. `None` as well where the wait was refused, or the activity abandoned
/// its call meanwhile.
///
/// # Safety
/// As [`addressed`].
unsafe fn guarded_activation_of<'a>(
    context: *mut RexxMethodContext_,
    variable: Option<&[u8]>,
    need: Need,
) -> Option<Reached<'a>> {
    loop {
        // SAFETY: as `addressed`.
        let reached = unsafe { activation_for(context, need) }?;
        let gives_back = reached.held.took();
        let reserve = (reached.conversion().host).reserve_guard(variable, gives_back);
        match reserve {
            crate::values::GuardReserve::Ready => return Some(reached),
            crate::values::GuardReserve::Refused => return None,
            crate::values::GuardReserve::Wait(granted) => {
                drop(reached);
                // The host drops the other side, and gives nothing.
                let _ = granted.wait();
            }
        }
    }
}

/// [`activation_of`] for the context-variable members, with the host frame
/// of the call the context was handed to where that call is not the
/// innermost one: the members then reach that call's caller.
///
/// # Safety
/// As [`addressed`].
unsafe fn variables_of<'a, C: CallLinked>(context: *mut C) -> Option<(Reached<'a>, Option<u64>)> {
    // SAFETY: as `addressed`.
    unsafe { variables_for(context, Need::Data) }
}

/// What [`variables_of`] answers, for `need`.
///
/// # Safety
/// As [`addressed`].
unsafe fn variables_for<'a, C: CallLinked>(
    context: *mut C,
    need: Need,
) -> Option<(Reached<'a>, Option<u64>)> {
    // SAFETY: as `addressed`.
    match unsafe { addressed(context, need) } {
        Addressed::Here(activation, frame) => Some((activation, frame)),
        Addressed::Elsewhere(running, _) => {
            raise_invalid_thread(&running);
            None
        }
        Addressed::Refused => None,
    }
}

/// The activation of the innermost native call in flight, reached through a
/// thread context. Where that call runs elsewhere, the call to be given 98.983
/// is given it, and the member does nothing (`None`), the throw coming before
/// the member runs.
///
/// # Panics
/// Where no native call is in flight the process aborts: an extension's
/// destructor calling `WholeNumberToObject` through a thread context it kept,
/// run once the interpreter has terminated, ends at rc 134 with a `terminate
/// called after throwing an instance of ...` abort. The caller is an `extern
/// "C"` frame, so the panic aborts.
///
/// # Safety
/// `context` is a thread context a [`ThreadContext`] handed out, some clone
/// of which is alive, or a kept one, as every context
/// [`attach_thread`] answers is while its thread is attached. A caller holding the innermost call's conversion state on its
/// own activity is caught by its `RefCell`, a panic.
unsafe fn innermost_activation<'a, 'c: 'a>(
    room: &'a mut Room<'c, 'a>,
    context: *mut RexxThreadContext_,
    slot: &str,
) -> Option<Reached<'a>> {
    // SAFETY: as the caller guarantees.
    unsafe { innermost_for(room, context, slot, Need::Data) }
}

/// [`innermost_activation`] for a member that may run Rexx code, load a
/// package or library, or wait.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn innermost_to_run<'a, 'c: 'a>(
    room: &'a mut Room<'c, 'a>,
    context: *mut RexxThreadContext_,
    slot: &str,
) -> Option<Reached<'a>> {
    // SAFETY: as the caller guarantees.
    unsafe { innermost_for(room, context, slot, Need::Run) }
}

/// What [`innermost_activation`] and [`innermost_to_run`] answer, for `need`.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn innermost_for<'a, 'c: 'a>(
    room: &'a mut Room<'c, 'a>,
    context: *mut RexxThreadContext_,
    slot: &str,
    need: Need,
) -> Option<Reached<'a>> {
    // SAFETY: as the caller guarantees.
    match unsafe { reached(context, slot, need, Some(room)) } {
        Addressed::Here(innermost, _) => Some(innermost),
        Addressed::Elsewhere(running, _) => {
            raise_invalid_thread(&running);
            None
        }
        Addressed::Refused => None,
    }
}

/// [`innermost_activation`] for a member that works on `object`, and for an
/// instance of the built-in class `id` runs none of its methods.
///
/// Any other object can run its own: 98.901 names it by its `OBJECTNAME`, a
/// `Directory` given for a `StringTable` runs the methods set in it, and a
/// conversion asks the object for its string. For one of those a baton taken for
/// values is given back, and the answer is [`innermost_to_run`]'s. A member whose
/// thread had the baton, or took it back by itself, made no request that could be
/// held back, so its object is not looked at.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn innermost_on<'a, 'c: 'a>(
    rooms: &'a mut [Room<'c, 'a>; 2],
    context: *mut RexxThreadContext_,
    slot: &str,
    object: RexxObjectPtr,
    id: &'static str,
) -> Option<Reached<'a>> {
    // SAFETY: as the caller guarantees.
    unsafe {
        innermost_when(rooms, context, slot, |activation| {
            activation.is_other_than(object, id)
        })
    }
}

/// Like `innermost_on`, but where the operation's ability to run code also
/// depends on which conversion its caller asks for.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn innermost_when<'a, 'c: 'a>(
    [room, room_to_run]: &'a mut [Room<'c, 'a>; 2],
    context: *mut RexxThreadContext_,
    slot: &str,
    may_run: impl FnOnce(&Activation<'_>) -> bool,
) -> Option<Reached<'a>> {
    // SAFETY: as the caller guarantees.
    let reached = unsafe { innermost_activation(room, context, slot) }?;
    if !reached.held.was_served() || !may_run(&reached) {
        return Some(reached);
    }
    drop(reached);
    // SAFETY: as the caller guarantees.
    unsafe { innermost_to_run(room_to_run, context, slot) }
}

/// Gives `running` 98.983 for a member reached through a context whose call
/// runs elsewhere, unless it already holds a condition: it is raised against
/// that other activity, so a condition the running call raised itself is the
/// one it ends with. A call whose conversion state is held, by its own thread
/// waiting in a callback, or whose activity abandoned it, records it.
fn raise_invalid_thread(running: &Reached<'_>) {
    if running.abandoned || running.is_busy() {
        if running.pending().is_none() {
            running.stick(INVALID_THREAD);
        }
        return;
    }
    if !running.check_condition() {
        running.raise_syntax(INVALID_THREAD);
    }
}

/// Runs `send`, a send member's body through `context`, again for as long as
/// the interpreter asked it to give the baton back and send again
/// ([`ThreadContext::ask_retry`]), answering the last answer. Each run's room
/// has dropped, so the baton is given back, before the next takes it.
///
/// Where [`retries_here`] says no, `send` runs once and touches neither cell:
/// the interpreter asks only an attached activity's member to send again, and
/// a thread foreign to the context is refused before it sends, while the
/// context's own thread may be writing the cells.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn retrying(
    context: *mut RexxThreadContext_,
    mut send: impl FnMut() -> RexxObjectPtr,
) -> RexxObjectPtr {
    // SAFETY: as the caller guarantees.
    if !unsafe { retries_here(context) } {
        return send();
    }
    loop {
        let answer = {
            // Restored however the run ends, so that no member outside this
            // one is asked to send again. A member nested in the send, through
            // a native call's context, restores what it found.
            // SAFETY: as below.
            let _retryable = unsafe { Retryable::open(context) };
            send()
        };
        // SAFETY: as the caller guarantees, `context` came from a live
        // `ThreadContext` or is kept, and its wrapper's `owner` is its
        // `Innermost`; the reference covers only the cell, which only the
        // context's own threads reach, one at a time ([`retries_here`]).
        let cell = unsafe { innermost_of(context) };
        if !cell.is_some_and(|cell| cell.retry.replace(false)) {
            return answer;
        }
    }
}

/// Whether `context` is this thread's own: the thread is attached to it, or
/// runs a native call on it. Only such a thread reaches a member's `Here`
/// ([`reached`]: `attached_call` needs the attach, `Here` the call). Decided
/// from this thread's own records and the context's `owner`, written before
/// its address is handed out, so it reads nothing another thread writes.
///
/// Several threads can each be a context's own: after the interpreter ends,
/// `AttachThread` attaches every thread that asks to the kept root
/// ([`attach_thread`]), so a cell this answer alone guards is not one
/// thread's ([`retries_here`]).
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn own_here(context: *mut RexxThreadContext_) -> bool {
    // SAFETY: as the caller guarantees, `context` came from a live
    // `ThreadContext` or is kept, and its wrapper's `owner` is its
    // `Innermost`. Only the address is compared; no reference is formed.
    let cell = unsafe { owner_in::<RexxThreadContext_, Innermost>(context) }.cast_const();
    attached_here(context.addr()) || calls_here().any(|entry| std::ptr::eq(entry.innermost, cell))
}

/// Whether this thread may reach [`Innermost::retryable`] and
/// [`Innermost::retry`] of `context`: the context is an attached activity's,
/// which `build_attached` built for one thread, and this thread is its own
/// ([`own_here`]). That is the attached thread, or a pool thread running a
/// native call of the activity. They take turns: the attached thread's
/// callback lends the baton and waits while the pool thread runs the call,
/// and gets it back when the call ends. The interpreter asks only an attached
/// activity to send
/// again, so on any other context, the kept root among them, which several
/// threads can be attached to at once, the cells are left alone. Any other
/// thread's callback through an attached activity's context, from a thread
/// running none of its calls or through a kept context from another call,
/// comes at any time, unordered with the context's own thread, so it leaves
/// them alone too.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn retries_here(context: *mut RexxThreadContext_) -> bool {
    // SAFETY: as the caller guarantees, `context` came from a live
    // `ThreadContext` or is kept, and its wrapper's `owner` is its
    // `Innermost`. The reference covers only `attached`, written before the
    // context's address is handed out, and ends with the statement.
    let attached = unsafe { innermost_of(context) }.is_some_and(|cell| cell.attached.get());
    // SAFETY: as the caller guarantees.
    attached && unsafe { own_here(context) }
}

/// A run of [`retrying`]'s send through `context`, during which the
/// interpreter may ask the member to send again. Dropping it restores what
/// the context answered before.
struct Retryable {
    context: *mut RexxThreadContext_,
    was: bool,
}

impl Retryable {
    /// # Safety
    /// As [`retrying`], for as long as the answer lives, which it does on
    /// this thread, one of the context's own ([`retries_here`]).
    unsafe fn open(context: *mut RexxThreadContext_) -> Self {
        // SAFETY: as the caller guarantees, `context` came from a live
        // `ThreadContext` or is kept, and its wrapper's `owner` is its
        // `Innermost`, and this thread is one of the context's own, which
        // reach the cell one at a time ([`retries_here`]). The reference
        // covers only the cell and ends with the statement.
        let was = unsafe { innermost_of(context) }.is_some_and(|cell| cell.retryable.replace(true));
        Self { context, was }
    }
}

impl Drop for Retryable {
    fn drop(&mut self) {
        // SAFETY: as in `open`, whose caller keeps the context live while
        // this lives, on the thread that opened it.
        if let Some(cell) = unsafe { innermost_of(self.context) } {
            cell.retryable.set(self.was);
        }
    }
}

/// What a member reached through a context of another activity's call answers:
/// what the stubs answer on their failure paths.
pub(crate) trait Nothing {
    fn nothing() -> Self;
}

impl Nothing for () {
    fn nothing() -> Self {}
}

impl<T> Nothing for *mut T {
    fn nothing() -> Self {
        std::ptr::null_mut()
    }
}

impl<T> Nothing for *const T {
    fn nothing() -> Self {
        std::ptr::null()
    }
}

impl Nothing for usize {
    fn nothing() -> Self {
        0
    }
}

impl Nothing for isize {
    fn nothing() -> Self {
        0
    }
}

/// The activation an [`innermost_activation`] answered, or a return of
/// [`Nothing`] from the member where it answered none.
macro_rules! or_nothing {
    ($activation:expr) => {
        match $activation {
            Some(activation) => activation,
            None => return crate::ffi::Nothing::nothing(),
        }
    };
}

/// The innermost native call of `context`'s activity, under the baton: `Here`
/// where it is the call this thread runs; else `Elsewhere`, with the call to
/// be given 98.983, which is this thread's own call, or, on a thread running
/// none, that innermost call. A callback through an attached activity's
/// context opens its entry in `room` ([`attached_call`]).
///
/// # Panics
/// Where no native call is in flight on `context`.
///
/// # Safety
/// As [`innermost_activation`].
unsafe fn reached<'a, 'c: 'a>(
    context: *mut RexxThreadContext_,
    slot: &str,
    need: Need,
    room: Option<&'a mut Room<'c, 'a>>,
) -> Addressed<'a> {
    // SAFETY: the caller guarantees `context` came from a live
    // `ThreadContext` or is kept, and its wrapper's `owner` is its
    // `Innermost`, a field of the same allocation. `owner_of` bounds no
    // lifetime, and `'c` is the lifetime of the room the member declares in
    // its own frame, or shorter where it passes none. A context some clone
    // keeps alive is alive for the member's length, as the caller guarantees,
    // and a kept one's state outlasts a member that found it ([`Kept`]), so
    // `'c` ends before the allocation can.
    let Some(cell): Option<&'c Innermost> = (unsafe { innermost_of(context) }) else {
        return Addressed::Refused;
    };
    if attached_here(context.addr())
        && !calls_here().any(|entry| std::ptr::eq(entry.innermost, cell))
    {
        return attached_call(context, cell, slot, room);
    }
    // SAFETY: a call in flight on this thread outlives the callback it makes.
    let calling = unsafe { current_calling().cast::<Entered<'a>>().as_ref() };
    // An attached thread with no call on the target already took its own
    // entry above. Otherwise a call of a different interpreter cannot read
    // this target's cells under its own baton. Raise against its own call.
    if let Some(calling) = calling
        && calling.innermost.instance != cell.instance
    {
        // SAFETY: the calling activation remains entered on this thread.
        let running = unsafe { &*calling.activation.cast::<Activation<'a>>() };
        let held = running.hold_baton(need);
        return Addressed::Elsewhere(Reached::checked(running, held), None);
    }
    // A foreign host callback on an explicit root gets the same base
    // activation as an attached callback, but its member refuses with the
    // invalid-thread error. The helper takes its own lifetime-bound hold.
    if calling.is_none() && cell.root_admission.get().is_some() {
        return match attached_call(context, cell, slot, room) {
            Addressed::Here(reached, frame) => Addressed::Elsewhere(reached, frame),
            other => other,
        };
    }
    // An attached activity's context reached from a thread running no call,
    // and not attached to it, is one its thread detached from, or detached
    // from twice, or never had: the activity may have ended, or the context
    // be another thread's now ([`build_attached`]), so nothing is asked of
    // the interpreter.
    if calling.is_none() && cell.attached.get() {
        return Addressed::Refused;
    }
    let held = match calling {
        Some(calling) => {
            // SAFETY: as for `calling`; the activation is borrowed for as
            // long as its call is in flight.
            unsafe { &*calling.activation.cast::<Activation<'a>>() }.hold_baton(need)
        }
        None => match &cell.requester {
            Some(requester) if requester.refuses_foreign() => return Addressed::Refused,
            Some(requester) => {
                match crate::values::BatonHold::take_for(&**requester, context.addr()) {
                    Some(held) => held,
                    None => return Addressed::Refused,
                }
            }
            None => crate::values::BatonHold::none(),
        },
    };
    // Read with the baton held: a thread writes the cell only on the baton.
    let innermost = cell.call.get();
    // An attached activity idle between its callbacks has no call for a
    // member reached from another activity's call to act on.
    if innermost.is_null() && (calling.is_some() && cell.retired.get() || cell.attached.get()) {
        return Addressed::Refused;
    }
    if innermost.is_null() && cell.root_admission.get().is_some() {
        if cell.reaching().closed() {
            return Addressed::Refused;
        }
        if let Some(calling) = calling {
            // SAFETY: calling remains entered on this thread.
            let running = unsafe { &*calling.activation.cast::<Activation<'a>>() };
            return Addressed::Elsewhere(Reached::checked(running, held), None);
        }
        return Addressed::Refused;
    }
    // A root call that `Terminate` has closed may have ended while the
    // interpreter still runs: a callback then finds no call, and is refused as
    // one after `Terminate` is.
    if innermost.is_null() && cell.reaching().closed() {
        return Addressed::Refused;
    }
    assert!(
        !innermost.is_null(),
        "RexxThreadInterface.{slot} was called with no native call in flight"
    );
    // SAFETY: a non-null pointer is an entry linked from the cell until its
    // drop: a call `ThreadContext::enter` is running, or a callback's entry in
    // a `Room` on an attached thread's stack ([`open_attached`]), whose member
    // runs. Either borrows its activation for as long as the pointer is
    // there. The reference is shared, as in `addressed`.
    let innermost = unsafe { &*(*innermost).activation.cast::<Activation<'a>>() };
    debug_assert!(
        innermost.baton_held(),
        "a callback read the interpreter's state without the baton"
    );
    let here = calls_here().any(|entry| std::ptr::eq(entry.innermost, cell));
    let Some(calling) = calling else {
        // The call runs on another thread, which must not end it under this
        // callback ([`RootAdmission::close`]).
        let Some(reach) = cell.reaching().enter() else {
            return Addressed::Refused;
        };
        return Addressed::Elsewhere(Reached::checked(innermost, held).reaching(reach), None);
    };
    // SAFETY: as above.
    let running = unsafe { &*calling.activation.cast::<Activation<'a>>() };
    debug_assert!(!running.is_busy(), "{CALLING_IDLE}");
    let running_reached = Reached::checked(running, held);
    if running_reached.abandoned {
        return Addressed::Elsewhere(running_reached, None);
    }
    if here && std::ptr::eq(innermost, running) {
        Addressed::Here(
            Reached {
                activation: innermost,
                ..running_reached
            },
            None,
        )
    } else {
        Addressed::Elsewhere(running_reached, None)
    }
}

/// The innermost call of `cell`'s activity, reached from a thread attached to
/// its context that runs none of its calls: the attached thread acts as that
/// call, as the attached thread is its activity, under the baton the context's
/// requester takes. An attached activity's context with no call in flight
/// opens an entry in `room` for the member's length ([`open_attached`]). With
/// no room, or where the host refuses the callback
/// ([`crate::values::Baton::refuses_foreign`]), the member does nothing.
///
/// # Panics
/// Where no native call of the activity is in flight and the context is no
/// attached activity's, as [`reached`].
fn attached_call<'a, 'c: 'a>(
    context: *mut RexxThreadContext_,
    cell: &'c Innermost,
    slot: &str,
    room: Option<&'a mut Room<'c, 'a>>,
) -> Addressed<'a> {
    let held = match &cell.requester {
        Some(requester) if requester.refuses_foreign() => return Addressed::Refused,
        // The interpreter has ended, or ended while this thread waited.
        Some(requester) => match crate::values::BatonHold::take_for(&**requester, context.addr()) {
            Some(held) => held,
            None => return Addressed::Refused,
        },
        None => crate::values::BatonHold::none(),
    };
    let innermost = cell.call.get();
    // The root is its own native base, not a recyclable attached activity.
    if innermost.is_null() && cell.root_admission.get().is_some() {
        return match (room, &cell.requester, cell.reaching().enter()) {
            (Some(room), Some(requester), Some(reach)) => Addressed::Here(
                open_attached(room, cell, &**requester, held, Some(reach)),
                None,
            ),
            _ => Addressed::Refused,
        };
    }
    if innermost.is_null() && cell.attached.get() {
        return match (room, &cell.requester) {
            (Some(room), Some(requester)) => {
                Addressed::Here(open_attached(room, cell, &**requester, held, None), None)
            }
            _ => Addressed::Refused,
        };
    }
    // As in `reached`: the root call `Terminate` closed may have ended.
    if innermost.is_null() && cell.reaching().closed() {
        return Addressed::Refused;
    }
    assert!(
        !innermost.is_null(),
        "RexxThreadInterface.{slot} was called with no native call in flight"
    );
    // SAFETY: a non-null pointer is an entry linked from the cell until its
    // drop, with the baton held so its owner cannot unlink it here. A
    // foreign caller on an explicit root can find a lexical Room here; the
    // foreign path in reached maps this to Elsewhere. Invalid-thread handling
    // never runs Rexx or gives up the baton, so it cannot outlive this entry.
    // An attached context's Room is otherwise reached only by its own thread.
    let innermost = unsafe { &*(*innermost).activation.cast::<Activation<'a>>() };
    // As in `reached`: the call runs on another thread.
    let Some(reach) = cell.reaching().enter() else {
        return Addressed::Refused;
    };
    Addressed::Here(Reached::checked(innermost, held).reaching(reach), None)
}

/// Room in a member's own frame for the native entry a callback through an
/// attached activity's context opens (`r[native.threads.attach]`): the entry
/// lasts as long as the member, on the calling thread's stack, and runs
/// against an activation of its own, whose baton is the context's requester
/// and whose host is the one lent with it. Its C strings and buffer strings
/// are the context's, which outlive the member until the thread detaches. The
/// fields drop in order: unlink the entry, drop the activation, and give
/// up the pool borrow while the baton is still held. Then release the baton,
/// end an attached activity that detached during the member, and finally
/// leave the explicit root's reach count. In particular a foreign root
/// callback may open another Room after this one releases the baton, and
/// Terminate may clear the root pool after this count reaches zero.
pub(crate) struct Room<'c, 'p> {
    entered: Option<Entered<'c>>,
    activation: Option<Activation<'p>>,
    strings: Option<RoomStrings<'c>>,
    held: Option<crate::values::BatonHold<'c>>,
    ending: Option<Ending<'c>>,
    root_reach: Option<Reach<'c>>,
}

/// A Room borrows the context's copies, either the existing attached
/// context's cell or the explicitly owned root's mutex. The latter gives
/// the independent lifecycle owner a safe retained pool, with no pointer
/// through the C context needed at its close.
enum RoomStrings<'c> {
    Attached(std::cell::RefMut<'c, crate::values::CStringPool>),
    Root(std::sync::MutexGuard<'c, RootCopies>),
}

impl Room<'_, '_> {
    /// An empty room, which a member that reaches no attached activity's
    /// context leaves empty.
    fn new() -> Self {
        Room {
            entered: None,
            activation: None,
            strings: None,
            held: None,
            ending: None,
            root_reach: None,
        }
    }

    /// The rooms of a member that may take the baton twice ([`innermost_on`]).
    fn pair() -> [Self; 2] {
        [Room::new(), Room::new()]
    }
}

/// The attached activity's context a [`Room`] opened an entry on, whose
/// activity ends when the room drops where its thread detached from it while
/// the entry was open ([`Innermost::detaching`]).
struct Ending<'c>(&'c Innermost);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        if self.0.detaching.replace(false) {
            end_attached(self.0);
        }
    }
}

/// Opens the entry of a callback through `cell`, an attached activity's
/// context with no call in flight, in `room`, under the baton `held` that
/// `requester` took: the attached activity is the host's running one while
/// the member runs, its base native frame holds the references the member
/// makes, and the context's string pool the strings.
fn open_attached<'a, 'c: 'a>(
    room: &'a mut Room<'c, 'a>,
    cell: &'c Innermost,
    requester: &'c (dyn Baton + Send + Sync),
    held: crate::values::BatonHold<'c>,
    reach: Option<Reach<'c>>,
) -> Reached<'a> {
    let Room {
        entered,
        held: kept,
        activation,
        strings,
        ending,
        root_reach,
    } = room;
    // Make the room responsible for the reach before any of its fields
    // borrow state. It outlives the return value Reached, which drops
    // before the Room, including on early return or unwind.
    if cell.root_admission.get().is_some() {
        assert!(reach.is_some());
        *root_reach = reach;
    } else {
        assert!(reach.is_none());
        *ending = Some(Ending(cell));
    }
    *kept = Some(held);
    let strings = strings.insert(match cell.root_admission.get() {
        Some(root) => RoomStrings::Root(lock(&root.copies)),
        None => RoomStrings::Attached(cell.strings.borrow_mut()),
    });
    let host = crate::values::HostRef::through(requester);
    let activation: &'a Activation<'a> = activation.insert(match strings {
        RoomStrings::Attached(strings) => {
            Activation::new(crate::values::Conversion { host, strings })
        }
        RoomStrings::Root(copies) => {
            let RootCopies {
                strings,
                conditions,
            } = &mut **copies;
            let root = cell.root_admission.get().expect("the root owns its copies");
            Activation::new_root(
                crate::values::Conversion { host, strings },
                conditions,
                root.frame,
            )
        }
    });
    if cell.attached.get() {
        activation.keep_pool();
    }
    entered.insert(Entered::new(cell, activation)).link();
    Reached::checked(activation, crate::values::BatonHold::none())
}

///
/// # Safety
/// A non-null `name` is a NUL-terminated string that outlives the call.
unsafe fn name_of<'a>(name: CSTRING) -> Option<&'a [u8]> {
    if name.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees a non-null `name` is a live
    // NUL-terminated string; the extension's own literal is one.
    Some(unsafe { CStr::from_ptr(name) }.to_bytes())
}

/// # Safety
/// `context` is a method context a [`Contexts`] handed out, used during the
/// call it was handed to, and a non-null `name` is a NUL-terminated string.
unsafe extern "C" fn set_object_variable(
    context: *mut RexxMethodContext_,
    name: CSTRING,
    value: RexxObjectPtr,
) {
    // SAFETY: the caller guarantees the context and the name, and
    // `invoke::method` holds no conversion state across the call the context
    // was handed to.
    let name = unsafe { name_of(name) };
    // SAFETY: as above.
    let reached =
        unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Data) };
    let (Some(activation), Some(name)) = (reached, name) else {
        return;
    };
    activation.set_object_variable(name, value);
}

/// # Safety
/// As [`set_object_variable`].
unsafe extern "C" fn drop_object_variable(context: *mut RexxMethodContext_, name: CSTRING) {
    // SAFETY: as `set_object_variable`.
    let name = unsafe { name_of(name) };
    // SAFETY: as `set_object_variable`.
    let reached =
        unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Data) };
    let (Some(activation), Some(name)) = (reached, name) else {
        return;
    };
    activation.drop_object_variable(name);
}

/// # Safety
/// `context` is a thread context a live [`ThreadContext`] handed out, or one
/// [`attach_thread`] answered.
unsafe extern "C" fn whole_number_to_object(
    context: *mut RexxThreadContext_,
    value: wholenumber_t,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: the caller guarantees the context, and `invoke::call` and
    // `invoke::hook` hold no conversion state across the call they make.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "WholeNumberToObject") })
        .whole_number(value)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn string_data(
    context: *mut RexxThreadContext_,
    string: RexxStringObject,
) -> CSTRING {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "StringData") })
        .string_data(string.cast())
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn string_length(
    context: *mut RexxThreadContext_,
    string: RexxStringObject,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "StringLength") })
        .string_length(string.cast())
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn new_pointer(
    context: *mut RexxThreadContext_,
    value: POINTER,
) -> RexxPointerObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "NewPointer") })
        .new_pointer(value)
        .cast()
}

/// `InterpreterVersion`,
/// which reads nothing through the instance.
extern "C" fn interpreter_version(_instance: *mut RexxInstance_) -> usize {
    usize::try_from(crate::load::CURRENT_INTERPRETER_VERSION)
        .expect("the interpreter version is positive")
}

/// `LanguageLevel`, which
/// reads nothing through the instance.
extern "C" fn language_level(_instance: *mut RexxInstance_) -> usize {
    crate::load::CURRENT_LANGUAGE_LEVEL
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn double_to_object_with_precision(
    context: *mut RexxThreadContext_,
    value: f64,
    precision: usize,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "DoubleToObjectWithPrecision") })
        .double_object(value, precision)
}

/// # Safety
/// `context` is a call context a [`Contexts`] handed out, used during the
/// call it was handed to.
unsafe extern "C" fn get_context_digits(context: *mut RexxCallContext_) -> stringsize_t {
    // SAFETY: the caller guarantees the context, and `invoke::routine` holds no
    // conversion state across the call it was handed to.
    unsafe { numeric_of(context) }.digits
}

/// # Safety
/// As [`get_context_digits`].
unsafe extern "C" fn get_context_fuzz(context: *mut RexxCallContext_) -> stringsize_t {
    // SAFETY: as `get_context_digits`.
    unsafe { numeric_of(context) }.fuzz
}

/// # Safety
/// As [`get_context_digits`].
unsafe extern "C" fn get_context_form(context: *mut RexxCallContext_) -> logical_t {
    // SAFETY: as `get_context_digits`.
    logical_t::from(unsafe { numeric_of(context) }.engineering)
}

/// The `NUMERIC` settings `context` reports. A context another activity's
/// call kept reports that activity's top frame's ([`Surface::kept_numeric`]);
/// where no live call has its frame, the running call is given 98.983 and
/// the settings are zero.
///
/// [`Surface::kept_numeric`]: crate::callbacks::Surface::kept_numeric
///
/// # Safety
/// As [`addressed`].
unsafe fn numeric_of(context: *mut RexxCallContext_) -> crate::values::Numeric {
    // SAFETY: as `addressed`.
    match unsafe { addressed(context, Need::Data) } {
        Addressed::Here(activation, _) => activation.numeric(),
        Addressed::Elsewhere(running, frame) => (!running.is_busy() && !running.abandoned)
            .then(|| running.kept_numeric(frame))
            .flatten()
            .unwrap_or_else(|| {
                raise_invalid_thread(&running);
                crate::values::Numeric {
                    digits: 0,
                    fuzz: 0,
                    engineering: false,
                }
            }),
        Addressed::Refused => crate::values::Numeric {
            digits: 0,
            fuzz: 0,
            engineering: false,
        },
    }
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn raise_exception0(context: *mut RexxThreadContext_, number: usize) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "RaiseException0") })
        .raise_syntax(number);
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn raise_exception1(
    context: *mut RexxThreadContext_,
    number: usize,
    first: RexxObjectPtr,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "RaiseException1") }).raise_with(
        "RexxThreadInterface.RaiseException1",
        number,
        &[first],
    );
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn raise_exception2(
    context: *mut RexxThreadContext_,
    number: usize,
    first: RexxObjectPtr,
    second: RexxObjectPtr,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "RaiseException2") }).raise_with(
        "RexxThreadInterface.RaiseException2",
        number,
        &[first, second],
    );
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn raise_exception(
    context: *mut RexxThreadContext_,
    number: usize,
    substitutions: RexxArrayObject,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "RaiseException") })
        .raise_with_array(number, substitutions.cast());
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `name` is NUL-terminated.
unsafe extern "C" fn raise_condition(
    context: *mut RexxThreadContext_,
    name: CSTRING,
    description: RexxStringObject,
    additional: RexxObjectPtr,
    result: RexxObjectPtr,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation =
        or_nothing!(unsafe { innermost_activation(&mut room, context, "RaiseCondition") });
    // SAFETY: the caller guarantees the terminator.
    let name = unsafe { name_of(name) }.unwrap_or_default();
    activation.raise_condition(name, description.cast(), additional, result);
}

/// The payload a `Throw` member unwinds the extension with, which the call's
/// boundary (`load::call_stub`) accepts and nothing else carries.
pub(crate) struct Thrown;

/// Leaves the extension as the `Throw` stubs do, by unwinding: the condition is
/// already recorded, and the call answers once the unwind reaches its boundary.
fn unwind() -> ! {
    std::panic::resume_unwind(Box::new(Thrown))
}

/// Runs a `Throw` member's `record`, then [`unwind`]s where it answered
/// true.
///
/// # Panics
/// Never: a panic in `record` is a defect, and the process aborts here, as an
/// `extern "C"` slot's does, rather than unwind it through the extension.
fn throw_after(record: impl FnOnce() -> bool) {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(record)) {
        Ok(true) => unwind(),
        Ok(false) => {}
        Err(_) => std::process::abort(),
    }
}

/// A `Throw` member's body: `record` through the activation `context`
/// addresses ([`activation_for`]), then out of the extension by [`unwind`],
/// whose boundary is the call running on this thread. Where the context's
/// call runs elsewhere the member returns instead, having given that call
/// 98.983 (`r[native.threads.context.deviation.19]`): this thread may run no
/// call at all, or another call that is not the one to end. A context whose
/// own call runs on this thread, though its activity abandoned it, still
/// unwinds to that call's boundary.
///
/// # Safety
/// As [`activation_of`].
unsafe fn throw_through<'a, C: CallLinked>(
    context: *mut C,
    need: Need,
    record: impl FnOnce(Reached<'a>),
) {
    throw_after(|| {
        // SAFETY: as the caller guarantees.
        if let Some(activation) = unsafe { activation_for(context, need) } {
            record(activation);
            return true;
        }
        // SAFETY: as the caller guarantees.
        unsafe { own_call_here(context) }
    });
}

/// Whether `context`'s own call is the one in flight on this thread.
///
/// # Safety
/// As [`addressed`].
unsafe fn own_call_here<C: CallLinked>(context: *mut C) -> bool {
    // SAFETY: as `addressed`, which reads the same owner.
    let own = unsafe { owner_of::<C, Activation<'static>>(context) };
    let calling = current_calling();
    // SAFETY: a non-null `CALLING` is a call in flight on this thread.
    unsafe { calling.as_ref() }
        .is_some_and(|calling| std::ptr::eq(calling.activation, own.cast_const()))
}

/// Runs `load`, a member's whole body that may run package hooks, and
/// answers what it answered, or [`unwind`]s where one of the hooks was left
/// by a `Throw`.
///
/// # Panics
/// Never: any other panic is a defect, and the process aborts here, as in
/// [`throw_after`], rather than unwind it through the extension.
fn loading<R>(load: impl FnOnce() -> R) -> R {
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::load::noting_hook_throws(load)
    }));
    let Ok((answered, threw)) = ran else {
        std::process::abort();
    };
    if threw {
        unwind();
    }
    answered
}

/// `ThrowException0`: [`raise_exception0`], then out of the extension.
///
/// # Safety
/// As [`activation_of`].
unsafe extern "C-unwind" fn throw_exception0<C: CallLinked>(context: *mut C, number: usize) {
    // SAFETY: as the caller guarantees.
    unsafe {
        throw_through(context, Need::Data, |activation| {
            activation.raise_syntax(number)
        })
    };
}

/// `ThrowException1`: [`raise_exception1`], then out of the extension.
///
/// # Safety
/// As [`activation_of`].
unsafe extern "C-unwind" fn throw_exception1<C: CallLinked>(
    context: *mut C,
    number: usize,
    first: RexxObjectPtr,
) {
    // SAFETY: as the caller guarantees.
    unsafe {
        throw_through(context, Need::Run, |activation| {
            activation.raise_with(C::THROW[1], number, &[first]);
        });
    }
}

/// `ThrowException2`: [`raise_exception2`], then out of the extension.
///
/// # Safety
/// As [`activation_of`].
unsafe extern "C-unwind" fn throw_exception2<C: CallLinked>(
    context: *mut C,
    number: usize,
    first: RexxObjectPtr,
    second: RexxObjectPtr,
) {
    // SAFETY: as the caller guarantees.
    unsafe {
        throw_through(context, Need::Run, |activation| {
            activation.raise_with(C::THROW[2], number, &[first, second]);
        });
    }
}

/// `ThrowException`: [`raise_exception`], then out of the extension.
///
/// # Safety
/// As [`activation_of`].
unsafe extern "C-unwind" fn throw_exception<C: CallLinked>(
    context: *mut C,
    number: usize,
    substitutions: RexxArrayObject,
) {
    // SAFETY: as the caller guarantees.
    unsafe {
        throw_through(context, Need::Run, |activation| {
            activation.raise_with_array(number, substitutions.cast());
        });
    }
}

/// `ThrowCondition`: [`raise_condition`], then out of the extension.
///
/// # Safety
/// As [`activation_of`], and a non-null `name` is NUL-terminated.
unsafe extern "C-unwind" fn throw_condition<C: CallLinked>(
    context: *mut C,
    name: CSTRING,
    description: RexxStringObject,
    additional: RexxObjectPtr,
    result: RexxObjectPtr,
) {
    // SAFETY: as the caller guarantees, the terminator included.
    unsafe {
        throw_through(context, Need::Data, |activation| {
            let name = name_of(name).unwrap_or_default();
            activation.raise_condition(name, description.cast(), additional, result);
        });
    }
}

/// `Throw`: the condition thrown where the native code was called, or the
/// error its arguments are, then out of the extension
/// (`r[native.calls.throw]`).
///
/// # Safety
/// As [`activation_of`], and a non-null `name` is NUL-terminated.
unsafe extern "C-unwind" fn throw<C: CallLinked>(
    context: *mut C,
    name: CSTRING,
    rc: RexxObjectPtr,
    description: RexxStringObject,
    additional: RexxObjectPtr,
) {
    // SAFETY: as the caller guarantees, the terminator included.
    unsafe {
        throw_through(context, Need::Run, |activation| {
            let name = name_of(name);
            activation.throw(C::THROW_SLOT, name, rc, description.cast(), additional);
        });
    }
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn check_condition(context: *mut RexxThreadContext_) -> logical_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    logical_t::from(
        or_nothing!(unsafe { innermost_activation(&mut room, context, "CheckCondition") })
            .check_condition(),
    )
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn clear_condition(context: *mut RexxThreadContext_) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "ClearCondition") })
        .clear_condition();
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn get_condition_info(context: *mut RexxThreadContext_) -> RexxDirectoryObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "GetConditionInfo") })
        .condition_info()
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn display_condition(context: *mut RexxThreadContext_) -> wholenumber_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "DisplayCondition") })
        .display_condition()
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `condition` is valid for a
/// write.
unsafe extern "C" fn decode_condition_info(
    context: *mut RexxThreadContext_,
    directory: RexxDirectoryObject,
    condition: *mut RexxCondition,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation =
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "DecodeConditionInfo") });
    if condition.is_null() {
        return;
    }
    let decoded = activation.decode_condition(directory.cast());
    let written = decoded.map_or(
        RexxCondition {
            code: 0,
            rc: 0,
            position: 0,
            conditionName: std::ptr::null_mut(),
            message: std::ptr::null_mut(),
            errortext: std::ptr::null_mut(),
            program: std::ptr::null_mut(),
            description: std::ptr::null_mut(),
            additional: std::ptr::null_mut(),
        },
        |decoded| RexxCondition {
            code: decoded.code,
            rc: decoded.rc,
            position: decoded.position,
            conditionName: decoded.name.cast(),
            message: decoded.message.cast(),
            errortext: decoded.errortext.cast(),
            program: decoded.program.cast(),
            description: decoded.description.cast(),
            additional: decoded.additional.cast(),
        },
    );
    // SAFETY: the caller guarantees the write.
    unsafe { condition.write(written) };
}

/// Writes `value` through `out` and answers true, or answers false for no
/// value. A null `out` is not written.
///
/// # Safety
/// A non-null `out` is valid for a write of `T`.
unsafe fn answer_through<T>(out: *mut T, value: Option<T>) -> logical_t {
    let Some(value) = value else {
        return 0;
    };
    if !out.is_null() {
        // SAFETY: the caller guarantees a non-null `out` is writable.
        unsafe { out.write(value) };
    }
    1
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn uintptr_to_object(
    context: *mut RexxThreadContext_,
    value: usize,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "UintptrToObject") })
        .unsigned_object(u64::cast_from(value))
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn intptr_to_object(
    context: *mut RexxThreadContext_,
    value: isize,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "IntptrToObject") })
        .signed_object(i64::cast_from(value))
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn string_size_to_object(
    context: *mut RexxThreadContext_,
    value: stringsize_t,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "StringSizeToObject") })
        .unsigned_object(u64::cast_from(value))
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn int64_to_object(
    context: *mut RexxThreadContext_,
    value: i64,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "Int64ToObject") })
        .signed_object(value)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn unsigned_int64_to_object(
    context: *mut RexxThreadContext_,
    value: u64,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "UnsignedInt64ToObject") })
        .unsigned_object(value)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn int32_to_object(
    context: *mut RexxThreadContext_,
    value: i32,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "Int32ToObject") })
        .signed_object(i64::from(value))
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn unsigned_int32_to_object(
    context: *mut RexxThreadContext_,
    value: u32,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "UnsignedInt32ToObject") })
        .unsigned_object(u64::from(value))
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `result` is valid for a
/// write.
unsafe extern "C" fn object_to_whole_number(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut wholenumber_t,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToWholeNumber", object, "String")
    })
    .signed_value(object, -MAX_WHOLENUMBER, MAX_WHOLENUMBER);
    // SAFETY: the caller guarantees `result`; the value is within the range,
    // and one a narrower target's `wholenumber_t` cannot hold is no answer.
    unsafe {
        answer_through(
            result,
            found.and_then(|number| isize::try_from(number).ok()),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_string_size(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut stringsize_t,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToStringSize", object, "String")
    })
    .unsigned_value(object, MAX_WHOLENUMBER.unsigned_abs());
    // SAFETY: the caller guarantees `result`; the value is within the range,
    // and one a narrower target's `stringsize_t` cannot hold is no answer.
    unsafe {
        answer_through(
            result,
            found.and_then(|number| usize::try_from(number).ok()),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_int64(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut i64,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToInt64", object, "String")
    })
    .signed_value(object, i64::MIN, i64::MAX);
    // SAFETY: the caller guarantees `result`.
    unsafe { answer_through(result, found) }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_unsigned_int64(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut u64,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(
            &mut rooms,
            context,
            "ObjectToUnsignedInt64",
            object,
            "String",
        )
    })
    .unsigned_value(object, u64::MAX);
    // SAFETY: the caller guarantees `result`.
    unsafe { answer_through(result, found) }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_int32(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut i32,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToInt32", object, "String")
    })
    .signed_value(object, i64::from(i32::MIN), i64::from(i32::MAX));
    // SAFETY: the caller guarantees `result`; the value is within the range.
    unsafe {
        answer_through(
            result,
            found.map(|number| i32::try_from(number).expect("the value is within `int32_t`")),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_unsigned_int32(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut u32,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(
            &mut rooms,
            context,
            "ObjectToUnsignedInt32",
            object,
            "String",
        )
    })
    .unsigned_value(object, u64::from(u32::MAX));
    // SAFETY: the caller guarantees `result`; the value is within the range.
    unsafe {
        answer_through(
            result,
            found.map(|number| u32::try_from(number).expect("the value is within `uint32_t`")),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_uintptr(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut usize,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToUintptr", object, "String")
    })
    .unsigned_value(object, u64::MAX);
    // SAFETY: the caller guarantees `result`; a value wider than a pointer
    // is no answer.
    unsafe {
        answer_through(
            result,
            found.and_then(|number| usize::try_from(number).ok()),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_intptr(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut isize,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToIntptr", object, "String")
    })
    .signed_value(object, i64::MIN, i64::MAX);
    // SAFETY: the caller guarantees `result`; a value wider than a pointer
    // is no answer.
    unsafe {
        answer_through(
            result,
            found.and_then(|number| isize::try_from(number).ok()),
        )
    }
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_logical(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut logical_t,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToLogical", object, "String")
    })
    .logical_value(object);
    // SAFETY: the caller guarantees `result`.
    unsafe { answer_through(result, found.map(logical_t::from)) }
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn logical_to_object(
    context: *mut RexxThreadContext_,
    value: logical_t,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "LogicalToObject") })
        .logical_object(value != 0)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn double_to_object(
    context: *mut RexxThreadContext_,
    value: f64,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "DoubleToObject") })
        .double_default_object(value)
}

/// # Safety
/// As [`object_to_whole_number`].
unsafe extern "C" fn object_to_double(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    result: *mut f64,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    let found = or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToDouble", object, "String")
    })
    .double_value(object);
    // SAFETY: the caller guarantees `result`.
    unsafe { answer_through(result, found) }
}

/// The bytes `length` long at `data`, or `None` for a null `data` with a
/// length.
///
/// # Safety
/// A non-null `data` is valid for reads of `length` bytes.
unsafe fn bytes_of<'a>(data: CSTRING, length: usize) -> Option<&'a [u8]> {
    if data.is_null() {
        return (length == 0).then_some(&[]);
    }
    // SAFETY: the caller guarantees the range is readable.
    Some(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) })
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `data` is valid for reads
/// of `length` bytes.
unsafe extern "C" fn new_string(
    context: *mut RexxThreadContext_,
    data: CSTRING,
    length: usize,
) -> RexxStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation = or_nothing!(unsafe { innermost_activation(&mut room, context, "NewString") });
    // SAFETY: the caller guarantees the range.
    match unsafe { bytes_of(data, length) } {
        Some(bytes) => activation.string_object(bytes).cast(),
        None => std::ptr::null_mut(),
    }
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `text` is NUL-terminated.
unsafe extern "C" fn new_string_from_asciiz(
    context: *mut RexxThreadContext_,
    text: CSTRING,
) -> RexxStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation =
        or_nothing!(unsafe { innermost_activation(&mut room, context, "NewStringFromAsciiz") });
    // SAFETY: the caller guarantees the terminator.
    match unsafe { name_of(text) } {
        Some(bytes) => activation.string_object(bytes).cast(),
        None => std::ptr::null_mut(),
    }
}

/// The code a descriptor declares, its value read as that code's member,
/// and the bytes a `CSTRING` value points at.
///
/// # Safety
/// `descriptor` is valid for reads, and the member its type names was
/// written; a `CSTRING` value that is not null is NUL-terminated.
unsafe fn described(descriptor: *const ValueDescriptor) -> (u16, Value, Option<Vec<u8>>) {
    // SAFETY: the caller guarantees the read.
    let descriptor = unsafe { &*descriptor };
    let declared = descriptor.r#type;
    let Some(repr) = crate::values::repr(declared) else {
        return (declared, Value::Omitted, None);
    };
    // SAFETY: the caller guarantees the member `repr` names was written.
    let value = unsafe { value_of(descriptor, repr) };
    let text = match value {
        // SAFETY: the caller guarantees the terminator.
        Value::CString(text) => unsafe { name_of(text) }.map(<[u8]>::to_vec),
        _ => None,
    };
    (declared, value, text)
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `descriptor` is as
/// [`described`] asks.
unsafe extern "C" fn value_to_object(
    context: *mut RexxThreadContext_,
    descriptor: *mut ValueDescriptor,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation =
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ValueToObject") });
    if descriptor.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: the caller guarantees the descriptor.
    let (declared, value, text) = unsafe { described(descriptor) };
    activation.value_to_object(declared, value, text.as_deref())
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `descriptors` is `count`
/// descriptors, each as [`described`] asks.
unsafe extern "C" fn values_to_object(
    context: *mut RexxThreadContext_,
    descriptors: *mut ValueDescriptor,
    count: usize,
) -> RexxArrayObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation =
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ValuesToObject") });
    if descriptors.is_null() && count != 0 {
        return std::ptr::null_mut();
    }
    let described: Vec<(u16, Value, Option<Vec<u8>>)> = (0..count)
        // SAFETY: the caller guarantees `count` descriptors.
        .map(|at| unsafe { described(descriptors.add(at)) })
        .collect();
    activation.values_to_object(&described).cast()
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `descriptor` is valid for
/// reads and writes.
unsafe extern "C" fn object_to_value(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    descriptor: *mut ValueDescriptor,
) -> logical_t {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`; the caller guarantees a non-null
    // descriptor is readable. Its type is read only after reaching the context.
    let activation = or_nothing!(unsafe {
        innermost_when(&mut rooms, context, "ObjectToValue", |activation| {
            !descriptor.is_null()
                && activation.value_conversion_may_run(object, (*descriptor).r#type)
        })
    });
    if descriptor.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees the descriptor.
    let declared = unsafe { (*descriptor).r#type };
    let Some(value) = activation.object_to_value(object, declared) else {
        return 0;
    };
    let written = crate::values::descriptor(declared, Converted { value, flags: 0 });
    // SAFETY: the caller guarantees the write; only the value word changes.
    unsafe { (*descriptor).value = written.value };
    1
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn object_to_string(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> RexxStringObject {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_on(&mut rooms, context, "ObjectToString", object, "String") })
        .object_to_string(object)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn object_to_string_value(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> CSTRING {
    let mut rooms = Room::pair();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe {
        innermost_on(&mut rooms, context, "ObjectToStringValue", object, "String")
    })
    .object_to_string_value(object)
}

/// # Safety
/// As [`whole_number_to_object`], and a non-null `buffer` is valid for
/// writes of `length` bytes.
unsafe extern "C" fn string_get(
    context: *mut RexxThreadContext_,
    string: RexxStringObject,
    offset: usize,
    buffer: POINTER,
    length: usize,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    let activation = or_nothing!(unsafe { innermost_activation(&mut room, context, "StringGet") });
    let Some(bytes) = activation.string_bytes(string.cast()) else {
        return 0;
    };
    // The start is one-based.
    let start = offset.wrapping_sub(1);
    if start >= bytes.len() || buffer.is_null() {
        return 0;
    }
    let copied = length.min(bytes.len() - start);
    // SAFETY: the caller guarantees `length` writable bytes, and `copied` is
    // no more than that.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes[start..].as_ptr(), buffer.cast::<u8>(), copied);
    }
    copied
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn string_upper(
    context: *mut RexxThreadContext_,
    string: RexxStringObject,
) -> RexxStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "StringUpper") })
        .string_case(string.cast(), true)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn string_lower(
    context: *mut RexxThreadContext_,
    string: RexxStringObject,
) -> RexxStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "StringLower") })
        .string_case(string.cast(), false)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn is_string(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> logical_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    logical_t::from(
        or_nothing!(unsafe { innermost_activation(&mut room, context, "IsString") })
            .is_string(object),
    )
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn new_buffer_string(
    context: *mut RexxThreadContext_,
    length: usize,
) -> RexxBufferStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "NewBufferString") })
        .new_buffer_string(length)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn buffer_string_length(
    context: *mut RexxThreadContext_,
    string: RexxBufferStringObject,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "BufferStringLength") })
        .buffer_string_length(string.cast())
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn buffer_string_data(
    context: *mut RexxThreadContext_,
    string: RexxBufferStringObject,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "BufferStringData") })
        .buffer_string_data(string.cast())
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn finish_buffer_string(
    context: *mut RexxThreadContext_,
    string: RexxBufferStringObject,
    length: usize,
) -> RexxStringObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "FinishBufferString") })
        .finish_buffer_string(string.cast(), length)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn new_buffer(
    context: *mut RexxThreadContext_,
    length: usize,
) -> RexxBufferObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "NewBuffer") })
        .new_buffer(length)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn buffer_data(
    context: *mut RexxThreadContext_,
    buffer: RexxBufferObject,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "BufferData") })
        .buffer_data("RexxThreadInterface.BufferData", buffer.cast())
        .map_or(std::ptr::null_mut(), |(address, _)| address)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn buffer_length(
    context: *mut RexxThreadContext_,
    buffer: RexxBufferObject,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "BufferLength") })
        .buffer_data("RexxThreadInterface.BufferLength", buffer.cast())
        .map_or(0, |(_, length)| length)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn is_buffer(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> logical_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    logical_t::from(
        or_nothing!(unsafe { innermost_activation(&mut room, context, "IsBuffer") }).is_of_class(
            "RexxThreadInterface.IsBuffer",
            object,
            "Buffer",
        ),
    )
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn pointer_value(
    context: *mut RexxThreadContext_,
    pointer: RexxPointerObject,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "PointerValue") })
        .pointer_value(pointer.cast())
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn is_pointer(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> logical_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    logical_t::from(
        or_nothing!(unsafe { innermost_activation(&mut room, context, "IsPointer") }).is_of_class(
            "RexxThreadInterface.IsPointer",
            object,
            "Pointer",
        ),
    )
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn new_mutable_buffer(
    context: *mut RexxThreadContext_,
    capacity: usize,
) -> RexxMutableBufferObject {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "NewMutableBuffer") })
        .new_mutable_buffer(capacity)
        .cast()
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn mutable_buffer_data(
    context: *mut RexxThreadContext_,
    buffer: RexxMutableBufferObject,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "MutableBufferData") })
        .mutable_buffer("RexxThreadInterface.MutableBufferData", buffer.cast())
        .map_or(std::ptr::null_mut(), |(address, _, _)| address)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn mutable_buffer_length(
    context: *mut RexxThreadContext_,
    buffer: RexxMutableBufferObject,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "MutableBufferLength") })
        .mutable_buffer("RexxThreadInterface.MutableBufferLength", buffer.cast())
        .map_or(0, |(_, length, _)| length)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn mutable_buffer_capacity(
    context: *mut RexxThreadContext_,
    buffer: RexxMutableBufferObject,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "MutableBufferCapacity") })
        .mutable_buffer("RexxThreadInterface.MutableBufferCapacity", buffer.cast())
        .map_or(0, |(_, _, capacity)| capacity)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn set_mutable_buffer_length(
    context: *mut RexxThreadContext_,
    buffer: RexxMutableBufferObject,
    length: usize,
) -> usize {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "SetMutableBufferLength") })
        .set_mutable_buffer_length(buffer.cast(), length)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn set_mutable_buffer_capacity(
    context: *mut RexxThreadContext_,
    buffer: RexxMutableBufferObject,
    capacity: usize,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "SetMutableBufferCapacity") })
        .set_mutable_buffer_capacity(buffer.cast(), capacity)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn is_mutable_buffer(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> logical_t {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    logical_t::from(
        or_nothing!(unsafe { innermost_activation(&mut room, context, "IsMutableBuffer") })
            .is_of_class(
                "RexxThreadInterface.IsMutableBuffer",
                object,
                "MutableBuffer",
            ),
    )
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn object_to_cself(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "ObjectToCSelf") })
        .object_cself(object, None)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn object_to_cself_scoped(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
    scope: RexxObjectPtr,
) -> POINTER {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "ObjectToCSelfScoped") })
        .object_cself(object, Some(scope))
}

/// # Safety
/// As [`set_object_variable`].
unsafe extern "C" fn get_cself(context: *mut RexxMethodContext_) -> POINTER {
    // SAFETY: as `set_object_variable`.
    let Some(activation) = (unsafe { guarded_activation_of(context, Some(b"CSELF"), Need::Data) })
    else {
        return std::ptr::null_mut();
    };
    activation.cself()
}

/// The thread-table members over a collection, each of whose bodies is one
/// callback on the innermost activation; `name` arguments are
/// NUL-terminated strings the caller keeps for the call.
mod collections {
    use super::{Room, innermost_activation, innermost_on, innermost_to_run, name_of};
    use crate::callbacks::Argument;
    use crate::layout::{
        CSTRING, RexxArrayObject, RexxDirectoryObject, RexxObjectPtr, RexxStemObject,
        RexxStringTableObject, RexxSupplierObject, RexxThreadContext_, logical_t,
    };

    /// # Safety
    /// As [`super::whole_number_to_object`], and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn directory_put(
        context: *mut RexxThreadContext_,
        table: RexxDirectoryObject,
        item: RexxObjectPtr,
        name: CSTRING,
    ) {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`; the caller guarantees `name`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "DirectoryPut"),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_put("RexxThreadInterface.DirectoryPut", table.cast(), item, name);
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn directory_at(
        context: *mut RexxThreadContext_,
        table: RexxDirectoryObject,
        name: CSTRING,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "DirectoryAt"),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_at("RexxThreadInterface.DirectoryAt", table.cast(), name)
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn directory_remove(
        context: *mut RexxThreadContext_,
        table: RexxDirectoryObject,
        name: CSTRING,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "DirectoryRemove"),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_remove("RexxThreadInterface.DirectoryRemove", table.cast(), name)
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn new_directory(
        context: *mut RexxThreadContext_,
    ) -> RexxDirectoryObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "NewDirectory") })
            .new_instance_of("RexxThreadInterface.NewDirectory", "Directory", &[])
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_directory(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsDirectory") })
                .is_of_class("RexxThreadInterface.IsDirectory", object, "Directory"),
        )
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn string_table_put(
        context: *mut RexxThreadContext_,
        table: RexxStringTableObject,
        item: RexxObjectPtr,
        name: CSTRING,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_on(
                    &mut rooms,
                    context,
                    "StringTablePut",
                    table.cast(),
                    "StringTable",
                ),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_put(
            "RexxThreadInterface.StringTablePut",
            table.cast(),
            item,
            name,
        );
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn string_table_at(
        context: *mut RexxThreadContext_,
        table: RexxStringTableObject,
        name: CSTRING,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_on(
                    &mut rooms,
                    context,
                    "StringTableAt",
                    table.cast(),
                    "StringTable",
                ),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_at("RexxThreadInterface.StringTableAt", table.cast(), name)
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn string_table_remove(
        context: *mut RexxThreadContext_,
        table: RexxStringTableObject,
        name: CSTRING,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_on(
                    &mut rooms,
                    context,
                    "StringTableRemove",
                    table.cast(),
                    "StringTable",
                ),
                name_of(name).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.table_remove("RexxThreadInterface.StringTableRemove", table.cast(), name)
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn new_string_table(
        context: *mut RexxThreadContext_,
    ) -> RexxStringTableObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "NewStringTable") })
            .new_instance_of("RexxThreadInterface.NewStringTable", "StringTable", &[])
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_string_table(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsStringTable") })
                .is_of_class("RexxThreadInterface.IsStringTable", object, "StringTable"),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_at(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
        index: usize,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_on(&mut rooms, context, "ArrayAt", array.cast(), "Array",) })
            .array_at(array.cast(), index)
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_put(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
        item: RexxObjectPtr,
        index: usize,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "ArrayPut", array.cast(), "Array")
        })
        .array_put(array.cast(), item, index);
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_append(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
        item: RexxObjectPtr,
    ) -> usize {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "ArrayAppend", array.cast(), "Array")
        })
        .array_append(
            "RexxThreadInterface.ArrayAppend",
            array.cast(),
            Argument::Handle(item),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`], and a non-null `data` is valid
    /// for reads of `length` bytes.
    pub(super) unsafe extern "C" fn array_append_string(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
        data: CSTRING,
        length: usize,
    ) -> usize {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        let activation = or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "ArrayAppendString",
                array.cast(),
                "Array",
            )
        });
        // SAFETY: the caller guarantees the range.
        let Some(bytes) = (unsafe { super::bytes_of(data, length) }) else {
            return 0;
        };
        activation.array_append(
            "RexxThreadInterface.ArrayAppendString",
            array.cast(),
            Argument::Text(bytes),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_size(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
    ) -> usize {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "ArraySize", array.cast(), "Array")
        })
        .array_count("RexxThreadInterface.ArraySize", array.cast(), b"SIZE")
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_items(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
    ) -> usize {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "ArrayItems", array.cast(), "Array")
        })
        .array_count("RexxThreadInterface.ArrayItems", array.cast(), b"ITEMS")
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_dimension(
        context: *mut RexxThreadContext_,
        array: RexxArrayObject,
    ) -> usize {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "ArrayDimension", array.cast(), "Array")
        })
        .array_dimension(array.cast())
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn new_array(
        context: *mut RexxThreadContext_,
        size: usize,
    ) -> RexxArrayObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "NewArray") })
            .new_array_sized(size)
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_of_one(
        context: *mut RexxThreadContext_,
        first: RexxObjectPtr,
    ) -> RexxArrayObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ArrayOfOne") })
            .array_of("RexxThreadInterface.ArrayOfOne", &[first])
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_of_two(
        context: *mut RexxThreadContext_,
        first: RexxObjectPtr,
        second: RexxObjectPtr,
    ) -> RexxArrayObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ArrayOfTwo") })
            .array_of("RexxThreadInterface.ArrayOfTwo", &[first, second])
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_of_three(
        context: *mut RexxThreadContext_,
        first: RexxObjectPtr,
        second: RexxObjectPtr,
        third: RexxObjectPtr,
    ) -> RexxArrayObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ArrayOfThree") })
            .array_of("RexxThreadInterface.ArrayOfThree", &[first, second, third])
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn array_of_four(
        context: *mut RexxThreadContext_,
        first: RexxObjectPtr,
        second: RexxObjectPtr,
        third: RexxObjectPtr,
        fourth: RexxObjectPtr,
    ) -> RexxArrayObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_activation(&mut room, context, "ArrayOfFour") })
            .array_of(
                "RexxThreadInterface.ArrayOfFour",
                &[first, second, third, fourth],
            )
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_array(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsArray") })
                .is_of_class("RexxThreadInterface.IsArray", object, "Array"),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn supplier_item(
        context: *mut RexxThreadContext_,
        supplier: RexxSupplierObject,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "SupplierItem") })
            .supplier_object("RexxThreadInterface.SupplierItem", supplier.cast(), b"ITEM")
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn supplier_index(
        context: *mut RexxThreadContext_,
        supplier: RexxSupplierObject,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "SupplierIndex") })
            .supplier_object(
                "RexxThreadInterface.SupplierIndex",
                supplier.cast(),
                b"INDEX",
            )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn supplier_available(
        context: *mut RexxThreadContext_,
        supplier: RexxSupplierObject,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_to_run(&mut room, context, "SupplierAvailable") })
                .supplier_available(supplier.cast()),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn supplier_next(
        context: *mut RexxThreadContext_,
        supplier: RexxSupplierObject,
    ) {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "SupplierNext") })
            .supplier_next(supplier.cast());
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn new_supplier(
        context: *mut RexxThreadContext_,
        values: RexxArrayObject,
        names: RexxArrayObject,
    ) -> RexxSupplierObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "NewSupplier") })
            .new_supplier(values.cast(), names.cast())
            .cast()
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn new_stem(
        context: *mut RexxThreadContext_,
        name: CSTRING,
    ) -> RexxStemObject {
        let mut room = Room::new();
        // SAFETY: as `directory_put`.
        let (activation, name) = unsafe {
            (
                innermost_activation(&mut room, context, "NewStem"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        let arguments: &[Argument<'_>] = match &name {
            Some(name) => &[Argument::Text(name)],
            None => &[],
        };
        activation
            .new_instance_of("RexxThreadInterface.NewStem", "Stem", arguments)
            .cast()
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn set_stem_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        tail: CSTRING,
        value: RexxObjectPtr,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, tail) = unsafe {
            (
                innermost_on(&mut rooms, context, "SetStemElement", stem.cast(), "Stem"),
                name_of(tail).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.stem_set(
            "RexxThreadInterface.SetStemElement",
            stem.cast(),
            Argument::Text(tail),
            value,
        );
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn get_stem_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        tail: CSTRING,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, tail) = unsafe {
            (
                innermost_on(&mut rooms, context, "GetStemElement", stem.cast(), "Stem"),
                name_of(tail).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.stem_get(
            "RexxThreadInterface.GetStemElement",
            stem.cast(),
            Argument::Text(tail),
        )
    }

    /// # Safety
    /// As [`directory_put`].
    pub(super) unsafe extern "C" fn drop_stem_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        tail: CSTRING,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `directory_put`.
        let (activation, tail) = unsafe {
            (
                innermost_on(&mut rooms, context, "DropStemElement", stem.cast(), "Stem"),
                name_of(tail).unwrap_or_default(),
            )
        };
        let activation = or_nothing!(activation);
        activation.stem_drop(
            "RexxThreadInterface.DropStemElement",
            stem.cast(),
            Argument::Text(tail),
        );
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn set_stem_array_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        index: usize,
        value: RexxObjectPtr,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "SetStemArrayElement",
                stem.cast(),
                "Stem",
            )
        })
        .stem_set(
            "RexxThreadInterface.SetStemArrayElement",
            stem.cast(),
            Argument::Number(index),
            value,
        );
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn get_stem_array_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        index: usize,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "GetStemArrayElement",
                stem.cast(),
                "Stem",
            )
        })
        .stem_get(
            "RexxThreadInterface.GetStemArrayElement",
            stem.cast(),
            Argument::Number(index),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn drop_stem_array_element(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
        index: usize,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "DropStemArrayElement",
                stem.cast(),
                "Stem",
            )
        })
        .stem_drop(
            "RexxThreadInterface.DropStemArrayElement",
            stem.cast(),
            Argument::Number(index),
        );
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn get_all_stem_elements(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
    ) -> RexxDirectoryObject {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "GetAllStemElements",
                stem.cast(),
                "Stem",
            )
        })
        .stem_whole(
            "RexxThreadInterface.GetAllStemElements",
            stem.cast(),
            b"TODIRECTORY",
        )
        .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn get_stem_value(
        context: *mut RexxThreadContext_,
        stem: RexxStemObject,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(&mut rooms, context, "GetStemValue", stem.cast(), "Stem")
        })
        .stem_whole("RexxThreadInterface.GetStemValue", stem.cast(), b"[]")
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_stem(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsStem") }).is_of_class(
                "RexxThreadInterface.IsStem",
                object,
                "Stem",
            ),
        )
    }
}

/// The members over variables: the calling activation's through a call
/// context, the running method's object variables through a method context,
/// and a `VariableReference` through the thread table.
mod variables {
    use super::{
        ContextVariables, Need, Room, activation_of, activation_to_run, guarded_activation_of,
        innermost_activation, innermost_on, name_of, variables_for, variables_of,
    };
    use crate::layout::{
        CSTRING, RexxCallContext_, RexxDirectoryObject, RexxMethodContext_, RexxObjectPtr,
        RexxStemObject, RexxStringObject, RexxThreadContext_, RexxVariableReferenceObject,
        logical_t,
    };

    /// # Safety
    /// `context` is a call or exit context a [`super::Contexts`] handed out,
    /// used during the call it was handed to, and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn get_context_variable<C: ContextVariables>(
        context: *mut C,
        name: CSTRING,
    ) -> RexxObjectPtr {
        // SAFETY: the caller guarantees the name.
        let name = unsafe { name_of(name) };
        // The name `.` is looked up in the environment directories, where a
        // method of the program's own can answer. No other name sends anything.
        let need = match name {
            Some(b".") => Need::Run,
            _ => Need::Data,
        };
        // SAFETY: the caller guarantees the context.
        let (Some((activation, outer)), Some(name)) =
            (unsafe { variables_for(context, need) }, name)
        else {
            return std::ptr::null_mut();
        };
        activation.context_variable(outer, name)
    }

    /// # Safety
    /// As [`get_context_variable`].
    pub(super) unsafe extern "C" fn set_context_variable<C: ContextVariables>(
        context: *mut C,
        name: CSTRING,
        value: RexxObjectPtr,
    ) {
        // SAFETY: as `get_context_variable`.
        if let (Some((activation, outer)), Some(name)) =
            (unsafe { variables_of(context) }, unsafe { name_of(name) })
        {
            activation.set_context_variable(outer, name, value);
        }
    }

    /// # Safety
    /// As [`get_context_variable`].
    pub(super) unsafe extern "C" fn drop_context_variable<C: ContextVariables>(
        context: *mut C,
        name: CSTRING,
    ) {
        // SAFETY: as `get_context_variable`.
        if let (Some((activation, outer)), Some(name)) =
            (unsafe { variables_of(context) }, unsafe { name_of(name) })
        {
            activation.drop_context_variable(outer, name);
        }
    }

    /// # Safety
    /// As [`get_context_variable`].
    pub(super) unsafe extern "C" fn get_all_context_variables<C: ContextVariables>(
        context: *mut C,
    ) -> RexxDirectoryObject {
        // SAFETY: as `get_context_variable`.
        let Some((activation, outer)) = (unsafe { variables_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.context_variables(outer).cast()
    }

    /// # Safety
    /// As [`get_context_variable`].
    pub(super) unsafe extern "C" fn resolve_stem_variable(
        context: *mut RexxCallContext_,
        object: RexxObjectPtr,
    ) -> RexxStemObject {
        // SAFETY: as `get_context_variable`.
        let Some(activation) = (unsafe { activation_to_run(context) }) else {
            return std::ptr::null_mut();
        };
        activation.resolve_stem(object).cast()
    }

    /// # Safety
    /// As [`get_context_variable`].
    pub(super) unsafe extern "C" fn get_context_variable_reference<C: ContextVariables>(
        context: *mut C,
        name: CSTRING,
    ) -> RexxVariableReferenceObject {
        // SAFETY: as `get_context_variable`.
        let (Some(activation), name) =
            (unsafe { activation_of(context) }, unsafe { name_of(name) })
        else {
            return std::ptr::null_mut();
        };
        name.map_or(std::ptr::null_mut(), |name| {
            activation
                .variable_reference(C::REFERENCE, name, false)
                .cast()
        })
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn get_object_variable(
        context: *mut RexxMethodContext_,
        name: CSTRING,
    ) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let name = unsafe { name_of(name) };
        // SAFETY: as above.
        let reached =
            unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Data) };
        let Some(activation) = reached else {
            return std::ptr::null_mut();
        };
        name.map_or(std::ptr::null_mut(), |name| {
            activation.object_variable(name)
        })
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn get_object_variable_reference(
        context: *mut RexxMethodContext_,
        name: CSTRING,
    ) -> RexxVariableReferenceObject {
        // SAFETY: as `set_object_variable`.
        let name = unsafe { name_of(name) };
        // SAFETY: as above.
        let reached =
            unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Data) };
        let Some(activation) = reached else {
            return std::ptr::null_mut();
        };
        name.map_or(std::ptr::null_mut(), |name| {
            activation
                .variable_reference(
                    "MethodContextInterface.GetObjectVariableReference",
                    name,
                    true,
                )
                .cast()
        })
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn set_guard_on(context: *mut RexxMethodContext_) {
        // SAFETY: as `set_object_variable`.
        if let Some(activation) = unsafe { guarded_activation_of(context, None, Need::Run) } {
            activation.set_guard("MethodContextInterface.SetGuardOn", true);
        }
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn set_guard_off(context: *mut RexxMethodContext_) {
        // SAFETY: as `set_object_variable`.
        if let Some(activation) = unsafe { activation_to_run(context) } {
            activation.set_guard("MethodContextInterface.SetGuardOff", false);
        }
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn set_guard_on_when_updated(
        context: *mut RexxMethodContext_,
        name: CSTRING,
    ) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let name = unsafe { name_of(name) };
        // SAFETY: as above.
        let reached =
            unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Run) };
        let (Some(activation), Some(name)) = (reached, name) else {
            return std::ptr::null_mut();
        };
        activation.guard_when_updated("MethodContextInterface.SetGuardOnWhenUpdated", name, true)
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn set_guard_off_when_updated(
        context: *mut RexxMethodContext_,
        name: CSTRING,
    ) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let name = unsafe { name_of(name) };
        // SAFETY: as above.
        let reached =
            unsafe { guarded_activation_of(context, Some(name.unwrap_or_default()), Need::Run) };
        let (Some(activation), Some(name)) = (reached, name) else {
            return std::ptr::null_mut();
        };
        activation.guard_when_updated("MethodContextInterface.SetGuardOffWhenUpdated", name, false)
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn variable_reference_name(
        context: *mut RexxThreadContext_,
        reference: RexxVariableReferenceObject,
    ) -> RexxStringObject {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "VariableReferenceName",
                reference.cast(),
                "VariableReference",
            )
        })
        .reference_answer(
            "RexxThreadInterface.VariableReferenceName",
            reference.cast(),
            b"NAME",
        )
        .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn variable_reference_value(
        context: *mut RexxThreadContext_,
        reference: RexxVariableReferenceObject,
    ) -> RexxObjectPtr {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "VariableReferenceValue",
                reference.cast(),
                "VariableReference",
            )
        })
        .reference_answer(
            "RexxThreadInterface.VariableReferenceValue",
            reference.cast(),
            b"VALUE",
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn set_variable_reference_value(
        context: *mut RexxThreadContext_,
        reference: RexxVariableReferenceObject,
        value: RexxObjectPtr,
    ) {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "SetVariableReferenceValue",
                reference.cast(),
                "VariableReference",
            )
        })
        .set_reference_value(reference.cast(), value);
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_variable_reference(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsVariableReference") })
                .is_of_class(
                    "RexxThreadInterface.IsVariableReference",
                    object,
                    "VariableReference",
                ),
        )
    }
}

/// The members that send messages, find classes and describe the running
/// call: the thread table's, and the method and call contexts' own.
mod messages {
    use super::{
        CallLinked, Room, activation_of, activation_to_run, innermost_activation, innermost_to_run,
        name_of, retrying,
    };
    use crate::callbacks::MethodObject;
    use crate::layout::{
        CSTRING, RexxArrayObject, RexxCallContext_, RexxClassObject, RexxDirectoryObject,
        RexxMethodContext_, RexxMethodObject, RexxObjectPtr, RexxPackageObject, RexxRoutineObject,
        RexxThreadContext_, logical_t,
    };

    /// # Safety
    /// As [`super::whole_number_to_object`], and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn send_message(
        context: *mut RexxThreadContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
        arguments: RexxArrayObject,
    ) -> RexxObjectPtr {
        let send = || {
            let mut room = Room::new();
            // SAFETY: as `whole_number_to_object`; the caller guarantees `name`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "SendMessage"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            let (Some(name), Some(arguments)) = (name, activation.arguments_of(arguments.cast()))
            else {
                return std::ptr::null_mut();
            };
            activation.send_message(
                "RexxThreadInterface.SendMessage",
                receiver,
                name,
                None,
                arguments,
            )
        };
        // SAFETY: as `innermost_activation`, which each run of `send` calls.
        unsafe { retrying(context, send) }
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn send_message_scoped(
        context: *mut RexxThreadContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
        scope: RexxClassObject,
        arguments: RexxArrayObject,
    ) -> RexxObjectPtr {
        let send = || {
            let mut room = Room::new();
            // SAFETY: as `send_message`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "SendMessageScoped"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            let (Some(name), Some(arguments)) = (name, activation.arguments_of(arguments.cast()))
            else {
                return std::ptr::null_mut();
            };
            activation.send_message(
                "RexxThreadInterface.SendMessageScoped",
                receiver,
                name,
                Some(scope.cast()),
                arguments,
            )
        };
        // SAFETY: as `innermost_activation`, which each run of `send` calls.
        unsafe { retrying(context, send) }
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn send_message0(
        context: *mut RexxThreadContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
    ) -> RexxObjectPtr {
        let send = || {
            let mut room = Room::new();
            // SAFETY: as `send_message`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "SendMessage0"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            let Some(name) = name else {
                return std::ptr::null_mut();
            };
            activation.send_message(
                "RexxThreadInterface.SendMessage0",
                receiver,
                name,
                None,
                Vec::new(),
            )
        };
        // SAFETY: as `innermost_activation`, which each run of `send` calls.
        unsafe { retrying(context, send) }
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn send_message1(
        context: *mut RexxThreadContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
        first: RexxObjectPtr,
    ) -> RexxObjectPtr {
        let send = || {
            let mut room = Room::new();
            // SAFETY: as `send_message`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "SendMessage1"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            let Some(name) = name else {
                return std::ptr::null_mut();
            };
            let arguments = activation.objects(&[first]);
            activation.send_message(
                "RexxThreadInterface.SendMessage1",
                receiver,
                name,
                None,
                arguments,
            )
        };
        // SAFETY: as `innermost_activation`, which each run of `send` calls.
        unsafe { retrying(context, send) }
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn send_message2(
        context: *mut RexxThreadContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
        first: RexxObjectPtr,
        second: RexxObjectPtr,
    ) -> RexxObjectPtr {
        let send = || {
            let mut room = Room::new();
            // SAFETY: as `send_message`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "SendMessage2"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            let Some(name) = name else {
                return std::ptr::null_mut();
            };
            let arguments = activation.objects(&[first, second]);
            activation.send_message(
                "RexxThreadInterface.SendMessage2",
                receiver,
                name,
                None,
                arguments,
            )
        };
        // SAFETY: as `innermost_activation`, which each run of `send` calls.
        unsafe { retrying(context, send) }
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn get_local_environment(
        context: *mut RexxThreadContext_,
    ) -> RexxDirectoryObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "GetLocalEnvironment") })
            .environment("RexxThreadInterface.GetLocalEnvironment", true)
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn get_global_environment(
        context: *mut RexxThreadContext_,
    ) -> RexxDirectoryObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "GetGlobalEnvironment") })
            .environment("RexxThreadInterface.GetGlobalEnvironment", false)
            .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_instance_of(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
        class: RexxClassObject,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsInstanceOf") })
                .is_instance_of(object, class.cast()),
        )
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn is_of_type(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
        name: CSTRING,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `send_message`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "IsOfType"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        logical_t::from(name.is_some_and(|name| activation.is_of_type(object, name)))
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn has_method(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
        name: CSTRING,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `send_message`.
        let (activation, name) = unsafe {
            (
                innermost_activation(&mut room, context, "HasMethod"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        logical_t::from(name.is_some_and(|name| activation.has_method(object, name)))
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn find_class(
        context: *mut RexxThreadContext_,
        name: CSTRING,
    ) -> RexxClassObject {
        let mut room = Room::new();
        // SAFETY: as `send_message`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "FindClass"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        name.map_or(std::ptr::null_mut(), |name| {
            activation
                .find_class("RexxThreadInterface.FindClass", name, true)
                .cast()
        })
    }

    /// # Safety
    /// As [`send_message`].
    pub(super) unsafe extern "C" fn find_package_class(
        context: *mut RexxThreadContext_,
        package: RexxPackageObject,
        name: CSTRING,
    ) -> RexxClassObject {
        let mut room = Room::new();
        // SAFETY: as `send_message`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "FindPackageClass"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        name.map_or(std::ptr::null_mut(), |name| {
            activation.find_package_class(package.cast(), name).cast()
        })
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_method(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsMethod") })
                .is_executable(object, "Method"),
        )
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn is_routine(
        context: *mut RexxThreadContext_,
        object: RexxObjectPtr,
    ) -> logical_t {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        logical_t::from(
            or_nothing!(unsafe { innermost_activation(&mut room, context, "IsRoutine") })
                .is_executable(object, "Routine"),
        )
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn method_arguments(
        context: *mut RexxMethodContext_,
    ) -> RexxArrayObject {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.arguments().cast()
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn method_argument(
        context: *mut RexxMethodContext_,
        index: usize,
    ) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.argument(index)
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn message_name(context: *mut RexxMethodContext_) -> CSTRING {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null();
        };
        activation.message_name()
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn current_method(
        context: *mut RexxMethodContext_,
    ) -> RexxMethodObject {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation
            .executable("MethodContextInterface.GetMethod")
            .cast()
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn get_self(context: *mut RexxMethodContext_) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.method_object(MethodObject::Receiver)
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn get_super(context: *mut RexxMethodContext_) -> RexxClassObject {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.method_object(MethodObject::Super).cast()
    }

    /// # Safety
    /// As [`super::set_object_variable`].
    pub(super) unsafe extern "C" fn get_scope(context: *mut RexxMethodContext_) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.method_object(MethodObject::Scope)
    }

    /// # Safety
    /// As [`super::set_object_variable`], and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn forward_message(
        context: *mut RexxMethodContext_,
        receiver: RexxObjectPtr,
        name: CSTRING,
        scope: RexxClassObject,
        arguments: RexxArrayObject,
    ) -> RexxObjectPtr {
        // SAFETY: as `set_object_variable`.
        let (Some(activation), name) = (unsafe { activation_to_run(context) }, unsafe {
            name_of(name)
        }) else {
            return std::ptr::null_mut();
        };
        activation.forward_message(receiver, name, scope.cast(), arguments.cast())
    }

    /// # Safety
    /// As [`forward_message`].
    pub(super) unsafe extern "C" fn method_find_context_class(
        context: *mut RexxMethodContext_,
        name: CSTRING,
    ) -> RexxClassObject {
        // SAFETY: as `set_object_variable`.
        let (Some(activation), name) = (unsafe { activation_to_run(context) }, unsafe {
            name_of(name)
        }) else {
            return std::ptr::null_mut();
        };
        name.map_or(std::ptr::null_mut(), |name| {
            activation
                .find_class("MethodContextInterface.FindContextClass", name, true)
                .cast()
        })
    }

    /// # Safety
    /// As [`super::get_context_digits`].
    pub(super) unsafe extern "C" fn call_arguments(
        context: *mut RexxCallContext_,
    ) -> RexxArrayObject {
        // SAFETY: as `get_context_digits`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.arguments().cast()
    }

    /// # Safety
    /// As [`super::get_context_digits`].
    pub(super) unsafe extern "C" fn call_argument(
        context: *mut RexxCallContext_,
        index: usize,
    ) -> RexxObjectPtr {
        // SAFETY: as `get_context_digits`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.argument(index)
    }

    /// # Safety
    /// As [`super::get_context_digits`].
    pub(super) unsafe extern "C" fn routine_name(context: *mut RexxCallContext_) -> CSTRING {
        // SAFETY: as `get_context_digits`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null();
        };
        activation.message_name()
    }

    /// # Safety
    /// As [`super::get_context_digits`].
    pub(super) unsafe extern "C" fn current_routine(
        context: *mut RexxCallContext_,
    ) -> RexxRoutineObject {
        const SLOT: &str = "CallContextInterface.GetRoutine";
        // SAFETY: as `get_context_digits`; a kept context of another
        // activity's call answers that activity's top frame's executable.
        match unsafe { super::addressed(context, super::Need::Data) } {
            super::Addressed::Here(activation, _) => activation.executable(SLOT).cast(),
            super::Addressed::Elsewhere(running, frame) => (!running.is_busy()
                && !running.abandoned)
                .then(|| running.kept_executable(frame))
                .flatten()
                .map_or_else(
                    || {
                        super::raise_invalid_thread(&running);
                        std::ptr::null_mut()
                    },
                    <*mut _>::cast,
                ),
            super::Addressed::Refused => std::ptr::null_mut(),
        }
    }

    /// # Safety
    /// `context` is a call or exit context a [`super::Contexts`] handed out,
    /// used during the call it was handed to.
    pub(super) unsafe extern "C" fn caller_context<C: CallLinked>(
        context: *mut C,
    ) -> RexxObjectPtr {
        // SAFETY: as `get_context_digits`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return std::ptr::null_mut();
        };
        activation.caller_context()
    }

    /// # Safety
    /// As [`super::get_context_digits`], and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn call_find_context_class(
        context: *mut RexxCallContext_,
        name: CSTRING,
    ) -> RexxClassObject {
        // SAFETY: as `get_context_digits`; the caller guarantees `name`.
        let (Some(activation), name) = (unsafe { activation_to_run(context) }, unsafe {
            name_of(name)
        }) else {
            return std::ptr::null_mut();
        };
        name.map_or(std::ptr::null_mut(), |name| {
            activation
                .find_class("CallContextInterface.FindContextClass", name, false)
                .cast()
        })
    }

    /// # Safety
    /// As [`super::get_context_digits`].
    pub(super) unsafe extern "C" fn invalid_routine(context: *mut RexxCallContext_) {
        // SAFETY: as `get_context_digits`.
        let Some(activation) = (unsafe { activation_of(context) }) else {
            return;
        };
        activation.invalid_routine();
    }
}

/// The members over packages, libraries, routines and methods.
mod packages {
    use super::{Room, bytes_of, innermost_on, innermost_to_run, name_of};
    use crate::layout::{
        CSTRING, RexxArrayObject, RexxDirectoryObject, RexxMethodObject, RexxObjectPtr,
        RexxPackageObject, RexxRoutineObject, RexxThreadContext_, logical_t,
    };

    /// # Safety
    /// As [`super::whole_number_to_object`], and a non-null `name` is
    /// NUL-terminated.
    pub(super) unsafe extern "C" fn load_package(
        context: *mut RexxThreadContext_,
        name: CSTRING,
    ) -> RexxPackageObject {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`; the caller guarantees `name`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "LoadPackage"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        name.map_or(std::ptr::null_mut(), |name| {
            activation.load_package(name).cast()
        })
    }

    /// # Safety
    /// As [`load_package`], and a non-null `data` is valid for reads of
    /// `length` bytes.
    pub(super) unsafe extern "C" fn load_package_from_data(
        context: *mut RexxThreadContext_,
        name: CSTRING,
        data: CSTRING,
        length: usize,
    ) -> RexxPackageObject {
        let mut room = Room::new();
        // SAFETY: as `load_package`; the caller guarantees the range.
        let (activation, name, source) = unsafe {
            (
                innermost_to_run(&mut room, context, "LoadPackageFromData"),
                name_of(name),
                bytes_of(data, length),
            )
        };
        let activation = or_nothing!(activation);
        let (Some(name), Some(source)) = (name, source) else {
            return std::ptr::null_mut();
        };
        activation.load_package_from_data(name, source).cast()
    }

    /// # Safety
    /// As [`load_package`].
    ///
    /// A loader left by a `Throw` leaves the calling extension too, once the
    /// load has settled.
    pub(super) unsafe extern "C-unwind" fn load_library(
        context: *mut RexxThreadContext_,
        name: CSTRING,
    ) -> logical_t {
        let mut room = Room::new();
        super::loading(|| {
            // SAFETY: as `load_package`.
            let (activation, name) = unsafe {
                (
                    innermost_to_run(&mut room, context, "LoadLibrary"),
                    name_of(name),
                )
            };
            let activation = or_nothing!(activation);
            logical_t::from(name.is_some_and(|name| activation.load_library(name)))
        })
    }

    /// The package members that each answer one message of the package.
    macro_rules! package_answer {
        ($function:ident, $member:literal, $message:literal) => {
            /// # Safety
            /// As [`super::whole_number_to_object`].
            pub(super) unsafe extern "C" fn $function(
                context: *mut RexxThreadContext_,
                package: RexxPackageObject,
            ) -> RexxDirectoryObject {
                let mut rooms = Room::pair();
                // SAFETY: as `whole_number_to_object`.
                or_nothing!(unsafe {
                    innermost_on(&mut rooms, context, $member, package.cast(), "Package")
                })
                .package_answer(
                    concat!("RexxThreadInterface.", $member),
                    package.cast(),
                    "Package",
                    $message,
                )
                .cast()
            }
        };
    }

    package_answer!(package_routines, "GetPackageRoutines", b"ROUTINES");
    package_answer!(
        package_public_routines,
        "GetPackagePublicRoutines",
        b"PUBLICROUTINES"
    );
    package_answer!(package_classes, "GetPackageClasses", b"CLASSES");
    package_answer!(
        package_public_classes,
        "GetPackagePublicClasses",
        b"PUBLICCLASSES"
    );
    package_answer!(package_methods, "GetPackageMethods", b"DEFINEDMETHODS");

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn routine_package(
        context: *mut RexxThreadContext_,
        routine: RexxRoutineObject,
    ) -> RexxPackageObject {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "GetRoutinePackage",
                routine.cast(),
                "Routine",
            )
        })
        .package_answer(
            "RexxThreadInterface.GetRoutinePackage",
            routine.cast(),
            "Routine",
            b"PACKAGE",
        )
        .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn method_package(
        context: *mut RexxThreadContext_,
        method: RexxMethodObject,
    ) -> RexxPackageObject {
        let mut rooms = Room::pair();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe {
            innermost_on(
                &mut rooms,
                context,
                "GetMethodPackage",
                method.cast(),
                "Method",
            )
        })
        .package_answer(
            "RexxThreadInterface.GetMethodPackage",
            method.cast(),
            "Method",
            b"PACKAGE",
        )
        .cast()
    }

    /// # Safety
    /// As [`super::whole_number_to_object`].
    pub(super) unsafe extern "C" fn call_routine(
        context: *mut RexxThreadContext_,
        routine: RexxRoutineObject,
        arguments: RexxArrayObject,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `whole_number_to_object`.
        or_nothing!(unsafe { innermost_to_run(&mut room, context, "CallRoutine") })
            .call_routine(routine.cast(), arguments.cast())
    }

    /// # Safety
    /// As [`load_package`].
    pub(super) unsafe extern "C" fn call_program(
        context: *mut RexxThreadContext_,
        name: CSTRING,
        arguments: RexxArrayObject,
    ) -> RexxObjectPtr {
        let mut room = Room::new();
        // SAFETY: as `load_package`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "CallProgram"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        name.map_or(std::ptr::null_mut(), |name| {
            activation.call_program(name, arguments.cast())
        })
    }

    /// # Safety
    /// As [`load_package_from_data`].
    pub(super) unsafe extern "C" fn new_method(
        context: *mut RexxThreadContext_,
        name: CSTRING,
        source: CSTRING,
        length: usize,
    ) -> RexxMethodObject {
        let mut room = Room::new();
        // SAFETY: as `load_package_from_data`.
        let (activation, name, source) = unsafe {
            (
                innermost_to_run(&mut room, context, "NewMethod"),
                name_of(name),
                bytes_of(source, length),
            )
        };
        let activation = or_nothing!(activation);
        let (Some(name), Some(source)) = (name, source) else {
            return std::ptr::null_mut();
        };
        activation
            .new_executable("RexxThreadInterface.NewMethod", "Method", name, source)
            .cast()
    }

    /// # Safety
    /// As [`load_package_from_data`].
    pub(super) unsafe extern "C" fn new_routine(
        context: *mut RexxThreadContext_,
        name: CSTRING,
        source: CSTRING,
        length: usize,
    ) -> RexxRoutineObject {
        let mut room = Room::new();
        // SAFETY: as `load_package_from_data`.
        let (activation, name, source) = unsafe {
            (
                innermost_to_run(&mut room, context, "NewRoutine"),
                name_of(name),
                bytes_of(source, length),
            )
        };
        let activation = or_nothing!(activation);
        let (Some(name), Some(source)) = (name, source) else {
            return std::ptr::null_mut();
        };
        activation
            .new_executable("RexxThreadInterface.NewRoutine", "Routine", name, source)
            .cast()
    }
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn request_global_reference(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) -> RexxObjectPtr {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "RequestGlobalReference") })
        .global_reference("RexxThreadInterface.RequestGlobalReference", object)
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn release_global_reference(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "ReleaseGlobalReference") })
        .release_global_reference(object);
}

/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn release_local_reference(
    context: *mut RexxThreadContext_,
    object: RexxObjectPtr,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "ReleaseLocalReference") })
        .release_local_reference(object);
}

/// `RegisterLibrary`. A loader left by a `Throw` leaves the calling extension
/// too, as `LoadLibrary`'s does.
///
/// # Safety
/// As [`whole_number_to_object`], a non-null `name` is NUL-terminated, and a
/// non-null `entry` is as [`crate::load::registered`] asks.
unsafe extern "C-unwind" fn register_library(
    context: *mut RexxThreadContext_,
    name: CSTRING,
    entry: *mut RexxPackageEntry,
) -> logical_t {
    let mut room = Room::new();
    loading(|| {
        // SAFETY: as `whole_number_to_object`; the caller guarantees `name`.
        let (activation, name) = unsafe {
            (
                innermost_to_run(&mut room, context, "RegisterLibrary"),
                name_of(name),
            )
        };
        let activation = or_nothing!(activation);
        let Some(name) = name else {
            return 0;
        };
        // SAFETY: the caller guarantees the entry.
        let library = unsafe { crate::load::registered(entry, &String::from_utf8_lossy(name)) };
        logical_t::from(activation.register_library(name, library))
    })
}

/// # Safety
/// `context` is a thread context a live [`ThreadContext`] handed out.
unsafe extern "C" fn get_interpreter_instance(
    context: *mut RexxThreadContext_,
) -> *mut RexxInstance_ {
    // SAFETY: the caller guarantees the context, whose `instance` field its
    // `ThreadContext` wrote.
    unsafe { (*context).instance }
}

/// The owner of the instance at `instance`, `None` where it is null, its
/// interpreter has ended, or the child inherited it from a host fork.
///
/// # Safety
/// A non-null `instance` is one a [`ThreadTable`] made, as
/// [`ThreadTable::instance`] answers it.
unsafe fn owner_of_instance<'a>(instance: *mut RexxInstance_) -> Option<&'a InstanceOwner> {
    if instance.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees `instance` is an [`InstanceHead`], which
    // is never freed. Its owner is only read through shared references and
    // outlasts a member that found it ([`Kept`]).
    let owner = unsafe { owner_in::<RexxInstance_, InstanceOwner>(instance).as_ref() }?;
    #[cfg(unix)]
    if inherited_epoch(owner.epoch.load(std::sync::atomic::Ordering::Relaxed)) {
        return None;
    }
    Some(owner)
}

/// The state of the thread context at `context`, `None` once its interpreter
/// has ended and given it up ([`Kept::leave_context`]), or for a child
/// inheriting a hosted instance's context.
///
/// # Safety
/// `context` is a thread context a [`ThreadContext`] or [`build_attached`]
/// made, which is kept or some clone of which is alive, and stays so for `'a`.
unsafe fn innermost_of<'a>(context: *mut RexxThreadContext_) -> Option<&'a Innermost> {
    // SAFETY: the caller guarantees `context` is a live [`ContextHead`]. Its
    // state is only read through shared references and outlasts a member that
    // found it.
    let cell = unsafe { owner_in::<RexxThreadContext_, Innermost>(context).as_ref() }?;
    #[cfg(unix)]
    if inherited_epoch(cell.epoch) {
        return None;
    }
    Some(cell)
}

/// [`owner_of`] of a head that may lead nowhere, also from another thread
/// meanwhile ([`end_head`]).
///
/// # Safety
/// As [`owner_of`].
unsafe fn owner_in<C, T>(context: *mut C) -> *mut T {
    let owned = context.cast::<Owned<C, T>>();
    // SAFETY: as in `owner_of`; every write of the field once the head is
    // handed out is atomic too.
    let owner = unsafe { AtomicPtr::from_ptr(&raw mut (*owned).owner) }
        .load(std::sync::atomic::Ordering::Acquire);
    #[cfg(test)]
    if !owner.is_null()
        && let Some(pause) = tests::PAUSE.take()
    {
        pause();
    }
    owner
}

/// The root thread context of the interpreter whose instance is `instance`,
/// where it has one. It is kept ([`ThreadContext::make_root`]).
///
/// # Safety
/// As [`owner_of_instance`].
unsafe fn root_of(instance: *mut RexxInstance_) -> Option<*mut RexxThreadContext_> {
    // SAFETY: the caller's guarantee.
    let owner = unsafe { owner_of_instance(instance) }?;
    let root = owner.root.load(std::sync::atomic::Ordering::Acquire);
    (!root.is_null()).then_some(root)
}

/// The thread context of the interpreter whose instance is `instance` that
/// this thread is attached to, where it is attached to one.
fn attached_to(instance: *mut RexxInstance_) -> Option<*mut RexxThreadContext_> {
    attached_list(|attached| {
        attached
            .iter()
            .map(|(at, _)| std::ptr::with_exposed_provenance_mut::<RexxThreadContext_>(at.0))
            .find(|&context| {
                // SAFETY: a context stays on this thread's list only while it
                // is attached, and an attached context is kept: the root by
                // `make_root`, an attached activity's by `build_attached`. Its
                // `instance` link is written only when it is built.
                unsafe { (*context).instance == instance }
            })
    })
}

/// The thread context of the innermost native call this thread runs of the
/// interpreter whose instance is `instance`, where it runs one.
fn call_here(instance: *mut RexxInstance_) -> Option<*mut RexxThreadContext_> {
    calls_here()
        .find(|entry| entry.innermost.instance == instance)
        .map(|entry| entry.innermost.context)
}

/// `AttachThread`: a thread running a native call of the instance's
/// interpreter is answered that call's context, and is not attached. A thread
/// already attached to a context of the interpreter, as the thread that
/// created an embedding is to its root, is attached to it once more. Any
/// other thread is attached to an activity of its own
/// (`r[native.threads.attach]`): its callbacks run as that activity until it
/// detaches. Its context is built without the baton and kept, and the
/// interpreter files the activity at the first callback through it
/// ([`build_attached`]). A thread the interpreter refuses
/// ([`crate::values::Baton::refuses_attach`]) is not attached, and the answer
/// is false.
///
/// An instance whose table has no requester attaches the thread to the
/// interpreter's root context, which is kept ([`ThreadContext::make_root`]).
/// Where it has none, nothing is attached and the answer is false.
///
/// # Safety
/// `instance` is an instance a [`ThreadTable`] made, and a non-null
/// `attached` is valid for a write.
unsafe extern "C" fn attach_thread(
    instance: *mut RexxInstance_,
    attached: *mut *mut RexxThreadContext_,
) -> logical_t {
    #[cfg(unix)]
    if !instance.is_null() {
        // SAFETY: the caller guarantees the instance head. Check its
        // immutable process binding before using even a cached attachment.
        let owner = unsafe { owner_in::<RexxInstance_, InstanceOwner>(instance).as_ref() };
        if owner.is_some_and(|owner| {
            inherited_epoch(owner.epoch.load(std::sync::atomic::Ordering::Relaxed))
        }) {
            if !attached.is_null() {
                // SAFETY: the caller guarantees the output pointer.
                unsafe { attached.write(std::ptr::null_mut()) };
            }
            return 0;
        }
    }
    let context = match call_here(instance) {
        Some(context) => Some(context),
        None => match attached_to(instance) {
            Some(context) => {
                attach_here(context.expose_provenance());
                Some(context)
            }
            // SAFETY: the caller guarantees `instance`.
            None => match unsafe { requester_of(instance) } {
                // A thread attaching to an interpreter that has ended gets
                // nothing (`r[native.threads.end]`).
                Some(requester) if requester.refuses_attach() || requester.ending() => None,
                // Built without the baton, so an attach answers while the
                // interpreter's only activity runs a native call that waits
                // for the attaching thread. The context is kept, so a
                // `DetachThread` at any time reads live memory.
                // SAFETY: the caller guarantees `instance`.
                Some(requester) => unsafe { build_attached(instance, requester) }
                    .inspect(|&context| attach_here(context.expose_provenance())),
                // SAFETY: the caller guarantees `instance`.
                None => unsafe { root_of(instance) }
                    .inspect(|&root| attach_here(root.expose_provenance())),
            },
        },
    };
    if !attached.is_null() {
        // SAFETY: the caller guarantees the write.
        unsafe { attached.write(context.unwrap_or(std::ptr::null_mut())) };
    }
    logical_t::from(context.is_some())
}

/// `AddCommandEnvironment`: `handler` becomes the handler of the environment
/// `name`, replacing the one
/// that name had, built-in ones included. A type the header does not define,
/// a null name or a null handler registers nothing. A thread running no
/// native call of the interpreter and attached to none of its contexts is
/// attached for the length of the call ([`command_environment`]).
///
/// # Safety
/// `instance` is an instance a [`ThreadTable`] made, a non-null
/// `name` is NUL-terminated, and a non-null `handler` is a function of the
/// type `kind` names.
unsafe extern "C" fn add_command_environment(
    instance: *mut RexxInstance_,
    name: CSTRING,
    handler: REXXPFN,
    kind: std::ffi::c_int,
) {
    // SAFETY: the caller's guarantees, which are `command_environment`'s.
    unsafe { command_environment(instance, name, handler, kind, false) };
}

/// `StackCommandEnvironment`: as `AddCommandEnvironment`, the handler
/// covering the one in use under `name`; true where it was added.
///
/// # Safety
/// As [`add_command_environment`].
unsafe extern "C" fn stack_command_environment(
    instance: *mut RexxInstance_,
    name: CSTRING,
    handler: REXXPFN,
    kind: std::ffi::c_int,
) -> logical_t {
    // SAFETY: the caller's guarantees, which are `command_environment`'s.
    logical_t::from(unsafe { command_environment(instance, name, handler, kind, true) })
}

/// The two command-environment members: on the context of the native call
/// this thread runs of the instance's interpreter, or else on the context of
/// it this thread is attached to, and from any other thread on the context
/// [`attach_thread`] attaches it to for the length of the call, an activity
/// of its own (`r[native.threads.attach]`). Answers whether a handler was
/// added.
///
/// # Safety
/// As [`add_command_environment`].
unsafe fn command_environment(
    instance: *mut RexxInstance_,
    name: CSTRING,
    handler: REXXPFN,
    kind: std::ffi::c_int,
    stack: bool,
) -> bool {
    let (context, visiting) = match call_here(instance).or_else(|| attached_to(instance)) {
        Some(context) => (context, false),
        None => {
            let mut attached = std::ptr::null_mut();
            // SAFETY: the caller guarantees `instance`, and `attached` is a
            // local.
            if unsafe { attach_thread(instance, &raw mut attached) } == 0 {
                return false;
            }
            (attached, true)
        }
    };
    let added = (|| {
        let mut room = Room::new();
        // SAFETY: the caller guarantees the terminator.
        let (Some(name), Some(handler)) = (
            unsafe { name_of(name) },
            crate::load::CommandHandler::new(handler, kind),
        ) else {
            return false;
        };
        // SAFETY: `context` is a live context: that of a call in flight on
        // this thread, or the root, which `make_root` kept.
        let activation =
            unsafe { innermost_activation(&mut room, context, "AddCommandEnvironment") };
        let Some(activation) = activation else {
            return false;
        };
        if stack {
            activation.stack_command_environment(name, handler);
        } else {
            activation.add_command_environment(name, handler);
        }
        true
    })();
    if visiting {
        // SAFETY: `context` is the one `attach_thread` attached this thread
        // to, which is kept.
        unsafe { detach_thread(context) };
    }
    added
}

/// `Terminate`: ends the instance and returns once it has ended. A thread still attached is not
/// waited for unless it is inside a callback (a thread attached and idle detaches after `Terminate`
/// has returned). From a thread running a call of its interpreter, and for an interpreter no
/// embedding created, it does nothing, as `terminate` refuses while the root activity is active.
///
/// # Safety
/// `instance` is an instance a [`ThreadTable`] made.
unsafe extern "C" fn terminate(instance: *mut RexxInstance_) {
    if call_here(instance).is_some() {
        return;
    }
    // An interpreter that ended by itself, by a panic, still waits for this,
    // though its instance leads to no root any more.
    // SAFETY: the caller guarantees `instance`.
    let root = unsafe { root_of(instance) }.or_else(|| attached_to(instance));
    if embedder().is_some_and(|embedder| embedder.terminate(instance.addr()))
        && let Some(root) = root
    {
        forget_attached(root.addr());
    }
}

/// `Halt`: every activity of the instance's interpreter is asked to halt
/// (`r[native.threads.halt]`), from any thread, whether or not it runs a call
/// of the interpreter. A request after the interpreter ended does nothing.
///
/// # Safety
/// `instance` is an instance a [`ThreadTable`] made.
unsafe extern "C" fn halt(instance: *mut RexxInstance_) {
    if embedder().is_some_and(|embedder| embedder.halt(instance.addr())) {
        return;
    }
    // SAFETY: the caller guarantees `instance`.
    if let Some(requester) = unsafe { live_requester(instance) } {
        requester.post_halt();
    }
}

/// `SetTrace`: external tracing of every activity of the instance's
/// interpreter on or off, from any thread, as [`halt`] reaches them.
///
/// # Safety
/// As [`halt`].
unsafe extern "C" fn set_trace(instance: *mut RexxInstance_, setting: logical_t) {
    let on = setting != 0;
    if embedder().is_some_and(|embedder| embedder.set_trace(instance.addr(), on)) {
        return;
    }
    // SAFETY: the caller guarantees `instance`.
    if let Some(requester) = unsafe { live_requester(instance) } {
        requester.post_trace(on);
    }
}

/// The requester of the interpreter whose instance is `instance`, unless the
/// interpreter has ended ([`crate::values::Baton::ended`]): a request posted
/// after that would wait in an inbox nothing reads.
///
/// # Safety
/// As [`owner_of_instance`].
unsafe fn live_requester(instance: *mut RexxInstance_) -> Option<Requester> {
    // SAFETY: the caller's guarantee.
    unsafe { requester_of(instance) }.filter(|requester| !requester.ended())
}

/// The requester of the interpreter whose instance is `instance`, ended or
/// not, where its table has one.
///
/// # Safety
/// As [`owner_of_instance`].
unsafe fn requester_of(instance: *mut RexxInstance_) -> Option<Requester> {
    // SAFETY: the caller's guarantee.
    unsafe { owner_of_instance(instance) }?
        .requester
        .as_ref()?
        .upgrade()
}

/// The members a redirecting command handler reads and writes its streams
/// through.
mod redirector {
    use super::{Addressed, Need, Redirection, Redirector, addressed, bytes_of, owner_of};
    use crate::layout::{CSTRING, RexxIORedirectorContext_, logical_t};
    use crate::redirect::{Take, Taken, Written};

    /// The redirection `context` is over.
    ///
    /// # Safety
    /// `context` is a redirector context a [`super::RedirectorContext`]
    /// handed out, used during the call it was handed to.
    unsafe fn redirection_of<'a>(context: *mut RexxIORedirectorContext_) -> &'a Redirection<'a> {
        // SAFETY: the caller guarantees the wrapper, whose `owner` is the
        // `&Redirection` it borrows for its lifetime; the reference is shared,
        // and every write goes through the redirector's own cells.
        unsafe { &*owner_of::<RexxIORedirectorContext_, Redirection<'a>>(context) }
    }

    /// The redirector `context` is over.
    ///
    /// # Safety
    /// As [`redirection_of`].
    unsafe fn redirector_of<'a>(context: *mut RexxIORedirectorContext_) -> &'a Redirector {
        // SAFETY: as the caller guarantees.
        unsafe { redirection_of(context) }.redirector
    }

    /// Writes an answer through the two out-parameters, each where it is not
    /// null.
    ///
    /// # Safety
    /// A non-null `data` or `length` is valid for a write.
    unsafe fn answer(data: *mut CSTRING, length: *mut usize, read: Option<(*const u8, usize)>) {
        let (pointer, count) = read.unwrap_or((std::ptr::null(), 0));
        if !data.is_null() {
            // SAFETY: the caller guarantees the write.
            unsafe { data.write(pointer.cast()) };
        }
        if !length.is_null() {
            // SAFETY: the caller guarantees the write.
            unsafe { length.write(count) };
        }
    }

    /// The running call that `redirection` was handed to, where it is in reach.
    fn call_of<'a>(redirection: &Redirection<'a>) -> Addressed<'a> {
        // SAFETY: the exit context is the one that the running call was handed
        // with this redirection, which borrows it.
        unsafe { addressed(redirection.exit.as_ptr(), Need::Run) }
    }

    /// What `member` reads. A line is read from its source before the member
    /// returns, and a condition that the source raises is held for the call as
    /// one that a message it sends raises is. Where the call is out of reach, as
    /// from another thread, nothing is read.
    ///
    /// # Safety
    /// As [`redirector_of`].
    unsafe fn read(
        context: *mut RexxIORedirectorContext_,
        member: impl FnOnce(&Redirector, Take<'_>) -> Option<(*const u8, usize)>,
    ) -> Option<(*const u8, usize)> {
        // SAFETY: as the caller guarantees.
        let redirection = unsafe { redirection_of(context) };
        member(
            redirection.redirector,
            &mut |rest| match call_of(redirection) {
                Addressed::Here(activation, _) => activation.read_redirected(rest),
                Addressed::Elsewhere(..) | Addressed::Refused => Taken::Nothing,
            },
        )
    }

    /// `ReadInput`: the next line, null past the last or with no input. The
    /// bytes live until the command's handler returns.
    ///
    /// # Safety
    /// As [`redirector_of`], and each non-null out-parameter is valid for a
    /// write.
    pub(super) unsafe extern "C" fn read_input(
        context: *mut RexxIORedirectorContext_,
        data: *mut CSTRING,
        length: *mut usize,
    ) {
        // SAFETY: the caller guarantees the context and the writes.
        unsafe { answer(data, length, read(context, Redirector::read_line)) };
    }

    /// `ReadInputBuffer`: every line not yet read as one buffer.
    ///
    /// # Safety
    /// As [`read_input`].
    pub(super) unsafe extern "C" fn read_input_buffer(
        context: *mut RexxIORedirectorContext_,
        data: *mut CSTRING,
        length: *mut usize,
    ) {
        // SAFETY: the caller guarantees the context and the writes.
        unsafe { answer(data, length, read(context, Redirector::read_buffer)) };
    }

    /// One of the write members. Each line goes to its target before the member
    /// returns, and a condition that the target raises is held for the call as
    /// one that a message it sends raises is. A line written where the call is
    /// out of reach, as from another thread, waits for the command's end.
    ///
    /// # Safety
    /// As [`redirector_of`], and a non-null `data` is valid for reads of
    /// `length` bytes.
    unsafe fn write(
        context: *mut RexxIORedirectorContext_,
        error: bool,
        buffered: bool,
        data: CSTRING,
        length: usize,
    ) {
        // SAFETY: the caller guarantees the context and the range.
        let (redirection, Some(bytes)) = (unsafe { redirection_of(context) }, unsafe {
            bytes_of(data, length)
        }) else {
            return;
        };
        let mut give = |error, line: &[u8]| match call_of(redirection) {
            Addressed::Here(activation, _) => activation.write_redirected(error, line),
            Addressed::Elsewhere(..) | Addressed::Refused => Written::Kept,
        };
        let redirector = redirection.redirector;
        if buffered {
            redirector.write_buffer(error, bytes, &mut give);
        } else {
            redirector.write(error, bytes, &mut give);
        }
    }

    /// `WriteOutput`: one output line.
    ///
    /// # Safety
    /// As [`write()`].
    pub(super) unsafe extern "C" fn write_output(
        context: *mut RexxIORedirectorContext_,
        data: CSTRING,
        length: usize,
    ) {
        // SAFETY: as `write`.
        unsafe { write(context, false, false, data, length) };
    }

    /// `WriteError`: one error line.
    ///
    /// # Safety
    /// As [`write()`].
    pub(super) unsafe extern "C" fn write_error(
        context: *mut RexxIORedirectorContext_,
        data: CSTRING,
        length: usize,
    ) {
        // SAFETY: as `write`.
        unsafe { write(context, true, false, data, length) };
    }

    /// `WriteOutputBuffer`: output bytes, split into lines.
    ///
    /// # Safety
    /// As [`write()`].
    pub(super) unsafe extern "C" fn write_output_buffer(
        context: *mut RexxIORedirectorContext_,
        data: CSTRING,
        length: usize,
    ) {
        // SAFETY: as `write`.
        unsafe { write(context, false, true, data, length) };
    }

    /// `WriteErrorBuffer`: error bytes, split into lines.
    ///
    /// # Safety
    /// As [`write()`].
    pub(super) unsafe extern "C" fn write_error_buffer(
        context: *mut RexxIORedirectorContext_,
        data: CSTRING,
        length: usize,
    ) {
        // SAFETY: as `write`.
        unsafe { write(context, true, true, data, length) };
    }

    /// # Safety
    /// As [`redirector_of`].
    pub(super) unsafe extern "C" fn is_input_redirected(
        context: *mut RexxIORedirectorContext_,
    ) -> logical_t {
        // SAFETY: as `redirector_of`.
        logical_t::from(unsafe { redirector_of(context) }.redirects_input())
    }

    /// # Safety
    /// As [`redirector_of`].
    pub(super) unsafe extern "C" fn is_output_redirected(
        context: *mut RexxIORedirectorContext_,
    ) -> logical_t {
        // SAFETY: as `redirector_of`.
        logical_t::from(unsafe { redirector_of(context) }.redirects_output())
    }

    /// # Safety
    /// As [`redirector_of`].
    pub(super) unsafe extern "C" fn is_error_redirected(
        context: *mut RexxIORedirectorContext_,
    ) -> logical_t {
        // SAFETY: as `redirector_of`.
        logical_t::from(unsafe { redirector_of(context) }.redirects_error())
    }

    /// # Safety
    /// As [`redirector_of`].
    pub(super) unsafe extern "C" fn are_output_and_error_same_target(
        context: *mut RexxIORedirectorContext_,
    ) -> logical_t {
        // SAFETY: as `redirector_of`.
        logical_t::from(unsafe { redirector_of(context) }.same_target())
    }

    /// # Safety
    /// As [`redirector_of`].
    pub(super) unsafe extern "C" fn is_redirection_requested(
        context: *mut RexxIORedirectorContext_,
    ) -> logical_t {
        // SAFETY: as `redirector_of`.
        logical_t::from(unsafe { redirector_of(context) }.requested())
    }
}

/// `DetachThread`: ends one attach of this thread to the context
/// [`attach_thread`] answered. The last one of an attached activity's context
/// ends that activity (`r[native.threads.attach]`): its references, strings
/// and buffers are released, its handle and number freed, and its context
/// goes on the instance's free list for the next `AttachThread`. Where this
/// thread runs a call of it, a callback through the context, the activity
/// ends once that callback's member returns. A `DetachThread` from a thread
/// not attached to an attached activity's context, as a second one is, does
/// nothing and returns at once (`r[native.threads.attach.deviation.177]`).
///
/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn detach_thread(context: *mut RexxThreadContext_) {
    #[cfg(unix)]
    {
        // SAFETY: the caller keeps the context head alive.
        let cell = unsafe { owner_in::<RexxThreadContext_, Innermost>(context).as_ref() };
        if cell.is_some_and(|cell| inherited_epoch(cell.epoch)) {
            return;
        }
    }
    let mut room = Room::new();
    match detach_counted(context.addr()) {
        Some(Detached::Last(_attachment)) => {
            // SAFETY: the context is attached until `_attachment` drops, so
            // it is live, and its wrapper's `owner` is its `Innermost`.
            let cell = unsafe { innermost_of(context) };
            if let Some(cell) = cell.filter(|cell| cell.attached.get()) {
                if calls_here().any(|entry| std::ptr::eq(entry.innermost, cell)) {
                    cell.detaching.set(true);
                } else {
                    end_attached(cell);
                }
            }
            return;
        }
        Some(Detached::Still) => return,
        None => {}
    }
    // Decided before any baton is taken, so the misuse cannot wait for the
    // attached thread's message, which may itself wait for this thread.
    // SAFETY: as `whole_number_to_object`.
    if unsafe { foreign_to_attached(context) } {
        return;
    }
    // SAFETY: as `whole_number_to_object`; the call aborts where no native
    // call is in flight on a context no attached activity has.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "DetachThread") });
}

/// Ends the attached activity whose context `cell` is, from the thread that
/// was attached to it, which runs no call of it now: its strings are
/// released, and where the interpreter ended the activity, or no callback had
/// filed one, the context goes on the free list ([`free_attached`]).
fn end_attached(cell: &Innermost) {
    let context = cell.context;
    // Before the context goes on the free list, where another thread may
    // take it.
    cell.strings.take();
    // A context no callback filed has no activity to end, so its detach
    // takes no baton and answers while the interpreter waits for this thread.
    let unfiled = NonNull::new(cell.thread).filter(|&raw| {
        // SAFETY: the context is kept and this thread has not detached, or a
        // callback of its is in flight, so it is live, as `cell` is.
        unsafe { drop_pending(raw) }
    });
    if let Some(raw) = unfiled {
        // SAFETY: as for `drop_pending`, and the context is an attached
        // activity's that no callback filed, so no `Home` holds it.
        unsafe { free_attached(raw) };
    } else if let Some(requester) = cell.requester.clone() {
        // The activity ends with its `Home`, which gives the context up.
        // Where the interpreter has ended, that has happened or will.
        requester.detach_activity(context.addr());
    }
}

/// `HaltThread`: the context's
/// activity is asked to halt. Through an attached activity's context, from
/// a thread foreign to it ([`foreign_to_attached`]), it does nothing and
/// returns at once (`r[native.threads.attach.deviation.177]`).
///
/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn halt_thread(context: *mut RexxThreadContext_) {
    // Decided before any baton is taken, as in `detach_thread`.
    // SAFETY: as `whole_number_to_object`.
    if unsafe { foreign_to_attached(context) } {
        return;
    }
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "HaltThread") }).halt(false);
}

/// `SetThreadTrace`: external
/// tracing of the context's activity on or off. Through an attached
/// activity's context, from a thread foreign to it
/// ([`foreign_to_attached`]), it does nothing and returns at once
/// (`r[native.threads.attach.deviation.177]`).
///
/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn set_thread_trace(context: *mut RexxThreadContext_, setting: logical_t) {
    // Decided before any baton is taken, as in `detach_thread`.
    // SAFETY: as `whole_number_to_object`.
    if unsafe { foreign_to_attached(context) } {
        return;
    }
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_activation(&mut room, context, "SetThreadTrace") })
        .set_trace(false, setting != 0);
}

/// `RaiseConditionObject`: the condition a condition object describes is
/// raised once the call returns.
/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C" fn raise_condition_object(
    context: *mut RexxThreadContext_,
    condition: RexxDirectoryObject,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "RaiseConditionObject") })
        .raise_condition_object(condition.cast(), false);
}

/// `ThrowObject`: the condition a condition object describes is thrown once
/// the call returns (`r[native.calls.throw-object]`).
/// # Safety
/// As [`whole_number_to_object`].
unsafe extern "C-unwind" fn throw_object(
    context: *mut RexxThreadContext_,
    condition: RexxDirectoryObject,
) {
    let mut room = Room::new();
    // SAFETY: as `whole_number_to_object`.
    or_nothing!(unsafe { innermost_to_run(&mut room, context, "ThrowObject") })
        .raise_condition_object(condition.cast(), true);
}

/// # Safety
/// As [`set_object_variable`].
unsafe extern "C" fn allocate_object_memory(
    context: *mut RexxMethodContext_,
    size: usize,
) -> POINTER {
    // SAFETY: as `set_object_variable`.
    let Some(activation) = (unsafe { activation_of(context) }) else {
        return std::ptr::null_mut();
    };
    activation.allocate_object_memory(size)
}

/// # Safety
/// As [`set_object_variable`].
unsafe extern "C" fn free_object_memory(context: *mut RexxMethodContext_, pointer: POINTER) {
    // SAFETY: as `set_object_variable`.
    let Some(activation) = (unsafe { activation_of(context) }) else {
        return;
    };
    activation.free_object_memory(pointer);
}

/// # Safety
/// As [`set_object_variable`].
unsafe extern "C" fn reallocate_object_memory(
    context: *mut RexxMethodContext_,
    pointer: POINTER,
    size: usize,
) -> POINTER {
    // SAFETY: as `set_object_variable`.
    let Some(activation) = (unsafe { activation_of(context) }) else {
        return std::ptr::null_mut();
    };
    activation.reallocate_object_memory(pointer, size)
}

/// The classic API's calls into the running program from a handler it
/// called: `RexxVariablePool` and `RexxCallBack`.
pub mod classic {
    use super::{Activation, Entered, Need, Reached, current_calling, unwind};
    use crate::callbacks::{CallBack, PoolAnswer, PoolRequest};
    use crate::layout::{CONSTRXSTRING, RXSTRING, RexxReturnCode, SHVBLOCK};
    use std::ffi::c_char;

    /// `RXSHV_NEWV`.
    const NEW_VARIABLE: u8 = 0x01;
    /// `RXSHV_LVAR`.
    const LAST_VARIABLE: u8 = 0x02;
    /// `RXSHV_TRUNC`.
    const TRUNCATED: u8 = 0x04;
    /// `RXSHV_BADN`.
    const BAD_NAME: u8 = 0x08;
    /// `RXSHV_MEMFL`.
    const MEMORY_FAILURE: u8 = 0x10;
    /// `RXSHV_BADF`.
    const BAD_FUNCTION: u8 = 0x80;
    /// `RXSHV_NOAVL`.
    pub const POOL_UNAVAILABLE: RexxReturnCode = 144;
    /// `RX_CB_BADP`.
    const CALL_BACK_BAD_PARAMETERS: RexxReturnCode = 1;
    /// `RX_CB_NOTSTARTED`.
    pub const CALL_BACK_NOT_STARTED: RexxReturnCode = 2;
    /// `RX_CB_BADN`.
    const CALL_BACK_NO_LABEL: RexxReturnCode = 8;

    /// The native call this thread runs innermost, under the baton, where
    /// it opened the variable pool and still runs as its activity's.
    fn calling<'a>() -> Option<Reached<'a>> {
        // SAFETY: a call in flight on this thread outlives the callback it
        // makes, as in `super::reached`.
        let calling = unsafe { current_calling().cast::<Entered<'a>>().as_ref() }?;
        // SAFETY: the activation is borrowed for as long as its call is in
        // flight; the reference is shared, as in `super::addressed`.
        let activation = unsafe { &*calling.activation.cast::<Activation<'a>>() };
        let held = activation.hold_baton(Need::Run);
        let reached = Reached::checked(activation, held);
        (!reached.abandoned && reached.variable_pool_open()).then_some(reached)
    }

    /// Where this thread runs a native call, has its interpreter move a session queue it still
    /// holds in process to the service ([`crate::callbacks::Surface::share_session_queue`]):
    /// what a C API operation on the session queue does first, so that it and the program
    /// see one queue.
    pub fn share_session_queue() {
        // SAFETY: as in `calling`.
        let Some(calling) = (unsafe { current_calling().cast::<Entered<'_>>().as_ref() }) else {
            return;
        };
        // SAFETY: as in `calling`.
        let activation = unsafe { &*calling.activation.cast::<Activation<'_>>() };
        let held = activation.hold_baton(Need::Run);
        let reached = Reached::checked(activation, held);
        if !reached.abandoned {
            reached.share_session_queue();
        }
    }

    /// `RexxSetHalt` aimed at this thread: the activity whose native call the thread runs is
    /// halted at its next clause. hostemu's `HI` command makes this call from its handler.
    /// `false` where this thread runs no native call.
    pub fn halt_calling() -> bool {
        ask_calling(|reached| reached.halt(false))
    }

    /// `RexxSetTrace` (`on`) and `RexxResetTrace` aimed at this thread: the external trace of
    /// the activity whose native call the thread runs, as `SetThreadTrace` sets it. `false`
    /// where this thread runs no native call.
    pub fn trace_calling(on: bool) -> bool {
        ask_calling(|reached| reached.set_trace(false, on))
    }

    /// `ask` of the activity whose native call this thread runs; `false` where it runs none, or
    /// one whose call was abandoned.
    fn ask_calling(ask: impl FnOnce(&Reached<'_>)) -> bool {
        // SAFETY: as in `calling`.
        let Some(calling) = (unsafe { current_calling().cast::<Entered<'_>>().as_ref() }) else {
            return false;
        };
        // SAFETY: as in `calling`.
        let activation = unsafe { &*calling.activation.cast::<Activation<'_>>() };
        let held = activation.hold_baton(Need::Data);
        let reached = Reached::checked(activation, held);
        if reached.abandoned {
            return false;
        }
        ask(&reached);
        true
    }

    /// The bytes `string` addresses, empty for a null pointer.
    ///
    /// # Safety
    /// A non-null `strptr` addresses `strlength` readable bytes.
    unsafe fn bytes<'b>(strptr: *const c_char, strlength: usize) -> &'b [u8] {
        if strptr.is_null() {
            return &[];
        }
        // SAFETY: the caller's guarantee.
        unsafe { std::slice::from_raw_parts(strptr.cast(), strlength) }
    }

    /// Hands `value` back through `strptr`/`strlength`: into the caller's
    /// buffer of `capacity` bytes, truncated to it (`RXSHV_TRUNC`), or into a
    /// block `RexxFreeMemory` releases where the caller gave none, its length
    /// then the new capacity.
    ///
    /// # Safety
    /// A non-null `*strptr` addresses `*capacity` writable bytes.
    unsafe fn give(
        strptr: &mut *mut c_char,
        strlength: &mut usize,
        capacity: &mut usize,
        value: &[u8],
    ) -> u8 {
        if strptr.is_null() {
            // SAFETY: `malloc` of a non-zero size; `RexxFreeMemory` is `free`.
            let block = unsafe { libc::malloc(value.len() + 1) }.cast::<u8>();
            if block.is_null() {
                return MEMORY_FAILURE;
            }
            // SAFETY: the block holds `value.len() + 1` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(value.as_ptr(), block, value.len());
                block.add(value.len()).write(0);
            }
            *strptr = block.cast();
            *strlength = value.len();
            *capacity = value.len();
            return 0;
        }
        let kept = value.len().min(*capacity);
        // SAFETY: the caller's buffer holds `capacity` bytes.
        unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), strptr.cast::<u8>(), kept) };
        *strlength = kept;
        if kept < value.len() { TRUNCATED } else { 0 }
    }

    /// Hands a variable pool answer back into the caller's buffer of `*strlength` bytes --
    /// `length` is not its size -- with a NUL after the value where the buffer has room for
    /// one, truncated to it (`RXSHV_TRUNC`, `*strlength` left at the buffer's size), or into a
    /// fresh block where the caller gave none. `*length` is the value's whole length in every
    /// case.
    ///
    /// # Safety
    /// A non-null `*strptr` addresses `*strlength` writable bytes.
    unsafe fn give_pool(
        strptr: &mut *mut c_char,
        strlength: &mut usize,
        length: &mut usize,
        value: &[u8],
    ) -> u8 {
        *length = value.len();
        if strptr.is_null() {
            // SAFETY: as `give`'s own allocation.
            return unsafe { give(strptr, strlength, &mut value.len(), value) };
        }
        let capacity = *strlength;
        let kept = value.len().min(capacity);
        // SAFETY: the caller's buffer holds `capacity` bytes.
        unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), strptr.cast::<u8>(), kept) };
        if kept < value.len() {
            return TRUNCATED;
        }
        if capacity > kept {
            // SAFETY: `kept < capacity`, inside the caller's buffer.
            unsafe { strptr.add(kept).write(0) };
        }
        *strlength = kept;
        0
    }

    /// One block's request, answering its `shvret`.
    ///
    /// # Safety
    /// The block's strings are as the header asks: `shvname` readable for
    /// its length, and a non-null fetch buffer writable for its `strlength`.
    unsafe fn serve(activation: &Activation<'_>, block: &mut SHVBLOCK) -> u8 {
        // The name is read only for the codes that take one, and the value only for a set: for
        // `RXSHV_NEXTV` and a fetch they are the caller's output buffers, which may hold no
        // initialised bytes.
        let request = match block.shvcode {
            code @ (0..=5 | 7) => {
                // SAFETY: the caller's guarantee.
                let name = unsafe { bytes(block.shvname.strptr, block.shvname.strlength) };
                match code {
                    0 | 3 => PoolRequest::Set {
                        name,
                        symbolic: code == 3,
                        // SAFETY: as above, for a set's value.
                        value: unsafe { bytes(block.shvvalue.strptr, block.shvvalue.strlength) },
                    },
                    1 | 4 => PoolRequest::Fetch {
                        name,
                        symbolic: code == 4,
                    },
                    2 | 5 => PoolRequest::Drop {
                        name,
                        symbolic: code == 5,
                    },
                    _ => PoolRequest::Private { name },
                }
            }
            6 => {
                let Some((name, value)) = activation.pool_next() else {
                    return LAST_VARIABLE;
                };
                let mut strptr = block.shvname.strptr.cast_mut();
                // SAFETY: a non-null name buffer is the caller's, of
                // `shvname.strlength` bytes.
                let mut ret = unsafe {
                    give_pool(
                        &mut strptr,
                        &mut block.shvname.strlength,
                        &mut block.shvnamelen,
                        &name,
                    )
                };
                block.shvname.strptr = strptr;
                // SAFETY: as above, for the value buffer.
                ret |= unsafe {
                    give_pool(
                        &mut block.shvvalue.strptr,
                        &mut block.shvvalue.strlength,
                        &mut block.shvvaluelen,
                        &value,
                    )
                };
                return ret;
            }
            _ => return BAD_FUNCTION,
        };
        let fetching = matches!(
            request,
            PoolRequest::Fetch { .. } | PoolRequest::Private { .. }
        );
        match activation.pool_request(request) {
            PoolAnswer::BadName => BAD_NAME,
            PoolAnswer::Served { new, value } => {
                let mut ret = if new { NEW_VARIABLE } else { 0 };
                if fetching && let Some(value) = value {
                    // SAFETY: the caller's guarantee for a fetch buffer.
                    ret |= unsafe {
                        give_pool(
                            &mut block.shvvalue.strptr,
                            &mut block.shvvalue.strlength,
                            &mut block.shvvaluelen,
                            &value,
                        )
                    };
                }
                ret
            }
        }
    }

    /// `RexxVariablePool`: each block of the chain `blocks` served in turn
    /// against the activation that called the running routine, classic
    /// function or exit, answering their return codes OR'ed; `RXSHV_NOAVL`
    /// where this thread runs none.
    ///
    /// # Safety
    /// `blocks` is null or the head of a chain of `SHVBLOCK`s as the header
    /// describes, each live and unaliased for the call.
    pub unsafe fn variable_pool(blocks: *mut SHVBLOCK) -> RexxReturnCode {
        let Some(activation) = calling() else {
            return POOL_UNAVAILABLE;
        };
        let mut answered: RexxReturnCode = 0;
        let mut at = blocks;
        // SAFETY: the caller guarantees each link of the chain.
        while let Some(block) = unsafe { at.as_mut() } {
            // SAFETY: the caller's guarantee for the block's strings.
            let ret = unsafe { serve(&activation, block) };
            block.shvret = ret;
            answered |= RexxReturnCode::from(ret);
            at = block.shvnext;
        }
        answered
    }

    /// C's `atoi` of `text`, as a `short`.
    fn short_value(text: &[u8]) -> i16 {
        use correxxt_cast::CastTruncate;

        let mut rest = text
            .iter()
            .skip_while(|byte| byte.is_ascii_whitespace())
            .peekable();
        let negative = match rest.peek() {
            Some(b'-') => {
                rest.next();
                true
            }
            Some(b'+') => {
                rest.next();
                false
            }
            _ => false,
        };
        let mut value: i64 = 0;
        for &byte in rest.take_while(|byte| byte.is_ascii_digit()) {
            value = (value * 10 + i64::from(byte - b'0')) % (1 << 32);
        }
        if negative {
            value = -value;
        }
        // The `int` atoi answers, cast to `short` as C casts it: the low
        // sixteen bits.
        i16::cast_truncate(value)
    }

    /// `RexxCallBack`: the label `label` of the activation that called the
    /// running external function, run as an internal function over the
    /// `argc` strings at `argv` (a null `strptr` an omitted one). The result
    /// goes into `result`'s buffer where it fits, else into a block
    /// `RexxFreeMemory` releases, and its `atoi` into `rc`. A condition the
    /// call raises, or an `EXIT`, ends the external function here: it
    /// unwinds to the boundary that called it, which re-raises it.
    ///
    /// # Safety
    /// A non-null `label` is NUL-terminated, `argv` holds `argc` strings each
    /// readable for its length, and a non-null `rc` and `result` are
    /// writable, `result`'s non-null buffer for its `strlength`.
    pub unsafe fn call_back(
        label: *const c_char,
        argc: usize,
        argv: *const CONSTRXSTRING,
        rc: *mut i16,
        result: *mut RXSTRING,
    ) -> RexxReturnCode {
        let Some(activation) = calling() else {
            return CALL_BACK_NOT_STARTED;
        };
        // SAFETY: the caller's guarantee for the label.
        let Some(label) = (unsafe { super::name_of(label) }) else {
            return CALL_BACK_BAD_PARAMETERS;
        };
        if argc > 0 && argv.is_null() {
            return CALL_BACK_BAD_PARAMETERS;
        }
        let arguments: Vec<Option<Vec<u8>>> = (0..argc)
            .map(|index| {
                // SAFETY: `argv` holds `argc` strings.
                let argument = unsafe { *argv.add(index) };
                (!argument.strptr.is_null())
                    // SAFETY: the string is readable for its length.
                    .then(|| unsafe { bytes(argument.strptr, argument.strlength) }.to_vec())
            })
            .collect();
        let answered = activation.call_back(label, &arguments);
        let value = match answered {
            CallBack::Returned(value) => value,
            CallBack::NoLabel => {
                if !rc.is_null() {
                    // SAFETY: the caller's guarantee.
                    unsafe { rc.write(0) };
                }
                return CALL_BACK_NO_LABEL;
            }
            CallBack::Ended => {
                drop(activation);
                unwind()
            }
        };
        if !rc.is_null() {
            let short = value.as_deref().map_or(0, short_value);
            // SAFETY: the caller's guarantee.
            unsafe { rc.write(short) };
        }
        // SAFETY: the caller's guarantee.
        if let Some(result) = unsafe { result.as_mut() } {
            match value {
                None => {
                    result.strptr = std::ptr::null_mut();
                    result.strlength = 0;
                }
                Some(value) => {
                    let mut capacity = result.strlength;
                    if value.len() > capacity {
                        result.strptr = std::ptr::null_mut();
                    }
                    // SAFETY: a buffer left in place holds `capacity` bytes.
                    unsafe {
                        give(
                            &mut result.strptr,
                            &mut result.strlength,
                            &mut capacity,
                            &value,
                        )
                    };
                }
            }
        }
        0
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn short_value_is_atoi_cast_to_short() {
            assert_eq!(super::short_value(b"42"), 42);
            assert_eq!(super::short_value(b"  -7x"), -7);
            assert_eq!(super::short_value(b"3 a 0 c"), 3);
            assert_eq!(super::short_value(b"abc"), 0);
            assert_eq!(super::short_value(b"65537"), 1);
        }
    }
}

/// What a stub read through the context, which is the channel
/// `argumentExists` uses.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Seen {
    /// Whether the context published the array the stub was handed.
    pub same_array: bool,
    /// The `flags` word of the argument at index one, read through the
    /// published array; zero where the context published another array.
    pub flags: u16,
}

#[cfg(test)]
const SAW_NOTHING: Seen = Seen {
    same_array: false,
    flags: 0,
};

#[cfg(test)]
thread_local! {
    static SEEN: std::cell::Cell<Seen> = const { std::cell::Cell::new(SAW_NOTHING) };
}

/// What [`reading_stub`] read on its most recent call.
#[cfg(test)]
pub(crate) fn seen() -> Seen {
    SEEN.get()
}

#[cfg(test)]
pub(crate) fn forget_seen() {
    SEEN.set(SAW_NOTHING);
}

/// The signature [`reading_stub`] publishes: an `int` result and one
/// `CSTRING` parameter.
#[cfg(test)]
static READING_TYPES: [u16; 3] = [
    crate::values::code::INT,
    crate::values::code::CSTRING,
    crate::values::ARGUMENT_TERMINATOR,
];

/// A method stub that reads its argument through the context rather than
/// through the parameter, as an extension using `argumentExists` does.
#[cfg(test)]
pub(crate) extern "C-unwind" fn reading_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return READING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one `invoke::method` handed this stub, which
    // holds the `MethodContext` it came from across the call, so the field
    // read is in bounds.
    let published = unsafe { (*context).arguments };
    let same_array = published == arguments;
    let flags = if same_array {
        // SAFETY: the published array is the one this stub was handed, which
        // is `invoke::method`'s own array of `MAX_NATIVE_ARGUMENTS`
        // descriptors, so the element after the return value is inside it.
        // Where the two differ nothing is read.
        unsafe { (*published.add(1)).flags }
    } else {
        0
    };
    SEEN.set(Seen { same_array, flags });
    std::ptr::null_mut()
}

/// The signature [`dropping_stub`] publishes: an `int` result and nothing
/// else.
#[cfg(test)]
static DROPPING_TYPES: [u16; 2] = [crate::values::code::INT, crate::values::ARGUMENT_TERMINATOR];

/// A method stub that drops `CSELF` through the context it was handed, which
/// is the call that recovers the activation with [`owner_of`].
#[cfg(test)]
pub(crate) extern "C-unwind" fn dropping_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one `invoke::method` handed this stub, whose
    // `functions` a `Contexts` wrote, so the table read is in bounds.
    let functions = unsafe { (*context).functions };
    // SAFETY: as above, the table is `METHOD_CONTEXT`.
    let drop_variable = unsafe { (*functions).DropObjectVariable };
    // SAFETY: `context` is the one a `Contexts` handed this call, and the
    // name is a literal.
    unsafe { drop_variable(context, c"CSELF".as_ptr()) };
    std::ptr::null_mut()
}

/// The signature [`thread_table_stub`] publishes: an `int` result and one
/// `RexxStringObject` parameter.
#[cfg(test)]
static THREAD_TABLE_TYPES: [u16; 3] = [
    crate::values::code::INT,
    crate::values::code::REXX_STRING_OBJECT,
    crate::values::ARGUMENT_TERMINATOR,
];

/// The address [`thread_table_stub`] hands `NewPointer`.
#[cfg(test)]
pub(crate) const STUB_POINTER: usize = 0x5eed_0000;

/// The condition number [`thread_table_stub`] hands `RaiseException0`.
#[cfg(test)]
pub(crate) const STUB_CONDITION: usize = 40_001;

/// A method stub that calls `StringLength`, `StringData`,
/// `WholeNumberToObject`, `NewPointer` and `RaiseException0` through the
/// thread context its method context links, and stores what they answered in
/// object variables through the method table: `LENGTH` and `FIRST` for its
/// argument's length and first byte, and `POINTER` for [`STUB_POINTER`].
#[cfg(test)]
pub(crate) extern "C-unwind" fn thread_table_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return THREAD_TABLE_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one a `Contexts` handed this call, which
    // linked its thread context and wrote both tables; element one of the
    // array is this call's argument, whose word `values::descriptor` wrote.
    let (thread, method, string) = unsafe {
        (
            (*context).threadContext,
            &*(*context).functions,
            (*arguments.add(1)).value.value_RexxStringObject,
        )
    };
    // SAFETY: as above.
    let table = unsafe { &*(*thread).functions };
    // SAFETY: every call passes the contexts this call was handed, a literal
    // name, and a handle this call was given or the thread table answered;
    // `StringData`'s bytes are read only where it answered some.
    unsafe {
        let length = (table.StringLength)(thread, string);
        let data = (table.StringData)(thread, string);
        let first = if data.is_null() || length == 0 {
            0
        } else {
            isize::from(*data.cast::<u8>())
        };
        let length = isize::try_from(length).unwrap_or(-1);
        let length = (table.WholeNumberToObject)(thread, length);
        (method.SetObjectVariable)(context, c"LENGTH".as_ptr(), length);
        let first = (table.WholeNumberToObject)(thread, first);
        (method.SetObjectVariable)(context, c"FIRST".as_ptr(), first);
        let pointer = (table.NewPointer)(thread, std::ptr::without_provenance_mut(STUB_POINTER));
        (method.SetObjectVariable)(context, c"POINTER".as_ptr(), pointer.cast());
        (table.RaiseException0)(thread, STUB_CONDITION);
    }
    std::ptr::null_mut()
}

/// A method stub that reads `InterpreterVersion` and `LanguageLevel` through
/// the instance its thread context links, and stores them in the object
/// variables `VERSION` and `LEVEL`.
#[cfg(test)]
pub(crate) extern "C-unwind" fn instance_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one a `Contexts` handed this call, which
    // linked its thread context, that context's instance, and all three
    // tables.
    unsafe {
        let method = &*(*context).functions;
        let thread = (*context).threadContext;
        let table = &*(*thread).functions;
        let instance = (*thread).instance;
        let instance_table = &*(*instance).functions;
        let version = (instance_table.InterpreterVersion)(instance);
        let level = (instance_table.LanguageLevel)(instance);
        let version = (table.WholeNumberToObject)(thread, isize::try_from(version).unwrap_or(-1));
        (method.SetObjectVariable)(context, c"VERSION".as_ptr(), version);
        let level = (table.WholeNumberToObject)(thread, isize::try_from(level).unwrap_or(-1));
        (method.SetObjectVariable)(context, c"LEVEL".as_ptr(), level);
    }
    std::ptr::null_mut()
}

/// A method stub that reaches `HaltThread` through its thread context, which
/// nothing fills.
#[cfg(test)]
pub(crate) extern "C-unwind" fn refusing_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one a `Contexts` handed this call, which linked
    // its thread context and that context's table.
    unsafe {
        let thread = (*context).threadContext;
        ((*(*thread).functions).HaltThread)(thread);
    }
    std::ptr::null_mut()
}

/// A method stub that reaches `ValuesToObject`, which a host with no
/// [`crate::callbacks::Surface`] refuses, then
/// `WholeNumberToObject`, which the host a nesting test builds answers by
/// running a native call of its own, then raises [`STUB_CONDITION`].
#[cfg(test)]
pub(crate) extern "C-unwind" fn nesting_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: as `refusing_stub`; the name is a literal.
    unsafe {
        let thread = (*context).threadContext;
        let table = &*(*thread).functions;
        (table.ValuesToObject)(thread, std::ptr::null_mut(), 0);
        (table.WholeNumberToObject)(thread, 3);
        (table.RaiseException0)(thread, STUB_CONDITION);
    }
    std::ptr::null_mut()
}

/// The signature [`cstring_stub`] publishes: a `CSTRING` result and no
/// parameter.
#[cfg(test)]
static CSTRING_TYPES: [u16; 2] = [
    crate::values::code::CSTRING,
    crate::values::ARGUMENT_TERMINATOR,
];

/// The bytes [`cstring_stub`] answers a pointer to, a NUL inside them.
#[cfg(test)]
pub(crate) static STUB_TEXT: [u8; 15] = *b"answered\0after\0";

/// A method stub answering [`STUB_TEXT`] as its `CSTRING` result.
#[cfg(test)]
pub(crate) extern "C-unwind" fn cstring_stub(
    _context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return CSTRING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: element zero is this call's result descriptor.
    unsafe { (*arguments).value.value_CSTRING = STUB_TEXT.as_ptr().cast() };
    std::ptr::null_mut()
}

/// A method stub answering a null `CSTRING` result, which it leaves as the
/// zeroed word it was handed.
#[cfg(test)]
pub(crate) extern "C-unwind" fn null_cstring_stub(
    _context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return CSTRING_TYPES.as_ptr().cast_mut();
    }
    std::ptr::null_mut()
}

/// The signature [`arglist_stub`] publishes: an `int` result, an `int`
/// parameter, then the argument list.
#[cfg(test)]
static ARGLIST_TYPES: [u16; 4] = [
    crate::values::code::INT,
    crate::values::code::INT,
    crate::values::code::ARGLIST,
    crate::values::ARGUMENT_TERMINATOR,
];

/// A method stub answering its `int` argument.
#[cfg(test)]
pub(crate) extern "C-unwind" fn arglist_stub(
    _context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return ARGLIST_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: the array is `invoke::prepare`'s, whose element one this signature
    // declares an `int` that `values::descriptor` wrote in full.
    unsafe { (*arguments).value.value_int = (*arguments.add(1)).value.value_int };
    std::ptr::null_mut()
}

/// [`arglist_stub`] as a routine.
#[cfg(test)]
pub(crate) extern "C-unwind" fn arglist_routine_stub(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    arglist_stub(std::ptr::null_mut(), arguments)
}

/// The signature [`name_result_stub`] publishes: `NAME` as its result type.
#[cfg(test)]
static NAME_RESULT_TYPES: [u16; 2] = [
    crate::values::code::NAME,
    crate::values::ARGUMENT_TERMINATOR,
];

/// A method stub declaring `NAME` as its result type and writing a `CSTRING`
/// into it, which nothing reads.
#[cfg(test)]
pub(crate) extern "C-unwind" fn name_result_stub(
    _context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return NAME_RESULT_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: element zero is this call's result descriptor.
    unsafe { (*arguments).value.value_CSTRING = STUB_TEXT.as_ptr().cast() };
    std::ptr::null_mut()
}

#[cfg(test)]
thread_local! {
    /// What [`numeric_stub`] read through its call context: digits, fuzz and
    /// form, in that order.
    static NUMERIC_SEEN: std::cell::Cell<Option<(usize, usize, usize)>> =
        const { std::cell::Cell::new(None) };
}

/// What [`numeric_stub`] read on its most recent call.
#[cfg(test)]
pub(crate) fn numeric_seen() -> Option<(usize, usize, usize)> {
    NUMERIC_SEEN.get()
}

/// The value [`numeric_stub`] hands `DoubleToObjectWithPrecision`.
#[cfg(test)]
pub(crate) const STUB_DOUBLE: f64 = 1.5;

/// The signature [`numeric_stub`] publishes: a `RexxObjectPtr` result and no
/// parameter.
#[cfg(test)]
static NUMERIC_TYPES: [u16; 2] = [
    crate::values::code::REXX_OBJECT_PTR,
    crate::values::ARGUMENT_TERMINATOR,
];

/// A routine stub that reads `GetContextDigits`, `GetContextFuzz` and
/// `GetContextForm` through the call-context table, and answers the object
/// `DoubleToObjectWithPrecision` builds for [`STUB_DOUBLE`] at the digits it
/// read, which is what `rxmath`'s `NumericFormatter` does.
#[cfg(test)]
pub(crate) extern "C-unwind" fn numeric_stub(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return NUMERIC_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one a `Contexts` handed this call, which
    // linked its thread context and wrote both tables, and element zero is
    // this call's result descriptor.
    unsafe {
        let calls = &*(*context).functions;
        let thread = (*context).threadContext;
        let table = &*(*thread).functions;
        let digits = (calls.GetContextDigits)(context);
        let fuzz = (calls.GetContextFuzz)(context);
        let form = (calls.GetContextForm)(context);
        NUMERIC_SEEN.set(Some((digits, fuzz, form)));
        let object = (table.DoubleToObjectWithPrecision)(thread, STUB_DOUBLE, digits);
        (*arguments).value.value_RexxObjectPtr = object;
    }
    std::ptr::null_mut()
}

#[cfg(test)]
thread_local! {
    /// The thread context [`stashing_stub`] was last handed.
    static STASH: std::cell::Cell<*mut RexxThreadContext_> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// A method stub that keeps the thread context its method context links, as
/// an extension may.
#[cfg(test)]
pub(crate) extern "C-unwind" fn stashing_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the one a `Contexts` handed this call.
    STASH.set(unsafe { (*context).threadContext });
    std::ptr::null_mut()
}

/// The thread context [`stashing_stub`] kept.
#[cfg(test)]
pub(crate) fn stashed() -> *mut RexxThreadContext_ {
    STASH.get()
}

/// The value [`stash_using_stub`] hands `WholeNumberToObject`.
#[cfg(test)]
pub(crate) const STASHED_NUMBER: isize = 42;

/// A method stub answering what `WholeNumberToObject` builds for
/// [`STASHED_NUMBER`] through the thread context [`stashing_stub`] kept,
/// rather than through the one its own method context links.
#[cfg(test)]
pub(crate) extern "C-unwind" fn stash_using_stub(
    _context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return NUMERIC_TYPES.as_ptr().cast_mut();
    }
    let thread = STASH.get();
    // SAFETY: `thread` is a thread context a `ThreadContext` handed out, which
    // the test keeps alive, and element zero is this call's result.
    unsafe {
        let object = ((*(*thread).functions).WholeNumberToObject)(thread, STASHED_NUMBER);
        (*arguments).value.value_RexxObjectPtr = object;
    }
    std::ptr::null_mut()
}

/// A method stub that reaches `WholeNumberToObject`, which the host a nesting
/// test builds answers by running a native call of its own, and then raises
/// [`STUB_CONDITION`], both through its thread context.
#[cfg(test)]
pub(crate) extern "C-unwind" fn nest_then_raise_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    // SAFETY: as `refusing_stub`.
    unsafe {
        let thread = (*context).threadContext;
        let table = &*(*thread).functions;
        (table.WholeNumberToObject)(thread, 3);
        (table.RaiseException0)(thread, STUB_CONDITION);
    }
    std::ptr::null_mut()
}

#[cfg(test)]
thread_local! {
    /// What [`throwing_stub`] reached: its guard's drop, and the code after
    /// its `Throw` call.
    pub(crate) static THROWN: std::cell::Cell<(bool, bool)> =
        const { std::cell::Cell::new((false, false)) };
    /// Which `Throw` member [`throwing_stub`] calls: `ThrowException0`, `1`,
    /// `2`, `ThrowException` and `ThrowCondition`, in that order.
    pub(crate) static THROW_WITH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A method stub that throws [`STUB_CONDITION`] through its method context
/// with a guard alive, and records in [`THROWN`] what ran.
#[cfg(test)]
pub(crate) extern "C-unwind" fn throwing_stub(
    context: *mut crate::layout::RexxMethodContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            THROWN.set((true, THROWN.get().1));
        }
    }
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    let _guard = Guard;
    // SAFETY: as `refusing_stub`; the name is a literal with its terminator.
    unsafe {
        let table = &*(*context).functions;
        let none = std::ptr::null_mut();
        match THROW_WITH.get() {
            0 => (table.ThrowException0)(context, STUB_CONDITION),
            1 => (table.ThrowException1)(context, STUB_CONDITION, none),
            2 => (table.ThrowException2)(context, STUB_CONDITION, none, none),
            3 => (table.ThrowException)(context, STUB_CONDITION, std::ptr::null_mut()),
            _ => (table.ThrowCondition)(
                context,
                c"USER STUB".as_ptr(),
                std::ptr::null_mut(),
                none,
                none,
            ),
        }
    }
    THROWN.set((THROWN.get().0, true));
    std::ptr::null_mut()
}

/// [`throwing_stub`] for a routine, through its call context.
#[cfg(test)]
pub(crate) extern "C-unwind" fn throwing_routine_stub(
    context: *mut crate::layout::RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            THROWN.set((true, THROWN.get().1));
        }
    }
    if arguments.is_null() {
        return DROPPING_TYPES.as_ptr().cast_mut();
    }
    let _guard = Guard;
    // SAFETY: as `refusing_stub`; the name is a literal with its terminator.
    unsafe {
        let table = &*(*context).functions;
        let none = std::ptr::null_mut();
        match THROW_WITH.get() {
            0 => (table.ThrowException0)(context, STUB_CONDITION),
            1 => (table.ThrowException1)(context, STUB_CONDITION, none),
            2 => (table.ThrowException2)(context, STUB_CONDITION, none, none),
            3 => (table.ThrowException)(context, STUB_CONDITION, std::ptr::null_mut()),
            _ => (table.ThrowCondition)(
                context,
                c"USER STUB".as_ptr(),
                std::ptr::null_mut(),
                none,
                none,
            ),
        }
    }
    THROWN.set((THROWN.get().0, true));
    std::ptr::null_mut()
}

#[cfg(test)]
thread_local! {
    /// The thread context [`raising_hook`] or [`refusing_hook`] was last
    /// handed.
    static HOOKED: std::cell::Cell<*mut RexxThreadContext_> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// The thread context a hook stub was last handed.
#[cfg(test)]
pub(crate) fn hooked() -> *mut RexxThreadContext_ {
    HOOKED.get()
}

/// A package hook that keeps the thread context it is handed and raises
/// [`STUB_CONDITION`] through it.
#[cfg(test)]
pub(crate) extern "C-unwind" fn raising_hook(thread: *mut RexxThreadContext_) {
    HOOKED.set(thread);
    // SAFETY: `thread` is the context `invoke::hook` handed this call.
    unsafe { ((*(*thread).functions).RaiseException0)(thread, STUB_CONDITION) };
}

/// A package hook that reaches `ValuesToObject`, which a host with no
/// [`crate::callbacks::Surface`] refuses, and then raises [`STUB_CONDITION`].
#[cfg(test)]
pub(crate) extern "C-unwind" fn refusing_hook(thread: *mut RexxThreadContext_) {
    HOOKED.set(thread);
    // SAFETY: as `raising_hook`; the name is a literal.
    unsafe {
        let table = &*(*thread).functions;
        (table.ValuesToObject)(thread, std::ptr::null_mut(), 0);
        (table.RaiseException0)(thread, STUB_CONDITION);
    }
}

#[cfg(test)]
mod tests {
    use super::{ThreadContext, owner_of, value_of};
    use crate::callbacks::fake::{FakeHost, Held};
    use crate::layout::{
        CSTRING, Owned, RexxCallContext_, RexxExitContext_, RexxIORedirectorContext_,
        RexxMethodContext_, RexxObjectPtr, RexxObjectPtr_, RexxStringObject, RexxThreadContext_,
        RexxThreadInterface, ValueDescriptor, ValueUnion, logical_t, recording_refusals,
    };
    use crate::values::{
        self, CStringPool, Conversion, Converted, Repr, Value, code, descriptor, repr, rows,
    };
    use correxxt_cast::CastTruncate;
    use correxxt_core::ObjRef;

    #[test]
    fn root_pool_survives_until_the_last_room_and_is_cleared_at_close() {
        use super::{RootAdmission, lock};
        use std::sync::mpsc;

        let root = RootAdmission::new(17);
        let reach = root.reaching.enter().expect("admitted room");
        let mut copies = lock(&root.copies);
        copies
            .strings
            .writable(ObjRef::NIL, 16)
            .expect("buffer copy");
        let pointer = copies
            .strings
            .writable_address(ObjRef::NIL)
            .expect("writable bytes");
        std::thread::scope(|scope| {
            let (done, completed) = mpsc::channel();
            let admission = &root;
            scope.spawn(move || {
                admission.close();
                done.send(()).unwrap();
            });
            while !root.reaching.closed() {
                std::thread::yield_now();
            }
            assert!(root.reaching.enter().is_none());
            assert_eq!(copies.strings.writable_address(ObjRef::NIL), Some(pointer));
            assert!(completed.try_recv().is_err());
            drop(copies);
            // The lexical conversion and pool borrow have ended, but the
            // Room's reach count still holds native admission open.
            assert!(completed.try_recv().is_err());
            drop(reach);
            completed.recv().unwrap();
        });
        // Closing admission does not end the native base's copy lifetime.
        // Reclaim the base first, then clear; repeated clear is harmless.
        assert_eq!(
            lock(&root.copies).strings.writable_address(ObjRef::NIL),
            Some(pointer)
        );
        root.clear();
        assert!(
            lock(&root.copies)
                .strings
                .writable_address(ObjRef::NIL)
                .is_none()
        );
        root.clear();
    }

    #[test]
    fn string_copy_keys_keep_the_whole_handle_identity() {
        let before = ObjRef::heap(7, 1);
        let after = ObjRef::heap(7, 2);
        let mut pool = CStringPool::new();
        let one = pool.intern_for(before, b"one");
        let two = pool.intern_for(after, b"two");
        assert_ne!(one, two);
        assert_eq!(pool.intern_for(before, b"not reread"), one);
        assert_eq!(pool.intern_for(after, b"not reread"), two);
        pool.writable(before, 8).unwrap();
        pool.writable(after, 16).unwrap();
        pool.forget(before);
        assert_eq!(pool.bytes_at(one), None);
        assert_eq!(pool.bytes_at(two), Some(b"two".as_slice()));
        assert_eq!(pool.intern_for(after, b"moved key"), two);
        assert_eq!(pool.writable_length(before), None);
        assert_eq!(pool.writable_length(after), Some(16));
    }

    #[test]
    fn the_root_admission_owns_only_sendable_state() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<super::EmbeddingRoot>();
    }

    #[test]
    fn root_conditions_and_frame_survive_lexical_activations() {
        use super::RootCopies;

        let mut copies = RootCopies::default();
        let mut host = FakeHost::new();
        {
            let activation = values::Activation::new_root(
                Conversion {
                    host: (&mut host).into(),
                    strings: &mut copies.strings,
                },
                &copies.conditions,
                17,
            );
            assert_eq!(activation.frame(), Some(17));
            assert_eq!(activation.pending(), None);
            activation.raise(40_001);
            activation.stick(super::INVALID_THREAD);
        }
        {
            let activation = values::Activation::new_root(
                Conversion {
                    host: (&mut host).into(),
                    strings: &mut copies.strings,
                },
                &copies.conditions,
                17,
            );
            assert_eq!(activation.frame(), Some(17));
            assert_eq!(activation.pending(), Some(super::INVALID_THREAD));
            activation.clear_pending();
            assert_eq!(activation.pending(), Some(super::INVALID_THREAD));
            activation.clear_sticky();
        }
        let activation = values::Activation::new_root(
            Conversion {
                host: (&mut host).into(),
                strings: &mut copies.strings,
            },
            &copies.conditions,
            17,
        );
        assert_eq!(activation.pending(), None);
    }

    #[test]
    fn root_close_waits_for_room_and_cleans_once() {
        use super::Reaching;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc;

        let reaching = Reaching::default();
        let reaches = AtomicUsize::new(0);
        let room = reaching.enter().unwrap();
        std::thread::scope(|scope| {
            let (done, completed) = mpsc::channel();
            // The first closer shuts admission, but it cannot run cleanup
            // while the Room is still alive. A second closer must wait too.
            let first = done.clone();
            let reaching = &reaching;
            let reaches = &reaches;
            scope.spawn(move || {
                reaching.close(|| {
                    reaches.fetch_add(1, Ordering::SeqCst);
                });
                first.send(()).unwrap();
            });
            while !reaching.closed() {
                std::thread::yield_now();
            }
            assert!(reaching.enter().is_none());
            scope.spawn(move || {
                reaching.close(|| {
                    reaches.fetch_add(1, Ordering::SeqCst);
                });
                done.send(()).unwrap();
            });
            assert_eq!(reaches.load(Ordering::SeqCst), 0);
            assert!(completed.try_recv().is_err());
            drop(room);
            completed.recv().unwrap();
            completed.recv().unwrap();
            assert_eq!(reaches.load(Ordering::SeqCst), 1);
        });
    }

    /// Runs `body` with the thread context and table of a native call `host`
    /// serves, recording the first member it refused.
    fn with_thread<R>(
        host: &mut FakeHost,
        body: impl FnOnce(*mut RexxThreadContext_, &RexxThreadInterface) -> R,
    ) -> (R, Option<&'static str>) {
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: host.into(),
            strings: &mut strings,
        });
        ThreadContext::new().enter(&activation, |contexts| {
            let context = contexts.method().as_ptr();
            // SAFETY: `context` is the one this `Contexts` built, which links
            // the thread context and its table.
            let (thread, table) = unsafe {
                let thread = (*context).threadContext;
                (thread, &*(*thread).functions)
            };
            recording_refusals(|| body(thread, table))
        })
    }

    /// Runs `body` with the method context of a native call `host` serves,
    /// recording the first member it refused.
    fn with_method<R>(
        host: &mut FakeHost,
        body: impl FnOnce(*mut RexxMethodContext_) -> R,
    ) -> (R, Option<&'static str>) {
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: host.into(),
            strings: &mut strings,
        });
        ThreadContext::new().enter(&activation, |contexts| {
            let context = contexts.method().as_ptr();
            recording_refusals(|| body(context))
        })
    }

    /// [`with_method`] for the call context.
    fn with_call<R>(
        host: &mut FakeHost,
        body: impl FnOnce(*mut RexxCallContext_) -> R,
    ) -> (R, Option<&'static str>) {
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: host.into(),
            strings: &mut strings,
        });
        ThreadContext::new().enter(&activation, |contexts| {
            let context = contexts.call().as_ptr();
            recording_refusals(|| body(context))
        })
    }

    /// A descriptor of `code` over `value`.
    fn described(code: u16, value: ValueUnion) -> ValueDescriptor {
        ValueDescriptor {
            value,
            r#type: code,
            flags: 0,
        }
    }

    /// **`AttachThread` attaches to the root context, which is kept**: with
    /// no root context yet it answers false and writes null, and once a
    /// context is made the root it answers that context, kept so a thread
    /// that read it from the instance never addresses freed memory. A second
    /// context does not replace the root and is not kept.
    #[test]
    fn attach_thread_reaches_the_kept_root_and_nothing_before_it() {
        let table = super::ThreadTable::new();
        let instance = table.instance();
        let attach = || {
            let mut attached = std::ptr::NonNull::<RexxThreadContext_>::dangling().as_ptr();
            // SAFETY: `instance` is the instance `table` made, whose
            // `functions` is the static instance table; `attached` is a live
            // local.
            let answered =
                unsafe { ((*(*instance).functions).AttachThread)(instance, &raw mut attached) };
            (answered, attached)
        };
        let kept = |thread: &ThreadContext| {
            // SAFETY: the allocation is live while `thread` is; the flag is
            // atomic.
            unsafe { &(*thread.home.0.as_ptr()).kept }.load(std::sync::atomic::Ordering::Acquire)
        };

        let root = ThreadContext::linking(&table);
        assert_eq!(attach(), (0, std::ptr::null_mut()));
        assert!(!kept(&root));

        root.make_root();
        assert!(kept(&root));
        assert_eq!(attach(), (1, root.pointer()));

        let other = ThreadContext::linking(&table);
        other.make_root();
        assert!(!kept(&other));
        assert_eq!(attach(), (1, root.pointer()));

        super::forget_attached(root.address());
    }

    /// A baton nothing takes.
    struct Inert;
    impl values::Baton for Inert {
        fn take_unless_held(&self) -> bool {
            true
        }
        fn release(&self) {}
        fn held_here(&self) -> bool {
            false
        }
    }

    /// An interpreter's table and root context, with a weak hold of its baton,
    /// which its contexts keep.
    fn interpreter() -> (
        super::InterpreterTable,
        ThreadContext,
        std::sync::Weak<Inert>,
    ) {
        let baton = std::sync::Arc::new(Inert);
        let weak = std::sync::Arc::downgrade(&baton);
        let constants = values::Constants {
            nil: std::ptr::without_provenance_mut(8),
            true_object: std::ptr::without_provenance_mut(16),
            false_object: std::ptr::without_provenance_mut(24),
            null_string: std::ptr::without_provenance_mut(32),
        };
        let table = super::ThreadTable::requesting(baton, constants);
        let root = ThreadContext::linking(&table);
        root.make_root();
        (table.into(), root, weak)
    }

    /// Ends as many interpreters as leave none of an earlier one's memory.
    fn end_many() {
        for _ in 0..=super::Kept::MOST {
            drop(interpreter());
        }
    }

    /// **What an ended interpreter leaves is freed once enough others have
    /// ended**: its root context, and the ones of attached activities that
    /// ended before it, that were never filed, and that it still held.
    #[test]
    fn an_ended_interpreters_contexts_are_freed_after_others() {
        let (table, root, baton) = interpreter();
        let address = || table.build_attached_context().expect("a requester");
        let detached = address();
        drop(table.take_pending(detached));
        assert_eq!(address(), detached, "the ended activity's is taken first");
        let held = table.take_pending(detached);
        let _pending = address();
        drop(table);
        drop((root, held));
        assert!(baton.upgrade().is_some(), "kept for a while");
        end_many();
        assert!(baton.upgrade().is_none(), "freed");
    }

    /// **A context and an instance lead nowhere once their interpreter has
    /// ended, and are refused, also when what they led to is freed**: the context makes no string, is attached to nothing and
    /// detaches from nothing, and the instance attaches no thread and halts
    /// nothing.
    #[test]
    fn an_ended_interpreters_addresses_are_refused_for_good() {
        let (table, root, baton) = interpreter();
        let (context, instance) = (root.pointer(), table.instance());
        root.set_application_data(7);
        drop((table, root));
        // At once, while what they led to is still there: a call that began
        // later could still run on it as it is freed.
        // SAFETY: as below.
        unsafe {
            assert!(super::innermost_of(context).is_none());
            assert!(super::owner_of_instance(instance).is_none());
        }
        assert!(baton.upgrade().is_some(), "kept for a while");
        end_many();
        assert!(baton.upgrade().is_none(), "freed");
        // SAFETY: a kept context's and an instance's heads are never freed.
        unsafe {
            let members = &*(*context).functions;
            assert_eq!(
                (members.NewStringFromAsciiz)(context, c"a".as_ptr()),
                std::ptr::null_mut()
            );
            assert!(members.RexxNil.is_null());
            assert_eq!((members.GetInterpreterInstance)(context), instance);
            (members.DetachThread)(context);
            let members = &*(*instance).functions;
            assert_eq!((*instance).applicationData.addr(), 7);
            let mut attached = context;
            assert_eq!((members.AttachThread)(instance, &raw mut attached), 0);
            assert!(attached.is_null());
            (members.Halt)(instance);
            (members.SetTrace)(instance, 1);
            (members.Terminate)(instance);
        }
    }

    thread_local! {
        /// What this thread's next call that finds an owner does before it
        /// uses it ([`super::owner_in`]), as if other threads ran meanwhile.
        pub(super) static PAUSE: std::cell::Cell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::Cell::new(None) };
    }

    /// **No call that begins after the end runs on memory as it is freed**:
    /// each member pauses where it has found something, while as many other
    /// interpreters end as free it, and none finds anything.
    #[test]
    fn a_call_after_the_end_never_runs_on_freed_memory() {
        type Call = unsafe fn(*mut RexxThreadContext_, *mut super::RexxInstance_);
        // SAFETY: for each, the caller hands over a kept context's head or an
        // instance's, whose links are to a table that is there.
        let calls: [(&str, Call); 7] = [
            ("NewStringFromAsciiz", |context, _| unsafe {
                ((*(*context).functions).NewStringFromAsciiz)(context, c"a".as_ptr());
            }),
            ("HaltThread", |context, _| unsafe {
                ((*(*context).functions).HaltThread)(context);
            }),
            ("DetachThread", |context, _| unsafe {
                ((*(*context).functions).DetachThread)(context);
            }),
            ("AttachThread", |_, instance| unsafe {
                let mut attached = std::ptr::null_mut();
                ((*(*instance).functions).AttachThread)(instance, &raw mut attached);
            }),
            ("Halt", |_, instance| unsafe {
                ((*(*instance).functions).Halt)(instance);
            }),
            ("SetTrace", |_, instance| unsafe {
                ((*(*instance).functions).SetTrace)(instance, 1);
            }),
            ("Terminate", |_, instance| unsafe {
                ((*(*instance).functions).Terminate)(instance);
            }),
        ];
        for (name, call) in calls {
            // At once, and when the context's state is freed but not yet the
            // instance's.
            for others in [0, 1] {
                let (table, root, baton) = interpreter();
                let (context, instance) = (root.pointer(), table.instance());
                drop((table, root));
                (0..others).for_each(|_| end_many());
                PAUSE.set(Some(Box::new(move || {
                    end_many();
                    end_many();
                    assert!(baton.upgrade().is_some(), "{name} runs on freed memory");
                })));
                // SAFETY: a kept context's and an instance's heads are never
                // freed.
                unsafe { call(context, instance) };
                assert!(PAUSE.take().is_some(), "{name} found something");
            }
        }
        // The pause does come where a call finds something.
        let (table, _root, _) = interpreter();
        PAUSE.set(Some(Box::new(|| ())));
        // SAFETY: the instance is live.
        unsafe { calls[4].1(std::ptr::null_mut(), table.instance()) };
        assert!(PAUSE.take().is_none());
    }

    /// **A context a thread is attached to outlasts any number of ended
    /// interpreters**, until the thread detaches or ends.
    #[test]
    fn an_attached_threads_context_is_not_freed() {
        let (table, root, baton) = interpreter();
        let address = root.address();
        drop((table, root));
        super::attach_current_thread(address);
        std::thread::spawn(move || {
            super::attach_current_thread(address);
            end_many();
        })
        .join()
        .expect("the other thread");
        end_many();
        assert!(baton.upgrade().is_some(), "freed under an attached thread");
        super::forget_attached(address);
        // The first round ends the table, which a call may be reading.
        end_many();
        end_many();
        assert!(baton.upgrade().is_none(), "kept after the last detach");
    }

    /// **A host's own destructor detaches as its thread ends**, of a key made before the
    /// library's or after it: the context is then free, as one is whose thread detached before.
    #[cfg(unix)]
    #[test]
    fn a_context_detached_in_a_hosts_destructor_is_freed() {
        extern "C" fn detaches(context: *mut libc::c_void) {
            let last = matches!(
                super::detach_counted(context.addr()),
                Some(super::Detached::Last(_))
            );
            DETACHED.fetch_add(usize::from(last), std::sync::atomic::Ordering::Relaxed);
        }
        static DETACHED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn host_key() -> libc::pthread_key_t {
            let mut key = 0;
            // SAFETY: `key` is a place for the new key, and `detaches` takes the value it held.
            assert_eq!(
                unsafe { libc::pthread_key_create(&raw mut key, Some(detaches)) },
                0
            );
            key
        }
        let early = host_key();
        super::late_key().expect("a key");
        let late = host_key();
        for (key, detached) in [(early, 1), (late, 2)] {
            let (table, root, baton) = interpreter();
            let address = root.address();
            drop((table, root));
            std::thread::spawn(move || {
                super::attach_current_thread(address);
                // SAFETY: the key was made above, and `detaches` only compares the address.
                unsafe { libc::pthread_setspecific(key, std::ptr::without_provenance(address)) };
            })
            .join()
            .expect("the attached thread");
            assert_eq!(
                DETACHED.load(std::sync::atomic::Ordering::Relaxed),
                detached
            );
            // The first round ends the table, which a call may be reading.
            end_many();
            end_many();
            assert!(baton.upgrade().is_none(), "kept after the detach");
        }
    }

    /// **An interpreter's table carries its constants from the start**: a
    /// context linking it reads them before any call is entered, as a thread
    /// that attached through the instance does before its first callback.
    #[test]
    fn a_requesting_table_carries_its_constants_before_any_call() {
        struct Inert;
        impl values::Baton for Inert {
            fn take_unless_held(&self) -> bool {
                true
            }
            fn release(&self) {}
            fn held_here(&self) -> bool {
                false
            }
        }
        let constants = || values::Constants {
            nil: std::ptr::without_provenance_mut(8),
            true_object: std::ptr::without_provenance_mut(16),
            false_object: std::ptr::without_provenance_mut(24),
            null_string: std::ptr::without_provenance_mut(32),
        };
        let table = super::ThreadTable::requesting(std::sync::Arc::new(Inert), constants());
        assert_eq!(ThreadContext::linking(&table).constants(), constants());
    }

    /// **The construction members answer through the thread table**: a
    /// string from a length and from a terminator, a number read into a
    /// caller's variable, a descriptor's value as an object and an object as
    /// a descriptor's value, and an array of descriptors.
    #[test]
    fn the_construction_members_answer_through_the_thread_table() {
        let mut host = FakeHost::new();
        let seven = host.text(b"7");
        let seven = host.locals.register(seven);
        let letters = host.text(b"abc");
        let letters = host.locals.register(letters);
        let (answers, refused) = with_thread(&mut host, |thread, table| {
            let mut number = 0i32;
            let mut hello = described(
                code::CSTRING,
                ValueUnion {
                    value_CSTRING: c"hello".as_ptr(),
                },
            );
            let mut int = described(code::INT, ValueUnion { value_int64_t: 0 });
            let mut refused = described(code::INT, ValueUnion { value_int64_t: 0 });
            let mut pair = [
                described(code::INT, ValueUnion { value_int: 5 }),
                described(
                    code::CSTRING,
                    ValueUnion {
                        value_CSTRING: c"q".as_ptr(),
                    },
                ),
            ];
            // SAFETY: every pointer is to a live local or a literal, and each
            // descriptor's member is the one its code names.
            unsafe {
                let string = (table.NewString)(thread, c"abcdef".as_ptr(), 3);
                let asciiz = (table.NewStringFromAsciiz)(thread, c"xyz".as_ptr());
                let fits = (table.ObjectToInt32)(thread, seven, &raw mut number);
                let value = (table.ValueToObject)(thread, &raw mut hello);
                let converted = (table.ObjectToValue)(thread, seven, &raw mut int);
                let rejected = (table.ObjectToValue)(thread, letters, &raw mut refused);
                let array = (table.ValuesToObject)(thread, pair.as_mut_ptr(), 2);
                (
                    string,
                    asciiz,
                    (fits, number),
                    value,
                    (converted, int.value.value_int),
                    rejected,
                    array,
                )
            }
        });
        assert_eq!(refused, None);
        let (string, asciiz, number, value, int, rejected, array) = answers;
        let bytes = |host: &FakeHost, handle| host.bytes(host.locals.resolve(handle)?);
        assert_eq!(bytes(&host, string.cast()), Some(b"abc".to_vec()));
        assert_eq!(bytes(&host, asciiz.cast()), Some(b"xyz".to_vec()));
        assert_eq!(number, (1, 7));
        assert_eq!(bytes(&host, value), Some(b"hello".to_vec()));
        assert_eq!(int, (1, 7));
        assert_eq!(rejected, 0);
        assert_eq!(
            host.cleared, 1,
            "the refused conversion's condition was kept"
        );
        let items = host
            .items(
                host.locals
                    .resolve(array.cast())
                    .expect("the array is registered"),
            )
            .expect("an array");
        let items: Vec<Option<Vec<u8>>> = items.into_iter().map(|item| host.bytes(item?)).collect();
        assert_eq!(items, [Some(b"5".to_vec()), Some(b"q".to_vec())]);
    }

    /// **The condition members reach the host's held condition**: a raise
    /// with substitutions hands the host an array of them, `CheckCondition`
    /// and `ClearCondition` read and clear it, `GetConditionInfo` answers
    /// its object, and `DecodeConditionInfo` reads a directory's entries.
    #[test]
    fn the_condition_members_hold_read_and_clear_the_hosts_condition() {
        use crate::callbacks::fake::Held;
        use crate::layout::RexxCondition;

        let mut host = FakeHost::new();
        host.displayed = 40;
        let sub = host.text(b"sub");
        let sub = host.locals.register(sub);
        let directory = host.text(b"directory");
        host.condition = directory;
        for (name, text) in [
            (&b"CODE"[..], &b"88.917"[..]),
            (b"RC", b"88"),
            (b"POSITION", b"3"),
            (b"CONDITION", b"SYNTAX"),
            (b"MESSAGE", b"a message"),
        ] {
            let value = host.text(text);
            host.entries.push((directory, name.to_vec(), value));
        }
        let (answers, refused) = with_thread(&mut host, |thread, table| {
            let mut decoded = std::mem::MaybeUninit::<RexxCondition>::uninit();
            // SAFETY: every handle is registered or answered by the table,
            // the name is a literal, and `decoded` is written in full.
            unsafe {
                (table.RaiseException1)(thread, 88_917, sub);
                let raised = (table.CheckCondition)(thread);
                let info = (table.GetConditionInfo)(thread);
                (table.DecodeConditionInfo)(thread, info, decoded.as_mut_ptr());
                let displayed = (table.DisplayCondition)(thread);
                (table.ClearCondition)(thread);
                let cleared = (table.CheckCondition)(thread);
                (table.RaiseCondition)(
                    thread,
                    c"user thing".as_ptr(),
                    std::ptr::null_mut(),
                    sub,
                    std::ptr::null_mut(),
                );
                (raised, info, decoded.assume_init(), displayed, cleared)
            }
        });
        assert_eq!(refused, None);
        let (raised, info, decoded, displayed, cleared) = answers;
        assert_eq!((raised, cleared, displayed), (1, 0, 40));
        assert_eq!(host.locals.resolve(info.cast()), Some(directory));
        assert_eq!(
            (decoded.code, decoded.rc, decoded.position),
            (88_917, 88, 3)
        );
        let bytes = |handle: *mut crate::layout::RexxStringObject_| {
            host.bytes(host.locals.resolve(handle.cast())?)
        };
        assert_eq!(bytes(decoded.conditionName), Some(b"SYNTAX".to_vec()));
        assert_eq!(bytes(decoded.message), Some(b"a message".to_vec()));
        assert!(decoded.errortext.is_null() && decoded.additional.is_null());
        let sub = host.locals.resolve(sub);
        assert_eq!(
            host.held,
            Some(Held::Named(b"USER THING".to_vec(), [None, sub, None]))
        );
    }

    /// **`Throw` reports a handle the call does not hold as 93.911 naming its
    /// argument**, as `ThrowObject` does, rather than throwing as though the
    /// argument were not given; a null handle is an argument not given.
    #[test]
    fn throw_reports_an_unknown_handle_by_its_argument() {
        for position in 0..3 {
            let mut host = FakeHost::new();
            let gone = host.text(b"gone");
            let stale = host.locals.register(gone);
            host.locals.clear();
            let live = host.text(b"live");
            let live = host.locals.register(live);
            assert_eq!(host.locals.resolve(stale), None, "the handle is stale");
            let mut handles = [std::ptr::null_mut(), live, std::ptr::null_mut()];
            handles[position] = stale;
            let mut strings = CStringPool::new();
            let activation = values::Activation::new(Conversion {
                host: (&mut host).into(),
                strings: &mut strings,
            });
            let [rc, description, additional] = handles;
            activation.throw(
                "CallContextInterface.Throw",
                Some(b"ERROR"),
                rc,
                description,
                additional,
            );
            drop(activation);
            let Some(Held::Syntax(93_911, Some(array))) = host.held else {
                panic!("argument {}: the host holds {:?}", position + 2, host.held);
            };
            let items: Vec<Option<Vec<u8>>> = host
                .items(array)
                .expect("an array")
                .into_iter()
                .map(|item| host.bytes(item?))
                .collect();
            assert_eq!(items, [Some((position + 2).to_string().into_bytes())]);
        }
    }

    /// **`RaiseCondition` reports a handle the call does not hold as 93.911
    /// naming its argument**, as `Throw` does, rather than raising the
    /// condition as though the argument were not given; a null handle is an
    /// argument not given.
    #[test]
    fn raise_condition_reports_an_unknown_handle_by_its_argument() {
        for position in 0..3 {
            let mut host = FakeHost::new();
            let gone = host.text(b"gone");
            let stale = host.locals.register(gone);
            host.locals.clear();
            let live = host.text(b"live");
            let live = host.locals.register(live);
            assert_eq!(host.locals.resolve(stale), None, "the handle is stale");
            let mut handles = [live, std::ptr::null_mut(), std::ptr::null_mut()];
            handles[position] = stale;
            let mut strings = CStringPool::new();
            let activation = values::Activation::new(Conversion {
                host: (&mut host).into(),
                strings: &mut strings,
            });
            let [description, additional, result] = handles;
            activation.raise_condition(b"user thing", description, additional, result);
            drop(activation);
            let Some(Held::Syntax(93_911, Some(array))) = host.held else {
                panic!("argument {}: the host holds {:?}", position + 2, host.held);
            };
            let items: Vec<Option<Vec<u8>>> = host
                .items(array)
                .expect("an array")
                .into_iter()
                .map(|item| host.bytes(item?))
                .collect();
            assert_eq!(items, [Some((position + 2).to_string().into_bytes())]);
        }
    }

    /// **A callback drops the temporary roots it takes when it ends**, those
    /// of a conversion as those of a send, and leaves the ones the host held
    /// before it (`r[native.calls.released]`).
    #[test]
    fn a_callback_leaves_no_temporary_root() {
        type Call = fn(&values::Activation<'_>, RexxObjectPtr) -> bool;
        let mut host = FakeHost::new();
        host.temporaries = 3;
        let number = host.text(b"12");
        let number = host.locals.register(number);
        let calls: [(&str, Call); 5] = [
            ("ObjectToWholeNumber", |activation, number| {
                activation.signed_value(number, 0, 99) == Some(12)
            }),
            ("ObjectToUnsignedInteger", |activation, number| {
                activation.unsigned_value(number, 99) == Some(12)
            }),
            ("ObjectToLogical", |activation, number| {
                activation.logical_value(number).is_none()
            }),
            ("NewString", |activation, _| {
                !activation.string_object(b"made").is_null()
            }),
            ("HasMethod", |activation, number| {
                !activation.has_method(number, b"length")
            }),
        ];
        for (member, call) in calls {
            let mut strings = CStringPool::new();
            let activation = values::Activation::new(Conversion {
                host: (&mut host).into(),
                strings: &mut strings,
            });
            assert!(call(&activation, number), "{member}");
            drop(activation);
            assert_eq!(host.temporaries, 3, "{member}");
        }
    }

    /// A raise's substitutions reach the host as one array, in order.
    #[test]
    fn a_raise_hands_the_host_its_substitutions_as_an_array() {
        use crate::callbacks::fake::Held;

        let mut host = FakeHost::new();
        let (first, second) = (host.text(b"first"), host.text(b"second"));
        let (first, second) = (host.locals.register(first), host.locals.register(second));
        let ((), refused) = with_thread(&mut host, |thread, table| {
            // SAFETY: both handles are registered.
            unsafe { (table.RaiseException2)(thread, 93_903, first, second) };
        });
        assert_eq!(refused, None);
        let Some(Held::Syntax(93_903, Some(array))) = host.held else {
            panic!("the host holds {:?}", host.held);
        };
        let items: Vec<Option<Vec<u8>>> = host
            .items(array)
            .expect("an array")
            .into_iter()
            .map(|item| host.bytes(item?))
            .collect();
        assert_eq!(items, [Some(b"first".to_vec()), Some(b"second".to_vec())]);
    }

    /// **The string and buffer members copy out and write through the
    /// addresses they answer**: a string's bytes from an offset, a buffer
    /// string finished shorter than it was made, a buffer's bytes, and a
    /// mutable buffer grown, lengthened and read back.
    #[test]
    fn the_string_and_buffer_members_copy_and_write_through_their_addresses() {
        let mut host = FakeHost::new();
        let source = host.text(b"abcdef");
        let source = host.locals.register(source);
        let ((copied, window, finished, buffer, grown), refused) =
            with_thread(&mut host, |thread, table| {
                let mut window = [0u8; 4];
                // SAFETY: every handle is registered or answered by the table,
                // each address written is one the table answered for at least
                // the bytes written, and `window` has room for four.
                unsafe {
                    let copied =
                        (table.StringGet)(thread, source.cast(), 3, window.as_mut_ptr().cast(), 4);
                    let string = (table.NewBufferString)(thread, 5);
                    let data = (table.BufferStringData)(thread, string).cast::<u8>();
                    std::ptr::copy_nonoverlapping(b"xyz".as_ptr(), data, 3);
                    let finished = (table.FinishBufferString)(thread, string, 3);
                    let buffer = (table.NewBuffer)(thread, 4);
                    (table.BufferData)(thread, buffer)
                        .cast::<u8>()
                        .write_bytes(7, (table.BufferLength)(thread, buffer));
                    let grown = (table.NewMutableBuffer)(thread, 2);
                    // Setting the capacity asks for the difference
                    // over the length (bug #2092, r13247): eight over an
                    // empty buffer, more than twice the two it holds.
                    let data = (table.SetMutableBufferCapacity)(thread, grown, 8).cast::<u8>();
                    (table.SetMutableBufferLength)(thread, grown, 6);
                    std::ptr::copy_nonoverlapping(b"mutabl".as_ptr(), data, 6);
                    (copied, window, finished, buffer, grown)
                }
            });
        assert_eq!(refused, None);
        assert_eq!((copied, &window), (4, b"cdef"));
        let finished = host.locals.resolve(finished.cast()).expect("registered");
        assert_eq!(host.bytes(finished), Some(b"xyz".to_vec()));
        let buffer = host.locals.resolve(buffer.cast()).expect("registered");
        let state = host.state(buffer).expect("a buffer");
        assert_eq!(
            state.data().map(correxxt_core::AlignedBytes::to_vec),
            Some(vec![7u8; 4])
        );
        let grown = host.locals.resolve(grown.cast()).expect("registered");
        let state = host.state(grown).expect("a mutable buffer");
        let contents = state.buffer().expect("a mutable buffer");
        assert_eq!(
            (&contents.bytes[..], contents.capacity),
            (&b"mutabl"[..], 8)
        );
    }

    /// **A copied mutable buffer's bytes are writable up to the capacity it
    /// answers**, though the copy's contents were cloned at their length.
    #[test]
    fn a_copied_mutable_buffer_is_writable_to_its_capacity() {
        let mut host = FakeHost::new();
        let original =
            crate::callbacks::Surface::new_mutable_buffer(&mut host, 64).expect("a buffer");
        crate::callbacks::Surface::set_mutable_buffer_length(&mut host, original, 3);
        let copy = host.copy(original).expect("an object");
        let copy = host.locals.register(copy);
        let (capacity, refused) = with_thread(&mut host, |thread, table| {
            // SAFETY: `copy` is registered, and the address is written only
            // up to the capacity answered with it.
            unsafe {
                let data = (table.MutableBufferData)(thread, copy.cast()).cast::<u8>();
                let capacity = (table.MutableBufferCapacity)(thread, copy.cast());
                data.write_bytes(b'z', capacity);
                capacity
            }
        });
        assert_eq!((capacity, refused), (64, None));
        let copy = host.locals.resolve(copy).expect("registered");
        let state = host.state(copy).expect("a mutable buffer");
        let contents = state.buffer().expect("a mutable buffer");
        assert!(contents.bytes.capacity() >= contents.capacity);
        assert_eq!(&contents.bytes[..], b"zzz");
    }

    /// **Object memory is aligned as `malloc` aligns**, 16 bytes, at every
    /// size and across a growth, so an extension may keep any C object in
    /// it.
    #[test]
    fn object_memory_is_aligned_for_any_c_object() {
        let mut host = FakeHost::new();
        let (misaligned, refused) = with_method(&mut host, |context| {
            // SAFETY: `context` is live for the call; no address is written.
            unsafe {
                let table = &*(*context).functions;
                let mut addresses: Vec<usize> = [0, 1, 7, 16, 17, 100]
                    .into_iter()
                    .map(|size| (table.AllocateObjectMemory)(context, size).addr())
                    .collect();
                let first = (table.AllocateObjectMemory)(context, 3);
                addresses.push((table.ReallocateObjectMemory)(context, first, 300).addr());
                addresses
                    .into_iter()
                    .filter(|address| address % 16 != 0)
                    .collect::<Vec<_>>()
            }
        });
        assert_eq!(refused, None);
        assert_eq!(misaligned, Vec::<usize>::new());
    }

    /// **Object memory is writable to the size asked for, kept across a
    /// shrink, copied across a growth and gone once freed**, and two empty
    /// allocations are two.
    #[test]
    fn the_object_memory_members_allocate_grow_and_free() {
        let mut host = FakeHost::new();
        let ((same, grown, copied, stale, apart), refused) = with_method(&mut host, |context| {
            // SAFETY: `context` is live for the call; each address is written
            // and read only within the size it was allocated at.
            unsafe {
                let table = &*(*context).functions;
                let first = (table.AllocateObjectMemory)(context, 16).cast::<u8>();
                first.copy_from_nonoverlapping(b"hello".as_ptr(), 5);
                let same = (table.ReallocateObjectMemory)(context, first.cast(), 8);
                let grown = (table.ReallocateObjectMemory)(context, first.cast(), 64).cast::<u8>();
                grown.add(63).write(b'!');
                let mut copied = [0u8; 5];
                copied
                    .as_mut_ptr()
                    .copy_from_nonoverlapping(grown.cast_const(), 5);
                (table.FreeObjectMemory)(context, grown.cast());
                let stale = (table.ReallocateObjectMemory)(context, grown.cast(), 128);
                let empty = (table.AllocateObjectMemory)(context, 0);
                let other = (table.AllocateObjectMemory)(context, 0);
                (
                    same == first.cast(),
                    grown != first,
                    copied,
                    stale.is_null(),
                    empty != other,
                )
            }
        });
        assert_eq!(refused, None);
        assert_eq!(
            (same, grown, &copied, stale, apart),
            (true, true, b"hello", true, true)
        );
        assert_eq!(host.memory.len(), 2, "the empty pair, the rest freed");
    }

    /// **`GetCSelf` and `ObjectToCSelf` answer the bytes of the buffer the
    /// object holds**, writable through either.
    #[test]
    fn the_cself_members_answer_the_held_buffers_bytes() {
        let mut host = FakeHost::new();
        let buffer = host.buffer(8);
        host.cself = Some(buffer);
        let object = host.text(b"an object with a CSELF");
        let object = host.locals.register(object);
        let ((own, of_object), refused) = with_method(&mut host, |context| {
            // SAFETY: `context` and `thread` are live for the call, `object`
            // is registered, and the buffer is eight bytes long.
            unsafe {
                let table = &*(*context).functions;
                let thread = (*context).threadContext;
                let own = (table.GetCSelf)(context);
                own.cast::<u8>().write_bytes(3, 8);
                let of_object = ((*(*thread).functions).ObjectToCSelf)(thread, object.cast());
                (own, of_object)
            }
        });
        assert_eq!(refused, None);
        assert_eq!(own, of_object);
        let state = host.state(buffer).expect("a buffer");
        assert_eq!(
            state.data().map(correxxt_core::AlignedBytes::to_vec),
            Some(vec![3u8; 8])
        );
    }

    /// **The object variable members set, read and drop the receiver's
    /// variable by its upper-cased name.**
    #[test]
    fn the_object_variable_members_set_read_and_drop() {
        let mut host = FakeHost::new();
        let value = host.text(b"a value bound to an object variable");
        let value = host.locals.register(value);
        let ((read, dropped), refused) = with_method(&mut host, |context| {
            // SAFETY: `context` is live for the call, `value` is registered,
            // and each name is a literal with its terminator.
            unsafe {
                let table = &*(*context).functions;
                (table.SetObjectVariable)(context, c"abc".as_ptr(), value.cast());
                let read = (table.GetObjectVariable)(context, c"ABC".as_ptr());
                (table.DropObjectVariable)(context, c"Abc".as_ptr());
                let dropped = (table.GetObjectVariable)(context, c"abc".as_ptr());
                (read, dropped)
            }
        });
        assert_eq!(refused, None);
        assert!(dropped.is_null());
        let value = host.locals.resolve(value).expect("registered");
        assert_eq!(host.locals.resolve(read.cast()), Some(value));
    }

    /// **The send members hand the host the upper-cased name and their
    /// arguments, and answer what it answered**; `GetRoutineName` answers a
    /// terminated name.
    #[test]
    fn the_send_members_and_the_routine_name_answer_through_the_host() {
        let mut host = FakeHost::new();
        let receiver = host.text(b"a receiver for the fake host's sends");
        let receiver = host.locals.register(receiver);
        let item = host.text(b"an argument the fake host echoes back");
        let item = host.locals.register(item);
        let ((echoed, none, counted, listed, unknown, name), refused) =
            with_call(&mut host, |context| {
                // SAFETY: `context` and `thread` are live for the call, every
                // handle is registered or answered by the table, and each name is
                // a literal with its terminator.
                unsafe {
                    let table = &*(*context).functions;
                    let thread = (*context).threadContext;
                    let t = &*(*thread).functions;
                    let echoed =
                        (t.SendMessage1)(thread, receiver.cast(), c"echo".as_ptr(), item.cast());
                    let none = (t.SendMessage0)(thread, receiver.cast(), c"Echo".as_ptr());
                    let counted = (t.SendMessage2)(
                        thread,
                        receiver.cast(),
                        c"count".as_ptr(),
                        item.cast(),
                        item.cast(),
                    );
                    let array = (t.ArrayOfThree)(thread, item.cast(), item.cast(), item.cast());
                    let listed = (t.SendMessage)(thread, receiver.cast(), c"COUNT".as_ptr(), array);
                    let unknown = (t.SendMessage0)(thread, receiver.cast(), c"nothing".as_ptr());
                    let name = std::ffi::CStr::from_ptr((table.GetRoutineName)(context))
                        .to_bytes()
                        .to_vec();
                    let length = (t.StringLength)(thread, echoed.cast());
                    (echoed, none, (counted, length), listed, unknown, name)
                }
            });
        assert_eq!(refused, None);
        assert_eq!(
            host.locals.resolve(echoed.cast()),
            host.locals.resolve(item)
        );
        assert!(none.is_null() && unknown.is_null());
        let count = |handle: *mut RexxObjectPtr_| host.locals.resolve(handle.cast());
        assert_eq!(count(counted.0), correxxt_core::ObjRef::small_int(2));
        assert_eq!(counted.1, b"an argument the fake host echoes back".len());
        assert_eq!(count(listed), correxxt_core::ObjRef::small_int(3));
        assert_eq!(name, b"FAKE");
    }

    /// **On the interpreter's own thread with a call in flight, `AttachThread`
    /// answers the thread context the call already has**, the instance
    /// `GetInterpreterInstance` answers is the one that context links, and
    /// `DetachThread` releases nothing.
    #[test]
    fn a_nested_attach_answers_the_calls_own_thread_context() {
        let mut host = FakeHost::new();
        let ((same_instance, attached, answered), refused) =
            with_thread(&mut host, |thread, table| {
                // SAFETY: `thread` is live for the call and links its instance.
                unsafe {
                    let instance = (table.GetInterpreterInstance)(thread);
                    let mut attached = std::ptr::null_mut();
                    let answered =
                        ((*(*instance).functions).AttachThread)(instance, &raw mut attached);
                    ((*(*attached).functions).DetachThread)(attached);
                    (instance == (*thread).instance, attached == thread, answered)
                }
            });
        assert_eq!(refused, None);
        assert_eq!((same_instance, attached, answered), (true, true, 1));
    }

    /// **The context variable members set, read and drop the calling
    /// activation's variable.**
    #[test]
    fn the_context_variable_members_set_read_and_drop() {
        let mut host = FakeHost::new();
        let value = host.text(b"a value bound to a context variable");
        let value = host.locals.register(value);
        let ((read, dropped), refused) = with_call(&mut host, |context| {
            // SAFETY: `context` is live for the call, `value` is registered,
            // and each name is a literal with its terminator.
            unsafe {
                let table = &*(*context).functions;
                (table.SetContextVariable)(context, c"CTX".as_ptr(), value.cast());
                let read = (table.GetContextVariable)(context, c"CTX".as_ptr());
                (table.DropContextVariable)(context, c"CTX".as_ptr());
                let dropped = (table.GetContextVariable)(context, c"CTX".as_ptr());
                (read, dropped)
            }
        });
        assert_eq!(refused, None);
        assert!(dropped.is_null());
        let value = host.locals.resolve(value).expect("registered");
        assert_eq!(host.locals.resolve(read.cast()), Some(value));
    }

    /// **`ObjectToStringValue` answers one terminated address per string, a
    /// global reference is the local's handle and outlives its release, and
    /// `GetMessageName` answers a terminated name.**
    #[test]
    fn the_string_value_reference_and_name_members_answer_through_the_host() {
        let mut host = FakeHost::new();
        let string = host.text(b"a string whose value is asked twice");
        let string = host.locals.register(string);
        let ((text, twice, global, after, name), refused) = with_method(&mut host, |context| {
            // SAFETY: `context` and `thread` are live for the call, `string`
            // is registered, and each answered address is read only up to its
            // terminator while the call lasts.
            unsafe {
                let table = &*(*context).functions;
                let thread = (*context).threadContext;
                let t = &*(*thread).functions;
                let first = (t.ObjectToStringValue)(thread, string.cast());
                let twice = (t.ObjectToStringValue)(thread, string.cast()) == first;
                let text = std::ffi::CStr::from_ptr(first).to_bytes().to_vec();
                let global = (t.RequestGlobalReference)(thread, string.cast());
                (t.ReleaseGlobalReference)(thread, global);
                (t.ReleaseLocalReference)(thread, string.cast());
                let after = (t.StringLength)(thread, global.cast());
                let name = std::ffi::CStr::from_ptr((table.GetMessageName)(context))
                    .to_bytes()
                    .to_vec();
                (text, twice, global == string.cast(), after, name)
            }
        });
        assert_eq!(refused, None);
        assert_eq!(text, b"a string whose value is asked twice");
        assert!(twice && global);
        assert_eq!(after, text.len());
        assert_eq!(name, b"FAKE");
    }

    /// **`ReleaseGlobalReference` drops the hold `RequestGlobalReference`
    /// took**, through the thread table's own members, so the global table
    /// no longer roots the object.
    #[test]
    fn a_global_reference_released_through_the_table_is_no_longer_held() {
        let mut host = FakeHost::new();
        let object = host.text(b"a string held globally and then let go");
        let local = host.locals.register(object);
        let (global, refused) = with_thread(&mut host, |thread, t| {
            // SAFETY: `thread` is live for the call and `local` is registered.
            unsafe { (t.RequestGlobalReference)(thread, local.cast()) }
        });
        assert_eq!(refused, None);
        assert!(
            host.global_handles.holds(object),
            "the request held nothing"
        );
        let ((), refused) = with_thread(&mut host, |thread, t| {
            // SAFETY: `thread` is live for the call and `global` is the
            // handle the request answered.
            unsafe { (t.ReleaseGlobalReference)(thread, global) }
        });
        assert_eq!(refused, None);
        assert!(
            !host.global_handles.holds(object),
            "the release left the object held"
        );
    }

    /// **Each number member makes an object and each reader writes the value
    /// back through its out-pointer**, at the width its type names.
    #[test]
    fn the_number_members_round_trip_through_their_out_pointers() {
        let mut host = FakeHost::new();
        let (read, refused) = with_thread(&mut host, |thread, t| {
            // SAFETY: `thread` is live for the call, every handle is one the
            // table answered, and each out-pointer is a live local of the
            // width its member writes.
            unsafe {
                let (mut i64v, mut u64v, mut i32v, mut u32v) = (0i64, 0u64, 0i32, 0u32);
                let (mut whole, mut size, mut iptr, mut uptr) = (0isize, 0usize, 0isize, 0usize);
                let (mut logical, mut double) = (crate::layout::logical_t::default(), 0f64);
                let answered = [
                    (t.ObjectToInt64)(thread, (t.Int64ToObject)(thread, -7), &raw mut i64v),
                    (t.ObjectToUnsignedInt64)(
                        thread,
                        (t.UnsignedInt64ToObject)(thread, 8),
                        &raw mut u64v,
                    ),
                    (t.ObjectToInt32)(thread, (t.Int32ToObject)(thread, -9), &raw mut i32v),
                    (t.ObjectToUnsignedInt32)(
                        thread,
                        (t.UnsignedInt32ToObject)(thread, 10),
                        &raw mut u32v,
                    ),
                    (t.ObjectToWholeNumber)(thread, (t.IntptrToObject)(thread, 11), &raw mut whole),
                    (t.ObjectToStringSize)(
                        thread,
                        (t.StringSizeToObject)(thread, 12),
                        &raw mut size,
                    ),
                    (t.ObjectToIntptr)(thread, (t.IntptrToObject)(thread, -13), &raw mut iptr),
                    (t.ObjectToUintptr)(thread, (t.UintptrToObject)(thread, 14), &raw mut uptr),
                    (t.ObjectToLogical)(thread, (t.LogicalToObject)(thread, 1), &raw mut logical),
                    (t.ObjectToDouble)(thread, (t.Int32ToObject)(thread, 2), &raw mut double),
                ];
                let doubled = (t.DoubleToObject)(thread, 0.5);
                (
                    answered,
                    (i64v, u64v, i32v, u32v),
                    (whole, size, iptr, uptr),
                    (logical, double),
                    doubled,
                )
            }
        });
        assert_eq!(refused, None);
        let (answered, fixed, pointer_sized, (logical, double), doubled) = read;
        assert!(answered.iter().all(|answer| *answer == 1), "{answered:?}");
        assert_eq!(fixed, (-7, 8, -9, 10));
        assert_eq!(pointer_sized, (11, 12, -13, 14));
        assert_eq!((logical, double), (1, 2.0));
        let doubled = host.locals.resolve(doubled.cast()).expect("registered");
        assert_eq!(host.bytes(doubled), Some(b"0.5 at 9".to_vec()));
    }

    /// **A pointer-sized reader refuses a number its type cannot hold** on a
    /// 32-bit target, and leaves its out-pointer as it was.
    #[cfg(not(target_pointer_width = "64"))]
    #[test]
    fn a_pointer_sized_reader_refuses_a_number_wider_than_its_type() {
        let mut host = FakeHost::new();
        let (read, refused) = with_thread(&mut host, |thread, t| {
            // SAFETY: as in the round-trip test above.
            unsafe {
                let wide = (t.Int64ToObject)(thread, 1 << 40);
                let negative = (t.Int64ToObject)(thread, -(1 << 40));
                let (mut whole, mut size, mut iptr, mut uptr) = (7isize, 7usize, 7isize, 7usize);
                let answered = [
                    (t.ObjectToWholeNumber)(thread, wide, &raw mut whole),
                    (t.ObjectToStringSize)(thread, wide, &raw mut size),
                    (t.ObjectToIntptr)(thread, negative, &raw mut iptr),
                    (t.ObjectToUintptr)(thread, wide, &raw mut uptr),
                ];
                (answered, (whole, size, iptr, uptr))
            }
        });
        assert_eq!(refused, None);
        assert_eq!(read, ([0; 4], (7, 7, 7, 7)));
    }

    /// **A released local reference still answers while its object lives**,
    /// until its next collection.
    #[test]
    fn a_released_local_reference_still_answers() {
        let mut host = FakeHost::new();
        let string = host.text(b"released");
        let string = host.locals.register(string);
        let (length, refused) = with_thread(&mut host, |thread, table| {
            // SAFETY: `thread` is live for the call and `string` is
            // registered before it; neither member reads a descriptor.
            unsafe {
                (table.ReleaseLocalReference)(thread, string.cast());
                (table.StringLength)(thread, string.cast())
            }
        });
        assert_eq!(refused, None);
        assert_eq!(length, b"released".len());
    }

    /// A member that needs the host's surface refuses on a host with none,
    /// naming itself.
    #[test]
    fn a_surface_member_on_a_host_without_one_refuses() {
        let mut host = FakeHost::new();
        host.serves = false;
        let (array, refused) = with_thread(&mut host, |thread, table| {
            // SAFETY: an empty list reads no descriptor.
            unsafe { (table.ValuesToObject)(thread, std::ptr::null_mut(), 0) }
        });
        assert!(array.is_null());
        assert_eq!(refused, Some("RexxThreadInterface.ValuesToObject"));
    }

    /// The variable this test sets on the child it spawns, so that the child
    /// reaches the stub and this process does not.
    const CALL_A_STUB: &str = "REXX_API_CALL_AN_ABORTING_ENTRY";

    /// A member marked `aborts` is reached the way an extension would reach
    /// it, through the table, and ends the process naming itself.
    ///
    /// The call is in a child because an `extern "C"` frame aborts on panic, so
    /// there is no returning from it.
    #[test]
    #[cfg_attr(miri, ignore = "spawns a process")]
    fn an_aborting_entry_refuses_loudly() {
        if std::env::var_os(CALL_A_STUB).is_some() {
            // SAFETY: the stub reads none of its arguments.
            unsafe {
                (RexxThreadInterface::REFUSING.BufferData)(
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            unreachable!("the stub returned");
        }

        let binary = std::env::current_exe().expect("this test binary's own path");
        let output = std::process::Command::new(binary)
            .args([
                "ffi::tests::an_aborting_entry_refuses_loudly",
                "--exact",
                "--nocapture",
            ])
            .env(CALL_A_STUB, "1")
            .output()
            .expect("the child runs");

        assert!(
            !output.status.success(),
            "the child returned from an aborting entry: {:?}",
            output.status
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("RexxThreadInterface.BufferData is not implemented\n"),
            "the refusal did not name the entry, or named an owner for a member \
             every populated table fills:\n{stderr}"
        );
    }

    /// The variable this test sets on the child it spawns.
    const CALL_WITH_NO_FRAME: &str = "REXX_API_CALL_WITH_NO_NATIVE_CALL";

    /// A thread context called through with no native call in flight ends the
    /// process naming the member, with rc 134.
    #[test]
    #[cfg_attr(miri, ignore = "spawns a process")]
    fn a_thread_context_with_no_call_in_flight_aborts() {
        if std::env::var_os(CALL_WITH_NO_FRAME).is_some() {
            let thread = super::ThreadContext::new();
            let context = thread.pointer();
            // SAFETY: `context` is the live `thread`'s, and the table is its own.
            unsafe { ((*(*context).functions).WholeNumberToObject)(context, 42) };
            unreachable!("the member returned");
        }

        let binary = std::env::current_exe().expect("this test binary's own path");
        let output = std::process::Command::new(binary)
            .args([
                "ffi::tests::a_thread_context_with_no_call_in_flight_aborts",
                "--exact",
                "--nocapture",
            ])
            .env(CALL_WITH_NO_FRAME, "1")
            .output()
            .expect("the child runs");

        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&output.status),
            Some(6),
            "the child did not abort: {:?}",
            output.status
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(
                "RexxThreadInterface.WholeNumberToObject was called with no native call in flight"
            ),
            "the abort did not name the member:\n{stderr}"
        );
    }

    /// Every other unbuilt member records the first of itself the call reached
    /// and returns its failure value, whatever context it was handed, and the
    /// record in force before is back afterwards.
    #[test]
    fn a_refusing_entry_records_itself_and_returns() {
        let table = RexxThreadInterface::REFUSING;
        let thread = std::ptr::null_mut();
        let ((), outer) = recording_refusals(|| {
            let (answers, inner) = recording_refusals(|| {
                // SAFETY: none of these stubs reads its arguments.
                unsafe {
                    (table.HaltThread)(thread);
                    (
                        (table.NewStringFromAsciiz)(thread, std::ptr::null()),
                        (table.IsString)(thread, std::ptr::null_mut()),
                        (table.DisplayCondition)(thread),
                    )
                }
            });
            assert_eq!(answers, (std::ptr::null_mut(), 0, 49));
            assert_eq!(inner, Some("RexxThreadInterface.HaltThread"));
        });
        assert_eq!(outer, None, "the inner record leaked into the outer one");
    }

    /// A value of each shape, chosen so that a read of the wrong width or the
    /// wrong member answers something else. The pointer-sized ones keep the
    /// low bits of their 64-bit pattern on a narrower target.
    fn sample(repr: Repr) -> Value {
        let address: *mut std::ffi::c_void =
            std::ptr::without_provenance_mut(usize::cast_truncate(0x0123_4567_89ab_cdef_u64));
        match repr {
            Repr::Object => Value::Object(address.cast()),
            Repr::CString => Value::CString(address.cast()),
            Repr::Pointer => Value::Pointer(address),
            Repr::Int => Value::Int(-0x1234_5678),
            Repr::Int8 => Value::Int8(-0x12),
            Repr::Int16 => Value::Int16(-0x1234),
            Repr::Int32 => Value::Int32(-0x1234_5678),
            Repr::Int64 => Value::Int64(-0x0123_4567_89ab_cdef),
            Repr::Uint8 => Value::Uint8(0xfe),
            Repr::Uint16 => Value::Uint16(0xfedc),
            Repr::Uint32 => Value::Uint32(0xfedc_ba98),
            Repr::Uint64 => Value::Uint64(0xfedc_ba98_7654_3210),
            Repr::Isize => Value::Isize(isize::cast_truncate(-0x0123_4567_89ab_cdef_i64)),
            Repr::Usize => Value::Usize(usize::cast_truncate(0xfedc_ba98_7654_3210_u64)),
            Repr::Double => Value::Double(-1.5e300),
            Repr::Float => Value::Float(-1.5e30),
        }
    }

    /// Whatever `descriptor` writes for a value, `value_of` reads back
    /// through the row's own [`Repr`], so the two halves of the union agree.
    #[test]
    fn every_repr_reads_back_the_member_the_table_wrote() {
        for (code, name) in rows() {
            let repr = repr(code).expect("every row names a member");
            let value = sample(repr);
            let written = descriptor(code, Converted { value, flags: 0 });
            // SAFETY: `descriptor` writes the whole word.
            let read = unsafe { value_of(&written, repr) };
            assert_eq!(
                read, value,
                "REXX_VALUE_{name} does not read back what it wrote"
            );
        }
    }

    /// A narrow member is written over a zeroed word, so the wider read sees
    /// the member's bytes and zeros above them.
    #[test]
    fn a_narrow_value_is_written_over_a_zeroed_word() {
        let written = descriptor(
            code::INT64_T,
            Converted {
                value: Value::Uint8(0xfe),
                flags: 0,
            },
        );
        // SAFETY: `descriptor` writes the whole word.
        let read = unsafe { value_of(&written, Repr::Uint64) };
        assert_eq!(read, Value::Uint64(0xfe));
    }

    /// Stands in for the interpreter state a later task puts behind a context.
    #[derive(Debug, PartialEq, Eq)]
    struct Activation(u32);

    #[test]
    fn a_context_we_handed_out_recovers_its_owner() {
        let mut owner = Activation(0x5eed);
        let mut wrapper = Owned {
            context: RexxMethodContext_ {
                threadContext: std::ptr::null_mut(),
                functions: std::ptr::null_mut(),
                arguments: std::ptr::null_mut(),
            },
            owner: &raw mut owner,
        };
        let handed_out = (&raw mut wrapper).cast::<RexxMethodContext_>();
        // SAFETY: `handed_out` is a live `Owned<RexxMethodContext_, Activation>`
        // taken as a whole and cast to its `context` field, which is exactly
        // what `owner_of` asks of its caller.
        let recovered: *mut Activation = unsafe { owner_of(handed_out) };
        assert_eq!(recovered, &raw mut owner);
        // SAFETY: `recovered` is `&raw mut owner`, and `owner` outlives it.
        assert_eq!(unsafe { &*recovered }, &Activation(0x5eed));
    }

    /// The cast is the identity on the address, which is the property that
    /// lets an extension hold the public struct and nothing else.
    #[test]
    fn the_public_struct_is_at_the_head_of_the_wrapper() {
        let mut thread = Owned::<RexxThreadContext_, u8> {
            context: RexxThreadContext_ {
                instance: std::ptr::null_mut(),
                functions: std::ptr::null_mut(),
            },
            owner: std::ptr::null_mut(),
        };
        assert_eq!(
            (&raw mut thread).cast::<u8>(),
            (&raw mut thread.context).cast::<u8>()
        );

        let mut call = Owned::<RexxCallContext_, u8> {
            context: RexxCallContext_ {
                threadContext: std::ptr::null_mut(),
                functions: std::ptr::null_mut(),
                arguments: std::ptr::null_mut(),
            },
            owner: std::ptr::null_mut(),
        };
        assert_eq!(
            (&raw mut call).cast::<u8>(),
            (&raw mut call.context).cast::<u8>()
        );
    }

    /// A direct handler that binds `CMD` to its command in the caller's
    /// variables and reads it back through its exit context, answering its
    /// address, or null where the read-back missed.
    unsafe extern "C-unwind" fn binding_handler(
        context: *mut RexxExitContext_,
        address: RexxStringObject,
        command: RexxStringObject,
    ) -> RexxObjectPtr {
        // SAFETY: the handler is called with a live exit context, whose
        // table is `EXIT_CONTEXT`, and the name is a literal.
        unsafe {
            let table = &*(*context).functions;
            (table.SetContextVariable)(context, c"CMD".as_ptr(), command.cast());
            let read = (table.GetContextVariable)(context, c"CMD".as_ptr());
            (table.DropContextVariable)(context, c"NONE".as_ptr());
            let caller = (table.GetCallerContext)(context);
            let all = (table.GetAllContextVariables)(context);
            let reference = (table.GetContextVariableReference)(context, c"CMD".as_ptr());
            if read == command.cast() && caller.is_null() && all.is_null() && reference.is_null() {
                address.cast()
            } else {
                std::ptr::null_mut()
            }
        }
    }

    /// A direct handler that leaves by `ThrowException0`.
    unsafe extern "C-unwind" fn throwing_handler(
        context: *mut RexxExitContext_,
        _address: RexxStringObject,
        _command: RexxStringObject,
    ) -> RexxObjectPtr {
        // SAFETY: as `binding_handler`.
        unsafe { ((*(*context).functions).ThrowException0)(context, 40_001) };
        unreachable!("a Throw member returned")
    }

    /// A redirecting handler that copies each input line to the output and,
    /// buffered with a `\r\n` split across two buffers, to the error stream,
    /// then answers its redirector's flags as a string.
    unsafe extern "C-unwind" fn copying_handler(
        context: *mut RexxExitContext_,
        _address: RexxStringObject,
        _command: RexxStringObject,
        io: *mut RexxIORedirectorContext_,
    ) -> RexxObjectPtr {
        // SAFETY: the handler is called with live exit and redirector
        // contexts; each data pointer is the redirector's own, read for the
        // length it answered.
        unsafe {
            let table = &*(*io).functions;
            let mut data: CSTRING = std::ptr::null();
            let mut length = 0;
            (table.ReadInput)(io, &raw mut data, &raw mut length);
            while !data.is_null() {
                (table.WriteOutput)(io, data, length);
                (table.WriteErrorBuffer)(io, data, length);
                (table.WriteErrorBuffer)(io, c"\r".as_ptr(), 1);
                (table.WriteErrorBuffer)(io, c"\n".as_ptr(), 1);
                (table.ReadInput)(io, &raw mut data, &raw mut length);
            }
            (table.ReadInputBuffer)(io, &raw mut data, &raw mut length);
            let buffered = !data.is_null() && length == 0;
            (table.WriteOutputBuffer)(io, c"tail".as_ptr(), 4);
            let flags = [
                (table.IsRedirectionRequested)(io),
                (table.IsInputRedirected)(io),
                (table.IsOutputRedirected)(io),
                (table.IsErrorRedirected)(io),
                (table.AreOutputAndErrorSameTarget)(io),
                logical_t::from(buffered),
            ];
            let text: Vec<u8> = flags
                .iter()
                .map(|flag| b'0' + u8::from(*flag != 0))
                .collect();
            let thread = (*context).threadContext;
            ((*(*thread).functions).NewString)(thread, text.as_ptr().cast(), text.len()).cast()
        }
    }

    /// Runs `handler` for `command` issued to `address` as the interpreter
    /// does, with `redirector`.
    fn run_handler(
        host: &mut FakeHost,
        handler: &crate::load::CommandHandler,
        redirector: &crate::redirect::Redirector,
    ) -> (
        Result<Option<ObjRef>, crate::values::Failure>,
        ObjRef,
        ObjRef,
    ) {
        let address = host.text(b"ENV");
        let command = host.text(b"a command");
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: host.into(),
            strings: &mut strings,
        });
        let answered = ThreadContext::new().enter(&activation, |contexts| {
            crate::invoke::command(handler, contexts, &activation, address, command, redirector)
        });
        (answered, address, command)
    }

    /// **`AddCommandEnvironment` hands the host each handler of a type the
    /// header defines**, under the name the extension spelled, and nothing for
    /// any other type or a null handler.
    #[test]
    fn a_command_environment_registers_a_handler_of_either_type() {
        let mut host = FakeHost::new();
        let ((), refused) = with_thread(&mut host, |thread, _| {
            #[expect(
                clippy::as_conversions,
                reason = "a function item has no method that answers its address"
            )]
            let (direct, redirecting) = (
                binding_handler as *mut std::ffi::c_void,
                copying_handler as *mut std::ffi::c_void,
            );
            // SAFETY: the thread context links its instance, whose table is
            // `INSTANCE`; each name is a literal and each handler has the type
            // its kind names.
            unsafe {
                let instance = (*thread).instance;
                let add = (*(*instance).functions).AddCommandEnvironment;
                add(instance, c"Direct".as_ptr(), direct, 1);
                add(instance, c"io".as_ptr(), redirecting, 2);
                add(instance, c"odd".as_ptr(), direct, 3);
                add(instance, c"none".as_ptr(), std::ptr::null_mut(), 1);
            }
        });
        assert_eq!(refused, None);
        let registered: Vec<(&[u8], bool)> = host
            .handlers
            .iter()
            .map(|(name, handler)| (name.as_slice(), handler.redirects()))
            .collect();
        assert_eq!(
            registered,
            [(b"Direct".as_slice(), false), (b"io".as_slice(), true)]
        );
    }

    /// **A direct handler reaches the caller's variables through its exit
    /// context**, and what it returns is the command's answer.
    #[test]
    fn a_direct_handler_binds_the_callers_variable_and_answers() {
        let mut host = FakeHost::new();
        let handler = crate::load::CommandHandler::direct(binding_handler);
        let (answered, address, command) = run_handler(
            &mut host,
            &handler,
            &crate::redirect::Redirector::unrequested(),
        );
        assert_eq!(answered.expect("the handler answers"), Some(address));
        assert_eq!(host.variables, [(b"CMD".to_vec(), command)]);
    }

    /// **A `Throw` member leaves the handler with its condition held**, and
    /// the handler answers nothing.
    #[test]
    fn an_exit_context_throw_leaves_the_handler() {
        let mut host = FakeHost::new();
        let handler = crate::load::CommandHandler::direct(throwing_handler);
        let (answered, _, _) = run_handler(
            &mut host,
            &handler,
            &crate::redirect::Redirector::unrequested(),
        );
        assert_eq!(answered.expect("the handler answers"), None);
        assert_eq!(host.held, Some(Held::Syntax(40_001, None)));
    }

    /// **A redirecting handler reads each input line and writes each
    /// stream**, a line and a buffer, and sees the flags its redirector
    /// holds.
    #[test]
    fn a_redirecting_handler_reads_and_writes_each_stream() {
        let mut host = FakeHost::new();
        let handler = crate::load::CommandHandler::redirecting(copying_handler);
        host.input = [b"one".to_vec(), Vec::new(), b"three".to_vec()].into();
        let redirector = crate::redirect::Redirector::new(true, true, true, false);
        let (answered, _, _) = run_handler(&mut host, &handler, &redirector);
        let flags = answered.expect("the handler answers").expect("a string");
        assert_eq!(host.bytes(flags).as_deref(), Some(b"111101".as_slice()));
        let (output, error) = redirector.finish();
        assert_eq!(
            output,
            [
                b"one".to_vec(),
                Vec::new(),
                b"three".to_vec(),
                b"tail".to_vec()
            ]
        );
        assert_eq!(error, [b"one".to_vec(), Vec::new(), b"three".to_vec()]);
    }

    /// A baton for one thread: held or not, counting its takes and releases.
    #[derive(Default)]
    struct CountedBaton {
        held: std::cell::Cell<bool>,
        takes: std::cell::Cell<u32>,
        releases: std::cell::Cell<u32>,
    }

    impl values::Baton for CountedBaton {
        fn take_unless_held(&self) -> bool {
            if self.held.get() {
                return false;
            }
            self.held.set(true);
            self.takes.set(self.takes.get() + 1);
            true
        }

        fn release(&self) {
            assert!(self.held.replace(false), "released a baton not held");
            self.releases.set(self.releases.get() + 1);
        }

        fn held_here(&self) -> bool {
            self.held.get()
        }
    }

    /// A callback through a guarded host takes the baton for the length of
    /// its conversion and gives it back, and takes nothing where its thread
    /// holds the baton already. The host's own check (a debug assertion)
    /// sees the baton held.
    #[test]
    fn a_callback_through_a_guarded_host_takes_the_baton_for_its_length() {
        let mut host = FakeHost::new();
        let baton = CountedBaton::default();
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: values::HostRef::guarded(&mut host, &baton),
            strings: &mut strings,
        });
        let handle = activation.whole_number(5);
        assert!(!handle.is_null());
        assert_eq!((baton.takes.get(), baton.releases.get()), (1, 1));
        assert!(!baton.held.get());
        baton.held.set(true);
        let _ = activation.whole_number(6);
        assert_eq!((baton.takes.get(), baton.releases.get()), (1, 1));
        assert!(baton.held.get());
    }

    /// A `Throw` member called from its own call's thread, after that call's
    /// activity abandoned it, still leaves the extension by unwinding to the
    /// call's boundary, rather than return into the code a throw skips, and
    /// leaves the call 98.983 to raise.
    #[test]
    fn a_throw_on_an_abandoned_calls_own_thread_unwinds() {
        let mut host = FakeHost::new();
        host.abandons = true;
        let baton = CountedBaton::default();
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: values::HostRef::guarded(&mut host, &baton),
            strings: &mut strings,
        });
        activation.set_frame(1);
        let thrown = ThreadContext::new().enter(&activation, |contexts| {
            let context = contexts.method().as_ptr();
            std::panic::catch_unwind(|| {
                // SAFETY: `context` is the one this `Contexts` built, and its
                // call is in flight on this thread.
                unsafe { ((*(*context).functions).ThrowException0)(context, 40_001) };
            })
        });
        let payload = thrown.expect_err("the member unwound");
        assert!(payload.is::<super::Thrown>());
        assert_eq!(activation.pending(), Some(super::INVALID_THREAD));
    }

    /// A baton that, when taken, records whether its call's conversion
    /// state was already borrowed.
    #[derive(Default)]
    struct ProbingBaton {
        activation: std::cell::Cell<*const values::Activation<'static>>,
        busy_at_take: std::cell::Cell<Option<bool>>,
    }

    impl values::Baton for ProbingBaton {
        fn take_unless_held(&self) -> bool {
            // SAFETY: the test sets the pointer to an activation that
            // outlives every conversion it makes.
            let activation = unsafe { &*self.activation.get() };
            self.busy_at_take.set(Some(activation.is_busy()));
            true
        }

        fn release(&self) {}

        fn held_here(&self) -> bool {
            true
        }
    }

    /// A callback takes the baton before it borrows the call's conversion
    /// state, which a thread holding the baton may test from another call.
    #[test]
    fn a_callback_takes_the_baton_before_it_borrows_the_conversion() {
        let mut host = FakeHost::new();
        let baton = ProbingBaton::default();
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: values::HostRef::guarded(&mut host, &baton),
            strings: &mut strings,
        });
        baton
            .activation
            .set(std::ptr::from_ref(&activation).cast::<values::Activation<'static>>());
        let _ = activation.whole_number(5);
        assert_eq!(baton.busy_at_take.get(), Some(false));
    }

    /// A thread-context member called during a call that runs with the
    /// baton released takes the baton once, before it reads the context's
    /// innermost call, and holds it through its conversion.
    #[test]
    fn a_thread_member_off_the_baton_takes_it_before_reading_the_table() {
        let mut host = FakeHost::new();
        let baton = CountedBaton::default();
        baton.held.set(true);
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: values::HostRef::guarded(&mut host, &baton),
            strings: &mut strings,
        });
        let answered = ThreadContext::new().enter(&activation, |contexts| {
            let context = contexts.method().as_ptr();
            values::Baton::release(&baton);
            // SAFETY: `context` is the one this `Contexts` built, which links
            // the thread context and its table, and a native call is in
            // flight on it.
            let answered = unsafe {
                let thread = (*context).threadContext;
                ((*(*thread).functions).WholeNumberToObject)(thread, 5)
            };
            baton.held.set(true);
            answered
        });
        assert!(!answered.is_null());
        assert_eq!((baton.takes.get(), baton.releases.get()), (1, 2));
    }

    /// A call that ends while a later call on its context is still in
    /// flight, as an abandoned call does, leaves the later one innermost,
    /// and the context has no call in flight once both have ended.
    #[test]
    fn a_call_ending_below_a_later_one_leaves_the_later_one_innermost() {
        /// The context, reached from the first call's thread.
        struct Shared(*const ThreadContext);
        // SAFETY: the other thread only enters the context, which reads its
        // allocation's address and writes its cell, never its `Rc`'s count,
        // and the channels order those writes against this thread's.
        unsafe impl Send for Shared {}
        let innermost = |thread: &ThreadContext| {
            // SAFETY: the allocation is live while `thread` is.
            let entered = unsafe { (*thread.home.0.as_ptr()).innermost.call.get() };
            // SAFETY: a non-null entry is a call in flight.
            unsafe { entered.as_ref() }.map(|entered| entered.activation)
        };
        let thread = ThreadContext::new();
        let shared = Shared(&raw const thread);
        let (entered, first_in) = std::sync::mpsc::channel();
        let (end, first_ends) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let first = scope.spawn(move || {
                let shared = shared;
                let mut host = FakeHost::new();
                let mut strings = CStringPool::new();
                let activation = values::Activation::new(Conversion {
                    host: (&mut host).into(),
                    strings: &mut strings,
                });
                // SAFETY: the context outlives the scope.
                unsafe { &*shared.0 }.enter(&activation, |_| {
                    entered.send(()).expect("the test waits");
                    first_ends.recv().expect("the test ends the call");
                });
            });
            first_in.recv().expect("the first call entered");
            let mut host = FakeHost::new();
            let mut strings = CStringPool::new();
            let activation = values::Activation::new(Conversion {
                host: (&mut host).into(),
                strings: &mut strings,
            });
            let second = std::ptr::from_ref(&activation).cast::<values::Activation<'static>>();
            thread.enter(&activation, |_| {
                end.send(()).expect("the first call waits");
                first.join().expect("the first call");
                assert_eq!(innermost(&thread), Some(second));
            });
        });
        assert_eq!(innermost(&thread), None);
    }

    /// A send through an attached activity's thread context from a thread
    /// foreign to it, not attached to it and running none of its calls, as a
    /// foreign callback or another call using a kept context is, leaves the
    /// context's retry cells to the context's own thread, which may be
    /// writing them meanwhile: it neither marks its send retryable nor takes
    /// the retry the interpreter asked of the context's own callback, and
    /// sends once. The thread attached to the context does both, and so
    /// does a thread running a native call on it. A send through a context
    /// no `AttachThread` built leaves the cells alone even from a thread
    /// attached to it, as every thread attaching after the interpreter ends
    /// is to the kept root.
    #[test]
    fn a_foreign_send_leaves_the_contexts_retry_cells_alone() {
        /// Sends through the context at `address`, answering how many times
        /// and whether any send ran marked retryable.
        fn send_through(address: usize) -> (usize, bool) {
            let context = std::ptr::with_exposed_provenance_mut::<RexxThreadContext_>(address);
            // SAFETY: the test keeps the context live across the call.
            let cell = unsafe { &*owner_of::<RexxThreadContext_, super::Innermost>(context) };
            let (mut sends, mut marked) = (0, false);
            // SAFETY: as for `cell`.
            unsafe {
                super::retrying(context, || {
                    sends += 1;
                    marked |= cell.retryable.get();
                    std::ptr::null_mut()
                })
            };
            (sends, marked)
        }
        let table = super::ThreadTable::requesting(
            std::sync::Arc::new(Inert),
            values::Constants {
                nil: std::ptr::without_provenance_mut(8),
                true_object: std::ptr::without_provenance_mut(16),
                false_object: std::ptr::without_provenance_mut(24),
                null_string: std::ptr::without_provenance_mut(32),
            },
        );
        let address = table
            .build_attached_context()
            .expect("the table has a requester");
        let thread = table.take_pending(address).expect("the context is pending");
        let raw = thread.home.0.as_ptr();
        // SAFETY: the allocation is live while `thread` is; the reference
        // covers only the cells, and the threads reaching them take turns
        // through `join`.
        let innermost = || unsafe { &(*raw).innermost };
        innermost().retry.set(true);
        let foreign = std::thread::spawn(move || send_through(address))
            .join()
            .expect("the foreign send");
        assert_eq!(foreign, (1, false), "sends, and whether marked retryable");
        assert!(innermost().retry.get(), "the foreign send took the retry");
        assert!(!innermost().retryable.get());
        super::attach_current_thread(address);
        let own = send_through(address);
        super::forget_attached(address);
        assert_eq!(own, (2, true), "sends, and whether marked retryable");
        assert!(!innermost().retry.get());
        assert!(!innermost().retryable.get());

        // A thread running a native call on an attached context, not
        // attached to it. Its table has no requester, as a call entered
        // fills the table's constants from its activation; the context is
        // marked attached before its address leaves this thread, as
        // `build_attached` marks one.
        let calling = ThreadContext::new();
        let raw = calling.home.0.as_ptr();
        // SAFETY: as for `innermost`.
        let cells = || unsafe { &(*raw).innermost };
        cells().attached.set(true);
        cells().retry.set(true);
        let mut host = FakeHost::new();
        let mut strings = CStringPool::new();
        let activation = values::Activation::new(Conversion {
            host: (&mut host).into(),
            strings: &mut strings,
        });
        let address = calling.address();
        let sent = calling.enter(&activation, |_| send_through(address));
        assert_eq!(sent, (2, true), "sends, and whether marked retryable");
        assert!(!cells().retry.get());
        assert!(!cells().retryable.get());

        let root = ThreadContext::linking(&table);
        let raw = root.home.0.as_ptr();
        // SAFETY: as for `innermost`.
        let cells = || unsafe { &(*raw).innermost };
        cells().retry.set(true);
        super::attach_current_thread(root.address());
        let attached = send_through(root.address());
        super::forget_attached(root.address());
        assert_eq!(attached, (1, false), "sends, and whether marked retryable");
        assert!(cells().retry.get(), "the send took the retry");
        assert!(!cells().retryable.get());
    }

    /// The host a guarded host reaches, asked for on a thread not holding
    /// the baton, fails its check.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "a callback reached the host without the baton")]
    fn a_guarded_host_reached_without_the_baton_fails() {
        let mut host = FakeHost::new();
        let baton = CountedBaton::default();
        let guarded = values::HostRef::guarded(&mut host, &baton);
        let _ = guarded.numeric();
    }
}

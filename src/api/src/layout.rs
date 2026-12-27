// The `allow` is for the frozen header's own spellings (D5): the interface
// tables, the context structs, `RexxCondition` and `ValueDescriptor` carry the
// member names the header gives them. The entry structs moved here from
// `load.rs` and keep the Rust spellings they arrived with.
#![allow(non_camel_case_types, non_snake_case)]

//! The `#[repr(C)]` surface an extension sees, and the tables it calls
//! through.

use std::cell::Cell;
use std::ffi::{c_char, c_int, c_uchar, c_ushort, c_void};

/// Defines each type the header declares by `typedef` as a name for another
/// type, and beside them, in the table `$table`, each name with the tokens of
/// the Rust type it stands for, from which the header generator (`header.rs`)
/// spells the C declaration.
macro_rules! c_typedefs {
    ($table:ident: $($(#[$meta:meta])* $name:ident = $ty:ty;)*) => {
        $( $(#[$meta])* pub type $name = $ty; )*

        /// Each typedef, as the header names it, and the tokens of its Rust
        /// type, in declaration order.
        pub const $table: &[(&str, &str)] = &[$((stringify!($name), stringify!($ty))),*];
    };
}

c_typedefs! {
    C_TYPEDEFS:
    /// `wholenumber_t`.
    wholenumber_t = isize;
    /// `stringsize_t`.
    stringsize_t = usize;
    /// `logical_t`.
    logical_t = usize;
    /// `CSTRING`.
    CSTRING = *const c_char;
    /// `POINTER`.
    POINTER = *mut c_void;
    /// `RexxReturnCode`.
    RexxReturnCode = c_int;
}

/// `REXXPFN`. Its C declaration differs by platform, so it is in the header
/// generator's per-platform table rather than in [`C_TYPEDEFS`].
pub type REXXPFN = *mut c_void;

/// The system time used by the Windows classic queue API.
#[cfg(windows)]
#[repr(C)]
pub struct RexxLegacyQueueTime {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hours: u16,
    pub minutes: u16,
    pub seconds: u16,
    pub milliseconds: u16,
}

/// The legacy Unix queue timestamp.
#[cfg(not(windows))]
pub type RexxLegacyQueueTime = REXXDATETIME;

/// `process_id_t`, the identifier of a process. A platform type, in the header
/// generator's per-platform table.
#[cfg(unix)]
pub type process_id_t = libc::pid_t;

/// `process_id_t` is `DWORD` in ooRexx's Windows API.
#[cfg(windows)]
pub type process_id_t = u32;

/// `thread_id_t`, the identifier of a thread. A platform type, in the header
/// generator's per-platform table.
#[cfg(all(unix, not(target_vendor = "apple")))]
pub type thread_id_t = libc::pthread_t;

/// `process_id_t` where the host has no processes, as wide as Unix's.
#[cfg(target_family = "wasm")]
pub type process_id_t = i32;

/// `thread_id_t` where the host has no threads, as wide as a pointer.
#[cfg(target_family = "wasm")]
pub type thread_id_t = usize;

/// `thread_id_t` is `DWORD` in ooRexx's Windows API.
#[cfg(windows)]
pub type thread_id_t = u32;

/// The opaque struct Apple's C headers declare `pthread_t` a pointer to.
#[cfg(target_vendor = "apple")]
#[repr(C)]
pub struct _opaque_pthread_t {
    _private: [u8; 0],
}

/// `thread_id_t`, the identifier of a thread. Apple's C headers declare
/// `pthread_t` a pointer to an opaque struct, where the `libc` crate gives an
/// integer of the same width, so it is that pointer here, as the header has it.
#[cfg(target_vendor = "apple")]
pub type thread_id_t = *mut _opaque_pthread_t;

/// `PEXIT`, the parameter block an exit handler receives, whose layout the
/// exit's function code names. The header declares it by hand.
pub type PEXIT = *mut c_char;

/// `intptr_t`, a C type of its own name: a member that holds one is spelled
/// with it rather than as `ssize_t`.
pub type intptr_t = isize;
/// `uintptr_t`, a C type of its own name: a member that holds one is spelled
/// with it rather than as `size_t`.
pub type uintptr_t = usize;

/// Defines each opaque object handle: the struct an extension never sees
/// inside and the pointer to it that the extension holds. Beside them, each
/// handle's name with the handle whose struct its C++ struct derives from, so
/// that C++ passes a narrower handle where a wider one is expected.
macro_rules! handles {
    ($($Handle:ident = $Struct:ident $(: $Base:ident)?;)*) => {
        $(
            #[doc = concat!("`_", stringify!($Handle), "` and `", stringify!($Handle), "`.")]
            #[repr(C)]
            pub struct $Struct {
                _opaque: [u8; 0],
            }
            /// A handle to an object of that shape; opaque to an extension.
            pub type $Handle = *mut $Struct;
        )*

        /// Each handle, as the header names it, and the handle its C++ struct
        /// derives from (`None` for the root), in declaration order.
        pub const HANDLES: &[(&str, Option<&str>)] =
            &[$((stringify!($Handle), handles!(@base $($Base)?))),*];
    };
    (@base) => { None };
    (@base $Base:ident) => { Some(stringify!($Base)) };
}

handles! {
    RexxObjectPtr = RexxObjectPtr_;
    RexxStringObject = RexxStringObject_ : RexxObjectPtr;
    RexxBufferStringObject = RexxBufferStringObject_ : RexxStringObject;
    RexxArrayObject = RexxArrayObject_ : RexxObjectPtr;
    RexxBufferObject = RexxBufferObject_ : RexxObjectPtr;
    RexxPointerObject = RexxPointerObject_ : RexxObjectPtr;
    RexxMethodObject = RexxMethodObject_ : RexxObjectPtr;
    RexxRoutineObject = RexxRoutineObject_ : RexxObjectPtr;
    RexxPackageObject = RexxPackageObject_ : RexxObjectPtr;
    RexxClassObject = RexxClassObject_ : RexxObjectPtr;
    RexxDirectoryObject = RexxDirectoryObject_ : RexxObjectPtr;
    RexxStringTableObject = RexxStringTableObject_ : RexxObjectPtr;
    RexxSupplierObject = RexxSupplierObject_ : RexxObjectPtr;
    RexxStemObject = RexxStemObject_ : RexxObjectPtr;
    RexxMutableBufferObject = RexxMutableBufferObject_ : RexxObjectPtr;
    RexxVariableReferenceObject = RexxVariableReferenceObject_ : RexxObjectPtr;
}

/// `INSTANCE_INTERFACE_VERSION`.
pub const INSTANCE_INTERFACE_VERSION: wholenumber_t = 102;
/// `THREAD_INTERFACE_VERSION`.
pub const THREAD_INTERFACE_VERSION: wholenumber_t = 105;
/// `METHOD_INTERFACE_VERSION`.
pub const METHOD_INTERFACE_VERSION: wholenumber_t = 103;
/// `CALL_INTERFACE_VERSION`.
pub const CALL_INTERFACE_VERSION: wholenumber_t = 102;
/// `EXIT_INTERFACE_VERSION`.
pub const EXIT_INTERFACE_VERSION: wholenumber_t = 102;
/// `REDIRECT_INTERFACE_VERSION`.
pub const REDIRECT_INTERFACE_VERSION: wholenumber_t = 100;

/// The C spelling of each Rust type token that is not itself the C name.
///
/// A token missing here is a C name already: a typedef the header declares
/// (`logical_t`, `CSTRING`, `RXSTRING`, a handle) or a standard C type of the
/// same name (`intptr_t`). The mapping keys on tokens, not on the type they
/// resolve to, so `logical_t`, `stringsize_t` and `usize` keep three spellings
/// for one Rust type.
pub const C_TYPE_NAMES: &[(&str, &str)] = &[
    ("c_char", "char"),
    ("c_uchar", "unsigned char"),
    ("c_ushort", "unsigned short"),
    ("c_short", "short"),
    ("c_int", "int"),
    ("c_void", "void"),
    ("i8", "int8_t"),
    ("u8", "uint8_t"),
    ("i16", "int16_t"),
    ("u16", "uint16_t"),
    ("i32", "int32_t"),
    ("u32", "uint32_t"),
    ("i64", "int64_t"),
    ("u64", "uint64_t"),
    ("isize", "ssize_t"),
    ("usize", "size_t"),
    ("f32", "float"),
    ("f64", "double"),
    // A context struct is reached through its typedef name, which is the
    // struct in C++ and a pointer to the constant struct in C.
    ("RexxInstance_", "RexxInstance"),
    ("RexxThreadContext_", "RexxThreadContext"),
    ("RexxMethodContext_", "RexxMethodContext"),
    ("RexxCallContext_", "RexxCallContext"),
    ("RexxExitContext_", "RexxExitContext"),
    ("RexxIORedirectorContext_", "RexxIORedirectorContext"),
];

/// The C type the header spells for the Rust type written as `tokens`.
///
/// A raw pointer is the C pointer to the pointee's spelling; an `Option` of a
/// function pointer is that function pointer, which C lets be null.
///
/// # Panics
/// If `tokens` is neither a pointer, an `Option`, a mapped token nor a plain
/// name.
#[must_use]
pub fn c_type(tokens: &str) -> String {
    let tokens = tokens.trim();
    if let Some(pointee) = tokens.strip_prefix("*mut ") {
        return pointer_to(&c_type(pointee), false);
    }
    if let Some(pointee) = tokens.strip_prefix("*const ") {
        return pointer_to(&c_type(pointee), true);
    }
    if let Some(inner) = tokens
        .strip_prefix("Option")
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix('<'))
        .and_then(|rest| rest.strip_suffix('>'))
    {
        return c_type(inner);
    }
    if let Some((_, c)) = C_TYPE_NAMES.iter().find(|(rust, _)| *rust == tokens) {
        return (*c).to_string();
    }
    // A handler's C name is a function type, and its Rust name the pointer to
    // one.
    if C_HANDLERS
        .iter()
        .chain(API_HANDLERS)
        .any(|(name, _)| *name == tokens)
    {
        return format!("{tokens} *");
    }
    assert!(
        !tokens.is_empty()
            && tokens
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
        "{tokens} is not a type the header can spell"
    );
    tokens.to_string()
}

/// A pointer to `pointee`, constant when `constant` is set.
///
/// # Panics
/// For a constant pointee that is itself a pointer: the `const` written
/// before it would qualify what it points at instead.
fn pointer_to(pointee: &str, constant: bool) -> String {
    assert!(
        !(constant && pointee.ends_with('*')),
        "a pointer to a constant {pointee} has no spelling here"
    );
    let pointee = if constant {
        format!("const {pointee}")
    } else {
        pointee.to_string()
    };
    if pointee.ends_with('*') {
        format!("{pointee}*")
    } else {
        format!("{pointee} *")
    }
}

/// How the header spells the type of one struct field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CSpelling {
    /// From the tokens of the field's Rust type, through [`c_type`].
    Rust(&'static str),
    /// As given: the C type is narrower than the Rust one, which holds it as an
    /// untyped pointer.
    C(&'static str),
}

/// One field of a `repr(C)` struct as the header declares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CField {
    /// The field's C name.
    pub name: &'static str,
    /// Its C type.
    pub ty: CSpelling,
    /// Its documentation, one line per item; empty for a member of the value
    /// union, whose documentation the header writes from its name.
    pub docs: &'static [&'static str],
}

/// The documentation and fields of a struct declared in the C headers.
pub struct CLayout {
    /// The struct's Rust documentation, one line per item.
    pub docs: &'static [&'static str],
    /// The fields in C declaration order.
    pub fields: &'static [CField],
}

/// Defines a `repr(C)` struct and captures its documentation and fields in
/// [`CLayout`]. Each field's C name is its Rust name unless `=> "name"`
/// follows the type, and its C type is spelled from the Rust type's tokens
/// unless `as "type"` gives it.
macro_rules! c_struct {
    (
        $(#[doc = $doc:literal])+
        #[repr(C)]
        $(#[$meta:meta])*
        pub struct $Name:ident {
            $(
                $(#[doc = $field_doc:literal])*
                pub $field:ident : $ty:ty $(=> $c_name:literal)? $(as $c_type:literal)?
            ),* $(,)?
        }
    ) => {
        $(#[doc = $doc])+
        #[repr(C)]
        $(#[$meta])*
        pub struct $Name {
            $( $(#[doc = $field_doc])* pub $field: $ty, )*
        }

        impl $Name {
            /// The documentation and fields used by the C header generator.
            pub const C_LAYOUT: CLayout = CLayout {
                docs: &[$($doc),+],
                fields: Self::C_FIELDS,
            };

            /// Each field as the header declares it, in order.
            pub const C_FIELDS: &'static [CField] = &[$(CField {
                name: c_struct!(@name $field $($c_name)?),
                ty: c_struct!(@type $ty $(, $c_type)?),
                docs: &[$($field_doc),*],
            }),*];
        }
    };
    (@name $field:ident) => { stringify!($field) };
    (@name $field:ident $c_name:literal) => { $c_name };
    (@type $ty:ty) => { CSpelling::Rust(stringify!($ty)) };
    (@type $ty:ty, $c_type:literal) => { CSpelling::C($c_type) };
}

c_struct! {
    /// A counted byte string with a writable buffer. See r[native.header.rxstring].
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSTRING {
        /// The length of the string in bytes. Where the string is a buffer handed out to be
        /// filled, the buffer's size until the result is written.
        pub strlength: usize,
        /// The address of the string's first byte, in a writable buffer; NULL stands for no
        /// string. See r[native.header.rxstring].
        pub strptr: *mut c_char,
    }
}

c_struct! {
    /// A counted byte string with a read-only buffer. See r[native.header.rxstring].
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CONSTRXSTRING {
        /// The length of the string in bytes.
        pub strlength: usize,
        /// The address of the string's first byte, which the receiver only reads unless a request
        /// says it writes it, as `RXSHV_NEXTV` writes `SHVBLOCK`'s `shvname`; NULL stands for no
        /// string. See r[native.header.rxstring].
        pub strptr: *const c_char,
    }
}

c_struct! {
    /// A classic system exit registration name and the exit code it serves.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSYSEXIT {
        /// The NUL-terminated name an exit handler was registered under with
        /// `RexxRegisterExitExe` or `RexxRegisterExitDll`. The interpreter resolves it when
        /// it installs the exits, and a name it cannot resolve installs nothing.
        pub sysexit_name: *const c_char,
        /// The function code of the exit the handler serves, such as `RXFNC` or `RXSIO`.
        /// The entry whose code is `RXENDLST` ends the list.
        pub sysexit_code: c_int,
    }
}

c_struct! {
    /// A system exit callback and the exit code it serves.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxContextExit {
        /// The context exit handler the interpreter calls for this exit code. A null
        /// handler installs nothing.
        pub handler: *mut c_void as "RexxContextExitHandler *",
        /// The function code of the exit the handler serves, such as `RXFNC` or `RXSIO`.
        /// The entry whose code is `RXENDLST` ends the list.
        pub sysexit_code: c_int,
    }
}

/// The flag word that begins an exit's parameter block: the C bit fields
/// (`RXFNC_FLAGS` and its siblings), the first field in bit 0.
pub type ExitFlags = u32;

/// The bit of the `rxffsub` flag (a function exit's call was made as a
/// subroutine) in the flag word of `RXFNC_FLAGS`.
pub const RXFFSUB_BIT: u32 = 2;

/// The bit of the `rxfmlifo` flag (the line is stacked LIFO) in the flag word of
/// `RXMSQ_FLAGS`.
pub const RXFMLIFO_BIT: u32 = 0;

/// Each exit flag struct, as the header names it, with its one-bit members and
/// the bit of the flag word each one occupies. The dump test checks every
/// position against the header's bit fields.
pub const EXIT_FLAG_BITS: &[(&str, &[(&str, u32)])] = &[
    (
        "RXFNC_FLAGS",
        &[("rxfferr", 0), ("rxffnfnd", 1), ("rxffsub", RXFFSUB_BIT)],
    ),
    (
        "RXOFNC_FLAGS",
        &[("rxfferr", 0), ("rxffnfnd", 1), ("rxffsub", RXFFSUB_BIT)],
    ),
    (
        "RXEXF_FLAGS",
        &[("rxfferr", 0), ("rxffnfnd", 1), ("rxffsub", RXFFSUB_BIT)],
    ),
    ("RXCMD_FLAGS", &[("rxfcfail", 0), ("rxfcerr", 1)]),
    ("RXMSQ_FLAGS", &[("rxfmlifo", RXFMLIFO_BIT)]),
    ("RXHLT_FLAGS", &[("rxfhhalt", 0)]),
    ("RXTRC_FLAGS", &[("rxftrace", 0)]),
];

/// `RXFNC_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXFNC_FLAGS = ExitFlags;
/// `RXOFNC_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXOFNC_FLAGS = ExitFlags;
/// `RXEXF_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXEXF_FLAGS = ExitFlags;
/// `RXCMD_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXCMD_FLAGS = ExitFlags;
/// `RXMSQ_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXMSQ_FLAGS = ExitFlags;
/// `RXHLT_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXHLT_FLAGS = ExitFlags;
/// `RXTRC_FLAGS`: an [`ExitFlags`] word with the bits [`EXIT_FLAG_BITS`] names for it.
pub type RXTRC_FLAGS = ExitFlags;

c_struct! {
    /// The function name, arguments, and return buffer of a classic function exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXFNCCAL_PARM {
        /// The flag word. The interpreter sets `rxffsub` for a CALL and clears the rest;
        /// the handler sets `rxfferr` to refuse the call or `rxffnfnd` where it has no such
        /// function. See r[native.header.exit-flags].
        pub rxfnc_flags: RXFNC_FLAGS,
        /// The NUL-terminated name the function was called by, set by the interpreter.
        pub rxfnc_name: *const c_char,
        /// The length of `rxfnc_name` in bytes, without its NUL.
        pub rxfnc_namel: c_ushort,
        /// The NUL-terminated name of the current queue, set by the interpreter.
        pub rxfnc_que: *const c_char,
        /// The length of `rxfnc_que` in bytes, without its NUL.
        pub rxfnc_quel: c_ushort,
        /// The number of arguments in `rxfnc_argv`, set by the interpreter.
        pub rxfnc_argc: c_ushort,
        /// The arguments as strings, in order, set by the interpreter; an omitted argument
        /// has a NULL `strptr`.
        pub rxfnc_argv: *mut CONSTRXSTRING,
        /// The result: on entry a 256-byte buffer the interpreter supplies. The handler
        /// writes the result there or points it at a block from `malloc`, which the
        /// interpreter frees; a NULL pointer is no result.
        pub rxfnc_retc: RXSTRING,
    }
}

c_struct! {
    /// The function name, argument objects, and result object of an object function exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXOFNCCAL_PARM {
        /// The flag word. The interpreter sets `rxffsub` for a CALL and clears the rest;
        /// the handler sets `rxfferr` to refuse the call or `rxffnfnd` where it has no such
        /// function. See r[native.header.exit-flags].
        pub rxfnc_flags: RXOFNC_FLAGS,
        /// The name the function was called by, set by the interpreter.
        pub rxfnc_name: CONSTRXSTRING,
        /// The number of argument objects in `rxfnc_argv`, set by the interpreter.
        pub rxfnc_argc: usize,
        /// The argument objects, in order, set by the interpreter; an omitted argument is a
        /// null object.
        pub rxfnc_argv: *mut RexxObjectPtr,
        /// The result object the handler sets, null on entry. Null is no result.
        pub rxfnc_retc: RexxObjectPtr,
    }
}

c_struct! {
    /// The command environment, command text, and result of a command exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXCMDHST_PARM {
        /// The flag word, clear on entry. The handler sets `rxfcfail` for a command that
        /// failed, which raises FAILURE, or `rxfcerr` for one that ended in error, which
        /// raises ERROR. See r[native.header.exit-flags].
        pub rxcmd_flags: RXCMD_FLAGS,
        /// The NUL-terminated name of the environment the command is sent to, set by the
        /// interpreter.
        pub rxcmd_address: *const c_char,
        /// The length of `rxcmd_address` in bytes, without its NUL.
        pub rxcmd_addressl: c_ushort,
        /// Unused: the interpreter sets it to NULL and does not read it.
        pub rxcmd_dll: *const c_char,
        /// Unused: the interpreter sets it to 0 and does not read it.
        pub rxcmd_dll_len: c_ushort,
        /// The command text, set by the interpreter.
        pub rxcmd_command: CONSTRXSTRING,
        /// The command's return code as a string: on entry a 256-byte buffer the interpreter
        /// supplies. The handler writes the code there or points it at a block from `malloc`, which
        /// the interpreter frees. Where the handler leaves `strptr` NULL, the command's result is
        /// an empty string and RC is 0.
        pub rxcmd_retc: RXSTRING,
    }
}

c_struct! {
    /// The line and insertion mode of a queue push exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXMSQPSH_PARM {
        /// The flag word, set by the interpreter: `rxfmlifo` for a PUSH, clear for a QUEUE.
        /// See r[native.header.exit-flags].
        pub rxmsq_flags: RXMSQ_FLAGS,
        /// The line to put on the queue, set by the interpreter. A handler that handles the
        /// exit takes the line, and the interpreter queues nothing.
        pub rxmsq_value: CONSTRXSTRING,
    }
}

c_struct! {
    /// The text passed to a SAY or trace output exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSIOSAY_PARM {
        /// The line to write, set by the interpreter for SAY or for a trace line. A handler
        /// that handles the exit has written it, and the interpreter writes nothing.
        pub rxsio_string: CONSTRXSTRING,
    }
}

c_struct! {
    /// The selector, variable name, and value of a VALUE exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXVALCALL_PARM {
        /// The selector the VALUE call names, set by the interpreter.
        pub selector: RexxStringObject,
        /// The name the VALUE call gives, set by the interpreter.
        pub variable_name: RexxStringObject,
        /// On entry the new value the VALUE call gives, or null where it gives none. The handler
        /// replaces it with the old value, which VALUE answers; a null it leaves stands for `.nil`.
        pub value: RexxObjectPtr,
    }
}

c_struct! {
    /// The variable name and replacement value of a NOVALUE exit.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXVARNOVALUE_PARM {
        /// The name of the variable that has no value, set by the interpreter.
        pub variable_name: RexxStringObject,
        /// The value the handler gives the variable, null on entry. The interpreter assigns it to
        /// the variable and uses it, a null standing for `.nil`.
        pub value: RexxObjectPtr,
    }
}

c_struct! {
    /// `RXMSQPLL_PARM`: the line a queue exit pulls.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXMSQPLL_PARM {
        /// The line the handler pulls: on entry a 256-byte buffer the interpreter supplies. The
        /// handler writes the line there or points it at a block from `malloc`, which the
        /// interpreter frees. Where the handler leaves `strptr` NULL, PULL and a LINEIN on the
        /// queue read `.nil`.
        pub rxmsq_retc: RXSTRING,
    }
}

c_struct! {
    /// `RXMSQSIZ_PARM`: the number of lines a queue exit reports.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXMSQSIZ_PARM {
        /// The number of lines on the queue, which the handler sets and `QUEUED` answers.
        /// The interpreter sets it to 0 before the call.
        pub rxmsq_size: usize,
    }
}

c_struct! {
    /// `RXMSQNAM_PARM`: the queue name a queue exit sets.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXMSQNAM_PARM {
        /// On entry the queue name that the `RXQUEUE` function's `Set` option was given, in a
        /// buffer the interpreter supplies. The handler may write another name there or point it at
        /// a block from `malloc`; the name it leaves is the one set.
        pub rxmsq_name: RXSTRING,
    }
}

c_struct! {
    /// `RXSIOTRD_PARM`: the line a terminal read exit answers.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSIOTRD_PARM {
        /// The line read from the terminal, which the handler writes into the 256-byte
        /// buffer the interpreter supplies or into a block from `malloc`. A NULL pointer
        /// reads as an empty line.
        pub rxsiotrd_retc: RXSTRING,
    }
}

c_struct! {
    /// `RXSIODTR_PARM`: the line a debug read exit answers.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXSIODTR_PARM {
        /// The line an interactive trace pause reads, which the handler writes into the
        /// 256-byte buffer the interpreter supplies or into a block from `malloc`. A NULL
        /// pointer reads as an empty line.
        pub rxsiodtr_retc: RXSTRING,
    }
}

c_struct! {
    /// `RXHLTTST_PARM`: the flag a halt test exit sets.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXHLTTST_PARM {
        /// The flag word, clear on entry. For `RXHLTTST` the handler sets `rxfhhalt` to have a HALT
        /// condition raised; `RXHLTCLR` gets the same block, where the flag does nothing. See
        /// r[native.header.exit-flags].
        pub rxhlt_flags: RXHLT_FLAGS,
    }
}

c_struct! {
    /// `RXTRCTST_PARM`: the flag a trace test exit sets.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RXTRCTST_PARM {
        /// The flag word, clear on entry. The handler sets `rxftrace` to turn interactive
        /// tracing on, as `TRACE ?R` does. See r[native.header.exit-flags].
        pub rxtrc_flags: RXTRC_FLAGS,
    }
}

c_struct! {
    /// One variable-pool operation, with a link to the next request.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct SHVBLOCK {
        /// The next request of the chain, set by the caller; NULL ends it.
        pub shvnext: *mut SHVBLOCK,
        /// The variable's name, set by the caller for a request that takes one. For
        /// `RXSHV_NEXTV` the interpreter writes the next name into it instead, into the
        /// caller's buffer of `strlength` bytes or, where `strptr` is NULL, a block it
        /// allocates.
        pub shvname: CONSTRXSTRING,
        /// The value: the caller sets it for a set request. For a fetch, `RXSHV_NEXTV` or
        /// `RXSHV_PRIV` the interpreter writes the value into the caller's buffer of `strlength`
        /// bytes, setting the length written, or into a block it allocates where `strptr` is NULL.
        pub shvvalue: RXSTRING,
        /// The whole length of the name `RXSHV_NEXTV` answers, set by the interpreter. No request
        /// reads it, and the others leave it as it was.
        pub shvnamelen: usize,
        /// The whole length of the value a fetch, `RXSHV_NEXTV` or `RXSHV_PRIV` answers, set by the
        /// interpreter; it exceeds `shvvalue.strlength` where the value was truncated.
        pub shvvaluelen: usize,
        /// The request's function code, from `RXSHV_SET` to `RXSHV_PRIV`, set by the
        /// caller.
        pub shvcode: c_uchar,
        /// The request's return code, set by the interpreter: `RXSHV_OK`, or flags such as
        /// `RXSHV_NEWV`, `RXSHV_TRUNC` and `RXSHV_BADF` OR'ed together.
        pub shvret: c_uchar,
    }
}

c_typedefs! {
    C_POINTER_TYPEDEFS:
    /// `PRXSTRING`.
    PRXSTRING = *mut RXSTRING;
    /// `PCONSTRXSTRING`.
    PCONSTRXSTRING = *mut CONSTRXSTRING;
    /// `PRXSYSEXIT`.
    PRXSYSEXIT = *mut RXSYSEXIT;
    /// `PSHVBLOCK`.
    PSHVBLOCK = *mut SHVBLOCK;
}

c_struct! {
    /// The timestamp returned by the extended queue pull. See r[native.header.queue-time].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct RexxQueueTime {
        /// The hour the item was queued, 0 to 23, in the API service's local time.
        /// `RexxPullFromQueue` sets it.
        pub hours: u16,
        /// The minute the item was queued, 0 to 59. `RexxPullFromQueue` sets it.
        pub minutes: u16,
        /// The second the item was queued. `RexxPullFromQueue` sets it.
        pub seconds: u16,
        /// The fraction of the second in hundredths, which `RexxPullFromQueue` sets to 0.
        /// See r[native.header.queue-time].
        pub hundredths: u16,
        /// The day of the month the item was queued, 1 to 31. `RexxPullFromQueue` sets it.
        pub day: u16,
        /// The month the item was queued, counted from 0 for January. `RexxPullFromQueue`
        /// sets it.
        pub month: u16,
        /// The year the item was queued, counted from 1900. `RexxPullFromQueue` sets it.
        pub year: u16,
        /// The day of the week the item was queued, counted from 0 for Sunday.
        /// `RexxPullFromQueue` sets it.
        pub weekday: u16,
        /// The fraction of the second in microseconds, which `RexxPullFromQueue` sets to 0.
        pub microseconds: u32,
        /// The day of the year the item was queued, counted from 0. `RexxPullFromQueue`
        /// sets it.
        pub yearday: u32,
    }
}

c_struct! {
    /// The Unix timestamp returned by the classic queue pull.
    /// See r[native.header.queue-time].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct REXXDATETIME {
        /// The hour the item was queued, 0 to 23, in the API service's local time.
        /// `RexxPullQueue` sets it.
        pub hours: u16,
        /// The minute the item was queued, 0 to 59. `RexxPullQueue` sets it.
        pub minutes: u16,
        /// The second the item was queued. `RexxPullQueue` sets it.
        pub seconds: u16,
        /// The fraction of the second in hundredths, which `RexxPullQueue` sets to 0. See
        /// r[native.header.queue-time].
        pub hundredths: u16,
        /// The day of the month the item was queued, 1 to 31. `RexxPullQueue` sets it.
        pub day: u16,
        /// The month the item was queued, counted from 0 for January. `RexxPullQueue` sets
        /// it.
        pub month: u16,
        /// The year the item was queued, counted from 1900. `RexxPullQueue` sets it.
        pub year: u16,
        /// The day of the week the item was queued, counted from 0 for Sunday.
        /// `RexxPullQueue` sets it.
        pub weekday: u16,
        /// The fraction of the second in microseconds, which `RexxPullQueue` sets to 0.
        pub microseconds: usize,
        /// The day of the year the item was queued, counted from 0. `RexxPullQueue` sets
        /// it.
        pub yearday: usize,
        /// `RexxPullQueue` sets it to 1 with the other fields when it hands back an item; a pull
        /// that hands back none leaves the struct as it was.
        pub valid: u16,
    }
}

c_struct! {
    /// `RexxConditionData`: a condition's code, return code, message, error
    /// text, line and program, with the texts as strings. No function of the
    /// interface takes or fills one. See r[native.calls.condition-data].
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxConditionData {
        /// The condition's code. See r[native.calls.condition-data].
        pub code: wholenumber_t,
        /// The condition's return code. See r[native.calls.condition-data].
        pub rc: wholenumber_t,
        /// The condition's secondary message. See r[native.calls.condition-data].
        pub message: RXSTRING,
        /// The condition's error text. See r[native.calls.condition-data].
        pub errortext: RXSTRING,
        /// The number of the line the condition was raised on. See
        /// r[native.calls.condition-data].
        pub position: usize,
        /// The name of the program that was running. See r[native.calls.condition-data].
        pub program: RXSTRING,
    }
}

c_struct! {
    /// The condition fields written by `DecodeConditionInfo`, with text in object handles.
    #[repr(C)]
    pub struct RexxCondition {
        /// For SYNTAX, the error number from the CODE entry as its major number times 1000
        /// plus its minor number; 0 for any other condition.
        pub code: wholenumber_t,
        /// For SYNTAX, the error's major number. For any other condition, the RC entry
        /// where it is a whole number, else 0.
        pub rc: wholenumber_t,
        /// The line number from the POSITION entry, or 0 where it has none.
        pub position: usize,
        /// The CONDITION entry, the condition's name, or null where the object has none.
        pub conditionName: RexxStringObject,
        /// The MESSAGE entry, or null where the object has none.
        pub message: RexxStringObject,
        /// The ERRORTEXT entry, or null where the object has none.
        pub errortext: RexxStringObject,
        /// The PROGRAM entry, or null where the object has none.
        pub program: RexxStringObject,
        /// The DESCRIPTION entry where it is a String, else null. See
        /// r[native.calls.deviation.173].
        pub description: RexxStringObject,
        /// The ADDITIONAL entry where it is an Array, else null.
        pub additional: RexxArrayObject,
    }
}

/// Defines the anonymous union inside `ValueDescriptor` and, beside it, each
/// member's name and Rust type, which the ABI dump test (`tests/abi_dump.rs`)
/// measures against the header's union, and each member as the header
/// declares it.
macro_rules! value_union {
    ($($member:ident : $ty:ty,)*) => {
        /// The anonymous union inside `ValueDescriptor`.
        ///
        /// Every member is a view of the same word, so which one is live is what
        /// `ValueDescriptor::type` records.
        #[repr(C)]
        pub union ValueUnion {
            $(pub $member: $ty,)*
        }

        impl ValueUnion {
            /// Each member's name and the Rust type it has, in declaration
            /// order.
            #[must_use]
            pub fn member_types() -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($member), std::any::type_name::<$ty>())),*]
            }

            /// Each member as the header declares it, in order.
            pub const C_FIELDS: &'static [CField] = &[$(CField {
                name: stringify!($member),
                ty: CSpelling::Rust(stringify!($ty)),
                docs: &[],
            }),*];
        }
    };
}

value_union! {
    value_ARGLIST: RexxArrayObject,
    value_NAME: CSTRING,
    value_SCOPE: RexxObjectPtr,
    value_CSELF: POINTER,
    value_OSELF: RexxObjectPtr,
    value_SUPER: RexxClassObject,
    value_RexxObjectPtr: RexxObjectPtr,
    value_RexxClassObject: RexxClassObject,
    value_int: c_int,
    value_wholenumber_t: wholenumber_t,
    value_stringsize_t: stringsize_t,
    value_logical_t: logical_t,
    value_double: f64,
    value_CSTRING: CSTRING,
    value_POINTER: POINTER,
    value_RexxStringObject: RexxStringObject,
    value_float: f32,
    value_int8_t: i8,
    value_int16_t: i16,
    value_int32_t: i32,
    value___int32_t: i32,
    value_int64_t: i64,
    value___int64_t: i64,
    value_uint8_t: u8,
    value_uint16_t: u16,
    value_uint32_t: u32,
    value___uint32_t: u32,
    value_uint64_t: u64,
    value___uint64_t: u64,
    value_intptr_t: intptr_t,
    value_uintptr_t: uintptr_t,
    value___uintptr_t: uintptr_t,
    value_size_t: usize,
    value_ssize_t: isize,
    value_RexxArrayObject: RexxArrayObject,
    value_RexxStemObject: RexxStemObject,
    value_POINTERSTRING: POINTER,
    value_RexxMutableBufferObject: RexxMutableBufferObject,
    value_RexxVariableReferenceObject: RexxVariableReferenceObject,
    value_positive_wholenumber_t: wholenumber_t,
    value_nonnegative_wholenumber_t: wholenumber_t,
    value_OPTIONAL_RexxObjectPtr: RexxObjectPtr,
    value_OPTIONAL_int: c_int,
    value_OPTIONAL_wholenumber_t: wholenumber_t,
    value_OPTIONAL_stringsize_t: stringsize_t,
    value_OPTIONAL_logical_t: logical_t,
    value_OPTIONAL_double: f64,
    value_OPTIONAL_CSTRING: CSTRING,
    value_OPTIONAL_RexxClassObject: RexxClassObject,
    value_OPTIONAL_POINTER: POINTER,
    value_OPTIONAL_RexxStringObject: RexxStringObject,
    value_OPTIONAL_float: f32,
    value_OPTIONAL_int8_t: i8,
    value_OPTIONAL_int16_t: i16,
    value_OPTIONAL_int32_t: i32,
    value_OPTIONAL_int64_t: i64,
    value_OPTIONAL_uint8_t: u8,
    value_OPTIONAL_uint16_t: u16,
    value_OPTIONAL_uint32_t: u32,
    value_OPTIONAL_uint64_t: u64,
    value_OPTIONAL_intptr_t: intptr_t,
    value_OPTIONAL_uintptr_t: uintptr_t,
    value_OPTIONAL_ssize_t: isize,
    value_OPTIONAL_size_t: usize,
    value_OPTIONAL_RexxArrayObject: RexxArrayObject,
    value_OPTIONAL_RexxStemObject: RexxStemObject,
    value_OPTIONAL_POINTERSTRING: POINTER,
    value_OPTIONAL_RexxMutableBufferObject: RexxMutableBufferObject,
    value_OPTIONAL_positive_wholenumber_t: wholenumber_t,
    value_OPTIONAL_nonnegative_wholenumber_t: wholenumber_t,
}

c_struct! {
    /// The type code, flags, and stored value of a native argument or result.
    /// See r[native.header.descriptors].
    #[repr(C)]
    pub struct ValueDescriptor {
        /// The value, in the union member that the type code names. The interpreter fills
        /// an argument's before the call, and the entry writes its result into element 0.
        /// See r[native.header.descriptors].
        pub value: ValueUnion,
        /// The value code of the member `value` holds, which whoever stores the value sets
        /// with it.
        pub r#type: u16 => "type",
        /// The flags the interpreter sets before the call: `ARGUMENT_EXISTS` where the
        /// argument was given, and `SPECIAL_ARGUMENT` too for a special parameter. See
        /// r[native.header.entry-constants].
        pub flags: u16,
    }
}

/// The C++ assignments to a `ValueDescriptor`: for each, the tokens of the
/// Rust type of the value assigned and the name of the value code whose
/// union member it stores. An assignment sets `type` to that code and leaves
/// `flags` as it was.
pub const VALUE_ASSIGNMENTS: &[(&str, &str)] = &[
    ("RexxObjectPtr", "RexxObjectPtr"),
    ("RexxStringObject", "RexxStringObject"),
    ("RexxArrayObject", "RexxArrayObject"),
    ("RexxStemObject", "RexxStemObject"),
    ("RexxMutableBufferObject", "RexxMutableBufferObject"),
    ("CSTRING", "CSTRING"),
    ("POINTER", "POINTER"),
    ("wholenumber_t", "wholenumber_t"),
    ("f32", "float"),
    ("f64", "double"),
];

/// The C++ conversions of a `ValueDescriptor`: for each, the tokens of the
/// Rust type it converts to and the name of the value code whose union member
/// it answers. A conversion reads that member whatever `type` holds.
pub const VALUE_CONVERSIONS: &[(&str, &str)] = &[
    ("RexxObjectPtr", "RexxObjectPtr"),
    ("RexxStringObject", "RexxStringObject"),
    ("RexxArrayObject", "RexxArrayObject"),
    ("RexxStemObject", "RexxStemObject"),
    ("RexxMutableBufferObject", "RexxMutableBufferObject"),
    ("CSTRING", "CSTRING"),
    ("POINTER", "POINTER"),
    ("wholenumber_t", "wholenumber_t"),
    ("stringsize_t", "stringsize_t"),
    ("f32", "float"),
    ("f64", "double"),
];

/// Defines each handler type the header declares: a function the interpreter
/// calls, whose C name is the function type and whose Rust name is the
/// pointer to it. Beside them, in the table `$table`, each name with the
/// tokens of its result's Rust type (`None` for none) and of each parameter's,
/// from which the header generator spells the C declaration.
macro_rules! c_handlers {
    (
        $table:ident, $types:ident:
        $($(#[$meta:meta])* $name:ident = fn($($arg:ty),* $(,)?) $(-> $ret:ty)?;)*
    ) => {
        $( $(#[$meta])* pub type $name = unsafe extern "C-unwind" fn($($arg),*) $(-> $ret)?; )*

        /// Each handler type, as the header names it, and its C declaration's
        /// parts, in declaration order.
        pub const $table: &[(&str, CMember)] = &[$((
            stringify!($name),
            CMember::Function {
                returns: c_handlers!(@returns $($ret)?),
                parameters: &[$(stringify!($arg)),*],
            },
        )),*];

        /// Each handler type's name and the Rust type it has, in declaration
        /// order.
        #[must_use]
        pub fn $types() -> Vec<(&'static str, &'static str)> {
            vec![$((stringify!($name), std::any::type_name::<$name>())),*]
        }
    };
    (@returns) => { None };
    (@returns $ret:ty) => { Some(stringify!($ret)) };
}

c_handlers! {
    C_HANDLERS, c_handler_types:
    /// `RexxSubcomHandler`: a classic command handler. It receives the
    /// command, a flag word it sets and a result buffer, and answers a return
    /// code.
    RexxSubcomHandler = fn(*mut CONSTRXSTRING, *mut c_ushort, *mut RXSTRING) -> RexxReturnCode;
    /// `RexxRoutineHandler`: a classic external function. It receives its
    /// name, its arguments, the current queue's name and a result buffer, and
    /// answers zero when it ran.
    RexxRoutineHandler = fn(CSTRING, usize, *mut CONSTRXSTRING, CSTRING, *mut RXSTRING) -> usize;
    /// `RexxFunctionHandler`: as [`RexxRoutineHandler`].
    RexxFunctionHandler = fn(CSTRING, usize, *mut CONSTRXSTRING, CSTRING, *mut RXSTRING) -> usize;
    /// `RexxExitHandler`: a classic system exit. It receives the exit's
    /// function and subfunction codes and the parameter block, and answers
    /// whether it handled the exit.
    RexxExitHandler = fn(c_int, c_int, PEXIT) -> c_int;
}

c_handlers! {
    API_HANDLERS, api_handler_types:
    /// `RexxContextExitHandler`: a context exit. It receives the exit context,
    /// the exit's function and subfunction codes and the parameter block, and
    /// answers whether it handled the exit.
    RexxContextExitHandler = fn(*mut RexxExitContext_, c_int, c_int, PEXIT) -> c_int;
    /// `RexxContextCommandHandler`: a command environment's handler. It
    /// receives the exit context, the environment's name and the command, and
    /// answers the command's return code object.
    RexxContextCommandHandler = fn(
        *mut RexxExitContext_, RexxStringObject, RexxStringObject
    ) -> RexxObjectPtr;
    /// `RexxRedirectingCommandHandler`: as [`RexxContextCommandHandler`], with
    /// the redirector context through which the command's input and output
    /// pass.
    RexxRedirectingCommandHandler = fn(
        *mut RexxExitContext_,
        RexxStringObject,
        RexxStringObject,
        *mut RexxIORedirectorContext_,
    ) -> RexxObjectPtr;
}

/// `RexxPackageLoader` and `RexxPackageUnloader`.
pub type PackageHook = unsafe extern "C-unwind" fn(*mut RexxThreadContext_);
/// `RexxPackageLoader`, the hook a package runs when it is loaded.
pub type RexxPackageLoader = PackageHook;
/// `RexxPackageUnloader`, the hook a package runs when it is unloaded.
pub type RexxPackageUnloader = PackageHook;

c_struct! {
    /// A row of a native package routine table. See r[native.header.tables].
    #[repr(C)]
    #[derive(Debug)]
    pub struct RexxRoutineEntry {
        /// The row's style, `ROUTINE_TYPED_STYLE` or `ROUTINE_CLASSIC_STYLE`; 0 ends the
        /// table. See r[native.header.entry-constants].
        pub style: c_int,
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved1: c_int,
        /// The NUL-terminated name the routine is found by. See r[native.header.tables].
        pub name: *const c_char,
        /// The function the interpreter calls: an entry a `RexxRoutine<N>` declaration
        /// defines for the typed style, a `RexxRoutineHandler` for the classic one.
        pub entry_point: *mut c_void => "entryPoint",
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved2: c_int,
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved3: c_int,
    }
}

c_struct! {
    /// A row of a native package method table. See r[native.header.tables].
    #[repr(C)]
    #[derive(Debug)]
    pub struct RexxMethodEntry {
        /// The row's style, `METHOD_TYPED_STYLE`; 0 ends the table. See
        /// r[native.header.entry-constants].
        pub style: c_int,
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved1: c_int,
        /// The NUL-terminated name the method is found by. See r[native.header.tables].
        pub name: *const c_char,
        /// The function the interpreter calls, an entry a `RexxMethod<N>` declaration
        /// defines.
        pub entry_point: *mut c_void => "entryPoint",
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved2: c_int,
        /// Reserved. The table macros write 0 and the interpreter does not read it.
        pub reserved3: c_int,
    }
}

c_struct! {
    /// The descriptor a native library returns from `RexxGetPackage`.
    /// See r[native.header.package].
    #[repr(C)]
    #[derive(Debug)]
    pub struct RexxPackageEntry {
        /// The size of `RexxPackageEntry` in bytes, which `STANDARD_PACKAGE_HEADER` writes.
        /// The interpreter does not read it. See r[native.header.package].
        pub size: c_int,
        /// The package interface number, `REXX_PACKAGE_API_NO`, which
        /// `STANDARD_PACKAGE_HEADER` writes. The interpreter does not read it. See
        /// r[native.header.package].
        pub api_version: c_int => "apiVersion",
        /// The oldest interpreter version the package works with, such as
        /// `REXX_INTERPRETER_5_0_0`, or 0 for any. A newer one than the running interpreter
        /// refuses the load. See r[native.loading.version].
        pub required_version: c_int => "requiredVersion",
        /// The package's NUL-terminated name, set by the library.
        pub package_name: *const c_char => "packageName",
        /// The package's NUL-terminated version, or NULL (`NO_VERSION_YET`) for none. See
        /// r[native.header.package].
        pub package_version: *const c_char => "packageVersion",
        /// The hook the interpreter runs with a thread context when it first loads the
        /// library, or NULL for none. See r[native.loading.once].
        pub loader: Option<RexxPackageLoader>,
        /// The hook the interpreter runs when the last instance of the process is
        /// terminated, or NULL for none. See r[native.loading.unload].
        pub unloader: Option<RexxPackageUnloader>,
        /// The routine table, ending with a row of all zeros, or NULL for none. See
        /// r[native.header.tables].
        pub routines: *mut RexxRoutineEntry,
        /// The method table, ending with a row of all zeros, or NULL for none. See
        /// r[native.header.tables].
        pub methods: *mut RexxMethodEntry,
    }
}

c_struct! {
    /// `RexxContextEnvironment`: a command environment's handler and name, an
    /// entry of the `DIRECT_ENVIRONMENTS` option.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxContextEnvironment {
        /// The handler the interpreter calls for each command sent to the environment. A
        /// null handler ends the list.
        pub handler: Option<RexxContextCommandHandler>,
        /// The NUL-terminated name ADDRESS reaches the environment by. A null name ends the
        /// list.
        pub name: *const c_char,
    }
}

c_struct! {
    /// `RexxRedirectingEnvironment`: a redirecting command environment's
    /// handler and name, an entry of the `REDIRECTING_ENVIRONMENTS` option.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxRedirectingEnvironment {
        /// The handler the interpreter calls for each command sent to the environment, with
        /// the redirector context for its input and output. A null handler ends the list.
        pub handler: Option<RexxRedirectingCommandHandler>,
        /// The NUL-terminated name ADDRESS reaches the environment by. A null name ends the
        /// list.
        pub name: *const c_char,
    }
}

c_struct! {
    /// `RexxRegisteredEnvironment`: the name a subcommand handler is
    /// registered under and the environment name it serves, an entry of the
    /// `REGISTERED_ENVIRONMENTS` option.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxRegisteredEnvironment {
        /// The NUL-terminated name a subcommand handler was registered under with
        /// `RexxRegisterSubcomExe` or `RexxRegisterSubcomDll`. A null name ends the list.
        pub registeredName: *const c_char,
        /// The NUL-terminated environment name whose commands go to that handler, compared
        /// without regard to case. A null name ends the list.
        pub name: *const c_char,
    }
}

c_struct! {
    /// `RexxLibraryPackage`: a package's name and its table, the value of the
    /// `REGISTER_LIBRARY` option.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RexxLibraryPackage {
        /// The NUL-terminated library name the package is registered under, which a later
        /// load of that name finds.
        pub registeredName: *const c_char,
        /// The package entry, as `RexxGetPackage` would answer it for a library on disk.
        pub table: *mut RexxPackageEntry,
    }
}

c_struct! {
    /// `RexxOption`: one option of a new interpreter instance, its name and a
    /// value of the type the name implies.
    #[repr(C)]
    pub struct RexxOption {
        /// The option's name, such as `APPLICATION_DATA`; a null name ends the list. The
        /// interpreter stops reading the list at a name it does not know.
        pub optionName: *const c_char,
        /// The option's value, set by the caller. The interpreter reads it as a pointer,
        /// whatever its type code says.
        pub option: ValueDescriptor,
    }
}

c_struct! {
    /// `RexxInstance_`.
    #[repr(C)]
    pub struct RexxInstance_ {
        /// The instance's interface table, set by the interpreter. Each C++ method of the
        /// context calls the member of the same name. See r[native.header.context-methods].
        pub functions: *mut RexxInstanceInterface,
        /// The pointer the `APPLICATION_DATA` option gave when the instance was created,
        /// else NULL. `GetApplicationData` answers it. See
        /// r[native.header.context-methods].
        pub applicationData: *mut c_void,
    }
}

c_struct! {
    /// `RexxThreadContext_`.
    #[repr(C)]
    pub struct RexxThreadContext_ {
        /// The interpreter instance the thread belongs to, set by the interpreter. Every
        /// thread context of one interpreter links the same instance. See
        /// r[native.threads.instance].
        pub instance: *mut RexxInstance_,
        /// The thread context's interface table, set by the interpreter. Most C++ methods of the
        /// context call a member of this table, not always the one of the same name. See
        /// r[native.header.context-methods].
        pub functions: *mut RexxThreadInterface,
    }
}

c_struct! {
    /// `RexxMethodContext_`.
    #[repr(C)]
    pub struct RexxMethodContext_ {
        /// The thread context of the thread the method runs on, set by the interpreter. The
        /// context's thread context methods call through it.
        pub threadContext: *mut RexxThreadContext_,
        /// The method context's interface table, set by the interpreter. Most C++ methods of the
        /// context call a member of this table, not always the one of the same name. See
        /// r[native.header.context-methods].
        pub functions: *mut MethodContextInterface,
        /// The descriptor array of the running call, the result in element 0 and then one
        /// per declared parameter, set by the interpreter while the entry runs and NULL
        /// otherwise. `argumentExists` reads it.
        pub arguments: *mut ValueDescriptor,
    }
}

c_struct! {
    /// `RexxCallContext_`.
    #[repr(C)]
    pub struct RexxCallContext_ {
        /// The thread context of the thread the call runs on, set by the interpreter. The
        /// context's thread context methods call through it.
        pub threadContext: *mut RexxThreadContext_,
        /// The call context's interface table, set by the interpreter. Most C++ methods of the
        /// context call a member of this table, not always the one of the same name. See
        /// r[native.header.context-methods].
        pub functions: *mut CallContextInterface,
        /// The descriptor array of the running call, the result in element 0 and then one
        /// per declared parameter, set by the interpreter while the entry runs and NULL
        /// otherwise. `argumentExists` reads it.
        pub arguments: *mut ValueDescriptor,
    }
}

c_struct! {
    /// `RexxExitContext_`.
    #[repr(C)]
    pub struct RexxExitContext_ {
        /// The thread context of the thread the handler runs on, set by the interpreter.
        /// The context's thread context methods call through it.
        pub threadContext: *mut RexxThreadContext_,
        /// The exit context's interface table, set by the interpreter. Most C++ methods of the
        /// context call a member of this table, not always the one of the same name. See
        /// r[native.header.context-methods].
        pub functions: *mut ExitContextInterface,
        /// Unused by exits and command handlers; the interpreter leaves it NULL.
        pub arguments: *mut ValueDescriptor,
    }
}

c_struct! {
    /// `RexxIORedirectorContext_`.
    #[repr(C)]
    pub struct RexxIORedirectorContext_ {
        /// The redirector context's interface table, set by the interpreter. Each C++
        /// method of the context calls the member of the same name. See
        /// r[native.header.context-methods].
        pub functions: *mut IORedirectorInterface,
    }
}

/// A context we handed out, together with the state that owns it.
///
/// `C` is first by value, so the address of the wrapper is the address of the
/// public struct and `ffi::owner_of` recovers `owner` by casting back.
#[repr(C)]
pub struct Owned<C, T> {
    pub context: C,
    pub owner: *mut T,
}

/// The refusal text for `entry`, a stub member no populated table leaves.
fn refusal_text(entry: &str) -> String {
    format!("{entry} is not implemented")
}

/// Abandon the process, naming the entry the caller reached.
///
/// # Panics
/// Always. The stubs below call it, and each is an `extern "C"` frame, so the
/// panic aborts rather than unwinding into the extension's stack.
fn abort(entry: &str) -> ! {
    panic!("{}", refusal_text(entry));
}

/// Abandon the process, naming the entry the caller reached, without
/// unwinding: the stubs that call it are `extern "C-unwind"` frames, which a
/// panic would leave into the extension's stack.
fn abort_now(entry: &str) -> ! {
    eprintln!("{}", refusal_text(entry));
    std::process::abort()
}

thread_local! {
    /// The first refusing slot the running native call or package hook
    /// reached.
    ///
    /// Set by a refusing stub and taken by [`recording_refusals`] around the
    /// one call it records, on the thread making that call, so it holds no
    /// state beyond that call: a nested call saves the outer record and puts it
    /// back. Every place extension code runs reads the record and refuses
    /// loudly on it: `invoke::call` for a method or routine, `invoke::hook` for
    /// a loader or unloader.
    static REFUSED: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Records that the running call reached `entry`, keeping an earlier record.
pub(crate) fn refuse(entry: &'static str) {
    if REFUSED.get().is_none() {
        REFUSED.set(Some(entry));
    }
}

/// Runs `call` over a fresh record and answers what it answered with the first
/// refusing slot it reached, restoring the record in force before.
pub(crate) fn recording_refusals<R>(call: impl FnOnce() -> R) -> (R, Option<&'static str>) {
    let outer = REFUSED.replace(None);
    let answered = call();
    let refused = REFUSED.replace(outer);
    (answered, refused)
}

/// What a refusing stub answers after recording itself: the value a stub
/// answers on its failure path, a null handle, a zero or `false`, with any
/// other value named at its member.
trait RefusedValue {
    const REFUSED: Self;
}

impl<T> RefusedValue for *mut T {
    const REFUSED: Self = std::ptr::null_mut();
}

impl RefusedValue for usize {
    const REFUSED: Self = 0;
}

impl RefusedValue for isize {
    const REFUSED: Self = 0;
}

/// The Rust type of one interface member.
///
/// A function member is `unsafe` to call, because it trusts raw pointers that
/// only its caller can vouch for.
macro_rules! entry_type {
    (value $ty:ty = $value:expr) => {
        $ty
    };
    (unwinds call($($arg:ty),*)) => {
        unsafe extern "C-unwind" fn($($arg),*)
    };
    (unwinds call($($arg:ty),*) -> $ret:ty) => {
        unsafe extern "C-unwind" fn($($arg),*) -> $ret
    };
    ($(aborts)? call($($arg:ty),*)) => {
        unsafe extern "C" fn($($arg),*)
    };
    ($(aborts)? call($($arg:ty),*) -> $ret:ty $(, failing $value:expr)?) => {
        unsafe extern "C" fn($($arg),*) -> $ret
    };
}

/// The value one interface member holds in a table nothing has built yet.
///
/// A function member records itself and returns, unless it is marked `aborts`,
/// which answers a data pointer the extension dereferences, or `unwinds`, which
/// leaves the extension by unwinding as an exception does: no value either could
/// return is safe.
macro_rules! entry_stub {
    ($entry:expr, value $ty:ty = $value:expr) => {
        $value
    };
    ($entry:expr, call($($arg:ty),*)) => {{
        extern "C" fn stub($(_: $arg),*) {
            refuse($entry)
        }
        stub
    }};
    ($entry:expr, call($($arg:ty),*) -> $ret:ty) => {{
        extern "C" fn stub($(_: $arg),*) -> $ret {
            refuse($entry);
            <$ret as RefusedValue>::REFUSED
        }
        stub
    }};
    ($entry:expr, call($($arg:ty),*) -> $ret:ty, failing $value:expr) => {{
        extern "C" fn stub($(_: $arg),*) -> $ret {
            refuse($entry);
            $value
        }
        stub
    }};
    ($entry:expr, unwinds call($($arg:ty),*)) => {{
        extern "C-unwind" fn stub($(_: $arg),*) {
            abort_now($entry)
        }
        stub
    }};
    ($entry:expr, unwinds call($($arg:ty),*) -> $ret:ty) => {{
        extern "C-unwind" fn stub($(_: $arg),*) -> $ret {
            refuse($entry);
            <$ret as RefusedValue>::REFUSED
        }
        stub
    }};
    ($entry:expr, aborts call($($arg:ty),*)) => {{
        extern "C" fn stub($(_: $arg),*) {
            abort($entry)
        }
        stub
    }};
    ($entry:expr, aborts call($($arg:ty),*) -> $ret:ty) => {{
        extern "C" fn stub($(_: $arg),*) -> $ret {
            abort($entry)
        }
        stub
    }};
}

/// A function member's address, `None` for a data member.
macro_rules! entry_address {
    ($member:expr, value $ty:ty = $value:expr) => {
        None
    };
    ($member:expr, $($kind:tt)*) => {
        Some({
            #[expect(
                clippy::as_conversions,
                reason = "a function pointer has no method that answers its address"
            )]
            let address = $member as usize;
            address
        })
    };
}

/// Whether one interface member's refusing stub aborts: marked `aborts` or
/// `unwinds`.
macro_rules! entry_aborts {
    (aborts $($rest:tt)*) => {
        true
    };
    (unwinds call($($arg:ty),*) -> $ret:ty) => {
        false
    };
    (unwinds $($rest:tt)*) => {
        true
    };
    ($($rest:tt)*) => {
        false
    };
}

/// One interface member as the header declares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CMember {
    /// A data member, with the tokens of its Rust type.
    Value(&'static str),
    /// A function pointer: the tokens of its result's Rust type (`None` when it
    /// returns nothing) and of each parameter's.
    Function {
        returns: Option<&'static str>,
        parameters: &'static [&'static str],
    },
}

/// One interface member's [`CMember`], from the same tokens that give its Rust
/// type.
macro_rules! entry_c {
    (value $ty:ty = $value:expr) => {
        CMember::Value(stringify!($ty))
    };
    ($(aborts)? $(unwinds)? call($($arg:ty),*)) => {
        CMember::Function { returns: None, parameters: &[$(stringify!($arg)),*] }
    };
    ($(aborts)? $(unwinds)? call($($arg:ty),*) -> $ret:ty $(, failing $value:expr)?) => {
        CMember::Function { returns: Some(stringify!($ret)), parameters: &[$(stringify!($arg)),*] }
    };
}

/// One interface table, and the member names a test measures it against.
///
/// `populated` additionally builds `REFUSING`, in which no member is a null
/// pointer: a function member's type is not nullable, and the literal must
/// name every field.
macro_rules! interface {
    (@shape
        $(#[doc = $doc:literal])+
        $Name:ident {
            $( $(#[doc = $field_doc:literal])* $field:ident : { $($kind:tt)* } ),* $(,)?
        }
    ) => {
        $(#[doc = $doc])+
        #[repr(C)]
        pub struct $Name {
            $( $(#[doc = $field_doc])* pub $field: entry_type!($($kind)*), )*
        }

        impl $Name {
            /// The table's documentation, which the header writes before it.
            pub const C_DOCS: &'static [&'static str] = &[$($doc),+];

            /// Each member's documentation, in the order of [`Self::FIELDS`],
            /// which the header writes before the member and before each C++
            /// method that reaches it.
            pub const MEMBER_DOCS: &'static [&'static [&'static str]] =
                &[$(&[$($field_doc),*]),*];

            /// The member names the frozen header declares, in order.
            pub const FIELDS: &'static [&'static str] = &[$(stringify!($field)),*];

            /// Each member as the header declares it, in order.
            pub const C_DECLS: &'static [(&'static str, CMember)] =
                &[$((stringify!($field), entry_c!($($kind)*))),*];

            /// For each of [`Self::FIELDS`], whether its refusing stub aborts
            /// rather than records and returns.
            pub const ABORTS: &'static [bool] = &[$(entry_aborts!($($kind)*)),*];

            /// For each of [`Self::FIELDS`], the Rust type of the member.
            #[must_use]
            pub fn member_types() -> Vec<&'static str> {
                vec![$(std::any::type_name::<entry_type!($($kind)*)>()),*]
            }

            /// For each function member, its name and the address it holds.
            #[must_use]
            pub fn addresses(&self) -> Vec<(&'static str, usize)> {
                [$( (stringify!($field), entry_address!(self.$field, $($kind)*)) ),*]
                    .into_iter()
                    .filter_map(|(name, address)| Some((name, address?)))
                    .collect()
            }
        }
    };
    (@refusing $Name:ident {
        $( $(#[doc = $field_doc:literal])* $field:ident : { $($kind:tt)* } ),* $(,)?
    }) => {
        impl $Name {
            /// Every function member refusing loudly, for a table whose
            /// bodies later tasks write.
            ///
            /// The object members are null until an interpreter instance
            /// fills them, which is not this task's.
            pub const REFUSING: Self = Self {
                $( $field: entry_stub!(
                    concat!(stringify!($Name), ".", stringify!($field)),
                    $($kind)*
                ), )*
            };
        }
    };
    ($(#[doc = $doc:literal])+ $Name:ident, populated { $($body:tt)* }) => {
        interface!(@shape $(#[doc = $doc])+ $Name { $($body)* });
        interface!(@refusing $Name { $($body)* });
    };
}

interface! {
    /// The functions of an interpreter instance, which a `RexxInstance` reaches through
    /// its `functions` field and its C++ methods. See r[native.threads.instance].
    RexxInstanceInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `INSTANCE_INTERFACE_VERSION`. See r[native.header.versions].
        interfaceVersion: { value wholenumber_t = INSTANCE_INTERFACE_VERSION },
        /// Ends the interpreter instance and returns once it has ended. It does nothing when called
        /// from a thread running a native call of that interpreter, or for an interpreter that no
        /// embedding program created. A thread still attached afterwards has each later callback
        /// refused. See r[native.threads.end.deviation.176].
        Terminate: { call(*mut RexxInstance_) },
        /// Stores through the pointer a thread context for the calling thread, attached as an
        /// activity of its own or, in a native call, that call's, and answers `true`. Answers
        /// `false`, storing `NULL`, where the interpreter refuses. See r[native.threads.attach].
        AttachThread: { call(*mut RexxInstance_, *mut *mut RexxThreadContext_) -> logical_t },
        /// Answers the version of the interpreter, `REXX_CURRENT_INTERPRETER_VERSION`, in the
        /// form `0x00xxyyzz`. See r[native.header.versions].
        InterpreterVersion: { call(*mut RexxInstance_) -> usize },
        /// Answers the language level the interpreter implements, `REXX_CURRENT_LANGUAGE_LEVEL`,
        /// in the form `0x0000mmnn`. See r[native.header.versions].
        LanguageLevel: { call(*mut RexxInstance_) -> usize },
        /// Asks every activity of the interpreter that is running a message to halt, taking the
        /// HALT condition at its next clause. An attached thread running no message is not asked,
        /// and the next message it sends runs unhalted. It may be called from any thread, and does
        /// nothing once the interpreter has ended. See r[native.threads.halt].
        Halt: { call(*mut RexxInstance_) },
        /// Turns the external trace of every activity of the interpreter that runs Rexx code on
        /// (`true`) or off (`false`). It may be called from any thread, and does nothing once the
        /// interpreter has ended. See r[native.threads.trace].
        SetTrace: { call(*mut RexxInstance_, logical_t) },
        /// Makes the handler, of type `DIRECT_COMMAND_ENVIRONMENT` or
        /// `REDIRECTING_COMMAND_ENVIRONMENT`, run the commands sent to the environment name, in any
        /// case, in place of the one it had. Any other type, a null name or a null handler
        /// registers nothing. See r[native.handlers.add].
        AddCommandEnvironment: { call(*mut RexxInstance_, *const c_char, REXXPFN, c_int) },
        /// Adds the handler as `AddCommandEnvironment` does, but over the one in use under the
        /// name, which `.CommandHandler~deregister` uncovers again. Answers `true` where it was
        /// added, and `false` otherwise. See r[native.handlers.add].
        StackCommandEnvironment: {
            call(*mut RexxInstance_, *const c_char, REXXPFN, c_int) -> logical_t
        },
    }
}

interface! {
    /// The functions every context offers, which a `RexxThreadContext` reaches through its
    /// `functions` field and its C++ methods. The method, call and exit contexts have C++
    /// methods of the same names, which forward to their `threadContext`, for all but
    /// `DetachThread`, `HaltThread` and `SetThreadTrace`; their `DisplayCondition` answers
    /// a `logical_t`. See r[native.header.context-methods].
    RexxThreadInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `THREAD_INTERFACE_VERSION`. See r[native.header.versions].
        interfaceVersion: { value wholenumber_t = THREAD_INTERFACE_VERSION },
        /// Undoes one `AttachThread` of the calling thread. The last one ends the thread's activity
        /// and releases the references it made. Through an attached thread's context from another
        /// thread it does nothing; through a native call's context from another thread it does
        /// nothing, and that call raises 98.983 once it returns. See r[native.threads.attach],
        /// r[native.threads.attach.deviation.177] and r[native.threads.context.deviation.19].
        DetachThread: { call(*mut RexxThreadContext_) },
        /// Asks only the activity of this thread context to halt, at its next clause. Called
        /// through an attached thread's context from another thread, it does nothing.
        /// See r[native.threads.halt].
        HaltThread: { call(*mut RexxThreadContext_) },
        /// Turns the external trace of this thread context's activity on (`true`) or off
        /// (`false`), from the clause after the one that made the call.
        /// See r[native.threads.trace].
        SetThreadTrace: { call(*mut RexxThreadContext_, logical_t) },
        /// Holds the object until `ReleaseGlobalReference` releases it, so that its handle stays
        /// valid in later native calls, and answers that handle, or `NULLOBJECT` where the handle
        /// names no object. Each request adds a hold: an object requested twice answers the same
        /// handle and stays held until it has been released twice.
        RequestGlobalReference: { call(*mut RexxThreadContext_, RexxObjectPtr) -> RexxObjectPtr },
        /// Releases one hold that `RequestGlobalReference` took; once each request has been
        /// released, the object can be collected when nothing else holds it. The handle still
        /// names the object until it is collected. A handle that names no global reference is
        /// ignored.
        ReleaseGlobalReference: { call(*mut RexxThreadContext_, RexxObjectPtr) },
        /// Drops the local reference that keeps the object alive, so that it can be collected once
        /// nothing else holds it. The handle still names the object until it is collected. On an
        /// attached thread's context it also drops the copies made for the object, so an address
        /// that `StringData`, `ObjectToStringValue` or `BufferStringData` answered for it is no
        /// longer valid.
        ReleaseLocalReference: { call(*mut RexxThreadContext_, RexxObjectPtr) },
        /// Sends the message named by the string, in any case, to the object with the items of the
        /// array as its arguments, an empty slot omitted, and answers its result, or `NULLOBJECT`
        /// where there is none or a condition was raised or thrown. A null array, or an object that
        /// is not an `Array`, sends nothing and answers `NULLOBJECT` with no condition. See
        /// r[native.calls.send] and r[native.calls.send.thrown].
        SendMessage: {
            call(*mut RexxThreadContext_, RexxObjectPtr, CSTRING, RexxArrayObject) -> RexxObjectPtr
        },
        /// Sends the message named by the string, in any case, to the object with no arguments and
        /// answers its result, or `NULLOBJECT` where there is none or a condition was raised or
        /// thrown. See r[native.calls.send] and r[native.calls.send.thrown].
        SendMessage0: { call(*mut RexxThreadContext_, RexxObjectPtr, CSTRING) -> RexxObjectPtr },
        /// Sends the message named by the string, in any case, to the object with one argument,
        /// omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where there is
        /// none or a condition was raised or thrown. See r[native.calls.send] and
        /// r[native.calls.send.thrown].
        SendMessage1: {
            call(*mut RexxThreadContext_, RexxObjectPtr, CSTRING, RexxObjectPtr) -> RexxObjectPtr
        },
        /// Sends the message named by the string, in any case, to the object with two arguments,
        /// each omitted where it is `NULLOBJECT`, and answers its result, or `NULLOBJECT` where
        /// there is none or a condition was raised or thrown. See r[native.calls.send] and
        /// r[native.calls.send.thrown].
        SendMessage2: {
            call(
                *mut RexxThreadContext_,
                RexxObjectPtr,
                CSTRING,
                RexxObjectPtr,
                RexxObjectPtr
            ) -> RexxObjectPtr
        },
        /// Answers the directory that `.local` names.
        GetLocalEnvironment: { call(*mut RexxThreadContext_) -> RexxDirectoryObject },
        /// Answers the directory that `.environment` names.
        GetGlobalEnvironment: { call(*mut RexxThreadContext_) -> RexxDirectoryObject },
        /// Answers whether the object is an instance of the class, as the built-in `isInstanceOf`
        /// method decides (an override does not run), and `false` where the handle names no object.
        /// A handle that is not a class answers `false` and holds error 88.914, which the caller
        /// gets when the call returns. See r[native.threads.members].
        IsInstanceOf: {
            call(*mut RexxThreadContext_, RexxObjectPtr, RexxClassObject) -> logical_t
        },
        /// Answers whether the object is an instance of the class that the name names, found as
        /// `FindClass` finds it, and `false` where the name names no class.
        /// See r[native.threads.members].
        IsOfType: { call(*mut RexxThreadContext_, RexxObjectPtr, CSTRING) -> logical_t },
        /// Answers whether the object has a method for the name, in any case, as the built-in
        /// `hasMethod` method decides (an override does not run). See r[native.threads.members].
        HasMethod: { call(*mut RexxThreadContext_, RexxObjectPtr, CSTRING) -> logical_t },
        /// Loads the package that the name resolves to by the program search, runs its prologue
        /// and answers it, or `NULLOBJECT` where loading raised a condition. A package already
        /// loaded under the name is answered again without loading it anew.
        LoadPackage: { call(*mut RexxThreadContext_, CSTRING) -> RexxPackageObject },
        /// Loads a package from the source text or compiled image of the given length under the
        /// given name and answers it, or `NULLOBJECT` where that raised a condition. A package
        /// already loaded under the name is answered as it is.
        LoadPackageFromData: {
            call(*mut RexxThreadContext_, CSTRING, CSTRING, usize) -> RexxPackageObject
        },
        /// Loads the native library of the given name, as a package's `loadLibrary` method does,
        /// and answers `true` where it is loaded, or `false` where it is not found or its version
        /// check or loader raised a condition. A library already loaded is not loaded again. Where
        /// the loader leaves by a `Throw` member, this call does not return either, and the calling
        /// extension is left too.
        LoadLibrary: { unwinds call(*mut RexxThreadContext_, CSTRING) -> logical_t },
        /// Registers the package entry as the native library of the given name, running its loader,
        /// and answers `true`. Answers `false` where a library of that name is held already, the
        /// entry is null, or its version check or loader raised a condition. Where the loader
        /// leaves by a `Throw` member, this call does not return either, and the calling extension
        /// is left too.
        RegisterLibrary: {
            unwinds call(*mut RexxThreadContext_, CSTRING, *mut RexxPackageEntry) -> logical_t
        },
        /// Answers the class that the name, in any case, names in the context of the running
        /// native call, or `NULLOBJECT` where it names no class.
        FindClass: { call(*mut RexxThreadContext_, CSTRING) -> RexxClassObject },
        /// Answers the class that the name, in any case, names in the package, as the built-in
        /// `findClass` method of a package finds it, or `NULLOBJECT` where it finds no class. An
        /// object that is not a `Package` answers `NULLOBJECT` and holds error 97.1. See
        /// r[native.threads.members].
        FindPackageClass: {
            call(*mut RexxThreadContext_, RexxPackageObject, CSTRING) -> RexxClassObject
        },
        /// Answers a table of the routines that the package holds, public or not, by name, as the
        /// built-in `routines` method of a package answers it (an override does not run). See
        /// r[native.threads.members].
        GetPackageRoutines: {
            call(*mut RexxThreadContext_, RexxPackageObject) -> RexxDirectoryObject
        },
        /// Answers a table of the public routines of the package, by name, as the built-in
        /// `publicRoutines` method of a package answers it (an override does not run). See
        /// r[native.threads.members].
        GetPackagePublicRoutines: {
            call(*mut RexxThreadContext_, RexxPackageObject) -> RexxDirectoryObject
        },
        /// Answers a table of the classes that the package holds, public or not, by name, as the
        /// built-in `classes` method of a package answers it (an override does not run). See
        /// r[native.threads.members].
        GetPackageClasses: {
            call(*mut RexxThreadContext_, RexxPackageObject) -> RexxDirectoryObject
        },
        /// Answers a table of the public classes of the package, by name, as the built-in
        /// `publicClasses` method of a package answers it (an override does not run). See
        /// r[native.threads.members].
        GetPackagePublicClasses: {
            call(*mut RexxThreadContext_, RexxPackageObject) -> RexxDirectoryObject
        },
        /// Answers a table of the methods that the package defines outside any class, by name, as
        /// the built-in `definedMethods` method of a package answers it (an override does not run).
        /// See r[native.threads.members].
        GetPackageMethods: {
            call(*mut RexxThreadContext_, RexxPackageObject) -> RexxDirectoryObject
        },
        /// Runs the routine with the items of the array as its arguments, or with none for a null
        /// array, and answers its result, or `NULLOBJECT` where there is none or a condition was
        /// raised or thrown. See r[native.calls.send.thrown].
        CallRoutine: {
            call(*mut RexxThreadContext_, RexxRoutineObject, RexxArrayObject) -> RexxObjectPtr
        },
        /// Runs the program file that the name resolves to, with the items of the array as its
        /// arguments, or with none for a null array, and answers its result, or `NULLOBJECT` where
        /// there is none or a condition was raised, such as error 3.901 where no program is found.
        /// An argument array that is not an `Array` runs nothing.
        CallProgram: { call(*mut RexxThreadContext_, CSTRING, RexxArrayObject) -> RexxObjectPtr },
        /// Makes a `Method` from the source text of the given length under the given name and
        /// answers it, or `NULLOBJECT` where compiling it raised a condition.
        NewMethod: { call(*mut RexxThreadContext_, CSTRING, CSTRING, usize) -> RexxMethodObject },
        /// Makes a `Routine` from the source text or compiled image of the given length under the
        /// given name and answers it, or `NULLOBJECT` where that raised a condition.
        NewRoutine: { call(*mut RexxThreadContext_, CSTRING, CSTRING, usize) -> RexxRoutineObject },
        /// Answers whether the object is a `Routine`, an instance of a subclass included, and
        /// `false` where the handle names no object.
        IsRoutine: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers whether the object is a `Method`, an instance of a subclass included, and
        /// `false` where the handle names no object.
        IsMethod: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the package of the routine, as the routine's own `package` method answers it.
        /// See r[native.threads.members].
        GetRoutinePackage: {
            call(*mut RexxThreadContext_, RexxRoutineObject) -> RexxPackageObject
        },
        /// Answers the package of the method, as the method's own `package` method answers it.
        /// See r[native.threads.members].
        GetMethodPackage: { call(*mut RexxThreadContext_, RexxMethodObject) -> RexxPackageObject },
        /// Answers the address that a `Pointer` or a `Buffer` in the object's `CSELF` variable
        /// holds, or `NULL` where the object has no `CSELF` variable or it holds neither.
        ObjectToCSelf: { aborts call(*mut RexxThreadContext_, RexxObjectPtr) -> POINTER },
        /// Makes a Rexx whole number of the `wholenumber_t` value and answers it.
        WholeNumberToObject: { call(*mut RexxThreadContext_, wholenumber_t) -> RexxObjectPtr },
        /// Makes a Rexx whole number of the `uintptr_t` value and answers it.
        UintptrToObject: { call(*mut RexxThreadContext_, uintptr_t) -> RexxObjectPtr },
        /// Makes a Rexx whole number of the `intptr_t` value and answers it.
        IntptrToObject: { call(*mut RexxThreadContext_, intptr_t) -> RexxObjectPtr },
        /// Converts the descriptor's value, read as its type, to an object as a routine's result
        /// of that type is converted. Answers `NULLOBJECT` where the descriptor is null, its type
        /// is special, optional or unknown, or it holds a null object or `CSTRING`.
        ValueToObject: { call(*mut RexxThreadContext_, *mut ValueDescriptor) -> RexxObjectPtr },
        /// Answers an Array of the given number of items, each the object `ValueToObject` makes of
        /// the descriptor at that position, with an empty slot where it makes none. A null
        /// descriptor pointer with a count other than 0 answers `NULLOBJECT`.
        ValuesToObject: {
            call(*mut RexxThreadContext_, *mut ValueDescriptor, usize) -> RexxArrayObject
        },
        /// Converts the object as an argument of the descriptor's type is converted and stores it
        /// in the descriptor's value, leaving type and flags. Answers 0 (false), clearing any
        /// condition, where it does not convert or the type is special, optional or unknown.
        ObjectToValue: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut ValueDescriptor) -> logical_t
        },
        /// Makes a Rexx whole number of the `stringsize_t` value and answers it.
        StringSizeToObject: { call(*mut RexxThreadContext_, stringsize_t) -> RexxObjectPtr },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a whole number of at most 18 digits that fits a `wholenumber_t`, else 0
        /// (false). Where getting the string value raises a condition, it answers 0 (false) and the
        /// condition stays held, unlike `ObjectToValue`.
        ObjectToWholeNumber: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut wholenumber_t) -> logical_t
        },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a nonnegative whole number of at most 18 digits that fits a `stringsize_t`,
        /// else 0 (false). Where getting the string value raises a condition, it answers 0 (false)
        /// and the condition stays held, unlike `ObjectToValue`.
        ObjectToStringSize: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut stringsize_t) -> logical_t
        },
        /// Makes a Rexx whole number of the `int64_t` value and answers it.
        Int64ToObject: { call(*mut RexxThreadContext_, i64) -> RexxObjectPtr },
        /// Makes a Rexx whole number of the `uint64_t` value and answers it.
        UnsignedInt64ToObject: { call(*mut RexxThreadContext_, u64) -> RexxObjectPtr },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a whole number that fits an `int64_t`, else answers 0 (false). Where getting
        /// the string value raises a condition, it answers 0 (false) and the condition stays held,
        /// unlike `ObjectToValue`.
        ObjectToInt64: { call(*mut RexxThreadContext_, RexxObjectPtr, *mut i64) -> logical_t },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a nonnegative whole number that fits a `uint64_t`, else answers 0 (false).
        /// Where getting the string value raises a condition, it answers 0 (false) and the
        /// condition stays held, unlike `ObjectToValue`.
        ObjectToUnsignedInt64: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut u64) -> logical_t
        },
        /// Makes a Rexx whole number of the `int32_t` value and answers it.
        Int32ToObject: { call(*mut RexxThreadContext_, i32) -> RexxObjectPtr },
        /// Makes a Rexx whole number of the `uint32_t` value and answers it.
        UnsignedInt32ToObject: { call(*mut RexxThreadContext_, u32) -> RexxObjectPtr },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a whole number that fits an `int32_t`, else answers 0 (false). Where getting
        /// the string value raises a condition, it answers 0 (false) and the condition stays held,
        /// unlike `ObjectToValue`.
        ObjectToInt32: { call(*mut RexxThreadContext_, RexxObjectPtr, *mut i32) -> logical_t },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a nonnegative whole number that fits a `uint32_t`, else answers 0 (false).
        /// Where getting the string value raises a condition, it answers 0 (false) and the
        /// condition stays held, unlike `ObjectToValue`.
        ObjectToUnsignedInt32: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut u32) -> logical_t
        },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a nonnegative whole number that fits a `uintptr_t`, else answers 0 (false).
        /// Where getting the string value raises a condition, it answers 0 (false) and the
        /// condition stays held, unlike `ObjectToValue`.
        ObjectToUintptr: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut uintptr_t) -> logical_t
        },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a whole number that fits an `intptr_t`, else answers 0 (false). Where getting
        /// the string value raises a condition, it answers 0 (false) and the condition stays held,
        /// unlike `ObjectToValue`.
        ObjectToIntptr: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut intptr_t) -> logical_t
        },
        /// Stores 1 or 0 through the pointer and answers 1 (true) where the object's string value
        /// is exactly `1` or `0`, else answers 0 (false). Where getting the string value raises a
        /// condition, it answers 0 (false) and the condition stays held, unlike `ObjectToValue`.
        ObjectToLogical: {
            call(*mut RexxThreadContext_, RexxObjectPtr, *mut logical_t) -> logical_t
        },
        /// Answers `.true` for any value but 0, and `.false` for 0.
        LogicalToObject: { call(*mut RexxThreadContext_, logical_t) -> RexxObjectPtr },
        /// Makes a Rexx number of the `double` rounded to 9 significant digits and answers it; a
        /// value that is not a number becomes `nan`, `+infinity` or `-infinity`.
        DoubleToObject: { call(*mut RexxThreadContext_, f64) -> RexxObjectPtr },
        /// Makes a Rexx number of the `double` rounded to the given number of significant digits
        /// and answers it; a value that is not a number becomes `nan`, `+infinity` or
        /// `-infinity`.
        DoubleToObjectWithPrecision: { call(*mut RexxThreadContext_, f64, usize) -> RexxObjectPtr },
        /// Stores the object's value through the pointer and answers 1 (true) where its string
        /// value is a Rexx number or exactly `nan`, `+infinity` or `-infinity`, else answers 0
        /// (false). Where getting the string value raises a condition, it answers 0 (false) and the
        /// condition stays held, unlike `ObjectToValue`.
        ObjectToDouble: { call(*mut RexxThreadContext_, RexxObjectPtr, *mut f64) -> logical_t },
        /// Answers the object's string value as a String, the object itself where it is one, or
        /// `NULLOBJECT` where getting the string value raises a condition.
        ObjectToString: { call(*mut RexxThreadContext_, RexxObjectPtr) -> RexxStringObject },
        /// Answers the object's string value as a NUL-terminated `CSTRING`, the same address for
        /// the same string, or `NULL` where getting the string value raises a condition. The
        /// address stays valid until the call ends, or on an attached thread until it detaches or
        /// releases the object's local reference.
        ObjectToStringValue: { aborts call(*mut RexxThreadContext_, RexxObjectPtr) -> CSTRING },
        /// Copies the string's bytes from the one-based offset into the buffer, at most the
        /// buffer's length, and answers how many it copied: 0 where the offset is 0 or past the
        /// end, the buffer is null or the object is not a string.
        StringGet: {
            call(*mut RexxThreadContext_, RexxStringObject, usize, POINTER, usize) -> usize
        },
        /// Answers the number of bytes in the string, or 0 where the object is not a string.
        StringLength: { call(*mut RexxThreadContext_, RexxStringObject) -> usize },
        /// Answers the address of the string's bytes followed by a NUL, the same address each time
        /// for the same string, or `NULL` where the object is not a string. The address stays valid
        /// until the call ends, or on an attached thread until it detaches or releases the object's
        /// local reference.
        StringData: { aborts call(*mut RexxThreadContext_, RexxStringObject) -> CSTRING },
        /// Makes a String of the given number of bytes copied from the address, NUL bytes
        /// included. Answers `NULLOBJECT` where the address is null and the length is not 0.
        NewString: { call(*mut RexxThreadContext_, CSTRING, usize) -> RexxStringObject },
        /// Makes a String of the bytes before the NUL that ends the C string, or answers
        /// `NULLOBJECT` for a null pointer.
        NewStringFromAsciiz: { call(*mut RexxThreadContext_, CSTRING) -> RexxStringObject },
        /// Answers the string with its ASCII letters in uppercase: a new String, the same string
        /// where nothing changes, or `NULLOBJECT` where the object is not a string.
        StringUpper: { call(*mut RexxThreadContext_, RexxStringObject) -> RexxStringObject },
        /// Answers the string with its ASCII letters in lowercase: a new String, the same string
        /// where nothing changes, or `NULLOBJECT` where the object is not a string.
        StringLower: { call(*mut RexxThreadContext_, RexxStringObject) -> RexxStringObject },
        /// Answers 1 (true) where the object is an instance of String itself, and 0 (false) for
        /// any other object, an instance of a subclass of String included. See
        /// r[native.calls.isstring].
        IsString: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Makes a String of the given length, its bytes zeros, whose value the extension writes
        /// through `BufferStringData` and then sets with `FinishBufferString`.
        NewBufferString: { call(*mut RexxThreadContext_, usize) -> RexxBufferStringObject },
        /// Answers the length the buffer string was made with, or the length a `FinishBufferString`
        /// gave it once one has; the byte length of any other string; or 0 where the object is not
        /// a string.
        BufferStringLength: { call(*mut RexxThreadContext_, RexxBufferStringObject) -> usize },
        /// Answers the address through which the extension writes the buffer string's bytes, or
        /// `NULL` where the object is not a string that `NewBufferString` made. The address stays
        /// valid until the call ends, or on an attached thread until it detaches or releases the
        /// object's local reference.
        BufferStringData: {
            aborts call(*mut RexxThreadContext_, RexxBufferStringObject) -> POINTER
        },
        /// Makes the first given number of bytes written through `BufferStringData`, at most the
        /// string's length, its value, and answers the same string. A later call can only shorten
        /// it. A string that `NewBufferString` did not make is answered unchanged.
        FinishBufferString: {
            call(*mut RexxThreadContext_, RexxBufferStringObject, usize) -> RexxStringObject
        },
        /// Stores the object in the directory under the name, replacing any entry it had there. A
        /// null name is the null string. See r[native.threads.members].
        DirectoryPut: {
            call(*mut RexxThreadContext_, RexxDirectoryObject, RexxObjectPtr, CSTRING)
        },
        /// Answers the object the directory holds under the name, or `NULLOBJECT` where it has no
        /// entry there. A null name is the null string. See r[native.threads.members].
        DirectoryAt: {
            call(*mut RexxThreadContext_, RexxDirectoryObject, CSTRING) -> RexxObjectPtr
        },
        /// Removes the entry under the name from the directory and answers the object it held, or
        /// `NULLOBJECT` where it had none. A null name is the null string. See
        /// r[native.threads.members].
        DirectoryRemove: {
            call(*mut RexxThreadContext_, RexxDirectoryObject, CSTRING) -> RexxObjectPtr
        },
        /// Makes a new, empty `Directory`.
        NewDirectory: { call(*mut RexxThreadContext_) -> RexxDirectoryObject },
        /// Answers 1 (true) where the object is an instance of `Directory` itself, and 0 (false)
        /// for any other object, an instance of a subclass included.
        IsDirectory: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the item at the index of the array, counting from 1, or `NULLOBJECT` where it
        /// holds none there. An index of 0 answers `NULLOBJECT` and holds error 93.907, which the
        /// caller gets when the call returns. See r[native.threads.members].
        ArrayAt: { call(*mut RexxThreadContext_, RexxArrayObject, usize) -> RexxObjectPtr },
        /// Stores the object in the array at the index, counting from 1. An index of 0 stores
        /// nothing and holds error 93.907, which the caller gets when the call returns. See
        /// r[native.threads.members].
        ArrayPut: { call(*mut RexxThreadContext_, RexxArrayObject, RexxObjectPtr, usize) },
        /// Puts the object at the index after the highest one that holds an item and answers that
        /// index, or 0 where the append fails. See r[native.threads.members].
        ArrayAppend: { call(*mut RexxThreadContext_, RexxArrayObject, RexxObjectPtr) -> usize },
        /// Appends a string made of the given number of bytes at the address, as `ArrayAppend`
        /// does, and answers its index. A `NULL` address with a nonzero length appends nothing
        /// and answers 0. See r[native.threads.members].
        ArrayAppendString: {
            call(*mut RexxThreadContext_, RexxArrayObject, CSTRING, usize) -> usize
        },
        /// Answers the number of places the array has, empty ones included. For an object that is
        /// not an array it answers 0 and holds error 97.1.
        ArraySize: { call(*mut RexxThreadContext_, RexxArrayObject) -> usize },
        /// Answers the number of items the array holds, empty places not counted. For an object
        /// that is not an array it answers 0 and holds error 97.1.
        ArrayItems: { call(*mut RexxThreadContext_, RexxArrayObject) -> usize },
        /// Answers the number of dimensions of the array, and 1 for an array that has none yet. For
        /// an object that is not an array it answers 0 and holds error 97.1.
        ArrayDimension: { call(*mut RexxThreadContext_, RexxArrayObject) -> usize },
        /// Makes an array of one dimension with the given size and no items. A size above
        /// 100000000000000000 holds error 93.959, and one that cannot be allocated holds error 5,
        /// each raised in the caller when the call returns; the call then answers `NULLOBJECT`.
        NewArray: { call(*mut RexxThreadContext_, usize) -> RexxArrayObject },
        /// Makes an array that holds the object at index 1, or one empty place where the object
        /// is `NULLOBJECT`.
        ArrayOfOne: { call(*mut RexxThreadContext_, RexxObjectPtr) -> RexxArrayObject },
        /// Makes an array that holds the two objects at indexes 1 and 2, in order. A `NULLOBJECT`
        /// leaves its place empty.
        ArrayOfTwo: {
            call(*mut RexxThreadContext_, RexxObjectPtr, RexxObjectPtr) -> RexxArrayObject
        },
        /// Makes an array that holds the three objects at indexes 1 to 3, in order. A
        /// `NULLOBJECT` leaves its place empty.
        ArrayOfThree: {
            call(
                *mut RexxThreadContext_,
                RexxObjectPtr,
                RexxObjectPtr,
                RexxObjectPtr
            ) -> RexxArrayObject
        },
        /// Makes an array that holds the four objects at indexes 1 to 4, in order. A `NULLOBJECT`
        /// leaves its place empty.
        ArrayOfFour: {
            call(
                *mut RexxThreadContext_,
                RexxObjectPtr,
                RexxObjectPtr,
                RexxObjectPtr,
                RexxObjectPtr
            ) -> RexxArrayObject
        },
        /// Answers 1 (true) where the object is an instance of `Array` itself, and 0 (false) for
        /// any other object, an instance of a subclass included.
        IsArray: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the address of the buffer's bytes, which the extension may read and write
        /// while the buffer lives, or `NULL` where the object is not a buffer.
        BufferData: { aborts call(*mut RexxThreadContext_, RexxBufferObject) -> POINTER },
        /// Answers the number of bytes the buffer holds, or 0 where the object is not a buffer.
        BufferLength: { call(*mut RexxThreadContext_, RexxBufferObject) -> usize },
        /// Makes a `Buffer` that holds the given number of bytes, all of them zero. Where it cannot
        /// allocate them, the process aborts.
        NewBuffer: { call(*mut RexxThreadContext_, usize) -> RexxBufferObject },
        /// Answers 1 (true) where the object is an instance of `Buffer` itself, and 0 (false) for
        /// any other object, an instance of a subclass included.
        IsBuffer: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the address the `Pointer` object holds, or `NULL` for any other object.
        PointerValue: { aborts call(*mut RexxThreadContext_, RexxPointerObject) -> POINTER },
        /// Makes a `Pointer` object that holds the address.
        NewPointer: { call(*mut RexxThreadContext_, POINTER) -> RexxPointerObject },
        /// Answers 1 (true) where the object is an instance of `Pointer` itself, and 0 (false)
        /// for any other object, an instance of a subclass included.
        IsPointer: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the item of the supplier's current entry, or `.nil` where that place is empty.
        /// Past the last entry it answers `NULLOBJECT` and holds error 93.937, which the caller
        /// gets when the call returns.
        SupplierItem: { call(*mut RexxThreadContext_, RexxSupplierObject) -> RexxObjectPtr },
        /// Answers the index of the supplier's current entry, or `.nil` where that place in the
        /// indexes is empty, as it is where the supplier has more items than indexes. Past the last
        /// entry it answers `NULLOBJECT` and holds error 93.937, which the caller gets when the
        /// call returns.
        SupplierIndex: { call(*mut RexxThreadContext_, RexxSupplierObject) -> RexxObjectPtr },
        /// Answers 1 (true) where the supplier is at an entry, and 0 (false) where it has moved
        /// past its last one.
        SupplierAvailable: { call(*mut RexxThreadContext_, RexxSupplierObject) -> logical_t },
        /// Moves the supplier to its next entry. Past the last entry it holds error 93.937, which
        /// the caller gets when the call returns.
        SupplierNext: { call(*mut RexxThreadContext_, RexxSupplierObject) },
        /// Makes a supplier whose entries are the places of the first array, each with the item
        /// of the second array at the same place as its index.
        NewSupplier: {
            call(*mut RexxThreadContext_, RexxArrayObject, RexxArrayObject) -> RexxSupplierObject
        },
        /// Makes a new, empty stem with the name given, or with the null string as its name where
        /// the name is `NULL`.
        NewStem: { call(*mut RexxThreadContext_, CSTRING) -> RexxStemObject },
        /// Stores the object in the stem under the tail, which is used as written and not
        /// upper-cased. A null tail is the null string. See r[native.threads.members].
        SetStemElement: { call(*mut RexxThreadContext_, RexxStemObject, CSTRING, RexxObjectPtr) },
        /// Answers the object the stem holds under the tail, used as written, or `NULLOBJECT` where
        /// it holds none there, even where the stem has a default. A null tail is the null string.
        /// See r[native.threads.members].
        GetStemElement: { call(*mut RexxThreadContext_, RexxStemObject, CSTRING) -> RexxObjectPtr },
        /// Removes the object the stem holds under the tail, used as written. A null tail is the
        /// null string. See r[native.threads.members].
        DropStemElement: { call(*mut RexxThreadContext_, RexxStemObject, CSTRING) },
        /// Stores the object in the stem under the tail that the index spells as a decimal whole
        /// number. See r[native.threads.members].
        SetStemArrayElement: {
            call(*mut RexxThreadContext_, RexxStemObject, usize, RexxObjectPtr)
        },
        /// Answers the object the stem holds under the tail that the index spells as a decimal
        /// whole number, or `NULLOBJECT` where it holds none there.
        /// See r[native.threads.members].
        GetStemArrayElement: {
            call(*mut RexxThreadContext_, RexxStemObject, usize) -> RexxObjectPtr
        },
        /// Removes the object the stem holds under the tail that the index spells as a decimal
        /// whole number. See r[native.threads.members].
        DropStemArrayElement: { call(*mut RexxThreadContext_, RexxStemObject, usize) },
        /// Answers a new `Directory` with an entry for each tail of the stem that holds an
        /// object, the tail as its index. The default is not in it.
        /// See r[native.threads.members].
        GetAllStemElements: {
            call(*mut RexxThreadContext_, RexxStemObject) -> RexxDirectoryObject
        },
        /// Answers the stem's default value, or the stem's name where it has no default.
        /// See r[native.threads.members].
        GetStemValue: { call(*mut RexxThreadContext_, RexxStemObject) -> RexxObjectPtr },
        /// Answers 1 (true) where the object is an instance of `Stem` itself, and 0 (false) for
        /// any other object, an instance of a subclass included.
        IsStem: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
        /// substitutions, in the caller once the call returns, replacing any condition the call
        /// holds. The call's result is not delivered. A number that names no error raises 98.941
        /// instead. See r[native.calls.raise].
        RaiseException0: { call(*mut RexxThreadContext_, usize) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
        /// its one substitution, in the caller once the call returns, replacing any condition the
        /// call holds. The call's result is not delivered. A number that names no error raises
        /// 98.941 instead. See r[native.calls.raise].
        RaiseException1: { call(*mut RexxThreadContext_, usize, RexxObjectPtr) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
        /// as its substitutions, in the caller once the call returns, replacing any condition the
        /// call holds. The call's result is not delivered. A number that names no error raises
        /// 98.941 instead. See r[native.calls.raise].
        RaiseException2: { call(*mut RexxThreadContext_, usize, RexxObjectPtr, RexxObjectPtr) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the items of the
        /// array as its substitutions, in the caller once the call returns, replacing any condition
        /// the call holds. The call's result is not delivered. A number that names no error raises
        /// 98.941 instead. See r[native.calls.raise].
        RaiseException: { call(*mut RexxThreadContext_, usize, RexxArrayObject) },
        /// Raises the condition the name gives, in any case, with the description, additional
        /// object and result, at the calling clause once the call has delivered its result. A
        /// `SYNTAX` name raises error 93.984 instead (r[native.calls.condition.syntax]), and a
        /// description, additional object or result handle the call does not hold raises 93.911.
        /// See r[native.calls.condition].
        RaiseCondition: {
            call(*mut RexxThreadContext_, CSTRING, RexxStringObject, RexxObjectPtr, RexxObjectPtr)
        },
        /// Answers 1 (true) where the call holds a condition, such as one a message it sent
        /// raised, and 0 (false) otherwise. See r[native.calls.send].
        CheckCondition: { call(*mut RexxThreadContext_) -> logical_t },
        /// Answers the condition object, a `Directory`, of the condition the call holds, or
        /// `NULLOBJECT` where it holds none. See r[native.calls.send].
        GetConditionInfo: { call(*mut RexxThreadContext_) -> RexxDirectoryObject },
        /// Fills the `RexxCondition` record from the condition object's entries, giving the
        /// description only where `IsString` counts it a string and the additional object only
        /// where it is exactly an `Array`. Its `code` is the error's major number times 1000 plus
        /// its minor number, and for `SYNTAX` its `rc` is the major number. See
        /// r[native.calls.deviation.173].
        DecodeConditionInfo: {
            call(*mut RexxThreadContext_, RexxDirectoryObject, *mut RexxCondition)
        },
        /// Discards the condition the call holds, so that it is not raised in the caller when the
        /// call returns. See r[native.calls.send.cleared].
        ClearCondition: { call(*mut RexxThreadContext_) },
        /// The `.nil` object.
        RexxNil: { value RexxObjectPtr = std::ptr::null_mut() },
        /// The `.true` object, the string `1`.
        RexxTrue: { value RexxObjectPtr = std::ptr::null_mut() },
        /// The `.false` object, the string `0`.
        RexxFalse: { value RexxObjectPtr = std::ptr::null_mut() },
        /// The null string, the string of length 0.
        RexxNullString: { value RexxStringObject = std::ptr::null_mut() },
        /// Answers the address the object's `CSELF` variable holds, a `Pointer`'s value or a
        /// `Buffer`'s data, looking in the variables of the scope class and then of the scopes
        /// after it in the object's class order, mixins included, and stopping at the first that
        /// has a `CSELF` variable. Answers `NULL` where none has one, or the one found holds
        /// neither.
        ObjectToCSelfScoped: {
            aborts call(*mut RexxThreadContext_, RexxObjectPtr, RexxObjectPtr) -> POINTER
        },
        /// Writes the error report of the `SYNTAX` condition the call holds to the trace output
        /// and answers the error's major number. Answers 0 where the call holds no condition or
        /// one other than `SYNTAX`.
        // `Error_Interpretation/1000`, where
        // `Error_Interpretation` is 49000.
        DisplayCondition: { call(*mut RexxThreadContext_) -> wholenumber_t, failing 49 },
        /// Answers the address of the `MutableBuffer`'s bytes, writable up to its capacity, or
        /// `NULL` where the object is no `MutableBuffer`.
        MutableBufferData: {
            aborts call(*mut RexxThreadContext_, RexxMutableBufferObject) -> POINTER
        },
        /// Answers the length of the `MutableBuffer`'s data, or 0 where the object is no
        /// `MutableBuffer`.
        MutableBufferLength: { call(*mut RexxThreadContext_, RexxMutableBufferObject) -> usize },
        /// Sets the length of the `MutableBuffer`'s data, capped at its capacity, and answers the
        /// length set, or 0 where the object is no `MutableBuffer`. Where the length grows, the new
        /// bytes are set to NUL, including any that were written through `MutableBufferData` first.
        SetMutableBufferLength: {
            call(*mut RexxThreadContext_, RexxMutableBufferObject, usize) -> usize
        },
        /// Makes an empty `MutableBuffer` whose capacity is the size given and answers it. Where
        /// that room cannot be reserved it answers a buffer of capacity 0, with no condition, so
        /// check `MutableBufferCapacity` before writing.
        NewMutableBuffer: { call(*mut RexxThreadContext_, usize) -> RexxMutableBufferObject },
        /// Answers 1 (true) where the object is an instance of `MutableBuffer` itself, not of a
        /// subclass, and 0 (false) otherwise.
        IsMutableBuffer: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Answers the capacity of the `MutableBuffer`, the bytes it can hold without growing, or
        /// 0 where the object is no `MutableBuffer`.
        MutableBufferCapacity: { call(*mut RexxThreadContext_, RexxMutableBufferObject) -> usize },
        /// Grows the `MutableBuffer`'s capacity to hold at least the size given, leaving it as it
        /// is where it is already that large, and answers the address of its bytes afterwards, or
        /// `NULL` where the object is no `MutableBuffer`. Where the room cannot be reserved the
        /// capacity stays as it was and the address is still answered, so check
        /// `MutableBufferCapacity` before writing.
        SetMutableBufferCapacity: {
            aborts call(*mut RexxThreadContext_, RexxMutableBufferObject, usize) -> POINTER
        },
        /// Answers the name of the variable the `VariableReference` stands for.
        VariableReferenceName: {
            call(*mut RexxThreadContext_, RexxVariableReferenceObject) -> RexxStringObject
        },
        /// Answers the value of the variable the `VariableReference` stands for.
        VariableReferenceValue: {
            call(*mut RexxThreadContext_, RexxVariableReferenceObject) -> RexxObjectPtr
        },
        /// Assigns the object to the variable the `VariableReference` stands for.
        SetVariableReferenceValue: {
            call(*mut RexxThreadContext_, RexxVariableReferenceObject, RexxObjectPtr)
        },
        /// Answers 1 (true) where the object is an instance of `VariableReference` itself, not of
        /// a subclass, and 0 (false) otherwise.
        IsVariableReference: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Stores the object in the `StringTable` under the index the string gives, replacing any
        /// item there. A null name is the null string. See r[native.threads.members].
        StringTablePut: {
            call(*mut RexxThreadContext_, RexxStringTableObject, RexxObjectPtr, CSTRING)
        },
        /// Answers the item the `StringTable` holds under the index the string gives, or
        /// `NULLOBJECT` where it holds none. A null name is the null string. See
        /// r[native.threads.members].
        StringTableAt: {
            call(*mut RexxThreadContext_, RexxStringTableObject, CSTRING) -> RexxObjectPtr
        },
        /// Removes the entry under the index the string gives from the `StringTable` and answers
        /// its item, or `NULLOBJECT` where there is none. A null name is the null string. See
        /// r[native.threads.members].
        StringTableRemove: {
            call(*mut RexxThreadContext_, RexxStringTableObject, CSTRING) -> RexxObjectPtr
        },
        /// Makes an empty `StringTable` and answers it.
        NewStringTable: { call(*mut RexxThreadContext_) -> RexxStringTableObject },
        /// Answers 1 (true) where the object is an instance of `StringTable` itself, not of a
        /// subclass, and 0 (false) otherwise.
        IsStringTable: { call(*mut RexxThreadContext_, RexxObjectPtr) -> logical_t },
        /// Sends the message named by the string, in any case, to the object with the items of the
        /// array as its arguments, an empty slot omitted, starting the method search at the scope
        /// class as `~name:scope` does, and answers its result, or `NULLOBJECT` where there is none
        /// or a condition was raised or thrown. A null name, or an argument array that is null or
        /// not an `Array`, sends nothing and answers `NULLOBJECT`. See r[native.calls.send] and
        /// r[native.calls.send.thrown].
        SendMessageScoped: {
            call(
                *mut RexxThreadContext_,
                RexxObjectPtr,
                CSTRING,
                RexxClassObject,
                RexxArrayObject
            ) -> RexxObjectPtr
        },
        /// Answers the interpreter instance the thread context belongs to, the same for every
        /// activity of that interpreter. See r[native.threads.instance].
        GetInterpreterInstance: { aborts call(*mut RexxThreadContext_) -> *mut RexxInstance_ },
        /// Raises the condition the condition object, a `Directory`, describes, at the calling
        /// clause once the call returns, keeping the object's other entries in the condition object
        /// it gets. A null handle or one the call does not hold raises 93.911, an object that is
        /// not exactly a `Directory` raises 93.948, and one that describes no condition raises
        /// 93.983. See r[native.calls.condition-object] and
        /// r[native.calls.condition-object.checks].
        RaiseConditionObject: { call(*mut RexxThreadContext_, RexxDirectoryObject) },
        /// Throws the condition the condition object, a `Directory`, describes, as `Throw` does,
        /// but returns: the routine goes on and the condition is thrown when it returns. An object
        /// that fails the checks of `RaiseConditionObject` raises that error, not thrown. Available
        /// from `THREAD_INTERFACE_VERSION_5_3_0`. See r[native.calls.throw-object].
        ThrowObject: { unwinds call(*mut RexxThreadContext_, RexxDirectoryObject) },
    }
}

interface! {
    /// The functions of a native method's context, which a `RexxMethodContext` reaches
    /// through its `functions` field and its C++ methods. See r[native.calls.method].
    MethodContextInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `METHOD_INTERFACE_VERSION`.
        interfaceVersion: { value wholenumber_t = METHOD_INTERFACE_VERSION },
        /// Answers the method's arguments as an `Array`, an omitted argument an empty slot. Every
        /// call answers the same array.
        GetArguments: { call(*mut RexxMethodContext_) -> RexxArrayObject },
        /// Answers the method's argument at the index, counting from 1, or `NULLOBJECT` where
        /// that argument was omitted or the index is 0 or past the last argument.
        GetArgument: { call(*mut RexxMethodContext_, usize) -> RexxObjectPtr },
        /// Answers the name of the message that ran the method, as a `CSTRING` that stays valid
        /// at least until the method returns. See r[native.calls.method].
        GetMessageName: { aborts call(*mut RexxMethodContext_) -> CSTRING },
        /// Answers the `Method` object that is running.
        GetMethod: { call(*mut RexxMethodContext_) -> RexxMethodObject },
        /// Answers the method's receiver, the object the message was sent to. See
        /// r[native.calls.method].
        GetSelf: { call(*mut RexxMethodContext_) -> RexxObjectPtr },
        /// Answers the class the method sees as its superclass: the scope that follows the
        /// method's own in the receiver's method search, or `.nil` where none follows.
        GetSuper: { call(*mut RexxMethodContext_) -> RexxClassObject },
        /// Answers the method's scope, the class whose definition holds the method. See
        /// r[native.calls.method].
        GetScope: { call(*mut RexxMethodContext_) -> RexxObjectPtr },
        /// Assigns the value to the object variable the name gives, in any case, in the method's
        /// scope. A `NULLOBJECT` value, or a handle the call does not hold, drops the variable. On
        /// a stem name, a value that is not a stem makes a new stem with that value as its default,
        /// and `NULLOBJECT` leaves an empty stem. A compound name, or one that starts with a digit
        /// or a period, is ignored. See r[native.calls.method].
        SetObjectVariable: { call(*mut RexxMethodContext_, CSTRING, RexxObjectPtr) },
        /// Answers the value of the object variable the name gives, in any case, in the method's
        /// scope, or `NULLOBJECT` where it has none. A stem name always answers a stem, made and
        /// assigned on the first read. A compound name, or one that starts with a digit or a
        /// period, is ignored and answers `NULLOBJECT`. See r[native.calls.method].
        GetObjectVariable: { call(*mut RexxMethodContext_, CSTRING) -> RexxObjectPtr },
        /// Drops the object variable the name gives, in any case, in the method's scope. A stem
        /// variable is left holding a new empty stem. A compound name, or one that starts with a
        /// digit or a period, is ignored.
        DropObjectVariable: { call(*mut RexxMethodContext_, CSTRING) },
        /// Sends a message and answers its result, or `NULLOBJECT` where there is none. A null
        /// object, name or argument array stands for the method's own receiver, message name or
        /// arguments, and a class as the scope selects the method as `~name:class` does.
        ForwardMessage: {
            call(
                *mut RexxMethodContext_,
                RexxObjectPtr,
                CSTRING,
                RexxClassObject,
                RexxArrayObject
            ) -> RexxObjectPtr
        },
        /// Reserves the receiver's guard lock for the method's scope, as `GUARD ON` does, waiting
        /// while another thread holds it. Does nothing where the method holds it already.
        SetGuardOn: { call(*mut RexxMethodContext_) },
        /// Releases the receiver's guard lock for the method's scope, as `GUARD OFF` does. Does
        /// nothing where the method does not hold it.
        SetGuardOff: { call(*mut RexxMethodContext_) },
        /// Answers the class the name, in any case, names in the package that defines the
        /// method's scope, or `NULLOBJECT` where it names no class.
        FindContextClass: { call(*mut RexxMethodContext_, CSTRING) -> RexxClassObject },
        /// Answers the C pointer the receiver keeps in its `CSELF` object variable, looked up
        /// from the method's scope upward: a `Pointer`'s value or a `Buffer`'s data. Answers
        /// `NULL` where there is none.
        GetCSelf: { aborts call(*mut RexxMethodContext_) -> POINTER },
        /// Allocates a block of the given number of bytes that the receiver keeps until it is
        /// freed, and answers its address.
        AllocateObjectMemory: { aborts call(*mut RexxMethodContext_, usize) -> POINTER },
        /// Frees a block that `AllocateObjectMemory` or `ReallocateObjectMemory` answered for the
        /// receiver. An address the receiver did not allocate is ignored.
        FreeObjectMemory: { call(*mut RexxMethodContext_, POINTER) },
        /// Resizes a block the receiver allocated: answers the same address where the size is not
        /// larger, else a new block holding the old bytes, the old one freed. Answers `NULL` for
        /// an address the receiver did not allocate.
        ReallocateObjectMemory: { aborts call(*mut RexxMethodContext_, POINTER, usize) -> POINTER },
        /// Answers a `VariableReference` to the object variable the name gives, in any case, in the
        /// method's scope, or `NULLOBJECT` where the name is no simple or stem variable name.
        GetObjectVariableReference: {
            call(*mut RexxMethodContext_, CSTRING) -> RexxVariableReferenceObject
        },
        /// Waits until the object variable the name gives is assigned, then holds the receiver's
        /// guard lock and answers the variable's value, or `NULLOBJECT` where it has none. A name
        /// that is no simple or stem name answers `NULLOBJECT` at once.
        SetGuardOnWhenUpdated: { call(*mut RexxMethodContext_, CSTRING) -> RexxObjectPtr },
        /// Releases the receiver's guard lock, waits until the object variable the name gives is
        /// assigned, and answers its value, or `NULLOBJECT` where it has none. A name that is no
        /// simple or stem name answers `NULLOBJECT` at once.
        SetGuardOffWhenUpdated: { call(*mut RexxMethodContext_, CSTRING) -> RexxObjectPtr },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
        /// substitutions, as `RaiseException0` does, but the call does not return: the method's
        /// code after it does not run. Only the thread that runs the call may call it: from another
        /// thread it does nothing and returns, and the call raises 98.983 once it returns. See
        /// r[native.threads.context.deviation.19].
        ThrowException0: { unwinds call(*mut RexxMethodContext_, usize) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
        /// its one substitution, as `RaiseException1` does, but the call does not return: the
        /// method's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException1: { unwinds call(*mut RexxMethodContext_, usize, RexxObjectPtr) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
        /// as its substitutions, as `RaiseException2` does, but the call does not return: the
        /// method's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException2: {
            unwinds call(*mut RexxMethodContext_, usize, RexxObjectPtr, RexxObjectPtr)
        },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
        /// items as its substitutions, as `RaiseException` does, but the call does not return: the
        /// method's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException: { unwinds call(*mut RexxMethodContext_, usize, RexxArrayObject) },
        /// Raises the condition the name gives, with the description, additional object and result
        /// where given, as `RaiseCondition` does, but the call does not return. The result, where
        /// given, is what the method answers; where none is given it answers nothing. A `SYNTAX`
        /// name raises error 93.984 instead. See r[native.calls.condition.syntax]. Only the thread
        /// that runs the call may call it: from another thread it does nothing and returns, and the
        /// call raises 98.983 once it returns. See r[native.threads.context.deviation.19].
        ThrowCondition: {
            unwinds call(
                *mut RexxMethodContext_,
                CSTRING,
                RexxStringObject,
                RexxObjectPtr,
                RexxObjectPtr
            )
        },
        /// Throws the condition the name gives, with the RC, description and additional object
        /// where given, at the clause that sent the message, and does not return. Available from
        /// `METHOD_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
        /// r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
        /// call may call it: from another thread it does nothing and returns, and the call raises
        /// 98.983 once it returns. See r[native.threads.context.deviation.19].
        Throw: {
            unwinds call(
                *mut RexxMethodContext_,
                CSTRING,
                RexxObjectPtr,
                RexxStringObject,
                RexxObjectPtr
            )
        },
    }
}

interface! {
    /// The functions of a native routine's context, which a `RexxCallContext` reaches
    /// through its `functions` field and its C++ methods.
    CallContextInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `CALL_INTERFACE_VERSION`.
        interfaceVersion: { value wholenumber_t = CALL_INTERFACE_VERSION },
        /// Answers the routine's arguments as an `Array`, an omitted argument an empty slot.
        /// Every call answers the same array. See r[native.calls.arglist].
        GetArguments: { call(*mut RexxCallContext_) -> RexxArrayObject },
        /// Answers the routine's argument at the index, counting from 1, or `NULLOBJECT` where
        /// that argument was omitted or the index is 0 or past the last argument.
        GetArgument: { call(*mut RexxCallContext_, usize) -> RexxObjectPtr },
        /// Answers the name the routine was called by, as the call wrote it, as a `CSTRING` that
        /// stays valid at least until the routine returns. See r[native.calls.name].
        GetRoutineName: { aborts call(*mut RexxCallContext_) -> CSTRING },
        /// Answers the `Routine` object that is running.
        GetRoutine: { call(*mut RexxCallContext_) -> RexxRoutineObject },
        /// Assigns the value to the caller's variable the name gives, in any case, a stem or
        /// compound name included. A `NULLOBJECT` value assigns nothing. In a routine that no Rexx
        /// code called, such as one `CallRoutine` runs, it does nothing. See
        /// r[native.calls.variables].
        SetContextVariable: { call(*mut RexxCallContext_, CSTRING, RexxObjectPtr) },
        /// Answers the value of the caller's variable the name gives, in any case, a compound name
        /// included, or `NULLOBJECT` where it has none. A symbol that starts with a digit, a
        /// number, one whose `E` lacks digits, such as `.5E`, and a single period answer themselves
        /// as a String. An environment symbol such as `.nil`, and a name that is no symbol, answer
        /// `NULLOBJECT`. In a routine that no Rexx code called, such as one `CallRoutine` runs, it
        /// answers `NULLOBJECT`. See r[native.calls.variables] and
        /// r[native.calls.variables.symbols].
        GetContextVariable: { call(*mut RexxCallContext_, CSTRING) -> RexxObjectPtr },
        /// Drops the caller's variable the name gives, in any case, a stem or compound name
        /// included. In a routine that no Rexx code called, such as one `CallRoutine` runs, it does
        /// nothing. See r[native.calls.variables].
        DropContextVariable: { call(*mut RexxCallContext_, CSTRING) },
        /// Answers a `Directory` of the caller's variables and their values. In a routine that no
        /// Rexx code called, such as one `CallRoutine` runs, the Directory is empty.
        GetAllContextVariables: { call(*mut RexxCallContext_) -> RexxDirectoryObject },
        /// Answers the object where it is a `Stem`, and otherwise the caller's stem variable that
        /// the object's string value names, in any case, with or without its final period.
        /// Answers `NULLOBJECT` where that value is no stem name.
        ResolveStemVariable: { call(*mut RexxCallContext_, RexxObjectPtr) -> RexxStemObject },
        /// Raises `SYNTAX` error 40.1 naming the routine, which the caller gets once the routine
        /// returns. The routine goes on running. See r[native.calls.raise].
        InvalidRoutine: { call(*mut RexxCallContext_) },
        /// Answers the caller's `NUMERIC DIGITS` setting. See r[native.calls.numeric].
        GetContextDigits: { call(*mut RexxCallContext_) -> stringsize_t },
        /// Answers the caller's `NUMERIC FUZZ` setting. See r[native.calls.numeric].
        GetContextFuzz: { call(*mut RexxCallContext_) -> stringsize_t },
        /// Answers 1 (true) where the caller's `NUMERIC FORM` is `ENGINEERING` and 0 (false)
        /// where it is `SCIENTIFIC`. See r[native.calls.numeric].
        GetContextForm: { call(*mut RexxCallContext_) -> logical_t },
        /// Answers the caller's `RexxContext` object, the one `.context` gives in the calling
        /// Rexx code.
        GetCallerContext: { call(*mut RexxCallContext_) -> RexxObjectPtr },
        /// Answers the class that a period followed by the name, in any case, gives in the
        /// calling Rexx code, or `NULLOBJECT` where that is no class.
        FindContextClass: { call(*mut RexxCallContext_, CSTRING) -> RexxClassObject },
        /// Answers a `VariableReference` to the caller's variable the name gives, in any case, or
        /// `NULLOBJECT` where the name is no simple or stem variable name. In a routine that no
        /// Rexx code called, such as one `CallRoutine` runs, it answers `NULLOBJECT`.
        GetContextVariableReference: {
            call(*mut RexxCallContext_, CSTRING) -> RexxVariableReferenceObject
        },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
        /// substitutions, as `RaiseException0` does, but the call does not return: the routine's
        /// code after it does not run. Only the thread that runs the call may call it: from another
        /// thread it does nothing and returns, and the call raises 98.983 once it returns. See
        /// r[native.threads.context.deviation.19].
        ThrowException0: { unwinds call(*mut RexxCallContext_, usize) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
        /// its one substitution, as `RaiseException1` does, but the call does not return: the
        /// routine's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException1: { unwinds call(*mut RexxCallContext_, usize, RexxObjectPtr) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
        /// as its substitutions, as `RaiseException2` does, but the call does not return: the
        /// routine's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException2: {
            unwinds call(*mut RexxCallContext_, usize, RexxObjectPtr, RexxObjectPtr)
        },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
        /// items as its substitutions, as `RaiseException` does, but the call does not return: the
        /// routine's code after it does not run. Only the thread that runs the call may call it:
        /// from another thread it does nothing and returns, and the call raises 98.983 once it
        /// returns. See r[native.threads.context.deviation.19].
        ThrowException: { unwinds call(*mut RexxCallContext_, usize, RexxArrayObject) },
        /// Raises the condition the name gives, with the description, additional object and result
        /// where given, as `RaiseCondition` does, but the call does not return. The result, where
        /// given, is what the routine answers; where none is given, a function call raises error
        /// 44.1. A `SYNTAX` name raises error 93.984 instead. See r[native.calls.condition.syntax].
        /// Only the thread that runs the call may call it: from another thread it does nothing and
        /// returns, and the call raises 98.983 once it returns. See
        /// r[native.threads.context.deviation.19].
        ThrowCondition: {
            unwinds call(
                *mut RexxCallContext_,
                CSTRING,
                RexxStringObject,
                RexxObjectPtr,
                RexxObjectPtr
            )
        },
        /// Throws the condition the name gives, with the RC, description and additional object
        /// where given, at the clause that called the routine, and does not return. Available from
        /// `CALL_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
        /// r[native.calls.throw] and r[native.calls.throw.arguments]. Only the thread that runs the
        /// call may call it: from another thread it does nothing and returns, and the call raises
        /// 98.983 once it returns. See r[native.threads.context.deviation.19].
        Throw: {
            unwinds call(
                *mut RexxCallContext_,
                CSTRING,
                RexxObjectPtr,
                RexxStringObject,
                RexxObjectPtr
            )
        },
    }
}

interface! {
    /// The functions of the context a system exit or a command handler receives, which a
    /// `RexxExitContext` reaches through its `functions` field and its C++ methods. For a
    /// command handler, see r[native.handlers.context].
    ExitContextInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `EXIT_INTERFACE_VERSION`.
        interfaceVersion: { value wholenumber_t = EXIT_INTERFACE_VERSION },
        /// Assigns the value to the variable the name gives, in any case, of the Rexx code the
        /// handler was called for, a stem or compound name included. A `NULLOBJECT` value assigns
        /// nothing. See r[native.handlers.context].
        SetContextVariable: { call(*mut RexxExitContext_, CSTRING, RexxObjectPtr) },
        /// Answers the value of the variable the name gives, in any case, of the Rexx code the
        /// handler was called for, a compound name included, or `NULLOBJECT` where it has none. A
        /// symbol that starts with a digit, a number, one whose `E` lacks digits, such as `.5E`,
        /// and a single period answer themselves as a String. An environment symbol such as `.nil`,
        /// and a name that is no symbol, answer `NULLOBJECT`. See r[native.handlers.context] and
        /// r[native.calls.variables.symbols].
        GetContextVariable: { call(*mut RexxExitContext_, CSTRING) -> RexxObjectPtr },
        /// Drops the variable the name gives, in any case, of the Rexx code the handler was called
        /// for, a stem or compound name included. See r[native.handlers.context].
        DropContextVariable: { call(*mut RexxExitContext_, CSTRING) },
        /// Answers a `Directory` of the variables of the Rexx code the handler was called for and
        /// their values.
        GetAllContextVariables: { call(*mut RexxExitContext_) -> RexxDirectoryObject },
        /// Answers the `RexxContext` object of the Rexx code the handler was called for, the one
        /// `.context` gives there.
        GetCallerContext: { call(*mut RexxExitContext_) -> RexxObjectPtr },
        /// Answers a `VariableReference` to the variable the name gives, in any case, of the Rexx
        /// code the handler was called for, or `NULLOBJECT` where the name is no simple or stem
        /// variable name.
        GetContextVariableReference: {
            call(*mut RexxExitContext_, CSTRING) -> RexxVariableReferenceObject
        },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with no
        /// substitutions, and leaves the handler at once: the call does not return. Only the thread
        /// that runs the call may call it.
        ThrowException0: { unwinds call(*mut RexxExitContext_, usize) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the object as
        /// its one substitution, and leaves the handler at once: the call does not return. Only the
        /// thread that runs the call may call it.
        ThrowException1: { unwinds call(*mut RexxExitContext_, usize, RexxObjectPtr) },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the two objects
        /// as its substitutions, and leaves the handler at once: the call does not return. Only the
        /// thread that runs the call may call it.
        ThrowException2: {
            unwinds call(*mut RexxExitContext_, usize, RexxObjectPtr, RexxObjectPtr)
        },
        /// Raises the `SYNTAX` error the number gives (major * 1000 + minor), with the array's
        /// items as its substitutions, and leaves the handler at once: the call does not return.
        /// Only the thread that runs the call may call it.
        ThrowException: { unwinds call(*mut RexxExitContext_, usize, RexxArrayObject) },
        /// Raises the condition the name gives, with the description, additional object and result
        /// where given, and leaves the handler at once: the call does not return. From a command
        /// handler, RC is then set as for a handler that answers `NULLOBJECT`. A `SYNTAX` name
        /// raises error 93.984 instead. Only the thread that runs the call may call it.
        ThrowCondition: {
            unwinds call(
                *mut RexxExitContext_,
                CSTRING,
                RexxStringObject,
                RexxObjectPtr,
                RexxObjectPtr
            )
        },
        /// Throws the condition the name gives, with the RC, description and additional object
        /// where given, at the clause that issued the command or that the exit was called for, and
        /// does not return. From a command handler it leaves RC unset. Available from
        /// `EXIT_INTERFACE_VERSION_5_3_0`, so check `interfaceVersion` first. See
        /// r[native.calls.throw.handler] and r[native.calls.throw.exit]. Only the thread that runs
        /// the call may call it.
        Throw: {
            unwinds call(
                *mut RexxExitContext_,
                CSTRING,
                RexxObjectPtr,
                RexxStringObject,
                RexxObjectPtr
            )
        },
    }
}

interface! {
    /// The functions a command handler uses to read and write a command's redirected input
    /// and output, which a `RexxIORedirectorContext` reaches through its `functions` field and
    /// its C++ methods. Only a handler of type `REDIRECTING_COMMAND_ENVIRONMENT` gets this
    /// context. The input is gathered before the handler is called, and the lines it writes
    /// reach their targets only when it returns.
    IORedirectorInterface, populated {
        /// Holds the version of this table that the interpreter provides,
        /// `REDIRECT_INTERFACE_VERSION`.
        interfaceVersion: { value wholenumber_t = REDIRECT_INTERFACE_VERSION },
        /// Stores the address and length of the command's next input line through the two
        /// pointers, or `NULL` and 0 past the last line or where input is not redirected. The
        /// line is NUL-terminated and stays valid until the handler returns.
        ReadInput: { call(*mut RexxIORedirectorContext_, *mut CSTRING, *mut usize) },
        /// Stores the address and length of one buffer holding every input line not yet read, each
        /// ended by a line feed, or `NULL` and 0 where input is not redirected. Every call answers
        /// the same NUL-terminated buffer, valid until the handler returns. It marks every line
        /// read, so a later `ReadInput` reads nothing.
        ReadInputBuffer: { call(*mut RexxIORedirectorContext_, *mut CSTRING, *mut usize) },
        /// Writes the bytes at the address, of the given length, as one line of the command's
        /// output, whatever they hold. Does nothing where output is not redirected.
        WriteOutput: { call(*mut RexxIORedirectorContext_, CSTRING, usize) },
        /// Writes the bytes at the address, of the given length, as one line of the command's
        /// error stream, among the output lines where both share a target. Does nothing where
        /// error is not redirected.
        WriteError: { call(*mut RexxIORedirectorContext_, CSTRING, usize) },
        /// Writes the bytes to the command's output, ending a line at each line feed or carriage
        /// return and line feed, even one split across two calls. A partial last line is continued
        /// by the next `WriteOutputBuffer`, or ended as a line of its own by a `WriteOutput` or the
        /// handler's return, when a lone carriage return left at its end is dropped. Does nothing
        /// where output is not redirected.
        WriteOutputBuffer: { call(*mut RexxIORedirectorContext_, CSTRING, usize) },
        /// Writes the bytes to the command's error stream, split into lines as `WriteOutputBuffer`
        /// splits them, a `WriteError` taking the place of `WriteOutput`, and among the output
        /// lines where both share a target. Does nothing where error is not redirected.
        WriteErrorBuffer: { call(*mut RexxIORedirectorContext_, CSTRING, usize) },
        /// Answers 1 (true) where the command's input is redirected, so the read members read it,
        /// else 0 (false).
        IsInputRedirected: { call(*mut RexxIORedirectorContext_) -> logical_t },
        /// Answers 1 (true) where the command's output is redirected, so the output members write
        /// to it, else 0 (false).
        IsOutputRedirected: { call(*mut RexxIORedirectorContext_) -> logical_t },
        /// Answers 1 (true) where the command's error stream is redirected, to its own target or
        /// to the output's, else 0 (false).
        IsErrorRedirected: { call(*mut RexxIORedirectorContext_) -> logical_t },
        /// Answers 1 (true) where the command's output and error streams are redirected to one
        /// target, so error lines go among the output lines in the order written, else 0 (false).
        AreOutputAndErrorSameTarget: { call(*mut RexxIORedirectorContext_) -> logical_t },
        /// Answers 1 (true) where the command was issued under an `ADDRESS ... WITH` redirection,
        /// else 0 (false). Without one, the read members read nothing and the writes are dropped.
        IsRedirectionRequested: { call(*mut RexxIORedirectorContext_) -> logical_t },
    }
}

/// A C++ method of a context struct that calls one member of an interface
/// table under a name or a spelling the member does not give it.
///
/// The parameters are those after the context; each is spelled from Rust type
/// tokens as a table member's are. The spec states no overload set yet (#649):
/// the names, overloads and targets below are the interface's as extensions
/// call it, with meaning from the rexxapi book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CxxMethod {
    /// The method's name.
    pub name: &'static str,
    /// The table member it calls.
    pub target: &'static str,
    /// Its parameters after the context, `None` for the target's own.
    pub parameters: Option<&'static [&'static str]>,
    /// Its result, `None` for the target's own.
    pub returns: Option<&'static str>,
}

/// A [`CxxMethod`] with the target's parameters and result.
const fn alias(name: &'static str, target: &'static str) -> CxxMethod {
    CxxMethod {
        name,
        target,
        parameters: None,
        returns: None,
    }
}

/// A [`CxxMethod`] with its own parameters and the target's result.
const fn respelled(
    name: &'static str,
    target: &'static str,
    parameters: &'static [&'static str],
) -> CxxMethod {
    CxxMethod {
        name,
        target,
        parameters: Some(parameters),
        returns: None,
    }
}

/// The thread context's convenience methods: short names for conversions,
/// string and array constructors, each overloaded by its parameters. Every
/// context that forwards to the thread context has them too.
pub const THREAD_ALIASES: &[CxxMethod] = &[
    alias("ObjectToCSelf", "ObjectToCSelfScoped"),
    alias("WholeNumber", "WholeNumberToObject"),
    alias("Uintptr", "UintptrToObject"),
    alias("Intptr", "IntptrToObject"),
    respelled("StringSize", "StringSizeToObject", &["usize"]),
    alias("WholeNumber", "ObjectToWholeNumber"),
    respelled(
        "StringSize",
        "ObjectToStringSize",
        &["RexxObjectPtr", "*mut usize"],
    ),
    alias("Int64", "Int64ToObject"),
    alias("UnsignedInt64", "UnsignedInt64ToObject"),
    alias("Int64", "ObjectToInt64"),
    alias("UnsignedInt64", "ObjectToUnsignedInt64"),
    alias("Int32", "Int32ToObject"),
    alias("UnsignedInt32", "UnsignedInt32ToObject"),
    alias("Int32", "ObjectToInt32"),
    alias("UnsignedInt32", "ObjectToUnsignedInt32"),
    alias("Uintptr", "ObjectToUintptr"),
    alias("Intptr", "ObjectToIntptr"),
    alias("Logical", "ObjectToLogical"),
    alias("Logical", "LogicalToObject"),
    alias("Double", "DoubleToObject"),
    alias("Double", "ObjectToDouble"),
    alias("CString", "ObjectToStringValue"),
    alias("String", "NewString"),
    alias("String", "NewStringFromAsciiz"),
    alias("CString", "NewStringFromAsciiz"),
    alias("Array", "ArrayOfOne"),
    alias("Array", "ArrayOfTwo"),
    alias("Array", "ArrayOfThree"),
    alias("Array", "ArrayOfFour"),
];

/// The thread context's methods of a member's own name whose parameters the
/// method spells otherwise than the member: `size_t` for `stringsize_t`, the
/// same C type, and a signed count where the member takes a size, which the
/// call converts.
pub const THREAD_RESPELLED: &[CxxMethod] = &[
    respelled("StringSizeToObject", "StringSizeToObject", &["usize"]),
    respelled(
        "ObjectToStringSize",
        "ObjectToStringSize",
        &["RexxObjectPtr", "*mut usize"],
    ),
    respelled("NewBuffer", "NewBuffer", &["wholenumber_t"]),
    respelled("NewMutableBuffer", "NewMutableBuffer", &["wholenumber_t"]),
];

/// The thread table's members no method of the member's own name calls: an
/// alias in [`THREAD_ALIASES`] reaches each.
pub const THREAD_UNNAMED: &[&str] = &["ObjectToCSelfScoped"];

/// The thread context's accessors of the constant objects: each method's name
/// and the value member of the thread table it reads.
pub const THREAD_VALUE_ACCESSORS: &[(&str, &str)] = &[
    ("Nil", "RexxNil"),
    ("True", "RexxTrue"),
    ("False", "RexxFalse"),
    ("NullString", "RexxNullString"),
];

/// The instance table's members the thread context forwards to its
/// `instance`, under the member's own name.
pub const THREAD_INSTANCE_FORWARDS: &[&str] = &[
    "InterpreterVersion",
    "LanguageLevel",
    "AddCommandEnvironment",
    "StackCommandEnvironment",
];

/// The thread context's accessors of a field of its instance: the method's
/// name, the field's C name and the method's result.
pub const THREAD_INSTANCE_FIELDS: &[(&str, &str, &str)] =
    &[("GetApplicationData", "applicationData", "POINTER")];

/// The thread context's methods the method, call and exit contexts do not
/// forward: those that act on the thread itself.
pub const THREAD_ONLY: &[&str] = &["DetachThread", "HaltThread", "SetThreadTrace"];

/// The thread context's methods that the method, call and exit contexts
/// forward with another result: `DisplayCondition` answers the error number
/// there as a `logical_t`.
pub const FORWARDED_RESPELLED: &[CxxMethod] = &[CxxMethod {
    name: "DisplayCondition",
    target: "DisplayCondition",
    parameters: None,
    returns: Some("logical_t"),
}];

/// The method-context table an extension calls through, at one address.
pub static METHOD_CONTEXT_INTERFACE: MethodContextInterface = MethodContextInterface::REFUSING;

// The thread table has no `static` beside it: its object members are raw
// pointers, so the type is not `Sync`, and they are filled once the constant
// objects exist. Whatever hands out a thread context owns the table, which is
// also what keeps this phase from mutating a global.

#![allow(unsafe_code)]

//! The library side of the native ABI. See r[native.header.package],
//! r[native.header.tables] and r[native.header.descriptors].
//!
//! The loader reads the package, entry tables and signatures for the
//! lifetime of the library. It never writes through their C pointers.
//! A call supplies a live context and a descriptor array matching the
//! returned signature. The interpreter owns all handles and roots them for
//! the call. Only owned bytes and nil cross into user code.

use std::ffi::{CStr, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};

use correxxt_cast::CastFrom;
use correxxt_num::{Form, Settings};

use crate::layout::{
    RexxArrayObject, RexxCallContext_, RexxMethodContext_, RexxMethodEntry, RexxObjectPtr,
    RexxPackageEntry, RexxRoutineEntry, RexxThreadContext_, ValueDescriptor,
};
use crate::load::{METHOD_TYPED_STYLE, PACKAGE_API_NO, ROUTINE_TYPED_STYLE, Stub};
use crate::method::Method;
use crate::routine::{Answer, Arguments, Routine, RoutineError, Scalar};
use crate::values::{ARGUMENT_TERMINATOR, code};

/// An immutable descriptor. Only this module constructs one. The ABI
/// spells table addresses as writable pointers even though it only reads.
#[doc(hidden)]
#[repr(transparent)]
pub struct Frozen<T>(T);

// SAFETY: The private rows point only at static C strings and code. The
// package points at static frozen rows and strings, with no mutable hooks.
unsafe impl Sync for Frozen<RexxRoutineEntry> {}
unsafe impl Sync for Frozen<RexxMethodEntry> {}
unsafe impl Sync for Frozen<RexxPackageEntry> {}

impl Frozen<RexxRoutineEntry> {
    pub const END: Self = Self(RexxRoutineEntry {
        style: 0,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
        name: null(),
        entry_point: null_mut(),
    });

    #[expect(
        clippy::as_conversions,
        reason = "the ABI stores a function address in a void pointer"
    )]
    pub const fn routine<R: Routine>() -> Self {
        let entry: Stub<RexxCallContext_> = routine::<R>;
        Self(RexxRoutineEntry {
            style: ROUTINE_TYPED_STYLE,
            name: R::NAME.as_ptr(),
            entry_point: entry as *mut c_void,
            ..Self::END.0
        })
    }
}

impl Frozen<RexxMethodEntry> {
    pub const END: Self = Self(RexxMethodEntry {
        style: 0,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
        name: null(),
        entry_point: null_mut(),
    });

    #[expect(
        clippy::as_conversions,
        reason = "the ABI stores a function address in a void pointer"
    )]
    pub const fn method<M: Method>() -> Self {
        let entry: Stub<RexxMethodContext_> = method::<M>;
        Self(RexxMethodEntry {
            style: METHOD_TYPED_STYLE,
            name: M::NAME.as_ptr(),
            entry_point: entry as *mut c_void,
            ..Self::END.0
        })
    }
}

impl Frozen<RexxPackageEntry> {
    pub const fn package(
        name: &'static CStr,
        version: &'static CStr,
        routines: &'static [Frozen<RexxRoutineEntry>],
        methods: &'static [Frozen<RexxMethodEntry>],
    ) -> Self {
        assert!(matches!(routines.last(), Some(row) if row.0.style == 0));
        assert!(matches!(methods.last(), Some(row) if row.0.style == 0));
        Self(RexxPackageEntry {
            size: match size_of::<RexxPackageEntry>() {
                36 => 36,
                64 => 64,
                _ => panic!("unexpected native package layout"),
            },
            api_version: PACKAGE_API_NO,
            required_version: 0x0005_0000,
            package_name: name.as_ptr(),
            package_version: version.as_ptr(),
            loader: None,
            unloader: None,
            routines: routines.as_ptr().cast_mut().cast(),
            methods: methods.as_ptr().cast_mut().cast(),
        })
    }

    pub fn address(&'static self) -> *mut RexxPackageEntry {
        std::ptr::from_ref(&self.0).cast_mut()
    }
}

/// Emit once in a cdylib. The loader resolves this exact symbol and two
/// definitions in the same library are a link error.
#[doc(hidden)]
#[macro_export]
macro_rules! export_rexx_package {
    ([$($routine:ty),*], [$($method:ty),*]) => {
        const _: () = {
            use $crate::extension::Frozen;
            use $crate::layout::{RexxMethodEntry, RexxPackageEntry, RexxRoutineEntry};
            const fn metadata(text: &'static str) -> &'static ::std::ffi::CStr {
                match ::std::ffi::CStr::from_bytes_with_nul(text.as_bytes()) {
                    Ok(text) => text,
                    Err(_) => panic!("invalid package metadata"),
                }
            }
            static PACKAGE: Frozen<RexxPackageEntry> = Frozen::package(
                metadata(concat!(env!("CARGO_PKG_NAME"), "\0")),
                metadata(concat!(env!("CARGO_PKG_VERSION"), "\0")),
                &[$(Frozen::routine::<$routine>(),)* Frozen::<RexxRoutineEntry>::END],
                &[$(Frozen::method::<$method>(),)* Frozen::<RexxMethodEntry>::END],
            );

            // SAFETY: This is the package's only public ABI symbol. Its
            // type and the static storage it returns match the loader.
            #[unsafe(no_mangle)]
            pub extern "C" fn RexxGetPackage() -> *mut RexxPackageEntry {
                PACKAGE.address()
            }
        };
    };
}

static SIGNATURE: [u16; 3] = [code::REXX_OBJECT_PTR, code::ARGLIST, ARGUMENT_TERMINATOR];

// A query may have no context. In a call, element 1 holds the ARGLIST
// requested by SIGNATURE. The interpreter reserves element 0 for the result.
unsafe extern "C-unwind" fn routine<R: Routine>(
    context: *mut RexxCallContext_,
    values: *mut ValueDescriptor,
) -> *mut u16 {
    if values.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: This is a typed routine call under the module contract.
    unsafe {
        let call = Call {
            thread: (*context).threadContext,
            args: (*values.add(1)).value.value_ARGLIST,
        };
        let functions = (*context).functions;
        let digits = ((*functions).GetContextDigits)(context);
        let fuzz = ((*functions).GetContextFuzz)(context);
        let form = if ((*functions).GetContextForm)(context) != 0 {
            Form::Engineering
        } else {
            Form::Scientific
        };
        let settings = Settings::from_parts(u64::cast_from(digits), u64::cast_from(fuzz), form);
        (*values).value.value_RexxObjectPtr =
            call.invoke(R::NAME, |args| R::call(args.with_numeric(settings)));
    }
    null_mut()
}

unsafe extern "C-unwind" fn method<M: Method>(
    context: *mut RexxMethodContext_,
    values: *mut ValueDescriptor,
) -> *mut u16 {
    if values.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: This is a typed method call under the module contract.
    unsafe {
        let call = Call {
            thread: (*context).threadContext,
            args: (*values.add(1)).value.value_ARGLIST,
        };
        let functions = (*context).functions;
        let slot = c"RXSTATE".as_ptr();
        // Keep the read, user method and write under the same scope guard.
        ((*functions).SetGuardOn)(context);
        let mut next = None;
        let result = call.invoke(M::NAME, |args| {
            let mut state = None;
            let old = ((*functions).GetObjectVariable)(context, slot);
            if call.pending() {
                return Err(RoutineError::Failed);
            }
            if !old.is_null() {
                state = Some(call.bytes(old).ok_or(RoutineError::Failed)?);
            }
            let answer = M::call(&mut state, args)?;
            next = state;
            Ok(answer)
        });
        if !call.pending()
            && let Some(bytes) = next
        {
            let new = call.string(&bytes);
            if !new.is_null() && !call.pending() {
                ((*functions).SetObjectVariable)(context, slot, new);
            }
        }
        (*values).value.value_RexxObjectPtr = if call.pending() { null_mut() } else { result };
    }
    null_mut()
}

// Constructed only in the two callbacks above. Never given to a routine or
// stored across calls. All handles used below belong to this thread context.
struct Call {
    thread: *mut RexxThreadContext_,
    args: RexxArrayObject,
}

impl Call {
    fn pending(&self) -> bool {
        // SAFETY: The thread context and its table live until callback return.
        unsafe { ((*(*self.thread).functions).CheckCondition)(self.thread) != 0 }
    }

    fn string(&self, bytes: &[u8]) -> RexxObjectPtr {
        // SAFETY: NewString copies exactly the supplied number of bytes.
        unsafe {
            ((*(*self.thread).functions).NewString)(self.thread, bytes.as_ptr().cast(), bytes.len())
                .cast()
        }
    }

    fn bytes(&self, object: RexxObjectPtr) -> Option<Vec<u8>> {
        // SAFETY: object is a live argument or an object variable. Use the
        // String class check before conversion since integers can have a
        // separate representation. Copy StringData before any further call.
        unsafe {
            let t = self.thread;
            let f = (*t).functions;
            let strings = ((*f).FindClass)(t, c"STRING".as_ptr());
            if strings.is_null() || ((*f).IsInstanceOf)(t, object, strings) == 0 {
                return None;
            }
            let text = ((*f).ObjectToString)(t, object);
            if text.is_null() {
                return None;
            }
            let len = ((*f).StringLength)(t, text);
            if len == 0 {
                return Some(Vec::new());
            }
            let data = ((*f).StringData)(t, text);
            if data.is_null() || len > isize::MAX.unsigned_abs() {
                return None;
            }
            Some(std::slice::from_raw_parts(data.cast(), len).to_vec())
        }
    }

    fn invoke(&self, name: &CStr, run: impl FnOnce(Arguments<'_>) -> Answer) -> RexxObjectPtr {
        // SAFETY: The array comes from the ARGLIST descriptor, ArrayAt
        // uses one-based positions and returns null for an omission.
        let t = self.thread;
        let f = unsafe { (*t).functions };
        let (nil, len) = unsafe { ((*f).RexxNil, ((*f).ArraySize)(t, self.args)) };
        if self.pending() {
            return null_mut();
        }
        let mut read = |position| {
            let object = unsafe { ((*f).ArrayAt)(t, self.args, position) };
            if self.pending() {
                return Err(RoutineError::Failed);
            }
            if object.is_null() {
                Ok(None)
            } else if object == nil {
                Ok(Some(Scalar::Nil))
            } else {
                self.bytes(object)
                    .map(|bytes| Some(Scalar::Bytes(bytes)))
                    .ok_or(RoutineError::ExpectedString(position))
            }
        };
        let answer = catch_unwind(AssertUnwindSafe(|| run(Arguments::new(len, &mut read))))
            .unwrap_or(Err(RoutineError::Failed));
        if self.pending() {
            return null_mut();
        }
        match answer {
            Ok(None) => null_mut(),
            Ok(Some(Scalar::Nil)) => nil,
            Ok(Some(Scalar::Bytes(bytes))) => self.string(&bytes),
            Err(error) => {
                let (code, details) = match error {
                    RoutineError::Missing(i) => (88901, vec![i.to_string().into_bytes()]),
                    RoutineError::ExpectedString(i) => (88909, vec![i.to_string().into_bytes()]),
                    RoutineError::ExpectedNumber(i, found) => {
                        (88902, vec![i.to_string().into_bytes(), found])
                    }
                    RoutineError::ExpectedLogical(found) => (34901, vec![found]),
                    RoutineError::OutsideRange {
                        position,
                        min,
                        max,
                        found,
                    } => (
                        88907,
                        vec![
                            position.to_string().into_bytes(),
                            min.to_string().into_bytes(),
                            max.to_string().into_bytes(),
                            found,
                        ],
                    ),
                    RoutineError::Arithmetic(error) => {
                        let (major, minor) = error.sub_code();
                        (
                            usize::from(major) * 1000 + usize::from(minor),
                            error
                                .additional()
                                .into_iter()
                                .map(String::into_bytes)
                                .collect(),
                        )
                    }
                    RoutineError::TooMany(n) => (88922, vec![n.to_string().into_bytes()]),
                    RoutineError::Failed => (40001, vec![name.to_bytes().to_vec()]),
                };
                self.raise(code, details);
                null_mut()
            }
        }
    }

    fn raise(&self, code: usize, details: Vec<Vec<u8>>) {
        // SAFETY: NewArray and NewString produce handles rooted until
        // callback return. ArrayPut takes one-based indexes. Preserve any
        // condition raised while building the substitutions.
        unsafe {
            let t = self.thread;
            let f = (*t).functions;
            if let [detail] = details.as_slice() {
                let value = self.string(detail);
                if !value.is_null() && !self.pending() {
                    ((*f).RaiseException1)(t, code, value);
                }
                return;
            }
            let array = ((*f).NewArray)(t, details.len());
            if array.is_null() || self.pending() {
                return;
            }
            for (index, detail) in details.iter().enumerate() {
                let value = self.string(detail);
                if value.is_null() || self.pending() {
                    return;
                }
                ((*f).ArrayPut)(t, array, value, index + 1);
                if self.pending() {
                    return;
                }
            }
            ((*f).RaiseException)(t, code, array);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_holds_guard_and_commits_only_after_success() {
        use crate::layout::{
            MethodContextInterface, RexxStringObject, RexxThreadInterface, ValueUnion,
        };
        use std::cell::{Cell, RefCell};
        use std::ffi::c_char;

        thread_local! {
            static TRACE: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
            static FAIL: Cell<&'static str> = const { Cell::new("") };
            static PENDING: Cell<bool> = const { Cell::new(false) };
        }
        fn record(step: &'static str) {
            TRACE.with_borrow_mut(|trace| trace.push(step));
            if FAIL.get() == step {
                PENDING.set(true);
            }
        }
        extern "C" fn guard(_: *mut RexxMethodContext_) {
            record("guard");
        }
        extern "C" fn get(_: *mut RexxMethodContext_, _: *const c_char) -> RexxObjectPtr {
            record("read");
            null_mut()
        }
        extern "C" fn set(_: *mut RexxMethodContext_, _: *const c_char, _: RexxObjectPtr) {
            record("write");
        }
        extern "C" fn size(_: *mut RexxThreadContext_, _: RexxArrayObject) -> usize {
            0
        }
        extern "C" fn pending(_: *mut RexxThreadContext_) -> usize {
            usize::from(PENDING.get())
        }
        extern "C" fn string(
            t: *mut RexxThreadContext_,
            _: *const c_char,
            n: usize,
        ) -> RexxStringObject {
            record(if n == 1 { "result" } else { "state" });
            t.cast()
        }
        extern "C" fn raise(_: *mut RexxThreadContext_, _: usize, _: RexxObjectPtr) {
            record("raise");
            PENDING.set(true);
        }
        struct Init;
        impl Method for Init {
            const NAME: &'static CStr = c"i";
            fn call(state: &mut Option<Vec<u8>>, _: Arguments<'_>) -> Answer {
                record("call");
                *state = Some(vec![1, 2]);
                if FAIL.get() == "error" {
                    return Err(RoutineError::Failed);
                }
                Ok(Some(Scalar::Bytes(vec![3])))
            }
        }
        let mut functions = RexxThreadInterface {
            ArraySize: size,
            CheckCondition: pending,
            NewString: string,
            RaiseException1: raise,
            ..RexxThreadInterface::REFUSING
        };
        let mut thread = RexxThreadContext_ {
            instance: null_mut(),
            functions: &raw mut functions,
        };
        let mut table = MethodContextInterface {
            SetGuardOn: guard,
            GetObjectVariable: get,
            SetObjectVariable: set,
            ..MethodContextInterface::REFUSING
        };
        let mut values = [
            ValueDescriptor {
                value: ValueUnion {
                    value_RexxObjectPtr: null_mut(),
                },
                r#type: code::REXX_OBJECT_PTR,
                flags: 0,
            },
            ValueDescriptor {
                value: ValueUnion {
                    value_ARGLIST: (&raw mut thread).cast(),
                },
                r#type: code::ARGLIST,
                flags: 0,
            },
        ];
        let mut context = RexxMethodContext_ {
            threadContext: &raw mut thread,
            functions: &raw mut table,
            arguments: values.as_mut_ptr(),
        };
        for (fail, expected) in [
            ("", "guard read call result state write"),
            ("guard", "guard"),
            ("read", "guard read"),
            ("call", "guard read call"),
            ("error", "guard read call result raise"),
            ("result", "guard read call result"),
            ("state", "guard read call result state"),
            ("write", "guard read call result state write"),
        ] {
            FAIL.set(fail);
            PENDING.set(false);
            // SAFETY: Both tables and descriptors stay live. The mock
            // treats the thread address as an opaque, non-null handle.
            let answer = unsafe {
                method::<Init>(&raw mut context, values.as_mut_ptr());
                values[0].value.value_RexxObjectPtr
            };
            assert_eq!(TRACE.take().join(" "), expected, "{fail}");
            assert_eq!(PENDING.get(), !fail.is_empty(), "{fail}");
            assert_eq!(answer.is_null(), PENDING.get(), "{fail}");
        }
    }

    struct Probe;
    impl Routine for Probe {
        const NAME: &'static CStr = c"probe";
        fn call(_: Arguments<'_>) -> Answer {
            panic!("signature lookup ran user code")
        }
    }
    impl Method for Probe {
        const NAME: &'static CStr = c"probe_method";
        fn call(_: &mut Option<Vec<u8>>, _: Arguments<'_>) -> Answer {
            panic!("signature lookup ran user code")
        }
    }

    #[test]
    fn signature_queries_need_no_context_or_user_code() {
        // SAFETY: Null descriptors request the signatures, which have
        // static storage and must be readable even without a context.
        unsafe {
            for signature in [
                routine::<Probe>(null_mut(), null_mut()),
                method::<Probe>(null_mut(), null_mut()),
            ] {
                assert_eq!(signature, SIGNATURE.as_ptr().cast_mut());
                assert_eq!(SIGNATURE, [11, 2, 0]);
            }
        }
    }

    #[test]
    fn panic_becomes_a_condition_and_writes_no_result() {
        use crate::layout::{RexxStringObject, RexxThreadInterface, ValueUnion};
        use std::cell::Cell;
        use std::ffi::c_char;

        thread_local! {
            static RAISED: Cell<usize> = const { Cell::new(0) };
        }
        extern "C" fn empty(_: *mut RexxThreadContext_, _: RexxArrayObject) -> usize {
            0
        }
        extern "C" fn clear(_: *mut RexxThreadContext_) -> usize {
            0
        }
        extern "C" fn string(
            t: *mut RexxThreadContext_,
            _: *const c_char,
            _: usize,
        ) -> RexxStringObject {
            t.cast()
        }
        extern "C" fn raise(_: *mut RexxThreadContext_, code: usize, _: RexxObjectPtr) {
            RAISED.set(code);
        }
        let mut functions = RexxThreadInterface {
            ArraySize: empty,
            CheckCondition: clear,
            NewString: string,
            RaiseException1: raise,
            ..RexxThreadInterface::REFUSING
        };
        let mut thread = RexxThreadContext_ {
            instance: null_mut(),
            functions: &raw mut functions,
        };
        extern "C" fn digits(_: *mut RexxCallContext_) -> usize {
            9
        }
        extern "C" fn zero(_: *mut RexxCallContext_) -> usize {
            0
        }
        let mut calls = crate::layout::CallContextInterface {
            GetContextDigits: digits,
            GetContextFuzz: zero,
            GetContextForm: zero,
            ..crate::layout::CallContextInterface::REFUSING
        };
        let mut context = RexxCallContext_ {
            threadContext: &raw mut thread,
            functions: &raw mut calls,
            arguments: null_mut(),
        };
        let mut values = [
            ValueDescriptor {
                value: ValueUnion {
                    value_RexxObjectPtr: (&raw mut thread).cast(),
                },
                r#type: code::REXX_OBJECT_PTR,
                flags: 0,
            },
            ValueDescriptor {
                value: ValueUnion {
                    value_ARGLIST: (&raw mut thread).cast(),
                },
                r#type: code::ARGLIST,
                flags: 0,
            },
        ];
        // SAFETY: Both descriptors match the query. The mock functions
        // use the thread address as an opaque token and never dereference it.
        unsafe {
            assert!(routine::<Probe>(&raw mut context, values.as_mut_ptr()).is_null());
            assert!(values[0].value.value_RexxObjectPtr.is_null());
        }
        assert_eq!(RAISED.get(), 40001);
    }

    #[test]
    #[should_panic(expected = "routines.last()")]
    fn reject_an_unterminated_table() {
        static ROWS: [Frozen<RexxRoutineEntry>; 1] = [Frozen::routine::<Probe>()];
        static EMPTY: [Frozen<RexxMethodEntry>; 1] = [Frozen::<RexxMethodEntry>::END];
        Frozen::package(c"probe", c"1", &ROWS, &EMPTY);
    }
}

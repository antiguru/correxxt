#![allow(unsafe_code)]
#![expect(
    clippy::disallowed_methods,
    reason = "the test natives here sleep and bound their waits on real time"
)]
#![cfg_attr(
    target_family = "wasm",
    expect(
        unused_unsafe,
        reason = "`no_libraries` loads nothing, so its calls are safe"
    )
)]

//! The outbound FFI boundary: loading a library and resolving symbols.

use crate::ffi::{
    CallContext, Contexts, ExitContext, MethodContext, RedirectorContext, ThreadContext,
};
use crate::invoke::MAX_NATIVE_ARGUMENTS;
#[cfg(unix)]
use crate::layout::RexxThreadContext_;
use crate::layout::{
    CONSTRXSTRING, ExitFlags, PackageHook, RXCMDHST_PARM, RXFFSUB_BIT, RXFMLIFO_BIT, RXFNCCAL_PARM,
    RXMSQPSH_PARM, RXOFNCCAL_PARM, RXSIOSAY_PARM, RXSTRING, RXVALCALL_PARM, RXVARNOVALUE_PARM,
    RexxCallContext_, RexxExitContext_, RexxMethodContext_, RexxMethodEntry, RexxObjectPtr,
    RexxPackageEntry, RexxRoutineEntry, RexxStringObject, ValueDescriptor, ValueUnion,
};
#[cfg(target_family = "wasm")]
use crate::no_libraries as libloading;
use crate::values::{ARGUMENT_TERMINATOR, ResultRead, Written};
use correxxt_forks::{Mutex, OnceLock, Order};
#[cfg(unix)]
use libloading::os::unix::Library as PlatformLibrary;
#[cfg(windows)]
use libloading::os::windows::Library as PlatformLibrary;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Runs the private CLI entry in the interpreter shipped with the launcher.
#[cfg(not(target_family = "wasm"))]
pub fn run_cli(arguments: &[u8], build: u64) -> std::io::Result<i32> {
    let path = cli_library_path(&std::env::current_exe()?.canonicalize()?, build)?;
    // SAFETY: the path is absolute and names the interpreter installed with
    // the launcher. Package lookup also needs the library's public C symbols.
    #[cfg(unix)]
    let library = unsafe {
        PlatformLibrary::open(
            Some(&path),
            libloading::os::unix::RTLD_NOW | libloading::os::unix::RTLD_GLOBAL,
        )
    };
    // SAFETY: the absolute path names the installed interpreter. Resolve
    // dependent DLLs without searching the current working directory.
    #[cfg(windows)]
    let library = unsafe {
        use libloading::os::windows::{
            LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        };
        PlatformLibrary::load_with_flags(
            &path,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        )
    };
    let library = library
        .map_err(|error| std::io::Error::other(format!("loading {}: {error}", path.display())))?;
    // SAFETY: the matching library is the owner of this versioned symbol
    // and the launcher keeps the argument storage live throughout the call.
    unsafe {
        let entry = library
            .get::<unsafe extern "C" fn(*const u8, usize) -> i32>(b"correxxt_main_v2\0")
            .map_err(|error| {
                std::io::Error::other(format!(
                    "finding the launcher entry in {}: {error}",
                    path.display()
                ))
            })?;
        let status = entry(arguments.as_ptr(), arguments.len());
        // A native worker can still be unwinding as the process exits.
        std::mem::forget(library);
        Ok(status)
    }
}

/// Resolves the installed interpreter or the matching Cargo companion.
#[cfg(not(target_family = "wasm"))]
#[doc(hidden)]
pub fn cli_library_path(executable: &Path, build: u64) -> std::io::Result<PathBuf> {
    let name = crate::library_names::host_api_libraries().librexx;
    let dir = executable.parent().expect("an executable has a directory");
    let beside = dir.join(name);
    if companion_build(&beside) == Some(build) {
        return Ok(beside);
    }
    #[cfg(unix)]
    {
        if let Some(prefix) = dir.parent() {
            let installed = prefix.join("lib").join(name);
            if companion_build(&installed) == Some(build) {
                return Ok(installed);
            }
        }
        let cargo_name = format!(
            "{}rexx{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        );
        for candidate in [dir.join(&cargo_name), dir.join("deps").join(&cargo_name)] {
            if companion_build(&candidate) == Some(build) {
                return Ok(candidate);
            }
        }
        // A relocated nextest executable can be in build/<package>/<unit>/out.
        // Never walk past the profile directory of an ordinary Cargo binary.
        let cargo_build = dir
            .ancestors()
            .nth(3)
            .filter(|path| path.file_name().is_some_and(|name| name == "build"))
            .filter(|_| dir.file_name().is_some_and(|name| name == "out"))
            .map_or_else(|| dir.join("build"), Path::to_path_buf);
        let modern = cargo_build.join("correxxt-capi");
        for (directory, legacy) in [(&modern, false), (&cargo_build, true)] {
            let mut units: Vec<_> = directory
                .read_dir()
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter(|entry| {
                    !legacy
                        || entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with("correxxt-capi-")
                })
                .map(|entry| entry.path())
                .collect();
            units.sort();
            for unit in units {
                let candidate = unit.join("out").join(&cargo_name);
                if companion_build(&candidate) == Some(build) {
                    return Ok(candidate);
                }
            }
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!(
            "no matching interpreter library beside {}; rebuild the launcher and C API together",
            executable.display()
        ),
    ))
}

#[cfg(not(target_family = "wasm"))]
fn companion_build(path: &Path) -> Option<u64> {
    use object::{Object, ObjectSection, read::ReadCache};
    use std::io::BufReader;

    // Read just the object metadata and the identity section. A wrong
    // candidate never enters the process, even as a local library.
    let cache = ReadCache::new(BufReader::new(std::fs::File::open(path).ok()?));
    let file = object::File::parse(&cache).ok()?;
    let section = if cfg!(windows) {
        ".rxbld"
    } else if cfg!(target_vendor = "apple") {
        "__rx_build"
    } else {
        ".rexx_build"
    };
    let bytes = file.section_by_name(section)?.data().ok()?;
    Some(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?))
}

/// The C signature of the stub the `RexxMethodN` macros generate.
///
/// A null `arguments` is the signature request and answers the static type
/// array; an array is the call, and answers null.
pub(crate) type NativeMethod = Stub<RexxMethodContext_>;

/// The C signature of the stub the `RexxRoutineN` macros generate, answering as `NativeMethod`
/// does.
pub type NativeRoutine = Stub<RexxCallContext_>;

/// A generated stub over the context struct `C`. It may unwind: a `Throw`
/// member leaves the extension that way, and `call_stub` catches it.
pub type Stub<C> = unsafe extern "C-unwind" fn(*mut C, *mut ValueDescriptor) -> *mut u16;

/// `ROUTINE_TYPED_STYLE`.
pub const ROUTINE_TYPED_STYLE: c_int = 1;

/// `ROUTINE_CLASSIC_STYLE`.
pub const ROUTINE_CLASSIC_STYLE: c_int = 2;

/// `METHOD_TYPED_STYLE`, the style of every method row.
pub const METHOD_TYPED_STYLE: c_int = 1;

/// `REXX_PACKAGE_API_NO`, the `apiVersion` that `STANDARD_PACKAGE_HEADER`
/// writes into a package entry. The loader does not read the field.
pub const PACKAGE_API_NO: c_int = 20_081_030;

/// The interpreter version an extension's `requiredVersion` is measured
/// against, `REXX_CURRENT_INTERPRETER_VERSION`.
///
/// Two hex digits each for major, minor and revision.
/// `tests/load.rs` re-reads the header and asserts this value against it.
pub const CURRENT_INTERPRETER_VERSION: c_int = 0x0005_0300;

/// `REXX_CURRENT_LANGUAGE_LEVEL`, which the instance
/// table's `LanguageLevel` answers. `tests/load.rs` re-reads the
/// header and asserts this value against it.
pub const CURRENT_LANGUAGE_LEVEL: usize = 0x0607;

/// The symbol `OOREXX_GET_PACKAGE` publishes.
const GET_PACKAGE_SYMBOL: &[u8] = b"RexxGetPackage\0";

/// A longer name is refused before `dlopen` is reached.
const MAX_LIBRARY_NAME_LENGTH: usize = 250;

/// Where Unix name searches look after the current directory.
#[cfg(unix)]
const SECOND_ATTEMPT_DIRECTORY: &str = "/usr/lib";

/// A condition the load path raises, for the caller to render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `Error_Execution_library_version`, raised where the package entry asks
    /// for a newer interpreter than this one.
    /// The payload is the
    /// library name the message interpolates.
    LibraryVersion(String),
}

/// A library whose package entry [`check_version`] refused, with the library as
/// it is left once the check has raised: loaded, its method table resolving,
/// and its routine table never read, because the routines load after the check.
#[derive(Debug)]
pub struct Refused {
    pub failure: Failure,
    pub library: Box<Library>,
}

impl Failure {
    /// The major and minor error numbers this failure reports.
    #[must_use]
    pub fn code(&self) -> (u16, u16) {
        match self {
            Failure::LibraryVersion(_) => (98, 982),
        }
    }
}

/// The mapping a library's addresses point into, shared by the library and
/// every row copied out of it, so that closing it stops every one of them
/// calling in.
struct Mapping {
    /// `None` for this image's own stubs, which nothing closes, and once
    /// closed.
    handle: std::sync::Mutex<Option<libloading::Library>>,
    /// The native library handle's value, the same for every load of one file
    /// while it stays loaded. Statically registered packages use their entry
    /// address, and other mappings without a handle use zero.
    identity: usize,
    open: AtomicBool,
    /// Calls into the mapping in flight, which a close waits out by refusing.
    calls: AtomicUsize,
}

impl Mapping {
    fn new(handle: Option<libloading::Library>) -> Arc<Mapping> {
        Mapping::keyed(handle, None)
    }

    /// A mapping whose identity is `key` where it is given, and its handle's
    /// otherwise.
    fn keyed(handle: Option<libloading::Library>, key: Option<usize>) -> Arc<Mapping> {
        #[cfg(target_family = "wasm")]
        let (handle, identity) = (handle, 0);
        #[cfg(not(target_family = "wasm"))]
        let (handle, identity) = match handle {
            Some(handle) => {
                let raw = PlatformLibrary::from(handle).into_raw();
                // SAFETY: `raw` came from `into_raw` just above and is turned back into the one
                // owner it was, so the loader reference is still held once.
                let handle = unsafe { PlatformLibrary::from_raw(raw) };
                #[cfg(unix)]
                let identity = raw.addr();
                // libloading's `HMODULE` is an `isize`.
                #[cfg(windows)]
                let identity = raw.cast_unsigned();
                (Some(handle.into()), identity)
            }
            None => (None, 0),
        };
        Arc::new(Mapping {
            handle: std::sync::Mutex::from(handle),
            identity: key.unwrap_or(identity),
            open: AtomicBool::new(true),
            calls: AtomicUsize::new(0),
        })
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// Runs `call`, counted as in flight.
    fn hold<R>(&self, call: impl FnOnce() -> R) -> R {
        struct InFlight<'a>(&'a AtomicUsize);
        impl Drop for InFlight<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let _in_flight = InFlight(&self.calls);
        call()
    }

    /// Closes the mapping, or answers `false` where a call into it is in
    /// flight.
    /// `open` is cleared before `calls` is read, and a call counts itself
    /// before it reads `open` ([`Held::new`], [`Mapping::hold`]), so of a
    /// close and a call racing, one sees the other.
    fn close(&self) -> bool {
        self.open.store(false, Ordering::SeqCst);
        if self.calls.load(Ordering::SeqCst) > 0 {
            self.open.store(true, Ordering::SeqCst);
            return false;
        }
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            release(handle);
        }
        true
    }
}

/// A handle not closed keeps its reference until the mapping goes, which
/// releases it as a close does.
impl Drop for Mapping {
    fn drop(&mut self) {
        let handle = self
            .handle
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            release(handle);
        }
    }
}

/// Gives up the process's use of `handle` without unmapping its library, which
/// stays mapped until the process exits.
fn release(handle: libloading::Library) {
    // An attached thread can still be returning from its last call into the
    // interpreter, or from `DetachThread`, into the library's code when the
    // last instance ends, and so can a thread the library started that never
    // attached, and nothing here can wait for either
    // (`r[native.threads.end]`). Leaving the code mapped is allowed
    // (`r[native.loading.static]`), so nothing is unmapped. Loading the file
    // again answers the same `dlopen` handle, so the process holds one mapping
    // per distinct library however many interpreters load it.
    std::mem::forget(handle);
}

impl std::fmt::Debug for Mapping {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Mapping")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

/// One mapping is equal only to itself.
impl PartialEq for Mapping {
    fn eq(&self, other: &Mapping) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Mapping {}

/// One row of an extension's method table, copied out of the library.
///
/// Neither `Clone` nor holder of a public address: both would hand safe code
/// something that outlives the mapping the address points into. A raw pointer
/// is `Copy` and carries no lifetime, so a borrowed row is not on its own
/// enough, and the field is private for that reason.
///
/// ```compile_fail
/// # use correxxt_api::load;
/// let row = load::open_path(std::path::Path::new("librxregexp.so"), "rxregexp")
///     .unwrap()
///     .unwrap();
/// let address = row.method(b"RegExp_Parse").unwrap().entry_point;
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct NativeMethodEntry {
    /// `METHOD_TYPED_STYLE`; never zero, which is the terminator.
    pub style: c_int,
    pub name: Vec<u8>,
    entry_point: *mut c_void,
    mapping: Arc<Mapping>,
}

impl NativeMethodEntry {
    /// Whether the row carries an address.
    #[must_use]
    pub fn has_entry_point(&self) -> bool {
        !self.entry_point.is_null()
    }

    /// The row held for one call, which may run with the baton released.
    #[must_use]
    pub fn held(&self) -> HeldMethod {
        HeldMethod {
            held: Held::new(&self.mapping, || self.stub()),
        }
    }

    /// The row's address as the callable it names, or `None` for a row that
    /// carries none or whose library has been closed.
    fn stub(&self) -> Option<NativeMethod> {
        if self.entry_point.is_null() || !self.mapping.is_open() {
            return None;
        }
        // SAFETY: `REXX_METHOD_ENTRY` fills `entryPoint` with the stub the
        // `RexxMethodN` macro generated, whose C
        // signature is `NativeMethod`'s. D5 freezes that header and makes it
        // the declaration both sides compile against, so the code at this
        // address has this type. The two are the same width, which
        // `transmute` checks.
        Some(unsafe { std::mem::transmute::<*mut c_void, NativeMethod>(self.entry_point) })
    }
}

/// A method row for a stub this image itself defines, for a caller that needs
/// an entry point without a library.
#[cfg(test)]
#[expect(
    clippy::as_conversions,
    reason = "a function pointer has no method that answers its address"
)]
pub(crate) fn stub_entry(name: &[u8], stub: NativeMethod) -> NativeMethodEntry {
    NativeMethodEntry {
        style: METHOD_TYPED_STYLE,
        name: name.to_vec(),
        entry_point: stub as *mut c_void,
        mapping: Mapping::new(None),
    }
}

/// A routine row for a stub this image itself defines, for a caller that
/// needs an entry point without a library.
#[cfg(test)]
#[expect(
    clippy::as_conversions,
    reason = "a function pointer has no method that answers its address"
)]
pub(crate) fn stub_routine_entry(
    style: c_int,
    name: &[u8],
    stub: NativeRoutine,
) -> NativeRoutineEntry {
    NativeRoutineEntry {
        style,
        name: name.to_vec(),
        entry_point: stub as *mut c_void,
        mapping: Mapping::new(None),
    }
}

/// A library read from an in-memory package entry that declares `loader` and
/// `unloader` and nothing else, over the running image, for a test that
/// drives the interpreter's own load and termination paths without a shared
/// object.
///
/// The hooks are safe functions, so running one is sound whatever it is.
#[doc(hidden)]
#[cfg(unix)]
#[must_use]
pub fn hooks_only(
    loader: Option<extern "C-unwind" fn(*mut RexxThreadContext_)>,
    unloader: Option<extern "C-unwind" fn(*mut RexxThreadContext_)>,
) -> Library {
    let entry = RexxPackageEntry {
        size: 0,
        api_version: 0,
        required_version: 0,
        package_name: std::ptr::null(),
        package_version: std::ptr::null(),
        loader: loader.map(|hook| -> PackageHook { hook }),
        unloader: unloader.map(|hook| -> PackageHook { hook }),
        routines: std::ptr::null_mut(),
        methods: std::ptr::null_mut(),
    };
    // SAFETY: the entry names no table and no string.
    unsafe { library_of(&entry, libloading::os::unix::Library::this().into(), "") }
        .expect("an entry asking for no version is accepted")
        .expect("an entry is a package")
}

/// A typed routine stub this image defines.
#[doc(hidden)]
pub type TypedRoutine = NativeRoutine;

/// A library whose routine table is `routines`, typed routines this image
/// defines, for a test that drives native calls without a shared object.
#[doc(hidden)]
#[must_use]
#[expect(
    clippy::as_conversions,
    reason = "a function pointer has no method that answers its address"
)]
pub fn routines_only(routines: &[(&str, TypedRoutine)]) -> Library {
    #[cfg(unix)]
    let mapping = Mapping::new(Some(PlatformLibrary::this().into()));
    // These stubs are linked into the running image.
    #[cfg(not(unix))]
    let mapping = Mapping::new(None);
    Library {
        name: None,
        version: None,
        methods: Vec::new(),
        routines: routines
            .iter()
            .map(|&(name, stub)| NativeRoutineEntry {
                style: ROUTINE_TYPED_STYLE,
                name: name.as_bytes().to_vec(),
                entry_point: stub as *mut c_void,
                mapping: Arc::clone(&mapping),
            })
            .collect(),
        loader: None,
        unloader: None,
        mapping,
        thread: None,
    }
}

/// A library named `package` whose tables name `routines` and `methods` and
/// carry no address, for an extension library the interpreter runs in its own
/// code: the interpreter loads, binds and reports it as any library, and runs
/// its own body where a row of it is called. Answers `false` to
/// [`NativeRoutineEntry::has_entry_point`] and
/// [`NativeMethodEntry::has_entry_point`] for every row.
#[must_use]
pub fn names_only(package: &str, routines: &[&str], methods: &[&str]) -> Library {
    let mapping = Mapping::new(None);
    Library {
        name: Some(package.as_bytes().to_vec()),
        version: None,
        methods: methods
            .iter()
            .map(|name| NativeMethodEntry {
                style: 1,
                name: name.as_bytes().to_vec(),
                entry_point: std::ptr::null_mut(),
                mapping: Arc::clone(&mapping),
            })
            .collect(),
        routines: routines
            .iter()
            .map(|name| NativeRoutineEntry {
                style: ROUTINE_TYPED_STYLE,
                name: name.as_bytes().to_vec(),
                entry_point: std::ptr::null_mut(),
                mapping: Arc::clone(&mapping),
            })
            .collect(),
        loader: None,
        unloader: None,
        mapping,
        thread: None,
    }
}

/// What an embedding instance's root activity waits in, set once per process.
static EMBEDDING_WAIT: OnceLock<fn(usize) -> bool> = OnceLock::new();

/// The library whose routine `WAIT` an embedding instance's root activity
/// calls: the routine runs `wait` with the address of the call's thread
/// context, and returns once it returns. While it runs, a thread attached to
/// that context reaches its call ([`crate::ffi::attach_current_thread`]).
#[must_use]
pub fn embedding_library(wait: fn(usize) -> bool) -> Library {
    EMBEDDING_WAIT.get_or_init(|| wait);
    routines_only(&[("WAIT", embedding_wait)])
}

/// `WAIT()`: runs [`EMBEDDING_WAIT`] with the call's thread context.
///
/// # Safety
/// As every typed routine stub's: `context` is a live call context, and a
/// non-null `arguments` is the call's descriptor array.
unsafe extern "C-unwind" fn embedding_wait(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 2] = [code::LOGICAL_T, ARGUMENT_TERMINATOR];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: `context` is the live call context, and `arguments` the
    // descriptor array `SIGNATURE` declares the result element of. A wait
    // that served the root call answers with the call still in flight, so its
    // thread context is live for `close_root`.
    unsafe {
        let thread = (*context).threadContext.expose_provenance();
        if let Some(wait) = EMBEDDING_WAIT.get() {
            let waited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| wait(thread)));
            // On a panic, the root cannot keep admitting callbacks either.
            // Drain the ones already in flight before its context unwinds.
            // The idle root panic test does not inject a panic with a
            // callback already in flight.
            if !matches!(waited, Ok(false)) {
                crate::ffi::close_root(thread);
            }
            if let Err(payload) = waited {
                std::panic::resume_unwind(payload);
            }
        }
        (*arguments).value.value_logical_t = 1;
    }
    std::ptr::null_mut()
}

/// `SENDTHENAWAIT(object, message, path)`: sends `message` to `object`
/// through the call's thread context, then waits up to half a second for a
/// file at `path`, answering whether one appeared: a native that blocks
/// after a callback, for a test.
///
/// # Safety
/// As every typed routine stub's: `context` is a live call context, and a
/// non-null `arguments` is the call's descriptor array.
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_then_await(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::LOGICAL_T,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: a non-null `arguments` is the call's descriptor array, which
    // `SIGNATURE` declares four elements of; `context` is the live call
    // context, whose thread context links its table.
    unsafe {
        let object = (*arguments.add(1)).value.value_RexxObjectPtr;
        let message = (*arguments.add(2)).value.value_CSTRING;
        let path = CStr::from_ptr((*arguments.add(3)).value.value_CSTRING);
        let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
        let thread = (*context).threadContext;
        ((*(*thread).functions).SendMessage0)(thread, object, message);
        let appeared = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            path.exists()
        });
        (*arguments).value.value_logical_t = usize::from(appeared);
    }
    std::ptr::null_mut()
}

/// `NAPASK()`: sleeps a tenth of a second, then makes a string through the
/// call's thread context, answering it: a native that asks for a value and
/// runs no Rexx code, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn nap_ask(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 2] = [code::REXX_OBJECT_PTR, ARGUMENT_TERMINATOR];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares no argument, and
    // the string is a literal.
    unsafe {
        let thread = (*context).threadContext;
        (*arguments).value.value_RexxObjectPtr =
            ((*(*thread).functions).NewStringFromAsciiz)(thread, c"asked".as_ptr()).cast();
    }
    std::ptr::null_mut()
}

/// `REQUEST(member, object, other)`: sleeps a tenth of a second, then calls
/// the member of the thread or call context that `member` names with `object`
/// and, where it takes two, `other`, and clears the condition it raised: a
/// native for a test of what a member asks for. `GetContextVariable` asks for
/// the name `.`.
///
/// # Panics
/// Where `member` names none of those below.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn request(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let null = std::ptr::null_mut();
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments, the
    // names are literals, and `condition`, `number` and `value` last for the
    // calls and hold what each writes.
    unsafe {
        let member = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING);
        let o = (*arguments.add(2)).value.value_RexxObjectPtr;
        let other = (*arguments.add(3)).value.value_RexxObjectPtr;
        let thread = (*context).threadContext;
        let mut condition: crate::layout::RexxCondition = std::mem::zeroed();
        let mut number = 0u64;
        match member.to_bytes() {
            b"ObjectToWholeNumber" => {
                ((*(*thread).functions).ObjectToWholeNumber)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToStringSize" => {
                ((*(*thread).functions).ObjectToStringSize)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToInt64" => {
                ((*(*thread).functions).ObjectToInt64)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToUnsignedInt64" => {
                ((*(*thread).functions).ObjectToUnsignedInt64)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToInt32" => {
                ((*(*thread).functions).ObjectToInt32)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToUnsignedInt32" => {
                ((*(*thread).functions).ObjectToUnsignedInt32)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToUintptr" => {
                ((*(*thread).functions).ObjectToUintptr)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToIntptr" => {
                ((*(*thread).functions).ObjectToIntptr)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToLogical" => {
                ((*(*thread).functions).ObjectToLogical)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToDouble" => {
                ((*(*thread).functions).ObjectToDouble)(thread, o, (&raw mut number).cast());
            }
            b"ObjectToValue" => {
                let mut value: ValueDescriptor = std::mem::zeroed();
                value.r#type = code::INT32_T;
                ((*(*thread).functions).ObjectToValue)(thread, o, &raw mut value);
            }
            b"ObjectToValueArray"
            | b"ObjectToValuePointerString"
            | b"ObjectToValueStem"
            | b"ObjectToValueObject" => {
                let mut value: ValueDescriptor = std::mem::zeroed();
                value.r#type = match member.to_bytes() {
                    b"ObjectToValueArray" => code::REXX_ARRAY_OBJECT,
                    b"ObjectToValuePointerString" => code::POINTERSTRING,
                    b"ObjectToValueStem" => code::REXX_STEM_OBJECT,
                    _ => code::REXX_OBJECT_PTR,
                };
                assert_ne!(
                    ((*(*thread).functions).ObjectToValue)(thread, o, &raw mut value),
                    0,
                    "{member:?}"
                );
            }
            b"ObjectToValueUnknown" => {
                let mut value: ValueDescriptor = std::mem::zeroed();
                value.r#type = u16::MAX;
                assert_eq!(
                    ((*(*thread).functions).ObjectToValue)(thread, o, &raw mut value),
                    0,
                    "{member:?}"
                );
            }
            b"ObjectToString" => {
                ((*(*thread).functions).ObjectToString)(thread, o);
            }
            b"ObjectToStringValue" => {
                ((*(*thread).functions).ObjectToStringValue)(thread, o);
            }
            b"StringTablePut" => {
                ((*(*thread).functions).StringTablePut)(thread, o.cast(), other, c"X".as_ptr());
            }
            b"StringTableAt" => {
                ((*(*thread).functions).StringTableAt)(thread, o.cast(), c"X".as_ptr());
            }
            b"StringTableRemove" => {
                ((*(*thread).functions).StringTableRemove)(thread, o.cast(), c"X".as_ptr());
            }
            b"ArrayAt" => {
                ((*(*thread).functions).ArrayAt)(thread, o.cast(), 1);
            }
            b"ArrayPut" => {
                ((*(*thread).functions).ArrayPut)(thread, o.cast(), other, 1);
            }
            b"ArrayAppend" => {
                ((*(*thread).functions).ArrayAppend)(thread, o.cast(), other);
            }
            b"ArrayAppendString" => {
                ((*(*thread).functions).ArrayAppendString)(thread, o.cast(), c"X".as_ptr(), 1);
            }
            b"ArraySize" => {
                ((*(*thread).functions).ArraySize)(thread, o.cast());
            }
            b"ArrayItems" => {
                ((*(*thread).functions).ArrayItems)(thread, o.cast());
            }
            b"ArrayDimension" => {
                ((*(*thread).functions).ArrayDimension)(thread, o.cast());
            }
            b"SetStemElement" => {
                ((*(*thread).functions).SetStemElement)(thread, o.cast(), c"X".as_ptr(), other);
            }
            b"GetStemElement" => {
                ((*(*thread).functions).GetStemElement)(thread, o.cast(), c"X".as_ptr());
            }
            b"DropStemElement" => {
                ((*(*thread).functions).DropStemElement)(thread, o.cast(), c"X".as_ptr());
            }
            b"SetStemArrayElement" => {
                ((*(*thread).functions).SetStemArrayElement)(thread, o.cast(), 1, other);
            }
            b"GetStemArrayElement" => {
                ((*(*thread).functions).GetStemArrayElement)(thread, o.cast(), 1);
            }
            b"DropStemArrayElement" => {
                ((*(*thread).functions).DropStemArrayElement)(thread, o.cast(), 1);
            }
            b"GetAllStemElements" => {
                ((*(*thread).functions).GetAllStemElements)(thread, o.cast());
            }
            b"GetStemValue" => {
                ((*(*thread).functions).GetStemValue)(thread, o.cast());
            }
            b"VariableReferenceName" => {
                ((*(*thread).functions).VariableReferenceName)(thread, o.cast());
            }
            b"VariableReferenceValue" => {
                ((*(*thread).functions).VariableReferenceValue)(thread, o.cast());
            }
            b"SetVariableReferenceValue" => {
                ((*(*thread).functions).SetVariableReferenceValue)(thread, o.cast(), other);
            }
            b"GetRoutinePackage" => {
                ((*(*thread).functions).GetRoutinePackage)(thread, o.cast());
            }
            b"GetMethodPackage" => {
                ((*(*thread).functions).GetMethodPackage)(thread, o.cast());
            }
            b"GetPackageRoutines" => {
                ((*(*thread).functions).GetPackageRoutines)(thread, o.cast());
            }
            b"GetPackagePublicRoutines" => {
                ((*(*thread).functions).GetPackagePublicRoutines)(thread, o.cast());
            }
            b"GetPackageClasses" => {
                ((*(*thread).functions).GetPackageClasses)(thread, o.cast());
            }
            b"GetPackagePublicClasses" => {
                ((*(*thread).functions).GetPackagePublicClasses)(thread, o.cast());
            }
            b"GetPackageMethods" => {
                ((*(*thread).functions).GetPackageMethods)(thread, o.cast());
            }
            b"NewSupplier" => {
                ((*(*thread).functions).NewSupplier)(thread, o.cast(), other.cast());
            }
            b"IsOfType" => {
                ((*(*thread).functions).IsOfType)(thread, o, c"X".as_ptr());
            }
            b"GetLocalEnvironment" => {
                ((*(*thread).functions).GetLocalEnvironment)(thread);
            }
            b"GetGlobalEnvironment" => {
                ((*(*thread).functions).GetGlobalEnvironment)(thread);
            }
            b"DecodeConditionInfo" => {
                ((*(*thread).functions).DecodeConditionInfo)(thread, o.cast(), &raw mut condition);
            }
            b"RaiseException1" => {
                ((*(*thread).functions).RaiseException1)(thread, 40_900, o);
            }
            b"RaiseException2" => {
                ((*(*thread).functions).RaiseException2)(thread, 40_900, o, o);
            }
            b"RaiseException" => {
                ((*(*thread).functions).RaiseException)(thread, 40_900, o.cast());
            }
            b"RaiseConditionObject" => {
                ((*(*thread).functions).RaiseConditionObject)(thread, o.cast());
            }
            b"ThrowObject" => {
                ((*(*thread).functions).ThrowObject)(thread, o.cast());
            }
            b"ResolveStemVariable" => {
                ((*(*context).functions).ResolveStemVariable)(context, o);
            }
            b"GetContextVariable" => {
                ((*(*context).functions).GetContextVariable)(context, c".".as_ptr());
            }
            b"ThrowException1" => {
                ((*(*context).functions).ThrowException1)(context, 40_900, o);
            }
            b"ThrowException2" => {
                ((*(*context).functions).ThrowException2)(context, 40_900, o, o);
            }
            b"ThrowException" => {
                ((*(*context).functions).ThrowException)(context, 40_900, o.cast());
            }
            b"Throw" => {
                ((*(*context).functions).Throw)(context, c"USER X".as_ptr(), null, o.cast(), null);
            }
            unknown => panic!("no member {}", String::from_utf8_lossy(unknown)),
        }
        ((*(*thread).functions).ClearCondition)(thread);
        (*arguments).value.value_RexxObjectPtr = null;
    }
    std::ptr::null_mut()
}

/// `SENDTWICE(object, first, second)`: sends `first`, then `second`, to
/// `object` through the call's thread context, answering what `second`
/// answered: a native that calls back twice, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_twice(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments.
    unsafe {
        let object = (*arguments.add(1)).value.value_RexxObjectPtr;
        let thread = (*context).threadContext;
        ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(2)).value.value_CSTRING,
        );
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(3)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `SENDAWAITSEND(object, first, path, second)`: sends `first` to `object`
/// through the call's thread context, waits up to five seconds for a file at
/// `path`, then sends `second`, answering what `second` answered: a native
/// that calls back on both sides of a wait, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_await_send(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 6] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares four arguments.
    unsafe {
        let object = (*arguments.add(1)).value.value_RexxObjectPtr;
        let path = CStr::from_ptr((*arguments.add(3)).value.value_CSTRING);
        let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
        let thread = (*context).threadContext;
        ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(2)).value.value_CSTRING,
        );
        let _ = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            path.exists()
        });
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(4)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `NAPTHENSEND(object, message)`: sleeps a fifth of a second, then sends
/// `message` to `object` through the call's thread context, answering what
/// it answered: a callback made well after its call left its driver, for a
/// test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn nap_then_send(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    unsafe {
        let thread = (*context).threadContext;
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            (*arguments.add(1)).value.value_RexxObjectPtr,
            (*arguments.add(2)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `AWAITSENDTWICE(path, object, first, second)`: waits up to five seconds
/// for a file at `path`, then sends `first`, then `second`, to `object`
/// through the call's thread context, answering what `second` answered: a
/// native whose callbacks start when a test says, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn await_send_twice(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 6] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares four arguments.
    unsafe {
        let path = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING);
        let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
        let _ = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            path.exists()
        });
        let object = (*arguments.add(2)).value.value_RexxObjectPtr;
        let thread = (*context).threadContext;
        ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(3)).value.value_CSTRING,
        );
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            object,
            (*arguments.add(4)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `AWAITFILE(path)`: waits up to two seconds for a file at `path`, without
/// calling back, answering whether it appeared: a native that waits for
/// another thread, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn await_file_briefly(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 3] = [code::LOGICAL_T, code::CSTRING, ARGUMENT_TERMINATOR];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares one argument.
    unsafe {
        let path = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING);
        let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
        let appeared = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            path.exists()
        });
        (*arguments).value.value_logical_t = usize::from(appeared);
    }
    std::ptr::null_mut()
}

/// `NAPSIGNALAWAIT(signal, path)`: sleeps 300 ms, writes a file at `signal`,
/// then waits up to two seconds for a file at `path`, answering whether it
/// appeared: a native that blocks for a while before it says it is in
/// flight, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn nap_signal_await(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::LOGICAL_T,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    unsafe {
        let signal = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING);
        std::fs::write(&*signal.to_string_lossy(), "go").expect("the test's file is written");
        let path = CStr::from_ptr((*arguments.add(2)).value.value_CSTRING);
        let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
        let appeared = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            path.exists()
        });
        (*arguments).value.value_logical_t = usize::from(appeared);
    }
    std::ptr::null_mut()
}

/// `AWAITATTACHSEND(path, object, message)`: waits for a file at `path`,
/// then has a thread of its own attach to the interpreter through the
/// instance the call's thread context links, send `message` to `object`, and
/// detach, and waits for that thread: a callback from an attached thread
/// that starts when a test says, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn await_attach_send(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::LOGICAL_T,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments.
    let (instance, object, message) = unsafe {
        await_file_long(CStr::from_ptr((*arguments.add(1)).value.value_CSTRING));
        (
            (*(*context).threadContext).instance.expose_provenance(),
            (*arguments.add(2))
                .value
                .value_RexxObjectPtr
                .expose_provenance(),
            (*arguments.add(3)).value.value_CSTRING.expose_provenance(),
        )
    };
    let attached = std::thread::spawn(move || {
        let instance: *mut crate::layout::RexxInstance_ =
            std::ptr::with_exposed_provenance_mut(instance);
        let mut thread: *mut crate::layout::RexxThreadContext_ = std::ptr::null_mut();
        // SAFETY: the instance, the object and the message are live while the
        // calling native waits for this thread, as it does below; the context
        // `AttachThread` answers is live until `DetachThread`.
        unsafe {
            if ((*(*instance).functions).AttachThread)(instance, &raw mut thread) == 0 {
                return false;
            }
            ((*(*thread).functions).SendMessage0)(
                thread,
                std::ptr::with_exposed_provenance_mut(object),
                std::ptr::with_exposed_provenance(message),
            );
            ((*(*thread).functions).DetachThread)(thread);
        }
        true
    });
    let attached = attached.join().unwrap_or(false);
    // SAFETY: as above; the result slot is the first argument's.
    unsafe { (*arguments).value.value_logical_t = usize::from(attached) };
    std::ptr::null_mut()
}

/// Waits up to thirty seconds for a file at `path`, a bound only a test
/// whose file never appears reaches.
fn await_file_long(path: &CStr) {
    let path = std::path::PathBuf::from(path.to_string_lossy().into_owned());
    let _ = (0..3000).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        path.exists()
    });
}

/// `AWAITTHENSEND(path, object, message)`: waits for a file at `path`, then
/// sends `message` to `object` through the call's thread context, answering
/// what it answered: a native whose callback starts when a test says, for a
/// test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn await_then_send(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments.
    unsafe {
        await_file_long(CStr::from_ptr((*arguments.add(1)).value.value_CSTRING));
        let thread = (*context).threadContext;
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            (*arguments.add(2)).value.value_RexxObjectPtr,
            (*arguments.add(3)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `SIGNALAWAITSEND(signal, path, object, message)`: writes a file at
/// `signal`, then [`await_then_send`]'s `AWAITTHENSEND(path, object,
/// message)`: a native that says when it is in flight, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn signal_await_send(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 6] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares four arguments.
    unsafe {
        let signal = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING);
        std::fs::write(&*signal.to_string_lossy(), "go").expect("the test's file is written");
        await_file_long(CStr::from_ptr((*arguments.add(2)).value.value_CSTRING));
        let thread = (*context).threadContext;
        (*arguments).value.value_RexxObjectPtr = ((*(*thread).functions).SendMessage0)(
            thread,
            (*arguments.add(3)).value.value_RexxObjectPtr,
            (*arguments.add(4)).value.value_CSTRING,
        );
    }
    std::ptr::null_mut()
}

/// `SENDKEEPING(object, message)`: sends `message` to `object` through the
/// call's thread context with that context as a `.Pointer`, then sleeps half
/// a second outside any callback: a native whose context another call may
/// keep, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_keeping(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    unsafe {
        let thread = (*context).threadContext;
        let kept = ((*(*thread).functions).NewPointer)(thread, thread.cast());
        ((*(*thread).functions).SendMessage1)(
            thread,
            (*arguments.add(1)).value.value_RexxObjectPtr,
            (*arguments.add(2)).value.value_CSTRING,
            kept.cast(),
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
        (*arguments).value.value_RexxObjectPtr = std::ptr::null_mut();
    }
    std::ptr::null_mut()
}

/// `SENDTHROUGH(pointer, object, message)`: sends `message` to `object`
/// through the thread context `pointer`, which [`send_keeping`] handed out,
/// answering whether the send answered nothing: a callback through a context
/// another call kept, for a test.
///
/// # Safety
/// As [`send_then_await`], and `pointer` is a thread context whose call is
/// in flight.
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_through(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::LOGICAL_T,
        code::POINTER,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments,
    // and the caller guarantees the kept context.
    unsafe {
        let thread = (*arguments.add(1))
            .value
            .value_POINTER
            .cast::<crate::layout::RexxThreadContext_>();
        let answered = ((*(*thread).functions).SendMessage0)(
            thread,
            (*arguments.add(2)).value.value_RexxObjectPtr,
            (*arguments.add(3)).value.value_CSTRING,
        );
        (*arguments).value.value_logical_t = usize::from(answered.is_null());
    }
    std::ptr::null_mut()
}

/// `KEEPCALLCONTEXT(object, message)`: sends `message` to `object` through
/// the call's thread context with the call context as a `.Pointer`, then
/// sleeps half a second outside any callback: a native whose call context
/// another call may keep, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn keep_call_context(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    unsafe {
        let thread = (*context).threadContext;
        let kept = ((*(*thread).functions).NewPointer)(thread, context.cast());
        ((*(*thread).functions).SendMessage1)(
            thread,
            (*arguments.add(1)).value.value_RexxObjectPtr,
            (*arguments.add(2)).value.value_CSTRING,
            kept.cast(),
        );
        std::thread::sleep(std::time::Duration::from_millis(500));
        (*arguments).value.value_RexxObjectPtr = std::ptr::null_mut();
    }
    std::ptr::null_mut()
}

/// `SETTHROUGH(pointer, name, value)`: sets the variable `name` to `value`
/// through the call context `pointer`, which [`keep_call_context`] handed
/// out: a callback through a call context another call kept, for a test.
///
/// # Safety
/// As [`send_then_await`], and `pointer` is a call context whose call is in
/// flight.
#[doc(hidden)]
pub unsafe extern "C-unwind" fn set_through(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::REXX_OBJECT_PTR,
        code::POINTER,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments,
    // and the caller guarantees the kept context.
    unsafe {
        let kept = (*arguments.add(1))
            .value
            .value_POINTER
            .cast::<RexxCallContext_>();
        ((*(*kept).functions).SetContextVariable)(
            kept,
            (*arguments.add(2)).value.value_CSTRING,
            (*arguments.add(3)).value.value_RexxObjectPtr,
        );
        (*arguments).value.value_RexxObjectPtr = std::ptr::null_mut();
    }
    std::ptr::null_mut()
}

/// `NAPTHENSET(name, value)`: sleeps a fifth of a second, then sets the
/// variable `name` to `value` through the call's own context: a native
/// whose callback comes after its activity may have moved on, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn nap_then_set(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    unsafe {
        ((*(*context).functions).SetContextVariable)(
            context,
            (*arguments.add(1)).value.value_CSTRING,
            (*arguments.add(2)).value.value_RexxObjectPtr,
        );
        (*arguments).value.value_RexxObjectPtr = std::ptr::null_mut();
    }
    std::ptr::null_mut()
}

/// `FOREIGNINCALLBACK(object, message, other, message2)`: sends `message`
/// to `object` through the call's thread context while a thread of its own
/// sends `message2` to `other` through it a fifth of a second later, and
/// waits for that thread: a callback from a thread running no native call
/// while the call's own thread is inside a callback, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn foreign_in_callback(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 6] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares four arguments.
    // The other thread uses the context, the object and the message only
    // while this one waits for it, inside the call.
    unsafe {
        let thread = (*context).threadContext;
        let shared = thread.expose_provenance();
        let other = (*arguments.add(3))
            .value
            .value_RexxObjectPtr
            .expose_provenance();
        let message = (*arguments.add(4)).value.value_CSTRING.expose_provenance();
        let foreign = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let thread =
                std::ptr::with_exposed_provenance_mut::<crate::layout::RexxThreadContext_>(shared);
            ((*(*thread).functions).SendMessage0)(
                thread,
                std::ptr::with_exposed_provenance_mut(other),
                std::ptr::with_exposed_provenance(message),
            );
        });
        ((*(*thread).functions).SendMessage0)(
            thread,
            (*arguments.add(1)).value.value_RexxObjectPtr,
            (*arguments.add(2)).value.value_CSTRING,
        );
        foreign.join().expect("the sending thread");
        (*arguments).value.value_RexxObjectPtr = std::ptr::null_mut();
    }
    std::ptr::null_mut()
}

/// `FOREIGNTHEN(object, message, other, message2, after)`: [`foreign_in_callback`], and then,
/// through the call's thread context, `ClearCondition` where `after` is `CLEAR` or
/// `RaiseException0` of 40.1 where it is `RAISE`: a later member that would drop the 98.983 the
/// foreign callback left on the call, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn foreign_then(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 7] = [
        code::REXX_OBJECT_PTR,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `foreign_in_callback`'s, whose four arguments lead this signature's five;
    // `after` is a NUL-terminated string for the call.
    unsafe {
        foreign_in_callback(context, arguments);
        let thread = (*context).threadContext;
        match std::ffi::CStr::from_ptr((*arguments.add(5)).value.value_CSTRING).to_bytes() {
            b"CLEAR" => ((*(*thread).functions).ClearCondition)(thread),
            b"RAISE" => ((*(*thread).functions).RaiseException0)(thread, 40001),
            _ => {}
        }
    }
    std::ptr::null_mut()
}

/// `SENDFROMANOTHERTHREAD(object, message)`: sends `message` to `object`
/// through the call's thread context from a thread of its own, which it
/// waits for, answering whether the send answered nothing: a callback from
/// a thread running no native call, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn send_from_another_thread(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::LOGICAL_T,
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    // The other thread uses the context, the object and the message only
    // while this one waits for it, inside the call.
    unsafe {
        let thread = (*context).threadContext.expose_provenance();
        let object = (*arguments.add(1))
            .value
            .value_RexxObjectPtr
            .expose_provenance();
        let message = (*arguments.add(2)).value.value_CSTRING.expose_provenance();
        let answered = std::thread::spawn(move || {
            let thread =
                std::ptr::with_exposed_provenance_mut::<crate::layout::RexxThreadContext_>(thread);
            ((*(*thread).functions).SendMessage0)(
                thread,
                std::ptr::with_exposed_provenance_mut(object),
                std::ptr::with_exposed_provenance(message),
            )
            .addr()
        })
        .join()
        .expect("the sending thread");
        (*arguments).value.value_logical_t = usize::from(answered == 0);
    }
    std::ptr::null_mut()
}

/// Waits up to five seconds for a file at `path`, answering whether one
/// appeared.
fn await_file(path: &Path) -> bool {
    (0..500).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        path.exists()
    })
}

/// `HOLDCSTRING(string, path)`: keeps the address of its `CSTRING`
/// argument, waits up to five seconds for a file at `path`, and answers
/// whether one appeared and the bytes there are still the argument's: a
/// native holding a kept string across other activities' work, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn hold_c_string(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::LOGICAL_T,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    // The interpreter keeps the string's bytes, and their terminator, for as
    // long as the call is in flight.
    unsafe {
        let held = (*arguments.add(1)).value.value_CSTRING;
        let path = CStr::from_ptr((*arguments.add(2)).value.value_CSTRING);
        let path = PathBuf::from(path.to_string_lossy().into_owned());
        let copy = CStr::from_ptr(held).to_bytes_with_nul().to_vec();
        let appeared = await_file(&path);
        let same = copy
            .iter()
            .enumerate()
            .all(|(at, byte)| held.add(at).cast::<u8>().read_volatile() == *byte);
        (*arguments).value.value_logical_t = usize::from(appeared && same);
    }
    std::ptr::null_mut()
}

/// The keys `HOLDBUFFER` holds a buffer's storage for, and the keys whose
/// buffer `BUFFERCHANGED` says another activity has changed: a handshake
/// through a lock, so that ThreadSanitizer sees the change ordered before
/// the routine's access.
struct BufferHandshake {
    held: Vec<Vec<u8>>,
    changed: Vec<Vec<u8>>,
}

static BUFFER_HANDSHAKE: Mutex<BufferHandshake> = Mutex::new(
    Order::Leaf,
    BufferHandshake {
        held: Vec::new(),
        changed: Vec::new(),
    },
);

static BUFFER_CHANGED: std::sync::Condvar = std::sync::Condvar::new();

/// Waits up to five seconds for `BUFFERCHANGED(key)`, answering whether it
/// came, and ends `key`'s hold either way.
fn await_buffer_changed(key: &[u8]) -> bool {
    let mut handshake = BUFFER_HANDSHAKE.lock().wait_timeout_while(
        &BUFFER_CHANGED,
        std::time::Duration::from_secs(5),
        |handshake| !handshake.changed.iter().any(|k| k == key),
    );
    let changed = handshake.changed.iter().position(|k| k == key);
    if let Some(at) = changed {
        handshake.changed.swap_remove(at);
    }
    handshake.held.retain(|k| k != key);
    changed.is_some()
}

/// `HOLDBUFFER(buffer, key, mark)`: keeps the address and length
/// `MutableBufferData` and `MutableBufferLength` answer, says through
/// `BUFFERHELD(key)` that it holds them, waits up to five seconds for
/// `BUFFERCHANGED(key)`, then reads that many bytes from that address and
/// writes `mark` over its start, answering what it read, or `unawaited`
/// where `BUFFERCHANGED` did not come: a native holding a buffer's storage
/// across other activities' work, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn hold_buffer(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 5] = [
        code::REXX_OBJECT_PTR,
        code::REXX_MUTABLE_BUFFER_OBJECT,
        code::CSTRING,
        code::CSTRING,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares three arguments.
    // The interpreter keeps the storage at the address it answered for as
    // long as the call is in flight. The test changes the buffer only after
    // `BUFFERHELD` answers true, so the length answered is that storage's.
    unsafe {
        let buffer = (*arguments.add(1)).value.value_RexxMutableBufferObject;
        let key = CStr::from_ptr((*arguments.add(2)).value.value_CSTRING).to_bytes();
        let mark = CStr::from_ptr((*arguments.add(3)).value.value_CSTRING).to_bytes();
        let thread = (*context).threadContext;
        let functions = &*(*thread).functions;
        let data = (functions.MutableBufferData)(thread, buffer).cast::<u8>();
        let length = (functions.MutableBufferLength)(thread, buffer);
        BUFFER_HANDSHAKE.lock().held.push(key.to_vec());
        let read: Vec<u8> = if await_buffer_changed(key) {
            let read = (0..length).map(|at| data.add(at).read_volatile()).collect();
            for (at, byte) in mark.iter().take(length).enumerate() {
                data.add(at).write_volatile(*byte);
            }
            read
        } else {
            b"unawaited".to_vec()
        };
        (*arguments).value.value_RexxObjectPtr =
            (functions.NewString)(thread, read.as_ptr().cast(), read.len()).cast();
    }
    std::ptr::null_mut()
}

/// `BUFFERHELD(key)`: whether `HOLDBUFFER(, key)` holds its buffer's
/// storage, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn buffer_held(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 3] = [code::LOGICAL_T, code::CSTRING, ARGUMENT_TERMINATOR];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares one argument.
    unsafe {
        let key = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING).to_bytes();
        let held = BUFFER_HANDSHAKE.lock().held.iter().any(|k| k == key);
        (*arguments).value.value_logical_t = usize::from(held);
    }
    std::ptr::null_mut()
}

/// `BUFFERCHANGED(key)`: says to `HOLDBUFFER(, key)` that its buffer has
/// been changed, for a test.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn buffer_changed(
    _context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 3] = [code::REXX_OBJECT_PTR, code::CSTRING, ARGUMENT_TERMINATOR];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares one argument.
    let key = unsafe { CStr::from_ptr((*arguments.add(1)).value.value_CSTRING).to_bytes() };
    BUFFER_HANDSHAKE.lock().changed.push(key.to_vec());
    BUFFER_CHANGED.notify_all();
    std::ptr::null_mut()
}

/// `FINISHEDINPLACE(text, made)`: makes a buffer string of `made` bytes,
/// asks for its `StringData` before filling it with `x` through
/// `BufferStringData`, writing `text` over its start and finishing it at
/// `text`'s length, and answers what the first address then holds up to its
/// first NUL.
///
/// # Safety
/// As [`send_then_await`].
#[doc(hidden)]
pub unsafe extern "C-unwind" fn finished_in_place(
    context: *mut RexxCallContext_,
    arguments: *mut ValueDescriptor,
) -> *mut u16 {
    use crate::values::code;
    static SIGNATURE: [u16; 4] = [
        code::REXX_OBJECT_PTR,
        code::CSTRING,
        code::SIZE_T,
        ARGUMENT_TERMINATOR,
    ];
    if arguments.is_null() {
        return SIGNATURE.as_ptr().cast_mut();
    }
    // SAFETY: as `send_then_await`'s; `SIGNATURE` declares two arguments.
    // The buffer string is written up to the length it was made at, and the
    // early address is read no further than the NUL the interpreter keeps
    // after it.
    unsafe {
        let text = CStr::from_ptr((*arguments.add(1)).value.value_CSTRING).to_bytes();
        let made = (*arguments.add(2)).value.value_size_t.max(text.len());
        let thread = (*context).threadContext;
        let functions = &*(*thread).functions;
        let string = (functions.NewBufferString)(thread, made);
        let early = (functions.StringData)(thread, string.cast());
        let data = (functions.BufferStringData)(thread, string).cast::<u8>();
        data.write_bytes(b'x', made);
        data.copy_from_nonoverlapping(text.as_ptr(), text.len());
        (functions.FinishBufferString)(thread, string, text.len());
        let read = CStr::from_ptr(early).to_bytes();
        (*arguments).value.value_RexxObjectPtr =
            (functions.NewString)(thread, read.as_ptr().cast(), read.len()).cast();
    }
    std::ptr::null_mut()
}

/// A library read from an in-memory package entry whose loader registers a
/// direct command handler for the environment `TESTED` that answers its
/// command, for a test that drives the interpreter's handler table without a
/// shared object.
#[doc(hidden)]
#[cfg(unix)]
#[must_use]
pub fn registering_library() -> Library {
    let entry = RexxPackageEntry {
        size: 0,
        api_version: 0,
        required_version: 0,
        package_name: std::ptr::null(),
        package_version: std::ptr::null(),
        loader: Some(register_tested_handler),
        unloader: None,
        routines: std::ptr::null_mut(),
        methods: std::ptr::null_mut(),
    };
    // SAFETY: the entry names no table and no string, and its loader is a
    // `RexxPackageLoader`.
    unsafe { library_of(&entry, libloading::os::unix::Library::this().into(), "") }
        .expect("an entry asking for no version is accepted")
        .expect("an entry is a package")
}

/// [`registering_library`]'s loader.
///
/// # Safety
/// `thread` is a thread context a live `ThreadContext` handed out, with a
/// native call in flight.
#[cfg(unix)]
unsafe extern "C-unwind" fn register_tested_handler(thread: *mut RexxThreadContext_) {
    /// Answers its command.
    unsafe extern "C-unwind" fn answering(
        _context: *mut RexxExitContext_,
        _address: RexxStringObject,
        command: RexxStringObject,
    ) -> RexxObjectPtr {
        command.cast()
    }
    // SAFETY: the caller guarantees the thread context, which links its
    // instance and that instance's table; the name is a literal and the
    // handler has the direct type.
    unsafe {
        let instance = (*thread).instance;
        #[expect(
            clippy::as_conversions,
            reason = "a function item has no method that answers its address"
        )]
        let handler = answering as *mut c_void;
        ((*(*instance).functions).AddCommandEnvironment)(
            instance,
            c"TESTED".as_ptr(),
            handler,
            DIRECT_COMMAND_ENVIRONMENT,
        );
    }
}

/// A library with no tables whose package entry declares `loader` and
/// `unloader`, for a caller that needs hooks without a shared object.
#[cfg(test)]
#[cfg(unix)]
pub(crate) fn hooked_library(
    loader: Option<PackageHook>,
    unloader: Option<PackageHook>,
) -> Library {
    Library {
        name: None,
        version: None,
        methods: Vec::new(),
        routines: Vec::new(),
        loader,
        unloader,
        mapping: Mapping::new(Some(libloading::os::unix::Library::this().into())),
        thread: None,
    }
}

/// One row of an extension's routine table, copied out of the library.
///
/// Shaped as [`NativeMethodEntry`] and for the same reason.
#[derive(Debug, PartialEq, Eq)]
pub struct NativeRoutineEntry {
    /// `ROUTINE_TYPED_STYLE` or `ROUTINE_CLASSIC_STYLE`; never zero, which is
    /// the terminator.
    pub style: c_int,
    pub name: Vec<u8>,
    entry_point: *mut c_void,
    mapping: Arc<Mapping>,
}

impl NativeRoutineEntry {
    /// Whether the row carries an address.
    #[must_use]
    pub fn has_entry_point(&self) -> bool {
        !self.entry_point.is_null()
    }

    /// A `ROUTINE_CLASSIC_STYLE` row held for one call of the classic
    /// `RexxFunctionHandler` it names, which keeps the library open until the
    /// hold drops; `None` for any other row and for a closed library.
    #[must_use]
    pub fn held_classic(&self) -> Option<HeldClassic> {
        if self.style != ROUTINE_CLASSIC_STYLE {
            return None;
        }
        let held = Held::new(&self.mapping, || {
            if !self.mapping.is_open() {
                return None;
            }
            // SAFETY: `REXX_CLASSIC_ROUTINE` fills a classic row with a
            // `RexxFunctionHandler`, in a mapping this hold, counted before
            // `open` was read, keeps open for every call made through it.
            unsafe { ClassicEntry::new(self.entry_point) }
        });
        held.stub.is_some().then_some(HeldClassic { held })
    }

    /// The row's address as the typed stub it names, or `None` for a row that
    /// carries none, for a row of any style but `ROUTINE_TYPED_STYLE`, and for
    /// a row whose library has been closed.
    ///
    /// A style that is neither classic nor typed is therefore refused as an
    /// unreadable signature, where any non-classic row is called as a typed
    /// routine.
    fn stub(&self) -> Option<NativeRoutine> {
        if self.entry_point.is_null()
            || self.style != ROUTINE_TYPED_STYLE
            || !self.mapping.is_open()
        {
            return None;
        }
        // SAFETY: the row is `ROUTINE_TYPED_STYLE`, which `REXX_TYPED_ROUTINE`
        // fills with the stub the `RexxRoutineN` macro generated, whose C
        // signature is `NativeRoutine`'s, under the same D5 argument as `NativeMethodEntry::stub`.
        Some(unsafe { std::mem::transmute::<*mut c_void, NativeRoutine>(self.entry_point) })
    }

    /// The row held for one call, as [`NativeMethodEntry::held`] holds one.
    #[must_use]
    pub fn held(&self) -> HeldRoutine {
        HeldRoutine {
            style: self.style,
            held: Held::new(&self.mapping, || self.stub()),
        }
    }
}

/// A row's stub held for one call, which may run with the baton released:
/// counted as a call in flight until it drops, so a close leaves the mapping
/// open until then, and holding no state of the interpreter's.
struct Held<S> {
    stub: Option<S>,
    mapping: Arc<Mapping>,
}

impl<S> Held<S> {
    /// Counts the call, then resolves its stub with `stub`, which answers
    /// `None` for a closed mapping: counted first, a close that has not yet
    /// cleared `open` sees the call and refuses.
    fn new(mapping: &Arc<Mapping>, stub: impl FnOnce() -> Option<S>) -> Held<S> {
        mapping.calls.fetch_add(1, Ordering::SeqCst);
        Held {
            stub: stub(),
            mapping: Arc::clone(mapping),
        }
    }
}

impl<S> Drop for Held<S> {
    fn drop(&mut self) {
        self.mapping.calls.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A method row held for one call ([`NativeMethodEntry::held`]).
pub struct HeldMethod {
    held: Held<NativeMethod>,
}

impl HeldMethod {
    /// The type signature the stub publishes, terminator excluded, or `None`
    /// where the row carries no address, the stub answers no array, or no
    /// terminator appears in the first `limit` words.
    ///
    /// At most `limit - 1` words are answered, which is what bounds the
    /// descriptor array the caller fills from them.
    #[inline(always)]
    pub(crate) fn signature(&self, context: &MethodContext<'_>, limit: usize) -> Option<Signature> {
        let stub = self.held.stub?;
        // SAFETY: `stub` is the address the extension's own method table gave
        // for this row, resolved in an open mapping that this hold keeps
        // open, and `context` is live for the borrow.
        unsafe { signature_of(stub, context.as_ptr(), limit) }
    }

    /// Call the stub with `arguments`, which it reads and writes its result
    /// into, and answer element zero read as `result` says, or `None` where
    /// `result` is. A row with no address calls nothing.
    ///
    /// The array is published on `context` for the call and taken off again
    /// afterwards, because it does not outlive this function.
    pub(crate) fn call(
        &self,
        context: &MethodContext<'_>,
        arguments: &mut [ValueDescriptor; MAX_NATIVE_ARGUMENTS],
        result: Option<ResultRead>,
    ) -> Option<Written> {
        let pointer = context.as_ptr();
        // SAFETY: `pointer` addresses the live struct `context` borrows, and
        // naming a field's address reads and writes nothing.
        let published = unsafe { &raw mut (*pointer).arguments };
        // SAFETY: as `signature`, and `published` is `pointer`'s own field.
        unsafe { call_stub(self.held.stub, pointer, published, arguments, result) }
    }
}

/// A classic routine row held for one call ([`NativeRoutineEntry::held_classic`]).
pub struct HeldClassic {
    held: Held<ClassicEntry>,
}

impl HeldClassic {
    /// [`ClassicEntry::call_function`] of the held row, its library open for
    /// the call.
    #[must_use]
    pub fn call_function(
        &self,
        name: &[u8],
        arguments: &[Option<&[u8]>],
        queue: &[u8],
    ) -> Option<ClassicResult<usize>> {
        let entry = self.held.stub?;
        entry.call_function(name, arguments, queue)
    }
}

/// A routine row held for one call ([`NativeRoutineEntry::held`]).
pub struct HeldRoutine {
    /// The row's `style`.
    pub style: c_int,
    held: Held<NativeRoutine>,
}

impl HeldRoutine {
    /// [`HeldMethod::signature`] for a routine's stub. A row of any style but
    /// [`ROUTINE_TYPED_STYLE`] publishes none, since its address is a
    /// function of another signature.
    #[inline(always)]
    pub(crate) fn signature(&self, context: &CallContext<'_>, limit: usize) -> Option<Signature> {
        let stub = self.held.stub?;
        // SAFETY: as `HeldMethod::signature`; `stub` answers only for a typed
        // row.
        unsafe { signature_of(stub, context.as_ptr(), limit) }
    }

    /// [`HeldMethod::call`] for a routine's stub, which calls nothing for a
    /// row [`HeldRoutine::signature`] publishes nothing for.
    pub(crate) fn call(
        &self,
        context: &CallContext<'_>,
        arguments: &mut [ValueDescriptor; MAX_NATIVE_ARGUMENTS],
        result: Option<ResultRead>,
    ) -> Option<Written> {
        let pointer = context.as_ptr();
        // SAFETY: as `HeldMethod::call`.
        let published = unsafe { &raw mut (*pointer).arguments };
        // SAFETY: as `HeldMethod::call`; `stub` answers only for a typed row.
        unsafe { call_stub(self.held.stub, pointer, published, arguments, result) }
    }
}

/// The entry point of a classic handler: a `RexxFunctionHandler`, `RexxSubcomHandler` or
/// `RexxExitHandler`, as its registry declares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassicEntry(std::ptr::NonNull<c_void>);

// SAFETY: the address names code mapped for every call made through it (`new`), which any
// thread may call: a registered handler's library is never closed, and a package's classic
// row is called only through a `HeldClassic`, which keeps its mapping open for the call.
unsafe impl Send for ClassicEntry {}
// SAFETY: as `Send`; the address is never written through.
unsafe impl Sync for ClassicEntry {}

impl ClassicEntry {
    /// The entry at `address`, or `None` for null.
    ///
    /// # Safety
    /// A non-null `address` is the entry point of a handler of the C signature the registry it
    /// is registered in declares, mapped for every call made through the entry.
    #[must_use]
    pub unsafe fn new(address: *mut c_void) -> Option<ClassicEntry> {
        std::ptr::NonNull::new(address).map(ClassicEntry)
    }

    /// The address, as the C API hands an entry point back.
    #[must_use]
    pub fn address(self) -> *mut c_void {
        self.0.as_ptr()
    }

    /// Calls a `RexxFunctionHandler` with `name`, `arguments` (`None` an omitted one) and the
    /// current queue's name: each string NUL-terminated beyond its length, and the result in
    /// a `DEFRXSTRING` buffer the handler may replace with a block `free` releases. `None`
    /// where a `RexxCallBack` the handler made ended it, unwinding through it, with the
    /// condition or `EXIT` kept by the host.
    #[must_use]
    pub fn call_function(
        self,
        name: &[u8],
        arguments: &[Option<&[u8]>],
        queue: &[u8],
    ) -> Option<ClassicResult<usize>> {
        let name = terminated(name);
        let queue = terminated(queue);
        let held: Vec<Option<Vec<u8>>> = arguments
            .iter()
            .map(|argument| argument.map(terminated))
            .collect();
        let argv: Vec<CONSTRXSTRING> = held
            .iter()
            .map(|argument| match argument {
                Some(bytes) => CONSTRXSTRING {
                    strlength: bytes.len() - 1,
                    strptr: bytes.as_ptr().cast(),
                },
                None => CONSTRXSTRING {
                    strlength: 0,
                    strptr: std::ptr::null(),
                },
            })
            .collect();
        let mut buffer = [0u8; DEFAULT_RESULT_BUFFER];
        let mut result = RXSTRING {
            strlength: buffer.len(),
            strptr: buffer.as_mut_ptr().cast(),
        };
        // SAFETY: `new`'s caller guaranteed a `RexxFunctionHandler`, mapped for
        // the process's life. Every string is NUL-terminated and outlives the call, `argv`
        // holds `arguments.len()` elements, and `result` addresses a buffer of its length.
        let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            let handler = std::mem::transmute::<*mut c_void, FunctionHandler>(self.address());
            handler(
                name.as_ptr().cast(),
                argv.len(),
                argv.as_ptr().cast_mut(),
                queue.as_ptr().cast(),
                &raw mut result,
            )
        }));
        let rc = match called {
            Ok(rc) => rc,
            Err(payload) if payload.is::<crate::ffi::Thrown>() => return None,
            Err(payload) => std::panic::resume_unwind(payload),
        };
        // SAFETY: the handler left `result` addressing `buffer` or a block of its own.
        let value = unsafe { take_result(&result, buffer.as_mut_ptr()) };
        Some(ClassicResult { rc, value })
    }

    /// Calls a `RexxSubcomHandler` with `command`, answering its return code,
    /// its flags and its result.
    #[must_use]
    pub fn call_subcom(self, command: &[u8]) -> (ClassicResult<c_int>, u16) {
        let command = terminated(command);
        let argument = CONSTRXSTRING {
            strlength: command.len() - 1,
            strptr: command.as_ptr().cast(),
        };
        let mut flags: u16 = 0;
        let mut buffer = [0u8; DEFAULT_RESULT_BUFFER];
        let mut result = RXSTRING {
            strlength: buffer.len(),
            strptr: buffer.as_mut_ptr().cast(),
        };
        // SAFETY: `new`'s caller guaranteed a `RexxSubcomHandler`, mapped for the
        // process's life. The command is NUL-terminated and outlives the call, and `result`
        // addresses a buffer of its length.
        let rc = unsafe {
            let handler = std::mem::transmute::<*mut c_void, SubcomHandler>(self.address());
            handler(
                (&raw const argument).cast_mut(),
                &raw mut flags,
                &raw mut result,
            )
        };
        // SAFETY: the handler left `result` addressing `buffer` or a block of its own.
        let value = unsafe { take_result(&result, buffer.as_mut_ptr()) };
        (ClassicResult { rc, value }, flags)
    }
}

/// `DEFRXSTRING`, the result buffer a classic handler is handed.
const DEFAULT_RESULT_BUFFER: usize = 256;

/// `RexxFunctionHandler`. It may unwind as a [`Stub`] may.
type FunctionHandler = crate::layout::RexxFunctionHandler;

/// `RexxSubcomHandler`.
type SubcomHandler = crate::layout::RexxSubcomHandler;

/// A classic handler's return code and result, `None` where it left a null `strptr`.
#[derive(Debug, PartialEq, Eq)]
pub struct ClassicResult<R> {
    pub rc: R,
    pub value: Option<Vec<u8>>,
}

fn terminated(bytes: &[u8]) -> Vec<u8> {
    let mut held = Vec::with_capacity(bytes.len() + 1);
    held.extend_from_slice(bytes);
    held.push(0);
    held
}

/// The bytes `result` holds, releasing a block the handler put in place of `buffer`.
///
/// # Safety
/// A non-null `result.strptr` is `buffer` or a `malloc` block, holding `strlength` bytes.
unsafe fn take_result(result: &RXSTRING, buffer: *mut u8) -> Option<Vec<u8>> {
    if result.strptr.is_null() {
        return None;
    }
    // SAFETY: the caller's guarantee.
    let value = unsafe { std::slice::from_raw_parts(result.strptr.cast::<u8>(), result.strlength) }
        .to_vec();
    if result.strptr.cast::<u8>() != buffer {
        // SAFETY: a block of the handler's own, which the API releases.
        unsafe { libc::free(result.strptr.cast()) };
    }
    Some(value)
}

/// `RexxContextExitHandler`: an exit an embedding names in
/// `RexxCreateInterpreter`'s `DIRECT_EXITS` option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextExit(std::ptr::NonNull<c_void>);

// SAFETY: as `ClassicEntry`'s: the address names code the embedding keeps mapped while an
// interpreter may call it.
unsafe impl Send for ContextExit {}
// SAFETY: as `Send`; the address is never written through.
unsafe impl Sync for ContextExit {}

impl ContextExit {
    /// The handler at `address`, or `None` for null.
    ///
    /// # Safety
    /// A non-null `address` is a `RexxContextExitHandler`, mapped for as long as an interpreter
    /// may call it.
    #[must_use]
    pub unsafe fn new(address: *mut c_void) -> Option<ContextExit> {
        std::ptr::NonNull::new(address).map(ContextExit)
    }
}

/// A system exit's handler: a classic
/// `RexxExitHandler` a registration resolved, or a context handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitHandler {
    Registered(ClassicEntry),
    Context(ContextExit),
}

/// The exit function codes.
pub mod exit_code {
    use std::ffi::c_int;

    /// `RXENDLST`.
    pub const END: c_int = 0;
    /// `RXFNC`.
    pub const FNC: c_int = 2;
    /// `RXCMD`.
    pub const CMD: c_int = 3;
    /// `RXMSQ`.
    pub const MSQ: c_int = 4;
    /// `RXSIO`.
    pub const SIO: c_int = 5;
    /// `RXHLT`.
    pub const HLT: c_int = 7;
    /// `RXTRC`.
    pub const TRC: c_int = 8;
    /// `RXINI`.
    pub const INI: c_int = 9;
    /// `RXTER`.
    pub const TER: c_int = 10;
    /// `RXEXF`.
    pub const EXF: c_int = 12;
    /// `RXNOVAL`.
    pub const NOVAL: c_int = 13;
    /// `RXVALUE`.
    pub const VALUE: c_int = 14;
    /// `RXOFNC`.
    pub const OFNC: c_int = 15;
    /// `RXNOOFEXITS`: one more than the largest code.
    pub const COUNT: usize = 16;

    /// The name `Error_System_service_service` reports for `code`.
    #[must_use]
    pub fn name(code: c_int) -> &'static str {
        match code {
            FNC => "RXFNC",
            CMD => "RXCMD",
            MSQ => "RXMSQ",
            SIO => "RXSIO",
            HLT => "RXHLT",
            TRC => "RXTRC",
            INI => "RXINI",
            TER => "RXTER",
            EXF => "RXEXF",
            NOVAL => "RXNOVAL",
            VALUE => "RXVALUE",
            OFNC => "RXOFNC",
            _ => "",
        }
    }
}

/// One exit call's inputs, by the block it fills. `O` is an object as
/// the caller holds it: an object-valued block carries it as a handle.
#[derive(Debug)]
pub enum ExitRequest<'a, O> {
    /// `RXFNC`/`RXFNCCAL`: each argument a string, `None` an omitted one.
    Function {
        name: &'a [u8],
        subroutine: bool,
        queue: &'a [u8],
        arguments: &'a [Option<&'a [u8]>],
    },
    /// `RXOFNC`/`RXOFNCCAL`, or with `scripting` `RXEXF`/`RXEXFCAL`.
    ObjectFunction {
        scripting: bool,
        name: &'a [u8],
        subroutine: bool,
        arguments: Vec<O>,
    },
    /// `RXCMD`/`RXCMDHST`.
    Command {
        address: &'a [u8],
        command: &'a [u8],
    },
    /// `RXMSQ`/`RXMSQPLL`.
    Pull,
    /// `RXMSQ`/`RXMSQPSH`.
    Push { line: &'a [u8], lifo: bool },
    /// `RXMSQ`/`RXMSQSIZ`.
    QueueSize,
    /// `RXMSQ`/`RXMSQNAM`.
    QueueName { name: &'a [u8] },
    /// `RXSIO`/`RXSIOSAY`.
    Say { line: &'a [u8] },
    /// `RXSIO`/`RXSIOTRC`.
    Trace { line: &'a [u8] },
    /// `RXSIO`/`RXSIOTRD`.
    TerminalRead,
    /// `RXSIO`/`RXSIODTR`.
    DebugRead,
    /// `RXHLT`/`RXHLTTST`.
    HaltTest,
    /// `RXHLT`/`RXHLTCLR`.
    HaltClear,
    /// `RXTRC`/`RXTRCTST`.
    TraceTest,
    /// `RXINI`/`RXINIEXT`.
    Initialization,
    /// `RXTER`/`RXTEREXT`.
    Termination,
    /// `RXNOVAL`/`RXNOVALCALL`.
    Novalue { name: O },
    /// `RXVALUE`/`RXVALUECALL`.
    Value { selector: O, name: O, value: O },
}

impl<'a, O> ExitRequest<'a, O> {
    /// The function and subfunction codes.
    #[must_use]
    pub fn codes(&self) -> (c_int, c_int) {
        use exit_code::{CMD, EXF, FNC, HLT, INI, MSQ, NOVAL, OFNC, SIO, TER, TRC, VALUE};
        match self {
            ExitRequest::Function { .. } => (FNC, 1),
            ExitRequest::ObjectFunction { scripting, .. } => {
                (if *scripting { EXF } else { OFNC }, 1)
            }
            ExitRequest::Command { .. } => (CMD, 1),
            ExitRequest::Pull => (MSQ, 1),
            ExitRequest::Push { .. } => (MSQ, 2),
            ExitRequest::QueueSize => (MSQ, 3),
            ExitRequest::QueueName { .. } => (MSQ, 20),
            ExitRequest::Say { .. } => (SIO, 1),
            ExitRequest::Trace { .. } => (SIO, 2),
            ExitRequest::TerminalRead => (SIO, 3),
            ExitRequest::DebugRead => (SIO, 4),
            ExitRequest::HaltClear => (HLT, 1),
            ExitRequest::HaltTest => (HLT, 2),
            ExitRequest::TraceTest => (TRC, 1),
            ExitRequest::Initialization => (INI, 1),
            ExitRequest::Termination => (TER, 1),
            ExitRequest::Novalue { .. } => (NOVAL, 1),
            ExitRequest::Value { .. } => (VALUE, 1),
        }
    }

    /// The same request with each object converted by `convert`.
    pub fn map<P>(self, mut convert: impl FnMut(O) -> P) -> ExitRequest<'a, P> {
        match self {
            ExitRequest::Function {
                name,
                subroutine,
                queue,
                arguments,
            } => ExitRequest::Function {
                name,
                subroutine,
                queue,
                arguments,
            },
            ExitRequest::ObjectFunction {
                scripting,
                name,
                subroutine,
                arguments,
            } => ExitRequest::ObjectFunction {
                scripting,
                name,
                subroutine,
                arguments: arguments.into_iter().map(convert).collect(),
            },
            ExitRequest::Command { address, command } => ExitRequest::Command { address, command },
            ExitRequest::Pull => ExitRequest::Pull,
            ExitRequest::Push { line, lifo } => ExitRequest::Push { line, lifo },
            ExitRequest::QueueSize => ExitRequest::QueueSize,
            ExitRequest::QueueName { name } => ExitRequest::QueueName { name },
            ExitRequest::Say { line } => ExitRequest::Say { line },
            ExitRequest::Trace { line } => ExitRequest::Trace { line },
            ExitRequest::TerminalRead => ExitRequest::TerminalRead,
            ExitRequest::DebugRead => ExitRequest::DebugRead,
            ExitRequest::HaltTest => ExitRequest::HaltTest,
            ExitRequest::HaltClear => ExitRequest::HaltClear,
            ExitRequest::TraceTest => ExitRequest::TraceTest,
            ExitRequest::Initialization => ExitRequest::Initialization,
            ExitRequest::Termination => ExitRequest::Termination,
            ExitRequest::Novalue { name } => ExitRequest::Novalue {
                name: convert(name),
            },
            ExitRequest::Value {
                selector,
                name,
                value,
            } => {
                let selector = convert(selector);
                let name = convert(name);
                ExitRequest::Value {
                    selector,
                    name,
                    value: convert(value),
                }
            }
        }
    }
}

/// What a handler that answered `RXEXIT_HANDLED` left in its block.
#[derive(Debug, Default)]
pub struct ExitReply<O> {
    /// The block's flag word, its first bit field in bit 0: `rxfferr`, `rxffnfnd`; `rxfcfail`,
    /// `rxfcerr`; `rxfhhalt`; `rxftrace`.
    pub flags: u32,
    /// The string it returned, `None` where it left a null pointer.
    pub text: Option<Vec<u8>>,
    /// The object it returned.
    pub object: O,
    /// `rxmsq_size`.
    pub size: usize,
}

/// How an exit call ended.
#[derive(Debug)]
pub enum ExitOutcome<O> {
    /// `RXEXIT_HANDLED`.
    Handled(ExitReply<O>),
    /// `RXEXIT_NOT_HANDLED`, or any other positive return code.
    NotHandled,
    /// `RXEXIT_RAISE_ERROR`, or any other negative return code.
    Failed,
    /// A `Throw` member of its context unwound it, its condition recorded.
    Unwound,
}

impl<O> ExitOutcome<O> {
    /// The same outcome with its object converted by `convert`.
    pub fn map<P>(self, convert: impl FnOnce(O) -> P) -> ExitOutcome<P> {
        match self {
            ExitOutcome::Handled(reply) => ExitOutcome::Handled(ExitReply {
                flags: reply.flags,
                text: reply.text,
                object: convert(reply.object),
                size: reply.size,
            }),
            ExitOutcome::NotHandled => ExitOutcome::NotHandled,
            ExitOutcome::Failed => ExitOutcome::Failed,
            ExitOutcome::Unwound => ExitOutcome::Unwound,
        }
    }
}

/// `RexxExitHandler`.
type ExitFunction = crate::layout::RexxExitHandler;

/// `RexxContextExitHandler`.
type ContextExitFunction = crate::layout::RexxContextExitHandler;

impl ExitHandler {
    /// Calls the handler with `request`'s block, or
    /// a context handler with `exit`; answers how it ended
    /// and what it wrote back. Each string it is handed is NUL-terminated beyond its length,
    /// and a result buffer is `DEFRXSTRING` bytes, which it may replace with a block `free`
    /// releases.
    pub(crate) fn call(
        self,
        exit: *mut RexxExitContext_,
        request: ExitRequest<'_, RexxObjectPtr>,
    ) -> ExitOutcome<RexxObjectPtr> {
        let (code, subcode) = request.codes();
        let mut buffer = vec![0u8; DEFAULT_RESULT_BUFFER];
        let at = buffer.as_mut_ptr();
        let returned = |length: usize| RXSTRING {
            strlength: length,
            strptr: at.cast(),
        };
        let string = |bytes: &[u8]| CONSTRXSTRING {
            strlength: bytes.len() - 1,
            strptr: bytes.as_ptr().cast(),
        };
        let mut reply = ExitReply {
            flags: 0,
            text: None,
            object: std::ptr::null_mut(),
            size: 0,
        };
        let rc = match request {
            ExitRequest::Function {
                name,
                subroutine,
                queue,
                arguments,
            } => {
                let name = terminated(name);
                let queue = terminated(queue);
                let held: Vec<Option<Vec<u8>>> = arguments
                    .iter()
                    .map(|argument| argument.map(terminated))
                    .collect();
                let mut argv: Vec<CONSTRXSTRING> = held
                    .iter()
                    .map(|argument| match argument {
                        Some(bytes) => string(bytes),
                        None => CONSTRXSTRING {
                            strlength: 0,
                            strptr: std::ptr::null(),
                        },
                    })
                    .collect();
                argv.reserve(1);
                let mut block = RXFNCCAL_PARM {
                    rxfnc_flags: if subroutine { 1 << RXFFSUB_BIT } else { 0 },
                    rxfnc_name: name.as_ptr().cast(),
                    rxfnc_namel: short_length(&name),
                    rxfnc_que: queue.as_ptr().cast(),
                    rxfnc_quel: short_length(&queue),
                    rxfnc_argc: u16::try_from(argv.len()).unwrap_or(u16::MAX),
                    rxfnc_argv: argv.as_mut_ptr(),
                    rxfnc_retc: returned(DEFAULT_RESULT_BUFFER),
                };
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                reply.flags = block.rxfnc_flags;
                // SAFETY: the handler left `rxfnc_retc` addressing `buffer` or a block of its own.
                reply.text = unsafe { take_result(&block.rxfnc_retc, at) };
                rc
            }
            ExitRequest::ObjectFunction {
                name,
                subroutine,
                mut arguments,
                ..
            } => {
                let name = terminated(name);
                let mut block = RXOFNCCAL_PARM {
                    rxfnc_flags: if subroutine { 1 << RXFFSUB_BIT } else { 0 },
                    rxfnc_name: string(&name),
                    rxfnc_argc: arguments.len(),
                    rxfnc_argv: arguments.as_mut_ptr(),
                    rxfnc_retc: std::ptr::null_mut(),
                };
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                reply.flags = block.rxfnc_flags;
                reply.object = block.rxfnc_retc;
                rc
            }
            ExitRequest::Command { address, command } => {
                let address = terminated(address);
                let command = terminated(command);
                let mut block = RXCMDHST_PARM {
                    rxcmd_flags: 0,
                    rxcmd_address: address.as_ptr().cast(),
                    rxcmd_addressl: short_length(&address),
                    rxcmd_dll: std::ptr::null(),
                    rxcmd_dll_len: 0,
                    rxcmd_command: string(&command),
                    rxcmd_retc: returned(DEFAULT_RESULT_BUFFER),
                };
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                reply.flags = block.rxcmd_flags;
                // SAFETY: as for a function's result.
                reply.text = unsafe { take_result(&block.rxcmd_retc, at) };
                rc
            }
            ExitRequest::Pull
            | ExitRequest::TerminalRead
            | ExitRequest::DebugRead
            | ExitRequest::QueueName { .. } => {
                let mut block = match request {
                    ExitRequest::QueueName { name } => {
                        if name.len() >= buffer.len() {
                            buffer.resize(name.len() + 1, 0);
                        }
                        buffer[..name.len()].copy_from_slice(name);
                        RXSTRING {
                            strlength: name.len(),
                            strptr: buffer.as_mut_ptr().cast(),
                        }
                    }
                    _ => returned(DEFAULT_RESULT_BUFFER),
                };
                let at = block.strptr.cast::<u8>();
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                // SAFETY: as for a function's result.
                reply.text = unsafe { take_result(&block, at) };
                rc
            }
            ExitRequest::Push { line, lifo } => {
                let line = terminated(line);
                let mut block = RXMSQPSH_PARM {
                    rxmsq_flags: u32::from(lifo) << RXFMLIFO_BIT,
                    rxmsq_value: string(&line),
                };
                self.invoke(exit, code, subcode, (&raw mut block).cast())
            }
            ExitRequest::QueueSize => {
                let mut size: usize = 0;
                let rc = self.invoke(exit, code, subcode, (&raw mut size).cast());
                reply.size = size;
                rc
            }
            ExitRequest::Say { line } | ExitRequest::Trace { line } => {
                let line = terminated(line);
                let mut block = RXSIOSAY_PARM {
                    rxsio_string: string(&line),
                };
                self.invoke(exit, code, subcode, (&raw mut block).cast())
            }
            ExitRequest::HaltTest | ExitRequest::HaltClear | ExitRequest::TraceTest => {
                let mut flags: ExitFlags = 0;
                let rc = self.invoke(exit, code, subcode, (&raw mut flags).cast());
                reply.flags = flags;
                rc
            }
            ExitRequest::Initialization | ExitRequest::Termination => {
                self.invoke(exit, code, subcode, std::ptr::null_mut())
            }
            ExitRequest::Novalue { name } => {
                let mut block = RXVARNOVALUE_PARM {
                    variable_name: name.cast(),
                    value: std::ptr::null_mut(),
                };
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                reply.object = block.value;
                rc
            }
            ExitRequest::Value {
                selector,
                name,
                value,
            } => {
                let mut block = RXVALCALL_PARM {
                    selector: selector.cast(),
                    variable_name: name.cast(),
                    value,
                };
                let rc = self.invoke(exit, code, subcode, (&raw mut block).cast());
                reply.object = block.value;
                rc
            }
        };
        match rc {
            None => ExitOutcome::Unwound,
            Some(0) => ExitOutcome::Handled(reply),
            Some(rc) if rc < 0 => ExitOutcome::Failed,
            Some(_) => ExitOutcome::NotHandled,
        }
    }

    /// Calls the handler with the codes and `block`, answering its return code, or `None`
    /// where a `Throw` member unwound it.
    fn invoke(
        self,
        exit: *mut RexxExitContext_,
        code: c_int,
        subcode: c_int,
        block: *mut c_void,
    ) -> Option<c_int> {
        // SAFETY: a `Registered` entry is a `RexxExitHandler` and a `Context` one a
        // `RexxContextExitHandler`, as their constructors' callers guaranteed, mapped while an
        // interpreter may call them. `block` addresses the parameter block of the kind `code`
        // and `subcode` name, live for the call, or is null where that kind has none; `exit`
        // is the call's live exit context.
        let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            match self {
                ExitHandler::Registered(entry) => {
                    let handler = std::mem::transmute::<*mut c_void, ExitFunction>(entry.address());
                    handler(code, subcode, block.cast())
                }
                ExitHandler::Context(handler) => {
                    let handler =
                        std::mem::transmute::<*mut c_void, ContextExitFunction>(handler.0.as_ptr());
                    handler(exit, code, subcode, block.cast())
                }
            }
        }));
        match called {
            Ok(rc) => Some(rc),
            Err(payload) if payload.is::<crate::ffi::Thrown>() => None,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

/// A terminated string's length as a block's `unsigned short` length member.
fn short_length(terminated: &[u8]) -> u16 {
    u16::try_from(terminated.len() - 1).unwrap_or(u16::MAX)
}

/// Libraries a classic registration loaded, held open for the process's life: an entry point
/// resolved from one is never invalidated.
static CLASSIC_LIBRARIES: Mutex<Vec<libloading::Library>> =
    Mutex::new(Order::ClassicLibraries, Vec::new());

/// The entry point `procedure` names in the library `library` names, searched as [`open`]
/// searches, first as spelled and then uppercased, as `RexxResolve*` find a registration's
/// handler.
#[must_use]
pub fn classic_procedure(
    library: &[u8],
    procedure: &[u8],
    search: &[PathBuf],
    cwd: &Path,
) -> Option<ClassicEntry> {
    classic_entry(library, procedure, search, cwd, false)
}

/// [`classic_procedure`] for a function's registration: in a library with a package entry, a
/// function that is a typed row's entry point in the package's routine table is not found,
/// whatever the row's name (`r[native.loading.classic-package]`). The table is read without
/// running the package's loader.
#[must_use]
pub fn classic_function(
    library: &[u8],
    procedure: &[u8],
    search: &[PathBuf],
    cwd: &Path,
) -> Option<ClassicEntry> {
    classic_entry(library, procedure, search, cwd, true)
}

/// [`classic_procedure`], and [`classic_function`] where `function`.
fn classic_entry(
    library: &[u8],
    procedure: &[u8],
    search: &[PathBuf],
    cwd: &Path,
    function: bool,
) -> Option<ClassicEntry> {
    let name = std::str::from_utf8(library).ok()?;
    if name.len() > MAX_LIBRARY_NAME_LENGTH {
        return None;
    }
    let file = format!(
        "{}{name}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let handle = dlopen_by_name(&file, search, cwd)?;
    let lookup = |symbol: &[u8]| {
        let symbol = terminated(symbol);
        // SAFETY: the symbol is read as an address only. A classic registration names a handler
        // of the registry's C signature, which the API contract makes the registrant's to
        // guarantee, as `ClassicEntry::new` asks.
        unsafe {
            handle
                .get::<*mut c_void>(symbol.as_slice())
                .ok()
                .and_then(|address| ClassicEntry::new(*address))
        }
    };
    // The spelling that finds a function decides: a typed routine found as spelled is not passed
    // over for a function in capitals.
    let entry = lookup(procedure)
        .or_else(|| lookup(&procedure.to_ascii_uppercase()))
        .filter(|entry| !(function && typed_routine(&handle, entry.address())));
    let Some(entry) = entry else {
        // The file may be mapped for another use already, so a miss gives
        // up the handle without unmapping it.
        release(handle);
        return None;
    };
    CLASSIC_LIBRARIES.lock().push(handle);
    Some(entry)
}

/// Whether `address` is the entry point of a [`ROUTINE_TYPED_STYLE`] row in the routine table of
/// the package entry that the library `handle` holds exports. False for a library without one.
/// The package's loader does not run.
fn typed_routine(handle: &libloading::Library, address: *mut c_void) -> bool {
    type GetPackage = unsafe extern "C" fn() -> *mut RexxPackageEntry;

    // SAFETY: the symbol is read at the signature `OOREXX_GET_PACKAGE` expands to, as
    // `package_of` reads it.
    let symbol: Option<libloading::Symbol<'_, GetPackage>> =
        unsafe { handle.get(GET_PACKAGE_SYMBOL) }.ok();
    let Some(get_package) = symbol.map(|symbol| *symbol) else {
        return false;
    };
    // SAFETY: as in `package_of`: the function, still mapped through `handle`, answers the
    // address of a static in that library and does nothing else.
    let entry = unsafe { get_package() };
    if entry.is_null() {
        return false;
    }
    // SAFETY: as in `package_of`, a non-null entry is the library's own `RexxPackageEntry`
    // static, whose routine table is null or the array the extension declared, ended by
    // `REXX_LAST_ROUTINE`.
    let mut at = unsafe { (*entry).routines };
    if at.is_null() {
        return false;
    }
    loop {
        // SAFETY: `at` starts at the table and advances only past a row that was not the
        // terminator, so it stays inside it.
        let row = unsafe { &*at };
        if row.style == 0 {
            return false;
        }
        if row.style == ROUTINE_TYPED_STYLE && row.entry_point == address {
            return true;
        }
        // SAFETY: `at` was not the terminator, so a further row follows it.
        at = unsafe { at.add(1) };
    }
}

/// `DIRECT_COMMAND_ENVIRONMENT`.
pub const DIRECT_COMMAND_ENVIRONMENT: c_int = 1;

/// `REDIRECTING_COMMAND_ENVIRONMENT`.
pub const REDIRECTING_COMMAND_ENVIRONMENT: c_int = 2;

/// `RexxContextCommandHandler`. It may unwind as a
/// [`Stub`] may.
type DirectHandler = crate::layout::RexxContextCommandHandler;

/// `RexxRedirectingCommandHandler`.
type RedirectingHandler = crate::layout::RexxRedirectingCommandHandler;

/// A command handler an extension registered through `AddCommandEnvironment`.
///
/// Nothing ties the address to a mapping, so the interpreter that holds one
/// must drop it before it closes any library; neither `Clone` nor holder of
/// a public address, for that reason.
#[derive(Debug)]
pub struct CommandHandler {
    entry_point: *mut c_void,
    redirecting: bool,
}

/// A [`CommandHandler`] on its way to the thread of the interpreter it
/// serves.
#[derive(Debug)]
pub struct SentCommandHandler(CommandHandler);

// SAFETY: a handler is a C function's address and a flag, which owns and
// borrows nothing; its caller calls it on whichever thread runs the command.
unsafe impl Send for SentCommandHandler {}

impl SentCommandHandler {
    /// The handler.
    #[must_use]
    pub fn into_inner(self) -> CommandHandler {
        self.0
    }
}

/// An embedding's `REGISTER_LIBRARY` package table on its way to the thread of the interpreter
/// that registers it.
#[derive(Debug)]
pub struct SentPackage(*const RexxPackageEntry);

// SAFETY: the table is static data of the embedding's image, which the interpreter only reads,
// on whichever thread it runs.
unsafe impl Send for SentPackage {}

impl SentPackage {
    /// The package table at `entry`, null for none.
    ///
    /// # Safety
    /// As [`registered`] asks of `entry`.
    #[must_use]
    pub unsafe fn new(entry: *const RexxPackageEntry) -> SentPackage {
        SentPackage(entry)
    }

    /// The library the table describes, as [`registered`] answers for `name`.
    ///
    /// # Errors
    /// As [`registered`].
    pub fn into_library(self, name: &str) -> Result<Option<Library>, Refused> {
        // SAFETY: `new`'s caller guaranteed the table.
        unsafe { registered(self.0, name) }
    }
}

impl CommandHandler {
    /// The handler at `entry_point`, of the environment type `kind`, or
    /// `None` for a null address or a type the header does not define, which
    /// `AddCommandEnvironment` registers nothing for.
    pub(crate) fn new(entry_point: *mut c_void, kind: c_int) -> Option<CommandHandler> {
        if entry_point.is_null() {
            return None;
        }
        let redirecting = match kind {
            DIRECT_COMMAND_ENVIRONMENT => false,
            REDIRECTING_COMMAND_ENVIRONMENT => true,
            _ => return None,
        };
        Some(CommandHandler {
            entry_point,
            redirecting,
        })
    }

    /// `CommandHandler::new` for an embedding's `DIRECT_ENVIRONMENTS` and
    /// `REDIRECTING_ENVIRONMENTS` options, sendable to the interpreter's
    /// thread.
    ///
    /// # Safety
    /// A non-null `entry_point` is a function of the type `kind` names, for
    /// as long as an interpreter may call it.
    #[must_use]
    pub unsafe fn sendable(entry_point: *mut c_void, kind: c_int) -> Option<SentCommandHandler> {
        CommandHandler::new(entry_point, kind).map(SentCommandHandler)
    }

    /// Whether the handler takes an I/O redirector context.
    #[must_use]
    pub fn redirects(&self) -> bool {
        self.redirecting
    }

    /// Calls the handler with `address` and `command`, handing a redirecting
    /// one `redirector`, and answers what it returned, null where a `Throw`
    /// member left it.
    pub(crate) fn call(
        &self,
        exit: &ExitContext<'_>,
        address: RexxStringObject,
        command: RexxStringObject,
        redirector: &mut RedirectorContext<'_>,
    ) -> RexxObjectPtr {
        let exit = exit.as_ptr();
        let io = redirector.as_ptr();
        // SAFETY: the address is one an extension registered as this kind of
        // handler, whose C signature the header declares (D5), as
        // `NativeMethodEntry::stub` argues for a table row. It is still
        // mapped: the only holder is the interpreter's handler table, which
        // it clears before its first library close
        // (`correxxt`'s `Interp::run_package_unloaders`), and a library
        // closes nowhere else while the interpreter runs. Both contexts are
        // live for the borrows above.
        let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            if self.redirecting {
                let handler =
                    std::mem::transmute::<*mut c_void, RedirectingHandler>(self.entry_point);
                handler(exit, address, command, io)
            } else {
                let handler = std::mem::transmute::<*mut c_void, DirectHandler>(self.entry_point);
                handler(exit, address, command)
            }
        }));
        match called {
            Ok(answered) => answered,
            // A `Throw` member recorded its condition, as in `call_stub`.
            Err(payload) if payload.is::<crate::ffi::Thrown>() => std::ptr::null_mut(),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// A handler over `function`, for a test of the call.
    #[cfg(test)]
    #[expect(
        clippy::as_conversions,
        reason = "a function pointer has no method that answers its address"
    )]
    pub(crate) fn direct(function: DirectHandler) -> CommandHandler {
        CommandHandler {
            entry_point: function as *mut c_void,
            redirecting: false,
        }
    }

    /// A redirecting handler over `function`, for a test of the call.
    #[cfg(test)]
    #[expect(
        clippy::as_conversions,
        reason = "a function pointer has no method that answers its address"
    )]
    pub(crate) fn redirecting(function: RedirectingHandler) -> CommandHandler {
        CommandHandler {
            entry_point: function as *mut c_void,
            redirecting: true,
        }
    }
}

/// What `stub` publishes for a signature request, read as
/// [`HeldMethod::signature`] describes.
///
/// # Safety
/// `stub` is a generated stub of this C signature in a library that stays
/// mapped for the call, and `context` addresses a live struct of its context
/// type.
unsafe fn signature_of<C>(stub: Stub<C>, context: *mut C, limit: usize) -> Option<Signature> {
    // SAFETY: the caller guarantees the stub and the context. A null
    // `arguments` is the signature request, which returns the static array
    // without running any of the extension's own code.
    let types = unsafe { stub(context, std::ptr::null_mut()) };
    if types.is_null() {
        return None;
    }
    let mut words = Signature::new();
    for offset in 0..limit.min(SIGNATURE_WORDS) {
        // SAFETY: the invariant is the macro's, not this loop's: the array it emits ends in
        // `REXX_ARGUMENT_TERMINATOR`, so every offset up to the first terminator is inside it.
        // `limit` bounds how far a malformed array is followed, which the reference implementation
        // does not bound at all.
        let word = unsafe { *types.add(offset) };
        if word == ARGUMENT_TERMINATOR {
            return Some(words);
        }
        words.push(word);
    }
    None
}

/// The most words [`signature_of`] reads: the return type, a parameter for
/// every descriptor after it, and the terminator.
const SIGNATURE_WORDS: usize = MAX_NATIVE_ARGUMENTS + 1;

/// A stub's signature, terminator excluded, held inline: it is read on every
/// call, and a heap vector for it would cost an allocation each time.
#[derive(Clone, Copy)]
pub struct Signature {
    words: [u16; SIGNATURE_WORDS],
    len: u8,
}

impl Signature {
    fn new() -> Signature {
        Signature {
            words: [0; SIGNATURE_WORDS],
            len: 0,
        }
    }

    fn push(&mut self, word: u16) {
        self.words[usize::from(self.len)] = word;
        self.len += 1;
    }
}

impl std::ops::Deref for Signature {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        &self.words[..usize::from(self.len)]
    }
}

impl PartialEq for Signature {
    fn eq(&self, other: &Signature) -> bool {
        **self == **other
    }
}

impl Eq for Signature {}

impl std::fmt::Debug for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// Call `stub`, where there is one, with `arguments` published on `context`
/// for the length of the call, and answer element zero read as `result` says.
///
/// # Safety
/// As [`signature_of`], and `published` is `context`'s own `arguments` field.
unsafe fn call_stub<C>(
    stub: Option<Stub<C>>,
    context: *mut C,
    published: *mut *mut ValueDescriptor,
    arguments: &mut [ValueDescriptor; MAX_NATIVE_ARGUMENTS],
    result: Option<ResultRead>,
) -> Option<Written> {
    // The whole word, before the stub can write a narrower member into it.
    arguments[0].value = ValueUnion { value_int64_t: 0 };
    if let Some(stub) = stub {
        let array = arguments.as_mut_ptr();
        // `argumentExists` reads the array through the context rather than
        // through the parameter, which is why it is published.
        //
        // SAFETY: the caller's context wrapper holds the only borrow of the
        // live struct for its lifetime and is neither `Clone` nor `Sync`, so
        // nothing else writes the field during this call.
        unsafe { *published = array };
        // SAFETY: the caller guarantees the stub. `array` is the caller's
        // live array, which nothing else touches for the duration of the
        // call, and the stub reads and writes only the elements its own
        // signature declares.
        let returned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            stub(context, array)
        }));
        // SAFETY: as the write above.
        unsafe { *published = std::ptr::null_mut() };
        // A `Throw` member recorded its condition and unwound the extension,
        // which then answered nothing: element zero is still the zero written
        // above. Anything else is a defect, resumed.
        if let Err(payload) = returned
            && !payload.is::<crate::ffi::Thrown>()
        {
            std::panic::resume_unwind(payload);
        }
    }
    Some(match result? {
        // SAFETY: element zero's word was written in full above, and a stub
        // writing a member into it leaves every byte initialised.
        ResultRead::Member(repr) => {
            Written::Member(unsafe { crate::ffi::value_of(&arguments[0], repr) })
        }
        ResultRead::Text => {
            // SAFETY: as the read above, for a pointer-sized member.
            let pointer = unsafe { arguments[0].value.value_CSTRING };
            if pointer.is_null() {
                Written::Text(None)
            } else {
                // SAFETY: a `CSTRING` result is a NUL-terminated string that
                // outlives the stub's return, which is the extension's side of
                // the header's contract and what the result conversion relies on
                // when it copies the string after the call. The
                // bytes are copied here, before anything else runs.
                let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec();
                Written::Text(Some(bytes))
            }
        }
    })
}

thread_local! {
    /// Whether a package hook run since the flag was last cleared was left
    /// by a `Throw`.
    static HOOK_THREW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `load`, which may run package hooks, and answers what it answered
/// with whether one of them was left by a `Throw`, restoring the flag in
/// force before.
pub(crate) fn noting_hook_throws<R>(load: impl FnOnce() -> R) -> (R, bool) {
    let outer = HOOK_THREW.replace(false);
    let answered = load();
    let threw = HOOK_THREW.replace(outer);
    (answered, threw)
}

/// Which of a package entry's hooks to run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hook {
    /// `loader`, which runs once the routines have registered.
    Loader,
    /// `unloader`, which runs at termination.
    Unloader,
}

/// An opened shared library together with the package entry it published.
pub struct Library {
    name: Option<Vec<u8>>,
    version: Option<Vec<u8>>,
    methods: Vec<NativeMethodEntry>,
    routines: Vec<NativeRoutineEntry>,
    /// Private for the reason `entry_point` is. Never set on a library refused
    /// for its version, whose loader is never reached.
    loader: Option<PackageHook>,
    unloader: Option<PackageHook>,
    /// The mapping every address above points into. No safe code outside
    /// this module can copy an address out of a row, which is what keeps one
    /// from outliving it.
    mapping: Arc<Mapping>,
    /// Declared last, so that it is dropped after the close, whose
    /// destructors may call through a thread context the extension kept.
    thread: Option<ThreadContext>,
}

/// A library's unloader and its mapping, without its rows, which an
/// interpreter that did not load the library holds to run the unloader and
/// close the library. It can be sent between threads.
#[derive(Clone)]
pub struct Unload {
    /// Private for the reason `entry_point` is.
    unloader: Option<PackageHook>,
    mapping: Arc<Mapping>,
}

impl Unload {
    /// A library with no rows and no loader, whose unloader and mapping are
    /// these, for the interpreter that runs the unloader.
    #[must_use]
    pub fn library(&self) -> Library {
        Library {
            name: None,
            version: None,
            methods: Vec::new(),
            routines: Vec::new(),
            loader: None,
            unloader: self.unloader,
            mapping: Arc::clone(&self.mapping),
            thread: None,
        }
    }
}

impl std::fmt::Debug for Unload {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Unload")
            .field("unloader", &self.unloader.is_some())
            .field("mapping", &self.mapping)
            .finish()
    }
}

impl std::fmt::Debug for Library {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Library")
            .field("name", &self.name)
            .field("version", &self.version)
            .field("methods", &self.methods)
            .field("routines", &self.routines)
            .field("loader", &self.loader.is_some())
            .field("unloader", &self.unloader.is_some())
            .finish_non_exhaustive()
    }
}

impl Library {
    /// The entry's `packageName`, or `None` where that pointer is null.
    #[must_use]
    pub fn name(&self) -> Option<&[u8]> {
        self.name.as_deref()
    }

    /// The entry's `packageVersion`; `NO_VERSION_YET` is a null pointer
    /// and answers `None`.
    #[must_use]
    pub fn version(&self) -> Option<&[u8]> {
        self.version.as_deref()
    }

    /// Whether the package entry declares `hook`.
    #[must_use]
    pub fn has_hook(&self, hook: Hook) -> bool {
        self.hook(hook).is_some()
    }

    fn hook(&self, hook: Hook) -> Option<PackageHook> {
        match hook {
            Hook::Loader => self.loader,
            Hook::Unloader => self.unloader,
        }
    }

    /// Runs `hook`, where the package entry declares it, handing it the
    /// thread context `contexts` links.
    pub(crate) fn run_hook(&self, hook: Hook, contexts: &Contexts<'_, '_>) {
        let Some(function) = self.hook(hook) else {
            return;
        };
        // SAFETY: the address is the package entry's own `loader` or
        // `unloader`, a `RexxPackageLoader`/`RexxPackageUnloader`,
        // in a mapping found open after this
        // call was counted, which a close then leaves open; the thread
        // context is the one `contexts` links, live for the call.
        let ran = self.mapping.hold(|| {
            if !self.mapping.is_open() {
                return Ok(());
            }
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
                function(contexts.thread())
            }))
        });
        // A `Throw` on a call context the hook reached leaves the hook as it
        // leaves a stub, with its condition recorded; the member that ran the
        // hook is told, because the unwind does not stop here.
        if let Err(payload) = ran {
            if !payload.is::<crate::ffi::Thrown>() {
                std::panic::resume_unwind(payload);
            }
            HOOK_THREW.set(true);
        }
    }

    /// Closes the library, after which none of its rows
    /// or hooks calls in, and answers whether it closed, which it does not
    /// while a call into it is in flight. The file stays mapped until the
    /// process exits.
    pub fn close(&self) -> bool {
        self.mapping.close()
    }

    /// The file the library was loaded from: two libraries loaded from one
    /// file while it stays loaded answer the same number, and two from
    /// different files different ones. `0` for a library with no `dlopen`
    /// handle of its own.
    #[must_use]
    pub fn identity(&self) -> usize {
        self.mapping.identity
    }

    /// What an instance other than the one that loaded this library needs
    /// to run its unloader and close it, which keeps the file loaded.
    #[must_use]
    pub fn unload(&self) -> Unload {
        Unload {
            unloader: self.unloader,
            mapping: Arc::clone(&self.mapping),
        }
    }

    /// Whether `unload` came from this library or one sharing its rows.
    #[must_use]
    pub fn is_unloaded_by(&self, unload: &Unload) -> bool {
        Arc::ptr_eq(&self.mapping, &unload.mapping)
    }

    /// Makes this library, loaded from the file `unload`'s library was
    /// loaded from, use that library's mapping for its rows and hooks
    /// instead of its own, which goes. Closing either then stops both, and a
    /// close waits out the calls in flight through either.
    pub fn share_mapping(&mut self, unload: &Unload) {
        if Arc::ptr_eq(&self.mapping, &unload.mapping) {
            return;
        }
        for method in &mut self.methods {
            method.mapping = Arc::clone(&unload.mapping);
        }
        for routine in &mut self.routines {
            routine.mapping = Arc::clone(&unload.mapping);
        }
        self.mapping = Arc::clone(&unload.mapping);
    }

    /// Keeps the thread context [`Library::keep_thread_context`] kept for the
    /// rest of the process, for a library that stays loaded after the
    /// interpreter that loaded it has ended: the library's code may call
    /// through the context it was handed as long as it is loaded.
    pub fn keep_thread_context_for_process(&self) {
        if let Some(thread) = &self.thread {
            thread.keep();
        }
    }

    /// Whether [`Library::close`] has not yet closed it.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.mapping.is_open()
    }

    /// Keeps `thread` allocated until this library has been closed.
    pub fn keep_thread_context(&mut self, thread: &ThreadContext) {
        self.thread = Some(thread.clone());
    }

    /// The exported method table, in the order the extension declares it.
    #[must_use]
    pub fn methods(&self) -> &[NativeMethodEntry] {
        &self.methods
    }

    /// The exported routine table, in the order the extension declares it.
    #[must_use]
    pub fn routines(&self) -> &[NativeRoutineEntry] {
        &self.routines
    }

    /// The method row `name` names, matched without regard to case.
    ///
    /// The row is borrowed from `self`, which is what stops it outliving the
    /// mapping its address points into.
    ///
    /// ```no_run
    /// # use correxxt_api::load;
    /// let library = load::open_path(std::path::Path::new("librxregexp.so"), "rxregexp").
    /// unwrap().
    /// unwrap();
    /// let row = library.method(b"RegExp_Parse").unwrap();
    /// assert!(row.has_entry_point());
    /// ```
    ///
    /// ```compile_fail
    /// # use correxxt_api::load;
    /// let row = load::open_path(std::path::Path::new("librxregexp.so"), "rxregexp").
    /// unwrap().
    /// unwrap().
    /// method(b"RegExp_Parse").
    /// unwrap();
    /// assert!(row.has_entry_point());
    /// ```
    #[must_use]
    pub fn method(&self, name: &[u8]) -> Option<&NativeMethodEntry> {
        self.method_at(self.method_index(name)?)
    }

    /// The index of the row [`Library::method`] answers. A library's tables
    /// do not change once it is read, so the index names that row for the
    /// library's life.
    #[must_use]
    pub fn method_index(&self, name: &[u8]) -> Option<usize> {
        self.methods
            .iter()
            .position(|row| row.name.eq_ignore_ascii_case(name))
    }

    /// The method row at `index`.
    #[must_use]
    #[inline]
    pub fn method_at(&self, index: usize) -> Option<&NativeMethodEntry> {
        self.methods.get(index)
    }

    /// The routine row `name` names, found as a routine is found, and borrowed
    /// from `self` for [`Library::method`]'s reason.
    ///
    /// The spelling is `name` byte for byte where a row has it, and otherwise that of the first row
    /// matching `name` without regard to case; of rows spelled alike, the answer is the last, which
    /// is the one the package load leaves in the table.
    #[must_use]
    pub fn routine(&self, name: &[u8]) -> Option<&NativeRoutineEntry> {
        self.routine_at(self.routine_index(name)?)
    }

    /// The index of the row [`Library::routine`] answers, valid for the
    /// library's life as [`Library::method_index`]'s is.
    #[must_use]
    pub fn routine_index(&self, name: &[u8]) -> Option<usize> {
        let spelling = match self.routines.iter().find(|row| row.name == name) {
            Some(row) => &row.name,
            None => {
                &self
                    .routines
                    .iter()
                    .find(|row| row.name.eq_ignore_ascii_case(name))?
                    .name
            }
        };
        self.routines.iter().rposition(|row| row.name == *spelling)
    }

    /// The routine row at `index`.
    #[must_use]
    #[inline]
    pub fn routine_at(&self, index: usize) -> Option<&NativeRoutineEntry> {
        self.routines.get(index)
    }

    /// Each upper-cased routine name with the spelling whose row answers it
    /// through the package routine table, in the order it puts them: a later
    /// row whose name upper-cases alike replaces an earlier one.
    #[must_use]
    pub fn package_routines(&self) -> Vec<(Vec<u8>, &[u8])> {
        let mut registered: Vec<(Vec<u8>, &[u8])> = Vec::new();
        for row in &self.routines {
            let upper = row.name.to_ascii_uppercase();
            match registered.iter_mut().find(|(name, _)| *name == upper) {
                Some(slot) => slot.1 = &row.name,
                None => registered.push((upper, &row.name)),
            }
        }
        registered
    }
}

/// Open the library `name` names, searching as library names are searched.
///
/// `search` is tried, in order, before the undecorated name, which the loader
/// resolves, and `cwd`, the interpreter's current directory, is tried after that. The loader reads
/// `LD_LIBRARY_PATH` once at process start, so a directory the interpreter
/// learned of afterwards is unreachable through the undecorated attempt and
/// has to be spelled out here; the caller supplies the directories that
/// variable names.
///
/// `Ok(None)` is the answer where no library of that name loads, and where one
/// loads but publishes no `RexxGetPackage`. Neither is an error here: that
/// decision is left to the caller at both sites.
///
/// # Errors
/// [`Refused`] where the package entry asks for a newer interpreter than this
/// one.
pub fn open(name: &str, search: &[PathBuf], cwd: &Path) -> Result<Option<Library>, Refused> {
    if name.len() > MAX_LIBRARY_NAME_LENGTH {
        return Ok(None);
    }
    let file = format!(
        "{}{name}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let handle = dlopen_by_name(&file, search, cwd);
    let Some(handle) = handle else {
        return Ok(None);
    };
    package_of(handle, name)
}

/// Open the library file at `path`, skipping the name search.
///
/// Answers as [`open`] does. `name` is what a raised [`Failure`] interpolates,
/// which for a `::REQUIRES` is the spelling in the source rather than `path`.
///
/// # Errors
/// [`Refused`] where the package entry asks for a newer interpreter than this
/// one.
pub fn open_path(path: &Path, name: &str) -> Result<Option<Library>, Refused> {
    let Some(handle) = dlopen(path) else {
        return Ok(None);
    };
    package_of(handle, name)
}

/// Whether the library at `path` loads at all, which is what separates
/// [`open_path`]'s two `Ok(None)` answers from one another.
#[must_use]
pub fn loads(path: &Path) -> bool {
    dlopen(path).is_some()
}

/// The version gate applied before anything is registered.
///
/// `name` is the library name the raised message interpolates.
///
/// # Errors
/// [`Failure::LibraryVersion`] where `requiredVersion` is non-zero and above
/// [`CURRENT_INTERPRETER_VERSION`].
pub fn check_version(entry: &RexxPackageEntry, name: &str) -> Result<(), Failure> {
    if entry.required_version != 0 && entry.required_version > CURRENT_INTERPRETER_VERSION {
        return Err(Failure::LibraryVersion(name.to_owned()));
    }
    Ok(())
}

/// The file `file` names, tried in `search`, then as the loader finds it, then in `cwd`, the
/// interpreter's current directory. Unix also tries `/usr/lib` last.
fn dlopen_by_name(file: &str, search: &[PathBuf], cwd: &Path) -> Option<libloading::Library> {
    let handle = search
        .iter()
        .find_map(|directory| dlopen(&directory.join(file)))
        .or_else(|| dlopen(Path::new(file)))
        .or_else(|| dlopen(&cwd.join(file)));
    #[cfg(unix)]
    let handle = handle.or_else(|| dlopen(&Path::new(SECOND_ATTEMPT_DIRECTORY).join(file)));
    handle
}

fn dlopen(path: &Path) -> Option<libloading::Library> {
    // `Library::new` is `dlopen(path, RTLD_LAZY | RTLD_LOCAL)`, and glibc
    // resolves a bare `RTLD_LAZY` to that same pair.
    //
    // SAFETY: `dlopen` runs the library's initialisers, which is code this
    // process cannot vet, so no property of `path` makes the call sound. What
    // establishes it is the interpreter's own contract: a Rexx program that
    // names a library is authorised to load it, the same trust a Rexx program
    // is given elsewhere. D-U1 puts the `unsafe` here so that `open`,
    // `open_path` and `loads` stay safe for the rest of the tree.
    unsafe { libloading::Library::new(path) }.ok()
}

fn package_of(handle: libloading::Library, name: &str) -> Result<Option<Library>, Refused> {
    type GetPackage = unsafe extern "C" fn() -> *mut RexxPackageEntry;

    // A library that is no package stays mapped as one that is does
    // (`r[native.loading.static]`): its file may be mapped for another use
    // already, such as a classic registration's, so the handle is given up
    // without unmapping it.
    let get_package = {
        // SAFETY: the symbol is read at the signature `OOREXX_GET_PACKAGE`
        // expands to, a nullary function answering a `RexxPackageEntry *`.
        // D5 freezes that header and makes it the
        // declaration both sides compile against, so an extension exporting
        // the name at another signature is outside the contract.
        let symbol: Option<libloading::Symbol<'_, GetPackage>> =
            unsafe { handle.get(GET_PACKAGE_SYMBOL) }.ok();
        symbol.map(|symbol| *symbol)
    };
    // A library without the exporter is a classic registration rather than a
    // failure.
    let Some(get_package) = get_package else {
        release(handle);
        return Ok(None);
    };

    // SAFETY: the address came from `dlsym` on a library `handle` still holds,
    // so the code it names stays mapped across the call. The function answers
    // the address of a static in that library and does nothing else.
    let entry = unsafe { get_package() };
    if entry.is_null() {
        // A null table is "not a package".
        release(handle);
        return Ok(None);
    }

    // SAFETY: `entry` is non-null and, by the contract above, is the address
    // of the `RexxPackageEntry` static the library defines, which lives as
    // long as the mapping `handle` holds. Its layout is the frozen header's.
    // Being the library's own entry, each table pointer in it is null or the
    // array the extension declared, and every string a literal in the same
    // mapping.
    unsafe { library_of(&*entry, handle, name) }
}

/// The library a package entry an extension registers describes, its code in
/// whatever this process already has mapped, or `None` for a null entry.
///
/// # Errors
/// [`Refused`] where the entry asks for a newer interpreter than this one.
///
/// # Safety
/// A non-null `entry` is a `RexxPackageEntry` as `library_of` asks, in
/// memory that stays mapped for as long as the process runs.
pub unsafe fn registered(
    entry: *const RexxPackageEntry,
    name: &str,
) -> Result<Option<Library>, Refused> {
    if entry.is_null() {
        return Ok(None);
    }
    // Use the entry address to distinguish statically registered packages.
    #[cfg(unix)]
    let handle = Some(PlatformLibrary::this().into());
    // The caller already guarantees the registered package stays mapped.
    // A Windows handle to the executable would not cover an entry in a DLL,
    // and WebAssembly has none.
    #[cfg(not(unix))]
    let handle = None;
    // SAFETY: the caller guarantees the entry, its tables and its strings
    // are valid and stay mapped for the lifetime of the process.
    unsafe { library_keyed(&*entry, handle, name, Some(entry.addr())) }
}

/// The library `entry` describes, refused where its version check refuses.
///
/// # Safety
/// Each of `entry`'s table pointers is null or an array terminated by a
/// zero-`style` row, and every string it or a row names is null or
/// NUL-terminated; all of it outlives `handle`.
unsafe fn library_of(
    entry: &RexxPackageEntry,
    handle: libloading::Library,
    name: &str,
) -> Result<Option<Library>, Refused> {
    // SAFETY: the caller's guarantee.
    unsafe { library_keyed(entry, Some(handle), name, None) }
}

/// [`library_of`], whose identity ([`Library::identity`]) is `key` where it
/// is given, and the handle's otherwise.
///
/// # Safety
/// As [`library_of`]. Without a handle, all addresses must stay mapped for
/// the lifetime of the process.
unsafe fn library_keyed(
    entry: &RexxPackageEntry,
    handle: Option<libloading::Library>,
    name: &str,
    key: Option<usize>,
) -> Result<Option<Library>, Refused> {
    let refused = check_version(entry, name).err();
    let mapping = Mapping::keyed(handle, key);

    // SAFETY: the caller guarantees the tables and strings.
    let (package_name, version, methods) = unsafe {
        (
            c_bytes(entry.package_name),
            c_bytes(entry.package_version),
            method_table(entry.methods, &mapping),
        )
    };
    let routines = match refused {
        Some(_) => Vec::new(),
        // SAFETY: as above.
        None => unsafe { routine_table(entry.routines, &mapping) },
    };
    let library = Library {
        name: package_name,
        version,
        methods,
        routines,
        loader: entry.loader.filter(|_| refused.is_none()),
        unloader: entry.unloader,
        mapping,
        thread: None,
    };
    match refused {
        Some(failure) => Err(Refused {
            failure,
            library: Box::new(library),
        }),
        None => Ok(Some(library)),
    }
}

/// The bytes a C string holds, or `None` where `ptr` is null.
///
/// # Safety
/// A non-null `ptr` addresses a NUL-terminated string that outlives the call.
unsafe fn c_bytes(ptr: *const c_char) -> Option<Vec<u8>> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees a non-null `ptr` is a live
    // NUL-terminated string.
    Some(unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec())
}

/// The rows of a `RexxMethodEntry[]`, read to its `REXX_LAST_METHOD`
/// terminator.
///
/// # Safety
/// A non-null `table` addresses an array holding a row whose `style` is zero,
/// with every earlier row's `name` a live NUL-terminated string; all of it
/// outlives the call.
unsafe fn method_table(
    table: *mut RexxMethodEntry,
    mapping: &Arc<Mapping>,
) -> Vec<NativeMethodEntry> {
    let mut rows = Vec::new();
    if table.is_null() {
        return rows;
    }
    let mut at = table;
    loop {
        // SAFETY: `at` starts at the caller's array and advances only past a
        // row that was not the terminator, so it stays inside it.
        let row = unsafe { &*at };
        // The table ends on `style == 0` and not on a null name.
        if row.style == 0 {
            return rows;
        }
        rows.push(NativeMethodEntry {
            style: row.style,
            // SAFETY: `REXX_METHOD_ENTRY` stringizes the name, so a row the
            // terminator check admits carries a non-null one, held in the library's own image.
            name: unsafe { CStr::from_ptr(row.name) }.to_bytes().to_vec(),
            entry_point: row.entry_point,
            mapping: Arc::clone(mapping),
        });
        // SAFETY: `at` was not the terminator, so a further row follows it.
        at = unsafe { at.add(1) };
    }
}

/// The rows of a `RexxRoutineEntry[]`, read to its `REXX_LAST_ROUTINE`
/// terminator.
///
/// # Safety
/// As [`method_table`].
unsafe fn routine_table(
    table: *mut RexxRoutineEntry,
    mapping: &Arc<Mapping>,
) -> Vec<NativeRoutineEntry> {
    let mut rows = Vec::new();
    if table.is_null() {
        return rows;
    }
    let mut at = table;
    loop {
        // SAFETY: `at` starts at the caller's array and advances only past a
        // row that was not the terminator, so it stays inside it.
        let row = unsafe { &*at };
        // The routine table ends on `style == 0`.
        if row.style == 0 {
            return rows;
        }
        rows.push(NativeRoutineEntry {
            style: row.style,
            // SAFETY: `REXX_ROUTINE` stringizes the name, so a row the
            // terminator check admits carries a non-null one, held in the library's own image.
            name: unsafe { CStr::from_ptr(row.name) }.to_bytes().to_vec(),
            entry_point: row.entry_point,
            mapping: Arc::clone(mapping),
        });
        // SAFETY: `at` was not the terminator, so a further row follows it.
        at = unsafe { at.add(1) };
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CURRENT_INTERPRETER_VERSION, Held, Hook, Library, Mapping, NativeRoutineEntry, library_of,
    };
    use crate::layout::{RexxPackageEntry, RexxThreadContext_};

    /// A close while a row is held for a call is refused and leaves the
    /// mapping open; once the row drops it closes, and a row held after that
    /// finds it closed.
    #[test]
    fn a_held_row_keeps_its_mapping_open() {
        let mapping = Mapping::new(None);
        let held = Held::new(&mapping, || mapping.is_open().then_some(()));
        assert!(held.stub.is_some());
        assert!(!mapping.close());
        assert!(mapping.is_open());
        drop(held);
        assert!(mapping.close());
        let after = Held::new(&mapping, || mapping.is_open().then_some(()));
        assert!(after.stub.is_none());
    }

    extern "C-unwind" fn ignoring_hook(_thread: *mut RexxThreadContext_) {}

    /// A package entry with no tables asking for `required`, declaring both
    /// hooks.
    fn entry_asking_for(required: std::ffi::c_int) -> RexxPackageEntry {
        RexxPackageEntry {
            size: 0,
            api_version: 0,
            required_version: required,
            package_name: std::ptr::null(),
            package_version: std::ptr::null(),
            loader: Some(ignoring_hook),
            unloader: Some(ignoring_hook),
            routines: std::ptr::null_mut(),
            methods: std::ptr::null_mut(),
        }
    }

    /// Pins current behaviour, not a rule of `r[native.loading.version]`, which
    /// leaves the unloader unspecified: a library refused for its version keeps
    /// its unloader and not its loader. The unloader runs at termination and
    /// the loader never does, since the version check raises before it.
    #[test]
    #[cfg(unix)]
    #[cfg_attr(miri, ignore = "opens the running image")]
    fn a_library_refused_for_its_version_keeps_only_its_unloader() {
        let refused_entry = entry_asking_for(CURRENT_INTERPRETER_VERSION + 1);
        // SAFETY: the entry has no tables and no strings.
        let refused = unsafe {
            library_of(
                &refused_entry,
                libloading::os::unix::Library::this().into(),
                "forged",
            )
        }
        .expect_err("a newer version is refused");
        assert!(!refused.library.has_hook(Hook::Loader));
        assert!(refused.library.has_hook(Hook::Unloader));

        let accepted_entry = entry_asking_for(CURRENT_INTERPRETER_VERSION);
        // SAFETY: as above.
        let accepted = unsafe {
            library_of(
                &accepted_entry,
                libloading::os::unix::Library::this().into(),
                "forged",
            )
        }
        .expect("the current version is accepted")
        .expect("an entry is a package");
        assert!(accepted.has_hook(Hook::Loader));
        assert!(accepted.has_hook(Hook::Unloader));
    }

    /// `ROUTINE_TYPED_STYLE`.
    const ROUTINE_TYPED_STYLE: std::ffi::c_int = 1;

    /// A routine row whose entry point is `tag`, which is never called.
    fn row(name: &[u8], tag: usize) -> NativeRoutineEntry {
        NativeRoutineEntry {
            style: ROUTINE_TYPED_STYLE,
            name: name.to_vec(),
            entry_point: std::ptr::without_provenance_mut(tag),
            mapping: super::Mapping::new(None),
        }
    }

    /// Which row `name` finds, by its tag.
    fn found(library: &Library, name: &[u8]) -> Option<usize> {
        library.routine(name).map(|row| row.entry_point.addr())
    }

    /// No extension built here has two routines whose names differ only in
    /// case, so the table is built here.
    #[test]
    #[cfg(unix)]
    #[cfg_attr(miri, ignore = "opens the running image")]
    fn a_routine_is_found_by_its_exact_spelling_before_its_case() {
        let library = Library {
            name: None,
            version: None,
            methods: Vec::new(),
            routines: vec![
                row(b"Foo", 1),
                row(b"FOO", 2),
                row(b"Foo", 3),
                row(b"bar", 4),
            ],
            loader: None,
            unloader: None,
            mapping: super::Mapping::new(Some(libloading::os::unix::Library::this().into())),
            thread: None,
        };
        assert_eq!(found(&library, b"FOO"), Some(2));
        assert_eq!(found(&library, b"Foo"), Some(3));
        assert_eq!(found(&library, b"foo"), Some(3));
        assert_eq!(found(&library, b"BAR"), Some(4));
        assert_eq!(found(&library, b"baz"), None);
    }

    /// The global table is keyed by the upper-cased name and the last row
    /// wins, so `FOO` answers the row spelled `Foo` that follows it, which is
    /// not the row [`Library::routine`] finds for the spelling `FOO`.
    #[test]
    #[cfg(unix)]
    #[cfg_attr(miri, ignore = "opens the running image")]
    fn the_global_table_keeps_the_last_row_of_each_upper_cased_name() {
        let library = Library {
            name: None,
            version: None,
            methods: Vec::new(),
            routines: vec![
                row(b"Foo", 1),
                row(b"FOO", 2),
                row(b"Foo", 3),
                row(b"bar", 4),
            ],
            loader: None,
            unloader: None,
            mapping: super::Mapping::new(Some(libloading::os::unix::Library::this().into())),
            thread: None,
        };
        assert_eq!(
            library.package_routines(),
            vec![
                (b"FOO".to_vec(), &b"Foo"[..]),
                (b"BAR".to_vec(), &b"bar"[..])
            ]
        );
        assert_eq!(found(&library, b"Foo"), Some(3));
    }

    #[test]
    fn a_mapping_without_a_library_has_no_identity() {
        assert_eq!(super::Mapping::new(None).identity, 0);
    }

    /// Two packages the running image registers share its one handle, and still have two
    /// identities, while one package registered twice has one.
    #[test]
    #[cfg(unix)]
    #[cfg_attr(miri, ignore = "opens the running image")]
    fn two_registered_packages_of_the_image_have_two_identities() {
        let first = Box::leak(Box::new(entry_asking_for(0)));
        let second = Box::leak(Box::new(entry_asking_for(0)));
        let identity = |entry: &RexxPackageEntry| {
            // SAFETY: the entry is leaked, so it outlives the process's use of it, and has no
            // tables or strings.
            unsafe { super::registered(entry, "SAME") }
                .ok()
                .flatten()
                .expect("an entry asking for no version registers")
                .identity()
        };
        assert_ne!(identity(first), identity(second));
        assert_eq!(identity(first), identity(first));
    }
}

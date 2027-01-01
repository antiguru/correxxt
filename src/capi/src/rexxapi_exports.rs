//! The `librexxapi` C entry points: shims over `correxxt::capi`, exported by `librexx`, which
//! owns the API state. `librexxapi.so.4` forwards each name here.
//! The `rexx` executable compiles this file too, so an extension it loads reaches its own state.
// The export modules of the C libraries.
#![allow(unsafe_code)]
#![allow(non_snake_case)]

use std::ffi::{CStr, c_char, c_void};

use correxxt::capi::{self, Registry, Timestamp};
use correxxt_api::layout::{
    CONSTRXSTRING, REXXPFN, RXSTRING, RexxLegacyQueueTime, RexxQueueTime, RexxReturnCode,
};
use correxxt_api::load::ClassicEntry;
use correxxt_cast::{CastFrom, CastTruncate};

fn code(status: u64) -> RexxReturnCode {
    RexxReturnCode::try_from(status).unwrap_or(RexxReturnCode::MAX)
}

/// The bytes of the C string at `pointer`, `None` for null.
///
/// # Safety
/// `pointer` is null or a NUL-terminated string that outlives `'a`.
unsafe fn text<'a>(pointer: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the caller's guarantee.
    (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_bytes())
}

/// The bytes of a name the API requires, the empty string for null.
///
/// # Safety
/// As [`text`].
unsafe fn name<'a>(pointer: *const c_char) -> &'a [u8] {
    // SAFETY: the caller's guarantee.
    unsafe { text(pointer) }.unwrap_or_default()
}

/// The bytes of a caller's user area: two pointers' worth, 16 bytes on a 64-bit target and 8
/// on a 32-bit one.
const USER_AREA: usize = 2 * size_of::<*const c_void>();

/// A user area as the registries keep it: the caller's [`USER_AREA`] bytes, then zeros up to the
/// 16 bytes that every target, and the API service's messages, store. `None` for null.
///
/// # Safety
/// `pointer` is null or addresses [`USER_AREA`] readable bytes.
unsafe fn user_area(pointer: *const c_char) -> Option<[u8; 16]> {
    (!pointer.is_null()).then(|| {
        let mut area = [0; 16];
        // SAFETY: the caller's guarantee of `USER_AREA` readable bytes, which `area` holds.
        unsafe {
            std::ptr::copy_nonoverlapping(pointer.cast::<u8>(), area.as_mut_ptr(), USER_AREA)
        };
        area
    })
}

/// The names a macrospace call lists, `None` for a null list.
///
/// # Safety
/// `names` is null or addresses `count` pointers, each as [`text`] asks.
unsafe fn names(count: usize, names: *const *const c_char) -> Option<Vec<Vec<u8>>> {
    if names.is_null() {
        return None;
    }
    // SAFETY: the caller's guarantee.
    let list = unsafe { std::slice::from_raw_parts(names, count) };
    // SAFETY: as above, for each element.
    Some(
        list.iter()
            .map(|&each| unsafe { name(each) }.to_vec())
            .collect(),
    )
}

/// Hands `bytes` back through `data`: into the caller's buffer where it is strictly shorter than
/// the buffer, else into a new block `RexxFreeMemory` releases, with a NUL after the bytes.
/// `false` where no block could be allocated.
///
/// # Safety
/// `data` addresses an initialised `RXSTRING` whose non-null `strptr` has `strlength` writable
/// bytes.
unsafe fn hand_back(data: *mut RXSTRING, bytes: &[u8]) -> bool {
    // SAFETY: the caller's guarantee.
    let data = unsafe { &mut *data };
    if !data.strptr.is_null() && bytes.len() < data.strlength {
        // SAFETY: the buffer holds `strlength` bytes, more than `bytes.len()`.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.strptr.cast(), bytes.len()) };
        data.strlength = bytes.len();
        return true;
    }
    // SAFETY: `malloc` has no precondition.
    let block = unsafe { libc::malloc(bytes.len() + 1) }.cast::<u8>();
    if block.is_null() {
        return false;
    }
    // SAFETY: the block holds `bytes.len() + 1` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), block, bytes.len());
        block.add(bytes.len()).write(0);
    }
    data.strptr = block.cast();
    data.strlength = bytes.len();
    true
}

fn queue_time(time: Timestamp) -> RexxQueueTime {
    RexxQueueTime {
        hours: time.hours,
        minutes: time.minutes,
        seconds: time.seconds,
        hundredths: 0,
        day: time.day,
        month: time.month,
        year: time.year,
        weekday: time.weekday,
        microseconds: 0,
        yearday: u32::from(time.yearday),
    }
}

/// `RexxPullFromQueue` and `RexxPullQueue`: the status, with the item's time where an item was
/// handed back.
///
/// # Safety
/// As [`hand_back`], and `name` as [`text`].
unsafe fn pull(
    name: *const c_char,
    data: *mut RXSTRING,
    wait: usize,
) -> (RexxReturnCode, Option<Timestamp>) {
    // SAFETY: the caller's guarantee.
    let (status, item) = capi::pull_queue(unsafe { text(name) }, u64::cast_from(wait));
    let Some(item) = item else {
        return (code(status), None);
    };
    // SAFETY: the caller's guarantee.
    if !data.is_null() && !unsafe { hand_back(data, &item.data) } {
        return (code(capi::MEMORY_FAILURE), None);
    }
    (code(status), Some(item.time))
}

/// An entry-point registration.
///
/// # Safety
/// `name` and `user` as [`text`] and [`user_area`] ask; a non-null `entry` is a handler of
/// `registry`'s signature, mapped for the process's life.
unsafe fn register_entry(
    registry: Registry,
    name: *const c_char,
    entry: REXXPFN,
    user: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee that `entry` is such a handler.
    let Some(entry) = (unsafe { ClassicEntry::new(entry) }) else {
        return code(capi::BAD_ENTRY);
    };
    // SAFETY: the caller's guarantee.
    let status =
        unsafe { capi::register_entry(registry, self::name(name), entry, user_area(user)) };
    code(status)
}

/// A query: `*flags` is 0, then 1 when found, and `user` gets the stored area's first
/// [`USER_AREA`] bytes when found.
///
/// # Safety
/// As [`RexxQuerySubcom`].
unsafe fn query(
    registry: Registry,
    name: *const c_char,
    library: *const c_char,
    flags: *mut u16,
    user: *mut c_char,
) -> RexxReturnCode {
    if !flags.is_null() {
        // SAFETY: the caller's guarantee.
        unsafe { flags.write(0) };
    }
    // SAFETY: the caller's guarantee.
    let (status, area) =
        unsafe { capi::query_registration(registry, self::name(name), text(library)) };
    if status == 0 {
        if !flags.is_null() {
            // SAFETY: as above.
            unsafe { flags.write(1) };
        }
        if let Some(area) = area
            && !user.is_null()
        {
            // SAFETY: the caller's guarantee of `USER_AREA` writable bytes, which `area` holds.
            unsafe { std::ptr::copy_nonoverlapping(area.as_ptr(), user.cast::<u8>(), USER_AREA) };
        }
    }
    code(status)
}

/// A library registration. A null library or procedure name registers nothing
/// (`r[native.header.classic-functions.deviation.308]`).
///
/// # Safety
/// Each pointer as [`text`] or [`user_area`] asks.
unsafe fn register_library(
    registry: Registry,
    name: *const c_char,
    library: *const c_char,
    procedure: *const c_char,
    user: *const c_char,
    drop_authority: usize,
) -> RexxReturnCode {
    if library.is_null() || procedure.is_null() {
        return code(capi::BAD_ENTRY);
    }
    // SAFETY: the caller's guarantee, for each pointer.
    let status = unsafe {
        capi::register_library(
            registry,
            self::name(name),
            self::name(library),
            self::name(procedure),
            user_area(user),
            drop_authority,
        )
    };
    code(status)
}

/// `RexxRegisterSubcomDll`.
///
/// # Safety
/// Every pointer is null or what `api/rexx.h` declares.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterSubcomDll(
    name: *const c_char,
    library: *const c_char,
    procedure: *const c_char,
    user: *const c_char,
    drop_authority: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe {
        register_library(
            Registry::Subcom,
            name,
            library,
            procedure,
            user,
            drop_authority,
        )
    }
}

/// `RexxRegisterSubcomExe`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; a non-null `entry` is a `RexxSubcomHandler`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterSubcomExe(
    name: *const c_char,
    entry: REXXPFN,
    user: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { register_entry(Registry::Subcom, name, entry, user) }
}

/// `RexxQuerySubcom`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; a non-null `user` has two pointers' worth of writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQuerySubcom(
    name: *const c_char,
    library: *const c_char,
    flags: *mut u16,
    user: *mut c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { query(Registry::Subcom, name, library, flags, user) }
}

/// `RexxDeregisterSubcom`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxDeregisterSubcom(
    name: *const c_char,
    library: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(unsafe { capi::deregister(Registry::Subcom, self::name(name), text(library)) })
}

/// `RexxLoadSubcom`: loads `name`'s handler; the library is ignored.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxLoadSubcom(
    name: *const c_char,
    _library: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::load_subcom(unsafe { self::name(name) }))
}

/// `RexxRegisterExitDll`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterExitDll(
    name: *const c_char,
    library: *const c_char,
    procedure: *const c_char,
    user: *const c_char,
    drop_authority: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe {
        register_library(
            Registry::Exit,
            name,
            library,
            procedure,
            user,
            drop_authority,
        )
    }
}

/// `RexxRegisterExitExe`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; a non-null `entry` is a `RexxExitHandler`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterExitExe(
    name: *const c_char,
    entry: REXXPFN,
    user: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { register_entry(Registry::Exit, name, entry, user) }
}

/// `RexxDeregisterExit`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxDeregisterExit(
    name: *const c_char,
    library: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(unsafe { capi::deregister(Registry::Exit, self::name(name), text(library)) })
}

/// `RexxQueryExit`.
///
/// # Safety
/// As [`RexxQuerySubcom`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQueryExit(
    name: *const c_char,
    library: *const c_char,
    flags: *mut u16,
    user: *mut c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { query(Registry::Exit, name, library, flags, user) }
}

/// `RexxRegisterFunctionDll`: always owner-only.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterFunctionDll(
    name: *const c_char,
    library: *const c_char,
    procedure: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe {
        register_library(
            Registry::Function,
            name,
            library,
            procedure,
            std::ptr::null(),
            capi::OWNER_ONLY,
        )
    }
}

/// `RexxRegisterFunctionExe`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; a non-null `entry` is a `RexxFunctionHandler`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxRegisterFunctionExe(
    name: *const c_char,
    entry: REXXPFN,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { register_entry(Registry::Function, name, entry, std::ptr::null()) }
}

/// `RexxDeregisterFunction`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxDeregisterFunction(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(unsafe { capi::deregister(Registry::Function, self::name(name), None) })
}

/// `RexxQueryFunction`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQueryFunction(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::query_function(unsafe { self::name(name) }))
}

/// `RexxAddMacro`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxAddMacro(
    name: *const c_char,
    file: *const c_char,
    position: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee, for each pointer.
    code(unsafe { capi::add_macro(self::name(name), self::name(file), u64::cast_from(position)) })
}

/// `RexxDropMacro`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxDropMacro(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::drop_macro(unsafe { self::name(name) }))
}

/// `RexxSaveMacroSpace`: every macro where `names` is null.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; a non-null `names` addresses `count` names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxSaveMacroSpace(
    count: usize,
    names: *mut *const c_char,
    file: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee, for each pointer.
    code(unsafe { capi::save_macros(self::names(count, names), self::name(file)) })
}

/// `RexxLoadMacroSpace`: every macro where `names` is null.
///
/// # Safety
/// As [`RexxSaveMacroSpace`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxLoadMacroSpace(
    count: usize,
    names: *mut *const c_char,
    file: *const c_char,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee, for each pointer.
    code(unsafe { capi::load_macros(self::names(count, names), self::name(file)) })
}

/// `RexxQueryMacro`: `*position` is 0 where the macro is absent.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQueryMacro(name: *const c_char, position: *mut u16) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, found) = capi::query_macro(unsafe { self::name(name) });
    if !position.is_null() {
        // The service stores only position 1 or 2 (Deviation 185) and answers
        // 0 for an absent macro, so the header's `unsigned short` holds the
        // answer whole. A service started by an earlier build may hold another
        // position, which keeps its low bits, as ooRexx answers one.
        // SAFETY: the caller's guarantee.
        unsafe { position.write(u16::cast_truncate(found)) };
    }
    code(status)
}

/// `RexxReorderMacro`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxReorderMacro(name: *const c_char, position: usize) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::reorder_macro(
        unsafe { self::name(name) },
        u64::cast_from(position),
    ))
}

/// `RexxClearMacroSpace`.
#[unsafe(no_mangle)]
pub extern "C" fn RexxClearMacroSpace() -> RexxReturnCode {
    code(capi::clear_macros())
}

/// `RexxCreateQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; `name` has `size` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxCreateQueue(
    name: *mut c_char,
    size: usize,
    requested: *const c_char,
    duplicate: *mut usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, created, flag) = capi::create_queue(unsafe { text(requested) }, size);
    if let Some(created) = created
        && !name.is_null()
        && size > 0
    {
        let length = created.len().min(size - 1);
        // SAFETY: `name` holds `size` bytes, and `length + 1` is at most that.
        unsafe {
            std::ptr::copy_nonoverlapping(created.as_ptr(), name.cast::<u8>(), length);
            name.add(length).write(0);
        }
    }
    if let Some(flag) = flag
        && !duplicate.is_null()
    {
        // SAFETY: the caller's guarantee.
        unsafe { duplicate.write(usize::from(flag)) };
    }
    code(status)
}

/// `RexxOpenQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxOpenQueue(
    name: *const c_char,
    duplicate: *mut usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, flag) = capi::open_queue(unsafe { text(name) });
    if let Some(flag) = flag
        && !duplicate.is_null()
    {
        // SAFETY: the caller's guarantee.
        unsafe { duplicate.write(usize::from(flag)) };
    }
    code(status)
}

/// `RexxQueueExists`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQueueExists(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::queue_exists(unsafe { text(name) }))
}

/// `RexxDeleteQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxDeleteQueue(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::delete_queue(unsafe { text(name) }))
}

/// `RexxQueryQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxQueryQueue(name: *const c_char, count: *mut usize) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, found) = capi::query_queue(unsafe { text(name) });
    if let Some(found) = found
        && !count.is_null()
    {
        // SAFETY: the caller's guarantee.
        unsafe { count.write(usize::try_from(found).unwrap_or(usize::MAX)) };
    }
    code(status)
}

/// `RexxAddQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; `data` addresses a `CONSTRXSTRING` whose non-null `strptr` has
/// `strlength` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxAddQueue(
    name: *const c_char,
    data: *mut CONSTRXSTRING,
    flag: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let item = unsafe { data.as_ref() }
        .filter(|data| !data.strptr.is_null())
        // SAFETY: the caller's guarantee.
        .map(|data| unsafe { std::slice::from_raw_parts(data.strptr.cast::<u8>(), data.strlength) })
        .unwrap_or_default();
    // SAFETY: the caller's guarantee.
    code(capi::add_queue(
        unsafe { text(name) },
        item.to_vec(),
        u64::cast_from(flag),
    ))
}

/// `RexxPullFromQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`]; `data` addresses an initialised `RXSTRING` whose non-null
/// `strptr` has `strlength` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxPullFromQueue(
    name: *const c_char,
    data: *mut RXSTRING,
    time: *mut RexxQueueTime,
    wait: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, stamp) = unsafe { pull(name, data, wait) };
    if let Some(stamp) = stamp
        && !time.is_null()
    {
        // SAFETY: the caller's guarantee.
        unsafe { time.write(queue_time(stamp)) };
    }
    status
}

/// `RexxPullQueue`: `RexxPullFromQueue` with the older time stamp, `valid` set.
///
/// # Safety
/// As [`RexxPullFromQueue`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxPullQueue(
    name: *const c_char,
    data: *mut RXSTRING,
    time: *mut RexxLegacyQueueTime,
    wait: usize,
) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    let (status, stamp) = unsafe { pull(name, data, wait) };
    if let Some(stamp) = stamp
        && !time.is_null()
    {
        let stamp = queue_time(stamp);
        #[cfg(unix)]
        let older = RexxLegacyQueueTime {
            hours: stamp.hours,
            minutes: stamp.minutes,
            seconds: stamp.seconds,
            hundredths: 0,
            day: stamp.day,
            month: stamp.month,
            year: stamp.year,
            weekday: stamp.weekday,
            microseconds: 0,
            yearday: usize::cast_from(stamp.yearday),
            valid: 1,
        };
        #[cfg(windows)]
        let older = {
            let [
                year,
                month,
                weekday,
                day,
                hours,
                minutes,
                seconds,
                milliseconds,
            ] = system_time(&stamp);
            RexxLegacyQueueTime {
                year,
                month,
                weekday,
                day,
                hours,
                minutes,
                seconds,
                milliseconds,
            }
        };
        // SAFETY: the caller's guarantee.
        unsafe { time.write(older) };
    }
    status
}

/// The members of the Windows `SYSTEMTIME` that `RexxPullQueue` writes for `stamp`, in their
/// order: the whole year, the month from 1 for January, the weekday from 0 for Sunday, the day,
/// the hour, minute and second, and the milliseconds. `stamp` counts the month from 0 and the
/// year from 1900, as C's `struct tm` does.
#[cfg(any(windows, test))]
fn system_time(stamp: &RexxQueueTime) -> [u16; 8] {
    [
        stamp.year + 1900,
        stamp.month + 1,
        stamp.weekday,
        stamp.day,
        stamp.hours,
        stamp.minutes,
        stamp.seconds,
        u16::try_from(stamp.microseconds / 1000).expect("`queue_time` sets no microseconds"),
    ]
}

/// `RexxClearQueue`.
///
/// # Safety
/// As [`RexxRegisterSubcomDll`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxClearQueue(name: *const c_char) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    code(capi::clear_queue(unsafe { text(name) }))
}

/// `RexxCreateSessionQueue`.
#[unsafe(no_mangle)]
pub extern "C" fn RexxCreateSessionQueue() -> RexxReturnCode {
    code(capi::create_session_queue())
}

/// `RexxDeleteSessionQueue`.
#[unsafe(no_mangle)]
pub extern "C" fn RexxDeleteSessionQueue() -> RexxReturnCode {
    code(capi::delete_session_queue())
}

/// `RexxShutDownAPI`: does nothing and answers 1 (Resolution 1).
#[unsafe(no_mangle)]
pub extern "C" fn RexxShutDownAPI() -> RexxReturnCode {
    1
}

/// `RexxAllocateMemory`: `malloc`, so `free` releases the block too.
#[unsafe(no_mangle)]
pub extern "C" fn RexxAllocateMemory(size: usize) -> *mut c_void {
    // SAFETY: `malloc` has no precondition.
    unsafe { libc::malloc(size) }
}

/// `RexxFreeMemory`: `free`, answering 0.
///
/// # Safety
/// `block` is null or a block `RexxAllocateMemory` or `malloc` returned and not yet released.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RexxFreeMemory(block: *mut c_void) -> RexxReturnCode {
    // SAFETY: the caller's guarantee.
    unsafe { libc::free(block) };
    0
}

// Each export has the type `correxxt_api::exports` declares it with, which is what the
// headers in `include/` declare.
const _: () = {
    use correxxt_api::exports::signatures as declared;
    let _: declared::RexxRegisterSubcomDll = RexxRegisterSubcomDll;
    let _: declared::RexxRegisterSubcomExe = RexxRegisterSubcomExe;
    let _: declared::RexxQuerySubcom = RexxQuerySubcom;
    let _: declared::RexxDeregisterSubcom = RexxDeregisterSubcom;
    let _: declared::RexxLoadSubcom = RexxLoadSubcom;
    let _: declared::RexxRegisterExitDll = RexxRegisterExitDll;
    let _: declared::RexxRegisterExitExe = RexxRegisterExitExe;
    let _: declared::RexxDeregisterExit = RexxDeregisterExit;
    let _: declared::RexxQueryExit = RexxQueryExit;
    let _: declared::RexxRegisterFunctionDll = RexxRegisterFunctionDll;
    let _: declared::RexxRegisterFunctionExe = RexxRegisterFunctionExe;
    let _: declared::RexxDeregisterFunction = RexxDeregisterFunction;
    let _: declared::RexxQueryFunction = RexxQueryFunction;
    let _: declared::RexxAddMacro = RexxAddMacro;
    let _: declared::RexxDropMacro = RexxDropMacro;
    let _: declared::RexxSaveMacroSpace = RexxSaveMacroSpace;
    let _: declared::RexxLoadMacroSpace = RexxLoadMacroSpace;
    let _: declared::RexxQueryMacro = RexxQueryMacro;
    let _: declared::RexxReorderMacro = RexxReorderMacro;
    let _: declared::RexxClearMacroSpace = RexxClearMacroSpace;
    let _: declared::RexxCreateQueue = RexxCreateQueue;
    let _: declared::RexxOpenQueue = RexxOpenQueue;
    let _: declared::RexxQueueExists = RexxQueueExists;
    let _: declared::RexxDeleteQueue = RexxDeleteQueue;
    let _: declared::RexxQueryQueue = RexxQueryQueue;
    let _: declared::RexxAddQueue = RexxAddQueue;
    let _: declared::RexxPullFromQueue = RexxPullFromQueue;
    let _: declared::RexxPullQueue = RexxPullQueue;
    let _: declared::RexxClearQueue = RexxClearQueue;
    let _: declared::RexxCreateSessionQueue = RexxCreateSessionQueue;
    let _: declared::RexxDeleteSessionQueue = RexxDeleteSessionQueue;
    let _: declared::RexxShutDownAPI = RexxShutDownAPI;
    let _: declared::RexxAllocateMemory = RexxAllocateMemory;
    let _: declared::RexxFreeMemory = RexxFreeMemory;
};

#[cfg(test)]
mod tests {
    use super::*;

    /// An item queued on Thursday 17 December 2026 at 13:05:09 reads as that date in a
    /// `SYSTEMTIME`, though the stamp counts the month from 0 and the year from 1900.
    // spec: native.header.queue-time
    // spec: native.header.deviation.257
    #[test]
    fn a_system_time_counts_the_month_from_1_and_the_whole_year() {
        let stamp = queue_time(Timestamp {
            year: 126,
            month: 11,
            day: 17,
            weekday: 4,
            yearday: 350,
            hours: 13,
            minutes: 5,
            seconds: 9,
        });
        assert_eq!(system_time(&stamp), [2026, 12, 4, 17, 13, 5, 9, 0]);
    }
}

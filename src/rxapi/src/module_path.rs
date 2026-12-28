//! The file of the loaded module that holds this crate's code: the shared library a host loaded
//! the interpreter from, or the program itself where the crate is linked into it.
//!
//! Linux names each mapped file in `/proc/self/maps`, which is read here without `unsafe`. Apple's
//! systems have no such file and the standard library no call that answers for a library, so there
//! the loader is asked with `dladdr`, and on Windows with `GetModuleHandleExW` and
//! `GetModuleFileNameW`: these are the `unsafe` calls of this module.
// The loader's calls on Apple's systems and on Windows.
#![cfg_attr(any(target_vendor = "apple", windows), allow(unsafe_code))]

use std::path::PathBuf;

/// An address inside this crate's code, and so inside the module that holds it.
fn own_address() -> usize {
    let function: fn() -> Option<PathBuf> = own_file;
    #[expect(
        clippy::as_conversions,
        reason = "a function's address, which only `as` gives"
    )]
    let pointer = function as *const ();
    pointer.addr()
}

/// The file of the module that holds this code, as the system names it, or `None` where the
/// system does not say.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn own_file() -> Option<PathBuf> {
    let maps = std::fs::read("/proc/self/maps").ok()?;
    file_holding(&maps, own_address())
}

/// The file of the module that holds this code, as the loader names it, or `None` where the
/// loader does not say.
#[cfg(target_vendor = "apple")]
pub(crate) fn own_file() -> Option<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    let mut info = libc::Dl_info {
        dli_fname: std::ptr::null(),
        dli_fbase: std::ptr::null_mut(),
        dli_sname: std::ptr::null(),
        dli_saddr: std::ptr::null_mut(),
    };
    let address: *const libc::c_void = std::ptr::with_exposed_provenance(own_address());
    // SAFETY: `dladdr` only compares `address` with the modules' ranges and never reads through
    // it, and it writes `info`, a valid `Dl_info` this frame owns.
    let found = unsafe { libc::dladdr(address, &raw mut info) };
    if found == 0 || info.dli_fname.is_null() {
        return None;
    }
    // SAFETY: a nonzero answer with a non-null `dli_fname` points it at the loader's
    // NUL-terminated name of the module, which the loader keeps while the module is loaded, and
    // this module is loaded while its own code runs. The bytes are copied before returning.
    let name = unsafe { CStr::from_ptr(info.dli_fname) };
    // A module loaded by a relative path keeps that path, which names another file once the host
    // has changed its directory: such a name is no answer.
    Some(PathBuf::from(OsStr::from_bytes(name.to_bytes()))).filter(|name| name.is_absolute())
}

/// The file of the module that holds this code, as the loader names it, or `None` where the
/// loader does not say.
#[cfg(windows)]
pub(crate) fn own_file() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use correxxt_cast::CastFrom;
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };

    let address: *const u16 = std::ptr::with_exposed_provenance(own_address());
    let mut module = std::ptr::null_mut();
    // SAFETY: with FROM_ADDRESS the second argument is only an address, which the loader compares
    // with its modules' ranges and does not read through, and UNCHANGED_REFCOUNT takes no
    // reference that would need releasing. The handle is written to `module`, which this frame
    // owns.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address,
            &raw mut module,
        )
    };
    if found == 0 {
        return None;
    }
    // An extended-length path holds up to 32,767 UTF-16 code units and its terminating NUL.
    let mut name = vec![0u16; 32_768];
    let capacity = u32::try_from(name.len()).expect("the buffer's length fits a u32");
    // SAFETY: `module` is the module whose code runs here, so it stays loaded during the call, and
    // `name` is writable for `capacity` code units.
    let length =
        usize::cast_from(unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), capacity) });
    // A name that fills the buffer was cut short.
    if length == 0 || length >= name.len() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&name[..length])))
}

/// Elsewhere the module's file is not known.
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    windows
)))]
pub(crate) fn own_file() -> Option<PathBuf> {
    None
}

/// The file `maps`, a `/proc/<pid>/maps` listing, names for the mapping that holds `address`.
/// Each line is a range in hexadecimal, `start-end`, then the permissions, the offset, the device
/// and the inode, and then, after blanks, the path of a file, which may itself hold blanks. A
/// mapping of no file, or of a file since deleted, answers `None`.
#[cfg(unix)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "android", test)),
    expect(dead_code, reason = "only Linux lists its mappings in a file")
)]
fn file_holding(maps: &[u8], address: usize) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    maps.split(|&byte| byte == b'\n').find_map(|line| {
        let mut fields = line.splitn(6, |&byte| byte == b' ');
        let range = fields.next()?;
        let (start, end) = std::str::from_utf8(range).ok()?.split_once('-')?;
        let start = usize::from_str_radix(start, 16).ok()?;
        let end = usize::from_str_radix(end, 16).ok()?;
        if !(start..end).contains(&address) {
            return None;
        }
        let path = fields.nth(4)?.trim_ascii_start();
        if !path.starts_with(b"/") || path.ends_with(b" (deleted)") {
            return None;
        }
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(path)))
    })
}

#[cfg(test)]
mod tests;

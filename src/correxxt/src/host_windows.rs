//! Windows host operations.
#![allow(unsafe_code)]

use correxxt_cast::CastFrom;

/// Whether [`case_sensitive`] depends on its path.
pub(crate) const CASE_VARIES: bool = false;

/// Whether the file system that holds `path` tells names apart by their case: on Windows it does
/// not (`class.file.iscasesensitive`).
pub(crate) fn case_sensitive(_path: &std::path::Path) -> bool {
    false
}

/// The letters of the drives that the system lists, from `A`.
pub(crate) fn drive_letters() -> Vec<u8> {
    // SAFETY: GetLogicalDrives takes no argument and only answers a mask of the drives.
    let drives = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| drives & (1 << bit) != 0)
        .map(|bit| b'A' + bit)
        .collect()
}

pub(crate) fn pipe() -> std::io::Result<(std::io::PipeReader, std::io::PipeWriter)> {
    std::io::pipe()
}

pub(crate) fn spawning<T>(spawn: impl FnOnce() -> T) -> T {
    spawn()
}

pub(crate) fn standard_file(number: i32) -> std::io::Result<std::fs::File> {
    use std::os::windows::io::AsHandle as _;
    let owned = match number {
        0 => std::io::stdin().as_handle().try_clone_to_owned(),
        1 => std::io::stdout().as_handle().try_clone_to_owned(),
        2 => std::io::stderr().as_handle().try_clone_to_owned(),
        _ => return Err(std::io::Error::from_raw_os_error(6)), // ERROR_INVALID_HANDLE
    };
    owned.map(std::fs::File::from)
}

pub(crate) fn file_kind(file: &std::fs::File) -> u32 {
    use std::os::windows::io::AsRawHandle as _;
    // SAFETY: the file owns this handle for the duration of the query.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetFileType(file.as_raw_handle()) }
}

pub(crate) fn transient(file: &std::fs::File) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_CHAR, FILE_TYPE_PIPE};
    matches!(file_kind(file), FILE_TYPE_CHAR | FILE_TYPE_PIPE)
}

/// What a pipe holds for a read.
pub(crate) enum PipeState {
    /// This many bytes, none included, with its writers still there.
    Holds(u32),
    /// No bytes, and no writer that could send more.
    Ended,
}

/// The bytes that `pipe` holds, and those left of the message that it reads next, 0 for a pipe of
/// bytes.
fn peek(pipe: &impl std::os::windows::io::AsRawHandle) -> std::io::Result<(u32, u32)> {
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut available = 0;
    let mut message = 0;
    // SAFETY: the handle is live and the only non-null out parameters each point to a u32.
    let result = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            &mut message,
        )
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((available, message))
}

/// What `pipe` holds, without waiting; `None` where that cannot be learned.
pub(crate) fn pipe_state(pipe: &impl std::os::windows::io::AsRawHandle) -> Option<PipeState> {
    match peek(pipe) {
        Ok((available, _)) => Some(PipeState::Holds(available)),
        // ERROR_BROKEN_PIPE
        Err(error) if error.raw_os_error() == Some(109) => Some(PipeState::Ended),
        Err(_) => None,
    }
}

/// The bytes left of the message that `pipe` reads next; `None` for a pipe of bytes, or where
/// that cannot be learned.
pub(crate) fn message_rest(pipe: &std::fs::File) -> Option<usize> {
    let (_, message) = peek(pipe).ok()?;
    usize::try_from(message).ok().filter(|rest| *rest > 0)
}

/// Whether `pipe` holds no bytes, and a writer could still send some.
pub(crate) fn pipe_is_empty(pipe: &std::fs::File) -> bool {
    matches!(pipe_state(pipe), Some(PipeState::Holds(0)))
}

pub(crate) fn bytes_waiting(pipe: &impl std::os::windows::io::AsRawHandle) -> Option<u32> {
    match pipe_state(pipe)? {
        PipeState::Holds(bytes) => Some(bytes),
        PipeState::Ended => Some(0),
    }
}

pub(crate) fn terminate(process: &std::os::windows::io::OwnedHandle) {
    use std::os::windows::io::AsRawHandle as _;
    // SAFETY: the handle was cloned from the child this interpreter started.
    unsafe { windows_sys::Win32::System::Threading::TerminateProcess(process.as_raw_handle(), 1) };
}

/// Checks for child exit, waiting briefly only when its pipe has no data.
pub(crate) fn child_ended(process: &std::os::windows::io::OwnedHandle, pipe_empty: bool) -> bool {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    // SAFETY: the handle is a live process handle with synchronization rights.
    let timeout = if pipe_empty { 10 } else { 0 };
    let status = unsafe { WaitForSingleObject(process.as_raw_handle(), timeout) };
    status == WAIT_OBJECT_0
}

fn file_path(path: &std::path::Path) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt as _;
    let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);
    Ok(wide)
}

pub(crate) fn copy_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::CopyFileW;
    let from = file_path(from)?;
    let to = file_path(to)?;
    // SAFETY: both pointers address live NUL-terminated paths.
    if unsafe { CopyFileW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn set_file_encryption(path: &std::path::Path, encrypted: bool) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{DecryptFileW, EncryptFileW};

    let path = file_path(path)?;
    // SAFETY: path is a NUL-terminated UTF-16 string live across the call.
    let done = unsafe {
        if encrypted {
            EncryptFileW(path.as_ptr())
        } else {
            DecryptFileW(path.as_ptr(), 0)
        }
    };
    if done == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn move_file(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let from = file_path(from)?;
    let to = file_path(to)?;
    // SAFETY: both pointers address live NUL-terminated paths.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Decodes the filesystem's UTC FILETIME counter in Windows local time.
pub(crate) fn local_file_time(ticks: u64) -> Option<windows_sys::Win32::Foundation::SYSTEMTIME> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
    };

    let ticks = ticks.to_le_bytes();
    let raw = FILETIME {
        dwLowDateTime: u32::from_le_bytes(ticks[..4].try_into().unwrap()),
        dwHighDateTime: u32::from_le_bytes(ticks[4..].try_into().unwrap()),
    };
    let mut utc = SYSTEMTIME::default();
    let mut civil = SYSTEMTIME::default();
    // SAFETY: all non-null pointers refer to distinct live structures.
    // The null zone uses the active Windows zone and its date-specific rules.
    let ok = unsafe {
        FileTimeToSystemTime(&raw, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut civil) != 0
    };
    ok.then_some(civil)
}

/// Writes the modification time, interpreting `civil` in Windows local time.
pub(crate) fn set_local_file_time(
    file: &std::fs::File,
    civil: &windows_sys::Win32::Foundation::SYSTEMTIME,
) -> Option<()> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Storage::FileSystem::SetFileTime,
        System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTimeEx},
    };

    let mut utc = SYSTEMTIME::default();
    let mut raw = FILETIME::default();
    // SAFETY: both conversions use distinct live structures. The file
    // handle stays open and null leaves creation and access unchanged.
    let ok = unsafe {
        TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(), civil, &mut utc) != 0
            && SystemTimeToFileTime(&utc, &mut raw) != 0
            && SetFileTime(
                file.as_raw_handle(),
                std::ptr::null(),
                std::ptr::null(),
                &raw,
            ) != 0
    };
    ok.then_some(())
}

pub(crate) fn console_info()
-> Option<windows_sys::Win32::System::Console::CONSOLE_SCREEN_BUFFER_INFO> {
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle, STD_OUTPUT_HANDLE,
    };

    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: info is writable and GetConsoleScreenBufferInfo validates the handle.
    let ok = unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) };
    (ok != 0).then_some(info)
}

pub(crate) fn resize_console_buffer(rows: i16, columns: i16) -> i64 {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Console::{COORD, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleScreenBufferSize},
    };

    // SAFETY: SetConsoleScreenBufferSize validates the dimensions and handle.
    unsafe {
        let size = COORD {
            X: columns,
            Y: rows,
        };
        if SetConsoleScreenBufferSize(GetStdHandle(STD_OUTPUT_HANDLE), size) != 0 {
            0
        } else {
            i64::from(GetLastError())
        }
    }
}

pub(crate) fn set_console_window([top, left, bottom, right]: [i16; 4]) -> i64 {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Console::{GetStdHandle, SMALL_RECT, STD_OUTPUT_HANDLE, SetConsoleWindowInfo},
    };

    // SAFETY: the rectangle lives through the call, which validates the handle.
    unsafe {
        let rect = SMALL_RECT {
            Top: top,
            Left: left,
            Bottom: bottom,
            Right: right,
        };
        if SetConsoleWindowInfo(GetStdHandle(STD_OUTPUT_HANDLE), 1, &rect) != 0 {
            0
        } else {
            i64::from(GetLastError())
        }
    }
}

/// Clears the console screen buffer and moves the cursor back to its origin.
pub(crate) fn clear_console() -> i64 {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Console::{
            CONSOLE_SCREEN_BUFFER_INFO, COORD, FillConsoleOutputAttribute,
            FillConsoleOutputCharacterW, GetConsoleScreenBufferInfo, GetStdHandle,
            STD_OUTPUT_HANDLE, SetConsoleCursorPosition,
        },
    };

    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: info is writable and the console functions validate the handle.
    unsafe {
        let console = GetStdHandle(STD_OUTPUT_HANDLE);
        if GetConsoleScreenBufferInfo(console, &mut info) == 0 {
            return i64::from(GetLastError());
        }
        let area =
            u32::from(info.dwSize.X.unsigned_abs()) * u32::from(info.dwSize.Y.unsigned_abs());
        let origin = COORD { X: 0, Y: 0 };
        let mut written = 0;
        if FillConsoleOutputCharacterW(console, u16::from(b' '), area, origin, &mut written) == 0
            || FillConsoleOutputAttribute(console, info.wAttributes, area, origin, &mut written)
                == 0
            || SetConsoleCursorPosition(console, origin) == 0
        {
            return i64::from(GetLastError());
        }
    }
    0
}

/// The drive containing the Windows installation.
pub(crate) fn boot_drive() -> Option<[u8; 2]> {
    use std::path::{Component, Path, Prefix};
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

    let directory = system_path(GetSystemWindowsDirectoryW)?;
    match Path::new(&directory).components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some([drive, b':']),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn system_directory() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    system_path(GetSystemDirectoryW)
}

pub(crate) fn file_name_spelling(path: &std::path::Path, short: bool) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetLongPathNameW, GetShortPathNameW};

    let path = file_path(path).ok()?;
    let convert = if short {
        GetShortPathNameW
    } else {
        GetLongPathNameW
    };
    wide_path_answer(|buffer, capacity| {
        // SAFETY: path is NUL-terminated, and buffer is writable for capacity UTF-16 units.
        unsafe { convert(path.as_ptr(), buffer, capacity) }
    })
}

fn system_path(query: unsafe extern "system" fn(*mut u16, u32) -> u32) -> Option<String> {
    wide_path_answer(|buffer, capacity| {
        // SAFETY: buffer is writable for capacity UTF-16 units.
        unsafe { query(buffer, capacity) }
    })
}

/// These Win32 queries return the required capacity, including the
/// terminator, if the supplied buffer cannot hold the path.
fn wide_path_answer(query: impl Fn(*mut u16, u32) -> u32) -> Option<String> {
    let mut buffer = vec![0; 260];
    loop {
        let capacity = u32::try_from(buffer.len()).ok()?;
        let count = query(buffer.as_mut_ptr(), capacity);
        if count == 0 {
            return None;
        }
        if count < capacity {
            return String::from_utf16(&buffer[..usize::cast_from(count)]).ok();
        }
        buffer.resize(usize::cast_from(count).checked_add(1)?, 0);
    }
}

/// Returns the volume label and filesystem name. The root includes a trailing backslash.
pub(crate) fn volume_names(root: &std::path::Path) -> Option<(String, String)> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;

    let root = file_path(root).ok()?;
    let mut label = [0; 261];
    let mut filesystem = [0; 261];
    // SAFETY: root ends in NUL, and both output buffers have the advertised capacity.
    let result = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            u32::try_from(label.len()).expect("261 units"),
            null_mut(),
            null_mut(),
            null_mut(),
            filesystem.as_mut_ptr(),
            u32::try_from(filesystem.len()).expect("261 units"),
        )
    };
    if result == 0 {
        return None;
    }
    Some((
        String::from_utf16_lossy(label.split(|unit| *unit == 0).next()?),
        String::from_utf16_lossy(filesystem.split(|unit| *unit == 0).next()?),
    ))
}

/// Returns the free bytes on the volume and its total size.
pub(crate) fn volume_space(root: &std::path::Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let root = file_path(root).ok()?;
    let mut free = 0;
    let mut total = 0;
    // SAFETY: root ends in NUL and the non-null outputs are writable u64s.
    let result =
        unsafe { GetDiskFreeSpaceExW(root.as_ptr(), std::ptr::null_mut(), &mut total, &mut free) };
    (result != 0).then_some((free, total))
}

/// Read the running version regardless of the caller's application manifest.
pub(crate) fn windows_version() -> Option<String> {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>())
            .expect("a small struct"),
        ..Default::default()
    };
    // SAFETY: info is writable and its size identifies the structure version.
    let status = unsafe { RtlGetVersion(&mut info) };
    (status >= 0).then(|| {
        format!(
            "Windows {}.{}.{}",
            info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
        )
    })
}

/// The bit for each drive letter currently assigned by Windows.
pub(crate) fn logical_drives() -> Option<u32> {
    use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
    // SAFETY: GetLogicalDrives has no parameters or memory to validate.
    let drives = unsafe { GetLogicalDrives() };
    (drives != 0).then_some(drives)
}

pub(crate) fn drive_type(letter: u8) -> u32 {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: root is NUL-terminated and lives through the query.
    unsafe { GetDriveTypeW(root.as_ptr()) }
}

/// Enumerates a Windows search path whose final component can contain wildcards.
pub(crate) fn find_files(
    search: &std::path::Path,
) -> Vec<windows_sys::Win32::Storage::FileSystem::WIN32_FIND_DATAW> {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{FindClose, FindFirstFileW, FindNextFileW, WIN32_FIND_DATAW},
    };

    let Ok(search) = file_path(search) else {
        return Vec::new();
    };
    let mut entry = WIN32_FIND_DATAW::default();
    // SAFETY: search is NUL terminated and entry is a live writable structure.
    let handle = unsafe { FindFirstFileW(search.as_ptr(), &mut entry) };
    if handle == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut entries = vec![entry];
    // SAFETY: the handle came from FindFirstFileW and entry remains writable.
    while unsafe { FindNextFileW(handle, &mut entry) } != 0 {
        entries.push(entry);
    }
    // SAFETY: this is the search handle returned by FindFirstFileW.
    unsafe { FindClose(handle) };
    entries
}

/// The name that its directory stores for the entry `name` names, its long name in the case it was
/// made in, or `None` where there is no such entry.
pub(crate) fn stored_name(name: &[u8]) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStringExt as _;
    let path = crate::paths::os_path(name);
    let [entry] = find_files(path).try_into().ok()?;
    let length = entry
        .cFileName
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(entry.cFileName.len());
    let stored = std::ffi::OsString::from_wide(&entry.cFileName[..length]);
    stored.into_string().ok().map(String::into_bytes)
}

pub(crate) fn set_file_attributes(path: &std::path::Path, attributes: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;

    let Ok(path) = file_path(path) else {
        return false;
    };
    // SAFETY: path is NUL terminated and remains live for the call.
    unsafe { SetFileAttributesW(path.as_ptr(), attributes) != 0 }
}

pub(crate) fn decode_code_page(page: u32, flags: u32, bytes: &[u8]) -> Result<Vec<u16>, u32> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, GetLastError},
        Globalization::MultiByteToWideChar,
    };

    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let length = i32::try_from(bytes.len()).map_err(|_| ERROR_INVALID_PARAMETER)?;
    // SAFETY: bytes contains length readable bytes. A null destination and
    // zero capacity ask the API to compute the required number of code units.
    let needed = unsafe { MultiByteToWideChar(page, flags, bytes.as_ptr(), length, null_mut(), 0) };
    if needed == 0 {
        // SAFETY: reads the calling thread's error for the immediately preceding call.
        return Err(unsafe { GetLastError() });
    }
    let mut wide = vec![0; needed as usize];
    // SAFETY: wide has room for needed units and does not alias bytes.
    let written = unsafe {
        MultiByteToWideChar(
            page,
            flags,
            bytes.as_ptr(),
            length,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written == 0 {
        // SAFETY: reads the calling thread's error for the immediately preceding call.
        return Err(unsafe { GetLastError() });
    }
    wide.truncate(written as usize);
    Ok(wide)
}

pub(crate) fn encode_code_page(
    page: u32,
    flags: u32,
    wide: &[u16],
    default: Option<[u8; 2]>,
) -> Result<(Vec<u8>, bool), u32> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, GetLastError},
        Globalization::{CP_UTF7, CP_UTF8, WideCharToMultiByte},
    };

    if wide.is_empty() {
        return Ok((Vec::new(), false));
    }
    let length = i32::try_from(wide.len()).map_err(|_| ERROR_INVALID_PARAMETER)?;
    let mut used = 0;
    // The UTF code pages require both substitution pointers to be null. A
    // pseudo code page can stand for one of them (the system's ANSI or OEM
    // code page is 65001 when Windows uses UTF-8 for its locale), so the test
    // is made on the page it resolves to.
    let (replacement, used_pointer) = if matches!(resolved_code_page(page), CP_UTF7 | CP_UTF8) {
        (null(), null_mut())
    } else {
        (
            default.as_ref().map_or(null(), |bytes| bytes.as_ptr()),
            &raw mut used,
        )
    };
    // SAFETY: the input has length readable units, the optional replacement
    // has room for the longest replacement character, and a null output with
    // zero capacity asks the API for the required buffer size.
    let needed = unsafe {
        WideCharToMultiByte(
            page,
            flags,
            wide.as_ptr(),
            length,
            null_mut(),
            0,
            replacement,
            used_pointer,
        )
    };
    if needed == 0 {
        // SAFETY: reads the calling thread's error for the immediately preceding call.
        return Err(unsafe { GetLastError() });
    }
    let mut bytes = vec![0; needed as usize];
    // SAFETY: bytes has room for needed bytes; the remaining pointers have
    // the same valid backing memory as in the size query.
    let written = unsafe {
        WideCharToMultiByte(
            page,
            flags,
            wide.as_ptr(),
            length,
            bytes.as_mut_ptr(),
            needed,
            replacement,
            used_pointer,
        )
    };
    if written == 0 {
        // SAFETY: reads the calling thread's error for the immediately preceding call.
        return Err(unsafe { GetLastError() });
    }
    bytes.truncate(written as usize);
    Ok((bytes, used != 0))
}

/// The code page `page` stands for: the pseudo code pages `CP_ACP`,
/// `CP_OEMCP`, `CP_MACCP` and `CP_THREAD_ACP` resolve to the page Windows uses
/// for them, and any other page is itself.
fn resolved_code_page(page: u32) -> u32 {
    use windows_sys::Win32::Globalization::{
        CP_ACP, CP_MACCP, CP_OEMCP, CP_THREAD_ACP, CPINFOEXW, GetACP, GetCPInfoExW, GetOEMCP,
    };

    match page {
        // SAFETY: both functions take no arguments and only read system state.
        CP_ACP => unsafe { GetACP() },
        // SAFETY: as above.
        CP_OEMCP => unsafe { GetOEMCP() },
        CP_MACCP | CP_THREAD_ACP => {
            let mut info = CPINFOEXW::default();
            // SAFETY: info is a live, writable CPINFOEXW.
            if unsafe { GetCPInfoExW(page, 0, &mut info) } != 0 {
                info.CodePage
            } else {
                page
            }
        }
        page => page,
    }
}

/// Whether two profile names (sections or keys) are the same name: the
/// profile API matches them without regard to case.
pub(crate) fn profile_name_eq(left: &[u16], right: &[u16]) -> bool {
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

    let (Ok(left_length), Ok(right_length)) =
        (i32::try_from(left.len()), i32::try_from(right.len()))
    else {
        return false;
    };
    // SAFETY: both slices are readable for the lengths passed.
    unsafe {
        CompareStringOrdinal(left.as_ptr(), left_length, right.as_ptr(), right_length, 1)
            == CSTR_EQUAL
    }
}

pub(crate) fn read_profile(
    file: &[u16],
    section: Option<&[u16]>,
    key: Option<&[u16]>,
    fallback: Option<&[u16]>,
) -> Option<Vec<u16>> {
    use windows_sys::Win32::System::WindowsProgramming::GetPrivateProfileStringW;

    let string = |value: Option<&[u16]>| value.map_or(std::ptr::null(), <[u16]>::as_ptr);
    let mut buffer = vec![0; 256];
    loop {
        // SAFETY: the callers pass NUL-terminated strings, and the output
        // buffer is writable for the specified number of units.
        let count = unsafe {
            GetPrivateProfileStringW(
                string(section),
                string(key),
                string(fallback),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                file.as_ptr(),
            )
        } as usize;
        let terminator = if key.is_some() { 1 } else { 2 };
        if count < buffer.len() - terminator {
            buffer.truncate(count);
            return Some(buffer);
        }
        // A profile read has no size limit of its own; this one stops at
        // 16M units (32 MiB), far above any real profile file, rather than
        // growing without bound.
        if buffer.len() >= 1 << 24 {
            return None;
        }
        buffer.resize(buffer.len() * 2, 0);
    }
}

pub(crate) fn write_profile(
    file: &[u16],
    section: &[u16],
    key: Option<&[u16]>,
    value: Option<&[u16]>,
) -> bool {
    use windows_sys::Win32::System::WindowsProgramming::WritePrivateProfileStringW;

    let string = |value: Option<&[u16]>| value.map_or(std::ptr::null(), <[u16]>::as_ptr);
    // SAFETY: the callers pass live NUL-terminated strings and the optional
    // null pointers request removal of the key or section.
    unsafe {
        WritePrivateProfileStringW(section.as_ptr(), string(key), string(value), file.as_ptr()) != 0
    }
}

pub(crate) fn move_console_cursor(row: i16, column: i16) {
    use windows_sys::Win32::System::Console::{
        COORD, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleCursorPosition,
    };

    // SAFETY: both APIs validate the arguments and the coordinate is passed by value.
    unsafe {
        SetConsoleCursorPosition(GetStdHandle(STD_OUTPUT_HANDLE), COORD { X: column, Y: row })
    };
}

pub(crate) fn set_console_cursor_visible(visible: bool) -> i64 {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Console::{
            CONSOLE_CURSOR_INFO, GetConsoleCursorInfo, GetStdHandle, STD_OUTPUT_HANDLE,
            SetConsoleCursorInfo,
        },
    };

    let mut cursor = CONSOLE_CURSOR_INFO::default();
    // SAFETY: both APIs validate this handle; cursor is a live writable struct.
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if GetConsoleCursorInfo(handle, &mut cursor) == 0 {
            return i64::from(GetLastError());
        }
        cursor.bVisible = i32::from(visible);
        if SetConsoleCursorInfo(handle, &cursor) == 0 {
            return i64::from(GetLastError());
        }
    }
    0
}

pub(crate) fn read_console_screen(row: i16, column: i16, requested: u32) -> Vec<u8> {
    use windows_sys::Win32::System::Console::{
        CHAR_INFO, COMMON_LVB_TRAILING_BYTE, COORD, GetStdHandle, ReadConsoleOutputW, SMALL_RECT,
        STD_OUTPUT_HANDLE,
    };

    let Some(info) = console_info() else {
        return Vec::new();
    };
    let (width, height) = (info.dwSize.X, info.dwSize.Y);
    if !(0..height).contains(&row) || !(0..width).contains(&column) {
        return Vec::new();
    }
    let (Ok(cells_per_row), Ok(rows_left), Ok(first_column)) = (
        u32::try_from(width),
        u32::try_from(height - row),
        u32::try_from(column),
    ) else {
        return Vec::new();
    };
    let mut cells_left = (cells_per_row * rows_left - first_column).min(requested);
    // The read counts cells, not characters: a full-width character fills two
    // cells, the second marked as its trailing byte, and is taken once. It is
    // read one row at a time, so no call needs more than one row's buffer, but
    // the result holds the whole region asked for: a read with no length over
    // a large screen buffer is as large as that buffer.
    let mut wide = Vec::new();
    let mut cells = Vec::new();
    let (mut y, mut x) = (row, column);
    while cells_left > 0 && y < height {
        let Ok(row_cells) = u32::try_from(width - x) else {
            break;
        };
        let count = row_cells.min(cells_left);
        let (Ok(count_x), Ok(last)) = (i16::try_from(count), i16::try_from(count - 1)) else {
            break;
        };
        cells.clear();
        cells.resize(usize::from(count_x.unsigned_abs()), CHAR_INFO::default());
        let mut region = SMALL_RECT {
            Left: x,
            Top: y,
            Right: x + last,
            Bottom: y,
        };
        // SAFETY: cells holds count CHAR_INFOs, matching the buffer size of
        // count by 1, and region is a live, writable rectangle.
        let ok = unsafe {
            ReadConsoleOutputW(
                GetStdHandle(STD_OUTPUT_HANDLE),
                cells.as_mut_ptr(),
                COORD { X: count_x, Y: 1 },
                COORD { X: 0, Y: 0 },
                &mut region,
            )
        };
        if ok == 0 {
            break;
        }
        for cell in &cells {
            if cell.Attributes & COMMON_LVB_TRAILING_BYTE != 0 {
                continue;
            }
            // SAFETY: ReadConsoleOutputW fills the UnicodeChar member.
            wide.push(unsafe { cell.Char.UnicodeChar });
        }
        cells_left -= count;
        y += 1;
        x = 0;
    }
    String::from_utf16_lossy(&wide).into_bytes()
}

pub(crate) fn printers() -> std::io::Result<Vec<[String; 3]>> {
    use std::{mem::MaybeUninit, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::ERROR_INSUFFICIENT_BUFFER,
        Graphics::Printing::{
            EnumPrintersW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_2W,
        },
    };

    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let stride = std::mem::size_of::<PRINTER_INFO_2W>();
    let mut buffer: Vec<MaybeUninit<PRINTER_INFO_2W>> = Vec::new();
    loop {
        let length = (buffer.len() * stride) as u32;
        let mut needed = 0;
        let mut count = 0;
        let data = if length == 0 {
            null_mut()
        } else {
            buffer.as_mut_ptr().cast()
        };
        // SAFETY: the buffer is suitably aligned and has length bytes. Both
        // output sizes refer to separate live u32s.
        let ok =
            unsafe { EnumPrintersW(flags, null_mut(), 2, data, length, &mut needed, &mut count) };
        if ok == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) || needed <= length {
                return Err(error);
            }
            let units = (needed as usize).div_ceil(stride);
            if units > u32::MAX as usize / stride {
                return Err(std::io::ErrorKind::OutOfMemory.into());
            }
            buffer.resize_with(units, MaybeUninit::uninit);
            continue;
        }
        let buffer_limit = data.addr() + length as usize;
        let entries = buffer
            .iter()
            .take(count as usize)
            .map(|entry| {
                // SAFETY: a successful level-2 result initialized its count
                // of entries at the beginning of the buffer.
                let entry = unsafe { entry.assume_init_ref() };
                [entry.pPrinterName, entry.pDriverName, entry.pPortName].map(|text| {
                    if text.addr() < data.addr()
                        || text.addr() >= buffer_limit
                        || !text.is_aligned()
                    {
                        return String::new();
                    }
                    let units = (buffer_limit - text.addr()) / 2;
                    for offset in 0..units {
                        // SAFETY: the spooler initializes the returned NUL-terminated
                        // string, and each read stays inside the result buffer.
                        if unsafe { *text.add(offset) } == 0 {
                            // SAFETY: all offset preceding code units were read above.
                            let name = unsafe { std::slice::from_raw_parts(text, offset) };
                            return String::from_utf16_lossy(name);
                        }
                    }
                    String::new()
                })
            })
            .collect();
        return Ok(entries);
    }
}

/// Windows-facing RexxUtil arguments use UTF-8, with the active ANSI code
/// page for legacy bytes that are not UTF-8.
pub(crate) fn legacy_windows_text(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::CP_ACP;
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_owned()),
        Err(_) => String::from_utf16(&decode_code_page(CP_ACP, 0, bytes).ok()?).ok(),
    }
}

pub(crate) fn printer_name_eq(left: &str, right: &str) -> bool {
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
    let left: Vec<_> = left.encode_utf16().chain([0]).collect();
    let right: Vec<_> = right.encode_utf16().chain([0]).collect();
    // SAFETY: both pointers address live NUL-terminated UTF-16 strings.
    unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) == CSTR_EQUAL }
}

pub(crate) fn default_printer() -> Option<String> {
    use windows_sys::Win32::Graphics::Printing::GetDefaultPrinterW;

    let mut name = Vec::<u16>::new();
    loop {
        let mut needed = name.len() as u32;
        let output = if name.is_empty() {
            std::ptr::null_mut()
        } else {
            name.as_mut_ptr()
        };
        // SAFETY: a null buffer queries the size; otherwise output covers
        // needed writable UTF-16 units.
        if unsafe { GetDefaultPrinterW(output, &mut needed) } != 0 {
            let end = name.iter().position(|&unit| unit == 0)?;
            return Some(String::from_utf16_lossy(&name[..end]));
        }
        if needed as usize <= name.len() {
            return None;
        }
        name.resize(needed as usize, 0);
    }
}

pub(crate) fn set_default_printer(name: &str) -> u32 {
    use windows_sys::Win32::{Foundation::GetLastError, Graphics::Printing::SetDefaultPrinterW};
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: name is a live NUL-terminated string.
    unsafe {
        if SetDefaultPrinterW(name.as_ptr()) == 0 {
            return GetLastError();
        }
    }
    0
}

#[path = "host_windows/console_input.rs"]
mod console_input;
#[path = "host_windows/processes.rs"]
mod processes;

pub(crate) use console_input::{ConsoleKey, Handover};
pub(crate) use processes::interrupt_command;

// Greenthread waits can use different workers. Keep incomplete UTF-16
// characters and unread bytes with the serialized console input.
#[expect(clippy::disallowed_methods, reason = "Windows forks no process")]
static CONSOLE_INPUT: std::sync::LazyLock<std::sync::Mutex<console_input::ConsoleInput>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

/// Keeps a key that no call took for the next call of [`console_key`].
pub(crate) fn keep_console_key(key: ConsoleKey) {
    if key.0.is_some() {
        CONSOLE_INPUT.lock().expect("console input lock").keep(key);
    }
}

/// Waits for a key and gives it to `offer`, or gives no key once `stopped` is set or without a
/// console. A key that `offer` answers stays for the next call, before any that comes later.
pub(crate) fn console_key(
    stopped: &std::sync::atomic::AtomicBool,
    offer: impl Fn(ConsoleKey) -> Option<ConsoleKey>,
) {
    use std::sync::{Mutex, TryLockError, atomic::Ordering};
    use windows_sys::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            Console::{
                GetConsoleCP, GetConsoleMode, GetStdHandle, INPUT_RECORD, KEY_EVENT,
                PeekConsoleInputW, ReadConsoleInputW, STD_INPUT_HANDLE,
            },
            Threading::{Sleep, WaitForSingleObject},
        },
    };

    // Taken before the reader's lock is given up, so that the next reader finds a key that was
    // given back.
    let give = |key| {
        if let Some(key) = offer(key) {
            keep_console_key(key);
        }
    };
    #[expect(clippy::disallowed_methods, reason = "Windows forks no process")]
    static READER: Mutex<()> = Mutex::new(());
    let mut mode = 0;
    // SAFETY: GetStdHandle supplies a borrowed standard handle; it is validated
    // by GetConsoleMode and the pointer to mode is live and writable.
    let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if unsafe { GetConsoleMode(handle, &mut mode) } == 0 {
        return give((None, Vec::new()));
    }
    while !stopped.load(Ordering::Relaxed) {
        // One worker reads at a time, so that keys are taken in order. Console I/O never holds the
        // shared state lock. Other workers can cancel even if an independent console reader drains
        // the input.
        let _reader = match READER.try_lock() {
            Ok(reader) => reader,
            Err(TryLockError::WouldBlock) => {
                // SAFETY: this worker waits briefly without blocking a Rexx activity.
                unsafe { Sleep(1) };
                continue;
            }
            Err(TryLockError::Poisoned(_)) => break,
        };
        let unread = CONSOLE_INPUT.lock().expect("console input lock").unread();
        if let Some(key) = unread {
            if let Some(key) = offer(key) {
                let mut input = CONSOLE_INPUT.lock().expect("console input lock");
                input.put_back(key);
            }
            return;
        }
        // SAFETY: the console handle was validated above and is not owned here.
        match unsafe { WaitForSingleObject(handle, 30) } {
            WAIT_TIMEOUT => continue,
            WAIT_OBJECT_0 => {}
            _ => break,
        }
        if stopped.load(Ordering::Relaxed) {
            break;
        }
        let mut event = INPUT_RECORD::default();
        let mut count = 0;
        // SAFETY: both outputs point into distinct live stack locals.
        if unsafe { PeekConsoleInputW(handle, &mut event, 1, &mut count) } == 0 {
            break;
        }
        if count == 0 {
            continue;
        }
        // SAFETY: both outputs point into distinct live stack locals.
        if unsafe { ReadConsoleInputW(handle, &mut event, 1, &mut count) } == 0 || count == 0 {
            break;
        }
        if u32::from(event.EventType) != KEY_EVENT {
            continue;
        }
        // SAFETY: KEY_EVENT identifies the initialized union member.
        let key = unsafe { event.Event.KeyEvent };
        if key.bKeyDown == 0 {
            continue;
        }
        // SAFETY: this event was read using ReadConsoleInputW.
        let unit = unsafe { key.uChar.UnicodeChar };
        let mut input = CONSOLE_INPUT.lock().expect("console input lock");
        if unit == 0 {
            if let Some([prefix, scan]) = extended_console_key(&key) {
                input.high_surrogate = None;
                input.bytes.push_back(scan);
                drop(input);
                return give((Some(prefix), Vec::new()));
            }
            continue;
        }
        if let Some((units, length)) = input.character(unit) {
            let units = &units[..length];
            // SAFETY: GetConsoleCP takes no pointers and reports this console's input code page.
            let page = unsafe { GetConsoleCP() };
            let Ok((bytes, _)) = encode_code_page(page, 0, units, None) else {
                continue;
            };
            let mut bytes = bytes.into_iter();
            let head = bytes.next();
            input.bytes.extend(bytes);
            drop(input);
            return give((head, String::from_utf16_lossy(units).into_bytes()));
        }
    }
    give((None, Vec::new()));
}

fn extended_console_key(
    key: &windows_sys::Win32::System::Console::KEY_EVENT_RECORD,
) -> Option<[u8; 2]> {
    use windows_sys::Win32::{
        System::Console::{
            ENHANCED_KEY, LEFT_ALT_PRESSED, LEFT_CTRL_PRESSED, RIGHT_ALT_PRESSED,
            RIGHT_CTRL_PRESSED, SHIFT_PRESSED,
        },
        UI::Input::KeyboardAndMouse::{
            VK_DELETE, VK_DOWN, VK_F1, VK_F10, VK_F11, VK_F12, VK_INSERT, VK_PRIOR,
        },
    };

    let modifiers = SHIFT_PRESSED
        | LEFT_CTRL_PRESSED
        | RIGHT_CTRL_PRESSED
        | LEFT_ALT_PRESSED
        | RIGHT_ALT_PRESSED;
    if key.dwControlKeyState & modifiers != 0 {
        return None;
    }
    let scan = match key.wVirtualKeyCode {
        VK_F11 => 0x85,
        VK_F12 => 0x86,
        VK_F1..=VK_F10 | VK_PRIOR..=VK_DOWN | VK_INSERT | VK_DELETE => {
            u8::try_from(key.wVirtualScanCode)
                .ok()
                .filter(|scan| *scan != 0)?
        }
        _ => return None,
    };
    let prefix = if key.dwControlKeyState & ENHANCED_KEY == 0 {
        0
    } else {
        0xe0
    };
    Some([prefix, scan])
}

pub(crate) fn wait_named_pipe(
    name: &[u16],
    timeout: i64,
    stopped: &std::sync::atomic::AtomicBool,
) -> u32 {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use windows_sys::Win32::{
        Foundation::{ERROR_OPERATION_ABORTED, ERROR_SEM_TIMEOUT, GetLastError},
        System::Pipes::WaitNamedPipeW,
    };

    let end = (timeout > 0).then(|| crate::sync::now() + Duration::from_millis(timeout as u64));
    loop {
        if stopped.load(Ordering::Relaxed) {
            return ERROR_OPERATION_ABORTED;
        }
        let slice = match end {
            Some(end) => {
                let remaining = end.saturating_duration_since(crate::sync::now());
                u32::try_from(remaining.as_millis().clamp(1, 100)).unwrap_or(100)
            }
            None if timeout < 0 => 100,
            None => 0, // The named pipe server's default timeout.
        };
        // SAFETY: name is the live NUL-terminated path supplied by RexxUtil.
        let code = unsafe {
            if WaitNamedPipeW(name.as_ptr(), slice) != 0 {
                return 0;
            }
            GetLastError()
        };
        if code != ERROR_SEM_TIMEOUT
            || timeout == 0
            || end.is_some_and(|end| crate::sync::now() >= end)
        {
            return code;
        }
    }
}

thread_local! {
    // The modal loop and timer callback run on the same pool thread.
    static MESSAGE_BOX_STOPPED: std::cell::Cell<*const std::sync::atomic::AtomicBool> =
        const { std::cell::Cell::new(std::ptr::null()) };
}

pub(crate) fn message_box(
    text: &[u16],
    title: &[u16],
    flags: u32,
    stopped: &std::sync::atomic::AtomicBool,
) -> u32 {
    use std::{ptr::null_mut, sync::atomic::Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, KillTimer, MessageBoxW, SetTimer};

    if stopped.load(Ordering::Relaxed) {
        return IDCANCEL as u32;
    }
    // SAFETY: timer callbacks run on this same thread during the modal loop.
    let timer = unsafe { SetTimer(null_mut(), 0, 25, Some(cancel_modal_dialog)) };
    if timer == 0 {
        return 0;
    }
    MESSAGE_BOX_STOPPED.set(std::ptr::from_ref(stopped));
    // SAFETY: the strings are live and NUL terminated; null selects no owner.
    let result = unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), flags) };
    MESSAGE_BOX_STOPPED.set(std::ptr::null());
    // SAFETY: timer is the identifier SetTimer returned on this thread.
    unsafe { KillTimer(null_mut(), timer) };
    result as u32
}

unsafe extern "system" fn cancel_modal_dialog(
    _: windows_sys::Win32::Foundation::HWND,
    _: u32,
    _: usize,
    _: u32,
) {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumThreadWindows;

    // SAFETY: message_box clears the thread-local pointer before the borrow
    // ends. A timer message left in the queue after KillTimer sees null.
    if unsafe { MESSAGE_BOX_STOPPED.get().as_ref() }
        .is_some_and(|stopped| stopped.load(Ordering::Relaxed))
    {
        // SAFETY: only this worker's own thread windows are enumerated.
        unsafe { EnumThreadWindows(thread_id(), Some(close_modal_dialog), 0) };
    }
}

unsafe extern "system" fn close_modal_dialog(
    window: windows_sys::Win32::Foundation::HWND,
    _: isize,
) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EndDialog, GetClassNameW, IDCANCEL};
    let mut class = [0; 16];
    // SAFETY: Windows supplies the current thread's window. The class
    // buffer is live and writable for class.len() UTF-16 units.
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    let dialog_class = [35, 51, 50, 55, 55, 48]; // #32770
    if length == dialog_class.len() as i32 && class[..dialog_class.len()] == dialog_class {
        // SAFETY: this thread owns the dialog. EndDialog exits its modal
        // loop even when the selected button set has no Cancel button.
        unsafe { EndDialog(window, IDCANCEL as isize) };
        return 0;
    }
    1
}

pub(crate) fn switch_window(title: &[u16]) -> u32 {
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE},
        UI::WindowsAndMessaging::{FindWindowW, FlashWindow, SetForegroundWindow},
    };

    // SAFETY: title is live and NUL terminated, and Windows validates window handles.
    unsafe {
        let window = FindWindowW(null(), title.as_ptr());
        if window.is_null() {
            return ERROR_INVALID_WINDOW_HANDLE;
        }
        if SetForegroundWindow(window) == 0 {
            FlashWindow(window, 1);
            return ERROR_ACCESS_DENIED;
        }
    }
    0
}

pub(crate) fn thread_id() -> u32 {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    // SAFETY: this query has no arguments.
    unsafe { GetCurrentThreadId() }
}

pub(crate) fn process_priority() -> u32 {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetPriorityClass};
    // SAFETY: the pseudo handle refers to the process making the query.
    unsafe { GetPriorityClass(GetCurrentProcess()) }
}

pub(crate) fn thread_priority() -> i32 {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
    // SAFETY: the pseudo handle refers to the current thread.
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

pub(crate) fn set_priority(class: u32, delta: i32) -> u32 {
    use windows_sys::Win32::{
        Foundation::GetLastError,
        System::Threading::{
            GetCurrentProcess, GetCurrentThread, GetPriorityClass, SetPriorityClass,
            SetThreadPriority,
        },
    };
    // SAFETY: pseudo handles always refer to the caller; the APIs validate
    // the numeric priorities. Restore the process class when the thread
    // change fails and return the original error.
    unsafe {
        let process = GetCurrentProcess();
        let previous = GetPriorityClass(process);
        if SetPriorityClass(process, class) == 0 {
            return GetLastError();
        }
        if SetThreadPriority(GetCurrentThread(), delta) == 0 {
            let status = GetLastError();
            if previous != 0 {
                SetPriorityClass(process, previous);
            }
            return status;
        }
    }
    0
}

pub(crate) fn execution_times(thread: bool) -> Option<[u64; 3]> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes},
    };

    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: all output pointers refer to distinct FILETIMEs.
    let ok = unsafe {
        if thread {
            GetThreadTimes(
                GetCurrentThread(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        } else {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        }
    };
    (ok != 0).then(|| {
        [created, kernel, user]
            .map(|time| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime))
    })
}

pub(crate) fn windows_directory() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
    // SAFETY: wide_path_answer provides a buffer that can hold length units.
    wide_path_answer(|buffer, length| unsafe { GetWindowsDirectoryW(buffer, length) })
}

pub(crate) fn launch_windows_program(
    image: &std::path::Path,
    command: &str,
    cwd: &std::path::Path,
    show: u16,
    environment: &[(Vec<u8>, Vec<u8>)],
) -> Result<u32, u32> {
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError},
        System::Threading::{
            CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW,
            STARTUPINFOW,
        },
    };

    let image = file_path(image).map_err(|_| ERROR_INVALID_PARAMETER)?;
    let cwd = file_path(cwd).map_err(|_| ERROR_INVALID_PARAMETER)?;
    let mut command: Vec<_> = command.encode_utf16().chain([0]).collect();
    let mut entries: Vec<_> = environment
        .iter()
        .filter_map(|(name, value)| {
            let name = std::str::from_utf8(name).ok()?;
            let value = std::str::from_utf8(value).ok()?;
            (!name.contains('\0') && !value.contains('\0')).then_some((name, value))
        })
        .collect();
    entries.sort_by(|(left, _), (right, _)| {
        left.to_ascii_uppercase().cmp(&right.to_ascii_uppercase())
    });
    let mut block = Vec::new();
    for (name, value) in entries {
        block.extend(
            name.encode_utf16()
                .chain([u16::from(b'=')])
                .chain(value.encode_utf16())
                .chain([0]),
        );
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: show,
        ..Default::default()
    };
    let mut child = PROCESS_INFORMATION::default();
    // SAFETY: the strings and environment block are live and terminated as
    // required; command is writable and startup and child are distinct.
    unsafe {
        if CreateProcessW(
            image.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_UNICODE_ENVIRONMENT,
            block.as_ptr().cast(),
            cwd.as_ptr(),
            &startup,
            &mut child,
        ) == 0
        {
            return Err(GetLastError());
        }
        CloseHandle(child.hThread);
        CloseHandle(child.hProcess);
    }
    Ok(child.dwProcessId)
}

pub(crate) fn request_shutdown(
    computer: Option<&[u16]>,
    message: &[u16],
    timeout: u32,
    force: bool,
    reboot: bool,
) -> u32 {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_SUCCESS, GetLastError, LUID},
        Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
            SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
            TOKEN_QUERY,
        },
        System::{
            Shutdown::InitiateSystemShutdownW,
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    if let Some(computer) = computer {
        // The remote computer checks the authenticated caller's privilege.
        // SAFETY: both arguments are live NUL-terminated UTF-16 strings.
        return unsafe {
            if InitiateSystemShutdownW(
                computer.as_ptr(),
                message.as_ptr(),
                timeout,
                i32::from(force),
                i32::from(reboot),
            ) == 0
            {
                GetLastError()
            } else {
                ERROR_SUCCESS
            }
        };
    }

    // Keep changes to the process privilege serialized, and restore the
    // prior token state whether the requested shutdown succeeds or fails.
    #[expect(clippy::disallowed_methods, reason = "Windows forks no process")]
    static SHUTDOWN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SHUTDOWN.lock().expect("Windows shutdown privilege lock");
    let mut raw = null_mut();
    let mut identifier = LUID::default();
    // SAFETY: identifier and raw each point to live writable storage.
    let token = unsafe {
        if LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut identifier) == 0
            || OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut raw,
            ) == 0
        {
            return GetLastError();
        }
        OwnedHandle::from_raw_handle(raw)
    };
    let requested = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: identifier,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let mut previous = TOKEN_PRIVILEGES::default();
    let mut previous_len = 0;
    // SAFETY: token is owned for these calls; buffers have room for the
    // single privilege requested, and the inputs are NUL-terminated.
    unsafe {
        let ok = AdjustTokenPrivileges(
            token.as_raw_handle(),
            0,
            &requested,
            std::mem::size_of_val(&previous) as u32,
            &mut previous,
            &mut previous_len,
        );
        let error = GetLastError();
        if ok == 0 || error != ERROR_SUCCESS {
            return error;
        }
        let result = InitiateSystemShutdownW(
            null(),
            message.as_ptr(),
            timeout,
            i32::from(force),
            i32::from(reboot),
        );
        let status = if result == 0 {
            GetLastError()
        } else {
            ERROR_SUCCESS
        };
        if previous.PrivilegeCount != 0 {
            AdjustTokenPrivileges(
                token.as_raw_handle(),
                0,
                &previous,
                0,
                null_mut(),
                null_mut(),
            );
        }
        status
    }
}

/// The C library's number for the Windows error `number`, as the C library's own functions put it
/// where they fail: a stream reports its errors in the C library's numbers, as on a Unix-like system.
///
/// The entries are the failures for which Microsoft's documentation of `_open`, `_sopen` and `_write`
/// names a number. A number with no entry is `EINVAL`, the C library's number for an argument that it
/// can't use.
pub(crate) fn c_errno(number: i32) -> i32 {
    match number {
        0 => 0,
        // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND: a file or a directory of the path is not there.
        2 | 3 => libc::ENOENT,
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION: a read-only file opened for writing, a
        // directory, or a file that another holder shares in no way that allows the access.
        5 | 32 => libc::EACCES,
        // ERROR_FILE_EXISTS, ERROR_ALREADY_EXISTS: the file that an exclusive create names is there.
        80 | 183 => libc::EEXIST,
        // ERROR_DISK_FULL: no space is left on the device.
        112 => libc::ENOSPC,
        _ => libc::EINVAL,
    }
}

/// The C library's text for its error number `errno`.
pub(crate) fn c_error_text(errno: i32) -> Vec<u8> {
    // SAFETY: `strerror` answers a NUL-terminated string in a buffer of the calling thread, which is
    // copied before the thread calls it again.
    unsafe {
        let text = libc::strerror(errno);
        if text.is_null() {
            return Vec::new();
        }
        std::ffi::CStr::from_ptr(text).to_bytes().to_vec()
    }
}

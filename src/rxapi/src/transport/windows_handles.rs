//! Account identity, access control and cancellation for local Windows pipes.
#![allow(unsafe_code)]

use correxxt_cast::CastFrom;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{HANDLE, LocalFree},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, PSID, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::{
        IO::CancelIoEx,
        Pipes::{DisconnectNamedPipe, GetNamedPipeServerProcessId, PeekNamedPipe},
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

pub(super) fn account() -> io::Result<String> {
    // SAFETY: the current-process pseudo-handle is valid for this call.
    sid(unsafe { GetCurrentProcess() })
}

pub(super) fn server_account(pipe: &impl AsRawHandle) -> io::Result<String> {
    let mut pid = 0;
    // SAFETY: the borrowed pipe and output pointer are live.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Windows validates the ID and returns a new handle on success.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: transfer the successful OpenProcess result exactly once.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    sid(process.as_raw_handle())
}

fn sid(process: HANDLE) -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: process is live and the result slot is writable.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the returned token is uniquely owned.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut size = 0;
    // SAFETY: a null zero-length buffer asks for the size.
    unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size) };
    if size == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut data = vec![0usize; usize::cast_from(size).div_ceil(std::mem::size_of::<usize>())];
    // SAFETY: buffer is aligned and large enough for the reported size.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            data.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful query initialized a TOKEN_USER and its SID stays in data.
    sid_string(unsafe { (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}

fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: the caller supplied a live SID and text is writable.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the OS returned an allocated NUL-terminated string.
    let result = unsafe { widestring::U16CStr::from_ptr_str(text) }.to_string_lossy();
    // SAFETY: ConvertSidToStringSidW requires LocalFree.
    unsafe { LocalFree(text.cast()) };
    Ok(result)
}

pub(super) fn readable(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut bytes = 0;
    // SAFETY: the only non-null output points at bytes.
    if unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut bytes,
            null_mut(),
        )
    } != 0
    {
        Ok(bytes)
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(super) fn cancel(pipe: &impl AsRawHandle) {
    // SAFETY: the live handle is local and no OVERLAPPED pointer is supplied.
    unsafe { CancelIoEx(pipe.as_raw_handle(), null()) };
}

pub(super) fn disconnect(pipe: &impl AsRawHandle) {
    // SAFETY: caller holds the server end of the live pipe.
    unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
}

/// Starts the service `program` with `REXX_API_DIR` set to `dir`, in the directory `working`, with no
/// window and its standard streams on the null device. It inherits no other handle of this process,
/// so a program whose output is a pipe doesn't keep that pipe open in the service after it ends.
pub(super) fn start_service(
    program: &std::path::Path,
    dir: &std::path::Path,
    working: &std::path::Path,
) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
        System::Threading::{
            CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW,
            DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
            InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute,
        },
    };
    let wide = |text: &std::ffi::OsStr| -> io::Result<Vec<u16>> {
        let mut wide: Vec<u16> = text.encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        wide.push(0);
        Ok(wide)
    };
    let null_device = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("NUL")?;
    let null_handle = null_device.as_raw_handle();
    // SAFETY: the handle is the open file's for the duration of this call.
    if unsafe { SetHandleInformation(null_handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let application = wide(program.as_os_str())?;
    let mut command_line = wide(&{
        let mut quoted = std::ffi::OsString::from("\"");
        quoted.push(program.as_os_str());
        quoted.push("\"");
        quoted
    })?;
    let working = wide(working.as_os_str())?;
    let environment = environment_block(dir)?;
    // The size of a list for one attribute, which the first call answers with a failure.
    let mut size = 0;
    // SAFETY: a null list with a size to fill is the documented way to ask for the size.
    unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
    // A buffer of words keeps the list aligned for its pointers.
    let mut list = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    let list_pointer = list.as_mut_ptr().cast::<std::ffi::c_void>();
    // SAFETY: the buffer holds `size` bytes, as the first call asked for.
    if unsafe { InitializeProcThreadAttributeList(list_pointer, 1, 0, &mut size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let handles = [null_handle];
    let started = (|| {
        // SAFETY: the list was initialised for one attribute, and `handles` outlives the call that
        // starts the process, which reads it.
        if unsafe {
            UpdateProcThreadAttribute(
                list_pointer,
                0,
                usize::cast_from(PROC_THREAD_ATTRIBUTE_HANDLE_LIST),
                handles.as_ptr().cast(),
                std::mem::size_of_val(&handles),
                null_mut(),
                null(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = u32::try_from(std::mem::size_of::<STARTUPINFOEXW>())
            .expect("the structure's size fits");
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = null_handle;
        startup.StartupInfo.hStdOutput = null_handle;
        startup.StartupInfo.hStdError = null_handle;
        startup.lpAttributeList = list_pointer;
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: every string is NUL-terminated and lives for the call, the command line is a
        // mutable buffer as the call needs, the environment block ends in two NULs, and the
        // structures are initialised as their flags say.
        let created = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ptr().cast(),
                working.as_ptr(),
                // The extended structure starts with the plain one, and the flag says that it is
                // extended.
                std::ptr::from_ref(&startup).cast(),
                &mut process,
            )
        };
        if created == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call succeeded, so both handles are new and this process owns them.
        drop(unsafe { OwnedHandle::from_raw_handle(process.hProcess) });
        // SAFETY: as above.
        drop(unsafe { OwnedHandle::from_raw_handle(process.hThread) });
        Ok(())
    })();
    // SAFETY: the list was initialised above and is no longer used.
    unsafe { DeleteProcThreadAttributeList(list_pointer) };
    started
}

/// The environment of this process with `REXX_API_DIR` set to `dir`, as a block that
/// `CreateProcessW` takes: each `name=value` ends in a NUL, sorted by name as Windows sorts names,
/// and a NUL ends the block.
fn environment_block(dir: &std::path::Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    const NAME: &str = "REXX_API_DIR";
    let mut variables: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.eq_ignore_ascii_case(NAME))
        .collect();
    variables.push((NAME.into(), dir.as_os_str().to_owned()));
    let key = |name: &std::ffi::OsStr| name.to_string_lossy().to_uppercase();
    variables.sort_by_key(|(name, _)| key(name));
    let mut block = Vec::new();
    for (name, value) in &variables {
        let start = block.len();
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        if block[start..].contains(&0) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

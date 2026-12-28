//! The `REXXUTIL` package's file-system, message, process, sleep, semaphore, stem and version
//! routines.

#[cfg(unix)]
pub(crate) mod files;
pub(crate) mod macros;
pub(crate) mod messages;
#[cfg(unix)]
pub(crate) mod process;
pub(crate) mod search;
pub(crate) mod stems;
pub(crate) mod timezone;
#[cfg(any(unix, windows))]
pub(crate) mod tree;
#[cfg(target_family = "wasm")]
pub(crate) mod wasm_files;
#[cfg(windows)]
pub(crate) mod windows_console;
#[cfg(windows)]
pub(crate) mod windows_encoding;
#[cfg(windows)]
pub(crate) mod windows_files;
#[cfg(windows)]
pub(crate) mod windows_ini;
#[cfg(windows)]
pub(crate) mod windows_interaction;
#[cfg(windows)]
pub(crate) mod windows_printers;
#[cfg(windows)]
pub(crate) mod windows_process;

use correxxt_cast::TryCastFrom;
use correxxt_core::{Body, Decoded, ObjRef};
use correxxt_num::{DIGITS64, Number};

use crate::error::Raised;
use crate::paths::os_path;
use crate::scheduler::ParkReason;
use crate::semaphores::{HandleKind, NO_HANDLE, SEM_POLL, SemaphoreKey, SemaphoreWait, WaitKind};
use crate::{Failure, Interp, Loud};

/// A raise the argument marshalling makes, reported at the sending clause.
pub(crate) fn marshalled(mut raised: Raised) -> Failure {
    raised.delivery.lineless = true;
    raised.delivery.internal_package = true;
    raised.into()
}

/// 88.922 where more than `arity` arguments were passed.
fn check_arity(args: &[Option<ObjRef>], arity: usize) -> Result<(), Failure> {
    if args.len() > arity {
        return Err(Raised::too_many_internal_arguments(arity).into());
    }
    Ok(())
}

/// The argument at `position`, 88.901 where it is omitted.
pub(crate) fn required(args: &[Option<ObjRef>], position: usize) -> Result<ObjRef, Failure> {
    args.get(position - 1)
        .copied()
        .flatten()
        .ok_or_else(|| Raised::missing_internal_argument(&position.to_string()).into())
}

/// An `OPTIONAL_CSTRING` argument's bytes, 88.909 where it has no string
/// value, with no `STRING` fallback.
pub(crate) fn optional_text(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Option<Vec<u8>>, Failure> {
    let Some(value) = args.get(position - 1).copied().flatten() else {
        return Ok(None);
    };
    if let Some(Body::Text { bytes, .. }) = interp.heap.get(value).map(|object| &object.body) {
        return Ok(Some(bytes.to_vec()));
    }
    if matches!(value.decode(), Decoded::Text(_) | Decoded::SmallInt(_)) {
        return Ok(Some(interp.to_text(value).into_owned()));
    }
    let Some(text) = interp.string_conversion(value)? else {
        return Err(marshalled(Raised::argument_needs_a_string_value(position)));
    };
    Ok(Some(interp.to_text(text).into_owned()))
}

/// A `CSTRING` argument as the routine reads it: the bytes before the first
/// NUL, which ends a C string.
fn c_string(text: &[u8]) -> &[u8] {
    match text.iter().position(|byte| *byte == 0) {
        Some(end) => &text[..end],
        None => text,
    }
}

/// [`optional_text`] for an argument that is required, not yet cut at a NUL.
pub(crate) fn required_text(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Vec<u8>, Failure> {
    required(args, position)?;
    Ok(optional_text(interp, args, position)?.expect("the argument is present"))
}

/// [`required_text`] for a `CSTRING` argument, cut at its first NUL by
/// [`c_string`].
pub(crate) fn required_c_string(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Vec<u8>, Failure> {
    let mut text = required_text(interp, args, position)?;
    // `contains` is `memchr`; a NUL inside a string is rare.
    if text.contains(&0) {
        let end = c_string(&text).len();
        text.truncate(end);
    }
    Ok(text)
}

/// A path argument: the string at `position`, up to its first NUL,
/// qualified by [`crate::builtin::platform::qualify_name`]. The null string
/// where the name cannot be qualified, which no file system call finds.
fn path_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
) -> Result<Vec<u8>, Failure> {
    let text = required_c_string(interp, args, position)?;
    Ok(crate::builtin::platform::qualify_name(interp, &text))
}

/// `SysCls()` on Windows: clear the console, returning the Win32 status.
#[cfg(windows)]
pub(crate) fn cls(
    interp: &mut Interp,
    _: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    Ok(answer(interp, crate::host::clear_console()))
}

/// `SysUtilVersion()`: version, release and modification, with dots between.
pub(crate) fn util_version(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    Ok(interp.text_built(crate::version::VERSION_NUMBER.to_vec()))
}

/// `SysLoadFuncs()` and `SysDropFuncs()`, one body: nothing to do, `0`.
pub(crate) fn load_funcs(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 0)?;
    Ok(answer(interp, 0))
}

/// The answer these routines give: a whole number, as text.
fn answer(interp: &mut Interp, value: i64) -> ObjRef {
    ObjRef::small_int(value).unwrap_or_else(|| interp.text_built(value.to_string().into_bytes()))
}

/// `SysFileExists(name)`: whether anything of that name is there, a directory
/// included: `SysFileExists('.')` is `1` where `SysIsFile('.')` is
/// `0`.
pub(crate) fn file_exists(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let found = std::fs::metadata(crate::paths::os_path(&path)).is_ok();
    Ok(answer(interp, i64::from(found)))
}

/// `SysIsFile(name)`: whether it is there **and** is a regular file.
pub(crate) fn is_file(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let found = std::fs::metadata(os_path(&path)).is_ok_and(|meta| meta.is_file());
    Ok(answer(interp, i64::from(found)))
}

/// `SysFileDelete(name)`: a write check and then `unlink`.
///
/// A name that is a symbolic link skips the write check and is unlinked
/// whatever it names, even when nothing is there (`util.sysfiledelete.answer`).
/// For any other name the check is `access(W_OK)`, and a failure of it answers
/// that failure's own error number, so a name that nothing has answers `2`
/// (`util.sysfiledelete.fail`).
#[cfg(unix)]
pub(crate) fn file_delete(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let is_link = rustix::fs::lstat(path.as_slice())
        .is_ok_and(|stat| rustix::fs::FileType::from_raw_mode(stat.st_mode).is_symlink());
    if !is_link
        && let Err(errno) = rustix::fs::access(path.as_slice(), rustix::fs::Access::WRITE_OK)
    {
        return Ok(answer(interp, i64::from(errno.raw_os_error())));
    }
    let code = match rustix::fs::unlink(path.as_slice()) {
        Ok(()) => 0,
        Err(errno) => i64::from(errno.raw_os_error()),
    };
    Ok(answer(interp, code))
}

/// `SysRmDir(name)`: `remove(2)`, which unlinks a name that is not a
/// directory: this deletes a plain file and answers `0`, where
/// `rmdir(2)` alone would answer `ENOTDIR`.
#[cfg(unix)]
pub(crate) fn rm_dir(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let code = match rustix::fs::unlink(path.as_slice()) {
        Ok(()) => 0,
        Err(errno) if errno == rustix::io::Errno::ISDIR || errno == rustix::io::Errno::PERM => {
            match rustix::fs::rmdir(path.as_slice()) {
                Ok(()) => 0,
                Err(errno) => i64::from(errno.raw_os_error()),
            }
        }
        Err(errno) => i64::from(errno.raw_os_error()),
    };
    Ok(answer(interp, code))
}

/// `SysMkDir(name [, mode])`: `mkdir(2)` and its raw errno, the mode
/// defaulting to `0777` before the umask. The mode is a whole number of 32
/// bits, 88.907 outside that range or where it is no whole number; its
/// remainder modulo `1024` is the mode `mkdir` is given.
#[cfg(unix)]
pub(crate) fn mk_dir(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let path = path_argument(interp, args, 1)?;
    let mode = match args.get(1).copied().flatten() {
        None => 0o777,
        Some(value) => {
            let source = number_source(interp, value)?;
            let bits = match stems::whole_value(interp, source, i64::from(i32::MIN))? {
                Some(bits) if bits <= i64::from(i32::MAX) => bits,
                _ => {
                    let found = interp.error_name_text(value)?;
                    return Err(marshalled(Raised::native_argument_out_of_range(
                        "mode",
                        i64::from(i32::MIN),
                        i64::from(i32::MAX),
                        &found,
                    )));
                }
            };
            u32::try_from(bits.rem_euclid(1024)).expect("a remainder of 1024")
        }
    };
    let code = match rustix::fs::mkdir(
        path.as_slice(),
        rustix::fs::Mode::from_bits_truncate(crate::host::raw_mode(mode)),
    ) {
        Ok(()) => 0,
        Err(errno) => i64::from(errno.raw_os_error()),
    };
    Ok(answer(interp, code))
}

/// The upper bound `SysSleep` enforces, on every platform -- the one number
/// checked; the Unix documentation's `999999999` corresponds to nothing checked
/// (`util.syssleep.args`).
const SLEEP_MAXIMUM: f64 = 2_147_483.0;

/// The shortest sleep: one microsecond, `TIME`'s resolution. The sleep is a
/// `nanosleep` call even for a zero delay, and `TIME('E')` after it read 0 in
/// none of 2000 passes for a delay of 0 or 0.00000001.
const SLEEP_FLOOR: std::time::Duration = std::time::Duration::from_micros(1);

/// A delay as a Rexx number reads it: surrounding whitespace goes, and a blank
/// or tab may follow the sign (`'+ 0.5'`, `'- 1'`).
fn sleep_number(text: &str) -> String {
    let text = text.trim();
    match text.chars().next() {
        Some(sign @ ('+' | '-')) => {
            format!("{sign}{}", text[1..].trim_start_matches([' ', '\t']))
        }
        _ => text.to_owned(),
    }
}

/// `SysSleep(seconds)`: parks the running activity until the delay, at least
/// [`SLEEP_FLOOR`], has passed, fractional seconds accepted.
pub(crate) fn sleep(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 1 {
        return Err(Raised::too_many_internal_arguments(1).into());
    }
    // An object with no string value is 88.909; `Inf`, `NaN` and a size past
    // a 64-bit float's range parse as non-finite floats and are 88.902.
    let text = required_text(interp, args, 1)?;
    let seconds = match sleep_number(&String::from_utf8_lossy(&text)).parse::<f64>() {
        Ok(seconds) if seconds.is_finite() => seconds,
        _ => return Err(Raised::native_argument_not_a_number("delay", &text).into()),
    };
    if !(0.0..=SLEEP_MAXIMUM).contains(&seconds) {
        return Err(Raised::native_argument_out_of_range(
            "delay",
            0,
            i64::try_cast_from(SLEEP_MAXIMUM).expect("a whole number of seconds"),
            &text,
        )
        .into());
    }
    park_point!(interp, crate::pinning::ParkKind::SysSleep);
    let deadline = interp.now() + std::time::Duration::from_secs_f64(seconds).max(SLEEP_FLOOR);
    let done = answer(interp, 0);
    interp.park_routine_with(
        crate::scheduler::ParkReason::Sleep { deadline },
        |interp, done| {
            interp.activity.asleep = None;
            if std::mem::take(&mut interp.activity.woken_by_halt) {
                return Ok(Some(answer(interp, EINTR)));
            }
            Ok(Some(done))
        },
        done,
    )
}

/// What a sleep a halt ended answers: `nanosleep`'s errno.
const EINTR: i64 = 4;

/// `ERROR_SEM_TIMEOUT`: a timed wait ended with nothing taken.
const SEM_TIMEOUT: i64 = 121;

/// `ERROR_INVALID_HANDLE`: a handle no create made, or one closed since.
const INVALID_HANDLE: i64 = 6;

/// `SysCreateEventSem([name] [, reset])`: an unnamed semaphore of value zero,
/// by its handle. The reset argument means nothing on Unix.
pub(crate) fn create_event_sem(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 2 {
        return Err(Raised::too_many_internal_arguments(2).into());
    }
    optional_text(interp, args, 1)?;
    optional_text(interp, args, 2)?;
    if let Some(Some(value)) = args.first().copied() {
        return refuse_name(interp, name, value);
    }
    let handle = interp.create_counting(HandleKind::Event, 0);
    Ok(handle_answer(interp, handle))
}

/// `SysCreateMutexSem([name])`: an unnamed semaphore of value one, by its
/// handle. The unnamed form is an empty name, and with no argument at all it
/// is unnamed too.
pub(crate) fn create_mutex_sem(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 1 {
        return Err(Raised::too_many_internal_arguments(1).into());
    }
    optional_text(interp, args, 1)?;
    if let Some(Some(value)) = args.first().copied()
        && !interp.to_text(value).is_empty()
    {
        return refuse_name(interp, name, value);
    }
    let handle = interp.create_counting(HandleKind::Mutex, 1);
    Ok(handle_answer(interp, handle))
}

/// A create given the name `value`: the empty string where `sem_open` rejects
/// the name and creates nothing, else the named-semaphore refusal.
fn refuse_name(interp: &mut Interp, name: &[u8], value: ObjRef) -> Result<ObjRef, Failure> {
    if sem_open_rejects(&interp.to_text(value)) {
        return Ok(interp.text_built(Vec::new()));
    }
    Err(Loud::named_semaphore(name).into())
}

/// `SysOpenEventSem(name)` and `SysOpenMutexSem(name)`: zero where
/// `sem_open` rejects the name, else the named-semaphore refusal.
pub(crate) fn open_sem(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let text = required_c_string(interp, args, 1)?;
    check_arity(args, 1)?;
    if sem_open_rejects(&text) {
        return Ok(answer(interp, 0));
    }
    Err(Loud::named_semaphore(name).into())
}

/// Whether `text` is no name for a semaphore of the system, cut at its first NUL by
/// [`c_string`], before it looks for a semaphore: nothing left once leading
/// slashes go, a slash after them (`EINVAL`), or more than 251 bytes after
/// them (`ENAMETOOLONG`, the `sem.` prefix and the 255-byte file name limit).
fn sem_open_rejects(text: &[u8]) -> bool {
    let text = c_string(text);
    let rest = &text[text.iter().take_while(|&&byte| byte == b'/').count()..];
    rest.is_empty() || rest.contains(&b'/') || rest.len() > 251
}

/// `SysPostEventSem(handle)`: `sem_post`.
pub(crate) fn post_event_sem(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let handle = only_handle(interp, args, HandleKind::Event)?;
    let code = if interp.post_counting(handle) {
        0
    } else {
        INVALID_HANDLE
    };
    Ok(answer(interp, code))
}

/// `SysResetEventSem(handle)`: the value back to zero; `6` for a handle that
/// names no open semaphore.
pub(crate) fn reset_event_sem(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let handle = only_handle(interp, args, HandleKind::Event)?;
    let code = if interp.reset_counting(handle) {
        0
    } else {
        INVALID_HANDLE
    };
    Ok(answer(interp, code))
}

/// `SysReleaseMutexSem(handle)`: a post only where the value is zero, so it
/// never exceeds one.
pub(crate) fn release_mutex_sem(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let handle = only_handle(interp, args, HandleKind::Mutex)?;
    let code = match interp.counting_value(handle) {
        None => INVALID_HANDLE,
        Some(0) => {
            interp.post_counting(handle);
            0
        }
        Some(_) => 0,
    };
    Ok(answer(interp, code))
}

/// `SysCloseEventSem(handle)` and `SysCloseMutexSem(handle)`, one body.
pub(crate) fn close_sem(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let handle = only_handle(interp, args, kind_of_routine(name))?;
    let code = if interp.close_counting(handle) {
        0
    } else {
        INVALID_HANDLE
    };
    Ok(answer(interp, code))
}

/// `SysWaitEventSem(handle [, timeout])` and `SysRequestMutexSem(handle [,
/// timeout])`, one body: a timeout of zero waits for ever, one below zero
/// answers `0` at once and takes nothing (`6` for a handle that names no
/// semaphore, as any other timeout does), and one above zero tries now and
/// every `SEM_POLL` while the timeout lasts, answering `121` one `SEM_POLL`
/// after its last try where nothing was taken.
pub(crate) fn wait_sem(
    interp: &mut Interp,
    name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 2 {
        return Err(Raised::too_many_internal_arguments(2).into());
    }
    let (number, exact) = handle_number(interp, args)?;
    let kind = kind_of_routine(name);
    let handle = if exact && kind.owns(number) {
        number
    } else {
        NO_HANDLE
    };
    let timeout = match args.get(1).copied().flatten() {
        None => 0,
        Some(value) => int_argument(interp, value, 2)?,
    };
    // A negative timeout waits for nothing: it answers whether the number
    // names an open semaphore of either kind, however it is written.
    if timeout < 0 {
        let open = number != NO_HANDLE && interp.counting_value(number).is_some();
        let code = if open { 0 } else { INVALID_HANDLE };
        return Ok(answer(interp, code));
    }
    match interp.take_counting(handle) {
        None => return Ok(answer(interp, INVALID_HANDLE)),
        Some(true) => return Ok(answer(interp, 0)),
        Some(false) => {}
    }
    let (kind, deadline) = if timeout > 0 {
        let polls = u32::try_from(timeout.unsigned_abs().div_ceil(100)).unwrap_or(u32::MAX);
        (WaitKind::Poll(polls - 1), Some(interp.now() + SEM_POLL))
    } else {
        (WaitKind::Counting, None)
    };
    park_point!(interp, crate::pinning::ParkKind::SysSemWait);
    let wait = SemaphoreWait {
        key: SemaphoreKey::Handle(handle),
        kind,
        deadline,
    };
    let receiver = handle_answer(interp, handle);
    interp.park_routine_with(ParkReason::Semaphore(wait), sem_woken, receiver)
}

fn sem_woken(interp: &mut Interp, _handle: ObjRef) -> Result<Option<ObjRef>, Failure> {
    let taken = interp.take_semaphore_answer();
    Ok(Some(answer(interp, if taken { 0 } else { SEM_TIMEOUT })))
}

/// A semaphore handle, as text.
fn handle_answer(interp: &mut Interp, handle: u64) -> ObjRef {
    answer(interp, i64::try_from(handle).expect("handles fit i64"))
}

/// The one handle argument of a routine that takes nothing else.
fn only_handle(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    kind: HandleKind,
) -> Result<u64, Failure> {
    if args.len() > 1 {
        return Err(Raised::too_many_internal_arguments(1).into());
    }
    handle_argument(interp, args, kind)
}

/// The kind of semaphore the routine `name` works on.
fn kind_of_routine(name: &[u8]) -> HandleKind {
    if name
        .windows(5)
        .any(|window| window.eq_ignore_ascii_case(b"mutex"))
    {
        HandleKind::Mutex
    } else {
        HandleKind::Event
    }
}

/// The first argument as a handle of a semaphore of kind `kind`: 88.901 where
/// it is missing, 88.907 where it is not a whole number from zero to
/// `2^64 - 1`. A number that is not the exact decimal text a create answered
/// (rounded, signed, padded) or that is a handle of the other kind is
/// [`NO_HANDLE`], which names no semaphore (r[util.sysmutexsem.deviation.158]).
fn handle_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    kind: HandleKind,
) -> Result<u64, Failure> {
    let (handle, exact) = handle_number(interp, args)?;
    Ok(if exact && kind.owns(handle) {
        handle
    } else {
        NO_HANDLE
    })
}

/// The handle argument as the number it is, of either kind of semaphore, and
/// whether it is written as that number is.
fn handle_number(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<(u64, bool), Failure> {
    let Some(Some(value)) = args.first().copied() else {
        return Err(Raised::missing_internal_argument("1").into());
    };
    let source = number_source(interp, value)?;
    let handle = match source.decode() {
        Decoded::SmallInt(number) => u64::try_from(number).ok(),
        _ => Number::parse_bytes(&interp.to_text(source))
            .and_then(|number| number.unsigned_int64_value(DIGITS64)),
    };
    let handle = handle.ok_or_else(|| {
        let found = match interp.error_name_text(value) {
            Ok(found) => found,
            Err(failure) => return failure,
        };
        outside_range(1, 0, u64::MAX.into(), &found)
    })?;
    let exact = interp.to_text(source).as_ref() == handle.to_string().as_bytes();
    Ok((handle, exact))
}

/// The string an object argument that a number is read from stands for: a
/// string or a number is itself; any other object is replaced by the string
/// that its `request` with the argument `STRING` answers, and where that is no
/// string, by the answer of its `STRING` method (r[util.sysmkdir.mode],
/// r[util.sysgeterrortext.number]).
fn number_source(interp: &mut Interp, value: ObjRef) -> Result<ObjRef, Failure> {
    if let Some(answered) = request_string_answer(interp, value)? {
        return Ok(answered);
    }
    interp.required_string_value(value)
}

/// What `value`'s `request` with the argument `STRING` answers where that is a
/// string, a string or a number being its own answer, and `None` where it
/// answers anything else.
pub(crate) fn request_string_answer(
    interp: &mut Interp,
    value: ObjRef,
) -> Result<Option<ObjRef>, Failure> {
    if matches!(value.decode(), Decoded::SmallInt(_) | Decoded::Text(_)) {
        return Ok(Some(value));
    }
    let selector = interp.text(b"STRING");
    interp.roots.activity_mut().push_temp(selector);
    let caller = interp.caller();
    let Some(answered) = interp.send_message(value, b"REQUEST", None, &[Some(selector)], caller)?
    else {
        return Ok(None);
    };
    interp.roots.activity_mut().push_temp(answered);
    let is_string = matches!(answered.decode(), Decoded::SmallInt(_) | Decoded::Text(_))
        || matches!(
            interp.heap.get(answered).map(|object| &object.body),
            Some(Body::Text { .. } | Body::Num { .. })
        );
    Ok(is_string.then_some(answered))
}

/// `value`, the argument at `position`, as an `int`.
fn int_argument(interp: &mut Interp, value: ObjRef, position: usize) -> Result<i64, Failure> {
    let source = number_source(interp, value)?;
    let number = match source.decode() {
        Decoded::SmallInt(number) => Some(number),
        _ => Number::parse_bytes(&interp.to_text(source))
            .and_then(|number| number.int64_value(DIGITS64)),
    };
    let (min, max) = (i64::from(i32::MIN), i64::from(i32::MAX));
    number
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| {
            let found = match interp.error_name_text(value) {
                Ok(found) => found,
                Err(failure) => return failure,
            };
            outside_range(position, min.into(), max.into(), &found)
        })
}

/// 88.907 for an argument of a routine of this package.
fn outside_range(position: usize, min: i128, max: i128, found: &[u8]) -> Failure {
    let mut raised = Raised::native_argument_outside_range(position, min, max, found);
    raised.delivery.internal_package = true;
    raised.into()
}

/// `SysVersion()`, also named `SysLinVer()` on Unix and `SysWinVer()` on Windows.
pub(crate) fn version(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if !args.is_empty() {
        return Err(Raised::too_many_internal_arguments(0).into());
    }
    #[cfg(unix)]
    let text = {
        let info = rustix::system::uname();
        let mut text = info.sysname().to_bytes().to_vec();
        text.push(b' ');
        text.extend_from_slice(info.release().to_bytes());
        text
    };
    #[cfg(target_family = "wasm")]
    let text = b"WebAssembly".to_vec();
    #[cfg(windows)]
    let text = crate::host::windows_version()
        .unwrap_or_else(|| "Windows".into())
        .into_bytes();
    Ok(interp.text_built(text))
}

/// Three numbers with `separator` between them, of at most `widths` characters
/// each, or `None` where one of them is no number. Each
/// number skips white space before it and then reads a sign and digits,
/// `width` bytes at most with the sign counted. A separator matches only
/// itself, with no white space before it, and whatever follows the third
/// number is ignored.
fn scan_triple(text: &[u8], separator: u8, widths: [usize; 3]) -> Option<[i64; 3]> {
    let mut at = 0;
    let mut out = [0; 3];
    for (index, width) in widths.into_iter().enumerate() {
        if index > 0 {
            if text.get(at) != Some(&separator) {
                return None;
            }
            at += 1;
        }
        while text
            .get(at)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'..=b'\r'))
        {
            at += 1;
        }
        let end = (at + width).min(text.len());
        let mut cursor = at;
        let negative = match text.get(cursor) {
            Some(b'-') if cursor < end => {
                cursor += 1;
                true
            }
            Some(b'+') if cursor < end => {
                cursor += 1;
                false
            }
            _ => false,
        };
        let digits_start = cursor;
        let mut value: i64 = 0;
        while cursor < end && text[cursor].is_ascii_digit() {
            value = value * 10 + i64::from(text[cursor] - b'0');
            cursor += 1;
        }
        if cursor == digits_start {
            return None;
        }
        out[index] = if negative { -value } else { value };
        at = cursor;
    }
    Some(out)
}

/// A number from the process's random keys, for a name nobody predicts.
fn random_name_seed() -> u64 {
    use std::hash::BuildHasher as _;
    std::hash::RandomState::new().hash_one(0u8)
}

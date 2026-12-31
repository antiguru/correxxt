//! The builtins that read or move the interpreter's own platform state:
//! `QUALIFY`, `USERID`, `SETLOCAL`, `ENDLOCAL`, `DIRECTORY`, and the
//! external-pool halves of `VALUE`; and `BEEP` and `FILESPEC`, which are
//! platform builtins of the same row shape. Every one of them goes through
//! `Interp`'s environment and current directory rather than the process's --
//! see `tests/no_process_state.rs`. `BEEP`, `DIRECTORY` and `FILESPEC` also
//! have a body as a routine of the `REXX` package, which a `::ROUTINE ...
//! EXTERNAL 'LIBRARY REXX ...'` reaches with the 88.9xx argument errors of
//! a native routine; the two bodies of `DIRECTORY` and of `FILESPEC` share what
//! they do once their arguments are read, and those of `BEEP` its bounds.

use correxxt_core::ObjRef;

use super::rexxutil::{self, stems::MAX_WHOLENUMBER};
use super::{Args, arg, optional_string, required_string, whole_number};
use crate::environment::EnvScope;
use crate::error::Raised;
use crate::{Failure, Interp};

/// `QUALIFY(name)`: the name resolved against the interpreter's current
/// directory and reduced to one spelling, whether or not it exists (stream-name
/// qualification).
pub(crate) fn qualify(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let text = required_string(interp, args, 1);
    let qualified = qualify_name(interp, &text);
    // The parts that name entries are spelled as stored, as ooRexx answers (`bif.qualify.windows`).
    #[cfg(windows)]
    let qualified = crate::paths::with_stored_spelling(&qualified, crate::host::stored_name);
    Ok(interp.text_built(qualified))
}

/// Stream-name qualification: `name` up to its first NUL, as the C string, with
/// a leading `~` or `~user` resolved on a Unix-like system, made absolute against
/// the interpreter's current directory and reduced by
/// [`crate::paths::normalize_bytes`]. The null string where qualification fails:
/// an empty name, a `~user` naming no account, a `~` with `HOME` unset, or a home
/// directory that is not absolute.
pub(crate) fn qualify_name(interp: &Interp, name: &[u8]) -> Vec<u8> {
    let name = match name.iter().position(|byte| *byte == 0) {
        Some(end) => &name[..end],
        None => name,
    };
    if name.is_empty() {
        return Vec::new();
    }
    // On Windows a `~` is a character of the name, as ooRexx takes it there.
    #[cfg(unix)]
    if name.first() == Some(&b'~') {
        return match expand_tilde(interp, name) {
            Some(expanded) if crate::paths::os_path(&expanded).is_absolute() => {
                crate::paths::normalize_bytes(&expanded, b"/")
            }
            _ => Vec::new(),
        };
    }
    // A name relative to another drive uses that drive's own directory, which Windows keeps in the
    // variable `=C:` for drive C.
    #[cfg(windows)]
    return crate::paths::windows_full_name(name, interp.cwd_bytes(), |letter| {
        interp.env_get(&[b'=', letter, b':']).map(<[u8]>::to_vec)
    });
    #[cfg(not(windows))]
    crate::paths::normalize_bytes(name, interp.cwd_bytes())
}

/// A leading `~` replaced by the environment's
/// `HOME`, a leading `~user` by that account's home directory, and `None`
/// where no account has that name or `HOME` is unset: an unset home is
/// unresolved, as an unknown account's is.
#[cfg(unix)]
pub(crate) fn expand_tilde(interp: &Interp, name: &[u8]) -> Option<Vec<u8>> {
    let rest = &name[1..];
    if rest.is_empty() || rest[0] == b'/' {
        let mut out = interp.env_get(b"HOME")?.to_vec();
        out.extend_from_slice(rest);
        return Some(out);
    }
    let slash = rest
        .iter()
        .position(|byte| *byte == b'/')
        .unwrap_or(rest.len());
    let mut out = passwd_home(&rest[..slash])?;
    out.extend_from_slice(&rest[slash..]);
    Some(out)
}

/// The home directory the system's user database gives the account `user`,
/// found as `getpwnam` finds it, so an account that only an NSS source
/// (LDAP, sssd, systemd-homed) holds is found too.
#[cfg(unix)]
pub(crate) fn passwd_home(user: &[u8]) -> Option<Vec<u8>> {
    home_through(user, |name| {
        nix::unistd::User::from_name(name)
            .ok()
            .flatten()
            .map(|account| account.dir)
    })
}

/// [`passwd_home`] over `lookup`, which answers the home directory of the
/// account it is given the name of. A name that is not UTF-8 is no account's:
/// `lookup` takes text, as the user database's own names are.
#[cfg(unix)]
fn home_through(
    user: &[u8],
    lookup: impl FnOnce(&str) -> Option<std::path::PathBuf>,
) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStringExt as _;
    let name = std::str::from_utf8(user).ok()?;
    lookup(name).map(|home| home.into_os_string().into_vec())
}

/// `USERID()`: the effective user's login name, as the system's user database
/// gives it for the effective uid, so an account that only an NSS source (LDAP,
/// sssd, systemd-userdb) holds has its name too. An account the database does
/// not know answers the environment's own `USER` or `LOGNAME` instead; the
/// empty string is answered there.
pub(crate) fn userid(
    interp: &mut Interp,
    _name: &'static [u8],
    _args: Args<'_>,
) -> Result<ObjRef, Failure> {
    #[cfg(unix)]
    if let Some(name) = name_through(nix::unistd::geteuid().as_raw(), |uid| {
        nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
            .ok()
            .flatten()
            .map(|account| account.name)
    }) {
        return Ok(interp.text_built(name));
    }
    for fallback in [
        b"USER".as_slice(),
        b"LOGNAME".as_slice(),
        #[cfg(windows)]
        b"USERNAME".as_slice(),
    ] {
        if let Some(value) = interp.env_get(fallback) {
            let value = value.to_vec();
            return Ok(interp.text_built(value));
        }
    }
    Ok(interp.text(b""))
}

/// The login name `lookup` gives the account with uid `uid`, as bytes.
#[cfg(unix)]
fn name_through(uid: u32, lookup: impl FnOnce(u32) -> Option<String>) -> Option<Vec<u8>> {
    lookup(uid).map(String::into_bytes)
}

/// `SETLOCAL()`: saves the directory and the environment, answering `.true`.
pub(crate) fn setlocal(
    interp: &mut Interp,
    _name: &'static [u8],
    _args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let saved = interp.push_local_environment();
    Ok(crate::eval::logical(saved))
}

/// `ENDLOCAL()`: restores the innermost saved pair, answering `.true` when there was
/// one and `.false` when there was not, whether or not a `SETLOCAL` ran before
/// (`r[bif.endlocal.none]`).
pub(crate) fn endlocal(
    interp: &mut Interp,
    _name: &'static [u8],
    _args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let restored = interp.pop_local_environment();
    Ok(crate::eval::logical(restored))
}

/// `DIRECTORY([new])` as the `REXX` package's native routine, which is why its
/// arity errors are the 88.9xx family (`r[bif.index.call.native]`) and an
/// argument with no string value is 88.909.
pub(crate) fn directory(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 1 {
        return Err(Raised::too_many_internal_arguments(1).into());
    }
    let text = rexxutil::optional_text(interp, args, 1)?;
    Ok(change_directory(interp, text))
}

/// `DIRECTORY([new])` as a builtin (`r[bif.directory.args]`).
pub(crate) fn directory_builtin(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let text = optional_string(interp, args, 1);
    Ok(change_directory(interp, text))
}

/// What `DIRECTORY` does with its argument once it is read: with a name it
/// moves the interpreter's own current directory and answers the new one; a
/// change it cannot make answers the null string and moves nothing. With none
/// it answers where it is.
fn change_directory(interp: &mut Interp, text: Option<Vec<u8>>) -> ObjRef {
    let Some(text) = text else {
        let here = interp.cwd_bytes().to_vec();
        return interp.text_built(here);
    };
    if text.is_empty() {
        return interp.text(b"");
    }
    let qualified = qualify_name(interp, &text);
    let candidate = crate::paths::os_path(&qualified);
    if !std::fs::metadata(candidate).is_ok_and(|meta| meta.is_dir()) || !can_enter(candidate) {
        return interp.text(b"");
    }
    // `getcwd` answers the symlink-resolved path, so the answer is what the
    // filesystem calls the directory rather than the way it was named.
    let resolved = crate::paths::physical(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    let answer = resolved.as_os_str().as_encoded_bytes().to_vec();
    interp.set_cwd(resolved);
    interp.text_built(answer)
}

/// Whether the process may make `directory` its current one, which is what
/// `chdir` asks: search permission, with the effective ids.
#[cfg(unix)]
fn can_enter(directory: &std::path::Path) -> bool {
    rustix::fs::accessat(
        rustix::fs::CWD,
        directory,
        rustix::fs::Access::EXEC_OK,
        rustix::fs::AtFlags::EACCESS,
    )
    .is_ok()
}

/// The `FILESPEC` options, in the order the message lists them: `DELNP`.
const FILESPEC_OPTIONS: &[u8] = b"DELNP";

/// `FILESPEC(option, name)` as the `REXX` package's native routine: arity
/// errors are the 88.9xx family and an argument with no string value is
/// 88.909 (`r[bif.index.call.native]`).
pub(crate) fn filespec(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 2 {
        return Err(Raised::too_many_internal_arguments(2).into());
    }
    // Both are C strings, ending at a NUL, and the option is read for its
    // first character only.
    let option = rexxutil::required_text(interp, args, 1)?;
    let spec = rexxutil::required_c_string(interp, args, 2)?;
    filespec_piece(interp, &option, &spec)
}

/// `FILESPEC(option, name)` as a builtin (`r[bif.filespec.args]`).
pub(crate) fn filespec_builtin(
    interp: &mut Interp,
    _name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let option = required_string(interp, args, 1);
    let mut spec = required_string(interp, args, 2);
    if let Some(end) = spec.iter().position(|byte| *byte == 0) {
        spec.truncate(end);
    }
    filespec_piece(interp, &option, &spec)
}

/// The piece of `spec` that `option`'s first letter selects. Purely textual:
/// the file need not exist, and nothing here touches the file system. On unix
/// the drive is always the null string, and only `/` divides a path. On
/// Windows a drive comes first and `\` and `/` divide what follows it
/// (`bif.filespec.windows`).
fn filespec_piece(interp: &mut Interp, option: &[u8], spec: &[u8]) -> Result<ObjRef, Failure> {
    let option = &option[..option.first().map_or(0, |first| usize::from(*first != 0))];
    let letter = option.first().map(u8::to_ascii_uppercase);
    let Some(letter) = letter.filter(|byte| FILESPEC_OPTIONS.contains(byte)) else {
        return Err(Raised::argument_not_in_list(
            b"FILESPEC",
            1,
            &String::from_utf8_lossy(FILESPEC_OPTIONS),
            option,
        )
        .into());
    };
    #[cfg(windows)]
    let (drive, location) = windows_division(spec);
    // Unix has no drive, and only `/` divides.
    #[cfg(not(windows))]
    let (drive, location) = (
        0,
        spec.iter()
            .rposition(|byte| *byte == b'/')
            .map_or(0, |at| at + 1),
    );
    Ok(interp.text_built(piece(letter, spec, drive, location)))
}

/// The piece that the option `letter` selects of `spec`, whose drive is its
/// first `drive` bytes and whose location its first `location` bytes.
fn piece(letter: u8, spec: &[u8], drive: usize, location: usize) -> Vec<u8> {
    let name = &spec[location..];
    match letter {
        b'D' => spec[..drive].to_vec(),
        b'L' => spec[..location].to_vec(),
        b'P' => spec[drive..location].to_vec(),
        b'N' => name.to_vec(),
        // What follows the last dot of the name, wherever that dot sits, so
        // a name that starts with a dot has the rest as its extension
        // (`r[bif.filespec.extension]`).
        b'E' => match name.iter().rposition(|byte| *byte == b'.') {
            None => Vec::new(),
            Some(at) => name[at + 1..].to_vec(),
        },
        other => unreachable!("{other} is not one of the options just checked"),
    }
}

/// Where `FILESPEC` divides `spec` on Windows: the length of its drive and the
/// length of its location, the drive and the path up to and including the
/// last `\` or `/` after the drive (`bif.filespec.windows`).
#[cfg(any(windows, test))]
fn windows_division(spec: &[u8]) -> (usize, usize) {
    let separator = |byte: &u8| matches!(byte, b'\\' | b'/');
    // `\\?\` or `\\.\`, or the same with slashes, in front of a drive, as in
    // `\\?\C:\a` or `\\.\C:\a`, belongs to it.
    let start = match spec {
        [a, b, b'?' | b'.', c, ..] if separator(a) && separator(b) && separator(c) => 4,
        _ => 0,
    };
    // A drive is at most one character and a colon. ooRexx takes everything
    // up to the first colon, so that `a\b:c` has the drive `a\b:`; here that
    // colon names a stream of the file `b`, and the name keeps it.
    let drive = match &spec[start..] {
        [b':', ..] => start + 1,
        [_, b':', ..] => start + 2,
        _ => 0,
    };
    let location = spec[drive..]
        .iter()
        .rposition(separator)
        .map_or(drive, |at| drive + at + 1);
    (drive, location)
}

/// `BEEP`'s bounds.
const MIN_FREQUENCY: i64 = 37;
const MAX_FREQUENCY: i64 = 32767;
const MIN_DURATION: i64 = 0;
const MAX_DURATION: i64 = 60000;

/// `BEEP(frequency, duration)` as the `REXX` package's native routine: writes
/// one bell byte and answers the null string. Arity errors are the 88.9xx
/// family, and the frequency is checked in full before the duration is read.
pub(crate) fn beep(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    if args.len() > 2 {
        return Err(Raised::too_many_internal_arguments(2).into());
    }
    // Finish checking the frequency before reading the duration.
    check_beep_argument(interp, args, 1, "frequency", MIN_FREQUENCY, MAX_FREQUENCY)?;
    check_beep_argument(interp, args, 2, "duration", MIN_DURATION, MAX_DURATION)?;
    interp.write_out(&[0x07]);
    Ok(interp.text(b""))
}

/// `BEEP(frequency, duration)` as a builtin (`r[bif.beep.args]`). Each
/// argument is converted and range-checked before the next is read, so a
/// frequency out of range hides a duration that is not a number
/// (`r[bif.beep.order]`).
pub(crate) fn beep_builtin(
    interp: &mut Interp,
    name: &'static [u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    for (position, minimum, maximum) in [
        (1, MIN_FREQUENCY, MAX_FREQUENCY),
        (2, MIN_DURATION, MAX_DURATION),
    ] {
        let number = whole_number(interp, name, args, position)?
            .expect("the row's minimum makes both arguments present");
        if !(minimum..=maximum).contains(&number) {
            return Err(Raised::argument_not_in_range(
                name,
                position,
                minimum,
                maximum,
                number.to_string().as_bytes(),
            )
            .into());
        }
    }
    interp.write_out(&[0x07]);
    Ok(interp.text(b""))
}

/// Checks the native whole number and uses the original argument in a range error.
fn check_beep_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    position: usize,
    name: &str,
    minimum: i64,
    maximum: i64,
) -> Result<(), Failure> {
    let value = rexxutil::required(args, position)?;
    match rexxutil::stems::whole_value(interp, value, -MAX_WHOLENUMBER)? {
        Some(number) if (minimum..=maximum).contains(&number) => Ok(()),
        Some(_) => {
            let found = interp.error_name_text(value)?;
            Err(Raised::native_argument_out_of_range(name, minimum, maximum, &found).into())
        }
        None => {
            let found = interp.error_name_text(value)?;
            Err(rexxutil::marshalled(Raised::syntax(
                88,
                903,
                vec![position.to_string().into_bytes(), found],
            )))
        }
    }
}

/// `VALUE(name, [new], selector)`: the two external pools this crate answers.
/// The empty selector names `.environment` itself; `ENVIRONMENT`, caselessly,
/// names the process environment this interpreter holds. Any other selector is
/// 40.914, which is also what is answered on unix for every selector the value
/// function declines.
pub(crate) fn value_selector(
    interp: &mut Interp,
    args: Args<'_>,
    selector: &[u8],
) -> Result<ObjRef, Failure> {
    let name = required_string(interp, args, 1);
    let new = arg(args, 2);
    if selector.is_empty() {
        return environment_directory(interp, &name, new);
    }
    if selector.eq_ignore_ascii_case(b"ENVIRONMENT") {
        return process_environment(interp, &name, new);
    }
    // The value exit's pass at a selector nothing here knows (`BUILTIN(VALUE)`).
    if interp.exits.is_some()
        && let (Some(selector), Some(variable)) = (arg(args, 3), arg(args, 1))
        && let Some(value) = interp.value_exit(selector, variable, new)?
    {
        return Ok(value.unwrap_or(ObjRef::NIL));
    }
    Err(Raised::syntax(40, 914, vec![selector.to_vec()]).into())
}

/// The `''` selector: `.environment`'s own entry, under the upper-cased name
/// the directory stores. A name it does not hold reads as `.NAME` -- the same
/// answer `.NAME` itself gives, because that is the path it takes.
fn environment_directory(
    interp: &mut Interp,
    name: &[u8],
    new: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    let upper = name.to_ascii_uppercase();
    let mut dotted = Vec::with_capacity(upper.len() + 1);
    dotted.push(b'.');
    dotted.extend_from_slice(&upper);
    let old = interp.dot_variable(&dotted)?;
    // The write allocates, and `old` may be a fresh `.NAME` string nothing
    // else holds.
    interp.roots.activity_mut().push_temp(old);
    if let Some(value) = new {
        interp.set_directory_entry(EnvScope::Environment, &upper, value)?;
    }
    Ok(old)
}

/// The `ENVIRONMENT` selector: the interpreter's own environment. A name it
/// does not hold reads as the null string; `.nil` removes; any other value is
/// stored as its string. The name and the value are both cut at the first NUL,
/// because `setenv` takes C strings and the read-back stops there.
fn process_environment(
    interp: &mut Interp,
    name: &[u8],
    new: Option<ObjRef>,
) -> Result<ObjRef, Failure> {
    let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
    let old = interp.env_get(name).unwrap_or_default().to_vec();
    if let Some(value) = new {
        if value == ObjRef::NIL {
            interp.env_set(name, None);
        } else {
            let text = interp.to_text(value).into_owned();
            let stored = match text.iter().position(|byte| *byte == 0) {
                Some(at) => text[..at].to_vec(),
                None => text,
            };
            interp.env_set(name, Some(stored));
        }
    }
    Ok(interp.text_built(old))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{home_through, name_through, passwd_home};

    /// **A home directory comes from the user database lookup, not from
    /// `/etc/passwd`**: an account only an NSS source holds, which no file of
    /// this host lists, is found through the lookup it is given, and an account
    /// the lookup does not know is not found. The adjacent success is the
    /// real lookup, which finds `root` where `/etc/passwd` lists it.
    #[test]
    fn a_home_directory_comes_from_the_user_database_lookup() {
        let ldap_only = |name: &str| (name == "ldapuser").then(|| PathBuf::from("/home/ldap/u"));
        assert_eq!(
            home_through(b"ldapuser", ldap_only),
            Some(b"/home/ldap/u".to_vec())
        );
        assert_eq!(home_through(b"nobodyhere", ldap_only), None);
        assert_eq!(home_through(b"ldap\xffuser", ldap_only), None);
        let passwd = std::fs::read_to_string("/etc/passwd").expect("the passwd file");
        let listed = passwd
            .lines()
            .find_map(|line| line.strip_prefix("root:"))
            .and_then(|rest| rest.split(':').nth(4))
            .map(|home| home.as_bytes().to_vec());
        assert_eq!(passwd_home(b"root"), listed);
        assert_eq!(passwd_home(b"no-such-account-zq"), None);
    }

    /// **A login name comes from the user database lookup, not from
    /// `/etc/passwd`**: an account only an NSS source holds, which no file of
    /// this host lists, is named through the lookup it is given, and a uid the
    /// lookup does not know has no name. The adjacent success is the running
    /// user, whom `USERID()` names as the real lookup does.
    #[test]
    fn a_login_name_comes_from_the_user_database_lookup() {
        let ldap_only = |uid: u32| (uid == 424_242).then(|| "ldapuser".to_string());
        assert_eq!(name_through(424_242, ldap_only), Some(b"ldapuser".to_vec()));
        assert_eq!(name_through(7, ldap_only), None);
        let running = nix::unistd::User::from_uid(nix::unistd::geteuid())
            .expect("the lookup runs")
            .map(|account| account.name);
        let source = b"say userid()\n";
        let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
        assert_eq!(outcome.exit_code, 0);
        let said = String::from_utf8_lossy(&outcome.stdout).into_owned();
        match running {
            Some(name) => assert_eq!(said, format!("{name}\n")),
            None => assert_eq!(said.matches('\n').count(), 1),
        }
    }

    /// **A `~` or `~/x` with `HOME` unset qualifies to the null string**: the
    /// home is unresolved, as an unknown account's is. The adjacent success is
    /// the same names with `HOME` set.
    #[test]
    fn a_tilde_with_home_unset_qualifies_without_a_home() {
        let source = b"call value 'HOME', '/h', 'ENVIRONMENT'\n\
            say qualify('~') qualify('~/x')\n\
            'unset HOME'\n\
            say '['qualify('~')']['qualify('~/x')']'\n";
        let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
        assert_eq!(outcome.exit_code, 0);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout), "/h /h/x\n[][]\n");
    }

    /// **`FILESPEC` divides a name on Windows as ooRexx does there**: each row
    /// is ooRexx r14327's answer on Windows for drive, path, name, location
    /// and extension (engine-comparison/windows-paths-probe.md). Where the
    /// text before the first colon is longer than one character, ooRexx takes
    /// it all as the drive and here the colon stays in the path or name.
    // spec: bif.filespec.windows
    #[test]
    fn filespec_divides_a_name_on_windows_as_oorexx_does() {
        type Row = (
            &'static [u8],
            &'static [u8],
            &'static [u8],
            &'static [u8],
            &'static [u8],
            &'static [u8],
        );
        let pieces = |spec: &[u8]| {
            let (drive, location) = super::windows_division(spec);
            (*b"DPNLE").map(|letter| super::piece(letter, spec, drive, location))
        };
        let same: &[Row] = &[
            (b"C:/a/b.txt", b"C:", b"/a/", b"b.txt", b"C:/a/", b"txt"),
            (b"C:\\a/b.txt", b"C:", b"\\a/", b"b.txt", b"C:\\a/", b"txt"),
            (
                b"C:\\a\\b.txt",
                b"C:",
                b"\\a\\",
                b"b.txt",
                b"C:\\a\\",
                b"txt",
            ),
            (b"C:b.txt", b"C:", b"", b"b.txt", b"C:", b"txt"),
            (b"a/b", b"", b"a/", b"b", b"a/", b""),
            (b"a\\b", b"", b"a\\", b"b", b"a\\", b""),
            (b"\\a\\b", b"", b"\\a\\", b"b", b"\\a\\", b""),
            (b"/a/b", b"", b"/a/", b"b", b"/a/", b""),
            (
                b"\\\\server\\share\\d\\f.txt",
                b"",
                b"\\\\server\\share\\d\\",
                b"f.txt",
                b"\\\\server\\share\\d\\",
                b"txt",
            ),
            (
                b"//server/share/f.txt",
                b"",
                b"//server/share/",
                b"f.txt",
                b"//server/share/",
                b"txt",
            ),
            (
                b"\\\\server\\share",
                b"",
                b"\\\\server\\",
                b"share",
                b"\\\\server\\",
                b"",
            ),
            (
                b"\\\\?\\C:\\a\\b.txt",
                b"\\\\?\\C:",
                b"\\a\\",
                b"b.txt",
                b"\\\\?\\C:\\a\\",
                b"txt",
            ),
            (b"\\\\.\\NUL", b"", b"\\\\.\\", b"NUL", b"\\\\.\\", b""),
            (b"C:\\", b"C:", b"\\", b"", b"C:\\", b""),
            (b"C:/", b"C:", b"/", b"", b"C:/", b""),
            (b"C:", b"C:", b"", b"", b"C:", b""),
            (b"C:\\a\\", b"C:", b"\\a\\", b"", b"C:\\a\\", b""),
            (b"C:/a/", b"C:", b"/a/", b"", b"C:/a/", b""),
            (
                b"C:\\a\\\\b.txt",
                b"C:",
                b"\\a\\\\",
                b"b.txt",
                b"C:\\a\\\\",
                b"txt",
            ),
            (
                b"C:\\a\\..\\b.txt",
                b"C:",
                b"\\a\\..\\",
                b"b.txt",
                b"C:\\a\\..\\",
                b"txt",
            ),
            (
                b"C:/a/./b.txt",
                b"C:",
                b"/a/./",
                b"b.txt",
                b"C:/a/./",
                b"txt",
            ),
            (b"../b", b"", b"../", b"b", b"../", b""),
            (b"..\\..\\b", b"", b"..\\..\\", b"b", b"..\\..\\", b""),
            (b".", b"", b"", b".", b"", b""),
            (b"..", b"", b"", b"..", b"", b""),
            (b"", b"", b"", b"", b"", b""),
            (b"\\", b"", b"\\", b"", b"\\", b""),
            (b"/", b"", b"/", b"", b"/", b""),
            (
                b"C:\\a.b\\c.tar.gz",
                b"C:",
                b"\\a.b\\",
                b"c.tar.gz",
                b"C:\\a.b\\",
                b"gz",
            ),
            (b"C:\\a.b\\c", b"C:", b"\\a.b\\", b"c", b"C:\\a.b\\", b""),
            (b"C:/a.b/c", b"C:", b"/a.b/", b"c", b"C:/a.b/", b""),
            (b".config", b"", b"", b".config", b"", b"config"),
            (b"c.", b"", b"", b"c.", b"", b""),
            (b"c:\\x\\y.z", b"c:", b"\\x\\", b"y.z", b"c:\\x\\", b"z"),
            (b"NUL", b"", b"", b"NUL", b"", b""),
            (b"1:\\a", b"1:", b"\\", b"a", b"1:\\", b""),
            (
                b"C:\\a\\b.txt ",
                b"C:",
                b"\\a\\",
                b"b.txt ",
                b"C:\\a\\",
                b"txt ",
            ),
            (
                b"C:\\a\\b.txt.",
                b"C:",
                b"\\a\\",
                b"b.txt.",
                b"C:\\a\\",
                b"",
            ),
            (
                b"C:\\a\\b.txt:s",
                b"C:",
                b"\\a\\",
                b"b.txt:s",
                b"C:\\a\\",
                b"txt:s",
            ),
            (
                b"C:/a/b.txt:s:$DATA",
                b"C:",
                b"/a/",
                b"b.txt:s:$DATA",
                b"C:/a/",
                b"txt:s:$DATA",
            ),
            (b"a:b:c", b"a:", b"", b"b:c", b"a:", b""),
            (b":", b":", b"", b"", b":", b""),
            (b":b", b":", b"", b"b", b":", b""),
            (b":\\b", b":", b"\\", b"b", b":\\", b""),
            (b"C::b", b"C:", b"", b":b", b"C:", b""),
            (b"C:\\a.b\\", b"C:", b"\\a.b\\", b"", b"C:\\a.b\\", b""),
            (b"a.b/", b"", b"a.b/", b"", b"a.b/", b""),
            (
                b"\\\\?\\UNC\\server\\share\\f.txt",
                b"",
                b"\\\\?\\UNC\\server\\share\\",
                b"f.txt",
                b"\\\\?\\UNC\\server\\share\\",
                b"txt",
            ),
            (
                b"//?/C:/a/b.txt",
                b"//?/C:",
                b"/a/",
                b"b.txt",
                b"//?/C:/a/",
                b"txt",
            ),
            (b"\\\\server", b"", b"\\\\", b"server", b"\\\\", b""),
            (
                b"\\\\server\\",
                b"",
                b"\\\\server\\",
                b"",
                b"\\\\server\\",
                b"",
            ),
            (
                b"\\\\server\\share\\",
                b"",
                b"\\\\server\\share\\",
                b"",
                b"\\\\server\\share\\",
                b"",
            ),
            (b"\\\\", b"", b"\\\\", b"", b"\\\\", b""),
            (b"//", b"", b"//", b"", b"//", b""),
            (b"C:\\\\", b"C:", b"\\\\", b"", b"C:\\\\", b""),
            (b"C:\\\\a", b"C:", b"\\\\", b"a", b"C:\\\\", b""),
            (b"a\\\\", b"", b"a\\\\", b"", b"a\\\\", b""),
            (b"a//b//", b"", b"a//b//", b"", b"a//b//", b""),
            (b"..\\", b"", b"..\\", b"", b"..\\", b""),
            (b"./", b"", b"./", b"", b"./", b""),
            (b"C:..", b"C:", b"", b"..", b"C:", b""),
            (b"C:.", b"C:", b"", b".", b"C:", b""),
            (b"C:\\..\\a", b"C:", b"\\..\\", b"a", b"C:\\..\\", b""),
            (
                b"\\\\server\\share\\..\\..\\f",
                b"",
                b"\\\\server\\share\\..\\..\\",
                b"f",
                b"\\\\server\\share\\..\\..\\",
                b"",
            ),
            (b"C:\\a\\...", b"C:", b"\\a\\", b"...", b"C:\\a\\", b""),
            (b"...", b"", b"", b"...", b"", b""),
            (b".a.b", b"", b"", b".a.b", b"", b"b"),
            (b"a..b", b"", b"", b"a..b", b"", b"b"),
            (b"a.", b"", b"", b"a.", b"", b""),
            (b"a b\\c d.e f", b"", b"a b\\", b"c d.e f", b"a b\\", b"e f"),
            (b"COM1", b"", b"", b"COM1", b"", b""),
            (b"nul.txt", b"", b"", b"nul.txt", b"", b"txt"),
            (b"C:\\a\\NUL", b"C:", b"\\a\\", b"NUL", b"C:\\a\\", b""),
            (b"z:b", b"z:", b"", b"b", b"z:", b""),
            (b"Z:\\q", b"Z:", b"\\", b"q", b"Z:\\", b""),
            (b"C:\\a\\ ", b"C:", b"\\a\\", b" ", b"C:\\a\\", b""),
            (b"C:\\ a", b"C:", b"\\", b" a", b"C:\\", b""),
        ];
        for (spec, drive, path, name, location, extension) in same {
            let want = [drive, path, name, location, extension].map(|piece| piece.to_vec());
            assert_eq!(pieces(spec), want, "{}", String::from_utf8_lossy(spec));
        }
        // spec: bif.filespec.deviation.307
        let differing: &[Row] = &[
            (b"ab:\\c", b"", b"ab:\\", b"c", b"ab:\\", b""),
            (b"a\\b:c", b"", b"a\\", b"b:c", b"a\\", b""),
            (b"a/b:c", b"", b"a/", b"b:c", b"a/", b""),
            (b"b.txt:s", b"", b"", b"b.txt:s", b"", b"txt:s"),
        ];
        for (spec, drive, path, name, location, extension) in differing {
            let want = [drive, path, name, location, extension].map(|piece| piece.to_vec());
            assert_eq!(pieces(spec), want, "{}", String::from_utf8_lossy(spec));
        }
        // Not asked of ooRexx either: a UNC name whose last part has a colon, whose drive
        // ooRexx takes to be the text up to that colon.
        let unc = b"\\\\server\\share\\f.txt:s";
        let want = [
            &b""[..],
            b"\\\\server\\share\\",
            b"f.txt:s",
            b"\\\\server\\share\\",
            b"txt:s",
        ]
        .map(|piece| piece.to_vec());
        assert_eq!(pieces(unc), want);
        // Not asked of ooRexx: `\\.\` names the same file as `\\?\`, and ooRexx's
        // drive, everything up to the first colon, gives both the same drive.
        let device: &[Row] = &[
            (
                b"\\\\.\\C:\\a\\b.txt",
                b"\\\\.\\C:",
                b"\\a\\",
                b"b.txt",
                b"\\\\.\\C:\\a\\",
                b"txt",
            ),
            (
                b"//./C:/a/b.txt",
                b"//./C:",
                b"/a/",
                b"b.txt",
                b"//./C:/a/",
                b"txt",
            ),
        ];
        for (spec, drive, path, name, location, extension) in device {
            let want = [drive, path, name, location, extension].map(|piece| piece.to_vec());
            assert_eq!(pieces(spec), want, "{}", String::from_utf8_lossy(spec));
        }
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn passwd_home(_user: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(not(unix))]
fn can_enter(directory: &std::path::Path) -> bool {
    std::fs::read_dir(directory).is_ok()
}

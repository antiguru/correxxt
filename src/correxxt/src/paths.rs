//! Turning a name a program wrote into the one path this interpreter opens.
//! Every consumer -- the streams, `.File`, the `Sys*` routines, `QUALIFY`, the
//! external-routine search and a command's working directory -- goes through
//! here, so all of them answer the same question the same way and none reads
//! the process's own directory.

use std::ffi::OsStr;
use std::path::Path;

/// Borrows an OS string from Rexx bytes. Unix accepts arbitrary bytes;
/// Windows files and command-line arguments use UTF-8 at the Rexx boundary.
pub(crate) fn os_str(bytes: &[u8]) -> Option<&OsStr> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        Some(OsStr::from_bytes(bytes))
    }
    #[cfg(target_family = "wasm")]
    {
        use std::os::wasi::ffi::OsStrExt as _;
        Some(OsStr::from_bytes(bytes))
    }
    #[cfg(windows)]
    {
        std::str::from_utf8(bytes).ok().map(OsStr::new)
    }
}

/// A filesystem path. A NUL is rejected by filesystem operations on both
/// hosts, so an invalid UTF-8 name on Windows cannot open a different file.
pub(crate) fn os_path(path: &[u8]) -> &Path {
    Path::new(os_str(path).unwrap_or(OsStr::new("\0")))
}

/// The physical name of `path`, with its links resolved, as a program sees it: on Windows without the
/// `\\?\` that the system's own resolution puts in front, which the name of a directory or a file in
/// ooRexx doesn't have.
pub(crate) fn physical(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let resolved = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    let resolved = without_verbatim_prefix(resolved);
    Ok(resolved)
}

/// `path` without a `\\?\` in front, where the name is the same without it: `\\?\C:\x` is `C:\x`
/// and `\\?\UNC\server\share\x` is `\\server\share\x`.
#[cfg(windows)]
fn without_verbatim_prefix(path: std::path::PathBuf) -> std::path::PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    // A name that ends with a dot or a blank, or one too long for the plain form, needs the prefix.
    let plain = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\")
        && rest.as_bytes().get(1) == Some(&b':')
    {
        rest.to_owned()
    } else {
        return path;
    };
    let kept = plain
        .split('\\')
        .all(|part| !part.ends_with(['.', ' ']) || matches!(part, "." | ".."));
    if kept && plain.len() < 260 {
        std::path::PathBuf::from(plain)
    } else {
        path
    }
}

/// `path` made absolute against `cwd` and reduced to one spelling: the
/// canonical name followed by path normalisation. Purely lexical, so that a
/// path that does not exist still normalises. Each `..` removes the one
/// component before it, after a doubled slash and after a component starting
/// with `.` as well. A name that ends with a
/// slash keeps it, since `file/` names a directory and not the file `file`
/// (`r[bif.qualify.normal]`). A name that is not UTF-8 keeps its bytes.
#[cfg(not(windows))]
pub(crate) fn normalize_bytes(path: &[u8], cwd: &[u8]) -> Vec<u8> {
    let base = if path.first() == Some(&b'/') {
        &[]
    } else {
        cwd
    };
    let mut out = Vec::with_capacity(base.len() + path.len() + 2);
    let slash = |byte: &u8| *byte == b'/';
    for part in base.split(slash).chain(path.split(slash)) {
        match part {
            b"" | b"." => {}
            b".." => {
                // A part holds no slash, so the last one starts it.
                let start = out.iter().rposition(slash);
                out.truncate(start.unwrap_or(0));
            }
            other => {
                out.push(b'/');
                out.extend_from_slice(other);
            }
        }
    }
    if out.is_empty() || path.last() == Some(&b'/') {
        out.push(b'/');
    }
    out
}

/// Qualifies a Windows path against the interpreter's selected directory, as [`windows_full_name`]
/// does where no drive has a directory of its own.
#[cfg(windows)]
pub(crate) fn normalize_bytes(path: &[u8], cwd: &[u8]) -> Vec<u8> {
    windows_full_name(path, cwd, |_| None)
}

/// The device that `path`, spelled with `\\`, names on Windows: `NUL` in every directory, and the
/// others only with no directory before them, as Windows Server 2025 reads them. The dots, blanks
/// and colons after the name are not part of it.
#[cfg(any(windows, test))]
fn device_name(path: &[u8]) -> Option<&[u8]> {
    let start = path.iter().rposition(|&byte| byte == b'\\');
    let last = start.map_or(path, |start| &path[start + 1..]);
    let ends = (last.iter()).rposition(|byte| !matches!(byte, b'.' | b' ' | b':'))?;
    let name = &last[..=ends];
    // Only the first part of a path can have a drive before its name.
    if let [_, b':', name @ ..] = name
        && start.is_none()
    {
        return name.eq_ignore_ascii_case(b"NUL").then_some(name);
    }
    let device = match name.to_ascii_uppercase().as_slice() {
        b"NUL" => true,
        b"CON" | b"PRN" | b"AUX" | b"CONIN$" | b"CONOUT$" => start.is_none(),
        [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9'] => start.is_none(),
        _ => false,
    };
    device.then_some(name)
}

/// The full name of `path` on Windows, as ooRexx gives it there (`bif.qualify.windows`): made
/// absolute against `cwd`, the interpreter's directory, with each `/` spelled `\`, `.`, `..` and
/// doubled separators resolved, the drive letter in upper case and the dots and blanks at the end of
/// the last part dropped. A name that ends with a separator keeps one. A name relative to another
/// drive than `cwd`'s uses `drive_directory` of that drive's letter, or else its root. A name in
/// `\\?\` or `\\.\` form is only spelled, and a device's name, such as `NUL`, is the answer
/// alone. The null string where `cwd` is not absolute.
#[cfg(any(windows, test))]
pub(crate) fn windows_full_name(
    path: &[u8],
    cwd: &[u8],
    drive_directory: impl Fn(u8) -> Option<Vec<u8>>,
) -> Vec<u8> {
    let spelled: Vec<u8> = path
        .iter()
        .map(|&byte| if byte == b'/' { b'\\' } else { byte })
        .collect();
    if spelled.is_empty() {
        return Vec::new();
    }
    if spelled.starts_with(br"\\?\") || spelled.starts_with(br"\\.\") {
        return spelled;
    }
    if let Some(device) = device_name(&spelled) {
        return device.to_vec();
    }
    // Where the name ends with a separator decides, not the directory it is joined to.
    let ends_divided = spelled.ends_with(b"\\");
    let absolute = if spelled.starts_with(br"\\") {
        spelled
    } else if let [letter, b':', after @ ..] = spelled.as_slice()
        && *letter != b'\\'
    {
        let letter = letter.to_ascii_uppercase();
        if after.first() == Some(&b'\\') {
            [&[letter, b':'][..], after].concat()
        } else {
            let base = match cwd {
                [own, b':', ..] if own.eq_ignore_ascii_case(&letter) => cwd.to_vec(),
                _ => drive_directory(letter)
                    .filter(|directory| matches!(directory.as_slice(), [own, b':', b'\\', ..] if own.eq_ignore_ascii_case(&letter)))
                    .unwrap_or_else(|| vec![letter, b':', b'\\']),
            };
            [&base[..], b"\\", after].concat()
        }
    } else if spelled.first() == Some(&b'\\') {
        match cwd {
            [own, b':', ..] => [&[own.to_ascii_uppercase(), b':'][..], &spelled].concat(),
            _ if cwd.starts_with(br"\\") => [unc_root(cwd).0, &spelled].concat(),
            _ => return Vec::new(),
        }
    } else {
        if !(cwd.starts_with(br"\\") || matches!(cwd, [_, b':', b'\\', ..])) {
            return Vec::new();
        }
        [cwd, b"\\", &spelled].concat()
    };
    let (root, rest) = if absolute.starts_with(br"\\") {
        unc_root(&absolute)
    } else {
        // `X:\` and what follows it.
        absolute.split_at(3)
    };
    let mut out = root.to_vec();
    let mut parts: Vec<&[u8]> = Vec::new();
    let pieces: Vec<&[u8]> = rest.split(|byte| *byte == b'\\').collect();
    let mut emptied = false;
    for (at, piece) in pieces.iter().enumerate() {
        match *piece {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            other => {
                let kept = if at + 1 == pieces.len() {
                    let end = other
                        .iter()
                        .rposition(|byte| !matches!(byte, b'.' | b' '))
                        .map_or(0, |at| at + 1);
                    &other[..end]
                } else {
                    other
                };
                if kept.is_empty() {
                    emptied = true;
                } else {
                    parts.push(kept);
                }
            }
        }
    }
    for (at, part) in parts.iter().enumerate() {
        if at > 0 || !out.ends_with(b"\\") {
            out.push(b'\\');
        }
        out.extend_from_slice(part);
    }
    if (ends_divided || emptied) && !out.ends_with(b"\\") {
        out.push(b'\\');
    }
    out
}

/// `full`, a name that [`windows_full_name`] gave, with each part that names an entry that exists
/// spelled as its directory stores it, as ooRexx's `QUALIFY` gives it on Windows
/// (`bif.qualify.windows`). `stored` answers the stored name of the last part of the name it is
/// given, or `None` where there is no such entry, and the parts from there on stay as written. A
/// part with a wildcard, a name in `\\?\` or `\\.\` form and a device's name stay as written.
#[cfg(any(windows, test))]
pub(crate) fn with_stored_spelling(
    full: &[u8],
    stored: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Vec<u8> {
    if full.starts_with(br"\\?\") || full.starts_with(br"\\.\") {
        return full.to_vec();
    }
    let root = if full.starts_with(br"\\") {
        unc_root(full).0.len()
    } else if matches!(full, [_, b':', b'\\', ..]) {
        2
    } else {
        return full.to_vec();
    };
    let mut out = full[..root].to_vec();
    let mut asking = true;
    for part in full[root..].split(|byte| *byte == b'\\').skip(1) {
        out.push(b'\\');
        let plain = !part.is_empty() && !part.iter().any(|byte| matches!(byte, b'*' | b'?'));
        let found = (asking && plain)
            .then(|| stored(&[&out[..], part].concat()))
            .flatten();
        asking = found.is_some();
        out.extend_from_slice(found.as_deref().unwrap_or(part));
    }
    out
}

/// The `\\server\share` that starts the UNC name `name`, which no `..` goes above, and what
/// follows it. A missing share or server leaves the root shorter: `\\server` and `\\`.
#[cfg(any(windows, test))]
fn unc_root(name: &[u8]) -> (&[u8], &[u8]) {
    let body = &name[2..];
    let server = body
        .iter()
        .position(|byte| *byte == b'\\')
        .unwrap_or(body.len());
    let after_server = &body[server..];
    let share = after_server
        .iter()
        .skip(1)
        .position(|byte| *byte == b'\\')
        .map_or(after_server.len(), |at| at + 1);
    let end = if after_server.len() <= 1 {
        2 + server
    } else {
        2 + server + share
    };
    name.split_at(end)
}

/// Relativize two spellings on the same Windows root without folding names.
/// Windows directories can have distinct children whose names differ by case.
#[cfg(windows)]
pub(crate) fn relative_windows_path(base: &Path, target: &Path) -> Option<std::path::PathBuf> {
    use std::path::{Component, PathBuf};

    let mut base = base.components().peekable();
    let mut target = target.components().peekable();
    match (base.next(), target.next()) {
        (Some(Component::Prefix(left)), Some(Component::Prefix(right))) if left == right => {}
        _ => return None,
    }
    if base.next() != Some(Component::RootDir) || target.next() != Some(Component::RootDir) {
        return None;
    }
    while let (Some(parent), Some(part)) = (base.peek(), target.peek()) {
        if parent != part {
            break;
        }
        base.next();
        target.next();
    }
    let mut relative = PathBuf::new();
    for _ in base {
        relative.push("..");
    }
    for component in target {
        relative.push(component.as_os_str());
    }
    if relative.as_os_str().is_empty() {
        relative.push(".");
    }
    Some(relative)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn normalize(path: &str, cwd: &str) -> String {
        String::from_utf8(normalize_bytes(path.as_bytes(), cwd.as_bytes()))
            .expect("UTF-8 in, UTF-8 out")
    }

    /// The reductions of a path, each with its expected answer.
    #[test]
    fn normalize_makes_one_spelling_of_a_path() {
        assert_eq!(normalize("lib.rex", "/a/b"), "/a/b/lib.rex");
        assert_eq!(normalize("./lib.rex", "/a/b"), "/a/b/lib.rex");
        assert_eq!(normalize("../lib.rex", "/a/b"), "/a/lib.rex");
        assert_eq!(normalize("/a//b/./c/../d", "/x"), "/a/b/d");
        // A trailing slash names a directory, so it stays.
        assert_eq!(normalize("/a/b/", "/x"), "/a/b/");
        assert_eq!(normalize("/..", "/x"), "/");
        // `..b` is a file name, not a parent reference.
        assert_eq!(normalize("/a/..b", "/x"), "/a/..b");
    }

    /// A `..` removes the one component before it, after a doubled slash and
    /// after a component starting with `.` too.
    #[test]
    fn a_parent_reference_removes_exactly_one_component() {
        for (path, expected) in [
            ("/a/b//../c", "/a/c"),
            ("/a/b///../c", "/a/c"),
            ("/a/b/.//../c", "/a/c"),
            ("/a/b//..", "/a"),
            ("/a/b/c/..//../d", "/a/d"),
            ("/a/b/c//../../d", "/a/d"),
            ("/a/.hidden/../c", "/a/c"),
            ("/a/.config/../x", "/a/x"),
            ("/a/b/..x/../c", "/a/b/c"),
            ("/a/b/.../../c", "/a/b/c"),
        ] {
            assert_eq!(normalize(path, "/x"), expected, "{path}");
        }
    }

    /// A name that is not UTF-8 keeps its bytes.
    #[test]
    fn normalize_bytes_keeps_bytes_that_are_not_utf8() {
        assert_eq!(normalize_bytes(b"a/\xff/../\xfe", b"/x/"), b"/x/a/\xfe");
        assert_eq!(normalize_bytes(b"/\xff/", b"/x"), b"/\xff/");
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    #[test]
    fn relative_path_keeps_case_only_siblings_distinct() {
        use super::{Path, relative_windows_path};

        let base = Path::new(r"\\?\C:\parent\Foo");
        let target = Path::new(r"\\?\C:\parent\foo\file.txt");
        assert_eq!(
            relative_windows_path(base, target).as_deref(),
            Some(Path::new(r"..\foo\file.txt"))
        );
    }

    use super::*;

    #[test]
    fn qualifies_windows_names_against_the_interpreters_directory() {
        let cwd = br"C:\work\src";
        assert_eq!(
            normalize_bytes(br"../hello.rex", cwd),
            br"C:\work\hello.rex"
        );
        assert_eq!(normalize_bytes(br"\hello.rex", cwd), br"C:\hello.rex");
        assert_eq!(
            normalize_bytes(br"C:hello.rex", cwd),
            br"C:\work\src\hello.rex"
        );
        assert_eq!(normalize_bytes(br"D:hello.rex", cwd), br"D:\hello.rex");
        assert_eq!(
            normalize_bytes(br"\\server\share\one\..\dir\", cwd),
            br"\\server\share\dir\"
        );
        assert!(os_str(b"bad\xffname").is_none());
    }
}

#[cfg(test)]
mod windows_name_tests {
    use super::windows_full_name;

    /// **`QUALIFY` on Windows gives ooRexx's answers there**: each row is a name, the current
    /// directory, and what ooRexx r14327 answered on Windows with its current directory there
    /// (engine-comparison/windows-paths-probe.md, with `TMP` as `C:\T` and no drive with a
    /// directory of its own).
    // spec: bif.qualify.windows
    #[test]
    fn qualify_answers_on_windows_as_oorexx_does() {
        let rows: &[(&[u8], &[u8], &[u8])] = &[
            (b"C:/a/b.txt", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:\\a/b.txt", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:\\a\\b.txt", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:b.txt", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\b.txt"),
            (b"a/b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\b"),
            (b"a\\b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\b"),
            (b"\\a\\b", b"C:\\T\\one\\two", b"C:\\a\\b"),
            (b"/a/b", b"C:\\T\\one\\two", b"C:\\a\\b"),
            (
                b"\\\\server\\share\\d\\f.txt",
                b"C:\\T\\one\\two",
                b"\\\\server\\share\\d\\f.txt",
            ),
            (
                b"//server/share/f.txt",
                b"C:\\T\\one\\two",
                b"\\\\server\\share\\f.txt",
            ),
            (
                b"\\\\server\\share",
                b"C:\\T\\one\\two",
                b"\\\\server\\share",
            ),
            (
                b"\\\\?\\C:\\a\\b.txt",
                b"C:\\T\\one\\two",
                b"\\\\?\\C:\\a\\b.txt",
            ),
            (b"\\\\.\\NUL", b"C:\\T\\one\\two", b"\\\\.\\NUL"),
            (b"C:\\", b"C:\\T\\one\\two", b"C:\\"),
            (b"C:/", b"C:\\T\\one\\two", b"C:\\"),
            (b"C:", b"C:\\T\\one\\two", b"C:\\T\\one\\two"),
            (b"C:\\a\\", b"C:\\T\\one\\two", b"C:\\a\\"),
            (b"C:/a/", b"C:\\T\\one\\two", b"C:\\a\\"),
            (b"C:\\a\\\\b.txt", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:\\a\\..\\b.txt", b"C:\\T\\one\\two", b"C:\\b.txt"),
            (b"C:/a/./b.txt", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"../b", b"C:\\T\\one\\two", b"C:\\T\\one\\b"),
            (b"..\\..\\b", b"C:\\T\\one\\two", b"C:\\T\\b"),
            (b".", b"C:\\T\\one\\two", b"C:\\T\\one\\two"),
            (b"..", b"C:\\T\\one\\two", b"C:\\T\\one"),
            (b"", b"C:\\T\\one\\two", b""),
            (b"\\", b"C:\\T\\one\\two", b"C:\\"),
            (b"/", b"C:\\T\\one\\two", b"C:\\"),
            (
                b"C:\\a.b\\c.tar.gz",
                b"C:\\T\\one\\two",
                b"C:\\a.b\\c.tar.gz",
            ),
            (b"C:\\a.b\\c", b"C:\\T\\one\\two", b"C:\\a.b\\c"),
            (b"C:/a.b/c", b"C:\\T\\one\\two", b"C:\\a.b\\c"),
            (b".config", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\.config"),
            (b"c.", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\c"),
            (b"c:\\x\\y.z", b"C:\\T\\one\\two", b"C:\\x\\y.z"),
            (b"NUL", b"C:\\T\\one\\two", b"NUL"),
            (b"1:\\a", b"C:\\T\\one\\two", b"1:\\a"),
            (b"ab:\\c", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\ab:\\c"),
            (b"C:\\a\\b.txt ", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:\\a\\b.txt.", b"C:\\T\\one\\two", b"C:\\a\\b.txt"),
            (b"C:\\a\\b.txt:s", b"C:\\T\\one\\two", b"C:\\a\\b.txt:s"),
            (
                b"C:/a/b.txt:s:$DATA",
                b"C:\\T\\one\\two",
                b"C:\\a\\b.txt:s:$DATA",
            ),
            (b"a\\b:c", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\b:c"),
            (b"a/b:c", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\b:c"),
            (b"a:b:c", b"C:\\T\\one\\two", b"A:\\b:c"),
            (b"b.txt:s", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\b.txt:s"),
            (b":", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\:"),
            (b":b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\:b"),
            (b":\\b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\:\\b"),
            (b"C::b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\:b"),
            (b"C:\\a.b\\", b"C:\\T\\one\\two", b"C:\\a.b\\"),
            (b"a.b/", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a.b\\"),
            (
                b"\\\\?\\UNC\\server\\share\\f.txt",
                b"C:\\T\\one\\two",
                b"\\\\?\\UNC\\server\\share\\f.txt",
            ),
            (
                b"//?/C:/a/b.txt",
                b"C:\\T\\one\\two",
                b"\\\\?\\C:\\a\\b.txt",
            ),
            (b"\\\\server", b"C:\\T\\one\\two", b"\\\\server"),
            (b"\\\\server\\", b"C:\\T\\one\\two", b"\\\\server\\"),
            (
                b"\\\\server\\share\\",
                b"C:\\T\\one\\two",
                b"\\\\server\\share\\",
            ),
            (b"\\\\", b"C:\\T\\one\\two", b"\\\\"),
            (b"//", b"C:\\T\\one\\two", b"\\\\"),
            (b"C:\\\\", b"C:\\T\\one\\two", b"C:\\"),
            (b"C:\\\\a", b"C:\\T\\one\\two", b"C:\\a"),
            (b"a\\\\", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\"),
            (b"a//b//", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a\\b\\"),
            (b"..\\", b"C:\\T\\one\\two", b"C:\\T\\one\\"),
            (b"./", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\"),
            (b"C:..", b"C:\\T\\one\\two", b"C:\\T\\one"),
            (b"C:.", b"C:\\T\\one\\two", b"C:\\T\\one\\two"),
            (b"C:\\..\\a", b"C:\\T\\one\\two", b"C:\\a"),
            (
                b"\\\\server\\share\\..\\..\\f",
                b"C:\\T\\one\\two",
                b"\\\\server\\share\\f",
            ),
            (b"C:\\a\\...", b"C:\\T\\one\\two", b"C:\\a\\"),
            (b"...", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\"),
            (b".a.b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\.a.b"),
            (b"a..b", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a..b"),
            (b"a.", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\a"),
            (
                b"a b\\c d.e f",
                b"C:\\T\\one\\two",
                b"C:\\T\\one\\two\\a b\\c d.e f",
            ),
            (b"COM1", b"C:\\T\\one\\two", b"COM1"),
            (b"nul.txt", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\nul.txt"),
            (b"C:\\a\\NUL", b"C:\\T\\one\\two", b"NUL"),
            (b"C:NUL", b"C:\\T\\one\\two", b"NUL"),
            (b"a/nul:", b"C:\\T\\one\\two", b"nul"),
            (b"NUL .", b"C:\\T\\one\\two", b"NUL"),
            (b"com1::", b"C:\\T\\one\\two", b"com1"),
            (b"COM0", b"C:\\T\\one\\two", b"C:\\T\\one\\two\\COM0"),
            (b"CONIN$", b"C:\\T\\one\\two", b"CONIN$"),
            (
                b"a\\CONIN$",
                b"C:\\T\\one\\two",
                b"C:\\T\\one\\two\\a\\CONIN$",
            ),
            (b"..\\COM1", b"C:\\T\\one\\two", b"C:\\T\\one\\COM1"),
            (b"C:\\COM1", b"C:\\T\\one\\two", b"C:\\COM1"),
            (b"z:b", b"C:\\T\\one\\two", b"Z:\\b"),
            (b"Z:\\q", b"C:\\T\\one\\two", b"Z:\\q"),
            (b"C:\\a\\ ", b"C:\\T\\one\\two", b"C:\\a\\"),
            (b"C:\\ a", b"C:\\T\\one\\two", b"C:\\ a"),
            (b"C:b.txt", b"D:\\a\\correxxt\\correxxt", b"C:\\b.txt"),
            (b"C:", b"D:\\a\\correxxt\\correxxt", b"C:\\"),
            (
                b"D:b.txt",
                b"D:\\a\\correxxt\\correxxt",
                b"D:\\a\\correxxt\\correxxt\\b.txt",
            ),
            (b"\\a\\b", b"D:\\a\\correxxt\\correxxt", b"D:\\a\\b"),
            (
                b"b",
                b"D:\\a\\correxxt\\correxxt",
                b"D:\\a\\correxxt\\correxxt\\b",
            ),
        ];
        for (name, cwd, want) in rows {
            let full = windows_full_name(name, cwd, |_| None);
            assert_eq!(
                String::from_utf8_lossy(&full),
                String::from_utf8_lossy(want),
                "{} in {}",
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(cwd)
            );
        }
    }

    /// A name relative to another drive uses that drive's own directory where it has one, and
    /// that drive's root where the directory named is on another drive.
    #[test]
    fn a_name_relative_to_another_drive_uses_its_own_directory() {
        let own = |letter: u8| (letter == b'C').then(|| br"C:\x\y".to_vec());
        assert_eq!(
            windows_full_name(b"c:b.txt", br"D:\w", own),
            br"C:\x\y\b.txt"
        );
        let elsewhere = |_: u8| Some(br"E:\x".to_vec());
        assert_eq!(
            windows_full_name(b"C:b.txt", br"D:\w", elsewhere),
            br"C:\b.txt"
        );
    }

    /// A part that names an entry takes its stored spelling, up to the first part that names none;
    /// the root, a wildcard, a trailing separator and the `\\?\` form stay as written.
    #[test]
    fn qualify_takes_the_stored_spelling_on_windows() {
        let known: [(&[u8], &[u8]); 5] = [
            (br"C:\T", b"T"),
            (br"C:\T\SUB", b"Sub"),
            (br"C:\T\Sub\B.TXT", b"b.txt"),
            (br"C:\T\ALONGF~1.TXT", b"A long file name.txt"),
            (br"\\s\x\D", b"d"),
        ];
        let stored = |name: &[u8]| {
            let upper = name.to_ascii_uppercase();
            known
                .iter()
                .find(|(path, _)| path.to_ascii_uppercase() == upper)
                .map(|(_, spelled)| spelled.to_vec())
        };
        let rows: [(&[u8], &[u8]); 9] = [
            (br"C:\T\SUB\B.TXT", br"C:\T\Sub\b.txt"),
            (br"C:\T\SUB\", br"C:\T\Sub\"),
            (br"C:\T\SUB\none.txt", br"C:\T\Sub\none.txt"),
            (br"C:\T\NONE\B.TXT", br"C:\T\NONE\B.TXT"),
            (br"C:\T\ALONGF~1.TXT", br"C:\T\A long file name.txt"),
            (br"C:\T\S*\B.TXT", br"C:\T\S*\B.TXT"),
            (br"\\s\x\D\f", br"\\s\x\d\f"),
            (br"\\?\C:\T\SUB", br"\\?\C:\T\SUB"),
            (b"NUL", b"NUL"),
        ];
        for (full, want) in rows {
            assert_eq!(
                String::from_utf8_lossy(&super::with_stored_spelling(full, stored)),
                String::from_utf8_lossy(want)
            );
        }
    }
}

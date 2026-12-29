//! The program that a command line names on Windows, which the default environment
//! starts without `cmd.exe` where it finds one, as ooRexx does there
//! (`env.commands.windows.program`).

/// Whether `command` holds `|`, `<`, `>` or `&` outside double quotes, which leaves it to
/// `cmd.exe`.
pub(crate) fn needs_shell(command: &[u8]) -> bool {
    let mut quoted = false;
    for &byte in command {
        match byte {
            b'"' => quoted = !quoted,
            b'|' | b'<' | b'>' | b'&' if !quoted => return true,
            _ => {}
        }
    }
    false
}

/// The names that Windows tries as the program of the command line `command`, in the order it
/// tries them, each with the rest of the line after it: a quoted first part alone, or else the line
/// up to each blank or tab in turn, and then the whole line. Leading blanks and tabs are no part of
/// a name.
pub(crate) fn program_names(command: &[u8]) -> Vec<(&[u8], &[u8])> {
    let line = command.trim_ascii_start();
    if let Some(after) = line.strip_prefix(b"\"") {
        return match after.iter().position(|byte| *byte == b'"') {
            Some(end) => vec![(&after[..end], &after[end + 1..])],
            None => vec![(after, &b""[..])],
        };
    }
    let mut names: Vec<(&[u8], &[u8])> = line
        .iter()
        .enumerate()
        .filter(|(_, byte)| matches!(byte, b' ' | b'\t'))
        .map(|(at, _)| (&line[..at], &line[at..]))
        .collect();
    names.push((line, &b""[..]));
    names.retain(|(name, _)| !name.is_empty());
    names
}

/// What follows a program's name on the command line that the program gets, `rest` as it stands
/// but for the one blank or tab after the name, which `raw_arg` puts back, or `None` where `rest`
/// is empty.
pub(crate) fn arguments(rest: &[u8]) -> Option<&[u8]> {
    match rest {
        [] => None,
        [b' ' | b'\t', after @ ..] => Some(after),
        _ => Some(rest),
    }
}

/// The file that the program name `name` names, or `None` where there is none that can be started
/// without `cmd.exe`. A name without an extension in its last part gets `.exe`. A name with a drive
/// or a separator is taken against `cwd`, the interpreter's directory, where it is relative; any
/// other is looked for in each of `directories` in turn. Only a file whose extension is `.exe` or
/// `.com` counts, so that a batch file, or a name that only `cmd.exe` knows, goes to `cmd.exe`.
pub(crate) fn resolve(
    name: &[u8],
    cwd: &[u8],
    directories: &[Vec<u8>],
    is_file: impl Fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    let last = name
        .rsplit(|byte| matches!(byte, b'\\' | b'/'))
        .next()
        .unwrap_or_default();
    if last.is_empty() {
        return None;
    }
    let named: Vec<u8> = if last.contains(&b'.') {
        name.to_vec()
    } else {
        [name, b".exe"].concat()
    };
    let lower = named.to_ascii_lowercase();
    if !(lower.ends_with(b".exe") || lower.ends_with(b".com")) {
        return None;
    }
    let with_path = named.iter().any(|byte| matches!(byte, b'\\' | b'/' | b':'));
    let candidates: Vec<Vec<u8>> = if with_path {
        let absolute = named.starts_with(br"\\")
            || named.starts_with(b"//")
            || matches!(named.as_slice(), [_, b':', b'\\' | b'/', ..]);
        if absolute {
            vec![named]
        } else {
            vec![joined(cwd, &named)]
        }
    } else {
        directories
            .iter()
            .filter(|directory| !directory.is_empty())
            .map(|directory| joined(directory, &named))
            .collect()
    };
    candidates.into_iter().find(|candidate| is_file(candidate))
}

/// `name` after `directory`, with one separator between them.
fn joined(directory: &[u8], name: &[u8]) -> Vec<u8> {
    if directory.ends_with(b"\\") || directory.ends_with(b"/") {
        [directory, name].concat()
    } else {
        [directory, b"\\", name].concat()
    }
}

/// The directories that Windows looks in for a program named without a path, in its order: the
/// directory of the running program, the interpreter's directory `cwd`, the system's own
/// directories under `system_root`, and each directory of `path`, the `PATH` that a child gets.
pub(crate) fn search_directories(
    program_directory: Option<&[u8]>,
    cwd: &[u8],
    system_root: &[u8],
    path: &[u8],
) -> Vec<Vec<u8>> {
    let mut directories = Vec::new();
    if let Some(directory) = program_directory {
        directories.push(directory.to_vec());
    }
    directories.push(cwd.to_vec());
    directories.push(joined(system_root, b"System32"));
    directories.push(joined(system_root, b"System"));
    directories.push(system_root.to_vec());
    for entry in path.split(|byte| *byte == b';') {
        let entry = entry.trim_ascii();
        let entry = entry
            .strip_prefix(b"\"")
            .and_then(|inner| inner.strip_suffix(b"\""))
            .unwrap_or(entry);
        if !entry.is_empty() {
            directories.push(entry.to_vec());
        }
    }
    directories
}

#[cfg(test)]
mod tests;

//! The commands that the interpreter does itself on Windows (`env.commands.windows.inprocess`):
//! `cd`, `chdir`, `set` and the letter of a drive with its colon. What each does is read here from
//! the command alone, so that the reading is tested on every system.

/// What a command does to the program.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Makes the directory of this name current.
    Directory(Vec<u8>),
    /// Makes the directory that this drive keeps current.
    Drive(u8),
    /// Gives the variable of this name this value.
    Set(Vec<u8>, Vec<u8>),
}

/// What `command`, sent to `handler`, does in the program itself. `PATH`, which runs no shell,
/// leaves every command to a program.
#[cfg(windows)]
pub(super) fn act_of(
    interp: &crate::Interp,
    handler: &super::Handler,
    command: &[u8],
) -> Option<Act> {
    match handler {
        super::Handler::Shell(_) => read(command, |name| interp.env_get(name)),
        super::Handler::Path => None,
    }
}

/// What `command` does in the program itself, where `look_up` reads the variables that it refers
/// to, or `None` where the environment has to run it.
pub(super) fn read<'a>(command: &[u8], look_up: impl Fn(&[u8]) -> Option<&'a [u8]>) -> Option<Act> {
    if super::program::needs_shell(command) || command.contains(&0) {
        return None;
    }
    let text = trim_start(command.strip_prefix(b"@").unwrap_or(command));
    if let [drive, b':', after @ ..] = text
        && matches!(after, [] | [b' ', ..])
    {
        return Some(Act::Drive(*drive));
    }
    let word = text.iter().position(|&byte| byte == b' ')?;
    let (word, argument) = (&text[..word], trim_start(&text[word..]));
    if word.eq_ignore_ascii_case(b"set") {
        let equals = argument.iter().position(|&byte| byte == b'=')?;
        let (name, value) = (&argument[..equals], &argument[equals + 1..]);
        return (!name.is_empty()).then(|| Act::Set(name.to_vec(), expand(value, look_up)));
    }
    let changes = word.eq_ignore_ascii_case(b"cd") || word.eq_ignore_ascii_case(b"chdir");
    // `cd` alone prints the current directory, which `cmd.exe` does.
    if !changes || argument.is_empty() {
        return None;
    }
    let name = argument.iter().copied().filter(|&byte| byte != b'"');
    Some(Act::Directory(name.collect()))
}

fn trim_start(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&byte| byte != b' ');
    &text[start.unwrap_or(text.len())..]
}

/// `text` with each `%NAME%` whose variable has a value replaced by it. Any other `%` stays, and
/// the reading goes on right behind it, so that `%NO%Y%` holds a reference to `Y`.
fn expand<'a>(text: &[u8], look_up: impl Fn(&[u8]) -> Option<&'a [u8]>) -> Vec<u8> {
    let mut value = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let held = (byte == b'%')
            .then(|| after.iter().position(|&byte| byte == b'%'))
            .flatten()
            .and_then(|end| Some((look_up(&after[..end])?, &after[end + 1..])));
        match held {
            Some((held, beyond)) => {
                value.extend_from_slice(held);
                rest = beyond;
            }
            None => value.push(byte),
        }
    }
    value
}

/// Does `act` in the program and answers its return code, which is Windows's number of the error
/// where the directory can't be made current.
#[cfg(windows)]
pub(super) fn run(interp: &mut crate::Interp, act: Act) -> i32 {
    /// Windows's number for a letter that is no drive's.
    const ERROR_INVALID_DRIVE: i32 = 15;
    let name = match act {
        Act::Set(name, value) => {
            interp.env_set(&name, Some(value));
            return 0;
        }
        Act::Drive(drive) if !drive.is_ascii_alphabetic() => return ERROR_INVALID_DRIVE,
        Act::Drive(drive) => vec![drive, b':'],
        Act::Directory(name) => name,
    };
    match super::physical_directory(interp, &name) {
        Ok(directory) => {
            // The drive keeps the directory for the names that are relative to it.
            let spelled = directory.as_os_str().as_encoded_bytes();
            if let [drive, b':', b'\\', ..] = spelled {
                let variable = [b'=', drive.to_ascii_uppercase(), b':'];
                interp.env_set(&variable, Some(spelled.to_vec()));
            }
            interp.set_cwd(directory);
            0
        }
        Err(number) => number,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look_up(name: &[u8]) -> Option<&'static [u8]> {
        match name {
            b"Y" => Some(b"why"),
            b"N" => Some(b"nam"),
            b"EMPTY" => Some(b""),
            b"=C:" => Some(br"C:\here"),
            _ => None,
        }
    }

    /// The value that `set X=` and `text` give the variable.
    fn value(text: &str) -> String {
        match read(format!("set X={text}").as_bytes(), look_up) {
            Some(Act::Set(name, value)) if name == b"X" => String::from_utf8(value).unwrap(),
            other => panic!("{text}: {other:?}"),
        }
    }

    /// The directory that `command` makes current, or the null string where the environment runs it.
    fn directory(command: &str) -> String {
        match read(command.as_bytes(), look_up) {
            Some(Act::Directory(name)) => String::from_utf8(name).unwrap(),
            None => String::new(),
            other => panic!("{command}: {other:?}"),
        }
    }

    // spec: env.commands.windows.inprocess
    #[test]
    fn set_replaces_the_references_that_have_a_value() {
        for (text, expected) in [
            ("1", "1"),
            ("", ""),
            (" 1 ", " 1 "),
            ("a=b", "a=b"),
            ("\"q\"", "\"q\""),
            (r"a\\b^c", r"a\\b^c"),
            ("$Y", "$Y"),
            ("%Y%", "why"),
            ("a%Y%b%Y%c", "awhybwhyc"),
            ("%Y%%Y%", "whywhy"),
            ("%%Y%%", "%why%"),
            ("%%%Y%", "%%why"),
            ("%NO%Y%", "%NOwhy"),
            ("%NO%N%Y%", "%NOnamY%"),
            ("%Y%N%", "whyN%"),
            ("%NO%z", "%NO%z"),
            ("50%", "50%"),
            ("%%", "%%"),
            ("[%EMPTY%]", "[]"),
            ("%=C:%", r"C:\here"),
        ] {
            assert_eq!(value(text), expected, "{text:?}");
        }
    }

    // spec: env.commands.windows.inprocess
    #[test]
    fn set_takes_its_name_as_it_stands() {
        for (command, name, value) in [
            ("SET X=1", "X", "1"),
            ("@ set  X=1", "X", "1"),
            ("set X = 1", "X ", " 1"),
            ("set \"X=1\"", "\"X", "1\""),
            ("set %Y%=1", "%Y%", "1"),
            ("set /a X=1", "/a X", "1"),
        ] {
            let expected = Act::Set(name.into(), value.into());
            assert_eq!(
                read(command.as_bytes(), look_up),
                Some(expected),
                "{command}"
            );
        }
        for command in [
            "set",
            "set X",
            "set =1",
            "set,X=1",
            "set\tX=1",
            "set X=a&b",
            "setx X=1",
        ] {
            assert_eq!(read(command.as_bytes(), look_up), None, "{command}");
        }
    }

    // spec: env.commands.windows.inprocess
    #[test]
    fn cd_takes_its_name_without_the_quotes() {
        for (command, expected) in [
            ("cd sub", "sub"),
            ("  CD  sub", "sub"),
            ("@chdir sub", "sub"),
            ("cd a b", "a b"),
            ("cd \"a b\"\\c", r"a b\c"),
            ("cd \"a&b\"", "a&b"),
            ("cd a;b", "a;b"),
            ("cd ~", "~"),
            ("cd %Y%", "%Y%"),
            ("cd /d sub", "/d sub"),
        ] {
            assert_eq!(directory(command), expected, "{command}");
        }
        for command in [
            "cd",
            "cd  ",
            "cd..",
            "cd\\",
            "cd\tsub",
            "\tcd sub",
            " @cd sub",
            "@@cd sub",
            "cd=sub",
            "cd sub & echo",
            "cd sub > out",
            "export X=1",
            "unset X",
            "cd a\0b",
            "",
        ] {
            assert_eq!(read(command.as_bytes(), look_up), None, "{command:?}");
        }
        assert_eq!(read(b"cd \"\"", look_up), Some(Act::Directory(Vec::new())));
    }

    // spec: env.commands.windows.inprocess
    #[test]
    fn a_drive_stands_alone() {
        for (command, drive) in [
            ("D:", b'D'),
            (" d:  ", b'd'),
            ("@C:", b'C'),
            ("D: x", b'D'),
            ("1:", b'1'),
        ] {
            assert_eq!(
                read(command.as_bytes(), look_up),
                Some(Act::Drive(drive)),
                "{command}"
            );
        }
        for command in ["D:\\", "D:x", "dd:", " :", ":"] {
            assert_eq!(read(command.as_bytes(), look_up), None, "{command}");
        }
    }
}

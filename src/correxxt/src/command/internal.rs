//! The commands that the interpreter does itself (`env.commands.inprocess`): `cd`, `export`, `set`
//! and `unset`, whose effect on the current directory or on the environment variables is the
//! program's.
//!
//! In the rules of these commands a blank is the space alone. A tab counts only before the word.

use super::{CommandOutcome, physical_directory};
use crate::Interp;

/// The most characters that a name after `$` can have (`env.commands.export`).
const LONGEST_REFERENCE: usize = 255;

/// Does `command` in the program itself where `env.commands.inprocess` says so, and answers what it
/// left. `None` where the environment has to run it.
pub(super) fn run_internally(interp: &mut Interp, command: &[u8]) -> Option<CommandOutcome> {
    let start = command
        .iter()
        .position(|byte| !matches!(byte, b' ' | b'\t'))?;
    let text = &command[start..];
    let (word, argument) = match text.iter().position(|&byte| byte == b' ') {
        Some(end) => (&text[..end], Some(trim_start(&text[end..]))),
        None => (text, None),
    };
    let act = match word {
        b"cd" => change_directory,
        b"export" | b"set" => export,
        b"unset" => unset,
        _ => return None,
    };
    if needs_the_environment(text) {
        return None;
    }
    let rc = act(interp, argument)?;
    let mut outcome = CommandOutcome::of(rc);
    if start > 0 {
        outcome.shown = Some(text.to_vec());
    }
    Some(outcome)
}

/// What follows the word and the blanks behind it, or `None` for a word with no blank behind it.
type Argument<'a> = Option<&'a [u8]>;

/// Whether `text` holds a character that only the environment can give its meaning: one of `;`,
/// `&`, `|`, `<` and `>` outside double quotes with no backslash before it
/// (`env.commands.inprocess`), or a NUL anywhere (`env.commands.deviation.146`).
fn needs_the_environment(text: &[u8]) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    text.iter().any(|&byte| {
        let plain = !std::mem::take(&mut escaped);
        match byte {
            0 => return true,
            b'\\' => escaped = plain,
            b'"' if plain => quoted = !quoted,
            b';' | b'&' | b'|' | b'<' | b'>' => return plain && !quoted,
            _ => {}
        }
        false
    })
}

fn trim_start(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&byte| byte != b' ');
    &text[start.unwrap_or(text.len())..]
}

/// `cd` (`env.commands.cd`). `None` where the directory depends on a `HOME` that has no value or on
/// a user that the host doesn't know.
fn change_directory(interp: &mut Interp, argument: Argument<'_>) -> Option<i32> {
    let argument = argument.unwrap_or_default();
    let written = if argument.is_empty() {
        interp.env_get(b"HOME")?.to_vec()
    } else if let Some(after) = argument.strip_prefix(b"~") {
        expand_tilde(interp, after)?
    } else {
        argument.to_vec()
    };
    let name = unquote(trim_end(&written));
    Some(match physical_directory(interp, &name) {
        Ok(directory) => {
            interp.set_cwd(directory);
            0
        }
        Err(number) => number,
    })
}

/// The name of a directory that `~` and `after` stand for, with its quotes and backslashes still in
/// it. A `~` for `HOME` gets a slash behind it even where none is written, so that it stands for
/// `/` when `HOME` is the null string.
fn expand_tilde(interp: &Interp, after: &[u8]) -> Option<Vec<u8>> {
    let (home, rest) = match after.first() {
        None | Some(b' ') => (interp.env_get(b"HOME")?, &b"/"[..]),
        Some(b'/') => (interp.env_get(b"HOME")?, after),
        Some(_) => {
            let end = after.iter().position(|&byte| byte == b'/');
            let (user, rest) = after.split_at(end.unwrap_or(after.len()));
            let home = crate::builtin::platform::passwd_home(user)?;
            return Some([&home, rest].concat());
        }
    };
    Some([home, rest].concat())
}

/// `name` without the blanks at its end. One that a backslash comes right before stays.
fn trim_end(name: &[u8]) -> &[u8] {
    let end = name.iter().rposition(|&byte| byte != b' ');
    let end = end.map_or(0, |last| last + 1);
    let escaped = end < name.len() && name[..end].ends_with(b"\\");
    &name[..end + usize::from(escaped)]
}

/// `name` without its double quotes, and with each backslash and the character after it replaced by
/// that character.
fn unquote(name: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(name.len());
    let mut bytes = name.iter();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'"' => {}
            b'\\' => plain.extend(bytes.next()),
            _ => plain.push(byte),
        }
    }
    plain
}

/// `export` and `set` (`env.commands.export`). `None` with no argument, for an argument with no
/// `=` that holds a `|` or a `>`, and for one whose name is empty, as `export =3`
/// (`env.commands.export.empty`).
fn export(interp: &mut Interp, argument: Argument<'_>) -> Option<i32> {
    let argument = argument.filter(|argument| !argument.is_empty())?;
    let Some(equals) = argument.iter().position(|&byte| byte == b'=') else {
        let piped = argument.iter().any(|byte| matches!(byte, b'|' | b'>'));
        return (!piped).then_some(0);
    };
    let (name, value) = (&argument[..equals], &argument[equals + 1..]);
    if name.is_empty() {
        return None;
    }
    let value = expand(value, |name| interp.env_get(name));
    interp.env_set(name, Some(value));
    Some(0)
}

/// The value that `text` gives a variable, where `look_up` reads the variables that it refers to
/// (`env.commands.export`).
fn expand<'a>(text: &[u8], look_up: impl Fn(&[u8]) -> Option<&'a [u8]>) -> Vec<u8> {
    let mut value = Vec::with_capacity(text.len());
    let mut quoted = false;
    let mut rest = text;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        match byte {
            b'"' => quoted = !quoted,
            b'\'' if !quoted => {
                let end = after.iter().position(|&byte| byte == b'\'');
                value.extend_from_slice(&after[..end.unwrap_or(after.len())]);
                rest = end.map_or(&[], |end| &after[end + 1..]);
            }
            b'\\' if !after.is_empty() => {
                value.push(after[0]);
                rest = &after[1..];
            }
            b'$' => match reference(after) {
                Some((name, beyond)) => {
                    value.extend_from_slice(look_up(name).unwrap_or_default());
                    rest = beyond;
                }
                None => value.push(byte),
            },
            _ => value.push(byte),
        }
    }
    value
}

/// The name of the reference that `after`, the text behind a `$`, begins with, and the text beyond
/// the reference. `None` where the `$` is an ordinary character.
fn reference(after: &[u8]) -> Option<(&[u8], &[u8])> {
    let braced = after.strip_prefix(b"{");
    let named = braced.unwrap_or(after);
    let end = named
        .iter()
        .position(|&byte| !(byte.is_ascii_alphanumeric() || byte == b'_'))
        .unwrap_or(named.len());
    if !(1..=LONGEST_REFERENCE).contains(&end) {
        return None;
    }
    let (name, beyond) = named.split_at(end);
    let beyond = match braced {
        Some(_) => beyond.strip_prefix(b"}")?,
        None => beyond,
    };
    Some((name, beyond))
}

/// `unset` (`env.commands.unset`). `None` with no blank behind the word, and for an argument that
/// holds a `=`. Blanks alone are enough, and then nothing is removed.
fn unset(interp: &mut Interp, argument: Argument<'_>) -> Option<i32> {
    let argument = argument.filter(|argument| !argument.contains(&b'='))?;
    interp.env_set(argument, None);
    Some(0)
}

#[cfg(test)]
mod tests;

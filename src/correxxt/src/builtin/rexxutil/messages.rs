//! The `REXXUTIL` message routines: `SysGetMessage`, `SysGetMessageX`, `SysFormatMessage` and
//! `SysGetErrorText`.

#[cfg(unix)]
use correxxt_cast::CastTruncate;

use correxxt_core::ObjRef;

#[cfg(unix)]
use super::optional_text;
#[cfg(unix)]
use super::stems::positive;
use super::{c_string, check_arity, int_argument, marshalled, required, required_c_string};
use crate::error::Raised;
use crate::{Failure, Interp};

// The message catalogs and the two routines that read them are those of a Unix-like system
// (`util.windows.unix-only`).
#[cfg(unix)]
mod catalog;
#[cfg(unix)]
use catalog::{Refusal, Surroundings};

/// The catalog name that means the interpreter's own messages.
#[cfg(unix)]
const REXX_CATALOG: &[u8] = b"rexx.cat";

#[cfg(unix)]
const MESSAGE_NOT_FOUND: &[u8] = b"Error: Message not found";

#[cfg(unix)]
const CATALOG_NOT_FOUND: &[u8] = b"Error: Message catalog not found";

#[cfg(unix)]
const CATALOG_INVALID: &[u8] = b"Error: Invalid message catalog";

/// The most substitution values a message formats.
const SUBSTITUTION_LIMIT: usize = 9;

/// The bound on the mapped messages: messages whose major code is below this
/// have a message number the lookup finds.
const MAPPED_MAJOR_LIMIT: u16 = 102;

/// `SysGetMessage(number [, catalog] [, substitution...])`: message `number`
/// of set 1.
#[cfg(unix)]
pub(crate) fn get_message(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let number = positive(interp, args, 1)?;
    let catalog = optional_text(interp, args, 2)?;
    let message = error_message(interp, catalog.as_deref(), 1, native_int(number));
    format_message(interp, &message, Substitutions::Arguments(args.to_vec()), 3)
}

/// `SysGetMessageX(set, number [, catalog] [, substitution...])`.
#[cfg(unix)]
pub(crate) fn get_message_x(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    let set = positive(interp, args, 1)?;
    let number = positive(interp, args, 2)?;
    let catalog = optional_text(interp, args, 3)?;
    let message = error_message(
        interp,
        catalog.as_deref(),
        native_int(set),
        native_int(number),
    );
    format_message(interp, &message, Substitutions::Arguments(args.to_vec()), 4)
}

/// `SysFormatMessage(message, substitutions)`: `&1` to `&9` in `message`
/// replaced by the array's items.
pub(crate) fn format(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let message = required_c_string(interp, args, 1)?;
    let array = substitution_array(interp, required(args, 2)?)?;
    format_message(interp, &message, Substitutions::Array(array), 1)
}

/// `SysGetErrorText(errno)`: `strerror`'s text, or on Windows the system's text for its own number and
/// the null string where it has none (`util.windows.error-text`).
pub(crate) fn error_text(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let number = int_argument(interp, required(args, 1)?, 1)?;
    let number = i32::try_from(number).expect("int_argument answers an int");
    let text = strerror(number);
    // Where Windows has no text for the number, the standard library writes one of its own, which
    // starts so.
    if cfg!(windows) && text.starts_with(b"OS Error ") {
        return Ok(interp.text_built(Vec::new()));
    }
    Ok(interp.text_built(text))
}

/// The system's text for the error `number`, as the standard library's error
/// display renders it before its own ` (os error N)` suffix.
pub(crate) fn strerror(number: i32) -> Vec<u8> {
    let rendered = std::io::Error::from_raw_os_error(number).to_string();
    let suffix = format!(" (os error {number})");
    rendered
        .strip_suffix(&suffix)
        .unwrap_or(&rendered)
        .as_bytes()
        .to_vec()
}

/// The low 32 bits of a positive whole number, so `SysGetMessage(4294967301)` is
/// message 5.
#[cfg(unix)]
fn native_int(value: i64) -> i32 {
    i32::cast_truncate(value)
}

/// The interpreter's own message where `catalog` is omitted or is `rexx.cat`,
/// else the catalog's.
#[cfg(unix)]
fn error_message(interp: &Interp, catalog: Option<&[u8]>, set: i32, number: i32) -> Vec<u8> {
    match catalog.map(c_string) {
        None | Some(REXX_CATALOG) => {
            let found = if set == 1 { rexx_message(number) } else { None };
            found.map_or(MESSAGE_NOT_FOUND, str::as_bytes).to_vec()
        }
        Some(name) => catalog_message(interp, name, set, number),
    }
}

/// The text of the message that has the message number `number`.
#[cfg(unix)]
fn rexx_message(number: i32) -> Option<&'static str> {
    mapped_message(number).map(|message| message.text)
}

/// The message that has the message number `number`.
/// correxxt's own messages carry number 0 and are not mapped.
pub(crate) fn mapped_message(number: i32) -> Option<&'static correxxt_inventory::errors::Message> {
    correxxt_inventory::errors::MESSAGES.iter().find(|message| {
        message.major < MAPPED_MAJOR_LIMIT
            && message.number != correxxt_inventory::errors::OWN_MESSAGE_NUMBER
            && i32::from(message.number) == number
    })
}

/// Where message formatting reads its substitution values.
enum Substitutions {
    /// The routine's own arguments.
    #[cfg(unix)]
    Arguments(Vec<Option<ObjRef>>),
    /// An array, read item by item as each is converted, since a conversion
    /// can change it.
    Array(ObjRef),
}

impl Substitutions {
    /// How many values there are.
    fn size(&self, interp: &Interp) -> usize {
        match self {
            #[cfg(unix)]
            Substitutions::Arguments(args) => args.len(),
            Substitutions::Array(array) => interp.array_slots(*array).map_or(0, <[_]>::len),
        }
    }

    /// The value at `index`, counted from 1.
    fn at(&self, interp: &Interp, index: usize) -> Option<ObjRef> {
        match self {
            #[cfg(unix)]
            Substitutions::Arguments(args) => args.get(index - 1).copied().flatten(),
            Substitutions::Array(array) => interp
                .array_slots(*array)
                .and_then(|slots| slots.get(index - 1).copied().flatten()),
        }
    }
}

/// `message` with `&1` to `&9` replaced by the substitution values from
/// position `first` on, a reference past them replaced by nothing. 40.1 where there are more than nine values.
///
/// Every value is converted, in order, before the message is read, an omitted
/// one as the null string. A conversion that raises ends the call, and no later
/// value is converted (r[util.sysformatmessage.substitutions]).
fn format_message(
    interp: &mut Interp,
    message: &[u8],
    substitutions: Substitutions,
    first: usize,
) -> Result<ObjRef, Failure> {
    let size = substitutions.size(interp);
    let count = (size + 1).saturating_sub(first);
    if count > SUBSTITUTION_LIMIT {
        return Err(Raised::routine_failed(b"SysFormatMessage").into());
    }
    let mut values = Vec::with_capacity(count);
    for index in first..=size {
        values.push(match substitutions.at(interp, index) {
            None => Vec::new(),
            Some(value) => substitution_text(interp, value)?,
        });
    }
    Ok(interp.text_built(substitute(message, &values)))
}

/// `message` with each `&` and digit from `1` to `9` replaced by that
/// value, or by nothing where there is none.
fn substitute(message: &[u8], values: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len());
    let mut at = 0;
    while at < message.len() {
        match (message[at], message.get(at + 1)) {
            (b'&', Some(digit @ b'1'..=b'9')) => {
                if let Some(value) = values.get(usize::from(digit - b'1')) {
                    out.extend_from_slice(value);
                }
                at += 2;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// The value's string value (`r[conv.string.answer]`), up to its first NUL.
fn substitution_text(interp: &mut Interp, value: ObjRef) -> Result<Vec<u8>, Failure> {
    let string = interp.required_string_value(value)?;
    Ok(c_string(&interp.to_text(string)).to_vec())
}

/// A `RexxArrayObject` argument: the array itself, or what an array request
/// answers, rooted. 98.913 where that is not a single-dimensional array.
fn substitution_array(interp: &mut Interp, value: ObjRef) -> Result<ObjRef, Failure> {
    let array = if interp.array_slots(value).is_some() {
        Some(value)
    } else {
        interp.request_array_value(value)?
    };
    if let Some(array) = array {
        interp.roots.activity_mut().push_temp(array);
        if matches!(
            interp.array_body(array),
            Some((_, dimensions)) if dimensions.is_none_or(|shape| shape.len() == 1)
        ) {
            return Ok(array);
        }
    }
    let found = interp.error_name_text(value)?;
    Err(marshalled(Raised::native_argument_not_an_array(&found)))
}

/// The message `number` of set `set` of the Unix catalog `name` (`util.sysgetmessage.catalog`), or the
/// text for a message, a catalog or a sound catalog that isn't there.
#[cfg(unix)]
fn catalog_message(interp: &Interp, name: &[u8], set: i32, number: i32) -> Vec<u8> {
    let surroundings = Surroundings {
        current_directory: interp.cwd_bytes(),
        nlspath: interp.env_get(b"NLSPATH"),
        lang: interp.env_get(b"LANG"),
    };
    let message = surroundings
        .open(name)
        .ok_or(Refusal::NoCatalog)
        .and_then(|file| catalog::message(&file, set, number));
    message.unwrap_or_else(|refusal| {
        match refusal {
            Refusal::NoCatalog => CATALOG_NOT_FOUND,
            Refusal::Damaged => CATALOG_INVALID,
            Refusal::NoMessage => MESSAGE_NOT_FOUND,
        }
        .to_vec()
    })
}

#[cfg(test)]
mod tests;

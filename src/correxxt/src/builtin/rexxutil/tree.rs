//! `SysFileTree`: what is common to all systems.

use correxxt_core::ObjRef;

use super::search::Found;
use super::{answer, c_string, check_arity, optional_text, required, required_c_string};
use crate::error::Raised;
use crate::{Failure, Interp};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// The routine's name as its errors give it.
const ROUTINE: &str = "SysFileTree";

/// The most characters of an attribute mask.
const LONGEST_MASK: usize = 5;

/// What one call looks for and how it reports what it finds, from the option
/// letters.
#[derive(Clone, Copy)]
struct TreeOptions {
    files: bool,
    directories: bool,
    recurse: bool,
    /// `O`: the name alone, with no date, size or attributes.
    names_only: bool,
    /// `T`: the date as `YY/MM/DD/HH/MM`.
    editable_time: bool,
    /// `L`: the date as `YYYY-MM-DD HH:MM:SS`, over `T`.
    long_time: bool,
    /// `H`: the size twenty wide and never capped.
    long_size: bool,
    /// `I`: the final name matched without case.
    #[cfg(unix)]
    caseless: bool,
}

/// `SysFileTree(filespec, stem [, options [, tattrib [, nattrib]]])`. A call that raises an error
/// after the stem is known sets its tail `0` to 0.
pub(crate) fn file_tree(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 5)?;
    let spec = required_c_string(interp, args, 1)?;
    let target = required(args, 2)?;
    let options = optional_text(interp, args, 3)?;
    let target_mask = optional_text(interp, args, 4)?;
    let new_mask = optional_text(interp, args, 5)?;
    let found = Found::resolve(interp, target, 2)?;

    let options = match checked_options(
        &spec,
        options.as_deref(),
        target_mask.as_deref(),
        new_mask.as_deref(),
    ) {
        Ok(options) => options,
        Err(failure) => {
            found.complete(interp, 0);
            return Err(failure);
        }
    };
    let lines = platform::find(
        interp,
        &spec,
        options,
        target_mask.as_deref().map(c_string).unwrap_or_default(),
        new_mask.as_deref().map(c_string).unwrap_or_default(),
    );
    let count = lines.len();
    for (index, line) in lines.into_iter().enumerate() {
        found.add(interp, index + 1, line)?;
    }
    found.complete(interp, count);
    Ok(answer(interp, 0))
}

/// The options of a call, after its arguments are checked (`util.sysfiletree.order`): the pattern,
/// the option letters and the two attribute masks. An argument that is not given is `None`. Each may
/// have more after a NUL, which doesn't count: [`c_string`] leaves it away.
fn checked_options(
    spec: &[u8],
    options: Option<&[u8]>,
    target_mask: Option<&[u8]>,
    new_mask: Option<&[u8]>,
) -> Result<TreeOptions, Failure> {
    if c_string(spec).is_empty() {
        return Err(Raised::routine_null_argument(ROUTINE, 1).into());
    }
    let mut checked = TreeOptions {
        files: true,
        directories: true,
        recurse: false,
        names_only: false,
        editable_time: false,
        long_time: false,
        long_size: false,
        #[cfg(unix)]
        caseless: false,
    };
    if let Some(options) = options {
        if c_string(options).is_empty() {
            return Err(Raised::routine_null_argument(ROUTINE, 3).into());
        }
        for letter in c_string(options) {
            match letter.to_ascii_uppercase() {
                b'B' => (checked.files, checked.directories) = (true, true),
                b'D' => (checked.files, checked.directories) = (false, true),
                b'F' => (checked.files, checked.directories) = (true, false),
                b'S' => checked.recurse = true,
                b'O' => checked.names_only = true,
                b'T' => checked.editable_time = true,
                b'L' => checked.long_time = true,
                b'H' => checked.long_size = true,
                #[cfg(unix)]
                b'I' => checked.caseless = true,
                // Windows never minds the case (`util.sysfiletree.windows`).
                #[cfg(windows)]
                b'I' => {}
                _ => {
                    return Err(Raised::routine_option_combination(
                        ROUTINE,
                        "options",
                        "F, D, B, S, T, L, I, O, or H",
                        options,
                    )
                    .into());
                }
            }
        }
    }
    check_mask(4, target_mask)?;
    check_mask(5, new_mask)?;
    Ok(checked)
}

/// Checks the attribute mask at `position` (`util.sysfiletree.masks`).
fn check_mask(position: usize, mask: Option<&[u8]>) -> Result<(), Failure> {
    let Some(mask) = mask.map(c_string) else {
        return Ok(());
    };
    if mask.len() > LONGEST_MASK || mask.iter().any(|sign| !b"+-*".contains(sign)) {
        return Err(Raised::routine_mask(
            ROUTINE,
            position,
            LONGEST_MASK,
            "'+', '-', or '*'",
            mask,
        )
        .into());
    }
    Ok(())
}

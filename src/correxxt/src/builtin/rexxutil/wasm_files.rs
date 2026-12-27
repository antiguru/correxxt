//! The RexxUtil functions that change a directory, on WebAssembly, where the standard library is
//! the only way to the host's files. Each answers 0 or the host's error number.

use correxxt_core::ObjRef;

use crate::Failure;
use crate::Interp;
use crate::paths::os_path;

use super::{answer, check_arity, path_argument};

fn error_number(outcome: std::io::Result<()>) -> i64 {
    outcome.map_or_else(|error| error.raw_os_error().unwrap_or(0).into(), |()| 0)
}

/// `SysFileDelete(name)`.
pub(crate) fn file_delete(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let code = error_number(std::fs::remove_file(os_path(&path)));
    Ok(answer(interp, code))
}

/// `SysRmDir(name)`, which deletes a file too.
pub(crate) fn rm_dir(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 1)?;
    let path = path_argument(interp, args, 1)?;
    let path = os_path(&path);
    let removed = if path.is_dir() {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    };
    let code = error_number(removed);
    Ok(answer(interp, code))
}

/// `SysMkDir(name [, mode])`. The host has no modes, so that argument is left unread.
pub(crate) fn mk_dir(
    interp: &mut Interp,
    _name: &'static [u8],
    args: &[Option<ObjRef>],
) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let path = path_argument(interp, args, 1)?;
    let code = error_number(std::fs::create_dir(os_path(&path)));
    Ok(answer(interp, code))
}

//! The native of the shipped `checksum.cls`, on the `crc32fast` crate, as
//! `spec/src/packages/checksum.md` specifies it.

use correxxt_core::ObjRef;

use super::rxmath::{check_arity, required};
use crate::error::Raised;
use crate::{Failure, Interp};

/// `ChecksumCrc32(sum, string)`: the CRC-32 of the data whose CRC-32 is `sum`
/// with `string` after it. A checksum is eight upper-case hexadecimal digits.
pub(crate) fn crc32(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<ObjRef, Failure> {
    check_arity(args, 2)?;
    let (sum, string) = (required(args, 1)?, required(args, 2)?);
    let sum = interp.string_value_text(sum)?;
    let string = interp.string_value_text(string)?;
    let Some(sum) = parse(&sum) else {
        return Err(Raised::native_argument_needs_a_string_value(1).into());
    };
    let mut hasher = crc32fast::Hasher::new_with_initial(sum);
    hasher.update(&string);
    Ok(interp.text(format!("{:08X}", hasher.finalize()).as_bytes()))
}

fn parse(sum: &[u8]) -> Option<u32> {
    let sum = std::str::from_utf8(sum).ok()?;
    u32::from_str_radix(sum, 16).ok()
}

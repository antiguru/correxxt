//! Rust state for a Rexx receiver. Its class owns the encoded bytes in an
//! object variable. Copying the receiver copies a value, never a Rust pointer.

use std::ffi::CStr;

use crate::routine::{Answer, Arguments, RoutineError};

/// A class chooses its own representation. Treat the stored bytes as
/// untrusted input, since Rexx code in the same scope can replace them.
pub trait State: Sized {
    fn decode(bytes: Vec<u8>) -> Result<Self, RoutineError>;
    fn encode(self) -> Result<Vec<u8>, RoutineError>;
}

/// An entry in a native method table. The caller commits the new bytes
/// only after the call and result conversion have both succeeded.
pub trait Method {
    const NAME: &'static CStr;
    fn call(state: &mut Option<Vec<u8>>, arguments: Arguments<'_>) -> Answer;
}

/// Run a method on a private copy. Always leave the original bytes alone
/// on error, including a failed conversion of the method result.
pub fn update<T: State>(
    state: &mut Option<Vec<u8>>,
    call: impl FnOnce(&mut T) -> Answer,
) -> Answer {
    let mut value = T::decode(state.clone().ok_or(RoutineError::Failed)?)?;
    let answer = call(&mut value)?;
    *state = Some(value.encode()?);
    Ok(answer)
}

/// An adapter stored in a package's method table.
pub type Call = fn(&mut Option<Vec<u8>>, Arguments<'_>) -> Answer;

//! Value conversions shared by Rust session adapters and native packages.

mod collection;
mod numeric;
pub use collection::{Array, Directory, Kind, Stem, Value};
pub use correxxt_num::{Form, Number, Settings};
pub use numeric::RexxNumber;

/// A supplied argument or a returned value. Rexx strings can contain any bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scalar {
    Nil,
    Bytes(Vec<u8>),
}

/// Argument positions start at one. The limit for an excess argument is
/// the number of parameters declared by the routine.
#[derive(Debug, PartialEq, Eq)]
pub enum RoutineError {
    Missing(usize),
    ExpectedClass(usize, &'static str),
    ExpectedString(usize),
    ExpectedNumber(usize, Vec<u8>),
    ExpectedLogical(Vec<u8>),
    OutsideRange {
        position: usize,
        min: i128,
        max: i128,
        found: Vec<u8>,
    },
    Arithmetic(Box<correxxt_num::ArithError>),
    TooMany(usize),
    Failed,
}

/// An absent result drops RESULT for CALL and raises 44.1 in an expression.
pub type Answer = Result<Option<Value>, RoutineError>;

/// Read supplied arguments lazily so the first error wins. The reader
/// takes a one-based position and answers None for an omitted argument.
pub struct Arguments<'a> {
    len: usize,
    read: &'a mut dyn FnMut(usize, Kind) -> Answer,
    consumed: usize,
    numeric: Settings,
    #[cfg(not(target_family = "wasm"))]
    pub(crate) native: Option<&'a crate::extension::Call>,
}

impl<'a> Arguments<'a> {
    pub fn new(len: usize, read: &'a mut dyn FnMut(usize, Kind) -> Answer) -> Self {
        Self {
            len,
            read,
            consumed: 0,
            numeric: Settings::default(),
            #[cfg(not(target_family = "wasm"))]
            native: None,
        }
    }

    /// Use the caller's settings. Method contexts and standalone adapters
    /// have no calling routine and start with Rexx defaults.
    pub fn with_numeric(mut self, numeric: Settings) -> Self {
        self.numeric = numeric;
        self
    }

    pub fn numeric(&self) -> &Settings {
        &self.numeric
    }

    /// Borrow the next argument as a live callback target. A standalone
    /// adapter has no interpreter and cannot supply such an argument.
    #[cfg(not(target_family = "wasm"))]
    pub fn object(&mut self) -> Result<crate::extension::Object<'a>, RoutineError> {
        self.consumed += 1;
        if self.consumed > self.len {
            return Err(RoutineError::Missing(self.consumed));
        }
        self.native
            .ok_or(RoutineError::Failed)?
            .object(self.consumed, self.numeric.clone())
    }

    /// Read one position, including an omission at the end of the list.
    pub fn optional(&mut self) -> Result<Option<Scalar>, RoutineError> {
        self.take::<Option<Scalar>>()
    }

    fn next(&mut self, kind: Kind) -> Answer {
        self.consumed += 1;
        if self.consumed > self.len {
            return Ok(None);
        }
        (self.read)(self.consumed, kind)
    }

    /// Read one required position. A supplied nil counts as present.
    pub fn required(&mut self) -> Result<Scalar, RoutineError> {
        self.optional()?.ok_or(RoutineError::Missing(self.consumed))
    }

    /// Check the arity after converting all declared parameters.
    pub fn finish(self) -> Result<(), RoutineError> {
        if self.consumed < self.len {
            return Err(RoutineError::TooMany(self.consumed));
        }
        Ok(())
    }

    pub fn all(mut self) -> Result<Vec<Option<Scalar>>, RoutineError> {
        (self.consumed..self.len).map(|_| self.optional()).collect()
    }
}

/// Convert one supplied value. The default for an omitted position is
/// 88.901. `Option<T>` changes only that case, so `Some(Scalar::Nil)`
/// stays distinct from an omitted argument.
pub trait FromRexx: Sized {
    const KIND: Kind = Kind::Scalar;
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError>;

    /// The call supplies its NUMERIC settings for context-sensitive types.
    fn from_rexx_with(value: Value, position: usize, _: &Settings) -> Result<Self, RoutineError> {
        Self::from_rexx(value, position)
    }

    fn omitted(position: usize) -> Result<Self, RoutineError> {
        Err(RoutineError::Missing(position))
    }
}

impl FromRexx for Scalar {
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        match value {
            Value::Scalar(value) => Ok(value),
            _ => Err(RoutineError::ExpectedString(position)),
        }
    }
}

impl FromRexx for Vec<u8> {
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        match Scalar::from_rexx(value, position)? {
            Scalar::Bytes(bytes) => Ok(bytes),
            Scalar::Nil => Err(RoutineError::ExpectedString(position)),
        }
    }
}

/// Rust text requires UTF-8. Use `Vec<u8>` for arbitrary Rexx strings.
impl FromRexx for String {
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        String::from_utf8(Vec::from_rexx(value, position)?)
            .map_err(|_| RoutineError::ExpectedString(position))
    }
}

impl<T: FromRexx> FromRexx for Option<T> {
    const KIND: Kind = T::KIND;
    fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
        T::from_rexx(value, position).map(Some)
    }

    fn from_rexx_with(
        value: Value,
        position: usize,
        numeric: &Settings,
    ) -> Result<Self, RoutineError> {
        T::from_rexx_with(value, position, numeric).map(Some)
    }

    fn omitted(_: usize) -> Result<Self, RoutineError> {
        Ok(None)
    }
}

impl Arguments<'_> {
    /// Convert the next parameter, numbering it from one for errors.
    pub fn take<T: FromRexx>(&mut self) -> Result<T, RoutineError> {
        match self.next(T::KIND)? {
            Some(value) => T::from_rexx_with(value, self.consumed, &self.numeric),
            None => T::omitted(self.consumed),
        }
    }
}

/// Convert a routine's result. Return `()` for no result and
/// `Scalar::Nil` for a result of `.nil`.
pub trait IntoRexx {
    fn into_rexx(self) -> Answer;
}

impl IntoRexx for () {
    fn into_rexx(self) -> Answer {
        Ok(None)
    }
}

impl IntoRexx for Scalar {
    fn into_rexx(self) -> Answer {
        Ok(Some(self.into()))
    }
}

impl IntoRexx for Vec<u8> {
    fn into_rexx(self) -> Answer {
        Scalar::Bytes(self).into_rexx()
    }
}

impl IntoRexx for String {
    fn into_rexx(self) -> Answer {
        self.into_bytes().into_rexx()
    }
}

impl<T: IntoRexx> IntoRexx for Result<T, RoutineError> {
    fn into_rexx(self) -> Answer {
        self?.into_rexx()
    }
}

/// A named routine callable without an embedded interpreter. A native
/// package uses the same adapter for signature-independent calls.
pub trait Routine {
    const NAME: &'static std::ffi::CStr;
    fn call(arguments: Arguments<'_>) -> Answer;
}

/// An adapter stored in a package's routine table.
pub type Call = fn(Arguments<'_>) -> Answer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_declared_positions_and_keep_omissions() {
        let mut positions = Vec::new();
        let mut read = |position, _| {
            positions.push(position);
            Ok((position == 2).then_some(Scalar::Nil.into()))
        };
        let mut args = Arguments::new(2, &mut read);
        assert_eq!(args.take::<Option<String>>(), Ok(None));
        assert_eq!(args.all(), Ok(vec![Some(Scalar::Nil)]));
        assert_eq!(positions, [1, 2]);

        let mut empty = |_, _| panic!("read past the end");
        let mut args = Arguments::new(0, &mut empty);
        assert_eq!(args.take::<Option<Scalar>>(), Ok(None));
        assert_eq!(args.required(), Err(RoutineError::Missing(2)));
    }
}

//! Explicit, shallow copies of built-in collections. A leaf is always
//! a byte string or nil. No conversion invokes STRING on another object.

use super::{Answer, FromRexx, IntoRexx, RoutineError, Scalar};

/// A one-dimensional array. Slot zero is Rexx index 1. None is a hole,
/// even in the last slot. Some(Scalar::Nil) is an occupied slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Array(pub Vec<Option<Scalar>>);

/// Entries keep the original bytes of each case-sensitive index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory(pub Vec<(Vec<u8>, Scalar)>);

/// An explicit default (the stem's name for an unassigned stem) and
/// assigned tails. Returning the copy creates a fresh, anonymous stem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stem {
    pub default: Scalar,
    pub tails: Directory,
}

/// What the declared parameter requests. A scalar parameter never walks
/// a collection or calls a directory's methods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scalar,
    Array,
    Directory,
    Stem,
}

/// The owned value of one argument or result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Scalar(Scalar),
    Array(Array),
    Directory(Directory),
    Stem(Stem),
}

impl From<Scalar> for Value {
    fn from(value: Scalar) -> Self {
        Self::Scalar(value)
    }
}

macro_rules! collection {
    ($ty:ident) => {
        impl FromRexx for $ty {
            const KIND: Kind = Kind::$ty;

            fn from_rexx(value: Value, position: usize) -> Result<Self, RoutineError> {
                match value {
                    Value::$ty(value) => Ok(value),
                    _ => Err(RoutineError::ExpectedClass(position, stringify!($ty))),
                }
            }
        }

        impl IntoRexx for $ty {
            fn into_rexx(self) -> Answer {
                Ok(Some(Value::$ty(self)))
            }
        }
    };
}

collection!(Array);
collection!(Directory);
collection!(Stem);

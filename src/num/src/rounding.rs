//! `FLOOR`, `CEILING` and `ROUND`, and the wholeness test `MODULO` gates on.

use crate::Number;

/// Which neighbouring integer a value between two of them is taken to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Toward {
    Lower,
    Higher,
    Nearest,
}

impl Number {
    /// Implements `~FLOOR`: the largest integer not exceeding this value.
    pub fn floor(&self, digits: u64) -> String {
        self.to_integer(digits, Toward::Lower).trunc(digits, 0)
    }

    /// Implements `~CEILING`: the smallest integer not below this value.
    pub fn ceiling(&self, digits: u64) -> String {
        self.to_integer(digits, Toward::Higher).trunc(digits, 0)
    }

    /// Implements `~ROUND`: the nearest integer, halves away from zero.
    pub fn round(&self, digits: u64) -> String {
        self.to_integer(digits, Toward::Nearest).trunc(digits, 0)
    }

    /// Whether this value is a whole number at `digits` precision.
    pub fn is_integer(&self, digits: u64) -> bool {
        todo!()
    }

    /// This value rounded to `digits`, then taken to the neighbouring integer that
    /// `toward` names. Decimals may remain: the caller truncates them.
    fn to_integer(&self, digits: u64, toward: Toward) -> Number {
        todo!()
    }
}

//! The `**` operator.

use crate::{ArithError, Digits, Number};

impl Number {
    /// The value one.
    pub const fn one() -> Number {
        Number {
            negative: false,
            digits: Digits::single(1),
            exponent: 0,
        }
    }

    /// `self ** exponent` at `digits`: num.arithmetic.exponent,
    /// num.arithmetic.power, num.arithmetic.power.error, num.limits.power,
    /// num.limits.underflow.
    pub fn pow(&self, exponent: &Number, digits: u64) -> Result<Number, ArithError> {
        todo!()
    }
}

//! `FLOOR`, `CEILING` and `ROUND`, and the wholeness test `MODULO` gates on.

use correxxt_cast::CastFrom;

use crate::{Digits, Number, packed};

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
        self.to_integer(digits, Toward::Lower).trunc_whole(digits)
    }

    /// Implements `~CEILING`: the smallest integer not below this value.
    pub fn ceiling(&self, digits: u64) -> String {
        self.to_integer(digits, Toward::Higher).trunc_whole(digits)
    }

    /// Implements `~ROUND`: the nearest integer, halves away from zero.
    pub fn round(&self, digits: u64) -> String {
        self.to_integer(digits, Toward::Nearest).trunc_whole(digits)
    }

    /// Whether this value is a whole number at `digits` precision.
    pub fn is_integer(&self, digits: u64) -> bool {
        if self.exponent == 0 {
            return true;
        }
        let Some(point) = self.point() else {
            return false;
        };
        (1..=digits).contains(&u64::cast_from(point))
            && self.digits.iter().skip(point).all(|digit| *digit == 0)
    }

    /// How many digits stand before the point, the zeros that a positive exponent
    /// stands for among them; `None` where the first digit stands below the point's
    /// first place.
    fn point(&self) -> Option<usize> {
        let whole = i64::from(self.exponent) + crate::signed_len(self.digits.len());
        usize::try_from(whole).ok()
    }

    /// This value rounded to `digits`, then taken to the neighbouring integer that
    /// `toward` names. Decimals may remain: the caller truncates them.
    fn to_integer(&self, digits: u64, toward: Toward) -> Number {
        let rounded = self.round_to(digits).into_owned();
        if rounded.exponent >= 0 {
            return rounded;
        }
        // Cutting the decimals moves the value toward zero, so all that is left to
        // decide is whether the magnitude steps up to the next integer.
        let point = rounded.point();
        let fraction = &rounded.digits[point.unwrap_or(0)..];
        let away = match toward {
            Toward::Nearest => point.is_some() && fraction[0] >= 5,
            Toward::Lower => rounded.negative && fraction.iter().any(|digit| *digit != 0),
            Toward::Higher => !rounded.negative && fraction.iter().any(|digit| *digit != 0),
        };
        if !away {
            return rounded;
        }
        let mut whole = Digits::from_slice(&rounded.digits[..point.unwrap_or(0)]);
        if packed::increment(&mut whole) {
            // Every digit was a nine, or there was none.
            whole.insert_front(1);
        }
        Number {
            negative: rounded.negative,
            digits: whole,
            exponent: 0,
        }
    }
}

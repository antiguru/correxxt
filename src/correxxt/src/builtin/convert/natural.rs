//! Natural numbers of any size, for the conversions between decimal digits and
//! hexadecimal digits or characters.

use correxxt_cast::{CastFrom, CastTruncate};

use crate::error::{Failure, Raised};

/// The digits of a hexadecimal number or the characters of a string, as the
/// digits of a number whose base is a power of two.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Unit {
    /// A hexadecimal digit, 4 bits.
    Digit,
    /// A character, 8 bits.
    Character,
}

impl Unit {
    /// The bits of one unit.
    fn bits(self) -> usize {
        match self {
            Unit::Digit => 4,
            Unit::Character => 8,
        }
    }

    /// The units that one word holds.
    fn per_word(self) -> usize {
        WORD_BITS / self.bits()
    }

    /// The unit whose bits are all set.
    pub(super) fn highest(self) -> u8 {
        match self {
            Unit::Digit => 0x0f,
            Unit::Character => 0xff,
        }
    }

    /// Whether the leftmost bit of the unit `value` is set.
    pub(super) fn is_high(self, value: u8) -> bool {
        value > self.highest() / 2
    }
}

/// The bits of a word.
const WORD_BITS: usize = 32;

/// The decimal digits that are read or written at a time. A word holds them,
/// and a word times [`GROUP_BASE`] plus a word fits in 64 bits.
const GROUP_DIGITS: usize = 9;

/// 10 to the power of [`GROUP_DIGITS`].
const GROUP_BASE: u64 = 1_000_000_000;

/// A natural number in base 2 to the power of 32, the least significant word first.
/// The most significant words may be 0.
#[derive(Debug)]
pub(super) struct Natural {
    words: Vec<u32>,
}

/// An empty list with room for `length` words, or 5.0.
fn word_list(length: usize) -> Result<Vec<u32>, Failure> {
    let mut words = Vec::new();
    words
        .try_reserve_exact(length)
        .map_err(|_| Failure::from(Raised::system_resources()))?;
    Ok(words)
}

/// Multiplies the number `words` by `factor` and adds `addend`. The words are in
/// the base 2 to the power of 32, the least significant first.
fn multiply_add(words: &mut Vec<u32>, factor: u64, addend: u64) {
    let mut carry = addend;
    for word in words.iter_mut() {
        carry += u64::from(*word) * factor;
        *word = u32::cast_truncate(carry);
        carry >>= WORD_BITS;
    }
    if carry > 0 {
        words.push(u32::cast_truncate(carry));
    }
}

impl Natural {
    /// The number whose digits are `units`, the least significant first, of which
    /// there are `count` or fewer.
    pub(super) fn from_units(
        units: impl Iterator<Item = u8>,
        count: usize,
        unit: Unit,
    ) -> Result<Natural, Failure> {
        let mut words = word_list(count.div_ceil(unit.per_word()))?;
        let mut word = 0;
        let mut filled = 0;
        for value in units {
            word |= u32::from(value) << filled;
            filled += unit.bits();
            if filled == WORD_BITS {
                words.push(word);
                word = 0;
                filled = 0;
            }
        }
        if filled > 0 {
            words.push(word);
        }
        Ok(Natural { words })
    }

    /// The number whose `count` decimal digits are `digits`, the most significant
    /// first, by Horner's rule on groups of [`GROUP_DIGITS`].
    pub(super) fn from_decimal(
        mut digits: impl Iterator<Item = u8>,
        count: usize,
    ) -> Result<Natural, Failure> {
        // A group takes less than a word. The groups after the first are full.
        let mut words = word_list(count.div_ceil(GROUP_DIGITS))?;
        let mut left = count;
        while left > 0 {
            let size = (left - 1) % GROUP_DIGITS + 1;
            let group = digits
                .by_ref()
                .take(size)
                .fold(0, |group, digit| group * 10 + u64::from(digit));
            multiply_add(&mut words, GROUP_BASE, group);
            left -= size;
        }
        Ok(Natural { words })
    }

    /// The units that the words have room for. The ones after them are 0.
    pub(super) fn capacity(&self, unit: Unit) -> usize {
        self.words.len() * unit.per_word()
    }

    /// The unit that has `after` units on its right.
    pub(super) fn unit(&self, after: usize, unit: Unit) -> u8 {
        let word = self.words.get(after / unit.per_word()).copied();
        let shifted = word.unwrap_or(0) >> (after % unit.per_word() * unit.bits());
        u8::cast_truncate(shifted) & unit.highest()
    }

    /// The units that the number takes without a 0 on the left: none for 0.
    pub(super) fn unit_count(&self, unit: Unit) -> usize {
        (0..self.capacity(unit))
            .rev()
            .find(|after| self.unit(*after, unit) != 0)
            .map_or(0, |after| after + 1)
    }

    /// Turns a number above 0 into its two's complement in as many bits as the
    /// words have.
    pub(super) fn complement(&mut self) {
        let mut carry = true;
        for word in &mut self.words {
            (*word, carry) = (!*word).overflowing_add(u32::from(carry));
        }
    }

    /// Drops all but the `count` units on the right.
    pub(super) fn truncate(&mut self, count: usize, unit: Unit) {
        let whole = count / unit.per_word();
        let rest = count % unit.per_word() * unit.bits();
        if let Some(word) = self.words.get_mut(whole) {
            *word &= (1 << rest) - 1;
            self.words.truncate(whole + 1);
        }
    }

    /// Whether the number surely has more than `digits` decimal digits, from its
    /// length alone. It may have more where this says no.
    fn is_longer_than(&self, digits: u64) -> bool {
        let Some(top) = self.words.iter().rposition(|word| *word != 0) else {
            return false;
        };
        // The number is at least 2 to the power of `power`, and 0.30102 is below
        // the logarithm of 2 to the base 10.
        let power = u128::cast_from(top) * 32 + u128::from(self.words[top].ilog2());
        power * 30_102 >= u128::from(digits) * 100_000
    }

    /// Appends the decimal digits of the number to `out`, at least one, or answers
    /// `false` where there are more than `digits` of them.
    pub(super) fn write_decimal(&self, digits: u64, out: &mut Vec<u8>) -> Result<bool, Failure> {
        if self.is_longer_than(digits) {
            return Ok(false);
        }
        // Horner's rule in the base `GROUP_BASE`. A word takes at most 32/29 of a
        // group, since 2 to the power of 29 is below the base.
        let mut groups = word_list(self.words.len() + self.words.len() / 8 + 1)?;
        for word in self.words.iter().rev() {
            let mut carry = u64::from(*word);
            for group in &mut groups {
                carry += u64::from(*group) << WORD_BITS;
                *group = u32::cast_truncate(carry % GROUP_BASE);
                carry /= GROUP_BASE;
            }
            while carry > 0 {
                groups.push(u32::cast_truncate(carry % GROUP_BASE));
                carry /= GROUP_BASE;
            }
        }
        let first = groups.last().copied().unwrap_or(0);
        let first_digits = first
            .checked_ilog10()
            .map_or(1, |log| usize::cast_from(log) + 1);
        let count = groups.len().saturating_sub(1) * GROUP_DIGITS + first_digits;
        if u64::cast_from(count) > digits {
            return Ok(false);
        }
        out.try_reserve(count)
            .map_err(|_| Failure::from(Raised::system_resources()))?;
        push_group(out, first, first_digits);
        for group in groups.iter().rev().skip(1) {
            push_group(out, *group, GROUP_DIGITS);
        }
        Ok(true)
    }
}

/// Appends the last `count` decimal digits of `group`, at most [`GROUP_DIGITS`].
fn push_group(out: &mut Vec<u8>, group: u32, count: usize) {
    let mut written = [b'0'; GROUP_DIGITS];
    let mut rest = group;
    for digit in written.iter_mut().rev() {
        *digit += u8::cast_truncate(rest % 10);
        rest /= 10;
    }
    out.extend_from_slice(&written[GROUP_DIGITS - count..]);
}

#[cfg(test)]
mod tests;

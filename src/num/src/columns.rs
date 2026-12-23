//! Long division of whole numbers in base-10^9 limbs, by a divisor of two limbs or
//! more.
//!
//! What is left of the numerator is held in *columns*, one for each limb: signed
//! numbers that make up its value, each at its place. A column need not be a limb,
//! so a multiple of the divisor is taken away with one multiplication and one
//! subtraction a column, and what a column holds too much is carried only every
//! [`ROWS`] rows.
//!
//! A limb of the quotient is estimated from the first columns, and the estimate can
//! be off by one in either direction. That leaves a value a little below zero or not
//! below the divisor, for which the next limb makes up, and which is corrected once
//! at the end.

use correxxt_cast::CastTruncate;

use crate::limbs::LIMB_BASE;

/// The base at a column's width.
const BASE: i64 = correxxt_cast::i64_from_u32(LIMB_BASE);

/// How many products are taken from a column before it is carried. Each is little
/// above `10^18`, and an `i64` has no room for ten of them.
const ROWS: usize = 8;

/// Up to this many columns a division works on the stack.
const STACK_COLUMNS: usize = 64;

/// Up to this many columns it is not worth clearing [`STACK_COLUMNS`].
const FEW_COLUMNS: usize = 16;

/// From this many limbs of the divisor on, rows are taken two at a time.
const LONG_ROW: usize = 4;

/// The binary places of [`reciprocal`].
const PLACES: u32 = 91;

/// `n / d`: `quotient`, which has as many limbs as `n` has more than `d`, takes the
/// quotient, and `n` keeps the remainder. Limbs are least significant first. The
/// first limb of `d`, which has two or more, is at least half the base, and the first
/// `d.len()` limbs of `n` spell less than `d`.
pub(crate) fn divide(quotient: &mut [u32], n: &mut [u32], d: &[u32]) {
    if n.len() <= FEW_COLUMNS {
        divide_columns(&mut [0; FEW_COLUMNS][..n.len()], quotient, n, d);
    } else if n.len() <= STACK_COLUMNS {
        divide_columns(&mut [0; STACK_COLUMNS][..n.len()], quotient, n, d);
    } else {
        divide_columns(&mut vec![0; n.len()], quotient, n, d);
    }
}

/// [`divide`] with room for as many columns as `n` has limbs.
fn divide_columns(columns: &mut [i64], quotient: &mut [u32], n: &mut [u32], d: &[u32]) {
    let length = d.len();
    for (column, limb) in columns.iter_mut().zip(&*n) {
        *column = i64::from(*limb);
    }
    let inverse = reciprocal(d[length - 1], d[length - 2]);
    // The value of the columns above the ones that the divisor stands under, as units
    // of the lowest of them. It is small, though two columns that make it up may be
    // large and nearly cancel: hence the wrapping operations.
    let mut above = columns[columns.len() - 1];
    let mut rows = 0;
    let mut at = quotient.len();
    while at > 0 {
        let carried = rows == ROWS;
        if carried {
            rows = 0;
        }
        if length >= LONG_ROW && at > 1 {
            // Two rows at once: the second estimate needs only the first columns of
            // what the first one leaves.
            at -= 2;
            let window = &mut columns[at..=at + length];
            if carried {
                above += carry(window);
            }
            let first = estimate(above, window[length], window[length - 1], inverse);
            let left =
                |back: usize| window[length - back] - first * i64::from(d[length - 1 - back]);
            let second = estimate(below(above, left(0)), left(1), left(2), inverse);
            take_two(window, d, first, second);
            put(&mut quotient[at + 1..], first);
            put(&mut quotient[at..], second);
            above = below(below(above, window[length]), window[length - 1]);
            rows += 2;
        } else {
            at -= 1;
            let window = &mut columns[at..at + length];
            if carried {
                above += carry(window);
            }
            let limb = estimate(above, window[length - 1], window[length - 2], inverse);
            // Zeros end a quotient that comes out even.
            if limb != 0 {
                take(window, d, limb);
                put(&mut quotient[at..], limb);
            }
            above = below(above, window[length - 1]);
            rows += 1;
        }
    }

    let rest = &mut columns[..length];
    rest[length - 1] = above;
    settle(rest);
    if rest[length - 1] < 0 {
        for (column, digit) in rest.iter_mut().zip(d) {
            *column += i64::from(*digit);
        }
        settle(rest);
        step(quotient, false);
    } else if !is_below(rest, d) {
        for (column, digit) in rest.iter_mut().zip(d) {
            *column -= i64::from(*digit);
        }
        settle(rest);
        step(quotient, true);
    }
    n[length..].fill(0);
    for (limb, column) in n.iter_mut().zip(rest) {
        *limb = u32::try_from(*column).expect("a settled column of the remainder");
    }
}

/// `2^PLACES` divided by the first two limbs of the divisor, `top` and `next`, taken
/// as a number of units of `top`.
fn reciprocal(top: u32, next: u32) -> i64 {
    let divisor = u128::from(top) * u128::from(LIMB_BASE) + u128::from(next);
    let inverse = (1u128 << PLACES) * u128::from(LIMB_BASE) / divisor;
    i64::try_from(inverse).expect("the first limb is at least half the base")
}

/// `above`, a number of units of one column, and `column` below it, as units of the
/// latter.
#[inline(always)]
fn below(above: i64, column: i64) -> i64 {
    above.wrapping_mul(BASE).wrapping_add(column)
}

/// The quotient limb that takes the divisor from under `above`, `top` and `next`, the
/// first columns of what is left. It is off by one at most.
#[inline(always)]
fn estimate(above: i64, top: i64, next: i64, inverse: i64) -> i64 {
    // What the columns further down hold is some units of `top`, of which the divisor
    // has half a base or more.
    let head = below(above, top).wrapping_add(next.div_euclid(BASE));
    i64::cast_truncate((i128::from(head) * i128::from(inverse)) >> PLACES)
}

/// `columns -= d * estimate`, place by place.
#[inline(always)]
fn take(columns: &mut [i64], d: &[u32], estimate: i64) {
    if let Ok(limb) = u32::try_from(estimate) {
        for (column, digit) in columns.iter_mut().zip(d) {
            *column -= i64::from(limb) * i64::from(*digit);
        }
    } else {
        // A little below zero.
        for (column, digit) in columns.iter_mut().zip(d) {
            *column -= estimate * i64::from(*digit);
        }
    }
}

/// [`take`] of `second` and, one place higher, of `first`.
#[inline(always)]
fn take_two(columns: &mut [i64], d: &[u32], first: i64, second: i64) {
    if let (Ok(first), Ok(second)) = (u32::try_from(first), u32::try_from(second)) {
        take_two_limbs(columns, d, first, second);
    } else {
        take(&mut columns[1..], d, first);
        take(columns, d, second);
    }
}

/// [`take_two`] of estimates that are not negative.
// A function of its own, so that the compiler sees that all factors have 32 bits.
#[inline(never)]
fn take_two_limbs(columns: &mut [i64], d: &[u32], first: u32, second: u32) {
    let length = d.len();
    let (first, second) = (i64::from(first), i64::from(second));
    columns[0] -= second * i64::from(d[0]);
    columns[length] -= first * i64::from(d[length - 1]);
    for ((column, digit), higher) in columns[1..length].iter_mut().zip(&d[1..]).zip(d) {
        *column -= second * i64::from(*digit) + first * i64::from(*higher);
    }
}

/// Carries most of what each column holds to the one above it, and answers what the
/// last of them carries. A column keeps less than a tenth of a product.
fn carry(columns: &mut [i64]) -> i64 {
    // 17 bases are a little less than 2^34, so that no division is needed. No carry
    // waits for another.
    let mut carried = 0;
    for column in columns {
        let high = (*column >> 34) * 17;
        *column += carried - high * BASE;
        carried = high;
    }
    carried
}

/// Makes every column a limb but the last, which takes the rest and shows the sign.
fn settle(columns: &mut [i64]) {
    let mut owed = 0;
    if let Some((last, columns)) = columns.split_last_mut() {
        for column in columns {
            let value = *column + owed;
            owed = value.div_euclid(BASE);
            *column = value.rem_euclid(BASE);
        }
        *last += owed;
    }
}

/// Whether settled columns spell less than `d`, which is as long.
fn is_below(columns: &[i64], d: &[u32]) -> bool {
    let limbs = d.iter().rev().map(|digit| i64::from(*digit));
    columns.iter().rev().copied().cmp(limbs).is_lt()
}

/// Stores an estimate as the lowest limb of `quotient`, zero until now. What it is
/// below zero or above a limb goes to the limbs above.
#[inline(always)]
fn put(quotient: &mut [u32], estimate: i64) {
    let (slot, above) = quotient.split_first_mut().expect("a place for the limb");
    let limb = if estimate < 0 {
        step(above, false);
        estimate + BASE
    } else if estimate >= BASE {
        step(above, true);
        estimate - BASE
    } else {
        estimate
    };
    *slot = u32::try_from(limb).expect("an estimate is off by one at most");
}

/// Adds one to the number in `limbs`, or takes one from it. A first limb that passes
/// its end starts over: the limbs below make up for it.
#[cold]
fn step(limbs: &mut [u32], up: bool) {
    let (end, start) = if up {
        (LIMB_BASE - 1, 0)
    } else {
        (0, LIMB_BASE - 1)
    };
    for limb in limbs {
        if *limb != end {
            *limb = if up { *limb + 1 } else { *limb - 1 };
            return;
        }
        *limb = start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// xorshift64*, so a failure reproduces from the seed.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        /// A limb, mostly an extreme one: estimates go wrong next to those.
        fn limb(&mut self) -> u32 {
            match self.next() >> 61 {
                0 | 1 => 0,
                2 | 3 => LIMB_BASE - 1,
                4 => 1,
                _ => u32::try_from(self.next() % 1_000_000_000).expect("a limb"),
            }
        }
    }

    /// `quotient * d + rest`, a limb at a time.
    fn multiply_back(quotient: &[u32], d: &[u32], rest: &[u32]) -> Vec<u32> {
        let base = u64::from(LIMB_BASE);
        let mut out: Vec<u64> = vec![0; quotient.len() + d.len()];
        for (slot, limb) in out.iter_mut().zip(rest) {
            *slot = u64::from(*limb);
        }
        for (at, x) in quotient.iter().enumerate() {
            let mut carry = 0;
            for (slot, y) in out[at..].iter_mut().zip(d) {
                let sum = *slot + u64::from(*x) * u64::from(*y) + carry;
                *slot = sum % base;
                carry = sum / base;
            }
            for slot in &mut out[at + d.len()..] {
                let sum = *slot + carry;
                *slot = sum % base;
                carry = sum / base;
            }
            assert_eq!(carry, 0);
        }
        out.into_iter()
            .map(|limb| u32::try_from(limb).expect("a limb"))
            .collect()
    }

    /// Every quotient and remainder multiply back to the numerator, with limbs at the
    /// ends of their range and numerators next to a multiple of the divisor.
    #[test]
    fn a_quotient_and_its_remainder_multiply_back() {
        let mut rng = Rng(29);
        let mut corrected = 0;
        for round in 0..60_000 {
            let length = 2 + usize::try_from(rng.next() % 9).expect("small");
            let count = 1 + usize::try_from(rng.next() % 30).expect("small");
            let mut d: Vec<u32> = (0..length).map(|_| rng.limb()).collect();
            d[length - 1] = d[length - 1].max(LIMB_BASE / 2);
            let mut n = if round % 2 == 0 {
                let mut n: Vec<u32> = (0..count + length).map(|_| rng.limb()).collect();
                while n[count..].iter().rev().cmp(d.iter().rev()).is_ge() {
                    n[count + length - 1] /= 2;
                }
                n
            } else {
                let quotient: Vec<u32> = (0..count).map(|_| rng.limb()).collect();
                let mut rest = d.clone();
                step(&mut rest, false);
                if round % 4 == 1 {
                    rest.fill(0);
                }
                multiply_back(&quotient, &d, &rest)
            };
            let numerator = n.clone();
            let mut quotient = vec![0; count];
            divide(&mut quotient, &mut n, &d);
            assert!(n[length..].iter().all(|limb| *limb == 0));
            let rest = &n[..length];
            assert!(rest.iter().rev().cmp(d.iter().rev()).is_lt());
            assert_eq!(multiply_back(&quotient, &d, rest), numerator);
            corrected += usize::from(rest.iter().all(|limb| *limb == 0));
        }
        assert!(corrected > 10_000);
    }
}

//! Runs of decimal digits worked eight or sixteen at a time, one digit to a
//! byte of a machine word.
//!
//! A *packed* word holds its digits as a [`Digits`](crate::Digits) buffer
//! read big-endian does: the last digit in the lowest byte, each byte 0..=9,
//! zero bytes above the first digit. Comparing two packed words as integers
//! compares the digit strings, and shifting one by a byte moves the point.
//!
//! Addition works on every byte at once. With 246 added to each byte of one
//! operand, a byte whose digits sum to ten or more passes 255 and carries
//! into the next byte by itself, and leaves its digit; one that does not
//! carry is left at 246 or above and has the 246 taken back. Subtraction
//! borrows the same way without the preparation, and a byte that borrowed
//! stands 246 too high. This is how decimals packed two to a byte are added with
//! a bias of 6 for each half byte, carried over to whole bytes.

use correxxt_cast::{CastFrom, CastTruncate};

/// How many digits a packed `u128` holds.
pub(crate) const PACKED_DIGITS: usize = 16;

/// How many digits a packed `u64` holds.
const LANE_DIGITS: usize = 8;

/// `10^8`, the number of values that eight digits spell.
const LANE_RANGE: u64 = 100_000_000;

const WIDE_BIAS: u128 = 0xF6F6_F6F6_F6F6_F6F6_F6F6_F6F6_F6F6_F6F6;
const WIDE_LOW: u128 = 0x0F0F_0F0F_0F0F_0F0F_0F0F_0F0F_0F0F_0F0F;
const WIDE_HIGH: u128 = 0x8080_8080_8080_8080_8080_8080_8080_8080;
const LANE_BIAS: u64 = 0xF6F6_F6F6_F6F6_F6F6;
const LANE_LOW: u64 = 0x0F0F_0F0F_0F0F_0F0F;
const LANE_HIGH: u64 = 0x8080_8080_8080_8080;

/// Takes 246 from every byte that is 246 or more; the others are digits.
/// Such a byte's low half is the digit plus six.
#[inline(always)]
fn settle_wide(raw: u128) -> u128 {
    let high = raw & WIDE_HIGH;
    (raw & WIDE_LOW) - ((high >> 5) | (high >> 6))
}

/// [`settle_wide`] for eight bytes.
#[inline(always)]
fn settle_lane(raw: u64) -> u64 {
    let high = raw & LANE_HIGH;
    (raw & LANE_LOW) - ((high >> 5) | (high >> 6))
}

/// `a + b`, whose sum has at most sixteen digits.
#[inline(always)]
pub(crate) fn add(a: u128, b: u128) -> u128 {
    settle_wide((a + WIDE_BIAS).wrapping_add(b))
}

/// `a - b`, where `b` is not above `a`.
#[inline(always)]
pub(crate) fn sub(a: u128, b: u128) -> u128 {
    settle_wide(a - b)
}

/// How many digits `packed` has, 0 for zero.
#[inline(always)]
pub(crate) fn length(packed: u128) -> usize {
    PACKED_DIGITS - usize::cast_from(packed.leading_zeros()) / 8
}

/// How many zeros end `packed`, which is not zero.
#[inline(always)]
pub(crate) fn trailing_zeros(packed: u128) -> usize {
    usize::cast_from(packed.trailing_zeros()) / 8
}

/// `packed` with `count` zeros written after it; the digits still fit.
#[inline(always)]
pub(crate) fn shift_up(packed: u128, count: usize) -> u128 {
    packed << (8 * count)
}

/// `packed` without its last `count` digits, fewer than sixteen.
#[inline(always)]
pub(crate) fn shift_down(packed: u128, count: usize) -> u128 {
    packed >> (8 * count)
}

/// `packed` without its last `count` digits (1 to 15), raised by one where the
/// first digit dropped is five or more.
#[inline(always)]
pub(crate) fn round_off(packed: u128, count: usize) -> u128 {
    let tail = packed >> (8 * (count - 1));
    let kept = tail >> 8;
    if u8::cast_truncate(tail) >= 5 {
        add(kept, 1)
    } else {
        kept
    }
}

/// The number that eight packed digits spell.
#[inline(always)]
fn lane_value(packed: u64) -> u64 {
    // Neighbouring digits are joined to pairs, pairs to fours and fours to one
    // number, all lanes at once.
    const PAIRS: u64 = 0x00FF_00FF_00FF_00FF;
    const FOURS: u64 = 0x0000_FFFF_0000_FFFF;
    let pairs = ((packed >> 8) & PAIRS) * 10 + (packed & PAIRS);
    let fours = ((pairs >> 16) & FOURS) * 100 + (pairs & FOURS);
    (fours >> 32) * 10_000 + (fours & 0xFFFF_FFFF)
}

/// The eight packed digits of `value`, which is below `10^8`: the reverse of
/// [`lane_value`].
#[inline(always)]
fn lane_digits(value: u64) -> u64 {
    // Each division by a constant is a multiplication that is exact over the
    // lane's range: n / 100 = n * 5243 >> 19 for n below 10^4, and n / 10 =
    // n * 103 >> 10 for n below 100.
    let fours = ((value / 10_000) << 32) | (value % 10_000);
    let hundreds = ((fours * 5243) >> 19) & 0x0000_007F_0000_007F;
    let pairs = (hundreds << 16) | (fours - hundreds * 100);
    let tens = ((pairs * 103) >> 10) & 0x000F_000F_000F_000F;
    (tens << 8) | (pairs - tens * 10)
}

/// The number that `packed` spells.
#[inline(always)]
pub(crate) fn value(packed: u128) -> u64 {
    let low = lane_value(u64::cast_truncate(packed));
    let high = u64::cast_truncate(packed >> 64);
    if high == 0 {
        low
    } else {
        lane_value(high) * LANE_RANGE + low
    }
}

/// The packed digits of `value`, which is below `10^16`.
#[inline(always)]
pub(crate) fn from_value(value: u64) -> u128 {
    if value < LANE_RANGE {
        u128::from(lane_digits(value))
    } else {
        let high = lane_digits(value / LANE_RANGE);
        (u128::from(high) << 64) | u128::from(lane_digits(value % LANE_RANGE))
    }
}

/// The number that `digits`, at most nineteen of them, spells.
#[inline]
pub(crate) fn word(digits: &[u8]) -> u64 {
    let chunks = digits.rchunks_exact(LANE_DIGITS);
    let head = chunks
        .remainder()
        .iter()
        .fold(0u64, |acc, digit| acc * 10 + u64::from(*digit));
    chunks.rev().fold(head, |acc, chunk| {
        acc * LANE_RANGE + lane_value(load(chunk))
    })
}

/// Writes `value` into the whole of `out`, zeros in front.
#[inline]
pub(crate) fn write_word(mut value: u64, out: &mut [u8]) {
    let mut chunks = out.rchunks_exact_mut(LANE_DIGITS);
    for chunk in &mut chunks {
        store(chunk, lane_digits(value % LANE_RANGE));
        value /= LANE_RANGE;
    }
    for slot in chunks.into_remainder().iter_mut().rev() {
        *slot = u8::cast_truncate(value % 10);
        value /= 10;
    }
}

/// The number that nine digits spell.
#[inline(always)]
pub(crate) fn nine(digits: [u8; 9]) -> u32 {
    let [first, rest @ ..] = digits;
    let low = u32::cast_truncate(lane_value(u64::from_be_bytes(rest)));
    u32::from(first) * 100_000_000 + low
}

/// The nine digits of `value`, zeros in front.
#[inline(always)]
pub(crate) fn nine_digits(value: u32) -> [u8; 9] {
    let mut digits = [0; 9];
    let value = u64::from(value);
    digits[0] = u8::cast_truncate(value / LANE_RANGE);
    digits[1..].copy_from_slice(&lane_digits(value % LANE_RANGE).to_be_bytes());
    digits
}

/// The eight digits of `chunk`, packed.
#[inline(always)]
fn load(chunk: &[u8]) -> u64 {
    u64::from_be_bytes(chunk.try_into().expect("eight digits"))
}

/// Writes eight packed digits into `chunk`.
#[inline(always)]
fn store(chunk: &mut [u8], packed: u64) {
    chunk.copy_from_slice(&packed.to_be_bytes());
}

/// Adds one to the number that `digits` spells and answers whether it carried
/// out of the first digit, which leaves every digit zero.
#[inline]
pub(crate) fn increment(digits: &mut [u8]) -> bool {
    for digit in digits.iter_mut().rev() {
        if *digit != 9 {
            *digit += 1;
            return false;
        }
        *digit = 0;
    }
    true
}

/// Takes one from the number that `digits` spells, which is not zero.
fn decrement(digits: &mut [u8]) {
    for digit in digits.iter_mut().rev() {
        if *digit != 0 {
            *digit -= 1;
            return;
        }
        *digit = 9;
    }
}

/// `acc += addend`, both ending at the same place and `acc` at least as long;
/// answers whether a carry left the first digit of `acc`.
pub(crate) fn add_into(acc: &mut [u8], addend: &[u8]) -> bool {
    let (head, tail) = acc.split_at_mut(acc.len() - addend.len());
    let mut carry = 0u64;
    let mut slots = tail.rchunks_exact_mut(LANE_DIGITS);
    let chunks = addend.rchunks_exact(LANE_DIGITS);
    let rest = chunks.remainder();
    for (slot, chunk) in (&mut slots).zip(chunks) {
        let (raw, over) = (load(slot) + LANE_BIAS).overflowing_add(load(chunk) + carry);
        carry = u64::from(over);
        store(slot, settle_lane(raw));
    }
    let mut carry = u8::from(carry != 0);
    for (slot, digit) in slots.into_remainder().iter_mut().zip(rest).rev() {
        let sum = *slot + digit + carry;
        carry = u8::from(sum >= 10);
        *slot = sum - 10 * carry;
    }
    carry != 0 && increment(head)
}

/// `acc -= taken`, both ending at the same place, `acc` at least as long and
/// not the lesser.
pub(crate) fn sub_from(acc: &mut [u8], taken: &[u8]) {
    let (head, tail) = acc.split_at_mut(acc.len() - taken.len());
    let mut borrow = 0u64;
    let mut slots = tail.rchunks_exact_mut(LANE_DIGITS);
    let chunks = taken.rchunks_exact(LANE_DIGITS);
    let rest = chunks.remainder();
    for (slot, chunk) in (&mut slots).zip(chunks) {
        // Eight digits plus a borrow stay far below the word's range.
        let (raw, under) = load(slot).overflowing_sub(load(chunk) + borrow);
        borrow = u64::from(under);
        store(slot, settle_lane(raw));
    }
    let mut borrow = u8::from(borrow != 0);
    for (slot, digit) in slots.into_remainder().iter_mut().zip(rest).rev() {
        let taken = digit + borrow;
        borrow = u8::from(*slot < taken);
        *slot = *slot + 10 * borrow - taken;
    }
    if borrow != 0 {
        decrement(head);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_spells_every_part_it_is_joined_from() {
        for low in 0..10_000 {
            for value in [low, low * 10_000, low * 10_000 + 9_999 - low] {
                let packed = lane_digits(value);
                assert_eq!(
                    packed.to_be_bytes().map(|d| char::from(b'0' + d)),
                    <[char; 8]>::try_from(format!("{value:08}").chars().collect::<Vec<_>>())
                        .expect("eight digits")
                );
                assert_eq!(lane_value(packed), value);
            }
        }
    }

    #[test]
    fn a_packed_sum_and_difference_are_those_of_the_numbers() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let edges = [
            0,
            1,
            9,
            10,
            99_999_999,
            100_000_000,
            999_999_999_999_999,
            1_000_000_000_000_000,
            4_999_999_999_999_999,
        ];
        let pick = |raw: u64| match raw % 12 {
            n @ 0..9 => edges[usize::try_from(n).expect("an index")],
            _ => (raw >> 8) % 5_000_000_000_000_000,
        };
        for _ in 0..200_000 {
            let (a, b) = (pick(next()), pick(next()));
            let (a, b) = (a.max(b), a.min(b));
            assert_eq!(value(add(from_value(a), from_value(b))), a + b);
            assert_eq!(value(sub(from_value(a), from_value(b))), a - b);
            let (mut sum, mut difference) = ([0u8; 16], [0u8; 16]);
            let mut addend = [0u8; 16];
            write_word(a, &mut sum);
            write_word(a, &mut difference);
            write_word(b, &mut addend);
            // The addend without its leading zeros, so that every length and
            // every ripple past it is met.
            let lead = addend.iter().take_while(|d| **d == 0).count();
            assert!(!add_into(&mut sum, &addend[lead..]));
            sub_from(&mut difference, &addend[lead..]);
            assert_eq!(word(&sum), a + b);
            assert_eq!(word(&difference), a - b);
            for count in 1..16 {
                let unit = 10u64.pow(u32::try_from(count).expect("small"));
                assert_eq!(
                    value(round_off(from_value(a), count)),
                    (a + unit / 2) / unit
                );
            }
        }
    }

    #[test]
    fn a_carry_out_of_the_first_digit_is_answered() {
        let mut nines = [9u8; 19];
        assert!(add_into(&mut nines, &[1]));
        assert_eq!(nines, [0u8; 19]);
        let mut nines = [9u8; 19];
        assert!(add_into(&mut nines, &[9u8; 19]));
        assert_eq!(nines[18], 8);
        assert!(nines[..18].iter().all(|d| *d == 9));
    }
}

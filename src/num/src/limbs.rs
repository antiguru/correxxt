//! Whole-number kernels over base-10^9 limbs, for operands long enough that
//! working one decimal digit at a time dominates.
//!
//! A limb vector is least significant first, each limb below [`BASE`]. Only
//! exact integer results leave this module: the decimal digit vectors go in
//! and come out unchanged in meaning, so rounding, exponents and the stopping
//! rules stay with the digit-level callers.

use correxxt_cast::{CastFrom, CastTruncate};

use crate::{Digits, columns, packed, round_digits};

/// Nine decimal digits per limb: the product of two limbs plus two more
/// limbs stays inside a `u64`.
const BASE: u64 = correxxt_cast::u64_from_u32(LIMB_BASE);
/// [`BASE`] at a limb's own width.
pub(crate) const LIMB_BASE: u32 = 1_000_000_000;
const LIMB_DIGITS: usize = 9;

/// `value`, which is below [`BASE`], as a limb.
fn to_limb(value: u64) -> u32 {
    u32::try_from(value).expect("a limb is below BASE")
}

/// Below this many limbs in the shorter operand, Karatsuba's extra additions
/// cost more than the multiplications it saves.
const KARATSUBA_LIMBS: usize = 48;

/// Up to this many limbs an operation works on the stack: two operands and a
/// result of some hundred digits each.
const STACK_LIMBS: usize = 64;

/// From this many limbs of the numerator on, a division in [`columns`] is worth its
/// start and its end.
const COLUMNS: usize = 12;

/// Runs `work` on `length` zero limbs, on the stack where they are few.
#[inline(always)]
fn with_limbs<T>(length: usize, work: impl FnOnce(&mut [u32]) -> T) -> T {
    if length <= STACK_LIMBS {
        work(&mut [0; STACK_LIMBS][..length])
    } else {
        work(&mut vec![0; length])
    }
}

/// How many limbs `digits` digits take.
fn limbs_for(digits: usize) -> usize {
    digits.div_ceil(LIMB_DIGITS)
}

/// The digits of `chunk`, at most nine, as a limb.
#[inline(always)]
fn limb_of(chunk: &[u8]) -> u32 {
    CastTruncate::cast_truncate(packed::word(chunk))
}

/// Fills `out`, zeroed and [`limbs_for`] the digits long, with the limbs of the
/// whole number spelt by `digits` (most significant first) followed by `zeros`
/// zero digits.
fn fill(out: &mut [u32], digits: &[u8], zeros: usize) {
    let out = &mut out[zeros / LIMB_DIGITS..];
    let partial = zeros % LIMB_DIGITS;
    // The zeros that end inside a limb share it with the last digits.
    let (digits, out) = if partial == 0 {
        (digits, out)
    } else {
        let (head, tail) = digits.split_at(digits.len().saturating_sub(LIMB_DIGITS - partial));
        let scale = 10u32.pow(u32::try_from(partial).expect("below LIMB_DIGITS"));
        out[0] = limb_of(tail) * scale;
        (head, &mut out[1..])
    };
    let (head, chunks) = digits.as_rchunks::<LIMB_DIGITS>();
    for (slot, chunk) in out.iter_mut().zip(chunks.iter().rev()) {
        *slot = packed::nine(*chunk);
    }
    if !head.is_empty() {
        out[chunks.len()] = limb_of(head);
    }
}

/// The limbs of the whole number spelt by `digits` (most significant first)
/// followed by `zeros` zero digits.
#[cfg(test)]
fn from_digits(digits: &[u8], zeros: usize) -> Vec<u32> {
    let mut limbs = vec![0; limbs_for(digits.len() + zeros)];
    fill(&mut limbs, digits, zeros);
    trim(&mut limbs);
    limbs
}

/// Writes every digit of `limbs`, nine to a limb, most significant first, into
/// `out`, which is that long.
fn spell(limbs: &[u32], out: &mut [u8]) {
    let (_, chunks) = out.as_rchunks_mut::<LIMB_DIGITS>();
    for (chunk, limb) in chunks.iter_mut().rev().zip(limbs) {
        *chunk = packed::nine_digits(*limb);
    }
}

/// The digits of `limbs`, most significant first and without leading zeros, for
/// `read` to look at; none where the number is zero.
fn with_digits<T>(limbs: &[u32], read: impl FnOnce(&[u8]) -> T) -> T {
    const STACK_DIGITS: usize = STACK_LIMBS / 2 * LIMB_DIGITS;
    let length = significant(limbs);
    let Some(lead) = limbs[..length].last() else {
        return read(&[]);
    };
    let zeros = LIMB_DIGITS - 1 - usize::cast_from(lead.ilog10());
    let mut short;
    let mut long;
    let text = if length * LIMB_DIGITS <= STACK_DIGITS {
        short = [0; STACK_DIGITS];
        &mut short[..length * LIMB_DIGITS]
    } else {
        long = vec![0; length * LIMB_DIGITS];
        &mut long[..]
    };
    spell(&limbs[..length], text);
    read(&text[zeros..])
}

/// How many of `limbs` there are up to the first that is not zero.
fn significant(limbs: &[u32]) -> usize {
    limbs
        .iter()
        .rposition(|limb| *limb != 0)
        .map_or(0, |at| at + 1)
}

/// The product of two digit strings without leading zeros, rounded half up to
/// `keep` digits, and how many places were dropped.
pub(crate) fn rounded_product(a: &[u8], b: &[u8], keep: usize) -> (Digits, usize) {
    let (left, right) = (limbs_for(a.len()), limbs_for(b.len()));
    with_limbs(2 * (left + right), |limbs| {
        let (out, operands) = limbs.split_at_mut(left + right);
        let (x, y) = operands.split_at_mut(left);
        fill(x, a, 0);
        fill(y, b, 0);
        mul_into(out, x, y);
        with_digits(out, |digits| round_to(digits, keep))
    })
}

/// `digits` rounded half up to at most `keep` of them, and how many places were
/// dropped.
pub(crate) fn round_to(digits: &[u8], keep: usize) -> (Digits, usize) {
    if digits.len() > keep {
        round_digits(digits, keep)
    } else {
        (Digits::from_slice(digits), 0)
    }
}

fn trim(limbs: &mut Vec<u32>) {
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
}

/// `a * b`, exact, with `a.len() + b.len()` limbs (possibly a leading zero).
#[cfg(test)]
fn mul(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; a.len() + b.len()];
    mul_into(&mut out, a, b);
    out
}

/// `out = a * b`, where `out` is zeroed and `a.len() + b.len()` limbs long.
fn mul_into(out: &mut [u32], a: &[u32], b: &[u32]) {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.len() < KARATSUBA_LIMBS {
        if out.len() <= SCHOOLBOOK_LIMBS {
            schoolbook(out, short, long);
            return;
        }
        // Slices of the longer operand, each product added in at its place.
        let mut scratch = [0u32; SCHOOLBOOK_LIMBS];
        for (index, chunk) in long.chunks(2 * KARATSUBA_LIMBS).enumerate() {
            let piece = &mut scratch[..short.len() + chunk.len()];
            piece.fill(0);
            mul_into(piece, short, chunk);
            add_into(&mut out[index * 2 * KARATSUBA_LIMBS..], piece);
        }
    } else if long.len() >= 2 * short.len() {
        // Lopsided: Karatsuba on short-sized slices of the longer operand.
        let mut scratch = vec![0u32; 2 * short.len()];
        for (index, chunk) in long.chunks(short.len()).enumerate() {
            let piece = &mut scratch[..short.len() + chunk.len()];
            piece.fill(0);
            mul_into(piece, short, chunk);
            add_into(&mut out[index * short.len()..], piece);
        }
    } else {
        karatsuba(out, a, b);
    }
}

/// How many products of two limbs a `u64` sums, with room for a carry.
const COLUMN_RUN: usize = 16;

/// The widest product [`schoolbook`] is given: a shorter operand of fewer than
/// [`KARATSUBA_LIMBS`] limbs, and slices of the longer one of twice as many.
const SCHOOLBOOK_LIMBS: usize = 3 * KARATSUBA_LIMBS;

/// `out = a * b`, where `out` is `a.len() + b.len()` limbs long, at most
/// [`SCHOOLBOOK_LIMBS`]. `a` is the shorter operand.
fn schoolbook(out: &mut [u32], a: &[u32], b: &[u32]) {
    // The products of two limbs that stand at one place are summed as they are, and
    // carried only every COLUMN_RUN rows, so that a row is one multiplication and
    // one addition a limb.

    /// Every column's sum down to a limb, the rest carried into the next.
    fn settle(columns: &mut [u64]) {
        let mut carry = 0;
        for column in columns {
            let sum = *column + carry;
            *column = sum % BASE;
            carry = sum / BASE;
        }
    }
    fn sum_rows(columns: &mut [u64], out: &mut [u32], a: &[u32], b: &[u32]) {
        for (run, rows) in a.chunks(COLUMN_RUN).enumerate() {
            for (row, x) in rows.iter().enumerate() {
                let x = u64::from(*x);
                for (column, y) in columns[run * COLUMN_RUN + row..].iter_mut().zip(b) {
                    *column += x * u64::from(*y);
                }
            }
            settle(columns);
        }
        for (slot, column) in out.iter_mut().zip(columns) {
            *slot = to_limb(*column);
        }
    }
    let length = out.len();
    if length <= COLUMN_RUN {
        sum_rows(&mut [0; COLUMN_RUN][..length], out, a, b);
    } else {
        sum_rows(&mut [0; SCHOOLBOOK_LIMBS][..length], out, a, b);
    }
}

/// Karatsuba on two operands of comparable length, split at half the
/// shorter one.
fn karatsuba(out: &mut [u32], a: &[u32], b: &[u32]) {
    let half = a.len().min(b.len()) / 2;
    let (a0, a1) = a.split_at(half);
    let (b0, b1) = b.split_at(half);

    // z0 = a0*b0 and z2 = a1*b1 land in their own places of `out`.
    let (low, high) = out.split_at_mut(2 * half);
    mul_into(low, a0, b0);
    mul_into(&mut high[..a1.len() + b1.len()], a1, b1);

    // z1 = (a0+a1)(b0+b1) - z0 - z2, added in at `half`.
    let sa = sum(a0, a1);
    let sb = sum(b0, b1);
    let mut z1 = vec![0u32; sa.len() + sb.len()];
    mul_into(&mut z1, &sa, &sb);
    sub_from(&mut z1, &out[..2 * half]);
    sub_from(&mut z1, &out[2 * half..2 * half + a1.len() + b1.len()]);
    add_into(&mut out[half..], &z1);
}

fn sum(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u32;
    for (i, &l) in long.iter().enumerate() {
        let mut t = l + short.get(i).copied().unwrap_or(0) + carry;
        carry = u32::from(t >= LIMB_BASE);
        if carry != 0 {
            t -= LIMB_BASE;
        }
        out.push(t);
    }
    if carry != 0 {
        out.push(carry);
    }
    out
}

/// `acc += addend`, the carry running on into `acc`'s higher limbs. The
/// caller guarantees the sum fits.
fn add_into(acc: &mut [u32], addend: &[u32]) {
    let mut carry = 0u32;
    let mut i = 0;
    while i < addend.len() || carry != 0 {
        let mut t = acc[i] + addend.get(i).copied().unwrap_or(0) + carry;
        carry = u32::from(t >= LIMB_BASE);
        if carry != 0 {
            t -= LIMB_BASE;
        }
        acc[i] = t;
        i += 1;
    }
}

/// `acc -= sub`, which the caller guarantees does not go negative; any limbs
/// of `sub` past `acc`'s length are zero.
fn sub_from(acc: &mut [u32], sub: &[u32]) {
    let mut borrow = 0u32;
    let mut i = 0;
    while i < sub.len() || borrow != 0 {
        let s = sub.get(i).copied().unwrap_or(0) + borrow;
        if i >= acc.len() {
            debug_assert_eq!(s, 0, "the difference is not negative");
            i += 1;
            continue;
        }
        if acc[i] >= s {
            acc[i] -= s;
            borrow = 0;
        } else {
            acc[i] = acc[i] + LIMB_BASE - s;
            borrow = 1;
        }
        i += 1;
    }
}

/// The integer division of `n` by `d`, digit strings without leading zeros with so
/// many zeros after each. `finish` is given the limbs of the quotient and those of
/// what is left, both possibly with leading zeros.
fn divide<T>(
    (n, n_zeros): (&[u8], usize),
    (d, d_zeros): (&[u8], usize),
    finish: impl FnOnce(&[u32], &mut [u32]) -> T,
) -> T {
    let short = limbs_for(d.len() + d_zeros);
    let long = limbs_for(n.len() + n_zeros).max(short) + 1;
    with_limbs(2 * long, |limbs| {
        let (rest, limbs) = limbs.split_at_mut(long);
        let (divisor, quotient) = limbs.split_at_mut(short);
        fill(rest, n, n_zeros);
        fill(divisor, d, d_zeros);
        let factor = normalize(divisor);
        scale(rest, factor);
        divide_in_place(quotient, rest, divisor);
        // What is left of the scaled numerator, scaled back.
        let rest = &mut rest[..short];
        let mut carry = 0u64;
        for limb in rest.iter_mut().rev() {
            let value = carry * BASE + u64::from(*limb);
            *limb = to_limb(value / factor);
            carry = value % factor;
        }
        debug_assert_eq!(carry, 0, "the scaled remainder divides by the scale");
        finish(quotient, rest)
    })
}

/// The digits of the integer part of `n / d`, none where it is zero, and whether
/// nothing is left. The operands are as [`divide`] takes them.
pub(crate) fn integer_quotient(n: (&[u8], usize), d: (&[u8], usize)) -> (Digits, bool) {
    divide(n, d, |quotient, rest| {
        (
            with_digits(quotient, Digits::from_slice),
            significant(rest) == 0,
        )
    })
}

/// What the integer division of `n` by `d` leaves, rounded half up to `keep` digits,
/// and how many places were dropped; no digits where nothing is left.
pub(crate) fn rounded_rest(n: (&[u8], usize), d: (&[u8], usize), keep: usize) -> (Digits, usize) {
    divide(n, d, |_, rest| {
        with_digits(rest, |digits| round_to(digits, keep))
    })
}

/// Scales `divisor` so that its first limb is at least half the base, as
/// [`divide_in_place`] needs it, and answers the factor: step D1 of Knuth's
/// algorithm D.
fn normalize(divisor: &mut [u32]) -> u64 {
    let top = *divisor.last().expect("a divisor");
    debug_assert_ne!(top, 0, "a trimmed divisor");
    let factor = BASE / (u64::from(top) + 1);
    let carry = scale(divisor, factor);
    debug_assert_eq!(carry, 0, "normalising never grows the divisor");
    factor
}

/// `limbs *= factor` for a factor below the base; answers what leaves the first
/// limb.
fn scale(limbs: &mut [u32], factor: u64) -> u64 {
    if factor == 1 {
        return 0;
    }
    let mut carry = 0u64;
    for limb in limbs {
        let value = u64::from(*limb) * factor + carry;
        *limb = to_limb(value % BASE);
        carry = value / BASE;
    }
    carry
}

/// Long division of `n` by the normalised `d`: `quotient`, which has as many limbs as
/// `n` has more than `d`, takes `n / d`, and `n` keeps the remainder. The first
/// `d.len()` limbs of `n` spell less than `d`.
fn divide_in_place(quotient: &mut [u32], n: &mut [u32], d: &[u32]) {
    let k = d.len();
    let top = u64::from(d[k - 1]);
    if k == 1 {
        let mut rest = u64::from(n[quotient.len()]);
        for (slot, limb) in quotient.iter_mut().zip(n.iter_mut()).rev() {
            let value = rest * BASE + u64::from(*limb);
            *slot = to_limb(value / top);
            rest = value % top;
        }
        n.fill(0);
        n[0] = to_limb(rest);
        return;
    }
    if n.len() >= COLUMNS {
        columns::divide(quotient, n, d);
        return;
    }
    // Knuth, volume 2, algorithm D.
    let next = u64::from(d[k - 2]);
    for (at, slot) in quotient.iter_mut().enumerate().rev() {
        let window = &mut n[at..=at + k];
        let head = u64::from(window[k]) * BASE + u64::from(window[k - 1]);
        if head == 0 {
            // The rest is at most a limb below the divisor's first one.
            continue;
        }
        let mut estimate = head / top;
        let mut rest = head % top;
        while estimate >= BASE || estimate * next > rest * BASE + u64::from(window[k - 2]) {
            estimate -= 1;
            rest += top;
            if rest >= BASE {
                break;
            }
        }
        // window -= estimate * d
        let mut carry = 0u64;
        for (limb, digit) in window.iter_mut().zip(d) {
            let taken = estimate * u64::from(*digit) + carry;
            carry = taken / BASE;
            let taken = to_limb(taken % BASE);
            let borrow = u32::from(*limb < taken);
            *limb = *limb + borrow * LIMB_BASE - taken;
            carry += u64::from(borrow);
        }
        if u64::from(window[k]) < carry {
            // The estimate was one too high: add the divisor back. Its carry
            // cancels the borrow that the first limb is short of.
            estimate -= 1;
            let mut carry = 0u32;
            for (limb, digit) in window.iter_mut().zip(d) {
                let sum = *limb + digit + carry;
                carry = u32::from(sum >= LIMB_BASE);
                *limb = sum - carry * LIMB_BASE;
            }
        }
        window[k] = 0;
        *slot = to_limb(estimate);
    }
}

/// How many quotient digits [`quotient_digits`] works out at first, at most: a
/// division that comes out even mostly does so before.
const FIRST_RUN: usize = 126;

/// The digits of `n / d`, digit strings without leading zeros: `want` of them or some
/// more, or all of them where the division comes out even before. `finish` is given
/// the digits, how many zeros after the numerator they used, and whether nothing is
/// left.
pub(crate) fn quotient_digits<T>(
    n: &[u8],
    d: &[u8],
    want: usize,
    finish: impl FnOnce(&[u8], usize, bool) -> T,
) -> T {
    let zeros = (want.min(FIRST_RUN) + d.len()).saturating_sub(n.len());
    let short = limbs_for(d.len());
    let long = limbs_for(n.len() + zeros).max(short) + 1;
    with_limbs(2 * long, |limbs| {
        let (rest, limbs) = limbs.split_at_mut(long);
        let (divisor, quotient) = limbs.split_at_mut(short);
        fill(rest, n, zeros);
        fill(divisor, d, 0);
        let factor = normalize(divisor);
        scale(rest, factor);
        divide_in_place(quotient, rest, divisor);
        let rest = &rest[..significant(rest)];
        with_digits(quotient, |digits| {
            if rest.is_empty() || digits.len() >= want {
                return finish(digits, zeros, rest.is_empty());
            }
            let (digits, more, exact) = carry_on(digits, rest, divisor, want);
            finish(&digits, zeros + more, exact)
        })
    })
}

/// Goes on with a division that gave `digits` and left `rest`, `divisor` being
/// normalised and `rest` scaled with it: the digits, how many zeros more they used
/// and whether nothing is left.
fn carry_on(digits: &[u8], rest: &[u32], divisor: &[u32], want: usize) -> (Vec<u8>, usize, bool) {
    // Each run is as long as all before it, so that a division that comes out even
    // does not cost what an endless one would.
    let mut digits = digits.to_vec();
    let mut rest = rest.to_vec();
    let mut zeros = 0;
    while !rest.is_empty() && digits.len() < want {
        let written = digits.len();
        let limbs = limbs_for((want - written).min(written));
        let mut numerator = vec![0; limbs];
        numerator.append(&mut rest);
        numerator.resize(limbs + divisor.len(), 0);
        let mut quotient = vec![0; limbs];
        divide_in_place(&mut quotient, &mut numerator, divisor);
        trim(&mut numerator);
        rest = numerator;
        digits.resize(written + limbs * LIMB_DIGITS, 0);
        spell(&quotient, &mut digits[written..]);
        zeros += limbs * LIMB_DIGITS;
    }
    (digits, zeros, rest.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_digits(limbs: &[u32]) -> Vec<u8> {
        with_digits(limbs, <[u8]>::to_vec)
    }

    /// xorshift64*, so a failure reproduces from the seed.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        /// A digit string with a non-zero lead, biased toward runs of 9s and
        /// 0s, which is where carries and borrows go wrong.
        fn digits(&mut self, len: usize) -> Vec<u8> {
            let style = self.below(4);
            (0..len)
                .map(|i| {
                    let d = match style {
                        0 => 9,
                        1 if i > 0 => 0,
                        2 if self.below(3) == 0 => 9,
                        _ => u8::try_from(self.below(10)).expect("a digit"),
                    };
                    if i == 0 && d == 0 { 1 } else { d }
                })
                .collect()
        }
    }

    /// Digit-by-digit reference product.
    fn reference_mul(a: &[u8], b: &[u8]) -> Vec<u8> {
        let mut out = vec![0u32; a.len() + b.len()];
        for (i, x) in a.iter().rev().enumerate() {
            for (j, y) in b.iter().rev().enumerate() {
                out[i + j] += u32::from(*x) * u32::from(*y);
            }
        }
        let mut carry = 0;
        for slot in out.iter_mut() {
            let v = *slot + carry;
            *slot = v % 10;
            carry = v / 10;
        }
        let mut digits: Vec<u8> = out
            .iter()
            .rev()
            .map(|d| u8::try_from(*d).expect("a digit"))
            .collect();
        let lead = digits.iter().take_while(|d| **d == 0).count();
        digits.drain(..lead.min(digits.len() - 1));
        digits
    }

    #[test]
    fn digits_round_trip_through_limbs() {
        let mut rng = Rng(7);
        for len in 1..60 {
            for zeros in [0, 1, 8, 9, 10, 17, 18, 19] {
                let digits = rng.digits(len);
                let limbs = from_digits(&digits, zeros);
                let mut expected = digits.clone();
                expected.extend(std::iter::repeat_n(0, zeros));
                assert_eq!(to_digits(&limbs), expected, "{digits:?} + {zeros} zeros");
            }
        }
        assert_eq!(to_digits(&from_digits(&[0], 0)), Vec::<u8>::new());
    }

    #[test]
    fn the_limb_product_is_the_digit_product() {
        let mut rng = Rng(11);
        // Lengths either side of the Karatsuba threshold, and lopsided pairs.
        let karatsuba_digits = KARATSUBA_LIMBS * LIMB_DIGITS;
        let lengths = [
            1,
            9,
            10,
            50,
            karatsuba_digits - 1,
            karatsuba_digits,
            karatsuba_digits + 9,
            2 * karatsuba_digits + 5,
            5 * karatsuba_digits + 3,
        ];
        for &la in &lengths {
            for &lb in &lengths {
                for _ in 0..3 {
                    let a = rng.digits(la);
                    let b = rng.digits(lb);
                    let product = mul(&from_digits(&a, 0), &from_digits(&b, 0));
                    assert_eq!(to_digits(&product), reference_mul(&a, &b), "{la} x {lb}");
                }
            }
        }
    }

    #[test]
    fn the_limb_quotient_multiplies_back_to_the_dividend() {
        let mut rng = Rng(13);
        for _ in 0..3000 {
            let ld = 1 + usize::try_from(rng.below(80)).expect("below 80");
            let lq = 1 + usize::try_from(rng.below(80)).expect("below 80");
            let d = from_digits(&rng.digits(ld), 0);
            let qq = from_digits(&rng.digits(lq), 0);
            // Zero, or a remainder with fewer digits than the divisor.
            let r = if ld == 1 || rng.below(3) == 0 {
                vec![]
            } else {
                let len = 1 + usize::try_from(rng.below(u64::cast_from(ld) - 1)).expect("below ld");
                from_digits(&rng.digits(len), 0)
            };
            let mut n = mul(&qq, &d);
            let mut padded = r.clone();
            padded.resize(n.len(), 0);
            add_into(&mut n, &padded);
            trim(&mut n);
            let (n, d) = (to_digits(&n), to_digits(&d));
            for (n_zeros, d_zeros) in [(0, 0), (7, 7), (9, 9), (21, 21)] {
                let (q, exact) = integer_quotient((&n, n_zeros), (&d, d_zeros));
                assert_eq!(*q, *to_digits(&qq));
                assert_eq!(exact, r.is_empty());
                let (rest, dropped) = rounded_rest((&n, n_zeros), (&d, d_zeros), usize::MAX);
                assert_eq!(dropped, 0);
                let mut expected = to_digits(&r);
                if r.is_empty() {
                    expected.clear();
                } else {
                    expected.resize(expected.len() + n_zeros, 0);
                }
                assert_eq!(*rest, *expected);
            }
        }
    }
}

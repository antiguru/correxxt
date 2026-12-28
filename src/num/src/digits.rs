//! A [`Number`](crate::Number)'s decimal digits, held inline while they are few.

use crate::packed::{self, PACKED_DIGITS};

/// How many decimal digits fit without a heap allocation.
pub(crate) const INLINE_DIGITS: usize = 30;

/// An inline arm's length, which is at most [`INLINE_DIGITS`].
#[inline(always)]
fn inline_len(len: usize) -> u8 {
    u8::try_from(len).expect("at most INLINE_DIGITS")
}

/// Below this many bytes an allocation is not tested before it is made.
const LARGE_ALLOCATION: usize = 1 << 20;

/// Whether the machine gives storage for `bytes` bytes.
pub(crate) fn can_reserve(bytes: usize) -> bool {
    if bytes <= LARGE_ALLOCATION {
        return true;
    }
    let mut storage = Vec::<u8>::new();
    let granted = storage.try_reserve_exact(bytes).is_ok();
    // Nothing reads the storage, and a reservation that nothing reads may be
    // removed as if it had succeeded.
    std::hint::black_box(&storage);
    granted
}

/// Most significant digit first, each value 0..=9 -- the same contract
/// [`Number::digits`](crate::Number::digits) always had, with the storage decided by length.
#[derive(Clone)]
pub(crate) enum Digits {
    Inline { len: u8, buf: [u8; INLINE_DIGITS] },
    Heap(Vec<u8>),
}

impl Digits {
    /// No digits at all -- a builder's starting point, never a `Number`'s
    /// stored state.
    pub(crate) const fn new() -> Self {
        Digits::Inline {
            len: 0,
            buf: [0; INLINE_DIGITS],
        }
    }

    /// A copy of `source`, inline when it fits.
    pub(crate) fn from_slice(source: &[u8]) -> Self {
        if source.len() <= INLINE_DIGITS {
            let mut buf = [0u8; INLINE_DIGITS];
            buf[..source.len()].copy_from_slice(source);
            Digits::Inline {
                len: inline_len(source.len()),
                buf,
            }
        } else {
            Digits::Heap(source.to_vec())
        }
    }

    /// `count` zero digits.
    pub(crate) fn zeros(count: usize) -> Self {
        if count <= INLINE_DIGITS {
            Digits::Inline {
                len: inline_len(count),
                buf: [0; INLINE_DIGITS],
            }
        } else {
            Digits::Heap(vec![0; count])
        }
    }

    /// [`zeros`](Self::zeros), or `None` where the machine has no room for them.
    pub(crate) fn try_zeros(count: usize) -> Option<Self> {
        if count <= INLINE_DIGITS {
            return Some(Digits::zeros(count));
        }
        // Reserving first can fail where the plain allocation would abort.
        if count > LARGE_ALLOCATION && !can_reserve(count) {
            return None;
        }
        Some(Digits::Heap(vec![0; count]))
    }

    /// One digit, which is every canonical zero and every single-digit
    /// mantissa.
    #[inline(always)]
    pub(crate) const fn single(digit: u8) -> Self {
        let mut buf = [0u8; INLINE_DIGITS];
        buf[0] = digit;
        Digits::Inline { len: 1, buf }
    }

    /// The bytes held outside the value itself: the heap buffer's capacity,
    /// or zero for digits held inline.
    #[inline(always)]
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Digits::Inline { .. } => 0,
            Digits::Heap(v) => v.capacity(),
        }
    }

    /// The first digit, which every stored [`Number`](crate::Number) has.
    #[inline(always)]
    pub(crate) fn first_digit(&self) -> u8 {
        match self {
            Digits::Inline { buf, .. } => buf[0],
            Digits::Heap(v) => v[0],
        }
    }

    /// The first `keep` digits as a [`packed`] word: `keep` is 1 to
    /// [`PACKED_DIGITS`] and at most the length.
    #[inline(always)]
    pub(crate) fn packed_head(&self, keep: usize) -> u128 {
        debug_assert!((1..=PACKED_DIGITS.min(self.len())).contains(&keep));
        let first = match self {
            Digits::Inline { buf, .. } => buf.first_chunk::<PACKED_DIGITS>(),
            Digits::Heap(v) => v.first_chunk::<PACKED_DIGITS>(),
        };
        match first {
            // The bytes past `keep` leave with the shift, whatever they are.
            Some(first) => u128::from_be_bytes(*first) >> (8 * (PACKED_DIGITS - keep)),
            // A short vector: only a test keeps so few digits on the heap.
            None => self[..keep]
                .iter()
                .fold(0, |acc, digit| (acc << 8) | u128::from(*digit)),
        }
    }

    /// The `length` digits (1 to [`PACKED_DIGITS`]) of a packed word.
    #[inline(always)]
    pub(crate) fn from_packed(packed: u128, length: usize) -> Self {
        debug_assert!((1..=PACKED_DIGITS).contains(&length));
        let mut buf = [0u8; INLINE_DIGITS];
        buf[..PACKED_DIGITS]
            .copy_from_slice(&(packed << (8 * (PACKED_DIGITS - length))).to_be_bytes());
        Digits::Inline {
            len: inline_len(length),
            buf,
        }
    }

    /// The `length` digits (1 to 19) of `value`.
    #[inline]
    pub(crate) fn from_word(value: u64, length: usize) -> Self {
        if length <= PACKED_DIGITS {
            return Digits::from_packed(packed::from_value(value), length);
        }
        let mut buf = [0u8; INLINE_DIGITS];
        packed::write_word(value, &mut buf[..length]);
        Digits::Inline {
            len: inline_len(length),
            buf,
        }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        match self {
            Digits::Inline { len, buf } => &buf[..usize::from(*len)],
            Digits::Heap(v) => v,
        }
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        match self {
            Digits::Inline { len, buf } => &mut buf[..usize::from(*len)],
            Digits::Heap(v) => v,
        }
    }

    /// Moves the live digits to the heap, reserving room for `extra` more.
    fn spill(&mut self, extra: usize) {
        if let Digits::Inline { len, buf } = self {
            let live = &buf[..usize::from(*len)];
            let mut v = Vec::with_capacity(live.len() + extra);
            v.extend_from_slice(live);
            *self = Digits::Heap(v);
        }
    }

    pub(crate) fn push(&mut self, digit: u8) {
        if let Digits::Inline { len, buf } = self
            && usize::from(*len) < INLINE_DIGITS
        {
            buf[usize::from(*len)] = digit;
            *len += 1;
            return;
        }
        self.spill(1);
        match self {
            Digits::Heap(v) => v.push(digit),
            // `spill` leaves every `Digits` on the heap, and the arm above
            // returned for every inline case with room.
            Digits::Inline { .. } => unreachable!("spill leaves the heap arm"),
        }
    }

    pub(crate) fn truncate(&mut self, keep: usize) {
        match self {
            Digits::Inline { len, .. } => {
                if keep < usize::from(*len) {
                    *len = inline_len(keep);
                }
            }
            Digits::Heap(v) => v.truncate(keep),
        }
    }

    /// Rounds to the first `keep` digits (at least one), half up on the first
    /// digit dropped, and answers how many places were dropped. A round-up that
    /// carries out of the first digit leaves a one and zeros at the same length,
    /// one place higher.
    pub(crate) fn round_off(&mut self, keep: usize) -> usize {
        let length = self.len();
        if length <= keep {
            return 0;
        }
        let up = self[keep] >= 5;
        self.truncate(keep);
        if up && packed::increment(self) {
            self[0] = 1;
            return length - keep + 1;
        }
        length - keep
    }

    /// Drops the zeros that end the digits, which are not all zero, and answers
    /// how many there were.
    pub(crate) fn strip_zeros(&mut self) -> usize {
        let zeros = self.iter().rev().take_while(|digit| **digit == 0).count();
        self.truncate(self.len() - zeros);
        zeros
    }

    /// Prepends `digit`.
    pub(crate) fn insert_front(&mut self, digit: u8) {
        if let Digits::Inline { len, buf } = self
            && usize::from(*len) < INLINE_DIGITS
        {
            buf.copy_within(..usize::from(*len), 1);
            buf[0] = digit;
            *len += 1;
            return;
        }
        self.spill(1);
        match self {
            Digits::Heap(v) => v.insert(0, digit),
            Digits::Inline { .. } => unreachable!("spill leaves the heap arm"),
        }
    }

    /// Drops `count` digits from the front.
    #[inline(always)]
    pub(crate) fn drop_front(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        match self {
            Digits::Inline { len, buf } => {
                let count = count.min(usize::from(*len));
                buf.copy_within(count..usize::from(*len), 0);
                *len -= inline_len(count);
            }
            Digits::Heap(v) => {
                v.drain(..count.min(v.len()));
            }
        }
    }
}

impl std::ops::Deref for Digits {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl std::ops::DerefMut for Digits {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.as_mut_slice()
    }
}

/// By value, never by storage: an inline `[1, 2]` and a heap `[1, 2]` are the
/// same digits, and `Number`'s own `PartialEq` -- which the crate's tests and
/// `correxxt` both use -- would otherwise answer on where the bytes live.
impl PartialEq for Digits {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl Eq for Digits {}

/// As the slice, for the same reason `PartialEq` is: `Number`'s derived
/// `Debug` reaches this, and which arm holds the digits is not part of the
/// value.
impl std::fmt::Debug for Digits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_slice(), f)
    }
}

/// So that `for d in &digits` reads the way it did when this was a `Vec`.
/// `Deref` alone does not reach `IntoIterator`, which is resolved on the
/// receiver's own type rather than through an auto-deref.
impl<'a> IntoIterator for &'a Digits {
    type Item = &'a u8;
    type IntoIter = std::slice::Iter<'a, u8>;

    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}

impl FromIterator<u8> for Digits {
    fn from_iter<I: IntoIterator<Item = u8>>(iter: I) -> Self {
        let mut out = Digits::new();
        for digit in iter {
            out.push(digit);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{Digits, INLINE_DIGITS};
    use crate::{CompareOp, DivOp, Form, Number};

    /// The same value with its digits forced onto the heap.
    fn heaped(n: &Number) -> Number {
        Number {
            negative: n.negative,
            digits: Digits::Heap(n.digits.as_slice().to_vec()),
            exponent: n.exponent,
        }
    }

    /// Values either side of the inline capacity, at several exponents.
    fn population() -> Vec<Number> {
        let mantissas = [
            "0",
            "1",
            "9",
            "12",
            "123456789",
            "999999999",
            "1234567890123456789",
            "9999999999999999999",
            "12345678901234567890",
            "99999999999999999999",
            "123456789012345678901",
            "999999999999999999999",
            "1000000000000000000000000",
            "100000000000000000000000000000000009",
        ];
        let mut out = Vec::new();
        for m in mantissas {
            for exponent in ["", "E-25", "E-7", "E-1", "E+1", "E+7", "E+25"] {
                for sign in ["", "-"] {
                    if let Some(n) = Number::parse(&format!("{sign}{m}{exponent}")) {
                        out.push(n);
                    }
                }
            }
        }
        out
    }

    /// Every operation, on both arms, over the boundary population.
    #[test]
    fn every_operation_answers_the_same_with_the_digits_on_the_heap() {
        let values = population();
        let precisions = [1u64, 2, 9, 19, 20, 21, 25, 40, 999];
        let mut checked = 0usize;
        let mut reached_heap = 0usize;

        for a in &values {
            let ha = heaped(a);
            if matches!(a.digits, Digits::Heap(_)) {
                reached_heap += 1;
            }
            for digits in precisions {
                assert_eq!(a.format(digits), ha.format(digits));
                assert_eq!(
                    a.format_form(digits, Form::Engineering),
                    ha.format_form(digits, Form::Engineering)
                );
                assert_eq!(a.round_to(digits), ha.round_to(digits));
                assert_eq!(a.plain_integer(digits), ha.plain_integer(digits));
                assert_eq!(a.rendered_integer(digits), ha.rendered_integer(digits));
                assert_eq!(a.abs(), ha.abs());
                assert_eq!(a.signum(), ha.signum());

                for b in &values {
                    let hb = heaped(b);
                    assert_eq!(a.add(b, digits), ha.add(&hb, digits));
                    assert_eq!(a.sub(b, digits), ha.sub(&hb, digits));
                    assert_eq!(a.mul(b, digits), ha.mul(&hb, digits));
                    for op in [DivOp::Divide, DivOp::IntegerDivide, DivOp::Remainder] {
                        assert_eq!(a.div(b, digits, op), ha.div(&hb, digits, op));
                    }
                    assert_eq!(
                        crate::compare_decoded(
                            b"",
                            Some(a),
                            b"",
                            Some(b),
                            digits,
                            0,
                            CompareOp::Less
                        ),
                        crate::compare_decoded(
                            b"",
                            Some(&ha),
                            b"",
                            Some(&hb),
                            digits,
                            0,
                            CompareOp::Less
                        )
                    );
                    checked += 1;
                }
            }
        }

        // `pow` separately, at small exponents, to keep the test short.
        for a in &values {
            let ha = heaped(a);
            for e in ["0", "1", "2", "3", "-1", "-2"] {
                let exponent = Number::parse(e).expect("a literal exponent");
                for digits in [9u64, 20, 21] {
                    assert_eq!(a.pow(&exponent, digits), ha.pow(&exponent, digits));
                    checked += 1;
                }
            }
        }

        // Floors, so a population that stopped generating cases -- or one
        // that never left the inline arm -- fails rather than passes empty.
        assert!(checked > 100_000, "only {checked} case(s)");
        assert!(reached_heap > 0, "no case exercised the heap arm");
    }

    /// The boundary crossed *inside* one computation rather than between
    /// two: operands that fit inline whose product does not, and the way
    /// back down.
    #[test]
    fn a_computation_that_crosses_the_capacity_agrees_with_the_heap() {
        let wide = Number::parse("99999999999999999999").expect("twenty nines");
        let narrow = Number::parse("7").expect("a digit");
        for digits in [9u64, 19, 20, 21, 45] {
            let up = wide.mul(&wide, digits).expect("in range");
            let back = up.div(&wide, digits, DivOp::Divide).expect("in range");
            let h_up = heaped(&wide).mul(&heaped(&wide), digits).expect("in range");
            let h_back = h_up
                .div(&heaped(&wide), digits, DivOp::Divide)
                .expect("in range");
            assert_eq!(up, h_up);
            assert_eq!(back, h_back);
            assert_eq!(up.format(digits), h_up.format(digits));

            // Growing one digit at a time across the capacity.
            let mut acc = narrow.clone();
            let mut h_acc = heaped(&narrow);
            for _ in 0..30 {
                acc = acc
                    .mul(&Number::parse("10").expect("ten"), 999)
                    .expect("in range");
                acc = acc.add(&narrow, 999).expect("in range");
                h_acc = h_acc
                    .mul(&Number::parse("10").expect("ten"), 999)
                    .expect("in range");
                h_acc = h_acc.add(&heaped(&narrow), 999).expect("in range");
                assert_eq!(acc, h_acc);
                assert_eq!(acc.format(999), h_acc.format(999));
            }
        }
    }

    /// Both ends of the capacity choice, so that moving it is a deliberate
    /// act with a failing test behind it rather than an edit to a constant.
    #[test]
    fn the_capacity_is_the_one_the_language_asks_for() {
        // A result of `NUMERIC DIGITS 9` with two digits to spare.
        let widest_default_intermediate = crate::working_length(crate::DEFAULT_DIGITS) + 1;
        assert!(INLINE_DIGITS >= widest_default_intermediate);
        // Every `i64` -- `from_i64` is how a tagged small integer arrives.
        assert!(INLINE_DIGITS >= i64::MIN.to_string().trim_start_matches('-').len());
        // The layout ceiling: past 40 bytes a `Number` widens `correxxt-core`'s
        // `Body` and with it every arena slot.
        assert!(size_of::<Number>() <= 40);
        // The capacity sits at that ceiling rather than below it: `Digits`
        // is 32 bytes for every capacity up to thirty, so anything smaller
        // spills sooner for nothing.
        assert_eq!(size_of::<Digits>(), 32);
    }

    #[test]
    fn a_long_value_spills_to_the_heap_and_reads_back_the_same() {
        let long: Vec<u8> = (0..super::inline_len(INLINE_DIGITS) + 7)
            .map(|i| i % 10)
            .collect();
        let mut d = Digits::new();
        for &digit in &long {
            d.push(digit);
        }
        assert!(matches!(d, Digits::Heap(_)));
        assert_eq!(&*d, &long[..]);
        assert_eq!(d, Digits::from_slice(&long));
    }

    #[test]
    fn the_same_digits_compare_equal_whichever_arm_holds_them() {
        let short = [1u8, 2, 3];
        let inline = Digits::from_slice(&short);
        let heap = Digits::Heap(short.to_vec());
        assert!(matches!(inline, Digits::Inline { .. }));
        assert_eq!(inline, heap);
        assert_eq!(format!("{inline:?}"), format!("{heap:?}"));
    }

    /// The edits that move digits about, run on both arms with the same
    /// expected answer, because an inline arm that shifts bytes by hand is
    /// where this representation can differ from a `Vec`.
    #[test]
    fn the_in_place_edits_agree_with_a_vector_on_both_arms() {
        for start in [8usize, INLINE_DIGITS + 5] {
            let source: Vec<u8> = (0..super::inline_len(start)).map(|i| i % 10).collect();

            let mut d = Digits::from_slice(&source);
            let mut v = source.clone();
            d.insert_front(7);
            v.insert(0, 7);
            assert_eq!(&*d, &v[..]);

            d.drop_front(3);
            v.drain(..3);
            assert_eq!(&*d, &v[..]);

            d.truncate(2);
            v.truncate(2);
            assert_eq!(&*d, &v[..]);

            // After a truncate the bytes beyond `len` are still live in the
            // inline buffer, which is what a packed read has to leave out.
            assert_eq!(d.packed_head(2), (u128::from(v[0]) << 8) | u128::from(v[1]));
            d.push(4);
            v.push(4);
            assert_eq!(&*d, &v[..]);
        }
    }

    #[test]
    fn a_slice_at_the_boundary_inlines_and_one_past_it_does_not() {
        let fits = vec![1u8; INLINE_DIGITS];
        let over = vec![1u8; INLINE_DIGITS + 1];
        assert!(matches!(Digits::from_slice(&fits), Digits::Inline { .. }));
        assert!(matches!(Digits::from_slice(&over), Digits::Heap(_)));
    }
}

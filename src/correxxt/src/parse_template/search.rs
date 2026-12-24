//! The search for a pattern in a parse string.
//!
//! A long pattern is searched for with the string matching of Crochemore and Perrin (Two-Way String
//! Matching, 1991), which reads the string a bounded number of times whatever the two contain, and
//! needs no memory of its own.

/// The longest pattern that is compared at every place where its first byte occurs. The number
/// bounds how often a byte of the string is read.
const COMPARED_IN_PLACE: usize = 8;

/// The offset of the first occurrence of `pattern` in `text`, with ASCII letters alike in both cases
/// where `caseless`. The empty pattern occurs nowhere (`parse.patterns.string.missing`).
#[inline]
pub(super) fn find(text: &[u8], pattern: &[u8], caseless: bool) -> Option<usize> {
    if caseless {
        find_folded(text, pattern, |byte| byte.to_ascii_lowercase())
    } else {
        find_folded(text, pattern, |byte| byte)
    }
}

/// [`find`], where two bytes are the same if `fold` answers the same for them.
#[inline]
fn find_folded(text: &[u8], pattern: &[u8], fold: impl Fn(u8) -> u8 + Copy) -> Option<usize> {
    let (&first, others) = pattern.split_first()?;
    // How many places there are for the pattern to start at.
    let places = text.len().checked_sub(others.len())?;
    if pattern.len() > COMPARED_IN_PLACE {
        return find_long(text, pattern, fold);
    }
    let first = fold(first);
    let starts = &text[..places];
    let mut from = 0;
    loop {
        // Eight places at a time, as long as none of them can be the one.
        while let Some(eight) = starts[from..].first_chunk::<8>()
            && !eight
                .iter()
                .fold(false, |any, byte| any | (fold(*byte) == first))
        {
            from += 8;
        }
        from += starts[from..]
            .iter()
            .position(|byte| fold(*byte) == first)?;
        let same = |(left, right): (&u8, &u8)| fold(*left) == fold(*right);
        if text[from + 1..].iter().zip(others).all(same) {
            return Some(from);
        }
        from += 1;
    }
}

/// [`find_folded`] for a pattern that is not empty, in time proportional to the two lengths.
///
/// The pattern is cut in two at a critical place. The right part is compared first, forwards. A
/// mismatch there moves the pattern past the byte that differs, since the cut is critical. Then the
/// left part is compared, backwards, and a mismatch there moves the pattern by its period.
#[inline(never)]
fn find_long(text: &[u8], pattern: &[u8], fold: impl Fn(u8) -> u8 + Copy) -> Option<usize> {
    let length = pattern.len();
    let last_place = text.len().checked_sub(length)?;
    let same = |place: usize, at: usize| fold(text[place + at]) == fold(pattern[at]);
    let (cut, period) = critical_cut(pattern, fold);
    let periodic = (0..cut).all(|at| {
        pattern
            .get(at + period)
            .is_some_and(|byte| fold(*byte) == fold(pattern[at]))
    });
    let mut place = 0;
    if periodic {
        // How much of the pattern's start is known to be in the text after a move by the period.
        let mut known = 0;
        while place <= last_place {
            if let Some(at) = (cut.max(known)..length).find(|at| !same(place, *at)) {
                place += at - cut + 1;
                known = 0;
            } else if (known..cut).rev().all(|at| same(place, at)) {
                return Some(place);
            } else {
                place += period;
                known = length - period;
            }
        }
    } else {
        // The period is longer than either part, and a move by that much misses nothing.
        let shift = cut.max(length - cut) + 1;
        while place <= last_place {
            if let Some(at) = (cut..length).find(|at| !same(place, *at)) {
                place += at - cut + 1;
            } else if (0..cut).rev().all(|at| same(place, at)) {
                return Some(place);
            } else {
                place += shift;
            }
        }
    }
    None
}

/// A critical place to cut `pattern` at, and the period of what is right of it: the later start of
/// the two greatest suffixes, one for each order of the bytes.
fn critical_cut(pattern: &[u8], fold: impl Fn(u8) -> u8 + Copy) -> (usize, usize) {
    let ascending = greatest_suffix(pattern, |left, right| fold(left) < fold(right));
    let descending = greatest_suffix(pattern, |left, right| fold(left) > fold(right));
    // The period of the suffix goes with it.
    if ascending.0 > descending.0 {
        ascending
    } else {
        descending
    }
}

/// Where the greatest suffix of `pattern` starts in the order in which `less` compares two bytes,
/// and the period of that suffix.
fn greatest_suffix(pattern: &[u8], less: impl Fn(u8, u8) -> bool) -> (usize, usize) {
    let mut start = 0;
    let mut period = 1;
    // The suffix at `rival` agrees with the greatest one so far in its first `agreed` bytes.
    let mut rival = 1;
    let mut agreed = 0;
    while let Some(&byte) = pattern.get(rival + agreed) {
        let best = pattern[start + agreed];
        if less(byte, best) {
            // All of what was read belongs to one period now.
            rival += agreed + 1;
            agreed = 0;
            period = rival - start;
        } else if less(best, byte) {
            start = rival;
            rival += 1;
            agreed = 0;
            period = 1;
        } else if agreed + 1 == period {
            rival += period;
            agreed = 0;
        } else {
            agreed += 1;
        }
    }
    (start, period)
}

#[cfg(test)]
mod tests;

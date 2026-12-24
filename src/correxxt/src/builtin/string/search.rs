//! Two-way byte substring search. Short needles use the callers' existing
//! bounded scans instead. The long search takes linear work and constant
//! space, including the reversed and ASCII case-folded views.

use std::cmp::Ordering;

#[cfg(test)]
thread_local! {
    static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count byte reads, or the number of bytes offered to a slice comparison.
/// The latter is an upper bound (a whole-slice comparison may stop early).
#[inline]
pub(super) fn note_work(bytes: usize) {
    #[cfg(test)]
    WORK.with(|work| work.set(work.get() + bytes));
    #[cfg(not(test))]
    let _ = bytes;
}

#[cfg(test)]
pub(super) fn take_work() -> usize {
    WORK.with(|work| work.replace(0))
}

#[inline(always)]
fn byte<const REVERSE: bool, const CASELESS: bool>(bytes: &[u8], at: usize) -> u8 {
    note_work(1);
    let byte = bytes[if REVERSE { bytes.len() - 1 - at } else { at }];
    if CASELESS {
        byte.to_ascii_lowercase()
    } else {
        byte
    }
}

/// The maximal suffix of the needle under the chosen alphabet order, and
/// the period of that suffix. `split` names the suffix's first byte, rather
/// than using a signed index just before the suffix.
fn maximal_suffix<const REVERSE: bool, const CASELESS: bool>(
    needle: &[u8],
    descending: bool,
) -> (usize, usize) {
    let mut split = 0;
    let mut candidate = 0;
    let mut compared = 1;
    let mut period = 1;
    while compared < needle.len() - candidate {
        let left = byte::<REVERSE, CASELESS>(needle, candidate + compared);
        let right = byte::<REVERSE, CASELESS>(needle, split + compared - 1);
        let order = if descending {
            right.cmp(&left)
        } else {
            left.cmp(&right)
        };
        match order {
            Ordering::Less => {
                candidate += compared;
                compared = 1;
                period = candidate + 1 - split;
            }
            Ordering::Equal => {
                if compared == period {
                    candidate += period;
                    compared = 1;
                } else {
                    compared += 1;
                }
            }
            Ordering::Greater => {
                split = candidate + 1;
                candidate = split;
                compared = 1;
                period = 1;
            }
        }
    }
    (split, period)
}

/// A critical factorization is the later of the maximal suffixes under the
/// two alphabet orders. Search the right factor first, so a mismatch there
/// rules out every start through that byte minus the split. If the right
/// factor fits but the left doesn't, shift by the period; in the periodic
/// case the overlapping prefix need not be checked again. For a nonperiodic
/// needle the longer factor gives a lower bound on that shift instead.
/// This is the two-way string matching algorithm (Crochemore and Perrin).
///
/// Returns the zero-based offset in the *original* haystack. Both slices
/// must be nonempty, with the needle no longer than the haystack.
pub(super) fn two_way<const REVERSE: bool, const CASELESS: bool>(
    haystack: &[u8],
    needle: &[u8],
) -> Option<usize> {
    let ascending = maximal_suffix::<REVERSE, CASELESS>(needle, false);
    let descending = maximal_suffix::<REVERSE, CASELESS>(needle, true);
    let (split, mut period) = if ascending.0 >= descending.0 {
        ascending
    } else {
        descending
    };
    let len = needle.len();
    let periodic = period <= len - split
        && (0..split).all(|i| {
            byte::<REVERSE, CASELESS>(needle, i) == byte::<REVERSE, CASELESS>(needle, i + period)
        });
    let remembered = if periodic {
        len - period
    } else {
        period = split.saturating_sub(1).max(len - split) + 1;
        0
    };

    let mut at = 0;
    let mut memory = 0;
    while at <= haystack.len() - len {
        let mut i = split.max(memory);
        while i < len
            && byte::<REVERSE, CASELESS>(needle, i) == byte::<REVERSE, CASELESS>(haystack, at + i)
        {
            i += 1;
        }
        if i < len {
            at += i - split + 1;
            memory = 0;
            continue;
        }

        let mut i = split;
        while i > memory
            && byte::<REVERSE, CASELESS>(needle, i - 1)
                == byte::<REVERSE, CASELESS>(haystack, at + i - 1)
        {
            i -= 1;
        }
        if i <= memory {
            return Some(if REVERSE {
                haystack.len() - len - at
            } else {
                at
            });
        }
        at += period;
        memory = remembered;
    }
    None
}

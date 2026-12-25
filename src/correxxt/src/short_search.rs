//! The search for a short pattern, which is what most Rexx programs search for, in short strings.
//!
//! A place is looked at again only where the first and the last byte of the pattern are both there.
//! They are looked for at sixteen places at once: the compiler makes one comparison of each loop in
//! [`Sought::hits`].

use correxxt_cast::CastFrom;

/// The offset of the first occurrence of `pattern` in `text`, with ASCII letters alike in both cases
/// where `CASELESS`. The empty pattern occurs nowhere.
///
/// This can read a byte of `text` as often as `pattern` is long, so whoever calls it bounds that
/// length.
#[inline(always)]
pub(crate) fn find_short<const CASELESS: bool>(text: &[u8], pattern: &[u8]) -> Option<usize> {
    let (&first, others) = pattern.split_first()?;
    let first = Sought::new::<CASELESS>(first);
    let Some((&last, middle)) = others.split_last() else {
        return find_ends(text, text, first, first);
    };
    let last = Sought::new::<CASELESS>(last);
    let ends = text.get(others.len()..)?;
    let place = find_ends(&text[..ends.len()], ends, first, last)?;
    if starts_with::<CASELESS>(&text[place + 1..], middle) {
        return Some(place);
    }
    find_from::<CASELESS>(text, pattern, place + 1)
}

/// [`find_short`] for an occurrence at `from` or after it. This is out of line because the first
/// place with the right ends is nearly always an occurrence, and a loop around that search would
/// make it dearer.
#[inline(never)]
fn find_from<const CASELESS: bool>(text: &[u8], pattern: &[u8], from: usize) -> Option<usize> {
    let [first, middle @ .., last] = pattern else {
        return None;
    };
    let first = Sought::new::<CASELESS>(*first);
    let last = Sought::new::<CASELESS>(*last);
    let ends = text.get(middle.len() + 1..)?;
    let starts = &text[..ends.len()];
    let mut place = from;
    loop {
        place += find_ends(&starts[place..], &ends[place..], first, last)?;
        if starts_with::<CASELESS>(&text[place + 1..], middle) {
            return Some(place);
        }
        place += 1;
    }
}

/// Whether `text`, which is no shorter than `part`, starts with it.
#[inline(always)]
fn starts_with<const CASELESS: bool>(text: &[u8], part: &[u8]) -> bool {
    if CASELESS {
        return text[..part.len()].eq_ignore_ascii_case(part);
    }
    // For a few bytes, the call of the library's comparison costs more than the comparison.
    if part.len() > 8 {
        return text.starts_with(part);
    }
    text.iter().zip(part).all(|(left, right)| left == right)
}

/// The first place where `starts` has the byte `first` and `ends`, which is as long, has `last`.
#[inline(always)]
fn find_ends(starts: &[u8], ends: &[u8], first: Sought, last: Sought) -> Option<usize> {
    let lowest = |hits: u32| usize::cast_from(hits.trailing_zeros());
    // What is left after the whole blocks is looked at in the last block that fits, which overlaps
    // the one before it: that one had no hit.
    if let (Some(final_starts), Some(final_ends)) =
        (starts.last_chunk::<16>(), ends.last_chunk::<16>())
    {
        let (start_blocks, _) = starts.as_chunks::<16>();
        let (end_blocks, _) = ends.as_chunks::<16>();
        for (block, (starts, ends)) in start_blocks.iter().zip(end_blocks).enumerate() {
            let hits = first.hits(starts) & last.hits(ends);
            if hits != 0 {
                return Some(block * 16 + lowest(hits));
            }
        }
        let hits = first.hits(final_starts) & last.hits(final_ends);
        return (hits != 0).then(|| starts.len() - 16 + lowest(hits));
    }
    if let (Some(left_starts), Some(left_ends)) =
        (starts.first_chunk::<8>(), ends.first_chunk::<8>())
        && let (Some(right_starts), Some(right_ends)) =
            (starts.last_chunk::<8>(), ends.last_chunk::<8>())
    {
        let left = first.hits(left_starts) & last.hits(left_ends);
        let right = first.hits(right_starts) & last.hits(right_ends);
        let hits = left | right << (starts.len() - 8);
        return (hits != 0).then(|| lowest(hits));
    }
    starts
        .iter()
        .zip(ends)
        .position(move |(start, end)| first.is(*start) && last.is(*end))
}

/// A byte that is looked for, and the other case of it where that counts as the same.
#[derive(Clone, Copy)]
struct Sought {
    /// The bits in which a byte may differ.
    mask: u8,
    /// The byte with those bits set.
    byte: u8,
}

impl Sought {
    #[inline(always)]
    fn new<const CASELESS: bool>(byte: u8) -> Sought {
        // The two cases of a letter differ in this bit, and it makes a letter of no other byte.
        let mask = u8::from(CASELESS && byte.is_ascii_alphabetic()) << 5;
        Sought {
            mask,
            byte: byte | mask,
        }
    }

    #[inline(always)]
    fn is(self, byte: u8) -> bool {
        byte | self.mask == self.byte
    }

    /// The places in `block` that have the byte, the first one in the lowest bit.
    #[inline(always)]
    fn hits<const PLACES: usize>(self, block: &[u8; PLACES]) -> u32 {
        block.iter().enumerate().fold(0, |hits, (place, byte)| {
            hits | u32::from(self.is(*byte)) << place
        })
    }
}

#[cfg(test)]
mod tests;

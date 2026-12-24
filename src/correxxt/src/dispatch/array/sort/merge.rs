//! A stable merge sort that makes few comparisons, for a comparison that is expensive, can fail
//! and need not be an order.
//!
//! The sort takes the runs that are in the items already ([`run_length`]), merges neighbours in
//! the order that [`power`] gives, which keeps the merges nearly balanced, and passes over a long
//! stretch from one side of a merge by an exponential search ([`leading`]).

use std::cmp::Ordering;

/// `items` in order, equal items in the order they had. `overtakes` is asked about an item and
/// one that stands before it, in this order, and says whether the first of them belongs before
/// the second, which it doesn't where they are equal.
///
/// The first error of `overtakes` ends the sort and is the answer. Whatever `overtakes` answers,
/// the sort ends after about `n log2 n` calls of it and every item is in the answer once: an
/// answer only decides which of two items is taken next.
pub(super) fn sort<T: Copy, E>(
    mut items: Vec<T>,
    mut overtakes: impl FnMut(T, T) -> Result<bool, E>,
) -> Result<Vec<T>, E> {
    let total = items.len();
    let mut scratch = Vec::new();
    // The runs that wait for a merge, each with the power of the boundary before it. The powers
    // grow from the bottom to the top, so there are never more than about log2 n runs.
    let mut waiting: Vec<(usize, u32)> = Vec::new();
    let mut start = 0;
    let mut end = run_length(&mut items, &mut overtakes)?;
    while end < total {
        let next_end = end + run_length(&mut items[end..], &mut overtakes)?;
        let boundary = power(start, end, next_end, total);
        while let Some((before, _)) = waiting.pop_if(|(_, waiting)| *waiting > boundary) {
            merge(
                &mut items[before..end],
                start - before,
                &mut scratch,
                &mut overtakes,
            )?;
            start = before;
        }
        waiting.push((start, boundary));
        (start, end) = (end, next_end);
    }
    while let Some((before, _)) = waiting.pop() {
        merge(
            &mut items[before..],
            start - before,
            &mut scratch,
            &mut overtakes,
        )?;
        start = before;
    }
    Ok(items)
}

/// The length of the run that `items` start with: items of which none overtakes the one before it,
/// or items of which each does. The latter are turned round, which moves no equal items past each
/// other because there are none.
fn run_length<T: Copy, E>(
    items: &mut [T],
    overtakes: &mut impl FnMut(T, T) -> Result<bool, E>,
) -> Result<usize, E> {
    let mut pairs = items.windows(2);
    let Some(first) = pairs.next() else {
        return Ok(items.len());
    };
    let falls = overtakes(first[1], first[0])?;
    let mut length = 2;
    for pair in pairs {
        if overtakes(pair[1], pair[0])? != falls {
            break;
        }
        length += 1;
    }
    if falls {
        items[..length].reverse();
    }
    Ok(length)
}

/// The power of the boundary `middle` between the runs `start..middle` and `middle..end` of
/// `total` items: the depth, from 1, at which a binary tree that halves the items evenly first
/// parts the middles of the two runs. A boundary of a higher power is merged first.
///
/// That is the first binary digit in which the two middles differ, as fractions of `total`.
fn power(start: usize, middle: usize, end: usize, total: usize) -> u32 {
    // Twice each middle, as a fraction of twice the total. A `Vec` holds at most `isize::MAX`
    // bytes, so twice an index fits.
    let (mut left, mut right) = (start + middle, middle + end);
    let mut depth = 1;
    loop {
        match (left >= total, right >= total) {
            (false, false) => {}
            (true, true) => {
                left -= total;
                right -= total;
            }
            _ => return depth,
        }
        left *= 2;
        right *= 2;
        depth += 1;
    }
}

/// How many items of one side in a row a merge looks at one by one before it searches.
const PATIENCE: usize = 2;

/// Merges the runs `items[..middle]` and `items[middle..]`, neither empty.
fn merge<T: Copy, E>(
    items: &mut [T],
    middle: usize,
    scratch: &mut Vec<T>,
    overtakes: &mut impl FnMut(T, T) -> Result<bool, E>,
) -> Result<(), E> {
    // The left run moves out of the way, so that the merged items never reach the ones of the
    // right run that are still to be read: `out` is `right` less what is left of `lefts`.
    scratch.clear();
    scratch.extend_from_slice(&items[..middle]);
    let mut lefts = scratch.as_slice();
    let (mut out, mut right) = (0, middle);
    let mut patience = PATIENCE;
    loop {
        // Every left item that the next right one doesn't overtake goes before it.
        let head = items[right];
        let count = leading(lefts, &mut patience, |left| Ok(!overtakes(head, left)?))?;
        let (first, rest) = lefts.split_at(count);
        items[out..out + count].copy_from_slice(first);
        out += count;
        lefts = rest;
        let Some(&head) = lefts.first() else {
            return Ok(());
        };
        // That right item overtakes the next left one, and so does every right item that follows
        // it up to the first that doesn't.
        let count = 1 + leading(&items[right + 1..], &mut patience, |right| {
            overtakes(right, head)
        })?;
        items.copy_within(right..right + count, out);
        out += count;
        right += count;
        if right == items.len() {
            items[out..].copy_from_slice(lefts);
            return Ok(());
        }
        // The next right item doesn't overtake the left one, which goes first.
        items[out] = head;
        out += 1;
        lefts = &lefts[1..];
        if lefts.is_empty() {
            return Ok(());
        }
    }
}

/// How many of the first `items` hold, where the ones that hold come before the ones that don't.
///
/// The first `patience` are asked one by one, and after them the search takes steps that double
/// until one lands on an item that doesn't hold, and halves the last step. `patience` doubles when
/// the search asked more than asking one by one would have, and is [`PATIENCE`] again when it
/// asked less, so that the searches of a merge cost no more than a few questions in total.
fn leading<T: Copy, E>(
    items: &[T],
    patience: &mut usize,
    mut holds: impl FnMut(T) -> Result<bool, E>,
) -> Result<usize, E> {
    for (index, item) in items.iter().take(*patience).enumerate() {
        if !holds(*item)? {
            return Ok(index);
        }
    }
    let one_by_one = (*patience).min(items.len());
    // Everything below `low` holds, and nothing from `high` on does.
    let (mut low, mut high) = (one_by_one, items.len());
    let mut step = 1;
    let mut asked = 0;
    while low < high {
        // The last item of the step, or of the items.
        let probe = if high == items.len() {
            (high - low).min(step) - 1
        } else {
            (high - low) / 2
        };
        asked += 1;
        if holds(items[low + probe])? {
            low += probe + 1;
            step *= 2;
        } else {
            high = low + probe;
        }
    }
    let needed = (low - one_by_one) + usize::from(low < items.len());
    match asked.cmp(&needed) {
        Ordering::Less => *patience = PATIENCE,
        Ordering::Equal => {}
        Ordering::Greater => *patience *= 2,
    }
    Ok(low)
}

#[cfg(test)]
mod tests;

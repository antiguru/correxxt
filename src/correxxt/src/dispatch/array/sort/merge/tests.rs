use std::cmp::Ordering;
use std::convert::Infallible;

use super::{PATIENCE, leading, power, sort};

/// The most comparisons a sort of `length` items may make: `n log2 n + n`, the logarithm rounded
/// up.
fn limit(length: usize) -> usize {
    let levels = length.next_power_of_two().trailing_zeros();
    length * usize::try_from(levels).unwrap() + length
}

/// `values` sorted, each paired with its place, and the comparisons that took.
fn sorted(values: &[u32]) -> (Vec<(u32, usize)>, usize) {
    let items: Vec<(u32, usize)> = values.iter().copied().zip(0..).collect();
    let mut calls = 0;
    let Ok(items) = sort(items, |later: (u32, usize), earlier: (u32, usize)| {
        calls += 1;
        Ok::<_, Infallible>(later.0 < earlier.0)
    });
    (items, calls)
}

/// Checks the order, the stability and the number of comparisons for `values`, and answers the
/// comparisons.
fn check(values: &[u32]) -> usize {
    let (items, calls) = sorted(values);
    let mut expected: Vec<(u32, usize)> = values.iter().copied().zip(0..).collect();
    // The place breaks every tie, so this is the one stable order.
    expected.sort_unstable();
    assert_eq!(items, expected, "{values:?}");
    assert!(
        calls <= limit(values.len()),
        "{calls} comparisons: {values:?}"
    );
    calls
}

/// A small generator, so that every run sees the same items.
fn random(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *seed >> 8
}

/// Every arrangement of up to six items out of six values, equal ones included.
#[test]
fn every_short_arrangement_is_put_in_its_stable_order() {
    for length in 0..=6 {
        for code in 0..6_u32.pow(length) {
            let values: Vec<u32> = (0..length)
                .map(|digit| code / 6_u32.pow(digit) % 6)
                .collect();
            check(&values);
        }
    }
}

#[test]
fn long_arrangements_are_put_in_their_stable_order() {
    let mut seed = 1;
    for length in (7..=130).chain([255, 256, 257, 1000, 4097]) {
        for distinct in [2, 5, 50, 1 << 20] {
            let values: Vec<u32> = (0..length).map(|_| random(&mut seed) % distinct).collect();
            check(&values);
            // Runs of 1 to `distinct` items, rising and falling.
            let mut runs = values.clone();
            let mut rest = runs.as_mut_slice();
            while !rest.is_empty() {
                let length = 1 + usize::try_from(random(&mut seed) % distinct.min(60)).unwrap();
                let (run, after) = rest.split_at_mut(length.min(rest.len()));
                run.sort_unstable();
                if random(&mut seed).is_multiple_of(2) {
                    run.reverse();
                }
                rest = after;
            }
            check(&runs);
        }
    }
}

/// An array that is in order already, or that turned round is, takes a comparison per pair of
/// neighbours, and one with a single item out of place or of two sorted halves takes few more.
#[test]
fn order_that_is_there_saves_comparisons() {
    let rising: Vec<u32> = (0..1000).collect();
    let falling: Vec<u32> = (0..1000).rev().collect();
    assert_eq!(check(&rising), 999);
    assert_eq!(check(&falling), 999);
    assert_eq!(check(&[7; 1000]), 999);

    let low_last: Vec<u32> = (1..1000).chain([0]).collect();
    let high_first: Vec<u32> = [1000].into_iter().chain(0..999).collect();
    assert!(check(&low_last) < 1030);
    assert!(check(&high_first) < 1030);

    let blocks: Vec<u32> = (500..1000).chain(0..500).collect();
    assert!(check(&blocks) < 1030);
    // The first half goes before the second but for its last item.
    let nearly: Vec<u32> = (0..499).chain([999]).chain(499..999).collect();
    assert!(check(&nearly) < 1050);
}

/// Answers that follow no order: the sort ends within the limit and keeps every item. The answers
/// repeat a pattern, and every pattern of up to nine answers is tried.
#[test]
fn a_comparison_without_an_order_ends_the_sort_with_every_item() {
    for period in 1..=9_u32 {
        for pattern in 0..1_u32 << period {
            for length in [2, 3, 5, 8, 9, 31, 33, 64, 100, 128, 257] {
                let mut calls = 0;
                let Ok(mut items) = sort((0..length).collect(), |_: usize, _| {
                    let overtakes = pattern >> (calls % period) & 1 == 1;
                    calls += 1;
                    Ok::<_, Infallible>(overtakes)
                });
                assert!(
                    usize::try_from(calls).unwrap() <= limit(length),
                    "{calls} comparisons of {length} items, pattern {pattern:b} of {period}"
                );
                items.sort_unstable();
                assert!(items.into_iter().eq(0..length));
            }
        }
    }
}

/// The error of any one comparison is the answer, and no comparison follows it.
#[test]
fn the_first_error_ends_the_sort() {
    let mut seed = 5;
    let values: Vec<u32> = (0..60).map(|_| random(&mut seed) % 40).collect();
    let all = check(&values);
    for failing in 1..=all {
        let mut calls = 0;
        let outcome = sort(values.clone(), |later, earlier| {
            calls += 1;
            if calls == failing {
                Err(failing)
            } else {
                Ok(later < earlier)
            }
        });
        assert_eq!((outcome, calls), (Err(failing), failing));
    }
}

/// Four equal runs make a balanced tree: the middle boundary is its root.
#[test]
fn the_power_of_a_boundary_is_its_depth_in_an_even_tree() {
    assert_eq!(power(0, 4, 8, 16), 2);
    assert_eq!(power(4, 8, 12, 16), 1);
    assert_eq!(power(8, 12, 16, 16), 2);
    // A short run at the end belongs with its neighbour, far down.
    assert_eq!(power(0, 15, 16, 16), 1);
    assert_eq!(power(14, 15, 16, 16), 4);
}

/// `leading` finds every place in a run of any length and asks about an item no more than once. It
/// waits longer after a search that asked more than one by one, which is one question more at the
/// most, and searches early again after one that asked less.
#[test]
fn leading_finds_the_first_item_that_does_not_hold() {
    for before in [PATIENCE, 4 * PATIENCE] {
        for length in 0..70 {
            let items: Vec<usize> = (0..length).collect();
            for first in 0..=length {
                let mut asked = Vec::new();
                let mut patience = before;
                let Ok(found) = leading(&items, &mut patience, |item| {
                    asked.push(item);
                    Ok::<_, Infallible>(item < first)
                });
                assert_eq!(found, first);
                let one_by_one = (first + 1).min(length);
                assert!(asked.len() <= one_by_one + 1);
                let expected = match asked.len().cmp(&one_by_one) {
                    Ordering::Less => PATIENCE,
                    Ordering::Equal => before,
                    Ordering::Greater => 2 * before,
                };
                assert_eq!(patience, expected, "{first} of {length}: {asked:?}");
                let questions = asked.len();
                asked.sort_unstable();
                asked.dedup();
                assert_eq!(asked.len(), questions);
            }
        }
    }
}

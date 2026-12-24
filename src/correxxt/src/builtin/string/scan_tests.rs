use super::find_byte;
use correxxt_cast::CastFrom;

/// [`find_byte`]'s word step against the byte-at-a-time answer it stands
/// in for, at every length from empty to past the step's own width.
#[test]
fn find_byte_agrees_with_position() {
    let alphabet = [0x00u8, 0x01, 0x80, b'a'];
    for length in 0..40usize {
        for seed in 0..500u32 {
            let mut hay = Vec::with_capacity(length);
            let mut state = seed
                .wrapping_mul(2_654_435_761)
                .wrapping_add(u32::try_from(length).expect("below forty"));
            for _ in 0..length {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                hay.push(alphabet[usize::cast_from(state >> 16) % alphabet.len()]);
            }
            for &wanted in &alphabet {
                assert_eq!(
                    find_byte(&hay, wanted),
                    hay.iter().position(|&byte| byte == wanted),
                    "hay {hay:02x?} wanted {wanted:#04x}"
                );
            }
        }
    }
}

use super::{
    caseless_count_occurrences, caseless_find_backward, caseless_find_forward, count_occurrences,
    find_backward, find_forward, search,
};

#[test]
fn two_way_matches_the_simple_search() {
    // Exhaustive small binary strings include periodic needles, overlaps,
    // absent and present matches. Exercise the algorithm even below the
    // normal cutoff.
    for n in 1..=9 {
        for h in 0u32..1 << n {
            let hay: Vec<_> = (0..n)
                .map(|i| if h & (1 << i) == 0 { b'a' } else { b'b' })
                .collect();
            for m in 1..=n {
                for p in 0u32..1 << m {
                    let needle: Vec<_> = (0..m)
                        .map(|i| if p & (1 << i) == 0 { b'a' } else { b'b' })
                        .collect();
                    let windows = hay.windows(m);
                    assert_eq!(
                        search::two_way::<false, false>(&hay, &needle),
                        windows.clone().position(|candidate| candidate == needle),
                        "hay {hay:?} needle {needle:?}"
                    );
                    assert_eq!(
                        search::two_way::<true, false>(&hay, &needle),
                        windows.clone().rposition(|candidate| candidate == needle),
                        "hay {hay:?} needle {needle:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn long_search_matches_naive_on_clipped_ranges_and_ascii_folding() {
    let alphabet = [0u8, 0x80, 0xC0, 0xE0, b'a', b'A', b'b', b'B'];
    let mut state = 1u32;
    let mut random_byte = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        alphabet[usize::cast_from(state >> 24) % alphabet.len()]
    };
    for n in [70, 100, 257] {
        for m in [1, 32, 33, 36, 64, 100] {
            if m > n {
                continue;
            }
            for seed in 0..12 {
                let mut hay: Vec<_> = (0..n).map(|_| random_byte()).collect();
                let needle: Vec<_> = (0..m).map(|_| random_byte()).collect();
                if seed % 2 == 0 {
                    // Insert case-altered matches, including at either edge.
                    let pos = seed * (n - m) / 12;
                    for (out, byte) in hay[pos..pos + m].iter_mut().zip(&needle) {
                        *out = if seed % 4 == 0 {
                            byte.to_ascii_uppercase()
                        } else {
                            *byte
                        };
                    }
                }
                for pos in [0, 1, n / 2, n, n + 1] {
                    for range in [0, 1, m - 1, m, n / 2, n, usize::MAX] {
                        for caseless in [false, true] {
                            let matches = |candidate: &[u8]| {
                                if caseless {
                                    candidate.eq_ignore_ascii_case(&needle)
                                } else {
                                    candidate == needle
                                }
                            };
                            let start = pos.min(n);
                            let end = start + range.min(n - start);
                            let expected = hay[start..end]
                                .windows(m)
                                .position(matches)
                                .map_or(0, |i| start + i + 1);
                            let forward = if caseless {
                                caseless_find_forward
                            } else {
                                find_forward
                            };
                            assert_eq!(forward(&hay, &needle, pos, range), expected);
                            let end = pos.min(n);
                            let start = end.saturating_sub(range);
                            let expected = hay[start..end]
                                .windows(m)
                                .rposition(matches)
                                .map_or(0, |i| start + i + 1);
                            let backward = if caseless {
                                caseless_find_backward
                            } else {
                                find_backward
                            };
                            assert_eq!(backward(&hay, &needle, pos, range), expected);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn near_matches_take_linear_search_work() {
    for (n, m) in [(4_096, 128), (8_192, 256), (8_192, 2_048), (16_384, 4_096)] {
        let hay = vec![b'a'; n];
        // Both outer bytes agree. Nearly the whole needle must be tested by
        // a naive candidate scan, in either direction.
        let mut needle = vec![b'a'; m];
        needle[m - 2] = b'b';
        for find in [find_forward, caseless_find_forward] {
            search::take_work();
            assert_eq!(find(&hay, &needle, 0, n), 0);
            let work = search::take_work();
            assert!(work > 0 && work <= 16 * (n + m), "forward {n}/{m}: {work}");
        }
        needle.reverse();
        for find in [find_backward, caseless_find_backward] {
            search::take_work();
            assert_eq!(find(&hay, &needle, n, n), 0);
            let work = search::take_work();
            assert!(work > 0 && work <= 16 * (n + m), "backward {n}/{m}: {work}");
        }
    }
}

#[test]
fn repeated_long_matches_do_not_rescan_the_remaining_suffix() {
    let needle = b"Ab".repeat(64);
    let hay = needle.repeat(128);
    for count in [count_occurrences, caseless_count_occurrences] {
        search::take_work();
        assert_eq!(count(&hay, &needle, usize::MAX), 128);
        let work = search::take_work();
        assert!(work > 0 && work <= 16 * hay.len(), "count: {work}");
    }
}

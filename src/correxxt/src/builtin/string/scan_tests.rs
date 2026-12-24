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

use super::{take_table_work, translate_bytes, verify_bytes};

#[test]
fn mapping_and_membership_tables_match_the_linear_lookup() {
    let bytes: Vec<_> = (0u8..=255).collect();
    let all = bytes.repeat(3);
    let duplicates: Vec<_> = (0u8..=255).flat_map(|byte| [byte, byte]).collect();
    let out: Vec<_> = bytes.iter().rev().copied().collect();
    for input in [
        &[][..],
        &bytes[..16],
        &bytes[..17],
        &bytes[..],
        &duplicates[..],
    ] {
        for output in [&[][..], &out[..23], &out[..], &all[..]] {
            for start in [0, 1, 31, 767, 768, 769] {
                for range in [
                    None,
                    Some(0),
                    Some(16),
                    Some(17),
                    Some(512),
                    Some(usize::MAX),
                ] {
                    let mut expected = all.clone();
                    if start < expected.len() {
                        let end = start + range.unwrap_or(usize::MAX).min(expected.len() - start);
                        for byte in &mut expected[start..end] {
                            if let Some(index) = input.iter().position(|entry| entry == byte) {
                                *byte = output.get(index).copied().unwrap_or(b'?');
                            }
                        }
                    }
                    let mut actual = all.clone();
                    translate_bytes(&mut actual, output, Some(input), b'?', start, range);
                    assert_eq!(actual, expected);
                }
            }
        }
        for start in [0, 1, 31, 767, 768, 769] {
            for range in [
                None,
                Some(0),
                Some(16),
                Some(17),
                Some(512),
                Some(usize::MAX),
            ] {
                for option in [b'M', b'N', 0] {
                    let expected = if start >= all.len() {
                        0
                    } else if input.is_empty() {
                        if option == b'M' { 0 } else { start + 1 }
                    } else {
                        let end = start + range.unwrap_or(usize::MAX).min(all.len() - start);
                        all[start..end]
                            .iter()
                            .position(|byte| input.contains(byte) == (option != b'N'))
                            .map_or(0, |i| start + i + 1)
                    };
                    assert_eq!(verify_bytes(&all, input, option, start, range), expected);
                }
            }
        }
    }
    // Implicit input maps all 256 bytes by their value.
    let mut actual = bytes.clone();
    translate_bytes(&mut actual, &out[..23], None, b'?', 0, None);
    assert_eq!(
        actual,
        bytes
            .iter()
            .map(|byte| out
                .get(usize::from(*byte))
                .filter(|_| *byte < 23)
                .copied()
                .unwrap_or(b'?'))
            .collect::<Vec<_>>()
    );
}

#[test]
fn large_tables_are_traversed_once_not_for_each_input_byte() {
    for (n, m) in [(512, 256), (1_024, 512), (2_048, 1_024), (4_096, 4_096)] {
        let mut input = vec![b'a'; m];
        input[m - 1] = b'b';
        let mut output = vec![b'x'; m];
        output[m - 1] = b'y';
        let bytes = vec![b'b'; n];
        let mut translated = bytes.clone();
        take_table_work();
        translate_bytes(&mut translated, &output, Some(&input), b'?', 0, None);
        assert_eq!(translated, vec![b'y'; n]);
        let work = take_table_work();
        assert!(work > 0 && work <= 3 * (m + n), "translate {m}/{n}: {work}");

        take_table_work();
        assert_eq!(verify_bytes(&bytes, &input, b'N', 0, None), 0);
        let work = take_table_work();
        assert!(work > 0 && work <= 3 * (m + n), "verify N {m}/{n}: {work}");

        take_table_work();
        assert_eq!(verify_bytes(&bytes, &input[..m - 1], b'M', 0, None), 0);
        let work = take_table_work();
        assert!(work > 0 && work <= 3 * (m + n), "verify M {m}/{n}: {work}");
    }
}

#[test]
fn split_long_separator_is_linear_and_preserves_empty_pieces() {
    use super::split_slices;
    for (n, m) in [(4096, 128), (8192, 256), (16384, 4096)] {
        let text = vec![b'a'; n];
        let mut separator = vec![b'a'; m];
        separator[m - 2] = b'b';
        search::take_work();
        assert_eq!(split_slices(&text, &separator), vec![text.as_slice()]);
        let work = search::take_work();
        assert!(work > 0 && work <= 16 * (n + m), "split {n}/{m}: {work}");

        let text = separator.repeat(4);
        assert_eq!(split_slices(&text, &separator), vec![&[][..]; 4]);
        let text = [
            &b"head"[..],
            separator.as_slice(),
            separator.as_slice(),
            b"tail",
        ]
        .concat();
        assert_eq!(
            split_slices(&text, &separator),
            vec![&b"head"[..], b"", b"tail"]
        );
    }
    assert_eq!(split_slices(b"ab", b""), vec![&b"a"[..], b"b"]);
    assert!(split_slices(b"", b",").is_empty());
    assert_eq!(split_slices(b",a,,", b","), vec![&b""[..], b"a", b""]);
}

#[test]
fn strip_long_set_visits_only_a_bounded_number_of_table_entries() {
    use super::strip_bytes;
    for (n, m) in [(4096, 256), (8192, 512), (16384, 4096)] {
        let mut set = vec![b'a'; m];
        set[m - 1] = b'b';
        let text = [vec![b'b'; n], b"keep".to_vec(), vec![b'b'; n]].concat();
        take_table_work();
        assert_eq!(strip_bytes(&text, b'B', Some(&set)), b"keep");
        let work = take_table_work();
        assert!(
            work > 0 && work <= 18 * m + 2 * n + 2,
            "strip {n}/{m}: {work}"
        );
        assert_eq!(strip_bytes(&text, b'L', Some(&set)), &text[n..]);
        assert_eq!(strip_bytes(&text, b'T', Some(&set)), &text[..n + 4]);
        take_table_work();
        let text = [b"keep".as_slice(), &text[..n], b"keep"].concat();
        assert_eq!(strip_bytes(&text, b'B', Some(&set)), text);
        assert_eq!(take_table_work(), 2 * m, "no index for an immediate miss");
    }
    let set: Vec<_> = (0u8..=255).collect();
    assert_eq!(strip_bytes(&set.repeat(2), b'B', Some(&set)), b"");
    assert_eq!(strip_bytes(b"\0\t abc\t", b'B', Some(b"\0\t ")), b"abc");
    assert_eq!(strip_bytes(b" abc ", b'B', Some(b"")), b" abc ");
}

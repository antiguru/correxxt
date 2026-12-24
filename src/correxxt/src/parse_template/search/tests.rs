use super::*;

/// The first occurrence, found by comparing at every place.
fn slow(text: &[u8], pattern: &[u8], caseless: bool) -> Option<usize> {
    if pattern.is_empty() {
        return None;
    }
    text.windows(pattern.len()).position(|part| {
        if caseless {
            part.eq_ignore_ascii_case(pattern)
        } else {
            part == pattern
        }
    })
}

/// Every string of `length` letters out of the first `letters` of `aAb`.
fn strings(length: u32, letters: usize) -> impl Iterator<Item = Vec<u8>> {
    let count = letters.pow(length);
    (0..count).map(move |mut number| {
        (0..length)
            .map(|_| {
                let letter = b"aAb"[number % letters];
                number /= letters;
                letter
            })
            .collect()
    })
}

#[test]
fn every_short_pattern_is_found_where_it_first_occurs() {
    let texts: Vec<_> = (0..=7).flat_map(|length| strings(length, 3)).collect();
    for pattern in (0..=3).flat_map(|length| strings(length, 3)) {
        for text in &texts {
            for caseless in [false, true] {
                assert_eq!(
                    find(text, &pattern, caseless),
                    slow(text, &pattern, caseless),
                    "{pattern:?} in {text:?}, caseless: {caseless}"
                );
            }
        }
    }
}

/// The search for long patterns, with short ones too, whose periods and cuts are of every kind.
#[test]
fn the_search_for_long_patterns_finds_the_first_occurrence() {
    let texts: Vec<_> = (0..=12).flat_map(|length| strings(length, 2)).collect();
    for pattern in (1..=7).flat_map(|length| strings(length, 2)) {
        for text in &texts {
            assert_eq!(
                find_long(text, &pattern, |byte| byte),
                slow(text, &pattern, false),
                "{pattern:?} in {text:?}"
            );
        }
        // One letter alone when the case doesn't count.
        for text in texts.iter().take(64) {
            assert_eq!(
                find_long(text, &pattern, |byte| byte.to_ascii_lowercase()),
                slow(text, &pattern, true),
                "{pattern:?} in {text:?}, caseless"
            );
        }
    }
}

#[test]
fn only_ascii_letters_are_alike_in_both_cases() {
    for (text, pattern, found) in [
        (b"x[y{".as_slice(), b"{".as_slice(), Some(3)),
        (b"@`", b"`", Some(1)),
        (b"\xc4\xe4", b"\xe4", Some(1)),
        (b"\x00 ", b" ", Some(1)),
        (b"aaaaaaaaaaaaaaaaZz", b"AAAAAAAAAAzZ", Some(6)),
        (b"aaaaaaaaaaaa[[", b"aaaaaaaaaa{{", None),
    ] {
        assert_eq!(find(text, pattern, true), found, "{pattern:?} in {text:?}");
    }
}

/// How often the search reads a byte grows with the lengths and not with their product.
#[test]
fn a_long_pattern_costs_time_in_proportion_to_the_text() {
    let reads = |text: &[u8], pattern: &[u8]| {
        let count = std::cell::Cell::new(0);
        let fold = |byte| {
            count.set(count.get() + 1);
            byte
        };
        assert_eq!(find_folded(text, pattern, fold), None);
        count.get()
    };
    let text = b"a".repeat(20_000);
    for pattern in [
        [b"b".to_vec(), b"a".repeat(9_999)].concat(),
        [b"a".repeat(9_999), b"b".to_vec()].concat(),
        [b"a".repeat(5_000), b"b".to_vec(), b"a".repeat(4_999)].concat(),
        [b"a".repeat(7), b"b".to_vec()].concat(),
        [b"ab".repeat(5_000), b"b".to_vec()].concat(),
    ] {
        let bytes = text.len() + pattern.len();
        let count = reads(&text, &pattern);
        assert!(count <= 24 * bytes, "{count} reads of {bytes} bytes");
    }
}

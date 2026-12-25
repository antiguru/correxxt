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

/// Texts of every length around the sizes of a block, over few letters, so that the ends of a
/// pattern often occur without the rest of it. `{` and `[` differ in the bit of the case.
#[test]
fn a_short_pattern_is_found_where_it_first_occurs() {
    let mut state = 1u32;
    let mut random = move |below: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        usize::cast_from(state >> 16) % below
    };
    let mut found = [0; 2];
    for letters in [b"aA".as_slice(), b"aAb", b"aAbB{[ \xe1\xc1"] {
        for length in 0..=70 {
            for pattern in (0..=4).chain([9, 10, 11, 12]) {
                for _ in 0..8 {
                    let mut string = |length: usize| -> Vec<u8> {
                        (0..length)
                            .map(|_| letters[random(letters.len())])
                            .collect()
                    };
                    let text = string(length);
                    let pattern = string(pattern);
                    let same = [
                        (find_short::<false>(&text, &pattern), false),
                        (find_short::<true>(&text, &pattern), true),
                    ];
                    for (answer, caseless) in same {
                        assert_eq!(
                            answer,
                            slow(&text, &pattern, caseless),
                            "{pattern:?} in {text:?}, caseless: {caseless}"
                        );
                        found[usize::from(answer.is_some())] += 1;
                    }
                }
            }
        }
    }
    // Both answers are tested.
    assert!(found.iter().all(|count| *count > 1000), "{found:?}");
}

/// One occurrence, at every place of texts of every length.
#[test]
fn the_only_occurrence_is_found_at_every_place() {
    for length in 1..=70 {
        for pattern in [b"X".as_slice(), b"XY", b"XoY", b"XooooooooooY"] {
            for place in 0..=70 {
                let mut text = b"o".repeat(length);
                let Some(part) = text.get_mut(place..place + pattern.len()) else {
                    break;
                };
                part.copy_from_slice(pattern);
                assert_eq!(find_short::<false>(&text, pattern), Some(place));
                let lower = text.to_ascii_lowercase();
                assert_eq!(find_short::<false>(&lower, pattern), None);
                assert_eq!(find_short::<true>(&lower, pattern), Some(place));
            }
        }
    }
}

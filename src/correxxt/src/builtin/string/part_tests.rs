use super::{compare_to_over, insert_bytes, overlay_bytes, split_slices};

/// `length` characters of `text`, with `*` for the missing ones.
fn exactly(text: &str, length: usize) -> String {
    let mut out: String = text.chars().take(length).collect();
    out.extend(std::iter::repeat_n('*', length - out.len()));
    out
}

#[test]
fn insert_and_overlay_join_three_strings() {
    for target in ["", "a", "abcde"] {
        for new in ["", "x", "xyz"] {
            for start in 0..8 {
                for length in [None, Some(0), Some(1), Some(3), Some(5)] {
                    let taken = length.unwrap_or(new.len());
                    let front = format!("{}{}", exactly(target, start), exactly(new, taken));
                    let after = |from: usize| target.get(from..).unwrap_or_default();

                    let mut out = b"kept".to_vec();
                    let (old, put) = (target.as_bytes(), new.as_bytes());
                    insert_bytes(None, &mut out, old, put, start, length, b'*').expect("it fits");
                    let expected = format!("kept{front}{}", after(start));
                    assert_eq!(String::from_utf8_lossy(&out), expected);

                    out.truncate(4);
                    overlay_bytes(None, &mut out, old, put, start, length, b'*').expect("it fits");
                    let expected = format!("kept{front}{}", after(start + taken));
                    assert_eq!(String::from_utf8_lossy(&out), expected);
                }
            }
        }
    }
}

#[test]
fn a_result_past_the_limit_or_past_memory_is_5_0() {
    for (limit, start, length) in [
        (Some(9), 5, 5),
        (Some(9), 0, 10),
        (None, usize::MAX, 1),
        (None, usize::MAX, usize::MAX),
        (None, 1, usize::MAX),
        (None, isize::MAX.unsigned_abs(), isize::MAX.unsigned_abs()),
    ] {
        let mut out = Vec::new();
        for splice in [insert_bytes, overlay_bytes] {
            let raised = splice(limit, &mut out, b"abc", b"x", start, Some(length), b' ')
                .expect_err("that is too long");
            assert_eq!((raised.number, raised.sub), (5, 0));
            assert!(out.is_empty());
        }
    }
    let mut out = Vec::new();
    overlay_bytes(Some(9), &mut out, b"abcdefghi", b"x", 8, None, b' ').expect("9 fit");
    assert_eq!(out, b"abcdefghx");
}

#[test]
fn a_text_is_cut_at_each_whole_separator() {
    let split = |text: &str, separator: &str| -> Vec<String> {
        let parts = split_slices(text.as_bytes(), separator.as_bytes());
        let parts = parts.into_iter();
        parts
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect()
    };
    assert_eq!(split("a--b---c", "--"), ["a", "b", "-c"]);
    assert_eq!(split("--", "--"), [""]);
    assert_eq!(split("----", "--"), ["", ""]);
    assert_eq!(split("---", "--"), ["", "-"]);
    assert_eq!(split("ab", "abc"), ["ab"]);
    assert_eq!(split("ab", ""), ["a", "b"]);
    assert!(split("", "").is_empty() && split("", "-").is_empty());
}

#[test]
fn caseless_comparison_finds_a_difference_at_every_place() {
    for length in [1, 31, 32, 33, 64, 70] {
        let first = "aB".repeat(length).as_bytes()[..length].to_vec();
        let same = first.to_ascii_lowercase();
        let order = |second: &[u8]| compare_to_over(&first, second, 1, usize::MAX, true);
        assert_eq!(order(&same), 0);
        assert_eq!(
            compare_to_over(&first, &same, 1, length, false),
            if length > 1 { -1 } else { 0 }
        );
        assert_eq!(order(&same[..length - 1]), 1);
        assert_eq!(order(&[&same[..], b"\0"].concat()), -1);
        for at in 0..length {
            let mut second = same.clone();
            // `_` comes after every letter that counts as its capital.
            second[at] = b'_';
            assert_eq!(order(&second), -1);
            assert_eq!(compare_to_over(&second, &first, at + 1, 1, true), 1);
            assert_eq!(compare_to_over(&second, &first, 1, at, true), 0);
        }
    }
}

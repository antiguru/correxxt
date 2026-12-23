use super::{delword_bytes, subword_range, word_slices};

#[test]
fn a_run_of_words_is_taken_or_deleted_as_its_words_say() {
    let pieces: [&[u8]; 4] = [b"a", b"bcdefghij", b" ", b"\t  "];
    let mut texts = vec![Vec::new()];
    let mut start = 0;
    for _ in 0..6 {
        let end = texts.len();
        for at in start..end {
            for piece in pieces {
                texts.push([&texts[at][..], piece].concat());
            }
        }
        start = end;
    }
    for text in &texts {
        let words = word_slices(text);
        for position in 1..=words.len() + 2 {
            for count in [None, Some(0), Some(1), Some(2), Some(7), Some(usize::MAX)] {
                let selected = words.iter().skip(position - 1);
                let selected: Vec<_> = selected.take(count.unwrap_or(usize::MAX)).collect();
                let range = subword_range(text, position, count);
                assert_eq!(
                    word_slices(&text[range.clone()]),
                    selected.iter().map(|word| **word).collect::<Vec<_>>()
                );
                let blank = |byte: Option<&u8>| byte.is_none_or(|byte| b" \t".contains(byte));
                let mut left = text.clone();
                delword_bytes(&mut left, position, count);
                if selected.is_empty() {
                    assert!(range.is_empty());
                    assert_eq!(left, *text);
                    continue;
                }
                assert!(!blank(text.get(range.start)) && !blank(text.get(range.end - 1)));
                // What is left is the text before the run and the text from the next word on.
                let after = &text[range.end..];
                let blanks = after.iter().take_while(|byte| blank(Some(byte))).count();
                assert_eq!(left, [&text[..range.start], &after[blanks..]].concat());
            }
        }
    }
}

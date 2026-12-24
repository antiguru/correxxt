use super::*;

const TEXT: &[u8] = b"abcdefghij";

/// The piece of a single target before each of `steps`, and the cursor after them.
fn walk(steps: &[Step]) -> (Vec<&'static [u8]>, Cursor) {
    let mut cursor = Cursor::new(TEXT.len());
    let pieces = steps
        .iter()
        .map(|step| {
            cursor.go(*step);
            &TEXT[cursor.rest()]
        })
        .collect();
    (pieces, cursor)
}

const HUGE: usize = usize::MAX;

/// A number that no string reaches puts the point at an end of the string and never past it.
#[test]
fn the_greatest_numbers_stay_in_the_string() {
    for (steps, pieces) in [
        (
            [Step::At(HUGE), Step::Forward(HUGE), Step::Backward(HUGE)],
            [TEXT, b"", b""],
        ),
        (
            [Step::At(4), Step::Forward(HUGE), Step::LengthBackward(HUGE)],
            [b"abc".as_slice(), b"defghij", TEXT],
        ),
        (
            [Step::At(4), Step::LengthForward(HUGE), Step::At(2)],
            [b"abc", b"defghij", b""],
        ),
        (
            [Step::At(4), Step::Backward(HUGE), Step::Rest],
            [b"abc", b"defghij", TEXT],
        ),
    ] {
        assert_eq!(walk(&steps).0, pieces, "{steps:?}");
    }
}

/// Every place that a cursor can come to in three steps, and what each further step does there.
#[test]
fn a_restored_cursor_goes_on_like_the_one_that_was_left() {
    let numbers = [0, 1, 3, 6, 11, HUGE];
    let steps: Vec<Step> = numbers
        .into_iter()
        .flat_map(|number| {
            [
                Step::At(number),
                Step::Forward(number),
                Step::Backward(number),
                Step::LengthForward(number),
                Step::LengthBackward(number),
            ]
        })
        .chain([Step::Rest])
        .collect();
    let text = b"ab  cd ef,";
    for first in &steps {
        for second in &steps {
            for pattern in [b"".as_slice(), b"b  ", b",", b"zz"] {
                let mut left = Cursor::new(text.len());
                left.go(*first);
                left.find(text, pattern, false);
                left.go(*second);
                let mut taken = Cursor::new(text.len());
                taken.restore_between(left.between());
                left.word(text);
                let within = left.within();
                assert!(
                    left.between()
                        .into_iter()
                        .chain(within)
                        .all(|held| held <= text.len())
                );
                taken.restore_within(within);
                assert_eq!(left.word(text), taken.word(text));
                assert_eq!(left.rest(), taken.rest());
                for next in &steps {
                    let mut again = Cursor::new(text.len());
                    again.restore_between(left.between());
                    let mut on = Cursor::new(text.len());
                    on.restore_between(taken.between());
                    again.go(*next);
                    on.go(*next);
                    assert_eq!(again.rest(), on.rest());
                }
            }
        }
    }
}

/// The restored places say where the string that was found begins and ends: `+0` counts from the
/// one, and the next piece starts at the other.
#[test]
fn between_keeps_both_ends_of_a_match() {
    let mut cursor = Cursor::new(TEXT.len());
    cursor.find(TEXT, b"cd", false);
    let held = cursor.between();
    let mut restored = Cursor::new(TEXT.len());
    restored.restore_between(held);
    restored.go(Step::Rest);
    assert_eq!(&TEXT[restored.rest()], b"efghij");
    restored.restore_between(held);
    restored.go(Step::Forward(1));
    assert_eq!(&TEXT[restored.rest()], b"c");
}

/// `parse.templates.words`: a word takes one whitespace character after it along, and a line feed
/// is none.
#[test]
fn words_and_the_rest() {
    let text = b" \tab\t cd\nef  ";
    let mut cursor = Cursor::new(text.len());
    cursor.go(Step::Rest);
    assert_eq!(&text[cursor.word(text)], b"ab");
    assert_eq!(&text[cursor.word(text)], b"cd\nef");
    assert_eq!(&text[cursor.rest()], b" ");
    assert!(cursor.word(text).is_empty());
    assert!(cursor.rest().is_empty());
}

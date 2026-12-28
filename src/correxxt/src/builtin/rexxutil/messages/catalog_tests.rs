use std::fs::File;
use std::io::Write as _;

use super::{Locale, MAGIC, Refusal, linux_message as message};

/// A catalog. Each entry is a set as the table counts it, a number and an offset.
struct Made {
    buckets: u32,
    planes: u32,
    entries: Vec<(u32, u32, u32)>,
    texts: Vec<u8>,
}

impl Made {
    fn new(buckets: u32, planes: u32) -> Made {
        let size = usize::try_from(buckets * planes).expect("a small table");
        Made {
            buckets,
            planes,
            entries: vec![(0, 0, 0); size],
            texts: Vec::new(),
        }
    }

    /// Puts a message into the entry `at` of the table, whether it belongs there or not.
    fn put(&mut self, at: usize, set: u32, number: u32, text: &[u8]) {
        let offset = u32::try_from(self.texts.len()).expect("small texts");
        self.entries[at] = (set + 1, number, offset);
        self.texts.extend_from_slice(text);
        self.texts.push(0);
    }

    fn bytes(&self, swapped_header: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        for word in [MAGIC, self.buckets, self.planes] {
            let word = if swapped_header {
                word.swap_bytes()
            } else {
                word
            };
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
        for to_bytes in [u32::to_le_bytes, u32::to_be_bytes] {
            for (set, number, offset) in &self.entries {
                for word in [set, number, offset] {
                    bytes.extend_from_slice(&to_bytes(*word));
                }
            }
        }
        bytes.extend_from_slice(&self.texts);
        bytes
    }
}

/// An open file with these bytes and no name.
fn file(bytes: &[u8]) -> File {
    use std::hash::BuildHasher as _;
    let unique = std::hash::RandomState::new().hash_one(std::process::id());
    let path = std::env::temp_dir().join(format!("rexxutil-catalog-{unique:016x}"));
    let mut options = File::options();
    let options = options.read(true).write(true).create_new(true);
    let mut file = options.open(&path).expect("a new file");
    file.write_all(bytes).expect("written");
    std::fs::remove_file(&path).expect("the name goes");
    file
}

/// A message of the second plane, one of another bucket's, and both byte orders of the first words.
#[test]
fn a_message_is_in_its_bucket_in_any_plane() {
    let mut made = Made::new(5, 3);
    // Set 1 counts as 2 in the table: 2 * 4 % 5 is 3.
    made.put(3, 7, 7, b"another");
    made.put(5 + 3, 1, 4, b"second plane");
    made.put(5 + 4, 1, 6, b"wrong bucket");
    made.put(10 + 3, 1, 4, b"third plane");
    made.put(0, 4, 1, b"");
    for swapped in [false, true] {
        let file = file(&made.bytes(swapped));
        assert_eq!(message(&file, 1, 4), Ok(b"second plane".to_vec()));
        for (set, number) in [(1, 6), (4, 1), (1, 9), (0, 4), (-1, 4), (1, 0), (1, -4)] {
            let answer = message(&file, set, number);
            assert_eq!(answer, Err(Refusal::NoMessage), "{set} {number}");
        }
    }
}

/// The product of the two numbers is not cut to 32 bits.
#[test]
fn the_numbers_can_be_any() {
    let mut made = Made::new(7, 1);
    // 2^31 * 3 % 7 is 6, and what 32 bits hold of the product gives 2.
    made.put(6, i32::MAX.unsigned_abs(), 3, b"far");
    let file = file(&made.bytes(false));
    assert_eq!(message(&file, i32::MAX, 3), Ok(b"far".to_vec()));
}

/// A long message comes in pieces, and a table with more entries than are read at once in several.
#[test]
fn long_messages_and_long_tables_are_read_whole() {
    let mut made = Made::new(4_099, 3);
    for length in [255, 256, 257, 511, 512, 513, 100_000] {
        let number = u32::try_from(length).expect("a small number");
        let bucket = (2 * length) % 4_099;
        made.put(2 * 4_099 + bucket, 1, number, &vec![b'x'; length]);
    }
    let file = file(&made.bytes(false));
    for length in [255, 256, 257, 511, 512, 513, 100_000] {
        let number = i32::try_from(length).expect("a small number");
        assert_eq!(message(&file, 1, number), Ok(vec![b'x'; length]));
    }
}

/// Whatever is in the file, there is an answer. Every byte before the messages is set to a few values, and
/// the file is cut at every length.
#[test]
fn any_damage_has_an_answer() {
    let mut made = Made::new(3, 1);
    made.put(2, 1, 1, b"one");
    made.put(1, 1, 2, b"two");
    let sound = made.bytes(false);
    let messages = sound.len() - made.texts.len();
    let (mut refused, mut found) = (0, 0);
    let mut count = |bytes: &[u8]| match message(&file(bytes), 1, 1) {
        Ok(text) => found += usize::from(text == b"one"),
        Err(_) => refused += 1,
    };
    for at in 0..messages {
        for value in [0, 1, 0x7F, 0x80, 0xFF] {
            let mut bytes = sound.clone();
            bytes[at] = value;
            count(&bytes);
        }
    }
    assert!(refused > 0 && found > 0, "{refused} {found}");
    for length in 0..sound.len() {
        let answer = message(&file(&sound[..length]), 1, 1);
        // A cut after the first message leaves an entry without its text.
        let expected = if length < 12 {
            Refusal::NoCatalog
        } else {
            Refusal::Damaged
        };
        assert_eq!(answer, Err(expected), "{length}");
    }
}

/// Sizes that no memory holds, in a file that says that it is that long.
#[test]
fn nothing_is_reserved_for_the_sizes_in_the_file() {
    let mut bytes = Vec::new();
    for word in [MAGIC, u32::MAX, u32::MAX] {
        bytes.extend_from_slice(&word.to_ne_bytes());
    }
    let long = file(&bytes);
    assert_eq!(message(&long, 1, 1), Err(Refusal::Damaged));
    if long.set_len(1 << 42).is_ok() {
        assert_eq!(message(&long, 1, 1), Err(Refusal::Damaged));
    }
}

#[test]
fn a_pattern_is_filled_from_the_locale() {
    let filled = |lang: &str, pattern: &str| {
        let path = Locale::new(Some(lang.as_bytes())).fill(pattern.as_bytes(), b"n")?;
        Some(String::from_utf8(path).expect("ASCII in, ASCII out"))
    };
    let every = "%N|%L|%l|%t|%c|%%";
    for (lang, path) in [
        ("de_CH.UTF-8", "n|de_CH.UTF-8|de|CH|UTF-8|%"),
        ("de", "n|de|de|||%"),
        ("de_", "n|de_|de|||%"),
        ("de.", "n|de.|de|||%"),
        ("de.A_B.C", "n|de.A_B.C|de||A_B.C|%"),
        ("de_CH@x.Y@z", "n|de_CH@x.Y@z|de|CH@x|Y@z|%"),
        ("de@euro", "n|de@euro|de@euro|||%"),
        ("", "n|C|C|||%"),
    ] {
        assert_eq!(filled(lang, every).as_deref(), Some(path), "{lang}");
    }
    assert_eq!(filled("C", "").as_deref(), Some("n"));
    assert_eq!(filled("C", "%n"), None);
    assert_eq!(filled("C", "/a/%N%"), None);
}

/// Where `LANG` starts with a slash, so does the path of a pattern that starts with `%L`.
#[cfg(unix)]
#[test]
fn the_filled_path_decides_whether_the_current_directory_counts() {
    let mut surroundings = super::Surroundings {
        current_directory: b"/none/such",
        nlspath: Some(b"%L/%N"),
        lang: Some(b"/dev"),
    };
    assert!(surroundings.open(b"null").is_some());
    surroundings.lang = Some(b"dev");
    assert!(surroundings.open(b"null").is_none());
    surroundings.current_directory = b"/";
    assert!(surroundings.open(b"null").is_some());
}

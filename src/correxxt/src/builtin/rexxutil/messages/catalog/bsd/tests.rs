use std::fs::File;
use std::io::Write as _;

use super::{HEADER, MAGIC, MESSAGE, Refusal, SET, message};

/// A set of a catalog: its number, whether it is invalid, and its messages, each a number, whether
/// it is invalid, and a text.
struct Set {
    number: i32,
    invalid: bool,
    messages: Vec<(i32, bool, &'static [u8])>,
}

/// The bytes of a catalog with `sets`, laid out as the header, the sets, each set's table and then
/// each set's texts, so that the texts of the last set end the file.
fn catalog(sets: &[Set]) -> Vec<u8> {
    let count = i32::try_from(sets.iter().filter(|set| !set.invalid).count()).expect("few");
    let tables = HEADER + SET * sets.len();
    let mut texts_at = tables
        + sets
            .iter()
            .map(|set| MESSAGE * set.messages.len())
            .sum::<usize>();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    for word in [1, 0, 0, count] {
        bytes.extend_from_slice(&i32::to_be_bytes(word));
    }
    bytes.extend_from_slice(&u64::to_be_bytes(u64::try_from(HEADER).expect("small")));
    let mut table_at = tables;
    let mut layout = Vec::new();
    for (index, set) in sets.iter().enumerate() {
        let length: usize = set.messages.iter().map(|(_, _, text)| text.len() + 1).sum();
        let next = HEADER + SET * (index + 1);
        bytes.extend_from_slice(&i32::to_be_bytes(set.number));
        for offset in [next, table_at, texts_at] {
            bytes.extend_from_slice(&u64::to_be_bytes(u64::try_from(offset).expect("small")));
        }
        for word in [length, set.messages.len(), usize::from(set.invalid)] {
            bytes.extend_from_slice(&i32::to_be_bytes(i32::try_from(word).expect("small")));
        }
        layout.push(length);
        table_at += MESSAGE * set.messages.len();
        texts_at += length;
    }
    for set in sets {
        let mut offset = 0;
        for (number, invalid, text) in &set.messages {
            bytes.extend_from_slice(&i32::to_be_bytes(*number));
            bytes.extend_from_slice(&u64::to_be_bytes(offset));
            bytes.extend_from_slice(&i32::to_be_bytes(i32::from(*invalid)));
            offset += u64::try_from(text.len() + 1).expect("small");
        }
    }
    for set in sets {
        for (_, _, text) in &set.messages {
            bytes.extend_from_slice(text);
            bytes.push(0);
        }
    }
    bytes
}

fn file(bytes: &[u8]) -> File {
    use std::hash::BuildHasher as _;
    let unique = std::hash::RandomState::new().hash_one(std::process::id());
    let path = std::env::temp_dir().join(format!("rexxutil-bsd-catalog-{unique:016x}"));
    let mut options = File::options();
    let options = options.read(true).write(true).create_new(true);
    let mut file = options.open(&path).expect("a new file");
    file.write_all(bytes).expect("written");
    std::fs::remove_file(&path).expect("the name goes");
    file
}

fn two_sets() -> Vec<Set> {
    vec![
        Set {
            number: 1,
            invalid: false,
            messages: vec![
                (1, false, b"one"),
                (2, true, b"hidden"),
                (3, false, b"three"),
            ],
        },
        Set {
            number: 4,
            invalid: true,
            messages: vec![(1, false, b"gone")],
        },
        Set {
            number: 7,
            invalid: false,
            messages: vec![(2, false, b""), (5, false, b"seven five")],
        },
    ]
}

/// A message is found in its set, and an invalid set or message, a missing one, an empty one and
/// numbers below 1 are not.
// spec: util.sysgetmessage.macos
#[test]
fn a_message_is_found_in_its_set() {
    let catalog = file(&catalog(&two_sets()));
    assert_eq!(message(&catalog, 1, 3), Ok(b"three".to_vec()));
    assert_eq!(message(&catalog, 7, 5), Ok(b"seven five".to_vec()));
    for (set, number) in [
        (1, 2),
        (4, 1),
        (1, 4),
        (2, 1),
        (0, 1),
        (1, 0),
        (-1, 1),
        (7, 2),
    ] {
        assert_eq!(
            message(&catalog, set, number),
            Err(Refusal::NoMessage),
            "{set} {number}"
        );
    }
}

/// A file cut anywhere is refused: short of the header or of the chain of sets it is no catalog, and
/// after that the last message loses bytes that it needs and is not found. A changed byte anywhere
/// gives an answer.
#[test]
fn any_damage_has_an_answer() {
    let sound = catalog(&two_sets());
    for length in 0..sound.len() {
        let expected = if length < HEADER + 3 * SET {
            Refusal::NoCatalog
        } else {
            Refusal::NoMessage
        };
        assert_eq!(
            message(&file(&sound[..length]), 7, 5),
            Err(expected),
            "{length}"
        );
    }
    let (mut refused, mut found) = (0, 0);
    for at in 0..sound.len() {
        for value in [0, 1, 0x7F, 0x80, 0xFF] {
            let mut bytes = sound.clone();
            bytes[at] = value;
            match message(&file(&bytes), 7, 5) {
                Ok(text) => found += usize::from(text == b"seven five"),
                Err(_) => refused += 1,
            }
        }
    }
    assert!(refused > 0 && found > 0, "{refused} {found}");
    let mut wrong = sound.clone();
    wrong[..MAGIC.len()].copy_from_slice(b"*nazgu1*");
    assert_eq!(message(&file(&wrong), 1, 1), Err(Refusal::NoCatalog));
}

/// Counts that no file holds, and a chain of sets that loops, end in a refusal and reserve nothing.
#[test]
fn nothing_is_reserved_for_the_counts_in_the_file() {
    let sound = catalog(&two_sets());
    let mut looping = sound.clone();
    looping[20..24].copy_from_slice(&i32::to_be_bytes(i32::MAX));
    let first_next = HEADER + 4;
    looping[first_next..first_next + 8].copy_from_slice(&u64::to_be_bytes(32));
    assert_eq!(message(&file(&looping), 1, 1), Err(Refusal::NoCatalog));
    let mut many = sound;
    let count = HEADER + SET * 2 + 32;
    many[count..count + 4].copy_from_slice(&i32::to_be_bytes(i32::MAX));
    assert_eq!(message(&file(&many), 7, 5), Err(Refusal::NoMessage));
}

/// A catalog that the system's own `gencat` makes gives the messages of its source.
#[cfg(target_vendor = "apple")]
#[test]
fn a_catalog_that_gencat_makes_gives_its_messages() {
    let dir = std::env::temp_dir().join(format!("rexxutil-gencat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory is made");
    let source = dir.join("m.msg");
    std::fs::write(
        &source,
        "$set 1\n1 first\n3 third one\n$set 4\n2 fourth two\n",
    )
    .expect("written");
    let made = dir.join("m.cat");
    let status = std::process::Command::new("gencat")
        .arg(&made)
        .arg(&source)
        .status()
        .expect("gencat runs");
    assert!(status.success());
    let catalog = File::open(&made).expect("the catalog opens");
    let answers = [(1, 1), (1, 3), (4, 2), (1, 2), (2, 1)]
        .map(|(set, number)| message(&catalog, set, number));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        answers,
        [
            Ok(b"first".to_vec()),
            Ok(b"third one".to_vec()),
            Ok(b"fourth two".to_vec()),
            Err(Refusal::NoMessage),
            Err(Refusal::NoMessage),
        ]
    );
}

/// The catalog that macOS's `gencat` made of `$set 1`, `1 first`, `$set 4` and `2 fourth two`.
const MADE_BY_GENCAT: &[u8] = &[
    0x2a, 0x6e, 0x61, 0x7a, 0x67, 0x75, 0x6c, 0x2a, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5e, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x4e, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x48, 0x00, 0x00, 0x00, 0x06,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x66, 0x69, 0x72, 0x73, 0x74, 0x00, 0x00, 0x00,
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x91, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x86, 0x00, 0x00, 0x00, 0x0b, 0x00, 0x00,
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x66, 0x6f, 0x75, 0x72, 0x74, 0x68, 0x20, 0x74, 0x77, 0x6f,
    0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00,
];

/// The catalog that macOS's `gencat` made of a source with quoted text, escapes, a continued line,
/// an empty message, gaps in the numbers and UTF-8.
const WIDE_MADE_BY_GENCAT: &[u8] = &[
    0x2a, 0x6e, 0x61, 0x7a, 0x67, 0x75, 0x6c, 0x2a, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x6f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x48, 0x00, 0x00, 0x00, 0x27,
    0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x61, 0x09, 0x62, 0x0a, 0x00, 0x62, 0x61, 0x63,
    0x6b, 0x5c, 0x73, 0x6c, 0x61, 0x73, 0x68, 0x20, 0x41, 0x20, 0x22, 0x71, 0x22, 0x00, 0x74, 0x77,
    0x6f, 0x20, 0x6c, 0x69, 0x6e, 0x65, 0x73, 0x00, 0x00, 0x70, 0x6c, 0x61, 0x69, 0x6e, 0x00, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x1f, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe7, 0x00, 0x00, 0x00, 0x18, 0x00,
    0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x63, 0x61, 0x66, 0xc3, 0xa9, 0x20, 0x25, 0x31, 0x20,
    0x61, 0x6e, 0x64, 0x20, 0x25, 0x32, 0x00, 0x68, 0x75, 0x6e, 0x64, 0x72, 0x65, 0x64, 0x00, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xc8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x01, 0x4c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x47, 0x00, 0x00, 0x00, 0x05, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x6c, 0x61, 0x73, 0x74, 0x00, 0x00, 0x00, 0x00, 0x09,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// **Catalogs that macOS's `gencat` made give ooRexx's answers there**: each message of both, the
/// empty message 5 of set 1 as not found, and for the first catalog cut short, a catalog not found up to
/// its second set and a message of that set not found once only its table is cut
/// (engine-comparison/macos-message-catalogs.md).
// spec: util.sysgetmessage.macos
#[test]
fn catalogs_that_gencat_made_give_oorexx_s_answers() {
    let made = file(MADE_BY_GENCAT);
    assert_eq!(message(&made, 1, 1), Ok(b"first".to_vec()));
    assert_eq!(message(&made, 4, 2), Ok(b"fourth two".to_vec()));
    assert_eq!(message(&made, 1, 2), Err(Refusal::NoMessage));
    for length in [0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 80] {
        let cut = file(&MADE_BY_GENCAT[..length]);
        for (set, number) in [(1, 1), (4, 2)] {
            assert_eq!(
                message(&cut, set, number),
                Err(Refusal::NoCatalog),
                "{length}"
            );
        }
    }
    for length in [148, 160] {
        let cut = file(&MADE_BY_GENCAT[..length]);
        assert_eq!(message(&cut, 1, 1), Ok(b"first".to_vec()), "{length}");
        assert_eq!(message(&cut, 4, 2), Err(Refusal::NoMessage), "{length}");
    }
    let wide = file(WIDE_MADE_BY_GENCAT);
    let found: [(i32, i32, &[u8]); 7] = [
        (1, 1, b"a\tb\n"),
        (1, 2, b"back\\slash A \"q\""),
        (1, 3, b"two lines"),
        (1, 7, b"plain"),
        (3, 1, "caf\u{e9} %1 and %2".as_bytes()),
        (3, 100, b"hundred"),
        (200, 9, b"last"),
    ];
    for (set, number, text) in found {
        assert_eq!(
            message(&wide, set, number),
            Ok(text.to_vec()),
            "{set} {number}"
        );
    }
    for (set, number) in [(1, 4), (1, 5), (1, 6), (1, 8), (2, 1), (3, 2), (201, 1)] {
        assert_eq!(
            message(&wide, set, number),
            Err(Refusal::NoMessage),
            "{set} {number}"
        );
    }
}

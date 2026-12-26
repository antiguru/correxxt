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

/// A message is found in its set, and an invalid set or message, a missing one and numbers below 1
/// are not.
// spec: util.sysgetmessage.macos
#[test]
fn a_message_is_found_in_its_set() {
    let catalog = file(&catalog(&two_sets()));
    assert_eq!(message(&catalog, 1, 3), Ok(b"three".to_vec()));
    assert_eq!(message(&catalog, 7, 5), Ok(b"seven five".to_vec()));
    assert_eq!(message(&catalog, 7, 2), Ok(Vec::new()));
    for (set, number) in [(1, 2), (4, 1), (1, 4), (2, 1), (0, 1), (1, 0), (-1, 1)] {
        assert_eq!(
            message(&catalog, set, number),
            Err(Refusal::NoMessage),
            "{set} {number}"
        );
    }
}

/// A file cut anywhere is refused: short of the header it is no catalog, and after it the last
/// message loses bytes that it needs. A changed byte anywhere gives an answer.
#[test]
fn any_damage_has_an_answer() {
    let sound = catalog(&two_sets());
    for length in 0..sound.len() {
        let expected = if length < HEADER {
            Refusal::NoCatalog
        } else {
            Refusal::Damaged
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
    assert_eq!(message(&file(&looping), 1, 1), Err(Refusal::Damaged));
    let mut many = sound;
    let count = HEADER + SET * 2 + 32;
    many[count..count + 4].copy_from_slice(&i32::to_be_bytes(i32::MAX));
    assert_eq!(message(&file(&many), 7, 5), Err(Refusal::Damaged));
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

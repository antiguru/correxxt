use super::*;

/// The options that `text` holds, or `None` where they are refused.
fn open(text: &str) -> Option<OpenOptions> {
    OpenOptions::parse(text.as_bytes()).ok()
}

fn seek(text: &str) -> Option<SeekOptions> {
    SeekOptions::parse(text.as_bytes()).ok()
}

/// `r[bif.stream.open.result]`, `r[bif.stream.open.mode]` and `r[bif.stream.open.binary]`: every
/// word at its shortest is the word in full, and one letter less is no word.
#[test]
fn an_open_word_may_be_shortened_as_far_as_its_rule_says() {
    for (full, least) in [
        ("read", "rea"),
        ("write", "w"),
        ("both", "bo"),
        ("append", "ap"),
        ("replace", "rep"),
        ("shared", "shared"),
        ("shareread", "sharer"),
        ("sharewrite", "sharew"),
        ("nobuffer", "nob"),
        ("binary", "bi"),
        ("binary reclength 7", "binary rec 7"),
    ] {
        assert!(open(full).is_some(), "{full}");
        assert_eq!(open(least), open(full), "{least}");
        assert_eq!(open(&full.to_uppercase()), open(full), "{full} in capitals");
    }
    for short in [
        "re",
        "b",
        "a",
        "share",
        "no",
        "binary re 7",
        "reads",
        "binary reclengths 7",
    ] {
        assert_eq!(open(short), None, "{short}");
    }
}

#[test]
fn open_refuses_words_that_do_not_go_together() {
    for text in [
        "read write",
        "read read",
        "read append",
        "replace read",
        "append replace",
        "shared sharer",
        "nobuffer nobuffer",
        "binary binary",
        "reclength 4",
        "reclength 4 binary",
        "binary reclength",
        "binary reclength 0",
        "binary reclength +4",
        "binary reclength 4 reclength 4",
        "binary reclength 18446744073709551616",
        "binary replace",
    ] {
        assert_eq!(open(text), None, "{text}");
    }
    let records = |text| open(text).and_then(|options| options.records);
    assert_eq!(records("binary"), Some(Records::AsTheFile));
    assert_eq!(records("replace\tbi  rec 04 "), Some(Records::Of(4)));
    assert_eq!(
        records("binary reclength 18446744073709551615"),
        Some(Records::Of(u64::MAX))
    );
}

/// `r[bif.stream.handle]`
#[test]
fn a_handle_refuses_what_its_descriptor_settled() {
    for text in ["append", "write replace", "shared", "sharer", "x"] {
        assert!(
            OpenOptions::parse_for_handle(text.as_bytes()).is_err(),
            "{text}"
        );
    }
    assert!(OpenOptions::parse_for_handle(b"read nobuffer binary reclength 2").is_ok());
}

/// `r[bif.stream.seek]`: a prefix is a word by itself wherever it stands.
#[test]
fn a_seek_prefix_stands_anywhere() {
    let expected = Some(SeekOptions {
        origin: Origin::Back,
        offset: Some(3),
        side: Some(Side::Read),
        unit: Unit::Line,
    });
    for text in ["-3 read line", "read-3 line", "l r 3-", "line read-\t003"] {
        assert_eq!(seek(text), expected, "{text}");
    }
    for text in [
        "3read",
        "read3",
        "=3=",
        "+-3",
        "3 3",
        "3 read write",
        "3 char line",
        "3 read r",
        "3.0",
        "0x3",
        "9223372036854775808",
        "3 sys",
    ] {
        assert_eq!(seek(text), None, "{text}");
    }
    assert_eq!(seek("read =").map(|options| options.offset), Some(None));
}

/// `r[bif.stream.query.position]`
#[test]
fn sys_is_asked_for_alone() {
    let query = |text: &str| PositionQuery::parse(text.as_bytes()).ok();
    assert_eq!(query("sys"), Some(PositionQuery::Host));
    assert_eq!(query(""), Some(PositionQuery::Own(None, Unit::Char)));
    assert_eq!(
        query("l w"),
        Some(PositionQuery::Own(Some(Side::Write), Unit::Line))
    );
    for text in ["sys read", "line sys", "sys sys", "read=", "1"] {
        assert_eq!(query(text), None, "{text}");
    }
}

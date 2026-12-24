use super::{SymbolKind, classify, grouped};

/// [`classify`]'s rules, by a walk over the text that keeps to their words.
fn kind_by_the_rules(text: &str) -> SymbolKind {
    let allowed = |c: char| c.is_ascii_alphanumeric() || ".!?_".contains(c);
    let number = {
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(at) => (&text[..at], Some(&text[at + 1..])),
            None => (text, None),
        };
        let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
        let whole = digits(&mantissa.replacen('.', "", 1));
        whole && exponent.is_none_or(|text| digits(text.strip_prefix(['+', '-']).unwrap_or(text)))
    };
    if number {
        return SymbolKind::Numeric;
    }
    if text.is_empty() || !text.chars().all(allowed) {
        return SymbolKind::Bad;
    }
    if text == "." {
        return SymbolKind::LiteralDot;
    }
    if text.starts_with(|c: char| c == '.' || c.is_ascii_digit()) {
        return SymbolKind::Literal;
    }
    match text.split_once('.') {
        None => SymbolKind::Name,
        Some((_, "")) => SymbolKind::Stem,
        Some(_) => SymbolKind::CompoundName,
    }
}

#[test]
fn every_short_text_has_the_kind_that_the_rules_give() {
    let mut texts = vec![String::new()];
    let mut start = 0;
    for _ in 0..5 {
        let end = texts.len();
        for at in start..end {
            for letter in "1.eEa+-_ ".chars() {
                texts.push(format!("{}{letter}", texts[at]));
            }
        }
        start = end;
    }
    for text in &texts {
        assert_eq!(
            classify(text.as_bytes()),
            kind_by_the_rules(text),
            "{text:?}"
        );
    }
}

#[test]
fn the_limit_of_250_counts_every_character() {
    for (piece, rest, kind) in [
        ("a", "", SymbolKind::Name),
        ("a", ".", SymbolKind::Stem),
        ("1", "", SymbolKind::Numeric),
        ("1", "E+5", SymbolKind::Numeric),
        ("", "", SymbolKind::Literal),
    ] {
        let fill = if piece.is_empty() { "." } else { piece };
        let text = format!("{}{rest}", fill.repeat(250 - rest.len()));
        assert_eq!(classify(text.as_bytes()), kind, "{text}");
        assert_eq!(
            classify(format!("{fill}{text}").as_bytes()),
            SymbolKind::Bad
        );
    }
}

#[test]
fn no_byte_but_the_symbol_characters_is_in_a_symbol() {
    for byte in 0..=u8::MAX {
        let allowed = byte.is_ascii_alphanumeric() || b".!?_".contains(&byte);
        assert_eq!(
            classify(&[b'a', byte]) != SymbolKind::Bad,
            allowed,
            "{byte}"
        );
        assert_eq!(classify(&[byte]) != SymbolKind::Bad, allowed, "{byte}");
    }
}

#[test]
fn a_gap_needs_whole_units_after_it() {
    let hex = |text: &str| grouped(text.as_bytes(), |byte| byte.is_ascii_hexdigit(), 2);
    for good in ["a", "abc", "a bc", "abc de", "a bc \t de", "a bcde f0"] {
        assert!(hex(good), "{good:?}");
    }
    for bad in [
        "ab c", "a b", "a b cd", "a bc d", "ab cde f", " ab", "ab ", " ", "a\nbc", "ag",
    ] {
        assert!(!hex(bad), "{bad:?}");
    }
}

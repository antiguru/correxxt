use super::{Channel, Feature, Features, collect};
use crate::{ProgramSource, SourceKind, scan};

fn collected(text: &str, channel: Channel) -> Features {
    let source = ProgramSource::new(text.as_bytes().to_vec(), SourceKind::Program);
    let scanned = scan(&source).expect("scans");
    collect(&scanned.tokens, &scanned.symbols, scanned.keywords, channel)
}

#[test]
fn collect_finds_a_name_on_any_options_directive() {
    for text in [
        "say 1\n::options experimental unicode_literals\n",
        "::options digits 9\n::options digits 8 experimental Unicode_Literals\n",
        "::routine r\n  return 1\n::options experimental unicode_literals\n",
        "::options experimental bogus experimental unicode_literals\n",
        "::options experimental unicode_literals ; say 1\n",
    ] {
        assert!(
            collected(text, Channel::Nightly).contains(Feature::UnicodeLiterals),
            "{text:?}"
        );
    }
    for text in [
        "say 1\n",
        "::options experimental\n",
        "::options experimental bogus\n",
        "::options digits 9\n",
        "say experimental unicode_literals\n",
        "::routine experimental unicode_literals\n",
        // EXPERIMENTAL as the value of another option is no keyword.
        "::options trace experimental unicode_literals\n",
        "::options novalue experimental unicode_literals\n",
        "::options digits experimental unicode_literals\n",
    ] {
        assert_eq!(
            collected(text, Channel::Nightly),
            Features::default(),
            "{text:?}"
        );
    }
}

#[test]
fn collect_is_empty_on_stable() {
    assert_eq!(
        collected("::options experimental unicode_literals\n", Channel::Stable),
        Features::default()
    );
}

#[test]
fn from_name_ignores_case() {
    for name in ["UNICODE_LITERALS", "unicode_literals", "Unicode_Literals"] {
        assert_eq!(
            Feature::from_name(name.as_bytes()),
            Some(Feature::UnicodeLiterals)
        );
    }
    assert_eq!(Feature::from_name(b"unicode_literalz"), None);
    assert_eq!(Feature::from_name(b""), None);
}

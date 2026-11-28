//! The experimental language features, and which of them a package enabled
//! (`docs/design/experimental.md`).

use crate::token::{Keywords, SymbolTable, Tag, Token, TokenKind};

/// Whether this is a nightly build, the only one that accepts `::OPTIONS
/// EXPERIMENTAL`. This is the one place the build's channel is decided: every
/// other site asks a package's [`Features`], so the code of a feature is
/// compiled into both builds and only the gate differs.
pub const NIGHTLY: bool = cfg!(feature = "nightly");

/// The release channel a parse runs on. A parameter of the checks that depend
/// on it, so a test can read the stable refusal on a nightly build.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Stable,
    Nightly,
}

/// The channel of this build.
pub(crate) const CHANNEL: Channel = if NIGHTLY {
    Channel::Nightly
} else {
    Channel::Stable
};

/// One experimental language feature, named by `::OPTIONS EXPERIMENTAL`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Feature {
    /// The codepoint literal `"1F3B7"U`.
    UnicodeLiterals,
}

impl Feature {
    /// The feature `name` spells, in any case.
    pub fn from_name(name: &[u8]) -> Option<Feature> {
        const NAMES: [(&[u8], Feature); 1] = [(b"UNICODE_LITERALS", Feature::UnicodeLiterals)];
        NAMES
            .iter()
            .find(|(spelling, _)| spelling.eq_ignore_ascii_case(name))
            .map(|&(_, feature)| feature)
    }

    /// The bit this feature owns in [`Features`].
    const fn bit(self) -> u32 {
        match self {
            Feature::UnicodeLiterals => 1,
        }
    }
}

/// The features a package enabled, which apply to the whole package whatever
/// the position of the directive that names them.
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct Features(u32);

impl Features {
    /// Whether `feature` is enabled.
    pub fn contains(self, feature: Feature) -> bool {
        self.0 & feature.bit() != 0
    }

    pub(crate) fn insert(&mut self, feature: Feature) {
        self.0 |= feature.bit();
    }

    pub(crate) fn union(self, other: Features) -> Features {
        Features(self.0 | other.0)
    }
}

/// The features every `::OPTIONS` clause of `tokens` enables, found before the
/// parse so the code ahead of the directive is read with them.
///
/// Lenient: it takes each `EXPERIMENTAL` followed by a symbol that names a
/// feature and skips anything else, since `::OPTIONS` itself raises the
/// errors. Empty on the stable channel, which refuses the option.
pub(crate) fn collect(
    tokens: &[Token],
    symbols: &SymbolTable,
    keywords: &Keywords,
    channel: Channel,
) -> Features {
    let mut features = Features::default();
    if channel == Channel::Stable {
        return features;
    }
    let mut real = tokens
        .iter()
        .filter(|token| !matches!(token.kind, TokenKind::Blank | TokenKind::Continue));
    let index = |token: &Token, table: &crate::token::KeywordSet| match token.kind {
        TokenKind::Symbol { id, .. } => table.index_of(id),
        _ => None,
    };
    let mut clause_start = true;
    while let Some(token) = real.next() {
        let starts = std::mem::replace(&mut clause_start, token.kind.tag() == Tag::Eoc);
        if !(starts && token.kind.tag() == Tag::DColon) {
            continue;
        }
        let Some(directive) = real.next() else { break };
        if index(directive, &keywords.directives) != Some(crate::directive::DIR_OPTIONS) {
            clause_start = directive.kind.tag() == Tag::Eoc;
            continue;
        }
        let mut previous_experimental = false;
        for token in real.by_ref() {
            if token.kind.tag() == Tag::Eoc {
                clause_start = true;
                break;
            }
            if previous_experimental
                && let TokenKind::Symbol { id, .. } = token.kind
                && let Some(feature) = Feature::from_name(symbols.name(id).as_bytes())
            {
                features.insert(feature);
            }
            previous_experimental = index(token, &keywords.sub_directives)
                == Some(crate::directive::SUBDIR_EXPERIMENTAL);
        }
    }
    features
}

#[cfg(test)]
mod tests;

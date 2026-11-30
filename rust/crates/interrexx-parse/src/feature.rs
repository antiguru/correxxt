//! The experimental language features, and which of them a package enabled
//! (`r[exp.index.option]`, `r[exp.index.scope]`).

use interrexx_inventory::errors::{E15_0, E15_1, E15_3};

use crate::scanner::ResourceBody;
use crate::token::{Keywords, ParseError, SymbolTable, Tag, Token, TokenKind};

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
    /// Every feature.
    pub const ALL: &'static [Feature] = &[Feature::UnicodeLiterals];

    /// The name `::OPTIONS EXPERIMENTAL` takes for this feature, in capitals.
    pub const fn name(self) -> &'static str {
        match self {
            Feature::UnicodeLiterals => "UNICODE_LITERALS",
        }
    }

    /// The feature `name` spells, in any case.
    pub fn from_name(name: &[u8]) -> Option<Feature> {
        Feature::ALL
            .iter()
            .copied()
            .find(|feature| feature.name().as_bytes().eq_ignore_ascii_case(name))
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
/// errors. Empty on the stable channel, which refuses the option
/// (`r[exp.index.stable]`).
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
        // Set while the next token is the value of the option before it, to
        // whether that option is `EXPERIMENTAL`. A value is skipped as
        // `Dir::options` reads it, so `EXPERIMENTAL` as another option's value
        // is no keyword.
        let mut value_of_experimental = None;
        for token in real.by_ref() {
            if token.kind.tag() == Tag::Eoc {
                clause_start = true;
                break;
            }
            if let Some(experimental) = value_of_experimental.take() {
                if experimental
                    && let TokenKind::Symbol { id, .. } = token.kind
                    && let Some(feature) = Feature::from_name(symbols.name(id).as_bytes())
                {
                    features.insert(feature);
                }
                continue;
            }
            if let Some(keyword) = index(token, &keywords.sub_directives)
                && crate::directive::option_takes_value(keyword)
            {
                value_of_experimental = Some(keyword == crate::directive::SUBDIR_EXPERIMENTAL);
            }
        }
    }
    features
}

/// Rewrites each `"..."U` of `tokens` into the one literal it spells
/// (`r[exp.unicode-literals.value]`, `r[exp.unicode-literals.suffix]`).
///
/// A literal followed with no gap by a symbol spelled `U` or `u`, and nothing
/// more, is the codepoint literal: the scanner already declines an `X` or `B`
/// marker followed by a symbol character, so what abuts here is never the tail
/// of a hex or binary literal. Adjacency is the span test, since a blank
/// between the two is a token of its own and `"41" U` stays two terms.
///
/// # Errors
///
/// A blank at the start or end of the group list is 15.1, a character that is
/// neither a hex digit nor a blank is 15.3, and a group of more than six
/// digits, a value above `10FFFF` or a surrogate is 15. A fault is reported as
/// a scan error is: against its clause, which it echoes up to the literal, with
/// `tokens` cut before that clause.
///
/// Each of `resources` names its directive by token index, so its index moves
/// down by the number of literals merged ahead of it; a body whose directive
/// is cut off with the tokens is dropped.
pub(crate) fn rewrite_unicode_literals(
    tokens: &mut Vec<Token>,
    resources: &mut Vec<ResourceBody>,
    symbols: &SymbolTable,
) -> Result<(), ParseError> {
    let mut out = Vec::with_capacity(tokens.len());
    // The index in `tokens` of each literal merged with its marker, in order.
    let mut merged = Vec::new();
    // Where the clause being read starts, as an index into `out` and a byte
    // offset, so a fault can drop the clause as a scan error does.
    let mut clause_first = 0;
    let mut clause_start = None;
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].kind.tag() == Tag::Eoc {
            out.push(tokens[index].clone());
            index += 1;
            clause_first = out.len();
            clause_start = None;
            continue;
        }
        let start_byte = *clause_start.get_or_insert(tokens[index].span.start);
        let marked = match (&tokens[index], tokens.get(index + 1)) {
            (
                Token {
                    kind: TokenKind::Literal { value },
                    span,
                },
                Some(Token {
                    kind: TokenKind::Symbol { id, .. },
                    span: marker,
                }),
            ) if marker.start == span.end && symbols.name(*id) == "U" => {
                Some((value, span.start, marker.end))
            }
            _ => None,
        };
        if let Some((value, start, end)) = marked {
            match encode_codepoints(value, start) {
                Ok(bytes) => out.push(Token {
                    kind: TokenKind::Literal {
                        value: bytes.into_boxed_slice(),
                    },
                    span: start..end,
                }),
                Err(error) => {
                    // As a scan error: the tokens stop before the clause, and
                    // the error echoes the clause up to the literal's end, so a
                    // fault reads like the `X` literal's.
                    out.truncate(clause_first);
                    *tokens = out;
                    renumber(resources, &merged, clause_first);
                    return Err(error.echoing(start_byte..end));
                }
            }
            merged.push(index);
            index += 2;
        } else {
            out.push(tokens[index].clone());
            index += 1;
        }
    }
    renumber(resources, &merged, out.len());
    *tokens = out;
    Ok(())
}

/// Moves each body's directive index past the merges in `merged`, and drops a
/// body whose directive is at or after `kept`, the new length of the tokens. A
/// merge takes the literal and its marker, never a `::`, so every merge ahead
/// of a directive lies wholly ahead of it.
fn renumber(resources: &mut Vec<ResourceBody>, merged: &[usize], kept: usize) {
    for body in resources.iter_mut() {
        body.directive -= merged.partition_point(|&at| at < body.directive);
    }
    resources.retain(|body| body.directive < kept);
}

/// The UTF-8 encoding of the blank-separated hexadecimal codepoints in
/// `group_list` (`r[exp.unicode-literals.value]`); `at` is the literal's
/// offset, where a fault is raised. The faults are those of
/// `r[exp.unicode-literals.blank]` and `r[exp.unicode-literals.range]`.
fn encode_codepoints(group_list: &[u8], at: usize) -> Result<Vec<u8>, ParseError> {
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t');
    if group_list.is_empty() {
        return Ok(Vec::new());
    }
    for (position, edge) in [
        (1, group_list.first()),
        (group_list.len(), group_list.last()),
    ] {
        if edge.is_some_and(blank) {
            return Err(ParseError::raise(
                E15_1,
                at,
                [position.to_string().into_bytes()],
            ));
        }
    }
    let mut out = Vec::new();
    for group in group_list.split(blank).filter(|group| !group.is_empty()) {
        let mut value: u32 = 0;
        for &digit in group {
            let nibble = char::from(digit)
                .to_digit(16)
                .ok_or_else(|| ParseError::raise(E15_3, at, [vec![digit]]))?;
            // Saturates well above the range check, so a long group cannot wrap.
            value = value.saturating_mul(16).saturating_add(nibble);
        }
        let scalar = (group.len() <= 6)
            .then(|| char::from_u32(value))
            .flatten()
            .ok_or_else(|| ParseError::raise(E15_0, at, []))?;
        let mut buffer = [0u8; 4];
        out.extend_from_slice(scalar.encode_utf8(&mut buffer).as_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

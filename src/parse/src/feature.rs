//! The experimental language features, and which of them a package enabled
//! (exp.index.option, exp.index.scope).

/// Whether this is a nightly build, the only one that accepts `::OPTIONS EXPERIMENTAL`
/// (exp.index.stable). The code of a feature is compiled into both builds, and only this
/// decides whether a package can enable it.
pub const NIGHTLY: bool = cfg!(feature = "nightly");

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

    /// The name that `::OPTIONS EXPERIMENTAL` takes for this feature, in upper case.
    pub const fn name(self) -> &'static str {
        match self {
            Feature::UnicodeLiterals => "UNICODE_LITERALS",
        }
    }

    /// The feature that `name` names, in any case.
    pub fn from_name(name: &[u8]) -> Option<Feature> {
        Feature::ALL
            .iter()
            .copied()
            .find(|feature| feature.name().as_bytes().eq_ignore_ascii_case(name))
    }

    /// The bit of this feature in [`Features`].
    const fn bit(self) -> u32 {
        match self {
            Feature::UnicodeLiterals => 1,
        }
    }
}

/// The features that a package enabled. They hold for its whole text.
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct Features(u32);

impl Features {
    /// Whether `feature` is enabled.
    pub fn contains(self, feature: Feature) -> bool {
        self.0 & feature.bit() != 0
    }

    /// Enables `feature`.
    pub(crate) fn insert(&mut self, feature: Feature) {
        self.0 |= feature.bit();
    }

    /// The features of both.
    pub(crate) fn union(self, other: Features) -> Features {
        Features(self.0 | other.0)
    }
}

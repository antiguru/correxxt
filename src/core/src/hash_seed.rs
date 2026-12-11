//! The seed of an interpreter's keyed hash of strings.

use siphasher::sip::SipHasher13;

/// The key of the keyed hash an interpreter hashes strings with, a string's
/// hash code (`r[class.string.hashcode]`), and of the maps whose hashes no
/// program sees: a stem's map from tails to ordinals, and a store whose
/// indexes are string values. Those hash with a faster function of their own
/// (`HashSeed::four_keys`, [`HashSeed::store_hash`]).
/// Keys that collide for one seed do not in general collide for
/// another, so a program cannot choose a set of strings that all land on one
/// probe path without knowing the seed.
///
/// There is no default: every holder is given its interpreter's seed, so two
/// tables of one interpreter hash alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HashSeed {
    k0: u64,
    k1: u64,
    /// The two keys [`HashSeed::four_keys`] mixes from `k0` and `k1`,
    /// derived once rather than at every hash.
    mixed: [u64; 2],
}

impl HashSeed {
    /// The seed with the key `k0`, `k1`.
    pub const fn new(k0: u64, k1: u64) -> HashSeed {
        let mut state = k0 ^ k1.rotate_left(32);
        let k2 = splitmix64(&mut state);
        let k3 = splitmix64(&mut state);
        HashSeed {
            k0,
            k1,
            mixed: [k2, k3],
        }
    }

    /// The seed a single number names, spread over the whole key, so that
    /// nearby numbers give unrelated keys.
    pub fn from_u64(seed: u64) -> HashSeed {
        let mut state = seed;
        HashSeed::new(splitmix64(&mut state), splitmix64(&mut state))
    }

    /// A seed drawn from the process's source of randomness, a different one
    /// at each call.
    pub fn random() -> HashSeed {
        use std::hash::BuildHasher;
        let state = std::hash::RandomState::new();
        HashSeed::new(state.hash_one(0u8), state.hash_one(1u8))
    }

    /// Four keys derived from this seed, for a keyed hash that takes four:
    /// the seed's own two, and two mixed from both of them.
    pub(crate) fn four_keys(self) -> [u64; 4] {
        [self.k0, self.k1, self.mixed[0], self.mixed[1]]
    }

    /// The keyed hash of `bytes`.
    #[inline]
    pub fn hash(self, bytes: &[u8]) -> u64 {
        SipHasher13::new_with_keys(self.k0, self.k1).hash(bytes)
    }

    /// The keyed hash a store whose indexes are string values files `bytes`
    /// under. No program sees it, so it need not be the hash code's function,
    /// and a faster keyed one serves, keyed from this seed as a stem's map is.
    #[inline]
    pub fn store_hash(self, bytes: &[u8]) -> u64 {
        use std::hash::{BuildHasher, Hasher};
        let [k0, k1, k2, k3] = self.four_keys();
        let mut hasher = ahash::RandomState::with_seeds(k0, k1, k2, k3).build_hasher();
        hasher.write(bytes);
        hasher.finish()
    }
}

impl std::hash::BuildHasher for HashSeed {
    type Hasher = SipHasher13;

    #[inline]
    fn build_hasher(&self) -> SipHasher13 {
        SipHasher13::new_with_keys(self.k0, self.k1)
    }
}

/// The hasher of a [`crate::KeyedNameMap`]: a keyed hash keyed from an
/// interpreter's seed, the one a stem's map from tails to ordinals uses, for a
/// map keyed by names a program makes at run time. Such a program could
/// otherwise choose many names that land on one probe path. It has no
/// default, so a map of the kind cannot be built unkeyed.
#[derive(Clone, Debug)]
pub struct KeyedHasher(ahash::RandomState);

impl KeyedHasher {
    /// The hasher keyed from `seed`.
    pub fn of(seed: HashSeed) -> KeyedHasher {
        let [k0, k1, k2, k3] = seed.four_keys();
        KeyedHasher(ahash::RandomState::with_seeds(k0, k1, k2, k3))
    }
}

impl std::hash::BuildHasher for KeyedHasher {
    type Hasher = ahash::AHasher;

    #[inline]
    fn build_hasher(&self) -> ahash::AHasher {
        std::hash::BuildHasher::build_hasher(&self.0)
    }
}

/// One splitmix64 step: advances `state` and answers the mixed output.
const fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut mixed = *state;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^ (mixed >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_seeds_hash_one_string_differently() {
        assert_ne!(
            HashSeed::from_u64(1).hash(b"abc"),
            HashSeed::from_u64(2).hash(b"abc")
        );
        assert_eq!(
            HashSeed::from_u64(1).hash(b"abc"),
            HashSeed::from_u64(1).hash(b"abc")
        );
    }

    #[test]
    fn two_seeds_store_hash_one_string_differently() {
        assert_ne!(
            HashSeed::from_u64(1).store_hash(b"abc"),
            HashSeed::from_u64(2).store_hash(b"abc")
        );
        assert_eq!(
            HashSeed::from_u64(1).store_hash(b"abc"),
            HashSeed::from_u64(1).store_hash(b"abc")
        );
    }

    /// A map of the kind lists its names in an order that depends on the
    /// seed, which an unkeyed hash would make the same for every seed.
    #[test]
    fn two_seeds_order_a_keyed_name_map_differently() {
        let order = |seed: u64| {
            let mut map =
                crate::KeyedNameMap::with_hasher(KeyedHasher::of(HashSeed::from_u64(seed)));
            for n in 0..64u32 {
                map.insert(format!("V{n}").into_bytes(), n);
            }
            map.into_values().collect::<Vec<u32>>()
        };
        assert_eq!(order(1), order(1));
        assert_ne!(order(1), order(2));
    }

    #[test]
    fn random_seeds_differ() {
        assert_ne!(HashSeed::random(), HashSeed::random());
    }
}

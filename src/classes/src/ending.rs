//! The order in which a program's end goes through things that have names.

/// How many places there are.
const PLACES: u64 = 17;

/// The place of `name`, a number below 17, where the end of a program goes
/// through things by their names. Those with a lower place go first. Every byte
/// counts, so the same letters in another case can have another place.
///
/// No rule fixes this order (`env.invocation.uninit`). It is the one that ooRexx
/// has with a few of them.
pub fn place_at_end(name: &[u8]) -> u64 {
    let value = name.iter().fold(0_u64, |value, byte| {
        let byte = i64::from(byte.cast_signed()).cast_unsigned();
        value.wrapping_mul(31).wrapping_add(byte)
    });
    value % PLACES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_depends_on_every_byte() {
        assert_eq!(place_at_end(b""), 0);
        assert_eq!(place_at_end(b"D"), 0);
        assert_eq!(place_at_end(b"C"), 16);
        assert_eq!(place_at_end(b"c"), 99 % 17);
        for name in [&b"K"[..], b"ZZ", b"AB"] {
            assert_eq!(place_at_end(name), 7);
        }
        assert_ne!(place_at_end(b"AB"), place_at_end(b"BA"));
    }

    /// A byte from 80 to FF is a negative number.
    #[test]
    fn a_byte_has_a_sign() {
        assert_eq!(place_at_end(b"\xe4"), 7);
        // -128 * 31 - 1 is -3969, and 2**64 less that is 10 modulo 17.
        assert_eq!(place_at_end(b"\x80\xff"), 10);
        assert_ne!(place_at_end(b"\x80\xff"), (0x80 * 31 + 0xff) % 17);
    }

    /// Longer than 64 bits hold.
    #[test]
    fn a_long_name_wraps() {
        let mut exact = 0_u128;
        for _ in 0..20 {
            exact = (exact * 31 + u128::from(b'z')) % (1 << 64);
        }
        assert_eq!(u128::from(place_at_end(&[b'z'; 20])), exact % 17);
    }
}

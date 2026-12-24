use super::{Natural, Unit};

/// The numbers around the powers of two and of ten that 128 bits hold, and 0.
fn edges() -> Vec<u128> {
    let twos = (0..128).map(|power| 1u128 << power);
    let tens = (0..39).map(|power| 10u128.pow(power));
    let mut edges = vec![0, u128::MAX];
    for edge in twos.chain(tens) {
        edges.extend([edge - 1, edge, edge + 1]);
    }
    edges
}

/// The values of the decimal digits of `number`.
fn figures(number: u128) -> Vec<u8> {
    let written = number.to_string();
    written.bytes().map(|byte| byte - b'0').collect()
}

fn from_decimal(figures: &[u8]) -> Natural {
    Natural::from_decimal(figures.iter().copied(), figures.len()).expect("there is room")
}

/// The decimal digits of `number`, or `None` for more than `digits` of them.
fn decimal(number: &Natural, digits: u64) -> Option<String> {
    let mut out = Vec::new();
    let fits = number
        .write_decimal(digits, &mut out)
        .expect("there is room");
    fits.then(|| String::from_utf8(out).expect("digits"))
}

#[test]
fn decimal_digits_become_units() {
    for edge in edges() {
        let number = from_decimal(&figures(edge));
        let digits: String = (0..number.unit_count(Unit::Digit))
            .rev()
            .map(|after| format!("{:X}", number.unit(after, Unit::Digit)))
            .collect();
        let expected = if edge == 0 {
            String::new()
        } else {
            format!("{edge:X}")
        };
        assert_eq!(digits, expected);
        let characters: Vec<u8> = (0..16)
            .rev()
            .map(|after| number.unit(after, Unit::Character))
            .collect();
        assert_eq!(characters, edge.to_be_bytes());
    }
}

#[test]
fn units_become_decimal_digits() {
    for edge in edges() {
        let bytes = edge.to_le_bytes();
        let number =
            Natural::from_units(bytes.iter().copied(), 16, Unit::Character).expect("there is room");
        let expected = edge.to_string();
        let count = u64::try_from(expected.len()).expect("a small length");
        assert_eq!(decimal(&number, count).as_ref(), Some(&expected));
        assert_eq!(decimal(&number, count - 1), None, "{edge}");
        let digits = bytes.iter().flat_map(|byte| [byte & 15, byte >> 4]);
        let number = Natural::from_units(digits, 32, Unit::Digit).expect("there is room");
        assert_eq!(decimal(&number, u64::MAX), Some(expected));
    }
}

/// 2 to the power of `power` by doubling decimal digits, against the unit it is.
#[test]
fn a_long_number_keeps_its_value() {
    let mut doubled = vec![1u8];
    for power in 1..=2_000usize {
        let mut carry = 0;
        for figure in doubled.iter_mut().rev() {
            let twice = *figure * 2 + carry;
            *figure = twice % 10;
            carry = twice / 10;
        }
        if carry > 0 {
            doubled.insert(0, carry);
        }
        if power % 97 != 0 && power != 2_000 {
            continue;
        }
        let number = from_decimal(&doubled);
        assert_eq!(number.unit_count(Unit::Digit), power / 4 + 1);
        for after in 0..=power / 4 + 9 {
            let expected = if after == power / 4 {
                1 << (power % 4)
            } else {
                0
            };
            assert_eq!(number.unit(after, Unit::Digit), expected);
        }
        let written: String = doubled.iter().map(|figure| figure.to_string()).collect();
        assert_eq!(decimal(&number, 700), Some(written));
    }
}

#[test]
fn a_complement_is_what_is_left_to_the_next_power() {
    for (value, count) in [
        (1u128, 1),
        (0x80, 2),
        (0x9, 1),
        (0xfff, 3),
        (0x8000_0000, 8),
        (0x8_0000_0001, 9),
    ] {
        let power = 1u128 << (4 * count);
        let digits =
            (0..count).map(|after| u8::try_from(value >> (4 * after) & 15).expect("a digit"));
        let mut number = Natural::from_units(digits, count, Unit::Digit).expect("there is room");
        number.complement();
        number.truncate(count, Unit::Digit);
        assert_eq!(decimal(&number, 99), Some((power - value).to_string()));
    }
}

#[test]
fn a_unit_is_high_from_the_middle_on() {
    assert!(!Unit::Digit.is_high(7) && Unit::Digit.is_high(8));
    assert!(!Unit::Character.is_high(0x7f) && Unit::Character.is_high(0x80));
}

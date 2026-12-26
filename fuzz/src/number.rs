//! Numbers against a second arithmetic, written from the numbers chapter of
//! the specification and from nothing of `correxxt-num`: a digit string and
//! an exponent, with every operation done digit by digit.
//!
//! The model holds an operand's digits as they were written, cuts and rounds
//! where the rules say so, and answers the text or the code of the error.
//! What a rule leaves unspecified, such as the last digit of a power that is
//! not exact, is not compared.

use std::cmp::Ordering;

use correxxt_num::{ArithError, CompareOp, DivOp, Form, Number, compare_bytes};

/// The power of ten that the first digit may not pass and, negated, the one
/// that the last digit may not fall below (`num.limits.range`).
const LIMIT: i64 = 999_999_999;

/// `(-1)^negative * digits * 10^exponent`, first digit first. No leading
/// zeros; zero has no digits at all.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    exponent: i64,
}

type Answer = Result<Decimal, (u16, u16)>;

/// What a text is to the model.
enum Read {
    Number(Decimal),
    Not,
    /// Zero with an exponent above the limit, which `bif.index.num.limit`
    /// leaves open.
    Open,
}

impl Decimal {
    fn new(negative: bool, digits: Vec<u8>, exponent: i64) -> Decimal {
        let zeros = digits.iter().take_while(|d| **d == 0).count();
        if zeros == digits.len() {
            return Decimal {
                negative: false,
                digits: Vec::new(),
                exponent: 0,
            };
        }
        Decimal {
            negative,
            digits: digits[zeros..].to_vec(),
            exponent,
        }
    }

    fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    fn len(&self) -> i64 {
        i64::try_from(self.digits.len()).unwrap()
    }

    /// The power of ten of the first digit.
    fn first(&self) -> i64 {
        self.exponent + self.len() - 1
    }

    /// `num.index.form`, `conv.whole.form` and `num.limits.range`.
    fn read(text: &[u8]) -> Read {
        let blank = |b: &u8| matches!(b, b' ' | b'\t');
        let start = text.iter().position(|b| !blank(b)).unwrap_or(text.len());
        let end = text
            .iter()
            .rposition(|b| !blank(b))
            .map_or(start, |at| at + 1);
        let mut rest = &text[start..end];
        let negative = rest.first() == Some(&b'-');
        if matches!(rest.first(), Some(b'+' | b'-')) {
            rest = &rest[1..];
            let skip = rest.iter().take_while(|b| blank(b)).count();
            rest = &rest[skip..];
        }
        let (mantissa, written) = match rest.iter().position(|b| matches!(b, b'e' | b'E')) {
            Some(at) => (&rest[..at], Some(&rest[at + 1..])),
            None => (rest, None),
        };
        let point = mantissa.iter().position(|b| *b == b'.');
        let digits: Vec<u8> = match point {
            Some(at) => [&mantissa[..at], &mantissa[at + 1..]].concat(),
            None => mantissa.to_vec(),
        };
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return Read::Not;
        }
        let digits: Vec<u8> = digits.iter().map(|b| b - b'0').collect();
        let decimals = point.map_or(0, |at| mantissa.len() - at - 1);
        let mut exponent = 0i64;
        if let Some(written) = written {
            let (down, value) = match written.first() {
                Some(b'-') => (true, &written[1..]),
                Some(b'+') => (false, &written[1..]),
                _ => (false, written),
            };
            if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
                return Read::Not;
            }
            for digit in value {
                exponent = exponent
                    .saturating_mul(10)
                    .saturating_add(i64::from(digit - b'0'));
            }
            if exponent > LIMIT {
                return if digits.iter().all(|d| *d == 0) {
                    Read::Open
                } else {
                    Read::Not
                };
            }
            if down {
                exponent = -exponent;
            }
        }
        let value = Decimal::new(
            negative,
            digits,
            exponent - i64::try_from(decimals).unwrap(),
        );
        if !value.is_zero() && (value.first() > LIMIT || value.exponent < -LIMIT) {
            return Read::Not;
        }
        Read::Number(value)
    }

    /// The number rounded half up in magnitude so that no digit is left
    /// below the power of ten `place`.
    fn round_at(&self, place: i64) -> Decimal {
        if self.is_zero() || self.exponent >= place {
            return self.clone();
        }
        let keep = self.first() - place + 1;
        if keep < 0 {
            return Decimal::new(false, Vec::new(), 0);
        }
        let keep = usize::try_from(keep).unwrap();
        let up = self.digits[keep] >= 5;
        let mut digits = self.digits[..keep].to_vec();
        if up {
            increment(&mut digits);
        }
        Decimal::new(self.negative, digits, place)
    }

    /// `bif.index.num.round`. A carry into a new first digit leaves one digit
    /// too many, and that digit is a zero.
    fn round(&self, precision: i64) -> Decimal {
        if self.len() <= precision {
            return self.clone();
        }
        let rounded = self.round_at(self.first() - precision + 1);
        rounded.round_at(rounded.first() - precision + 1)
    }

    /// `num.arithmetic.cut`.
    fn cut(&self, precision: i64) -> Decimal {
        if self.len() <= precision + 1 {
            return self.clone();
        }
        let keep = usize::try_from(precision + 1).unwrap();
        Decimal {
            negative: self.negative,
            digits: self.digits[..keep].to_vec(),
            exponent: self.exponent + self.len() - precision - 1,
        }
    }

    fn negated(&self) -> Decimal {
        Decimal {
            negative: !self.negative && !self.is_zero(),
            ..self.clone()
        }
    }

    /// The digits down to the power of ten `place`, which is at or below the
    /// last one.
    fn down_to(&self, place: i64) -> Vec<u8> {
        let mut digits = self.digits.clone();
        digits.resize(
            digits.len() + usize::try_from(self.exponent - place).unwrap(),
            0,
        );
        digits
    }

    /// `num.arithmetic.addsub`, before the range check.
    fn sum(&self, other: &Decimal, precision: i64) -> Decimal {
        if self.is_zero() {
            return other.round(precision);
        }
        if other.is_zero() {
            return self.round(precision);
        }
        let high = self.first().max(other.first());
        let last = high - precision;
        let cut = |x: &Decimal| {
            if x.exponent >= last {
                return x.clone();
            }
            // An operand wholly below the cut leaves nothing.
            let keep = usize::try_from((x.first() - last + 1).max(0)).unwrap();
            Decimal::new(x.negative, x.digits[..keep].to_vec(), last)
        };
        let (a, b) = (cut(self), cut(other));
        if a.is_zero() || b.is_zero() {
            return if a.is_zero() { b } else { a }.round(precision);
        }
        let place = a.exponent.min(b.exponent);
        let (x, y) = (a.down_to(place), b.down_to(place));
        let exact = if a.negative == b.negative {
            Decimal::new(a.negative, add(&x, &y), place)
        } else if magnitude(&x, &y).is_ge() {
            Decimal::new(a.negative, subtract(&x, &y), place)
        } else {
            Decimal::new(b.negative, subtract(&y, &x), place)
        };
        if exact.is_zero() {
            return exact;
        }
        let place = (last + 1).max(exact.first() - precision + 1);
        let rounded = exact.round_at(place);
        rounded.round(precision)
    }

    /// `num.limits.overflow`, `num.limits.underflow` and `num.limits.zero`.
    fn in_range(self) -> Answer {
        if self.is_zero() {
            Ok(self)
        } else if self.first() > LIMIT {
            Err((42, 901))
        } else if self.exponent < -LIMIT {
            Err((42, 902))
        } else {
            Ok(self)
        }
    }

    fn product(&self, other: &Decimal, precision: i64) -> Answer {
        let (a, b) = (self.cut(precision), other.cut(precision));
        let digits = multiply(&a.digits, &b.digits);
        Decimal::new(a.negative != b.negative, digits, a.exponent + b.exponent)
            .round(precision)
            .in_range()
    }

    /// `num.arithmetic.divide`.
    fn quotient(&self, other: &Decimal, precision: i64) -> Answer {
        if other.is_zero() {
            return Err((42, 3));
        }
        let (a, b) = (self.cut(precision), other.cut(precision));
        if a.is_zero() {
            return Ok(a);
        }
        // Enough digits that the first `precision + 1` of the quotient are there.
        let extra = usize::try_from(precision + 2 + b.len()).unwrap();
        let mut dividend = a.digits.clone();
        dividend.resize(dividend.len() + extra, 0);
        let (digits, rest) = divide(&dividend, &b.digits);
        let place = a.exponent - i64::try_from(extra).unwrap() - b.exponent;
        let whole = Decimal::new(a.negative != b.negative, digits, place);
        let significant = whole.digits.iter().rposition(|d| *d != 0).unwrap() + 1;
        let exact =
            rest.iter().all(|d| *d == 0) && i64::try_from(significant).unwrap() <= precision;
        if exact {
            return whole.stripped().in_range();
        }
        whole.round(precision).in_range().map(|q| q.stripped())
    }

    /// Without the zeros that end the digits (`num.formats.trailing`).
    fn stripped(&self) -> Decimal {
        let keep = self
            .digits
            .iter()
            .rposition(|d| *d != 0)
            .map_or(0, |at| at + 1);
        Decimal::new(
            self.negative,
            self.digits[..keep].to_vec(),
            self.exponent + i64::try_from(self.digits.len() - keep).unwrap(),
        )
    }

    /// `num.arithmetic.integer`: the integer part, or the remainder.
    fn integer(&self, other: &Decimal, precision: i64, remainder: bool) -> Answer {
        if other.is_zero() {
            return Err((42, 3));
        }
        let (a, b) = (self.cut(precision), other.cut(precision));
        if a.is_zero() {
            return Ok(a);
        }
        let too_wide = Err((26, if remainder { 12 } else { 11 }));
        // The quotient has this many digits or one fewer.
        if a.first() - b.first() > precision {
            return too_wide;
        }
        if a.first() < b.first() {
            return Ok(if remainder {
                a.round(precision)
            } else {
                Decimal::new(false, Vec::new(), 0)
            });
        }
        let place = a.exponent.min(b.exponent);
        let (quotient, rest) = divide(&a.down_to(place), &b.down_to(place));
        let quotient = Decimal::new(a.negative != b.negative, quotient, 0);
        if quotient.len() > precision {
            return too_wide;
        }
        if !remainder {
            return Ok(quotient);
        }
        if quotient.is_zero() {
            return Ok(a.round(precision));
        }
        Ok(Decimal::new(a.negative, rest, place).round(precision))
    }

    /// The exact power, where the exponent is small and the digits of the
    /// power are at most `precision`.
    fn small_power(&self, exponent: usize, precision: i64) -> Option<Decimal> {
        let base = self.cut(precision);
        let mut digits = vec![1];
        for _ in 0..exponent {
            digits = multiply(&digits, &base.digits);
            let zeros = digits.iter().take_while(|d| **d == 0).count();
            digits.drain(..zeros);
            if i64::try_from(digits.len()).unwrap() > precision {
                return None;
            }
        }
        let place = base.exponent * i64::try_from(exponent).unwrap();
        Some(Decimal::new(base.negative && exponent % 2 == 1, digits, place).stripped())
    }

    /// `num.comparison.numeric` and `num.comparison.range`.
    fn compared(&self, other: &Decimal, precision: i64, fuzz: i64) -> Result<Ordering, (u16, u16)> {
        let working = precision - fuzz;
        let difference = self.sum(&other.negated(), working);
        if self.negative == other.negative && !self.is_zero() && !other.is_zero() {
            let (large, small) = if self.first() >= other.first() {
                (self, other)
            } else {
                (other, self)
            };
            let above = if large.first() - small.first() > working {
                large.round(precision).first() > LIMIT
            } else {
                !difference.is_zero() && difference.first() > LIMIT
            };
            if above {
                return Err((42, 901));
            }
        }
        Ok(if difference.is_zero() {
            Ordering::Equal
        } else if difference.negative {
            Ordering::Less
        } else {
            Ordering::Greater
        })
    }

    /// `bif.index.num.write` and `bif.index.num.sci`, for a number already
    /// rounded.
    fn written(&self, trigger: i64, form: Form) -> String {
        if self.is_zero() {
            return "0".to_owned();
        }
        let digits: String = self.digits.iter().map(|d| char::from(b'0' + d)).collect();
        let sign = if self.negative { "-" } else { "" };
        let first = self.first();
        let plain = if first >= 0 {
            first < trigger
        } else {
            -self.exponent <= 2 * trigger
        };
        let (power, mark) = if plain {
            (0, String::new())
        } else {
            let power = match form {
                Form::Scientific => first,
                Form::Engineering => first.div_euclid(3) * 3,
            };
            (
                power,
                if power == 0 {
                    String::new()
                } else {
                    format!("E{power:+}")
                },
            )
        };
        // The digits as a numeral, with the point `first - power + 1` digits in.
        let before = first - power + 1;
        let body = if before <= 0 {
            format!(
                "0.{}{digits}",
                "0".repeat(usize::try_from(-before).unwrap())
            )
        } else {
            let before = usize::try_from(before).unwrap();
            if before >= digits.len() {
                format!("{digits}{}", "0".repeat(before - digits.len()))
            } else {
                format!("{}.{}", &digits[..before], &digits[before..])
            }
        };
        format!("{sign}{body}{mark}")
    }
}

fn increment(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit < 9 {
            *digit += 1;
            return;
        }
        *digit = 0;
    }
    digits.insert(0, 1);
}

fn at_from_end(digits: &[u8], at: usize) -> u8 {
    digits.len().checked_sub(at + 1).map_or(0, |i| digits[i])
}

fn add(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut carry = 0;
    for at in 0..=a.len().max(b.len()) {
        let sum = at_from_end(a, at) + at_from_end(b, at) + carry;
        out.push(sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    out
}

/// `a - b`, where `a` is not the smaller.
fn subtract(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut borrow = 0;
    for at in 0..a.len().max(b.len()) {
        let (x, y) = (at_from_end(a, at), at_from_end(b, at) + borrow);
        borrow = u8::from(x < y);
        out.push(x + 10 * borrow - y);
    }
    assert_eq!(borrow, 0, "the model subtracts the smaller from the larger");
    out.reverse();
    out
}

fn magnitude(a: &[u8], b: &[u8]) -> Ordering {
    let bare = |x: &[u8]| {
        let zeros = x.iter().take_while(|d| **d == 0).count();
        x[zeros..].to_vec()
    };
    let (a, b) = (bare(a), bare(b));
    a.len().cmp(&b.len()).then_with(|| a.cmp(&b))
}

fn multiply(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j + 1] += u32::from(*x) * u32::from(*y);
        }
        for at in (1..out.len()).rev() {
            out[at - 1] += out[at] / 10;
            out[at] %= 10;
        }
    }
    out.into_iter().map(|d| u8::try_from(d).unwrap()).collect()
}

/// Long division: the quotient, with leading zeros, and the remainder.
fn divide(a: &[u8], b: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut quotient = Vec::with_capacity(a.len());
    let mut rest: Vec<u8> = Vec::new();
    for digit in a {
        rest.push(*digit);
        let zeros = rest.iter().take_while(|d| **d == 0).count();
        rest.drain(..zeros);
        let mut times = 0;
        while magnitude(&rest, b).is_ge() {
            rest = subtract(&rest, b);
            let zeros = rest.iter().take_while(|d| **d == 0).count();
            rest.drain(..zeros);
            times += 1;
        }
        quotient.push(times);
    }
    (quotient, rest)
}

/// The settings an input picks.
#[derive(Clone, Copy, Debug)]
struct Settings {
    digits: u64,
    fuzz: u64,
    form: Form,
}

impl Settings {
    fn precision(self) -> i64 {
        i64::try_from(self.digits).unwrap()
    }
}

fn code<T>(answer: Result<T, ArithError>) -> Result<T, (u16, u16)> {
    answer.map_err(|error| error.sub_code())
}

const COMPARISONS: [(CompareOp, fn(Ordering) -> bool); 6] = [
    (CompareOp::Equal, Ordering::is_eq),
    (CompareOp::NotEqual, Ordering::is_ne),
    (CompareOp::Greater, Ordering::is_gt),
    (CompareOp::Less, Ordering::is_lt),
    (CompareOp::GreaterEqual, Ordering::is_ge),
    (CompareOp::LessEqual, Ordering::is_le),
];

/// The number and the model read the text as one number, and write it alike.
fn read(text: &[u8], settings: Settings) -> Option<(Number, Decimal)> {
    let number = Number::parse_bytes(text);
    let model = match Decimal::read(text) {
        Read::Number(model) => model,
        Read::Not => {
            assert!(number.is_none(), "read {text:?} as {number:?}");
            return None;
        }
        Read::Open => return None,
    };
    let number = number.unwrap_or_else(|| panic!("{text:?} is a number"));
    agree(
        "+x",
        code(number.clone().plus(settings.digits)),
        { model.round(settings.precision()).in_range() },
        settings,
    );
    Some((number, model))
}

/// The two answers are the same text or the same error.
#[track_caller]
fn agree(what: &str, number: Result<Number, (u16, u16)>, model: Answer, settings: Settings) {
    let shown = number.map(|n| n.format_form(settings.digits, settings.form));
    let expected = model.map(|m| m.written(settings.precision(), settings.form));
    assert_eq!(shown, expected, "{what} under {settings:?}");
}

/// Every operator on two operands, and the short route where it takes them.
fn operate(a: &(Number, Decimal), b: &(Number, Decimal), settings: Settings) {
    let (digits, precision) = (settings.digits, settings.precision());
    let check = |what: &str, number: Result<Number, ArithError>, model: Answer| {
        let what = &format!("{what} for {a:?} and {b:?}");
        let number = code(number);
        if let Ok(number) = &number {
            // The next operation takes the digits that a result holds, so it may
            // hold no more than the text shows (`num.arithmetic.deviation.174`).
            let held = u64::try_from(number.digit_count()).unwrap();
            assert!(
                held <= digits || what.starts_with("a // b"),
                "{what} holds {held} digits under {settings:?}"
            );
        }
        agree(what, number, model, settings);
    };
    check(
        "a + b",
        a.0.add(&b.0, digits),
        a.1.sum(&b.1, precision).in_range(),
    );
    check(
        "a - b",
        a.0.sub(&b.0, digits),
        a.1.sum(&b.1.negated(), precision).in_range(),
    );
    check("a * b", a.0.mul(&b.0, digits), a.1.product(&b.1, precision));
    check(
        "a / b",
        a.0.div(&b.0, digits, DivOp::Divide),
        a.1.quotient(&b.1, precision),
    );
    check(
        "a % b",
        a.0.div(&b.0, digits, DivOp::IntegerDivide),
        a.1.integer(&b.1, precision, false),
    );
    check(
        "a // b",
        a.0.div(&b.0, digits, DivOp::Remainder),
        a.1.integer(&b.1, precision, true),
    );

    // A short number's route answers what the long one does or nothing.
    if let (Some(x), Some(y)) = (a.0.scaled(), b.0.scaled()) {
        let same = |what: &str, short: Option<correxxt_num::Scaled>, long: Answer| {
            if let Some(short) = short {
                agree(what, Ok(short.to_number()), long, settings);
            }
        };
        same(
            "short a + b",
            x.add(y, digits),
            a.1.sum(&b.1, precision).in_range(),
        );
        same(
            "short a * b",
            x.mul(y, digits),
            a.1.product(&b.1, precision),
        );
        same(
            "short a % b",
            x.div_integer(y, digits, false),
            a.1.integer(&b.1, precision, false),
        );
        same(
            "short a // b",
            x.div_integer(y, digits, true),
            a.1.integer(&b.1, precision, true),
        );
        for (op, holds) in COMPARISONS {
            if let Some(short) = x.compare(y, digits, op) {
                let long = a.1.compared(&b.1, precision, 0).map(holds);
                assert_eq!(Ok(short), long, "short {op:?} under {settings:?}");
            }
        }
    }
}

/// A power is compared where its exact value fits, and only has to answer
/// elsewhere.
fn power(a: &(Number, Decimal), exponent: usize, settings: Settings) {
    let exact = a.1.small_power(exponent, settings.precision());
    let exponent = Number::from_i64(i64::try_from(exponent).unwrap());
    // An exponent of more than DIGITS digits is another error.
    if u64::try_from(exponent.digit_count()).unwrap() > settings.digits {
        return;
    }
    let answer = code(a.0.pow(&exponent, settings.digits));
    if let (Some(exact), Ok(_)) = (exact, &answer) {
        agree("a ** n", answer, Ok(exact), settings);
    }
}

/// A number's text made from bytes, so that nearly every input is one: the
/// first byte picks the sign, the place of the point and the kind of
/// exponent, the second the exponent, and the rest are the digits.
fn text_from(data: &[u8]) -> Vec<u8> {
    let Some((head, digits)) = data.split_first_chunk::<2>() else {
        return data.iter().map(|b| b'0' + b % 10).collect();
    };
    let mut text = Vec::new();
    match head[0] & 3 {
        0 => {}
        1 => text.extend(b"  -\t"),
        2 => text.push(b'+'),
        _ => text.push(b'-'),
    }
    let point = usize::from(head[0] >> 5);
    for (at, byte) in digits.iter().enumerate() {
        if at == point {
            text.push(b'.');
        }
        // Zeros and nines are where carries and trailing digits go wrong.
        text.push(match byte {
            0..100 => b'0' + byte % 10,
            100..180 => b'0',
            _ => b'9',
        });
    }
    if digits.is_empty() {
        text.push(b'0');
    }
    let near = i64::from(head[1]);
    let exponent = match head[0] >> 2 & 7 {
        0..=2 => return text,
        3 | 4 => near - 128,
        5 => LIMIT - near,
        6 => -LIMIT + near,
        _ => near % 8,
    };
    text.extend(format!("e{exponent}").bytes());
    text
}

/// The first byte picks DIGITS, the second FUZZ and FORM, the third the small
/// power and how the operands are made. The rest is the two operands: as
/// text with a NUL between them, or as bytes that [`text_from`] reads, the
/// first operand's count in front.
pub fn exercise_number(data: &[u8]) {
    let Some((head, operands)) = data.split_first_chunk::<3>() else {
        return;
    };
    // Mostly the widths programs use, and now and then a wide one.
    let digits = match head[0] {
        wide @ 224.. => 50 * u64::from(wide - 223),
        low => 1 + u64::from(low % 40),
    };
    let settings = Settings {
        digits,
        fuzz: u64::from(head[1] >> 1) % digits,
        form: if head[1] & 1 == 0 {
            Form::Scientific
        } else {
            Form::Engineering
        },
    };
    let (left, right) = if head[2] & 128 == 0 {
        let split = operands
            .iter()
            .position(|b| *b == 0)
            .unwrap_or(operands.len());
        let (left, right) = operands.split_at(split);
        (left.to_vec(), right.get(1..).unwrap_or_default().to_vec())
    } else {
        let (count, operands) = operands.split_first().unwrap_or((&0, &[]));
        let (left, right) = operands.split_at(usize::from(*count).min(operands.len()));
        (text_from(left), text_from(right))
    };
    let (left, right) = (left.as_slice(), right.as_slice());

    let a = read(left, settings);
    let b = read(right, settings);
    let (Some(a), Some(b)) = (a, b) else {
        return;
    };
    let precision = settings.precision();
    let fuzz = i64::try_from(settings.fuzz).unwrap();
    for (op, holds) in COMPARISONS {
        let answer = code(compare_bytes(left, right, digits, settings.fuzz, op));
        let model = a.1.compared(&b.1, precision, fuzz).map(holds);
        assert_eq!(answer, model, "{op:?} under {settings:?}");
    }
    operate(&a, &b, settings);
    power(&a, usize::from(head[2] % 8), settings);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(digits: u8, setting: u8, power: u8, a: &str, b: &str) {
        let input = [
            &[digits - 1, setting, power],
            a.as_bytes(),
            b"\0",
            b.as_bytes(),
        ]
        .concat();
        exercise_number(&input);
    }

    /// The model against the examples of the arithmetic page, so that a model
    /// that is wrong in the way the interpreter is wrong shows here.
    #[test]
    fn the_model_answers_the_examples() {
        let answer = |digits: i64, a: &str, op: &str, b: &str| {
            let (Read::Number(a), Read::Number(b)) =
                (Decimal::read(a.as_bytes()), Decimal::read(b.as_bytes()))
            else {
                panic!("two numbers");
            };
            match op {
                "+" => a.sum(&b, digits).in_range(),
                "-" => a.sum(&b.negated(), digits).in_range(),
                "*" => a.product(&b, digits),
                "/" => a.quotient(&b, digits),
                "%" => a.integer(&b, digits, false),
                _ => a.integer(&b, digits, true),
            }
            .map(|n| n.written(digits, Form::Scientific))
        };
        let ok = |text: &str| Ok(text.to_owned());
        assert_eq!(answer(1, "2", "*", "1.5"), ok("3"));
        assert_eq!(answer(9, "1", "/", "3"), ok("0.333333333"));
        assert_eq!(answer(9, "2", "/", "3"), ok("0.666666667"));
        assert_eq!(answer(9, "1", "+", "1e-20"), ok("1"));
        assert_eq!(answer(9, "1", "+", "1e-9"), ok("1.00000000"));
        assert_eq!(answer(9, "7", "%", "2"), ok("3"));
        assert_eq!(answer(9, "-7", "//", "2"), ok("-1"));
        assert_eq!(answer(9, "0", "/", "0"), Err((42, 3)));
        assert_eq!(answer(3, "1000", "%", "1"), Err((26, 11)));
        assert_eq!(answer(3, "1000", "//", "1"), Err((26, 12)));
        assert_eq!(answer(9, "9e999999999", "+", "9e999999999"), Err((42, 901)));
        assert_eq!(answer(9, "1", "/", "9.99999999e999999998"), Err((42, 902)));
        assert_eq!(
            answer(1, "1", "/", "9.99999999e999999998"),
            ok("1E-999999999")
        );
        assert_eq!(answer(9, "9999E8", "+", "0"), ok("9.999E+11"));
        assert_eq!(answer(20, "9999E8", "+", "0"), ok("999900000000"));
    }

    #[test]
    fn fixed_operands_agree() {
        let operands = [
            "0",
            "1",
            "-1",
            "1.50",
            " + 12 ",
            "1e9",
            "123456789012",
            ".5e-3",
            "9.99999999e999999999",
            "1e-999999999",
            "4.",
            "0.000",
            "99999",
            "-0.1",
            "1e",
            "",
            "x",
            "3e999999998",
        ];
        for digits in [1, 2, 9, 20, 40] {
            for setting in [0, 1, 2, 5] {
                for a in operands {
                    for b in operands {
                        run(digits, setting, 3, a, b);
                    }
                }
            }
        }
    }
}

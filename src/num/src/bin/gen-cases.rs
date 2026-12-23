//! Generates random `digits|a|op|b` arithmetic cases for differential testing.

use std::fmt::Write as _;

use correxxt_cast::CastFrom;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn index(&mut self, n: usize) -> usize {
        usize::try_from(self.below(u64::cast_from(n))).expect("below a length")
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.index(items.len())]
    }
}

fn literal(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.below(2) == 0 {
        out.push('-');
    }
    let len = 1 + rng.index(12);
    for i in 0..len {
        let d = if i == 0 && rng.below(4) > 0 {
            1 + rng.below(9)
        } else {
            rng.below(10)
        };
        let _ = write!(out, "{d}");
    }
    if rng.below(3) == 0 {
        let point = rng.index(out.len());
        out.insert(point.max(1), '.');
    }
    match rng.below(6) {
        0 => {}
        1 => {
            let edge = 999_999_999i64 - rng.below(15).cast_signed();
            let sign = if rng.below(2) == 0 { "" } else { "-" };
            let _ = write!(out, "e{sign}{edge}");
        }
        2 => {
            let over = 999_999_999i64 + 1 + rng.below(1_000).cast_signed();
            let sign = if rng.below(2) == 0 { "" } else { "-" };
            let _ = write!(out, "e{sign}{over}");
        }
        _ => {
            let e = rng.below(40).cast_signed() - 20;
            let _ = write!(out, "e{e}");
        }
    }
    out
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seed: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(20_000);
    let mut rng = Rng(seed.max(1));

    const OPS: [&str; 7] = ["+", "-", "*", "/", "%", "//", "**"];
    const DIGITS: [u32; 9] = [1, 2, 3, 5, 7, 9, 12, 18, 30];

    for _ in 0..count {
        let d = rng.pick(&DIGITS);
        let a = literal(&mut rng);
        let op = *rng.pick(&OPS);
        let b = if op == "**" {
            match rng.below(4) {
                0 => format!("{}", rng.below(40).cast_signed() - 20),
                1 => format!("{}.{}", rng.below(6), rng.below(10)),
                2 => format!("{}", rng.below(1_000_000_000)),
                _ => format!("-{}", rng.below(30)),
            }
        } else {
            literal(&mut rng)
        };
        println!("{d}|{a}|{op}|{b}");
    }
}

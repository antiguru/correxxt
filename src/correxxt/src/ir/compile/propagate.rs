//! Constant propagation within the private registers of one expression.
//! Only an adjacent definition can supply an operand. Never carry a fact
//! from a variable store across a clause, even to an immediately following
//! read. A poll or a handler might observe or change it there.

use correxxt_cast::CastFrom;
use correxxt_core::{Decoded, ObjRef};
use correxxt_parse::Operator;

use super::{Constants, Op};
use crate::ir::effects::Effect;

impl Constants<'_> {
    /// The immediate value a literal load leaves in `reg`. Constant symbols
    /// retain their spelling. In particular, neither `01` nor `1E0` is `1`.
    fn digit(&self, op: &Op, reg: u16) -> Option<ObjRef> {
        if op.effect() != Effect::Literal {
            return None;
        }
        let bytes = match *op {
            Op::Const { dst, konst } if dst == reg => {
                &self.values.get(usize::cast_from(konst))?[..]
            }
            Op::LoadConstant { dst, symbol } if dst == reg => self.symbols?.name(symbol).as_bytes(),
            _ => return None,
        };
        if bytes.len() > 2 {
            return None;
        }
        crate::value::exact_small_int(crate::value::canonical_small_int(bytes)?, 1)
    }

    /// Before emitting an arithmetic op, answer whether a literal now
    /// stands for its result. Preserve the root operator of each slot,
    /// which the chunk's source mapping expects to match the syntax.
    pub(super) fn propagate(
        &mut self,
        ops: &mut Vec<Op>,
        start: usize,
        op: Operator,
        lhs: u16,
        rhs: u16,
        private: bool,
    ) -> bool {
        let [before @ .., left, right] = &ops[start..] else {
            return false;
        };
        if self.symbols.is_none() {
            return false;
        }
        let Some(b) = self.digit(right, rhs) else {
            return false;
        };
        // DIGITS is at least one. Both operands and the result must fit
        // even there, so there is no rounding, exponent or LOSTDIGITS.
        // A later operator can consume this result as another literal.
        if private
            && matches!(op, Operator::Plus | Operator::Subtract | Operator::Multiply)
            && let Some(a) = self.digit(left, lhs)
            && let Some(value) = crate::eval::tagged_int_arith(op, a, b, 1)
            && let Decoded::SmallInt(n) = value.decode()
        {
            const DIGITS: [&[u8]; 19] = [
                b"-9", b"-8", b"-7", b"-6", b"-5", b"-4", b"-3", b"-2", b"-1", b"0", b"1", b"2",
                b"3", b"4", b"5", b"6", b"7", b"8", b"9",
            ];
            let konst = self.intern(DIGITS[usize::try_from(n + 9).expect("single digit")]);
            ops.truncate(ops.len() - 2);
            ops.push(Op::Const { dst: lhs, konst });
            self.folded += 1;
            return true;
        }

        // In `x + 1 + 1` the first arithmetic op can run Rexx. Keep it
        // and its result. On success it writes only its destination,
        // leaving the same immediate in the right operand's register.
        if let Op::Arith {
            rhs: previous, dst, ..
        } = *left
            && previous == rhs
            && dst == lhs
            && dst != rhs
            && let Some(load) = before.last()
            && self.digit(load, rhs) == Some(b)
        {
            ops.pop();
            self.reused += 1;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::golden_tests::compile_for_test;
    use crate::ir::{Refused, Width, Widths};

    #[test]
    fn propagate_through_private_results_only() {
        let source = b"y = x + ((1 + 2) * 3)";
        let chunk = compile_for_test(source).unwrap();
        assert!(matches!(
            &chunk.ops[..],
            [
                Op::Clause { end: 5, .. },
                Op::Load { dst: 0, .. },
                Op::Const { dst: 1, konst },
                Op::Arith { hint: 0, lhs: 0, rhs: 1, dst: 0, .. },
                Op::Store { src: 0, .. }
            ] if chunk.konst(*konst) == Some(&b"9"[..])
        ));
        // Neither the compacted stream nor the two saved hints should
        // make a body past its original limit run.
        for (width, limit, expected) in [
            ("ops", 8, Width::Ops),
            ("arithmetic_sites", 2, Width::ArithmeticSites),
        ] {
            let mut widths = Widths::REAL;
            assert!(widths.set(width, limit));
            assert!(matches!(
                widths.lowered(|| compile_for_test(source)),
                Err(Refused::Body(w)) if w == expected
            ));
        }
        // No extra constant table space is required to run the program.
        Widths {
            constants: 0,
            ..Widths::REAL
        }
        .lowered(|| compile_for_test(source))
        .unwrap();
    }

    #[test]
    fn preserve_intermediate_echoes_and_rounding() {
        let arithmetic = |source: &[u8]| {
            compile_for_test(source)
                .unwrap()
                .ops
                .iter()
                .filter(|op| matches!(op, Op::Arith { .. }))
                .count()
        };
        assert_eq!(arithmetic(b"y = x + (2 * 3)"), 1);
        assert_eq!(arithmetic(b"trace i; y = x + (2 * 3)"), 2);
        assert_eq!(arithmetic(b"y = x + (2 * 8)"), 2);
        assert_eq!(arithmetic(b"y = x + (01 + 2)"), 2);
        assert_eq!(arithmetic(b"y = x + (2 / 0)"), 2);
        assert_eq!(arithmetic(b"y = x + (f() + 2)"), 2);
    }

    #[test]
    fn reuse_the_right_register_only_for_the_same_digit() {
        let loads = |source: &[u8]| {
            compile_for_test(source)
                .unwrap()
                .ops
                .iter()
                .filter(|op| matches!(op, Op::LoadConstant { .. }))
                .count()
        };
        assert_eq!(loads(b"y = x + 1 + 1"), 1);
        assert_eq!(loads(b"y = x + 1 + 2"), 2);
        assert_eq!(loads(b"trace i; y = x + 1 + 1"), 2);
        let outcome = crate::run_program(
            "digits.rex",
            b"numeric digits 1; x = 1; say x + 1 + 1; say x + ((1 - 3) * 2); say x + (2 * 8)"
                .to_vec(),
            crate::Invocation::none(),
        );
        assert_eq!(outcome.exit_code, 0, "{outcome:?}");
        assert_eq!(outcome.stdout, b"3\n-3\n2E+1\n");
    }
}

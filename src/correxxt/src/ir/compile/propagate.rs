//! Constant propagation within the private registers of one expression.
//! Only an adjacent definition can supply an operand. Never carry a fact
//! from a variable store across a clause, even to an immediately following
//! read. A poll or a handler might observe or change it there.

use std::borrow::Cow;

use correxxt_cast::CastFrom;
use correxxt_core::{Decoded, ObjRef};
use correxxt_parse::Operator;

use super::{Constants, Op};
use crate::ir::effects::Effect;

impl Constants<'_> {
    /// The immediate value a literal load leaves in `reg`. Constant symbols
    /// retain their spelling. In particular, neither `01` nor `1E0` is `1`.
    fn literal_bytes(&self, op: &Op, reg: u16) -> Option<&[u8]> {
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
        Some(bytes)
    }

    fn digit(&self, op: &Op, reg: u16) -> Option<ObjRef> {
        let bytes = self.literal_bytes(op, reg)?;
        if bytes.len() > 2 {
            return None;
        }
        crate::value::exact_small_int(crate::value::canonical_small_int(bytes)?, 1)
    }

    /// Limit the amount of text retained per source node. In particular a
    /// long left-associated chain must not keep quadratically many bytes.
    pub(super) fn join(
        &mut self,
        ops: &mut Vec<Op>,
        start: usize,
        op: Operator,
        lhs: u16,
        rhs: u16,
    ) -> bool {
        let [.., left, right] = &ops[start..] else {
            return false;
        };
        if self.joins >= self.join_room {
            return false;
        }
        let (Some(a), Some(b)) = (
            self.literal_bytes(left, lhs),
            self.literal_bytes(right, rhs),
        ) else {
            return false;
        };
        let Some(bytes) = Self::joined(op, a, b) else {
            return false;
        };
        let Ok(konst) = u32::try_from(self.values.len()) else {
            return false;
        };
        self.values.push(bytes.into_boxed_slice());
        ops.truncate(ops.len() - 2);
        ops.push(Op::Const { dst: lhs, konst });
        self.joins += 1;
        true
    }

    fn joined(op: Operator, a: &[u8], b: &[u8]) -> Option<Vec<u8>> {
        let blank = op == Operator::Blank;
        let len = a
            .len()
            .saturating_add(b.len())
            .saturating_add(usize::from(blank));
        if len > 64 {
            return None;
        }
        let mut bytes = Vec::with_capacity(len);
        bytes.extend_from_slice(a);
        if blank {
            bytes.push(b' ');
        }
        bytes.extend_from_slice(b);
        Some(bytes)
    }

    /// Keep the argument stream intact for a label or another resolution.
    /// Look through literal and operator echoes without deleting them.
    /// A dynamic TRACE needs the original operands and operator even when
    /// the result of the resolved builtin is known.
    pub(super) fn builtin(
        &self,
        ops: &[Op],
        site: u16,
        name: correxxt_parse::SymbolId,
        argc: usize,
    ) -> Option<crate::ir::FoldedCall> {
        let name = self.symbols?.name(name).as_bytes();
        let mut input = ops.iter().rev().filter(|op| {
            !matches!(
                op,
                Op::TraceLiteral { .. } | Op::TraceOperator { .. } | Op::TraceArgument { .. }
            )
        });
        let mut arg = || {
            let Op::PushArg { src } = *input.next()? else {
                return None;
            };
            let load = input.next()?;
            if let Op::Binary {
                op, lhs, rhs, dst, ..
            } = *load
                && dst == src
                && super::is_concatenation(op)
            {
                let right = self.literal_bytes(input.next()?, rhs)?;
                let left = self.literal_bytes(input.next()?, lhs)?;
                return Some(Cow::Owned(Self::joined(op, left, right)?));
            }
            self.literal_bytes(load, src).map(Cow::Borrowed)
        };
        let answer = match (name, argc) {
            (b"LENGTH", 1) => crate::ir::FoldedValue::Length(u32::try_from(arg()?.len()).ok()?),
            (b"SUBSTR", 3) => {
                // Last push first. Valid at every DIGITS setting.
                let [len @ b'0'..=b'9'] = *arg()? else {
                    return None;
                };
                let [at @ b'1'..=b'9'] = *arg()? else {
                    return None;
                };
                let mut bytes = Vec::new();
                crate::builtin::string::substr_bytes(
                    None,
                    &mut bytes,
                    &arg()?,
                    usize::from(at - b'1'),
                    Some(usize::from(len - b'0')),
                    b' ',
                )
                .ok()?;
                crate::ir::FoldedValue::Text(correxxt_core::CarriedText::new(&bytes)?)
            }
            _ => return None,
        };
        Some(crate::ir::FoldedCall {
            site,
            target: crate::builtin::resolve(name)?,
            answer,
        })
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
    fn joins_respect_both_storage_limits_and_the_original_op_count() {
        let mut pool = Constants::new();
        let mut ops = vec![
            Op::Const {
                dst: 0,
                konst: pool.intern(&[b'x'; 63]),
            },
            Op::Const {
                dst: 1,
                konst: pool.intern(b"y"),
            },
        ];
        assert!(!pool.join(&mut ops, 0, Operator::Concatenate, 0, 1));
        pool.join_room = 1;
        assert!(!pool.join(&mut ops, 0, Operator::Blank, 0, 1));
        assert!(pool.join(&mut ops, 0, Operator::Concatenate, 0, 1));

        let source = b"y = x || ('a' || 'b')";
        let compact = compile_for_test(source).unwrap();
        let mut widths = Widths::REAL;
        assert!(widths.set("ops", u64::cast_from(compact.ops.len()) + 1));
        assert!(matches!(
            widths.lowered(|| compile_for_test(source)),
            Err(Refused::Body(Width::Ops))
        ));
    }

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

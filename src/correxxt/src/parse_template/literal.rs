use super::trigger::numeric_step;
use super::*;
use crate::plan::PlanShape;
use correxxt_core::CarriedText;
use correxxt_parse::{CodeBody, NodeKind, SymbolTable};

/// The slot writes for a literal source and a template whose positions and
/// target values are known independently of the running activation.
pub(crate) fn literal_writes(
    body: &CodeBody,
    parse: &Parse,
    plan: &PlanShape,
    symbols: &SymbolTable,
) -> Option<Vec<(u32, CarriedText)>> {
    let ParseSource::Value(Some(expression)) = &parse.source else {
        return None;
    };
    let NodeKind::Literal(bytes) = *body.exprs.node(*expression).kind() else {
        return None;
    };
    let bytes = body.exprs.bytes(bytes);
    if parse.upper || parse.lower || crate::value::canonical_small_int(bytes).is_some() {
        return None;
    }
    let mut cursor = Cursor::new(bytes.len());
    let mut writes = Vec::new();
    for trigger in &parse.template {
        let trigger = trigger.as_ref()?;
        if let Some(operand) = trigger.place.expression() {
            let operand = match *body.exprs.node(operand).kind() {
                NodeKind::Literal(operand) => body.exprs.bytes(operand),
                NodeKind::Constant(id) => symbols.name(id).as_bytes(),
                _ => return None,
            };
            match trigger.place {
                TriggerPlace::Text(_) => cursor.find(bytes, operand, parse.caseless),
                place => {
                    // Every one-digit position fits even NUMERIC DIGITS 1
                    // (r[parse.patterns.number]). Wider operands are checked
                    // against the settings in force when the clause runs.
                    let &[digit] = operand else { return None };
                    if !digit.is_ascii_digit() {
                        return None;
                    }
                    cursor.go(numeric_step(place, usize::from(digit - b'0'))?);
                }
            }
        } else {
            cursor.go(Step::Rest);
        }
        for (index, target) in trigger.targets.iter().enumerate() {
            let piece = if index + 1 == trigger.targets.len() {
                cursor.rest()
            } else {
                cursor.word(bytes)
            };
            let Some(target) = target else { continue };
            let id = body.expr(*target).variable()?;
            let slot = u32::try_from(plan.slot_for_symbol(id)?).ok()?;
            // Inline pieces can live in the plan without adding GC roots.
            writes.push((slot, CarriedText::new(&bytes[piece])?));
        }
    }
    (!writes.is_empty()).then_some(writes)
}

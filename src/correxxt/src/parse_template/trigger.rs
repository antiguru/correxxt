use super::*;

/// The [`Step`] to the place of a numeric trigger whose number is `number`, or `None` for a trigger
/// that has no number.
pub(super) fn numeric_step(place: TriggerPlace, number: usize) -> Option<Step> {
    Some(match place {
        TriggerPlace::Rest | TriggerPlace::Text(_) => return None,
        TriggerPlace::At(_) => Step::At(number),
        TriggerPlace::Forward(_) => Step::Forward(number),
        TriggerPlace::Backward(_) => Step::Backward(number),
        TriggerPlace::LengthForward(_) => Step::LengthForward(number),
        TriggerPlace::LengthBackward(_) => Step::LengthBackward(number),
    })
}
use correxxt_parse::{ExprRef, NodeKind};

impl Interp {
    /// Evaluates one trigger's operand, if it has one, and moves the cursor.
    #[inline(always)]
    pub(super) fn apply_trigger(
        &mut self,
        code: &Code<'_>,
        trigger: &ParseTrigger,
        caseless: bool,
        source: &SourceText,
        cursor: &mut Cursor,
        indent: usize,
    ) -> Result<(), Failure> {
        let Some(operand) = trigger.place.expression() else {
            cursor.go(Step::Rest);
            return Ok(());
        };
        let operand = code.body.expr(operand);
        // Read before the operand only to gate the literal search, which
        // evaluates nothing; the `>>>` line below reads it again, after an
        // operand that may have changed it (`(trace('R'))`).
        let results = self.trace_mode().results;
        // **A literal pattern is searched for as the bytes it spells** when
        // no line will show it: its value would be a string holding exactly
        // those bytes, which is its own string value, so building it changes
        // nothing a search can see.
        if let TriggerPlace::Text(_) = trigger.place
            && let NodeKind::Literal(needle) = *operand.exprs().node(operand.id()).kind()
            && !results
            && !self.tracing_intermediates()
        {
            let string = source.bytes(self);
            cursor.find(string, operand.exprs().bytes(needle), caseless);
            return Ok(());
        }
        let value = self.trigger_operand(code, operand)?;
        self.apply_trigger_value(trigger, caseless, value, source, cursor, indent)
    }

    /// [`Interp::apply_trigger`] once the operand of a trigger that has one is
    /// evaluated: its `>>>` line, its conversion and the cursor's movement.
    #[inline(always)]
    pub(super) fn apply_trigger_value(
        &mut self,
        trigger: &ParseTrigger,
        caseless: bool,
        value: ObjRef,
        source: &SourceText,
        cursor: &mut Cursor,
        indent: usize,
    ) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        if self.trace_mode().results {
            let rendered = self.traced_string_value_text(value)?;
            self.trace_result(indent, &rendered);
        }
        match trigger.place {
            // Convert before borrowing the source because conversion can allocate.
            // Both source and needle bytes are borrowed only for the search.
            TriggerPlace::Text(_) => {
                let needle = self.required_string_value(value)?;
                // The operand's earlier root still protects an unchanged answer.
                if needle != value {
                    self.roots.activity_mut().push_temp(needle);
                }
                let needle = self.render(needle);
                cursor.find(source.bytes(self), needle.text(self), caseless);
                Ok(())
            }
            _ => {
                // 26.4, and the conversion is bounded by the **active**
                // `NUMERIC DIGITS` rather than by a fixed width. For example
                // `numeric digits 2; parse value d with p +(100) q` is 26.4, as
                // are a fractional operand, a non-numeric one and a negative
                // one. The substitution is the operand's own rendering --
                // `found "1E2"` for `+(1e2)`, which is D15's rule showing
                // through rather than a re-rendering here.
                let offset = match self.whole_nonneg(value) {
                    Some(offset) => Some(offset),
                    None => self.whole_nonneg_requested(value)?,
                };
                let Some(offset) = offset else {
                    // The one place the operand's own rendering is still
                    // owned, and it is the raise's substitution.
                    return Err(Raised::syntax(26, 4, vec![self.to_text(value).to_vec()]).into());
                };
                // Clamped rather than checked: an offset past `usize` is
                // indistinguishable from one past the string's own end, and
                // every operation below treats those the same way.
                let offset = usize::try_from(offset).unwrap_or(usize::MAX);
                if let Some(step) = numeric_step(trigger.place, offset) {
                    cursor.go(step);
                }
                Ok(())
            }
        }
    }

    /// A trigger's operand value where it is a literal, a constant or a
    /// simple variable, read in place, and echoed under `TRACE I`. Any other
    /// operand is the stream's to evaluate, before the run that takes it: the
    /// engine takes a clause whole only where it has none, and one that
    /// reaches here is reported as a compiler gap.
    #[inline(always)]
    fn trigger_operand(
        &mut self,
        code: &Code<'_>,
        operand: ExprRef<'_>,
    ) -> Result<ObjRef, Failure> {
        if !self.tracing_intermediates() {
            match *operand.exprs().node(operand.id()).kind() {
                NodeKind::Literal(bytes) => return Ok(self.literal(operand.exprs().bytes(bytes))),
                NodeKind::Constant(id) => {
                    return Ok(self.literal(code.symbols.name(id).as_bytes()));
                }
                NodeKind::Variable(id) => {
                    return self.read_symbol(code, None, crate::eval::SymbolRead::Simple, id, None);
                }
                _ => {}
            }
        }
        self.traced_operand(code, operand)
    }

    /// [`Interp::trigger_operand`] under `TRACE I`, out of line: a literal
    /// and a simple variable are read in place and echoed as the stream's
    /// `TraceLiteral` and `TraceRead` echo them, rooted first, since a trace
    /// line can run Rexx code that collects.
    #[cold]
    #[inline(never)]
    fn traced_operand(&mut self, code: &Code<'_>, operand: ExprRef<'_>) -> Result<ObjRef, Failure> {
        let value = match *operand.exprs().node(operand.id()).kind() {
            NodeKind::Literal(bytes) => self.literal(operand.exprs().bytes(bytes)),
            NodeKind::Constant(id) => self.literal(code.symbols.name(id).as_bytes()),
            NodeKind::Variable(id) => {
                let value =
                    self.read_symbol(code, None, crate::eval::SymbolRead::Simple, id, None)?;
                self.roots.activity_mut().push_temp(value);
                self.echo_symbol_read(code, id, value)?;
                return Ok(value);
            }
            _ => return Err(Loud::parse_part_not_walked().into()),
        };
        self.roots.activity_mut().push_temp(value);
        self.echo_literal(value);
        Ok(value)
    }
}

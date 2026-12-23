use super::*;
use correxxt_parse::{ExprRef, ExprView};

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
            cursor.move_to_end();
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
        if let (TriggerPlace::Text(_), ExprView::Literal(needle)) = (trigger.place, operand.kind())
            && !results
            && !self.tracing_intermediates()
        {
            let string = source.bytes(self);
            if caseless {
                cursor.caseless_search(string, needle);
            } else {
                cursor.search(string, needle);
            }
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
        // `>>>` for the operand, after its own `>L>`/`>V>` and before
        // the conversion that can fail: `integerTrigger` traces and only then
        // converts, so the operand's own value line is emitted even on the
        // 26.4 path. **Copied only where a copy is needed**, which is neither
        // of the two arms below. `trace_result` returns at once unless
        // `results` is on, and a search reads the bytes where they already
        // are: `Cursor` is a local of `exec_parse` rather than a field, so a
        // shared borrow of the value can be live while it is written to. The
        // unconditional `to_vec` here was 5.2% of every allocation
        // `samples/rexxcps.rex` made -- one per trigger, on a program whose
        // templates are mostly numeric triggers that never look at the bytes
        // at all.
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
                if caseless {
                    cursor.caseless_search(source.bytes(self), needle.text(self));
                } else {
                    cursor.search(source.bytes(self), needle.text(self));
                }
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
                //
                // **An object that is not a string is read through its string
                // value** (`requested_number`, `numberValue`'s own
                // protocol), so a `MutableBuffer` of `3` is the position 3.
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
                match trigger.place {
                    TriggerPlace::Forward(_) => cursor.forward(offset),
                    TriggerPlace::Backward(_) => cursor.backward(offset),
                    TriggerPlace::At(_) => cursor.absolute(offset),
                    TriggerPlace::LengthForward(_) => cursor.forward_length(offset),
                    TriggerPlace::LengthBackward(_) => cursor.backward_length(offset),
                    // Handled above.
                    TriggerPlace::Rest | TriggerPlace::Text(_) => {}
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
            match operand.kind() {
                ExprView::Literal(bytes) => return Ok(self.literal(bytes)),
                ExprView::Constant(id) => {
                    return Ok(self.literal(code.symbols.name(id).as_bytes()));
                }
                ExprView::Variable(id) => {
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
        let value = match operand.kind() {
            ExprView::Literal(bytes) => self.literal(bytes),
            ExprView::Constant(id) => self.literal(code.symbols.name(id).as_bytes()),
            ExprView::Variable(id) => {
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

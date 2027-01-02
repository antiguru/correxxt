//! The template walk as the compiled stream drives it. [`Op::ParseBegin`]
//! takes the first parse string and walks the entries up to the first whose
//! operand the stream evaluates, and each [`Op::ParseRun`] walks one such
//! entry, with its operand from a register, and the entries after it up to
//! the next. A walk also stops at each message-term target it reaches, whose
//! parts the stream evaluates and whose setter it sends, and a run goes on
//! from the target after it. Inside one op the walk is the template
//! engine's own loop, with the cursor in locals; between two ops it lives in
//! registers of the clause's own frame, so it is rooted, it is the frame's to
//! move and to drop, and a nested activation that parses has a walk of its
//! own.
//!
//! [`Op::ParseBegin`]: crate::ir::Op::ParseBegin
//! [`Op::ParseRun`]: crate::ir::Op::ParseRun

use super::*;
use crate::ir::ParseOpening;
use correxxt_core::RegFrame;
use correxxt_parse::Instruction;
use correxxt_parse::InstructionKind;

#[cfg(test)]
thread_local! {
    pub(crate) static SPLITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many registers one compiled walk keeps, from its base.
pub(crate) const WALK_REGISTERS: u16 = 5;
/// How many a walk keeps that can stop at a message-term target: the
/// filed section, the place to resume and the piece held, past the
/// [`WALK_REGISTERS`].
pub(crate) const STOPPING_WALK_REGISTERS: u16 = 10;

/// The parse string: a string that is its own string value.
const SOURCE: u16 = 0;
/// The number the parse string renders, which a piece covering the whole
/// string assigns, or `.nil`.
const ORIGIN: u16 = 1;
/// What [`Cursor::between`] answers, as small integers: all of the cursor that a run which starts
/// at a trigger needs.
const BETWEEN: [u16; 2] = [2, 3];
/// `PARSE ARG`: the argument the next template reads.
const NEXT_ARGUMENT: u16 = 4;
/// What [`Cursor::within`] answers, filed only where the walk stopped at a message-term target.
const WITHIN: [u16; 3] = [5, 6, 7];
/// Filed with them: the target after the one stopped at, and the trace
/// setting taken for the trigger's targets ([`Resume`]).
const RESUME: u16 = 8;
/// The piece the target stopped at is assigned.
pub(crate) const HELD: u16 = 9;

/// How a walk takes the first trigger of the entries it is given: its
/// pattern as the template has it, with an operand the stream evaluated, or
/// past the targets a stopped walk already assigned.
#[derive(Clone, Copy)]
enum Start {
    Pattern,
    Operand(ObjRef),
    Resume(Resume),
}

/// Where a run picks up a walk that stopped at a message-term target: the
/// target after it, in the trigger the walk was in, and the trace setting
/// the walk took for that trigger's targets, which the rest of them keep
/// (`Interp::assign_targets`).
#[derive(Clone, Copy)]
pub(super) struct Resume {
    pub(super) target: usize,
    pub(super) traced: TraceMode,
}

impl Resume {
    /// The small integer [`RESUME`] holds: the target, and the two trace
    /// flags below it.
    fn filed(self) -> ObjRef {
        position(
            self.target << 2
                | usize::from(self.traced.results) << 1
                | usize::from(self.traced.intermediates),
        )
    }

    /// The resume [`Resume::filed`] filed at `base`.
    fn read(registers: RegFrame<'_>, base: u16) -> Resume {
        let filed = at(registers, base, RESUME);
        let mut traced = TraceMode::OFF;
        traced.results = filed & 2 != 0;
        traced.intermediates = filed & 1 != 0;
        Resume {
            target: filed >> 2,
            traced,
        }
    }
}

/// Where a walk stopped at a message-term target: where it picks up again,
/// and the target's piece.
pub(super) struct Stop {
    resume: Resume,
    value: ObjRef,
}

/// A position or count as the small integer a register holds. A string is
/// far shorter than the range a small integer covers.
fn position(at: usize) -> ObjRef {
    i64::try_from(at)
        .ok()
        .and_then(ObjRef::small_int)
        .unwrap_or(ObjRef::NIL)
}

/// The position a register filed by [`position`] holds.
fn at(registers: RegFrame<'_>, base: u16, offset: u16) -> usize {
    match registers.get(base + offset).decode() {
        Decoded::SmallInt(at) => usize::try_from(at).unwrap_or(0),
        _ => 0,
    }
}

/// The `PARSE` a walk op's clause is.
fn parse_of(clause: &Instruction) -> Result<&Parse, Failure> {
    match &clause.kind {
        InstructionKind::Parse(parse)
        | InstructionKind::Arg(parse)
        | InstructionKind::Pull(parse) => Ok(parse),
        kind => Err(Loud::instruction(kind).into()),
    }
}

/// The first parse string a compiled walk takes, as its opening has it.
enum Opened {
    /// A value, asked for its string value where it is not one.
    Value(ObjRef),
    /// A line read or built by the interpreter, in a pool buffer.
    Line(Vec<u8>),
}

/// One walk in hand: the parse string, the cursor over it, and for `PARSE
/// ARG` the argument the next template reads. Under a fold that changes the
/// string, `source` is the folded copy in a pool buffer, and `value` is the
/// unfolded string, which is what is filed: each op folds it again. A parse
/// string rendered from a number or an object is in a pool buffer too, with
/// `value` the value rendered, which is filed the same way: each op renders
/// it again, which sends nothing. A line read or built by the interpreter is
/// in a pool buffer with `value` `.nil` until the walk is filed, which makes
/// the line, folded as the walk has it, a string of its own.
struct Walk {
    value: ObjRef,
    source: SourceText,
    cursor: Cursor,
    next_argument: usize,
}

impl Interp {
    /// `value` as a parse string read in place, and the number a whole-string
    /// piece assigns: what [`Interp::source_text`] answers for a string that
    /// is its own string value and needs no rendering, or `None` for any
    /// other value, which [`Interp::converted_parse_source`] renders.
    fn plain_parse_source(&self, value: ObjRef) -> Option<(SourceText, Option<ObjRef>)> {
        match value.decode() {
            Decoded::Text(inline) => Some((SourceText::Inline(inline), None)),
            Decoded::SmallInt(number) => crate::value::small_int_inline_text(number)
                .map(|inline| (SourceText::Inline(inline), Some(value))),
            Decoded::Heap { .. } => self.heap.body_text(value).map(|bytes| {
                (
                    SourceText::Text {
                        value,
                        length: bytes.len(),
                    },
                    None,
                )
            }),
            _ => None,
        }
    }

    /// [`Interp::plain_parse_source`], folded under `parse`'s `UPPER` or
    /// `LOWER` as [`Interp::fold_parse_source`] folds it.
    #[inline(always)]
    fn folded_parse_source(
        &mut self,
        parse: &Parse,
        value: ObjRef,
    ) -> Option<(SourceText, Option<ObjRef>)> {
        match self.plain_parse_source(value) {
            Some((source, None)) if parse.upper || parse.lower => {
                self.fold_parse_source(parse, source)
            }
            plain => plain,
        }
    }

    /// A string's `source`, which [`Interp::plain_parse_source`] answered,
    /// under `parse`'s `UPPER` or `LOWER`: a string the fold leaves as it is
    /// is still read in place, as [`Interp::exec_parse`] reads it. One the
    /// fold changes is folded into a handle of its own where it is short
    /// enough to be carried in one, which a whole-string piece then assigns,
    /// and otherwise copied into a pool buffer and folded there. A tagged
    /// integer, the one source with a number to assign, never comes here
    /// ([`Interp::folded_parse_source`]): it has only digits and a sign,
    /// which no fold changes.
    #[inline(never)]
    fn fold_parse_source(
        &mut self,
        parse: &Parse,
        source: SourceText,
    ) -> Option<(SourceText, Option<ObjRef>)> {
        let origin = None;
        if let SourceText::Inline(inline) = &source {
            if unfolded(parse, inline) {
                return Some((source, origin));
            }
            let mut scratch = [0u8; 16];
            let folded = scratch.get_mut(..inline.len())?;
            folded.copy_from_slice(inline);
            fold(parse, folded);
            let handle = ObjRef::inline_text(folded)?;
            return match handle.decode() {
                Decoded::Text(text) => Some((SourceText::Inline(text), Some(handle))),
                _ => None,
            };
        }
        if unfolded(parse, source.bytes(self)) {
            return Some((source, origin));
        }
        let mut buffer = self.take_parse_buffer();
        buffer.extend_from_slice(source.bytes(self));
        fold(parse, &mut buffer);
        Some((SourceText::Owned(buffer), None))
    }

    /// `value`, a string value already asked for, as a parse string under
    /// `parse`'s fold, and the number a whole-string piece assigns: read in
    /// place where [`Interp::folded_parse_source`] takes it, and otherwise
    /// rendered into a pool buffer as [`Interp::source_text`] renders it, a
    /// number to its digits and an object to the text a clear
    /// required-string latch vouches for. Nothing here sends a message.
    fn converted_parse_source(
        &mut self,
        parse: &Parse,
        value: ObjRef,
    ) -> (SourceText, Option<ObjRef>) {
        if let Some(found) = self.folded_parse_source(parse, value) {
            return found;
        }
        self.rendered_parse_source(parse, value)
    }

    /// [`Interp::converted_parse_source`] for a value it does not read in
    /// place, out of line since a parse string is nearly always a string.
    #[cold]
    #[inline(never)]
    fn rendered_parse_source(
        &mut self,
        parse: &Parse,
        value: ObjRef,
    ) -> (SourceText, Option<ObjRef>) {
        let folding = (parse.upper || parse.lower).then_some(parse);
        let (mut source, origin) = self.rendered_source(value, folding);
        if let SourceText::Owned(buffer) = &mut source {
            fold(parse, buffer);
        }
        (source, origin)
    }

    /// A walk over `value`, a string value already asked for, from its
    /// origin, under `parse`'s fold.
    fn walk_over(&mut self, parse: &Parse, value: ObjRef, next_argument: usize) -> Walk {
        let (source, origin) = self.converted_parse_source(parse, value);
        let mut cursor = Cursor::new(source.len());
        cursor.origin = origin;
        Walk {
            value,
            source,
            cursor,
            next_argument,
        }
    }

    /// A walk over `value`, a parse string as the clause has it, from its
    /// origin: read in place where it is a string, and otherwise asked for
    /// its string value first, as the template engine asks for it, which can
    /// run a `makeString` method.
    #[inline(always)]
    fn walk_from(
        &mut self,
        parse: &Parse,
        value: ObjRef,
        next_argument: usize,
    ) -> Result<Walk, Failure> {
        let (value, source, origin) = match self.folded_parse_source(parse, value) {
            Some((source, origin)) => (value, source, origin),
            None => self.asked_parse_source(parse, value)?,
        };
        let mut cursor = Cursor::new(source.len());
        cursor.origin = origin;
        Ok(Walk {
            value,
            source,
            cursor,
            next_argument,
        })
    }

    /// The string value of `value`, which is not a string, and what
    /// [`Interp::converted_parse_source`] answers for it.
    #[cold]
    #[inline(never)]
    fn asked_parse_source(
        &mut self,
        parse: &Parse,
        value: ObjRef,
    ) -> Result<(ObjRef, SourceText, Option<ObjRef>), Failure> {
        let converted = self.required_string_value(value)?;
        let (source, origin) = self.converted_parse_source(parse, converted);
        Ok((converted, source, origin))
    }

    /// The argument `PARSE ARG` reads for template `at`, as a parse string:
    /// an omitted or absent one is the null string.
    fn argument_parse_value(&self, at: usize) -> ObjRef {
        match self.activity.call_context.arguments.get(at) {
            Some(Some(argument)) => *argument,
            Some(None) | None => ObjRef::inline_text(b"").unwrap_or(ObjRef::NIL),
        }
    }

    /// Files `walk` in the registers from `base`, for the op that goes on
    /// with it, and, where it `stopped` at a message-term target, the rest of
    /// its cursor, where it picks up again and the target's piece.
    #[inline]
    fn file_walk(
        registers: RegFrame<'_>,
        base: u16,
        walk: &Walk,
        stopped: Option<Stop>,
    ) -> Result<(), Failure> {
        if let Some(stop) = stopped {
            return Self::file_stop(registers, base, walk, stop);
        }
        Self::file_cursor(registers, base, walk);
        Ok(())
    }

    /// The [`WALK_REGISTERS`] of [`Interp::file_walk`]: the parse string and
    /// where in it the walk is.
    #[inline]
    fn file_cursor(registers: RegFrame<'_>, base: u16, walk: &Walk) {
        let cursor = &walk.cursor;
        registers.set(base + SOURCE, walk.value);
        registers.set(base + ORIGIN, cursor.origin.unwrap_or(ObjRef::NIL));
        for (register, held) in BETWEEN.into_iter().zip(cursor.between()) {
            registers.set(base + register, position(held));
        }
        registers.set(base + NEXT_ARGUMENT, position(walk.next_argument));
    }

    /// [`Interp::file_walk`] for a walk that stopped at a target: the
    /// cursor, then where in the section it stopped and what it holds.
    #[cold]
    fn file_stop(
        registers: RegFrame<'_>,
        base: u16,
        walk: &Walk,
        stop: Stop,
    ) -> Result<(), Failure> {
        // The validator answers for the [`WALK_REGISTERS`] alone: it cannot
        // see which templates stop, so a stop checks the rest here.
        if base == crate::ir::Op::ARG_OMITTED
            || u32::from(base) + u32::from(STOPPING_WALK_REGISTERS) > u32::from(registers.len())
        {
            return Err(Loud::parse_part_not_walked().into());
        }
        Self::file_cursor(registers, base, walk);
        let cursor = &walk.cursor;
        for (register, held) in WITHIN.into_iter().zip(cursor.within()) {
            registers.set(base + register, position(held));
        }
        registers.set(base + RESUME, stop.resume.filed());
        registers.set(base + HELD, stop.value);
        Ok(())
    }

    /// The walk [`Interp::file_walk`] filed from `base`, its parse string
    /// folded again under the clause's fold.
    fn filed_walk(&mut self, parse: &Parse, registers: RegFrame<'_>, base: u16) -> Walk {
        let value = registers.get(base + SOURCE);
        let mut walk = self.walk_over(parse, value, at(registers, base, NEXT_ARGUMENT));
        let origin = registers.get(base + ORIGIN);
        walk.cursor.origin = (origin != ObjRef::NIL).then_some(origin);
        walk.cursor
            .restore_between(BETWEEN.map(|register| at(registers, base, register)));
        walk
    }

    /// Template entries `from..to` of `parse` applied to `walk`, the first
    /// trigger as `start` says: with the operand the stream evaluated, or
    /// from the target after the one the walk stopped at: a trigger and then its
    /// targets, or a comma, which steps to the next parse string
    /// (`r[parse.multiple.comma]`). Stops at the first message-term target
    /// it reaches, and answers where.
    fn walk_entries(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        from: usize,
        to: usize,
        mut start: Start,
        walk: &mut Walk,
    ) -> Result<Option<Stop>, Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        for entry in parse.template.get(from..to).unwrap_or(&[]) {
            let Some(trigger) = entry else {
                // The next argument for `PARSE ARG`, and the null string for
                // every other source, parsed from its first character. An
                // argument that is not a string is asked for its string value
                // here, at its comma, after the targets before it are
                // assigned, as the template engine asks for it.
                let next = match parse.source {
                    ParseSource::Arg => {
                        walk.next_argument += 1;
                        self.argument_parse_value(walk.next_argument - 1)
                    }
                    _ => ObjRef::inline_text(b"").unwrap_or(ObjRef::NIL),
                };
                let next = self.walk_from(parse, next, walk.next_argument)?;
                let spent = std::mem::replace(walk, next);
                self.give_source(spent.source);
                if self.traced_mode().results {
                    self.trace_walk_source(walk)?;
                }
                continue;
            };
            let (first, traced) = match std::mem::replace(&mut start, Start::Pattern) {
                Start::Resume(resume) => (resume.target, resume.traced),
                start => {
                    match start {
                        Start::Operand(value) => self.apply_trigger_value(
                            trigger,
                            parse.caseless,
                            value,
                            &walk.source,
                            &mut walk.cursor,
                            indent,
                        )?,
                        _ => {
                            self.apply_trigger(
                                code,
                                trigger,
                                parse.caseless,
                                &walk.source,
                                &mut walk.cursor,
                                indent,
                            )?;
                        }
                    }
                    // A refused line of the pattern stops the clause before
                    // the targets to its left are assigned.
                    self.raise_refused_trace()?;
                    (0, self.traced_mode())
                }
            };
            if let Some((target, value)) = self.assign_targets(
                code,
                trigger,
                &walk.source,
                &mut walk.cursor,
                indent,
                first,
                traced,
            )? {
                return Ok(Some(Stop {
                    resume: Resume {
                        target: target + 1,
                        traced,
                    },
                    value,
                }));
            }
        }
        Ok(None)
    }

    /// Check the entire shape before the first effect. Either missing
    /// value can run NOVALUE and coercion can call user code. Read both
    /// slots without triggering either, or let the walk start from scratch.
    fn split_var(&mut self, code: &Code<'_>, parse: &Parse) -> Result<bool, Failure> {
        let mode = self.traced_mode();
        if mode.results || mode.intermediates {
            return Ok(false);
        }
        let (ParseSource::Var(id), [Some(left), Some(right)]) =
            (&parse.source, parse.template.as_slice())
        else {
            return Ok(false);
        };
        let (TriggerPlace::Text(pattern), [Some(a)], [Some(b)]) = (
            left.place,
            left.targets.as_slice(),
            right.targets.as_slice(),
        ) else {
            return Ok(false);
        };
        let slot = |expr| {
            code.body
                .expr(expr)
                .variable()
                .and_then(|sym| code.slot_for(sym))
        };
        let frame = self.activation().frame;
        let read = |at| self.variable(frame, at);
        let (Some(value), Some(needle), Some(a), Some(b)) = (
            code.slot_for(*id).and_then(read),
            slot(pattern).and_then(read),
            slot(*a),
            slot(*b),
        ) else {
            return Ok(false);
        };
        let (Some((source, origin)), Some((pattern, _))) = (
            self.plain_parse_source(value),
            self.plain_parse_source(needle),
        ) else {
            return Ok(false);
        };

        // A destination may alias either input. Keep the source alive for
        // the second carve, and use the normal cursor and whole-piece rules.
        self.roots.activity_mut().push_temp(value);
        let mut cursor = Cursor::new(source.len());
        cursor.origin = origin;
        cursor.find(source.bytes(self), pattern.bytes(self), parse.caseless);
        self.raise_refused_trace()?;
        let (_, first) = self.take_piece(&source, &mut cursor, true);
        self.roots.activity_mut().push_temp(first);
        self.set_variable(frame, a, first);
        self.raise_refused_trace()?;
        // A carve copies its bytes before allocating. Stress the gap
        // after an alias overwrites the source, before reading it again.
        #[cfg(test)]
        if self.stress_collect {
            self.collect_if_due();
        }
        cursor.go(Step::Rest);
        let (_, last) = self.take_piece(&source, &mut cursor, true);
        self.roots.activity_mut().push_temp(last);
        self.set_variable(frame, b, last);
        self.raise_refused_trace()?;
        self.serve_posted_halt();
        #[cfg(test)]
        SPLITS.set(SPLITS.get() + 1);
        Ok(true)
    }

    /// [`crate::ir::Op::ParseBegin`]: takes the first parse string of the
    /// clause and walks its entries up to `to`, and answers whether the
    /// compiled walk took the clause. It does not for `PARSE VAR` into words
    /// alone, or for the literal pieces the plan prepared where a line will
    /// be traced, and [`Interp::exec_parse`] then runs the clause whole, with
    /// nothing done that it would do again. Any other clause it walks, and
    /// traces the walk's lines as the engine would. A parse string that is not a
    /// string is asked for its string value here, as the template engine asks
    /// for it, which can run a `makeString` method, and a line is read or
    /// built here.
    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the op's own fields, beside the clause and the frame they index"
    )]
    pub(crate) fn parse_begin(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        registers: RegFrame<'_>,
        src: u16,
        base: u16,
        to: u16,
        opening: ParseOpening,
    ) -> Result<bool, Failure> {
        let parse = parse_of(clause)?;
        let evaluated = (src != crate::ir::Op::ARG_OMITTED).then(|| registers.get(src));
        if opening == ParseOpening::Literal {
            let traced = self.traced_mode();
            if traced.results || traced.intermediates {
                self.exec_parse(code, parse, evaluated)?;
                return Ok(false);
            }
            return Ok(true);
        }
        let opening = if opening == ParseOpening::Split {
            if self.split_var(code, parse)? {
                return Ok(true);
            }
            ParseOpening::Var
        } else {
            opening
        };
        let mut walk = match self.walked_source(code, parse, evaluated, opening)? {
            Some(Opened::Value(first)) => self.walk_from(parse, first, 1)?,
            Some(Opened::Line(line)) => Self::line_walk(parse, line),
            None => {
                self.exec_parse(code, parse, evaluated)?;
                return Ok(false);
            }
        };
        if self.traced_mode().results {
            self.trace_walk_source(&walk)?;
        }
        let to = usize::from(to);
        let stopped = self.walk_entries(code, parse, 0, to, Start::Pattern, &mut walk)?;
        if stopped.is_some() || (to < parse.template.len() && base != crate::ir::Op::ARG_OMITTED) {
            if walk.value == ObjRef::NIL
                && let SourceText::Owned(line) = &walk.source
            {
                walk.value = self.line_value(line);
            }
            Self::file_walk(registers, base, &walk, stopped)?;
        }
        self.give_source(walk.source);
        self.serve_posted_halt();
        Ok(true)
    }

    /// The first parse string the compiled walk takes; or `None` for a clause
    /// it hands to the template engine, with the source value, if any, already
    /// in `evaluated`, which the engine takes rather than evaluating or reading
    /// it again. The engine has the clause where the compiler handed it over.
    fn walked_source(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        evaluated: Option<ObjRef>,
        opening: ParseOpening,
    ) -> Result<Option<Opened>, Failure> {
        if opening == ParseOpening::Engine {
            return Ok(None);
        }
        let traced = self.traced_mode();
        if traced.results || traced.intermediates {
            return self.traced_source(code, parse, evaluated, opening);
        }
        let first = match (opening, &parse.source) {
            // Held by the register the stream evaluated it into, for the
            // whole clause.
            (ParseOpening::Value, _) => {
                evaluated.unwrap_or_else(|| ObjRef::inline_text(b"").unwrap_or(ObjRef::NIL))
            }
            // A simple name, which the compiler judged: its read is the
            // variable's value and `NOVALUE` for an unset one, whose
            // `.local~novalue` hook the read has then sent. Read once, here,
            // before any target is assigned, so a target that is the source
            // variable does not change what is parsed (`r[parse.index.order]`);
            // and rooted for the clause, because that target is then all that
            // held it, and the pieces built after it are allocations.
            (ParseOpening::Var, ParseSource::Var(id)) => {
                let (value, novalue) = self.read(code, *id);
                self.novalue_check(novalue, value)?;
                self.roots.activity_mut().push_temp(value);
                value
            }
            // A stem or a compound, read as the template engine reads it,
            // with its tail resolved and `NOVALUE` for an unset compound, and
            // rooted for the clause as a simple name is.
            (ParseOpening::Compound, ParseSource::Var(id)) => {
                let indent = self.activity.clause_state.current_value_indent;
                let value = self.read_parse_var(code, *id, indent)?;
                self.roots.activity_mut().push_temp(value);
                value
            }
            // Held by the call's own argument list.
            (ParseOpening::Arg, _) => self.argument_parse_value(0),
            // Read or built here, once for the clause.
            (ParseOpening::Line, source) => {
                let (_, line) = self.source_line(source)?;
                return Ok(Some(Opened::Line(line)));
            }
            _ => return Ok(None),
        };
        Ok(Some(Opened::Value(first)))
    }

    /// [`Interp::walked_source`] where a line will be traced: the source read
    /// and its `>K>` line traced as the template engine reads and traces them
    /// ([`Interp::parse_string`]), `>V>` and `>C>` for a variable and `>L>`
    /// for `PARSE VALUE WITH`'s null string included. `PARSE ARG` traces no
    /// `>K>`.
    #[cold]
    #[inline(never)]
    fn traced_source(
        &mut self,
        code: &Code<'_>,
        parse: &Parse,
        evaluated: Option<ObjRef>,
        opening: ParseOpening,
    ) -> Result<Option<Opened>, Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let (keyword, value) = match (opening, &parse.source) {
            (ParseOpening::Value, _) => match evaluated {
                Some(value) => ("VALUE", value),
                None => {
                    self.trace_literal(indent, b"");
                    ("VALUE", ObjRef::inline_text(b"").unwrap_or(ObjRef::NIL))
                }
            },
            (ParseOpening::Var | ParseOpening::Compound, ParseSource::Var(id)) => {
                let value = self.read_parse_var(code, *id, indent)?;
                self.roots.activity_mut().push_temp(value);
                ("VAR", value)
            }
            (ParseOpening::Arg, _) => return Ok(Some(Opened::Value(self.argument_parse_value(0)))),
            (ParseOpening::Line, source) => {
                let (keyword, line) = self.source_line(source)?;
                self.trace_parse_keyword(indent, keyword, &line)?;
                return Ok(Some(Opened::Line(line)));
            }
            _ => return Ok(None),
        };
        // The rendering exists for that line alone, and the object, not it,
        // is what the walk then asks for its string value.
        if self.traced_mode().results {
            let traced = self.traced_into_parse_buffer(value)?;
            let result = self.trace_parse_keyword(indent, keyword, &traced);
            self.give_parse_buffer(traced);
            result?;
        }
        Ok(Some(Opened::Value(value)))
    }

    /// The `>>>` line of a parse string the walk has taken up, folded, as
    /// the template engine traces each string it steps to; a refused line
    /// stops the clause before any of its targets is assigned.
    #[cold]
    #[inline(never)]
    fn trace_walk_source(&mut self, walk: &Walk) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let whole = self.copied_piece(&walk.source, 0..walk.source.len());
        self.trace_result(indent, &whole);
        self.give_parse_buffer(whole);
        self.raise_refused_trace()
    }

    /// A walk over `line`, a parse string in a pool buffer that no value
    /// holds yet, under `parse`'s fold.
    fn line_walk(parse: &Parse, mut line: Vec<u8>) -> Walk {
        fold(parse, &mut line);
        let source = SourceText::Owned(line);
        Walk {
            value: ObjRef::NIL,
            cursor: Cursor::new(source.len()),
            source,
            next_argument: 1,
        }
    }

    /// The string a line walk files, folded as the walk has it.
    #[cold]
    #[inline(never)]
    fn line_value(&mut self, line: &[u8]) -> ObjRef {
        if let Some(inline) = ObjRef::inline_text(line) {
            return inline;
        }
        let length = line.len();
        let value = self.text_bytes(Bytes::from_slice(line));
        self.charge_text(length);
        value
    }

    /// [`crate::ir::Op::ParseRun`]: template entries `from..to` of the
    /// clause applied to the walk filed from `base`, entry `from` with its
    /// operand in register `operand`, or, where that is
    /// [`crate::ir::Op::ARG_OMITTED`], from the target after the one the walk
    /// stopped at in it.
    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the op's own fields, beside the clause and the frame they index"
    )]
    pub(crate) fn parse_run(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        registers: RegFrame<'_>,
        base: u16,
        from: u16,
        to: u16,
        operand: u16,
    ) -> Result<(), Failure> {
        let parse = parse_of(clause)?;
        let mut walk = self.filed_walk(parse, registers, base);
        let start = if operand == crate::ir::Op::ARG_OMITTED {
            Start::Resume(self.resumed_walk(registers, base, &mut walk)?)
        } else {
            Start::Operand(registers.get(operand))
        };
        let to = usize::from(to);
        let stopped = self.walk_entries(code, parse, usize::from(from), to, start, &mut walk)?;
        if stopped.is_some() || to < parse.template.len() {
            Self::file_walk(registers, base, &walk, stopped)?;
        }
        self.give_source(walk.source);
        self.serve_posted_halt();
        Ok(())
    }

    /// The rest of a walk [`Interp::file_walk`] filed from `base` where it
    /// stopped at a message-term target, which the stream has since
    /// assigned: where it is in its piece, and the `>>>` line the
    /// target's piece owes under `TRACE R`, after its setter's lines, as the
    /// template engine traces a target, which stops the clause where the
    /// destination refuses it.
    #[cold]
    #[inline(never)]
    fn resumed_walk(
        &mut self,
        registers: RegFrame<'_>,
        base: u16,
        walk: &mut Walk,
    ) -> Result<Resume, Failure> {
        walk.cursor
            .restore_within(WITHIN.map(|register| at(registers, base, register)));
        let resume = Resume::read(registers, base);
        if resume.traced.results && !resume.traced.intermediates {
            let indent = self.activity.clause_state.current_value_indent;
            let piece = self.to_text(registers.get(base + HELD)).to_vec();
            self.trace_result(indent, &piece);
            self.raise_refused_trace()?;
        }
        Ok(resume)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod split_tests {
    use super::SPLITS;

    fn check(program: &[u8], output: &[u8], splits: usize) {
        let before = SPLITS.get();
        let ran = crate::execute(
            "split.rex",
            program.to_vec(),
            true,
            crate::Invocation::none(),
        );
        assert_eq!(ran.exit_code, 0, "{ran:?}");
        assert_eq!(ran.stdout, output);
        assert_eq!(SPLITS.get() - before, splits);
    }

    #[test]
    fn split_keeps_the_original_source_until_both_writes() {
        check(
            b"s=copies('abc',5)||':long right hand side'; p=':'; parse var s s (p) p; say s p",
            b"abcabcabcabcabc long right hand side\n",
            1,
        );
        check(
            b"s='long left:right hand side'; p=':'; parse var s s (p) p; say s p",
            b"long left right hand side\n",
            1,
        );
        check(
            b"s='abCd'; p='c'; parse caseless var s a (p) a; say a",
            b"d\n",
            1,
        );
        check(
            b"s=123; p='!'; parse var s a (p) b; say a length(b)",
            b"123 0\n",
            1,
        );
    }

    #[test]
    fn split_falls_back_before_a_missing_read_or_trace() {
        check(b"s='aPb'; parse var s a (p) b; say a b", b"a b\n", 0);
        check(
            b"s='a:b'; p=':'; trace i; parse var s a (p) b; trace off; say a b",
            b"a b\n",
            0,
        );
        check(
            b"s='a:b'; p=':'; parse upper var s a (p) b; say a b",
            b"A B\n",
            0,
        );
    }
}

//! The template walk as the compiled stream drives it. [`Op::ParseBegin`]
//! takes the first parse string and walks the entries up to the first whose
//! operand the stream evaluates, and each [`Op::ParseRun`] walks one such
//! entry, with its operand from a register, and the entries after it up to
//! the next. Inside one op the walk is the template engine's own loop, with
//! the cursor in locals; between two ops it lives in registers of the
//! clause's own frame, so it is rooted, it is the frame's to move and to drop,
//! and a nested activation that parses has a walk of its own.
//!
//! [`Op::ParseBegin`]: crate::ir::Op::ParseBegin
//! [`Op::ParseRun`]: crate::ir::Op::ParseRun

use super::*;
use crate::ir::{ClauseRegions, ParseOpening};
use correxxt_core::RegFrame;
use correxxt_parse::Instruction;
use correxxt_parse::InstructionKind;

/// How many registers one compiled walk keeps, from its base.
pub(crate) const WALK_REGISTERS: u16 = 5;

/// The parse string: a string that is its own string value.
const SOURCE: u16 = 0;
/// The number the parse string renders, which a piece covering the whole
/// string assigns, or `.nil`.
const ORIGIN: u16 = 1;
/// Where the last match began and one past where it ended, as small
/// integers: all of [`Cursor`] an op hands the next. The section and the word
/// position are not filed, because the entry a run starts at is a trigger,
/// and every movement and search sets them afresh from these two.
const PATTERN_START: u16 = 2;
const PATTERN_END: u16 = 3;
/// `PARSE ARG`: the argument the next template reads.
const NEXT_ARGUMENT: u16 = 4;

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
        let Some((source, origin)) = self.folded_parse_source(parse, value) else {
            return self.walk_asked(parse, value, next_argument);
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

    /// [`Interp::walk_from`] for a value that is not a string.
    #[cold]
    #[inline(never)]
    fn walk_asked(
        &mut self,
        parse: &Parse,
        value: ObjRef,
        next_argument: usize,
    ) -> Result<Walk, Failure> {
        let converted = self.required_string_value(value)?;
        Ok(self.walk_over(parse, converted, next_argument))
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
    /// with it.
    fn file_walk(registers: RegFrame<'_>, base: u16, walk: &Walk) {
        let cursor = &walk.cursor;
        registers.set(base + SOURCE, walk.value);
        registers.set(base + ORIGIN, cursor.origin.unwrap_or(ObjRef::NIL));
        registers.set(base + PATTERN_START, position(cursor.pattern_start));
        registers.set(base + PATTERN_END, position(cursor.pattern_end));
        registers.set(base + NEXT_ARGUMENT, position(walk.next_argument));
    }

    /// The walk [`Interp::file_walk`] filed from `base`, its parse string
    /// folded again under the clause's fold.
    fn filed_walk(&mut self, parse: &Parse, registers: RegFrame<'_>, base: u16) -> Walk {
        let value = registers.get(base + SOURCE);
        let mut walk = self.walk_over(parse, value, at(registers, base, NEXT_ARGUMENT));
        let origin = registers.get(base + ORIGIN);
        walk.cursor.origin = (origin != ObjRef::NIL).then_some(origin);
        walk.cursor.pattern_start = at(registers, base, PATTERN_START);
        walk.cursor.pattern_end = at(registers, base, PATTERN_END);
        walk
    }

    /// Template entries `from..to` of `parse` applied to `walk`, the first
    /// with `operand` where the stream evaluated it: a trigger and then its
    /// targets, or a comma, which steps to the next parse string
    /// (`r[parse.multiple.comma]`).
    #[expect(
        clippy::too_many_arguments,
        reason = "the clause's regions and template, the entries to walk, and the walk in hand"
    )]
    fn walk_entries(
        &mut self,
        code: &Code<'_>,
        regions: &ClauseRegions<'_>,
        parse: &Parse,
        from: usize,
        to: usize,
        mut operand: Option<ObjRef>,
        walk: &mut Walk,
    ) -> Result<(), Failure> {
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
            match operand.take() {
                Some(value) => self.apply_trigger_value(
                    trigger,
                    value,
                    &walk.source,
                    &mut walk.cursor,
                    indent,
                )?,
                None => {
                    self.apply_trigger(
                        code,
                        regions,
                        trigger,
                        &walk.source,
                        &mut walk.cursor,
                        indent,
                    )?;
                }
            }
            // A refused line of the pattern stops the clause before the
            // targets to its left are assigned.
            self.raise_refused_trace()?;
            self.assign_targets(
                code,
                regions,
                trigger,
                &walk.source,
                &mut walk.cursor,
                indent,
            )?;
        }
        Ok(())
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
        reason = "the op's own fields, beside the clause and the regions and frame they index"
    )]
    pub(crate) fn parse_begin(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        regions: &ClauseRegions<'_>,
        src: u16,
        base: u16,
        to: u16,
        opening: ParseOpening,
    ) -> Result<bool, Failure> {
        let registers = regions.registers;
        let parse = parse_of(clause)?;
        let evaluated = (src != crate::ir::Op::ARG_OMITTED).then(|| registers.get(src));
        if opening == ParseOpening::Literal {
            let traced = self.traced_mode();
            if traced.results || traced.intermediates {
                self.exec_parse(code, regions, parse, evaluated)?;
                return Ok(false);
            }
            return Ok(true);
        }
        let mut walk = match self.walked_source(code, parse, evaluated, opening)? {
            Some(Opened::Value(first)) => self.walk_from(parse, first, 1)?,
            Some(Opened::Line(line)) => Self::line_walk(parse, line),
            None => {
                self.exec_parse(code, regions, parse, evaluated)?;
                return Ok(false);
            }
        };
        if self.traced_mode().results {
            self.trace_walk_source(&walk)?;
        }
        let to = usize::from(to);
        self.walk_entries(code, regions, parse, 0, to, None, &mut walk)?;
        if to < parse.template.len() && base != crate::ir::Op::ARG_OMITTED {
            if walk.value == ObjRef::NIL
                && let SourceText::Owned(line) = &walk.source
            {
                walk.value = self.line_value(line);
            }
            Self::file_walk(registers, base, &walk);
        }
        self.give_source(walk.source);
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
    /// ([`Interp::parse_strings`]), `>V>` and `>C>` for a variable and `>L>`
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
        let whole = self.copied_piece(&walk.source, 0..walk.cursor.length);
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
    /// operand in register `operand`.
    #[inline(never)]
    #[expect(
        clippy::too_many_arguments,
        reason = "the op's own fields, beside the clause and the regions and frame they index"
    )]
    pub(crate) fn parse_run(
        &mut self,
        code: &Code<'_>,
        clause: &Instruction,
        regions: &ClauseRegions<'_>,
        base: u16,
        from: u16,
        to: u16,
        operand: u16,
    ) -> Result<(), Failure> {
        let registers = regions.registers;
        let parse = parse_of(clause)?;
        let mut walk = self.filed_walk(parse, registers, base);
        let value = registers.get(operand);
        let to = usize::from(to);
        self.walk_entries(
            code,
            regions,
            parse,
            usize::from(from),
            to,
            Some(value),
            &mut walk,
        )?;
        if to < parse.template.len() {
            Self::file_walk(registers, base, &walk);
        }
        self.give_source(walk.source);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

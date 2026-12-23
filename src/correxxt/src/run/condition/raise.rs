use super::*;
use crate::Loud;
use crate::error::FailureSites;
use crate::ir::Width;
use correxxt_core::RegFrame;
use correxxt_parse::{Instruction, InstructionKind};

/// One step of a compiled `RAISE` ([`crate::ir::Op::RaisePart`]): what the
/// instruction does with one of its expressions once it is evaluated and
/// before it evaluates the next (`r[instr.raise.order]`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RaisePart {
    /// The code of `ERROR` or `FAILURE`, or the number of `SYNTAX`, which is
    /// checked here.
    Code,
    Description,
    /// The trace line of the `ADDITIONAL` expression.
    Additional,
    /// One item of the `ARRAY` list: its trace lines.
    Item,
    /// The `ARRAY` list's array, from its items.
    Array,
    /// The `RETURN` or `EXIT` value.
    Result,
}

/// Where a compiled `RAISE` keeps what each of its parts leaves, as offsets
/// from its first register. `Code` takes two registers, `Array` takes one and
/// one more per item, and `Description`, `Additional` and `Result` take one
/// each. An absent part takes none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct RaiseLayout {
    pub(crate) code: Option<u16>,
    pub(crate) description: Option<u16>,
    pub(crate) additional: Option<u16>,
    /// The array's register. Item `k`'s value is in register `k + 1` past it.
    pub(crate) array: Option<u16>,
    pub(crate) result: Option<u16>,
    /// How many registers the parts take together.
    pub(crate) len: u16,
}

impl RaiseLayout {
    /// The layout of `raise`, `None` for a `RAISE` with no expression, which
    /// has nothing to evaluate and runs as one `Op::Exec`, or
    /// [`Width::CallArguments`] for one whose parts take more registers than
    /// a `u16` counts.
    pub(crate) fn of(raise: &Raise) -> Result<Option<RaiseLayout>, Width> {
        let items = raise.array.as_deref().unwrap_or_default();
        let any = raise.rc.is_some()
            || raise.description.is_some()
            || raise.additional.is_some()
            || items.iter().any(Option::is_some)
            || raise_has_result(raise);
        if !any {
            return Ok(None);
        }
        let mut len: u16 = 0;
        let mut take = |present: bool, width: usize| -> Result<Option<u16>, Width> {
            if !present {
                return Ok(None);
            }
            let at = len;
            len = u16::try_from(width)
                .ok()
                .and_then(|width| len.checked_add(width))
                .ok_or(Width::CallArguments)?;
            Ok(Some(at))
        };
        Ok(Some(RaiseLayout {
            code: take(raise.rc.is_some(), 2)?,
            description: take(raise.description.is_some(), 1)?,
            additional: take(raise.additional.is_some(), 1)?,
            array: take(raise.array.is_some(), items.len().saturating_add(1))?,
            result: take(raise_has_result(raise), 1)?,
            len,
        }))
    }
}

/// The operands of a `RAISE` or a `THROW`, and whether it is a `THROW`: the
/// instructions that compile to the register ops reading them.
fn raise_of(kind: &InstructionKind) -> Option<(&Raise, bool)> {
    match kind {
        InstructionKind::Raise(raise) => Some((raise, false)),
        InstructionKind::Throw(raise) => Some((raise, true)),
        _ => None,
    }
}

/// Whether `raise` has a `RETURN` or `EXIT` expression.
fn raise_has_result(raise: &Raise) -> bool {
    raise
        .result
        .as_ref()
        .is_some_and(|result| result.value.is_some())
}

/// What a `RAISE` keeps of each expression once its part has run, read from
/// the registers of [`RaiseLayout`]. Each pair is the value and an object the
/// part derived from it.
#[derive(Clone, Copy, Default)]
struct RaiseHeld {
    /// The value, and the string whose text is the code.
    code: Option<[ObjRef; 2]>,
    /// The string value of the expression.
    description: Option<ObjRef>,
    /// The value before the condition converts it, if needed.
    additional: Option<ObjRef>,
    array: Option<ObjRef>,
    result: Option<ObjRef>,
}

impl Interp {
    /// `RAISE`, in all of its forms.
    /// ```text
    /// RAISE SYNTAX n.m RETURN [e]   search from the raising activation outward
    /// RAISE SYNTAX n.m             \  the nearest activation not an internal
    /// RAISE SYNTAX n.m EXIT [e]    /  call, then outward; internal calls skip
    /// RAISE other ... RETURN [e]      search from the raising activation's CALLER
    /// RAISE other ...              \  the nearest activation not an internal
    /// RAISE other ... EXIT [e]     /  call, then its CALLER, as RETURN does
    /// ```
    /// This is a `RAISE` or `THROW` with no expression ([`RaiseLayout::of`]
    /// answers `None`), which evaluates nothing; one with an expression runs
    /// its parts from their ops (`Op::RaisePart`) and raises from the
    /// registers they left ([`Interp::raise_from_registers`]), so it is loud
    /// here. An `ARRAY` of omitted items only still traces each item.
    pub(in crate::run) fn exec_raise(
        &mut self,
        instruction: &Instruction,
        raise: &Raise,
        thrown: bool,
    ) -> Result<Flow, Failure> {
        if !matches!(RaiseLayout::of(raise), Ok(None)) {
            return Err(Loud::instruction(&instruction.kind).into());
        }
        let mut held = RaiseHeld::default();
        if let Some(items) = &raise.array {
            for _ in items {
                self.raise_item(None)?;
            }
            held.array = Some(self.raise_array(raise, &vec![None; items.len()]));
        }
        self.raise_held(raise, held, thrown)
    }

    /// [`crate::ir::Op::RaisePart`]: `part` of the `RAISE` `instruction`,
    /// from the value its expression left in register `src`, into the
    /// registers [`RaiseLayout`] gives the part. An `Item` with `src`
    /// [`crate::ir::Op::ARG_OMITTED`] is an omitted position, and `Array`'s
    /// `src` is the array's own register.
    #[inline(never)]
    pub(crate) fn raise_part(
        &mut self,
        instruction: &Instruction,
        registers: RegFrame<'_>,
        part: RaisePart,
        src: u16,
    ) -> Result<(), Failure> {
        let Some((raise, thrown)) = raise_of(&instruction.kind) else {
            return Err(Loud::instruction(&instruction.kind).into());
        };
        let pair = |[value, derived]: [ObjRef; 2]| {
            registers.set(src, value);
            registers.set(src + 1, derived);
        };
        match part {
            RaisePart::Code => pair(self.raise_code(raise, registers.get(src), thrown)?),
            RaisePart::Description => {
                let string = self.raise_description(registers.get(src))?;
                registers.set(src, string);
            }
            RaisePart::Additional => self.raise_additional_operand(raise, registers.get(src))?,
            RaisePart::Item => {
                let value = (src != crate::ir::Op::ARG_OMITTED).then(|| registers.get(src));
                self.raise_item(value)?;
            }
            RaisePart::Array => {
                let items = raise.array.as_deref().unwrap_or_default();
                let values: Vec<Option<ObjRef>> = (1..)
                    .zip(items)
                    .map(|(at, item)| item.as_ref().map(|_| registers.get(src + at)))
                    .collect();
                let array = self.raise_array(raise, &values);
                registers.set(src, array);
            }
            RaisePart::Result => self.raise_result(registers.get(src))?,
        }
        Ok(())
    }

    /// [`crate::ir::Op::ExecWith`] for a `RAISE` or a `THROW`: the condition
    /// raised or thrown from what its parts left in the registers from
    /// `base`.
    pub(crate) fn raise_from_registers(
        &mut self,
        instruction: &Instruction,
        registers: RegFrame<'_>,
        base: u16,
    ) -> Result<Flow, Failure> {
        let Some((raise, thrown)) = raise_of(&instruction.kind) else {
            return Err(Loud::instruction(&instruction.kind).into());
        };
        let Ok(Some(layout)) = RaiseLayout::of(raise) else {
            return Err(Loud::instruction(&instruction.kind).into());
        };
        let pair = |at: u16| [registers.get(base + at), registers.get(base + at + 1)];
        let held = RaiseHeld {
            code: layout.code.map(pair),
            description: layout.description.map(|at| registers.get(base + at)),
            additional: layout.additional.map(|at| registers.get(base + at)),
            array: layout.array.map(|at| registers.get(base + at)),
            result: layout.result.map(|at| registers.get(base + at)),
        };
        self.raise_held(raise, held, thrown)
    }

    /// The code part. Each option traces a `>K>` line as it is evaluated, at
    /// this clause's own indent. Measured, all five spellings:
    /// ```text
    /// raise syntax 40.4 description 'zdesc' additional 'zadd'
    ///   >K>   "SYNTAX" => "40.4"
    ///   >K>   "DESCRIPTION" => "zdesc"
    ///   >K>   "ADDITIONAL" => "zadd"
    /// raise syntax 40.4 array ('ZORKROUTINE', 7)
    ///   >K>   "SYNTAX" => "40.4"
    ///   >K>   "ARRAY" => "an Array"
    /// raise user marker description 'zdesc' return 'zret'
    ///   >K>   "DESCRIPTION" => "zdesc"
    ///   >K>   "RESULT" => "zret"
    /// ```
    /// Answers the value, which the condition object and the variable `RC`
    /// hold as it is for `ERROR` or `FAILURE`, and the string of the code.
    fn raise_code(
        &mut self,
        raise: &Raise,
        value: ObjRef,
        thrown: bool,
    ) -> Result<[ObjRef; 2], Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        self.roots.activity_mut().push_temp(value);
        // **The line renders the object and the code is its string
        // value**, which `Interp::string_value_text`'s own doc has the
        // split for: the `>K>` trace is handed the
        // object and its string request is what becomes the
        // code. Measured, `trace i` over `raise syntax (1,2)`:
        // `>K>   "SYNTAX" => "an Array"`.
        if self.traced_mode().results {
            let traced = self.traced_string_value_text(value)?;
            let keyword = String::from_utf8_lossy(&raise.condition).into_owned();
            self.trace_keyword(indent, &keyword, &traced);
        }
        // A SYNTAX code is the string request of the value. Any other code is
        // the value's text as it is now, kept as a string so that a later
        // expression that changes the object does not change the code.
        let syntax = raise.condition.as_ref() == b"SYNTAX";
        let code = match syntax {
            true => self.required_string_value(value)?,
            false => {
                let text = self.to_text(value).to_vec();
                self.text(&text)
            }
        };
        self.roots.activity_mut().push_temp(code);
        // An argument that is not an error number, or names no error that has
        // a message, fails the clause as soon as it is evaluated, before
        // DESCRIPTION and ADDITIONAL are (r[instr.raise.number],
        // r[instr.raise.order]).
        if syntax {
            let text = self.to_text(code).to_vec();
            if names_no_error(&text) {
                let mut raised = throw_syntax_condition(&text, Vec::new(), thrown);
                raised.position = u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
                raised.delivery.search = Search::Here;
                return Err(raised.into());
            }
        }
        Ok([value, code])
    }

    /// The `DESCRIPTION` part: the value's string value.
    fn raise_description(&mut self, value: ObjRef) -> Result<ObjRef, Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        // Kept, not only traced: a trapping handler reads it back through
        // `CONDITION('D')` -- measured, `raise syntax 40.4 description 'zd'`
        // trapped gives `zd` where the same raise without the clause gives
        // the null string.
        self.roots.activity_mut().push_temp(value);
        // The object on the line and its string value in the condition,
        // the same split the `rc` keyword above takes. Measured,
        // `trace i` over `raise syntax 93.900 description (1,2)
        // additional 'x'`: `>K>   "DESCRIPTION" => "an Array"`.
        if self.traced_mode().results {
            let traced = self.traced_string_value_text(value)?;
            self.trace_keyword(indent, "DESCRIPTION", &traced);
        }
        // The condition keeps the string value, taken here once, after the
        // trace line and before the next option is evaluated; a condition
        // the conversion raises is raised at this clause
        // (`r[instr.raise.description]`). A String is its own string value,
        // and any other answer, an instance of a subclass of String
        // included, is kept as a String of its text.
        let converted = self.required_string_value(value)?;
        let string = if self.is_plain_string(converted) {
            converted
        } else {
            let text = self.to_text(converted).to_vec();
            self.text(&text)
        };
        self.roots.activity_mut().push_temp(string);
        Ok(string)
    }

    /// Keep the `ADDITIONAL` value live and trace it before the next expression.
    /// The array request for `SYNTAX` waits until every expression has run.
    fn raise_additional_operand(&mut self, raise: &Raise, value: ObjRef) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        if self.traced_mode().results {
            let indent = self.activity.clause_state.current_value_indent;
            let traced = self.traced_string_value_text(value)?;
            self.trace_keyword(indent, "ADDITIONAL", &traced);
        }
        if !raise.propagate && raise.condition.as_ref() != b"SYNTAX" {
            self.activity.pending_additional = Some(value);
        }
        Ok(())
    }

    /// The `SYNTAX` condition a `Throw` call throws for the error code `code`,
    /// with the object its `ADDITIONAL` entry holds, or the error `THROW
    /// SYNTAX` gives for that code or that additional information
    /// (`r[native.calls.throw]`).
    pub(crate) fn api_thrown_syntax(
        &mut self,
        code: ObjRef,
        description: Option<Vec<u8>>,
        additional: Option<ObjRef>,
    ) -> Result<(Raised, Option<ObjRef>), Failure> {
        let code = self.required_string_value(code)?;
        self.roots.activity_mut().push_temp(code);
        let text = self.to_text(code).to_vec();
        if names_no_error(&text) {
            return Err(throw_syntax_condition(&text, Vec::new(), true).into());
        }
        let (carried, substitutions) = match additional {
            Some(value) => {
                let (carried, array) = self.syntax_additional_array(value)?;
                self.roots.activity_mut().push_temp(carried);
                let slots = self
                    .array_slots(array)
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut substitutions = Vec::with_capacity(slots.len());
                for slot in slots {
                    substitutions.push(match slot {
                        Some(item) => self.error_name_text(item)?,
                        None => Vec::new(),
                    });
                }
                (Some(carried), substitutions)
            }
            None => (None, Vec::new()),
        };
        let mut raised = throw_syntax_condition(&text, substitutions, true);
        raised.description = description;
        raised.delivery.marks.set_thrown(true);
        Ok((raised, carried))
    }

    /// The value a `SYNTAX` condition carries and the array holding its
    /// message substitutions. An `Array` subclass holds its items separately.
    fn syntax_additional_array(&mut self, value: ObjRef) -> Result<(ObjRef, ObjRef), Failure> {
        if self.array_slots(value).is_some() {
            return Ok((value, value));
        }
        self.single_dimension_request(value)?
            .ok_or_else(|| Raised::syntax_additional().into())
    }

    /// The trace lines of one `ARRAY` item, `None` for an omitted position.
    /// **The elements first, then the `>K>` line.** Measured, `trace i` /
    /// `raise syntax 40.4 array('R',,'X')`:
    /// ```text
    ///   >L>   "R"
    ///   >A>   "R"
    ///   >A>   "R"
    ///   >A>   ""
    ///   >L>   "X"
    ///   >A>   "X"
    ///   >A>   "X"
    ///   >K>   "ARRAY" => "an Array"
    /// ```
    fn raise_item(&mut self, value: Option<ObjRef>) -> Result<(), Failure> {
        let indent = self.activity.clause_state.current_value_indent;
        let Some(value) = value else {
            // An omitted position (`array (1,,3)`) **holds its place**
            // in the substitution list rather than closing up, and
            // substitutes as empty. `raise syntax 40.4 array('R',,'X')`
            // reports "maximum expected is ." (`&2` is the hole), where
            // closing up would report "maximum expected is X.".
            self.trace_argument(indent, b"");
            return Ok(());
        };
        self.roots.activity_mut().push_temp(value);
        // **No gap check here, and the absence is the decision.** A
        // real array is built from these elements and the conversion
        // `ADDITIONAL` makes therefore gets an array already and returns it
        // unchanged -- the elements are never array-converted, only
        // rendered by the substitution machinery. So `array (.array)`,
        // `array (.environment)` and `array (.array, 'b')` are all rc
        // 216, and a check on this arm would refuse all three.
        if let Some(rendered) = self.intermediate_text(value)? {
            self.trace_argument(indent, &rendered);
            self.trace_argument(indent, &rendered);
        }
        Ok(())
    }

    /// The `ARRAY` part: the array of the items themselves, which the
    /// condition object's `ADDITIONAL` is, as `ADDITIONAL`'s own value is.
    fn raise_array(&mut self, raise: &Raise, items: &[Option<ObjRef>]) -> ObjRef {
        let indent = self.activity.clause_state.current_value_indent;
        let array = self.security_arguments_array(items);
        if !raise.propagate {
            self.activity.pending_additional = Some(array);
        }
        if raise.propagate || raise.condition.eq_ignore_ascii_case(b"SYNTAX") {
            self.roots.activity_mut().push_temp(array);
        }
        // **`an Array`, verbatim and regardless of the elements** -- it is
        // the Array class's own default string form, which is what is
        // traced here (for `array ('ZORKROUTINE', 7)`).
        self.trace_keyword(indent, "ARRAY", b"an Array");
        array
    }

    /// The `RETURN`/`EXIT` part: the value's own `>K>` line -- measured for
    /// both tails: `raise user foo return 'ONEVAL'` under `trace r` traces
    /// `>K>     "RESULT" => "ONEVAL"`, and the same with `exit` traces the
    /// identical line. `RETURN`'s own instruction arm traces `>>>` instead,
    /// so this is not that path with a different indent.
    fn raise_result(&mut self, value: ObjRef) -> Result<(), Failure> {
        self.roots.activity_mut().push_temp(value);
        if let Some(rendered) = self.result_text(value)? {
            let indent = self.activity.clause_state.current_value_indent;
            self.trace_keyword(indent, "RESULT", &rendered);
        }
        Ok(())
    }

    /// The condition `raise` raises, from what its parts left. A `RAISE` with
    /// neither `PROPAGATE` nor `RETURN` raises a `SYNTAX` error in the method
    /// or program whose code it is, as an `EXIT` leaves that method or
    /// program, which is what decides whether a failed close of that owner's
    /// stream table replaces it
    /// ([`Marks::raise_owned`](crate::error::Marks::raise_owned)). Any other
    /// condition that fails here is on its way to the caller's `SIGNAL ON`
    /// trap or CATCH clause, and stands (`r[env.security.stream.close.taken]`).
    /// An `EXIT` it ends with is marked as a `RAISE`'s
    /// ([`ActivationCold::exit_raised`](crate::activation::ActivationCold::exit_raised)).
    fn raise_held(
        &mut self,
        raise: &Raise,
        held: RaiseHeld,
        thrown: bool,
    ) -> Result<Flow, Failure> {
        let mut raised = self.raise_held_unmarked(raise, held, thrown);
        if matches!(raised, Ok(Flow::Exit(_))) {
            self.activation_mut().cold_mut().exit_raised = true;
        }
        // A `PROPAGATE` marks what it passes on itself, in `raise_propagate`.
        if let Err(Failure::Raised(failure)) = &mut raised
            && !raise.propagate
            && !thrown
            && raise.result.as_ref().is_none_or(|result| result.exit)
            && failure.condition == "SYNTAX"
        {
            failure.delivery.marks.set_raise_owned(true);
        }
        raised
    }

    fn raise_held_unmarked(
        &mut self,
        raise: &Raise,
        held: RaiseHeld,
        thrown: bool,
    ) -> Result<Flow, Failure> {
        // With RETURN or EXIT, the RAISE leaves as those do
        // (`r[instr.finally.dynamic]`).
        if let Some(result) = &raise.result {
            self.finally_left_by("RAISE", result.exit)?;
        }
        if raise.propagate {
            return self.raise_propagate(raise, held, thrown);
        }
        let rc_object = match raise.condition.as_ref() {
            b"ERROR" | b"FAILURE" => held.code.map(|[value, _]| value),
            _ => None,
        };
        let rc_text = held.code.map(|[_, code]| self.to_text(code).to_vec());
        let description_object = held.description;
        let description = match held.description {
            // Kept as raised, for the report of a later THROW PROPAGATE that
            // nothing takes (`r[instr.throw.propagate]`,
            // `r[instr.throw.untrapped]`); a change to the condition object's
            // entry does not reach it.
            Some(value) if raise.condition.as_ref() != b"SYNTAX" => {
                Some(self.to_text(value).to_vec())
            }
            _ => None,
        };
        let result = held.result;
        let returns = raise.result.as_ref().is_some_and(|result| !result.exit);
        let mut additional = Vec::new();
        if thrown && raise.condition.as_ref() != b"SYNTAX" {
            return self.throw_condition(raise, rc_text, rc_object, description_object);
        }

        if raise.condition.as_ref() == b"SYNTAX" {
            // Catalogue substitution happens when the condition is raised,
            // after all operands and their trace lines have been evaluated.
            let substitutions = match held.additional {
                Some(value) => Some(self.syntax_additional_array(value)?),
                None => held.array.map(|array| (array, array)),
            };
            if let Some((carried, array)) = substitutions {
                self.activity.pending_additional = Some(carried);
                let count = self.array_slots(array).map_or(0, <[_]>::len);
                for at in 0..count {
                    // Operand evaluation and earlier string conversions can
                    // mutate this array. Read each live slot when it is used.
                    let slot = self
                        .array_slots(array)
                        .and_then(|slots| slots.get(at))
                        .copied()
                        .flatten();
                    additional.push(match slot {
                        Some(item) => self.error_name_text(item)?,
                        None => Vec::new(),
                    });
                }
            }
            let mut raised =
                throw_syntax_condition(rc_text.as_deref().unwrap_or(b""), additional, thrown);
            raised.description = description;
            self.activity.pending_description = description_object;
            raised.position = u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
            // An argument that is not an error number, or names no error that
            // has a message, fails the clause itself, in the code that holds
            // it, whatever the tail says (r[instr.raise.number]).
            let invalid = names_no_error(rc_text.as_deref().unwrap_or(b""));
            raised.delivery.marks.set_thrown(thrown);
            // Thrown, it is raised where the THROW runs, as with a RETURN
            // tail (`r[instr.throw.syntax]`).
            raised.delivery.search = if returns || invalid || thrown {
                Search::Here
            } else {
                Search::Top
            };
            // The condition object's `RESULT`.
            self.activity.pending_result = result;
            return Err(raised.into());
        }

        // Every other condition. `HALT` is the one whose untrapped default
        // action reports; the rest are silent, and both halves are below.
        let halt = raise.condition.as_ref() == b"HALT";
        // No tail, or `EXIT`: the raise leaves every internal call, and the first
        // activation that is not one raises it as `RETURN` does, from there.
        let exits = !returns;
        let sender = self.raise_sender(returns);
        let finish = |result| match exits {
            true => Flow::Exit(result),
            false => Flow::Return(result),
        };

        // This routine returns `result`, and the condition is offered to the
        // caller -- the input reader's dispatcher, where the caller is the one
        // that sent the reader's `LINEIN`.
        let caller = sender.activation;
        if self.input_dispatcher_takes(caller) {
            return Ok(finish(result));
        }
        let name: Box<[u8]> = raise.condition.clone();
        // `RC` for `ERROR`/`FAILURE` is the raise's own argument, measured at
        // `rc= 5` for `raise error 5` trapped one level up. `SYNTAX`'s own
        // `RC` is the major and is filled in by `Raised::syntax` above.
        let rc = match raise.condition.as_ref() {
            b"ERROR" | b"FAILURE" => rc_text,
            _ => None,
        };
        let compared = self.rc_object(rc_object);
        let code = self.return_code(compared, rc.as_deref());
        let keep: Vec<ObjRef> = [result, description_object].into_iter().flatten().collect();
        let trap = match caller {
            Some(_) => self.resolve_catch(code, &keep, |interp| {
                interp.trap_at_depth(sender.depth, &name, code)
            })?,
            None => None,
        };
        let refused = trap
            .as_ref()
            .is_some_and(|trap| trap.call && sender.reply_issued && result.is_some());
        if trap.is_some() && !refused {
            self.clear_taken_halt(&name)?;
        }
        match trap {
            Some(trap) if trap.call && sender.reply_issued && result.is_some() => {
                self.activity.pending_additional = None;
                Err(Raised::return_after_reply().into())
            }
            // ERROR and FAILURE are ignored as soon as a delivery is queued.
            // NOTREADY is ignored only while the handler runs.
            Some(trap)
                if trap.call
                    && matches!(raise.condition.as_ref(), b"ERROR" | b"FAILURE")
                    && caller.is_some_and(|caller| self.call_trap_delayed_at(caller, &name)) =>
            {
                self.activity.pending_additional = None;
                Ok(finish(result))
            }
            // A `CALL ON` trap resumes, so the condition waits for the
            // caller's current clause to finish -- `deliver_pending_traps`
            // has the two transcripts that pin the wait.
            Some(trap) if trap.call => {
                // Built before the raising activation is popped, which is
                // what `STACKFRAMES` and `POSITION` describe. The trap is
                // queued against the caller, but the object is the raise's.
                let queued = Raised {
                    rc: rc.clone(),
                    description: description.clone(),
                    additional: additional.clone(),
                    position: u32::try_from(self.activity.clause_state.line()).unwrap_or(0),
                    ..Raised::condition(Cow::Owned(String::from_utf8_lossy(&name).into_owned()))
                };
                // rexxref (`condtra.xml`, RESULT): the `RETURN` or `EXIT`
                // value, which is dropped.
                self.activity.pending_result = result;
                self.activity.pending_description = description_object;
                self.activity.pending_rc = rc_object;
                self.activity.pending_entries = None;
                let object = self.build_condition_object(&queued, Some(true))?;
                self.activity.pending_traps.push_back(PendingTrap {
                    condition: name,
                    rc,
                    description: description.clone(),
                    object: Some(object),
                    // The caller's own identity -- this activation is about
                    // to be popped, and `trap_at_depth` above just read
                    // that same activation's table. See the field's own doc
                    // comment for the three transcripts behind it.
                    activation: caller
                        .expect("a raise reaching here has a caller to queue against"),
                    // Set by `deliver_pending_traps` if this turns out to have
                    // been queued while a handler was running, which is not
                    // knowable here: this is the raise, not the delivery.
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    // Which `INTERPRET` fragment's queue this joins. The
                    // raising activation is about to be popped and the depth
                    // is not its own -- a fragment does not push an activation
                    // here -- so it is read straight off `Interp`, where the
                    // `Interpret` arm maintains it. A tail-less raise leaves
                    // the fragments of every level it unwinds.
                    fragment_depth: self.sender_fragment_depth(&sender),
                    trace_failure: None,
                });
                Ok(finish(result))
            }
            // A `SIGNAL ON` trap transfers, so the caller's clause is
            // abandoned rather than finished: measured, `say fun(1)` with a
            // trapped `raise user foo return 'RETVAL'` inside `fun` prints
            // nothing at all before the handler. That needs a real failure
            // unwinding this activation, not a value returned from it.
            Some(_) => {
                let mut raised = Raised::condition(condition_name(&name));
                raised.rc = rc;
                raised.set_rc_object(compared);
                raised.description = description;
                // Captured here, where the raising activation is still
                // current: it is popped by the `Flow::Return` this branch
                // does not take, and a `SIGNAL ON` handler sees the caller's
                // frame rather than this one.
                raised.position = u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
                raised.additional = additional;
                raised.delivery.search = sender.search();
                self.activity.pending_result = result;
                self.activity.pending_description = description_object;
                self.activity.pending_rc = rc_object;
                self.activity.pending_entries = None;
                Err(raised.into())
            }
            // Nothing traps it. `HALT` and `NOMETHOD` report; everything else
            // is ignored outright and the routine simply returns its value -- measured,
            // `raise user foo return 'RETVAL-88'` with no trap anywhere
            // prints `RETVAL-88` and the caller carries on.
            // An untrapped `HALT` or `NOMETHOD` is reported
            // as an ordinary error of the level that raises it.
            None if halt => {
                // The error's `ADDITIONAL` is its own, not the clause's
                // (`r[cond.halt.untrapped]`).
                self.activity.pending_additional = None;
                let mut raised = Raised::halt();
                self.deliver_untrapped_report(&mut raised, exits);
                Err(raised.into())
            }
            None if name.as_ref() == b"NOMETHOD" => {
                let mut raised = match (self.activity.pending_additional.take(), description) {
                    (Some(receiver), description) => {
                        let target = self.error_name_text(receiver)?;
                        let raised = Raised::no_method(&target, &description.unwrap_or_default());
                        // r[instr.raise.untrapped.additional]: the objects the
                        // clause supplied reach the condition's `ADDITIONAL`
                        // unconverted, so a reader that takes an item's string
                        // value runs its `MAKESTRING` then. The layout, the
                        // receiver then the description or the null string, is
                        // not specified (r[conv.error.additional]).
                        let message = match description_object {
                            Some(object) => object,
                            None => self.text(b""),
                        };
                        self.activity.pending_additional =
                            Some(self.security_arguments_array(&[Some(receiver), Some(message)]));
                        raised
                    }
                    (None, _) => Raised::syntax(97, 5, Vec::new()),
                };
                self.deliver_untrapped_report(&mut raised, exits);
                Err(raised.into())
            }
            // The `RETURN` check.
            None if sender.reply_issued && result.is_some() => {
                self.activity.pending_additional = None;
                Err(Raised::return_after_reply().into())
            }
            None if sender.api => {
                let held = Raised {
                    rc,
                    description,
                    additional,
                    position: u32::try_from(self.activity.clause_state.line()).unwrap_or(0),
                    ..Raised::condition(condition_name(&name))
                };
                // Built at the raise, as for a `CALL ON` trap: what the
                // native caller's `GetConditionInfo` answers.
                self.activity.pending_result = result;
                self.activity.pending_description = description_object;
                self.activity.pending_rc = rc_object;
                self.activity.pending_entries = None;
                let object = self.build_condition_object(&held, None)?;
                self.hold_callee_condition(held, object);
                Ok(finish(result))
            }
            // Ignored: the clause's own ADDITIONAL goes with it, and is not
            // left for the next condition raised.
            None => {
                self.activity.pending_additional = None;
                Ok(finish(result))
            }
        }
    }

    /// `THROW` of a condition other than `SYNTAX`: raised where the `THROW`
    /// runs, and offered there and at each level it then leaves to the CATCH
    /// clauses and `SIGNAL ON` traps alone (`r[instr.throw.propagation]`).
    /// The description's text is kept for the report that names it when
    /// nothing takes it (`r[instr.throw.untrapped]`).
    fn throw_condition(
        &mut self,
        raise: &Raise,
        rc_text: Option<Vec<u8>>,
        rc_object: Option<ObjRef>,
        description_object: Option<ObjRef>,
    ) -> Result<Flow, Failure> {
        let mut raised = Raised::condition(condition_name(&raise.condition));
        raised.rc = match raise.condition.as_ref() {
            b"ERROR" | b"FAILURE" => rc_text,
            _ => None,
        };
        raised.set_rc_object(self.rc_object(rc_object));
        raised.description = description_object.map(|object| self.to_text(object).to_vec());
        raised.position = u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
        raised.delivery.search = Search::Here;
        raised.delivery.marks.set_thrown(true);
        self.activity.pending_description = description_object;
        self.activity.pending_rc = rc_object;
        self.activity.pending_entries = None;
        self.activity.pending_result = None;
        Err(raised.into())
    }

    /// `RAISE PROPAGATE`: re-raise the condition whose handler is running,
    /// with what its parts left. DESCRIPTION, then ADDITIONAL or ARRAY, then
    /// the tail, as `RAISE` evaluates them; they replace what the passed-on
    /// condition carries, and a `RETURN` or `EXIT` value replaces the
    /// condition object's `RESULT`.
    fn raise_propagate(
        &mut self,
        raise: &Raise,
        held: RaiseHeld,
        thrown: bool,
    ) -> Result<Flow, Failure> {
        let description = held
            .description
            .map(|value| (value, self.to_text(value).to_vec()));
        let additional = held.additional.or(held.array);
        let result = held.result;
        let Some(active) = self
            .activation()
            .cold
            .as_deref()
            .and_then(|cold| cold.active_condition.clone())
        else {
            // Nothing to pass on: the 98.918 is this clause's own error,
            // which a failed close replaces as any other.
            return Err(Raised::syntax(98, 918, Vec::new()).into());
        };
        let mut raised =
            self.pass_on_active(raise, description, additional, result, active, thrown);
        if let Err(Failure::Raised(failure)) = &mut raised {
            // Passed on to the caller: it has come back, even where a
            // `RAISE` of the method's own code raised it, and from the drive
            // loop and an `INTERPRET` string alike.
            failure.delivery.marks.set_came_back();
            failure.delivery.marks.set_raise_owned(false);
        }
        raised
    }

    /// The part of [`Interp::raise_propagate`] that passes `active` on.
    fn pass_on_active(
        &mut self,
        raise: &Raise,
        description: Option<(ObjRef, Vec<u8>)>,
        additional: Option<ObjRef>,
        result: Option<ObjRef>,
        active: Rc<ActiveCondition>,
        thrown: bool,
    ) -> Result<Flow, Failure> {
        let mut passed = active.raised.clone();
        if let Some(object) = self.activation().condition().and_then(|c| c.object) {
            if let Some((value, text)) = description {
                self.condition_put(object, b"DESCRIPTION", value)?;
                // The replacement decides how an uncaught `THROW PROPAGATE`
                // reports it (`r[instr.throw.untrapped]`).
                passed.description = Some(text);
            }
            if let Some(value) = additional {
                self.condition_put(object, b"ADDITIONAL", value)?;
            }
        }
        if let Some(result) = result
            && let Some(object) = self.activation().condition().and_then(|c| c.object)
        {
            self.condition_put(object, b"RESULT", result)?;
        }
        // RAISE PROPAGATE raises what it passes on, thrown or not
        // (`r[instr.raise.propagate.thrown]`).
        passed.delivery.marks.set_thrown(thrown);
        if let Some(object) = self.activation().condition().and_then(|c| c.object) {
            let value = match thrown {
                true => crate::eval::LOGICAL_TRUE,
                false => crate::eval::LOGICAL_FALSE,
            };
            self.condition_put(object, b"THROWN", value)?;
        }
        if thrown {
            return Err(self.throw_propagated(passed, &active)?.into());
        }
        // By name: a trapped NOMETHOD carries its 97.1 for the untrapped
        // report, and is still re-raised as a condition.
        let returns = raise.result.as_ref().is_some_and(|result| !result.exit);
        if active.raised.condition != "SYNTAX" {
            return self.propagate_unreportable(&passed, returns, &active);
        }
        let mut raised = passed;
        raised.delivery.search = Search::Nobody;
        raised.delivery.positionless = true;
        // The level is popped and the same object re-raised. Without a `RETURN` tail, from an
        // internal call it is trapped neither by that call's parent nor by the first activation
        // that is not one, but by the caller of that activation.
        let sender = self.raise_sender(returns);
        let trapper = self.trapping_depth(&active);
        // The original condition's echo stack, put back exactly as it stood
        // when the trap cleared it: the report is the object's `TRACEBACK`.
        // `record_failure_at` is first-wins, so restoring a full `failure_site`
        // is also what stops this `raise propagate` clause recording itself
        // over the clause that actually raised -- line 8 (`say 1/0`) is echoed,
        // not line 12 (`raise propagate`) -- and the levels below the trapping
        // one seal nothing.
        let site = active.site.clone();
        let sites = self.pass_sites_on(&active, trapper, sender.depth);
        self.clear_failure_levels();
        self.activity.failure_site = site;
        self.activity.failure_sites = sites;
        // The report of the condition, should it reach the top untrapped, is
        // the object's `TRACEBACK` as it stands then, lines Rexx code added
        // or changed included (`r[instr.raise.propagate.traceback]`).
        self.activity.traceback_object = self.activation().condition().and_then(|c| c.object);
        // The levels it leaves on the way to the one it is raised again in
        // add no line, the trapping one's callers among them: the object's
        // traceback has theirs, and the report names the clause it is raised
        // again in (`r[instr.raise.propagate]`).
        let absorbed = match self.frame_at(sender.depth) {
            Some(_) => trapper.max(sender.depth.saturating_sub(1)),
            None => trapper,
        };
        self.activity.propagate_absorb = absorbed + self.fragments_within(absorbed);
        // A `REPLY` since the trap left the levels above the trapping one on
        // the sender's activity, and the object's traceback still has them.
        if !active.replied
            && self
                .frame_at(trapper)
                .is_some_and(|frame| frame.reply != ReplyState::None)
            && let Some(object) = self.activation().condition().and_then(|c| c.object)
        {
            self.propagate_after_reply(object)?;
        }
        if self.frame_at(sender.depth).is_some() {
            raised.delivery.search = sender.search();
            raised.delivery.positionless = false;
            raised.position = 0;
            self.reraise_failure_levels();
            // Re-raised at or below the trapping level, whose clauses the
            // object's traceback does not show, the report names the line
            // of the clause it is re-raised in.
            if sender.depth <= trapper {
                let line = self.clause_of(sender.depth).line;
                // A method or routine made from source text names itself, and
                // a level of a required package names that package's file, as
                // their own levels do.
                let name = self
                    .frame_at(sender.depth)
                    .and_then(|frame| self.reported_program_name(frame.program_id));
                let marker = FailureSite::Reraised {
                    line: Some(line),
                    name,
                };
                self.activity.failure_sites.push(marker);
            }
            self.activity.reraised_object = self.activation().condition().and_then(|c| c.object);
            self.activity.reraise_leaving = sender.depth;
        }
        Err(raised.into())
    }

    /// `THROW PROPAGATE`: `passed` thrown from this level, where its handler
    /// runs, as the condition object it was taken with. Its report is the
    /// object's `TRACEBACK` as it stands when the condition reaches the top
    /// untrapped (`r[instr.throw.propagate]`).
    fn throw_propagated(
        &mut self,
        mut passed: Raised,
        active: &Rc<ActiveCondition>,
    ) -> Result<Raised, Failure> {
        passed.delivery.search = Search::Here;
        passed.delivery.positionless = false;
        passed.delivery.held = false;
        let object = self.activation().condition().and_then(|c| c.object);
        self.restore_taken_sites(active, object)?;
        let trapper = self.trapping_depth(active);
        // A `REPLY` since the trap left the levels above the trapping one on
        // the sender's activity, and the object's traceback still has them.
        if !active.replied
            && self
                .frame_at(trapper)
                .is_some_and(|frame| frame.reply != ReplyState::None)
            && let Some(object) = object
        {
            self.propagate_after_reply(object)?;
        }
        self.activity.reraised_object = object;
        // The report of the condition, should it reach the top untrapped, is
        // the object's `TRACEBACK` as it stands then, lines the handler added
        // included (`r[instr.throw.propagate]`).
        self.activity.traceback_object = object;
        Ok(passed)
    }

    /// The report levels of the condition `active`, whose object is
    /// `object`, put back as they stood when it was taken, for a `THROW
    /// PROPAGATE` or a `RAISE PROPAGATE` that passes it on
    /// (`r[instr.throw.propagate]`, `r[instr.throw.propagate.raised]`). The
    /// levels from this one out to the one whose trap took it add no line: the
    /// report already has theirs.
    fn restore_taken_sites(
        &mut self,
        active: &Rc<ActiveCondition>,
        object: Option<ObjRef>,
    ) -> Result<(), Failure> {
        // Thrown at this level, it leaves the level, or is trapped by it, which
        // then holds the condition anew.
        let trapper = self.trapping_depth(active);
        let site = active.site.clone();
        let sites = self.pass_sites_on(active, trapper, 1);
        self.clear_failure_levels();
        self.activity.failure_site = site;
        self.activity.failure_sites = sites;
        // A `CALL ON` handler's condition carries no levels of its own: its
        // report is its object's `TRACEBACK`, which holds every level there
        // was when it was raised, and names its `POSITION`.
        if active.site.is_none()
            && let Some(object) = object
        {
            let lines = self.traceback_lines(object)?;
            let line = self
                .condition_entry(object, b"POSITION")
                .and_then(|position| self.plain_code_text(position))
                .and_then(|text| std::str::from_utf8(&text).ok()?.parse().ok());
            // An object with no `POSITION`, as a built-in method's condition
            // has, names its `PROGRAM` with no line
            // (`r[instr.throw.propagate.position]`).
            let name = match line {
                Some(_) => None,
                None => self
                    .condition_entry(object, b"PROGRAM")
                    .and_then(|program| self.plain_code_text(program)),
            };
            self.activity.failure_sites = lines
                .into_iter()
                .map(|text| FailureSite::Rendered { text })
                .collect();
            self.activity.failure_site = Some(FailureSite::Reraised { line, name });
        }
        self.activity.propagate_absorb = trapper + self.fragments_within(trapper);
        Ok(())
    }

    /// The levels of a propagate whose trapping activation has replied since
    /// its trap: the object's whole `TRACEBACK`, and no level left on this
    /// activity adds one.
    #[cold]
    #[inline(never)]
    fn propagate_after_reply(&mut self, object: ObjRef) -> Result<(), Failure> {
        let lines = self.traceback_lines(object)?;
        let kept = self.activity.failure_sites.len() + 1;
        let above = lines
            .into_iter()
            .skip(kept)
            .map(|text| FailureSite::Rendered { text });
        let site = self.activity.failure_site.take();
        self.activity.failure_sites.extend(site);
        self.activity.failure_sites.extend(above);
        self.activity.failure_site = Some(FailureSite::Reraised {
            line: Some(0),
            name: None,
        });
        self.activity.propagate_absorb = 0;
        Ok(())
    }

    /// The report levels of `active`, which the level at `trapper` took, for a
    /// raise that leaves the levels up to `depth`, exclusive. They are moved
    /// out where nothing can ask for them again, so that passing a condition
    /// on costs the same however many levels it has left: every level holding
    /// `active` is left, and no FINALLY or CATCH clause of theirs, nor a line
    /// typed at a pause, goes on after it.
    fn pass_sites_on(
        &self,
        active: &Rc<ActiveCondition>,
        trapper: usize,
        depth: usize,
    ) -> FailureSites {
        // The levels up to `trapper` hold it, and so does the `RAISE` or
        // `THROW` that runs.
        debug_assert_eq!(Rc::strong_count(active), trapper + 2);
        let outermost = depth.min(self.activation_depth()) - 1;
        let moved = trapper < depth
            && self
                .frame_at(outermost)
                .is_some_and(|level| self.innermost_guard_owner() < Some(level.id))
            && (0..=outermost).all(|depth| {
                self.frame_at(depth)
                    .is_some_and(|level| !level.flags.debug_pause())
            });
        match moved {
            true => active.sites.take(),
            false => active.sites.borrow().clone(),
        }
    }

    /// The depth of the level whose trap took `active`: the outermost of the
    /// internal calls from the running one outward that share its condition.
    fn trapping_depth(&self, active: &Rc<ActiveCondition>) -> usize {
        let shares = |depth| {
            self.frame_at(depth)
                .and_then(|frame| frame.cold.as_deref())
                .and_then(|cold| cold.active_condition.as_ref())
                .is_some_and(|held| Rc::ptr_eq(held, active))
        };
        let mut trapper = 0;
        while shares(trapper + 1) {
            trapper += 1;
        }
        trapper
    }

    /// `RAISE PROPAGATE` of a condition other than `SYNTAX`. Like a tail-less
    /// `RAISE` it leaves this activation and every internal call beneath it,
    /// and offers the same condition object to the caller of the first
    /// activation that is not one -- none after a `REPLY`, whose sender has
    /// its answer. Untrapped, `HALT` and `NOMETHOD` are reported as errors.
    /// Unless a `SIGNAL ON` trap takes it, the activation returns the
    /// object's `RESULT`, which after a `REPLY` is 98.936.
    fn propagate_unreportable(
        &mut self,
        raised: &Raised,
        returns: bool,
        active: &Rc<ActiveCondition>,
    ) -> Result<Flow, Failure> {
        let object = self.activation().condition().and_then(|c| c.object);
        let result = object.and_then(|object| self.condition_entry(object, b"RESULT"));
        if let Some(result) = result {
            self.roots.activity_mut().push_temp(result);
        }
        let sender = self.raise_sender(returns);
        let finish = |result| match returns {
            true => Flow::Return(result),
            false => Flow::Exit(result),
        };
        let caller = sender.activation;
        if caller.is_some() && self.input_dispatcher_takes(caller) {
            return Ok(finish(result));
        }
        let name = raised.condition.as_bytes();
        let code = crate::ir::drive::RaisedCode::of(raised);
        let keep: Vec<ObjRef> = [result, object].into_iter().flatten().collect();
        let trap = match caller {
            Some(caller) => self
                .resolve_catch(code, &keep, |interp| {
                    interp.trap_at_depth(sender.depth, name, code)
                })?
                .map(|trap| (caller, trap)),
            None => None,
        };
        let refused = trap
            .as_ref()
            .is_some_and(|(_, trap)| trap.call && sender.reply_issued && result.is_some());
        if trap.is_some() && !refused {
            self.clear_taken_halt(name)?;
        }
        match trap {
            Some((_, trap)) if trap.call && sender.reply_issued && result.is_some() => {
                Err(Raised::return_after_reply().into())
            }
            Some((caller, trap)) if trap.call => {
                if let Some(object) = object {
                    self.propagate_to_call_trap(object)?;
                }
                self.activity.pending_traps.push_back(PendingTrap {
                    condition: name.into(),
                    rc: raised.rc.clone(),
                    description: raised.description.clone(),
                    object,
                    activation: caller,
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    fragment_depth: self.sender_fragment_depth(&sender),
                    trace_failure: None,
                });
                Ok(finish(result))
            }
            // Taken again, its report, should a `THROW PROPAGATE` throw it
            // on, starts where it was first raised (`r[instr.throw.propagate.raised]`).
            Some(_) => {
                self.restore_taken_sites(active, object)?;
                let mut raised = raised.clone();
                raised.delivery.search = sender.search();
                self.activity.reraised_object = object;
                Err(raised.into())
            }
            None if name == b"HALT" => {
                let mut raised = Raised::halt();
                self.deliver_untrapped_report(&mut raised, !returns);
                Err(raised.into())
            }
            None if name == b"NOMETHOD" => {
                let receiver =
                    object.and_then(|object| self.condition_entry_held(object, b"ADDITIONAL"));
                let mut raised = match (receiver, raised.description.clone()) {
                    (Some(receiver), Some(description)) => {
                        let receiver = self.error_name_text(receiver)?;
                        Raised::no_method(&receiver, &description)
                    }
                    _ => Raised::syntax(97, 5, Vec::new()),
                };
                self.deliver_untrapped_report(&mut raised, !returns);
                Err(raised.into())
            }
            None if sender.reply_issued && result.is_some() => {
                self.activity.pending_additional = None;
                Err(Raised::return_after_reply().into())
            }
            None if sender.api => {
                if let Some(object) = object {
                    self.hold_callee_condition(raised.clone(), object);
                }
                Ok(finish(result))
            }
            None => Ok(finish(result)),
        }
    }

    /// The halt exit's clear, where the condition a `RAISE` offers its caller
    /// is `HALT` and a trap or a CATCH clause there takes it: at the raise,
    /// before the rest of the caller's clause, whether or not a halt request
    /// is pending, as for a halt request a trap or a CATCH clause takes. A
    /// thrown `HALT` calls it where it is taken
    /// ([`Interp::take_trapped_condition`]).
    pub(in crate::run::condition) fn clear_taken_halt(
        &mut self,
        condition: &[u8],
    ) -> Result<(), Failure> {
        if condition == b"HALT" && self.exits.is_some() {
            self.halt_clear_exit()?;
        }
        Ok(())
    }

    /// Sends `raised`, the report of an untrapped `HALT` or `NOMETHOD`, on
    /// its way: from the raising level where the `RAISE` returns, else from
    /// the first activation that is not an internal call. Raised there by a
    /// `RAISE` in an internal routine or an `INTERPRET`, the report is taken
    /// by the CATCH clauses of that activation's own code, then its traps,
    /// and not by those of the `INTERPRET` text it leaves
    /// (`r[instr.catch.covers]`).
    fn deliver_untrapped_report(&self, raised: &mut Raised, exits: bool) {
        if !exits {
            raised.delivery.search = Search::Here;
            return;
        }
        raised.delivery.search = Search::Top;
        let top = self.first_non_internal_depth();
        if top > 0 || self.fragments_within(top) > 0 {
            raised.delivery.marks.set_uncaught_report();
        }
    }

    /// The activation a `RAISE` of a condition other than SYNTAX, or any
    /// `RAISE PROPAGATE`, offers its condition to. With a `RETURN` tail that is the raising level's
    /// sender: an internal call's caller, or, from an `INTERPRET` fragment,
    /// the activation running it -- measured, `interpret "raise user u
    /// return 1"` in a routine runs that routine's own `CALL ON USER U`
    /// handler. Otherwise it is the caller of the first activation that is
    /// not an internal call. After a `REPLY` the sender has its answer and
    /// nothing is offered it.
    fn raise_sender(&self, returns: bool) -> Sender {
        let in_fragment = returns && self.fragments_within(0) > 0;
        let top = if returns {
            0
        } else {
            self.first_non_internal_depth()
        };
        let depth = if in_fragment { 0 } else { top + 1 };
        let reply_issued = self
            .frame_at(top)
            .is_some_and(|activation| activation.reply != ReplyState::None);
        let replied = !in_fragment && reply_issued;
        let api = !in_fragment
            && self
                .frame_at(depth)
                .is_some_and(|activation| self.below_api_base(activation.id));
        let activation = self
            .frame_at(depth)
            .map(|activation| activation.id)
            .filter(|_| !replied && !api)
            .filter(|&caller| !self.sent_by_catch_search(caller));
        Sender {
            top,
            depth,
            in_fragment,
            returns,
            reply_issued,
            activation,
            api,
        }
    }

    /// Which `INTERPRET` fragment's queue a `CALL ON` condition offered to
    /// `sender` joins: the levels the raise leaves take their fragments
    /// with them.
    fn sender_fragment_depth(&self, sender: &Sender) -> usize {
        let depth = self.activity.fragment_depth;
        match (sender.in_fragment, sender.returns) {
            (true, _) => depth - self.fragments_within(0),
            (false, true) => depth,
            (false, false) => depth - self.fragments_within(sender.top),
        }
    }
}

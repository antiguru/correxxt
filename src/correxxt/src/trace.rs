//! `TRACE`: the mode, the byte-level formatting of each prefix (`*-*`, `>>>`,
//! `>=>`, `>L>`, `>V>`, `>O>`, `>K>`, `>C>`, `>P>`, `>E>`, `>A>`, `>F>`,
//! `>R>`), and the classification a
//! `TRACE`/`TRACE VALUE` setting goes through to become one.

use crate::error::Raised;
use crate::{Failure, Interp};
use correxxt_core::ObjRef;
use correxxt_num::Number;
use correxxt_parse::{Operator, PrefixOp, Trace};

// The mode a `TRACE` setting parses into, and the byte layout of each trace line.
mod format;
pub(crate) use format::{
    ChunkTrace, TraceCache, TraceEvent, TraceMode, TraceRequest, applied, is_whole_number,
    literal_trace_event, mode_from_setting, parse_trace_request, push_clause,
    raised_invalid_trace_letter, raised_numeric_trace_interactive_only,
};
use format::{make_displayable, push_operator, push_tagged, push_value};

/// The variable a `>V>` or `>=>` line names while the line is routed, which
/// its `TraceObject` carries as `VARIABLE`. A compound is traced with neither
/// its name nor its value.
pub(crate) struct TracedVariable {
    pub(crate) name: Option<Box<[u8]>>,
    pub(crate) value: Option<ObjRef>,
    pub(crate) assignment: bool,
}

impl TracedVariable {
    fn of(tag: &[u8], object: ObjRef, assignment: bool) -> Self {
        if crate::run::shape_of(tag) == crate::run::NameShape::Compound {
            return Self {
                name: None,
                value: None,
                assignment,
            };
        }
        Self {
            name: Some(tag.into()),
            value: Some(object),
            assignment,
        }
    }
}

/// Whether a clause of this kind is echoed as a command is, under a setting
/// that echoes commands and not every clause (`TRACE C`): a command clause,
/// and an `ADDRESS` that issues a command. An `ADDRESS` that only names an
/// environment is not.
pub(crate) fn echoes_as_command(kind: &correxxt_parse::InstructionKind) -> bool {
    match kind {
        correxxt_parse::InstructionKind::Command { .. } => true,
        correxxt_parse::InstructionKind::Address(address) => address.command.is_some(),
        _ => false,
    }
}

impl Interp {
    /// Whether a `*-*` line would print for a clause of this kind -- the
    /// **one** decision behind both formatters below, and behind the
    /// `run.rs` call site's own guard against building a clause's text when
    /// nothing will print it.
    #[inline(always)]
    pub(crate) fn tracing_clause(&self, is_label: bool, is_command: bool) -> bool {
        self.chunk_trace().echoes(is_label, is_command)
    }

    /// The part of the setting in force that a chunk's identity depends on
    /// ([`ChunkTrace`]).
    #[inline(always)]
    pub(crate) fn chunk_trace(&self) -> ChunkTrace {
        let answer = self.activity.trace_cache.chunk();
        debug_assert_eq!(
            answer,
            ChunkTrace::of(self.traced_mode()),
            "the cached ChunkTrace is not the one the setting in force packs down to"
        );
        answer
    }

    /// Sets the running activation's debug-pause flag, answering the value it
    /// replaces.
    pub(crate) fn replace_debug_pause(&mut self, paused: bool) -> bool {
        let flags = &mut self.activation_mut().flags;
        let was = flags.debug_pause();
        flags.set_debug_pause(paused);
        let silenced = flags.silenced();
        self.activity.trace_cache = TraceCache::of(self.activity.trace_cache.mode(), silenced);
        was
    }

    /// Whether the running activation is running a line typed at a debug
    /// pause.
    #[inline(always)]
    pub(crate) fn debug_pause(&self) -> bool {
        self.running_activation()
            .is_some_and(|activation| activation.flags.debug_pause())
    }

    /// Whether the running activation shows nothing in the trace sink: it
    /// runs a line typed at a debug pause, or was called from one.
    #[inline(always)]
    pub(crate) fn silenced(&self) -> bool {
        self.running_activation()
            .is_some_and(|activation| activation.flags.silenced())
    }

    /// The setting the trace sink obeys, which is [`TraceMode::OFF`] while a
    /// line typed at an interactive-debug pause runs.
    ///
    /// **The no-tracing test includes the debug pause**, and answering an off
    /// setting here reaches every gate at once: nothing echoes, a chunk
    /// compiled during the pause carries no trace op, and one compiled earlier
    /// is stale and falls back to the run-time gate. The program's own setting
    /// -- what `TRACE()` answers and what a `TRACE` instruction merges into --
    /// is [`Interp::trace_mode`] and is untouched.
    #[inline(always)]
    pub(crate) fn traced_mode(&self) -> TraceMode {
        let traced = self.activity.trace_cache.traced();
        debug_assert_eq!(
            traced,
            if self.silenced() {
                TraceMode::OFF
            } else {
                self.trace_mode()
            },
            "the cached traced setting is not the running activation's"
        );
        traced
    }

    /// Whether the code running now shows no source, so it traces nothing and
    /// never pauses: a restored program's own clauses, and not an `INTERPRET`
    /// string it runs, which shows its own text (measured).
    #[cold]
    #[inline(never)]
    pub(crate) fn untraceable_code(&self) -> bool {
        let Some(activation) = self.running_activation() else {
            return false;
        };
        if activation.program.source.is_traceable() {
            return false;
        }
        !self
            .activity
            .fragments
            .iter()
            .rev()
            .take_while(|level| level.owner == activation.id)
            .any(|level| level.fragment.is_some())
    }

    /// Appends `*-*`'s own line for a clause that is **never** a `LABEL`:
    /// the loop drivers' own re-echo of a `DO`/`LOOP`/`END`, and a
    /// `WHEN`/`OTHERWISE` header (see `run/loops.rs`'s own doc comments on those
    /// call sites for why a `DO`/`LOOP` needs a second echo and nothing else
    /// built so far does). A label cannot appear at any of them -- one
    /// inside a `DO` block is error 47.2 at parse time, measured.
    pub(crate) fn trace_clause(&mut self, line: usize, indent: usize, text: &[u8]) {
        self.trace_stepped_clause(false, false, line, indent, text);
    }

    /// The same line for a *stepped* instruction, which is the one place a
    /// `LABEL` reaches the sink: the `Op::Clause` region. Under
    /// `TRACE L` this is the only echo the whole run produces.
    pub(crate) fn trace_stepped_clause(
        &mut self,
        is_label: bool,
        is_command: bool,
        line: usize,
        indent: usize,
        text: &[u8],
    ) {
        if !self.tracing_clause(is_label, is_command) {
            return;
        }
        self.trace_debug_source();
        let start = self.trace.len();
        push_clause(&mut self.trace, line, indent, text);
        self.route_trace_line(start);
    }

    /// The banner interactive debug prints once per activation, ahead of the
    /// first clause it traces, unless the activation announced itself with
    /// `>I>`.
    ///
    /// Seven blanks, `+++`, a blank and the `PARSE SOURCE` string in double
    /// quotes -- measured, `       +++ "LINUX COMMAND /abs/t.rex"`.
    pub(crate) fn trace_debug_source(&mut self) {
        if self.activation().trace_entry == crate::activation::TraceEntry::External {
            self.trace_invocation_entry();
        }
        if !self.traced_mode().debug
            || self.activation().debug.source_traced
            || self.untraceable_code()
        {
            return;
        }
        self.activation_mut().debug.source_traced = true;
        let source = self.debug_source_string();
        let start = self.trace.len();
        self.trace.extend(std::iter::repeat_n(b' ', 7));
        self.trace.extend_from_slice(b"+++ \"");
        self.trace.extend_from_slice(&source);
        self.trace.extend_from_slice(b"\"\n");
        make_displayable(&mut self.trace, start);
        self.route_trace_line(start);
    }

    /// The `PARSE SOURCE` string this activation would answer, which is what
    /// the banner names.
    fn debug_source_string(&self) -> Vec<u8> {
        let mut source = crate::version::PLATFORM.to_vec();
        source.push(b' ');
        source.extend_from_slice(self.activation().call_type.token());
        source.push(b' ');
        let program = self.activation().program_id;
        source.extend_from_slice(self.program_display_name(program));
        source
    }

    /// `>>>`, an instruction's own top-level computed value -- gated on
    /// `trace_mode.results`, true for both `TRACE R` and `TRACE I`.
    /// `indent` is the *value line's* own indent, which is the traced
    /// instruction's clause indent (this crate never nests a value line
    /// under anything deeper than its own clause, matching every
    /// transcript in the report: a `say`'s own `>L>`/`>>>` sit at the same
    /// indent as the `say` clause itself, never one level further in).
    #[inline(always)]
    pub(crate) fn trace_result(&mut self, indent: usize, value: &[u8]) {
        if !self.traced_mode().results {
            return;
        }
        self.trace_result_line(indent, value);
    }

    /// Writes a result line before a clause applies the effect it describes.
    #[inline(always)]
    pub(crate) fn trace_result_before_effect(
        &mut self,
        indent: usize,
        value: &[u8],
    ) -> Result<(), Failure> {
        if self.traced_mode().results {
            self.trace_result_line(indent, value);
            if !self.activity.pending_traps.is_empty()
                && let Some(failure) = self.take_trace_failure()
            {
                return Err(failure);
            }
        }
        Ok(())
    }

    /// The line itself, out of line: the gate above is what every call site
    /// pays when tracing is off, and it is one load and a branch.
    #[inline(never)]
    fn trace_result_line(&mut self, indent: usize, value: &[u8]) {
        let start = self.trace.len();
        push_value(&mut self.trace, ">>>", indent, value);
        self.route_trace_line(start);
    }

    /// A command's own `>>>`, gated on [`TraceMode::commands`] rather than on
    /// `results` -- `traceAllFlags` carries `traceCommands` and not
    /// `traceResults`, and `TRACE A` shows a command's string all the same.
    /// Emitted **before** the command runs, which is observable: under `TRACE
    /// C` a command writing to its own standard error shows this line first.
    pub(crate) fn trace_command_value(&mut self, indent: usize, value: &[u8]) {
        if !self.traced_mode().commands {
            return;
        }
        self.trace_result_line(indent, value);
    }

    /// The `*-*` and `>>>` a failing command echoes **after** it has run,
    /// where the setting did not already echo them. Ungated: `run_command`
    /// has made the decision, which is not one of the clause-echo questions
    /// [`Interp::tracing_clause`] answers.
    pub(crate) fn trace_command_retrace(
        &mut self,
        line: usize,
        indent: usize,
        text: &[u8],
        value: &[u8],
    ) {
        self.trace_debug_source();
        let start = self.trace.len();
        push_clause(&mut self.trace, line, indent, text);
        self.route_trace_line(start);
        self.trace_result_line(indent, value);
    }

    /// `+++ "RC(n)"`, the return code of a command that was traced by either
    /// route. Ungated for [`Interp::trace_command_retrace`]'s reason.
    pub(crate) fn trace_command_rc(&mut self, indent: usize, rc: &[u8]) {
        let start = self.trace.len();
        let mut rendered = Vec::with_capacity(rc.len() + 4);
        rendered.extend_from_slice(b"RC(");
        rendered.extend_from_slice(rc);
        rendered.push(b')');
        push_value(&mut self.trace, "+++", indent, &rendered);
        self.route_trace_line(start);
    }

    /// `>K>`, a keyword sub-clause's own value (`DO`'s `TO`/`BY`/`FOR`/
    /// `WHILE`/`UNTIL`, `SELECT CASE`'s `CASE`) -- gated on
    /// `trace_mode.results` like `>>>`, **not** `intermediates`: measured,
    /// `trace r` alone already shows `>K>   "TO" => "2"` with no other
    /// intermediate line anywhere in the same transcript.
    pub(crate) fn trace_keyword(&mut self, indent: usize, keyword: &str, value: &[u8]) {
        if !self.traced_mode().results {
            return;
        }
        let start = self.trace.len();
        push_tagged(
            &mut self.trace,
            ">K>",
            indent,
            true,
            keyword.as_bytes(),
            " => ",
            value,
        );
        if keyword == "WHEN" {
            self.route_when_line(start, value);
        } else {
            self.route_trace_line(start);
        }
    }

    /// A `GUARD`'s `>K>` line, whose `TraceObject` carries `ISWAITING`: true
    /// where `value` starts with `0`.
    #[cold]
    #[inline(never)]
    fn route_when_line(&mut self, start: usize, value: &[u8]) {
        self.activity.waiting_traced = Some(value.first() == Some(&b'0'));
        self.route_trace_line(start);
        self.activity.waiting_traced = None;
    }

    /// `>L>`/`>V>`/`>O>`/`>P>` -- `eval.rs`'s own single post-order insertion
    /// point, gated on `trace_mode.intermediates` (`TRACE I` only).
    pub(crate) fn tracing_intermediates(&self) -> bool {
        self.chunk_trace().intermediates()
    }

    /// `>L>` (`TRACE_PREFIX_LITERAL`): a literal's own value, untagged.
    /// `Interp::echo_literal` calls this for `NodeKind::Literal` and
    /// `NodeKind::Constant` alike -- a constant symbol's own upcased spelling
    /// is not distinguished from a quoted literal here, matching how little
    /// either one is.
    #[inline(always)]
    pub(crate) fn trace_literal(&mut self, indent: usize, value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        self.trace_literal_line(indent, value);
    }

    /// The line itself, out of line: the gate above is what every call site
    /// pays when tracing is off, and it is one load and a branch.
    #[inline(never)]
    fn trace_literal_line(&mut self, indent: usize, value: &[u8]) {
        let start = self.trace.len();
        push_value(&mut self.trace, ">L>", indent, value);
        self.route_trace_line(start);
    }

    /// One literal's own `>L>` line, from the value rather than from its text.
    #[inline(always)]
    pub(crate) fn echo_literal(&mut self, value: ObjRef) {
        if !self.tracing_intermediates() {
            return;
        }
        self.echo_literal_line(value);
    }

    /// The rendering and the line, out of line behind [`echo_literal`]'s gate.
    #[inline(never)]
    fn echo_literal_line(&mut self, value: ObjRef) {
        let indent = self.activity.clause_state.current_value_indent;
        let text = self.to_text(value).to_vec();
        self.trace_literal(indent, &text);
    }

    /// `>V>` (`TRACE_PREFIX_VARIABLE`): a simple variable or bare stem's own
    /// read value, tagged with its own name, unquoted. `object` is the value
    /// read.
    #[inline(always)]
    pub(crate) fn trace_variable(
        &mut self,
        indent: usize,
        tag: &[u8],
        value: &[u8],
        object: ObjRef,
    ) {
        if !self.traced_mode().intermediates {
            return;
        }
        self.trace_variable_line(indent, tag, value, object);
    }

    /// The line itself, out of line: the gate above is what every call site
    /// pays when tracing is off, and it is one load and a branch.
    #[inline(never)]
    fn trace_variable_line(&mut self, indent: usize, tag: &[u8], value: &[u8], object: ObjRef) {
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">V>", indent, false, tag, " => ", value);
        self.traced_variable = Some(TracedVariable::of(tag, object, false));
        self.route_trace_line(start);
        self.traced_variable = None;
    }

    /// `>E>` (`TRACE_PREFIX_DOTVARIABLE`): `.NIL`/`.TRUE`/`.FALSE`, tagged
    /// with the environment symbol's own spelling, unquoted. Measured, `trace i` /
    /// `say .nil` shows `>E>   .NIL => "The NIL object"` *and* `>>>`.
    pub(crate) fn trace_dotvar(&mut self, indent: usize, tag: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">E>", indent, false, tag, " => ", value);
        self.route_trace_line(start);
    }

    /// `>N>` (`TRACE_PREFIX_NAMESPACE`): a namespace-qualified class lookup's
    /// result, tagged with `namespace:class` and unquoted --
    /// `traceClassResolution` builds the tag as `n->concatWith(c, ':')` and
    /// passes `quoteTag` false.
    pub(crate) fn trace_namespace(&mut self, indent: usize, tag: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">N>", indent, false, tag, " => ", value);
        self.route_trace_line(start);
    }

    /// The `>O>` line one binary operator's result owes, from the value
    /// itself, at the indent the clause in force is tracing values at.
    pub(crate) fn echo_operator(&mut self, op: Operator, value: ObjRef) {
        if !self.tracing_intermediates() {
            return;
        }
        let indent = self.activity.clause_state.current_value_indent;
        let text = self.to_text(value).to_vec();
        self.trace_operator(indent, op.spelling().as_bytes(), &text);
    }

    /// `>O>` (`TRACE_PREFIX_OPERATOR`): a binary operator's own result,
    /// tagged with the operator's own spelling, quoted
    /// (`traceOperatorValue` always quotes its tag, unlike `>V>`/`>=>`).
    pub(crate) fn trace_operator(&mut self, indent: usize, op: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_operator(&mut self.trace, ">O>", indent, op, value);
        self.route_trace_line(start);
    }

    /// The `>P>` line one prefix operator's result owes, from the value
    /// itself, at the indent the clause in force is tracing values at.
    pub(crate) fn echo_prefix_op(&mut self, op: PrefixOp, value: ObjRef) {
        if !self.tracing_intermediates() {
            return;
        }
        let indent = self.activity.clause_state.current_value_indent;
        let text = self.to_text(value).to_vec();
        self.trace_prefix_op(indent, op.spelling().as_bytes(), &text);
    }

    /// `>P>` (`TRACE_PREFIX_PREFIX`): a prefix operator's own result, the
    /// identical shape to `>O>` with its own prefix byte (traced through the
    /// same path as `>O>`, differing only in the prefix).
    pub(crate) fn trace_prefix_op(&mut self, indent: usize, op: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_operator(&mut self.trace, ">P>", indent, op, value);
        self.route_trace_line(start);
    }

    /// `>=>` (`TRACE_PREFIX_ASSIGNMENT`): a variable was just written. `tag`
    /// is unquoted (unlike a keyword's own tag) -- the read site's own name
    /// for a simple variable or a bare stem, or the whole compound's own
    /// source spelling for a compound (`run.rs`'s `Assignment` arm is the one
    /// caller, and its own doc comment says which for each target shape).
    /// Gated on `intermediates`: measured, `trace r` alone shows `>>>` for an
    /// assignment's own value but never `>=>` (this task's report,
    /// `trace_results.rex`'s own transcript). `object` is the value written.
    pub(crate) fn trace_assignment(
        &mut self,
        indent: usize,
        tag: &[u8],
        value: &[u8],
        object: ObjRef,
    ) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">=>", indent, false, tag, " <= ", value);
        self.traced_variable = Some(TracedVariable::of(tag, object, true));
        self.route_trace_line(start);
        self.traced_variable = None;
    }

    /// `>A>` (`TRACE_PREFIX_ARGUMENT`): one call argument's own evaluated
    /// value, untagged, emitted at the *call site* once the argument
    /// expression has produced a value (traced right after each evaluation,
    /// and as an empty value line, not a skipped one, for an omitted
    /// position).
    pub(crate) fn trace_argument(&mut self, indent: usize, value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_value(&mut self.trace, ">A>", indent, value);
        self.route_trace_line(start);
    }

    /// `>F>` (`TRACE_PREFIX_FUNCTION`): a **function-form** call's own
    /// returned value, tagged with the routine's name, unquoted (like `>V>`
    /// and unlike `>K>`).
    pub(crate) fn trace_function(&mut self, indent: usize, name: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">F>", indent, false, name, " => ", value);
        self.route_trace_line(start);
    }

    /// `>M>` (`TRACE_PREFIX_MESSAGE`): a message send's own result, tagged
    /// with the message name, **quoted** (unlike `>F>`).
    pub(crate) fn trace_message(&mut self, indent: usize, name: &[u8], value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">M>", indent, true, name, " => ", value);
        self.route_trace_line(start);
    }

    /// `>R>` (`TRACE_PREFIX_ALIAS`): a `USE ARG >name` target has just been
    /// aliased onto the caller's variable. `tag` is the **caller's** own
    /// variable name and the value is the **callee's** target name (in that
    /// order), so `orig = 'PP'; call sub >orig` into `use arg >q` traces `>R>
    /// "ORIG" => "Q"` -- names on both sides, no value anywhere on the line.
    pub(crate) fn trace_alias(&mut self, indent: usize, reference: &[u8], target: &[u8]) {
        if !self.traced_mode().results {
            return;
        }
        let start = self.trace.len();
        push_tagged(
            &mut self.trace,
            ">R>",
            indent,
            true,
            reference,
            " => ",
            target,
        );
        self.route_trace_line(start);
    }

    /// `>.>` (`TRACE_PREFIX_DUMMY`): what a `PARSE` template's `.`
    /// placeholder just consumed, untagged, with no assignment behind it.
    pub(crate) fn trace_dummy(&mut self, indent: usize, value: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_value(&mut self.trace, ">.>", indent, value);
        self.route_trace_line(start);
    }

    /// `>C>` (`TRACE_PREFIX_COMPOUND`): announces which fully-resolved
    /// compound name a read or write just used, before `>V>`/`>=>` shows what
    /// is actually stored there -- `tag` is the compound's own *unresolved*
    /// source spelling (`code.symbols.name(id)`, e.g. `A.I`), `resolved` is
    /// the fully-resolved name (`A.1`) `derived_tail_name`'s own shape builds
    /// (measured: the compound's name line and its assignment line, always
    /// both, whether or not the tail actually resolves to a stored value).
    /// Gated on `intermediates` like every other value-prefix line.
    pub(crate) fn trace_compound_name(&mut self, indent: usize, tag: &[u8], resolved: &[u8]) {
        if !self.traced_mode().intermediates {
            return;
        }
        let start = self.trace.len();
        push_tagged(&mut self.trace, ">C>", indent, false, tag, " => ", resolved);
        self.route_trace_line(start);
    }

    /// `value`'s rendered bytes, **or `None` when no intermediate-value
    /// trace line would print them**.
    #[inline(always)]
    pub(crate) fn intermediate_text(&mut self, value: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
        if !self.trace_mode().intermediates {
            return Ok(None);
        }
        self.traced_string_value_text(value).map(Some)
    }

    /// `value`'s rendered bytes, or `None` when no **result-level** trace line
    /// would print them -- [`Interp::intermediate_text`]'s sibling, and its
    /// doc has the argument for both.
    #[inline(always)]
    pub(crate) fn result_text(&mut self, value: ObjRef) -> Result<Option<Vec<u8>>, Failure> {
        if !self.trace_mode().results {
            return Ok(None);
        }
        self.traced_string_value_text(value).map(Some)
    }

    /// `>I>`/`<I<` (`TRACE_PREFIX_INVOCATION`/`_INVOCATION_EXIT`): a routine
    /// activation's own entry and exit announcement.
    /// ```text
    ///        >I> <101.18: RTN, /abs/path/own_a.rex>$
    ///        <I< <101.18: RTN, /abs/path/own_a.rex>$
    ///        >I> <101.19: M, K, /abs/path/p5.rex>$
    ///        <I< <101.19: M, K, /abs/path/p5.rex>$
    /// ```
    /// Answers whether the destination refused the line.
    pub(crate) fn trace_invocation(
        &mut self,
        prefix: &str,
        subject: &Announced,
        package: &[u8],
    ) -> bool {
        let line_start = self.trace.len();
        self.trace.extend(std::iter::repeat_n(b' ', 7));
        self.trace.extend_from_slice(prefix.as_bytes());
        self.trace.push(b' ');
        let text = match subject {
            Announced::Routine { name } => crate::error::message_text(
                correxxt_inventory::errors::E101_18,
                [name.clone(), package.to_vec()],
            ),
            Announced::Method { name, scope } => crate::error::message_text(
                correxxt_inventory::errors::E101_19,
                [name.clone(), scope.clone(), package.to_vec()],
            ),
        };
        self.trace.extend_from_slice(&text);
        self.trace.push(b'\n');
        make_displayable(&mut self.trace, line_start);
        self.route_trace_line_as(line_start, prefix == ">I>")
    }
}

/// What a `>I>`/`<I<` pair names, and which of the two messages it takes.
pub(crate) enum Announced {
    /// A `::ROUTINE`. `name` is the directive's own spelling -- upcased for
    /// the bare symbol form because the scanner upcases it, and left alone
    /// for the quoted form (measured: `::routine 'zork'` announces `"zork"`
    /// and `::routine MiXeD` announces `"MIXED"`).
    Routine { name: Vec<u8> },
    /// A `::METHOD`. `name` is the **message** name, already upcased
    /// (measured: `::method MiXeD class` announces `"MIXED"` and `::method
    /// "quoted" class` announces `"QUOTED"`), and `scope` is the defining
    /// class's `~id`, unmodified (measured: `::class 'k'` announces
    /// `with scope "k"`).
    Method { name: Vec<u8>, scope: Vec<u8> },
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every formatter that finishes a line puts it through the display rule,
    /// and the rule reaches the whole line rather than the quoted value alone.
    #[test]
    fn every_completed_trace_line_is_made_displayable() {
        let mut out = Vec::new();
        push_value(&mut out, ">>>", 0, b"p\x02q");
        assert_eq!(out, b"       >>>   \"p?q\"\n");

        out.clear();
        push_clause(&mut out, 2, 0, b"say 'p'\x02'q'");
        assert_eq!(out, b"     2 *-* say 'p'?'q'\n");

        out.clear();
        push_tagged(&mut out, ">V>", 0, false, b"Z\x03Z", " => ", b"a\x04b");
        assert_eq!(out, b"       >V>   Z?Z => \"a?b\"\n");

        out.clear();
        push_operator(&mut out, ">O>", 0, b"|\x05|", b"a\x06b");
        assert_eq!(out, b"       >O>   \"|?|\" => \"a?b\"\n");

        // A byte at or above 0x80 is not sanitised, and neither are the
        // three control bytes the rule spares. Without these the rule could
        // be "every byte outside printable ASCII" and every line above would
        // still pass.
        out.clear();
        push_value(&mut out, ">>>", 0, b"\xff\x09\x0d\x80");
        assert_eq!(out, b"       >>>   \"\xff\x09\x0d\x80\"\n");
    }

    /// No spelling of `TRACE` reaches interactive debug while the setting
    /// in force is `OFF`, and none leaves it there when `OFF` is what it
    /// asks for. The `?R` rows are the positive control: without them the
    /// guard could be "never debug" and every `OFF` row would still pass.
    #[test]
    fn off_refuses_the_debug_flag_from_either_side() {
        let request = |bytes: &[u8]| parse_trace_request(bytes).expect("a recognised letter");
        let debug_of = |current: TraceMode, bytes: &[u8]| {
            let merged = applied(current, &request(bytes));
            (merged.letter, merged.debug)
        };
        let paused = TraceMode {
            debug: true,
            ..TraceMode::RESULTS
        };

        // A bare toggle from OFF, which `setTrace` skips entirely.
        assert_eq!(debug_of(TraceMode::OFF, b"?"), (b'O', false));
        // A letter that names OFF, which `parseTraceSetting` refuses the
        // flag to whatever was in force before it.
        assert_eq!(debug_of(TraceMode::OFF, b"?o"), (b'O', false));
        assert_eq!(debug_of(TraceMode::OFF, b"?off"), (b'O', false));
        assert_eq!(debug_of(paused, b"?o"), (b'O', false));
        assert_eq!(debug_of(paused, b"o"), (b'O', false));

        // The same two shapes against a setting that is not OFF.
        assert_eq!(debug_of(TraceMode::RESULTS, b"?"), (b'R', true));
        assert_eq!(debug_of(TraceMode::OFF, b"?r"), (b'R', true));
        assert_eq!(debug_of(paused, b"?"), (b'R', false));
    }

    /// `mode_from_setting`'s own nine-letter table plus the two silent
    /// defaults (empty, all-`?`) -- every arm this function has, asserted
    /// once each rather than only through the corpus's own two programs.
    #[test]
    fn every_recognised_letter_classifies_and_unrecognised_ones_report_the_byte() {
        // The empty setting is the normal one, the all-`?` one toggles the
        // debug flag on it (`r[dir.options.deviation.103]`).
        assert_eq!(mode_from_setting(b""), Ok(TraceMode::NORMAL));
        assert_eq!(
            mode_from_setting(b"?"),
            Ok(TraceMode {
                debug: true,
                ..TraceMode::NORMAL
            })
        );
        assert_eq!(mode_from_setting(b"??"), Ok(TraceMode::NORMAL));
        assert_eq!(mode_from_setting(b"a"), Ok(TraceMode::ALL));
        assert_eq!(
            mode_from_setting(b"?R"),
            Ok(TraceMode {
                debug: true,
                ..TraceMode::RESULTS
            })
        );
        assert_eq!(mode_from_setting(b"i"), Ok(TraceMode::INTERMEDIATES));
        assert_eq!(mode_from_setting(b"results"), Ok(TraceMode::RESULTS));
        // `L` is the one letter here that has something to show. Both
        // spellings, since `TRACE VALUE 'l'` reaches
        // the same classifier as `TRACE ?L` does.
        assert_eq!(mode_from_setting(b"L"), Ok(TraceMode::LABELS));
        assert_eq!(
            mode_from_setting(b"?l"),
            Ok(TraceMode {
                debug: true,
                ..TraceMode::LABELS
            })
        );
        assert_eq!(
            (TraceMode::LABELS.labels, TraceMode::LABELS.all),
            (true, false),
            "L echoes labels and nothing else"
        );
        // `labels` is set wherever `all` is, so the `||` in `tracing_clause`
        // reduces to `all` in every mode but `L` -- the property that keeps
        // this a change to one letter's behaviour rather than to four.
        for mode in [TraceMode::ALL, TraceMode::RESULTS, TraceMode::INTERMEDIATES] {
            assert!(mode.labels && mode.all, "{mode:?}");
        }
        // The five silent settings behave identically and are still five
        // distinct answers, because `TRACE()` reports the letter. Both
        // halves are asserted: same behaviour, different name.
        for letter in b"CEFNO" {
            let mode = mode_from_setting(&[*letter]).expect("a recognised letter");
            assert_eq!(
                (mode.all, mode.results, mode.intermediates, mode.labels),
                (false, false, false, false),
                "{} is silent",
                char::from(*letter)
            );
            assert_eq!(
                mode.letter,
                *letter,
                "{} keeps its own name",
                char::from(*letter)
            );
            assert_eq!(
                mode_from_setting(&[letter.to_ascii_lowercase()]),
                Ok(mode),
                "{} classifies case-insensitively",
                char::from(*letter)
            );
        }
        // Every letter round-trips: what `mode_from_setting` accepts is what
        // `TRACE()` reports back, for all nine. A mapping that collapsed two
        // letters onto one constant fails here rather than only in a corpus
        // program that happens to use the second one.
        for letter in b"ACEFILNOR" {
            let mode = mode_from_setting(&[*letter]).expect("a recognised letter");
            assert_eq!(mode.letter, *letter, "{}", char::from(*letter));
        }
        assert_eq!(mode_from_setting(b"z"), Err(b'z'));
        assert_eq!(mode_from_setting(b"?z"), Err(b'z'));
    }

    /// `is_whole_number`'s own pair: `trace value 5` raises 24.901 exactly like
    /// `trace 5` (a digit string is a skip count), and `trace value 'R'`
    /// behaves exactly like `trace r` (a letter is a setting).
    #[test]
    fn a_digit_string_is_a_whole_number_and_a_letter_is_not() {
        assert!(is_whole_number(b"5"));
        assert!(is_whole_number(b"0"));
        assert!(is_whole_number(b"-3"));
        assert!(!is_whole_number(b"R"));
        assert!(!is_whole_number(b""));
        assert!(!is_whole_number(b"5x"));
    }

    /// The formatting functions, checked against exact bytes (`cat -A` of
    /// `trace_output.rex` under `TRACE I`), one assertion per prefix shape,
    /// independent of whichever `run.rs`/`eval.rs` call site ends up calling
    /// each one.
    #[test]
    fn every_formatter_matches_its_own_oracle_transcript() {
        let mut out = Vec::new();
        push_clause(&mut out, 2, 0, b"x = 1 + 1");
        assert_eq!(out, b"     2 *-* x = 1 + 1\n");

        let mut out = Vec::new();
        push_value(&mut out, ">L>", 0, b"1");
        assert_eq!(out, b"       >L>   \"1\"\n");

        let mut out = Vec::new();
        push_operator(&mut out, ">O>", 0, b"+", b"2");
        assert_eq!(out, b"       >O>   \"+\" => \"2\"\n");

        let mut out = Vec::new();
        push_value(&mut out, ">>>", 0, b"2");
        assert_eq!(out, b"       >>>   \"2\"\n");

        let mut out = Vec::new();
        push_tagged(&mut out, ">=>", 0, false, b"X", " <= ", b"2");
        assert_eq!(out, b"       >=>   X <= \"2\"\n");

        let mut out = Vec::new();
        push_tagged(&mut out, ">V>", 0, false, b"X", " => ", b"2");
        assert_eq!(out, b"       >V>   X => \"2\"\n");

        // Indent 4, the say-inside-a-matched-THEN shape:
        // `       >L>       "big"` -- one clause's own value lines sit at
        // the clause's own indent, never deeper.
        let mut out = Vec::new();
        push_value(&mut out, ">L>", 4, b"big");
        assert_eq!(out, b"       >L>       \"big\"\n");

        // `>A>`, `>F>` and `>R>`.
        // `>A>`, indent 0: `call sub 1,,3` under `trace i`.
        let mut out = Vec::new();
        push_value(&mut out, ">A>", 0, b"1");
        assert_eq!(out, b"       >A>   \"1\"\n");

        // The omitted position's own line, which is empty rather than
        // absent -- the same formatter with no value.
        let mut out = Vec::new();
        push_value(&mut out, ">A>", 0, b"");
        assert_eq!(out, b"       >A>   \"\"\n");

        // `>F>`, indent 0, tag *unquoted*: `zz = sub(1, 2)` under `trace i`.
        let mut out = Vec::new();
        push_tagged(&mut out, ">F>", 0, false, b"SUB", " => ", b"3");
        assert_eq!(out, b"       >F>   SUB => \"3\"\n");

        // `>R>`, indent 2, tag *quoted* -- the callee's own indent, since a
        // `USE ARG` sits inside a called routine by construction.
        let mut out = Vec::new();
        push_tagged(&mut out, ">R>", 2, true, b"ORIG", " => ", b"Q");
        assert_eq!(out, b"       >R>     \"ORIG\" => \"Q\"\n");
    }

    /// The `>A>`, `>F>` and `>R>` gates, which are **not** all the same one:
    /// `>A>`/`>F>` are `intermediates` and `>R>` is `results` (argument and
    /// function lines against the alias line, and measured -- `trace r` on an
    /// aliasing `USE ARG >q` shows `>R>` and nothing else).
    #[test]
    fn the_two_argument_prefixes_are_intermediates_and_the_alias_prefix_is_results() {
        let mut interp = Interp::new();
        activate_empty(&mut interp);
        interp.set_trace_mode(TraceMode::RESULTS);
        interp.trace_argument(0, b"1");
        interp.trace_function(0, b"SUB", b"3");
        interp.trace_alias(0, b"ORIG", b"Q");
        assert_eq!(
            interp.trace, b"       >R>   \"ORIG\" => \"Q\"\n",
            "under RESULTS only the alias line is shown"
        );

        let mut interp = Interp::new();
        activate_empty(&mut interp);
        interp.set_trace_mode(TraceMode::INTERMEDIATES);
        interp.trace_argument(0, b"1");
        interp.trace_function(0, b"SUB", b"3");
        interp.trace_alias(0, b"ORIG", b"Q");
        assert_eq!(
            interp.trace,
            b"       >A>   \"1\"\n       >F>   SUB => \"3\"\n       >R>   \"ORIG\" => \"Q\"\n",
            "under INTERMEDIATES all three are shown"
        );

        let mut interp = Interp::new();
        activate_empty(&mut interp);
        interp.trace_argument(0, b"1");
        interp.trace_function(0, b"SUB", b"3");
        interp.trace_alias(0, b"ORIG", b"Q");
        assert!(interp.trace.is_empty(), "TraceMode::OFF is silent");
    }

    /// `Interp::trace_clause`/`trace_result`/`trace_keyword` are each
    /// gated correctly -- silent under `TraceMode::OFF`, and each fires
    /// only under the mode that names it (`>>>`/`>K>` under `results`,
    /// **not** requiring `intermediates`, matching `trace r` alone already
    /// showing both).
    /// Pushes the one activation these gates read their mode from.
    fn activate_empty(interp: &mut Interp) {
        use std::rc::Rc;

        let program =
            Rc::new(correxxt_parse::parse_program(Vec::new()).expect("the empty program"));
        let program_id = interp.programs.insert(Rc::clone(&program));
        let plan = interp.plan_for(
            crate::plan::BodyKey {
                program: program_id,
                directive: None,
            },
            &program.main,
            &program.symbols,
            &program.source,
        );
        let frame = interp.roots.push_slots(plan.len());
        let id = interp.next_activation_id();
        interp.push_activation(crate::Activation::new(id, program, program_id, plan, frame));
    }

    #[test]
    fn the_three_gates_fire_under_exactly_the_modes_that_should_show_them() {
        let mut interp = Interp::new();
        activate_empty(&mut interp);
        interp.trace_clause(1, 0, b"say 1");
        interp.trace_result(0, b"1");
        interp.trace_keyword(0, "TO", b"2");
        assert!(interp.trace.is_empty(), "TraceMode::OFF is silent");

        let mut interp = Interp::new();
        activate_empty(&mut interp);
        interp.set_trace_mode(TraceMode::RESULTS);
        interp.trace_clause(1, 0, b"say 1");
        interp.trace_result(0, b"1");
        interp.trace_keyword(0, "TO", b"2");
        assert_eq!(
            interp.trace,
            b"     1 *-* say 1\n       >>>   \"1\"\n       >K>   \"TO\" => \"2\"\n"
        );
    }
}

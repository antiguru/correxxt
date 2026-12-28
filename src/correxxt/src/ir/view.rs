//! The IR for a viewer: every body's ops as JSON ([`listing`]), and a [`Stepper`] that stops a
//! running program between two ops and shows its registers and variables.
//!
//! The `ir-view` feature compiles both. Only the browser module has it (`src/browser`), as the
//! stepper costs the driver a test per op. `docs/design/architecture.md`, "The IR view", describes
//! what the two sides write to each other.

use std::io::{BufRead, Write};

use correxxt_cast::CastFrom;
use correxxt_core::{ObjRef, RegFrame};
use correxxt_parse::{
    CodeBody, DirectiveKind, Instruction, InstructionKind, NodeKind, Program, ProgramSource,
    SourceKind, SymbolTable,
};
use json_event_parser::{JsonEvent, LowLevelJsonSerializer};

use super::golden::{annotated_source, op_texts};
use super::{Chunk, Op, UseArgOp};
use crate::run::block_left_at;
use crate::trace::ChunkTrace;
use crate::{Code, Interp};

/// How many bytes of a value a stop shows.
const MOST_VALUE: usize = 200;
/// How many variables a stop shows.
const MOST_VARIABLES: usize = 500;
/// The key of a string that `INTERPRET` runs. A body's own key is a number.
const FRAGMENT: &str = "interpret";

/// Events of a JSON text, written to memory.
struct Json {
    out: Vec<u8>,
    serializer: LowLevelJsonSerializer,
}

impl Json {
    fn new() -> Json {
        Json {
            out: Vec::new(),
            serializer: LowLevelJsonSerializer::new(),
        }
    }

    fn event(&mut self, event: JsonEvent<'_>) {
        self.serializer
            .serialize_event(event, &mut self.out)
            .expect("the events make one JSON value, and memory takes every write");
    }

    fn key(&mut self, key: &str) {
        self.event(JsonEvent::ObjectKey(key.into()));
    }

    fn text(&mut self, text: &str) {
        self.event(JsonEvent::String(text.into()));
    }

    fn number(&mut self, number: usize) {
        self.event(JsonEvent::Number(number.to_string().into()));
    }

    fn numbers(&mut self, key: &str, numbers: &[u32]) {
        self.key(key);
        self.event(JsonEvent::StartArray);
        for number in numbers {
            self.number(usize::cast_from(*number));
        }
        self.event(JsonEvent::EndArray);
    }
}

/// Every body of `text` under the setting programs start with, as a JSON object: `bodies`, or
/// `error` where the program does not parse.
pub(crate) fn listing(text: Vec<u8>) -> Vec<u8> {
    let mut json = Json::new();
    json.event(JsonEvent::StartObject);
    match correxxt_parse::parse_program(text) {
        Ok(program) => {
            json.key("bodies");
            json.event(JsonEvent::StartArray);
            let names = body_names(&program);
            for ((body, _, kind), name) in crate::ir_bodies(&program).into_iter().zip(names) {
                let plan =
                    crate::plan::Plan::build(body, &program.symbols, Some(&program.source), kind);
                let chunk = super::compile(body, &program.symbols, &plan, plain_setting());
                let key = body_key(body, &program.source);
                write_body(
                    &mut json,
                    &key,
                    Some(&name),
                    chunk.as_ref().ok(),
                    (body, &program.symbols),
                    &program.source,
                );
            }
            json.event(JsonEvent::EndArray);
        }
        Err(error) => {
            json.key("error");
            json.text(&format!("{error:?}"));
        }
    }
    json.event(JsonEvent::EndObject);
    json.out
}

/// The setting a program starts under, which its listing is compiled for.
fn plain_setting() -> ChunkTrace {
    ChunkTrace::of(crate::trace::mode_from_setting(b"n").expect("N is a TRACE setting"))
}

/// What each of [`crate::ir_bodies`] is called: the directive and the name it gives.
fn body_names(program: &Program) -> Vec<String> {
    let mut names = vec!["main".to_string()];
    for directive in &program.directives {
        let (what, name, body) = match &directive.kind {
            DirectiveKind::Method(method) => ("::METHOD", &method.name, method.body.is_some()),
            DirectiveKind::Attribute(attribute) => {
                ("::ATTRIBUTE", &attribute.name, attribute.body.is_some())
            }
            DirectiveKind::Routine(routine) => ("::ROUTINE", &routine.name, routine.body.is_some()),
            _ => continue,
        };
        if body {
            names.push(format!("{what} {}", String::from_utf8_lossy(name)));
        }
    }
    names
}

/// What names `body` to both sides: where its first clause starts in the source.
fn body_key(body: &CodeBody, source: &ProgramSource) -> String {
    if source.kind() == SourceKind::Interpret {
        return FRAGMENT.to_string();
    }
    body.instructions
        .first()
        .map_or(0, |clause| clause.clause_span.start)
        .to_string()
}

/// One body: its `key`, its `name`, and its `ops`, which a body that is past a width of the
/// compiled form has none of.
fn write_body(
    json: &mut Json,
    key: &str,
    name: Option<&str>,
    chunk: Option<&Chunk>,
    (body, symbols): (&CodeBody, &SymbolTable),
    source: &ProgramSource,
) {
    json.event(JsonEvent::StartObject);
    json.key("key");
    json.text(key);
    if let Some(name) = name {
        json.key("name");
        json.text(name);
    }
    json.key("ops");
    json.event(JsonEvent::StartArray);
    if let Some(chunk) = chunk {
        for (at, (op, text)) in chunk.ops.iter().zip(op_texts(chunk)).enumerate() {
            let at = u32::try_from(at).expect("a position in a stream, which u32 holds");
            json.event(JsonEvent::StartObject);
            json.key("text");
            json.text(&text);
            if let Some(names) = named(chunk, body, symbols, op) {
                json.key("names");
                json.text(&names);
            }
            if let Some((index, end)) = clause_of(op, body, at) {
                json.key("end");
                json.number(usize::cast_from(end));
                if let Some((line, text)) = annotated_source(index, body, source) {
                    json.key("line");
                    json.number(line);
                    json.key("source");
                    json.text(&text);
                }
                if !matches!(op, Op::LoopTest { .. }) {
                    json.numbers("with", &partners(chunk, body, usize::cast_from(index)));
                }
            }
            json.numbers("to", &targets(chunk, body, at, op));
            json.event(JsonEvent::EndObject);
        }
    }
    json.event(JsonEvent::EndArray);
    json.event(JsonEvent::EndObject);
}

/// The instruction whose clause `op` starts, and where its ops end. The `END` of a loop is the one
/// op at `at` that ends a pass.
fn clause_of(op: &Op, body: &CodeBody, at: u32) -> Option<(u32, u32)> {
    match op {
        Op::Clause { index, end }
        | Op::CallingClause { index, end }
        | Op::LoopTest { index, end } => Some((*index, *end)),
        Op::LoopNext { index } => {
            let end = block_end(body.instructions.get(usize::cast_from(*index))?)?;
            Some((u32::try_from(end).ok()?, at + 1))
        }
        _ => None,
    }
}

/// What `op` loads or stores, by the name or the text the program has for it, where the op's own
/// text has a number alone.
fn named(chunk: &Chunk, body: &CodeBody, symbols: &SymbolTable, op: &Op) -> Option<String> {
    match op {
        Op::Const { konst, .. } => {
            let text = chunk.consts.get(usize::cast_from(*konst))?;
            let shown = text.get(..MOST_VALUE).unwrap_or(text);
            Some(format!("'{}'", String::from_utf8_lossy(shown)))
        }
        Op::Load { symbol, .. } | Op::LoadConstant { symbol, .. } => {
            Some(symbols.name(*symbol).to_string())
        }
        Op::Store { index, .. } => {
            let clause = body.instructions.get(usize::cast_from(*index))?;
            let InstructionKind::Assignment { target, .. } = &clause.kind else {
                return None;
            };
            match *body.exprs.node(*target).kind() {
                NodeKind::Variable(symbol)
                | NodeKind::Stem(symbol)
                | NodeKind::Compound(symbol) => Some(symbols.name(symbol).to_string()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Where the op at `at` can go besides the op after it.
fn targets(chunk: &Chunk, body: &CodeBody, at: u32, op: &Op) -> Vec<u32> {
    let after = |instruction: Option<usize>| {
        instruction.and_then(|instruction| chunk.op_at(instruction + 1))
    };
    let kind = |index: &u32| {
        body.instructions
            .get(usize::cast_from(*index))
            .map(|instruction| &instruction.kind)
    };
    let loop_end = |index: &u32| match kind(index) {
        Some(InstructionKind::Do(block) | InstructionKind::Loop(block)) => after(block.end),
        _ => None,
    };
    let first = |index: &u32| after(Some(usize::cast_from(*index)));
    let found = match op {
        Op::Jump { target } | Op::JumpUnless { target, .. } | Op::ConditionJump { target, .. } => {
            vec![Some(*target)]
        }
        Op::ListDecide { skip, .. }
        | Op::UseArg(UseArgOp::Bind { skip, .. } | UseArgOp::Hold { skip, .. }) => {
            vec![Some(at + 1 + skip)]
        }
        Op::GuardTest { exec, .. } => vec![Some(*exec)],
        Op::LoopRun { index } => vec![loop_end(index)],
        Op::LoopNext { index } => {
            let test = chunk.loop_test_at(usize::cast_from(*index));
            vec![
                test.map(|test| test.test).or_else(|| first(index)),
                loop_end(index),
            ]
        }
        Op::LoopTested { index, .. } => vec![first(index), loop_end(index)],
        Op::EndWhen => vec![when_ended(chunk, body, at).and_then(|exit| chunk.op_at(exit))],
        Op::Escape { index } => {
            let at = usize::cast_from(*index);
            let end = block_left_at(&body.instructions, at)
                .and_then(|block| block_end(&body.instructions[block]));
            vec![match kind(index) {
                Some(InstructionKind::Iterate { .. }) => {
                    end.and_then(|end| clause_op(chunk, body, end))
                }
                _ => after(end),
            }]
        }
        _ => Vec::new(),
    };
    let mut targets: Vec<u32> = found.into_iter().flatten().collect();
    targets.dedup();
    targets
}

/// Where the `WHEN` whose branch the [`Op::EndWhen`] at `at` ends goes on: past its `SELECT`. None
/// for the end of an `OTHERWISE` or of a labelled block, which the op after it follows.
fn when_ended(chunk: &Chunk, body: &CodeBody, at: u32) -> Option<usize> {
    body.instructions.iter().find_map(|clause| {
        let (InstructionKind::When {
            false_target, exit, ..
        }
        | InstructionKind::WhenCase {
            false_target, exit, ..
        }) = &clause.kind
        else {
            return None;
        };
        // The branch ends in front of the clause that a false `WHEN` goes to, with the last such op.
        let next = clause_op(chunk, body, (*false_target)?)?;
        let between = chunk.ops_in(at + 1, next)?;
        let last = (at + 1..)
            .zip(between)
            .all(|(at, op)| !matches!(op, Op::EndWhen) && clause_of(op, body, at).is_none());
        if last { *exit } else { None }
    })
}

/// The clauses that make one construct with the clause at `index`: a `DO` and its `END`, an `IF`
/// and its `ELSE`, a `SELECT` with its branches. Their ops, the one at `index` among them, or
/// none for a clause that stands alone.
fn partners(chunk: &Chunk, body: &CodeBody, index: usize) -> Vec<u32> {
    let instructions = &body.instructions;
    let Some(clause) = instructions.get(index) else {
        return Vec::new();
    };
    let opener = match &clause.kind {
        InstructionKind::End { block, .. } | InstructionKind::Finally { block } => *block,
        InstructionKind::Catch(catch) => catch.block,
        InstructionKind::Else { .. } => instructions.iter().position(|clause| {
            matches!(&clause.kind, InstructionKind::If { false_target, .. }
                if *false_target == Some(index))
        }),
        InstructionKind::When { .. }
        | InstructionKind::WhenCase { .. }
        | InstructionKind::Otherwise => instructions.iter().position(|clause| {
            matches!(&clause.kind, InstructionKind::Select { whens, otherwise, .. }
                if whens.contains(&index) || *otherwise == Some(index))
        }),
        _ => Some(index),
    };
    let Some(opener) = opener.filter(|opener| *opener < instructions.len()) else {
        return Vec::new();
    };
    let mut members = vec![opener];
    members.extend(parts_after(instructions, opener));
    if members.len() < 2 {
        return Vec::new();
    }
    members.sort_unstable();
    members
        .into_iter()
        .filter_map(|member| clause_op(chunk, body, member))
        .collect()
}

/// The op that starts the clause at `index`: past those that end the branches in front of it.
fn clause_op(chunk: &Chunk, body: &CodeBody, index: usize) -> Option<u32> {
    let first = chunk.op_at(index)?;
    (first..)
        .zip(chunk.ops.iter().skip(usize::cast_from(first)))
        .find(|(at, op)| clause_of(op, body, *at).is_some())
        .map(|(at, _)| at)
}

/// The `END` of the block that `opener` opens.
fn block_end(opener: &Instruction) -> Option<usize> {
    match &opener.kind {
        InstructionKind::Do(block) | InstructionKind::Loop(block) => block.end,
        InstructionKind::Select { end, .. } => *end,
        _ => None,
    }
}

/// The clauses after `opener` that belong to its construct.
fn parts_after(instructions: &[Instruction], opener: usize) -> Vec<usize> {
    let mut parts = Vec::new();
    let handlers = match &instructions[opener].kind {
        InstructionKind::Do(block) | InstructionKind::Loop(block) => &block.handlers,
        InstructionKind::Select {
            whens,
            otherwise,
            handlers,
            ..
        } => {
            parts.extend(whens);
            parts.extend(otherwise);
            handlers
        }
        InstructionKind::If { false_target, .. } => {
            parts.extend(false_target.filter(|at| {
                instructions
                    .get(*at)
                    .is_some_and(|clause| matches!(clause.kind, InstructionKind::Else { .. }))
            }));
            &None
        }
        _ => return parts,
    };
    if let Some(handlers) = handlers {
        parts.extend(&handlers.catches);
        parts.extend(handlers.finally);
    }
    parts.extend(block_end(&instructions[opener]));
    parts
}

/// How far a program runs before it stops, breakpoints aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Going {
    /// To the next op.
    Op,
    /// To the next clause.
    Clause,
    /// To the next clause that is not deeper than this many activations.
    Over(usize),
    /// To the end.
    On,
}

/// Where a program stops however it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Breakpoint {
    /// Each clause that starts on this line of the program.
    Line(usize),
    /// The op at this position of the body with this key.
    Op(String, u32),
}

/// One command: how to go on, and every breakpoint there is.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Command {
    word: String,
    breakpoints: Vec<Breakpoint>,
}

/// Reads `op`, `clause`, `over` or `go`, and after it a breakpoint a word: `L12` for a line, `0:4`
/// for op 4 of the body with the key 0. A word of neither form counts for nothing.
fn command(line: &str) -> Command {
    let mut words = line.split_ascii_whitespace();
    Command {
        word: words.next().unwrap_or_default().to_string(),
        breakpoints: words
            .filter_map(|word| match word.strip_prefix('L') {
                Some(line) => line.parse().ok().map(Breakpoint::Line),
                None => {
                    let (key, at) = word.split_once(':')?;
                    Some(Breakpoint::Op(key.to_string(), at.parse().ok()?))
                }
            })
            .collect(),
    }
}

/// The two ends that stop a program: each stop goes to one, and the other says how to go on. Where
/// either fails or ends, the program runs on without another stop.
pub struct Stepper {
    stops: Box<dyn Write + Send>,
    commands: Box<dyn BufRead + Send>,
    going: Going,
    breakpoints: Vec<Breakpoint>,
    /// The program's own source, by its address, once it has started. Rexx code of any other
    /// source runs without a stop, except a string that `INTERPRET` runs.
    source: Option<usize>,
    /// The body the last stop was in, by its key, its chunk's address and how many ops that has.
    /// A stop writes the body only where it is another one.
    shown: Option<(String, usize, usize)>,
    /// The op that ran last, by its chunk's address and its place.
    ran: Option<(usize, u32)>,
}

impl std::fmt::Debug for Stepper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stepper")
            .field("going", &self.going)
            .field("breakpoints", &self.breakpoints)
            .finish_non_exhaustive()
    }
}

impl Stepper {
    pub fn new(stops: Box<dyn Write + Send>, commands: Box<dyn BufRead + Send>) -> Stepper {
        Stepper {
            stops,
            commands,
            going: Going::On,
            breakpoints: Vec::new(),
            source: None,
            shown: None,
            ran: None,
        }
    }

    /// Whether a step ends in front of an op, which `opens` a clause or doesn't.
    fn step_ends(&self, opens: bool, depth: usize) -> bool {
        match self.going {
            Going::Op => true,
            Going::Clause => opens,
            Going::Over(from) => opens && depth <= from,
            Going::On => false,
        }
    }

    /// Whether a breakpoint is on op `at` of the listed body with this key, or on the line of the
    /// clause that it opens. Asks for either only where a breakpoint needs it.
    fn breaks_at(
        &self,
        at: u32,
        line: impl Fn() -> Option<usize>,
        key: impl Fn() -> Option<String>,
    ) -> bool {
        self.breakpoints.iter().any(|breakpoint| match breakpoint {
            Breakpoint::Line(on) => line() == Some(*on),
            Breakpoint::Op(body, on) => *on == at && key().as_ref() == Some(body),
        })
    }

    /// Waits for the next command and takes it, or answers false where none comes.
    fn wait(&mut self, depth: usize) -> bool {
        let mut line = String::new();
        if !matches!(self.commands.read_line(&mut line), Ok(length) if length > 0) {
            return false;
        }
        let Command { word, breakpoints } = command(&line);
        self.breakpoints = breakpoints;
        self.going = match word.as_str() {
            "op" => Going::Op,
            "clause" => Going::Clause,
            "over" => Going::Over(depth),
            _ => Going::On,
        };
        true
    }
}

impl Interp {
    /// Whether a [`Stepper`] stops this program.
    #[inline(always)]
    pub(crate) fn stepping(&self) -> bool {
        self.stepper.is_some()
    }

    /// Takes the first command, with `source` as the program's own.
    pub(crate) fn start_stepping(&mut self, source: &ProgramSource) {
        if let Some(mut stepper) = self.stepper.take() {
            stepper.source = Some(std::ptr::from_ref(source).addr());
            // An `over` has no level to stay on yet, and stops at the first clause.
            if stepper.wait(usize::MAX) {
                self.stepper = Some(stepper);
            }
        }
    }

    /// Stops in front of op `at` where the stepper says so, and waits there until it says how to
    /// go on. Runs no Rexx code, so that a look changes nothing.
    #[cold]
    #[inline(never)]
    pub(crate) fn step(
        &mut self,
        code: &Code<'_>,
        chunk: &Chunk,
        registers: RegFrame<'_>,
        source: Option<&ProgramSource>,
        at: u32,
    ) {
        let (Some(stepper), Some(source)) = (&mut self.stepper, source) else {
            return;
        };
        let here = Some((std::ptr::from_ref(chunk).addr(), at));
        let again = std::mem::replace(&mut stepper.ran, here) == here;
        let own = stepper.source == Some(std::ptr::from_ref(source).addr());
        if !own && source.kind() != SourceKind::Interpret {
            return;
        }
        let Some(op) = chunk.ops.get(usize::cast_from(at)) else {
            return;
        };
        // The end of an `OTHERWISE` runs once to leave the branch and once more to go on.
        if again && matches!(op, Op::EndWhen) {
            return;
        }
        let clause = clause_of(op, code.body, at)
            .and_then(|(index, _)| code.body.instructions.get(usize::cast_from(index)));
        let depth = self.activation_depth();
        let Some(stepper) = &self.stepper else {
            return;
        };
        let line = || clause.map(|clause| source.line_of(clause.clause_span.start));
        // A chunk of another setting has other ops than the listing, whose places breakpoints name.
        let key = || (chunk.trace() == plain_setting()).then(|| body_key(code.body, source));
        if !stepper.step_ends(clause.is_some(), depth) && !(own && stepper.breaks_at(at, line, key))
        {
            return;
        }
        let key = body_key(code.body, source);
        let shown = (key, std::ptr::from_ref(chunk).addr(), chunk.ops.len());
        let known = shown.0 != FRAGMENT && stepper.shown.as_ref() == Some(&shown);
        self.hand_over_output();
        // A clause's opening clears the registers from here on.
        let live = match op {
            Op::Clause { index, .. } | Op::CallingClause { index, .. } => {
                chunk.opening_at(usize::cast_from(*index)).register_top
            }
            _ => registers.len(),
        };
        let mut stop = Json::new();
        stop.event(JsonEvent::StartObject);
        stop.key("at");
        stop.number(usize::cast_from(at));
        stop.key("depth");
        stop.number(depth);
        stop.key("key");
        stop.text(&shown.0);
        if !known {
            stop.key("body");
            write_body(
                &mut stop,
                &shown.0,
                None,
                Some(chunk),
                (code.body, code.symbols),
                source,
            );
        }
        stop.key("registers");
        stop.event(JsonEvent::StartArray);
        for register in 0..registers.len() {
            let value = registers.get(register);
            if register < live && value != ObjRef::NIL {
                self.write_value(&mut stop, value);
            } else {
                stop.event(JsonEvent::Null);
            }
        }
        stop.event(JsonEvent::EndArray);
        stop.key("variables");
        stop.event(JsonEvent::StartArray);
        let mut variables =
            crate::dispatch::context::local_variable_entries(self, 0).unwrap_or_default();
        variables.sort_by(|(left, _), (right, _)| left.cmp(right));
        let mut listed = Vec::new();
        for (name, value) in variables {
            let tails = match name.ends_with(b".") && self.is_stem_object(value) {
                true => self.stem_live_tails(value),
                false => Vec::new(),
            };
            listed.push((name.clone(), value));
            listed.extend(tails.into_iter().map(|(tail, value)| {
                let compound = [&name[..], &tail].concat();
                (compound, value)
            }));
            if listed.len() > MOST_VARIABLES {
                break;
            }
        }
        for (name, value) in listed.into_iter().take(MOST_VARIABLES) {
            stop.event(JsonEvent::StartObject);
            stop.key("name");
            stop.text(&String::from_utf8_lossy(&name));
            stop.key("value");
            self.write_value(&mut stop, value);
            stop.event(JsonEvent::EndObject);
        }
        stop.event(JsonEvent::EndArray);
        stop.event(JsonEvent::EndObject);
        stop.out.push(b'\n');
        if let Some(mut stepper) = self.stepper.take()
            && stepper.stops.write_all(&stop.out).is_ok()
            && stepper.stops.flush().is_ok()
            && stepper.wait(depth)
        {
            stepper.shown = Some(shown);
            self.stepper = Some(stepper);
        }
    }

    /// `value` as its text and whether it is a string, with no message sent to it.
    fn write_value(&mut self, json: &mut Json, value: ObjRef) {
        let text = self.default_string_value_text(value);
        let shown = text.get(..MOST_VALUE).unwrap_or(&text);
        json.event(JsonEvent::StartObject);
        json.key("text");
        json.text(&String::from_utf8_lossy(shown));
        json.key("more");
        json.event(JsonEvent::Boolean(shown.len() < text.len()));
        json.key("string");
        let string = crate::redirect::is_string(self, value);
        json.event(JsonEvent::Boolean(string));
        json.event(JsonEvent::EndObject);
    }
}

#[cfg(test)]
mod tests;

//! The op-stream serialiser: one line per op, read by the golden tests in
//! `golden_tests.rs` and by [`crate::render_ir`], which the `rexx-ir` binary
//! prints.

use correxxt_cast::CastFrom;
use correxxt_parse::Operator;

use super::{Chunk, ConditionKeyword, Op, PlanSlot};
use crate::run::{QueueKeyword, ReturnKeyword};

/// Renders `chunk` as one line per op: `"{index}: {OpName}[ field=value]*"`,
/// each value region headed by a `value node=N:` line naming its slot's root.
pub(crate) fn render(chunk: &Chunk) -> String {
    let mut out = String::new();
    let mut regions: Vec<_> = chunk.value_regions().to_vec();
    regions.sort_unstable_by_key(|region| region.start);
    let mut regions = regions.into_iter().peekable();
    for (index, op) in chunk.ops.iter().enumerate() {
        if let Some(region) = regions.next_if(|region| usize::cast_from(region.start) == index) {
            out.push_str(&format!("{REGION_HEADER}{}:\n", region.root.index()));
        }
        match op {
            Op::TraceKeyword { role, src } => {
                out.push_str(&format!("{index}: TraceKeyword role={role:?} src={src}\n"));
            }
            Op::ForwardPart {
                index: at,
                part,
                src,
            } => {
                out.push_str(&format!(
                    "{index}: ForwardPart index={at} part={part:?} src={src}\n"
                ));
            }
            Op::LoopHeaderValue { role, src } => {
                out.push_str(&format!(
                    "{index}: LoopHeaderValue role={role:?} src={src}\n"
                ));
            }
            Op::LoopRun { index: at } => {
                out.push_str(&format!("{index}: LoopRun index={at}\n"));
            }
            Op::Signal { index: at, src } => {
                out.push_str(&format!(
                    "{index}: Signal index={at} src={}\n",
                    render_register(*src)
                ));
            }
            Op::ParseStore { slot, value, .. } => {
                out.push_str(&format!(
                    "{index}: ParseStore slot={slot} value={:?}\n",
                    value.object().decode()
                ));
            }
            Op::ParseBegin {
                index: at,
                src,
                base,
                to,
                opening,
            } => {
                out.push_str(&format!(
                    "{index}: ParseBegin index={at} src={} base={} to={to} opening={opening:?}\n",
                    render_arg(*src),
                    render_arg(*base)
                ));
            }
            Op::ParseRun {
                index: at,
                base,
                from,
                to,
                operand,
            } => {
                out.push_str(&format!(
                    "{index}: ParseRun index={at} base={base} from={from} to={to} operand={}\n",
                    render_arg(*operand)
                ));
            }
            Op::LoopNext { index: at } => {
                out.push_str(&format!("{index}: LoopNext index={at}\n"));
            }
            Op::ExecValue { index: at, src } => {
                out.push_str(&format!("{index}: ExecValue index={at} src={src}\n"));
            }
            Op::ExecWith { index: at, src } => {
                out.push_str(&format!("{index}: ExecWith index={at} src={src}\n"));
            }
            Op::CommandOpen { index: at, src } => {
                out.push_str(&format!("{index}: CommandOpen index={at} src={src}\n"));
            }
            Op::Redirect {
                index: at,
                stream,
                src,
            } => {
                out.push_str(&format!(
                    "{index}: Redirect index={at} stream={stream:?} src={}\n",
                    render_arg(*src)
                ));
            }
            Op::RaisePart {
                index: at,
                part,
                src,
            } => {
                let src = match *src {
                    Op::ARG_OMITTED => "omitted".to_string(),
                    src => src.to_string(),
                };
                out.push_str(&format!(
                    "{index}: RaisePart index={at} part={part:?} src={src}\n"
                ));
            }
            Op::ReplyCheck { index: at } => {
                out.push_str(&format!("{index}: ReplyCheck index={at}\n"));
            }
            Op::SelectCase { index: at, src } => {
                out.push_str(&format!("{index}: SelectCase index={at} src={src}\n"));
            }
            Op::LoopTest { index: at, end } => {
                out.push_str(&format!("{index}: LoopTest index={at} end={end}\n"));
            }
            Op::LoopTested {
                index: at,
                src,
                list,
            } => {
                out.push_str(&format!(
                    "{index}: LoopTested index={at} src={src} list={list}\n"
                ));
            }
            Op::Clause { index: at, end } => {
                out.push_str(&format!("{index}: Clause index={at} end={end}\n"));
            }
            Op::CallingClause { index: at, end } => {
                out.push_str(&format!("{index}: CallingClause index={at} end={end}\n"));
            }
            Op::TraceClause { index: at } => {
                out.push_str(&format!("{index}: TraceClause index={at}\n"));
            }
            Op::CallArgs {
                node,
                site,
                argc,
                dst,
            } => {
                out.push_str(&format!(
                    "{index}: CallArgs node={} site={site} argc={argc} dst={dst}\n",
                    node.index()
                ));
            }
            Op::Send {
                site,
                recv,
                argc,
                dst,
                form,
            } => {
                out.push_str(&format!(
                    "{index}: Send site={site} recv={recv} argc={argc} dst={dst} form={form:?}\n"
                ));
            }
            Op::SendWith {
                site,
                recv,
                argc,
                dst,
                scope,
                form,
            } => {
                let scope = if *scope == Op::NO_SCOPE {
                    "-".to_string()
                } else {
                    scope.to_string()
                };
                out.push_str(&format!(
                    "{index}: SendWith site={site} recv={recv} argc={argc} dst={dst} scope={scope} \
                     form={form:?}\n"
                ));
            }
            Op::Reference { node, dst } => {
                out.push_str(&format!(
                    "{index}: Reference node={} dst={dst}\n",
                    node.index()
                ));
            }
            Op::ClassAt { node, dst } => {
                out.push_str(&format!(
                    "{index}: ClassAt node={} dst={dst}\n",
                    node.index()
                ));
            }
            Op::SendScope { recv, scope } => {
                out.push_str(&format!("{index}: SendScope recv={recv} scope={scope}\n"));
            }
            Op::List { argc, dst } => {
                out.push_str(&format!("{index}: List argc={argc} dst={dst}\n"));
            }
            Op::PushArg { src } => {
                out.push_str(&format!("{index}: PushArg src={}\n", render_arg(*src)));
            }
            Op::TraceArgument { src } => {
                out.push_str(&format!(
                    "{index}: TraceArgument src={}\n",
                    render_arg(*src)
                ));
            }
            Op::TargetArgument { src } => {
                out.push_str(&format!(
                    "{index}: TargetArgument src={}\n",
                    render_arg(*src)
                ));
            }
            Op::AssignTarget {
                node,
                value,
                parts,
                count,
            } => {
                out.push_str(&format!(
                    "{index}: AssignTarget node={} value={value} parts={parts} count={count}\n",
                    node.index()
                ));
            }
            Op::TraceFunction { node, src } => {
                out.push_str(&format!(
                    "{index}: TraceFunction node={} src={src}\n",
                    node.index()
                ));
            }
            Op::CaseTest {
                index: at,
                case,
                src,
                dst,
            } => {
                out.push_str(&format!(
                    "{index}: CaseTest index={at} case={case} src={src} dst={dst}\n"
                ));
            }
            Op::Const { dst, konst } => {
                out.push_str(&format!("{index}: Const dst={dst} konst={konst}\n"));
            }
            Op::Answer { src } => {
                out.push_str(&format!("{index}: Answer src={src}\n"));
            }
            Op::ListDecide { src, last, skip } => {
                out.push_str(&format!(
                    "{index}: ListDecide src={src} last={last} skip={skip}\n"
                ));
            }
            Op::GuardTest {
                index: at,
                src,
                list,
                exec,
            } => {
                out.push_str(&format!(
                    "{index}: GuardTest index={at} src={src} list={list} exec={exec}\n"
                ));
            }
            // The `symbol` field is not rendered, for the reason [`Op::Load`]'s
            // is not: a `SymbolId`'s index is into a table pre-seeded with
            // every keyword spelling, so the number says nothing about the
            // program. What identifies this one is the register it lands in and
            // the expression the test compiled.
            Op::LoadConstant { dst, .. } => {
                out.push_str(&format!("{index}: LoadConstant dst={dst}\n"));
            }
            Op::TraceLiteral { src } => {
                out.push_str(&format!("{index}: TraceLiteral src={src}\n"));
            }
            // **The `symbol` field is deliberately not rendered.** A
            // `SymbolId`'s index is
            // into the one symbol table `scan` pre-seeds with every keyword
            // spelling before it reads a byte of source, so the number a
            // program's own first symbol gets says nothing about that program
            // and would move under any change to those tables. What identifies
            // the symbol here without that is `at`, its own frame slot, which
            // the plan assigns from the program alone;
            // `a_compiled_read_names_the_symbol_its_expression_does` is what
            // pins the id itself, against the parsed expression rather than
            // against a number.
            // An environment read's `at` is its memo site rather than a
            // slot, and is named as one.
            Op::Load { read, at, dst, .. } => {
                let field = match read {
                    crate::eval::SymbolRead::Environment => "site",
                    _ => "at",
                };
                out.push_str(&format!(
                    "{index}: Load read={read:?} {field}={} dst={dst}\n",
                    render_slot(*at)
                ));
            }
            Op::TraceRead { read, src, .. } => {
                out.push_str(&format!("{index}: TraceRead read={read:?} src={src}\n"));
            }
            // The operator by its own spelling rather than by its `Debug`
            // name, because the spelling is what the `>O>` line this op's
            // echo prints carries, and a golden that read `Plus` could not
            // say whether the tag would. [`render_operator`] is where the two
            // concatenations, whose spellings are invisible, are named instead.
            // The `hint` field is rendered, unlike [`Op::Load`]'s `symbol`,
            // because it is an index this compiler hands out from the program
            // alone: a golden reading `hint=1` for the second arithmetic op is
            // what says the table is dense over these ops rather than over the
            // stream.
            Op::Arith {
                op,
                hint,
                lhs,
                rhs,
                dst,
            } => {
                out.push_str(&format!(
                    "{index}: Arith op={} hint={hint} lhs={lhs} rhs={rhs} dst={dst}\n",
                    render_operator(*op)
                ));
            }
            // No `hint` field to render, which is what a golden reading this
            // line beside an `Arith` one says: the two ops are the same shape
            // apart from the slot only arithmetic takes.
            Op::Binary {
                op,
                lhs,
                rhs,
                dst,
                text,
                onto,
            } => {
                out.push_str(&format!(
                    "{index}: Binary op={} lhs={lhs} rhs={rhs} dst={dst}{}{}\n",
                    render_operator(*op),
                    if *text { " text" } else { "" },
                    if *onto { " onto" } else { "" }
                ));
            }
            Op::TraceOperator { op, src } => {
                out.push_str(&format!(
                    "{index}: TraceOperator op={} src={src}\n",
                    render_operator(*op)
                ));
            }
            // The operator by its own spelling, for the reason
            // [`Op::Arith`]'s is: it is the tag the `>P>` line this op's echo
            // prints carries, and a golden reading `Minus` could not say
            // whether the tag would.
            Op::Prefix { op, src, dst } => {
                out.push_str(&format!(
                    "{index}: Prefix op={} src={src} dst={dst}\n",
                    op.spelling()
                ));
            }
            Op::TracePrefix { op, src } => {
                out.push_str(&format!(
                    "{index}: TracePrefix op={} src={src}\n",
                    op.spelling()
                ));
            }
            Op::Store {
                index: node,
                at,
                src,
                shared,
            } => {
                out.push_str(&format!(
                    "{index}: Store index={node} at={} src={src}{}\n",
                    render_slot(*at),
                    if *shared { " shared" } else { "" }
                ));
            }
            Op::Say { index: at, src } => {
                out.push_str(&format!(
                    "{index}: Say index={at} src={}\n",
                    render_register(*src)
                ));
            }
            // The keyword is rendered for [`Op::ConditionJump`]'s reason: it
            // decides which `Flow` the op answers, and a golden expectation
            // reading `RETURN` or `EXIT` is what makes that visible in the
            // stream rather than only in what a called label does.
            Op::Return {
                index: at,
                src,
                keyword,
            } => {
                out.push_str(&format!(
                    "{index}: Return index={at} src={} keyword={}\n",
                    render_register(*src),
                    render_return_keyword(*keyword)
                ));
            }
            Op::Queue {
                index: at,
                src,
                keyword,
            } => {
                out.push_str(&format!(
                    "{index}: Queue index={at} src={} keyword={}\n",
                    render_register(*src),
                    render_queue_keyword(*keyword)
                ));
            }
            // The `site` field is rendered, for the reason [`Op::Arith`]'s
            // `hint` is: it is an index this compiler hands out from the
            // program alone, so a golden reading `site=1` for the second call
            // op is what says the table is dense over these ops rather than
            // over the stream.
            Op::CallNamed {
                index: at,
                site,
                argc,
            } => {
                out.push_str(&format!(
                    "{index}: CallNamed index={at} site={site} argc={argc}\n"
                ));
            }
            Op::CallTarget { index: at, src } => {
                out.push_str(&format!("{index}: CallTarget index={at} src={src}\n"));
            }
            Op::CallDynamic {
                index: at,
                src,
                argc,
            } => {
                out.push_str(&format!(
                    "{index}: CallDynamic index={at} src={src} argc={argc}\n"
                ));
            }
            Op::Expose { index: at } => {
                out.push_str(&format!("{index}: Expose index={at}\n"));
            }
            Op::UseArg(step) => {
                out.push_str(&format!("{index}: UseArg {step:?}\n"));
            }
            Op::Exec { index: at } => {
                out.push_str(&format!("{index}: Exec index={at}\n"));
            }
            Op::Escape { index: at } => {
                out.push_str(&format!("{index}: Escape index={at}\n"));
            }
            Op::Exhausted { index: at } => {
                out.push_str(&format!("{index}: Exhausted index={at}\n"));
            }
            Op::EndWhen => {
                out.push_str(&format!("{index}: EndWhen\n"));
            }
            Op::EndBranch => {
                out.push_str(&format!("{index}: EndBranch\n"));
            }
            Op::EnterWhen { select, when } => {
                out.push_str(&format!("{index}: EnterWhen select={select} when={when}\n"));
            }
            Op::GuardEnter { guard } => {
                out.push_str(&format!("{index}: GuardEnter guard={guard}\n"));
            }
            Op::EnterOtherwise { select } => {
                out.push_str(&format!("{index}: EnterOtherwise select={select}\n"));
            }
            Op::Jump { target } => {
                out.push_str(&format!("{index}: Jump target={target}\n"));
            }
            Op::JumpUnless { reg, target } => {
                out.push_str(&format!("{index}: JumpUnless reg={reg} target={target}\n"));
            }
            Op::ConditionJump {
                index: at,
                reg,
                keyword,
                target,
            } => {
                out.push_str(&format!(
                    "{index}: ConditionJump index={at} reg={reg} keyword={} target={target}\n",
                    render_condition_keyword(*keyword)
                ));
            }
        }
    }
    out
}

/// What [`render`] heads each value region's lines with.
const REGION_HEADER: &str = "value node=";

/// [`render`], with each clause-opening op followed by the line number and
/// source text of the clause it opens.
pub(crate) fn render_annotated(
    chunk: &Chunk,
    body: &correxxt_parse::CodeBody,
    source: &correxxt_parse::ProgramSource,
) -> String {
    let mut out = String::new();
    // One rendered line per op, which is [`render`]'s own contract, so the two
    // sequences are walked together rather than the line being re-derived; a
    // value region's header line stands for no op.
    let rendered = render(chunk);
    let mut lines = rendered.lines();
    for op in chunk.ops.iter() {
        let Some(mut line) = lines.next() else {
            break;
        };
        if line.starts_with(REGION_HEADER) {
            out.push_str(line);
            out.push('\n');
            let Some(next) = lines.next() else {
                break;
            };
            line = next;
        }
        out.push_str(line);
        if let Op::Clause { index, .. }
        | Op::CallingClause { index, .. }
        | Op::LoopTest { index, .. } = op
        {
            out.push_str(&annotation(*index, body, source));
        }
        out.push('\n');
    }
    out
}

/// Each op of `chunk` as [`render`] writes it, without its index.
#[cfg(feature = "ir-view")]
pub(super) fn op_texts(chunk: &Chunk) -> Vec<String> {
    render(chunk)
        .lines()
        .filter(|line| !line.starts_with(REGION_HEADER))
        .map(|line| line.split_once(": ").map_or(line, |(_, op)| op).to_string())
        .collect()
}

/// What [`render_annotated`] appends for the instruction at `index`: its line
/// number in the program and the clause text `TRACE` would echo for it.
fn annotation(
    index: u32,
    body: &correxxt_parse::CodeBody,
    source: &correxxt_parse::ProgramSource,
) -> String {
    match annotated_source(index, body, source) {
        Some((line, text)) => format!("   ; {line}: {text}"),
        None => "   ; <index outside this body>".to_string(),
    }
}

/// The line in the program and the clause text of the instruction at `index`.
pub(super) fn annotated_source(
    index: u32,
    body: &correxxt_parse::CodeBody,
    source: &correxxt_parse::ProgramSource,
) -> Option<(usize, String)> {
    let instruction = body.instructions.get(usize::cast_from(index))?;
    let line = source.line_of(instruction.clause_span.start);
    let text = source
        .join_span(instruction.clause_span.clone())
        .map_or_else(
            || "<clause span outside the retained source>".to_string(),
            |bytes| String::from_utf8_lossy(&bytes).into_owned(),
        );
    Some((line, text))
}

/// A binary operator, as the spelling it is written with -- except for the two
/// concatenations, which are named.
fn render_operator(op: Operator) -> &'static str {
    match op {
        Operator::Abuttal => "abut",
        Operator::Blank => "blank",
        other => other.spelling(),
    }
}

/// An optional register operand: its index, or `-` for an op that has none.
fn render_register(register: Option<u16>) -> String {
    match register {
        Some(register) => register.to_string(),
        None => "-".to_string(),
    }
}

/// Which keyword an [`Op::ConditionJump`] validates for, as the keyword itself:
/// the tag decides which raiser answers a value that is not `0`/`1`, and a
/// golden expectation reading `IF` or `WHEN` is what makes that visible in the
/// stream rather than only in a program's stderr.
fn render_condition_keyword(keyword: ConditionKeyword) -> &'static str {
    match keyword {
        ConditionKeyword::If => "IF",
        ConditionKeyword::When => "WHEN",
        ConditionKeyword::ListItem => "LIST ITEM",
        ConditionKeyword::ListLast => "LIST LAST",
    }
}

/// Which keyword an [`Op::Return`] ends the activation for, as the keyword
/// itself: the tag decides whether a called label's clause resumes its caller
/// or ends the program.
fn render_return_keyword(keyword: ReturnKeyword) -> &'static str {
    match keyword {
        ReturnKeyword::Return => "RETURN",
        ReturnKeyword::Exit => "EXIT",
    }
}

/// Which end of the queue an [`Op::Queue`] writes to, as the keyword itself.
fn render_queue_keyword(keyword: QueueKeyword) -> &'static str {
    match keyword {
        QueueKeyword::Push => "PUSH",
        QueueKeyword::Queue => "QUEUE",
    }
}

/// An argument's register, or `omitted` for an omitted position.
fn render_arg(src: u16) -> String {
    if src == Op::ARG_OMITTED {
        "omitted".to_string()
    } else {
        src.to_string()
    }
}

/// A compiled read's or write's own slot, or `-` for one that resolves its
/// own.
fn render_slot(at: PlanSlot) -> String {
    match at.resolved() {
        Some(at) => at.to_string(),
        None => "-".to_string(),
    }
}

//! What a stepped program shows, and that it runs as it does alone.

use std::io::{BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use correxxt_cast::CastFrom;

use super::{
    Breakpoint, Command, clause_of, command, listing, op_texts, partners, plain_setting, targets,
};
use crate::{Invocation, Stepper, SwitchMode, run_program};

/// Takes what the stepper writes, for the test to read.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The first line once, and then the second without end.
struct Lines {
    first: Option<String>,
    then: String,
}

impl Read for Lines {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let line = self.first.take().unwrap_or_else(|| self.then.clone());
        buffer[..line.len()].copy_from_slice(line.as_bytes());
        Ok(line.len())
    }
}

/// The stops of `program`, a JSON object each, and what it wrote to standard output. `first` is the
/// first command, and `then` each one after it.
fn stepped(program: &str, first: &str, then: &str) -> (Vec<String>, String) {
    stepped_by(program, first, then, None)
}

/// [`stepped`], with activities that take turns as `mode` says.
fn stepped_by(
    program: &str,
    first: &str,
    then: &str,
    mode: Option<SwitchMode>,
) -> (Vec<String>, String) {
    let stops = Kept::default();
    let commands = Lines {
        first: Some(format!("{first}\n")),
        then: format!("{then}\n"),
    };
    let stepper = Stepper::new(Box::new(stops.clone()), Box::new(BufReader::new(commands)));
    let mut invocation = Invocation::none().with_stepper(stepper);
    if let Some(mode) = mode {
        invocation = invocation.with_switch_mode(mode);
    }
    let outcome = run_program("stepped.rex", program.as_bytes().to_vec(), invocation);
    let stops = String::from_utf8(stops.0.lock().unwrap().clone()).unwrap();
    let written = String::from_utf8(outcome.stdout).unwrap();
    assert_eq!(String::from_utf8_lossy(&outcome.stderr), "");
    (stops.lines().map(str::to_string).collect(), written)
}

/// The number after `"name":` at the top of a stop.
fn number(stop: &str, name: &str) -> usize {
    let (_, rest) = stop.split_once(&format!("\"{name}\":")).unwrap();
    rest.split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn places(stops: &[String]) -> Vec<usize> {
    stops.iter().map(|stop| number(stop, "at")).collect()
}

/// Every op of the main body of `program` that starts a construct or can branch: its place, its
/// name, the ops of the construct and where it can go.
fn branches(program: &str) -> String {
    let program = correxxt_parse::parse_program(program.as_bytes().to_vec()).unwrap();
    let body = &program.main;
    let plan = crate::plan::Plan::build(
        body,
        &program.symbols,
        Some(&program.source),
        crate::BodyKind::Plain,
    );
    let chunk = crate::ir::compile(body, &program.symbols, &plan, plain_setting()).unwrap();
    let mut out = String::new();
    for (at, op) in chunk.ops.iter().enumerate() {
        let at = u32::try_from(at).unwrap();
        let with = match clause_of(op, body, at) {
            Some((index, _)) => partners(&chunk, body, usize::cast_from(index)),
            None => Vec::new(),
        };
        let to = targets(&chunk, body, at, op);
        if !with.is_empty() || !to.is_empty() {
            let text = &op_texts(&chunk)[usize::cast_from(at)];
            let name = text.split(' ').next().unwrap();
            out.push_str(&format!("{at} {name} with {with:?} to {to:?}\n"));
        }
    }
    out
}

const PROGRAM: &str = "\
total = 0
do i = 1 to 2
  total = total + i * i
end
s.1 = 'x'
say 'Total:' total
call sub 3
if total > 1 then say 'big'
else say 'small'
interpret 'z = 4'
exit
sub: procedure
parse arg n
return n
";

/// Each op stops once, in the order they run in: a loop's body twice, the `ELSE` not at all, the
/// called routine between the call and the clause after it, and the `INTERPRET` string's own ops.
#[test]
fn every_op_that_runs_stops_once() {
    let (stops, written) = stepped(PROGRAM, "op", "op");
    let expected: Vec<usize> = (0..17)
        .chain(9..29)
        .chain(51..60)
        .chain(29..40)
        .chain(45..49)
        .chain(0..3)
        .chain(49..51)
        .collect();
    assert_eq!(places(&stops), expected);
    assert_eq!(written, "Total: 5\nbig\n");
}

/// An activity whose turn ends at a clause opens that clause again on its next turn. Each of its
/// ops stops once all the same.
#[test]
fn a_clause_that_ends_a_turn_stops_once() {
    let ops = "do i = 1 to 3\n  if i = 2 then iterate\n  a = i\nend\nj = 0\ndo while j < 2\n  j = j + 1\n\
               end\n";
    let program =
        format!("o = .k~new\nm = o~start('go')\n{ops}m~wait\n::class k\n::method go\n{ops}");
    let by_body = |mode| {
        let (stops, _) = stepped_by(&program, "op", "op", mode);
        let (main, method): (Vec<String>, Vec<String>) = stops
            .into_iter()
            .partition(|stop| stop.contains("\"key\":\"0\""));
        (places(&main), places(&method))
    };
    let alone = by_body(None);
    assert!(alone.0.len() > 40 && alone.1.len() > 30, "{alone:?}");
    assert_eq!(by_body(Some(SwitchMode::EveryOpportunity)), alone);
}

#[test]
fn a_clause_step_stops_at_clauses_and_over_stays_out_of_a_call() {
    let (stops, _) = stepped(PROGRAM, "clause", "clause");
    let clauses = [
        0, 3, 9, 16, 9, 16, 17, 20, 25, 51, 52, 54, 56, 29, 34, 35, 45, 0, 49,
    ];
    assert_eq!(places(&stops), clauses);
    let (stops, _) = stepped(PROGRAM, "clause", "over");
    let clauses = [0, 3, 9, 16, 9, 16, 17, 20, 25, 29, 34, 35, 45, 0, 49];
    assert_eq!(places(&stops), clauses);
}

/// Line 4 is the `END`, and line 13 is in the called routine.
#[test]
fn breakpoints_stop_a_program_that_runs_on() {
    let (stops, written) = stepped(PROGRAM, "go L4 L13 0:13 1:5 L77", "go L4 L13 0:13");
    assert_eq!(places(&stops), [13, 16, 13, 16, 54]);
    assert_eq!(number(&stops[4], "depth"), 2);
    assert_eq!(written, "Total: 5\nbig\n");
    let (stops, _) = stepped(PROGRAM, "go L4", "go");
    assert_eq!(places(&stops), [16]);
    let (stops, _) = stepped(PROGRAM, "over", "go");
    assert_eq!(places(&stops), [0]);
}

/// The product is in register 3 in front of the sum, and the sum's variable is not assigned yet.
#[test]
fn a_stop_shows_registers_and_variables() {
    let (stops, _) = stepped("a = 6\nb = a + a * 7\nexit", "go 0:8", "go");
    let [stop] = &stops[..] else {
        panic!("{stops:?}");
    };
    let shown = |text: &str| format!("{{\"text\":\"{text}\",\"more\":false,\"string\":true}}");
    let registers = format!(
        "\"registers\":[{},{},{}]",
        shown("6"),
        shown("42"),
        shown("7")
    );
    assert!(stop.contains(&registers), "{stop}");
    let variables = format!(
        "\"variables\":[{{\"name\":\"A\",\"value\":{}}}]",
        shown("6")
    );
    assert!(stop.contains(&variables), "{stop}");
}

/// Its `string` and `objectName` methods would write, and the second stop's body is known.
#[test]
fn a_stop_sends_an_object_nothing() {
    let program = "o = .k~new\nsay 'made'\nexit\n::class k\n::method string\nsay 'sent'\nreturn 's'\n\
                   ::method objectName\nsay 'sent'\nreturn 'n'\n";
    let (stops, written) = stepped(program, "go L2 L3", "go L2 L3");
    assert_eq!(written, "made\n");
    assert!(stops[0].contains("{\"text\":\"a K\",\"more\":false,\"string\":false}"));
    assert!(stops[0].contains("\"body\":") && !stops[1].contains("\"body\":"));
}

#[test]
fn a_program_runs_on_where_the_commands_end() {
    let stops = Kept::default();
    let stepper = Stepper::new(Box::new(stops.clone()), Box::new(&b"op\nop\n"[..]));
    let outcome = run_program(
        "stepped.rex",
        PROGRAM.as_bytes().to_vec(),
        Invocation::none().with_stepper(stepper),
    );
    assert_eq!(outcome.stdout, b"Total: 5\nbig\n");
    let stops = String::from_utf8(stops.0.lock().unwrap().clone()).unwrap();
    assert_eq!(stops.lines().count(), 2);
}

/// `ITERATE` goes to the `END`, `LEAVE` past it, and the end of a pass to the body or past the
/// loop.
#[test]
fn a_loop_and_an_if_know_their_clauses_and_branches() {
    assert_eq!(
        branches("do i = 1 to 2\n  if i = 1 then iterate\n  else leave\nend\nsay i"),
        "0 Clause with [0, 20] to []\n\
         5 LoopRun with [] to [21]\n\
         6 Clause with [6, 16] to []\n\
         10 ConditionJump with [] to [16]\n\
         13 Escape with [] to [20]\n\
         15 Jump with [] to [20]\n\
         16 Clause with [6, 16] to []\n\
         18 Escape with [] to [21]\n\
         20 LoopNext with [0, 20] to [6, 21]\n"
    );
}

const SELECT: &str = "select\n  when a then nop\n  when b then nop\n  otherwise nop\nend\nsay";

/// A false `WHEN` goes to the next one, and each branch but the last goes past the `END`.
#[test]
fn a_select_knows_its_clauses_and_branches() {
    assert_eq!(
        branches(SELECT),
        "0 Clause with [0, 1, 8, 16, 19] to []\n\
         1 Clause with [0, 1, 8, 16, 19] to []\n\
         3 ConditionJump with [] to [8]\n\
         7 EndWhen with [] to [21]\n\
         8 Clause with [0, 1, 8, 16, 19] to []\n\
         10 ConditionJump with [] to [15]\n\
         14 EndWhen with [] to [21]\n\
         16 Clause with [0, 1, 8, 16, 19] to []\n\
         19 Clause with [0, 1, 8, 16, 19] to []\n"
    );
}

/// The way through each branch, after the six ops that assign `a` and `b`: what the branches of the
/// listing say, and no op twice in a row.
#[test]
fn a_select_runs_the_way_its_branches_say() {
    let run = |assigned: &str| {
        let (stops, _) = stepped(&format!("{assigned}\n{SELECT}"), "op", "op");
        places(&stops)
            .into_iter()
            .skip(6)
            .map(|at| at - 6)
            .collect::<Vec<_>>()
    };
    assert_eq!(run("a = 1; b = 0"), [0, 1, 2, 3, 4, 5, 6, 7, 21, 22]);
    assert_eq!(
        run("a = 0; b = 1"),
        [0, 1, 2, 3, 8, 9, 10, 11, 12, 13, 14, 21, 22]
    );
    assert_eq!(
        run("a = 0; b = 0"),
        [0, 1, 2, 3, 8, 9, 10, 15, 16, 17, 18, 19, 20, 21, 22]
    );
}

#[test]
fn a_listing_names_each_body() {
    let listing_of = |program: &str| String::from_utf8(listing(program.into())).unwrap();
    let listing = listing(b"say 1\n::routine twice\nreturn 2 * arg(1)\n".to_vec());
    let listing = String::from_utf8(listing).unwrap();
    assert!(
        listing.starts_with("{\"bodies\":[{\"key\":\"0\",\"name\":\"main\",\"ops\":["),
        "{listing}"
    );
    assert!(
        listing.contains("{\"key\":\"22\",\"name\":\"::ROUTINE TWICE\",\"ops\":["),
        "{listing}"
    );
    assert!(
        listing.contains("\"line\":3,\"source\":\"return 2 * arg(1)\""),
        "{listing}"
    );
    let listing = listing_of("a.1 = 'x' b\n");
    for op in [
        "Const dst=0 konst=0\",\"names\":\"'x'\"",
        "dst=1\",\"names\":\"B\"",
        "src=0\",\"names\":\"A.1\"",
    ] {
        assert!(listing.contains(op), "{listing}");
    }
    let broken = String::from_utf8(super::listing(b"do".to_vec())).unwrap();
    assert!(broken.starts_with("{\"error\":"), "{broken}");
}

#[test]
fn a_command_names_breakpoints() {
    assert_eq!(
        command("over L12 0:4 interpret:1 x L y:z\n"),
        Command {
            word: "over".to_string(),
            breakpoints: vec![
                Breakpoint::Line(12),
                Breakpoint::Op("0".to_string(), 4),
                Breakpoint::Op("interpret".to_string(), 1),
            ],
        }
    );
}

//! Programs that pass a width of the compiled form: the cases in
//! `src/ir/width_cases/`, run with lowered widths, and the ones that reach a
//! real width.

use super::golden::render;
use super::{Chunk, Refused, Widths};

/// Parses `source` and compiles its main body under the setting every
/// activation starts at, with the widths in force on this thread.
fn compile_for_test(source: &[u8]) -> Result<Chunk, Refused> {
    let program = correxxt_parse::parse_program(source.to_vec()).expect("the program parses");
    let plan = crate::plan::Plan::build(
        &program.main,
        &program.symbols,
        Some(&program.source),
        crate::plan::BodyKind::Plain,
    );
    super::compile(
        &program.main,
        &program.symbols,
        &plan,
        crate::trace::ChunkTrace::of(crate::trace::TraceMode::NORMAL),
    )
}

/// The cases in `src/ir/width_cases/`: each `program` case runs its input with
/// the `Widths` fields its arguments name lowered (`send_sites=1`) and answers
/// the exit code, stdout and stderr as `rc>`, `out>` and `err>` lines, and
/// checks that no body was counted in `Outcome::chunks_refused`.
/// `REWRITE=1` re-records them.
#[test]
fn the_width_cases_run_as_recorded() {
    let mut cases = 0;
    datadriven::walk("src/ir/width_cases", |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(case.directive, "program", "the one directive");
            let mut widths = Widths::REAL;
            for (key, values) in &case.args {
                let [value] = values.as_slice() else {
                    panic!("{key}={values:?} is not one value");
                };
                let width = value
                    .parse()
                    .unwrap_or_else(|_| panic!("{key}={value} is not a width"));
                assert!(
                    widths.set(key, width),
                    "{key} is not an argument of program"
                );
            }
            let outcome = crate::run_program_with_widths(
                "/w/case.rex",
                case.input.clone().into_bytes(),
                widths,
            );
            // A body or clause past a width raises 5; only the operand check
            // counts as a refusal.
            assert_eq!(outcome.chunks_refused, 0, "a width refusal was counted");
            let mut rendered = format!("rc> {}\n", outcome.exit_code);
            for line in String::from_utf8_lossy(&outcome.stdout).lines() {
                rendered.push_str(&format!("out> {line}\n"));
            }
            for line in String::from_utf8_lossy(&outcome.stderr).lines() {
                rendered.push_str(&format!("err> {line}\n"));
            }
            rendered
        });
    });
    assert!(cases > 0, "src/ir/width_cases ran no case");
}

/// A routine with more call sites than a `u16` indexes runs: the calls past
/// the indices resolve their target at each call, and every call answers.
#[test]
fn a_routine_with_more_call_sites_than_u16_runs() {
    let mut source = b"call r\nsay result\nexit\n::routine r\nn = 0\n".to_vec();
    for _ in 0..=usize::from(u16::MAX) + 2 {
        source.extend_from_slice(b"n = n + f()\n");
    }
    source.extend_from_slice(b"return n\nf: return 1\n");
    let outcome = crate::run_program("/w/sites.rex", source, crate::Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        format!("{}\n", usize::from(u16::MAX) + 3),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, 0);
}

/// The call ops past the `u16` site indices each resolve their own target: a
/// call of `g` and a call of `h` after them run `g` and `h`, not the function
/// an earlier call past the indices ran.
#[test]
fn call_ops_past_the_u16_site_indices_run_their_own_functions() {
    let mut source = b"call r\nsay result\nexit\n::routine r\nn = 0\n".to_vec();
    for _ in 0..=usize::from(u16::MAX) {
        source.extend_from_slice(b"x = f()\n");
    }
    source.extend_from_slice(b"n = n + f()\nn = n + g()\nn = n + h()\nn = n + g()\n");
    source.extend_from_slice(b"return n\nf: return 1\ng: return 10\nh: return 100\n");
    let outcome = crate::run_program("/w/targets.rex", source, crate::Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "121\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, 0);
}

/// The call site indices are `u16`, so the last index handed out is one below
/// the uncached-call sentinel, and the call ops after it carry the sentinel:
/// the body compiles at any number of calls.
#[test]
fn call_ops_past_the_u16_site_indices_compile_uncached() {
    let compile = |sites: usize| {
        let program =
            correxxt_parse::parse_program(b"x = f()\n".repeat(sites)).expect("the program parses");
        let plan = crate::plan::Plan::build(
            &program.main,
            &program.symbols,
            Some(&program.source),
            crate::plan::BodyKind::Plain,
        );
        super::compile(
            &program.main,
            &program.symbols,
            &plan,
            crate::trace::ChunkTrace::of(crate::trace::TraceMode::NORMAL),
        )
    };
    let sites = |chunk: &super::Chunk| -> Vec<u16> {
        chunk
            .ops
            .iter()
            .filter_map(|op| match *op {
                super::Op::CallArgs { site, .. } => Some(site),
                _ => None,
            })
            .collect()
    };
    let widest = usize::from(u16::MAX);
    let chunk = compile(widest).expect("a body at the indices compiles");
    assert_eq!(sites(&chunk).last(), Some(&(u16::MAX - 1)));
    let chunk = compile(widest + 2).expect("a body past the indices compiles");
    let sites = sites(&chunk);
    assert_eq!(sites.len(), widest + 2);
    assert_eq!(sites[widest - 1], u16::MAX - 1);
    assert_eq!(
        sites[widest..],
        [super::UNCACHED_CALL, super::UNCACHED_CALL]
    );
}

/// A clause past the register width is compiled again as the raising region
/// alone, so nothing it took before it ran out stays in a body-wide table: the
/// body's tables are those of the clauses before it.
#[test]
fn a_refused_clause_leaves_no_entry_in_any_table() {
    // The refused clause interns a constant, takes an arithmetic hint, a send
    // site, a call site and a `.NAME` memo, and then runs out of registers.
    let before = b"zp = 'a' + 1; zq = zp~abs; zr = f(1)\n";
    let refused = b"zs = 'b' + 2 + zp~sign + g(3) + .true + (1 + (1 + (1 + (1 + 1))))\n";
    let narrow = Widths {
        registers: 4,
        ..Widths::REAL
    };
    let alone = narrow.lowered(|| compile_for_test(before)).expect("fits");
    let both = narrow
        .lowered(|| compile_for_test(&[&before[..], refused].concat()))
        .expect("fits");
    assert!(
        render(&both).contains("Exhausted index=3"),
        "{}",
        render(&both)
    );
    assert_eq!(both.table_lengths(), alone.table_lengths());
}

/// Refusals after the first are found by the attempt that meets the first:
/// clauses that refuse independently of each other, behind a nest of loops
/// that holds most of the registers and one header that refuses, cost one
/// attempt that marks them all and one that compiles the chunk.
#[test]
fn independent_refused_clauses_are_found_in_one_attempt() {
    let refused = 6;
    let mut source = b"do i = 1 to 1\ndo j = 1 to 1\ndo k = 1 to 1 + (1 + (1 + 1))\n".to_vec();
    for _ in 0..refused {
        source.extend_from_slice(b"x = 1 + (1 + (1 + 1))\nsay x\n");
    }
    source.extend_from_slice(b"end\nend\nend\n");
    let narrow = Widths {
        registers: 6,
        ..Widths::REAL
    };
    let attempts = super::compile::compile_attempts();
    let chunk = narrow.lowered(|| compile_for_test(&source)).expect("fits");
    let attempts = super::compile::compile_attempts() - attempts;
    let rendered = render(&chunk);
    // The refused header, its `END`, and each assignment; every `SAY` compiles.
    assert_eq!(
        rendered.matches("Exhausted").count(),
        refused + 2,
        "{rendered}"
    );
    assert_eq!(rendered.matches("Say").count(), refused, "{rendered}");
    assert!(attempts <= 2, "{attempts} attempts\n{rendered}");
}

/// The arguments of a message assignment are its positions and the assigned
/// value, counted in a `u16`: one position too many raises 5 at that clause,
/// which the body's own trap sees.
#[test]
fn a_message_assignment_past_the_argument_width_raises_5_at_its_clause() {
    let mut source = b"a = .o~new\nsignal on syntax\na~m(".to_vec();
    source.extend(b",".repeat(usize::from(u16::MAX) - 1));
    source.extend_from_slice(b"1) = 2\nexit\nsyntax: say rc sigl\n::class o\n::method \"M=\"\n");
    let outcome = crate::run_program("/w/args.rex", source, crate::Invocation::none());
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "5 3\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, 0);
}

/// A call holds its arguments' registers until it runs, so a nest of calls
/// each pending under an operator runs out of registers at the clause, which
/// raises 5 there, with no chunk refused.
#[test]
fn a_nest_of_pending_calls_past_the_registers_raises_5_at_the_clause() {
    let levels = 33_000; // two values pending per level: past u16 registers, under MAX_EXPR_DEPTH
    let source = format!(
        "signal on syntax; a = .o~new\nx = {}1{}\nsay x; exit\n\
         syntax: say rc condition('o')~code sigl; exit\n::class o\n::method m; return arg(1)\n",
        "1 + a~m(".repeat(levels),
        ")".repeat(levels)
    );
    let outcome = crate::run_program(
        "/w/regs.rex",
        source.into_bytes(),
        crate::Invocation::none(),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "5 5.0 2\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.chunks_refused, 0, "a width refusal was counted");
}

/// One more position than an op's `u16` argument count holds.
fn past_argc() -> usize {
    usize::from(u16::MAX) + 1
}

/// `positions` argument positions of which only the last is present: an
/// omitted position takes no register, so the count is the only width such
/// a list can pass.
fn omitted_then_one(positions: usize) -> String {
    format!("{}1", ",".repeat(positions - 1))
}

/// Runs `source` and answers its stdout, after checking it ended with exit
/// code 0 and counted no refused body.
fn stdout_of(source: String) -> String {
    let outcome = crate::run_program(
        "/w/wide.rex",
        source.into_bytes(),
        crate::Invocation::none(),
    );
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.chunks_refused, 0, "a width refusal was counted");
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// The main program `clause` on line 2 under a `SYNTAX` trap that prints the
/// code, the subcode and `SIGL`, then `after`, and `routines` behind it.
fn trapped(clause: &str, after: &str, routines: &str) -> String {
    format!(
        "signal on syntax\n{clause}\n{after}\nexit\n\
         syntax: say rc condition('o')~code sigl\nexit\n{routines}"
    )
}

/// A call in an expression wide by omitted positions raises 5 at its clause,
/// in an operand and as the whole of a `SAY`'s value.
#[test]
fn an_expression_call_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    assert_eq!(
        stdout_of(trapped(
            &format!("x = 1 + f({args})"),
            "say 'value' x",
            "f: return arg()\n"
        )),
        "5 5.0 2\n"
    );
    assert_eq!(
        stdout_of(trapped(
            &format!("say g({args})"),
            "",
            "g: return arg() arg(arg())\n"
        )),
        "5 5.0 2\n"
    );
}

/// A `CALL` instruction wide by omitted positions raises 5 at its clause,
/// with a named target and with a computed one.
#[test]
fn a_call_instruction_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    assert_eq!(
        stdout_of(trapped(
            &format!("call f {args}"),
            "say 'result' result",
            "f: return arg()\n"
        )),
        "5 5.0 2\n"
    );
    assert_eq!(
        stdout_of(trapped(
            &format!("nm = 'F'; call (nm) {args}"),
            "say 'result' result",
            "f: return arg()\n"
        )),
        "5 5.0 2\n"
    );
}

/// A message send wide by omitted positions raises 5 at its clause, as a
/// message instruction, as a `~~` message instruction and as an
/// assignment's value.
#[test]
fn a_send_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    let class = "::class o\n::method m\nsay 'm' arg()\nreturn arg()\n";
    assert_eq!(
        stdout_of(trapped(
            &format!("a = .o~new; a~m({args})"),
            "say 'result' result",
            class
        )),
        "5 5.0 2\n"
    );
    assert_eq!(
        stdout_of(trapped(
            &format!("a = .o~new; a~~m({args})"),
            "say 'result' result",
            class
        )),
        "5 5.0 2\n"
    );
    assert_eq!(
        stdout_of(trapped(
            &format!("a = .o~new; x = a~m({args})"),
            "say 'x' x",
            class
        )),
        "5 5.0 2\n"
    );
}

/// An array term wide by omitted items raises 5 at its clause.
#[test]
fn a_list_past_the_argument_count_raises_5() {
    let items = omitted_then_one(past_argc());
    assert_eq!(
        stdout_of(trapped(&format!("say ({items})~items"), "", "")),
        "5 5.0 2\n"
    );
}

/// A `WHEN CASE` value holding a call wide by omitted positions raises 5 at
/// the `WHEN`'s clause, before any branch is chosen.
#[test]
fn a_when_case_value_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    assert_eq!(
        stdout_of(trapped(
            &format!("select case 1\nwhen f({args}) then say 'match'\notherwise say 'other'\nend"),
            "",
            "f: return arg()\n"
        )),
        "5 5.0 3\n"
    );
}

/// A `GUARD ... WHEN` condition holding a call wide by omitted positions
/// raises 5 at the `GUARD`'s clause, where the method's own trap takes it.
#[test]
fn a_guard_when_call_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    let source = format!(
        "signal on syntax\nsay .g~new~m\nexit\nsyntax: say 'caller' rc\nexit\n\
         ::class g\n::method m\nexpose v\nsignal on syntax\nguard on when f(v{args})\nsay 'passed'\nreturn 1\n\
         syntax: say rc condition('o')~code sigl\nreturn 0\n\
         ::routine f\nreturn 1\n"
    );
    assert_eq!(stdout_of(source), "5 5.0 10\n0\n");
}

/// A `WHILE` or `UNTIL` condition holding a call wide by omitted positions
/// raises 5 at the `DO`'s clause, before the first pass, under any setting and
/// as a comma list, in a clause that can change the `TRACE` setting too.
#[test]
fn a_loop_condition_call_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    for condition in [
        format!("while f({args})"),
        format!("until f({args})"),
        format!("while 1, f({args})"),
        format!("until 1, f({args})"),
        format!("while trace('o') \\== 'x' & f({args})"),
    ] {
        for trace in ["", "trace r; "] {
            assert_eq!(
                stdout_of(trapped(
                    &format!("{trace}do {condition}; say 'pass'; end"),
                    "say 'after'",
                    "f: return 0\n"
                )),
                "5 5.0 2\n",
                "{trace}do {}",
                &condition[..condition.find('(').unwrap_or(condition.len())]
            );
        }
    }
}

/// A `PARSE` pattern operand or a part of a message-term target holding a
/// call wide by omitted positions raises 5 at the `PARSE`'s clause, whether
/// the compiled walk or the template engine would evaluate it and whatever
/// the `TRACE` setting; so does a `USE ARG` message-term target's part.
#[test]
fn a_parse_or_use_arg_operand_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    for clause in [
        format!("parse value 'a b' with x (f({args})) y"),
        format!("parse upper value 'a b' with x (f({args})) y"),
        format!("parse value 'a b' with x d[f({args})]"),
    ] {
        for trace in ["", "trace r; ", "trace i; "] {
            assert_eq!(
                stdout_of(trapped(
                    &format!("d = .directory~new; {trace}{clause}"),
                    "say 'after'",
                    "f: return ' '\n"
                )),
                "5 5.0 2\n",
                "{trace}{}",
                &clause[..clause.find('(').unwrap_or(clause.len())]
            );
        }
    }
    let source = format!(
        "signal on syntax\nd = .directory~new\ncall r 1\nexit\n\
         syntax: say rc condition('o')~code sigl\nexit\n\
         r: use arg d[f({args})]\nsay 'bound'\nreturn\nf: return 'k'\n"
    );
    assert_eq!(stdout_of(source), "5 5.0 7\n");
}

/// A redirection's expression past the argument count raises 5: one the
/// `ADDRESS` command carries itself at that clause, before the command is
/// issued, and a stored one at each command it applies to, where it is
/// compiled.
#[test]
fn an_address_redirection_past_the_argument_count_raises_5() {
    let args = omitted_then_one(past_argc());
    for trace in ["", "trace i; "] {
        assert_eq!(
            stdout_of(trapped(
                &format!("{trace}address system 'exit 0' with output using (f({args}))"),
                "say 'after'",
                "f: return .array~new\n"
            )),
            "5 5.0 2\n",
            "{trace}a command's own"
        );
        assert_eq!(
            stdout_of(trapped(
                &format!("{trace}address system with output using (f({args}))"),
                "'exit 0'",
                "f: return .array~new\n"
            )),
            "5 5.0 3\n",
            "{trace}a stored one"
        );
    }
}

/// A `RAISE` or `THROW` whose `ARRAY` holds more items than its registers
/// can be counted in raises 5 at its clause rather than the condition it
/// names.
#[test]
fn a_raise_array_past_the_argument_count_raises_5() {
    let items = omitted_then_one(past_argc() + 64);
    for keyword in ["raise", "throw"] {
        assert_eq!(
            stdout_of(trapped(
                &format!("{keyword} syntax 40.1 array({items})"),
                "",
                ""
            )),
            "5 5.0 2\n",
            "{keyword}"
        );
    }
}

/// A `FORWARD` whose `ARRAY` holds more items than its registers can be
/// counted in raises 5 at its clause, in the method, rather than forwarding.
#[test]
fn a_forward_array_past_the_argument_count_raises_5() {
    let items = omitted_then_one(past_argc() + 64);
    let source = format!(
        "signal on syntax\n.o~new~p\nexit\nsyntax: say 'caller' rc\nexit\n\
         ::class o\n::method p\nsignal on syntax\nforward message 'q' array({items})\n\
         syntax: say rc condition('o')~code sigl\nreturn\n\
         ::method q\nsay arg() arg(arg())\n"
    );
    assert_eq!(stdout_of(source), "5 5.0 9\n");
}

/// A `USE ARG` with a default and more targets than a `u16` slot names
/// raises 5 at its clause rather than binding.
#[test]
fn a_use_arg_past_the_argument_count_raises_5() {
    let targets = format!("a{}z = 'd'", ",".repeat(past_argc() - 1));
    let source = format!(
        "signal on syntax\ncall r\nexit\nsyntax: say 'caller' rc\nexit\n\
         ::routine r\nsignal on syntax\nuse arg {targets}\nsay z\nreturn\n\
         syntax: say rc condition('o')~code sigl\nreturn\n"
    );
    assert_eq!(stdout_of(source), "5 5.0 8\n");
}

/// A call of as many present arguments as the omitted-position shapes above
/// have positions passes the register width before its count is looked at,
/// and raises 5 through it.
#[test]
fn a_call_of_present_arguments_past_the_registers_raises_5() {
    let args = vec!["1"; past_argc()].join(",");
    assert_eq!(
        stdout_of(trapped(
            &format!("x = 1 + f({args})"),
            "say 'value' x",
            "f: return arg()\n"
        )),
        "5 5.0 2\n"
    );
}

/// The control for the omitted-position shapes: one position narrower
/// compiles to a call op that counts them all, with the same one register,
/// and runs.
#[test]
fn a_call_at_the_argument_count_runs() {
    let source = trapped(
        &format!("say g({})", omitted_then_one(past_argc() - 1)),
        "",
        "g: return arg() arg(arg())\n",
    );
    let chunk = compile_for_test(source.as_bytes()).expect("the body compiles");
    assert!(
        chunk.ops.iter().any(|op| matches!(
            op,
            super::Op::CallArgs { argc, .. } if usize::from(*argc) == past_argc() - 1
        )),
        "no call op counts every position"
    );
    assert_eq!(stdout_of(source), "65535 1\n");
}

/// An `IF` comma list of more items than a `u16` counts compiles and runs:
/// its condition jumps store no count.
#[test]
fn an_if_list_past_the_argument_count_runs() {
    let items = vec!["1"; past_argc()].join(",");
    let source = trapped(&format!("if {items} then say 'y'"), "", "");
    let chunk = compile_for_test(source.as_bytes()).expect("the body compiles");
    assert!(
        !chunk
            .ops
            .iter()
            .any(|op| matches!(op, super::Op::Exhausted { .. })),
        "the IF list raises 5"
    );
    assert_eq!(stdout_of(source), "y\n");
}

use super::run_program;
use correxxt_inventory::errors::expand;

/// A chain of `Stem` subclass instances, each the next one's default, is
/// converted and rendered in one walk, and a message it forwards walks it
/// once: 50000 links end well inside the thread's timeout, where a walk per
/// link would not.
#[test]
fn a_long_chain_of_stem_subclass_instances_is_walked_once() {
    // Forwarding recurses per link, and ThreadSanitizer's 65536-entry shadow stack has no end check.
    let links = if crate::test_process::thread_sanitizer() {
        5000
    } else {
        50000
    };
    let source = format!(
        "first = .stem~subclass('m')~new\nt = first\ndo {}\n  u = .stem~subclass('m')~new\n  t[] = u\n  t = u\nend\nt[] = 'leaf'\n\
         say length(first) first~string first\nsay (first || 'x') (first = 'leaf') first~length\n\
         trace r\nx = first\ntrace o\nsay 'end'\n",
        links - 1
    )
    .into_bytes();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = run_program("/w/l.rex", source, crate::Invocation::none());
        let _ = sender.send(outcome);
    });
    // Instrumentation gets a bounded wait without weakening the ordinary complexity guard.
    let timeout = if crate::test_process::thread_sanitizer() {
        180
    } else {
        20
    };
    let outcome = receiver
        .recv_timeout(std::time::Duration::from_secs(timeout))
        .unwrap_or_else(|_| panic!("the chain did not end"));
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "4 leaf leaf\nleafx 1 4\nend\n"
    );
    assert!(
        String::from_utf8_lossy(&outcome.stderr).contains(">>>   \"leaf\""),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// A `DEFAULTNAME` that renders its receiver inside an Array join recurses
/// until the control stack is full, and that condition is the join's: 11.1,
/// rc 245, as on the oracle (t87c-review-scratch/c1r/r4.rex).
#[test]
fn a_join_rendering_itself_through_defaultname_runs_out_of_stack() {
    let instrumented = crate::test_process::thread_sanitizer();
    let run_program = |path, source, invocation| {
        if instrumented {
            // Leave 1 MiB above the unchanged 32 MiB control-stack reserve.
            crate::run_program_on_stack(path, source, invocation, 33 * 1024 * 1024)
        } else {
            run_program(path, source, invocation)
        }
    };
    if instrumented {
        // Prove rendering and continued execution fit before testing recursive exhaustion.
        let preflight = run_program(
            "/w/r.rex",
            b"o = .rec~new\nsay .array~of(o)~makestring\nsay 'after'\nexit\n\
              ::class rec\n::method defaultname\n  return 'rendered'\n"
                .to_vec(),
            crate::Invocation::none(),
        );
        assert_eq!(preflight.exit_code, 0);
        assert_eq!(preflight.stdout, b"rendered\nafter\n");
        assert!(preflight.stderr.is_empty());
    }
    let outcome = run_program(
        "/w/r.rex",
        b"o = .rec~new\nsay .array~of(o)~makestring\nsay 'after'\nexit\n\
          ::class rec\n::method defaultname\n  return .array~of(self)~makestring\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 245);
    assert!(outcome.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&outcome.stderr).ends_with(&expand("Error 11.1:  ⟨11.1⟩\n")),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// An `INTERPRET` that interprets itself nests fragments until the control
/// stack is full, and raises 11.1 a SYNTAX trap catches, as on the oracle,
/// rather than overflowing the interpreter thread's stack (#1102). No
/// expression level guards the stack on this path: `Op::ExecWith` hands the
/// instruction its value from a register.
///
/// **A regression aborts this unit-test binary rather than failing this
/// test**: without the guard the nesting overflows the thread's real stack,
/// and every test after it in the binary goes unreported. Run it on its own
/// (`cargo test -p correxxt --lib tests::resources::an_interpret`) when
/// checking that it fails with the guard reverted. The same holds for
/// [`the_deepest_interpret_traces_its_value_before_running_out_of_stack`].
#[test]
fn an_interpret_that_interprets_itself_runs_out_of_stack() {
    // 1 MiB above the 32 MiB control-stack reserve, so the limit is reached
    // in a few levels.
    let outcome = crate::run_program_on_stack(
        "/w/r.rex",
        b"signal on syntax\nzs = 'interpret zs'\ninterpret zs\n\
          syntax: say condition('o')~code\n"
            .to_vec(),
        crate::Invocation::none(),
        33 * 1024 * 1024,
    );
    assert_eq!(
        outcome.stdout,
        b"11.1\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(outcome.exit_code, 0);
}

/// An `INTERPRET` within an `INTERPRET` keeps little on the stack while the
/// inner one runs: not what parsing and compiling a fragment needs, nor what
/// other instructions than `INTERPRET` do. 11,000 levels fit in the 32 MiB that
/// a 64 MiB stack leaves above the reserve, so at most 3,050 bytes a level.
#[test]
fn a_nested_interpret_keeps_little_on_the_stack() {
    // ThreadSanitizer's frames are larger, and its shadow stack has no end check.
    if crate::test_process::thread_sanitizer() {
        return;
    }
    let outcome = crate::run_program_on_stack(
        "/w/r.rex",
        b"n = 0\nz = 'n = n + 1; if n < 11000 then interpret z'\ninterpret z\nsay n\n".to_vec(),
        crate::Invocation::none(),
        64 * 1024 * 1024,
    );
    assert_eq!(
        outcome.stdout,
        b"11000\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// On a stack of the shipped size, `INTERPRET` within `INTERPRET` goes half as
/// deep again as the 32,480 levels that ooRexx reaches on its usual 8 MiB main
/// stack. That takes both the stack's size and the frames' as they are.
#[test]
fn an_interpret_nests_deeper_than_on_oorexx() {
    // ThreadSanitizer's frames are larger, and its shadow stack has no end check.
    if crate::test_process::thread_sanitizer() {
        return;
    }
    let outcome = run_program(
        "/w/r.rex",
        b"n = 0\nz = 'n = n + 1; if n < 50000 then interpret z'\ninterpret z\nsay n\n".to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        outcome.stdout,
        b"50000\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// Under `TRACE R` the deepest `INTERPRET` still traces its `>>>` value line
/// before 11.1 is raised, as on the oracle: the stack check comes after the
/// value is traced and before the fragment's level is entered.
#[test]
fn the_deepest_interpret_traces_its_value_before_running_out_of_stack() {
    let outcome = crate::run_program_on_stack(
        "/w/r.rex",
        b"trace r\nsignal on syntax\nzs = 'interpret zs'\ninterpret zs\n\
          syntax: trace o; say condition('o')~code\n"
            .to_vec(),
        crate::Invocation::none(),
        33 * 1024 * 1024,
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.stdout, b"11.1\n", "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    let trap = lines
        .iter()
        .position(|line| *line == "     5 *-* syntax:")
        .unwrap_or_else(|| panic!("the trap's label is not traced: {stderr}"));
    assert!(trap >= 2, "{stderr}");
    assert_eq!(
        lines[trap - 2..trap],
        ["     4 *-* interpret zs", "       >>>   \"interpret zs\""],
        "{stderr}"
    );
}

/// How many terms the flat-chain tests below join: enough that a pass
/// recursing once per node overflows [`CHAIN_STACK`].
const TERMS: usize = 200_000;

/// The interpreter thread the flat-chain tests run on: the smallest there
/// is, 1 MiB above the margin the interpreter keeps free below its deepest
/// point (`Interp::measure_stack`).
const CHAIN_STACK: usize = 33 * 1024 * 1024;

/// `source` run on an interpreter thread of [`CHAIN_STACK`] bytes.
///
/// **A regression aborts this unit-test binary rather than failing the test
/// that runs it**: a pass that recurses over the chain overflows the
/// thread's real stack. Run each chain test on its own
/// (`cargo test -p correxxt --lib tests::resources::a_long`) when checking
/// that it fails with the loop reverted.
fn on_small_stack(source: String) -> crate::Outcome {
    crate::run_program_on_stack(
        "/w/r.rex",
        source.into_bytes(),
        crate::Invocation::none(),
        CHAIN_STACK,
    )
}

#[test]
fn a_long_flat_chain_compiles_and_prints() {
    let source = format!("x = {}\nsay x\n", vec!["1"; TERMS].join(" + "));
    let outcome = on_small_stack(source);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        format!("{TERMS}\n"),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

#[test]
fn a_long_flat_chain_traces_every_term_under_trace_i() {
    let source = format!("trace i\nx = {}\nsay x\n", vec!["1"; TERMS].join(" + "));
    let outcome = on_small_stack(source);
    let err = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        format!("{TERMS}\n")
    );
    assert_eq!(
        err.lines().filter(|line| line.contains(">L>")).count(),
        TERMS
    );
    assert_eq!(
        err.lines().filter(|line| line.contains(">O>")).count(),
        TERMS - 1
    );
}

/// **A long flat chain goes through every pass on a small thread, the program image among them**:
/// the parser and the arena's validator, the image written and read back, the plan, the compiler
/// and the IR's renderer over the program read back, and then the driver and the trace in a run of
/// that program. The image read back writes the same image again, the rendering has one line for
/// each addition, and the run prints the sum and traces every term. Like the tests above, a pass
/// that recurses over the chain aborts this binary instead of failing the test.
#[test]
fn a_long_flat_chain_passes_through_every_pass_and_the_image_on_a_small_thread() {
    let text = format!("trace i\nx = {}\nsay x\n", vec!["1"; TERMS].join(" + ")).into_bytes();
    let (rendered, out, trace) = std::thread::Builder::new()
        .name("rexx-chain".to_string())
        .stack_size(CHAIN_STACK)
        .spawn(move || {
            let probe = 0u8;
            let base = (&raw const probe).addr();
            let parsed = correxxt_parse::parse_program(text.clone()).expect("the chain parses");
            let image = correxxt_parse::checked_program_image(&parsed)
                .expect("the chain's arena is consistent");
            drop(parsed);
            let read = correxxt_parse::program_from_image(&image, &text)
                .expect("the chain's image reads back");
            assert!(
                correxxt_parse::program_image(&read) == image,
                "the program read back writes another image"
            );
            let trace = crate::trace::ChunkTrace::of(
                crate::trace::mode_from_setting(b"I").expect("I is a trace setting"),
            );
            let mut rendered = String::new();
            for (body, _, kind) in crate::ir_bodies(&read) {
                let plan = crate::plan::Plan::build(body, &read.symbols, Some(&read.source), kind);
                let chunk = crate::ir::compile(body, &read.symbols, &plan, trace)
                    .unwrap_or_else(|_| panic!("the chain's body compiles"));
                rendered.push_str(&crate::ir::render_annotated(&chunk, body, &read.source));
            }
            let mut interp = crate::Interp::new();
            interp.measure_stack(base, CHAIN_STACK);
            let ran = interp.run(read);
            assert!(
                ran.is_ok(),
                "the chain fails: {}",
                String::from_utf8_lossy(&interp.trace)
            );
            (
                rendered,
                std::mem::take(&mut interp.out),
                std::mem::take(&mut interp.trace),
            )
        })
        .expect("the chain's thread starts")
        .join()
        .expect("the chain's thread ends without a panic");
    assert_eq!(String::from_utf8_lossy(&out), format!("{TERMS}\n"));
    let trace = String::from_utf8_lossy(&trace);
    assert_eq!(
        trace.lines().filter(|line| line.contains(">L>")).count(),
        TERMS
    );
    assert_eq!(
        trace.lines().filter(|line| line.contains(">O>")).count(),
        TERMS - 1
    );
    assert_eq!(
        rendered
            .lines()
            .filter(|line| line.contains(": Arith op=+ "))
            .count(),
        TERMS - 1
    );
}

/// A `GUARD WHEN` condition that only reads and compares compiles to the
/// side table of conditions, by the same loop as a clause's slot.
#[test]
fn a_long_flat_chain_guards_a_method() {
    let source = format!(
        "say .g~new~m\n::class g\n::method init\n  expose n\n  n = 1\n\
         ::method m\n  expose n\n  guard on when {} > 0\n  return 'passed'\n",
        vec!["n"; TERMS].join(" + ")
    );
    let outcome = on_small_stack(source);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "passed\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

#[test]
fn a_long_chain_whose_leftmost_term_is_a_call_prints() {
    let source = format!("x = abs(1) + {}\nsay x\n", vec!["1"; TERMS - 1].join(" + "));
    let outcome = on_small_stack(source);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        format!("{TERMS}\n"),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

#[test]
fn a_long_prefix_chain_compiles_and_prints() {
    const {
        assert!(
            TERMS.is_multiple_of(2),
            "an even count of minus signs negates nothing"
        )
    };
    let source = format!("x = {}1\nsay x\n", "- ".repeat(TERMS));
    let outcome = on_small_stack(source);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "1\n",
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

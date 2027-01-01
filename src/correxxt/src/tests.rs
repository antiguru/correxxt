use super::{Interp, ProgramId, form_name, run_program};
use crate::loaded::LoadedProgram;
use correxxt_inventory::errors::expand;
use correxxt_parse::parse_program;
use correxxt_parse::{DirectiveKind, InstructionKind};
use std::rc::Rc;

mod resources;

/// Interpreter construction preserves the host's environment bytes, including
/// a value that cannot be represented as UTF-8 and a present empty value.
/// Both fixtures are supplied only to a child test process.
#[cfg(unix)]
#[test]
fn environment_snapshot_preserves_owned_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::process::{Command, Stdio};

    const NAME: &str = "tests::environment_snapshot_preserves_owned_bytes";
    const CHILD: &str = "CORREXXT_TEST_RAW_ENV_CHILD";
    const RAW: &str = "CORREXXT_TEST_RAW_ENV_VALUE";
    const EMPTY: &str = "CORREXXT_TEST_EMPTY_ENV_VALUE";
    if std::env::var(CHILD).as_deref() != Ok(NAME) {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", NAME, "--test-threads=1"])
            .env(CHILD, NAME)
            .env(RAW, OsStr::from_bytes(b"\xff"))
            .env(EMPTY, "")
            .stdin(Stdio::null())
            .output()
            .expect("the case's own process");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("1 passed"), "{stdout}");
        return;
    }

    // Check the fixture itself before looking at the interpreter's snapshot.
    assert_eq!(std::env::var_os(RAW).unwrap().as_encoded_bytes(), b"\xff");
    assert_eq!(std::env::var_os(EMPTY).unwrap().as_encoded_bytes(), b"");
    let mut first = Interp::new();
    assert_eq!(first.env_get(RAW.as_bytes()), Some(&b"\xff"[..]));
    assert_eq!(first.env_get(EMPTY.as_bytes()), Some(&b""[..]));
    first.env_set(RAW.as_bytes(), Some(b"changed".to_vec()));
    first.env_set(EMPTY.as_bytes(), None);
    assert_eq!(first.env_get(RAW.as_bytes()), Some(&b"changed"[..]));
    assert_eq!(first.env_get(EMPTY.as_bytes()), None);
    // Interpreter-local changes must not change the host's environment.
    assert_eq!(std::env::var_os(RAW).unwrap().as_encoded_bytes(), b"\xff");
    assert_eq!(std::env::var_os(EMPTY).unwrap().as_encoded_bytes(), b"");
    let second = Interp::new();
    assert_eq!(second.env_get(RAW.as_bytes()), Some(&b"\xff"[..]));
    assert_eq!(second.env_get(EMPTY.as_bytes()), Some(&b""[..]));
}

/// An empty clause span is what tells a directive this crate synthesised
/// from one a program wrote, and three walks skip on it --
/// [`Interp::install_directives`], `class_members` and
/// `environment.rs`'s `package_table_entries`.
#[test]
fn no_written_directive_has_an_empty_clause_span() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut directives = 0usize;
    let mut directories = vec![corpus];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).expect("a readable corpus directory") {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                directories.push(path);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("rex") {
                continue;
            }
            let bytes = std::fs::read(&path).expect("a readable corpus program");
            let Ok(program) = parse_program(bytes) else {
                continue;
            };
            for directive in &program.directives {
                assert!(
                    !directive.clause_span.is_empty(),
                    "{} has a written directive whose clause span is empty, so the three \
                     walks that skip on an empty span would stop installing it",
                    path.display()
                );
                directives += 1;
            }
        }
    }
    assert!(
        directives > 100,
        "the walk found {directives} directives, which is too few for the corpus to have \
         been read at all"
    );
}

/// The path these tests report programs under.
const TEST_PATH: &str = "/nonexistent/lib-test-program.rex";

/// A program with a body per directive kind that carries one, which is what
/// [`super::render_ir`] walks.
const EVERY_BODY: &[u8] = b"\
say 1
::class k
::method m
  return 1
::attribute a get
  return 3
::routine r
  return 2
";

/// [`super::render_ir`] renders every body a program has, each under its
/// own heading -- not the main body alone.
#[test]
fn the_ir_render_covers_every_body_and_only_the_ones_that_exist() {
    let rendered = super::render_ir(EVERY_BODY.to_vec(), b"n").expect("the program parses");
    let headings: Vec<&str> = rendered
        .lines()
        .filter(|line| line.starts_with("==="))
        .collect();
    assert_eq!(
        headings,
        vec![
            "=== main ===",
            "=== ::METHOD ===",
            "=== ::ATTRIBUTE ===",
            "=== ::ROUTINE ==="
        ],
        "the render walked the wrong set of bodies\n{rendered}"
    );
    // Each body's own ops are there, not just its heading: the three
    // directive bodies each return a literal, so each owes a load and a
    // `Return`, and the main body owes a `Say`.
    assert_eq!(rendered.matches("Return").count(), 3, "{rendered}");
    assert_eq!(rendered.matches("Say").count(), 1, "{rendered}");
}

/// **The `TRACE` setting is an input to compilation, not a display
/// option**, and the render shows the difference.
#[test]
fn the_ir_render_compiles_under_the_setting_it_is_given() {
    let untraced = super::render_ir(EVERY_BODY.to_vec(), b"n").expect("the program parses");
    let traced = super::render_ir(EVERY_BODY.to_vec(), b"r").expect("the program parses");
    assert!(
        !untraced.contains("TraceClause"),
        "a chunk compiled under N carries a clause echo op\n{untraced}"
    );
    assert!(
        traced.contains("TraceClause"),
        "a chunk compiled under R carries no clause echo op\n{traced}"
    );
}

/// **A clause-opening op carries the source clause it stands for, and an
/// op inside a region does not.**
#[test]
fn the_ir_render_names_the_clause_a_region_opens_and_not_its_inner_ops() {
    // `DROP` delegates and `SAY` has compiled operands, so this program
    // has a region of each shape: one holding a single `Exec`, one holding
    // the ops that compute the value.
    let rendered = super::render_ir(b"drop zn\nsay 'x'\n".to_vec(), b"n").expect("parses");
    let lines: Vec<&str> = rendered.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("0: Clause") && line.ends_with("; 1: drop zn")),
        "the Clause op does not name the clause it opens\n{rendered}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("2: Clause") && line.ends_with("; 2: say 'x'")),
        "the second Clause op does not name the clause it opens\n{rendered}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("1: Exec") && !line.contains(';')),
        "the Exec op inside a region repeats its region's clause\n{rendered}"
    );
    assert!(
        lines
            .iter()
            .filter(|line| line.starts_with("3: ") || line.starts_with("4: "))
            .all(|line| !line.contains(';')),
        "an op inside a region repeats its region's clause\n{rendered}"
    );
}

/// A setting that is not a `TRACE` setting is reported, rather than
/// silently compiling under some other one.
#[test]
fn the_ir_render_refuses_a_setting_that_is_not_one() {
    let refused = super::render_ir(EVERY_BODY.to_vec(), b"zz");
    assert!(
        refused.is_err_and(|report| report.contains("not a TRACE setting")),
        "an unusable TRACE setting was accepted"
    );
}

/// The form name of the expression `say <source>` evaluates.
fn say_form_name(source: &str) -> String {
    let program = parse_program(format!("say {source}\n").into_bytes())
        .expect("a say of an expression parses");
    let [instruction] = &program.main.instructions[..] else {
        panic!("one clause expected");
    };
    let InstructionKind::Say {
        expression: Some(expression),
    } = &instruction.kind
    else {
        panic!("a SAY with an expression expected");
    };
    form_name(program.main.exprs.node(*expression).kind())
}

fn sum(terms: usize) -> String {
    vec!["1"; terms + 1].join("+")
}

/// `Loud::expression`'s size contract, tested on the two arms that can
/// break it.
#[test]
fn the_two_formatting_arms_do_not_grow_with_the_subtree() {
    let deep = say_form_name(&sum(200));
    assert_eq!(deep, say_form_name(&sum(1)));
    assert_eq!(deep, "the operator `+`");

    let deep = say_form_name(&format!("-({})", sum(200)));
    assert_eq!(deep, say_form_name("-(1)"));
    assert_eq!(deep, "the prefix operator `-`");
}

// ---- the fragment's lifetime (I7) ----

/// Step 4's test, and the one property `INTERPRET` has that no other
/// instruction does: a name bound inside fragment text outlives the
/// fragment, so a *later, separate* fragment reads it back.
#[test]
fn interpret_binds_a_name_the_enclosing_body_never_mentions() {
    let outcome = run_program(
        TEST_PATH,
        b"interpret \"zork = 42\"\ninterpret \"say zork\"\n".to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(outcome.stdout, b"42\n");
}

/// A nested `INTERPRET` sees the enclosing frame's variables.
/// ```text
/// zzz = 'from the enclosing frame'
/// interpret "say zzz"
/// interpret "zork = 42"
/// interpret "say zork"
/// zzz = zzz || '!'
/// interpret "say zzz"
/// ```
/// ```text
/// from the enclosing frame
/// 42
/// from the enclosing frame!
/// ```
#[test]
fn a_fragment_shares_the_enclosing_frames_variable_pool() {
    let program = b"zzz = 'from the enclosing frame'\n\
                    interpret \"say zzz\"\n\
                    interpret \"zork = 42\"\n\
                    interpret \"say zork\"\n\
                    zzz = zzz || '!'\n\
                    interpret \"say zzz\"\n";
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(
        outcome.stdout,
        b"from the enclosing frame\n42\nfrom the enclosing frame!\n"
    );
}

/// `EXIT` inside a fragment ends the *program*, not the fragment, so control
/// leaves the nested loop and the enclosing one together and both `Rc` locals
/// drop in order.
/// ```text
/// say 'before'
/// interpret "say 'inside'"
/// interpret "exit"
/// say 'after'
/// ```
#[test]
fn an_exit_inside_a_fragment_ends_the_program() {
    let program = b"say 'before'\n\
                    interpret \"say 'inside'\"\n\
                    interpret \"exit\"\n\
                    say 'after'\n";
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(outcome.stdout, b"before\ninside\n");
}

/// A condition raised inside an `INTERPRET` fragment reports
/// **both** clauses, and this is the whole report, byte for byte, at the
/// one level `run_program` can see it.
/// ```text
///      3 *-*       say 2 & 1;
///      3 *-*     interpret "do jj = 1 to 1; say 2 & 1; end"
/// Error 34 running <path> line 3:  <text of 34>
/// Error 34.901:  <text of 34.901, naming 2>
/// ```
#[test]
fn a_raise_inside_a_fragment_reports_both_clauses() {
    let program = b"do kk = 1 to 1\n\
                    do mm = 1 to 1\n\
                    interpret \"do jj = 1 to 1; say 2 & 1; end\"\n\
                    end\n\
                    end\n";
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 222);
    assert_eq!(outcome.stdout, b"");
    assert_eq!(
        String::from_utf8(outcome.stderr).unwrap(),
        expand(&format!(
            concat!(
                "     3 *-*       say 2 & 1;\n",
                "     3 *-*     interpret \"do jj = 1 to 1; say 2 & 1; end\"\n",
                "Error 34 running {path} line 3:  ⟨34⟩\n",
                "Error 34.901:  ⟨34.901¦2⟩\n",
            ),
            path = TEST_PATH
        ))
    );
}

/// Review round 1, F1 and its neighbours: the activation base survives
/// every construct inside the fragment that writes an indent of its own.
#[test]
fn a_fragments_activation_base_survives_every_indent_writer_inside_it() {
    // (program, expected stderr with `{path}` for the program's path)
    let rows: &[(&str, &str)] = &[
        (
            "do z = 1 to 1\n\
             interpret \"select; when 1 = 0 then nop; otherwise nop; end; say 1/0\"\n\
             end\n",
            concat!(
                "     2 *-*   say 1/0\n",
                "     2 *-*   interpret \"select; when 1 = 0 then nop; otherwise nop; \
                 end; say 1/0\"\n",
                "Error 42 running {path} line 2:  ⟨42⟩\n",
                "Error 42.3:  ⟨42.3⟩\n",
            ),
        ),
        (
            "do z = 1 to 1\n\
             interpret \"do jj = 1 to 1; leave zz; end\"\n\
             end\n",
            concat!(
                "     2 *-*     leave zz;\n",
                "     2 *-*   interpret \"do jj = 1 to 1; leave zz; end\"\n",
                "Error 28 running {path} line 2:  ⟨28⟩\n",
                "Error 28.3:  ⟨28.3¦ZZ⟩\n",
            ),
        ),
    ];
    for (index, (program, expected)) in rows.iter().enumerate() {
        let outcome = run_program(
            TEST_PATH,
            program.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        assert_eq!(
            String::from_utf8(outcome.stderr).unwrap(),
            expand(&expected.replace("{path}", TEST_PATH)),
            "row {index}"
        );
    }
}

/// Review round 1, F2: the `WHEN` scan's own echo carries the offsets too.
#[test]
fn a_when_scan_inside_a_fragment_echoes_at_the_fragments_own_indent() {
    let program = "trace r\n\
                   do\n\
                   interpret \"select; when 1 = 1 then nop; end; nop\"\n\
                   end\n";
    let outcome = run_program(
        TEST_PATH,
        program.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.stdout, b"");
    assert_eq!(
        String::from_utf8(outcome.stderr).unwrap(),
        concat!(
            "     2 *-* do\n",
            "     3 *-*   interpret \"select; when 1 = 1 then nop; end; nop\"\n",
            "       >>>     \"select; when 1 = 1 then nop; end; nop\"\n",
            "     3 *-*   select;\n",
            "     3 *-*     when 1 = 1 \n",
            "       >>>       \"1\"\n",
            "     3 *-*       then\n",
            "     3 *-*         nop;\n",
            "     3 *-*   nop\n",
            "     4 *-* end\n",
        )
    );
}

/// A fragment that does not parse raises the oracle's own condition
/// instead of failing loudly.
#[test]
fn a_fragment_that_does_not_parse_raises_the_oracles_condition() {
    let outcome = run_program(
        TEST_PATH,
        b"say 1\ninterpret \"do forever then\"\n".to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 229);
    assert_eq!(outcome.stdout, b"1\n");
    assert_eq!(
        String::from_utf8(outcome.stderr).unwrap(),
        expand(&format!(
            concat!(
                "     2 *-* do forever then\n",
                "     2 *-* interpret \"do forever then\"\n",
                "Error 27 running {path} line 2:  ⟨27⟩\n",
                "Error 27.901:  ⟨27.901¦THEN⟩\n",
            ),
            path = TEST_PATH
        ))
    );

    let outcome = run_program(
        TEST_PATH,
        b"say 1\ninterpret \"if\"\n".to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 221);
}

/// A line typed at a pause that fails, at run time or in its parse, leaves no
/// traceback level behind for the next condition.
#[test]
fn a_failing_pause_line_leaves_no_traceback_level() {
    let program = concat!(
        "signal on syntax\n",
        "call r\n",
        "y = 1/0\n",
        "exit\n",
        "syntax: say condition('O')~traceback~items\n",
        "  exit\n",
        "r: trace ?r\n",
        "  x = 1\n",
        "  return\n",
    );
    let input = crate::ProgramInput::Bytes(b"zz = 1/0\nsay (\n\n\n".to_vec());
    let outcome = run_program(
        TEST_PATH,
        program.as_bytes().to_vec(),
        crate::Invocation::none().with_input(input),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    for reached in ["42.3:", "35.1:"] {
        assert!(
            stderr.contains(&format!("{} {reached}", expand("⟨101.4⟩"))),
            "the pause did not report {reached}: {stderr}"
        );
    }
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "1\n");
}

/// An internal call inherits its caller's debug state, so the prompt the
/// caller printed is not printed again at the callee's first pause.
#[test]
fn an_internal_call_does_not_prompt_again() {
    let program = "trace ?a\nsay 'a'\ncall s\nexit\ns: nop\n  return\n";
    let input = crate::ProgramInput::Bytes(b"\n\n\n\n\n\n".to_vec());
    let outcome = run_program(
        TEST_PATH,
        program.as_bytes().to_vec(),
        crate::Invocation::none().with_input(input),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert!(
        stderr.contains("*-*   nop"),
        "the callee's clause was not traced: {stderr}"
    );
    assert_eq!(stderr.matches(&expand("⟨101.5⟩")).count(), 1, "{stderr}");
}

/// `=` at the pause after a `LEAVE` runs the `LEAVE` again outside the loop
/// it left, which raises 28.1 as the oracle does (rc 228). The echo of the run
/// `=` asked for and the error report's echo of the clause are both at the
/// indent outside the loop (`r[env.debugging.input.leave]`).
#[test]
fn reexecuting_a_leave_raises_outside_its_loop() {
    let program = "trace ?a\ndo i = 1 to 3\n  leave\nend\nsay 'after' i\n";
    let input = crate::ProgramInput::Bytes(b"\n=\n\n\n\n".to_vec());
    let outcome = run_program(
        TEST_PATH,
        program.as_bytes().to_vec(),
        crate::Invocation::none().with_input(input),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    // Its first echo is at the clause's own indent, the echo of the run `=`
    // asked for and the error report's at the indent outside the loop.
    assert_eq!(stderr.matches("*-*   leave").count(), 1, "{stderr}");
    assert_eq!(stderr.matches(" *-* leave\n").count(), 2, "{stderr}");
    assert!(stderr.contains("Error 28.1:"), "{stderr}");
    assert_eq!(outcome.exit_code, 228, "{stderr}");
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "");
}

/// A failing command that only `TRACE ?E` traces prints the debug banner
/// ahead of its clause, as any first traced clause does.
#[test]
fn a_command_traced_for_its_error_prints_the_debug_banner() {
    let program = "trace ?e\n'false'\nsay 'a'\n";
    let input = crate::ProgramInput::Bytes(b"\n\n".to_vec());
    let outcome = run_program(
        TEST_PATH,
        program.as_bytes().to_vec(),
        crate::Invocation::none().with_input(input),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    let banner = stderr.find("       +++ \"").expect("no debug banner");
    let clause = stderr
        .find("*-* 'false'")
        .expect("the command was not traced");
    assert!(banner < clause, "{stderr}");
}

/// The reported span comes from the call chain that reached the deepest
/// level, so a shallower call made later, from another point of the Rust
/// stack, cannot change it. Each level's call is in the `makeString` method
/// of a `PARSE` source, which the walk asks for its string value, so the
/// method runs nested on the Rust stack and the chain spans some.
#[test]
fn the_stack_span_comes_from_the_deepest_call_chain() {
    let routine = "exit\n::routine f\nif arg(1) = 0 then return 0\n\
                   parse value .m~new(arg(1)) with a b\nreturn 1\n\
                   ::class m\n::method init\nexpose n\nuse arg n\n\
                   ::method makeString\nexpose n\nreturn f(n - 1)\n";
    let alone = format!("say f(20)\n{routine}");
    let then_a_fragment = format!("say f(20)\ninterpret \"say length('b')\"\n{routine}");

    let alone = run_program(TEST_PATH, alone.into_bytes(), crate::Invocation::none());
    let then_a_fragment = run_program(
        TEST_PATH,
        then_a_fragment.into_bytes(),
        crate::Invocation::none(),
    );

    assert_eq!(alone.exit_code, 0, "stderr: {:?}", alone.stderr);
    assert_eq!(
        then_a_fragment.exit_code, 0,
        "stderr: {:?}",
        then_a_fragment.stderr
    );
    assert!(
        alone.stack.max_depth > 20 && alone.stack.bytes > 0,
        "the recursion did not count its call levels: {:?}",
        alone.stack
    );
    assert_eq!(
        alone.stack.max_depth, then_a_fragment.stack.max_depth,
        "the fragment's call is shallow, so it must not move the maximum"
    );
    assert_eq!(
        alone.stack.bytes, then_a_fragment.stack.bytes,
        "the span must come from the chain that reached the maximum, not from the last \
         call level to start"
    );
}

// ---- R9: ::CLASS/::METHOD/::ATTRIBUTE create and record in
// `Interp::classes`. No corpus program can see this yet -- reading a
// class object back needs a message send, so this is witnessed here,
// against the registry `install_directives` leaves behind. ----

/// Parses `text` and installs its directives against a fresh `Interp`,
/// under `ProgramId::nth(0)`, handing both back so a test can read the
/// registry state left behind.
fn installed(text: &[u8]) -> (Box<Interp>, Rc<LoadedProgram>) {
    let program = Rc::new(LoadedProgram::from(
        parse_program(text.to_vec()).expect("test program parses"),
    ));
    let mut interp = Interp::new();
    let id = interp.programs.insert(Rc::clone(&program));
    assert_eq!(id, ProgramId::nth(0));
    interp
        .install_directives(id, &program)
        .expect("test program installs without a raised condition");
    (interp, program)
}

/// The class `::CLASS name` installed, read out of the package's own
/// table.
fn installed_class(interp: &Interp, name: &str) -> correxxt_core::ObjRef {
    interp
        .program_data(ProgramId::nth(0))
        .expect("the program has a package")
        .classes[name.as_bytes()]
}

/// Had `::CLASS` not created anything, the package's own table would hold
/// nothing and the index below would panic.
#[test]
fn a_bare_class_directive_creates_a_class_object() {
    let (interp, _program) = installed(b"say 'main ran'\n::class Foo\n");
    let id = installed_class(&interp, "FOO");
    assert!(interp.heap.is_class(id), "a class identity, not a value");
}

/// **An installed class is not an environment entry**, which is the whole
/// of why `install_class` does not register the name.
#[test]
fn an_installed_class_does_not_displace_the_environments_own_entry() {
    let (mut interp, _program) = installed(b"say 'main ran'\n::class array\n");
    let installed = installed_class(&interp, "ARRAY");
    let native = interp.classes().lookup("Array").expect("Array is native");
    assert_ne!(installed, native);
    // Upcased, because the directive names the class with a symbol and
    // the scanner interns a symbol upcased -- which is why the oracle
    // prints `The ARRAY class` for it and `The Array class` for the
    // environment's own.
    assert_eq!(interp.classes().id_string(installed), b"ARRAY");
    assert_eq!(interp.classes().id_string(native), b"Array");
}

/// A bare `::CLASS` is `subclass Object`, `metaclass Class`, which is what
/// the oracle's `subclass` defaults give it. Had `install_class` left the
/// superclass out, or named some other class, this would catch it.
#[test]
fn a_bare_class_directive_subclasses_object() {
    let (mut interp, _program) = installed(b"say 'main ran'\n::class Foo\n");
    let id = installed_class(&interp, "FOO");
    let object = interp.classes().lookup("Object").unwrap();
    let class = interp.classes().lookup("Class").unwrap();
    assert_eq!(interp.classes().superclass(id), Some(object));
    assert_eq!(interp.classes().metaclass(id), class);
}

/// **`~metaClass` and `~class` are two different fields of a class
/// object, and they part iff the superclass is a metaclass and is not the
/// named-or-inherited metaclass.**
/// ```text
/// ::class S  MIXINCLASS Class         ~metaClass Class  ~class Class   same   stated, cannot fail
/// ::class M1 MIXINCLASS Class         ~metaClass Class  ~class Class   same
/// ::class T  SUBCLASS S METACLASS M1  ~metaClass S      ~class M1      part   asserted
/// ::class T2 SUBCLASS S               ~metaClass S      ~class Class   part   asserted
/// ::class K  METACLASS M1             ~metaClass M1     ~class M1      same   asserted
/// ::class P                           ~metaClass Class  ~class Class   same   asserted
/// ```
#[test]
fn a_class_objects_metaclass_and_its_class_are_separate_fields() {
    let (mut interp, _program) = installed(
        b"say 'main ran'\n\
          ::class M1 mixinclass class\n\
          ::class S mixinclass class\n\
          ::class T subclass S metaclass M1\n\
          ::class T2 subclass S\n\
          ::class K metaclass M1\n\
          ::class P\n",
    );
    let class = interp.classes().lookup("Class").unwrap();
    let m1 = installed_class(&interp, "M1");
    let s = installed_class(&interp, "S");
    let t = installed_class(&interp, "T");
    let t2 = installed_class(&interp, "T2");
    let k = installed_class(&interp, "K");
    let p = installed_class(&interp, "P");

    // Derived from a metaclass and naming one: the two fields disagree,
    // and each holds what the other does not.
    assert_eq!(interp.classes().metaclass(t), s, "T~metaClass");
    assert_eq!(interp.classes().class_of(t), m1, "T~class");
    // Derived from a metaclass, naming none: they disagree here too, so
    // the split is not an artifact of writing METACLASS down.
    assert_eq!(interp.classes().metaclass(t2), s, "T2~metaClass");
    assert_eq!(interp.classes().class_of(t2), class, "T2~class");
    // Derived from a metaclass and yet the two agree, which is the row
    // that refutes "the fields part wherever a class derives from a
    // metaclass": deriving from one is necessary and is not sufficient.
    assert_eq!(interp.classes().metaclass(s), class, "S~metaClass");
    assert_eq!(interp.classes().class_of(s), class, "S~class");
    // Naming one under a superclass that is not a metaclass, and naming
    // none at all: nothing overrides, and the two agree. Without these
    // the test would admit a build that simply answered different things.
    assert_eq!(interp.classes().metaclass(k), m1, "K~metaClass");
    assert_eq!(interp.classes().class_of(k), m1, "K~class");
    assert_eq!(interp.classes().metaclass(p), class, "P~metaClass");
    assert_eq!(interp.classes().class_of(p), class, "P~class");
}

/// The other half of the same install: a user class inherits `.Object`'s
/// own instance methods through its subclass, which is what a
/// send to one of its instances would resolve against. Had
/// `install_class` recorded no superclass, this set would hold `BAR`
/// alone.
#[test]
fn a_user_class_inherits_objects_instance_methods() {
    let (mut interp, _program) =
        installed(b"say 'main ran'\n::class Foo\n::method bar\n  return 1\n");
    let id = installed_class(&interp, "FOO");
    let names = interp.classes().instance_method_names(id);
    assert!(names.contains("BAR"));
    assert!(names.contains("HASMETHOD"));
}

/// Had `::METHOD` landed in the class dictionary instead of the instance
/// one (or nowhere), one side of this pair would be wrong.
#[test]
fn a_method_directive_lands_in_the_classs_instance_dictionary() {
    let (mut interp, _program) =
        installed(b"say 'main ran'\n::class Foo\n::method bar\n  return 1\n");
    let id = installed_class(&interp, "FOO");
    assert!(interp.classes().own_method_names(id).contains("BAR"));
    assert!(!interp.classes().own_class_method_names(id).contains("BAR"));
}

/// `::METHOD ... CLASS`'s own side of the same pair.
#[test]
fn a_class_method_directive_lands_in_the_classs_class_dictionary() {
    let (mut interp, _program) =
        installed(b"say 'main ran'\n::class Foo\n::method bar class\n  return 1\n");
    let id = installed_class(&interp, "FOO");
    assert!(interp.classes().own_class_method_names(id).contains("BAR"));
    assert!(!interp.classes().own_method_names(id).contains("BAR"));
}

/// Which classes that a file declares answer `UNINIT` for their instances.
#[test]
fn the_classes_that_a_file_declares_answer_uninit() {
    let (mut interp, _program) = installed(
        b"say 'main ran'
              ::class Base
              ::method uninit
  return
              ::class Kid subclass Base
              ::class Grandkid subclass Kid
              ::class Plain
              ::class Plainkid subclass Plain
",
    );
    let base = installed_class(&interp, "BASE");
    let kid = installed_class(&interp, "KID");
    let grandkid = installed_class(&interp, "GRANDKID");
    let plain = installed_class(&interp, "PLAIN");
    let plainkid = installed_class(&interp, "PLAINKID");

    // The class that declares it, and the ones that inherit it.
    assert!(interp.classes().answers_uninit(base), "the declaring class");
    assert!(interp.classes().answers_uninit(kid), "its subclass");
    assert!(
        interp.classes().answers_uninit(grandkid),
        "and one generation further down"
    );

    // An ancestry with no UNINIT in it.
    assert!(!interp.classes().answers_uninit(plain));
    assert!(!interp.classes().answers_uninit(plainkid));
}

/// A `::METHOD uninit CLASS` is no `UNINIT` of the instances.
#[test]
fn a_class_side_uninit_is_none_of_the_instances() {
    let (mut interp, _program) = installed(
        b"say 'main ran'
              ::class K
              ::method uninit class
  return
",
    );
    let id = installed_class(&interp, "K");
    assert!(!interp.classes().answers_uninit(id));
    assert!(
        interp
            .classes()
            .own_class_method_names(id)
            .contains("UNINIT"),
        "the method did install, on the class side"
    );
}

/// Neither `GET` nor `SET`: both accessor names install. Had the `=`
/// suffix been on the wrong name, or missing, one side of this pair
/// would fail.
#[test]
fn an_attribute_with_no_style_installs_both_accessor_names() {
    let (mut interp, _program) = installed(b"say 'main ran'\n::class Foo\n::attribute baz\n");
    let id = installed_class(&interp, "FOO");
    let names = interp.classes().own_method_names(id);
    assert!(names.contains("BAZ"));
    assert!(names.contains("BAZ="));
}

/// `GET` alone installs only the getter -- had `install_attribute`
/// always installed both names regardless of style, `BAZ=` would be
/// present here too.
#[test]
fn an_attribute_get_installs_only_the_getter() {
    let (mut interp, _program) = installed(b"say 'main ran'\n::class Foo\n::attribute baz get\n");
    let id = installed_class(&interp, "FOO");
    let names = interp.classes().own_method_names(id);
    assert!(names.contains("BAZ"));
    assert!(!names.contains("BAZ="));
}

/// `::METHOD ... ATTRIBUTE` generates the same pair `::ATTRIBUTE` does,
/// and each half is recorded as the half it is.
#[test]
fn a_method_attribute_installs_a_getter_and_a_setter() {
    let (mut interp, _program) =
        installed(b"say 'main ran'\n::class Foo\n::method baz attribute\n");
    let id = installed_class(&interp, "FOO");
    let names = interp.classes().own_method_names(id);
    assert!(names.contains("BAZ"));
    assert!(names.contains("BAZ="));
    assert_eq!(generated_kinds(&interp), vec!["Getter", "Setter"]);
    assert!(
        interp.method_bodies.is_empty(),
        "a generated accessor is not a row of the body table"
    );
}

/// `ABSTRACT` under `ATTRIBUTE` replaces both halves rather than one, on
/// either directive.
#[test]
fn an_abstract_accessor_pair_is_abstract_on_both_halves() {
    for source in [
        b"say 'main ran'\n::class Foo\n::method baz class abstract attribute\n".to_vec(),
        b"say 'main ran'\n::class Foo\n::attribute baz class abstract\n".to_vec(),
    ] {
        let (interp, _program) = installed(&source);
        assert_eq!(
            generated_kinds(&interp),
            vec!["Abstract", "Abstract"],
            "{:?}",
            String::from_utf8_lossy(&source)
        );
    }
}

/// A `DELEGATE` method is a row of the generated table and not of the
/// body one, and under `ATTRIBUTE` it is two rows rather than one.
#[test]
fn a_delegate_method_is_a_generated_method() {
    let (interp, _program) =
        installed(b"say 'main ran'\n::class Foo\n::method baz class delegate p\n");
    assert_eq!(generated_kinds(&interp), vec!["Delegate"]);
    assert!(
        interp.method_bodies.is_empty(),
        "a delegate method is not a row of the body table"
    );

    for source in [
        b"say 'main ran'\n::class Foo\n::method baz class delegate p attribute\n".to_vec(),
        b"say 'main ran'\n::class Foo\n::attribute baz class delegate p\n".to_vec(),
    ] {
        let (mut interp, _program) = installed(&source);
        assert_eq!(
            generated_kinds(&interp),
            vec!["Delegate", "Delegate"],
            "{:?}",
            String::from_utf8_lossy(&source)
        );
        let id = installed_class(&interp, "FOO");
        let names = interp.classes().own_class_method_names(id);
        assert!(names.contains("BAZ"), "{names:?}");
        assert!(names.contains("BAZ="), "{names:?}");
    }
}

/// Every generated method `install_directives` recorded, as its `Debug`
/// spelling, in sorted order. A `Vec` rather than a set so a pair
/// recorded as halves of the same kind reads differently from one of
/// each.
fn generated_kinds(interp: &Interp) -> Vec<String> {
    let mut kinds: Vec<String> = interp
        .generated_methods
        .values()
        .map(|generated| format!("{:?}", generated.kind))
        .collect();
    kinds.sort();
    kinds
}

/// A loose `::METHOD` with no preceding `::CLASS` installs on the oracle
/// (measured, rc 0 "main ran") and has nothing here to attach to -- had
/// `install_directives` recorded it against a stale or default class id
/// instead of skipping it, `method_bodies` would be non-empty here.
#[test]
fn a_loose_method_with_no_preceding_class_is_not_recorded() {
    let (interp, _program) = installed(b"say 'main ran'\n::method bar\n  return 1\n");
    assert!(interp.method_bodies.is_empty());
}

/// The "bodies are stored" half of R9: `method_bodies` names the exact
/// directive a method's own body came from, keyed by the identity the
/// registry minted for it. Had `record_method_body` recorded the wrong
/// directive index, or keyed the two methods the same way, this would
/// catch it; had a mint been recorded twice, the `debug_assert!` inside
/// `record_method_body` catches that first, in every debug build
/// including the workspace's own gate.
#[test]
fn method_bodies_names_each_directive_by_its_minted_identity() {
    let (mut interp, program) = installed(
        b"say 'main ran'\n::class Foo\n::method bar\n  return 1\n::method baz class\n  return 2\n",
    );
    let index_of = |name: &[u8]| -> usize {
        program
            .directives
            .iter()
            .position(|d| matches!(&d.kind, DirectiveKind::Method(m) if &*m.name == name))
            .expect("the ::METHOD directive is in the program")
    };
    let id = installed_class(&interp, "FOO");
    // A bare symbol's own name is already upcased by the scanner (a
    // quoted literal is the shape that would keep the source case), so
    // `bar`/`baz class` in the source above are `BAR`/`BAZ` here.
    let (_, bar) = interp
        .classes()
        .lookup_instance_method(id, "BAR")
        .expect("::method bar resolves");
    let (_, baz) = interp
        .classes()
        .lookup_class_method(id, "BAZ")
        .expect("::method baz class resolves");
    assert_eq!(interp.method_bodies.len(), 2);
    assert_eq!(interp.method_bodies[&bar].program, ProgramId::nth(0));
    assert_eq!(interp.method_bodies[&bar].directive, index_of(b"BAR"));
    assert_eq!(interp.method_bodies[&baz].program, ProgramId::nth(0));
    assert_eq!(interp.method_bodies[&baz].directive, index_of(b"BAZ"));
}

/// **Every class the interpreter's own library declares carries
/// the lock** -- asserted over the set the bootstrap leaves behind
/// rather than on the classes a corpus row happens to name.
#[test]
fn every_class_the_library_declares_carries_the_rexx_defined_flag() {
    let mut interp = Interp::new();
    interp
        .bootstrap_library()
        .expect("the library bootstrap runs");
    let programs = interp.library_programs.clone();
    let mut open: Vec<String> = Vec::new();
    let mut checked = 0;
    let mut non_public = 0;
    for program in programs {
        let Some(data) = interp.program_data(program) else {
            continue;
        };
        let classes: Vec<(Vec<u8>, correxxt_core::ObjRef)> = data
            .classes
            .iter()
            .map(|(name, id)| (name.to_vec(), *id))
            .collect();
        let public = data.public_classes.clone();
        for (name, id) in classes {
            checked += 1;
            if !public.contains_key(name.as_slice()) {
                non_public += 1;
            }
            if !interp.classes().is_library(id) {
                open.push(String::from_utf8_lossy(&name).into_owned());
            }
        }
    }
    open.sort_unstable();
    assert!(
        open.is_empty(),
        "the library declared classes a program can still mutate: {open:?}"
    );
    // Anti-vacuity, both halves. An empty table, or a bootstrap that
    // installed only public classes, would pass the loop above by
    // having nothing in it to fail.
    assert!(checked > 0, "the library declared no classes at all");
    assert!(
        non_public > 0,
        "no class without PUBLIC was seen, so the half the corpus cannot \
         reach is not what this test read"
    );
}

/// A native activation's local references are roots while its table is on
/// [`Activity::native_handles`] and nothing once it is popped: a handle that
/// outlives its activation keeps nothing alive, and names its object only
/// while something else does (D5, Deviation 95).
#[test]
fn a_native_activations_local_references_are_roots_only_while_it_lives() {
    let mut interp = Interp::new();
    let object = interp.heap.alloc(correxxt_core::Body::Array {
        slots: Vec::new().into(),
        dimensions: None,
    });

    let mut frame = crate::NativeFrame {
        owner: correxxt_core::ObjRef::NIL,
        scope: correxxt_core::ObjRef::NIL,
        method: true,
        receiver: correxxt_core::ObjRef::NIL,
        name: Vec::new(),
        arguments: Vec::new(),
        argument_list: None,
        locals: correxxt_api::handles::Table::new(&correxxt_api::handles::HandleSpace::new()),
        orphans: Vec::new(),
        raised: None,
        additional: None,
        result: None,
        rc: None,
        entries: None,
        condition: None,
        callee: false,
        levels: None,
        code: None,
        executable: crate::RoutineObject::OfCode,
        kept: rustc_hash::FxHashSet::default(),
        lent: Vec::new(),
        caller: None,
        callerless: false,
        id: 0,
        package: None,
        guard: crate::guards::CallGuard::Free,
        lends: 0,
        base: false,
        handler: false,
        redirection: None,
        trapped: None,
        temps_floor: 0,
    };
    let handle = frame.locals.register(object);
    interp.activity.native_handles.push(Box::new(frame));
    interp.collect_now();
    assert!(
        interp.heap.peek(object).is_some(),
        "a live native activation's local reference was collected"
    );
    assert_eq!(
        interp.activity.native_handles[0].locals.resolve(handle),
        Some(object)
    );

    interp.activity.native_handles.pop();
    interp.collect_now();
    assert!(
        interp.heap.peek(object).is_none(),
        "the table was popped and nothing else held the object, so a \
         collection that leaves it alive means these are rooted by \
         something other than the destructure this test is about"
    );
}

/// The receiver, the arguments, the argument array and the lent buffers a
/// native activation holds for its conversions are roots while it lives,
/// each one alone.
#[test]
fn a_native_activations_call_state_is_rooted_only_while_it_lives() {
    let mut interp = Interp::new();
    let fresh = |interp: &mut Interp| {
        interp.heap.alloc(correxxt_core::Body::Array {
            slots: Vec::new().into(),
            dimensions: None,
        })
    };
    let (receiver, argument, list) = (fresh(&mut interp), fresh(&mut interp), fresh(&mut interp));
    let (additional, result, condition) =
        (fresh(&mut interp), fresh(&mut interp), fresh(&mut interp));
    let lent = fresh(&mut interp);
    interp
        .activity
        .native_handles
        .push(Box::new(crate::NativeFrame {
            owner: correxxt_core::ObjRef::NIL,
            scope: correxxt_core::ObjRef::NIL,
            method: true,
            receiver,
            name: b"NAME".to_vec(),
            arguments: vec![None, Some(argument)],
            argument_list: Some(list),
            locals: correxxt_api::handles::Table::new(&correxxt_api::handles::HandleSpace::new()),
            orphans: Vec::new(),
            raised: None,
            additional: Some(additional),
            result: Some(result),
            rc: None,
            entries: None,
            condition: Some(condition),
            callee: false,
            levels: None,
            code: None,
            executable: crate::RoutineObject::OfCode,
            kept: rustc_hash::FxHashSet::default(),
            lent: vec![lent],
            caller: None,
            callerless: false,
            id: 0,
            package: None,
            guard: crate::guards::CallGuard::Free,
            lends: 0,
            base: false,
            handler: false,
            redirection: None,
            trapped: None,
            temps_floor: 0,
        }));
    let held = [
        (receiver, "receiver"),
        (argument, "argument"),
        (list, "list"),
        (additional, "held ADDITIONAL"),
        (result, "held RESULT"),
        (condition, "held condition object"),
        (lent, "lent buffer"),
    ];
    interp.collect_now();
    for (held, what) in held {
        assert!(interp.heap.peek(held).is_some(), "the {what} was collected");
    }
    interp.activity.native_handles.pop();
    interp.collect_now();
    for (held, what) in held {
        assert!(
            interp.heap.peek(held).is_none(),
            "the {what} outlived its frame, so something else roots it"
        );
    }
}

/// Runs `program`, a loop leaving `passes` dead values of about `value`
/// bytes each, and asserts that it collected on their bytes: at most the
/// floor and four values held at once (one may be live throughout), and
/// several collections.
fn assert_collected_on_bytes(program: &[u8], value: usize, passes: usize) {
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert!(
        outcome.peak_body_bytes <= crate::COLLECT_BYTES_FLOOR + 4 * value,
        "{} body bytes held at once",
        outcome.peak_body_bytes
    );
    assert!(
        outcome.collections >= 5,
        "{} collections for {passes} x {value} bytes",
        outcome.collections
    );
}

/// A loop of large dead strings collects on the bytes its bodies hold, not
/// only on the arena's slot count: each value is one slot, so the slot test
/// alone lets a thousand 300 000-byte strings pile up uncollected.
#[test]
fn large_dead_strings_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"do i = 1 to 1000; x = copies('abc', 100000); end\n",
        300_000,
        1000,
    );
}

/// `~copy` builds its text body by cloning, not through `Interp::text`.
#[test]
fn copied_strings_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"y = copies('abc', 100000); do i = 1 to 1000; x = y~copy; end\n",
        300_000,
        1000,
    );
}

/// An array is charged its slots when it is made.
#[test]
fn sized_arrays_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"do i = 1 to 200; a = .array~new(100000); a[100000] = i; end\n",
        100_000 * correxxt_core::SLOT_BYTES,
        200,
    );
}

/// An array is charged each growth of its slots, not only its first size.
#[test]
fn grown_arrays_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"do i = 1 to 200; a = .array~new; a[100000] = i; end\n",
        100_000 * correxxt_core::SLOT_BYTES,
        200,
    );
}

/// A multidimensional extend replaces the slots with a larger set, charged
/// like any other growth.
#[test]
fn reshaped_arrays_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"do i = 1 to 60; a = .array~new(10, 10); a[1000, 1000] = i; end\n",
        1000 * 1000 * correxxt_core::SLOT_BYTES,
        60,
    );
}

/// A `MutableBuffer` is charged its capacity when made and each growth of it.
#[test]
fn grown_buffers_are_collected_on_their_bytes() {
    assert_collected_on_bytes(
        b"s = copies('abc', 33334)\n\
          do i = 1 to 1000; b = .mutableBuffer~new; b~append(s); b~append(s); b~append(s); end\n",
        400_000,
        1000,
    );
}

/// Strings `Bytes` holds inline are not charged, so a loop of them leaves the
/// cadence to the slot test alone: six collections, as before bytes were
/// counted. The body bytes held stay the bootstrap's (about 15 KB); charging
/// these strings holds about 1.5 MB between collections.
#[test]
fn short_strings_keep_the_slot_cadence() {
    let program = b"do i = 1 to 200000; x = copies('abcd', 5) || i; end\n";
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(outcome.collections, 6);
    assert!(
        outcome.peak_body_bytes < 1 << 18,
        "{} body bytes held at once",
        outcome.peak_body_bytes
    );
}

/// The byte allowance counts what the live objects take in the arena, so that
/// large garbage beside many small live objects does not have them marked
/// again every [`crate::COLLECT_BYTES_FLOOR`] bytes.
#[test]
fn live_slots_count_towards_the_byte_allowance() {
    let run = |live: usize| {
        let program = format!(
            "do i = 1 to {live}; a.i = 'element-' || i; end\n\
             do i = 1 to 400; s = copies('x', 1048576) || i; end"
        );
        let outcome = run_program(TEST_PATH, program.into_bytes(), crate::Invocation::none());
        assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
        outcome.collections
    };
    // 400 MiB of garbage, at an allowance of 32 MiB without live objects and
    // of the slots of a million of them, over 90 MiB.
    let (few, many) = (run(0), run(1_000_000));
    assert!(few >= 10, "{few} collections");
    assert!(many <= few, "{many} collections against {few}");
}

/// The slots stop counting at the ceiling, so that a large heap holds no more
/// garbage on their account than a middling one.
#[test]
fn live_slots_count_up_to_their_ceiling() {
    use crate::{COLLECT_BYTES_FLOOR, COLLECT_SLOTS_CEILING, bytes_due_after};
    let slot = correxxt_core::Heap::SLOT_BYTES;
    let full = COLLECT_SLOTS_CEILING.div_ceil(slot);
    assert_eq!(bytes_due_after(0, 0), COLLECT_BYTES_FLOOR);
    assert_eq!(bytes_due_after(full / 2, 0), full / 2 * slot);
    assert_eq!(bytes_due_after(full, 0), COLLECT_SLOTS_CEILING);
    assert_eq!(bytes_due_after(full * 10, 0), COLLECT_SLOTS_CEILING);
    let bodies = 1 << 30;
    assert_eq!(
        bytes_due_after(full * 10, bodies),
        bodies + COLLECT_SLOTS_CEILING
    );
}

/// Runs two rounds of 300 finalizable objects, each holding a 300,000-byte
/// string, made by `make` in a loop of a label `round`, and answers the
/// outcome. It prints `1 1` where `UNINIT`s ran before the first round ended
/// and again in the second, which needs a collection after a drain.
fn uninit_rounds(make: &str) -> crate::Outcome {
    let program = format!(
        ".local~n = 0\ncall round\nmid = .local~n\ncall round\n\
         say (mid > 0) (.local~n > mid)\nexit\n\
         round:\n  do i = 1 to 300\n{make}  end\n  return\ntick:\n  return\n\
         ::class f\n::attribute s\n::method init\n  expose s\n  use arg s\n\
         ::method uninit\n  .local~n = .local~n + 1\n\
         ::class g\n::attribute s\n::method uninit\n  .local~n = .local~n + 1\n"
    );
    let outcome = run_program(TEST_PATH, program.into_bytes(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "1 1\n");
    assert!(
        outcome.peak_body_bytes <= 2 * crate::COLLECT_BYTES_FLOOR,
        "{} body bytes held at once",
        outcome.peak_body_bytes
    );
    outcome
}

/// Pending `UNINIT`s run as a method's activation returns: here `INIT`'s,
/// through the send `NEW` made.
#[test]
fn pending_uninits_run_as_a_method_returns() {
    uninit_rounds("    o = .f~new(copies('x', 300000) || i)\n");
}

/// The same at a label's return, with no Rexx method run in the loop.
#[test]
fn pending_uninits_run_as_a_label_returns() {
    uninit_rounds("    o = .g~new\n    o~s = copies('x', 300000) || i\n    call tick\n");
}

/// [`uninit_rounds`] with the rounds inline, so that `stmt`, the loop body's
/// last clause, is the only return in the loop. The result is stdout's last
/// line.
fn inline_uninit_rounds(stmt: &str) {
    let round =
        format!("do i = 1 to 300\n  o = .g~new\n  o~s = copies('x', 300000) || i\n  {stmt}\nend\n");
    let program = format!(
        ".local~n = 0\n{round}mid = .local~n\n{round}\
         say (mid > 0) (.local~n > mid)\nexit\n\
         ::class g\n::attribute s\n::method uninit\n  .local~n = .local~n + 1\n"
    );
    let outcome = run_program(TEST_PATH, program.into_bytes(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert!(
        String::from_utf8_lossy(&outcome.stdout).lines().last() == Some("1 1"),
        "stdout: {:?}",
        String::from_utf8_lossy(&outcome.stdout)
    );
    assert!(
        outcome.peak_body_bytes <= 2 * crate::COLLECT_BYTES_FLOOR,
        "{} body bytes held at once",
        outcome.peak_body_bytes
    );
}

/// Pending `UNINIT`s run as a native method returns: here `LINEOUT`'s, a
/// `Stream` method.
#[test]
fn pending_uninits_run_as_a_native_method_returns() {
    inline_uninit_rounds("call lineout '/dev/null', 'x'");
}

/// The same at `SAY`, whose direct write stands in for `.STDOUT`'s
/// `LINEOUT`.
#[test]
fn pending_uninits_run_as_say_writes() {
    inline_uninit_rounds("say ''");
}

/// The same as an `INTERPRET` ends.
#[test]
fn pending_uninits_run_as_an_interpret_ends() {
    inline_uninit_rounds("interpret 'nop'");
}

/// A stream a builtin opened by name is rooted by its activation's table: a
/// forced collection runs the `UNINIT`s it readies, and the second `LINEIN`
/// reads on from the table's stream (`two`), where a stream readied as
/// unreachable is closed by its `UNINIT` and answers Error 48.1.
#[test]
fn a_builtins_stream_survives_collections_while_its_table_holds_it() {
    let path = std::env::temp_dir().join(format!("rexx-stream-root-{}", std::process::id()));
    std::fs::write(&path, "one\ntwo\n").expect("the file");
    let program = format!(
        "f = '{}'\nsay linein(f)\ncall gc 'force'\nsay linein(f)\n",
        path.display()
    );
    let outcome = run_program(TEST_PATH, program.into_bytes(), crate::Invocation::none());
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        outcome.exit_code,
        0,
        "stderr: {:?}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "one\ntwo\n");
}

/// The bytes a body stops holding between collections leave the live figure
/// the next collection starts from: a 40 MB buffer cut to one byte, then a
/// 40 MB string dropped, each followed by a loop of dead 1 MB copies. The
/// count is the one a survivor sum at each collection gives, measured on the
/// commit before the live figure became a running one.
#[test]
fn bytes_a_body_stops_holding_leave_the_live_figure() {
    let program = b"s = copies('x', 1000000)\n\
          b = .mutableBuffer~new(, 40000000)\n\
          do i = 1 to 100; x = s~copy; end\n\
          b~setBufferSize(1)\n\
          do i = 1 to 100; x = s~copy; end\n\
          t = copies('y', 40000000)\n\
          do i = 1 to 100; x = s~copy; end\n\
          drop t\n\
          do i = 1 to 100; x = s~copy; end\n";
    let outcome = run_program(TEST_PATH, program.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "stderr: {:?}", outcome.stderr);
    assert_eq!(outcome.collections, 12, "the trigger point moved");
}

/// The library parses without the declaration checks because it is known to
/// translate; this is what knows it.
#[test]
fn the_library_program_passes_the_declaration_checks() {
    if let Err(error) = parse_program(correxxt_lib::LIBRARY.source.to_vec()) {
        panic!(
            "{}",
            correxxt_lib::describe_parse_error(error.clause().start, error.code(), error.sub())
        );
    }
}

/// Each `::CONSTANT` expression's method answers its own directive clause as
/// its source, continuation lines included. The oracle answers the last
/// `::CONSTANT` clause for every one of them.
#[test]
fn a_constant_expressions_method_answers_its_own_clause_as_source() {
    let outcome = run_program(
        "/w/s.rex",
        b"do n over 'E', 'F', 'G'\n  do l over .c~send(n)~source; say n '['l']'; end\nend\n\
          ::class c\n::constant e (.context~executable)\n::constant f (.context~executable,\n  )\n\
          ::method m\n  return 1\n::constant g (.context~executable)\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "E [::constant e (.context~executable)]\nF [::constant f (.context~executable,]\n\
         F [  )]\nG [::constant g (.context~executable)]\n"
    );
}

/// A `::CONSTANT` expression's level holds its class's guard: a guarded class
/// method it starts and waits on is a deadlock, 98.905, as on the oracle.
#[test]
fn a_constant_expression_holds_its_classs_guard() {
    let outcome = run_program(
        "/w/g.rex",
        b"say .c~k\n::class c\n::constant k (.c~u)\n::method u class unguarded\n\
          \x20 m = self~start('g')\n  return m~result\n::method g class\n  say 'g ran'\n  return 5\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 158);
    assert!(outcome.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&outcome.stderr).ends_with(&expand("Error 98.905:  ⟨98.905⟩\n"))
    );
}

/// Run again, a `::CONSTANT` expression's method evaluates its own
/// expression. The oracle evaluates another `::CONSTANT`'s: here `K`'s,
/// printing `note ran` a second time.
#[test]
fn a_constant_expressions_method_runs_its_own_expression() {
    let outcome = run_program(
        "/w/r.rex",
        b"say .c~k\n.c~define('ZZ', .c~e)\n.c~new~zz\nsay 'ran' (.c~e~class)\n::class c\n\
          ::constant k (.c~note)\n::constant e (.context~executable)\n::method note class\n\
          \x20 say 'note ran'\n  return 7\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "note ran\n7\nran The Method class\n"
    );
}

/// A run of a `::CONSTANT` expression's method waits for its receiver's guard
/// while another activity holds it: the started `zz` runs after the guarded
/// `go` that started it ends, as on the oracle.
#[test]
fn a_constant_expressions_method_waits_for_a_held_guard() {
    let outcome = run_program(
        "/w/w.rex",
        b".c~define('ZZ', .c~e)\no = .c~new\no~go\n::class c\n\
          ::constant e (.c~note(.context~executable))\n::method note class\n\
          \x20 say 'note ran'\n  return arg(1)\n::method go\n  m = self~start('zz')\n\
          \x20 call syssleep 0.3\n  say 'go still holds'\n  say 'go done'\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "note ran\ngo still holds\ngo done\nnote ran\n"
    );
}

/// A condition a `::CONSTANT` expression's `result` raises again keeps the
/// line it was raised at, as the oracle's report names it, with no echo of
/// the directive or its `::CLASS`. The started activity's own report names
/// its own line (Deviation 67).
#[test]
fn a_condition_raised_again_in_a_constant_expression_keeps_its_position() {
    let outcome = run_program(
        "/w/g.rex",
        b"say .c~k\n::class c\n::constant k (.c~u)\n::method u class unguarded\n\
          \x20 m = self~start('g')\n  say 'waiting'\n  return m~result\n\
          ::method g class unguarded\n  return 1/0\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 214);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stderr),
        expand(
            "     9 *-* return 1/0\n\
         Error 42 running /w/g.rex line 9:  ⟨42⟩\n\
         Error 42.3:  ⟨42.3⟩\n\
         \x20    9 *-* return 1/0\n\
         Error 42 running /w/g.rex line 7:  ⟨42⟩\n\
         Error 42.3:  ⟨42.3⟩\n"
        )
    );
}

/// Under `TRACE`, a run of a `::CONSTANT` expression's method announces its
/// `>I>` before it waits for a guard another activity holds, as an ordinary
/// guarded method does.
#[test]
fn a_constant_expressions_method_traces_its_entry_before_the_guard_wait() {
    let outcome = run_program(
        "/w/t.rex",
        b".c~define('ZZ', .c~e)\no = .c~new\nm = o~start('hold')\ncall syssleep 0.3\no~zz\n\
          m~result\n::class c\n::constant e (.context~executable)\n::method hold\n\
          \x20 call syssleep 0.6\n  say 'hold end'\n::options trace r\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    let trace = String::from_utf8_lossy(&outcome.stderr);
    let entry = trace
        .find(&format!(">I> {}", expand("⟨101.19¦ZZ¦C¦/w/t.rex⟩")))
        .expect("the run announces itself");
    let held = trace
        .find("*-* say 'hold end'")
        .expect("the holder traces its clause");
    assert!(entry < held, "{trace}");
}

/// Runs `source` and answers its stdout, having insisted the run ended with
/// rc 0.
fn clean_stdout(path: &str, source: &[u8]) -> String {
    let outcome = run_program(path, source.to_vec(), crate::Invocation::none());
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// `DROP` runs its list left to right (rexxref instrc.xml, DROP), a `(name)` selector in its own place:
/// `drop list (list)` drops `LIST`, and the selector, read after it, names
/// `LIST` again, so `X` stays set.
#[test]
fn a_drop_list_runs_left_to_right() {
    assert_eq!(
        clean_stdout(
            "/w/d.rex",
            b"list = 'X'; x = 1\ndrop list (list)\nsay symbol('X') symbol('LIST')\n"
        ),
        "VAR LIT\n"
    );
}

/// `EXPOSE`, `PROCEDURE EXPOSE` and `DROP` read their `(name)` selectors in
/// source order, which `TRACE I` shows as each selector's `>V>` line.
#[test]
fn a_variable_lists_selectors_are_read_left_to_right() {
    let outcome = run_program(
        "/w/s.rex",
        b"o = .k~new\no~setup\no~m\na = 'p'; b = 'q'\ncall pe\ndrop (a) (b)\nexit\n\
          pe: procedure expose (a) (b)\n  return\n::class k\n::method setup\n  expose a b\n\
          \x20 a = 'x'; b = 'y'\n::method m\n  expose (a) (b)\n::options trace i\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0);
    let trace = String::from_utf8_lossy(&outcome.stderr);
    let selectors: String = trace
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix(">V>"))
        .filter_map(|rest| rest.trim_start().chars().next())
        .filter(|name| matches!(name, 'A' | 'B'))
        .collect();
    assert_eq!(selectors, "ABABAB", "{trace}");
}

/// A `PROCEDURE EXPOSE` list whose selector raises `NOVALUE` under an
/// inherited `SIGNAL ON NOVALUE` raises it before the procedure isolates, so
/// the handler runs over the caller's variables, the plain names before the
/// selector having been exposed and those after it not yet read.
#[test]
fn a_procedure_expose_selectors_novalue_is_handled_before_isolation() {
    assert_eq!(
        clean_stdout(
            "/w/p.rex",
            b"c = 3; d = 4\nsignal on novalue name n1\ncall pf\nsay 'after pf' c d\n\
              call pg\nsay 'after pg' c d\nexit\n\
              n1: say 'n1' condition('d') 'c='c 'd='d\nc = 'h'; d = 'h'\nreturn\n\
              pf: procedure expose c (nolist2)\nsay 'pf body'\nreturn\n\
              pg: procedure expose (nolist3) d\nsay 'pg body'\nreturn\n"
        ),
        "n1 NOLIST2 c=3 d=4\nafter pf h h\nn1 NOLIST3 c=h d=h\nafter pg h h\n"
    );
}

/// `USE ARG abc., >abc.` with an empty stem named `ABC.` binds whether the
/// name was written as a literal or computed: names are compared by their
/// characters, and how a string was made is not observable (Deviation 4).
#[test]
fn an_empty_stems_name_is_compared_by_its_characters() {
    assert_eq!(
        clean_stdout(
            "/w/i.rex",
            b"o = .k~new\nsay o~pair(.stem~new('AB' || 'C.'), >b.)\n\
              say o~pair(.stem~new('ABC.'), >c.)\n\
              ::class k\n::method pair\n  use arg abc., >abc.\n  return 'bound'\n"
        ),
        "bound\nbound\n"
    );
}

/// `.context~variables` lists a `USE ARG` alias under the name it is
/// reachable by in that context, not under its owner's.
#[test]
fn the_context_variables_list_an_alias_under_its_own_name() {
    assert_eq!(
        clean_stdout(
            "/w/v.rex",
            b"say q.\ncall r >q.\na = 1\ncall s >a\nexit\n\
              r: procedure\n  use arg >z.\n  v = .context~variables\n\
              \x20 say 'stem' v~hasIndex('Z.') v~hasIndex('Q.') v~items\n  return\n\
              s: procedure\n  use arg >z\n  v = .context~variables\n\
              \x20 say 'simple' v~hasIndex('Z') v~hasIndex('A') v~items\n  return\n"
        ),
        "Q.\nstem 1 0 1\nsimple 1 0 1\n"
    );
}

/// A variable reference's string value is its referenced value's, by
/// `request('STRING')`: an array's items, a `makeString` answer, or for an
/// object with no string value that object's `STRING` answer. The same in each
/// position: either operand of `||`, abuttal and blank, `SAY` and a builtin
/// argument.
#[test]
fn a_references_string_value_is_its_referenced_values_in_every_position() {
    let stdout = clean_stdout(
        "/w/r.rex",
        b"q = .array~of('p','q'); o = .k~new; n = .n~new; e = .array~new(2)\n\
          do w over 'q', 'o', 'n', 'e'\n  interpret 'r = >'w\n\
          \x20 say w (r || '|') (r'|') (r '|') ('|' || r) ('|'r) ('|' r) length(r)\nend\n\
          say >q\n::class k\n::method makestring\n  return 'kmake'\n\
          ::class n\n::method string\n  return 'nstr'\n",
    );
    assert_eq!(
        stdout,
        "q p\nq| p\nq| p\nq | |p\nq |p\nq | p\nq 3\n\
         o kmake| kmake| kmake | |kmake |kmake | kmake 5\n\
         n nstr| nstr| nstr | |nstr |nstr | nstr 4\n\
         e | |  | | | |  0\n\
         p\nq\n"
    );
}

/// A reference whose referenced value has a string value raises no
/// `NOSTRING`; one whose value has none does, through a reference to a
/// reference too, naming that value as the
/// condition's object (rexxref condtra.xml, NOSTRING's ADDITIONAL) and its `STRING` answer as the
/// description.
#[test]
fn a_reference_raises_nostring_only_where_its_value_has_no_string_value() {
    assert_eq!(
        clean_stdout(
            "/w/n.rex",
            b"q = .array~of('p','q'); d = .directory~new; n = .n~new\n\
              r = >q; rr = >r; say rr\nr = >n; say rr\nsignal on nostring\n\
              say (>q) || 'x'\nsay length(>q)\nr = >d\nsay 'd' rr\nexit\n\
              nostring: say 'NOSTRING' condition('d') condition('o')~additional~class~id\n\
              ::class n\n::method string\n  return 'nstr'\n"
        ),
        "p\nq\nnstr\np\nqx\n3\nNOSTRING a Directory Directory\n"
    );
}

/// Deviation 72 for `equals` and `caselessEquals`: a reference argument
/// compares as its referenced value's string value, never the reference's
/// default name, and raises no NOSTRING where that value has one.
#[test]
fn a_references_equals_argument_is_its_referenced_values_string() {
    assert_eq!(
        clean_stdout(
            "/w/e.rex",
            b"k = .k~new\n\
              say 'kmake'~equals(>k) 'a K'~equals(>k) 'KMAKE'~caselessEquals(>k)\n\
              signal on nostring\nsay 'kmake'~equals(>k)\nexit\n\
              nostring: say 'NOSTRING'\nexit\n\
              ::class k\n::method makestring\n  return 'kmake'\n"
        ),
        "1 0 1\n1\n"
    );
}

/// Every other required-string position takes a reference's string value from
/// its referenced value's `request('STRING')` too (rexxref provide.xml,
/// "Required String Values", and "For all other methods"): a string
/// receiver's comparison, a String method's argument (one with no string
/// value is 88.909), a DO count, INTERPRET, an ADDRESS command, PUSH, a
/// compound tail, TRACE VALUE, SIGNAL VALUE, an explicit concatenation message
/// to the reference, and a strict comparison whose value has no string value.
#[test]
fn a_references_string_value_reaches_every_required_string_position() {
    assert_eq!(
        clean_stdout(
            "/w/p.rex",
            b"k = .kmake~new; m = .knum~new; c = .kcode~new; x = .kexit~new\n\
              n = .nstr~new; e = .array~new(2); t = .ktrace~new; d = .directory~new\n\
              l = .klabel~new\n\
              say 'cmp' ('kmake' = (>k)) ('kmake' == (>k)) ('kmakf' > (>k))\n\
              say 'meth' 'xkmakex'~pos(>k) 'xkmakex'~changestr(>k, '-') 'ab'~append(>k) \
              'kmake'~compareTo(>k) 'kmakeq'~startsWith(>k) 'kmake'~match(1, >k)\n\
              signal on syntax name m1\nsay 'x'~pos(>n)\nm1: say 'methn' condition('o')~code\n\
              signal off syntax\ncall charout , 'do '; do (>m); call charout , 'd'; end; say\n\
              interpret (>c)\naddress system (>x); say 'address' rc\n\
              push (>k); pull v; say 'push' v\ntl = >k; say 'tail' x.tl\n\
              trace value (>t); say 'trace' trace(); trace o\n\
              say 'msg' (>e)~'||'('x') (>k)~' '('y')\n\
              signal on nostring name ns\nsay \"x\" == (>d)\n\
              ns: say 'nostring' condition('d') condition('o')~additional~class~id\n\
              signal value (>l)\nsay 'not reached'\nkmake: say 'signal kmake'\nexit\n\
              ::class kmake\n::method makestring; return 'kmake'\n\
              ::class knum\n::method makestring; return '5'\n\
              ::class kcode\n::method makestring; return \"say 'interpreted'\"\n\
              ::class kexit\n::method makestring; return 'exit 3'\n\
              ::class ktrace\n::method makestring; return 'R'\n\
              ::class klabel\n::method makestring; return 'KMAKE'\n\
              ::class nstr\n::method string; return 'nstr'\n"
        ),
        "cmp 1 1 1\nmeth 2 x-x abkmake 0 1 1\nmethn 88.909\ndo ddddd\ninterpreted\naddress 3\n\
         push KMAKE\ntail X.kmake\ntrace R\nmsg x kmake y\nnostring a Directory Directory\n\
         signal kmake\n"
    );
}

/// A variable reference that refers to itself, directly, through another
/// variable or through a stem's default, never ends at a value: any
/// conversion of it, and any message it forwards, is 11.1, the error
/// unbounded recursion answers. So is a `Stem` subclass instance whose stem's
/// default is the instance. The oracle hangs on the reference shapes
/// (`corpus/oracle-crashes.txt`), so each run here is bounded by a thread's
/// timeout rather than trusted to end.
#[test]
fn a_cyclic_reference_is_insufficient_stack_in_every_conversion() {
    let shapes = [
        "r = >r\n",
        "a = 1; b = 2\nx = >a; y = >b\na = y; b = x\nr = x\n",
        "s. = >s.\nr = s.\n",
        "r = >s.\ns. = r\n",
        "u = 1\nt = >u\ns. = t\nu = s.\nr = u\n",
        "r = .stem~subclass('m')~new\nr[] = r\n",
    ];
    let uses = [
        "say r",
        "say length(r)",
        "say r || 'a'",
        "say 'a' r",
        "say 1 + r",
        "say r = 'a'",
        "say r~length",
        "parse var r v",
    ];
    for shape in shapes {
        for used in uses {
            let source = format!("{shape}say 'made'\n{used}\nsay 'end'\n").into_bytes();
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let outcome = run_program("/w/c.rex", source, crate::Invocation::none());
                let _ = sender.send(outcome);
            });
            let outcome = receiver
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap_or_else(|_| panic!("{shape:?} then {used:?} did not end"));
            assert_eq!(outcome.exit_code, 245, "{shape:?} then {used:?}");
            assert_eq!(String::from_utf8_lossy(&outcome.stdout), "made\n");
            assert!(
                String::from_utf8_lossy(&outcome.stderr).contains(&expand("Error 11.1:  ⟨11.1⟩")),
                "{shape:?} then {used:?}: {}",
                String::from_utf8_lossy(&outcome.stderr)
            );
        }
    }
}

/// A message a stem forwards costs the hops it takes and nothing of the chain
/// beyond them: 20000 `Stem` subclass instances each forwarding `foo` one hop
/// to the next, sent three times each, end well inside the thread's timeout,
/// where a walk of the whole chain at each forward would not.
#[test]
fn a_forward_answered_after_one_hop_costs_one_hop() {
    let source = b"as = .array~new(20000)\nfirst = .a~new; t = first\ndo i = 1 to 20000\n  as[i] = t\n\
                   b = .b~new; b~id = i\n  t[] = b\n  if i < 20000 then do; u = .a~new; b[] = u; t = u; end\n\
                   else b[] = 'leaf'\nend\ns = 0\ndo 3\n  do i = 1 to 20000\n    s = s + as[i]~foo\n  end\nend\n\
                   say 'sum' s\n::class a subclass stem\n::class b subclass stem\n::attribute id\n\
                   ::method foo\n  return self~id\n"
        .to_vec();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let outcome = run_program("/w/h.rex", source, crate::Invocation::none());
        let _ = sender.send(outcome);
    });
    let outcome = receiver
        .recv_timeout(std::time::Duration::from_secs(20))
        .unwrap_or_else(|_| panic!("the forwards did not end"));
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "sum 600030000\n");
}

/// A cycle a stem's value makes while the stem forwards to it, inside the
/// forward, is 11.1 as soon as the forwards come round, whether the cycle is
/// a subclass instance's own default, a stem's reference to itself, a
/// reference to that stem, a `REQUEST`, a `send`, a message object, a
/// traced method or a conversion. The oracle hangs on these shapes
/// (`corpus/oracle-crashes.txt`), so each run is bounded by a thread's
/// timeout.
#[test]
fn a_cycle_made_inside_a_forward_is_insufficient_stack() {
    let bodies = [
        "t = .m~new; t[] = t; return t~bar",
        "x. = >x.; return x.~bar",
        "x. = >x.; return x.~request('foo')",
        "x. = >x.; return x.~send('BAR')",
        "x. = >x.; return .message~new(x., 'BAR')~send",
        "trace i; x. = >x.; return x.~bar",
        "x. = >x.; q = >x.; return q~bar",
        "t = .m~new; t[] = >t; return t~bar",
        "x. = >x.; return length(x.)",
    ];
    for body in bodies {
        let source = format!(
            "signal on syntax\ns. = .o~new\nsay 'made'\nsay s.~foo\nsay 'end'\nexit\n\
             syntax: say 'SYNTAX' condition('O')~code; exit\n::class o\n::method unknown\n  {body}\n\
             ::class m subclass stem\n"
        )
        .into_bytes();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = run_program("/w/i.rex", source, crate::Invocation::none());
            let _ = sender.send(outcome);
        });
        let outcome = receiver
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("{body:?} did not end"));
        assert_eq!(outcome.exit_code, 0, "{body:?}");
        assert_eq!(
            String::from_utf8_lossy(&outcome.stdout),
            "made\nSYNTAX 11.1\n",
            "{body:?}"
        );
    }
}

/// A message forwarded through a reference goes to the value the reference
/// names, a stem whose default is cyclic included: the stem answers what it
/// answers without its default, and only a conversion of it is 11.1.
#[test]
fn a_reference_forwards_to_a_stem_whose_default_is_cyclic() {
    assert_eq!(
        clean_stdout(
            "/w/f.rex",
            b"signal on syntax\ns. = >s.\nq = >s.\nsay q~items q~hasIndex(1) q~allIndexes~items\n\
              q~put('a', 1)\nsay q~items q~hasIndex(1) q~allIndexes~items s.1\nsay q~length\n\
              say 'not reached'\nexit\nsyntax: say 'SYNTAX' condition('O')~code\n"
        ),
        "0 0 0\n1 1 1 a\nSYNTAX 11.1\n"
    );
}

/// Under `::OPTIONS NOSTRING SYNTAX`, a reference whose value has only a
/// `STRING` method is 98.973 naming that value's `STRING` answer, as NOSTRING's
/// description does.
#[test]
fn a_references_nostring_syntax_names_its_values_string() {
    let outcome = run_program(
        "/w/o.rex",
        b"n = .n~new\nr = >n\nsay r\n::class n\n::method string\n  return 'nstr'\n\
          ::options nostring syntax\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 158);
    assert!(
        String::from_utf8_lossy(&outcome.stderr).contains(&expand("Error 98.973:  ⟨98.973¦nstr⟩")),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
}

/// A stem where a string is required offers NOSTRING for the stem, with its
/// default's object rendering, whatever the default is; arithmetic reads it
/// through its default, and a default with no number of its own is the one
/// that fails.
#[test]
fn a_stem_where_a_string_is_required_offers_nostring_for_the_stem() {
    assert_eq!(
        clean_stdout(
            "/w/s.rex",
            b"s. = 7\nt. = .array~of('one','two')\nv. = .nstr~new\nk. = .kmake~new\n\
              do stem over 's.', 't.', 'v.', 'k.'\n\
                call try 'say' stem '\"\"'\n\
                call try 'say length('stem')'\n\
                call try 'say \"<\"||'stem'||\">\"'\n\
                call try 'say' stem'\"\"'\n\
                call try 'say 1 +' stem\n\
                call try 'say \"x\" =' stem\n\
              end\nexit\n\
              try:\n  signal on nostring name h2\n  signal on syntax name h3\n\
                interpret 'r =' arg(1)~substr(5)\n\
                say stem r~changestr('0a'x, '|')\n  return\n\
              h2: say stem 'NOSTRING' condition('d') condition('o')~additional~class~id\n  return\n\
              h3: say stem 'SYNTAX' condition('o')~code\n  return\n\
              ::class nstr\n::method string; return 'NSTR'\n\
              ::class kmake\n::method makestring; return 'KM'\n::method string; return 'KS'\n"
        ),
        "s. NOSTRING 7 Stem\ns. NOSTRING 7 Stem\ns. NOSTRING 7 Stem\ns. NOSTRING 7 Stem\n\
         s. 8\ns. NOSTRING 7 Stem\n\
         t. NOSTRING an Array Stem\nt. NOSTRING an Array Stem\nt. NOSTRING an Array Stem\n\
         t. NOSTRING an Array Stem\nt. SYNTAX 41.1\nt. NOSTRING an Array Stem\n\
         v. NOSTRING a NSTR Stem\nv. NOSTRING a NSTR Stem\nv. NOSTRING a NSTR Stem\n\
         v. NOSTRING a NSTR Stem\nv. NOSTRING NSTR Stem\nv. NOSTRING a NSTR Stem\n\
         k. NOSTRING a KMAKE Stem\nk. NOSTRING a KMAKE Stem\nk. NOSTRING a KMAKE Stem\n\
         k. NOSTRING a KMAKE Stem\nk. SYNTAX 41.1\nk. NOSTRING a KMAKE Stem\n"
    );
}

/// A stem read as a number, by a method's whole-number argument or by
/// arithmetic, is read through its default, whose `makeString` answers, and
/// offers no NOSTRING of its own, even with a trap set.
#[test]
fn a_stem_read_as_a_number_offers_no_nostring() {
    assert_eq!(
        clean_stdout(
            "/w/n.rex",
            b"t. = .key~new\nsignal on nostring name n\n\
              say 'abcdefgh'~left(t.) 'abcdefgh'~substr(t.) 'x'~copies(t.)\n\
              say 1.23456789~trunc(t.) 'abcdefgh'~delstr(t.) 255~d2x(t.)\n\
              say 'a b c d e f g h'~word(t.) .array~new(t.)~size (1 + t.)\n\
              say 'abcdefgh'~pos('h', t.) 5~max(t.) 9~min(t.)\n\
              exit\nn: say 'NOSTRING' condition('d')\n\
              ::class key\n::method makestring; return '7'\n"
        ),
        "abcdefg gh xxxxxxx\n1.2345678 abcdef 00000FF\ng 7 8\n8 7 7\n"
    );
}

/// The length arguments of the `POS`, `LASTPOS` and `VERIFY` functions and both
/// arguments of `BEEP` read a stem as a number too, as the oracle does.
#[test]
fn a_stem_as_a_functions_length_or_beep_argument_offers_no_nostring() {
    assert_eq!(
        // What BEEP writes for the sound itself is not what this checks.
        clean_stdout(
            "/w/l.rex",
            b"l. = 3; f. = 440; d. = 1\nsignal on nostring name n\n\
              say pos('a', 'banana', 1, l.) lastpos('a', 'banana', 6, l.) \
              verify('abc', 'ab', 'N', 1, l.)\n\
              say '['beep(f., d.)']'\nexit\nn: say 'NOSTRING' condition('d')\n"
        )
        .replace('\u{7}', ""),
        "2 6 3\n[]\n"
    );
}

/// A stem's `STRING` is its default's string representation (rexxref
/// intro.xml, Stems), sent `STRING` where the default's class overrides it;
/// the oracle answers the default's name (t8.7c/probes/stemarr/b.rex). A
/// TRACE value line names the object, overridden `STRING` or not, as the
/// oracle does (t8.7c/fix-r2/probes/r6/t1.rex).
#[test]
fn a_stems_string_sends_string_to_its_default_and_a_trace_line_names_it() {
    let outcome = run_program(
        "/w/t.rex",
        b"v. = .nstr~new\nq = .nstr~new\nt. = .array~of(1)\nsay v.~string q~string t.~string\n\
          trace i\nx = v.\nx = q\nx = t.\n::class nstr\n::method string; return 'NSTR'\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "NSTR NSTR an Array\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stderr),
        "     6 *-* x = v.\n       >V>   V. => \"a NSTR\"\n       >>>   \"a NSTR\"\n\
         \x20      >=>   X <= \"a NSTR\"\n     7 *-* x = q\n       >V>   Q => \"a NSTR\"\n\
         \x20      >>>   \"a NSTR\"\n       >=>   X <= \"a NSTR\"\n     8 *-* x = t.\n\
         \x20      >V>   T. => \"an Array\"\n       >>>   \"an Array\"\n\
         \x20      >=>   X <= \"an Array\"\n"
    );
}

/// `r[class.collection.identity]`: storing at and reading the identical index
/// finds its entry without sending its `==`; another object of the same hash
/// code is compared with `==`.
#[test]
fn a_hash_lookup_finds_the_identical_index_without_its_equality() {
    assert_eq!(
        clean_stdout(
            "/w/h.rex",
            b"k = .k~new\nt = .table~new\nt[k] = 1\nsay 'second put same object'\nt[k] = 2\n\
              say 'at same object'\nx = t[k]\nsay 'other object'\nt[.k~new] = 3\nsay t~items\n\
              ::class k\n::method hashCode; return 'x'\n\
              ::method '=='; say '  == called'; return 1\n"
        ),
        "second put same object\nat same object\nother object\n  == called\n1\n"
    );
}

/// A run that ended with nothing in flight leaves its class model and parsed
/// programs to be freed after its outcome is answered, and the run that
/// answers it frees them: nothing of one run outlives the next.
#[test]
fn an_ended_runs_memory_is_freed_after_its_outcome() {
    let held = || super::ENDED.with(|ended| ended.borrow().is_some());
    let outcome = super::execute_kept(
        b"ended.rex",
        b"say 'ran'\n::class k\n::method m\n".to_vec(),
        super::Entry::Run,
        super::Invocation::none(),
        None,
    );
    assert_eq!(outcome.0.stdout, b"ran\n");
    assert!(outcome.1.is_none(), "nothing was in flight");
    assert!(held(), "the memory waits for the outcome");
    super::free_ended();
    assert!(!held());
    let outcome = super::execute_as(
        b"ended.rex",
        b"say 'ran'\n".to_vec(),
        super::Entry::Run,
        super::Invocation::none(),
        None,
    );
    assert_eq!(outcome.stdout, b"ran\n");
    assert!(!held(), "a run answered here frees its own");
}

/// The traceback of a failure `depth` `INTERPRET` levels deep, and how many
/// objects copies of the failure levels pushed as temps during the run.
fn deep_report_roots(depth: usize) -> usize {
    let program = format!(
        "n = 0\nzs = 'n = n + 1; if n < {depth} then interpret zs; else x = 1/0'\ninterpret zs\n"
    );
    let outcome = run_program(TEST_PATH, program.into_bytes(), crate::Invocation::none());
    let report = String::from_utf8_lossy(&outcome.stderr);
    assert!(report.contains("Error 42 "), "stderr: {report:?}");
    assert!(
        report.lines().filter(|line| line.contains("*-*")).count() >= depth,
        "stderr: {report:?}"
    );
    outcome.failure_level_roots
}

/// **A deep failure's report roots its levels a number of times linear in
/// its depth.** Each line of the report is delivered on its own, and none of
/// them may root the levels the failure unwound through. The work is counted
/// rather than timed, so the bound holds on a loaded machine: four times the
/// depth may root at most four times the objects.
#[test]
fn a_deep_failures_report_roots_its_levels_a_linear_number_of_times() {
    let shallow = deep_report_roots(250);
    let deep = deep_report_roots(1000);
    assert!(
        deep <= 4 * shallow.max(1000),
        "{shallow} objects rooted for 250 levels, {deep} for 1000"
    );
}

/// A started message whose method is a built-in method runs under the default
/// NUMERIC settings (`r[class.message.start.settings]`), as the oracle does:
/// arithmetic, conversions and comparisons of a number, the `W` test of
/// `DATATYPE`, and the item comparisons of `INDEX`, `HASITEM`, `REMOVEITEM`
/// and `ALLINDEX`, by `start`, `startWith` and a message object's `start` and
/// `reply`, also while the starter traps LOSTDIGITS. An error the method
/// raises is kept for `result`.
#[test]
fn a_started_builtin_method_runs_under_the_default_numeric_settings() {
    let outcome = run_program(
        "/w/s.rex",
        b"numeric digits 20\n\
          r = ''\n\
          do m over .array~of('abs', 'ceiling', 'floor', 'round', 'sign', 'trunc', 'format')\n\
            r = r (-65.5)~start(m)~result\n\
          end\n\
          say r 65~start('d2x')~result 65~start('d2c')~result 'A'~start('c2d')~result '41'~start('x2d')~result\n\
          r = ''\n\
          do m over .array~of('modulo', 'max', 'min', '+', '-', '*', '/', '%', '//', '**', '=', '<', '==')\n\
            r = r 7~start(m, 3)~result\n\
          end\n\
          say r\n\
          say 7~startWith('/', .array~of(3))~result .message~new(7, '/', 'I', 3)~reply~result\n\
          m = .message~new(2, '**', 'A', .array~of(40)); m~start; say m~result\n\
          a = .array~of(3, 1, 2); l = .list~of(3, 1, 2); q = .queue~of(3, 1, 2)\n\
          say a~start('index', 1)~result a~start('hasItem', 2)~result a~start('removeItem', 3)~result a~items\n\
          say l~start('index', 1)~result l~start('hasItem', 2)~result l~start('removeItem', 3)~result l~items\n\
          say q~start('index', 1)~result q~start('hasItem', 2)~result q~start('removeItem', 3)~result q~items\n\
          say .bag~of(1, 2, 1)~start('allIndex', 1)~result~items\n\
          say 1234567890.5~start('datatype', 'W')~result 3.5~start('datatype', 'W')~result\n\
          signal on lostdigits name ld\n\
          say 12345678901~start('+', 1)~result 12345678901~start('datatype', 'W')~result \
          .message~new(12345678901, '*', 'I', 2)~reply~result\n\
          signal on syntax name e\n\
          x = 1~start('/', 0)~result\n\
          e: say 'SYNTAX' condition('o')~code\n\
          exit\nld: say 'LOSTDIGITS'\n"
            .to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        " 65.5 -65 -66 -66 -1 -65 -65.5 41 A 65 65\n\
          \x201 7 3 10 4 21 2.33333333 2 1 343 0 0 0\n\
          2.33333333 2.33333333\n\
          1.09951163E+12\n\
          2 1 3 2\n\
          1 1 3 2\n\
          2 1 3 2\n\
          2\n\
          0 0\n\
          1.23456789E+10 0 2.46913578E+10\n\
          SYNTAX 42.3\n"
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert!(stderr.contains("Error 42.3:"), "{stderr}");
}

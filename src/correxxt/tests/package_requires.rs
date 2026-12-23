//! The `::REQUIRES` search, the cycle report and `::OPTIONS NOPROLOG`, each
//! against the oracle.

#![expect(
    clippy::disallowed_methods,
    reason = "this harness times or bounds real runs"
)]

mod support;

use correxxt_inventory::errors::expand;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use support::oracle::locate;

/// One route the search covers, as a directory holding the required file and
/// the answer that directory's copy gives.
struct Route {
    /// The subdirectory the file is written into, `None` for the row where it
    /// is written nowhere.
    holder: Option<&'static str>,
    /// What the crate and the oracle must both print, or the empty string for
    /// the row where neither finds a file.
    answer: &'static str,
}

/// The four routes, the precedence between them, and the refusal when none
/// holds the file.
const ROUTES: &[(&str, Route)] = &[
    (
        "progdir",
        Route {
            holder: Some("prog"),
            answer: "program directory",
        },
    ),
    (
        "cwd",
        Route {
            holder: Some("cwd"),
            answer: "current directory",
        },
    ),
    (
        "rexxpath",
        Route {
            holder: Some("rexxpath"),
            answer: "REXX_PATH",
        },
    ),
    (
        "syspath",
        Route {
            holder: Some("syspath"),
            answer: "PATH",
        },
    ),
    (
        "none",
        Route {
            holder: None,
            answer: "",
        },
    ),
];

/// What stays on `PATH` behind the directory each row plants its file in.
const SHELL_PATH: &str = "/bin:/usr/bin";

/// A directory of this run's own, so that a stale copy of the required file
/// from an earlier run cannot answer a route this one meant to leave empty.
fn fresh_root(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_nanos();
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("requires-{name}-{}-{nanos}", std::process::id()));
    for sub in ["prog", "cwd", "rexxpath", "syspath"] {
        let dir = root.join(sub);
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
    }
    root
}

/// Runs `rexx` on `path` from `cwd` with `environment` set, the same three
/// descriptors the oracle side answers with.
fn run_rust_in(path: &Path, cwd: &Path, environment: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rexx"));
    command.arg(path).current_dir(cwd);
    for (name, value) in environment {
        command.env(name, value);
    }
    let output = command
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn rexx for {}: {e}", path.display()));
    (
        output.stdout,
        output.stderr,
        output.status.code().unwrap_or(-1),
    )
}

/// Each of the four routes finds the required file on its own, the first of
/// them wins when all four hold a copy, and a name no route holds is the
/// oracle's own 43.901 rather than anything quieter.
#[test]
fn each_of_the_four_search_routes_finds_the_required_file() {
    let oracle = locate();
    for (name, route) in ROUTES {
        let root = fresh_root(name);
        let program = root.join("prog/main.rex");
        fs::write(&program, b"say route()\n::requires 'reqlib'\n")
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", program.display()));
        if let Some(holder) = route.holder {
            let file = root.join(holder).join("reqlib.cls");
            fs::write(
                &file,
                format!("::routine route public\n  return '{}'\n", route.answer),
            )
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
        }
        let program = fs::canonicalize(&program)
            .unwrap_or_else(|e| panic!("cannot resolve {}: {e}", program.display()));
        let cwd = root.join("cwd");
        let environment = [
            ("REXX_PATH", root.join("rexxpath").display().to_string()),
            (
                "PATH",
                format!("{}:{SHELL_PATH}", root.join("syspath").display()),
            ),
        ];
        let environment: Vec<(&str, &str)> = environment
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();

        let cpp = oracle.run_in(&program, &cwd, &environment);
        let (stdout, stderr, exit_code) = run_rust_in(&program, &cwd, &environment);
        assert_eq!(
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&cpp.stdout),
            "route {name}: stdout differs from the oracle"
        );
        // Only the code of an error is compared, not its text
        // (`r[conv.error.text]`).
        assert_eq!(
            String::from_utf8_lossy(&support::error_text::cut_error_texts(&stderr)),
            String::from_utf8_lossy(&support::error_text::cut_error_texts(&cpp.stderr)),
            "route {name}: stderr differs from the oracle"
        );
        assert_eq!(
            exit_code,
            cpp.exit_code(),
            "route {name}: exit status differs from the oracle"
        );
        match route.holder {
            Some(_) => assert_eq!(
                String::from_utf8_lossy(&stdout),
                format!("{}\n", route.answer),
                "route {name}: the file the search found is not the one this row planted"
            ),
            None => {
                assert_eq!(exit_code, 213, "route {name}: exit status");
                assert!(
                    String::from_utf8_lossy(&stderr)
                        .contains(&expand("Error 43.901:  ⟨43.901¦reqlib⟩")),
                    "route {name}: stderr {:?}",
                    String::from_utf8_lossy(&stderr)
                );
            }
        }
    }
}

/// With every route holding a copy, the requiring program's own directory is
/// the one that answers.
#[test]
fn the_earliest_route_wins_when_every_one_of_them_holds_a_copy() {
    let oracle = locate();
    let root = fresh_root("all");
    let program = root.join("prog/main.rex");
    fs::write(&program, b"say route()\n::requires 'reqlib'\n")
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", program.display()));
    for (_, route) in ROUTES {
        let Some(holder) = route.holder else { continue };
        let file = root.join(holder).join("reqlib.cls");
        fs::write(
            &file,
            format!("::routine route public\n  return '{}'\n", route.answer),
        )
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    }
    let program = fs::canonicalize(&program)
        .unwrap_or_else(|e| panic!("cannot resolve {}: {e}", program.display()));
    let cwd = root.join("cwd");
    let environment = [
        ("REXX_PATH", root.join("rexxpath").display().to_string()),
        (
            "PATH",
            format!("{}:{SHELL_PATH}", root.join("syspath").display()),
        ),
    ];
    let environment: Vec<(&str, &str)> = environment
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();

    let cpp = oracle.run_in(&program, &cwd, &environment);
    let (stdout, stderr, exit_code) = run_rust_in(&program, &cwd, &environment);
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&cpp.stdout),
        "stdout differs from the oracle"
    );
    // Only the code of an error is compared, not its text
    // (`r[conv.error.text]`).
    assert_eq!(
        String::from_utf8_lossy(&support::error_text::cut_error_texts(&stderr)),
        String::from_utf8_lossy(&support::error_text::cut_error_texts(&cpp.stderr)),
        "stderr differs from the oracle"
    );
    assert_eq!(
        exit_code,
        cpp.exit_code(),
        "exit status differs from the oracle"
    );
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        "program directory\n",
        "the requiring program's own directory did not win"
    );
}

/// A shipped package that requires another one finds the shipped one before a
/// file of that name on any route, as in an installation where the two stand
/// side by side. The program's own `::REQUIRES` finds the file, and what was
/// loaded under the name before is answered to either. The example of
/// `r[pkg.index.available]` runs the first case on the oracle.
#[test]
fn a_shipped_package_finds_another_before_a_file_on_a_route() {
    let root = fresh_root("shipped");
    for route in ["prog", "cwd", "rexxpath", "syspath"] {
        let file = root.join(route).join("mime.cls");
        fs::write(&file, "say 'the file'\n::class stray public\n")
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    }
    let rexx_path = root.join("rexxpath").display().to_string();
    let path = format!("{}:{SHELL_PATH}", root.join("syspath").display());
    let environment = [("REXX_PATH", &*rexx_path), ("PATH", &*path)];
    let program = root.join("prog/main.rex");
    for (name, body, answer) in [
        ("requires", "::requires 'smtp.cls'\n", ""),
        (
            "loadPackage",
            ".smtp~package~loadPackage('mime')\n::requires 'smtp.cls'\n",
            "",
        ),
        ("the program's own", "::requires 'mime.cls'\n", "the file\n"),
        (
            "the file first",
            "::requires 'mime.cls'\n::requires 'smtp.cls'\n",
            "the file\n",
        ),
        (
            "the shipped package first",
            "::requires 'smtp.cls'\n::requires 'mime.cls'\n",
            "",
        ),
    ] {
        fs::write(&program, body)
            .unwrap_or_else(|e| panic!("cannot write {}: {e}", program.display()));
        let (stdout, stderr, exit_code) = run_rust_in(&program, &root.join("cwd"), &environment);
        assert_eq!(
            (&*String::from_utf8_lossy(&stdout), exit_code),
            (answer, 0),
            "{name}: {}",
            String::from_utf8_lossy(&stderr)
        );
    }
}

/// A `::REQUIRES` chain that returns to a package whose own directives are
/// still installing is the oracle's 98.952, with one clause echo per level.
#[test]
fn a_requires_cycle_is_the_oracles_own_report() {
    let oracle = locate();
    let root = fresh_root("cycle");
    let dir = root.join("prog");
    for (name, body) in [
        ("main.rex", "say 'main'\n::requires 'a.rex'\n"),
        ("a.rex", "say 'a'\n::requires 'b.rex'\n"),
        ("b.rex", "say 'b'\n::requires 'a.rex'\n"),
    ] {
        let file = dir.join(name);
        fs::write(&file, body).unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    }
    let program = fs::canonicalize(dir.join("main.rex"))
        .unwrap_or_else(|e| panic!("cannot resolve the cycle's entry program: {e}"));

    let cpp = oracle.run_in(&program, &dir, &[]);
    let (stdout, stderr, exit_code) = run_rust_in(&program, &dir, &[]);
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&cpp.stdout),
        "stdout differs from the oracle"
    );
    // Only the code of an error is compared, not its text
    // (`r[conv.error.text]`).
    assert_eq!(
        String::from_utf8_lossy(&support::error_text::cut_error_texts(&stderr)),
        String::from_utf8_lossy(&support::error_text::cut_error_texts(&cpp.stderr)),
        "stderr differs from the oracle"
    );
    assert_eq!(
        exit_code,
        cpp.exit_code(),
        "exit status differs from the oracle"
    );
    let stderr = String::from_utf8_lossy(&stderr).into_owned();
    assert_eq!(
        exit_code,
        158,
        "the cycle did not raise: stdout {:?} stderr {stderr:?}",
        String::from_utf8_lossy(&stdout)
    );
    assert_eq!(
        stderr.matches("*-* ::requires").count(),
        3,
        "one clause echo per level of the chain: {stderr}"
    );
    assert!(
        stderr.contains(&expand(&format!(
            "Error 98.952:  ⟨98.952¦{}/a.rex⟩",
            dir.display()
        ))),
        "the report does not name the file the cycle closed on: {stderr}"
    );
}

/// `::OPTIONS NOPROLOG` suppresses the leading code section of a required
/// file and leaves its directives installed, and does nothing at all to a
/// file run as the program.
#[test]
fn noprolog_suppresses_a_required_files_prologue_and_not_a_programs_own() {
    let oracle = locate();
    let root = fresh_root("noprolog");
    let dir = root.join("prog");
    let required = dir.join("quiet.rex");
    fs::write(
        &required,
        "say 'the prologue ran'\n\
         ::options noprolog\n\
         ::routine reachable public\n  return 'the directives installed'\n",
    )
    .unwrap_or_else(|e| panic!("cannot write {}: {e}", required.display()));
    let program = dir.join("main.rex");
    fs::write(&program, "say reachable()\n::requires 'quiet.rex'\n")
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", program.display()));

    for (label, path) in [("required", &required), ("program", &program)] {
        let path = fs::canonicalize(path)
            .unwrap_or_else(|e| panic!("cannot resolve {}: {e}", path.display()));
        let cpp = oracle.run_in(&path, &dir, &[]);
        let (stdout, stderr, exit_code) = run_rust_in(&path, &dir, &[]);
        assert_eq!(
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&cpp.stdout),
            "{label}: stdout differs from the oracle"
        );
        // Only the code of an error is compared, not its text
        // (`r[conv.error.text]`).
        assert_eq!(
            String::from_utf8_lossy(&support::error_text::cut_error_texts(&stderr)),
            String::from_utf8_lossy(&support::error_text::cut_error_texts(&cpp.stderr)),
            "{label}: stderr differs from the oracle"
        );
        assert_eq!(
            exit_code,
            cpp.exit_code(),
            "{label}: exit status differs from the oracle"
        );
    }

    let (stdout, _, _) = run_rust_in(
        &fs::canonicalize(&program).expect("the requiring program resolves"),
        &dir,
        &[],
    );
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        "the directives installed\n",
        "the required file's prologue ran, or its directives did not install"
    );
    let (stdout, _, _) = run_rust_in(
        &fs::canonicalize(&required).expect("the required file resolves"),
        &dir,
        &[],
    );
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        "the prologue ran\n",
        "the keyword suppressed the leading section of the program itself"
    );
}

/// A program that starts `T` on a load of `prologue`, written to a fresh
/// directory as `slow.rex`, loads the same file itself while its prologue
/// runs, and prints the log the prologue, the loads and `extra`'s classes
/// append to. `load` is the load's expression, with `PATH` for the file's
/// path. Run on virtual time under the simulation's first schedule.
fn second_load(name: &str, prologue: &str, load: &str, extra: &str) -> correxxt::Outcome {
    let dir = fresh_root(name).join("prog");
    let file = dir.join("slow.rex");
    fs::write(&file, prologue).unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    let load = load.replace("PATH", &format!("'{}'", file.display()));
    let source = format!(
        ".local~log = .array~new\n\
         t = .loader~new~start('go', 'T')\n\
         call SysSleep 0.3\n\
         p = .loader~new~go('main')\n\
         signal on syntax name raised\n\
         r = t~result\n\
         say 'same' (p == r)\n\
         say .local~log~makeString('l', ' | ')\n\
         exit\n\
         raised: say 'T raised' condition('o')~code\n\
         say .local~log~makeString('l', ' | ')\n\
         exit\n\
         ::class loader\n\
         ::method go\n\
         \x20 use arg who\n\
         \x20 if who = 'T' then p = .Package~new(PATH_T)\n\
         \x20 else p = {load}\n\
         \x20 .local~log~append(who 'answered')\n\
         \x20 return p\n\
         {extra}"
    )
    .replace("PATH_T", &format!("'{}'", file.display()));
    let invocation = correxxt::Invocation::none()
        .with_deadline(std::time::Duration::from_secs(60))
        .with_switch_mode(correxxt::SwitchMode::Sim(
            correxxt::SimConfig::parse("sim:1").expect("a sim spec"),
        ));
    let program = dir.join("main.rex");
    correxxt::run_program(&program.to_string_lossy(), source.into_bytes(), invocation)
}

/// A prologue that sleeps a second between two lines of the log.
const SLOW_PROLOGUE: &str = ".local~log~append('prologue starts')\n\
    call SysSleep 1\n\
    .local~log~append('prologue ends')\n";

/// `second_load`'s output, its exit code checked.
fn second_load_output(name: &str, prologue: &str, load: &str, extra: &str) -> String {
    let run = second_load(name, prologue, load, extra);
    assert_eq!(
        run.exit_code,
        0,
        "{name}: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

/// A load by `Package~new` of a file whose prologue another activity runs
/// waits until the prologue ends, and answers the same package
/// (`r[env.search.required]`), as ooRexx does.
#[test]
fn package_new_waits_for_a_prologue_another_activity_runs() {
    assert_eq!(
        second_load_output("wait-new", SLOW_PROLOGUE, ".Package~new(PATH)", ""),
        "same 1\nprologue starts | prologue ends | T answered | main answered\n"
    );
}

/// `loadPackage` waits as `Package~new` does.
#[test]
fn load_package_waits_for_a_prologue_another_activity_runs() {
    assert_eq!(
        second_load_output(
            "wait-loadpackage",
            SLOW_PROLOGUE,
            ".context~package~loadPackage(PATH)",
            ""
        ),
        "same 1\nprologue starts | prologue ends | T answered | main answered\n"
    );
}

/// A load that waited for a prologue that raised answers the package, as an
/// earlier load of a package that failed in its prologue is answered, and
/// does not run the prologue again.
#[test]
fn a_load_that_waited_for_a_prologue_that_raised_answers_the_package() {
    let prologue = ".local~log~append('prologue starts')\n\
        call SysSleep 1\n\
        .local~log~append('prologue raises')\n\
        x = 1 + 'a'\n";
    let out = second_load_output("wait-raised", prologue, ".Package~new(PATH)~class~id", "");
    assert_eq!(
        out,
        "T raised 41.1\nprologue starts | prologue raises | main answered\n"
    );
}

/// A subclass of `Package` makes the package its instance and sends it
/// `INIT` once the prologue it waited for has ended, not before: the
/// package is the other activity's too.
#[test]
fn a_waiting_package_subclass_takes_the_package_after_the_prologue() {
    let out = second_load_output(
        "wait-subclass",
        SLOW_PROLOGUE,
        ".mypkg~new(PATH, , 'x')",
        "::class mypkg subclass package\n\
         ::method init\n\
         \x20 .local~log~append('init' arg() arg(1))\n",
    );
    assert_eq!(
        out,
        "same 1\nprologue starts | prologue ends | T answered | init 1 x | main answered\n"
    );
}

/// A load whose wait for a prologue would close a ring of waits is refused
/// with 98.905 (`r[conc.locks.deadlock]`), as ooRexx refuses it: the
/// prologue waits for a guard lock that the loading activity holds. The
/// prologue then goes on, and the load that ran it answers.
#[test]
fn a_load_that_would_close_a_ring_of_waits_raises_98_905() {
    assert_eq!(
        ring_output("wait-ring", ".Package~new(PATH)"),
        "W holds | prologue starts | prologue pokes | W raised 98.905 | poked | prologue ends | \
         main answered\n"
    );
}

/// The installation of a `::REQUIRES` whose wait for a prologue would close
/// a ring of waits is refused with 98.905 as a load by `Package~new` is,
/// before it would wait pinned.
#[test]
fn a_requires_that_would_close_a_ring_of_waits_raises_98_905() {
    assert_eq!(
        ring_output(
            "wait-ring-requires",
            ".Package~new('src', '::requires \"' || PATH || '\"')"
        ),
        "W holds | prologue starts | prologue pokes | W raised 98.905 | poked | prologue ends | \
         main answered\n"
    );
}

/// The output of a program whose prologue, run by the main program's load,
/// waits for a guard lock that activity `W` holds while `W` loads the same
/// file by `w_load`, with `PATH` for the file's path.
fn ring_output(name: &str, w_load: &str) -> String {
    let dir = fresh_root(name).join("prog");
    let file = dir.join("ring.rex");
    fs::write(
        &file,
        ".local~log~append('prologue starts')\n\
         call SysSleep 0.3\n\
         .local~log~append('prologue pokes')\n\
         .local~o~poke\n\
         .local~log~append('prologue ends')\n",
    )
    .unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    let source = ".local~log = .array~new\n\
         .local~o = .obj~new\n\
         m = .local~o~start('hold')\n\
         call SysSleep 0.1\n\
         p = .Package~new(PATH)\n\
         .local~log~append('main answered')\n\
         r = m~result\n\
         say .local~log~makeString('l', ' | ')\n\
         ::class obj\n\
         ::method hold\n\
         \x20 .local~log~append('W holds')\n\
         \x20 call SysSleep 0.6\n\
         \x20 signal on syntax name refused\n\
         \x20 p = W_LOAD\n\
         \x20 .local~log~append('W answered')\n\
         \x20 return p\n\
         refused:\n\
         \x20 .local~log~append('W raised' condition('o')~code)\n\
         \x20 return .nil\n\
         ::method poke\n\
         \x20 .local~log~append('poked')\n"
        .replace("W_LOAD", w_load)
        .replace("PATH", &format!("'{}'", file.display()));
    let invocation = correxxt::Invocation::none()
        .with_deadline(std::time::Duration::from_secs(60))
        .with_switch_mode(correxxt::SwitchMode::Sim(
            correxxt::SimConfig::parse("sim:1").expect("a sim spec"),
        ));
    let program = dir.join("main.rex");
    let run = correxxt::run_program(&program.to_string_lossy(), source.into_bytes(), invocation);
    assert_eq!(
        run.exit_code,
        0,
        "{name}: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

/// A load inside INTERPRET of a file whose prologue another activity runs
/// waits as one outside does, and the prologue goes on meanwhile.
// spec: env.search.required, conc.activities.waiting
#[test]
fn a_load_inside_interpret_waits_for_a_prologue_another_activity_runs() {
    assert_eq!(
        second_load_output(
            "nested-interpret",
            SLOW_PROLOGUE,
            "viainterpret(PATH)",
            "::routine viainterpret\n\
             \x20 interpret 'return .Package~new(arg(1))'\n",
        ),
        "same 1\nprologue starts | prologue ends | T answered | main answered\n"
    );
}

/// A load inside another package's prologue of a file whose prologue
/// another activity runs waits too. The load answers the package around it.
// spec: env.search.required, conc.activities.waiting
#[test]
fn a_load_inside_a_prologue_waits_for_a_prologue_another_activity_runs() {
    assert_eq!(
        second_load_output(
            "nested-prologue",
            SLOW_PROLOGUE,
            "viaprologue(PATH)",
            "::routine viaprologue\n\
             \x20 .local~slow = arg(1)\n\
             \x20 return .Package~new('inner', 'q = .Package~new(.local~slow)')\n",
        ),
        "same 0\nprologue starts | prologue ends | T answered | main answered\n"
    );
}

/// The installation of a `::REQUIRES` of a file whose prologue another
/// activity runs finds the package already cached and waits there.
// spec: env.search.required, conc.activities.waiting
#[test]
fn a_requires_waits_for_a_prologue_another_activity_runs() {
    assert_eq!(
        second_load_output(
            "nested-requires",
            SLOW_PROLOGUE,
            "viarequires(PATH)",
            "::routine viarequires\n\
             \x20 return .Package~new('src', '::requires \"' || arg(1) || '\"')\n",
        ),
        "same 0\nprologue starts | prologue ends | T answered | main answered\n"
    );
}

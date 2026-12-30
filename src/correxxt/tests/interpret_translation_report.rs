//! The report of an `INTERPRET` string that does not translate, which is
//! written to stderr and so is out of reach of a specification example.

#[path = "support/run_dir.rs"]
mod run_dir;

use correxxt::{Invocation, run_program};

/// spec: instr.interpret.error
///
/// The major line of an `INTERPRET` string's translation error names the
/// code running the `INTERPRET`, as it names that code's own clauses: in a
/// method built from strings, the method's name, not the program that made
/// it.
#[test]
fn an_interpret_translation_error_in_a_method_names_the_method() {
    let outcome = run_program(
        "/maker.rex",
        concat!(
            "o = .worker~new(.method~new('run', 'say \"start\"; interpret \"x = 1; reply 5\"'))\n",
            "say o~run\n",
            "::class worker\n",
            "::method init\n",
            "  use arg code\n",
            "  self~setMethod('RUN', code)\n",
        )
        .as_bytes()
        .to_vec(),
        Invocation::none(),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("Error 99 running run line 1:")),
        "{stderr}"
    );
}

/// spec: instr.interpret.error
///
/// The same in a routine of a package that `::REQUIRES` loaded: the major
/// line names that package, not the program that required it.
#[test]
fn an_interpret_translation_error_in_a_required_package_names_the_package() {
    let dir = run_dir::fresh("interpret-report");
    std::fs::write(dir.join("main.rex"), "call r\n::requires 'pkg.rex'\n")
        .expect("the program is writable");
    std::fs::write(
        dir.join("pkg.rex"),
        "::routine r public\n  say 'in r'\n  interpret 'reply 5'\n",
    )
    .expect("the package is writable");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg("main.rex")
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the run spawns");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line.starts_with("Error 99 running ") && line.contains("pkg.rex line 3:")),
        "{stderr}"
    );
}

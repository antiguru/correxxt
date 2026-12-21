//! Exercise the actual rexx-ir CLI; the default dump remains separate.

use std::path::Path;
use std::process::{Command, Output};

fn dump(file: &str, arguments: &[&str]) -> Output {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/primitive_loop_dump")
        .join(file);
    Command::new(env!("CARGO_BIN_EXE_rexx-ir"))
        .arg(file)
        .args(arguments)
        .output()
        .expect("run rexx-ir")
}

#[test]
fn explicit_primitive_option_records_rexx_locations_and_guarded_arithmetic() {
    let output = dump("sum.rex", &["--primitive-loops"]);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("diagnostic in UTF-8");
    for expected in [
        "diagnostic only",
        "loop instruction=1 line=2: verified diagnostic graph",
        "host assumptions (not proved)",
        "local TOTAL ->",
        "control=I initial=1 upper=5 step=2",
        "site 0: instruction=1 line=2",
        "site 1: instruction=2 line=3",
        "site 2: instruction=3 line=4",
        "site 3: instruction=4 line=5",
        "Add {",
        "Branch {",
        "Resume {",
        "stock owns the next clause's checkpoint",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }

    // Only the initialized header, committed assignment and latch observe
    // a source site. Neither a bailout nor normal host re-entry observes it.
    assert_eq!(text.matches("checkpoint=Some").count(), 3, "{text}");
    let lines: Vec<_> = text.lines().collect();
    for pair in lines
        .windows(2)
        .filter(|pair| pair[1].trim_start().starts_with("Resume {"))
    {
        assert!(pair[0].ends_with("checkpoint=None"), "{pair:?}");
    }

    let stock = dump("sum.rex", &[]);
    assert!(stock.status.success(), "{stock:?}");
    let text = String::from_utf8(stock.stdout).expect("stock dump in UTF-8");
    assert!(text.contains("LoopNext"), "{text}");
    assert!(!text.contains("Primitive loops"), "{text}");
}

#[test]
fn unsupported_forms_explain_the_refusal_instead_of_emitting_a_kernel() {
    let output = dump("rejected.rex", &["--primitive-loops"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).expect("diagnostic in UTF-8");
    for reason in [
        "WHILE/UNTIL or handlers require baseline execution",
        "assignment target is not a simple local",
        "body writes the control variable",
        "expression needs baseline evaluation",
        "possible final control value does not fit nine digits",
        "a distinct LABEL requires baseline execution",
    ] {
        assert!(text.contains(reason), "missing {reason:?} in:\n{text}");
    }
    assert_eq!(text.matches("rejected:").count(), 6, "{text}");
    assert!(!text.contains("verified diagnostic graph"), "{text}");
}

#[test]
fn primitive_option_is_not_combined_with_a_trace_setting() {
    let output = dump("sum.rex", &["--primitive-loops", "i"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("rexx-ir FILE --primitive-loops"),
        "{output:?}"
    );
}

//! Run the bridge through the real launcher with the paired C API build.
#![cfg(feature = "primitive-bridge")]

use std::path::Path;
use std::process::{Command, Output};

fn run(file: &str, mode: Option<&str>) -> Output {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/primitive_bridge")
        .join(file);
    let mut command = Command::new(env!("CARGO_BIN_EXE_rexx"));
    command.arg(fixture).env_remove("CORREXXT_PRIMITIVE_BRIDGE");
    if let Some(mode) = mode {
        command.env("CORREXXT_PRIMITIVE_BRIDGE", mode);
    }
    let output = command.output().expect("run paired rexx executable");
    assert!(output.status.success(), "{output:?}");
    output
}

#[test]
fn a_miss_in_the_second_clause_does_not_replay_the_first_write() {
    let stock = run("commit-once.rex", None);
    let counted = run("commit-once.rex", Some("count"));
    assert_eq!(stock.stdout, b"1 5 NOVALUE\n");
    assert_eq!(counted.stdout, stock.stdout);
    assert!(stock.stderr.is_empty());
    assert_eq!(
        counted.stderr,
        b"primitive-bridge: commit instruction=3\nprimitive-bridge: decline instruction=4\n"
    );
}

#[test]
fn opt_in_arithmetic_and_numeric_setting_fallback_agree() {
    let stock = run("arithmetic.rex", None);
    let enabled = run("arithmetic.rex", Some("1"));
    let counted = run("arithmetic.rex", Some("count"));
    assert_eq!(stock.stdout, b"7 14 7 4 17 17\n1.0E+2 3\n");
    assert_eq!(enabled.stdout, stock.stdout);
    assert_eq!(enabled.stderr, stock.stderr);
    assert_eq!(counted.stdout, stock.stdout);
    let report = String::from_utf8_lossy(&counted.stderr);
    assert_eq!(
        report.matches("primitive-bridge: commit ").count(),
        15,
        "{report}"
    );
    assert_eq!(
        report.matches("primitive-bridge: decline ").count(),
        2,
        "{report}"
    );
}

#[test]
fn live_intermediate_trace_keeps_the_canonical_transcript() {
    let stock = run("tracing.rex", None);
    let enabled = run("tracing.rex", Some("1"));
    let counted = run("tracing.rex", Some("count"));
    assert_eq!(stock.stdout, b"3 6\n");
    assert!(
        String::from_utf8_lossy(&stock.stderr).contains(">O>"),
        "{stock:?}"
    );
    assert_eq!(enabled.stdout, stock.stdout);
    assert_eq!(enabled.stderr, stock.stderr);
    assert_eq!(counted.stdout, stock.stdout);
    let report = String::from_utf8_lossy(&counted.stderr);
    assert!(!report.contains("primitive-bridge: commit"), "{report}");
    let without_diagnostic = report
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("primitive-bridge: "))
        .collect::<String>();
    assert_eq!(without_diagnostic.as_bytes(), stock.stderr);
}

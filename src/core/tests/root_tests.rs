//! That CI runs every test that needs root: such a test is ignored, so a run without root reports
//! it as skipped, and only the steps of CI that ask for it by its module run it (`docs/ci.md`,
//! Tests that need root).

#[path = "support/sources.rs"]
mod sources;

use sources::{code_of, rust_files, workspace_root};

/// The filter by which each step of CI selects the tests that need root.
const FILTER: &str = "-E 'package(correxxt) & test(/(^|::)needs_root::/)'";

/// The lines of `text`, counted from 1, that ignore a test for want of root outside a module
/// `needs_root`. The module ends at the first brace as far in as its `mod`, which `rustfmt` makes
/// the one that closes it.
fn root_tests_outside_the_module(text: &str) -> Vec<usize> {
    let mut end_of_module = None;
    let mut found = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        let code = code_of(line);
        if let Some(end) = &end_of_module {
            if line == end {
                end_of_module = None;
            }
        } else if let Some(indent) = code.strip_suffix("mod needs_root {") {
            end_of_module = Some(format!("{indent}}}"));
        } else if code
            .split_once("ignore = ")
            .is_some_and(|(_, reason)| reason.to_lowercase().contains("root"))
        {
            found.push(number);
        }
    }
    found
}

#[test]
fn a_root_test_outside_the_module_is_found() {
    let test = |indent: &str| {
        format!("{indent}#[ignore = \"needs root\"]\n{indent}fn t() {{\n{indent}}}\n")
    };
    let module = format!("mod needs_root {{\n{}}}\n", test("    "));
    assert_eq!(root_tests_outside_the_module(&test("")), [1]);
    assert_eq!(root_tests_outside_the_module(&module), []);
    assert_eq!(
        root_tests_outside_the_module(&format!("{module}{}", test(""))),
        [6]
    );
    assert_eq!(
        root_tests_outside_the_module("#[ignore = \"takes a minute\"]\n"),
        []
    );
}

/// Every test ignored for want of root is in a module `needs_root` of the package `correxxt`, which
/// is what the filter selects, and both workflows use that filter.
#[test]
fn ci_selects_every_test_that_needs_root() {
    let read = |path: &std::path::Path| {
        std::fs::read_to_string(workspace_root().join(path)).expect("a readable file")
    };
    let missed: Vec<String> = rust_files()
        .into_iter()
        .filter(|path| !path.ends_with("core/tests/root_tests.rs"))
        .flat_map(|path| {
            let text = read(&path);
            let lines = if path.starts_with("src/correxxt") {
                root_tests_outside_the_module(&text)
            } else {
                root_tests_outside_the_module(&text.replace("mod needs_root {", ""))
            };
            lines
                .into_iter()
                .map(move |line| format!("{}:{line}", path.display()))
        })
        .collect();
    assert_eq!(
        missed,
        Vec::<String>::new(),
        "CI never runs these tests: move each into a module `needs_root` of the package `correxxt`"
    );
    for workflow in ["macos-nightly.yml", "test.yml"] {
        let path = std::path::Path::new(".github/workflows").join(workflow);
        assert!(read(&path).contains(FILTER), "{workflow} runs {FILTER}");
    }
}

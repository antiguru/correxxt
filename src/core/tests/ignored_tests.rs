//! That no ignored test is one that nobody runs. A test run reports an ignored test as skipped and
//! no more, so each one gives a reason of a known kind, and the tests that need root are where the
//! steps of CI look for them (`docs/ci.md`, Tests that need root).

#[path = "support/sources.rs"]
mod sources;

use sources::{code_of, rust_files, workspace_root};

/// The filter by which each step of CI selects the tests that need root.
const FILTER: &str = "-E 'package(correxxt) & test(/(^|::)needs_root::/)'";

/// How the reason of an ignored test outside a module `needs_root` starts, one line for each kind.
const KINDS: &[&str] = &[
    // Not a test of its own: another test starts it as a process.
    "a child of ",
    "run only by demonstrate_the_report_reaches_a_plain_cargo_test, ",
    "the child half of a test, run by ",
    "the client half of ",
    "the starter of tests that ",
    // A job of CI asks for it.
    "a hundred runs; CI runs it with ",
    "two hundred runs; CI runs it with ",
    "run by the jit-eager job, ",
    // Ignored under Miri alone, which cannot run it or would measure something else.
    "native thread stack size is not a Miri measurement",
    "opens the running image",
    "spawns a process",
    // Run by hand.
    "allocates ",
    "most of 8 GB; run alone ",
    "bounded SysFileTree diagnosis, run explicitly ",
    "shows the open wait of #1752 case 1",
];

/// The reason with which the attribute on the line `code` ignores a test, up to the end of the line
/// where it goes on; empty for an attribute without one.
fn reason_to_ignore(code: &str) -> Option<&str> {
    let code = code.trim();
    if !(code.starts_with("#[") || code.starts_with("ignore = ") || code == "ignore") {
        return None;
    }
    // Every second part is the content of a string.
    let parts: Vec<&str> = code.split('"').collect();
    for (at, part) in parts.iter().enumerate().step_by(2) {
        if part.ends_with("ignore = ") {
            return parts.get(at + 1).copied();
        }
        if part
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|word| word == "ignore")
        {
            return Some("");
        }
    }
    None
}

/// The kind of `reason`, where it is a known one. A reason that names root has none, since the test
/// belongs in a module `needs_root`.
fn kind_of(reason: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .copied()
        .find(|kind| reason.starts_with(kind))
        .filter(|_| !reason.to_lowercase().contains("root"))
}

/// The tests of `text` ignored outside a module `needs_root`: the line of each, counted from 1, and
/// its reason. The module ends at the first brace as far in as its `mod`, which `rustfmt` makes the
/// one that closes it.
fn ignored_outside_the_module(text: &str) -> Vec<(usize, &str)> {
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
        } else if let Some(reason) = reason_to_ignore(code) {
            found.push((number, reason));
        }
    }
    found
}

#[test]
fn an_ignored_test_is_found_with_its_reason() {
    for (line, reason) in [
        ("#[ignore]", Some("")),
        ("    #[test] #[ignore]", Some("")),
        ("#[ignore = \"slow\"]", Some("slow")),
        ("#[ignore = \"slow, \\", Some("slow, \\")),
        ("#[cfg_attr(miri, ignore)]", Some("")),
        ("#[cfg_attr(unix, ignore = \"slow\")]", Some("slow")),
        ("#[cfg_attr(target_os = \"linux\", ignore)]", Some("")),
        (
            "#[cfg_attr(target_os = \"linux\", ignore = \"slow\")]",
            Some("slow"),
        ),
        ("    ignore = \"slow\"", Some("slow")),
        ("    ignore", Some("")),
        ("#[expect(unused, reason = \"we ignore it\")]", None),
        ("let ignore = 1;", None),
    ] {
        assert_eq!(reason_to_ignore(line), reason, "{line}");
    }
    let module = "mod needs_root {\n    #[ignore = \"in\"]\n    fn t() {\n    }\n}\n";
    assert_eq!(ignored_outside_the_module(module), []);
    assert_eq!(
        ignored_outside_the_module(&format!("{module}#[ignore = \"out\"]\n")),
        [(6, "out")]
    );
}

#[test]
fn a_reason_that_names_root_is_of_no_kind() {
    assert_eq!(kind_of("a child of another_test"), Some("a child of "));
    assert_eq!(kind_of("a child of a test, run as Root"), None);
    assert_eq!(kind_of("needs the superuser"), None);
    assert_eq!(kind_of(""), None);
}

/// Each ignored test is in a module `needs_root` of the package `correxxt`, which is what the
/// filter selects, or gives a reason of a known kind; each kind has a test; and both workflows use
/// the filter.
#[test]
fn every_ignored_test_is_one_that_somebody_runs() {
    let read = |path: &std::path::Path| {
        std::fs::read_to_string(workspace_root().join(path)).expect("a readable file")
    };
    let mut unknown = Vec::new();
    let mut unused = KINDS.to_vec();
    for path in rust_files() {
        let mut text = read(&path);
        if !path.starts_with("src/correxxt") {
            // The filter doesn't select such a module in another package.
            text = text.replace("mod needs_root {", "");
        }
        for (line, reason) in ignored_outside_the_module(&text) {
            match kind_of(reason) {
                Some(kind) => unused.retain(|other| *other != kind),
                None => unknown.push(format!("{}:{line}: {reason:?}", path.display())),
            }
        }
    }
    assert_eq!(
        unknown,
        Vec::<String>::new(),
        "nobody may run these ignored tests: move one that needs root into a module `needs_root` of \
         the package `correxxt`, and add the kind of any other to `KINDS`"
    );
    assert_eq!(
        unused,
        Vec::<&str>::new(),
        "no ignored test is of these kinds"
    );
    for workflow in ["macos-nightly.yml", "test.yml"] {
        let path = std::path::Path::new(".github/workflows").join(workflow);
        assert!(read(&path).contains(FILTER), "{workflow} runs {FILTER}");
    }
}

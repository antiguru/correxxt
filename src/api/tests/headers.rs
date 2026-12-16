// SPDX-License-Identifier: MIT OR Apache-2.0

//! The headers in `include/` hold what the Rust definitions generate.
//!
//! Run with `REXX_HEADERS_REFRESH=1` to write the generated sections into the
//! files instead of comparing; the hand-written text around them is kept.

use correxxt_api::header::{ErrorRow, files, sections, splice};
use correxxt_upstream::errors::Table;
use std::path::PathBuf;

/// The repository's `include/` directory.
fn include_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../include")
}

/// The error table, from which `oorexxerrors.h` is written.
fn error_table() -> Table {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../inventory/data/errors.tsv");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Table::from_tsv(&text)
}

/// **Every header's generated sections are what the Rust definitions give**:
/// each file under `include/` that has generated sections equals itself with
/// those sections rendered afresh.
#[test]
fn headers_are_current() {
    let refresh = std::env::var_os("REXX_HEADERS_REFRESH").is_some_and(|v| v == "1");
    let table = error_table();
    let errors: Vec<ErrorRow<'_>> = table
        .rows
        .iter()
        .map(|row| ErrorRow {
            major: row.major,
            sub: row.sub,
            symbol: &row.symbol,
        })
        .collect();
    let all = sections(&errors);
    let mut stale = Vec::new();
    for file in files() {
        let path = include_dir().join(&file);
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mine: Vec<(&str, &str)> = all
            .iter()
            .filter(|section| section.file == file)
            .map(|section| (section.name, section.text.as_str()))
            .collect();
        let fresh = splice(&text, &mine).unwrap_or_else(|e| panic!("{file}: {e}"));
        if fresh != text {
            if refresh {
                std::fs::write(&path, fresh).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            } else {
                stale.push(file);
            }
        }
    }
    assert!(
        stale.is_empty(),
        "these headers differ from what the Rust definitions generate; rerun with \
         REXX_HEADERS_REFRESH=1 and read the diff: {stale:?}"
    );
}

/// Every interface table, each of its members and each C++ method of a
/// context carries a description into the header (#1131): a member added
/// without one is named here rather than written undocumented.
#[test]
fn every_interface_member_is_documented() {
    use correxxt_api::header::{CONTEXTS, TABLE_DOCS, TABLES, method_docs, methods};
    let blank = |docs: &[&str]| docs.iter().all(|line| line.trim().is_empty());
    let mut missing = Vec::new();
    for ((table, members), (docs, member_docs)) in TABLES.iter().zip(TABLE_DOCS) {
        if blank(docs) {
            missing.push((*table).to_string());
        }
        assert_eq!(members.len(), member_docs.len(), "{table}");
        for ((member, _), docs) in members.iter().zip(member_docs.iter()) {
            if blank(docs) {
                missing.push(format!("{table}.{member}"));
            }
        }
    }
    for (context, _) in CONTEXTS {
        for method in methods(context) {
            if blank(method_docs(context, &method)) {
                missing.push(format!("{context}::{}", method.signature()));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "these have no description: {missing:#?}"
    );
}

/// Every export a header declares carries a description into it (#1131).
#[test]
fn every_declared_export_is_documented() {
    use correxxt_api::exports::{Declared, EXPORTS};
    let missing: Vec<&str> = EXPORTS
        .iter()
        .filter(|export| export.declared != Declared::Nowhere)
        .filter(|export| export.docs.iter().all(|line| line.trim().is_empty()))
        .map(|export| export.name)
        .collect();
    assert!(missing.is_empty(), "these have no description: {missing:?}");
}

/// The first constant of each group of constants the headers document, in the order
/// `CONSTANT_DOCS` lists them. A new group of constants is added here too.
const CONSTANT_GROUPS: &[&str] = &[
    "RXCOMMAND",
    "RXENDLST",
    "RXFNCCAL",
    "RXEXIT_HANDLED",
    "RXSHV_OK",
    "RXSUBCOM_DROPPABLE",
    "RXEXIT_DROPPABLE",
    "RXFUNC_OK",
    "RXMACRO_OK",
    "RXQUEUE_FIFO",
    "RXAPI_OK",
    "RXARI_OK",
    "RXAUTOBUFLEN",
    "MAX_QUEUE_NAME_LENGTH",
    "RX_CB_OK",
    "INSTANCE_INTERFACE_VERSION_4_0_0",
    "REXX_INTERPRETER_4_0_0",
    "REXX_LANGUAGE_6_03",
    "REXX_OPTIONAL_ARGUMENT",
    "INITIAL_ADDRESS_ENVIRONMENT",
    "DIRECT_COMMAND_ENVIRONMENT",
    "REXX_ARGUMENT_TERMINATOR",
];

/// Each group of constants has its documentation, right before the `#define` of its first
/// constant in a header (#1131).
#[test]
fn every_constant_group_doc_is_written() {
    use correxxt_api::header::CONSTANT_DOCS;
    let documented: Vec<&str> = CONSTANT_DOCS.iter().map(|(name, _)| *name).collect();
    assert_eq!(documented, CONSTANT_GROUPS);
    let mut text = String::new();
    let mut dirs = vec![include_dir()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "h") {
                text.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let missing: Vec<&str> = CONSTANT_DOCS
        .iter()
        .filter(|(name, docs)| {
            let last = docs.last().map_or("", |line| line.trim());
            !text.contains(&format!(" * {last}\n */\n#define {name} "))
        })
        .map(|(name, _)| *name)
        .collect();
    assert!(
        missing.is_empty(),
        "these groups have no documentation before them: {missing:?}"
    );
}

/// Every declaration a generated section writes has documentation right
/// before it (#1131): a constant may instead follow the constants of its
/// group, whose documentation is on the group's first, as may an error code.
/// The markers that open and close a Doxygen member group document nothing.
/// Preprocessor lines, the lines that close a block and declarations of a
/// struct tag alone declare nothing to document.
#[test]
fn every_generated_declaration_is_documented() {
    let table = error_table();
    let errors: Vec<ErrorRow<'_>> = table
        .rows
        .iter()
        .map(|row| ErrorRow {
            major: row.major,
            sub: row.sub,
            symbol: &row.symbol,
        })
        .collect();
    use correxxt_api::constants::{
        API_VERSIONS, CLASSIC_CONSTANTS, CLASSIC_LIMITS, ENTRY_CONSTANTS, ENVIRONMENT_KINDS,
        OPTION_NAMES, value_codes,
    };
    use correxxt_api::header::CONSTANT_DOCS;
    let codes = value_codes();
    let constants: Vec<&str> = [
        CLASSIC_CONSTANTS,
        CLASSIC_LIMITS,
        API_VERSIONS,
        ENVIRONMENT_KINDS,
    ]
    .into_iter()
    .chain([ENTRY_CONSTANTS, codes.as_slice()])
    .flatten()
    .map(|constant| constant.name.as_ref())
    .chain(OPTION_NAMES.iter().map(|(name, _)| *name))
    .collect();
    // `ARGUMENT_TYPE_<name>` and `ARGUMENT_TYPE_OPTIONAL_<name>`, one run under one
    // documentation.
    let argument_types: Vec<String> = correxxt_api::constants::ARGUMENT_TYPES
        .iter()
        .map(|(name, _)| format!("ARGUMENT_TYPE_{name}"))
        .chain(
            correxxt_api::constants::optional_argument_types()
                .into_iter()
                .map(|name| format!("ARGUMENT_TYPE_OPTIONAL_{name}")),
        )
        .collect();
    let in_a_group = |name: &str| {
        constants.contains(&name)
            || name.starts_with("Rexx_")
            || argument_types.iter().any(|known| known == name)
    };
    let defined = |code: &str| code.split_whitespace().nth(1).unwrap_or("").to_owned();
    let mut missing = Vec::new();
    for section in sections(&errors) {
        let mut documented = false;
        let mut in_doc = false;
        // Whether the documentation in force is a group's, which the group's other
        // constants, or the error codes, share.
        let mut group = false;
        let mut doc_ended = false;
        for line in section.text.lines() {
            let code = line.trim();
            if code == "/** @{ */" || code == "/** @} */" {
                documented = false;
                group = false;
                continue;
            }
            if in_doc || code.starts_with("/**") {
                in_doc = !code.ends_with("*/");
                documented = true;
                doc_ended = !in_doc;
                continue;
            }
            if doc_ended {
                doc_ended = false;
                let name = defined(code);
                group = code.starts_with("#define")
                    && (CONSTANT_DOCS.iter().any(|(head, _)| *head == name)
                        || name.starts_with("Rexx_")
                        || argument_types.first() == Some(&name));
                if declares_something(code) {
                    // Its own documentation; the next line is not in a group unless
                    // this one opened one.
                    documented = group;
                    continue;
                }
            }
            let declares = declares_something(code);
            let carried = group && code.starts_with("#define") && in_a_group(&defined(code));
            if declares && !documented && !carried {
                missing.push(format!("{} {}: {code}", section.file, section.name));
            }
            if declares {
                documented = false;
                group = group && carried;
            }
        }
    }
    assert!(
        missing.is_empty(),
        "these declarations have no documentation: {} of them, {missing:#?}",
        missing.len()
    );
}

/// Whether a line of a generated section declares something to document: not a
/// preprocessor condition or include, the opening of an `extern "C"` block, a line that
/// closes a block, or a declaration of a struct tag alone.
fn declares_something(code: &str) -> bool {
    !(code.is_empty()
        || code.starts_with("#if")
        || code.starts_with("#else")
        || code.starts_with("#endif")
        || code.starts_with("#include")
        || code.starts_with("extern \"C\"")
        || code.starts_with('}')
        || (code.starts_with("struct ") && code.ends_with(';') && !code.contains('{')))
}

/// Every entry of `DECL_DOCS` is written into a header, right before a line that
/// declares its name, so that none is left over from a declaration that is gone.
#[test]
fn every_declaration_doc_is_used() {
    use correxxt_api::header::DECL_DOCS;
    let table = error_table();
    let errors: Vec<ErrorRow<'_>> = table
        .rows
        .iter()
        .map(|row| ErrorRow {
            major: row.major,
            sub: row.sub,
            symbol: &row.symbol,
        })
        .collect();
    let text: String = sections(&errors)
        .iter()
        .map(|section| section.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let lines: Vec<&str> = text.lines().collect();
    let unused: Vec<&str> = DECL_DOCS
        .iter()
        .filter(|(name, docs)| {
            let last = docs.last().map_or("", |line| line.trim());
            !lines.windows(3).any(|w| {
                w[0].trim() == format!("* {last}").trim()
                    && w[1].trim() == "*/"
                    && w[2]
                        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .any(|word| word == *name || word.strip_prefix('_') == Some(*name))
            })
        })
        .map(|(name, _)| *name)
        .collect();
    assert!(
        unused.is_empty(),
        "these DECL_DOCS entries are not written: {unused:?}"
    );
}

/// The classic constants mark each of their groups with a comment in `constants.rs`, and each
/// marked group's first constant is the one its documentation names, so a group that moves
/// keeps its documentation at its start.
#[test]
fn every_marked_group_of_classic_constants_is_documented() {
    let source = include_str!("../src/constants.rs");
    let mut heads = Vec::new();
    for list in ["CLASSIC_CONSTANTS", "CLASSIC_LIMITS"] {
        let start = source
            .find(&format!("pub const {list}: &[CConstant] = &["))
            .unwrap_or_else(|| panic!("no {list}"));
        let body = &source[start..start + source[start..].find("\n];").unwrap()];
        let mut marked = false;
        for line in body.lines().skip(1) {
            let line = line.trim();
            if line.starts_with("//") {
                marked = true;
            } else if marked && let Some(name) = line.split('"').nth(1) {
                heads.push(name);
                marked = false;
            }
        }
    }
    let classic: Vec<&str> = CONSTANT_GROUPS
        .iter()
        .copied()
        .take_while(|name| *name != "INSTANCE_INTERFACE_VERSION_4_0_0")
        .collect();
    assert_eq!(heads, classic);
}

/// **Each documented group of the other constants starts at its head**: the first
/// constant of the group's kind, in the order the header writes them, is the one its
/// documentation is filed under, so the documentation opens the group rather than
/// landing inside it. The interface versions, interpreter versions and language
/// levels share one list, which is why each group's kind is told by its names.
#[test]
fn every_other_group_of_constants_starts_at_its_head() {
    use correxxt_api::constants::{
        API_VERSIONS, ENTRY_CONSTANTS, ENVIRONMENT_KINDS, OPTION_NAMES, value_codes,
    };
    let versions: Vec<&str> = API_VERSIONS.iter().map(|c| c.name.as_ref()).collect();
    let first = |kind: &dyn Fn(&str) -> bool| -> &str {
        let at = versions
            .iter()
            .position(|name| kind(name))
            .expect("an empty group");
        let run = versions[at..].iter().take_while(|name| kind(name)).count();
        assert_eq!(
            versions.iter().filter(|name| kind(name)).count(),
            run,
            "the group of {} is split",
            versions[at]
        );
        versions[at]
    };
    let codes = value_codes();
    let heads = [
        first(&|name| name.contains("_INTERFACE_VERSION")),
        first(&|name| {
            name.starts_with("REXX_INTERPRETER_") || name.ends_with("INTERPRETER_VERSION")
        }),
        first(&|name| name.starts_with("REXX_LANGUAGE_") || name.ends_with("LANGUAGE_LEVEL")),
        codes[0].name.as_ref(),
        OPTION_NAMES[0].0,
        ENVIRONMENT_KINDS[0].name.as_ref(),
        ENTRY_CONSTANTS[0].name.as_ref(),
    ];
    let others: Vec<&str> = CONSTANT_GROUPS
        .iter()
        .copied()
        .skip_while(|name| *name != "INSTANCE_INTERFACE_VERSION_4_0_0")
        .collect();
    assert_eq!(heads.as_slice(), others.as_slice());
    assert_eq!(
        versions.len(),
        versions
            .iter()
            .filter(|name| name.contains("_INTERFACE_VERSION")
                || name.starts_with("REXX_INTERPRETER_")
                || name.ends_with("INTERPRETER_VERSION")
                || name.starts_with("REXX_LANGUAGE_")
                || name.ends_with("LANGUAGE_LEVEL"))
            .count(),
        "a version constant belongs to none of the three groups"
    );
}

/// The error codes of `oorexxerrors.h` come after their documentation.
#[test]
fn the_error_codes_are_documented() {
    let table = error_table();
    let rows: Vec<ErrorRow<'_>> = table
        .rows
        .iter()
        .map(|row| ErrorRow {
            major: row.major,
            sub: row.sub,
            symbol: &row.symbol,
        })
        .collect();
    let sections = sections(&rows);
    let errors = sections
        .iter()
        .find(|section| section.file == "oorexxerrors.h")
        .expect("no error-code section");
    let before: Vec<&str> = errors
        .text
        .lines()
        .take_while(|line| !line.starts_with("#define"))
        .collect();
    assert!(
        before.first().is_some_and(|line| line.starts_with("/**"))
            && before.last().is_some_and(|line| *line == " */"),
        "the error codes have no documentation before them: {before:?}"
    );
}

/// Each platform's queue-time type is set in its prototypes and typedefs only, so the
/// platform headers describe the platform exports in the same words.
#[test]
fn platform_exports_are_described_alike_on_every_platform() {
    let sections = sections(&[]);
    let docs = |file: &str| -> Vec<&str> {
        let section = sections
            .iter()
            .find(|section| section.file.ends_with(file) && section.name == "platform-exports")
            .unwrap_or_else(|| panic!("no platform exports in {file}"));
        section
            .text
            .lines()
            .filter(|line| line.trim_start().starts_with('*'))
            .collect()
    };
    let unix = docs("unix/rexxplatformapis.h");
    assert!(!unix.is_empty());
    assert_eq!(unix, docs("windows/rexxplatformapis.h"));
}

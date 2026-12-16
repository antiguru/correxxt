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

/// Each documented group of constants has its documentation right before the
/// `#define` of its first constant in a header (#1131).
#[test]
fn every_constant_group_doc_is_written() {
    use correxxt_api::header::CONSTANT_DOCS;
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
/// before it (#1131): a `#define` may instead follow another `#define` that
/// has it, as the members of a group of constants do. The markers that open
/// and close a Doxygen member group document nothing. Preprocessor lines, the
/// lines that close a block and declarations of a struct tag alone declare
/// nothing to document.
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
    let mut missing = Vec::new();
    for section in sections(&errors) {
        let mut documented = false;
        let mut in_doc = false;
        for line in section.text.lines() {
            let code = line.trim();
            if code == "/** @{ */" || code == "/** @} */" {
                documented = false;
                continue;
            }
            if in_doc || code.starts_with("/**") {
                in_doc = !code.ends_with("*/");
                documented = true;
                continue;
            }
            let declares = !(code.is_empty()
                || code.starts_with("#if")
                || code.starts_with("#else")
                || code.starts_with("#endif")
                || code.starts_with("#include")
                || code.starts_with("extern \"C\"")
                || code.starts_with('}')
                || (code.starts_with("struct ") && code.ends_with(';') && !code.contains('{')));
            if declares && !documented {
                missing.push(format!("{} {}: {code}", section.file, section.name));
            }
            documented = declares && code.starts_with("#define") && documented;
        }
    }
    assert!(
        missing.is_empty(),
        "these declarations have no documentation: {} of them, {missing:#?}",
        missing.len()
    );
}

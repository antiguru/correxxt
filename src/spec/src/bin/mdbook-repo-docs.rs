//! mdBook preprocessor for the book of `docs/`: has the pages' links to files
//! outside the book lead to the published specification or to GitHub
//! ([`correxxt_spec::render_doc`]). `DOCS_VERSION` names the version that is
//! built, `main` without it. Speaks the preprocessor protocol over
//! stdin/stdout.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use correxxt_spec::render_doc;
use serde_json::Value;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("supports") {
        return ExitCode::SUCCESS;
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mdbook-repo-docs: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("reading stdin: {e}"))?;
    let (context, mut book): (Value, Value) =
        serde_json::from_str(&input).map_err(|e| format!("bad JSON: {e}"))?;
    let root = (context.get("root").and_then(Value::as_str)).ok_or("the context names no root")?;
    let repository = Path::new(root).join("..");
    let version = std::env::var("DOCS_VERSION").unwrap_or_else(|_| "main".into());

    let mut pages = BTreeSet::new();
    chapters(&mut book, &mut |path, _| {
        pages.insert(path.to_path_buf());
    });
    chapters(&mut book, &mut |path, content| {
        *content = render_doc(content, path, &pages, &repository, &version);
    });

    let out = serde_json::to_string(&book).map_err(|e| e.to_string())?;
    std::io::stdout()
        .write_all(out.as_bytes())
        .map_err(|e| format!("writing stdout: {e}"))
}

/// Calls `each` with the path and the text of every chapter below `value`,
/// the book or a list of its items. A draft has no path and is left out.
fn chapters(value: &mut Value, each: &mut impl FnMut(&Path, &mut String)) {
    for key in ["sections", "items", "sub_items"] {
        let Some(items) = value.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items {
            let Some(chapter) = item.get_mut("Chapter") else {
                continue;
            };
            let path = (chapter.get("path").and_then(Value::as_str)).map(PathBuf::from);
            if let Some(path) = path
                && let Some(Value::String(content)) = chapter.get_mut("content")
            {
                each(&path, content);
            }
            chapters(chapter, each);
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! `include/` declares the names the pinned upstream `api/` headers declare, and no others.
//!
//! Both trees are read by clang alone, twice: as C++17 and as C11, so that what a header declares
//! only under `#ifndef __cplusplus` is compared as well. The lines of the two passes are united.
//! Macros come from the preprocessor (`-dM`): a macro is recorded with its name, parameters and
//! whitespace-normalised replacement text. Everything else comes from the syntax tree
//! (`-ast-dump=json`). A declaration is recorded as one line: a typedef with its underlying type,
//! a record with its fields, an enum with its constants, a function or method with its full
//! signature (storage class, `inline` and default arguments included, because overloads differ
//! only there), and a variable with its type and storage class. The members of an anonymous
//! record and the constants of an unnamed enum carry the position of their record or enum among
//! its siblings, so a member that moves is a difference. Declarations that come from a header
//! outside the two trees (system headers) are ignored. Every header of both trees is a unit of the
//! comparison: the list of headers is diffed, and each header a pass can include is read.
//!
//! The sets are diffed both ways. A difference is a failure unless [`exceptions`] lists the line.
//! The text parsing this needs is limited to the compiler's output: nothing here reads a header's
//! text.
//!
//! The test is of the source tier: it reads the pinned tree's `api/` through `REXX_UPSTREAM`, as
//! the `..._upstream_headers_...` tests of `abi_dump` do, and fails loudly without it.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Which tree a line is present in alone: `Upstream`, `Ours`, or `Both` for a macro whose
/// expansion differs, which shows as one line on each side.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Upstream,
    Ours,
    Both,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Upstream => "upstream",
            Side::Ours => "ours",
            Side::Both => "both",
        }
    }
}

const GUARD: &str = "include guard: the guard names are each header's own";
const STUBS: &str = "helper macro of the upstream entry-table machinery; include/ spells its own";
const CAST: &str = "ours casts each descriptor value to the parameter type, so a C method can take \
                    OSELF (decisions.md, the header fixes)";

/// Lines present in only one tree, each with its reason: (side, line prefix, reason). A prefix
/// covers the lines that start with it followed by a space, an opening parenthesis or the end of
/// the line, so a name never covers a longer one. An entry that covers no line is reported as
/// stale.
fn exceptions() -> Vec<(Side, String, &'static str)> {
    let mut list: Vec<(Side, String, &'static str)> = [
        (Side::Upstream, "macro REXXAPIDEFS_INCLUDED", GUARD),
        (Side::Upstream, "macro REXXAPITYPES_INCLUDED", GUARD),
        (Side::Upstream, "macro REXXPLATFORMAPIS_INCLUDED", GUARD),
        (Side::Upstream, "macro REXXPLATFORMDEFS_INCLUDED", GUARD),
        (Side::Upstream, "macro REXXSAA_INCLUDED", GUARD),
        (Side::Upstream, "macro RexxNativeInterface_Included", GUARD),
        (Side::Upstream, "macro ooRexxErrorCodes_Included", GUARD),
        (Side::Upstream, "macro __cpp_function_proto", STUBS),
        (Side::Upstream, "macro __cpp_method_proto", STUBS),
        (Side::Upstream, "macro __functionstub", STUBS),
        (Side::Upstream, "macro __methodstub", STUBS),
        (Side::Upstream, "macro oor__adcl", STUBS),
        (Side::Upstream, "macro oor__arg", STUBS),
        (Side::Upstream, "macro oor__ret", STUBS),
        (Side::Upstream, "macro oor__rytpe", STUBS),
        (Side::Upstream, "macro oor__tdcl", STUBS),
        (
            Side::Ours,
            "macro CORREXXT_C_LINKAGE",
            "helper macro of include/",
        ),
        (
            Side::Ours,
            "macro CORREXXT_DECLARE",
            "helper macro of include/",
        ),
        (
            Side::Ours,
            "macro CORREXXT_LIST",
            "helper macro of include/",
        ),
        (
            Side::Ours,
            "macro CORREXXT_READ",
            "helper macro of include/",
        ),
        (Side::Ours, "macro CORREXXT_OOREXXAPI_H", GUARD),
        (Side::Ours, "macro CORREXXT_OOREXXERRORS_H", GUARD),
        (Side::Ours, "macro CORREXXT_REXX_H", GUARD),
        (Side::Ours, "macro CORREXXT_REXXAPIDEFS_H", GUARD),
        (Side::Ours, "macro CORREXXT_REXXAPITYPES_H", GUARD),
        (Side::Ours, "macro CORREXXT_REXXPLATFORMAPIS_H", GUARD),
        (Side::Ours, "macro CORREXXT_REXXPLATFORMDEFS_H", GUARD),
    ]
    .into_iter()
    .map(|(side, prefix, reason)| (side, prefix.to_owned(), reason))
    .collect();
    for n in 0..11 {
        list.push((Side::Both, format!("macro RexxMethod{n}"), CAST));
    }
    for n in 0..11 {
        list.push((Side::Both, format!("macro RexxRoutine{n}"), CAST));
    }
    list.extend(
        [
            (
                "macro SET_REXX_VALUE",
                "ours sets the type code and the value; upstream's does not compile (decisions.md, \
                 the header fixes)",
            ),
            (
                "macro SSIZE_MIN",
                "ours is the least ssize_t; upstream's is 0 (decisions.md, the header fixes)",
            ),
            (
                "macro MAKERXSTRING",
                "ours is an expression, upstream's a block, so a use in an expression compiles",
            ),
            (
                "macro REXX_LAST_METHOD",
                "ours omits a redundant cast of the null pointer, the initialiser is the same",
            ),
            (
                "macro REXX_LAST_ROUTINE",
                "ours omits a redundant cast of the null pointer, the initialiser is the same",
            ),
            (
                "macro RXSTRLEN",
                "ours casts both branches to size_t, which is the type the branches have upstream",
            ),
            (
                "macro REXX_CLASSIC_ROUTINE_PROTOTYPE",
                "ours declares the function through the handler typedef, the same function type",
            ),
        ]
        .into_iter()
        .map(|(prefix, reason)| (Side::Both, prefix.to_owned(), reason)),
    );
    list
}

/// The headers of a tree, relative to its root, that are listed but not compiled: the platform
/// headers of a platform the compiler here does not target.
const NOT_COMPILED: &str = "platform/windows/";

/// The two passes: (compiler, language flags).
const PASSES: [(&str, [&str; 3]); 2] = [
    ("clang++", ["-x", "c++", "-std=c++17"]),
    ("clang", ["-x", "c", "-std=c11"]),
];

/// The system headers whose macros are not the trees' own.
const SYSTEM_HEADERS: &str = "#include <stddef.h>\n#include <stdint.h>\n#include <stdbool.h>\n\
                              #include <limits.h>\n#include <stdlib.h>\n#include <sys/types.h>\n\
                              #include <string.h>\n#include <stdio.h>\n#include <wchar.h>\n";

/// The relative paths of every header under `directory`, sorted.
fn headers(directory: &Path) -> Vec<String> {
    fn walk(base: &Path, directory: &Path, found: &mut Vec<String>) {
        let entries =
            std::fs::read_dir(directory).unwrap_or_else(|e| panic!("{}: {e}", directory.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|e| panic!("{}: {e}", directory.display()));
            let path = entry.path();
            let kind = entry
                .file_type()
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            if kind.is_dir() {
                walk(base, &path, found);
            } else if path.extension().is_some_and(|extension| extension == "h") {
                let relative = path.strip_prefix(base).expect("under the tree's root");
                found.push(relative.to_str().expect("a UTF-8 path").to_owned());
            }
        }
    }
    let mut found = Vec::new();
    walk(directory, directory, &mut found);
    found.sort();
    found
}

/// The translation unit: every header the platform here compiles, as a program would include
/// them. Each header is a unit of the comparison, not only those another one reaches.
fn source(directory: &Path) -> String {
    headers(directory)
        .iter()
        .filter(|path| !path.starts_with(NOT_COMPILED))
        .map(|path| format!("#include \"{path}\"\n"))
        .collect()
}

/// Runs clang over `text` (the tree's headers, by default) with the tree's include paths and
/// answers its standard output.
fn clang(
    compiler: &str,
    language: &[&str],
    args: &[&str],
    directory: &Path,
    text: Option<&str>,
) -> String {
    let input = text.map_or_else(|| source(directory), str::to_owned);
    let mut child = Command::new(compiler)
        .args(language)
        .arg("-I")
        .arg(directory)
        .arg("-I")
        .arg(directory.join("platform/unix"))
        .args(args)
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{compiler}: {e}"));
    let mut stdin = child.stdin.take().expect("a piped stdin");
    // Written from a thread of its own: clang can fill its output pipe before it has read all of
    // its input.
    let writer = std::thread::spawn(move || {
        use std::io::Write as _;
        stdin.write_all(input.as_bytes())
    });
    let output = child
        .wait_with_output()
        .unwrap_or_else(|e| panic!("{compiler}: {e}"));
    writer
        .join()
        .expect("the writer thread does not panic")
        .unwrap_or_else(|e| panic!("{compiler}: writing its input: {e}"));
    assert!(
        output.status.success(),
        "{compiler} failed for {}:\n{}",
        directory.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("clang prints UTF-8")
}

/// A character that a `\w` of the compiler's output matches.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The name and parameter list of a `#define` line of `-dM` output: `#define NAME` or
/// `#define NAME(PARAMS)`.
fn definition(line: &str) -> Option<(&str, Option<&str>)> {
    let rest = line.strip_prefix("#define ")?;
    let end = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let (name, after) = rest.split_at(end);
    let params = after
        .strip_prefix('(')
        .and_then(|after| after.find(')').map(|close| &after[..close]));
    Some((name, params))
}

/// A line of the probe's expansion: the macro use the string literal names, and the rest.
fn probed(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('"')?;
    let name = rest.find(|c: char| !is_word(c)).unwrap_or(rest.len());
    if name == 0 {
        return None;
    }
    let mut end = name;
    if rest[name..].starts_with('(') {
        let close = rest[name..].find(')')?;
        end = name + close + 1;
    }
    let after = rest[end..].strip_prefix('"')?;
    let body = after.strip_prefix(' ').unwrap_or(after);
    Some((&rest[..end], body))
}

/// The punctuation beside which a space is spelling.
fn is_tight(c: char) -> bool {
    matches!(c, '{' | '}' | '(' | ')' | '[' | ']' | ',' | ';' | '*')
}

/// `body` without the single spaces beside a brace, bracket, parenthesis, comma, semicolon or
/// `*`. Matched left to right: a space then such a character, then a space, go as one.
fn tightened(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        let at = if chars[i] == ' ' && chars.get(i + 1).copied().is_some_and(is_tight) {
            i + 1
        } else if is_tight(chars[i]) {
            i
        } else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        out.push(chars[at]);
        i = at + 1;
        if chars.get(i) == Some(&' ') {
            i += 1;
        }
    }
    out
}

/// The macros the headers define, as `macro NAME(PARAMS) EXPANSION` lines, system macros
/// excluded. The expansion is the compiler's own, with every nested macro expanded and each
/// parameter replaced by a placeholder, so two spellings of the same value agree (`1002` and a
/// macro that expands to it) and a changed value or body does not.
fn macro_lines(compiler: &str, language: &[&str], directory: &Path) -> BTreeSet<String> {
    let text = source(directory);
    let defined = clang(compiler, language, &["-E", "-dM"], directory, None);
    // Macros of the compiler and of the system headers the API headers include.
    let base = clang(
        compiler,
        language,
        &["-E", "-dM"],
        directory,
        Some(SYSTEM_HEADERS),
    );
    let system: BTreeSet<&str> = base
        .lines()
        .filter_map(|line| definition(line).map(|(name, _)| name))
        .collect();
    let mut probes = Vec::new();
    for (name, params) in defined.lines().filter_map(definition) {
        if system.contains(name) {
            continue;
        }
        match params {
            None => probes.push(name.to_owned()),
            Some(params) => {
                let count = params.split(',').filter(|p| !p.trim().is_empty()).count();
                // A variadic macro takes its variable arguments as one more placeholder.
                let placeholders: Vec<String> = (0..count).map(|i| format!("p{i}")).collect();
                probes.push(format!("{name}({})", placeholders.join(",")));
            }
        }
    }
    // One line per macro: a string literal that names it, then its expansion.
    let mut probe = text;
    for usage in &probes {
        probe.push_str(&format!("\"{usage}\" {usage}\n"));
    }
    let expanded = clang(compiler, language, &["-E", "-P"], directory, Some(&probe));
    expanded
        .lines()
        .filter_map(probed)
        .map(|(usage, body)| {
            let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("macro {usage} {}", tightened(&body))
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// The keys of a syntax-tree node that are not part of what a signature compares: locations, ids
/// and implementation bodies.
const UNCOMPARED: [&str; 11] = [
    "id",
    "loc",
    "range",
    "includedFrom",
    "isUsed",
    "isReferenced",
    "mangledName",
    "typeAliasDeclId",
    "previousDecl",
    "parentDeclContextId",
    "ownedTagDecl",
];

/// The node without the [`UNCOMPARED`] keys, as compact JSON with its keys sorted.
fn stripped(node: &Value) -> String {
    let mut out = String::new();
    write_stripped(node, &mut out);
    out
}

fn write_stripped(node: &Value, out: &mut String) {
    match node {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map
                .iter()
                .filter(|(key, _)| !UNCOMPARED.contains(&key.as_str()))
                .collect();
            out.push('{');
            for (index, (key, value)) in sorted.into_iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_string(key, out);
                out.push_str(": ");
                write_stripped(value, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_stripped(item, out);
            }
            out.push(']');
        }
        Value::String(text) => write_string(text, out),
        other => out.push_str(&other.to_string()),
    }
}

/// A JSON string with every character outside printable ASCII escaped.
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// A value the way a condition reads it: absent, `false`, zero and empty are not set.
fn is_set(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(set)) => *set,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn text_of<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node.get(key).and_then(Value::as_str)
}

fn inner(node: &Value) -> &[Value] {
    node.get("inner")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// A type's spelling with every anonymous type's file and line dropped: `(unnamed struct at
/// FILE:LINE:COL)` becomes `(unnamed struct)`.
fn normalised(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'scan: while let Some(open) = rest.find("(unnamed ") {
        let after = &rest[open + "(unnamed ".len()..];
        for kind in ["struct", "union", "enum"] {
            if let Some(place) = after
                .strip_prefix(kind)
                .and_then(|after| after.strip_prefix(" at "))
                && let Some(close) = place.find(')')
            {
                out.push_str(&rest[..open]);
                out.push_str(&format!("(unnamed {kind})"));
                rest = &place[close + 1..];
                continue 'scan;
            }
        }
        out.push_str(&rest[..=open]);
        rest = &rest[open + 1..];
    }
    out.push_str(rest);
    out
}

/// The typedefs and tag names of one translation unit.
#[derive(Default)]
struct Names {
    /// Every typedef by its name, with its definition.
    typedefs: HashMap<String, String>,
    /// The typedef that names an unnamed record or enum, by the id of the tag: `typedef struct
    /// {...} X;` declares the record X, however clang spells it.
    tags: HashMap<String, String>,
}

impl Names {
    /// Records every typedef of the translation unit, system headers included.
    fn collect(&mut self, node: &Value) {
        let kind = text_of(node, "kind").unwrap_or_default();
        if matches!(kind, "TypedefDecl" | "TypeAliasDecl")
            && let Some(name) = text_of(node, "name")
        {
            let under = normalised(
                node.get("type")
                    .and_then(|ty| text_of(ty, "qualType"))
                    .unwrap_or_default(),
            );
            let definition = if under.contains('(') {
                format!("({under})")
            } else {
                under
            };
            self.typedefs.insert(name.to_owned(), definition);
            let mut owned = Vec::new();
            owned_tags(node, &mut owned);
            for tag in owned {
                self.tags.insert(tag, name.to_owned());
            }
        }
        for child in inner(node) {
            self.collect(child);
        }
    }

    /// A type in canonical form: every typedef name is replaced by its definition, so
    /// `PRXSTRING` and `RXSTRING *` agree. A swapped typedef at a use site is not seen here: the
    /// typedef lines compare each typedef's own definition, and the ABI dump measures each
    /// typedef and the type of every handler and export.
    fn qual(&self, type_node: Option<&Value>) -> String {
        let Some(type_node) = type_node.filter(|node| is_set(Some(node))) else {
            return String::new();
        };
        let mut text = normalised(text_of(type_node, "qualType").unwrap_or_default());
        for _ in 0..16 {
            let resolved = self.resolved_once(&text);
            if resolved == text {
                break;
            }
            text = resolved;
        }
        text
    }

    /// `text` with each identifier that names a typedef replaced by its definition, once.
    fn resolved_once(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut word = String::new();
        let flush = |word: &mut String, out: &mut String| {
            let starts_name = word
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
            match self.typedefs.get(word.as_str()).filter(|_| starts_name) {
                Some(definition) => out.push_str(definition),
                None => out.push_str(word),
            }
            word.clear();
        };
        for c in text.chars() {
            if is_word(c) {
                word.push(c);
            } else {
                flush(&mut word, &mut out);
                out.push(c);
            }
        }
        flush(&mut word, &mut out);
        out
    }

    /// A function or method: name, type, parameter types (names are not part of it), defaults.
    /// A method defined inside its class is inline whether or not it says so, so its `inline` is
    /// recorded only when the definition is outside the class.
    fn signature(&self, node: &Value) -> String {
        let mut parameters = Vec::new();
        for child in inner(node) {
            if text_of(child, "kind") == Some("ParmVarDecl") {
                let defaults: Vec<String> = inner(child).iter().map(stripped).collect();
                let mut parameter = self.qual(child.get("type"));
                if !defaults.is_empty() {
                    parameter.push_str(" = ");
                    parameter.push_str(&defaults.join(" "));
                }
                parameters.push(parameter);
            }
        }
        let mut keys = vec!["constexpr", "virtual", "storageClass", "const"];
        if text_of(node, "kind") == Some("FunctionDecl")
            || node.get("parentDeclContextId").is_some()
        {
            keys.push("inline");
        }
        format!(
            "{} {} ({}){}",
            text_of(node, "name").unwrap_or_default(),
            self.qual(node.get("type")),
            parameters.join(", "),
            flags(node, &keys)
        )
    }
}

/// The ids of the tags a declaration declares inline, such as the struct of a typedef.
fn owned_tags(node: &Value, out: &mut Vec<String>) {
    if let Some(owned) = node.get("ownedTagDecl").filter(|owned| is_set(Some(owned)))
        && let Some(id) = text_of(owned, "id")
    {
        out.push(id.to_owned());
    }
    for child in inner(node) {
        owned_tags(child, out);
    }
}

/// The flags of a declaration that are set, each by its name, a storage class by its value.
fn flags(node: &Value, keys: &[&str]) -> String {
    let mut found = String::new();
    for key in keys {
        let value = node.get(*key);
        if is_set(value) {
            found.push(' ');
            found.push_str(value.and_then(Value::as_str).unwrap_or(key));
        }
    }
    found
}

/// Walks one translation unit's syntax tree and records the declaration lines of the tree's own
/// headers.
struct Walker<'a> {
    names: &'a Names,
    root: String,
    /// The file the dumper is printing, which it names only when it changes.
    file: Option<String>,
    /// Whether each file seen is under the root, resolved once.
    under_root: HashMap<String, bool>,
    lines: BTreeSet<String>,
    /// How many anonymous records and unnamed enums each owner has had so far.
    anonymous: HashMap<(String, &'static str), usize>,
}

impl<'a> Walker<'a> {
    fn new(names: &'a Names, directory: &Path) -> Self {
        let root = std::fs::canonicalize(directory)
            .unwrap_or_else(|e| panic!("{}: {e}", directory.display()));
        let mut root = root.to_str().expect("a UTF-8 path").to_owned();
        root.push(std::path::MAIN_SEPARATOR);
        Walker {
            names,
            root,
            file: None,
            under_root: HashMap::new(),
            lines: BTreeSet::new(),
            anonymous: HashMap::new(),
        }
    }

    /// Follows the file the dumper is printing: it names a file only when it changes.
    fn track(&mut self, node: &Value) {
        let mut places = vec![node.get("loc")];
        if let Some(Value::Object(range)) = node.get("range") {
            places.extend(range.values().map(Some));
        }
        for place in places.into_iter().flatten() {
            if !is_set(Some(place)) {
                continue;
            }
            for part in [
                Some(place),
                place.get("spellingLoc"),
                place.get("expansionLoc"),
            ]
            .into_iter()
            .flatten()
            {
                if is_set(Some(part))
                    && let Some(file) = part.get("file")
                {
                    self.file = Some(file.as_str().expect("a file name").to_owned());
                }
            }
        }
    }

    fn ours(&mut self) -> bool {
        let Some(file) = &self.file else {
            return false;
        };
        let root = &self.root;
        *self.under_root.entry(file.clone()).or_insert_with(|| {
            std::fs::canonicalize(file)
                .ok()
                .and_then(|path| path.to_str().map(|path| path.starts_with(root.as_str())))
                .unwrap_or(false)
        })
    }

    /// The label of an anonymous record or unnamed enum: its position among its owner's.
    fn position(&mut self, owner: &str, what: &'static str) -> String {
        let count = self.anonymous.entry((owner.to_owned(), what)).or_insert(0);
        *count += 1;
        let owner = if owner.is_empty() { "file" } else { owner };
        format!("<anonymous {what} {count} in {owner}>")
    }

    fn walk(&mut self, node: &Value, owner: &str) {
        self.track(node);
        let kind = text_of(node, "kind").unwrap_or_default();
        let here = self.ours();
        let mut name = text_of(node, "name")
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        if matches!(kind, "CXXRecordDecl" | "RecordDecl" | "EnumDecl") && name.is_none() {
            name = text_of(node, "id")
                .and_then(|id| self.names.tags.get(id))
                .filter(|name| !name.is_empty())
                .cloned();
        }
        let implicit = is_set(node.get("isImplicit"));
        if matches!(
            kind,
            "TranslationUnitDecl" | "LinkageSpecDecl" | "NamespaceDecl"
        ) {
            for child in inner(node) {
                self.walk(child, owner);
            }
            return;
        }
        if matches!(kind, "CXXRecordDecl" | "RecordDecl") && !implicit {
            if here && is_set(node.get("completeDefinition")) {
                let label = name.unwrap_or_else(|| self.position(owner, "record"));
                // `class` upstream and `struct` here differ only in the default access, not in a
                // name.
                self.lines.insert(format!("record {owner}{label}"));
                let nested = format!("{owner}{label}::");
                for child in inner(node) {
                    self.walk(child, &nested);
                }
                return;
            }
            for child in inner(node) {
                self.walk(child, owner);
            }
            return;
        }
        if kind == "EnumDecl" {
            if here && !inner(node).is_empty() {
                let label = name.unwrap_or_else(|| self.position(owner, "enum"));
                self.lines.insert(format!("enum {owner}{label}"));
                for child in inner(node) {
                    self.track(child);
                    if text_of(child, "kind") == Some("EnumConstantDecl") {
                        let value: Vec<String> = inner(child).iter().map(stripped).collect();
                        self.lines.insert(format!(
                            "enumerator {owner}{label}::{} {}",
                            text_of(child, "name").unwrap_or_default(),
                            value.join(" ")
                        ));
                    }
                }
            } else {
                for child in inner(node) {
                    self.track(child);
                }
            }
            return;
        }
        if here && !implicit {
            let name = name.unwrap_or_default();
            let names = self.names;
            match kind {
                "TypedefDecl" | "TypeAliasDecl" => {
                    self.lines.insert(format!(
                        "typedef {owner}{name} {}",
                        names.qual(node.get("type"))
                    ));
                }
                "FieldDecl" => {
                    self.lines.insert(format!(
                        "field {owner}{name} {}",
                        names.qual(node.get("type"))
                    ));
                }
                "VarDecl" => {
                    self.lines.insert(format!(
                        "variable {owner}{name} {}{}",
                        names.qual(node.get("type")),
                        flags(node, &["storageClass"])
                    ));
                }
                "FunctionDecl" | "CXXMethodDecl" | "CXXConversionDecl" | "CXXConstructorDecl"
                | "CXXDestructorDecl" => {
                    self.lines
                        .insert(format!("{kind} {owner}{}", names.signature(node)));
                }
                _ => {}
            }
        }
        for child in inner(node) {
            self.walk(child, owner);
        }
    }
}

/// The declaration lines of the headers under `directory`.
fn declarations(compiler: &str, language: &[&str], directory: &Path) -> BTreeSet<String> {
    let dump = clang(
        compiler,
        language,
        &["-fsyntax-only", "-Xclang", "-ast-dump=json"],
        directory,
        None,
    );
    let ast: Value = serde_json::from_str(&dump).expect("clang dumps JSON");
    let mut names = Names::default();
    names.collect(&ast);
    let mut walker = Walker::new(&names, directory);
    walker.walk(&ast, "");
    walker.lines
}

/// Every line of the tree: its headers, then the macros and declarations of each pass.
fn lines_of(directory: &Path) -> BTreeSet<String> {
    let mut lines: BTreeSet<String> = headers(directory)
        .into_iter()
        .map(|path| format!("header {path}"))
        .collect();
    for (compiler, language) in PASSES {
        lines.extend(macro_lines(compiler, &language, directory));
        lines.extend(declarations(compiler, &language, directory));
    }
    lines
}

fn covers(prefix: &str, line: &str) -> bool {
    line == prefix
        || line
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with([' ', '(']))
}

/// The pinned upstream tree's `api/`, `$REXX_UPSTREAM/api`.
fn upstream_api() -> PathBuf {
    let upstream = std::env::var_os("REXX_UPSTREAM")
        .expect("REXX_UPSTREAM names the upstream tree whose api/ directory is compared");
    let api = PathBuf::from(upstream).join("api");
    assert!(api.is_dir(), "{} is not a directory", api.display());
    api
}

/// The kinds of line each tree has to yield, so a reading that finds nothing does not pass.
const KINDS: [&str; 8] = [
    "header",
    "macro",
    "typedef",
    "record",
    "field",
    "FunctionDecl",
    "CXXMethodDecl",
    "CXXConversionDecl",
];

#[test]
fn include_declares_the_names_of_the_upstream_headers() {
    let upstream = lines_of(&upstream_api());
    let ours = lines_of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../include"));
    for (side, lines) in [("upstream", &upstream), ("include/", &ours)] {
        for kind in KINDS {
            assert!(
                lines
                    .iter()
                    .any(|line| line.split(' ').next() == Some(kind)),
                "{side} yields no {kind} line"
            );
        }
    }
    let exceptions = exceptions();
    let mut used = vec![false; exceptions.len()];
    let mut failures = Vec::new();
    for (side, only) in [
        (Side::Upstream, upstream.difference(&ours)),
        (Side::Ours, ours.difference(&upstream)),
    ] {
        for line in only {
            let mut covered = false;
            for (index, (excepted, prefix, _)) in exceptions.iter().enumerate() {
                if (*excepted == side || *excepted == Side::Both) && covers(prefix, line) {
                    used[index] = true;
                    covered = true;
                }
            }
            if !covered {
                failures.push(format!("only {}: {line}", side.name()));
            }
        }
    }
    for ((side, prefix, _), used) in exceptions.iter().zip(used) {
        if !used {
            failures.push(format!("stale exception: {} {prefix}", side.name()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} difference(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

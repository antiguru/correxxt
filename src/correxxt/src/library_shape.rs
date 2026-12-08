//! The golden shape of the interpreter's own library, its provenance, the
//! messages Rust sends to library classes, and the leak guards.
//!
//! Four committed files back these tests, next to `Cargo.toml`:
//!
//! * `library-shape.txt`: one row per class and per method of each class
//!   scope, with the class and method flags and whether `.environment` holds
//!   the class itself under its name (`env=same`), another object
//!   (`env=other`), an entry the library names but never stored (`env=owed`)
//!   or nothing (`env=none`), then `.environment`'s and
//!   `.local`'s indexes in order.
//! * `library-resolution.txt`: per class, every message an instance and the
//!   class object resolve through the whole inheritance chain, one line per
//!   scope that answers, so that a method lost or answered from another scope
//!   changes a line.
//! * `library-origin.txt`: for the same rows, where each method comes from:
//!   `native` (a Rust method table), `entry:<name>` (a `LIBRARY REXX` entry
//!   point), `replacement:<file>` (a directive of the library's source file
//!   `<file>` under `src/lib/rexx/`), or `same-as:<row>` (the method
//!   object is the same one an earlier row holds, which is what a donation
//!   leaves). There is no separate `rust` origin: a Rust method is
//!   `native`.
//! * `library-sends.txt`: every message the Rust side sends in a file that
//!   reaches a library class by name or through a lookup helper (stream and
//!   queue resolution included), with the literal message of each call of a
//!   wrapper that sends its parameter (`WRAPPERS`), so that a new send shows
//!   in review.
//!
//! **Regenerating** is local: run
//! `REXX_UPDATE_GOLDEN=1 cargo nextest run -p correxxt library_shape`
//! and read the diff of the four files. On a mismatch without that variable
//! each test prints the whole new table.
//!
//! Every row is names and flags. No library source text is read or printed.

use crate::{ExecutableSource, Interp, ObjRef};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn manifest(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(file)
}

/// Compares `table` with the committed `file`, or rewrites the file under
/// `REXX_UPDATE_GOLDEN`.
fn check_golden(file: &str, table: &str) {
    let path = manifest(file);
    if std::env::var_os("REXX_UPDATE_GOLDEN").is_some_and(|value| !value.is_empty()) {
        std::fs::write(&path, table).unwrap_or_else(|e| panic!("writing {file}: {e}"));
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == table,
        "{file} does not match the live interpreter. Regenerate it locally with \
         `REXX_UPDATE_GOLDEN=1 cargo nextest run -p correxxt library_shape` and review the \
         diff. The table now is:\n{table}"
    );
}

/// One bootstrapped interpreter and the objects this module holds across its
/// sends, all rooted for as long as the module runs.
struct Probe {
    interp: Interp,
}

impl Probe {
    fn new() -> Self {
        let mut interp = Interp::new();
        interp
            .bootstrap_library()
            .expect("the library bootstrap runs");
        Probe { interp }
    }

    fn send(&mut self, to: ObjRef, name: &str, args: &[ObjRef]) -> ObjRef {
        let args: Vec<Option<ObjRef>> = args.iter().map(|a| Some(*a)).collect();
        let caller = self.interp.caller();
        let answered = self
            .interp
            .send_message(to, name.as_bytes(), None, &args, caller)
            .unwrap_or_else(|failure| panic!("{name} failed: {failure:?}"))
            .unwrap_or_else(|| panic!("{name} answered nothing"));
        self.interp.roots.activity_mut().push_temp(answered);
        answered
    }

    fn text(&mut self, value: ObjRef) -> String {
        String::from_utf8_lossy(&self.interp.to_text(value)).into_owned()
    }

    fn texts(&mut self, name: &str) -> Vec<String> {
        let directory = self
            .interp
            .dot_variable(name.as_bytes())
            .expect("a directory");
        let indexes = self.send(directory, "ALLINDEXES", &[]);
        let slots = self.interp.array_slots_of(indexes).expect("an array");
        slots
            .into_iter()
            .flatten()
            .map(|index| self.text(index))
            .collect()
    }

    fn array(&self, value: ObjRef) -> Vec<ObjRef> {
        self.interp
            .array_slots_of(value)
            .expect("an array")
            .into_iter()
            .flatten()
            .collect()
    }

    fn class_name(&mut self, class: ObjRef) -> String {
        let id = self.send(class, "ID", &[]);
        self.text(id).to_ascii_uppercase()
    }

    fn flag(&mut self, method: ObjRef, name: &str) -> u8 {
        let answer = self.send(method, name, &[]);
        u8::from(self.text(answer) != "0")
    }

    /// Every class the shape covers, by upper-case name: the REXX package's
    /// own table and every library program's table (which can disagree on a
    /// name), then each class `.environment` holds.
    fn classes(&mut self) -> BTreeMap<String, ObjRef> {
        let mut found: BTreeMap<String, ObjRef> = BTreeMap::new();
        let rexx = self.interp.rexx_package_object();
        let mut tables: Vec<Vec<(String, ObjRef)>> = Vec::new();
        let table = |data: &crate::package_state::PackageData| {
            data.classes
                .iter()
                .map(|(name, class)| (String::from_utf8_lossy(name).into_owned(), *class))
                .collect::<Vec<_>>()
        };
        if let Some(data) = self.interp.package_data(rexx) {
            tables.push(table(data));
        }
        for program in self.interp.library_programs.clone() {
            if let Some(data) = self.interp.program_data(program) {
                tables.push(table(data));
            }
        }
        for (name, class) in tables.into_iter().flatten() {
            found.entry(name).or_insert(class);
        }
        for name in self.texts(".ENVIRONMENT") {
            let Ok(value) = self.interp.dot_variable(format!(".{name}").as_bytes()) else {
                continue;
            };
            if value != ObjRef::NIL && self.interp.heap.is_class(value) {
                found.entry(name.to_ascii_uppercase()).or_insert(value);
            }
        }
        found
    }

    /// `1` for a class the REXX package holds publicly, `0` for one it holds
    /// without `PUBLIC`, and `native` for one only `.environment` holds.
    fn is_public(&mut self, name: &str) -> &'static str {
        let rexx = self.interp.rexx_package_object();
        let Some(data) = self.interp.package_data(rexx) else {
            return "native";
        };
        if data.public_classes.contains_key(name.as_bytes()) {
            "1"
        } else if data.classes.contains_key(name.as_bytes()) {
            "0"
        } else {
            "native"
        }
    }

    /// What `.environment` holds under the class name `name`: `same` for
    /// `class` itself, `other` for another object, `owed` for an entry the
    /// library names but never stored, `none` for nothing. Read as the
    /// directory's own lookup reads it, so an owed entry is not resolved.
    fn environment_entry(&mut self, name: &str, class: ObjRef) -> &'static str {
        use crate::dispatch::hash::{DirectoryEntry, Key, directory_get};
        let environment = self
            .interp
            .dot_variable(b".ENVIRONMENT")
            .expect("a directory");
        let seed = self.interp.hash_seed;
        match directory_get(
            &mut self.interp,
            environment,
            Key::new(seed, name.as_bytes()),
            None,
        ) {
            Ok((DirectoryEntry::Found(entry), _)) if entry == class => "same",
            Ok((DirectoryEntry::Found(entry), _)) if entry == ObjRef::NIL => "none",
            Ok((DirectoryEntry::Found(_), _)) => "other",
            Ok((DirectoryEntry::Owed, _)) => "owed",
            Ok((DirectoryEntry::Absent, _)) => "none",
            Err(failure) => panic!("reading .environment's {name}: {failure:?}"),
        }
    }

    /// Where `method` comes from: `"native"` for a method with no program.
    fn origin(&self, method: ObjRef) -> String {
        let Some(record) = self.interp.executable_sources.get(&method).copied() else {
            return "native".into();
        };
        let Some(installed) = record.installed else {
            return "native".into();
        };
        match self.interp.installed_executable_source(installed) {
            ExecutableSource::Directive { program, directive }
            | ExecutableSource::ConstantExpression { program, directive } => {
                if !self.interp.library_programs.contains(&program) {
                    return "outside-library".into();
                }
                let start = self
                    .interp
                    .programs
                    .get(program)
                    .and_then(|parsed| parsed.directives.get(directive))
                    .map(|directive| directive.clause_span.start);
                match start.and_then(correxxt_lib::file_at) {
                    Some(file) => format!("replacement:{file}"),
                    None => "outside-files".into(),
                }
            }
            ExecutableSource::External { .. } => {
                match self.interp.native_externals.get(&installed) {
                    Some(entry) => format!("entry:{}", entry.name),
                    None => "entry:unbound".into(),
                }
            }
            ExecutableSource::Native => "native".into(),
            other => format!("other:{other:?}"),
        }
    }

    /// The class whose `::CLASS` directive holds the directive `method` came
    /// from: the one a donation took it from.
    fn declaring_class(&self, method: ObjRef) -> Option<String> {
        let installed = self.interp.executable_sources.get(&method)?.installed?;
        let (ExecutableSource::Directive { program, directive }
        | ExecutableSource::ConstantExpression { program, directive }) =
            self.interp.installed_executable_source(installed)
        else {
            return None;
        };
        let parsed = self.interp.programs.get(program)?;
        parsed.directives[..directive.min(parsed.directives.len())]
            .iter()
            .rev()
            .find_map(|d| match &d.kind {
                correxxt_parse::DirectiveKind::Class(class) => {
                    Some(String::from_utf8_lossy(&class.name).to_ascii_uppercase())
                }
                _ => None,
            })
    }

    fn entry_name(&self, method: ObjRef) -> String {
        let installed = self
            .interp
            .executable_sources
            .get(&method)
            .and_then(|record| record.installed);
        installed
            .and_then(|id| self.interp.native_externals.get(&id))
            .map_or_else(|| "-".to_string(), |entry| entry.name.to_string())
    }
}

/// The shape, origin and resolution tables, built from one interpreter.
fn tables() -> (String, String, String) {
    let mut probe = Probe::new();
    let frame = probe.interp.roots.activity_mut().push_frame();
    let classes = probe.classes();

    // Identity: every reference to a name that this table holds is one object.
    let mut references: BTreeMap<String, std::collections::HashSet<ObjRef>> = BTreeMap::new();
    for (name, class) in &classes {
        references.entry(name.clone()).or_default().insert(*class);
    }
    let mut superclasses: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut metaclasses: BTreeMap<String, String> = BTreeMap::new();
    for (name, class) in &classes {
        let supers = probe.send(*class, "SUPERCLASSES", &[]);
        let mut names = Vec::new();
        for sup in probe.array(supers) {
            let sup_name = probe.class_name(sup);
            references.entry(sup_name.clone()).or_default().insert(sup);
            names.push(sup_name);
        }
        superclasses.insert(name.clone(), names);
        let meta = probe.send(*class, "METACLASS", &[]);
        let meta_name = probe.class_name(meta);
        references
            .entry(meta_name.clone())
            .or_default()
            .insert(meta);
        metaclasses.insert(name.clone(), meta_name);
    }
    for program in probe.interp.library_programs.clone() {
        if let Some(data) = probe.interp.program_data(program) {
            for (name, class) in data.classes.iter() {
                references
                    .entry(String::from_utf8_lossy(name).into_owned())
                    .or_default()
                    .insert(*class);
            }
        }
    }
    let environment: BTreeSet<String> = probe.texts(".ENVIRONMENT").into_iter().collect();
    for name in &environment {
        if let Ok(value) = probe.interp.dot_variable(format!(".{name}").as_bytes())
            && probe.interp.heap.is_class(value)
        {
            references
                .entry(name.to_ascii_uppercase())
                .or_default()
                .insert(value);
        }
    }

    let mut shape = String::from(
        "# The correxxt library shape. Generated: see library_shape.rs for how to regenerate.\n",
    );
    let mut origin =
        String::from("# Where each library method comes from. Generated: see library_shape.rs.\n");
    let mut resolution = String::from(
        "# What each library class's instances and class object resolve, by the scope that \
         answers. Generated: see library_shape.rs.\n",
    );
    let mut first_row: std::collections::HashMap<correxxt_core::MethodId, (String, u8)> =
        std::collections::HashMap::new();
    let mut rows: Vec<(String, Option<correxxt_core::MethodId>, String)> = Vec::new();
    for (name, class) in &classes {
        let mixin = u8::from(probe.interp.classes().is_mixin(*class));
        let abstract_ = u8::from(probe.interp.classes().is_abstract(*class));
        let public = probe.is_public(name);
        let identity = u8::from(references[name].len() == 1);
        let env = probe.environment_entry(name, *class);
        let annotations = probe.send(*class, "ANNOTATIONS", &[]);
        let indexes = probe.send(annotations, "ALLINDEXES", &[]);
        let mut notes = Vec::new();
        for index in probe.array(indexes) {
            let key = probe.text(index);
            let value = probe.send(annotations, "AT", &[index]);
            notes.push(format!("{key}={}", probe.text(value)));
        }
        notes.sort();
        let supers = superclasses[name].join(",");
        let notes = if notes.is_empty() {
            "-".to_string()
        } else {
            notes.join(",")
        };
        let _ = writeln!(
            shape,
            "class {name} public={public} mixin={mixin} abstract={abstract_} metaclass={} \
             supers={} annotations={notes} identity={identity} env={env}",
            metaclasses[name],
            if supers.is_empty() { "-" } else { &supers },
        );
        let _ = writeln!(resolution, "class {name}");
        for (side, label) in [(false, "instance"), (true, "class")] {
            let resolved = if side {
                probe.interp.classes().class_method_names(*class)
            } else {
                probe.interp.classes().instance_method_names(*class)
            };
            let mut by_scope: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for method_name in resolved {
                let found = if side {
                    probe
                        .interp
                        .classes()
                        .lookup_class_method(*class, &method_name)
                } else {
                    probe
                        .interp
                        .classes()
                        .lookup_instance_method(*class, &method_name)
                };
                let scope = match found {
                    Some((scope, _)) => probe.class_name(scope),
                    None => "-".to_string(),
                };
                // The blank and abuttal operators' names are a blank and
                // nothing, quoted so that a line still splits into its names.
                let shown = if method_name.is_empty() || method_name.contains(' ') {
                    format!("\"{method_name}\"")
                } else {
                    method_name
                };
                by_scope.entry(scope).or_default().push(shown);
            }
            for (scope, names) in by_scope {
                let _ = writeln!(resolution, "  {label} from {scope}: {}", names.join(" "));
            }
        }
        for (side, label) in [(false, "instance"), (true, "class")] {
            let names = if side {
                probe.interp.classes().own_class_method_names(*class)
            } else {
                probe.interp.classes().own_instance_method_names(*class)
            };
            for method_name in names {
                let found = if side {
                    probe
                        .interp
                        .classes()
                        .lookup_class_method(*class, &method_name)
                        .filter(|(scope, _)| scope == class)
                } else {
                    match probe
                        .interp
                        .classes()
                        .own_instance_slot(*class, &method_name)
                    {
                        Some(correxxt_classes::MethodSlot::Defined { scope, method }) => {
                            Some((scope, method))
                        }
                        _ => None,
                    }
                };
                let Some((scope, installed)) = found else {
                    let _ = writeln!(shape, "  {label} {method_name} unreachable");
                    rows.push((
                        format!("{name}.{label}.{method_name}"),
                        None,
                        "unreachable".into(),
                    ));
                    continue;
                };
                let record = crate::ExecutableRecord {
                    source: probe.interp.installed_executable_source(installed),
                    installed: Some(installed),
                    routine: None,
                    owns_installed: false,
                };
                let method = probe
                    .interp
                    .method_object(*class, side, method_name.as_bytes(), scope, record)
                    .expect("a Method object");
                probe.interp.roots.activity_mut().push_temp(method);
                let flags = [
                    ("private", "ISPRIVATE"),
                    ("protected", "ISPROTECTED"),
                    ("guarded", "ISGUARDED"),
                    ("abstract", "ISABSTRACT"),
                    ("constant", "ISCONSTANT"),
                    ("attribute", "ISATTRIBUTE"),
                    ("package", "ISPACKAGE"),
                ];
                let mut row = format!("  {label} {method_name}");
                for (text, message) in flags {
                    let value = probe.flag(method, message);
                    let _ = write!(row, " {text}={value}");
                }
                let entry = probe.entry_name(method);
                let _ = writeln!(shape, "{row} entry={entry}");
                let id = probe
                    .interp
                    .executable_sources
                    .get(&method)
                    .and_then(|record| record.installed);
                let key = format!("{name}.{label}.{method_name}");
                // The row a shared method object is attributed to: the class whose
                // directive declares it, then a mixin, then a class that holds it
                // at its own scope.
                let lexical = probe.declaring_class(method).is_some_and(|c| c == *name);
                let owned = u8::from(lexical) * 4 + mixin * 2 + u8::from(scope == *class);
                let where_from = probe.origin(method);
                if let Some(id) = id {
                    let canonical = first_row.entry(id).or_insert_with(|| (key.clone(), owned));
                    if canonical.1 < owned {
                        *canonical = (key.clone(), owned);
                    }
                }
                rows.push((key, id, where_from));
            }
        }
    }
    for (key, id, where_from) in rows {
        let shared = id
            .and_then(|id| first_row.get(&id))
            .filter(|(canonical, _)| *canonical != key);
        match shared {
            Some((canonical, _)) => {
                let _ = writeln!(origin, "{key} same-as:{canonical}");
            }
            None => {
                let _ = writeln!(origin, "{key} {where_from}");
            }
        }
    }
    // Directory iteration order is a hash order, so the names are sorted: one
    // row each, and an added or removed name is one line of diff.
    for (table, directory) in [("environment", ".ENVIRONMENT"), ("local", ".LOCAL")] {
        let mut names = probe.texts(directory);
        names.sort();
        for entry in names {
            let _ = writeln!(shape, "{table} {entry}");
        }
    }
    probe.interp.roots.activity_mut().pop_frame(frame);
    (shape, origin, resolution)
}

/// The library's classes, methods and flags, where each method comes from, and
/// what each class resolves, are what the three committed files say.
#[test]
fn library_shape_and_origin_match_the_goldens() {
    let (shape, origin, resolution) = tables();
    check_golden("library-shape.txt", &shape);
    check_golden("library-origin.txt", &origin);
    check_golden("library-resolution.txt", &resolution);
}

/// The tables are not empty, and every library method's directive lies in one
/// of the library's source files.
#[test]
fn library_shape_is_not_empty() {
    let (shape, origin, resolution) = tables();
    assert!(resolution.lines().filter(|l| l.contains(" from ")).count() > 100);
    assert!(shape.lines().filter(|l| l.starts_with("class ")).count() > 40);
    assert!(origin.lines().count() > 500);
    assert!(shape.lines().any(|l| l.starts_with("environment ")));
    assert!(shape.lines().any(|l| l.starts_with("local ")));
    assert!(!origin.contains(" outside-"));
}

/// Calls that hand back a library object by name or by route; a file that
/// makes one is scanned for sends.
const LOOKUPS: &[&str] = &[
    "rexx_package_class(",
    "dot_variable(b\".",
    "EnvScope::",
    "resolve_stream(",
    "local_route(",
    "standard_stream(",
];

/// Functions that send their own parameter as the message: the function and
/// the zero-based index of that parameter. Each call site is listed with its
/// literal message instead of the wrapper's own send.
const WRAPPERS: &[(&str, usize)] = &[
    ("send_to_stream", 2),
    ("send_to_queue", 1),
    ("frame_entry_into", 2),
    ("send_directive_message", 3),
];

/// Files that reach a library class by name, and the messages they send.
fn rust_sends() -> String {
    let root = manifest("src");
    let mut files = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).expect("src is readable").flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && path.file_name().is_some_and(|n| n != "tests.rs")
                && path.file_name().is_some_and(|n| n != "library_shape.rs")
            {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut rows = BTreeSet::new();
    for path in files {
        let text = std::fs::read_to_string(&path).expect("a source file");
        let name = path
            .strip_prefix(&root)
            .expect("under src")
            .to_string_lossy()
            .into_owned();
        rows.extend(sends_in(&name, &text));
    }
    let mut out = String::from(
        "# Messages sent from Rust in files that reach a library class by name. Generated: see \
         library_shape.rs.\n",
    );
    for row in rows {
        out.push_str(&row);
        out.push('\n');
    }
    out
}

/// The function a source line declares, if it does: any visibility, then
/// `const`, `async`, `unsafe` and `extern "..."` qualifiers, then `fn`.
fn declared_function(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("pub") {
        rest = match after.strip_prefix('(') {
            Some(inner) => inner.split_once(')').map_or(after, |(_, r)| r),
            None => after,
        }
        .trim_start();
    }
    loop {
        let before = rest;
        for qualifier in ["const ", "async ", "unsafe ", "default "] {
            if let Some(after) = rest.strip_prefix(qualifier) {
                rest = after.trim_start();
            }
        }
        if let Some(after) = rest.strip_prefix("extern ") {
            let after = after.trim_start();
            rest = match after.strip_prefix('"') {
                Some(quoted) => quoted.split_once('"').map_or(after, |(_, r)| r),
                None => after,
            }
            .trim_start();
        }
        if rest == before {
            break;
        }
    }
    let rest = rest.strip_prefix("fn ")?;
    Some(
        rest.chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect(),
    )
}

/// The rows (`file function message`) for one source file's text: every send
/// in a file that reaches a library object, and every call of a wrapper that
/// sends its parameter.
fn sends_in(name: &str, text: &str) -> BTreeSet<String> {
    let mut rows = BTreeSet::new();
    let live = text
        .split_once("#[cfg(test)]\nmod tests {")
        .map_or(text, |(live, _)| live);
    let reaches = |l: &&str| live.contains(l);
    if !LOOKUPS.iter().any(reaches) && !WRAPPERS.iter().any(|(w, _)| live.contains(w)) {
        return rows;
    }
    let mut function = String::from("-");
    let mut at = 0;
    while at < live.len() {
        let line_end = live[at..].find('\n').map_or(live.len(), |n| at + n);
        let line = &live[at..line_end];
        if let Some(declared) = declared_function(line) {
            function = declared;
        }
        let wrapper = WRAPPERS.iter().any(|(w, _)| *w == function);
        if !wrapper {
            for call in ["send_message(", "send_message_as_given("] {
                let mut from = at;
                while let Some(found) = live[from..line_end.max(from)].find(call) {
                    let start = from + found + call.len();
                    rows.insert(format!("{name} {function} {}", message_of(&live[start..])));
                    from = start;
                }
            }
        }
        for (wrapper, index) in WRAPPERS {
            let call = format!("{wrapper}(");
            let mut from = at;
            while let Some(found) = live[from..line_end.max(from)].find(&call) {
                let position = from + found;
                let start = position + call.len();
                from = start;
                let word_start = live[..position]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                if word_start && declared_function(line).is_none() {
                    let message = nth_argument(&live[start..], *index);
                    rows.insert(format!("{name} {function} {message}"));
                }
            }
        }
        at = line_end + 1;
    }
    rows
}

/// The second argument of the call whose text starts at `after`, spaces
/// squashed.
fn message_of(after: &str) -> String {
    nth_argument(after, 1)
}

/// The `index`th (zero-based) argument of the call whose text starts at
/// `after`, spaces squashed.
fn nth_argument(after: &str, index: usize) -> String {
    let mut depth = 0usize;
    let mut commas = 0;
    let mut token = String::new();
    for c in after.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' if depth == 0 => break,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                commas += 1;
                if commas > index {
                    break;
                }
                continue;
            }
            _ => {}
        }
        if commas == index && !c.is_whitespace() {
            token.push(c);
        }
    }
    let token = token.trim_start_matches('&');
    if token.is_empty() {
        "<unread>".into()
    } else {
        token.to_string()
    }
}

/// A send reached through a lookup helper, and a call of a wrapper, are listed
/// with their literal message; a send in a file that reaches nothing is not.
#[test]
fn the_sends_scan_sees_helper_reached_objects() {
    let reached = "\
fn probe(interp: &mut Interp) {
    let stream = interp.resolve_stream(&name, true, true)?;
    interp.send_message(stream, b\"PLANTED\", None, &[], caller)?;
    send_to_stream(
        interp,
        args,
        b\"PLANTEDWRAP\",
        true,
    )?;
}
fn send_to_stream(interp: &mut Interp, message: &[u8]) {
    interp.send_message(stream, message, None, &[], caller);
}
pub(crate) uns\
afe fn after() {
    interp.send_message(stream, b\"ATTRIBUTED\", None, &[], caller);
}
";
    let rows = sends_in("planted.rs", reached);
    assert!(rows.contains("planted.rs probe b\"PLANTED\""), "{rows:?}");
    assert!(
        rows.contains("planted.rs probe b\"PLANTEDWRAP\""),
        "{rows:?}"
    );
    assert!(
        rows.contains("planted.rs after b\"ATTRIBUTED\""),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.ends_with(" message")),
        "a wrapper's own send is listed: {rows:?}"
    );
    let unreached = "fn probe() { interp.send_message(x, b\"PLANTED\", None, &[], caller); }";
    assert!(sends_in("other.rs", unreached).is_empty());
}

/// A Rust send to a library class shows up in the committed list, so a new one
/// is reviewed against the contract the library keeps for it.
#[test]
fn library_sends_match_the_golden() {
    check_golden("library-sends.txt", &rust_sends());
}

/// Trimmed lines of the library program long enough to be distinctive.
fn library_source_lines() -> BTreeSet<String> {
    let mut lines = BTreeSet::new();
    for line in String::from_utf8_lossy(correxxt_lib::LIBRARY.source).lines() {
        let line = line.trim();
        if line.len() >= 14 {
            lines.insert(line.to_string());
        }
    }
    lines
}

/// How many lines of `output` are library source lines that no line of
/// `user_program` is, and `output` with each of those replaced by a marker.
/// Library text is never printed: a failure message shows only this.
fn redacted(output: &str, user_program: &str) -> (usize, String) {
    let library = library_source_lines();
    let mut count = 0;
    let mut shown = String::new();
    for line in output.lines() {
        let mut line = line.to_string();
        for source in &library {
            if !user_program.contains(source.as_str()) && line.contains(source.as_str()) {
                count += 1;
                line = line.replace(source.as_str(), "<library line>");
            }
        }
        shown.push_str(&line);
        shown.push('\n');
    }
    (count, shown)
}

/// A library frame names its method and scope and says no source is
/// available, whether the error is caught or reaches the top level, and
/// `Method~source` of a library method holds no lines
/// (`r[class.method.source]`). No library source text appears in anything a
/// program can read about a failure inside the library
/// (`r[cond.information.library.trace]`).
#[test]
fn a_failure_inside_the_library_renders_no_library_source() {
    let caught = "\
say 'S>' .bag~method('PUTALL')~source~items
say 'S>' .timespan~method('DAYS')~source~items
signal on syntax name trap
x = .timespan~fromDays('a')
exit
trap:
c = condition('O')
do f over c~stackFrames
  say 'F>' f~traceLine
end
do l over c~traceback; say 'TB>' l; end
say 'D>' c~message c~errorText c~position c~program
";
    let uncaught = "x = .timespan~fromDays('a')\n";
    let user = format!("{caught}{uncaught}");
    let mut output = String::new();
    for program in [caught, uncaught] {
        let outcome = crate::run_program(
            "/w/leak.rex",
            program.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        output.push_str(&String::from_utf8_lossy(&outcome.stdout));
        output.push_str(&String::from_utf8_lossy(&outcome.stderr));
    }
    let (count, shown) = redacted(&output, &user);
    assert_eq!(
        count, 0,
        "{count} library source line(s) reached the output (redacted):\n{shown}"
    );
    // Both probes of `Method~source` answer no lines.
    let source_rows = output.lines().filter(|l| *l == "S> 0").count();
    assert_eq!(
        source_rows, 2,
        "a library method held source (redacted):\n{shown}"
    );
    // Every frame and traceback entry that is not a line of the user's own
    // program is a library frame and says no source is available. The run
    // must have produced some.
    // What 101.24 and 101.25 show after the package, read from the table.
    let tails: Vec<String> = ["⟨101.24¦M¦S¦\u{1}⟩", "⟨101.25¦R¦\u{1}⟩"]
        .iter()
        .map(|marker| {
            let text = correxxt_inventory::errors::expand(marker);
            text[text.find('\u{1}').expect("the sentinel is in the text") + 1..].to_string()
        })
        .collect();
    let mut library_frames = 0;
    for line in output.lines() {
        let body = line
            .strip_prefix("F> ")
            .or_else(|| line.strip_prefix("TB> "));
        let Some(body) = body else { continue };
        let is_user = user
            .lines()
            .any(|u| !u.trim().is_empty() && body.contains(u.trim()));
        if is_user {
            continue;
        }
        library_frames += 1;
        assert!(
            tails.iter().any(|tail| body.ends_with(tail.as_str())),
            "a library frame renders text (redacted):\n{shown}"
        );
    }
    assert!(
        library_frames > 0,
        "no library frame was rendered (redacted):\n{shown}"
    );
    assert!(
        tails.iter().any(|tail| output.contains(tail.as_str())),
        "the uncaught run rendered no library frame (redacted):\n{shown}"
    );
}

/// The check above sees a library line when one is there.
#[test]
fn the_leak_check_finds_a_planted_library_line() {
    let lines = library_source_lines();
    assert!(lines.len() > 500, "the library source set is empty");
    let planted = lines.iter().next().expect("a line").clone();
    let (count, shown) = redacted(&format!("x\n{planted}\n"), "");
    assert_eq!(count, 1);
    assert!(!shown.contains(&planted), "the redaction printed the line");
    assert!(shown.contains("<library line>"));
    assert_eq!(redacted("nothing of the library here", "").0, 0);
}

/// Each class whose methods check their receiver (Deviation 206) owns exactly
/// the directives of its own source file that follow its `::CLASS`: the
/// range stops where that file ends, so a directive the next file starts
/// with, a floating `::METHOD` included, is never taken for one of the
/// class's methods, and no method of the file is left out.
#[test]
fn a_checked_class_owns_the_directives_of_its_own_file() {
    let probe = Probe::new();
    let interp = &probe.interp;
    assert_eq!(
        interp.checked_methods.len(),
        crate::CHECKED_CLASSES.len(),
        "every checked class is found in the library"
    );
    for checked in &interp.checked_methods {
        let class = String::from_utf8_lossy(checked.class);
        let parsed = interp
            .programs
            .get(checked.program)
            .expect("the checked class's program is loaded");
        let file_of = |index: usize| {
            parsed
                .directives
                .get(index)
                .and_then(|directive| correxxt_lib::file_at(directive.clause_span.start))
        };
        let own = file_of(checked.range.start - 1).expect("the class directive lies in a file");
        let owned: Vec<usize> = (checked.range.start..parsed.directives.len())
            .take_while(|&index| {
                file_of(index) == Some(own)
                    && !matches!(
                        parsed.directives[index].kind,
                        correxxt_parse::DirectiveKind::Class(_)
                    )
            })
            .collect();
        assert!(!owned.is_empty(), "{class} has methods in {own}");
        assert_eq!(
            checked.range,
            checked.range.start..checked.range.start + owned.len(),
            "{class}'s range is the directives of {own} that follow its ::CLASS"
        );
    }
}

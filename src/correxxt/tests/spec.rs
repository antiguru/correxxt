//! The specification checker: `spec/` is held to the checks the design lists,
//! and each check is shown to catch what it is for.

mod support;
mod watchdog;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use correxxt_spec::Problem;
use support::oracle::{Oracle, unfinished};

/// Where a rule ID is cited from: the file and 1-based line of each citation.
type Citations = BTreeMap<String, Vec<(PathBuf, usize)>>;

/// Every rule ID cited in tracked files under `src/`, `corpus/`, `bench/` or
/// `scripts/` of the repository at `repo`: the files the Rust workspace's tree held
/// before it moved to the root.
///
/// A citation is `spec:` followed by rule IDs, inside a `//` or `/* */`
/// comment in a `.rs` or `.rex` file, or on a `#` comment line in any other
/// file under a `testdata` or `*cases*` directory. Tracked files are the
/// ones `git ls-files` names, so an untracked file never counts.
///
/// # Panics
/// If `git ls-files` cannot run in `repo`.
fn citations(repo: &Path) -> Citations {
    let listing = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["ls-files", "-z", "--", "src", "corpus", "bench", "scripts"])
        .output()
        .expect("running git ls-files");
    assert!(
        listing.status.success(),
        "git ls-files failed in {}: {}",
        repo.display(),
        String::from_utf8_lossy(&listing.stderr)
    );
    let mut found = Citations::new();
    for name in listing.stdout.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let relative = PathBuf::from(String::from_utf8_lossy(name).into_owned());
        let comments = match relative.extension().and_then(|e| e.to_str()) {
            Some("rs") => Some(true),
            Some("rex") => Some(false),
            _ => None,
        };
        let in_data = relative
            .parent()
            .into_iter()
            .flat_map(Path::components)
            .filter_map(|c| c.as_os_str().to_str())
            .any(|c| c == "testdata" || c.contains("cases"));
        if comments.is_none() && !in_data {
            continue;
        }
        // Binary or non-UTF-8 files hold no comments to cite from.
        let Ok(text) = fs::read_to_string(repo.join(&relative)) else {
            continue;
        };
        if !text.contains("spec:") {
            continue;
        }
        let segments = match comments {
            Some(rust) => comments_of(&text, rust),
            None => text
                .lines()
                .enumerate()
                .filter(|(_, l)| l.trim_start().starts_with('#'))
                .map(|(i, l)| (i + 1, l.to_string()))
                .collect(),
        };
        for (line, segment) in segments {
            for id in cited_ids(&segment) {
                found
                    .entry(id)
                    .or_default()
                    .push((repo.join(&relative), line));
            }
        }
    }
    found
}

/// The text of every comment in `text`, with the line each segment is on.
///
/// The lexer carries its state across lines, so a `//` inside a string that
/// continues over several lines, or inside a raw string, is not a comment.
/// `rust` selects Rust's literals (ordinary strings with escapes, raw strings,
/// character literals against lifetimes); otherwise a `'` or `"` opens a Rexx
/// string, which ends at its closing quote or at the end of the line (a doubled
/// quote is a close and a reopen). Block comments nest in both.
fn comments_of(text: &str, rust: bool) -> Vec<(usize, String)> {
    enum State {
        Code,
        Block(usize),
        Str(char),
        Raw(usize),
    }
    let chars: Vec<char> = text.chars().collect();
    let mut line_of = Vec::with_capacity(chars.len());
    let mut line = 1;
    for c in &chars {
        line_of.push(line);
        if *c == '\n' {
            line += 1;
        }
    }
    let at = |i: usize| chars.get(i).copied();
    let ident = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = Vec::new();
    let mut state = State::Code;
    let mut segment = String::new();
    let mut segment_line = 1;
    let mut i = 0;
    while let Some(c) = at(i) {
        let here = line_of.get(i).copied().unwrap_or(1);
        match state {
            State::Block(depth) => {
                if c == '*' && at(i + 1) == Some('/') {
                    i += 2;
                    segment.push(' ');
                    state = if depth == 1 {
                        flush(&mut out, &mut segment, segment_line);
                        State::Code
                    } else {
                        State::Block(depth - 1)
                    };
                } else if c == '/' && at(i + 1) == Some('*') {
                    i += 2;
                    state = State::Block(depth + 1);
                } else if c == '\n' {
                    flush(&mut out, &mut segment, segment_line);
                    i += 1;
                    segment_line = here + 1;
                } else {
                    segment.push(c);
                    i += 1;
                }
            }
            State::Str(quote) => {
                if rust && c == '\\' {
                    i += 2;
                } else if c == quote {
                    i += 1;
                    state = State::Code;
                } else if !rust && c == '\n' {
                    state = State::Code;
                } else {
                    i += 1;
                }
            }
            State::Raw(hashes) => {
                if c == '"' && (1..=hashes).all(|k| at(i + k) == Some('#')) {
                    i += 1 + hashes;
                    state = State::Code;
                } else {
                    i += 1;
                }
            }
            State::Code => match c {
                '"' => {
                    i += 1;
                    state = State::Str('"');
                }
                'r' if rust
                    && {
                        let prev = i.checked_sub(1).and_then(at);
                        let before_b = prev == Some('b') && !ident(i.checked_sub(2).and_then(at));
                        !ident(prev) || before_b
                    }
                    && {
                        let mut k = i + 1;
                        while at(k) == Some('#') {
                            k += 1;
                        }
                        at(k) == Some('"')
                    } =>
                {
                    let mut k = i + 1;
                    while at(k) == Some('#') {
                        k += 1;
                    }
                    state = State::Raw(k - i - 1);
                    i = k + 1;
                }
                '\'' if rust => {
                    // A character literal is skipped; a lifetime is not one.
                    if at(i + 1) == Some('\\') {
                        i += 2;
                        while at(i).is_some_and(|s| s != '\'') {
                            i += 1;
                        }
                        i += 1;
                    } else if at(i + 2) == Some('\'') {
                        i += 3;
                    } else {
                        i += 1;
                    }
                }
                '\'' => {
                    i += 1;
                    state = State::Str('\'');
                }
                '/' if at(i + 1) == Some('/') => {
                    let mut k = i + 2;
                    let mut body = String::new();
                    while let Some(s) = at(k).filter(|s| *s != '\n') {
                        body.push(s);
                        k += 1;
                    }
                    flush(&mut out, &mut body, here);
                    i = k;
                }
                '/' if at(i + 1) == Some('*') => {
                    segment_line = here;
                    state = State::Block(1);
                    i += 2;
                }
                _ => i += 1,
            },
        }
    }
    flush(&mut out, &mut segment, segment_line);
    out
}

fn flush(out: &mut Vec<(usize, String)>, segment: &mut String, line: usize) {
    if !segment.trim().is_empty() {
        out.push((line, std::mem::take(segment)));
    }
    segment.clear();
}

/// The rule IDs a comment cites: those following each `spec:`, separated by
/// spaces or commas, up to the first word that is not an ID.
fn cited_ids(comment: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = comment;
    while let Some(at) = rest.find("spec:") {
        let before = rest.get(..at).and_then(|s| s.chars().next_back());
        let after = rest.get(at + "spec:".len()..).unwrap_or("");
        rest = after;
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        for word in after.split(|c: char| c.is_whitespace() || c == ',') {
            if word.is_empty() {
                continue;
            }
            let word = word.trim_matches(|c| matches!(c, '`' | '.' | ';' | ')' | '('));
            if !correxxt_spec::is_rule_id(word) {
                break;
            }
            ids.push(word.to_string());
        }
    }
    ids
}

fn problem(path: &Path, line: usize, message: String) -> Problem {
    Problem {
        path: path.to_path_buf(),
        line,
        message,
    }
}

/// Every check on the specification at `spec_root`: the page and cross-page
/// checks `correxxt_spec::load` makes, then that every rule has an example or a
/// cited test, that every citation names a rule, that every example's output
/// and exit code are what its page says, that deviations agree with rules and
/// the Deviations table, and that rule links resolve. The table is read from
/// `repo`; `cited` is every citation the checked tree is held to; `only` selects
/// the pages whose examples run, as [`examples_selected`] says.
fn check(spec_root: &Path, repo: &Path, cited: &Citations, only: Option<&OsStr>) -> Vec<Problem> {
    let (pages, mut problems) = correxxt_spec::load(spec_root);

    let defined: BTreeSet<&str> = pages
        .iter()
        .flat_map(|p| p.rules.iter().map(|r| r.id.as_str()))
        .collect();

    // 3: a rule has an example under it or a test citing it.
    for page in &pages {
        for rule in &page.rules {
            let exemplified = page.examples.iter().any(|e| e.rule == rule.id);
            if !exemplified && !cited.contains_key(&rule.id) {
                problems.push(problem(
                    &page.path,
                    rule.line,
                    format!("rule `{}` has no example and no test citing it", rule.id),
                ));
            }
        }
    }

    // 4: a citation names a rule.
    for (id, places) in cited {
        if !defined.contains(id.as_str()) {
            for (path, line) in places {
                problems.push(problem(
                    path,
                    *line,
                    format!("cites `{id}`, which is not a rule in the specification"),
                ));
            }
        }
    }

    // 5: examples run. The examples of every check in this process share its API
    // service, whose queues and registrations are global, so the checks take
    // turns.
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static EXAMPLES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = EXAMPLES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let run_dir = Scratch::new("run");
    for page in selected_pages(spec_root, &pages, only, &mut problems) {
        for example in &page.examples {
            if !runs_on_this_build(page) {
                continue;
            }
            if let Some(message) = run_example(page, example, &run_dir.0) {
                problems.push(problem(&page.path, example.line, message));
            }
        }
    }

    // 6: deviations.
    let table = fs::read_to_string(repo.join(support::deviations::TABLE)).unwrap_or_default();
    let table = support::deviations::parse(&table).unwrap_or_default();
    let registered = |n: u32| table.get(&n).is_some_and(|d| d.active);
    for page in &pages {
        for n in &page.front.deviations {
            let id_suffix = format!(".deviation.{n}");
            if !page
                .rules
                .iter()
                .any(|r| correxxt_spec::deviation_number(&r.id) == Some(*n))
            {
                problems.push(problem(
                    &page.path,
                    1,
                    format!("front matter lists deviation {n}, but no rule ends `{id_suffix}`"),
                ));
            }
            if !registered(*n) {
                problems.push(problem(
                    &page.path,
                    1,
                    format!("deviation {n} is not an active entry of the Deviations chapter"),
                ));
            }
        }
        for rule in &page.rules {
            if let Some(n) = correxxt_spec::deviation_number(&rule.id)
                && !page.front.deviations.contains(&n)
            {
                problems.push(problem(
                    &page.path,
                    rule.line,
                    format!(
                        "rule `{}` is a deviation the front matter does not list",
                        rule.id
                    ),
                ));
            }
        }
    }

    // 7: a `Deviation N` in prose names an entry of the register, which is active unless the
    // mention is in the chapter itself; the book links it to that entry, so it is not linked by
    // hand, and one that links a rule names the Deviation that rule states.
    let chapter = spec_root.join("src").join(correxxt_spec::DEVIATIONS_PAGE);
    for page in &pages {
        for m in &page.mentions {
            let n = m.number;
            match table.get(&n) {
                None => problems.push(problem(
                    &page.path,
                    m.line,
                    format!("`Deviation {n}` names no entry of the Deviations chapter"),
                )),
                Some(d) if !d.active && page.path != chapter => problems.push(problem(
                    &page.path,
                    m.line,
                    format!("`Deviation {n}` names a withdrawn Deviation"),
                )),
                Some(_) => {}
            }
            match m.link.as_deref().map(|l| (l, l.strip_prefix("r:"))) {
                Some((_, Some(id))) => {
                    let id = id.trim();
                    let states = correxxt_spec::deviation_number(id);
                    if states.is_some_and(|s| s != n) {
                        problems.push(problem(
                            &page.path,
                            m.line,
                            format!("`Deviation {n}` links `{id}`, a rule of another Deviation"),
                        ));
                    }
                }
                Some((target, None)) => problems.push(problem(
                    &page.path,
                    m.line,
                    format!(
                        "`Deviation {n}` is linked to `{target}` by hand; write it without a \
                         link, and the book links it to its entry"
                    ),
                )),
                None => {}
            }
        }
    }

    // 8: links resolve.
    for page in &pages {
        for link in &page.links {
            if !defined.contains(link.id.as_str()) {
                problems.push(problem(
                    &page.path,
                    link.line,
                    format!("link to `{}`, which is not a rule", link.id),
                ));
            }
        }
    }

    problems
}

/// The value of `REXX_SPEC_ONLY` where it is set and not empty, such as `native/`, which
/// limits the examples run of the repository's specification to the pages under that path of
/// `spec/src`, for a local run of a few pages. The other checks hold for every
/// page either way. A fixture tree is checked whole whatever it says.
fn spec_only() -> Option<std::ffi::OsString> {
    std::env::var_os("REXX_SPEC_ONLY").filter(|v| !v.is_empty())
}

/// Whether the examples of `page`, under `spec_root`, are run: every page's when `only` is
/// `None`, and otherwise those of the pages under the path `only` of `spec_root/src`, matched by
/// whole components, so `native` selects `native/x.md` and not `natives.md`.
fn examples_selected(spec_root: &Path, page: &correxxt_spec::Page, only: Option<&OsStr>) -> bool {
    let Some(only) = only else {
        return true;
    };
    let src = spec_root.join("src");
    page.path
        .strip_prefix(&src)
        .unwrap_or(&page.path)
        .starts_with(only)
}

/// The pages of `pages` whose examples run under `only`, as [`examples_selected`] says. A
/// selection that matches no page is a problem naming it, so a value that names a page wrongly,
/// such as one without its `.md`, does not pass having run nothing.
fn selected_pages<'p>(
    spec_root: &Path,
    pages: &'p [correxxt_spec::Page],
    only: Option<&OsStr>,
    problems: &mut Vec<Problem>,
) -> Vec<&'p correxxt_spec::Page> {
    let selected: Vec<_> = pages
        .iter()
        .filter(|p| examples_selected(spec_root, p, only))
        .collect();
    if let Some(only) = only
        && selected.is_empty()
    {
        problems.push(problem(
            &spec_root.join("src"),
            0,
            format!(
                "the page selection `{}` matches no page",
                only.to_string_lossy()
            ),
        ));
    }
    selected
}

/// Points this process's API connection at a service of its own, so the
/// examples that use external data queues never reach the user's service, and
/// starts [`start_cleanup`]'s watcher. The directory is directly under the temp
/// directory, so the service's socket path does not depend on where the
/// checkout is; a temp directory long enough to put that path past the
/// platform's limit is an error. The daemon is built first when the target
/// directory lacks it or the `rxqueue` next to it, not when either is stale: a
/// developer machine can run the examples against an old `rxqueue` filter until
/// the next build (CI builds fresh).
///
/// # Panics
/// If the socket path is too long or the daemon cannot be built; every later
/// call panics with the same message.
fn private_service() {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static CHOSEN: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    let chosen = CHOSEN.get_or_init(|| {
        let dir = service_dir();
        let socket = correxxt_rxapi::transport::unix::socket_path(
            &dir,
            correxxt_rxapi::message::wire::PROTOCOL_VERSION,
        );
        // A Unix socket address holds 108 bytes, the last of them a NUL.
        if socket.as_os_str().len() > 107 {
            return Err(format!(
                "the API service's socket path {} is longer than 107 bytes: \
                 set TMPDIR to a shorter directory",
                socket.display()
            ));
        }
        let daemon = daemon_path();
        if !daemon.is_file() || !daemon.with_file_name("rxqueue").is_file() {
            build_daemon(&daemon)?;
        }
        correxxt::use_api_service(&dir, &daemon);
        start_cleanup();
        Ok(())
    });
    if let Err(message) = chosen {
        panic!("{message}");
    }
}

/// The `rxapi` binary beside the interpreter binary.
fn daemon_path() -> PathBuf {
    rexx_path().with_file_name("rxapi")
}

/// Starts, once per process, a watcher that stops this process's API service and removes its
/// directory and its scratch directories once this process has ended. The watcher is no
/// descendant of this process and has a process group of its own: a run stopped by killing the
/// test process and its descendants (a tool's stop, a timeout) kills the test but not the
/// watcher, which then still cleans up.
fn start_cleanup() {
    use std::os::unix::process::CommandExt;
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        // The shell starts the watcher in the background and exits, so the watcher's parent is
        // no longer this process. A scratch directory is `correxxt-spec-<what>-<pid>-<n>`.
        let _ = Command::new("sh")
            .arg("-c")
            .arg(
                "( while kill -0 \"$0\" 2>/dev/null; do sleep 1; done; \
                 [ -d \"$1\" ] && REXX_API_DIR=\"$1\" \"$2\" --stop >/dev/null 2>&1; \
                 rm -rf \"$1\"; \
                 for d in \"$3\"/correxxt-spec-*-\"$0\"-*; do rm -rf \"$d\"; done ) &",
            )
            .arg(std::process::id().to_string())
            .arg(service_dir())
            .arg(daemon_path())
            .arg(std::env::temp_dir())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .status();
    });
}

/// Builds `correxxt-rxapi`'s `rxapi` and `rxqueue` binaries next to `daemon`,
/// the path of the `rxapi` binary in a profile directory of a target
/// directory, with that profile and target directory. Cargo's lock on the
/// target directory makes test processes that build it at the same time wait
/// for each other.
///
/// # Errors
/// If `daemon` is not in a profile directory of a target directory, cargo
/// cannot run, or the build fails or leaves either file missing; the message
/// of a failed build holds cargo's standard error.
fn build_daemon(daemon: &Path) -> Result<(), String> {
    let in_target = daemon
        .parent()
        .and_then(|p| Some((p.parent()?, p.file_name()?.to_str()?)));
    let Some((target_dir, profile)) = in_target else {
        return Err(format!(
            "{} is not in a profile directory of a target directory",
            daemon.display()
        ));
    };
    let profile = if profile == "debug" { "dev" } else { profile };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(&cargo)
        .args([
            "build",
            "--locked",
            "-p",
            "correxxt-rxapi",
            "--bin",
            "rxapi",
            "--bin",
            "rxqueue",
        ])
        .args(["--profile", profile])
        .arg("--target-dir")
        .arg(target_dir)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", Path::new(&cargo).display()))?;
    if output.status.success() && daemon.is_file() && daemon.with_file_name("rxqueue").is_file() {
        return Ok(());
    }
    Err(format!(
        "building {} failed ({}):\n{}",
        daemon.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Output as the spec compares it: the line numbers and the number of levels
/// of the class library are unspecified (`r[cond.information.library]`), so
/// a traceback line that shows them is compared without them. The text of a
/// message is unspecified too (`r[conv.error.text]`), so an error report line
/// is compared only up to the colon after its numbers, as the corpus compares
/// a run's error stream, and a built-in level of a traceback, which a build
/// may show or not (`r[class.stackframe.builtin]`), is dropped; a trace line
/// stays whole.
fn library_lines_normalised(bytes: &[u8]) -> String {
    let cut = support::error_text::cut_report_lines(bytes);
    String::from_utf8_lossy(&support::normalize_library_lines(&cut)).into_owned()
}

/// The `rexx` that `REXX_SPEC_REXX` names, where it is set and not empty: the examples then run on
/// that build, such as a release's unpacked archive, and not on this one's.
fn given_rexx() -> Option<PathBuf> {
    std::env::var_os("REXX_SPEC_REXX")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The `rexx` command the examples run on or find on their `PATH`.
fn rexx_path() -> PathBuf {
    given_rexx().unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_rexx")))
}

/// Runs one example in process with an empty standard input, bounded as the
/// corpus runs are. `None` when stdout is exactly the output block (its lines,
/// each followed by one `\n`) and the exit code is `rc`. An example marked
/// `defect=#N` is the reverse: a mismatch is expected, and a match is reported
/// so the marker is removed. The program gets [`environment_with_tools`]: the
/// interpreter's `rexx` and `rxqueue` first on `PATH` and `REXX_API_DIR` naming
/// the private service. All examples of the run share that service's `SESSION`
/// queue, so an example that leaves lines on it changes `QUEUED()` in later
/// ones: an example drains what it queues.
fn run_example(
    page: &correxxt_spec::Page,
    example: &correxxt_spec::Example,
    directory: &Path,
) -> Option<String> {
    private_service();
    let name = format!("{}:{}", page.path.display(), example.line);
    let text = example.program.clone().into_bytes();
    let outcome = if given_rexx().is_some() || watchdog::changes_priority(&text) || forks(&text) {
        run_in_a_child(&text, example.line, directory)
    } else {
        let invocation = correxxt::Invocation::none()
            .with_directory(directory.to_path_buf())
            .with_environment(environment_with_tools())
            .with_input(correxxt::ProgramInput::Bytes(Vec::new()));
        watchdog::run_bounded(&name, text, invocation)
    };
    if let Some(report) =
        watchdog::unfinished(&outcome, &format!("example under `{}`", example.rule))
    {
        return Some(report);
    }
    let actual = library_lines_normalised(&outcome.stdout);
    let expected = library_lines_normalised(example.output.as_bytes());
    let matches = actual == expected && outcome.exit_code == example.rc;
    if let Some(issue) = example.defect {
        return matches.then(|| {
            format!(
                "example under `{}`: defect #{issue} no longer reproduces: remove the marker",
                example.rule
            )
        });
    }
    if matches {
        return None;
    }
    let mut message = format!(
        "example under `{}` disagrees with its output block",
        example.rule
    );
    if actual != expected {
        message.push_str(&format!(
            "\n  expected output: {:?}\n  actual output:   {:?}",
            example.output, actual
        ));
    }
    if outcome.exit_code != example.rc {
        message.push_str(&format!(
            "\n  expected rc: {}\n  actual rc:   {}",
            example.rc, outcome.exit_code
        ));
    }
    if !outcome.stderr.is_empty() {
        message.push_str(&format!(
            "\n  stderr: {:?}",
            String::from_utf8_lossy(&outcome.stderr)
        ));
    }
    Some(message)
}

/// Whether `text` names `SysFork`, which a program that this process runs may not call
/// (`r[util.sysfork.deviation.42]`).
fn forks(text: &[u8]) -> bool {
    text.windows(7)
        .any(|window| window.eq_ignore_ascii_case(b"SysFork"))
}

/// An example run as [`run_example`] runs the others but by [`rexx_path`] in a process of its own,
/// from a file named for its `line` in `directory` that is removed afterwards: every example of a
/// [`given_rexx`], and one that changes the priority of the process
/// ([`watchdog::changes_priority`]), since in this process every example run after it would run at
/// the priority it set, which this process cannot raise again, and one that forks ([`forks`]).
fn run_in_a_child(text: &[u8], line: usize, directory: &Path) -> correxxt::Outcome {
    let program = directory.join(format!("example-{line}.rex"));
    fs::write(&program, text).expect("the example's program is writable");
    let outcome = watchdog::run_bounded_child_of(
        &rexx_path(),
        &program,
        directory,
        environment_with_tools(),
        b"",
    );
    fs::remove_file(&program).expect("the example's program is removable");
    outcome
}

/// The directory of this process's private API service: the one `private_service`
/// makes the interpreter use, and the one a command's `rexx` and `rxqueue` are
/// told to use through `REXX_API_DIR`, so that they reach the same queues.
fn service_dir() -> PathBuf {
    service_dir_of(std::process::id())
}

/// The service directory of the test process `pid`.
fn service_dir_of(pid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("correxxt-spec-api-{pid}"))
}

/// The process's environment with the directory of `rexx`, which also holds
/// `rxqueue`, in front of `PATH`, so that a spec example's commands `rexx` and
/// `rxqueue` find the interpreter's own tools the way the oracle's examples
/// find the oracle's (see [`path_with_oracle_bin`]).
fn environment_with_tools() -> Vec<(Vec<u8>, Vec<u8>)> {
    use std::os::unix::ffi::OsStrExt;
    let bin = rexx_path()
        .parent()
        .expect("rexx has a directory")
        .to_path_buf();
    let mut path_seen = false;
    let mut environment: Vec<(Vec<u8>, Vec<u8>)> = std::env::vars_os()
        .filter(|(name, _)| name != "TZ")
        .map(|(name, value)| {
            if name == "PATH" {
                path_seen = true;
                let mut dirs = vec![bin.clone()];
                dirs.extend(std::env::split_paths(&value));
                let joined = std::env::join_paths(dirs).expect("joining PATH");
                (name.as_bytes().to_vec(), joined.as_bytes().to_vec())
            } else {
                (name.as_bytes().to_vec(), value.as_bytes().to_vec())
            }
        })
        .collect();
    if !path_seen {
        let dirs = [
            bin.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ];
        let joined = std::env::join_paths(dirs).expect("joining PATH");
        environment.push((b"PATH".to_vec(), joined.as_bytes().to_vec()));
    }
    // The zone the oracle run of an example reads under.
    environment.push((b"TZ".to_vec(), support::PINNED_ZONE.as_bytes().to_vec()));
    // The oracle's library directory is on `LD_LIBRARY_PATH` of an oracle run, so an example that
    // looks for a native library there finds it on this side too; the fixture's directory is on
    // both sides' path.
    let oracle_lib = Path::new(env!("REXX_ORACLE_ROOT")).join("lib");
    let mut loader_path = vec![oracle_lib];
    loader_path.push(spec_fixture().to_path_buf());
    if let Some(inherited) = std::env::var_os("LD_LIBRARY_PATH") {
        loader_path.extend(std::env::split_paths(&inherited));
    }
    environment.retain(|(name, _)| name != b"LD_LIBRARY_PATH");
    environment.push((
        b"LD_LIBRARY_PATH".to_vec(),
        std::env::join_paths(loader_path)
            .expect("joining LD_LIBRARY_PATH")
            .as_bytes()
            .to_vec(),
    ));
    environment.retain(|(name, _)| name != b"REXX_API_DIR");
    environment.push((
        b"REXX_API_DIR".to_vec(),
        service_dir().as_os_str().as_bytes().to_vec(),
    ));
    environment
}

/// The directory holding the spec's fixture libraries (`spec/fixture/specfixture.cpp`), built
/// once per process by `scripts/build-spec-fixture.sh`, which leaves an up-to-date build alone.
/// The examples of the native chapter load them by name, so the directory is on the loader path
/// of both the interpreter's and the oracle's runs. The fixture compiles against this
/// repository's `include/`, so it is always built and no example is skipped.
///
/// # Panics
/// If the script cannot run or fails.
fn spec_fixture() -> &'static Path {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT.get_or_init(|| {
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("spec-fixture");
        let output = Command::new(repo_root().join("scripts/build-spec-fixture.sh"))
            .arg("--out")
            .arg(&out)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("running build-spec-fixture.sh");
        assert!(
            output.status.success(),
            "build-spec-fixture.sh failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        out
    })
}

/// A scratch directory removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn next() -> usize {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        COUNTER.fetch_add(1, Ordering::Relaxed)
    }

    fn new(what: &str) -> Scratch {
        start_cleanup();
        let n = Scratch::next();
        let dir =
            std::env::temp_dir().join(format!("correxxt-spec-{what}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("creating a scratch directory");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root exists")
}

fn render(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|p| format!("{}:{}: {}", p.path.display(), p.line, p.message))
        .collect::<Vec<_>>()
        .join("\n")
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a file has a parent")).expect("creating directories");
    fs::write(path, text).expect("writing a file");
}

/// A specification tree holding the introduction and one builtin page, `body`
/// after front matter, with a `SUMMARY.md` listing both.
fn tree_with_page(scratch: &Scratch, body: &str) -> PathBuf {
    tree_with_front(scratch, "", body)
}

/// As `tree_with_page`, with `front` (whole `key: value` lines) added to the
/// builtin page's front matter.
fn tree_with_front(scratch: &Scratch, front: &str, body: &str) -> PathBuf {
    let root = scratch.0.join("spec");
    write(&root.join("withdrawn.txt"), "");
    write(
        &root.join("src/SUMMARY.md"),
        "# Summary\n\n- [Intro](introduction.md)\n- [T](builtins/t.md)\n",
    );
    write(
        &root.join("src/introduction.md"),
        "---\nelement: \"Introduction\"\nkind: chapter\n---\n\n# Introduction\n",
    );
    write(
        &root.join("src/builtins/t.md"),
        &format!("---\nelement: T\nkind: builtin\n{front}---\n\n{body}"),
    );
    root
}

fn page_with_example(rexx: &str, output: &str) -> String {
    format!("r[bif.t.one]\nA rule.\n\n```rexx\n{rexx}\n```\n\n```output{output}\n```\n")
}

/// The problems for a tree holding the one example, checked as
/// [`check_fixture`] checks.
fn check_example(rexx: &str, output: &str) -> Vec<Problem> {
    let scratch = Scratch::new("example");
    let root = tree_with_page(&scratch, &page_with_example(rexx, output));
    check_fixture(&root)
}

/// [`check`] of a fixture tree against the real repository's Deviations
/// table, held to no citations: the repository's citations name rules of the
/// specification, which a fixture tree does not hold.
fn check_fixture(spec_root: &Path) -> Vec<Problem> {
    check(spec_root, &repo_root(), &Citations::new(), None)
}

/// The child half of `a_killed_test_process_tree_leaves_no_directory_behind`: the service
/// directory with a file in it, a scratch directory, then a line on stdout and a wait for the kill.
#[test]
#[ignore = "the child half of a test, run by a_killed_test_process_tree_leaves_no_directory_behind"]
#[expect(
    clippy::disallowed_methods,
    reason = "a wait to be killed, not a clock"
)]
fn child_makes_its_directories_and_waits() {
    private_service();
    fs::create_dir_all(service_dir()).expect("the service directory");
    fs::write(service_dir().join("socket"), "").expect("a file in it");
    let scratch = Scratch::new("child");
    fs::write(scratch.0.join("file"), "").expect("a file in the scratch directory");
    println!("ran");
    std::thread::sleep(std::time::Duration::from_secs(60));
}

/// A run can be stopped by killing its processes and their descendants (a tool's stop button, a
/// timeout): the test process's service directory and scratch directories are removed anyway,
/// since the watcher that removes them is no descendant of the test process.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a real watcher's real cleanup, polled"
)]
fn a_killed_test_process_tree_leaves_no_directory_behind() {
    use std::io::BufRead;
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "child_makes_its_directories_and_waits",
            "--ignored",
            "--nocapture",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the child runs");
    let pid = child.id();
    let service = service_dir_of(pid);
    let scratch = std::env::temp_dir().join(format!("correxxt-spec-child-{pid}-0"));
    // The harness writes lines of its own around the child's.
    let ran = std::io::BufReader::new(child.stdout.take().expect("the child's stdout"))
        .lines()
        .any(|line| line.is_ok_and(|line| line == "ran"));
    if !ran {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(ran, "the child did not reach its wait");
    assert!(
        service.is_dir() && scratch.is_dir(),
        "the child made no directories"
    );
    let mut tree = support::process_tree::descendants(pid);
    tree.push(pid);
    let killed = Command::new("kill")
        .arg("-KILL")
        .args(tree.iter().map(u32::to_string))
        .status()
        .expect("kill runs");
    assert!(killed.success(), "killing {tree:?} failed");
    child.wait().expect("the child ends");
    let removed = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        !service.exists() && !scratch.exists()
    });
    // Not left behind for the next run.
    let _ = fs::remove_dir_all(&service);
    let _ = fs::remove_dir_all(&scratch);
    assert!(
        removed,
        "{} or {} outlived its killed test process tree",
        service.display(),
        scratch.display()
    );
}

#[test]
fn the_specification_holds() {
    let repo = repo_root();
    let problems = check(
        &repo.join("spec"),
        &repo,
        &citations(&repo),
        spec_only().as_deref(),
    );
    assert!(
        problems.is_empty(),
        "the specification has {} problem(s):\n{}",
        problems.len(),
        render(&problems)
    );
}

#[test]
fn a_seeded_defect_is_caught() {
    let repo = repo_root();
    let scratch = Scratch::new("seeded");
    let copy = scratch.0.join("spec");
    copy_tree(&repo.join("spec"), &copy);
    let summary = fs::read_to_string(copy.join("src/SUMMARY.md")).expect("SUMMARY.md");
    write(
        &copy.join("src/SUMMARY.md"),
        &format!("{summary}- [Seeded](builtins/seeded.md)\n"),
    );
    write(
        &copy.join("src/builtins/seeded.md"),
        "---\nelement: Seeded\nkind: builtin\n---\n\n\
         r[bif.seeded.uncited]\nNothing exercises this.\n\n\
         r[bif.seeded.wrong]\nSee [nothing](r:bif.nope).\n\n\
         ```rexx\nsay 'a'\n```\n\n```output\nb\n```\n",
    );
    // Only the seeded page's examples run: the wrong output is the one defect that needs
    // them, and the count then does not depend on the rest of the specification.
    let problems = check(
        &copy,
        &repo,
        &citations(&repo),
        Some(OsStr::new("builtins/seeded.md")),
    );
    let text = render(&problems);
    assert_eq!(
        problems.len(),
        3,
        "exactly the three seeded defects:\n{text}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("bif.seeded.uncited") && p.message.contains("example")),
        "{text}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("\"a\\n\"") && p.message.contains("\"b\\n\"")),
        "{text}"
    );
    assert!(
        problems.iter().any(|p| p.message.contains("bif.nope")),
        "{text}"
    );
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .status()
        .expect("running git");
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn citations_are_comments_in_tracked_files() {
    let scratch = Scratch::new("citations");
    let repo = &scratch.0;
    git(repo, &["init", "-q"]);
    write(
        &repo.join("src/a/src/lib.rs"),
        "// spec: bif.x.line-comment\n\
         /* spec: bif.x.block, bif.x.second */\n\
         /// spec: bif.x.doc\n\
         fn f(spec: &str) {}\n\
         fn g() { let s = \"// spec: bif.x.in-string\"; }\n\
         fn h() {} // spec: bif.x.trailing.\n",
    );
    write(
        &repo.join("src/a/tests/cases/k.txt"),
        "# spec: bif.x.hash\nspec: bif.x.not-comment\n",
    );
    write(
        &repo.join("src/a/tests/other/k.txt"),
        "# spec: bif.x.wrong-dir\n",
    );
    write(
        &repo.join("src/a/tests/t.rex"),
        "/* spec: bif.x.rex */\nsay 1\n",
    );
    write(&repo.join("docs/notes.rs"), "// spec: bif.x.outside-rust\n");
    git(repo, &["add", "."]);
    git(repo, &["commit", "-q", "-m", "tracked"]);
    write(
        &repo.join("src/a/src/untracked.rs"),
        "// spec: bif.x.untracked\n",
    );

    let found = citations(repo);
    let ids: Vec<&str> = found.keys().map(String::as_str).collect();
    assert_eq!(
        ids,
        [
            "bif.x.block",
            "bif.x.doc",
            "bif.x.hash",
            "bif.x.line-comment",
            "bif.x.rex",
            "bif.x.second",
            "bif.x.trailing"
        ],
        "{found:?}"
    );
    let at = found.get("bif.x.line-comment").expect("cited");
    assert_eq!(at, &[(repo.join("src/a/src/lib.rs"), 1)]);
}

#[test]
fn comment_markers_inside_literals_are_not_comments() {
    let multi = "let s = \"first \\\n    // spec: bif.x.continued\\\n    /* spec: bif.x.block */\";\n// spec: bif.x.real\n";
    let found = comments_of(multi, true);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 4);
    let raw = "let s = r#\"\n// spec: bif.x.raw \"quoted\"\n\"#;\nfn f<'a>(x: &'a str) {} // spec: bif.x.after\n";
    let found = comments_of(raw, true);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("bif.x.after"));
    let rex = "say '/* spec: bif.x.str */' /* spec: bif.x.rex-real */\nsay \"it''s\" /* spec: bif.x.two\n   bif.x.three */\n";
    let found = comments_of(rex, false);
    assert_eq!(found.len(), 3, "{found:?}");
    assert_eq!((found[0].0, found[1].0, found[2].0), (1, 2, 3));
}

#[test]
fn the_checker_s_own_fixtures_cite_nothing() {
    let found = citations(&repo_root());
    let own = repo_root().join("src/correxxt/tests/spec.rs");
    let from_here: Vec<_> = found
        .iter()
        .filter(|(_, places)| places.iter().any(|(p, _)| *p == own))
        .collect();
    assert!(from_here.is_empty(), "{from_here:?}");
}

#[test]
fn an_example_reading_stdin_ends() {
    let problems = check_example("parse pull x; say \"[\" || x || \"]\"", "\n[]");
    assert!(problems.is_empty(), "{}", render(&problems));
}

/// An example that calls SysSetPriority runs in a process of its own: it sets the greatest
/// niceness there is, and this process, which runs every later example of the check, keeps the
/// one it had.
#[cfg(target_os = "linux")]
#[test]
fn an_example_changing_the_priority_leaves_this_process_alone() {
    let niceness = || rustix::process::getpriority_process(None).expect("this process's niceness");
    let before = niceness();
    assert_ne!(
        before, 19,
        "this process already has the niceness the example sets"
    );
    let problems = check_example(
        "call SysSetPriority 1, -19\nsay SysQueryProcess('PPRIO')",
        "\n19",
    );
    assert!(problems.is_empty(), "{}", render(&problems));
    assert_eq!(niceness(), before);
}

#[test]
fn an_example_printing_nothing_has_an_empty_output_block() {
    let problems = check_example("nop", "");
    assert!(problems.is_empty(), "{}", render(&problems));
}

#[test]
fn the_exit_code_is_compared() {
    let ok = check_example("exit 3", " rc=3");
    assert!(ok.is_empty(), "{}", render(&ok));
    let bad = check_example("exit 4", " rc=3");
    assert_eq!(bad.len(), 1, "{}", render(&bad));
    assert!(bad[0].message.contains('3') && bad[0].message.contains('4'));
}

#[test]
fn a_defect_example_that_still_fails_is_accepted() {
    let ok = check_example("say 'a'", " defect=#7\nb");
    assert!(ok.is_empty(), "{}", render(&ok));
    let rc = check_example("exit 4", " defect=#7 rc=3");
    assert!(rc.is_empty(), "{}", render(&rc));
}

#[test]
fn a_defect_example_that_now_passes_is_reported() {
    let bad = check_example("say 'a'", " defect=#7\na");
    assert_eq!(bad.len(), 1, "{}", render(&bad));
    assert!(
        bad[0].message.contains("defect #7 no longer reproduces"),
        "{}",
        bad[0].message
    );
}

/// `REXX_SPEC_ONLY` selects pages of the repository's specification, not of a fixture tree:
/// this test binary, run again with it set to a path no fixture page is under, still finds
/// the fixtures' mismatches, and with the oracle gate on the oracle's too.
#[test]
fn a_page_selection_leaves_the_fixture_checks_whole() {
    let mut fixtures = vec![
        "the_exit_code_is_compared",
        "a_defect_example_that_now_passes_is_reported",
        "a_missing_final_newline_is_a_mismatch_shown_on_both_sides",
    ];
    if oracle_gate_on() {
        fixtures.push("an_example_the_oracle_answers_differently_is_reported_unless_a_deviation");
    }
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .arg("--exact")
        .args(&fixtures)
        .env("REXX_SPEC_ONLY", "native/")
        .output()
        .expect("running the test binary again");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && report.contains(&format!("{} passed", fixtures.len())),
        "the fixture checks under REXX_SPEC_ONLY:\n{report}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A page selection matches whole path components: `built` selects nothing under
/// `builtins/`, which is reported, and `builtins` selects the fixture page there.
#[test]
fn a_page_selection_matches_whole_path_components() {
    let scratch = Scratch::new("selection");
    let root = tree_with_page(&scratch, &page_with_example("say 'a'", "\nb"));
    let check_under = |only: &str| {
        check(
            &root,
            &repo_root(),
            &Citations::new(),
            Some(OsStr::new(only)),
        )
    };
    let partial = check_under("built");
    assert_eq!(partial.len(), 1, "{}", render(&partial));
    assert!(
        partial[0].message.contains("`built` matches no page"),
        "{}",
        partial[0].message
    );
    let whole = check_under("builtins");
    assert_eq!(whole.len(), 1, "{}", render(&whole));
}

/// The words after an error report's numbers are not compared
/// (`r[conv.error.text]`): an output block may hold other words, or none, but
/// not other numbers.
#[test]
fn an_error_report_line_is_compared_up_to_its_numbers() {
    let program = "say 'Error 42 running f line 1:  Some words.'; say 'Error 42.3:  More.'";
    let other_words = check_example(program, "\nError 42 running f line 1:  Other.\nError 42.3:");
    assert!(other_words.is_empty(), "{}", render(&other_words));
    let other_code = check_example(program, "\nError 42 running f line 1:\nError 42.2:  More.");
    assert_eq!(other_code.len(), 1, "{}", render(&other_code));
}

#[test]
fn a_malformed_defect_marker_is_reported() {
    let bad = check_example("say 'a'", " defect=7\na");
    assert_eq!(bad.len(), 1, "{}", render(&bad));
    assert!(bad[0].message.contains("defect=#N"), "{}", bad[0].message);
}

#[test]
fn a_missing_final_newline_is_a_mismatch_shown_on_both_sides() {
    // The block `x` means "x\n"; this program writes "x" with no newline.
    let problems = check_example("call charout , 'x'", "\nx");
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    let m = &problems[0].message;
    assert!(m.contains("\"x\\n\"") && m.contains("\"x\""), "{m}");
    // And the reverse: the program writes a newline the block does not hold.
    let reverse = check_example("say 'x'", "");
    assert_eq!(reverse.len(), 1, "{}", render(&reverse));
    let m = &reverse[0].message;
    assert!(m.contains("\"\"") && m.contains("\"x\\n\""), "{m}");
}

#[test]
fn deviations_match_rules_and_the_table() {
    let scratch = Scratch::new("deviations");
    let root = scratch.0.join("spec");
    write(&root.join("withdrawn.txt"), "");
    write(
        &root.join("src/SUMMARY.md"),
        "# S\n\n- [T](builtins/t.md)\n",
    );
    // Deviation 1 is active and has its rule; 2 has a rule but is not
    // listed; 5 is listed with its rule but withdrawn; 999 is listed, absent
    // from the table, and has no rule.
    write(
        &root.join("src/builtins/t.md"),
        "---\nelement: T\nkind: builtin\ndeviations: [1, 5, 999]\n---\n\n\
         ## Deviations\n\n\
         r[bif.t.deviation.1]\nRule.\n\n```rexx\nnop\n```\n\n```output\n```\n\n\
         r[bif.t.deviation.2]\nRule.\n\n```rexx\nnop\n```\n\n```output\n```\n\n\
         r[bif.t.deviation.5]\nRule.\n\n```rexx\nnop\n```\n\n```output\n```\n",
    );
    let problems = check_fixture(&root);
    let text = render(&problems);
    assert_eq!(problems.len(), 4, "{text}");
    assert!(
        problems.iter().any(|p| p.message.contains("deviation.999")),
        "{text}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("999") && p.message.contains("active entry")),
        "{text}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("deviation 5 ") && p.message.contains("active entry")),
        "{text}"
    );
    assert!(
        problems.iter().any(|p| p.message.contains("deviation.2")),
        "{text}"
    );
}

#[test]
fn deviation_mentions_name_entries_and_are_not_linked_by_hand() {
    let scratch = Scratch::new("mentions");
    // Deviation 4 is active and 2 withdrawn; 999999 is not in the table. A
    // mention in a code span or a code block is not prose.
    let root = tree_with_front(
        &scratch,
        "deviations: [109]\n",
        "# T\n\n\
         T keeps Deviation 4 and Deviation\n2, not Deviation 999999, nor\n\
         [Deviation 36](../deviations.md#36-strings-and-numbers-are-value-based); and\n\
         [Deviation 109](r:bif.t.deviation.109) but not [Deviation 4](r:bif.t.deviation.109).\n\
         `Deviation 999998` is code.\n\n\
         ## Deviations\n\n\
         r[bif.t.deviation.109]\nRule.\n\n```rexx\nsay 'Deviation 999997'\n```\n\n\
         ```output\nDeviation 999997\n```\n",
    );
    let problems = check_fixture(&root);
    let text = render(&problems);
    let has = |line: usize, what: &str| {
        problems
            .iter()
            .any(|p| p.line == line && p.message.contains(what))
    };
    assert_eq!(problems.len(), 4, "{text}");
    assert!(has(9, "`Deviation 2` names a withdrawn"), "{text}");
    assert!(has(10, "`Deviation 999999` names no entry"), "{text}");
    assert!(has(11, "`Deviation 36` is linked to"), "{text}");
    assert!(
        has(12, "`Deviation 4` links `bif.t.deviation.109`"),
        "{text}"
    );
}

/// The active Deviations that still lack a spec rule, a model and a witness, while #1566 adds
/// their checks. Remove a number once its check lands; no number may be added.
const AWAITING_CHECKS: &[u32] = &[22, 24];

/// Every active Deviation is checked by something that would catch drift: a spec rule whose ID
/// ends `.deviation.N` (which has an example or a citing test), a model test or gate table that
/// it licenses, or a witness in `licensed_divergences.rs`. One that none of them can check here
/// is marked `untestable` in the table, and then has none of them.
#[test]
fn every_active_deviation_is_checked() {
    let repo = repo_root();
    let (pages, _) = correxxt_spec::load(&repo.join("spec"));
    let ruled: BTreeSet<u32> = pages
        .iter()
        .flat_map(|page| &page.rules)
        .filter_map(|rule| correxxt_spec::deviation_number(&rule.id))
        .collect();
    let table = support::deviations::load(&repo);
    let mut problems = Vec::new();
    for (number, row) in &table {
        if !row.active {
            continue;
        }
        let checked = ruled.contains(number) || !row.models.is_empty() || !row.witnesses.is_empty();
        if row.untestable && checked {
            problems.push(format!(
                "Deviation {number} is marked untestable but has a rule, model or witness"
            ));
        } else if !row.untestable && !checked && !AWAITING_CHECKS.contains(number) {
            problems.push(format!(
                "Deviation {number} has no rule ending `.deviation.{number}`, no model and no \
                 witness, and is not marked untestable"
            ));
        } else if checked && AWAITING_CHECKS.contains(number) {
            // A check that lands elsewhere must take the number off the list, or the list
            // stops saying which Deviations are still unchecked.
            problems.push(format!(
                "Deviation {number} is checked now; remove it from AWAITING_CHECKS"
            ));
        }
    }
    for number in AWAITING_CHECKS {
        if !table
            .get(number)
            .is_some_and(|row| row.active && !row.untestable)
        {
            problems.push(format!(
                "Deviation {number} awaits a check but is not an active, testable row"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("creating a directory");
    for entry in fs::read_dir(from).expect("reading a directory") {
        let entry = entry.expect("a directory entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copying a file");
        }
    }
}

/// Whether the oracle gate is on: `REXX_SPEC_ORACLE` set, non-empty and not `0`.
fn oracle_gate_on() -> bool {
    std::env::var_os("REXX_SPEC_ORACLE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Whether `page` is in the experimental chapter, `spec/src/experimental/`.
fn in_experimental_chapter(page: &correxxt_spec::Page) -> bool {
    page.path
        .parent()
        .is_some_and(|dir| dir.file_name().is_some_and(|name| name == "experimental"))
}

/// Whether `page` is in the ooSockets chapter, `spec/src/oosockets/`.
fn in_oosockets_chapter(page: &correxxt_spec::Page) -> bool {
    page.path
        .parent()
        .is_some_and(|dir| dir.file_name().is_some_and(|name| name == "oosockets"))
}

/// Whether `page` is in a chapter about what the oracle does not have: the
/// experimental features, and ooSockets, which ooRexx's 5.3.0 release leaves
/// out.
fn in_chapter_the_oracle_lacks(page: &correxxt_spec::Page) -> bool {
    in_experimental_chapter(page) || in_oosockets_chapter(page)
}

/// Whether the examples of `page` run on this build: those of the experimental
/// chapter run on a nightly build only, since the stable build refuses the
/// features, and so do those of the ooSockets chapter, since the stable build
/// does not ship the package (`docs/design/experimental.md`,
/// `r[oosockets.index.nightly]`).
fn runs_on_this_build(page: &correxxt_spec::Page) -> bool {
    correxxt::NIGHTLY || !in_chapter_the_oracle_lacks(page)
}

/// Whether `example` is marked `no-oracle`, is on a page of the experimental
/// or the ooSockets chapter, whose features the oracle does not have, or is
/// under a deviation rule its page lists: the rule's ID ends `.deviation.N` and
/// `N` is in the page's `deviations`.
fn exempt_from_the_oracle(page: &correxxt_spec::Page, example: &correxxt_spec::Example) -> bool {
    example.no_oracle
        || in_chapter_the_oracle_lacks(page)
        || correxxt_spec::deviation_number(&example.rule)
            .is_some_and(|n| page.front.deviations.contains(&n))
}

/// The Deviation whose rule `example` is under, where `page` lists it: the
/// rule's ID ends `.deviation.N` and `N` is in the page's `deviations`.
fn listed_deviation(page: &correxxt_spec::Page, example: &correxxt_spec::Example) -> Option<u32> {
    correxxt_spec::deviation_number(&example.rule).filter(|n| page.front.deviations.contains(n))
}

/// `PATH` with the oracle's `bin` directory in front, so that a spec example's
/// `::requires "rxregexp.cls"` finds the library the way a real program does.
/// It also puts the oracle's own tools (`rexx`, `rxqueue`) first for the
/// commands that an example sends to `system`.
fn path_with_oracle_bin(oracle: &Oracle) -> std::ffi::OsString {
    let mut dirs = vec![oracle.bin_dir().to_path_buf()];
    match std::env::var_os("PATH") {
        Some(path) => dirs.extend(std::env::split_paths(&path)),
        // No PATH: keep the search the shell would have had without one.
        None => dirs.extend(["/usr/bin", "/bin"].map(PathBuf::from)),
    }
    std::env::join_paths(dirs).expect("joining PATH")
}

/// The oracle's library directory, then the fixture's, as an oracle run's `LD_LIBRARY_PATH`.
fn loader_path_with_fixture(oracle: &Oracle) -> std::ffi::OsString {
    std::env::join_paths(std::iter::once(oracle.lib_dir()).chain([spec_fixture()]))
        .expect("joining LD_LIBRARY_PATH")
}

/// Runs every example under `spec_root` on the oracle, with empty standard
/// input, and reports each whose stdout is not exactly the output block or
/// whose exit code is not `rc`. An example under a rule `….deviation.N`
/// whose page lists `N` in its `deviations` is the place the oracle is known
/// to answer differently, and is exempt. An example marked `upstream=#N` is
/// expected to be answered differently, and is reported when it is not. An
/// example the oracle does not finish is reported, marked or not. `only`
/// selects the pages, as [`examples_selected`] says.
fn oracle_disagreements(spec_root: &Path, oracle: &Oracle, only: Option<&OsStr>) -> Vec<Problem> {
    let (pages, mut problems) = correxxt_spec::load(spec_root);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "spec-oracle-{}-{}",
        std::process::id(),
        Scratch::next()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("creating the oracle program directory");
    let mut n = 0;
    for page in selected_pages(spec_root, &pages, only, &mut problems) {
        for example in &page.examples {
            // A listed deviation's example runs too, so that one the oracle
            // now answers as shown is reported as stale.
            let deviation = listed_deviation(page, example);
            if deviation.is_none() && exempt_from_the_oracle(page, example) {
                continue;
            }
            if example.no_oracle || in_chapter_the_oracle_lacks(page) {
                continue;
            }
            n += 1;
            let file = dir.join(format!("example-{n}.rex"));
            fs::write(&file, &example.program).expect("writing an example program");
            let outcome = oracle.run_within_env(
                &file,
                &[],
                None,
                support::oracle::ORACLE_DEADLINE,
                &[
                    ("PATH", path_with_oracle_bin(oracle)),
                    ("LD_LIBRARY_PATH", loader_path_with_fixture(oracle)),
                ],
            );
            // Before the marker is read: an oracle run that did not finish is
            // no answer, and an `upstream=#N` example would take it for the
            // difference it expects.
            if let Some(unfinished) = unfinished(&outcome, "the oracle's run") {
                // An oracle that hangs or crashes on a Deviation's example
                // shows the difference, unless the example is to agree.
                if deviation.is_some() && !example.alike {
                    continue;
                }
                problems.push(problem(
                    &page.path,
                    example.line,
                    format!("example under `{}`: {unfinished}", example.rule),
                ));
                continue;
            }
            let code = outcome.exit_code();
            let mut message = String::new();
            if library_lines_normalised(&outcome.stdout)
                != library_lines_normalised(example.output.as_bytes())
            {
                message.push_str(&format!(
                    "\n  expected output: {:?}\n  oracle output:   {:?}",
                    example.output,
                    String::from_utf8_lossy(&outcome.stdout)
                ));
            }
            if code != example.rc {
                message.push_str(&format!(
                    "\n  expected rc: {}\n  oracle rc:   {code}",
                    example.rc
                ));
            }
            if let Some(number) = deviation {
                if example.alike && !message.is_empty() {
                    problems.push(problem(
                        &page.path,
                        example.line,
                        format!(
                            "example under `{}` is marked `alike`, but the oracle answers it otherwise: \
                             remove the marker if it shows Deviation {number}{message}",
                            example.rule
                        ),
                    ));
                } else if !example.alike && message.is_empty() {
                    problems.push(problem(
                        &page.path,
                        example.line,
                        format!(
                            "example under `{}`: the oracle answers it as shown, so it no longer shows Deviation {number}: \
                             narrow or withdraw the Deviation, mark the example `alike` if it shows only the \
                             rule's context, or move it out of the rule",
                            example.rule
                        ),
                    ));
                }
            } else if example.alike {
                problems.push(problem(
                    &page.path,
                    example.line,
                    format!(
                        "example under `{}` is marked `alike`, but its rule is not a listed Deviation's",
                        example.rule
                    ),
                ));
            } else if let Some(issue) = example.upstream {
                if message.is_empty() {
                    problems.push(problem(
                        &page.path,
                        example.line,
                        format!(
                            "example under `{}`: the oracle answers it as shown, so upstream=#{issue} is stale: remove the marker",
                            example.rule
                        ),
                    ));
                }
            } else if !message.is_empty() {
                problems.push(problem(
                    &page.path,
                    example.line,
                    format!(
                        "example under `{}` is answered differently by the oracle, and the rule is not a deviation{message}",
                        example.rule
                    ),
                ));
            }
        }
    }
    let _ = fs::remove_dir_all(&dir);
    problems
}

#[test]
fn examples_agree_with_the_oracle_or_are_deviations() {
    if !oracle_gate_on() {
        eprintln!("note: REXX_SPEC_ORACLE is not set; the examples were not run on the oracle");
        return;
    }
    let oracle = support::oracle::locate();
    let repo = repo_root();
    let problems = oracle_disagreements(&repo.join("spec"), &oracle, spec_only().as_deref());
    assert!(
        problems.is_empty(),
        "{} example(s) differ on the oracle:\n{}",
        problems.len(),
        render(&problems)
    );
}

#[test]
fn an_example_the_oracle_answers_differently_is_reported_unless_a_deviation() {
    if !oracle_gate_on() {
        eprintln!("note: REXX_SPEC_ORACLE is not set; the oracle self-test was skipped");
        return;
    }
    let oracle = support::oracle::locate();
    let scratch = Scratch::new("oracle-seeded");
    let root = tree_with_page(&scratch, &page_with_example("say 1/3", "\nx"));
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    let m = &problems[0].message;
    assert!(
        m.contains("bif.t.one") && m.contains("\"x\\n\"") && m.contains("0.3333333"),
        "{m}"
    );

    // The same disagreement under a deviation rule the page lists is exempt;
    // an rc mismatch under a non-deviation rule is reported.
    let root = tree_with_front(
        &scratch,
        "deviations: [1]\n",
        "r[bif.t.two]\nA rule.\n\n```rexx\nexit 2\n```\n\n```output\n```\n\n\
         ## Deviations\n\n\
         r[bif.t.deviation.1]\nA rule.\n\n```rexx\nsay 1/3\n```\n\n```output\nx\n```\n",
    );
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    assert!(
        problems[0].message.contains("bif.t.two"),
        "{}",
        problems[0].message
    );
    assert!(
        problems[0].message.contains("oracle rc:   2"),
        "{}",
        problems[0].message
    );

    // A defect marker is not an oracle exemption: the wrong body is reported.
    let root = tree_with_page(&scratch, &page_with_example("say 1/3", " defect=#7\nx"));
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));

    // Under a deviation rule the page does not list, it is reported.
    let root = tree_with_page(
        &scratch,
        "## Deviations\n\n\
         r[bif.t.deviation.1]\nA rule.\n\n```rexx\nsay 1/3\n```\n\n```output\nx\n```\n",
    );
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    assert!(
        problems[0].message.contains("bif.t.deviation.1"),
        "{}",
        problems[0].message
    );
}

/// An example under a listed Deviation that the oracle answers as shown is
/// reported as stale unless it is marked `alike`, and an `alike` example is
/// reported where the oracle answers it otherwise or where its rule is not a
/// listed Deviation's.
#[test]
fn a_deviation_example_the_oracle_answers_as_shown_is_reported_unless_alike() {
    if !oracle_gate_on() {
        eprintln!("note: REXX_SPEC_ORACLE is not set; the oracle self-test was skipped");
        return;
    }
    let oracle = support::oracle::locate();
    let scratch = Scratch::new("oracle-alike");
    let deviation = |output: &str| {
        format!(
            "## Deviations\n\n\
             r[bif.t.deviation.1]\nA rule.\n\n```rexx\nsay 1\n```\n\n```output{output}\n```\n"
        )
    };
    let listed = |body: &str| tree_with_front(&scratch, "deviations: [1]\n", body);

    let problems = oracle_disagreements(&listed(&deviation("\n1")), &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    assert!(
        problems[0].message.contains("no longer shows Deviation 1"),
        "{}",
        problems[0].message
    );

    let problems = oracle_disagreements(&listed(&deviation(" alike\n1")), &oracle, None);
    assert!(problems.is_empty(), "{}", render(&problems));

    let problems = oracle_disagreements(&listed(&deviation(" alike\n2")), &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    assert!(
        problems[0]
            .message
            .contains("is marked `alike`, but the oracle answers it otherwise"),
        "{}",
        problems[0].message
    );

    let root = tree_with_page(&scratch, &page_with_example("say 1", " alike\n1"));
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    assert!(
        problems[0]
            .message
            .contains("its rule is not a listed Deviation's"),
        "{}",
        problems[0].message
    );
}

/// An example the oracle does not finish is reported, with what the oracle
/// printed, even where an `upstream=#N` marker expects it to answer
/// otherwise.
#[test]
fn an_example_the_oracle_does_not_finish_is_reported_though_marked_upstream() {
    if !oracle_gate_on() {
        eprintln!("note: REXX_SPEC_ORACLE is not set; the oracle self-test was skipped");
        return;
    }
    let oracle = support::oracle::locate();
    let scratch = Scratch::new("oracle-unfinished");
    let root = tree_with_page(
        &scratch,
        &page_with_example(
            "say 'printed before the hang'\ndo forever\nend",
            " upstream=#7\nprinted before the hang",
        ),
    );
    let problems = oracle_disagreements(&root, &oracle, None);
    assert_eq!(problems.len(), 1, "{}", render(&problems));
    let m = &problems[0].message;
    assert!(
        m.contains("bif.t.one")
            && m.contains("did not finish")
            && m.contains("printed before the hang"),
        "{m}"
    );
}

#[test]
fn only_a_listed_deviation_rule_is_exempt_from_the_oracle() {
    let page = |deviations: &str, rule: &str| {
        let heading = if rule.contains(".deviation.") {
            "## Deviations\n\n"
        } else {
            ""
        };
        let text = format!(
            "---\nelement: T\nkind: builtin\n{deviations}---\n\n{heading}\
             r[{rule}]\nA rule.\n\n```rexx\nnop\n```\n\n```output\n```\n"
        );
        correxxt_spec::parse_page(Path::new("builtins/t.md"), &text)
    };
    let exempt = |deviations: &str, rule: &str| {
        let page = page(deviations, rule).expect("the page parses");
        exempt_from_the_oracle(&page, &page.examples[0])
    };
    assert!(exempt("deviations: [1]\n", "bif.t.deviation.1"));
    assert!(!exempt("", "bif.t.deviation.1"));
    assert!(!exempt("deviations: [2]\n", "bif.t.deviation.1"));
    assert!(!exempt("deviations: [1]\n", "bif.t.one"));
    // A defect marker does not exempt an example from the oracle.
    let marked = correxxt_spec::parse_page(
        Path::new("builtins/t.md"),
        "---\nelement: T\nkind: builtin\n---\n\n\
         r[bif.t.one]\nA rule.\n\n```rexx\nnop\n```\n\n```output defect=#7\n```\n",
    )
    .expect("the page parses");
    assert_eq!(marked.examples[0].defect, Some(7));
    assert!(!exempt_from_the_oracle(&marked, &marked.examples[0]));
    // An ID that only contains `.deviation.` is not a deviation rule at all:
    // the page does not parse, so no example of it reaches the oracle.
    assert!(page("deviations: [1]\n", "bif.t.deviation.pending").is_err());
}

#[test]
fn a_page_about_what_the_oracle_lacks_is_exempt_from_it() {
    let page = |path: &str| {
        let text = "---\nelement: T\nkind: builtin\n---\n\n\
                    r[bif.t.one]\nA rule.\n\n```rexx\nnop\n```\n\n```output\n```\n";
        correxxt_spec::parse_page(Path::new(path), text).expect("the page parses")
    };
    for chapter in ["experimental", "oosockets"] {
        let page = page(&format!("spec/src/{chapter}/t.md"));
        assert!(
            exempt_from_the_oracle(&page, &page.examples[0]),
            "{chapter}"
        );
    }
    let plain = page("spec/src/builtins/t.md");
    assert!(!exempt_from_the_oracle(&plain, &plain.examples[0]));
}

/// A specification tree holding the introduction and one page of the
/// experimental chapter, `body` after front matter.
fn tree_with_experimental_page(scratch: &Scratch, body: &str) -> PathBuf {
    tree_with_page_in(scratch, "experimental", body)
}

/// A specification tree holding the introduction and one page of the chapter
/// `chapter`, `body` after front matter.
fn tree_with_page_in(scratch: &Scratch, chapter: &str, body: &str) -> PathBuf {
    let root = scratch.0.join("spec");
    write(&root.join("withdrawn.txt"), "");
    write(
        &root.join("src/SUMMARY.md"),
        &format!("# Summary\n\n- [Intro](introduction.md)\n- [T]({chapter}/t.md)\n"),
    );
    write(
        &root.join("src/introduction.md"),
        "---\nelement: \"Introduction\"\nkind: chapter\n---\n\n# Introduction\n",
    );
    write(
        &root.join(format!("src/{chapter}/t.md")),
        &format!("---\nelement: T\nkind: concept\n---\n\n{body}"),
    );
    root
}

/// A page of the experimental chapter has its examples checked on a nightly
/// build and left alone on a stable one: a right answer passes on both, a
/// wrong one fails on nightly only. The program is the one that is read
/// differently on the two.
#[test]
fn an_experimental_pages_examples_run_on_nightly_only() {
    let check_page = |output: &str| {
        let scratch = Scratch::new("experimental-page");
        let body = page_with_example(
            "say c2x(\"41\"U)\n::options experimental unicode_literals",
            output,
        )
        .replace("bif.t.one", "exp.t.one");
        check_fixture(&tree_with_experimental_page(&scratch, &body))
    };
    let right = check_page("\n41");
    assert!(right.is_empty(), "{}", render(&right));
    let wrong = check_page("\nx");
    assert_eq!(
        wrong.len(),
        usize::from(correxxt::NIGHTLY),
        "{}",
        render(&wrong)
    );
}

/// A page of the ooSockets chapter has its examples checked on a nightly build
/// and left alone on a stable one, which does not ship the package
/// (spec: oosockets.index.nightly): a right answer passes on both, a wrong one
/// fails on nightly only. The program fails on the stable build, so an example
/// run there would fail whatever its output.
#[test]
fn an_oosockets_pages_examples_run_on_nightly_only() {
    let check_page = |output: &str| {
        let scratch = Scratch::new("oosockets-page");
        let body = page_with_example("say .TCPSocket~id\n::requires \"oosockets.cls\"", output)
            .replace("bif.t.one", "oosockets.t.one");
        check_fixture(&tree_with_page_in(&scratch, "oosockets", &body))
    };
    let right = check_page("\nTCPSOCKET");
    assert!(right.is_empty(), "{}", render(&right));
    let wrong = check_page("\nx");
    assert_eq!(
        wrong.len(),
        usize::from(correxxt::NIGHTLY),
        "{}",
        render(&wrong)
    );
}

/// The features of the parser and the pages of the experimental chapter, one
/// page per feature named for it, agree in both directions.
#[test]
fn the_experimental_chapter_has_a_page_for_each_feature_and_no_other() {
    let dir = repo_root().join("spec/src/experimental");
    let mut pages: Vec<String> = fs::read_dir(&dir)
        .expect("reading the experimental chapter")
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name != "index.md")
        .collect();
    let mut features: Vec<String> = correxxt_parse::Feature::ALL
        .iter()
        .map(|feature| format!("{}.md", feature.name().to_lowercase().replace('_', "-")))
        .collect();
    pages.sort();
    features.sort();
    assert_eq!(pages, features);
}

#[test]
fn the_deviations_chapter_and_table_agree() {
    let repo = repo_root();
    let chapter = fs::read_to_string(repo.join(support::deviations::CHAPTER))
        .expect("reading the Deviations chapter");
    let headings = support::deviations::chapter_headings(&chapter);
    let in_chapter: BTreeMap<u32, bool> = headings.iter().copied().collect();
    assert_eq!(
        in_chapter.len(),
        headings.len(),
        "a Deviation number is a heading twice"
    );
    let in_table: BTreeMap<u32, bool> = support::deviations::load(&repo)
        .into_iter()
        .map(|(n, d)| (n, d.active))
        .collect();
    assert_eq!(
        in_chapter, in_table,
        "the chapter's `## N.` headings and the table's rows (number, active) differ"
    );
}

#[test]
fn a_chapter_heading_is_matched_in_its_own_format() {
    let text = "## 4. An entry\n## 5. Withdrawn\n### 6. Deeper\n7. Prose\n## Intro\n";
    assert_eq!(
        support::deviations::chapter_headings(text),
        [(4, true), (5, false)]
    );
    let table = "# comment\n4\tactive\t-\t-\n5\twithdrawn\tstream_model\ta,b\n";
    let rows = support::deviations::parse(table).expect("a table");
    assert!(rows[&4].active && !rows[&5].active);
    assert_eq!(rows[&5].witnesses, ["a", "b"]);
    assert!(support::deviations::parse("4\tactive\t-\t-\n4\tactive\t-\t-\n").is_err());
    assert!(support::deviations::parse("4\tlive\t-\t-\n").is_err());
}

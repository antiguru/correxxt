//! Where a `::REQUIRES` name is looked for: the routes it is searched over,
//! the extensions appended to it, and the name the file is then known by.

/// The extension a `::REQUIRES` tries ahead of every other, and the one
/// thing that makes a `::REQUIRES` search differ from an external call's.
const REQUIRES_EXTENSION: &str = ".cls";

/// The extensions appended, in order.
const DEFAULT_EXTENSIONS: [&str; 2] = [".REX", ".rex"];

/// The current directory's entry, which stays this literal rather than an
/// expanded path.
const CURRENT_DIRECTORY: &str = ".";

/// The path entries a `::REQUIRES` inside a package at `program_dir` is
/// searched over, in order: the requiring program's own directory, the current
/// directory, `REXX_PATH`, then `PATH`.
#[cfg(all(test, unix))]
pub(crate) fn search_entries(
    program_dir: Option<&str>,
    rexx_path: Option<&str>,
    sys_path: Option<&str>,
) -> Vec<String> {
    search_entries_with(program_dir, None, rexx_path, sys_path)
}

/// `search_entries` with an embedding instance's `EXTERNAL_CALL_PATH`,
/// searched after the current directory and before `REXX_PATH`.
pub(crate) fn search_entries_with(
    program_dir: Option<&str>,
    call_path: Option<&str>,
    rexx_path: Option<&str>,
    sys_path: Option<&str>,
) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    let mut push = |entry: &str| {
        if !entry.is_empty() {
            entries.push(entry.to_string());
        }
    };
    if let Some(dir) = program_dir {
        push(dir);
    }
    push(CURRENT_DIRECTORY);
    for path in [call_path, rexx_path, sys_path].into_iter().flatten() {
        #[cfg(not(windows))]
        for entry in path.split(':') {
            push(entry);
        }
        #[cfg(windows)]
        {
            let bytes = narrow(path);
            if let Some(path) = crate::paths::os_str(&bytes) {
                for entry in std::env::split_paths(path) {
                    push(&widen(entry.as_os_str().as_encoded_bytes()));
                }
            }
        }
    }
    entries
}

#[cfg(not(windows))]
const SEPARATORS: &[char] = &['/'];
#[cfg(windows)]
const SEPARATORS: &[char] = &['/', '\\'];

/// Every path a `::REQUIRES` of `name` tries, in the order it tries them.
#[cfg(all(test, unix))]
pub(crate) fn candidates(
    name: &str,
    entries: &[String],
    parent_extension: Option<&str>,
    requires: bool,
) -> Vec<Vec<String>> {
    candidates_with(name, entries, parent_extension, requires, &[])
}

/// `candidates` with an embedding instance's `EXTERNAL_CALL_EXTENSIONS`,
/// tried before the default extensions, which follow where they are not among
/// them.
pub(crate) fn candidates_with(
    name: &str,
    entries: &[String],
    parent_extension: Option<&str>,
    requires: bool,
    instance_extensions: &[String],
) -> Vec<Vec<String>> {
    // **Only ASCII letters are lowered.** A name with a non-ASCII letter lowers
    // to itself here and takes one pass, where Unicode lowercasing would invent
    // a second spelling that is never tried.
    let lower = name.to_ascii_lowercase();
    // The second pass exists only
    // where lowercasing changes the name.
    let spellings: &[&str] = if lower == name {
        &[name]
    } else {
        &[name, &lower]
    };

    let mut extensions: Vec<Option<&str>> = Vec::new();
    if has_extension(name) {
        extensions.push(None);
    } else {
        if requires {
            extensions.push(Some(REQUIRES_EXTENSION));
        }
        extensions.extend(parent_extension.map(Some));
        extensions.extend(instance_extensions.iter().map(|ext| Some(ext.as_str())));
        extensions.extend(
            DEFAULT_EXTENSIONS
                .iter()
                .filter(|ext| !instance_extensions.iter().any(|own| own == *ext))
                .map(|ext| Some(*ext)),
        );
        extensions.push(None);
    }

    let mut out: Vec<Vec<String>> = Vec::new();
    for extension in extensions {
        for spelling in spellings {
            let candidate = format!("{spelling}{}", extension.unwrap_or(""));
            // Qualified enough to name a file on its own, so the path is not
            // searched at all, as the name search does, and the path search
            // repeats the test for the same reason.
            if has_directory(&candidate) {
                out.push(vec![candidate]);
                continue;
            }
            out.push(
                entries
                    .iter()
                    .map(|entry| {
                        format!(
                            "{}{}{candidate}",
                            entry.trim_end_matches(SEPARATORS),
                            std::path::MAIN_SEPARATOR
                        )
                    })
                    .collect(),
            );
        }
    }
    out
}

/// What one candidate path's `stat` found.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Found {
    /// A regular file. The search ends here.
    Regular,
    /// Something else that exists -- a directory, a device, a socket.
    Other,
    /// Nothing at that path.
    Missing,
}

/// The first regular file among `groups`, in order, or `None` when no group
/// holds one.
///
/// **A group is abandoned whole the moment one of its paths exists and is not
/// a regular file.** Its remaining entries are not tried, so a directory named like the target hides a real file
/// further along the path -- measured, a `main/zdir.rex` directory makes a
/// call find nothing even though `cwd/zdir.rex` is a file. The next
/// spelling-and-extension group still runs.
pub(crate) fn first_regular(
    groups: &[Vec<String>],
    mut probe: impl FnMut(&str) -> Found,
) -> Option<String> {
    for group in groups {
        for candidate in group {
            match probe(candidate) {
                Found::Regular => return Some(candidate.clone()),
                Found::Other => break,
                Found::Missing => {}
            }
        }
    }
    None
}

/// The directory `path` names, trailing separator included, or `None` for a
/// name with no directory part.
pub(crate) fn program_directory(path: &str) -> Option<&str> {
    let first = first_char_len(path)?;
    path[first..]
        .rfind(SEPARATORS)
        .map(|at| &path[..=first + at])
}

/// The extension `path` ends with, leading dot included, or `None` for a name
/// whose last component carries none.
pub(crate) fn program_extension(path: &str) -> Option<&str> {
    let first = first_char_len(path)?;
    let at = first + path[first..].rfind(|ch| ch == '.' || SEPARATORS.contains(&ch))?;
    path[at..].starts_with('.').then(|| &path[at..])
}

/// The length of `path`'s first char, the byte the backwards scans stop before,
/// or `None` for an empty path.
fn first_char_len(path: &str) -> Option<usize> {
    path.chars().next().map(char::len_utf8)
}

/// Whether `name`'s last component carries an extension.
fn has_extension(name: &str) -> bool {
    program_extension(name).is_some()
}

/// Whether `name` is checked directly rather than searched for along the
/// path: an absolute name or one from the home directory. `./name` and
/// `../name` are searched for like any other relative name
/// (`r[env.search.names]`).
fn has_directory(name: &str) -> bool {
    name.starts_with('~')
        || name.starts_with(SEPARATORS)
        || (cfg!(windows) && name.as_bytes().get(1) == Some(&b':'))
}

/// The file a search for `name` finds, normalised against `cwd`, or `None`
/// when no route holds one. `program` is the searching program's path, `None`
/// for a program with no caller.
///
/// **Every input is bytes and every candidate is `stat`ed as bytes.** Each
/// byte is carried through the `str` functions above as the `char` of the
/// same value, so a path that is not ASCII is never re-encoded, and the
/// lowercased candidate keeps every byte above 127.
pub(crate) fn search(
    program: Option<&[u8]>,
    name: &[u8],
    rexx_path: Option<&[u8]>,
    sys_path: Option<&[u8]>,
    cwd: &[u8],
    requires: bool,
) -> Option<Vec<u8>> {
    search_with(
        program,
        name,
        &Instance::default(),
        rexx_path,
        sys_path,
        cwd,
        requires,
    )
}

/// An embedding instance's own search settings: `EXTERNAL_CALL_PATH` and
/// `EXTERNAL_CALL_EXTENSIONS`.
#[derive(Default, Clone, Debug)]
pub(crate) struct Instance {
    pub(crate) path: Option<Vec<u8>>,
    pub(crate) extensions: Vec<Vec<u8>>,
}

/// [`search`] with an embedding instance's settings.
pub(crate) fn search_with(
    program: Option<&[u8]>,
    name: &[u8],
    instance: &Instance,
    rexx_path: Option<&[u8]>,
    sys_path: Option<&[u8]>,
    cwd: &[u8],
    requires: bool,
) -> Option<Vec<u8>> {
    let program = program.map(widen);
    let program = program.as_deref();
    let entries = search_entries_with(
        program.and_then(program_directory),
        instance.path.as_deref().map(widen).as_deref(),
        rexx_path.map(widen).as_deref(),
        sys_path.map(widen).as_deref(),
    );
    let extension = program.and_then(program_extension);
    let extensions: Vec<String> = instance.extensions.iter().map(|ext| widen(ext)).collect();
    let groups = candidates_with(&widen(name), &entries, extension, requires, &extensions);
    let located = |candidate: &str| crate::paths::normalize_bytes(&narrow(candidate), cwd);
    let hit = first_regular(&groups, |candidate| {
        match std::fs::metadata(crate::paths::os_path(&located(candidate))) {
            Ok(meta) if meta.is_file() => Found::Regular,
            Ok(_) => Found::Other,
            Err(_) => Found::Missing,
        }
    })?;
    let found = located(&hit);
    #[cfg(windows)]
    let found = stored_spelling(found);
    Some(found)
}

/// `path` with its last component spelled as its directory stores it. Windows finds a file under a name
/// in any case, and the name of the program is that of its file.
#[cfg(windows)]
fn stored_spelling(path: Vec<u8>) -> Vec<u8> {
    let Some(at) = path
        .iter()
        .rposition(|byte| SEPARATORS.contains(&char::from(*byte)))
    else {
        return path;
    };
    // The separator stays with the directory, so that `C:\x.rex` reads `C:\` and not the current
    // directory of the drive.
    let (directory, name) = path.split_at(at + 1);
    // One lookup of the entry itself, not a listing of the directory, which a call made in a large
    // one would read through each time: Windows answers the final name of the file it opens in the
    // spelling its directory stores. This module is also built alone, by the Windows check, so it
    // reaches the system through the standard library only.
    let Ok(stored) = std::fs::canonicalize(crate::paths::os_path(&path)) else {
        return path;
    };
    let Some(stored) = stored.file_name().and_then(std::ffi::OsStr::to_str) else {
        return path;
    };
    let stored = stored.as_bytes().to_vec();
    // Only another case of the same name: a short name stays as it was written.
    let same = match (std::str::from_utf8(&stored), std::str::from_utf8(name)) {
        (Ok(stored), Ok(name)) => stored != name && stored.to_uppercase() == name.to_uppercase(),
        _ => false,
    };
    if same {
        [directory, &stored[..]].concat()
    } else {
        path
    }
}

/// `bytes` with each byte as the `char` of the same value.
fn widen(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// [`widen`]'s inverse. Every candidate [`search`] builds is widened bytes
/// and ASCII, so no char is above 255; one that were would become `?` and
/// name a file the search does not find.
fn narrow(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(c).unwrap_or(b'?'))
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// The four routes, in order: the requiring program's directory first, then
    /// the current directory, then `REXX_PATH`, then `PATH`.
    #[test]
    fn the_four_routes_are_searched_in_the_oracles_order() {
        let entries = search_entries(Some("/prog/"), Some("/rp1:/rp2"), Some("/pp"));
        assert_eq!(entries, vec!["/prog/", ".", "/rp1", "/rp2", "/pp"]);
        // One group: the name carries its own extension, so there is a single
        // spelling and a single extension, and the five entries are the paths
        // that one group tries in turn.
        let tried = candidates("lib.rex", &entries, Some(".rex"), true);
        assert_eq!(
            tried,
            vec![vec![
                "/prog/lib.rex",
                "./lib.rex",
                "/rp1/lib.rex",
                "/rp2/lib.rex",
                "/pp/lib.rex",
            ]]
        );
    }

    /// An absent `REXX_PATH` removes its entries and leaves the other three
    /// routes in place, rather than shifting `PATH` into its position or
    /// dropping the search.
    #[test]
    fn an_absent_environment_entry_removes_only_itself() {
        assert_eq!(
            search_entries(Some("/prog/"), None, Some("/pp")),
            vec!["/prog/", ".", "/pp"]
        );
        assert_eq!(search_entries(None, None, None), vec!["."]);
        // The `::` case the path search skips.
        assert_eq!(
            search_entries(None, Some("/a::/b"), None),
            vec![".", "/a", "/b"]
        );
    }

    /// The extension order, and that a whole pass over the path happens per
    /// extension rather than per directory.
    #[test]
    fn the_extension_order_is_cls_then_the_parents_then_the_defaults() {
        let entries = search_entries(Some("/prog/"), None, None);
        assert_eq!(
            candidates("lib", &entries, Some(".rex"), true),
            vec![
                vec!["/prog/lib.cls", "./lib.cls"],
                vec!["/prog/lib.rex", "./lib.rex"],
                vec!["/prog/lib.REX", "./lib.REX"],
                vec!["/prog/lib.rex", "./lib.rex"],
                vec!["/prog/lib", "./lib"],
            ]
        );
        // A requiring program with no extension of its own drops that step
        // and nothing else.
        assert_eq!(
            candidates("lib", &["/prog/".to_string()], None, true),
            vec![
                vec!["/prog/lib.cls"],
                vec!["/prog/lib.REX"],
                vec!["/prog/lib.rex"],
                vec!["/prog/lib"],
            ]
        );
    }

    /// An ordinary search drops the `.cls` step and keeps every other.
    #[test]
    fn the_default_resolve_does_not_try_the_requires_extension() {
        assert_eq!(
            candidates("lib", &["/prog/".to_string()], None, false),
            vec![
                vec!["/prog/lib.REX"],
                vec!["/prog/lib.rex"],
                vec!["/prog/lib"],
            ]
        );
    }

    /// A name that already carries an extension gets none appended.
    #[test]
    fn a_name_with_an_extension_is_searched_once() {
        assert_eq!(
            candidates("lib.rex", &["/prog/".to_string()], Some(".rex"), true),
            vec![vec!["/prog/lib.rex"]]
        );
    }

    /// The lower-case second pass, and that it is the whole name that is
    /// lowered while the extension keeps the case it was appended in.
    #[test]
    fn each_extension_is_tried_in_the_written_case_and_then_in_lower_case() {
        assert_eq!(
            candidates("LIB.REX", &["/prog/".to_string()], None, true),
            vec![vec!["/prog/LIB.REX"], vec!["/prog/lib.rex"]]
        );
        assert_eq!(
            candidates("LIB", &["/prog/".to_string()], None, true),
            vec![
                vec!["/prog/LIB.cls"],
                vec!["/prog/lib.cls"],
                vec!["/prog/LIB.REX"],
                vec!["/prog/lib.REX"],
                vec!["/prog/LIB.rex"],
                vec!["/prog/lib.rex"],
                vec!["/prog/LIB"],
                vec!["/prog/lib"],
            ]
        );
    }

    /// The second spelling is the ASCII lowering, so a name whose only
    /// upper-case letter is outside ASCII lowers to itself and takes one pass.
    /// Unicode lowercasing would add a spelling that is never tried.
    #[test]
    fn the_lower_case_pass_is_ascii_only() {
        assert_eq!(
            candidates("LIB\u{00c9}", &["/prog/".to_string()], None, false),
            vec![
                vec!["/prog/LIB\u{00c9}.REX"],
                vec!["/prog/lib\u{00c9}.REX"],
                vec!["/prog/LIB\u{00c9}.rex"],
                vec!["/prog/lib\u{00c9}.rex"],
                vec!["/prog/LIB\u{00c9}"],
                vec!["/prog/lib\u{00c9}"],
            ]
        );
        assert_eq!(
            candidates("\u{00c9}", &["/prog/".to_string()], None, false),
            vec![
                vec!["/prog/\u{00c9}.REX"],
                vec!["/prog/\u{00c9}.rex"],
                vec!["/prog/\u{00c9}"],
            ]
        );
    }

    /// An absolute name is checked directly and the path is not searched,
    /// where a relative name, `./` and `../` ones included, is searched over
    /// every entry.
    #[test]
    fn only_an_absolute_name_bypasses_the_path() {
        let entries = search_entries(Some("/prog/"), None, None);
        assert_eq!(
            candidates("./sub/lib.rex", &entries, None, true),
            vec![vec!["/prog/./sub/lib.rex", "././sub/lib.rex"]]
        );
        assert_eq!(
            candidates("/abs/lib.rex", &entries, None, true),
            vec![vec!["/abs/lib.rex"]]
        );
        assert_eq!(
            candidates("sub/lib.rex", &entries, None, true),
            vec![vec!["/prog/sub/lib.rex", "./sub/lib.rex"]]
        );
    }

    /// A path that exists and is not a regular file abandons the rest of its
    /// own spelling and extension, and only that group.
    #[test]
    fn a_non_regular_hit_abandons_the_rest_of_its_group() {
        let groups = vec![
            vec!["/main/zdir.rex".to_string(), "/cwd/zdir.rex".to_string()],
            vec!["/main/zdir".to_string(), "/cwd/zdir".to_string()],
        ];
        // `/main/zdir.rex` is a directory, so the file at `/cwd/zdir.rex` is
        // never reached -- but the extensionless group still runs.
        assert_eq!(
            first_regular(&groups, |path| match path {
                "/main/zdir.rex" => Found::Other,
                "/cwd/zdir.rex" | "/cwd/zdir" => Found::Regular,
                _ => Found::Missing,
            })
            .as_deref(),
            Some("/cwd/zdir")
        );
        // The control: with nothing in the way, the same file wins.
        assert_eq!(
            first_regular(&groups, |path| match path {
                "/cwd/zdir.rex" | "/cwd/zdir" => Found::Regular,
                _ => Found::Missing,
            })
            .as_deref(),
            Some("/cwd/zdir.rex")
        );
        assert_eq!(first_regular(&groups, |_| Found::Missing), None);
    }

    /// `sub/lib` has no extension, because the scan backwards for a dot stops
    /// at the first directory separator.
    #[test]
    fn an_extension_is_looked_for_in_the_last_component_alone() {
        assert!(has_extension("lib.rex"));
        assert!(!has_extension("lib"));
        assert!(!has_extension("/a.b/lib"));
        assert!(has_extension("/a.b/lib.cls"));
        assert_eq!(program_extension("/a/b/main.rex"), Some(".rex"));
        assert_eq!(program_extension("/a.b/main"), None);
        assert_eq!(program_directory("/a/b/main.rex"), Some("/a/b/"));
        assert_eq!(program_directory("main.rex"), None);
    }

    /// Only the name's first byte is exempt from the backwards scan, so a
    /// dotfile named alone is extensionless and one after a directory is its
    /// own extension. So `::requires 'sub/.hid'` is 43.901 with only
    /// `sub/.hid.cls` present.
    #[test]
    fn only_the_names_first_byte_is_exempt_from_the_extension_scan() {
        assert!(!has_extension(".hid"));
        assert_eq!(program_extension(".hid"), None);
        assert_eq!(program_extension("."), None);
        assert!(has_extension("/a/b/.hid"));
        assert!(has_extension("./.hid"));
        assert_eq!(program_extension("/a/b/.hid"), Some(".hid"));
        assert_eq!(program_extension("own/.zzz"), Some(".zzz"));
        assert!(has_extension("a.b"));
        assert_eq!(program_extension("a.b"), Some(".b"));
        assert_eq!(program_extension(".hid.rex"), Some(".rex"));
        // A first byte above 127 is one widened char of two UTF-8 bytes.
        assert_eq!(program_extension("\u{e9}.x"), Some(".x"));
    }

    /// Directory extraction never examines the first byte either, so `/x` has no
    /// directory.
    #[test]
    fn the_first_byte_is_never_a_directory_separator() {
        assert_eq!(program_directory("/x"), None);
        assert_eq!(program_directory("/"), None);
        assert_eq!(program_directory("//x"), Some("//"));
        assert_eq!(program_directory("a/x"), Some("a/"));
        assert_eq!(program_directory("\u{e9}/x"), Some("\u{e9}/"));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn searches_a_quoted_path_entry_and_accepts_a_qualified_name() {
        let cwd = std::env::temp_dir();
        let folder = cwd.join(format!("correxxt-{};search", std::process::id()));
        std::fs::create_dir_all(&folder).expect("create search directory");
        let script = folder.join("échantillon.rex");
        std::fs::write(&script, b"say 2 + 2").expect("write Rexx fixture");
        let path = std::env::join_paths([cwd.join("missing"), folder.clone()]).expect("PATH");
        let cwd = cwd.as_os_str().as_encoded_bytes();
        let qualified = script.as_os_str().as_encoded_bytes();
        let found = search(
            None,
            "échantillon".as_bytes(),
            Some(path.as_encoded_bytes()),
            None,
            cwd,
            false,
        );
        let direct = search(None, qualified, None, None, cwd, false);
        let found = found.and_then(|name| std::fs::canonicalize(crate::paths::os_path(&name)).ok());
        let expected = std::fs::canonicalize(&script).expect("canonicalize fixture");
        std::fs::remove_dir_all(&folder).expect("remove search directory");
        assert_eq!(found, Some(expected));
        assert_eq!(direct.as_deref(), Some(qualified));
    }
}

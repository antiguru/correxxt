use std::ffi::CStr;

use super::matches;

/// The bracket forms that `util.sysfiletree.spec` names: a negation written
/// either way, a `]` or a `-` that stands for itself, a range in the wrong
/// order, a class, and a backslash.
#[test]
fn bracket_expressions_match_as_the_spec_says() {
    let listed = |pattern: &CStr| -> Vec<&str> {
        ["a", "b", "z", "Q", "7", "]", "-", "[", "\\", "é"]
            .into_iter()
            .filter(|name| matches(pattern, name.as_bytes(), false))
            .collect()
    };
    assert_eq!(listed(c"[!a-y]"), ["z", "Q", "7", "]", "-", "[", "\\"]);
    assert_eq!(listed(c"[^a-y]"), listed(c"[!a-y]"));
    assert_eq!(listed(c"[]z]"), ["z", "]"]);
    assert_eq!(listed(c"[a-]"), ["a", "-"]);
    assert_eq!(listed(c"[-a]"), ["a", "-"]);
    assert_eq!(listed(c"[z-a]"), [""; 0]);
    assert_eq!(listed(c"[[:digit:][:upper:]]"), ["Q", "7"]);
    assert_eq!(listed(c"[\\a]"), ["a", "\\"]);
    assert!(matches(c"[A-C]", b"b", true));
    assert!(!matches(c"[A-C]", b"d", true));
}

/// Where the hosts' `fnmatch` differ, as `util.sysfiletree.spec` says: a `[`
/// that no `]` closes, and a class of letters under the option `I`.
#[test]
fn an_unclosed_bracket_and_a_folded_class_are_the_hosts() {
    let apple = cfg!(target_vendor = "apple");
    assert_eq!(matches(c"a[", b"a[", false), !apple);
    assert_eq!(matches(c"a[*", b"a[b", false), !apple);
    assert!(!matches(c"[ab", b"a", false));
    assert_eq!(matches(c"[[:upper:]]", b"A", true), !apple);
    assert!(matches(c"[[:lower:]]", b"a", true));
}

/// **A spec whose `~` does not resolve is looked for in `/` by its last component**, whatever stands
/// between, as `util.sysfiletree.spec.dir` says, for `HOME` unset as for a user no account has. A `HOME`
/// that is the null string does resolve, so what stands between counts.
#[test]
fn an_unresolved_tilde_with_a_nested_path_looks_in_the_root() {
    let source = b"'unset HOME'\n\
        call SysFileTree '~/tmp', 'a.', 'B'\n\
        call SysFileTree '~/no-such-dir/tmp', 'b.', 'B'\n\
        call SysFileTree '~spec_tree_nouser/no-such-dir/tmp', 'c.', 'B'\n\
        call value 'HOME', '', 'ENVIRONMENT'\n\
        call SysFileTree '~/tmp', 'd.', 'B'\n\
        call SysFileTree '~/no-such-dir/tmp', 'e.', 'B'\n\
        say a.0 b.0 c.0 d.0 e.0\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "1 1 1 1 0\n");
}

/// The message about the options names them as far as they are read, up to a NUL.
#[test]
fn a_refused_option_is_named_up_to_a_nul() {
    let source = b"signal on syntax\n\
        call SysFileTree '/', 'a.', 'X' || '00'x || 'Z'\n\
        syntax: say condition('o')~code condition('a')~toString(, ' ')~c2x\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    let text = String::from_utf8_lossy(&outcome.stdout).into_owned();
    assert!(text.starts_with("40.928 "), "{text}");
    assert!(text.trim_end().ends_with("2058"), "{text}");
}

/// A pattern without wildcards names its entry: where the file system ignores case, as macOS's does,
/// it finds the entry in another case, also in a directory named in another case, and shows the name
/// that the directory lists for it, after the directory as the pattern spells it, as ooRexx does.
/// Elsewhere it finds nothing. The option `I` matches the listed names, so the name is shown as it is
/// stored.
#[test]
fn a_pattern_without_wildcards_finds_its_entry_where_the_case_does_not_count() {
    use std::hash::BuildHasher as _;
    let unique = std::hash::RandomState::new().hash_one(std::process::id());
    let directory = std::env::temp_dir().join(format!("rexxutil-tree-{unique:016x}"));
    std::fs::create_dir(&directory).expect("a new directory");
    std::fs::write(directory.join("UpperFile"), b"").expect("a file");
    std::fs::create_dir(directory.join("UpperDir")).expect("a directory");
    std::fs::create_dir(directory.join("Sub")).expect("a directory");
    std::fs::write(directory.join("Sub").join("b.txt"), b"").expect("a file");
    let caseless = directory.join("upperfile").exists();
    let source = format!(
        "d = '{}'\n\
        do spec over .array~of('upperfile FO', 'upperdir DO', 'upperdir FO', 'upperfile FOI', 'SUB/B.TXT FO')\n\
          parse var spec name options\n\
          drop f.
          call SysFileTree d'/'name, 'f.', options\n\
          say f.0 changestr(d'/', f.1, '')\n\
        end\n",
        directory.display()
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    let expected = if caseless {
        "1 UpperFile\n1 UpperDir\n0 F.1\n1 UpperFile\n1 SUB/b.txt\n"
    } else {
        "0 F.1\n0 F.1\n0 F.1\n1 UpperFile\n0 F.1\n"
    };
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected);
}

/// **A pattern ignores case where the file system does** (`util.sysfiletree.spec`): on a file
/// system that ignores case, such as macOS's, `Sub/*.TXT`, `Sub/?.TXT` and `SUB/*.txt` find both
/// `Sub/b.txt` and `Sub/C.TXT` without the option `I`, as ooRexx finds them there. Where the file
/// system tells names apart by their case, as Linux's do, each finds only what matches in its case.
// spec: util.sysfiletree.spec
#[test]
fn wildcards_ignore_case_where_the_file_system_does() {
    use std::hash::BuildHasher as _;
    let unique = std::hash::RandomState::new().hash_one(std::process::id());
    let directory = std::env::temp_dir().join(format!("rexxutil-wild-{unique:016x}"));
    std::fs::create_dir(&directory).expect("a new directory");
    std::fs::create_dir(directory.join("Sub")).expect("a directory");
    std::fs::write(directory.join("Sub").join("b.txt"), b"").expect("a file");
    std::fs::write(directory.join("Sub").join("C.TXT"), b"").expect("a file");
    let caseless = directory.join("SUB").join("B.TXT").exists();
    let source = format!(
        "d = '{}'\n\
        do spec over .array~of('Sub/*.TXT F', 'Sub/?.TXT FO', 'SUB/*.txt FO')\n\
          parse var spec name options\n\
          drop f.
          call SysFileTree d'/'name, 'f.', options\n\
          names = .array~new\n\
          do i = 1 to f.0\n\
            names~append(changestr(d'/', word(f.i, words(f.i)), ''))\n\
          end\n\
          say f.0 names~sort~makeString('l', ' ')\n\
        end\n",
        directory.display()
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(
        outcome.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    let expected = if caseless {
        "2 Sub/C.TXT Sub/b.txt\n2 Sub/C.TXT Sub/b.txt\n2 SUB/C.TXT SUB/b.txt\n"
    } else {
        "1 Sub/C.TXT\n1 Sub/C.TXT\n0 \n"
    };
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected);
}

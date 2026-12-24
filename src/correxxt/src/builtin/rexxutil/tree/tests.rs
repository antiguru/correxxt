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

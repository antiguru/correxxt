use super::*;

fn show(text: Vec<u8>) -> String {
    String::from_utf8(text).expect("a text of the test")
}

/// What `source` prints, which has to end with 0.
fn run(source: &str) -> String {
    let outcome = crate::run_program(
        "/t.rex",
        source.as_bytes().to_vec(),
        crate::Invocation::none(),
    );
    assert_eq!(outcome.exit_code, 0, "{source}");
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

/// Which strings hold a character for the environment (`env.commands.inprocess`): a backslash
/// counts inside double quotes too, and a single quote hides nothing.
#[test]
fn characters_for_the_environment_count_outside_double_quotes() {
    for text in [
        "cd a;b",
        "cd a&",
        "cd a|b",
        "cd <a",
        "cd >a",
        "cd 'a;b'",
        "cd \"a\";",
        "cd a\\\\;b",
        "cd \"a\\\\\";",
        "cd a\0b",
        "cd \"a\0\"",
        "cd \\\0",
    ] {
        assert!(needs_the_environment(text.as_bytes()), "{text:?}");
    }
    for text in [
        "cd a",
        "cd \"a;b\"",
        "cd a\\;b",
        "cd \"a\\\";b\"",
        "cd \"a;b",
        "cd a\\",
    ] {
        assert!(!needs_the_environment(text.as_bytes()), "{text:?}");
    }
}

/// The blanks at the end of a directory's name (`env.commands.cd`): one with a backslash right
/// before it stays, and those behind it go. A tab is no blank.
#[test]
fn a_directory_loses_the_blanks_at_its_end_but_an_escaped_one() {
    let name = |text: &str| show(unquote(trim_end(text.as_bytes())));
    for (text, expected) in [
        ("a  ", "a"),
        ("a\\ ", "a "),
        ("a\\   ", "a "),
        ("\"a \"", "a "),
        ("\"a \"  ", "a "),
        ("\"a ", "a"),
        ("a\t ", "a\t"),
        ("  ", ""),
        ("\\ ", " "),
        ("a\\\"b", "a\"b"),
        ("a\\\\b\\", "a\\b"),
        ("'a'", "'a'"),
    ] {
        assert_eq!(name(text), expected, "{text:?}");
    }
}

/// The value of an `export` (`env.commands.export`), where `V` is `one` and `Q` holds characters
/// that are not read again.
#[test]
fn an_export_value_is_read_once() {
    let value = |text: &str| {
        show(expand(text.as_bytes(), |name| match name {
            b"V" => Some(b"one"),
            b"Q" => Some(b"$V\"'\\"),
            _ => None,
        }))
    };
    for (text, expected) in [
        ("$V.$V", "one.one"),
        ("${V}V$Vx", "oneV"),
        ("$Q", "$V\"'\\"),
        ("'$V'\"'$V'\"", "$V'one'"),
        ("'a\\'$V", "a\\one"),
        ("'$V", "$V"),
        ("\"a'b\" 'c\"d'", "a'b c\"d"),
        ("\"a\\\"b\\c\"", "a\"bc"),
        ("\\$V\\", "$V\\"),
        ("$ $- ${V ${} ${V-} $", "$ $- ${V ${} ${V-} $"),
        ("$é", "$é"),
        ("", ""),
    ] {
        assert_eq!(value(text), expected, "{text:?}");
    }
}

/// A name of 255 characters is a reference and a longer one is not, with braces or without.
#[test]
fn a_reference_has_a_longest_name() {
    let longest = "A".repeat(LONGEST_REFERENCE);
    let bytes = format!("{longest}.");
    assert_eq!(
        reference(bytes.as_bytes()),
        Some((longest.as_bytes(), &b"."[..]))
    );
    let bytes = format!("{{{longest}}}.");
    assert_eq!(
        reference(bytes.as_bytes()),
        Some((longest.as_bytes(), &b"."[..]))
    );
    assert_eq!(reference(format!("{longest}A").as_bytes()), None);
    assert_eq!(reference(format!("{{{longest}A}}").as_bytes()), None);
}

/// `cd` with a `HOME` that is the null string, and with one that has no value.
#[cfg(unix)]
#[test]
fn cd_reads_home() {
    let printed = run(
        "e = 'ENVIRONMENT'; address system; call value 'HOME', '', e\n\
         do c over 'cd', 'cd ~', 'cd ~/', 'cd ~/usr', 'cd ~ /usr'\n\
           call directory '/tmp'; c; say c '->' rc directory()\n\
         end\n\
         call value 'HOME', '/us\"\"r', e; call directory '/tmp'; 'cd'; say rc directory()\n\
         call directory '/tmp'; 'cd ~/\"bin\"/..'; say rc directory()\n\
         call value 'HOME', .nil, e; call directory '/tmp'; 'cd ~/usr 2>/dev/null'; say directory()\n",
    );
    let tmp = canonical_tmp();
    assert_eq!(
        printed,
        format!(
            "cd -> 2 {tmp}\ncd ~ -> 0 /\ncd ~/ -> 0 /\ncd ~/usr -> 0 /usr\ncd ~ /usr -> 0 /\n\
             0 /usr\n0 /usr\n{tmp}\n"
        )
    );
}

/// `/tmp` as the current directory reads it, which is the directory a link
/// names: `/private/tmp` on macOS, where `/tmp` is a link.
#[cfg(unix)]
fn canonical_tmp() -> String {
    std::fs::canonicalize("/tmp")
        .expect("/tmp exists")
        .to_str()
        .expect("a text")
        .to_string()
}

/// A `~` that the value of `HOME` begins with is an ordinary character for a `cd` with no argument:
/// it names a directory below the current one, and neither a user nor `HOME`.
#[cfg(unix)]
#[test]
fn a_tilde_in_the_value_of_home_is_ordinary() {
    let place = std::env::temp_dir().join(format!("correxxt-cd-tilde-{}", std::process::id()));
    let place = place.to_str().expect("a text").to_string();
    let source = format!(
        "e = 'ENVIRONMENT'; address system; call directory '{place}'; top = directory()\n\
         do home over '~root', '~', ''\n\
           call value 'HOME', home, e; call directory top; 'cd'\n\
           say '['home']' rc '['substr(directory(), length(top) + 1)']'\n\
         end\n"
    );
    std::fs::create_dir_all(&place).expect("a directory");
    let without = run(&source);
    for name in ["~root", "~"] {
        std::fs::create_dir_all(format!("{place}/{name}")).expect("a directory");
    }
    let with = run(&source);
    std::fs::remove_dir_all(&place).expect("the directory");
    assert_eq!(without, "[~root] 2 []\n[~] 2 []\n[] 2 []\n");
    assert_eq!(with, "[~root] 0 [/~root]\n[~] 0 [/~]\n[] 2 []\n");
}

/// Only a blank ends the word, and only `cd` goes without an argument: the other strings are
/// commands of the shell, whose effect ends with it.
#[cfg(unix)]
#[test]
fn a_word_needs_a_blank_and_an_argument() {
    let printed = run("e = 'ENVIRONMENT'; address system; t = '09'x\n\
         call directory '/tmp'; call value 'HOME', '/usr', e\n\
         'cd'; say directory(); call directory '/tmp'; 'cd   '; say directory()\n\
         call directory '/tmp'; 'cd' || t || '/usr'; say directory()\n\
         t || ' cd /usr'; say directory()\n\
         'unset' || t || 'HOME'; say value('HOME', , e)\n\
         'unset HOME=1'; say value('HOME', , e)\n\
         'export' || t || 'HOME=/x'; say value('HOME', , e)\n\
         'export HOME \"|\"' || ' 2>/dev/null'; say value('HOME', , e)\n\
         'unset HOME'; say '['value('HOME', , e)']'\n");
    let tmp = canonical_tmp();
    assert_eq!(
        printed,
        format!("/usr\n/usr\n{tmp}\n/usr\n/usr\n/usr\n/usr\n/usr\n[]\n")
    );
}

/// The condition of a `cd` that fails names the command without the blanks before its word, and
/// with those behind it (`env.commands.inprocess`).
#[test]
fn a_failed_cd_is_named_without_the_blanks_before_it() {
    let printed = run("call on error name e; address system\n\
         ' ' || '09'x || 'cd /a4zq_none '\n\
         'cd /a4zq_none'\n\
         exit 0\n\
         e: say '['condition('d')']'; return\n");
    assert_eq!(printed, "[cd /a4zq_none ]\n[cd /a4zq_none]\n");
}

/// The condition names the command the same way under a name that a native handler is registered
/// with, and for a handler written in Rexx that forwards the command.
#[test]
fn a_failed_cd_under_another_name_is_named_without_the_blanks_before_it() {
    let printed = run("do name over 'SYSTEM', 'PATH'\n\
           native = .commandhandler~handler(name)\n\
           x = .commandhandler~register('mine', native); call try\n\
           x = .commandhandler~register('mine', .passes~new(native)); call try\n\
         end\n\
         exit 0\n\
         try:\n\
         do c over '  cd /a4zq_none ', '09'x || ' cd /a4zq_none', 'cd /a4zq_none'\n\
           call one c\n\
         end\n\
         return\n\
         one:\n\
         signal on error name e; address mine arg(1); say 'no condition'; return\n\
         e: say '['condition('d')']'; return\n\
         ::class passes inherit commandhandler\n\
         ::method init\n  expose native; use arg native\n\
         ::method command\n  expose native; use arg c, ctx; return native~command(c, ctx)\n");
    let once = "[cd /a4zq_none ]\n[cd /a4zq_none]\n[cd /a4zq_none]\n";
    assert_eq!(printed, once.repeat(4));
}

/// `PATH` finds no program with these names, so 127 shows which strings the interpreter leaves to
/// it: `unset` needs a blank behind it and nothing more, `set` and `export` need an argument.
#[cfg(unix)]
#[test]
fn unset_with_only_blanks_removes_nothing() {
    let printed = run(
        "e = 'ENVIRONMENT'; t = '09'x; x = value('PATH', '/a4zq_none', e)\n\
         call value 'A4ZQ_K', 'kept', e; address path\n\
         do c over 'unset ', 'unset   ', '  unset  ', 'unset', '  unset', 'unset' || t,,\n\
             'unset ;', 'set', 'set  ', 'export', 'export  '\n\
           c; say '['c']' rc value('A4ZQ_K', , e)\n\
         end\n",
    );
    assert_eq!(
        printed,
        "[unset ] 0 kept\n[unset   ] 0 kept\n[  unset  ] 0 kept\n[unset] 127 kept\n\
         [  unset] 127 kept\n[unset\t] 127 kept\n[unset ;] 127 kept\n[set] 127 kept\n\
         [set  ] 127 kept\n[export] 127 kept\n[export  ] 127 kept\n"
    );
}

/// A name that is empty leaves the string to the environment (`env.commands.export.empty`):
/// `PATH`, which finds no such program, answers 127 however the string is spaced or what follows
/// the `=`.
#[cfg(unix)]
#[test]
fn an_empty_name_is_left_to_the_environment() {
    let printed = run(
        "e = 'ENVIRONMENT'; x = value('PATH', '/a4zq_none', e); address path\n\
         do c over 'export =3', 'set =3', 'export =', '  set   =a b'\n\
           c; say '['c']' rc\n\
         end\n",
    );
    assert_eq!(
        printed,
        "[export =3] 127\n[set =3] 127\n[export =] 127\n[  set   =a b] 127\n"
    );
}

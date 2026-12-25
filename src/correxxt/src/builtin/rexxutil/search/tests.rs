use std::collections::HashSet;

use super::Digits;

fn printed(source: &str) -> String {
    let source = source.as_bytes().to_vec();
    let outcome = crate::run_program("/t.rex", source, crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
    String::from_utf8_lossy(&outcome.stdout).into_owned()
}

#[test]
fn every_choice_of_digits_comes_once() {
    for (count, choices) in [(0, 1), (1, 10), (2, 100), (5, 100_000)] {
        for _ in 0..20 {
            let all: Vec<Digits> = Digits::shuffled(count).collect();
            assert_eq!(all.len(), choices);
            assert!(
                all.iter()
                    .all(|digits| digits.0 < u64::try_from(choices).expect("a small number"))
            );
            assert_eq!(all.iter().collect::<HashSet<_>>().len(), choices);
        }
    }
}

#[test]
fn digits_go_to_their_places() {
    let mut name = *b"a??b?";
    Digits(120).put(&mut name, &[1, 2, 4]);
    assert_eq!(&name, b"a02b1");
}

/// The digits before a `..` don't matter for the name, so nine of them make one name and not a thousand
/// million to try.
#[test]
fn fillers_that_a_name_loses_are_not_tried() {
    let answer = printed(
        "say '['SysTempFileName('/tmp/?????????/..')']'\n\
         say SysTempFileName('/none-such/?????????/../a')\n",
    );
    assert_eq!(answer, "[]\n/none-such/a\n");
}

/// A digit in the name of a user: no user has any of these names, however many there are.
#[test]
fn a_filler_in_the_name_of_a_user_makes_no_name_without_the_user() {
    let answer = printed(
        "say '['SysTempFileName('~no-such-user?/a')']'\n\
         say '['SysTempFileName('~no-such-user?????????')']'\n",
    );
    assert_eq!(answer, "[]\n[]\n");
}

/// A new directory for one test, which goes with everything in it at the end of the test.
#[cfg(unix)]
struct Top(std::path::PathBuf);

#[cfg(unix)]
impl Top {
    fn new() -> Top {
        use std::sync::atomic::{AtomicU32, Ordering};
        static MADE: AtomicU32 = AtomicU32::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let temporary = std::env::temp_dir()
            .canonicalize()
            .expect("the directory for temporary files");
        let top = temporary.join(format!("correxxt-search-{}-{number}", std::process::id()));
        std::fs::create_dir(&top).expect("a directory for the test");
        Top(top)
    }
}

#[cfg(unix)]
impl Drop for Top {
    fn drop(&mut self) {
        // A directory that stays behind is no fault of what the test is about.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a program prints that runs in a new directory with the files of `files`, each with the directories
/// that it needs. `top` holds the full name of the directory, and `search(list, name, option)` answers what
/// `SysSearchPath` does for the value `list` of the variable, with `@` in place of `top`.
#[cfg(unix)]
fn searched(files: &[&str], program: &str) -> String {
    let directory = Top::new();
    let top = &directory.0;
    for file in files {
        let file = top.join(file);
        std::fs::create_dir_all(file.parent().expect("a name in the directory"))
            .expect("the directories of a file");
        std::fs::write(file, "x").expect("a file");
    }
    let top = top.to_str().expect("a name that is text");
    printed(&format!(
        "top = '{top}'\n\
         call directory top\n\
         {program}\n\
         exit\n\
         search: procedure expose top\n\
         call value 'ZQSP', arg(1), 'ENVIRONMENT'\n\
         return '['changestr(top, SysSearchPath('ZQSP', arg(2), arg(3)), '@')']'\n"
    ))
}

/// The parts of the name between its colons are directories with the file too, and none of them is looked in
/// (`util.syssearchpath.list`).
#[cfg(unix)]
#[test]
fn a_current_directory_with_a_colon_in_its_name_is_one_directory() {
    let answer = searched(
        &[
            "co:lon/f",
            "co:lon/lon/f",
            "co:lon/lon/part",
            "co/f",
            "co/part",
            "p/f",
        ],
        "call directory top'/co:lon'\n\
         say search(top'/p', 'f', 'C') search(top'/p', 'f', 'N')\n\
         say search('', 'f', 'C') search('', 'part', 'C')\n\
         say search(top'/co:lon', 'f', 'N')",
    );
    assert_eq!(answer, "[@/co:lon/f] [@/p/f]\n[@/co:lon/f] []\n[@/co/f]\n");
}

/// A full name is no list either (`util.syssearchpath.name`).
#[cfg(unix)]
#[test]
fn a_full_name_can_have_a_colon() {
    let answer = searched(
        &["co:lon/f", "p/co:lon/g"],
        "say search('', top'/co:lon/f', 'N') search(top'/p', 'co:lon/g', 'N')",
    );
    assert_eq!(answer, "[@/co:lon/f] [@/p/co:lon/g]\n");
}

/// A name that is cleaned up to nothing stands for what it is joined to, so with a file in the list it is
/// that file, but not where it ends in a slash (`util.syssearchpath.found`).
#[cfg(unix)]
#[test]
fn a_name_that_is_cleaned_up_to_nothing_finds_a_file_of_the_list() {
    let answer = searched(
        &["f"],
        "do name over '.', './.', 'x/..', './', 'x/../', ''\n\
         say search(top'/f', name, 'N') search(top'/f', name, 'C')\n\
         end",
    );
    let (found, none) = ("[@/f] []\n", "[] []\n");
    assert_eq!(answer, [found, found, found, none, none, none].concat());
}

/// A device is an entry that is no file, so it ends the search (`util.syssearchpath.found`).
#[cfg(unix)]
#[test]
fn a_device_ends_the_search() {
    let answer = searched(
        &["p/null"],
        "say search('/dev:'top'/p', 'null', 'N') search(top'/p:/dev', 'null', 'N')\n\
         say search(top'/p', '/dev/null', 'N')",
    );
    assert_eq!(answer, "[] [@/p/null]\n[]\n");
}

/// Only the cleaned-up name is looked up, so that components that `..` drops make no name too long, and a
/// name that stays too long is no entry (`util.index.names`, `util.syssearchpath.found`).
#[cfg(unix)]
#[test]
fn a_long_name_counts_as_it_is_cleaned_up() {
    let answer = searched(
        &["p/f"],
        "say search(top'/p', copies('x/../', 5000)'f', 'N')\n\
         say search(top || copies('/x', 5000)':'top'/p', 'f', 'N')\n\
         say search(top || copies('/x/..', 5000)'/p', 'f', 'N')",
    );
    assert_eq!(answer, "[@/p/f]\n[@/p/f]\n[@/p/f]\n");
}

/// Without a home directory, `~` is no directory in the list and names no file (`util.syssearchpath.list`).
#[cfg(unix)]
#[test]
fn a_home_that_is_not_there_is_no_directory() {
    let answer = searched(
        &["f", "p/f", "home/f"],
        "do home over .nil, '', 'home'\n\
         call value 'HOME', home, 'ENVIRONMENT'\n\
         say search('~:'top'/p', 'f', 'N') search('~', 'f', 'N') search('', '~/f', 'C')\n\
         end\n\
         call value 'HOME', top'/home', 'ENVIRONMENT'\n\
         say search('~:'top'/p', 'f', 'N') search('~', 'f', 'N') search('', '~/f', 'C')",
    );
    let without = "[@/p/f] [] []\n";
    assert_eq!(
        answer,
        [
            without,
            without,
            without,
            "[@/home/f] [@/home/f] [@/home/f]\n"
        ]
        .concat()
    );
}

/// A tilde is a character like any other when it is not the first (`util.syssearchpath.name`).
#[cfg(unix)]
#[test]
fn a_tilde_after_a_period_is_no_home_directory() {
    let answer = searched(
        &["~", "~d/f"],
        "say search('', './~', 'C') search('.', './~', 'N') search('./~d', 'f', 'N')",
    );
    assert_eq!(answer, "[@/~] [@/~] [@/~d/f]\n");
}

/// An entry that names nothing is not the root either (`util.syssearchpath.list`).
#[cfg(unix)]
#[test]
fn an_entry_that_names_nothing_is_no_directory() {
    let answer = searched(
        &["f"],
        "name = substr(top, 2)'/f'\n\
         say search('', name, 'N') search(':', name, 'N') search('~no-such-user', name, 'N')\n\
         say search('~no-such-user::/', name, 'N')",
    );
    assert_eq!(answer, "[] [] []\n[@/f]\n");
}

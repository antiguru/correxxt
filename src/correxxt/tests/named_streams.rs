//! A stream builtin that names a file again finds the stream it opened under
//! that name, and only that one: a moved current directory, a changed `HOME`,
//! a method's own table and a closed stream each count at the next call
//! (`r[bif.index.stream.lifetime]`). A name is used three times before each
//! change, so a builtin that remembers how it found the name has done so.

use correxxt::{Invocation, run_program};

/// Runs `program` in a scratch directory named `case` that holds `f.txt`,
/// `a/f.txt` and `b/f.txt`, and checks its standard output. Line `n` of the
/// three reads `on`, `an` and `bn`.
fn check(case: &str, program: &str, expected: &str) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("named_streams")
        .join(case);
    for (place, letter) in [("", 'o'), ("a", 'a'), ("b", 'b')] {
        let place = dir.join(place);
        std::fs::create_dir_all(&place).expect("a scratch directory");
        let lines: String = (1..=9).map(|line| format!("{letter}{line}\n")).collect();
        std::fs::write(place.join("f.txt"), lines).expect("an input file");
    }
    let outcome = run_program(
        "named_streams.rex",
        program.as_bytes().to_vec(),
        Invocation::none().with_directory(dir),
    );
    let stderr = String::from_utf8_lossy(&outcome.stderr);
    assert_eq!(outcome.exit_code, 0, "{case}: {stderr}");
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), expected, "{case}");
}

#[test]
fn a_relative_name_follows_the_current_directory() {
    check(
        "directory",
        "here = directory()\n\
         call directory here'/a'\n\
         say linein('f.txt') linein('f.txt') linein('f.txt')\n\
         call directory here'/b'\n\
         say linein('f.txt') linein('f.txt') linein('f.txt')\n\
         call directory here'/a'\n\
         say linein('f.txt') lines('f.txt', 'c') charin('f.txt',, 2)\n",
        "a1 a2 a3\nb1 b2 b3\na4 5 a5\n",
    );
}

/// `SETLOCAL` and `ENDLOCAL` move the current directory without `DIRECTORY`.
#[test]
fn a_relative_name_follows_endlocal() {
    check(
        "endlocal",
        "say linein('f.txt') linein('f.txt') linein('f.txt')\n\
         call setlocal\n\
         call directory 'a'\n\
         say linein('f.txt') linein('f.txt') linein('f.txt')\n\
         call endlocal\n\
         say linein('f.txt')\n",
        "o1 o2 o3\na1 a2 a3\no4\n",
    );
}

#[test]
fn a_name_with_a_tilde_follows_home() {
    check(
        "home",
        "here = directory()\n\
         call value 'HOME', here'/a', 'ENVIRONMENT'\n\
         say linein('~/f.txt') linein('~/f.txt') linein('~/f.txt')\n\
         call value 'HOME', here'/b', 'ENVIRONMENT'\n\
         say linein('~/f.txt') linein('~/f.txt') linein('~/f.txt')\n\
         call value 'HOME', here'/a', 'ENVIRONMENT'\n\
         say linein('~/f.txt')\n",
        "a1 a2 a3\nb1 b2 b3\na4\n",
    );
}

/// A method opens streams of its own, in the caller's activity or in another
/// one, and a routine and an internal call share the caller's.
#[test]
fn a_method_reads_from_the_start_and_a_routine_reads_on() {
    check(
        "owners",
        "say linein('f.txt') linein('f.txt') linein('f.txt')\n\
         reader = .Reader~new\n\
         say reader~three\n\
         say reader~start('THREE')~result\n\
         say routine() internal() linein('f.txt')\n\
         exit\n\
         internal: procedure\n  return linein('f.txt')\n\
         ::routine routine\n  return linein('f.txt')\n\
         ::class Reader\n\
         ::method three\n  return linein('f.txt') linein('f.txt') linein('f.txt')\n",
        "o1 o2 o3\no1 o2 o3\no1 o2 o3\no4 o5 o6\n",
    );
}

/// After a close, the name's next use opens one stream for every spelling of
/// it. A builtin that went back to the closed stream would leave the second
/// spelling with another one, which reads line 1 too.
#[test]
fn a_closed_name_opens_one_stream_for_all_its_spellings() {
    for (case, close) in [
        ("lineout", "call lineout 'f.txt'"),
        ("close", "call stream 'f.txt', 'c', 'close'"),
        ("other spelling", "call stream './f.txt', 'c', 'close'"),
    ] {
        check(
            case,
            &format!(
                "say linein('f.txt') linein('f.txt') linein('f.txt')\n\
                 {close}\n\
                 say linein('f.txt') linein('./f.txt') linein('f.txt')\n"
            ),
            "o1 o2 o3\no1 o2 o3\n",
        );
    }
}

/// More names in turn than a table remembers, with two spellings of each file.
#[test]
fn many_names_in_turn_each_keep_their_stream() {
    check(
        "many",
        "names = .Array~of('f.txt', './f.txt', 'a/f.txt', 'a//f.txt', 'b/f.txt', 'b/../b/f.txt')\n\
         do 3\n  \
           line = ''\n  \
           do name over names\n    line = line linein(name)\n  end\n  \
           say line\n\
         end\n",
        " o1 o2 a1 a2 b1 b2\n o3 o4 a3 a4 b3 b4\n o5 o6 a5 a6 b5 b6\n",
    );
}

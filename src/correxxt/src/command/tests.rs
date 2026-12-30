use super::*;

/// The words of `env.commands.path.words`.
#[test]
fn path_splits_on_blanks_and_keeps_quoted_runs_whole() {
    let split = |text: &str| scan_command(text.as_bytes()).expect("few words");
    assert_eq!(
        split("echo one two"),
        [b"echo".to_vec(), b"one".to_vec(), b"two".to_vec()]
    );
    assert_eq!(split("a\tb"), [b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(split("  a   b  "), [b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(split("\"a b\" c"), [b"a b".to_vec(), b"c".to_vec()]);
    assert_eq!(split("\"a b\""), [b"a b".to_vec()]);
    // A quote that closes nothing keeps every byte after it.
    assert_eq!(split("\"a b"), [b"a b".to_vec()]);
    assert_eq!(split(""), Vec::<Vec<u8>>::new());
}

/// A word that begins with a double quote ends at the first one with a blank, a tab or the end of
/// the string behind it. In any other word a quote is a character like the rest.
#[test]
fn a_quoted_word_ends_where_a_word_ends_behind_a_quote() {
    let split = |text: &str| -> Vec<String> {
        let words = scan_command(text.as_bytes()).expect("few words");
        words
            .into_iter()
            .map(|word| String::from_utf8(word).expect("a text of the test"))
            .collect()
    };
    assert_eq!(split("\"x\"y \"p q\"r\" s\""), ["x\"y \"p q\"r", "s\""]);
    assert_eq!(split("a\"b c\"d"), ["a\"b", "c\"d"]);
    assert_eq!(split("\"\" \"a\"\tb"), ["", "a", "b"]);
    assert_eq!(split("a \""), ["a", ""]);
    assert_eq!(split("a\n'b c'\\ d"), ["a\n'b", "c'\\", "d"]);
}

/// A 401st word is a failed split, not a truncated one.
#[test]
fn a_command_with_too_many_words_does_not_split() {
    assert!(scan_command(&b"a ".repeat(400)).is_some_and(|words| words.len() == 400));
    assert!(scan_command(&b"a ".repeat(401)).is_none());
}

/// Every registered environment name, and the shell each resolves to.
#[test]
fn the_registered_environments_resolve_to_their_shells() {
    let shell = |name: &[u8]| match handler_for(name) {
        Some(Handler::Shell(shell)) => shell,
        _ => panic!("{} named no shell", String::from_utf8_lossy(name)),
    };
    for name in [b"".as_slice(), b"COMMAND", b"SYSTEM", b"sh", b"SH"] {
        assert_eq!(shell(name), "sh");
    }
    assert_eq!(shell(b"BASH"), "bash");
    assert_eq!(shell(b"tcsh"), "tcsh");
    assert!(matches!(handler_for(b"path"), Some(Handler::Path)));
    assert!(handler_for(b"nosuchhandler").is_none());
}

/// `cd ~` with `HOME` unset goes to the shell, as a bare `cd` or `cd ~/x`
/// with `HOME` unset does, and the directory stays. The rc is the
/// shell's own and is not asserted.
#[test]
fn cd_home_with_home_unset_goes_to_the_shell() {
    let source = b"here = directory()\n\
        'unset HOME'\n\
        'cd ~'\n\
        say 'stayed' (directory() == here)\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "stayed 1\n");
}

/// `cd` to `..` after the name of a file answers 20 and leaves the directory as it was, though macOS's
/// `realpath` resolves such a name (`env.commands.cd`).
#[test]
fn cd_to_the_parent_of_a_file_is_refused() {
    use std::hash::BuildHasher as _;
    let unique = std::hash::RandomState::new().hash_one(std::process::id());
    let directory = std::env::temp_dir().join(format!("command-cd-{unique:016x}"));
    std::fs::create_dir(&directory).expect("a new directory");
    std::fs::write(directory.join("file"), b"").expect("a file");
    let directory = std::fs::canonicalize(&directory).expect("its physical name");
    let source = format!(
        "call directory '{}'\n\
        here = directory()\n\
        'cd file/..'\n\
        say rc (directory() == here)\n",
        directory.display()
    );
    let outcome = crate::run_program("/t.rex", source.into_bytes(), crate::Invocation::none());
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "20 1\n");
}

/// The value half of an in-process `export`, read as a shell reads it: the
/// braced reference, single quotes that stop expansion, a backslash that keeps
/// the next byte, and a `$` that starts no reference.
#[test]
fn an_export_value_is_unquoted_and_expanded_as_a_shell_would() {
    let source = b"e = 'ENVIRONMENT'\n\
        call value 'A4ZQ_H', 'hv', e\n\
        'export A4ZQ_V=${A4ZQ_H}x \"$A4ZQ_H y\" ''$A4ZQ_H'' \\$A4ZQ_H a$ ${A4ZQ_H $-'\n\
        say '['value('A4ZQ_V', , e)']'\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "[hvx hv y $A4ZQ_H $A4ZQ_H a$ ${A4ZQ_H $-]\n"
    );
}

/// Blanks and tabs before `cd` still leave it to the interpreter, and the
/// blanks after a quoted directory are not part of its name.
#[test]
fn cd_after_leading_blanks_and_before_trailing_ones_is_done_here() {
    let source = b"call directory '/'\n\
        ' \tcd \"/usr\"  '\n\
        say rc directory()\n";
    let outcome = crate::run_program("/t.rex", source.to_vec(), crate::Invocation::none());
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout), "0 /usr\n");
}

#[test]
fn an_externally_reaped_child_answers_minus_one_as_an_error() {
    use rustix::process::{Pid, WaitOptions, waitpid};
    let running = std::process::Command::new("sh")
        .args(["-c", "exit 5"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("child");
    let pid = Pid::from_raw(i32::try_from(running.id()).unwrap()).unwrap();
    let (_, status) = waitpid(Some(pid), WaitOptions::empty())
        .expect("external reap")
        .expect("status");
    assert_eq!(status.exit_status(), Some(5));
    let waited = collect(running, None, None, [true, true], None);
    assert_eq!(waited.rc, -1);
    // A negative return code, as for a child a signal ended: ERROR, which
    // `TRACE NORMAL` does not show, not FAILURE.
    assert_eq!(
        CommandOutcome::of(waited.rc).status.condition(),
        Some("ERROR")
    );
    assert!(waited.out.is_empty() && waited.err.is_empty());
}

#[test]
fn an_owned_child_keeps_its_status_and_error_mapping() {
    let running = std::process::Command::new("sh")
        .args(["-c", "exit 5"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("child");
    let waited = collect(running, None, None, [true, true], None);
    assert_eq!(waited.rc, 5);
    assert_eq!(
        CommandOutcome::of(waited.rc).status.condition(),
        Some("ERROR")
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "waits for real pool workers to return"
)]
fn unused_command_worker_returns_after_drop_unwind_and_exec_failure() {
    let mut interp = Interp::new();
    interp.pool = crate::scheduler::Pool::new(1 << 20, 1);
    let reserve = || ReservedWorker::new(interp.pool.reserve().expect("spawn").expect("worker"));
    drop(reserve());
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _worker = reserve();
        panic!("unwind before dispatch");
    }));
    assert!(unwound.is_err());
    for _ in 0..3 {
        assert!(matches!(
            start(
                &interp,
                &Handler::Path,
                b"/no-such-command-t88e2",
                None,
                None
            ),
            Ok(Child::Ran(Waited {
                rc: UNKNOWN_COMMAND,
                ..
            }))
        ));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while interp.pool.threads() > 1 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    interp.pool.fix_at_bound();
    let worker = loop {
        if let Some(worker) = interp.pool.reserve().expect("reserve") {
            break worker;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reserved worker never returned"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(interp.pool.threads(), 1);
    worker.run(Box::new(|| {}));
}

#[test]
fn a_reader_panic_preserves_the_other_reader_and_child_status() {
    for panicking in [Piece::Out, Piece::Err] {
        let observed = std::sync::Mutex::from(Vec::new());
        let written = |piece, bytes: Vec<u8>| {
            assert_ne!(piece, panicking, "reader callback panic");
            observed.lock().unwrap().extend(bytes);
        };
        let running = std::process::Command::new("sh")
            .args(["-c", "printf output; printf error >&2"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("child");
        let waited = collect(
            running,
            None,
            None,
            [false, false],
            Some((&written, Piece::Out, Piece::Err)),
        );
        assert_eq!(waited.rc, 0);
        assert!(waited.out.is_empty() && waited.err.is_empty());
        let expected: &[u8] = if panicking == Piece::Out {
            b"error"
        } else {
            b"output"
        };
        assert_eq!(*observed.lock().unwrap(), expected);
    }
}

#[test]
fn a_real_reader_eof_preserves_the_other_pipes_large_output() {
    for first in [1, 2] {
        // The child writes `first` to descriptor `first`, closes it, and then
        // writes 200,000 `x` to the other descriptor.
        let other = 3 - first;
        let running = std::process::Command::new("sh")
            .args([
                "-c",
                "printf first >&\"$1\"; eval \"exec $1>&-\"; \
                 head -c 200000 /dev/zero | tr '\\000' x >&\"$2\"",
                "sh",
                &first.to_string(),
                &other.to_string(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("child");
        let waited = collect(running, None, None, [false, false], None);
        assert_eq!(waited.rc, 0);
        let (early, late) = if first == 1 {
            (&waited.out, &waited.err)
        } else {
            (&waited.err, &waited.out)
        };
        assert_eq!(early, b"first");
        assert_eq!(late, &vec![b'x'; 200000]);
    }
}

/// What `program` prints with the handler `h` in use under the name `h`, whose method `command`
/// has the body `body` and finds the command in `c` and the context in `ctx`. It ends with 0, and
/// a collection on every allocation changes nothing.
fn with_handler(program: &str, body: &str) -> String {
    let source = format!(
        "x = .commandhandler~register('h', .h~new)\n{program}\n::class h inherit commandhandler\n\
         ::method command unguarded\n  use arg c, ctx\n{body}\n"
    );
    let ran = [crate::run_program, crate::run_program_collect_every_alloc].map(|run| {
        let text = source.as_bytes().to_vec();
        let outcome = run("/t.rex", text, crate::Invocation::none());
        assert_eq!(outcome.exit_code, 0, "{source}");
        String::from_utf8_lossy(&outcome.stdout).into_owned()
    });
    assert_eq!(ran[0], ran[1]);
    ran.into_iter().next().unwrap_or_default()
}

/// A target takes a line as the handler writes it, and an open line once the command is over: both
/// while the context is valid, and before the description of the command's condition is found.
#[test]
fn the_targets_take_the_lines_before_the_condition_of_the_command() {
    let printed = with_handler(
        "signal on user mine name w\n\
         address h 'go' with output using (.target~new)\n\
         w: say condition('d') .kept~isValid\n\
         ::class target subclass outputstream\n\
         ::method lineout\n  say arg(1) .kept~isValid; return 0\n\
         ::class description\n\
         ::method string\n  say 'asked' .kept~isValid; return 'text'",
        "  .local~kept = ctx; ctx~output~lineout('one'); ctx~output~charout('two')\n  say 'over'\n\
         return ctx~raise('user mine', 1, .description~new)",
    );
    assert_eq!(printed, "one 1\nover\ntwo 1\nasked 0\ntext 0\n");
}

/// A condition that ends the handler's method keeps its own objects while a method of the target
/// raises and traps another one, and a condition of the target gets none of them.
#[test]
fn a_waiting_condition_keeps_its_objects_apart_from_the_targets() {
    let printed = with_handler(
        "do how over 'traps', 'fails'\n  call one how\nend\nexit 0\n\
         one:\n  signal on user mine name w; signal on syntax name w\n\
         address h 'go' with output using (.target~new(arg(1)))\n\
         w: o = condition('o')\n\
         say o~condition '['o~description']' o~additional~makeString('l', '|')\n  return\n\
         ::class target subclass outputstream\n\
         ::method init\n  expose how; use arg how\n\
         ::method lineout\n  expose how\n\
         if how = 'fails' then raise syntax 40.1 array ('theirs')\n\
         signal on user other name o\n\
         raise user other description 'other' additional (.array~of(3)) return 0\n\
         o: return 0",
        "  ctx~output~lineout('one')\n\
         raise user mine description 'mine' additional (.array~of(1, 2))",
    );
    assert_eq!(printed, "USER MINE [mine] 1|2\nSYNTAX [] theirs\n");
}

/// The parts of the conditions that a handler asks for, under a collection on every allocation: a
/// SYNTAX error with a gap in its array, and one that has no message.
#[test]
fn a_condition_that_a_handler_asks_for_has_its_parts() {
    let printed = with_handler(
        "do what over 'gap', 'none', 'error'\n  call one what\nend\nexit 0\n\
         one:\n  signal on error name w; signal on syntax name w\n\
         address h arg(1)\n\
         w: o = condition('o')\n\
         say o~condition o~code o~rc o~additional~makeString('l', '|') o~additional~size\n\
         return",
        "  a = .array~new(3); a[1] = 'x' arg(); a[3] = 'z'\n\
         select\n\
           when c = 'gap' then return ctx~raise('syntax', 40.4, a)\n\
           when c = 'none' then return ctx~raise('syntax', 40.999, a)\n\
           otherwise return ctx~raise('error', 'the' c, , a)\n\
         end",
    );
    assert_eq!(
        printed,
        "SYNTAX 40.4 40 x 2|z 3\nSYNTAX 98.941 98 40.999 1\n\
         ERROR The NIL object the error x 2|z 3\n"
    );
}

/// A command inside a command and one that ends while another runs leave each context with its own
/// command, and a handler that takes itself out of use still runs to its end.
#[test]
fn commands_of_several_activities_keep_their_contexts() {
    let printed = with_handler(
        "v = 'main'\n\
         m = .other~new~start('run'); call syssleep 0.1\n\
         address h 'long'; say rc v; say m~result\n\
         ::class other\n\
         ::method run unguarded\n  v = 'other'; address h 'short'; return rc v",
        "  if c = 'short' then call syssleep 0.3\n\
         if c = 'long' then do; address h 'inner'; x = .commandhandler~deregister('h'); call syssleep 0.6; end\n\
         ctx['v'] = c ctx['v']; return ctx~isValid c",
    );
    assert_eq!(printed, "1 long long main\n1 short short other\n");
}

/// What the interpreter alone holds between two steps of a command outlives a collection: the
/// context and a long command, an answer that the handler made, and what it asked for, even once
/// the description's own method has emptied the context's record of it.
#[test]
fn what_a_handler_made_outlives_its_method() {
    let printed = with_handler(
        "address h 'a command of many characters' with output using (.array~new)\n\
         say rc\n\
         signal on user mine name w\n\
         address h 'another command of many characters'\n\
         w: o = condition('o'); say o~description o~additional~makeString('l', '|') o~rc\n\
         ::class description\n\
         ::method string\n\
         .kept~pending~empty; drop x; x = .array~of('some', 'garbage'); return 'told'",
        "  if ctx~isRedirected('o') then do\n\
           ctx~output~charout('kept'); return 'an answer to' c\n\
         end\n\
         .local~kept = ctx\n\
         ctx~raise('user mine', 'the return code of' c, .description~new, .array~of('of', c))",
    );
    assert_eq!(
        printed,
        "an answer to a command of many characters\n\
         told of|another command of many characters \
         the return code of another command of many characters\n"
    );
}

/// The additional object of a handler's condition is still there when a method that takes the
/// trace lines of the command has made objects of its own.
#[test]
fn a_condition_keeps_its_additional_object_while_the_command_is_traced() {
    let printed = with_handler(
        "x = .traceoutput~destination(.taker~new)\n\
         signal on error name w; trace c\n\
         address h 'a command of many characters'\n\
         w: trace o; say condition('o')~additional~makeString('l', '|')\n\
         ::class taker\n\
         ::method lineout\n  x = .array~of('some', 'garbage'); return 0",
        "  return ctx~raise('error', 5, , .array~of('of', c))",
    );
    assert_eq!(printed, "of|a command of many characters\n");
}

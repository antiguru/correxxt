use super::{arguments, needs_shell, program_names, resolve, search_directories};

/// **A pipe, a redirection or `&` outside quotes leaves a command to `cmd.exe`**, and nothing
/// else does: measured on ooRexx on Windows, `echo a | sort`, `echo a > f`, `echo a < nul` and
/// `echo a&echo b` went through `cmd.exe`, and `echo ^x`, `echo %OS%`, `echo (x)`, `echo x,y;z`,
/// `echo x=y` and `echo "a|b"` started `echo.exe` itself.
// spec: env.commands.windows.program
#[test]
fn only_a_pipe_a_redirection_or_an_ampersand_outside_quotes_needs_the_shell() {
    for command in [
        &b"echo a | sort"[..],
        b"echo a > f",
        b"echo a < nul",
        b"echo a&echo b",
        b"echo a && echo b",
        b"echo \"a\" | sort",
    ] {
        assert!(needs_shell(command), "{}", String::from_utf8_lossy(command));
    }
    for command in [
        &b"echo ^x"[..],
        b"echo %OS%",
        b"echo (x)",
        b"echo x,y;z",
        b"echo x=y",
        b"echo \"a|b\"",
        b"echo \"a&b\"",
        b"printf [%s] \"x>y\"",
        b"",
    ] {
        assert!(
            !needs_shell(command),
            "{}",
            String::from_utf8_lossy(command)
        );
    }
}

/// The names tried for a program are the quoted first part alone, or else the line up to each
/// blank in turn, as ooRexx found `C:\Program Files\...\echo.exe spaced` without quotes.
#[test]
fn the_names_tried_are_the_quoted_part_or_each_prefix_up_to_a_blank() {
    let names =
        |command: &'static [u8]| -> Vec<(&'static [u8], &'static [u8])> { program_names(command) };
    assert_eq!(
        names(b"echo hi there"),
        [
            (&b"echo"[..], &b" hi there"[..]),
            (b"echo hi", b" there"),
            (b"echo hi there", b""),
        ]
    );
    assert_eq!(
        names(b"  \"C:\\Program Files\\x.exe\" a b"),
        [(&b"C:\\Program Files\\x.exe"[..], &b" a b"[..])]
    );
    assert_eq!(names(b"\"unclosed a"), [(&b"unclosed a"[..], &b""[..])]);
    assert_eq!(names(b"echo"), [(&b"echo"[..], &b""[..])]);
    assert!(names(b"   ").is_empty());
}

/// A name without an extension gets `.exe`, a relative path is taken against the interpreter's
/// directory, a bare name is looked for in the directories in their order, and only `.exe` and
/// `.com` files count, so that `tb1.bat` and `ver` go to `cmd.exe`.
#[test]
fn a_program_resolves_to_an_exe_or_com_file_alone() {
    let files: [&[u8]; 6] = [
        br"C:\Git\usr\bin\echo.exe",
        br"C:\work\myecho.exe",
        br"C:\work\sub\myecho2.exe",
        br"C:\work\tb1.bat",
        br"C:\Windows\System32\cmd.exe",
        br"C:\Windows\System32\more.com",
    ];
    let is_file = |name: &[u8]| files.iter().any(|file| file.eq_ignore_ascii_case(name));
    let directories = [
        br"C:\work".to_vec(),
        br"C:\Windows\System32".to_vec(),
        br"C:\Git\usr\bin".to_vec(),
    ];
    let found = |name: &[u8]| resolve(name, br"C:\work", &directories, is_file);
    assert_eq!(found(b"echo"), Some(br"C:\Git\usr\bin\echo.exe".to_vec()));
    assert_eq!(
        found(b"echo.exe"),
        Some(br"C:\Git\usr\bin\echo.exe".to_vec())
    );
    assert_eq!(found(b"myecho"), Some(br"C:\work\myecho.exe".to_vec()));
    assert_eq!(
        found(br"sub\myecho2"),
        Some(br"C:\work\sub\myecho2.exe".to_vec())
    );
    assert_eq!(
        found(b"cmd"),
        Some(br"C:\Windows\System32\cmd.exe".to_vec())
    );
    assert_eq!(
        found(br"C:\Git\usr\bin\echo.exe"),
        Some(br"C:\Git\usr\bin\echo.exe".to_vec())
    );
    assert_eq!(
        found(b"more.com"),
        Some(br"C:\Windows\System32\more.com".to_vec())
    );
    assert_eq!(
        found(b"MORE.COM"),
        Some(br"C:\Windows\System32\MORE.COM".to_vec())
    );
    assert_eq!(found(b"tb1"), None);
    assert_eq!(found(b"tb1.bat"), None);
    assert_eq!(found(b"ver"), None);
    assert_eq!(found(br"sub\"), None);
}

/// The directories come in Windows' order: the running program's, the interpreter's, the
/// system's, then each of `PATH`, without empty entries or their quotes.
#[test]
fn the_search_directories_come_in_the_order_windows_looks() {
    assert_eq!(
        search_directories(
            Some(br"C:\rexx\bin"),
            br"D:\work",
            br"C:\Windows",
            br#"C:\a;;"C:\b c"; C:\d "#
        ),
        [
            br"C:\rexx\bin".to_vec(),
            br"D:\work".to_vec(),
            br"C:\Windows\System32".to_vec(),
            br"C:\Windows\System".to_vec(),
            br"C:\Windows".to_vec(),
            br"C:\a".to_vec(),
            br"C:\b c".to_vec(),
            br"C:\d".to_vec(),
        ]
    );
}

/// The program gets the rest of the line as it stands, but for the one blank after its name.
#[test]
fn the_arguments_are_the_rest_after_one_blank() {
    assert_eq!(arguments(b""), None);
    assert_eq!(arguments(b" a  b"), Some(&b"a  b"[..]));
    assert_eq!(arguments(b"  a"), Some(&b" a"[..]));
    assert_eq!(arguments(b"\ta"), Some(&b"a"[..]));
    assert_eq!(arguments(b"x y"), Some(&b"x y"[..]));
    assert_eq!(arguments(b" "), Some(&b""[..]));
}

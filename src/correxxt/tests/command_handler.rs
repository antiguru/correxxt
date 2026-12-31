//! Command environments written in Rexx (`.CommandHandler`) on `rexx`: ooTest's own
//! group for them, held to the oracle's counts, and a program for what the group
//! does not reach, held to the oracle's output. Each run has a private
//! `REXX_API_DIR` and stops its daemon after.

use correxxt_inventory::errors::expand;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

#[path = "support/api_socket.rs"]
mod api_socket;
#[path = "support/bounded.rs"]
mod bounded;

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

/// This test's directory `name` under cargo's target, emptied first.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("command-handler")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

/// `rexx` running `arguments` in `cwd` with a service of its own, which is
/// stopped after; `library_path`, where given, is the run's library path.
fn run_rexx(arguments: &[&str], cwd: &Path, library_path: Option<&Path>) -> Output {
    let service = api_socket::private_service();
    let api = service.dir();
    let bin = Path::new(REXX).parent().expect("rexx has a directory");
    let path = std::env::join_paths(std::iter::once(bin.to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("a PATH");
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command
        .args(["-k", "5", "300"])
        .arg(REXX)
        .args(arguments)
        .current_dir(cwd)
        .env("REXX_API_DIR", api)
        .env("PATH", path)
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("REXX_SWITCH_MODE")
        .stdin(Stdio::null());
    if let Some(library_path) = library_path {
        command.env("LD_LIBRARY_PATH", library_path);
    }
    let output = command.output().expect("rexx runs");
    let _ = Command::new(bin.join("rxapi"))
        .arg("--stop")
        .env("REXX_API_DIR", api)
        .output();
    bounded::ended_on_its_own(output, &format!("{arguments:?}"))
}

fn copy(from: &Path, to: &Path) {
    let status = Command::new("cp")
        .arg("-r")
        .arg(from)
        .arg(to)
        .status()
        .expect("cp runs");
    assert!(status.success(), "cp {} {}", from.display(), to.display());
}

/// The number a summary line `label` reports.
fn count(stdout: &str, label: &str) -> usize {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix(label))
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or_else(|| panic!("no {label} line:\n{stdout}"))
}

/// `base/class/CommandHandler.testGroup` through `testOORexx.rex`: the
/// counts are the oracle's, none failing.
#[test]
fn the_command_handler_group_passes_with_the_oracles_counts() {
    let run = scratch("group");
    let ootest = repository().join("ootest");
    let dir = run.join("ooRexx/base/class");
    std::fs::create_dir_all(&dir).expect("the group's directory");
    copy(&ootest.join("framework"), &run.join("framework"));
    copy(
        &ootest.join("ooRexx/base/class/CommandHandler.testGroup"),
        &dir,
    );
    for file in ["testOORexx.rex", "worker.rex", "ooTest.frm"] {
        copy(&ootest.join(file), &run);
    }
    // `ooTest.frm` requires `rxregexp.cls`, which this crate ships and runs:
    // nothing is copied or put on a library path for it.
    let output = run_rexx(
        &[
            "testOORexx.rex",
            "-f",
            "ooRexx/base/class/CommandHandler.testGroup",
            "-U",
            "-V",
            "2",
        ],
        &run,
        None,
    );
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        stdout.contains("Tests ran:"),
        "no summary; exit status {:?}:\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let counts = [
        count(&stdout, "Tests ran:"),
        count(&stdout, "Assertions:"),
        count(&stdout, "Failures:"),
        count(&stdout, "Errors:"),
    ];
    assert_eq!(
        counts,
        [80, 440, 0, 0],
        "tests, assertions, failures, errors:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0), "the exit status");
}

/// What the group does not reach, measured against the oracle: a native
/// handler's object (`kind`, `name`, one object per handler), a command a
/// handler written in Rexx forwards to the native one it covers with the
/// caller's `ADDRESS ... WITH` output, error and input, the forwarded
/// command's `ERROR`, and the natives' refusals.
#[test]
fn a_forwarded_command_keeps_the_callers_redirection() {
    const PROGRAM: &str = r#"native = .CommandHandler~handler("sh")
say native~kind native~name (native == .CommandHandler~environments["SH"])
.CommandHandler~register("sh", .Forward~new(native))
address sh "echo out; echo err 1>&2" with output stem o. error stem e.
say rc o.0 o.1 e.0 e.1
in.1 = "x y"; in.0 = 1
address sh "cat" with input stem in. output stem o.
say rc o.0 o.1
call on error name got
address sh "exit 5"
say "after" rc
say (.CommandHandler~deregister("sh") \== native) (.CommandHandler~handler("sh") == native)
.CommandHandler~register("z", .Bad~new)
address z "a"
say "z" rc
call refused .message~new(.CommandHandler, "DEREGISTER", "I", "nosuchname")
call refused .message~new(.CommandContext~new(.object~new, "z"), "GETVAR", "I", "a")
exit
got:
  say "ERROR" rc condition("D")
  return
refused: procedure
  use arg msg
  signal on syntax name bad
  msg~send
  say "no error"
  return
bad:
  say condition("O")~code condition("O")~additional~makeString('l', ',')
  return
::class Forward inherit CommandHandler
::method init
  expose below
  use arg below
::method command
  expose below
  use arg command, caller
  return below~command(command, caller)
::class Bad inherit CommandHandler
::method command
  use arg c, ctx
  signal on syntax name x
  return ctx~isRedirected("zz")
x: return condition("O")~code condition("O")~additional~makeString('l', ',')
"#;
    // Measured, oracle, exit status 0 and nothing on stderr.
    const EXPECTED: &str = "REDIRECTING SH 1\n\
                            0 1 out 1 err\n\
                            0 1 x y\n\
                            ERROR 5 exit 5\n\
                            after 5\n\
                            1 1\n\
                            z 93.914 1,Input, Output, Error, or Same,zz\n\
                            98.956 nosuchname\n\
                            98.954 after its command has ended\n";
    let run = scratch("forward");
    std::fs::write(run.join("forward.rex"), PROGRAM).expect("the program");
    let output = run_rexx(&["forward.rex"], &run, None);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        EXPECTED,
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0), "the exit status");
}

/// The end of the programs below: a handler `PASSON` that forwards each
/// command it gets to `sh`.
#[cfg(unix)]
const PASS_ON: &str = "::class passon inherit CommandHandler\n::method command unguarded\n\
                       \x20 use arg command, caller\n\
                       \x20 return .commandhandler~handler('sh')~command(command, caller)\n";

/// Runs `program` followed by [`PASS_ON`], which writes `expected` and nothing
/// to standard error, and ends with 0.
#[cfg(unix)]
#[track_caller]
fn passes_on(name: &str, program: &str, expected: &str) {
    let run = scratch(name);
    let program =
        format!("x = .commandhandler~register('passon', .passon~new)\n{program}{PASS_ON}");
    std::fs::write(run.join("program.rex"), program).expect("the program");
    let output = run_rexx(&["program.rex"], &run, None);
    let (out, err) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert_eq!((&*out, &*err), (expected, ""));
    assert_eq!(output.status.code(), Some(0), "the exit status");
}

/// Another activity runs while a forwarded command does, so a command can
/// wait for what that activity does: `cat` for the text it writes to the
/// FIFO. A forward that keeps the others from running never ends. The bytes
/// are the oracle's.
// spec: class.nativecommandhandler.command.wait
#[cfg(unix)]
#[test]
fn a_forwarded_command_can_wait_for_another_activity() {
    passes_on(
        "forward-fifo",
        "address sh 'mkfifo fifo'\nm = .other~new~start('write')\n\
         address passon 'cat fifo'\nsay 'rc' rc\n\
         ::class other\n::method write\n  call SysSleep 0.2\n\
         \x20 address sh 'echo written >fifo'\n",
        "written\nrc 0\n",
    );
}

/// A forwarded command keeps its redirected output and error where a command
/// another activity began before it ends while it runs. The bytes are the
/// oracle's.
// spec: class.nativecommandhandler.command.wait
#[cfg(unix)]
#[test]
fn a_forwarded_command_keeps_its_output_as_an_earlier_one_ends() {
    passes_on(
        "forward-overlap",
        "m = .other~new~start('first')\ncall SysSleep 0.5\n\
         address passon 'echo one; sleep 2; echo two; echo bad >&2; exit 3',\n\
         \x20 with output stem o. error stem e.\n\
         say rc o.0 o.1 o.2 e.0 e.1\nsay m~result\n\
         ::class other\n::method first\n\
         \x20 address passon 'echo early; sleep 1; echo late' with output stem s.\n\
         \x20 return rc s.0 s.1 s.2\n",
        "3 2 one two 1 bad\n0 2 early late\n",
    );
}

/// A condition that a target raises, which ends the command's clause, leaves the other target what
/// the command wrote, a last part line and the lines of a target that is also the input included,
/// and leaves no file open. The bytes are the oracle's.
// spec: instr.address.with.ended.target
#[cfg(target_os = "linux")]
#[test]
fn a_condition_of_a_target_ends_the_redirection() {
    const PROGRAM: &str = r#"do how over 'USER', 'SYNTAX'
  .local~how = how
  call file
  call same
end
.local~how = 'USER'
call early
call both
exit
file: procedure
  signal on any
  address system 'printf "a\nb"; echo e >&2' with output stream 'kept.txt' error using (.refuses~new)
  say 'not reached'
any: say condition('c') files() linein('kept.txt') linein('kept.txt') lines('kept.txt')
  call stream 'kept.txt', 'c', 'close'
  return
same: procedure
  s.0 = 1
  s.1 = 'in'
  signal on any name ended
  address system 'cat; printf b; echo e >&2' with input stem s. output stem s. error using (.refuses~new)
  say 'not reached'
ended: say condition('c') s.0 s.1
  return
early: procedure
  signal on any name stopped
  address system 'echo out; sleep 0.3; echo e >&2' with output using (.refuses~new) error stream 'kept.txt'
  say 'not reached'
stopped: say 'early' condition('c') files()
  return
both: procedure
  signal on user full
  call on user last
  address system 'printf b; echo e >&2' with output using (.last~new) error using (.refuses~new)
  say 'not reached'
full: say 'both' condition('c')
  return
last: say 'not reached'
  return
files: procedure
  address system 'ls -l /proc/$PPID/fd 2>/dev/null | grep -c kept.txt' with output stem open.
  return open.1
::class refuses inherit OutputStream
::method lineOut
  if .how = 'USER' then raise user full return 0
  raise syntax 93.900 array('x')
::class last inherit OutputStream
::method lineOut
  say 'last' arg(1)
  raise user last return 0
"#;
    let run = scratch("target-ends");
    std::fs::write(run.join("ends.rex"), PROGRAM).expect("the program");
    let output = run_rexx(&["ends.rex"], &run, None);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "USER FULL 0 a b 0\nUSER FULL 2 in\nSYNTAX 0 a b 0\nSYNTAX 2 in\n\
         early USER FULL 0\nlast b\nboth USER FULL\n"
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0), "the exit status");
}

/// The error of a forwarded command is written also when the output's target raises a condition,
/// which goes on to the handler after that. The bytes are the oracle's.
// spec: class.nativecommandhandler.command
#[cfg(unix)]
#[test]
fn a_forwarded_command_keeps_its_error_when_the_outputs_target_raises() {
    passes_on(
        "forward-refused",
        "signal on syntax\n\
         address passon 'echo out; echo err >&2' with output using (.refuses~new) error stem e.\n\
         say 'not reached'\nsyntax: say condition('o')~code e.0 e.1\nexit\n\
         ::class refuses inherit OutputStream\n::method lineOut\n\
         \x20 raise syntax 93.900 array('x')\n",
        "93.900 1 err\n",
    );
}

/// A `.CommandHandler` native sent without a required argument raises 88.901, numbered and at
/// the sending clause's line, as the oracle's native signature check does; ours raised 93.903.
#[test]
fn a_missing_native_argument_raises_88_901() {
    const PROGRAM: &str = r#"call refused .message~new(.CommandHandler, "HANDLER")
call refused .message~new(.CommandHandler, "HANDLER", "A", .array~new(1))
.CommandHandler~handler
exit
refused: procedure
  use arg msg
  signal on syntax name bad
  msg~send
  say "no error"
  return
bad:
  say condition("O")~code condition("O")~additional~makeString('l', ',')
  return
"#;
    // Measured, oracle, exit status 168.
    const STDOUT: &str = "88.901 1\n88.901 1\n";
    const STDERR: &str = "       *-* ⟨101.20¦HANDLER¦CommandHandler⟩\n\
                          \x20    3 *-* .CommandHandler~handler\n\
                          Error 88 running {path} line 3:  ⟨88⟩\n\
                          Error 88.901:  ⟨88.901¦1⟩\n";
    let run = scratch("missing");
    std::fs::write(run.join("missing.rex"), PROGRAM).expect("the program");
    let output = run_rexx(&["missing.rex"], &run, None);
    let path = run.join("missing.rex");
    assert_eq!(output.status.code(), Some(168), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), STDOUT);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        expand(&STDERR.replace("{path}", &path.display().to_string()))
    );
}

/// A `NativeCommandHandler` native run on an object that stands for no native handler raises
/// 98.907 naming the class, as a borrowed method of the library does (`r[class.object.deviation.206]`):
/// `kind` defined on another class, and a context's `!forward` given another object.
#[test]
fn a_native_handler_method_on_another_object_raises_98_907() {
    const PROGRAM: &str = r#".holder~define('K', .NativeCommandHandler~method('KIND'))
signal on syntax name bad
say .holder~new~k
bad: say 'kind' condition('o')~code condition('o')~additional~makeString('l', ',')
.CommandHandler~register('spec_native_other', .Sender~new)
address spec_native_other 'x'
exit
::class holder
::class Sender inherit CommandHandler
::method command
  use arg command, caller
  signal on syntax name refused
  x = caller~'!forward'(.object~new, command)
  return 0
refused:
  say 'forward' condition('o')~code condition('o')~additional~makeString('l', ',')
  return 0
"#;
    // Measured, oracle, exit status 0 and nothing on stderr.
    const STDOUT: &str = "kind 98.907 NativeCommandHandler\nforward 98.907 NativeCommandHandler\n";
    let run = scratch("other");
    std::fs::write(run.join("other.rex"), PROGRAM).expect("the program");
    let output = run_rexx(&["other.rex"], &run, None);
    assert_eq!(String::from_utf8_lossy(&output.stdout), STDOUT);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0), "the exit status");
}

/// The items of an array that the handler empties outlive a collection between two reads, and the file of a named one is
/// closed when a command ends that left some of it unread.
#[test]
fn an_input_read_in_part_keeps_its_items_and_closes_its_file() {
    let dir = scratch("input-read-in-part");
    let program = dir.join("part.rex");
    std::fs::write(
        &program,
        r#"
x = .commandhandler~register('part', .reader~new)
.local~itemsLeft = .array~of(.item~new('a'), .item~new('b'))
address part 'all' with input using (.itemsLeft)
call lineout 'part.txt', 'one'
call lineout 'part.txt', 'two'
call lineout 'part.txt'
before = open()
do 20
  address part 'one' with input stream ('part.txt')
end
say open() - before
do 20
  call refused
end
say open() - before
exit
refused:
  signal on any
  address part 'one' with input stream ('part.txt') output stream ('no/such/directory/out.txt')
any:
  return
open:
  if \.file~new('/proc/self/fd')~isDirectory then return 0
  x = SysFileTree('/proc/self/fd/*', 'fd.', 'BO')
  return fd.0
::class reader inherit CommandHandler
::method command
  use arg command, caller
  line = caller~input~lineIn
  if command = 'one' then return 0
  .itemsLeft~empty
  x = gc('FORCE')
  do 1000
    x = copies('filler', 100)
  end
  say line caller~input~lineIn
  return 0
::class item
::method init
  expose text
  use arg text
::method makeString
  expose text
  return text
"#,
    )
    .expect("the program");
    let output = run_rexx(&["part.rex"], &dir, None);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "a b\n0\n0\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

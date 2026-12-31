//! Programs reaching the API service: each test runs `rexx` with a private `REXX_API_DIR` and
//! stops its daemon after. `rxapi` and `rxqueue` are the `correxxt-rxapi` binaries beside `rexx`,
//! which a workspace build makes.

#[path = "support/bounded.rs"]
mod bounded;
#[path = "support/oracle_runtime.rs"]
mod oracle_runtime;
#[path = "support/process_tree.rs"]
mod process_tree;
#[path = "support/system_name.rs"]
mod system_name;

use correxxt_inventory::errors::expand;
use correxxt_oracle::private_service::{PrivateService, Side};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const REXX: &str = env!("CARGO_BIN_EXE_rexx");

/// The directory holding `rexx`, `rxapi` and `rxqueue`.
fn bin_dir() -> PathBuf {
    let dir = Path::new(REXX).parent().expect("rexx has a directory");
    for name in ["rxapi", "rxqueue"] {
        assert!(
            dir.join(name).is_file(),
            "{name} is not beside rexx; build the workspace's binaries first"
        );
    }
    dir.to_path_buf()
}

/// A private service directory and a program directory, whose daemon is stopped on drop.
struct Service {
    root: PathBuf,
}

impl Service {
    fn new() -> Service {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "correxxt-rxapi-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("work")).expect("a scratch directory");
        Service { root }
    }

    fn api(&self) -> PathBuf {
        self.root.join("api")
    }

    fn command(&self, program: &str) -> Command {
        self.command_with(program, &[])
    }

    /// [`Service::command`] with `options` given to `bounded-run` before its duration.
    fn command_with(&self, program: &str, options: &[std::ffi::OsString]) -> Command {
        let file = self.root.join("work/program.rex");
        std::fs::write(&file, program).expect("the program is written");
        let path = std::env::join_paths(std::iter::once(bin_dir()).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )))
        .expect("a PATH");
        let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
        command
            .args(options)
            .args(["-k", "5", "30"])
            .arg(REXX)
            .arg(&file)
            .current_dir(self.root.join("work"))
            .env("REXX_API_DIR", self.api())
            .env("PATH", path)
            .env_remove("RXQUEUESESSION")
            .env_remove("RXQUEUE")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, program: &str) -> Output {
        bounded::ended_on_its_own(self.command(program).output().expect("rexx runs"), "rexx")
    }

    /// Writes `service.sh`, a script for the programs run here that prints the process id of their
    /// service, into the program directory.
    fn write_service_script(&self, script: &str) {
        std::fs::write(self.root.join("work/service.sh"), script).expect("the script is written");
    }

    /// Whether a daemon is listening in this service's directory.
    fn has_socket(&self) -> bool {
        std::fs::read_dir(self.api()).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".sock"))
        })
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = Command::new(bin_dir().join("rxapi"))
            .arg("--stop")
            .env("REXX_API_DIR", self.api())
            .output();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Whether the tests compare with the oracle.
fn gate_mode() -> bool {
    std::env::var("REXX_CORPUS_GATE").is_ok_and(|value| !value.is_empty() && value != "0")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Review Focus 1: a command's `rxqueue` reaches the program's session queue, with no daemon
/// running beforehand.
#[test]
fn a_piped_rxqueue_delivers_to_the_program() {
    let service = Service::new();
    assert!(!service.has_socket());
    let output = service.run(
        "'printf \"one\\ntwo\\n\" | rxqueue'\n\
         say queued()\n\
         pull a; pull b\n\
         say a b\n",
    );
    assert_eq!(stdout(&output), "2\nONE TWO\n", "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0));
}

/// Lines queued before the first command reach the command's `rxqueue` in order.
#[test]
fn queued_lines_move_to_the_service_before_a_command() {
    let service = Service::new();
    let output = service.run(
        "queue 'first'\n\
         'printf \"second\\n\" | rxqueue'\n\
         push 'zero'\n\
         do queued(); pull line; say line; end\n",
    );
    assert_eq!(
        stdout(&output),
        "ZERO\nFIRST\nSECOND\n",
        "{}",
        stderr(&output)
    );
}

/// Review Focus 2: `QUEUE` and `PULL` alone start no daemon.
#[test]
fn a_program_without_commands_starts_no_daemon() {
    let service = Service::new();
    let output = service.run(
        "queue 'a'; push 'b'\n\
         say queued()\n\
         pull x; say x\n\
         say .stdque~queued .stdque~pull\n",
    );
    assert_eq!(stdout(&output), "2\nB\n1 a\n", "{}", stderr(&output));
    assert!(!service.api().exists(), "nothing connected to a service");
}

/// A daemon the program's first command starts is no child of the program: `SysWait` finds no
/// child to wait for, rather than waiting on the daemon, and the daemon's parent is not `rexx`.
#[test]
fn a_started_daemon_is_no_child_of_the_program() {
    let service = Service::new();
    let output = service.run(
        "'true'\n\
         say SysWait()\n\
         'read -r _ _ _ parent _ < /proc/$(cat \"$REXX_API_DIR\"/rxapi.*.lock)/stat;' -\n\
         'test \"$parent\" != \"'SysQueryProcess('PID')'\"'\n\
         say rc\n",
    );
    assert_eq!(stdout(&output), "-1\n0\n", "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0));
}

/// `rxapi --stop` stops the service before it returns, also with `REXX_API_DETACH` in the
/// environment, which only a client's start of the service sets: the stop is not handed to a
/// detached process that reports success at once.
#[test]
fn a_stop_with_the_detach_variable_set_stops_before_it_returns() {
    let service = Service::new();
    let first = service.run("say rxqueue('create', 'STOPQ')\n");
    assert_eq!(stdout(&first), "STOPQ\n", "{}", stderr(&first));
    assert!(service.has_socket());
    let stopped = Command::new(bin_dir().join("rxapi"))
        .arg("--stop")
        .env("REXX_API_DIR", service.api())
        .env("REXX_API_DETACH", "1")
        .output()
        .expect("rxapi runs");
    assert!(stopped.status.success(), "{stopped:?}");
    assert!(!service.has_socket(), "the service still listens");
}

/// Review Focus 5: a daemon killed under a running program gives a clean error, not a hang or
/// a panic.
#[test]
fn a_killed_daemon_gives_a_clean_error() {
    let service = Service::new();
    let output = service.run(
        "say .RexxQueue~open('KILLED')\n\
         'kill -9 $(cat \"$REXX_API_DIR\"/rxapi.*.lock)'\n\
         say queued()\n\
         signal on syntax\n\
         queue 'x'\n\
         say 'not raised'\n\
         exit\n\
         syntax: say condition('o')~code condition('o')~message\n",
    );
    assert_eq!(
        stdout(&output),
        expand("0\n0\n48.1 ⟨48.1¦SYSTEM QUEUE (RXAPI_NORXAPI)⟩\n"),
        "{}",
        stderr(&output)
    );
    assert_eq!(output.status.code(), Some(0));
}

/// While a call's resolution waits for the service to say whether the name is a macro, the
/// other activities run: with the daemon stopped for two seconds, a started activity stamps the
/// time during the wait. The activity has returned from its first `SysSleep` before the daemon
/// stops, since that call's own resolution asks the service too.
// spec: native.threads.blocking
#[test]
fn other_activities_run_while_a_call_waits_for_the_service() {
    let service = Service::new();
    let output = service.run(
        "numeric digits 20\n\
         'true'\n\
         .local~go = .true; .local~stamps = .array~new\n\
         t = .beater~new~start('beat')\n\
         do until .stamps~items > 1\n\
         end\n\
         'kill -STOP $(cat \"$REXX_API_DIR\"/rxapi.*.lock)'\n\
         '(sleep 2; kill -CONT $(cat \"$REXX_API_DIR\"/rxapi.*.lock)) >/dev/null 2>&1 &'\n\
         t0 = time('F')\n\
         call tryExternal\n\
         t1 = time('F')\n\
         .local~go = .false\n\
         t~result\n\
         inside = 0\n\
         do s over .stamps\n\
           if s > t0 + 500000, s < t1 - 500000 then inside = inside + 1\n\
         end\n\
         say 'stalled' (t1 - t0 >= 1500000) 'ran' (inside > 0)\n\
         exit\n\
         tryExternal:\n\
           signal on syntax name notFound\n\
           call NoSuchRoutineAskedOfTheService\n\
         notFound:\n\
           return\n\
         ::class beater\n\
         ::method beat\n\
           do while .go\n\
             .stamps~append(time('F'))\n\
             call SysSleep 0.05\n\
           end\n",
    );
    assert_eq!(stdout(&output), "stalled 1 ran 1\n", "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0));
}

/// A function call whose resolution waits for the service, while another activity adds a
/// routine of that name to the program's package, finds the added routine on its next call:
/// the call site does not keep the answer it got before the routine was added. With the daemon
/// stopped for two seconds, main's `StaleProbe()` waits on its macro search and then resolves to
/// the external file `staleprobe.rex`; meanwhile a started activity adds `STALEPROBE` through
/// `Package~addRoutine`, which a package routine's place in the search puts ahead of the file.
// spec: native.threads.blocking
#[test]
fn a_call_resolved_while_a_routine_is_added_finds_it_next_time() {
    let service = Service::new();
    let output = service.run(
        "'true'\n\
         call lineout 'staleprobe.rex', \"return 'file'\"\n\
         call lineout 'staleprobe.rex'\n\
         .local~added = .routine~new('added', \"return 'added'\")\n\
         .local~stalling = 0\n\
         t = .adder~new~start('add', .context~package)\n\
         'kill -STOP $(cat \"$REXX_API_DIR\"/rxapi.*.lock)'\n\
         '(sleep 2; kill -CONT $(cat \"$REXX_API_DIR\"/rxapi.*.lock)) >/dev/null 2>&1 &'\n\
         .local~stalling = 1\n\
         do i = 1 to 2\n\
           say StaleProbe()\n\
         end\n\
         say t~result\n\
         ::class adder\n\
         ::method add\n\
           use arg package\n\
           do until .stalling = 1\n\
           end\n\
           call time 'R'\n\
           do until time('E') > 0.5\n\
           end\n\
           package~addRoutine('STALEPROBE', .added)\n\
           return 'added it'\n",
    );
    assert_eq!(
        stdout(&output),
        "file\nadded\nadded it\n",
        "{}",
        stderr(&output)
    );
    assert_eq!(output.status.code(), Some(0));
}

/// Runs `request` twice, the second time with the daemon stopped for two seconds, while a
/// started activity stamps the time, after `setup` has run. The first run leaves each call site
/// its resolution, so the second asks the service only what `request` itself asks, and the
/// activity has returned from its first `SysSleep`, whose resolution asks the service too,
/// before the daemon stops. Answers
/// whether the second run waited for the daemon and whether the activity ran meanwhile.
fn stall_with_a_beater(setup: &str, request: &str) -> String {
    let service = Service::new();
    let output = service.run(&format!(
        "numeric digits 20\n\
         'true'\n\
         {setup}\n\
         .local~go = .true; .local~stamps = .array~new\n\
         t = .beater~new~start('beat')\n\
         do until .stamps~items > 1\n\
         end\n\
         do i = 1 to 2\n\
           if i = 2 then do\n\
             'kill -STOP $(cat \"$REXX_API_DIR\"/rxapi.*.lock)'\n\
             '(sleep 2; kill -CONT $(cat \"$REXX_API_DIR\"/rxapi.*.lock)) >/dev/null 2>&1 &'\n\
             t0 = time('F')\n\
           end\n\
           {request}\n\
         end\n\
         t1 = time('F')\n\
         .local~go = .false\n\
         t~result\n\
         inside = 0\n\
         do s over .stamps\n\
           if s > t0 + 500000, s < t1 - 500000 then inside = inside + 1\n\
         end\n\
         say 'stalled' (t1 - t0 >= 1500000) 'ran' (inside > 0)\n\
         exit\n\
         ::class beater\n\
         ::method beat\n\
           do while .go\n\
             .stamps~append(time('F'))\n\
             call SysSleep 0.05\n\
           end\n",
    ));
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    stdout(&output)
}

/// Other activities run while a queue operation waits for the service.
// spec: native.threads.blocking
#[test]
fn other_activities_run_while_a_queue_operation_waits_for_the_service() {
    let answer = stall_with_a_beater("q = .RexxQueue~new(.RexxQueue~create)", "q~queue('line')");
    assert_eq!(answer, "stalled 1 ran 1\n");
}

/// Other activities run while a registration query waits for the service.
// spec: native.threads.blocking
#[test]
fn other_activities_run_while_a_registration_query_waits_for_the_service() {
    let answer = stall_with_a_beater("nop", "call RxFuncQuery 'NoSuchFunctionAskedOfTheService'");
    assert_eq!(answer, "stalled 1 ran 1\n");
}

/// Other activities run while a macrospace routine waits for the service.
// spec: native.threads.blocking
#[test]
fn other_activities_run_while_a_macrospace_routine_waits_for_the_service() {
    let answer = stall_with_a_beater("nop", "call SysQueryRexxMacro 'NOSUCHMACRO'");
    assert_eq!(answer, "stalled 1 ran 1\n");
}

/// Other activities run while a macro's call waits for the service to hand over its image.
// spec: native.threads.blocking
#[test]
fn other_activities_run_while_a_macro_call_waits_for_its_image() {
    let answer = stall_with_a_beater(
        "call lineout 'macro.rex', 'return 1'; call lineout 'macro.rex'\n\
         call SysAddRexxMacro 'STALLMACRO', 'macro.rex'",
        "call StallMacro",
    );
    assert_eq!(answer, "stalled 1 ran 1\n");
}

/// Two activities load the macro `HELDPKG`, added with `order`, by `load` while the daemon is
/// stopped for two seconds, so that each waits for the macrospace before either installs the
/// package. Asserts that the package's prologue runs once and that both loads answer the same
/// package, and that the oracle prints the same in gate mode.
fn assert_a_macro_loaded_twice_at_once_is_installed_once(order: &str, load: &str) {
    let program = format!(
        "'true'\n\
         call lineout 'heldpkg.txt', '.local~prologues = .local~prologues + 1'\n\
         call lineout 'heldpkg.txt'\n\
         call SysAddRexxMacro 'HELDPKG', 'heldpkg.txt', '{order}'\n\
         call SysFileDelete 'heldpkg.txt'\n\
         .local~prologues = 0\n\
         'kill -STOP $(sh ./service.sh)'\n\
         say 'stopped' (rc = 0)\n\
         '(sleep 2; kill -CONT $(sh ./service.sh)) >/dev/null 2>&1 &'\n\
         t = .loader~new~start('load')\n\
         p = .loader~new~load\n\
         say 'prologues' .local~prologues 'same' (p == t~result)\n\
         exit\n\
         ::class loader\n\
         ::method load\n\
           return {load}\n",
    );
    let expected = "stopped 1\nprologues 1 same 1\n";
    let service = Service::new();
    service.write_service_script("cat \"$REXX_API_DIR\"/rxapi.*.lock\n");
    let output = service.run(&program);
    assert_eq!(stdout(&output), expected, "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    if !gate_mode() {
        return;
    }
    let root = Path::new(env!("REXX_ORACLE_ROOT"));
    let runtime =
        PrivateService::new(Side::Oracle, None).expect("a runtime directory for the oracle");
    service.write_service_script(
        "for p in /proc/[0-9]*; do\n\
           [ \"$(cat \"$p/comm\" 2>/dev/null)\" = rxapi ] || continue\n\
           tr '\\0' '\\n' < \"$p/environ\" 2>/dev/null \\\n\
             | grep -qxF \"XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR\" && echo \"${p#/proc/}\"\n\
         done\n",
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_bounded-run"));
    command
        .args(["-k", "5", "30"])
        .arg(root.join("bin/rexx"))
        .arg(service.root.join("work/program.rex"))
        .current_dir(service.root.join("work"))
        .env("LD_LIBRARY_PATH", root.join("lib"))
        .stdin(Stdio::null());
    runtime.configure(&mut command);
    let output = command.output().expect("the oracle runs");
    let output = bounded::ended_on_its_own(output, "the oracle");
    assert_eq!(stdout(&output), expected, "the oracle: {}", stderr(&output));
}

/// A macro of the order `B` that two activities load by `new` of `Package` while both wait for
/// the macrospace is installed once: the load that installs second answers the first's package.
// spec: env.search.required, native.threads.blocking
#[test]
fn a_macro_loaded_by_two_activities_at_once_runs_its_prologue_once() {
    assert_a_macro_loaded_twice_at_once_is_installed_once("B", ".Package~new('HELDPKG')");
}

/// As above for a macro of the order `A`, which is looked for once no file is found, required by
/// a `::REQUIRES` of a package each activity makes from source.
// spec: env.search.required, native.threads.blocking
#[test]
fn a_macro_required_by_two_activities_at_once_runs_its_prologue_once() {
    assert_a_macro_loaded_twice_at_once_is_installed_once(
        "A",
        ".Package~new('requirer', .array~of('::requires \"HELDPKG\"'))~importedPackages[1]",
    );
}

/// The first example of `conc.halt.uninit.runs` with the service connected, so that each of
/// main's `SysSleep` calls asks it whether the name is a macro. An activity's `GC('FORCE')` runs an
/// `UNINIT` that waits for main to set a flag. Main's quick request does not leave it below the
/// `UNINIT`, which would hold it back until the method ended.
// spec: conc.halt.uninit.runs, native.threads.blocking
#[test]
fn a_quick_service_request_does_not_bury_its_activity_below_an_uninit() {
    let service = Service::new();
    let output = service.run(
        "q = rxqueue('create'); call rxqueue 'delete', q\n\
         .environment~log = .array~new\n\
         .environment~go = .false\n\
         .environment~started = 0\n\
         x = .blocker~new\n\
         drop x\n\
         m = .worker~new~start('forcer')\n\
         do 600 until .environment~started > 0\n\
           call syssleep 0.01\n\
         end\n\
         .environment~log~append('main goes on')\n\
         .environment~go = .true\n\
         say m~result\n\
         say .environment~log~makeString('l', '|')\n\
         ::class worker\n\
         ::method forcer unguarded\n\
           do 600 until .environment~started > 0\n\
             call gc 'force'\n\
           end\n\
           .environment~log~append('GC returns')\n\
           return 'worker done'\n\
         ::class blocker\n\
         ::method uninit\n\
           .environment~log~append('uninit starts')\n\
           .environment~started += 1\n\
           do 300 until .environment~go\n\
             call syssleep 0.01\n\
           end\n\
           .environment~log~append('uninit ends')\n",
    );
    assert_eq!(
        stdout(&output),
        "worker done\nuninit starts|main goes on|uninit ends|GC returns\n",
        "{}",
        stderr(&output)
    );
    assert_eq!(output.status.code(), Some(0));
}

/// The second example of `instr.trace.delivery.others` with the service connected and stopped
/// for a moment as two activities start: the first macro search for `SysSleep`, made in a
/// delivery that holds the destination's guard, blocks for longer than a slice. The delivery gives
/// no other activity a turn (`conc.locks.trace.deviation.14`), so the other activity's delivery,
/// which waits for that guard, does not run on top of it.
// spec: instr.trace.delivery.others, conc.locks.trace.deviation.14, native.threads.blocking
#[test]
fn a_guarded_delivery_whose_service_request_blocks_runs_no_other_activity() {
    let service = Service::new();
    let output = service.run(
        "'true'\n\
         s = .sink~new\n\
         .traceoutput~destination(s)\n\
         'kill -STOP $(cat \"$REXX_API_DIR\"/rxapi.*.lock)'\n\
         '(sleep 0.3; kill -CONT $(cat \"$REXX_API_DIR\"/rxapi.*.lock)) >/dev/null 2>&1 &'\n\
         a = .w~new~start('go', 'A')\n\
         b = .w~new~start('go', 'B')\n\
         say a~result b~result\n\
         .traceoutput~destination(.output)\n\
         say 'A' s~count('A') 'B' s~count('B')\n\
         ::class w\n\
         ::method go\n\
           use arg n\n\
           trace r\n\
           x = n\n\
           y = n\n\
           trace off\n\
           return n\n\
         ::class sink\n\
         ::method init\n\
           expose lines\n\
           lines = .array~new\n\
         ::method lineout guarded\n\
           expose lines\n\
           call SysSleep 0.01\n\
           lines~append(arg(1)~traceLine)\n\
           return 0\n\
         ::method count unguarded\n\
           expose lines\n\
           use arg n\n\
           c = 0\n\
           do l over lines\n\
             if l~pos('\"'n'\"') > 0 then c += 1\n\
           end\n\
           return c\n",
    );
    assert_eq!(stdout(&output), "A B\nA 2 B 2\n", "{}", stderr(&output));
    assert_eq!(output.status.code(), Some(0));
}

/// Review Focus 3: a halt ends a wait on an empty external queue, at the program's root or
/// pinned inside a comparator, and the queue still works.
#[test]
fn a_halt_ends_a_queue_wait_and_leaves_the_queue_usable() {
    let program = "q = .RexxQueue~create('HALTQ')\n\
                   call rxqueue 'set', q\n\
                   '(sleep 1; kill -INT $PPID) &'\n\
                   signal on halt\n\
                   line = linein('QUEUE:')\n\
                   say 'not halted' line\n\
                   exit\n\
                   halt: say 'halted' condition('c')\n\
                   queue 'after'\n\
                   say queued() linein('QUEUE:')\n\
                   say .RexxQueue~delete(q)\n";
    for source in [
        program.to_owned(),
        format!(".nested~go\n{}", comparator("nested", program)),
    ] {
        let service = Service::new();
        let output = service.run(&source);
        assert_eq!(
            stdout(&output),
            "halted HALT\n1 after\n0\n",
            "{source}: {}",
            stderr(&output)
        );
        assert_eq!(output.status.code(), Some(0), "{source}");
    }
}

/// A class `name` whose `go` runs `body` in the comparator of a sort, so that a wait in it is a
/// pinned one, and answers what `body` leaves in the attribute `got`.
fn comparator(name: &str, body: &str) -> String {
    format!(
        "::class {name}\n::attribute got\n::method go class unguarded\n  sorts = self~new\n\
         \x20 .array~of(1, 2)~sortWith(sorts)\n  return sorts~got\n\
         ::method init\n  self~got = ''\n\
         ::method compare\n{body}\n  return -1\n"
    )
}

/// The waits for a line of a queue the service holds: of a named queue, and of the session
/// queue once a command has started. Each is `(setup, wait, the rxqueue argument that reaches
/// the queue)`.
const SERVICE_QUEUE_WAITS: [(&str, &str, &str); 2] = [
    (
        "call rxqueue 'create', 'WAITQ'",
        ".RexxQueue~new('WAITQ')~lineIn",
        "WAITQ",
    ),
    ("'true'", "linein('QUEUE:')", ""),
];

/// The class `nested` whose `go` answers what `wait` does, waited for pinned.
fn nested_wait(wait: &str) -> String {
    comparator("nested", &format!("  self~got = {wait}"))
}

/// A wait for a line of a queue the service holds, with no other activity alive, is not
/// refused as one nothing can end, as another process may add the line
/// (`r[conc.activities.waiting]`), and the line a later process adds ends it without a word.
#[test]
fn a_service_queue_wait_another_process_ends_is_not_refused() {
    for (setup, wait, queue) in SERVICE_QUEUE_WAITS {
        for (wait, class) in [(wait, String::new()), (".nested~go", nested_wait(wait))] {
            let service = Service::new();
            let output = service.run(&format!(
                "{setup}\n'(sleep 1; echo outside | rxqueue {queue}) >/dev/null 2>&1 &'\n\
                 x = {wait}\nsay 'got' x\n{class}"
            ));
            assert_eq!(
                (stdout(&output), stderr(&output), output.status.code()),
                ("got outside\n".to_owned(), String::new(), Some(0)),
                "{wait} {class}"
            );
        }
    }
}

/// A pinned wait for a line of a queue the service holds lets the activity whose frames lie
/// beneath it go on, which adds the line. The oracle prints the same.
// spec: conc.activities.waiting
#[test]
fn a_pinned_service_queue_wait_gets_the_line_of_an_activity_beneath_it() {
    for (setup, wait, queue) in SERVICE_QUEUE_WAITS {
        let name = if queue.is_empty() { "SESSION" } else { queue };
        let nested = nested_wait(wait);
        let feeding = comparator(
            "feeding",
            &format!("  call SysSleep 1; .RexxQueue~new('{name}')~queue('fed')"),
        );
        let service = Service::new();
        let output = service.run(&format!(
            "{setup}\nt = .feeder~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\n\
             x = .nested~go\nsay 'main got' x\nsay t~result\n\
             ::class feeder\n::method go\n  .feeding~go\n  return 'ended'\n{nested}{feeding}"
        ));
        assert_eq!(
            (stdout(&output), stderr(&output), output.status.code()),
            (
                "main waits\nmain got fed\nended\n".to_owned(),
                String::new(),
                Some(0)
            ),
            "{wait}"
        );
    }
}

/// A pinned wait for a line of a queue the service holds that only an activity suspended
/// beneath it would add goes on, as another process may add the line (Deviation 14); once it
/// has waited five seconds with nothing else left to run, stderr says so, naming the activity
/// it keeps from running. The line another process adds later ends it, and the activity
/// beneath goes on. The activity lies beneath the wait as 300 others, more than get a thread,
/// wait nested before it. The oracle prints `main got fed` at once, as its activities run on
/// threads of their own.
// spec: conc.locks.deviation.14
#[test]
fn a_pinned_service_queue_wait_only_a_buried_activity_would_end_is_reported_and_goes_on() {
    for (setup, wait, queue) in SERVICE_QUEUE_WAITS {
        let name = if queue.is_empty() { "SESSION" } else { queue };
        let nested = nested_wait(wait);
        let feeding = comparator(
            "feeding",
            &format!("  call SysSleep 1; .RexxQueue~new('{name}')~queue('fed')"),
        );
        let holding = comparator("holding", "  self~got = .gate~result");
        let service = Service::new();
        let output = service.run(&format!(
            "{setup}\n'(sleep 7; echo outside | rxqueue {queue}) >/dev/null 2>&1 &'\n\
             .environment~waiting = 0\n.environment~gate = .message~new('gate', 'length')\n\
             do 300; .holder~new~start('go'); end\n\
             do until .waiting = 300; call SysSleep 0.05; end\n\
             t = .feeder~new~start('go')\ncall SysSleep 0.3\nsay 'main waits'\nx = .nested~go\n\
             say 'main got' x\nsay t~result\n.gate~send\n\
             ::class holder\n::method go\n  .environment~waiting = .waiting + 1\n\
             \x20 .holding~go\n\
             ::class feeder\n::method go\n  .feeding~go\n  return 'fed'\n{nested}{feeding}{holding}"
        ));
        assert_eq!(
            (stdout(&output), output.status.code()),
            ("main waits\nmain got outside\nfed\n".to_owned(), Some(0)),
            "{wait}: {}",
            stderr(&output)
        );
        // The seconds the line names are at least the five after which it is written, and
        // fewer than the outside process's delay, so a loaded machine that writes it late
        // still passes.
        let stderr = stderr(&output);
        let waited = stderr
            .strip_prefix("correxxt: a pinned wait has waited ")
            .and_then(|rest| {
                rest.strip_suffix(
                    " s for a queue's line while activity 301, which it keeps from running, makes \
                     no progress\n",
                )
            })
            .and_then(|seconds| seconds.parse::<u64>().ok());
        assert!(
            waited.is_some_and(|seconds| (5..7).contains(&seconds)),
            "{wait}: {stderr}"
        );
    }
}

/// A `lineIn` waiting on the session queue keeps waiting when a background command starts the
/// service during the wait and the queue moves there, and gets the line the command adds later.
#[test]
fn a_session_wait_survives_the_queue_moving_to_the_service() {
    for wait in ["linein('QUEUE:')", ".RexxQueue~new('SESSION')~lineIn"] {
        let service = Service::new();
        let output = service.run(&format!(
            "'(sleep 1; (sleep 2; echo late) | rxqueue) &'\n\
             t = time('e'); l = {wait}\n\
             say '['l']' (time('e') - t > 2.5)\n"
        ));
        assert_eq!(stdout(&output), "[late] 1\n", "{wait}: {}", stderr(&output));
        assert_eq!(output.status.code(), Some(0), "{wait}");
    }
}

/// A `lineIn` waiting on the session queue held in process, at its root or pinned inside a
/// comparator, gets the line a command adds that another activity starts during the wait: the
/// command's start moves the queue to the service, and the wait goes on there.
#[test]
fn a_session_wait_gets_a_line_a_command_started_during_it_adds() {
    let nested = nested_wait(".RexxQueue~new('SESSION')~lineIn");
    for wait in [
        "linein('QUEUE:')",
        ".RexxQueue~new('SESSION')~lineIn",
        ".nested~go",
    ] {
        let service = Service::new();
        let output = service.run(&format!(
            ".adder~new~start('go')\nl = {wait}\nsay '['l']'\n\
             ::class adder\n::method go\n  call SysSleep 0.5\n  'echo late | rxqueue'\n{nested}"
        ));
        assert_eq!(stdout(&output), "[late]\n", "{wait}: {}", stderr(&output));
        assert_eq!(output.status.code(), Some(0), "{wait}");
    }
}

/// The character builtins refuse `QUEUE:`, as the oracle does.
#[test]
fn character_builtins_refuse_the_queue() {
    let service = Service::new();
    for call in [
        "chars('QUEUE:')",
        "charin('queue:')",
        "charout('QUEUE:', 'x')",
    ] {
        let output = service.run(&format!(
            "signal on syntax\nsay {call}\nexit\n\
             syntax: say condition('o')~code condition('o')~message\n"
        ));
        let name = call[..call.find('(').expect("a call")].to_ascii_uppercase();
        assert_eq!(
            stdout(&output),
            expand(&format!("40.915 ⟨40.915¦{name}⟩\n")),
            "{call}: {}",
            stderr(&output)
        );
    }
}

/// Every process cargo runs reaches a service below the checkout's `target` directory, never the
/// user's: in-process programs and the `rexx` a test starts through `REXX_API_DIR`, the oracle's
/// daemon through `XDG_RUNTIME_DIR`. `.cargo/config.toml` names that directory relative to the
/// checkout, so it is the same when `CARGO_TARGET_DIR` puts the build elsewhere, and then does
/// not exist: the checkout is compared, not the directory. The socket path each names must fit
/// `sun_path`: a `REXX_API_DIR` that does not is refused, leaving every run with no service, and an
/// `XDG_RUNTIME_DIR` that does not is passed over for the temp directory, which is not the
/// checkout's own, so a checkout whose path is too long fails here, naming the cause.
#[test]
fn tests_reach_only_private_services() {
    let checkout = std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("the checkout exists");
    for name in ["REXX_API_DIR", "XDG_RUNTIME_DIR"] {
        let value = std::env::var_os(name).unwrap_or_default();
        let target = Path::new(&value).parent();
        let in_checkout = target.is_some_and(|target| {
            target.file_name().is_some_and(|last| last == "target")
                && target
                    .parent()
                    .and_then(|root| std::fs::canonicalize(root).ok())
                    .is_some_and(|root| root == checkout)
        });
        assert!(
            in_checkout,
            "{name} is {value:?}, not a directory in {}",
            checkout.join("target").display()
        );
        let dir = if name == "XDG_RUNTIME_DIR" {
            Path::new(&value).join("correxxt")
        } else {
            PathBuf::from(&value)
        };
        let socket = correxxt_rxapi::transport::unix::socket_path(
            &dir,
            correxxt_rxapi::message::wire::PROTOCOL_VERSION,
        );
        assert!(
            std::os::unix::net::SocketAddr::from_pathname(&socket).is_ok(),
            "{name} names {}, whose socket path {} is too long: use a shorter checkout path",
            dir.display(),
            socket.display()
        );
    }
}

/// Whether the daemon in `service` exits within five seconds.
#[expect(
    clippy::disallowed_methods,
    reason = "a real daemon's real exit, polled"
)]
fn daemon_exits(service: &Service) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        !service.has_socket()
    })
}

/// Resolution 4: a session queue goes with its last connection, lines and all. A program that
/// queued lines and ran a command leaves nothing for a later program given its handle, and the
/// daemon exits.
#[test]
fn a_session_queue_goes_with_its_program() {
    let service = Service::new();
    let first =
        service.run("queue 'leaked1'; queue 'leaked2'\n'echo $RXQUEUESESSION > handle.txt'\n");
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert!(
        daemon_exits(&service),
        "the program's queue kept the daemon up"
    );
    let handle = std::fs::read_to_string(service.root.join("work/handle.txt"))
        .expect("the command wrote the handle");
    let second = service
        .command("say queued()\n")
        .env("RXQUEUESESSION", handle.trim())
        .output()
        .map(|output| bounded::ended_on_its_own(output, "rexx"))
        .expect("rexx runs");
    assert_eq!(stdout(&second), "0\n", "{}", stderr(&second));
}

/// The kernel closing a killed program's connection is the only signal the service gets, and it
/// is enough: the queue goes and the daemon exits.
#[test]
fn a_killed_programs_session_queue_goes() {
    let service = Service::new();
    // The program is killed by SIGKILL and answers 137 as a run stopped at its bound does, so
    // `bounded-run`'s report says which it was.
    let report = bounded::Report::new();
    let output = service
        .command_with(
            "queue 'x'\n'true'\nqueue 'y'\n'kill -9 $PPID'\nsay 'survived'\n",
            &report.options(),
        )
        .output()
        .expect("rexx runs");
    let output = report.ended_on_its_own(output, "rexx");
    assert_eq!(output.status.code(), Some(137), "{}", stderr(&output));
    assert_eq!(stdout(&output), "", "{}", stderr(&output));
    assert!(
        daemon_exits(&service),
        "the killed program's queue kept the daemon up"
    );
}

/// Deviation 93: `rxqueue` with no program behind it and the session queue as its target refuses,
/// exit 9, whether the session queue is the default, named, or named by `RXQUEUE`, and with
/// `/CLEAR` too. It starts no daemon.
#[test]
fn an_orphan_rxqueue_refuses_the_session_queue() {
    let service = Service::new();
    let cases: &[(&[&str], Option<&str>)] = &[
        (&[], None),
        (&["session"], None),
        (&["/lifo"], None),
        (&["/clear"], None),
        (&[], Some("Session")),
    ];
    for (arguments, variable) in cases {
        let mut rxqueue = Command::new(bin_dir().join("rxqueue"));
        rxqueue
            .args(*arguments)
            .env("REXX_API_DIR", service.api())
            .env_remove("RXQUEUESESSION")
            .env_remove("RXQUEUE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(variable) = variable {
            rxqueue.env("RXQUEUE", variable);
        }
        let mut child = rxqueue.spawn().expect("rxqueue runs");
        // The refusal may come before the input is read, so a failed write is no error.
        let _ = std::io::Write::write_all(child.stdin.as_mut().expect("a pipe"), b"orphan\n");
        drop(child.stdin.take());
        let output = child.wait_with_output().expect("rxqueue ends");
        let case = format!("{arguments:?} RXQUEUE={variable:?}");
        assert_eq!(output.status.code(), Some(9), "{case}");
        assert_eq!(
            stdout(&output),
            "There is no session queue: name a queue, or run rxqueue from a Rexx program.\n",
            "{case}"
        );
        assert!(!service.has_socket(), "{case} started a daemon");
    }
}

/// Without a service, a command still runs when the session queue is empty, and its child gets
/// the handle the program has had since it started; with lines to hand over, the command raises 48.1 as any queue operation does.
#[test]
fn a_command_without_a_service() {
    let service = Service::new();
    std::fs::write(service.api(), "not a directory").expect("a file in the way");
    let empty = service.run("'echo [$RXQUEUESESSION]'\nsay rc\n");
    let out = stdout(&empty);
    let handle = out
        .strip_prefix("[0x")
        .and_then(|rest| rest.strip_suffix("]\n0\n"));
    assert!(
        handle.is_some_and(|digits| u64::from_str_radix(digits, 16).is_ok()),
        "{out:?} {}",
        stderr(&empty)
    );
    assert_eq!(empty.status.code(), Some(0));
    let held = service.run(
        "signal on syntax\nqueue 'line'\n'true'\nsay 'ran'\nexit\n\
         syntax: say condition('o')~code condition('o')~message\n",
    );
    assert_eq!(
        stdout(&held),
        expand("48.1 ⟨48.1¦SYSTEM QUEUE (RXAPI_NORXAPI)⟩\n"),
        "{}",
        stderr(&held)
    );
}

/// A `REXX_API_DIR` too long for a socket path is refused like one that is not private: the run
/// and the `rxqueue` it starts each get no API service and say why on standard error, and no
/// service is started anywhere else, in the directory or in the runtime directory's. The program
/// creates a named queue, which keeps a service it reached running for the check.
#[test]
fn a_service_directory_too_long_for_a_socket_is_refused() {
    let service = Service::new();
    let long = service.root.join("d".repeat(120));
    let runtime = service.root.join("runtime");
    std::fs::create_dir(&runtime).expect("a runtime directory");
    let output = service
        .command("'printf \"x\\n\" | rxqueue'\nsay queued()\ncall rxqueue 'create', 'I1829'\n")
        .env("REXX_API_DIR", &long)
        .env("XDG_RUNTIME_DIR", &runtime)
        .output()
        .map(|output| bounded::ended_on_its_own(output, "rexx"))
        .expect("rexx runs");
    let shared = runtime.join("correxxt");
    let made = shared.exists();
    let served = std::fs::read_dir(&shared).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".sock"))
    });
    // A service started there all the same is stopped before anything is asserted.
    let _ = Command::new(bin_dir().join("rxapi"))
        .arg("--stop")
        .env("REXX_API_DIR", runtime.join("correxxt"))
        .output();
    assert!(!served, "no service is started in the runtime directory");
    assert!(!made, "nothing is made in the runtime directory");
    assert_eq!(
        stdout(&output),
        "The rxapi queue service cannot be reached.\n0\n",
        "{}",
        stderr(&output)
    );
    let socket = correxxt_rxapi::transport::unix::socket_path(
        &std::fs::canonicalize(&service.root)
            .expect("the service root")
            .join("d".repeat(120)),
        correxxt_rxapi::message::wire::PROTOCOL_VERSION,
    );
    let refusal = format!(
        "correxxt: no API service: the service directory {} is too long: its socket path {} is \
         longer than this system allows\n",
        long.display(),
        socket.display()
    );
    assert_eq!(stderr(&output), refusal.repeat(2));
    assert!(!long.exists(), "the refused directory is not made");
}

/// The child half of the test below: one oracle run, in this process's private runtime.
#[test]
#[ignore = "the child half of a test, run by the_oracles_daemon_stops_with_its_test_process"]
fn child_runs_the_oracle() {
    run_the_oracle_once();
}

/// The child half of `the_oracles_daemon_stops_when_its_test_process_tree_is_killed`: one oracle
/// run, then a line on stdout, then a wait for the kill.
#[test]
#[ignore = "the child half of a test, run by \
            the_oracles_daemon_stops_when_its_test_process_tree_is_killed"]
#[expect(
    clippy::disallowed_methods,
    reason = "a wait to be killed, not a clock"
)]
fn child_runs_the_oracle_and_waits() {
    run_the_oracle_once();
    println!("ran");
    std::thread::sleep(std::time::Duration::from_secs(60));
}

/// One oracle run of `say 1` in this process's private runtime.
fn run_the_oracle_once() {
    let root = Path::new(env!("REXX_ORACLE_ROOT"));
    let dir = oracle_runtime::dir();
    let program = dir.join("one.rex");
    std::fs::write(&program, "say 1\n").expect("the program is written");
    let output = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "20"])
        .arg(root.join("bin/rexx"))
        .arg(&program)
        .env("LD_LIBRARY_PATH", root.join("lib"))
        .env("XDG_RUNTIME_DIR", dir)
        .stdin(Stdio::null())
        .output()
        .expect("the oracle runs");
    let output = bounded::ended_on_its_own(output, "the oracle");
    assert_eq!(stdout(&output), "1\n", "{}", stderr(&output));
}

/// Whether an `rxapi` runs with `XDG_RUNTIME_DIR` set to `dir`.
fn oracle_daemon_in(dir: &Path) -> bool {
    let wanted = format!("XDG_RUNTIME_DIR={}", dir.display()).into_bytes();
    std::fs::read_dir("/proc").is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            std::fs::read(path.join("comm")).is_ok_and(|comm| comm == b"rxapi\n")
                && std::fs::read(path.join("environ"))
                    .is_ok_and(|environ| environ.split(|byte| *byte == 0).any(|var| var == wanted))
        })
    })
}

/// Every oracle run starts or reaches an oracle `rxapi`, which never exits on its own: a test
/// process's oracle runs get a runtime directory of its own, and its daemon stops once the
/// process has ended.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a real daemon's real exit, polled"
)]
fn the_oracles_daemon_stops_with_its_test_process() {
    let child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "child_runs_the_oracle",
            "--ignored",
            "--nocapture",
        ])
        // The child is a test process of its own, not of the run it is in.
        .env_remove("NEXTEST_RUN_ID")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the child runs");
    let dir = std::env::temp_dir().join(format!("orc-{}", child.id()));
    let status = child.wait_with_output().expect("the child ends").status;
    assert!(status.success(), "the child's oracle run failed");
    let stopped = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        !oracle_daemon_in(&dir) && !dir.exists()
    });
    assert!(
        stopped,
        "an oracle rxapi in {} outlived its test process",
        dir.display()
    );
}

/// A run can be stopped by killing its processes and their descendants (a tool's stop button, a
/// timeout): the test process's daemon then still stops, since it and its watcher are no
/// descendants of the test process.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a real daemon's real exit, polled"
)]
fn the_oracles_daemon_stops_when_its_test_process_tree_is_killed() {
    use std::io::BufRead;
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "child_runs_the_oracle_and_waits",
            "--ignored",
            "--nocapture",
        ])
        // The child is a test process of its own, not of the run it is in.
        .env_remove("NEXTEST_RUN_ID")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the child runs");
    let dir = std::env::temp_dir().join(format!("orc-{}", child.id()));
    // The harness writes lines of its own around the child's.
    let ran = std::io::BufReader::new(child.stdout.take().expect("the child's stdout"))
        .lines()
        .any(|line| line.is_ok_and(|line| line == "ran"));
    if !ran {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(ran, "the child's oracle run failed");
    assert!(
        oracle_daemon_in(&dir),
        "the child's oracle run started no daemon"
    );
    let mut tree = process_tree::descendants(child.id());
    tree.push(child.id());
    let killed = Command::new("kill")
        .arg("-KILL")
        .args(tree.iter().map(u32::to_string))
        .status()
        .expect("kill runs");
    assert!(killed.success(), "killing {tree:?} failed");
    child.wait().expect("the child ends");
    let stopped = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        !oracle_daemon_in(&dir) && !dir.exists()
    });
    if !stopped {
        // Not left behind for the next run.
        let _ = Command::new("sh")
            .arg("-c")
            .arg(
                "for p in /proc/[0-9]*; do \
                   [ \"$(cat \"$p/comm\" 2>/dev/null)\" = rxapi ] || continue; \
                   tr '\\0' '\\n' < \"$p/environ\" 2>/dev/null \
                     | grep -qxF \"XDG_RUNTIME_DIR=$0\" && kill \"${p#/proc/}\"; \
                 done; rm -rf \"$0\"",
            )
            .arg(&dir)
            .status();
    }
    assert!(
        stopped,
        "an oracle rxapi in {} outlived its killed test process tree",
        dir.display()
    );
}

/// Review Focus 4: a registration is global, so one that a failed RXFUNCADD left behind would
/// be found by every later program. The call leaves none (ooRexx SF #2134).
#[test]
fn a_failed_registration_does_not_outlive_its_program() {
    let service = Service::new();
    let first = service.run("say rxfuncadd('NOFN', 'nosuchlib') rxfuncquery('NOFN')\n");
    assert_eq!(stdout(&first), "1 1\n", "{}", stderr(&first));
    let second = service.run("say rxfuncquery('NOFN') rxfuncquery('OTHERFN')\n");
    assert_eq!(stdout(&second), "1 1\n", "{}", stderr(&second));
}

/// A macro one program adds is found by the next, before or after external files as ordered.
#[test]
fn macros_reach_later_programs() {
    let service = Service::new();
    std::fs::write(
        service.root.join("work/mm.rex"),
        "parse source s; say 'mac' s; return arg(1)*2\n",
    )
    .expect("the macro source is written");
    let first = service.run(
        "say SysAddRexxMacro('PMAC', 'mm.rex') SysQueryRexxMacro('PMAC')\n\
         say pmac(21)\n\
         say SysReorderRexxMacro('PMAC', 'A') SysQueryRexxMacro('pmac')\n\
         say SysSaveRexxMacroSpace('saved.mac')\n\
         say SysDropRexxMacro('PMAC') '['SysQueryRexxMacro('PMAC')']' SysDropRexxMacro('PMAC')\n\
         say SysLoadRexxMacroSpace('saved.mac') SysQueryRexxMacro('PMAC')\n\
         say SysAddRexxMacro('NOPE', 'nofile.rex')\n",
    );
    assert_eq!(
        system_name::as_recorded(&stdout(&first)),
        "0 B\nmac LINUX FUNCTION PMAC\n42\n0 A\n0\n0 [] 2\n0 A\n7\n",
        "{}",
        stderr(&first)
    );
    let second = service.run(
        "say SysQueryRexxMacro('PMAC') pmac(5)\n\
         say SysClearRexxMacroSpace() '['SysQueryRexxMacro('PMAC')']'\n",
    );
    assert_eq!(
        system_name::as_recorded(&stdout(&second)),
        "mac LINUX FUNCTION PMAC\nA 10\n0 []\n",
        "{}",
        stderr(&second)
    );
}

/// `RXQUEUE` creates, selects, opens and deletes named queues. A selected name reads back in
/// upper case.
#[test]
fn rxqueue_selects_and_manages_named_queues() {
    let service = Service::new();
    let output = service.run(
        "say rxqueue('get')\n\
         n = rxqueue('create')\n\
         say rxqueue('exists', n) rxqueue('set', n)\n\
         queue 'x'; say queued() (rxqueue('get') == translate(n))\n\
         say (rxqueue('set', 'SESSION') == translate(n)) rxqueue('get') queued()\n\
         say rxqueue('delete', n) rxqueue('exists', n)\n\
         say rxqueue('create', 'pq1') rxqueue('open', 'pq1') rxqueue('delete', 'pq1')\n\
         say rxqueue('Open', 'pq1') rxqueue('d', 'pq1')\n\
         say rxqueue('delete', 'session') rxqueue('exists', 'session')\n",
    );
    assert_eq!(
        stdout(&output),
        "SESSION\n1 SESSION\n1 1\n1 SESSION 0\n0 0\npq1 0 0\n0 0\n5 1\n",
        "{}",
        stderr(&output)
    );
}

/// A `REGISTERED` routine whose entry point fails to resolve leaves no registration, so a
/// later program does not find the name (ooRexx SF #2134).
#[test]
fn a_registered_routine_that_fails_leaves_no_registration() {
    let service = Service::new();
    let first = service.run("say 'main ran'\n::routine foo6 external \"REGISTERED nosuchlib\"\n");
    assert_eq!(stdout(&first), "");
    assert!(
        stderr(&first).contains(&expand("Error 90.999:  ⟨90.999¦FOO6⟩")),
        "{}",
        stderr(&first)
    );
    assert_eq!(first.status.code(), Some(166));
    let second = service.run("say rxfuncquery('FOO6')\n");
    assert_eq!(stdout(&second), "1\n", "{}", stderr(&second));
}

/// The spec's fixture libraries (`spec/fixture/specfixture.cpp`), built by
/// `scripts/build-spec-fixture.sh` where the spec tests build them; the script leaves an
/// up-to-date build alone.
fn spec_fixture() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("spec-fixture");
    let output = Command::new(root.join("scripts/build-spec-fixture.sh"))
        .arg("--out")
        .arg(&out)
        .output()
        .expect("running build-spec-fixture.sh");
    assert!(
        output.status.success(),
        "build-spec-fixture.sh failed:\n{}{}",
        stdout(&output),
        stderr(&output)
    );
    out
}

/// spec: dir.routine.registered.entry
///
/// A `REGISTERED` routine whose library's package loader raises raises that condition and
/// leaves no registration, so neither the same program nor a later one finds the name.
#[test]
fn a_registered_routine_whose_loader_raises_leaves_no_registration() {
    let service = Service::new();
    let fixture = spec_fixture();
    let run = |program: &str| {
        service
            .command(program)
            .env("LD_LIBRARY_PATH", &fixture)
            .output()
            .map(|output| bounded::ended_on_its_own(output, "rexx"))
            .expect("rexx runs")
    };
    let first = run("signal on syntax name e\n\
         p = .package~new('n1zqrl', -\n  \
         .array~of('::routine n1zqrl external \"REGISTERED specraising FxClassicJoin\"'))\n\
         say 'installed'\n\
         e: say condition('o')~code rxfuncquery('n1zqrl')\n");
    assert_eq!(stdout(&first), "93.900 1\n", "{}", stderr(&first));
    let second = run("say rxfuncquery('N1ZQRL')\n");
    assert_eq!(stdout(&second), "1\n", "{}", stderr(&second));
}

/// spec: native.calls.condition-object.frames
///
/// The `TRACEBACK` a native call kept belongs to the condition it raised. Where a `START`ed
/// send fails with such a condition, the send's own untrapped report keeps the kept
/// `TRACEBACK` (`r[class.message.start.report]`), and where the message's notifier then
/// fails too, the report of the notifier's failure that follows shows the notifier's own
/// levels, not the kept ones. corpus/oracle-crashes.txt entry 75 records the oracle's run of
/// a program like it.
#[test]
fn a_failing_notifier_is_reported_without_the_replaced_conditions_traceback() {
    let service = Service::new();
    let fixture = spec_fixture();
    let run = |boom: &str| {
        service
            .command(&format!(
                "d = .directory~new; d~condition = 'SYNTAX'; d~code = 40.900\n\
                 d~additional = .array~of('x')\n\
                 d~traceback = .list~of('    99 *-* kept line'); d~stackframes = .list~new\n\
                 m = .message~new(.o~new, 'a', 'I', d)\n\
                 m~notify(.message~new(.n~new, 'boom'))\n\
                 m~start\n\
                 call syssleep 0.5\n\
                 say 'main end'\n\
                 ::requires 'specfixture' LIBRARY\n\
                 ::class o\n\
                 ::method a\n  use arg d\n  call fxthrowobject d\n\
                 ::class n\n\
                 ::method boom\n  {boom}\n",
            ))
            .env("LD_LIBRARY_PATH", &fixture)
            .output()
            .map(|output| bounded::ended_on_its_own(output, "rexx"))
            .expect("rexx runs")
    };
    let failing = run("x = 1/0");
    let err = stderr(&failing);
    assert_eq!(stdout(&failing), "main end\n", "{err}");
    // A report writes its traceback lines before its error lines, so the send's report ends
    // with its `Error 40.900` line and the notifier's report is all that follows it.
    let (send, rest) = err
        .split_once("Error 40.900:")
        .expect("the send is reported");
    let notifier = rest.split_once('\n').map_or("", |(_, after)| after);
    assert!(send.contains("    99 *-* kept line"), "{err}");
    assert!(notifier.contains("Error 42.3"), "{err}");
    assert!(notifier.contains("*-* x = 1/0"), "{err}");
    assert!(!notifier.contains("kept line"), "{err}");
    let succeeding = run("nop");
    let err = stderr(&succeeding);
    assert_eq!(stdout(&succeeding), "main end\n", "{err}");
    assert!(err.contains("Error 40.900"), "{err}");
    assert!(err.contains("    99 *-* kept line"), "{err}");
}

/// A waiting `lineIn` gives up its guard, as the oracle's `SetGuardOff` does, so another
/// activity's guarded `lineOut` on the same queue object delivers its line: run directly and
/// from inside a comparator, where the wait does not return to the scheduler.
#[test]
fn a_waiting_line_in_lets_a_line_out_through_its_guard() {
    let service = Service::new();
    for wait in ["say q~lineIn", ".environment~q = q; .nested~go"] {
        let nested = comparator("nested", "  say .q~lineIn");
        let output = service.run(&format!(
            "t = .t~new\nt~go\n::class t\n::method go\n  .RexxQueue~delete('WAITQ')\n  \
             q = .RexxQueue~new('WAITQ')\n  self~delayedWrite(q, 'written')\n  \
             say q~queued\n  {wait}\n  say q~delete\n\
             ::method delayedWrite unguarded\n  use strict arg q, line\n  reply\n  \
             call SysSleep 0.1\n  q~lineOut(line)\n{nested}"
        ));
        assert_eq!(
            stdout(&output),
            "0\nwritten\n0\n",
            "{wait}: {}",
            stderr(&output)
        );
        assert_eq!(output.status.code(), Some(0), "{wait}");
    }
}

/// The nextest setup script that gives the `method_bodies` tests one service directory per run.
fn method_bodies_setup_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/scripts/method-bodies-api.sh")
}

/// A scratch directory standing for the temporary directory the setup script makes its service
/// directories in, removed on drop.
struct ScriptTmp {
    root: PathBuf,
}

impl ScriptTmp {
    fn new() -> ScriptTmp {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mbs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("a scratch directory");
        ScriptTmp { root }
    }
}

impl Drop for ScriptTmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Polls `done` for up to ten seconds.
#[expect(
    clippy::disallowed_methods,
    reason = "a real daemon and a real watcher, polled"
)]
fn within_ten_seconds(mut done: impl FnMut() -> bool) -> bool {
    (0..200).any(|_| {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        false
    })
}

/// Runs the setup script with `tmp` as its temporary directory, as nextest runs it: its parent
/// stays until the run ends, here a `sleep` standing for nextest. Answers the parent, and the
/// service directory the script named in the file nextest reads.
fn run_setup_script(tmp: &ScriptTmp) -> (std::process::Child, PathBuf) {
    let env_file = tmp.root.join("nextest-env");
    let mut parent = Command::new("sh")
        .arg("-c")
        .arg("sh \"$0\" && exec sleep 600")
        .arg(method_bodies_setup_script())
        .env("TMPDIR", &tmp.root)
        .env("NEXTEST_ENV", &env_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the setup script runs");
    let mut dir = None;
    let named = within_ten_seconds(|| {
        dir = std::fs::read_to_string(&env_file).ok().and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("REXX_API_DIR="))
                .map(PathBuf::from)
        });
        dir.is_some()
    });
    if !named {
        let _ = parent.kill();
        let _ = parent.wait();
    }
    (parent, dir.expect("the setup script named no REXX_API_DIR"))
}

/// Starts this crate's daemon in `dir`, as the first test of a run does, and waits until it has
/// written its process to the directory's lock file and made its socket there. The socket is the
/// daemon's last change to the directory, so from then on the directory's modification time is
/// the caller's to set.
fn start_daemon_in(dir: &Path) -> std::process::Child {
    let mut daemon = Command::new(bin_dir().join("rxapi"))
        .env("REXX_API_DIR", dir)
        // A daemon that has served a client never exits on its own; this one serves none, so
        // its idle exit is put out of the test's reach.
        .env("REXX_API_IDLE_MS", "600000")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("rxapi runs");
    let pid = daemon.id().to_string();
    let listening = within_ten_seconds(|| {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        let (mut locked, mut bound) = (false, false);
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("rxapi.") {
                continue;
            }
            locked |= name.ends_with(".lock")
                && std::fs::read_to_string(entry.path()).is_ok_and(|text| text.trim() == pid);
            bound |= name.ends_with(".sock")
                && entry
                    .file_type()
                    .is_ok_and(|kind| std::os::unix::fs::FileTypeExt::is_socket(&kind));
        }
        locked && bound
    });
    if !listening {
        let _ = daemon.kill();
        let _ = daemon.wait();
    }
    assert!(
        listening,
        "the daemon never took the lock and made its socket in {}",
        dir.display()
    );
    daemon
}

/// Whether `daemon` exits within ten seconds; one that does not is killed, so that no run leaves
/// it behind.
fn daemon_stops(daemon: &mut std::process::Child) -> bool {
    let stopped = within_ten_seconds(|| daemon.try_wait().is_ok_and(|status| status.is_some()));
    if !stopped {
        let _ = daemon.kill();
        let _ = daemon.wait();
    }
    stopped
}

/// Nextest runs no teardown, so the setup script leaves a watcher that stops the run's daemon and
/// removes its directory once the nextest that ran the script has ended.
#[test]
fn the_method_bodies_daemon_stops_when_the_run_ends() {
    let tmp = ScriptTmp::new();
    let (mut parent, dir) = run_setup_script(&tmp);
    let mut daemon = start_daemon_in(&dir);
    parent.kill().expect("the run's stand-in is killed");
    parent.wait().expect("the run's stand-in ends");
    assert!(
        daemon_stops(&mut daemon),
        "the daemon in {} outlived its run",
        dir.display()
    );
    assert!(
        within_ten_seconds(|| !dir.exists()),
        "{} outlived its run",
        dir.display()
    );
}

/// A directory of an earlier run that its watcher did not get to (the watcher was killed) is
/// over two hours old by the time the script prunes it, and its daemon is stopped before it goes.
#[test]
fn the_setup_script_stops_the_daemon_of_a_directory_it_prunes() {
    let tmp = ScriptTmp::new();
    let old = tmp.root.join("rxa-mb.earlier");
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&old)
        .expect("the earlier run's directory");
    let mut daemon = start_daemon_in(&old);
    // Any time over two hours ago; the clock is not read.
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(24 * 60 * 60);
    std::fs::File::open(&old)
        .and_then(|handle| handle.set_modified(long_ago))
        .expect("the earlier run's directory is aged");
    let (mut parent, _) = run_setup_script(&tmp);
    let stopped = daemon_stops(&mut daemon);
    let pruned = within_ten_seconds(|| !old.exists());
    parent.kill().expect("the run's stand-in is killed");
    parent.wait().expect("the run's stand-in ends");
    assert!(stopped, "the pruned directory's daemon kept running");
    assert!(pruned, "{} was not pruned", old.display());
}

//! A seed of the simulation mode replays across processes and exercises clause boundaries.

use std::process::Command;

/// Sleeps, reads `TIME` and `DATE`, draws unseeded `RANDOM` in main and in
/// started activities that wait on each other.
const PROGRAM: &str = "call SysSleep 3\nsay random() time('L') date('S') time('E')\n\
     m = .w~new~start('DRAW', 0.5)\nn = .w~new~start('DRAW', 0.25)\n\
     say n~result m~result\nsay random() time('E')\n\
     ::class w\n::method draw\n  use arg pause\n  call SysSleep pause\n  \
     return random() time('L')\n";

fn run(dir: &std::path::Path, mode: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(dir.join("p.rex"))
        .env("REXX_SWITCH_MODE", mode)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("rexx runs")
}

#[test]
fn a_seed_gives_one_output_in_two_processes() {
    let dir = std::env::temp_dir().join(format!("rexx-sim-processes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("p.rex"), PROGRAM).expect("the program written");
    let first = run(&dir, "sim:1");
    let second = run(&dir, "sim:1");
    let other = run(&dir, "sim:2");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(first.stdout.split(|&b| b == b'\n').count(), 4);
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(first.stderr, second.stderr);
    assert!(
        String::from_utf8_lossy(&first.stderr).starts_with("rexx-sim: seed=1 policy=fifo "),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_ne!(first.stdout, other.stdout);
}

/// The timed program of the mode's first test (`sim/tests.rs`, `TIMED`) with
/// a native routine call, under a policy that preempts.
const TIMED_NATIVE: &str = "call time 'R'\ncall SysSleep 5\ne = time('E')\n\
     say 'slept' (e >= 5) (e < 6)\nalarm = .Alarm~new(1, .Message~new(.ringer, 'RING'))\n\
     call SysSleep 2\nsay 'rang' .ringer~rung\nsem = .EventSemaphore~new\n\
     say 'waited' sem~wait(1)\ne = time('E')\nsay 'elapsed' (e >= 8) (e < 9)\n\
     say 'root' RxCalcSqrt(16)\n\
     ::requires 'rxmath' LIBRARY\n\
     ::class ringer\n::attribute rung class\n::method init class\n  self~rung = 0\n\
     ::method ring class\n  self~rung = 1\n";

#[test]
fn a_seed_gives_one_trace_hash_in_two_processes() {
    let lib = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/lib")
        .canonicalize()
        .expect("checkout-local build/lib missing: run python3 scripts/test_preflight.py");
    let dir = std::env::temp_dir().join(format!("rexx-sim-hash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("p.rex"), TIMED_NATIVE).expect("the program written");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_rexx"))
            .arg(dir.join("p.rex"))
            .env("REXX_SWITCH_MODE", "sim:1,uniform:0.3")
            .env("LD_LIBRARY_PATH", &lib)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("rexx runs")
    };
    let first = run();
    let second = run();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&first.stderr).into_owned();
    assert!(first.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&first.stdout),
        "slept 1 1\nrang 1\nwaited 0\nelapsed 1 1\nroot 4\n"
    );
    assert!(stderr.contains(" trace="), "{stderr}");
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(first.stderr, second.stderr);
}

/// A trace whose header's hash does not match its decisions is refused
/// before the program runs, and the file as written replays.
#[test]
fn a_damaged_trace_is_refused_before_the_run() {
    let dir = std::env::temp_dir().join(format!("rexx-sim-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("p.rex"), PROGRAM).expect("the program written");
    let file = dir.join("t.txt");
    let recorded = run(&dir, &format!("sim:1,uniform:0.3,trace={}", file.display()));
    let written = std::fs::read_to_string(&file).expect("the trace written");
    let replayed = run(&dir, &format!("sim:replay={}", file.display()));
    let (header, rest) = written.split_once('\n').expect("a header");
    let (configuration, hash) = header.rsplit_once(" hash=").expect("a hash");
    std::fs::write(
        &file,
        format!("{configuration} hash=0123456789abcdef\n{rest}"),
    )
    .expect("the trace damaged");
    let damaged = run(&dir, &format!("sim:replay={}", file.display()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(recorded.status.success());
    assert!(replayed.status.success());
    assert_eq!(recorded.stdout, replayed.stdout);
    assert_eq!(damaged.status.code(), Some(2));
    assert_eq!(damaged.stdout, b"");
    assert_eq!(
        String::from_utf8_lossy(&damaged.stderr),
        format!(
            "rexx: REXX_SWITCH_MODE: `{}`: the decisions hash to {hash}, the header holds \
             0123456789abcdef\n",
            file.display()
        )
    );
}

/// A child `rexx` of a run in the simulation mode runs in it and writes no
/// `rexx-sim:` line: a program capturing the child's standard error with its
/// output, as ooTest's `issueCmd` does, reads the child's lines only. The
/// run's own line stays.
#[test]
fn a_child_writes_no_sim_line_into_output_its_parent_captures() {
    let dir = std::env::temp_dir().join(format!("rexx-sim-child-{}", std::process::id()));
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).expect("a directory");
    let link = bin.join("rexx");
    if !link.exists() {
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_rexx"), &link).expect("the link");
    }
    std::fs::write(
        dir.join("c.rex"),
        "say 'child' value('REXX_SWITCH_MODE',,'ENVIRONMENT')~left(4)\n",
    )
    .expect("the child written");
    std::fs::write(
        dir.join("p.rex"),
        "o = .array~new\n\
         address system 'rexx c.rex' with output append using (o) error append using (o)\n\
         say o~items\ndo line over o; say line; end\n",
    )
    .expect("the program written");
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").expect("a PATH"),
    )))
    .expect("a PATH");
    let ran = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(dir.join("p.rex"))
        .current_dir(&dir)
        .env("PATH", path)
        .env("REXX_SWITCH_MODE", "sim:5")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("rexx runs");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&ran.stderr).into_owned();
    assert!(ran.status.success(), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "1\nchild sim:\n");
    assert!(stderr.starts_with("rexx-sim: seed=5 "), "{stderr}");
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
}

/// Two unguarded activities increment the same object variable. Only the
/// right operand differs between the two versions.
const COUNTER: &str = "c = .counter~new
a = c~start('bump', 200)
b = c~start('bump', 200)
a~wait; b~wait
say c~n
::class counter
::method init
  expose n
  n = 0
::method n unguarded
  expose n
  return n
::method one unguarded
  return 1
::method bump unguarded
  expose n
  use arg count
  do count
    n = n + self~one
  end
";
const INCREMENTS: u32 = 400;

fn contended_modes() -> impl Iterator<Item = String> {
    (1..=8).map(|seed| format!("sim:{seed},uniform:0.3"))
}

fn run_counter(program: &str, mode: &str) -> u32 {
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .args(["-e", program])
        .env("REXX_SWITCH_MODE", mode)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("rexx runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{mode}: {stderr}");
    stdout
        .trim_end()
        .parse()
        .unwrap_or_else(|_| panic!("{mode}: expected a count, got {stdout:?}\n{stderr}"))
}

// spec: conc.activities.order
#[test]
fn a_clause_without_rexx_calls_or_waits_is_one_step() {
    let program = COUNTER.replace("self~one", "1");
    let extra = ["sim:3,pct:3,k=400", "sim:7,uniform:0.2", "sim:7,uniform:1"];
    for mode in contended_modes().chain(extra.map(str::to_owned)) {
        assert_eq!(run_counter(&program, &mode), INCREMENTS, "{mode}");
    }
}

// spec: conc.activities.order
#[test]
fn a_clause_that_calls_rexx_code_can_lose_an_update() {
    let mut witness = None;
    for mode in contended_modes() {
        let count = run_counter(COUNTER, &mode);
        assert!((1..=INCREMENTS).contains(&count), "{mode}: {count}");
        if count < INCREMENTS && witness.is_none() {
            witness = Some((mode, count));
        }
    }
    let (mode, count) =
        witness.expect("at least one of seeds 1–8 with uniform:0.3 loses an update");
    let dir = std::env::temp_dir().join(format!("rexx-sim-counter-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory for the decision trace");
    let trace = dir.join("counter.txt");
    let recorded = run_counter(COUNTER, &format!("{mode},trace={}", trace.display()));
    let replayed = run_counter(COUNTER, &format!("sim:replay={}", trace.display()));
    std::fs::remove_dir_all(&dir).expect("the decision trace removed");
    assert_eq!(recorded, count, "{mode}: recording changed the count");
    assert_eq!(replayed, count, "{mode}: replay changed the count");
}

/// An empty `REXX_SWITCH_MODE` is no switch mode, as an empty
/// `REXX_HEAP_LIMIT` or `REXX_HASH_SEED` is no setting: the program runs.
#[test]
fn an_empty_switch_mode_is_unset() {
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .args(["-e", "say 'ran'"])
        .env("REXX_SWITCH_MODE", "")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("rexx runs");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.stdout, b"ran\n");
    assert_eq!(output.status.code(), Some(0));
}

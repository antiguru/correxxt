//! How many copies of a large string a builtin, a method or `SAY` holds at
//! once, read from the peak resident set the run reports of itself
//! (`VmHWM` in `/proc/self/status`), against a run that only builds the
//! string. Each case holds its operand and its answer and nothing more; the
//! corpus runs this crate in-process, where no such peak can be read.

#[path = "support/bounded.rs"]
mod bounded;

use correxxt_cast::CastLossy;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// The length of the large string, in bytes. The allocator keeps up to 8 MiB
/// of the small blocks that a growing buffer leaves behind, whatever this
/// length is: that has to stay clear of an eighth of it, where a quarter of a
/// copy begins to count.
const LENGTH: u64 = 96_000_000;

/// The program that builds `x` of `fill`, runs `case`, and says its own peak
/// resident set in KiB as its last line.
fn program(fill: char, case: &str) -> String {
    format!(
        "x = copies('{fill}', {LENGTH})\n\
         {case}\n\
         say SysQueryProcess('PMEM')~word(2)\n"
    )
}

/// The peak resident set in KiB of a run of `case` over `x` of `fill`, with
/// its standard output a pipe that is read from `delay` after the start.
#[expect(
    clippy::disallowed_methods,
    reason = "the reader starts a while after the run"
)]
fn peak_kib(dir: &Path, fill: char, case: &str, delay: Duration) -> u64 {
    let file = dir.join("case.rex");
    std::fs::write(&file, program(fill, case)).expect("the program is writable");
    let child = Command::new(env!("CARGO_BIN_EXE_bounded-run"))
        .args(["-k", "5", "120"])
        .arg(env!("CARGO_BIN_EXE_rexx"))
        .arg(&file)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the run spawns");
    std::thread::sleep(delay);
    let output = child.wait_with_output().expect("the run ends");
    let output = bounded::ended_on_its_own(output, case);
    assert_eq!(
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ),
        (Some(0), "".into()),
        "{case}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().last().expect("the run says its peak");
    last.parse().unwrap_or_else(|_| panic!("{case}: {last:?}"))
}

/// The cases under `tests/large_string_copies/`: each `copies` case runs its
/// input over `x` of `fill`, and answers how many copies of `x` the run held
/// at its peak beyond `x` itself, to the nearest quarter. A case holds one
/// for an answer as long as `x` (and for `SAY`, the output buffer, and for
/// `compare`, its other operand), none for a short one, and the answer's own
/// length where that is a multiple of `x`'s. `REWRITE=1` re-records them.
#[test]
fn a_large_operand_is_read_where_it_is() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("large-string-copies");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let base = peak_kib(&dir, 'a', "nop", Duration::ZERO);
    let copy_kib = f64::cast_lossy(LENGTH) / 1024.0;
    let mut cases = 0;
    datadriven::walk("tests/large_string_copies", |file| {
        file.run(|case| {
            cases += 1;
            assert_eq!(case.directive, "copies");
            let fill: char = case.take_arg("fill").expect("a fill");
            let program = case.input.trim_end();
            let extra =
                f64::cast_lossy(peak_kib(&dir, fill, program, Duration::ZERO).saturating_sub(base))
                    / copy_kib;
            format!("{:.2}\n", (extra * 4.0).round() / 4.0)
        });
    });
    assert!(cases > 0, "no case ran");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
}

/// **A SAY that waits for room holds its line once**, as one that doesn't: the pipe is read only
/// a second after the start, so the write has long been left to a thread of the pool.
#[test]
fn a_large_say_that_waits_holds_one_copy() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("large-string-waits");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    let base = peak_kib(&dir, 'a', "nop", Duration::ZERO);
    let waited = peak_kib(&dir, 'a', "say x", Duration::from_secs(1));
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    let copies = f64::cast_lossy(waited.saturating_sub(base)) / (f64::cast_lossy(LENGTH) / 1024.0);
    assert!((0.75..1.25).contains(&copies), "{copies} copies");
}

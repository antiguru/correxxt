//! Run the CLI inside the interpreter that owns the process's native API.

use std::io::{IsTerminal, Write};

use super::{Command, Program, Run};
use crate::{Invocation, Outcome};

/// Runs the interpreter with the launcher-supplied arguments and the
/// process's standard streams.
pub fn run_cli(args: &[Vec<u8>]) -> i32 {
    crate::install_signal_handlers();
    let run = match super::read(args) {
        Command::Usage => {
            let _ = std::io::stderr().write_all(&super::with_line_ends(super::USAGE));
            return 255;
        }
        Command::Help => {
            let _ = std::io::stdout().write_all(&super::with_line_ends(super::HELP));
            let _ = std::io::stdout().flush();
            return 0;
        }
        Command::Version => {
            let mut banner = super::with_line_ends(&super::version_banner()).into_owned();
            banner.extend_from_slice(crate::version::LINE_END);
            let _ = std::io::stdout().write_all(&banner);
            let _ = std::io::stdout().flush();
            return 0;
        }
        Command::Run(run) => run,
    };

    let mut invocation = with_streams(crate::join_command_line(&run.arguments), run.unbuffered);

    // `REXX_HASH_SEED` fixes the seed of the keyed string hash. The
    // interpreter reads it, and passes over a value it cannot read, so that
    // value is refused here. An empty value leaves the seed unset.
    if let Some(value) = std::env::var_os(crate::HASH_SEED_ENV)
        && let Err(message) = crate::parse_hash_seed(value.as_encoded_bytes())
    {
        refuse(&format!("rexx: {message}"));
        return 2;
    }

    // `REXX_HEAP_LIMIT` bounds the heap (r[env.invocation.heap-limit]). An
    // embedded run passes over a value it cannot read, so that value is
    // refused here.
    if let Some(value) = std::env::var_os(crate::HEAP_LIMIT_ENV)
        && let Err(message) = crate::parse_heap_limit(value.as_encoded_bytes())
    {
        refuse(&format!("rexx: {message}"));
        return 2;
    }

    // `REXX_SWITCH_MODE` is the deterministic switch mode, for tests:
    // `every`, `at:K` for the program's K-th clause, or the simulation mode,
    // `sim`, `sim:SEED[,...]` or `sim:replay=FILE[,trace=FILE]`. Empty is
    // unset, as it is for `REXX_HEAP_LIMIT` and `REXX_HASH_SEED`.
    invocation = match std::env::var("REXX_SWITCH_MODE").as_deref() {
        Ok("") => invocation,
        Ok("every") => invocation.with_switch_mode(crate::SwitchMode::EveryOpportunity),
        Ok(mode) if mode == "sim" || mode.starts_with("sim:") => {
            match crate::SimConfig::parse(mode) {
                Ok(config) => {
                    if mode == "sim" {
                        eprintln!("rexx-sim: seed={}", config.seed);
                    }
                    invocation.with_switch_mode(crate::SwitchMode::Sim(config))
                }
                Err(error) => {
                    refuse(&format!("rexx: REXX_SWITCH_MODE: {error}"));
                    return 2;
                }
            }
        }
        Ok(mode) => match mode.strip_prefix("at:").map(str::parse) {
            Some(Ok(clause)) => invocation.with_switch_mode(crate::SwitchMode::AtClause(clause)),
            _ => {
                refuse(&format!(
                    "rexx: REXX_SWITCH_MODE is `every`, `at:K` or `sim[:SEED,...]`, not `{mode}`"
                ));
                return 2;
            }
        },
        Err(_) => invocation,
    };

    // `REXX_STEP` names a file that takes the program's stops and gives the commands to go on.
    #[cfg(feature = "ir-view")]
    if let Some(path) = std::env::var_os("REXX_STEP") {
        let opened =
            std::fs::File::create(&path).and_then(|stops| Ok((stops, std::fs::File::open(&path)?)));
        match opened {
            Ok((stops, commands)) => {
                invocation = invocation.with_stepper(crate::Stepper::new(
                    Box::new(stops),
                    Box::new(std::io::BufReader::new(commands)),
                ));
            }
            Err(error) => {
                eprintln!("rexx: REXX_STEP: {error}");
                return 2;
            }
        }
    }

    // The count of halting signals before the program, for its error report's write.
    let begun = crate::standard_streams::halts();
    let (outcome, status) = match start(run, invocation) {
        Ok(started) => started,
        Err(refused) => return report(refused),
    };

    let status = write_rest(&outcome, status, begun);
    if let Some(sim) = outcome
        .sim
        .filter(|_| std::env::var_os(crate::SIM_CHILD_ENV).is_none())
    {
        let trace = sim
            .trace_hash
            .map(|hash| format!(" trace={hash:016x}"))
            .unwrap_or_default();
        let hash = sim
            .hash_seed
            .map(|seed| format!(" hash={seed}"))
            .unwrap_or_default();
        let profile = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };
        eprintln!(
            "rexx-sim: seed={} policy={} steps={} contended={} switches={}{trace}{hash} profile={profile} \
             stack={}",
            sim.seed,
            sim.policy,
            sim.steps,
            sim.contended,
            sim.switches,
            crate::INTERPRETER_STACK_BYTES
        );
    }

    status
}

/// Writes what the run left to write, and answers the status of the process: `status`, unless a
/// signal broke the write off. `begun` is the count of halting signals when the program began.
fn write_rest(outcome: &Outcome, status: i32, begun: u32) -> i32 {
    crate::flush_c_streams();
    // A halting signal ends this write too, as it ends the program's own: a reader that reads
    // nothing would otherwise keep the process waiting after the program has ended. This thread
    // blocks the signals, and the threads that took them have ended.
    let written = crate::standard_streams::write_last_output(&outcome.stdout);
    // A signal that broke the write off ends the run as an untrapped HALT does, whatever the
    // program's own code and traps, since what it wrote is lost (`r[instr.say.halt]`). Standard
    // error may be the same full pipe, so its report is written only as far as it goes at once.
    if written.is_err_and(|error| error.kind() == std::io::ErrorKind::Interrupted) {
        crate::standard_streams::write_error_now(&outcome.stderr);
        let (report, halted) = super::positionless(crate::error::Raised::halt());
        crate::standard_streams::write_error_now(&report);
        halted
    } else {
        // A write to standard error, such as an error report that nobody reads, is broken off by
        // a halting signal that came since the program began, the one that halted it included:
        // the run then ends as an untrapped HALT does, with the HALT's report written as far as
        // it goes.
        let written = crate::standard_streams::write_last_error(begun, &outcome.stderr);
        if written.is_err_and(|error| error.kind() == std::io::ErrorKind::Interrupted) {
            let (report, halted) = super::positionless(crate::error::Raised::halt());
            crate::standard_streams::write_error_now(&report);
            halted
        } else {
            status
        }
    }
}

/// Ends the process that `SysFork` made of a program file's run, as [`run_cli`] ends its own.
fn end_forked(outcome: &Outcome) -> i32 {
    write_rest(
        outcome,
        status_of(outcome, outcome.exit_code),
        crate::standard_streams::halts(),
    ) & 0xff
}

/// [`end_forked`] for a program that the command line gives.
fn end_forked_text(outcome: &Outcome) -> i32 {
    write_rest(
        outcome,
        status_of(outcome, i32::from(super::short_code(outcome))),
        crate::standard_streams::halts(),
    ) & 0xff
}

/// `invocation` with the standard streams of the process.
fn with_streams(invocation: Invocation, unbuffered: bool) -> Invocation {
    invocation
        .with_input(crate::ProgramInput::Stdin)
        .with_standard_transient(transient_standard_streams())
        .with_sinks(crate::Sinks {
            stdout: Box::new(|bytes| {
                crate::flush_c_streams();
                crate::standard_streams::write_output_until_halted(bytes)
            }),
            stderr: Box::new(|bytes| {
                crate::flush_c_streams();
                crate::standard_streams::write_error_until_halted(bytes)
            }),
            stdout_terminal: std::io::stdout().is_terminal(),
            unbuffered: unbuffered || crate::unbuffered_requested(),
            own_descriptors: true,
        })
}

/// Runs the program of `run` and answers its outcome with the status of the command, of which a
/// Unix-like system keeps the low eight bits (`env.invocation.status`). `invocation` holds the program's argument and
/// its streams. `Err` is a report for standard error with the status, where no program ran
/// (`env.invocation.notfound`).
fn start(run: Run, invocation: Invocation) -> Result<(Outcome, i32), (Vec<u8>, i32)> {
    let name = match run.program {
        Program::Text(text) => {
            let outcome = crate::run_program_named(
                b"INSTORE",
                text,
                invocation
                    .without_syscargs()
                    .with_forked_end(end_forked_text),
            );
            let status = status_of(&outcome, i32::from(super::short_code(&outcome)));
            return Ok((outcome, status));
        }
        Program::File(name) => name,
    };
    // What an empty program that reads the options alone gets.
    let alone = run.options.as_ref().map(|_| {
        with_streams(Invocation::none(), run.unbuffered)
            .with_syscargs(run.arguments.clone(), run.first_index)
    });
    let mut invocation = invocation.with_syscargs(run.arguments, run.first_index);
    let options = run.options.map(|options| {
        let count = if options.every_program { -1 } else { 1 };
        (options.directive, count)
    });
    if let Some((directive, count)) = &options {
        invocation = invocation.with_default_options(directive.clone(), *count);
    }
    let alone = alone
        .zip(options)
        .map(|(alone, (directive, count))| alone.with_default_options(directive, count));
    // A program that can't be found or read is an error too, whose status `load` gives as 256 minus
    // its major number.
    let loaded =
        super::load(&name).map_err(|(text, status)| (text, super::error_status(256 - status)));
    let ran = loaded.and_then(|(path, text)| {
        let path = path.as_os_str().as_encoded_bytes();
        let outcome = crate::run_program_named(path, text, invocation.with_forked_end(end_forked));
        let status = status_of(&outcome, outcome.exit_code);
        // A text that does not parse and an image that cannot be restored are refused before the
        // interpreter starts, which itself makes calls. Nothing has read the options then.
        if outcome.stack.max_depth == 0 {
            Err((outcome.stderr, status))
        } else {
            Ok((outcome, status))
        }
    });
    match (ran, alone) {
        (Err(report), Some(alone)) => Ok(after_options(&name, alone, report)),
        (ran, _) => ran,
    }
}

/// Reads the options that `alone` holds for the program `name`, which cannot run, and answers the
/// outcome with the report on them alone where they are refused, and with `report`, the one on the
/// program, where they are not (`env.invocation.optstring`).
fn after_options(name: &[u8], alone: Invocation, report: (Vec<u8>, i32)) -> (Outcome, i32) {
    let mut outcome = crate::run_program_named(name, Vec::new(), alone);
    if outcome.exit_code != 0 {
        let status = status_of(&outcome, outcome.exit_code);
        return (outcome, status);
    }
    let (text, status) = report;
    outcome
        .stderr
        .extend_from_slice(&super::with_line_ends(&text));
    (outcome, status)
}

/// Writes a report the launcher makes itself and exits with its status.
fn report((text, status): (Vec<u8>, i32)) -> i32 {
    let _ = std::io::stderr().write_all(&super::with_line_ends(&text));
    status
}

/// Writes the line `message` to standard error, for a run the command refuses.
fn refuse(message: &str) {
    let _ = std::io::stderr().write_all(&super::with_line_ends(format!("{message}\n").as_bytes()));
}

/// The status of the command for a run that ended with `outcome` and the status `status`: that of
/// its error where an error ended it, and 0 for the one value that is not from -2147483647 to
/// 2147483647 (`env.invocation.status`).
pub(super) fn status_of(outcome: &Outcome, status: i32) -> i32 {
    // ooRexx on Windows ends `exit -2147483648` with 0, which Linux's eight bits can't show.
    let status = if status == i32::MIN { 0 } else { status };
    // A run that a refusal or a deadline ended after an error keeps that status.
    match outcome.error {
        Some(major) if outcome.status_from_error => super::error_status(major),
        _ => status,
    }
}

/// Whether standard input, output and error are each a terminal or a pipe, from
/// each descriptor's own status, which every Unix answers. A closed one is not.
#[cfg(unix)]
fn transient_standard_streams() -> [bool; 3] {
    use std::os::fd::{AsFd, BorrowedFd};
    let transient = |fd: BorrowedFd<'_>| {
        rustix::fs::fstat(fd).is_ok_and(|status| {
            matches!(
                rustix::fs::FileType::from_raw_mode(status.st_mode),
                rustix::fs::FileType::CharacterDevice
                    | rustix::fs::FileType::Fifo
                    | rustix::fs::FileType::Socket
            )
        })
    };
    [
        transient(std::io::stdin().as_fd()),
        transient(std::io::stdout().as_fd()),
        transient(std::io::stderr().as_fd()),
    ]
}

#[cfg(not(unix))]
fn transient_standard_streams() -> [bool; 3] {
    super::transient_standard_streams()
}

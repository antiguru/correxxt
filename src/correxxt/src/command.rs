//! Issuing a command clause: the handler the `ADDRESS` environment names, the
//! child it runs, and the return code that becomes `RC`, `.RS` and a
//! condition.

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::process::Stdio;
use std::rc::Rc;

use correxxt_parse::{Instruction, ProgramSource};

use correxxt_core::ObjRef;

use correxxt_api::load::CommandHandler;
use correxxt_api::redirect::Redirector;

use crate::error::{Failure, Raised};
use crate::redirect::IoContext;
use crate::run::Flow;
use crate::scheduler::{ExecOutcome, Scheduler};
use crate::security::{key, message};
use crate::{Code, Interp};

mod collector;
mod environments;

use collector::collect;
pub(crate) use environments::{COMMAND_ENDED, Environments, NATIVE_AT, NativeKind};

/// A return code's whole-number value under the default precision, or `None`
/// where it has none, which is what the `+++ "RC(n)"` line is gated on.
pub(crate) fn whole_value(text: &[u8]) -> Option<i32> {
    let number = correxxt_num::Number::parse(std::str::from_utf8(text).ok()?)?;
    i32::try_from(number.whole_value(9)?).ok()
}

/// The shell directory for every unix but AIX.
#[cfg(unix)]
const SHELL_DIRECTORY: &str = "/bin";

/// `MAX_COMMAND_ARGS`: the most arguments `ADDRESS PATH` splits a command
/// into, beyond which the split fails.
const MAX_COMMAND_ARGS: usize = 400;

/// `UNKNOWN_COMMAND`: what a shell answers for a command it could not find,
/// and the one non-zero code raising `FAILURE` rather than `ERROR`.
const UNKNOWN_COMMAND: i32 = 127;

/// `RXSUBCOM_NOTREG`: the return code for an environment no handler is
/// registered for.
const NOT_REGISTERED: i32 = 30;

/// What a command's return code did, and so what `.RS` answers.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum ReturnStatus {
    Normal,
    Error,
    Failure,
}

impl ReturnStatus {
    /// `.RS`'s own value -- measured 0 after `true`, 1 after `exit 3` and
    /// -1 after `exit 127`.
    pub(crate) fn code(self) -> i32 {
        match self {
            ReturnStatus::Normal => 0,
            ReturnStatus::Error => 1,
            ReturnStatus::Failure => -1,
        }
    }

    /// The condition name this status raises, or `None` where it raises
    /// none.
    pub(crate) fn condition(self) -> Option<&'static str> {
        match self {
            ReturnStatus::Normal => None,
            ReturnStatus::Error => Some("ERROR"),
            ReturnStatus::Failure => Some("FAILURE"),
        }
    }
}

/// What running one command left behind.
pub(crate) struct CommandOutcome {
    /// The return code's whole-number value, or `0` for one that is not a
    /// whole number: what the `+++ "RC(n)"` line is gated on and what a
    /// condition carries.
    pub(crate) rc: i32,
    pub(crate) status: ReturnStatus,
    /// The object a security manager or a registered handler supplied,
    /// which is assigned to `RC` verbatim and rendered by the trace line.
    /// `None` for a command a shell ran, whose code is
    /// [`CommandOutcome::rc`].
    pub(crate) supplied: Option<Supplied>,
    /// The condition a registered handler raised, which the command raises
    /// in place of the one its status would.
    pub(crate) condition: Option<Box<HandlerCondition>>,
    /// The command as the condition it raises names it, where that is not
    /// the command as written: one the interpreter ran itself without the
    /// blanks before its word (`r[env.commands.inprocess]`).
    pub(crate) shown: Option<Vec<u8>>,
    /// Whether the condition was raised before the command returned: by one
    /// of the interpreter's own environments, or by a native handler through
    /// its thread context. The `::OPTIONS` that makes a SYNTAX error of it
    /// then acts before the command is traced and before `RC` and `.RS` are
    /// set (`r[instr.trace.setting.commands.options]`). An environment
    /// nothing answers, a handler written in Rexx, a classic subcommand
    /// handler, a command exit and a security manager report the condition
    /// when the command returns, and it is raised after the trace lines.
    pub(crate) raised_before_return: bool,
}

/// A condition a registered handler raised through its thread context, as the
/// command path finds it.
pub(crate) struct HandlerCondition {
    pub(crate) name: Vec<u8>,
    pub(crate) description: Option<Vec<u8>>,
    /// A Rexx handler's description converted to `.nil`, carried as the
    /// object rather than its rendering when a trap takes the condition.
    pub(crate) description_is_nil: bool,
    pub(crate) additional: Option<ObjRef>,
    /// The condition's `RC`, and its `RESULT` where `result_entry` is set.
    pub(crate) result: Option<ObjRef>,
    /// The `RC` object of the condition object a handler raised the
    /// condition from, which is the condition's `RC` in place of `RESULT`.
    pub(crate) rc: Option<ObjRef>,
    /// The other entries of that condition object
    /// (`r[native.calls.condition-object.entries]`).
    pub(crate) entries: Option<ObjRef>,
    /// Whether the condition object carries `result` as a `RESULT` entry
    /// beside `RC`: a native handler's condition does, as the `result` it
    /// raised it with, and a handler written in Rexx does not: measured on
    /// ooRexx, its condition has `RC` alone for ERROR, FAILURE, NOTREADY,
    /// USER, LOSTDIGITS, NOMETHOD, NOSTRING and NOVALUE, and so does a native
    /// handler's condition that a Rexx handler forwards with
    /// `NativeCommandHandler~command` (`r[class.commandcontext.raise]`,
    /// `r[class.nativecommandhandler.command]`).
    pub(crate) result_entry: bool,
}

impl HandlerCondition {
    /// The objects it holds.
    fn roots(&self) -> Vec<ObjRef> {
        [self.additional, self.result, self.rc, self.entries]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// The `RC` a security manager set, as both halves are needed: the object
/// the variable is assigned, and the text the `+++ "RC(n)"` line renders.
pub(crate) struct Supplied {
    pub(crate) object: ObjRef,
    pub(crate) text: Vec<u8>,
}

impl CommandOutcome {
    /// `ioCommandHandler`'s mapping of a return code onto a condition: 127
    /// alone is a `FAILURE`, every other non-zero an `ERROR`.
    fn of(rc: i32) -> CommandOutcome {
        let status = match rc {
            0 => ReturnStatus::Normal,
            UNKNOWN_COMMAND => ReturnStatus::Failure,
            _ => ReturnStatus::Error,
        };
        CommandOutcome {
            shown: None,
            rc,
            status,
            supplied: None,
            condition: None,
            raised_before_return: true,
        }
    }
}

/// What an environment name resolves to.
#[derive(Clone)]
pub(crate) enum Handler {
    /// A shell, run as `<SHELL_DIRECTORY>/<name> -c <command>`.
    Shell(String),
    /// `PATH`: no shell, so the command string is split here.
    Path,
}

/// The handler registered for `environment`, or `None` for a name nothing
/// answers. `registerCommandHandlers` is the registered set; the lookup
/// upcases, and the name an activation stores keeps the spelling it was
/// written with.
fn handler_for(environment: &[u8]) -> Option<Handler> {
    let upper = environment.to_ascii_uppercase();
    match upper.as_slice() {
        // `ioCommandHandler` maps these onto `sh` by name rather than by
        // lowercasing what it was given.
        #[cfg(unix)]
        b"" | b"COMMAND" | b"SYSTEM" => Some(Handler::Shell("sh".to_string())),
        #[cfg(windows)]
        b"" | b"COMMAND" | b"SYSTEM" | b"CMD" => Some(Handler::Shell("cmd.exe".to_string())),
        #[cfg(unix)]
        b"SH" | b"KSH" | b"CSH" | b"BSH" | b"BASH" | b"TCSH" | b"ZSH" => Some(Handler::Shell(
            String::from_utf8_lossy(&upper).to_ascii_lowercase(),
        )),
        b"PATH" => Some(Handler::Path),
        _ => None,
    }
}

/// `ADDRESS PATH` has no shell, so it splits its own command string. Blanks
/// and tabs separate. A `"` opens a run that only a `"` **followed by
/// whitespace or the end** closes, so a quote inside a run does not end it.
/// `None` where the string holds more arguments than [`MAX_COMMAND_ARGS`].
fn scan_command(command: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut args: Vec<Vec<u8>> = Vec::new();
    let mut at = 0;
    while at < command.len() {
        while at < command.len() && matches!(command[at], b' ' | b'\t') {
            at += 1;
        }
        if at >= command.len() {
            break;
        }
        if args.len() == MAX_COMMAND_ARGS {
            return None;
        }
        let quoted = command[at] == b'"';
        if quoted {
            at += 1;
        }
        let start = at;
        let mut end = at;
        if quoted {
            while end < command.len()
                && !(end > start
                    && command[end - 1] == b'"'
                    && matches!(command[end], b' ' | b'\t'))
            {
                end += 1;
            }
        } else {
            while end < command.len() && !matches!(command[end], b' ' | b'\t') {
                end += 1;
            }
        }
        // The closing quote is dropped where the run has one; an
        // unterminated run keeps every byte it holds.
        let stop = if quoted && end > start && command[end - 1] == b'"' {
            end - 1
        } else {
            end
        };
        args.push(command[start..stop].to_vec());
        at = end + 1;
    }
    Some(args)
}

/// Whether `command` carries a redirection or sequencing character outside a
/// double-quoted run, which is what stops `handleCommandInternally` handling
/// it here. A backslash escapes the byte after it.
fn shell_metacharacter(command: &[u8]) -> bool {
    let mut in_quotes = false;
    let mut escape = false;
    for &byte in command {
        if escape {
            escape = false;
        } else if byte == b'\\' {
            escape = true;
        } else if byte == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && matches!(byte, b'<' | b'>' | b'|' | b'&' | b';') {
            return true;
        }
    }
    false
}

/// Which of the three environment-writing spellings a command used.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Assignment {
    Set,
    Unset,
    Export,
}

/// `st` after the keyword, with the blanks skipped removed.
fn after_keyword(command: &[u8], keyword: usize) -> &[u8] {
    let rest = &command[keyword..];
    let at = rest
        .iter()
        .position(|byte| *byte != b' ')
        .unwrap_or(rest.len());
    &rest[at..]
}

/// `cd`, `set`, `unset` and `export` against this interpreter's own directory
/// and environment rather than in a child. `None` is "not handled here", which
/// hands the command to a shell. Blanks and tabs before the word are skipped; a
/// quoted or capitalised spelling is not recognised, matching
/// `handleCommandInternally`.
fn run_internally(interp: &mut Interp, command: &[u8]) -> Option<CommandOutcome> {
    if shell_metacharacter(command) {
        return None;
    }
    let lead = command
        .iter()
        .position(|byte| !matches!(*byte, b' ' | b'\t'))
        .unwrap_or(command.len());
    let command = &command[lead..];
    let outcome = if command == b"cd" || command.starts_with(b"cd ") {
        change_directory(interp, command)
    } else if command.starts_with(b"set ") {
        assign_environment(interp, after_keyword(command, 3), Assignment::Set)
    } else if command.starts_with(b"unset ") {
        assign_environment(interp, after_keyword(command, 5), Assignment::Unset)
    } else if command.starts_with(b"export ") {
        assign_environment(interp, after_keyword(command, 6), Assignment::Export)
    } else {
        None
    };
    outcome.map(|mut outcome| {
        if lead > 0 {
            outcome.shown = Some(command.to_vec());
        }
        outcome
    })
}

/// Every `"` dropped, and a backslash dropped with the byte after it kept. A
/// trailing backslash ends the text.
fn unquote(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.iter();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'\\' => match bytes.next() {
                Some(&escaped) => out.push(escaped),
                None => break,
            },
            b'"' => {}
            _ => out.push(byte),
        }
    }
    out
}

/// The target after the leading spaces, its trailing blanks dropped and then
/// unquoted, is where this interpreter's own directory moves. Nothing is the home directory. `~`, `~/rest` and `~
/// rest` are `HOME` with a `/` after it, the rest kept only after `~/`. `~user`
/// and `~user/rest` are that account's home directory. `None` hands the command
/// to the shell, where `HOME` is unset or the account is unknown, and `cd ~`
/// with `HOME` unset goes to the shell too, as in the reference run
/// (`corpus/oracle-crashes.txt` entry 44, dropped).
///
/// The directory is resolved as `chdir` resolves it, `..` after any link, and
/// the new directory is its physical path, as `getcwd` answers. A failure is
/// still handled here: `rc` is the `errno` and nothing reaches stderr.
fn change_directory(interp: &mut Interp, command: &[u8]) -> Option<CommandOutcome> {
    let rest = after_keyword(command, 2);
    let home = || interp.env_get(b"HOME").map(<[u8]>::to_vec);
    let target = if rest.is_empty() {
        home()?
    } else if rest[0] == b'~' && matches!(rest.get(1), None | Some(b'/' | b' ')) {
        let mut target = home()?;
        target.push(b'/');
        if rest.get(1) == Some(&b'/') {
            target.extend_from_slice(&rest[2..]);
        }
        target
    } else if let Some(account) = rest.strip_prefix(b"~") {
        let (user, tail) = match account.iter().position(|byte| *byte == b'/') {
            Some(slash) => (&account[..slash], &account[slash + 1..]),
            None => (account, &b""[..]),
        };
        let mut target = crate::builtin::platform::passwd_home(user)?;
        target.push(b'/');
        target.extend_from_slice(tail);
        target
    } else {
        rest.to_vec()
    };
    let target = unquote(trim_unescaped_blanks(&target));
    let target = match target.iter().position(|byte| *byte == 0) {
        Some(end) => &target[..end],
        None => &target[..],
    };
    Some(CommandOutcome::of(
        match physical_directory(interp, target) {
            Ok(directory) => {
                interp.set_cwd(directory);
                0
            }
            Err(errno) => errno,
        },
    ))
}

/// The directory `chdir(target)` would enter, by its physical path, or the
/// `errno` it would fail with.
fn physical_directory(interp: &Interp, target: &[u8]) -> Result<std::path::PathBuf, i32> {
    const ENOENT: i32 = libc::ENOENT;
    const ENOTDIR: i32 = libc::ENOTDIR;
    if target.is_empty() {
        return Err(ENOENT);
    }
    #[cfg(unix)]
    let joined = if target[0] == b'/' {
        target.to_vec()
    } else {
        [interp.cwd_bytes(), b"/", target].concat()
    };
    #[cfg(windows)]
    let joined = crate::paths::normalize_bytes(target, interp.cwd_bytes());
    let directory = std::fs::canonicalize(crate::paths::os_path(&joined))
        .map_err(|error| error.raw_os_error().unwrap_or(ENOENT))?;
    if !directory.is_dir() {
        return Err(ENOTDIR);
    }
    #[cfg(unix)]
    rustix::fs::access(&directory, rustix::fs::Access::EXEC_OK)
        .map_err(|errno| errno.raw_os_error())?;
    Ok(directory)
}

/// `text` without the blanks at its end, except that a blank with a backslash
/// right before it stays, and so does every blank before that one.
fn trim_unescaped_blanks(text: &[u8]) -> &[u8] {
    let mut end = text.len();
    while end > 0 && text[end - 1] == b' ' && (end < 2 || text[end - 2] != b'\\') {
        end -= 1;
    }
    &text[..end]
}

/// The longest variable name a `$` reference can carry; a longer run of name
/// characters is not a reference, and its `$` stays.
const MAX_REFERENCE_NAME: usize = 255;

/// The value half of an assignment as a shell reads it, in the simple cases,
/// against this interpreter's environment.
///
/// Double quotes are dropped, and so are single quotes, with nothing between
/// a pair of single quotes read. Elsewhere a backslash is dropped and the
/// byte after it kept as it is, and `$NAME` or `${NAME}` is replaced by that
/// variable's value, or by nothing when it has none. A name is a run of ASCII
/// letters, digits and underscores, of at most [`MAX_REFERENCE_NAME`] bytes; a
/// `$` with no such run after it, or a `${` whose run is not closed by `}`,
/// stays as it is, as does a backslash at the very end. A quote that nothing
/// closes runs to the end.
fn expand(interp: &Interp, value: &[u8]) -> Vec<u8> {
    let name_byte = |byte: u8| byte == b'_' || byte.is_ascii_alphanumeric();
    let mut out = Vec::with_capacity(value.len());
    let mut in_double = false;
    let mut in_single = false;
    let mut at = 0;
    while at < value.len() {
        let byte = value[at];
        at += 1;
        if in_single {
            if byte == b'\'' {
                in_single = false;
            } else {
                out.push(byte);
            }
            continue;
        }
        match byte {
            b'\\' if at < value.len() => {
                out.push(value[at]);
                at += 1;
            }
            b'"' => in_double = !in_double,
            b'\'' if !in_double => in_single = true,
            b'$' => {
                let braced = value.get(at) == Some(&b'{');
                let start = at + usize::from(braced);
                let end = start
                    + value[start..]
                        .iter()
                        .take_while(|byte| name_byte(**byte))
                        .count();
                let closed = !braced || value.get(end) == Some(&b'}');
                if end > start && end - start <= MAX_REFERENCE_NAME && closed {
                    if let Some(found) = interp.env_get(&value[start..end]) {
                        out.extend_from_slice(found);
                    }
                    at = end + usize::from(braced);
                } else {
                    out.push(byte);
                }
            }
            _ => out.push(byte),
        }
    }
    out
}

/// `sys_process_export`: `set`, `unset` and `export` against this
/// interpreter's own environment. `None` hands the command to a shell.
fn assign_environment(
    interp: &mut Interp,
    rest: &[u8],
    assignment: Assignment,
) -> Option<CommandOutcome> {
    if rest.is_empty() && assignment != Assignment::Unset {
        return None;
    }
    let equals = rest.iter().position(|byte| *byte == b'=');
    if assignment == Assignment::Unset {
        // An `=` in an `unset` is handed on so that the shell produces its
        // own error message.
        if equals.is_some() {
            return None;
        }
        interp.env_set(rest, None);
        return Some(CommandOutcome::of(0));
    }
    let Some(equals) = equals else {
        // No assignment operator at all: this is treated as no command, except
        // where a pipe or a redirection means a shell should see it.
        if rest.contains(&b'|') || rest.contains(&b'>') {
            return None;
        }
        return Some(CommandOutcome::of(0));
    };
    let value = expand(interp, &rest[equals + 1..]);
    interp.env_set(&rest[..equals], Some(value));
    Some(CommandOutcome::of(0))
}

/// The return code reported for a finished child: the exit status where there
/// is one, and the negated signal number where the child died of one (the
/// `WIFEXITED`/`WTERMSIG` pair).
#[cfg(unix)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    match status.code() {
        Some(code) => code,
        None => -status.signal().unwrap_or(0),
    }
}

#[cfg(windows)]
fn exit_code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(UNKNOWN_COMMAND)
}

/// The `SYNTAX` error the `::OPTIONS` for `condition` makes of it: 98.971 for
/// `FAILURE`, the `LOSTDIGITS`, `NOSTRING` and `NOTREADY` ones for a
/// handler's condition of that name, and 98.970 for any other.
pub(crate) fn escalated(condition: &[u8], description: &[u8], rc: &[u8]) -> Raised {
    match condition {
        b"FAILURE" => Raised::failure_syntax(description, rc),
        b"LOSTDIGITS" => Raised::lostdigits(description),
        b"NOSTRING" => Raised::nostring_syntax(description),
        b"NOTREADY" => Raised::notready_syntax(description),
        _ => Raised::error_syntax(description, rc),
    }
}

/// A command clause's run: its outcome, or `Left` with its child's wait off
/// the baton under the token its end is posted with.
pub(crate) enum Commanded {
    Done(CommandOutcome),
    Left(u64),
}

/// What one child left behind: its return code and each stream it wrote.
pub(crate) struct Waited {
    rc: i32,
    out: Vec<u8>,
    err: Vec<u8>,
}

/// A command's child, whose wait runs off the baton
/// ([`crate::scheduler::Scheduler::exit_for_block`]).
pub(crate) struct Block {
    running: std::process::Child,
    input: Option<Vec<u8>>,
    merged: Option<std::io::PipeReader>,
    /// Whether standard output (or both streams, merged) goes to a target.
    captures_output: bool,
    /// Whether standard error goes to a target of its own.
    captures_error: bool,
}

/// Where a piece a child off the baton wrote goes.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Piece {
    /// This interpreter's standard output.
    Out,
    /// This interpreter's standard error.
    Err,
    /// The output target, written by the parked clause as it arrives.
    Captured,
    /// The error target of its own, kept until the command has ended or a
    /// halt has ended its wait, and then written whole after the output.
    CapturedError,
}

impl Block {
    /// The wait for `running`, whose streams go where `io` sends them.
    fn new(
        running: std::process::Child,
        input: Option<Vec<u8>>,
        merged: Option<std::io::PipeReader>,
        io: Option<&IoContext>,
    ) -> Self {
        Self {
            running,
            input,
            merged,
            captures_output: io.is_some_and(IoContext::redirects_output),
            captures_error: io
                .is_some_and(|context| context.redirects_error() && !context.shares_one_target()),
        }
    }

    /// Waits for the child, handing each piece it writes to `written` as it
    /// arrives; standard error going to a target arrives as
    /// [`Piece::CapturedError`], which the clause keeps until the end.
    pub(crate) fn stream(self, written: &(dyn Fn(Piece, Vec<u8>) + Sync)) -> Waited {
        let out = match self.captures_output {
            true => Piece::Captured,
            false => Piece::Out,
        };
        let err = match self.captures_error {
            true => Piece::CapturedError,
            false => Piece::Err,
        };
        let input = self.input;
        let ends = [!self.captures_output, !self.captures_error];
        collect(
            self.running,
            input,
            self.merged,
            ends,
            Some((written, out, err)),
        )
    }
}

/// A command clause, or a forwarded command, whose child runs off the baton, on
/// its activity's record until it goes on with what the child left.
pub(crate) struct Blocked {
    command: Vec<u8>,
    indent: usize,
    /// The activation and instruction index of the clause, which is the one
    /// that takes the wait up when it runs again. `None` for a forwarded
    /// command ([`Interp::wait_for_forwarded`]), which waits for the end alone
    /// and leaves the pieces for its output target in `captured`.
    at: Option<(crate::activation::ActivationId, usize)>,
    token: u64,
    io: Option<Rc<IoContext>>,
    /// Output pieces that arrived for the output target and are not yet
    /// written.
    captured: Vec<u8>,
    /// Error pieces that arrived for the error target, which it takes once
    /// the wait has ended.
    captured_error: Vec<u8>,
    /// The last SYNTAX condition a target raised, which the clause raises
    /// once the child has ended.
    raised: Option<Failure>,
    /// Whether a halt ended the wait.
    halted: bool,
    ended: Option<Waited>,
}

/// The command clauses of one activity whose children run off the baton:
/// one, or more where a target's own method issues a command while the
/// clause writes to it. The innermost is last, and is the clause the
/// activity runs again.
#[derive(Default)]
pub(crate) struct Blocks(Vec<Blocked>);

impl Blocks {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The wait `token` names, wherever it is. A clause that left while its
    /// child ran has no wait, so the child's later posts find none.
    fn find(&mut self, token: u64) -> Option<&mut Blocked> {
        self.0.iter_mut().find(|blocked| blocked.token == token)
    }

    /// The innermost wait's token.
    pub(crate) fn innermost_token(&self) -> Option<u64> {
        self.0.last().map(|blocked| blocked.token)
    }

    /// Takes the wait `token` names off the stack.
    fn take(&mut self, token: u64) -> Option<Blocked> {
        let at = self.0.iter().position(|blocked| blocked.token == token)?;
        Some(self.0.remove(at))
    }

    /// Records a piece for the output target, or with `error` for the error
    /// target, of the wait `token` names; answers whether there is one whose
    /// clause writes the output as it arrives.
    pub(crate) fn capture(&mut self, token: u64, error: bool, bytes: Vec<u8>) -> bool {
        match self.find(token) {
            Some(blocked) if error => {
                blocked.captured_error.extend_from_slice(&bytes);
                true
            }
            Some(blocked) => {
                blocked.captured.extend_from_slice(&bytes);
                blocked.at.is_some()
            }
            None => false,
        }
    }

    /// Records the end of the wait `token` names, with the error pieces that
    /// arrived for its target; answers whether there is one.
    pub(crate) fn end(&mut self, token: u64, mut ended: Waited) -> bool {
        match self.find(token) {
            Some(blocked) => {
                ended.err = std::mem::take(&mut blocked.captured_error);
                blocked.ended = Some(ended);
                true
            }
            None => false,
        }
    }

    /// Ends the wait `token` names for a child still running, as a halt does;
    /// answers whether it did. A `waitpid` that is interrupted leaves the
    /// status unset, and this answers [`INTERRUPTED`]; the error target keeps
    /// what arrived for it before (`r[conc.halt.deviation.12]`).
    pub(crate) fn abandon(&mut self, token: u64) -> bool {
        match self.find(token) {
            Some(blocked) if blocked.ended.is_none() => {
                blocked.ended = Some(Waited {
                    rc: INTERRUPTED,
                    out: Vec::new(),
                    err: std::mem::take(&mut blocked.captured_error),
                });
                blocked.halted = true;
                true
            }
            _ => false,
        }
    }

    /// Every object the redirections' targets hold.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        for blocked in &self.0 {
            blocked.object_roots(out);
        }
    }
}

impl Blocked {
    /// Every object the redirection's targets hold.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        if let Some(io) = &self.io {
            io.object_roots(out);
        }
    }
}

/// The return code of a command whose wait a halt abandoned: `EINTR`, negated
/// as a signal's code is. DEVIATIONS entry 10.
const INTERRUPTED: i32 = -4;

/// The pieces a command's child wrote for its targets, kept on the baton
/// until the wait ends ([`Interp::collect_on_baton`]).
#[derive(Default)]
struct Captured {
    out: Vec<u8>,
    err: Vec<u8>,
}

/// What a collector on the baton sends ([`Interp::collect_on_baton`]).
enum Arrived {
    /// A piece the child wrote, as it arrives.
    Piece(Piece, Vec<u8>),
    /// The child's end, with what was not sent as pieces.
    Ended(Waited),
}

/// How long a command's wait on the baton, or the wait of `SysGetKey`, goes
/// between looks for a posted halt ([`Interp::collect_on_baton`]): the halt
/// ends the wait at most this much after it arrives.
pub(crate) const HALT_POLL: std::time::Duration = std::time::Duration::from_millis(10);

/// What kills a simulation-mode command child's process group, which the
/// child leads, once the child itself has been handed to a thread.
struct ChildEnd {
    #[cfg(unix)]
    group: Option<rustix::process::Pid>,
    #[cfg(windows)]
    process: Option<std::os::windows::io::OwnedHandle>,
}

impl ChildEnd {
    fn of(running: &std::process::Child) -> Self {
        Self {
            #[cfg(unix)]
            group: i32::try_from(running.id())
                .ok()
                .and_then(rustix::process::Pid::from_raw),
            #[cfg(windows)]
            process: {
                use std::os::windows::io::AsHandle as _;
                running.as_handle().try_clone_to_owned().ok()
            },
        }
    }

    fn kill(&self) {
        #[cfg(unix)]
        if let Some(group) = self.group {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
        #[cfg(windows)]
        if let Some(process) = &self.process {
            crate::host::terminate(process);
        }
    }
}

/// A started child, or what a command that started none answers.
/// A command's worker reservation, returned if child creation or dispatch unwinds.
pub(crate) struct ReservedWorker(Option<crate::scheduler::Worker>);

impl ReservedWorker {
    pub(crate) fn new(worker: crate::scheduler::Worker) -> Self {
        Self(Some(worker))
    }

    pub(crate) fn run(mut self, job: Box<dyn FnOnce() + Send>) {
        self.0.take().expect("reserved worker").run(job);
    }
}

impl Drop for ReservedWorker {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            worker.run(Box::new(|| {}));
        }
    }
}

enum Child {
    Ran(Waited),
    Running {
        worker: Option<ReservedWorker>,
        running: std::process::Child,
        input: Option<Vec<u8>>,
        merged: Option<std::io::PipeReader>,
    },
}

/// Starts `command` in a child.
///
/// Standard input is inherited unless `io` supplies one, which is the rule: a
/// child is spawned with no file actions until an `ADDRESS ... WITH` asks for
/// them.
///
/// `switch_mode`, where there is one, is the child's `REXX_SWITCH_MODE`.
fn start(
    interp: &Interp,
    handler: &Handler,
    command: &[u8],
    io: Option<&IoContext>,
    switch_mode: Option<String>,
) -> Result<Child, Failure> {
    let nothing = |rc| {
        Child::Ran(Waited {
            rc,
            out: Vec::new(),
            err: Vec::new(),
        })
    };
    interp.sync_input_offset();
    let mut builder = match handler {
        Handler::Shell(shell) => {
            let Some(text) = crate::paths::os_str(command) else {
                return Ok(nothing(UNKNOWN_COMMAND));
            };
            #[cfg(unix)]
            let builder = {
                let mut builder = std::process::Command::new(format!("{SHELL_DIRECTORY}/{shell}"));
                builder.arg("-c").arg(text);
                builder
            };
            #[cfg(windows)]
            let builder = {
                use std::os::windows::process::CommandExt as _;
                let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
                let mut builder = std::process::Command::new(
                    std::path::PathBuf::from(root).join("System32").join(shell),
                );
                builder.args(["/D", "/C"]).raw_arg(text);
                builder
            };
            builder
        }
        Handler::Path => {
            let Some(args) = scan_command(command) else {
                return Ok(nothing(UNKNOWN_COMMAND));
            };
            let Some((program, rest)) = args.split_first() else {
                return Ok(nothing(UNKNOWN_COMMAND));
            };
            let Some(program) = crate::paths::os_str(program) else {
                return Ok(nothing(UNKNOWN_COMMAND));
            };
            let Some(args) = rest
                .iter()
                .map(|arg| crate::paths::os_str(arg))
                .collect::<Option<Vec<_>>>()
            else {
                return Ok(nothing(UNKNOWN_COMMAND));
            };
            let mut builder = std::process::Command::new(program);
            builder.args(args);
            builder
        }
    };
    builder.env_clear();
    for (name, value) in &interp.env {
        if let (Some(name), Some(value)) = (crate::paths::os_str(name), crate::paths::os_str(value))
        {
            builder.env(name, value);
        }
    }
    if let Some(mode) = switch_mode {
        builder.env("REXX_SWITCH_MODE", mode);
        builder.env(crate::SIM_CHILD_ENV, "1");
        // A group of its own, which a refused wait kills whole.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut builder, 0);
    }
    builder.current_dir(crate::paths::os_path(interp.cwd_bytes()));
    let input = io.and_then(IoContext::input_bytes);
    if input.is_some() {
        builder.stdin(Stdio::piped());
    }
    // **Output and error on one target share one pipe**, which is the
    // `adddup2` of the child's standard error onto its standard output the
    // unix handler performs before the spawn. Two pipes read separately
    // could not put the two streams back in the order the child wrote them.
    let merged = match io.is_some_and(IoContext::shares_one_target) {
        true => Some(crate::host::pipe().map_err(|error| pipe_failed(&error))?),
        false => None,
    };
    match &merged {
        Some((_, writer)) => {
            let out = writer.try_clone().map_err(|error| pipe_failed(&error))?;
            let err = writer.try_clone().map_err(|error| pipe_failed(&error))?;
            builder.stdout(Stdio::from(out));
            builder.stderr(Stdio::from(err));
        }
        None => {
            let own = interp
                .sinks
                .as_ref()
                .is_some_and(|sinks| sinks.own_descriptors);
            let piped = |redirected: bool| match redirected || !own {
                true => Stdio::piped(),
                false => Stdio::inherit(),
            };
            builder.stdout(piped(io.is_some_and(IoContext::redirects_output)));
            builder.stderr(piped(io.is_some_and(IoContext::redirects_error)));
        }
    }
    let worker = if interp.activity.resuming {
        None
    } else {
        interp.pool.reserve()?.map(ReservedWorker::new)
    };
    let Ok(running) = crate::host::spawning(|| builder.spawn()) else {
        return Ok(nothing(UNKNOWN_COMMAND));
    };
    // **Every writing half of a merged pipe closes here**, and there are
    // three: the one this scope holds and the two the builder still owns,
    // which the spawn duplicated rather than consumed. The read below waits
    // for end-of-file, and any one of them left open never gives it.
    drop(builder);
    Ok(Child::Running {
        worker,
        running,
        input,
        merged: merged.map(|(reader, _writer)| reader),
    })
}

/// 98.923, worded from the system's own description of the failure.
fn pipe_failed(error: &std::io::Error) -> Failure {
    Raised::redirection_failed(&error.to_string()).into()
}

impl Interp {
    /// An environment no handler answers: `RXSUBCOM_NOTREG` as a `FAILURE`,
    /// whose condition object has it as `RC` and has no `RESULT`.
    fn not_registered(&mut self) -> CommandOutcome {
        let text = NOT_REGISTERED.to_string().into_bytes();
        let object = self.text(&text);
        self.roots.activity_mut().push_temp(object);
        CommandOutcome {
            shown: None,
            rc: NOT_REGISTERED,
            status: ReturnStatus::Failure,
            supplied: Some(Supplied { object, text }),
            condition: None,
            raised_before_return: false,
        }
    }

    /// Runs one already-evaluated command string against the `ADDRESS`
    /// environment in force, answering its return code and status.
    ///
    /// A handler an extension registered answers first, a built-in name's
    /// included. An environment no handler is registered for runs nothing and
    /// answers [`NOT_REGISTERED`] with a `FAILURE` -- measured, the command
    /// is evaluated and never executed.
    ///
    /// `io`'s input is read and its targets are begun before a handler that
    /// takes them runs, so one that cannot be stops the command before it
    /// starts.
    ///
    /// A child's wait leaves the baton, answering `Left`, outside a park's
    /// continuation (the kernel lock is released around a command handler),
    /// where a halt can abandon it.
    ///
    /// A handler written in Rexx (`.CommandHandler~register`) is sent the
    /// command on this activity ([`Interp::run_rexx_command`]).
    pub(crate) fn run_command(
        &mut self,
        environment: &[u8],
        command: &[u8],
        shared: Option<&Rc<IoContext>>,
    ) -> Result<Commanded, Failure> {
        let io = shared.map(|io| &**io);
        // The command exit has the first pass.
        if self.exits.is_some()
            && let Some(outcome) = self.command_exit(environment, command)?
        {
            return Ok(Commanded::Done(outcome));
        }
        let handler = match self.resolve_environment(environment) {
            environments::Resolved::Rexx(handler) => {
                return self
                    .run_rexx_command(handler, environment, command, shared)
                    .map(Commanded::Done);
            }
            environments::Resolved::Native(NativeKind::Registered(handler)) => {
                return self
                    .run_registered_command(&handler, environment, command, io)
                    .map(Commanded::Done);
            }
            environments::Resolved::Native(NativeKind::Classic(entry)) => {
                return self
                    .run_classic_command(entry, environment, command, io.is_some())
                    .map(Commanded::Done);
            }
            environments::Resolved::Native(NativeKind::Library(body)) => {
                return self
                    .run_library_command(body, environment, command, io.is_some())
                    .map(Commanded::Done);
            }
            environments::Resolved::Native(NativeKind::System(handler)) => handler,
            environments::Resolved::Native(NativeKind::Closed)
            | environments::Resolved::Unknown => {
                return Ok(Commanded::Done(self.not_registered()));
            }
        };
        // `cd`, `export`, `set` and `unset` are done by the interpreter under
        // every native environment, `PATH` included
        // (`r[env.commands.inprocess]`).
        //
        // **A redirected command never takes this path either.**
        // `handleCommandInternally` sits in the branch `ioCommandHandler`
        // reaches only when nothing is redirected, so a `cd` issued under an
        // `ADDRESS ... WITH` is a child like any other command and moves no
        // directory of this interpreter's.
        if io.is_none()
            && let Some(outcome) = run_internally(self, command)
        {
            return Ok(Commanded::Done(outcome));
        }
        self.share_session_queue()?;
        if let Some(context) = io {
            context.begin(self)?;
        }
        self.hand_over_output();
        let switch_mode = self.child_switch_mode();
        let ends = [
            !io.is_some_and(IoContext::redirects_output),
            !io.is_some_and(IoContext::redirects_error),
        ];
        let spawned = match start(self, &handler, command, io, switch_mode)? {
            Child::Ran(spawned) => spawned,
            Child::Running {
                worker: Some(worker),
                running,
                input,
                merged,
            } => {
                let block = Block::new(running, input, merged, io);
                let token = self.exit_for_block(block, worker);
                return Ok(Commanded::Left(token));
            }
            Child::Running {
                worker: None,
                running,
                input,
                merged,
            } => match self.sim_halt_ends_command(running) {
                Ok(halted) => halted,
                Err(running) => self.collect_on_baton(running, input, merged, ends)?,
            },
        };
        self.command_ended(io, &spawned, None).map(Commanded::Done)
    }

    /// A command child of the simulation mode, issued directly or forwarded
    /// (`r[class.nativecommandhandler.command]`), whose wait is made on the
    /// baton and never parks: a halt request that is owed a wait
    /// ([`Interp::halt_owes_a_wait`]) ends this one at once, as it ends a
    /// parked command's ([`Blocks::abandon`]): the command answers
    /// [`INTERRUPTED`] and nothing it wrote. The child's process group is
    /// killed, as a wait past `block=` kills it, so nothing it writes later
    /// lands at a time the simulation does not choose. Answers `running`
    /// back where no halt ends the wait.
    fn sim_halt_ends_command(
        &mut self,
        mut running: std::process::Child,
    ) -> Result<Waited, std::process::Child> {
        if self.sim_block_bound().is_none() || !self.halt_owes_a_wait() {
            return Err(running);
        }
        self.halt_ended_a_wait();
        ChildEnd::of(&running).kill();
        std::thread::spawn(move || {
            crate::signal::block();
            let _ = running.wait();
        });
        Ok(Waited {
            rc: INTERRUPTED,
            out: Vec::new(),
            err: Vec::new(),
        })
    }

    /// [`collect`] on the baton, made on a thread of its own while this one
    /// waits for its answer.
    ///
    /// In the simulation mode no other activity runs meanwhile, so a wait
    /// past [`Interp::sim_block_bound`]'s real time is abandoned, its child's
    /// process group killed, and refused.
    ///
    /// Otherwise each piece the child writes is taken as it arrives, as a
    /// parked command's is ([`Block::stream`]): one for this interpreter's
    /// output or error is written there, and one for the output target is
    /// kept for it. A halt ends the wait as it ends a parked command's
    /// ([`Blocks::abandon`], `r[conc.halt.deviation.10]`): one owed a wait
    /// when it begins ([`Interp::halt_owes_a_wait`]), or one posted while it
    /// lasts, which this thread serves as the drive loop would. The command
    /// answers [`INTERRUPTED`], the target keeps the pieces that arrived
    /// before (`r[conc.halt.deviation.12]`), and its child runs on unwaited
    /// for, as a parked command's does: what it writes to this interpreter's
    /// output or error from then on is posted to the inbox, which the drive
    /// loop writes ([`crate::scheduler::Posted::Output`]).
    fn collect_on_baton(
        &mut self,
        running: std::process::Child,
        input: Option<Vec<u8>>,
        merged: Option<std::io::PipeReader>,
        ends: [bool; 2],
    ) -> Result<Waited, Failure> {
        let end = ChildEnd::of(&running);
        let (sender, receiver) = std::sync::mpsc::channel();
        if let Some(bound) = self.sim_block_bound() {
            std::thread::spawn(move || {
                crate::signal::block();
                let waited =
                    crate::signal::unblocked(|| collect(running, input, merged, ends, None));
                let _ = sender.send(Arrived::Ended(waited));
            });
            return match receiver.recv_timeout(bound) {
                Ok(Arrived::Ended(waited)) => Ok(waited),
                Ok(Arrived::Piece(..)) => unreachable!("an unrouted collector sends no piece"),
                Err(_) => {
                    end.kill();
                    Err(crate::Loud::sim_blocked_command().into())
                }
            };
        }
        // Set, under its lock, once a halt has ended the wait: the pieces
        // then go to the inbox, and none is sent after the last one this
        // thread drains.
        let abandoned = crate::sync::Arc::new(crate::sync::Mutex::new(false));
        let posts = self.timer.inbox();
        let collector = {
            let abandoned = crate::sync::Arc::clone(&abandoned);
            std::thread::spawn(move || {
                crate::signal::block();
                let written = |piece: Piece, bytes: Vec<u8>| {
                    let abandoned = crate::sync::lock(&abandoned);
                    if !*abandoned {
                        let _ = sender.send(Arrived::Piece(piece, bytes));
                        return;
                    }
                    match piece {
                        Piece::Out => posts.post(crate::scheduler::Posted::Output {
                            error: false,
                            bytes,
                        }),
                        Piece::Err => {
                            posts.post(crate::scheduler::Posted::Output { error: true, bytes });
                        }
                        // The targets are finished with what arrived before.
                        Piece::Captured | Piece::CapturedError => {}
                    }
                };
                let out = match ends[0] {
                    true => Piece::Out,
                    false => Piece::Captured,
                };
                let err = match ends[1] {
                    true => Piece::Err,
                    false => Piece::CapturedError,
                };
                let waited = crate::signal::unblocked(|| {
                    collect(running, input, merged, ends, Some((&written, out, err)))
                });
                let _ = sender.send(Arrived::Ended(waited));
            })
        };
        let mut captured = Captured::default();
        loop {
            if self.halt_owes_a_wait() {
                self.halt_ended_a_wait();
                *crate::sync::lock(&abandoned) = true;
                for arrived in receiver.try_iter() {
                    if let Arrived::Piece(piece, bytes) = arrived {
                        self.take_written_piece(piece, &bytes, &mut captured);
                    }
                }
                return Ok(Waited {
                    rc: INTERRUPTED,
                    out: captured.out,
                    err: captured.err,
                });
            }
            match receiver.recv_timeout(HALT_POLL) {
                Ok(Arrived::Piece(piece, bytes)) => {
                    self.take_written_piece(piece, &bytes, &mut captured);
                    self.serve_signal_now();
                }
                Ok(Arrived::Ended(waited)) => {
                    // A routed stream left nothing in the answer.
                    return Ok(Waited {
                        out: captured.out,
                        err: captured.err,
                        ..waited
                    });
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => self.serve_signal_now(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    // The collector ended without an answer: it panicked.
                    match collector.join() {
                        Err(panic) => std::panic::resume_unwind(panic),
                        Ok(()) => unreachable!("the collector answers before it ends"),
                    }
                }
            }
        }
    }

    /// Waits off the baton for the child of a forwarded command, `block`, while
    /// the other activities run. The handler written in Rexx that forwards it
    /// was sent its command by this interpreter's own code, so the wait is a
    /// pinned one. A halt ends it as it ends a parked command's
    /// ([`Blocks::abandon`]).
    fn wait_for_forwarded(
        &mut self,
        block: Block,
        worker: ReservedWorker,
        io: Option<Rc<IoContext>>,
    ) -> Result<Waited, Failure> {
        let token = self.exit_for_block(block, worker);
        self.activity.blocked.0.push(Blocked {
            command: Vec::new(),
            indent: 0,
            at: None,
            token,
            io,
            captured: Vec::new(),
            captured_error: Vec::new(),
            raised: None,
            halted: false,
            ended: None,
        });
        let failure = self.pinned_wait(crate::scheduler::ParkReason::Block);
        let blocked = self.activity.blocked.take(token);
        if let Some(failure) = failure {
            return Err(failure);
        }
        let ended = blocked.and_then(|blocked| {
            let out = blocked.captured;
            blocked.ended.map(|ended| Waited { out, ..ended })
        });
        ended.ok_or_else(|| {
            crate::Loud::scheduler_inconsistency("a forwarded command resumed before its end")
                .into()
        })
    }

    /// A piece a command's child wrote, taken on the baton: written to this
    /// interpreter's output or error, or kept in `captured` for its target.
    fn take_written_piece(&mut self, piece: Piece, bytes: &[u8], captured: &mut Captured) {
        match piece {
            Piece::Out => self.write_out(bytes),
            Piece::Err => self.write_err(bytes),
            Piece::Captured => captured.out.extend_from_slice(bytes),
            Piece::CapturedError => captured.err.extend_from_slice(bytes),
        }
    }

    /// What a command whose child ended answers: its redirected streams
    /// handed to `io`'s targets, the others written to this interpreter's
    /// sinks, and its return code.
    ///
    /// `held` is the condition a target raised while the child ran, which
    /// the clause raises in place of settling.
    fn command_ended(
        &mut self,
        io: Option<&IoContext>,
        ended: &Waited,
        held: Option<Failure>,
    ) -> Result<CommandOutcome, Failure> {
        self.adopt_input_offset();
        let finished = match io {
            Some(context) => context.finish(self, &ended.out, &ended.err, held),
            None => Ok(()),
        };
        if io.is_none_or(|context| !context.redirects_output()) {
            self.write_out(&ended.out);
        }
        if io.is_none_or(|context| !context.redirects_error()) {
            self.write_err(&ended.err);
        }
        finished.map(|()| CommandOutcome::of(ended.rc))
    }

    /// The call of a handler an extension registered: a direct one refuses
    /// any redirection with 98.921, and a redirecting one reads and writes
    /// through `io`, whose lines reach their targets once it returns, a
    /// `SYNTAX` it raised notwithstanding.
    ///
    /// `RC` is the object the handler returned, or `.false` for none, and
    /// the status is `Normal` unless it raised `ERROR` or `FAILURE`.
    fn run_registered_command(
        &mut self,
        handler: &CommandHandler,
        environment: &[u8],
        command: &[u8],
        io: Option<&IoContext>,
    ) -> Result<CommandOutcome, Failure> {
        if io.is_some() && !handler.redirects() {
            return Err(Raised::redirection_not_supported(environment).into());
        }
        if let Some(context) = io {
            context.begin(self)?;
        }
        let redirector = io.map_or_else(Redirector::unrequested, IoContext::redirector);
        let handled = self.run_command_handler(handler, environment, command, &redirector)?;
        if let Some(context) = io {
            let (out, err) = redirector.finish();
            context.finish_lines(self, &out, &err)?;
        }
        self.registered_outcome(handled)
    }

    /// What a registered handler's answer makes of its command: `RC` and the
    /// condition it raised, a `SYNTAX` or thrown one raised at once
    /// (`r[instr.throw.propagation]`).
    fn registered_outcome(
        &mut self,
        handled: crate::dispatch::library::HandledCommand,
    ) -> Result<CommandOutcome, Failure> {
        let condition = match handled.raised {
            None => None,
            // A `SYNTAX` or thrown condition leaves the command as it leaves a
            // native call (`r[native.calls.throw]`).
            Some(Failure::Raised(held)) if !held.travels() => Some(Box::new(HandlerCondition {
                name: held.condition.to_ascii_uppercase().into_bytes(),
                description: held.description,
                description_is_nil: false,
                additional: handled.additional,
                result: handled.result,
                rc: handled.rc,
                entries: handled.entries,
                result_entry: true,
            })),
            Some(mut raised) => {
                if handled.additional.is_some() {
                    self.activity.pending_additional = handled.additional;
                }
                // It is raised at the command's clause: that is its
                // `POSITION` and the line the report names, and the levels
                // the handler's callbacks left are only echoed
                // (`r[native.calls.throw.handler]`).
                if let Failure::Raised(held) = &mut raised {
                    held.position = u32::try_from(self.activity.clause_state.line()).unwrap_or(0);
                }
                self.render_failure_sites();
                return Err(raised);
            }
        };
        // The condition's `RC` object, then its `RESULT`, stands in for the
        // command's `RC`, and then the handler's answer
        // (`r[native.calls.condition-object.entries.handler]`).
        let object = match condition.as_ref().and_then(|held| held.rc.or(held.result)) {
            Some(result) => result,
            None => match handled.value {
                Some(value) => value,
                None => self.counted(0),
            },
        };
        self.roots.activity_mut().push_temp(object);
        let text = self.string_value_text(object)?;
        let status = match condition.as_ref().map(|held| held.name.as_slice()) {
            Some(b"FAILURE") => ReturnStatus::Failure,
            Some(b"ERROR") => ReturnStatus::Error,
            _ => ReturnStatus::Normal,
        };
        Ok(CommandOutcome {
            shown: None,
            rc: whole_value(&text).unwrap_or(0),
            status,
            supplied: Some(Supplied { object, text }),
            condition,
            raised_before_return: true,
        })
    }

    /// The security manager's `COMMAND` checkpoint, and then the command
    /// itself where the manager did not take it.
    ///
    /// The command exit runs **before the handler is resolved**, so an
    /// environment nothing answers still reaches the manager.
    fn checked_command(
        &mut self,
        environment: &[u8],
        command: &[u8],
        io: Option<&Rc<IoContext>>,
    ) -> Result<Commanded, Failure> {
        if self.effective_security_manager().is_none() {
            return self.run_command(environment, command, io);
        }
        let address = self.text(environment);
        self.roots.activity_mut().push_temp(address);
        let issued = self.text(command);
        self.roots.activity_mut().push_temp(issued);
        let entries = [(key::COMMAND, issued), (key::ADDRESS, address)];
        let Some(info) = self.security_check(message::COMMAND, &entries)? else {
            return self.run_command(environment, command, io);
        };
        self.command_from_manager(info).map(Commanded::Done)
    }

    /// What the security manager's command check reads back out of the info directory once it has
    /// handled a command: the return code, and which condition to raise.
    fn command_from_manager(&mut self, info: ObjRef) -> Result<CommandOutcome, Failure> {
        let status = if self.security_entry(info, key::FAILURE)?.is_some() {
            ReturnStatus::Failure
        } else if self.security_entry(info, key::ERROR)?.is_some() {
            ReturnStatus::Error
        } else {
            ReturnStatus::Normal
        };
        // No `RC` entry is `IntegerZero`. Either object is what `RC` and a
        // raised condition's `RC` carry.
        let object = match self.security_entry(info, key::RC)? {
            Some(object) => object,
            None => self.counted(0),
        };
        self.roots.activity_mut().push_temp(object);
        let text = self.required_string_value(object)?;
        let text = self.to_text(text).into_owned();
        let rc = whole_value(&text).unwrap_or(0);
        Ok(CommandOutcome {
            shown: None,
            rc,
            status,
            supplied: Some(Supplied { object, text }),
            condition: None,
            raised_before_return: false,
        })
    }

    /// A command clause's work after its expression, from its value: the
    /// string request, the `>>>` line, the redirections and the command
    /// itself, at the trace indent `indent` the clause read before
    /// evaluating; then `RC`, `.RS` and any condition are settled.
    ///
    /// `environment` names the handler for this clause alone. `ADDRESS env
    /// command` leaves the activation's own pair untouched -- measured,
    /// `ADDRESS()` is unchanged afterwards and a later bare `ADDRESS`
    /// toggles to the alternate the one-off never wrote.
    ///
    /// The redirections are the ones the environment has stored
    /// ([`Interp::io_context`]); an `ADDRESS env command WITH ...` issues its
    /// command through its own ops instead ([`Interp::exec_opened_command`]).
    ///
    /// Where the child's wait leaves the baton, the clause parks its activity
    /// and [`Interp::end_blocked_command`] settles it once the child is done.
    #[expect(
        clippy::too_many_arguments,
        reason = "the clause's own index, node and source beside the command's value and parts"
    )]
    pub(crate) fn exec_command_value(
        &mut self,
        code: &Code<'_>,
        instruction: &Instruction,
        index: usize,
        source: Option<&ProgramSource>,
        value: ObjRef,
        indent: usize,
        environment: Option<&[u8]>,
    ) -> Result<ExecOutcome, Failure> {
        self.roots.activity_mut().push_temp(value);
        let value = self.required_string_value(value)?;
        let command = self.to_text(value).into_owned();
        // Before the command runs, and observably so: under `TRACE C` a
        // command writing to its own standard error shows this line first.
        self.trace_command_value(indent, &command);

        let name = match environment {
            Some(name) => name.to_vec(),
            None => self
                .activation()
                .address
                .current
                .as_deref()
                .unwrap_or(crate::builtin::state::DEFAULT_ENVIRONMENT)
                .to_vec(),
        };
        // **The redirections are evaluated here**, after the command string
        // and its `>>>` -- measured under `trace i`, a one-off carrying both
        // shows `>L>` and `>>>` for the command and only then each target's
        // own echo and `>K>` line. The frame holds every object they resolve
        // to for as long as the command runs and the lines are written back.
        let frame = self.roots.activity_mut().push_frame();
        let issuing = crate::redirect::Issuing {
            clause: instruction,
            index,
            source,
        };
        let context = pinned!(
            self,
            crate::pinning::PinKind::RedirectWrapper,
            self.io_context(code, issuing, &name)
        );
        self.issue_command(issuing, &name, command, indent, frame, context)
    }

    /// [`crate::ir::Op::ExecWith`] for an `ADDRESS env command WITH ...`:
    /// issues the command its [`crate::ir::Op::CommandOpen`] opened, with the
    /// redirections its [`crate::ir::Op::Redirect`]s resolved, then settles
    /// it as [`Interp::exec_command_value`] does.
    pub(crate) fn exec_opened_command(
        &mut self,
        instruction: &Instruction,
        index: usize,
        source: Option<&ProgramSource>,
    ) -> Result<ExecOutcome, Failure> {
        // The frame holds what the redirections resolved to, which the
        // opened command held until now, for as long as the command runs and
        // the lines are written back.
        let frame = self.roots.activity_mut().push_frame();
        let (command, indent, name, context) = match self.command_opened(index) {
            Ok(opened) => opened,
            Err(failure) => {
                self.roots.activity_mut().pop_frame(frame);
                return Err(failure);
            }
        };
        let issuing = crate::redirect::Issuing {
            clause: instruction,
            index,
            source,
        };
        self.issue_command(issuing, &name, command, indent, frame, Ok(Some(context)))
    }

    /// Issues `command` to the environment `name` under `context`, then
    /// settles it; pops `frame`, which holds the objects `context` names,
    /// once the command has run.
    fn issue_command(
        &mut self,
        issuing: crate::redirect::Issuing<'_>,
        name: &[u8],
        command: Vec<u8>,
        indent: usize,
        frame: correxxt_core::FrameId,
        context: Result<Option<IoContext>, Failure>,
    ) -> Result<ExecOutcome, Failure> {
        let crate::redirect::Issuing {
            clause: instruction,
            index,
            source,
        } = issuing;
        let (outcome, context) = match context {
            Ok(context) => {
                let context = context.map(Rc::new);
                (
                    self.checked_command(name, &command, context.as_ref()),
                    context,
                )
            }
            Err(failure) => (Err(failure), None),
        };
        self.roots.activity_mut().pop_frame(frame);
        let outcome = match outcome {
            Ok(Commanded::Left(token)) => {
                let at = Some((self.activation().id, index));
                self.activity.blocked.0.push(Blocked {
                    command,
                    indent,
                    at,
                    token,
                    io: context,
                    captured: Vec::new(),
                    captured_error: Vec::new(),
                    raised: None,
                    halted: false,
                    ended: None,
                });
                return Ok(ExecOutcome::Park(crate::scheduler::ParkReason::Block));
            }
            Ok(Commanded::Done(outcome)) => Ok(outcome),
            Err(failure) => Err(failure),
        };
        let kept = self.activity.input_dispatch_syntax.take();
        let outcome = outcome?;
        self.serve_signal_now();
        // The SYNTAX condition the input reader's dispatcher took, raised now
        // that the command has completed: a `LINEIN` failing on its second line
        // leaves `cat`'s one line of output in the target and `RC` 41 in the
        // trap.
        if let Some(kept) = kept {
            self.reraise_failure_levels();
            return Err(kept);
        }
        self.settle_command(index, instruction, source, &command, indent, &outcome)
            .map(ExecOutcome::Done)
    }

    /// Whether a `CALL ON` delivery of `condition` is already queued for the
    /// running activation, which puts its trap in the delayed state.
    fn call_trap_delayed(&self, condition: &[u8]) -> bool {
        self.call_trap_delayed_at(self.activation().id, condition)
    }

    /// The running activity's innermost waiting command clause, where it is
    /// the one `token` names.
    fn innermost_block(&mut self, token: u64) -> Option<&mut Blocked> {
        self.activity
            .blocked
            .0
            .last_mut()
            .filter(|blocked| blocked.token == token)
    }

    /// Whether the command clause at `index` of the running activation has a
    /// child off the baton, which [`Interp::end_blocked_command`] takes up.
    pub(crate) fn blocked_command_woken(&self, index: usize) -> bool {
        self.activity
            .blocked
            .0
            .last()
            .is_some_and(|blocked| blocked.at == Some((self.activation().id, index)))
    }

    /// The command clause whose child waits off the baton, run again: the
    /// output that arrived is written to the target, and the clause parks
    /// again until its child has ended, when it is settled as
    /// [`Interp::exec_command_value`] settles one whose child it waited for. A run
    /// with neither, after a wake that was not the command's, parks again.
    ///
    /// A SYNTAX condition a target raises is held for the child
    /// ([`Interp::write_holding_last`]); any other failure a write answers
    /// ends the clause at once, its child left running.
    pub(crate) fn end_blocked_command(
        &mut self,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
    ) -> Result<ExecOutcome, Failure> {
        let Some(token) = self.activity.blocked.innermost_token() else {
            return Err(
                crate::Loud::scheduler_inconsistency("a command resumed with no child").into(),
            );
        };
        // The clause has taken up its wake: a post for the wait now waits
        // for a write below to return, and a halt ends whatever park the
        // target's method makes rather than this wait.
        self.activity.parked_block = None;
        // The clause's wait stays on the record while the target is written,
        // so a piece or the end that arrives while a target's method parks
        // still finds it; each piece that did is written in turn.
        loop {
            let Some(blocked) = self.innermost_block(token) else {
                return Err(crate::Loud::scheduler_inconsistency(
                    "a command's wait left its place",
                )
                .into());
            };
            let captured = std::mem::take(&mut blocked.captured);
            let (Some(io), false) = (blocked.io.clone(), captured.is_empty()) else {
                break;
            };
            let mut raised = blocked.raised.take();
            let written =
                self.write_holding_last(&mut raised, |interp| io.write_output(interp, &captured));
            if let Err(failure) = written {
                self.activity.blocked.take(token);
                return Err(failure);
            }
            if let Some(blocked) = self.innermost_block(token) {
                blocked.raised = raised;
            }
        }
        if self
            .innermost_block(token)
            .is_some_and(|blocked| blocked.ended.is_none())
        {
            return Ok(ExecOutcome::Park(crate::scheduler::ParkReason::Block));
        }
        let Some(blocked) = self.activity.blocked.take(token) else {
            return Err(
                crate::Loud::scheduler_inconsistency("a command resumed with no child").into(),
            );
        };
        let frame = self.roots.activity_mut().push_frame();
        let mut held = Vec::new();
        blocked.object_roots(&mut held);
        for object in held {
            self.roots.activity_mut().push_temp(object);
        }
        let Blocked {
            command,
            indent,
            io,
            raised,
            halted,
            ended,
            ..
        } = blocked;
        // A halt ends the wait as Deviation 12 licenses: the clause answers
        // its 4.1, so a condition a target raised is dropped.
        let raised = match raised {
            Some(_) if halted => {
                self.clear_failure_levels();
                None
            }
            raised => raised,
        };
        let outcome = match ended {
            Some(ended) => self.command_ended(io.as_deref(), &ended, raised),
            None => Err(crate::Loud::scheduler_inconsistency(
                "a command resumed before its child ended",
            )
            .into()),
        };
        self.roots.activity_mut().pop_frame(frame);
        let kept = self.activity.input_dispatch_syntax.take();
        let outcome = outcome?;
        if let Some(kept) = kept {
            self.reraise_failure_levels();
            return Err(kept);
        }
        self.settle_command(index, instruction, source, &command, indent, &outcome)
            .map(ExecOutcome::Done)
    }

    /// `RC`, `.RS`, the trace lines, any condition and the debug pause of a
    /// command clause, instruction `index`, that ran `command` to `outcome`.
    fn settle_command(
        &mut self,
        index: usize,
        instruction: &Instruction,
        source: Option<&ProgramSource>,
        command: &[u8],
        indent: usize,
        outcome: &CommandOutcome,
    ) -> Result<Flow, Failure> {
        if let Some(supplied) = &outcome.supplied {
            // The frame that held it is gone and `RC` is assigned below,
            // after allocations of this clause's own.
            self.roots.activity_mut().push_temp(supplied.object);
        }

        // **`::OPTIONS ERROR|FAILURE SYNTAX` escalates where the condition is
        // raised, not where it is delivered**: the syntax error is reported
        // from inside the handler's own raise, so the command path never
        // regains control and neither `RC`, `.RS` nor the failure retrace
        // happens. With `::OPTIONS FAILURE SYNTAX` with an untrapped 127 shows
        // the clause echo the error report writes and nothing else, where the
        // same program without the directive shows `>>>` and `+++ "RC(127)"`
        // first; `trace e` with `::OPTIONS ERROR SYNTAX` is the same for an
        // `exit 3`, and its control without the directive keeps the retrace.
        // `RC` in a `SIGNAL ON SYNTAX` handler is 98, the raise's own, rather
        // than the command's code or a stale one.
        //
        // That holds only for a condition raised before the command
        // returned (`CommandOutcome::raised_before_return`). One that is
        // reported as the command returns -- an environment nothing answers,
        // a Rexx handler's raise, a classic handler's or a command exit's
        // flags, a security manager's entries -- is traced first, sets `RC`
        // and `.RS`, and meets its `::OPTIONS` in `raise_command_condition`
        // or `raise_handler_condition`, which act on ERROR and FAILURE alone
        // (`r[instr.trace.setting.commands.options]`).
        //
        // The **original** condition is what is tested here. A `FAILURE` with
        // only `ERROR SYNTAX` set escalates at neither point: it traces, finds
        // no trap, is renamed, and is caught by the check in
        // `raise_command_condition` -- the second test.
        //
        // A native handler's `LOSTDIGITS`, `NOSTRING` and `NOTREADY` escalate
        // here too, under their own `::OPTIONS`; `NOVALUE` has none.
        //
        // A CATCH clause that takes the condition answers it, so it is not
        // escalated here and goes on to be raised as itself below.
        match &outcome.condition {
            _ if !outcome.raised_before_return => {}
            Some(held) => {
                if held.name != b"NOVALUE"
                    && self.condition_raises_syntax(&held.name)
                    && !self.handler_condition_caught(held, &held.name)?
                {
                    return Err(self.handler_escalation(held, &held.name));
                }
            }
            None => {
                if let Some(condition) = outcome.status.condition()
                    && self.condition_raises_syntax(condition.as_bytes())
                {
                    let rc = outcome.rc.to_string().into_bytes();
                    let (code, keep) = match &outcome.supplied {
                        Some(supplied) => (
                            self.return_code(Some(supplied.object), Some(&supplied.text)),
                            Some(supplied.object),
                        ),
                        None => (crate::ir::drive::RaisedCode::Text(&rc), None),
                    };
                    let keep: Vec<ObjRef> = keep.into_iter().collect();
                    if !self.caught_by_catch(condition.as_bytes(), code, &keep)? {
                        return Err(escalated(condition.as_bytes(), command, &rc).into());
                    }
                }
            }
        }

        // A command typed at a debug pause sets neither `RC` nor `.RS`,
        // traces nothing and raises nothing.
        if self.debug_pause() {
            return Ok(Flow::Next);
        }

        // `RC` before anything else, which is where it belongs.
        //
        // **A manager's own `RC` is assigned as the object it set**, not as
        // a rendering of it: measured, `info~rc = 'abc'` leaves `RC` reading
        // `abc` with no `+++` line, because `numberValue` fails and the line
        // is gated on it.
        let assigned = match &outcome.supplied {
            Some(supplied) => supplied.object,
            None => self.text(outcome.rc.to_string().as_bytes()),
        };
        self.assign_by_name(b"RC", assigned);

        let mode = self.trace_mode();
        let echoed = mode.all || mode.commands;
        let retrace = match outcome.status {
            ReturnStatus::Error => mode.errors,
            ReturnStatus::Failure => mode.failures,
            ReturnStatus::Normal => false,
        };
        if retrace
            && !echoed
            && let Some((line, text)) = self.clause_site(source, instruction)
        {
            self.trace_command_retrace(line, indent, &text, command);
        }
        if (echoed || retrace) && outcome.rc != 0 {
            match &outcome.supplied {
                Some(supplied) => {
                    let text = supplied.text.clone();
                    self.trace_command_rc(indent, &text);
                }
                None => {
                    let text = outcome.rc.to_string().into_bytes();
                    self.trace_command_rc(indent, &text);
                }
            }
        }
        self.activation_mut().rs = Some(outcome.status.code());

        match &outcome.condition {
            Some(held) => {
                let name = held.name.clone();
                self.raise_handler_condition(held, &name)?;
            }
            None => {
                if let Some(condition) = outcome.status.condition() {
                    let supplied = outcome.supplied.as_ref();
                    let shown = outcome.shown.as_deref().unwrap_or(command);
                    self.raise_command_condition(condition, shown, outcome.rc, supplied)?;
                }
            }
        }
        match self.debug_pause_after_command(outcome.status)? {
            crate::run::interpret::Pause::Go => Ok(Flow::Next),
            crate::run::interpret::Pause::Again => Ok(Flow::Goto(index)),
            crate::run::interpret::Pause::Transfer(flow) => Ok(flow),
        }
    }

    /// Whether an active CATCH clause takes `condition` raised with the return
    /// code `code`. The `::OPTIONS` that makes a SYNTAX error of a condition
    /// acts only on one that nothing answers (`r[dir.options.condition]`), and
    /// a CATCH clause that matches it answers it ahead of any trap
    /// (`r[instr.catch.precedence]`).
    /// `keep` are values the caller holds while a clause's `==` runs
    /// (`r[instr.catch.code.object]`).
    pub(crate) fn caught_by_catch(
        &mut self,
        condition: &[u8],
        code: crate::ir::drive::RaisedCode<'_>,
        keep: &[ObjRef],
    ) -> Result<bool, Failure> {
        let trap = self.resolve_catch(code, keep, |interp| {
            interp.trap_or_catch_for(condition, code)
        })?;
        Ok(trap.is_some_and(|trap| trap.catch))
    }

    /// [`Interp::caught_by_catch`] for a handler's condition raised as
    /// `name`: an `ERROR` or `FAILURE` carries the code
    /// [`Interp::raise_handler_condition`] gives it.
    fn handler_condition_caught(
        &mut self,
        held: &HandlerCondition,
        name: &[u8],
    ) -> Result<bool, Failure> {
        let text = self.handler_code_text(held, name);
        let code = self.return_code(self.handler_code_object(held, name), text.as_deref());
        self.caught_by_catch(name, code, &held.roots())
    }

    /// The return code of a handler's condition raised as `name` where it is
    /// an object that is not a string (`r[instr.catch.code.object]`).
    fn handler_code_object(&self, held: &HandlerCondition, name: &[u8]) -> Option<ObjRef> {
        match name {
            b"ERROR" | b"FAILURE" => self.rc_object(held.rc.or(held.result)),
            _ => None,
        }
    }

    /// The code a CATCH clause compares for a handler's condition raised as
    /// `name` (`r[instr.catch.code]`): the `RC` entry, else the `RESULT`, of
    /// an `ERROR` or `FAILURE` alone.
    fn handler_code_text(&self, held: &HandlerCondition, name: &[u8]) -> Option<Vec<u8>> {
        match held.rc.or(held.result) {
            Some(result) if matches!(name, b"ERROR" | b"FAILURE") => self.plain_code_text(result),
            _ => None,
        }
    }

    /// The `SYNTAX` error the `::OPTIONS` for `condition` makes of a
    /// handler's condition: its description and, for `ERROR` and `FAILURE`
    /// alone, its `RESULT` as the `RC` substitution.
    fn handler_escalation(&mut self, held: &HandlerCondition, condition: &[u8]) -> Failure {
        let rc = match held.result {
            Some(result) if matches!(condition, b"ERROR" | b"FAILURE") => {
                match self.string_value_text(result) {
                    Ok(rc) => rc,
                    Err(failure) => return failure,
                }
            }
            _ => Vec::new(),
        };
        escalated(condition, held.description.as_deref().unwrap_or(b""), &rc).into()
    }

    /// Offers a condition a registered handler raised to the traps in force:
    /// under its own name and with the handler's description, `ADDITIONAL` and
    /// `RESULT` (a native handler's alone), its `RC` entry, else its `RESULT`,
    /// also its `RC`, which an `ERROR` or `FAILURE` carries even with no
    /// `RESULT`. An untrapped `FAILURE` is re-raised as `ERROR`; any other
    /// untrapped condition is silent.
    fn raise_handler_condition(
        &mut self,
        held: &HandlerCondition,
        name: &[u8],
    ) -> Result<(), Failure> {
        // **Only `ERROR` and `FAILURE` meet their `::OPTIONS ... SYNTAX` ahead
        // of the traps**: a handler's `USER` under `::OPTIONS ERROR SYNTAX`
        // reaches a `SIGNAL ON USER` handler, and untrapped it is ignored. The
        // re-raise of an untrapped `FAILURE` re-enters here as `ERROR`, the
        // second `ERROR SYNTAX` test.
        let command_status = matches!(name, b"ERROR" | b"FAILURE");
        // The code a CATCH clause compares, carried on the condition so that
        // the clause this decision finds is the one that takes it
        // (`r[instr.catch.code]`); `pending_rc` still gives the condition
        // and `RC` the object itself.
        let rc_text = self.handler_code_text(held, name);
        let mut raised = Raised {
            description: held.description.clone(),
            rc: rc_text,
            ..Raised::condition(std::borrow::Cow::Owned(
                String::from_utf8_lossy(name).into_owned(),
            ))
        };
        raised.set_rc_object(self.handler_code_object(held, name));
        let code = crate::ir::drive::RaisedCode::of(&raised);
        let trap = self.resolve_catch(code, &held.roots(), |interp| {
            interp.trap_or_catch_for(name, code)
        })?;
        if command_status
            && self.condition_raises_syntax(name)
            && !trap.as_ref().is_some_and(|trap| trap.catch)
        {
            return Err(self.handler_escalation(held, name));
        }
        // The `RC` of the condition object the handler raised it from comes
        // before its `RESULT` (`r[native.calls.condition-object.entries.handler]`).
        let code = held.rc.or(held.result);
        let rc = match code {
            Some(result) => Some(result),
            None if command_status => Some(ObjRef::NIL),
            None => None,
        };
        let description = held.description_is_nil.then_some(ObjRef::NIL);
        match trap {
            Some(trap) if trap.call => {
                self.activity.pending_rc = rc;
                self.activity.pending_entries = held.entries;
                self.activity.pending_additional = held.additional;
                self.activity.pending_result = held.result.filter(|_| held.result_entry);
                self.activity.pending_description = description;
                let object = self.build_condition_object(&raised, Some(true))?;
                self.activity.pending_traps.push_back(crate::PendingTrap {
                    condition: name.into(),
                    rc: None,
                    description: held.description.clone(),
                    object: Some(object),
                    activation: self.activation().id,
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    fragment_depth: self.activity.fragment_depth,
                    trace_failure: None,
                });
                Ok(())
            }
            Some(_) => {
                self.activity.pending_rc = rc;
                self.activity.pending_entries = held.entries;
                self.activity.pending_additional = held.additional;
                self.activity.pending_result = held.result.filter(|_| held.result_entry);
                self.activity.pending_description = description;
                Err(raised.into())
            }
            None if name == b"FAILURE" => self.raise_handler_condition(held, b"ERROR"),
            None => Ok(()),
        }
    }

    /// Offers `ERROR` or `FAILURE` to the traps in force.
    ///
    /// **An untrapped `FAILURE` is re-raised as `ERROR`** and an untrapped
    /// `ERROR` is silent -- measured, a command exiting 127 reaches a
    /// `SIGNAL ON ERROR` handler with no failure trap anywhere, and one
    /// exiting 3 reaches a lone `SIGNAL ON FAILURE` handler not at all.
    ///
    /// `supplied` is the `RC` a security manager set: the condition carries
    /// that object as its `RC` and no `RESULT`, as the command check builds it,
    /// and a CATCH clause compares its text (`r[instr.catch.code]`).
    fn raise_command_condition(
        &mut self,
        condition: &'static str,
        command: &[u8],
        rc: i32,
        supplied: Option<&Supplied>,
    ) -> Result<(), Failure> {
        // **Ahead of the traps**, which is where it is checked. That cannot
        // overtake a handler: arming one clears the escalation first
        // (`ConditionSyntax::disable_for` turns ERROR and FAILURE off for `CALL
        // ON` as well as `SIGNAL ON`), so `::OPTIONS ERROR SYNTAX` with `signal
        // on error` armed runs the handler and exits 0. The reraise below
        // re-enters here, which is the second check after a FAILURE becomes an
        // ERROR.
        // A CATCH clause that takes the condition answers it first.
        let code = match supplied {
            Some(supplied) => supplied.text.clone(),
            None => rc.to_string().into_bytes(),
        };
        let rc_object = self.rc_object(supplied.map(|supplied| supplied.object));
        let keep: Vec<ObjRef> = rc_object.into_iter().collect();
        if self.condition_raises_syntax(condition.as_bytes())
            && !self.caught_by_catch(
                condition.as_bytes(),
                self.return_code(rc_object, Some(&code)),
                &keep,
            )?
        {
            return Err(
                escalated(condition.as_bytes(), command, &rc.to_string().into_bytes()).into(),
            );
        }
        // One `Raised` for both branches. `result` beside `rc` is what parts
        // a command's condition from every other: measured, its directory
        // carries `RESULT` under `SIGNAL ON` and under `CALL ON` alike, where
        // `raise error 5` carries `RC` alone.
        let mut raised = Raised {
            // A supplied `RC` is already the variable's value, and
            // `pending_rc` carries it into the condition object; its text
            // is only the code a CATCH clause compares.
            rc: Some(code),
            result_is_rc: supplied.is_none(),
            description: Some(command.to_vec()),
            ..Raised::condition(std::borrow::Cow::Borrowed(condition))
        };
        raised.set_rc_object(rc_object);
        let supplied_object = supplied.map(|supplied| supplied.object);
        let code = crate::ir::drive::RaisedCode::of(&raised);
        let trap = self.resolve_catch(code, &keep, |interp| {
            interp.trap_or_catch_for(condition.as_bytes(), code)
        })?;
        match trap {
            // rexxref (Condition traps, CALL ON): a trap is in the delayed
            // state from the raise on, and an ERROR or FAILURE raised again
            // while it is delayed is ignored -- as here, after a redirect
            // target's method raised the same condition in this clause.
            Some(trap) if trap.call && self.call_trap_delayed(condition.as_bytes()) => Ok(()),
            Some(trap) if trap.call => {
                self.activity.pending_rc = supplied_object;
                self.activity.pending_entries = None;
                // Built now, not at delivery: by then this clause has
                // finished and `POSITION` and `STACKFRAMES` no longer exist
                // to be read.
                let object = self.build_condition_object(&raised, Some(true))?;
                self.activity.pending_traps.push_back(crate::PendingTrap {
                    condition: condition.as_bytes().into(),
                    rc: raised.rc.clone().filter(|_| supplied.is_none()),
                    description: Some(command.to_vec()),
                    object: Some(object),
                    activation: self.activation().id,
                    boundary: crate::TrapBoundary::Current,
                    request: false,
                    polled: false,
                    wakes: false,
                    fragment_depth: self.activity.fragment_depth,
                    trace_failure: None,
                });
                Ok(())
            }
            Some(_) => {
                self.activity.pending_rc = supplied_object;
                self.activity.pending_entries = None;
                Err(raised.into())
            }
            None if condition == "FAILURE" => {
                self.raise_command_condition("ERROR", command, rc, supplied)
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;

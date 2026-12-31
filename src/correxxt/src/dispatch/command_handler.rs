//! The `LIBRARY REXX` entry points behind `.CommandHandler`,
//! `.CommandContext`, `.CommandInput`, `.CommandOutput` and
//! `.NativeCommandHandler`. The table they read and write is
//! [`crate::command::Environments`].

use correxxt_api::callbacks::Surface;
use correxxt_core::ObjRef;

use super::context::local_variables;
use super::string::subclass_text;
use super::{Cleared, class_protocol::new_instance, hash, required_string_argument};
use crate::builtin::datatype::{SymbolKind, classify};
use crate::command::{COMMAND_ENDED, NATIVE_AT};
use crate::error::Raised;
use crate::{Failure, Interp, Loud};

/// Answer type of every entry point here.
type Answer = Result<Option<ObjRef>, Failure>;

/// 88.901 for argument `at` (zero-based) left out, as a native signature check
/// raises it for these entry points: numbered, and reported at the sending
/// clause's line (`.CommandHandler~handler`).
fn missing(at: usize) -> Failure {
    Raised::missing_named_argument(&(at + 1).to_string()).into()
}

/// Argument `at` (zero-based), which the native entry declares as a required
/// string (`CSTRING` or `RexxStringObject`).
fn string_argument(
    interp: &mut Interp,
    args: &[Option<ObjRef>],
    at: usize,
) -> Result<Vec<u8>, Failure> {
    match args.get(at).copied().flatten() {
        // An object that gives no string, `.nil` among them, is 88.909.
        Some(value) => {
            let string = required_string_argument(interp, value, at + 1)?;
            interp.string_value_text(string)
        }
        None => Err(missing(at)),
    }
}

/// Argument `at` (zero-based), a required object (`RexxObjectPtr`).
fn object_argument(args: &[Option<ObjRef>], at: usize) -> Result<ObjRef, Failure> {
    args.get(at).copied().flatten().ok_or_else(|| missing(at))
}

/// `1` or `0`, as a `logical_t` answers.
fn flag(interp: &mut Interp, yes: bool) -> Answer {
    Ok(Some(interp.text(if yes { b"1" } else { b"0" })))
}

/// The object or `.nil`.
fn or_nil(found: Option<ObjRef>) -> Answer {
    Ok(Some(found.unwrap_or(ObjRef::NIL)))
}

/// What the receiver's `CSELF` holds: the identity of the command its context
/// belongs to.
fn cself_of(interp: &mut Interp, receiver: ObjRef) -> Option<ObjRef> {
    let owner = interp.pool_owner(receiver).ok()?;
    interp.pools_of(owner)?.find(b"CSELF")
}

/// The live-state check on the receiver's `CSELF`: the running command's
/// index.
fn live(interp: &mut Interp, receiver: ObjRef) -> Result<usize, Failure> {
    let cself = cself_of(interp, receiver);
    interp.live_command(cself)
}

/// An object of its own identity, nothing else: the `CSELF` of one
/// `.CommandContext`.
pub(crate) fn new_identity(interp: &mut Interp) -> ObjRef {
    let class = interp.object_model().held.object;
    match new_instance(interp, class) {
        Ok(object) => object,
        Err(_) => unreachable!("Object is not abstract"),
    }
}

impl Interp {
    pub(crate) fn native_handler_object(
        &mut self,
        name: &[u8],
        at: usize,
    ) -> Result<ObjRef, Failure> {
        let class = self
            .rexx_package_class(b"NATIVECOMMANDHANDLER")
            .ok_or_else(|| Loud::missing_rexx_class("NativeCommandHandler"))?;
        let object = new_instance(self, class)?;
        let name = self.text(name);
        self.roots.activity_mut().push_temp(name);
        self.set_pool_variable(object, class, b"NAME", name);
        // Which native handler it stands for, in a variable of its own so
        // that a copy, which copies the variables, stands for the same one.
        let index = self.text(at.to_string().as_bytes());
        self.roots.activity_mut().push_temp(index);
        self.set_pool_variable(object, class, NATIVE_AT, index);
        Ok(object)
    }
}

/// `cmdhandler_environments`: a `StringTable` of every environment name
/// with the object of its handler in use.
pub(super) fn environments(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    let listed = interp.environment_list()?;
    let table = hash::new_string_table(interp)?;
    interp.roots.activity_mut().push_temp(table);
    for (name, object) in listed {
        hash::native_put(interp, table, &name, object)?;
    }
    Ok(Some(table))
}

/// `cmdhandler_handler(name)`: who handles environment `name` now, or `.nil`.
pub(super) fn handler(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = string_argument(interp, args, 0)?;
    or_nil(interp.environment_handler(&name)?)
}

/// `cmdhandler_handlers(name)`: everything registered for `name`, newest first.
pub(super) fn handlers(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = string_argument(interp, args, 0)?;
    let objects: Vec<Option<ObjRef>> = interp
        .environment_handlers(&name)?
        .into_iter()
        .map(Some)
        .collect();
    Ok(Some(Surface::new_array(interp, &objects)))
}

/// `cmdhandler_register(name, handler)`: the object of the handler covered,
/// or `.nil`.
pub(super) fn register(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = string_argument(interp, args, 0)?;
    let handler = object_argument(args, 1)?;
    or_nil(interp.register_environment(&name, handler)?)
}

/// `cmdhandler_deregister(name)`: the object of the handler removed, or
/// `.nil` where there was none.
pub(super) fn deregister(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = string_argument(interp, args, 0)?;
    or_nil(interp.deregister_environment(&name)?)
}

/// `cmdcontext_isRedirected(which)`: by its first letter, `Input`, `Output`,
/// `Error` or `Same`. The checks run in the order of
/// `r[class.commandcontext.isredirected]`: `which` present (88.901), a string
/// (88.909), the argument count (88.922), then the letter (93.914).
pub(super) fn is_redirected(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let which = object_argument(args, 0)?;
    // An instance of a subclass of `String` is read by its own characters
    // (spec: class.commandcontext.deviation.109); any other object is asked
    // for the string `request('STRING')` answers.
    let which = match subclass_text(interp, which) {
        Some(text) => text.to_vec(),
        None => {
            let string = required_string_argument(interp, which, 1)?;
            interp.string_value_text(string)?
        }
    };
    if args.len() > 1 {
        return Err(Raised::too_many_external_arguments(1).into());
    }
    let at = live(interp, receiver)?;
    let [input, output, error, same] = interp.command_redirects(at);
    let answer = match which.first().map(u8::to_ascii_uppercase) {
        Some(b'I') => input,
        Some(b'O') => output,
        Some(b'E') => error,
        Some(b'S') => same,
        _ => {
            return Err(Raised::method_argument_not_in_list(
                1,
                "Input, Output, Error, or Same",
                &which,
            )
            .into());
        }
    };
    flag(interp, answer)
}

/// `cmdcontext_isValid`: `1` until the context's command has ended, then `0`.
pub(super) fn is_valid(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    let cself = cself_of(interp, receiver);
    let running = interp.command_running(cself);
    flag(interp, running)
}

/// `cmdcontext_check`: nothing, or the live-state check's 98.954.
pub(super) fn check(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    live(interp, receiver)?;
    Ok(Some(interp.text(b"0")))
}

/// Argument 1, the name of a variable (`class.commandcontext.name`), or 93.985 for a text that is
/// none.
fn variable_name(interp: &mut Interp, args: &[Option<ObjRef>]) -> Result<Vec<u8>, Failure> {
    let name = string_argument(interp, args, 0)?;
    match classify(&name.to_ascii_uppercase()) {
        SymbolKind::Name | SymbolKind::Stem | SymbolKind::CompoundName => Ok(name),
        _ => Err(Raised::invalid_variable_name(&name).into()),
    }
}

/// Runs `body` with the code that sent the receiver's command as the running one, so that `body`
/// works on that code's variables.
fn in_sender<R>(
    interp: &mut Interp,
    receiver: ObjRef,
    body: impl FnOnce(&mut Interp) -> R,
) -> Result<R, Failure> {
    let at = live(interp, receiver)?;
    let sender = interp.command_issuer(at);
    interp
        .in_activation(sender, body)
        .ok_or_else(|| Raised::command_context_unusable(COMMAND_ENDED).into())
}

/// `!getvar(name)`: the object that the caller's variable holds, or `.nil` where it has no value.
pub(super) fn get_var(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = variable_name(interp, args)?;
    or_nil(in_sender(interp, receiver, |interp| {
        interp.context_variable(&name)
    })?)
}

/// `!hasvar(name)`: whether the caller's variable has a value (`class.commandcontext.hasvar`).
pub(super) fn has_var(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = variable_name(interp, args)?;
    let value = in_sender(interp, receiver, |interp| interp.context_variable(&name))?;
    flag(interp, value.is_some())
}

/// `!setvar(name, value)`: assigns the caller's variable (`class.commandcontext.setvar`). Answers
/// nothing.
pub(super) fn set_var(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = variable_name(interp, args)?;
    let value = object_argument(args, 1)?;
    in_sender(interp, receiver, |interp| {
        interp.set_context_variable(&name, value);
    })?;
    Ok(None)
}

/// `!dropvar(name)`: drops the caller's variable (`class.commandcontext.dropvar`). Answers nothing.
pub(super) fn drop_var(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let name = variable_name(interp, args)?;
    in_sender(interp, receiver, |interp| {
        interp.drop_context_variable(&name);
    })?;
    Ok(None)
}

/// `variables`: a new directory of the caller's variables (`class.commandcontext.variables`).
pub(super) fn variables(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    in_sender(interp, receiver, |interp| local_variables(interp, 0))?.map(Some)
}

/// `cmdcontext_forward(target, command)`: runs `command` in the
/// native handler behind `target`, with the sending program's variables and
/// redirection. A condition it raises is kept in the context's `PENDING`.
/// Answers `RC`.
pub(super) fn forward(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let target = object_argument(args, 0)?;
    let command = string_argument(interp, args, 1)?;
    let at = live(interp, receiver)?;
    let (kind, name) = interp.native_handler_of(target)?;
    let (rc, pending) = interp.forward_command(at, kind, &name, &command)?;
    if let Some(pending) = pending {
        let class = interp
            .rexx_package_class(b"COMMANDCONTEXT")
            .ok_or_else(|| Loud::missing_rexx_class("CommandContext"))?;
        let items: Vec<Option<ObjRef>> = pending.into_iter().map(Some).collect();
        let array = Surface::new_array(interp, &items);
        interp.roots.activity_mut().push_temp(array);
        let owner = interp.pool_owner(receiver)?;
        interp.set_pool_variable(owner, class, b"PENDING", array);
    }
    Ok(Some(rc))
}

/// The count's string value, including the STRING fallback
/// (`r[conv.string.answer]`).
pub(super) fn count_value(
    interp: &mut Interp,
    _cleared: Cleared,
    _receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let count = object_argument(args, 0)?;
    Ok(Some(interp.required_string_value(count)?))
}

/// `cmdcontext_lineIn`: reads a line of the command's input, or answers `.nil`
/// when none is left.
pub(super) fn line_in(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    let at = live(interp, receiver)?;
    match interp.command_read_line(at)? {
        Some(line) => Ok(Some(interp.text(&line))),
        None => Ok(Some(ObjRef::NIL)),
    }
}

/// `cmdcontext_write(stream, line)`: writes `line` where the command's output
/// goes (`O`), or its error output (`E`).
pub(super) fn write(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    args: &[Option<ObjRef>],
) -> Answer {
    let stream = string_argument(interp, args, 0)?;
    let line = string_argument(interp, args, 1)?;
    live(interp, receiver)?;
    let error = matches!(stream.first(), Some(b'E' | b'e'));
    if let Some(cself) = cself_of(interp, receiver) {
        interp.command_write_lines(cself, error, vec![line])?;
    }
    Ok(None)
}

/// `cmdnative_kind`: `SUBCOM`, `DIRECT` or `REDIRECTING`.
pub(super) fn kind(
    interp: &mut Interp,
    _cleared: Cleared,
    receiver: ObjRef,
    _args: &[Option<ObjRef>],
) -> Answer {
    let (kind, _) = interp.native_handler_of(receiver)?;
    Ok(Some(interp.text(kind.kind_name().as_bytes())))
}

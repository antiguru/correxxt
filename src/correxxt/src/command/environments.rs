//! The command environments of this interpreter as the `.CommandHandler`
//! classes see them: handlers written in Rexx (`.CommandHandler~register`),
//! stacked over the native ones they cover, every environment as an object,
//! and the `.CommandContext` a handler written in Rexx is handed.

use std::rc::Rc;

use correxxt_api::load::{ClassicEntry, CommandHandler};
use correxxt_api::redirect::Redirector;
use correxxt_core::ObjRef;
use rustc_hash::FxHashMap;

use super::{
    Block, Child, CommandOutcome, Handler, HandlerCondition, NOT_REGISTERED, ReturnStatus,
    Supplied, handler_for, run_internally, start, whole_value,
};
use crate::activation::ActivationId;
use crate::error::{Failure, Raised};
use crate::extensions::EnvironmentBody;
use crate::redirect::{IoContext, split_lines};
use crate::scheduler::ActivityId;
use crate::{Interp, Loud};

/// The names of the built-in handler, each an environment of its own.
#[cfg(unix)]
const SYSTEM_NAMES: &[&[u8]] = &[
    b"SH", b"", b"COMMAND", b"SYSTEM", b"KSH", b"CSH", b"BSH", b"BASH", b"TCSH", b"ZSH", b"PATH",
];

#[cfg(windows)]
const SYSTEM_NAMES: &[&[u8]] = &[b"CMD", b"", b"COMMAND", b"SYSTEM", b"PATH"];

/// A native command handler: what a `CommandHandler` holds for every handler
/// type but `REXX_OBJECT`.
#[derive(Clone)]
pub(crate) enum NativeKind {
    /// The built-in handler under one of [`SYSTEM_NAMES`]: `ioCommandHandler`,
    /// a `REDIRECTING` one.
    System(Handler),
    /// One an extension registered (`AddCommandEnvironment`), `DIRECT` or
    /// `REDIRECTING`.
    Registered(Rc<CommandHandler>),
    /// A classic subcommand handler (`REGISTERED_NAME`).
    Classic(ClassicEntry),
    /// One of a library this crate runs in Rust, whose own is a classic one.
    Library(EnvironmentBody),
    /// A [`NativeKind::Registered`] whose library has closed, which no
    /// command reaches any more.
    Closed,
}

impl NativeKind {
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            NativeKind::System(_) => "REDIRECTING",
            NativeKind::Registered(handler) if handler.redirects() => "REDIRECTING",
            NativeKind::Registered(_) => "DIRECT",
            NativeKind::Classic(_) | NativeKind::Library(_) => "SUBCOM",
            NativeKind::Closed => "UNRESOLVED",
        }
    }
}

/// The `.NativeCommandHandler` variable holding the index of the native
/// handler an object stands for.
pub(crate) const NATIVE_AT: &[u8] = b"NATIVE_AT";

/// One native handler, with the `.NativeCommandHandler` that stands for it,
/// made once and kept, so one native handler is always one object.
struct NativeEnvironment {
    kind: NativeKind,
    /// The upper-cased name it was registered under, which a forward hands it
    /// as its address.
    name: Vec<u8>,
    object: Option<ObjRef>,
}

/// One handler of an environment's stack.
#[derive(Copy, Clone)]
enum Entry {
    /// A handler object written in Rexx.
    Rexx(ObjRef),
    /// An index into [`Environments::natives`].
    Native(usize),
    /// The marker a classic subcommand handler's `deregister` leaves alone on
    /// its stack, which keeps the API service from bringing it back in this
    /// instance.
    Unresolved,
}

/// The handler in use on `stack`.
fn in_use(stack: &[Entry]) -> Option<Entry> {
    stack
        .last()
        .copied()
        .filter(|entry| !matches!(entry, Entry::Unresolved))
}

/// The `ADDRESS ... WITH` redirection of a command a handler written in Rexx
/// runs (`CommandIOContext`): the input lines, read one at a time, and the
/// lines written, which reach their targets when the command returns.
struct CommandIo {
    context: Rc<IoContext>,
    input: Option<Vec<Vec<u8>>>,
    next: usize,
    out: Vec<Vec<u8>>,
    err: Vec<Vec<u8>>,
}

/// The command state: what a `.CommandContext` reaches while its command runs,
/// found by the object its `CSELF` holds.
struct CommandState {
    cself: ObjRef,
    activity: ActivityId,
    activation: ActivationId,
    /// The `INTERPRET` depth of the clause that issued the command, at which
    /// a halt the command's wait ends is queued for `activation`.
    fragment_depth: usize,
    io: Option<CommandIo>,
}

/// What an environment name resolves to for a command.
pub(crate) enum Resolved {
    /// A handler object written in Rexx.
    Rexx(ObjRef),
    Native(NativeKind),
    /// Nothing, a name `.CommandHandler~deregister` took the last handler
    /// from included.
    Unknown,
}

/// The instance's command environments beyond the native table.
#[derive(Default)]
pub(crate) struct Environments {
    /// Each name whose handlers `.CommandHandler` has touched, the one in use
    /// last. An empty stack is a name `deregister` took out of the table, which
    /// only a classic subcommand handler answers again.
    stacks: FxHashMap<Box<[u8]>, Vec<Entry>>,
    natives: Vec<NativeEnvironment>,
    /// The environments of the libraries this crate runs in Rust that are
    /// loaded, by upper-cased name.
    library: FxHashMap<&'static [u8], EnvironmentBody>,
    /// The files of the `HostEmu` environment.
    pub(crate) hostemu_files: crate::builtin::hostemu::OpenFiles,
    /// The commands handlers written in Rexx are running, innermost last.
    states: Vec<CommandState>,
}

impl Environments {
    /// Every object the table holds: the handlers, the native handlers'
    /// objects, and each running command's `CSELF` and redirection targets.
    pub(crate) fn object_roots(&self, out: &mut Vec<ObjRef>) {
        for stack in self.stacks.values() {
            out.extend(stack.iter().filter_map(|entry| match entry {
                Entry::Rexx(object) => Some(*object),
                Entry::Native(_) | Entry::Unresolved => None,
            }));
        }
        out.extend(self.natives.iter().filter_map(|native| native.object));
        for state in &self.states {
            out.push(state.cself);
            if let Some(io) = &state.io {
                io.context.object_roots(out);
            }
        }
    }

    /// Makes the environment of a library this crate runs in Rust known.
    pub(crate) fn add_library(&mut self, upper: &'static [u8], body: EnvironmentBody) {
        self.library.insert(upper, body);
    }

    /// Takes every handler an extension registered out of use, as the first
    /// library close empties the native table.
    pub(crate) fn close_registered(&mut self) {
        for native in &mut self.natives {
            if matches!(native.kind, NativeKind::Registered(_)) {
                native.kind = NativeKind::Closed;
            }
        }
    }

    /// `AddCommandEnvironment`'s `put`: the new handler replaces whatever
    /// stack the name had.
    pub(crate) fn replace(&mut self, upper: &[u8]) {
        self.stacks.remove(upper);
    }

    /// The running command whose `.CommandContext` holds `cself`.
    fn state_of(&self, cself: ObjRef) -> Option<usize> {
        self.states.iter().position(|state| state.cself == cself)
    }

    /// The redirection of the running command whose context holds `cself`,
    /// looked up by it because the commands of other activities, begun and
    /// ended while this one's waits, move its place in the list.
    fn io_of(&mut self, cself: ObjRef) -> Option<&mut CommandIo> {
        let at = self.state_of(cself)?;
        self.states[at].io.as_mut()
    }

    /// The native handler `object` stands for.
    fn native_of(&self, object: ObjRef) -> Option<usize> {
        self.natives
            .iter()
            .position(|native| native.object == Some(object))
    }
}

/// The insert of 98.954 for a context whose command has ended.
pub(crate) const COMMAND_ENDED: &str = "after its command has ended";

/// `liveState`'s refusal of a context whose command has ended.
fn ended() -> Failure {
    Raised::command_context_unusable(COMMAND_ENDED).into()
}

impl Interp {
    /// The native handler `resolveCommandHandler` finds for `environment`
    /// with nothing stacked under its name: an extension's, the built-in
    /// one's, or a classic subcommand handler.
    fn native_environment(&mut self, environment: &[u8]) -> Option<NativeKind> {
        let upper = environment.to_ascii_uppercase();
        if let Some(handler) = self.command_handlers.get(upper.as_slice()) {
            return Some(NativeKind::Registered(Rc::clone(handler)));
        }
        if let Some(handler) = handler_for(&upper) {
            return Some(NativeKind::System(handler));
        }
        if let Some(body) = self.environments.library.get(upper.as_slice()) {
            return Some(NativeKind::Library(*body));
        }
        self.classic_subcom(environment).map(NativeKind::Classic)
    }

    /// Takes the command handlers extensions registered out of use where a
    /// library this interpreter holds has closed since, at the end of
    /// another instance that was the last of its round, as that instance's
    /// own close takes its handlers out of use (`r[native.loading.again]`).
    fn close_handlers_of_a_closed_round(&mut self) {
        if self.libraries.first_closed() {
            self.command_handlers.clear();
            self.environments.close_registered();
        }
    }

    /// What a command to `environment` runs.
    pub(crate) fn resolve_environment(&mut self, environment: &[u8]) -> Resolved {
        self.close_handlers_of_a_closed_round();
        let upper = environment.to_ascii_uppercase();
        if let Some(stack) = self.environments.stacks.get(upper.as_slice()) {
            return match stack.last() {
                None => match self.classic_subcom(environment) {
                    Some(entry) => Resolved::Native(NativeKind::Classic(entry)),
                    None => Resolved::Unknown,
                },
                Some(Entry::Unresolved) => Resolved::Unknown,
                Some(Entry::Rexx(object)) => Resolved::Rexx(*object),
                Some(Entry::Native(at)) => {
                    Resolved::Native(self.environments.natives[*at].kind.clone())
                }
            };
        }
        match self.native_environment(environment) {
            Some(kind) => Resolved::Native(kind),
            None => Resolved::Unknown,
        }
    }

    /// The handler in use under `environment`, its native one entered on a
    /// stack of the name's own first, so that it stays one object; `None`
    /// for a name nothing answers.
    fn environment_in_use(&mut self, environment: &[u8]) -> Option<Entry> {
        self.close_handlers_of_a_closed_round();
        let upper: Box<[u8]> = environment.to_ascii_uppercase().into();
        let native = match self.environments.stacks.get(&upper) {
            None => Some(self.native_environment(environment)?),
            // Out of the table: only the API service can answer it again.
            Some(stack) if stack.is_empty() => {
                Some(NativeKind::Classic(self.classic_subcom(environment)?))
            }
            Some(_) => None,
        };
        if let Some(kind) = native {
            let at = self.add_native(kind, &upper);
            self.environments
                .stacks
                .insert(upper.clone(), vec![Entry::Native(at)]);
        }
        in_use(self.environments.stacks.get(&upper)?)
    }

    fn add_native(&mut self, kind: NativeKind, upper: &[u8]) -> usize {
        self.environments.natives.push(NativeEnvironment {
            kind,
            name: upper.to_vec(),
            object: None,
        });
        self.environments.natives.len() - 1
    }

    /// the handler object, or the native handler's `.NativeCommandHandler`,
    /// made on first use with `NAME` set and kept.
    fn entry_object(&mut self, entry: Entry) -> Result<ObjRef, Failure> {
        let at = match entry {
            Entry::Rexx(object) => return Ok(object),
            Entry::Native(at) => at,
            Entry::Unresolved => return Ok(ObjRef::NIL),
        };
        if let Some(object) = self.environments.natives[at].object {
            return Ok(object);
        }
        let name = self.environments.natives[at].name.clone();
        let object = self.native_handler_object(&name, at)?;
        self.environments.natives[at].object = Some(object);
        Ok(object)
    }

    /// `.CommandHandler~handler(name)`: the object of the handler in use, or
    /// `None`.
    pub(crate) fn environment_handler(
        &mut self,
        environment: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        match self.environment_in_use(environment) {
            Some(entry) => self.entry_object(entry).map(Some),
            None => Ok(None),
        }
    }

    /// the objects of the handlers under `environment`, the one in use first.
    pub(crate) fn environment_handlers(
        &mut self,
        environment: &[u8],
    ) -> Result<Vec<ObjRef>, Failure> {
        let entries: Vec<Entry> = match self.environment_in_use(environment) {
            Some(_) => self.environments.stacks[environment.to_ascii_uppercase().as_slice()]
                .iter()
                .rev()
                .copied()
                .collect(),
            None => Vec::new(),
        };
        let mut objects = Vec::with_capacity(entries.len());
        for entry in entries {
            let object = self.entry_object(entry)?;
            self.roots.activity_mut().push_temp(object);
            objects.push(object);
        }
        Ok(objects)
    }

    /// Each environment name this instance knows with the object of its
    /// handler in use.
    pub(crate) fn environment_list(&mut self) -> Result<Vec<(Vec<u8>, ObjRef)>, Failure> {
        let mut names: Vec<Vec<u8>> = SYSTEM_NAMES.iter().map(|name| name.to_vec()).collect();
        names.extend(self.command_handlers.keys().map(|name| name.to_vec()));
        names.extend(self.classic_subcoms.keys().cloned());
        names.extend(self.environments.library.keys().map(|name| name.to_vec()));
        names.extend(self.environments.stacks.keys().map(|name| name.to_vec()));
        names.sort();
        names.dedup();
        let mut listed = Vec::new();
        for name in names {
            if let Some(object) = self.environment_handler(&name)? {
                self.roots.activity_mut().push_temp(object);
                listed.push((name, object));
            }
        }
        Ok(listed)
    }

    /// Registering a Rexx-object handler: `handler` covers the handler in use
    /// under `environment`, whose object this answers.
    pub(crate) fn register_environment(
        &mut self,
        environment: &[u8],
        handler: ObjRef,
    ) -> Result<Option<ObjRef>, Failure> {
        let covered = match self.environment_in_use(environment) {
            Some(entry) => Some(self.entry_object(entry)?),
            None => None,
        };
        let upper: Box<[u8]> = environment.to_ascii_uppercase().into();
        let stack = self.environments.stacks.entry(upper).or_default();
        // The new handler replaces an `UNRESOLVED` marker.
        stack.retain(|entry| !matches!(entry, Entry::Unresolved));
        stack.push(Entry::Rexx(handler));
        Ok(covered)
    }

    /// An extension's handler covers the one in use, as `register` covers it.
    pub(crate) fn stack_native_environment(&mut self, environment: &[u8], handler: CommandHandler) {
        let upper = environment.to_ascii_uppercase();
        let at = self.add_native(NativeKind::Registered(Rc::new(handler)), &upper);
        let _ = self.environment_in_use(environment);
        let stack = self.environments.stacks.entry(upper.into()).or_default();
        stack.retain(|entry| !matches!(entry, Entry::Unresolved));
        stack.push(Entry::Native(at));
    }

    /// Takes the handler in use off `environment`, uncovering the one it
    /// covered, and answers its object. A native one taken off the last
    /// leaves the name unknown for good.
    pub(crate) fn deregister_environment(
        &mut self,
        environment: &[u8],
    ) -> Result<Option<ObjRef>, Failure> {
        let Some(entry) = self.environment_in_use(environment) else {
            return Ok(None);
        };
        let removed = self.entry_object(entry)?;
        let classic = match entry {
            Entry::Native(at) => {
                matches!(self.environments.natives[at].kind, NativeKind::Classic(_))
            }
            Entry::Rexx(_) | Entry::Unresolved => false,
        };
        let upper = environment.to_ascii_uppercase();
        if let Some(stack) = self.environments.stacks.get_mut(upper.as_slice()) {
            stack.pop();
            if stack.is_empty() && classic {
                stack.push(Entry::Unresolved);
            }
        }
        Ok(Some(removed))
    }

    /// The native handler `object` stands for, its kind and its name, or
    /// 98.907 for any other object.
    pub(crate) fn native_handler_of(
        &mut self,
        object: ObjRef,
    ) -> Result<(NativeKind, Vec<u8>), Failure> {
        let found = match self.environments.native_of(object) {
            Some(at) => Some(at),
            None => self.copied_native_of(object),
        };
        match found {
            Some(at) => {
                let native = &self.environments.natives[at];
                Ok((native.kind.clone(), native.name.clone()))
            }
            None => Err(Raised::receiver_kind("NativeCommandHandler").into()),
        }
    }

    /// The native handler a copy of a `.NativeCommandHandler` stands for,
    /// which the copy's variables name.
    fn copied_native_of(&mut self, object: ObjRef) -> Option<usize> {
        let class = self.rexx_package_class(b"NATIVECOMMANDHANDLER")?;
        let index = self.pools_of(object)?.get(class, NATIVE_AT)?;
        let text = self.default_string_value_text(index);
        let at: usize = std::str::from_utf8(&text).ok()?.parse().ok()?;
        (at < self.environments.natives.len()).then_some(at)
    }

    /// The running command whose context holds `cself`, or 98.954 once it has
    /// ended or from another activity.
    pub(crate) fn live_command(&self, cself: Option<ObjRef>) -> Result<usize, Failure> {
        let at = cself
            .and_then(|cself| self.environments.state_of(cself))
            .ok_or_else(ended)?;
        if self.environments.states[at].activity != self.running_activity() {
            return Err(
                Raised::command_context_unusable("on a thread other than its command's").into(),
            );
        }
        Ok(at)
    }

    /// Whether the command whose context holds `cself` is running
    /// (`cmdcontext_isValid`).
    pub(crate) fn command_running(&self, cself: Option<ObjRef>) -> bool {
        cself.is_some_and(|cself| self.environments.state_of(cself).is_some())
    }

    /// The activation that issued the running command `at`.
    pub(crate) fn command_issuer(&self, at: usize) -> ActivationId {
        self.environments.states[at].activation
    }

    /// Runs `body` with a halt asked of this activity queued for `owner`, the
    /// clause that issued a command and its `INTERPRET` depth, rather than for
    /// the method written in Rexx that hands the command to a handler and that
    /// `body` runs ([`crate::activity::Activity::halt_owner`]).
    pub(crate) fn halts_owned_by<R>(
        &mut self,
        owner: (ActivationId, usize),
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved = self.activity.halt_owner.replace(owner);
        let ran = body(self);
        self.activity.halt_owner = saved;
        ran
    }

    /// `isRedirected(which)`: input, output, error, and both outputs on one
    /// target.
    pub(crate) fn command_redirects(&self, at: usize) -> [bool; 4] {
        match &self.environments.states[at].io {
            None => [false; 4],
            Some(io) => [
                io.input.is_some(),
                io.context.redirects_output(),
                io.context.redirects_error(),
                io.context.shares_one_target(),
            ],
        }
    }

    /// The next line of the running command `at`'s input, or `None` at its
    /// end or with none.
    pub(crate) fn command_read_line(&mut self, at: usize) -> Option<Vec<u8>> {
        let io = self.environments.states[at].io.as_mut()?;
        let line = io.input.as_ref()?.get(io.next)?.clone();
        io.next += 1;
        Some(line)
    }

    /// `writeOutput` and `writeError`: one line for the running command
    /// `at`'s output or error, an error line going to the output where both
    /// share one target. Nothing where that stream is not redirected.
    pub(crate) fn command_write_line(&mut self, at: usize, error: bool, line: Vec<u8>) {
        let Some(io) = self.environments.states[at].io.as_mut() else {
            return;
        };
        let shared = io.context.shares_one_target();
        if error && !shared {
            if io.context.redirects_error() {
                io.err.push(line);
            }
        } else if (!error && io.context.redirects_output()) || (error && shared) {
            io.out.push(line);
        }
    }

    /// `handler~command(command, caller)`, on this activity, with a fresh
    /// `.CommandContext` as `caller`. Its answer is `RC`; a condition it asked
    /// for with `caller~raise` is raised at the command's clause, a `SYNTAX`
    /// one without the handler's frames and a `HALT` one as a halt of the
    /// issuing activation. A condition raised inside the handler reaches the
    /// caller as it is, once the whole lines the command wrote are written; a
    /// part line left by `charOut` is not.
    pub(super) fn run_rexx_command(
        &mut self,
        handler: ObjRef,
        environment: &[u8],
        command: &[u8],
        io: Option<&Rc<IoContext>>,
    ) -> Result<CommandOutcome, Failure> {
        let class = self
            .rexx_package_class(b"COMMANDCONTEXT")
            .ok_or_else(|| Loud::missing_rexx_class("CommandContext"))?;
        // Any object of its own identity: the context's `CSELF`.
        let cself = crate::dispatch::new_identity(self);
        self.roots.activity_mut().push_temp(cself);
        let address = self.text(environment);
        self.roots.activity_mut().push_temp(address);
        let issued = self.text(command);
        self.roots.activity_mut().push_temp(issued);
        let caller = self.caller();
        // The methods of the context are written in Rexx, and a halt asked
        // for while one runs is the issuing code's, as the handler's own
        // clauses are not running (`r[class.nativecommandhandler.command.halt]`).
        let issuer = (self.activation().id, self.activity.fragment_depth);
        let context = self
            .halts_owned_by(issuer, |interp| {
                interp.send_message(class, b"NEW", None, &[Some(cself), Some(address)], caller)
            })?
            .unwrap_or(ObjRef::NIL);
        self.roots.activity_mut().push_temp(context);
        if let Some(io) = io {
            io.begin(self)?;
        }
        self.environments.states.push(CommandState {
            cself,
            activity: self.running_activity(),
            activation: issuer.0,
            fragment_depth: issuer.1,
            io: io.map(|io| CommandIo {
                context: Rc::clone(io),
                input: io.input_lines(),
                next: 0,
                out: Vec::new(),
                err: Vec::new(),
            }),
        });
        let answered = self
            .send_message(
                handler,
                b"COMMAND",
                None,
                &[Some(issued), Some(context)],
                caller,
            )
            .and_then(|answer| {
                if let Some(answer) = answer {
                    self.roots.activity_mut().push_temp(answer);
                }
                // What the output streams' `charout` left, while still valid.
                self.halts_owned_by(issuer, |interp| {
                    interp.send_message(context, b"FINISH", None, &[], caller)
                })
                .map(|_| answer)
            });
        // The context is dead from here on, whatever the handler did.
        let state = self
            .environments
            .state_of(cself)
            .map(|at| self.environments.states.remove(at));
        let written = state.and_then(|state| state.io);
        let answer = match answered {
            Ok(answer) => answer,
            // The lines the command wrote before the condition reach their
            // targets, and then the condition is raised, unless a target
            // raises one of its own (`r[class.commandhandler.conditions.redirected]`).
            Err(failure @ Failure::Raised(_)) => {
                let mut held = Some(failure);
                if let Some(written) = written {
                    self.write_holding_last(&mut held, |interp| {
                        written
                            .context
                            .finish_lines(interp, &written.out, &written.err)
                    })?;
                }
                return Err(held.expect("a held condition is only ever replaced"));
            }
            Err(failure) => return Err(failure),
        };
        if let Some(written) = written {
            written
                .context
                .finish_lines(self, &written.out, &written.err)?;
        }
        let pending = self
            .halts_owned_by(issuer, |interp| {
                interp.send_message(context, b"PENDING", None, &[], caller)
            })?
            .and_then(|pending| self.array_slots_of(pending));
        match pending {
            Some(request) => self.pending_command_condition(command, &request),
            None => {
                let object = match answer {
                    Some(value) => value,
                    None => self.counted(0),
                };
                self.supplied_outcome(object, None)
            }
        }
    }

    /// The condition a handler written in Rexx asked for, `[name, rc,
    /// description, additional]`.
    fn pending_command_condition(
        &mut self,
        command: &[u8],
        request: &[Option<ObjRef>],
    ) -> Result<CommandOutcome, Failure> {
        let item = |at: usize| {
            request
                .get(at)
                .copied()
                .flatten()
                .filter(|item| *item != ObjRef::NIL)
        };
        let name = match item(0) {
            Some(name) => self.string_value_text(name)?.to_ascii_uppercase(),
            None => Vec::new(),
        };
        let rc = item(1).unwrap_or(ObjRef::NIL);
        let additional = item(3);
        if name == b"SYNTAX" {
            // Raised here, at the caller's clause, with no frame of the
            // handler's; `rc` is the error number, major * 1000 + minor.
            let code = self.string_value_text(rc)?;
            let code = std::str::from_utf8(&code)
                .ok()
                .and_then(|code| code.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let texts = additional
                .and_then(|array| self.array_slots_of(array))
                .unwrap_or_default()
                .into_iter()
                .map(|slot| {
                    slot.map(|object| self.unsent_string_value_text(object))
                        .unwrap_or_default()
                })
                .collect();
            let raised = crate::run::raised_for_code(code, texts);
            // An unknown code raises 98.941 with its own ADDITIONAL array.
            let unknown_code = (raised.number, raised.sub) == (98, 941) && code != 98_941;
            if additional.is_some() && !unknown_code {
                self.activity.pending_additional = additional;
            }
            return Err(raised.into());
        }
        let (text, description_is_nil) = match item(2) {
            // A `String` subclass instance is read by its own characters
            // (spec: class.commandcontext.deviation.109); any other object
            // by its string value, not named as a message insert names it.
            Some(description) if crate::dispatch::subclass_text(self, description).is_some() => {
                (self.string_value_text(description)?, false)
            }
            Some(description) => {
                let value = self.required_string_value(description)?;
                (self.string_value_text(value)?, value == ObjRef::NIL)
            }
            None => (command.to_vec(), false),
        };
        if name == b"HALT" {
            // Given back as a HALT, seen at the end of the clause as a
            // Ctrl-C is.
            self.request_running_halt(text, description_is_nil);
            return self.supplied_outcome(rc, None);
        }
        let condition = HandlerCondition {
            name,
            description: Some(text),
            description_is_nil,
            additional,
            result: Some(rc),
            rc: None,
            entries: None,
            result_entry: false,
        };
        self.supplied_outcome(rc, Some(Box::new(condition)))
    }

    /// The outcome of a command whose `RC` is `object`, raising `condition`
    /// where there is one.
    fn supplied_outcome(
        &mut self,
        object: ObjRef,
        condition: Option<Box<HandlerCondition>>,
    ) -> Result<CommandOutcome, Failure> {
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
            raised_before_return: false,
        })
    }

    /// The running command `at` sent to the native handler `kind` registered
    /// under `name`, with the redirection the handler written in Rexx was
    /// given, already begun and written back by it. Answers `RC` and the
    /// condition the native handler raised as `[name, rc, description,
    /// additional]`, or `None`.
    pub(crate) fn forward_command(
        &mut self,
        at: usize,
        kind: NativeKind,
        name: &[u8],
        command: &[u8],
    ) -> Result<(ObjRef, Option<[ObjRef; 4]>), Failure> {
        // A halt asked for while the clause of `NativeCommandHandler`'s
        // `command` that forwards the command runs, which ends the wait as it
        // ends a direct command's, is the code's that issued the command, as
        // for a command it issues directly; the handler goes on
        // (`r[class.nativecommandhandler.command.halt]`). Nothing takes it
        // before the forward returns: the method written in Rexx reaches no
        // clause boundary meanwhile.
        // The issuer is read before the forward, while `at` still names this
        // command's state: another activity's command can end meanwhile and
        // take its state out of the table.
        let forwarding = self.activation().id;
        let depth = self.activity.fragment_depth;
        let state = &self.environments.states[at];
        let issuer = (state.activity == self.running_activity())
            .then_some((state.activation, state.fragment_depth));
        let outcome = self.forwarded_outcome(at, kind, name, command);
        if let Some(issuer) = issuer
            && let Some(pending) = self.activity.pending_traps.iter_mut().find(|pending| {
                pending.request
                    && pending.activation == forwarding
                    && pending.fragment_depth == depth
            })
        {
            pending.activation = issuer.0;
            pending.fragment_depth = issuer.1;
        }
        let outcome = outcome?;
        let result = match &outcome.supplied {
            Some(supplied) => supplied.object,
            None => self.text(outcome.rc.to_string().as_bytes()),
        };
        self.roots.activity_mut().push_temp(result);
        let pending = match (&outcome.condition, outcome.status.condition()) {
            (Some(held), _) => Some((
                held.name.clone(),
                held.result.unwrap_or(result),
                held.description.clone(),
                held.additional,
            )),
            (None, Some(condition)) => Some((
                condition.as_bytes().to_vec(),
                result,
                Some(command.to_vec()),
                None,
            )),
            (None, None) => None,
        };
        let Some((condition, rc, description, additional)) = pending else {
            return Ok((result, None));
        };
        let condition = self.text(&condition);
        self.roots.activity_mut().push_temp(condition);
        let description = match description {
            Some(text) => self.text(&text),
            None => ObjRef::NIL,
        };
        self.roots.activity_mut().push_temp(description);
        Ok((
            rc,
            Some([
                condition,
                rc,
                description,
                additional.unwrap_or(ObjRef::NIL),
            ]),
        ))
    }

    /// The outcome of forwarding the running command `at`.
    fn forwarded_outcome(
        &mut self,
        at: usize,
        kind: NativeKind,
        name: &[u8],
        command: &[u8],
    ) -> Result<CommandOutcome, Failure> {
        let cself = self.environments.states[at].cself;
        let io = self.environments.states[at]
            .io
            .as_ref()
            .map(|io| Rc::clone(&io.context));
        match kind {
            NativeKind::System(handler) => self.forward_to_system(cself, &handler, command, io),
            NativeKind::Registered(handler) => {
                if io.is_some() && !handler.redirects() {
                    return Err(Raised::redirection_not_supported(name).into());
                }
                let redirector = match &self.environments.states[at].io {
                    None => Redirector::unrequested(),
                    Some(io) => Redirector::new(
                        io.input
                            .as_ref()
                            .map(|lines| lines[io.next.min(lines.len())..].to_vec()),
                        io.context.redirects_output(),
                        io.context.redirects_error(),
                        io.context.shares_one_target(),
                    ),
                };
                let handled = self.run_command_handler(&handler, name, command, &redirector)?;
                let (out, err) = redirector.finish();
                if let Some(io) = self.environments.io_of(cself) {
                    io.out.extend(out);
                    io.err.extend(err);
                }
                self.registered_outcome(handled)
            }
            NativeKind::Classic(entry) => {
                self.run_classic_command(entry, name, command, io.is_some())
            }
            NativeKind::Library(body) => {
                self.run_library_command(body, name, command, io.is_some())
            }
            NativeKind::Closed => Ok(CommandOutcome::of_failure(NOT_REGISTERED)),
        }
    }

    /// A command of a library's environment that this crate runs in Rust. It
    /// takes no redirection, as a classic handler takes none.
    pub(super) fn run_library_command(
        &mut self,
        body: EnvironmentBody,
        environment: &[u8],
        command: &[u8],
        redirected: bool,
    ) -> Result<CommandOutcome, Failure> {
        if redirected {
            return Err(Raised::redirection_not_supported(environment).into());
        }
        body(self, command)
    }

    /// The built-in handler run for a forwarded command: a child waited for
    /// off the baton, as a command issued directly waits for its own, whose
    /// redirected streams become lines of the running command `cself`'s own.
    fn forward_to_system(
        &mut self,
        cself: ObjRef,
        handler: &Handler,
        command: &[u8],
        io: Option<Rc<IoContext>>,
    ) -> Result<CommandOutcome, Failure> {
        if io.is_none()
            && matches!(handler, Handler::Shell(_))
            && let Some(outcome) = run_internally(self, command)
        {
            return Ok(outcome);
        }
        self.share_session_queue()?;
        self.hand_over_output();
        let switch_mode = self.child_switch_mode();
        let redirects = [
            io.as_ref().is_some_and(|io| io.redirects_output()),
            io.as_ref().is_some_and(|io| io.redirects_error()),
        ];
        let waited = match start(self, handler, command, io.as_deref(), switch_mode)? {
            Child::Ran(waited) => waited,
            Child::Running {
                worker: Some(worker),
                running,
                input,
                merged,
            } => {
                let block = Block::new(running, input, merged, io.as_deref());
                self.wait_for_forwarded(block, worker, io)?
            }
            Child::Running {
                worker: None,
                running,
                input,
                merged,
            } => match self.sim_halt_ends_command(running) {
                Ok(halted) => halted,
                Err(running) => {
                    self.collect_on_baton(running, input, merged, [!redirects[0], !redirects[1]])?
                }
            },
        };
        self.adopt_input_offset();
        if let Some(io) = self.environments.io_of(cself) {
            if redirects[0] {
                io.out.extend(split_lines(&waited.out));
            }
            if redirects[1] && !io.context.shares_one_target() {
                io.err.extend(split_lines(&waited.err));
            }
        }
        if !redirects[0] {
            self.write_out(&waited.out);
        }
        if !redirects[1] {
            self.write_err(&waited.err);
        }
        Ok(CommandOutcome::of(waited.rc))
    }
}

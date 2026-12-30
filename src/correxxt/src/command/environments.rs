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
    Block, Child, CommandOutcome, Handler, HandlerCondition, ReturnStatus, Supplied, handler_for,
    run_internally, start, whole_value,
};
use crate::activation::ActivationId;
use crate::dispatch::{new_identity, subclass_text};
use crate::error::{Failure, Raised};
use crate::extensions::EnvironmentBody;
use crate::redirect::{IoContext, split_lines};
use crate::run::raised_for_code;
use crate::scheduler::ActivityId;
use crate::{Interp, Loud};

/// The names of the built-in handler, each an environment of its own.
#[cfg(not(windows))]
const SYSTEM_NAMES: &[&[u8]] = &[
    b"SH", b"", b"COMMAND", b"SYSTEM", b"KSH", b"CSH", b"BSH", b"BASH", b"TCSH", b"ZSH", b"PATH",
];

#[cfg(windows)]
const SYSTEM_NAMES: &[&[u8]] = &[b"CMD", b"", b"COMMAND", b"SYSTEM", b"PATH"];

/// A native command handler: what is held for every kind of
/// handler but one written in Rexx.
#[derive(Clone)]
pub(crate) enum NativeKind {
    System(Handler),
    /// One an extension registered (`AddCommandEnvironment`), `DIRECT` or
    /// `REDIRECTING`.
    Registered(Rc<CommandHandler>),
    /// A classic subcommand handler, registered by name.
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
    /// No handler, and none is asked of the API service: what is left when a
    /// classic subcommand handler that nothing else covers is deregistered, so
    /// that the name stays unknown to this interpreter.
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
/// runs, whose input lines are read one at a time and whose lines are written
/// as they come.
struct CommandIo {
    context: Rc<IoContext>,
    /// The lines for a target that is the input too, which are written when
    /// the command returns.
    out: Vec<Vec<u8>>,
    err: Vec<Vec<u8>>,
    /// The writes that a stream refused, told to the code that sent the
    /// command once it is over.
    refused: Vec<RefusedWrite>,
}

/// A write that a stream could not do, as its `NOTREADY` tells it.
pub(crate) struct RefusedWrite {
    /// The stream's name, the condition's `DESCRIPTION`.
    pub(crate) name: Vec<u8>,
    /// The stream object, its `ADDITIONAL`.
    pub(crate) stream: ObjRef,
    /// What the write answered, its `RESULT`.
    pub(crate) result: ObjRef,
}

/// A write of a handler's lines to their target that is running.
pub(crate) struct TargetWrite {
    /// The activation that a `NOTREADY` of the target's own `LINEOUT` is
    /// raised in.
    pub(crate) writer: ActivationId,
    pub(crate) refused: Vec<RefusedWrite>,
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

/// What a handler written in Rexx made of a command.
struct Handled {
    /// What its method answered.
    answer: Option<ObjRef>,
    /// The condition that it asked for: the name, the return code, the description and the
    /// additional object.
    asked: Option<Vec<Option<ObjRef>>>,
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
                for write in &io.refused {
                    out.extend([write.stream, write.result]);
                }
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

    /// Takes the command whose context holds `cself` off the running ones.
    fn end_command(&mut self, cself: ObjRef) -> Option<CommandState> {
        let at = self.state_of(cself)?;
        Some(self.states.remove(at))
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

fn ended() -> Failure {
    Raised::command_context_unusable(COMMAND_ENDED).into()
}

impl Interp {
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

    /// The answer of `.CommandHandler~handler(name)`: who handles the
    /// environment now, or `None`.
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

    pub(crate) fn command_redirects(&self, at: usize) -> [bool; 4] {
        match &self.environments.states[at].io {
            None => [false; 4],
            Some(io) => [
                io.context.redirects_input(),
                io.context.redirects_output(),
                io.context.redirects_error(),
                io.context.shares_one_target(),
            ],
        }
    }

    /// The next line of the running command `at`'s input, or `None` at its
    /// end or with none.
    pub(crate) fn command_read_line(&self, at: usize) -> Option<Vec<u8>> {
        self.environments.states[at]
            .io
            .as_ref()?
            .context
            .read_line()
    }

    /// Writes `lines` to the output, or the error where `error` says so, of
    /// the running command whose `CSELF` is `cself`, as
    /// `class.commandoutput.written` says.
    ///
    /// The target's own method runs as one that the running native method
    /// calls: a `SYNTAX` that it raises leaves that method, and no trap takes
    /// another condition of its `RAISE`. A `NOTREADY` of a stream's own write
    /// is kept for the code that sent the command.
    pub(crate) fn command_write_lines(
        &mut self,
        cself: ObjRef,
        error: bool,
        lines: Vec<Vec<u8>>,
    ) -> Result<(), Failure> {
        let Some(io) = self.environments.io_of(cself) else {
            return Ok(());
        };
        let context = Rc::clone(&io.context);
        let outer = self.collect_refusals(self.activation().id);
        let written = context.write_now(self, error, lines);
        let write = std::mem::replace(&mut self.activity.target_write, outer);
        let later = written?;
        if let Some(io) = self.environments.io_of(cself) {
            io.refused
                .extend(write.into_iter().flat_map(|write| write.refused));
            match error && !context.shares_one_target() {
                true => io.err.extend(later),
                false => io.out.extend(later),
            }
        }
        Ok(())
    }

    /// Has the refused writes of the activation `writer` collected from here on,
    /// and answers the collection that this one replaces, whose objects are held
    /// until the clause ends.
    pub(crate) fn collect_refusals(&mut self, writer: ActivationId) -> Option<TargetWrite> {
        let write = TargetWrite {
            writer,
            refused: Vec::new(),
        };
        let outer = self.activity.target_write.replace(write);
        for write in outer.iter().flat_map(|outer| &outer.refused) {
            self.roots.activity_mut().push_temp(write.stream);
            self.roots.activity_mut().push_temp(write.result);
        }
        outer
    }

    /// The command `command` sent to `handler`, an object registered for `environment`, as
    /// `class.commandhandler.dispatch` says, with the redirections `io`.
    ///
    /// What the handler wrote reaches its targets once the command is over, also when a condition
    /// ended the handler's method (`class.commandhandler.conditions.redirected`), and before a
    /// condition that the handler asked for is raised. A condition that ended the method is the one
    /// that is raised, whatever the targets raise while the redirection ends.
    pub(super) fn run_rexx_command(
        &mut self,
        handler: ObjRef,
        environment: &[u8],
        command: &[u8],
        io: Option<&Rc<IoContext>>,
    ) -> Result<CommandOutcome, Failure> {
        self.roots.activity_mut().push_temp(handler);
        if let Some(context) = io {
            context.begin(self)?;
        }
        let cself = new_identity(self);
        self.environments.states.push(CommandState {
            cself,
            activity: self.running_activity(),
            activation: self.activation().id,
            fragment_depth: self.activity.fragment_depth,
            io: io.map(|context| CommandIo {
                context: Rc::clone(context),
                out: Vec::new(),
                err: Vec::new(),
                refused: Vec::new(),
            }),
        });
        let handled = self.hand_over_command(cself, handler, environment, command);
        let state = self.environments.end_command(cself);
        if let Some(io) = state.and_then(|state| state.io) {
            match &handled {
                Ok(_) => self.write_lines_of(&io)?,
                Err(Failure::Raised(_)) => {
                    io.context
                        .end_behind_condition(self, &io.out, Some(&io.err))?;
                }
                Err(_) => {}
            }
        }
        self.handled_outcome(handled?, command)
    }

    /// Tells of the writes that a target of `io` refused, writes what the handler wrote to a target
    /// that is the input too, and closes the files.
    fn write_lines_of(&mut self, io: &CommandIo) -> Result<(), Failure> {
        for write in &io.refused {
            self.roots.activity_mut().push_temp(write.stream);
            self.roots.activity_mut().push_temp(write.result);
        }
        for write in &io.refused {
            self.raise_notready(&write.name, write.stream, write.result)?;
        }
        io.context.finish_lines(self, &io.out, &io.err)
    }

    /// Sends `command` to `handler` with a new context for the running command `cself`, and has the
    /// context write the text that its streams still hold.
    ///
    /// A halt asked for while the context's own methods run is one of the code that sent the
    /// command (`class.nativecommandhandler.command.halt`).
    fn hand_over_command(
        &mut self,
        cself: ObjRef,
        handler: ObjRef,
        environment: &[u8],
        command: &[u8],
    ) -> Result<Handled, Failure> {
        let no_context = || Loud::missing_rexx_class("CommandContext");
        let class = self
            .rexx_package_class(b"COMMANDCONTEXT")
            .ok_or_else(no_context)?;
        let sender = (self.activation().id, self.activity.fragment_depth);
        let caller = self.caller();

        let name = self.text(environment);
        self.roots.activity_mut().push_temp(name);
        let context = self
            .halts_owned_by(sender, |interp| {
                interp.send_message(class, b"NEW", None, &[Some(cself), Some(name)], caller)
            })?
            .ok_or_else(no_context)?;
        self.roots.activity_mut().push_temp(context);
        let command = self.text(command);
        self.roots.activity_mut().push_temp(command);

        let arguments = [Some(command), Some(context)];
        let answer = match self.send_message(handler, b"COMMAND", None, &arguments, caller) {
            Err(raised @ Failure::Raised(_)) if self.environments.io_of(cself).is_some() => {
                self.behind_condition(|interp| {
                    interp.halts_owned_by(sender, |interp| {
                        interp.send_message(context, b"FINISH", None, &[], caller)
                    })?;
                    Ok(())
                })?;
                return Err(raised);
            }
            answer => answer?,
        };
        if let Some(answer) = answer {
            self.roots.activity_mut().push_temp(answer);
        }

        let asked = self.halts_owned_by(sender, |interp| {
            interp.send_message(context, b"FINISH", None, &[], caller)?;
            interp.send_message(context, b"PENDING", None, &[], caller)
        })?;
        let asked = asked.and_then(|asked| self.array_slots_of(asked));
        for &object in asked.iter().flatten().flatten() {
            self.roots.activity_mut().push_temp(object);
        }
        Ok(Handled { answer, asked })
    }

    /// What a command that a handler has done to its end leaves: the handler's answer as `RC`
    /// (`class.commandhandler.rc`), or the condition that the handler asked for and the return code
    /// that it gave with it (`class.commandcontext.raise`).
    fn handled_outcome(
        &mut self,
        handled: Handled,
        command: &[u8],
    ) -> Result<CommandOutcome, Failure> {
        let Some(asked) = handled.asked else {
            let rc = handled.answer.unwrap_or_else(|| self.counted(0));
            return self.supplied_outcome(rc, None);
        };
        let item = |at: usize| asked.get(at).copied().flatten();
        let given = |at: usize| item(at).filter(|&object| object != ObjRef::NIL);
        let name = match item(0) {
            Some(name) => self.string_value_text(name)?,
            None => Vec::new(),
        };
        let rc = item(1).unwrap_or(ObjRef::NIL);
        if name == b"SYNTAX" {
            return Err(self.syntax_asked_for(rc, item(3))?);
        }

        let mut description_is_nil = false;
        let description = match given(2) {
            None => command.to_vec(),
            Some(object) => {
                let string = match subclass_text(self, object) {
                    Some(_) => object,
                    None => self.required_string_value(object)?,
                };
                self.roots.activity_mut().push_temp(string);
                description_is_nil = string == ObjRef::NIL;
                self.string_value_text(string)?
            }
        };
        if name == b"HALT" {
            self.request_running_halt(description, description_is_nil);
            return self.supplied_outcome(rc, None);
        }
        let condition = HandlerCondition {
            name,
            description: Some(description),
            description_is_nil,
            additional: given(3),
            result: Some(rc),
            rc: None,
            entries: None,
            result_entry: false,
        };
        self.supplied_outcome(rc, Some(Box::new(condition)))
    }

    /// The error that `raise("SYNTAX", …)` asked for (`class.commandcontext.raise.syntax`): `code`
    /// is the major number times 1000 plus the subcode, and the items of the array `additional` go
    /// into the message.
    fn syntax_asked_for(
        &mut self,
        code: ObjRef,
        additional: Option<ObjRef>,
    ) -> Result<Failure, Failure> {
        let code = self.string_value_text(code)?;
        let code = whole_value(&code).and_then(|code| u64::try_from(code).ok());
        let code = code.unwrap_or_default();
        // An instance of a subclass of Array keeps its items in a store of its own.
        let items = additional.and_then(|array| {
            let store = crate::dispatch::array_store(self, array);
            self.array_slots_of(store)
        });
        let texts = items.unwrap_or_default().into_iter().map(|item| {
            item.map(|item| self.unsent_string_value_text(item))
                .unwrap_or_default()
        });
        let raised = raised_for_code(code, texts.collect());
        // An error without a message raises another one, which has an ADDITIONAL of its own.
        if u64::from(raised.number) * 1000 + u64::from(raised.sub) == code {
            self.activity.pending_additional = additional;
        }
        Ok(raised.into())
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
                Some(outcome.shown.as_deref().unwrap_or(command).to_vec()),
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
                let redirector = match &io {
                    None => Redirector::unrequested(),
                    Some(io) => io.redirector(),
                };
                if let Some(io) = &io {
                    io.hand_on_input();
                }
                let handled = self.run_command_handler(&handler, name, command, &redirector)?;
                let (out, err) = redirector.finish();
                self.forwarded_lines(cself, out, err)?;
                self.registered_outcome(handled)
            }
            NativeKind::Classic(entry) => {
                self.run_classic_command(entry, name, command, io.is_some())
            }
            NativeKind::Library(body) => {
                self.run_library_command(body, name, command, io.is_some())
            }
            NativeKind::Closed => Ok(self.not_registered()),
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
        let started = start(self, handler, command, io.as_deref(), switch_mode)?;
        if let Some(io) = &io {
            io.hand_on_input();
        }
        let shared = io.as_ref().is_some_and(|io| io.shares_one_target());
        let waited = match started {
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
        if !redirects[0] {
            self.write_out(&waited.out);
        }
        if !redirects[1] {
            self.write_err(&waited.err);
        }
        let written = |redirected: bool, bytes: &[u8]| match redirected {
            true => split_lines(bytes),
            false => Vec::new(),
        };
        let out = written(redirects[0], &waited.out);
        let err = written(redirects[1] && !shared, &waited.err);
        self.forwarded_lines(cself, out, err)?;
        Ok(waited.outcome())
    }

    /// Writes what a forwarded command wrote, `out` to the output of the running command `cself`
    /// and then `err` to its error. A condition that the output's target raises on a line is held
    /// while the error is written, and one that the error's target raises replaces it, as for a
    /// command that is not forwarded.
    fn forwarded_lines(
        &mut self,
        cself: ObjRef,
        out: Vec<Vec<u8>>,
        err: Vec<Vec<u8>>,
    ) -> Result<(), Failure> {
        let mut held = None;
        self.write_holding_last(&mut held, |interp| {
            interp.command_write_lines(cself, false, out)
        })?;
        self.write_holding_last(&mut held, |interp| {
            interp.command_write_lines(cself, true, err)
        })?;
        held.map_or(Ok(()), Err)
    }
}

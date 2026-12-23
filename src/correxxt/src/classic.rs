//! Classic C handlers: a registered function's `RexxFunctionHandler` and a registered
//! environment's `RexxSubcomHandler`, resolved through the API and kept once found.

use correxxt_api::load::{ClassicEntry, ClassicResult};
use correxxt_core::ObjRef;

use crate::capi::{self, Registry};
use crate::command::{CommandOutcome, ReturnStatus, Supplied, whole_value};
use crate::error::Raised;
use crate::{Failure, Interp};

/// `RXSUBCOM_ERROR`.
const SUBCOM_ERROR: u16 = 1;
/// `RXSUBCOM_FAILURE`.
const SUBCOM_FAILURE: u16 = 2;

impl Interp {
    /// The handler `name` resolves to in `registry`, as [`capi::resolve`] finds it, with
    /// this interpreter's library search. A library it loads counts as an external native
    /// library ([`Interp::load_classic_procedure`]). The service is asked with `held` rooted
    /// ([`Interp::api_request`]).
    pub(crate) fn resolve_classic(
        &mut self,
        registry: Registry,
        name: &[u8],
        start: bool,
        held: &[Option<ObjRef>],
    ) -> Result<Option<ClassicEntry>, u64> {
        // A lookup that starts no service has nothing to wait for without one.
        let registration = match start || crate::rxapi_client::service_present() {
            true => self.api_request(held, || capi::registration(registry, name, start)),
            false => capi::registration(registry, name, start),
        };
        match registration? {
            capi::Registration::Entry(entry) => Ok(Some(entry)),
            capi::Registration::Library { library, procedure } => {
                let entry = if registry == Registry::Function {
                    self.load_classic_function(&library, &procedure)
                } else {
                    self.load_classic_procedure(&library, &procedure)
                };
                entry.map(Some).ok_or(capi::NOT_REGISTERED)
            }
            capi::Registration::Unbound => Ok(None),
        }
    }

    /// The entry point `procedure` names in the classic library `library`, loaded as
    /// [`correxxt_api::load::classic_procedure`] loads it. Once it has loaded, waits are no
    /// longer refused as unending ([`Interp::refuses_unending_waits`]).
    pub(crate) fn load_classic_procedure(
        &mut self,
        library: &[u8],
        procedure: &[u8],
    ) -> Option<ClassicEntry> {
        let entry = correxxt_api::load::classic_procedure(
            library,
            procedure,
            &self.library_search,
            &self.cwd,
        )?;
        self.note_external_library();
        Some(entry)
    }

    /// The classic function `procedure` names in `library`, loaded as
    /// [`correxxt_api::load::classic_function`] loads it, which finds no typed routine of a
    /// package library, and otherwise as [`Interp::load_classic_procedure`].
    fn load_classic_function(&mut self, library: &[u8], procedure: &[u8]) -> Option<ClassicEntry> {
        let entry = correxxt_api::load::classic_function(
            library,
            procedure,
            &self.library_search,
            &self.cwd,
        )?;
        self.note_external_library();
        Some(entry)
    }

    /// The classic handler `name` names, kept from an earlier call or resolved now. A lookup
    /// starts no service, and keeps `held` rooted while it asks one.
    pub(crate) fn classic_function(
        &mut self,
        name: &[u8],
        held: &[Option<ObjRef>],
    ) -> Option<ClassicEntry> {
        let upper = name.to_ascii_uppercase();
        if let Some(entry) = self.classic_functions.get(&upper) {
            return Some(*entry);
        }
        let generation = self.routine_generation;
        let entry = self
            .resolve_classic(Registry::Function, &upper, false, held)
            .ok()
            .flatten()?;
        self.keep_classic_function(upper, entry, generation);
        Some(entry)
    }

    /// Keeps `entry` for `upper`, resolved by a lookup that began under
    /// `generation`, unless a routine table moved meanwhile: the lookup gives
    /// up the baton while it asks the service, and an `RXFUNCDROP` another
    /// activity ran then removed what it would keep. The next call looks it up
    /// again.
    fn keep_classic_function(&mut self, upper: Vec<u8>, entry: ClassicEntry, generation: u32) {
        if self.routine_generation == generation {
            self.classic_functions.insert(upper, entry);
        }
    }

    /// Resolves `name` as `RxFuncAdd` does once it has registered it, starting a service if
    /// needed, and keeps the handler ([`Interp::keep_classic_function`]). The handler, where
    /// it resolved.
    pub(crate) fn resolve_classic_function(&mut self, upper: &[u8]) -> Option<ClassicEntry> {
        // Its callers hold no object across it that is not rooted elsewhere:
        // `RXFUNCADD`'s arguments wait in the value buffer, and installing a
        // registered `::ROUTINE` already gives up the baton where it loads a
        // library ([`Interp::resolve_library`]).
        let generation = self.routine_generation;
        match self.resolve_classic(Registry::Function, upper, true, &[]) {
            Ok(Some(entry)) => {
                self.keep_classic_function(upper.to_vec(), entry, generation);
                Some(entry)
            }
            _ => None,
        }
    }

    /// Calls the classic function `name` with `arguments` as strings. A non-zero
    /// return is 40.1, its traceback line the routine's built-in routine line.
    pub(crate) fn call_classic_function(
        &mut self,
        name: &[u8],
        arguments: &[Option<ObjRef>],
    ) -> Result<Option<ObjRef>, Failure> {
        let Some(entry) = self.classic_function(name, arguments) else {
            return Err(Raised::routine_not_found(name).into());
        };
        self.call_classic_entry(name, arguments, |name, borrowed, queue| {
            entry.call_function(name, borrowed, queue)
        })
    }

    /// Calls a classic `RexxFunctionHandler` through `call` as the function
    /// `name`, as [`Interp::call_classic_function`] calls a registered one: a
    /// row of a package's routine table of the classic style is called the
    /// same way (r[native.loading.classic-row]). `call` gets the name, the
    /// arguments as strings and the queue's name.
    pub(crate) fn call_classic_entry(
        &mut self,
        name: &[u8],
        arguments: &[Option<ObjRef>],
        call: impl FnOnce(&[u8], &[Option<&[u8]>], &[u8]) -> Option<ClassicResult<usize>>,
    ) -> Result<Option<ObjRef>, Failure> {
        let mut texts = Vec::with_capacity(arguments.len());
        for argument in arguments {
            texts.push(match argument {
                Some(value) => Some(self.string_value_text(*value)?),
                None => None,
            });
        }
        let queue = self.current_queue_name()?;
        let borrowed: Vec<Option<&[u8]>> = texts.iter().map(Option::as_deref).collect();
        // r[native.loading.classic-call]: the handler gets the function's name
        // in capitals, however the call spelled it.
        let upper = name.to_ascii_uppercase();
        let called =
            self.run_classic_handler(&upper, arguments, || call(&upper, &borrowed, &queue))?;
        if called.rc != 0 {
            self.blame_native_routine(name, None, arguments, crate::RoutineObject::OfCode, None);
            return Err(Raised::routine_failed(name).into());
        }
        Ok(called.value.map(|bytes| self.text(&bytes)))
    }

    /// The name `RXQUEUE('Get')` answers. The `GET` it sends runs Rexx, under a pinned frame:
    /// a slice of the activity cannot end inside it.
    pub(crate) fn current_queue_name(&mut self) -> Result<Vec<u8>, Failure> {
        let Some(queue) = self.local_route(b"STDQUE")? else {
            return Ok(b"SESSION".to_vec());
        };
        let caller = self.caller();
        let sent = pinned!(
            self,
            crate::pinning::PinKind::PullWrapper,
            self.send_message(queue, b"GET", None, &[], caller)
        );
        match sent? {
            Some(name) => self.string_value_text(name),
            None => Ok(b"SESSION".to_vec()),
        }
    }

    /// The classic subcommand handler registered for `environment`, kept once resolved: a
    /// handler dropped afterwards stays usable here. A lookup starts no service.
    pub(crate) fn classic_subcom(&mut self, environment: &[u8]) -> Option<ClassicEntry> {
        let upper = environment.to_ascii_uppercase();
        if let Some(entry) = self.classic_subcoms.get(&upper) {
            return Some(*entry);
        }
        let registered = self
            .subcom_aliases
            .get(&upper)
            .cloned()
            .unwrap_or_else(|| environment.to_vec());
        let entry = self
            // Its callers hold no object that is not rooted elsewhere: a
            // command's redirection targets are rooted in the frame its clause
            // pushes, and the handler `.CommandHandler~register` is given is
            // that method's argument.
            .resolve_classic(Registry::Subcom, &registered, false, &[])
            .ok()
            .flatten()?;
        self.classic_subcoms.insert(upper, entry);
        Some(entry)
    }

    /// A non-zero return code is `RC`, else the result string, else 0; the flags raise
    /// `FAILURE` or `ERROR`. A redirected command is 98.921.
    pub(crate) fn run_classic_command(
        &mut self,
        entry: ClassicEntry,
        environment: &[u8],
        command: &[u8],
        redirected: bool,
    ) -> Result<CommandOutcome, Failure> {
        if redirected {
            return Err(Raised::redirection_not_supported(environment).into());
        }
        let (called, flags) =
            self.run_classic_handler(environment, &[], || Some(entry.call_subcom(command)))?;
        let text = match (called.rc, called.value) {
            (0, Some(value)) => value,
            (0, None) => b"0".to_vec(),
            (rc, _) => rc.to_string().into_bytes(),
        };
        let status = if flags & SUBCOM_FAILURE != 0 {
            ReturnStatus::Failure
        } else if flags & SUBCOM_ERROR != 0 {
            ReturnStatus::Error
        } else {
            ReturnStatus::Normal
        };
        Ok(self.classic_outcome(text, status))
    }

    /// What a classic handler's return code, or its result, and its flags
    /// make of its command.
    pub(crate) fn classic_outcome(
        &mut self,
        text: Vec<u8>,
        status: ReturnStatus,
    ) -> CommandOutcome {
        let object = self.text(&text);
        CommandOutcome {
            shown: None,
            rc: whole_value(&text).unwrap_or(0),
            status,
            supplied: Some(Supplied { object, text }),
            condition: None,
            raised_before_return: false,
        }
    }
}

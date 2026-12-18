//! `RXFUNCADD`, `RXFUNCQUERY` and `RXFUNCDROP`: adding, querying and dropping a
//! registered routine.
//!
//! A function a package library exports, or an internal package's, is callable without the
//! registry. Any other library is a classic one: its function is registered with the service,
//! and resolves to its `RexxFunctionHandler`.

use correxxt_core::ObjRef;
use correxxt_rxapi::message::code::OK;
use correxxt_rxapi::message::{Registry, Reply, Request};

use super::{Args, arg, required_string};
use crate::Interp;
use crate::LibraryLoad;
use crate::capi;
use crate::error::{Failure, Raised};
use crate::internal_routines::{self, Package};
use crate::rxapi_client;

fn boolean(interp: &mut Interp, failed: bool) -> ObjRef {
    interp.text(if failed { b"1" } else { b"0" })
}

impl Interp {
    /// Whether a function `upper` names is loaded in this interpreter: a `REXXUTIL` routine or
    /// a loaded library's. r[bif.rxfuncquery.answer]: the `REXX` package's routines share their
    /// names with builtins, and a builtin's name is not one a library made available.
    fn function_loaded(&self, upper: &[u8]) -> bool {
        internal_routines::lookup(upper)
            .is_some_and(|row| row.body.is_some() && row.package == Package::RexxUtil)
            || self.package_routine(upper).is_some()
    }
}

/// `RXFUNCADD(name, module [, procedure])`: 0 where the function is callable, 1 otherwise.
pub(crate) fn rxfuncadd(
    interp: &mut Interp,
    _name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let name = required_string(interp, args, 1);
    let upper = name.to_ascii_uppercase();
    let module = required_string(interp, args, 2);
    // r[native.loading.classic]: an omitted procedure is the name as it is
    // spelled, which the lookup tries before its capitals.
    let procedure = match arg(args, 3) {
        Some(value) => interp.to_text(value).into_owned(),
        None => name,
    };
    if interp.function_loaded(&upper) || interp.classic_functions.contains_key(&upper) {
        return Ok(boolean(interp, false));
    }
    // r[bif.rxfuncadd.rexx-package]: no routine of the `REXX` package is a
    // function this call can make available.
    if let Some(package) = Package::named(&module) {
        let found = package == Package::RexxUtil
            && internal_routines::package_routine(package, &upper).is_some();
        return Ok(boolean(interp, !found));
    }
    match interp.resolve_library(&module) {
        LibraryLoad::Loaded(_) => {
            let loaded = interp.function_loaded(&upper);
            return Ok(boolean(interp, !loaded));
        }
        LibraryLoad::Raised(failure) => return Err(failure),
        // r[native.loading.version]: a first load of a library that needs a
        // newer interpreter is refused here as everywhere else.
        LibraryLoad::Version => return Err(Raised::library_version(&module).into()),
        LibraryLoad::Missing => {}
    }
    // The service is asked through `Interp::api_request`; the arguments wait
    // rooted in the value buffer.
    let made = interp.api_request(&[], || register_function(&upper, &module, &procedure));
    let resolved = interp.resolve_classic_function(&upper).is_some();
    if !resolved && made {
        interp.api_request(&[], || drop_function(&upper));
    }
    interp.routines_changed();
    Ok(boolean(interp, !resolved))
}

/// Registers `name` as `library`'s `procedure` with the service, and answers
/// whether this call made the registration, rather than finding one there.
pub(crate) fn register_function(name: &[u8], library: &[u8], procedure: &[u8]) -> bool {
    let Ok(client) = rxapi_client::client() else {
        return false;
    };
    let reply = client.call(Request::Register {
        registry: Registry::Function,
        name: name.to_ascii_uppercase(),
        library: library.to_vec(),
        procedure: procedure.to_vec(),
        user_area: None,
        owner_only: true,
    });
    matches!(
        reply,
        Ok(Reply::Status(OK) | Reply::Registration { status: OK, .. })
    )
}

/// Drops the registration of `name` that a call just made, when the function
/// it names cannot be resolved: a failed registration leaves nothing
/// registered (`r[bif.rxfuncadd.unknown-library]`).
pub(crate) fn drop_function(name: &[u8]) {
    let _ = registry_status(Request::Deregister {
        registry: Registry::Function,
        name: name.to_ascii_uppercase(),
        library: Vec::new(),
    });
}

/// `RXFUNCQUERY(name)`: 0 where the function is loaded here or registered, 1 otherwise.
pub(crate) fn rxfuncquery(
    interp: &mut Interp,
    _name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let upper = required_string(interp, args, 1).to_ascii_uppercase();
    if interp.function_loaded(&upper)
        || interp.classic_functions.contains_key(&upper)
        || capi::registered_entry(Registry::Function, &upper).is_some()
    {
        return Ok(boolean(interp, false));
    }
    let status = interp.api_request(&[], || {
        registry_status(Request::QueryRegistration {
            registry: Registry::Function,
            name: upper,
            library: Vec::new(),
        })
    });
    Ok(boolean(interp, status != OK))
}

/// `RXFUNCDROP(name)`: 0 where the registration was removed, 1 otherwise.
pub(crate) fn rxfuncdrop(
    interp: &mut Interp,
    _name: &[u8],
    args: Args<'_>,
) -> Result<ObjRef, Failure> {
    let upper = required_string(interp, args, 1).to_ascii_uppercase();
    interp.classic_functions.remove(&upper);
    interp.routines_changed();
    if capi::registered_entry(Registry::Function, &upper).is_some() {
        let status = interp.api_request(&[], || capi::deregister(Registry::Function, &upper, None));
        return Ok(boolean(interp, status != OK));
    }
    let status = interp.api_request(&[], || {
        registry_status(Request::Deregister {
            registry: Registry::Function,
            name: upper,
            library: Vec::new(),
        })
    });
    Ok(boolean(interp, status != OK))
}

/// `request`'s status from a running service. With none, nothing is registered.
fn registry_status(request: Request) -> u64 {
    let Some(client) = rxapi_client::running_client() else {
        return correxxt_rxapi::message::code::NOT_REGISTERED;
    };
    match client.call(request) {
        Ok(Reply::Status(status) | Reply::Registration { status, .. }) => status,
        Ok(_) => OK,
        Err(status) => status,
    }
}

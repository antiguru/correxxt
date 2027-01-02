//! The process's one connection to the API service, opened on first need and kept for the
//! process's life, so a registration it makes stays owned by it.

use std::path::{Path, PathBuf};

use crate::forks::PerProcess;
use correxxt_forks::OnceLock;
use correxxt_rxapi::client::{Session, connect};
use correxxt_rxapi::message::code::NO_SERVICE;
use correxxt_rxapi::message::wire::PROTOCOL_VERSION;
use correxxt_rxapi::message::{Reply, Request};
#[cfg(unix)]
use correxxt_rxapi::transport::unix::socket_path;
use correxxt_rxapi::transport::{CancelToken, Transport};
use correxxt_rxapi::transport::{PlatformClient, service_dir};

pub(crate) use correxxt_rxapi::client::{SESSION_VARIABLE, session_value};

/// The connection and the session queue it serves.
pub(crate) struct ApiClient {
    transport: PlatformClient,
    session: u64,
}

/// The connection, or the failure every later call answers.
static CLIENT: PerProcess<std::sync::OnceLock<Result<ApiClient, u64>>> =
    PerProcess::new(std::sync::OnceLock::default);

/// The service directory and the daemon to start in it, where the process named them.
static SERVICE: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// Points this process's connection at the service in `dir`, started from `daemon`, instead of
/// the one `REXX_API_DIR` or the defaults name: for an embedding, such as a test harness, whose
/// programs must not reach the user's service. `false` where the process already chose one.
pub fn use_api_service(dir: &Path, daemon: &Path) -> bool {
    let chosen = CLIENT.get().get().is_some();
    !chosen
        && SERVICE
            .set((dir.to_path_buf(), daemon.to_path_buf()))
            .is_ok()
}

/// The service directory this process uses.
fn chosen_dir() -> PathBuf {
    match SERVICE.get() {
        Some((dir, _)) => dir.clone(),
        None => service_dir(),
    }
}

/// This process's session queue.
pub(crate) fn session() -> Session {
    static SESSION: OnceLock<Session> = OnceLock::new();
    *SESSION.get_or_init(Session::of_process)
}

pub(crate) fn has_shared_session() -> bool {
    session().inherited()
}

/// This process's session handle.
pub(crate) fn session_handle() -> u64 {
    session().handle()
}

/// The process's client, connecting and starting the service on first use. A failure is the
/// API code, and stays the answer for the process's life.
pub(crate) fn client() -> Result<&'static ApiClient, u64> {
    CLIENT
        .get()
        .get_or_init(|| connect_on_host(connect_client))
        .as_ref()
        .map_err(|status| *status)
}

fn connect_on_host<T: Send>(connect: impl FnOnce() -> T + Send) -> T {
    // A thread the connection starts, such as its reader, begins with this thread's mask, and
    // takes no halting signal.
    #[cfg(all(unix, not(target_vendor = "apple")))]
    {
        crate::signal::blocked(connect)
    }
    // Where blocking them here could lose a signal ([`crate::threads::creator_blocked`]), the
    // connection is made on a thread of its own, which blocks them, while this one takes them.
    #[cfg(target_vendor = "apple")]
    {
        std::thread::scope(|scope| {
            crate::threads::spawn_scoped(scope, connect)
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
    }
    #[cfg(not(unix))]
    {
        connect()
    }
}

/// A new connection, attached to this process's session queue.
fn connect_client() -> Result<ApiClient, u64> {
    if !connections_allowed() {
        return Err(NO_SERVICE);
    }
    let transport = match SERVICE.get() {
        Some((dir, daemon)) => {
            PlatformClient::connect_or_start_with(dir, daemon).map_err(|error| {
                correxxt_rxapi::client::report_refusal(&error);
                error.status()
            })?
        }
        None => connect()?,
    };
    let client = ApiClient {
        transport,
        session: session_handle(),
    };
    client.call(Request::CreateSessionQueue {
        session: client.session,
    })?;
    Ok(client)
}

/// The process's client where it is connected or a service is running to connect to, starting
/// none. An absent service is not remembered as a failure.
pub(crate) fn running_client() -> Option<&'static ApiClient> {
    if let Some(client) = CLIENT.get().get() {
        return client.as_ref().ok();
    }
    if !connections_allowed() {
        return None;
    }
    let dir = chosen_dir();
    #[cfg(unix)]
    if !socket_path(&dir, PROTOCOL_VERSION).exists() {
        return None;
    }
    let transport =
        connect_on_host(|| PlatformClient::connect_version(&dir, PROTOCOL_VERSION)).ok()?;
    let client = ApiClient {
        transport,
        session: session_handle(),
    };
    client
        .call(Request::CreateSessionQueue {
            session: client.session,
        })
        .ok()?;
    let _ = CLIENT.get().set(Ok(client));
    CLIENT.get().get()?.as_ref().ok()
}

/// Whether [`running_client`] could answer a client: the process is connected, or a service's
/// socket is there to connect to. It asks the service nothing.
pub(crate) fn service_present() -> bool {
    match CLIENT.get().get() {
        Some(client) => client.is_ok(),
        None => {
            #[cfg(unix)]
            if !socket_path(&chosen_dir(), PROTOCOL_VERSION).exists() {
                return false;
            }
            connections_allowed()
        }
    }
}

/// Whether this process may reach a service: a unit test may only through a private
/// directory, so none reaches the user's own.
fn connections_allowed() -> bool {
    !cfg!(test) || SERVICE.get().is_some() || std::env::var_os("REXX_API_DIR").is_some()
}

impl ApiClient {
    pub(crate) fn session(&self) -> u64 {
        self.session
    }

    /// One request's reply, or `RXAPI_NORXAPI` when the service is gone.
    pub(crate) fn call(&self, request: Request) -> Result<Reply, u64> {
        self.transport.call(request).map_err(|_| NO_SERVICE)
    }

    /// As [`ApiClient::call`], ended early by `token`.
    pub(crate) fn call_cancellable(
        &self,
        request: Request,
        token: &CancelToken,
    ) -> Result<Reply, u64> {
        self.transport
            .call_cancellable(request, token)
            .map_err(|_| NO_SERVICE)
    }

    /// Ends the call `token` started, from any thread.
    pub(crate) fn cancel(&self, token: &CancelToken) {
        let _ = self.transport.cancel(token);
    }
}

impl crate::Interp {
    /// What `request` answers: a synchronous request of the API service, which touches nothing
    /// of this interpreter's. Where another activity is alive it runs with the baton vacated
    /// ([`crate::Interp::wait_vacated_holding`]), so that the other activities run while the
    /// service answers, however long it takes (`r[native.threads.blocking]`); `held` are the
    /// objects the caller uses once it has answered and roots nowhere else. A lone activity's
    /// request runs on the baton, which costs a single-activity program nothing.
    pub(crate) fn api_request<T>(
        &mut self,
        held: &[Option<correxxt_core::ObjRef>],
        request: impl FnOnce() -> T,
    ) -> T {
        match self.others_live() {
            true => self.wait_vacated_holding(held, request),
            false => request(),
        }
    }
}

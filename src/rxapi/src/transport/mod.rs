//! How requests reach a `Core`.

#[cfg(any(test, feature = "test-direct", target_family = "wasm"))]
pub mod direct;
#[cfg(target_family = "wasm")]
pub mod in_process;
#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
mod windows_handles;

#[cfg(target_family = "wasm")]
pub use in_process::{InProcess as PlatformClient, service_dir};
#[cfg(unix)]
pub use unix::{Unix as PlatformClient, service_dir};
#[cfg(windows)]
pub use windows::{Windows as PlatformClient, service_dir};

#[cfg(not(target_family = "wasm"))]
use std::ffi::OsString;
use std::fmt;
#[cfg(not(target_family = "wasm"))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::message::code::NO_SERVICE;
use crate::message::{Reply, Request};

/// Carries one request to its reply, blocking the calling thread only.
pub trait Transport {
    fn call(&self, request: Request) -> Result<Reply, TransportError> {
        self.call_cancellable(request, &CancelToken::default())
    }

    /// As `call`. Once `token` is cancelled, a pull not yet answered answers `Reply::Cancelled`,
    /// and a call not yet started does not start.
    fn call_cancellable(
        &self,
        request: Request,
        token: &CancelToken,
    ) -> Result<Reply, TransportError>;

    /// Cancels `token` from any thread, leaving the connection open.
    fn cancel(&self, token: &CancelToken) -> Result<(), TransportError> {
        match token.cancel() {
            Some(call) => self.call(Request::CancelPull { call }).map(drop),
            None => Ok(()),
        }
    }
}

/// Lets one thread end the call another is blocked in.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<Mutex<Started>>);

/// A token's call. An implementor holds this lock across issuing the call, so a cancel always
/// reaches the service after the call it cancels.
#[derive(Default)]
struct Started {
    cancelled: bool,
    call: Option<u64>,
}

impl CancelToken {
    fn started(&self) -> MutexGuard<'_, Started> {
        self.0.lock().expect("the critical sections cannot panic")
    }

    fn cancel(&self) -> Option<u64> {
        let mut started = self.started();
        started.cancelled = true;
        started.call
    }
}

/// Why a request got no reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportError {
    /// No service could be reached, or the connection to it is gone.
    Unavailable(String),
    /// The service speaks another protocol version.
    Refused { ours: u32, theirs: u32 },
    /// The service belongs to another user.
    Foreign { uid: u32 },
    /// The service directory exists but is not private to this user, so no service is started
    /// or reached in it.
    NotPrivate { dir: String },
    /// The service directory names a socket path longer than the platform binds, so no service
    /// is started or reached, in it or anywhere else.
    TooLong { dir: String, socket: String },
    /// This process runs with rights that whoever started it lacks, so it reaches no service,
    /// started or running.
    Raised,
}

impl TransportError {
    /// The API return code for this failure.
    pub fn status(&self) -> u64 {
        NO_SERVICE
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::Unavailable(reason) => write!(formatter, "no service: {reason}"),
            TransportError::Refused { ours, theirs } => {
                write!(
                    formatter,
                    "service protocol {theirs}, client protocol {ours}"
                )
            }
            TransportError::Foreign { uid } => write!(formatter, "service run by user {uid}"),
            TransportError::NotPrivate { dir } => write!(
                formatter,
                "the service directory {dir} is not private to this user: it must belong to this \
                 user and give no access to anyone else"
            ),
            TransportError::TooLong { dir, socket } => write!(
                formatter,
                "the service directory {dir} is too long: its socket path {socket} is longer \
                 than this system allows"
            ),
            TransportError::Raised => write!(
                formatter,
                "this program runs with rights that whoever started it lacks, so it uses no \
                 service"
            ),
        }
    }
}

impl std::error::Error for TransportError {}

/// A directory named by an environment variable: none where the variable is unset or empty, so an
/// empty value is never taken as the current directory.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn named_dir(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The service directory for `REXX_API_DIR`'s value `api`: that directory where it is set and not
/// empty, else `fallback`'s. Every platform chooses through this, so an empty value means unset
/// on all of them.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn choose_service_dir(
    api: Option<OsString>,
    fallback: impl FnOnce() -> PathBuf,
) -> PathBuf {
    named_dir(api).unwrap_or_else(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_api_dir_is_unset() {
        let fallback = || PathBuf::from("fallback");
        assert_eq!(
            choose_service_dir(Some("api".into()), fallback),
            PathBuf::from("api")
        );
        assert_eq!(
            choose_service_dir(None, fallback),
            PathBuf::from("fallback")
        );
        assert_eq!(
            choose_service_dir(Some("".into()), fallback),
            PathBuf::from("fallback")
        );
    }
}

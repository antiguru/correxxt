//! The service of a host with no processes: a `Core` this process owns.

use std::path::{Path, PathBuf};

use correxxt_forks::OnceLock;

use super::direct::Direct;
use super::{CancelToken, Transport, TransportError};
use crate::message::{Reply, Request};

/// No service has a directory here, so the name is only for display.
pub fn service_dir() -> PathBuf {
    PathBuf::new()
}

/// One client of the process's own service.
pub struct InProcess(Direct);

impl InProcess {
    pub fn connect_or_start(_dir: &Path) -> Result<InProcess, TransportError> {
        static SERVICE: OnceLock<Direct> = OnceLock::new();
        Ok(InProcess(SERVICE.get_or_init(Direct::new).client()))
    }

    pub fn connect_or_start_with(dir: &Path, _daemon: &Path) -> Result<InProcess, TransportError> {
        InProcess::connect_or_start(dir)
    }

    pub fn connect_version(dir: &Path, _version: u32) -> Result<InProcess, TransportError> {
        InProcess::connect_or_start(dir)
    }
}

impl Transport for InProcess {
    fn call_cancellable(
        &self,
        request: Request,
        token: &CancelToken,
    ) -> Result<Reply, TransportError> {
        self.0.call_cancellable(request, token)
    }
}

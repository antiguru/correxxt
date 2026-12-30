//! The API service directory of one run: a fresh directory of its own under the system's
//! temporary directory, private to the user, its daemon stopped and the directory removed when it
//! is dropped ([`PrivateService`]). It is never derived from the checkout or the target
//! directory: the service's socket lives in it and a Unix socket path is bounded (`sun_path`), and
//! a `REXX_API_DIR` whose socket path does not fit is refused, so a long target path would leave a
//! run with no API service. A directory whose socket path would not fit is refused when it is
//! made, failing the test at its cause.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub use correxxt_oracle::private_service::{PrivateService, Side};

/// A new private service for `side`, stopped through this crate's `rxapi` beside `rexx` and,
/// on Linux, by finding the daemons whose environment names it.
pub fn private_service_for(side: Side) -> PrivateService {
    let rxapi = Path::new(env!("CARGO_BIN_EXE_rexx")).with_file_name("rxapi");
    PrivateService::new(side, Some(rxapi)).unwrap_or_else(|error| {
        panic!("no private API service directory: {error}; set TMPDIR to a shorter directory")
    })
}

/// A new private service for this crate's `rexx`, named to it through `REXX_API_DIR`.
pub fn private_service() -> PrivateService {
    private_service_for(Side::Crate)
}

#[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
static ASSIGNED: Mutex<Option<HashMap<PathBuf, PrivateService>>> = Mutex::new(None);

/// The service directory of the run in `dir`: the same one for every call with the same `dir`
/// until [`end_api_dir`], and a different one for each `dir`.
pub fn api_dir(dir: &Path) -> PathBuf {
    ASSIGNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .entry(dir.to_path_buf())
        .or_insert_with(private_service)
        .dir()
        .to_path_buf()
}

/// Stops the service of the run in `dir` and removes its directory.
pub fn end_api_dir(dir: &Path) {
    let service = ASSIGNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
        .and_then(|assigned| assigned.remove(dir));
    drop(service);
}

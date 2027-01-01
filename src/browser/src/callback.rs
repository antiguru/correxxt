//! Synchronous scripting exits use a WASI device supplied by the JS host.
//! One write is a request. Read the reply to EOF before another request.
//! Only scalar values cross this boundary.

use std::fs::File;
use std::io::{Read, Write};

use correxxt::session::{HostError, Scalar};

pub(super) fn call(id: u32, args: &[Option<Scalar>]) -> Result<Option<Scalar>, HostError> {
    let mut request = id.to_le_bytes().to_vec();
    for arg in args {
        match arg {
            None => request.push(0),
            Some(Scalar::Nil) => request.push(1),
            Some(Scalar::Bytes(bytes)) => {
                request.push(2);
                request.extend_from_slice(&bytes.len().to_le_bytes());
                request.extend_from_slice(bytes);
            }
        }
    }
    let mut device = File::options()
        .read(true)
        .write(true)
        .open("/dev/correxxt")
        .map_err(|_| HostError)?;
    device.write_all(&request).map_err(|_| HostError)?;
    let mut reply = Vec::new();
    device.read_to_end(&mut reply).map_err(|_| HostError)?;
    match reply.as_slice() {
        [0] => Ok(None),
        [1] => Ok(Some(Scalar::Nil)),
        [2, bytes @ ..] => Ok(Some(Scalar::Bytes(bytes.to_vec()))),
        _ => Err(HostError),
    }
}

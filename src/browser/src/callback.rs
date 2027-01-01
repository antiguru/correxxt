//! Scripting exits use a WASI device supplied by the JS host. One write
//! is a request. Read its reply to EOF before another request. A pending
//! reply is a ticket. Only the scheduler's wait may suspend a read.

use std::fs::File;
use std::io::{Read, Write};
use std::time::Duration;

use correxxt::session::asynchronous::{Answer, Host, Reply};
use correxxt::session::{HostError, Scalar};

pub(super) struct Browser;

impl Host for Browser {
    fn call(&self, id: u32, args: &[Option<Scalar>]) -> Result<Reply, HostError> {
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
        match exchange(&request)?.as_slice() {
            [4, ticket @ ..] => Ok(Reply::Pending(word(ticket)?)),
            reply => decode(reply).map(Reply::Ready),
        }
    }

    fn wait(&self, timeout: Option<Duration>) -> Result<Option<(u32, Answer)>, HostError> {
        let millis = timeout.map_or(u32::MAX, |duration| {
            // JavaScript timers take a signed 32-bit delay. Round up so
            // a sub-millisecond sleep still gives the event loop a turn.
            i32::try_from(duration.as_nanos().div_ceil(1_000_000))
                .unwrap_or(i32::MAX)
                .unsigned_abs()
        });
        let bytes = control(1, millis)?;
        if bytes == [0] {
            return Ok(None);
        }
        let (ticket, answer) = bytes.split_at_checked(4).ok_or(HostError)?;
        Ok(Some((word(ticket)?, decode(answer))))
    }

    fn discard(&self, ticket: u32) {
        let _ = control(2, ticket);
    }
}

// Callback id zero is reserved for scheduler operations.
fn control(op: u8, value: u32) -> Result<Vec<u8>, HostError> {
    let mut request = [0; 9];
    request[4] = op;
    request[5..].copy_from_slice(&value.to_le_bytes());
    exchange(&request)
}

fn word(bytes: &[u8]) -> Result<u32, HostError> {
    Ok(u32::from_le_bytes(bytes.try_into().map_err(|_| HostError)?))
}

fn exchange(request: &[u8]) -> Result<Vec<u8>, HostError> {
    let mut device = File::options()
        .read(true)
        .write(true)
        .open("/dev/correxxt")
        .map_err(|_| HostError)?;
    device.write_all(request).map_err(|_| HostError)?;
    let mut reply = Vec::new();
    device.read_to_end(&mut reply).map_err(|_| HostError)?;
    Ok(reply)
}

fn decode(reply: &[u8]) -> Answer {
    match reply {
        [0] => Ok(None),
        [1] => Ok(Some(Scalar::Nil)),
        [2, bytes @ ..] => Ok(Some(Scalar::Bytes(bytes.to_vec()))),
        _ => Err(HostError),
    }
}

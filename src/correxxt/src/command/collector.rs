use super::{Piece, UNKNOWN_COMMAND, Waited, exit_code};
#[cfg(windows)]
use correxxt_cast::CastFrom;
use std::io::Read;
#[cfg(unix)]
use std::os::fd::AsFd;

/// A child's pieces' destination: the sink and where standard output and
/// standard error go.
type Routes<'a> = (&'a (dyn Fn(Piece, Vec<u8>) + Sync), Piece, Piece);

/// Reads `reader` to its end, into `kept`, or piece by piece into `written`
/// as `piece` where there is one.
///
/// With `ended`, a descriptor that watches the child ([`crate::host::exit_watch`]), reading stops once the child has ended,
/// which `ended` reports by becoming readable: what the pipe holds then is read,
/// and the rest, which only a process the command left running can write, is
/// read and dropped by a thread of its own, so that process's writes do not
/// fail. A command completes when its process does (rexxref intro.xml,
/// "Commands to External Environments": the program goes on once the
/// environment has set the return code).
#[cfg(unix)]
fn read_all<R: Read + AsFd + Send + 'static>(
    mut reader: R,
    ended: Option<&std::os::fd::OwnedFd>,
    kept: &mut Vec<u8>,
    written: Option<(&(dyn Fn(Piece, Vec<u8>) + Sync), Piece)>,
) {
    let mut piece = [0u8; 4096];
    let mut take = |bytes: &[u8]| match written {
        Some((written, as_piece)) => written(as_piece, bytes.to_vec()),
        None => kept.extend_from_slice(bytes),
    };
    loop {
        if let Some(ended) = ended {
            use rustix::event::{PollFd, PollFlags, poll};
            let mut polled = [
                PollFd::new(&reader, PollFlags::IN),
                PollFd::new(ended, PollFlags::IN),
            ];
            match poll(&mut polled, None) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => return,
            }
            if !polled[1].revents().is_empty() {
                let mut left = rustix::io::ioctl_fionread(&reader)
                    .ok()
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(0);
                while left > 0 {
                    match reader.read(&mut piece[..left.min(4096)]) {
                        Ok(0) => return,
                        Ok(count) => {
                            take(&piece[..count]);
                            left -= count;
                        }
                        Err(failed) if failed.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => return,
                    }
                }
                std::thread::spawn(correxxt_rxapi::threads::counted(move || {
                    let _ = std::io::copy(&mut reader, &mut std::io::sink());
                }));
                return;
            }
        }
        match reader.read(&mut piece) {
            Ok(0) => return,
            Ok(count) => take(&piece[..count]),
            Err(failed) if failed.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(windows)]
fn read_all<R: Read + std::os::windows::io::AsRawHandle + Send + 'static>(
    mut reader: R,
    ended: Option<&std::os::windows::io::OwnedHandle>,
    kept: &mut Vec<u8>,
    written: Option<(&(dyn Fn(Piece, Vec<u8>) + Sync), Piece)>,
) {
    let mut block = [0; 4096];
    let mut take = |bytes: &[u8]| match written {
        Some((written, kind)) => written(kind, bytes.to_vec()),
        None => kept.extend_from_slice(bytes),
    };
    let mut remaining = None;
    loop {
        let maximum = match ended {
            Some(process) => {
                let Some(available) = crate::host::bytes_waiting(&reader) else {
                    break;
                };
                let available = usize::cast_from(available);
                if remaining.is_none() && crate::host::child_ended(process, available == 0) {
                    // Take only the data already written when the child exits.
                    remaining = Some(usize::cast_from(
                        crate::host::bytes_waiting(&reader).unwrap_or(0),
                    ));
                }
                if remaining == Some(0) {
                    std::thread::spawn(correxxt_rxapi::threads::counted(move || {
                        let _ = std::io::copy(&mut reader, &mut std::io::sink());
                    }));
                    break;
                }
                if available == 0 {
                    continue;
                }
                remaining
                    .unwrap_or(available)
                    .min(available)
                    .min(block.len())
            }
            None => block.len(),
        };
        match reader.read(&mut block[..maximum]) {
            Ok(0) => break,
            Ok(size) => {
                take(&block[..size]);
                if let Some(left) = &mut remaining {
                    *left -= size;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// No child starts on this host, so none has output to read.
#[cfg(target_family = "wasm")]
fn read_all<R: Read>(
    _reader: R,
    _ended: Option<&std::convert::Infallible>,
    _kept: &mut Vec<u8>,
    _written: Option<(&(dyn Fn(Piece, Vec<u8>) + Sync), Piece)>,
) {
}

/// Collects what `running` writes and its return code, writing `input` to
/// it first where there is one.
///
/// **Both pipes are drained concurrently**: a child filling one while this
/// thread reads only the other deadlocks once a pipe buffer fills.
///
/// `ends` says, for standard output and standard error, whether its pipe is
/// read only until the child ends ([`read_all`]): one going to this
/// interpreter's own output. A redirected one is read to its end.
pub(super) fn collect(
    mut running: std::process::Child,
    input: Option<Vec<u8>>,
    merged: Option<std::io::PipeReader>,
    ends: [bool; 2],
    routes: Option<Routes<'_>>,
) -> Waited {
    let stdin = running.stdin.take();
    let stdout = running.stdout.take();
    let stderr = running.stderr.take();
    let out_route = routes.map(|(written, out, _)| (written, out));
    let err_route = routes.map(|(written, _, err)| (written, err));
    // The readers poll it for the child's end, which reaps nothing; the reap
    // comes after them. Without one, every pipe is read to its end.
    #[cfg(unix)]
    let ended = crate::host::exit_watch(&running).map(correxxt_rxapi::reserved::reserve);
    #[cfg(unix)]
    let ended_reader = ended.as_deref();
    #[cfg(target_family = "wasm")]
    let ended_reader = None;
    #[cfg(windows)]
    let ended = {
        use std::os::windows::io::AsHandle as _;
        running.as_handle().try_clone_to_owned().ok()
    };
    #[cfg(windows)]
    let ended_reader = ended.as_ref();
    let mut out = Vec::new();
    let mut err = Vec::new();
    std::thread::scope(|scope| {
        if let (Some(mut stdin), Some(bytes)) = (stdin, input.as_deref()) {
            // A write error is dropped: a child exiting before it reads its
            // input gives `EPIPE`, which the writer ignores.
            scope.spawn(correxxt_rxapi::threads::counted(move || {
                use std::io::Write;
                let _ = stdin.write_all(bytes);
            }));
        }
        // Releasing each native handle immediately also releases a finished
        // reader when HALT abandons the collector while its peer is blocked.
        // The scope still waits for both exclusive result borrows.
        drop(scope.spawn(correxxt_rxapi::threads::counted(|| {
            err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut bytes = Vec::new();
                if let Some(stderr) = stderr {
                    read_all(
                        stderr,
                        ended_reader.filter(|_| ends[1]),
                        &mut bytes,
                        err_route,
                    );
                }
                bytes
            }))
            .unwrap_or_default();
        })));
        drop(scope.spawn(correxxt_rxapi::threads::counted(|| {
            out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut bytes = Vec::new();
                match merged {
                    Some(merged) => read_all(merged, None, &mut bytes, out_route),
                    None => {
                        if let Some(stdout) = stdout {
                            read_all(
                                stdout,
                                ended_reader.filter(|_| ends[0]),
                                &mut bytes,
                                out_route,
                            );
                        }
                    }
                }
                bytes
            }))
            .unwrap_or_default();
        })));
    });
    let (rc, started) = match running.wait() {
        Ok(status) => (exit_code(status), true),
        // Reaped already, as every child is while `SysSignal(17, 'I')` has
        // SIGCHLD ignored, or by a SysWait of another activity: the status is
        // not known, and the return code is `-1`
        // (r[env.commands.rc.reaped]).
        Err(error) if error.raw_os_error() == Some(libc::ECHILD) => (-1, true),
        Err(_) => (UNKNOWN_COMMAND, false),
    };
    Waited {
        rc,
        out,
        err,
        started,
    }
}

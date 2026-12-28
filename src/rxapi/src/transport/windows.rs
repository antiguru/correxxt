//! Windows RXAPI over a per-account local named pipe.

use super::{
    CancelToken, Transport, TransportError, choose_service_dir, named_dir, windows_handles as sys,
};
use crate::message::wire::{self, PROTOCOL_VERSION};
use crate::message::{Reply, Request};
use correxxt_cast::CastFrom;
use interprocess::os::windows::{
    named_pipe::{DuplexPipeStream, PipeListener, PipeListenerOptions, pipe_mode::Bytes},
    security_descriptor::SecurityDescriptor,
};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use widestring::U16CString;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, SECURITY_IDENTIFICATION};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const HANDSHAKE: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub(crate) struct Pipe(Arc<DuplexPipeStream<Bytes>>);

impl Pipe {
    pub(crate) fn close(&self) {
        sys::disconnect(&*self.0);
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the service handshake has a real-time deadline"
    )]
    pub(crate) fn hello(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        let deadline = Instant::now() + HANDSHAKE;
        let mut taken = 0;
        while taken < bytes.len() {
            let available = usize::cast_from(sys::readable(&*self.0)?);
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if available == 0 {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            let end = (taken + available).min(bytes.len());
            self.read_exact(&mut bytes[taken..end])?;
            taken = end;
        }
        Ok(())
    }
}

impl Read for Pipe {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(bytes)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// The service directory for this user: `REXX_API_DIR` where it is set and not empty, else
/// `correxxt` under `%LOCALAPPDATA%`, else under the temp directory.
pub fn service_dir() -> PathBuf {
    choose_dir(
        std::env::var_os("REXX_API_DIR"),
        std::env::var_os("LOCALAPPDATA"),
        std::env::temp_dir,
    )
}

/// The directory [`service_dir`] answers for these values of `REXX_API_DIR` and `LOCALAPPDATA`
/// and this temp directory.
fn choose_dir(
    api: Option<OsString>,
    local: Option<OsString>,
    temp: impl FnOnce() -> PathBuf,
) -> PathBuf {
    choose_service_dir(api, || {
        named_dir(local).unwrap_or_else(temp).join("correxxt")
    })
}

fn pipe_name(dir: &Path, account: &str, version: u32) -> String {
    // FNV-1a on the UTF-16 spelling keeps the pipe name stable across Rust releases.
    let hash = dir
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    format!(r"\\.\pipe\correxxt-rxapi-{account}-{version}-{hash:016x}")
}

pub(crate) struct Listener(PipeListener<Bytes, Bytes>);

impl Listener {
    pub(crate) fn bind(dir: &Path, version: u32) -> io::Result<Self> {
        let sid = sys::account()?;
        let descriptor =
            U16CString::from_str(format!("O:{sid}D:P(A;;GA;;;{sid})")).map_err(io::Error::other)?;
        let descriptor = SecurityDescriptor::deserialize(&descriptor)?;
        let name = U16CString::from_str(pipe_name(dir, &sid, version)).map_err(io::Error::other)?;
        let listener = PipeListenerOptions::new()
            .path(name)
            .security_descriptor(Some(descriptor))
            .nonblocking(true)
            .create_duplex::<Bytes>()?;
        Ok(Self(listener))
    }

    pub(crate) fn accept(&self) -> io::Result<Pipe> {
        let stream = self.0.accept()?;
        stream.set_nonblocking(false)?;
        Ok(Pipe(Arc::new(stream)))
    }
}

#[derive(Default)]
struct Calls {
    waiters: HashMap<u64, mpsc::Sender<Reply>>,
    next: u64,
    closed: bool,
}

pub struct Windows {
    pipe: Mutex<Pipe>,
    calls: Arc<Mutex<Calls>>,
    closing: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

fn unavailable(error: io::Error) -> TransportError {
    TransportError::Unavailable(error.to_string())
}

impl Windows {
    pub fn connect_or_start(dir: &Path) -> Result<Self, TransportError> {
        Self::connect_or_start_with(dir, &daemon_path().map_err(unavailable)?)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "daemon startup is bounded by real time"
    )]
    pub fn connect_or_start_with(dir: &Path, daemon: &Path) -> Result<Self, TransportError> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut start_at = Instant::now();
        loop {
            match Self::attempt(dir, PROTOCOL_VERSION) {
                Ok(client) => return Ok(client),
                Err(error) if !matches!(error, TransportError::Unavailable(_)) => {
                    return Err(error);
                }
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => {}
            }
            if Instant::now() >= start_at {
                Command::new(daemon)
                    .env("REXX_API_DIR", dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(unavailable)?;
                start_at = Instant::now() + Duration::from_millis(250);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn connect_version(dir: &Path, version: u32) -> Result<Self, TransportError> {
        Self::attempt(dir, version)
    }

    fn attempt(dir: &Path, version: u32) -> Result<Self, TransportError> {
        let account = sys::account().map_err(unavailable)?;
        // Identification-only QoS prevents an unrelated pipe server from impersonating this client.
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(pipe_name(dir, &account, version))
            .map_err(|error| {
                if error.kind() == io::ErrorKind::PermissionDenied {
                    TransportError::NotPrivate {
                        dir: dir.display().to_string(),
                    }
                } else {
                    unavailable(error)
                }
            })?;
        let raw = DuplexPipeStream::try_from(std::os::windows::io::OwnedHandle::from(handle))
            .map_err(|error| unavailable(io::Error::other(format!("{error:?}"))))?;
        if sys::server_account(&raw).ok().as_deref() != Some(&account) {
            return Err(TransportError::NotPrivate {
                dir: dir.display().to_string(),
            });
        }
        let mut pipe = Pipe(Arc::new(raw));
        pipe.write_all(&wire::hello(version)).map_err(unavailable)?;
        let mut welcome = [0; wire::WELCOME_LENGTH];
        pipe.hello(&mut welcome).map_err(unavailable)?;
        let (accepted, theirs) = wire::read_welcome(&welcome);
        if !accepted || theirs != version {
            return Err(TransportError::Refused {
                ours: version,
                theirs,
            });
        }
        let calls = Arc::new(Mutex::new(Calls::default()));
        let closing = Arc::new(AtomicBool::new(false));
        let reader = {
            let mut pipe = pipe.clone();
            let calls = Arc::clone(&calls);
            let closing = Arc::clone(&closing);
            thread::Builder::new()
                .name("rexx-api".to_owned())
                .spawn(move || {
                    while !closing.load(Ordering::Acquire) {
                        let Ok(Some((call, body))) = wire::read_frame(&mut pipe) else {
                            break;
                        };
                        let Ok(reply) = wire::decode_reply(&body) else {
                            break;
                        };
                        if let Some(waiter) = calls.lock().expect("call lock").waiters.remove(&call)
                        {
                            let _ = waiter.send(reply);
                        }
                    }
                    let mut state = calls.lock().expect("call lock");
                    state.closed = true;
                    state.waiters.clear();
                })
                .map_err(unavailable)?
        };
        Ok(Self {
            pipe: Mutex::new(pipe),
            calls,
            closing,
            reader: Some(reader),
        })
    }

    pub fn stop(dir: &Path) -> Result<bool, TransportError> {
        let mut client = match Self::attempt(dir, PROTOCOL_VERSION) {
            Ok(client) => client,
            Err(TransportError::Unavailable(_)) => return Ok(false),
            Err(error) => return Err(error),
        };
        client.send(0, &wire::encode_stop()).map_err(unavailable)?;
        if let Some(reader) = client.reader.take() {
            let _ = reader.join();
        }
        Ok(true)
    }

    fn send(&self, call: u64, body: &[u8]) -> io::Result<()> {
        self.pipe
            .lock()
            .expect("send lock")
            .write_all(&wire::frame(call, body))
    }
}

/// The `rxapi.exe` a client starts: the one `REXX_API_DAEMON` names where it is set, else the
/// first file among [`daemon_candidates`], else the one beside this program, whose start then
/// fails as no service.
fn daemon_path() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("REXX_API_DAEMON") {
        return Ok(PathBuf::from(path));
    }
    let program = std::env::current_exe()?;
    let here = std::env::current_dir()?;
    let found = daemon_candidates(
        crate::module_path::own_file(),
        Some(program.clone()),
        &std::env::var_os("PATH").unwrap_or_default(),
        &here,
    )
    .into_iter()
    .find(|candidate| candidate.is_file());
    Ok(found.unwrap_or_else(|| program.with_file_name("rxapi.exe")))
}

/// Where a client looks for `rxapi.exe`, in order (`r[util.macrospace.service.deviation.309]`):
/// the directory of `module`, the library this code is loaded from, where an installation keeps
/// its libraries beside its programs; the directory of `program`, the running program; and each
/// directory of `path`, a relative one taken from `here`. ooRexx looks in the same three places
/// in the same order on Windows.
fn daemon_candidates(
    module: Option<PathBuf>,
    program: Option<PathBuf>,
    path: &std::ffi::OsStr,
    here: &Path,
) -> Vec<PathBuf> {
    let beside_module = module.and_then(|file| Some(file.parent()?.join("rxapi.exe")));
    let beside_program = program.and_then(|exe| Some(exe.parent()?.join("rxapi.exe")));
    beside_module
        .into_iter()
        .chain(beside_program)
        .chain(std::env::split_paths(path).map(|dir| here.join(dir).join("rxapi.exe")))
        .collect()
}

impl Transport for Windows {
    fn call_cancellable(
        &self,
        request: Request,
        token: &CancelToken,
    ) -> Result<Reply, TransportError> {
        let lost = || TransportError::Unavailable("the connection is closed".to_owned());
        let mut started = token.started();
        if started.cancelled {
            return Ok(Reply::Cancelled);
        }
        let (sender, receiver) = mpsc::channel();
        let call = {
            let mut calls = self.calls.lock().expect("call lock");
            if calls.closed {
                return Err(lost());
            }
            calls.next += 1;
            let call = calls.next;
            calls.waiters.insert(call, sender);
            call
        };
        started.call = Some(call);
        if self.send(call, &wire::encode_request(&request)).is_err() {
            self.calls.lock().expect("call lock").waiters.remove(&call);
            return Err(lost());
        }
        drop(started);
        receiver.recv().map_err(|_| lost())
    }
}

impl Drop for Windows {
    #[expect(
        clippy::disallowed_methods,
        reason = "cancelling pending Windows I/O waits for the reader thread"
    )]
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
        if let Some(reader) = self.reader.take() {
            if let Ok(pipe) = self.pipe.get_mut() {
                while !reader.is_finished() {
                    sys::cancel(&*pipe.0);
                    thread::sleep(Duration::from_millis(2));
                }
            }
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(api: Option<&str>, local: Option<&str>) -> PathBuf {
        choose_dir(api.map(Into::into), local.map(Into::into), || {
            PathBuf::from(r"C:\t")
        })
    }

    /// The library's directory comes first, then the program's, then each directory of `PATH`,
    /// a relative one taken from the current directory.
    #[test]
    // spec: util.macrospace.service.deviation.309
    fn rxapi_is_looked_for_beside_the_library_then_beside_the_program_then_on_path() {
        assert_eq!(
            daemon_candidates(
                Some(PathBuf::from(r"C:\install\bin\rexx.dll")),
                Some(PathBuf::from(r"C:\app\host.exe")),
                std::ffi::OsStr::new(r"C:\tools;sub"),
                Path::new(r"C:\work"),
            ),
            [
                PathBuf::from(r"C:\install\bin\rxapi.exe"),
                PathBuf::from(r"C:\app\rxapi.exe"),
                PathBuf::from(r"C:\tools\rxapi.exe"),
                PathBuf::from(r"C:\work\sub\rxapi.exe"),
            ]
        );
        assert_eq!(
            daemon_candidates(
                None,
                Some(PathBuf::from(r"C:\app\host.exe")),
                std::ffi::OsStr::new(r"C:\tools"),
                Path::new(r"C:\work"),
            ),
            [
                PathBuf::from(r"C:\app\rxapi.exe"),
                PathBuf::from(r"C:\tools\rxapi.exe"),
            ]
        );
    }

    /// An empty `REXX_API_DIR` or `LOCALAPPDATA` is unset, as on Unix.
    #[test]
    fn the_directory_comes_from_the_override_then_local_app_data_then_temp() {
        assert_eq!(dir(Some(r"C:\a"), Some(r"C:\l")), Path::new(r"C:\a"));
        assert_eq!(dir(None, Some(r"C:\l")), Path::new(r"C:\l\correxxt"));
        assert_eq!(dir(None, None), Path::new(r"C:\t\correxxt"));
        assert_eq!(dir(Some(""), Some(r"C:\l")), Path::new(r"C:\l\correxxt"));
        assert_eq!(dir(Some(""), Some("")), Path::new(r"C:\t\correxxt"));
    }
}

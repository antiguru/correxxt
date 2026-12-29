use super::*;

/// **A write to a file runs apart from a megabyte on**, and one to a pipe from the length that
/// reaches its descriptor, or at once where the pipe has no room.
#[test]
#[cfg(unix)]
fn which_writes_run_apart() {
    let path = std::env::temp_dir().join(format!("correxxt-long-io-{}", std::process::id()));
    let file = std::fs::File::create(&path).expect("a file");
    let open = OpenFile::new(file, 1, false, true);
    assert!(!runs_apart(&open, LONG - 1));
    assert!(runs_apart(&open, LONG));
    let _ = std::fs::remove_file(&path);

    let (reader, writer) = std::io::pipe().expect("a pipe");
    let pipe = OpenFile::new(
        std::fs::File::from(std::os::fd::OwnedFd::from(writer)),
        1,
        true,
        true,
    );
    assert!(!runs_apart(&pipe, correxxt_core::STREAM_BUFFER));
    assert!(runs_apart(&pipe, correxxt_core::STREAM_BUFFER + 1));
    rustix::fs::fcntl_setfl(pipe.file(), rustix::fs::OFlags::NONBLOCK)
        .expect("a writer that never waits");
    let mut filled = pipe.file();
    while std::io::Write::write(&mut filled, &[b'x'; 4096]).is_ok() {}
    assert!(runs_apart(&pipe, 1));
    drop(reader);
}

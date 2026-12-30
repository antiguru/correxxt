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

/// **A halted write to a pipe is signalled until it has ended**, more slowly once
/// [`super::super::FIFO_HALT_TRIES`] signals have not ended it, and stays told to stop, so that a
/// write that a reader lets go on for a while after the halt stops once the pipe takes nothing
/// more. No signal goes out before a halt.
#[test]
#[cfg(unix)]
fn a_halted_write_is_signalled_until_it_ends() {
    let mut halting = Halting {
        stop: Arc::new(AtomicBool::new(false)),
        writer: Arc::new(Mutex::from(None)),
        tries: 0,
    };
    assert_eq!(signal_writer(&mut halting, false), None);
    assert!(!halting.stop.load(Ordering::SeqCst));
    assert_eq!(
        signal_writer(&mut halting, true),
        Some(super::super::FIFO_HALT_PAUSE)
    );
    for _ in 1..super::super::FIFO_HALT_TRIES {
        assert_eq!(
            signal_writer(&mut halting, false),
            Some(super::super::FIFO_HALT_PAUSE)
        );
    }
    for _ in 0..1000 {
        assert_eq!(signal_writer(&mut halting, false), Some(SLOW_HALT_PAUSE));
        assert!(halting.stop.load(Ordering::SeqCst));
    }
}

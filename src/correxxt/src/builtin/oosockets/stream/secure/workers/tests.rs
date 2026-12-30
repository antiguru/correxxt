use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// A spawn that starts no thread and drops the work.
fn pretend(_: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    Ok(())
}

fn refuse(_: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    Err(std::io::Error::from_raw_os_error(11))
}

/// Where no thread runs and none can be started, the job is refused, not run
/// by the caller.
#[test]
fn a_job_no_thread_can_run_is_refused() {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static POOL: Mutex<Pool> = Mutex::new(Pool::new());
    let (sent, got) = mpsc::channel::<()>();
    let job: Job = Box::new(move || {
        let _ = sent.send(());
    });
    assert!(submit(&POOL, job, refuse).is_err());
    assert!(got.try_recv().is_err(), "the refused job did not run");
    assert!(lock(&POOL).queue.is_empty());
}

/// Where a thread runs, a job is queued for it even if no other can start.
#[test]
fn a_running_thread_takes_a_job_no_new_thread_can() {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static POOL: Mutex<Pool> = Mutex::new(Pool::new());
    assert!(submit(&POOL, Box::new(|| {}), pretend).is_ok());
    assert!(submit(&POOL, Box::new(|| {}), refuse).is_ok());
    let guard = lock(&POOL);
    assert_eq!((guard.workers, guard.queue.len()), (1, 2));
}

/// However many jobs wait, at most `WORKERS` threads are started.
#[test]
fn the_threads_are_bounded() {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static POOL: Mutex<Pool> = Mutex::new(Pool::new());
    let mut started = 0;
    for _ in 0..3 * WORKERS {
        let spawn = |work| {
            started += 1;
            pretend(work)
        };
        assert!(submit(&POOL, Box::new(|| {}), spawn).is_ok());
    }
    assert_eq!(started, WORKERS);
    assert_eq!(lock(&POOL).workers, WORKERS);
}

/// Jobs run on the pool's threads, and the threads end once the queue is
/// empty; a job that panics does not keep its thread counted.
#[test]
fn jobs_run_and_the_threads_end() {
    #[expect(clippy::disallowed_methods, reason = "no fork meets a test's own")]
    static POOL: Mutex<Pool> = Mutex::new(Pool::new());
    let run = |job: Job| submit(&POOL, job, start);
    let (sent, got) = mpsc::channel::<usize>();
    let panicking: Job = Box::new(|| panic!("a job panicked, as this test asks"));
    assert!(run(panicking).is_ok());
    for at in 0..2 * WORKERS {
        let sent = sent.clone();
        assert!(
            run(Box::new(move || {
                let _ = sent.send(at);
            }))
            .is_ok()
        );
    }
    let mut seen: Vec<usize> = (0..2 * WORKERS)
        .map(|_| got.recv_timeout(Duration::from_secs(10)).unwrap())
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..2 * WORKERS).collect::<Vec<_>>());
    let deadline = crate::sync::now() + Duration::from_secs(10);
    while lock(&POOL).workers > 0 {
        assert!(crate::sync::now() < deadline, "the threads end");
        #[expect(
            clippy::disallowed_methods,
            reason = "a test waits in real time for the pool's threads to end"
        )]
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lock(&POOL).busy, 0);
}

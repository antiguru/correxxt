//! Shared state for Windows console input.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

/// A byte returned by SysGetKey and the character to echo, if any.
pub(crate) type ConsoleKey = (Option<u8>, Vec<u8>);

/// The answer that a worker hands to the activity that waits for it, unless the activity stops
/// waiting first. The two exclude each other, so an answer reaches the activity or goes back to
/// the worker, and none is lost between them.
pub(crate) struct Handover<T> {
    answer: Mutex<Option<T>>,
    stopped: AtomicBool,
}

impl<T> Default for Handover<T> {
    fn default() -> Self {
        Handover {
            answer: Mutex::from(None),
            stopped: AtomicBool::new(false),
        }
    }
}

impl<T> Handover<T> {
    /// Hands over `answer`, or gives it back once the activity has stopped waiting.
    pub(crate) fn give(&self, answer: T) -> Result<(), T> {
        let mut given = self.answer.lock().expect("a worker's answer");
        if self.stopped.load(Ordering::Relaxed) {
            return Err(answer);
        }
        *given = Some(answer);
        Ok(())
    }

    /// Ends the wait, with the answer if one was given.
    pub(crate) fn stop(&self) -> Option<T> {
        let mut given = self.answer.lock().expect("a worker's answer");
        self.stopped.store(true, Ordering::Relaxed);
        given.take()
    }

    /// Whether an answer was given that the activity has not taken.
    pub(crate) fn given(&self) -> bool {
        self.answer.lock().expect("a worker's answer").is_some()
    }

    /// Set once the activity has stopped waiting, for a worker that polls it.
    pub(crate) fn stopped(&self) -> &AtomicBool {
        &self.stopped
    }
}

#[derive(Default)]
pub(crate) struct ConsoleInput {
    /// The keys that were read for a wait that had ended, before `bytes`.
    kept: std::collections::VecDeque<ConsoleKey>,
    pub(crate) bytes: std::collections::VecDeque<u8>,
    pub(crate) high_surrogate: Option<u16>,
}

impl ConsoleInput {
    /// Keeps `key` for the next call, before the bytes that follow it.
    pub(crate) fn keep(&mut self, key: ConsoleKey) {
        self.kept.push_back(key);
    }

    /// Keeps the `key` that [`Self::unread`] gave, before the other keys that are kept.
    pub(crate) fn put_back(&mut self, key: ConsoleKey) {
        self.kept.push_front(key);
    }

    /// What a call finds without reading the console.
    pub(crate) fn unread(&mut self) -> Option<ConsoleKey> {
        self.kept
            .pop_front()
            .or_else(|| Some((Some(self.bytes.pop_front()?), Vec::new())))
    }

    pub(crate) fn character(&mut self, unit: u16) -> Option<([u16; 2], usize)> {
        if (0xd800..=0xdbff).contains(&unit) {
            self.high_surrogate = Some(unit);
            return None;
        }
        let high = self.high_surrogate.take();
        if (0xdc00..=0xdfff).contains(&unit)
            && let Some(high) = high
        {
            return Some(([high, unit], 2));
        }
        Some(([unit, 0], 1))
    }
}

#[cfg(test)]
mod tests {
    use super::{ConsoleInput, Handover};
    use std::sync::Mutex;

    #[test]
    fn an_answer_goes_to_the_activity_or_back_to_the_worker() {
        let first = Handover::default();
        assert_eq!(first.give('a'), Ok(()));
        assert!(first.given());
        assert_eq!(first.stop(), Some('a'), "given before the stop");
        let second = Handover::default();
        assert_eq!(second.stop(), None);
        assert_eq!(second.give('b'), Err('b'), "given after the stop");
        assert!(!second.given());
    }

    #[test]
    fn a_kept_key_comes_before_its_other_bytes() {
        let mut input = ConsoleInput::default();
        input.bytes.extend(b"yz");
        input.keep((Some(b'x'), b"xyz".to_vec()));
        assert_eq!(input.unread(), Some((Some(b'x'), b"xyz".to_vec())));
        assert_eq!(input.unread(), Some((Some(b'y'), Vec::new())));
        assert_eq!(input.unread(), Some((Some(b'z'), Vec::new())));
        assert_eq!(input.unread(), None);
    }

    #[test]
    fn a_key_that_is_put_back_stays_the_next_one() {
        let mut input = ConsoleInput::default();
        input.keep((Some(b'x'), Vec::new()));
        input.keep((Some(b'y'), Vec::new()));
        let first = input.unread().unwrap();
        input.put_back(first);
        assert_eq!(input.unread(), Some((Some(b'x'), Vec::new())));
        assert_eq!(input.unread(), Some((Some(b'y'), Vec::new())));
    }

    #[test]
    fn a_second_worker_completes_the_first_workers_character() {
        let input = Mutex::<ConsoleInput>::default();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let mut input = input.lock().unwrap();
                    assert!(input.character(0xd83d).is_none());
                    assert!(input.bytes.is_empty());
                })
                .join()
                .unwrap();
            scope
                .spawn(|| {
                    let mut input = input.lock().unwrap();
                    let (units, count) = input.character(0xde00).expect("a complete character");
                    assert_eq!(String::from_utf16(&units[..count]).unwrap(), "\u{1f600}");
                    assert!(input.high_surrogate.is_none());
                })
                .join()
                .unwrap();
        });
    }
}

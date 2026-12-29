//! Whether Apple's system started this process with raised rights.
//!
//! macOS marks a process that it started set-user-id or set-group-id, and keeps the mark after the
//! process sets its real ids to its effective ones, which the ids alone cannot show. Neither the
//! standard library nor `rustix` asks for the mark, so `issetugid` is called here: this is the
//! `unsafe` call of this module.
// The one call of the system's C library.
#![allow(unsafe_code)]

/// Whether the system marks this process as started with rights that whoever started it lacks:
/// set-user-id or set-group-id, also after the process has changed its ids.
pub(crate) fn started_raised() -> bool {
    // SAFETY: `issetugid` takes no arguments and reads the process's own mark only; it has no
    // error case and touches no memory of the caller's.
    unsafe { libc::issetugid() != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A test process is not marked as raised**, so the mark is read the right way round.
    #[test]
    fn a_plain_process_is_not_marked() {
        assert!(!started_raised());
    }
}

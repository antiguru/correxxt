//! Whether the system started this process with raised rights.
//!
//! Linux marks a process that it starts set-user-id, set-group-id or with file capabilities, and
//! macOS one that it starts set-user-id or set-group-id. The mark stays after the process sets its
//! real ids to its effective ones, which the ids alone cannot show. Neither the standard library nor
//! `rustix` asks for it, so the system's C library is called here, with one `unsafe` call on each
//! system.
// The calls of the system's C library.
#![allow(unsafe_code)]

/// Whether Linux started this process in secure mode, as it does a program that is set-user-id or
/// set-group-id or has file capabilities, also after the process has changed its ids.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn started_secure() -> bool {
    // `/proc/self/auxv` lists the same value, but a process in secure mode that does not run as root
    // cannot open it, and neither can one that root started and that changed its user.
    //
    // SAFETY: `getauxval` takes a number and answers a number from the vector that the kernel gave
    // the process at its start; for a number that is not in it, it answers 0. It touches no memory
    // of the caller's.
    unsafe { libc::getauxval(libc::AT_SECURE) != 0 }
}

/// Whether macOS marks this process as started with rights that whoever started it lacks:
/// set-user-id or set-group-id, also after the process has changed its ids.
#[cfg(target_vendor = "apple")]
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
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert!(!started_secure());
        #[cfg(target_vendor = "apple")]
        assert!(!started_raised());
    }
}

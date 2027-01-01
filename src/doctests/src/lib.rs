//! Rustdoc runs the repository's Rust examples against the public host API.

#[cfg(doctest)]
include!(concat!(env!("OUT_DIR"), "/chapters.rs"));

// The compile-fail witnesses belong to the unpublished external consumer,
// not to the user-facing API reference. Each names one internal-only item.
#[cfg(doctest)]
mod host_boundary {
    //! C ABI and command-line plumbing are not Rust host builders.
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().with_classic_thread(0);
    //! ```
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().with_outside_host();
    //! ```
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().with_exits(Vec::new());
    //! ```
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().with_syscargs(Vec::new(), 1);
    //! ```
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().without_syscargs();
    //! ```
    //!
    //! ```compile_fail,E0624
    //! let _ = correxxt::Invocation::none().with_default_options(Vec::new(), 0);
    //! ```
    //!
    //! ```compile_fail,E0603
    //! let _ = correxxt::parse_hash_seed(b"42");
    //! ```
    //!
    //! ```compile_fail,E0603
    //! let _ = correxxt::unbuffered_requested();
    //! ```
    //!
    //! The public builder still supplies omitted and binary-valued arguments,
    //! the start type and an explicit heap limit to a non-UTF-8-named program.
    //!
    //! ```
    //! use correxxt::{Invocation, StartType, run_program_named};
    //!
    //! let invocation = Invocation::none()
    //!     .with_arguments(vec![None, Some(vec![0, 255])])
    //!     .with_start(StartType::Function)
    //!     .with_heap_limit(64 * 1024 * 1024);
    //! let outcome = run_program_named(b"control-\xff.rex", b"return arg(2)".to_vec(), invocation);
    //! assert_eq!(outcome.result.as_deref(), Some(&[0, 255][..]));
    //! assert_eq!(outcome.error, None);
    //! ```
}

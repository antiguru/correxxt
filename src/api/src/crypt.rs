#![allow(unsafe_code)]

//! The system's own password hashing, which `SysCrypt` calls
//! (`r[rxunixsys.syscrypt.answer]`). Which settings a hash can be made with is
//! the system's choice.
//!
//! * Linux: `crypt_r` of the crypt library, which is loaded at the first
//!   [`Crypt::of_system`] and stays loaded, so the interpreter runs on a system
//!   without one.
//! * macOS: `crypt` of the system library, which has no `crypt_r`. `crypt`
//!   answers in storage that every call shares, so the calls made here take
//!   turns.
//!
//! The `unsafe` here is sound on these terms, all checkable in this file: each
//! function is called at the signature `crypt(3)` declares; both strings end in
//! a NUL and outlive the call; and the answer is null or a NUL-terminated
//! string that is copied before its storage is used again. For `crypt_r` that
//! storage is a data area that is zeroed, as its first use asks, aligned for any
//! type, writable, used by one call alone and at least as large as any known
//! `struct crypt_data` (`DATA_SIZE`). For `crypt` a lock is held from the call
//! until the answer is copied. It keeps apart the calls made here alone: nothing
//! else in correxxt calls `crypt`, and a native library that calls it on another
//! thread at the same moment could still change the answer while it is copied.

use std::ffi::{CStr, CString, c_char};

pub use system::Crypt;
#[cfg(target_os = "macos")]
pub(crate) use system::turn;

/// How a hash ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crypted {
    /// The hash, which begins with the setting it was made with.
    Hash(Vec<u8>),
    /// The system refused the text or the setting.
    Refused {
        /// What it answered: a string that is no hash, such as `*0`, or the
        /// null string where it answered a null pointer.
        answer: Vec<u8>,
        /// The `errno` it set, or 0 where it set none.
        errno: i32,
    },
}

/// `text` up to its first NUL byte.
fn c_string(text: &[u8]) -> CString {
    let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    CString::new(text).expect("the text was cut at its first NUL")
}

/// Overwrites `memory`, which held a password or what a hash made of it, before
/// it is freed.
fn wipe<T: Copy + Default>(mut memory: Vec<T>) {
    memory.fill(T::default());
    std::hint::black_box(&memory);
}

/// Sets this thread's `errno` to 0, so that a refusal that sets none does not
/// report an earlier error.
fn clear_errno() {
    // SAFETY: the function answers this thread's own `errno`.
    #[cfg(target_os = "linux")]
    unsafe {
        *libc::__errno_location() = 0;
    }
    // SAFETY: as above.
    #[cfg(target_os = "macos")]
    unsafe {
        *libc::__error() = 0;
    }
}

/// What a call that has just returned `answer` on this thread ended with.
///
/// # Safety
/// `answer` is null or a NUL-terminated string that stays as it is until this
/// function returns.
unsafe fn crypted(answer: *const c_char) -> Crypted {
    // Read before anything else can change it.
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    let answer = if answer.is_null() {
        Vec::new()
    } else {
        // SAFETY: the caller's guarantee.
        unsafe { CStr::from_ptr(answer) }.to_bytes().to_vec()
    };
    match answer.first() {
        None | Some(b'*') => Crypted::Refused { answer, errno },
        Some(_) => Crypted::Hash(answer),
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::ffi::{CStr, c_char, c_void};
    use std::sync::OnceLock;

    use super::{Crypted, c_string, clear_errno, crypted, wipe};

    /// `crypt_r` as `crypt(3)` declares it, its `struct crypt_data` opaque.
    pub(super) type CryptR =
        unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> *mut c_char;

    /// The file names of the crypt library, tried in order: the one libxcrypt
    /// has without the obsolete functions, then the one it shares with glibc's
    /// own library.
    pub(super) const LIBRARIES: &[&str] = &["libcrypt.so.2", "libcrypt.so.1"];

    /// The bytes of the data area handed to `crypt_r`. `struct crypt_data` is
    /// 131,232 bytes in glibc and libxcrypt before 4.2, 32,768 bytes in
    /// libxcrypt since, and 260 in musl.
    const DATA_SIZE: usize = 256 * 1024;

    /// The system's `crypt_r`.
    #[derive(Clone, Copy)]
    pub struct Crypt(CryptR);

    impl Crypt {
        /// The one of the system's crypt library, which the first call loads;
        /// `None` where there is no such library, or one without `crypt_r`.
        #[must_use]
        pub fn of_system() -> Option<Crypt> {
            static CRYPT_R: OnceLock<Option<CryptR>> = OnceLock::new();
            crate::once::once(&CRYPT_R, || find(LIBRARIES)).map(Crypt)
        }

        /// Hashes `text` with `setting`. Both are read up to their first NUL
        /// byte.
        #[must_use]
        pub fn hash(self, text: &[u8], setting: &[u8]) -> Crypted {
            let text = c_string(text);
            let mut data = data_area();
            let hashed = call(self.0, &text, &c_string(setting), &mut data);
            wipe(text.into_bytes());
            wipe(data);
            hashed
        }
    }

    /// A zeroed area for one call, of [`DATA_SIZE`] bytes.
    pub(super) fn data_area() -> Vec<u128> {
        vec![0; DATA_SIZE.div_ceil(size_of::<u128>())]
    }

    /// `crypt_r` of the first of `libraries` that loads and has one. The
    /// library stays loaded, so the address stays good.
    pub(super) fn find(libraries: &[&str]) -> Option<CryptR> {
        libraries.iter().find_map(|name| {
            // SAFETY: the name is one of the crypt library's own, found on the
            // loader's search path. Loading it runs the initialisers of the
            // library a program linked with `-lcrypt` starts with.
            let library = unsafe { libloading::Library::new(*name) }.ok()?;
            // SAFETY: `crypt_r` has this signature in every crypt library.
            let crypt_r = *unsafe { library.get::<CryptR>(b"crypt_r\0") }.ok()?;
            std::mem::forget(library);
            Some(crypt_r)
        })
    }

    /// One call of `crypt_r`, with `data` for its area alone.
    pub(super) fn call(crypt_r: CryptR, text: &CStr, setting: &CStr, data: &mut [u128]) -> Crypted {
        assert!(size_of_val(data) >= DATA_SIZE, "a whole data area");
        clear_errno();
        // SAFETY: the terms at the top of this file. The answer lies in `data`,
        // which stays borrowed until it is copied.
        unsafe {
            crypted(crypt_r(
                text.as_ptr(),
                setting.as_ptr(),
                data.as_mut_ptr().cast::<c_void>(),
            ))
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::c_char;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::{Crypted, c_string, clear_errno, crypted, wipe};

    mod c {
        use super::c_char;

        unsafe extern "C" {
            /// `crypt(3)` of the system library every program is linked with.
            pub(super) fn crypt(text: *const c_char, setting: *const c_char) -> *mut c_char;
        }
    }

    /// The turn of one call. The lock guards the C library's storage, which a
    /// panic cannot leave half written.
    pub(crate) fn turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The system's `crypt`.
    #[derive(Clone, Copy)]
    pub struct Crypt(());

    impl Crypt {
        /// Every macOS has `crypt`, so the answer is never `None`.
        #[must_use]
        pub fn of_system() -> Option<Crypt> {
            Some(Crypt(()))
        }

        /// Hashes `text` with `setting`, one call at a time. Both are read up
        /// to their first NUL byte.
        #[must_use]
        pub fn hash(self, text: &[u8], setting: &[u8]) -> Crypted {
            let (text, setting) = (c_string(text), c_string(setting));
            let turn = turn();
            clear_errno();
            // SAFETY: the terms at the top of this file. `turn` is held until
            // the answer is copied.
            let hashed = unsafe { crypted(c::crypt(text.as_ptr(), setting.as_ptr())) };
            drop(turn);
            wipe(text.into_bytes());
            hashed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn crypt(text: &[u8], setting: &[u8]) -> Option<Crypted> {
        Some(Crypt::of_system()?.hash(text, setting))
    }

    /// A text, a setting and the hash the two have wherever the setting is
    /// supported. macOS makes the traditional hashes alone.
    const HASHES: &[(&[u8], &[u8], &[u8])] = &[
        (b"abc", b"ab", b"abFZSxKKdq5s6"),
        (b"abcdefgh", b"ab", b"abYH7TYgEKz2Q"),
        #[cfg(target_os = "linux")]
        (b"abc", b"$1$salt$", b"$1$salt$Ix0K7gMcCieLMZGthf6yT1"),
        #[cfg(target_os = "linux")]
        (
            b"abc",
            b"$6$salt$",
            b"$6$salt$i1etou/cjGIhaFRAAe9Ovyu8VW7eoR4C1h8EpVn8PpPcvBVwfsaYgJRGnPhBZyT5Z3JenrlmY/p02tjS7Gl0w/",
        ),
    ];

    #[test]
    fn a_known_text_has_its_known_hash() {
        for (text, setting, hash) in HASHES {
            assert_eq!(crypt(text, setting), Some(Crypted::Hash(hash.to_vec())));
        }
    }

    /// The storage of an answer is its call's own while it is copied: with it
    /// shared, calls on several threads answer each other's hashes.
    #[test]
    fn calls_on_several_threads_keep_apart() {
        std::thread::scope(|scope| {
            for (text, setting, hash) in HASHES.iter().cycle().take(8) {
                scope.spawn(move || {
                    for _ in 0..200 {
                        assert_eq!(crypt(text, setting), Some(Crypted::Hash(hash.to_vec())));
                    }
                });
            }
        });
    }
}

#[cfg(all(test, target_os = "linux"))]
mod crypt_r_tests {
    use std::ffi::c_void;

    use super::system::{LIBRARIES, call, data_area, find};
    use super::tests::crypt;
    use super::*;

    unsafe extern "C" fn answers_null(
        _text: *const c_char,
        _setting: *const c_char,
        _data: *mut c_void,
    ) -> *mut c_char {
        std::ptr::null_mut()
    }

    #[test]
    fn a_refused_setting_is_told_apart_from_a_hash() {
        let Some(Crypted::Refused { errno, .. }) = crypt(b"abc", b"!!") else {
            panic!("a hash with a setting that is none");
        };
        assert_eq!(errno, libc::EINVAL);
    }

    /// A null answer is a refusal, and the `errno` of an earlier error is not
    /// taken for its own.
    #[test]
    fn a_null_answer_is_a_refusal() {
        std::fs::File::open("/nonexistent/crypt").expect_err("no such file");
        let refused = call(answers_null, c"abc", c"ab", &mut data_area());
        let expected = Crypted::Refused {
            answer: Vec::new(),
            errno: 0,
        };
        assert_eq!(refused, expected);
    }

    /// The library writes nothing in the upper half of the data area, so its
    /// `struct crypt_data` is well inside it.
    #[test]
    fn the_data_area_holds_the_librarys_structure() {
        let crypt_r = find(LIBRARIES).expect("a crypt library");
        for (text, setting) in [
            (c"abc", c"ab"),
            (c"abc", c"$1$salt$"),
            (c"abc", c"$6$salt$"),
        ] {
            let mut data = data_area();
            let half = data.len() / 2 + 64;
            data[half..].fill(u128::MAX);
            call(crypt_r, text, setting, &mut data);
            assert!(data[..half].iter().any(|word| *word != 0));
            assert!(data[half..].iter().all(|word| *word == u128::MAX));
        }
    }

    #[test]
    fn a_library_that_is_not_there_is_not_found() {
        assert!(find(&["libcrypt-correxxt-none.so"]).is_none());
        assert!(find(&["libcrypt-correxxt-none.so", LIBRARIES[1]]).is_some());
    }
}

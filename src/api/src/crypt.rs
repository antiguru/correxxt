#![allow(unsafe_code)]

//! The system's `crypt_r`, which `SysCrypt` hashes with
//! (`r[rxunixsys.syscrypt.answer]`).
//!
//! The crypt library is loaded at the first hash and stays loaded, so a
//! program that hashes nothing runs on a system without one. Which settings a
//! hash can be made with is that library's choice.
//!
//! The `unsafe` here is sound on these terms, all checkable in this file:
//! `crypt_r` is called at the signature `crypt(3)` declares; both strings end
//! in a NUL and outlive the call; the data area is zeroed, as its first use
//! asks, aligned for any type, writable, used by this call alone and at least
//! as large as any known `struct crypt_data` ([`DATA_SIZE`]); and the answer
//! is null or a NUL-terminated string that is copied before the area is freed.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;

/// `crypt_r` as `crypt(3)` declares it, its `struct crypt_data` opaque.
type CryptR = unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void) -> *mut c_char;

/// The file names of the crypt library, tried in order: the one libxcrypt has
/// without the obsolete functions, then the one it shares with glibc's own
/// library.
const LIBRARIES: &[&str] = &["libcrypt.so.2", "libcrypt.so.1"];

/// The bytes of the data area handed to `crypt_r`. `struct crypt_data` is
/// 131,232 bytes in glibc and libxcrypt before 4.2, 32,768 bytes in libxcrypt
/// since, and 260 in musl.
const DATA_SIZE: usize = 256 * 1024;

/// How a hash ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Crypted {
    /// The hash, which begins with the setting it was made with.
    Hash(Vec<u8>),
    /// The library refused the text or the setting.
    Refused {
        /// What it answered: a string that is no hash, such as `*0`, or the
        /// null string where it answered a null pointer.
        answer: Vec<u8>,
        /// The `errno` it left.
        errno: i32,
    },
}

/// Hashes `text` with `setting` through the system's `crypt_r`; `None` where
/// the system has no crypt library, or one without `crypt_r`. Both are read
/// up to their first NUL byte.
#[must_use]
pub fn crypt(text: &[u8], setting: &[u8]) -> Option<Crypted> {
    static CRYPT_R: OnceLock<Option<CryptR>> = OnceLock::new();
    let crypt_r = (*CRYPT_R.get_or_init(|| find(LIBRARIES)))?;
    let mut data = data_area();
    Some(call(
        crypt_r,
        &c_string(text),
        &c_string(setting),
        &mut data,
    ))
}

/// `text` up to its first NUL byte.
fn c_string(text: &[u8]) -> CString {
    let text = text.split(|byte| *byte == 0).next().unwrap_or_default();
    CString::new(text).expect("the text was cut at its first NUL")
}

/// A zeroed area for one call, of [`DATA_SIZE`] bytes.
fn data_area() -> Vec<u128> {
    vec![0; DATA_SIZE.div_ceil(size_of::<u128>())]
}

/// `crypt_r` of the first of `libraries` that loads and has one. The library
/// stays loaded, so the address stays good.
fn find(libraries: &[&str]) -> Option<CryptR> {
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
fn call(crypt_r: CryptR, text: &CStr, setting: &CStr, data: &mut [u128]) -> Crypted {
    assert!(size_of_val(data) >= DATA_SIZE, "a whole data area");
    // SAFETY: the terms at the top of this file.
    let answer = unsafe {
        crypt_r(
            text.as_ptr(),
            setting.as_ptr(),
            data.as_mut_ptr().cast::<c_void>(),
        )
    };
    // Read before anything else can change it.
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    let answer = if answer.is_null() {
        Vec::new()
    } else {
        // SAFETY: an answer that is not null is a NUL-terminated string in
        // `data`, which is still borrowed here.
        unsafe { CStr::from_ptr(answer) }.to_bytes().to_vec()
    };
    match answer.first() {
        None | Some(b'*') => Crypted::Refused { answer, errno },
        Some(_) => Crypted::Hash(answer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text, a setting and the hash the two have in every library that
    /// supports the setting.
    const HASHES: &[(&[u8], &[u8], &[u8])] = &[
        (b"abc", b"ab", b"abFZSxKKdq5s6"),
        (b"abc", b"$1$salt$", b"$1$salt$Ix0K7gMcCieLMZGthf6yT1"),
        (
            b"abc",
            b"$6$salt$",
            b"$6$salt$i1etou/cjGIhaFRAAe9Ovyu8VW7eoR4C1h8EpVn8PpPcvBVwfsaYgJRGnPhBZyT5Z3JenrlmY/p02tjS7Gl0w/",
        ),
    ];

    unsafe extern "C" fn answers_null(
        _text: *const c_char,
        _setting: *const c_char,
        _data: *mut c_void,
    ) -> *mut c_char {
        std::ptr::null_mut()
    }

    #[test]
    fn a_known_text_has_its_known_hash() {
        for (text, setting, hash) in HASHES {
            assert_eq!(crypt(text, setting), Some(Crypted::Hash(hash.to_vec())));
        }
    }

    #[test]
    fn a_refused_setting_is_told_apart_from_a_hash() {
        let Some(Crypted::Refused { errno, .. }) = crypt(b"abc", b"!!") else {
            panic!("a hash with a setting that is none");
        };
        assert_eq!(errno, libc::EINVAL);
    }

    #[test]
    fn a_null_answer_is_a_refusal() {
        let refused = call(answers_null, c"abc", c"ab", &mut data_area());
        assert!(
            matches!(&refused, Crypted::Refused { answer, .. } if answer.is_empty()),
            "{refused:?}"
        );
    }

    /// Each call has a data area of its own: with one shared, calls on several
    /// threads answer each other's hashes.
    #[test]
    fn calls_on_several_threads_keep_apart() {
        std::thread::scope(|scope| {
            for (text, setting, hash) in HASHES.iter().cycle().take(6) {
                scope.spawn(move || {
                    for _ in 0..50 {
                        assert_eq!(crypt(text, setting), Some(Crypted::Hash(hash.to_vec())));
                    }
                });
            }
        });
    }

    /// The library writes nothing in the upper half of the data area, so its
    /// `struct crypt_data` is well inside it.
    #[test]
    fn the_data_area_holds_the_librarys_structure() {
        let crypt_r = find(LIBRARIES).expect("a crypt library");
        for (text, setting, _) in HASHES {
            let mut data = data_area();
            let half = data.len() / 2 + 64;
            data[half..].fill(u128::MAX);
            call(crypt_r, &c_string(text), &c_string(setting), &mut data);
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
